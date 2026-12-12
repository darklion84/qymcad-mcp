//! Stage 3, the rest: one-shot move, copy and rotate (golden_sketch_transform) and native isolated points
//! (golden_sketch_point), with the 0.1.1 oracles where QymCAD 0.2 keeps them. The app (GUI) edits of the old tests are
//! ported as the same edits through the engine on the saved and reopened document. Divergences are asserted as 0.2 does
//! them, each with a `0.1.1: …; QymCAD 0.2: …` comment.

use qymcad_engine::*;
use serde_json::json;
use std::collections::HashMap;

fn n(v: f64) -> Num {
    Num::Value(v)
}
fn e(v: &str) -> Num {
    Num::Expr(v.into())
}
fn xy() -> PlaneRef {
    PlaneRef::Base(BaseName::XY)
}
fn close(actual: f64, expected: f64, what: &str) {
    assert!((actual - expected).abs() <= 1e-6 * expected.abs().max(1.0), "{what}: {actual} vs {expected}");
}
/// The document as the tools read it: timeline, sketches in detail, bodies (volumes aside: a direct sketch edit leaves
/// them unmeasured until the next measuring call), diagnostics, parameters and names.
fn state(s: &Session) -> String {
    let info = s.info();
    let sketches: Vec<_> = info.sketches.iter().map(|sketch| format!("{:?}", s.sketch_detail(sketch.id).unwrap())).collect();
    let bodies: Vec<_> = info.bodies.iter().map(|b| (b.id, b.slot, b.bbox)).collect();
    format!("{:?} {bodies:?} {:?} {:?} {:?} {sketches:?}", info.timeline, info.errors, s.params(), s.named_dimensions())
}
/// Refused with these words, and the document is as it was.
fn refused<T: std::fmt::Debug>(s: &mut Session, words: &str, op: impl FnOnce(&mut Session) -> Result<T>) {
    let before = state(s);
    let error = op(s).unwrap_err().to_string();
    assert!(error.contains(words), "{words}: {error}");
    assert_eq!(state(s), before, "refusal changed the document: {error}");
}
fn extrude(s: &mut Session, sketch: Id, height: f64) -> Id {
    let args: Extrude = serde_json::from_value(json!({"sketch": sketch, "height": height, "op": "new_body"})).unwrap();
    let (id, report) = s.extrude(&args).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    id
}
fn body(s: &Session, id: Id) -> BodyInfo {
    s.result_bodies().into_iter().find(|b| b.id == id).unwrap()
}
fn point(s: &Session, sketch: Id, id: Id) -> (f64, f64) {
    let p = s.sketch_detail(sketch).unwrap().points.into_iter().find(|p| p.id == id).unwrap();
    (p.x, p.y)
}
fn at(s: &Session, sketch: Id, id: Id, x: f64, y: f64) {
    let (px, py) = point(s, sketch, id);
    close(px, x, "point x");
    close(py, y, "point y");
}
fn line(s: &mut Session, sketch: Id, spec: serde_json::Value) -> Added {
    s.sketch_line(sketch, &serde_json::from_value(spec).unwrap()).unwrap()
}
/// The old `sketch_rect(cx, cy, w, h)`: a centred native rectangle.
fn rect(s: &mut Session, sketch: Id, cx: f64, cy: f64, w: f64, h: f64) -> Vec<Id> {
    s.sketch_rectangle(sketch, &serde_json::from_value(json!({"cx": cx, "cy": cy, "w": w, "h": h})).unwrap()).unwrap()
}
/// golden_sketch_point `stock`: the centred 10 x 6 rectangle extruded 7, 420 mm³.
fn stock(s: &mut Session, sketch: Id) -> Id {
    rect(s, sketch, 0.0, 0.0, 10.0, 6.0);
    extrude(s, sketch, 7.0)
}
fn reopen(s: &mut Session, name: &str) -> (Session, std::path::PathBuf) {
    let path = crate::scratch::path(name);
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    let (loaded, report) = Session::open(&path).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    (loaded, path)
}
fn named(s: &Session, name: &str) -> DimensionTarget {
    s.named_dimensions().into_iter().find(|d| d.name == name).unwrap().target.unwrap()
}
/// The dimensions of a point's coordinates (rows with a value that name the point).
fn coordinate_rows(s: &Session, sketch: Id, point: Id) -> Vec<ConstraintInfo> {
    s.sketch_detail(sketch).unwrap().constraints.into_iter().filter(|c| c.value.is_some() && c.points.contains(&point)).collect()
}

