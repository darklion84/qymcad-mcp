//! Step 4b: arrays, mirror and Move on the real kernel, against the 0.1.1 golden dimensions (legacy
//! `golden_features.rs`, `golden_move.rs`) and analytic volumes.

use qymcad_engine::*;
use serde_json::json;
use std::f64::consts::PI;

pub(super) fn n(v: f64) -> Num {
    v.into()
}
pub(super) fn xy() -> PlaneRef {
    PlaneRef::Base(BaseName::XY)
}
pub(super) fn close(got: f64, want: f64, tol: f64) {
    assert!((got - want).abs() <= tol, "{got} vs {want}, tolerance {tol}");
}
pub(super) fn bbox_close(got: [f64; 6], want: [f64; 6], tol: f64) {
    for (got, want) in got.into_iter().zip(want) {
        close(got, want, tol);
    }
}
pub(super) fn extrude(s: &mut Session, sketch: Id, height: f64, op: &str) -> Id {
    s.extrude(&serde_json::from_value(json!({"sketch":sketch,"height":height,"op":op})).unwrap()).unwrap().0
}
pub(super) fn rect(s: &mut Session, cx: f64, cy: f64, w: f64, h: f64) -> Id {
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":cx,"cy":cy,"w":w,"h":h})).unwrap()).unwrap();
    sk
}
/// A Ø10 boss 5 high, centred at (`cx`, 0).
fn boss(s: &mut Session, cx: Num) -> Id {
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &cx, &n(0.), &n(10.), false).unwrap();
    extrude(s, sk, 5., "add")
}
const BOSS: f64 = PI * 25. * 5.;

/// The single current body: its exact volume and box.
pub(super) fn only(s: &Session) -> BodyInfo {
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
    let bodies = s.result_bodies();
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    bodies[0].clone()
}
pub(super) fn volume(s: &Session, want: f64) {
    close(only(s).volume.unwrap(), want, 1e-3);
}

/// The document as read from the session, without measurements (see golden_stage4a_body::snap).
pub(super) fn snap(s: &Session) -> String {
    let mut info = s.info();
    for body in &mut info.bodies {
        body.volume = None;
        (body.bbox, body.bbox_local, body.bbox_world) = ([0.; 6], [0.; 6], [0.; 6]);
    }
    info.warnings.retain(|w| !w.contains("Exact body volume is unavailable"));
    format!("{info:?}")
}

/// Refused with `words`; the document and its bodies are unchanged. That it left no undo step is checked at the end
/// of each test by [`undo_all`], which lists every step from the last to the first.
pub(super) fn refused<T: std::fmt::Debug>(s: &mut Session, words: &str, op: impl FnOnce(&mut Session) -> Result<T>) {
    let before = (snap(s), s.result_bodies());
    let error = op(s).unwrap_err().to_string();
    assert!(error.contains(words), "{words}: {error}");
    assert_eq!((snap(s), s.result_bodies()), before, "the refusal changed the document: {error}");
}

/// Undo every step; the tools that made them, last first.
pub(super) fn undo_all(s: &mut Session) -> Vec<String> {
    std::iter::from_fn(|| s.undo().ok().map(|undone| undone.call.map_or_else(String::new, |call| call.tool))).collect()
}

/// Delete the feature, undo the delete, undo the feature: the states before and after it return.
pub(super) fn lifecycle(s: &mut Session, feature: Id, before: &str) {
    let built = s.info();
    s.feature_delete(feature, false).unwrap();
    assert!(s.info().timeline.iter().all(|node| node.id != feature));
    s.undo().unwrap();
    assert_eq!(s.info().timeline, built.timeline);
    assert_eq!(s.result_bodies(), built.bodies);
    s.undo().unwrap();
    assert_eq!(snap(s), before);
}

pub(super) fn set(s: &mut Session, feature: Id, key: &str, value: Num) -> Result<DimensionEdit> {
    s.dimension_set(&DimensionTarget::Feature { feature, key: key.into() }, Some(&value), None)
}

fn dir(dx: f64, dy: f64, count: Num) -> ArrayDir {
    ArrayDir { dx: n(dx), dy: n(dy), dz: n(0.), count }
}

