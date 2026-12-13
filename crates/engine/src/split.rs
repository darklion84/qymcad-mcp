//! Native body splitting (QymCAD 0.2 `SplitBodyFeature`): the pieces are the output slots of one node, named through
//! the app's body labels.

use crate::error::Error;
use crate::error::Result;
use crate::session::BodyInfo;
use crate::session::Rebuild;
use crate::session::Session;
use crate::sketch::PlaneRef;
use crate::value::Num;
use crate::{BaseName, BodyId, FaceKind, Id};
use qymcad_doc::{BasePlane, FeatureKind, FeaturePlane, Name, NodePlace, SplitBodyFeature, Value};
use qymcad_ops::{OpRequest, RenameBody, TimelineOp};
use qymcad_rebuild::BodyKey;
use serde::Serialize;
use serde_json::json;
use std::time::{Duration, Instant};

/// Arguments for a split of one current body.
#[derive(Clone, Debug)]
pub struct SplitOptions {
    /// Stock body; defaults to the body of a face plane, else the current tip. Use an explicit body after splitting.
    pub body: Option<BodyId>,
    /// Base plane, datum plane or planar face of the split body.
    pub plane: PlaneRef,
    /// Signed offset, mm: XY +Z, XZ +Y, YZ +X; datum/face along its own normal.
    pub offset: Num,
    /// Timeline feature name.
    pub name: Option<String>,
    /// One distinct native body name per piece; defaults to feature name plus the next unused positive numbers.
    pub piece_names: Option<Vec<String>>,
}

/// Split feature, its independently addressable pieces and rebuild diagnostics.
#[derive(Debug, Serialize)]
pub struct SplitResult {
    /// First output body (slot 0); also the feature id for existing creation/history clients.
    pub body: Id,
    /// Timeline feature id.
    pub feature: Id,
    /// Feature name.
    pub name: String,
    /// Output bodies (slots of the node), bottom to top along the plane normal as QymCAD numbers them.
    pub pieces: Vec<BodyInfo>,
    /// Evaluated signed plane offset, mm.
    pub offset: f64,
    /// Current document bodies and rebuild diagnostics.
    pub rebuild: Rebuild,
}

impl Session {
    /// The plane a mirror or a split reads at every rebuild. QymCAD 0.2 reads a face plane on the operation's own source
    /// body (`qymcad-rebuild` `translate/copies.rs`, `translate/surface.rs`), so a face of another body is refused.
    pub(crate) fn feature_plane(&mut self, plane: &PlaneRef, source: BodyKey, tool: &str) -> Result<FeaturePlane> {
        Ok(match plane {
            PlaneRef::Base(base) => FeaturePlane::World(match base {
                BaseName::XY => BasePlane::Xy,
                BaseName::XZ => BasePlane::Xz,
                BaseName::YZ => BasePlane::Yz,
            }),
            PlaneRef::Plane(raw) => FeaturePlane::Datum(self.plane_id(*raw)?),
            PlaneRef::Face { body, face } => {
                let key = self.require_current_body(*body)?;
                if key != source {
                    return Err(Error::Invalid(format!(
                        "a {tool} plane on a face of another body ({}) is not available in QymCAD 0.2: the app reads the plane face on the body it acts on ({}); use a datum plane",
                        BodyId::from(key),
                        BodyId::from(source)
                    )));
                }
                let topology = self.topology(Some(key.into()), false)?;
                let planar = topology.faces.iter().find(|f| f.id == *face).map(|f| f.kind == FaceKind::Plane);
                if planar == Some(false) {
                    return Err(Error::Invalid(format!(
                        "plane face {face} of body {body} is not planar: the app would cut by a plane built from the curved face's centre and an averaged normal, which is not the surface (F-191); use a base plane, a datum plane or a planar face"
                    )));
                }
                FeaturePlane::Face(self.explicit_datum_pick(key, crate::Element::Faces, *face)?)
            }
        })
    }

