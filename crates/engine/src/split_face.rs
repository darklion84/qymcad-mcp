//! Split faces: the app's `SplitFace` node (`qymcad-doc` `SplitFaceFeature`), which cuts every face a plane crosses and
//! leaves the body in one piece. QymCAD 0.2 refuses a plane that crosses no face itself (`PlaneCrossesNoFace`,
//! `qymcad-occt/cpp/faces_cut.cpp:136-139`) and names every piece of a cut face apart (`qymcad-occt/src/naming/pieces.rs`).

use crate::error::Error;
use crate::error::Result;
use crate::session::{words, Rebuild, Session};
use crate::sketch::PlaneRef;
use crate::topology::TopoId;
use crate::value::Num;
use crate::{BodyId, Id};
use qymcad_doc::{FeatureKind, SplitFaceFeature, Value};
use qymcad_phrase::{key, Phrase};
use serde::Serialize;
use serde_json::json;

/// Arguments of one Split faces action.
#[derive(Clone, Debug)]
pub struct SplitFaceOptions {
    /// Body to cut; defaults to the body of a face plane, else the current body of the active Part.
    pub body: Option<BodyId>,
    /// Base plane, datum plane or one planar face.
    pub plane: PlaneRef,
    /// Signed offset, mm, along the plane's normal: XY +Z, XZ +Y, YZ +X; a datum or a face along its own normal.
    pub offset: Num,
    /// Timeline feature name.
    pub name: Option<String>,
}

/// How many faces the body had before and has after.
#[derive(Debug, Serialize)]
pub struct FaceCounts {
    pub before: usize,
    pub after: usize,
}

/// The Split faces node and what it did to the faces.
#[derive(Debug, Serialize)]
pub struct SplitFaceResult {
    /// Timeline feature id, which is also the id of the body it makes.
    pub feature: Id,
    /// The body after the split (the same id as `feature`).
    pub body: Id,
    /// Feature name.
    pub name: String,
    /// Evaluated signed plane offset, mm.
    pub offset: f64,
    /// Face counts of the source body and of the result.
    pub faces: FaceCounts,
    /// Ids of the faces the result has and the source did not: the new pieces, in ascending order.
    pub added_faces: Vec<TopoId>,
    /// Current document bodies and rebuild diagnostics.
    pub rebuild: Rebuild,
}

impl Session {
    /// Add Split faces as the app's one action: the node, the plane reference, the offset formula and the name; refused
    /// with the document unchanged when the plane divides nothing or a general precondition fails.
    pub fn split_face(&mut self, options: &SplitFaceOptions) -> Result<SplitFaceResult> {
        let body = match (options.body, &options.plane) {
            (None, PlaneRef::Face { body, .. }) => Some(*body),
            (body, _) => body,
        };
        let source = self.modifier_source(body)?;
        if self.is_native_sheet(source) {
            return Err(Error::Invalid(format!(
                "body {} is a sheet (a surface without volume): QymCAD offers no split faces on a sheet (FINDINGS F-200); a sheet's face works only as the cutting plane (`plane` face); the split acts on a solid",
                BodyId::from(source)
            )));
        }
        let offset = self.eval_num(&options.offset)?;
        if !offset.is_finite() {
            return Err(Error::Invalid(format!("split_face offset must be a finite number, got {offset}")));
        }
        let before: Vec<TopoId> = self.topology(Some(source.into()), false)?.faces.iter().map(|f| f.id).collect();
        let part = self.body_owner(source);
        let args = json!({"name": options.name, "offset": options.offset});
        // The faces of the result are read inside the call: a failed read takes the new node back with it (D2-10).
        let made = self.edit_group("split_face", args, |s| {
            let plane = s.feature_plane(&options.plane, source, "split_face")?;
            let spec =
                FeatureKind::SplitFace(SplitFaceFeature { source: source.into(), plane, offset: Value::typed(options.offset.input()?) });
            let (feature, rebuild) = s.create_feature(part, spec, options.name.as_deref(), "split_face", json!(null))?;
            let after: Vec<TopoId> = s.topology(Some(feature.into()), false)?.faces.iter().map(|f| f.id).collect();
            Ok((feature, rebuild, after))
        });
        let (feature, rebuild, after) = made.map_err(|error| self.splits_nothing(error, &options.plane))?;
        let mut added_faces: Vec<TopoId> = after.iter().copied().filter(|id| !before.contains(id)).collect();
        added_faces.sort_unstable();
        Ok(SplitFaceResult {
            feature,
            body: feature,
            name: self.node_name(feature),
            offset,
            faces: FaceCounts { before: before.len(), after: after.len() },
            added_faces,
            rebuild,
        })
    }

    /// The app's refusal of a plane that crosses no face, said as the old server's pre-check said it, the app's words kept.
    fn splits_nothing(&self, error: Error, plane: &PlaneRef) -> Error {
        let crosses_none = words().say(&Phrase::new(key!("kernel-plane-crosses-no-face")));
        match error {
            Error::Rebuild(lines) if lines.iter().any(|line| line.contains(&crosses_none)) => {
                let toward = if matches!(plane, PlaneRef::Face { .. }) {
                    " For a face the offset runs along its OUTWARD normal: a negative offset goes into the body."
                } else {
                    ""
                };
                Error::Invalid(format!(
                    "split plane splits nothing: it misses the body or lies on a face. The plane and the offset are in the local frame of the body's Part; read the body's bounds with doc_info.{toward} QymCAD: {crosses_none}"
                ))
            }
            other => other,
        }
    }
}

