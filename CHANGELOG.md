# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow [SemVer](https://semver.org/).

## Unreleased

- The call log goes on past its 64 MiB file limit. A full file ends with a `log_continues` record whose `next` is the
  name of the next file (a name, not a path: the files stand in one directory), and the process writes on in that,
  which starts with `log_continued` (`previous`, `first`, also names). The names keep the form
  `qymcad-mcp-YYYYMMDDTHHMMSSZ-pid.jsonl` with a later time. The path announced at start is still the first file's. A
  process keeps its first file and its newest three, so 4 files of 64 MiB: it removes its own files between as it goes
  on, and the `log_continued` of the oldest one kept names a file that is gone. A file it cannot remove is tried again
  each time, and with too many left the log stops: a process never holds more than 7 files. When the next file cannot
  be made or written the log stops with one `log_limit` record, as before (without it, when the closing line itself
  cannot be written); no tool call fails. Retention at startup now leaves room for such a full log: it removes the
  oldest logs until the rest and 256 MiB fit in 1 GiB (it left 64 MiB).
- Log retention does not remove the log a live server is writing. Each server keeps an advisory lock on the file it
  writes (`flock`), and the retention at startup removes a log only while it holds the lock on it and the name is
  still that file, so a log whose lock is held stays, whatever its age, and counts first against the limits of 200
  files and 1 GiB; when live logs alone pass a limit, every other log goes. This holds where the lock can be seen: a
  local file system. It does not cover a network mount where the lock of another process may not be seen (NFS, SMB), a
  server of an earlier release (it holds no lock), a log of another user that this user may not open (a shared
  directory), or the earlier files of a live server: only the file it writes now is locked, the rest are ordinary
  logs. The 1 GiB is what a start leaves: each running server can add up to 256 MiB before the next one.
- **Incompatible.** `topology` takes a `limit` of at most 10000 (faces, and as many edges); a larger value is
  refused before the body is read, with the bound in the message and in the description of the argument. A reply of
  more rows than that is more than a caller can read, and `faces_total`, `edges_total`, `faces_omitted` and
  `edges_omitted` say how much a filter or a smaller `limit` leaves out. A `limit` up to 10000, and none, answer as
  before.
- `select` and `topology` read a large body in one pass over its rows. `select` found each matched row by a search of
  all the rows, and counted the faces of each name once per match; `topology` with `adjacency: true` searched every
  native line for every face, before `limit` cut the rows. On a body of 9,600 faces and 19,200 edges (1,600 blocks
  from one drawing) `select` of every face took 1.95 s, now 0.25 s, of every edge 1.93 s, now 0.37 s, and `topology`
  with `adjacency` took 61 s, now 0.21 s; on one of 21,600 faces `select` of every face took 9.1 s, now 0.65 s. The
  rows, their order and the refusals are the same.
- `render` and `export` with `bodies` look the list up in one pass: the timeline was searched once per listed body
  and, for `render`, once per result row for each of them (162,100 searches for 1,000 listed ids of 300 bodies, now
  1), and `export` searched its sets of bodies once per body. `render` of that list took 0.88 s, now 0.05 s;
  `export` of it took 0.18 s, now 0.14 s, the rest being the kernel's meshing and the writing. The list was and is
  limited to 1,000 items (`bodies`); a body named twice is drawn and written once, as before. The reports, the
  pictures and the files are the same.
- `export` with a clone and its source in `bodies` and one of them named twice was refused as if the clone's Part had
  several bodies ("writes every body of such a clone as the first body of its source"): the repeats of the list were
  counted as bodies. A body named twice is now one body there too.
- The description of `export`'s `quality` lost its opening clause ("A finer preset can cost more than its
  triangles"), to keep `tools/list` within its size budget; what it says of the mesher stays.
- `refresh_volumes` pauses 2 ms between two rounds of questions to the kernel while it answers "not ready" or "busy",
  instead of asking again at once for up to the 30 s it waits; nothing a call returns changes.
- **Incompatible.** A name may not hold a character that reorders or hides text: the bidirectional controls U+061C,
  U+200E, U+200F, U+202A-U+202E and U+2066-U+2069, and the invisible U+00AD, U+200B, U+2060-U+2064, U+206A-U+206F,
  U+FEFF, U+FFF9-U+FFFB, U+E0001 and U+E0020-U+E007F. Until now only control characters were refused, so a label could
  carry a U+202E that turns the text after it around, or a U+200B that shows nothing. Every place that checks a name
  uses one function (`rename::refused_in_name`): the `name` of any tool, `piece_names`, `dimension_name`, the new name
  of `param_set`, `rename`, the names of an import, a sketch and a Part. The refusal says "control characters or
  characters that reorder or hide text"; U+200C and U+200D stay, since Persian, the Indic scripts and emoji need them,
  and so does U+180E, with which Mongolian words are spelt. Names already in a file or in a mesh are not checked and
  open as before, but sending such a name back is refused even when it is the object's own (a `rename` to the same
  name was a no-op). The flags of England, Scotland and Wales (emoji tag sequences) hold U+E0020-U+E007F and are
  refused too, and so are the line and paragraph separators U+2028 and U+2029 and the fillers U+115F, U+1160, U+3164
  and U+FFA0. The schemas say it shortly ("no control/hidden"), within the size budget of `tools/list`; the six names
  of `primitive` are held to the rule without their schemas saying so.
- `undo` returns `undone.arguments` as `null` when the call's arguments were more than 256 KiB of JSON text; the tool
  and the label are still returned, and the call is undone as any other. The undo history kept every call's arguments
  whole, and a message may be 8 MiB, so 16 groups could hold 128 MiB only to show them again; now at most 4 MiB. The
  arguments of a call under that size, which is every ordinary call, are returned as before. The description of
  `undo` says so, in fewer bytes than before.
- In a mesh export of many clones the server's own part takes time nearly with their number, not with its square:
  `laid` found the source of each clone by a search of the nodes before it and now takes it from an index kept as the
  nodes are walked (1,000 clones after 1,000 other bodies asked 1,001,000 questions of the nodes, now 1,001). The node
  found, for every input, is the same. The app's own writer searches the same way and is not changed.
- Every read that asks the kernel through `ask_body` (`topology`, selections, joints, `recognise`, the checks after an
  edit, the mesh formats of `export`) pauses 2 ms between two rounds while the kernel answers "not ready" or "busy",
  as `refresh_volumes` does, instead of asking again at once for up to 30 s. What is answered or refused is the same;
  a wait that reaches the 30 s can end as the error one pause sooner.
- Names that differ only by letter case: no change. The app compares names by their bytes (`h` and `H` are two
  parameters there), the server's refusal of a new case twin is its own guard against a mistyped name (ADR 0021), and
  a pair without a common lowercase (`ss` and `ß`) is held apart by the app as the twins would be; the backlog line
  that called it a gap is corrected.
- A step of `batch` whose tool returns `notes` of its own and a rebuild with `notes` reports both: `notes` is the
  tool's and `rebuild_notes` the rebuild's. With only the rebuild's, the key is `notes`, as before. (No tool returns
  `notes` of its own today.)
- Notes on 0.2.0-dev.20261211.2, after a second review; no tool call answers differently. A clone written beside its
  source was meshed once before that release and still is (the app writes it as its source placed again, so only
  the server asks for it); "every exact body twice" below holds for the other exact bodies. The times given there
  and in the description of `quality` are measurements on one machine (macOS arm64): those below (spheres of radius
  40 and 80 mm at `max`) and those of radius 500 mm are of a whole export, those of radius 160 mm of the kernel's
  call alone. The copy of a kept mesh is made outside the lock, and the tests name which body the kernel meshed and
  for whom.

## 0.2.0-dev.20261211.2 — a mesh export meshes each body once

- A mesh export (`stl`, `3mf`, `glb`, `obj`) had QymCAD's kernel mesh every exact body twice: once for the app's
  writer and once for the server's report and for joining the points faces share. The server now reads the meshes
  the kernel made for the writer, so the longest step of such an export is done once: a sphere of 80,000 triangles at
  `quality: max` took 1.7 s, now 0.9 s; of 160,000 triangles 5.5 s, now 2.8 s. The files are the same byte for byte
  and the reports are equal. A body imported as a mesh was never meshed again and gains nothing.
- Joining the shared points of `obj`, `3mf` and `glb` builds the joined mesh directly, without a JSON value per point
  and per triangle, and no longer searches an edge's triangles once per pair of them.
- `export` says in the description of `quality` what a fine preset can cost. The time is the kernel's: on a curved
  face it grows nearly with the square of the face's triangles and the call cannot be stopped. The server sets no
  limit of its own: the triangle count is known only when the kernel is done.

## 0.2.0-dev.20261211.1 — sketch reading in one arrangement, .svgz

- Reading a sketch lays its closed regions out once per answer instead of once per contour: `sketch_import` and
  `sketch_info` of a drawing of 2048 rectangles took 54 s together, now 0.3 s. The outlines are the same.
- `sketch_import` accepts a compressed drawing named `.svgz` (with `format: svg` or `auto`); it was read only under
  the name `.svg`.
- **Incompatible.** An item of `piece_names` (`split`, `body_boolean`) and `dimension_name` of `sketch_edit` follow
  the rule of `name`: at most 256 characters and no control characters.

## 0.2.0-dev.20261211 — built on QymCAD 0.2

The server is now built on QymCAD v0.2.0-dev.20261211 and drives the app's own 0.2 operations. The tool list is the
same 74 tools, but the same call can give another result in the places listed below (marked **Incompatible**). Files
saved by QymCAD 0.2 and by this server are file format 3 and do not open in QymCAD 0.1.1. Files of QymCAD 0.1.x open
here and are brought to format 3 (see the first section). The server and the QymCAD app must be the same release.

### Files and upgrade of 0.1.x files
- `doc_open` accepts files of QymCAD 0.1.x (file format 2), brings them to format 3 and rebuilds them with the 0.2
  kernel. The result reports a note that says so and, when something has no place in 0.2, a warning naming what was
  left out. Check volumes and bounding boxes against what you expect: a rebuild can differ.
- Opening never writes to the file. `doc_open` reads the file once (a regular file, at most 1 GiB, never waiting on a
  FIFO) and QymCAD opens a private copy of exactly those bytes; the document's path stays the one given. A document
  whose embedded STEP holds external references (see Import) is refused.
- The first `doc_save` over that same file writes format 3 and keeps the original: `<name>.qcad.pre-0.2.bak` holds the
  original 0.1.x bytes (made once, never replaced) and `<name>.qcad.bak` the previous bytes, as on every save over an
  existing file. The `doc_save` result carries a `note` naming the first. Saving to another path leaves the original
  untouched and makes no `.pre-0.2.bak`.
- That first save is refused, with nothing changed, when the file at the path no longer holds the bytes that were
  opened (another program or session wrote it) or when a `.pre-0.2.bak` there already holds a different original: save
  to another path or move the backup away. If the original was moved away, the file is saved without a migration
  backup.
- `doc_save` prepares the document and both backups beside the target before publishing, so a failed save changes no
  backup. If putting the backups back also fails, the error says which backup is left changed and where the previous
  `.bak` is kept. A replacement keeps the target's permissions. A document with no bodies replaces a file that holds
  authored content (bodies, or sketches without bodies) only with `allow_empty: true`.
- Known differences of upgraded files: a datum plane with two nonzero tilts, or a tilted plane on a turned parent, is
  laid the 0.2 way and can stand elsewhere (F-208); the splines of a 0.1.0 file are not read, and the server warns per
  sketch where drawn points stand on no curve and are tied by nothing (F-075); a formula dimension of zero size is left
  out with a warning that says the parameter no longer drives that point.
- The save note about edge anchors lost on open (F-166) is gone: QymCAD 0.2 opens them holding.
- The server remembers the pieces of each `split` (and the cuts of `split_face`) for the session only. A document saved
  with a split suppressed opens without that memory.

### Sketches
- `sketch_info`, and the sketch `sketch_edit` returns, show `expr` only where a formula drives: QymCAD writes the
  dimension of a pattern copy as a number and an edit of it lands on the source, so a copy no longer shows the formula
  the source had when the copy was laid. A reference dimension still shows the formula it keeps.
- A sketch has one id and one name: the id of its timeline node (in `sketch_*`, `doc_info`, `feature_delete`, history
  and `batch.created`). A name given at creation goes to both; renaming either renames both (see Rename, colour and
  measure). `sketch_create` refuses a name with leading or trailing whitespace.
- **Incompatible:** `sketch_create` on a face gives x/y as the face is seen from outside: -Z: +X/-Y, -X: -Y/+Z,
  +Y: -X/+Z (0.1.1: -Z: +Y/+X, -X: +Z/+Y, +Y: +Z/+X; the other faces are as before). Read `sketch_info.world_frame`.
- **Incompatible:** QymCAD 0.2 has no zero distance dimension. A sketch coordinate given as a formula that is 0 is
  refused (pass the number 0 instead), and a later `param_set` or `dimension_set` that takes a formula coordinate to
  zero is refused and rolled back; 0.1.1 accepted both. A formula coordinate that would change sign is refused as
  before.
- A polar `arc` holds its radius formula as the app's radius dimension and its ends on their rays; formula end angles
  are refused, as are formulas in a dimensioned `ellipse_arc` and its `w`/`h`/`turn` edits (QymCAD 0.2 holds no end
  angle of an elliptical arc).
- `dimension_set` resizes text through its `height` key (value, formula or name); QymCAD 0.2 names letter contours by
  text and loop, so the edit matches a fresh build (F-097, F-098).
- `sketch_constrain` tangent that QymCAD judges held already while the curves still cross (a line ending on an arc's
  end, F-041) is refused atomically instead of answered "the constraint already holds". A tangency left out as held is
  measured as the angle between the selected curves; for ellipses and splines the reply says it is not verified.
- `sketch_edit` corner that would add redundant constraints (the new centre on a point standing there, F-090) is
  refused atomically; 0.1.1 set such a point aside by 1 µm. `offset` refuses a `toward` point equally near both sides
  ("offset side is ambiguous"), where QymCAD 0.2 alone would take the left side. An offset circle's distance is the
  app's edge distance between the centres (`edge_distance` in `sketch_info`); 0.1.1 rewrote it to `curve_distance`.
- `sketch_import` lays a drawing on a planar face (`plane: {body, face}`), as the QymCAD 0.2 import does.
- `sketch_project` takes an edge of a body built after the sketch, as the app does, and a body of another Part is
  carried through the Parts' placements. A projection whose source edge is gone stays associated
  (`projection_state: "unknown"`, `driven: true`); 0.1.1 detached it. A projection of a modifier's own edge is refused
  when the modifier is suppressed (its body passes through without that edge).
