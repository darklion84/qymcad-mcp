//! Stage 6b sheet tools (face_copy, offset_surface, surface_replace, stitch, trim, patch) and split_face on the real kernel
//! with the 0.1.1 golden numbers: areas, volumes and boxes against closed forms, refusals with rollback, undo,
//! feature_delete, re-picks, dimensions and save/open with the next parameter edit. Plus the stage 6a debt: a loft
//! through three sections where ruled and smooth differ.

use super::golden_stage4a_body::{close, snap, xy};
use super::golden_stage6a_faces::{lifecycle_here, refused_here};
use qymcad_engine::*;
use serde_json::json;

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
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":0,"cy":0,"w":"w","h":40})).unwrap()).unwrap();
    let body = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":12,"op":"new_body"})).unwrap()).unwrap().0;
    (s, body)
}

/// The current body made by `node`, read from the session.
fn body(s: &Session, node: Id) -> BodyInfo {
    s.result_bodies().into_iter().find(|b| b.id == node).unwrap_or_else(|| panic!("no body {node}: {:?}", s.result_bodies()))
}

/// A sheet: volume 0, area `area`, z from `z0` to `z1`, `faces` faces, no rebuild error.
fn sheet(s: &mut Session, node: Id, area: f64, z: [f64; 2], faces: usize) {
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
    let b = body(s, node);
    assert!(b.sheet, "{b:?}");
    assert_eq!(b.volume, Some(0.));
    close(b.area, area, 1e-6);
    close(b.bbox[2], z[0], 1e-4);
    close(b.bbox[5], z[1], 1e-4);
    assert_eq!(s.topology(Some(node.into()), false).unwrap().faces.len(), faces);
}

