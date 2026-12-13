//! Stage 6c: mesh import and recognition on the real kernel, against the 0.1.1 golden numbers (legacy
//! `mesh_import.rs`, `mesh_import_secondary.rs`): triangles, boxes, units, and the recognised solid's faces and volume.

use super::golden_stage4b_copies::{bbox_close, close, extrude, lifecycle, rect, refused, snap, undo_all};
use super::golden_stage6c_import::dir;
use qymcad_engine::*;
use std::f64::consts::{PI, TAU};
use std::path::{Path, PathBuf};

type Tri = [[f64; 3]; 3];

fn cube(size: f64) -> Vec<Tri> {
    let v = |i: usize| {
        [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]][i]
            .map(|c| c * size)
    };
    let faces = [
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    faces.iter().map(|[a, b, c]| [v(*a), v(*b), v(*c)]).collect()
}

/// A closed `segments`-gon prism of radius `r` and height `h` on the XY plane (legacy `cylinder_stl_rows`, one row).
fn cylinder(segments: usize, r: f64, h: f64) -> Vec<Tri> {
    let mut tris = Vec::new();
    for i in 0..segments {
        let (a, b) = (i as f64 * TAU / segments as f64, (i + 1) as f64 * TAU / segments as f64);
        let at = |t: f64, z: f64| [r * t.cos(), r * t.sin(), z];
        tris.push([[0., 0., 0.], at(b, 0.), at(a, 0.)]);
        tris.push([[0., 0., h], at(a, h), at(b, h)]);
        tris.push([at(a, 0.), at(b, 0.), at(b, h)]);
        tris.push([at(a, 0.), at(b, h), at(a, h)]);
    }
    tris
}

fn stl(path: &Path, tris: &[Tri]) {
    let mut out = String::from("solid t\n");
    for [a, b, c] in tris {
        out += " facet normal 0 0 0\n  outer loop\n";
        for [x, y, z] in [a, b, c] {
            out += &format!("   vertex {x} {y} {z}\n");
        }
        out += "  endloop\n endfacet\n";
    }
    std::fs::write(path, out + "endsolid t\n").unwrap();
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

/// A glTF of one triangle (0,0,0), (1,2,3), (0,2,0) in metres, Y up, its buffer at `uri`.
fn gltf(dir: &Path, name: &str, uri: &str) -> PathBuf {
    write(
        dir,
        name,
        &format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"uri":"{uri}","byteLength":36}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}}}}]}}],"nodes":[{{"mesh":0}}],"scenes":[{{"nodes":[0]}}],"scene":0}}"#
        ),
    )
}
fn triangle_bin() -> Vec<u8> {
    [[0f32, 0., 0.], [1., 2., 3.], [0., 2., 0.]].iter().flatten().flat_map(|x| x.to_le_bytes()).collect()
}

fn amf_tetra(dir: &Path, unit: &str) -> PathBuf {
    let vertex = |x: u8, y: u8, z: u8| format!("<vertex><coordinates><x>{x}</x><y>{y}</y><z>{z}</z></coordinates></vertex>");
    let tri = |a: u8, b: u8, c: u8| format!("<triangle><v1>{a}</v1><v2>{b}</v2><v3>{c}</v3></triangle>");
    let text = format!(
        "<amf unit=\"{unit}\" version=\"1.1\"><object id=\"1\"><mesh><vertices>{}{}{}{}</vertices><volume>{}{}{}{}</volume></mesh></object></amf>",
        vertex(0, 0, 0),
        vertex(1, 0, 0),
        vertex(0, 1, 0),
        vertex(0, 0, 1),
        tri(0, 1, 2),
        tri(0, 3, 1),
        tri(0, 2, 3),
        tri(1, 3, 2)
    );
    write(dir, &format!("{unit}.amf"), &text)
}

fn piece(result: &MeshImportResult) -> &MeshPieceResult {
    assert_eq!(result.pieces.len(), 1, "{result:?}");
    &result.pieces[0]
}

