//! `feature_reorder`: the app's "move up"/"move down" of an operation's row (`TimelineOp::Reorder`).
//!
//! QymCAD 0.2 moves a node to a place (`NodePlace`) and rejoins the body chains round it (`qymcad-doc/src/edit/
//! timeline.rs:195-210, 502-557`). The menu's up and down are a place each: up goes right before the operation above
//! it, down right after the operation below it, among the operations of its Part; sketches and datums are no rows of
//! the history and are not passed over (`qymcad-tree/src/menu.rs:30-61`). The server asks the same place.

use crate::error::{Error, Result};
use crate::history::{LostBodyMetadata, RollbackInfo, SuppressedFeature};
use crate::session::{Rebuild, Session};
use crate::{BodyId, Id};
use qymcad_doc::{BodyRef, FeatureKind, Node, NodePlace, SketchPlane};
use qymcad_ops::{OpRequest, Reorder, TimelineOp};
use qymcad_rebuild::Sheetness;
use std::collections::BTreeMap;

#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct RewiredFeature {
    pub feature: Id,
    pub before_inputs: Vec<BodyId>,
    pub after_inputs: Vec<BodyId>,
}

#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct RehostedSketch {
    pub sketch: Id,
    pub before_body: BodyId,
    pub after_body: BodyId,
}

#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct ReorderResult {
    pub feature: SuppressedFeature,
    pub direction: String,
    pub changed: bool,
    pub from_index: usize,
    pub to_index: usize,
    pub order: Vec<Id>,
    pub rewired: Vec<RewiredFeature>,
    pub rehosted_sketches: Vec<RehostedSketch>,
    pub rollback: Option<RollbackInfo>,
    pub lost_body_metadata: Vec<LostBodyMetadata>,
    pub rebuild: Rebuild,
}

fn body_id(body: BodyRef) -> BodyId {
    qymcad_rebuild::BodyKey::from(body).into()
}

/// What a move can change besides the order: the bodies each node reads, the body each sketch on a face stands on.
struct Wiring {
    order: Vec<Id>,
    inputs: BTreeMap<Id, Vec<BodyId>>,
    hosts: BTreeMap<Id, BodyId>,
}

impl Session {
    fn wiring(&self) -> Wiring {
        let read = self.native.read();
        let doc = read.doc();
        let timeline = doc.timeline();
        let hosts = timeline
            .in_order()
            .filter_map(|node| match node.kind {
                FeatureKind::Sketch(sketch) => match doc.sketch(sketch).map(|s| &s.plane) {
                    Some(SketchPlane::Face { body, .. }) => Some((node.id.raw(), body_id(*body))),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let inputs =
            timeline.in_order().map(|node| (node.id.raw(), node.kind.refs().bodies().iter().copied().map(body_id).collect())).collect();
        Wiring { order: timeline.order().iter().map(|id| id.raw()).collect(), inputs, hosts }
    }

    /// Move a body feature up or down across the nearest operation of its Part, as the app's menu does.
    pub fn feature_reorder(&mut self, feature: Id, direction: &str) -> Result<ReorderResult> {
        if !matches!(direction, "up" | "down") {
            return Err(Error::Invalid(format!("unknown reorder direction `{direction}`; use up or down")));
        }
        let (node, move_to) = {
            let read = self.native.read();
            let doc = read.doc();
            let timeline = doc.timeline();
            let node = timeline.in_order().find(|node| node.id.raw() == feature).ok_or_else(|| {
                Error::Invalid(format!("feature_reorder needs a timeline feature id; object {feature} is not a timeline node"))
            })?;
            self.check_mover(node)?;
            // The app menu's rows: the operations of the Part (no sketch, datum or pattern of components).
            let in_part: Vec<&Node> = timeline.in_order().filter(|n| n.part == node.part).collect();
            let at = in_part.iter().position(|n| n.id == node.id).unwrap_or_default();
            let operation = |n: &&Node| qymcad_doc::held_by(&n.kind).is_none() && !matches!(n.kind, FeatureKind::CompPattern(_));
            let move_to = if direction == "up" {
                in_part[..at].iter().rposition(operation).map(|above| {
                    let to = above.checked_sub(1).map_or(NodePlace::AtStart, |before| NodePlace::After(in_part[before].id));
                    (to, in_part[above])
                })
            } else {
                in_part[at + 1..]
                    .iter()
                    .position(operation)
                    .map(|below| (NodePlace::After(in_part[below + at + 1].id), in_part[below + at + 1]))
            };
            if let Some((_, neighbour)) = move_to {
                self.check_mover(neighbour)?;
            }
            (node.id, move_to.map(|(to, neighbour)| (to, neighbour.id)))
        };
        let before = self.wiring();
        let marks = self.body_marks_before();
        let from_index = before.order.iter().position(|id| *id == feature).unwrap_or_default();
        if let Some((to, neighbour)) = move_to {
            let request = OpRequest::Timeline(TimelineOp::Reorder(Reorder { node, to }));
            let arguments = serde_json::json!({"feature":feature,"direction":direction});
            self.edit(&request, "feature_reorder", arguments).map_err(|error| match error {
                // The app's own refusal of the order (a node before what it reads, a datum past the bar).
                Error::Invalid(_) => Error::Invalid(format!(
                    "cannot move feature {feature} {direction} across feature {}: native QymCAD refuses this order or chain rewrite",
                    neighbour.raw()
                )),
                other => other,
            })?;
            self.refresh_volumes();
        }
        let after = self.wiring();
        let rewired: Vec<_> = after
            .order
            .iter()
            .filter_map(|id| {
                let (was, now) = (before.inputs.get(id)?, after.inputs.get(id)?);
                (was != now).then(|| RewiredFeature { feature: *id, before_inputs: was.clone(), after_inputs: now.clone() })
            })
            .collect();
        let rehosted_sketches: Vec<_> = after
            .hosts
            .iter()
            .filter_map(|(sketch, now)| {
                let was = before.hosts.get(sketch)?;
                (was != now).then_some(RehostedSketch { sketch: *sketch, before_body: *was, after_body: *now })
            })
            .collect();
        Ok(ReorderResult {
            feature: SuppressedFeature { id: feature, name: self.native_node_name(node) },
            direction: direction.into(),
            changed: after.order != before.order || !rewired.is_empty() || !rehosted_sketches.is_empty(),
            from_index,
            to_index: after.order.iter().position(|id| *id == feature).unwrap_or(from_index),
            order: after.order,
            rewired,
            rehosted_sketches,
            rollback: self.rollback_info(),
            lost_body_metadata: self.lost_body_metadata(marks),
            rebuild: self.current_rebuild(),
        })
    }

    /// A row the menu can move: an operation that makes a body, and not a mesh-born one.
    fn check_mover(&self, node: &Node) -> Result<()> {
        let id = node.id.raw();
        if !node.kind.code().makes_body() {
            return Err(Error::Invalid(format!("feature {id} is not a body-producing feature; feature_reorder moves body features only")));
        }
        let read = self.native.read();
        let derived = read.derived();
        let mesh = derived.nodes().get(&node.id).is_some_and(|built| {
            built.outputs.iter().any(|key| derived.bodies().get(key).is_some_and(|body| body.sheet == Sheetness::Mesh))
        });
        if mesh {
            return Err(Error::Invalid(format!("feature {id} is mesh-born; feature_reorder currently requires B-rep features")));
        }
        Ok(())
    }
}
