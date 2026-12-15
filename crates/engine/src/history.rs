//! Session history and guarded native timeline deletion.

use crate::error::{Error, Result};
use crate::report::Health;
use crate::session::{Rebuild, Session, NATIVE_UNDO_CAP};
use crate::sweep::SweepLosses;
use crate::Id;
use qymcad_doc::{AnyId, DocKey, DocRev, UndoOutcome};
use qymcad_ops::{ContextPath, OpRequest};
use qymcad_settings::UndoCap;
use std::collections::VecDeque;
use std::ops::Range;

/// Retain at most this many successful modelling tool calls per open document.
pub const UNDO_LIMIT: usize = 16;

/// The most bytes (as JSON text) of a call's arguments kept in its undo group. A message is at most 8 MiB and 16 groups
/// are kept, so without it the groups could hold 128 MiB of arguments, kept only to be shown by `undo`. A call past it
/// is undone as any other; `undo` shows its arguments as `null`.
const KEPT_ARGUMENT_BYTES: usize = 256 * 1024;

// Leave one group-sized reserve for follow-up commits during native run/tick.
const NATIVE_STEP_RESERVE: usize = 512;

/// A settled native boundary and the tool metadata to commit with it.
pub struct Snapshot {
    before: Boundary,
    health: Health,
    call: Option<ToolCall>,
    created_node: Option<Id>,
    /// The Part worked in: QymCAD 0.2 keeps it in the session, outside the document and its history.
    context: ContextPath,
    /// The remembered rebuild results at the call's start, restored if the call is taken back.
    memo: RebuildMemo,
}

#[derive(Clone, Default)]
pub(crate) struct RebuildMemo {
    pub(crate) splits: crate::split::SplitMemo,
    pub(crate) sweeps: SweepLosses,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Boundary {
    key: DocKey,
    revision: DocRev,
    undo: usize,
    redo: usize,
}

#[derive(Default)]
pub(crate) struct ToolHistory {
    undo: VecDeque<Group>,
    redo: Vec<Group>,
    dropped: bool,
    editing_from: Option<usize>,
    #[cfg(test)]
    pub(crate) step_limit: Option<usize>,
    broken: bool,
}

struct Group {
    before: DocKey,
    after: DocKey,
    depths: Range<usize>,
    call: Option<ToolCall>,
    /// The Part worked in before and after the call, restored by undo and redo as the document is.
    contexts: [ContextPath; 2],
    /// Remembered rebuild results restored by undo and redo with the document (R7-3, R9-1).
    memos: [RebuildMemo; 2],
}

/// The successful modelling call represented by a history entry.
#[derive(Clone, Debug, serde::Serialize)]
pub struct ToolCall {
    pub tool: String,
    /// Localized created feature name, or a human action label when no feature was created.
    pub label: String,
    pub arguments: serde_json::Value,
}

/// Whether `arguments` written as JSON text fit [`KEPT_ARGUMENT_BYTES`]. The writing stops at the limit, so a large
/// message is not written out whole to be weighed.
fn fits_kept_arguments(arguments: &serde_json::Value) -> bool {
    struct Room(usize);
    impl std::io::Write for Room {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.checked_sub(bytes.len()).ok_or_else(|| std::io::Error::other("past the limit"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Room(KEPT_ARGUMENT_BYTES), arguments).is_ok()
}

/// Current geometry and diagnostics after a native history move.
#[derive(Debug)]
pub struct Undone {
    pub call: Option<ToolCall>,
    pub rebuild: Rebuild,
}

/// The existing timeline feature whose suppression state was requested.
#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct SuppressedFeature {
    pub id: Id,
    pub name: String,
}

/// Non-default native metadata discarded when a body record is removed by history.
#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct LostBodyMetadata {
    pub body: crate::BodyId,
    pub body_name: String,
    pub visible: bool,
}

#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct SuppressResult {
    pub feature: SuppressedFeature,
    pub suppressed: bool,
    pub changed: bool,
    /// Active-prefix outputs deliberately absent after native suppression/cascading.
    pub unbuilt: Vec<Id>,
    pub lost_body_metadata: Vec<LostBodyMetadata>,
    pub rebuild: Rebuild,
}

