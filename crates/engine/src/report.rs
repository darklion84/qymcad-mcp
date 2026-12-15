//! Wire representation and reporting of the current derived revision.

use crate::sweep::SweepLosses;
use crate::Id;
use serde::Serialize;

/// A problem attached to a timeline node after a rebuild.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct NodeIssue {
    pub node: Id,
    pub name: String,
    pub message: String,
}

/// `name (id): message`, the one way a node's problem reads in an error or a warning list.
impl std::fmt::Display for NodeIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({}): {}", self.name, self.node, self.message)
    }
}

/// A body that is a current result of the model (not consumed by a later feature).
/// Serialized through [`BodyWire`]: placement fields appear only in documents with assembly structure.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyInfo {
    pub id: Id,
    pub slot: u32,
    pub name: String,
    /// Native Part owning this body's producing feature, when present.
    pub owner_part: Option<Id>,
    /// Body-local to world rigid placement, row-major 3×4.
    pub world_transform: [f64; 12],
    /// Localised native body label, independent of the producing feature's name.
    pub body_name: String,
    /// This body id's own persisted visibility, independent of consumed sources.
    pub visible: bool,
    /// Native resolved lineage colour, including palette fallback.
    pub color_rgb: [u8; 3],
    /// Map membership of the lineage root: manual or palette.
    pub color_source: &'static str,
    /// Exact OCCT volume in mm³ when available. A sheet has zero volume.
    pub volume: Option<f64>,
    /// A sheet according to the native rebuild.
    pub sheet: bool,
    /// Square millimeters from the native display mesh.
    pub area: f64,
    /// Native local mesh bounds, in mm. JSON coordinates use four decimals.
    pub bbox: [f64; 6],
    pub bbox_frame: &'static str,
    /// Bounds in the owning Part's local frame, mm.
    pub bbox_local: [f64; 6],
    /// Bounds in world space, mm: the display mesh's vertices placed in the world (`BodyDerived::world_box`).
    pub bbox_world: [f64; 6],
    /// Whether the document has assembly structure (several Parts or a non-identity placement). Plain
    /// single-Part documents omit the placement fields so their results keep the pre-assembly shape.
    pub placement_fields: bool,
}

#[derive(Serialize)]
struct BodyWire<'a> {
    id: crate::BodyId,
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    owner_part: Option<Option<Id>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    world_transform: Option<&'a [f64; 12]>,
    body_name: &'a str,
    visible: bool,
    color_rgb: [u8; 3],
    color_source: &'static str,
    volume_mm3: Option<f64>,
    sheet: bool,
    area_mm2: f64,
    #[serde(serialize_with = "serialize_coordinates")]
    bbox: &'a [f64; 6],
    #[serde(skip_serializing_if = "Option::is_none")]
    bbox_frame: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_coordinates")]
    bbox_local: Option<&'a [f64; 6]>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_coordinates")]
    bbox_world: Option<&'a [f64; 6]>,
}

fn serialize_opt_coordinates<S: serde::Serializer>(values: &Option<&[f64; 6]>, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    values.map(|v| v.map(round_coordinate)).serialize(serializer)
}

impl BodyInfo {
    pub fn body_id(&self) -> crate::BodyId {
        if self.slot == 0 {
            self.id.into()
        } else {
            crate::BodyId::Piece { node: self.id, slot: self.slot }
        }
    }
}

impl Serialize for BodyInfo {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let extra = self.placement_fields;
        BodyWire {
            id: self.body_id(),
            name: &self.name,
            owner_part: extra.then_some(self.owner_part),
            world_transform: extra.then_some(&self.world_transform),
            body_name: &self.body_name,
            visible: self.visible,
            color_rgb: self.color_rgb,
            color_source: self.color_source,
            volume_mm3: self.volume,
            sheet: self.sheet,
            area_mm2: self.area,
            bbox: &self.bbox,
            bbox_frame: extra.then_some(self.bbox_frame),
            bbox_local: extra.then_some(&self.bbox_local),
            bbox_world: extra.then_some(&self.bbox_world),
        }
        .serialize(serializer)
    }
}

