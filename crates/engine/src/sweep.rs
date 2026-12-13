//! Sweep and loft: solids from sketch profiles moved along a path, or passed through ordered sections. Atomic
//! like every feature. Neither has a size of its own: the profile, the path and the sections are sketches, so
//! their dimensions and the planes they stand on carry the formulas.

use crate::error::Error;
use crate::error::Result;
use crate::features::Op;
use crate::session::Rebuild;
use crate::session::Session;
use crate::topology::Sel;
use crate::Id;
use crate::{BodyId, Element};
use qymcad_doc::{
    Combine, ContourClosure, ContourRec, EdgePath, FeatureKind, Id as NativeId, LoftFeature, LoftResult, LoftSection as LoftSectionRec,
    LoftWalls, SweepFeature, SweepPath as NativePath,
};
use serde_json::json;
use std::collections::BTreeMap;

/// What a sweep runs along.
#[derive(Clone, Debug, PartialEq)]
pub enum SweepPath {
    /// A contour of another sketch, open or closed. `profile`: its contour id; default the only path contour.
    Sketch {
        /// The path sketch.
        sketch: Id,
        /// The path contour; required when the sketch has more than one.
        profile: Option<Id>,
    },
    /// Edges of a body that join end to end into one chain, kept by their persistent names.
    Edges {
        /// The body (default: the part's current body).
        body: Option<Id>,
        /// The edges: ids or a description.
        edges: Sel,
    },
}

/// Arguments of `Session::sweep`.
#[derive(Clone, Debug, PartialEq)]
pub struct Sweep {
    /// The profile sketch.
    pub sketch: Id,
    /// Closed profile contours; default every top-level closed contour.
    pub profiles: Option<Vec<Id>>,
    /// The path.
    pub path: SweepPath,
    /// Add (creates the first body), cut, intersect, or a new body.
    pub op: Op,
    /// Body to modify (default: the current body). Not allowed with `Op::NewBody`.
    pub target: Option<Id>,
    /// Name for the new feature.
    pub name: Option<String>,
}

/// One section of a loft.
#[derive(Clone, Debug, PartialEq)]
pub struct LoftSection {
    /// The section sketch.
    pub sketch: Id,
    /// Its closed contour; required when the sketch has more than one.
    pub profile: Option<Id>,
}

/// Arguments of `Session::loft`.
#[derive(Clone, Debug, PartialEq)]
pub struct Loft {
    /// At least two sections, in the order the loft passes through them.
    pub sections: Vec<LoftSection>,
    /// Straight faces between sections instead of smooth ones.
    pub ruled: bool,
    /// Add (creates the first body), cut, intersect, or a new body.
    pub op: Op,
    /// Body to modify (default: the current body). Not allowed with `Op::NewBody`.
    pub target: Option<Id>,
    /// A sheet through the sections instead of a solid; only with `Op::NewBody`.
    pub surface: bool,
    /// Name for the new feature.
    pub name: Option<String>,
}