/// A timeline boundary, expressed without unstable numeric indexes.
#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct RollbackInfo {
    /// The Part whose marker this is: QymCAD 0.2 keeps one per Part.
    pub part: SuppressedFeature,
    pub position: &'static str,
    pub after: Option<SuppressedFeature>,
    pub next_feature: Option<SuppressedFeature>,
    pub active_nodes: usize,
    pub total_nodes: usize,
}

#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct RollbackResult {
    #[serde(flatten)]
    pub marker: RollbackInfo,
    pub changed: bool,
    pub lost_body_metadata: Vec<LostBodyMetadata>,
    pub rebuild: Rebuild,
}

impl Snapshot {
    /// Attach the caller's tool name and arguments for undo reporting.
    pub fn record_call(&mut self, tool: &str, arguments: serde_json::Value) {
        let label = match tool {
            "batch" => format!("Batch ({} steps)", arguments["steps"].as_array().map_or(0, Vec::len)),
            "param_set" => "Set parameter".into(),
            "param_delete" => "Delete parameter".into(),
            "sketch_create" => "Create sketch".into(),
            "sketch_add" => "Add sketch geometry".into(),
            "sketch_project" => "Project sketch geometry".into(),
            "sketch_constrain" => "Constrain sketch".into(),
            "sketch_remove" => "Remove sketch geometry".into(),
            "sketch_edit" => "Edit sketch curves".into(),
            "feature_delete" => "Delete feature".into(),
            _ => {
                let action = tool.replace('_', " ");
                let mut chars = action.chars();
                chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
            }
        };
        self.call = Some(ToolCall { tool: tool.into(), label, arguments });
    }

    /// Identify the feature returned by the tool, excluding auxiliary nodes created in the same call.
    pub fn record_created_node(&mut self, node: Id) {
        self.created_node = Some(node);
    }
}