/// Four-decimal presentation only; internal model values retain full precision.
fn round_coordinate(value: f64) -> f64 {
    let scaled = value * 10_000.0;
    let rounded = if scaled.is_finite() { scaled.round() / 10_000.0 } else { value };
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

pub(crate) fn serialize_coordinates<const N: usize, S: serde::Serializer>(
    values: &[f64; N],
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    values.map(round_coordinate).serialize(serializer)
}

pub(crate) fn serialize_coordinate<S: serde::Serializer>(value: &f64, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    round_coordinate(*value).serialize(serializer)
}

/// What a rebuild produced.
#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct Rebuild {
    pub errors: Vec<NodeIssue>,
    pub warnings: Vec<NodeIssue>,
    /// Informational notices from the document or this call.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    pub bodies: Vec<BodyInfo>,
    /// Native assembly state and separate joint diagnostics.
    /// Null (and omitted) for documents without joints, mates or relations.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub assembly: serde_json::Value,
}

use crate::error::{Error, Result};
use crate::session::{words, Session};
use qymcad_doc::{AnyId, BodyRef, Node, Visibility};
use qymcad_kernel_port::{Answer, BoxReading, Question};
use qymcad_math::{Box3, Placement};
use qymcad_notice::{FaultRow, FaultSource};
use qymcad_phrase::{Said, Tone};
use qymcad_rebuild::{AskAnswer, BodyAsk, BodyKey, NodeOutcome, RebuildEnd, Sheetness, UnbuiltCause};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) struct Health {
    /// The document state read.
    key: qymcad_doc::DocKey,
    faults: Arc<Vec<FaultRow>>,
    nodes: BTreeMap<qymcad_doc::Id<Node>, NodeOutcome>,
    ended: RebuildEnd,
    /// Sketch-point hole sites without a bore ([`Session::boreless_hole_sites`]).
    boreless: std::collections::BTreeSet<(qymcad_doc::Id<Node>, u64)>,
    /// The number of pieces of every built body boolean ([`Session::boolean_pieces`]).
    pieces: BTreeMap<qymcad_doc::Id<Node>, usize>,
    /// The edge or face each datum axis on a body stands on now ([`Session::axis_sources`]).
    axes: BTreeMap<qymcad_doc::Id<Node>, crate::datum_axis::AxisSource>,
    /// Nodes unbuilt by a switch, as the app leaves them ([`Session::suppressed_cascade`]): no rebuild error for a node
    /// that was in the timeline before the edit. A node the edit makes over a switched-off body builds nothing, which the
    /// app does not call an error (F-185: a primitive united with it is silently empty), so that is refused.
    cascade: std::collections::BTreeSet<qymcad_doc::Id<Node>>,
    /// Every timeline node.
    known: std::collections::BTreeSet<qymcad_doc::Id<Node>>,
    /// Draft angles and plate thicknesses outside the old server's rules ([`Session::feature_ranges`]), Split faces
    /// nodes that split nothing ([`Session::split_face_faults`]) and revolve axes off their sketch plane
    /// ([`Session::revolve_axis_faults`]). Keyed by node and finding: an old fault whose counts change is not a new one
    /// (D2-15).
    ranges: crate::result_checks::Defects,
    /// Losses by pick for built sweeps, including complete paths ([`Session::sweep_path_losses`]).
    sweeps: SweepLosses,
    /// The new pieces of every built Split faces node ([`Session::split_face_cuts`]).
    splits: crate::split::SplitBounds,
    array_sizes: BTreeMap<Id, u64>,
    cuts: BTreeMap<qymcad_doc::Id<Node>, std::collections::BTreeSet<u64>>,
    /// Joints the last solve could not hold (`RuleState::Conflict`, `qymcad-rebuild/src/holding.rs:84`). QymCAD 0.2
    /// shows such a joint and leaves it; the server refuses an edit that makes one, as the 0.1.1 server refused a
    /// violated joint.
    conflicts: std::collections::BTreeSet<qymcad_doc::Id<qymcad_doc::JointRec>>,
    /// Angle drives and limits outside (-180, 180] ([`Session::angles_out_of_turn`], F-158).
    angles: crate::joints::OutOfTurn,
    /// Joints that lost what they stand on and mates or relations the solve cannot hold ([`Session::rule_troubles`]).
    troubles: BTreeMap<AnyId, String>,
    /// Profiles of operations and driven projections ([`Session::profile_health`]).
    pub(crate) profiles: crate::profile_rebind::ProfileHealth,
    /// Results built green that are not what their operation means ([`Session::result_defects`]).
    defects: crate::result_checks::Defects,
    /// Stored selections of sheet tools, read only by [`Session::measured_health`] (empty otherwise).
    picks: crate::result_checks::Picks,
}

