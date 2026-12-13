//! Native face edits: push face, draft, thicken and remove face, with re-picks of their faces. Each builds the app's own
//! record (`qymcad-part/src/dress/walls.rs`) and goes through the shared tool transaction; faces are stored as the
//! app stores them, as picks of the persistent face names they matched.

use crate::modifiers::Draft;
use crate::{BodyId, Element, Error, Id, Num, Rebuild, Result, Sel, Session, TopoId};
use qymcad_doc::{
    Cardinality, DraftFeature, FeatureKind, Node, Pull, PushFaceFeature, RemoveFaceFeature, ThickenFeature, ThickenJoin, TopoRef,
};
use qymcad_rebuild::BodyKey;
use serde_json::json;
use std::collections::BTreeSet;

/// The app's Draft range (`qymcad-ops/src/feature/finish.rs:76`, `DRAFT`): up to 60 degrees. The 0.2 kernel takes only
/// an angle above zero and leans the faces by the pull alone (`qymcad-occt/src/bridge/faces.rs:32-35`), so a negative
/// angle is refused: `flip` gives the other lean.
pub(crate) const DRAFT_MAX_DEG: f64 = 60.0;

pub(crate) fn draft_angle(v: f64) -> Result<f64> {
    if !(1e-9..=DRAFT_MAX_DEG).contains(&v) {
        return Err(Error::Invalid(format!(
            "draft angle must satisfy 0 < angle <= {DRAFT_MAX_DEG} degrees (the QymCAD app's Draft range; a negative angle is not available in QymCAD 0.2: use flip for the other lean), got {v}"
        )));
    }
    Ok(v)
}

/// The app's plate range (`qymcad-ops/src/feature/finish.rs:73,199`): |thickness| up to the wall's 1000 mm.
const PLATE_MAX: f64 = 1000.0;

pub(crate) fn thicken_thickness(v: f64) -> Result<f64> {
    if !(v.is_finite() && v >= 1e-9) {
        return Err(Error::Invalid(format!(
            "thicken thickness must be positive (the plate grows outward along the face normal), got {v}; a negative value \
             would let QymCAD build material on the far side of the part (FINDINGS F-150)"
        )));
    }
    Ok(v)
}

/// A sheet's plate goes either way, as the app's Thicken takes it; zero and a value past the app's range are refused.
pub(crate) fn sheet_thickness(v: f64) -> Result<f64> {
    if !(v.is_finite() && v.abs() >= 1e-9 && v.abs() <= PLATE_MAX) {
        return Err(Error::Invalid(format!(
            "thicken thickness of a sheet must satisfy 1e-9 <= |thickness| <= {PLATE_MAX} mm (the QymCAD 0.2 range; either sign: a \
             positive value grows the plate along the face normal, a negative one against it), got {v}"
        )));
    }
    Ok(v)
}

fn sheet_refusal(source: BodyKey, tool: &str) -> Error {
    Error::Invalid(format!(
        "body {} is a sheet (a surface without volume): QymCAD offers no {tool} on a sheet (FINDINGS F-200); thicken it first",
        BodyId::from(source)
    ))
}