impl Session {
    /// Delete a timeline node; cascade explicitly deletes its transitive dependents first.
    /// The native operation cleanup restores the consumed source body as the current result.
    /// Projection sources refuse in either mode; explicitly delete the projecting sketches first.
    pub fn feature_delete(&mut self, feature: Id, cascade: bool) -> Result<Rebuild> {
        let read = self.native.read();
        let doc = read.doc();
        let node = doc
            .timeline()
            .nodes()
            .iter()
            .find(|node| node.id.raw() == feature)
            .ok_or_else(|| Error::NotFound(format!("no feature {feature}")))?;
        let holders = qymcad_doc::RecordNodes::of(doc);
        let reads = qymcad_doc::NodeReads::of(doc, &holders);
        let mut gone = std::collections::BTreeSet::from([node.id]);
        let mut visit = vec![node.id];
        // A datum on a face, edge or vertex holds the element's topological name, not its maker's id, so the native
        // read graph does not list it as a reader (F-169: it would stand where it last stood). Count it as one.
        let named = self.datum_name_reads();
        let mut by_name = Vec::new();
        while let Some(node) = visit.pop() {
            visit.extend(reads.readers_of(node).filter(|reader| gone.insert(*reader)));
            for (datum, makers) in &named {
                if makers.contains(&node) && gone.insert(*datum) {
                    by_name.push(*datum);
                    visit.push(*datum);
                }
            }
        }
        let projecting: Vec<_> = doc
            .sketches()
            .iter()
            .filter(|sketch| {
                sketch.projections.iter().any(|projection| {
                    let body = match projection.source {
                        qymcad_doc::ProjectionSource::Edge { body, .. } | qymcad_doc::ProjectionSource::Face { body, .. } => body,
                    };
                    gone.contains(&body.node)
                })
            })
            .map(|sketch| {
                // A sketch's external id is its timeline node.
                let node = self.sketch_node(sketch.id).map_or(sketch.id.raw(), |node| node.raw());
                format!("{} ({node})", self.node_name(node))
            })
            .collect();
        if !projecting.is_empty() {
            return Err(Error::Invalid(format!(
                "feature {} is a source of sketch projections in {}; delete those sketches first (also with cascade=true)",
                self.node_name(feature),
                projecting.join(", ")
            )));
        }
        if !cascade && gone.len() > 1 {
            let dependents: Vec<_> = doc
                .timeline()
                .in_order()
                .filter(|n| n.id != node.id && gone.contains(&n.id))
                .map(|n| format!("{} ({})", self.native_node_name(n.id), n.id.raw()))
                .collect();
            return Err(Error::Invalid(format!(
                "feature {} has dependents: {}; use cascade=true to delete them too",
                self.node_name(feature),
                dependents.join(", ")
            )));
        }
        // QymCAD takes the names of the deleted values off with them (`qymcad-ops` remove.rs `remove_all`); a formula
        // that survives and reads such a name would fail. Refuse before deleting and say who reads it.
        let goes = |key: &qymcad_doc::ValueKey| {
            qymcad_doc::value_record(key).and_then(|record| holders.node_of(record)).is_some_and(|node| gone.contains(&node))
        };
        let mut readers = Vec::new();
        for named in doc.names().given().iter().filter(|named| goes(&named.key)) {
            let users: std::collections::BTreeSet<_> = qymcad_doc::value_keys(&doc)
                .filter(|entry| !goes(&entry.key))
                .filter(|entry| matches!(entry.value.input(), qymcad_doc::ValueInput::Formula(f) if f.mentions(&named.name)))
                .map(|entry| self.formula_user(&entry.key))
                .collect();
            if !users.is_empty() {
                let users = users.into_iter().collect::<Vec<_>>().join(", ");
                readers.push(format!("named dimension `{}` is used by {users}", named.name.as_str()));
            }
        }
        if !readers.is_empty() {
            return Err(Error::Invalid(format!(
                "feature {} owns names other formulas read: {}; change those first",
                self.node_name(feature),
                readers.join("; ")
            )));
        }
        let root = node.id;
        let arguments = serde_json::json!({"feature":feature,"cascade":cascade});
        let delete = |node, dependents| OpRequest::Timeline(qymcad_ops::TimelineOp::Delete(qymcad_ops::DeleteNode { node, dependents }));
        let order: Vec<_> = doc.timeline().order().to_vec();
        self.edit_group("feature_delete", arguments, |s| {
            // The datums found by name go first, latest first, each with what reads it: the native cascade does not
            // reach them. All in one server undo step.
            for datum in order.iter().rev().filter(|id| by_name.contains(id)) {
                if s.native.read().doc().timeline().node(*datum).is_some() {
                    s.edit(&delete(*datum, qymcad_ops::Cascade::WithDependents), "feature_delete", serde_json::Value::Null)?;
                }
            }
            let dependents = if cascade { qymcad_ops::Cascade::WithDependents } else { qymcad_ops::Cascade::Alone };
            s.edit(&delete(root, dependents), "feature_delete", serde_json::Value::Null)?;
            s.refresh_volumes();
            Ok(s.current_rebuild())
        })
    }

