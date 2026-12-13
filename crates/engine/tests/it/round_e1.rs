//! Round E, group 1, engine side: the findings of review R7 on the memory of splits, the checks at the call boundary
//! and the re-picks of stored references. Each test names its finding.

use super::golden_stage4a_body::{block, close, n, rect, snap, xy};
use qymcad_engine::*;
use serde_json::json;

fn up() -> Sel {
    Sel::Facing { dir: [0., 0., 1.], tol_deg: 1. }
}
fn e(s: &str) -> Num {
    Num::Expr(s.into())
}
fn err<T: std::fmt::Debug>(r: Result<T>) -> String {
    r.unwrap_err().to_string()
}
fn clean(s: &Session) {
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
}

/// R7-6: a Trim whose cutter stands past the rollback marker takes a new `keep` without a panic: the owner of the
/// stored cutter is read from its maker's record. Back at the end, the other piece is kept.
#[test]
fn r7_6_a_new_keep_with_the_cutter_past_the_marker_does_not_panic() {
    let mut s = Session::new_part().unwrap();
    let plate = block(&mut s, 60., 40., 12.);
    let (lid, _, _) = s.face_copy(Some(plate.into()), &up(), None).unwrap();
    let sk = rect(&mut s, &xy(), 30., 0., 60., 200.);
    let cutter = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":30,"op":"new_body"})).unwrap()).unwrap().0;
    let (left, _) = s.trim(lid.into(), cutter.into(), [-15., 0., 12.], None).unwrap();
    s.history_rollback(Some(lid), None).unwrap();
    s.repick_trim(left, None, None, Some([15., 0., 12.])).unwrap();
    s.history_rollback(None, Some("end")).unwrap();
    clean(&s);
    let kept = s.result_bodies().into_iter().find(|b| b.id == left).unwrap();
    close(kept.area, 1200., 1e-6);
    close(kept.bbox[0], 0., 1e-4);
}

/// R7-6, the neighbours: the same `Stored` branch of Replace face, Patch, Face copy and Offset surface with their
/// stored source past the marker gives an ordinary answer (a refusal or a change), never a panic.
#[test]
fn r7_6_the_neighbours_re_picked_past_the_marker_answer_without_a_panic() {
    let mut s = Session::new_part().unwrap();
    let plate = block(&mut s, 60., 40., 12.);
    let (low, _, _) = s.offset_surface(Some(plate.into()), &up(), &n(-4.), None).unwrap();
    let (copy, _, _) = s.face_copy(Some(plate.into()), &up(), None).unwrap();
    let (cut, _, _) = s.surface_replace(Some(plate.into()), &up(), low.into(), None).unwrap();
    s.history_rollback(Some(plate), None).unwrap();
    let answers = [
        s.repick_surface_replace(cut, Some(&up()), None).map(drop).map_err(|e| e.to_string()),
        s.repick_surface_replace(cut, None, Some(low.into())).map(drop).map_err(|e| e.to_string()),
        s.repick_face_copy(copy, &up()).map(drop).map_err(|e| e.to_string()),
        s.repick_offset_surface(low, &up()).map(drop).map_err(|e| e.to_string()),
    ];
    // The stored faces and the stored source past the marker: refused or changed, as the app takes them.
    assert!(answers[1].as_ref().is_err_and(|e| e.contains("not found: body")), "{answers:?}");
    s.history_rollback(None, Some("end")).unwrap();
    clean(&s);

    // Stitch (its sheets always named by the call) and Patch (its stored rim) past the marker.
    let mut s = Session::new_part().unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 40., 30.);
    let box_ = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":20,"op":"new_body"})).unwrap()).unwrap().0;
    let (top, _, _) = s.face_copy(Some(box_.into()), &up(), None).unwrap();
    let (front, _, _) = s.face_copy(Some(box_.into()), &Sel::Facing { dir: [0., -1., 0.], tol_deg: 1. }, None).unwrap();
    let (skin, _) = s.stitch(&[top.into(), front.into()], &n(0.01), None).unwrap();
    s.shell_with_selection(Some(box_.into()), &up(), &n(2.), Default::default(), None).unwrap();
    let rim: Vec<TopoId> = s
        .topology(None, false)
        .unwrap()
        .edges
        .iter()
        .filter(|e| {
            e.a[2] == 20. && e.b[2] == 20. && (e.a[0].abs() > 19.9 || e.a[1].abs() > 14.9) && (e.b[0].abs() > 19.9 || e.b[1].abs() > 14.9)
        })
        .map(|e| e.id)
        .collect();
    assert_eq!(rim.len(), 4);
    let (lid, _, _) = s.patch(None, &Sel::Ids(rim.clone()), false, None).unwrap();
    s.history_rollback(Some(box_), None).unwrap();
    let answers = [
        s.repick_stitch(skin, &[top.into(), front.into()]).map(drop).map_err(|e| e.to_string()),
        s.repick_patch(lid, Some(&Sel::Ids(rim)), None).map(drop).map_err(|e| e.to_string()),
        s.repick_patch(lid, None, Some(true)).map(drop).map_err(|e| e.to_string()),
    ];
    assert!(answers[0].is_err() && answers[1].is_err(), "{answers:?}");
    s.history_rollback(None, Some("end")).unwrap();
}

