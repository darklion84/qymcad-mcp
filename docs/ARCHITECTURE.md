# Architecture

## QymCAD 0.2 port, stage 1b

Only the document, parameter and session-history paths have moved to the new API. The descriptions of the
0.1.1 engine below are historical reference for the remaining port stages.

| Engine module | Owns |
|---|---|
| `session.rs` | Native Inline session, process-wide OCCT factory and thread pool, isolated Home, English catalogue, and job settling |
| `history.rs` | Tool boundary, checked native rollback, grouped undo/redo, and retained tool call metadata |
| `files.rs` | Native open, private SaveAs staging and publication, user path, migration note, and the saved lineage guard |
| `info.rs` | Document, timeline and component snapshots, and numeric/name resolution |
| `report.rs` | Native faults, node outcomes, result bodies, exact kernel volume, and display-mesh area and bounds |
| `params.rs` | Native parameter requests, exact name policy and expression-use checks |

The registry propagates rollback errors even if the tool handler already returned an error. The engine
exposes grouped redo. The existing MCP tool list is frozen at this stage. See
[ADR 0065](adr/0065-qymcad-02-session.md).

### Input paths

A font (`sketch_add` text) and a `sketch_import` source are read by the server itself: the path must be a regular
file before it is opened (a FIFO, device or directory is refused without blocking on the open), the opened descriptor
is checked again, and the bytes are read from it with the size limit. Known limitation: another process that swaps
the path or a parent directory between the check and the open is not guarded against; the check on the open
descriptor still refuses anything that is not a regular file, but a FIFO swapped in at that moment can block the open.

## Layers
```
MCP client (Claude, ...)
   │  JSON-RPC over stdio
crates/mcp  (qymcad-mcp)      transport, tool registry, argument schemas (schemars), result formatting
   │  typed Rust calls
crates/engine (qymcad-engine) Session: one open document; Parts/joints, params, sketches, features, topology, export, render
   │  QymCAD API
qymcad-core / -io / -kernel   (git dependency, pinned tag — ADR 0003; -testkit in tests only)
   │
OpenCASCADE (dylibs, Homebrew)
```
Rules: only `engine` touches QymCAD (ADR 0001); the process is single-threaded and synchronous (ADR 0002).