    /// Each datum's topological support makers, including ones whose bodies are past the rollback marker.
    fn datum_name_reads(&self) -> Vec<(qymcad_doc::Id<qymcad_doc::Node>, Vec<qymcad_doc::Id<qymcad_doc::Node>>)> {
        let read = self.native.read();
        let doc = read.doc();
        let derived = read.derived();
        let timeline = doc.timeline();
        let mut reads = Vec::new();
        for node in timeline.in_order() {
            let Some(datum) = qymcad_doc::DatumRec::held_by(&node.kind) else { continue };
            let refs = qymcad_doc::held_refs(doc, datum.id());
            let makers: Vec<_> = refs
                .names()
                .iter()
                .flat_map(|name| {
                    qymcad_doc::nodes_of_name(derived.names(), *name)
                        .into_iter()
                        .filter(|maker| timeline.node(*maker).is_some_and(|maker| maker.part == node.part))
                })
                .collect();
            if !makers.is_empty() {
                reads.push((node.id, makers));
            }
        }
        reads
    }
}

impl Session {
    pub(crate) fn boundary(&self) -> Boundary {
        let read = self.native.read();
        let names = read.names();
        Boundary { key: read.head().key, revision: read.head().rev, undo: names.undo.len(), redo: names.redo.len() }
    }

    /// Recovery saves remain possible if a native move did not reach its expected boundary.
    pub fn history_is_broken(&self) -> bool {
        self.history.broken
    }

    fn require_idle(&mut self) -> Result<()> {
        if self.history.broken {
            return Err(Error::Internal("native history is out of sync; reopen the document before editing".into()));
        }
        self.settle()?;
        let read = self.native.read();
        if read.sketch_scope().is_some() || read.names().gesture.is_some() {
            return Err(Error::Internal("cannot start a tool while a native sketch scope or gesture is open".into()));
        }
        Ok(())
    }

    /// Stop before the native cap can evict history, reserving room for automatic projection steps. After each step
    /// of an edit QymCAD lays the projections of every sketch that has them again, one native step per sketch, all in
    /// one `tick` the server cannot stop half way (`qymcad-session/src/lay.rs`): the reserve covers that worst case.
    pub(crate) fn check_native_step_budget(&self) -> Result<()> {
        let Some(start) = self.history.editing_from else { return Ok(()) };
        let depth = self.native.read().names().undo.len();
        let reserve = self.native_step_reserve();
        let limit = (NATIVE_UNDO_CAP as usize).saturating_sub(reserve).saturating_sub(start);
        #[cfg(test)]
        let limit = self.history.step_limit.map_or(limit, |test_limit| test_limit.min(limit));
        if depth.saturating_sub(start) >= limit {
            return Err(Error::Invalid(format!(
                "native history step budget exhausted ({limit}): QymCAD's undo history keeps {NATIVE_UNDO_CAP} steps, and after every step of this edit it may add one more for each of the {} sketches with projections; nothing was changed; save the document and open it again to start a fresh history, or split the edit into smaller calls",
                reserve - 2
            )));
        }
        Ok(())
    }

    /// The native steps kept free under the cap: one run, one lay per sketch with projections, and one more.
    pub(crate) fn native_step_reserve(&self) -> usize {
        let projecting = self.native.read().doc().sketches().iter().filter(|sketch| !sketch.projections.is_empty()).count();
        NATIVE_STEP_RESERVE.max(projecting + 2)
    }

    /// Begin a server call at a settled native history boundary.
    pub fn begin_tool_edit(&mut self) -> Result<Snapshot> {
        self.require_idle()?;
        if self.history.editing_from.is_some() {
            return Err(Error::Internal("a tool edit is already open".into()));
        }
        let before = self.boundary();
        self.history.editing_from = Some(before.undo);
        let context = self.native.read().context().clone();
        let health = self.measured_health();
        self.remember_feature_results(&health);
        let memo = self.rebuild_memo.clone();
        Ok(Snapshot { before, health, call: None, created_node: None, context, memo })
    }

