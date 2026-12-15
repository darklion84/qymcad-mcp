# Backlog

Known follow-ups that were consciously deferred. None is reachable as a defect today.

- `batch` closes its undo group through `state.doc()?` (`crates/mcp/src/tools/batch.rs`). No step allowed in a batch
  replaces the session, so the snapshot is always restored or finished. If one ever could, hold the session across
  execute and finish, or use a guard that finishes on drop.
- `tools/list` is within 100 bytes of its budget of 220,000 (`crates/mcp/tests/it/tools_list_budget.rs`): the next
  longer description needs a shorter one elsewhere, or a decision to raise the budget.
- The server refuses a new parameter or named dimension that differs from an existing one only by letter case (ADR
  0021), comparing by Unicode lowercase: `ss` and `ß`, or `σ` and `ς`, are not twins. QymCAD itself holds names of
  another case apart (`params::tests`), so the guard is the server's own and full case folding would not mirror the
  app. Dropping the guard to mirror the app is a decision, not a fix.

## Security audit, deferred (round S)
Found by the security audit of the 0.2 port and left for later; each is a resource or durability limit, not a way past
a path check.
- The server sets no budget of triangles, memory or time for a mesh export (the app's writers have their own format
  limits). A budget could only act when QymCAD's kernel is done, since the count of an exact body is not known before,
  and the kernel is the cost: on a curved face its time grows nearly with the square of the face's triangles (a sphere
  of 320,000 triangles at `quality: max`: 8 s; of a million: minutes and gigabytes) and its question cannot be stopped
  (QymCAD issue #446). The kernel no longer meshes a body twice (`export_meshes.rs`), at the price of one more copy of
  each mesh from the app's question to the server's; the server's own joining and writing stay unbounded.
- A mesh export of many clones is still quadratic in the app's writer: its own `repeated`
  (`qymcad-session/src/export.rs`) searches the nodes before each clone for its source. The server's `laid`
  (`export.rs`) no longer does, and cannot change the app's.
