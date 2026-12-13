//! Round F, review R8, against the native file and mesh paths.
use super::golden_stage4a_body::block;
use super::golden_stage6c_import::dir;
use qymcad_engine::*;
use std::fs;

#[test]
fn r8_1_a_second_session_cannot_replace_the_legacy_source_of_an_upgrade() {
    let dir = dir("f-r8-1-upgrade");
    let path = dir.join("shelf.qcad");
    let backup = dir.join("shelf.qcad.bak");
    let archived = dir.join("shelf.qcad.pre-0.2.bak");
    let legacy = include_bytes!("../fixtures/hanging_shelf.qcad");
    fs::write(&path, legacy).unwrap();

    let (mut upgrade, _) = Session::open(&path).unwrap();
    let mut other = Session::new_part().unwrap();
    block(&mut other, 10., 20., 30.);
    other.save_with_overwrite(Some(&path), false, false).unwrap();
    let replacement = fs::read(&path).unwrap();
    assert_eq!(fs::read(&backup).unwrap(), legacy);
    assert!(!archived.exists());

    let error = upgrade.save_with_overwrite(None, false, false).expect_err("the legacy file was replaced").to_string();
    assert!(error.contains("changed since it was opened") && error.contains("save to a different path"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), replacement);
    assert_eq!(fs::read(&backup).unwrap(), legacy);
    assert!(!archived.exists());

    let mut same_size = legacy.to_vec();
    same_size[legacy.len() / 2] ^= 1;
    fs::write(&path, &same_size).unwrap();
    let error = upgrade.save_with_overwrite(None, false, false).unwrap_err().to_string();
    assert!(error.contains("changed since it was opened"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), same_size);
    assert_eq!(fs::read(&backup).unwrap(), legacy);
    assert!(!archived.exists());

    let recovered = dir.join("upgraded.qcad");
    upgrade.save_with_overwrite(Some(&recovered), false, false).unwrap();
    assert_eq!(Session::open(&recovered).unwrap().0.result_bodies().len(), upgrade.result_bodies().len());
}

#[test]
fn r8_4_welding_preserves_the_shared_edge_of_an_imported_obj() {
    let dir = dir("f-r8-4-weld");
    let source = dir.join("shared.obj");
    fs::write(&source, "o shared\nv 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 -1 0\nf 1 2 3\nf 1 2 4\n").unwrap();
    let mut session = Session::new_part().unwrap();
    session.import_mesh(&source, None, None, 1.0, None).unwrap();

    let target = dir.join("export.obj");
    session.export_visible(ExportFormat::Obj, &target, Quality::Draft, None, false).unwrap();
    let obj = fs::read_to_string(target).unwrap();
    assert_eq!(obj.lines().filter(|line| line.starts_with("v ")).count(), 4, "{obj}");
    let faces: Vec<Vec<_>> = obj.lines().filter_map(|line| line.strip_prefix("f ")).map(|line| line.split_whitespace().collect()).collect();
    assert_eq!(faces.len(), 2, "{obj}");
    assert_eq!(faces[0].iter().filter(|index| faces[1].contains(index)).count(), 2, "{obj}");
}

#[test]
fn r9_2_an_upgrade_can_save_after_the_legacy_source_is_moved() {
    let dir = dir("f-r9-2-moved");
    let path = dir.join("shelf.qcad");
    let moved = dir.join("original.qcad");
    let legacy = include_bytes!("../fixtures/hanging_shelf.qcad");
    fs::write(&path, legacy).unwrap();
    let (mut session, _) = Session::open(&path).unwrap();
    fs::rename(&path, &moved).unwrap();

    assert_eq!(session.save_with_overwrite(None, false, false).unwrap(), path);
    assert!(session.save_note().is_none());
    assert!(!path.with_extension("qcad.bak").exists());
    assert!(!path.with_extension("qcad.pre-0.2.bak").exists());
    assert_eq!(fs::read(moved).unwrap(), legacy);
    let (_, rebuilt) = Session::open(&path).unwrap();
    assert!(rebuilt.notes.is_empty(), "{rebuilt:?}");
    let saved = fs::read(&path).unwrap();
    session.save_with_overwrite(None, false, false).unwrap();
    assert_eq!(fs::read(path.with_extension("qcad.bak")).unwrap(), saved);
    assert!(!path.with_extension("qcad.pre-0.2.bak").exists());
    assert!(session.save_note().is_none());
}

#[test]
fn r9_3_upgrade_refuses_a_different_archive_and_accepts_a_matching_one() {
    let dir = dir("f-r9-3-archive");
    let path = dir.join("shelf.qcad");
    let backup = path.with_extension("qcad.bak");
    let archive = path.with_extension("qcad.pre-0.2.bak");
    let legacy = include_bytes!("../fixtures/hanging_shelf.qcad");
    let another_legacy = include_bytes!("../fixtures/tilted_xy_plane_0.1.1.qcad");
    let mut same_size = legacy.to_vec();
    same_size[legacy.len() / 2] ^= 1;
    fs::write(&path, legacy).unwrap();
    fs::write(&backup, b"previous .bak").unwrap();
    let (mut session, _) = Session::open(&path).unwrap();

    for different in [same_size.as_slice(), another_legacy.as_slice()] {
        fs::write(&archive, different).unwrap();
        let error = session.save_with_overwrite(None, false, false).unwrap_err().to_string();
        assert!(error.contains(".pre-0.2.bak already holds a different original"), "{error}");
        assert!(error.contains("move it away or save to a different path"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), legacy);
        assert_eq!(fs::read(&archive).unwrap(), different);
        assert_eq!(fs::read(&backup).unwrap(), b"previous .bak");
        assert_eq!(session.path(), Some(path.as_path()));
        assert!(session.save_note().is_none());
    }

    fs::write(&archive, legacy).unwrap();
    assert_eq!(session.save_with_overwrite(None, false, false).unwrap(), path);
    assert!(session.save_note().unwrap().contains(".pre-0.2.bak"));
    assert_eq!(fs::read(&archive).unwrap(), legacy);
    assert_eq!(fs::read(&backup).unwrap(), legacy);
    session.save_with_overwrite(None, false, false).unwrap();
    assert_eq!(fs::read(&archive).unwrap(), legacy);
}
