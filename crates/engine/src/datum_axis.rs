//! Datum axes: the app's `part.datum-axis` command, from an edge, a round face, two datum points or by hand.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::Id;
use serde::Serialize;

/// How the axis is given.
#[derive(Clone, Debug, PartialEq)]
pub enum AxisSpec {
    /// Along a straight, non-seam, non-smooth edge of a current body of the active Part (persistent id from `topology`).
    Edge { edge: crate::TopoId, body: Option<crate::BodyId> },
    /// Along the axis of a cylindrical or conical face of a current body of the active Part.
    Face { face: crate::TopoId, body: Option<crate::BodyId> },
    /// Through two distinct datum points (ids of `datum_point` nodes); follows them.
    Points([Id; 2]),
    /// Origin and direction by hand, in the Part's frame. Numbers only: the app ignores formulas typed into a manual axis (F-170).
    Manual { origin: [f64; 3], dir: [f64; 3] },
}

/// A datum axis as it stands after the rebuild.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DatumAxisInfo {
    pub id: Id,
    pub name: String,
    /// `manual`, `two_points`, `edge` or `face`.
    pub def: &'static str,
    /// The Part that owns the axis (and whose frame it is in). Omitted in a document with a single, unplaced Part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_part: Option<Id>,
    /// A point on the axis, mm, in the Part's frame.
    pub origin: [f64; 3],
    /// Unit direction (a manual axis is normalised here; the app keeps what was typed).
    pub dir: [f64; 3],
    /// What the axis follows: `{body, edge}`, `{body, face}` or `{points: [a, b]}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<serde_json::Value>,
}

use crate::datum_point::{check_coordinate, xyz};
use crate::{BodyId, EdgeKind, Element, FaceKind, TopoId};
use qymcad_doc::{AnyId, AxisDef, AxisRec, ComponentRec, FeatureKind, Id as NativeId, Value};
use qymcad_ops::DatumShape;
use qymcad_rebuild::{BodyKey, DatumPlace};
use serde_json::json;

/// The edge or face a datum axis stands on, as it resolves now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AxisSource {
    kind: &'static str,
    body: BodyId,
    element: TopoId,
}

impl AxisSource {
    /// The refusal of an edit after which the axis would stand on `now` instead.
    pub(crate) fn moved_to(&self, axis: Id, now: &AxisSource) -> String {
        format!(
            "datum axis {axis} follows {} {} of body {}, which this edit removes while the body stays; QymCAD 0.2 would move the axis to {} {} (F-176)",
            self.kind,
            self.element.0,
            serde_json::to_string(&self.body).unwrap_or_default(),
            now.kind,
            now.element.0
        )
    }
}

pub(crate) fn manual_axis(origin: [f64; 3], dir: [f64; 3]) -> Result<AxisDef> {
    for (key, value) in ["ox", "oy", "oz", "dx", "dy", "dz"].into_iter().zip(origin.into_iter().chain(dir)) {
        check_coordinate(key, value)?;
    }
    if dir.iter().map(|v| v.abs()).sum::<f64>() < 1e-9 {
        return Err(Error::Invalid("axis direction has no length".into()));
    }
    Ok(AxisDef::Manual { origin: Box::new(xyz(origin.map(Value::literal))), direction: Box::new(xyz(dir.map(Value::literal))) })
}

impl Session {
    pub(crate) fn axis_record(&self, id: Id, part: NativeId<ComponentRec>) -> Result<NativeId<AxisRec>> {
        let (node, axis) = self
            .timeline_node(id)
            .and_then(|node| match node.kind {
                FeatureKind::Axis(axis) => Some((node, axis)),
                _ => None,
            })
            .ok_or_else(|| Error::NotFound(format!("datum axis {id}")))?;
        if node.part != part {
            return Err(Error::Invalid(format!("datum axis {id} belongs to another Part; part_select its Part first")));
        }
        Ok(axis)
    }

    pub(crate) fn round_face_pick(&mut self, body: BodyKey, face: TopoId) -> Result<qymcad_doc::TopoRef> {
        let reference = self.explicit_datum_pick(body, Element::Faces, face)?;
        let topo = self.topology(Some(body.into()), false)?;
        if !topo.faces.iter().any(|f| f.id == face && matches!(f.kind, FaceKind::Cylinder | FaceKind::Cone)) {
            return Err(Error::Invalid(format!("face {face} of body {} is not a cylinder or cone", BodyId::from(body))));
        }
        Ok(reference)
    }

