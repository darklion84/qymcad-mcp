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
        let bodies: Vec<_> = self.result_bodies().into_iter().filter(|b| b.owner_part == Some(id.raw())).map(|b| b.body_id()).collect();
        self.edit_group("part_delete", json!({"part": id.raw()}), |s| {
            let request = OpRequest::Assembly(AssemblyOp::Delete(DeleteComponent { component: id, dependents: Cascade::WithDependents }));
            s.assembly_run(&request)?;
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
}
