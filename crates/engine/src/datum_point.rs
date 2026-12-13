//! Datum points: the app's `part.datum-point` command, by coordinates or at a body vertex.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::value::Num;
use crate::Id;
use serde::Serialize;

/// Which end of an edge a vertex point stands at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VertexEnd {
    /// The edge's first end (`EdgeInfo.a`).
    Start,
    /// The edge's last end (`EdgeInfo.b`).
    End,
}

/// How the point is given.
#[derive(Clone, Debug, PartialEq)]
pub enum PointSpec {
    /// Coordinates x, y, z in the part's frame, mm (numbers or expressions kept as formulas).
    At([Num; 3]),
    /// A vertex of a body of the active part: an end of a persistent edge (ids from `topology`). The point follows the vertex.
    Vertex { edge: crate::TopoId, end: VertexEnd, body: Option<crate::BodyId> },
}

/// A datum point as it stands after the rebuild.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DatumPointInfo {
    pub id: Id,
    pub name: String,
    /// `manual` or `vertex`.
    pub def: &'static str,
    /// The Part that owns the point (and whose frame `at` is in). Omitted in a document with a single, unplaced Part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_part: Option<Id>,
    /// Position in the part's frame, mm.
    pub at: [f64; 3],
    /// Vertex points: the body, edge and end the point follows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertex: Option<VertexInfo>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VertexInfo {
    pub body: crate::BodyId,
    pub edge: crate::TopoId,
    pub end: &'static str,
}

use crate::{BodyId, Element, TopoId};
use qymcad_doc::{
    AnyId, ComponentKind, ComponentRec, DatumBody, FeatureKind, Id as NativeId, Node, NodePlace, PointDef, PointRec, Value, XyzValues,
};
use qymcad_ops::{DatumShape, FeatureOp, NewDatum};
use qymcad_rebuild::{BodyKey, DatumPlace};
use serde_json::json;

pub(crate) fn check_coordinate(key: &str, value: f64) -> Result<()> {
    if !value.is_finite() || value.abs() > 1e7 {
        return Err(Error::Invalid(format!("datum {key} must be finite within ±10000000 mm, got {value}")));
    }
    Ok(())
}

pub(crate) fn xyz([x, y, z]: [Value; 3]) -> XyzValues {
    XyzValues { x, y, z }
}

impl Session {
    pub(crate) fn datum_part(&self) -> Result<NativeId<ComponentRec>> {
        let read = self.native.read();
        // QymCAD 0.2 keeps no component active at the root: the root is then the context worked in.
        let part = read.context().active().unwrap_or_else(|| read.doc().root());
        if read.doc().component(part).is_some_and(|c| c.kind != ComponentKind::Part) {
            return Err(Error::Invalid(
                "the assembly root is the active context; datums of the root assembly are not covered by this server (part_select a Part first)".into(),
            ));
        }
        Ok(part)
    }

    pub(crate) fn datum_body(&self, part: NativeId<ComponentRec>, source: BodyKey) -> Result<DatumBody> {
        if self.native.read().derived().part_body(part) != Some(source) {
            return Err(Error::Invalid(format!(
                "a datum on body {} other than the Part's body at the timeline bar is not available in QymCAD 0.2",
                BodyId::from(source)
            )));
        }
        Ok(DatumBody::OfPart)
    }

    pub(crate) fn make_datum(
        &mut self,
        part: NativeId<ComponentRec>,
        shape: DatumShape,
        name: Option<&str>,
        tool: &str,
    ) -> Result<(Id, Rebuild)> {
        self.make_node(FeatureOp::NewDatum(Box::new(NewDatum { shape, part, place: NodePlace::AtBar })), name, tool, json!({"name":name}))
    }

    pub(crate) fn timeline_node(&self, raw: Id) -> Option<Node> {
        self.native.read().doc().timeline().nodes().iter().find(|node| node.id.raw() == raw).cloned()
    }

    pub(crate) fn point_record(&self, id: Id, part: NativeId<ComponentRec>) -> Result<NativeId<PointRec>> {
        let (node, point) = self
            .timeline_node(id)
            .and_then(|node| match node.kind {
                FeatureKind::Point(point) => Some((node, point)),
                _ => None,
            })
            .ok_or_else(|| Error::NotFound(format!("datum point {id} (make one with datum_point; vertices are not points)")))?;
        if node.part != part {
            return Err(Error::Invalid(format!(
                "datum point {id} belongs to another Part; the axis would mix two Part frames (part_select first)"
            )));
        }
        Ok(point)
    }

    pub(crate) fn point_at(&self, point: NativeId<PointRec>) -> Result<[f64; 3]> {
        match self.native.read().derived().datums().get(&AnyId::Point(point)) {
            Some(DatumPlace::Point(p)) => Ok([p.x, p.y, p.z]),
            _ => Err(Error::NotFound(format!("datum point {} is not placed", point.raw()))),
        }
    }