/// The display build a body was measured on, held so that its address stays its own while it is compared.
pub(crate) struct MeasuredBuild(Arc<dyn std::any::Any + Send + Sync>);

impl MeasuredBuild {
    fn of(body: &qymcad_rebuild::BodyDerived) -> Self {
        Self(body.built.clone())
    }

    /// The very same build: the rebuild handed the body on untouched.
    fn same(&self, other: &Self) -> bool {
        std::ptr::addr_eq(Arc::as_ptr(&self.0), Arc::as_ptr(&other.0))
    }
}

fn aborts_edit(tone: Tone) -> bool {
    tone == Tone::Error
}

/// The pause between two rounds of questions to the kernel while it answers "not ready" or "busy": without it the
/// rounds follow each other as fast as the processor allows, for up to the 30 s `refresh_volumes` waits.
const ASK_PAUSE: Duration = Duration::from_millis(2);

/// Runs `round` until it answers that it is done, `pause` apart.
fn ask_rounds(pause: Duration, mut round: impl FnMut() -> bool) {
    while !round() {
        std::thread::sleep(pause);
    }
}

impl Session {
    pub(crate) fn health(&self) -> Health {
        let read = self.native.read();
        let derived = read.derived();
        let nodes = derived
            .nodes()
            .iter()
            .filter(|(_, node)| matches!(node.outcome, NodeOutcome::Failed { .. } | NodeOutcome::Unbuilt { .. }))
            .map(|(id, node)| (*id, node.outcome.clone()))
            .collect();
        Health {
            key: read.head().key,
            faults: read.faults(),
            nodes,
            ended: derived.report().ended.clone(),
            boreless: self.boreless_hole_sites(),
            pieces: self.boolean_pieces(),
            axes: self.axis_sources(),
            cascade: self.suppressed_cascade(),
            known: read.doc().timeline().order().iter().copied().collect(),
            ranges: self
                .feature_ranges()
                .into_iter()
                .map(|(node, message)| ((node, "range"), message))
                .chain(self.split_face_faults())
                .chain(self.revolve_axis_faults().into_iter().map(|(node, message)| ((node, "revolve-axis"), message)))
                .collect(),
            sweeps: self.sweep_path_losses(),
            splits: self.split_bounds(),
            array_sizes: self.array_copy_faults(),
            cuts: self.split_face_cuts(),
            conflicts: self.joint_conflicts(),
            angles: self.angles_out_of_turn(),
            troubles: self.rule_troubles(),
            profiles: self.profile_health(),
            defects: self.result_defects(),
            picks: Default::default(),
        }
    }

    /// The joints in conflict after the last solve.
    pub(crate) fn joint_conflicts(&self) -> std::collections::BTreeSet<qymcad_doc::Id<qymcad_doc::JointRec>> {
        use qymcad_ops::DerivedFacts;
        let read = self.native.read();
        let facts = read.facts();
        let joints = read.doc().joints().iter().map(|j| j.id).collect::<Vec<_>>();
        joints.into_iter().filter(|id| facts.rule_state(AnyId::Joint(*id)) == qymcad_ops::RuleState::Conflict).collect()
    }

    /// R5-3: every joint whose solve rule is a fault (QymCAD 0.2 could not place a connector on its face or edge: the
    /// body it stood on is rolled back, switched off or gone) and every mate or relation in fault or in conflict, each
    /// with the refusal an edit that makes it gets. QymCAD 0.2 shows them and leaves them; the 0.1.1 server refused
    /// such an edit ("edit would invalidate anchors of joints", F-160), and so does this one.
    pub(crate) fn rule_troubles(&self) -> BTreeMap<AnyId, String> {
        use qymcad_ops::{DerivedFacts, RuleState};
        let read = self.native.read();
        let doc = read.doc();
        let facts = read.facts();
        let rules = doc
            .joints()
            .iter()
            .map(|j| AnyId::Joint(j.id))
            .chain(doc.mates().iter().map(|m| AnyId::Mate(m.id)))
            .chain(doc.relations().iter().map(|r| AnyId::Relation(r.id)));
        let mut out = BTreeMap::new();
        for at in rules {
            let what = match facts.rule_state(at) {
                RuleState::Fault(refusal) => format!("it lost what it stands on ({})", words().say(&refusal.phrase())),
                RuleState::Conflict if !matches!(at, AnyId::Joint(_)) => "the mechanism cannot hold it (conflict)".to_string(),
                _ => continue,
            };
            let name = words().name(&qymcad_doc::display_name(&doc, at));
            out.insert(
                at,
                format!(
                    "{name} ({}): {what}; edit refused atomically, the document is unchanged; delete it first (joint_delete for a joint), or make the edit so that the face or edge it stands on stays",
                    qymcad_doc::raw_of(at)
                ),
            );
        }
        out
    }