/// The cube [0, 10]³ split by a datum plane through the origin with the normal (1, 1, 1)/√3 (tilted −45° about X, then
/// asin(1/√3) about the tilted Y), moved by `o` along it: the plane x + y + z = o·√3.
fn tilted_split(s: &mut Session, o: f64) -> Id {
    s.param_set("o", &n(o)).unwrap();
    let sk = rect(s, &xy(), 5., 5., 10., 10.);
    let cube = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"new_body"})).unwrap()).unwrap().0;
    let tilt_y = (1f64 / 3f64.sqrt()).asin().to_degrees();
    let plane = s.plane_offset_tilt(&xy(), &n(0.), &n(-45.), &n(tilt_y), &n(0.), None).unwrap().0;
    let options = SplitOptions { body: Some(cube.into()), plane: PlaneRef::Plane(plane), offset: e("o"), name: None, piece_names: None };
    s.split(&options).unwrap().feature
}

/// R7-7: the side of a piece is read from the piece itself, not from the middle of its box. At x + y + z = 2.5 the
/// corner tetrahedron (box [0, 2.5]³, its middle at sum 3.75) stands below; the plane moved to x + y + z = 16 keeps the
/// lower piece in slot 0 (its box now the whole cube, its middle at sum 15): an honest move passes. Volumes: the corner
/// 2.5³/6; below 16, 1000 less the far part above it, which is (14³ − 3·4³)/6 by the cube's symmetry.
#[test]
fn r7_7_a_tilted_split_moved_through_the_cube_keeps_its_sides() {
    let mut s = Session::new_part().unwrap();
    let root3 = 3f64.sqrt();
    tilted_split(&mut s, 2.5 / root3);
    let volumes = |s: &Session| s.result_bodies().iter().map(|b| (b.slot, b.volume.unwrap())).collect::<Vec<_>>();
    let at = volumes(&s);
    assert_eq!(at.len(), 2);
    close(at[0].1, 2.5f64.powi(3) / 6., 1e-6);
    s.param_set("o", &n(16. / root3)).unwrap();
    clean(&s);
    let far = (14f64.powi(3) - 3. * 4f64.powi(3)) / 6.;
    let moved = volumes(&s);
    close(moved[0].1, 1000. - far, 1e-6);
    close(moved[1].1, far, 1e-6);
    s.param_set("o", &n(2.5 / root3)).unwrap();
    close(volumes(&s)[0].1, at[0].1, 1e-9);
}

