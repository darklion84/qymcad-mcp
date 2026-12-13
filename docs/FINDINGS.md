# Findings about QymCAD

Facts about the QymCAD codebase that this server depends on, each with its evidence. This file is the single
source of truth: when QymCAD changes, re-verify the entries here (see [UPGRADING.md](UPGRADING.md)).

The register was written for QymCAD 0.1.0 and 0.1.1. During the port to **QymCAD v0.2.0-dev.20261211** (source
7db3d8d2) every entry was looked at again, and each now has a line "On v0.2.0-dev.20261211" with its status on 0.2.
Entries F-207 and up were found on 0.2. A table of all statuses is at the end of this file.

Conventions:
- **Version** is the QymCAD tag the entry was verified against.
- **Evidence** says how it was established: `test:` (a test in this repo), `observed:` (ran it and saw it),
  `source:` (read the code, path relative to the QymCAD repo root).
- An entry without evidence is a guess and must not be relied on.
- **Upgrade to v0.1.1-dev.20261026 (2026-10-24):** entries with an "On v0.1.1" line were re-checked one by one
  (ADR 0021). The others were not re-read individually; every test they name passes on v0.1.1-dev.20261026.
- **Numbers are permanent.** Code, tests and the CHANGELOG refer to F-numbers, so an entry is never renumbered or
  removed, also when its mechanism is gone; the status line says so.

Reading the status on 0.2 (the first words of the "On v0.2.0-dev.20261211" line):
- **fixed in 0.2:** the app now does the right thing, or refuses by itself. The text of the entry is 0.1.1 history.
- **live in 0.2, server guards:** the defect is still in the app; the server stops it or makes up for it. The
  words in brackets say how: a refusal, a warning, a rebinding (the server redoes what the app does not), a welding
  (the server rewrites what the app writes), or its own reader.
- **live in 0.2, not guarded:** the defect is still in the app and the server does nothing about it (it may
  describe it in a tool description). The entry says why.
- **property, unchanged:** a behaviour of the app that the server relies on or reports, and it is as before.
- **not applicable in 0.2:** the mechanism the entry describes is not there any more, or its rule was replaced.
  The line gives the 0.2 rule where there is one; the text of the entry is then 0.1.1.
- **not rechecked:** not looked at on 0.2. The line says what is needed (the GUI, a fixture, a probe) or what is
  known from reading the code only.

How far a status can be trusted: a probe is a test that runs the server's tools and pins what 0.2 does today; its
comment says what 0.1.1 did. Where an entry says "established by reading the 0.2 sources" or "by code only", nothing
was run, and the reading can be wrong. A probe goes through the server, so "server guards" means the probe saw the
guard answer. For some entries (they say so) a one-off experiment with the guard switched off was run, and the guard
put back.

Where the probes are (test names are in the status lines; `round_d1`, `round_d3` and `export_weld` exist in both
crates):
- `crates/engine/tests/it/`: `findings_recheck.rs` (entries without a sketch layer, `f<NNN>_...`), `findings_sketch.rs`
  (the sketch layer), `round_d1_joints.rs`, `round_d2.rs`, `round_d3.rs`, `export_weld.rs`.
- `crates/mcp/tests/it/`: `round_c.rs`, `round_d1.rs`, `round_d3.rs`, `export_weld.rs`, and the stage tests named in
  the entries.

---

## F-123 Native pattern count edits leave profile consumers stale

- **Version:** v0.1.1-dev.20261026
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (the server rebinds).** Live in the app, and wider than the
  count: see F-207. The server takes each profile up again by instance, in the same call and undo step. Test:
  `findings_sketch::f123_a_count_edit_leaves_the_extrusion_with_the_source_and_says_so`,
  `round_c::c1_a_count_edit_follows_the_pattern_up_and_down`.
- **What:** the native app recreates sketch pattern instances on count edits but does not update explicit downstream profile contour ids; the consumer can fall back to the source contour.
- **Evidence:** test: `golden_sketch_pattern::app_path_formula_edit_moves_instances_by_hand_values` records the app-path source-only volume; engine regressions cover repaired dimension/parameter paths.
- **How we handle it:** persist selected pattern instance indices and rebind Extrude, Combine, Revolve and Sweep atomically; removed subset indices refuse with exact rollback.

## F-001 Uppercase parameter names never trigger a rebuild in the GUI

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (names are exact).** Names and expressions match exactly (fixed
  upstream in 0.1.1, ADR 0021); 0.2 keeps that: names are case-sensitive and the constants `pi`, `tau`, `e` are
  refused as names (F-039). Established by reading the 0.2 sources.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Fixed upstream** (5dcaa65): names and expressions match exactly; an uppercase parameter edited in the app rebuilds (`golden_plate::gui_param_edit_rebuilds_from_an_uppercase_name`). The server no longer lowercases: names are case-sensitive and a new case twin is refused (ADR 0021). The text below is history.
- **What:** `Project::param_map()` keys parameters by `name.to_lowercase()`, but `expr::mentions` /
  `expr::occurrences` match with a case-sensitive `str::find`. The GUI computes changed parameters from
  `param_map` (lowercase) and asks `mark_param_dependents_dirty_for(name)` to find features whose expressions
  mention it; an expression `T` never matches `t`. Result: editing parameter `T` moves sketches (the GUI
  re-solves every sketch that has any expression) but the solid does not rebuild.
- **Evidence:**
  - observed: user edited `T` in QymCAD.app, sketch moved, body did not.
  - observed: repro of the GUI path (load with B-rep, snapshot `param_map`, edit, `mark_param_dependents_dirty_for`,
    partial regenerate) gave an empty plan (0 of 7 nodes); with lowercase names the plan was 4 nodes and the
    volume correct.
  - source: `crates/qymcad-core/src/model.rs` `param_map` (~2123); `crates/qymcad-core/src/expr.rs`
    `occurrences` (~329); `crates/qymcad-ui-state/src/lib.rs` `mark_changed_params_dirty` (~7497).
- **How we handle it:** the engine lowercases parameter names and every expression it writes. Identifiers are
  case-insensitive in evaluation anyway (the tokenizer lowercases them, `expr.rs` ~97), so this is safe.
- **Also affected upstream:** `rename_driver` finds case-insensitively but rewrites case-sensitively
  (`drivers.rs` ~142-174).

## F-002 Parameter edits need `eval_parameters()` before regenerate

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (no separate evaluation step).** 0.2 settles a parameter edit in
  its session (no `param_map` cache and no dirty flags: a node needs work exactly when its recipe key differs), and
  the server drives that session instead of emulating the app's edit path. Established by reading the 0.2 sources.
- **What:** regenerate reads cached `Param.value`s via `param_map()`; `settle_sketches` deliberately skips
  `eval_parameters`. After changing `Param.expr`: `eval_parameters()`, re-solve sketches that carry dimension
  expressions (`solve_sketch(si)` + `mark_sketch_dirty`), mark feature dependents dirty, then regenerate.
- **Evidence:** source: `crates/qymcad-core/src/model/regen.rs` `regenerate_watched` (~746-765);
  `crates/qymcad-core/src/model/sketch.rs` (~3947).
- **Reached-sketch policy (J3 correction to J6; since 0.1.1 names are exact, not lowercased, ADR 0021):** stabilize
  named-driver scope, then compare old/new `param_map` values, including transitive parameters and named driving dimensions. Native
  evaluation seeds named dimensions once before applying sketch expressions (`model.rs:2374,2409`,
  `model/sketch.rs:2414`); repeat at most `named_dims.len()+1` evaluations, stopping when scope is unchanged.
  Solve only sketches whose dimensional expressions mention changed values. After solving, recompute the scope: `update_driven_dims` rewrites named reference measurements
  from geometry (`model/sketch.rs:2542,2641-2673`). Newly changed names reach further sketches in the next
  round. Bound rounds to `sketches.len()+1`; refuse and restore a non-stabilizing reference cycle.
  Re-evaluation errors abort with recipe restoration; recheck array limits after reference propagation
  before rebuilding (F-033). Tests `updated_reference_revalidates_global_expressions_before_rebuild`
  and `updated_reference_revalidates_array_total_before_rebuild` cover sqrt(11-ra) becoming invalid and
  round(ra)*100 growing from 1000 to 1200 copies, both with exact rollback.
  Rebuild scheduling keeps native blanket `mark_param_dependents_dirty()` (`model.rs:2353-2357`), independent
  of solve reachability. Face-derived datum sketch barriers supply the missing placement dependency (F-017).
- **Tests:** `params::tests::parameter_edit_reaches_a_chain_of_imported_named_sketch_dimensions` checks
  w→a→b→c; the transitive/uppercase and unused-edit tests retain targeted solve counts. The named-reference
  golden uses A's diagonal sqrt(w²+3²) to size B, V=2*sqrt(w²+3²)*4*2. It is red on J6 HEAD, green on the
  pre-J6 propagation body and the native GUI path. `named_reference_chain_solves_in_rounds_independent_of_sketch_storage_order`
  checks three reference hops with reverse pool order; `cyclic_named_references_are_bounded_and_restore_the_project`
  checks exact recipe/B-rep rollback. Removing follow-up rounds fails both acyclic regressions.
- **Timing:** same shelf blend edits 3.5→4→3.5: J6 HEAD median 221.5 ms, pre-J6-style propagation 253.4 ms,
  corrected implementation 248.8 ms initially, 256.4 ms after final validation checks. Four→zero explicit
  sketch solves remains; these small samples establish no reliable total speedup vs pre-J6. Blanket
  rebuild safety sacrifices J6's earlier speedup. Ignored test: `parameter_and_project_clone_shelf_timings`; rerun it to reproduce the samples.

## F-003 A cut's direction is `Extent.reach`, not `down`

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (extent type replaced).** There is no `reach` flag. The side is
  the sign of the length and `TwoSides` takes a second length; `extrude` shows the signed first length (CHANGELOG,
  `qymcad-rebuild/src/translate/profile.rs:100-107`). Test:
  `stage_a1::two_sides_refusals_preserve_exact_archive_and_undo`.
- **What:** for `add_combine_multi_op`, the tool spans `[0, h]` along the sketch normal N for `Reach::Forward`,
  `[-h, 0]` for `Backward`, `[-h/2, h/2]` for `BothWays`; `down` only extends the far side. A pocket sketched on a
  plane at the top face must use `Backward`. `through: true` ignores the height and spans the whole source body.
- **Evidence:** observed (prototype pocket cut nothing with `down`); source: `regen.rs` (~2951-2999),
  `crates/qymcad-core/src/feature.rs` (~1472-1481). Formula-derived tests in `golden_extrude.rs`:
  `intersect_keeps_only_the_overlap_and_follows_height`,
  `through_cut_spans_both_sides_of_an_interior_plane_and_follows_stock_height`,
  `symmetric_extrude_uses_half_the_height_on_each_side` check volumes/bboxes on creation, server and GUI edits;
  deliberate union/finite-cut/forward-reach mutations each fail.

## F-004 Base-plane normals: XZ points to −Y

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **property, unchanged.** XZ is still -Y and YZ +X. Test:
  `findings_recheck::f004_base_plane_normals_xz_is_minus_y_yz_is_plus_x`.
- **What:** `BasePlane::frame()`: XY x=+X y=+Y n=+Z; **XZ x=+X y=+Z n=−Y**; YZ x=+Y y=+Z n=+X.
- **Evidence:** source: `feature.rs` `BasePlane::frame` (~271-275).

## F-005 A datum plane created through the API is unresolved until the first regenerate

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (no dirty pass).** There is no dirty-node regenerate pass;
  sketches and datums are not timeline steps, and a datum plane made after its sketch is moved up before it.
  Established by reading the 0.2 sources.
- **What:** a plane's origin/normal is resolved during regenerate (`resolve_plane_into`). A sketch on a fresh
  datum plane, consumed in the same regenerate, can fail (`CutRemovedNothing`); a second pass with the nodes
  dirty fixes it. More generally `CoreError::retryable()` errors need another pass.
- **Evidence:** observed in the prototype (`qymcad_demo/src/agent_plate.rs` in the 3d_modeling project needed
  two passes); source: `sketch.rs` `resolve_plane_into` (~3819), `crates/qymcad-core/src/errors.rs`
  `retryable` (~415).

## F-006 `contour_ids` order is not geometric; pick profiles by nesting

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not rechecked (inferred gone, not probed).** Probably gone: 0.2 matches contours by
  curve ids (`qymcad-ops/src/sketch/contours.rs`, `match_ids`), but the order of contour ids on 0.2 was not probed.
  The server extrudes all root contours when `profiles` is omitted (round D3).
- **What:** circles without intersections are pushed before traced faces, so for a rectangle with four circles
  `contour_ids` starts with the circles. An empty profile list means "the first contour" (a hole disc here).
  Selecting a contour selects "itself minus its direct children": `[outer]` = plate with holes,
  `[circles]` = discs, `[outer, circles]` = solid plate. Use `project.contours.parent_of(cid)` (`Some(0)` = root).
- **Evidence:** source: `crates/qymcad-core/src/model/tess.rs` (~527), `sketch.rs` `profile_faces` (~3537-3556),
  `crates/qymcad-core/tests/fill_solid_profile.rs`.

## F-007 Headless regenerate does not fill `Body.faces`; save needs them

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (no `Body.faces`).** There are no `Body.faces` or `regen_faces`:
  names, meshes and B-reps are in the optional cache section of the bundle, which is dropped and rebuilt when stale.
  Established by reading the 0.2 sources.
- **What:** regenerate writes meshes into bodies but faces only into `regen_faces` and `report.built`. The GUI
  copies them with `set_body_faces`. A file saved without faces opens with geometry, but bodies that have a
  B-rep blob get no faces (`detect_missing_faces` skips bodies with a live shape), so face picking in the GUI
  degrades. Before saving: `for (id, f) in &report.built { p.set_body_faces(*id, f.clone()) }`.
- **Evidence:** source: `regen.rs` (~3010-3044), `crates/qymcad/src/gui/io_jobs.rs` (~461-463, 951-985),
  `crates/qymcad-ui-state/src/lib.rs` (~13548-13560).

## F-008 Failed modifiers pass their source through

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (a refused node has no body).** A node the app refuses has no
  body, so the "a shape exists, so check errors" case does not arise. Established by reading the 0.2 sources.
- **What:** a modifier that fails still has a shape (its unchanged input) and the error is in
  `RegenReport.errors`. A shape existing for a node is not proof of success. Partial fillets are warnings in
  `project.regen_warnings` (`EdgesDropped`), not errors.
- **Evidence:** source: `regen.rs` (~1191-1236, 1347, 1408).

## F-009 Feature ids: node id == body id; features consume their source

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (bodies are `{node, slot}`).** A body is a `BodyKey{node,
  slot}`; a feature does not hand out a new body id. Secondary outputs are addressed `{"node": n, "slot": k}`
  (CHANGELOG).
- **What:** every `add_*` modelling call allocates a new body whose id equals the timeline node id, consumes
  `src`, and returns the new id; pass it as the next `src`. Branching from a consumed body creates a ghost chain
  the GUI refuses. `feat_dims` are keyed by node id.
- **Evidence:** source: `crates/qymcad-core/src/model/timeline.rs` (feature adders), observed in the prototype.

## F-010 Edge and face ids are persistent names, not positions

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (names are recipe hashes).** Face, edge and vertex names are
  64-bit recipe hashes, shown as decimal strings, resolved afresh on every rebuild (name, absorbed, canonical edge,
  same recipe, only face, same place, line through the place, other piece). The server checks explicit ids against the
  body before the call and requires a pick to resolve to itself, because the app can move a missing name to another
  element. Test: `stage2_fixes::explicit_ids_must_name_current_elements_of_the_right_kind_on_the_body`.
- **What:** `MeshFace.id` / `MeshEdge.id` are recipe-based names (`project.names`) that survive regeneration and
  upstream edits; `add_fillet(src, r, ids)` matches them by name, and stale ids are repaired only on an
  unambiguous match (logged in `RegenReport.rebinds`). Descriptive selections (`refs::Ref` + `Query::{Adjacent,
  TangentChain, Oriented, Extreme, OfFeature, ...}`) via `add_fillet_ref` / `add_chamfer_ref` are re-evaluated on
  every rebuild, **but stored edge queries are not safe in QymCAD.app after reopening (F-024)**: this server
  stores edges as pick lists and keeps queries only for faces. Topology must be re-read after every regenerate;
  ids live on the specific body.
- **Evidence:** source: `crates/qymcad-core/src/names.rs`, `crates/qymcad-core/src/refs.rs` (~69-154),
  `crates/qymcad-testkit/tests/topo_naming_survives_edit.rs`.

## F-011 `MeshFace.normal` is an area-weighted average

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **property, unchanged.** 0.2 `MeshFace::normal()` is still the area-weighted mean of the
  triangle normals (`crates/qymcad-mesh/src/faces.rs`); the same caution holds for curved faces. See F-213 for what it
  does to `facing`.
- **What:** on curved faces (a full cylinder) it is near zero. Classify faces with `Shape::face_cylinder`,
  `Shape::face_axis` (cylinder or cone) and mesh-normal flatness instead.
- **Evidence:** source: `crates/qymcad-core/src/geom.rs` `MeshFace` (~701), `crates/qymcad-kernel/src/lib.rs`
  (~1211, 1243).

## F-012 No format-version check on load

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** 0.2 reads the schema version and refuses a newer one. The reverse
  still holds: a 0.2 file is not readable by 0.1.1, which has no version check and fails by a parse error or a missing
  entry. Established by reading the 0.2 sources; files this server saves are 0.2 files.
- **What:** `meta.ron` (`schema_version: 2`) is written but never read. A `.qcad` from another build loads unless
  serde fails (for example an unknown enum variant). Hence the server pins the same QymCAD release as the
  installed app.
- **Evidence:** source: `crates/qymcad-io/src/project_file.rs` (~14, 182-198).

## F-013 macOS packaging: `.qcad` is not a registered document type

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not rechecked (needs the app bundle).** Packaging of the 0.2 app (`open -a`, document
  types) was not looked at.
- **On v0.1.1-dev.20261026 (2026-10-24):** Still open upstream (#170, taken by a contributor 2026-10-12).
- **What:** `open -a QymCAD file.qcad` and double-click fail with "cannot open files of this type"; files must be
  opened with File > Open.
- **Evidence:** observed on macOS 15 with the release zip.

## F-014 Build: git dependency works; OCCT dylibs use absolute install names

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not rechecked (build setup changed).** The server now takes the 0.2 crates as git
  dependencies at the release tag (workspace `Cargo.toml`). The OCCT install-name remark was not rechecked.
- **What:** the QymCAD crates resolve as git dependencies (workspace inheritance works; no out-of-crate
  includes). `qymcad-kernel/build.rs` reads `OCCT_INCLUDE_DIR` / `OCCT_LIB_DIR` and links OCCT as dylibs; brew's
  install names are absolute, so no `DYLD_LIBRARY_PATH` is needed at runtime. A brew OCCT upgrade (7.9 -> 7.10)
  requires a rebuild. Dependency workspaces' profiles are not inherited (we copy `opt-level = 3`).
- **Evidence:** observed: `cargo build` from this repo, smoke test `crates/engine/tests/it/smoke.rs`.

## F-015 GUI automation (for manual checks only)

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not rechecked (needs the GUI).** GUI automation of the 0.2 app was not tried.
- **What:** the egui window exposes an accessibility tree only while frontmost; element-index clicks work, but
  synthetic keyboard/coordinate input via Orca computer-use is refused (window never reports AX focus), and
  `set-value` on egui fields does nothing. Real CGEvents after `NSRunningApplication.activate()` work.
  Unfocused keystrokes act as hotkeys (Delete removed a sketch dimension once). Not used by the server.
- **Evidence:** observed 2026-10-04.

## F-016 Native `Shape::bbox()` is inflated by tolerances and geometric enclosures

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (exact box).** The kernel box is exact: a drilled 60 x 40 x 6 plate reads
  exactly 60 x 40 x 6 (0.1.1: 60.0126 x 40.0126 x 6.0126). `doc_info` reports the kernel's exact box; `bbox_world` is
  taken from the display mesh. Test: `findings_recheck::f016_reported_bounds_of_a_drilled_plate_are_exact`.
- **What:** `bbox()` comes from `BRepBndLib::Add`, which includes tolerances. A 60 × 40 × 6 plate after hole/pocket
  cuts reports 60.0126 × 40.0126 × 6.0126 (+0.0063 mm per side). A ~0.05 mm size tolerance fits this plate;
  curved countersinks can carry about 0.26 mm padding (live k5-test-report, 2026-10-08), so the former reporting descriptions
  allowed up to ~0.3 mm rather than a universal 0.05 mm bound;
  use volume for exact size checks and face positions/topology for placement (F-017).
- **Server reporting:** superseded by F-066: fresh mesh extrema replace native padded reporting bounds.
  The observations above describe the native getter and the server before H1.
- **Evidence:** test: `crates/engine/tests/it/golden_plate.rs` `plate_volume_and_bbox`.
- **Reopened bounds:** B-rep deserialization can give tighter bounds than live in-session boolean shapes.
  `doc_info` documents this difference (U6f); exact volume and topology positions remain the size/placement
  checks. Evidence: `usability_warnings::opening_unchanged_dirty_boolean_geometry_does_not_warn` and native
  `Shape::to_brep_bytes` / `from_brep_bytes` round trips used by the open and undo paths.


## F-017 Parallel preparation can capture a datum sketch's old placement

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (no parallel preparation).** There is no parallel preparation
  pass, and datums and sketches are not timeline steps. Established by reading the 0.2 sources.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Still holds** for the server path: with the datum dependency and barriers disabled, 11 datum tests fail (`datum_only_param_moves_a_literal_extrusion`, `chained_datum_param_edit_moves_the_pocket`, ...); #165 (fc1dedc) fixed only the sealed-pocket case. In the 0.1.1 app a constant sketch on a face-derived datum keeps its old placement on a parameter edit, now also when an unrelated sketch reads the name (`native_gui_face_datum_parameter_edit_characterization`; the app no longer dirties every expression sketch, `qymcad/src/gui/panels_windows/params.rs:375-398`). Workaround kept.
- **What:** the former “0.001 mm deeper” diagnosis was wrong. For a literal 30 × 16 pocket sketched on an XY
  datum at `t`, changing stock thickness 6 → 10 leaves the pocket floor at z=3 instead of z=7, creating a
  sealed internal void. The datum's origin itself does update; parallel preparation captured its old sketch
  frame before the timeline walk resolved the datum. The cut's 0.001 mm entry clearance now lies inside stock:
  extra removed volume = 30 × 16 × 0.001 = 0.48 mm³. Stock bbox and regeneration errors cannot expose this.
  Sketches with unrelated dimension expressions mask the fault by being marked dirty before preparation.
- **Root cause:** `FeatureKind::inputs` omits sketch→datum and child-datum→parent-datum references;
  `node_reads_any` adds only face-body placement dependencies. `ready_from` therefore allows a dependent solid
  to prepare before datum resolution. A dirty sketch declares its sketch id as pending, blocking its consumers
  until the walk reaches that sketch. Native GUI datum creation uses exactly the same offset definition and
  `set_feat_dim(id, "dist", expr)` as the engine; moving the expression elsewhere on the plane cannot fix it.
- **Evidence:**
  - source: `crates/qymcad-part/src/lib.rs:641-659` (offset creation), `:344-352` (`store_cmd_exprs`);
    `crates/qymcad-core/src/model/sketch.rs:3819-3850` (distance evaluation), `:3356-3373` (sketch frame).
  - source: `crates/qymcad-core/src/model/regen.rs:984-1069` (parallel preparation), `:1109-1114` (datum
    resolution), `:2313-2340` (`ready_from`), `:2587-2610` (combine placement capture), `:2990-3002` (clearance);
    `crates/qymcad-core/src/feature.rs:2567-2632` (inputs), `model/regen.rs:622-629` (`node_reads_any`).
  - source: `crates/qymcad-core/src/model.rs:2328-2347` scans every feature-dimension expression for changed
    parameters; `model/regen.rs:3078-3079` validates every stored expression, including sketch-node entries.
  - test: `golden_plate.rs` direct/chained literal-pocket edits through server, saved/opened server, and native
    `common::gui_edit_param_faces`; before fix: “pocket floor z = thickness - depth: got 3, expected 7 ± 0.000001”.
    Tests check floor position, upward normal, opening area, 15 faces (no ceiling), and formula volume at 1e-3 mm³.
  - test: `golden_datum.rs` checks both caps of a standalone literal extrusion when only its datum parameter
    changes (volume stays W×L×H). Disabling datum tracking fails the literal-pocket placement regressions and
    datum-only cap-position regressions on server, GUI, and reopened paths; expression-driven pocket dimensions
    in `golden_plate::build()` mask this defect by dirtying the sketch.
- **How we handle it:** retain the GUI's native datum definitions and persist each parameterized ancestor's
  distance expression in the dependent sketch node's `feat_dims`, under reserved `datum_dist_<plane id>` keys.
  These expressions act only as scheduling dependencies, without altering sketch dimensions or geometry.
  Native GUI parameter marking dirties the sketch, supplying the missing barrier. Creation and `Session::open`
  reconcile these keys; opening legacy files adds them and rebuilds affected sketches, and saving persists them
  for GUI edits. Obsolete keys are removed after datum definition changes/reattachment. See ADR [0007](adr/0007-datum-sketch-dependencies.md).
  GUI structural edits (new/reattached sketches or replacement distance expressions) cannot refresh the guards
  in the running app: reopen/save through the server before further GUI parameter edits. This is a persisted
  engine workaround, not an upstream scheduler fix. The old 1 mm³ cut-volume tolerance is removed.

### Face-derived datums (J3)

`OffsetFace` and `OffsetPlane` chains ending at `OffsetFace` also omit scheduler inputs. When F's height
changes, a constant-distance datum resolves to its moved top face, but its constant/unrelated-dimension
sketch can be skipped. Blanket dirtying rebuilds a parametric consumer, yet parallel preparation can still
capture the old frame unless the sketch is dirty. On engine parameter edits, retain blanket dirtying and
mark all face-derived datum sketches dirty as placement barriers, without explicitly solving them.
Evidence: `golden_param_propagation::parameter_edit_rebuilds_extrusion_on_face_derived_datums` constructs
native datums as in GUI-authored files, then edits through Session after reopen. F height=w, datum dist=2,
optional child dist=5, E2 height=h2=3: caps must be at w+2(+5) and w+2(+5)+3, V=4*2*3. HEAD is red;
removing blanket dirtying or the added barrier independently is red. The native GUI characterization
moves unrelated-expression sketches (it solves them all), but leaves constant sketches stale on both datum
forms. Pre-J6 propagation has the same constant-sketch limitation. This is an engine-only edit barrier;
no persisted guard or upstream GUI fix for OffsetFace dependencies is claimed.

## F-018 The app bundle does not carry the release tag in Info.plist

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not rechecked (needs the app bundle).** The 0.2 bundle was not inspected; the server
  still reads the release tag from the executable (`crates/mcp/src/lib.rs`).
- **What:** `CFBundleShortVersionString` and `CFBundleVersion` are both `0.1.0`. The release tag, commit and
  date are embedded in the executable as `v0.1.0-dev.20261001d2949f0a72026-10-01macosaarch64`. The server's
  startup check searches the executable for `v<x.y.z>-dev.<8 digits>`.
- **Evidence:** observed: `plutil -p ~/Applications/QymCAD.app/Contents/Info.plist`; `strings` on
  `Contents/MacOS/qymcad`.

## F-019 OpenCASCADE prints to stdout on every STEP write

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** The stdout of a child process that writes STEP stays clean. The server
  still keeps its protocol channel off fd 1; that is no longer required and was left in. Test:
  `findings_recheck::f019_step_write_prints_to_stdout`.
- **What:** `qymcad_kernel::write_step` (`qym_step_write`, `STEPControl_Writer`) prints a coloured block to fd 1:
  `Statistics on Transfer (Write)`, `Transfer Mode = 0 I.E. As Is`, `Step File Name : <path>(350 ents) Write Done`
  (ANSI escapes included), on every call, not only the first. On an MCP stdio server this corrupts the JSON-RPC
  stream (the client reads `\u001b[32;1m` as a response).
- **Evidence:** observed: piping requests into `qymcad-mcp` before the fix, stdout contained the block before
  each `export` reply; test: `crates/mcp/tests/it/protocol.rs` `exports_through_mcp` failed with
  `bad response "\u{1b}[32;1m\n"`. source: `crates/qymcad-kernel/src/occt_io.cpp` `qym_step_write` (~2510), no
  messenger configuration anywhere in the kernel (`grep Messenger` finds nothing).
- **How we handle it:** the server moves fd 1 to stderr at startup and speaks the protocol on a duplicate of the
  original stdout (ADR 0005).

## F-020 Export placement, mesh units and native colour writers

- **Version:** originally v0.1.0-dev.20261001; tree behavior rechecked against v0.1.1-dev.20261026, pinned source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (follows the app).** Placement and colour in exports follow the app:
  colour belongs to the Part and STEP carries it (`COLOUR_RGB`). The shared-vertex part of this entry is F-093. Test:
  `golden_stage7_parts::two_placed_parts_export_render_colour_and_roll_back_apart`,
  `golden_stage4b_pieces::appearance_colours_the_part_hides_bodies_and_exports_colour`.
  The 0.2 writers take explicit Part colours (`qymcad-session/src/export.rs`, `Laying::colour`), so in
  STEP/3MF/GLB the report uses null if no override is written. A clone repeated from a source without an
  override likewise has no override in the file. Imported face colours are written independently of the Part
  override (`qymcad-session/src/export.rs`, `triangle_colours` and the STEP face colour list).
  Evidence: GLB material and 3MF object readback in
  `round_f::r8_5_an_uncoloured_source_exports_its_clone_without_an_explicit_colour`.
- **Native behavior (source):** File > Export writes STEP via `write_step_tree`, and GLB/3MF via `export_glb_tree` / `export_3mf_tree` with `Project::export_tree`. The current pin emits each accepted unconsumed body of a part, including multiple bodies, with component names, native manual-or-palette colour, imported overrides and placement. The older `active_body` limitation recorded here is historical. STL/OBJ and IGES use flat writers. Flat `export_3mf` / `export_glb` and `write_step` have no body-colour argument; tree writers carry it (F-133).
- **Server policy (ADR 0045):** keep flat output membership, one object per selected current result body. Every flat root node has identity placement. 3MF/GLB use the existing world-transformed, welded meshes. For a nonidentity STEP placement, transform an independent named Shape copy exactly once in an isolated `OcctKernel`; reuse the original Shape for identity placement. Native 3MF and STEP tree writers ignore a root node's `place`, so local Shapes with root placement would lose their document location. No artificial assembly root is added, and live shapes remain untouched. Preserve flat file labels: `body_1`, `body_2`, … for 3MF/GLB, and empty node names for STEP so existing import filename fallbacks remain unchanged (ADR 0028/0042). STL/OBJ keep their flat colourless writers. Default export/render include hidden bodies; `visible_only:true` opts into filtering. Imported face/triangle colours survive the colour-aware formats. Export staging and atomic rename are unchanged.
- **Geometry and units:** mesh deflection presets are the app's draft 0.2, standard 0.05, high 0.02, max 0.005 mm. Live B-reps are re-tessellated with native `ask::export_mesh`, then welded. STEP units remain MM; GLB positions remain metres with +Y up: (x, y, z) mm → (x, z, −y)/1000.
- **Source evidence (relative to `.upstream/qymcad-f25f27d/`):** `crates/qymcad/src/gui/io_jobs.rs:727-747,806-866,1002-1069`; `crates/qymcad-core/src/model/assembly/tree.rs:367-407`; `crates/qymcad-io/src/threemf.rs:313-344,371-402`; `crates/qymcad-io/src/gltf.rs:376-425,437-491`; `crates/qymcad-kernel/src/shape/exchange.rs:276-300`, `crates/qymcad-kernel/src/occt_bridge.cpp:1753-1801`. F-133 distinguishes source inspection from retained executed export parsing.
- **Geometry regression evidence:** `crates/engine/tests/it/golden_export.rs` (`step_reads_back_with_the_same_volume`, `glb_is_in_metres_with_y_up`, `threemf_is_in_millimetres`) retains STEP volume and mesh read-back coverage. GLB decodes binary positions/indices from an asymmetric 6 × 10 × 8 box: expected bounds [0.008,0,−0.022,0.014,0.008,−0.012] m, signed volume (6 × 10 × 8)/1000³ m³ and outward winding. `obj_multiple_bodies_use_global_vertex_offsets_and_preserve_each_solid` checks exclusive global vertex ranges, formula bounds and signed volume; reflection/winding/offset mutation evidence is retained in `tasks/review-c1.md`. E4 colour/flat-writer comparisons and placement checks are in `golden_export_color.rs`; their execution status is recorded in `tasks/E4-report.md`.

## F-021 Mesh quality presets do not change small holes: the kernel's angular deflection (0.3 rad) decides

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (the server sets the deflection).** The presets still do
  not change small holes: 184, 184, 184 and 284 triangles over the four presets on the plate with D4.5 holes. The
  server passes the deflection itself. Test: `findings_recheck::f021_mesh_quality_presets_on_small_holes`.
- **What:** `qym_shape_tessellate` meshes with `BRepMesh_IncrementalMesh(shape, defl, false, 0.3, true)`. On the
  golden plate (Ø4.5 holes) draft, standard and high give the identical mesh (716 triangles, volume error
  1.42 mm³ = 0.011 %); only max (0.005 mm) refines it (1116 triangles, 0.56 mm³). The linear deflection matters only
  for larger radii. For printing this is harmless; do not expect `quality` to change a small part's file.
- **Evidence:** observed with `finer_quality_never_loses_accuracy` instrumented (counts and errors above);
  test: `crates/engine/tests/it/golden_export.rs` `finer_quality_never_loses_accuracy`; source:
  `crates/qymcad-kernel/src/occt_bridge.cpp` `doc_from_shape` (~143-152).

## F-022 The app's isometric view is `Cam3::default()`: yaw −0.7, pitch 0.6

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not rechecked (view not traced).** `render` now uses the app's own CPU renderer
  (`qymcad-raster`); the default camera of the 0.2 app was not traced.
- **What:** the default 3D camera (and the component thumbnails) look from yaw −0.7 rad, pitch 0.6 rad; `Cam3::basis`
  builds the forward vector `(−cos p·cos y, −cos p·sin y, −sin p)` with Z up. `render` copies this so that its iso view
  matches what the user sees on opening the file. If the app changes its default view, update `View::Iso` in
  `crates/engine/src/render.rs`.
- **Evidence:** source: `crates/qymcad-ui-state/src/lib.rs` `Cam3::default` (~2384) and `Cam3::basis` (~2389); test:
  `crates/engine/src/render.rs` `view_bases_are_orthonormal` (iso camera at +X −Y +Z).
## F-023 A reopened document has no edges (and, without the app's restore, no faces) until bodies rebuild

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (derived data is cached).** Derived edges and faces live in the
  optional cache section and are rebuilt from the recipe on open. Established by reading the 0.2 sources.
- **What:** `regen_faces` / `regen_edges` are derived and not saved. QymCAD.app's `finish_project_load` puts the
  faces stored in `Body.faces` back into `regen_faces`, but nothing restores `regen_edges`: they are copied only
  in the post pass of a regenerate, for the bodies rebuilt in that pass. A headless `load_project_with_brep` has
  neither. Everything that reads topology (face/edge selections, sketches on faces) sees an empty body.
- **Evidence:**
  - observed: `topology` right after `Session::open` found no faces for the current body (probe, 2026-10-04).
  - source: `crates/qymcad/src/gui/io_jobs.rs` `finish_project_load` (~131-137, faces restored, edges not);
    `crates/qymcad-core/src/model/regen.rs` (~1265-1276, edges copied for `report.built` only).
  - test: `crates/engine/tests/it/golden_features.rs` `topology_is_available_after_open`,
    `hole_diameter_follows_its_parameter` (reopen, then edit).
- **How we handle it:** `Session::open` restores `regen_faces` from `Body.faces` exactly like the app
  (`session::restore_faces`; `tests/common::gui_edit_param` does the same so the GUI-path tests stay faithful).
  It also restores `regen_edges` from the live B-reps through `Kernel::edges`, the call the regenerate post pass
  makes (`Session::restore_edges`), so nothing is rebuilt to get edges. `topology`, `select` and every 3B feature
  call `Session::ensure_topology`, which does the same and rebuilds everything once only when a current body has
  no faces (a file saved without them). If that rebuild fails, the document and the shapes (kept as B-rep bytes)
  are put back and the errors returned (test `a_failing_topology_rebuild_is_reported_and_changes_nothing`; before,
  a failed fillet was silently passed through and the body changed). That test also compares timeline ids/kinds.
  If `Shape::edges_info()` is nonempty but `Kernel::edges` yields no usable named edges, restoration refuses
  before falling back to a full rebuild (F-024). Evidence: source `qymcad-kernel/src/kernel.rs:386-399` filters
  zero ids or polylines with fewer than two points; test `session::tests::live_unnamed_edges_refuse_topology_restoration`
  renames a cylinder's edges to zero, proves refusal and retained shape/volume; bypassing the guard fails it.
  Opening with failed edge restoration is refused only if missing shapes or dirty nodes require a rebuild;
  the error identifies the body and the file stays byte-identical. A clean document still opens, with topology
  reporting the problem later. Evidence: `open_edges.rs`
  `open_refuses_unnamed_edges_before_a_dirty_stored_query_rebuild` (box, stored Along(z) query; dirty fillet or
  missing fillet B-rep) and `open_keeps_a_clean_document_with_unnamed_edges_usable`; bypassing the open guard fails.
  Restoration attempts all bodies even if one fails, so unrelated named queries still receive their edge pools.
  Clean-open usability does not authorize later query rebuilds: the shared `rebuild_retrying` preflight refuses
  planned fillet/chamfer queries depending directly or transitively on a live body with an empty edge pool and
  no usable named edges. Errors identify its id and name; parameter/sketch/feature rollback preserves the Project
  and original B-reps. Pick lists and unrelated features are not blocked by this preflight (F-024).
  The safety plan includes dirty sketch dependents: `regen_plan` omits sketch outputs from its dirty set
  (`qymcad-core/src/model/regen.rs:699-734`), but regenerate inserts them (`regen.rs:1159`).
  Evidence: `open_edges.rs` `clean_open_refuses_radius_edit_over_unnamed_edges_without_changing_state`,
  `clean_open_refuses_sketch_edit_over_unnamed_edges_without_changing_state`, and
  `clean_open_refuses_atomic_dirty_baseline_over_unnamed_edges_without_changing_state` compare exact serialized
  Project and every live B-rep. `clean_open_refuses_query_with_transitive_unnamed_ancestor` uses an intervening
  array with named edges. Disabling the shared preflight fails all four regressions.

## F-024 A stored edge *query* rounds every edge after the document is reopened

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (queries evaluated afresh).** A stored edge query is evaluated afresh on
  every rebuild and the cache restores derived names; a descriptive fillet survives an upstream edit and a reopen.
  Test: `golden_stage2::descriptive_fillet_survives_an_upstream_edit_and_reopen`.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Fixed upstream** (d2f2184): a stored edge query reopened in the app rounds only the queried rim, analytic volume to 1e-6 (`stored_edge_query_rounds_one_rim_after_reopen_in_the_app`). The server keeps storing pick lists and keeps the empty-pool refusal for legacy documents; storing descriptions is in docs/BACKLOG.md.
- **What:** a fillet/chamfer whose edges are a descriptive `refs::Ref` (`add_fillet_ref`) resolves it against
  `regen_edges` of its source. When the source was not rebuilt earlier (a reopened document, F-023, then an edit
  of the fillet's own parameter), the pool is empty, the query yields nothing, and for a query without explicit
  descriptors (`Adjacent(OfFeature ..)`, `Oriented`, `Extreme` ...) the empty list reaches the kernel as "every
  edge" (F-025). The node stays green. A full rebuild right after opening does the same, because edges are only
  copied in the post pass. Pick lists (`add_fillet(ids)`) are resolved against the kernel's live edges instead
  (`live_edge_refs`) and are unaffected.
- **Evidence:**
  - test: `golden_features.rs` `stored_edge_query_rounds_everything_after_reopen_upstream_bug`: a cylinder with a
    rim fillet stored as `Adjacent(OfFeature(cap end))`, reopened through the GUI path, radius 2 -> 4: both rims
    rounded (removed 2 x 412.2 mm³). The test asserts the bug; when it fails, QymCAD fixed it.
  - observed: a block with an `Oriented`-query fillet on the 4 vertical edges, reopened and fully rebuilt, had 26
    faces (all 12 edges rounded) instead of 10.
  - control: `golden_features.rs` `stored_edge_query_is_safe_to_inspect_and_edit_after_open` — the same stored
    query reopened in this server (edges restored from the B-reps, `Session::restore_edges`) rounds one rim only,
    on inspection and after editing the radius.
  - source: `regen.rs` `prep_fillet` (~1317-1380), `live_fillet_edges` (~2614-2632).
- **How we handle it:** `fillet` and `chamfer` resolve the agent's selection (ids or description) at creation
  and store a pick list of persistent edge names. Those survive upstream edits that keep the faces' recipes
  (test `descriptive_fillet_survives_an_upstream_edit`, through the server and the GUI path) and QymCAD warns
  `EdgesDropped` when some vanish. Face selections (hole, shell, push face) are stored as queries: the app restores
  faces on open, so they keep working (test `hole_diameter_follows_its_parameter`). Edge queries that *grow* with
  the topology are therefore not available until this is fixed upstream. Documents that already store edge queries
  (made in the app) are safe to edit in this server when their edges restore successfully: the edges restored on
  open (F-023) give the query its real pool, so
  inspecting them changes nothing and a radius edit rounds the intended edges (test
  `stored_edge_query_is_safe_to_inspect_and_edit_after_open`; before the fix, `topology` alone removed 105.5 mm³).
  When live edges cannot be restored, a clean document can still open, but every rebuild path refuses planned
  stored edge queries (`!edges.query.is_pick_list()`, source `qymcad-core/src/refs.rs:202-208`) that depend on that
  body. Transitive ancestry extends `Project::dependents` with sketch projections (F-107). This also refuses a query when
  its unnamed ancestor would rebuild earlier in the same pass; obtaining names by regeneration does not bypass
  the safety check. An unrelated successful edit remains allowed. A full retry can introduce additional query
  nodes, so it is checked before dirtying them. If that retry could be unsafe, the first pass runs on independent
  B-rep copies and its original Project/handles are restored when the retry is refused.
  Evidence: `open_edges.rs` `clean_open_radius_edit_with_named_edges_rounds_only_vertical_corners` derives
  V = 20³ − 4(1 − π/4)r²·20 at r = 3; `clean_open_with_unnamed_edges_allows_an_unrelated_feature` preserves all
  B-rep bytes while adding a datum; `unsafe_full_retry_restores_the_first_pass_project_and_shapes` compares exact
  Project/B-rep bytes after a failed independent contour expands the retry. Disabling retry restoration fails
  its Project byte assertion. The app itself still shows the upstream bug; this refusal is engine-only.

## F-025 An empty edge list means "every edge"

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not rechecked (app not probed).** Two server checks (an empty selection, "only seam
  edges") answer before the app does; the app's own reading of an empty list was not probed. Test:
  `findings_recheck::f025_an_empty_description_is_not_every_edge`.
- **What:** fillet/chamfer with an empty edge list round/bevel every SHARP edge of the body (smooth, tangent edges
  are skipped). A pick list that lost all its edges is refused (`EdgesNotFound`), but a descriptive query that
  resolves to nothing is passed on as empty.
- **Evidence:** source: `regen.rs` `prep_fillet` / `prep_chamfer` (`asked_edges` is computed from
  `picked_descs()`, empty for descriptive queries); `crates/qymcad-kernel/src/kernel.rs` fillet (~657-660: an empty
  list becomes `sharp_edge_ids()`, ~678 `fillet_all`) and chamfer (~800-806 `chamfer_all`); consequence observed
  in F-024.
- **How we handle it:** a feature's final selection that resolves to no edge is refused at creation (test
  `stale_and_foreign_ids_are_clear_errors`); edges are stored as pick lists (F-024).
  Preview selections and intermediate empty sets remain valid: `Query::Ids([])` yields no candidates and
  `Ref::many` permits zero matches. Evidence: `qymcad-core/src/refs.rs:135,453-499`; MCP `edge_corners` cube,
  composition, cylinder, and empty-final-modifier tests. Restoring the early empty-ids guard fails these tests.

## F-026 Revolve: axis and direction

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **property, unchanged.** Revolve direction about the sketch axes is as before. Test:
  `findings_recheck::f026_revolve_direction_about_sketch_y`.
- **What:** `RevolveAxis { axis: 0 = sketch x, 1 = sketch y; datum; line }`; a sketch line wins over a datum axis,
  which wins over x/y. `Reach::Forward` sweeps `[0, angle]` by the right-hand rule about the axis direction (a
  profile at +X on XY revolved 180° about sketch y lands at z <= 0); `Backward` starts at `-angle`; `BothWays` at
  `-angle/2`. With a body `src`, `add_revolve_multi_op` joins (1), cuts (0) or intersects (2) in one node.
- **Evidence:** test: `golden_features.rs` `revolve_direction` (bbox z per direction), `revolve_tube_angles_and_axes`,
  `revolve_cut_groove`; source: `regen.rs` `prep_revolve` (~2505-2560), `revolve_axis_local` (~2463).
- **How we handle it:** world axes and `{origin, dir}` become manual datum axes; world Z needs one too for a
  revolve (datum 0 means "none").

## F-027 Arrays copy the whole body; circular step is 360/count or angle/count

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (rule replaced).** 0.2 spaces a circular array that is less than
  a full turn by angle/(count-1), the last copy at the angle (3 copies over 90 degrees stand at 0, 45, 90; 0.1.1: 0,
  30, 60). A full turn is |angle - 360| <= 0.001 and the step 360/count. The server follows and refuses nothing here.
  Test: `golden_stage4b_copies::circular_arrays_full_turn_span_and_face_axis`,
  `round_d3::d3_11_a_circular_array_is_a_whole_turn_within_a_thousandth_of_a_degree`.
- **What:** linear/circular arrays and mirror take a source *body* and produce one body holding all copies (a
  mirror with `keep` fuses both halves). Circular step: `360/count` when `|angle| >= 359.9`, otherwise
  `angle/count` (3 copies over 90° stand at 0/30/60°). Counts are feature dimensions (`count`, `count2`), so a
  parameter can drive them; steps are `dx dy dz dx2 dy2 dz2`.
- **Evidence:** test: `golden_features.rs` `circular_arrays_of_a_boss`, `linear_arrays_of_a_boss` (count from a
  parameter), `mirror_keeps_or_replaces`; source: `regen.rs` `prep_circulararray` (~2266-2290),
  `prep_lineararray` (~2229).
- **Feature-pattern capability:** there is no native seed-feature or cut-tool array. `FeatureKind` stores a
  body source (`feature.rs:1187-1230`); timeline adders (`model/timeline.rs:1271-1291`) and preparers
  (`model/regen.rs:2230-2290`) pattern that whole body. `qymcad-kernel/src/kernel.rs:1006-1041` clones/unites
  complete Shapes. Native `add_hole_from_sketch` (`timeline.rs:1345-1359`, `regen.rs:2081-2093`, kernel
  `kernel.rs:997-1005`) drills isolated points but has no seed/count/spacing expressions.
  Supported workaround: expression-positioned sketch circles plus one through cut; circle cardinality is
  not parameter-driven. General feature-pattern implementation stopped; options in `tasks/review-u7.md`.


## F-028 Hole tool details

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (the app refuses).** A recess with `dia2` not wider than the bore is
  refused by the app itself (`hole-recess-not-wider`); the server's own check answers first. Test:
  `findings_recheck::f028_countersink_narrower_than_the_bore`.
- **What:** a flat-bottomed cylinder along −normal from `at` projected onto the face; `depth` includes the
  counterbore/countersink; a countersink is a cone from `dia2` at the face to `diameter` over `depth2`. If
  `dia2 <= diameter` or `depth2 <= 0` the step is silently omitted (a plain hole). The position is stored as
  numbers (no feature dimension); there is no "through" flag.
- **Evidence:** test: `golden_features.rs` `holes_*`; source: `crates/qymcad-kernel/src/occt_io.cpp`
  `make_hole_tool` (~128-142), `regen.rs` `prep_hole` (~2064-2110).
- **How we handle it:** the engine refuses a step that would be omitted; `through` stores a fixed 10000 mm
  depth (F-037). Creation is refused when the source body's bbox diagonal exceeds 10000 mm, a safe bound on
  its extent along any hole axis (`through_hole_refuses_stock_beyond_10000_mm`). An explicit depth remains
  available; later stock growth beyond the stored depth can make a hole blind.

## F-029 Seam edges and planar normals

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (the server marks the seam).** A cylinder side has one seam
  line, flagged `seam` in `topology`. Test: `findings_recheck::f029_cylinder_seam_edges`.
- **On v0.1.1-dev.20261026 (2026-10-24):** Seam policy unchanged; see the F-068 note on 0.1.1.
- **What:** a cylindrical face's closing line is an edge whose `edge_face_pairs` entry names the same face twice;
  descriptions such as "along z" include it. Seams are not blendable: the kernel drops smooth edges from a
  fillet/chamfer and moves a seam off an edge that lies along one before blending, refusing the edge if it cannot
  (`occt_io.cpp` `bladeable` / `along_a_seam` / `off_seams_first`, ~317-348). `MeshFace.normal` of a planar face
  is outward. A fillet larger than the geometry fails with a node error ("fillet R15.00 only works edge by edge",
  pinned in the test).
- **Evidence:** test: `golden_features.rs` `holes_plain_blind_and_through` (seams, exact corner fillet next to
  them), `topology_of_a_block` (normals), `too_big_fillet_is_rolled_back_with_the_reason`.
- **Server selection policy (J2/A1):** infer seams from equal adjacent names only on bodies without
  duplicate face names. The bridge returns names, not native `IsSame` identity (`qymcad-kernel/src/lib.rs:
  1314-1332`, `occt_bridge.cpp:3091-3115`). On F-068's repaired cone, equal adjacent names falsely
  classified five edges as seams; keep every blend pick and omit seam flags on ambiguous bodies.
  Tests: `golden_backlog_j2::duplicate_face_names_do_not_identify_seams` and
  `modifiers::hint_tests::ambiguous_body_blend_picks_are_not_dropped_as_seams`; both guard mutations fail.
  Otherwise drop seam ids before creating fillet/chamfer pick lists, emit transient
  `rebuild.notes` with the number dropped, and refuse a seam-only selection. `select` and `topology` retain
  seam edges, marked `seam: true`. Evidence: `golden_backlog_j2::{blend_selections_drop_seams_and_report_note,
  seam_only_blend_selection_is_refused_clearly}` and MCP `backlog_j2::blend_reports_seam_note_and_keeps_preview_seam`.

## F-030 `Largest` ranks edges by chord, not length

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** "largest" ranks rims, not chords; the server computes the true length
  and refuses a body with an edge the app gives no length. Test: `findings_recheck::f030_largest_edge_is_a_rim`.
- **What:** `Project::edge_pool` scores an edge's "area" as |b − a|, so for `Query::Largest` a full circle scores
  0 and an arc scores its chord: on a Ø20 × 10 cylinder the 10 mm seam is the "largest" edge, not the 62.8 mm
  rims. `Largest` is evaluated against the whole pool wherever it is nested.
- **Evidence:** test: `golden_features.rs` `largest_edge_is_the_longest_by_true_length` (returned only the seam
  before the fix); source: `crates/qymcad-core/src/model.rs` `edge_pool` (~2896), `refs.rs` `Query::Largest`.
- **How we handle it:** for edge selections the engine replaces every `largest` with the ids of the longest edges
  by true length (as `topology` reports it) before resolving; edges are stored as pick lists anyway (F-024).

## F-031 The expression evaluator has no recursion limit

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** More than 256 nesting levels are refused without a crash. Test:
  `findings_recheck::f031_deep_expression_is_refused_without_a_crash`.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Native crash fixed** (244bb1b, our #171; nesting cap 256). The server limits (64 levels, 1000 characters) stay as policy.
- **What:** `qymcad_core::expr::eval` is recursive descent (expr → term → power → unary → atom): each `(` costs
  five frames, each unary sign and each `^` (right-recursive) one or two, with no depth or length cap. 100 000
  `(` abort the process with a stack overflow. Parameters are evaluated by the same parser
  (`eval_parameters`), so a file carrying such an expression would crash on open too.
- **Evidence:** test: `crates/mcp/tests/it/protocol.rs` `a_pathological_expression_does_not_kill_the_server` (the
  server died, EOF on stdout, before the gate); source: `crates/qymcad-core/src/expr.rs` (~131-234).
- **How we handle it:** `value::check_expr` (≤ 1000 characters; ≤ 64 nested parentheses, `^`, consecutive signs)
  runs in `Num::eval`, through which every feature and sketch dimension passes before it is stored, and in
  `param_set`. Generated formulas also pass `check_expr` before storage: negative-coordinate magnitude,
  slot half-width, and directed ArcLength with turn subtraction. Valid input can exceed the budget after
  composition; `expression_limits.rs` covers length and depth at each site, with unchanged sketches on refusal.
  Removing the generated checks fails all six regressions. Files are not checked on open
  (docs/SECURITY.md: open trusted files only).

## F-032 A deep query ladder makes the document unsaveable

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (picks are stored).** `shell` stores its selection as picks and so does
  `facing` (round D3), so a union of 250 descriptions builds, saves and reopens (1084 mm3). Where a description is
  still stored (an edge query of a fillet) the app refuses at creation with a general text and the document stays as
  it was. The server caps a union at 512 parts. Test:
  `findings_recheck::f032_a_wide_union_of_descriptions_saves_and_opens`.
- **What:** a stored `refs::Query` is written as nested RON; past the format's recursion limit `save` fails with
  "Exceeded recursion limit, try increasing `ron::Options::recursion_limit`" (and such a file would not load).
  A left-deep `Union(Union(..))` of 150 face descriptions still saved; 300 did not. Upstream `refs.rs` warns
  about the same ladder for pick lists (`Ref::picks` uses a flat `Ids`).
- **Evidence:** observed with a probe (shell open faces = union of n `facing` descriptions: n = 150 saved and
  reopened; 300, 600, 1200 failed to save), 2026-10-05; test: `golden_features.rs`
  `a_wide_union_saves_and_reopens` (failed at save before the fix), `selection_budget`.
- **How we handle it:** unions of id lists become one flat `Ids`; other unions become balanced trees (depth
  log2 n); every stored or resolved selection is limited to 512 parts and a query depth of 48
  (`Sel::to_query`).

## F-033 Arrays have no size limit upstream

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (the app limits it).** The app caps arrays at 10000 copies. The server
  refuses earlier: more than 1000 copies at creation and on a parameter edit ("an array makes at most 1000"), the
  document unchanged. Test: `findings_recheck::f033_array_counts_past_the_limits`,
  `round_d3::d3_11_a_parameter_cannot_grow_a_sketch_pattern_past_1000`.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Native cap added** (2f2e03c: 10 000 copies before allocation). The server cap of 1000 and strict whole counts stay as policy.
- **What:** `prep_lineararray` multiplies the three counts and allocates a transform per copy; nothing caps it, so
  10000 × 10000 would try 10⁸ copies. Counts are feature dimensions, so a parameter edit can grow an array that
  was small when created. Cost measured here: 1000 copies of a Ø2 × 2 cylinder took 1.2 s (debug and release),
  linear in the count.
- **Evidence:** source: `regen.rs` `prep_lineararray` (~2229-2260); observed with a probe 2026-10-05; test:
  `golden_features.rs` `array_copies_are_bounded` (1089 and 1001 copies were built before the bound).
- **How we handle it:** at most 1000 copies per array in total (`patterns::MAX_ARRAY_COPIES`), checked at creation
  and before rebuilding when values are known. The same centralized evaluated guard rechecks the settled native reference scope on parameter/dimension edits, standalone rebuild and open; late violations restore the exact pre-edit archive without another rebuild. Each edited count, like creation,
  must be a whole number in 1..=1000; rounding/flooring invalid expressions is refused. Evidence:
  `golden_features.rs` `edited_array_counts_refuse_negative_numbers` and `edited_array_counts_refuse_fractional_numbers`
  cover linear/circular edits to -5 and 2.5, exact document rollback and V=2*pi*1²*2. Restoring the old coercion
  fails both tests. R4 projected-reference probes initially built 1001 copies or rounded 4.5 to5 after a reference repeat. `golden_medium_r4` and `session::r4_tests` now assert refusal and immediate archive equality across all evaluated paths (`tasks/R4-report.md`). The QymCAD GUI retains its upstream 10000 cap and rounding behavior.

## F-034 Rollback must preserve the original project and B-rep representation

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (one step or no change).** A history step either completes or
  changes nothing (`History::run`). The 0.2 boundary rules are in F-206.
- **What:** the engine once retried a failed pass with the whole timeline dirty (F-005), replacing old shapes;
  `atomic` then restored the document but kept the retried shapes. The historical 22559.52 → 22560 mm³ change
  repaired a wrongly placed sealed pocket (F-017), rather than demonstrating normal cut-depth drift. Datum
  dependency tracking now fixes that geometry, and the rollback fixtures assert the correct open pocket first.
  A refused edit must still preserve exact committed project/B-rep state, including pending dirty flags.
- **Evidence:** test: `golden_features.rs` `a_rolled_back_feature_leaves_old_bodies_bit_identical` (failed with
  exactly those volumes before the fix; now also compares serialized B-rep bytes of the old result bodies,
  with no digest dependency); `rollback.rs` `a_failed_sketch_edit_restores_old_shapes_bit_identically`
  reproduced 22559.519999999993 → 22560 during sketch rollback. Pending engine-level sketch edits can also make
  an atomic feature rebuild old shapes before restoring an older project mesh: test
  `a_failed_feature_uses_a_clean_baseline_for_pending_sketch_edits` (20³ block minus Ø4 through circle: 8000−80π).
  `a_feature_refuses_a_failing_dirty_baseline_before_editing` checks refusal before adding a datum.
  `an_unsolved_parameter_edit_restores_project_and_breps_exactly` and
  `a_failed_parameter_rebuild_restores_project_and_breps_exactly` compare exact project serialization and every
  live body B-rep on the pocket fixture after t 6 → 10; the unsolved path also preserves a pending dirty sketch.
  Source: `crates/qymcad-core/src/model/regen.rs:699-734`, `regen_plan` follows dirty body/datum inputs through
  the timeline, but omits dirty sketch outputs; the edge-query safety preflight adds their dependents (F-023).
- **How we handle it:** `atomic` first rebuilds pending dirty nodes and refuses the new edit if that baseline
  has errors; only then is the project snapshotted. Feature calls remain refused while the dirty baseline cannot
  rebuild. Parameter and sketch edits bypass `atomic`, so they can repair that baseline. Its retry marks only
  newly created nodes dirty. `sketch_edit`
  marks the sketch dirty in a project copy to plan affected bodies, including already dirty nodes, before the
  edit. It retains those original live shape handles and rebuilds on independent B-rep copies; its retry is
  limited to the planned nodes. Failure restores the project and the original shapes without another rebuild,
  preserving exact volume bits. Both paths now use `Session::with_rebuild_copies`; skipping its original-handle
  restore makes both exact-B-rep rollback regressions red (tasks/review-c1.md). `param_set` restores the original
  project directly if a sketch fails to solve,
  since propagation has not rebuilt shapes. Otherwise it snapshots the planned bodies before regeneration,
  rebuilds on independent B-rep copies, retries only planned nodes, and restores the project and original handles
  on failure. Untouched shapes remain live. `open` and `ensure_topology` keep the full retry.
  Shared-helper extraction deliberately strengthens the former early sketch failure by restoring advisory
  diagnostics, and the former parameter/early-sketch paths by dropping shapes absent from the restored
  recipe. The helper comment records this distinction; test:
  `session::tests::failed_rebuild_closure_restores_diagnostics_and_drops_orphan_shapes` injects both before
  a pre-regeneration closure error. Separate warning/shape retention mutations fail the regression.

- **Previously unbuilt planned bodies (J3):** rollback restores absence as well as original handles.
  Keeping only restored-recipe IDs is insufficient when a planned recipe already existed without a live
  shape: a partial rebuild can create its shape before a later node fails. Capture pre-edit shape IDs
  and remove newly present shapes on failure. Test:
  `session::tests::failed_partial_rebuild_drops_shapes_of_previously_unbuilt_planned_bodies` verifies the
  partial extrusion V=4*6*5=120, then missing-sketch failure, exact recipe restoration and absent shapes.
  Restoring the former cleanup by mutation fails the absent-shape assertion.

- **R3 snapshot ownership (observed on the pinned f25f27d):** even a plain `copy_shapes` serialize/restore round-trip can change a pocket B-rep’s bytes before any reporting or rebuild. `tasks/R3-logs/copy-roundtrip-characterization.log` records direct before/after comparisons. Atomic feature refusal retains pre-edit original handles across its entire edit/rebuild/post path. Standalone/open guarded rebuilds retain originals and return actual built-body IDs: on success, originals replace copies for every body never rebuilt, so a clean rebuild preserves all B-rep bytes. Scoped edits retain their enclosing original-handle snapshots. The existing `golden_features::a_rolled_back_feature_leaves_old_bodies_bit_identical` and `rollback::a_failed_parameter_rebuild_restores_project_and_breps_exactly` exposed these two R3 regressions; production mutations and restoration are in `tasks/R3-report.md`.

## F-035 There is no closed (hollow, unopened) shell

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** The kernel still refuses a shell with no face
  to remove (`FacesNotFound`, `qymcad-occt/cpp/shell.cpp`); the server refuses by name before the call. Test:
  `findings_recheck::f035_shell_without_open_faces`.
- **What:** a shell needs at least one face to remove: with none, the kernel refuses with `FacesNotFound` before
  doing anything (inward/outward), and nothing offers a closed hollow body.
- **Evidence:** observed: `shell` without open faces failed with `error-faces-not-found` (review round 1);
  source: `crates/qymcad-kernel/src/kernel.rs` `shell_named` (~844-849).
- **How we handle it:** `open_faces` is required (engine and tool); omitting it is a clear argument error.

## F-036 A two-distance chamfer puts `dist` on a face QymCAD chooses

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** `reference_face` decides which face takes `dist` (2/4 and 4/2 read as
  asked). Test: `findings_recheck::f036_two_distance_chamfer_takes_the_reference_face`.
- **What:** with `ChamferMode::TwoDist` and `ref_face: 0`, which of the edge's two faces takes the first distance
  is the kernel's choice per edge: on a 40 × 30 block, the vertical edge at (+x, +y) put `dist` on the +x face;
  the other three vertical edges put it on the y face. The engine does not expose `flip` / `ref_face`, so an
  agent cannot choose the side.
- **Evidence:** observed with a probe (face areas after a 2/4 chamfer at each corner), 2026-10-05; test:
  `golden_features.rs` `chamfer_vertical_edges` pins the (+x, +y) case. Source:
  `crates/qymcad-kernel/src/occt_io.cpp:1680-1684,1706-1727` chooses the first native adjacent-face traversal
  entry when flip=false/ref_face=0; the API returns only a Shape, with no chosen-reference-face report.
- **Inspection:** compare adjacent face setbacks before/after chamfer; for straight rectangular faces the
  removed face area divided by the selected edge length gives its setback, as that golden test proves.
  Sorted topology adjacency ids do not expose the kernel traversal order.

## F-037 A hole has no through-all; the app's dialog caps the depth at 10000 mm

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (the server picks a long depth).** A hole still has no
  through-all; the server's default depth is 10000, so the hole stays through when the stock grows. Test:
  `findings_recheck::f037_default_depth_hole_stays_through_when_the_stock_grows`.
- **What:** `HoleTool` is `{kind, diameter, depth, dia2, depth2}`; there is no extent or through flag, and `prep_hole`
  reuses the stored depth (or its `depth` expression) on every rebuild. The app's hole command asks for a depth in
  0.1–10000 mm. A "through" depth computed from the stock at creation becomes a blind hole after the stock grows.
- **Evidence:** source: `crates/qymcad-core/src/model/regen.rs:205-214` `HoleTool`, `regen.rs:2068-2081` `prep_hole`;
  `crates/qymcad-part/src/lib.rs:3448` hole command depth cap. observed before the fix: 40 × 30 block, h 10 → 100,
  through Ø6 hole stopped at ≈ 52 mm (volume 118530.01 instead of 117172.57). test: `golden_features.rs`
  `through_hole_stays_through_when_the_stock_grows` (server and GUI path);
  `through_hole_refuses_stock_beyond_10000_mm` (40 × 30 × 20000 stock previously accepted a blind “through” hole).
- **How we handle it:** `depth` omitted = 10000 mm (`modifiers::THROUGH_DEPTH`), the dialog's own maximum. Creation
  refuses a source bbox diagonal > 10000 mm, which bounds the extent along any hole axis. The GUI shows an ordinary
  fixed-depth hole. Later growth beyond that depth can make it blind; this is not an unbounded through-all feature.

## F-038 An outward shell rounds bottom corners with the offset thickness as radius

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (sharp joins).** An outward or centred shell closes with sharp joins (an
  open 40 x 30 x 20 box, 2 mm outward: 8912 mm3, all faces planar). 0.1.1: rounded bottom corners (8707.906). Test:
  `golden_stage4a_body::shell_inward_outward_and_centred`.
- **What:** an outward shell of a rectangular block with its top open creates four spherical bottom corner
  octants of radius equal to wall thickness t: every point of the offset sphere is distance t from its original
  vertex. Its eight cylindrical edge rounds also have radius t.
- **Evidence:** test: `golden_features.rs` `shell_open_top` checks all four sphere radii against t (1e-6 mm
  tolerance); observed mutation: reporting sphere radii as 2r fails the new assertion.

## F-039 The constants `pi`, `tau`, `e` shadow parameters of the same name

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** `e`, `pi` and `tau` are refused as parameter names by the app. Test:
  `findings_recheck::f039_constant_names_are_refused_as_parameters`.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Fixed upstream**: `drivers::check_ident` rejects `pi`, `tau`, `e` (`IdentError::Constant`). Constants are exactly these lowercase names; `PI` is an ordinary parameter (`sketch_behaviour::constant_names_are_not_parameters`). The server keeps its clearer refusal message.
- **What:** the expression evaluator resolves a bare name as a constant first and only then as a variable, so a
  parameter named `e` (or `pi`, `tau`) is never read: a dimension `e` evaluates to 2.718..., silently.
- **Evidence:**
  - observed: a hexagon dimensioned by a vertex at `["e", 0]` with parameter `e = 8` came out with circumradius
    2.718 (area 19.2 instead of 166.3).
  - source: `crates/qymcad-core/src/expr.rs` (~224: `constant(&name).or_else(|| self.vars.get(&name))`, ~256).
  - test: `crates/engine/tests/it/sketch_behaviour.rs` `constant_names_are_not_parameters`.
- **How we handle it:** `param_set` refuses these names (case-insensitive).

## F-040 One sketch solve stops short when an angle dimension's arm must change length

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** An angle `a` 30 to 60 and an arc `R` 20 to 25 are exact to 1e-9 in one
  edit. The 0.1.1 settling loop was not ported. Test:
  `findings_sketch::f040_an_angle_and_an_arc_driven_by_parameters_settle_in_one_edit`.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Fixed upstream** (c899ea7): one solve settles angle arms. The server solves once, and once more only when the first stops between 1e-6 and QymCAD's own 1e-4 bar; with the old loop removed every test passes, and a parameter-driven angle is exact to 1e-6 in the server and in the app (`an_angle_driven_by_a_parameter_settles_in_one_solve_in_the_app`). The text below is history.
- **What:** the solver holds the arms of every `Angle`/`AngleLines` softly at their pre-solve lengths
  (`w_len = 0.1`, arms already set by a `Distance` excepted). An edit that needs an arm to change length ends one
  `solve_sketch` (120 iterations) at a compromise; each further call gains only a fraction. Arcs whose ends are held
  by angle dimensions therefore lag a radius change, and a triangle given a new angle converges at ~0.85× per call.
  The GUI solves once per parameter edit, so the part comes out slightly wrong there.
- **Evidence:**
  - observed: sector arc (radius + two `AngleLines`), radius 20 → 25: residuals 0.119, 3.5e-3, 2.9e-6, 2.5e-9 on four
    successive calls; the same edit through the GUI path gave r = 24.996 (−0.5 mm³ on 1472.6). A circle (radius
    only) converges in one call. Replacing the angles by coordinate dimensions: residual 8e-16 after one call.
  - source: `crates/qymcad-core/src/solver.rs` (~231-275, `angle_arms`).
  - test: `crates/engine/tests/it/golden_sketch.rs` `sector_gui_radius_edit_rebuilds`,
    `hexagon_gui_radius_edit_with_rotation`, `hexagon_parametric_radius_literal_angle_gui`; `sketch_behaviour.rs`
    `a_dimension_moves_free_geometry`.
- **How we handle it:** the engine re-solves until the residual stops dropping (`solve_settled`, ≤ 200 calls).
  When the radius or the angle of an arc end or a polygon rotation is parametric, the direction is an `ArcLength`
  from a reference point instead of an angle dimension (F-045): no arms, so a GUI edit settles in one solve.
  Plain-number arcs/rotations keep radius + angle dimensions (friendlier to edit by hand; only a hand edit in the
  app can change them). Angle dimensions added with `sketch_constrain` and driven by a parameter may still land
  slightly off after a GUI edit — not measured in the app.

## F-041 A tangency at its own contact point is invisible to the rank analysis (QymCAD's slot reports 4 + 4)

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal of a left-out tangency).** The slot is fully
  defined and its contact tangency counts. But 0.2 judges a `Tangent` between a line that ends on an arc end and that
  arc "redundant" and writes nothing (`qymcad-ops/src/sketch/check/holds.rs`, `HeldTie::LeftOut`), so the line stays a
  secant. The server measures such a tangency (line against round, round against round, as the angle between the
  selected curves) and refuses it atomically when it does not hold; one that holds still answers "the constraint
  already holds". Ellipses and splines say "not verified" in `note`. Test:
  `findings_sketch::f041_a_dimensioned_slot_is_fully_defined_and_a_contact_tangent_counts`,
  `constrain_native::two_arcs_one_degree_apart_miss_by_one_degree`.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Fixed upstream** (4767faf, our #168): slots keep QymCAD's four `Tangent` constraints and report (0, 0); a tangent on a line ending on an arc is stored as `Tangent` and removes one freedom. Both rewrites are removed; their tests assert the native kinds and were red with the old rewrites restored. The app's own rank-gated add paths (`independent_of`, `add_constraint_if_independent`) judge a new contact tangency before it is stored, so the app may still drop it (reasoned from source by the review, not run). The text below is history.
- **What:** `Tangent{a, b, c}` where `a` or `b` already lies on the circle (an arc endpoint) is a second-order
  condition: its Jacobian row is parallel to the arc's intrinsic `PointOnCircle`. `add_slot_entity` uses four such
  tangencies, so a slot with its centres and radius dimensioned still reports `sketch_dof` = (4, 4). The GUI hides
  the redundancy markers for sketches with tangencies but shows the dof count from `sketch_dof`. Adding such a
  tangent by rank (as `sketch_constrain` does) would be refused as redundant.
- **Evidence:**
  - observed: fully dimensioned slot → (4, 4).
  - source: `crates/qymcad/src/gui/redundant_flag.rs` (module doc and tests), `crates/qymcad-ui-state/src/lib.rs`
    `flagged_redundant` (~8972).
  - test: `golden_sketch.rs` `slot_is_fully_defined_and_extrudes`; `sketch_behaviour.rs`
    `a_line_ending_on_an_arc_can_be_made_tangent`.
- **How we handle it:** the slot's tangencies are rewritten as `Perpendicular` between the side and the radius to
  its contact point (same geometry, first order); `sketch_constrain` tangent on a line that ends on the arc does the
  same. The GUI then shows perpendicular glyphs instead of tangent ones.

## F-042 Entity adders and the points they share

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **property, unchanged.** Adders still weld within about 1e-6 (1e-7 is the same point,
  5e-4 a new one; the 1e-3 tolerance of 0.2 does not apply here). A circle centred on a vertex gets its own centre
  plus a `coincident`. Test: `findings_sketch::f042_adders_share_points_within_the_weld_tolerance`.
- **What:** `add_line_entity` (and rect/arc/slot/polygon vertices) reuse any existing non-system point within
  1e-6 (`sketch_point_at`), so a polyline end and an arc end at the same coordinates become one point; the frame
  (origin, anchor, axis guides) is never adopted. A circle/arc/polygon/slot centre (`radius_center_at`) also reuses
  an ordinary point there — a circle centred on a polyline vertex takes the vertex as its centre — and gets a node
  of its own only when the point found is already some curve's centre (one radius variable per centre). An entity
  may therefore share points that earlier geometry already dimensions. `add_arc_entity` and `add_slot_entity` return `()` (new entities are found by diffing
  `entities`; the slot pushes side, arc around c2, side, arc around c1). `add_polygon_param` adds a construction
  circle, `PointOnCircle` per vertex, n−1 `Equal` and a radius `Diameter` without expression: 3 dof left (centre,
  rotation).
- **Evidence:** source: `crates/qymcad-core/src/model/sketch.rs` (~3043-3105, `radius_center_at` ~3095, 3141-3265);
  test: `golden_sketch.rs` `three_lines_close_a_triangle`, `arc_joins_a_polyline_into_a_tombstone`;
  `sketch_behaviour.rs` `circles_on_a_vertex_share_or_get_their_centre`; `golden_shared_rect.rs`
  `rectangle_on_previously_pinned_corners_follows_its_parameters` and `_gui_parameters` share two earlier pinned
  corners, verify DOF (0,0), and check V=w*h*t and the bbox after server/GUI width edits. Bypassing independent
  rectangle size dimensions fails with DOF (0,2).
- **How we handle it:** every entity, rect and circle included, adds its dimensions only when independent
  (`add_constraint_if_independent`, F-049), so a shared point is not dimensioned twice.

## F-043 Signs and units of dimension values

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (solver replaced).** The sketch solver was replaced. An angle of
  200 is refused atomically; 150 is set and opens the arm towards -x. Test:
  `findings_sketch::f043_angle_and_point_line_dimension_values`.
- **What:** `Angle`/`AngleLines` are unsigned, 0..180 (`atan2(|cross|, dot)`): the side comes from the geometry.
  `DistancePL.d` is signed (the side); `eval_parameters` writes `±|expr|` keeping the stored sign. A `Diameter`'s
  expression value goes to `d` unchanged — a diameter when `diam`, a radius otherwise.
- **Evidence:** source: `crates/qymcad-core/src/solver.rs` (~1093-1128, 1166-1180), `crates/qymcad-core/src/model.rs`
  `eval_parameters` (~2412-2431). test: `golden_sketch.rs` `hexagon_rotation_follows_an_expression`,
  `sketch_entities_and_constraints_end_to_end` (protocol, point-to-axis distance).
- **How we handle it:** angle dimensions are used only for plain numbers (folded into 0..180, the side from the
  geometry; 0/180 become horizontal and ±90 vertical constraints); parametric directions use `ArcLength` (F-045).
  Point-line distances take their sign from the current geometry. (An earlier `angle_expr` that rewrote angle
  expressions was never reached and has been removed.)

## F-044 A sketch edit does not rebuild the features built from it

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (rebuild is by recipe key).** A sketch edit rebuilds what is
  built from it (a node needs work exactly when its recipe key differs). Established by reading the 0.2 sources.
- **What:** `mark_sketch_dirty` marks only the sketch node; the bodies change at the next regenerate.
  `dependents_of(sketch id)` lists the features that read the sketch.
- **Evidence:** source: `crates/qymcad-core/src/model/timeline.rs` (~1384, 1514); test: `sketch_behaviour.rs`
  `editing_a_sketch_rebuilds_its_features`.
- **How we handle it:** `Session::sketch_edit` rebuilds when the sketch has dependents and rolls the edit back if a
  feature that built before now fails; the sketch tools use it. Rollback restores original live shapes rather
  than rebuilding the old recipe (F-034; test: `a_failed_sketch_edit_restores_old_shapes_bit_identically`).

## F-045 Dimensions keep their side: a coordinate expression cannot change sign; arc length is directed

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **property, unchanged (refusals by the app and the server).** A sign change of a
  coordinate formula is refused by the app ("past the limits"). Arc angle formulas are refused by the server ("not
  available in QymCAD 0.2"). Test: `findings_sketch::f045_an_arc_end_angle_formula_crosses_180_degrees`,
  `golden_stage3_rest_transform::signed_formula_coordinates_and_refusals_are_atomic`.
- **What:** an axis `Distance` measures `|Δ|` (residual `|Δ| − d`), and `eval_parameters` writes `d = expr` as is, so
  an expression that turns negative can never be met. `DistancePL` is re-signed as `±|expr|` with the stored sign,
  so it keeps its side whatever the expression does. The solver's side flip (mirror a point and re-solve) fires only
  for a violated axis dimension, never for a negative `d`. So a point dimensioned `t-20` cannot cross the axis when
  `t` goes 10 → 30, and `r*cos(rot)` breaks when `rot` crosses 90°, in the app as well. The exception is
  `ArcLength`: `R·θ` with θ the counter-clockwise sweep from `a` to `b` in [0, 2π), so it gives a direction over a
  whole turn.
- **Evidence:**
  - source: `crates/qymcad-core/src/solver.rs` (~988-1013 axis residual, 41-114 side flip, 1156-1165 arc length),
    `crates/qymcad-core/src/model.rs` `eval_parameters` (~2416 Distance, ~2425 DistancePL, ~2436 ArcLength).
  - observed before the fix: hexagon rot 30° → 120°: first vertex stayed at x = 4.99 (expected 0.0), GUI volume
    506.8 instead of 779.4; sector a1 120° → 240°: 300π instead of 700π on both paths; square at x = `t-20`,
    t 10 → 30: committed as a least-squares compromise centred at 0.
  - test: `golden_sketch.rs` `hexagon_rotation_crosses_90_degrees(_gui)`, `sector_end_angle_crosses_180_degrees(_gui)`,
    `a_coordinate_that_would_cross_zero_is_refused`.
- **How we handle it:** parametric directions (arc ends, polygon rotation) are `ArcLength` dimensions from a
  construction point on the +x side of the centre (`Horizontal` + `PointOnCircle`, role `angle_reference` in
  `sketch_info`), `len = (r)*(a)*pi/180`, valid while the angle stays in the turn it was created in ([0°, 360°)
  for 0..359°). Negative turns explicitly group the subtraction operand, e.g. `(rot)-(-360)`;
  `golden_negative_direction.rs` tests -30° -> -120° using C+R(cos(theta),sin(theta)) on server and GUI paths.
  Restoring the old `(rot)--360` expression fails the formatting regression (the pinned parser accepts it today).
  Horizontal + PointOnCircle also admit a -x reference. No natural flip was observed for r 10 -> 100 -> 5,
  centre (20,30) -> (200,300) -> (5,300), and rotations 30 -> 120 -> 210 -> 300 -> 30 on both paths
  (`golden_reference.rs`). Rotating a triangle and its reference by 180° does preserve every raw constraint;
  `sketch::tests::a_flipped_angle_reference_is_refused_and_rolled_back` proves this alternate branch and full
  rollback. The engine checks free ArcLength references after each settled solve and refuses a -x reference
  through the residual/rollback path. This guard is engine-only; the pinned GUI does not gain it.
  Linear coordinates still cannot cross zero: `param_set` refuses such an edit and rolls back
  (F-040 settled solve + residual check); in the app the sketch would not solve. Decision (2026-10-05): keep the
  refusal, and the server instructions tell the agent to place the origin so parametric coordinates keep their
  sign. Splitting sums into positive terms (works for some expressions only) and far anchors (zoom the GUI view
  out) were rejected. See ADR [0006](adr/0006-sign-crossing-coordinates.md).

## F-046 Deleting an entity drops spline control points and free dimension helpers

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** Spline nodes are kept when an unrelated entity goes; a hexagon `rot`
  30 to 120 gives an x extent of 2r. Test:
  `findings_sketch::f046_removing_an_unrelated_entity_keeps_splines_and_a_polygon_turn`.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Fixed upstream** (our #166): `delete_entities` keeps spline controls and helpers of surviving geometry. The temporary markers are removed; with them disabled all 440 tests passed before removal. That shows the markers are no longer needed; no test can be made red by restoring them. Splines in files saved by 0.1.0 are a separate loss on load (F-075). The text below is history.
- **What:** `delete_entities` keeps only points used by entities, the frame and midpoints. Spline control points
  and angle-reference points are none of these, so removing unrelated geometry drops them and their constraints,
  including ArcLength driving a parametric arc end or polygon rotation (F-045).
- **Evidence:** source: `crates/qymcad-core/src/model/sketch.rs:685-705` `delete_entities`; engine helper creation:
  `crates/engine/src/sketch/entities.rs:493-497`. Observed: "spline control point 4 was dropped"; test:
  `sketch_behaviour.rs` `removing_an_entity_keeps_splines`, `golden_sketch.rs`
  `unrelated_removal_keeps_parametric_polygon_direction` and `_gui` (rotation 30° → 120° stayed at 30° before
  the fix; x extent √3 r instead of 2r).
- **How we handle it:** `sketch_remove_entity` protects spline controls and free helpers tied to surviving
  entity/spline points with temporary self-Midpoint markers. Points owned exclusively by the removed entity
  are not protected, so their dimensions disappear too. Existing Midpoints/frame points need no markers;
  cleanup removes only the marker ids inserted by the call. Evidence: `sketch_removal.rs`
  `removing_a_line_drops_its_endpoint_dimension_to_surviving_geometry` and
  `removing_an_entity_keeps_a_preexisting_self_midpoint`; targeted over-protection/unscoped-marker mutations fail.
  The polygon regression also verifies helpers disappear when their owner is removed.
  Removing the last direction dimension prunes its reference and leftover Horizontal/PointOnCircle supports;
  removing a support first keeps the point while ArcLength still uses it. Evidence:
  `removing_the_last_direction_dimension_prunes_its_angle_reference` checks all three deletion orders and the
  regular hexagon's one newly free rotation (DOF (1,0)); disabling cleanup fails the regression.

## F-047 Reference radius/diameter dimensions are refreshed from circles only

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** A reference radius on an arc follows `R` 20 to 25. Test:
  `findings_sketch::f047_a_reference_radius_on_an_arc_follows_the_arc`.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Fixed upstream** (our #167): reference radii on arcs follow the arc. The refusal is removed; `a_reference_radius_on_an_arc_does_not_go_stale` was red with the old refusal restored. The text below is history.
- **What:** `update_driven_dims` takes radii from `Circle` entities; a reference radius on an arc keeps its creation
  value (20 after the arc's radius became 25).
- **Evidence:** source: `crates/qymcad-core/src/model/sketch.rs` `update_driven_dims` (~2641-2650, 2681-2685);
  test: `sketch_behaviour.rs` `a_reference_radius_on_an_arc_does_not_go_stale`.
- **How we handle it:** `sketch_constrain` refuses reference radius/diameter dimensions on arcs.

## F-048 Reference (driven) dimensions take no part in solving or counting

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **property, unchanged.** A reference dimension changes no freedom (dof stays (0,0)); a
  driving copy is refused atomically. Test: `findings_sketch::f048_a_reference_dimension_changes_no_freedom`.
- **What:** `is_driven()` constraints are filtered out before `solver::dof` (`sketch_dof`), before the solve
  (`solve_sketch_inner`) and in `add_constraint_if_independent`; their values are rewritten from the geometry after
  each solve (`update_driven_dims`). Adding one never changes dof or redundancy.
- **Evidence:** source: `crates/qymcad-core/src/model.rs` `is_driven` (~1113), `crates/qymcad-core/src/model/sketch.rs`
  `sketch_dof` (~292-298), `add_constraint_if_independent` (~355-371), `solve_sketch_inner` (~2506-2515); test:
  `sketch_behaviour.rs` `a_conflicting_dimension_is_refused_and_rolled_back` (reference part: dof stays (0, 0)).
- **How we rely on it:** `sketch_constrain` skips the over-constraint check for reference dimensions.

## F-049 Independence is the rank of a numeric Jacobian at the current geometry

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **property, unchanged (the app refuses a contradiction).** Independence is still the
  rank at the current geometry. A contradictory `parallel` is refused by the app ("contradicts ..."); an implied
  `vertical` answers "already holds" with dof (0,0). Test:
  `findings_sketch::f049_a_contradictory_constraint_is_refused_and_an_implied_one_changes_nothing`.
- **What:** `add_constraint_if_independent` (and `sketch_dof`) compute the rank of a forward-difference Jacobian
  (`h = 1e-6`) of all non-driven constraints plus the entity intrinsics, at the current coordinates. A constraint is
  added only if the dof drops. It is local: a constraint that holds only after a large move, or a second-order one
  (F-041), is judged by the current configuration; satisfaction is not checked.
- **Evidence:** source: `crates/qymcad-core/src/model/sketch.rs` `add_constraint_if_independent` (~355-371),
  `crates/qymcad-core/src/solver.rs` `dof` (~1217-1257); test: `golden_sketch.rs` `three_lines_close_a_triangle`,
  `sketch_behaviour.rs` `circles_on_a_vertex_share_or_get_their_centre`, `an_implied_constraint_is_not_added`.
  `a_line_distance_refuses_a_contradictory_rank_dependent_parallel` demonstrates a vertical length-10 line
  against the x axis: adding Parallel is rank-dependent although unsatisfied.
- **How we rely on it:** entity dimensions are filtered through it; `sketch_constrain` compares `sketch_dof` before
  and after (more redundancy = refused; a fully implied geometric constraint is checked for satisfaction by its own
  residual before being skipped) and still requires the solve to reach residual ≤ 1e-6. For a line-line distance,
  omit the required Parallel only when it is both rank-dependent and satisfied; otherwise contradictory
  parallelism refuses the whole constrain call and restores the sketch. Parallel's raw residual is an
  unnormalized cross product (mm², source `qymcad-core/src/solver.rs:1024-1030`); the engine compares the absolute
  cross product of unit directions (sin(theta) < 1e-9). Evidence: `sketch_parallel.rs`
  `implied_parallelism_uses_angle_tolerance_at_any_line_length` accepts a 5e-10-radian deviation for both
  1 mm and 1e6 mm lines; restoring the raw residual refuses the long line. The contradictory A1 regression
  still passes.

## F-050 Native deletion relinks consumers; its dependency graph omits some structural references

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not rechecked (not probed).** A reading of 0.2 shows one reference list that drives
  dependencies, which would end the omitted references. But the same gap exists for datums: a datum on a face or edge
  holds a topological name, so the native cascade does not reach it (F-169). Deletion of other structural references
  was not probed.
- **What:** the app deletes body-producing nodes with `delete_feature_op` / `delete_feature_with_dependents`
  and removes returned live-shape ids. A noncascade operation relinks consumers to its consumed source and
  translates persistent names; a source-less operation can leave consumers red. Sketch deletion has separate
  pool cleanup. Native `dependents` includes body/sketch inputs and face placement, but not datum ancestry,
  sketch datum hosts, revolve axes, sketch-driven holes, associative datum points/two-point axes, thicken
  join targets, or some component-copy inputs. `copy_source` identifies a component whose active body is read.
- **Evidence:** source: `qymcad-part/src/lib.rs:4099-4120`; `qymcad-core/src/model/timeline.rs:20-155,275-413`,
  `feature.rs:2547-2553,2567-2632`, `model/timeline.rs:1210-1233`, `model.rs` `PointDef`, `AxisDef`, `PlaneDef`. Tests: `usability_undo` source/cascade/axis
  cases and `history_tests` native point, sketch-hole, and rollback-bar cases; omitted references failed first.
- **How we handle it:** extend the closure, refuse dependent deletion by default, delete explicit cascades in
  reverse order with native operation/sketch cleanup and datum pool removal, preserve the surviving rollback
  prefix, and rollback failed regeneration. Original live handles plus independent B-rep copies give exact
  modelling undo with 16 snapshots (ADR [0008](adr/0008-session-delete-and-undo.md), F-034).

## F-051 Native shell counts expose sealed cavities and disconnected solids

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (warning).** The server warns "2 shells and 1 solids" for a
  sealed cavity; an open pocket gets none. Test:
  `findings_recheck::f051_a_sealed_cavity_warns_an_open_pocket_does_not`.
- **What:** `Shape::shell_count` counts OCCT shells with `TopExp_Explorer(TopAbs_SHELL)`. A normal solid has
  one shell; an interior cut yields outer and inner shells, while an open pocket still has one. Disconnected
  copied solids can also produce multiple shells. `Shape::solid_count` counts OCCT solids, allowing an excess
  shell count to distinguish internal shells from disconnected solids with one shell each.
- **Evidence:** source: `qymcad-kernel/src/lib.rs:862-870`, `occt_helical.cpp:1336-1350`. Tests:
  `usability_warnings::{a_pocket_inside_stock_warns_and_names_the_feature,a_normal_open_pocket_does_not_warn}`
  derive interior V=20³−4*6*3.001 and open V=20³−4*6*3 (entry clearance F-017).
  `disjoint_array_copies_do_not_warn_about_a_void` derives V=3*2*3*4=72 with three shells/three solids;
  restoring shell-count-only detection makes it fail.
- **How we handle it:** feature-named warning when excess shells increase relative to the old/source body;
  disconnected solids stay silent. Also inspect each stored B-rep on open, including clean opens without
  regeneration (`opening_unchanged_sealed_geometry_checks_the_stored_body_for_voids` derives the same interior
  volume). Export/render repeat the current warning strings (`backlog_output_history` compares against
  `doc_info` and retains render's image). Session diagnostics survive failed edits/undo, and are not stored in `.qcad`
  (ADR [0009](adr/0009-advisory-geometry-diagnostics.md)).

## F-052 Stored B-reps can disagree with the recipe without a rebuild error

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not rechecked (needs a fixture).** The 0.2 cache carries a stamp of the document key;
  a fixture with a substituted cache is needed to check.
- **What:** the IO loader restores stored shapes independently of dirty feature expressions. Regeneration can
  replace them with different geometry while reporting no error. Bbox padding tolerance (F-016) must not be
  converted into a large volume allowance: a deeper pocket changes volume without changing the stock bounds.
- **Evidence:** `usability_warnings::opening_stale_stored_geometry_warns_about_the_rebuilt_body` stores a
  20*30*6 B-rep alongside dirty height 10, then opens with V=20*30*10; `opening_stale_pocket_warns_even_when_the_bbox_is_unchanged`
  changes depth 3→4 with delta V=4*6*1=24; unchanged dirty boolean rebuild stays silent.
  `opening_legacy_sealed_plate_reports_the_stored_shell_difference` reconstructs F-017's legacy preparation:
  stored V=60*40*10−30*16*3.001 versus rebuilt V=60*40*10−30*16*3, a 0.48 mm³ difference, with shells 2→1
  and faces 12→11. `opening_detects_a_face_count_difference_with_equal_volume_and_bounds` splits four cube
  walls: V=20³ and bounds unchanged, faces 4*2+2→6. `opening_stale_disjoint_array_reports_solid_counts_without_a_void_warning`
  changes three disjoint 2*3*4 prisms to two, reporting solids 3→2 and faces 18→12 without a void warning.
  Native face count is the sum of `Shape::face_kinds` (source: `qymcad-kernel/src/lib.rs:890-892`).
- **How we handle it:** compare stored and rebuilt shell/solid counts exactly and face counts when available,
  in addition to volume/bbox on open: 0.05 mm per bound from F-016 and
  `max(1e-6,1e-9*max(|Vold|,|Vnew|))` mm³ numerical volume tolerance. Warn with body/name and before/after
  metrics with four decimals, bbox only beyond its tolerance, and guidance that rebuilt geometry is now used
  and save updates the file. Include shell/solid/face differences and flag excess stored shells as a sealed
  void even when the rebuild repaired it. Unconditional bbox formatting fails the same-bbox pocket regression;
  equal metrics and counts still cannot prove identical geometry (ADR 0009).

## F-053 Signed corners, including curved junctions, require local face geometry

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (native lean).** Concave and convex edges come from the native `Leaning`
  junction (1 concave, 17 convex on the probe part). Test: `findings_recheck::f053_concave_and_convex_edges_of_an_l`.
- **What:** `Shape::edge_face_pairs` returns the two adjacent faces; seams can repeat a face. `refs::Query`
  has no concave/convex filter. Tessellated triangle winding follows outward OCCT face orientation, swapping
  vertices for reversed faces. An incident triangle supplies the local inward face tangent.
- **Evidence:** source: `qymcad-kernel/src/lib.rs:1314-1332`, `occt_bridge.cpp:60-68,3091-3115`,
  `qymcad-core/src/refs.rs` `Query`; MCP `edge_corners::concave_and_convex_select_l_profile_corners_along_y`.
  `golden_curved_corners` checks boss/plate and both bore rims, the concave counterbore floor/wall circle
  (larger radius; the smaller-radius shoulder is convex), two-cylinder wall intersections, an elliptic oblique
  rim and cone/plane rims. Volumes derive from prisms, cylinders, disc overlap and the frustum formula.
  Its boss-base fillet adds `2π[R*r²(1−π/4)+r³(5/6−π/4)]` by Pappus; independent r/d/h/t edits follow through
  the reopened server and native GUI paths. Source: `face_cylinder` in `qymcad-kernel/src/lib.rs:1243`,
  edge analytic centre/axis/radius in `qymcad-core/src/geom.rs` `MeshEdge`, native smooth flags in
  `qymcad-kernel/src/lib.rs:953-994`. The kernel's `face_axis` (`lib.rs:1211`, `occt_io.cpp:680`) returns a
  cone's reference-axis origin and direction, not apex/angle data; there is no general surface-normal-at-point
  getter. `topology::normal_tests::cylinder_normal_corrects_a_facet_that_reverses_a_shallow_sign` supplies an
  8° facet error reversing a 4° corner sign, recovered by the exact radial normal. Its alignment-fallback test
  covers zero and near-zero radial/facet dot products. The shallow conical spotface golden checks omission
  with a formula-derived removed volume. `topology::corner_tests::native_spline_crease_with_changing_sign_is_omitted`
  builds a valid closed native Bezier solid of volume `240-10-4/15 mm³`; its curved continuous crease changes
  sign away from the midpoint. All five facet samples clear their margins and include both corner signs.
  A straight-seam prototype instead had one shared tessellated side despite changing surface normals;
  every fraction read the same facet normal, so boundary curvature is required for this fixture's tessellation.
  `golden_planar_corners` checks two convex 135° boundaries of a 45° chamfer (V=3160 mm³), a concave
  90° V-groove bottom (V=3136 mm³), and a convex 30° wedge (V=600√3 mm³), including formula bounds,
  edge positions/lengths and planar adjacency. Before correction the chamfer and wedge were omitted.
  Reverting only planar normals to mesh uncertainty fails the wedge; reverting plane and line allowances
  fails the chamfer too. `topology::corner_tests::straight_polyline_detection_uses_relative_collinearity`
  checks two-point/subdivided lines, three length scales, curved and degenerate polylines.
  `topology::normal_tests::narrow_native_cylinders_and_cones_keep_their_curved_normal_path` checks
  native 0.1° cylinder/cone sectors against the frustum-volume formula times `0.1/360`; both pass
  mesh planarity but must keep the curved path. Removing the analytic-type guard fails the test.
- **How we handle it:** for distinct adjacent faces, dot face A's local inward tangent with face B's
  outward normal: positive = concave, negative = convex. Coordinate-matched shared sides at five arc-length
  fractions (0.1,0.3,0.5,0.7,0.9) orient the tangent by outward winding. Cylinder normals are radial;
  cone normals use their axis plus the meridian slope from that face's vertices (F-059). Native circle/arc
  tangents and collinear native line directions are oriented by shared-side winding with `1e-6` allowance.
  Cylinder normals and proven native planes also receive `1e-6`; cone normals retain delta(1°), and other
  facet normals/tangents receive delta(0.3 rad), where delta(theta)=2*sin(theta/2). Mesh-only plane normals
  receive the conservative allowance in F-060. All sample signs must agree and clear the sum of allowances.
  Seams, native smooth edges, degenerate samples and ambiguous signs are not selected. Native smoothness
  includes shallow sharp edges below ~1.5° (occt_io.cpp:778-804); the omission count includes those unless
  every sample's normals agree within `1e-6`. Unknown curved G1 facets can therefore count as uncertain.
  Five samples and mesh-error allowances remain engineering checks, not a formal bound on arbitrary unsampled
  surface behavior. Empty previews state body-level requested/opposite corner counts, distinguishing corners eliminated by
  other composition conditions (MCP `backlog_review` box and cone/plane tests), adding a `between` example
  only for source ancestry with at least two solid-creating extrude/revolve features (modifiers do not count); fillet/chamfer repeat the hint on empty matches. Corner previews
  also report "omitted N uncertain edges" (MCP `backlog_selection`, `edge_corners`; ADR 0010).

## F-054 Native face sketch origins are projected coordinate origins

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (axis rule replaced).** The origin is unchanged: the projection
  of the world origin on the face plane (probe). The axes changed: seen from outside, 0.2 gives +Z: X/Y; -Z: X/-Y; +X:
  Y/Z; -X: -Y/Z; +Y: -X/Z; -Y: X/Z. 0.1.1: +Z X/Y, -Z Y/X, +X Y/Z, -X Z/Y, +Y Z/X, -Y X/Z, as below. Test:
  `findings_recheck::f054_face_sketch_origin`, `stage2_fixes::face_sketch_axes_follow_the_face_seen_from_outside`.
- **What:** `PlaneFrame::world_aligned` sets origin=n*dot(point,n). Positive coordinate axes satisfy x×y=n:
  +Z X/Y, −Z Y/X, +X Y/Z, −X Z/Y, +Y Z/X, −Y X/Z. Tilted faces use normalized Z×n as x and n×x as y.
  `Project::sketch_frame` resolves native hosts and GUI origin shifts in the sketch owner's local space.
- **Evidence:** source: `qymcad-core/src/feature.rs:144-193`, `model/sketch.rs:3356-3400`,
  `model/assembly.rs:1566`; `usability_info` face-frame, server/GUI height-following and component-placement tests.
- **How we handle it:** multiply the native frame by its owner's world transform for `sketch_info`/`doc_info`;
  unresolved frames report null. Describe the origin/axes in tool docs (ADR [0011](adr/0011-report-native-sketch-frames.md)).
- **Sketch point materialization:** the GUI creates the origin when entering sketch edit (`qymcad/src/gui.rs:
  1442-1450,1389-1401`), but frame and axis guides remain lazy (`qymcad-core/src/model/sketch.rs:2875-2892,
  2954-2993`). The server keeps its existing lazy origin/frame/guide policy: special points appear when geometry
  or constraints need them, usually after the first sketch_add. The named origin/x_axis/y_axis constraint
  aliases materialize their needed reference points (`engine/sketch/constrain.rs::geo`). Tool descriptions
  document this; no speculative eager creation of all points or change to existing id allocation.

## F-055 A cylinder's underlying axis origin is not centred on its trimmed face

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not rechecked (raw app value not read).** The probe reads the server's `topology`,
  which puts the axis point at the face centre (z 30 for a cylinder z 25..35). The app's raw axis origin was not read.
  Test: `findings_recheck::f055_cylinder_axis_point_is_at_the_axial_centroid`.
- **What:** `Shape::face_cylinder` returns an underlying surface's axis origin, unit direction and radius. A
  cylinder starting at z=25, height 10, returns origin z=25; the trimmed face's axial centroid is z=30.
- **Evidence:** source: `qymcad-kernel/src/lib.rs:1243` `face_cylinder`; test:
  `usability_info::cylinder_axis_point_is_at_the_faces_axial_centroid` failed first: got 25, expected 30 ± 1e-6.
- **How we handle it:** report axis point o+dot(c−o,d)*d at the face's axial centroid; this lies on the axis,
  not on the curved surface. Radius/direction stay native (ADR 0011).

## F-056 Native undo restoration preserves handed-out ids and immutable source bytes

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (ids are not reused).** Ids are typed and `next_id` is not
  rolled back by undo; held body picks use `BodyKey`. Sources are embedded in the document. Established by reading the
  0.2 sources.
- **What:** `Project::keep_ids_past` preserves max(snapshot.next_id, live.next_id). Native documentation describes
  held body picks aliasing a new node if undo restores the earlier allocator counter. `clone_without_source_data`
  retains source records with empty payloads; `take_source_data_from` moves bytes from live sources matched by id.
  Native `remove_sketch` removes the embedded source too, so restoring a deleted sketch also requires retaining
  its removed original outside the snapshots.
- **Evidence:** source: `qymcad-core/src/model.rs:4253-4285`; tests: `usability_undo::undo_never_reuses_a_removed_body_id_or_held_pick`
  and `history::snapshot_tests::snapshots_omit_source_bytes_and_restore_them_on_undo_and_failure`. Removing
  id preservation reproduces id 19 reuse; full clone retains payloads; omitting byte transfer loses the source.
  Source: `qymcad-core/src/model.rs:2520-2533`; test:
  `history::snapshot_tests::undo_restores_source_bytes_removed_by_native_sketch_deletion` first restored an
  empty source instead of 2048 bytes; it also verifies failed-call rollback, original allocation reuse,
  preservation of the enclosing boundary, and release after 1 deletion + 16 edits evicts its snapshot.
- **How we handle it:** use all three APIs in session history; preserve exact recipe/B-reps while intentionally
  keeping published ids monotonic on undo (ADR 0008). Share deletion's enclosing MCP snapshot. Move removed originals
  into a session archive while history needs them, then recover/prune them without copying their byte buffers.

## F-057 Stored Project body pools can be inspected without rebuilding geometry

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** `save_bundle` refuses an empty document over a full file and keeps a
  `.bak`. The server keeps its own empty-save guard (ADR 0012).
- **What:** `qymcad_io::load_project` returns the stored Project, including its body pool, without regenerating
  features. Native save can replace this file even if the new Project is empty. Explicit-path saves may also
  replace a different nonempty model; MCP reports pre-save target existence as `replaced`.
- **Evidence:** source: `qymcad-io/src/project_file.rs:162-199`; MCP
  `usability_polish::empty_save_requires_override_to_replace_a_body_containing_file` first allowed overwriting
  after undo. It now verifies unchanged file bytes on refusal, delete/undo, explicit/default paths, override,
  new empty files, and replacement of already empty files. Disabling the guard fails the regression.
- **How we handle it:** empty result documents inspect existing targets and refuse to replace stored bodies
  unless `allow_empty=true` (ADR 0012). Pathless saves additionally require the saved/loaded first body-producing
  node id/kind to remain in the timeline; parameter edits preserve it, undo/delete replacement can remove it.
  `save_lineage` verifies unchanged file bytes on refusal, normal/reopened edits, explicit path/overwrite override,
  initially empty files and `doc_new` requiring a path; MCP
  `backlog_review::save_reports_fresh_and_replaced_targets` checks fresh/repeated/associated/different-model
  saves, reopening the replacement against prism V=10*12*2; disabling the guard fails (ADR 0014).

## F-058 Reported face and sketch contour areas come from tessellation

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **property, unchanged (the server says so).** Face areas are still measured on the
  display mesh (a cylinder r5 h10 side reads 0.085% low). The `topology` and `FaceInfo.area` descriptions say it.
  Test: `findings_recheck::f058_curved_face_area_comes_from_the_mesh`,
  `round_c::c8_the_face_area_phrase_says_what_0_2_measures`.
- **What:** face areas sum mesh triangle areas; sketch contour areas use the shoelace sum of contour points.
  These are approximate for curved geometry, rather than native B-rep surface integrals. Curved areas can
  lie below analytic by up to ~2% on very small curved regions, including planar faces with curved
  boundaries, in measured examples; this is an observation,
  not a guaranteed bound. The approximation varies with tessellation, angular deflection and shape.
- **Evidence:** source: `qymcad-core/src/geom.rs:675-695` (`meshface_from_triangles`), `:242-252`
  (`Contour::signed_area`); engine `topology.rs` copies `MeshFace.area`, and `sketch.rs` uses `signed_area().abs()`.
  Observed: live final-test report (`tasks/qymcad-tests/final-test-report.md` in the 3d_modeling project)
  reported roughly 0.1–0.2% discrepancies on curved areas. Additional accepted H1-H4 live measurements
  (2026-10-08): Ø8 floor −0.37%, full sphere −0.38%, small sphere patches −0.72..−0.79%.
  Additional round-I live observation (2026-10-09): R=.2 sketch circle area was ~1.8% low.
  For an n-sided inscribed circle mesh, shoelace area / analytic area is `n*sin(2*pi/n)/(2*pi)`;
  face triangle areas have additional surface sampling effects, so angular deflection alone is not a
  universal relative area bound.
- **How we handle it:** `topology` and `sketch_info` descriptions state the approximation and direct agents
  to analytic dimensions for exact areas. B-rep volume remains the exact geometry check.


## F-059 A native cone's generator can be recovered from its own vertices

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (native surface kinds).** 0.2 reports native surface kinds and
  lean; no fit from vertices is needed. Test:
  `findings_recheck::f065_rounded_pocket_floor_is_a_native_plane_and_bounds_hold_over_reopen`.
- **What:** `face_axis` exposes origin/direction, and vertices from the same native cone satisfy r(z)=r0+s*z
  in its meridian plane. Their widest axial span determines s=dr/dz; every vertex is checked against that line.
  The generator axis+s*radial is perpendicular to the normal radial-s*axis. Triangle winding chooses its
  outward sense, including inward bore faces. Degenerate axial spans or failed fits retain facet uncertainty.
- **Evidence:** `topology::normal_tests::native_cone_meridian_normals_match_formula_and_outward_winding`
  uses native R=10,r=5,h=5*tan(alpha) cones at 0.9/3/5/10/20/45°; V=pi*h*(R²+Rr+r²)/3 and normal
  (sin(alpha)*cos(phi),sin(alpha)*sin(phi),cos(alpha)) agree within 1e-7, including reversed winding/axis.
  Mesh coordinate rounding limits tighter slope comparisons. The analytic circle-tangent test proves
  (-sin(phi),cos(phi),0) even at chord-midpoint samples; reversing its cross product makes it fail.
  `golden_curved_corners::shallow_countersink_rims_are_convex_and_follow_server_and_gui_edits` checks
  20/10/5/3/30/45° circular rims and server/native GUI depth edits against bore+frustum overlap volume.
  Before fix: "20 degree countersink rim must be convex"; restoring full cone uncertainty fails at 10°.
  The 0.9° spotface remains omitted and reports one uncertain edge, excluding its seams.
- **How we handle it:** analytic cone normals retain a one-degree engineering allowance; native circle/arc
  tangents use a numerical allowance. Slopes ≥3° are verified; below ~1.5° native smoothness can omit rims.
  Unrefined facets retain the full 0.3-radian allowance and may need ~20–30° or more, depending on both faces
  and tangent. Expose degree thresholds and omission counts in selection/fillet descriptions (ADR 0010).

## F-060 Few curved triangles do not establish native planarity

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (native surface kinds).** 0.2 reports native surface kinds;
  planarity is not read from few triangles. Test:
  `findings_recheck::f065_rounded_pocket_floor_is_a_native_plane_and_bounds_hold_over_reopen`.
- **What:** one triangle always passes `planar_normal`. `Project::face_sphere` is a vertex fit, not a kernel
  type getter, and requires at least 12 vertices. `Shape::face_kinds` exposes aggregate native surface counts,
  not a per-id plane getter; its seven slots are plane/cylinder/cone/sphere/torus/freeform/other.
- **Evidence:** source: `qymcad-core/src/model/assembly.rs:2330-2375`, `qymcad-kernel/src/lib.rs:888-893`,
  `occt_helical.cpp:1354-1376`. `single_triangle_native_sphere_must_not_receive_a_plane_normal` reduces
  the face mesh of a native R=2 sphere to one triangle (V=4*pi*2³/3); before fix and after guard-removal
  mutation: "native sphere must not receive a plane normal even with one triangle".
  `sparse_mesh_only_planes_keep_uncertainty_that_prevents_shallow_wrong_signs` checks decreasing allowances
  for 1/2/100 triangles and omission of a wrong 9° facet sign; forcing numerical allowance makes it red.
- **How we handle it:** reject axis-bearing faces, fitted spheres and mesh planes on bodies with no native
  planar surfaces. An axis-free face on a body with only plane/cylinder/cone types is a proven native plane.
  In mixed bodies, mesh-planar faces use delta(max(0.3/sqrt(n),acos(0.99999))), n=triangle count, instead of
  exact allowance; even dense patches retain nonzero uncertainty. Native torus/freeform identity cannot be
  assigned per face from aggregate counts, so uncertain mixed patches remain conservative rather than guessed.
  The pinned bridge has no per-face torus-type getter: `face_kinds` counts tori only in slot 4
  (`lib.rs:888-894`, `occt_helical.cpp:1350-1376`). Torus faces therefore remain `other` in topology and kind
  selections; aggregate counts cannot justify assigning an individual face kind.

## F-061 One-sided native cuts include a 0.001 mm entry seam

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **property, unchanged (the server describes it).** The 0.001 mm set-back at the entry of
  a one-sided cut remains (an internal cut is 4 x 6 x 5.001; an entry from the top face is exact). `extrude` says so.
  Test: `findings_recheck::f061_one_sided_cut_entry_setback`.
- **What:** native `tool_extent` extends the entry end 0.001 mm behind the sketch plane for one-sided cuts
  with zero `down`, regardless of whether the plane coincides with a stock face. Internal planes remove extra
  material; at a stock boundary the extension lies outside stock. Through-all and symmetric reach bypass it.
  The far stock boundary has separate outward clearance for breaking through.
- **Evidence:** source: `qymcad-core/src/model/regen.rs:2587-2610,2949-3006`; test:
  `golden_cut_clearance::internal_cut_entry_seam_and_top_face_cut_agree_on_server_and_gui_paths` derives
  internal V=20*30*20-4*6*(depth+.001), floor z=3-.001, and top-entry V=20*30*20-4*6*depth, floor z=20-depth;
  depth 4 then 5 agrees through server and native GUI parameter edits.
- **How we handle it:** extrude and plane_offset explain the exact-floor pattern: sketch at the stock top
  and cut in reverse, so entry clearance is outside material; preserve native recipes without compensation.
  No native disable-seam extent flag exists. F-017's dependency workaround remains independent.


## F-062 Native selections have binary intersections and no kind query

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (selections are the app's own).** Selections are the app's own
  `SubRef`/`Picked` with a native query vocabulary.
- **What:** `refs::Query::Filter` is a binary intersection; no native geometric-kind variant exists.
  Existing edge modifiers store resolved persistent ids (F-024), while face modifiers persist native queries.
- **Evidence:** source: `qymcad-core/src/refs.rs:69-115`; MCP `backlog_selection` checks 3/200-operand
  intersections, 0/1 refusal, the existing 512-part budget, taxonomy equality and acceptance of all three face
  modifiers. `golden_selection_kinds::kind_selected_fillet_survives_server_and_gui_parameter_edits` checks
  V=(20*16-4*(1-pi/4)*r²)*h and eight cap arcs of length pi*r/2 on server/native GUI edits; mutating line
  filters to select circles makes both taxonomy and geometry regressions red.
- **How we handle it:** balance N-operand MCP intersections and retain F-032's size/depth limits. Lower
  kind previews using topology's shared classifier; `curve` matches arc/other edges, excluding full circles.
  Edge modifiers keep normal pick storage. Face modifiers containing a kind leaf freeze the complete
  resolved selection as picks at creation; selections without kinds retain dynamic native queries.
  Frozen selections do not rediscover new faces; dynamic kind discovery needs an upstream Query change.
  Native `Query::is_pick_list` (`refs.rs:202-208`) excludes `Filter`, so freezing leaves alone would bypass
  shell's asked-versus-opened check (`model/regen.rs:1442-1449`). ADR 0013 records the full-selection policy.
  The three face golden tests inspect whole-selection picks and derive prism/hole/shell/push volumes on
  creation/server/reopened/native-GUI edits. The partial-loss shell unit regression replaces a box source
  with a cylinder after selecting its top and two sides, proving refusal when two openings vanish.
  Restoring leaf-only storage makes this regression silently shell only one face.


## F-063 Native mesh rounding depends on world coordinates, including small chamfer cones

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (native surface kinds).** 0.2 reports native surface kinds and
  lean; no fit to world-coordinate mesh rounding is needed. Test:
  `findings_recheck::f065_rounded_pocket_floor_is_a_native_plane_and_bounds_hold_over_reopen`.
- **What:** native tessellation exports f32 vertices, promoted to f64. A small cone near x/y=±20 retains
  that coordinate rounding after subtracting its axis origin. Local meridian scale alone can reject a valid
  r(z) fit, losing analytic normals and falsely counting plane/cone tangent boundaries as uncertain.
- **Evidence:** source: `qymcad-kernel/src/lib.rs:2039-2057` (`doc_to_bodies`, f32 `vbuf` and f64 promotion).
  Test: MCP `backlog_review::chamfer_chain_tangent_junctions_are_not_uncertain_corners` reconstructs a
  40×40×10 box, two top x-edge R1 fillets, Ø8 through hole, and 0.5 chamfer on cylinder boundaries.
  Four conical end patches each have two nonseam straight plane/cone boundaries, length 0.5√2, at
  midpoint z=10−1=9 or z=10−0.5/2=9.75. Exact OCCT probe (`BRepAdaptor_Surface`, `BRepLProp_SLProps`,
  edge parameters at fractions 0.1/0.3/0.5/0.7/0.9) gives matching outward normals at all eight edges:
  angle 0°, internal dihedral 180°. Plane normals are (±1,±1,0)/√2 or (±1,0,1)/√2.
  Meridian fit residuals are 1.55–2.03e-6 mm versus the former local tolerance 1e-6 mm;
  f32 spacing near 20 is 2^(4−23)=1.9073486328125e-6 mm. Accepted fitted cone normals differ from
  their adjacent plane normals by at most 0.714e-6, below the unchanged 1e-6 sampled G1 threshold.
  Before fix the regression reports eight uncertain edges. Restoring local-only fit tolerance reproduces it.
  `topology::normal_tests::cone_meridian_fit_at_large_coordinates_accepts_f32_rounding_but_rejects_noncone_deviation`
  checks r(z)=1+0.37z translated to world coordinates near 1000 mm after f32 promotion, rejecting a
  0.01 mm meridian deviation above the coordinate-scaled tolerance. Local-only tolerance fails acceptance.
- **How we handle it:** include absolute mesh coordinate scale in the cone-fit residual tolerance while
  retaining the existing axial-span check, one-degree cone allowance and sampled G1 threshold. Seams and
  these verified tangent junctions contribute no uncertainty count. Truly shallow rims remain uncertain.
  Bare corner and positive `and` previews replace corner leaves with uncertain ids before evaluating other
  conditions, except that a positive intersection requiring both signs is impossible and reports no omission.
  MCP `backlog_review::contradictory_corner_intersection_has_no_omission_note` and
  `nested_contradictory_corner_intersection_has_no_omission_note` check flat/nested intersections on a
  formula-verified 0.9° countersink with one uncertain rim.
  Union/subtraction/tangent-chain compositions report only the uncertain body total and explain that
  corner filters treat those edges as neither concave nor convex, without any causal or result-membership
  claim. `backlog_review::uncertain_note_in_nonmonotone_compositions_is_truthful` checks minus/union;
  `subtracted_corner_filter_note_makes_no_membership_claim` covers a corner filter on the subtracted side,
  including a circular uncertain rim retained in the result. `uncertain_union_note_reports_body_total_without_membership_claims`
  checks two shallow rims with one included through a union pick branch; the note still reports the body total.


## F-064 Fillet and chamfer contours propagate beyond the selected edge ids

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (explicit switch).** The reach of a blend is an explicit option,
  `TangentChain` by default; the server sets it (R1 walks the whole chain). Test:
  `findings_recheck::f064_a_fillet_on_one_edge_of_a_rounded_outline`.
- **What:** `BRepFilletAPI_MakeFillet` and `BRepFilletAPI_MakeChamfer` construct contours of tangent-continuous
  edges when adding a seed. Thus kernel blending can modify edges absent from the resolved pick list, without
  a warning. Corner filtering excludes G1 face junctions; contour propagation concerns tangent continuity
  along consecutive edges, which is a separate property. `select` previews only the selected edges.
- **Evidence:** source: `qymcad-kernel/src/occt_io.cpp:887-908` (`mk.Add` for selected edges),
  `:997-1028` (explicitly handles generated faces from unselected edges), `:1534-1536,:1659-1661`
  (native fillet/chamfer builders). Installed OCCT `BRepFilletAPI_MakeFillet.hxx:85-88` documents
  tangent-edge contour construction; `BRepFilletAPI_MakeChamfer.hxx:62-67` documents propagation through
  mutually tangent edges delimiting tangent support-face series. Test: MCP
  `backlog_review::kernel_chamfer_extends_beyond_cylinder_selection` uses F-063's model. The preview has
  2*4+3=11 cylinder boundaries: two four-boundary fillet cylinders plus two bore rims and its seam. Its
  four end arcs seed contours that add four vertical stock corners and two top end edges absent from preview.
  Equal setbacks bisect orthogonal support planes, creating four normals (±1,±1,0)/√2 and two
  (±1,0,1)/√2; none exists before chamfer. The result has all six without a warning. Exact removed volume:
  `[4(h-r)+2(L-2r)]c²/2 + π(rc²-c³/3) + 2π(Rc²+c³/3)`, h=10,L=40,r=1,R=4,c=.5 mm.
  These are straight triangular prisms, four quarter-cylinder end bevels and two bore-rim bevels,
  derived by integrating the difference of radius-squared cross sections; test tolerance 1e-6 mm³.
  The preview also selects the four long G1 boundary lines of the two fillet cylinders. At those
  plane/cylinder junctions the outward radial normal equals the adjacent plane normal, (0,±1,0) or
  (0,0,1), so the internal dihedral is 180°. They remove no volume: the formula excludes any term for
  them and agrees with the native volume difference within 1e-6 mm³. F-063's exact outward-normal
  probe gives corresponding 180° evidence for the generated plane/cone G1 junctions.
- **How we handle it:** describe propagation explicitly in fillet/chamfer tool documentation; preserve native
  behavior and selected-edge preview. No inferred face-count warning: ordinary corner patches, splitting
  and merging make that criterion unsound. A future positive-evidence warning could inspect actual output
  Blend face names with source edge ids outside the picks (source: `model/regen.rs:2763-2789` prepares all
  edge blend names). This would be incomplete for unnamed/duplicate edges; native contour enumeration would
  require an upstream FFI addition.


## F-065 Upstream sphere fits can accept a flat rounded pocket floor

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (native surface kinds).** A rounded pocket floor is a native
  plane; bounds hold over a reopen. Test:
  `findings_recheck::f065_rounded_pocket_floor_is_a_native_plane_and_bounds_hold_over_reopen`.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Planar case fixed upstream** (0646b3c, our #172): `face_sphere` rejects the flat floor (`native_sphere_fit_rejects_a_single_coplanar_floor_mesh`). The 2% radius tolerance is unchanged for curved faces, so the server residual check stays.
- **What:** `Project::face_sphere` is a least-squares fit to this face's mesh vertices, not a native
  surface query. Unscaled normal equations with an absolute pivot cutoff do not reliably reject a
  numerically singular coplanar point set. Its 2% radius residual and 0.9 normal cosine checks can then
  accept a large spurious sphere over a wide plane. This is an upstream bug candidate.
- **Evidence:** source: `crates/qymcad-core/src/model/assembly.rs:2330-2345,2367-2437,2443-2465`.
  Repro: fixture `crates/engine/tests/fixtures/hanging_shelf.qcad`, pocket floor face 1073741842;
  268×170 R15 stock, 260×162 R11 pocket cut from z=10, R4 bottom loop fillet. The floor's
  support plane is z=10−0.001 (F-061); all its edges lie on that plane, yet upstream returns a sphere.
  `golden_acceptance::shelf_floor_is_planar_after_open_and_rebuild` failed before the server fix
  with `left: Sphere, right: Plane`. Minimal fit-only repro:
  `upstream_sphere_fit_accepts_a_single_coplanar_floor_mesh` loads stored mesh data and places only that
  floor in regen_faces, then calls `Project::face_sphere` without a native Shape or recipe rebuild. Every
  referenced vertex has z=10−.001, and the accepted sphere contradicts their radial distances beyond
  coordinate precision. Native `face_cylinder`/`face_axis` are kernel queries
  (`crates/qymcad-kernel/src/lib.rs:1211-1225,1243-1266`); no per-face native plane/sphere getter exists.
- **How we handle it:** validate the fitted radial residual of every vertex on the same face against
  16·f32::EPSILON·max(1,radius,absolute coordinates,absolute center coordinates), allowing mesh
  coordinate rounding (F-063) and fit arithmetic, rather than a percentage of radius. Rejecting the
  spurious fit lets the existing planar-normal path report the floor, and avoids excluding it from
  corner normals. Sphere precedence remains for actual sphere fits, protecting sparse curved patches.
  The original residual-only fix failed when restoring the native 2% allowance; F-068 subsequently adds
  native zero-sphere and degenerate-support checks, so that mutation alone no longer bypasses validation.
  Outward shell corner spheres
  (`golden_features::shell_open_top`) and the single-triangle native sphere guard remain green.


## F-066 Unmeshed torus bounds explain the shelf's open-time inflation

- **Version:** v0.1.0-dev.20261001 (OCCT 7.9.3)
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** The box of a torus is the same before and after a reopen. Test:
  `findings_recheck::f065_rounded_pocket_floor_is_a_native_plane_and_bounds_hold_over_reopen`.
- **What:** `Shape::bbox` calls `BRepBndLib::Add`, using triangulations when present, otherwise geometric
  enclosures. Saved binary B-reps exclude triangulations; clean open deserializes those shapes and its no-op
  dirty regenerate retains them. Dirty feature rebuilds tessellate the new shapes, so bounds differ.
  The four outer top-rim corner faces are native tori, not B-splines: unmeshed OCCT torus bounds use
  enclosing points at radius `(major+minor)*sec(pi/8)`. Here major+minor=15, giving excess
  `15*(sec(pi/8)-1)=1.2358830044 mm`, plus native tolerance, exactly explaining the open bbox.
- **Evidence:** source: `crates/qymcad-kernel/src/lib.rs:1508-1510`, `occt_helical.cpp:764-770`,
  `occt_io.cpp:23-27,76-84`, `kernel.rs:170-171`; engine `session.rs` open/deserialization and
  `regenerate_dirty_with_shapes`. OCCT V7_9_3 sources: `src/BRepBndLib/BRepBndLib.cxx:91-106`,
  `src/BndLib/BndLib_AddSurface.cxx:277-279`, `src/BndLib/BndLib.cxx:96-110,1540-1548`.
  A direct OCCT probe on fixture body 123 identifies its four torus enclosures; `AddOptimal(shape,false,false)`
  agrees with formula extents ±134×±85, but no optimal getter is exposed by the pinned Rust kernel.
- **How we handle it:** reporting (`result_bodies`, open stored/rebuilt metrics and thus doc_info/render/undo)
  measures vertices of `tessellate_merged(max(.005,diagonal*1e-5))` on an independent B-rep copy.
  Bodies up to 500 mm diagonal use .005 mm; larger imports use size-adaptive accuracy to avoid
  runaway mesh growth (native size-scaling rationale: `lib.rs:1568-1574`). The native tessellator
  cleans/replaces triangulations even through `&Shape` (`occt_bridge.cpp:133-153`); copying avoids observer
  mutation. Merged meshes include all solids (`lib.rs:1542-1566`). Incomplete face coverage, nonfinite
  vertices or failed copies/meshes fall back to native conservative bounds. Deflection is nominal, with
  f32 coordinate rounding (`occt_bridge.cpp:52-58`, `lib.rs:2039-2057`); curve extrema can be slightly
  under-bounded. The native rescue mesher disables surface-deflection control (`occt_bridge.cpp:167-176`),
  so this is an engineering approximation, not a universal certified containment or error bound.
- **Tests:** `golden_acceptance::shelf_bounds_are_tight_on_open_rebuild_and_save_round_trip` checks
  ±268/2×±170/2×[0,17] with tolerance `.005+f32::EPSILON*134`, derived from requested chord deflection
  and coordinate precision, including doc_info, render, save/reopen and parameter rebuilds. Reporting preserves
  B-rep bytes and the live native bbox/triangulation state. Sphere bounds are tested at r=2 and
  r=1000 against ±r and the size-derived deflection tolerance. Before fix: `got -135.23588310438592, expected -134 ± 0.005015974044799805`.
  Switching back to native-first bounds makes the same regression red; restored from /tmp backup.
  MCP `backlog_selection::opened_shelf_reports_tight_bounds_in_both_fields_and_render_caption` checks both
  doc_open bbox fields, doc_info and the caption through actual tool handlers.


## F-067 Revolved cone parameterization can defeat a later mouth chamfer (upstream candidate)

- **Version:** v0.1.0-dev.20261001 (OCCT 7.9.3)
- **On v0.2.0-dev.20261211:** **live in 0.2, not guarded (the app refuses).** On the -X side of the construction axis
  the kernel refuses the mouth chamfer ("rounding stopped ... 2 edges") and the document stays as it was; +X builds.
  Nothing wrong is built, so no server check. A question for the authors. Test:
  `findings_recheck::f067_revolved_cone_mouth_chamfer_both_sides`.
- **What:** revolving equivalent cone profiles on opposite sides of a construction axis can create different
  cone surface-frame handedness. Pinned OCCT can refuse the cone/plane mouth chamfer on the indirect frame,
  even though the solid is valid and the same distances fit the equivalent direct-frame geometry. Axis sign
  alone is not the cause: reversing the requested revolve axis changes handedness/success while the cone's
  axial sign can stay unchanged. This is an upstream parameterization bug candidate; no exact failing
  OCCT internal branch is claimed. QymCAD's seam rescue repairs some simple cases, so negative-side
  profiles do not universally fail.
- **Evidence:** source: `crates/qymcad-core/src/model/sketch.rs:3765-3776` resolves a line axis from its
  endpoint difference; `model/regen.rs:2511,2553-2558` forwards it; `crates/qymcad-kernel/src/kernel.rs:495`,
  `occt_bridge.cpp:2793-2800` call `BRepPrimAPI_MakeRevol`. Chamfer seeds use `BRepFilletAPI_MakeChamfer`
  (`occt_io.cpp:908`), retrying after seam rescue (`:1658-1665`). The source itself warns a reversed
  circular frame makes cone/plane chamfers fail (`:1467-1469`). Any native failure maps to
  `ChamferTooBig` (`kernel.rs:817`), so the distance diagnosis is not proof of an oversized chamfer.
- **Minimal native OCCT repro:** box [-15,15]×[-15,15]×[0,10]; revolve the XZ face with points
  (0,-1),(3.375,-1),(1.875,11),(0,11) about +Z for 2*pi and subtract it; chamfer the two mouth circles
  .5 mm with `BRepFilletAPI_MakeChamfer::Add(distance,edge)`. Reflect the profile in x=0, reversing point
  order to retain face winding. Direct OCCT (no QymCAD rescue) succeeds for the original/direct cone frame,
  fails for reflected/indirect; reversing the axis swaps success. `BRepCheck_Analyzer` accepts the cut.
  The cone radius is r(z)=3.25−.125*z: intended bottom Ø6.5/top Ø4 with 1 mm same-taper overrun.
- **Server repro/controls:** `golden_revolve_chamfer::centered_conical_seat_chamfers_from_both_profile_sides`
  proves both centered profiles work through QymCAD rescue with formula frustum and bevel volumes.
  `upstream_negative_side_shelf_refuses_each_mouth_but_axis_reversal_recovers` reflects fixture profiles
  around their own x=±119 axes, preserving r(z), all other geometry and pre-chamfer volume. Every one
  of the eight native mouth-circle chamfers fails, and reversing the construction-axis endpoints recovers.
  `negative_side_revolve_chamfer_error_suggests_profile_or_axis_workaround` initially failed because
  `chamfer 0.50 too big` omitted advice; disabling the new advice reproduces that failure.
- **How we handle it (option b):** only after a native ChamferTooBig failure whose complete consumed-body ancestry contains a revolve, retain the
  native reason explicitly as the kernel's reason (which does not prove an excessive distance), and add
  conditional advice: first try a smaller distance; for a full turn draw the axis line toward the sketch's +y with the profile at larger x than the
  line, or reverse its endpoints. Orientation alone does not predict failure; overlapping cones can matter,
  while clean-block controls pass both ways. User-facing text omits internal finding references. Partial-turn
  endpoint reversal changes the sweep. Preserve recipes/axes; a cone axis sign cannot prove frame handedness,
  and replacing moving line axes by static datums loses their dependency. A future full-turn-only hidden
  reversed line sharing original endpoints could preserve motion, but requires a sketch/recipe policy and
  does not cover opposite-side multi-profiles or generic datum axes. Automatic normalization is deferred.


## F-068 Seam repair can duplicate blend face names and hide conical surface identity

- **Version:** v0.1.0-dev.20261001 (OCCT 7.9.3)
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** After the seam repair the +X cone has 9 faces and no duplicate names.
  Test: `findings_recheck::f067_revolved_cone_mouth_chamfer_both_sides`.
- **On v0.1.1-dev.20261026 (2026-10-24):** **Fixed upstream for rebuilt geometry** (5e334fc, 81c0dda, 0eb0c3b; our #173): rebuilt cone chamfers have no duplicate face names (`rebuilt_cone_chamfers_have_unique_face_and_edge_names`). Files saved by 0.1.0 still carry duplicates, so the guards stay.
- **Upstream bug candidate / minimal repro:** block 15×15×10; XZ closed profile
  (0,-1),(-3.375,-1),(-1.875,11),(0,11); construction axis (0,-2)→(0,12);
  revolve cut 360°, chamfer both mouth circles .5 mm. Stored fixture
  `tests/fixtures/cone_negative_chamfer.qcad` has 11 faces, ids 1073741836 and 1073741837 twice.
  Reverse only the axis endpoints (`cone_negative_axis_reversed.qcad`): 9 unique faces.
- **Naming evidence:** `crates/qymcad-kernel/src/occt_io.cpp:1331-1347` divides closed surfaces for seam
  repair; `:1459-1460` copies an original edge name to all matching new pieces. `name_blend_faces`
  (`:922-949`) restarts `piece=0` for every source-edge occurrence and gives its first generated face
  `names[k]`. Distinct seam pieces can therefore receive the same blend name. Chamfer seam retry and
  subsequent unification use this path (`:1658-1671,:1508-1516`). Candidate causal mechanism, not a
  claim that every split surface or every negative-side revolve fails.
- **Classification evidence:** native OCCT probe on stored QYMB B-reps (format `occt_io.cpp:19,64-79`,
  `BRepAdaptor_Surface::GetType`) finds six planes, three cones and two B-splines, zero spheres.
  836 appears Cone then BSpline; 837 appears BSpline then Cone; split metadata is zero on both pairs.
  Control has six planes/three cones. Native `face_axis` (`occt_io.cpp:680-696`) stops at the first
  matching persistent id and accepts only Cylinder/Cone. Thus 837's spline hides its later cone;
  836 incorrectly supplies the first cone's axis to both rows. `Shape::face_kinds` (`lib.rs:888-894`,
  `occt_helical.cpp:1354-1376`) exposes only aggregate counts; there is no per-face surface-type getter.
  `Project::face_sphere` remains the mesh fit in F-065. Two coaxial circles fit a common sphere:
  for radii r1,r2 at heights z1,z2, its center height is
  `(r1²-r2²+z1²-z2²)/(2*(z1-z2))`; radial residual cannot distinguish a two-ring band.
- **Server policy:** ADR 0016; native zero-sphere counts disprove fits only when freeform/other counts are
  also zero: those surface representations can describe a sphere. Coplanar points and points on
  at most two axial levels about a boundary-plane normal also disprove sufficient sphere support.
  Circle metadata is absent on the rescued spline rings; native `edges_info` exposes 25 f32 curve samples
  (`occt_io.cpp:752-762`, `lib.rs:985-1003`) but populates circle metadata only for GeomAbs_Circle
  (`occt_io.cpp:764-777`). Noncollinear boundary samples supply a candidate unit axis; requiring all
  sphere-fit vertices on at most two perpendicular planes is the rejection proof, even for spline rings. Keep the
  f32 radial tolerance. Flag ambiguous topology ids, warn, and refuse selections resolving to them
  with a full-turn axis/profile workaround, including explicit ids and descriptive face operands nested
  in edges_of/between. Document open/info and feature results repeat the naming warning for result bodies.
  The model remains inspectable/renderable/exportable.
- **Tests:** `golden_round_i` verifies both unchanged fixtures, formula frustum/bevel volume, no false
  spheres, warning/flags, ambiguous selection refusal and all control face selections. Before fix:
  `ambiguous face selection must be refused, got Ok((37, [1073741836, 1073741836]))` and
  `a straight conical bevel cannot be spherical`. Removing sphere guards / selection refusal separately
  makes their respective regressions red; restored by editing /tmp backups. The mixed-native-sphere
  regression in sphere_fit_tests defeats the aggregate shortcut and fails without spline-boundary candidate
  normals, proving the two-ring rejection itself. Rotated-plane and two-/three-ring geometric tests cover
  support degeneracy independently. Nested explicit face-reference regression fails without name validation.
- **J2 guard evidence:** `sphere_fit_tests::freeform_native_faces_do_not_disprove_a_geometrically_valid_sphere_fit`
  injects exact R2 spherical vertices over a native Bezier/freeform B-rep to unit-test the aggregate decision;
  it does not claim that the B-rep itself is spherical. The pinned Rust API exposes Bezier patches but no
  sphere-to-NURBS conversion. Native aggregate slots are documented in `qymcad-kernel/src/lib.rs:888-894`;
  `occt_helical.cpp:1354-1376` classifies Bezier/B-spline as freeform. Geometric support/residual guards still
  reject the repaired cone fixture. `corner_planar_normal_itself_rejects_a_validated_sphere_fit` supplies
  four exact sphere latitude triangles whose normals all appear planar, proving the direct fitted-sphere
  guard. Removing either guard separately is red. Both regressions follow initial behavioral failures.
  A3's `face_is_planar_itself_rejects_a_validated_sphere_fit` reuses the formula R2 latitude mesh, proving
  the same fitted-sphere guard inside `face_is_planar`, rather than relying on callers; removal is red.
- **Edge-name investigation (J2, closed without a new policy):** the unchanged repaired fixture has 25
  distinct edge names. Rebuilding its chamfer at .25/.5/.75 mm also yields 25 distinct edge names in every
  case, with four ambiguous face rows confirming seam rescue. Test:
  `golden_backlog_j2::seam_repaired_chamfers_keep_unique_edge_names_in_investigated_cases`, including
  formula-derived volume checks. No duplicate edge name reproduced; inferred edge ambiguity alone does not
  justify an untested policy. A reproduced fixture would unblock adding mirrored edge checks.


## F-069 The kernel gate is a non-reentrant mutex with no ownership query

- **Version:** v0.1.0-dev.20261001
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (no kernel gate).** A per-document `KernelHost` lock replaces
  the gate; its `trial_if_free` and `ask_if_free` never wait. Established by reading the 0.2 sources.
- **Evidence:** `crates/qymcad-kernel/src/kernel.rs:68-71` declares a function-local static
  `std::sync::Mutex<()>` and returns `MutexGuard<'static, ()>` from kernel_gate(). Recursive acquisition
  cannot be used; the pinned public API exposes neither the mutex nor current-thread ownership.
- **Server policy:** reporting_bbox always acquires the gate; its callers result_bodies/info/render document
  that the current thread must not already hold it. Public open/save/rebuild/export/undo callers now
  state the same precondition. No reporting-only debug assertion: a thread-local flag
  would miss raw/native acquisitions, and a contention probe cannot distinguish other-thread locking from
  recursion. Centralizing every native acquisition would be a separate cross-module change. Existing
  reporting isolation/sphere/shelf/render tests exercise calls after the caller's gate has been released.

## F-070 Stored names and error texts are Fluent keys; the English words come from `qymcad-i18n`

- **Observation:** QymCAD stores default object names as Fluent keys ("feat-name-extrude", "name-plane") and
  reports errors such as `CutRemovedNothing` by key ("error-cut-removed-nothing"); the GUI translates them at
  display time. Agents saw the raw keys.
- **Source:** `qymcad-i18n/src/lib.rs` (`set_language`, thread-local, ~213; `name` with substitutions, ~315),
  `qymcad-i18n/src/error_words.rs` (`error_text`, ~11-115), catalogue `i18n/en/main.ftl` and `errors.ftl`
  (Codex round I report, tasks/qymcad-phase4/codex-evidence-i1).
- **Server policy:** `crates/engine/src/localization.rs` translates at presentation time only (info, results,
  errors, undo labels); `Project` keeps the stored keys so files round-trip unchanged. Language selection is
  thread-local, so every call sets "en".
- **Evidence:** `crates/engine/tests/it/localization.rs` (unnamed features/datum planes read "Extrusion"/"Plane";
  the missing cut reads in English with the direction hint), `localization_tests.rs`. `usability_polish::undo_keeps_tool_and_arguments_with_a_localized_feature_label`
  verifies undo `undone.label` for default Fillet and custom names while retaining the tool and exact arguments;
  calls without a created node use a human action label. Mutation (returning the
  stored key) turns both integration tests red (verified 2026-10-09).
- **Cost:** one more pinned QymCAD crate (bump with the other four, docs/UPGRADING.md) and its Fluent
  dependencies (about 20 crates in Cargo.lock).
- **Version:** v0.1.0-dev.20261001.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** A typed name is shown as typed and is never looked up as a
  localisation key (0.1.1 showed `feat-name-shell` as "Shell"). Test:
  `e1_rename::e1_stdio_duplicates_localisation_and_ambiguous_target`.

### J1 diagnostics follow-up

FilletRadiusTooBig's native Display only gives radius/edge count (`qymcad-core/src/errors.rs:551`). The
server adds conditional geometric fit advice (thin wall, short edge, small adjacent fillet), without claiming
an exact kernel cause. Tests: localization_tests::failed_fillet_explains_fit_and_suggests_smaller_radius;
modifiers::hint_tests::chamfer_advice_only_wraps_too_big_native_message; topology::ancestry_tests;
MCP backlog_review modifier-only/junction/singular/direction regressions. Full ancestry uses
FeatureKind::consumed (`feature.rs:2961`), not primary lineage alone. Kernel reason annotation wraps
only the native message after the localized name/id. Eight separate mutation regressions verified red.

### J3 presentation and open-result clarification

Sketch world_frame origins/directions and point x/y serialize with the bbox four-decimal half-away policy;
internal values remain unrounded. Radius/constraint values and parameter/undo argument values retain full
precision because clients can reuse them as inputs. This replaces blanket six-decimal sketch formatting.
Evidence: MCP backlog_j3 tests for frame/point presentation, a 45° frame, input-ready values, and curved
feature bounds after height edits 10→12→10. Cylinder bounds use r=3.6 and V=pi*r²*h; the returned feature
bbox equals later doc_info after rebuilding, confirming H1/F-066 fixed the old padding discrepancy.

Both doc_open.doc.bodies and doc_open.rebuild.bodies are post-open geometry, not separate stored/rebuilt
snapshots: `crates/mcp/src/tools/doc.rs` calls info on the Session returned by Session::open, after its
rebuild. Stored metrics are compared internally and appear only in mismatch warnings (F-052).
True scaled binary ties: ±33/32 and ±35/32, multiplied by 10^4, give ±10312.5 and ±10937.5 exactly.
`golden_round_i::bbox_serialization_rounds_half_away_normalizes_zero_and_keeps_large_finite_values`
asserts those exact fractional halves before checking away-from-zero output.

## F-071 Named feature dimensions evaluate against globals only

- **Version:** v0.1.0-dev.20261001.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (one value model).** Every number is a `Value` in its own record
  field and the `feat_dims` side table is gone. Established by reading the 0.2 sources.
- **Evidence:** source: `qymcad-core/src/model/sketch.rs:2434-2443`, `Project::dim_target_value` for
  `DimTarget::Feature` evaluates its `feat_dims` expression against `self.parameters` only. `param_map`
  (`model.rs:2123-2133`) inserts a named dimension only when `named_dim_value` returns Some.
- **What:** a named feature dimension whose expression references another named dimension is omitted from
  `param_map`, even if that expression can evaluate in the full scope used during regeneration. Global-only
  formulas and literal feature dimensions remain available. This is a pre-existing native limitation;
  the engine does not change feature-dimension evaluation or recursively synthesize these missing names.

## F-072 Missing import B-reps need source restoration; unavailable embedded sources must warn

- **Version:** v0.1.0-dev.20261001, pinned checkout `d2949f0`.
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (sources are embedded).** The original of an import is embedded
  (`SourceRec`, side files `SideRec`); after the STEP or glTF and its `.bin` are deleted the document opens with its
  bodies, and deleting a fillet after the open lands the cube again from the embedded source. Test:
  `golden_stage6c_import::an_imported_body_deletes_undoes_takes_a_fillet_and_reopens_without_its_file`,
  `golden_stage6c_mesh::a_mesh_piece_deletes_undoes_and_reopens_without_its_files`.
- **What:** an imported STEP/IGES body has no modelling recipe. Native regeneration only re-tessellates
  its existing kernel shape; without one it keeps the loaded display mesh and returns success. Thus an
  error-free rebuild does not establish that an import has live exact geometry. Our previous open path
  supplied only stored B-reps, so an import whose B-rep was omitted opened without its live shape and
  without an error. Documents containing stored import B-reps already survived open, parameter edits,
  save and modelling undo. An unavailable embedded original also needs a warning when the stored B-rep
  remains usable; retessellating that live shape does not repair the original.
- **Upstream evidence:** `qymcad-core/src/model/regen.rs:1805-1816` implements the mesh-preserving,
  success-returning import branch; `qymcad-kernel/src/kernel.rs:1111-1113` tessellates the cached shape
  without replacing it. `qymcad-testkit/src/lib.rs:54-84,89-91` restores embedded sources before an
  app-style rebuild. The actual GUI restores the source format, solid index and import scale in
  `qymcad/src/gui.rs:374-409`; the testkit helper ignores scale and uses shared source-id temporary
  paths (`lib.rs:58,69`). GUI save includes all live B-reps (`qymcad/src/gui/io_jobs.rs:963-980`);
  the bundle embeds B-reps and originals (`qymcad-io/src/project_file.rs:75-106`), and loading tolerates
  absent embedded-source entries (`:206-211`). All upstream paths refer to checkout `d2949f0`.
- **Engine policy:** `crates/engine/src/session.rs:166-178` restores missing imports before computing
  `missing`, while retaining valid stored B-reps as authoritative. `imports.rs:13-63` groups import
  bodies by source and parses each source once to validate availability. Only absent shapes require a
  matching source solid index; readable sources never cause index warnings on stored live shapes. It restores
  only absent shapes, applies the GUI's uniform import scale, and reports failures with body name/id
  and source id, distinguishing retained stored geometry from unavailable exact geometry.
  `imports.rs:66-95` stages embedded bytes in exclusively created process/counter temporary files,
  reads the exact format under the native gate,
  and removes the staged file. We use this equivalent helper (testkit is a dev-dependency only, D2):
  it avoids the testkit helper's shared temporary names, supplies the gate, preserves scale and reports
  errors. Source warnings, structurally marked by the private `AdvisoryWarning::ImportSource` variant,
  survive retessellation while their nodes remain (`Session::rebuild_retrying`),
  because a live shape cannot repair an unavailable original. Existing regeneration already seeds all
  live shapes (`session.rs:366-368,382-384`), so regeneration scheduling, dirty marking, save and history
  are unchanged (ADR 0019).
- **Tests / reproduced before fix:** `crates/engine/tests/it/imports.rs:141-147` separately verifies STEP
  and IGES imports saved without their B-reps, failing before the fix with
  `import body 4 has no live B-rep`. `:262-272` independently verifies missing, empty and unreadable
  embedded sources, failing before the fix with
  `{missing/empty/unreadable} source silently lost import body 4: []`; each now warns and retains the
  import timeline/display body and available source metadata/bytes through save and reopen.
  `damaged_sources_warn_even_when_the_import_has_a_stored_brep` (`:275`) reproduced
  `missing source has no warning for import body 4: []` with a stored live shape. It also reproduced
  that failure after adding source validation, because a dirty import's retessellation cleared its
  new advisory; retaining import advisories fixes that lifecycle failure.
  S1 (`:118`) checks the 1000 mm³ cube, doc_info bounds and exact STEP export; S3 (`:150`) changes a
  separate parametric prism beside the import from 500 to 800 mm³ while retaining the import B-rep
  bytes, with stored STEP and omitted STEP/IGES B-reps; S4 (`:168`) checks server save followed by both
  app-testkit and server reopen with stored and omitted STEP/IGES B-reps; S5 (`:192`) checks deletion
  and undo of a later datum through the MCP's modelling boundaries. Stored-B-rep variants of these
  controls pass with the unchanged engine. Fixtures use fresh temporary directories, remove the
  original exchange file before opening, and spawn no binary. The scaled-import regression (`:282`)
  checks a 2× source import against 8000 mm³ and 20 mm bounds. All 11 tests pass. Independently
  disabling restoration, diagnostics, stored-source validation, warning retention and scale handling
  makes the corresponding tests red (restored by editing). The scale mutation gives
  `scaled source cube volume: got 999.9999999999998, expected 8000 ± 1`. See
  `tasks/review-imports.md` for exact mutation failures and the full-check result.
- **Round 2 evidence:** `session::tests::import_retessellation_replaces_void_advisories_but_retains_source_warning`
  builds a fully enclosed rectangular cavity (20³ − 4*6*3 mm³, two shells/one solid). Two dirty import
  rebuilds yield one void advisory and one persistent source warning; repairing the geometry clears the
  void advisory, and removing the node clears its source warning. Retaining all import advisories reproduces
  the duplicate on rebuild two. `imports::stored_import_sharing_an_already_restored_solid_has_no_source_warning`
  pins the shared-index case, which already passed: `Vec<Option<Shape>>::get` still returns `Some(None)`
  after `take`. `stored_import_with_readable_source_does_not_require_a_matching_solid_index` reproduces
  the actual stored-body index warning with an out-of-range index, fixed by skipping readable-source stored
  bodies before indexing. The pinned `ExactFormat::of_extension` maps every extension except `igs`/`iges`
  to STEP, including an empty extension (`qymcad-kernel/src/lib.rs:1762-1767`), matching the GUI's empty
  extension default (`qymcad/src/gui.rs:396`). `empty_source_extension_is_step_and_restores_an_import_without_a_brep`
  pins that dispatch and restores legacy embedded STEP bytes; no production format change was needed.
- **Scope:** S3 covers an independent parametric body in another part, rather than a modifier consuming
  the import. The pinned generic fillet constructor accepts imported body ids without a kind restriction
  (`qymcad-core/src/model/timeline.rs:1007-1013`), but that is not a tested modifier-on-import result.
  App reopen evidence uses the specified testkit path; no installed QymCAD.app GUI check was available.

## F-073 Release public doors own different kernel-gate scopes

- **Version:** v0.1.1-dev.20261026, f25f27d409418448a4968cfd5698759ee6633f2f.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (no kernel gate).** A per-document `KernelHost` lock replaces
  the gate (see F-069). Established by reading the 0.2 sources.
- **Evidence:** release `crates/qymcad-kernel/src/imports.rs:21-31` self-gates
  `restore` and `scaled`; `ask.rs:46-49` self-gates `export_mesh` and returns `Built`.
  `crates/qymcad-testkit/src/lib.rs:19-39,53-62` gates regeneration and transitively
  gates import/app-open helpers. `kernel.rs:83-145` now returns `KernelHeld` and
  offers diagnostic `gate_now`, but the static mutex remains non-reentrant; thread
  names in its holder record are not reliable ownership tokens. F-069's old return
  type is historical; the no-nested-lock precondition still applies.
- **Port:** serialize under a short caller gate, release it, restore through the
  public door, and verify every requested snapshot id. Reporting tessellates an
  independent copy without holding an outer gate, retaining separate guards for
  diagonal/native-face/fallback reads. STEP/native exchange retain caller gates.
- **Adjacency:** `Shape::edge_face_pairs` is private (`shape/ops.rs:301`); the public
  `Kernel::edge_face_pairs` needs an owning kernel (`kernel.rs:366-368`). A checked
  named-B-rep copy is the smallest compatible adapter. QYMB v3 preserves names,
  split maps and sheet neighbors (`occt_io.cpp:19-49,66-115`); serialization omits
  triangulations, preserving reporting/rollback isolation. `bbox_exact` is still
  private (`shape/asks.rs:184`). Copying large bodies has a cost; no caching or
  Session ownership redesign is introduced in stage A.
- **Test setup:** the old public primitive/Bezier/renaming APIs are private in normal
  release builds. Exact old-release B-reps in `tests/fixtures/brep` preserve setup
  geometry, with provenance in their README; test-only header edits preserve chosen
  persistent names. No specimens or raw FFI is used.
- **Sketch API:** splines now live in `EntityKind`, which is no longer Copy;
  ellipses can carry arc spans (`qymcad-core/src/model/curve/kinds.rs:5-39`).
  Public `entity_points` (`:470-479`) supplies ownership ids, including spline nodes
  and ellipse endpoints. The port initially retained spline-detail omission; stage 1
  exposes native spline rows and nodes (F-077). `tasks/upgrade-evidence/release-sketch-port.md` records the port.
- **Identifier API:** `drivers::check_ident` now rejects `IdentError::Constant`
  (`qymcad-core/src/drivers.rs:80,86-99`). Normalization accepts that specific code
  so assignment retains the existing built-in-constant explanation and deletion
  still removes constant-named legacy parameters (F-039). Stage B then dropped
  lowercasing (F-001, ADR 0021). Existing `sketch_behaviour` constant
  tests caught the initial port gap and verify this adaptation.
- **Audit:** `tasks/release-api-audit.md` records the full release call inventory,
  caller scopes and source evidence. Historical findings above are deliberately
  retained for stage B policy review; they are not blanket revalidated by this port.

## F-074 A fillet too big for neighbouring edges is built from overlapping blends, without an error

- **Version:** v0.1.1-dev.20261026
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (the app refuses).** The app refuses a fillet that is too big ("largest
  radius ... 10 mm"); every blend result is checked to stay within the body. Test:
  `findings_recheck::f074_a_fillet_too_big_for_its_neighbours`.
- **What:** when a group fillet fails, the kernel tries an exact limiting construction (`blend_limit`, prisms
  taken off per edge). For a radius beyond the limit it returns overlapping blend cylinders that meet each other
  and the caps at sharp edges, and the node is green. R15 on the four vertical edges of a 20 mm cube gives
  V = 4363.25 mm³, bbox ±9.142 (joins at acos(7/9) = 38.9°). 0.1.0 refused it: "fillet R15.00 only works edge
  by edge". A chamfer past its faces uses the same path; it gives the intersection of the chamfer planes
  (15 mm on the cube: |x| + |y| ≤ 5, V = 1000), which is predictable, so it is not guarded.
- **Evidence:** source: `crates/qymcad-kernel/src/ops/blend.rs:142-176,245-300`, `door/mod.rs:205-235`,
  `occt_limits.cpp:160-265`; test: `golden_features.rs` `too_big_fillet_is_rolled_back_with_the_reason`,
  `growing_a_fillet_past_its_limit_by_a_parameter_is_rolled_back`, `fillets_that_roll_off_a_neighbour_are_accepted`,
  `chamfer_wider_than_its_faces_keeps_the_intersection_of_its_planes`.
- **How we handle it:** `modifiers::fillet_acceptance` looks at named non-seam joins between two blend faces of
  the fillet (`Role::Blend`, named after the edge they round: a 1-based place in the flattened pick list of any
  pick form, `Id`/`Ids`/`Union`, or the edge's own name). If the two source edges share no vertex (compared by
  native vertex names, `MeshEdge::ends`; by position only where a name is missing), their blends overlap: the
  join is refused when the kernel flags it sharp, or, for two cylindrical blends, when their normals at the join
  differ by more than 0.1° (the kernel's own flag lets about 1.5° pass; R10.13 past an R10 limit meets at 1.47°).
  Blends of edges that share a vertex may meet at a sharp mitre (a rim corner), and blends of separate edges meet
  tangentially at an exact limit, so neither is refused. It runs after every rebuild of a fillet and, in
  `Session::open`, on fillets kept from the file and not rebuilt. A refusal is a rebuild error: a new fillet and a
  parameter edit roll back; found outside an edit it is kept in `regen_errors` as `CoreError::Kernel` with the same
  words, so doc_info shows it, export refuses, and unrelated parameter edits still work.
  Accepted with exact volumes: R9.9 and R10 on the cube, R9 and the R10 limit at the end of a 100 x 20 x 20 block,
  R10 as high as a 10 mm block, two R5 meeting across a 10 mm top, a quarter round (R10 on a 10 x 10 bar).
  Accepted: the top rim at R2 and at the limiting R10 (sides eaten, corner mitres), rim with vertical edges, every
  edge. Refused: R15 on the cube (also saved clean, also with a `Union` pick list rebuilt natively), R15 at the
  block end, R10.13 at the block end, R6 across the 10 mm top, R0.6 on a 0.8 mm end at y = 10⁷.
  Accepted too: a convex and a concave blend meeting tangentially in an S at their limit (radial directions are
  compared as lines, since their axes lie on opposite sides). Not judged (known gaps): overlaps with blends of an
  earlier fillet node, unnamed join edges, non-cylindrical blends within the kernel's 1.5° flag, and picks renamed
  since they were stored (their source edge is not found). Far from the origin (Codex: about 10⁷ mm) f32 display
  coordinates collapse: vertex names are attached through them upstream (`name_edge_ends`), so tiny parts there can
  be refused wrongly (an R0.2 rim on a 0.8 x 0.2 block), and the f32 sample point of the angle check can let a shallow
  overlap pass. Parts for a printer are far inside that range.
  Two earlier rules failed review: "no tangent edge" refused the quarter round, and "fewer than two tangent rails at
  a sharp join" refused the limiting rim. Each check copies the source and result B-reps once; not measured on large
  imports. Reported upstream as #322.
## F-075 QymCAD 0.1.1 drops the splines of a 0.1.0 document on load

- **Version:** v0.1.1-dev.20261026
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (warning).** Still lost: the fixture
  `crates/engine/tests/fixtures/legacy_spline_0.1.0.qcad` opens with 0 splines and 8 points, and the app shows only
  the "file format 2 ... format 3" note. The server warns, per sketch, when an upgraded file has two or more drawn
  points on no curve and tied by nothing (the raw 0.1.0 records are not readable without zip and RON, which the engine
  does not depend on). A 0.1.1 file with two such free points also gets the warning, so its text is conditional. Test:
  `findings_sketch::f075_a_0_1_0_spline_document_opens`.
- **What:** 0.1.0 kept splines in `Sketch.splines` records; 0.1.1 keeps them as `EntityKind::Spline` entities and its
  `Sketch` has no `splines` field, no alias and no migration (`qymcad-core/src/model/sketch_types.rs:13-108`,
  `doc_file.rs` `into_model`, `model.rs:823-836` `from_ron`). serde ignores the unknown field: the document opens
  without an error, the spline's points stay as free points and the curve is gone. Saving writes the loss into
  the file. The server never created splines; GUI-drawn ones are affected.
- **Evidence:** observed: a document written by the 0.1.0 release (`add_spline` + `save_project`, one open spline
  of four points) opens on 0.1.1 with 0 entities and 4 points, no warning (2026-10-24). Test:
  `usability_warnings.rs` `opening_a_0_1_0_spline_says_it_is_lost` (fixture `tests/fixtures/legacy_spline_0.1.0.qcad`).
- **How we handle it:** `Session::open` reads the old records from `document.ron` and warns once per sketch that its
  splines are lost and that saving to a new path keeps the original. The warning lasts for the session and is in
  doc_info. Reported upstream as #323.

## F-076 Circular offsets need CurveDistance for an evaluated formula

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** 0.2 writes a circle offset as `EdgeDistance`, which drives with a
  formula; the 0.1.1 rewrite to `CurveDistance` is not ported. Test:
  `golden_stage3_edits::offset_circle_keeps_its_formula_and_the_old_annulus`,
  `sketch_edits_2::every_sketch_edit_op_runs_through_the_tool_and_reports_its_dimensions`.
- **What:** native circle offsets write `EdgeDistance.expr`, which native `eval_parameters` does not evaluate.
  `CurveDistance.expr` is evaluated. ADR 0022 reserves the latter recipe for the later offset stage.
- **Evidence:** source: `model/sketch/offset.rs:98–106`, `model/params.rs:381–409` in the pinned QymCAD source;
  stage-0 executable probes and exact outputs in `tasks/research-features.md`, section 5.
  Stage 2 `sketch_edit` offset replaces the circle's `EdgeDistance` and an arc's radial endpoint `Distance` with
  `CurveDistance` between the two round curves (`golden_offset_2`; mutation: keeping them fails the app edit).
- **Upstream:** reported as #341.

## F-077 Native splines retain interpolation nodes and automatic handles

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **property, unchanged.** The ends are the chord's points, dof (0,0); the node follows
  `v` and the body grows. Test:
  `findings_sketch::f077_spline_nodes_follow_their_formulas_and_weld_to_existing_points`.
- **What:** `add_spline` stores an `EntityKind::Spline` with ordered sketch-point node ids, default automatic
  handles and `Ends`. Nodes weld to existing points within 1e-6 mm. Node pins can carry independent x/y
  formulas and give DOF (0,0). Splines belong in entity inspection, unlike the old omission after the port.
- **Evidence:** source: `model/sketch/entities.rs:669–695`, `model/curve/kinds.rs:470–479`,
  `geom/bspline.rs:426–490`. Tests: `golden_splines_1` checks open/closed interpolation, node formulas,
  persistence and exact app parameter edits. Open-arch area is independently integrated as 5LH/8;
  the four-node periodic fixture uses independent Hermite polynomial quadrature with converged area.
- **Numerical scope:** the open fixture native volume differs by 0.00416 mm³ initially and 0.00665 after
  H=16 (0.02 mm³ local allowance). Closed L20/H10 and L20/H12 fixtures differ by +0.02904 and -0.19759 mm³
  (0.25 mm³ local allowance, below 0.022%). The independent closed integral gives exactly 344 mm² initially.
  Default kernel volume integration is the suspected cause, not an isolated proof: `shape/asks.rs:14`
  delegates to `BRepGProp::VolumeProperties` (`occt_helical.cpp:725–739`). These are fixture tolerances,
  not a universal spline accuracy guarantee.

## F-078 Ellipse arcs and rotated rectangle figures need explicit branch dimensions

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (partly probed).** An ellipse turn `t` 30 to 150 to 200 through a
  parameter edit gives the right extent. The server's creation guard for turn and ends (0..180) was kept; creation
  past 180 and the rectangle were not probed. Test: `findings_sketch::f078_ellipse_turn_and_arc_ends`.
- **What:** ellipse constructors return a centre handle for whole ellipses, entity id for arcs, and clamp
  initial semi-axes to 0.01 mm. Arc endpoint angles are eccentric, stored as owned endpoint points plus
  `EllipseSpan` winding. Rectangle `add_rect`/`add_rect_from_centre` store native figure metadata;
  `give_rect_turn_to` replaces its axis-alignment ties with ties relative to the turn dimension.
- **Evidence:** source: `model/sketch/entities.rs:67–101`, `model/sketch/entities.rs:1028–1058` constructors and
  `model/sketch/edit.rs:149–176` (`give_rect_turn_to`); tests `golden_figures_1` compare πab, wh, rotated corner/centre bounds and
  ab(Δt−sinΔt)/2 segment area, before/after global edits, save/open and native app edits/SetDriver.
- **Policy:** unsigned AngleLines cannot hold both mirrored half-planes. Formula turns and eccentric arc
  endpoint angles are restricted to the open range 0..180 degrees; literal turn 0/180 also work. Saved
  formula guards reject unsupported edits in the app as well. Semi-axes below the constructor minimum
  are refused initially. Clockwise and counter-clockwise arcs are tested.
- **Deletion:** breaking a native rectangle removes its auxiliary diagonals and centre along with figure
  metadata (`model/sketch/entities.rs:843–863`). Saved inspection entity lists can contain those diagonals,
  so clients refresh ids after deletion. The existing rollback baseline test now does so.
- **Override semantics:** replacing an arc axis dimension directly leaves its endpoint angle formulas
  reading the original global axis parameter; native SetDriver edits that one driver, not other formulas.
  The arc golden independently converts retained polar directions to the new eccentric angles for its
  expected segment volume. Editing the original global axis parameter preserves the requested eccentric span.

## F-079 Generic curve relations must retain drawn spans and every native tangency row

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **property, unchanged (partly probed).** `point_on_curve` on an ellipse holds through
  `A` 8 to 12. Spans and tangency rows were not probed. Test:
  `findings_sketch::f079_a_point_on_an_ellipse_follows_its_axis`.
- **What:** `point_on` chooses PointOnEllipse for ellipses and PointOnCurve for splines; ordinary round
  membership uses its whole circle. `tangency` can append multiple rows, including endpoint membership.
  `curve_ref_drawn` preserves arc spans; `curve_ref_of` denotes whole parent circles/ellipses.
  Saved splines must use native node references, never the serde-skipped solver-only SplineNow variant.
- **Evidence:** source: `model/curve/kinds.rs:522–529`, `model/curve/touch.rs:131–202`,
  `model/curve/refs.rs:12–50,239–262`, `model/sketch/touch.rs:41–48`.
  `golden_curve_constraints_1` verifies ellipse/natural-cubic point ordinates, tangent support lines and
  gap geometry with formulas/persistence/app edits, and strict selector ambiguity/refusal/rollback.
  Its short/long circular and elliptical arc distances differ from whole-parent distances, proving
  drawn-span retention for distance and nearest selection. New generic rows compare rank before and
  after solving and refuse redundant/conflicting relations atomically; legacy implied constraints retain
  their existing no-op behavior.

## F-080 Native dimension targets omit the coordinate axis from sketch identity

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** The x and y pins of one point are separate `ValueKey::Dimension` keys
  and are named independently. Test: `golden_stage3_params::sketch_rows_edit_and_name_each_pin`.
- **What:** native sketch targets hold sorted entity references, not the constraint index or its axis.
  Two dimensions on the same reference set (for example x/y centre pins) cannot be distinguished safely.
  SetDriver writes through check/set/name methods, explicitly solves/dirties a sketch target, then runs
  the app parameter-edit path. Literal edits need that explicit dirty marker even if no expression changes.
- **Evidence:** source: `model/params.rs:59–80,124–153,205–209,240–286`,
  `model/formulas.rs:295–319`, app `gui/panels_windows/params.rs:260–286,375–398`.
  `golden_dimensions_1` verifies literal/formula sketch and timeline-feature edits, discovery, cycles,
  collisions including ADR 0021 case twins, geometry rollback and ambiguous-ref refusal. Removing
  explicit sketch dirtying yields V=120 rather than expected 144 in the literal-driver test.
  `common::gui_edit_driver` reproduces the native app path separately from engine propagation.
- **Policy:** dimension_set rejects ambiguous native targets before mutation. Names and formulas retain
  exact case. Imported names, including stale/ambiguous targets, remain discoverable in doc_info.

## F-081 Item formulas conflict with full definition; named item edits can leave stale solids

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (a tied polygon gives up its turn).** A relation that turns a
  polygon side takes the figure's turn away (`turn` disappears; the side count stays a key), so the conflict between
  an item key and driving constraints does not arise. Test:
  `dimension_set::edits_the_sketch_cannot_follow_are_refused_by_the_app_and_a_tied_polygon_gives_up_its_turn`.
- **What:** native ellipse axes/turn and polygon turn item formulas move raw point coordinates but add no
  driving rows. Solving a fully defined sketch restores the old dimensional targets. Duplicating the
  item formula and dimensions creates competing edit sources. Polygon side count is different:
  `set_polygon_sides` retains existing points/first side and reconstructs only intrinsic figure ties.
- **Evidence:** source: `model/item_values.rs:193–267,269–361`, `model/params.rs:350–414`.
  `golden_figures_1::native_item_values_do_not_replace_driving_dimension_targets` shows ellipse full
  width 16→24 raw→16 solved, polygon turn 30→60 raw→30 solved, with DOF (0,0).
  `golden_dimensions_1::fully_dimensioned_ellipse_refuses_an_item_edit_that_solver_would_discard`
  proves refusal/rollback rather than reporting a discarded edit as success.
- **Additional app defect:** SetDriver on a Feature target marks only its item point id, not the owning
  sketch. The changed-name scheduler cannot see a new literal formula's own name, so the solid stays stale.
  `free_ellipse_item_formula_follows_globals_but_app_named_item_driver_keeps_old_body` reproduces
  V=113.09733552923257 instead of 150.79644737231007 after named item width 12→16; ordinary global
  parameter edits of the same item formula work. Source: `model/params.rs:277–292,309–326` and app
  `gui/panels_windows/params.rs:260–286` (only Sketch targets explicitly dirty their owner).
- **Stage-1 boundary:** ellipse axes/turn and polygon turn keep fully driving sketch dimension formulas;
  their competing native item-formula creation is stopped pending upstream/design action. New item driver
  names are refused. Imported item names remain discoverable and clearable, their values editable (a rename is refused like a new name); direct server item edits
  explicitly solve/dirty the owner and refuse values discarded by its constraints. This fixes server edits,
  not the pinned app's SetDriver. Options and evidence are in `tasks/review-features-1.md`.
  Reported upstream as QymIs-Tech/QymCAD#337 (2026-10-25).
- **Count policy:** native count imposition rounds, clamps only at three, and can allocate arbitrary counts
  (`item_values.rs:213–215,274–361`). Server initial and prospective edits require integral 3..=64 before
  native allocation. The upstream prospective name-graph evaluator is private (`model/formulas.rs:324`),
  so a bounded dependency evaluation over public parameter/driver formulas preflights counts without imposing
  geometry. `golden_figures_1` covers direct/transitive refusal, count increase/decrease, retained ids and
  retained radius/turn formulas. Item-dependent sketches must be solved and dirtied explicitly; native
  per-name scheduling provides the same owner propagation in app global parameter edits.

## F-082 Tangent-circle construction has no driving radius and chooses tied branches silently

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **live in 0.2, not guarded (described).** The touching circle now has a native driving
  radius (it follows `R`). The tie is live: with a hint between four solutions one is taken without a word
  (`check.rs`, `circle_at`, `min_by`). The candidates are not public, so the server cannot refuse;
  `TangentCircleSpec.near` says so. Test:
  `findings_sketch::f082_a_touching_circle_has_a_driving_radius_and_a_tie_is_taken_silently`,
  `round_c::c4_the_touching_circle_hint_does_not_promise_to_refuse_a_tie`.
- **What:** `add_circle_touching` chooses the centre nearest the hint, stores both native tangency relations,
  and solves. It does not add a radius driver or reject distinct equidistant centres.
- **Evidence:** source: `model/sketch/touch.rs:18–36`, `model/curve/blend.rs:84–115`.
  `golden_tangent_circle_1` checks centre=(support_x+R,support_y+R), cylinder volume, support/radius edits,
  persistence and app edits, missing/tied solutions and selector ambiguity rollback. Removing the radius
  expression gives centre12 instead of13 after R=3; removing tie preflight accepts an ambiguous branch.
- **Policy:** preflight native `centres_touching`, refuse missing/distinct tied solutions before allocation,
  call the public constructor, then add the independent native radius dimension with the requested formula.
  Radius must exceed native 1e-9 mm. `near` is a one-time branch hint, not a persisted driver.

## F-083 Native trim and extend tie new ends only for lines and round curves

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **live in 0.2, not guarded (described).** Trim ties the new ends of an ellipse
  (`point_on_line`, follows `Cut`). Extend ties nothing: with `L` 20 to 26 the end stays at 20. The server
  instructions say that trim ties and extend and break leave the end free (tie it with `sketch_constrain`). A question
  for the authors, with F-091. Test: `findings_sketch::f083_a_trimmed_ellipse_end_and_its_cutter`,
  `round_c::c5_c8_the_instructions_say_what_qymcad_0_2_does`.
- **What:** `trim_curve` keeps a line's or a circle's new ends on the cutter (`point_on` rows written by the
  specialised keep paths), but the generic path for ellipses and splines (`cut_curve`, then settle) writes no row,
  and `extend_curve_by` uses the boundary only to place the end. Without a tie, a trimmed or extended end does not
  follow its cutter or boundary when a parameter moves it.
- **Evidence:** source: `model/sketch/trim.rs:14–26`, `model/curve/cut.rs:15–89`, `model/sketch/crossings.rs:250–262,
  307–402`. `golden_curve_edits_2::an_extended_end_follows_its_boundary_when_the_boundary_moves` (mutation: no ties
  leaves the end at the old boundary).
- **Policy:** after the native edit, every new or moved end of the edited curve's pieces that lies on another curve
  gets the app's own membership row for that curve kind (`point_on`: PointOnLine, PointOnCircle, PointOnEllipse or
  PointOnCurve), unless an equivalent row exists or the row is dependent.

## F-084 Native extend keeps a dimension-held end

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **property, unchanged.** The app refuses to extend a held end ("This end is joined to
  another curve ..."), atomically. Test: `findings_sketch::f084_extend_of_a_dimension_held_end`.
- **What:** `curve_extension` reports `EndKept::Joined` and no growth for an end that is joined or held by a driving
  dimension (`trim.rs:50–79`). Every end the server dimensions counts as held, so `sketch_edit` extend applies to
  ends left free (`dimensioned: false`) and refuses held ends with the reason.
- **Evidence:** `golden_curve_edits_2::extend_free_end_attaches_to_formula_boundary_and_refuses_held_end`.

## F-085 Sketch corner sizes are separate native dimensions per mode

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **property, unchanged.** Corner sizes are still separate dimensions per mode; the old
  areas follow their formulas. Test: `golden_stage3_edits::corner_modes_keep_the_old_areas_and_follow_their_formulas`.
- **What:** `cut_corner_set` writes the size as a `Diameter` (radius, `diam: false`), a `Distance` between the
  touching points (chord) or an `ArcLength` (fillet); a `Distance` along the cut (symmetric chamfer: the cut's
  length, not a setback), two setback `Distance`s (two_dist) or a setback and `AngleLines` (dist_angle). Each takes
  its own formula; storing a radius for a chord or arc-length request would change the requested measure when the
  corner angle changes.
- **Evidence:** source: `model/sketch/blends.rs:152–154,184–208`, `model/sketch_ops.rs:320–369`; `golden_corner_2`
  covers all six modes with app parameter and SetDriver edits (mutation: unwritten formula fails all six).

## F-086 The native point mirror leaves the copy free; the server ties it to its source

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** 0.2 ties the copy of a point mirror itself (dof 0); the server tie was
  not ported. Test: `golden_stage3_edits::mirror_point_copies_through_the_centre_and_stays_tied`.
- **What:** `mirror_about_point` copies curves with their own size rows but leaves the copy's position free (a
  mirrored triangle adds 6 freedoms). The server ties each copied point to its source with the centre as midpoint
  (`Midpoint`), falls back to keeping it on the line through source and centre (`PointOnLine`) when the copy's
  own dimensions already hold its distance (an ellipse axis end), and gives a copied circle its source's radius
  (`EqualRadius`). Only rows that remove freedom without redundancy are kept. The copy then follows its source's
  position and any formula they share; a size dimension the copy carried stays its own and can be edited alone.
- **Evidence:** source: `model/sketch_ops.rs:49–50`, `model/sketch/edit.rs:526–585`. `golden_mirror_point_2`
  (mutations: no ties, or no line fallback, leave freedom or redundancy).

## F-087 A hole's shift counts from the face's area centroid as the face stands

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **property, unchanged.** A hole shift is measured from the current area centroid of the
  face (x about -0.514 on the probe). A hole made with `at` is stored as that shift, so a later edit that grows the
  face on one side moves the hole. Test: `findings_recheck::f087_hole_shift_counts_from_the_current_area_centroid`.
- **What:** `Hole.shift` (`off_u`, `off_v`) is measured from the centroid of the drilled face as resolved at
  rebuild, along `PlaneFrame::from_origin_normal(centroid, normal, 0)`: u = +X for a face facing ±Z (v = normal ×
  u: +Y on a top face, −Y on a bottom one), otherwise u = Z × normal. The centroid is the area centroid of the face
  as it stands, so another cut-out in that face moves it, and a formula-driven hole moves with it. A shift
  without a formula holds the stored point.
- **Evidence:** source: `model/regen/prep_bodies.rs:326–342`, `feature/frames.rs:44–55,274–288`.
  `golden_sweep_loft_3::a_hole_offset_from_the_face_centre_follows_its_formulas`: a second hole offset (−10, −6)
  on a top face already holding a d4 hole at (15, 18) stands at the holed face's centroid
  ((1200·20 − 4π·15)/(1200 − 4π) − 10, …) = (10.053, 8.968), not (10, 9).

## F-088 A sweep keeps its profile where it is drawn when the path starts on the profile's plane

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **property, unchanged.** The profile still carries to the start of an off-plane sweep
  path. Test: `findings_recheck::f088_sweep_profile_carried_to_an_off_plane_path_start`.
  Edge-pick losses are checked on built sweeps. Native `NodeOutcome` distinguishes a built sweep from one
  suppressed or past its Part's marker. A returning sweep is compared with the last built path. The same lost
  picks or a subset still build, with a warning for any remaining loss. Evidence:
  `sweep::tests::r8_6_an_inactive_sweep_does_not_block_edits_to_its_path` and the R9-1 tests in the same module.
- **What:** when a path end lies on the profile plane and leaves across it, the profile stays where it is drawn and
  that end starts the path; otherwise the sketch origin is carried to the path's start. A body-edge path is stored
  as the edges' persistent names (`EdgePath { body, edges: Ref::picks }`), so the path follows the body when it is
  rebuilt. Edges must join end to end (`ask::path_edges_join`, a self-gating door, called with no gate held).
  Sweep and loft have no size of their own (no `set_feat_dim` key); their sketches and planes carry the formulas.
- **Evidence:** source: `qymcad-kernel/src/occt_bridge.cpp:3256–3265`, `model/timeline/nodes.rs:234–296`,
  `qymcad-kernel/src/ask.rs:101–110`. `golden_sweep_loft_3` (straight, arc/Pappus, body-edge rail following T,
  ruled and smooth lofts), mutations S5/S6.

## F-089 Loft sections must be closed contours

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** A loft section must be a closed contour; the
  server refuses an open one. Test: `findings_recheck::f089_loft_through_an_open_section`.
- **What:** `FeatureKind::Loft.surface` says a sheet's sections need not be closed, but `loft_section_contour` and
  the encoder take only closed contours with at least three points, as the app does. A sheet loft through closed
  sections is built only for a new body (`src` 0); with a source body the solid boolean branch is taken. The server
  allows `surface` only with `new_body`.
- **Evidence:** source: `feature/kind.rs:218–221`, `model/sketch/profiles.rs:316–350`, `model/regen/prep_ops.rs:524–539`.


## F-090 A sketch fillet's centre is laid on any point already standing there

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** A sketch fillet whose centre lands on a point
  standing there is built (offset 2, then radius 2: the centre is the source corner, dof (0,2)). The server refuses a
  corner that raises the redundant count ("2 redundant constraints it did not have"); radius 1 passes. 0.1.1 moved the
  centre aside by 1 micrometre. Test: `findings_sketch::f090_a_fillet_centre_on_the_source_corner_of_an_offset`.
- **What:** `round_any` takes the fillet centre from `point_exactly_at` (`sketch_point_at`, 1e-9 mm), so a centre that
  lands on an existing point shares it. Rounding a corner of an outline offset by the same distance as the radius
  puts the centre on the source outline's corner: its rows already fix that point, and the arc's tangencies become
  redundant (DOF (0, 2)); a centre landing on another circle's centre would share its radius variable. The server
  moves such a point 1 µm aside while the cut is made and puts it back, so the arc gets a centre of its own and no
  existing row changes (an earlier fix that re-pointed rows afterwards also caught rows the cut had only rewritten).
- **Evidence:** source: `model/sketch/blends.rs:120–131`, `model/sketch/pieces.rs:27–29`,
  `model/sketch/entities.rs:960–982`. Live test 2026-10-26 D2;
  `golden_corner_2::a_corner_of_an_offset_outline_is_cut_without_redundancy` (refused before the fix),
  `a_fillet_centre_on_an_existing_point_leaves_that_points_rows_alone` (review round 2).
- **Upstream:** reported as #342.

## F-091 The app holds a broken line's split point on it only for a horizontal or vertical

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **live in 0.2, not guarded (described).** A break holds the split point only for a
  horizontal or vertical line. Every break adds that freedom, so a degrees-of-freedom check cannot single out the bad
  case; the instructions say the split point is left free. A question for the authors. Test:
  `round_c::c5_c8_the_instructions_say_what_qymcad_0_2_does`.
- **What:** a picked break (`break_line_at`) splits a horizontal or vertical of the line's ends into one per half and
  keeps every other row as it was; a break at intersections (`cut_curve`) keeps that row on the far ends only; a line held by distances or at an angle loses its straightness at the split point, which gets two
  free coordinates. The server puts each new split point on the original line's ends (`PointOnLine`), added only
  where independent, so one free place along the line remains (none at intersections). A split point that already
  existed (the pieces are welded to it) and is held by other rows cannot take that tie; unless it is already tied to
  the line or kept on it by the halves of a split horizontal or vertical, the break is refused, since the line would
  bend when those rows change; a line break that adds redundant rows (split halves over-holding a driven point) is
  refused too.
- **Evidence:** source: `model/curve/cut.rs:91–129`. Live test 2026-10-26 D1;
  `golden_curve_edits_2::the_pieces_of_a_broken_line_stay_on_the_line` (DOF (2, 0) before the fix),
  `a_line_broken_at_a_driven_point_is_refused_rather_than_bent` (review round 2),
  `a_horizontal_line_broken_at_a_driven_point_is_refused_both_ways` (review round 3).
- **Upstream:** reported as #343.

## F-092 A sketch item's values are addressed by its centre point, and the first item about it answers

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (items have their own keys).** Sketch items are 0.2 records with
  their own keys. Established by reading the 0.2 sources, not probed.
- **What:** `item_value` and the item formulas key an ellipse's or polygon's values by the id of its centre point;
  `ellipse_value`/`polygon_value` take the first item about that point. Concentric free ellipses share their centre
  (the adder lays it on the point standing there), so an item edit through that centre reaches only the first. The
  server refuses a value edit when more than one item about the centre has that key (a polygon has `sides`/`turn`,
  an ellipse `w`/`h`/`turn`; the arcs of one broken ellipse share its axis points and count once); a name can
  still be cleared.
- **Evidence:** source: `model/item_values.rs:29–60,96–116`. `golden_figures_1::an_item_value_on_a_shared_centre_is_refused`
  (the outer ellipse was resized before the fix), `item_values_on_a_shared_centre_are_set_where_one_item_answers`.
- **Upstream:** reported as #344.

## F-093 A body's export mesh repeats every point once per face

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (the server welds).** The app still writes every point once
  per face: a cube is 24 vertices on 12 triangles in OBJ, 3MF and GLB, which slicers read as open edges (a real part:
  1330 open edges in 23 parts). The server rewrites the file with the copies of a point joined (OBJ, 3MF, GLB: 8
  vertices), as 0.1.1 did, and checks its own layout byte for byte against the app's file first; if it differs the
  export is refused and nothing is published. STL is left as the app writes it. Slicer check: manifold, one part.
  Test: `findings_recheck::f093_obj_export_of_a_block_has_each_corner_once`,
  `export_weld::a_cube_is_eight_points_and_twelve_triangles_closed_by_its_indices`.
  An imported OBJ can already share an edge by index even if its triangles run that edge in the same direction.
  The server preserves that connection and checks winding when making new connections, as exercised by
  `round_f::r8_4_welding_preserves_the_shared_edge_of_an_imported_obj` and `round_e2::r7_15_*`.
- **What:** `kernel::ask::export_mesh` → `Shape::tessellate_merged` concatenates the faces' own triangulations, so the
  nodes of an edge appear once in each face beside it, with separate indices. 3MF, OBJ and GLB keep those indices, and
  a slicer then reads every edge between faces as open (Bambu Studio: "680 non-manifold edges" on a 756-triangle key).
  On every part checked the copies were bit-identical (the golden fixtures and the door hanger parts, curved faces
  included); the triangulation itself runs in the C++ bridge, so this is observed, not guaranteed. Joined exactly,
  they leave a few zero-area triangles with two corners at one point, laid along the degenerate edge at the pole of a
  rounded corner. The server joins the copies, drops those triangles, and gives a point once per fan of triangles
  around it: triangles hang together across an edge of two, and around an edge of more they are paired by the wedges
  of solid between them (faces lying on each other hold none). Solids of one body that only touch, and a surface
  closing on itself along an edge, so stay manifold (`export.rs` `weld`, `wedges`). The app's File > Export takes the same `export_mesh` with no join
  (`gui/io_jobs.rs` `write_mesh_to`; confirmed with the same calls on a box: 24 vertices, 24 of 30 edges open). Reported upstream as #346.
  This follows the 3MF Core Specification 4.1: every edge is shared by exactly two triangles, and vertices are
  duplicated only where joining them would make an edge non-manifold.
- **Known limit:** a solid pinched along an edge (zero thickness along a line, e.g. two cubes standing diagonally
  between two plates) keeps that edge with four triangles: both ends of it are single fans, so splitting points per
  fan cannot separate the wedges. The B-rep is itself non-manifold there; a slicer's repair fixes it. Resolving it
  needs the triangles re-paired across the gap with both ends duplicated (ignored test
  `export::tests::welding_a_solid_pinched_along_an_edge`).
- **Evidence:** source: `qymcad-kernel/src/shape/faces.rs:169–212`, `qymcad-kernel/src/ask.rs:46–49`.
  `golden_export::mesh_exports_are_closed_manifolds` reads 3MF, OBJ and GLB indices as written and STL joined by exact
  coordinates: every edge has two opposite triangles and every point one fan. Before the fix every edge between faces
  failed; joining alone left 16 doubled edges at the rounded block's corners. `export::tests::welding_*` cover solids
  touching at an edge, at a corner and face to face, four solids around one corner (every base edge of four triangles),
  a ring of cubes touching itself along an edge, and the pole slivers. Welding a million triangles takes about 0.25 s (release build).

## F-094 Native threads use material-side detection and may retain a stock skin at large print fits

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (rule replaced).** The side comes from the cylinder, there is no
  stock skin, and what the pitch cannot hold goes to a radial shift of the groove (`radial_relief`): large fits are
  accepted (CHANGELOG). Test: `findings_recheck::f094_large_fit_external_thread_leaves_no_stock_skin`.
- **Recipe:** public `add_thread` creates a native subtractive feature. Its eleven numeric keys are
  `length`, `lead_in`, `lead_out`, `nominal`, `pitch`, `fit`, `crest_r`, `root_r`, `angle`, `depth`, `starts`.
  The app seeds fit=.2 and entry/exit runouts=1.5; ThreadSpec::default instead seeds fit=0.
  Source: `qymcad-core/src/model/timeline/add_ops.rs:579–591`, `feature/kind.rs:716–728`,
  `thread.rs:128–130`; app `qymcad-ui-state/src/lib.rs:116–118`, `qymcad-part/src/apply/solids.rs:189–201` and stage-0 source trace in
  `tasks/research-print.md` §1. Native regeneration decides the internal/external side from stock mesh
  (`model/regen/prep_bodies.rs:86–98`), regardless of the stored boolean. Public cylinder helpers allow
  the creation gesture to detect and persist the matching side without duplicating private preparation.
- **Boundary:** native starts evaluation rounds/clamps; the engine checks integral 1..64 before every
  rebuild. `MeshEdge::is_circular` includes arcs (`geom/mesh.rs:392–396`), so a thread rim also requires
  coincident endpoints, matching topology's full-circle classification. An unguarded half-disc arc builds
  a green half-thread. Evidence: `golden_thread_print::a_circular_arc_is_not_a_full_thread_rim`.
- **Fit geometry:** basic ISO diameters remain basic values. Groove widening caps at .49P; excess fit
  yields radial relief `max(0,fit-room)/tan(half_angle)`, where `room=max(0,.49P-(P-crest_flat)/2)`.
  Source: `thread.rs:399–433,506–516` (overshoot at `thread.rs:510`), `qymcad-kernel/src/occt_helical.cpp:225–249`. Relief shifts the
  cutter; narrow stock lands remain at their original diameter. In external M8/P1.25 fit=.2, relief
  .232744 exceeds cutter overshoot .15P=.1875: a section can cross an intact outer skin and an enclosed
  helical groove. This corrects stage-0's unmeasured assumption that the entire crest shrinks by 2*relief.
  This is an upstream geometry limitation, **not reported upstream yet**. The server retains the public
  adder and caps the default fit .2 so public `ThreadSpec::radial_relief()` stays <=.13P, leaving .02P of
  cutter overshoot exposed. Explicit fits above that limit and later edits are refused. For external M8
  the exact limit is `.0525P + .13P*tan(30°) = .15944441874331418 mm`; ADR's approximate .17 is too high
  for the stated margin. The raw native recipe remains covered separately from the safe server default.
  Native success still does not prove that a printed pair mates.
- **Tests:** `golden_thread_print::{metric_thread_sections_match_hand_dimensions,
  trapezoidal_thread_sections_match_hand_dimensions,internal_thread_detects_side_and_cuts_the_bore,
  upstream_metric_fit_relief_leaves_a_stock_skin_over_the_groove}` measure real mesh sections against
  hand-derived ISO/Tr groove depths, pitch periodicity, stock lands and relief equations. Parameter/formula,
  saved-file and unmodified app edit paths are covered by
  `thread_formulas_persist_and_follow_server_and_app_edits`; all native keys by
  `every_thread_key_is_reachable_by_dimension_set`; F-074 by
  `fillet_beside_a_threaded_rim_is_checked_before_and_after_thread`.

## F-095 Split output count and every output body's identity belong to the native recipe

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** Split slots are numbered bottom to top along the plane normal and the
  count holds. Test: `golden_stage4b_pieces::split_u_three_pieces_names_and_refusals`.
- **Source:** `model/timeline/add_ops.rs:421–435` allocates exactly the measured count, with the first body id
  also the feature id. `model/regen/prep_ops.rs:366–377` gives base operation normals XY +Z, XZ **+Y**, YZ +X;
  XZ differs from the sketch frame. `qymcad-kernel/src/ask.rs:16–20` measures pieces under its own kernel gate.
  Native regeneration refuses a changed count before landing outputs (`model/regen/prep_bodies.rs:414–459`,
  `qymcad-kernel/src/kernel.rs:756–784`). The app refuses direct count-changing edits for the same reason:
  downstream references already point to those ids (`qymcad-part/src/apply/update.rs:386–402,562–568`).
- **Integration:** native body names use `set_mesh_name` (`model/bodies.rs:209–213`), and all-output traversal
  uses `FeatureKind::bodies()`. Resolving ids/names, detecting missing B-reps on open, reporting and selected
  exports must include secondary bodies. The existing native deletion frontier already includes every output
  (`model/timeline/delete.rs:13–38`). The server keeps its existing tip-body default; use an explicit body
  after a split. Default piece aliases use the feature name and skip occupied positive suffixes;
  explicit aliases still refuse collisions (including ambiguous aliases). `review_round3_codex` verifies
  three successive unnamed splits and all six name resolutions plus cylinder piece volumes.
  Count-changing parameter edits restore all shapes, formulas, names and diagnostics atomically.
- **Tests:** `golden_split_print` verifies box volume conservation; U volumes1280/400/400 and the y12 edit;
  both count-change directions; native app edits; missing-secondary-B-rep recovery; native names and every id;
  selected STL/3MF/STEP independent volume/bounds readback; cap fillet; deletion and undo. `print_split`
  covers schema, named/numeric piece targets, strict plane arguments, per-piece export, batch and undo.
  Two production mutations (first-output-only open check; literal instead of offset formula) each fail a
  named test; evidence is `tasks/split-test-evidence.md`.
- **Placement:** preflight matches the stored native operation in the B-rep's local frame. Assembly-specific
  world-plane preview conversion is not added; applying it only to preflight would disagree with native rebuild.

## F-096 Native text stores baked glyphs and literal placement; counters are separate contours

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** A glyph the font maps but draws as a bitmap
  only is skipped by the app (`outline_glyph` None, nothing laid); the server refuses ("font has no outline contours
  for ..."). An unmapped character is refused by the app itself (`TextRefusal::MissingGlyph`). Test:
  `findings_sketch::f096_a_glyph_without_outlines_is_refused_by_the_server_and_a_missing_one_by_the_app`.
- **Source:** `qymcad-core/src/text.rs:86–118` outlines glyph loops, and silently skips an unsupported letter
  (`:102`). Public `family_name`/`can_write` (`:132–150`) validate the exact face and character mapping only.
  Mapping does not guarantee outlines: `:104` silently skips mapped bitmap-only glyphs too. The server
  requires each non-whitespace character to produce contours with the same native outliner; it lists
  failures before mutation. The synthetic mixed font in `tests/fixtures/glyph-gap.ttf` maps vector A and
  bitmap-only B; `review_round3_codex::mapped_bitmap_only_glyph_is_refused_atomically` proves AB is refused
  though `can_write` succeeds and the aggregate outline equals A. Its stdlib generator is adjacent.
  The app rotates each baked vertex about the anchor (`qymcad-ui-state/src/text.rs:50–57`)
  then calls `add_sketch_text` (`model/sketch/entities.rs:573–595`). `FontRef` and `SketchText` serialize path,
  face, family, literal placement/height and glyphs, without font bytes (`model/sketch_types.rs:484–525`).
- **Policy:** fixed numeric height, anchor and angle, deterministic Arial face0 at
  `/System/Library/Fonts/Supplemental/Arial.ttf`, or an explicit file/index; missing fonts and glyphs are errors.
  Reopening/rebuilding uses the saved loops without reading the font. Retyping needs its recorded path.
  Height is an em size, not the visible capital height. Construction text contributes no profiles.
- **Profiles:** empty native profile picks mean the first contour, and selecting all contours fills counters
  (`model/sketch/profiles.rs:222–243`; `qymcad-testkit/tests/text_of_any_font_extrudes.rs:58–66`). Existing server
  root-contour selection already picks every glyph outer with its holes; no special extrusion path is needed.
  Native `delete_sketch_text` takes a text index (`model/sketch/entities.rs:646`); the server resolves the exposed
  text id before calling it.
- **Tests:** `golden_text_print` computes shoelace areas with nesting parity directly from baked loops, then
  compares extrude/add/cut volumes. Rotation bounds, counters, Cyrillic, missing fonts/glyphs, construction,
  removal rollback, saved glyphs without a font, depth app edits and a glyph-edge fillet are covered.
  `print_text` checks numeric schemas, ADR refusal messages, info/remove ids, strict nested font arguments,
  all-or-nothing mixed additions, save/open/depth edits and batch/undo.

## F-097 App text-height edits can exchange glyph and counter contour identities

- **Version:** v0.1.1-dev.20261026; **reported upstream as #347**.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** Contours are named by text and loop (`GlyphOf{text, outline}`); a
  height edit matches a fresh build (10 to 20 and 10 to 11). The server's refusal was removed. Upstream #347 can be
  closed. Test: `findings_sketch::f097_a_text_height_edit`.
- **Cause:** text glyphs enter contour reconstruction with empty entity provenance
  (`model/sketch/solve.rs:469–487`, especially `:483`). `replace_contours` therefore falls back from provenance
  matching to greedy centroid distance plus area difference (`model/sketch/contours.rs:48–120`). A height edit
  scales every baked vertex correctly (`model/item_values.rs:200–210`), but another letter/counter can inherit
  the old contour id. Extrusion retains those old ids and builds the wrong regions without errors.
- **Evidence:** native `ABCDEFGHIJ`, Arial height10, depth2: area151.369854435325, volume302.739708870649.
  Native app-path H10→20 should give1210.958835482598, but gives1301.361804455519 with errors empty. It happens
  with an existing or missing recorded font. Even H10→11 exchanges some outer ids although aggregate volume
  happens to remain correct. Stage-0 probes are retained in `tasks/research-print.md` §3.
- **Boundary/test:** ADR0024 exposes fixed numeric text geometry and tells callers to recreate it to resize.
  Review regression `review_text_fix::review_text_height_edit` reproduced the same wrong volume through
  the server's generic Feature/item target before the fix. The server now refuses direct text-height
  writes and compares surviving text records across edit boundaries; inherited parameter/named-driver
  height formulas and stale height evaluation on open are refused atomically. Other text value paths
  were audited in F-102; accepted dependent edits are compared with independent fresh builds.
  `golden_text_print::upstream_native_text_height_h10_to_20_changes_saved_profile_identity` deliberately builds
  the raw native height formula and remains ignored in the normal suite. Explicit execution must fail on this
  pin. Re-picking roots only in the server would not repair a later app edit, so no such workaround is added.

## F-098 App SetDriver on a named text height changes metadata without dirtying its sketch

- **Version:** v0.1.1-dev.20261026; **not reported upstream yet** (text-specific reproduction).
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** A named text height driven by a parameter rebuilds the letters like a
  fresh build, also after save and open. Test:
  `findings_sketch::f098_a_named_text_height_driven_by_a_parameter_rebuilds_the_letters`.
- **Cause:** text height is a Feature item target, not a timeline node. `set_feat_dim` marks only that id
  (`model/params.rs:277–292`); the app's SetDriver explicitly solves/dirties only Sketch targets
  (`qymcad/src/gui/panels_windows/params.rs:260–286`). Changed-name scheduling cannot find the owner from a
  newly literal formula (`model/params.rs:309–326`). This is the text instance of F-081's item-owner gap.
- **Evidence:** the stage-0 native named height edit10→15 yields height15 and dirty=[] with the old solid
  volume; expected volume is2.25 times the old volume. `tasks/research-print.md` §3 and retained text probe
  outputs document the exact public SetDriver/evaluation/scheduler sequence. The passing characterization
  `golden_text_print::upstream_native_named_text_height_setdriver_changes_metadata_without_dirtying_solid`
  reproduces metadata15 with the old solid; `text_item_driver_name_is_refused_atomically` verifies server
  refusal. Ordinary extrusion-depth/global feature edits rebuild correctly.
- **Boundary:** ADR0023's refusal of new item-driver names remains in effect for text. Fixed text creation
  stores no height formula or invented placement driver. Neither the scheduler nor the native app is patched.


## F-099 ISO internal thread prep can bury a groove behind an undersized bore wall

- **Version:** v0.1.1-dev.20261026, f25f27d; upstream report pending.
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (the app refuses).** The kernel refuses an internal ISO thread whose
  groove does not fit the bore wall ("does not fit a face"). Test:
  `findings_recheck::f099_internal_thread_in_an_undersized_bore`.
- **Source:** `qymcad-core/src/model/regen/prep_bodies.rs:94–106` uses `geometry_in(Some(face_d))` and
  starts an ISO internal cutter at max(actual rim radius, D1/2), with D1 = D − 1.082532·P. Native accepts
  bore diameters [basic minor − .5·P, 1.05·D]; external stock accepts D ± max(.05·D, .5·P). The cutter
  has .15·P overshoot (`thread.rs:510`); `occt_helical.cpp:246–249` additionally translates its radius
  by public `ThreadSpec::radial_relief()` when relief >1e−6 mm (outwards internally, inwards externally).
- **Exact exposure interval:** let e be relief above that translation threshold, otherwise zero. The
  required .02·P exposure is `max(0,D1/2−r)+e <= .13P`. Alongside the independent fit guard e<=.13P,
  ISO internal rim diameters must lie in [D1−.26·P+2e, 1.05·D], intersected with the native size range.
  All other cutters start at the actual rim; non-ISO internal and external retain their native intervals
  above under the fit guard. Oversized external stock has no mirrored skin defect. Native checks on
  span, depth, minimum pitch and turns remain in effect.
- **Evidence:** review bore Ø6.1, annulus Ø16, M8/P1.25 fit.2 accepted but a ray at z6, angle.173 crossed
  radii [3.048990,3.231851,3.988098,7.998515]: intact bore wall plus enclosed groove. Independent basic
  diameter/relief equations give a safe minimum6.516690716 mm for this profile/fit. `review_thread_fix`
  checks ±.001 mm on both sides of all four internal/external interval boundaries; accepted sides have
  exactly 2 annular or 1 external radial crossings at two angles and 40 axial samples per pitch.
  Creation and post-regeneration guards use evaluated formulas/current source edges, so stock, nominal,
  pitch and fit edits cannot bypass the interval. Tests verify atomic recipe/B-rep rollback. Disabling
  only the post-regeneration open-margin check makes the stock-edit regression fail. Final edit acceptance
  repeats thread/split guards independently of the callers' exemption for previous node errors; a prior
  native error cannot hide a new refusal.

## F-100 Native split ordering can exchange same-side pieces without changing their count

- **Version:** v0.1.1-dev.20261026, f25f27d; upstream QymCAD#350 (2026-10-27).
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** Still live in the app: after `r` 22 to 18 the
  right-leg piece moves from slot 2 to slot 1. The server refuses an edit that exchanges the pieces ("split piece
  identity would change or is ambiguous ... recreate the split"), checks pieces coming back from past the marker or
  from suppression against their last pieces, and keeps the two sides of a plane moved through the body. Test:
  `findings_recheck::f100_same_side_split_pieces_keep_their_slots_over_an_edit`,
  `findings_recheck::d3_7_a_split_coming_back_after_an_edit_is_checked_against_its_last_pieces`,
  `findings_recheck::d3_8_a_split_plane_moved_through_the_body_keeps_its_two_sides`.
- **Source:** `qymcad-kernel/src/kernel.rs:769–784` sorts pieces by their bounding-box centre projected
  onto the operation-plane normal, then zips them with fixed recipe ids. Separate pieces on the same
  side have no additional identity matching. `regen/prep_bodies.rs:414–459` checks count only.
- **Evidence:** reviewer U profile has left leg x[-10,-6], end y20, right leg x[6,10], end parameter22;
  split XZ offset10 produces bridge/left/right. Editing right_end22→18 retains3 pieces but native
  assigns the old `left` id to x[6,10] and the old `right` id to x[-10,-6]. `review_split_fix` reproduced
  the accepted swap before the fix and now checks a refusal naming both pieces and exact rollback.
- **Server boundary:** every rebuilt existing split compares all previous/new local B-rep boxes,
  including consumed outputs. Intersection-box volume is the geometric score; native ids must uniquely
  maximize the sum over a one-to-one assignment, with positive overlap for every retained id. Any
  alternative permutation decomposes into cycles; max-plus Floyd–Warshall detects nonnegative cycles
  of `score(i,j)−score(i,i)`, including three-way swaps. Zero/near-zero cycles are ambiguous and refused.
  This avoids greedy row matching (which can miss a global swap) without repeated geometric booleans.
  The bounds of the last ACCEPTED outputs of each split are also kept in the session (`Session::split_face_witness.splits`, in the undo snapshot and rolled back with a refused edit, measured from the file's B-reps at `doc_open`, and by building the split on a copy of the document for a split saved past the rollback bar), so an edit made while the split is not built (`history_rollback` to before it, edit, roll forward) is judged like a direct one (`review_split_fix::a_split_past_the_rollback_bar_does_not_forget_who_is_left_and_right`, `a_split_saved_past_the_rollback_bar_is_judged_by_what_it_cut_when_the_file_is_opened`; before, the swap passed silently). A changed/ambiguous assignment names affected pieces and rolls back through edit snapshots. Bounds
  can be ambiguous for complex interlocking pieces, and large moves can lose all overlap; these edits
  conservatively require recreating the split. Creation/missing-output recovery cannot compare absent
  previous geometry. Native app edits remain unguarded. Offset10→15 in a box and split/stock movements
  without reordering still pass. The production guard-disabled mutation accepts the U swap and fails
  the regression; the restored new tests and9 existing split golden tests pass. A saved wrong-count
  recipe can already have an error on the split node; `a_preexisting_split_error_cannot_exempt_an_identity_swap`
  verifies that repairing the count while swapping limbs still refuses atomically, while a safe repair passes.

## F-101 Custom thread angles at or below one degree silently become sixty degrees

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (the app limits the angle).** The app takes 5..170 degrees and no longer
  replaces a small angle by 60. The server refuses earlier (angle outside (1, 148.97]). Test:
  `findings_recheck::f101_f103_thread_inputs_the_geometry_would_replace`.
- **Source:** `qymcad-core/src/thread.rs:321` uses `custom_angle` only for Custom with angle>1.0;
  otherwise it uses the standard's default60°. The requested number remains stored.
- **Boundary/evidence:** `review_thread_fix::review_custom_angle_is_kept` stored.5 but observed60
  before the guard. Creation and evaluated edit/open checks require custom angle>1° and <180°.
  Tests cover.5, exactly1, 1.000001, parameter/dimension edits and atomic rollback. Relaxing the
  lower guard to0 makes the effective-angle test fail again.

## F-102 A text id exposes only numeric height and is not a constraint selector

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **property, unchanged.** `sketch_constrain` on a text id and the keys angle/x/at/font
  are refused atomically. Test: `findings_sketch::f102_a_text_is_no_constraint_selector_and_has_only_a_height_key`.
- **Source:** `model/item_values.rs:54–56` exposes only `height` for text; imposing item values first
  calls that getter and ignores unsupported keys. `SketchText` stores literal position/angle/font/string
  separately from sketch points/entities (`model/sketch_types.rs:507–525`). There is no item formula or
  sketch constraint selector for those values.
- **Evidence/boundary:** `review_text_fix` checks direct height/angle/turn/x/y/at/font/font_index/text
  item targets and distance/angle/diameter/fix constraints on text ids. Height writes explicitly refuse
  fixed text; unsupported values/selectors refuse as unavailable. Imported height formulas reached by
  parameter or another named dimension are also refused, as is stale height evaluation on open. Existing
  text height/anchor/angle/font/characters/glyphs are compared at edit boundaries; additions/removal are
  allowed. Depth parameter/dimension changes and an independent construction-circle constraint preserve
  those records and match volume/bounds of a fresh build. The comparator-disabled production mutation
  reopens the indirect parameter bypass and makes its regression red. F-097 explains why recreation
  is required; these guards cannot prevent subsequent edits in QymCAD.app.

## F-103 Native thread geometry silently replaces several accepted inputs

- **Version:** v0.1.1-dev.20261026, f25f27d. Found by the round-2 review and its audit (2026-10-27).
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** Still live in the app: pitch 1e-10 becomes
  1.25 (`qymcad-curve2/src/thread.rs`), crest and root are clamped (`thread/profile.rs`). The server refuses first: a
  pitch at or below the minimum, a radius the profile cannot hold, a custom depth past the allowed, buttress, and a
  depth formula on a standard thread. The document is unchanged. Test:
  `findings_recheck::f101_f103_thread_inputs_the_geometry_would_replace`,
  `round_d3::d3_11_a_depth_formula_on_a_standard_thread_is_refused`.
- **Source:** `qymcad-core/src/thread.rs`: angle used only when custom and above 1 (:321), half-angle clamped
  to 1.3 rad (:508), root half-width clamped at zero for deep profiles (:516; the public `profile_overflow`
  omits fit), crest radius clamped (:529), root radius clamped and snapped to the full radius within 1e-6 P
  (:554-575), pitch at or below 1e-9 replaced by the standard pitch (:301), buttress built as a symmetric
  52 degree profile (:75, :350-355). `qymcad-kernel/src/occt_helical.cpp`: the cutter side inferred from
  profile extents `py1 > -py0` (:222), which flips for profiles shallower than the 0.15 P overshoot and moves
  the fit relief the wrong way (:248) (upstream QymCAD#353); runouts at or below 1e-6 dropped and runouts above 0.95 of the length
  scaled (:134-136, :676-677).
- **Server boundary:** every such input is refused at creation and on every evaluated edit; explicit crest/root
  radii are checked only against arcs of their own kind. In groove traversal (:579–600), crest arcs lie
  between overshoot walls and flanks (ccw), root arcs between flanks (cw); internal mirroring reverses
  both y and winding (:615–624). An equal root radius must not validate an absent/clamped crest or vice
  versa. `review_round3_codex` measures arc positions independently and tests both false acceptances,
  valid equal radii on both sides, and atomic edit refusal. ISO internal geometry alone depends on the
  actual bore (:363–370); pre-regeneration checks defer that profile to the current source-rim check
  after regeneration. M8/P1.25, bore6.75, crest.26 passes and matches fresh native geometry although
  nominal geometry clamps to .248982303588. Actual crest.3 or bore6.6 clamps are refused. Tests measure
  the built profile/mesh and compare fresh builds; non-ISO profiles retain early geometry checks.

## F-104 A plain number set on a feature keeps only 4 decimals natively

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (one value model).** Every number is a `Value`, with no
  `fmt_num` path. Established by reading the 0.2 sources, not probed.
- **Source:** `qymcad-core/src/model/params.rs:203` writes a plain feature number through `expr::fmt_num`
  (`expr.rs:346`, `{v:.4}`). 1.234567891234 is stored as 1.2346 and 1e-6 as 0.
- **Numeric strings:** `set_dim_target_text` (:242) trims then parses with `parse::<f64>()`, so numeric
  strings take the same rounded path. Its separate formula checker rejects exponent notation even though
  the numeric path accepts it. The server uses exactly that trimmed numeric classification, canonicalizes
  finite literals to round-trippable decimal text, checks the target, and stores full precision directly.
  True expressions such as `1/1000000` still use the native formula path. `review_round3_codex` verifies
  string runout refusal, precise length, whitespace/sign/exponent forms and retained formula text.

## F-105 Native thread cutter diameters are not always the side-specific basic reference diameters

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (cutter not read).** The thread cutter geometry is not read by the
  facade; the diameters were not compared.
- **Native source:** `qymcad-core/src/thread.rs:324–376` distinguishes internal ISO minor only; Tr reports
  external d3 on either side, ACME includes .01P cutter backlash in radial depth, and Rd omits internal
  crest/root clearance. Custom defines depth h (default .6P), pitch d-h, minor d-2h; it has no ISO standard.
- **Independent references:** [ISO 724:2023 §5](https://cdn.standards.iteh.ai/samples/85104/bd3a2c169cec4db3a4579ae25ff16daf/ISO-PRF-724.pdf),
  [ISO 2904:2020 §5](https://cdn.standards.iteh.ai/samples/78729/7d158726108b478c889fa887d460ba78/ISO-2904-2020.pdf),
  [NBS H28 Part III, ACME basic profile and clearance sections](https://nvlpubs.nist.gov/nistpubs/Legacy/hb/nbshandbook28supp1957pt3.pdf),
  [EMUGE-FRANKEN DIN 405 table §15.15](https://www.emuge-franken-bg.com/attachments/article/97/15%20Gewindetabellen.pdf).
  With nominal d and pitch P, basic major/pitch/minor references are:

  | Family | External | Internal |
  | --- | --- | --- |
  | ISO metric | d, d-3√3P/8, d-17√3P/24 (rounded root d3) | d, d-3√3P/8, d-5√3P/8 (D1) |
  | ISO Tr | d, d-P/2, d-P-2ac | d+2ac, d-P/2, d-P |
  | ACME | d, d-P/2, d-P | d, d-P/2, d-P |
  | DIN Rd | d, d-P/2, d-P | d+.1P, d-.5P, d-.9P |
  | Custom reference | d, d-h, d-2h | d, d-h, d-2h |

  Tr ac is .15 for P≤1.5, .25 for P≤5, .5 for P≤12, otherwise 1 mm.
- **Server boundary/evidence:** reporting corrects Tr internal, ACME and Rd internal independently of the
  pinned native cutter. Internal major means reference root diameter; minor means reference crest diameter.
  These numbers exclude modelling fit and are not measured cavity limits. `review_round3_diameters` checks
  all five accepted families on both sides against the formulas; `review_round3_codex` verifies internal
   Tr16x4 reports (16.5,14,12) and measures the actual zero-fit root diameter as 16.5000024 mm.

## F-106 Source-restored imports must be named before topology is exposed

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (imports are named by place).** Imports and mesh solids are
  named by place (`FaceRole::Placed`) and restored from the embedded source. Established by reading the 0.2 sources.
- **What:** exact STEP/IGES parsing returns positional face/edge ids. If an import body has no saved B-rep,
  restoring the shape directly from its embedded source leaves saved selections unmatched (and can direct a
  modifier at the wrong edge). The bridge's silent naming assigns face names from their places in the document
  name table and edge names from adjacent named faces.
- **Evidence:** upstream source `crates/qymcad-kernel/src/imports.rs:86-106` calls
  `naming::silent` after source/solid/scale restoration; `naming.rs:77-92` derives placed faces and edges.
  The engine reproduces upstream `named_as_they_came_in` without calling `raise_imports`: that public helper stages
  the source with `fs::write` under a predictable temporary name, takes the file extension from the document and
  parses and scales outside the gate (a crash risk with concurrent kernel use, F-069). The engine keeps its own
  staging (`create_new`, 0600, normalized extension, parse under the gate) and then names each restored body with
  `OcctKernel::name_silent` under one gate of its own. Upstream's private `unminted` step (names the document does
  not hold go back to positional numbers) cannot be called; instead, a body whose names the document does not hold
  keeps its parsed positional ids, with an advisory warning when the document knew some of them.
  `crates/engine/tests/it/imports.rs` STEP/IGES source-only regressions compare saved face
  and edge ids and resolve each through `Session::select`. Before the fix each format restored edges as 1..12
  rather than the saved 16106127xx names; after the fix both pass. ADR 0019 source validation, warnings, and
   stored-B-rep authority remain unchanged.

  Tr16x4 reports (16.5,14,12) and measures the actual zero-fit root diameter as 16.5000024 mm.

## F-107 Sketch projections rebuild consumers outside the native dependency plan

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (one reference list).** A projection is in the record's
  reference list, so its consumers rebuild with the plan. The related 0.2 findings are F-140 and, for a suppressed
  modifier, round D3. Test: `round_d3::d3_5_suppressing_the_modifier_whose_edge_a_sketch_projects_is_refused`.
- **What:** `Project::dependents` omits `Sketch.projections[].body`
  (`qymcad-core/src/model/timeline/delete.rs:13–42`). Native regeneration nevertheless follows projections
  unconditionally in timeline order and dirties consumers when projected geometry moves
  (`model/regen/run.rs:580–594`); `regen_plan` does not account for that edge (`:122–160`). Thus a successful
  parameter edit can move the cut correctly while a failed edit restores its Project but leaves changed B-reps.
  Projections see the source's consuming lineage **above** the sketch, rather than just the stored body id
  (`model/projection.rs:245–263`, private `body_seen_from`).
- **Disappearance is conditional:** a missing edge on a live source is `Gone`, releasing the association while
  retaining geometry and constraints. No live source edge geometry is `Unknown`: the association stays,
  including when the source feature was deleted and its B-rep removed. Source comments suggesting every
  deleted body detaches are broader than the implementation (`projection.rs:189–213,299–323`).
  `golden_projections::native_missing_edge_detaches_but_absent_body_retains_projection` observes both cases.
- **Engine policy:** `dependencies` extends native reachability through projections to a fixed point, including
  stored sources, effective source lineage, all native outputs and consumers. Parameter, sketch and dimension
  snapshot/retry plans and both halves of F-024 preflight use it. Deletion's structural closure uses it too;
  deleting a projection source refuses before changing anything, even with `cascade=true`, naming projecting
  sketches to delete explicitly first (ADR 0025).
- **Evidence:** `crates/engine/tests/it/golden_projections.rs` builds a public `Project::add_sketch_projection`
  of A's top Y-edge onto a fixed datum sketch. A constrained radius-1, centre-span-10 slot cuts 2 mm into
  independent 80×30×10 stock B: V = 24000 − 2(20 + π). Changing A's centred width 40→60 moves projected
  points, slot centres and pocket floor x=17→27. Save/open plus `common::gui_edit_param_faces` reproduces
  native app-path pocket movement and volume. A cached downstream extrusion with zero height forces failure
  after that cut rebuilds. Parameter, sketch and dimension regressions compared exact serialized Project and
  every live B-rep; each failed on B-rep bytes before the fix. Another regression edits a consuming push-face
  operation above the projection while its stored source remains A. F-024 regression refuses a stored fillet
  query over the cut when A has unnamed live edges. Source deletion tests both cascade modes and exact state.
  Commands, failing-before output and independent restored mutations: `tasks/cover-1-evidence.md`.

## F-108 Body booleans have dynamic outputs and both recipe inputs

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** The 0.2 app builds an edit that changes the
  number of pieces of a body boolean; the server refuses it ("output count changed from 2 to 1 ... recreate the
  boolean"), as the 0.1.1 server did. Test:
  `golden_stage4a_parts::body_booleans_have_hand_volumes_named_pieces_and_refusals`.
- **Native recipe:** `Project::add_body_boolean(a,b,op)` stores a parametric BodyBoolean; op 0 subtracts B from A, 1 unions and 2 intersects. Both operands are consumed and `FeatureKind::inputs()` includes both. Cut/intersect can split a single-solid A into output bodies; union stays one body even when disjoint solids form a compound. A failed no-op cut may retain pass-through geometry while recording a rebuild error; an empty intersection has no output. Source: pinned `model/timeline/add_ops.rs:257–263`, `feature/kind.rs:616–626,895–957`, `model/regen/prep_bodies.rs:357–408`, `model/regen/run.rs:398–409,661–687`.
- **Gate and failure policy:** `ask::boolean_gives_body` is a separate optional trial and acquires `kernel_gate()` itself (`qymcad-kernel/src/ask.rs:37–40`). The engine does not call it: native regeneration invokes the same checked boolean operation (`model/regen/run.rs` → `Shape::boolean_checked`), so preflight duplicates kernel work. `atomic_with_post` checks `RegenReport.errors` and restores recipe/shapes on failure, including no-op pass-through shapes (F-008).
- **Server boundary:** `body_boolean` requires two distinct current bodies in the same part; it creates the node inside the operands' owner component and restores the prior active part. It preserves both-input parametric dependencies. Every output body gets a name that resolves through id/name and is reported; omitted names use the first available `<feature> N` suffix. Parameter edits that change output-body count, solid count, or create an ambiguous global box-overlap identity assignment are refused atomically. This is server-side policy; the native app retains dynamic piece ids and greedy centre matching. Union compound solid count is guarded even though the body count is always one.
- **Evidence:** `tasks/cover-2-evidence.md`; `golden_body_boolean` independently checks overlapping box volumes/bounds for all ops, no-op cases, named split outputs, count-change rollback, and edits to both operands after save/open through the app-path emulator. `golden_review_r1` checks exact rollback after no-op rebuild refusal, first-available default names, explicit union-name reporting, and 508 mm³ imported-part union with active-part restoration. `import_aliases` covers imported aliases in topology/select/fillet/boolean/batch and collision refusal when the imported alias also names a timeline object. `tasks/fix1-report.md` records baseline observations and mutation status. The verified upstream probe is `tasks/research-cover/boolean/output.txt`.
- **App tree:** the app collapses a node and the union right after it into one tree row when the union's tool `b` is that node's only output and the node took no body as input (`qymcad-core/src/model/timeline/state.rs:259-283` `feature_op_span`, used by `qymcad/src/gui/panels_tree/build.rs:280-306`). It is meant for revolve/sweep/loft plus `finish_base_body`, but it also hides a server `body_boolean` union made straight after extruding its new tool body: GUI check 2026-10-29 (`tmp/gui-check-cover/REPORT.md`, `import_adapter.qcad`) showed AdapterBlock with AdapterUnion only as its dependent and no AdapterUnion row, while geometry, the cut built on it and parameter edits were correct. The node is stored normally (owner part, inputs, body); this is display only, and the server does not reorder the timeline to avoid it.

## F-109 Server projection selections and attached/detached inspection

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (warning).** Changed: a projection from another Part is
  carried through the placements and stays associated (`cross_part: true`); a missing source edge is "unknown" (the
  association stays), not "detached". Live: after `part_place` of A to +60 the projection and B's body stay at the old
  place until A rebuilds. The server warns at `part_place` about sketches of other Parts that project from the placed
  Part. Test: `findings_sketch::f109_a_projection_from_another_part_is_carried_through_the_placements`,
  `round_c::c7_part_place_warns_of_projections_in_other_parts_that_wait_for_a_rebuild`.
- **What:** the app's projection command accepts an edge or a hosted face, and native projection records drive their derived entities. A missing edge on a live body releases its association while leaving ordinary geometry; a source with no live B-rep remains unknown and keeps its association (F-107). For new projections the server additionally requires the source body to be owned by the sketch's part and produced above the sketch in timeline order. Native `projected_curves` reads local source geometry without applying component placement; native regeneration visits sketches once in timeline order. `Session::open` checks stored projections for forward references, preventing an external timeline reorder from silently reviving stale geometry. Stored cross-part projections remain accepted in the source part's local coordinates, matching the native app; no placement transform is applied. Each record produces a rebuild warning with sketch name/id, projection id, body name/id and both owner parts, stating "projected in the source part's local coordinates; its placement is ignored, as in the QymCAD app". `sketch_info` marks associated cross-part entities with `cross_part: true`; same-part and ordinary entities omit it. Creation policy, warning and inspection use the same owner comparison. Warnings are derived from current records and persist across rebuilds without surviving record deletion.
- **Evidence:** upstream `crates/qymcad-sketch/src/extend.rs:8-32`; `crates/qymcad-core/src/model/projection.rs:83-105,186-213,295-324`; `crates/qymcad-core/src/model/regen/run.rs:580`; `golden_projections.rs` verifies the native missing-edge and absent-body distinction. Engine APIs reject stale topology ids, empty result, a face not hosting the sketch, cross-part or forward projections and unsolved/rebuild errors before successful commit. `golden_review_r1` tests atomic refusal for forward and placed cross-part scenarios, and open-time refusal of stored forward projection records. Source-proposed GUI placement repro, not GUI-executed: `tasks/fix1-report.md`. MCP `sketch_project` resolves each `SelArg` through topology before the edit, deduplicates edge ids and returns projection, entity and point ids. `sketch_info` marks attached entities driven and reports detached geometry after regeneration; source-less live association is unknown. Engine tests independently check a 40×30 face outline as [40,30,40,30], a circular edge radius of 5 mm matching the independently made hole, projection idempotence, parameter-following slot/cut and save/open app-path emulation. MCP registry, stdio protocol and batch/undo regressions cover the surface. Evidence: `tasks/cover-3-evidence.md`.

- **Inspection evidence (stage 3 continuation):** `session::tests::missing_live_projection_edge_is_reported_detached_in_session_detail` removes a real circular hole from a source profile: the edge vanishes, native records release, and `sketch_info` reports the retained circle as detached with stable provenance. Failed edits and undo restore metadata with recipe/B-reps. `projection_add_captures_detachment_before_rebuild` covers native resolution during insertion; unknown-source inspection leaves ordinary geometry unmarked. Metadata belongs to the Session: a file saved after native release has no projection record to reconstruct, so reopens as ordinary geometry. The app projects a hosted face using `live_body(host)` (`extend.rs:15`); `face_projection_requires_unique_host_face_and_uses_live_host_body` covers a consumed host with a live consumer. Slot movement is also checked through real stdio (`protocol::projected_edge_drives_slot_and_cut_after_parameter_edit_over_stdio`) and the native app path now returns the Project to assert projected point and slot-centre positions as well as the pocket floor.

- **Forward-source regression evidence:** `golden_review_r1::r1_1_forward_edge_projection_is_refused_atomically` and `r1_1_forward_face_projection_is_refused_atomically` create the XY sketch before the source extrusion, call `Session::sketch_project` and compare exact serialized recipe/live B-reps. MCP `projection_order::r1_1_forward_projection_tool_refuses_edge_and_face_without_history_changes` calls the real registry and compares every saved `.qcad` entry byte-for-byte, including recipe/B-reps, and preserves the undo head. Removing only the creation-path order check makes both engine cases and the MCP regression fail; restored tests pass (`tasks/fix1-logs/mut-1.log`, `mut-1-restored.log`). The separately named open-path tests cover externally stored forward references.

- **Stored cross-part regression evidence:** pinned `model/projection.rs:195–203,297–318` resolves source-local edges into the sketch frame, without component placement. `golden_review_r2` recreates the reviewer's public-native projection fixture: a 10×10×5 IGES part placed at world X=95..105 projects four top edges at local X=-5..5 into another part. Open reports four warnings and inspection marks all four attached entities; a subsequent extrusion remains local X=-5..5 with V=200 mm³. Same-part inspection stays unmarked and warning-free. Actual MCP stdio and independent RED/restored GREEN mutations: `tasks/fix2-report.md`.

- **Undo diagnostics:** `golden_review_r2::undo_restores_all_four_cross_part_projection_warnings` covers undo after extrusion, a grouped parameter/extrusion edit and sketch deletion. Restoration derives the same four warnings from current records through `Session::cross_part_projection_warnings`; it does not cache or accumulate them. Failing-before and mutation evidence: `tasks/fix3-report.md`.

## F-110 Exact imports must keep tree/source semantics and use safe parsing

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (import door replaced).** `FileRequest::Import` lands the whole
  file tree and `SourceRec` is embedded; there is no gate. The server refuses a subset of solids. The imported part is
  named after the product in the file ("Part 1 1", "Part 1 2"), not the file stem. Test:
  `golden_stage6c_import::a_file_of_two_solids_lands_both_and_a_subset_is_refused`.
- **What:** The app reads exact files with `read_exact_tree(format, path, 0.5)`, embeds original bytes, then uses `Project::import_tree_as_parts`. This creates Import bodies inside part components while retaining component names and placements; scale is a literal correction applied to shapes and component offsets, in addition to OCCT unit normalization to mm. IGES without solids may be an app drawing import, but the server's solid import refuses it.
- **Evidence:** source `qymcad/src/gui/file_doors.rs:223-247`, `qymcad/src/gui/import_scale.rs:123-181,228-257`, `qymcad-core/src/model/assembly/tree.rs:173-238`, `qymcad-kernel/src/shape/exchange.rs:206-271`; verified by `crates/engine/tests/it/import_tool.rs` and `crates/mcp/tests/it/protocol.rs::imports_step_through_mcp_and_batch_with_embedded_source`. Tests compare independent server-exported solid metrics, scale 2, topology availability, and reopen after deleting the external path.
- **How we handle it:** Engine import stages source bytes with exclusive 0600 files and normalized extensions, parses under the kernel gate, embeds bytes, preserves the native tree and component placements, and returns bodies addressable by id/name. Object names must be nonnumeric and free of leading/trailing whitespace (internal spaces remain valid; a blank name keeps meaning "use the default", as before); the shared validator covers explicit names and final imported component names derived from source metadata or filenames, refusing invalid imports atomically. Reported imported-body names resolve in topology, select, fillet, body_boolean and batch, while alias collisions retain the resolver's id-required ambiguity error. Do not call upstream `raise_imports`: it uses predictable staging and parses outside the gate. Import creates separate parts; default modelling stays scoped to the active part, so callers pass imported body references explicitly. Explicit body booleans create their node in the operands' part and restore the previous active part.
- **Follow-up regression evidence:** `import_tool` tests save then delete STEP/IGES sources, reopen both stored-B-rep and source-only documents, compare all 6 persistent face and 12 edge ids and resolve each through `select` (F-106). Distinct server-exported boxes prove names, original indices and selective geometry. Imported-body push (+200 mm³), one vertical R1 fillet (−10·(1−π/4) mm³), and a face-hosted 2×3×4 pocket (−24 mm³) are checked analytically and rebuilt after a source-only save/open. Those tests initially failed with `cross-component input` for modifiers and an unresolved sketch frame: native adders use the active component (`qymcad-core/src/model/timeline/add_ops.rs`), so these explicit edits now create nodes in the body/sketch owner's part and restore the previous active context. The app likewise enters the sketch owner's component before extruding (`qymcad-part/src/apply/solids.rs:417-428`). Real IGES MCP and batch tests use a server-built, inch-unit IGES fixture; the server export tool itself has no IGES format.
- **Optional naming policy:** `Session::optional_object_name` maps empty/whitespace-only names to omission for sketches, imports, all feature names and individual split/boolean piece names. Nonblank object names retain whitespace/numeric-alias refusal; parameter and dimension normalization is separate and unchanged. MCP `review_r3` compares omitted versus ASCII/Unicode blank names, all three boolean volumes, batch/undo, and mixed explicit/default piece aliases. Evidence: `tasks/fix3-report.md`.


## F-111 Native extrude down takes abs, drops tiny values and is ignored in symmetric/through modes

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (described).** After a parameter edit both lengths stay signed: `down` -1
  gives z 1..7, as the app does; 1e-12 is refused by the app. `docs/TOOLS.md` (`extrude`) says so. Test:
  `findings_recheck::f111_two_sided_down_after_a_parameter_edit`.
- **Native source:** `qymcad-core/src/feature/matrix.rs:46–60` (`extrude_extent`) takes absolute height/down, uses the second side only when down > 1e-9, and ignores it for `Reach::BothWays`. Forward gives [-down,height], backward gives [-height,down]. `model/regen/apply.rs:225–255` bypasses down for through-all and uses exact kept ends for finite Two sides; ordinary one-sided cuts retain their existing clearance behavior.
- **Probe evidence (observed stage 0):** `research-medA/extrude-chamfer/edge-cases-output.txt` records h=-7/down=-3 becoming a positive 10 mm span, down=1e-12 and 1e-9 dropping out, 1.1e-9 retained, and symmetric ignoring down. `probe.rs`/`output.txt`, `named.rs`/`named-output.txt` and `placement.rs`/`placement-output.txt` verify native add/cut, both reaches, persisted global/named driver edits and cap positions. A 10×6 profile h=7,d=3 has V=600 mm³ and forward z=[-3,7], reverse z=[-7,3]; inside 20×16×20 stock on z=10, the cut leaves V=5800 mm³. Stage-0 script locations and exact replay commands: `tasks/research-medA.md` section 1.
- **Server policy (ADR 0029):** explicit `down` must evaluate finite and >1e-9, including later parameter/native dimension edits, rebuild and open. Refuse down with symmetric or through-all; zero does not switch an existing feature to one side. Both native Extrude and Combine paths retain the `down` formula, preserving native dimension naming and F-104 precision. Absent down preserves existing behavior. Implementation and red/restored mutation evidence: `tasks/A1-report.md` and `crates/engine/tests/it/golden_extrude_two_sides.rs`.

## F-112 Native sketch Point eligibility, reuse and coordinate dimension ambiguity

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** Free and dimensioned points survive an offset relay of a spline under
  parameter edits; x and y are separate keys. Test: `findings_sketch::f112_free_points_survive_an_offset_relay`.
- **Native source:** the app calls `Project::sketch_point_at(si,x,y,1e-6)` (`qymcad-sketch/src/clicks.rs:433–436`). The public adder (`qymcad-core/src/model/sketch/entities.rs:960–982`) reuses a non-system point within Euclidean epsilon and otherwise allocates a user point, even at the system origin. `model/sketch/profiles.rs:74–97` excludes system ids and every `entity_points` member from isolated points, including construction entities; constraints alone do not exclude them. Points add no entities or contours. Native `delete_points` (`entities.rs:924–944`) also removes incident entities, so isolated-only removal requires a preflight.
- **Dimension identity:** `model/params.rs:132–134` maps a plain `Distance` to its point reference set without axis. Two origin-to-point x/y dimensions therefore have ambiguous native SetDriver targets. Two `DistancePL` rows to different axes have distinct reference sets. Reversing the y-axis reference order gives a positive x driver for positive x. Literal zero coordinates use `PointOnLine`; formulas stay formulas under the established coordinate branch policy.
- **Probe evidence (observed stage 0):** `research-medA/point-hole/probe.rs` and `output.txt` record `AXIS_POINT_INITIAL` [8,6], then saved native app global edits to [12,10], named edits to [14,11], DOF=(0,0), and exactly one constraint matching each driver. `POINT_AT_ORIGIN` has a user id distinct from the system origin and is eligible; duplicate placements reuse ids, while construction line points are excluded. Full command/evidence: `tasks/research-medA.md` section 3.
- **Server policy (ADR 0030):** default-dimensioned Point uses native point-to-axis dimensions, returns its id on creation or reuse, and adds no constraints on reuse. Sketch inspection reports isolated point coordinates/dimension status. `sketch_remove point` refuses system/entity-owned points before native deletion, naming the entity to remove. The existing solve/rebuild/history paths provide atomicity, batch and undo. Golden, app-path and red/restored mutation evidence: `tasks/A1-report.md` and `crates/engine/tests/it/golden_sketch_point.rs`. Hole by sketch is outside A1.

- **A1 additional observed point behavior:** native `eval_parameters` (`model/params.rs:393–395`) and literal SetDriver (`:179–182`) preserve a DistancePL side with `d < 0`, so negative → zero → negative becomes positive after zero. A1 encodes the coordinate side in axis orientation, keeping d nonnegative. `golden_sketch_point::a_negative_coordinate_retains_its_side_after_touching_zero` verifies engine edits, saved zero state, load, and independent native app global/named edits. Its pre-fix failure measured x=12 instead of -12 (`tasks/A1-logs/s6-resume-baseline.log`). Magnitude-formula sign guards remain active after a curve adopts the point; the failing-first reuse test and exact archive rollback are recorded in `tasks/A1-logs/s6-reused-sign-failing-first.log`.
- **A1 numeric strings:** Rust Num accepts exponent literals but native formulas reject them. New Point coordinates and extrude down canonicalize these literals to full-precision decimals, retaining editable formula entries (also string zero); failing-first and saved native-driver tests are in `tasks/A1-logs/{p1-precision-first,s6-numeric-string-failing-first}.log` and both A1 golden suites.

- **R1 Point guards (observed):** native literal SetDriver clears the expression and takes `abs()` before a solve-only expression guard can inspect the request (`model/params.rs:179–182`). The engine validates Point magnitude inputs before mutation, keeps the public native formula check, and directly writes accepted Point dimensions without the SetDriver abs/clear fast path. Evaluated Point checks are shared across open/rebuild and parameter/dimension edits. Negative magnitudes refuse with sketch/point identity, including reused points and prior errors; zero keeps the axis-encoded side. `golden_medium_r1::{point_negative_literal_must_not_be_silently_absolute,open_must_not_silently_absolute_negative_point_formula}`, `sketch::r1_point_guards` and `tasks/R1-report.md` record failing-first, immediate archive equality and production mutation evidence.

- **R4 Point intent and cleanup (observed):** native `SketchPoint` has only id/x/y; A1 initially persisted no distinction from curve helpers. Engine `prune_debris` erased isolated explicit Points and their axis drivers after an unrelated entity removal, silently dropping one of two bores (V11899.469035085127→11949.734517542563). Native `prune_orphan_sketch_points` (`model/sketch/entities.rs:820`) also erases free Points during break/trim and offset relays (`offsets.rs:359`), including parameter solves and `qymcad-io`'s load-time `settle_loaded`. Newly created explicit Points persist `feat_dims[point]["explicit_point"]="1"`; this tag wins over helper classification and survives save/reopen. Legacy isolated non-system points are preserved unless positively identified as rectangle centres, angle-reference support points or materialized midpoints. Old files contain no intent for an already adopted endpoint/helper; that provenance cannot be recovered exactly. Engine deletion/helper cleanup excludes explicit Points, and native curve edits/solves/regeneration retain their records and coordinate drivers, rechecking the ordinary solve after restoration and rescheduling affected consumers after a native pass. Open recovers original Point records through the non-solving public parser before accepting native load cleanup. Deliberate point/constraint removal remains available; no dummy constraints or native source changes. Evidence: both ported reviewer fixtures, saved legacy archive, all curve-edit cleanup controls, offset parameter/open/rebuild tests, midpoint-helper regression and production mutations in `tasks/R4-report.md`.

- **R5 native saved-Point protection (observed):** R4's `explicit_point` metadata/restoration cannot execute in the app. A saved spline-offset relay on bend0→2 erased the free Point at (50,60), silently losing one 16π bore despite errors=[]. Native `entities.rs:820–838` protects entity/system points, Midpoint/PointOnLine/PointOnCircle p and every dimensional constraint's point IDs; `offsets.rs:359` invokes it on relays. For each otherwise vulnerable explicit Point, the engine now persists an unnamed aligned origin-to-point `Distance { driven:true, expr:"", ... }`. Serde stores the constraint (`sketch_types.rs:836–853`, `doc_file.rs:157,198`); `dim_value` returns Some (`sketch_types.rs:1094`), so the pruner retains it; `Sketch::solves` excludes driven rows (`offsets.rs:101`), preserving DOF (`entities.rs:375–381`) and native isolated-hole eligibility (`profiles.rs:74–100`). Reference values refresh from geometry (`solve.rs:375–393`); no NamedDim is invented. Already protected points get no new row, preserving rectangle-centre preprocessing (`solve.rs:122–145`). An ordinary reference annotation may be visible; geometry and driving constraints are unchanged. Reconcile on sketch solve and before rebuild, repairing legacy saved Point records too. Fresh saved native parameter→solve→dirty→regenerate→save→engine-open verifies both Point IDs and V=196000−32π, without engine repair on the native edit branch; zero/negative free Points retain (6,0) DOF and native prune idempotence. Evidence: `golden_medium_r5`, `session_r5_tests`, `tasks/R5-report.md`.

## F-113 Native ancestor tilt changes can leave a child datum sketch's solid stale

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (rebuild is by recipe key).** A changed ancestor datum changes
  the recipe key of every node that reads it. Established by reading the 0.2 sources; the 0.2 tilt rule itself is
  F-208.
- **Probe evidence (observed stage 0):** `research-medA/plane/probe.rs`, `run.sh` and `output.txt` record an XY parent at d7/TiltX30°, child offset2 and a 10×6×4 extrusion. Native saved app ax30→40 updates both normals but leaves the old solid bbox with no errors. The expected bbox is [-5,-9.601686123,3.711494679,5,-2.434269026,10.632398110], derived from transformed corners; the volume stays 240 and cannot expose the defect. `PASS chain saved tilt barrier` confirms a persisted ancestor formula on the sketch fixes the saved app path. See `tasks/research-medA.md` section 4 for exact commands.
- **Source:** `qymcad-core/src/model/regen/run.rs:28–54` checks immediate sketch supports during parallel preparation, while `model/params.rs:309–324` dirties owners of any changed-name feature formula. `model/sketch.rs:319–367` reevaluates all four datum keys. Tilt rotates X then Y about the original support axes (`feature/frames.rs:187–206`); Turn rotates the sketch axes, and is not inherited as the child's Turn. `model/sketch/profiles.rs:25–42` projects world zero to obtain the sketch origin.
- **Server policy (ADR 0031):** extend the F-017 persisted barriers to `dist`, `tilt_x`, `tilt_y`, `turn` and named drivers of every ancestor. Reconcile after formula/name edits, propagation, open and before rebuild; remove obsolete reserved guards. All four evaluated values are finite and bounded (distance ±100000 mm, angles ±360°), refused without normalization, including previously broken nodes. Legacy absent-angle files retain placement. Independent corners and actual native saved global/named driver paths are tested in `golden_datum_tilt.rs`; isolated missing-ancestor-guard mutations and failing-first evidence are in `tasks/A2-report.md`.

## F-114 Native DistAngle chamfer accepts periodic angle aliases without warnings

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** The app limits the chamfer angle to 0.01..89.99. Test:
  `stage_a2::angle_and_reference_refusals_restore_exact_archive_and_history`.
- **Probe evidence (observed stage 0):** `research-medA/extrude-chamfer/edge-cases.rs` and `edge-cases-output.txt` compare 1° and 181° on a 40×30×10 block, leg2. Both return no errors/warnings and V=11999.650898701435 with matching face areas. Several rejected angles return a pass-through shape despite a nonempty error report, so shape existence is not acceptance. `obtuse.rs`/`obtuse-output.txt` reproduce the alias at a 135° interior edge too. Commands are retained in `tasks/research-medA.md` section 2.
- **Source:** `qymcad-kernel/src/occt_io.cpp:1877` passes degrees converted to radians directly to OCCT AddDA; `model/regen/prep_ops.rs:77–109` evaluates native `dist` and `d2`. DistAngle is `FeatureKind::Chamfer` with mode `DistAngle`, not a separate feature kind. `d2` is degrees here and mm in TwoDist (`feature/kind.rs:339–359,683`).
- **Server policy (ADR 0032):** require `0 < angle < 90` and positive finite setbacks at creation and every evaluated edit/rebuild/open. The principal interval excludes aliases but does not promise geometric feasibility for every finite stock. Persist angle formulas under native `d2` through the app's public formula door, preserving F-104 precision. Branch-aware `dimension_set` reports mode/unit and refuses symmetric d2 even for naming. Tests use face setbacks/centroids and both saved app global/named drivers; the 135° golden derives V=11875−10(1+sqrt(3)) using the law of sines. Evidence: `golden_chamfer_angle.rs`, `golden_a2_dimensions.rs`, `tasks/A2-report.md`.

## F-115 Native asymmetric chamfer silently falls back when its reference face is unrelated

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** The kernel still ignores a named face that is
  not one of the edge's two (`qymcad-occt/cpp/blend_tools.cpp`, `qym_first_leg`); the server refuses. Test:
  `findings_recheck::f115_chamfer_reference_face_not_beside_the_edge`.
- **Source:** `qymcad-kernel/src/occt_io.cpp:1830–1879` chooses the native adjacent face using flip, then overrides only if the picked persistent face belongs to that edge. An unrelated or vanished reference leaves the automatic side in force. A one-face boundary edge takes symmetric Add(a,e). A green native rebuild therefore does not establish that the requested support face was used.
- **Evidence:** stage-0 `research-medA/extrude-chamfer/probe.rs`/`output.txt` checks both valid support faces and flip, measuring surviving source face areas independently: on +x reference, leg2 changes area300→280; on +y it changes area400→380. The stage-A2 test `native_unrelated_reference_face_silently_uses_automatic_side` directly rebuilds native recipes with ref0 and an unrelated ref123456, observing no errors and identical volume/face areas. A separate boolean-intersection fixture changes a stock parameter and loses selected support/edge identity; the server refuses and restores the exact archive (native missing-edge detection can also refuse this fixture). Exact commands and runtime-red/restored-green logs: `tasks/A2-report.md` and `tasks/A2-logs/`.
- **Boundary observation:** stage-A2 `sheet_boundary_cannot_silently_become_symmetric` creates a rectangular surface loft. The public edge/face-pair list omits its one-sided boundaries; the guard checks whether a missing pair still has a live edge and refuses it explicitly. This fixture natively reports ChamferAsym failure, so it is evidence for omitted adjacency, not for a successful symmetric fallback. Runtime failing-first evidence: `tasks/A2-logs/p6-boundary-failing-first.log`.
- **Server policy (ADR 0032):** resolve exactly one reference face, require it adjacent to every explicitly picked non-seam edge, and require two distinct adjacent faces for asymmetric mode. Preserve native automatic/flip behavior when reference is absent. Recheck against current rebuilt source topology and refuse lost associations atomically, preserving the exact saved archive and original B-reps. Symmetric reference/true flip are refused. F-064 native tangent propagation beyond picks remains unchanged and has its own analytic regression. The F-074 overlapping-fillet validator remains restricted to fillets.

## F-116 Native accumulated rotation cannot preserve parameter-driven Move shifts

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (sum kept).** The app accumulates a Move by adding the
  computed step number: a formula step becomes a number. For a move on the same node the server writes `(previous) +
  (step)` through `SetValue`, so both formulas stay. Test:
  `golden_stage4b_copies::move_translates_reuses_rotates_and_guards_formulas`.
- **Probe evidence (observed stage 0):** `research-medA/move/probe.rs:12–16` and `output.log` save/reload a 10×20×30 prism with a 90° Z rotation about (1,2,15) and native dx formula `Shift + 3`. The saved app path changes Shift from 10 to 25 and places it at bbox [16,-3,0,36,7,30], V=6000 mm³. Another +90° Z rotation about the origin must map (x,y) to (-y,x), giving bbox [-7,16,0,3,36,30]. Native `accumulate_move` instead produces [8,1,0,18,21,30], with dx rewritten to `(Shift + 3) + -14` and no dy formula. The log labels are `formula_then_accumulate_rotation` and `accumulated rotation formula`; bounds here omit native bbox padding. Exact replay command and saved app-edit algorithm: `tasks/research-medA.md` section 5.
- **Source:** `qymcad-core/src/model/timeline/nodes.rs:103–130` multiplies the stored matrix by the new operation, then adds numeric deltas to each existing shift expression. `model/regen/prep_ops.rs:382–398` substitutes evaluated dx/dy/dz only into a temporary matrix at rebuild, leaving the stored matrix unchanged. Rotation must mix parameter-dependent translation coefficients between axes; per-axis numeric delta addition cannot express that dependency, even if the stored and evaluated values currently coincide. The app calls this public accumulation path (`qymcad-part/src/apply.rs:177–192`).
- **Numeric override consequence (source-derived):** the temporary-matrix behavior also applies to a plain numeric `dimension_set` override. Its current value can differ from the stored matrix without carrying variable coefficients. Before an allowed numeric rotation accumulation the server synchronizes all three stored shift slots to their evaluated numeric values, then persists the composed numeric translations. `golden_move::edited_numeric_affine_translation_is_used_by_later_rotation_accumulation` checks dx 10→25.123456789 followed by a 90° rotation against independently transformed corners. This is the same stale-matrix mechanism, not a separate native finding.
- **Server policy (ADR 0033):** refuse rotation onto a Move with nonliteral translation expressions, naming the native formula-accumulation limitation. Arithmetic expressions are conservatively treated as formulas; plain numeric formulas remain eligible. Permit first rotation and repeated rotation of plain numeric transforms; do not erase dependencies or allocate a substitute node. Only native dx/dy/dz are editable dimensions: the app disables rotation naming, and the stage-0 probe observes that angle text can pass syntax checking while `set_dim_target_text` returns `Ok(false)` and `kind.dims()` lists only dx/dy/dz. These slots are total affine translation, including pivot correction, not angle drivers.
- **Identity and frame evidence:** the same probe retains all six face and twelve edge ids through Move and saved app parameter edits; a downstream selected-edge chamfer and a fillet before Move retain their independent analytic volumes. `Project::add_move` (`model/timeline/add_ops.rs:511–519`) uses the source's owner part. App gizmo pivot uses the part-local display-mesh bbox centre (`qymcad-ui-state/src/gizmos.rs:368–388,701–710`), sampled for that operation. Native transform naming passes through existing topology; Move has no newly generated face/edge role names.

## F-117 Native Move accumulation rounds formula deltas and can discard a microshift

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (sum kept).** As F-116. Test:
  `golden_stage4b_copies::move_translates_reuses_rotates_and_guards_formulas`.
- **Probe evidence (observed stage 0):** `research-medA/move/probe.rs:17` applies +0.000001 mm X to the formula-driven saved Move from F-116. `output.log` labels `tiny_translation_accumulate` and `tiny translation formula` show unchanged bbox [16,-3,0,36,7,30] and dx expression `(Shift + 3) + 0`. The intended bbox is shifted +0.000001 mm along X; volume remains 6000 and cannot detect the loss.
- **Source:** `qymcad-core/src/model/timeline/nodes.rs:117–126` computes the matrix delta but formats its addition to existing dx/dy/dz formulas through `expr::fmt_num`, the four-decimal formatter also responsible for F-104. `model/regen/prep_ops.rs:384–388` then overrides the matrix translation with that rounded expression. Deltas at or below its 1e-12 update threshold can also leave the original expression unchanged. A successful accumulation/rebuild alone therefore does not establish that the requested displacement survived.
- **Server policy (ADR 0033):** retain the pre-accumulation expression for each affected axis, invoke the native accumulation path, then rebuild its formula as source expression plus full-precision requested delta through `Project::write_feat_formula` (`model/formulas.rs:270–281`). Preserve expression dependencies, native driver naming and reused node id. Numeric inputs use round-trippable decimal formulas, including numeric strings; do not accept native rounded `+ 0` as equivalent to the requested shift. Stage-A3 independent position, saved global/named driver and mutation results are recorded in `tasks/A3-report.md`.

## F-118 Native sketch holes omit their sketch from dependency scheduling

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (one reference list).** A sketch hole reads its sketch through
  the reference list. Established by reading the 0.2 sources.
- **Source:** `qymcad-core/src/feature/kind.rs:940` groups Hole with src-only modifiers in `FeatureKind::inputs`; the nonzero `Hole.sketch` is omitted. `model/regen/run.rs:28–52` derives dirty propagation and sketch-support ordering from those inputs. `model/timeline/state.rs:8–14` dirties only the sketch. Native `remap_ids` also omits `Hole.sketch` in its src/body-only arm (`feature/kind.rs:1137–1144`); component cloning remains outside this stage's scope.
- **Probe evidence:** retained stage-0 `research-medA/point-hole/probe.rs` and stage-A4 `crates/engine/tests/it/native_hole_sketch.rs` use actual saved `.qcad` B-reps and the native app global/SetDriver paths from `tests/common/mod.rs`, without engine propagation or repair. Unguarded global pitch 8→12 moves the point to x12 but leaves its bore wall at x8; unguarded named SetDriver 8→15 likewise leaves the wall at x8. Persisted `feat_dims[hole]["sketch_dep_..."]` expressions containing the coordinate expression and driver name respectively move the same walls to x12/x15. Both cases retain the independent analytic volume `12000−40π`, so volume/bbox cannot detect the stale placement. Native marking examines every `feat_dims` value (`model/params.rs:309–324`), including reserved keys.
- **Observed bridge limit:** an unnamed literal coordinate edit 8→13 followed by native solve/mark and dirty regeneration leaves the guarded bore at x8 (`RAW_UNNAMED_LITERAL`, no hole rebuilt). Structural app edits to points, constraints, formulas or driver names cannot reconcile server-created metadata. Reopen/rebuild through this engine repairs the recipe/cache; this is not full in-app associativity.
- **Observed ordering limit:** a datum-supported marker with guarded plane expression `height` has no native structural edge to that datum. The initial parallel wave can capture unresolved plane z0 rather than z10 and remove no material. After explicitly settling that fixture, save/load then native height10→11 updates the plane to z11 but leaves the blind-hole volume at `12000−16π = 11949.734517542562`; the independent target is `12000−12π = 11962.300888156922`. Re-dirtying gives native wave `[plane10,hole9]` together. Reserved expression reads schedule a rebuild but cannot order its preparation after a datum. Log: `tasks/A4-logs/native-probe.log`; initial independent expectation failure retained in `native-probe-datum-first-failure.log`.
- **Native operand limit (source and probe):** `add_hole_from_sketch` stores only sketch/flip (`model/timeline/add_ops.rs:556–570`); `prep_hole` enumerates every current isolated point (`model/regen/prep_bodies.rs:300–313`). There is no subset field. The probe confirms all isolated IDs are returned, including an off-stock marker. The server must refuse a proper `points` subset rather than silently drilling additional sites.
- **Server policy:** ADR 0034 defines persisted coordinate/global/named dependency reads plus the engine structural closure. Engine open refuses a marker sketch reordered after its hole; metadata cannot repair a forward recipe dependency. A native named depth edit persists an explicit `depth` entry while leaving server metadata alone (`model/params.rs:203`); engine reconciliation drops `sketch_through` on that explicit-depth signal, retaining the app's blind recipe (`hole_sketch_review::named_depth_edit_in_saved_app_converts_through_to_blind_on_engine_open`). Parameterized or named datum ancestors, projected sketches and independent hosted faces anywhere in the marker’s transitive sketch source graph are refused because metadata cannot establish native ordering; fixed settled datum frames and a face on the stock's own upstream lineage remain eligible. Coverage P8 stays partial with unnamed/structural app-edit and native operand/support limits explicit.

- **R1 named-source closure and numeric inputs (observed):** native deletion reachability omits names read by coordinate constraints and persisted bridge expressions. The engine resolves these reads through global aliases/named dimensions to their owning nodes, normalizes sketch-item owners to sketches and includes plain Point sketches without holes. Non-cascade deletion identifies dependents; cascade removes them under existing history/undo. Sketch-hole diameter/depth/dia2/depth2 now use canonical full-precision decimal formulas through the native formula door, accepting scientific numeric strings consistently with A1–A3. Evidence: `golden_medium_r1`, `dependencies::hole_tests::persisted_coordinate_reads_resolve_aliases_and_native_dimension_owners`, immediate (no helper rebuild) archive checks in `golden_hole_sketch`, and `tasks/R1-report.md`.

- **R2 expression closure and transitive support (observed):** scanning only `sketch_dep_*` missed ordinary feature formulas: deleting an independent Move’s named dx left another Move or extrusion with a dead expression and cached geometry. Shared closure now scans every feature-dimension expression, retaining the existing sketch constraint/item traversal, named owner normalization and global-alias resolution. Non-cascade deletion names those consumers; cascade removes them, and undo restores exact archives. Global aliases remain outside timeline cascade and still need separate cleanup. A named reference measurement of a projected edge also bypassed the marker-only support check: the reviewer’s native width40→60 edit updated measured_w to60 but left marker/bore X10 instead of15. The engine now checks bounded support for every sketch reached by `sketch_sources`, deterministically naming the unsupported source, both at creation and in evaluated edit/open/rebuild guards. Evidence: ported native fixture and immediate archive tests in `golden_medium_r2`, `dependencies::hole_tests::every_feature_formula_key_resolves_named_owners_without_owning_globals`, `hole_sketch::r2_tests::evaluated_rebuild_refuses_transitive_projected_named_source`, copied reviewer evidence `tasks/R2-logs/reviewer-confirm-projected-source.log`, and `tasks/R2-report.md`.

- **R3 sketch-array reference ordering limit (historical; R5 supersedes the heuristic):** the native app solves sketches in array order. A world-plane reference-source sketch appearing after the marker can therefore update `measured_w` from40 to60 while leaving marker and bore at X10 rather than15, even when both sketches precede the hole in the timeline and neither has projections or datum support. Swapping only the sketches' array order yields bore X14.999999934 instead of X9.999999999999995. Evidence: independent review `review-medA-r3/REVIEW.md`, `probes/order/src/lib.rs` and `probes/resume-order.log`; ported refusal/control and mutation results: `tasks/R3-report.md`. R3 enforced an earlier-source array-index heuristic. R5 removes it: references are refused in every source, while driving values are evaluated before sketch solves (see below).

- **R4 same-sketch reference order (historical; R5 extends the refusal to every source):** the same marker sketch is exempt from the earlier-sketch rule only for driving dimensions/named coordinates. A reference measurement is refreshed after its coordinate expressions even within that sketch: the reviewer saved-app w40→60 path left Point/bore X10 while measured_w became60 (expected X15). The guard now retains exact names while traversing global aliases and named driver formulas, refusing any marker expression reading its own non-driving measurement. Creation, coordinate/alias edits and evaluated open/rebuild refuse atomically, naming the measurement and saying it is solved after the marker's coordinates. Ordinary same-sketch driving dimensions/named Point coordinates remain eligible. Evidence: `golden_medium_r4`, saved `r4-same-sketch-reference.qcad`, `session::r4_tests` and `tasks/R4-report.md`.

- **R5 reference-free source rule (observed):** both reviewer a4 cases satisfy the former earlier-source heuristic yet leave the bore X10 instead of X15. One earlier source reads its own width reference through a named Point; the other reads a measurement in an intermediate sketch. The complete transitive named-expression source graph must now contain **no reference measurement at all**. Shared name traversal retains aliases, named Point formulas and native named dimension targets across every reached sketch, including the marker. Creation, edits and evaluated open/rebuild refuse atomically, naming the measurement. The scope-independent rule also runs at common finish_sketch_edit: direct typed geometry calls cannot bypass it by omitting the outer rebuild wrapper (R5-logs/direct-edit-red.log). Unread references, driving dimensions and global parameters remain allowed. The native driving graph is evaluated by `work_out_names` (`model/formulas.rs:318–355`) and imposed on every sketch by `eval_parameters` (`params.rs:360–395`) before solving; no sketch-array rule is needed for driving sources. Fresh saved native global w40→60 controls, including the named driving Point source, place the persistent bore at X15 with source before **and after** marker. R3's earlier-X15 control now names the real driving width instead of a reference. Evidence: both ported a4 tests, named-driving-Point/alias/sketch-edit/open/rebuild refusals, immediate archives and native-order controls in `golden_medium_r5`, `session_r5_tests`, and `tasks/R5-report.md`.

- **R5 geometric item names (observed):** reference classification also covers names addressed through `DimTarget::Feature` to sketch-point item handles: native `model/item_values.rs:1–5,25–65,105–134` reads ellipse axes/turn and polygon sides/turn from current geometry when their own native formula is absent. They are measurements despite having no `Constraint::is_driven` flag. The guard generically recognizes any valid point-backed numeric item key with no nonempty own formula; aliases and transitive sources use the same graph. Pattern/text fields remain stored driving values. Explicit item formulas are imposed before solving by `eval_parameters`, and remain allowed. Final audit ported native named ellipse width creation/edit/open regressions: all three were runtime red before the extension, then refuse atomically. Ellipse w/h/turn all refuse; an explicit w formula retains native saved bore X16 at w60. Evidence: `R5-logs/item-reference-red.log`, `item-reference-fix.log`, `golden_medium_r5::point_backed_item_*`, driving-item control and `tasks/R5-report.md`.

- **R5 complete native numeric-source audit (observed):** classification follows every fallback of `Project::kept_number` (`params.rs:80–92`) and `item_value`, rather than assuming Feature targets are drivers. Besides sketch references and geometric item values, bound `DatumPoint` coordinates (`PointDef::AtVertex`, `model.rs:385–403`, `regen/refs.rs:237–240`) and unspecified joint angle/offset/offset2 (`feature/mates.rs:450–466`, `asm/bridge.rs:763–790`) are solver readings. Feature names with their own nonempty formula read that formula instead of the fallback (`params.rs:28–31`), so its transitive reads determine eligibility. Manual datum coordinates, joint drive specifications, ordinary stored timeline fields, plane definition fields, relation ratios, connector local offsets, joint limits, pattern/text fields stay driving. Derived datum axes expose no numeric kept_number slots (`item_values.rs:83–88`). The guard uses these native definition/drive flags; there is no sketch-position heuristic. Bound-datum saved create/edit/open and joint-reading static-source tests were runtime red before the extension; manual-datum, explicit joint drives and formula-backed names stay allowed. Source audit and final red/restored evidence: `R5-logs/reference-classification-premise.md`, `datum-reference-red.log`, `joint-reference-red.log`, `all-native-values-fixed.log`, and `tasks/R5-report.md`. Assembly modelling/scheduling remains outside this stage; the joint test verifies source classification without solving an assembly.

## F-119 Native sketch-hole aggregate success does not establish every bore site

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** The 0.2 app accepts silently a parameter edit
  that takes a hole-sketch point off the body (the bore stands in the air, no warning); the server refuses the edit
  again. Test: `hole_sketch::hole_sketch_missing_site_and_batch_failure_restore_exact_archive`.
- **Source:** `model/regen/prep_bodies.rs:308–313` passes every point ID as a site; `qymcad-kernel/src/kernel.rs:796–803` fuses the tools and performs one cut. Bore walls receive `GeoName{feature:hole, role:Hole, src:point_id}` (`qymcad-kernel/src/ops/holes.rs:9–12`); drill-tip/recess names use feature-wide `HoleTool` roles (`:15–17`), so recess names do not independently identify a site. The public reverse lookup is `NameTable::get` (`qymcad-core/src/names.rs:403`).
- **Probe evidence:** `native_hole_sketch::raw_partial_cut_succeeds_without_every_requested_site` drills Ø4 through a 40×30×10 box at one inside point and one x80 point. Native errors are empty and the volume is exactly `12000−40π`, yet the outside point has no nonzero-area bore face. `raw_partial_cut_also_ignores_site_over_existing_void` adds two sites to stock already containing one hole: one fresh site cuts, the site over the existing void does not; native errors remain empty and volume is `12000−80π`. The fresh site has its own Hole face, the void site does not. Run output: `tasks/A4-logs/native-probe.log`.
- **Server policy:** accept each requested site only when a positive finite-area face reverses through `p.names.get(face_id)` to that hole and point with role Hole. A missing site refuses the entire edit atomically and identifies its point ID; aggregate removed volume or a successful native report alone is insufficient. Through remains a fixed 10000 mm recipe (F-037), guarded by the full directed span from the marker plane over all eight current-source bbox corners, including air before the stock. These are server guards, not native through-all or upstream per-site acceptance.

## F-120 Native feature scope can precede refreshed named reference measurements

- **Version:** v0.1.1-dev.20261026, f25f27d.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (rebuild is by recipe key).** Established by reading the 0.2
  sources.
- **Source:** `qymcad-core/src/model/regen/run.rs:193` snapshots feature-expression scope before projected geometry refresh updates named reference measurements. A feature rebuilt during that pass can consume the previous value and finish with an empty native error report. Another dirty mark is needed to rebuild that consumer against the refreshed scope; the inherited height behavior and newly exposed Move/down/tilt/chamfer formulas share this scheduler limit.
- **Observed evidence:** independent review `review-medA-r3/REVIEW.md` and retained `probes/move`, `probes/a1a2`, `probes/resume-move.log` and `probes/resume-a1a2-all.log` record width40→60 and `measured_w`40→60 with stale Move dx=`measured_w/4` (xmin105 instead of110), extrude down=`measured_w/10` (4 instead of6; V660 instead of780) and Tilt X=`measured_w/2` (20° instead of30°). An ordinary extrusion-height control reproduces the inherited defect. Pending native archives can also make evaluated down10→−10, Tilt X320→480° and chamfer angle20→100° during open while the old pre-regeneration guard passes. Engine regression, exact rollback and mutation results: `tasks/R3-report.md`.
- **Server policy:** compare evaluated scopes across regeneration and repeat every timeline node whose expressions read changed named values, using the shared expression-source/dependency closure; repeat consumers and their dependents until stable, with a four-pass bound. Non-convergence is a rebuild error. Recheck centralized evaluated guards against the settled post-regeneration scope in open, standalone rebuild, edits and `with_rebuild_copies`, after the last pass has no changed named values; do not reject a transient mixed scope between passes; guard/non-convergence refusals preserve exact pre-edit recipe, B-reps and diagnostics without an extra rebuild. Do not refuse general reference-measurement formulas: the engine settles them on edits/rebuild/reopen. Open also dirties the named dependency closure because an app-saved clean timeline may already contain stale feature caches (`session::r3_tests::reopen_repairs_clean_native_cache_after_reference_refresh`). The native app scheduler remains unchanged and may need a second regeneration; sketch-hole support retains its separate bounded scheduling contract (F-118, ADR 0034).

- **R4 settled-domain evidence:** an acyclic two-reference chain with down=`second_w-first_w+5` temporarily has first_w60/second_w40 (down−15), then both60 (down5). Intermediate validation falsely refused it. `golden_medium_r4::transient_guard_before_reference_settling` ports the native three-pass control and now verifies engine success, both references60 and back cap z=−5; the final-scope R3 down/tilt/chamfer refusals and non-convergence rollback remain enforced. Array limits join the same settled guard (F-033). Failing-first and mutation evidence: `tasks/R4-report.md`.

- **R5 settled open/rebuild entry (observed):** a clean native save with first_w60/second_w40 and down=`second_w-first_w+5` is a valid intermediate scope. Entry-time evaluated guards formerly refused down−15 before reaching the R4 settle loop. Open and standalone rebuild now keep only scope-independent support/edge prechecks before regeneration and validate domains on the stable scope; open's fixed-text comparison also follows settling. The ported native save/load plus independent three-pass control and standalone fixture settle both references60 and back cap z−5. R1's negative-Point archive and R3's final invalid down/tilt/chamfer archives still refuse without rewriting; standalone refusals preserve immediate recipe/B-rep archives. Evidence: `golden_medium_r5::open_settles_valid_mixed_scope_saved_by_native`, `session_r5_tests`, prior R1/R3 suites and `tasks/R5-report.md`.

## F-121 Native sketch transforms are one-shot curve edits

- **Version:** v0.1.1-dev.20261026
- **On v0.2.0-dev.20261211:** **property, unchanged.** Sketch transforms are one-shot; a copy keeps its formulas.
  Test: `golden_stage3_rest_transform::move_copy_rotate_match_hand_coordinates_and_extrude_area`.
- **What:** `Project::move_entities`, `copy_entities` and `rotate_entities` accept sketch curve ids and evaluated `f64` placement values. Copy returns new entity ids and copies internal relations without linking to the source. Copied internal dimensions keep their formulas, so a copy of a rectangle sized by `w` follows later `w` edits in the app and in the engine alike (GUI check medB 2026-10-31: both rectangles show `Size = w`; engine app-path emulation and param_set agree). Whole native figures are carried as figures.
- **Evidence:** source: `.upstream/qymcad-f25f27d/crates/qymcad-core/src/model/sketch/edit.rs:412-459`, `.upstream/qymcad-f25f27d/crates/qymcad-core/src/model/sketch_ops.rs:47-57`; observed: `tasks/research-medB/src/main.rs` calls all three APIs and receives a distinct copy id; test: `crates/mcp/tests/it/sketch_edits_2.rs::sketch_transform_move_copy_rotate_is_one_shot_batchable_and_undoable`.
- **How we handle it:** the engine evaluates values once, refuses empty or foreign curve-id lists, and runs the calls through the existing atomic sketch edit/rebuild transaction. Text is not accepted because the public calls require curve entity ids.

## F-122 Native sketch patterns retain source linkage and use a sector-specific circular step

- **Version:** v0.1.1-dev.20261026
- **On v0.2.0-dev.20261211:** **property, unchanged.** A pattern keeps its link to the source; the circular step of a
  sketch pattern is total/max(count,2), the last copy a step before the end (90 degrees over 3: 0, 30, 60). A body
  array is different, see F-027. Test: `golden_stage3_params::circular_pattern_uses_full_and_sector_steps`.
- **What:** `Project::add_pattern` and `update_pattern` store source curves and recreate native instance entities. Pattern item formulas use exactly `count`, `dx`, `dy`, `count2`, `dx2`, `dy2`, `angle`. Full circles step by `total/count`; sectors step by `total/max(count,2)`.
- **Evidence:** source: `.upstream/qymcad-f25f27d/crates/qymcad-core/src/model/sketch/edit.rs:644-668`, `model/sketch_ops.rs:89-123`, `model/item_values.rs:9-10`; verified: `tasks/research-medB.md` S9 native probe.
- **How we handle it:** `sketch_pattern` preserves source ids, writes formulas through `write_feat_formula`, reports replaced instances, and documents/refuses instance edits. The server applies the F-033 1000-copy strict integral policy before native work and during settled rebuild checks.
- **Whole-figure copy membership (source, F5):** native `dup_entities_unbuilt` expands a whole rectangle's four selected sides with its construction diagonals and centre before copying. Returned curve ids follow the sketch entity-table order, including the two diagonals, rather than just the four stored source ids (`model/sketch/edit.rs:526-579`; `model/sketch/copies.rs:14-17`). `copy_sketch_geometry(...).entities` exposes that same expanded curve order without allocating copies (`edit.rs:584-598`). Thus a curve-selected rectangle contributes six instance entities per copy. F5 rectangle/grid/circular and disconnected-source tests verify every returned curve point against the transformed expanded source.

## F-123 Native app pattern edits leave profile consumers stale

- **Version:** v0.1.1-dev.20261026
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (the server rebinds).** Live in the app, and wider than the
  count: see F-207. The server takes each profile up again by instance, in the same call and undo step. Test:
  `findings_sketch::f123_a_count_edit_leaves_the_extrusion_with_the_source_and_says_so`,
  `round_c::c1_a_count_edit_follows_the_pattern_up_and_down`.
- **What:** A native app-style parameter edit regenerates the linked sketch instances, but an extrusion storing contour ids is not rebound. After a 3-copy 10×6 rectangle pattern extruded to h=5, editing `s:15→20` or `n:3→4` leaves the body at `1×60×5` while the sketch contains all moved/new copies.
- **Evidence:** test: `crates/engine/tests/it/golden_sketch_pattern.rs::app_path_formula_edit_moves_instances_by_hand_values`; source: `.upstream/qymcad-f25f27d/crates/qymcad-core/src/model/sketch/edit.rs:656-668` deletes/recreates instances, `.upstream/qymcad-f25f27d/crates/qymcad-core/src/model/sketch/solve.rs:487-490` replaces contour ids, and `.upstream/qymcad-f25f27d/crates/qymcad-core/src/model/sketch/profiles.rs:223-243` resolves stored profile ids without re-selection.
- **How we handle it:** the engine rebinds implicit consumers to all current root contours and explicit consumers through native contour boundary provenance; a missing explicit contour refuses atomically. The faithful app emulation remains unchanged and records the stale source-only volume.
- **GUI check medB (2026-10-31):** `pattern_extrude.qcad` (explicit picks of 3 pattern contours, extruded 4) edited n 3 -> 5 in QymCAD.app: sketch shows 5 squares, the solid keeps only the source block (one 400 mm3 block, no error mark); engine app-path emulation reproduces 400, engine param_set gives 2000. Native empty `profiles` means the first contour only (`qymcad-core/src/model/sketch/profiles.rs:222`), so the file cannot ask the app for "all contours"; this stays an upstream app limitation.

## F-124 Native drawing import reports and curve semantics

- **Version:** v0.1.1-dev.20261026
- **On v0.2.0-dev.20261211:** **property, unchanged.** DXF `$INSUNITS` is not read (millimetres); SVG text is dropped
  silently; a drawing may be laid on a planar face (the server allows it). A DXF or SVG import always asks the plane.
  Test: `golden_stage3_project::dxf_import_preserves_circle_reports_text_and_extrudes`.
- **What:** `qymcad_io::import_dxf` preserves native DXF lines, arcs and circles as `ProfEdge` values and reports unsupported/invalid/redrawn entity kinds. `qymcad_io::import_svg` converts SVG paths/circles to line/spline curves, applies 25.4/96 mm per px, and flips SVG Y to CAD-up. `Project::import_sketch` welds shared endpoints and creates an owned editable sketch node; `add_contours` does not provide that ownership path.
- **Evidence:** pinned source `.upstream/qymcad-f25f27d/crates/qymcad-io/src/dxf_import.rs:157-240`, `svg_import.rs:204-285`, `qymcad-core/src/model/sketch/entities.rs:1246-1309`; tests `crates/engine/tests/it/golden_sketch_import.rs::dxf_import_preserves_circle_reports_text_and_extrudes` and `::scale_is_evaluated_once_and_svg_flips_y_and_uses_px_units`.
- **How we handle it:** `sketch_import` parses before mutation, applies one evaluated finite-positive scale to returned curves, calls `Project::import_sketch` atomically, preserves native skipped/invalid/redrawn tuples, refuses empty imports, and reports the unit rule. Imported geometry has no formula driver.

## F-125 Native RemoveFace accepts a partial face set of a hole and rebuilds a different shape

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** The wall of a second face hole is one face. Test:
  `findings_recheck::f125_second_hole_wall_faces_and_partial_remove_face`.
- **What:** a cylindrical hole wall may be split by its seam into two cylinder faces (observed for a face hole on a body that already had another hole; a sibling hole of the same size was one face). `add_remove_face` with one half of the wall plus the blind bottom does not refuse: it rebuilds exactly like removing the bottom alone — the blind hole becomes a through hole (40x40x20 box with three Ø10 depth-8 holes: 29172.57 mm3 instead of the healed 30743.36). Only the full set (both wall halves + bottom) heals the hole.
- **Server policy:** no automatic completion of a face set; the result reports volume and face count so the caller can check it, and the docs tell callers to select every face of the detail (a description such as the feature's faces, or all cylinder faces of the hole), as the app's help does.
- **Evidence:** test: `golden_remove_face::remove_face_repick_replaces_the_whole_set_and_undo_restores_it` (asserts two wall halves and the healed value); observed: probe during C1 acceptance (fresh remove_face of half wall + bottom → 29172.566611769176, no error).

## F-126 Native mesh readers follow paths inside the file and inflate ZIP parts without a limit

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (own side-file reader).** The server uses its own reader
  for the files beside a mesh: a regular file straight in the mesh folder, 16 MiB at most; round D2 narrows it to
  `.mtl` beside an OBJ and `.bin` beside a glTF (the app embedded any file an OBJ `mtllib` named, observed with a text
  file; the app's own reader follows links and subfolders, read in code, not probed). Test:
  `golden_stage6c_mesh::mesh_refusals_change_neither_the_document_nor_its_history`,
  `round_d2::d2_8_only_the_mesh_s_own_side_files_are_embedded_and_they_are_listed`.
- **What:** `qymcad_io::import_gltf` reads every non-`data:` buffer `uri` as `dir.join(uri)`: an absolute path or `../` reads any file the process can open, outside the mesh's folder and outside any root. `import_obj` reads every `mtllib` the same way (`/dev/zero` never ends), after joining backslash-continued lines and cutting `#` comments, so a check must parse the line exactly as the reader does (`mtllib \` + newline + `/dev/zero` opens `/dev/zero`; without the check the test process was killed for memory). `import_3mf` and zipped `import_amf` `read_to_string` ZIP entries; the zip reader does not stop at the declared size, so a directory that declares 100 bytes inflates 64 MiB + 1 before the reader fails.
- **Server policy:** `import_mesh` checks secondary files (one name in the mesh's folder, no symlink, regular file, read once and counted toward the 16 MiB input cap; a missing OBJ material library is skipped as the reader does; URIs of every GLB JSON chunk, since the reader keeps the last one), inflates and counts ZIP containers itself (64 MiB), and runs the reader on a private copy of the checked bytes.
- **Evidence:** test: `mesh_import_secondary` (3 tests); observed: with the check disabled, a `.gltf` whose buffer is `../outside.bin` imported that file's triangle, and a lying AMF failed only after full inflation (`io-amf-not-amf`).


## F-127 Native mesh recognition accepts a body that is already a B-rep

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **not rechecked (the server refuses first).** The server refuses a body that is already
  a B-rep; the app's own reaction was not probed.
- **What:** `Project::add_mesh_recognised` on an extruded B-rep body (not a mesh piece) does not refuse: it rebuilds without errors and adds a second "Recognised body" (10x10x10 extrusion → a new 6-face solid of 1000 mm3 beside the original). The app's Recognise command only offers whole mesh bodies (`qymcad-part/src/start.rs`), so the guard lives in the UI, not in the model API.
- **Server policy:** `recognise` refuses any body that is not mesh-born ("body N is already a B-rep") before the native call; a consumed mesh is refused the same way.
- **Evidence:** test: `mesh_import::recognition_refusals_are_atomic_and_undo_restores_mesh` (asserts the refusal text and archive equality); observed: with the refusal disabled during C3 acceptance the call returned Ok with `faces: 6, solids: 1, volume: 999.9999999999998` and two bodies in the rebuild.


## F-128 Suppressing a move of a mesh body fails with "source body not built"

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** A Move of a mesh body does not build on 0.2
  ("A body this operation needs is not built"). The server refuses `move` of a mesh body ("not available in QymCAD
  0.2"): recognise the mesh first. Test:
  `golden_stage6c_mesh::recognition_refusals_change_neither_the_document_nor_its_history`.
- **What:** a `Move` of a mesh-born body rebuilds through the mesh branch of `prep_move` (`qymcad-core/src/model/regen/prep_ops.rs`), which moves the mesh in the document because the kernel holds no B-rep for it. A suppressed modifier instead passes its source through with `kernel.transform_body(body, src, PLACE_IDENTITY)` (`regen/run.rs`, suppressed branch), which bypasses that branch, finds no kernel shape and fails with `SourceBodyNotBuilt`; the stale moved mesh stays in view beside the source. Reproducible in the app alone: import a mesh, move it, suppress the move.
- **Server policy:** `feature_suppress` refuses a mesh-born Move before mutation (ADR 0046). An unsuppressed move of a mesh rebuilds correctly, also after save/open.
- **Evidence:** observed in QymCAD.app on `tmp/gui-check-medC/recognised_moved.qcad` (status "Не построено операций: 1. Первая, cube.Перенос: Тело-источник не построено"); the code path read in upstream f25f27d.


## F-129 The app's Recognise takes only a mesh body made directly by the import

- **Version:** v0.1.1-dev.20261026.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (moved meshes do not build).** A moved mesh body does not build
  on 0.2 (F-128), so the case does not arise.
- **What:** the Recognise command accepts a click only on a body that is the `body` of a `FeatureKind::MeshPiece` (`qymcad-part/src/aims.rs`); a mesh that was moved is refused with "this tool works with a mesh", although the model (`mesh_born`) and the native recognition accept it and rebuild it correctly.
- **Server policy:** `recognise` accepts any mesh-born body, as the model does; the result after a move was checked through the engine (6 faces, 1000 mm3, bbox X 20..30, same after save/open) and opens in the app without errors.
- **Evidence:** observed in QymCAD.app: `mesh_cube.qcad` (import + move) refused, `mesh_cube_plain.qcad` (import only) recognised as 6 planes; `recognised_moved.qcad` opens without errors.

## F-130 Native rename has three independent label stores and interprets localisation keys

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** A typed name is shown as typed, never looked up as a localisation key.
  A sketch and its timeline node have one name (renaming either renames both). A joint cannot be renamed on 0.2; the
  server refuses. Test: `e1_rename::e1_stdio_duplicates_localisation_and_ambiguous_target`.
- **What:** a feature rename calls `Project::rename_node(id, name)` and changes only `FeatureNode.name`, without a dirty mark; a missing node returns false. The app's sketch rename writes only `project.sketches[i].name`, even though the sketch timeline node shares its id. A body rename calls `Project::set_mesh_name(mesh_index(id), name)` and changes only `Body.name`; a missing index silently does nothing. These are separate serialized stores. The native setters accept duplicate, blank, whitespace-only, numeric and control-character labels. Tree UI commits trim and ignore blank input, while properties may store blank text; not every native accepted value is necessarily enterable through the single-line GUI field.
- **Localisation:** `qymcad_i18n::name` interprets recognised keys even when manually typed; there is no literal/manual-name marker. The probe stores `feat-name-shell` and displays `Shell`, while `Плита α # / :` remains literal. Rename does not change named-driver bindings, feature formulas or persistent topology references.
- **Evidence (source, relative to `.upstream/qymcad-f25f27d/`):** `crates/qymcad-core/src/model/timeline/nodes.rs:82-90`, `crates/qymcad-core/src/model/bodies.rs:181-213`; app paths `crates/qymcad/src/gui/panels_tree/rename.rs:16-64`, `crates/qymcad/src/gui/panels_tree/rows.rs:414-425`; localisation `crates/qymcad-i18n/src/lib.rs:316-347`.
- **Evidence (executed probe):** `tasks/research-medE/rename/src/main.rs` and `tasks/research-medE/rename/rustc-run.log` (`RENAME PROBE PASS`), with saved `renamed.qcad`, `duplicate.qcad` and `numeric.qcad`. The probe confirms separate stores, accepted pathological names and localisation, no new dirty flags, unchanged feature payloads/formulas/named-driver bindings/persistent-name table, duplicate persistence and id-first numeric-name ambiguity. Its 10×6×h fixture survives native save/load and app-path h=5→8 regeneration with no errors: expected volume 10 × 6 × 8 = 480 mm³ (within 1e-6); all three labels and persistent face ids survive in this fixture. A subsequent native Move inherits `Housing` and preserves that volume.
- **Server policy:** ADR 0042 chooses strict raw-control/numeric/blank refusals, explicit target kinds, duplicate reporting and a metadata-only history boundary. These safeguards are server decisions, not native validation guarantees.

## F-131 Native measurement uses support geometry, full circles and acute unsigned angles

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (ruler replaced in part).** Planes and lines still use their
  support geometry and opposite planes still read 0 degrees; the server names the kind. Circle pairs now read the gap
  between the rims (`circle_rims`) and cylinder pairs the gap between the walls (`cylinder_walls`), never negative;
  every pair of points, lines, circles, planes and cylinders has a value. Test:
  `golden_stage4b_pieces::measure_planes_cylinders_rims_and_points`.
- **What:** the app resolves 3D picks to the public `qymcad_core::measure::MeasureItem` and calls `measure_one` / `measure_pair`. Point/line and line/line distances use infinite support lines, point/plane and parallel-plane distances use infinite support planes, and point/cylinder uses the infinite cylindrical surface. Nonparallel planes return an angle without distance. A circular arc becomes its full underlying circle, ignoring the trimmed span for pair distances. Parallel circle pairs return Euclidean centre distance, ignoring radii. Parallel cylinder pairs return signed axis gap minus both radii; this is not a general wall minimum and can be negative even for nested cylinders.
- **Angles and invalid directions:** native angles use `acos(abs(dot(normalized_a, normalized_b)))`, folded to [0°, 90°]; opposite normals give 0°, not 180°. Line/plane angles are the complement of the direction/normal angle. Vectors shorter than 1e-12 normalize to zero; the executed zero-direction point/line probe returned distance 0 instead of refusing. Unsupported parallel primitive pairs fall through to Euclidean anchor distance: a circle centred at (10,0,0) in plane z=0 measured against that plane returns 10, although the circle lies in it. A result named “distance” is therefore insufficient to describe the native meaning.
- **Source evidence (relative to `.upstream/qymcad-f25f27d/`):** `crates/qymcad-core/src/measure.rs:14-40,55-70,95-109,116-202`; GUI `crates/qymcad/src/gui/measure3d.rs:69-140` maps circular edges to circles, other edges to endpoint chords, faces to cylinders or centroid/normal planes, and applies display placement. `crates/qymcad-ui-state/src/joints.rs:185-189` calls the public measure functions. The app tool is inspection only (`docs/help/en/general/11-measure.md:7-29`). GUI placement uses active-context coordinates; world coordinates are available through `Project::body_world_transform` in `crates/qymcad-core/src/model/components.rs:341-365`.
- **Executed probe evidence:** `tasks/research-medE/measure/main.rs` and `run.log`, ending `MEASURE PROBE PASSED`; command and provenance in `tasks/research-medE.md`, T8 §3. Independent controls: (0,0,0)→(3,4,0) gives sqrt(3²+4²)=5 and delta (3,4,0), reversed delta (−3,−4,0); x=100 on the support of segment x∈[0,1] gives 0 rather than endpoint minimum 100−1=99; perpendicular skew lines separated in z by 7 give 7 and 90°; anti-parallel planes z=0 and z=8 give 8 and 0°; point radial distance 10 from radius-4 cylinder gives |10−4|=6; circle radial difference 6−2=4 with axial offset 3 gives sqrt(4²+3²)=5; circle centres 10 apart with radii 2 and 3 give 10, not 10−2−3=5; cylinder axes 20 apart with radii 3 and 5 give 20−3−5=12; concentric cylinder radii 5 and 2 give 0−5−2=−7, not nested wall gap 5−2=3.
- **Persistence probe evidence:** the same retained program saves/opens a 20×10×h prism and measures support-plane gap h=5; engine h→8 and an independent saved-file native app-path parameter edit both give gap 8 and volume 20×10×8=1600 mm³ within 1e-6. A radius-4 cylinder gives native diameter 2×4=8 and circular edge length 2π×4; native app-path height 10→12 gives volume π×4²×12=192π and gap 12. Project serialization is unchanged by its clean-session topology/selection/measurement reads. These are headless app-path checks, not a manual GUI certification.
- **Native spline length evidence:** `crates/qymcad-kernel/src/occt_io.cpp:903-912` samples B-splines at `n=max(24,8*(NbKnots-1))` equal global parameter steps; this is a polyline approximation with no universal sagitta/error guarantee. `kernel.rs:372-418` supplies `MeshEdge.dir` as the midpoint polyline tangent. `golden_measure::closed_spline_single_has_perimeter_without_a_fake_chord_direction` independently evaluates the four-span periodic Hermite polynomial at k/32 and sums its chord lengths, allowing only f32 rounding. It reproduces the initial zero-chord refusal and verifies the length-only fix.
- **Server policy:** ADR 0043 validates finite, nondegenerate current geometry before native math, names the native distance semantics, uses world coordinates, and refuses fallback anchor distances, spline chords and fake curved-face planes in pairs. Arcs retain their full-circle pair meaning but single-edge length uses actual span through engine `edge_kind_length`. For spline length alone, a validated native midpoint tangent supplies the unused direction field of `measure_one`'s Line item, including closed splines with coincident endpoints; this never supplies a support line for pairs. The server adds no area/mass calculation, signed angles or general B-rep minimum-distance claim.

## F-132 Native visibility belongs to a body, colour belongs to its lineage

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (rule replaced).** Colour belongs to the Part
  (`Colours::parts`); both bodies of a Part show one colour. Names and visibility are kept per `BodyRef`. Test:
  `golden_stage4b_pieces::appearance_colours_the_part_hides_bodies_and_exports_colour`.
- **What (source):** the app body checkbox writes only `project.bodies[mesh_index(id)].visible`, outside geometry rebuilding. `set_mesh_color(index, rgb)` and `reset_mesh_color(index)` write/remove `part_colors[lineage_root(body.id)]`; `mesh_color(index)` reads that manual entry or the native palette. Both setters silently no-op on an invalid mesh index. Manual-map membership, rather than RGB inequality with the palette, distinguishes an override. Imported face/triangle colours can override body colour and must remain intact.
- **Persistence and downstream behavior (source):** bodies serialize their visibility flag and `document.ron` serializes `part_colors`. Updating existing geometry retains that body's visibility. A newly created downstream body defaults visible, even if its consumed source is hidden, while colour follows its consuming lineage. The app's `sketch_hidden: HashSet<Id>` is private GUI session state, absent from Project, Sketch and DocumentFile; the pinned format has no persisted sketch visibility. Suppression is a geometry/history operation, not a replacement.
- **Source evidence (relative to `.upstream/qymcad-f25f27d/`):** body checkbox `crates/qymcad/src/gui/panels_tree/rows.rs:644-650`; sketch checkbox `:394-412`, private app field `crates/qymcad/src/gui.rs:124-125,708`; body colour/Reset `crates/qymcad/src/gui/panel_bits.rs:404-423`; native colour methods `crates/qymcad-core/src/model/assembly/tree.rs:6-36`; lineage `model/timeline/nodes.rs:30-42`; body/default visibility and overrides `model.rs:29-42,201-219`; geometry replacement `model/features.rs:7-12`; persisted colour map `doc_file.rs:65-73,153,194`; Sketch fields `model/sketch_types.rs:13-98` and document representation `doc_file.rs:37-79`.
- **Executed probe evidence:** `tasks/research-medE/appearance/src/main.rs` and `rustc-run.log` ending `APPEARANCE PROBE PASS`; provenance and exact commands are in `tasks/research-medE.md`, T7 §3. A 10×20×h extrusion A=21 and Move +5X B=22 store RGB `[17,34,51]` under root A, hide B and retain both through save/load. Native app-path h=4→7 regeneration reports no errors, volume 10 × 20 × 7 = 1400 mm³, B still hidden and the same RGB. New downstream Move=23 is visible while B stays hidden and inherits `[17,34,51]`. Reset removes root A's map entry; native palette fallback for that moved-body index is `[150,170,190]`. The probe also verifies strict `[u8;3]` decoding refuses −1, 256 and 1.5, and an invalid setter index leaves the map identical. The same probe serializes Project without a `sketch_hidden` field; the retained ZIP inspection confirms saved body/map fields. This executes native public APIs and app-path scheduling, not the GUI.
- **Historical pre-E4 output behavior (source and executed probe):** the then-current server flat export path was colourless and selected current result bodies without checking `visible`; render shared that selection. The retained probe exports hidden B through default and explicit 3MF/GLB/STEP selection. `appearance/inspect_exports.py` and `exports-inspect.log` independently find no body colour in those engine exports. The app public tree writers carry RGB, but the GUI supplies its own visible-body predicate; an explicit tree callback accepting hidden B is not evidence of GUI export including hidden bodies. See engine `export.rs` header and `output_bodies`, native GUI `file_doors.rs:291-322`, `io_jobs.rs:1013-1022`, and T7 §1–3 for full source paths.
- **Server policy:** ADR 0044 requires an explicit current body, strict byte RGB or native reset, prevalidated refusals and a metadata-only undo/batch boundary with no dirty mark or regeneration. Visibility scope is the selected body; colour scope is the native lineage. E3 preserved colourless render/export behavior for every current result, including hidden ones. ADR 0045 now carries colour into 3MF/GLB/STEP and adds `visible_only:false` as the compatible export/render default, with explicit filtering when true. Persisted sketch hiding remains unsupported by the pin. No GUI verification is claimed.
- **Native snapshot representation control:** `tasks/E3-logs/history-copy-probe.log` isolates an edit-free native B-rep restore through `begin_tool_edit`: the moved body's serialized representation changes on first restore; `history-copy-probe2.log` verifies a stable subsequent restore. Original handles retained by the existing boundary restore byte-exactly. `golden_appearance::history_copy_normalization_control_retains_exact_originals` compares live copies against an independent native restore; appearance success uses that same representation control, without rebuilding.


## F-133 Native tree writers carry manual, palette and imported colours; the app filters hidden bodies

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (rule replaced).** STEP carries the Part colour (`COLOUR_RGB`);
  an export writes the shown bodies. Established by reading the 0.2 sources. Test:
  `golden_stage4b_pieces::appearance_colours_the_part_hides_bodies_and_exports_colour`.
- **Native colour behavior (source):** `Project::export_node` puts `mesh_color(index)` on every accepted body node, so both manual RGB and palette fallback reach tree writers. Its `face_colors` comes from the body's lineage root. The comment at GUI `io_jobs.rs:733` claiming a palette part goes out without colour is stale: the actual node construction at core `assembly/tree.rs:404-407` supplies palette colour too. The app's mesh export maps each imported B-rep face's persistent id onto the fresh tessellation's triangle indices, falling back to body colour elsewhere (`io_jobs.rs:735-747,837-841`). Mesh-born bodies retain `tri_colors[lineage_root]` when its index array length equals the mesh triangle count, resolving palette indices to optional RGB (`:806-814`). Those arrays describe input triangle order; a caller dropping triangles must retain the matching colour entries.
- **Writer behavior (source):** `qymcad_io::export_3mf_tree` emits exact byte `#RRGGBB` basematerials, object `pid`/`pindex`, and per-triangle material overrides (`crates/qymcad-io/src/threemf.rs:313-327,371-385,420-430`). `export_glb_tree` splits triangles into primitives per optional colour and emits linear-light `baseColorFactor`, alpha 1 and `metallicFactor:0`; each sRGB byte b is first c=b/255, then c/12.92 for c≤0.04045, otherwise ((c+0.055)/1.055)^2.4 (`crates/qymcad-io/src/gltf.rs:376-403,437-491`). `qymcad_kernel::write_step_tree(nodes, &[(body_id,&Shape)], path)` forwards node body/face RGB normalized by 255 and placement arrays; only child occurrences use those placements in the native bridge, and the caller owns the kernel gate (`crates/qymcad-kernel/src/shape/exchange.rs:276-318`; F-069/F-073). The flat 3MF/GLB writers pass no material (`threemf.rs:293-301`, `gltf.rs:352-359`).
- **Placement behavior (source):** 3MF tree root build items contain only `objectid`; root body placement is not applied (`threemf.rs:340-344`). Child components carry their node transform (`:390-395`). GLB nodes do carry `place` (`gltf.rs:387-390`). STEP similarly applies `places` only in its child-occurrence loop: root nodes skip it (`crates/qymcad-kernel/src/occt_bridge.cpp:1753-1801`, especially `:1796`). Therefore all flat server root nodes use identity placement around world-coordinate geometry: transformed mesh for 3MF/GLB and an independently transformed named Shape for nonidentity STEP placement. The public `Kernel::transform_body` uses `Shape::transformed` (`crates/qymcad-kernel/src/kernel.rs:896-898`); the server copies named B-reps before acquiring the transformation/write gate because `session::copy_shapes` restores through a self-gating public door (F-073).
- **Native visibility behavior (source):** GUI `visible_export_bodies` excludes a body's own `visible:false`, consumed bodies and owners with a hidden component ancestor (`crates/qymcad/src/gui/file_doors.rs:291-322`). `tree_to_write` passes that selected membership into `Project::export_tree` (`gui/io_jobs.rs:1013-1022`); the lower writer/tree API does not independently impose body visibility. An explicit callback accepting a hidden body demonstrates writer capability, not GUI selection policy.
- **Retained executed research evidence:** `tasks/research-medE/appearance/src/main.rs:61-74`, `rustc-run.log` (`APPEARANCE PROBE PASS`), `inspect_exports.py` and `exports-inspect.log` (`INDEPENDENT EXPORT INSPECTION PASS`), with commands/provenance in `tasks/research-medE.md`, T7 §3. Independent parsing of public native tree exports finds 3MF `displaycolor="#112233"`; GLB factors from the hand transfer equation for bytes `[17,34,51]`, alpha 1 and metallic 0; STEP `COLOUR_RGB` channels within 1e-7 of `[17/255,34/255,51/255]`. The same historical probe finds no colour in the pre-E4 engine exports and confirms explicit tree membership can include hidden B. This was headless native execution and source-filter emulation, not a manual GUI check.
- **Server policy and acceptance:** ADR 0045 uses the native colour paths with flat per-body nodes, existing quality/weld/staging, aligned surviving triangle colours and opt-in `visible_only`. STL/OBJ remain colourless. `crates/engine/tests/it/golden_export_color.rs` and `crates/mcp/tests/it/e4_export_color.rs` define independent emitted-file, geometry, override, visibility-refusal and stdio acceptance; `tasks/E4-report.md` records executed results and production mutation evidence. The app's default visible-only policy does not change the server's default all-current-result membership. Native component naming is likewise not adopted: the server retains its previous flat generic 3MF/GLB labels and unlabelled STEP products to preserve import fallback behavior (ADR 0028/0042).


## F-134 Native suppression preserves modifier output identity; rollback and base suppression remove bodies

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (rule replaced).** Suppressing a cut that gave two pieces passes
  the source through whole, and switching it on gives both pieces back with the same ids and topology; body names and
  visibility are kept by `BodyRef`.
- **Suppression and dirtying (source):** `Project::set_feature_suppressed(ti, on)` writes `FeatureNode.suppressed`, marks the node and every later node dirty, and returns the requested boolean. An invalid index is not an error. Regeneration bypasses a suppressed single-source modifier by `kernel.transform_body(output, source, PLACE_IDENTITY)`, retaining its output body id. A suppressed SplitBody instead removes all pieces and restores the whole source. A suppressed base has no source to copy: its bodies and consumers enter the intentional unbuilt cascade, with no native error unless a failure rather than suppression caused the missing input.
- **Rollback and live cache (source):** the active prefix is `timeline[..rollback_place()]`. Regeneration removes each tail body's document record, faces and edges; native consumption respects the prefix. `set_rollback` normalizes a marker at or beyond timeline length to `None` and dirties the suffix from the earlier old/new position. App rebuild prunes live shapes absent from document bodies, except imported originals retained for cheap restore. Testkit regeneration does not perform that pruning, so a surviving kernel handle alone cannot establish active membership.
- **Source evidence (relative to `.upstream/qymcad-f25f27d/`):** `crates/qymcad-core/src/model/timeline/order.rs:10-21,88-105`; `model/regen/run.rs:277-341`; `model/regen/apply.rs:173-183`; `model/keys.rs:529-539`; `model/timeline/state.rs:181-223`; `crates/qymcad-ui-state/src/rebuild.rs:6-22`; `crates/qymcad-testkit/src/lib.rs:19-23`. The suppression flag is serialized with default false (`crates/qymcad-core/src/feature/kind.rs:18-32`); rollback is copied through the file representation (`doc_file.rs:119-120,176,217`).
- **Retained executed prefix/pass-through evidence:** `tasks/research-medE/history/src/main.rs:42-84` and `rustc-run-final.log`, ending `HISTORY PROBES PASS`. A centered 10 × 20 × 20 prism has analytic volume 4000 mm³ and initial bounds X=[−5,5], Y=[−10,10], Z=[0,20]. A +5X Move followed by +7Y gives [0,−3,0,10,17,20]; suppressing +5X retains the final output with [−5,−3,0,5,17,20], and enabling it restores placement. Suppressing the final Move retains native body id 23; the pre-E5 server incorrectly reports no result. Suppressing the base removes all derived bodies with `errors=[]`. Rolling back before the final Move removes body 23 and leaves body 22; the retained server STEP/3MF export checks assert ids `[22]`. Save/load preserves flags/marker; app-style h=20→30 scheduling gives the independent prism volume 10 × 20 × 30 = 6000 mm³. Bbox assertions allow 1e-6 mm, volume assertions 1e-5 mm³; the observed native bounds carry approximately 1e-7 mm padding.
- **Retained executed volume and lost-pick evidence:** `tasks/research-medE/history/src/supplement.rs:24-42` and `supplement.log`, ending `SUPPLEMENT PASS`. A radius-2 through cut through the same prism has analytic volume 4000 − π × 2² × 20 = 3748.6725877128165 mm³. Native observations are 3748.672587712816 before suppression, 3999.999999999999 when suppressed with no errors/warnings, and 3748.672587712816 after enabling. A downstream radius-0.5 fillet stores top cut-rim pick 1610612750 on feature 31 and builds successfully before the experiment. Suppressing the cut removes that rim and reports exactly `[(31, EdgesNotFound { asked: 1 })]`, while output body 31 still holds a pass-through solid of volume 3999.999999999999. The pick remains stored, `warnings={}`, `rebinds=[]`, and `placed_refs={}`. The retained failure archive is `cut-suppressed-fillet-error.qcad`. This is further evidence for F-008: shape existence does not override the native error. The baseline fillet's observed volume is not used as an independent expected value.
- **Probe provenance and limits:** exact offline rustc-driver commands, cached-source identity comparison against 171 pinned native Rust files and full outputs are retained in the two logs, with the execution record in `tasks/research-medE.md`, T6, and `tasks/research-medE/history.md`. The probes execute the native kernel and saved-file app parameter schedule, not manual GUI interaction. The supplemental authored-cube check also reproduces F-128 (`supplement.rs:43-49`); no mesh suppression workaround is established.
- **2026-11-03 native multi-piece observation (E-R2):** `tasks/E-review/history_probe.py multipiece` and `history-multipiece.log` suppress a centered 2 × 30 × 20 through cut in 10 × 20 × 20 stock. Before suppression the two pieces each have analytic volume (10 − 2) / 2 × 20 × 20 = 1600 mm³. Native suppression reports no errors but turns the primary into 4000 mm³ stock and keeps the stale secondary 1600 mm³ piece, overlapping it. The server therefore refuses target multi-output suppression and changes removing/recreating downstream multi-output pieces before mutation, including unsuppress (E-R2/E-R5); it does not repair native pieces.
- **Server policy:** ADR 0046 exposes explicit body-feature suppression, rejects mesh-born Moves before mutation and refuses every native rebuild error through exact `with_rebuild_copies` restoration. Active result selection requires prefix membership and an existing document body while retaining successful suppressed modifier outputs. Intentional unbuilt cascades are reported separately. These acceptance and transaction rules are server decisions, not native validation guarantees; ADR 0047 specifies the rollback tool.

## F-135 Native rollback clamps the prefix, inserts at the marker and persists in the archive

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (rule replaced).** The rollback marker is per Part and is not
  set on a sketch or datum; a node made under the marker goes in at it, sketches and datums included (0.1.1: in
  creation order). The server moves the marker of the active Part. Test:
  `e7_rollback::e7_stdio_cut_creation_inserts_and_remaps_tail`.
- **Marker semantics (source):** `Project::rollback` is an optional index into the complete timeline, including sketch and datum nodes. `set_rollback(n)` stores `None` for any `n >= timeline.len()` and marks the suffix dirty from `min(old_place, new_place)`. `rollback_place()` returns the active prefix length. App "Roll back to here" passes `Some(ti + 1)`, so the selected node remains active; clearing passes `None`.
- **Creation semantics (source):** native `push_timeline` inserts a new node at active marker `r` and advances it to `Some(r + 1)`. If the inserted node consumes source `src` and produces output `out`, the first later node with the same parent and `consumed_body() == Some(src)` is remapped to `out` and dirtied. With no active marker, native creation appends. This is a creation path; an existing-node edit such as Move accumulation does not invoke it.
- **Body/cache semantics (source):** regeneration drops tail body records, faces and edges. Native consumption/current-body lookup honors the active prefix. App `keep_live_shapes` removes live shapes absent from document bodies except imported originals retained for cheap restore; the headless testkit rebuild does not perform that cleanup itself. A retained live handle is therefore not proof that a body belongs to the active result (see F-134).
- **Persistence (source):** the defaulted native marker field is copied from Project into `DocumentFile.rollback` and back, including `Some(0)`. It is saved recipe state rather than a GUI-only insertion cursor.
- **Source evidence (relative to `.upstream/qymcad-f25f27d/`):** `crates/qymcad-core/src/model/timeline/order.rs:6-54`; `model/timeline/state.rs:181-223`; `model/regen/run.rs:277-282`; `model/keys.rs:529-539`; `doc_file.rs:119-120,176,217`; GUI context action `crates/qymcad/src/gui/panels_tree.rs:193-203`; app cache pruning `crates/qymcad-ui-state/src/rebuild.rs:6-22,79-87`; testkit entry `crates/qymcad-testkit/src/lib.rs:19-23`.
- **Retained executed evidence:** `tasks/research-medE/history/src/main.rs:42-65,79-84` and `rustc-run-final.log`, ending `HISTORY PROBES PASS`. A centered 10 × 20 × 20 prism, native +5X Move A=22, then +7Y Move B=23 has analytic bbox [0,−3,0,10,17,20] and volume 10 × 20 × 20 = 4000 mm³. Setting the marker before B removes B's document body and preserves A; save/load retains `Some(3)`. App-style h=30 scheduling retains the marker and checks volume 10 × 20 × 30 = 6000 mm³ and bbox [0,−10,0,10,10,30]. `set_rollback(Some(usize::MAX))` is asserted to normalize to `None`. Native insertion of +3X Move C=24 at timeline index 3 advances the marker to `Some(4)` and is asserted to remap B's inputs to `[24]`. Clearing the marker then checks bbox [3,−3,0,13,17,20]; saved-file app h=30 checks [3,−3,0,13,17,30] and volume 6000 mm³. STEP/3MF export of the rolled-back file reports only A (`[22]`). Expected geometry follows prism dimensions and summed translations; bbox tolerance is 1e-6 mm and volume tolerance 1e-5 mm³, accommodating the observed approximately 1e-7 native bbox padding.
- **Provenance and limits:** `tasks/research-medE.md`, T6, records the offline rustc-driver execution, source equality check against 171 pinned native Rust files, exact command and cached-link provenance retained in the log. The probe performs native kernel execution, explicit app-style cache pruning and saved-file parameter scheduling, not a manual GUI check. Its local result helper selects `Project::active_body`; the shared `common::gui_edit_param*` final-result selection does not filter rollback and must not establish prefix membership. ADR 0047's selector validation, exact atomic refusal, no-op history and batch/undo rules are server policy, requiring their own stage tests.

- **E7 acceptance evidence:** `crates/engine/tests/it/golden_rollback.rs::insert_cut_at_marker_remaps_m2_and_survives_app_edit` tests native insertion through the engine using a 2 × 2 through cut C after +5X Move M1, before +7Y Move M2. The support datum z=h and sketch advance the marker too; C becomes the last active node (6/7) and M2 consumes C before and after save/open and native app h=20→30 scheduling. Independent volumes are (10 × 20 − 2 × 2) × h = 3920 / 5880 mm³; exterior bbox is [0,−10,0,10,10,h] at C and [0,−3,0,10,17,h] after M2. `move_at_marker_reuses_m1_and_accumulates_per_adr0033` separately preserves existing-node accumulation; no new Move is invented for this fixture. Executed first-red, passing and production-mutation evidence is recorded in `tasks/E7-report.md` and `tasks/E7-logs/`.

## F-136 Native rollback/suppression discard per-body names and visibility; lineage colour survives

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** Body names and visibility survive rollback and suppression
  (`lost_body_metadata` is always `[]`). Test:
  `e8_fixes::e8_stdio_rollback_reports_lost_body_metadata_and_keeps_lineage_colour`.
- **Observed (E-R3):** `tasks/E-review/history_probe.py metadata` / `metadata suppress`, with retained `history-metadata.log` / `history-metadata-suppress.log`, name moved body 22 `custom-body`, hide it, and set lineage RGB `[12,34,56]`. Rolling back after stock and resuming, or suppressing stock and enabling, removes then recreates body 22: its name becomes `Body 1`, visibility true, while colour stays `[12,34,56]` with source `manual`. The 10 × 20 × 20 stock still has analytic volume 4000 mm³.
- **Source:** `model/regen/run.rs:277-341` calls `drop_body_from_view` for rollback tails and suppression cascades; `model/regen/apply.rs:173-183` cascades that removal via `model/keys.rs:529-539`; `model/features.rs:6-23` recreates it with a carried/generated name and visible true. Native `body_colors` belongs to the lineage map rather than the removed body record. Paths are relative to `.upstream/qymcad-f25f27d/crates/qymcad-core/src/`.
- **Server contract:** history rollback and feature suppression report `lost_body_metadata:[{body,body_name,visible}]` for removed records with non-default names or hidden visibility, otherwise `[]`. They retain native behavior and introduce no metadata persistence. E8 engine and real-stdio regressions verify exact loss reports and surviving colour; execution evidence belongs in `tasks/E8-report.md`.

## F-137 Native source-only sketch-pattern edits leave instances stale

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** A source-only parameter edit moves the copies and the body. Upstream
  #370 can be closed. Test: `golden_stage3_rest_patterns::a_source_only_parameter_moves_the_copies_and_the_body`.
- **Observed native control:** `tasks/research-medF/f5-native-app.log` records the native load, parameter
  evaluation, solve and regeneration schedule: margin 5→10 moves the hexagon source centre from (8,20) to
  (13,20), but its first linear instance remains (8,30), instead of (13,30). The expected x is
  margin + width/2 = 10 + 6/2; expected y is span/2 + pitch = 40/2 + (6+4). Native regeneration reports
  `errors=[]`. This is executed native app-path emulation, not a manual GUI observation.
- **Source:** relative to `.upstream/qymcad-f25f27d/`, `crates/qymcad-core/src/model/params.rs:348-362`
  imposes item formulas; `model/item_values.rs:144-158` only imposes changed stored numeric values, and
  `:193-198` updates a pattern when its numeric input changes. Source-only motion does not change those
  inputs. `model/sketch/edit.rs:647-668` stores actual copied entities and explicitly recreates them on
  update. `model/params.rs:424-427` solves without a general pattern refresh. The GUI parameter path
  `crates/qymcad/src/gui/panels_windows/params.rs:375-397` evaluates, solves and schedules regeneration;
  it does not recreate unchanged-value patterns after solving their source.
- **Scope:** this describes stale native instance geometry. F-123 remains the separate observation of stale
  downstream contour selections after native instance recreation. Loading corrected instances does not
  prevent the native source-only edit gap. Server settlement policy belongs to ADR 0036.

The same gap applies to a pattern whose source is a projection: the source moves during regeneration and the instances stay. The server settles and rebuilds again; the app does not [source read, not run in the app].
- **Owner's report (2026-11-05):** on the holder, `bed_frame_width` 40 and `phone_width` 20 typed in QymCAD.app show triangles of mixed sizes and overlaps (screenshot). The same values over MCP give 5 and 8 even triangles, volume 97318.853, on release .9 and on this branch. Replayed on the native app path (`gui_edit_param_model`, no server code, not the GUI itself): `bed_frame_width` 25→40 moves the truss source to (11.20, 8.51) while its first copy stays at (7.00, 67.54), the old width; `bed_frame_depth` 50→30 moves the leg hexagon source to (-8.03, 13.12) while its first copy stays at (-14.70, 40.77); volume 91567.291 against 89176.772 from the server. Native rebuild reports no errors. Both edits also change the pattern's step: native evaluation recreates the copies before the solve, so they get the new step from the old source (y 67.54 = 11.83 + 2 x 27.855; correct is x 11.20, y 64.22). Upstream: QymIs-Tech/QymCAD#370.

## F-138 Native sketch deletion leaves sketch-owned item formulas and names behind

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** Deleting a record takes the names of its values in the same edit. A
  parameter that read such a name would then be broken, so the server refuses `feature_delete` first ("named dimension
  ... is used by parameter ...; change those first"). Test:
  `f3_delete_metadata::f3_name_read_by_a_surviving_parameter_refuses_the_delete_until_the_reader_goes`.
- **Observed native control:** `tasks/research-medF/f3-rustc-app.log`: load a document with sketch 3 (hexagon
  + linear pattern 48 whose count is `repeat_count`) and its extrusion, run native
  `delete_sketch_with_dependents(3)`, `prune_dangling()`, `eval_parameters()` and dirty regeneration. Timeline
  and sketches become empty, `errors=[]`, but `feat_dims[48] = {"count": "repeat_count"}` survives and is saved.
  Executed native app-core emulation, not a manual GUI observation.
- **Source:** relative to `.upstream/qymcad-f25f27d/`, `crates/qymcad-core/src/model/sketch_types.rs:40-42`
  (patterns are sketch-owned records, not timeline nodes); `model/timeline/delete.rs:49-108` and
  `model/bodies.rs:21-34` remove the sketch and doomed bodies' formula maps only; `model/item_values.rs:129-154`
  skips formula entries whose owner is absent, so rebuild reports nothing; `doc_file.rs:105-112,170-173`
  serialises `named_dims`/`feat_dims` unfiltered. GUI path: `crates/qymcad/src/gui/commands.rs:193-202` →
  `qymcad-part/src/topology.rs:68-118`, no item-metadata cleanup.
- **How we handle it:** `feature_delete` captures ids owned by every deleted sketch (points, entities, patterns,
  texts) before native deletion and removes their `feat_dims` and any `named_dims` targeting them or a deleted
  node, inside the existing tool-edit snapshot. A name still read by a surviving parameter is kept (existing
  policy, `golden_medium_r1` named deletion: the user deletes the alias explicitly). No global sweep of old documents. Tests: `crates/mcp/tests/it/f3_delete_metadata.rs`.

## F-139 Native modelling context is the sketch's part, not the saved navigation context

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **not rechecked (needs a 0.1.1 file).** A 0.1.1 file saved with the root assembly active
  is needed.
- **Observed:** a file saved by QymCAD.app 0.1.1 with the root assembly active (`active_component: Some(1)`,
  part 2 holds all geometry) loads without errors. Native `add_sketch_node` records the current context as the
  sketch parent, so a sketch created while the assembly is active belongs to the assembly; native isolation then
  refuses any feature that combines it with a part body (`cross-component input`). Native `part_to_draw_in`
  creates a new part when the context is an assembly; it never reuses an existing part. Executed headlessly in
  `tasks/research-medF/f1-probe-final.log`; no manual GUI run.
- **Source:** relative to `.upstream/qymcad-f25f27d/`: `crates/qymcad-core/src/model/timeline/nodes.rs:149-157`
  (sketch parent = active context); `model/components.rs:17-27` (`part_to_draw_in`);
  `crates/qymcad-part/src/apply/solids.rs:420-459` (feature apply activates the sketch owner and takes
  `active_body(owner)`); `crates/qymcad/src/gui/no_assembly_sketch.rs:15-47` (assembly UI offers no sketch tool);
  `model/regen/apply.rs:193-208` (cross-component refusal).
- **How we handle it:** ADR 0048. The sole-part choice for a new sketch is server policy, not native behaviour.

## F-140 Recreating sketch-pattern instances releases projections of their edges

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** Live in the app: laying the copies again (cnt
  3 to 4) releases B's projection of copy 1 ("unknown"). The server refuses such an edit ("projected curves would lose
  the body edges they follow"), the document unchanged. Test:
  `findings_sketch::f140_a_count_edit_under_a_projection_of_a_copy`,
  `round_c::c1_a_count_edit_under_a_projection_of_a_copy_is_refused`.
- **Observed:** `update_pattern` deletes and recreates every instance (`model/sketch/edit.rs`). Edge names of a body
  built from those instances derive from the entity ids, so a projection of such an edge in a later sketch no longer
  resolves and native rebuilding releases it. The released curves stay as ordinary geometry at the old position, with
  no error: the edit succeeds and the downstream solid is wrong. Reproduced through the engine and over stdio in the
  package F review (`docs/reviews/medium-f.md`); not run in the app.
- **How we handle it:** instances that already equal the final source under an unchanged kind are not recreated, so
  an edit that does not move them keeps every projection. When an edit does recreate them, or otherwise drops a
  projection of a live body fed by a patterned sketch, it is refused atomically (ADR 0036 addendum). Projecting the
  pattern's source curves is not affected. Moving instances in place was rejected: they carry copied constraints and
  it would diverge from the native record.
- **Related case:** native reprojection replaces a projected spline whose shape changed with a new entity, while the
  pattern source keeps the old id, so the copies stay at the old shape. Reproduced in review F4; refused the same way.

## F-141 A reprojected spline whose shape changed leaves the downstream contour at the old shape

- **Version:** v0.1.1-dev.20261026 (pinned source f25f27d).
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** The single projection of a spline follows `v` 5 to 8 (200 +- 6 mm3 on
  the probe). Test: `golden_stage3_rest_projected::a_changed_projected_spline_source_moves_its_copies`.
- **Observed:** native reprojection replaces a changed projected spline with a new entity and keeps the replaced curve
  as ordinary geometry (`model/projection.rs::apply_curves`). An extrusion of the projected profile, with no pattern
  involved, keeps the old contour: the edit succeeds with no error, stock volume 125.001→200.002, downstream stays
  125.003 against 199.988 for a fresh model. Removing a pattern natively and retrying gives the same stale result, also
  after save and reopen. Reproduced through the engine in package F review 5 (`docs/reviews/medium-f.md`); not run in the app.
- **How we handle it:** with a pattern source the edit is refused and the message names the path that works: delete the
  projecting sketch with cascade, edit, build it again (F-140, tested). Without a pattern the behaviour is unchanged and
  not fixed: rebuild the projecting sketch after changing a projected spline.

## F-142 Native feature Up/Down uses insertion positions and adjacent chain rewriting

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (reorder is native).** `feature_reorder` runs on the 0.2 native
  reorder. Established by reading the 0.2 sources. Test:
  `t_reorder::t_stdio_batch_direction_prevalidation_and_later_failure_restore_all_bytes`.
- **Source:** relative to `.upstream/qymcad-f25f27d/`, GUI `crates/qymcad/src/gui/panels_tree/rows.rs:534-540,612-636` selects same-parent body neighbours; `gui/panels_tree.rs:205-214` calls Up `(selected,previous)` and Down `(next,selected)`. `crates/qymcad-core/src/model/timeline/order.rs:108-214` validates insertion positions, optionally rewrites an adjacent one-input/one-output body chain, and dirties every node. Native `(0,1)` can return true with unchanged order. It is not a semantic change flag.
- **Observed:** retained `tasks/research-medT/run-final.log`: 10×10×10 stock, d=2 through hole, two-copy X20 array changes from `2000−20π` to `2000−10π` after exchanging hole/array. Ids stay attached to operations; operands and later consumers follow the new chain. Both native successful branches dirty all rows. Invalid array-before-stock refuses. Independent consumed boolean tool moving among bases keeps `1000−250=750`; boolean before its tool refuses.
- **Rollback/suppression:** the same executed probe keeps numeric rollback `Some(2)`, changes its active result to `1000−10π`, and drops the tail body. A moved suppressed hole keeps its flag and yields 2000. Reorder itself does not set/clear rollback or suppression. Removal/recreation loses body metadata as separately observed in F-136.
- **Native omissions:** `model/keys.rs:457-499` checks body/sketch/datum refs but omits sketch-hole markers and projection sources; Hole.inputs contains only src. `tasks/research-medT/contracts.log` verifies native acceptance of hole-before-marker and refusal of adjacent Combine Cut/Add (each has body and sketch inputs). These supplemental cases are recipe-only probes, not successful geometry rebuilds. Chain rewriting does not rerun native order validity after remapping. It remaps body operands and Face sketch hosts, but not datum definitions or projection associations.
- **Persistence evidence:** `run-final.log` saves/loads reordered native nodes and independently forces a full rebuild to `2000−10π`; `app-path.log` loads/restores and follows native parameter scheduling w10→12 to `2400−10π`, errors empty. These are headless native probes, not visible-app or GUI undo verification. Native projection/pattern limitations remain F-137/F-140/F-141. Server acceptance policy is ADR 0050.

## F-143 Joint readings, specified drives and dragged values are distinct

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **property, unchanged (the server reads both).** A joint reading, a specified drive and
  a dragged value are still distinct; the server reads the drive and the measurement separately. Test:
  `golden_stage7_hinge::a_drawer_travels_along_its_reported_axis_and_a_formula_is_held_at_the_limit`, `h3_revolute`.
- **Source:** `crates/qymcad-core/src/feature/mates.rs:450-468` separates measured `angle/offset/offset2`
  from `drive:[Option<f64>;3]`; `None` is free and `Some(0)` specifies zero. Native
  `asm/bridge.rs:775-801` updates readings after solving and updates an existing numeric drive after dragging.
  Source paths in F-143–F-147 are relative to `.upstream/qymcad-f25f27d/`.
- **Executed native evidence:** `tasks/research-medA/src/main.rs:145-190` and `run-final.log` request
  Slider slot1=0 then300 and observe drawer placement `[0,0,250]` then approximately `[0,-300,250]`.
  Five further solves retain it. Dragging a numeric-driven drawer to −140 updates drive1 to approximately140.
  Writing only `Joint.offset=300` after a free drag to120 does not move the drawer: solving overwrites that
  readout. The native saved-file test
  `golden_assembly_app::assembly_native_released_formula_and_numeric_drag_survive_regenerate_save_reopen`
  independently checks numeric300→drag120, regeneration, cached/forced reopen and drive120 persistence.
- **Boundary:** these are native core/solver requests, not visible mouse-hit-test or GUI execution. The
  server's absolute-offset and zero-request contract is ADR 0051.

## F-144 Joint formulas reassert on regeneration; removing a formula does not release its drive

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **property, unchanged.** Joint formulas reassert after regeneration and an app drag;
  `release: "offset"` clears the formula and the drive. `joint_set` with `release` keeps every Part where the solve
  left it. Test: `golden_stage7_hinge::a_drawer_travels_along_its_reported_axis_and_a_formula_is_held_at_the_limit`.
- **Source:** `crates/qymcad-core/src/model/regen/run.rs:729-749` evaluates nonempty native
  `feat_dims[joint][angle|offset|offset2]` into drive slots and solves placements unconditionally, including
  when no body is dirty. An empty/missing formula does not clear the previous drive. Native `set_joint_drive`
  independently writes a slot (`model/assembly/joints.rs:371-388`).
- **Executed native evidence:** research `src/main.rs:193-235` and `run-final.log` retain offset formula
  `opening`, drive300 and approximately −300Y placement. Native drag to120 changes the numeric drive but
  leaves the expression; regeneration returns to parameter300. Clearing formula and drive permits free
  motion. Saved archives retain the expression and rebuild at its target.
  `golden_assembly_app::assembly_native_cached_forced_and_parameter_window_follow_formula_without_brep_builds`
  loads saved B-reps/faces, checks cached and forced builds, then runs native parameter-window scheduling
  opening0→300→0 repeatedly: only placement changes, with zero rebuilt bodies and identical local B-reps.
  The companion native drag test verifies formula release and numeric-drive persistence through save/reopen.
- **Boundary:** tests use the app's native data/parameter/kernel path without Session repairs, not the full
  GUI wrapper. Exposing `release:"offset"` to clear both records is server policy (ADR 0051).

## F-145 A planar-face Slider travels in-plane; explicit axis and as-built capture control its pose

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **property, unchanged.** A planar-face Slider travels in-plane; an explicit `axis` and
  as-built capture decide its pose. See F-219 for the frame an as-built slider is read in. Test:
  `golden_stage7_hinge::a_drawer_travels_along_its_reported_axis_and_a_formula_is_held_at_the_limit`.
- **Source:** `crates/qymcad-core/src/model/assembly/anchors.rs:397-444` gives an explicit connector
  `axis_ref` precedence as Slider travel direction. Otherwise a planar face uses its principal in-plane
  direction, falling back to the frame's in-plane axis; a cylindrical face keeps its cylinder axis. This
  fallback description is source evidence, not separately measured default-principal-direction behaviour.
- **Executed native evidence:** `tasks/research-medA/src/main.rs:70-87,140-164,237-244` and
  `run-final.log` use facing ±X box faces with both `axis_ref=BasePlane(XZ)`: reported signed travel is −Y.
  Capturing `set_joint_as_built` before the first solve retains initial drawer `[0,0,250]`; drive300 gives
  approximately `[0,-300,250]`. Without as-built, align chooses `flip=false,roll_flip=true` and drawer
  `[550,0,275]`: face centres require X=300−(−250)=550 and Z=350−75=275. For the as-built variant,
  native cached and forced saved-file rebuilds preserve the captured pose. The app-path and cabinet acceptance tests repeat explicit-XZ
  as-built Slider travel and verify all bodies owned by a drawer share its placement.
- **Boundary:** no collision/interference assertion follows from an assembled pair of envelope boxes.
  Requiring explicit Slider axes and planar fully oriented creation frames is server policy (ADR 0051).

## F-146 A native PartInstance copies only the active body of a multi-body Part

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** A clone repeats every body of a multi-body Part. Export of such a
  clone is wrong, see F-210. Test: `findings_recheck::f146_f152_f153_clones`.
- **Upstream:** QymIs-Tech/QymCAD#376.
- **Source:** `crates/qymcad-core/src/model/assembly/tree.rs:283-298` makes a new Part and one
  `FeatureKind::PartInstance` output id. `model/regen/prep_bodies.rs:31-40` copies
  `active_body_before(src_comp,at)` using an identity geometry transform; placement belongs to the new
  component. It does not enumerate all source bodies.
- **Executed native evidence:** `tasks/research-medA/src/bin/multibody.rs:45-108` and
  `multibody-final.log` build source boxes V=10×20×30=6000 and 7×11×13=1001 mm³. Both source bodies
  remain current, but the clone contains exactly one new body of 1001 mm³ rather than 7001. Both source bodies
  share the source Part placement and the clone has its own placement.
- **Boundary:** this does not establish a general export traversal defect or full multi-body instance
  support. Package A's exclusion/refusal policy is ADR 0051.
- **Server policy since ADR 0053:** `part_instance` refuses a source with more than one current solid body and
  any later edit that would make a cloned source multi-body; `part_copy` (the app's Copy / Paste) copies every
  body. Upstream issue candidate: an instance of a multi-body Part should copy all its bodies.

## F-147 Native feature regeneration can succeed while a joint is faulty

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** An edit after which a joint, mate or relation
  has a new fault or conflict is refused atomically by the server; whether the 0.2 app regenerates silently in that
  case was not probed. Test: `round_d1::d1_3_an_edit_that_takes_a_joints_anchor_away_is_refused`.
- **Source:** `crates/qymcad-core/src/model/regen/run.rs:749` discards the returned `JointReport` from
  `solve_joints`. `model/assembly/drive.rs:362-408` separately records faults in solve errors, conflict and
  violated ids. Feature-error reporting alone does not contain these categories.
- **Executed native evidence:** `tasks/research-medA/src/bin/multibody.rs:110-120` and
  `multibody-final.log` create Slider8 with a missing B connector: native regeneration errors are empty,
  conflict=false and violated=[] while `joint_faults=[(8,"j-fault-connector-lost")]`. Thus a static body
  and successful feature pass are insufficient evidence that its attachment acts.
- **Boundary:** server anchor-witness validation, atomic refusals and separate open/rebuild/inspection
  diagnostics are ADR 0051 policy. Native execution here is headless; no visible-app check was performed.

## F-148 Draft's ±60° angle range exists only in the app's command bar

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (not probed).** The server validates the draft angle itself; the app's
  range on 0.2 was not read. Draft only by a positive angle on 0.2 (a negative angle is refused by the server; use
  `flip`).
- **Upstream:** QymIs-Tech/QymCAD#377.
- **App behaviour:** `crates/qymcad-part/src/start.rs:6-19` starts Draft with
  `CmdParam::new("f-angle", "angle", 3.0, -60.0, 60.0).nonzero()`: default 3°, range ±60°, zero forbidden
  (`reopen.rs:295` reuses it on edit).
- **Core:** `crates/qymcad-core/src/model/regen/prep_ops.rs:290-325` (`prep_draft`) refuses only
  `|angle| < 1e-9` (`DraftAngleZero`); there is no upper bound, also not for a formula evaluated through
  `feat_dims`.
- **Executed native evidence:** `tasks/exp-draft-thicken` cases D7/D10/D15 (research-G §4.1): a 20×20×10 box drafted
  on its four walls about the bottom face builds +60° (14928 mm³), **+89° as a 1165 mm-wide slab (4.6e6 mm³) without
  an error**, and a formula angle `a = 70` green.
- **Server policy (ADR 0052):** `draft` enforces the app's range `0 < |angle| <= 60` at creation and on every
  evaluated edit (`check_draft_thicken_values`). Test: `golden_draft::formula_angle_follows_param_set_and_dimension_set_and_guards_the_range`.
- **Upstream issue candidate:** a document edited through the parameter table (`a = 70`) leaves the command bar's
  range unchecked. Minimal reproduction: `p.add_box(20,20,10)`; `add_draft(box, four side faces, bottom face, 89.0,
  false)`; regenerate → no error, volume ≈ 4.6e6 mm³.

## F-149 A shrinking Draft that closes a face builds silently

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (the app refuses).** The app refuses a draft that closes a face ("cannot
  be tilted by 45 degrees"). Test: `findings_recheck::f149_a_draft_that_closes_the_top_face`.
- **Upstream:** QymIs-Tech/QymCAD#378.
- **Executed native evidence:** research-G §4.2 (`tasks/exp-draft-thicken`): −45° on the four walls of a 20×20×10 box
  about its bottom face (each wall moves in by 10·tan 45° = 10 mm, half the width) gives a pyramid of 1333.33 mm³;
  the top face is gone (6 faces → 5) and `RegenReport.errors` is empty. −60° fails with `DraftFailed`.
- **Server policy (ADR 0052, protective refusal):** `Session::draft_refusals` counts the result's faces against
  its source after every rebuild (creation, re-pick, `param_set`, `dimension_set`, open) and refuses a draft that lost
  any, as a node error. Tests: `golden_draft::refusals_leave_the_document_unchanged`,
  `golden_draft::collapse_through_a_later_edit_is_refused` (formula −30° → −45° rolled back).
- **Boundary:** the face-count test is the practical gate; it was measured on the box only.
- **Upstream issue candidate:** minimal reproduction: `p.add_box(20,20,10)`; `add_draft(box, four side faces,
  bottom face, -45.0, false)`; regenerate → no error, volume 1333.33, 5 faces.

## F-150 Thicken with a negative thickness can build material on the far side of a solid

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (the server refuses first).** The server refuses a negative thickness
  (`face_edits.rs`) before the app; whether 0.2 still builds on the far side was not probed. Test:
  `findings_recheck::f150_f151_negative_thicken_and_curved_neutral_are_refused`.
- **Upstream:** QymIs-Tech/QymCAD#301.
- **App behaviour:** `crates/qymcad-part/src/start.rs:315-328` offers thickness 2 with range ±100000, negative
  allowed; `apply/solids.rs:341-363` refuses only zero (`msg-zero-thickness`).
- **Core / kernel:** `prep_thicken` (`prep_ops.rs:239-268`) refuses `|t| < 1e-9`; a planar face becomes
  `BRepPrimAPI_MakePrism` along normal × thickness fused with the source (`occt_io.cpp:2066-…`);
  `thicken_op` (`kernel/src/ops/shell.rs:82-107`) refuses a result not larger than the source
  (`ThickenAddedNothing`).
- **Executed evidence:** research-G T3/T5: top face of a 20×20×10 box, −5 → `ThickenAddedNothing`, but **−15 →
  6000 mm³ green**: the prism passes through the part and stands 5 mm out of its bottom. Re-observed with this
  server's guard disabled (mutation run, G2): `param_set t=-15` built volume 6000, bbox z −3..12, no error.
- **Server policy (ADR 0052, protective refusal):** `thicken` accepts only thickness > 0 (outward) at creation and on
  every evaluated edit. Test: `golden_thicken::formula_thickness_follows_edits_and_refuses_non_positive_values`.
- **Upstream issue candidate:** minimal reproduction: `p.add_box(20,20,10)`; `add_thicken(box, top face, -15.0)`;
  regenerate → no error, volume 6000, bbox z from −5 (below the part) to 10.

## F-151 Draft about a curved neutral face tilts about an averaged plane

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (by code only).** The server refuses a curved neutral face first. By
  reading the code 0.2 refuses it (`FaceNotFlat`, `qymcad-rebuild/src/translate/finish.rs`); not run. Test:
  `findings_recheck::f150_f151_negative_thicken_and_curved_neutral_are_refused`.
- **Upstream:** QymIs-Tech/QymCAD#379.
- **Source:** the neutral `Ref` resolves through `face_by_ref` to one `{centroid, normal}` (`prep_ops.rs:311`,
  `apply.rs:128-140`); a curved face's mesh normal is not a meaningful plane normal (F-011).
- **Executed native evidence:** research-G D20: cylinder r10 h20, neutral = its side face, drafting the top +5° builds
  green, the top tilted about some averaged line (bbox z 20.9).
- **Server policy (ADR 0052, protective refusal):** the neutral must be a planar face (`face_is_planar`). Test:
  `golden_draft::refusals_leave_the_document_unchanged`.
- **Upstream issue candidate:** the app's neutral pick (`aims.rs:277-284`) accepts any face. Minimal reproduction:
  extrude a circle d20 by 20; `add_draft(cyl, [top], side face, 5.0, false)`; regenerate → no error, tilted top.

## F-152 A clone made while the history is rolled back is inserted at the bar and misses the source's later features

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** A clone made under a rolled-back marker catches up with the source.
  Test: `findings_recheck::f146_f152_f153_clones`.
- **Upstream:** QymIs-Tech/QymCAD#380.
- **Source:** `Project::clone_part` (`model/assembly/tree.rs:283-298`) pushes the PartInstance through `push_timeline`
  (`model/timeline/order.rs:31-45`), which inserts it **at the rollback bar**. `bring_instances_after` (`order.rs:65`)
  moves clones below a source's node only when that node is pushed later; the source's nodes already past the bar stay
  below the clone, and regeneration copies `active_body_before(src, at)` (`regen/prep_bodies.rs:29-40`), the body as it
  stands above the clone. The same ordering also hides a second source body past the bar from any single-body check.
- **Executed native evidence:** `golden_instances::native_clone_at_the_rollback_bar_misses_later_source_features_f152`
  (app data path, no Session): knob 40×30×20 with a 2 mm fillet on the top edges; roll back after the extrude;
  `clone_part`; roll to the end and force a rebuild → no error, source filleted (< 24000 mm³), clone the unfilleted
  24000 mm³ box. The independent review's probes P3/P15 showed the same through the server before the fix, including a
  clone of a two-body source that then could not be rolled forward.
- **Server policy (ADR 0053, protective refusal):** `part_instance` is refused while a history rollback is active. Test:
  `golden_instances::part_instance_while_a_history_rollback_is_active_is_refused`.
- **Upstream issue candidate:** clone at the bar, roll forward: the clone silently differs from its source. Minimal
  reproduction as the test above.

## F-153 Suppressing a cloned source's base leaves the clone's old body with no error

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** Suppressing the base of a cloned source leaves the clone without a
  body, as the source. Test: `findings_recheck::f146_f152_f153_clones`.
- **Upstream:** QymIs-Tech/QymCAD#381.
- **Source:** a suppressed base node cascades its body into `unbuilt` (`regen/run.rs:289-317`), but a PartInstance has
  no `inputs`; `node_reads_any` (`run.rs:25-35`) and `regen_partinstance` use `active_body_before`
  (`timeline/state.rs:214-226`), which does not skip a suppressed node's body, so the clone either is not rebuilt or
  copies the kernel's retained shape of the suppressed body. `CoreError::SourcePartHasNoBody` is never raised.
- **Executed native evidence:** `golden_instances::native_suppressed_source_base_keeps_a_stale_clone_body_f153` (app
  data path, no Session): knob 24000 mm³ and its clone; suppress the knob's extrude; regenerate, then force a full
  rebuild → no error, the source has no mesh, the clone keeps a 24000 mm³ body.
- **Server policy (ADR 0053, protective refusal):** an edit that leaves a cloned source with no solid body while a
  built clone still has one is refused atomically. Rolling the history back above the source is allowed: the clone is
  then past the bar and not built. Test: `golden_instances::suppressing_a_cloned_source_feature_reaches_the_clone_but_its_base_is_refused`.
- **Upstream issue candidate:** suppress the base of a cloned part → the clone still shows the old solid. Minimal
  reproduction as the test above.

## F-154 Deleting a cloned source Part leaves its clones with the old body and no error

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (the app deletes the clones too).** 0.2 deletes the clones together with
  the source. The server goes further and refuses `part_delete` while other Parts build on the Part (round D1), naming
  them. Test: `g34_instances`, `round_d1::d1_4_part_delete_refuses_what_other_parts_build_on_it`.
- **Upstream:** QymIs-Tech/QymCAD#383.
- **Upstream:** not filed (owner files after dedupe).
- **Source:** `Project::delete_component` (`model/components.rs:171-252`) removes the source's nodes but does not call
  `mark_copiers_dirty` (feature/body deletion does, `model/timeline/delete.rs:118,400`). The GUI's resync rebuilds
  dirty nodes only (`qymcad-part/src/topology.rs:91-118`), so the clone's PartInstance node is not rebuilt. A forced
  rebuild raises `SourcePartHasNoBody` but keeps the last good body (`regen/apply.rs:301-316`); `instance_origin`
  then names a deleted Part and `clone_part` of the clone returns `None`.
- **Executed native evidence:** `golden_part_delete::native_deleting_a_cloned_source_leaves_a_stale_clone_f154` (app
  data path, no Session): knob 40×30×20 and its clone; `delete_component(knob)`; the clone node is not dirty; a
  dirty-only regenerate reports no error and the clone keeps a 24000 mm³ body; a forced rebuild reports an error and
  still keeps the body. Research run D3–D5 (`tasks/research-H/run.log`).
- **Server policy (ADR 0054, protective refusal):** `part_delete` of a Part with clones is refused; delete the clones
  first. Test: `golden_part_delete::refusals_leave_the_document_unchanged`.
- **Upstream issue candidate:** delete a cloned Part → its clone silently keeps a stale solid. Minimal reproduction as
  the test above.

## F-155 Deleting a Part leaves the deleted joints' formulas and the other side's connector

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** Deleting a Part leaves no connectors on the other side (2 to 0) and
  the marker stays where it was. Test: `findings_recheck::f155_f156_part_delete_with_a_joint_and_under_a_bar`.
- **Upstream:** not filed (owner files after dedupe).
- **Source:** `delete_component` drops joints whose connector is dead (`components.rs:223-226`) without
  `delete_joint`, so the surviving Part's non-standalone connector is not swept, and `feat_dims` of the removed
  joints (e.g. `offset = open`) stay in the document and in the saved file. Native `delete_joint`
  (`mate_rules.rs:402-418`) has the same `feat_dims` gap. Regeneration ignores them (`item_value` answers only live
  joints, `model/item_values.rs:29-41`).
- **Executed native evidence:** `golden_part_delete::native_deleting_a_part_leaves_joint_formulas_and_connectors_f155`:
  carcass + drawer on a Slider with formula `open`; `delete_component(drawer)` → no joints, the carcass connector stays
  with no users, `feat_dims[joint]["offset"] == "open"`. Research run D3/D6.
- **Server policy (ADR 0054, mirrored, not cleaned):** `part_delete` keeps the leftovers, as the app does, and reports
  them as `native_leftovers`; the server's own `param_users`/`param_delete` no longer count such orphaned joint
  formulas as users (before, `param_delete open` was refused as used by a joint that no longer exists). Test:
  `golden_part_delete::deleting_the_moving_part_removes_it_with_its_joint_and_keeps_the_rest`.
- **Upstream issue candidate:** delete a Part with a formula-driven joint → the joint's formula and the other
  connector stay in the file. Minimal reproduction as the test above.

## F-156 Deleting a Part under an active history rollback slides the bar

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** The rollback bar does not slide when a Part goes. Test:
  `findings_recheck::f155_f156_part_delete_with_a_joint_and_under_a_bar`.
- **Upstream:** QymIs-Tech/QymCAD#384.
- **Upstream:** not filed (owner files after dedupe).
- **Source:** `rollback: Option<usize>` is a timeline index (`model.rs:366`, `timeline/order.rs:10-22`);
  `delete_component` removes timeline entries but leaves the index unchanged, so nodes formerly past the bar fall
  inside it and are built at the next rebuild. The app does not ask.
- **Executed native evidence:** `golden_part_delete::native_deleting_a_part_under_rollback_slides_the_bar_f156`: Parts
  `a` (one box) and `b` (two bodies), bar after `b`'s first body, `delete_component(a)` → the index stays, and the
  30×30×30 body that was past the bar is built (27000 mm³). Research run D7.
- **Server policy (ADR 0054, protective refusal):** `part_delete` is refused while a rollback is active. Test:
  `golden_part_delete::part_delete_while_a_history_rollback_is_active_is_refused`.
- **Upstream issue candidate:** roll back, delete an earlier Part → a rolled-back feature appears. Minimal
  reproduction as the test above.

## F-157 Joint limits with min above max send every value to max

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (the app refuses).** Crossed limits are refused with the app's words.
  Test: `h2_joint_limits`.
- **Upstream:** QymIs-Tech/QymCAD#385.
- **Upstream:** not filed (owner files after dedupe).
- **Source:** `Joint::clamp_slot` (`feature/mates.rs:535-548`) raises a value below `min` to `min`, then lowers a value
  above `max` to `max`, with no `min ≤ max` check; the GUI's limit fields (`qymcad-assembly/src/popup.rs:322-341`) and
  the right panel (`slots.rs:37-60`) do not validate the pair either. With min > max every request ends at max, with
  no error, conflict or violated joint.
- **Executed native evidence:** `golden_joint_limits::native_min_above_max_sends_every_value_to_max_f157` (app data
  path, no Session): Slider, `limit_min[1] = 0`, `limit_max[1] = −100`, `set_joint_drive(−50)`, solve → drive and
  reading −100, no errors. Research run S6.
- **Server policy (ADR 0054, protective refusal):** min > max is refused on `joint_limits`/`joint_create` and on any
  edit that touches the joint: one the call created or changed, or whose limit formulas read a parameter the call
  changed. A joint that arrives with min > max (the app accepts it) does not block other edits; it is listed in
  `assembly.limit_faults` (H5 fix round). Tests: `golden_joint_limits::refusals_leave_the_document_unchanged`,
  `a_joint_with_min_above_max_from_a_file_blocks_only_the_edits_that_touch_it`,
  `a_parameter_edit_validates_the_joints_whose_formulas_read_it`.
- **Upstream issue candidate:** set a Slider's min above its max → every value jumps to max silently. Minimal
  reproduction as the test above.

## F-158 Revolute angles are read wrapped to (−180°, 180°], so limits past ±180 snap a released part back

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (wrapping not traced).** How 0.2 wraps a revolute reading was not
  traced. The server holds angles to (-180, 180] and refuses a drive or limit formula that leaves that range, at
  creation and at any later call. Test: `findings_recheck::f158_f164_limits_off_and_wrapped_angles`,
  `round_d1_joints::d1_11_a_parameter_edit_that_takes_an_angle_out_of_the_turn_is_refused`,
  `round_d1_joints::d1_11_an_angle_formula_outside_the_turn_is_refused_at_creation`,
  `round_d1_joints::d1_11_param_set_that_takes_a_hinge_angle_out_of_the_turn_is_refused`.
- **Upstream:** QymIs-Tech/QymCAD#386.
- **Upstream:** not filed (owner files after dedupe).
- **Source:** `measured_slot` reads a rotation with `atan2` (`asm/bridge.rs:555-563`) and nothing unwraps it. Limits
  are compared with that reading in the free-slot active set (`asm/bridge.rs:439-480`), so a door driven to −200°
  reads +160°; released, 160 > max 0 and the door is pinned at 0 (shut) with no error. A drive of ±270 reads ∓90
  forever.
- **Executed native evidence:** `golden_revolute::native_angle_limits_beyond_180_snap_a_released_door_shut_f158` (app
  data path, no Session): the golden door, limits [−270, 0], drive −200 → reading 160; drive cleared → reading 0, no
  errors, no conflict. Research run R6.
- **Server policy (ADR 0054, protective refusal):** Revolute drives and angle limits must lie in (−180, 180], the
  same domain (−180 reads as 180, so it cannot be a bound either), on creation, `joint_set`, `joint_limits` and every
  edit that touches the joint. Joints that arrive with such values (a file edited in the app) are listed in
  `assembly.limit_faults` and do not block other edits. Tests:
  `golden_revolute::creation_refusals_leave_the_document_unchanged`, `edit_refusals_leave_the_document_unchanged`,
  `an_angle_bound_of_minus_180_is_refused_and_the_message_names_the_wrap`,
  `an_angle_bound_outside_the_domain_from_a_file_blocks_only_the_edits_that_touch_the_joint`,
  `a_drive_outside_the_angle_domain_from_a_file_blocks_only_the_edits_that_touch_the_joint`.
- **Upstream issue candidate:** Revolute limits [−270, 0], drive −200, release → the part snaps to 0. Minimal
  reproduction as the test above.

## F-159 A driven joint whose moving Part is grounded does not move and reports nothing

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** Grounding a Part (or any edit) after which the
  solve cannot hold a joint is refused as a conflict. Test: `h3_revolute`.
- **Upstream:** QymIs-Tech/QymCAD#263 (existing, same cause).
- **Upstream:** not filed (owner files after dedupe).
- **Source:** the solver moves B's Part; a grounded B is fixed, so the drive is not reached, but `solve_joints`
  returns no error, `mates_violated` stays empty and `joint_faults` is empty. The app grounds A implicitly when nothing
  is grounded (`picks.rs:572-575`) and does not stop B from being grounded.
- **Executed native evidence:** `golden_revolute::native_a_grounded_door_ignores_its_drive_silently_f159` (app data
  path, no Session): the golden door grounded, drive −45 → reading 0, no errors, no conflict, no faults. Research run
  R5.
- **Server policy (ADR 0054, protective refusal):** `joint_create` refuses a grounded Revolute B and `ground` refuses
  grounding it (as ADR 0051 already did for a Slider's B). The server's request-versus-read check would also catch it.
  Tests: `golden_revolute::creation_refusals_leave_the_document_unchanged`, `edit_refusals_leave_the_document_unchanged`.
- **Upstream issue candidate:** ground the moving Part of a Revolute, set an angle → nothing moves, nothing is said.
  Minimal reproduction as the test above.

## F-160 A feature that consumes the anchored body leaves a joint on the consumed body's old edge or face

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** A rollback or suppression that takes the
  anchor body away is refused. After a fillet of the anchor's own edge the joint "holds" while the anchor stays on the
  old body 61; that was observed and not judged. Test:
  `findings_recheck::f160_a_fillet_on_the_hinged_leaf_keeps_the_joint`,
  `round_d1::d1_3_an_edit_that_takes_a_joints_anchor_away_is_refused`.
- **Upstream:** QymIs-Tech/QymCAD#387.
- **Upstream:** not filed (owner files after dedupe).
- **Source:** a connector keeps the body id it was made on (`AnchorRef::EdgeMid(body, edge)`,
  `model/assembly/anchors.rs:265-380`) and resolves its frame from `regen_edges[body]`, the edges of that body as last
  built. A later fillet, chamfer or push_face consumes the body and produces a new one; the anchor is not re-pointed
  and the consumed body's edge list is not refreshed. `dead_bodies` is filled only by deletion. Persistent edge ids
  survive on the new body, so a moved edge keeps its id and the stale one goes on defining the pivot.
- **Executed native evidence:** `golden_revolute::native_a_pushed_body_keeps_the_hinge_on_the_consumed_bodys_old_edge_f160`
  (app data path, no Session): the golden door at −90°, `add_push_face` of the carcass's +X face by 20 mm → the edge of
  the current body is at x = 30, the connector still names the consumed body whose stale edge is at x = 10, the door
  still turns about x = 10 (now inside the pushed panel), and `joint_faults`, `mates_violated` and the solve report
  nothing. Face anchors of Rigid/Slider joints behave the same way (`FaceCenter` reads `regen_faces[body]` of the
  consumed body): `golden_face_anchor_witness::native_a_pushed_body_keeps_the_face_anchor_on_the_consumed_bodys_old_face_f160`
  pushes the carcass's +X face to x = 320 while the stale face the anchor reads stays at x = 300, and the solve reports
  nothing. This affected the released .12/.13 (ADR 0051 accepted a retained face witness as meaningful; it is not when
  the face moved).
- **Server policy (ADR 0051/0054, protective refusal, H5 fix round and H5b):** the edge-anchor health check follows the anchored
  body to the body that now carries it (`current_heads`) and requires exactly one edge with the persistent id there, in
  the same place as the consumed body's edge. An edit that moves or removes the hinge edge (push_face of a face it
  bounds, fillet or chamfer of the edge itself, a reorder that changes it, suppression) is refused atomically as
  "edit would invalidate anchors of joints [..]"; edits that leave the edge where it is (a fillet elsewhere, a push_face
  on the far side, a reorder of unrelated modifiers) go through and the hinge stays healthy. Tests:
  `golden_revolute::a_feature_that_moves_or_removes_the_hinge_edge_of_the_carcass_is_refused`,
  `a_feature_that_moves_or_removes_the_hinge_edge_of_the_door_is_refused`,
  `a_push_face_or_chamfer_away_from_the_hinge_edge_of_the_carcass_is_allowed`,
  `reordering_modifiers_of_a_hinge_body_keeps_the_hinge_on_the_current_body`, `suppressing_the_anchored_body_is_refused`.
  The face-anchor check has the same rule (H5b): exactly one face with the persistent id on the current body, with the
  consumed body's centroid and normal (1e-5 / 1e-6). A push_face of the anchored or an adjoining face (its centroid
  moves) and a fillet or chamfer of an edge of the face are refused; a fillet elsewhere, a push_face of the opposite
  face and a hole in another face go through. Tests: `golden_face_anchor_witness` (carcass and drawer, Slider and Rigid).
- **Upstream issue candidate:** hinge on a body's edge, push the adjacent face → the part turns about the old edge,
  nothing is said. Minimal reproduction as the native test above.

## F-161 A Revolute on planar faces spins the part about the face normal, like a wheel

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (no face revolute).** A Revolute is made on two straight edges
  only; the server offers no face-anchored Revolute.
- **Upstream:** not filed (owner files after dedupe).
- **Source:** the axis of a planar `FaceCenter` anchor is the face normal (`anchors.rs:265-380`); a cylindrical face
  gives its axis, a straight `EdgeMid` its tangent. The app's Joint tool infers the anchor from what is under the
  cursor, so a Revolute made on two flat faces is accepted and turns the part in its own plane.
- **Executed native evidence:** `golden_revolute::native_a_revolute_on_planar_faces_spins_the_door_like_a_wheel_f161`
  (app data path, no Session): carcass front face with door back face, as built, drive 30° → the slot-0 axis is world Y
  and the door's world z extent leaves 0..700. Research run R9.
- **Server policy (ADR 0054, protective refusal):** `joint_create` for a Revolute needs a straight edge on each side
  and refuses planar faces; faces stay Rigid/Slider anchors. Test:
  `golden_revolute::creation_refusals_leave_the_document_unchanged`.
- **Upstream issue candidate:** none; this is the app's documented axis rule. The refusal is the server's guard against
  the surprise.

## F-162 An as-built Revolute turns about B's edge and ignores A's when the axes are apart

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (no probe).** No probe of an as-built Revolute with apart axes on 0.2.
- **Upstream:** not filed (owner files after dedupe).
- **Source:** observed, not traced: the composition in `asm/bridge.rs` was not read (research §3.8). With A's and B's
  edges on one line the two pivots coincide; apart, the pivot is B's edge.
- **Executed native evidence:** `golden_revolute::native_as_built_pivots_about_bs_edge_and_ignores_as_when_the_axes_are_apart_f162`
  (app data path, no Session): the golden door placed 50 mm in front of the carcass's hinge edge, as built, drive 90° →
  door box x 10..28, y −250..150; the door's own edge (10, −250) stays and the carcass edge (10, −200) is not the
  pivot. No error, conflict or violation. Research run R10.
- **Server policy (ADR 0054, protective refusal):** an as-built Revolute is refused unless the two edges are collinear
  (distance ≤ 1e-3 mm, angle ≤ 0.01°): "place the Part on the hinge first". Align mode is not subject to this (F-163).
  Test: `golden_revolute::creation_refusals_leave_the_document_unchanged`.
- **Upstream issue candidate:** none; surprising, not wrong.

## F-163 A fresh align Revolute on two straight edges puts the part on the hinge, correctly

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (no probe).** No probe of an align Revolute on two straight edges on
  0.2.
- **Upstream:** none.
- **What:** the H research (R10) reported that align mode "flips the door into the carcass at 0°". That joint had been
  made as built and its capture cleared afterwards (`clear_joint_as_built`) [inferred: the same cabinet folds in that
  state and not on a fresh joint, so the flip/roll decisions of the capture are the likely difference]. A joint made
  without «as built», as the app's Joint tool does and as `joint_create` does, lands correctly.
- **Executed native evidence:** `golden_revolute::native_a_fresh_align_revolute_snaps_the_door_onto_the_hinge_and_is_correct_f163`
  (app data path, no Session): door on the hinge edge or 50 mm in front of it, never as built → at 0° the door is
  closed on the hinge (x 10..410, y −218..−200), at −90° it is x −8..10, y −600..−200 and at 90° x 10..28, y −200..200.
  Session: `golden_revolute::align_mode_places_the_door_on_the_hinge_and_turns_about_it`.
- **Server policy:** `joint_create` allows `mode:"align"` for a Revolute (the earlier refusal had no native basis).
  The state that folds the door (as built, then cleared) cannot be reached through the server.

## F-164 A ticked-off joint limit keeps its formula dormant

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (needs the GUI).** The limit tick is a GUI control. The server clears
  the formula together with the limit. Test: `findings_recheck::f158_f164_limits_off_and_wrapped_angles`.
- **Upstream:** none; the behaviour the server relies on and mirrors.
- **Source:** the Limits box's tick (`popup.rs:398-405`) sets the bound to `None` or `Some(0.0)` and leaves
  `feat_dims[joint]["min<slot>"|"max<slot>"]` as it is. `item_value` answers `None` for a bound that is off, so
  `impose_item_values` skips its formula (`model/item_values.rs:29-41,144`): a dormant formula is never evaluated, and
  one that no longer works raises nothing. Ticking the bound back on re-imposes the formula's value at the next
  evaluation. `rename_driver` rewrites every `feat_dims` formula, dormant ones included; the Parameters window's delete
  checks nothing.
- **Executed native evidence:** `golden_joint_limits::native_a_ticked_off_limit_keeps_its_formula_and_ticking_it_on_reimposes_it`
  (app data path, no Session): formula `lim` = 100 on max; tick off, `lim` := 50, `eval_parameters` → no error, bound
  still off, formula kept; tick on (0.0), `eval_parameters` → bound 50; tick off, `rename_driver lim lim2` → formula
  `lim2`.
- **Server policy (ADR 0054 fix round):** `joint_limits null` clears the value only and leaves the formula; dormant
  formulas are not evaluated, validated, counted by `param_users`/`param_delete` (the native delete checks nothing, so
  a formula nothing reads is not a use), nor listed as `limit_formulas`; they are reported as
  `dormant_limit_formulas`. The server has no rename tool. A formula given to `joint_limits` again revives the bound;
  the app's tick-on revives it at the next evaluation. Tests:
  `golden_joint_limits::clearing_a_bound_keeps_its_formula_dormant_and_nothing_reads_a_dormant_formula`.

## F-165 A limit that clamps a numeric drive overwrites the request and reports nothing

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** A number past a joint limit is refused with the app's words; a formula
  past a limit is held at the limit and reported `clamped`. Test:
  `golden_stage7_hinge::a_drawer_travels_along_its_reported_axis_and_a_formula_is_held_at_the_limit`.
- **Upstream:** not filed (owner files after dedupe; closely related to the at-limit mark the app does show).
- **Source:** `Joint::clamp_free` replaces `drive[slot]` with its clamped value on every `solve_joints`
  (`feature/mates.rs:554-566`, `model/assembly/drive.rs:353-356`); the specified value is not kept anywhere.
  `joints_at_limit` shows a mark but not what was asked.
- **Executed native evidence:** `golden_joint_limits::native_a_limit_overwrites_a_numeric_drive_and_the_request_is_gone_f165`
  (app data path, no Session): drive 200, `limit_max` 100, solve → drive 100; `limit_max` raised to 300 → the drive
  stays 100.
- **Server policy (ADR 0054 fix round, reporting, not a refusal):** the request is taken before every native solve that
  can clamp it (rebuilds and the acceptance solve) and reported as `clamped {joint, slot, requested, applied}` in
  `assembly.clamped` of `param_set`, `dimension_set`, `doc_open` and batch reports; a compact batch step carries its
  own call's `clamped`. Tests:
  `golden_joint_limits::a_numeric_drive_a_limit_formula_clamps_is_reported_on_param_set_dimension_set_and_open`,
  `mcp/tests/h2_joint_limits::a_compact_batch_step_carries_its_clamp`.

## F-166 QymCAD.app loses an edge or vertex anchor of a joint after save and reopen

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** 0.2 opens edge and vertex anchors holding; the server's save note is
  gone. Test: `golden_stage7_hinge`.
- **Upstream:** QymIs-Tech/QymCAD#388.
- **Observed in the GUI (run 1 and run 2, `tmp/gui-check-H/REPORT-run1.md` and `REPORT.md` section A):** hinge files written
  by this server open with "Не выполняется связей: 1. Первая, hinge: опора не найдена" (`j-fault-anchor-lost`) and the door
  never moves. A hinge CREATED IN QymCAD.app itself does the same after save and reopen. «Правка → Пересобрать всё» clears
  it. Face-anchored Rigid/Slider files (drawer) open healthy.
- **Source:** `connector_frame` resolves `EdgeMid`/`Vertex` through `Project::regen_edges`, which the bundle does not hold
  (`spawn_save` clears it). `finish_project_load` restores `regen_faces` from the bodies and calls `regenerate_all`, which
  rebuilds only DIRTY nodes (its post pass fills `regen_edges`); `ensure_brep`, which fills the edges of anchored bodies from
  the live B-rep, runs only when an operation needs a live B-rep, not on opening. The app's own test
  (`an_edge_anchor_survives_reopening`) calls `ensure_brep` explicitly, which hides this. [read in source]
- **Why the server called the file healthy:** its tests reloaded and rebuilt EVERYTHING
  (`native_assembly_rebuild(force_all)`), which fills every edge.
- **Executed native evidence:** `golden_revolute::native_app_open_loses_an_edge_anchor_until_a_full_rebuild_f166`
  (`common::native_app_open`: load, rebuild dirty only, solve): `joint_faults` = `j-fault-anchor-lost`; a full rebuild clears
  it and the door follows the angle. `golden_face_anchor_witness::native_app_open_resolves_the_face_anchors_of_rigid_and_slider_f166`:
  face anchors resolve.
- **Server policy (information, no workaround):** the file is written exactly as before. `doc_save` and `joint_create` add
  `note` while the document holds a joint on an edge or a vertex: "QymCAD.app reports this joint's anchor as lost after
  opening the file until Edit → Rebuild all (F-166)". Marking nodes dirty in the file was tried (c7cafd4) and withdrawn by the
  owner: the defect is the app's, reported upstream.

## F-167 The app's Limits section never shows a limit formula

- **On v0.2.0-dev.20261211:** **not rechecked (needs the GUI).** The Limits section of the 0.2 panel was not looked
  at; a reading of the 0.2 sources suggests the mechanism is gone.
- **Source:** the right-hand panel's Limits widget (`joint_slot_limits`) is a pair of `DragValue`s over `limit_min/max`: only
  the number is shown, never `feat_dims` `min<slot>`/`max<slot>` (`ƒ=`). The joint popup at the glyph builds its fields with
  `field_of`, which shows the formula text of the same keys, for bounds that are on. The server uses the same keys
  (`min0`..`max2`), so nothing to align. The tester's 3.2 ("travel" not visible, 400 shown) is the panel's design.
- **Executed:** the formula is honoured (3.3 in the GUI check: `travel` = 200 clamps the drawer).

## F-168 A construction toggle that makes a profile of a several-profile feature vanish drops it from the feature with no error

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** 0.2 builds from the remaining contours and
  warns (`ContoursLost`, tone Warning) where 0.1.1 refused. The server refuses an edit that leaves an operation
  without a contour of its profile (an island made construction, a removed curve) atomically; a document opened with
  such losses is reported, not refused. Test:
  `i1_construction::an_island_under_a_feature_is_left_out_with_the_app_warning_and_a_hole_is_followed`,
  `round_c::c1_removing_a_curve_of_a_profile_is_refused`.
- **Upstream:** [#390](https://github.com/QymIs-Tech/QymCAD/issues/390).
- **Source:** `Project::toggle_construction` (`model/sketch/entities.rs:904-919`) checks nothing about consumers. `regen_sketch` builds contours from non-construction curves only, and `replace_contours` finds each loop again by its boundary entities first, by centroid and area after (`model/sketch/contours.rs:12-17`), so a held contour that only changes shape (a hole circle turned construction) stays the same profile for its consumers: that is the legal action the app's help describes (`docs/help/en/sketch/23-construction.md` in the app source). A held contour that no longer exists is another matter: a feature whose only profile it was fails ("The sketch profile was not found"), a feature with several profiles is built from the rest. [read in source]
- **Executed (`i0_probes::p11_native_*`, app data path, no server involved):** (a) a 20 x 10 plate with a Ø4 hole, extruded 5 (937.17 mm³): the hole circle turned construction, the consumer follows, `errors: []`, volume 1000. (b) a 10 x 10 square and a Ø10 disc in one extrude (two profiles, 892.70 mm³): the disc turned construction gives `errors: []` and volume 500, the island has silently gone from the feature. (c) one profile only (a Ø4 disc): the app errors "profile was not found". The app's text toggle does nothing either (`p12_*`: `toggle_construction` on a text id returns false), so texts are refused.
- **Server policy (refusal):** the guard sits in the shared sketch-edit path (see F-177): an edit is refused and rolled back when a CLOSED contour held by a built feature with at least two profiles is gone (removed or opened) and its region is not inside a surviving held contour of that feature (case b); `golden_sketch_construction::a_vanished_island_of_a_several_profile_feature_is_refused_f168`. A changed shape of a held contour (a), a merge of held regions (removing a divider: volume unchanged), open chains, contours no feature holds, and suppressed or rolled-back features pass (`a_hole_turned_construction_under_a_consumer_is_followed_by_it`, `removing_or_turning_a_divider_into_construction_merges_regions_and_passes`, `open_chains_are_not_profiles_to_the_guard`, `an_unused_ring_turned_construction_passes`, `suppressed_and_rolled_back_features_are_not_judged`); case (c) is rolled back by the app's own error (`the_only_profile_turned_construction_rolls_back_through_the_apps_error`).

## F-169 A body under a datum point or axis can be suppressed or removed: the datum keeps its last place and nothing turns red

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** A datum on a body that is suppressed keeps its
  place with the note `rebuild-seat-aside` (not an error), and the native cascade does not reach it because a face or
  edge datum holds a topological name. The server refuses to suppress such a body and counts the datum as dependent
  when deleting. Test:
  `i2_datum_point::a_vertex_point_over_the_registry_follows_dimensions_refuses_dimension_set_and_names_its_owner`,
  `i3_datum_axis::edge_and_face_axes_over_the_registry_report_unit_directions_and_guard_their_bodies`.
- **Upstream:** [#391](https://github.com/QymIs-Tech/QymCAD/issues/391).
- **Source:** `node_required_refs` has no `DatumPoint` branch (`model/keys.rs:455-498`); the missing-source error is raised for `Plane` and `DatumAxis` only when the body is absent from `made` (`run.rs:541-545`); `resolve_point_into` keeps the previous `at` when the edge is gone (`model/regen/refs.rs:224-244`). [read in source]
- **Executed native evidence (`i0_probes::p2_p3_vertex_points_axis_after_open_and_delete`, app data path, no Session):** two `AtVertex` points and a `TwoPoints` axis on block C; `delete_feature_op(C)` and a dirty rebuild give `errors: []` and the points stay at (35, 5, 0) and (35, 5, 10).
- **Server policy:** the deletion closure already includes points and axes standing on a body, so `feature_delete` refuses without `cascade` (tests: `golden_datum_point`, `golden_datum_axis`); `feature_suppress` of such a body is refused outright (it has no cascade). The consumers (an array about the axis) are refused through the same closure.

## F-170 A formula typed into a manual datum axis does not move the axis

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (no probe).** The server reaches a manual axis's values (`ox`..`dz`) as
  numbers or formulas through `dimension_set`; whether a typed formula moves the axis in the app was not probed.
- **Upstream:** [#392](https://github.com/QymIs-Tech/QymCAD/issues/392).
- **Source:** `resolve_axis_into` evaluates `ox..dz` for a `Manual` axis and writes the resolution cache (`refs.rs:283-288`), but `DatumAxis::origin()/dir()` read the definition for `Manual` (`model.rs:466-479`) and every consumer calls those (`prep_profiles.rs:32`, `prep_bodies.rs:537`).
- **Executed native evidence (`i0_probes::p1_a_formula_on_a_manual_axis`, app data path):** a circular array about a manual axis through (30, 0, 0) with `feat_dims[axis].ox = "px"`; `px` 30 → 20 and a rebuild: the axis origin stays (30, 0, 0) and the array's box stays centred on x = 30 (−3..63).
- **Server policy:** `datum_axis` takes numbers only for `origin`/`dir`; `dimension_set` on an axis coordinate is refused with this finding (`golden_datum_axis::a_formula_on_an_axis_coordinate_is_refused_because_the_app_ignores_it_f170`). An axis that must move uses `points` through two datum points whose coordinates are formulas (that path moves, tested).

## F-171 The app's tree shows a datum's pool name, not the timeline node's name

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (needs the GUI).** The tree of the 0.2 app was not looked at; a reading
  of the 0.2 sources suggests the mechanism is gone.
- **Upstream:** not filed.
- **Source:** the row reads `project.planes/datum_points/datum_axes[..].name` (`gui/panels_tree/rows.rs:257-267`) and the app's rename writes the pool (`gui/panels_tree/rename.rs:27-35`). The server's `set_node_name` wrote only `FeatureNode.name`.
- **Executed (`i0_probes::p7_the_name_of_a_datum_plane_node_and_pool`):** a plane created with `name:"top_z5"` had node name `top_z5` and pool name `name-plane`; after `rename` the node changed, the pool did not. [the app's display is read from source, the GUI was not run]
- **Server policy (fixed, not refused):** a name given to a datum node (creation or `rename`) is written to the pool record too (`Session::set_datum_pool_name`). Existing documents keep what they have.

## F-172 A two-point datum axis whose points coincide or vanish keeps its last line silently

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (the app refuses).** The app refuses an axis whose two points coincide or
  vanish ("could not be placed", "not found"). Test:
  `golden_stage4a_parts::lost_datum_supports_and_coincident_axis_points_are_refused_atomically`.
- **Upstream:** covered in [#395](https://github.com/QymIs-Tech/QymCAD/issues/395).
- **Source:** `resolve_axis_into` for `TwoPoints` sets the cache only when `|b − a| > 1e-9` and both points exist; otherwise it does nothing and registers no error (`refs.rs:260-268`); `delete_datum_point` marks the axis dirty but adds no error (`features.rs:147-161`). [read in source; the native path was not executed]
- **Server policy (refusal):** every edit is judged on the datum axes (`check_datum_axis_values`): a parameter edit that puts the two points on one spot, or an axis whose point is gone, is refused with nothing changed (`golden_datum_axis::a_two_point_axis_follows_its_points_and_a_collapse_is_refused`). Deleting a point under an axis is refused by the closure.

## F-173 Deleting a datum axis silently turns its consumers about another axis

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (needs a cascade).** Deleting an axis under a circular array needs a
  cascade to probe. Test: `findings_recheck::f173_deleting_the_axis_under_a_circular_array`.
- **Upstream:** not filed (the app records this as a contract: `delete_datum_axis`, `model/features.rs:163-200`).
- **Source:** a revolve about the deleted axis falls back to the sketch X/Y axis and a circular array to world Z, marked dirty, no error; the source comment measures the part moving silently. [read in source]
- **Observed on the server path (`i0_probes::p6_deleting_the_axis_under_a_circular_array`):** the server's closure already refuses the delete without `cascade` ("has dependents: Circular pattern"); with `cascade` the consumers go first (`golden_datum_axis::deleting_the_axis_or_the_points_under_a_consumer_is_refused_and_a_cascade_goes_in_order`). Nothing to refuse beyond what existed; recorded because the plan expected `CircularArray.axis` to be missing from the closure and it is not.

## F-174 A coordinate typed on a vertex datum point is written and ignored

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (no probe).** A datum point at a vertex holds that vertex on 0.2; a
  typed coordinate on it was not probed. The server refuses `dimension_set` on it.
- **Upstream:** [#393](https://github.com/QymIs-Tech/QymCAD/issues/393).
- **Source:** `resolve_point_into` evaluates the `x`, `y`, `z` formulas for a `Manual` point only; an `AtVertex` point takes its place from the edge's end on every rebuild (`model/regen/refs.rs:224-244`). The feature-dimension path stores the typed value anyway. [read in source]
- **Executed (`i0_probes::p14_native_a_coordinate_typed_on_a_vertex_point_is_ignored`, app data path):** `x` = 123 written on a vertex point, forced rebuild: `errors: []`, the point stays on its vertex.
- **Server policy (refusal):** `dimension_set` on `x`/`y`/`z` of a vertex point is refused (`golden_datum_point::dimension_set_on_a_vertex_point_is_refused_f174`).

## F-175 The app's Part copy leaves a vertex datum point on the source body

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (no probe).** Part copy with a vertex datum point was not probed.
- **Upstream:** [#394](https://github.com/QymIs-Tech/QymCAD/issues/394).
- **Source:** `clone_subtree_into` copies a datum point as `DatumPoint { id: map[&point], ..dp }`: the new id is mapped but the body and edge of an `AtVertex` definition are not (`model/timeline/clone.rs:166-171`), while axes get their `body`, `edge`, `face` and point ids remapped. The copy's point therefore resolves on the SOURCE body, and a cascade deleting the source body deletes the copy's point or leaves it dangling. [read in source]
- **Executed (`i0_probes::p15_native_a_part_copy_leaves_a_vertex_point_on_the_source_body`, app data path):** after `clone_component` both the source's and the copy's vertex point name the same body.
- **Server policy (refusal):** `part_copy` of a Part whose subtree holds a vertex point is refused before anything changes (`golden_datum_lifecycle::part_copy_with_a_vertex_point_is_refused_f175_and_part_instance_does_not_copy_datums`). Edge, face and two-point axes are remapped by the app and the copy works (`part_copy_remaps_edge_face_and_two_point_axes_onto_its_own_bodies`). `part_instance` (the app's clone) repeats the body only and copies no datum node, so it is unaffected.

## F-176 An edit that removes the edge or face under a datum, while the body stays, leaves the datum at its old place with no error

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** 0.2 rebuilds and moves the axis to the
  neighbouring face with only a warning ("taken by its place"; the direction can reverse). The server refuses the edit
  atomically. Test: `golden_stage4a_parts::lost_datum_supports_and_coincident_axis_points_are_refused_atomically`.
- **Upstream:** [#395](https://github.com/QymIs-Tech/QymCAD/issues/395).
- **Source:** `resolve_point_into` (`AtVertex`) and `resolve_axis_into` (`FromEdge`, `FromFace`) update the datum only when the edge or the face axis is found on the body and otherwise keep the previous value, registering nothing (`model/regen/refs.rs:224-279`). [read in source]
- **Executed (`i0_probes::p13_native_an_edge_that_vanishes_under_datums_leaves_them_in_place_without_an_error`, app data path):** a hexagonal prism with a vertex point and an edge axis on one vertical edge; the side count parameter 6 -> 4 removes that edge while the body stays: `errors: []`, the point and the axis keep their last place.
- **Server policy (refusal):** after the rebuild of any edit, a vertex point or an edge axis whose edge is gone from a body that is still built, or a face axis whose face is no longer a cylinder or cone, refuses the edit (rolled back): `golden_datum_point::an_edge_that_vanishes_under_a_vertex_point_refuses_the_edit_f176`, `golden_datum_axis::an_edge_that_vanishes_under_an_axis_refuses_the_edit_f176`, `a_bore_that_vanishes_under_a_face_axis_refuses_the_edit_f176`. A feature that consumes the body under a datum (a fillet, an array) is not an edit of the body's edges and is not refused: the datum goes on resolving on the consumed body, as in the app. A file that already holds such a datum opens with a warning and its other edits stay possible.

## F-177 Removing or reshaping a curve (`sketch_remove`, `sketch_edit` ops) drops one profile of a several-profile feature with no error

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** As F-168: 0.2 builds from the remaining
  contours with a warning; the server refuses the edit. Test: `round_c::c1_removing_a_curve_of_a_profile_is_refused`.
- **Upstream:** covered in [#390](https://github.com/QymIs-Tech/QymCAD/issues/390). Found as a side note of the package I review ("a circle under an extrude passes, volume unchanged, errors []"); the same mechanism as F-168 through another door.
- **Source:** any edit that makes a held contour disappear takes the same path as the construction toggle: `regen_sketch` rebuilds the contours, `replace_contours` no longer finds the held one (`model/sketch/contours.rs:12-17`), a feature with one profile fails and a feature with several is built from the rest. [read in source; the native drop-out itself is observed in F-168, `i0_probes::p11_native_a_vanished_island_drops_out_silently`]
- **Executed on the server path (`i0_probes::p16_sketch_remove_of_a_curve_under_an_extrude`):** (A) a hole circle removed from a plate extrude: volume 937.17 -> 1000, `errors: []` (the consumer follows its held outer contour: legal). (B) the disc of a square + disc two-profile extrude removed: observed before the guard: 892.70 -> 500, `errors: []`; now refused. (C) the only profile removed: "profile was not found", rolled back. The reviewer's "volume unchanged" is not reproduced: the volume follows the geometry.
- **Server policy (refusal):** the F-168 rule (see there) sits in the shared `Session::sketch_edit` path, so `sketch_remove`, the `sketch_edit` ops (trim, extend, break, offset, corner, mirror_point, construction), `sketch_add` and `sketch_constrain` are refused and rolled back when a closed held contour of a built feature with several profiles vanishes (removed, or opened by a trim) and is not merged into a surviving held contour. Tests: `golden_sketch_construction::removing_an_island_under_a_several_profile_feature_is_refused_and_a_hole_passes`, `trimming_a_held_island_open_is_refused`, `p16`.
- **Accepted app behaviour, not refused:** a held contour that changes shape keeps its id by the app's matching: a circle cut in two by a new line stays the held profile on one half and the other half is silently not built (`dividing_a_held_contour_or_adding_a_hole_is_accepted_app_behaviour`: 892.70 -> 696.35); a new hole inside a held contour changes the profile; removing a divider merges regions (volume unchanged). These are legal shape edits the consumer follows.
- **Not covered by the guard:** edits that do not pass through `Session::sketch_edit`: `param_set` and `dimension_set` of sketch dimensions, projection refresh and the hole sketches. A contour lost through a parameter was not reproduced (a parameter that merges an island into another region is a merge).

## F-178 The properties panel shows an edge or face datum axis as "Manual" and a vertex datum point as plain coordinates

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (needs the GUI).** The properties panel of 0.2 was not looked at; a
  reading of the 0.2 sources suggests the mechanism is gone.
- **Upstream:** [#396](https://github.com/QymIs-Tech/QymCAD/issues/396).
- **Observed in QymCAD.app (GUI check I, 2026-11-13, `tmp/gui-check-I/REPORT.md` item 1.3):** in the right-hand panel, axes `A_edge` (`FromEdge`) and `A_face` (`FromFace`) read «Тип: Ручная». The point `P_vertex` (`AtVertex`) shows the same «Координаты» block as a manual point. The links are live: `A_edge` and `P_vertex` follow a change of the body width `w`, and «Пересобрать всё» keeps them. A two-point axis shows «Через 2 точки» with A and B correctly.
- **Source:** the panel offers only the manual/two-points switch and shows the Manual editor for `FromEdge`/`FromFace` (`gui/panels_props.rs:956-1060`). The point panel edits `at` and does not change `def` (`gui/panel_bits.rs:315-340`). [read in source]
- **Server policy:** none. The file is correct and the server reports `def` in `doc_info.datums`. Risk to users: a value typed in that panel silently turns a linked axis into a manual one (source, not run).

## F-179 Editing a datum point's coordinate in the properties panel is outside undo, and a revolve about an axis through that point does not follow later changes

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (needs the GUI).** Undo of a datum point edit in the panel and a revolve
  about an axis through the point were not probed; a reading of the 0.2 sources suggests the mechanism is gone.
- **Upstream:** [#397](https://github.com/QymIs-Tech/QymCAD/issues/397).
- **Observed in QymCAD.app (GUI check I, 2026-11-13, item 2.5):**
  - Q2.x was changed from −40 to −45 in the panel, under a `TwoPoints` axis `A_rev` that a 360° revolve `ring` uses. The axis tilted to [−0.45, 0.89, 0] and the ring rebuilt once, to a box of 16.6 × 28.9 × 30.0 that fits neither −40 nor −45.
  - «Правка → Отменить» stayed greyed out.
  - Q2 was then typed back to −40. The axis returned but the ring stayed tilted; only «Пересобрать всё» restored 40 × 10 × 40.
  - Again −45 gave the same stale box, and «Пересобрать всё» then gave 32.0 × 22.0 × 35.8.
- **Source:** the panel writes `at` directly (`panel_bits.rs:324-330`) without `begin_edit`. `Revolve.inputs()` has no `axis_datum` (`kind.rs:917-918`), so the revolve is re-run only when it is marked dirty explicitly. [read in source]
- **Server policy:** not reachable through the server. Point coordinates change only through `dimension_set` and `param_set`, which go through a full rebuild with checks, and a revolve about a two-point axis follows them (tested in `golden_datum_axis`).

## F-180 A primitive thinner than about 1e-5 mm builds silently wrong: a third of the volume, two faces, no error

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2 (the app limits it).** Primitive sizes are limited by the app (0.1..10000
  mm lengths, radius from 0.05, torus tube under the ring, 3..64 sides). Test:
  `golden_stage4a_parts::the_02_limits_refuse_at_creation_and_on_edits`.
- **Upstream:** QymIs-Tech/QymCAD#398.
- **Source:** the core checks only `size > 1e-9` (`above_zero`, `model/regen.rs:289`) and builds a box and a prism as an extrusion (`named_prism_job`) and a cylinder through the kernel; the fields of the app stop at 0.1 (0.05 for a radius), the properties panel and `dimension_set` have no minimum (`panels_props.rs:759-770`). [read in source]
- **Executed (`j0_probes::p1_sizes_below_the_field_minimum`, app data path):** exact volumes from 0.01 down to 1e-5 mm (box `dx` 1e-5, cylinder `h` 1e-5, prism `h` 1e-5, cylinder `r` 1e-4, torus `minor` 1e-5, sphere `r` 1e-3). At 1e-6 a box `dx`, a cylinder `h` and a prism `h` build with exactly 1/3 of the volume and 2 faces, `errors: []`; a prism `r` of 1e-5 has 0.72 of the volume and 6 faces, `errors: []`. Smaller still the app reports `OpFailed(ExtrudeContour)` or `EmptyResult`.
- **Server policy (refusal):** `primitive` and every later edit (`dimension_set`, `param_set`, formulas) hold the app's field minimums (box 0.1, cylinder `r` 0.05 and `h` 0.1, sphere `r` 0.05, cone `h` 0.1 and `r1` 0.01 at creation / 0 on edit, torus 0.1, prism 0.1). A file made in the app that is already below them opens with a warning (in the reply and in `doc_info`); that one size stays tolerated while it keeps the value it had, every other size of the node and that size moved out of the field are judged as usual, and the tolerance is kept by undo and carried by `part_copy` (`primitive::tests::*`). The fields' own 1e-9 float tolerance applies (`lo - 1e-9 ..= hi + 1e-9`, `n` within 1e-9 of a whole number; app source `tool_frame/mod.rs:163-178`, read). The core is also wider than the fields above 1e5 (a box of 1e12 mm has its exact volume); the upper limit is the field's policy, not a protection from a wrong result.

## F-181 A prism's side count is rounded and clamped without a word, and has no upper limit

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (warning).** A side count from a formula is still rounded
  by the app without a word in its report (2.5 gives a triangle, 3.5 a square; 2, 65, 0 and -4 are refused). The
  server compares the formula number with the one built and warns. Test:
  `golden_stage4a_parts::a_prism_side_count_from_a_parameter_is_rounded_with_a_warning`.
- **Upstream:** QymIs-Tech/QymCAD#399.
- **Source:** `prep_prism` takes `n = round(dim("n")).max(3)` (`model/regen/prep_ops.rs`); the app's field is whole-number 3..64, the properties panel is a free expression. [read in source]
- **Executed (`j0_probes::p3_prism_side_count_is_rounded_clamped_and_unbounded`):** `n` = 2, 2.5, 3.4, 0 and -4 build a triangle; 3.5 a square; 5.5 a hexagon; 65 and 1000 build an n-gon with n + 2 faces; `errors: []` throughout.
- **Server policy (refusal):** `n` must evaluate to a whole number in 3..=64 at creation and after every edit (`golden_primitives::the_prism_side_count_follows_dimension_set_and_a_formula`), like the polygon's `sides`.

## F-182 A cone with equal radii fails with a bare `OpFailed(Cone)`

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** A cone with equal radii builds (pi*100*10 = 3141.59). Test:
  `golden_stage4a_parts::sizes_keep_formulas_and_follow_parameters_and_dimension_set`.
- **Upstream:** QymIs-Tech/QymCAD#400.
- **Executed (`j0_probes::p5_cone_radii`, `p5b_cone_equal_radii_threshold`):** `r1 == r2` (10/10, 4/4, and 1e-7 apart) gives no body and `OpFailed(Cone)`; `10` against `10 - d` fails at d = 1e-7 and builds at d = 1.01e-7, so the core's threshold is 1e-7 (the server's `CONE_EQUAL`, equal to it, refuses exactly what the core fails on). The threshold is inferred from ONE radius pair (10 against 10 - d; the literal `10 - 1e-7` evaluates to a difference of 9.99999994e-8): the core's rule may be relative to the radius, which was not probed for other radii; 1e-5 apart builds with the exact volume. `r1` = 0 and 1e-6 build an apex cone (2 faces, exact volume); both radii 0 give `PrimitiveSizeNotAboveZero`. The app's fields allow every one of these, the failure shows only after the rebuild. Not silent.
- **Server policy:** a clear refusal before the rebuild when the radii differ by 1e-7 or less ("use a cylinder"), at creation and on every edit; the rest is left to the core (`golden_primitives::the_apps_field_limits_refuse_at_creation_with_the_document_unchanged`).

## F-183 Suppressing a primitive that was united into the Part's body hides the Part's body

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (not probed).** A primitive is one native node with
  `Combine::Add(Target::PartBody)` on 0.2; suppression of it was not probed; a reading of the 0.2 sources suggests the
  mechanism is gone. See F-185.
- **Upstream:** not filed.
- **Executed (`golden_primitives::delete_suppress_reorder_and_rollback_with_a_united_primitive`):** a box, then a sphere united into it (with or without the placement Move). Suppressing the sphere also unbuilds the union (`unbuilt: [sphere, union]` in the reply) and the box was consumed by that union, so the Part has no current body until the sphere is unsuppressed. The suppression itself is not silent (the reply names the nodes), and it is what the app's tree does with a `BodyBoolean` whose input is suppressed. Accepted, described in the tool. That the app's tree behaves so is inferred from the code (`BodyBoolean` with a suppressed input is not built), not run in the GUI. What follows when a NEW primitive is made on top of such an unbuilt union is no longer silent here: it is refused (F-185).
- **Related, also accepted:** `feature_delete` of the second primitive needs `cascade` (the union depends on it) and leaves the first; deleting the first primitive with `cascade` takes the union and leaves the second primitive as the Part's body.

## F-184 With several bodies in a Part the app unites a new primitive with the last one only

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **property, unchanged.** `Target::PartBody` is still the last non-mesh body of the Part.
  A primitive that does not touch it becomes slot 1 of its node (0.1.1: one body of two pieces). Test:
  `golden_stage4a_parts::a_second_primitive_unites_and_a_placement_is_a_pure_translation`.
- **Upstream:** not filed.
- **Source:** `finish_base_body` takes the LAST unconsumed non-sheet body of the same Part as `prior` (`model/timeline/state.rs:246-250`); the app's Part holds one body, but the server's `extrude op:"new_body"` can make several. [read in source]
- **Executed (`golden_primitives::in_a_part_with_several_bodies_the_primitive_unites_with_the_last_current_one_only`):** two blocks as two bodies, then a box primitive: united with the second block; the first stays untouched. Not refused: it is the app's own rule; the tool says so. A mesh piece as the last body: the app's own error `Body A was not built` (see F-185); an imported body: not tried here.

## F-185 A primitive united with a suppressed prior body gives an empty result without an error

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** Reproduced on 0.2: a primitive made while the
  last body of the Part is suppressed is "successful", with no body and no error (`Unbuilt{InputSuppressed}` is not an
  error). The server refuses a new node left unbuilt by a suppression. Test:
  `e56_suppress::e56_stdio_primitive_over_a_suppressed_body_is_refused`.
- **Upstream:** QymIs-Tech/QymCAD#401.
- **Source:** `finish_base_body` takes the Part's last unconsumed non-sheet body above the rollback bar as `prior` whether or not it is built (`model/timeline/state.rs:246-250`); a suppressed base feature, or a union cascaded out by a suppressed input (F-183), leaves such a body with no mesh. A mesh piece has no B-rep, and there the app reports an error. [read in source]
- **Executed (`j0_probes::p14_a_primitive_over_an_unbuilt_prior_is_empty_without_an_error`, app data path):** a box, suppressed, then a sphere united with it: the union has no shape and no volume, `errors: []`; the new primitive is gone from the model without a word. The same over a suppressed united primitive (the F-183 chain) was reported by the independent review's run on the server path; it was not re-run without the guard here.
- **Server policy (refusal):** `primitive` is refused when the body it would unite with is suppressed or cascaded out by a suppressed input (`suppression_unbuilt`; `golden_primitives::a_primitive_over_a_prior_body_that_is_not_built_is_refused_f185`), with the document unchanged; unsuppress the prior first. Not refused: a prior that is unbuilt for another reason (a mesh piece without a B-rep): the app's own visible error `Body A was not built` rolls the action back (`golden_primitives::a_primitive_over_a_mesh_body_is_left_to_the_app`, run; the reviewer's run agreed).

## F-186 A file saved with a Part active opens in the app as unsaved ("*")

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (needs the GUI).** Whether a file saved with a Part active opens as
  unsaved was not checked.
- **Upstream:** already reported as QymIs-Tech/QymCAD#311.
- **Source:** the unsaved-work key hashes `active_component` (`qymcad-core/src/model/keys.rs:195`). On open the GUI takes the saved key first, and then the next command sync sets `active_component` from the window's context path, which an open leaves at the root (`qymcad/src/gui/commands.rs:65`, `io_jobs.rs:169`). [read in source]
- **Observed (GUI check J, 2026-11-13):** both server files (`active_component` = the last Part made) show "*" on the first frame after opening. The same document saved again by the app (its `active_component` is the root) opens clean. The only other differences in `document.ron` are `created` and `saved_by`.
- **Server policy:** accepted. The file holds what the app itself writes when it is saved from inside a Part. Writing the root instead would hide #311, so the server does not do that.

## F-187 A split plane 1e-6..1e-5 mm from a face, or through a torus's axis, builds green without splitting; near a face it also damages the body

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** Reproduced: a plane at 9.999999 on a 40 x 30 x
  10 block builds green with 6 faces before and after and an area 1e-4 mm2 smaller; split faces use `ChangesFaces`,
  which always passes. The server refuses after the edit (health check). Test:
  `golden_stage6b_surfaces::split_face_cuts_every_face_and_refuses_what_0_2_builds_wrong`,
  `k1_split_face::refusals_are_tool_errors_that_say_what_to_do_and_leave_the_document`.
- **Upstream:** QymIs-Tech/QymCAD#403.
- **Source:** `qym_shape_split_faces` (`occt_io.cpp:2171-2220`) sections the body with an infinite plane and refuses only when `added == 0` or `IsDone()` is false; the app's pre-check `ask::splits_faces` is the same question and answers "divides" in the gap. [read in source]
- **Executed (`k0_probes::p3a..p3d`, `p5`, app data path):** on a 40 x 30 x 10 block, a plane at z = 10 - d for d between 1e-6 and 1e-5 (and at z = 1e-6 above the bottom, and by a 45-degree cube's edge) leaves the node GREEN with 6 faces before and after; the body is damaged: the tolerance grows (bbox +6e-7 .. +5e-6), the volume falls by 8e-4 (d = 1e-6) .. 8e-3 (d = 1e-5). At d <= 5e-7 the app fails visibly (`OpFailed(SplitFaces)`), at d >= 1e-4 it splits normally (6 -> 10). A torus cut through its axis (y = 0, or its own face as the plane) gives 1 face -> 1 face, green; a sphere through a meridian fails visibly. The plane 1e-5 above the bottom face splits normally (`golden_split_face`).
- **Server policy (refusal):** after the rebuild of the node the result must have more faces than its source, otherwise creation and every later rebuild is refused with the reason (`golden_split_face::a_plane_a_hair_from_a_face_gains_no_face_and_is_refused_f187`, `an_edit_that_moves_the_plane_into_the_gap_is_refused_and_rolled_back`); a plane the pre-check or the app itself rejects keeps its own text.

## F-188 An edit that changes which faces a Split faces node cuts moves the ids of its pieces onto other pieces

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** Reproduced: on a U-shaped block a cut XZ at y
  10 gives 8 new ids; an edit y to 2 builds green and hands 4 of the same ids to other pieces. The server refuses an
  edit that changes the set of new ids, and remembers cuts a suppression or a rollback leaves out for the session (a
  document saved with the split suppressed opens without that memory). Test:
  `golden_stage6b_surfaces::an_edit_that_changes_which_faces_a_split_cuts_is_refused_f188`,
  `round_d2::d2_3_a_suppressed_split_does_not_forget_what_it_cut`.
- **Upstream:** QymIs-Tech/QymCAD#404.
- **Source:** the first piece of a cut face keeps the face's id and the rest get fresh ids in OCCT's order; the app has no check on edit (Split body counts its pieces, `update.rs:388-396`; Split faces does not). [read in source]
- **Executed (`k0_probes::p2`, `p2b`, `p2c`):** a U body (a 40 x 30 x 20 block less a slot 20 wide and 10 deep from the top) cut at z = 5, then the offset edited to 15: the cut walls go from 4 to 6 faces and the body from 14 to 18; all 14 old ids stay, four new ones appear, but id 837 (a wall piece of 400 mm2) now stands on a tower of 50 mm2: a push_face on that id moves 50 mm3 instead of 400, without an error. An L body, 5 -> 15: the id of the x = 20 piece vanishes and the consumer "found by place" takes the whole wall (+300 against +150). A simple edit within one topology (offset 5 -> 3 -> 7, the body's height) never swaps ids (`p1a..p1g`): the lower piece keeps the old id for XY z and XZ y, the higher for YZ x.
- **Server policy (refusal):** a rebuild of an existing node (`param_set`, `dimension_set`, an edit upstream, reorder, unsuppress, rolling the history forward) is judged against the pieces the node last cut that were ACCEPTED (`Session::split_face_witness`: id, local bounding box, whether this node cut it, and the point its plane passed through; kept while the node is suppressed or past the rollback bar, in the undo snapshot and rolled back with a refused edit; recorded again when a file is opened: a node that is suppressed or past the rollback bar in the file is measured by building it on a copy of the document where it is active, and a node whose topology cannot be read, or that cannot be built there, gets a witness with no pieces, so an edit rebuilding it is refused; a node the app had already failed when the file was opened has none and is judged as a creation once an edit makes it build). Only the faces this node cut are compared (the id is not in the source, or its area differs): the set of cut ids must be the same, and each id must stay on its piece. A piece stays on its side of the cutting plane (the plane as it was and as it is now) and, among the cut pieces on that side with a similar normal, the new piece must lie clearly nearer (by a margin of 10 per cent) to where its own old piece was than to any other, where the old ones are moved by the plane's movement along its normal (a plane that follows a face of a body that grew takes its cut along) or, failing that, by the mean movement of the cut pieces (the whole body was moved by a parameter). A piece alone on its side with its normal has nothing to swap with, so a body resized far beyond its pieces (a filleted block from 30 to 60 mm) keeps its ids; the earlier bounding-box overlap rule refused it. A change of faces the node did not cut (a fillet below it) is not refused. A tie is refused; recreate the split (`golden_split_face::an_edit_that_changes_which_faces_are_cut_is_refused_f188`, `a_cut_that_moves_with_its_plane_is_the_same_cut`, `a_block_with_rounded_corners_can_be_resized_without_moving_a_cut_id`, `a_body_moved_by_a_parameter_further_than_its_size_keeps_its_cut_ids`, `a_split_saved_not_built_comes_back_without_an_edit_and_is_judged_by_what_it_cut_after_one`, `the_copy_of_a_suppressed_split_is_measured_not_stuck`, `a_change_of_a_face_the_split_did_not_cut_is_not_refused`, `a_suppressed_split_does_not_forget_what_it_cut`, `a_split_past_the_rollback_bar_does_not_forget_what_it_cut`, `the_first_edit_after_opening_is_judged_against_the_pieces_of_the_file`, `a_change_upstream_that_moves_the_cut_faces_is_refused`, `split_face::tests`).

## F-189 A second split that crosses the first, or runs parallel on the wrong side, repeats face ids

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** Reproduced: a second Split faces below the
  first (XY 6 then XY 3) gives 14 faces and 10 distinct ids; the app only warns "Several faces share a persistent id".
  The server refuses. Test: `golden_stage6b_surfaces::split_face_cuts_every_face_and_refuses_what_0_2_builds_wrong`,
  `k1_split_face`.
- **Upstream:** QymIs-Tech/QymCAD#405.
- **Executed (`k0_probes::p14`, `p14b`, `p14c`):** on the block, a second split BELOW the first along z (3 after 6, 6 after 8, 3 after 5, 2 after 9) gives 14 faces with 10 distinct ids; the same with the first above is clean (6 after 3, 7 after 5, 9 after 2). Every CROSSING pair (XY then XZ or YZ, XZ then XY, YZ then XZ) gives 16 faces with 14 distinct ids. Parallel planes along y repeat ids when the second is lower (5 after 0 repeats, 0 then 5 is clean); along x the order is the other way (0 then -7 is clean), the side whose piece keeps the id. The volume, the validity and `Rebuild` are fine; `Rebuild.warnings` is empty; the repeats survive save and open; only `topology.warnings` shows them, with a text about a "revolved cone" that misleads here. Which pairs are clean was measured on the block only.
- **Parallel splits in a row (`k0_probes::p14d`, a block, offsets across its extent):** clean splits before the first repeat: along z and y rising 2, falling 1; along x falling 4, rising 1. So a body takes only a few `split_face` cuts in a row, whatever the order, and the next one repeats ids.
- **Server policy (refusal):** a result with fewer distinct face ids than faces is refused at creation and at every rebuild (`golden_split_face::a_second_split_below_the_first_has_duplicate_face_ids_and_is_refused_f189`, `a_third_parallel_cut_is_refused_and_the_text_says_what_to_do`, `an_edit_that_turns_the_order_of_two_splits_is_refused_f189`, `reordering_two_splits_into_the_bad_order_is_refused_and_leaves_the_document`). The refusal does not promise an order that works; it names `split` (separate bodies) for more pieces. A cross cut of one body is not possible with this tool. A file the app made with repeated ids opens with a warning that names the node and the way out (feature_suppress or feature_delete it); `topology` and face selections on its body say the same (`a_file_that_is_already_wrong_opens_with_a_warning_that_names_the_way_out`).

## F-190 A plane taken from a face stays at its creation place when the face has gone

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** Changed: with `w` 30 the app builds and the
  pieces get other names (not the 0.1.1 stale plane); the F-188 check catches it. A question for the authors (#406). A
  first probe saw the app refuse ("Split faces 1: Input Primitive 2 was not built"); the test `f190_...` shows it
  building, and the test is the one followed. Test: `findings_recheck::f190_a_plane_face_that_disappears`.
- **Upstream:** QymIs-Tech/QymCAD#406.
- **Source:** `resolve_face` returns the centre and normal stored at creation when the face's id is no longer on the body (`refs.rs:266-281`); `rebind_lost_face_refs` handles sketches only and `SplitFace.face` is not in it. [read in source]
- **Executed (`k0_probes::p8`):** the plane is the top of the lower of two boxes (offset -5); the upper box is lowered until the union eats that face: the node stays GREEN, the plane stays at z = 5 from creation while the body's top is now z = 16. While the id is alive the plane follows the face (height 10 -> 14: plane 5 -> 9).
- **Server policy (refusal):** a rebuild is refused when the face of the plane is no longer on its body (`golden_split_face::a_plane_taken_from_a_face_that_disappears_is_refused_f190`: an edit that closes the gap between two boxes). When a file is opened, F-187, F-189 and F-190 are judged on every active Split faces node by its stored geometry, also for nodes the open did not rebuild: a warning names the node and the way out, the file is not changed.

## F-191 A curved face used as the cutting plane gives an unpredictable plane

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (by code only).** By reading the code 0.2 refuses a curved cutting face
  (`FaceNotFlat`); the server refuses earlier (`split.rs`). Not run.
- **Upstream:** QymIs-Tech/QymCAD#407.
- **Source:** the app takes any face under the cursor and builds the plane from its centre and a normal averaged over the face (`face_under_cursor`, `FaceKey.normal`). [read in source]
- **Executed (`k0_probes::p6`):** no error: a cylinder gives a plane x = 0 through its axis (normal (-1,0,0)), a sphere x = 0 (4188.771 against 4188.790, -4.5e-6 volume), a cone an inclined plane (3 -> 7 faces), a torus a no-op; each reads as a reasonable cut and none is the surface.
- **Server policy (refusal):** a face that is not planar is refused as the plane, as in `split` (`golden_split_face::a_curved_face_as_the_plane_is_refused_with_the_document_unchanged`). The faces CUT may be curved: the app handles them (`k0_probes::p5`: cylinder across 3 -> 4, through the axis 3 -> 6, a cone, a sphere's equator).

## F-192 Suppressing a Split faces node gives its consumers the whole face

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (no probe).** Suppressing a Split faces node and what its consumers see
  was not probed on 0.2.
- **Upstream:** not filed.
- **Executed (`k0_probes::p11`, `golden_split_face::suppressing_the_split_gives_a_consumer_the_whole_face_f192_and_unsuppressing_returns_the_pieces`):** a push_face on the upper piece of the x = 20 wall moves 150 mm2 of it; with the Split faces node suppressed the consumer stays green, "found by place", and moves the whole wall (300 mm2); unsuppressing returns the pieces. The consumer's id is gone from the unsplit body, and the app looks the face up by its place.
- **Server policy:** accepted, not refused; the tool description says it, and `feature_suppress` of a Split faces node adds a note to its reply (`suppressing_a_split_warns_that_its_consumers_will_take_the_whole_face`). The pieces the node cut stay remembered while it is suppressed: unsuppressing after an edit that would move them is refused (F-188).

## F-193 A fillet on the edge of one piece rounds the whole chain of that edge

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (no probe).** No separate probe; the mechanism is F-064 (an explicit
  reach option).
- **Upstream:** not filed.
- **Executed (`k0_probes::p15`, `p15b`, `golden_split_face::a_fillet_on_the_edge_of_one_piece_rounds_the_whole_edge_f193`):** a fillet picked on the upper 5 mm piece of a corner edge removes the volume of the whole 10 mm corner; the seam edge itself between the pieces gives a visible `AllEdgesSmooth`. The pieces of a straight edge are one chain to the fillet.
- **Server policy:** accepted; the tool description says it.

## F-194 The app's pre-check of a Split faces plane measures in the world frame; the build cuts in the body's local frame

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **fixed in 0.2.** The pre-check and the build use the body's local frame (6 to 10 faces,
  z = 5 on a Part placed at 100). Test: `findings_recheck::f194_split_face_on_a_placed_part_cuts_at_the_local_offset`.
- **Upstream:** QymIs-Tech/QymCAD#408.
- **Source:** `apply_split_face_cmd` converts the plane from world to the body's local frame for `ask::splits_faces` (`apply/faces.rs:134-148`), while `prep_splitface` takes the stored plane as it is (`prep_ops.rs:272-289`, no transform). [read in source]
- **Emulated (`k0_probes::p10`; the GUI was not run):** a Part placed +100 in z with a base XY plane at offset 5 cuts at the LOCAL z = 5 (edges at z 0 / 5 / 10, 10 faces); an emulated pre-check in world coordinates says "splits nothing" for world z = 5 and "divides" for world z = 105, where the build with offset 105 cuts beside the body (red).
- **Server policy:** the pre-check is asked of the same shape in the same local frame the build uses; for a face plane the offset runs along the face's outward normal (said in the description and in the refusal); the tool description says that base planes and offsets are local to the body's Part (read the bounds in `doc_info`). What the app's own pre-check says on a placed Part is inferred, not run.
## F-195 ron 0.12.2 scans the rest of the input for ".." on every number it skips

- **Version:** ron 0.12.2 (dependency of the server, not of the app).
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (no RON parser here).** The server parses no RON of its own; the
  `ron` of the QymCAD crates is 0.12.3 in `Cargo.lock`, which bounds the scan.
- **Upstream:** not filed.
- **Source:** `Parser::next_bytes_is_float` runs `self.src()[skip..].find("..")` over the whole remaining input for every number (`ron-0.12.2/src/parse.rs:1040`). A deserialize that skips most of a large document through `IgnoredAny` is quadratic in its size. [read in source]
- **Observed (external review, 2026-11-15, `sample` profile of `doc_open`):** a 1.96 MB `document.ron` with 44 884 numbers spent 5618 of 6150 ms in this search, inside the server's check for QymCAD 0.1.0 spline records (F-075); the app's own typed load of the same file took 43 ms.
- **Server policy:** the F-075 check reads the document only when the text holds the word `splines`; a document without such records is not parsed again. Files that do hold them keep the old, slow but correct path.

## F-196 Shell of a sheet builds a smaller sheet with the open face's neighbours cut back, with no error

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (the server refuses first).** The server refuses a shell of a sheet
  (`native_finish.rs`); what the 0.2 app does with it was not probed. Test:
  `findings_recheck::f196_f197_f201_f205_sheet_tools`.
- **Upstream:** not filed; not reproducible in the GUI (the GUI has no shell of a sheet).
- **Source:** `shell_op` refuses a shell that "hollowed nothing" only when the source has volume (`vol_was > 1e-9`, `qymcad-kernel/src/ops/shell.rs:53`); a sheet has volume 0, so that check is skipped and the kernel's result is taken as it comes. Core refuses Fillet and PushFace on a sheet (`NeedsSolidNotSheet`, `PushFaceOnSheet`) but not Shell. [read in source]
- **Executed (`t0_probes::the_app_shells_a_sheet_into_a_smaller_sheet_without_an_error_f196`, core API only; the refusal is `sheet_bodies::shell_of_a_sheet_is_refused_with_the_document_unchanged_f196`):** a ruled `loft surface:true op:new_body` between a 20 x 16 rectangle on XY and the same rectangle at z = 10 gives a tube of four planar faces (720 mm2, volume 0, open at both ends). `shell` with the +x wall (160 mm2) as the open face, thickness 1, inward: green node, body still a sheet with volume 0, area 520 (not 720 - 160 = 560): the two neighbouring walls are cut back by 2 mm, bbox x -10..8 instead of -10..10. The -y, +y and -x walls as the open face give 480, 480 and 520 in the same way. Centred: area 540, x up to 9. Outward: native refusal "The result is an empty body". A solid block shelled the same way gives the wall (20 x 16 x 10, top open, 1 mm: 932 mm3).
- **GUI check (2026-11-16, tester session, QymCAD.app):** NOT reproducible in the GUI: on a Part holding the loft sheet the Shell icon answers «В детали нет тела — сначала построй тело» and the tool does not open. The silent wrong result is reachable only through the core API (no GUI guard in core). **Not an upstream issue** as a GUI defect; the server keeps the GUI's limit and refuses shell on any sheet.
- **Server policy (refusal):** `shell` of a sheet is refused at creation, naming the body and pointing to `thicken`, which is what gives a sheet a wall. A Shell node a GUI file already holds on a sheet is not judged. No workaround is written.

## F-197 Chamfer picked together with the boundary edges of a sheet leaves those edges unchamfered, with no error

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (the server refuses first).** The server refuses a chamfer of the
  boundary of a sheet (`native_finish.rs`); what the 0.2 app does was not probed. Test:
  `findings_recheck::f196_f197_f201_f205_sheet_tools`.
- **Upstream:** not filed; not reproducible in the GUI (sheet edges cannot be picked there).
- **Source:** the public edge-face pair API omits one-sided sheet boundaries (the existing `chamfer_adjacency` note); the kernel chamfer has nothing to bevel on a free edge. [read in source, inferred for the kernel part]
- **Executed (`t0_probes::the_app_chamfers_only_the_shared_edges_of_a_sheet_and_says_nothing_f197`, core API only; the refusal is `sheet_bodies::chamfer_on_a_sheet_takes_shared_edges_and_refuses_boundary_edges_f197`):** on the tube of F-196 (4 edges shared by two faces, 8 one-sided boundary edges) a symmetric chamfer 1 on all 12 line edges is green and gives area 696.569 = 720 - 4 x 10 x (2 - sqrt 2): only the four shared edges were bevelled, the eight boundary edges were left as they were. A boundary edge alone fails natively as "chamfer 1.00 too big" (a misleading reason). A chamfer on one shared edge is right (area 714.142 = 720 - 10 x (2 - sqrt 2)). The asymmetric case was already refused (`sheet_boundary_cannot_silently_become_symmetric`).
- **GUI check (2026-11-16, tester session, QymCAD.app):** NOT reproducible in the GUI: Chamfer answers «В детали нет тела — сначала построй тело» on a sheet-only Part, and sheet edges cannot be picked. The silent result is reachable only through the core API. **Not an upstream issue** as a GUI defect; the server keeps the GUI's limit and refuses chamfer on any sheet (previously only selections with boundary edges).
- **Server policy (refusal):** a chamfer whose selection holds a one-sided boundary edge of a sheet is refused at creation, naming the body and the edges; shared edges chamfer as in the app. A Chamfer node a GUI file already holds is not judged.

## F-198 Stitch with a tolerance wider than the gap between two sheets builds a "solid" that encloses nothing, with no error

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** Reproduced: two parallel 60 x 40 sheets 5 mm
  apart with tolerance 5.1 stitch to a green SOLID with kernel volume 4000 and area 4800, while the display mesh
  encloses nothing (at 4.9 the app refuses: "Nothing was stitched"). The server refuses when the kernel volume and the
  mesh volume differ by more than 5 percent, also after a `param_set` that turns a stitch into a false solid or a
  later operation absorbs it; `doc_open` warns about a false stitch. Test:
  `golden_stage6b_surfaces::stitch_joins_sheets_into_a_sheet_or_a_solid_and_refuses_a_false_solid_f198`,
  `round_d2::d2_2_a_document_holding_a_false_solid_opens_with_a_warning`,
  `round_d2::d2_2_a_false_solid_consumed_by_a_later_operation_is_refused_too`,
  `round_d2::d2_2_an_edit_that_makes_a_stitch_a_false_solid_is_refused`.
- **Upstream:** QymIs-Tech/QymCAD#410.
- **Source:** `qym_shape_stitch` sews with `BRepBuilderAPI_Sewing` and makes a solid when no free edge is left (`occt_helical.cpp:1071`); the Stitch field allows a tolerance up to 10 mm (`start_stitch_cmd`). [read in source, inferred for the sewing part]
- **Executed (`t2_probes::the_app_sews_parallel_sheets_into_a_solid_that_encloses_nothing_f198`, core API only; the refusal is `surface_replace_stitch::a_tolerance_wider_than_the_gap_is_refused_f198`):** a 60 x 40 plate's top copied (z 12) and the top lifted by 5 (z 17), stitched. Tol 4.9 and below: native "surfaces share no edges - nothing to stitch". Tol 5.1, 6 and 10: green node, `sheet` false, kernel volume 4000 mm3, the body's mesh volume 0 (the mesh is flat). Gap 1 / tol 2 and gap 0.5 / tol 1 behave the same (volumes 800 and 400, mesh 0). A real stitched solid agrees with its mesh (plate 28800, cylinder pi r^2 h).
- **Root cause context:** the app allows a knit tolerance up to 10 mm. SolidWorks caps its Knit tolerance at about 0.1 mm and Fusion and Inventor advise a small one, so an over-wide tolerance there cannot collapse a gap; here it can. The server keeps the app's range (the tool is the app's action with the app's limits) and refuses the collapsed result instead. [web: SolidWorks Knit Gap Control and `ISurfaceKnitFeatureData`, Autodesk Fusion/Inventor help; not run in those programs]
- **Server policy (refusal):** after the rebuild, a Stitch node whose result is a solid is refused, at creation and on every later edit, with the document unchanged, when its kernel volume and the volume enclosed by the EXACT reporting mesh (the one `doc_info` measures: 0.005 mm deflection, never the display mesh) differ by more than that mesh can explain: `area * deflection` (a chord lies at most `deflection` inside a curved face, so the mesh volume is off by at most that) plus 0.1 % and 1e-6 mm3, signs ignored (`collapsed_solid`). The message gives both volumes and says the tolerance is most likely wider than the gap. A sheet result of a wide tolerance is sewing within the tolerance and is not judged; a partial mesh is not judged either. No workaround is written.
- **Why not the display mesh (review round TR, item 1):** the first version compared with the document's display mesh by a flat 5 %. That mesh's error grows with `GeomQuality` and with thinness, and it refused real thin curved solids: a 40 mm chord / R200 lens, 100 long, stitched from its four faces (kernel 2674.7 mm3) came out 11.1 % short at Draft (2377.0) and 6.2 % short at Normal (2507.2). `surfaces_tests::a_thin_curved_stitched_solid_is_not_refused_at_any_quality` pins that case at Draft, Normal and Fine; `a_collapsed_stitch_is_refused_for_small_gaps_too_f198` pins gap 0.5 / tol 1, gap 1 / tol 2 and gap 0.1 / tol 0.2.

## F-199 Patch over edges that make more than one boundary builds the surface over one of them and drops the rest, with no error

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** The app's pre-check lets two rings pass.
  Without the server's check the patch spans 1200 mm2 over the outer ring only. The server refuses (the stored edges
  make more than one chain). What 0.2 builds for two rings is not known beyond that probe. Test:
  `findings_recheck::f199_a_patch_over_two_rims_is_refused`,
  `golden_stage6b_surfaces::patch_spans_one_rim_and_refuses_two_f199`.
- **Upstream:** QymIs-Tech/QymCAD#411.
- **Source:** the app's `patch_boundary` (`apply/faces.rs:67-90`) only asks that every end of the picked edges meets one other end (and that rings close on themselves), so two closed loops, or a loop and a ring, pass; the kernel's `qym_shape_patch` fills one wire (`occt_helical.cpp:1163`) and prints "WireFromList: can't find the next edge. The wire is not complete, some edges are lost." [read in source, inferred for the filling part]
- **Executed (`t4_probes::the_app_spans_one_boundary_and_drops_the_other_edges_f199`, core API only; the refusal is `patch::outer_and_inner_rim_are_different_boundaries_and_not_both_f199` and `a_chain_and_a_ring_are_two_boundaries_f199`):** the four outline edges of a 40 x 30 x 10 block's top and the ring of a hole 20 across in it: the node is green, the surface is ONE face of area 1200 with FOUR edges (the outline; the ring is not on it). The outer and the inner outline of a shelled 40 x 30 x 20 opening together: the same, area 1200, four edges. The top and the bottom ring of a hole: native "The result is an empty body" (no silent result). One ring alone is a disc, one chain alone is its face (1200), the inner outline alone 936.
- **Server policy (refusal):** a patch whose picked edges make more than one boundary (every ring is one; other edges are one boundary where their ends meet on the app's 1e-4 mm grid) is refused at creation and on a re-pick, naming the number of boundaries; the document is unchanged. No workaround is written (no picking of one boundary for the user).

## F-200 The GUI takes a sheet as the object of only some tools; the core API takes it in more

- **Version:** v0.1.1-dev.20261026, source f25f27d, QymCAD.app 0.1.1 (GUI check 2026-11-16, tester session, hands through the GUI, nothing saved).
- **On v0.2.0-dev.20261211:** **not rechecked (the app's own rule not rechecked).** The server still refuses a sheet
  as the object of `hole`, `chamfer`, `shell`, `draft`, `remove_face`, `mirror`, `split`, `split_face` and as A of
  `body_boolean`. Which of these the 0.2 app itself accepts was not probed. Test: `golden_stage6a_faces`, `t0_sheets`.
- **Upstream:** not filed; this is a limit of the GUI, not a defect.
- **Observed in the GUI** (fixtures: A, a Part holding only a loft-surface tube; B, the same tube plus a solid block, a loft «Поверхность» 20×16×10 and an extrude 40×30×10): in A every solid tool (fillet, chamfer, shell, hole, draft, push face, remove face, split, split faces, mirror, both arrays, boolean) says «В детали нет тела — сначала построй тело» (the boolean: «Сначала выберите тело A…», the sheet cannot be A). In B the tools open, and a click on the tube's face or edge is rejected «Здесь ничего нет» by fillet, chamfer (edge), shell, hole, draft, push face and remove face. Split body, split faces and mirror take the tube's face only as a PLANE and act on the block (the tube itself is not cut or mirrored: «Плоскость выбрана, но тела не режет», «Эта плоскость не делит грани»). Boolean with the tube as B: cut and intersect fail «Булева не получилась…» / «У тел нет общего объёма…», union is accepted and the node then fails «Булева тел не удалась». Accepted as the object: thicken, linear array, circular array (copies stay sheets by the body count), stitch, trim, recognise, measure.
- **Executed (core API, with no GUI guard; the server's own tests of the old behaviour):** hole cut round openings in the walls of the tube, draft tilted a wall, mirror (keep or not) gave the image sheet, a sheet cut by a solid in `body_boolean` gave 720 - 2 x 12 x 6 = 576 mm2; remove_face, split, fillet and push_face were refused natively. The numbers stay in ADR 0059 (table, column "Core API"); the tests that produced them are replaced by the refusals below.
- **Server policy (refusal):** a sheet as the object of `hole` (face and sketch placement), `draft`, `remove_face`, `split`, `split_face`, `mirror` and as A of `body_boolean` is refused, naming the body as a sheet and the tool, with the document unchanged (`sheet_bodies::the_tools_the_gui_does_not_offer_on_a_sheet_are_refused_with_the_document_unchanged_f200`, `t0_sheets::the_tools_the_gui_does_not_offer_on_a_sheet_are_refused_through_the_tools_f200`). The re-pick (`feature`) of shell, draft and remove_face on a node that sits on a sheet (a GUI file) is refused the same way. A sheet's FACE still serves as the plane of split, split_face and mirror, as in the GUI, and a sheet as B of `body_boolean` is left to the kernel's own refusal. Arrays, move, thicken, stitch, trim, measure and the surface tools take a sheet as before. Shell and chamfer keep F-196 and F-197. No workaround is written.

- **GUI check, sheet as A (2026-11-17, tester session, installed QymCAD 0.1.1):** the boolean does take a sheet as A when its feature node («Смещение поверхности») is selected in the tree before pressing «Булева» (a click on the sheet in the viewport selects nothing). With an offset-surface sheet as A and a solid block as B, no type builds a result: union «Булева тел не удалась (нет пересечения или тела не связаны?)»; intersect refused when B is picked («У тел нет общего объёма…»); cut, with the sheet through the block, «Результат — пустое тело», and with the sheet above the block it reports success while the block disappears and only the sheet is left. Checked after (same day): with a solid A, a cut whose B misses is an explicit error («Вырез не снял ничего: инструмент не пересекает деталь…», red node, A intact), and a B that overlaps is consumed as the tool, as usual. So the sheet case, a miss reported as success with B gone, departs from the app's own solid behaviour: F-205. The server's refusal of a sheet as A stands; its message names these outcomes.

## F-201 Thicken of a sheet goes along the sheet's own face normal, which for a loft depends on the order of its sections

- **Version:** v0.1.1-dev.20261026, source f25f27d, QymCAD.app 0.1.1 (GUI check 2026-11-16).
- **On v0.2.0-dev.20261211:** **property, unchanged.** Thicken of a sheet goes along the sheet's own face normal (+2
  gives 24 x 20, -2 gives 20 x 16). 0.2 keeps the sheet and welds the plate onto the solid body of the Part (F-216).
  Test: `findings_recheck::f196_f197_f201_f205_sheet_tools`.
- **Upstream:** not filed; not a defect.
- **Source:** `apply_thicken_cmd` (`qymcad-part/src/apply/solids.rs`) refuses only |t| < 1e-9 and passes `t` to `add_thicken` as typed; `prep_thicken` (`qymcad-core/.../prep_ops.rs`) gives the evaluated value to `thicken_face`; for a sheet (`qym_shape_kind == 2`) `qym_shape_thicken_face_join` (`occt_io.cpp`) runs `BRepOffset_MakeOffset` on the whole shape with the signed `thickness`. No negation or side choice on the way. [read in source]
- **Executed (`sheet_bodies::a_sheets_thicken_follows_its_own_face_normal_and_takes_the_whole_sheet`):** the 20 x 16 x 10 tube lofted low section first has the -x wall (x = -10) with the normal [-1, 0, 0]; thicken +2 gives the outer box 24 x 20 x 10 and -2 gives 20 x 16 x 10. The same tube lofted top section first has [1, 0, 0] there; +2 gives 20 x 16 x 10, the outer box the GUI tester saw for his +2 on a wall with the normal [1, 0, 0]. Picking any of the four faces gives the same solid (the whole sheet is offset). [executed]
- **Server policy:** no change of sign: the same input gives the same solid as the app on the same sheet. The tool text says the sheet's normals follow its section order and one face offsets the whole sheet.

## F-202 A parameter edit leaves a derived datum and what turns or mirrors about it on the old geometry

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not applicable in 0.2 (rebuild is by recipe key).** A parameter edit rebuilds a
  derived datum and what reads it. Established by reading the 0.2 sources.
- **Upstream:** not filed; not reproducible in the GUI. Checked 2026-11-17 by the tester on the installed QymCAD 0.1.1 (binary of 2026-10-23; whether it matches f25f27d was not checked): a plane at offset 0 from the +X face of a block of width `w` went from x=10 to x=20 when `w` went from 10 to 20, and a mirror of the block about it from 20x10x10 to 40x10x10, with no full rebuild. The server-only path (ADR 0017 removed) is what showed the defect.
- **Source:** the GUI marks after a parameter edit only what mentions the changed names (`mark_changed_params_dirty`, qymcad-ui-state `lib.rs:426-435`), and the rebuild plan follows `FeatureKind::inputs` (`qymcad-core/src/feature/kind.rs:895`). `inputs` give a circular array its axis and a mirror or split its datum, but a `DatumAxis` node has no inputs (its `TwoPoints` points, `FromEdge`/`FromFace` body), nor a `DatumPoint` `AtVertex` (its body), nor a `Plane` with `OffsetFace` (its body) or `OffsetPlane` (its parent); `Revolve` omits `axis_datum`. A parameter that moves the source therefore leaves the datum and its consumers unbuilt. [read in source; the GUI outcome predicted from it was disproved by the GUI check above, the cause there not traced]
- **Executed (core API, server path without the blanket dirtying of ADR 0017):** `golden_datum_axis::an_edge_axis_follows_the_edge_when_the_block_changes` (the array stayed about the old edge: -35 instead of -40), `a_two_point_axis_follows_its_points_and_a_collapse_is_refused` (-35 instead of -25), `golden_param_propagation::a_mirror_about_a_face_derived_datum_follows_the_face_on_a_parameter_edit` (the mirrored block at 23 instead of 43), `an_axis_through_vertex_points_follows_the_vertices_on_a_parameter_edit`.
- **Server policy:** ADR 0064: a parameter edit marks those datums dirty while their source is in the plan, so their consumers rebuild.

## F-203 A component pattern about an assembly datum axis stays where it was when a parameter moves the axis

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (no sample).** The server makes no component patterns; by reading the
  code the axis is read from the live body at each rebuild (`qymcad-rebuild/src/assembly.rs`). Upstream #412.
- **Upstream:** QymIs-Tech/QymCAD#412.
- **Executed (GUI, 2026-11-17, by the tester on the installed QymCAD 0.1.1, binary of 2026-10-23):** an assembly axis on the vertical edge x=`w` of a Part's block, and a circular component pattern of another Part about it. Changing `w` moved the axis at once (origin [30,0,5] to [20,0,5]), but the pattern copies stayed at (15,-25.98) and (45,-25.98) instead of (10,-17.32) and (30,-17.32), after two full rebuilds and a re-entered count as well.
- **Source:** not traced. `regen/run.rs` resolves the patterns before the node pass (line 202) and again after it (line 745, "the copies of a pattern turned about a datum axis follow the axis this pass resolved"), so the order of the passes is not the cause. [read in source]
- **Server policy:** the server creates no component patterns; it reads them in opened documents only.

## F-204 The copies of a component pattern are drawn at the origin, though their placements are right

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **not rechecked (no sample).** The server makes no component patterns, so the copies
  could not be drawn to check. Upstream #413.
- **Upstream:** QymIs-Tech/QymCAD#413.
- **Executed (GUI, 2026-11-17, tester session, installed QymCAD.app 0.1.1-dev.20261026):** Part 1 a block 36×18×10, Part 2 a cylinder R10 H20 at the origin, a circular component pattern of Part 2 about an axis on the block's vertical edge at (36, 0), 6 copies over 360°. Nothing is drawn round the edge; with the original hidden a cylinder is still drawn at (0, 0). Copy (2) shows «Размещение в сборке» X 18, Y −31.1769 (the right turn of (0, 0) about (36, 0) by 60°) and its gizmo there, with no body. The same after save, reopen and «Пересобрать всё». No parameter was changed.
- **In the saved file** (`document.ron`, read by the tester): the copies' component transforms are right (copy (4): a 180° turn and a shift of (72, 0)); their meshes are in the source's local frame, as the original's; `ComponentPattern(src:19, Circular(origin:(0,0,0), dir:(0,0,1), angle:360, count:6, axis:21), copies:[23..31], bodies:[24..32])`. [inferred, not traced: the drawing of the copies' bodies does not apply their component transform]
- **Server:** the server creates no component patterns. Whether `render` and `export` of such a document place the copies was not checked.

## F-205 A cut with a sheet as A whose B misses reports success and B is gone

- **Version:** v0.1.1-dev.20261026, source f25f27d.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).** Reproduced: a cut with a sheet as A that B
  misses leaves the sheet, makes the block disappear and gives no error. The server refuses a sheet as the operand and
  an edit that turns the base of a boolean into a sheet. Upstream #414. Test:
  `findings_recheck::f196_f197_f201_f205_sheet_tools`,
  `round_d2::d2_5_an_edit_that_makes_the_base_of_a_boolean_a_sheet_is_refused`.
- **Upstream:** QymIs-Tech/QymCAD#414.
- **Executed (GUI, 2026-11-17, tester session):** a sheet from «Смещение поверхности» 5 mm above a 20×10×10 block as A (picked through its tree node), the block as B, «Вырез A-B»: «Булева тел создана», no error, the block disappears from the tree and only the sheet is left. With a solid A the same miss is the error «Вырез не снял ничего…» and A stays (F-200 entry).
- **Server policy:** a sheet as A of `body_boolean` is refused (F-200), so the server cannot reach this.

## F-206 QymCAD 0.2 session boundaries and staged saves

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **property, unchanged (this entry is about 0.2).** This entry describes 0.2 and holds as
  written.
- A whole current revision can contain faults. An accepted width change to `-10` on a 20×20×10 box commits a
  failed revision. `take_back` restores its original authored key, native history, body and six face names.
  An associative outline adds a second native step when the box's height changes. A grouped undo/redo restores
  the two keys and depths. Test: `stage1b_tests::rejected_param_edit_restores_key_faces_and_native_history`
  and `stage1b_tests::a_projection_edit_moves_two_native_steps_as_one_server_group`.
- `SaveAs` marks the key it wrote and removes the autosave beside the requested destination. A read-only
  open can offer recovery. The server stages saves in its private Home vicinity and leaves recovery files
  alone. Sources: `crates/qymcad-session/src/files.rs` (`save_to`, `landed_save`, `landed_load`). Test: `golden_stage1b::staged_save_keeps_a_foreign_autosave_and_backs_up_the_target`.
- `hanging_shelf.qcad` opens with bodies and the `upgrade-brought-left-out` warning when brought from format 2
  to format 3. Native migration reports three formulas of numbers that have no place in the new schema.
  Test: `protocol::opening_and_saving_legacy_file_reports_upgrade_over_stdio`.
  If the original is gone, the server saves a new file without a migration backup. If it is present, the staged
  copy and any existing `.pre-0.2.bak` must match the length and hash of the bytes originally opened.
  Evidence: the R8-1, R9-2 and R9-3 tests in `crates/engine/tests/it/round_f.rs`.
- `BodyKey` combines a node id with a slot. Only slot zero maps to the previous numeric body id.
  Result bodies come from derived bodies with no consumer, with each body's visibility from authored marks.
  Areas and bounds come from the native display mesh. Exact solid volume comes from `Question::Volume`,
  which can request loading the saved B-rep before answering. Sources: `crates/qymcad-rebuild/src/body.rs`,
  `crates/qymcad-rebuild/src/derived.rs`, `crates/qymcad-doc/src/name.rs`, and
  `crates/qymcad-session/src/session.rs` (`ask_kernel`). Test: `golden_stage1b::box_width_edit_and_grouped_undo_redo`.

- The public notice board can report `session-rebuild-failed-undone` when QymCAD takes back a step after a
  kernel unwind. The stage also checks the authored key before the call, after the direct request, and after
  settling. There is no public counter for automatic steps that were committed and withdrawn inside a tick.
  The notice history is bounded. An unwind on a second automatic step that leaves the first step in place
  remains unverified on a real kernel panic. Sources: `crates/qymcad-session/src/rollback.rs`
  (`take_back_unbuilt`), `crates/qymcad-session/src/tick.rs`, `crates/qymcad-notice/src/board.rs`.

## F-207 A sketch pattern's copies are laid again, with new contour ids, when its count or step changes

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (the server rebinds the profiles).**
- **What:** a change of a sketch pattern's count or of its step (a `param_set`, a `dimension_set` or a `sketch_pattern` update: both paths of the app) deletes every copy curve and draws new ones (`relay_pattern`, `drop_laid` in `crates/qymcad-ops/src/sketch/counts.rs`). The contour pass finds no curve the new copies share with the old ones and gives them new contour ids (`crates/qymcad-ops/src/sketch/contours.rs`, `match_ids`; the single exception is exactly one new and one old contour). An operation that stores contour ids keeps the old ones, which wait and are lost; the rebuild builds from the source contour alone and warns `ContoursLost` ("2 of the 3 contours of this operation lost their curves ... Open it and pick the regions again."). A shrinking count does the same (count 3 to 2 reports "2 of the 3 lost"). An edit that only moves the source does not lay the copies again. 0.2 has no carrying of the profile to the new copies: an explicit rebinding exists only as `TimelineOp::SetFill`, which the GUI does not send. 0.1.1 did the same for the count (F-123); the step is new.
- **Reproduce** (server tools, no workaround): `doc_new`; `param_set step=15`; `param_set n=3`; `sketch_create` XY; `sketch_add` rect (cx 30, cy 10, w 60, h 20); `extrude` h 5 `new_body`; `sketch_create` XY; `sketch_add` circle (cx 10, cy 10, d 6); `sketch_pattern` the circle, linear, `count "n"`, `dx "step"`, `dy 0`; `extrude` the holes, h 5, `cut`. `doc_info` volume 5575.885 (6000 - 3*45*pi). Then, as the app does it without the server's repair: `param_set step=16` gives 5858.628 (6000 - 45*pi) and "2 of the 3 contours lost"; `undo` returns 5575.885; `param_set n=4` gives 5858.628. With the repair: step 16 gives 5575.885 and n 4 gives 5434.513, as 0.1.1 did. On a real part the chain is longer: a width edit changes a step through a formula, the copies are laid again, and 5 of 7 contours are lost (volume +5.08 percent against +0.30 percent with the repair).
- **How we handle it:** after an edit the server takes each profile of an operation up again by pattern instance, in the same call and in the same undo step (`crates/engine/src/profile_rebind.rs`). An operation that held every contour of the pattern holds every contour of the new count; a picked copy follows its instance; a copy of a grid follows its row and column; an extrude made without `profiles` takes the rings a pattern gains or loses; losses are compared by contour id, not by count; a kept id that now names a region of other copies is refused. What cannot be rebound (a picked copy the new count no longer has, a removed curve of a profile, an island made construction, a vanished grid cell) is refused atomically with the reason and a way out, the document unchanged. A projection of an edge of a copy that would lose its edge is refused too (F-140). A document opened with such losses is reported with a warning, not refused. 0.1.1 had the same rebinding (`rebind_pattern_profiles`).
- **Evidence:** test: `round_c::c1_*`, `findings_sketch::f123_*` and `f140_*`, `round_d3::d3_1_*` to `d3_4_*` (MCP), `round_d3::d3_3_*` (engine; with the fixture `crates/engine/tests/fixtures/pattern_copy_0.1.1.qcad` the old file follows its copy after a step edit, green also without the repair); source: `crates/qymcad-doc/src/records/sketch.rs` says the copies are "laid again with new ids when a count or a source changes".
- **Upstream:** not filed. Question for the authors: keep the contour ids of the copies by (array, instance), or carry the ids of contours by instance in `relay_pattern`.

## F-208 A tilted datum plane of a 0.1.1 file opens shifted: 0.2 composes the tilts differently

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, not guarded (no warning of the shift).**
- **What:** 0.2 tilts a datum plane about the base plane's X for Tilt X, then about the plane's own Y as Tilt X left it for Tilt Y, and applies Turn last (`crates/qymcad-ops/src/feature/datum_frame.rs`). 0.1.1 tilted about the world axes: n = Ry(tilt_y) * Rx(tilt_x) * Z. With one nonzero tilt the two rules agree. A child datum is laid on its parent's frame including the parent's Turn (`crates/qymcad-rebuild/src/datum.rs`, `place_plane`); 0.1.1 did not carry the parent's Turn to the child. A 0.1.1 file keeps its numbers on conversion (`crates/qymcad-compat/src/v2/to_v3/datum.rs`, `offset_def`) and is laid by the 0.2 rule, so the plane and every body built on it move. The only notice is the general "brought to format 3 ... formulas of numbers that have no place now" line. The doc comment of `PlaneTilt` ("both axes of the plane before the tilt") disagrees with the code.
- **Reproduce** (server tools): `plane_offset` on XY, offset 7, tilt_x 30, tilt_y 20, turn 15: the normal is (0.2962, -0.5, 0.8138) on 0.1.1 and (0.3420, -0.4698, 0.8138) on 0.2. A parent with turn 90 and a child with tilt_x 30: the child normal is (0, -0.5, 0.866) on 0.1.1 and (0.5, 0, 0.866) on 0.2. Open `crates/engine/tests/fixtures/tilted_xy_plane_0.1.1.qcad` (written by the 0.1.1 server): the body on the plane has the box [-3.8011, -9.8491, 2.1998, 8.3606, 2.1525, 10.3272] on 0.1.1 and [-3.3197, -8.8793, 2.1735, 8.5844, 1.6469, 10.3534] on 0.2.
- **How we handle it:** `plane_offset` follows the 0.2 rule (CHANGELOG, Incompatible). The server does not warn when it opens a 0.1.1 file with two nonzero tilts or a tilted child of a turned parent; the opened file is as 0.2 lays it.
- **Evidence:** test: `stage_a2::a_0_1_1_file_with_two_tilts_opens_on_the_0_2_rule`, `stage_a2::a_datum_parents_turn_carries_to_the_childs_tilt`. The 0.1.1 normals were taken with a 0.1.1 server.
- **Upstream:** not filed. Question for the authors: warn when a converted plane moves, or convert the numbers so that the plane stays.

## F-209 A datum axis made from a body's face in an assembly loses its body when a 0.1.1 file is brought to 0.2

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, not guarded (the app's error reaches the caller).**
- **What:** the converter turns a 0.1.1 axis `FromFace{body, face}` into `DatumBody::OfPart` and drops the body id (`crates/qymcad-compat/src/v2/to_v3/datum.rs`). `OfPart` means "the body of the Part this axis stands in", and an assembly has no body, so the rebuild stops with `NoPartBody` (`crates/qymcad-rebuild/src/datum.rs`, `ctx.rs`). In 0.1.1 the axis named the body by its global id. Found in a 0.1.1 document whose root assembly held a datum axis taken from a face of an imported body inside a child Part (the axis node last in the history, so it is not an ordering problem); a document of the same project without that axis opens whole.
- **Reproduce:** found by reading the file and the converter, not by a fixture in this repository: open a 0.1.1 file with an assembly-level `FromFace` axis on a body of a child Part; the axis node shows the `NoPartBody` failure.
- **How we handle it:** nothing. The error of the app reaches the caller; the way out is to make the axis again inside the Part, or to delete it.
- **Evidence:** observed (file inspection and the converter source named above); no test.
- **Upstream:** not filed. Question for the authors: assembly axes on the body of a child Part need `DatumBody::Of(BodyRef)`.

## F-210 Export writes every body of a clone of a several-body Part as the source's first body

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).**
- **What:** the app's export lays repeated Parts through `repeated()` in `crates/qymcad-session/src/export.rs`, which writes each body of a clone of a Part with several bodies as the first body of its source. The clone's file looks fine and holds the wrong bodies.
- **Reproduce** (server tools): `doc_new`; a Part "A" with two different bodies (a 10 x 10 x 10 block centred at the origin and a 40 x 20 x 5 block centred at x 50); `part_instance` source "A", name "A2", translation [0, 100, 0]; `export` 3mf of everything: the second body of "A2" comes out as a second copy of the small block.
- **How we handle it:** an export that holds a clone of a several-body Part together with its source is refused ("Part X is a clone of Part Y, which has several bodies, and both are in this export: ... nothing was written ..."), with the way out: make the copy with `part_copy`. The clone alone and the source alone are written right. Checked for 3mf, obj, glb, stl and step.
- **Evidence:** test: `round_d1::d1_1_a_clone_of_a_several_body_part_is_not_written_as_its_first_body`.
- **Upstream:** not filed. Candidate question for the authors.

## F-211 A STEP file with external references is read by the app itself, past the checked path

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).**
- **What:** a STEP file whose product structure names other files (the entities `APPLIED_DOCUMENT_REFERENCE` and `PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS`) makes the app's reader open those files itself, including absolute paths outside the folder, after the server has checked and staged the one file it was given. The same happens when `doc_open` rebuilds a document from its embedded STEP (a file written without a cache, as when it comes from another build); a second open in the same process uses the cache and does not read again.
- **Reproduce:** write a STEP assembly with OCCT's DRAWEXE (`WriteStep D main.stp a part`), put an absolute path to another STEP file into its file reference, and `import` it: two bodies of 24000 mm3 arrive from the other file. The fixture is `crates/engine/tests/fixtures/external-reference-assembly.stp`.
- **How we handle it:** `import` and `doc_open` refuse such a file ("... holds external references (APDCRF ...); external references are not read: QymCAD 0.2 would open the files they name itself ..."), the document and its history unchanged. Only these two entity types are refused, because they are the ones OCCT follows; `DOCUMENT_FILE` and `EXTERNAL_SOURCE` are left so that a file that only names an external font still opens. IGES was not touched (reading the OCCT source shows no nested file opens in an IGES transfer). Not closed: `doc_open` reads the external references with an ordinary read after `ordinary_file`, without no-follow.
- **Evidence:** test: `round_d2::d2_1_a_step_with_external_references_is_refused_before_the_app_reads_it` and `d2_1_a_document_embedding_a_step_with_external_references_is_refused_before_the_app_reads_it` (engine level only; no MCP test).
- **Upstream:** not filed. Question for the authors: a native switch for external references.

## F-212 The vertices of nested 3MF instances are not counted when the reader expands them

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal, partial).**
- **What:** the app's 3MF reader spends its triangle budget per placement but lays each placement's vertices first and counts none of them (it also does not spend the placement limit). A small file can therefore ask for a very large vertex array.
- **Reproduce:** a 3MF object of 100 vertices nested 16 levels deep with 2 components per level: a file of 1.3 KB was read as 6 553 600 vertices at 65 536 triangles. The fixture `crates/engine/tests/fixtures/instanced-vertices.3mf` (an object of 1000 vertices and 1 triangle placed 2^10 times by nested components) reads as 1024 triangles over 1 024 000 vertices.
- **How we handle it:** after a first read the server refuses a file whose vertices exceed three times the larger of 200 000 and the triangle count ("mesh input reads as T triangles over V vertices, more than three a triangle ..."), before the app's own import builds it a second time. Not closed: the first read has no limit; closing it needs a zip parser of our own and `Cargo.toml` may not take one.
- **Evidence:** test: `round_d2::d2_7_vertices_multiplied_by_instances_are_refused_before_the_import`.
- **Upstream:** not filed. Question for the authors: count the vertices in the instance expansion and spend the placement limit.

## F-213 `facing` is judged by a face's mean mesh normal, so curved faces can land in it

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (the server stores planar picks).**
- **What:** the app's `Oriented` query (`crates/qymcad-rebuild/src/resolve.rs`) compares the direction with `MeshFace::normal()`, the area-weighted mean of the triangle normals (`crates/qymcad-mesh/src/faces.rs`; see F-011). A face of revolution about Z gets exactly +-Z; a full cylinder gets a sign set by mesh noise. So a rounded rim (a torus face with mean normal +z), a full cylinder and a torus can be taken as facing +z, even at a tolerance of 0.001 degrees on a real part. 0.1.1 took the analytic normal at the middle of the surface, which is horizontal for a cylinder, so no curved face came in.
- **Reproduce** (server tools): `primitive` cylinder r 10, h 10; `fillet` r 2 on the top edge; `topology` shows the rim as a non-plane face; the app's own query may take that rim into `facing +z` (the round C test was red without the planar filter). On a real part a full cylinder face (219.14 mm2) and a torus face (124.76 mm2) came into `+z` at a tolerance of 0.001 degrees on 0.2; none came in on 0.1.1 even at 89.9 degrees. The server's `select` with `facing` returns the planar faces only: one cap at +z (and one at -z) at 5 and at 89 degrees, and no face for a torus.
- **How we handle it:** `facing` is always stored as the planar faces it found (picks), never as the app's query. A stored `facing` therefore does not take a curved face later when the part changes (a case where the stored query took a dome rim later built 12237.47 mm3 instead of 12232.14). `docs/TOOLS.md` says "planar faces whose outward normal ...".
- **Evidence:** test: `round_c::c10_facing_selects_planar_faces_only`, `round_d3::d3_9_a_stored_facing_selection_does_not_take_a_curved_face_later`.
- **Upstream:** not filed. Candidate question for the authors: a native planarity predicate for `facing`, or a documented mean-normal rule.

## F-214 `DeleteJoint` does not keep the pose the solve reached

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (the server writes the pose).**
- **What:** deleting a relation keeps the Parts where the solve put them (`stay_where_solved`); deleting a joint does not, so a Part that a drive had moved goes back to its stored placement.
- **Reproduce** (server tools): two bodies in two Parts; `joint_create` a Revolute on two straight edges with a drive of -90; `joint_delete` it: in the app the door jumps back.
- **How we handle it:** `joint_delete`, and `part_delete` of an end of a joint, write the poses the solve reached for the remaining Parts in the same call (the app's Pull, one undo step), so a door driven to -90 stays turned and a drawer driven to 100 stays out; the same when the fixed Part goes. One undo brings the joint back with the Part still turned.
- **Evidence:** test: `round_d1_joints::d1_5_a_deleted_hinge_leaves_the_door_where_the_drive_turned_it`, `d1_5_a_deleted_slider_leaves_the_drawer_where_the_drive_put_it`, `d1_5_deleting_the_fixed_part_leaves_the_door_where_the_drive_turned_it`.
- **Upstream:** not filed. Candidate question for the authors.

## F-215 A profile cut that misses a sheet reports success and leaves the sheet as it was

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).**
- **What:** an `extrude` with op `cut` whose profile lies beside a sheet is reported as a success while the sheet is unchanged (with `add` and `intersect` the app refuses by itself: "The operation produced nothing" and "The bodies share no volume"). A cut that hits works: a 60 x 40 lid with a 10 x 10 hole is 2300 mm2. The boolean variant, a cut with a sheet as A, is F-205.
- **Reproduce** (server tools): a plate, `face_copy` of its top (a 60 x 40 sheet, 2400 mm2), a sketch with a 10 x 10 rectangle at cx 100 (beside the sheet), `extrude` height 30 op `cut` on the sheet: success, area still 2400. With cx 5 the area is 2300.
- **How we handle it:** the server refuses an operation that has exactly one sheet in and one body out with the same face and edge counts and a display-mesh area that differs by at most 1e-9 ("the operation does not touch the sheet it targets: QymCAD 0.2 reports success and leaves the sheet as it was ..."), at creation and after an edit that moves a made hole off the sheet. An honest hole passes, survives save and open, and follows an edit of its place.
- **Evidence:** test: `round_d2::d2_5_a_profile_cut_on_a_sheet_passes_when_it_cuts_and_is_refused_when_it_misses`.
- **Upstream:** not filed. Candidate question for the authors.

## F-216 A thicken welded into a solid can add no material or leave two separate lumps, green

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).**
- **What:** thickening a sheet welds the plate into the solid body of the Part (F-201). If the plate lies inside the solid the result is the solid unchanged; if it lies apart the result is one body of two separate solids. Both are built green.
- **Reproduce** (server tools): a plate of 28800 mm3 and a sheet from `offset_surface` 4 mm below its top: `thicken` 2 gives the same 28800 mm3 and no error. The sheet 8 mm above the plate: `thicken` gives one body whose box spans the gap.
- **How we handle it:** `thicken` and an edit that leads to either case are refused ("the plate adds no material to the solid it is welded into ...", "the plate does not touch the solid ... one body of N separate solids ..."); an edit that brings a good thicken back passes.
- **Evidence:** test: `round_d2::d2_11_a_thicken_that_adds_no_material_is_refused`, `d2_11_a_thicken_that_leaves_two_lumps_is_refused`.
- **Upstream:** not filed. Candidate question for the authors.

## F-217 A stored selection that must keep every element narrows silently when the edit removes some

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).**
- **What:** the app builds a face copy, a patch or a sweep path from the elements it stored, and when an edit removes some of them it builds from the rest without a word.
- **Reproduce** (server tools): a plate with its top edges filleted, `face_copy` of the top and the four fillet faces (5 faces), then `feature_suppress` of the fillet: the copy is the top alone (2547.19 to 2400 mm2). A `patch` over the 5 edges of a rim with a chamfered corner, then the chamfer suppressed: the patch spans the 4 edges left (1195.5 to 1200 mm2). A sweep whose path loses edges narrows the same way.
- **How we handle it:** the edit is refused ("the edit leaves 1 of the 5 faces this face_copy stored", "the n stored edges of this patch make L chains (F-199)", "K of the N edges of the sweep path would be gone"), checked after the edit for `face_copy`, `offset_surface`, `surface_replace` and `patch`, and at the call boundary for a sweep path. A `repick` on what is left passes. A patch whose stored edges no longer close is refused (a patch spanning the 4 edges left after the chamfer is removed is a correct surface, and is still refused: the way out is `repick`).
- **Evidence:** test: `round_d2::d2_4_an_edit_that_leaves_a_face_copy_fewer_faces_is_refused`, `d2_4_an_edit_that_leaves_a_patch_fewer_edges_is_refused`, `round_d3::d3_10_an_edit_that_takes_an_edge_off_a_sweep_path_is_refused`.
- **Upstream:** not filed. Candidate questions for the authors: strict cardinality for these selections.

## F-218 The edges on the cut face of a through-cut piece cannot be picked

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).**
- **What:** after a cut that gives several pieces (`split`, a through cut, a boolean cut), `topology` lists the edges of every piece, but a pick of an edge on the cut face resolves to nothing, and `edges_of` the cut face finds none. On the second piece the four side edges do not resolve either. The names exist on the mesh but not in the name table of the derived data, so neither a pick nor a stored query reaches them; a click in the app stores the same pick, so the app loses the edge too. [guess: the name comes from history and is not entered when the table does not know it, `crates/qymcad-occt/src/naming/edges.rs`, `is_none_or`.]
- **Reproduce** (server tools): `primitive` box 20 x 20 x 20 from the origin; `split` along XY at offset 10; `topology` of each piece (12 edges); `select` each edge by id: the 4 edges on the cut face resolve on neither piece, and the 4 side edges of the second piece do not either. The outline of the cap (the other end) resolves, 4 edges; the outline of the cut face, 0.
- **How we handle it:** a pick of such an edge is refused ("... cannot be held by their persistent ids ...") and a batch that asks for one is rolled back whole. `edges_of {facing: ...}` of the cap reaches the edges that have names (a chamfer of the three top edges of a piece works).
- **Evidence:** test: `golden_stage4b_pieces::split_cut_face_edges_do_not_pick_by_id_on_either_piece`, `body_boolean::a_cut_face_edge_of_a_piece_is_refused_by_id_and_rolls_back_the_batch`, `stage2_fixes::a_second_body_slot_is_an_object_on_input_and_output`.
- **Upstream:** not filed. Question for the authors: enter the names of the cut-face edges into the name table.

## F-219 An as-built Slider is read in B's frame, while the app's handle drags along A

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal or reversal).**
- **What:** for a Slider held as built the app measures the offset in the frame of B's connector, while the drag handle of the GUI pulls along A. So the promised axis and the travel can differ. Not probed in the GUI (from the round D1 report).
- **Reproduce** (server tools): A's face normal +Z, B's face normal +X, Slider as built: an offset of +10 moves the Part along X, not along the axis of A.
- **How we handle it:** the reported axis is the one the solve measures (`signed_world_axis`, B's connector with the joint's side). When the promised sense would be reversed the server stores the connector with its normal reversed, or refuses before writing when it cannot give the promised sense (a turn of X).
- **Evidence:** test: `round_d1_joints::d1_7_an_as_built_slider_on_crossed_faces_travels_along_the_promised_axis`, `d1_7_an_as_built_slider_against_its_normal_reverses_the_connector_and_travels_the_promised_way`, `d1_7_an_as_built_slider_that_cannot_travel_the_promised_way_is_refused`.
- **Upstream:** not filed. Candidate question for the authors.

## F-220 Pasting a Part copies its operations and ignores the rollback marker

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (refusal).**
- **What:** the app's paste of a Part copies all its operations, also those the rollback marker puts aside, and builds them in the copy (the marker is not copied). The copy is not the source as it stands, and the pairing of the bodies would be wrong.
- **Reproduce** (server tools): a Part "A" with a block and a chamfer of its top; `history_rollback` after the block; `part_copy` source "A": the copy carries the chamfer.
- **How we handle it:** `part_copy` of a Part whose rollback marker puts operations aside is refused ("... rollback ... unchanged"; `history_rollback` with position "end" first); with the marker at the end the copy has the same volume and the body map pairs the bodies.
- **Evidence:** test: `round_d1::d1_9_a_copy_of_a_part_with_its_rollback_marker_moved_is_refused`, `d1_9_a_copy_keeps_the_body_names_and_the_hidden_flag`.
- **Upstream:** not filed. Candidate question for the authors.

## F-221 A sketch coordinate or distance formula cannot be zero on 0.2

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (follows the refusal of the app).**
- **What:** 0.2 has no zero distance dimension. A coordinate formula that is 0 at creation is refused ("A dimension must be greater than zero"); a parameter edit that takes a formula size to 0 is refused by the rebuild ("zero is no value here"). 0.1.1 accepted both (a `distance_x` of value 0). A change of sign is refused by both versions (F-045; on 0.2 "past the limits: from 0 to 10000"). A 0.1.1 file with a formula dimension equal to 0 opens on 0.2 without that dimension, with the warning "sketch dimensions of zero size or past their range: 1": the parameter no longer drives that point. The unreachable value of a sketch dimension is refused by the app itself ("The sketch cannot reach this value ...") and the document is unchanged.
- **Reproduce** (server tools): `sketch_add` with a coordinate formula that evaluates to 0, or `param_set` that takes such a formula to 0.
- **How we handle it:** the server refuses the same, atomically, and names the formula; pass the number 0 instead. The opening warning is the app's.
- **Evidence:** test: `stage2_fixes::a_formula_coordinate_cannot_be_zero_or_cross_zero`.
- **Upstream:** QymIs-Tech/QymCAD#420.

## F-222 One edit can add many native history steps: the undo history is capped

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, server guards (a reserve and a refusal).**
- **What:** the app keeps a fixed number of undo steps. After every step of an edit it lays again the projections of every sketch that has them, one native step per such sketch, in one tick that cannot be stopped half way (`crates/qymcad-session/src/lay.rs`). An edit can therefore push the history past its cap and evict its own rollback boundary. One edit was observed to add 1 + P native steps (P sketches with projections). There is no public counter for steps committed and withdrawn inside a tick (F-206). The overflow itself was not reproduced: it needs more than 510 sketches with projections in one tick near the cap.
- **How we handle it:** the server stops before the cap can evict anything: it keeps a reserve of max(512, P + 2) steps and refuses an edit that would use it ("native history step budget exhausted ...: nothing was changed; save the document and open it again to start a fresh history, or split the edit into smaller calls").
- **Evidence:** test: `history::the_step_reserve_covers_the_projection_steps_of_one_edit` (unit test in `crates/engine/src/history.rs`); `review_tests` in the same crate use a lowered limit.
- **Upstream:** not filed. Candidate question for the authors: a history cap inside one tick's automatic steps.

## F-223 A parameter that resizes a sketch pattern's source and lowers its count in one edit is refused

- **Version:** v0.2.0-dev.20261211, source 7db3d8d2.
- **On v0.2.0-dev.20261211:** **live in 0.2, not guarded.** The refusal is the app's own and atomic; nothing changes. The server has no rule to add: the way out is the user's (see below).
- **What:** once the copies of a sketch pattern were laid, each copy holds a size dimension written as a number, with the formula it follows kept aside, next to an equal-size constraint to the source (`crates/qymcad-ops/src/sketch/solve/back.rs` writes the number after a solve). An edit that changes the source's size and lowers the pattern's count together is refused: "The sketch cannot reach this value: the geometry gives way before it." The same size change with the same count, or with more copies, is accepted, and so is the count change alone. Read from the code, not measured: the copy that leaves the pattern is solved as an ordinary curve, its old number now drives and contradicts the constraint to the resized source. 0.1.1 accepts the edit.
- **Reproduce** (server tools): `doc_new`; `param_set r=4`; `sketch_create` XY; `sketch_add` circle (cx 0, cy 0, d `2*r`); `sketch_pattern` linear (count `floor(12/r)`, dx 0, dy 20); `param_set r=5` is refused. `r=3.9` and `r=3` are accepted.
- **How we handle it:** the server passes the app's refusal on. Ways out for the user: change the size and the count in two edits where the model allows it, or remove the size dimensions of the copies (`sketch_remove`), after which the edit goes through. The state is in the file: a save and reopen does not clear it.
- **Evidence:** observed: the steps above on 0.2 (refused) and on the 0.1.1 server (accepted), 2026-12-13. No test yet.
- **Upstream:** QymIs-Tech/QymCAD#421.

## Summary on QymCAD 0.2

Status of every entry on v0.2.0-dev.20261211 (223 numbers; F-123 has two entries under one number). The status words are the ones defined at the top of this file; the entry has the detail, the basis and the test.

Tally: fixed in 0.2 56; live in 0.2, server guards 53; live in 0.2, not guarded 7; property, unchanged 25; not applicable in 0.2 44; not rechecked 38.

| F | Entry | Status on 0.2 | Upstream |
|---|---|---|---|
| F-001 | Uppercase parameter names never trigger a rebuild in the GUI | not applicable in 0.2 |  |
| F-002 | Parameter edits need `eval_parameters()` before regenerate | not applicable in 0.2 |  |
| F-003 | A cut's direction is `Extent.reach`, not `down` | not applicable in 0.2 |  |
| F-004 | Base-plane normals: XZ points to −Y | property, unchanged |  |
| F-005 | A datum plane created through the API is unresolved until the first regenerate | not applicable in 0.2 |  |
| F-006 | `contour_ids` order is not geometric; pick profiles by nesting | not rechecked |  |
| F-007 | Headless regenerate does not fill `Body.faces`; save needs them | not applicable in 0.2 |  |
| F-008 | Failed modifiers pass their source through | not applicable in 0.2 |  |
| F-009 | Feature ids: node id == body id; features consume their source | not applicable in 0.2 |  |
| F-010 | Edge and face ids are persistent names, not positions | not applicable in 0.2 |  |
| F-011 | `MeshFace.normal` is an area-weighted average | property, unchanged |  |
| F-012 | No format-version check on load | fixed in 0.2 |  |
| F-013 | macOS packaging: `.qcad` is not a registered document type | not rechecked |  |
| F-014 | Build: git dependency works; OCCT dylibs use absolute install names | not rechecked |  |
| F-015 | GUI automation (for manual checks only) | not rechecked |  |
| F-016 | Native `Shape::bbox()` is inflated by tolerances and geometric enclosures | fixed in 0.2 |  |
| F-017 | Parallel preparation can capture a datum sketch's old placement | not applicable in 0.2 |  |
| F-018 | The app bundle does not carry the release tag in Info.plist | not rechecked |  |
| F-019 | OpenCASCADE prints to stdout on every STEP write | fixed in 0.2 |  |
| F-020 | Export placement, mesh units and native colour writers | fixed in 0.2 |  |
| F-021 | Mesh quality presets do not change small holes: the kernel's angular deflection (0.3 rad) decides | live in 0.2, server guards |  |
| F-022 | The app's isometric view is `Cam3::default()`: yaw −0.7, pitch 0.6 | not rechecked |  |
| F-023 | A reopened document has no edges (and, without the app's restore, no faces) until bodies rebuild | not applicable in 0.2 |  |
| F-024 | A stored edge *query* rounds every edge after the document is reopened | fixed in 0.2 |  |
| F-025 | An empty edge list means "every edge" | not rechecked |  |
| F-026 | Revolve: axis and direction | property, unchanged |  |
| F-027 | Arrays copy the whole body; circular step is 360/count or angle/count | not applicable in 0.2 |  |
| F-028 | Hole tool details | fixed in 0.2 |  |
| F-029 | Seam edges and planar normals | live in 0.2, server guards |  |
| F-030 | `Largest` ranks edges by chord, not length | fixed in 0.2 |  |
| F-031 | The expression evaluator has no recursion limit | fixed in 0.2 |  |
| F-032 | A deep query ladder makes the document unsaveable | fixed in 0.2 |  |
| F-033 | Arrays have no size limit upstream | fixed in 0.2 |  |
| F-034 | Rollback must preserve the original project and B-rep representation | not applicable in 0.2 |  |
| F-035 | There is no closed (hollow, unopened) shell | live in 0.2, server guards |  |
| F-036 | A two-distance chamfer puts `dist` on a face QymCAD chooses | fixed in 0.2 |  |
| F-037 | A hole has no through-all; the app's dialog caps the depth at 10000 mm | live in 0.2, server guards |  |
| F-038 | An outward shell rounds bottom corners with the offset thickness as radius | fixed in 0.2 |  |
| F-039 | The constants `pi`, `tau`, `e` shadow parameters of the same name | fixed in 0.2 |  |
| F-040 | One sketch solve stops short when an angle dimension's arm must change length | fixed in 0.2 |  |
| F-041 | A tangency at its own contact point is invisible to the rank analysis (QymCAD's slot reports 4 + 4) | live in 0.2, server guards |  |
| F-042 | Entity adders and the points they share | property, unchanged |  |
| F-043 | Signs and units of dimension values | not applicable in 0.2 |  |
| F-044 | A sketch edit does not rebuild the features built from it | not applicable in 0.2 |  |
| F-045 | Dimensions keep their side: a coordinate expression cannot change sign; arc length is directed | property, unchanged |  |
| F-046 | Deleting an entity drops spline control points and free dimension helpers | fixed in 0.2 |  |
| F-047 | Reference radius/diameter dimensions are refreshed from circles only | fixed in 0.2 |  |
| F-048 | Reference (driven) dimensions take no part in solving or counting | property, unchanged |  |
| F-049 | Independence is the rank of a numeric Jacobian at the current geometry | property, unchanged |  |
| F-050 | Native deletion relinks consumers; its dependency graph omits some structural references | not rechecked |  |
| F-051 | Native shell counts expose sealed cavities and disconnected solids | live in 0.2, server guards |  |
| F-052 | Stored B-reps can disagree with the recipe without a rebuild error | not rechecked |  |
| F-053 | Signed corners, including curved junctions, require local face geometry | fixed in 0.2 |  |
| F-054 | Native face sketch origins are projected coordinate origins | not applicable in 0.2 |  |
| F-055 | A cylinder's underlying axis origin is not centred on its trimmed face | not rechecked |  |
| F-056 | Native undo restoration preserves handed-out ids and immutable source bytes | not applicable in 0.2 |  |
| F-057 | Stored Project body pools can be inspected without rebuilding geometry | fixed in 0.2 |  |
| F-058 | Reported face and sketch contour areas come from tessellation | property, unchanged |  |
| F-059 | A native cone's generator can be recovered from its own vertices | not applicable in 0.2 |  |
| F-060 | Few curved triangles do not establish native planarity | not applicable in 0.2 |  |
| F-061 | One-sided native cuts include a 0.001 mm entry seam | property, unchanged |  |
| F-062 | Native selections have binary intersections and no kind query | not applicable in 0.2 |  |
| F-063 | Native mesh rounding depends on world coordinates, including small chamfer cones | not applicable in 0.2 |  |
| F-064 | Fillet and chamfer contours propagate beyond the selected edge ids | fixed in 0.2 |  |
| F-065 | Upstream sphere fits can accept a flat rounded pocket floor | not applicable in 0.2 |  |
| F-066 | Unmeshed torus bounds explain the shelf's open-time inflation | fixed in 0.2 |  |
| F-067 | Revolved cone parameterization can defeat a later mouth chamfer (upstream candidate) | live in 0.2, not guarded |  |
| F-068 | Seam repair can duplicate blend face names and hide conical surface identity | fixed in 0.2 |  |
| F-069 | The kernel gate is a non-reentrant mutex with no ownership query | not applicable in 0.2 |  |
| F-070 | Stored names and error texts are Fluent keys; the English words come from `qymcad-i18n` | fixed in 0.2 |  |
| F-071 | Named feature dimensions evaluate against globals only | not applicable in 0.2 |  |
| F-072 | Missing import B-reps need source restoration; unavailable embedded sources must warn | fixed in 0.2 |  |
| F-073 | Release public doors own different kernel-gate scopes | not applicable in 0.2 |  |
| F-074 | A fillet too big for neighbouring edges is built from overlapping blends, without an error | fixed in 0.2 |  |
| F-075 | QymCAD 0.1.1 drops the splines of a 0.1.0 document on load | live in 0.2, server guards | #323 |
| F-076 | Circular offsets need CurveDistance for an evaluated formula | fixed in 0.2 | #341 |
| F-077 | Native splines retain interpolation nodes and automatic handles | property, unchanged |  |
| F-078 | Ellipse arcs and rotated rectangle figures need explicit branch dimensions | fixed in 0.2 |  |
| F-079 | Generic curve relations must retain drawn spans and every native tangency row | property, unchanged |  |
| F-080 | Native dimension targets omit the coordinate axis from sketch identity | fixed in 0.2 |  |
| F-081 | Item formulas conflict with full definition; named item edits can leave stale solids | not applicable in 0.2 |  |
| F-082 | Tangent-circle construction has no driving radius and chooses tied branches silently | live in 0.2, not guarded |  |
| F-083 | Native trim and extend tie new ends only for lines and round curves | live in 0.2, not guarded |  |
| F-084 | Native extend keeps a dimension-held end | property, unchanged |  |
| F-085 | Sketch corner sizes are separate native dimensions per mode | property, unchanged |  |
| F-086 | The native point mirror leaves the copy free; the server ties it to its source | fixed in 0.2 |  |
| F-087 | A hole's shift counts from the face's area centroid as the face stands | property, unchanged |  |
| F-088 | A sweep keeps its profile where it is drawn when the path starts on the profile's plane | property, unchanged |  |
| F-089 | Loft sections must be closed contours | live in 0.2, server guards |  |
| F-090 | A sketch fillet's centre is laid on any point already standing there | live in 0.2, server guards | #342 |
| F-091 | The app holds a broken line's split point on it only for a horizontal or vertical | live in 0.2, not guarded | #343 |
| F-092 | A sketch item's values are addressed by its centre point, and the first item about it answers | not applicable in 0.2 | #344 |
| F-093 | A body's export mesh repeats every point once per face | live in 0.2, server guards |  |
| F-094 | Native threads use material-side detection and may retain a stock skin at large print fits | not applicable in 0.2 |  |
| F-095 | Split output count and every output body's identity belong to the native recipe | fixed in 0.2 |  |
| F-096 | Native text stores baked glyphs and literal placement; counters are separate contours | live in 0.2, server guards |  |
| F-097 | App text-height edits can exchange glyph and counter contour identities | fixed in 0.2 | #347 |
| F-098 | App SetDriver on a named text height changes metadata without dirtying its sketch | fixed in 0.2 |  |
| F-099 | ISO internal thread prep can bury a groove behind an undersized bore wall | fixed in 0.2 |  |
| F-100 | Native split ordering can exchange same-side pieces without changing their count | live in 0.2, server guards | #350 |
| F-101 | Custom thread angles at or below one degree silently become sixty degrees | fixed in 0.2 |  |
| F-102 | A text id exposes only numeric height and is not a constraint selector | property, unchanged |  |
| F-103 | Native thread geometry silently replaces several accepted inputs | live in 0.2, server guards |  |
| F-104 | A plain number set on a feature keeps only 4 decimals natively | not applicable in 0.2 |  |
| F-105 | Native thread cutter diameters are not always the side-specific basic reference diameters | not rechecked |  |
| F-106 | Source-restored imports must be named before topology is exposed | not applicable in 0.2 |  |
| F-107 | Sketch projections rebuild consumers outside the native dependency plan | not applicable in 0.2 |  |
| F-108 | Body booleans have dynamic outputs and both recipe inputs | live in 0.2, server guards |  |
| F-109 | Server projection selections and attached/detached inspection | live in 0.2, server guards |  |
| F-110 | Exact imports must keep tree/source semantics and use safe parsing | not applicable in 0.2 |  |
| F-111 | Native extrude down takes abs, drops tiny values and is ignored in symmetric/through modes | fixed in 0.2 |  |
| F-112 | Native sketch Point eligibility, reuse and coordinate dimension ambiguity | fixed in 0.2 |  |
| F-113 | Native ancestor tilt changes can leave a child datum sketch's solid stale | not applicable in 0.2 |  |
| F-114 | Native DistAngle chamfer accepts periodic angle aliases without warnings | fixed in 0.2 |  |
| F-115 | Native asymmetric chamfer silently falls back when its reference face is unrelated | live in 0.2, server guards |  |
| F-116 | Native accumulated rotation cannot preserve parameter-driven Move shifts | live in 0.2, server guards |  |
| F-117 | Native Move accumulation rounds formula deltas and can discard a microshift | live in 0.2, server guards |  |
| F-118 | Native sketch holes omit their sketch from dependency scheduling | not applicable in 0.2 |  |
| F-119 | Native sketch-hole aggregate success does not establish every bore site | live in 0.2, server guards |  |
| F-120 | Native feature scope can precede refreshed named reference measurements | not applicable in 0.2 |  |
| F-121 | Native sketch transforms are one-shot curve edits | property, unchanged |  |
| F-122 | Native sketch patterns retain source linkage and use a sector-specific circular step | property, unchanged |  |
| F-123 | Native pattern count edits leave profile consumers stale (two entries) | live in 0.2, server guards |  |
| F-124 | Native drawing import reports and curve semantics | property, unchanged |  |
| F-125 | Native RemoveFace accepts a partial face set of a hole and rebuilds a different shape | fixed in 0.2 |  |
| F-126 | Native mesh readers follow paths inside the file and inflate ZIP parts without a limit | live in 0.2, server guards |  |
| F-127 | Native mesh recognition accepts a body that is already a B-rep | not rechecked |  |
| F-128 | Suppressing a move of a mesh body fails with "source body not built" | live in 0.2, server guards |  |
| F-129 | The app's Recognise takes only a mesh body made directly by the import | not applicable in 0.2 |  |
| F-130 | Native rename has three independent label stores and interprets localisation keys | fixed in 0.2 |  |
| F-131 | Native measurement uses support geometry, full circles and acute unsigned angles | not applicable in 0.2 |  |
| F-132 | Native visibility belongs to a body, colour belongs to its lineage | not applicable in 0.2 |  |
| F-133 | Native tree writers carry manual, palette and imported colours; the app filters hidden bodies | not applicable in 0.2 |  |
| F-134 | Native suppression preserves modifier output identity; rollback and base suppression remove bodies | not applicable in 0.2 |  |
| F-135 | Native rollback clamps the prefix, inserts at the marker and persists in the archive | not applicable in 0.2 |  |
| F-136 | Native rollback/suppression discard per-body names and visibility; lineage colour survives | fixed in 0.2 |  |
| F-137 | Native source-only sketch-pattern edits leave instances stale | fixed in 0.2 | #370 |
| F-138 | Native sketch deletion leaves sketch-owned item formulas and names behind | fixed in 0.2 |  |
| F-139 | Native modelling context is the sketch's part, not the saved navigation context | not rechecked |  |
| F-140 | Recreating sketch-pattern instances releases projections of their edges | live in 0.2, server guards |  |
| F-141 | A reprojected spline whose shape changed leaves the downstream contour at the old shape | fixed in 0.2 |  |
| F-142 | Native feature Up/Down uses insertion positions and adjacent chain rewriting | not applicable in 0.2 |  |
| F-143 | Joint readings, specified drives and dragged values are distinct | property, unchanged |  |
| F-144 | Joint formulas reassert on regeneration; removing a formula does not release its drive | property, unchanged |  |
| F-145 | A planar-face Slider travels in-plane; explicit axis and as-built capture control its pose | property, unchanged |  |
| F-146 | A native PartInstance copies only the active body of a multi-body Part | fixed in 0.2 | #376 |
| F-147 | Native feature regeneration can succeed while a joint is faulty | live in 0.2, server guards |  |
| F-148 | Draft's ±60° angle range exists only in the app's command bar | not rechecked | #377 |
| F-149 | A shrinking Draft that closes a face builds silently | fixed in 0.2 | #378 |
| F-150 | Thicken with a negative thickness can build material on the far side of a solid | not rechecked | #301 |
| F-151 | Draft about a curved neutral face tilts about an averaged plane | not rechecked | #379 |
| F-152 | A clone made while the history is rolled back is inserted at the bar and misses the source's later features | fixed in 0.2 | #380 |
| F-153 | Suppressing a cloned source's base leaves the clone's old body with no error | fixed in 0.2 | #381 |
| F-154 | Deleting a cloned source Part leaves its clones with the old body and no error | fixed in 0.2 | #383 |
| F-155 | Deleting a Part leaves the deleted joints' formulas and the other side's connector | fixed in 0.2 |  |
| F-156 | Deleting a Part under an active history rollback slides the bar | fixed in 0.2 | #384 |
| F-157 | Joint limits with min above max send every value to max | fixed in 0.2 | #385 |
| F-158 | Revolute angles are read wrapped to (−180°, 180°], so limits past ±180 snap a released part back | not rechecked | #386 |
| F-159 | A driven joint whose moving Part is grounded does not move and reports nothing | live in 0.2, server guards | #263 |
| F-160 | A feature that consumes the anchored body leaves a joint on the consumed body's old edge or face | live in 0.2, server guards | #387 |
| F-161 | A Revolute on planar faces spins the part about the face normal, like a wheel | not applicable in 0.2 |  |
| F-162 | An as-built Revolute turns about B's edge and ignores A's when the axes are apart | not rechecked |  |
| F-163 | A fresh align Revolute on two straight edges puts the part on the hinge, correctly | not rechecked |  |
| F-164 | A ticked-off joint limit keeps its formula dormant | not rechecked |  |
| F-165 | A limit that clamps a numeric drive overwrites the request and reports nothing | fixed in 0.2 |  |
| F-166 | QymCAD.app loses an edge or vertex anchor of a joint after save and reopen | fixed in 0.2 | #388 |
| F-167 | The app's Limits section never shows a limit formula | not rechecked |  |
| F-168 | A construction toggle that makes a profile of a several-profile feature vanish drops it from the feature with no error | live in 0.2, server guards | #390 |
| F-169 | A body under a datum point or axis can be suppressed or removed: the datum keeps its last place and nothing turns red | live in 0.2, server guards | #391 |
| F-170 | A formula typed into a manual datum axis does not move the axis | not rechecked | #392 |
| F-171 | The app's tree shows a datum's pool name, not the timeline node's name | not rechecked |  |
| F-172 | A two-point datum axis whose points coincide or vanish keeps its last line silently | fixed in 0.2 | #395 |
| F-173 | Deleting a datum axis silently turns its consumers about another axis | not rechecked |  |
| F-174 | A coordinate typed on a vertex datum point is written and ignored | not rechecked | #393 |
| F-175 | The app's Part copy leaves a vertex datum point on the source body | not rechecked | #394 |
| F-176 | An edit that removes the edge or face under a datum, while the body stays, leaves the datum at its old place with no error | live in 0.2, server guards | #395 |
| F-177 | Removing or reshaping a curve (`sketch_remove`, `sketch_edit` ops) drops one profile of a several-profile feature with no error | live in 0.2, server guards | #390 |
| F-178 | The properties panel shows an edge or face datum axis as "Manual" and a vertex datum point as plain coordinates | not rechecked | #396 |
| F-179 | Editing a datum point's coordinate in the properties panel is outside undo, and a revolve about an axis through that point does not follow later changes | not rechecked | #397 |
| F-180 | A primitive thinner than about 1e-5 mm builds silently wrong: a third of the volume, two faces, no error | fixed in 0.2 | #398 |
| F-181 | A prism's side count is rounded and clamped without a word, and has no upper limit | live in 0.2, server guards | #399 |
| F-182 | A cone with equal radii fails with a bare `OpFailed(Cone)` | fixed in 0.2 | #400 |
| F-183 | Suppressing a primitive that was united into the Part's body hides the Part's body | not rechecked |  |
| F-184 | With several bodies in a Part the app unites a new primitive with the last one only | property, unchanged |  |
| F-185 | A primitive united with a suppressed prior body gives an empty result without an error | live in 0.2, server guards | #401 |
| F-186 | A file saved with a Part active opens in the app as unsaved ("*") | not rechecked | #311 |
| F-187 | A split plane 1e-6..1e-5 mm from a face, or through a torus's axis, builds green without splitting; near a face it also damages the body | live in 0.2, server guards | #403 |
| F-188 | An edit that changes which faces a Split faces node cuts moves the ids of its pieces onto other pieces | live in 0.2, server guards | #404 |
| F-189 | A second split that crosses the first, or runs parallel on the wrong side, repeats face ids | live in 0.2, server guards | #405 |
| F-190 | A plane taken from a face stays at its creation place when the face has gone | live in 0.2, server guards | #406 |
| F-191 | A curved face used as the cutting plane gives an unpredictable plane | not rechecked | #407 |
| F-192 | Suppressing a Split faces node gives its consumers the whole face | not rechecked |  |
| F-193 | A fillet on the edge of one piece rounds the whole chain of that edge | not rechecked |  |
| F-194 | The app's pre-check of a Split faces plane measures in the world frame; the build cuts in the body's local frame | fixed in 0.2 | #408 |
| F-195 | ron 0.12.2 scans the rest of the input for ".." on every number it skips | not applicable in 0.2 |  |
| F-196 | Shell of a sheet builds a smaller sheet with the open face's neighbours cut back, with no error | not rechecked |  |
| F-197 | Chamfer picked together with the boundary edges of a sheet leaves those edges unchamfered, with no error | not rechecked |  |
| F-198 | Stitch with a tolerance wider than the gap between two sheets builds a "solid" that encloses nothing, with no error | live in 0.2, server guards | #410 |
| F-199 | Patch over edges that make more than one boundary builds the surface over one of them and drops the rest, with no error | live in 0.2, server guards | #411 |
| F-200 | The GUI takes a sheet as the object of only some tools; the core API takes it in more | not rechecked |  |
| F-201 | Thicken of a sheet goes along the sheet's own face normal, which for a loft depends on the order of its sections | property, unchanged |  |
| F-202 | A parameter edit leaves a derived datum and what turns or mirrors about it on the old geometry | not applicable in 0.2 |  |
| F-203 | A component pattern about an assembly datum axis stays where it was when a parameter moves the axis | not rechecked | #412 |
| F-204 | The copies of a component pattern are drawn at the origin, though their placements are right | not rechecked | #413 |
| F-205 | A cut with a sheet as A whose B misses reports success and B is gone | live in 0.2, server guards | #414 |
| F-206 | QymCAD 0.2 session boundaries and staged saves | property, unchanged |  |
| F-207 | A sketch pattern's copies are laid again, with new contour ids, when its count or step changes | live in 0.2, server guards |  |
| F-208 | A tilted datum plane of a 0.1.1 file opens shifted: 0.2 composes the tilts differently | live in 0.2, not guarded |  |
| F-209 | A datum axis made from a body's face in an assembly loses its body when a 0.1.1 file is brought to 0.2 | live in 0.2, not guarded |  |
| F-210 | Export writes every body of a clone of a several-body Part as the source's first body | live in 0.2, server guards |  |
| F-211 | A STEP file with external references is read by the app itself, past the checked path | live in 0.2, server guards |  |
| F-212 | The vertices of nested 3MF instances are not counted when the reader expands them | live in 0.2, server guards |  |
| F-213 | `facing` is judged by a face's mean mesh normal, so curved faces can land in it | live in 0.2, server guards |  |
| F-214 | `DeleteJoint` does not keep the pose the solve reached | live in 0.2, server guards |  |
| F-215 | A profile cut that misses a sheet reports success and leaves the sheet as it was | live in 0.2, server guards |  |
| F-216 | A thicken welded into a solid can add no material or leave two separate lumps, green | live in 0.2, server guards |  |
| F-217 | A stored selection that must keep every element narrows silently when the edit removes some | live in 0.2, server guards |  |
| F-218 | The edges on the cut face of a through-cut piece cannot be picked | live in 0.2, server guards |  |
| F-219 | An as-built Slider is read in B's frame, while the app's handle drags along A | live in 0.2, server guards |  |
| F-220 | Pasting a Part copies its operations and ignores the rollback marker | live in 0.2, server guards |  |
| F-221 | A sketch coordinate or distance formula cannot be zero on 0.2 | live in 0.2, server guards | #420 |
| F-222 | One edit can add many native history steps: the undo history is capped | live in 0.2, server guards |  |
| F-223 | A parameter that resizes a sketch pattern's source and lowers its count in one edit is refused | live in 0.2, not guarded | #421 |