## Engine modules (`crates/engine/src`)
| Module | Owns |
|---|---|
| `session.rs` | `Session` (one `Project` + live `Shape`s + path); `rebuild()`; `atomic()` / `transact()`; result bodies; name/id resolution |
| `assembly.rs` | Typed Part/joint refs; root-child Part creation/navigation/placement/grounding; planar Rigid/Slider FaceCenter connectors; absolute numeric/formula drive and release; native assembly inspection, affected-state guards and shared acceptance (ADR 0051) |
| `params.rs` | parameters: case-sensitive names with case-twin refusal (ADR 0021), evaluation, propagation to sketches and features (F-002), usage lookup |
| `sketch.rs` | sketches on base/datum planes or faces; persisted datum placement/ancestor-driver dependencies (F-017/F-113, ADR 0007/0031); rect/circle; driven edge/face projections and state inspection (F-109); pinning; `sketch_edit` (rebuild dependents); settled solve |
| `sketch/entities.rs` | line, polyline, arc, polygon, slot: QymCAD adders + independent driving dimensions |
| `sketch/constrain.rs` | `sketch_constrain` (constraints, dimensions, over-constraint refusal), entity/constraint removal |
| `sketch/detail.rs` | `SketchDetail`: entities, points (frame roles), constraints for the agent |
| `sketch/splines.rs`, `sketch/figures.rs` | native interpolation splines, ellipses/arcs and rotated rectangle figures, with independent formula dimensions |
| `sketch/selectors.rs` | strict sketch curve/point selectors and native radius-driven tangent-circle creation |
| `dimensions.rs` | atomic native dimension editing/naming, target ambiguity checks and named-driver discovery |
| `features.rs` | datum planes with native Tilt X/Y/Turn and evaluated bounds; extrude/cut/add/intersect |
| `export.rs` | `Session::export`: STEP/3MF/GLB via native tree writers with flat per-body colour nodes; STL/OBJ colourless; existing weld/quality and world placement once, opt-in visibility filtering shared with render (F-020/F-133, ADR 0045) |
| `render.rs` | `Session::render`: CPU orthographic rasterizer over the body display meshes, face-id edges, 2× supersampling |
| `pngfile.rs` | minimal PNG writer (zlib via `flate2`, ADR 0004) |
| `surfaces.rs` | the surface tools over sheet bodies (ADR 0059-0063): `face_copy`, `offset_surface`, `surface_replace`, `stitch`, `trim`, `patch` and their re-picks; the app's `patch_boundary` pre-check and the F-199 one-boundary guard; the F-198 `stitch_refusals` check against the exact reporting mesh (`collapsed_solid`) |
| `topology.rs` | faces/edges of a body (kinds, geometry, adjacency, seams); `Sel` selections → `refs::Query` (ids checked recursively, edge `largest` by true length F-030, balanced unions and a size/depth budget F-032); `select`; `ensure_topology` after open (F-023; a failed rebuild is reported and undone); `source_body` (only unconsumed bodies, F-009) |
| `hole_sketch.rs` | Native sketch-point holes, persisted coordinate/name dependency reads, bounded support ordering, directed through span and per-site bore acceptance (F-118/F-119, ADR 0034) |
| `modifiers.rs` | fillet, chamfer (symmetric/TwoDist/DistAngle, support adjacency guards, picked edges F-024), shell, push face, hole |
| `revolve.rs` | revolve about a sketch axis/line, world/datum/face axis; add/cut/intersect/new body |
| `body_boolean.rs` | native parametric two-body cut/union/intersect, named outputs and dynamic piece count/identity guard (F-108, ADR 0026) |
| `move_body.rs` | native body translation/rotation, Move-node reuse, full-precision shift accumulation and formula-driven rotation refusal (F-116/F-117, ADR 0033) |
| `patterns.rs` | linear/circular arrays and mirror of the whole body (F-027), at most 1000 copies also on parameter edits (F-033); `AxisRef` → datum axes (identical fixed axes reused) |
| `history.rs` | guarded native deletion with extended dependency closure; Project/original-shape snapshots, 16-entry modelling undo (ADR 0008) |
| `dependencies.rs` | native dependency reachability extended through sketch projections and the source's consuming lineage above the sketch; shared rebuild snapshots/retries, deletion and F-024 preflight |
| `appearance.rs` | Body-id visibility and native lineage-root colour/reset, metadata-only history/no-ops (ADR 0044); imported overrides retained |
| `info.rs` | `DocInfo` snapshot for the agent |
| `value.rs` | `Num` (number or expression); finite values only; `check_expr` bounds length and nesting before QymCAD's recursive parser (F-031) |
| `error.rs` | `Error` with agent-oriented messages |

## The regenerate pipeline (`Session::rebuild`)

Before regeneration, reconcile persisted datum ancestry barriers and run scope-independent support/edge safety checks. Scope-dependent feature domains (including Point magnitudes, datum bounds and chamfer angle/setbacks) wait for the settled scope. Recheck the same centralized evaluated guards, including integral/1000-copy array limits, against the settled post-regeneration scope on open and every rebuild path: native regeneration can change named reference measurements. Recheck explicit asymmetric chamfer support adjacency against the current rebuilt source too; violations enter the existing rebuild/atomic rollback path. Guards also run after edits despite an existing error on the same node (F-103/F-104, ADR 0031/0032).
1. `regenerate_dirty_with_shapes` with the live shapes (only dirty nodes rebuild, like the GUI).
2. If there were errors: mark everything dirty and run once more (F-005: datum planes resolve during
   regenerate; `retryable()` errors).
   Compare evaluated scopes across regeneration and repeat timeline consumers whose expressions read changed
   named values, using the shared expression/dependency closure. Settle supports and sketch-hole consumers too.
   Bound settling to four passes; non-convergence is a rebuild error (F-120). Validate domains after the last stable pass, so mixed intermediate scopes can settle.