/// The 20 × 16 × 10 ruled tube sheet (a surface loft between two rectangles), alone in its Part.
fn tube(s: &mut Session) -> Id {
    let low = rect(s, &xy(), 0., 0., 20., 16.);
    let top = s.plane_offset_tilt(&xy(), &n(10.), &n(0.), &n(0.), &n(0.), None).unwrap().0;
    let high = rect(s, &PlaneRef::Plane(top), 0., 0., 20., 16.);
    let sections = vec![LoftSection { sketch: low, profile: None }, LoftSection { sketch: high, profile: None }];
    s.loft(&Loft { sections, ruled: true, op: Op::NewBody, target: None, surface: true, name: None }).unwrap().0
}

/// R7-8: a thicken of a sheet a profile cut made (a Prism node whose body is a sheet) takes a sheet's thickness on
/// `dimension_set`, as `thicken` itself does: −1 → −2 is taken. Past the marker (the sheet not built) the Prism's
/// operand says it, and the edit is checked again when the marker comes back.
#[test]
fn r7_8_dimension_set_reads_a_holed_sheet_as_a_sheet() {
    let mut s = Session::new_part().unwrap();
    let sheet = tube(&mut s);
    let sk = rect(&mut s, &PlaneRef::Base(BaseName::YZ), 0., 5., 4., 4.);
    let cut: Extrude = serde_json::from_value(json!({"sketch":sk,"height":30,"op":"cut"})).unwrap();
    let (holed, _) = s.extrude_body(&cut, Some(sheet.into())).unwrap();
    let b = s.result_bodies().into_iter().find(|b| b.id == holed).unwrap();
    assert!(b.sheet, "{b:?}");
    let (plate, _) = s.thicken(Some(holed.into()), &Sel::Facing { dir: [1., 0., 0.], tol_deg: 1. }, &n(-1.), None).unwrap();
    let target = DimensionTarget::Feature { feature: plate, key: "thickness".into() };
    s.dimension_set(&target, Some(&n(-2.)), None).unwrap();
    clean(&s);
    // Past the marker: the holed sheet is not built, its maker's operand (the tube) says it is a sheet.
    s.history_rollback(Some(sheet), None).unwrap();
    s.dimension_set(&target, Some(&n(-1.5)), None).unwrap();
    s.history_rollback(None, Some("end")).unwrap();
    clean(&s);
    // A solid's thicken still refuses a negative thickness.
    let mut s = Session::new_part().unwrap();
    block(&mut s, 20., 20., 10.);
    let (grown, _) = s.thicken(None, &up(), &n(2.), None).unwrap();
    let target = DimensionTarget::Feature { feature: grown, key: "thickness".into() };
    let error = err(s.dimension_set(&target, Some(&n(-2.)), None));
    assert!(error.contains("thick"), "{error}");
}

/// R7-11: a profile cut that trims a corner off a 10 m × 10 m sheet (9998 mm: a sketch rectangle is at most 10000)
/// leaves one face and four edges (QymCAD lists the two shortened edges, not the cut's own), the same box, and removes
/// less than the old area tolerance (1e-9 of 1e8 mm² = 0.1 mm²): 1e-6 and 1e-3 mm². It cut, and passes. A cut beside
/// the sheet is still refused (`r7_11_a_cut_beside_a_large_sheet_is_still_refused`, `d2_5_...`).
#[test]
fn r7_11_a_corner_trimmed_off_a_large_sheet_is_a_cut() {
    for removed in [1e-6f64, 1e-3] {
        let mut s = Session::new_part().unwrap();
        let plate = block(&mut s, 9998., 9998., 10.);
        let (lid, _, _) = s.face_copy(Some(plate.into()), &up(), None).unwrap();
        let area = |s: &Session| s.result_bodies().into_iter().find(|b| b.sheet).unwrap().area;
        close(area(&s), 9998. * 9998., 1e-3);
        // A triangle whose long side runs along x + y = 9998 − leg past the corner (4999, 4999): a corner of legs `leg`.
        let leg = (2. * removed).sqrt();
        let sk = s.sketch_create(&xy(), None).unwrap();
        let corner = [(4989. - leg, 5009.), (5009., 4989. - leg), (5100., 5100.)];
        let points = corner.into_iter().map(|(x, y)| Xy(n(x), n(y))).collect();
        s.sketch_polyline(sk, &PolylineSpec { points, closed: true, construction: false, dimensioned: false }).unwrap();
        let cut: Extrude = serde_json::from_value(json!({"sketch":sk,"height":30,"op":"cut"})).unwrap();
        let made = s.extrude_body(&cut, Some(lid.into())).map(drop).map_err(|e| e.to_string());
        assert!(made.is_ok(), "{removed} mm²: {made:?}");
        let sheet = s.result_bodies().into_iter().find(|b| b.sheet).unwrap();
        close(sheet.area, 9998. * 9998. - removed, 1e-3);
        assert_eq!(s.topology(Some(sheet.id.into()), false).unwrap().faces.len(), 1);
    }
}