/// Legacy `stl_obj_ply_import…`, `gltf_and_glb…`, `amf_inch…`, `threemf…`: every format lands its pieces with their
/// triangles and box in millimetres; a file that names its unit is converted, an STL takes the given one.
#[test]
fn every_mesh_format_lands_its_pieces_with_their_triangles_box_and_unit() {
    let dir = dir("stage6c-mesh-formats");
    let mut s = Session::new_part().unwrap();
    let cube_path = dir.join("cube.stl");
    stl(&cube_path, &cube(10.));
    let mm = s.import_mesh(&cube_path, None, None, 1.0, Some("Mesh")).unwrap();
    let p = piece(&mm);
    assert_eq!((p.name.as_str(), p.triangles, p.vertices, p.unit, mm.unit), ("Mesh", 12, 8, MeshUnit::Mm, MeshUnit::Mm));
    bbox_close(p.bbox, [0., 0., 0., 10., 10., 10.], 1e-6);
    let info = s.info().bodies.into_iter().find(|b| b.id == p.body).unwrap();
    bbox_close(info.bbox_world, [0., 0., 0., 10., 10., 10.], 1e-6);
    // A mesh has no exact volume; doc_info reports none.
    assert_eq!((info.volume, info.sheet), (None, false), "{info:?}");
    let inch = s.import_mesh(&cube_path, Some("stl"), Some("in"), 1.0, None).unwrap();
    assert_eq!(piece(&inch).unit, MeshUnit::In);
    bbox_close(piece(&inch).bbox, [0., 0., 0., 254., 254., 254.], 1e-3);
    let cm = s.import_mesh(&cube_path, None, Some("cm"), 0.5, None).unwrap();
    bbox_close(piece(&cm).bbox, [0., 0., 0., 50., 50., 50.], 1e-4);

    let obj = write(&dir, "two.obj", "o first\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\no second\nv 0 0 1\nv 1 0 1\nv 0 1 1\nf 4 5 6\n");
    let two = s.import_mesh(&obj, None, None, 1.0, None).unwrap();
    assert_eq!(two.pieces.len(), 2);
    assert_eq!(two.pieces.iter().map(|p| p.triangles).sum::<usize>(), 2);
    let names = two.pieces.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    assert_eq!(names, ["first", "second"]);

    let ply = write(
        &dir,
        "cube.ply",
        "ply\nformat ascii 1.0\nelement vertex 8\nproperty float x\nproperty float y\nproperty float z\nelement face 12\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n10 0 0\n10 10 0\n0 10 0\n0 0 10\n10 0 10\n10 10 10\n0 10 10\n3 0 2 1\n3 0 3 2\n3 4 5 6\n3 4 6 7\n3 0 1 5\n3 0 5 4\n3 1 2 6\n3 1 6 5\n3 2 3 7\n3 2 7 6\n3 3 0 4\n3 3 4 7\n",
    );
    assert_eq!(piece(&s.import_mesh(&ply, None, None, 1.0, None).unwrap()).triangles, 12);

    // glTF is in metres and Y up: the triangle lands at (0,0,0), (1000,-3000,2000), (0,0,2000).
    std::fs::write(dir.join("tri.bin"), triangle_bin()).unwrap();
    let gl = gltf(&dir, "tri.gltf", "tri.bin");
    let tri = s.import_mesh(&gl, None, None, 1.0, None).unwrap();
    assert_eq!((piece(&tri).triangles, tri.unit), (1, MeshUnit::Mm));
    bbox_close(piece(&tri).bbox, [0., -3000., 0., 1000., 0., 2000.], 1e-3);

    let amf = amf_tetra(&dir, "inch");
    bbox_close(piece(&s.import_mesh(&amf, None, None, 1.0, None).unwrap()).bbox, [0., 0., 0., 25.4, 25.4, 25.4], 1e-6);

    // A 3MF the server writes (millimetres) of a 10 × 20 × 5 box.
    let threemf = dir.join("box.3mf");
    let mut maker = Session::new_part().unwrap();
    let sketch = rect(&mut maker, 5., 10., 10., 20.);
    extrude(&mut maker, sketch, 5., "new_body");
    maker.export_visible(ExportFormat::ThreeMf, &threemf, Quality::Standard, None, false).unwrap();
    let boxed = s.import_mesh(&threemf, Some("3mf"), None, 2.0, None).unwrap();
    assert_eq!(piece(&boxed).triangles, 12);
    bbox_close(piece(&boxed).bbox, [0., 0., 0., 20., 40., 10.], 1e-4);

    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
    assert_eq!(undo_all(&mut s), ["import_mesh"; 8]);
    assert!(s.info().bodies.is_empty());
}