    /// Apply reads its native piece count from the trial desk. Do not apply without a completed trial.
    fn split_trial(&mut self, part: qymcad_doc::Id<qymcad_doc::ComponentRec>, spec: &FeatureKind) -> Result<()> {
        use qymcad_ops::{TrialAnswer, TrialProbe};
        use qymcad_phrase::Said;
        let timeout = Duration::from_secs(60);
        #[cfg(test)]
        let timeout = TRIAL_TIMEOUT.with(|limit| limit.get().unwrap_or(timeout));
        let deadline = Instant::now() + timeout;
        loop {
            let answer = self.native.read().trials().try_feature(part, NodePlace::AtBar, spec);
            if Instant::now() >= deadline {
                // The deadline bounds the waiting between probes; a probe runs the kernel inline and a kernel step that
                // hangs is not interrupted by it (round D3, D3-14).
                return Err(Error::Invalid(
                    "split preview timed out: no answer after 60 s of waiting between probes (a kernel step that does not return is not interrupted); the split was not applied".into(),
                ));
            }
            match answer {
                TrialAnswer::Fits => return Ok(()),
                // The native Apply reads this completed answer and writes the actual count.
                TrialAnswer::Refused(qymcad_doc::Refusal { cause: qymcad_doc::RefusalCode::Kernel(refusal), .. })
                    if matches!(refusal.reason, qymcad_kernel_port::RefusalReason::SplitPieceCount { .. }) =>
                {
                    return Ok(())
                }
                TrialAnswer::Refused(reason) => return Err(Error::Invalid(crate::session::words().say(&reason.phrase()))),
                TrialAnswer::NotReady | TrialAnswer::Busy => {
                    self.native.tick(Instant::now());
                    self.check_native_step_budget()?;
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        }
    }

    /// Split a current body by a plane. QymCAD counts the pieces at creation and holds the node to that count: a later
    /// edit that changes it turns the node red, and the server refuses it.
    pub fn split(&mut self, options: &SplitOptions) -> Result<SplitResult> {
        let body = match (options.body, &options.plane) {
            (None, PlaneRef::Face { body, .. }) => Some(*body),
            (body, _) => body,
        };
        let source = self.modifier_source(body)?;
        if self.is_native_sheet(source) {
            return Err(Error::Invalid(format!(
                "body {} is a sheet (a surface without volume): QymCAD offers no split on a sheet (FINDINGS F-200); a sheet's face works only as the cutting plane (`plane` face); the split acts on a solid",
                BodyId::from(source)
            )));
        }
        let offset = self.eval_num(&options.offset)?;
        let part = self.body_owner(source);
        let args = json!({"name": options.name, "offset": options.offset});
        self.edit_group("split", args, |s| {
            let plane = s.feature_plane(&options.plane, source, "split")?;
            // The count the app's check asks of the kernel before Apply, at least 2 (`counted`).
            let spec = FeatureKind::SplitBody(SplitBodyFeature {
                source: source.into(),
                plane,
                offset: Value::typed(options.offset.input()?),
                pieces: qymcad_kernel_port::PieceCount::of(2),
            });
            let created =
                s.split_trial(part, &spec).and_then(|()| s.create_feature(part, spec, options.name.as_deref(), "split", json!(null)));
            s.native.let_trials_go();
            let (feature, report) = created?;
            let pieces: Vec<_> = report.bodies.iter().filter(|body| body.id == feature).map(BodyInfo::body_id).collect();
            if pieces.len() < 2 {
                return Err(Error::Invalid("split plane cuts nothing: it must divide the body into at least two pieces".into()));
            }
            let names = s.boolean_piece_names(feature, pieces.len(), options.piece_names.as_deref())?;
            for (piece, name) in pieces.into_iter().zip(names) {
                let body = s.body_key(piece)?.into();
                let op = OpRequest::Timeline(TimelineOp::RenameBody(RenameBody { body, name: Name::Given(name) }));
                s.edit(&op, "split", json!(null))?;
            }
            s.refresh_volumes();
            let rebuild = s.current_rebuild();
            let pieces = rebuild.bodies.iter().filter(|body| body.id == feature).cloned().collect();
            Ok(SplitResult { body: feature, feature, name: s.node_name(feature), pieces, offset, rebuild })
        })
    }
}

type NodeId = qymcad_doc::Id<qymcad_doc::Node>;
pub(crate) type SplitBounds = std::collections::BTreeMap<NodeId, SplitPieces>;

/// The built pieces of a split, with the side of the cutting plane each stands on when the server can read the plane.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SplitPieces {
    /// Each output slot and the local display-mesh bounds of its piece.
    pieces: Vec<(BodyKey, qymcad_math::Span3)>,
    /// Whether each piece stands on the positive side of the plane in the Part's frame (a base plane or a datum plane,
    /// moved by the evaluated offset). `None` for the plane of a face, whose place the app resolves inside its rebuild.
    sides: Option<Vec<bool>>,
}

/// The side of `cut` a piece of a plane split stands on: every piece stands wholly on one side, so its display-mesh
/// vertex farthest from the plane tells. The middle of its box does not: the corner below the plane x + y + z = 0.25
/// of the cube [0, 1]³ has the middle of its box above it (R7-7).
fn side(cut: qymcad_math::Plane, vertices: &[qymcad_math::Point3]) -> bool {
    vertices.iter().map(|v| cut.depth(*v)).fold(0.0, |far: f64, depth| if depth.abs() > far.abs() { depth } else { far }) > 0.0
}

/// The splits seen built at the last checked boundary, and the splits an edit was made past while they were not built,
/// so that a split coming back is checked against the pieces it last had (round D3, D3-7); with the new pieces each
/// Split faces node cut when it was last built, kept while it is suppressed or past the rollback marker (F-188, D2-3).
/// Updated at every checked step and every successful batch step; a call taken back restores it, and undo and redo restore it
/// as it stood on their side of the call (R7-2, R7-3).
#[derive(Clone, Default)]
pub(crate) struct SplitMemo {
    seen: SplitBounds,
    unseen_edits: std::collections::BTreeSet<NodeId>,
    pub(crate) face_cuts: std::collections::BTreeMap<NodeId, std::collections::BTreeSet<u64>>,
}

impl Session {
    /// Local display-mesh bounds of each built output, including consumed slots.
    pub(crate) fn split_bounds(&self) -> SplitBounds {
        let read = self.native.read();
        let derived = read.derived();
        let evaluation = &read.head().evaluation;
        read.doc()
            .timeline()
            .in_order()
            .filter_map(|node| {
                let FeatureKind::SplitBody(spec) = &node.kind else { return None };
                if node.state == qymcad_doc::NodeState::Suppressed {
                    return None;
                }
                let built = derived.nodes().get(&node.id)?;
                if built.outputs.len() < 2 {
                    return None;
                }
                let bodies = built.outputs.iter().map(|key| Some((*key, derived.body(*key)?))).collect::<Option<Vec<_>>>()?;
                let pieces = bodies
                    .iter()
                    .map(|(key, body)| {
                        let qymcad_math::Box3::Spanned(span) = body.built.mesh().bounds() else { return None };
                        Some((*key, span))
                    })
                    .collect::<Option<Vec<_>>>()?;
                let offset = evaluation
                    .number(&qymcad_doc::ValueKey::Feature(qymcad_doc::FeatureValue {
                        node: node.id,
                        field: qymcad_doc::FeatureField::SplitOffset,
                    }))
                    .ok();
                let plane = match spec.plane {
                    FeaturePlane::World(base) => {
                        // The offset runs along +Z, +Y and +X (`SplitOptions::offset`).
                        let normal = match base {
                            BasePlane::Xy => qymcad_math::Unit3::Z,
                            BasePlane::Xz => qymcad_math::Unit3::Y,
                            BasePlane::Yz => qymcad_math::Unit3::X,
                        };
                        Some(qymcad_math::Plane { origin: qymcad_math::Point3::ORIGIN, normal })
                    }
                    FeaturePlane::Datum(plane) => match derived.datums().get(&qymcad_doc::AnyId::Plane(plane)) {
                        Some(qymcad_rebuild::DatumPlace::Plane(frame)) => Some(frame.plane()),
                        _ => None,
                    },
                    FeaturePlane::Face(_) => None,
                };
                let cut = plane
                    .zip(offset)
                    .map(|(plane, offset)| qymcad_math::Plane { origin: plane.origin + plane.normal.get() * offset, normal: plane.normal });
                let sides = cut.map(|cut| bodies.iter().map(|(_, body)| side(cut, body.built.mesh().vertices())).collect());
                Some((node.id, SplitPieces { pieces, sides }))
            })
            .collect()
    }