    /// The nodes a switched-off node leaves unbuilt: itself when it has no source to pass through, and every node whose
    /// input is unbuilt by such a node, directly or down a chain. QymCAD shows them as switched off or "input
    /// suppressed"/"input not built" (`qymcad-rebuild/src/pass.rs:339-351`); the person asked for it, so it is no error.
    pub(crate) fn suppressed_cascade(&self) -> std::collections::BTreeSet<qymcad_doc::Id<Node>> {
        let read = self.native.read();
        let derived = read.derived();
        let mut cascade = std::collections::BTreeSet::new();
        for node in read.doc().timeline().in_order() {
            let Some(built) = derived.nodes().get(&node.id) else { continue };
            let off = match &built.outcome {
                NodeOutcome::Suppressed => built.outputs.is_empty(),
                NodeOutcome::Unbuilt { cause: UnbuiltCause::InputSuppressed { .. } } => true,
                NodeOutcome::Unbuilt { cause: UnbuiltCause::InputNotBuilt { maker } } => cascade.contains(maker),
                _ => false,
            };
            if off {
                cascade.insert(node.id);
            }
        }
        cascade
    }

    /// Check a step inside a call and remember it as checked: a split made, switched off and switched on again within
    /// one batch is judged against the pieces it had (R7-2). The call keeps this memory, or takes it back with itself.
    pub(crate) fn check_health(&mut self, before: &Health) -> Result<()> {
        let now = self.checked_health(before, false, None)?;
        self.remember_splits(&now.splits, now.key != before.key);
        self.remember_feature_results(&now);
        Ok(())
    }

    /// Keep face cuts and sweep losses at a checked boundary, including through later suppression.
    pub(crate) fn remember_feature_results(&mut self, health: &Health) {
        self.rebuild_memo.splits.face_cuts.extend(health.cuts.iter().map(|(node, cut)| (*node, cut.clone())));
        self.remember_sweep_losses(&health.sweeps);
    }

    pub(crate) fn observe_feature_results(&mut self, edited: bool) {
        self.observe_splits(edited);
        self.remember_sweep_losses(&self.sweep_path_losses());
    }

    /// Remember feature results after any successful batch handler, including handlers such as Part copy and
    /// navigation that bypass rebuild health checks. Only checked edits mark unbuilt splits as edited.
    pub fn observe_batch_step(&mut self) {
        self.observe_feature_results(false);
    }

    /// [`Self::health`] with the kernel measurements of this revision read first, as the result checks need them.
    pub(crate) fn measured_health(&mut self) -> Health {
        self.refresh_volumes();
        let picks = self.stored_picks();
        Health { picks, ..self.health() }
    }

    pub(crate) fn check_health_at_boundary(&mut self, before: &Health, sweeps: &SweepLosses, batch: bool) -> Result<()> {
        self.checked_health(before, batch, Some(sweeps)).map(drop)
    }