/// R7-11, the refusal kept: the same sheet and a cut beside it.
#[test]
fn r7_11_a_cut_beside_a_large_sheet_is_still_refused() {
    let mut s = Session::new_part().unwrap();
    let plate = block(&mut s, 9998., 9998., 10.);
    let (lid, _, _) = s.face_copy(Some(plate.into()), &up(), None).unwrap();
    let sk = rect(&mut s, &xy(), 5100., 0., 100., 100.);
    let cut: Extrude = serde_json::from_value(json!({"sketch":sk,"height":30,"op":"cut"})).unwrap();
    let before = snap(&s);
    let error = err(s.extrude_body(&cut, Some(lid.into())));
    assert!(error.contains("does not touch the sheet"), "{error}");
    assert_eq!(snap(&s), before);
}

/// The U-shaped body of F-100 (legs `r - 10` and 10 tall on a 20 x 10 base), as `findings_recheck::split_u_body`
/// builds it, before the split.
fn u_body(s: &mut Session) -> Id {
    s.param_set("r", &n(22.)).unwrap();
    let base = rect(s, &xy(), 0., 5., 20., 10.);
    s.extrude(&serde_json::from_value(json!({"sketch":base,"height":10,"op":"new_body"})).unwrap()).unwrap();
    let mut last = 0;
    for (cx, cy, h) in [(n(-8.), n(15.), n(10.)), (n(8.), e("(r+10)/2"), e("r-10"))] {
        let sk = s.sketch_create(&xy(), None).unwrap();
        s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":cx,"cy":cy,"w":4,"h":h})).unwrap()).unwrap();
        last = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"add"})).unwrap()).unwrap().0;
    }
    last
}

/// The split of the U body at y 15 into three pieces (`r` 22 → 18 swaps the two above the plane, F-100; 24 keeps them).
fn split_u(s: &mut Session, body: Id) -> Id {
    let plane = PlaneRef::Base(BaseName::XZ);
    let r = s.split(&SplitOptions { body: Some(body.into()), plane, offset: n(15.), name: None, piece_names: None }).unwrap();
    assert_eq!(r.pieces.len(), 3);
    r.feature
}

/// R7-2: a split made inside a batch (one server call: `begin_tool_edit` … `finish_tool_edit`, as the MCP `batch` runs
/// its steps), switched off, its source edited and switched on again within the same batch is judged against the
/// pieces it had when made: the swap of F-100 is refused at that step, and the whole batch is taken back.
#[test]
fn r7_2_a_split_made_inside_a_batch_is_checked_when_it_comes_back() {
    let mut s = Session::new_part().unwrap();
    let body = u_body(&mut s);
    let before = snap(&s);
    let batch = s.begin_tool_edit().unwrap();
    let split = split_u(&mut s, body);
    s.feature_suppress(split, true).unwrap();
    s.param_set("r", &n(18.)).unwrap();
    let error = err(s.feature_suppress(split, false));
    assert!(error.contains("recreate the split for this change"), "{error}");
    s.finish_tool_edit(batch, false).unwrap();
    assert_eq!(snap(&s), before);
    // The same batch with an edit that keeps the pieces in place passes, and is one undo step.
    let batch = s.begin_tool_edit().unwrap();
    let split = split_u(&mut s, body);
    s.feature_suppress(split, true).unwrap();
    s.param_set("r", &n(24.)).unwrap();
    s.feature_suppress(split, false).unwrap();
    s.finish_tool_edit(batch, true).unwrap();
    clean(&s);
    assert_eq!(s.result_bodies().len(), 3);
    s.undo().unwrap();
    assert_eq!(snap(&s), before);
}

