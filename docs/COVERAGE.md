# QymCAD capability coverage

The server exposes 74 tools; the complete list, with arguments, is [docs/TOOLS.md](TOOLS.md). There is no
per-variant matrix of QymCAD's internal request types: the tool list is the supported surface.

## What the tools do not expose
QymCAD 0.2 can do more than the tools show. Checked against the tool list and schemas in TOOLS.md:

- **History.** There is no redo; `undo` goes back through the last 16 calls.
- **Assemblies.** Nested assemblies, joint kinds other than Rigid, Slider and Revolute, and relations are not exposed.
  No tool mirrors or patterns a Part (`part_copy` and `part_instance` make single copies).
- **Arrays.** `linear_array` and `circular_array` copy the whole body; the app's feature pattern is not exposed.
- **Fillet and chamfer.** `fillet` takes one radius for the whole selection (no per-edge sizes, variable radius or
  full-round); `chamfer` takes one distance, or two distances or a distance and an angle, for the whole selection.
- **Extrude.** The extent is a height, `down`, symmetric or through; there is no extent up to a face, and a feature
  takes the profiles of one sketch.
- **Threads.** `thread` cuts a thread on one circular rim; there is no auger.
- **Sketches.** Sketches can be imported from DXF or SVG (`sketch_import`) but not exported; `sketch_pattern`
  is linear or circular only (no pattern along a path).
- **Export.** STEP, STL, 3MF, GLB and OBJ.

Import is wider than export: `import` reads STEP and IGES, `import_mesh` reads STL, OBJ, PLY, glTF/GLB, 3MF and AMF.
