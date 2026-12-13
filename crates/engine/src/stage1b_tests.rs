//! Assertions on native state that the public engine report does not expose.

#[path = "../tests/it/box_fixture.rs"]
mod box_fixture;

use crate::{test_scratch, Error, Session, UNDO_LIMIT};
use qymcad_doc::{Combine, FeatureKind, NodePlace, PrimitiveFeature, PrimitiveShape, Value};
use qymcad_math::Placement;
use qymcad_ops::{FeatureOp, NewFeature, OpRequest};
use std::fs;

#[test]
fn rejected_param_edit_restores_key_faces_and_native_history() {
    let path = test_scratch::path("rollback-native.qcad");
    box_fixture::box_file("width", false, &path);
    let (mut session, _) = Session::open(&path).unwrap();
    let before = session.native.read();
    let key = before.head().key;
    let history = before.names();
    let faults = before.faults();
    let names = |session: &Session| {
        let read = session.native.read();
        read.derived()
            .bodies()
            .iter()
            .map(|(key, body)| {
                let mut faces: Vec<_> = body.built.faces().iter().map(|face| face.name.bits()).collect();
                faces.sort_unstable();
                (*key, faces)
            })
            .collect::<Vec<_>>()
    };
    let faces = names(&session);
    assert_eq!(faces[0].1.len(), 6);
    let bodies = session.info().bodies;
    let rev = before.head().rev;
    let error = session.param_set("width", &(-10.0).into()).unwrap_err();
    assert!(matches!(error, Error::Rebuild(_)), "{error}");
    let after = session.native.read();
    assert_ne!(after.head().rev, rev, "the native edit committed before rolling back");
    assert_eq!(after.head().key, key);
    assert_eq!(after.names(), history);
    assert!(after.names().redo.is_empty());
    assert_eq!(after.faults(), faults);
    assert_eq!(names(&session), faces);
    assert_eq!(session.info().bodies, bodies);
}

#[test]
fn a_projection_edit_moves_two_native_steps_as_one_server_group() {
    let path = test_scratch::path("projection-native.qcad");
    box_fixture::box_file("height", true, &path);
    let (mut session, _) = Session::open(&path).unwrap();
    let before = session.native.read().head().key;
    let depth = session.native.read().names().undo.len();
    session.param_set("height", &15.0.into()).unwrap();
    let after = session.native.read().head().key;
    assert_eq!(session.native.read().names().undo.len(), depth + 2);
    session.undo().unwrap();
    assert_eq!(session.native.read().head().key, before);
    assert_eq!(session.native.read().names().undo.len(), depth);
    assert_eq!(session.native.read().names().redo.len(), 2);
    session.redo().unwrap();
    assert_eq!(session.native.read().head().key, after);
    assert_eq!(session.native.read().names().undo.len(), depth + 2);
    assert!(session.native.read().names().redo.is_empty());

    let mut general = session.native.read().general().clone();
    general.undo_cap = qymcad_settings::UndoCap(1);
    session.native.settings_changed(general);
    assert!(session.undo().unwrap_err().to_string().contains("no longer reachable"));
    assert_eq!(session.native.read().head().key, after);
}

fn add_box(session: &mut Session, height: f64) {
    let part = session.native.read().context().active().unwrap();
    session
        .edit(
            &OpRequest::Feature(FeatureOp::Create(Box::new(NewFeature {
                part,
                place: NodePlace::AtBar,
                spec: FeatureKind::Primitive(PrimitiveFeature {
                    shape: PrimitiveShape::Box { width: Value::literal(20.0), depth: Value::literal(20.0), height: Value::literal(height) },
                    placement: Placement::IDENTITY,
                    combine: Combine::NewBody,
                }),
            }))),
            "test_box",
            serde_json::Value::Null,
        )
        .unwrap();
    session.refresh_volumes();
}