    /// The health now, when nothing in it is a new problem against `before`.
    fn checked_health(&mut self, before: &Health, batch: bool, sweeps_at_start: Option<&SweepLosses>) -> Result<Health> {
        let now = self.measured_health();
        let mut problems: Vec<_> = now
            .faults
            .iter()
            .filter(|row| aborts_edit(row.notice.tone) && !before.faults.contains(row))
            .map(|row| self.fault_issue(row).to_string())
            .collect();
        problems.extend(
            now.nodes
                .iter()
                .filter(|(id, outcome)| before.nodes.get(id) != Some(outcome))
                .filter(|(id, _)| !(now.cascade.contains(*id) && (batch || before.known.contains(*id))))
                .filter(|(id, _)| {
                    !now.faults.iter().any(|row| {
                        aborts_edit(row.notice.tone) && row.source == FaultSource::Node { node: **id } && !before.faults.contains(row)
                    })
                })
                .filter_map(|(id, outcome)| self.node_issue(*id, outcome))
                .map(|issue| issue.to_string()),
        );
        if now.ended != before.ended {
            problems.extend(rebuild_problem(&now.ended));
        }
        problems.extend(now.pieces.iter().filter_map(|(node, count)| {
            let was = before.pieces.get(node).filter(|was| *was != count)?;
            let message = format!(
                "body_boolean output count changed from {was} to {count}; edit refused atomically because piece identities or downstream references would change; recreate the boolean"
            );
            Some(NodeIssue { node: node.raw(), name: self.native_node_name(*node), message }.to_string())
        }));
        problems.extend(now.axes.iter().filter_map(|(node, source)| {
            let was = before.axes.get(node).filter(|was| *was != source)?;
            Some(NodeIssue { node: node.raw(), name: self.native_node_name(*node), message: was.moved_to(node.raw(), source) }.to_string())
        }));
        problems.extend(now.cuts.iter().filter_map(|(node, cut)| {
            // A node not built before the call (suppressed, past the marker) is judged against what it cut last (D2-3).
            let was = before.cuts.get(node).or_else(|| self.rebuild_memo.splits.face_cuts.get(node)).filter(|was| *was != cut)?;
            let message = crate::split_face::cuts_moved(was.len(), cut.len());
            Some(NodeIssue { node: node.raw(), name: self.native_node_name(*node), message }.to_string())
        }));
        problems.extend(now.ranges.iter().filter(|(key, _)| !before.ranges.contains_key(key)).map(|((node, _), message)| {
            NodeIssue { node: node.raw(), name: self.native_node_name(*node), message: message.clone() }.to_string()
        }));
        // The final check uses the call's original memory, so an unchecked batch handler cannot excuse a new loss.
        let sweep_memo = sweeps_at_start.unwrap_or(&self.rebuild_memo.sweeps);
        problems.extend(now.sweeps.iter().filter_map(|(node, loss)| {
            let was = before.sweeps.get(node).or_else(|| sweep_memo.get(node));
            loss.grew_from(was)
                .then(|| NodeIssue { node: node.raw(), name: self.native_node_name(*node), message: loss.refusal() }.to_string())
        }));
        problems.extend(now.conflicts.difference(&before.conflicts).map(|joint| {
            let name = words().name(&qymcad_doc::display_name(&self.native.read().doc(), AnyId::Joint(*joint)));
            format!(
                "{name} ({}): the mechanism cannot hold this joint where the other joints and grounding put its parts (conflict)",
                joint.raw()
            )
        }));
        problems.extend(now.troubles.iter().filter(|(at, _)| !before.troubles.contains_key(*at)).map(|(_, problem)| problem.clone()));
        problems.extend(self.angle_problems(&before.angles, &now.angles));
        problems.extend(now.boreless.difference(&before.boreless).map(|(node, point)| {
            let message = format!("hole point {point} produced no non-zero-area bore face");
            NodeIssue { node: node.raw(), name: self.native_node_name(*node), message }.to_string()
        }));
        problems.extend(now.defects.iter().filter(|(key, _)| !before.defects.contains_key(key)).map(|((node, _), message)| {
            NodeIssue { node: node.raw(), name: self.native_node_name(*node), message: message.clone() }.to_string()
        }));
        problems.extend(self.pick_problems(&before.picks, &now.picks));
        problems.extend(self.split_identity_changes(&before.splits, &now.splits, &before.known));
        problems.extend(self.profile_problems(&before.profiles, &now.profiles));
        for (id, total) in now.array_sizes.iter().filter(|(id, count)| before.array_sizes.get(id) != Some(*count)) {
            if let Err(error) = crate::patterns::check_total(*total) {
                problems.push(format!("{} ({id}): {error}", self.node_name(*id)));
            }
        }
        if problems.is_empty() {
            Ok(now)
        } else {
            Err(Error::Rebuild(problems))
        }
    }