/// Legacy `mesh_import_refusals…` and `mesh_import_secondary.rs`: argument, file and side-file refusals change
/// neither the document nor its history.
#[test]
fn mesh_refusals_change_neither_the_document_nor_its_history() {
    let dir = dir("stage6c-mesh-refusals");
    std::fs::create_dir_all(dir.join("mesh")).unwrap();
    let mut s = Session::new_part().unwrap();
    let cube_path = dir.join("cube.stl");
    stl(&cube_path, &cube(10.));
    s.import_mesh(&cube_path, None, None, 1.0, Some("Kept")).unwrap();
    let empty = write(&dir, "empty.stl", "");
    refused(&mut s, "mesh input is empty", |s| s.import_mesh(&empty, None, None, 1.0, None));
    let broken = write(&dir, "broken.ply", "ply\nformat ascii 1.0\nelement vertex 3\nend_header\n0 0\n");
    refused(&mut s, "cannot read ply mesh", |s| s.import_mesh(&broken, None, None, 1.0, None));
    let step_text = write(&dir, "step.obj", "ISO-10303-21;\nHEADER;\nENDSEC;\n");
    refused(&mut s, "obj", |s| s.import_mesh(&step_text, None, None, 1.0, None));
    let not_gltf = write(&dir, "not.gltf", "solid t\nendsolid t\n");
    refused(&mut s, "cannot read gltf mesh", |s| s.import_mesh(&not_gltf, None, None, 1.0, None));
    refused(&mut s, "must end in .stl", |s| s.import_mesh(&dir.join("cube.step"), None, None, 1.0, None));
    refused(&mut s, "does not agree with .stl", |s| s.import_mesh(&cube_path, Some("obj"), None, 1.0, None));
    refused(&mut s, "unknown mesh unit", |s| s.import_mesh(&cube_path, None, Some("yard"), 1.0, None));
    let amf = amf_tetra(&dir, "millimeter");
    refused(&mut s, "explicit unit for amf is refused", |s| s.import_mesh(&amf, None, Some("mm"), 1.0, None));
    refused(&mut s, "scale must be finite and positive", |s| s.import_mesh(&cube_path, None, None, f64::NAN, None));
    refused(&mut s, "interpreted as an id", |s| s.import_mesh(&cube_path, None, None, 1.0, Some("7")));
    let link = dir.join("link.stl");
    std::os::unix::fs::symlink(&cube_path, &link).unwrap();
    refused(&mut s, "mesh input is a symbolic link", |s| s.import_mesh(&link, None, None, 1.0, None));
    let folder = dir.join("folder.stl");
    std::fs::create_dir(&folder).unwrap();
    refused(&mut s, "mesh input is not a file", |s| s.import_mesh(&folder, None, None, 1.0, None));
    let big = dir.join("big.stl");
    std::fs::File::create(&big).unwrap().set_len(16 * 1024 * 1024 + 1).unwrap();
    refused(&mut s, "mesh input byte limit is 16777216, measured 16777217", |s| s.import_mesh(&big, None, None, 1.0, None));
    let many = dir.join("many.obj");
    let mut text = String::from("v 0 0 0\nv 1 0 0\nv 0 1 0\n");
    text += &"f 1 2 3\n".repeat(200_001);
    std::fs::write(&many, text).unwrap();
    refused(&mut s, "mesh triangle limit is 200000, measured more than 200000", |s| s.import_mesh(&many, None, None, 1.0, None));

    // A side file: beside the mesh it is read; outside its folder, through a link, or missing it is refused.
    std::fs::write(dir.join("outside.bin"), triangle_bin()).unwrap();
    let up = gltf(&dir.join("mesh"), "up.gltf", "../outside.bin");
    refused(&mut s, "cannot read gltf mesh", |s| s.import_mesh(&up, None, None, 1.0, None));
    let sub = gltf(&dir, "sub.gltf", "mesh/tri.bin");
    std::fs::write(dir.join("mesh/tri.bin"), triangle_bin()).unwrap();
    refused(&mut s, "mesh input refers to `mesh/tri.bin`", |s| s.import_mesh(&sub, None, None, 1.0, None));
    std::os::unix::fs::symlink(dir.join("outside.bin"), dir.join("mesh/linked.bin")).unwrap();
    let linked = gltf(&dir.join("mesh"), "linked.gltf", "linked.bin");
    refused(&mut s, "mesh input refers to `linked.bin`", |s| s.import_mesh(&linked, None, None, 1.0, None));
    let missing = gltf(&dir, "missing.gltf", "nothing.bin");
    refused(&mut s, "cannot read gltf mesh", |s| s.import_mesh(&missing, None, None, 1.0, None));
    let itself = gltf(&dir, "itself.gltf", "itself.gltf");
    refused(&mut s, "gltf", |s| s.import_mesh(&itself, None, None, 1.0, None));
    assert_eq!(undo_all(&mut s), ["import_mesh"]);
}