/// Save, open: the same bodies and named dimensions; the same parameter edit on both gives the same bodies.
fn reopened(s: &mut Session, tag: &str, param: &str, value: f64) -> Session {
    let path = crate::scratch::path(&format!("stage6b-{tag}.qcad"));
    s.save_with_overwrite(Some(&path), false, false).unwrap();
    let (mut opened, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{tag}: {:?}", rebuild.errors);
    assert_eq!(format!("{:?}", opened.named_dimensions()), format!("{:?}", s.named_dimensions()), "{tag}");
    assert_eq!(opened.result_bodies(), s.result_bodies(), "{tag}");
    s.param_set(param, &value.into()).unwrap();
    opened.param_set(param, &value.into()).unwrap();
    assert!(opened.info().errors.is_empty(), "{tag}: {:?}", opened.info().errors);
    assert_eq!(opened.result_bodies(), s.result_bodies(), "{tag} after {param} = {value}");
    opened
}

/// A re-pick that changes nothing adds no undo step: the next undo takes back `step`.
fn unchanged_repick<T>(s: &mut Session, repick: impl FnOnce(&mut Session) -> Result<T>, before_step: &str) {
    let built = snap(s);
    assert!(repick(s).is_ok());
    assert_eq!(snap(s), built);
    s.undo().unwrap();
    assert_eq!(snap(s), before_step, "the unchanged re-pick left an undo step");
    s.redo().unwrap();
}

#[test]
fn face_copy_makes_a_sheet_of_the_top_that_follows_the_plate() {
    let (mut s, plate) = plate();
    let before = snap(&s);
    let (copy, faces, _) = s.face_copy(None, &up(), Some("lid")).unwrap();
    assert_eq!((faces.len(), s.node_name(copy)), (1, "lid".to_string()));
    sheet(&mut s, copy, 2400., [12., 12.], 1);
    close(body(&s, plate).volume.unwrap(), 28800., 1e-6);
    unchanged_repick(&mut s, |s| s.repick_face_copy(copy, &up()), &before);
    lifecycle_here(&mut s, copy, &before);
    s.repick_face_copy(copy, &facing([0., 0., -1.])).unwrap();
    sheet(&mut s, copy, 2400., [0., 0.], 1);
    s.undo().unwrap();
    sheet(&mut s, copy, 2400., [12., 12.], 1);
    refused_here(&mut s, "matched no face", |s| s.face_copy(None, &facing([1., 1., 0.]), None));
    let mut opened = reopened(&mut s, "face-copy", "w", 90.);
    sheet(&mut s, copy, 3600., [12., 12.], 1);
    sheet(&mut opened, copy, 3600., [12., 12.], 1);
}

#[test]
fn offset_surface_moves_the_top_and_its_distance_is_a_checked_dimension() {
    let (mut s, _) = plate();
    s.param_set("d", &v(5.)).unwrap();
    let before = snap(&s);
    let (lifted, _, _) = s.offset_surface(None, &up(), &e("d"), None).unwrap();
    sheet(&mut s, lifted, 2400., [17., 17.], 1);
    lifecycle_here(&mut s, lifted, &before);
    unchanged_repick(&mut s, |s| s.repick_offset_surface(lifted, &up()), &before);
    // The distance is the dimension `dist`: dimension_set and named_dimensions see it; the app's range holds on edits.
    let target = DimensionTarget::Feature { feature: lifted, key: "dist".into() };
    s.dimension_set(&target, None, Some("lift")).unwrap();
    assert!(s.named_dimensions().iter().any(|d| d.name == "lift" && d.value == Some(5.)));
    refused_here(&mut s, "offset distance must be finite and within -10000..10000", |s| s.param_set("d", &v(20000.)));
    refused_here(&mut s, "offset distance must be finite and within -10000..10000", |s| s.offset_surface(None, &up(), &v(1e5), None));
    s.dimension_set(&target, Some(&v(-4.)), None).unwrap();
    sheet(&mut s, lifted, 2400., [8., 8.], 1);
    let mut opened = reopened(&mut s, "offset-surface", "w", 90.);
    sheet(&mut opened, lifted, 3600., [8., 8.], 1);
}

/// The top swapped for a sheet 4 below it: the plate is 60 x 40 x 8 = 19200 and both inputs are consumed.
#[test]
fn surface_replace_cuts_the_plate_down_to_the_sheet() {
    let (mut s, plate) = plate();
    let (low, _, _) = s.offset_surface(None, &up(), &v(-4.), Some("low")).unwrap();
    let before = snap(&s);
    refused_here(&mut s, "is a sheet", |s| s.surface_replace(Some(low.into()), &up(), low.into(), None));
    refused_here(&mut s, "is a solid", |s| s.surface_replace(None, &up(), plate.into(), None));
    let (cut, faces, _) = s.surface_replace(None, &up(), low.into(), Some("cut")).unwrap();
    assert_eq!(faces.len(), 1);
    assert_eq!(s.result_bodies().len(), 1, "the plate and the sheet are consumed: {:?}", s.result_bodies());
    let b = body(&s, cut);
    assert!(!b.sheet);
    close(b.volume.unwrap(), 19200., 1e-6);
    close(b.bbox[5], 8., 1e-4);
    unchanged_repick(&mut s, |s| s.repick_surface_replace(cut, Some(&up()), None), &before);
    lifecycle_here(&mut s, cut, &before);
    let mut opened = reopened(&mut s, "surface-replace", "w", 90.);
    close(body(&opened, cut).volume.unwrap(), 90. * 40. * 8., 1e-6);
    let _ = opened.undo();
}

#[test]
fn stitch_joins_sheets_into_a_sheet_or_a_solid_and_refuses_a_false_solid_f198() {
    let (mut s, block) = plate();
    let (top, _, _) = s.face_copy(None, &up(), None).unwrap();
    let (front, _, _) = s.face_copy(None, &facing([0., -1., 0.]), None).unwrap();
    let before = snap(&s);
    refused_here(&mut s, "at least two sheets", |s| s.stitch(&[top.into()], &v(0.01), None));
    refused_here(&mut s, "is a solid", |s| s.stitch(&[top.into(), block.into()], &v(0.01), None));
    refused_here(&mut s, "stitch tolerance must be finite and within 1e-6..10", |s| s.stitch(&[top.into(), front.into()], &v(11.), None));
    let (skin, _) = s.stitch(&[top.into(), front.into()], &e("0.01"), Some("skin")).unwrap();
    sheet(&mut s, skin, 2400. + 720., [0., 12.], 2);
    lifecycle_here(&mut s, skin, &before);
    // The tolerance is the dimension `tol`.
    let target = DimensionTarget::Feature { feature: skin, key: "tol".into() };
    s.dimension_set(&target, None, Some("gap")).unwrap();
    assert!(s.named_dimensions().iter().any(|d| d.name == "gap" && d.value == Some(0.01)));
    refused_here(&mut s, "stitch tolerance must be finite", |s| s.dimension_set(&target, Some(&v(0.)), None));
    let mut opened = reopened(&mut s, "stitch", "w", 90.);
    sheet(&mut opened, skin, 3600. + 1080., [0., 12.], 2);

    // Six copies of the faces close into a solid: sheet false, the plate's volume.
    let (mut s, _) = plate();
    let dirs = [[0., 0., 1.], [0., 0., -1.], [1., 0., 0.], [-1., 0., 0.], [0., 1., 0.], [0., -1., 0.]];
    let parts: Vec<BodyId> = dirs.iter().map(|d| s.face_copy(None, &facing(*d), None).unwrap().0.into()).collect();
    let (boxed, _) = s.stitch(&parts, &v(0.01), None).unwrap();
    let b = body(&s, boxed);
    assert!(!b.sheet, "{b:?}");
    close(b.volume.unwrap(), 28800., 1e-6);

    // F-198: two parallel sheets 5 apart. Below the gap the app refuses itself; above it 0.2 builds a green SOLID of
    // kernel volume 4000 whose faces enclose nothing, refused here with the document unchanged.
    let (mut s, _) = plate();
    let (a, _, _) = s.face_copy(None, &up(), None).unwrap();
    let (b, _, _) = s.offset_surface(None, &up(), &v(5.), None).unwrap();
    refused_here(&mut s, "Nothing was stitched", |s| s.stitch(&[a.into(), b.into()], &v(4.9), None));
    refused_here(&mut s, "F-198", |s| s.stitch(&[a.into(), b.into()], &v(5.1), None));
}

/// The plate's top copied, the box `cutter` on x 0..60 past the plate: either piece is 30 x 40 = 1200.
#[test]
fn trim_keeps_the_piece_under_the_point() {
    let (mut s, _) = plate();
    let (lid, _, _) = s.face_copy(None, &up(), None).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":30,"cy":0,"w":60,"h":200})).unwrap()).unwrap();
    let cutter = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":30,"op":"new_body"})).unwrap()).unwrap().0;
    let before = snap(&s);
    refused_here(&mut s, "cannot trim itself", |s| s.trim(lid.into(), lid.into(), [-15., 0., 12.], None));
    refused_here(&mut s, "is a solid", |s| s.trim(cutter.into(), lid.into(), [-15., 0., 12.], None));
    let (left, _) = s.trim(lid.into(), cutter.into(), [-15., 0., 12.], Some("left")).unwrap();
    sheet(&mut s, left, 1200., [12., 12.], 1);
    close(body(&s, left).bbox[3], 0., 1e-4);
    assert!(s.result_bodies().iter().all(|b| b.id != lid), "the sheet is consumed");
    lifecycle_here(&mut s, left, &before);
    // The other side by the point.
    s.repick_trim(left, None, None, Some([15., 0., 12.])).unwrap();
    sheet(&mut s, left, 1200., [12., 12.], 1);
    close(body(&s, left).bbox[0], 0., 1e-4);
    s.undo().unwrap();
    let mut opened = reopened(&mut s, "trim", "w", 100.);
    sheet(&mut opened, left, 50. * 40., [12., 12.], 1);
}

/// A 40 x 30 x 20 box shelled 2 open at the top: the outer rim spans 40 x 30 = 1200, the inner 36 x 26 = 936.
#[test]
fn patch_spans_one_rim_and_refuses_two_f199() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":0,"cy":0,"w":40,"h":30})).unwrap()).unwrap();
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":20,"op":"new_body"})).unwrap()).unwrap();
    s.shell_with_selection(None, &up(), &v(2.), Default::default(), None).unwrap();
    let t = s.topology(None, false).unwrap();
    let rim: Vec<&EdgeInfo> = t.edges.iter().filter(|e| (e.a[2] - 20.).abs() < 1e-6 && (e.b[2] - 20.).abs() < 1e-6).collect();
    let on_outer = |e: &EdgeInfo| (e.a[0].abs() > 19.9 && e.b[0].abs() > 19.9) || (e.a[1].abs() > 14.9 && e.b[1].abs() > 14.9);
    let outer: Vec<TopoId> = rim.iter().filter(|e| on_outer(e)).map(|e| e.id).collect();
    let inner: Vec<TopoId> = rim.iter().filter(|e| !on_outer(e)).map(|e| e.id).collect();
    assert_eq!((outer.len(), inner.len()), (4, 4));
    let before = snap(&s);
    let both: Vec<TopoId> = outer.iter().chain(&inner).copied().collect();
    refused_here(&mut s, "F-199", |s| s.patch(None, &Sel::Ids(both), false, None));
    refused_here(&mut s, "do not close", |s| s.patch(None, &Sel::Ids(outer[..2].to_vec()), false, None));
    let (lid, picked, _) = s.patch(None, &Sel::Ids(outer.clone()), false, Some("lid")).unwrap();
    assert_eq!(picked.len(), 4);
    sheet(&mut s, lid, 1200., [20., 20.], 1);
    unchanged_repick(&mut s, |s| s.repick_patch(lid, Some(&Sel::Ids(outer.clone())), None), &before);
    lifecycle_here(&mut s, lid, &before);
    s.repick_patch(lid, Some(&Sel::Ids(inner)), None).unwrap();
    sheet(&mut s, lid, 936., [20., 20.], 1);
    // Tangent bends the surface to meet the walls: larger than the flat one over the same rim (0.1.1 said only "larger";
    // 0.2 gives 948.83 on its display mesh).
    s.repick_patch(lid, None, Some(true)).unwrap();
    let bent = body(&s, lid).area;
    assert!(bent > 936. + 1. && (bent - 948.83).abs() < 0.01, "{bent}");
    s.undo().unwrap();
    s.undo().unwrap();
    sheet(&mut s, lid, 1200., [20., 20.], 1);
    let path = crate::scratch::path("stage6b-patch.qcad");
    s.save_with_overwrite(Some(&path), false, false).unwrap();
    let (opened, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    assert_eq!(opened.result_bodies(), s.result_bodies());
}

fn split(s: &mut Session, offset: Num) -> Result<SplitFaceResult> {
    s.split_face(&SplitFaceOptions { body: None, plane: xy(), offset, name: None })
}

/// The block 40 x 30 x 10 cut by XY: 6 faces to 10, the volume 12000 stays. F-187 and F-189, which 0.2 builds green, are
/// refused with the document unchanged.
#[test]
fn split_face_cuts_every_face_and_refuses_what_0_2_builds_wrong() {
    let mut s = Session::new_part().unwrap();
    s.param_set("z", &v(5.)).unwrap();
    s.primitive(&PrimitiveSpec::Box { dx: v(40.), dy: v(30.), dz: v(10.) }, &Placement::Origin, None).unwrap();
    let before = snap(&s);
    refused_here(&mut s, "splits nothing", |s| split(s, v(50.)));
    refused_here(&mut s, "splits nothing", |s| split(s, v(10.)));
    refused_here(&mut s, "F-187", |s| split(s, v(9.999999)));
    let r = split(&mut s, e("z")).unwrap();
    assert_eq!((r.faces.before, r.faces.after, r.added_faces.len()), (6, 10, 4));
    close(s.result_bodies()[0].volume.unwrap(), 12000., 1e-6);
    lifecycle_here(&mut s, r.feature, &before);
    // F-189: a second split below the first names pieces alike (14 faces, 10 ids in 0.2).
    refused_here(&mut s, "F-189", |s| split(s, v(3.)));
    // The offset is the dimension `offset`; an edit into the gap is the app's refusal, rolled back.
    let target = DimensionTarget::Feature { feature: r.feature, key: "offset".into() };
    s.dimension_set(&target, None, Some("cut")).unwrap();
    assert!(s.named_dimensions().iter().any(|d| d.name == "cut" && d.value == Some(5.)));
    refused_here(&mut s, "does not cross any face", |s| s.param_set("z", &v(20.)));
    let mut opened = reopened(&mut s, "split-face", "z", 2.);
    assert_eq!(opened.topology(None, false).unwrap().faces.len(), 10);
}

/// F-188: the U stock (the base y 0..4, the arms up to y 20) cut by XZ at y. Within the arms the same eight pieces; an
/// edit below the notch cuts other faces, builds green in 0.2 and hands the ids to other pieces: refused, rolled back.
#[test]
fn an_edit_that_changes_which_faces_a_split_cuts_is_refused_f188() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let vertices = [(-10., 0.), (10., 0.), (10., 20.), (6., 20.), (6., 4.), (-6., 4.), (-6., 20.), (-10., 20.)];
    let points = vertices.into_iter().map(|(x, y)| Xy(v(x), v(y))).collect();
    s.sketch_polyline(sk, &PolylineSpec { points, closed: true, construction: false, dimensioned: true }).unwrap();
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"new_body"})).unwrap()).unwrap();
    s.param_set("y", &v(10.)).unwrap();
    let r = s.split_face(&SplitFaceOptions { body: None, plane: PlaneRef::Base(BaseName::XZ), offset: e("y"), name: None }).unwrap();
    assert_eq!((r.faces.before, r.faces.after, r.added_faces.len()), (10, 18, 8));
    s.param_set("y", &v(15.)).unwrap();
    s.param_set("y", &v(10.)).unwrap();
    refused_here(&mut s, "F-188", |s| s.param_set("y", &v(2.)));
    let target = DimensionTarget::Feature { feature: r.feature, key: "offset".into() };
    refused_here(&mut s, "F-188", |s| s.dimension_set(&target, Some(&v(2.)), None));
}

