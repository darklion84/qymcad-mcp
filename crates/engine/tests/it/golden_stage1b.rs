use super::{
    box_fixture::{assert_volume, box_file},
    scratch,
};
use qymcad_engine::{ParamInfo, Session};
use std::fs;
use std::path::{Path, PathBuf};

fn backup(path: &Path) -> PathBuf {
    path.with_extension("qcad.bak")
}

#[test]
fn parameter_round_trips_in_a_new_part() {
    let path = scratch::path("parameters.qcad");
    let mut session = Session::new_part().unwrap();
    let initial = session.info();
    assert!(initial.path.is_none() && initial.active_component.is_some());
    session.param_set("Width", &20.0.into()).unwrap();
    session.param_set("Half", &"Width / 2".into()).unwrap();
    assert!(session.param_set("width", &5.0.into()).unwrap_err().to_string().contains("letter case"));
    assert!(session.param_delete("Width").unwrap_err().to_string().contains("used by"));
    assert_eq!(
        session.info().params,
        [
            ParamInfo { name: "Width".into(), expr: "20".into(), value: Some(20.0) },
            ParamInfo { name: "Half".into(), expr: "Width / 2".into(), value: Some(10.0) },
        ]
    );
    assert!(session.resolve("Width").is_ok());
    session.save_with_overwrite(Some(&path), false, false).unwrap();
    let (mut opened, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty());
    assert_eq!(session.info(), opened.info());
    opened.param_delete("Half").unwrap();
    assert_eq!(opened.info().params.len(), 1);
    opened.undo().unwrap();
    assert_eq!(opened.info(), session.info());
    opened.redo().unwrap();
    assert_eq!(opened.info().params.len(), 1);
}