/// Legacy `saved_mesh_import_reopens_without_source`: delete and undo the piece, save, remove the files, open.
#[test]
fn a_mesh_piece_deletes_undoes_and_reopens_without_its_files() {
    let dir = dir("stage6c-mesh-lifecycle");
    let mut s = Session::new_part().unwrap();
    let before = snap(&s);
    std::fs::write(dir.join("tri.bin"), triangle_bin()).unwrap();
    let gl = gltf(&dir, "tri.gltf", "tri.bin");
    let body = piece(&s.import_mesh(&gl, None, None, 1.0, None).unwrap()).body;
    lifecycle(&mut s, body, &before);
    let body = piece(&s.import_mesh(&gl, None, None, 1.0, Some("Tri")).unwrap()).body;
    let saved = dir.join("mesh.qcad");
    s.save_with_overwrite(Some(&saved), false, false).unwrap();
    std::fs::remove_file(&gl).unwrap();
    std::fs::remove_file(dir.join("tri.bin")).unwrap();
    let (opened, report) = Session::open(&saved).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    let bodies = opened.info().bodies;
    assert_eq!((bodies.len(), bodies[0].id, bodies[0].name.as_str()), (1, body, "Tri"));
    bbox_close(bodies[0].bbox_world, [0., -3000., 0., 1000., 0., 2000.], 1e-3);
}

/// Legacy `polyhedron_cube…`, `exact_cylinder…`, `polyhedron_cylinder…`: the app's recognition of a mesh body.
#[test]
fn recognition_makes_the_golden_solids_and_undo_brings_the_mesh_back() {
    let dir = dir("stage6c-recognise");
    let mut s = Session::new_part().unwrap();
    let path = dir.join("cube.stl");
    stl(&path, &cube(10.));
    let mesh = piece(&s.import_mesh(&path, None, None, 1.0, None).unwrap()).body;
    let before = snap(&s);
    let (cube, _) =
        s.recognise_mesh(Some(mesh), MeshRecogniseMode::Polyhedron, &1.0.into(), &30.0.into(), &0.0.into(), Some("Solid")).unwrap();
    assert_eq!((cube.faces, cube.solids, cube.shells, cube.source_mesh_body, cube.sharp), (6, 1, 1, mesh, None));
    close(cube.volume, 1000., 1e-6);
    bbox_close(cube.bbox, [0., 0., 0., 10., 10., 10.], 1e-6);
    let bodies = s.result_bodies();
    assert_eq!((bodies.len(), bodies[0].id, bodies[0].name.as_str()), (1, cube.feature, "Solid"));
    close(bodies[0].volume.unwrap(), 1000., 1e-6);
    lifecycle(&mut s, cube.feature, &before);
    assert_eq!(s.result_bodies()[0].id, mesh);

    let (n, r, h) = (200, 10., 40.);
    let cyl = dir.join("cylinder.stl");
    stl(&cyl, &cylinder(n, r, h));
    let mesh = piece(&s.import_mesh(&cyl, None, None, 1.0, None).unwrap()).body;
    let (exact, _) = s.recognise_mesh(Some(mesh), MeshRecogniseMode::Exact, &1.0.into(), &30.0.into(), &0.0.into(), None).unwrap();
    assert_eq!((exact.faces, exact.solids, exact.sharp), (3, 1, Some(30.)));
    close(exact.volume, PI * r * r * h, 0.5);
    bbox_close(exact.bbox, [-r, -r, 0., r, r, h], 1e-3);
    // The recognised value is a dimension of the app's node, refused outside the old range.
    refused(&mut s, "sharp must be finite and in 5..=90", |s| {
        s.dimension_set(&DimensionTarget::Feature { feature: exact.feature, key: "sharp".into() }, Some(&95.0.into()), None)
    });
    s.undo().unwrap();
    let (poly, _) = s.recognise_mesh(Some(mesh), MeshRecogniseMode::Polyhedron, &1.0.into(), &30.0.into(), &0.0.into(), None).unwrap();
    assert_eq!(poly.faces, n as u32 + 2);
    close(poly.volume, n as f64 / 2. * r * r * (TAU / n as f64).sin() * h, 1e-3);
    assert_eq!(undo_all(&mut s), ["recognise", "import_mesh", "import_mesh"]);
}

