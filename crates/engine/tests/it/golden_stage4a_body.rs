//! Body operations on the real kernel, using the 0.1.1 golden dimensions.

use qymcad_engine::*;
use serde_json::json;
use std::f64::consts::PI;

pub(super) fn n(v: f64) -> Num {
    v.into()
}
pub(super) fn rect(s: &mut Session, plane: &PlaneRef, cx: f64, cy: f64, w: f64, h: f64) -> Id {
    let sk = s.sketch_create(plane, None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":cx,"cy":cy,"w":w,"h":h})).unwrap()).unwrap();
    sk
}
pub(super) fn xy() -> PlaneRef {
    PlaneRef::Base(BaseName::XY)
}
pub(super) fn extrude(s: &mut Session, sk: Id, height: f64) -> Id {
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":height,"op":"new_body"})).unwrap()).unwrap().0
}
pub(super) fn block(s: &mut Session, w: f64, l: f64, h: f64) -> Id {
    let sk = rect(s, &xy(), 0., 0., w, l);
    extrude(s, sk, h)
}
pub(super) fn close(got: f64, want: f64, tol: f64) {
    assert!((got - want).abs() <= tol, "{got} vs {want}, tolerance {tol}");
}
pub(super) fn bbox(s: &Session, want: [f64; 6], tol: f64) {
    for (got, want) in s.result_bodies()[0].bbox.into_iter().zip(want) {
        close(got, want, tol);
    }
}
pub(super) fn volume(s: &Session, want: f64) {
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
    assert_eq!(s.result_bodies().len(), 1);
    close(s.result_bodies()[0].volume.unwrap(), want, 1e-3);
}
pub(super) fn top() -> Sel {
    Sel::Facing { dir: [0., 0., 1.], tol_deg: 1. }
}

/// The document as read from the session, without the measurements: `info` reports a body's exact volume and box only
/// when the last call measured them (a sketch call does not, so `info` then gives the mesh box and the warning "Exact
/// body volume is unavailable"); the volumes are checked against their formulas instead.
pub(super) fn snap(s: &Session) -> String {
    let mut info = s.info();
    for body in &mut info.bodies {
        body.volume = None;
        (body.bbox, body.bbox_local, body.bbox_world) = ([0.; 6], [0.; 6], [0.; 6]);
    }
    info.warnings.retain(|w| !w.contains("Exact body volume is unavailable"));
    format!("{info:?}")
}

/// Delete the feature, undo the delete (the built state returns), undo the feature (the state before it returns).
pub(super) fn lifecycle(s: &mut Session, feature: Id, before: &str) {
    let built = s.info();
    s.feature_delete(feature, false).unwrap();
    assert!(s.info().timeline.iter().all(|node| node.id != feature));
    s.undo().unwrap();
    assert_eq!(&s.info().timeline, &built.timeline);
    assert_eq!(s.result_bodies(), built.bodies);
    s.undo().unwrap();
    assert_eq!(snap(s), before);
}

/// Refused with `words`; the document is as it was and the refusal left no undo step (the next undo takes back the
/// step before it, which changes the document).
pub(super) fn refused<T: std::fmt::Debug>(s: &mut Session, words: &str, op: impl FnOnce(&mut Session) -> Result<T>) {
    let before = snap(s);
    let error = op(s).unwrap_err().to_string();
    assert!(error.contains(words), "{words}: {error}");
    assert_eq!(snap(s), before, "the refusal changed the document: {error}");
    s.undo().unwrap();
    assert_ne!(snap(s), before, "the refusal left an undo step: {error}");
}

pub(super) fn revolve(sketch: Id, axis: AxisRef, direction: Direction, op: Op, angle: f64) -> Revolve {
    Revolve { sketch, axis, direction, op, angle: n(angle), profiles: None, target: None, name: None }
}

#[test]
fn revolve_tube_axes_direction_and_angle_driver() {
    let tube = PI * 300. * 30.;
    // Legacy `revolve_direction` checked z only: Normal [-20, 0], Reverse [0, 20], Symmetric [-20, 20]; here the
    // whole box, x included (a half turn either way spans x -20..20, a symmetric one x 0..20).
    for (axis, direction, bb) in [
        (AxisRef::SketchY, Direction::Normal, [-20., 0., -20., 20., 30., 0.]),
        (AxisRef::SketchY, Direction::Reverse, [-20., 0., 0., 20., 30., 20.]),
        (AxisRef::SketchY, Direction::Symmetric, [0., 0., -20., 20., 30., 20.]),
        (AxisRef::World(Axis::Y), Direction::Normal, [-20., 0., -20., 20., 30., 0.]),
        (AxisRef::World(Axis::Y), Direction::Reverse, [-20., 0., 0., 20., 30., 20.]),
        (AxisRef::Through { origin: [0.; 3], dir: [0., 1., 0.] }, Direction::Symmetric, [0., 0., -20., 20., 30., 20.]),
    ] {
        let mut s = Session::new_part().unwrap();
        let sk = rect(&mut s, &xy(), 15., 15., 10., 30.);
        let before = snap(&s);
        let mut args = revolve(sk, axis, direction, Op::Add, 180.);
        let (id, _) = s.revolve(&args).unwrap();
        volume(&s, tube / 2.);
        bbox(&s, bb, 0.05);
        lifecycle(&mut s, id, &before);
        args.angle = n(0.);
        refused(&mut s, "angle must be in (0, 360]", |s| s.revolve(&args));
    }
    let mut s = Session::new_part().unwrap();
    let sk = rect(&mut s, &xy(), 15., 15., 10., 30.);
    let line =
        s.sketch_line(sk, &serde_json::from_value(json!({"x1":0,"y1":0,"x2":0,"y2":30,"construction":true})).unwrap()).unwrap().entities[0];
    s.param_set("ang", &n(90.)).unwrap();
    let args = Revolve { angle: Num::Expr("ang".into()), ..revolve(sk, AxisRef::Line(line), Direction::Normal, Op::NewBody, 90.) };
    let before = snap(&s);
    let (id, _) = s.revolve(&args).unwrap();
    volume(&s, tube / 4.);
    s.param_set("ang", &n(270.)).unwrap();
    volume(&s, tube * 0.75);
    s.undo().unwrap();
    lifecycle(&mut s, id, &before);
}

/// A reversed revolve's angle is QymCAD's signed number, as a reversed extrude's height: a reverse 90° reads -90 in the
/// named dimension and in dimension_set's answer, -120 turns 120° the same way, a sign flip turns back the other way,
/// and |angle| outside (0, 360] is refused atomically.
#[test]
fn a_reversed_revolve_reads_and_takes_a_signed_angle() {
    let tube = PI * 300. * 30.;
    let mut s = Session::new_part().unwrap();
    let sk = rect(&mut s, &xy(), 15., 15., 10., 30.);
    let (id, _) = s.revolve(&revolve(sk, AxisRef::SketchY, Direction::Reverse, Op::NewBody, 90.)).unwrap();
    volume(&s, tube / 4.);
    let angle = DimensionTarget::Feature { feature: id, key: "angle".into() };
    let named = s.dimension_set(&angle, None, Some("turn")).unwrap();
    assert_eq!(named.dimension.value, Some(-90.));
    let listed = s.named_dimensions().into_iter().find(|d| d.name == "turn").unwrap();
    assert_eq!((listed.target, listed.value), (Some(angle.clone()), Some(-90.)));
    // Reverse about sketch y on XY sweeps towards +z (`revolve_tube_axes_direction_and_angle_driver`).
    let set = s.dimension_set(&angle, Some(&n(-120.)), None).unwrap();
    assert_eq!(set.dimension.value, Some(-120.));
    volume(&s, tube / 3.);
    assert!(s.result_bodies()[0].bbox[5] > 19.9, "{:?}", s.result_bodies()[0].bbox);
    // A positive number turns it back the normal way, towards -z.
    s.dimension_set(&angle, Some(&n(120.)), None).unwrap();
    volume(&s, tube / 3.);
    assert!(s.result_bodies()[0].bbox[2] < -19.9 && s.result_bodies()[0].bbox[5] < 1e-6, "{:?}", s.result_bodies()[0].bbox);
    s.undo().unwrap();
    for bad in [400., -400., 0.] {
        refused(&mut s, "angle must be in (0, 360]", |s| s.dimension_set(&angle, Some(&n(bad)), None));
        s.redo().unwrap();
    }
    assert_eq!(s.named_dimensions()[0].value, Some(-120.));
}

#[test]
fn revolve_cut_groove_and_intersect_keep_legacy_volumes() {
    let mut s = Session::new_part().unwrap();
    let sk = rect(&mut s, &xy(), 15., 15., 10., 30.);
    s.revolve(&revolve(sk, AxisRef::SketchY, Direction::Normal, Op::Add, 360.)).unwrap();
    let groove = rect(&mut s, &xy(), 20., 15., 10., 10.);
    let before = snap(&s);
    let (id, _) = s.revolve(&revolve(groove, AxisRef::SketchY, Direction::Normal, Op::Cut, 360.)).unwrap();
    volume(&s, PI * 300. * 30. - PI * (400. - 225.) * 10.);
    lifecycle(&mut s, id, &before);

    let mut s = Session::new_part().unwrap();
    block(&mut s, 40., 40., 20.);
    let sk = rect(&mut s, &PlaneRef::Base(BaseName::XZ), 5., 15., 10., 30.);
    let before = snap(&s);
    let (id, _) = s.revolve(&revolve(sk, AxisRef::SketchY, Direction::Normal, Op::Intersect, 360.)).unwrap();
    volume(&s, PI * 100. * 20.);
    lifecycle(&mut s, id, &before);
}

#[test]
fn chamfer_modes_and_reference_face() {
    for (d2, angle, removal, count) in
        [(None, None, 80., 8), (Some(4.), None, 40., 5), (None, Some(30.), 20. * 30_f64.to_radians().tan(), 5)]
    {
        let mut s = Session::new_part().unwrap();
        let body = block(&mut s, 40., 30., 10.);
        let along = Sel::Along { dir: [0., 0., 1.], tol_deg: 1. };
        let edge = s.topology(None, false).unwrap().edges.into_iter().find(|e| (e.a[2] - e.b[2]).abs() > 9.).unwrap();
        let normal = [edge.mid[0].signum(), 0., 0.];
        let reference_face = (count == 5).then_some(Sel::Facing { dir: normal, tol_deg: 1. });
        let edges = if count == 5 { Sel::Ids(vec![edge.id]) } else { along };
        let request = Chamfer {
            body: Some(body.into()),
            edges,
            dist: n(2.),
            d2: d2.map(n),
            angle: angle.map(n),
            reference_face,
            flip: false,
            name: None,
        };
        let before = snap(&s);
        let (id, _, storage) = s.chamfer_with_selection(&request).unwrap();
        assert_eq!(storage, "picks");
        volume(&s, 12_000. - removal);
        bbox(&s, [-20., -15., 0., 20., 15., 10.], 1e-6);
        assert_eq!(s.topology(None, false).unwrap().faces.len(), if count == 5 { 7 } else { 10 });
        if count == 5 {
            let face = s.topology(None, false).unwrap().faces.into_iter().find(|f| f.normal == Some(normal)).unwrap();
            close(face.area, 280., 1e-6);
        }
        lifecycle(&mut s, id, &before);
        let invalid = Chamfer { dist: n(-1.), ..request };
        refused(&mut s, "chamfer distance must be positive", |s| s.chamfer_ex(&invalid));
    }
}

/// 0.1.1 golden `shell_open_top` (outward): 8707.906 mm³ with round joins (8 cylinder faces, 4 sphere corners). QymCAD
/// 0.2's shell has no join choice and closes an outward or centred wall with sharp joins (the offset faces meet), so the
/// 0.2 value is the difference of two boxes: outward (a+2t)(b+2t)(h+t) - abh = 8912, centred (a+t)(b+t)(h+t/2) -
/// (a-t)(b-t)(h-t/2) = 8008. The old values stay in the comments: outward 8707.906, centred 7958.882 (round joins).
#[test]
fn shell_inward_outward_and_centred() {
    let sharp = |a: f64, b: f64, h: f64, t: f64| (a + 2. * t) * (b + 2. * t) * (h + t);
    for (side, want, bb) in [
        (Side::Inward, 24000. - 36. * 26. * 18., [-20., -15., 0., 20., 15., 20.]),
        (Side::Outward, sharp(40., 30., 20., 2.) - 24000., [-22., -17., -2., 22., 17., 20.]),
        (Side::Centred, sharp(40., 30., 20., 1.) - 38. * 28. * 19., [-21., -16., -1., 21., 16., 20.]),
    ] {
        let mut s = Session::new_part().unwrap();
        block(&mut s, 40., 30., 20.);
        let before = snap(&s);
        let (id, _, storage) = s.shell_with_selection(None, &top(), &n(2.), side, None).unwrap();
        assert_eq!(storage, "picks");
        volume(&s, want);
        bbox(&s, bb, 0.05);
        let topo = s.topology(None, false).unwrap();
        assert!(topo.faces.iter().all(|f| f.kind == FaceKind::Plane), "sharp joins: only planar faces");
        assert_eq!(topo.faces.len(), 11, "5 outer, 5 inner and the rim");
        lifecycle(&mut s, id, &before);
        refused(&mut s, "shell thickness must be positive", |s| s.shell(None, &top(), &n(0.), side, None));
    }
}

fn hole(kind: HoleKind, depth: Option<f64>) -> Hole {
    Hole {
        body: None,
        face: top(),
        at: None,
        offset: None,
        diameter: n(6.),
        depth: depth.map(n),
        kind,
        dia2: (kind != HoleKind::Plain).then(|| n(10.)),
        depth2: match kind {
            HoleKind::Plain => None,
            HoleKind::Counterbore => Some(n(3.)),
            HoleKind::Countersink => Some(n(2.)),
        },
        name: None,
    }
}

#[test]
fn face_hole_placement_and_recesses() {
    for (kind, depth, removed) in [
        (HoleKind::Plain, None, PI * 90.),
        (HoleKind::Plain, Some(3.), PI * 27.),
        (HoleKind::Counterbore, None, PI * (90. + 16. * 3.)),
        (HoleKind::Countersink, None, PI * (90. + 2. * (25. + 15. + 9.) / 3. - 18.)),
    ] {
        let mut s = Session::new_part().unwrap();
        block(&mut s, 40., 30., 10.);
        let before = snap(&s);
        let mut request = hole(kind, depth);
        request.at = Some([12., 5., 0.]);
        let (id, _, storage) = s.hole_with_selection(&request).unwrap();
        assert_eq!(storage, "picks");
        volume(&s, 12_000. - removed);
        bbox(&s, [-20., -15., 0., 20., 15., 10.], 1e-6);
        let t = s.topology(None, false).unwrap();
        let wall = t.faces.iter().find(|f| f.kind == FaceKind::Cylinder && (f.radius.unwrap() - 3.).abs() < 1e-6).unwrap();
        let [origin, _] = wall.axis.unwrap();
        close(origin[0], 12., 1e-6);
        close(origin[1], 5., 1e-6);
        lifecycle(&mut s, id, &before);
        request.offset = Some([n(0.), n(0.)]);
        refused(&mut s, "give `at` or `offset`, not both", |s| s.hole(&request));
    }
}

#[test]
fn sketch_holes_keep_every_site_and_flip() {
    for (kind, depth, removed) in [
        (HoleKind::Plain, None, PI * 4. * 10.),
        (HoleKind::Counterbore, Some(7.), PI * (4. * 7. + (16. - 4.) * 2.)),
        (HoleKind::Countersink, Some(7.), PI * (4. * 5. + 2. * (16. + 8. + 4.) / 3.)),
    ] {
        for flip in [false, true] {
            let mut s = Session::new_part().unwrap();
            block(&mut s, 40., 30., 10.);
            let plane =
                if flip { xy() } else { PlaneRef::Plane(s.plane_offset_tilt(&xy(), &n(10.), &n(0.), &n(0.), &n(0.), None).unwrap().0) };
            let sketch = s.sketch_create(&plane, None).unwrap();
            let points = [-8., 8.].into_iter().map(|x| s.sketch_point(sketch, &n(x), &n(0.), true).unwrap().point).collect();
            let before = snap(&s);
            let mut request = HoleSketch {
                body: None,
                sketch,
                points: Some(points),
                flip,
                diameter: n(4.),
                depth: depth.map(n),
                kind,
                dia2: (kind != HoleKind::Plain).then(|| n(8.)),
                depth2: (kind != HoleKind::Plain).then(|| n(2.)),
                name: None,
            };
            let (id, _) = s.hole_by_sketch(&request).unwrap();
            volume(&s, 12000. - 2. * removed);
            bbox(&s, [-20., -15., 0., 20., 15., 10.], 1e-6);
            lifecycle(&mut s, id, &before);
            request.points.as_mut().unwrap().pop();
            refused(&mut s, "must contain every isolated point", |s| s.hole_by_sketch(&request));
        }
    }
}