    fn fault_issue(&self, row: &FaultRow) -> NodeIssue {
        let record = match &row.source {
            FaultSource::Node { node } => Some(AnyId::Node(*node)),
            FaultSource::Value { key } => qymcad_doc::value_record(key),
            FaultSource::Assembly { at } => Some(*at),
            FaultSource::Audit { .. } | FaultSource::Opened => None,
        };
        let read = self.native.read();
        NodeIssue {
            node: record.map_or(0, qymcad_doc::raw_of),
            name: record.map_or_else(|| "Document".into(), |id| words().name(&qymcad_doc::display_name(&read.doc(), id))),
            message: words().say(&row.notice.phrase),
        }
    }

    fn node_issue(&self, id: qymcad_doc::Id<Node>, outcome: &NodeOutcome) -> Option<NodeIssue> {
        let message = match outcome {
            NodeOutcome::Failed { refusal, .. } => words().say(&refusal.phrase()),
            NodeOutcome::Unbuilt { cause: UnbuiltCause::InputNotBuilt { maker } } => {
                format!("Input {} ({}) was not built", self.native_node_name(*maker), maker.raw())
            }
            NodeOutcome::Unbuilt { cause: UnbuiltCause::InputSuppressed { maker } } => {
                format!("Input {} ({}) is suppressed", self.native_node_name(*maker), maker.raw())
            }
            NodeOutcome::Unbuilt { cause: UnbuiltCause::Stopped } => "Rebuild stopped before this node".into(),
            _ => return None,
        };
        Some(NodeIssue { node: id.raw(), name: self.native_node_name(id), message })
    }

    pub(crate) fn diagnostics(&self) -> Rebuild {
        let health = self.health();
        let mut result = Rebuild::default();
        let Rebuild { errors, warnings, notes, .. } = &mut result;
        for row in health.faults.iter() {
            match row.notice.tone {
                Tone::Error | Tone::Refusal => errors.push(self.fault_issue(row)),
                Tone::Warning => warnings.push(self.fault_issue(row)),
                Tone::Info | Tone::Done => notes.push(words().say(&row.notice.phrase)),
            }
        }
        // A node deliberately downstream of a suppressed input stays unbuilt by design.
        for (id, outcome) in health.nodes.iter().filter(|(id, _)| !health.cascade.contains(*id)) {
            if matches!(outcome, NodeOutcome::Unbuilt { cause: UnbuiltCause::InputNotBuilt { .. } | UnbuiltCause::Stopped }) {
                errors.extend(self.node_issue(*id, outcome));
            }
        }
        errors.extend(rebuild_problem(&health.ended).map(|message| NodeIssue { node: 0, name: "Document".into(), message }));
        warnings.extend(self.rounded_prism_sides());
        warnings.extend(health.defects.iter().map(|((node, _), message)| NodeIssue {
            node: node.raw(),
            name: self.native_node_name(*node),
            message: message.clone(),
        }));
        // A sweep path already short (a file made elsewhere) is told, as the app does not tell it (R7-9).
        warnings.extend(health.sweeps.iter().filter(|(_, loss)| !loss.is_empty()).map(|(node, loss)| NodeIssue {
            node: node.raw(),
            name: self.native_node_name(*node),
            message: loss.warning(),
        }));
        let read = self.native.read();
        for (key, body) in read.derived().bodies().iter().filter(|(_, body)| body.consumed_by.is_none()) {
            let message =
                if body.sheet == Sheetness::Solid && (!self.measured_now(key, body, read.head().rev) || !self.volumes.contains_key(key)) {
                    Some("Exact body volume is unavailable".into())
                } else {
                    None
                };
            warnings.extend(message.map(|message| NodeIssue { node: key.node.raw(), name: self.native_node_name(key.node), message }));
            // Each disconnected solid contributes one outer shell; only excess shells indicate cavities. A sheet has
            // no cavity to seal: the check is for solids.
            let counts = self.shells.get(key).filter(|_| self.measured_now(key, body, read.head().rev));
            if let Some(&(shells, solids)) = counts.filter(|(shells, solids)| *solids > 0 && shells > solids) {
                warnings.push(NodeIssue {
                    node: key.node.raw(),
                    name: self.native_node_name(key.node),
                    message: format!("result body has {shells} shells and {solids} solids; may contain a sealed internal void"),
                });
            }
        }
        result.assembly = self.assembly_report();
        result
    }

