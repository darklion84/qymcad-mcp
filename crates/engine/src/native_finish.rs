//! Native chamfer and shell creation and replacement of their selections.

use crate::modifiers::ChamferInfo;
use crate::native_features::seam_note;
use crate::{BodyId, Chamfer, Element, Error, Id, Num, Rebuild, Result, Sel, Session, Side, TopoId};
use qymcad_doc::{
    Cardinality, ChamferFeature, ChamferReference, ChamferSize, EdgeReach, FaceOfPair, FeatureKind, ShellFeature, ShellSide, TopoQuery,
    TopoRef, Value,
};
use qymcad_ops::{ChangeFeature, FeatureOp, OpRequest};
use qymcad_phrase::Said;
use qymcad_rebuild::{BodyKey, Sheetness};
use serde_json::json;

pub(crate) fn chamfer_angle(value: f64) -> Result<()> {
    if !(value > 0.0 && value < 90.0) {
        return Err(Error::Invalid(format!("chamfer angle must satisfy 0 < angle < 90 degrees, got {value}")));
    }
    Ok(())
}

pub(crate) fn chamfer_mode(size: &ChamferSize) -> (&'static str, &'static str) {
    match size {
        ChamferSize::Symmetric { .. } => ("symmetric", "mm"),
        ChamferSize::TwoDistances { .. } => ("two_dist", "mm"),
        ChamferSize::DistanceAngle { .. } => ("dist_angle", "deg"),
    }
}

impl Session {
    pub(crate) fn positive(&self, n: &Num, what: &str) -> Result<f64> {
        let v = self.eval_num(n)?;
        if !(v.is_finite() && v > 0.0) {
            return Err(Error::Invalid(format!("{what} must be positive, got {v}")));
        }
        Ok(v)
    }

    pub(crate) fn is_native_sheet(&self, source: BodyKey) -> bool {
        self.native.read().derived().body(source).is_some_and(|body| body.sheet == Sheetness::Sheet)
    }

    pub fn chamfer_ex(&mut self, a: &Chamfer) -> Result<(Id, Rebuild)> {
        self.chamfer_with_selection(a).map(|(id, report, _)| (id, report))
    }

    pub fn chamfer_with_selection(&mut self, a: &Chamfer) -> Result<(Id, Rebuild, &'static str)> {
        if a.angle.is_some() && a.d2.is_some() {
            return Err(Error::Invalid("chamfer angle and d2 are mutually exclusive".into()));
        }
        if a.angle.is_none() && a.d2.is_none() && (a.reference_face.is_some() || a.flip) {
            return Err(Error::Invalid("symmetric chamfer does not accept reference_face or flip".into()));
        }
        let source = self.modifier_source(a.body)?;
        if self.is_native_sheet(source) {
            return Err(Error::Invalid(format!(
                "body {} is a sheet (a surface without volume): QymCAD offers no chamfer on a sheet (FINDINGS F-197); thicken it first",
                BodyId::from(source)
            )));
        }
        self.positive(&a.dist, "chamfer distance")?;
        let distance = Value::typed(a.dist.input()?);
        let size = match (&a.angle, &a.d2) {
            (Some(angle), _) => {
                chamfer_angle(self.eval_num(angle)?)?;
                ChamferSize::DistanceAngle { distance, angle: Value::typed(angle.input()?) }
            }
            (_, Some(d2)) => {
                self.positive(d2, "chamfer d2")?;
                ChamferSize::TwoDistances { first: distance, second: Value::typed(d2.input()?) }
            }
            _ => ChamferSize::Symmetric { distance },
        };
        let (edges, ids, storage, dropped) = self.blend_edges(source, &a.edges)?;
        let face = a
            .reference_face
            .as_ref()
            .map(|sel| self.single_face(source, sel).map(|(_, id, _)| crate::topology::one_pick(id)))
            .transpose()?;
        self.check_chamfer_reference(source, &size, face.as_ref(), &ids)?;
        let op = ChamferFeature {
            source: source.into(),
            edges,
            size,
            reference: ChamferReference {
                otherwise: if a.flip { FaceOfPair::Second } else { FaceOfPair::First },
                face,
                order: Default::default(),
                turned: Vec::new(),
            },
            reach: EdgeReach::TangentChain,
            corner: Default::default(),
            edge_sizes: Vec::new(),
            overflow: Default::default(),
            partial: Default::default(),
            edge_spans: Vec::new(),
            counted_from: Vec::new(),
        };
        let (id, mut report) =
            self.create_feature(self.body_owner(source), FeatureKind::Chamfer(op), a.name.as_deref(), "chamfer", json!({"name":a.name}))?;
        seam_note(&mut report, dropped);
        Ok((id, report, storage))
    }