impl Session {
    /// The faults QymCAD 0.2 still leaves on a green Split faces node, judged by `check_health` on the creation and on every
    /// later edit. F-189: a split that crosses an earlier split of the same body names pieces alike (on the 40 x 30 x 10
    /// block, XY 6 then XY 3: 14 faces, 10 distinct ids; the app only warns "Several faces share a persistent id").
    /// F-187: a plane within about 1e-5 mm of a face passes the kernel's own count while it splits nothing (XY 9.999999:
    /// 6 faces before and after, the area 1e-4 mm² smaller).
    /// Keyed by the finding, not by the text: the same fault with other counts is the same fault (D2-15).
    pub(crate) fn split_face_faults(&self) -> crate::result_checks::Defects {
        let read = self.native.read();
        let derived = read.derived();
        let names = |key: qymcad_rebuild::BodyKey| -> Option<Vec<u64>> {
            derived.body(key).map(|body| body.built.faces().iter().map(|f| f.name.bits()).collect())
        };
        let mut out = crate::result_checks::Defects::new();
        for node in read.doc().timeline().in_order() {
            let FeatureKind::SplitFace(spec) = &node.kind else { continue };
            if derived.nodes().get(&node.id).is_none_or(|built| built.outcome != qymcad_rebuild::NodeOutcome::Built) {
                continue;
            }
            let made = qymcad_rebuild::BodyKey { node: node.id, slot: qymcad_doc::BodySlot { index: 0 } };
            let (Some(before), Some(after)) = (names(spec.source.into()), names(made)) else { continue };
            let distinct = after.iter().collect::<std::collections::BTreeSet<_>>().len();
            let (code, message) = if distinct < after.len() {
                ("F-189", format!(
                    "the split leaves {} faces with only {distinct} distinct ids, so one face id would name two faces and a later tool, selection or export could take either. QymCAD 0.2 does this when a split crosses an earlier split of the same body (it warns \"Several faces share a persistent id\"); the next split must be a separate body: use `split` for that (F-189).",
                    after.len()
                ))
            } else if after.len() <= before.len() {
                ("F-187", format!(
                    "the split divided no face: the body has {} faces before and {} after. A plane within about 1e-5 mm of a face passes the app's own check and reports success while it splits nothing; near a face it also shrinks the body. Move the plane at least 1e-4 mm off the face or choose another plane (F-187).",
                    before.len(),
                    after.len()
                ))
            } else {
                continue;
            };
            out.insert((node.id, code), message);
        }
        out
    }
}

impl Session {
    /// The new pieces of every built Split faces node: the face ids its result has and its source does not. F-188, as
    /// QymCAD 0.2 still shows it: an edit that makes the plane cut another set of faces builds green and hands the ids
    /// of the old pieces to other pieces (the U stock cut by XZ at y 10 has eight new ids; at y 2 four of the same ids
    /// name pieces of other faces). `check_health` refuses an edit that changes the set of a node built before and after.
    pub(crate) fn split_face_cuts(&self) -> std::collections::BTreeMap<qymcad_doc::Id<qymcad_doc::Node>, std::collections::BTreeSet<u64>> {
        let read = self.native.read();
        let derived = read.derived();
        let names = |key: qymcad_rebuild::BodyKey| -> Option<std::collections::BTreeSet<u64>> {
            derived.body(key).map(|body| body.built.faces().iter().map(|f| f.name.bits()).collect())
        };
        let mut out = std::collections::BTreeMap::new();
        for node in read.doc().timeline().in_order() {
            let FeatureKind::SplitFace(spec) = &node.kind else { continue };
            if derived.nodes().get(&node.id).is_none_or(|built| built.outcome != qymcad_rebuild::NodeOutcome::Built) {
                continue;
            }
            let made = qymcad_rebuild::BodyKey { node: node.id, slot: qymcad_doc::BodySlot { index: 0 } };
            if let (Some(before), Some(after)) = (names(spec.source.into()), names(made)) {
                out.insert(node.id, after.difference(&before).copied().collect());
            }
        }
        out
    }
}

/// The refusal of an edit that changes which faces a Split faces node cuts (F-188).
pub(crate) fn cuts_moved(was: usize, now: usize) -> String {
    format!(
        "the edit makes this split cut another set of faces ({was} new pieces before, {now} now, not the same ids): the ids of its pieces would name other pieces without a word, and a tool that holds one would follow the wrong piece (F-188). To go on, put the edit back, or recreate the split; feature_delete removes the node."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BaseName;

    #[test]
    fn r8_7_deleting_split_faces_releases_its_memo_and_undo_restores_it() {
        let mut s = Session::new_part().unwrap();
        let sketch = s.sketch_create(&PlaneRef::Base(BaseName::XY), None).unwrap();
        s.sketch_rectangle(sketch, &serde_json::from_value(json!({"w":10,"h":10})).unwrap()).unwrap();
        s.extrude(&serde_json::from_value(json!({"sketch":sketch,"height":10,"op":"new_body"})).unwrap()).unwrap();
        let options = SplitFaceOptions { body: None, plane: PlaneRef::Base(BaseName::XY), offset: 4.0.into(), name: None };
        for _ in 0..4 {
            let split = s.split_face(&options).unwrap();
            let memo = s.rebuild_memo.splits.face_cuts.clone();
            assert_eq!(memo.len(), 1);
            assert_eq!(memo.keys().next().unwrap().raw(), split.feature);
            s.feature_delete(split.feature, false).unwrap();
            assert!(s.rebuild_memo.splits.face_cuts.is_empty(), "a deleted split still has a memo");
            s.undo().unwrap();
            assert_eq!(s.rebuild_memo.splits.face_cuts, memo);
            s.redo().unwrap();
            assert!(s.rebuild_memo.splits.face_cuts.is_empty());
        }
    }
}
