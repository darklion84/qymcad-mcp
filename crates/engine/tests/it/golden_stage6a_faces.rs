//! Stage 6a face edits on the real kernel (draft, thicken, push_face, remove_face) with the 0.1.1 golden numbers:
//! success read from the session, refusals with rollback, undo, feature_delete, re-picks, dimensions and save/open.

use super::golden_stage4a_body::{close, lifecycle, refused, snap, xy};
use qymcad_engine::*;
use serde_json::json;
use std::f64::consts::PI;

const TOP: [f64; 3] = [0., 0., 1.];
const BOTTOM: [f64; 3] = [0., 0., -1.];

fn facing(dir: [f64; 3]) -> Sel {
    Sel::Facing { dir, tol_deg: 1. }
}
fn walls() -> Sel {
    Sel::Union(vec![facing([1., 0., 0.]), facing([-1., 0., 0.]), facing([0., 1., 0.]), facing([0., -1., 0.])])
}
fn e(s: &str) -> Num {
    Num::Expr(s.into())
}

/// A 20×20×h block on XY, h = 10 (a parameter): 4000.
fn block() -> (Session, Id) {
    let mut s = Session::new_part().unwrap();
    s.param_set("h", &10.0.into()).unwrap();
    let sk = s.sketch_create(&xy(), Some("profile")).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":0,"cy":0,"w":20,"h":20})).unwrap()).unwrap();
    let body = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":"h","op":"new_body"})).unwrap()).unwrap().0;
    the_volume(&s, 4000.);
    (s, body)
}

/// A cylinder r 10, 20 tall on XY.
fn cylinder() -> (Session, Id) {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &0.0.into(), &0.0.into(), &20.0.into(), false).unwrap();
    let body = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":20,"op":"new_body"})).unwrap()).unwrap().0;
    (s, body)
}

/// The one body of the document, read from the session, has volume `want`.
fn the_volume(s: &Session, want: f64) {
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
    let bodies = s.result_bodies();
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    close(bodies[0].volume.unwrap(), want, 1e-3);
}

/// `refused` (the words, the document unchanged, no undo step), then the step its check took back is redone.
pub(super) fn refused_here<T: std::fmt::Debug>(s: &mut Session, words: &str, op: impl FnOnce(&mut Session) -> Result<T>) {
    let before = snap(s);
    refused(s, words, op);
    s.redo().unwrap();
    assert_eq!(snap(s), before);
}

/// `lifecycle` (delete, undo, undo back to `before`), then the feature is redone.
pub(super) fn lifecycle_here(s: &mut Session, feature: Id, before: &str) {
    let built = snap(s);
    lifecycle(s, feature, before);
    s.redo().unwrap();
    assert_eq!(snap(s), built);
}

fn faces(s: &mut Session) -> usize {
    s.topology(None, false).unwrap().faces.len()
}

fn draft(faces: Sel, neutral: Sel, angle: Num, flip: bool) -> Draft {
    Draft { body: None, faces, neutral, angle, flip, name: None }
}

/// The 0.1.1 hand frustum of the 20×20 block drafted about its bottom: signed angle, negative narrows.
fn square_frustum(h: f64, angle_deg: f64) -> f64 {
    let a = 20.;
    let b = a + 2. * h * angle_deg.to_radians().tan();
    h / 3. * (a * a + b * b + a * b)
}