    /// Remember built splits and face cuts, and the splits not built now that this edit went past.
    pub(crate) fn observe_splits(&mut self, edited: bool) {
        let now = self.split_bounds();
        self.remember_splits(&now, edited);
        self.rebuild_memo.splits.face_cuts.extend(self.split_face_cuts());
    }

    /// [`Self::observe_splits`] with the pieces read already.
    pub(crate) fn remember_splits(&mut self, now: &SplitBounds, edited: bool) {
        let read = self.native.read();
        let doc = read.doc();
        self.rebuild_memo.splits.face_cuts.retain(|node, _| doc.node(*node).is_some());
        let splits: std::collections::BTreeSet<NodeId> =
            doc.timeline().in_order().filter(|n| matches!(n.kind, FeatureKind::SplitBody(_))).map(|n| n.id).collect();
        self.rebuild_memo.splits.seen.retain(|node, _| splits.contains(node));
        self.rebuild_memo.splits.unseen_edits.retain(|node| splits.contains(node));
        for node in splits {
            match now.get(&node) {
                Some(pieces) => {
                    self.rebuild_memo.splits.seen.insert(node, pieces.clone());
                    self.rebuild_memo.splits.unseen_edits.remove(&node);
                }
                None if edited => {
                    self.rebuild_memo.splits.unseen_edits.insert(node);
                }
                None => {}
            }
        }
    }