impl Session {
    /// Loft through closed section contours in order: the app's Loft record (`LoftFeature::of_sections`), a solid
    /// meeting the part's body by `op`, or with `surface` an open sheet of its own. Returns the new body id.
    pub fn loft(&mut self, a: &Loft) -> Result<(Id, Rebuild)> {
        if a.surface && a.target.is_some() {
            return Err(Error::Invalid("a surface loft excludes target".into()));
        }
        if a.sections.len() < 2 {
            return Err(Error::Invalid(format!("a loft needs at least two sections, got {}", a.sections.len())));
        }
        if a.surface && a.op != Op::NewBody {
            return Err(Error::Invalid("a surface loft is a separate sheet body: use op new_body".into()));
        }
        let mut ordered = Vec::new();
        let mut last: Option<(Id, NativeId<ContourRec>)> = None;
        for section in &a.sections {
            let sketch = self.sketch_id(section.sketch)?;
            let contour = match section.profile {
                Some(contour) => self.closed_profiles(sketch, section.sketch, Some(&[contour]))?[0],
                None => {
                    let read = self.native.read();
                    let rec = read.doc().sketch(sketch).expect("resolved sketch");
                    let closed: Vec<_> = rec.contours.iter().filter(|c| c.closure == ContourClosure::Closed).map(|c| c.id).collect();
                    match closed.as_slice() {
                        [one] => *one,
                        [] => return Err(Error::Invalid(format!("sketch {} has no closed contour", section.sketch))),
                        many => {
                            let ids: Vec<Id> = many.iter().map(|c| c.raw()).collect();
                            return Err(Error::Invalid(format!(
                                "sketch {} has several closed contours {ids:?}; give `profile` for this section",
                                section.sketch
                            )));
                        }
                    }
                }
            };
            if last == Some((section.sketch, contour)) {
                return Err(Error::Invalid(format!("section contour {} is given twice in a row", contour.raw())));
            }
            last = Some((section.sketch, contour));
            ordered.push(LoftSectionRec::Contour(contour));
        }
        let first = self.sketch_id(a.sections[0].sketch)?;
        let part = self.native_sketch_owner(first)?;
        let result = if a.surface { LoftResult::Surface } else { LoftResult::Solid(self.sweep_combine(part, a.op, a.target)?) };
        let walls = if a.ruled { LoftWalls::Ruled } else { LoftWalls::Smooth };
        let spec = LoftFeature::of_sections(ordered, walls, result, None);
        self.create_feature(part, FeatureKind::Loft(spec), a.name.as_deref(), "loft", json!({"name":a.name}))
    }

    /// Sweep closed profile contours along a contour of another sketch or a chain of body edges: the app's Sweep record.
    /// Returns the new body id.
    pub fn sweep(&mut self, a: &Sweep) -> Result<(Id, Rebuild)> {
        let sketch = self.sketch_id(a.sketch)?;
        let part = self.native_sketch_owner(sketch)?;
        let profiles = self.closed_profiles(sketch, a.sketch, a.profiles.as_deref())?;
        let combine = self.sweep_combine(part, a.op, a.target)?;
        let path = match &a.path {
            SweepPath::Sketch { sketch: raw, profile } => {
                if *raw == a.sketch {
                    return Err(Error::Invalid("the path must be a contour of another sketch than the profile".into()));
                }
                let path_sketch = self.sketch_id(*raw)?;
                let read = self.native.read();
                let rec = read.doc().sketch(path_sketch).expect("resolved sketch");
                let paths: Vec<NativeId<ContourRec>> = rec.contours.iter().map(|c| c.id).collect();
                let raws: Vec<Id> = paths.iter().map(|c| c.raw()).collect();
                let contour = match profile {
                    Some(c) => *paths
                        .iter()
                        .find(|p| p.raw() == *c)
                        .ok_or_else(|| Error::NotFound(format!("path contour {c} in sketch {raw} (candidates {raws:?})")))?,
                    None => match paths.as_slice() {
                        [one] => *one,
                        [] => return Err(Error::Invalid(format!("sketch {raw} has no contour to sweep along"))),
                        _ => {
                            return Err(Error::Invalid(format!(
                                "sketch {raw} has several path contours {raws:?}; give `profile` in `path`"
                            )))
                        }
                    },
                };
                NativePath::Contour(contour)
            }
            SweepPath::Edges { body, edges } => {
                let source = self.modifier_source(body.map(BodyId::from))?;
                let (mut reference, ids, _) = self.frozen_selection(source, Element::Edges, edges)?;
                if ids.is_empty() {
                    return Err(Error::Invalid(format!("the edge selection matched no edge of body {}", BodyId::from(source))));
                }
                reference.expect = qymcad_doc::Cardinality::AtLeastOne;
                NativePath::Edges(EdgePath { body: source.into(), edges: reference })
            }
        };
        let spec = SweepFeature { profiles, faces: Vec::new(), path, combine };
        self.create_feature(part, FeatureKind::Sweep(spec), a.name.as_deref(), "sweep", json!({"name":a.name}))
    }

    /// How a sweep or a solid loft meets the part: the extrude rule, the target in the profile's part.
    fn sweep_combine(&self, part: NativeId<qymcad_doc::ComponentRec>, op: Op, target: Option<Id>) -> Result<Combine> {
        if let Some(target) = target.filter(|_| op != Op::NewBody) {
            let source = self.require_current_body(target.into())?;
            if self.body_owner(source) != part {
                return Err(Error::Invalid(format!("target body {target} must belong to the sketch's part")));
            }
        }
        self.profile_combine(part, op, target.map(BodyId::from), false)
    }
}