/// golden_sketch_transform::move_copy_rotate_match_hand_coordinates_and_extrude_area: (5,1)-(7,1); a quarter turn maps
/// (x, y) to (-y, x); 240 before and after the turn; the copy +20 makes a second profile, 480.
#[test]
fn move_copy_rotate_match_hand_coordinates_and_extrude_area() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let free = line(&mut s, sk, json!({"x1": 1, "y1": 2, "x2": 3, "y2": 2, "dimensioned": false}));
    let edit = s.sketch_transform_move(sk, &TransformSpec { entities: free.entities.clone(), dx: n(4.0), dy: n(-1.0) }).unwrap();
    assert_eq!(edit.changed_entities, free.entities);
    assert_eq!(point(&s, sk, free.points[0]), (5.0, 1.0));
    assert_eq!(point(&s, sk, free.points[1]), (7.0, 1.0));

    let profile = s.sketch_create(&xy(), None).unwrap();
    let corners = json!({"points": [[0, 0], [10, 0], [10, 6], [0, 6]], "closed": true, "dimensioned": false});
    let sides = s.sketch_polyline(profile, &serde_json::from_value(corners).unwrap()).unwrap().entities;
    let first = extrude(&mut s, profile, 4.0);
    close(body(&s, first).volume.unwrap(), 240.0, "rectangle A*h before transform");
    let before: HashMap<Id, (f64, f64)> = s.sketch_detail(profile).unwrap().points.into_iter().map(|p| (p.id, (p.x, p.y))).collect();
    let spec = RotateSpec { entities: sides.clone(), centre: [n(0.0), n(0.0)], angle: n(90.0) };
    let (_, rebuild) = s.sketch_edit(profile, |s| s.sketch_transform_rotate(profile, &spec)).unwrap();
    for p in s.sketch_detail(profile).unwrap().points.into_iter().filter(|p| p.role.is_none()) {
        let (x, y) = before[&p.id];
        close(p.x, -y, "rotated endpoint x");
        close(p.y, x, "rotated endpoint y");
    }
    let turned = rebuild.unwrap().bodies.into_iter().find(|b| b.id == first).unwrap();
    close(turned.volume.unwrap(), 240.0, "rectangle A*h after rotate");

    let copied = s.sketch_transform_copy(profile, &TransformSpec { entities: sides, dx: n(20.0), dy: n(0.0) }).unwrap();
    assert!(copied.created_entities.len() >= 4);
    let second = extrude(&mut s, profile, 4.0);
    close(body(&s, second).volume.unwrap(), 480.0, "two rectangle profiles A*h");
}

/// golden_sketch_transform::dimensioned_move_and_rotate_refuse_noop_with_exact_archive_rollback. The old test takes a
/// refusal or a real move; QymCAD 0.2 takes both edits (the anchor ties give way), so the real-move branch is checked:
/// min x 0 after +5, and the quarter turn maps every point (x, y) to (-y, x).
#[test]
fn dimensioned_move_and_rotate_are_real_or_refused() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let sides = rect(&mut s, sk, 0.0, 0.0, 10.0, 6.0);
    let min_x =
        |s: &Session| s.sketch_detail(sk).unwrap().points.iter().filter(|p| p.role.is_none()).map(|p| p.x).fold(f64::INFINITY, f64::min);
    let x0 = min_x(&s);
    s.sketch_transform_move(sk, &TransformSpec { entities: sides.clone(), dx: n(5.0), dy: n(0.0) }).unwrap();
    close(min_x(&s), x0 + 5.0, "accepted move");
    let before: HashMap<Id, (f64, f64)> = s.sketch_detail(sk).unwrap().points.into_iter().map(|p| (p.id, (p.x, p.y))).collect();
    s.sketch_transform_rotate(sk, &RotateSpec { entities: sides, centre: [n(0.0), n(0.0)], angle: n(90.0) }).unwrap();
    for p in s.sketch_detail(sk).unwrap().points.into_iter().filter(|p| p.role.is_none()) {
        let (x, y) = before[&p.id];
        close(p.x, -y, "accepted rotate x");
        close(p.y, x, "accepted rotate y");
    }
}

