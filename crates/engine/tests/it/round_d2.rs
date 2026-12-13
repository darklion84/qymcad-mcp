//! Round D2 (review R4: sheets and import): each finding reproduced on the real kernel before its fix.

use super::golden_stage4b_copies::{close, refused, snap, undo_all};
use super::golden_stage6c_import::{dir, step_of};
use qymcad_engine::*;
use std::path::{Path, PathBuf};

/// The assembly OCCT 7.9's `WriteStep D main.stp a part` wrote (DRAW, two boxes as two external files): its two
/// components are AP214 external references (`DOCUMENT_FILE` + `APPLIED_EXTERNAL_IDENTIFICATION_ASSIGNMENT`) to
/// `partSOLID.stp` and `partSOLID_1.stp`. Each name is put back as `targets` gives it.
fn external_assembly(path: &Path, targets: [&Path; 2]) {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/external-reference-assembly.stp"))
        .unwrap()
        .replace("partSOLID_1.stp", &targets[1].display().to_string())
        .replace("partSOLID.stp", &targets[0].display().to_string());
    std::fs::write(path, text).unwrap();
}

/// D2-1 experiment: a file outside the folder of the STEP, made by this test, of a 20 × 30 × 40 box (24000 mm³), named
/// by absolute path from an external reference of the STEP imported.
fn outside_file(name: &str) -> (PathBuf, PathBuf) {
    let outside = dir(&format!("{name}-outside"));
    let target = outside.join("referenced.step");
    step_of(&target, &[[10., 15., 20., 30., 40.]]);
    let inside = dir(&format!("{name}-inside"));
    (inside.join("assembly.step"), target)
}

#[test]
fn d2_1_a_step_with_external_references_is_refused_before_the_app_reads_it() {
    let (main, target) = outside_file("d2-1-step");
    external_assembly(&main, [&target, &target]);
    let mut s = Session::new_part().unwrap();
    let before = snap(&s);
    let result = s.import(&main, 1.0, None, None);
    eprintln!("import of a STEP with external references: {result:?}");
    eprintln!("bodies after: {:?}", s.info().bodies.iter().map(|b| (b.id, b.volume)).collect::<Vec<_>>());
    let error = result.unwrap_err().to_string();
    assert!(error.contains("external references are not read"), "{error}");
    assert_eq!(snap(&s), before);
    assert!(undo_all(&mut s).is_empty());
}

/// D2-1 on doc_open: a document whose embedded STEP holds external references, written without a cache (as a file
/// of another build is opened: its cache is dropped and a rebuild follows), so the open reads the embedded STEP again.
#[test]
fn d2_1_a_document_embedding_a_step_with_external_references_is_refused_before_the_app_reads_it() {
    let (main, target) = outside_file("d2-1-open");
    let plain = main.with_file_name("plain.step");
    step_of(&plain, &[[0., 0., 10., 10., 10.]]);
    let mut s = Session::new_part().unwrap();
    s.import(&plain, 1.0, None, None).unwrap();
    let saved = main.with_file_name("plain.qcad");
    s.save_with_overwrite(Some(&saved), false, false).unwrap();
    external_assembly(&main, [&target, &target]);
    let mut bundle = qymcad_io::read_bundle(&std::fs::read(&saved).unwrap(), &qymcad_io::ReadLimits::STANDARD).unwrap();
    for source in bundle.document.sources.values_mut() {
        source.bytes = std::sync::Arc::from(std::fs::read(&main).unwrap());
    }
    bundle.cache = None;
    let doctored = main.with_file_name("external.qcad");
    std::fs::write(&doctored, qymcad_io::write_bundle(&bundle, None).unwrap()).unwrap();
    let opened = Session::open(&doctored);
    if let Ok((opened, _)) = &opened {
        eprintln!("opened, bodies {:?}", opened.info().bodies.iter().map(|b| b.volume).collect::<Vec<_>>());
    }
    let Err(error) = opened else { panic!("the open is refused") };
    let error = error.to_string();
    assert!(error.contains("external references are not read"), "{error}");
    // The document of the same bundle without the external references opens.
    Session::open(&saved).unwrap();
}

fn facing(dir: [f64; 3]) -> Sel {
    Sel::Facing { dir, tol_deg: 1. }
}
fn up() -> Sel {
    facing([0., 0., 1.])
}
fn e(s: &str) -> Num {
    Num::Expr(s.into())
}
fn v(x: f64) -> Num {
    x.into()
}

