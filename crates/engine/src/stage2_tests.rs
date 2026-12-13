//! Stage 2 assertions that compare the native document key, query and history.

use crate::*;
use qymcad_doc::{FeatureKind, TopoQuery};
use qymcad_session::{FileOutcome, FileRequest, ImportFrom, ImportRequest, PendingAnswer, ShownNames};
use serde_json::json;

fn make_box(s: &mut Session, size: f64) -> (Id, Id) {
    let sketch = s.sketch_create(&PlaneRef::Base(BaseName::XY), Some("Profile")).unwrap();
    s.sketch_rectangle(sketch, &serde_json::from_value(json!({"w": size, "h": size})).unwrap()).unwrap();
    let (body, _) = s.extrude(&serde_json::from_value(json!({"sketch":sketch,"height":size})).unwrap()).unwrap();
    (sketch, body)
}

#[test]
fn rejected_fillet_restores_key_bodies_topological_ids_and_history() {
    let mut s = Session::new_part().unwrap();
    make_box(&mut s, 20.0);
    let before = s.native.read().head().key;
    let history = s.native.read().names();
    let bodies = s.result_bodies();
    let topology = s.topology(None, true).unwrap();
    let invalid = Sel::Ids(vec![TopoId(u64::MAX)]);
    let four = Sel::Along { dir: [0.0, 0.0, 1.0], tol_deg: 1.0 };
    for (sel, radius) in [(&invalid, 2.0), (&four, 15.0)] {
        let error = s.fillet(None, sel, &radius.into(), None).unwrap_err();
        assert!(!error.to_string().is_empty());
        assert_eq!(s.native.read().head().key, before);
        assert_eq!(s.native.read().names(), history);
        assert_eq!(s.result_bodies(), bodies);
        assert_eq!(s.topology(None, true).unwrap(), topology);
        assert!(s.native.read().names().redo.is_empty());
    }
    s.fillet(None, &four, &2.0.into(), None).unwrap();
    assert_eq!(s.topology(None, false).unwrap().faces.len(), 10);
}

#[test]
fn mutations_undo_as_calls_and_readers_leave_history_untouched() {
    let mut s = Session::new_part().unwrap();
    let empty = s.native.read().head().key;
    let sk = s.sketch_create(&PlaneRef::Base(BaseName::XY), Some("Profile")).unwrap();
    let created = s.native.read().head().key;
    let free = s
        .sketch_line(sk, &serde_json::from_value(json!({"x1":0,"y1":0,"x2":3,"y2":1,"construction":true,"dimensioned":false})).unwrap())
        .unwrap();
    let drawn = s.native.read().head().key;
    s.sketch_constrain(
        sk,
        &ConstrainSpec {
            kind: ConstraintKind::Horizontal,
            refs: vec![SketchRef::Id(free.entities[0])],
            value: None,
            axis: DistAxis::Aligned,
            reference: false,
        },
    )
    .unwrap();
    assert_eq!(s.sketch_detail(sk).unwrap().summary.dof, (3, 0));
    s.undo().unwrap();
    assert_eq!(s.native.read().head().key, drawn);
    assert_eq!(s.sketch_detail(sk).unwrap().summary.dof, (4, 0));
    s.undo().unwrap();
    assert_eq!(s.native.read().head().key, created);
    assert!(s.sketch_detail(sk).unwrap().entities.is_empty());
    s.undo().unwrap();
    assert_eq!(s.native.read().head().key, empty);
    assert!(s.info().sketches.is_empty());

    let (sk, body) = make_box(&mut s, 10.0);
    let key = s.native.read().head().key;
    let history = s.native.read().names();
    let rule = Sel::EdgesOf(Box::new(Sel::Facing { dir: [0.0, 0.0, 1.0], tol_deg: 1.0 }));
    assert_eq!(s.select_body(None, Element::Edges, &rule).unwrap().1.len(), 4);
    assert_eq!(s.topology(None, true).unwrap().faces.len(), 6);
    let path = test_scratch::path("stage2-undo-read.step");
    s.export_visible(ExportFormat::Step, &path, Quality::Standard, None, false).unwrap();
    assert_eq!(s.native.read().head().key, key);
    assert_eq!(s.native.read().names(), history);
    let (fillet, _, _) = s.fillet_body(Some(body.into()), &rule, &1.0.into(), None).unwrap();
    let read = s.native.read();
    let doc = read.doc();
    let node = doc.timeline().nodes().iter().find(|node| node.id.raw() == fillet).unwrap();
    let FeatureKind::Fillet(feature) = &node.kind else { panic!("expected fillet") };
    // Round D3 (D3-9): a selection with `facing` is stored as the picks it found (was the dynamic `Adjacent` query).
    assert!(matches!(feature.edges.query, TopoQuery::Picks(_)));
    s.undo().unwrap();
    assert_eq!(s.native.read().head().key, key);
    s.undo().unwrap();
    assert!(s.result_bodies().is_empty());
    assert_eq!(s.sketch_detail(sk).unwrap().summary.contours.len(), 1);
}

