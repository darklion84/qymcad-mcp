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
                return Err(Error::Invalid("split preview timed out; the split was not applied".into()));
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
pub(crate) type SplitBounds = std::collections::BTreeMap<NodeId, Vec<(BodyKey, qymcad_math::Span3)>>;

impl Session {
    /// Local display-mesh bounds of each built output, including consumed slots.
    pub(crate) fn split_bounds(&self) -> SplitBounds {
        let read = self.native.read();
        let derived = read.derived();
        read.doc()
            .timeline()
            .in_order()
            .filter_map(|node| {
                if !matches!(node.kind, FeatureKind::SplitBody(_)) || node.state == qymcad_doc::NodeState::Suppressed {
                    return None;
                }
                let built = derived.nodes().get(&node.id)?;
                if built.outputs.len() < 2 {
                    return None;
                }
                let pieces = built
                    .outputs
                    .iter()
                    .map(|key| {
                        let body = derived.body(*key)?;
                        let qymcad_math::Box3::Spanned(span) = body.built.mesh().bounds() else { return None };
                        Some((*key, span))
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some((node.id, pieces))
            })
            .collect()
    }

    pub(crate) fn split_identity_changes(&self, before: &SplitBounds, after: &SplitBounds) -> Vec<String> {
        let mut errors = Vec::new();
        for (node, old) in before {
            let Some(new) = after.get(node).filter(|new| *new != old && new.len() == old.len()) else { continue };
            let scores: Vec<Vec<f64>> = old.iter().map(|(_, a)| new.iter().map(|(_, b)| overlap(a, b)).collect()).collect();
            let tolerances: Vec<f64> =
                old.iter().zip(new).map(|((_, a), (_, b))| (overlap(a, a).max(overlap(b, b)) * 1e-8).max(1e-9)).collect();
            let uncertain = uncertain_piece_assignment(&scores, &tolerances);
            if !uncertain.is_empty() {
                let pieces = uncertain
                    .into_iter()
                    .map(|i| {
                        let key = old[i].0;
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