3. Copy `report.built` faces into the bodies (F-007), so saved files have faces like GUI-saved ones.
4. Compare rebuilt shell counts with previous/source bodies, retaining session advisory diagnostics (ADR 0009).
   Check every rebuilt fillet: a non-tangent join between the blends of two edges that share no vertex
   (overlapping blends) is a rebuild error, kept in `regen_errors`; `Session::open` checks fillets kept from the file too (F-074, ADR 0021).
5. Report errors, warnings (`regen_warnings` plus session advisories), result bodies (unconsumed, with volume, `sheet`, `area_mm2` from the exact reporting mesh, and explicit local/world bounds) and separate native assembly diagnostics. Assembly health additionally checks actual anchors, joint faults, solve errors, violated/conflict state, finite rigid transforms and requested-versus-read slot values (ADR 0051).

## Edits are atomic

Assembly mutations and geometry/history/parameter/dimension edits use one native assembly acceptance policy.
An edit that loses or violates an existing joint refuses with the joint ids and restores the whole Project,
original live B-reps/absence and diagnostics without repair regeneration. Read inspection solves an independent
Project; open/rebuild report existing unhealthy joints even when feature regeneration has no error. Unsupported
affected mechanism state refuses without flattening native records; independent healthy mechanisms remain editable.
Part placement changes component matrices, not local geometry. A changed `part_select` is persisted/undoable;
same-context standalone selection is a no-op. All seven new mutations join the existing batch/history boundary.

`sketch_edit` and `param_set` share `with_rebuild_copies`: retain planned original live handles, regenerate
on independent B-rep copies, and restore Project/handles/diagnostics on failure. Callers keep their own retry
plan and error policy (F-034).

Parameter, dimension and sketch rebuild plans include consumers reached through `Sketch.projections[].body` and sketch-hole marker/placement dependencies. Persisted `sketch_dep_*` expressions bridge saved native global/named coordinate edits; unnamed literal/structural app sketch edits remain stale until engine open/rebuild (ADR 0034). Engine regeneration repeats all timeline expression consumers after named reference values change, until the scope settles within four passes; the app may need a second regeneration (F-120). Sketch-hole source graphs must contain no reference measurements, including through aliases and named Point formulas in earlier sketches or the marker itself. Driving values are evaluated before sketch solves and need no sketch-array ordering heuristic. Parameterized/named datum, projected and independent face supports remain refused because native saved-app scheduling cannot order them. Evaluated guard and non-convergence failures restore the exact pre-edit recipe, original live B-reps and diagnostics without a repair rebuild; open refuses the archive. Open refreshes the named dependency closure even for clean saved timelines, which may contain native stale caches.
Native regeneration follows those projections even when its plan omits them; the extended closure keeps
their bodies inside snapshots, scoped retries and F-024 safety checks (F-107). Deleting a projection source
is refused even with `cascade=true`; the error identifies the projecting sketches to delete first (ADR 0025).

- `atomic(edit)` — features: rebuild pending dirty nodes first, refusing the new edit if that baseline fails;
  retain the clean `Project`, diagnostics and original live B-rep handles, then apply/rebuild on copies
  (retrying only new nodes). An edit, checked rebuild, new-node native error or post-acceptance refusal restores
  those originals without regeneration and returns the error.
  If pending dirty nodes cannot rebuild, feature calls remain refused until parameter or sketch edits repair
  the document. Those repair paths bypass `atomic` and can edit a failing baseline.
- `sketch_edit` — retain the original live shapes of bodies in the sketch's dirty rebuild plan; rebuild on
  independent B-rep copies and retry only planned nodes. Failure restores the project and those original handles
  without another rebuild, so old bodies remain bit-identical (F-034).
