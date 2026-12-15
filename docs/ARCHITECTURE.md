# Architecture

qymcad-mcp is an MCP server over the QymCAD 0.2 application core. It does not draw, solve or build geometry
itself: every modelling step is a request to QymCAD's own session, which runs the same operations as the app's
tools. The server adds what an agent needs on top: a stable tool surface, atomic calls, checks of results the app
reports as green but are not what the operation means, and file safety. Decisions are in [docs/adr/](adr/); the
session design is [ADR 0065](adr/0065-qymcad-02-session.md).

## Layers
```
MCP client (Claude, ...)
   │  JSON-RPC 2.0, one JSON object per line, over stdio
crates/mcp  (qymcad-mcp)       transport, tool registry, argument schemas (schemars), batch, call log
   │  typed Rust calls: qymcad_engine::Session methods
crates/engine  (qymcad-engine) tool semantics, the call boundary and its checks, reads of bodies/topology, files
   │  OpRequest, FileRequest, reads of the derived model, kernel questions
qymcad_session::Session        QymCAD 0.2's document, history, rebuild, jobs and file doors (git dependency)
   │
qymcad-ops, -doc, -rebuild, -occt, ...  →  QymCAD's fork of OpenCASCADE 8.0.1 (built by scripts/build-occt.sh)
```
Rules: only `engine` names QymCAD types (ADR 0001): `crates/mcp` imports `qymcad_engine` and no other QymCAD crate,
so a QymCAD upgrade touches the engine, its tests and the docs. Requests are served one at a time on one thread
(ADR 0002); the session runs in `RunMode::Inline`, and the kernel uses a two-thread pool that lives for the whole
process (`session.rs`: one OCCT factory and pool, shared by every document the process opens).

The session is isolated from the installed app: its home folder is private (under the session's scratch directory,
`<tmp>/.qymcad-mcp-<pid>-<n>`, mode 0700), autosave is off, and the language catalogue is the English one built into
the binary, so every refusal text the agent reads is QymCAD's own English wording. A scratch directory left by a dead
process is swept at the next start.

## The life of a tool call
1. `transport.rs` reads a line of at most 8 MiB (`MAX_MESSAGE_BYTES`: a longer one is dropped as it is read and
   answered with an error, a line not in UTF-8 with a parse error), parses it and calls `Registry::call`
   (`crates/mcp/src/tools/mod.rs`). Decoding the arguments holds a `name` a tool creates or sets to one rule
   (`common::name_argument`: at most 256 characters, no control characters and none that reorder or hide text
   (`rename::refused_in_name`); not for `param_delete` and `param_set`,
   whose `name` may refer to what is there: `param_set` checks a new name itself); list arguments are held to 1000 items
   (`common::listed`), sketch text to 4096 characters, a selection to 10 000 ids and parts. The elements of
   `piece_names` and `dimension_name` follow the same name rule in their tool handlers.
2. A modelling tool (the `MODELLING_TOOLS` list: 61 of the 74 tools) first opens a call boundary:
   `Session::begin_tool_edit`. Reads, document tools, `export`, `render`, `undo` and `batch` open none (`batch` opens
   its own).
3. The handler resolves names and ids and calls one engine method, which builds an `OpRequest` and runs it
   (`Session::run`: `native.run`, then `settle`, which ticks the session until the derived model is whole and belongs
   to the head revision).
4. `Registry::call` closes the boundary with `Session::finish_tool_edit(snapshot, keep)`: it keeps the call as one undo
   group, or takes every step of it back.
5. The result is JSON built from `Rebuild` (errors, warnings, notes, bodies, assembly health) plus what the tool adds.

A panic inside a handler is caught, the call is rolled back, and the server enters recovery mode: only `doc_info`,
`export`, `render` and `doc_save` to a new path stay available (ADR 0058).

## The atomic call (`history.rs`, `report.rs`)
QymCAD's session can accept a request and still end in a failed node, and it adds native history steps of its own
after an edit (it lays the projections of every sketch that has them again, one step per sketch). So a tool call is
not one native step, and a green answer is not proof. The boundary works like this:

- **Before** (`begin_tool_edit`): settle; refuse to start inside an open sketch scope or gesture. Record the native
  boundary (document key, revision, undo and redo depth), the Part worked in, the memory of splits, and a `Health`
  reading: the app's faults and per-node outcomes, and the server's own readings listed below.
- **After** (`finish_tool_edit`): settle, read `Health` again and compare it with the one before. Anything new is a
  problem: a new fault row, a node that is now failed or unbuilt (a node switched off on purpose is not), a rebuild
  that ended otherwise, and the server's checks of results the app builds green: a `body_boolean` that changes its
  piece count, a datum axis that moved onto another face, a split that no longer splits, a revolve axis off its
  sketch plane, a sweep path that lost edges, a joint the mechanism cannot hold, a hole site without a bore, a stored
  selection that narrowed, an operation left short of its profile contours, an array or sketch pattern past its limit
  (`report.rs` `checked_health`, `result_checks.rs`, `profile_rebind.rs`). Any problem refuses the call with one line
  per problem.
- **Rollback**: on a refusal, or when the tool itself failed, `rollback_tool` takes native steps back one at a time with
  `take_back` until the document key is the one recorded, checking that each call removed exactly one step. If it
  cannot restore the key the history is marked broken: editing stops and `doc_save` accepts only a new path.
- **Commit**: a call that made native steps becomes a `Group` (key before and after, the range of native steps, the
  call's tool name and arguments, the Part worked in, the split memory; arguments past 256 KiB of JSON text are not
  kept, `undo` shows them as `null`). The server keeps the last 16 groups
  (`UNDO_LIMIT`); the native undo cap is set above that (`NATIVE_UNDO_CAP`, 17 × 512 steps) and trimmed as groups
  fall off the front. An edit stops before the native history could evict its own boundary
  (`check_native_step_budget`), keeping room for the follow-up projection steps.
- **Undo** walks the native steps of the last group one by one and verifies the key and depth it reaches; on a
  mismatch it replays back to the start. The engine also supports redo of a group; no MCP tool exposes it. A call that
  changes nothing adds no group. A native `take_back` drops a native redo branch and does not roll back QymCAD's id
  allocator.
- **Nesting**: inside an open boundary a handler's own `edit_group` only joins it. `batch` relies on this: it opens one
  boundary, runs its steps' handlers one after another, and keeps or takes back all of them as one group.

## Reading bodies, volumes and topology
- Current result bodies are the derived bodies not consumed by a later node; a body is addressed by `BodyKey`
  (node, slot), on the wire a node id, or `{"node": n, "slot": k}` for further outputs (`body_id.rs`).
- Exact measurements are asked from the kernel after a call, only for bodies whose display build changed
  (`refresh_volumes`, cached per build): volume, exact bounding box, and shell and solid counts (the sealed-void
  warning). A sheet has volume 0; a mesh body has no exact volume or box. `area_mm2` is the sum of the display mesh's
  triangles and `bbox_world` is that mesh placed by the Part's world transform, so both are mesh values.
- `topology` (`topology_read.rs`) joins the display data of the body (edges, junction kinds, neighbour faces) with
  kernel questions for exact edge geometry and cylinder face points. Ids are QymCAD's persistent names.

## References to faces and edges
QymCAD 0.2 names faces, edges and vertices by 64-bit hashes of how they were made (`NameId`). The wire form is a
decimal string (`TopoId` in `topology.rs`; a JSON number is refused because clients lose bits past 2^53). A name is
valid for one body and is read again after each feature.

A selection (`Sel`; the grammar is in `docs/TOOLS.md` under `select`) is lowered by `selection.rs` to a native query
(`TopoQuery`) or to picks. `facing`, `kind`, `along` and edge `extreme`/`largest` are resolved at once and stored as
the names found, because the app's own query for them can drift (for example `facing` is judged on a face's mean
mesh normal, so a rounded face could land in it; the server keeps planar faces only). Other descriptions stay
queries that the app evaluates again on every rebuild. Before anything is stored, explicit ids must be current
elements of the addressed body, and picks must resolve back to themselves (`check_ids`, `picks_hold`): the app's
resolver would otherwise carry a missing name to another element or drop it. A name shared by more than one native
element is reported as `ambiguous_id`, and face selections that use it are refused.