/// The U stock of the F-188 golden test (the base y 0..4, the arms up to y 20); `y` 10 is the Split faces offset.
fn u_stock(s: &mut Session) {
    let sk = s.sketch_create(&xy(), None).unwrap();
    let vertices = [(-10., 0.), (10., 0.), (10., 20.), (6., 20.), (6., 4.), (-6., 4.), (-6., 20.), (-10., 20.)];
    let points = vertices.into_iter().map(|(x, y)| Xy(n(x), n(y))).collect();
    s.sketch_polyline(sk, &PolylineSpec { points, closed: true, construction: false, dimensioned: true }).unwrap();
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"new_body"})).unwrap()).unwrap();
    s.param_set("y", &n(10.)).unwrap();
}

/// R7-2, Split faces: made, switched off, moved below the notch and switched on within one batch: the faces it would
/// cut are compared with those it cut when made (F-188), refused; the batch is taken back.
#[test]
fn r7_2_a_split_faces_made_inside_a_batch_does_not_forget_what_it_cut() {
    let mut s = Session::new_part().unwrap();
    u_stock(&mut s);
    let before = snap(&s);
    let batch = s.begin_tool_edit().unwrap();
    let options = SplitFaceOptions { body: None, plane: PlaneRef::Base(BaseName::XZ), offset: e("y"), name: None };
    let made = s.split_face(&options).unwrap();
    assert_eq!((made.faces.before, made.faces.after), (10, 18));
    s.feature_suppress(made.feature, true).unwrap();
    s.param_set("y", &n(2.)).unwrap();
    let error = err(s.feature_suppress(made.feature, false));
    assert!(error.contains("F-188"), "{error}");
    s.finish_tool_edit(batch, false).unwrap();
    assert_eq!(snap(&s), before);
}

/// R7-3: a switched-off split whose source was edited, deleted and brought back by undo comes back with the pieces it
/// was checked with: switching it on after the swap of F-100 is refused, as before the deletion.
#[test]
fn r7_3_a_split_brought_back_by_undo_keeps_its_last_pieces() {
    let mut s = Session::new_part().unwrap();
    let body = u_body(&mut s);
    let split = split_u(&mut s, body);
    s.feature_suppress(split, true).unwrap();
    s.param_set("r", &n(18.)).unwrap();
    s.feature_delete(split, false).unwrap();
    // Undo, redo the deletion and undo it again: each side of the call keeps its memory.
    s.undo().unwrap();
    s.redo().unwrap();
    s.undo().unwrap();
    let error = err(s.feature_suppress(split, false));
    assert!(error.contains("recreate the split for this change"), "{error}");
    s.param_set("r", &n(24.)).unwrap();
    s.feature_suppress(split, false).unwrap();
    clean(&s);
}

/// R7-3, the other way: a file opened with a switched-off split the server never saw built; an edit made past it and
/// undone leaves the document as opened, so switching the split on is judged as right after the opening: it passes.
#[test]
fn r7_3_an_undone_edit_past_an_unseen_split_leaves_no_mark() {
    let mut s = Session::new_part().unwrap();
    let body = u_body(&mut s);
    let split = split_u(&mut s, body);
    s.feature_suppress(split, true).unwrap();
    let path = crate::scratch::path("r7-3-unseen-split.qcad");
    s.save_with_overwrite(Some(&path), false, false).unwrap();
    let (mut opened, report) = Session::open(&path).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    opened.param_set("r", &n(24.)).unwrap();
    opened.undo().unwrap();
    opened.feature_suppress(split, false).unwrap();
    clean(&opened);
    assert_eq!(opened.result_bodies().len(), 3);
    // An edit kept past it still marks it: switching on is refused, as D3-7 rules.
    let (mut opened, _) = Session::open(&path).unwrap();
    opened.param_set("r", &n(24.)).unwrap();
    let error = err(opened.feature_suppress(split, false));
    assert!(error.contains("comes back after edits made while it was not built"), "{error}");
    std::fs::remove_file(path).unwrap();
}

