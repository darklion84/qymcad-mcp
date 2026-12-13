//! The rollback marker (`history_rollback`, `doc_info.rollback`) and the body marks a timeline change may take away.
//!
//! QymCAD 0.2 keeps one rollback bar per Part, over the nodes of that Part alone, and the bar never stands on a sketch
//! or a datum: those are out of the history and always built (`qymcad-doc/src/records/feature.rs:67-105`,
//! `document.rs:338-357`). The tool works on the bar of the active Part, as the app's tree does for the Part shown.

use crate::error::{Error, Result};
use crate::history::{LostBodyMetadata, RollbackInfo, RollbackResult, SuppressedFeature};
use crate::session::{words, Session};
use crate::Id;
use qymcad_doc::{AnyId, BarAt, BodyRef, ComponentRec, Id as NativeId, Node, RollbackBar, Visibility};
use qymcad_ops::{OpRequest, TimelineOp};

/// The named and hidden bodies of the document before a timeline change, to tell which of them the change took away.
pub(crate) struct BodyMarksBefore(Vec<(BodyRef, String, bool)>);

impl Session {
    /// The Part whose rollback marker the tools read and move: the active component.
    fn marker_part(&self) -> Result<NativeId<ComponentRec>> {
        self.native.read().context().active().ok_or_else(|| Error::Invalid("there is no active part".into()))
    }

    fn labelled(&self, node: NativeId<Node>) -> SuppressedFeature {
        SuppressedFeature { id: node.raw(), name: self.native_node_name(node) }
    }

    /// The marker of the active Part, over that Part's nodes in build order. A sketch or datum past the marker is still
    /// built in QymCAD 0.2, so `active_nodes` counts the nodes the marker does not put aside and `next_feature` is the
    /// first operation it puts aside.
    pub fn rollback_info(&self) -> Option<RollbackInfo> {
        let part = self.marker_part().ok()?;
        let read = self.native.read();
        let doc = read.doc();
        let timeline = doc.timeline();
        let nodes: Vec<&Node> = timeline.in_order().filter(|node| node.part == part).collect();
        let (position, after) = match timeline.bar(part) {
            RollbackBar::AtStart => ("start", None),
            RollbackBar::After(node) => ("after", Some(self.labelled(node))),
            RollbackBar::AtEnd => ("end", None),
        };
        Some(RollbackInfo {
            part: SuppressedFeature { id: part.raw(), name: words().name(&qymcad_doc::display_name(&doc, AnyId::Component(part))) },
            position,
            after,
            next_feature: nodes.iter().find(|node| timeline.put_aside(node.id)).map(|node| self.labelled(node.id)),
            active_nodes: nodes.iter().filter(|node| !timeline.put_aside(node.id)).count(),
            total_nodes: nodes.len(),
        })
    }

    /// Move the active Part's rollback marker after one of its operations, or to its start or end. A marker on a
    /// sketch or datum is refused (QymCAD 0.2 never stands it there); after the Part's last operation means its end.
    /// Every new rebuild error refuses the move through the call boundary.
    pub fn history_rollback(&mut self, after: Option<Id>, position: Option<&str>) -> Result<RollbackResult> {
        let part = self.marker_part()?;
        let target = match (after, position) {
            (Some(id), None) => self.marker_after(part, id)?,
            (None, Some("start")) => BarAt::StartOf(part),
            (None, Some("end")) => BarAt::EndOf(part),
            (None, Some(value)) => return Err(Error::Invalid(format!("unknown rollback position `{value}`; use start or end"))),
            _ => return Err(Error::Invalid("history_rollback needs exactly one of after or position (start/end)".into())),
        };
        let bar = match target {
            BarAt::After(node) => RollbackBar::After(node),
            BarAt::StartOf(_) => RollbackBar::AtStart,
            _ => RollbackBar::AtEnd,
        };
        let before = self.native.read().doc().timeline().bar(part);
        let marks = self.body_marks_before();
        if before != bar {
            let arguments = serde_json::json!({"after":after,"position":position});
            self.edit(&OpRequest::Timeline(TimelineOp::SetBar(target)), "history_rollback", arguments)?;
            self.refresh_volumes();
        }
        Ok(RollbackResult {
            marker: self.rollback_info().ok_or_else(|| Error::Internal("the active part went away".into()))?,
            changed: self.native.read().doc().timeline().bar(part) != before,
            lost_body_metadata: self.lost_body_metadata(marks),
            rebuild: self.current_rebuild(),
        })
    }