/// The plate 60 x 40 x 12 centred on the origin, its width the parameter `w`: 28800.
fn plate() -> (Session, Id) {
    let mut s = Session::new_part().unwrap();
    s.param_set("w", &v(60.)).unwrap();
    let sk = s.sketch_create(&super::golden_stage4a_body::xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(serde_json::json!({"cx":0,"cy":0,"w":"w","h":40})).unwrap()).unwrap();
    let body = s.extrude(&serde_json::from_value(serde_json::json!({"sketch":sk,"height":12,"op":"new_body"})).unwrap()).unwrap().0;
    (s, body)
}

fn bodies(s: &Session) -> Vec<(Id, bool, Option<f64>, f64)> {
    s.result_bodies().iter().map(|b| (b.id, b.sheet, b.volume, b.area)).collect()
}

/// Two plates, B at x `bx` and `bh` high, and a Stitch of their tops: side by side (bx 60) the tops share an edge and
/// stitch into one open sheet. With B's top 5 above A's and over it (bh 17, bx 0.5) the tolerance 5.1 glues the two
/// parallel sheets into the false solid of F-198 (kernel volume 4000, area 4800, green).
fn two_tops() -> (Session, Id) {
    let (mut s, a) = plate();
    s.param_set("bx", &v(60.)).unwrap();
    s.param_set("bh", &v(17.)).unwrap();
    let sk = s.sketch_create(&super::golden_stage4a_body::xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(serde_json::json!({"cx":"bx","cy":0,"w":60,"h":40})).unwrap()).unwrap();
    let b = s.extrude(&serde_json::from_value(serde_json::json!({"sketch":sk,"height":"bh","op":"new_body"})).unwrap()).unwrap().0;
    let (ta, _, _) = s.face_copy(Some(a.into()), &up(), None).unwrap();
    let (tb, _, _) = s.face_copy(Some(b.into()), &up(), None).unwrap();
    let (stitched, _) = s.stitch(&[ta.into(), tb.into()], &v(5.1), Some("skin")).unwrap();
    assert!(s.result_bodies().iter().any(|body| body.id == stitched && body.sheet), "{:?}", bodies(&s));
    (s, stitched)
}

/// D2-2 (R4-2): F-198 is judged on every edit that rebuilds a Stitch, not only on its creation and re-pick.
#[test]
fn d2_2_an_edit_that_makes_a_stitch_a_false_solid_is_refused() {
    let (mut s, _) = two_tops();
    refused(&mut s, "F-198", |s| s.param_set("bx", &v(0.5)));
    // The refused edit left no step: undo takes back the stitch.
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "stitch");
}

/// D2-2: the Stitch result consumed by a later operation (a Move) is still judged.
#[test]
fn d2_2_a_false_solid_consumed_by_a_later_operation_is_refused_too() {
    let (mut s, stitched) = two_tops();
    let moved = s.move_body(&Move { body: Some(stitched.into()), translation: Some([v(0.), v(0.), v(1.)]), rotation: None, name: None });
    moved.unwrap();
    assert!(s.result_bodies().iter().all(|body| body.id != stitched), "the stitch is consumed");
    refused(&mut s, "F-198", |s| s.param_set("bx", &v(0.5)));
}