    pub(crate) fn part_pick_body(
        &self,
        body: Option<BodyId>,
        part: NativeId<ComponentRec>,
        what: &str,
        app_limit: bool,
    ) -> Result<BodyKey> {
        let source = match body {
            Some(body) => self.require_current_body(body)?,
            None => self.current_body_for(Some(part)).ok_or_else(|| Error::Invalid("the part has no built body".into()))?,
        };
        if self.body_owner(source) != part {
            let body = BodyId::from(source);
            return Err(Error::Invalid(if app_limit {
                format!("body {body} belongs to another Part; the app takes a {what} pick only on the current Part's bodies (part_select first)")
            } else {
                format!("body {body} belongs to another Part; this server takes the {what} of the active Part's bodies only, because a datum is stored in its Part's frame (the app itself would offer any visible body); part_select first")
            }));
        }
        Ok(source)
    }

    pub fn datum_point(&mut self, spec: &PointSpec, name: Option<&str>) -> Result<(DatumPointInfo, Rebuild)> {
        let part = self.datum_part()?;
        let (def, vertex) = match spec {
            PointSpec::At(at) => {
                for (key, input) in ["x", "y", "z"].into_iter().zip(at) {
                    check_coordinate(key, self.eval_num(input)?)?;
                }
                (
                    PointDef::Manual {
                        at: xyz([Value::typed(at[0].input()?), Value::typed(at[1].input()?), Value::typed(at[2].input()?)]),
                    },
                    None,
                )
            }
            PointSpec::Vertex { body, edge, end } => {
                let source = self.part_pick_body(*body, part, "vertex", true)?;
                let vertex = self.vertex_pick(source, *edge, *end)?.0;
                let def = PointDef::AtVertex { vertex, body: self.datum_body(part, source)? };
                (def, Some(VertexInfo { body: source.into(), edge: *edge, end: end.label() }))
            }
        };
        self.edit_group("datum_point", json!({"name":name}), |s| {
            let (id, report) = s.make_datum(part, DatumShape::Point(def), name, "datum_point")?;
            let mut info = s.datum_point_info(id)?;
            info.vertex = vertex;
            Ok((info, report))
        })
    }

    pub(crate) fn datum_point_info(&self, id: Id) -> Result<DatumPointInfo> {
        let node = self.timeline_node(id).ok_or_else(|| Error::NotFound(format!("datum point {id}")))?;
        let FeatureKind::Point(point) = node.kind else {
            return Err(Error::NotFound(format!("datum point {id}")));
        };
        let read = self.native.read();
        let rec = read.doc().point(point).ok_or_else(|| Error::NotFound(format!("datum point {id}")))?;
        let (def, vertex) = match &rec.def {
            PointDef::Manual { .. } => ("manual", None),
            PointDef::AtVertex { vertex, body } => {
                let found = self.datum_source(&node, *body).and_then(|body| {
                    let names = read.derived().resolve(vertex, body).ok()?;
                    let [name] = names.as_slice() else { return None };
                    let at = read.derived().body(body)?.vertices.iter().find(|v| v.name == *name)?;
                    let edge = at.edges.iter().find(|e| e.ends != qymcad_kernel_port::EdgeEnds::Both)?;
                    Some(VertexInfo {
                        body: body.into(),
                        edge: TopoId(edge.edge.bits()),
                        end: if edge.ends == qymcad_kernel_port::EdgeEnds::Start { "start" } else { "end" },
                    })
                });
                ("vertex", found)
            }
        };
        Ok(DatumPointInfo {
            id,
            name: self.node_name(id),
            def,
            owner_part: self.has_assembly_structure().then(|| node.part.raw()),
            at: self.point_at(point)?,
            vertex,
        })
    }

    pub(crate) fn datum_source(&self, node: &Node, body: DatumBody) -> Option<BodyKey> {
        match body {
            DatumBody::OfPart => qymcad_rebuild::part_body_after(self.native.read().doc(), node.part, node.id),
            DatumBody::Of(body) => Some(body.into()),
        }
    }

    pub(crate) fn explicit_datum_pick(&mut self, source: BodyKey, element: Element, id: TopoId) -> Result<qymcad_doc::TopoRef> {
        let label = if element == Element::Edges { "edge" } else { "face" };
        let exists = {
            let read = self.native.read();
            let body = &read.derived().body(source).expect("resolved body").built;
            match element {
                Element::Edges => body.edges().iter().any(|e| e.name.bits() == id.0),
                Element::Faces => body.faces().iter().any(|f| f.name.bits() == id.0),
            }
        };
        if !exists {
            return Err(Error::NotFound(format!("{label} {id} of body {} (re-read topology after each feature)", BodyId::from(source))));
        }
        self.selection(source, element, &crate::Sel::Ids(vec![id]))?;
        Ok(crate::topology::one_pick(id))
    }
}

impl VertexEnd {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::End => "end",
        }
    }
}
