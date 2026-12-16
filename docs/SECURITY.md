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

Records are bounded to 256 KiB and files to 64 MiB (a full file is followed by another of the same process, which keeps its first file and its newest three: 256 MiB, and never more than 7 files it wrote in, of those left where it made them, when it cannot remove its own); truncation is marked. Oversized structured fields can be
replaced by marked JSON-text prefixes when cutting string values cannot meet the record limit.
Retention runs on startup and removes only matching regular `qymcad-mcp-*.jsonl` files older than 30 days,
then the oldest files above 200 previous logs, then the oldest until all logs, a full new one (256 MiB) included, fit in 1 GiB; servers already running can each add up to 256 MiB before the next start (448 MiB one that cannot remove its own files). A log whose advisory lock is held by a live process is
not removed and is counted first against those limits; this needs a file system where the lock can be seen (a network mount such as NFS or
SMB may not show it), a server that takes one (not an earlier release) and a log this user may open (not another user's in a shared directory), and covers only the file written now, not a server's earlier files. Logging failures disable logging while serving continues. See [ADR 0018](adr/0018-call-log.md).

The log directory is asked for readable by the user only (mode 0700, missing parents too; on a file system that keeps no modes, such as FAT, a directory named by `QYMCAD_MCP_LOG` and the files have the modes of the mount, and a default directory whose mode the mount refuses to set leaves the log off, while one where the mount takes the change without keeping it has the mount's modes); the default directory is
made so again on every start (not when its path is a symbolic link to a directory: that is followed and left as it is), while a directory named by `QYMCAD_MCP_LOG` that already exists is left as it is. Each
log file is created with mode 0600 (where the mount gives the mode instead, the server says on stderr at start when it lets other users read the file), never through a symbolic link at its path, and only as a regular file.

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
  file changed after the check is not what it reads. The 1 GiB limit is on the file read, not on memory: a document is
  a zip that QymCAD unpacks and keeps in memory, with a limit of 4 GiB on each entry and none on their number or sum.
  So before anything keeps what it unpacks, the server unpacks every entry once and counts it: a document with an
  entry past 256 MiB, past 2 GiB in all, or with more than 65 536 entries is refused (a STEP embedded by `import` is
  at most 64 MiB). Entries are counted before the zip library reads its directory, by the signatures of directory
  records anywhere in the bytes, and a ZIP64 end record anywhere that declares more entries is refused too (fail
  closed: a stored entry holding such bytes counts as well). At most 64 end of central directory records are taken:
  the zip library reads the directory again for each one it finds. A document whose embedded STEP source holds
  external references is refused.
- **STEP and IGES imports.** `import` reads at most 64 MiB through the same checked read. A STEP file with external
  references (`APPLIED_DOCUMENT_REFERENCE`, `PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS` and their short forms)
  is refused: QymCAD would open the files they name by itself, past the checked path and the size limit.
- **Other import limits.** `sketch_import` (DXF, SVG) reads at most 16 MiB, as the other imports read (no symbolic
  link at the end, no wait on a FIFO, the opened file compared with the checked one), and a font for sketch text at
  most 64 MiB; a larger file is refused.
- **SVG drawings.** QymCAD reads SVG through usvg, which decompresses a compressed drawing without a limit, expands
  DTD entities, and reads the path in the `href` of an `image` or `feImage` itself, whole (a device, a FIFO, the
  server's own stdin). The server checks the drawing first and gives the app what it checked: a compressed drawing is
  decompressed by the server within 16 MiB (twice at most, as usvg would) and handed over decompressed. The check
  builds no tree: it reads the text once, as the app's XML reader (roxmltree) reads it, and refuses what it cannot
  read that way ("not well-formed XML near byte N") rather than leave it to the app. It refuses more than 2 000 000
  `<` or `=` in the text (the reader reserves room for each), an element with more than 256 attributes, more than 256
  namespace declarations in the whole drawing (the reader compares those in scope pairwise), more than 64 CDATA
  sections, more than 256 declared entities, an entity whose value holds `<` (so an expansion makes no markup), holds
  any reference (`&`, a character reference included), or is a parameter entity, more than 1024 references to
  entities, or more than 1 MiB they could expand to. An `image` or `feImage`, whatever the prefixes, is refused unless
  every `href` of it is a `data:` URL without `&`, with a header (what stands before its first `,`) of at most 256
  bytes, and of any type but `image/svg+xml` and `text/plain` (usvg draws the raster types and leaves the others out):
  a file path, an element of the drawing named by `#id` (usvg falls back to reading a file of that name when it drops
  the element, as it does for a `rect` inside `text`), and a drawing embedded as `image/svg+xml` or `text/plain` (the
  type of a URL without one; usvg parses it again for every use of it) are all refused. usvg opens no other file:
  links name elements of the same document, `xml-stylesheet` is not read, and its font database is empty.
- **What the SVG check leaves to the app's reader** (costs of its reading, not ways past the check): a raster `data:`
  image is decoded again for every `use` of it; the reader may still reserve room for up to 2 000 000 nodes and
  attributes; it looks the prefix of every element and prefixed attribute up among the namespaces in scope, at most
  256 (the worst 16 MiB drawing tried took 0.6 s); the time spent matching CSS rules to elements is not bounded
  (upstream issue #442). The nesting depth is held by the check itself to the app's 1024 levels: the app's own depth
  scan ends a comment at `<!-->` and can be misled into letting its parser recurse past the stack. The 256-byte
  `data:` header protects the app too: usvg parses the same header with the same crate, which compares each parameter
  of the type with every one before it.

- **Mesh imports that reach other files or inflate without bound.** `import_mesh` reads at most 16 MiB, and QymCAD's
  readers follow paths written inside a mesh (glTF buffer `uri`, OBJ `mtllib`) and inflate ZIP containers (3MF, zipped
  AMF) with no limit (FINDINGS F-126). Before a reader runs, every such file must be one name directly in the mesh's
  folder (no `..`, absolute path, subfolder), opened with `O_NOFOLLOW|O_NONBLOCK` (no symlink, FIFO or device),
  regular, and it counts toward the 16 MiB; GLB chunks are walked like the reader and the URIs of every JSON chunk are
  checked. Each entry of a container is counted as it is inflated and refused past 64 MiB, whatever its directory
  declares (the limit is per entry, not for the container in all). The app's reader counts "pieces" as it places
  objects, and may count at most 20 000: AMF one per constellation it walks (the top one included) and one per
  instance, none for an object no constellation places; 3MF one per build item, one per object it bakes and again per
  component baked under it, and one per part it names (a plain build item counts twice, a named leaf component once as
  a part and once baked); glTF one per node visit. The zip of a 3MF or zipped AMF is counted before the reader opens
  it, as a document's is (directory-record signatures in the bytes, and both counts of every ZIP64 end record, at most
  65 536; at most 64 end records): the zip library reserves room for what the directory declares before any limit of
  the reader holds. It lays down the vertices of each placement before anything else counts them, and finds the roots
  of an AMF or glTF before counting (QymCAD issue #422), so this bounds placements, not memory: one large object
  placed many times is still read whole each time. A mesh of more than 200 000 triangles is refused: the triangles of
  every piece read are counted together, an AMF object placed several times by a constellation once per placement, and
  a side file named several times (one glTF buffer file in several `buffers`) counts toward the 16 MiB each time, as
  the reader keeps a copy each time. The reader then runs on a private copy (mode 0700, temp dir) of exactly the bytes
  that were checked, so a file swapped after the checks never reaches it.

- **Argument sizes.** Every list argument of the sketch and feature tools (entities, curve and contour ids,
  polyline and spline points, `profiles_at`, loft `sections`, stitch `parts`, `hole.points`, `import.solids`, export
  and render `bodies`, `piece_names`, `sketch_constrain.refs`, `topology` `face_kind`/`edge_kind`) holds at most 1000
  items; sketch text at most 4096 characters; one face or edge selection at most 10 000 ids and parts in all (and 512
  parts). A `name` a tool creates or sets holds at most 256 characters and no control characters, checked when the
  arguments are decoded; a `name` that refers to what is there is not held to it (`param_delete`, and `param_set` of
  a parameter that exists, compared trimmed as the engine compares), and `param_set` checks a new name in its
  handler, before it changes anything. Each limit is in the argument's description or in the `select` grammar that selections follow (a selection argument with a description of its own, such as `sweep.path.edges`, `remove_face.faces` or `measure.face`, does not point to it), but for the six names of `primitive`, which are held to the name rule without their schemas saying so.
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