/// D2-2: a document that already holds the false solid (written by another build, so the open rebuilds it) opens with
/// the defect told as a warning; an edit that keeps it is not refused for it.
#[test]
fn d2_2_a_document_holding_a_false_solid_opens_with_a_warning() {
    let (mut s, stitched) = two_tops();
    let saved = crate::scratch::path("d2-2-false-solid.qcad");
    s.save_with_overwrite(Some(&saved), false, false).unwrap();
    let mut bundle = qymcad_io::read_bundle(&std::fs::read(&saved).unwrap(), &qymcad_io::ReadLimits::STANDARD).unwrap();
    for param in bundle.document.params.values_mut() {
        if param.name.as_str() == "bx" {
            param.value = qymcad_doc::Value::typed(qymcad_doc::ValueInput::Literal(0.5));
        }
    }
    bundle.cache = None;
    let doctored = crate::scratch::path("d2-2-false-solid-doctored.qcad");
    std::fs::write(&doctored, qymcad_io::write_bundle(&bundle, None).unwrap()).unwrap();
    let (mut opened, report) = Session::open(&doctored).unwrap();
    let body = opened.result_bodies().into_iter().find(|body| body.id == stitched).unwrap();
    assert!(!body.sheet, "the false solid is there: {body:?}");
    assert!(report.warnings.iter().any(|w| w.node == stitched && w.message.contains("F-198")), "{:?}", report.warnings);
    assert!(opened.info().warnings.iter().any(|w| w.contains("F-198")), "{:?}", opened.info().warnings);
    // An edit elsewhere keeps the old defect and goes through.
    opened.param_set("w", &v(61.)).unwrap();
}
/// A closed box stitched from five faces of plate A and the top of plate B (`bh` high) moved onto A's top: a solid
/// while `bh` is 12, an open sheet once B's top stands 2 above (bh 14); a 10 x 10 block cuts it by `body_boolean`.
fn boolean_on_a_stitched_box() -> (Session, Id) {
    let (mut s, a) = plate();
    s.param_set("bh", &v(12.)).unwrap();
    let sk = s.sketch_create(&super::golden_stage4a_body::xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(serde_json::json!({"cx":100,"cy":0,"w":60,"h":40})).unwrap()).unwrap();
    let b = s.extrude(&serde_json::from_value(serde_json::json!({"sketch":sk,"height":"bh","op":"new_body"})).unwrap()).unwrap().0;
    let dirs = [[0., 0., -1.], [1., 0., 0.], [-1., 0., 0.], [0., 1., 0.], [0., -1., 0.]];
    let mut parts: Vec<BodyId> = dirs.iter().map(|d| s.face_copy(Some(a.into()), &facing(*d), None).unwrap().0.into()).collect();
    let (tb, _, _) = s.face_copy(Some(b.into()), &up(), None).unwrap();
    let moved = s.move_body(&Move { body: Some(tb.into()), translation: Some([v(-100.), v(0.), v(0.)]), rotation: None, name: None });
    parts.push(moved.unwrap().0.body.into());
    let (boxed, _) = s.stitch(&parts, &v(0.01), None).unwrap();
    let sk = s.sketch_create(&super::golden_stage4a_body::xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(serde_json::json!({"cx":0,"cy":0,"w":10,"h":10})).unwrap()).unwrap();
    let tool = s.extrude(&serde_json::from_value(serde_json::json!({"sketch":sk,"height":30,"op":"new_body"})).unwrap()).unwrap().0;
    let options = BodyBooleanOptions { a: boxed.into(), b: tool.into(), op: BooleanOp::Cut, name: None, piece_names: None };
    let cut = s.body_boolean(&options).unwrap().feature;
    close(s.result_bodies().iter().find(|body| body.id == cut).unwrap().volume.unwrap(), 28800. - 1200., 1e-6);
    (s, cut)
}

/// D2-5 (R4-5): the base of a `body_boolean` is judged on every rebuild: an edit that opens it into a sheet (QymCAD 0.2
/// then builds the boolean green as a sheet of 7000 mm²) is refused.
#[test]
fn d2_5_an_edit_that_makes_the_base_of_a_boolean_a_sheet_is_refused() {
    let (mut s, _) = boolean_on_a_stitched_box();
    refused(&mut s, "F-205", |s| s.param_set("bh", &v(14.)));
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "body_boolean");
}

/// D2-5 (R4-5), narrowed: a profile cut through a sheet that cuts a hole is honest work and passes (the lid 60 x 40 =
/// 2400 mm2 less a 10 x 10 hole: 2300), also across save/open and an edit of the hole; a cut beside the sheet reports
/// success in QymCAD 0.2 and changes nothing: refused, by creation and by an edit that moves an existing hole off it.
#[test]
fn d2_5_a_profile_cut_on_a_sheet_passes_when_it_cuts_and_is_refused_when_it_misses() {
    let (mut s, _) = plate();
    let (lid, _, _) = s.face_copy(None, &up(), None).unwrap();
    s.param_set("cx", &v(5.)).unwrap();
    let sk = s.sketch_create(&super::golden_stage4a_body::xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(serde_json::json!({"cx":"cx","cy":0,"w":10,"h":10})).unwrap()).unwrap();
    let cut: Extrude = serde_json::from_value(serde_json::json!({"sketch":sk,"height":30,"op":"cut"})).unwrap();
    let (holed, _) = s.extrude_body(&cut, Some(lid.into())).unwrap();
    let area = |s: &mut Session| s.result_bodies().iter().find(|b| b.sheet).map(|b| b.area).unwrap();
    close(area(&mut s), 2300., 1e-6);
    let saved = crate::scratch::path("d2-5-holed.qcad");
    s.save_with_overwrite(Some(&saved), false, false).unwrap();
    let (mut s, report) = Session::open(&saved).unwrap();
    assert!(report.errors.is_empty() && report.warnings.is_empty(), "{report:?}");
    close(area(&mut s), 2300., 1e-6);
    s.param_set("cx", &v(10.)).unwrap();
    close(area(&mut s), 2300., 1e-6);
    // An edit that moves the hole off the sheet: QymCAD 0.2 builds it green with the lid whole.
    refused(&mut s, "does not touch the sheet", |s| s.param_set("cx", &v(100.)));
    // A new cut beside the sheet.
    let sk = s.sketch_create(&super::golden_stage4a_body::xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(serde_json::json!({"cx":100,"cy":0,"w":10,"h":10})).unwrap()).unwrap();
    let miss: Extrude = serde_json::from_value(serde_json::json!({"sketch":sk,"height":30,"op":"cut"})).unwrap();
    refused(&mut s, "does not touch the sheet", |s| s.extrude_body(&miss, Some(holed.into())));
}