    pub fn datum_axis(&mut self, spec: &AxisSpec, name: Option<&str>) -> Result<(DatumAxisInfo, Rebuild)> {
        let part = self.datum_part()?;
        let def = match *spec {
            AxisSpec::Manual { origin, dir } => manual_axis(origin, dir)?,
            AxisSpec::Points([a, b]) => {
                if a == b {
                    return Err(Error::Invalid(format!("an axis needs two different points, got point {a} twice")));
                }
                let from = self.point_record(a, part)?;
                let to = self.point_record(b, part)?;
                if self.point_at(from)?.into_iter().zip(self.point_at(to)?).map(|(a, b)| (a - b).abs()).sum::<f64>() < 1e-9 {
                    return Err(Error::Invalid(format!("points {a} and {b} coincide; an axis needs a direction")));
                }
                AxisDef::TwoPoints { from, to }
            }
            AxisSpec::Edge { body, edge } => {
                let source = self.part_pick_body(body, part, "edges", false)?;
                let pick = self.explicit_datum_pick(source, Element::Edges, edge)?;
                let topo = self.topology(Some(source.into()), false)?;
                let info = topo.edges.iter().find(|e| e.id == edge).expect("resolved edge");
                if info.kind != EdgeKind::Line {
                    return Err(Error::Invalid(format!("edge {edge} is not a straight line; use `face` for the axis of a round face")));
                }
                if info.seam {
                    return Err(Error::Invalid(format!(
                        "edge {edge} is the seam of a round face; the app does not offer it as an axis, use `face`"
                    )));
                }
                if self
                    .native
                    .read()
                    .derived()
                    .body(source)
                    .expect("resolved body")
                    .lines
                    .iter()
                    .any(|line| line.name.bits() == edge.0 && line.junction == qymcad_kernel_port::Junction::Smooth)
                {
                    return Err(Error::Invalid(format!(
                        "edge {edge} is smooth (tangent faces on both sides); the app does not offer it as an axis"
                    )));
                }
                AxisDef::FromEdge { edge: pick, body: self.datum_body(part, source)? }
            }
            AxisSpec::Face { body, face } => {
                let source = self.part_pick_body(body, part, "faces", false)?;
                AxisDef::FromFace { face: self.round_face_pick(source, face)?, body: self.datum_body(part, source)? }
            }
        };
        self.edit_group("datum_axis", json!({"name":name}), |s| {
            let (id, report) = s.make_datum(part, DatumShape::Axis(def), name, "datum_axis")?;
            Ok((s.datum_axis_info(id)?, report))
        })
    }

    /// The element each datum axis on an edge or a face resolves to now, by node. An edit after which it resolves to
    /// another element is refused by [`Self::check_health`]: QymCAD 0.2 takes the lost face's neighbour by its place
    /// with only a warning, and the axis moves or turns (F-176).
    pub(crate) fn axis_sources(&self) -> std::collections::BTreeMap<NativeId<qymcad_doc::Node>, AxisSource> {
        let read = self.native.read();
        let doc = read.doc();
        doc.timeline()
            .nodes()
            .iter()
            .filter_map(|node| {
                let FeatureKind::Axis(axis) = node.kind else { return None };
                let (kind, body, reference) = match &doc.axis(axis)?.def {
                    AxisDef::FromEdge { edge, body } => ("edge", *body, edge),
                    AxisDef::FromFace { face, body } => ("face", *body, face),
                    _ => return None,
                };
                let body = self.datum_source(node, body)?;
                let found = read.derived().resolve(reference, body).ok()?;
                Some((node.id, AxisSource { kind, body: BodyId::from(body), element: TopoId(found.first()?.bits()) }))
            })
            .collect()
    }

    pub(crate) fn datum_axis_info(&self, id: Id) -> Result<DatumAxisInfo> {
        let node = self.timeline_node(id).ok_or_else(|| Error::NotFound(format!("datum axis {id}")))?;
        let FeatureKind::Axis(axis) = node.kind else {
            return Err(Error::NotFound(format!("datum axis {id}")));
        };
        let read = self.native.read();
        let doc = read.doc();
        let rec = doc.axis(axis).ok_or_else(|| Error::NotFound(format!("datum axis {id}")))?;
        let picked = |body, reference: &qymcad_doc::TopoRef| {
            let body = self.datum_source(&node, body)?;
            let found = read.derived().resolve(reference, body).ok()?;
            Some((BodyId::from(body), TopoId(found.first()?.bits())))
        };
        let (def, source) = match &rec.def {
            AxisDef::Manual { .. } => ("manual", None),
            AxisDef::TwoPoints { from, to } => {
                let holders = qymcad_doc::RecordNodes::of(doc);
                let node = |point| holders.node_of(AnyId::Point(point)).map(NativeId::raw);
                ("two_points", Some(json!({"points":[node(*from),node(*to)]})))
            }
            AxisDef::FromEdge { edge, body } => ("edge", picked(*body, edge).map(|(body, edge)| json!({"body":body,"edge":edge}))),
            AxisDef::FromFace { face, body } => ("face", picked(*body, face).map(|(body, face)| json!({"body":body,"face":face}))),
            AxisDef::GoneBody { .. } => ("edge", None),
        };
        let Some(DatumPlace::Axis(line)) = read.derived().datums().get(&AnyId::Axis(axis)) else {
            return Err(Error::NotFound(format!("datum axis {id} is not placed")));
        };
        let dir = line.direction.get();
        Ok(DatumAxisInfo {
            id,
            name: self.node_name(id),
            def,
            owner_part: self.has_assembly_structure().then(|| node.part.raw()),
            origin: [line.origin.x, line.origin.y, line.origin.z],
            dir: [dir.x, dir.y, dir.z],
            source,
        })
    }
}