#[test]
fn pathless_save_checks_lineage_after_undo_and_replacement() {
    let path = test_scratch::path("save-lineage.qcad");
    let mut session = Session::new_part().unwrap();
    session.save_with_overwrite(Some(&path), false, false).unwrap();
    add_box(&mut session, 10.0);
    session.save_with_overwrite(None, false, false).unwrap();
    let saved = fs::read(&path).unwrap();
    session.undo().unwrap();
    add_box(&mut session, 15.0);
    let err = session.save_with_overwrite(None, false, false).unwrap_err();
    assert!(err.to_string().contains("different model"));
    assert_eq!(fs::read(&path).unwrap(), saved);
    session.save_with_overwrite(None, false, true).unwrap();
    session.save_with_overwrite(None, false, false).unwrap();
    let (opened, _) = Session::open(&path).unwrap();
    box_fixture::assert_volume(opened.info().bodies[0].volume.unwrap(), 6000.0);
}

#[test]
fn group_limit_prunes_native_prefix_without_losing_retained_calls() {
    let mut session = Session::new_part().unwrap();
    for index in 0..UNDO_LIMIT + 5 {
        session.param_set("height", &(index as f64).into()).unwrap();
    }
    assert_eq!(session.native.read().names().undo.len(), UNDO_LIMIT);
    for _ in 0..UNDO_LIMIT {
        session.undo().unwrap();
    }
    assert!(session.undo().unwrap_err().to_string().contains("history limit"));
    assert_eq!(session.info().params[0].value, Some(4.0));
    for _ in 0..UNDO_LIMIT {
        session.redo().unwrap();
    }
    assert_eq!(session.info().params[0].value, Some((UNDO_LIMIT + 4) as f64));
}

#[test]
fn existing_faults_do_not_reject_an_unrelated_parameter_edit() {
    let path = test_scratch::path("old-fault.qcad");
    let mut broken = Session::new_part().unwrap();
    broken.param_set("width", &20.0.into()).unwrap();
    let part = broken.native.read().context().active().unwrap();
    let spec = FeatureKind::Primitive(PrimitiveFeature {
        shape: PrimitiveShape::Box {
            width: Value::typed(qymcad_doc::ValueInput::of_text("width").unwrap()),
            depth: Value::literal(20.0),
            height: Value::literal(10.0),
        },
        placement: Placement::IDENTITY,
        combine: Combine::NewBody,
    });
    broken.run(&OpRequest::Feature(FeatureOp::Create(Box::new(NewFeature { part, place: NodePlace::AtBar, spec })))).unwrap();
    let key = qymcad_doc::ValueKey::Param(broken.param_id("width").unwrap());
    // Author the broken fixture with the native API so it bypasses the server boundary that would reject it.
    broken
        .run(&OpRequest::Value(qymcad_ops::ValueOp::SetValue(qymcad_ops::SetValue { key, input: qymcad_doc::ValueInput::Literal(-10.0) })))
        .unwrap();
    assert!(!broken.native.read().faults().is_empty());
    broken.save_with_overwrite(Some(&path), false, false).unwrap();
    let (mut session, report) = Session::open(&path).unwrap();
    assert!(!report.errors.is_empty());
    let faults = session.native.read().faults();
    session.param_set("independent", &5.0.into()).unwrap();
    assert_eq!(session.info().params[1].value, Some(5.0));
    assert_eq!(session.native.read().faults(), faults);
}

/// A successful call that changes nothing adds no undo step (stage 3 review, finding 1; the 1b policy kept one group
/// per such call): `undo` after it takes back the last real edit.
#[test]
fn unchanged_successful_calls_add_no_undo_step() {
    let mut session = Session::new_part().unwrap();
    let empty = session.native.read().head().key;
    session.param_set("width", &20.0.into()).unwrap();
    let before = session.native.read().head().key;
    for _ in 0..UNDO_LIMIT {
        session.param_set("width", &20.0.into()).unwrap();
    }
    assert_eq!(session.native.read().names().undo.len(), 1);
    assert_eq!(session.native.read().head().key, before);
    assert_eq!(session.undo().unwrap().call.unwrap().tool, "param_set");
    assert_eq!(session.native.read().head().key, empty);
    assert!(session.info().params.is_empty());
    assert!(session.undo().unwrap_err().to_string().contains("nothing to undo"));
    session.redo().unwrap();
    assert_eq!(session.info().params[0].value, Some(20.0));
}

