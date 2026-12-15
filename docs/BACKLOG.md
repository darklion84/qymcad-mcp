# Backlog

Known follow-ups that were consciously deferred. None is reachable as a defect today.

- `batch` closes its undo group through `state.doc()?` (`crates/mcp/src/tools/batch.rs`). No step allowed in a batch
  replaces the session, so the snapshot is always restored or finished. If one ever could, hold the session across
  execute and finish, or use a guard that finishes on drop.
- A compact `batch` step entry takes `rebuild.notes` in place of a tool's top-level `notes` when both exist.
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
- Export is quadratic in the number of bodies (`eligible.contains`, `all.iter().find`, `refuse_clone_repeats`).
- `render` and `export` with `bodies` resolve each listed body with linear searches (`output_bodies.rs`, `render.rs`):
  the work is list length × results × timeline nodes, and the list has no limit and may repeat a body.
- `select` finds each matched row by a linear search, and `evaluate_selection` counts the faces of a name per match;
  `topology` with `adjacency` walks every native line for every face before `limit` is applied, and `limit` has no
  upper bound (`tools/topology.rs`, `selection.rs`, `topology_read.rs`). On a body of 10^5 faces (a `linear_array` of
  1000 copies) that is about 10^10 steps. Index rows by id and edges by face, and cap `limit`.
- `refresh_volumes` (`report.rs`) asks the kernel again without a pause while it answers "not ready" or "busy", for
  up to 30 s, and then drops the volume with a warning.
- Undo history keeps each call's arguments whole (`history.rs`): 16 groups bound the count, not their size (a message
  is at most 8 MiB).
- A name may hold format characters (U+202E, U+200B): `char::is_control` does not count them.
- The call log stops at 64 MiB per file with one `log_limit` record; later calls of that process leave no record.
- Log retention counts the logs of live servers started in parallel as old: past 200 files or 1 GiB, the log of a
  live but quiet server can be removed while it still writes to it.