/// R7-4 (not changed, documented on `Session::redo`): a call refused after its native step clears the redo branch.
#[test]
fn r7_4_a_refused_call_clears_the_redo_branch() {
    let mut s = Session::new_part().unwrap();
    s.param_set("w", &n(10.)).unwrap();
    block(&mut s, 20., 20., 10.);
    s.param_set("w", &n(12.)).unwrap();
    s.undo().unwrap();
    let sk = rect(&mut s, &xy(), 100., 100., 5., 5.);
    let miss: Extrude = serde_json::from_value(json!({"sketch":sk,"height":5,"op":"cut"})).unwrap();
    assert!(s.extrude(&miss).is_err());
    assert_eq!(err(s.redo()), "invalid request: nothing to redo");
}

/// R7-9, honest edits: a sweep along the right edge and the notch's edge of a notched block (the D3-10 path). Each
/// pick is resolved alone now; edits that move or resize those edges keep both, and pass. (A pick carried to another
/// name of its edge, `CanonicalEdge`/`SameRecipe`, was not met by these edits: the names stayed.)
#[test]
fn r7_9_honest_edits_of_a_sweep_path_pass() {
    for (p, v, volume) in [("nw", 12., 72.), ("ny", 9., 69.), ("bl", 32., 71.), ("bw", 42., 70.), ("bh", 12., 70.)] {
        let mut s = Session::new_part().unwrap();
        for (k, d) in [("nw", 10.), ("bw", 40.), ("bh", 10.), ("ny", 10.), ("bl", 30.)] {
            s.param_set(k, &n(d)).unwrap();
        }
        let block_sk = s.sketch_create(&xy(), None).unwrap();
        s.sketch_rectangle(block_sk, &serde_json::from_value(json!({"cx":0,"cy":0,"w":"bw","h":"bl"})).unwrap()).unwrap();
        s.extrude(&serde_json::from_value(json!({"sketch":block_sk,"height":"bh","op":"new_body"})).unwrap()).unwrap();
        let sk = s.sketch_create(&xy(), None).unwrap();
        s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":"bw/2-nw/2","cy":"ny","w":"nw","h":10})).unwrap()).unwrap();
        let notched = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":"bh","op":"cut"})).unwrap()).unwrap().0;
        let t = s.topology(Some(notched.into()), false).unwrap();
        let top: Vec<_> = t.edges.iter().filter(|e| e.a[2] == 10. && e.b[2] == 10.).collect();
        let right = top.iter().find(|e| e.a[0] == 20. && e.b[0] == 20.).unwrap().id;
        let notch = top.iter().find(|e| e.a[1] == 5. && e.b[1] == 5.).unwrap().id;
        let rail = s.sketch_create(&PlaneRef::Base(BaseName::XZ), None).unwrap();
        s.sketch_rectangle(rail, &serde_json::from_value(json!({"cx":20,"cy":10,"w":1,"h":1})).unwrap()).unwrap();
        let path = SweepPath::Edges { body: Some(notched), edges: Sel::Ids(vec![right, notch]) };
        let (swept, _) = s.sweep(&Sweep { sketch: rail, profiles: None, path, op: Op::NewBody, target: None, name: None }).unwrap();
        s.param_set(p, &n(v)).unwrap_or_else(|e| panic!("{p} = {v}: {e}"));
        clean(&s);
        close(s.result_bodies().iter().find(|b| b.id == swept).unwrap().volume.unwrap(), volume, 1e-6);
    }
}