- **Incompatible:** sketch-pattern step results give the spacing that formulas read and the row's direction. `dx`/`dy`
  keep their sign in `sketch_pattern`, `dimension_set` and its result; a negative literal or formula, at creation or on
  edit, sets the direction against the sketch axis. `count`/`count2` keep the 2..=1000 rule, and a pattern grown past
  1000 copies by `param_set` is refused.
- A change of a sketch pattern's count or step (`param_set`, `dimension_set`, `sketch_pattern` update, also in a
  batch) keeps the operations built on it whole, as 0.1.1 did: QymCAD 0.2 lays the copies again under new contour ids,
  so the server takes each profile up again in the same call and undo step, by pattern instance. An operation that
  held every contour of the pattern holds every contour of the new count; a picked copy follows its instance; a profile
  cut from a grid copy keeps its row and column (a vanished cell is refused). An `extrude` made without `profiles`
  takes the rings a pattern gains or loses.
- An edit after which an operation would lose contours of its profile (an instance a picked copy no longer has, a
  removed curve, an island made construction: F-168; a kept id that now names a region of other copies) or a projection
  would lose the edges it follows (F-140) is refused atomically with what happened and what to do. A document opened
  with such losses is reported, not refused; an edit that does not add to them passes.

### Features
- A tool without `body` works in the active Part only, on its last solid; a sheet is the default only when it is the
  document's only body. A body an import landed in its own Part still counts. At the root of several Parts a tool asks
  for `body`. A mesh never becomes the default of a B-rep tool, and `recognise` takes the last mesh.
- Body arguments also take an output slot, `{"node": n, "slot": k}`, in arrays, `mirror`, `move` and `split`;
  `measure`, `rename` and `appearance` find a piece by its name.
- **Incompatible:** the height of a reversed `extrude` is QymCAD's signed distance everywhere (`dimension_set`, its
  result and `named_dimensions`): `Depth` of a reversed height 4 is -4, and a positive value grows along the sketch
  normal. QymCAD 0.2 has no side flag on a one-sided prism; 0.1.1 showed a positive length. The second length `down`
  is positive at creation (greater than 1e-9 mm); on later edits, direct or by parameter, both lengths are signed: a
  negative height goes to the other side and a negative `down` lifts the body off the sketch plane. A reversed
  `revolve` angle is signed in the same way. A `revolve` axis that leaves the sketch plane is refused. A `revolve`
  about a world axis or `origin` + `dir` makes its own datum axis each time (0.1.1 reused an identical one).
- `sweep` refuses a path that loses edges after an edit, comparing with the last built path (also when the sweep comes
  back from suppression or rollback); a path already short that loses one more edge is refused, and a short path is
  told as a warning.
- `hole`, `shell` and `sweep` store the persistent picks resolved at creation. Rebuilds refuse invalid hole recesses,
  chamfer reference faces and thread profiles. `chamfer_info.reference_face` is a face id string.
- **Incompatible:** hole recesses, diameters and depths below 0.1 mm are refused (0.1.1 took any positive value). A hole
  given by `at` is stored as a shift from the face's centre, the only position a 0.2 face hole has: when a later edit
  grows the face on one side, the hole moves with the face's centre. A hole whose face was given by a description keeps
  the description; moving it where the description matches several faces is refused (pick the face by id). An edit that
  leaves a sketch-point hole site without a bore is refused.
- **Incompatible:** `shell` with `side` outward or centred closes the wall with sharp joins (QymCAD 0.2 has no join
  choice): an open-top 40×30×20 box, 2 mm outward, is 8912 mm³ (0.1.1: 8707.906 with rounded edges and corners).
- **Incompatible:** `primitive` makes one native node that adds to the Part's body, as the app's primitive command does;
  there are no separate Move and union nodes, `body` is the primitive's node, and `feature_delete` of a primitive needs
  no cascade. A primitive apart from the Part's body becomes slot 1 of its node (0.1.1: one body of two pieces).
- **Incompatible:** primitive sizes follow QymCAD 0.2's limits: lengths 0.1..=10000 mm (0.1.1: up to 100000), a torus
  tube under its ring, a cone with equal radii builds (0.1.1 refused it, F-182). A fractional side count reached
  through a parameter is rounded by QymCAD (a typed one is still refused); `rebuild.warnings` names the number the
  formula gives and the side count built. A vertex placement takes any vertex QymCAD builds, the single vertex of a
  circle and of a seam included.
- **Incompatible:** a `datum_point` vertex or a `datum_axis` edge/face must lie on the active Part's body (its last
  solid); a datum on another body of the Part is refused as not available in QymCAD 0.2. `dimension_set` reaches a
  manual `datum_axis`'s point and direction (keys `ox`, `oy`, `oz`, `dx`, `dy`, `dz`, numbers or formulas; a zero
  direction is refused); axes on points, an edge or a face hold no numbers. An edit that takes away the face or edge a
  `datum_axis` follows while the body stays is refused atomically (F-176); one that collapses the two points of an axis
  (F-172) or removes the edge under an axis or a vertex point is refused by QymCAD ("could not be placed",
  "not found") and rolled back.
- **Incompatible:** `plane_offset` tilts by the QymCAD 0.2 rule: Tilt Y turns about the plane's Y axis as Tilt X left
  it (0.1.1: about the original Y), and a child datum is laid on its parent's frame with the parent's Turn. The same
  numbers give another plane when both tilts are nonzero or a tilted child has a turned parent; a 0.1.1 file opens with
  its numbers kept, laid the 0.2 way.
- **Incompatible:** a `circular_array` angle under a full turn is the span of the copies: QymCAD 0.2 spaces them
  angle/(count-1) apart, the last at the angle (3 copies over 90 degrees stand at 0, 45 and 90; 0.1.1: 0, 30, 60).
  Arrays use the Part's axes, `angle` is 1..=360, and a span within 0.001 degrees of 360 is a whole turn
  (angle/count apart). The 1000-copy cap also applies to parameter edits. `dimension_set` edits array
  `dx`/`dy`/`dz`/`count` (`dx2`..`count2`), circular `count`/`angle`, Move `dx`/`dy`/`dz` and split `offset`.
- A repeated numeric `move` stores the sum as a number, as the app's own accumulation does; a formula step keeps
  `(previous) + (step)`. **Incompatible:** `move` of a mesh body is refused ("... is not available in QymCAD 0.2"):
  recognise the mesh first.
- **Incompatible:** `mirror` or `split` with a plane given by a face needs a face of the body it acts on (QymCAD 0.2
  reads the plane face on that body); a face of another body is refused.
- **Incompatible:** `split` pieces are the output slots of the split node, bottom to top along the plane normal; the
  first piece has the node's id, the others `{"node", "slot"}`; a piece's `name` is its piece name. A later edit that
  changes the piece count, or after which the pieces can no longer be told apart, is refused (recreate the split), as
  is a piece coming back from past the rollback marker or from suppression that differs from its last pieces. A plane
  moved honestly through the body keeps its sides. A `split_face` edit that moves the plane out of the body fails with
  QymCAD's own reason ("The plane does not cross any face of the body ...").
- A later edit that changes the number of pieces of a `body_boolean` is refused ("output count changed from 2 to 1 ...
  recreate the boolean").
- **Incompatible:** a negative `draft` angle is refused ("not available in QymCAD 0.2"): `draft` takes 0 < angle <= 60;
  use `flip: true` for the other lean (0.1.1: angle -a equals angle a with flip).
- **Incompatible:** `thicken` of a sheet keeps the sheet and welds the plate onto the Part's solid (alone when the Part
  has none), as the app does; 0.1.1 consumed the sheet and joined only a touching solid. A sheet's thickness is limited
  to 1000 mm (0.1.1: 100000). Draft angle, thicken thickness, push distance and every thread number reach
  `dimension_set` and `named_dimensions`.