    /// Where `after` puts the marker of `part`, or why it cannot stand there.
    fn marker_after(&self, part: NativeId<ComponentRec>, id: Id) -> Result<BarAt> {
        let read = self.native.read();
        let doc = read.doc();
        let timeline = doc.timeline();
        let node = timeline
            .in_order()
            .find(|node| node.id.raw() == id)
            .ok_or_else(|| Error::NotFound(format!("no timeline node with id {id}")))?;
        let label = |node: NativeId<Node>| format!("`{}` ({})", self.native_node_name(node), node.raw());
        if node.part != part {
            return Err(Error::Invalid(format!(
                "{} belongs to Part {} ({}), not to the active Part {} ({}): QymCAD 0.2 keeps one rollback marker per Part; \
                 part_select that Part first",
                label(node.id),
                words().name(&qymcad_doc::display_name(&doc, AnyId::Component(node.part))),
                node.part.raw(),
                words().name(&qymcad_doc::display_name(&doc, AnyId::Component(part))),
                part.raw()
            )));
        }
        let operations: Vec<NativeId<Node>> =
            timeline.in_order().filter(|node| node.part == part && !node.kind.code().out_of_history()).map(|node| node.id).collect();
        if node.kind.code().out_of_history() {
            let at = timeline.position(node.id).unwrap_or_default();
            let mut before = None;
            let mut next = None;
            for op in &operations {
                if timeline.position(*op).is_some_and(|p| p < at) {
                    before = Some(*op);
                } else if next.is_none() {
                    next = Some(*op);
                }
            }
            let above = before.map_or_else(|| "position:\"start\"".to_owned(), |op| format!("after {}", label(op)));
            let below = next
                .filter(|op| Some(op) != operations.last())
                .map_or_else(|| "position:\"end\"".to_owned(), |op| format!("after {}", label(op)));
            let kind = if matches!(node.kind, qymcad_doc::FeatureKind::Sketch(_)) { "sketch" } else { "datum" };
            return Err(Error::Invalid(format!(
                "the rollback marker cannot stand after {kind} {}: in QymCAD 0.2 sketches and datums are outside the history \
                 and always built, so the marker stands only after operations; the nearest positions are {above} and {below}",
                label(node.id)
            )));
        }
        Ok(if operations.last() == Some(&node.id) { BarAt::EndOf(part) } else { BarAt::After(node.id) })
    }

    pub(crate) fn body_marks_before(&self) -> BodyMarksBefore {
        let read = self.native.read();
        let marks = read.doc().body_marks();
        BodyMarksBefore(
            marks
                .bodies()
                .map(|body| {
                    let name = marks.name(body).map_or_else(String::new, |name| words().name(&qymcad_doc::shown_name(name)));
                    (body, name, marks.visibility(body) == Visibility::Shown)
                })
                .collect(),
        )
    }

    /// The marked bodies whose name or hidden tick the document no longer keeps.
    pub(crate) fn lost_body_metadata(&self, before: BodyMarksBefore) -> Vec<LostBodyMetadata> {
        let read = self.native.read();
        let marks = read.doc().body_marks();
        let kept: Vec<BodyRef> = marks.bodies().collect();
        before
            .0
            .into_iter()
            .filter(|(body, _, _)| !kept.contains(body))
            .map(|(body, body_name, visible)| LostBodyMetadata {
                body: crate::BodyId::from(qymcad_rebuild::BodyKey { node: body.node, slot: body.slot }),
                body_name,
                visible,
            })
            .collect()
    }
}