#[test]
fn empty_save_cannot_replace_a_document_with_only_a_sketch() {
    use qymcad_ops::{NewSketch, SketchOp, SketchSeat};
    let path = test_scratch::path("save-sketch-only.qcad");
    let mut sketched = Session::new_part().unwrap();
    let part = sketched.native.read().context().active().unwrap();
    sketched
        .run(&OpRequest::Sketch(SketchOp::Create(NewSketch {
            part,
            seat: SketchSeat::World(qymcad_doc::BasePlane::Xy),
            origin: qymcad_math::Point2::ORIGIN,
        })))
        .unwrap();
    assert_eq!(sketched.native.read().doc().sketches().len(), 1);
    assert!(sketched.info().bodies.is_empty());
    sketched.save_with_overwrite(Some(&path), false, false).unwrap();
    let original = fs::read(&path).unwrap();
    let mut empty = Session::new_part().unwrap();
    let error = empty.save_with_overwrite(Some(&path), false, false).unwrap_err();
    assert!(error.to_string().contains("allow_empty=true"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), original);
    empty.save_with_overwrite(Some(&path), true, false).unwrap();
    assert!(Session::open(&path).unwrap().0.native.read().doc().sketches().is_empty());
}

#[test]
fn restored_native_auto_undo_with_redo_keeps_the_session_editable() {
    let mut session = Session::new_part().unwrap();
    session.param_set("width", &20.0.into()).unwrap();
    let before = session.native.read().head().key;
    let snapshot = session.begin_tool_edit().unwrap();
    session.param_set("width", &30.0.into()).unwrap();
    // Model the result of the native auto-undo path without provoking an OCCT panic.
    assert!(matches!(session.native.undo(), qymcad_doc::UndoOutcome::Undone { .. }));
    session.settle().unwrap();
    assert_eq!(session.native.read().names().redo.len(), 1);
    session.finish_tool_edit(snapshot, false).unwrap();
    assert_eq!(session.native.read().head().key, before);
    assert!(!session.history_is_broken());
    session.param_set("width", &40.0.into()).unwrap();
    assert_eq!(session.params()[0].value, Some(40.0));
}

#[test]
fn rollback_failure_keeps_the_native_fault_in_the_error() {
    let path = test_scratch::path("rollback-failure-native.qcad");
    box_fixture::box_file("width", false, &path);
    let (mut session, _) = Session::open(&path).unwrap();
    session.param_set("independent", &5.0.into()).unwrap();
    let before = session.native.read().head().key;
    let snapshot = session.begin_tool_edit().unwrap();
    let key = qymcad_doc::ValueKey::Param(session.param_id("width").unwrap());
    // Author the fault directly and evict an older step so the saved depth is no longer reachable.
    session
        .run(&OpRequest::Value(qymcad_ops::ValueOp::SetValue(qymcad_ops::SetValue { key, input: qymcad_doc::ValueInput::Literal(-10.0) })))
        .unwrap();
    let issue = session.info().errors[0].to_string();
    let mut general = session.native.read().general().clone();
    general.undo_cap = qymcad_settings::UndoCap(1);
    session.native.settings_changed(general);
    let error = session.finish_tool_edit(snapshot, true).unwrap_err().to_string();
    assert!(error.contains(&issue), "{error}");
    assert!(error.contains("rollback did not restore document key"), "{error}");
    assert!(!error.contains("operation rolled back"), "{error}");
    assert_ne!(session.native.read().head().key, before);
    assert!(session.history_is_broken());
}
