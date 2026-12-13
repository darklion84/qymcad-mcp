//! Second review, round B (`docs/port-0.2/REVIEW2-FIXES-B.md`): findings that need a native request no tool makes.

use crate::*;
use qymcad_ops::{AssemblyOp, OpRequest, SetVisibility, VisibilityTarget};
use serde_json::json;

fn block(s: &mut Session, w: f64, h: f64, name: &str) -> Id {
    let sk = s.sketch_create(&PlaneRef::Base(BaseName::XY), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"w": w, "h": w})).unwrap()).unwrap();
    s.extrude(&serde_json::from_value(json!({"sketch": sk, "height": h, "op": "new_body", "name": name})).unwrap()).unwrap().0
}

/// B1 (R2-5): a file holding two Parts, one hidden whole in the tree (its bodies keep their own ticks). `render` judges
/// a body by the scene's rule (the Part and the Parts above it), not by the body's tick alone: by default it refuses,
/// `visible_only` skips the hidden Part's body and lists it, and the caption's bodies and box are what was drawn. Export
/// (QymCAD's own export set) follows the same rule. Nothing changes the document.
#[test]
fn b1_a_body_of_a_hidden_part_is_not_drawn_and_not_reported_as_drawn() {
    let mut s = Session::new_part().unwrap();
    let a = BodyId::Node(block(&mut s, 10., 10., "a"));
    let made = s.part_new("gone").unwrap();
    let b = BodyId::Node(block(&mut s, 4., 4., "b"));
    s.part_place(&PartRef::Name("gone".into()), [30., 0., 0.], None).unwrap();
    let gone = s.component(made["part"]["id"].as_u64().unwrap()).unwrap();
    let hide = OpRequest::Assembly(AssemblyOp::Visibility(SetVisibility {
        target: VisibilityTarget::One(gone),
        visibility: qymcad_doc::Visibility::Hidden,
    }));
    s.edit(&hide, "test_hide", serde_json::Value::Null).unwrap();
    let path = test_scratch::path("review2-b1-hidden-part.qcad");
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    let (mut o, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    assert!(o.result_bodies().iter().all(|row| row.visible), "the bodies keep their own ticks");
    let a_box = o.result_bodies().iter().find(|row| row.body_id() == a).unwrap().bbox_world;
    let before = (format!("{:?}", o.info()), o.native.read().head().key, o.native.read().names().undo.len());

    let error = o.render_visible(View::Top, 128, 128, None, false).unwrap_err().to_string();
    assert!(error.contains("rendering hidden bodies is not available in QymCAD 0.2"), "{error}");
    let shown = o.render_visible(View::Top, 128, 128, None, true).unwrap();
    assert_eq!((shown.bodies.clone(), shown.skipped_hidden.clone()), (vec![a], vec![b]));
    assert_eq!(shown.bbox, a_box, "the caption's box is the drawn body's");
    let error = o.render_visible(View::Top, 128, 128, Some(&[a, b]), true).unwrap_err().to_string();
    assert!(error.contains("is hidden"), "{error}");
    let error = o.render_visible(View::Top, 128, 128, Some(&[b]), false).unwrap_err().to_string();
    assert!(error.contains("rendering hidden bodies is not available in QymCAD 0.2"), "{error}");
    let listed = o.render_visible(View::Top, 128, 128, Some(&[a]), false).unwrap();
    assert_eq!((listed.bodies.clone(), listed.png == shown.png), (vec![a], true));

    let out = test_scratch::path("review2-b1-hidden-part.stl");
    let error = o.export_bodies(ExportFormat::Stl, &out, Quality::Draft, None, false).unwrap_err().to_string();
    assert!(error.contains("exporting hidden bodies is not available in QymCAD 0.2"), "{error}");
    assert!(!out.exists());
    let error = o.export_bodies(ExportFormat::Stl, &out, Quality::Draft, Some(&[b]), true).unwrap_err().to_string();
    assert!(error.contains("is hidden"), "{error}");
    let written = o.export_bodies(ExportFormat::Stl, &out, Quality::Draft, None, true).unwrap();
    assert_eq!((written.bodies.iter().map(|row| row.id).collect::<Vec<_>>(), written.skipped_hidden), (vec![a], vec![b]));
    let _ = std::fs::remove_file(&out);

    let after = (format!("{:?}", o.info()), o.native.read().head().key, o.native.read().names().undo.len());
    assert_eq!(after, before, "render and export change nothing");
    let _ = std::fs::remove_file(path);
}