    /// Validate the resulting head, then retain the whole call or take back every step it made.
    pub fn finish_tool_edit(&mut self, snapshot: Snapshot, keep: bool) -> Result<()> {
        let settled = if keep { self.settle() } else { Ok(()) };
        self.history.editing_from = None;
        let after = self.boundary();
        let validation = settled.and_then(|()| {
            if keep {
                let batch = snapshot.call.as_ref().is_some_and(|call| call.tool == "batch");
                self.check_health_at_boundary(&snapshot.health, &snapshot.memo.sweeps, batch)?;
            }
            if after.undo < snapshot.before.undo
                || (after.undo == snapshot.before.undo && after.key != snapshot.before.key)
                || after.undo >= NATIVE_UNDO_CAP as usize
            {
                return Err(Error::Internal("native history lost the tool boundary".into()));
            }
            Ok(())
        });
        if !keep || validation.is_err() {
            if let Err(rollback) = self.rollback_tool(snapshot.before) {
                return match validation {
                    Err(cause) => Err(Error::rollback_failed(cause, &rollback)),
                    Ok(()) => Err(rollback),
                };
            }
            self.work_in(&snapshot.context);
            self.rebuild_memo = snapshot.memo;
            return if keep { validation } else { Ok(()) };
        }
        // R5-14: the call's answer and doc_info after it report every body measured, whatever path the call took.
        self.refresh_volumes();
        // A call that made no native step (the same projection again, and the like) takes no undo entry and keeps the
        // redo branch: undo after it takes back the last real edit. A batch keeps its one-entry policy.
        let unchanged = after.undo == snapshot.before.undo && after.key == snapshot.before.key;
        self.observe_feature_results(!unchanged);
        if unchanged && snapshot.call.as_ref().is_none_or(|call| call.tool != "batch") {
            return Ok(());
        }
        let mut call = snapshot.call;
        if let (Some(call), Some(node)) = (&mut call, snapshot.created_node) {
            let name = self.node_name(node);
            let blank_name = call.arguments["name"].as_str().is_some_and(|name| name.trim().is_empty());
            if !blank_name && !name.trim().is_empty() && self.has_given_name(node) {
                call.label = name;
            }
        }
        if let Some(call) = &mut call {
            if !fits_kept_arguments(&call.arguments) {
                call.arguments = serde_json::Value::Null;
            }
        }
        self.history.redo.clear();
        let contexts = [snapshot.context, self.native.read().context().clone()];
        let memos = [snapshot.memo, self.rebuild_memo.clone()];
        self.history.undo.push_back(Group {
            before: snapshot.before.key,
            after: after.key,
            depths: snapshot.before.undo..after.undo,
            call,
            contexts,
            memos,
        });
        if self.history.undo.len() > UNDO_LIMIT {
            self.history.undo.pop_front();
            self.history.dropped = true;
            // Keep the native depth from saturating during a long-lived server session.
            // These are all the steps that still belong to an undoable server call.
            let first = self.history.undo.front().expect("retained calls").depths.start;
            // Native settings keep at least one step even if all retained groups are no-ops.
            let prefix = first.min(after.undo.saturating_sub(1));
            for retained in &mut self.history.undo {
                retained.depths.start -= prefix;
                retained.depths.end -= prefix;
            }
            let mut general = self.native.read().general().clone();
            general.undo_cap = UndoCap((after.undo - prefix) as u32);
            self.native.settings_changed(general.clone());
            general.undo_cap = UndoCap(NATIVE_UNDO_CAP);
            self.native.settings_changed(general);
        }
        Ok(())
    }

    /// Work in `context` again when it still stands in the document; the session keeps it otherwise
    /// (`qymcad-session/src/session.rs:192`, `context_kept`). Navigation is never a document step.
    pub(crate) fn work_in(&mut self, context: &ContextPath) {
        if self.native.read().context() != context {
            let _ = self.native.navigate(qymcad_session::ContextChange::To(context.clone()));
            // A navigation is a new revision of the session: the bodies keep their measurements (R5-14).
            self.refresh_volumes();
        }
    }