## Sketches and profile rebinding
`sketch/` draws through the app's own requests, then adds independent driving dimensions so a sketch is fully defined
unless the caller asks for `dimensioned: false` (`draw_native.rs`, `draw_figures.rs`, `entities.rs`, `figures.rs`,
`splines.rs`, `text.rs`). `constrain_native.rs` translates the tool's reference grammar to native points and curves,
and `constrain.rs` refuses a constraint that would over-constrain. Curve edits (trim, extend, break, offset, corners,
mirror point, construction) and sketch patterns report what they created and removed. A sketch's id is its timeline
node's id. `dimensions.rs` maps every dimension selector to a native `ValueKey` and edits values through
`ValueOp::SetValue`.

QymCAD 0.2 lays the copies of a sketch pattern again, with new ids, whenever its count or step changes, and an
operation built on them keeps the ids of the old contours and falls back to the source alone. `profile_rebind.rs`
takes each profile up again by pattern instance, in the same call, with the app's own `FeatureOp::Change`. An edit
that still leaves an operation without profile contours, or a driven projection without its source edges, is refused
by the boundary checks.

## Files (`files.rs`)
- **Open** (`Session::open`): the path is resolved (`canonicalize`: a link at the end of the given path is followed
  here; `doc_open`'s path check refuses one before) and must be a regular file; its bytes are read once, at most 1 GiB
  (`MAX_DOCUMENT_BYTES`), without following a link at the end of the resolved path and without waiting on a FIFO.
  Every zip entry is then unpacked once and counted, not kept: an entry past 256 MiB, 2 GiB in all or more than 65 536
  entries (counted by directory-record signatures in the bytes, and by what any ZIP64 end record declares, before the
  zip library reads the directory) is refused (`refuse_unpacking_past_limits`), because QymCAD keeps what it unpacks and drops a cache entry it
  cannot read rather than refusing the file. A document whose embedded STEP holds external references is refused (the
  bundle is read for that with the 256 MiB entry limit). QymCAD then opens a **private copy of exactly those bytes** in a fresh
  session, so a file changed after the check is not what the app reads; the document keeps the path it was given. A
  native question about unsaved work is answered "discard". The upgrade notes of a file brought from an earlier format
  (`upgrade-brought`, `upgrade-brought-left-out`) become `notes` of the result, and the source path is remembered as an
  upgraded file. The first body-producing node is remembered as the document's lineage.
- **Save** (`save_with_overwrite`): the native job saves into a private staging directory, never at the destination
  (the app's own save removes an autosave beside its destination; this one leaves it alone). Then `publish` moves the
  file: everything that can run out of space or cross volumes (the new file, a copy of the previous one, and for an
  upgraded file a copy of the original) is prepared in a directory beside the target first, and only renames and one
  hard link are left. The previous file becomes `<name>.qcad.bak` on every overwrite, replacing the `.bak` of the save
  before (one generation); the first save over an upgraded
  file also leaves the original as `<name>.qcad.pre-0.2.bak`, kept if it already exists. If a later step fails, the
  steps already taken are undone, and the error names any backup left changed when the undoing fails too. The
  target's permissions are kept.
- **Guards**: an empty document does not replace a file that holds bodies or authored content unless `allow_empty`; a
  pathless save needs the same model to be there (the lineage check) unless `overwrite`; a broken history saves only
  to a new path; symbolic links are refused for the file and for its `.bak` companions (`tools/common.rs`).

## Import, export, render
- **Import** (`import_files.rs`, `import_tool.rs`, `mesh_import.rs`, `mesh_recognise.rs`, `sketch_import.rs`): the
  server reads the file once under a byte limit (STEP/IGES 64 MiB; mesh 16 MiB with its side files; a 3MF's expansion
  64 MiB and at most 200 000 triangles over all pieces read, placements counted; DXF/SVG 16 MiB, a compressed SVG
  within 16 MiB once decompressed), stages exactly those bytes privately, and lets the app's
  import job read the staged copy. The app asks questions (the unit factor of a model, the plane of a drawing); the
  server answers from the tool's arguments, and a question it cannot answer is dropped and the call refused, so
  nothing is left waiting. A STEP file with external references is refused, because the app's reader would open the
  files they name past the checked path. A mesh is first read by the app's reader with the server's caps and a guard
  on the side files it names (`.mtl` beside an OBJ, `.bin` beside a glTF), each counted toward the 16 MiB every time
  it is named. An SVG is checked before the app's reader (usvg) sees it (`svg_guard.rs`): decompressed within the
  limit, then read once, linearly and without a tree, as roxmltree reads it; what that pass cannot read is refused,
  entities may hold no markup, elements nest at most 1024 levels below the outermost, and an `image` or `feImage`
  must name a `data:` URL (header at most 256 bytes) of any type but `image/svg+xml` and `text/plain`, since usvg
  would read any other path itself (an `#id` included). The zip of a 3MF or zipped AMF is counted before the reader
  opens it (`files::zip_directory_within`, as for `doc_open`). `recognise` turns a mesh body into a solid
  with the app's own recognition (`MeshRecognised`, `MeshSolid`) and refuses a result that is not one closed solid.
- **Export** (`export.rs`): shown bodies, placed in the world, are written by the app's writers into private staging
  in the session's temporary folder and then renamed over the target (copied first into a directory beside the target
  when it is on another volume). An existing file is replaced without a `.bak`, and its permissions are not kept. A
  `bodies` list is honoured by hiding the other bodies with one native visibility step and taking that step back
  afterwards, on success and on failure. QymCAD writes every point once per face in the mesh formats, which slicers
  read as open edges: for OBJ, 3MF and GLB the server joins each body's coincident points (`weld`), after checking
  against the app's own file that it laid the nodes the way the app did. The kernel meshes each exact body once per
  mesh export: the session's kernel is opened through `export_meshes.rs`, which keeps what the kernel answered the
  app's writer and gives it to the server's own question for the same mesh (a clone the app writes as its source
  placed again is meshed for the server alone). It refuses a file that would hold a clone of a several-body Part
  together with its source (the app writes every such body as the source's first), and any document with a
  regeneration error.
- **Render** (`render.rs`, `output_bodies.rs`): the app's scene, camera and CPU renderer draw the shown bodies in a
  standard view; the server only chooses the inputs.

## Assemblies
`assembly.rs` makes, enters, places and grounds root-child Parts through the app's assembly requests; `joints.rs` makes
Rigid, Slider and Revolute joints on two connectors the app creates for them, sets drives and limits as typed values,
and deletes joints with their connectors; `mechanism.rs` reads what the solve left (placements, readings, limits,
health) for `assembly_info` and the boundary checks; `instances.rs` is the app's Make a clone and Copy then Paste of a
Part; `part_delete.rs` is the tree Delete of a Part. Nothing is solved in the server: positions are the app's. The
boundary refuses an edit after which a joint is in conflict, or stands on something that is gone. The Part worked in
is kept by the session outside the document and its history; the server restores it on undo and after a refused call.

## Engine modules (`crates/engine/src`)
| Module | Owns |
|---|---|
| `lib.rs` | the facade's exports; `QYMCAD_VERSION`, kept to the workspace version without its server fix number by a test |
| `session.rs` | `Session`: the native session, process-wide kernel runtime, scratch and home, `settle`, `run` |
| `history.rs` | call boundary, rollback, undo groups, step budget, `feature_delete` with its dependency closure |
| `report.rs` | `Rebuild` and `BodyInfo` wire forms, `Health` and its comparison, kernel measurements of bodies |
| `result_checks.rs` | checks of results the app builds green but wrong, keyed by node and finding |
| `profile_rebind.rs` | profiles across a relaid sketch pattern; edits that strand a profile or a projection |
| `files.rs` | open of a private copy, staged save and publish, backups, scratch directories, lineage and empty-save guards |
| `export.rs` | export through the app's writers, selection by visibility, weld of coincident points, clone guard |
| `export_meshes.rs` | the kernel's export meshes kept for the length of one export, so each exact body is meshed once |
| `import_files.rs`, `import_tool.rs`, `mesh_import.rs`, `mesh_recognise.rs`, `sketch_import.rs` | file reads under limits, the import door and its questions; STEP/IGES, mesh pieces, recognition, DXF/SVG |
| `render.rs`, `output_bodies.rs` | PNG pictures with the app's renderer; which bodies the output tools draw |
| `info.rs`, `params.rs`, `dimensions.rs`, `value.rs`, `error.rs` | `doc_info`, parameters, dimension selectors and edits, `Num` (a number or an expression), errors |
| `body_id.rs`, `topology.rs`, `topology_read.rs`, `selection.rs` | body addresses, `TopoId` and the selection grammar, topology reads, lowering to native queries |
| `sketch.rs`, `sketch/*` | sketches, drawing, constraints, curve edits, patterns, projections, text |
| `features.rs`, `native_features.rs` | the extrude arguments; native extrude, datum plane and fillet records |
| `modifiers.rs`, `native_finish.rs`, `native_hole.rs`, `hole_sketch.rs`, `face_edits.rs` | argument types and entry points of fillet, chamfer, shell, hole (face and sketch points), push face, draft, thicken, remove face, and their re-picks |
| `revolve.rs`, `sweep.rs`, `thread.rs`, `primitive.rs` | revolve, sweep and loft, threads, primitives |
| `patterns.rs`, `copies_keys.rs`, `move_body.rs`, `body_boolean.rs`, `split.rs`, `split_face.rs` | arrays and mirror, their `dimension_set` keys, move, booleans, split, split faces |
| `datum_point.rs`, `datum_axis.rs` | datum points and axes |
| `surfaces.rs`, `sheet_joins.rs` | sheet bodies: face copy, offset surface, patch; replace face, stitch, trim |
| `rollback.rs`, `suppress.rs`, `reorder.rs`, `rename.rs`, `appearance.rs`, `measure.rs` | rollback marker, feature switch, reorder, labels, body visibility and Part colour, the app's ruler |
| `assembly.rs`, `joints.rs`, `mechanism.rs`, `instances.rs`, `part_delete.rs` | Parts, joints, mechanism reads, clones and copies, Part deletion |
| `*_tests.rs`, `test_scratch.rs` | unit tests that need native state the public API hides; the per-process test scratch directory |

## MCP layer (`crates/mcp/src`)
| Module | Owns |
|---|---|
| `main.rs` | arguments (`--version`, `--dump-tools`); stdout moved off fd 1 so kernel output cannot reach the protocol (ADR 0005; the one audited `unsafe`) |
| `transport.rs` | MCP over stdio, newline-delimited JSON-RPC: `initialize`, `ping`, `tools/list`, `tools/call`; protocol revisions 2025-06-18, 2025-03-26, 2024-11-05 |
| `lib.rs` | the `initialize` instructions for the agent; the check of the installed QymCAD.app release against the pin |
| `calllog.rs` | the per-process JSONL call log (ADR 0018) |
| `tools/mod.rs` | `Registry`, `Tool`, `State`, the `MODELLING_TOOLS` list, argument decoding, panic recovery, `docs/TOOLS.md` generation |
| `tools/*.rs` | one module per group of tools: document, parameters, sketches (edit, pattern, import), features, datums, primitives, thread/boolean/split (`print.rs`), import, mesh import, recognise, export and render, history, rename, appearance, assemblies, topology and select, measure, batch |

- **Registry**: each group exposes `tools()`; a tool is a name, a description, a JSON schema derived from its argument
  struct with `schemars`, a handler, and a `mutating` flag set from `MODELLING_TOOLS`. Argument structs deny unknown
  fields and every field has a doc comment, which becomes the description the model reads. A tool failure is an
  `Err(String)`, shown to the model with `isError`. Schemas are trimmed of generator noise (`compact_schema`).
- **Leniency**: where the schema expects an object or an array, a JSON string holding one is decoded
  (`decode_structured_strings`), except inside opaque selection and axis objects, which keep their strings.
- **`batch`**: 1 to 200 steps, each a modelling tool and its arguments, validated with that tool's own argument struct
  before anything runs, then run in order under one boundary. A failed step takes back the whole batch; a successful
  one is a single undo entry. Reads, document tools, undo and nested batches are refused. The list of allowed tools in
  its description is generated from the registry.
- **Paths**: `checked_path` allows only the extensions of the tool's format, resolves relative paths against the
  working directory, confines them to `QYMCAD_MCP_ROOT` when it is set, and refuses symbolic links (see
  [SECURITY.md](SECURITY.md)).
- **Call log**: see the README and ADR 0018.

### Input paths
A font (`sketch_add` text) is read by the server with its own checks: the path must be a regular file before it is
opened (a FIFO, device or directory is refused without blocking on the open), the opened descriptor is checked again,
and the bytes are read from it under the size limit (64 MiB). A `sketch_import` source (16 MiB) is read as
`read_checked` reads, keeping its own refusal texts. Documents, STEP/IGES and mesh files go through `read_checked`
(`import_files.rs`), which also refuses a symbolic link at the end, opens with `O_NOFOLLOW | O_NONBLOCK` (the values
of each platform; a platform without them listed does not build) and compares the device and inode of the opened
file with the path it checked. Known
limitation: another process that swaps the path or a parent directory between the check and the open is not guarded
against; the check on the open descriptor still refuses anything that is not a regular file. For the font, opened
without `O_NONBLOCK`, a FIFO swapped in at that moment can block the open; the other reads do not wait on one.

## Testing
Tests need the kernel: run `scripts/build-occt.sh` first. `scripts/check.sh` is the gate before every commit:
`cargo fmt --check`, `clippy -D warnings`, and `cargo test --workspace`.
- **Unit tests** (`#[cfg(test)]` in `crates/*/src`): helpers and rules that need no tool call, and checks of native
  state the public API does not show (document keys, native history depth).
- **Golden tests** (`crates/engine/tests/it/golden_*.rs`): every modelling feature builds a part through the engine
  and checks volume, bounding box, faces or names against a hand-computed or reference value. They are what catches
  a QymCAD regression. Fixtures written by QymCAD 0.1.x are in `crates/engine/tests/fixtures`.
- **Probes of QymCAD behaviour** (`findings_recheck.rs`, `findings_sketch.rs` and the regression files beside them in
  `crates/engine/tests/it/`): each pins what QymCAD does today for an entry of [FINDINGS.md](FINDINGS.md) and says what
  an older release did. A red probe after an upgrade may be a defect that was fixed upstream.
- **Protocol tests** (`crates/mcp/tests/it/`): the server binary is spawned and driven over stdio (`protocol.rs`,
  `batch_protocol.rs`), and tool groups are driven through the registry. `calllog.rs` covers the log. Tests that spawn
  the binary set `QYMCAD_MCP_LOG=off`, except the isolated call-log tests. `docs_fresh.rs` fails when `docs/TOOLS.md`
  is stale: regenerate it with `cargo run -p qymcad-mcp -- --dump-tools > docs/TOOLS.md`.
- Each crate has one integration binary (`it`); each file is a module listed in `it/main.rs`, so a new test file must be
  added there. Run one module with `cargo test -p qymcad-engine --test it <module>::`, or the unit tests with
  `cargo test -p qymcad-engine --lib`.
- Tests share one scratch directory per process (`test_scratch.rs`), swept when its process is gone.

## `legacy/engine-0.1.1`
The engine of the 0.1.1 server, kept as a reference for the behaviour the 0.2 engine has to preserve (messages,
guards, finishing rules). It is outside the workspace (`exclude` in the root `Cargo.toml`), it does not build, and
nothing in it is edited; `legacy/README.md` says it is deleted when the port is finished. Code and tests were moved
from it into `crates/engine` and rewritten against the QymCAD 0.2 session.

## What the tools do not expose
QymCAD 0.2 can do more than the tools show. Checked against the tool list and schemas:
- There is no redo; `undo` goes back through the last 16 calls.
- Nested assemblies, joint kinds other than Rigid, Slider and Revolute, and relations are not exposed.
- `linear_array` and `circular_array` copy the whole body; the app's feature pattern is not exposed.
- `fillet` takes one radius for the whole selection.