/// Save, open, compare bodies and named dimensions; the same parameter edit on both gives `want` on both.
fn reopened(s: &mut Session, tag: &str, param: &str, value: f64, want: f64) {
    let path = crate::scratch::path(&format!("stage6a-{tag}.qcad"));
    s.save_with_overwrite(Some(&path), false, false).unwrap();
    let (mut opened, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{tag}: {:?}", rebuild.errors);
    assert_eq!(format!("{:?}", opened.named_dimensions()), format!("{:?}", s.named_dimensions()), "{tag}");
    close(opened.result_bodies()[0].volume.unwrap(), s.result_bodies()[0].volume.unwrap(), 1e-6);
    s.param_set(param, &value.into()).unwrap();
    opened.param_set(param, &value.into()).unwrap();
    the_volume(s, want);
    the_volume(&opened, want);
}

/// Was: angle −5 narrowed the block to 3660.2510 (0.1.1 took a signed angle). Now: angle 5 with flip gives the same
/// frustum, angle 5 alone widens to 4360.1603: QymCAD 0.2 drafts only by a positive angle and leans by the pull.
#[test]
fn draft_matches_the_hand_frustum_follows_formulas_and_keeps_its_range() {
    let (mut s, _) = block();
    s.param_set("a", &5.0.into()).unwrap();
    let taper = Draft { name: Some("taper".into()), ..draft(walls(), facing(BOTTOM), e("a"), true) };
    let (feature, _) = s.draft(&taper).unwrap();
    the_volume(&s, square_frustum(10., -5.));
    close(square_frustum(10., -5.), 3660.2510, 1e-3);
    assert_eq!(s.node_name(feature), "taper");
    s.param_set("a", &3.0.into()).unwrap();
    the_volume(&s, square_frustum(10., -3.));
    s.param_set("h", &12.0.into()).unwrap();
    the_volume(&s, square_frustum(12., -3.));
    // The angle reaches dimension_set and named_dimensions as the number formulas read.
    let target = DimensionTarget::Feature { feature, key: "angle".into() };
    s.dimension_set(&target, Some(&e("a*2")), Some("lean")).unwrap();
    the_volume(&s, square_frustum(12., -6.));
    let lean = s.named_dimensions().into_iter().find(|d| d.name == "lean").unwrap();
    assert_eq!(lean.value, Some(6.));
    // The app's range 0 < angle <= 60, on direct values and on evaluated edits (`report.rs` range check).
    let built = snap(&s);
    for bad in [70., 0., -5.] {
        let error = s.param_set("a", &bad.into()).unwrap_err().to_string();
        assert!(error.contains("draft angle"), "{bad}: {error}");
        assert_eq!(snap(&s), built);
    }
    let error = s.dimension_set(&target, Some(&61.0.into()), None).unwrap_err().to_string();
    assert!(error.contains("draft angle"), "{error}");
    assert_eq!(snap(&s), built);
    let error = s.param_set("a", &31.0.into()).unwrap_err().to_string();
    assert!(error.contains("draft angle"), "a*2 = 62: {error}");
    assert_eq!(snap(&s), built);
    // Unflipped, the same angle widens the block.
    let (mut w, _) = block();
    w.draft(&draft(walls(), facing(BOTTOM), 5.0.into(), false)).unwrap();
    the_volume(&w, square_frustum(10., 5.));
    close(square_frustum(10., 5.), 4360.1603, 1e-3);
}

#[test]
fn draft_one_wall_and_a_cylinder_side_match_hand_values() {
    let (mut s, _) = block();
    s.draft(&draft(facing([1., 0., 0.]), facing(BOTTOM), 5.0.into(), false)).unwrap();
    the_volume(&s, 4000. + 0.5 * 10. * 10. * 5f64.to_radians().tan() * 20.);
    let (mut c, body) = cylinder();
    let side = c.topology(Some(body.into()), false).unwrap().faces.into_iter().find(|f| f.kind == FaceKind::Cylinder).unwrap().id;
    c.draft(&draft(Sel::Ids(vec![side]), facing(BOTTOM), 5.0.into(), false)).unwrap();
    let r2 = 10. + 20. * 5f64.to_radians().tan();
    let cone = PI * 20. / 3. * (100. + r2 * r2 + 10. * r2);
    the_volume(&c, cone);
    close(cone, 7446.7245, 1e-3);
}

#[test]
fn draft_refusals_undo_delete_repick_and_reopen() {
    let (mut s, _) = block();
    refused_here(&mut s, "not available in QymCAD 0.2", |s| s.draft(&draft(walls(), facing(BOTTOM), (-5.0).into(), false)));
    refused_here(&mut s, "draft angle", |s| s.draft(&draft(walls(), facing(BOTTOM), 61.0.into(), false)));
    refused_here(&mut s, "only the neutral face", |s| s.draft(&draft(facing(BOTTOM), facing(BOTTOM), 5.0.into(), false)));
    refused_here(&mut s, "parallel", |s| s.draft(&draft(facing(TOP), facing(BOTTOM), 5.0.into(), false)));
    s.param_set("a", &5.0.into()).unwrap();
    let with_a = snap(&s);
    let (feature, _) = s.draft(&draft(walls(), facing(BOTTOM), e("a"), true)).unwrap();
    the_volume(&s, square_frustum(10., -5.));
    // Re-pick: one wall about the top keeps the node; the history gains one step, undo takes it back.
    let (same, picked, _, _) = s.repick_draft(feature, &facing([1., 0., 0.]), Some(&facing(TOP))).unwrap();
    assert_eq!((same, picked.len()), (feature, 1));
    the_volume(&s, 4000. - 0.5 * 10. * 10. * 5f64.to_radians().tan() * 20.);
    s.undo().unwrap();
    the_volume(&s, square_frustum(10., -5.));
    lifecycle_here(&mut s, feature, &with_a);
    reopened(&mut s, "draft", "a", 3., square_frustum(10., -3.));
}

/// A neutral face among the drafted faces is dropped like the app's picking, with a note.
#[test]
fn draft_drops_the_neutral_from_its_faces() {
    let (mut s, _) = block();
    let all = Sel::Union(vec![walls(), facing(BOTTOM)]);
    s.draft(&draft(all, facing(BOTTOM), 5.0.into(), true)).unwrap();
    the_volume(&s, square_frustum(10., -5.));
}

#[test]
fn thicken_adds_a_plate_follows_formulas_and_refuses_the_far_side() {
    let (mut s, _) = block();
    let before = snap(&s);
    let (feature, _) = s.thicken(None, &facing(TOP), &3.0.into(), Some("plate")).unwrap();
    the_volume(&s, 5200.);
    assert_eq!(s.node_name(feature), "plate");
    assert_eq!(faces(&mut s), 6);
    lifecycle(&mut s, feature, &before);
    refused(&mut s, "F-150", |s| s.thicken(None, &facing(TOP), &(-3.0).into(), None));
    s.redo().unwrap();
    // A formula thickness, named, reaches dimension_set; the F-150 rule holds on edits.
    s.param_set("t", &3.0.into()).unwrap();
    let with_t = snap(&s);
    let (feature, _) = s.thicken(None, &facing(TOP), &e("t"), None).unwrap();
    lifecycle_here(&mut s, feature, &with_t);
    s.dimension_set(&DimensionTarget::Feature { feature, key: "thickness".into() }, None, Some("plate_t")).unwrap();
    assert!(s.named_dimensions().iter().any(|d| d.name == "plate_t" && d.value == Some(3.)));
    s.param_set("t", &4.0.into()).unwrap();
    the_volume(&s, 5600.);
    let built = snap(&s);
    let error = s.param_set("t", &(-1.0).into()).unwrap_err().to_string();
    assert!(error.contains("F-150"), "{error}");
    assert_eq!(snap(&s), built);
    refused_here(&mut s, "must be positive", |s| s.thicken(None, &facing(TOP), &0.0.into(), None));
    reopened(&mut s, "thicken", "t", 2., 4800.);
}

#[test]
fn thicken_of_a_cylinder_side_grows_the_radius_and_repicks() {
    let (mut c, body) = cylinder();
    let side = c.topology(Some(body.into()), false).unwrap().faces.into_iter().find(|f| f.kind == FaceKind::Cylinder).unwrap().id;
    c.thicken(None, &Sel::Ids(vec![side]), &2.0.into(), None).unwrap();
    the_volume(&c, PI * 144. * 20.);
    close(PI * 144. * 20., 9047.7868, 1e-3);
    // Re-pick onto the top: the plate moves, the node stays, undo restores the radius.
    let (mut s, _) = block();
    let (feature, _) = s.thicken(None, &facing(TOP), &3.0.into(), None).unwrap();
    let (same, _, _) = s.repick_thicken(feature, &facing([1., 0., 0.])).unwrap();
    assert_eq!(same, feature);
    the_volume(&s, 4000. + 3. * 20. * 10.);
    let bb = s.result_bodies()[0].bbox;
    close(bb[3], 13., 1e-3);
    close(bb[5], 10., 1e-3);
    s.undo().unwrap();
    the_volume(&s, 5200.);
    refused_here(&mut s, "not on body", |s| s.repick_thicken(feature, &Sel::Ids(vec![TopoId(1)])));
}

#[test]
fn push_face_moves_the_top_either_way_and_keeps_its_sign() {
    let (mut s, _) = block();
    refused_here(&mut s, "must not be zero", |s| s.push_face(None, &facing(TOP), &0.0.into(), None));
    s.param_set("d", &5.0.into()).unwrap();
    let with_d = snap(&s);
    let (feature, _) = s.push_face(None, &facing(TOP), &e("d"), Some("raise")).unwrap();
    the_volume(&s, 6000.);
    assert_eq!(s.node_name(feature), "raise");
    lifecycle_here(&mut s, feature, &with_d);
    close(s.result_bodies()[0].bbox[5], 15., 1e-3);
    s.dimension_set(&DimensionTarget::Feature { feature, key: "dist".into() }, None, Some("lift")).unwrap();
    assert!(s.named_dimensions().iter().any(|d| d.name == "lift" && d.value == Some(5.)));
    let built = snap(&s);
    let error = s.param_set("d", &0.0.into()).unwrap_err().to_string();
    assert!(error.contains("zero"), "{error}");
    assert_eq!(snap(&s), built);
    // Re-pick onto a wall: +5 along x.
    let (same, picked, _) = s.repick_push_face(feature, &facing([1., 0., 0.])).unwrap();
    assert_eq!((same, picked.len()), (feature, 1));
    the_volume(&s, 5000.);
    s.undo().unwrap();
    the_volume(&s, 6000.);
    // A re-pick of the same face changes nothing and adds no undo step: the next undo takes back the dimension name.
    let built = snap(&s);
    s.repick_push_face(feature, &facing(TOP)).unwrap();
    assert_eq!(snap(&s), built);
    s.undo().unwrap();
    assert!(s.named_dimensions().iter().all(|d| d.name != "lift"));
    s.redo().unwrap();
    reopened(&mut s, "push_face", "h", 12., 20. * 20. * 17.);
    // Inward, on the plain block.
    let (mut s, _) = block();
    s.push_face(None, &facing(TOP), &(-4.0).into(), None).unwrap();
    the_volume(&s, 2400.);
}

/// A 40×40×height stock with a blind hole d10 × 8 in its top.
fn holed(height: f64) -> Session {
    let mut s = Session::new_part().unwrap();
    s.param_set("height", &height.into()).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":0,"cy":0,"w":40,"h":40})).unwrap()).unwrap();
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":"height","op":"new_body"})).unwrap()).unwrap();
    let hole = Hole {
        body: None,
        face: facing(TOP),
        at: None,
        offset: None,
        diameter: 10.0.into(),
        depth: Some(8.0.into()),
        kind: HoleKind::Plain,
        dia2: None,
        depth2: None,
        name: Some("hole".into()),
    };
    s.hole(&hole).unwrap();
    the_volume(&s, 40. * 40. * height - PI * 25. * 8.);
    s
}

fn hole_faces(s: &mut Session) -> (TopoId, TopoId) {
    let t = s.topology(None, false).unwrap();
    let wall = t.faces.iter().find(|f| f.kind == FaceKind::Cylinder).unwrap().id;
    let bottom = t.faces.iter().find(|f| f.normal.is_some_and(|n| n[2] > 0.99) && f.centroid[2] < 19.).unwrap().id;
    (wall, bottom)
}

#[test]
fn remove_face_heals_a_blind_hole_and_follows_the_stock() {
    let mut s = holed(20.);
    let before = snap(&s);
    let (wall, bottom) = hole_faces(&mut s);
    refused_here(&mut s, "selected faces", |s| s.remove_face(None, &Sel::Ids(vec![wall]), None));
    let (feature, picked, _) = s.remove_face(None, &Sel::Ids(vec![wall, bottom]), Some("healed")).unwrap();
    assert_eq!(picked, vec![wall, bottom]);
    the_volume(&s, 40. * 40. * 20.);
    assert_eq!(faces(&mut s), 6);
    assert_eq!(s.node_name(feature), "healed");
    lifecycle_here(&mut s, feature, &before);
    // Was (0.1.1): a re-pick to the bottom alone was refused by its kernel. Now: QymCAD 0.2 heals it into a through
    // hole (40·40·20 − π·5²·20); undo restores the healed box.
    let (same, picked, _) = s.repick_remove_face(feature, &Sel::Ids(vec![bottom])).unwrap();
    assert_eq!((same, picked), (feature, vec![bottom]));
    the_volume(&s, 40. * 40. * 20. - PI * 25. * 20.);
    s.undo().unwrap();
    the_volume(&s, 40. * 40. * 20.);
    reopened(&mut s, "remove_face", "height", 25., 40. * 40. * 25.);
}

/// A sheet takes no draft or face removal (F-200); thicken of a lone sheet takes either sign; a tool without
/// body takes the part's last solid, a sheet only when it is the document's only body.
#[test]
fn sheets_and_the_default_body() {
    let mut s = Session::new_part().unwrap();
    let low = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(low, &0.0.into(), &0.0.into(), &20.0.into(), false).unwrap();
    let plane = s.plane_offset_tilt(&xy(), &12.0.into(), &0.0.into(), &0.0.into(), &0.0.into(), None).unwrap().0;
    let high = s.sketch_create(&PlaneRef::Plane(plane), None).unwrap();
    s.sketch_circle(high, &0.0.into(), &0.0.into(), &20.0.into(), false).unwrap();
    let sections = vec![LoftSection { sketch: low, profile: None }, LoftSection { sketch: high, profile: None }];
    let loft = Loft { sections, ruled: true, op: Op::NewBody, target: None, surface: true, name: Some("tube".into()) };
    let (tube, _) = s.loft(&loft).unwrap();
    assert!(s.result_bodies()[0].sheet);
    let side = Sel::Kind(SelectionKind::Cylinder);
    refused_here(&mut s, "F-200", |s| s.draft(&draft(side.clone(), facing(BOTTOM), 5.0.into(), false)));
    refused_here(&mut s, "F-200", |s| s.remove_face(None, &side, None));
    // The sheet alone: thicken without body takes it, either sign.
    let (plate, _) = s.thicken(None, &side, &(-1.0).into(), None).unwrap();
    let bodies = s.result_bodies();
    assert_eq!(bodies.len(), 2, "the sheet stays: {bodies:?}");
    let solid = bodies.iter().find(|b| !b.sheet).unwrap();
    close(solid.volume.unwrap(), PI * (100. - 81.) * 12., 1e-3);
    s.feature_delete(plate, false).unwrap();
    refused_here(&mut s, "", |s| s.thicken(None, &side, &1001.0.into(), None));
    // With a solid beside it, a tool without body takes the solid.
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":40,"cy":0,"w":20,"h":20})).unwrap()).unwrap();
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"new_body"})).unwrap()).unwrap();
    s.push_face(None, &facing(TOP), &5.0.into(), None).unwrap();
    let solid = s.result_bodies().into_iter().find(|b| !b.sheet).unwrap();
    close(solid.volume.unwrap(), 6000., 1e-3);
    assert!(s.result_bodies().iter().any(|b| b.sheet && b.id == tube), "the sheet is untouched");
}
