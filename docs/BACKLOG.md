# Backlog

Known follow-ups that were consciously deferred. None is reachable as a defect today.

- `batch` closes its undo group through `state.doc()?` (`crates/mcp/src/tools/batch.rs`). No step allowed in a batch
  replaces the session, so the snapshot is always restored or finished. If one ever could, hold the session across
  execute and finish, or use a guard that finishes on drop.
- `tools/list` is within 100 bytes of its budget of 220,000 (`crates/mcp/tests/it/tools_list_budget.rs`): the next
  longer description needs a shorter one elsewhere, or a decision to raise the budget.
- Name collisions by letter case (`param_set`, named dimensions) compare with Unicode lowercase mapping, not full case
  folding, so `ss` and `ß`, or `σ` and `ς`, are not treated as twins.

## Security audit, deferred (round S)
Found by the security audit of the 0.2 port and left for later; each is a resource or durability limit, not a way past
a path check.
- The server sets no budget of triangles, memory or time for a mesh export (the app's writers have their own format
  limits). A budget could only act when QymCAD's kernel is done, since the count of an exact body is not known before,
  and the kernel is the cost: on a curved face its time grows nearly with the square of the face's triangles (a sphere
  of 320,000 triangles at `quality: max`: 8 s; of a million: minutes and gigabytes) and its question cannot be stopped
  (QymCAD issue #446). The kernel no longer meshes a body twice (`export_meshes.rs`), at the price of one more copy of
  each mesh from the app's question to the server's; the server's own joining and writing stay unbounded.
- A mesh export of many clones is still quadratic in them: `laid` (`export.rs`), as the app's own `repeated`, searches
  the nodes before each clone for its source.
- `ask_body` (`topology_read.rs`) asks the kernel again after `settle()`, for up to 30 s, with no pause of its own
  while it answers "not ready" or "busy": the shape `refresh_volumes` had before it paused between rounds.
- Undo history keeps each call's arguments whole (`history.rs`): 16 groups bound the count, not their size (a message
  is at most 8 MiB).
- A name may hold format characters (U+202E, U+200B): `char::is_control` does not count them.
- The call log stops at 64 MiB per file with one `log_limit` record; later calls of that process leave no record.
- Log retention counts the logs of live servers started in parallel as old: past 200 files or 1 GiB, the log of a
  live but quiet server can be removed while it still writes to it.