/// Legacy `linear_arrays_of_a_boss` and `array_copies_are_bounded`, plus the 0.2 keys of `dimension_set`.
#[test]
fn linear_arrays_of_a_boss_grid_counts_and_keys() {
    let mut s = Session::new_part().unwrap();
    boss(&mut s, n(0.));
    let before = snap(&s);
    let (array, _) = s.linear_array(None, &dir(20., 0., n(3.)), None, None).unwrap();
    volume(&s, 3. * BOSS);
    close(only(&s).bbox[3], 45., 0.05); // last copy at x = 40
                                        // dimension_set reads the array's own numbers: dx 20 -> 30 puts the last copy at x = 60.
    set(&mut s, array, "dx", n(30.)).unwrap();
    close(only(&s).bbox[3], 65., 0.05);
    set(&mut s, array, "count", n(4.)).unwrap();
    volume(&s, 4. * BOSS);
    close(only(&s).bbox[3], 95., 0.05);
    refused(&mut s, "count must be a whole number from 1 to 1000, got 2.5", |s| set(s, array, "count", n(2.5)));
    refused(&mut s, "an array needs at least 2 copies", |s| set(s, array, "count", n(1.)));
    // A19: the second row's vector keys stay (QymCAD stores an unused row as count 1, the same as count2 cut to 1);
    // with one copy its step moves nothing.
    let grid = only(&s);
    set(&mut s, array, "dx2", n(5.)).unwrap();
    volume(&s, 4. * BOSS);
    bbox_close(only(&s).bbox, grid.bbox, 1e-6);
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "dimension_set");
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "dimension_set");
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "dimension_set");
    lifecycle(&mut s, array, &before);
    assert!(undo_all(&mut s).iter().all(|tool| tool != "linear_array" && tool != "dimension_set"));

    let mut s = Session::new_part().unwrap();
    s.param_set("k", &n(2.)).unwrap();
    boss(&mut s, n(0.));
    let (grid, _) = s.linear_array(None, &dir(20., 0., n(3.)), Some(&dir(0., 25., Num::Expr("k".into()))), None).unwrap();
    volume(&s, 6. * BOSS);
    s.param_set("k", &n(3.)).unwrap();
    volume(&s, 9. * BOSS);
    bbox_close(only(&s).bbox, [-5., -5., 0., 45., 55., 5.], 0.05);
    set(&mut s, grid, "dy2", n(30.)).unwrap();
    close(only(&s).bbox[4], 65., 0.05);
    refused(&mut s, "copies; an array makes at most 1000", |s| set(s, grid, "count2", n(400.)));
    assert_eq!(undo_all(&mut s)[..3], ["dimension_set", "param_set", "linear_array"]);

    let mut s = Session::new_part().unwrap();
    boss(&mut s, n(0.));
    refused(&mut s, "1089 copies; an array makes at most 1000", |s| {
        s.linear_array(None, &dir(3., 0., n(33.)), Some(&dir(0., 3., n(33.))), None)
    });
    refused(&mut s, "array step (dx, dy, dz) is zero", |s| s.linear_array(None, &dir(0., 0., n(3.)), None, None));
    refused(&mut s, "count must be a whole number from 1 to 1000", |s| s.circular_array(None, &n(1001.), &n(360.), None, None));
    assert_eq!(undo_all(&mut s), ["extrude", "sketch_add", "sketch_create"], "refusals left no undo step");
}