- **Incompatible:** `thread` no longer lowers the default fit 0.2 to keep the groove open, and an explicit fit above
  the old relief limit is accepted: QymCAD 0.2 moves the groove radially by the clearance the pitch has no room for
  (`radial_relief`). `fit_reason` says "App default 0.2 mm" or "Explicit fit". A depth formula on a standard thread is
  refused. A custom flank angle runs from 5 degrees (QymCAD's limit) to 2.6 rad (about 149 degrees); runouts and rounding
  radii are checked by QymCAD itself.
- **Incompatible:** `remove_face` of only the bottom of a blind hole heals it into a through hole (0.1.1 refused the
  re-pick).

### Selections and topology ids
- Face, edge and vertex ids are decimal strings of QymCAD's persistent names (0.1.1: small integers); a JSON number is
  refused and only the canonical decimal form is accepted. An id is valid for one body: re-read `topology` after every
  feature, as before.
- Selections refuse explicit ids that are not current faces/edges of the addressed body (with the 0.1.1 message), at
  any depth, and picks QymCAD would not resolve back to the same elements. `"largest"` edges refuses a body with an edge
  QymCAD gives no length.
- A description is stored as a native query that follows the model; `facing`, `kind`, `along` and edge
  `extreme`/`largest` are frozen to picks when made. Results report `selection_storage`. `concave`/`convex` use the
  app's smooth-junction limit (about 1.5 degrees).
- `facing` selects planar faces only, as 0.1.1 did in effect: QymCAD 0.2 judges a face by its mean mesh normal, so a
  rounded rim or a full cylinder or torus could otherwise land in `+z`.
- `topology` face areas come from the display mesh (a cylinder side reads 0.085% low).

### Assemblies and joints
- Anchor `body` takes a body id, `{node, slot}` or a name; anchor faces and edges are decimal strings. A described
  anchor is stored as the pick it resolved to; a consumed body id is refused.
- **Incompatible:** a Part name a sibling Part already shows is refused (the app's rename door); `part_copy` and
  `part_instance` also refuse a name that reads as an id. `joint_create` with `name` and `rename` of a joint are
  refused: QymCAD 0.2 names a joint by its kind and number ("Slider 1").
- **Incompatible:** `joint_create` grounds A's Part when nothing is grounded and no longer requires a grounded A or a
  free B, as the app does. Grounding a jointed Part (or any edit) after which the solve cannot hold a joint is refused
  as a conflict. An edit, rollback or suppression that takes away the face a joint, mate or relation stands on is
  refused atomically.
- An angle drive or limit formula outside (-180, 180] is refused at `joint_create` and at any later call that takes it
  out (F-158). `joint_set` and `joint_limits` refuse joint kinds the server does not make (Cylindrical and the like,
  from the app).
- A Slider held as built travels along the promised axis in the frame QymCAD measures it in (B's connector; its normal
  is reversed when that gives the promised sense), or is refused before writing.
- **Incompatible:** a number past a joint limit is refused with the app's words (0.1.1 clamped it). A formula past a
  limit, or a limit narrowed under a drive, is held at the limit and reported as `clamped`; a bound past the current
  travel moves the Part to it (`at_limit`). Crossed limits are refused with the app's words. `joint_limits` with
  `null` takes the bound off with its formula; `dormant_limit_formulas` is always `{}`. Replacing both bounds writes the
  one that keeps the range valid first, so `[0, 300]` to `{min: 400, max: 500}` and back pass.
- Deleting a joint or a Part takes the joint's connectors and formulas (`native_leftovers` is empty). `joint_delete`,
  and `part_delete` of a joint's end, write the poses the solve reached for the remaining Parts in the same call (one
  undo step), so a door driven to -90 degrees stays turned. `joint_set` with `release` likewise keeps every Part where
  the solve left it. `signed_world_axis` is the axis the solve measures the slot along, with the joint's side.
- `part_delete` refuses the root, a nested Part and a Part other Parts build on (a clone's source: delete the clones
  first), and names them.
- **Incompatible:** `part_select` is not an undo step and is not saved (QymCAD 0.2 keeps the Part worked in in the
  session); undo and redo return to the Part worked in at that step. `datum_point` with the root selected is refused
  (part_select a Part first).
- **Incompatible:** `part_copy` without `translation_mm` stands beside its source, as the app pastes; it keeps body
  names and hidden flags, and refuses a source whose rollback marker puts operations aside (QymCAD 0.2 copies without
  the marker). `part_instance` accepts a multi-body source (its clone repeats every body) and stands beside it too.
- `part_place` refuses a Part a pattern of components lays and any placement the solve does not reach. It warns when
  other Parts hold projections from the placed Part: they keep their place until it rebuilds (F-109).

### Import
- `import` (STEP, IGES), `import_mesh` (STL, OBJ, PLY, glTF/GLB, 3MF, AMF) and `recognise` (exact, polyhedron) run on
  QymCAD 0.2's import door and its mesh recognition. The file and the side files a mesh reads are embedded; a saved
  document reopens without them. Recognition values are `dimension_set` keys `tol`, `sharp`, `simplify`.
- A file is opened without following a link and without waiting on a FIFO; a symbolic link, a non-regular file and a
  file over 64 MiB (STEP/IGES) or 16 MiB (mesh) are refused. A mesh is also limited to 200,000 triangles and a 3MF
  entry to 64 MiB; a 3MF whose nested components copy vertices no triangle uses (past three a triangle) is refused.
- `import_mesh` reads beside an OBJ only `.mtl` files and beside a glTF only `.bin` buffers, one copy per name, and
  lists them in `side_files`. `import` and `import_mesh` pass on QymCAD's warning of products it did not read.
- **Incompatible:** `import` lands every solid of the file, as QymCAD 0.2 does; `solids` naming a subset is refused.
  Several solids land as parts with the file's own names, numbered ("Part 1 1", "Part 1 2"; 0.1.1: the file stem),
  under a group that takes the given name.
- `import` refuses a STEP holding external references (APPLIED_DOCUMENT_REFERENCE,
  PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS): QymCAD 0.2's reader would open the files they name itself, past the
  path check. `doc_open` refuses a document whose embedded STEP holds them.

### Export and render
- **Incompatible:** `export` (without a `bodies` list) and `render` refuse while any current body is hidden, unless
  `visible_only` is true (0.1.1 included hidden bodies); a hidden body named in `bodies` is refused even then.
  `render` also judges a body shown by the app's scene rule (its own tick, its Part and the Parts above it): a body of
  a hidden Part is refused by default and skipped with `visible_only`; the caption lists only bodies the scene drew.
- `export` with a `bodies` list that is not the whole shown set writes just those bodies (for example one piece of a
  `split`): the other shown bodies are hidden for the write and shown again afterwards, on success or failure. The
  document, its undo history and every body's visibility are as before.
- `export` joins each body's copies of one point again in OBJ, 3MF and GLB, as 0.1.1 did (F-093): QymCAD 0.2 writes
  every point once per face beside it, which slicers read as open edges (a hook: 1330 open edges, 23 parts; now
  manifold, one part). Two triangles are paired on an edge only when they run it in opposite ways, so a flipped
  triangle of a mesh body stays apart, and edges the input mesh already shares are kept. Names, colours, the Part tree,
  placements and units stay as QymCAD writes them; STL is unchanged. An export the server cannot lay exactly as
  QymCAD did is refused and nothing is published. `export.bytes` is the size of the published file.
- `export` lists shown bodies a STEP file leaves out (`left_out`) and marks bodies a mesh file takes from their display
  mesh (`written_from_display_mesh`).
- In STEP/3MF/GLB `color_rgb` is the Part colour override the file holds (`null` and `color_source: "none"` without
  one); in STL/OBJ it is the document display colour. A one-body clone written beside its source is reported with the
  colour the file holds (the source's; also its name in 3MF) and a warning of what it lost.
- **Incompatible:** `export` refuses a file holding a clone of a several-body Part together with its source: QymCAD 0.2
  writes every body of such a clone as the source's first body, in every mesh format and in STEP. Make the copy with
  `part_copy` or export the clone apart (`bodies`).
- `render` draws with QymCAD 0.2's own CPU renderer (the app's scene, camera, light, edges and Part colours, the light
  palette's 3D-view background); the PNG is 8-bit RGBA. Views, sizes and the caption are as before, except that the
  `bottom` view shows -X to the right and +Y up (QymCAD's bottom view; the old caption said +X right, -Y up), and the
  caption no longer prints `-0`.

### Surfaces and sheets
- `face_copy`, `offset_surface`, `surface_replace`, `stitch`, `trim`, `patch` and `split_face` run on the native 0.2
  operations, with the 0.1.1 checks (F-187, F-188, F-189, F-198, F-199, F-200) and messages. A feature name that reads
  as an id is refused for every feature. `trim` with only `keep` changed no longer needs its cutter alive.
- **Incompatible:** suppressing a face copy that a later `stitch` consumed leaves the stitch unbuilt and the other
  copies show again as sheets (0.1.1 kept them hidden under the unbuilt stitch).
- **Incompatible:** a `patch` sheet's `area_mm2` is the app's display mesh area: a disc r 10 reports 312.99 mm² (0.1.1:
  314.16). A tangent patch over a 36 × 26 rim reports 948.83 mm².
- Edits are refused when they turn a result false: a stitch that becomes a solid enclosing another volume (F-198), the
  base of a boolean turned a sheet (F-205), a thicken welded into a solid that adds no material or leaves separate
  solids, a recognised mesh no longer solid, a `face_copy`, `offset_surface`, `surface_replace` or `patch` that keeps
  fewer of its stored faces or edges, a patch whose edges no longer close, a split whose cuts are forgotten after a
  suppress or rollback (F-188). A profile operation on a sheet passes when it changes the sheet (a hole cut in a
  surface) and is refused when it reports success with the sheet unchanged. `doc_open` reports a false stitch as a
  warning. A fault a document already holds is matched by its finding, not its text: changed counts are not a new
  fault. `dimension_set` on a thicken reads the source's own kind (a profile cut through a sheet leaves a sheet).
- `recognise` is no longer refused for another node's old error. The chamfer refusal on a sheet cites F-197.

### Rename, colour and measure
- **Incompatible:** `rename` of a sketch renames its timeline node, and of a sketch's node renames the sketch (one name,
  as the app's rename does); 0.1.1 kept them apart. A typed name is shown as typed, never looked up as a localisation
  key, and an automatic body name's `previous_name` is the shown name ("Body 1"). Joints cannot be renamed and are
  refused. `rename {feature: name}` looks the name up among timeline nodes only (a body's label no longer stands for its
  feature); `rename.duplicates` lists a piece by its full address.
- **Incompatible:** colour belongs to a Part in QymCAD 0.2. `appearance` colour applies to every body of the body's
  Part; `lineage_root` is the Part id and `scope.color` is `"part"` (0.1.1: per lineage root body). `color_source` says
  `manual` for a Part colour.
- **Incompatible:** `measure` uses QymCAD 0.2's ruler: every pair of points, lines, circles, planes and cylinders has a
  value (0.1.1 refused circle-plane, line-circle and similar pairs); circle pairs read the gap of the rims
  (`circle_rims`) and cylinder pairs the gap of the walls (`cylinder_walls`), never negative (0.1.1: centre distance
  and signed axis clearance).

### History, batch and undo
- `history_rollback`, `feature_suppress` and `feature_reorder` use QymCAD 0.2's native rollback bar, switch and
  reorder; `feature_delete` and `batch` keep their contracts (one undo step, whole-batch rollback).
- **Incompatible:** `history_rollback` moves the rollback marker of the active Part (QymCAD 0.2 keeps one per Part); the
  reply and `doc_info.rollback` name it in `part{id,name}`, and its counts are of that Part. A marker after a sketch or
  datum is refused with the nearest allowed positions: sketches and datums are outside the 0.2 history and always
  built, so `position:"start"` keeps them active. A node made under the marker goes in at it, sketches and datums
  included, so the timeline order differs from 0.1.1.
- **Incompatible:** body names and visibility survive a rollback and a suppression: `lost_body_metadata` is always
  `[]` (0.1.1 listed them and restored native defaults).
- **Incompatible:** `feature_suppress` and `feature_reorder` accept multi-output features (0.1.1 refused them): the
  switch passes the source through and gives every piece back. Suppressing a body a datum point or axis stands on is
  still refused (F-169), and `feature_delete` counts such datums as dependents. A new feature over a switched-off body
  is refused (F-185) instead of coming out empty. Suppressing a modifier whose own edges a sketch projects is refused.
- **Incompatible:** `feature_delete` refuses while a surviving parameter or formula reads a named dimension of a
  feature it would delete ("named dimension `x` is used by parameter `y`; change those first"): QymCAD 0.2 takes the
  names off with the feature. 0.1.1 deleted and kept the stale name.
- A call that changes nothing adds no undo step. A call that would push the app's native history past its limit
  (a very long batch, for example) is refused before it changes anything; split it or save and reopen the document.

### Reports and checks
- `doc_info` describes its boxes as QymCAD 0.2 gives them: `bbox` (`bbox_local`) is the kernel's exact B-rep box (a
  mesh body or one the kernel did not measure falls back to its display mesh bounds), `bbox_world` and `area_mm2` come
  from the display mesh, so `bbox_world` may slightly under-bound curves. The placement fields appear once there are
  several Parts or a placed Part.
- The sealed internal void warning is back (`doc_info`, `export`, `undo`), read from QymCAD's shell and solid counts.

### Security limits
- **Incompatible.** A message on stdin is at most 8 MiB: a longer line is dropped and answered with an invalid-request
  error naming the limit, and the server goes on. A line not in UTF-8 is answered with a parse error; it used to stop
  the server.
- **Incompatible.** `sketch_import` of an SVG: a compressed drawing is decompressed by the server within 16 MiB; a
  drawing whose entities refer to other entities, are referred to more than 1024 times or could expand past 1 MiB is
  refused, and so is one with more than 64 CDATA sections or 2 000 000 tags; an `image` or `feImage` that names a
  file (anything but a `data:` URL) is refused, since the app's reader would read that file itself. A drawing behind a
  symbolic link is refused.
- **Incompatible.** `import_mesh`: the 200 000 triangles count every piece read together, an AMF object placed several
  times once per placement; a side file named several times counts toward the 16 MiB each time.
- **Incompatible.** `doc_open` refuses a document that unpacks one entry past 256 MiB, past 2 GiB in all, or that has
  more than 65 536 entries.
- **Incompatible.** List arguments of the sketch and feature tools (entities, curve and contour ids, polyline and
  spline points, `profiles_at`, loft `sections`, stitch `parts`) hold at most 1000 items, sketch text at most 4096
  characters, a selection at most 10 000 ids and parts in all; a `name` a tool creates or sets has at most 256
  characters and no control characters. The limits are in the argument descriptions.
- **Incompatible.** `sketch_import` of an SVG reads the drawing once without building a tree and refuses what it
  cannot read as XML, an element with more than 256 attributes, more than 256 namespace declarations in the whole drawing,
  more than 2 000 000 `<` or `=`, an entity holding `<`, a parameter entity, more than 256 entities, any drawing
  embedded as an image (`data:image/svg+xml`, or `text/plain`), an `image` or `feImage` naming anything but a `data:`
  URL, an element by `#id` included, a `data:` header longer than 256 bytes, and elements nested more than 1024
  levels below the outermost.
- **Incompatible.** `import_mesh` refuses a mesh whose reader counts more than 20 000 placements (AMF: one per
  constellation and per instance; 3MF: one per build item, per object or component baked and per named part, so two
  per plain build item; glTF: one per node visit), and a 3MF or zipped AMF whose zip directory holds or declares more
  than 65 536 entries.
- **Incompatible.** `doc_open` counts the records of the zip directory before reading it, by their signatures in the
  bytes: more than 65 536 are refused, also when they repeat one name, and so is a ZIP64 end record declaring more.
- A message of exactly 8 MiB followed by CRLF is read, as with LF; the line held never passes 8 MiB.
- The name rule holds for names a tool creates or sets: `param_delete`, and `param_set` of an existing parameter
  (its name compared trimmed), take any name the document holds. `hole.points`, `import.solids`, `export`/`render` `bodies`, `piece_names`,
  `sketch_constrain.refs` and `topology` `face_kind`/`edge_kind` hold at most 1000 items.
- A call log is always a new file: a file already at its path is not appended to. The version note does not read an
  app executable through a symbolic link.
- The call-log directory is created with mode 0700 (the default directory is made so on every start) and each log
  file with mode 0600, never through a symbolic link.
- The version note reads the installed app's `Info.plist` and executable only as regular files under a size limit,
  and only an executable named by one plain path component.
- The `O_NOFOLLOW` and `O_NONBLOCK` values of the import reads are those of each platform (Linux on x86_64 and
  aarch64 differ); a platform not listed does not build.
- `docs/SECURITY.md` now says what export replaces, where it stages, that `.bak` keeps one generation, what a killed
  process leaves beside a target, and the limits that remain (QymCAD issue #422, no time limit on STEP and IGES, no
  cancellation).

### Build
- QymCAD 0.2 is built on its own fork of OpenCASCADE 8.0.1 (0.1.1: Homebrew 7.9.3); build it once with
  `scripts/build-occt.sh` (about 25 minutes), then the server with Rust 1.89 or newer. The QymCAD crates are pinned by
  tag v0.2.0-dev.20261211.
- `docs/FINDINGS.md` is rewritten for QymCAD 0.2: every entry has a status on v0.2.0-dev.20261211 (fixed, live and
  guarded, live and not guarded, property, not applicable, not rechecked), F-207 to F-223 are new, and a table of all
  statuses closes the file.

## 0.1.1-dev.20261026.22 — bbox_world of a turned Part

### Fixed
- `bbox_world` of a body in a turned Part (doc_info, tool results; `render` fits its frame to it) bounds the body's own mesh carried by the Part's placement. It was the box of the eight turned corners of the local box, which over-bounds a turned curved body: a cylinder R10 turned by 60 degrees reported x 4.34..31.66 instead of 8..28 (found checking a GUI file with a component pattern, FINDINGS F-204). Unturned Parts and `bbox_local` are unchanged.

## 0.1.1-dev.20261026.21 — targeted parameter rebuild, smaller tools/list

### Changed
- `body_boolean` with a sheet as A is still refused; the message now names what QymCAD does with it (GUI check: union fails, intersect is refused, cut gives an empty body or drops B; FINDINGS F-200).
- `param_set` rebuilds only what the changed names reach (ADR 0064): an edit of a parameter nothing reads took as long as a whole-history rebuild (134 ms → 11 ms on a 31-node plate). Datums read off a body or off other datums (two-point, edge and face axes, vertex points, face-offset and offset planes) and a revolve about a datum axis follow their source, which the app's own dependency list omits (F-202), also when the source is reached through a projection, a sketch-placed hole or a suppressed modifier; `dimension_set` follows the same rule.
- `tools/list` is 7.3 KB smaller (219 540 → 212 228 bytes): tool schemas drop the generator's `format` annotations on numbers, `"default": null`, and an `anyOf` of plain scalars becomes one `type` list (`ObjRef` is `["integer","string"]`, `Num` is `["number","string"]`). Arguments are decoded and validated as before; `docs/TOOLS.md` regenerated.
- `batch` no longer measures the bodies after every step: a step's body report is dropped unless `verbose` is set, and the exact bounding box and area came from a fresh 0.005 mm tessellation each time (review item E2.5; a quarter of a 50-step batch on an 8-body assembly). The final report, a verbose step's result and every call after the batch measure as before.

## 0.1.1-dev.20261026.20 — surfaces: sheet bodies and six surface tools (P20–P24, P27)

### Added
- `face_copy` and `offset_surface` (ADR 0060, P20 and P27): the app's Copy faces and Offset surface. Faces of a body (solid or sheet) become a NEW sheet body beside the source, which is not consumed; several faces make one sheet. `offset_surface` takes `distance` (number or formula, stored as the feature dimension `dist`, so `dimension_set` edits it; the app's range -10000..10000 is held on creation and on every evaluated edit, 0 is a copy in place, outward of a solid is positive). `feature` re-picks the faces of an existing node. A sheet is never the default body of other tools: pass its id as `body`.
- `surface_replace` and `stitch` (ADR 0061, P21 and P23): the app's Replace face and Stitch. `surface_replace` drops faces of a solid (`body`, `faces`) and puts a sheet (`surface`) in their place; the app's own pre-check `sheet_closes` refuses a sheet that does not close the opening before any node is laid, naming the free edges. The solid and the sheet are consumed and the result is a new solid that takes later features. `stitch` joins two or more sheets (`parts`, order kept, the first is the lineage) into one body and consumes them: a SOLID when the sheets close a shell, otherwise a sheet; sheets that share no edge fail natively. `tolerance` (number or formula, stored as the feature dimension `tol`, the app's range 1e-6..10 held on creation and on every evaluated edit, default 0.01). A tolerance wider than the gap between two sheets builds a green "solid" that encloses nothing in QymCAD; the server refuses it (F-198). `feature` re-picks (faces and/or sheet; the parts).
- `trim` (ADR 0062, P24): the app's Trim. A sheet (`body`) is cut by a solid or a sheet (`tool`, same Part, not consumed) and the piece nearest to `keep` stays as a NEW sheet; `keep` is [x, y, z] in the Part's own frame, like topology coordinates (the app stores it in that frame too for a Part tool; no defect found). The sheet is consumed; the trimmed sheet follows edits of its base. A tool that cuts nothing fails natively and the edit is rolled back. `feature` re-picks `body` (which needs its own `keep`), `tool` and/or `keep`.
- `patch` (ADR 0063, P22): the app's Patch. A surface is spanned over boundary edges of a body (`edges`, a solid or a sheet; `mode` flat or tangent) and becomes a NEW one-face sheet; the source is not consumed. The app's own pre-check `patch_boundary` is reimplemented: the edges must be one closed chain meeting end to end, or one ring (a hole rim), else refused with the app's words before any node is laid. Edges are stored as picks. The outer rim of a shelled opening is the lid, `thicken` of the sheet closes it; the inner rim is a smaller patch; the tool does not guess which is meant. Edges that make more than one boundary (both rims, a face outline with the ring of its hole) are refused, since QymCAD builds the surface over one of them and drops the rest without a word (F-199). `feature` re-picks `edges` and/or `mode`.
- Sheet bodies (ADR 0059): `doc_info`, rebuild/tool results, `export` per-body entries and the assembly `local_metrics` report `sheet` and `area_mm2` (the sum of the face areas of the exact 0.005 mm mesh, the same whatever the document's quality) for every body. A sheet is an open surface: `volume_mm3` is 0 and `export` leaves out `mesh_volume_mm3` for it and says so in a per-body `note`.
- `thicken` of a sheet takes either sign (the app's command does; positive along the face normal, negative against it; only 0 and a value past 100000 are refused). Solids keep F-150 (positive only). `dimension_set` and parameter edits follow the same rule for a sheet's Thicken node.

### Fixed
- `surface_replace` with `feature` and only `surface` returned `selected_faces: []` while the node still holds its faces; it returns the stored face ids now.
- `export` reported `area_mm2` 0 for an imported mesh body that has no cached faces (a file saved without `faces/`) while `doc_info` gave its triangle area; both give the triangle area now. A freshly imported mesh body was already right.
- A sheet no longer raises the false warning "result body has N shells and 0 solids; may contain a sealed internal void" on rebuild and on `doc_open` (a void needs a solid; real solids still warn).
- A tool that takes no body defaults to the part's last solid and skips sheets, as the app does (`extrude`/`revolve`/`sweep` with `op add` and no target, `fillet`, `hole`, `topology`, `sketch_project` and the others); a sheet is the default only when it is the only body of the document (a part holding nothing else). `extrude op:add` after a loft sheet used to fail with "Boolean" and roll back.

### Changed
- A sheet is refused as the object of `hole` (face and sketch placement), `draft`, `remove_face`, `split`, `split_face`, `mirror` and as body A of `body_boolean`, with the document unchanged; the re-pick (`feature`) of `draft`, `remove_face` and `shell` on a sheet is refused too. The app's GUI takes a sheet as the object of none of them (GUI check 2026-11-16, F-200): a sheet's face works only as the plane of `split`, `split_face` and `mirror` (still allowed), and a sheet as B of `body_boolean` stays the kernel's own refusal. Arrays, `move`, `thicken`, `stitch`, `trim` and the surface tools take a sheet as before. `split_face` already refused a sheet; its message now has the same form as the others.
- `thicken` of a sheet: no change of sign (the app and the server pass the value to the kernel unchanged, and the side is the sheet's own face normal, which for a loft follows the order of its sections: a tube lofted top section first thickens inward for +t, F-201). The tool text now says so and that one picked face offsets the whole sheet. ADR 0059 gains a "GUI" column.
- Tool texts (sheets): `render` says a sheet seen from behind is not drawn; `thicken` says a sheet is consumed and joined to its part; `patch` says the thickened sheet is consumed; `stitch` keeps the reason for its tolerance refusal; `export` mentions the per-body `note` of a sheet; the `name` argument of the six surface tools says it can stand for the id and that numeric names are refused. The `name` docs of the older tools and the `export` text are shorter, so `tools/list` stays inside its budget (about 400 bytes under it, `BUDGET_BYTES` unchanged).
- The `stitch` check against a collapsed solid (F-198) compares the kernel volume with the exact reporting mesh and an allowance of `area * deflection` plus 0.1 %, not with the display mesh by a flat 5 %: real thin curved solids (a lens 11 % short at Draft) are no longer refused; a wide tolerance that collapses a gap still is. The refusal names both volumes.
- Descriptions of `face_copy`, `offset_surface`, `surface_replace`, `stitch` and `thicken` are shorter (the `tools/list` budget is unchanged and `trim` needed room); no behaviour changed.
- The shared `Num` schema description, the "name for the new feature" docs and the "ids are stale" suffix of the feature tools are shorter, with the same meaning (the `tools/list` budget is unchanged and `patch` needed room).
- `shell` and `chamfer` on a sheet are refused, as in the app's GUI, which offers neither on a sheet (checked in the app; through the core API they give a cut-back sheet, F-196, or skip boundary edges silently, F-197). The other tools were probed on a loft sheet (body_boolean, move, mirror, arrays, hole, draft, remove_face, fillet, push_face, thicken): the table is in ADR 0059.

## 0.1.1-dev.20261026.19 — rest of the external review (B1, M4, M8, C6)

### Fixed
- A re-pick (`fillet`, `chamfer`, ... with `feature`) and a reused `move` no longer count as creating their node: `batch` reported it under `created`, and the undo label could come from it. Only an id the core allocated during the call is a created node (review item M4).

### Changed
- The call log has a total cap: after the 30-day and 200-file rules, startup removes the oldest logs until all of them, a full new one included, fit in 1 GiB (review item M8; before, up to 12.5 GiB).
- Engine vector helpers live in one module (`vec3`): `topology` and `render` each had a private `norm` with different meanings (length vs unit vector), now `length` and `normalize` (review item C6).
- Integration tests are one binary per crate (`crates/*/tests/it/`, review item B1): a clean test build takes 138 s instead of 173 s and 3.6 GB of target instead of 10 GB, rebuilding the tests after an engine edit 11 s instead of 24 s, the test run 398 s instead of 524 s; the tests are unchanged.

## 0.1.1-dev.20261026.18 — review fixes (ADR 0058)

### Fixed
- A panic inside a tool no longer kills the server (ADR 0058): the call is rolled back, returns an error with the panic message, and the server goes into recovery mode until restart (only `doc_info`, `export`, `render` and `doc_save` to a new path are allowed; the file the document had at the panic stays protected after a recovery save). `batch` rolls back every step on a panic. A panic in a tool without a snapshot (`topology`, `select`, `measure`, `undo`, `doc_save`) says the document may be partly changed.
- `doc_open` no longer re-parses the whole document for the QymCAD 0.1.0 spline check when the file has no spline records (ron scans the rest of the input on every skipped number, F-195): seconds to milliseconds on a large file.
- `remove_face` re-pick refuses, with the document unchanged, when the core cannot build the new face set, like every other re-pick (it used to commit the failed node).

### Changed
- Re-pick (`fillet`, `chamfer`, `shell`, `push_face`, `draft`, `thicken`, `remove_face` with `feature`) copies and rebuilds only the re-picked node and what depends on it, like `dimension_set`, instead of every body of the history (a fillet re-pick among 13 unrelated bodies: 23 to 17 ms, `bench_repick`). `hole` by sketch and the inner copies of `batch` steps are unchanged.
- The list of modelling tools is written once (`MODELLING_TOOLS`): it sets each tool's history boundary and the `batch` allowlist, and the `batch` description and its `steps[].tool` schema are generated from it (a test checks every listed name is registered). The `batch` description no longer repeats the list or the undo internals.
- Tool descriptions lose the review-log material: F-xxx numbers, history, "under this pin", undo internals, rare core refusals and repeated notes; units, directions, required/exclusive arguments, limits and what is returned stay. `tools/list` is 3% smaller again (216403 to 209135 bytes) and the budget test follows.
- Selection arguments carry a one-line digest again (`SEL_BRIEF`, at most 300 characters: ids, `facing`, `along`, `edges_of`, `largest`, then "Full grammar: tool `select`") in `fillet`, `chamfer`, `hole`, `shell`, `push_face`, `draft` and `thicken` (a required field's own doc comment had replaced the pointer there), and a selector parse error ends with the same digest. The full grammar is still sent once.
- `tools/list` is 8% smaller (237914 to 215853 bytes): the selection grammar is sent once, in the `select` description, and every other selection argument carries a one-line pointer to it (it was embedded nine times); the `Num`, `ObjRef`, `PlaneArg` and `SplitPlaneArg` doc comments are one or two lines. A test caps the size and checks the grammar appears once.
- `initialize` instructions open with the purpose, the QymCAD version note and the atomicity rule, and the call-log path follows them: clients cut long instructions and used to drop exactly these closing lines.
- The call log record (a copy of the arguments and of every image) is built only when logging is on.
- `scripts/check.sh` runs every test binary even after one fails (`--no-fail-fast`), so one red test no longer hides the rest.
- `import_mesh`: `format` (`auto`, `stl`, `obj`, `ply`, `gltf`, `glb`, `3mf`, `amf`) and `unit` (`mm`, `cm`, `m`, `in`, `ft`) are enums in the schema, so the model sees the allowed values; the wire values are unchanged. An unknown value is now refused as `bad arguments: unknown variant ..., expected one of ...` instead of `unknown mesh format/unit`.
- AGENTS.md: parameter names are case-sensitive (the old lowercase rule predates ADR 0021).
- Re-pick tools (`fillet`, `chamfer`, `shell`, `push_face`, `draft`, `thicken`, `remove_face` with `feature`) reuse the bodies measured by their own rebuild instead of measuring them again for the answer (documents with joints, mates or relations still measure again, because accepting the edit solves the mechanism once more).
- `export`, `render` and `feature_delete` read the document warnings and the timeline directly (`Session::warnings`, `Session::timeline`) instead of a full `doc_info` snapshot, which measured every body (tessellation) for one field.
- A rebuild no longer measures the bodies twice: the internal pass used to build the body report only to have it replaced right after, and only the ids were needed for the ambiguous-face warnings.
- `export` takes the current body ids straight from the recipe instead of building the whole body report (a tessellation per body) just to read the ids; output unchanged.

## 0.1.1-dev.20261026.17 — split faces (ADR 0057)

### Added
- `split_face`: the app's Split faces command — cut every face a plane crosses and keep the body in one piece (nothing removed, volume unchanged; not `split`). The plane is a base plane, a datum plane or one planar face, `offset` a number or a formula (stays on the node, `dimension_set` key `offset`), `name` optional; atomic, batch-allowed, one undo step. Returns `feature` (also the body's id), `body`, `name`, `offset`, `faces` {before, after}, `added_faces` and the rebuild. Base planes and offsets are in the local frame of the body's Part (F-194).

### Changed
- Refused at creation and on every rebuild of the node (`param_set`, `dimension_set`, edits upstream, reorder), with the document unchanged, because the app builds them green and wrong: a split that gains no face, near a face or through a torus's axis (F-187); an edit that changes which faces the node cuts, so the ids of the pieces move (F-188); repeated face ids, which a split that crosses an earlier one or a third parallel one causes (F-189); a plane taken from a face that has gone (F-190); a curved face as the plane (F-191).
- The pieces a split cut are remembered while the node is suppressed, past the rollback bar, and when a file is opened, so a suppress / edit / unsuppress, a rollback / edit / roll-forward and the first edit after `doc_open` are judged like a direct edit (F-188); only the faces the node cut are compared and a cut that moves with its plane (a plane taken from a face of a body that grows) is the same cut.
- `doc_open` judges every Split faces node by its stored geometry (F-187, F-189, F-190): a warning in the reply and in `doc_info` names the node and the way out (feature_suppress or feature_delete it). Repeated face ids on a Split faces body say the same in `topology` and selections.
- The limit of parallel splits is stated honestly (a body takes two or so in a row, F-189) and the refusal names `split`; a plane that no longer meets the body after an edit gets a hint, a face plane's offset direction (outward normal) is said, a clone is refused as a clone first, a sheet body is refused, the text of a refused creation no longer names the rolled-back node, the `plane` argument names its forms, and `feature_suppress` of a Split faces node notes that consumers take the whole face.
- F-188 now asks whether each cut id stays on its side of the plane and clearly nearest to its own old piece, instead of overlapping boxes: a filleted block resized from 30 to 60 mm, or a body moved by a parameter, keeps its ids. A Split faces node or a split saved suppressed or past the rollback bar is measured when the file is opened (built on a copy of the document), so bringing it back without an edit is accepted and bringing it back after an edit that moves the cut is refused; the identities of the pieces of `split` (F-100) are remembered the same way, which closes `history_rollback` to before the split, edit, roll forward. Refusal texts after a rolled-back edit say the edit was not applied; a batch does not name a node it made and rolled back; the `doc_open` warning is one sentence.
- Recorded as accepted behaviour and described in the tool: suppressing the node gives its consumers the whole face (F-192); a fillet on one piece of an edge rounds the whole edge (F-193).
- Internal: `Session::resolve_op_plane` is the one resolver of a plane reference for `split` and `split_face` (the text for a curved plane face changed); `k0_probes` gained probe 14c.

## 0.1.1-dev.20261026.16 — primitives (ADR 0056)

### Added
- `primitive`: the app's Box, Cylinder, Sphere, Cone, Torus and Prism commands as one tool with `kind` — sizes as numbers or formulas (the keys `dx dy dz`, `r h`, `r1 r2 h`, `major minor`, `r h n` are what `dimension_set` takes), `place` at a datum point or a vertex (pure translation, no association), the result united with the Part's body as the app does; atomic, batch-allowed, one undo step. Returns the primitive's node (`feature`), the Part's `body`, evaluated `sizes` and the union.

### Changed
- The app's field limits hold for primitives at creation and on every later edit (`dimension_set`, `param_set`, formulas), because the core builds a thin primitive silently wrong (F-180) and rounds a prism's `n` silently (F-181); a cone with equal radii is refused with a clear text (F-182). `param_set` and `dimension_set` judge the sizes and `n` after propagation (on the settled scope, named reference dimensions included) and before the rebuild (a million-sided prism is refused before it is built); the fields' 1e-9 tolerance applies; the torus tube's bound is `max(major - 0.001, 0.1)`. A file made in the app that is outside the fields opens with a warning; only that size stays tolerated while unchanged (per size, kept by undo and carried by `part_copy`).
- A primitive over a suppressed body (or one cascaded out by a suppressed input) is refused (F-185); another unbuilt prior (a mesh piece) is left to the app's own error; `place.point` beyond the rollback bar is refused, and `place.vertex` is refused unless some reachable edge ends at the point (a smooth edge's end at a sharp neighbour's end passes); `body` is the primitive, its placement Move or the union (documented).
- Findings recorded as accepted behaviour: suppressing a united primitive hides the Part's body (F-183); with several bodies in a Part a primitive is united with the last one (F-184).
- Internal: `Session::open_datum_faults` became `open_node_faults` (datum nodes faulty at opening); primitives have `open_primitive_faults` per size. Both are in the undo snapshot.

## 0.1.1-dev.20261026.15 — datum points and axes, construction toggle (ADR 0055)

### Added
- `datum_point`: the app's Datum point command — by coordinates `at` (numbers or formulas on x, y, z, within ±1e7 on every edit) or at a vertex of a current body of the active Part (`vertex {edge, end, body?}`, follows the vertex); batch and one-step undo.
- `datum_axis`: the app's Datum axis command — along a straight non-seam non-smooth `edge`, along a cylinder or cone `face`, through two datum `points` (follows them), or by hand `origin` + `dir` (numbers only, F-170). `revolve` and `circular_array` take it as `{"datum": id}` (the axis must belong to the active Part); an axis made here is never reused by a feature that gives `origin` + `dir`.
- `sketch_edit` op `construction`: the app's construction toggle on existing curves (`entities`, `to` required; one state for the whole set as in the app); returns `construction: [{id, construction}]`.
- `doc_info` lists `datums` (points, axes with resolved origin, unit direction and `owner_part` in a multi-Part document, datum node errors) when the document has any.

### Changed
- A name given to a datum node (`plane_offset`, `datum_point`, `datum_axis`) or set with `rename` is written to the datum's pool record as well, which is the name the app's tree shows (F-171).

### Fixed (protective refusals of silent native results, FINDINGS F-168–F-177)
- A sketch edit (construction toggle, `sketch_remove`, the `sketch_edit` ops, `sketch_add`, `sketch_constrain`) is refused when a built feature with several profiles would lose a closed one that no surviving held contour absorbs (an island drops out of the feature with no error, F-168, F-177). A hole turned construction, a removed divider (regions merge), a stray open line and a circle cut in two pass: the app follows the held contour. Parameter and dimension edits do not pass through this guard.
- Suppressing a body that a vertex point or an edge/face axis stands on is refused (F-169); deleting it needs `cascade`. A formula on a datum axis coordinate is refused by `dimension_set` (F-170). A two-point axis whose points would coincide is refused (F-172).
- `dimension_set` on a coordinate of a vertex datum point is refused (the app ignores it, F-174); `part_copy` of a Part with a vertex point is refused (the app's copy leaves the point on the source body, F-175); an edit that removes the edge or round face under a vertex point or edge/face axis while the body stays is refused (F-176).
- `datum_axis points` need datum points of the active Part; datums are not made while the assembly root is active; a manual axis reports a unit direction; opening a file with a faulty datum warns instead of refusing.

## 0.1.1-dev.20261026.14 — part delete, joint limits, Revolute hinges (ADR 0054)

### Added
- `part_delete`: the app's tree Delete of a Part (`delete_component`) — removes a root-child Part with its bodies, sketches, datums and every joint touching it; the root becomes active if the deleted Part was active; a clone Part can now be deleted (ADR 0053 gap closed); batch and one-step undo (ADR 0054 §1). What the app leaves behind (the other side's connector and the deleted joint's formulas, F-155) is kept and reported as `native_leftovers`.
- `joint_limits`: the app's Limits section of a joint's free slot (Slider offset) — each bound a number or a native formula (`min1`/`max1`, follows parameters), `null` ticks a bound off, omitted keeps it; `joint_create` takes `limits` applied before the first drive; batch and one-step undo (ADR 0054 §2). `assembly_info` reports `limit_formulas` and `at_limit`.
- Revolute hinges: `joint_create kind:"revolute"` with a straight-edge anchor on each Part (`a:{body, edge}`; the app's Joint tool with edges picked), `mode:"as_built"`, optional `angle` and `limits`; `joint_set {angle}` / `{release:"angle"}`; `joint_limits` on the angle slot; edge anchors are health-checked like face anchors; batch and one-step undo (ADR 0054 §3). Golden: a cabinet door that opens outward at −90° about a fixed pivot edge.

### Changed
- H5 fix round (ADR 0054 §4): a joint whose limits or drive the app accepts but the server refuses to build on (min above max, an angle bound beyond ±180, a drive outside (−180°, 180°]) no longer blocks unrelated edits. Edits are validated on the joints they touch (created or changed by the call, or whose formulas read a parameter it changed); the others are listed in `assembly.limit_faults`.
- `joint_limits null` clears the bound's value only and leaves its formula dormant, as the app's tick-off does; dormant formulas are not evaluated, validated or counted as parameter users, and are reported as `dormant_limit_formulas` (F-164).
- Numeric drives a limit clamps are reported in `clamped` on `param_set`, `dimension_set` and `doc_open` (F-165); compact batch steps carry `clamped` and `part_delete`'s `native_leftovers`.
- The ±100000 range applies to typed limit numbers only, not to evaluated formulas. Angle bounds use the drives' domain (−180°, 180°]; −180 is refused with a message naming the wrap.
- `at_limit` is one format everywhere: `[{joint, slot}]` with the slot name.
- Revolute `mode:"align"` is allowed (a fresh align joint lands correctly, F-163); the collinear-axes refusal stays for as built (F-162).
- A request outside a joint's limits is now clamped as in the app instead of refused (ADR 0054 §2 replaces ADR 0051's refusal): `joint_set`, `joint_create` and `joint_limits` report `clamped {joint, slot, requested, applied}`, and rebuild reports list formula drives a limit holds in `assembly.clamped`.

### Known limits (H5d)
- QymCAD.app loses the anchor of a joint on an edge or vertex (a Revolute hinge) after save and reopen, for hinges made in the app as well; "Edit > Rebuild all" clears it (F-166, upstream issue pending). `doc_save` and `joint_create` add a `note` to say so; the file is not changed to hide it. The app's Limits panel shows only the numbers of limits, never their formulas (F-167).

### Fixed (protective refusals of silent native results, FINDINGS F-154–F-162)
- Rigid and Slider joints anchored on a face of a body that a later push_face, fillet or chamfer consumes: QymCAD keeps placing the joint on the consumed body's old face, and the server reported the mechanism healthy (present in .12 and .13, F-160). The face-anchor check now follows the body to the current one and requires the face to have the same centroid and normal there; an edit that moves it is refused as invalidating the anchors. Edits that keep the face in place (a fillet elsewhere, a hole in another face, a push_face of the opposite face) stay allowed.
- A hinge anchored on a body that a later push_face, fillet or chamfer consumes is checked against the current body: an edit that moves or removes the hinge edge is refused instead of leaving a stale pivot with `healthy: true` (F-160). Planar-face Revolutes (F-161) and as-built Revolutes with axes apart (F-162) have findings.
- `part_delete` refuses a Part that is the source of clones (QymCAD leaves the clones with their old body and no error, F-154) and refuses while a history rollback is active (the bar's index would slide, F-156).
- Joint limits with min above max are refused on `joint_limits`/`joint_create` and on any parameter edit that would cause them (QymCAD sends every value to max, F-157).
- Revolute: angles outside (−180°, 180°] and angle limits outside [−180°, 180°] are refused (QymCAD reads angles wrapped, so a released door snaps back, F-158); a grounded moving Part is refused on `joint_create` and `ground` (it would not turn and nothing is reported, F-159); non-collinear as-built hinge edges and planar-face Revolutes are refused.
- `param_users`/`param_delete` no longer count formulas of joints that no longer exist (left by native Part deletion, F-155) as parameter users.

## 0.1.1-dev.20261026.13 — draft, thicken, part instances and copies (ADR 0052–0053)

### Added
- `draft`: native Draft as the app's Draft command — faces tilted about a planar neutral face of the same body, signed `angle` (number or formula, feature dimension `angle`) in the app's range 0 < |angle| ≤ 60 enforced on creation and on every evaluated `param_set`/`dimension_set`/open rebuild, `flip`, re-pick of faces and neutral through `feature`, batch and one-step undo (ADR 0052).
- `part_instance`: the app's tree "Create duplicate" (`clone_part`) — a live native clone of a single-body Part with a required unique name, optional placement (else the app's "beside" spot), `instance_of`/`instances` in `doc_info`/`assembly_info`; clones take placement, grounding and Rigid/Slider joints; batch and one-step undo (ADR 0053). Multi-body sources are refused (F-146: native copies only the last body).
- `part_copy`: the app's tree Copy / Paste here (`clone_component`) — an independent deep copy of every body of a Part into the source's parent; global parameters drive both; joints and connectors are not copied, grounding is (ADR 0053).
- `thicken`: native Thicken — a plate of `thickness` > 0 (number or formula, feature dimension `thickness`) on one planar or curved face, united with the part; the face is frozen to its persistent id; re-pick through `feature` refreshes the face witness; batch and one-step undo (ADR 0052).

### Fixed
- `shell`, `push_face`, `draft` and face-placed `hole` given faces (or the draft neutral) as descriptions now store them as the app does — the resolved ids as picks, a single face as `Ref::one` with its centroid/normal hint — so QymCAD's «Править» reopens them with their faces selected (a hole reopened with no face: the app reads only an `Id`); they were stored as queries the app's edit mode does not read («Наклоняемых: 0», empty neutral, OK would destroy the feature). A description is no longer re-resolved after upstream edits (ADR 0013/0041/0050/0052 addenda 2026-11-09).

### Fixed (protective refusals of silent native results, FINDINGS F-148–F-151)
- A draft whose result lost faces (a shrinking draft closing a face into an apex, −45° on a 20×10 block) is refused on creation and on later edits; QymCAD builds it green.
- A curved draft neutral face and a drafted face parallel to the neutral are refused up front. A neutral listed among the drafted faces is removed from them, as the app's picking does, and reported in `rebuild.notes`.
- Modelling inside a clone and an edit that makes a cloned source multi-body are refused atomically (the app redirects editing into the original; F-146).
- `part_instance` is refused while a history rollback is active: the native clone lands at the bar and misses the source's later features (F-152). Suppressing a cloned source's base is refused: QymCAD keeps the clone's old body with no error (F-153). Rolling the history back above a cloned source and forward again works.
- `part_copy` refuses `translation_mm` for a grounded source, as `part_place` does; deleting or suppressing a clone's instance node says that a clone is removed by undo.
- A non-positive thicken thickness is refused on creation and on later evaluated edits; QymCAD builds a negative thickness deeper than the part as material on its far side.

## 0.1.1-dev.20261026.12 — root assemblies (ADR 0051)

### Added
- Root-level native multi-body Parts and Rigid/Slider joints: `part_new`, `part_select`, `part_place`, `ground`, `joint_create`, `joint_set`, `joint_delete`, `assembly_info`, and typed Part/joint rename targets (ADR 0051). Planar body-scoped anchors accept ids or descriptions; Slider uses an explicit axis and absolute numeric/formula offset. Release clears formula and drive; native records, grounding and placements persist. Changed mutations support batch/undo with whole-document failure restoration.
- Explicit components, active component, owners, local/world bounds, world transforms and separate assembly diagnostics in document/rebuild reporting. Topology/selection remain Part-local. Existing unsupported assembly records and limits are preserved/reported; nested assembly editing, instances/clones, other joint kinds, relations and limit editing remain excluded.
- Native cached/forced saved-file and parameter-window assembly tests, numeric/released drag persistence, translated/rotated B-rep and mesh output readback, and a three-Part twenty-plate two-Slider cabinet test. QymCAD.app check: the saved cabinet opens with its Parts, grounding and formula-driven Sliders, `pa` edits move only their drawer, and a released Slider drags along its axis only.

### Fixed
- Body-sourced shell, face-hole, linear/circular arrays, mirror, thread and split route creation through the source Part and restore the previous active Part.
- Geometry/history/parameter/dimension mutations that lose or violate an existing joint refuse atomically with original recipe, live B-reps and diagnostics restored. Open/rebuild explicitly report unhealthy native joints even when feature regeneration succeeds.
- While a Part is active, `sketch_create` on a datum plane owned by another Part is refused instead of silently building the new geometry into that other Part; face sketches keep body-owner routing and report `owner_part` (ADR 0051).
- Plain single-Part documents keep their previous result shapes: body placement fields appear only with several Parts or a placement, and rebuild `assembly` only with joints, mates or relations.
- `ground` refuses to ground a Slider's moving Part or unground a joint's anchor Part, the states `joint_create` already refuses; before, one call locked a drawer or made its formula slide the carcass instead. The chained-slider refusal no longer advises grounding the moving Part.
- Assembly refusals name the actual cause: a conflicting joint or drive is no longer reported as lost anchors with advice to delete joints, and a solve refusal lists only present causes (for example, a requested travel not reached) instead of empty lists.
- `hole.at` is applied in world coordinates as documented; on a placed or travelled Part it was used as Part-local and the hole landed shifted by the Part placement.
- Render bounds no longer apply mesh Part placement twice. Legacy `bbox` keeps its existing frame, now explicit via `bbox_frame`; new consumers can use `bbox_local`/`bbox_world`.

## 0.1.1-dev.20261026.11 — feature reorder (ADR 0050)

### Added
- `feature_reorder`: checked native same-parent Up/Down for single-output B-rep features, including consumed, suppressed and rollback-tail nodes. Reports native rewires, face hosts and removed body metadata; exact failure restoration and one undo/batch boundary. Mesh/multi-output movers, moves that would release a projection and projected-spline geometry changes are refused (ADR 0050).

## 0.1.1-dev.20261026.10 — pattern instances follow their source, sketch deletion cleanup, active assembly files, indexed dimensions (ADR 0048–0049)

### Fixed
- A pattern whose source is projected body geometry follows the source after the rebuild moves or resizes it (report and saved `.qcad` were stale); an explicit pick of a nested patterned contour survives a source move instead of being refused (review F).
- An edit that would recreate pattern instances whose edges another sketch projects is refused instead of silently freezing that sketch at the old position (F-140); instances that do not change are no longer recreated. The same refusal covers a reprojected spline that is a pattern source; the message names the tested path (delete the projecting sketch with cascade, edit, build it again). Known limit without a pattern: F-141. A legacy nested pick without boundary provenance is refused instead of turning into the outer contour (review F).
- A file saved with root navigation recorded as `None` builds new sketches into its sole part; a formula on a shared-reference row may read the name held by its first row (review F).
- `plane_offset` documentation: a datum parent's Turn is not inherited by a child's tilt axes (review F).
- `plane_offset` documentation states the native order (offset, then tilt about the offset origin), the base offset directions (XZ offsets +Y) and that the plane's own tilt does not rotate its offset; geometry unchanged.
- `dimension_set` by sketch constraint index edits exactly that row when the x and y pins of one point share native references (polyline vertices, rectangle anchors, slot ends, circle/polygon centres); previously refused. Naming such a row is refused with an explanation; the result reports the selected row's value and formula (ADR 0049).
- Files saved by QymCAD.app with the assembly active: features on existing part sketches find their body in the sketch's part, new sketches go to the document's only part (several parts are refused with a list), and a target in another part is refused up front (ADR 0048, F-139).
- Sketch-pattern instances follow their final solved source geometry after parameter, dimension and structural sketch edits, including ordered batch calls. Refresh retains contour selections, projection consumers and atomic undo/rollback. Chained pattern sources are refused (ADR 0036, F-137).
- Deleting a sketch (with or without cascade) removes the formulas and named dimensions owned by its points, curves, patterns and texts, so a parameter used only by a deleted sketch pattern can be deleted. A named dimension still read by a surviving parameter is kept until that parameter is deleted, as before (F-138).

## 0.1.1-dev.20261026.9 — rename, measure, appearance and colour export, suppression, rollback (ADR 0042–0047)

### Added
- `history_rollback` and `feature_suppress` report exact `lost_body_metadata` for removed named/hidden native body records; lineage colour survives native recreation (F-136).
- `history_rollback` selects the native active timeline prefix by `after`, `start` or `end`, with persisted marker inspection in `doc_info`, checked tail rebuilds, exact refusal restoration, no-op history skipping and batch/undo. New features use native insertion and consumer remapping at the marker (ADR 0047).
- `feature_suppress` explicitly suppresses or enables body-producing features through the native suffix-dirtying setter, with checked rebuilds, exact failure restore, no-op history skipping and batch/undo. Results distinguish intentional `unbuilt` bodies; `doc_info` timeline nodes expose `suppressed`. Mesh-born Moves and downstream rebuild errors are refused (ADR 0046).
- 3MF/GLB/STEP export carries native manual/palette body colour and imported face/triangle overrides through flat native tree nodes, preserving world placement, mesh quality and welds. Export results report format colour support and per-body RGB/source; STL/OBJ remain colourless (ADR 0045).
- `export` and `render` accept `visible_only` (default false): omitted body lists filter to visible current bodies and report skipped hidden ids; explicit hidden selections and empty visible results are refused. Default output still includes every current result body (ADR 0045).
- `appearance` saves per-body visibility and lineage body RGB with native reset, strict byte validation, metadata-only undo and batch rollback. `doc_info` bodies expose visibility, RGB and manual/palette source (ADR 0044). Sketch visibility is not persisted by the pinned app.
- `measure` reports native support-geometry distances, acute unsigned angles, edge lengths and circle/cylinder radii in world coordinates, with exact-one face/edge selections and explicit distance meanings. Arcs use their full underlying circle for pairs; unsupported/fallback pairs are refused. Read-only, outside batch and undo; no general B-rep minimum distance, area/mass or signed angles (ADR 0043).
- `rename` independently renames a feature timeline label, sketch record or native body label, with trimmed case-preserving names, duplicate diagnostics, localisation, metadata-only undo and batch rollback (ADR 0042).
- Sketch and native body labels resolve by raw or localised name after rename and save/open. Body results expose native `body_name` while preserving existing `name` semantics.

### Fixed
- Geometry-dependent history checks ignore rollback tails and suppression cascades while retaining active chamfer validation (E-R4). Suppression changes involving multiple output bodies now refuse before mutation, including downstream removal/recreation, under the pinned app (E-R2/E-R5).
- Document the existing read-tool face-cache restoration after open, including refused measurements: only derived `faces/*.ron` entries may appear on the next save (E-R1).
- Current result bodies honor the native rollback prefix and document body membership, retain suppressed modifiers' identity pass-through outputs, and exclude intentionally unbuilt base cascades and stale live shapes. Inspection, measurement, export, render and open's missing-B-rep detection share the active-set rules (ADR 0046).

## 0.1.1-dev.20261026.8 — feature re-pick for fillet, chamfer, shell, push face (ADR 0041)

### Added
- `fillet` and `chamfer` support atomic whole-edge-set re-picks through `feature`, preserving node ids, formulas, downstream rebuilds, batch/undo behavior and persistent edge picks (ADR 0041).
- `shell` and `push_face` support atomic face re-picks through `feature`, preserving node ids, formulas, downstream rebuilds, batch/undo behavior and native face references (ADR 0041).

## 0.1.1-dev.20261026.7 — remove face, mesh import, mesh recognition (ADR 0038–0040)

Same QymCAD release as 0.1.1-dev.20261026; files open in that app.

### Added
- `import_mesh` imports STL, OBJ, PLY, glTF/GLB, 3MF and AMF as embedded MeshPiece bodies with app-compatible units, placements, groups, one-shot scale, pre-parse byte/ZIP/triangle caps (ZIP parts counted by real inflation), secondary files (glTF buffers, OBJ materials) confined to single names in the mesh's folder and read through a private copy of the checked bytes (F-126), batch/undo support and mesh persistence.
- `recognise` converts imported mesh bodies to exact-surface or polyhedron B-reps with formula-driven settings, pre-native caps/ranges, closed-solid validation, persistence, downstream tools, batch and undo support (ADR 0040).
- `remove_face` removes and heals a selected face set with persistent FaceKey witnesses, exact rollback on native healing failure, batch/undo support, and whole-set RemoveFace re-pick preserving the feature id. This is the first implemented T2 feature edit; other feature re-picks remain partial.

### Security
- `import_mesh` confines files named inside a mesh (glTF buffers, OBJ material libraries) to single names in the mesh's folder, opens the mesh and them with `O_NOFOLLOW|O_NONBLOCK`, counts ZIP inflation, and runs QymCAD's readers on a private copy of exactly the checked bytes (F-126).

## 0.1.1-dev.20261026.6 — sketch move/copy/rotate, sketch patterns, DXF/SVG import (ADR 0035–0037)

Same QymCAD release as 0.1.1-dev.20261026; files open in that app.

### Added
- `sketch_pattern` creates and updates linked native linear and circular sketch arrays with formula-driven values, strict count caps, batch/undo support, and instance-edit refusals (ADR 0036).
- `sketch_edit` supports one-shot native move, copy and rotate operations for curve ids. Copies are unlinked from their source (copied internal dimensions keep their formulas), all three operations are batchable and undoable, and dependent rebuild or solver-placement failures roll back atomically (ADR 0035).
- `sketch_import` imports DXF and SVG into editable native sketches with one-time scaling, native closure, unit notes, skipped/invalid/redrawn reports, batch support, and undo (ADR 0037).

### Fixed
- A parameter or dimension edit raising a sketch-pattern count over the cap is refused before the native parameter pass regenerates the instances; one `param_set` could hang the server.
- `sketch_pattern` update accepts the pattern id its creation returned.
- Explicit profile picks of a patterned sketch follow count edits (full pick grows/shrinks, a subset keeps its instances or refuses atomically) for extrude, combine, revolve and sweep, through param_set, dimension_set, update and save+reopen. The QymCAD app itself keeps only the source contour after an in-app count edit (F-123).
- `sketch_import` refuses files over 16 MiB before parsing.
- Array counts over the 1000-copy cap are refused before kernel work on open and rebuild, and between reference-settling passes; a crafted or app-edited file no longer builds up to the native 10000 copies before the refusal.

## 0.1.1-dev.20261026.5 — two-sided extrude, sketch points and holes, tilted datums, chamfer angle, move (ADR 0029–0034)

Same QymCAD release as 0.1.1-dev.20261026; files open in that app.

### Added
- `hole` accepts native sketch-point placement with persisted global/named coordinate dependencies and engine rebuild/deletion closure. Every requested point must produce its own bore face; missing sites refuse atomically, through checks the full directed span up to its fixed 10000 mm depth, and sketch-hole offset dimensions are refused. P8 remains partial: unnamed/structural in-app sketch edits can leave holes stale; proper point subsets, dynamic datum/projection support and independent face hosts are refused under the pin (ADR 0034, F-118/F-119).
- `move` translates bodies with parametric `dx`/`dy`/`dz` or rotates them with a literal angle, axis and optional local pivot. Repeated moves reuse the native node and report `reused`; translation accumulation preserves full precision. Rotation onto nonliteral shift formulas is refused atomically because native accumulation loses their placement semantics. Move dimensions are the native affine translation; imported-body ownership and persistent topology names are preserved (ADR 0033, F-116/F-117).
- `plane_offset` accepts native parametric `tilt_x`, `tilt_y` and `turn` in degrees, with persisted ancestor barriers for saved global/named driver edits. Angles stay within ±360° and distance within ±100000 mm on creation and every evaluated edit/open (ADR 0031, F-113).
- `chamfer` accepts Leg and angle (`angle`, native `d2` degrees), an adjacent `reference_face` and native `flip`. Angle aliases and lost support adjacency are refused atomically; results report mode/reference/flip. `dimension_set d2` reports degrees or mm by branch and refuses symmetric d2 (ADR 0032, F-114/F-115).
- `extrude` accepts optional `down` for native Two sides, with independent global/named height and down drivers. Normal spans [-down,height]; reverse swaps the sides. Explicit down must stay finite and greater than 1e-9 mm on creation and later edits; symmetric/through combinations and zero-down edits are refused (ADR 0029, F-111).
- `sketch_add` accepts native Point items with optional parametric x/y coordinates and independently nameable axis dimensions. Reused points retain their id without extra constraints. `sketch_info` exposes isolated point dimension status; `sketch_remove point` deletes isolated non-system points safely. Points add no profile material (ADR 0030, F-112).

### Fixed
- Saved native offset/relay regeneration preserves explicit free Points and every bore: otherwise unprotected Points carry a native unnamed reference Distance, keeping geometry and DOF unchanged (an ordinary dimension annotation may appear). Engine open migrates legacy recipes.
- Open and standalone rebuild settle mixed native reference scopes before checking evaluated domains; valid native saves reopen successfully, while final invalid Point/feature values still refuse atomically.
- Explicit sketch Points and their coordinate drivers survive unrelated entity/constraint cleanup, native curve edits and offset relays on parameter edits/rebuild/open. Persistent Point intent also protects a Point later adopted by geometry or a helper after save/reopen.
- Sketch holes refuse every reference (non-driving) measurement in their transitive named-expression source graph, including earlier sketches, aliases and named Point formulas. Driving dimensions/Point coordinates remain allowed; native saved-file controls verify both sketch-array orders, so the old ordering heuristic is removed.
- Reference settling validates feature domains on the final stable scope, accepting valid acyclic chains with temporarily invalid intermediate values. Settled array counts obey the same integral/1000-copy policy on parameter/dimension edits, rebuild and open, with exact refusal rollback.
- Open and every rebuild path recheck evaluated feature domains after regeneration changes named reference measurements; invalid down, datum angles and chamfer angles refuse with exact edit rollback.
- Feature formulas reading changed reference measurements now settle through bounded engine regeneration, including Move, extrusion height/down and datum tilt. Non-convergence refuses atomically; the pinned app may need a second regeneration (F-120).
- Deleting a named dimension’s owner now detects all feature recipe consumers, including independent Move translations and extrusion distances; non-cascade refuses with dependent names and cascade removes them with undo support. Global parameters retain their existing separate cleanup contract.
- Sketch holes refuse unsupported projected/datum/face sources reached transitively through named coordinate expressions, including reference measurements and global aliases, at creation and evaluated edits/open/rebuild. Refusals identify the source and preserve the saved archive.


### Known limits
- In the app, a formula that reads a reference measurement may need a second regeneration after the source changes; the engine settles it (F-120).
- Sketch-hole coordinates may not read reference (non-driving) measurements anywhere in their source graph; unnamed or structural sketch edits made in the app can leave sketch holes stale until reopened through this server (F-118, ADR 0034).
- Rotating a Move whose translation is a formula is refused; the native accumulation loses the placement (F-117).
- A free explicit Point carries a reference distance from the sketch origin so the app keeps it; the app shows it as a grey dimension.
- Checked by hand in QymCAD.app on five files: open, parameter edits and rebuild without errors.

## 0.1.1-dev.20261026.4 — body booleans, STEP/IGES import and sketch projections (ADR 0025–0028)

Same QymCAD release as 0.1.1-dev.20261026; files open in that app.

### Added
- `body_boolean` applies native parametric cut, union or intersect between two distinct current bodies in the same part; node creation enters the owner part and restores the active part. Both inputs are consumed; every output is named and reported. No-op refusals use the native rebuild check with exact rollback; output count, solid count or ambiguous identity changes are refused atomically (F-108, ADR 0026).
- `import` reads STEP/IGES as native source-backed QymCAD part trees, retaining file names/placements, optional literal scale correction and embedded originals for save/open. Imported bodies remain independently selectable and modifiable (ADR 0028, F-110).
- `sketch_project` projects persistent body edge selections or a hosted face outline into sketches, returns constrainable geometry ids and reports projection attachment state in `sketch_info` (F-109, ADR 0027).

### Fixed
- Point coordinate magnitude edits reject negative literals and numeric strings before native coercion; open/rebuild and parameter edits also reject opposite-side formulas with sketch/point diagnostics.
- Named coordinate sources enter sketch/hole dependency closure, so source deletion refuses with dependent names or cascades them, including Point sketches without holes.
- Sketch-hole size inputs accept scientific-notation numeric strings through canonical full-precision formulas.
- When the active part has no body, tools that default to the current body (topology, select, finishing features, face axes) use the document's only current body, e.g. a lone import; with several, the refusal lists them.
- The "cut removed nothing" hint no longer names extrude-only settings for `body_boolean`.
- Opening saved cross-part sketch projections and undoing later edits report a warning for every record; associated entities are marked `cross_part` in `sketch_info`, retaining native source-local geometry and ignoring component placement as in QymCAD.
- Reject object names with leading/trailing whitespace through shared validation, including imported file-derived part names; blank/whitespace-only optional object and piece names use defaults. Failed import, sketch, plane, feature and piece naming preserves the document.
- `sketch_project` refuses forward-timeline and cross-part sources; opening a reordered projection with a forward reference is refused. Imported body names now resolve across topology, select, fillet, body_boolean and batch, retaining ambiguity errors. Body booleans create nodes in their operands' part and restore the active part; default piece names no longer skip suffixes and union piece names are reported.
- Explicit push-face, fillet and face-sketch/extrude edits on imported parts create nodes in the input's component, avoiding cross-component rebuild failures.
- Include sketch projection sources in parameter, dimension and sketch rebuild snapshots/retries and stored
  edge-query safety checks. Failed downstream rebuilds restore the exact Project and every original B-rep.
- Refuse deleting projection sources, including cascades, naming the projecting sketches to delete first;
  native source disappearance does not reliably detach the association (F-107, ADR 0025).

### Known limits
- New cross-part projections are refused. Stored ones keep the app's behaviour, source-local coordinates with the part placement ignored, and every rebuild warns about them (upstream #355).
- Body boolean piece identity is guarded only for edits made through this server; in the app a same-count edit can still swap pieces, as with splits (upstream #350).
- In the app's tree a union made right after the extrusion of its tool body shares that extrusion's row; it is listed as the extrusion's dependent. Display only (F-108).
- Checked by hand in QymCAD.app on three files: open, parameter edits and rebuild without errors.

## 0.1.1-dev.20261026.3 — threads, splits and text for printing (ADR 0024)

Same QymCAD release as 0.1.1-dev.20261026; files open in that app.

### Fixed
- Restore persistent face/edge names when opening STEP/IGES imports whose saved B-reps are absent (F-106).
- A split edit whose plane no longer divides the body says so, and a rebuild error names each failing node once.
- Check explicit thread crest/root radii only against their own arcs, using the actual bore profile for
  ISO internal threads; valid stock-specific radii pass and actual clamps still refuse atomically.
- Preserve full precision for numeric strings in `dimension_set`, including exponent notation; formulas stay formulas.
- Report side-correct basic Tr/Rd diameters and ACME basic minor diameter, excluding native cutter backlash.
- Successive unnamed splits skip occupied default piece names; explicit name collisions remain errors.
- Refuse mapped characters without outline contours (including bitmap-only glyphs), listing the characters
  instead of silently dropping them from mixed vector/bitmap text. Spaces remain allowed.
- Refuse text-height edits through `dimension_set` and inherited item formulas; preserve existing text
  geometry across parameter/sketch edits and refuse stale height evaluation on open (upstream #347).
- Refuse undersized ISO internal bores that bury the thread groove, checking current stock again after
  every rebuild; retain the exposed-groove margin at native stock boundaries. Custom angles ≤1° are
  refused because native substitutes 60°. Thread validation errors include the feature name and id.
- Refuse split edits that exchange piece identities despite keeping the count, using global geometric
  overlap matching. Ordinary moves with preserved identities remain allowed.
- Refuse numeric-looking piece, sketch and feature names that the resolver interprets as ids.
- Thread inputs that native would silently replace are refused: custom angles above 148.969° (half-angle
  clamp), profiles too deep for their angle and pitch (fit included), shallow profiles whose cutter side native
  infers wrongly, runouts at or below 1e-6 mm or above 0.95 of the length, crest/root radii native clamps or
  rounds to a full radius, pitch or depth at or below 1e-9, angle/depth on a standard profile, and buttress
  (built symmetric by native). Checked at creation and on every edit.
- `dimension_set` with a plain number on a feature keeps every digit; native would store it with 4 decimals.
- The split identity guard compares each piece against its own size, so a small unchanged piece beside a large
  one is no longer refused.

### Added
- Pinned-QymCAD capability matrix in `docs/COVERAGE.md`, guarded against omitted, unknown and duplicate enum variants.
- Native parametric `thread` with size aliases, persistent rim selection, side detection, all numeric formula
  keys and basic geometry reporting. Default fit is capped to leave the groove exposed; explicit unsafe fits
  and later parameter/dimension edits are refused, including unsafe recipes opened from the app.
- Fixed-count `split` on base/datum/face planes, native piece names and every output addressable by id/name.
  Each piece can be exported alone to STL/3MF/STEP. XZ split offsets point along +Y.
- Baked sketch text through `sketch_add`, with fixed numeric height/anchor/angle, deterministic Arial or an
  explicit font file/face and missing-glyph refusal. `sketch_info` lists text records; `sketch_remove` accepts
  text ids; default extrusion keeps every glyph and its counters. Native app text-height defects remain
  documented in FINDINGS; recreate text to resize it (ADR 0024).

### Known limits
- Text height is fixed after creation; remove and recreate the text to resize it (upstream #347).
- Split piece identity is guarded only for edits made through this server; in the app, a same-count edit can still
  swap pieces (upstream #350). A shallow custom thread profile is refused rather than built wrong (upstream #353).
- The release was not checked by hand in QymCAD.app; the app's open/edit/rebuild path was emulated on the check files.

## 0.1.1-dev.20261026.2 — closed mesh exports

Same QymCAD release as 0.1.1-dev.20261026; files open in that app.

### Fixed
- 3MF, OBJ and GLB exports write each body as a closed mesh: the copies of a point that the kernel writes once per
  face are joined, so slicers no longer report every edge between faces as non-manifold (Bambu Studio: 680 on a
  756-triangle part). Solids of one body that only touch at an edge or a corner keep their own points there. All mesh
  formats, STL included, drop the zero-area triangles at a rounded corner's pole. F-093.

### Known limits
- A solid pinched along an edge (zero thickness along a line) keeps that edge with four triangles; a slicer's repair
  fixes it (F-093, docs/BACKLOG.md).

### Docs
- FINDINGS cite the upstream reports: F-074 #322, F-075 #323, F-076 #341, F-090 #342, F-091 #343, F-092 #344,
  F-093 #346 (QymCAD's own mesh export has the same unwelded faces).

## 0.1.1-dev.20261026.1 — the modelling capabilities new in QymCAD v0.1.1-dev.20261026 (ADR 0022)

Same QymCAD release as 0.1.1-dev.20261026; files open in that app.

### Added
- Native open/closed interpolation splines, ellipses and ellipse arcs in `sketch_add`, with formula dimensions
  and spline nodes/closure in `sketch_info`. Native rectangle figures support rotated centre/corner anchors.
- Strict sketch curve/point selectors; point-on-curve, curve tangency and formula-driven curve distances;
  native `circle_tangent` with a driving radius and unique near-centre selection.
- Atomic, batchable and undoable `dimension_set` for native sketch/feature drivers; names, formulas and
  DOF are discoverable through `doc_info.named_dimensions`. Ambiguous native targets are refused.
- Polygon side-count formulas with integral/range checks, retained vertices/first side and app-compatible
  rebuilding. Ellipse axes and polygon turn retain sketch dimension formulas: native item-only formulas
  conflict with full definition. New sketch-item names are refused because app SetDriver leaves bodies stale.
- `sketch_edit` (ADR 0022 items 5–6): trim, extend and break any sketch curve, as the app does, with new ends
  tied to the curves they lie on; offset a chain or loop with the distance kept as a formula (circle and arc
  offsets use `CurveDistance`, F-076); round or bevel a corner in all six native size modes; mirror curves about a
  point with the copy tied to its source. The result lists created/removed ids, the size dimensions made, the
  formula dimensions an edit removed, released offsets and the remaining freedom.
- `sweep` (ADR 0022 item 7): closed profile contours along a contour of another sketch or a chain of body edges
  kept by their persistent names; add, cut, intersect or new_body.
- `loft` (item 8): a solid through closed section contours in order, ruled or smooth, or a sheet with
  `surface` and `new_body`.
- `profiles_at` on `extrude`, `revolve` and `sweep`, and `profile_at` on loft sections (item 9): pick contours
  by points, each taking the innermost closed contour around it.
- `hole` `offset: [u, v]`: the centre as a shift from the face centroid along the face's axes, numbers or
  formulas stored as QymCAD's `off_u`/`off_v`, so the hole follows parameters (F-087).

### Changed
- `sketch_add` `rect` now writes QymCAD's native rectangle figure, as the app does. The four side ids, the contour
  and full definition are the same as before; the sketch also gets the figure's two construction diagonals, the
  centre is their crossing point, and width and height are aligned `distance` dimensions along the sides instead
  of `distance_x`/`distance_y`.
- `dimension_set` refuses a non-positive feature diameter, depth, radius, thickness, dia2, depth2 or chamfer dist, and a
  non-positive sketch diameter, radius or arc length, by name, and a rotated
  figure's turn formula leaving 0..180 degrees is reported as such instead of as its guard expression.

### Fixed (from the live test, before release)
- The split points of a broken line stay on the line (F-091); the app holds them only for a horizontal or vertical.
- A corner of an outline offset by the fillet radius is rounded instead of refused as redundant: the fillet gets a
  centre point of its own (F-090).
- Review fixes: a point-mirrored copy is tied only to the curve it was made from; a concentric ellipse is returned and
  dimensioned as itself; a line break at a point held by other dimensions is refused rather than bending later; a
  circle offset takes the side nearer `toward` by exact radius; an item value on a centre shared by several
  ellipses or polygons is refused (F-092).

## 0.1.1-dev.20261026 — follows QymCAD v0.1.1-dev.20261026 (ADR 0021)

From this release on, the server's version number is the QymCAD release it works with; a server fix for the
same QymCAD release adds `.1`, `.2`, … (README, "Versions and compatibility"). The previous release, numbered
0.1.0, worked with QymCAD v0.1.0-dev.20261001.

### Changed
- Pin QymCAD v0.1.1-dev.20261026 (f25f27d) and Rust 1.89. Files saved now need QymCAD 0.1.1; QymCAD 0.1.0 cannot
  open them. Engine restoration, copies, mesh export and adjacency use the release's public APIs with
  non-recursive kernel-gate scopes (F-073).
- Parameter names are case-sensitive, as in QymCAD: they are stored as given, a new name differing from an
  existing one only by letter case is refused, and an unknown name in the wrong case is explained with a
  did-you-mean. Named driving dimensions count as twins too, and a parameter cannot take a named dimension's name. `doc_info` warns about case twins in documents made
  elsewhere and explains parameter formulas that no longer evaluate.
- `extrude` with `through` goes to the end of the stock on the chosen side; `symmetric` spans both sides.
- The test emulation of an app parameter edit follows QymCAD 0.1.1.

### Fixed
- A fillet too big for neighbouring edges is refused (also when a parameter grows it): QymCAD 0.1.1 returns
  overlapping blends with sharp joins and no error (F-074), also when a support face survives. Found on open, it
  stays an error in `doc_info` and export refuses until the radius fits; other parameter edits still work.
- Opening a QymCAD 0.1.0 document with splines warns that QymCAD 0.1.1 dropped them (F-075).

### Removed
- Workarounds for defects fixed upstream: lowercasing names (F-001), repeated sketch solves (F-040), slot and
  line-on-arc tangency rewrites (F-041; sketches keep QymCAD's own `Tangent`), entity-removal markers (F-046), the
  refusal of reference radii on arcs (F-047). Tests that pinned fixed upstream defects now assert the fixes.

### Backlog J
- Preserve literal feature names inside opaque selection/axis objects when decoding JSON-string arguments;
  bound structured argument nesting to 32 levels and document interop without widening tool schemas.
- Freeze the complete kind-containing face selection in hole/shell/push_face as persistent picks,
  preserving missing-opening checks; selections without kinds retain dynamic queries (ADR 0013).
- Parameter edits solve only reached sketches, including transitive parameters, imported uppercase
  dependencies and named reference measurements refreshed by solves. Retain blanket native rebuild
  dirtying and add scheduling barriers for sketches on face-derived datums, preventing stale placement.
  Bound reference propagation, reject follow-up expression errors, recheck array limits, and roll back
  non-stabilizing cycles. Reuse corner classification within empty hints.
- Failed partial rebuilds restore shape absence for planned bodies without pre-edit live shapes.
- Cover literal body names inside opaque Axis arguments and document the native named-feature-dimension scope limitation.
- Undo labels follow the node returned by the tool, preserving action labels for empty feature names.
- Undo includes a localized feature or action `label` alongside the original tool and arguments.
- Document lazy sketch reference points and how to inspect asymmetric chamfer setbacks. Torus remains
  `other`: the pinned kernel reports only aggregate torus counts, without a per-face getter.
- Apply four-decimal coordinate presentation to sketch frames/points while retaining full-precision
  reusable dimensions, parameters and undo arguments. Clarify post-open bounds and measured area errors
  up to ~2% on very small curved regions, including planar faces with curved boundaries.
- Carry ambiguous face-name warnings in document open/info and feature results; reject descriptive face
  operands inside edge selections when they resolve to ambiguous names. Preserve sphere-fit fallback for
  freeform surfaces, and guard fitted spheres directly in corner and face planar helpers.
- Drop seam edges automatically from fillet/chamfer picks, count them in `rebuild.notes`, and clearly
  refuse selections containing only seams. Infer/drop seams only on bodies with unique face names;
  ambiguous names cannot prove native face identity. Topology/selection previews retain proven seams.
- Give failed fillets geometric fit hints and smaller-radius/fewer-edge advice. Chamfer revolve advice
  applies only to native too-big failures, suggests a smaller distance first, and follows all consumed bodies.
- Correct corner singular/plural hints, require two solid-creating features for junction advice, and list
  vector directions in argument errors; kind-query errors identify faces versus edges.

### Round I fixes
- Unify all JSON bbox coordinates at four decimals with half-away rounding and normalized zero; document display-rounded render captions.
- Correct small curved-area approximation guidance and singular edge wording.
- Clarify kernel chamfer reasons and conditional, concrete full-turn revolve axis/profile workarounds; remove internal references from advice.
- Accept JSON-string object/array arguments centrally, with schema-aware preservation of plain strings and clear malformed-JSON errors.
- Show QymCAD's own English words instead of internal keys: default feature/plane names ("Extrusion", "Plane"), error texts, warnings and undo labels, via the pinned `qymcad-i18n` crate (stored documents keep the keys). A cut that removes nothing adds a direction/height hint.
- Reject false sphere fits on split conical chamfers, including meshes whose vertices lie on only two rings without native circle metadata; flag duplicated native face ids and refuse ambiguous face selections with a full-turn axis/profile workaround.

### Added
- `batch` runs 1–200 modelling steps in order with upfront argument validation, whole-batch rollback and
  one undo entry. Reuses individual tool handlers and rebuild checks; compact results include created
  nodes and final bodies/diagnostics, with full per-step results available through `verbose=true` (ADR 0020).
- Persistent local JSONL call logs on by default for stdio servers, recording received tool arguments before
  execution, timed results with image MIME type and `base64_bytes` instead of image data, protocol errors,
  panics and shutdown; configurable directory,
  opt-out, bounded records/files and startup retention (ADR 0018). Initialize instructions advertise the
  active log's path only after its startup record is written; unavailable cwd metadata is recorded as null
  without disabling logging. Truncation caches unchanged field sizes and caps work at 32 iterations.
- `doc_save` reports `replaced` when the target existed before saving, including explicit-path replacement of another model.
- Selection `and` accepts two or more operands; kind filters reuse topology's native/mesh classification.
  `curve` matches arc/other edges; kind-containing face modifiers store the whole resolved selection as persistent picks (ADR 0013).
- `feature_delete` refuses dependent nodes unless `cascade=true`; deletion is atomic and restores consumed
  source bodies. Session `undo` retains 16 successful modelling calls and restores exact Project/B-rep state;
  document replacement resets history, and saving/exporting files is outside modelling undo (ADR 0008).
- Advisory rebuild warnings identify features whose results acquire excess shells over solids (possible internal
  voids). Opening stale stored geometry warns when rebuilt volume/bounds or shell/solid/face counts differ,
  and checks stored bodies for voids even on clean reopen (ADR 0009).
- Edge selections accept `{"concave": true}` and `{"convex": true}` in compositions, including curved
  junctions such as boss/plate circles; seam and G1 tangent junctions are excluded (ADR 0010).
- Sketch inspection reports the native world frame. Extrude booleans show cut/add/intersect operations in
  the timeline, and cylinder axes report the point at the face's axial centroid (ADR 0011).
- Repository skeleton: Cargo workspace (`qymcad-engine`, `qymcad-mcp`), QymCAD pinned at `v0.1.0-dev.20261001`,
  kernel smoke test, `scripts/check.sh`, AGENTS.md, ADR 0001-0003, FINDINGS F-001..F-015, UPGRADING draft.
- Engine core: `Session` (new/open/save/info, rebuild pipeline, atomic edits, name resolution), parameters
  (lowercase, propagation, usage-checked delete), fully dimensioned rectangle/circle sketches on base/datum
  planes or faces, offset datum planes, extrude with add/cut/intersect/new body, direction and through.
- Golden plate tests incl. the QymCAD GUI parameter-edit path; engine contract tests. FINDINGS F-016, F-017.
- MCP server: stdio JSON-RPC transport (protocol 2024-11-05 .. 2025-06-18), tools `doc_new`, `doc_open`,
  `doc_save`, `doc_info`, `param_set`, `param_delete`, `sketch_create`, `sketch_add` (rect, circle),
  `sketch_info`, `plane_offset`, `extrude`; agent instructions; installed QymCAD.app release check (F-018);
  `--dump-tools` generating docs/TOOLS.md; protocol tests.
- `export` tool / `Session::export`: STEP (exact), STL, 3MF, GLB, OBJ of the result bodies (or selected ones), with
  the app's mesh quality presets; per-body mesh volume in the result. Golden read-back tests for every format.
- `render` tool / `Session::render`: shaded orthographic PNG (iso/top/bottom/front/back/left/right) with feature
  edges, returned as an MCP image item. CPU rasterizer adapted from QymCAD's thumbnail renderer; PNG via `flate2`
  (ADR 0004). FINDINGS F-019..F-021.
- Topology and finishing features (phase 3B). Engine: `topology` (face/edge kinds, geometry, adjacency, seams),
  selections (ids or descriptions mapped onto QymCAD's `refs::Query`) with `select`, `revolve` (sketch/world/datum/
  face axes, add/cut/intersect/new body), `fillet`, `chamfer` (symmetric or two distances), `hole` (plain/
  counterbore/countersink, blind or through), `shell`, `push_face`, `linear_array`, `circular_array`, `mirror`; all
  atomic, every dimension may be an expression. `Session::open` restores faces like the app. MCP tools of the same
  names. Golden tests with hand-computed volumes, GUI-path tests, protocol tests. FINDINGS F-023..F-029
  (notably: stored edge queries break after reopening, so edges are stored as pick lists).
- Sketch entities `line`, `polyline`, `arc` (radius + angles or start/end points), `polygon` (regular; radius +
  angle or a vertex), `slot`, each fully dimensioned from numbers/expressions (`dimensioned: false` leaves them
  free); tools `sketch_constrain` (coincident, horizontal, vertical, parallel, perpendicular, collinear, equal,
  tangent, concentric, midpoint, point_on_line, symmetric, fix; distance aligned/x/y, angle, diameter, radius;
  reference dimensions; refuses over-constraining) and `sketch_remove`; `sketch_info` lists entities, points and
  constraints. Sketch edits rebuild the features built from the sketch. Golden sketch tests incl. the GUI path,
  sketch contract tests, protocol test. FINDINGS F-039..F-044.

### Changed
- Export body result `mesh_volume` is renamed to `mesh_volume_mm3` (mm³), with no compatibility alias.

### Fixed
- Retain only unavailable-source advisories across import retessellation, preventing duplicate sealed-void
  warnings. Stored import B-reps with readable sources no longer require a matching source solid index.
- Restore imported STEP/IGES bodies from embedded sources when their saved B-reps are absent, before
  deciding whether opening requires a rebuild. Warn with the import body name/id for unavailable
  sources even when stored exact geometry exists; retain those warnings across retessellation and
  preserve the timeline, display geometry and source data through save (ADR 0019).
- Extrude and offset-plane descriptions explain why a reverse cut from the stock top gives an exact pocket floor.
- Failed chamfers on revolve-derived bodies include a conditional cone-mouth profile/axis workaround for the pinned OCCT parameterization issue.
- Report tight mesh-derived body bounds after open and rebuild, fixing inflated shelf rim bounds in doc_info, doc_open and render captions.
- Reject spurious spherical mesh fits on planar pocket floors; topology and kind selections report their plane normal.
- Empty composed corner selections report the body's actual inward/outward counts and explain that none
  survives the rest of the selection, including subtraction. A shared check adds "no edge is both" only
  when a positive intersection requires both signs; signs under any other composition do not count (G1c).
  Fillet/chamfer errors repeat the same hint (G1, R3).
- Corner omission notes honor other positive intersection conditions and report no omission for contradictory
  corner signs. Other compositions report only the uncertain body total and corner-filter treatment without
  claiming absence or causation (R1–R2). Coordinate-aware cone fitting excludes eight verified tangent chamfer-chain
  junctions while preserving genuinely uncertain shallow rims (G2, F-063).
- Direction errors list accepted unsigned axes as well as signed axes; incompatible kind errors use lowercase
  public names; sketch datum labels include the timeline name and native plane id (G6).
- Fillet/chamfer descriptions explain kernel tangent-chain propagation beyond selected-edge previews. A formula
  and six derived bevel-plane normals pin the extra blending without an inferred runtime warning; four selected
  long G1 boundaries have 180° internal dihedrals and remove no volume (G5, R4, F-064).
- Analytic cone meridian normals and verified native circle tangents classify 20°, 10°, 5° and 3° countersink
  rims correctly. Corner previews report uncertain omitted edges, including shallow native smoothness below
  ~1.5°; the 0.9° fixture remains omitted. Sparse curved faces retain conservative normal allowances (ADR 0010).
- Empty corner hints name inward/outward and opposite counts, offer `between` only on multi-feature bodies,
  and repeat in fillet/chamfer errors. Topology/adjacency/select ids sort stably.
- Body volume fields consistently use `volume_mm3` at native precision; curved bbox padding is documented
  up to about 0.3 mm. Pathless saves guard model lineage with an explicit `overwrite` override (ADR 0014).
- Extrude documents the native 0.001 mm entry clearance on internal planes; formula tests verify server/GUI
  agreement with top-face cuts. No geometry compensation changes native recipes.
- Sketch/parameter edits share one exact-geometry rollback helper; tests decode asymmetric GLB binary
  positions/indices and winding, and verify per-object geometry/global offsets in multi-body OBJ exports.
- Planar/straight concave/convex corners use numerical allowances, restoring omitted 45° chamfer boundaries
  and 30° wedges while retaining conservative curved uncertainty (ADR 0010, F-053).
- Concave/convex edge filters require a sign above normal/tangent uncertainty at five arc-length samples;
  ambiguous shallow junctions and edges with disagreeing signs are omitted. Cylinder normals preserve the
  facet normal when winding alignment is unreliable; native circle tangents have independent formula and mutation checks (ADR 0010, F-053).
- Undo preserves monotonic ids so removed-body references/picks cannot alias new nodes; snapshots omit embedded
  source payloads and restore them by id. Feature deletion shares the MCP history snapshot instead of copying twice.
- Export and render repeat current document warnings, including sealed-void diagnostics.
- Topology face areas and sketch contour areas are documented as tessellation-based, typically about
  0.1–0.2% below analytic areas for curved geometry.
- Undo returns the tool name/arguments, restored parameter expressions/values and bodies/diagnostics; exhausting evicted history reports
  `history limit reached (16): older calls cannot be undone`.
- Empty concave/convex previews return zero matches and compose as empty sets; fillet/chamfer still refuse
  empty final selections. Empty corner selections include a named-feature `between` hint on multi-feature bodies; fillet/chamfer
  errors repeat the same guidance.
- Disconnected arrays and other multi-solid results no longer trigger void warnings. Stale-open warnings use
  four-decimal metrics, show bbox changes only beyond F-016 tolerance, and identify rebuilt geometry as current.
- `feature_delete` returns every deleted node's id/name/kind, including cascades; its description explains
  dependent refusal versus app relinking. All `doc_info` operation labels use lowercase.
- Saving an empty document over a file containing bodies requires `allow_empty=true`, with both explicit
  and default save paths protected (ADR 0012).
- Array descriptions explicitly state whole-body copying, including holes/cuts, and suggest sketch circles
  plus a through cut for repeated holes. Pinned QymCAD has no native seed-feature/cut-tool pattern (F-027).
- `param_users` labels persisted datum guards as "datum dependency of sketch …" while retaining deletion checks.
- After GUI structural edits (new/re-hosted datum sketches or replacement datum-distance expressions), reopen
  and save through the server before further GUI parameter edits to refresh the persisted guards (ADR 0007).
  This limitation is also stated in `param_set` tool documentation.
- Face-sketch docs explain projected origins and axes; save docs require an existing directory; doc_info docs
  explain in-session OCCT bbox padding and potentially tighter reopened bounds (F-016).
- Datum regressions cover both parameterized ancestors; guard-refresh assertions check obsolete entries;
  top-face area checks allow tessellation inflation only, with corrected mm³-to-mm² explanation.
- Expression-driven offset datums now carry persisted sketch dependencies for server and native GUI parameter
  rebuilds, including chained offsets and legacy files opened in the server. Pocket regressions verify floor
  placement and a top opening; F-017's supposed depth drift was a sealed internal void. Volume tolerances are
  tightened and standalone datum extrusions check cap positions (F1, F-017, ADR 0007).
- Every rebuild path refuses stored edge queries dependent on live bodies whose named edges could not be
  restored after a clean open; errors identify the body and preserve exact Project/B-rep state, including
  unsafe full retries. Named queries and unrelated features remain usable (E1, F-023/F-024).
- Refuse opening unnamed live edges when dirty nodes or missing shapes require regeneration; clean documents
  remain usable and topology reports the issue later (D1, F-023).
- Parameter rollback restores exact project state and original B-reps without regeneration, including pending
  dirty flags on unsolved-sketch rejection (D2, F-034).
- Render tool text states document-wide regeneration-error refusal; architecture documents feature baseline
  repair through parameter/sketch edits and the integrated phase-3 status; protocol coverage includes every
  registered tool (D3/D4/D7).
- The planted-staging-entry regression uses an isolated counter and interleaves unrelated staging allocations
  to remain reliable under concurrent exports (D6).
- Array count expressions use the creation-time whole-number range on parameter edits; negative and fractional
  counts are refused before regeneration and rolled back (C6, F-033).
- Live edges without usable persistent names refuse topology restoration instead of a full rebuild (C4, F-023).
- Rollback goldens compare old body B-rep bytes and topology timeline entries (C2/C3, F-034/F-023).
- Singleton selection unions no longer use a panicking extraction; positive modifier dimensions explicitly
  require finite values (C5/C7).
- Formula-derived goldens cover intersect/through/symmetric extrusions and rectangles on previously pinned
  corners, including server and GUI parameter edits (C8/C11, F-003/F-042).
- Settled server solves refuse a negative-x direction reference; negative-turn operands are parenthesized
  explicitly (C9/C10, F-045).
- Sketch removal protects surviving helpers selectively, retains original self-Midpoints, drops deleted endpoint
  dimensions, and prunes unused angle references after direction removal (C12/C14/C19, F-046).
- Implied Parallel satisfaction uses an angle tolerance independent of line length (C13, F-049).
- Document the coordinate sign-crossing refusal decision, world-space render bbox, current export verification,
  and document-wide output refusal on any regeneration error (C15–C18).
- Line-line distances refuse contradictory rank-dependent parallelism and restore the whole sketch (A1).
- Removing unrelated sketch geometry preserves free direction helpers and their parametric ArcLength dimensions;
  helpers are pruned when their owner is removed (A2, F-046).
- Large finite numbers stay finite in rounded tool output, including nested topology JSON (A3).
- Through-hole creation refuses stock whose bbox diagonal exceeds the fixed 10000 mm depth; tool descriptions
  and findings document the limit and possible blindness after later stock growth (B1/B3, F-028/F-037).
- Feature edits rebuild pending dirty nodes before snapshotting; failed sketch edits restore original live shapes
  without rebuilding old bodies, preserving volume bits and project/shape consistency (B2, F-034).
- Tool argument fields are fully documented; fillet seam handling and asymmetric chamfer side selection now
  match QymCAD's limitations (B4/B5, F-029/F-036).
- Outward-shell golden coverage checks all four spherical corner radii against wall thickness (B6, F-038).
- OpenCASCADE's STEP-writer statistics no longer corrupt the stdio protocol: the server speaks JSON-RPC on a
  duplicate of stdout and redirects fd 1 to stderr (ADR 0005).
- Phase 3B review round 1: non-finite dimensions ("nan", "1e400") refused; extrude/revolve `target` must be a
  current body; edge `largest` ranks by true length; ids validated anywhere in a selection; unions balanced and
  selections budgeted so documents stay saveable; arrays capped at 1000 copies (also on parameter edits);
  a face axis without a body uses the active part's current body; strict `[x, y, z]` and tolerance parsing;
  `ensure_topology` reports a failed rebuild and undoes it; a failed or retried feature no longer rebuilds old
  bodies; fixed datum axes reused; `shell` requires open faces (QymCAD has no closed shell); through holes store
  10000 mm depth and refuse stock whose bbox diagonal exceeds it (later growth can make them blind).
  FINDINGS F-030..F-037.
- `param_set` refuses the names `pi`, `tau`, `e`: QymCAD reads them as constants (F-039).
- Sketches are solved until they settle (one QymCAD solve can stop short, F-040).
- A parameter edit that leaves a sketch unsolved is refused and rolled back (was committed silently).
- Parametric arc ends and polygon rotations are arc-length dimensions from a reference point, so they follow a
  parameter across 90°/180° (QymCAD dimensions keep their side, F-045) and settle in one GUI solve; this also
  covers a parametric radius with a literal angle.
- Removing a sketch entity keeps spline control points (F-046).
- A distance between two lines adds parallelism; reference radius/diameter on arcs is refused (F-047).
- Rect and circle add only independent dimensions (a circle centred on a dimensioned vertex was over-constrained).
- `param_delete` works for an old parameter named `pi`/`tau`/`e`; `sketch_add` refuses an empty list.

### Security
- Check generated dimension formulas against input expression length/nesting limits before storage; refuse
  overflowing negative coordinates, slot half-widths and directed-angle arc lengths atomically (D5, F-031).
- Exports are written via a temporary file and an atomic rename (no write-through of hard links); export and
  render refuse documents with features that did not build (review findings, phase 3C).
- Expressions are bounded (1000 characters, 64 levels of nesting) before QymCAD's recursive evaluator: a deep
  expression from an agent crashed the server (F-031).
- File paths accepted by tools are restricted to their file type (`.qcad`) and optionally confined to
  `QYMCAD_MCP_ROOT` (docs/SECURITY.md). `export` accepts only its format's extensions (.step/.stp, .stl, .3mf,
  .glb, .obj) under the same rules.