- `transact(edit)` — sketch geometry (no rebuild needed): restore on error.
- `param_set` — solve only sketches reached by changed values, repeating for named reference measurements
  updated after solves (at most sketches+1 rounds). Rebuild dirtying retains native blanket feature-dimension
  marking; face-derived datum sketches are dirtied as placement barriers without extra solves (F-017).
  Reject scope evaluation errors and recheck array limits after reference propagation. Restore the original
  project directly when propagation fails or leaves a sketch unsolved (no shapes have changed). Before rebuilding, retain original live shapes of planned bodies and regenerate on B-rep
  copies, retrying only planned nodes; failure restores the project and original handles without regeneration,
  including shape absence for previously unbuilt planned bodies.

MCP modelling tool calls establish a session history boundary before invoking the typed handler. Independent
B-rep copies isolate live shapes; failed calls restore the original Project/handles/diagnostics, successful
calls retain up to 16 source-free recipe snapshots plus call metadata. Restoration moves embedded source bytes
by id and preserves the monotonic id allocator (F-056). Native sketch deletion's removed sources are retained
once in a session archive while undo references them. Deletion reuses an enclosing tool boundary; direct
engine deletion creates its own. Undo restores a snapshot without regeneration and reports its tool name, original arguments, human label
(localized name of the node returned by the tool, or action label when no named node was created), and
restored parameters/bodies/diagnostics; eviction is remembered for limit-exhaustion messages. Read/save/export calls do
not enter modelling history; doc_new/doc_open replace the Session and its history. Opening compares stored
and rebuilt metrics using separate bbox-padding and volume-roundoff thresholds, compares shell/solid/face
counts, and inspects stored bodies for sealed voids (ADR 0009). Export/render repeat current document warnings.
Empty-document saves inspect existing targets and require `allow_empty` to replace stored bodies (ADR 0012).
Pathless saves also require the first body-producing node id/kind from the last load/save to remain in the
recipe; an explicit path or `overwrite=true` permits another model (ADR 0014). `doc_new` needs a path. Save results report pre-save target existence as `replaced`.

`batch` extends this boundary to 1–200 modelling steps (ADR 0020). The registry first validates every
allowed tool name and deserializes its arguments through the registered tool's normal JSON-string decoder
and argument type, before opening a history boundary. It then invokes the existing handlers in order,
without recursively calling `Registry::call`: the enclosing batch supplies the only tool-edit snapshot
and undo entry. Every step retains its normal engine atomicity, rebuild and error checks, so later steps
can use earlier parameters and named/id-referenced sketches and features. A failure restores the enclosing
snapshot including unpublished provisional ids (ADR 0042), adds no undo entry and reports the 1-based step index, tool and original error. Success records
tool `batch` and label `Batch (N steps)`; the allowed step tools are the registry's `mutating` tools (`MODELLING_TOOLS` in `crates/mcp/src/tools/mod.rs`); individual calls and batches interleave in the same 16-entry history.
Compact results report step/tool, created-node id/name where applicable and minimal operation details,
followed by current bodies/warnings/errors without an extra rebuild. `verbose=true` also includes every
step's normal result. Inspection, document replacement, disk output, undo and nested batches are excluded.

## Sketch dimensions
Entities are added fully dimensioned so the GUI can edit them: a native rectangle figure has side dimensions,
a pinned centre/corner anchor and a transferred turn dimension; circle = `Diameter` + centre pinned.
Splines pin their ordered interpolation nodes; ellipses/arcs dimension their centre, axes, turn and endpoints.
Pinning uses `Distance{axis}` from the origin (a magnitude `|Δ|`: the side comes from the
initial geometry, so a negative value stores `-(expr)`), or `PointOnLine` on an axis for a plain zero.

