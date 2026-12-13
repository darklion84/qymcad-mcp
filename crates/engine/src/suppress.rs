//! `feature_suppress`: the app's switch of a node (`TimelineOp::SetState`).
//!
//! QymCAD 0.2 passes a switched-off node's source body through under the node's own key, so the nodes below keep
//! building (`qymcad-rebuild/src/pass.rs:266-317`); a switched-off node with no source (a base feature) leaves its
//! readers unbuilt with the cause "input suppressed" (`pass.rs:339-351`), which is what the app's tree shows.

use crate::error::{Error, Result};
use crate::history::{SuppressResult, SuppressedFeature};
use crate::session::Session;
use crate::Id;
use qymcad_doc::{FeatureKind, NodeState};
use qymcad_ops::{NodeStateChange, OpRequest, TimelineOp};
use qymcad_rebuild::{NodeNote, Sheetness};

impl Session {
    /// Switch a body-producing feature off or on. A switched-off modifier keeps its output id as a pass-through of its
    /// source; a switched-off base and what reads it are unbuilt, as in the app. New rebuild errors refuse the change.
    pub fn feature_suppress(&mut self, feature: Id, suppressed: bool) -> Result<SuppressResult> {
        let read = self.native.read();
        let doc = read.doc();
        let node = doc
            .timeline()
            .in_order()
            .find(|node| node.id.raw() == feature)
            .ok_or_else(|| Error::NotFound(format!("no feature with id {feature}")))?;
        if !node.kind.code().makes_body() {
            return Err(Error::Invalid(format!(
                "feature {feature} is not a body-producing feature; sketches, datums and parameters cannot be suppressed"
            )));
        }
        if let FeatureKind::Move(moved) = &node.kind {
            let key = qymcad_rebuild::BodyKey::from(moved.source);
            if read.derived().bodies().get(&key).is_some_and(|body| body.sheet == Sheetness::Mesh) {
                return Err(Error::Invalid(format!("feature {feature} is a mesh-born move; native suppression requires a B-rep (F-128)")));
            }
        }
        let id = node.id;
        let changed = (node.state == NodeState::Suppressed) != suppressed;
        let marks = self.body_marks_before();
        if changed {
            let state = if suppressed { NodeState::Suppressed } else { NodeState::Active };
            let request = OpRequest::Timeline(TimelineOp::SetState(NodeStateChange { node: id, state }));
            let arguments = serde_json::json!({"feature":feature,"suppressed":suppressed});
            self.edit_group("feature_suppress", arguments, |s| {
                let standing = s.datums_standing_aside();
                s.edit(&request, "feature_suppress", serde_json::Value::Null)?;
                s.refuse_datums_left_standing(feature, &standing)
            })?;
            self.refresh_volumes();
        }
        Ok(SuppressResult {
            feature: SuppressedFeature { id: feature, name: self.native_node_name(id) },
            suppressed,
            changed,
            unbuilt: self.suppression_unbuilt(),
            lost_body_metadata: self.lost_body_metadata(marks),
            rebuild: self.current_rebuild(),
        })
    }

    /// The datum points and axes that stand where they last stood because what they stand on is not built.
    fn datums_standing_aside(&self) -> Vec<qymcad_doc::Id<qymcad_doc::Node>> {
        let read = self.native.read();
        let doc = read.doc();
        doc.timeline()
            .in_order()
            .filter(|node| matches!(node.kind, FeatureKind::Point(_) | FeatureKind::Axis(_)))
            .filter(|node| read.derived().nodes().get(&node.id).is_some_and(|built| built.notes.contains(&NodeNote::SeatAside)))
            .map(|node| node.id)
            .collect()
    }

    /// F-169 in QymCAD 0.2: a point or axis whose body a switch leaves unbuilt keeps its last place, with only an
    /// information note ("stands where it stood last"), and what reads it goes on as if the body were there. The switch
    /// has no cascade, so it is refused, as in 0.1.1.
    fn refuse_datums_left_standing(&self, feature: Id, before: &[qymcad_doc::Id<qymcad_doc::Node>]) -> Result<()> {
        let standing: Vec<String> = self
            .datums_standing_aside()
            .into_iter()
            .filter(|node| !before.contains(node))
            .map(|node| format!("{} ({})", self.native_node_name(node), node.raw()))
            .collect();
        if standing.is_empty() {
            return Ok(());
        }
        Err(Error::Invalid(format!(
            "feature {feature} carries the body that datum {} stand on; suppressing it would leave them at their last position \
             without any error, QymCAD 0.2 only notes it (F-169). Delete them first, or delete this feature with cascade=true",
            standing.join(", ")
        )))
    }

    /// The body-producing nodes the rollback marker keeps active that build no body because of a switch
    /// ([`Session::suppressed_cascade`]), in build order.
    pub(crate) fn suppression_unbuilt(&self) -> Vec<Id> {
        let cascade = self.suppressed_cascade();
        let read = self.native.read();
        let doc = read.doc();
        doc.timeline()
            .in_order()
            .filter(|node| node.kind.code().makes_body() && cascade.contains(&node.id))
            .map(|node| node.id.raw())
            .collect()
    }
}