    fn check_chamfer_reference(&self, source: BodyKey, size: &ChamferSize, face: Option<&TopoRef>, ids: &[TopoId]) -> Result<()> {
        if matches!(size, ChamferSize::Symmetric { .. }) {
            return Ok(());
        }
        let read = self.native.read();
        let derived = read.derived();
        let body = derived.body(source).ok_or_else(|| crate::selection::unbuilt_body(source))?;
        let face = face
            .map(|reference| {
                derived.resolve(reference, source).map_err(|error| Error::Invalid(crate::session::words().say(&error.phrase())))
            })
            .transpose()?;
        let face = face.as_ref().and_then(|names| names.first()).copied();
        for id in ids {
            let Some(line) = body.lines.iter().find(|line| line.name.bits() == id.0 && line.faces.len() == 2) else {
                return Err(Error::Invalid(format!("asymmetric chamfer edge {id} must have two distinct adjacent faces")));
            };
            if let Some(face) = face.filter(|face| !line.faces.contains(face)) {
                return Err(Error::Invalid(format!("chamfer reference face {} is not adjacent to selected edge {id}", face.bits())));
            }
        }
        Ok(())
    }

    pub(crate) fn chamfer_reference_fault(&self, spec: &ChamferFeature) -> Option<Error> {
        let face = spec.reference.face.as_ref()?;
        let source = spec.source.into();
        let read = self.native.read();
        let derived = read.derived();
        let ids = derived.resolve(&spec.edges, source).ok()?;
        let ids: Vec<_> = ids.into_iter().map(TopoId::from).collect();
        self.check_chamfer_reference(source, &spec.size, Some(face), &ids).err()
    }

    pub fn chamfer_info(&self, id: Id) -> Result<ChamferInfo> {
        let node = self.timeline_node(id).ok_or_else(|| Error::NotFound(format!("chamfer {id}")))?;
        let FeatureKind::Chamfer(spec) = node.kind else {
            return Err(Error::Invalid(format!("node {id} is not a chamfer")));
        };
        let read = self.native.read();
        let reference_face = spec.reference.face.as_ref().and_then(|face| {
            if let TopoQuery::Picks(picks) = &face.query {
                return picks.first().map(|picked| picked.name.into());
            }
            read.derived().resolve(face, spec.source.into()).ok()?.first().copied().map(TopoId::from)
        });
        Ok(ChamferInfo { mode: chamfer_mode(&spec.size).0.into(), reference_face, flip: spec.reference.otherwise == FaceOfPair::Second })
    }

