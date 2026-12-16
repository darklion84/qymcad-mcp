# qymcad-mcp

An [MCP](https://modelcontextprotocol.io) server that lets an AI agent build **native, parametric
[QymCAD](https://github.com/QymIs-Tech/QymCAD) parts** — sketches, extrusions, cuts, fillets, holes, driven by
named parameters — and save them as `.qcad` files you open and edit in the QymCAD app.

> Status: **pre-release.** 74 tools for QymCAD 0.2 (release `v0.2.0-dev.20261211`): documents, parameters and named
> driving dimensions; sketches (rotated rectangle, circle, tangent circle, line, polyline, spline, arc, ellipse,
> ellipse arc, polygon, slot, text) fully dimensioned with expressions, plus curve constraints and curve editing
> (trim, extend, break, offset, corner fillet/chamfer, point mirror), sketch patterns and projections; datum planes,
> points and axes; primitives;
> extrude / cut / revolve / sweep / loft; fillet, chamfer, hole, shell, thread, draft, thicken, push face, remove face;
> linear / circular arrays, mirror, move, split, body booleans; sheet (surface) bodies: face copy, offset surface,
> stitch, trim, patch, replace face;
> topology and descriptive selections; re-picking the edges/faces of an existing fillet, chamfer, shell, push face or remove face;
> root-level multi-body Parts, placement, grounding, Part clones, copies and deletion, and native Rigid, Slider and
> Revolute joints with limits;
> renaming features, sketches, bodies and Parts; feature suppression, reordering and the history rollback marker;
> body visibility and Part colour; measuring distances, angles, lengths and radii;
> atomic modelling batches, feature deletion and undo;
> STEP/IGES, DXF/SVG and mesh import (STL, OBJ, PLY, glTF/GLB, 3MF, AMF) with recognition into B-reps;
> export to STEP / STL / 3MF / GLB / OBJ (Part colour in 3MF/GLB/STEP) and a rendered PNG preview.
> See [docs/TOOLS.md](docs/TOOLS.md) for every tool and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how the
> server is built. Known limits and QymCAD quirks are in [docs/FINDINGS.md](docs/FINDINGS.md).


## Support the project
If you want to support development and chip in for the tokens that keep it going:

- any EVM-compatible crypto: `0xdB157BC1Aa33f176e01dc8D295D6B20f37B8B7D2`
- rubles via YooMoney: `41001678952661`

Хотите поддержать и подкинуть на токены для продолжения разработки — любая EVM-совместимая крипта на кошелёк
выше или рубли на ЮMoney `41001678952661`.

## How it works
The server links the QymCAD 0.2 session crates and QymCAD's own fork of the OpenCASCADE kernel directly and runs
headless: no QymCAD window is driven. One in-process `qymcad_session::Session` holds the open document; every tool
call is a request to the same operations the app runs, followed by a wait until the rebuild settles. The agent calls
tools (`doc_new`, `param_set`, `sketch_create`, `extrude`, `fillet`, `doc_save`, ...); each call reports errors,
warnings, volume and bounding box. A call either lands whole or leaves the document as it was. You open the saved
file in QymCAD (File > Open) and change parameters there; the part rebuilds. The server keeps its own private home
folder and turns the app's autosave off, so it never touches the settings or autosave files of an installed QymCAD.

Use `batch` for predictable sequences of 1–200 modelling operations on the open document:

```json
{
  "steps": [
    { "tool": "param_set", "args": { "name": "w", "value": 30 } },
    { "tool": "param_set", "args": { "name": "t", "value": 4 } },
    { "tool": "sketch_create", "args": { "plane": "XY", "name": "outline" } },
    { "tool": "sketch_add", "args": { "sketch": "outline", "entities": [{ "type": "rect", "w": "w", "h": 20 }] } },
    { "tool": "extrude", "args": { "sketch": "outline", "height": "t", "name": "plate" } }
  ]
}
```

Every step's tool name and argument type are checked before anything runs. Steps use the same arguments,
JSON-string compatibility and handlers as individual calls, and can refer to earlier objects by name or id.
Each step retains its normal rebuild and checks. A failed step rolls back the whole batch; a successful
batch is one undo entry, labelled `Batch (N steps)`, among the 16 retained calls. Results are compact by
default, with created-node ids/names and final bodies/warnings/errors; `"verbose": true` adds each tool's
full result. Use individual calls when you need to inspect `topology`, `sketch_info`, `select` or a `render`
between operations. Document tools, undo, output, inspection and nested batches are refused inside `batch`.

For a root assembly, rename the initial Part with `rename {target:{part:id},name:"carcass"}`. Use `part_new`
to create each moving multi-body Part, `part_select` to choose its modelling context (not an undo step and not saved),
`part_place` for a free Part's placement and `ground` to fix the carcass. `joint_create` connects planar face anchors
with native Rigid or Slider joints, or straight edges with a Revolute hinge; with nothing grounded, A's Part is
grounded, as in the app. Slider requires an explicit `axis:{base_plane:"XZ"}` for −Y travel. `mode:"as_built"` retains
the assembled pose before solving. `joint_set` sets absolute travel, including zero; a number past a limit is refused,
a formula past it is held at the limit and reported as `clamped`; a formula follows its global parameter on
regeneration. Use `release:"offset"` to clear formula and drive for persistent free dragging. `joint_limits` sets or
removes limits, `joint_delete` removes an attachment, `part_instance` makes the app's clone of a Part,
`part_copy` an independent copy and `part_delete` the app's tree Delete. `assembly_info` reports native placements,
drives, limits and mechanism health. These edits support batch and undo. Nested assemblies, other joint kinds and
relations are not exposed.

Geometry stays Part-local: `topology`/`select` report that coordinate frame, while measurement, export and
render use world placement. `bbox` of `doc_info` is the body's box in its Part's frame (`bbox_local`). In a document
with several Parts or a placed Part, `doc_info` also reports ownership, `world_transform` and `bbox_world`.

## Versions and compatibility

**The server and the QymCAD app must be the same release.** Each server version is built against exactly
one QymCAD release, and it carries that release's number:

- server `0.2.0-dev.20261211` works with QymCAD `v0.2.0-dev.20261211`;
- a fix to the server for the same QymCAD release adds a counter: `0.2.0-dev.20261211.1`, `.2`, …;
- tags in this repository follow the same pattern: `v0.2.0-dev.20261211`, `v0.2.0-dev.20261211.1`.

So the QymCAD part of the server's version is the app you need. `qymcad-mcp --version` prints both, and at
startup the server warns when the installed QymCAD.app is a different release.

| qymcad-mcp | QymCAD release | OpenCASCADE |
|---|---|---|
| 0.2.0-dev.20261211 and its fixes `.1`, `.2`, `.3` | v0.2.0-dev.20261211 | 8.0.1, QymCAD's fork (built by `scripts/build-occt.sh`) |
| 0.1.1-dev.20261026 and its fixes `.1` … `.22` | v0.1.1-dev.20261026 | 7.9.3 (Homebrew) |
| 0.1.0 (numbered before this scheme) | v0.1.0-dev.20261001 | 7.9.3 (Homebrew) |

Why it matters: QymCAD changes its file format between releases. Files saved by QymCAD 0.2 and by this server are
file format 3 and do not open in QymCAD 0.1.1 (QymCAD's own release notes say so). Files from QymCAD 0.1.x open in
0.2, with a format upgrade:

- `doc_open` brings a 0.1.x file (file format 2) to format 3 and rebuilds it with the 0.2 kernel. The result
  reports a note that says so and, when something has no place in 0.2, a warning naming what was left out. Check
  volumes and bounding boxes against what you expect: a rebuild can differ.
- Opening never writes to the file. `doc_open` reads the file once and QymCAD opens a private copy of those bytes.
- The first `doc_save` over that same file writes format 3 and keeps the original: next to the document the server
  leaves `<name>.qcad.pre-0.2.bak` (the original 0.1.x bytes; made once and never replaced) and `<name>.qcad.bak` (the
  previous bytes, as on every save over an existing file). The `doc_save` result carries a `note` naming the first.
  Saving to another path leaves the original untouched and makes no `.pre-0.2.bak`.
- That first save is refused, with nothing changed, when the file at the path is no longer the one that was opened
  (another program or session wrote it) or when a `.pre-0.2.bak` there already holds a different original: save to
  another path, or move the backup away. A file that is gone is simply written anew.
- Known differences of upgraded files: a datum plane with two nonzero tilts, or a tilted plane on a turned parent,
  is laid the 0.2 way and can stand elsewhere (FINDINGS F-208); the splines of a 0.1.0 file are not read, and the
  server warns per sketch where drawn points stand on no curve (F-075); a formula dimension of zero size is left out
  with a warning.

### Changes for tool users since the 0.1.1 server

The tool list is the same 74 tools. What differs, checked against [docs/TOOLS.md](docs/TOOLS.md) and the code:

| Tool | Server 0.1.1 | Server 0.2 |
|---|---|---|
| `topology`, `select`, every face/edge argument | small integer ids | persistent names as decimal strings of 64-bit numbers; a JSON number is refused. Valid for one body: re-read after every feature, as before |
| body arguments | an id or a name | also `{"node": n, "slot": k}` for the further outputs of one node (pieces of `split`, a far-away `primitive`); the first output keeps the node's id |
| descriptive selections (`fillet`, `chamfer`, ...) | `fillet` stored the names of the edges it found | a description is stored as a native query that follows the model; `facing`, `kind`, `along` and edge `extreme`/`largest` are frozen to picks when made. The result reports `selection_storage`. `concave`/`convex` use the app's smooth-junction limit (about 1.5°) |
| `sketch_create` on a face | x/y of a face sketch: −Z: +Y/+X, −X: +Z/+Y, +Y: +Z/+X | as the face is seen from outside: −Z: +X/−Y, −X: −Y/+Z, +Y: −X/+Z (the other faces as before) |
| `sketch_add`, `param_set`, `dimension_set` | a coordinate formula could be 0 | a formula coordinate that is 0 is refused (pass the number 0), also when a parameter edit would take it to 0; one that would change sign is refused as before |
| `extrude` | a reversed height read as a positive length | a reversed height reads as a negative number, as formulas see it; on later edits a negative height goes to the other side and a negative `down` lifts the body off the sketch plane |
| `sketch_project` | the body had to be built before the sketch | the body may be built after it; a body of another Part is carried through the Parts' placements |
| `plane_offset` | tilts about the original axes | Tilt Y turns about the Y axis Tilt X left, and a child plane is laid on its parent's frame with the parent's Turn: the same numbers can give another plane |
| `primitive` | separate node, move and union | one native node that adds to the Part's body; sizes up to 10000 mm (0.1.1: 100000); one apart from the body becomes slot 1 |
| `shell` | outward and centred walls had rounded joins | sharp joins (the app has no join choice) |
| `draft`, `thicken` | a negative `draft` angle; `thicken` consumed the sheet | `draft` takes 0 < angle ≤ 60, `flip` gives the other lean; `thicken` keeps the sheet and welds the plate onto the Part's solid, up to 1000 mm thick |
| `thread` | fit lowered to keep the groove open | the app moves the groove radially (`radial_relief`) |
| `circular_array`, `mirror`, `split` | world axes; a plane face from any body | the Part's axes, an angle under a full turn is the span of the copies (`angle/(count−1)` apart), the plane face must belong to the body acted on; `split` pieces are slots of the split node, bottom to top |
| `import`, `import_mesh` | a subset of solids could be chosen; a mesh body could be moved | every solid lands (`solids` naming a subset is refused); a STEP file with external references is refused; `move` of a mesh needs `recognise` first |
| `appearance` | colour per body lineage | colour belongs to a Part and shows on all its bodies |
| `rename` | also joints | joints cannot be renamed (the app names them by kind and number); a sketch and its timeline node share one name |
| `measure` | some pairs refused; centre distances | every pair of points, lines, circles, planes and cylinders has a value; circles report the gap of the rims, cylinders the gap of the walls |
| `history_rollback` | one marker per document, could stand on a sketch | one marker per Part; sketches and datums are outside the history and always built, so a marker after one is refused with the nearest allowed position |
| `feature_suppress`, `feature_reorder` | refused multi-output features | accept them; `lost_body_metadata` is always empty (names, visibility and colour survive) |
| `export`, `render` | hidden bodies were included by default; `color_rgb` was the colour shown | refused while any current body is hidden, unless `visible_only` is true; in STEP/3MF/GLB `color_rgb` is the Part colour the file holds (`null`, `color_source: "none"` without one); `export` lists shown bodies a STEP file leaves out (`left_out`) and refuses a file that would hold a clone of a several-body Part together with its source |
| `joint_create`, `ground`, `joint_set`, `joint_limits` | A had to be grounded, B free; a number past a limit was clamped | with nothing grounded, A's Part is grounded, as in the app; a number past a limit is refused, a formula past it is held at the limit and reported as `clamped`; `null` takes a bound off with its formula; deleting a joint takes its connectors with it |
| `part_instance`, `part_copy` | a clone needed a one-solid Part; a copy stood where its source stood | a clone repeats every body of the source; both stand beside the source, as the app places them |
| `doc_info`, `topology` | boxes and areas from a fixed reporting mesh | `bbox` is the kernel's exact box; `area_mm2` and face areas come from the display mesh (in `topology` a cylinder side reads 0.085% low) |
| `doc_open` | files of the same release only | also files of QymCAD 0.1.x, upgraded as described above |

Unchanged: parameter names and expressions are case-sensitive; every call is atomic; `batch` takes 1–200 steps in one
undo entry; `undo` keeps the last 16 calls and there is no redo; `feature_delete` and `param_delete` still refuse while
something depends on what they remove.

## Build (macOS)
QymCAD 0.2 is built on its own fork of OpenCASCADE 8.0.1; a Homebrew or system OpenCASCADE does not fit. Build the
kernel once, then the server:
```sh
brew install cmake                # and a C++17 compiler (Xcode command line tools)
scripts/build-occt.sh             # about 25 minutes, 120 MB: builds QymCAD's OCCT fork and links it as ./.occt
cargo build --release             # Rust 1.89 or newer; fetches the QymCAD crates from git at the pinned tag
```
`scripts/build-occt.sh` pins the fork's commit (the one QymCAD's release pins) and installs it under
`~/.local/opt/qymcad-occt/<commit>`; set `QYMCAD_OCCT_PREFIX` to install elsewhere and `QYMCAD_OCCT_WORK` to keep the
download and build directory. `./.occt` is a symlink to that install (it is not committed): run the script again in a
new checkout or worktree, which only relinks when the install is already there. `.cargo/config.toml` points the
kernel bridge at `.occt/include/opencascade` and `.occt/lib`; set `OCCT_INCLUDE_DIR` and `OCCT_LIB_DIR` to use another
build of the same fork. The QymCAD crates are pinned by tag in the root `Cargo.toml` (see
[docs/UPGRADING.md](docs/UPGRADING.md)).

## Use with Claude Code
```sh
cargo build --release
claude mcp add qymcad --scope project -- "$PWD/target/release/qymcad-mcp"   # run inside your CAD project
```
or put this in the project's `.mcp.json`:
```json
{ "mcpServers": { "qymcad": { "command": "/absolute/path/to/qymcad-mcp/target/release/qymcad-mcp" } } }
```
Any MCP client that speaks stdio works the same way. The server prints its QymCAD release and whether the
installed QymCAD.app matches to stderr at startup.

Paths: documents are `.qcad` files; imports and exports accept only the extensions of their own formats; set `QYMCAD_MCP_ROOT` to confine all paths to one
directory. See [docs/SECURITY.md](docs/SECURITY.md).

## Call log
Every stdio server process writes a local JSONL call log by default: `~/Library/Logs/qymcad-mcp/` on macOS,
or `$XDG_STATE_HOME/qymcad-mcp/` elsewhere (fallback: `~/.local/state/qymcad-mcp/`). Set `QYMCAD_MCP_LOG`
to another directory, or to `off` to disable it (`0`, `false`, and `no` also work, case-insensitively).
An unset or empty value uses the default. Startup stderr shows this process's file, named
`qymcad-mcp-YYYYMMDDTHHMMSSZ-pid.jsonl`; `--version` and `--dump-tools` create no log. When logging is on,
`initialize.result.instructions` appends exactly
`"\nCall log of this server process (JSONL, for diagnosing problems): <path>."` with that file's path.
Nothing is added when off. This sentence is the only protocol-output difference: all other initialize fields
match, and every response after initialize is byte-identical with logging on or off.

Read the records in order: `call` saves received arguments before a tool runs, and `result` saves its answer
and elapsed milliseconds with the same `seq`. The last `call` without a matching `result` identifies the call
that crashed or hung, provided logging had not stopped because of an I/O failure or the size limit with no next file
to go on in, and provided the files are all there: a `call` at the end of one file has its `result` in the next, and
a long run removes its middle files (below), so read the newest files of the process, not only the first. Records also
include startup, initialization, JSON-RPC errors, Rust panics and transport shutdown. Image results contain
MIME type and `base64_bytes` (the original base64 string's UTF-8 byte length), with image data omitted.

Logs contain tool arguments and results, including file paths, parameter values and error texts. They stay in
the log directory; nothing is sent anywhere. Each record is limited to 256 KiB and each file to 64 MiB; a full file ends
with a `log_continues` record whose `next` is the name (the files stand in one directory) of the file the process
writes on in: same pid, a later time in its name; it begins with `log_continued`, which names `previous` and `first`.
The path announced at start is the first file's. A process keeps its first file and its newest three (4 files,
256 MiB), removing its own files between as it goes on, so `previous` of the oldest kept can name a file that is gone
(a file it cannot remove is tried again, and the log stops before a process holds more than 7 it wrote in);
retention of the directory runs when a server starts. Oversized
strings are cut with a truncation marker; oversized structured fields can become marked JSON-text prefixes.
Startup removes matching logs older than 30 days, then keeps at most 200 previous logs, then removes the oldest until all logs, a full new one (256 MiB) included, fit in 1 GiB;
servers already running can each add up to 256 MiB before the next start (448 MiB one that cannot remove its own files).
A log whose lock is held by a live server is not removed: it counts first against those limits, and if live logs alone
pass them every other log goes and the live ones stay. This holds where the lock can be seen, a local file system; not
on a network mount where it may not be (NFS, SMB), not for a server of an earlier release (no lock), not for another user's log that may not be opened, and only the file a server writes now
is locked, its earlier files are ordinary logs.
See [ADR 0018](docs/adr/0018-call-log.md).

## Development
See [AGENTS.md](AGENTS.md) (rules, build, test), [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md),
[docs/FINDINGS.md](docs/FINDINGS.md) (QymCAD behaviour we rely on), [docs/adr/](docs/adr/) (decisions),
[docs/UPGRADING.md](docs/UPGRADING.md), [docs/COVERAGE.md](docs/COVERAGE.md) (what the tools do not expose) and
[docs/BACKLOG.md](docs/BACKLOG.md). How changes are reviewed: [docs/reviews/](docs/reviews/).

## License
AGPL-3.0-or-later, the same as QymCAD, whose code this server links.