`dimension_set` uses the native SetDriver check/write/name path (an indexed sketch row whose references are shared, such as a point's x/y pins, is written by index like the app's inline editor and cannot be named; ADR 0049), solves/dirties the target sketch, propagates
names and rebuilds on independent B-rep copies. Ambiguous native dimension reference sets are refused.
Polygon counts use native item formulas and retain existing vertices/first side. Native ellipse axes/turn and
polygon turn item formulas conflict with fully driving dimensions; those creation paths are stopped (F-081).
New item-driver names are refused because native app SetDriver fails to dirty their owner. Direct server
item edits explicitly solve/dirty the owner and refuse discarded values; this does not repair the pinned app.
Strict curve selectors resolve before mutation; generic relations retain drawn curve spans and all native
tangency rows, checking rank and residual both before and after solving.

`sketch_edit` runs the app's own curve edits (trim, extend, break, offset, corner, point mirror) inside one sketch
transaction and reports what changed against a snapshot of the sketch: created/removed/changed entity and point
ids, the size dimensions made, formula dimensions removed, released offsets and the remaining freedom. Native
edits leave some ends and copies free; the server adds the app's membership rows for new ends (F-083) and
midpoint/line/radius ties for a point-mirrored copy (F-086), keeping only rows that remove freedom without
redundancy. Offsets of round curves replace `EdgeDistance` with `CurveDistance` (F-076).

## Sweep, loft and profile picking
`sweep` and `loft` call the app's adders (`add_sweep_multi_op`, `add_sweep_along`, `add_loft`) inside `atomic`
like every feature; they store no size of their own. A body-edge path is resolved from a selection to edge ids
now and stored as persistent names. `contours_at` turns points into contour ids before a feature is made: each
point takes the innermost closed contour around it (even-odd test on the contour polygon, smallest area), so the
feature stores ids exactly as an app click would.

## Topology and selections
Coordinates, normals, axes and directional predicates in `topology` and `select` remain Part-local and results
say `coordinate_frame:"part_local"`. A placed Part does not reinterpret existing picks as world-space directions.
`measure` remains world-space. Joint creation resolves a body-scoped id/description through the same one-face
rule and stores native Part-local FaceCenter anchors, with explicit Slider `axis_ref` (ADR 0051).

Face and edge ids are QymCAD's persistent names (F-010), valid for one body after a rebuild; every feature makes a
new body, so the agent re-reads `topology` after each one. Selections are explicit ids or descriptions (`Sel`,
mapped onto `refs::Query`, with engine-only local-corner and kind filters lowered to ids). Topology lists,
adjacency ids and selection results are sorted by persistent id. `and` supports two or more operands;
kind previews use topology's classification, with `curve` matching arc/other edges (ADR 0013).
Corner signs use outward adjacent triangles plus analytic cylinder/cone normals at five native-polyline
arc-length fractions. Cone meridian vertices determine dr/dz; normals are perpendicular to that generator
and oriented by winding. Native circular geometry supplies circle/arc tangents. All signs must exceed the
normal/tangent uncertainty and agree (ADR 0010). Native aggregate surface kinds prove a plane only when no
unidentified curved type remains; otherwise mesh-planar normals retain a triangle-count-dependent allowance.
Fitted spheres and axis-bearing faces never receive a plane normal. Cone normals retain a one-degree allowance;
3° and steeper circular countersinks are tested, while native smoothness below ~1.5° can omit shallow rims.
For bare filters and positive intersections, corner previews count uncertain candidates matching the other
selection conditions; intersections requiring both corner signs report no omission because no edge is both.
Other compositions report the uncertain body total and corner-filter treatment without claiming omission or membership. Sampled G1
junctions and seams are excluded from that count.
Other faces retain facet normals and other curved edges chord tangents.
The angular-deflection allowances and finite samples are engineering
checks, not a guarantee for arbitrary unsampled surface behavior or variation along one facet side.
Edge selections are resolved when the feature is created and stored as pick lists:
stored edge queries break after the document is reopened in the app (F-024). Face selections (hole, shell, push
face) normally store dynamic native queries. If a selection contains a kind leaf, the entire selection is
resolved to a fixed persistent pick list at creation: QymCAD has no native kind query, and shell's
asked-versus-opened guard requires pick-list storage. No part of that frozen selection discovers faces
created later (ADR 0013). A selection that matches nothing is refused (an
empty edge list would mean "every edge", F-025).
Fillet/chamfer drop seam edges from the resolved picks and report their count in transient `rebuild.notes`;
seam-only selections are refused. Topology/select retain seam previews. The pinned bridge exposes face
names rather than native identity; bodies with duplicate face names do not infer or drop seams. Duplicate face-name warnings also
appear in document open/info and feature results; all face operands, including descriptive leaves nested
inside edge selections, are checked before native resolution.
New entities (line, polyline, arc, polygon, slot) collect candidate dimensions — vertex pins from the origin,
radius, angles — and add each only if it removes a degree of freedom (`add_constraint_if_independent`): a point
shared with earlier geometry is not dimensioned twice, so the result is (0, 0) without redundancy (rect and circle
too). One exception (FINDINGS F-045): a parametric direction (arc end, polygon rotation) is an `ArcLength` from an
`angle_reference` construction point on the +x side of the centre, QymCAD's only directed dimension. Slots keep
QymCAD's own `Tangent` constraints (F-041 is fixed in 0.1.1). Every sketch edit is solved once (again only if the
first solve stops between 1e-6 and QymCAD's 1e-4) and must reach residual ≤ 1e-6;
`param_set` rolls back an edit that leaves any sketch unsolved. Linear coordinate expressions cannot change sign
(QymCAD dimensions keep their side); such an edit is refused.

