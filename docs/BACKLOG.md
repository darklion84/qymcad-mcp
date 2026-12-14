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
- Mesh export (OBJ, 3MF, GLB) has no limit on triangles, memory or time: the server tessellates each body again for its
  metrics, keeps three copies of the written file in memory while joining points, and builds a JSON value per vertex
  and per triangle (`crates/engine/src/export.rs`). Bound the triangle count, or join points without the JSON round
  trip.
- Export is quadratic in places: per edge in the number of triangles on it (`forward` searches the whole run), and in
  the number of bodies (`eligible.contains`, `all.iter().find`, `refuse_clone_repeats`).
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
- Reading a sketch is quadratic in its closed contours: `sketch_detail` and the native outline list ask the app for
  the outline of each contour (`crates/engine/src/sketch/detail.rs`, `sketch/native.rs`), and the app lays out the whole
  sketch again for each one (`SketchRec::contour_outline_cut`). Measured through `sketch_import` on 0.2: 1024
  rectangles 22 s, 2048 rectangles 94 s, SVG and DXF alike. Lay the sketch out once per answer.
- The 256-character cap on a name covers the top-level `name` only: an item of `piece_names` (`split`,
  `body_boolean`) and `dimension_name` of `sketch_edit` have no length cap of their own, and `char::is_control` lets
  format characters (U+202E, U+200B) through in a `name`.
- The call log stops at 64 MiB per file with one `log_limit` record; later calls of that process leave no record.
- Log retention counts the logs of live servers started in parallel as old: past 200 files or 1 GiB, the log of a
  live but quiet server can be removed while it still writes to it.