    fn has_given_name(&self, raw: Id) -> bool {
        let read = self.native.read();
        let doc = read.doc();
        doc.sketches().iter().any(|sketch| sketch.id.raw() == raw && matches!(sketch.name, qymcad_doc::Name::Given(_)))
            || doc.timeline().nodes().iter().any(|node| node.id.raw() == raw && matches!(node.name, qymcad_doc::Name::Given(_)))
            || doc.components().store().iter().any(|c| c.id.raw() == raw && matches!(c.name, qymcad_doc::Name::Given(_)))
    }

    pub(crate) fn rollback_tool(&mut self, before: Boundary) -> Result<()> {
        let result = (|| {
            let at_cap = self.boundary().undo >= NATIVE_UNDO_CAP as usize;
            loop {
                let current = self.boundary();
                if current.key == before.key && (current.undo <= before.undo || at_cap) {
                    if current.redo != before.redo || current.revision != before.revision {
                        self.history.redo.clear();
                    }
                    if current.undo != before.undo || at_cap {
                        // The document was restored, but the native history may have evicted a prefix.
                        self.history.undo.clear();
                        self.history.dropped = true;
                    }
                    self.settle()?;
                    self.refresh_volumes();
                    return Ok(());
                }
                if (!at_cap && current.undo <= before.undo) || !matches!(self.native.take_back(), UndoOutcome::Undone { .. }) {
                    return Err(Error::Internal(format!(
                        "rollback did not restore document key {:?}; current key is {:?}",
                        before.key, current.key
                    )));
                }
                self.history.redo.clear();
                self.settle()?;
                if self.boundary().undo + 1 != current.undo {
                    return Err(Error::Internal("native take_back did not remove exactly one history step".into()));
                }
            }
        })();
        if result.is_err() && self.boundary().key != before.key {
            self.history.broken = true;
        }
        result
    }

    /// A mutation with checked native diagnostics, also atomic when used without the MCP registry.
    pub(crate) fn edit(&mut self, request: &OpRequest, tool: &str, arguments: serde_json::Value) -> Result<Vec<AnyId>> {
        self.edit_group(tool, arguments, |s| {
            let health = s.measured_health();
            let made = s.run(request)?;
            s.rebind_profiles(&health.profiles)?;
            s.check_health(&health)?;
            Ok(made)
        })
    }

    pub(crate) fn edit_group<T>(
        &mut self,
        tool: &str,
        arguments: serde_json::Value,
        action: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let snapshot = if self.history.editing_from.is_some() {
            None
        } else {
            let mut snapshot = self.begin_tool_edit()?;
            snapshot.record_call(tool, arguments);
            Some(snapshot)
        };
        let result = action(self);
        if let Some(snapshot) = snapshot {
            if let Err(rollback) = self.finish_tool_edit(snapshot, result.is_ok()) {
                return Err(match result {
                    Err(error) => Error::rollback_failed(error, &rollback),
                    Ok(_) => rollback,
                });
            }
        }
        result
    }

    /// Walk all the native steps made by the last successful server call.
    pub fn undo(&mut self) -> Result<Undone> {
        self.walk_history(false)
    }

    /// Reapply the last group taken back by server undo. A later call refused after it made a native step (a result
    /// check failed) clears this branch, as QymCAD's own take-back does; the MCP server offers no redo (R7-4).
    pub fn redo(&mut self) -> Result<Undone> {
        self.walk_history(true)
    }

