//! Session history and guarded native timeline deletion.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::Id;

/// Retain at most this many successful modelling tool calls per open document.
pub const UNDO_LIMIT: usize = 16;

/// A restore point of an open document. Stage 1a: the document state lives in QymCAD 0.2 and is not held here yet,
/// only what the MCP layer records about the call.
pub struct Snapshot {
    call: Option<ToolCall>,
    created_node: Option<Id>,
}

/// The successful modelling call represented by a history entry.
#[derive(Clone, Debug, serde::Serialize)]
pub struct ToolCall {
    pub tool: String,
    /// Localized created feature name, or a human action label when no feature was created.
    pub label: String,
    pub arguments: serde_json::Value,
}

/// Restored geometry and diagnostics, without regenerating the exact retained B-reps.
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
    pub body: Id,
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

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Start a modelling tool call on independent shapes, retaining the original handles for rollback/undo.
    pub fn begin_tool_edit(&mut self) -> Result<Snapshot> {
        Err(Error::NotPorted("begin_tool_edit"))
    }

    // PORT-STUB
    /// End a tool call. Failures restore exact state and never consume an undo entry.
    pub fn finish_tool_edit(&mut self, snapshot: Snapshot, success: bool) {}

    // PORT-STUB
    /// Delete a timeline node; cascade explicitly deletes its transitive dependents first.
    /// The native operation cleanup restores the consumed source body as the current result.
    /// Projection sources refuse in either mode; explicitly delete the projecting sketches first.
    pub fn feature_delete(&mut self, feature: Id, cascade: bool) -> Result<Rebuild> {
        Err(Error::NotPorted("feature_delete"))
    }

    // PORT-STUB
    /// Set a body-producing feature's native suppression flag. A successful modifier bypass keeps
    /// its output id; base suppression deliberately leaves its dependent bodies unbuilt.
    pub fn feature_suppress(&mut self, feature: Id, suppressed: bool) -> Result<SuppressResult> {
        Err(Error::NotPorted("feature_suppress"))
    }

    // PORT-STUB
    /// Move the native history marker after a timeline node, or to start/end. A changed marker
    /// owns one undo boundary unless called inside a tool/batch. Every rebuild error refuses the
    /// move, restoring the original recipe, live B-reps and diagnostics without a repair rebuild.
    pub fn history_rollback(&mut self, after: Option<Id>, position: Option<&str>) -> Result<RollbackResult> {
        Err(Error::NotPorted("history_rollback"))
    }

    // PORT-STUB
    /// Restore the last successful modelling tool call, without regenerating the retained geometry.
    /// Precondition: the current thread must not hold `qymcad_kernel::kernel_gate()`;
    /// restored body metrics acquire the gate internally.
    pub fn undo(&mut self) -> Result<Undone> {
        Err(Error::NotPorted("undo"))
    }
}