/// The picks of a sweep path along body edges that find no edge of their own now (R7-9).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SweepLoss {
    /// The places in the stored path of the picks lost.
    lost: std::collections::BTreeSet<usize>,
    /// How many edges the path stores.
    picked: usize,
}

pub(crate) type SweepLosses = BTreeMap<NativeId<qymcad_doc::Node>, SweepLoss>;

impl SweepLoss {
    pub(crate) fn is_empty(&self) -> bool {
        self.lost.is_empty()
    }

    /// A loss that `before` did not have: a pick lost now that was found then (an already short path that loses one more
    /// edge too).
    pub(crate) fn grew_from(&self, before: Option<&SweepLoss>) -> bool {
        !self.is_empty() && before.is_none_or(|was| !self.lost.is_subset(&was.lost))
    }

    /// The refusal of an edit that makes it.
    pub(crate) fn refusal(&self) -> String {
        format!(
            "{} of the {} edges of the sweep path would be gone, and QymCAD would sweep along the rest of the chain; edit refused atomically, the document is unchanged; sweep again along the edges as they are",
            self.lost.len(),
            self.picked
        )
    }

    /// The warning of a document that holds it.
    pub(crate) fn warning(&self) -> String {
        format!(
            "{} of the {} edges of the sweep path are gone, and QymCAD sweeps along the rest of the chain; sweep again along the edges as they are",
            self.lost.len(),
            self.picked
        )
    }
}

impl Session {
    /// Path losses of built sweeps along body edges, including zero losses. The path is stored as picks with
    /// `AtLeastOne`, and QymCAD sweeps along what is left of the chain (`qymcad-rebuild/src/translate/profile.rs`): the
    /// kernel never learns the path was longer. Checked at every call boundary (round D3, D3-10). Each pick is resolved
    /// alone, as the app resolves it: one carried to another name of its edge (`CanonicalEdge`, `SameRecipe`) is found,
    /// and one that finds only an edge an earlier pick took is lost (R7-9).
    pub(crate) fn sweep_path_losses(&self) -> SweepLosses {
        let read = self.native.read();
        let derived = read.derived();
        let mut out = SweepLosses::new();
        for node in read.doc().timeline().in_order() {
            let FeatureKind::Sweep(spec) = &node.kind else { continue };
            if derived.nodes().get(&node.id).is_none_or(|built| built.outcome != qymcad_rebuild::NodeOutcome::Built) {
                continue;
            }
            let NativePath::Edges(path) = &spec.path else { continue };
            let qymcad_doc::TopoQuery::Picks(picked) = &path.edges.query else { continue };
            let key = qymcad_rebuild::BodyKey::from(path.body);
            let Some(body) = derived.body(key) else { continue };
            let mut taken = std::collections::BTreeSet::new();
            let mut lost = std::collections::BTreeSet::new();
            for (at, pick) in picked.iter().enumerate() {
                let one = qymcad_doc::TopoRef { query: qymcad_doc::TopoQuery::Pick(*pick), expect: qymcad_doc::Cardinality::AtLeastOne };
                let found: Vec<_> = derived
                    .resolve(&one, key)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|name| body.built.edges().iter().any(|edge| edge.name == *name))
                    .collect();
                // A pick whose every edge an earlier pick took finds none of its own.
                let own = found.iter().filter(|name| !taken.contains(*name)).count();
                taken.extend(found);
                if own == 0 {
                    lost.insert(at);
                }
            }
            out.insert(node.id, SweepLoss { lost, picked: picked.len() });
        }
        out
    }

    /// Retain the last accepted loss set while the sweep is inactive. A built sweep with a complete path clears it.
    pub(crate) fn remember_sweep_losses(&mut self, now: &SweepLosses) {
        let read = self.native.read();
        let doc = read.doc();
        self.rebuild_memo.sweeps.retain(|node, _| !now.contains_key(node) && doc.node(*node).is_some());
        self.rebuild_memo.sweeps.extend(now.iter().filter(|(_, loss)| !loss.is_empty()).map(|(&node, loss)| (node, loss.clone())));
    }
}