/// The U stock of the F-188 golden test (the base y 0..4, the arms up to y 20) split by XZ at `y` 10: 10 faces to 18.
fn split_u() -> (Session, SplitFaceResult) {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&super::golden_stage4a_body::xy(), None).unwrap();
    let vertices = [(-10., 0.), (10., 0.), (10., 20.), (6., 20.), (6., 4.), (-6., 4.), (-6., 20.), (-10., 20.)];
    let points = vertices.into_iter().map(|(x, y)| Xy(v(x), v(y))).collect();
    s.sketch_polyline(sk, &PolylineSpec { points, closed: true, construction: false, dimensioned: true }).unwrap();
    s.extrude(&serde_json::from_value(serde_json::json!({"sketch":sk,"height":10,"op":"new_body"})).unwrap()).unwrap();
    s.param_set("y", &v(10.)).unwrap();
    let r = s.split_face(&SplitFaceOptions { body: None, plane: PlaneRef::Base(BaseName::XZ), offset: e("y"), name: None }).unwrap();
    assert_eq!((r.faces.before, r.faces.after), (10, 18));
    (s, r)
}

fn faces(s: &mut Session, body: Id) -> usize {
    s.topology(Some(body.into()), false).unwrap().faces.len()
}

/// D2-3 (R4-3), legacy `a_suppressed_split_does_not_forget_what_it_cut`: suppressed, moved below the notch, switched on
/// again: the split would cut other faces (F-188), refused; back inside the arms it is built again.
#[test]
fn d2_3_a_suppressed_split_does_not_forget_what_it_cut() {
    let (mut s, r) = split_u();
    s.feature_suppress(r.feature, true).unwrap();
    s.param_set("y", &v(2.)).unwrap();
    refused(&mut s, "F-188", |s| s.feature_suppress(r.feature, false));
    s.param_set("y", &v(12.)).unwrap();
    s.feature_suppress(r.feature, false).unwrap();
    assert_eq!(faces(&mut s, r.body), 18);
}

/// D2-3, legacy `a_split_past_the_rollback_bar_does_not_forget_what_it_cut`.
#[test]
fn d2_3_a_split_past_the_rollback_marker_does_not_forget_what_it_cut() {
    let (mut s, r) = split_u();
    let before_split = s.info().timeline.iter().rev().find(|n| n.id != r.feature).unwrap().id;
    s.history_rollback(Some(before_split), None).unwrap();
    s.param_set("y", &v(2.)).unwrap();
    refused(&mut s, "F-188", |s| s.history_rollback(None, Some("end")));
    s.param_set("y", &v(12.)).unwrap();
    s.history_rollback(None, Some("end")).unwrap();
    assert_eq!(faces(&mut s, r.body), 18);
}

