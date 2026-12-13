//! Round E, group 2 (review R7): files, export and Part copies on the real kernel, each finding reproduced here first
//! and then held.

use super::golden_stage4a_body::block;
use super::golden_stage6c_import::dir;
use qymcad_engine::*;
use std::path::Path;

/// One object of an OBJ: the lowest x of its points, its points and its triangles by places in them.
type ObjObject = (f64, Vec<[f64; 3]>, Vec<[usize; 3]>);

/// The objects of an OBJ, by their lowest x.
fn obj_objects(path: &Path) -> Vec<ObjObject> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut out: Vec<ObjObject> = Vec::new();
    let mut base = 1;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("o") => {
                if let Some(last) = out.last() {
                    base += last.1.len();
                }
                out.push((f64::INFINITY, Vec::new(), Vec::new()));
            }
            Some("v") => {
                let p: Vec<f64> = words.map(|w| w.parse().unwrap()).collect();
                let o = out.last_mut().unwrap();
                o.0 = o.0.min(p[0]);
                o.1.push([p[0], p[1], p[2]]);
            }
            Some("f") => {
                let k: Vec<usize> = words.map(|w| w.parse::<usize>().unwrap() - base).collect();
                out.last_mut().unwrap().2.push([k[0], k[1], k[2]]);
            }
            _ => {}
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// R7-15: two triangles of one imported mesh body on a common edge are joined only when they run that edge in opposite
/// directions (one consistent surface). Run the same way (opposite normals, one of them flipped), joining them would
/// make an edge no consistent winding can hold, so each keeps its own points; the consistent pair beside it is joined.
#[test]
fn r7_15_weld_joins_two_triangles_on_an_edge_only_when_they_run_it_opposite_ways() {
    let dir = dir("e2-r7-15-weld");
    let source = dir.join("two-pairs.obj");
    // object "same" at x 0..1: both triangles run (0,0,0) → (1,0,0); object "opposite" at x 10..11: the second runs it back
    let text = "o same\nv 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 0\nv 1 0 0\nv 0 -1 0\nf 1 2 3\nf 4 5 6\n\
                o opposite\nv 10 0 0\nv 11 0 0\nv 10 1 0\nv 10 0 0\nv 11 0 0\nv 10 -1 0\nf 7 8 9\nf 11 10 12\n";
    std::fs::write(&source, text).unwrap();
    let mut s = Session::new_part().unwrap();
    s.import_mesh(&source, None, None, 1.0, None).unwrap();
    for format in [ExportFormat::Obj, ExportFormat::ThreeMf, ExportFormat::Glb] {
        let path = dir.join(format!("welded.{}", format.extensions()[0]));
        let report = s.export_visible(format, &path, Quality::Draft, None, false).unwrap();
        assert_eq!(report.triangles, Some(4), "{format:?}");
    }
    let objects = obj_objects(&dir.join("welded.obj"));
    assert_eq!(objects.len(), 2, "{objects:?}");
    let (same, opposite) = (&objects[0], &objects[1]);
    assert_eq!((same.1.len(), same.2.len()), (6, 2), "run the same way: each triangle keeps its own points: {same:?}");
    let shared = same.2[0].iter().filter(|k| same.2[1].contains(k)).count();
    assert_eq!(shared, 0, "{same:?}");
    assert_eq!((opposite.1.len(), opposite.2.len()), (4, 2), "run opposite ways: joined on the edge: {opposite:?}");
    let shared = opposite.2[0].iter().filter(|k| opposite.2[1].contains(k)).count();
    assert_eq!(shared, 2, "{opposite:?}");
}

/// R7-17: `bytes` is the size of the file published, after the points are joined, in every format.
#[test]
fn r7_17_export_bytes_is_the_size_of_the_published_file() {
    let dir = dir("e2-r7-17-bytes");
    let mut s = Session::new_part().unwrap();
    block(&mut s, 10., 20., 30.);
    for format in [ExportFormat::Glb, ExportFormat::ThreeMf, ExportFormat::Obj, ExportFormat::Stl, ExportFormat::Step] {
        let path = dir.join(format!("cube.{}", format.extensions()[0]));
        let report = s.export_visible(format, &path, Quality::Draft, None, false).unwrap();
        assert_eq!(report.bytes, std::fs::metadata(&path).unwrap().len(), "{format:?}");
    }
}

/// R7-5, second part: QymCAD saves into private staging (`SaveAs`) and marks its session saved there before the server
/// publishes. A publish that fails leaves the server's own file association as it was: the document's path, the model
/// a later save checks against, and the next save lands at that path with the edit.
#[cfg(unix)]
#[test]
fn r7_5_a_save_that_cannot_publish_leaves_the_document_path_as_it_was() {
    use std::os::unix::fs::PermissionsExt;
    let good = dir("e2-r7-5-good").join("part.qcad");
    let locked = dir("e2-r7-5-locked");
    let mut s = Session::new_part().unwrap();
    block(&mut s, 10., 10., 10.);
    s.save_with_overwrite(Some(&good), false, false).unwrap();
    block(&mut s, 4., 4., 30.);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    let error = s.save_with_overwrite(Some(&locked.join("part.qcad")), false, false);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(error.is_err(), "{error:?}");
    assert_eq!(std::fs::read_dir(&locked).unwrap().count(), 0, "nothing published");
    assert_eq!(s.path(), Some(good.as_path()), "the document's path is as it was");
    assert_eq!(s.save_with_overwrite(None, false, false).unwrap(), good);
    let (opened, _) = Session::open(&good).unwrap();
    assert_eq!(opened.result_bodies().len(), 2, "the next save holds the edit");
}

/// R7-1: doc_open reads a project once, within its byte limit: a larger file is refused before it is read (a sparse
/// file, so the test writes nothing); a project opened through a link still opens, under the path given.
#[cfg(unix)]
#[test]
fn r7_1_doc_open_reads_within_a_limit_and_opens_what_it_read() {
    let dir = dir("e2-r7-1-open");
    let big = dir.join("big.qcad");
    std::fs::File::create(&big).unwrap().set_len(MAX_DOCUMENT_BYTES + 1).unwrap();
    let error = Session::open(&big).unwrap_err().to_string();
    assert!(error.contains("byte limit") && error.contains(&MAX_DOCUMENT_BYTES.to_string()), "{error}");
    let saved = dir.join("part.qcad");
    let mut s = Session::new_part().unwrap();
    block(&mut s, 10., 10., 10.);
    s.save_with_overwrite(Some(&saved), false, false).unwrap();
    let link = dir.join("link.qcad");
    std::os::unix::fs::symlink(&saved, &link).unwrap();
    let (opened, _) = Session::open(&link).unwrap();
    assert_eq!((opened.path(), opened.result_bodies().len()), (Some(link.as_path()), 1));
    // an upgraded file (0.1.x) still keeps its original beside it on the first save: the upgrade source is the user's
    // file, not the private copy the app opened
    let old = dir.join("shelf.qcad");
    std::fs::write(&old, include_bytes!("../fixtures/hanging_shelf.qcad")).unwrap();
    let (mut upgraded, _) = Session::open(&old).unwrap();
    upgraded.save_with_overwrite(None, false, false).unwrap();
    assert!(dir.join("shelf.qcad.pre-0.2.bak").exists());
    assert!(upgraded.save_note().unwrap().contains("pre-0.2.bak"));
}