`sketch_constrain` resolves ids to points/lines/circles (plus `origin`, `x_axis`, `y_axis`), builds the QymCAD
constraint, and compares `sketch_dof` before/after: more redundancy → refused (a satisfied, fully implied geometric
constraint is just not added); then it must solve. A distance between two lines requires `Parallel`: rank
dependence permits omitting it only when its residual is satisfied; a contradiction refuses the call.
`sketch_edit` wraps sketch tools: on success, features that
read the sketch are rebuilt; a newly failing feature rolls the edit back.

## MCP layer (`crates/mcp/src`)
| File | Owns |
|---|---|
| `transport.rs` | newline-delimited JSON-RPC: `initialize` (version negotiation, `instructions`), `ping`, `tools/list`, `tools/call`; notifications ignored; optional shared call log records requests, results, errors and shutdown |
| `calllog.rs` | per-process local JSONL log; environment/default-directory selection, UTC timestamps, image redaction, record/file limits, retention and thin unbuffered file I/O (ADR 0018) |
| `tools/mod.rs` | `Registry`, `tool()` / `tool_content()` constructors (schema and validation from the argument type), batch dispatch/history boundary, `State` (the open `Session`), `markdown()` for docs/TOOLS.md |
| `tools/common.rs` | `ObjRef` (id or name), `PlaneArg`, compact rebuild JSON |
| `tools/{doc,params,sketch,features,history,output}.rs` | one tool group each, `fn tools() -> Vec<Tool>`; `output` = `export`, `render` (image item, base64) |
| `tools/assembly.rs` | Strict schemas for `part_new`, `part_select`, `part_place`, `ground`, `joint_create`, `joint_set`, `joint_delete`, `assembly_info`; typed refs and descriptive face anchors shared with existing selections |
| `tools/topology.rs` | `topology`, `select`; JSON forms of selections, axes and directions (hand-parsed for precise errors), shared with `tools/features.rs` |
| `lib.rs` | agent instructions and optional call-log-path helper; installed-app release check (F-018) |
| `main.rs` | moves fd 1 to stderr and serves the protocol on a duplicate of stdout (ADR 0005, F-019); opens the call log and installs its chained panic hook only when serving |