#[test]
fn native_step_import_round_trips_volume_to_one_millionth() {
    let mut s = Session::new_part().unwrap();
    make_box(&mut s, 10.0);
    let volume = s.result_bodies()[0].volume.unwrap();
    let path = test_scratch::path("stage2-roundtrip.step");
    let report = s.export_visible(ExportFormat::Step, &path, Quality::Standard, None, false).unwrap();
    assert_eq!(report.bodies.len(), 1);
    assert!(report.bytes > 1000);
    let mut opened = Session::new_part().unwrap();
    let request = FileRequest::Import(ImportRequest { from: ImportFrom::File(path), names: ShownNames::default() });
    assert!(matches!(opened.native.file(request), FileOutcome::Started(_)));
    opened.settle().unwrap();
    if opened.native.read().pending().is_some() {
        let answer = opened.native.answer(PendingAnswer::Unit(qymcad_io::FileUnit::Millimetre));
        assert!(matches!(answer, qymcad_session::OpOutcome::Done { .. }), "{answer:?}");
        opened.settle().unwrap();
    }
    opened.refresh_volumes();
    let bodies = opened.result_bodies();
    assert_eq!(bodies.len(), 1, "{:?}", opened.info());
    let imported = bodies[0].volume.unwrap();
    assert!((imported - volume).abs() < 1e-6, "{imported} vs {volume}");
    assert!(opened.info().errors.is_empty());
}

#[test]
fn export_refuses_hidden_bodies_and_writes_a_listed_piece_or_the_shown_set() {
    let mut s = Session::new_part().unwrap();
    make_box(&mut s, 20.0);
    let cutter = s.sketch_create(&PlaneRef::Base(BaseName::XY), None).unwrap();
    s.sketch_rectangle(cutter, &serde_json::from_value(json!({"w": 2, "h": 24})).unwrap()).unwrap();
    s.extrude(&serde_json::from_value(json!({"sketch":cutter,"through":true,"height":1,"op":"cut"})).unwrap()).unwrap();
    let bodies = s.result_bodies();
    assert_eq!(bodies.len(), 2);
    let (first, piece) = (bodies[0].body_id(), bodies[1].body_id());
    assert!(matches!(piece, BodyId::Piece { slot: 1, .. }), "{piece:?}");
    let path = test_scratch::path("stage2-export-shown.step");
    let _ = std::fs::remove_file(&path);
    // After the split: both pieces, in one file; a list of one piece writes that piece alone (the other is hidden for
    // the write and the step taken back: the document key, the undo steps and the visibility are as before).
    let both = s.export_bodies(ExportFormat::Step, &path, Quality::Standard, None, false).unwrap();
    assert_eq!(both.bodies.iter().map(|b| b.id).collect::<Vec<_>>(), vec![first, piece]);
    assert!(both.skipped_hidden.is_empty() && both.left_out.is_empty());
    let whole = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let (key, undo) = (s.native.read().head().key, s.native.read().names().undo.len());
    let one = s.export_bodies(ExportFormat::Step, &path, Quality::Standard, Some(&[piece]), false).unwrap();
    assert_eq!(one.bodies.iter().map(|b| b.id).collect::<Vec<_>>(), vec![piece]);
    assert!(one.skipped_hidden.is_empty() && one.left_out.is_empty());
    let single = std::fs::read_to_string(&path).unwrap();
    assert_eq!(single.matches("MANIFOLD_SOLID_BREP").count(), 1, "one solid in the file");
    assert_eq!(whole.matches("MANIFOLD_SOLID_BREP").count(), 2, "two solids in the file");
    assert_eq!((s.native.read().head().key, s.native.read().names().undo.len()), (key, undo));
    assert!(s.result_bodies().iter().all(|b| b.visible));
    std::fs::remove_file(&path).unwrap();
    let listed = s.export_bodies(ExportFormat::Stl, &path.with_extension("stl"), Quality::Standard, Some(&[piece, first]), false).unwrap();
    assert_eq!(listed.bodies.len(), 2);
    std::fs::remove_file(path.with_extension("stl")).unwrap();
    // Hide the second piece the way the app's tree tick does.
    let key = s.body_key(piece).unwrap();
    let hide = qymcad_ops::OpRequest::Assembly(qymcad_ops::AssemblyOp::Visibility(qymcad_ops::SetVisibility {
        target: qymcad_ops::VisibilityTarget::Body(qymcad_doc::BodyRef::from(key)),
        visibility: qymcad_doc::Visibility::Hidden,
    }));
    s.edit(&hide, "test_hide", serde_json::Value::Null).unwrap();
    assert!(!s.result_bodies().iter().find(|b| b.body_id() == piece).unwrap().visible);
    let key_before = s.native.read().head().key;
    let error = s.export_bodies(ExportFormat::Step, &path, Quality::Standard, None, false).unwrap_err().to_string();
    assert!(error.contains("exporting hidden bodies is not available in QymCAD 0.2"), "{error}");
    assert!(!path.exists());
    let error = s.export_bodies(ExportFormat::Step, &path, Quality::Standard, Some(&[first, piece]), true).unwrap_err().to_string();
    assert!(error.contains("is hidden; show it first"), "{error}");
    let error = s.export_bodies(ExportFormat::Step, &path, Quality::Standard, Some(&[first, piece]), false).unwrap_err().to_string();
    assert!(error.contains("exporting hidden bodies is not available in QymCAD 0.2"), "{error}");
    assert!(!path.exists());
    let shown = s.export_bodies(ExportFormat::Step, &path, Quality::Standard, None, true).unwrap();
    assert_eq!(shown.bodies.iter().map(|b| b.id).collect::<Vec<_>>(), vec![first]);
    assert_eq!(shown.skipped_hidden, vec![piece]);
    assert!(path.metadata().unwrap().len() > 1000);
    assert_eq!(s.native.read().head().key, key_before, "export changes nothing");
    std::fs::remove_file(&path).unwrap();
}