    pub(crate) fn split_identity_changes(
        &self,
        before: &SplitBounds,
        after: &SplitBounds,
        known: &std::collections::BTreeSet<NodeId>,
    ) -> Vec<String> {
        let mut errors = Vec::new();
        for (node, new) in after {
            let old = match before.get(node) {
                Some(old) => old,
                // A split that comes back (past the marker, switched on) is matched to the pieces it last had when
                // checked; one an edit went past while it was never seen built cannot be.
                None if known.contains(node) => match self.rebuild_memo.splits.seen.get(node) {
                    Some(seen) => seen,
                    None if self.rebuild_memo.splits.unseen_edits.contains(node) => {
                        errors.push(format!(
                            "split `{}` ({}) comes back after edits made while it was not built, and its pieces cannot be matched to the slots they had; recreate the split for this change",
                            self.native_node_name(*node),
                            node.raw()
                        ));
                        continue;
                    }
                    None => continue,
                },
                None => continue,
            };
            if new.pieces == old.pieces || new.pieces.len() != old.pieces.len() {
                continue;
            }
            let uncertain = match (old.sides.as_ref(), new.sides.as_ref()) {
                (Some(was), Some(now)) => {
                    // A piece that crossed to the other side of the plane changed its slot; the pieces of one side are
                    // then matched among themselves by overlap.
                    let mut uncertain: Vec<usize> = (0..was.len()).filter(|i| was[*i] != now[*i]).collect();
                    for side in [false, true] {
                        let at: Vec<usize> = (0..was.len()).filter(|i| was[*i] == side && now[*i] == side).collect();
                        uncertain.extend(uncertain_among(&old.pieces, &new.pieces, &at));
                    }
                    uncertain.sort_unstable();
                    uncertain
                }
                _ => uncertain_among(&old.pieces, &new.pieces, &(0..old.pieces.len()).collect::<Vec<_>>()),
            };
            if !uncertain.is_empty() {
                let pieces = uncertain
                    .into_iter()
                    .map(|i| {
                        let key = old.pieces[i].0;
                        format!("`{}` ({})", self.body_name(key), BodyId::from(key))
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                errors.push(format!("split piece identity would change or is ambiguous for {pieces}; recreate the split for this change"));
            }
        }
        errors
    }
}

/// The slots among `at` whose pieces cannot be told apart by the overlap of their boxes before and after.
fn uncertain_among(old: &[(BodyKey, qymcad_math::Span3)], new: &[(BodyKey, qymcad_math::Span3)], at: &[usize]) -> Vec<usize> {
    let scores: Vec<Vec<f64>> = at.iter().map(|i| at.iter().map(|j| overlap(&old[*i].1, &new[*j].1)).collect()).collect();
    let tolerances: Vec<f64> =
        at.iter().map(|i| (overlap(&old[*i].1, &old[*i].1).max(overlap(&new[*i].1, &new[*i].1)) * 1e-8).max(1e-9)).collect();
    uncertain_piece_assignment(&scores, &tolerances).into_iter().map(|k| at[k]).collect()
}

fn overlap(a: &qymcad_math::Span3, b: &qymcad_math::Span3) -> f64 {
    (a.max.x.min(b.max.x) - a.min.x.max(b.min.x)).max(0.0)
        * (a.max.y.min(b.max.y) - a.min.y.max(b.min.y)).max(0.0)
        * (a.max.z.min(b.max.z) - a.min.z.max(b.min.z)).max(0.0)
}

// As in 0.1.1, a competing assignment decomposes into cycles. Max-plus closure finds a cycle whose overlap gain
// (including its per-slot tolerances) is nonnegative, so the native slot assignment is not uniquely best.
fn uncertain_piece_assignment(scores: &[Vec<f64>], tolerances: &[f64]) -> Vec<usize> {
    let count = scores.len();
    let mut gain: Vec<Vec<f64>> = scores
        .iter()
        .enumerate()
        .map(|(i, row)| {
            row.iter().enumerate().map(|(j, score)| if i == j { f64::NEG_INFINITY } else { score - row[i] + tolerances[i] }).collect()
        })
        .collect();
    for k in 0..count {
        for i in 0..count {
            for j in 0..count {
                gain[i][j] = gain[i][j].max(gain[i][k] + gain[k][j]);
            }
        }
    }
    (0..count).filter(|&i| scores[i][i] <= tolerances[i] || gain[i][i] >= 0.0).collect()
}

#[cfg(test)]
thread_local! {
    pub(crate) static TRIAL_TIMEOUT: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}