/// D2-4 (R4-4): a stored face selection keeps all its faces. The top and the four fillet faces copied: QymCAD 0.2
/// builds the copy as the top alone (2547.19 -> 2400 mm², no word) once the fillet is suppressed; refused.
#[test]
fn d2_4_an_edit_that_leaves_a_face_copy_fewer_faces_is_refused() {
    let (mut s, _) = plate();
    let (round, _) = s.fillet(None, &Sel::Along { dir: [0., 0., 1.], tol_deg: 1. }, &v(2.), None).unwrap();
    let mut ids = s.select_body(None, Element::Faces, &Sel::Kind(SelectionKind::Cylinder)).unwrap().1;
    ids.extend(s.select_body(None, Element::Faces, &up()).unwrap().1);
    let (copy, picked, _) = s.face_copy(None, &Sel::Ids(ids), None).unwrap();
    assert_eq!(picked.len(), 5);
    refused(&mut s, "the edit leaves 1 of the 5 faces this face_copy stored", |s| s.feature_suppress(round, true));
    // Picked again on what is left, the suppression goes through.
    s.repick_face_copy(copy, &up()).unwrap();
    s.feature_suppress(round, true).unwrap();
}

/// D2-4: the same for a Patch: the outer rim of a shelled box with a chamfered corner (5 edges); with the chamfer
/// suppressed QymCAD 0.2 spans the 4 edges left (1195.5 -> 1200 mm²) without a word; refused as the brief rules.
#[test]
fn d2_4_an_edit_that_leaves_a_patch_fewer_edges_is_refused() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&super::golden_stage4a_body::xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(serde_json::json!({"cx":0,"cy":0,"w":40,"h":30})).unwrap()).unwrap();
    s.extrude(&serde_json::from_value(serde_json::json!({"sketch":sk,"height":20,"op":"new_body"})).unwrap()).unwrap();
    let t = s.topology(None, false).unwrap();
    let corner: Vec<TopoId> =
        t.edges.iter().filter(|e| e.a[0] > 19.9 && e.b[0] > 19.9 && e.a[1] > 14.9 && e.b[1] > 14.9).map(|e| e.id).collect();
    let (bevel, _) = s
        .chamfer_ex(&Chamfer {
            body: None,
            edges: Sel::Ids(corner),
            dist: v(3.),
            d2: None,
            angle: None,
            reference_face: None,
            flip: false,
            name: None,
        })
        .unwrap();
    s.shell_with_selection(None, &up(), &v(2.), Default::default(), None).unwrap();
    let t = s.topology(None, false).unwrap();
    let rim: Vec<_> = t.edges.iter().filter(|e| (e.a[2] - 20.).abs() < 1e-6 && (e.b[2] - 20.).abs() < 1e-6).collect();
    let out = |p: [f64; 3]| p[0].abs() > 19.9 || p[1].abs() > 14.9;
    let outer: Vec<TopoId> = rim.iter().filter(|e| out(e.a) && out(e.b)).map(|e| e.id).collect();
    assert_eq!((rim.len(), outer.len()), (10, 5));
    let (lid, picked, _) = s.patch(None, &Sel::Ids(outer), false, None).unwrap();
    assert_eq!(picked.len(), 5);
    close(s.result_bodies().iter().find(|b| b.id == lid).unwrap().area, 1195.5, 1e-6);
    refused(&mut s, "the edit leaves 4 of the 5 edges this patch stored", |s| s.feature_suppress(bevel, true));
}

/// A sheet `at` mm off the plate's top (offset_surface of the top, `lift`), thickened by 2 on its top face: QymCAD 0.2
/// welds the plate into the plate's solid (`ThickenJoin::Into`).
fn thicken_sheet(lift: f64) -> (Session, Id) {
    let (mut s, _) = plate();
    s.param_set("lift", &v(lift)).unwrap();
    let (sheet, _, _) = s.offset_surface(None, &up(), &e("lift"), None).unwrap();
    let before = snap(&s);
    let made = s.thicken(Some(sheet.into()), &up(), &v(2.), None);
    eprintln!(
        "thicken of a sheet {lift} off the top: {:?} {:?}",
        made.as_ref().map(|_| ()).map_err(|e| e.to_string()),
        s.info().bodies.iter().map(|b| (b.id, b.sheet, b.volume, b.bbox)).collect::<Vec<_>>()
    );
    eprintln!("warnings {:?}", s.info().warnings);
    assert!(made.is_err(), "the thicken is refused");
    assert_eq!(snap(&s), before);
    (s, sheet)
}

/// D2-11 (R4-11, samples note 9): a sheet inside the plate (4 below its top) thickened into it adds no material: the
/// plate is the same 28800 mm³; refused.
#[test]
fn d2_11_a_thicken_that_adds_no_material_is_refused() {
    let (mut s, _) = thicken_sheet(-4.);
    let error = s.undo().map(|u| u.call.unwrap().tool).unwrap();
    assert_eq!(error, "offset_surface");
}