#[cfg(test)]
mod tests {
    use crate::{BaseName, BodyId, Op, PlaneRef, Sel, Session, Sweep, SweepPath};
    use qymcad_ops::{NodeStateChange, OpRequest, TimelineOp};
    use serde_json::json;

    fn sweep_with_one_edge_missing() -> (Session, crate::Id, [crate::Id; 2]) {
        let mut s = Session::new_part().unwrap();
        let xy = PlaneRef::Base(BaseName::XY);
        let rect = |s: &mut Session, cx: f64, cy: f64, w: f64, h: f64| {
            let sk = s.sketch_create(&xy, None).unwrap();
            s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":cx,"cy":cy,"w":w,"h":h})).unwrap()).unwrap();
            sk
        };
        s.param_set("free", &1.0.into()).unwrap();
        let sk = rect(&mut s, 0., 0., 40., 30.);
        s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"new_body"})).unwrap()).unwrap();
        let mut notches = Vec::new();
        for cy in [10., -10.] {
            let sk = rect(&mut s, 15., cy, 10., 10.);
            notches.push(s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"cut"})).unwrap()).unwrap().0);
        }
        let stock = notches[1];
        let edges = s.topology(Some(BodyId::Node(stock)), false).unwrap().edges;
        let top = |f: &dyn Fn([f64; 3], [f64; 3]) -> bool| edges.iter().find(|e| e.a[2] == 10. && e.b[2] == 10. && f(e.a, e.b)).unwrap().id;
        let path =
            vec![top(&|a, b| a[1] == -5. && b[1] == -5.), top(&|a, b| a[0] == 20. && b[0] == 20.), top(&|a, b| a[1] == 5. && b[1] == 5.)];
        let rail = s.sketch_create(&PlaneRef::Base(BaseName::YZ), None).unwrap();
        s.sketch_rectangle(rail, &serde_json::from_value(json!({"cx":-5,"cy":10,"w":1,"h":1})).unwrap()).unwrap();
        let path = SweepPath::Edges { body: Some(stock), edges: Sel::Ids(path) };
        let (swept, _) = s.sweep(&Sweep { sketch: rail, profiles: None, path, op: Op::NewBody, target: None, name: None }).unwrap();
        assert!(s.current_rebuild().warnings.is_empty(), "{:?}", s.current_rebuild().warnings);
        // The upper notch switched off with the native request alone, as the app does it.
        let node = |s: &Session, raw| s.native.read().doc().timeline().nodes().ids().find(|id| id.raw() == raw).unwrap();
        let off = |s: &Session, raw| {
            OpRequest::Timeline(TimelineOp::SetState(NodeStateChange { node: node(s, raw), state: qymcad_doc::NodeState::Suppressed }))
        };
        let request = off(&s, notches[0]);
        s.run(&request).unwrap();
        s.settle().unwrap();
        let warnings = s.current_rebuild().warnings;
        assert!(
            warnings.iter().any(|w| w.node == swept && w.message.contains("1 of the 3 edges of the sweep path are gone")),
            "{warnings:?}"
        );
        (s, swept, [notches[0], notches[1]])
    }

    /// R7-9: a block 40 x 30 x 10 with two notches on its right side (x 10..20; y 5..15 and −15..−5) and a sweep along
    /// the U of three top edges between them: the lower notch's edge, the block's right edge, the upper notch's edge.
    /// The upper notch is switched off past the server (as in a file made in the app): the path is short of one edge,
    /// told as a warning, and an edit elsewhere passes; switching the lower notch off too loses one more edge, refused.
    #[test]
    fn r7_9_an_already_short_sweep_path_does_not_lose_another_edge_silently() {
        let (mut s, _, [_, second_notch]) = sweep_with_one_edge_missing();
        s.param_set("free", &2.0.into()).unwrap();
        let error = s.feature_suppress(second_notch, true).unwrap_err().to_string();
        assert!(error.contains("2 of the 3 edges of the sweep path would be gone"), "{error}");
    }

    #[test]
    fn r8_6_an_inactive_sweep_does_not_block_edits_to_its_path() {
        for suppress in [true, false] {
            let (mut s, swept, [first_notch, second_notch]) = sweep_with_one_edge_missing();
            if suppress {
                s.feature_suppress(swept, true).unwrap();
            } else {
                s.history_rollback(Some(second_notch), None).unwrap();
            }
            s.feature_suppress(second_notch, true).unwrap();
            assert!(s.current_rebuild().warnings.iter().all(|w| w.node != swept), "inactive sweep has no path warning");

            let activate = |s: &mut Session| {
                if suppress {
                    s.feature_suppress(swept, false).map(drop)
                } else {
                    s.history_rollback(None, Some("end")).map(drop)
                }
            };
            let error = activate(&mut s).unwrap_err().to_string();
            assert!(error.contains("2 of the 3 edges of the sweep path would be gone"), "{error}");
            assert!(s.current_rebuild().warnings.iter().all(|w| w.node != swept));

            s.feature_suppress(first_notch, false).unwrap();
            s.feature_suppress(second_notch, false).unwrap();
            activate(&mut s).unwrap();
            assert!(s.result_bodies().iter().any(|b| b.id == swept), "the repaired path builds");
        }
    }

    fn assert_short_sweep(s: &Session, swept: crate::Id) {
        assert!(s.result_bodies().iter().any(|b| b.id == swept), "the sweep must build");
        let warnings = s.current_rebuild().warnings;
        assert!(
            warnings.iter().any(|w| w.node == swept && w.message.contains("1 of the 3 edges of the sweep path are gone")),
            "{warnings:?}"
        );
    }

    #[test]
    fn r9_1_suppression_keeps_a_sweeps_last_path_loss() {
        let (mut s, swept, _) = sweep_with_one_edge_missing();
        s.feature_suppress(swept, true).unwrap();
        assert!(s.current_rebuild().warnings.iter().all(|w| w.node != swept));
        s.feature_suppress(swept, false).unwrap();
        assert_short_sweep(&s, swept);
    }

    #[test]
    fn r9_1_rollback_keeps_a_sweeps_last_path_loss() {
        let (mut s, swept, [_, second_notch]) = sweep_with_one_edge_missing();
        s.history_rollback(Some(second_notch), None).unwrap();
        assert!(s.current_rebuild().warnings.iter().all(|w| w.node != swept));
        s.history_rollback(None, Some("end")).unwrap();
        assert_short_sweep(&s, swept);

        s.history_rollback(Some(second_notch), None).unwrap();
        let mut batch = s.begin_tool_edit().unwrap();
        batch.record_call("batch", json!({}));
        s.history_rollback(None, Some("end")).unwrap();
        s.observe_batch_step();
        s.finish_tool_edit(batch, true).unwrap();
        assert_short_sweep(&s, swept);
    }

    #[test]
    fn r9_1_undo_and_redo_restore_the_sweep_path_loss() {
        let (mut s, swept, _) = sweep_with_one_edge_missing();
        s.feature_suppress(swept, true).unwrap();
        s.undo().unwrap();
        assert_short_sweep(&s, swept);
        s.redo().unwrap();
        assert!(s.current_rebuild().warnings.iter().all(|w| w.node != swept));
        s.feature_suppress(swept, false).unwrap();
        assert_short_sweep(&s, swept);
    }

    #[test]
    fn r9_1_a_refused_batch_restores_the_prior_sweep_path_loss() {
        let (mut s, swept, [first_notch, _]) = sweep_with_one_edge_missing();
        s.feature_suppress(swept, true).unwrap();
        let mut batch = s.begin_tool_edit().unwrap();
        batch.record_call("batch", json!({}));
        s.feature_suppress(first_notch, false).unwrap();
        s.observe_batch_step();
        s.feature_suppress(swept, false).unwrap();
        s.observe_batch_step();
        assert!(s.current_rebuild().warnings.iter().all(|w| w.node != swept));
        let error = s.feature_suppress(first_notch, true).unwrap_err().to_string();
        assert!(error.contains("1 of the 3 edges of the sweep path would be gone"), "{error}");
        s.finish_tool_edit(batch, false).unwrap();
        assert!(s.result_bodies().iter().all(|b| b.id != swept));
        s.feature_suppress(swept, false).unwrap();
        assert_short_sweep(&s, swept);
    }
}
