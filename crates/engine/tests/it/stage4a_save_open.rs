//! Every step-4a tool survives save and open: the opened document has the same bodies, datums and named dimensions,
//! and a parameter edit after open rebuilds it as it rebuilds the document that was saved.

use super::golden_stage4a_body::{close, extrude, n, rect, revolve, top, xy};
use qymcad_engine::*;
use serde_json::json;

fn e(s: &str) -> Num {
    Num::Expr(s.into())
}

/// A block whose width is `p`, standing from x = 0 to x = p (its centre follows the width).
fn block_of_p(s: &mut Session) -> Id {
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":"p/2","cy":0,"w":"p","h":30})).unwrap()).unwrap();
    extrude(s, sk, 10.)
}

fn name(s: &mut Session, feature: Id, key: &str, name: &str) {
    s.dimension_set(&DimensionTarget::Feature { feature, key: key.into() }, None, Some(name)).unwrap();
}

/// The two sessions hold the same bodies (ids, names, volumes, boxes), datums and named dimensions.
fn same(a: &Session, b: &Session, tag: &str) {
    let (x, y) = (a.result_bodies(), b.result_bodies());
    assert_eq!(x.len(), y.len(), "{tag}: bodies");
    for (x, y) in x.iter().zip(&y) {
        assert_eq!((x.body_id(), &x.body_name, x.sheet), (y.body_id(), &y.body_name, y.sheet), "{tag}");
        close(x.volume.unwrap(), y.volume.unwrap(), 1e-6);
        for (p, q) in x.bbox.iter().zip(y.bbox) {
            close(*p, q, 1e-6);
        }
    }
    assert_eq!(format!("{:?}", a.info().datums), format!("{:?}", b.info().datums), "{tag}: datums");
    assert_eq!(format!("{:?}", a.named_dimensions()), format!("{:?}", b.named_dimensions()), "{tag}: named dimensions");
}