/// D2-11: a sheet 8 mm above the plate thickened: one body of two separate lumps (its box spans the gap); refused.
#[test]
fn d2_11_a_thicken_that_leaves_two_lumps_is_refused() {
    let (mut s, sheet) = thicken_sheet(8.);
    // An edit that brings a good thicken there is refused the same way.
    s.param_set("lift", &v(0.)).unwrap_or_else(|e| panic!("{e}"));
    let (plate_on, _) = s.thicken(Some(sheet.into()), &up(), &v(2.), None).unwrap();
    close(s.result_bodies().iter().find(|b| b.id == plate_on).unwrap().volume.unwrap(), 28800. + 2400. * 2., 1e-6);
    refused(&mut s, "separate", |s| s.param_set("lift", &v(8.)));
    refused(&mut s, "no material", |s| s.param_set("lift", &v(-4.)));
}

/// D2-13 (R4-13): a Trim whose cutter a later operation consumed (a fillet of the cutter) takes a new `keep` alone.
#[test]
fn d2_13_a_new_keep_alone_needs_no_live_cutter() {
    let (mut s, _) = plate();
    let (lid, _, _) = s.face_copy(None, &up(), None).unwrap();
    let sk = s.sketch_create(&super::golden_stage4a_body::xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(serde_json::json!({"cx":30,"cy":0,"w":60,"h":200})).unwrap()).unwrap();
    let cutter = s.extrude(&serde_json::from_value(serde_json::json!({"sketch":sk,"height":30,"op":"new_body"})).unwrap()).unwrap().0;
    let (left, _) = s.trim(lid.into(), cutter.into(), [-15., 0., 12.], None).unwrap();
    s.fillet(Some(cutter), &Sel::Along { dir: [0., 0., 1.], tol_deg: 1. }, &v(1.), None).unwrap();
    assert!(s.result_bodies().iter().all(|b| b.id != cutter), "the cutter is consumed by the fillet");
    s.repick_trim(left, None, None, Some([15., 0., 12.])).unwrap();
    let kept = s.result_bodies().into_iter().find(|b| b.id == left).unwrap();
    close(kept.area, 1200., 1e-6);
    close(kept.bbox[0], 0., 1e-4);
    // A cutter named anew must still be live.
    refused(&mut s, "consumed by a later feature", |s| s.repick_trim(left, None, Some(cutter.into()), None));
}

/// A 24-gon prism mesh r 10 h 10 written as STL and imported: the mesh body.
fn prism_mesh(s: &mut Session, name: &str) -> Id {
    let path = dir(name).join("prism.stl");
    let mut out = String::from("solid t\n");
    for i in 0..24 {
        let (a, b) = (i as f64 * std::f64::consts::TAU / 24., (i + 1) as f64 * std::f64::consts::TAU / 24.);
        let at = |t: f64, z: f64| [10. * t.cos(), 10. * t.sin(), z];
        for [p, q, r] in [
            [[0., 0., 0.], at(b, 0.), at(a, 0.)],
            [[0., 0., 10.], at(a, 10.), at(b, 10.)],
            [at(a, 0.), at(b, 0.), at(b, 10.)],
            [at(a, 0.), at(b, 10.), at(a, 10.)],
        ] {
            out += " facet normal 0 0 0\n  outer loop\n";
            for [x, y, z] in [p, q, r] {
                out += &format!("   vertex {x} {y} {z}\n");
            }
            out += "  endloop\n endfacet\n";
        }
    }
    std::fs::write(&path, out + "endsolid t\n").unwrap();
    s.import_mesh(&path, None, None, 1.0, None).unwrap().pieces[0].body
}