/// Legacy `recognition_refusals_are_atomic…` and `recognition_caps_ranges…`.
#[test]
fn recognition_refusals_change_neither_the_document_nor_its_history() {
    let dir = dir("stage6c-recognise-refusals");
    let mut s = Session::new_part().unwrap();
    let path = dir.join("cube.stl");
    stl(&path, &cube(10.));
    let mesh = piece(&s.import_mesh(&path, None, None, 1.0, None).unwrap()).body;
    let go =
        |mode, t: f64, a: f64, z: f64| move |s: &mut Session| s.recognise_mesh(Some(mesh), mode, &t.into(), &a.into(), &z.into(), None);
    use MeshRecogniseMode::{Exact, Polyhedron};
    refused(&mut s, "tolerance must be finite and in 0.1..=1000", go(Exact, 0.05, 30., 0.));
    refused(&mut s, "sharp must be finite and in 5..=90", go(Exact, 1., 4., 0.));
    refused(&mut s, "sharp must be finite and in 5..=90", go(Exact, 1., 91., 0.));
    refused(&mut s, "simplify must be finite and in 0..=10", go(Exact, 1., 30., 11.));
    refused(&mut s, "not finite", go(Exact, f64::NAN, 30., 0.));
    refused(&mut s, "tolerance/sharp are refused for polyhedron mode", go(Polyhedron, 2., 30., 0.));
    refused(&mut s, "moving mesh body", |s| {
        s.move_body(&Move { body: Some(mesh.into()), translation: Some([5.0.into(), 0.0.into(), 0.0.into()]), rotation: None, name: None })
    });
    let sketch = rect(&mut s, 30., 0., 4., 4.);
    let solid = extrude(&mut s, sketch, 4., "new_body");
    refused(&mut s, "is already a B-rep", |s| s.recognise_mesh(Some(solid), Exact, &1.0.into(), &30.0.into(), &0.0.into(), None));
    // An open mesh (one triangle short) makes no solid.
    let open = dir.join("open.stl");
    stl(&open, &cube(10.)[..11]);
    let open = piece(&s.import_mesh(&open, None, None, 1.0, None).unwrap()).body;
    refused(&mut s, "shells", |s| s.recognise_mesh(Some(open), Exact, &1.0.into(), &30.0.into(), &0.0.into(), None));
    // Exact recognition reads at most 50 000 triangles.
    let many = dir.join("many.stl");
    stl(&many, &cylinder(12_501, 10., 10.));
    let many = piece(&s.import_mesh(&many, None, None, 1.0, None).unwrap()).body;
    refused(&mut s, "exact recognition triangle limit is 50000, measured 50004", |s| {
        s.recognise_mesh(Some(many), Exact, &1.0.into(), &30.0.into(), &0.0.into(), None)
    });
    s.recognise_mesh(Some(mesh), Polyhedron, &1.0.into(), &30.0.into(), &0.0.into(), None).unwrap();
    refused(&mut s, "", |s| s.recognise_mesh(Some(mesh), Exact, &1.0.into(), &30.0.into(), &0.0.into(), None));
    assert_eq!(undo_all(&mut s), ["recognise", "import_mesh", "import_mesh", "extrude", "sketch_add", "sketch_create", "import_mesh"]);
}