    fn walk_history(&mut self, redo: bool) -> Result<Undone> {
        self.require_idle()?;
        if self.history.editing_from.is_some() {
            return Err(Error::Internal("cannot navigate history during a tool edit".into()));
        }
        let start = self.boundary();
        let group = if redo { self.history.redo.last() } else { self.history.undo.back() };
        let group = group.ok_or_else(|| {
            Error::Invalid(if redo {
                "nothing to redo".into()
            } else if self.history.dropped {
                format!("history limit reached ({UNDO_LIMIT}): older calls cannot be undone")
            } else {
                "nothing to undo in this document".into()
            })
        })?;
        let (expected, target) = if redo {
            ((group.before, group.depths.start), (group.after, group.depths.end))
        } else {
            ((group.after, group.depths.end), (group.before, group.depths.start))
        };
        let steps = group.depths.len();
        let call = group.call.clone();
        let context = group.contexts[usize::from(redo)].clone();
        let memo = group.memos[usize::from(redo)].clone();
        if (start.key, start.undo) != expected || (redo && start.redo < steps) {
            return Err(Error::Invalid("this tool call is no longer reachable in native history".into()));
        }

        let moved = (|| {
            for _ in 0..steps {
                self.move_history_step(redo)?;
            }
            let end = self.boundary();
            if (end.key, end.undo) != target {
                return Err(Error::Internal(format!(
                    "native history did not reach group boundary {:?}; current key and depth are {:?}",
                    target,
                    (end.key, end.undo)
                )));
            }
            Ok(())
        })();
        if let Err(cause) = moved {
            let action = if redo { "redo" } else { "undo" };
            return match self.restore_history_start(start, redo) {
                Ok(()) => Err(Error::Invalid(format!("{action} was not completed; the document is unchanged: {cause}"))),
                Err(recovery) => {
                    self.history.broken = true;
                    Err(Error::Internal(format!(
                        "{action} failed and left the document in an intermediate state. Save under a new name and reopen the document. {cause}; {recovery}"
                    )))
                }
            };
        }
        if redo {
            self.history.undo.extend(self.history.redo.pop());
        } else {
            self.history.redo.extend(self.history.undo.pop_back());
        }
        self.work_in(&context);
        self.refresh_volumes();
        self.rebuild_memo = memo;
        self.observe_feature_results(false);
        Ok(Undone { call, rebuild: self.current_rebuild() })
    }

    fn move_history_step(&mut self, redo: bool) -> Result<()> {
        let outcome = if redo { self.native.redo() } else { self.native.undo() };
        if !matches!((redo, outcome), (true, UndoOutcome::Redone { .. }) | (false, UndoOutcome::Undone { .. })) {
            return Err(Error::Internal("native history refused a step inside a server group".into()));
        }
        self.settle()
    }

