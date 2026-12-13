//! Stage 6c: STEP and IGES import on the real kernel, against the 0.1.1 golden numbers (legacy `import_tool.rs`,
//! `imports.rs`): the volume of the source geometry, its box, its faces, a file in millimetres and one in inches.

use super::golden_stage4b_copies::{bbox_close, close, extrude, lifecycle, rect, refused, snap, undo_all};
use qymcad_engine::*;
use std::path::{Path, PathBuf};

pub(super) fn dir(name: &str) -> PathBuf {
    let dir = crate::scratch::path(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The server-built 10 × 10 × 5 mm box the native IGES writer wrote in inches (`server-box-10x10x5-inch.igs`).
pub(super) fn inch_iges() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/server-box-10x10x5-inch.igs")
}

/// A STEP (millimetres) of boxes the server builds: `[cx, cy, w, h, height]` each.
pub(super) fn step_of(path: &Path, boxes: &[[f64; 5]]) {
    let mut maker = Session::new_part().unwrap();
    for [cx, cy, w, h, height] in boxes {
        let sketch = rect(&mut maker, *cx, *cy, *w, *h);
        extrude(&mut maker, sketch, *height, "new_body");
    }
    maker.export_visible(ExportFormat::Step, path, Quality::Standard, None, false).unwrap();
}

fn faces_and_edges(s: &mut Session, body: Id) -> (usize, usize) {
    let topology = s.topology(Some(body.into()), false).unwrap();
    (topology.faces.len(), topology.edges.len())
}

/// The body `id` as doc_info reports it now.
fn reported(s: &Session, id: Id) -> BodyInfo {
    s.info().bodies.into_iter().find(|body| body.id == id).unwrap_or_else(|| panic!("no body {id}"))
}

/// Legacy `step_and_iges_import_preserve_geometry…`, `import_scale_multiplies_bbox…`, and the IGES of the MCP test.
#[test]
fn a_step_in_millimetres_and_an_iges_in_inches_land_with_their_volume_box_and_faces() {
    let dir = dir("stage6c-exact");
    let step = dir.join("cube.step");
    step_of(&step, &[[5., 5., 10., 10., 10.]]);
    let mut s = Session::new_part().unwrap();
    let cube = s.import(&step, 1.0, None, Some("Imported")).unwrap();
    assert_eq!(cube.bodies.len(), 1, "{cube:?}");
    let body = &cube.bodies[0];
    assert_eq!((body.name.as_str(), body.solid, body.scale), ("Imported", 0, 1.0));
    close(body.volume, 1000., 1e-6);
    bbox_close(body.bbox, [0., 0., 0., 10., 10., 10.], 1e-6);
    let info = reported(&s, body.body);
    close(info.volume.unwrap(), 1000., 1e-6);
    bbox_close(info.bbox_world, [0., 0., 0., 10., 10., 10.], 1e-6);
    assert_eq!(info.name, "Imported");
    assert_eq!(faces_and_edges(&mut s, body.body), (6, 12));
    assert_eq!(s.resolve_body("Imported").unwrap(), BodyId::from(body.body));

    // The IGES names inches: 0.19685 in the file is 5 mm.
    let inch = s.import(&inch_iges(), 1.0, None, None).unwrap();
    let body = &inch.bodies[0];
    close(body.volume, 500., 1e-4);
    bbox_close(body.bbox, [-5., -5., 0., 5., 5., 5.], 1e-4);
    close(reported(&s, body.body).volume.unwrap(), 500., 1e-4);
    assert_eq!(faces_and_edges(&mut s, body.body), (6, 12));

    // A factor scales the box about the file's zero and the volume by its cube.
    let doubled = s.import(&step, 2.0, None, None).unwrap();
    close(doubled.bodies[0].volume, 8000., 1e-5);
    bbox_close(doubled.bodies[0].bbox, [0., 0., 0., 20., 20., 20.], 1e-6);
    bbox_close(reported(&s, doubled.bodies[0].body).bbox_world, [0., 0., 0., 20., 20., 20.], 1e-6);
    let small = s.import(&inch_iges(), 0.5, None, None).unwrap();
    close(small.bodies[0].volume, 62.5, 1e-6);
    assert_eq!(s.info().bodies.len(), 4);
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
    assert_eq!(undo_all(&mut s), ["import"; 4]);
    assert!(s.info().bodies.is_empty());
}

/// Legacy `invalid_import_preflight_changes_neither_document_nor_history`, `selected_source_index…`, plus the path
/// rules (brief 6c item 3): every refusal leaves the document, its bodies and its history as they were.
#[test]
fn refusals_change_neither_the_document_nor_its_history() {
    let dir = dir("stage6c-exact-refusals");
    let step = dir.join("cube.step");
    step_of(&step, &[[5., 5., 10., 10., 10.]]);
    let mut s = Session::new_part().unwrap();
    s.import(&step, 1.0, None, Some("Kept")).unwrap();
    let write = |name: &str, bytes: &[u8]| {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let empty = write("empty.step", b"");
    refused(&mut s, "import source is empty", |s| s.import(&empty, 1.0, None, None));
    let broken = write("broken.step", b"ISO-10303-21;\nHEADER;\nthis is not a STEP file\n");
    refused(&mut s, "cannot read import source", |s| s.import(&broken, 1.0, None, None));
    let mesh = write("mesh.step", b"solid t\n facet normal 0 0 1\n  outer loop\n   vertex 0 0 0\n   vertex 1 0 0\n   vertex 0 1 0\n  endloop\n endfacet\nendsolid t\n");
    refused(&mut s, "cannot read import source", |s| s.import(&mesh, 1.0, None, None));
    let not_iges = write("garbage.igs", b"not an IGES file at all\n");
    refused(&mut s, "import", |s| s.import(&not_iges, 1.0, None, None));
    let stl = write("cube.stl", b"solid");
    refused(&mut s, "must end in .step, .stp, .iges or .igs", |s| s.import(&stl, 1.0, None, None));
    for scale in [0.0, -1.0, f64::INFINITY] {
        refused(&mut s, "scale must be finite and positive", |s| s.import(&step, scale, None, None));
    }
    // QymCAD 0.2 takes a file at a factor of 1e-4..1e4 (`qymcad-ops/src/feature/copies.rs:43`).
    refused(&mut s, "", |s| s.import(&step, 1e5, None, None));
    refused(&mut s, "at least one source index", |s| s.import(&step, 1.0, Some(&[]), None));
    refused(&mut s, "solid index 7 does not exist", |s| s.import(&step, 1.0, Some(&[7]), None));
    refused(&mut s, "leading or trailing whitespace", |s| s.import(&step, 1.0, None, Some(" Kept")));
    refused(&mut s, "interpreted as an id", |s| s.import(&step, 1.0, None, Some("42")));
    let link = dir.join("link.step");
    std::os::unix::fs::symlink(&step, &link).unwrap();
    refused(&mut s, "is a symbolic link", |s| s.import(&link, 1.0, None, None));
    let folder = dir.join("folder.step");
    std::fs::create_dir(&folder).unwrap();
    refused(&mut s, "is not a file", |s| s.import(&folder, 1.0, None, None));
    refused(&mut s, "cannot read import source", |s| s.import(&dir.join("missing.step"), 1.0, None, None));
    let big = dir.join("big.step");
    std::fs::File::create(&big).unwrap().set_len(64 * 1024 * 1024 + 1).unwrap();
    refused(&mut s, "import source byte limit is 67108864, measured 67108865", |s| s.import(&big, 1.0, None, None));
    assert_eq!(undo_all(&mut s), ["import"]);
}

/// Legacy `importing_multiple_solids_preserves_names_indices_and_selection`: two solids land as two parts with their
/// file indexes; QymCAD 0.2 lands every solid of a file, so a subset is refused.
#[test]
fn a_file_of_two_solids_lands_both_and_a_subset_is_refused() {
    let dir = dir("stage6c-exact-two");
    let step = dir.join("fixture.step");
    step_of(&step, &[[5., 5., 10., 10., 10.], [25., 5., 4., 6., 8.]]);
    let mut s = Session::new_part().unwrap();
    let before = snap(&s);
    refused(&mut s, "subset of the solids is not available in QymCAD 0.2", |s| s.import(&step, 1.0, Some(&[1]), None));
    let all = s.import(&step, 1.0, Some(&[1, 0]), Some("Pair")).unwrap();
    assert_eq!(all.bodies.iter().map(|body| body.solid).collect::<Vec<_>>(), [0, 1]);
    for (body, volume, bbox) in [(&all.bodies[0], 1000., [0., 0., 0., 10., 10., 10.]), (&all.bodies[1], 192., [23., 2., 0., 27., 8., 8.])] {
        close(body.volume, volume, 1e-6);
        bbox_close(body.bbox, bbox, 1e-6);
        close(reported(&s, body.body).volume.unwrap(), volume, 1e-6);
        // Each body is addressed by the name it is reported under.
        assert_eq!(s.resolve_body(&body.name).unwrap(), BodyId::from(body.body), "{}", body.name);
    }
    // 0.1.1: "fixture 1", "fixture 2" from the file stem. QymCAD 0.2 lands the file's own product name (the server's
    // STEP names it after its Part), numbered when several; the given name goes to the group above them.
    let names = all.bodies.iter().map(|body| body.name.as_str()).collect::<Vec<_>>();
    assert_eq!(names, ["Part 1 1", "Part 1 2"]);
    assert_eq!(undo_all(&mut s), ["import"]);
    assert_eq!(snap(&s), before);
}

/// Undo, feature_delete, a fillet on an imported edge, save and open without the external file (legacy
/// `saved_step_restores_volume…without_external_source`, `imported_body_single_edge_fillet…`).
#[test]
fn an_imported_body_deletes_undoes_takes_a_fillet_and_reopens_without_its_file() {
    let dir = dir("stage6c-exact-lifecycle");
    let step = dir.join("cube.step");
    step_of(&step, &[[5., 5., 10., 10., 10.]]);
    let mut s = Session::new_part().unwrap();
    let before = snap(&s);
    let body = s.import(&step, 1.0, None, Some("Cube")).unwrap().bodies[0].body;
    lifecycle(&mut s, body, &before);
    let body = s.import(&step, 1.0, None, Some("Cube")).unwrap().bodies[0].body;
    let (_, edges) = s.select(Some(body), Element::Edges, &Sel::Along { dir: [0., 0., 1.], tol_deg: 1. }).unwrap();
    assert_eq!(edges.len(), 4);
    let (fillet, report) = s.fillet(Some(body), &Sel::Ids(vec![edges[0]]), &1.0.into(), None).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    let rounded = 1000. - (1. - std::f64::consts::PI / 4.) * 10.;
    let only = s.result_bodies();
    assert_eq!(only.len(), 1);
    close(only[0].volume.unwrap(), rounded, 1e-6);
    let saved = dir.join("imported.qcad");
    s.save_with_overwrite(Some(&saved), false, false).unwrap();
    std::fs::remove_file(&step).unwrap();
    drop(s);
    let (mut opened, report) = Session::open(&saved).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    let bodies = opened.result_bodies();
    assert_eq!(bodies.len(), 1);
    close(bodies[0].volume.unwrap(), rounded, 1e-6);
    assert_eq!(bodies[0].id, fillet);
    // The embedded original raises the import again: delete the fillet and the cube is whole.
    opened.feature_delete(fillet, false).unwrap();
    let cube = opened.result_bodies();
    assert_eq!((cube.len(), cube[0].id), (1, body));
    close(cube[0].volume.unwrap(), 1000., 1e-6);
    assert_eq!(faces_and_edges(&mut opened, body), (6, 12));
}