/// A split face on a sheet is refused (F-200), the document unchanged.
#[test]
fn split_face_refuses_a_sheet() {
    let (mut s, _) = plate();
    let (copy, _, _) = s.face_copy(None, &facing([0., -1., 0.]), None).unwrap();
    refused_here(&mut s, "F-200", |s| s.split_face(&SplitFaceOptions { body: Some(copy.into()), plane: xy(), offset: v(6.), name: None }));
}

/// The stage 6a debt: squares 20, 10 and 20 on planes 10 apart. Ruled, two frustums 10/3·(a² + ab + b²) = 2 x 2333.33;
/// smooth runs one surface through the three and has another volume, here the quadratic's.
#[test]
fn a_loft_through_three_sections_differs_ruled_and_smooth() {
    let mut s = Session::new_part().unwrap();
    let square = |s: &mut Session, plane: &PlaneRef, w: f64| {
        let sk = s.sketch_create(plane, None).unwrap();
        s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":0,"cy":0,"w":w,"h":w})).unwrap()).unwrap();
        sk
    };
    let low = square(&mut s, &xy(), 20.);
    let mid_plane = PlaneRef::Plane(s.plane_offset_tilt(&xy(), &v(10.), &v(0.), &v(0.), &v(0.), None).unwrap().0);
    let mid = square(&mut s, &mid_plane, 10.);
    let high_plane = PlaneRef::Plane(s.plane_offset_tilt(&xy(), &v(20.), &v(0.), &v(0.), &v(0.), None).unwrap().0);
    let high = square(&mut s, &high_plane, 20.);
    let sections: Vec<LoftSection> = [low, mid, high].into_iter().map(|sketch| LoftSection { sketch, profile: None }).collect();
    let loft = |ruled| Loft { sections: sections.clone(), ruled, op: Op::NewBody, target: None, surface: false, name: None };
    let ruled_volume = 2. * 10. / 3. * (400. + 200. + 100.);
    s.loft(&loft(true)).unwrap();
    let ruled = s.result_bodies()[0].volume.unwrap();
    close(ruled, ruled_volume, 1e-6);
    s.undo().unwrap();
    s.loft(&loft(false)).unwrap();
    let smooth = s.result_bodies()[0].volume.unwrap();
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
    assert!((smooth - ruled).abs() > 0.01 * ruled, "smooth {smooth} vs ruled {ruled}");
    // Smooth here is the quadratic through the three widths, w = 10 + (z - 10)²/10: V = ∫ w² dz over 0..20 = 3733.33.
    close(smooth, 2000. + 4000. / 3. + 400., 1e-3);
    let b = &s.result_bodies()[0];
    close(b.bbox[5] - b.bbox[2], 20., 1e-4);
}