/// golden_sketch_transform::copied_dimensioned_rectangle_keeps_internal_dimensions_and_requested_offset; undo.
#[test]
fn copied_dimensioned_rectangle_keeps_internal_dimensions_and_requested_offset() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let sides = rect(&mut s, sk, 0.0, 0.0, 10.0, 6.0);
    let before_points: Vec<(f64, f64)> = s.sketch_detail(sk).unwrap().points.iter().map(|p| (p.x, p.y)).collect();
    let before = state(&s);
    let rows = s.sketch_detail(sk).unwrap().constraints.len();
    let edit = s.sketch_transform_copy(sk, &TransformSpec { entities: sides, dx: n(20.0), dy: n(3.0) }).unwrap();
    assert!(edit.created_entities.len() >= 4);
    let detail = s.sketch_detail(sk).unwrap();
    assert!(detail.constraints.len() > rows);
    let copied: Vec<Id> =
        detail.entities.iter().filter(|e| edit.created_entities.contains(&e.id)).flat_map(|e| e.points.iter().copied()).collect();
    assert!(copied.iter().any(|id| {
        let (x, y) = point(&s, sk, *id);
        before_points.iter().any(|(ox, oy)| (x - ox - 20.0).abs() < 1e-6 && (y - oy - 3.0).abs() < 1e-6)
    }));
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "sketch_edit");
    assert_eq!(state(&s), before, "undo takes the copy back");
}

/// golden_sketch_transform::named_dimension_drives_transformed_profile_after_save_load_app_edit, its app edit made
/// through the engine on the reopened file: width 14 gives 14 x 6 x 4 and max x 7.
#[test]
fn named_dimension_drives_the_profile_after_save_and_open() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let sides = rect(&mut s, sk, 0.0, 0.0, 10.0, 6.0);
    let rows = s.sketch_detail(sk).unwrap().constraints;
    let width = rows.iter().find(|c| c.value == Some(10.0)).unwrap().index;
    s.dimension_set(&DimensionTarget::Sketch { sketch: sk, constraint: width }, None, Some("width")).unwrap();
    let prism = extrude(&mut s, sk, 4.0);
    let (mut loaded, _) = reopen(&mut s, "transform-app-path.qcad");
    let edit = loaded.dimension_set(&named(&loaded, "width"), Some(&n(14.0)), None).unwrap();
    let b = edit.rebuild.bodies.into_iter().find(|b| b.id == prism).unwrap();
    close(b.volume.unwrap(), 14.0 * 6.0 * 4.0, "named dimension volume");
    close(b.bbox[3], 14.0 / 2.0, "named dimension max x");
    assert!(loaded.sketch_detail(sk).unwrap().entities.len() >= sides.len());
}

/// golden_sketch_transform::native_transform_hold_refuses_move_and_rotate_with_exact_archive_rollback: the old words
/// `fix` and `constraint 0`, nothing changed.
#[test]
fn a_fixed_point_refuses_move_and_rotate_atomically() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let held = line(&mut s, sk, json!({"x1": 1, "y1": 1, "x2": 5, "y2": 1, "dimensioned": false}));
    let fix = ConstrainSpec {
        kind: ConstraintKind::Fix,
        refs: vec![SketchRef::Id(held.points[0])],
        value: None,
        axis: DistAxis::Aligned,
        reference: false,
    };
    s.sketch_constrain(sk, &fix).unwrap();
    let words = "fix (constraint 0)";
    refused(&mut s, words, |s| s.sketch_transform_move(sk, &TransformSpec { entities: held.entities.clone(), dx: n(3.0), dy: n(2.0) }));
    refused(&mut s, words, |s| {
        s.sketch_transform_rotate(sk, &RotateSpec { entities: held.entities.clone(), centre: [n(0.0), n(0.0)], angle: n(90.0) })
    });
}