/// Legacy `circular_arrays_of_a_boss`. QymCAD 0.2 spreads a partial angle over count−1 gaps, so 3 copies over 90°
/// stand at 0°, 45° and 90° (0.1.1: 0°, 30°, 60°; the top was 30·sin60 + 5 = 30.98, now 30 + 5 = 35).
#[test]
fn circular_arrays_full_turn_span_and_face_axis() {
    let mut s = Session::new_part().unwrap();
    boss(&mut s, n(30.));
    let before = snap(&s);
    let (array, _) = s.circular_array(None, &n(4.), &n(360.), None, None).unwrap();
    volume(&s, 4. * BOSS);
    bbox_close(only(&s).bbox, [-35., -35., 0., 35., 35., 5.], 0.05);
    lifecycle(&mut s, array, &before);

    let mut s = Session::new_part().unwrap();
    boss(&mut s, n(30.));
    let (array, _) = s.circular_array(None, &n(3.), &n(90.), None, None).unwrap();
    volume(&s, 3. * BOSS);
    close(only(&s).bbox[4], 35., 0.05); // the last copy at 90°: (0, 30)
    close(only(&s).bbox[0], -5., 0.05);
    // The angle and count are the node's own numbers.
    set(&mut s, array, "angle", n(180.)).unwrap();
    close(only(&s).bbox[0], -35., 0.05); // the last copy at 180°: (−30, 0)
    set(&mut s, array, "count", n(5.)).unwrap();
    volume(&s, 5. * BOSS);
    for bad in [0.5, 400.] {
        refused(&mut s, "angle must be in [1, 360]", |s| set(s, array, "angle", n(bad)));
    }
    assert_eq!(undo_all(&mut s)[..3], ["dimension_set", "dimension_set", "circular_array"]);

    // About the axis of a cylindrical face of another body: a hub at (hx, 0) and a boss 30 beside it; moving the hub
    // moves the copies with it.
    let mut s = Session::new_part().unwrap();
    s.param_set("hx", &n(50.)).unwrap();
    let hub_sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(hub_sk, &Num::Expr("hx".into()), &n(0.), &n(10.), false).unwrap();
    let hub = extrude(&mut s, hub_sk, 5., "add");
    let side = s.topology(Some(hub.into()), false).unwrap().faces.iter().find(|f| f.kind == FaceKind::Cylinder).unwrap().id;
    let boss_sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(boss_sk, &Num::Expr("hx+30".into()), &n(0.), &n(10.), false).unwrap();
    extrude(&mut s, boss_sk, 5., "new_body");
    let (arr, r) = s.circular_array(None, &n(4.), &n(360.), Some(&AxisRef::FaceAxis { body: Some(hub.into()), face: side }), None).unwrap();
    let check = |r: &Rebuild, hx: f64| {
        let b = r.bodies.iter().find(|b| b.id == arr).unwrap();
        close(b.volume.unwrap(), 4. * BOSS, 1e-3);
        bbox_close(b.bbox, [hx - 35., -35., 0., hx + 35., 35., 5.], 0.05);
    };
    check(&r, 50.);
    let r = s.param_set("hx", &n(80.)).unwrap();
    check(&r, 80.);

    // A free axis through a point becomes a datum axis the array reads.
    let mut s = Session::new_part().unwrap();
    boss(&mut s, n(30.));
    s.circular_array(None, &n(2.), &n(360.), Some(&AxisRef::Through { origin: [20., 0., 0.], dir: [0., 0., 1.] }), None).unwrap();
    volume(&s, 2. * BOSS);
    bbox_close(only(&s).bbox, [5., -5., 0., 35., 5., 5.], 0.05); // the copy at (10, 0)
}

/// Legacy `mirror_keeps_or_replaces`, plus the face rule of QymCAD 0.2 (the plane face is read on the mirrored body).
#[test]
fn mirror_keeps_or_replaces_and_reads_its_face_on_the_source() {
    let block = |s: &mut Session| {
        let sk = rect(s, 5., 0., 10., 20.);
        extrude(s, sk, 5., "add")
    };
    let mut s = Session::new_part().unwrap();
    block(&mut s);
    let before = snap(&s);
    let (mirror, _) = s.mirror(None, &PlaneRef::Base(BaseName::YZ), true, None).unwrap();
    volume(&s, 2000.);
    close(only(&s).bbox[0], -10., 0.05);
    lifecycle(&mut s, mirror, &before);

    let mut s = Session::new_part().unwrap();
    block(&mut s);
    s.mirror(None, &PlaneRef::Base(BaseName::YZ), false, None).unwrap();
    volume(&s, 1000.);
    close(only(&s).bbox[3], 0., 0.05);

    let mut s = Session::new_part().unwrap();
    let b = block(&mut s);
    let face = s.select(None, Element::Faces, &Sel::Extreme { axis: Axis::X, max: true }).unwrap().1[0];
    s.mirror(None, &PlaneRef::Face { body: b.into(), face }, true, None).unwrap();
    volume(&s, 2000.);
    close(only(&s).bbox[3], 20., 0.05);

    // A face of another body: 0.2 would read the face id on the mirrored body; refused, not emulated.
    let mut s = Session::new_part().unwrap();
    let a = block(&mut s);
    let other_sk = rect(&mut s, 50., 0., 10., 10.);
    let other = extrude(&mut s, other_sk, 5., "new_body");
    let face = s.select(Some(a), Element::Faces, &Sel::Extreme { axis: Axis::X, max: true }).unwrap().1[0];
    refused(&mut s, "is not available in QymCAD 0.2", |s| {
        s.mirror(Some(other.into()), &PlaneRef::Face { body: a.into(), face }, true, None)
    });
    assert_eq!(undo_all(&mut s)[0], "extrude");
}