/// D2-9 (R4-9): the creation of a recognised solid is not refused for errors other nodes already had: a document whose
/// plate does not build (its width doctored to 0, as a file can come) takes a recognition of a mesh beside it.
#[test]
fn d2_9_an_old_error_elsewhere_does_not_refuse_a_recognition() {
    let (mut s, _) = plate();
    let saved = crate::scratch::path("d2-9-broken.qcad");
    s.save_with_overwrite(Some(&saved), false, false).unwrap();
    let mut bundle = qymcad_io::read_bundle(&std::fs::read(&saved).unwrap(), &qymcad_io::ReadLimits::STANDARD).unwrap();
    for param in bundle.document.params.values_mut() {
        param.value = qymcad_doc::Value::typed(qymcad_doc::ValueInput::Literal(0.));
    }
    bundle.cache = None;
    let doctored = crate::scratch::path("d2-9-broken-doctored.qcad");
    std::fs::write(&doctored, qymcad_io::write_bundle(&bundle, None).unwrap()).unwrap();
    let (mut s, report) = Session::open(&doctored).unwrap();
    assert!(!report.errors.is_empty(), "the plate does not build");
    let mesh = prism_mesh(&mut s, "d2-9-old-error");
    let (made, _) = s.recognise_mesh(Some(mesh), MeshRecogniseMode::Exact, &v(1.), &v(30.), &v(0.), None).unwrap();
    assert_eq!((made.faces, made.solids, made.shells), (3, 1, 1));
    close(made.volume, 3141.5926632263363, 1e-6);
}

/// D2-9: the solid check runs on every rebuild of the node; honest edits of `tol`, `sharp` and `simplify` pass it (none of
/// these gave QymCAD 0.2 an open result on the 24-gon prism: sharp 5 gives 26 faces 3105.83, simplify 10 gives 8 faces
/// 1276.29; the open result itself was not reached by an edit, so its refusal is not shown here).
#[test]
fn d2_9_honest_edits_of_a_recognition_pass_the_solid_check() {
    let mut s = Session::new_part().unwrap();
    let mesh = prism_mesh(&mut s, "d2-9-edits");
    for (p, x) in [("rt", 1.), ("rs", 30.), ("rz", 0.)] {
        s.param_set(p, &v(x)).unwrap();
    }
    let (made, _) = s.recognise_mesh(Some(mesh), MeshRecogniseMode::Exact, &e("rt"), &e("rs"), &e("rz"), None).unwrap();
    for (p, x, faces) in [("rt", 0.1, 3), ("rt", 1000., 3), ("rs", 5., 26), ("rs", 30., 3), ("rz", 10., 8), ("rz", 3., 26)] {
        s.param_set(p, &v(x)).unwrap();
        assert_eq!(s.topology(Some(made.feature.into()), false).unwrap().faces.len(), faces, "{p} = {x}");
    }
}

/// D2-15 (R4, question (d)): a defect a document already holds is no new one when an edit changes its numbers. The
/// plate with a pocket 3 deep from below, split by XY at 5; the file holds the split moved to 11.999999 (F-187: it divides
/// no face, "11 faces before and 11 after"). Suppressing the pocket makes it "6 before and 6 after": the same old defect.
#[test]
fn d2_15_the_changed_numbers_of_an_old_defect_are_not_a_new_one() {
    let (mut s, _) = plate();
    let sk = s.sketch_create(&super::golden_stage4a_body::xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(serde_json::json!({"cx":0,"cy":0,"w":10,"h":10})).unwrap()).unwrap();
    let pocket = s.extrude(&serde_json::from_value(serde_json::json!({"sketch":sk,"height":3,"op":"cut"})).unwrap()).unwrap().0;
    let split = s.split_face(&SplitFaceOptions { body: None, plane: super::golden_stage4a_body::xy(), offset: v(5.), name: None }).unwrap();
    let saved = crate::scratch::path("d2-15-split.qcad");
    s.save_with_overwrite(Some(&saved), false, false).unwrap();
    let mut bundle = qymcad_io::read_bundle(&std::fs::read(&saved).unwrap(), &qymcad_io::ReadLimits::STANDARD).unwrap();
    for node in bundle.document.timeline.nodes.values_mut() {
        if let qymcad_doc::FeatureKind::SplitFace(spec) = &mut node.kind {
            spec.offset = qymcad_doc::Value::typed(qymcad_doc::ValueInput::Literal(11.999999));
        }
    }
    bundle.cache = None;
    let doctored = crate::scratch::path("d2-15-split-doctored.qcad");
    std::fs::write(&doctored, qymcad_io::write_bundle(&bundle, None).unwrap()).unwrap();
    let (mut s, _) = Session::open(&doctored).unwrap();
    assert_eq!(s.topology(Some(split.feature.into()), false).unwrap().faces.len(), 11, "the split divides nothing");
    s.feature_suppress(pocket, true).unwrap();
    assert_eq!(s.topology(Some(split.feature.into()), false).unwrap().faces.len(), 6);
    // A split that newly divides nothing is still refused: golden_stage6b_surfaces::split_face_cuts_every_face_and_refuses_….
}