/// Save, open, compare; then the same parameter edit on both, which must change the model, and compare again.
fn round_trip(mut s: Session, tag: &str, p: f64) -> Session {
    assert!(!s.named_dimensions().is_empty() || tag == "body_boolean", "{tag}: name a dimension");
    let path = crate::scratch::path(&format!("stage4a-{tag}.qcad"));
    s.save_with_overwrite(Some(&path), false, false).unwrap();
    let (mut opened, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{tag}: {:?}", rebuild.errors);
    same(&s, &opened, tag);
    let before = format!("{:?}{:?}", s.result_bodies(), s.info().datums);
    s.param_set("p", &n(p)).unwrap();
    let edited = opened.param_set("p", &n(p)).unwrap();
    assert!(edited.errors.is_empty(), "{tag}: {:?}", edited.errors);
    assert_ne!(format!("{:?}{:?}", opened.result_bodies(), opened.info().datums), before, "{tag}: the edit changed nothing");
    same(&s, &opened, tag);
    opened
}

#[test]
fn every_stage4a_tool_survives_save_open_and_the_next_edit() {
    // revolve: the angle a formula, named.
    let mut s = Session::new_part().unwrap();
    s.param_set("p", &n(90.)).unwrap();
    let sk = rect(&mut s, &xy(), 15., 15., 10., 30.);
    let args = Revolve { angle: e("p"), ..revolve(sk, AxisRef::SketchY, Direction::Reverse, Op::NewBody, 90.) };
    let (id, _) = s.revolve(&args).unwrap();
    name(&mut s, id, "angle", "turn");
    let s = round_trip(s, "revolve", 180.);
    close(s.result_bodies()[0].volume.unwrap(), std::f64::consts::PI * 300. * 30. / 2., 1e-6);

    // plane_offset: a block on a plane offset by `p`.
    let mut s = Session::new_part().unwrap();
    s.param_set("p", &n(6.)).unwrap();
    let (plane, _) = s.plane_offset_tilt(&xy(), &e("p"), &n(0.), &n(0.), &n(0.), None).unwrap();
    name(&mut s, plane, "dist", "lift");
    let sk = rect(&mut s, &PlaneRef::Plane(plane), 0., 0., 10., 10.);
    extrude(&mut s, sk, 3.);
    let s = round_trip(s, "plane_offset", 10.);
    close(s.result_bodies()[0].bbox[2], 10., 1e-6);

    // datum_point: x a formula, named.
    let mut s = Session::new_part().unwrap();
    s.param_set("p", &n(5.)).unwrap();
    let (point, _) = s.datum_point(&PointSpec::At([e("p"), n(0.), n(1.)]), None).unwrap();
    name(&mut s, point.id, "x", "px");
    let s = round_trip(s, "datum_point", 8.);
    assert_eq!(s.info().datums.points[0].at, [8., 0., 1.]);

    // datum_axis: a manual axis whose x is a formula, a revolve about it.
    let mut s = Session::new_part().unwrap();
    s.param_set("p", &n(10.)).unwrap();
    let (axis, _) = s.datum_axis(&AxisSpec::Manual { origin: [10., 0., 0.], dir: [0., 1., 0.] }, None).unwrap();
    s.dimension_set(&DimensionTarget::Feature { feature: axis.id, key: "ox".into() }, Some(&e("p")), Some("ax")).unwrap();
    let sk = rect(&mut s, &xy(), 30., 5., 10., 10.);
    s.revolve(&revolve(sk, AxisRef::Datum(axis.id), Direction::Normal, Op::NewBody, 360.)).unwrap();
    let s = round_trip(s, "datum_axis", 15.);
    // The ring about x = 15 spans radii 10..20 from it (x 25..35 of the profile, revolved).
    close(s.result_bodies()[0].bbox[0], -5., 1e-6);

    // chamfer: the top edges of a block of width `p`.
    let mut s = Session::new_part().unwrap();
    s.param_set("p", &n(40.)).unwrap();
    let body = block_of_p(&mut s);
    let request = Chamfer {
        body: Some(body.into()),
        edges: Sel::EdgesOf(Box::new(top())),
        dist: n(2.),
        d2: None,
        angle: None,
        reference_face: None,
        flip: false,
        name: None,
    };
    let (id, _) = s.chamfer_ex(&request).unwrap();
    name(&mut s, id, "dist", "bevel");
    let s = round_trip(s, "chamfer", 50.);
    // Four 45° bevels of 2 mm along the 160 mm rim, less the four mitred corners counted twice (d³/3 each).
    close(s.result_bodies()[0].volume.unwrap(), 50. * 30. * 10. - 2. * (50. + 30.) * 2. + 4. * 8. / 3., 1e-3);

    // hole: a plain blind hole by `at` in the top of a block of width `p`.
    let mut s = Session::new_part().unwrap();
    s.param_set("p", &n(40.)).unwrap();
    block_of_p(&mut s);
    let (id, _) = s.hole(&hole_at([12., 5., 0.])).unwrap();
    name(&mut s, id, "diameter", "bore");
    let s = round_trip(s, "hole", 50.);
    close(s.result_bodies()[0].volume.unwrap(), 50. * 30. * 10. - std::f64::consts::PI * 9. * 4., 1e-3);

    // shell: a block of width `p`, open at the top.
    let mut s = Session::new_part().unwrap();
    s.param_set("p", &n(40.)).unwrap();
    block_of_p(&mut s);
    let (id, _) = s.shell(None, &top(), &n(2.), Side::Inward, None).unwrap();
    name(&mut s, id, "thickness", "wall");
    let s = round_trip(s, "shell", 50.);
    close(s.result_bodies()[0].volume.unwrap(), 50. * 30. * 10. - 46. * 26. * 8., 1e-3);

    // primitive: a box whose dx is `p`.
    let mut s = Session::new_part().unwrap();
    s.param_set("p", &n(20.)).unwrap();
    let (info, _) = s.primitive(&PrimitiveSpec::Box { dx: e("p"), dy: n(10.), dz: n(5.) }, &Placement::Origin, None).unwrap();
    name(&mut s, info.feature, "dx", "length");
    let s = round_trip(s, "primitive", 30.);
    close(s.result_bodies()[0].volume.unwrap(), 30. * 10. * 5., 1e-6);

    // body_boolean: a cut at x = p splits a block into two named pieces.
    let mut s = Session::new_part().unwrap();
    s.param_set("p", &n(1.)).unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 30., 10.);
    let a: BodyId = extrude(&mut s, sk, 20.).into();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":"p","cy":0,"w":2,"h":12})).unwrap()).unwrap();
    let b: BodyId = extrude(&mut s, sk, 20.).into();
    let names = Some(vec!["west".to_string(), "east".to_string()]);
    let cut = s.body_boolean(&BodyBooleanOptions { a, b, op: BooleanOp::Cut, name: None, piece_names: names }).unwrap();
    let check_pieces = |s: &Session, center: f64| {
        let bodies = s.result_bodies();
        assert_eq!(bodies.len(), 2);
        // QymCAD gives slot 0 to the piece at -x.
        for (piece, slot, x0, x1) in [("west", 0, -15., center - 1.), ("east", 1, center + 1., 15.)] {
            let expected_id = if slot == 0 { cut.feature.into() } else { BodyId::Piece { node: cut.feature, slot } };
            assert_eq!(s.resolve_body(piece).unwrap(), expected_id);
            let body = bodies.iter().find(|row| row.body_id() == expected_id).unwrap();
            assert_eq!(body.body_name, piece);
            for (p, q) in body.bbox.iter().zip([x0, -5., 0., x1, 5., 20.]) {
                close(*p, q, 1e-6);
            }
            close(body.volume.unwrap(), (x1 - x0) * 10. * 20., 1e-6);
        }
    };
    check_pieces(&s, 1.);
    let s = round_trip(s, "body_boolean", 3.);
    check_pieces(&s, 3.);
}

fn hole_at(at: [f64; 3]) -> Hole {
    Hole {
        body: None,
        face: top(),
        at: Some(at),
        offset: None,
        diameter: n(6.),
        depth: Some(n(4.)),
        kind: HoleKind::Plain,
        dia2: None,
        depth2: None,
        name: None,
    }
}

/// QymCAD 0.2 holds a face hole as a shift from the face's centre (`HoleShift`, keys off_u/off_v); `at` is turned into
/// that shift when the hole is made, so when the face grows on one side the hole moves with the face's centre.
#[test]
fn a_hole_by_at_moves_with_the_face_centre_when_the_face_grows() {
    let mut s = Session::new_part().unwrap();
    s.param_set("p", &n(40.)).unwrap();
    block_of_p(&mut s);
    s.hole(&hole_at([12., 5., 0.])).unwrap();
    let axis = |s: &mut Session| {
        let faces = s.topology(None, false).unwrap().faces;
        faces.into_iter().find(|f| f.kind == FaceKind::Cylinder).unwrap().axis.unwrap()[0]
    };
    let [x, y, _] = axis(&mut s);
    close(x, 12., 1e-6);
    close(y, 5., 1e-6);
    // The top face runs x 0..p: its centre moves from 20 to 30, and the hole from 12 to 22.
    s.param_set("p", &n(60.)).unwrap();
    let [x, y, _] = axis(&mut s);
    close(x, 22., 1e-6);
    close(y, 5., 1e-6);
}