`main` shares the optional logger with `Server` and its panic hook through `Arc<Mutex<…>>`; lock poisoning is
handled without panicking. `Server::new` remains usable without logging. A `call` is written before the
registry invokes a tool, then `result` records the same sequence number, elapsed milliseconds and redacted
content. Image summaries retain MIME type and `base64_bytes`, the original base64 string's UTF-8 byte length.
Arguments are logged before registry decoding, preserving what the server received. JSON-RPC errors
and initialization are logged separately; notifications, `ping` and `tools/list` add no records or sequence
numbers. The transport records EOF or I/O shutdown; the panic hook records Rust panic details and chains the
previous hook so normal stderr diagnostics remain. Abrupt termination may leave only the unmatched `call`.
Batch steps run below transport dispatch, so a batch produces one call/result pair; the existing record
and file limits also bound 200-step arguments and verbose results.

Each complete JSON line, including its newline, uses one `write_all` on an unbuffered append-mode `File`.
There is no per-line fsync: completed writes survive a server-process crash, without promising durability
through power loss. Logging I/O failures or the file limit disable further records and report once on stderr;
serving continues. An unavailable working directory is recorded as `cwd: null` without disabling logging.
Startup exposes a path only after writing the `start` record; a failed startup write returns no logger and
reports only the disable note. `main` also uses `instructions_with_log` with the active log's path
to append exactly `"\nCall log of this server process (JSONL, for diagnosing problems): <path>."` to
`initialize.result.instructions`, with nothing added when off. This sentence is the only protocol-output
difference: all other initialize fields match, and every response after initialize is byte-identical between
logging on and off (raw lines, no normalization). Oversized string values are
marked and truncated; if structural data alone exceeds the record budget, the largest field becomes a marked
JSON-text prefix. Truncation caches unchanged field sizes and stops after 32 iterations with a marked
envelope when the record still cannot fit. See [ADR 0018](adr/0018-call-log.md) and
[call-log privacy](SECURITY.md#call-log-privacy).

Output policy: every body-volume field in rebuild results, `doc_info` and undo is `volume_mm3`, at native
floating-point precision without decimal rounding. Volume is a B-rep integral in mm³. Display clients may
round it for presentation. Mesh export reports per-body `mesh_volume_mm3`, also in mm³ (including GLB),
and omits it for exact STEP exports. Bboxes measure a fresh independent B-rep copy tessellated at nominal deflection
max(0.005 mm, 1e-5 of body diagonal), plus f32 coordinate rounding, consistently after open and rebuild (F-066). Curve extrema may be slightly
under-bounded; incomplete/failed tessellation falls back to conservative native padded bounds. Use volume and topology positions for accurate size/placement checks.
Document/rebuild bodies expose `owner_part`, row-major 3×4 `world_transform`, `bbox_local` and `bbox_world`.
Legacy `bbox` retains its existing meaning: B-rep bounds are Part-local (`bbox_frame:"part_local"`), mesh bounds
are world-space (`bbox_frame:"world"`). B-rep world bounds transform the eight local bbox corners; this is a
conservative bound for arbitrary rotations, exact for orthogonal box fixtures. Mesh world bounds use transformed
mesh vertices. Render consumes world bounds directly, avoiding the reproduced mesh double transform. Export
continues applying placement exactly once to independent flat world-coordinate geometry (ADR 0045/0051).
Document info also exposes component hierarchy/placements/grounding, active component, owners on sketches and
timeline nodes, and assembly diagnostics separate from feature errors. Existing unsupported native joint kinds,
constraints, relations and limits are reported/preserved; package A creates only root-child Rigid/Slider mechanisms.

JSON bbox, sketch point x/y and world_frame coordinates/directions serialize to four decimal places
for presentation, rounded half away from zero, with
negative zero normalized to zero. Internal measurements retain full precision; decimal rounding can slightly
over-bound or under-bound the actual extent. Render caption bounds are rounded to .01 mm for display.
Topology coordinates keep their existing presentation rounding; sorting happens before formatting.
Sketch radii, constraint dimension values, parameter values and undo arguments retain full precision for reuse
as inputs. Both doc_open body lists report post-open geometry; stored metrics appear in mismatch warnings.

Error contract: an unknown tool or malformed request is a JSON-RPC error; a tool that runs and fails returns a
normal result with `isError: true` and the message (the model must see it). Argument structs use
`deny_unknown_fields` so typos fail loudly.

Before typed deserialization, `tools/mod.rs` accepts JSON object/array values encoded inside strings by MCP
clients. Objects and arrays may also be sent as JSON strings where the argument schema expects structured
values; advertised schemas retain their native object/array types. The generated schema guides decoding,
including references, alternatives, nested properties and array items: a string whose first non-space
character is `{` or `[` is parsed only when an explicit object/array schema applies. String-only names,
paths and expressions retain their meaning; plain forms such as `largest`, `+z`, `XY`, `sketch_y` and `t-2`
remain strings. Whole opaque selection/axis arguments may be encoded, but their children have no structural
schema and retain literal strings (including feature names such as `{x}` or `[1]`). Send nested opaque
selection/axis values as native JSON. Malformed structured JSON and nesting beyond 32 levels report the
argument path; the normal deserializer still rejects unknown fields and invalid values.

## Testing
- `crates/engine/tests/it/smoke.rs` — the kernel links and builds.
- `crates/engine/tests/it/golden_*.rs` (`golden_plate`, `golden_features`: every 3B operation) — parts with hand-computed volume/bbox; parameter edits; save/open round trip; **the GUI
  rebuild path** (`common::gui_edit_param` reproduces QymCAD.app's open → edit parameter → rebuild sequence).
- `crates/engine/tests/it/golden_export.rs` — every export format read back (STEP volume via `read_exact`, STL/3MF mesh volume and
  bbox, GLB binary positions/indices with asymmetric metres/+Y-up and outward-winding checks, OBJ per-object
  global offsets and geometric read-back), `finer_quality_never_loses_accuracy`, body selection;
  the placed-part test verifies world-space render/export geometry, and staging-directory tests verify safe
  output creation and hard-link replacement. Renders are decoded with the `png`
  crate (size, coverage, plate aspect 1.5, holes show background).
- `crates/engine/tests/it/session_behaviour.rs` — API contract: atomicity, errors, parameter bookkeeping.
- `crates/engine/tests/it/golden_assembly_frames.rs` — local/world owner reporting, anchored 10×20×30 box placement, translated/rotated B-rep and mesh render bounds, STEP/3MF geometry readback and legacy bbox compatibility.
- `crates/engine/tests/it/golden_assembly_app.rs` — saved native cached/forced open, parameter-window formula0→300→0 with no B-rep rebuild, released/numeric drag persistence, and three Parts/twenty plates/two Sliders with exactly six moving drawer bodies. `common::native_assembly_*` uses only native Project/kernel operations, with no Session repairs; this is not visible-app acceptance.
- `crates/mcp/tests/it/protocol.rs` — spawns the real binary: initialize/list/errors, builds, saves, reopens and
  edits the golden plate purely through tool calls.
- `crates/mcp/tests/it/docs_fresh.rs` — docs/TOOLS.md equals the generated registry docs.
- Call-log unit tests cover UTC conversion, truncation, image redaction, retention and write/file-limit behavior;
  real-binary protocol tests use isolated temporary log directories. Other binary-spawning tests set
  `QYMCAD_MCP_LOG=off` so tests do not write to the developer's default log directory.

## Roadmap

The modelling core includes sketch tools/patterns/import, body booleans, mesh recognition, feature re-picks,
rename/measure/appearance and checked history edits. Package A adds root-child multi-body Parts and native
Rigid/Slider motion (ADR 0051). Remaining assembly work includes nested mechanisms, instances/clones, component
patterns, Piece/MirrorPart, other joint kinds, relations, limit editing and libraries. Visible-app assembly
acceptance remains unavailable. See CHANGELOG.md and COVERAGE.md for the implemented scope.

Explicit Point preservation uses the native orphan-pruner rule: otherwise unprotected Points receive an unnamed non-driving origin Distance. Existing native protection is reused without extra rows. This persists across native saved-file offset relays, adds no solver DOF restriction or geometric entity, and may display a reference annotation (ADR0030, F-112). Engine record restoration remains for legacy inputs.