#[test]
fn box_width_edit_and_grouped_undo_redo() {
    let path = scratch::path("box-width.qcad");
    box_file("width", false, &path);
    let (mut session, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    let before = session.info();
    assert_eq!(before.bodies.len(), 1);
    let body = &before.bodies[0];
    assert_volume(body.volume.unwrap(), 4000.0);
    assert!((body.area - 1600.0).abs() < 1e-6);
    assert_eq!(body.bbox, [-10.0, -10.0, 0.0, 10.0, 10.0, 10.0]);
    assert!(body.visible && !body.sheet);
    assert_eq!(session.resolve(&body.body_name).unwrap(), body.id);
    session.param_set("width", &30.0.into()).unwrap();
    let after = session.info();
    assert_volume(after.bodies[0].volume.unwrap(), 6000.0);
    assert_eq!(after.bodies[0].bbox, [-15.0, -10.0, 0.0, 15.0, 10.0, 10.0]);
    session.undo().unwrap();
    assert_eq!(session.info(), before);
    session.redo().unwrap();
    assert_eq!(session.info(), after);
}

#[test]
fn invalid_width_rolls_back() {
    let path = scratch::path("broken-width.qcad");
    box_file("width", false, &path);
    let (mut session, _) = Session::open(&path).unwrap();
    let before = session.info();
    let error = session.param_set("width", &(-10.0).into()).unwrap_err();
    assert!(matches!(error, qymcad_engine::Error::Rebuild(_)), "{error}");
    assert_eq!(session.info(), before);
    assert!(session.undo().unwrap_err().to_string().contains("nothing to undo"));
    assert!(session.redo().unwrap_err().to_string().contains("nothing to redo"));
}

#[test]
fn projection_follow_up_belongs_to_the_same_server_call() {
    let path = scratch::path("box-projection.qcad");
    box_file("height", true, &path);
    let (mut session, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    session.param_set("height", &15.0.into()).unwrap();
    assert_volume(session.info().bodies[0].volume.unwrap(), 6000.0);
    let settled = session.info();
    session.undo().unwrap();
    assert_volume(session.info().bodies[0].volume.unwrap(), 4000.0);
    assert!(session.undo().unwrap_err().to_string().contains("nothing to undo"));
    session.redo().unwrap();
    assert_eq!(session.info(), settled);
    assert!(session.redo().unwrap_err().to_string().contains("nothing to redo"));
}

#[test]
fn staged_save_keeps_a_foreign_autosave_and_backs_up_the_target() {
    let path = scratch::path("save.qcad");
    let autosave = path.with_extension("autosave.qcad");
    let mut session = Session::new_part().unwrap();
    session.param_set("Width", &20.0.into()).unwrap();
    session.save_with_overwrite(Some(&path), false, false).unwrap();
    let original = fs::read(&path).unwrap();
    let foreign = b"another run's autosave";
    fs::write(&autosave, foreign).unwrap();
    session.param_set("Width", &30.0.into()).unwrap();
    session.save_with_overwrite(None, false, false).unwrap();
    assert_eq!(fs::read(&autosave).unwrap(), foreign);
    assert_eq!(fs::read(backup(&path)).unwrap(), original);
    let (opened, _) = Session::open(&path).unwrap();
    assert_eq!(opened.info().params[0].value, Some(30.0));
}

#[test]
fn hanging_shelf_is_upgraded_with_a_backup() {
    let path = scratch::path("hanging-shelf-copy.qcad");
    fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanging_shelf.qcad"), &path).unwrap();
    let original = fs::read(&path).unwrap();
    let (mut session, rebuild) = Session::open(&path).unwrap();
    assert!(!session.info().bodies.is_empty(), "{rebuild:?}");
    assert!(rebuild.notes.iter().any(|note| note.contains("file format 2") && note.contains("brought to format 3")), "{:?}", rebuild.notes);
    assert!(rebuild.warnings.iter().any(|issue| issue.message.contains("left out")), "{:?}", rebuild.warnings);
    assert_eq!(fs::read(&path).unwrap(), original);
    session.save_with_overwrite(None, false, false).unwrap();
    let preserved = path.with_extension("qcad.pre-0.2.bak");
    assert!(session.save_note().unwrap().contains(preserved.to_str().unwrap()));
    assert_eq!(fs::read(&preserved).unwrap(), original);
    assert_eq!(fs::read(backup(&path)).unwrap(), original);
    let upgraded = fs::read(&path).unwrap();
    session.save_with_overwrite(None, false, false).unwrap();
    assert!(session.save_note().is_none());
    assert_eq!(fs::read(backup(&path)).unwrap(), upgraded);
    assert_eq!(fs::read(preserved).unwrap(), original);
    let (opened, report) = Session::open(&path).unwrap();
    assert!(report.notes.is_empty(), "{:?}", report.notes);
    assert_eq!(session.info().bodies, opened.info().bodies);
}

#[test]
fn empty_save_requires_a_separate_permission() {
    let path = scratch::path("stock.qcad");
    box_file("width", false, &path);
    let original = fs::read(&path).unwrap();
    let mut empty = Session::new_part().unwrap();
    assert!(empty.save_with_overwrite(None, false, true).unwrap_err().to_string().contains("no file yet"));
    assert!(empty.save_with_overwrite(Some(&path), false, true).unwrap_err().to_string().contains("allow_empty=true"));
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(!backup(&path).exists());
    empty.save_with_overwrite(Some(&path), true, false).unwrap();
    assert_eq!(fs::read(backup(&path)).unwrap(), original);
    let (opened, _) = Session::open(&path).unwrap();
    assert!(opened.info().bodies.is_empty());
}

#[test]
fn save_elsewhere_leaves_legacy_original_and_emits_no_migration_note() {
    let source = scratch::path("hanging-shelf-save-as-source.qcad");
    let target = scratch::path("hanging-shelf-save-as-target.qcad");
    let original = include_bytes!("../fixtures/hanging_shelf.qcad");
    fs::write(&source, original).unwrap();
    let (mut session, _) = Session::open(&source).unwrap();
    session.save_with_overwrite(Some(&target), false, false).unwrap();
    assert!(session.save_note().is_none());
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(!source.with_extension("qcad.pre-0.2.bak").exists());
    assert!(!target.with_extension("qcad.pre-0.2.bak").exists());
    assert!(Session::open(&target).unwrap().1.notes.is_empty());
}

#[cfg(unix)]
#[test]
fn migration_preserves_matching_backup_and_refuses_symlink() {
    use std::os::unix::fs::symlink;
    let source = scratch::path("hanging-shelf-pre-existing-backup.qcad");
    let preserved = source.with_extension("qcad.pre-0.2.bak");
    let victim = scratch::path("unrelated.qcad");
    let original = include_bytes!("../fixtures/hanging_shelf.qcad");
    fs::write(&source, original).unwrap();
    fs::write(&victim, b"not a backup").unwrap();
    symlink(&victim, &preserved).unwrap();
    let (mut session, _) = Session::open(&source).unwrap();
    let error = session.save_with_overwrite(None, false, false).unwrap_err();
    assert!(error.to_string().contains("symbolic link"), "{error}");
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::read(&victim).unwrap(), b"not a backup");
    assert!(!backup(&source).exists());
    fs::remove_file(&preserved).unwrap();
    fs::write(&preserved, original).unwrap();
    let archive_metadata = fs::metadata(&preserved).unwrap();
    session.save_with_overwrite(None, false, false).unwrap();
    use std::os::unix::fs::MetadataExt;
    assert_eq!(fs::metadata(&preserved).unwrap().ino(), archive_metadata.ino(), "matching archive was reused");
    assert_eq!(fs::read(preserved).unwrap(), original);
}

#[cfg(unix)]
#[test]
fn staged_save_inherits_target_mode() {
    use std::os::unix::fs::PermissionsExt;
    let path = scratch::path("write-mode.qcad");
    let mut session = Session::new_part().unwrap();
    session.save_with_overwrite(Some(&path), false, false).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    session.param_set("width", &8.0.into()).unwrap();
    session.save_with_overwrite(None, false, false).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
    assert_eq!(Session::open(&path).unwrap().0.params()[0].value, Some(8.0));
}