/// D2-12 (R4-12): the app's warning of the products a model file brought in empty reaches the answer. OCCT 7.9 wrote the
/// assembly of a 10 mm box and an empty compound (DRAW `compound b1 e c`, `WriteStep`): the box lands, the empty
/// sub-assembly does not, and QymCAD 0.2 says so on its board ("Not read: …").
#[test]
fn d2_12_the_apps_word_of_products_left_out_reaches_the_answer() {
    let path = dir("d2-12").join("mixed.step");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/one-solid-one-empty-product.stp"), &path).unwrap();
    let mut s = Session::new_part().unwrap();
    let imported = s.import(&path, 1.0, None, None).unwrap();
    assert_eq!(imported.bodies.len(), 1, "{imported:?}");
    close(imported.bodies[0].volume, 1000., 1e-6);
    assert!(imported.warnings.iter().any(|w| w.message.starts_with("Not read: ")), "{:?}", imported.warnings);
}

/// D2-7 (R4-7): QymCAD 0.2's 3MF reader spends its triangle budget per placement but lays each placement's vertices
/// first and counts none of them, so a file of 3 KB whose object of 1000 vertices and 1 triangle is placed 2^10 times by
/// nested components reads as 1024 triangles over 1 024 000 vertices (a 1.3 KB file read as 6 553 600 vertices in a
/// probe). The server refuses such a read before the app's own import builds it a second time.
#[test]
fn d2_7_vertices_multiplied_by_instances_are_refused_before_the_import() {
    let path = dir("d2-7").join("instanced.3mf");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/instanced-vertices.3mf"), &path).unwrap();
    let mut s = Session::new_part().unwrap();
    refused(&mut s, "1024 triangles over 1024000 vertices", |s| s.import_mesh(&path, None, None, 1.0, None));
}

/// D2-8 (R4-8): a mesh's side files are its material libraries (OBJ `mtllib`) and buffers (glTF): a file of any other
/// kind that it names is neither read nor embedded in the document, a name read twice is kept once, and the answer lists
/// the files embedded. `notes.txt` stands for any file beside the mesh; this test made it.
#[test]
fn d2_8_only_the_mesh_s_own_side_files_are_embedded_and_they_are_listed() {
    let folder = dir("d2-8");
    std::fs::write(folder.join("notes.txt"), "newmtl private\nKd 1 0 0\n").unwrap();
    std::fs::write(folder.join("paint.mtl"), "newmtl red\nKd 1 0 0\n").unwrap();
    let obj = "mtllib notes.txt\nmtllib paint.mtl\nmtllib paint.mtl\nv 0 0 0\nv 10 0 0\nv 0 10 0\nv 0 0 10\nusemtl red\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n";
    let path = folder.join("tet.obj");
    std::fs::write(&path, obj).unwrap();
    let mut s = Session::new_part().unwrap();
    let made = s.import_mesh(&path, None, None, 1.0, None).unwrap();
    assert_eq!(made.side_files, ["paint.mtl"]);
    assert!(made.warnings.iter().any(|w| w.message.contains("`notes.txt`") && w.message.contains("not read")), "{:?}", made.warnings);
    let saved = crate::scratch::path("d2-8.qcad");
    s.save_with_overwrite(Some(&saved), false, false).unwrap();
    let bundle = qymcad_io::read_bundle(&std::fs::read(&saved).unwrap(), &qymcad_io::ReadLimits::STANDARD).unwrap();
    let embedded: Vec<String> = bundle.document.sources.values().flat_map(|source| source.side.iter().map(|f| f.name.clone())).collect();
    assert_eq!(embedded, ["paint.mtl"]);
}

/// D2-10 (R4-10): the faces of a split are read inside its call. A failing read could not be brought about through the
/// public API (не воспроизвелось); this pins what the move must keep: the counts come with the result, and one undo takes
/// the split back whole.
#[test]
fn d2_10_a_split_answers_its_faces_and_undoes_in_one_step() {
    let (mut s, _) = plate();
    let before = snap(&s);
    let made = s.split_face(&SplitFaceOptions { body: None, plane: super::golden_stage4a_body::xy(), offset: v(5.), name: None }).unwrap();
    assert_eq!((made.faces.before, made.faces.after), (6, 10));
    assert_eq!(made.added_faces.len(), 4);
    s.undo().unwrap();
    assert_eq!(snap(&s), before);
}
