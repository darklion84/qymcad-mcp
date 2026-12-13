//! The app's tree Delete of a Part (`AssemblyOp::Delete` with its dependents, `qymcad-ops/src/tree_doors.rs:164`): the
//! Part with what it holds and every joint that touches it; the session leaves a Part it worked in for the root
//! (`qymcad-session/src/session.rs:192`). One undo step.

use crate::assembly::PartRef;
use crate::error::Error;
use crate::error::Result;
use crate::info::clone_source;
use crate::session::Session;
use qymcad_doc::AnyId;
use qymcad_ops::{AssemblyOp, Cascade, DeleteComponent, OpRequest};
use serde_json::{json, Value};

impl Session {
    /// The app's tree Delete of a root-child Part with everything it holds. Refused: the root, a nested Part, a Part
    /// that clones repeat (the 0.1.1 rule, F-154: QymCAD 0.2 would take the clones with it).
    pub fn part_delete(&mut self, part: &PartRef) -> Result<Value> {
        if matches!(part, PartRef::Root { root: true }) || self.resolve_part(part).ok() == Some(self.native.read().doc().root().raw()) {
            return Err(Error::Assembly("the root assembly cannot be deleted".into()));
        }
        let id = self.root_child(part)?;
        let (clones, joints, connectors) = {
            let read = self.native.read();
            let doc = read.doc();
            let clones: Vec<_> =
                doc.components().store().iter().filter(|c| clone_source(&doc, c.id) == Some(id)).map(|c| c.id.raw()).collect();
            let owner = |c| doc.connector(c).map(|c: &qymcad_doc::ConnectorRec| c.owner);
            let joints: Vec<_> =
                doc.joints().iter().filter(|j| owner(j.first) == Some(id) || owner(j.second) == Some(id)).map(|j| j.id.raw()).collect();
            let connectors: Vec<_> = doc.connectors().iter().map(|c| c.id.raw()).collect();
            (clones, joints, connectors)
        };
        if !clones.is_empty() {
            return Err(Error::Assembly(format!("part {} is the source of clones {clones:?}; delete the clones first (F-154)", id.raw())));
        }
        self.refuse_built_on_elsewhere(id)?;
        let bodies: Vec<_> = self.result_bodies().into_iter().filter(|b| b.owner_part == Some(id.raw())).map(|b| b.body_id()).collect();
        self.edit_group("part_delete", json!({"part": id.raw()}), |s| {
            let request = OpRequest::Assembly(AssemblyOp::Delete(DeleteComponent { component: id, dependents: Cascade::WithDependents }));
            let reached = s.solved_poses();
            s.assembly_run(&request)?;
            s.keep_solved_poses(reached)?;
            let read = s.native.read();
            let doc = read.doc();
            let left: Vec<_> = doc.connectors().iter().map(|c| c.id.raw()).collect();
            let removed: Vec<_> = connectors.iter().filter(|c| !left.contains(c)).collect();
            let unused: Vec<_> = doc
                .connectors()
                .iter()
                .filter(|c| {
                    c.life == qymcad_doc::ConnectorLife::OfJoint && !doc.joints().iter().any(|j| j.first == c.id || j.second == c.id)
                })
                .map(|c| c.id.raw())
                .collect();
            let gone = |raw: &u64| !doc.joints().iter().any(|j| j.id.raw() == *raw);
            if !joints.iter().all(gone) || doc.holds(AnyId::Component(id)) {
                return Err(Error::Internal("QymCAD kept a record of the deleted Part".into()));
            }
            Ok(json!({
                "removed": {"part": id.raw(), "bodies": bodies, "joints": joints, "connectors": removed},
                // QymCAD 0.2 takes a connector made for a joint with its last joint (`qymcad-ops/src/remove.rs`,
                // `orphaned_connectors`); a leftover here would be a native record no joint uses.
                "native_leftovers": {"connectors": unused, "formulas": []},
                "active_component": read.context().active().map(qymcad_doc::Id::raw),
                "placements": s.placements(), "diagnostics": s.mechanism_health(), "changed": true,
            }))
        })
    }

    /// R5-4: the tree Delete with its dependents (`Cascade::WithDependents`) also takes what other Parts only READ of this
    /// one (a projection of its edges, a sketch on its face, and all built on them); the app asks before it does. The
    /// server refuses and names them: exactly what QymCAD's own question would list (`qymcad_ops::built_on`).
    fn refuse_built_on_elsewhere(&self, id: qymcad_doc::Id<qymcad_doc::ComponentRec>) -> Result<()> {
        let read = self.native.read();
        let doc = read.doc();
        let taken = qymcad_ops::built_on(doc, &[AnyId::Component(id)]);
        let taken_by = |node: &qymcad_doc::Node| {
            taken.contains(&AnyId::Node(node.id)) || qymcad_doc::held_by(&node.kind).is_some_and(|held| taken.contains(&held))
        };
        // A sketch that stays but loses curves it holds (a projection of the Part's edges) is named with them.
        let sketches: std::collections::BTreeSet<_> = taken.iter().filter_map(|record| doc.sketch_of(*record)).collect();
        let loses = |node: &qymcad_doc::Node| matches!(node.kind, qymcad_doc::FeatureKind::Sketch(sketch) if sketches.contains(&sketch));
        let listed: Vec<String> = doc
            .timeline()
            .in_order()
            .filter(|node| taken_by(node) || loses(node))
            .map(|node| {
                let part = crate::session::words().name(&qymcad_doc::display_name(&doc, AnyId::Component(node.part)));
                let what = if taken_by(node) { "" } else { "the curves it takes from it in sketch " };
                format!("{what}{} ({}) in Part {part}", self.native_node_name(node.id), node.id.raw())
            })
            .collect();
        if taken.is_empty() {
            return Ok(());
        }
        let listed = if listed.is_empty() { format!("{} records", taken.len()) } else { listed.join(", ") };
        Err(Error::Assembly(format!(
            "other Parts build on Part {}: {listed}; QymCAD 0.2 would delete them with it, so part_delete is refused and the document is unchanged; delete or rebuild those first (feature_delete), then delete the Part",
            id.raw()
        )))
    }
}