impl Session {
    /// Faces of `source` stored as the app's picks of the persistent names they match now; at least one.
    fn face_picks(&mut self, source: BodyKey, sel: &Sel, what: &str) -> Result<(TopoRef, Vec<TopoId>)> {
        let (_, mut ids, _) = self.selection(source, Element::Faces, sel)?;
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return Err(Error::Invalid(format!("the {what} selection matched no face of body {}", BodyId::from(source))));
        }
        let (mut reference, ids, _) = self.selection(source, Element::Faces, &Sel::Ids(ids))?;
        reference.expect = Cardinality::AtLeastOne;
        Ok((reference, ids))
    }

    /// Exactly one face of `source`, as one pick; `planar` refuses a curved face.
    fn one_face_pick(&mut self, source: BodyKey, sel: &Sel, planar: bool) -> Result<(TopoRef, TopoId, Option<[f64; 3]>)> {
        let (_, id, _) = self.single_face(source, sel)?;
        let (mut reference, _, _) = self.selection(source, Element::Faces, &Sel::Ids(vec![id]))?;
        reference.expect = Cardinality::One;
        let normal = self.planar_normal(source, id)?;
        if planar && normal.is_none() {
            return Err(Error::Invalid(format!("face {id} of body {} is not planar", BodyId::from(source))));
        }
        Ok((reference, id, normal))
    }

    fn planar_normal(&mut self, source: BodyKey, id: TopoId) -> Result<Option<[f64; 3]>> {
        let topo = self.topology(Some(source.into()), false)?;
        let face =
            topo.faces.iter().find(|f| f.id == id).ok_or_else(|| Error::NotFound(format!("face {id} of body {}", BodyId::from(source))))?;
        Ok(if face.kind == crate::FaceKind::Plane { face.normal } else { None })
    }

    fn node_spec(&self, feature: Id, word: &str) -> Result<(qymcad_doc::Id<Node>, FeatureKind)> {
        let node = self.timeline_node(feature).ok_or_else(|| Error::NotFound(format!("feature {feature}")))?;
        let matches = matches!(
            (&node.kind, word),
            (FeatureKind::PushFace(_), "push_face")
                | (FeatureKind::Draft(_), "draft")
                | (FeatureKind::Thicken(_), "thicken")
                | (FeatureKind::RemoveFace(_), "remove_face")
        );
        if !matches {
            return Err(Error::Invalid(format!("feature {feature} is not a {word} feature")));
        }
        Ok((node.id, node.kind))
    }

    /// Move one planar face along its outward normal by `dist` (negative pushes it in).
    pub fn push_face(&mut self, body: Option<BodyId>, face: &Sel, dist: &Num, name: Option<&str>) -> Result<(Id, Rebuild)> {
        let source = self.modifier_source(body)?;
        let d = self.eval_num(dist)?;
        if d.is_nan() || d == 0.0 {
            return Err(Error::Invalid("push distance must not be zero".into()));
        }
        let (face, _, _) = self.one_face_pick(source, face, true)?;
        let spec = PushFaceFeature { source: source.into(), face, distance: qymcad_doc::Value::typed(dist.input()?) };
        self.create_feature(self.body_owner(source), FeatureKind::PushFace(spec), name, "push_face", json!({"name":name}))
    }

    /// Replace the face of an existing PushFace node, preserving its distance formula and rebuilding dependents.
    pub fn repick_push_face(&mut self, feature: Id, face: &Sel) -> Result<(Id, Vec<TopoId>, Rebuild)> {
        let (node, kind) = self.node_spec(feature, "push_face")?;
        let FeatureKind::PushFace(mut spec) = kind else { unreachable!("checked kind") };
        let (reference, id, _) = self.one_face_pick(spec.source.into(), face, true)?;
        spec.face = reference;
        self.change_finish(node, FeatureKind::PushFace(spec), "push_face")?;
        Ok((feature, vec![id], self.current_rebuild()))
    }

    /// The drafted faces and the neutral face, checked as the old server did: the neutral planar, dropped from the faces
    /// as the app's picking drops it (`qymcad-part` aims), no drafted plane parallel to it.
    fn draft_faces(&mut self, source: BodyKey, faces: &Sel, neutral: (TopoRef, TopoId, [f64; 3])) -> Result<(TopoRef, Vec<TopoId>, bool)> {
        let (reference, ids) = self.face_picks(source, faces, "draft face")?;
        let (_, neutral_id, normal) = neutral;
        let dropped = ids.contains(&neutral_id);
        let (reference, ids) = if dropped {
            let kept: Vec<TopoId> = ids.into_iter().filter(|id| *id != neutral_id).collect();
            if kept.is_empty() {
                return Err(Error::Invalid(format!("the draft faces hold only the neutral face {neutral_id}; pick the faces to tilt")));
            }
            self.face_picks(source, &Sel::Ids(kept), "draft face")?
        } else {
            (reference, ids)
        };
        for id in &ids {
            if let Some(m) = self.planar_normal(source, *id)? {
                if (normal[0] * m[0] + normal[1] * m[1] + normal[2] * m[2]).abs() > 0.999 {
                    return Err(Error::Invalid(format!(
                        "drafted face {id} is parallel to the neutral face {neutral_id}: a draft tilts faces that run along the pull direction (QymCAD fails it)"
                    )));
                }
            }
        }
        Ok((reference, ids, dropped))
    }

    fn draft_neutral(&mut self, source: BodyKey, sel: &Sel) -> Result<(TopoRef, TopoId, [f64; 3])> {
        let (reference, id, normal) = self.one_face_pick(source, sel, false).map_err(|e| match e {
            Error::Invalid(m) => Error::Invalid(format!("draft neutral: {m}")),
            other => other,
        })?;
        let normal = normal.ok_or_else(|| {
            Error::Invalid(format!(
                "draft neutral face {id} of body {} is not planar; QymCAD would tilt about an averaged plane (FINDINGS F-151)",
                BodyId::from(source)
            ))
        })?;
        Ok((reference, id, normal))
    }

    /// Tilt faces about a neutral face (see `Draft`): the app's Draft record, the angle formula kept.
    pub fn draft(&mut self, a: &Draft) -> Result<(Id, Rebuild)> {
        let source = self.modifier_source(a.body)?;
        if self.is_native_sheet(source) {
            return Err(sheet_refusal(source, "draft"));
        }
        draft_angle(self.eval_num(&a.angle)?)?;
        let neutral = self.draft_neutral(source, &a.neutral)?;
        let neutral_ref = neutral.0.clone();
        let (faces, _, dropped) = self.draft_faces(source, &a.faces, neutral.clone())?;
        let spec = DraftFeature {
            source: source.into(),
            faces,
            neutral: neutral_ref,
            angle: qymcad_doc::Value::typed(a.angle.input()?),
            pull: if a.flip { Pull::AgainstNormal } else { Pull::AlongNormal },
        };
        let (id, mut report) =
            self.create_feature(self.body_owner(source), FeatureKind::Draft(spec), a.name.as_deref(), "draft", json!({"name":a.name}))?;
        neutral_note(&mut report, dropped.then_some(neutral.1));
        Ok((id, report))
    }

    /// Replace the drafted faces (and the neutral face when given) of an existing Draft node, keeping its id, angle formula
    /// and pull. Returns the feature, the face ids, the neutral face id and the report.
    pub fn repick_draft(&mut self, feature: Id, faces: &Sel, neutral: Option<&Sel>) -> Result<(Id, Vec<TopoId>, TopoId, Rebuild)> {
        let (node, kind) = self.node_spec(feature, "draft")?;
        let FeatureKind::Draft(mut spec) = kind else { unreachable!("checked kind") };
        let source = BodyKey::from(spec.source);
        if self.is_native_sheet(source) {
            return Err(sheet_refusal(source, "draft"));
        }
        let neutral = match neutral {
            Some(sel) => self.draft_neutral(source, sel)?,
            None => {
                let resolved = self.native.read().derived().resolve(&spec.neutral, source).map_err(|error| {
                    Error::Invalid(format!(
                        "the stored draft neutral face does not resolve on body {}: {}",
                        BodyId::from(source),
                        crate::session::words().say(&qymcad_phrase::Said::phrase(&error))
                    ))
                })?;
                let [one] = resolved.as_slice() else {
                    return Err(Error::Invalid(format!("the stored draft neutral face resolves to {} faces", resolved.len())));
                };
                self.draft_neutral(source, &Sel::Ids(vec![TopoId::from(*one)]))?
            }
        };
        let (faces, ids, dropped) = self.draft_faces(source, faces, neutral.clone())?;
        spec.faces = faces;
        spec.neutral = neutral.0;
        self.change_finish(node, FeatureKind::Draft(spec), "draft")?;
        let mut report = self.current_rebuild();
        neutral_note(&mut report, dropped.then_some(neutral.1));
        Ok((feature, ids, neutral.1, report))
    }

    /// What a plate on a face of `source` is welded onto, the app's rule (`plate_join`, `qymcad-part/src/dress/walls.rs:287`):
    /// a solid's plate into that solid; a sheet's into the solid body of its part, alone when the part has none.
    fn plate_join(&self, source: BodyKey) -> ThickenJoin {
        if !self.is_native_sheet(source) {
            return ThickenJoin::Into(source.into());
        }
        let read = self.native.read();
        let derived = read.derived();
        match derived.part_body(self.body_owner(source)) {
            Some(body) if body != source && derived.body(body).is_some_and(|b| b.sheet == qymcad_rebuild::Sheetness::Solid) => {
                ThickenJoin::Into(body.into())
            }
            _ => ThickenJoin::Alone,
        }
    }

    /// Grow a plate of `thickness` on one face (native Thicken, the app's record), the face held by its persistent name.
    pub fn thicken(&mut self, body: Option<BodyId>, face: &Sel, thickness: &Num, name: Option<&str>) -> Result<(Id, Rebuild)> {
        let source = self.modifier_source(body)?;
        let t = self.eval_num(thickness)?;
        if self.is_native_sheet(source) {
            sheet_thickness(t)?;
        } else {
            thicken_thickness(t)?;
        }
        let (face, _, _) = self.one_face_pick(source, face, false)?;
        let spec = ThickenFeature {
            source: source.into(),
            face,
            thickness: qymcad_doc::Value::typed(thickness.input()?),
            join: self.plate_join(source),
        };
        self.create_feature(self.body_owner(source), FeatureKind::Thicken(spec), name, "thicken", json!({"name":name}))
    }

    /// Replace the face of an existing Thicken node, keeping its thickness formula.
    pub fn repick_thicken(&mut self, feature: Id, face: &Sel) -> Result<(Id, TopoId, Rebuild)> {
        let (node, kind) = self.node_spec(feature, "thicken")?;
        let FeatureKind::Thicken(mut spec) = kind else { unreachable!("checked kind") };
        let (reference, id, _) = self.one_face_pick(spec.source.into(), face, false)?;
        spec.face = reference;
        self.change_finish(node, FeatureKind::Thicken(spec), "thicken")?;
        Ok((feature, id, self.current_rebuild()))
    }

    /// Remove faces and heal the body (native RemoveFace). A rebuild failure names the selected faces.
    pub fn remove_face(&mut self, body: Option<BodyId>, faces: &Sel, name: Option<&str>) -> Result<(Id, Vec<TopoId>, Rebuild)> {
        let source = self.modifier_source(body)?;
        if self.is_native_sheet(source) {
            return Err(sheet_refusal(source, "remove face"));
        }
        let (reference, ids) = self.face_picks(source, faces, "face")?;
        let spec = RemoveFaceFeature { source: source.into(), faces: reference };
        let made = self.create_feature(self.body_owner(source), FeatureKind::RemoveFace(spec), name, "remove_face", json!({"name":name}));
        let (id, report) = made.map_err(|error| name_faces(error, &ids))?;
        Ok((id, ids, report))
    }

    /// Replace the complete face set of an existing RemoveFace node, keeping its id.
    pub fn repick_remove_face(&mut self, feature: Id, faces: &Sel) -> Result<(Id, Vec<TopoId>, Rebuild)> {
        let (node, kind) = self.node_spec(feature, "remove_face")?;
        let FeatureKind::RemoveFace(mut spec) = kind else { unreachable!("checked kind") };
        let source = BodyKey::from(spec.source);
        if self.is_native_sheet(source) {
            return Err(sheet_refusal(source, "remove face"));
        }
        let (reference, ids) = self.face_picks(source, faces, "face")?;
        spec.faces = reference;
        self.change_finish(node, FeatureKind::RemoveFace(spec), "remove_face").map_err(|error| name_faces(error, &ids))?;
        Ok((feature, ids, self.current_rebuild()))
    }

    /// Evaluated draft angles, plate thicknesses and thread numbers outside the old server's rules, per node: a parameter
    /// edit that drives one there is refused by `check_health` (the app would take a draft angle up to 60, a solid's plate
    /// either way, and round a thread's starts).
    pub(crate) fn feature_ranges(&self) -> BTreeSet<(qymcad_doc::Id<Node>, String)> {
        let read = self.native.read();
        let mut out = BTreeSet::new();
        // The formula's own number: QymCAD refuses a value past its field's limits without evaluating it.
        let number = |value: &qymcad_doc::Value| value.input().number(read.head().evaluation.as_ref()).ok();
        for node in read.doc().timeline().in_order() {
            let checked = match &node.kind {
                FeatureKind::Chamfer(spec) => self.chamfer_reference_fault(spec).map(Err),
                FeatureKind::Draft(spec) => number(&spec.angle).map(draft_angle),
                FeatureKind::Thicken(spec) => read.derived().body(spec.source.into()).and_then(|source| {
                    number(&spec.thickness).map(if source.sheet == qymcad_rebuild::Sheetness::Sheet {
                        sheet_thickness
                    } else {
                        thicken_thickness
                    })
                }),
                FeatureKind::Hole(spec) if matches!(spec.place, qymcad_doc::HolePlace::Face { .. }) => {
                    let recess = match &spec.shape {
                        qymcad_doc::HoleShape::Counterbore { diameter, depth } | qymcad_doc::HoleShape::Countersink { diameter, depth } => {
                            number(diameter).zip(number(depth))
                        }
                        qymcad_doc::HoleShape::Simple => None,
                    };
                    number(&spec.diameter)
                        .zip(number(&spec.depth))
                        .zip(recess)
                        .map(|((diameter, depth), (d2, h2))| crate::native_hole::check_recess(diameter, depth, d2, h2).map(|()| depth))
                }
                FeatureKind::Prism(spec) => match &spec.extent {
                    qymcad_doc::Extent::TwoSides { second, .. } => number(second).map(|v| crate::native_features::extrude_down(v, false)),
                    _ => None,
                },
                FeatureKind::CircularArray(spec) => number(&spec.angle).map(crate::patterns::circular_angle),
                FeatureKind::OffsetSurface(spec) => number(&spec.offset).map(crate::surfaces::offset_distance),
                FeatureKind::Stitch(spec) => number(&spec.tolerance).map(crate::surfaces::stitch_tolerance),
                FeatureKind::Thread(spec) => self.thread_fault(spec).map(Err),
                _ => None,
            };
            if let Some(Err(Error::Invalid(message))) = checked {
                out.insert((node.id, message));
            }
        }
        out
    }
}

fn neutral_note(report: &mut Rebuild, dropped: Option<TopoId>) {
    if let Some(neutral) = dropped {
        report.notes.push(format!(
            "neutral face {neutral} removed from the drafted faces, as the app does; the remaining faces are stored as picks"
        ));
    }
}

fn name_faces(error: Error, ids: &[TopoId]) -> Error {
    match error {
        Error::Rebuild(lines) => {
            let list = ids.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
            Error::Rebuild(lines.into_iter().map(|line| format!("selected faces [{list}]: {line}")).collect())
        }
        other => other,
    }
}