    pub fn repick_chamfer(&mut self, feature: Id, edges: &Sel, face: Option<&Sel>) -> Result<(Id, Vec<TopoId>, Rebuild, &'static str)> {
        let node = self.timeline_node(feature).ok_or_else(|| Error::NotFound(format!("feature {feature}")))?;
        let FeatureKind::Chamfer(mut spec) = node.kind else {
            return Err(Error::Invalid(format!("feature {feature} is not a chamfer feature")));
        };
        if face.is_some() && matches!(spec.size, ChamferSize::Symmetric { .. }) {
            return Err(Error::Invalid("symmetric chamfer does not accept reference_face or flip".into()));
        }
        if !spec.edge_sizes.is_empty() || !spec.edge_spans.is_empty() || !spec.counted_from.is_empty() || !spec.reference.turned.is_empty()
        {
            return Err(Error::Invalid(format!("chamfer {feature} has per-edge settings made in the app; re-pick is not supported")));
        }
        let source = BodyKey::from(spec.source);
        let (reference, mut ids, storage, dropped) = self.blend_edges(source, edges)?;
        if let Some(face) = face {
            spec.reference.face = Some(crate::topology::one_pick(self.single_face(source, face)?.1));
        }
        self.check_chamfer_reference(source, &spec.size, spec.reference.face.as_ref(), &ids)?;
        spec.edges = reference;
        self.change_finish(node.id, FeatureKind::Chamfer(spec), "chamfer")?;
        ids.sort_unstable();
        let mut report = self.current_rebuild();
        seam_note(&mut report, dropped);
        Ok((feature, ids, report, storage))
    }

    fn shell_faces(&mut self, source: BodyKey, sel: &Sel) -> Result<(TopoRef, Vec<TopoId>, &'static str)> {
        let (mut reference, ids, storage) = self.frozen_selection(source, Element::Faces, sel)?;
        if ids.is_empty() {
            return Err(Error::Invalid(format!("the open-face selection matched no face of body {}", BodyId::from(source))));
        }
        reference.expect = Cardinality::AtLeastOne;
        Ok((reference, ids, storage))
    }

    pub fn shell(&mut self, body: Option<Id>, open_faces: &Sel, thickness: &Num, side: Side, name: Option<&str>) -> Result<(Id, Rebuild)> {
        self.shell_with_selection(body.map(Into::into), open_faces, thickness, side, name).map(|(id, report, _)| (id, report))
    }

    pub fn shell_with_selection(
        &mut self,
        body: Option<BodyId>,
        open_faces: &Sel,
        thickness: &Num,
        side: Side,
        name: Option<&str>,
    ) -> Result<(Id, Rebuild, &'static str)> {
        let source = self.modifier_source(body)?;
        if self.is_native_sheet(source) {
            return Err(Error::Invalid(format!("body {} is a sheet (a surface without volume): QymCAD offers no shell on a sheet (FINDINGS F-196); use thicken to give a sheet a wall", BodyId::from(source))));
        }
        self.positive(thickness, "shell thickness")?;
        let (open, _, storage) = self.shell_faces(source, open_faces)?;
        let side = match side {
            Side::Inward => ShellSide::Inward,
            Side::Outward => ShellSide::Outward,
            Side::Centred => ShellSide::Centred,
        };
        let feature =
            ShellFeature { source: source.into(), open, thickness: Value::typed(thickness.input()?), side, reach: EdgeReach::PickedOnly };
        let (id, report) =
            self.create_feature(self.body_owner(source), FeatureKind::Shell(feature), name, "shell", json!({"name":name}))?;
        Ok((id, report, storage))
    }

    pub fn repick_shell(&mut self, feature: Id, open_faces: &Sel) -> Result<(Id, Vec<TopoId>, Rebuild, &'static str)> {
        let node = self.timeline_node(feature).ok_or_else(|| Error::NotFound(format!("feature {feature}")))?;
        let FeatureKind::Shell(mut spec) = node.kind else {
            return Err(Error::Invalid(format!("feature {feature} is not a shell feature")));
        };
        let (open, mut ids, storage) = self.shell_faces(spec.source.into(), open_faces)?;
        spec.open = open;
        self.change_finish(node.id, FeatureKind::Shell(spec), "shell")?;
        ids.sort_unstable();
        Ok((feature, ids, self.current_rebuild(), storage))
    }

    pub(crate) fn change_finish(&mut self, node: qymcad_doc::Id<qymcad_doc::Node>, spec: FeatureKind, tool: &str) -> Result<()> {
        self.edit(&OpRequest::Feature(FeatureOp::Change(Box::new(ChangeFeature { node, spec }))), tool, json!({"feature":node.raw()}))?;
        self.refresh_volumes();
        Ok(())
    }
}
