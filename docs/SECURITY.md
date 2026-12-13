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

## Threats we guard against
- **A confused or prompt-injected agent writing outside CAD files.** Tools that take paths accept only their
  own file types (`doc_open` / `doc_save`: `.qcad`; `export`: only the chosen format's extensions — `.step`/`.stp`,
  `.stl`, `.3mf`, `.glb`, `.obj`), so the server cannot be used to overwrite shell profiles, keys or source files.
  An export overwrites an existing file of that type without asking. Relative paths resolve against the server's
  working directory. `render` writes no file: the image is returned inline.
- **Symlinks.** The target file and its save companions (`.tmp~`, `.bak`) must not be symbolic links; a
  write through a planted link would land in an arbitrary file.
- **Hard links and late swaps.** Exports are written inside a private staging directory created fresh next to
  the target (mode 0700, `mkdtemp`-style: an existing entry of that name, a planted symlink included, is skipped,
  never followed), then the file is renamed over the target. A hard link, or a symlink swapped in after the
  check, never makes us truncate an unrelated file, and no other user can swap the temporary file while
  QymCAD's writers reopen it by name. `.qcad` saves work the same way: QymCAD writes the project into a private
  staging directory, and the server publishes it from a directory next to the target. The file being replaced
  is kept as `<name>.qcad.bak`, and the target's permissions are carried over.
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
- **Opening a document.** `doc_open` reads the file once, at most 1 GiB, without waiting on a FIFO and without
  following a link at the end of the path, and checks that the file it read is the one it checked. QymCAD then
  opens a private copy of exactly those bytes, so a file changed after the check is not what it reads. A document
  whose embedded STEP source holds external references is refused.
- **STEP and IGES imports.** `import` reads at most 64 MiB through the same checked read. A STEP file with external
  references (`APPLIED_DOCUMENT_REFERENCE`, `PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS` and their short forms)
  is refused: QymCAD would open the files they name by itself, past the checked path and the size limit.
- **Other import limits.** `sketch_import` (DXF, SVG) reads at most 16 MiB, and a font for sketch text at most
  64 MiB; a larger file is refused.

- **Mesh imports that reach other files or inflate without bound.** `import_mesh` reads at most 16 MiB, and
  QymCAD's readers follow paths written inside a mesh (glTF buffer `uri`, OBJ `mtllib`) and inflate ZIP
  containers (3MF, zipped AMF) with no limit (FINDINGS F-126). Before a reader runs, every such file must be one
  name directly in the mesh's folder (no `..`, absolute path, subfolder), opened with `O_NOFOLLOW|O_NONBLOCK`
  (no symlink, FIFO or device), regular, and it counts toward the 16 MiB; GLB chunks are walked like the reader
  and the URIs of every JSON chunk are checked. A container is inflated and counted first and refused past
  64 MiB, whatever its directory declares, and a mesh of more than 200 000 triangles is refused. The reader then
  runs on a private copy (mode 0700, temp dir) of exactly the bytes that were checked, so a file swapped after the
  checks never reaches it.

- **Kernel output on the protocol channel.** OpenCASCADE prints to stdout (F-019); the server moves fd 1 to
  stderr so nothing but JSON-RPC reaches the client (ADR 0005).

## Not in scope
- Malicious `.qcad` files: they are parsed by QymCAD's own loader (serde/RON, OCCT B-rep). Open only files
  you trust, as with the QymCAD app itself.
- Resource exhaustion by huge models: the server is single-user and local.
- Another process running as the same user, or anyone who can rename directories inside the target's parent
  while an export runs: such a process already has the user's write access to those files, and paths are
  resolved by name (the standard library has no `openat`/`renameat`). `QYMCAD_MCP_ROOT` confines what the
  agent asks for; it is not a sandbox against concurrent local processes.

Report security issues privately via GitHub security advisories of this repository.