/// golden_sketch_point::native_point_creation_reuse_and_isolated_inspection.
#[test]
fn point_creation_reuse_and_isolated_inspection() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let p = s.sketch_point(sk, &n(8.0), &n(6.0), true).unwrap();
    assert!(!p.reused);
    let info = s.sketch_detail(sk).unwrap().summary;
    assert_eq!(info.dof, (0, 0));
    assert!(info.contours.is_empty());
    assert_eq!(info.isolated_points.len(), 1);
    assert!(info.isolated_points[0].dimensioned);
    assert_eq!(info.isolated_points[0].id, p.point);
    let before = state(&s);
    let reused = s.sketch_point(sk, &n(8.0000005), &n(6.0), true).unwrap();
    assert!(reused.reused);
    assert_eq!(reused.point, p.point);
    assert_eq!(state(&s), before, "reuse adds no constraints or edits");
    let zero = s.sketch_point(sk, &n(0.0), &n(0.0), true).unwrap();
    let detail = s.sketch_detail(sk).unwrap();
    assert!(detail.points.iter().any(|q| q.id == zero.point && q.role.is_none()), "not a frame point");
    let ties: Vec<_> = detail.constraints.iter().filter(|c| c.points.contains(&zero.point)).map(|c| c.kind.as_str()).collect();
    // 0.1.1: two point_on_line rows on the axes; QymCAD 0.2: vertical and horizontal to the frame point (its literal
    // zero coordinates take geometric ties, as the app lays them).
    assert_eq!(ties, ["vertical", "horizontal"]);
    let free = s.sketch_point(sk, &n(20.0), &n(30.0), false).unwrap();
    let info = s.sketch_detail(sk).unwrap().summary;
    assert_eq!(info.dof, (2, 0));
    assert!(!info.isolated_points.iter().find(|q| q.id == free.point).unwrap().dimensioned);
    let construction = line(&mut s, sk, json!({"x1": 40, "y1": 40, "x2": 50, "y2": 40, "construction": true}));
    let before = state(&s);
    let endpoint = s.sketch_point(sk, &n(40.0), &n(40.0), true).unwrap();
    assert!(endpoint.reused);
    assert_eq!(endpoint.point, construction.points[0]);
    assert_eq!(state(&s), before);
    assert!(!s.sketch_detail(sk).unwrap().summary.isolated_points.iter().any(|q| q.id == endpoint.point));
}

/// golden_sketch_point::isolated_points_do_not_create_profiles_or_material: no contour, no extrusion; the stock is 420.
/// The revolve half is not ported (revolve is a later stage).
#[test]
fn isolated_points_do_not_create_profiles_or_material() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_point(sk, &n(20.0), &n(30.0), true).unwrap();
    refused(&mut s, "lies in no closed contour", |s| s.contours_at(sk, &[[n(20.0), n(30.0)]]));
    let args: Extrude = serde_json::from_value(json!({"sketch": sk, "height": 7, "op": "new_body"})).unwrap();
    refused(&mut s, "has no closed contour", |s| s.extrude(&args));
    let prism = stock(&mut s, sk);
    close(body(&s, prism).volume.unwrap(), 420.0, "isolated point adds no material");
}

