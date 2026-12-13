# Security model

qymcad-mcp is a **local stdio server**: it runs as the user who started it, with that user's file access, and
talks only to the MCP client that spawned it. It opens no network ports.

## Call-log privacy
Stdio serving writes a local call log by default (locations and configuration: [README](../README.md#call-log)).
It contains the arguments actually received and tool results, including file paths, parameter values and error
texts, plus client/server metadata, working directory and timings. Image data is omitted; image `base64_bytes` counts
the original base64 string's UTF-8 bytes. Nothing is uploaded or sent anywhere by the logger. Consider the log's
contents when sharing it. Set `QYMCAD_MCP_LOG=off` to disable logging, or choose another directory with that
variable. CAD-path confinement through `QYMCAD_MCP_ROOT` does not select or confine the log directory.

Records are bounded to 256 KiB and files to 64 MiB; truncation is marked. Oversized structured fields can be
replaced by marked JSON-text prefixes when cutting string values cannot meet the record limit.
Retention runs on startup and removes only matching regular `qymcad-mcp-*.jsonl` files older than 30 days,
then the oldest files above 200 previous logs, then the oldest until all logs, a full new one included, fit in 1 GiB. Logging failures disable logging while serving continues. See [ADR 0018](adr/0018-call-log.md).

The log directory is created readable by the user only (mode 0700, missing parents too); the default directory is
made so again on every start, while a directory named by `QYMCAD_MCP_LOG` that already exists is left as it is. Each
log file is created with mode 0600, never through a symbolic link at its path, and only as a regular file.

## Threats we guard against
- **Oversized or malformed protocol input.** One message on stdin is at most 8 MiB (line ending excluded): a longer
  line is read and dropped without being held, and answered with an invalid-request error that names the limit. A
  line that is not UTF-8 is answered with a parse error. In both cases the server goes on with the next line.
- **A confused or prompt-injected agent writing outside CAD files.** Tools that take paths accept only their
  own file types (`doc_open` / `doc_save`: `.qcad`; `export`: only the chosen format's extensions — `.step`/`.stp`,
  `.stl`, `.3mf`, `.glb`, `.obj`), so the server cannot be used to overwrite shell profiles, keys or source files.
  An export overwrites an existing file of that type without asking, keeps no `.bak` of it and does not carry its
  permissions over (a slicer project saved as `.3mf` is replaced for good). Relative paths resolve against the
  server's working directory. `render` writes no file: the image is returned inline.
- **Symlinks.** The target file and its save companions (`.tmp~`, `.bak`) must not be symbolic links; a
  write through a planted link would land in an arbitrary file.
- **Hard links and late swaps.** Exports are written by QymCAD inside a private staging directory of the session in
  the system temporary folder (mode 0700, `mkdtemp`-style: an existing entry of that name, a planted symlink
  included, is skipped, never followed), then the file is renamed over the target; when the target is on another
  volume, the file is first copied into such a directory created next to the target and renamed from there. A hard
  link, or a symlink swapped in after the check, never makes us truncate an unrelated file, and no other user can
  swap the temporary file while QymCAD's writers reopen it by name. `.qcad` saves work the same way: QymCAD writes
  the project into a private staging directory, and the server publishes it from a directory next to the target.
  The file being replaced is kept as `<name>.qcad.bak`, and the target's permissions are carried over. The `.bak`
  holds one generation: the next save over the same file replaces it with the file that save replaces, so two saves
  in a row leave no copy of the file as it was before the first (only `<name>.qcad.pre-0.2.bak` of an upgraded
  0.1.x file is never replaced).
- **What a killed process leaves.** The server cleans up its private directories when a call ends. If the process
  is killed during a save or an export, a hidden `.qymcad-mcp-<pid>-<n>` directory can be left next to the target,
  holding copies of the new file and of the file it was replacing; one in the temporary folder is swept at the next
  start, one next to a target is not. A `.qymcad-mcp-recovery-<...>` directory next to the target holds the previous
  `.bak` while a save runs, and is kept on purpose when a failed save cannot put that `.bak` back (the error names
  it). Delete such directories by hand once the files in them are not needed.
- **Optional confinement.** Set `QYMCAD_MCP_ROOT=/some/dir` in the server's environment to refuse any path
  outside that directory (symlinks are resolved before the check).
- **Regeneration errors anywhere in the document.** Export and render refuse when any timeline node has a
  regeneration error, even if the caller selects a clean body. This deliberately strict document-wide rule
  prevents output being mistaken for a successfully built model: failed QymCAD modifiers can pass their source
  shape through (FINDINGS F-008).
- **Overwriting a full document with an empty one** is refused by the server's save: an empty document does not
  replace a file that holds bodies or authored content unless `allow_empty` is set, and a save to the document's own
  path, with no path given, of a different model than the one loaded or saved there needs `overwrite` or a new path.
- **Expressions that crash the evaluator.** In QymCAD 0.1.x the expression parser had no depth cap and a string of
  100 000 `(` killed the server. QymCAD 0.2 refuses deeply nested expressions itself (FINDINGS F-031), so the server
  adds no check of its own. Structured tool arguments are limited to 32 levels of nesting.
- **Opening a document.** `doc_open` refuses a path whose last component is a symbolic link (the tool's path check).
  The engine then resolves the path, reads the resolved file once, without waiting on a FIFO and without following a
  link at its end, and checks that the file it read is the one it checked; a link swapped in between the tool's check
  and the resolution is followed (see Not in scope). QymCAD then opens a private copy of exactly those bytes, so a
  file changed after the check is not what it reads. The 1 GiB limit is on the file read, not on memory: a document
  is a zip that QymCAD unpacks and keeps in memory, with a limit of 4 GiB on each entry and none on their number or
  sum. So before anything keeps what it unpacks, the server unpacks every entry once and counts it: a document with
  an entry past 256 MiB, past 2 GiB in all, or with more than 65 536 entries is refused (a STEP embedded by `import`
  is at most 64 MiB). A document whose embedded STEP source holds external references is refused.
- **STEP and IGES imports.** `import` reads at most 64 MiB through the same checked read. A STEP file with external
  references (`APPLIED_DOCUMENT_REFERENCE`, `PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS` and their short forms)
  is refused: QymCAD would open the files they name by itself, past the checked path and the size limit.
- **Other import limits.** `sketch_import` (DXF, SVG) reads at most 16 MiB, as the other imports read (no symbolic
  link at the end, no wait on a FIFO, the opened file compared with the checked one), and a font for sketch text at
  most 64 MiB; a larger file is refused.
- **SVG drawings.** QymCAD reads SVG through usvg, which decompresses a compressed drawing without a limit, expands
  DTD entities, and reads the path in the `href` of an `image` or `feImage` itself, whole (a device, a FIFO, the
  server's own stdin). The server checks the drawing first and gives the app what it checked: a compressed drawing is
  decompressed by the server within 16 MiB (twice at most, as usvg would) and handed over decompressed; the XML is
  parsed as usvg parses it with at most 2 000 000 nodes; declared entities are refused when an entity refers to
  another, when they are referred to more than 1024 times or could expand past 1 MiB, and so are more than 64 CDATA
  sections (the reader joins them by copying); an `image` or `feImage`, whatever its namespace prefix, whose `href`
  is not a `data:` URL is refused, and an SVG embedded as a `data:` image is held to the same limits. usvg opens no
  other file: links name elements of the same document, `xml-stylesheet` is not read, and its font database is empty.

- **Mesh imports that reach other files or inflate without bound.** `import_mesh` reads at most 16 MiB, and
  QymCAD's readers follow paths written inside a mesh (glTF buffer `uri`, OBJ `mtllib`) and inflate ZIP
  containers (3MF, zipped AMF) with no limit (FINDINGS F-126). Before a reader runs, every such file must be one
  name directly in the mesh's folder (no `..`, absolute path, subfolder), opened with `O_NOFOLLOW|O_NONBLOCK`
  (no symlink, FIFO or device), regular, and it counts toward the 16 MiB; GLB chunks are walked like the reader
  and the URIs of every JSON chunk are checked. A container is inflated and counted first and refused past
  64 MiB, whatever its directory declares, and a mesh of more than 200 000 triangles is refused: the triangles of
  every piece read are counted together, an AMF object placed several times by a constellation once per placement,
  and a side file named several times (one glTF buffer file in several `buffers`) counts toward the 16 MiB each
  time, as the reader keeps a copy each time. The reader then
  runs on a private copy (mode 0700, temp dir) of exactly the bytes that were checked, so a file swapped after the
  checks never reaches it.

- **Argument sizes.** Every list argument of the sketch and feature tools (entities, curve and contour ids,
  polyline and spline points, `profiles_at`, loft `sections`, stitch `parts`) holds at most 1000 items; sketch text
  at most 4096 characters; one face or edge selection at most 10 000 ids and parts in all (and 512 parts); every
  tool's `name` at most 256 characters and no control characters. Each limit is in the argument's description and
  is checked before any work.
- **Kernel output on the protocol channel.** OpenCASCADE prints to stdout (F-019); the server moves fd 1 to
  stderr so nothing but JSON-RPC reaches the client (ADR 0005).

## Not in scope
- Malicious `.qcad` files: they are parsed by QymCAD's own loader (serde/RON, OCCT B-rep). Open only files
  you trust, as with the QymCAD app itself.
- Resource exhaustion by huge models: the server is single-user and local. Known limits that remain: QymCAD's mesh
  readers (3MF, AMF, glTF) lay down the vertices of every placement before the server counts anything, so a small
  file that places one large object many times can exhaust memory inside the reader (upstream issue #422); STEP and
  IGES are read by OpenCASCADE within 64 MiB but without a limit on time or entities; and a call cannot be
  cancelled: the server serves one request at a time, so a long call blocks the next until it ends.
- Another process running as the same user, or anyone who can rename directories inside the target's parent
  while an export runs: such a process already has the user's write access to those files, and paths are
  resolved by name (the standard library has no `openat`/`renameat`). `QYMCAD_MCP_ROOT` confines what the
  agent asks for; it is not a sandbox against concurrent local processes.

Report security issues privately via GitHub security advisories of this repository.
