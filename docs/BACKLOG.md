# Backlog

Known follow-ups that were consciously deferred. None is reachable as a defect today.

- `batch` closes its undo group through `state.doc()?` (`crates/mcp/src/tools/batch.rs`). No step allowed in a batch
  replaces the session, so the snapshot is always restored or finished. If one ever could, hold the session across
  execute and finish, or use a guard that finishes on drop.
- A compact `batch` step entry takes `rebuild.notes` in place of a tool's top-level `notes` when both exist.
- Name collisions by letter case (`param_set`, named dimensions) compare with Unicode lowercase mapping, not full case
  folding, so `ss` and `ß`, or `σ` and `ς`, are not treated as twins.