    fn restore_history_start(&mut self, start: Boundary, redo: bool) -> Result<()> {
        let mut current = self.boundary();
        let needed = if redo { current.undo.checked_sub(start.undo) } else { start.undo.checked_sub(current.undo) };
        let needed = needed.ok_or_else(|| Error::Internal("native history moved in the opposite direction".into()))?;
        for _ in 0..needed {
            self.move_history_step(!redo)?;
            let previous = current.undo;
            current = self.boundary();
            let step = if redo { current.undo.checked_add(1) } else { current.undo.checked_sub(1) };
            if step != Some(previous) {
                return Err(Error::Internal("reversing a native step did not move one position".into()));
            }
        }
        self.settle()?;
        let restored = self.boundary();
        if (restored.key, restored.undo) != (start.key, start.undo) {
            return Err(Error::Internal(format!("history recovery did not restore key {:?} at depth {}", start.key, start.undo)));
        }
        self.refresh_volumes();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The call `undo` reports for one `param_set` recorded with `arguments`.
    fn undone_arguments(arguments: serde_json::Value) -> ToolCall {
        let mut s = Session::new_part().unwrap();
        let mut snapshot = s.begin_tool_edit().unwrap();
        snapshot.record_call("param_set", arguments);
        s.param_set("w", &10.0.into()).unwrap();
        s.finish_tool_edit(snapshot, true).unwrap();
        s.undo().unwrap().call.unwrap()
    }

    /// The undo groups keep the arguments of a call only up to [`KEPT_ARGUMENT_BYTES`] of JSON text: the arguments of
    /// a call of that size are shown by `undo` as sent, a byte more and they are `null`; the tool and the label stay.
    /// Without the limit 16 groups held up to 128 MiB of arguments.
    #[test]
    fn undo_keeps_the_arguments_of_a_call_only_up_to_a_size() {
        let padded = |pad: usize| serde_json::json!({"name": "w", "pad": "x".repeat(pad)});
        let fixed = serde_json::to_vec(&padded(0)).unwrap().len();
        let fits = padded(KEPT_ARGUMENT_BYTES - fixed);
        assert_eq!(serde_json::to_vec(&fits).unwrap().len(), KEPT_ARGUMENT_BYTES);
        assert!(undone_arguments(fits.clone()).arguments == fits, "arguments of the limit's size are kept");
        let call = undone_arguments(padded(KEPT_ARGUMENT_BYTES - fixed + 1));
        assert_eq!((call.tool.as_str(), call.label.as_str(), call.arguments.is_null()), ("param_set", "Set parameter", true));
        let small = serde_json::json!({"name": "w", "value": 10});
        assert_eq!(undone_arguments(small.clone()).arguments, small);
    }

    /// D3-6 (R6-1): one step of an edit under a body that `n` sketches project makes 1 + n native steps in one call
    /// (QymCAD lays each sketch's projections again as a step of its own, `qymcad-session/src/lay.rs`): the reserve the
    /// budget keeps under the cap covers them, whatever their number.
    #[test]
    fn the_step_reserve_covers_the_projection_steps_of_one_edit() {
        let mut s = Session::new_part().unwrap();
        s.param_set("w", &10.0.into()).unwrap();
        let base = s.sketch_create(&crate::PlaneRef::Base(crate::BaseName::XY), None).unwrap();
        s.sketch_rectangle(base, &serde_json::from_value(serde_json::json!({"w":"w","h":10})).unwrap()).unwrap();
        let (body, _) = s.extrude(&serde_json::from_value(serde_json::json!({"sketch": base, "height": 5})).unwrap()).unwrap();
        let edges = s.topology(Some(crate::BodyId::Node(body)), false).unwrap().edges;
        let edge = edges.iter().find(|e| e.a[2] == 5.0 && e.b[2] == 5.0 && e.a[0] == e.b[0] && e.a[0] > 0.0).unwrap().id;
        for _ in 0..3 {
            let sketch = s.sketch_create(&crate::PlaneRef::Base(crate::BaseName::XY), None).unwrap();
            s.sketch_project(sketch, crate::BodyId::Node(body), &[crate::ProjSource::Edge(edge)]).unwrap();
        }
        assert_eq!(s.native_step_reserve(), NATIVE_STEP_RESERVE, "few sketches: the fixed reserve");
        let depth = s.native.read().names().undo.len();
        s.param_set("w", &12.0.into()).unwrap();
        let steps = s.native.read().names().undo.len() - depth;
        assert_eq!(steps, 1 + 3, "the value and one lay for each projecting sketch");
    }

    #[test]
    fn undo_boundary_mismatch_replays_the_native_steps_back_to_the_start() {
        let mut session = Session::new_part().unwrap();
        let initial = session.native.read().head().key;
        let snapshot = session.begin_tool_edit().unwrap();
        session.param_set("width", &20.0.into()).unwrap();
        session.param_set("width", &30.0.into()).unwrap();
        session.finish_tool_edit(snapshot, true).unwrap();
        let start = session.native.read().head().key;
        let history = session.native.read().names();
        // Force a boundary verification failure after the real native undo steps.
        session.history.undo.back_mut().unwrap().before = start;
        let error = session.undo().unwrap_err().to_string();
        assert!(error.contains("undo was not completed; the document is unchanged"), "{error}");
        assert_eq!(session.native.read().head().key, start);
        assert_eq!(session.native.read().names(), history);
        assert_eq!(session.params()[0].value, Some(30.0));
        assert!(!session.history_is_broken());
        session.history.undo.back_mut().unwrap().before = initial;
        session.undo().unwrap();
        assert!(session.params().is_empty());
    }
}