/// golden_sketch_point::point_coordinates_have_unique_native_names_and_saved_app_drivers; the app edits are made through
/// the engine on the reopened file: px 12 -> (12, 6), py 10 -> (8, 10), point_x 14 -> (14, 6), point_y 11 -> (8, 11);
/// the material stays 420.
#[test]
fn point_coordinates_have_unique_names_and_saved_drivers() {
    let mut s = Session::new_part().unwrap();
    s.param_set("px", &n(8.0)).unwrap();
    s.param_set("py", &n(6.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let point = s.sketch_point(sk, &e("px"), &e("py"), true).unwrap().point;
    let rows = coordinate_rows(&s, sk, point);
    // 0.1.1: two `distance_point_line` rows; QymCAD 0.2: `distance_x` and `distance_y` (the app's coordinate dimensions).
    assert_eq!(rows.iter().map(|c| c.kind.as_str()).collect::<Vec<_>>(), ["distance_x", "distance_y"]);
    for (row, name) in rows.iter().zip(["point_x", "point_y"]) {
        s.dimension_set(&DimensionTarget::Sketch { sketch: sk, constraint: row.index }, None, Some(name)).unwrap();
    }
    let prism = stock(&mut s, sk);
    let (loaded, path) = reopen(&mut s, "point-app-drivers.qcad");
    at(&loaded, sk, point, 8.0, 6.0);
    assert_eq!(loaded.info().named_dimensions.len(), 2);
    for (name, value, x, y) in [("px", 12.0, 12.0, 6.0), ("py", 10.0, 8.0, 10.0)] {
        let mut edited = Session::open(&path).unwrap().0;
        let rebuild = edited.param_set(name, &n(value)).unwrap();
        at(&edited, sk, point, x, y);
        close(rebuild.bodies.iter().find(|b| b.id == prism).unwrap().volume.unwrap(), 420.0, "point edit cannot change material");
    }
    for (name, value, x, y) in [("point_x", 14.0, 14.0, 6.0), ("point_y", 11.0, 8.0, 11.0)] {
        let mut edited = Session::open(&path).unwrap().0;
        let edit = edited.dimension_set(&named(&edited, name), Some(&n(value)), None).unwrap();
        at(&edited, sk, point, x, y);
        let volume = edit.rebuild.bodies.iter().find(|b| b.id == prism).unwrap().volume.unwrap();
        close(volume, 420.0, "named point edit cannot change material");
    }
}

/// golden_sketch_point::signed_zero_formula_coordinates_and_refusals_are_archive_atomic.
#[test]
fn signed_formula_coordinates_and_refusals_are_atomic() {
    let mut s = Session::new_part().unwrap();
    s.param_set("px", &n(-8.0)).unwrap();
    s.param_set("py", &n(0.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    // 0.1.1: (-8, 0) with two editable formula rows; QymCAD 0.2 refuses a formula coordinate that evaluates to zero
    // (its coordinate dimension is a distance, which must be greater than zero).
    refused(&mut s, "A dimension must be greater than zero", |s| s.sketch_point(sk, &e("px"), &e("py"), true));
    // The rest of the old oracle from a non-zero start: py 4 first, then the same moves and refusals.
    s.param_set("py", &n(4.0)).unwrap();
    let point = s.sketch_point(sk, &e("px"), &e("py"), true).unwrap().point;
    at(&s, sk, point, -8.0, 4.0);
    assert_eq!(coordinate_rows(&s, sk, point).len(), 2, "formula coordinates stay editable");
    s.param_set("px", &n(-12.0)).unwrap();
    s.param_set("py", &n(4.0)).unwrap();
    at(&s, sk, point, -12.0, 4.0);
    stock(&mut s, sk);
    // The native distance keeps its side: a sign change is refused, not a silent mirror.
    refused(&mut s, "past the limits", |s| s.param_set("px", &n(3.0)));
    refused(&mut s, "finite", |s| s.sketch_point(sk, &Num::Value(f64::NAN), &n(1.0), true));
    at(&s, sk, point, -12.0, 4.0);
}

/// golden_sketch_point::a_negative_coordinate_retains_its_side_after_touching_zero.
#[test]
fn a_negative_coordinate_keeps_its_side() {
    let mut s = Session::new_part().unwrap();
    s.param_set("px", &n(-8.0)).unwrap();
    s.param_set("py", &n(-6.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let point = s.sketch_point(sk, &e("px"), &e("py"), true).unwrap().point;
    // 0.1.1: px and py go to 0 and the point to (0, 0); QymCAD 0.2 refuses a zero distance ("zero is no value here"),
    // the point stays at (-8, -6).
    refused(&mut s, "zero is no value here", |s| s.param_set("px", &n(0.0)));
    refused(&mut s, "zero is no value here", |s| s.param_set("py", &n(0.0)));
    at(&s, sk, point, -8.0, -6.0);
    for (row, name) in coordinate_rows(&s, sk, point).iter().zip(["negative_x", "negative_y"]) {
        s.dimension_set(&DimensionTarget::Sketch { sketch: sk, constraint: row.index }, None, Some(name)).unwrap();
    }
    stock(&mut s, sk);
    let (_, path) = reopen(&mut s, "negative-point.qcad");
    // The old app driver edits keep the negative side: negative_x 14 -> x -14, negative_y 11 -> y -11.
    // 0.1.1: the other coordinate was 0 (touched zero before); QymCAD 0.2: it stays at -6 / -8.
    for (name, x, y) in [("negative_x", -14.0, -6.0), ("negative_y", -8.0, -11.0)] {
        let mut edited = Session::open(&path).unwrap().0;
        let value = if name == "negative_x" { 14.0 } else { 11.0 };
        edited.dimension_set(&named(&edited, name), Some(&n(value)), None).unwrap();
        at(&edited, sk, point, x, y);
    }
    s.param_set("px", &n(-12.0)).unwrap();
    s.param_set("py", &n(-10.0)).unwrap();
    at(&s, sk, point, -12.0, -10.0);
}

/// golden_sketch_point::coordinate_sign_guard_survives_point_reuse_by_an_entity.
#[test]
fn coordinate_sign_guard_survives_point_reuse_by_an_entity() {
    let mut s = Session::new_part().unwrap();
    s.param_set("px", &n(8.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let point = s.sketch_point(sk, &e("px"), &n(6.0), true).unwrap().point;
    let reuse = line(&mut s, sk, json!({"x1": 8, "y1": 6, "x2": 20, "y2": 10, "construction": true, "dimensioned": false}));
    assert_eq!(reuse.points[0], point);
    stock(&mut s, sk);
    refused(&mut s, "past the limits", |s| s.param_set("px", &n(-3.0)));
    at(&s, sk, point, 8.0, 6.0);
}

/// golden_sketch_point::numeric_string_coordinates_keep_valid_native_formulas: (-8, 0); numeric_x 14 -> (-14, 0).
#[test]
fn numeric_string_coordinates_keep_valid_formulas() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let point = s.sketch_point(sk, &e(" -8e0 "), &e("0e0"), true).unwrap().point;
    at(&s, sk, point, -8.0, 0.0);
    s.param_set("unrelated", &n(1.0)).unwrap();
    let rows = coordinate_rows(&s, sk, point);
    // 0.1.1: two editable coordinate rows; QymCAD 0.2: the zero string evaluates to a literal zero and takes a
    // horizontal tie, so only x keeps a dimension (with the string as its formula).
    assert_eq!(rows.iter().map(|c| (c.kind.as_str(), c.expr.as_deref())).collect::<Vec<_>>(), [("distance_x", Some("-( -8e0 )"))]);
    let detail = s.sketch_detail(sk).unwrap();
    assert!(detail.constraints.iter().any(|c| c.kind == "horizontal" && c.points.contains(&point)));
    s.dimension_set(&DimensionTarget::Sketch { sketch: sk, constraint: rows[0].index }, None, Some("numeric_x")).unwrap();
    stock(&mut s, sk);
    let (mut loaded, _) = reopen(&mut s, "numeric-string-point.qcad");
    at(&loaded, sk, point, -8.0, 0.0);
    loaded.dimension_set(&named(&loaded, "numeric_x"), Some(&n(14.0)), None).unwrap();
    at(&loaded, sk, point, -14.0, 0.0);
}