    // Hydrate native B-reps (including cache-only bodies on open), then ask for exact volumes and local bounds.
    // The revision stamp prevents a failed call from reusing measurements from its abandoned head.
    pub(crate) fn refresh_volumes(&mut self) {
        let read = self.native.read();
        if self.volume_revision == Some(read.head().rev) {
            return;
        }
        // R5-14: a body built exactly as when it was measured keeps its measurements; only the others are asked again.
        let (volumes, bounds, shells) =
            (std::mem::take(&mut self.volumes), std::mem::take(&mut self.body_bounds), std::mem::take(&mut self.shells));
        let measured = std::mem::take(&mut self.measured_builds);
        let mut pending = Vec::new();
        let wanted = |key: &BodyKey, body: &qymcad_rebuild::BodyDerived| {
            (body.consumed_by.is_none() || self.measured_consumed(*key)) && body.sheet != Sheetness::Mesh
        };
        let wanted: Vec<_> = read.derived().bodies().iter().filter(|(key, body)| wanted(key, body)).collect();
        for (key, body) in wanted {
            let build = MeasuredBuild::of(body);
            let whole = bounds.contains_key(key) && (body.sheet != Sheetness::Solid || volumes.contains_key(key));
            if whole && measured.get(key).is_some_and(|was| was.same(&build)) {
                if let Some(volume) = volumes.get(key) {
                    self.volumes.insert(*key, *volume);
                }
                if let Some(bound) = bounds.get(key) {
                    self.body_bounds.insert(*key, *bound);
                }
                if let Some(count) = shells.get(key) {
                    self.shells.insert(*key, *count);
                }
                self.measured_builds.insert(*key, build);
                continue;
            }
            let Ok(kernel) = key.kernel() else {
                continue;
            };
            self.measured_builds.insert(*key, build);
            let ask = |question| (*key, BodyAsk { reads: vec![*key], question });
            pending.push(ask(Question::Bounds { body: kernel, reading: BoxReading::Exact }));
            if body.sheet == Sheetness::Solid {
                pending.push(ask(Question::Volume { body: kernel }));
                pending.push(ask(Question::Topology { body: kernel }));
                pending.push(ask(Question::SolidCount { body: kernel }));
            }
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        ask_rounds(ASK_PAUSE, || {
            if pending.is_empty() {
                return true;
            }
            pending.retain(|(key, ask)| match self.native.ask_kernel(ask) {
                AskAnswer::Answer(Answer::Volume(volume)) if volume.mm3.is_finite() => {
                    self.volumes.insert(*key, volume.mm3);
                    false
                }
                AskAnswer::Answer(Answer::Bounds(box3)) => {
                    self.body_bounds.insert(*key, box3);
                    false
                }
                AskAnswer::Answer(Answer::Topology(count)) => {
                    self.shells.entry(*key).or_insert((0, 0)).0 = count.shells;
                    false
                }
                AskAnswer::Answer(Answer::SolidCount(solids)) => {
                    self.shells.entry(*key).or_insert((0, 0)).1 = solids;
                    false
                }
                AskAnswer::NotReady | AskAnswer::Busy => true,
                _ => false,
            });
            pending.is_empty() || Instant::now() >= deadline || self.settle().is_err()
        });
        self.volume_revision = Some(self.native.read().head().rev);
    }

    /// Whether the measurements kept for `key` hold for `body` now: taken at this revision, or on the very build the
    /// body still has (a placement, a navigation or a later job left it untouched; R5-14).
    fn measured_now(&self, key: &BodyKey, body: &qymcad_rebuild::BodyDerived, rev: qymcad_doc::DocRev) -> bool {
        self.volume_revision == Some(rev) || self.measured_builds.get(key).is_some_and(|was| was.same(&MeasuredBuild::of(body)))
    }

    pub fn current_rebuild(&self) -> Rebuild {
        Rebuild { bodies: self.result_bodies(), ..self.diagnostics() }
    }

    pub fn result_bodies(&self) -> Vec<BodyInfo> {
        let read = self.native.read();
        let doc = read.doc();
        let derived = read.derived();
        let placement_fields = self.has_assembly_structure();
        // A node with several outputs (split, body boolean pieces) names each piece by its own body label, as the old
        // server's separate piece bodies were named; a one-output node's body carries the feature's name.
        let mut outputs: BTreeMap<_, usize> = BTreeMap::new();
        for (key, _) in derived.bodies().iter().filter(|(_, body)| body.consumed_by.is_none()) {
            *outputs.entry(key.node).or_default() += 1;
        }
        derived
            .bodies()
            .iter()
            .filter(|(_, body)| body.consumed_by.is_none())
            .map(|(key, body)| {
                let mesh = body.built.mesh();
                let sheet = body.sheet == Sheetness::Sheet;
                let volume = if sheet {
                    Some(0.0)
                } else {
                    self.volumes.get(key).filter(|_| self.measured_now(key, body, read.head().rev)).copied()
                };
                let world = qymcad_doc::component_world(&doc, body.owner, derived.assembly()).unwrap_or(Placement::IDENTITY);
                let local = self
                    .body_bounds
                    .get(key)
                    .filter(|_| self.measured_now(key, body, read.head().rev))
                    .copied()
                    .unwrap_or_else(|| mesh.bounds());
                let bbox_local = bounds(local);
                let bbox_world = bounds(body.world_box(world));
                let color = doc.colours().of_part(body.owner, doc.components());
                BodyInfo {
                    id: key.node.raw(),
                    slot: key.slot.index,
                    name: if key.slot.index > 0 || outputs.get(&key.node).is_some_and(|n| *n > 1) {
                        self.body_name(*key)
                    } else {
                        self.native_node_name(key.node)
                    },
                    owner_part: Some(body.owner.raw()),
                    world_transform: world.rows().values,
                    body_name: self.body_name(*key),
                    visible: doc.body_marks().visibility(BodyRef::from(*key)) == Visibility::Shown,
                    color_rgb: [color.r, color.g, color.b],
                    // QymCAD 0.2 keeps one manual colour per Part (`Colours::parts`); without it the Part shows its palette turn.
                    color_source: if doc.colours().parts.contains_key(&body.owner) { "manual" } else { "palette" },
                    // A bare mesh has no exact solid volume.
                    volume,
                    sheet,
                    // From the display mesh: QymCAD 0.2 gives no fixed-deflection reporting mesh.
                    area: mesh.placed_triangles().map(|triangle| triangle.area()).sum(),
                    bbox: bbox_local,
                    bbox_frame: "part_local",
                    bbox_local,
                    bbox_world,
                    placement_fields,
                }
            })
            .collect()
    }

    pub(crate) fn body_name(&self, key: BodyKey) -> String {
        let read = self.native.read();
        read.doc()
            .body_marks()
            .name(BodyRef::from(key))
            .map_or_else(|| self.native_node_name(key.node), |name| words().name(&qymcad_doc::shown_name(name)))
    }
}

fn bounds(box3: Box3) -> [f64; 6] {
    match box3 {
        Box3::Spanned(span) => [span.min.x, span.min.y, span.min.z, span.max.x, span.max.y, span.max.z],
        Box3::Empty => [0.0; 6],
    }
}

fn rebuild_problem(end: &RebuildEnd) -> Option<String> {
    match end {
        RebuildEnd::Done => None,
        RebuildEnd::Stopped => Some("QymCAD rebuild stopped".into()),
        RebuildEnd::Panicked => Some("QymCAD rebuild panicked".into()),
        RebuildEnd::Failed { refusal } => Some(words().say(&refusal.phrase())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_error_tone_aborts_for_a_new_fault() {
        assert!(aborts_edit(Tone::Error));
        for tone in [Tone::Info, Tone::Done, Tone::Warning, Tone::Refusal] {
            assert!(!aborts_edit(tone), "{tone:?}");
        }
    }

    /// A kernel that always answers "busy" is asked a few times in a tenth of a second, not millions of times.
    #[test]
    fn a_busy_kernel_is_asked_again_after_a_pause() {
        let started = Instant::now();
        let mut asked = 0_u32;
        ask_rounds(ASK_PAUSE, || {
            asked += 1;
            started.elapsed() >= Duration::from_millis(100)
        });
        // One round per pause at most (2 ms): 50 in 100 ms. Without the pause a round costs microseconds.
        assert!(asked <= 51, "{asked} rounds in {:?}", started.elapsed());
        assert!(asked >= 2, "{asked}");
    }

    /// Nothing pending: the first round is the last, and nothing waits.
    #[test]
    fn a_finished_round_does_not_wait() {
        let started = Instant::now();
        let mut asked = 0_u32;
        ask_rounds(Duration::from_secs(10), || {
            asked += 1;
            true
        });
        assert_eq!(asked, 1);
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