fn translate(body: Option<Id>, dx: Num) -> Move {
    Move { body: body.map(Into::into), translation: Some([dx, n(0.), n(0.)]), rotation: None, name: None }
}

/// Legacy `golden_move`: translations, reuse of the native node, literal rotations with an explicit or sampled pivot,
/// the formula guard, `dimension_set` on dx and undo.
#[test]
fn move_translates_reuses_rotates_and_guards_formulas() {
    let mut s = Session::new_part().unwrap();
    let sk = rect(&mut s, 0., 0., 10., 20.);
    let body = extrude(&mut s, sk, 20., "add");
    let before = snap(&s);
    let (first, _) = s.move_body(&translate(Some(body), n(10.))).unwrap();
    assert!(!first.reused);
    assert_eq!(first.source_body, BodyId::from(body));
    assert_eq!(first.transform, [1., 0., 0., 10., 0., 1., 0., 0., 0., 0., 1., 0.]);
    bbox_close(only(&s).bbox, [5., -10., 0., 15., 10., 20.], 1e-4);
    volume(&s, 4000.);
    // The body is now the Move's own output: the next move accumulates into it (one node, one more undo step).
    let (second, _) = s.move_body(&translate(None, n(5.))).unwrap();
    assert!(second.reused);
    assert_eq!(second.body, first.body);
    assert_eq!(second.source_body, BodyId::from(body));
    close(second.transform[3], 15., 1e-9);
    bbox_close(only(&s).bbox, [10., -10., 0., 20., 10., 20.], 1e-4);
    set(&mut s, first.body, "dx", n(-5.)).unwrap();
    bbox_close(only(&s).bbox, [-10., -10., 0., 0., 10., 20.], 1e-4);
    refused(&mut s, "angle", |s| set(s, first.body, "angle", n(5.)));
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "dimension_set");
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "move");
    bbox_close(only(&s).bbox, [5., -10., 0., 15., 10., 20.], 1e-4);
    lifecycle(&mut s, first.body, &before);

    // A quarter turn about z through an explicit pivot at the origin: the 10×20 block lies along x.
    let rotate = |pivot| Move {
        body: None,
        translation: None,
        rotation: Some(Rotation { angle: 90., axis: Axis::Z, pivot }),
        name: Some("turned".into()),
    };
    let (turned, _) = s.move_body(&rotate(Some([0., 0., 0.]))).unwrap();
    bbox_close(only(&s).bbox, [-10., -5., 0., 10., 5., 20.], 1e-4);
    close(turned.transform[1], -1., 1e-12); // row-major: x' = −y
    assert_eq!(s.info().timeline.iter().find(|node| node.id == turned.body).unwrap().name, "turned");
    // A sampled pivot (the box centre, (0, 0, 10)) on an offset body turns it in place.
    let (moved, _) = s.move_body(&translate(None, n(30.))).unwrap();
    assert!(moved.reused);
    s.move_body(&rotate(None)).unwrap();
    bbox_close(only(&s).bbox, [25., -10., 0., 35., 10., 20.], 1e-4);
    volume(&s, 4000.);

    // Rotation onto a Move whose shift is a formula is refused with the old text.
    let mut s = Session::new_part().unwrap();
    s.param_set("shift", &n(7.)).unwrap();
    let sk = rect(&mut s, 0., 0., 10., 20.);
    extrude(&mut s, sk, 20., "add");
    s.move_body(&translate(None, Num::Expr("shift+3".into()))).unwrap();
    bbox_close(only(&s).bbox, [5., -10., 0., 15., 10., 20.], 1e-4);
    refused(&mut s, "rotation accumulation on a formula-driven Move is unsupported", |s| s.move_body(&rotate(Some([0.; 3]))));
    // A formula step keeps both formulas: shift+3 then +shift reads 17 and follows the parameter.
    s.move_body(&translate(None, Num::Expr("shift".into()))).unwrap();
    close(only(&s).bbox[0], 12., 1e-4);
    s.param_set("shift", &n(1.)).unwrap();
    close(only(&s).bbox[0], 0., 1e-4);
    refused(&mut s, "move translation must not be all zero", |s| s.move_body(&translate(None, n(0.))));
    let steps = undo_all(&mut s);
    assert_eq!(steps[..4], ["param_set", "move", "move", "extrude"], "refusals left no undo step: {steps:?}");
}
