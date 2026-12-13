//! Stage 3, the rest: a sketch pattern follows its source (golden_pattern_source f5_*, without the 0.1.1 files written
//! record by record and the app edits) and the imported cases of golden_sketch_import, with the 0.1.1 oracles. QymCAD
//! 0.2 moves the copies of a moved source in place, so an extrusion keeps them; where it lays copies anew (another
//! shape or count) the extrusion keeps only the source, and those old tests are not ported (see the report).

use qymcad_engine::*;
use serde_json::json;
use std::f64::consts::PI;

fn n(v: f64) -> Num {
    Num::Value(v)
}
fn e(v: &str) -> Num {
    Num::Expr(v.into())
}
fn xy() -> PlaneRef {
    PlaneRef::Base(BaseName::XY)
}
fn close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!((actual - expected).abs() <= tolerance, "{what}: {actual} vs {expected}");
}
pub(crate) fn linear(count: Num, dx: Num, dy: Num) -> SketchPatternKind {
    SketchPatternKind::Linear { count, dx, dy, count2: None, dx2: None, dy2: None }
}
/// The document as the tools read it: timeline, sketches in detail, bodies (volumes aside), diagnostics and parameters.
fn state(s: &Session) -> String {
    let info = s.info();
    let sketches: Vec<_> = info.sketches.iter().map(|sketch| format!("{:?}", s.sketch_detail(sketch.id).unwrap())).collect();
    let bodies: Vec<_> = info.bodies.iter().map(|b| (b.id, b.slot, b.bbox)).collect();
    format!("{:?} {bodies:?} {:?} {:?} {sketches:?}", info.timeline, info.errors, s.params())
}
/// The old `extrude`: height 2, a new body, optionally picked by points.
pub(crate) fn extrude(s: &mut Session, sketch: Id, picks: Option<serde_json::Value>) -> Id {
    let mut args = json!({"sketch": sketch, "height": 2, "op": "new_body"});
    if let Some(picks) = picks {
        args["profiles_at"] = picks;
    }
    let (id, report) = s.extrude(&serde_json::from_value(args).unwrap()).unwrap();
    assert!(report.errors.is_empty() && report.warnings.is_empty(), "{report:?}");
    id
}
pub(crate) fn body(s: &Session, id: Id) -> BodyInfo {
    s.result_bodies().into_iter().find(|b| b.id == id).unwrap()
}
/// The body's bounds, each within `tolerance` (curved bounds carry mesh deflection, F-066).
pub(crate) fn bbox(s: &Session, id: Id, expected: [f64; 6], tolerance: f64) {
    for (actual, want) in body(s, id).bbox.into_iter().zip(expected) {
        close(actual, want, tolerance, "body bbox");
    }
}
pub(crate) fn rect(s: &mut Session, sketch: Id, cx: Num, cy: f64, w: f64, h: f64) -> Vec<Id> {
    s.sketch_rectangle(sketch, &serde_json::from_value(json!({"cx": cx, "cy": cy, "w": w, "h": h})).unwrap()).unwrap()
}
pub(crate) fn coordinates(s: &Session, sketch: Id) -> Vec<(f64, f64)> {
    s.sketch_detail(sketch).unwrap().points.iter().map(|p| (p.x, p.y)).collect()
}
/// Every point of the source curves has its copy k = 1..count at `place(k, point)` (the old `matches`: an instance is
/// the transformed final source). Returns the number of points checked.
pub(crate) fn copies_follow(
    s: &Session,
    sketch: Id,
    source: &[Id],
    count: usize,
    place: impl Fn(usize, (f64, f64)) -> (f64, f64),
) -> usize {
    let detail = s.sketch_detail(sketch).unwrap();
    let at = |id: Id| detail.points.iter().find(|p| p.id == id).map(|p| (p.x, p.y)).unwrap();
    let mut checked = 0;
    for curve in detail.entities.iter().filter(|c| source.contains(&c.id)) {
        for p in curve.points.iter().map(|id| at(*id)) {
            for k in 1..count {
                let (x, y) = place(k, p);
                assert!(
                    detail.points.iter().any(|q| (q.x - x).abs() < 1e-7 && (q.y - y).abs() < 1e-7),
                    "no copy {k} of ({}, {}) at ({x}, {y})",
                    p.0,
                    p.1
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0);
    checked
}
fn hexagon(width: f64) -> (f64, f64) {
    let r = width / 1.7320508;
    (r, r * (PI / 3.0).sin())
}
/// golden_pattern_source `minimal`: a hexagon at (margin + w/2, span/2), patterned leg_n x step in y, extruded 2.
fn minimal() -> (Session, Id, Id, SketchPatternResult) {
    let mut s = Session::new_part().unwrap();
    for (name, value) in [("leg_span", n(40.0)), ("leg_w", n(6.0)), ("leg_n", n(3.0)), ("leg_margin", n(5.0)), ("step", e("leg_w+4"))] {
        assert!(s.param_set(name, &value).unwrap().errors.is_empty());
    }
    let sk = s.sketch_create(&xy(), Some("minimal_hex")).unwrap();
    let spec = json!({"cx": "leg_margin+leg_w/2", "cy": "leg_span/2", "sides": 6, "r": "leg_w/1.7320508"});
    let source = s.sketch_polygon_sides(sk, &serde_json::from_value(spec).unwrap(), &n(6.0)).unwrap().entities;
    let pattern = s.sketch_pattern_create(sk, &source, &linear(e("leg_n"), n(0.0), e("step"))).unwrap();
    let body = extrude(&mut s, sk, None);
    (s, sk, body, pattern)
}
fn minimal_follows(s: &Session, sk: Id, pattern: &SketchPatternResult, step: f64) {
    copies_follow(s, sk, &pattern.source, 3, |k, (x, y)| (x, y + k as f64 * step));
}
/// golden_pattern_source `free_rect`: the free square [2,4]^2, three copies +10 in x, extruded.
fn free_rect() -> (Session, Id, Vec<Id>, Id) {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let corners = json!({"points": [[2, 2], [4, 2], [4, 4], [2, 4]], "closed": true, "dimensioned": false});
    let source = s.sketch_polyline(sk, &serde_json::from_value(corners).unwrap()).unwrap().entities;
    s.sketch_pattern_create(sk, &source, &linear(n(3.0), n(10.0), n(0.0))).unwrap();
    let body = extrude(&mut s, sk, None);
    (s, sk, source, body)
}
/// golden_pattern_source `dimension_fixture`: the centred 10 x 6 rectangle, three copies +20, its width row.
fn dimension_fixture() -> (Session, Id, Vec<Id>, Id, DimensionTarget) {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let source = rect(&mut s, sk, n(0.0), 0.0, 10.0, 6.0);
    let constraint = s.sketch_detail(sk).unwrap().constraints.into_iter().find(|c| c.value == Some(10.0)).unwrap().index;
    s.sketch_pattern_create(sk, &source, &linear(n(3.0), n(20.0), n(0.0))).unwrap();
    let body = extrude(&mut s, sk, None);
    (s, sk, source, body, DimensionTarget::Sketch { sketch: sk, constraint })
}
/// golden_pattern_source `free_circle`: a circle at (2, 2) of diameter 2 whose x is free, three copies +10.
fn free_circle() -> (Session, Id, Id, Id) {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let source = s.sketch_circle(sk, &n(2.0), &n(2.0), &n(2.0), false).unwrap();
    let detail = s.sketch_detail(sk).unwrap();
    let point = detail.entities.iter().find(|c| c.id == source).unwrap().points[0];
    let x = detail.constraints.iter().find(|c| c.kind == "distance_x" && c.points.contains(&point)).unwrap().index;
    s.sketch_remove_constraint(sk, x).unwrap();
    s.sketch_pattern_create(sk, &[source], &linear(n(3.0), n(10.0), n(0.0))).unwrap();
    let body = extrude(&mut s, sk, None);
    bbox(&s, body, [1.0, 1.0, 0.0, 23.0, 3.0, 2.0], 0.005);
    (s, sk, point, body)
}
/// A 2 x 2 square at (x, 0) with x = 3, patterned by `kind`, extruded (optionally picked).
fn square_at_x(x: f64, kind: &SketchPatternKind, picks: Option<serde_json::Value>) -> (Session, Id, Vec<Id>, Id) {
    let mut s = Session::new_part().unwrap();
    assert!(s.param_set("x", &n(x)).unwrap().errors.is_empty());
    let sk = s.sketch_create(&xy(), None).unwrap();
    let source = rect(&mut s, sk, e("x"), 0.0, 2.0, 2.0);
    s.sketch_pattern_create(sk, &source, kind).unwrap();
    let body = extrude(&mut s, sk, picks);
    (s, sk, source, body)
}
fn moved(s: &mut Session, name: &str, value: f64) {
    let r = s.param_set(name, &n(value)).unwrap();
    assert!(r.errors.is_empty() && r.warnings.is_empty(), "{r:?}");
}

/// golden_pattern_source::f5_source_only_param_set_moves_instances_and_brep: margin 10 -> centres (13, 20 + 10k).
#[test]
fn a_source_only_parameter_moves_the_copies_and_the_body() {
    let (mut s, sk, body, pattern) = minimal();
    moved(&mut s, "leg_margin", 10.0);
    minimal_follows(&s, sk, &pattern, 10.0);
    let (r, h) = hexagon(6.0);
    bbox(&s, body, [13.0 - r, 20.0 - h, 0.0, 13.0 + r, 40.0 + h, 2.0], 1e-6);
}

/// golden_pattern_source::f5_sketch_edit_source_transform_refreshes: +3 in x, the last copy ends at 27.
#[test]
fn a_moved_source_moves_its_copies() {
    let (mut s, sk, source, body) = free_rect();
    s.sketch_edit(sk, |s| s.sketch_transform_move(sk, &TransformSpec { entities: source.clone(), dx: n(3.0), dy: n(0.0) })).unwrap();
    copies_follow(&s, sk, &source, 3, |k, (x, y)| (x + 10.0 * k as f64, y));
    bbox(&s, body, [5.0, 2.0, 0.0, 27.0, 4.0, 2.0], 1e-6);
}

/// golden_pattern_source::f5_dimension_source_final_solve_refreshes: width 14, corners (±7, ±3), copies to 47.
#[test]
fn a_source_dimension_edit_moves_the_copies() {
    let (mut s, sk, source, body, target) = dimension_fixture();
    assert!(s.dimension_set(&target, Some(&n(14.0)), None).unwrap().rebuild.errors.is_empty());
    copies_follow(&s, sk, &source, 3, |k, (x, y)| (x + 20.0 * k as f64, y));
    let points = coordinates(&s, sk);
    for (x, y) in [(-7.0, -3.0), (7.0, -3.0), (7.0, 3.0), (-7.0, 3.0)] {
        assert!(points.iter().any(|p| (p.0 - x).abs() < 1e-7 && (p.1 - y).abs() < 1e-7), "missing source corner ({x}, {y})");
    }
    bbox(&s, body, [-7.0, -3.0, 0.0, 47.0, 3.0, 2.0], 1e-6);
}

/// golden_pattern_source::f5_constrain_source_refreshes: x = 8, circles at 8 + 10k.
#[test]
fn a_source_constraint_moves_the_copies() {
    let (mut s, sk, point, body) = free_circle();
    let spec = ConstrainSpec {
        kind: ConstraintKind::Distance,
        refs: vec![SketchRef::Frame(FrameRef::Origin), SketchRef::Id(point)],
        value: Some(n(8.0)),
        axis: DistAxis::X,
        reference: false,
    };
    s.sketch_edit(sk, |s| s.sketch_constrain(sk, &spec)).unwrap();
    close(s.sketch_detail(sk).unwrap().points.iter().find(|p| p.id == point).unwrap().x, 8.0, 1e-7, "constrained source x");
    bbox(&s, body, [7.0, 1.0, 0.0, 29.0, 3.0, 2.0], 0.005);
}

/// golden_pattern_source::f5_circular_source_only_move and f5_grid_source_only_move.
#[test]
fn circular_and_grid_copies_follow_their_source() {
    let circular = SketchPatternKind::Circular { count: n(4.0), centre: [n(0.0), n(0.0)], angle: n(360.0) };
    let (mut s, sk, source, body) = square_at_x(10.0, &circular, None);
    moved(&mut s, "x", 20.0);
    copies_follow(&s, sk, &source, 4, |k, (x, y)| {
        let (sin, cos) = (90.0 * k as f64).to_radians().sin_cos();
        (x * cos - y * sin, x * sin + y * cos)
    });
    bbox(&s, body, [-21.0, -21.0, 0.0, 21.0, 21.0, 2.0], 1e-6);

    let grid =
        SketchPatternKind::Linear { count: n(3.0), dx: n(10.0), dy: n(0.0), count2: Some(n(2.0)), dx2: Some(n(0.0)), dy2: Some(n(8.0)) };
    let (mut s, sk, source, body) = square_at_x(3.0, &grid, None);
    moved(&mut s, "x", 6.0);
    // The native enumeration is i-outer, j-inner: copy k is (k / 2) steps in x and (k % 2) in y.
    copies_follow(&s, sk, &source, 6, |k, (x, y)| (x + 10.0 * (k / 2) as f64, y + 8.0 * (k % 2) as f64));
    bbox(&s, body, [5.0, -1.0, 0.0, 27.0, 9.0, 2.0], 1e-6);
}

/// golden_pattern_source::f5_subset_pick_retains_instance_position and f5_subset_prefix_pick_does_not_expand_to_full_pattern.
#[test]
fn a_picked_subset_keeps_its_copies() {
    for (picks, expected) in
        [(json!([[13, 0], [33, 0]]), [15.0, -1.0, 0.0, 37.0, 1.0, 2.0]), (json!([[3, 0], [13, 0]]), [5.0, -1.0, 0.0, 17.0, 1.0, 2.0])]
    {
        let (mut s, sk, source, body) = square_at_x(3.0, &linear(n(4.0), n(10.0), n(0.0)), Some(picks));
        moved(&mut s, "x", 6.0);
        copies_follow(&s, sk, &source, 4, |k, (x, y)| (x + 10.0 * k as f64, y));
        bbox(&s, body, expected, 1e-6);
        close(body_volume(&s, body), 2.0 * 2.0 * 2.0 * 2.0, 1e-6, "two selected prisms");
    }
}
fn body_volume(s: &Session, id: Id) -> f64 {
    body(s, id).volume.unwrap()
}

/// golden_pattern_source::f5_unrelated_sketch_instance_ids_and_coordinates_unchanged.
#[test]
fn an_unrelated_sketch_keeps_its_copies() {
    let (mut s, sk, _, pattern) = minimal();
    let other = s.sketch_create(&xy(), None).unwrap();
    let source = rect(&mut s, other, n(0.0), 100.0, 2.0, 2.0);
    s.sketch_pattern_create(other, &source, &linear(n(3.0), n(10.0), n(0.0))).unwrap();
    let before = format!("{:?}", s.sketch_detail(other).unwrap());
    moved(&mut s, "leg_margin", 10.0);
    minimal_follows(&s, sk, &pattern, 10.0);
    assert_eq!(format!("{:?}", s.sketch_detail(other).unwrap()), before, "ids and coordinates unchanged");
}

/// golden_pattern_source::f5_undo_restores_source_instances_and_brep_in_one_step: one undo; a failed two-step call
/// changes nothing.
#[test]
fn undo_restores_the_source_copies_and_body_in_one_step() {
    let (mut s, sk, prism, pattern) = minimal();
    let before = coordinates(&s, sk);
    let old_bbox = body(&s, prism).bbox;
    let snapshot = s.begin_tool_edit().unwrap();
    let r = s.param_set("leg_margin", &n(10.0));
    s.finish_tool_edit(snapshot, r.is_ok()).unwrap();
    assert!(r.unwrap().errors.is_empty());
    minimal_follows(&s, sk, &pattern, 10.0);
    s.undo().unwrap();
    assert_eq!(coordinates(&s, sk), before);
    assert_eq!(body(&s, prism).bbox, old_bbox);
    let before = state(&s);
    let snapshot = s.begin_tool_edit().unwrap();
    s.param_set("leg_margin", &n(10.0)).unwrap();
    assert!(s.param_set("leg_n", &n(100001.0)).is_err());
    s.finish_tool_edit(snapshot, false).unwrap();
    assert_eq!(state(&s), before);
}

/// golden_pattern_source::f5_chained_pattern_refused_before_mutation: every copy as a new source is refused.
#[test]
fn a_chained_pattern_is_refused_before_mutation() {
    let (mut s, sk, _, pattern) = minimal();
    let before = state(&s);
    let error = s.sketch_pattern_create(sk, &pattern.created_instances, &linear(n(2.0), n(100.0), n(0.0))).unwrap_err().to_string();
    assert!(error.contains("is an instance of sketch pattern"), "{error}");
    assert_eq!(state(&s), before);
}

/// golden_pattern_source::f5_named_source_propagation_refreshes_reached_sketch: the named width drives another sketch's
/// source; at 14 its copies stand at 24 and 34.
#[test]
fn a_named_source_reaches_another_sketch() {
    let (mut s, _, _, _, target) = dimension_fixture();
    assert!(s.dimension_set(&target, None, Some("moving_centre")).unwrap().rebuild.errors.is_empty());
    let other = s.sketch_create(&xy(), Some("named_follower")).unwrap();
    let source = rect(&mut s, other, e("moving_centre"), 100.0, 2.0, 2.0);
    s.sketch_pattern_create(other, &source, &linear(n(3.0), n(10.0), n(0.0))).unwrap();
    let body = extrude(&mut s, other, None);
    assert!(s.dimension_set(&target, Some(&n(14.0)), None).unwrap().rebuild.errors.is_empty());
    copies_follow(&s, other, &source, 3, |k, (x, y)| (x + 10.0 * k as f64, y));
    bbox(&s, body, [13.0, 99.0, 0.0, 35.0, 101.0, 2.0], 1e-6);
}

/// golden_pattern_source::f5_sketch_add_join_dimensions_move_source.
#[test]
fn a_line_joining_the_source() {
    let (mut s, sk, point, body) = free_circle();
    let x = 2.0 + 0.0000005;
    let spec = json!({"x1": x, "y1": 2, "x2": x, "y2": 5, "construction": true});
    let (added, _) = s.sketch_edit(sk, |s| s.sketch_line(sk, &serde_json::from_value(spec).unwrap())).unwrap();
    assert_eq!(added.points[0], point, "new line joins the source centre");
    // 0.1.1: the joined centre moves to the new driving x = 2 + 5e-7; QymCAD 0.2: the joined point keeps x = 2.
    let centre = s.sketch_detail(sk).unwrap().points.into_iter().find(|p| p.id == point).unwrap();
    close(centre.x, 2.0, 1e-9, "joined source x");
    bbox(&s, body, [x - 1.0, 1.0, 0.0, x + 2.0 * 10.0 + 1.0, 3.0, 2.0], 0.005);
}

/// golden_pattern_source::f5_polygon_subset_pick_keeps_hexagons_with_construction_circle: copies 1 and 2 picked, after
/// margin 10 at (13, 30) and (13, 40); two hexagonal prisms.
#[test]
fn a_polygon_subset_pick_keeps_its_hexagons() {
    let (mut s, sk, _, pattern) = minimal();
    let selected = extrude(&mut s, sk, Some(json!([[8, 30], [8, 40]])));
    moved(&mut s, "leg_margin", 10.0);
    minimal_follows(&s, sk, &pattern, 10.0);
    let (r, h) = hexagon(6.0);
    bbox(&s, selected, [13.0 - r, 30.0 - h, 0.0, 13.0 + r, 40.0 + h, 2.0], 1e-6);
    close(body_volume(&s, selected), 2.0 * (3.0 * 3.0_f64.sqrt() / 2.0) * r * r * 2.0, 1e-6, "two selected hexagonal prisms");
}

/// golden_pattern_source::f5_disconnected_source_subset_keeps_only_second_contour_of_copy_one: the second square of
/// copy 1, (13, 5) -> (16, 5). The old check of the extrusion's contour entities has no public reader here.
#[test]
fn a_disconnected_source_subset_keeps_one_contour() {
    let mut s = Session::new_part().unwrap();
    s.param_set("x", &n(3.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let mut source = rect(&mut s, sk, e("x"), 0.0, 2.0, 2.0);
    source.extend(rect(&mut s, sk, e("x"), 5.0, 2.0, 2.0));
    let pattern = s.sketch_pattern_create(sk, &source, &linear(n(3.0), n(10.0), n(0.0))).unwrap();
    assert_eq!(pattern.created_instances.len(), 2 * 12, "two copies of eight sides and four diagonals");
    let body = extrude(&mut s, sk, Some(json!([[13, 5]])));
    bbox(&s, body, [12.0, 4.0, 0.0, 14.0, 6.0, 2.0], 1e-6);
    moved(&mut s, "x", 6.0);
    copies_follow(&s, sk, &source, 3, |k, (x, y)| (x + 10.0 * k as f64, y));
    bbox(&s, body, [15.0, 4.0, 0.0, 17.0, 6.0, 2.0], 1e-6);
    close(body_volume(&s, body), 8.0, 1e-6, "one selected square prism");
}

/// golden_pattern_source::f5_dimension_source_position_refreshes_after_solve: x 3 -> 6, on the x axis.
#[test]
fn a_source_position_edit_moves_the_copies() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let source = s.sketch_circle(sk, &n(3.0), &n(0.0), &n(2.0), false).unwrap();
    let constraint = s.sketch_detail(sk).unwrap().constraints.into_iter().find(|c| c.value == Some(3.0)).unwrap().index;
    s.sketch_pattern_create(sk, &[source], &linear(n(3.0), n(10.0), n(0.0))).unwrap();
    let body = extrude(&mut s, sk, None);
    let result = s.dimension_set(&DimensionTarget::Sketch { sketch: sk, constraint }, Some(&n(6.0)), None).unwrap();
    assert!(result.rebuild.errors.is_empty(), "{:?}", result.rebuild);
    copies_follow(&s, sk, &[source], 3, |k, (x, y)| (x + 10.0 * k as f64, y));
    let detail = s.sketch_detail(sk).unwrap();
    let centre = detail.entities.iter().find(|c| c.id == source).unwrap().points[0];
    let centre = detail.points.iter().find(|p| p.id == centre).unwrap();
    close(centre.x, 6.0, 1e-7, "edited source x");
    close(centre.y, 0.0, 1e-7, "source stays on the x axis");
    bbox(&s, body, [5.0, -1.0, 0.0, 27.0, 1.0, 2.0], 0.005);
}

/// golden_pattern_source::f5r_explicit_pick_of_a_nested_contour_survives_a_source_move: the inner disc of copy 1.
#[test]
fn an_explicit_pick_of_a_nested_contour_survives_a_source_move() {
    let mut s = Session::new_part().unwrap();
    s.param_set("x", &n(3.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let outer = s.sketch_circle(sk, &e("x"), &n(0.0), &n(4.0), false).unwrap();
    let inner = s.sketch_circle(sk, &e("x"), &n(0.0), &n(2.0), false).unwrap();
    s.sketch_pattern_create(sk, &[outer, inner], &linear(n(3.0), n(10.0), n(0.0))).unwrap();
    let body = extrude(&mut s, sk, Some(json!([[13, 0]])));
    close(body_volume(&s, body), 2.0 * PI, 1e-5, "inner disc");
    moved(&mut s, "x", 6.0);
    copies_follow(&s, sk, &[outer, inner], 3, |k, (x, y)| (x + 10.0 * k as f64, y));
    close(body_volume(&s, body), 2.0 * PI, 1e-5, "still the inner disc");
    bbox(&s, body, [15.0, -1.0, 0.0, 17.0, 1.0, 2.0], 0.005);
}

fn square_dxf(name: &str, size: f64) -> std::path::PathBuf {
    let path = crate::scratch::path(name);
    let text = format!("0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n{size}\n20\n0\n10\n{size}\n20\n{size}\n10\n0\n20\n{size}\n0\nENDSEC\n0\nEOF\n");
    std::fs::write(&path, text).unwrap();
    path
}

/// golden_sketch_import::imported_square_pattern_move_extrude, its move half: one side of the imported source moved +1
/// (one copy point at x 16), the patterned body stays 1200.
#[test]
fn a_moved_imported_source_moves_its_copies() {
    let mut s = Session::new_part().unwrap();
    let r = s.sketch_import(&square_dxf("pattern-move.dxf", 10.0), None, &xy(), None, &n(1.0)).unwrap();
    let source: Vec<Id> = s.sketch_detail(r.sketch).unwrap().entities.iter().map(|c| c.id).collect();
    let pattern = s.sketch_pattern_create(r.sketch, &source, &linear(n(3.0), n(15.0), n(0.0))).unwrap();
    let args = json!({"sketch": r.sketch, "height": 4, "op": "new_body"});
    let (body, _) = s.extrude(&serde_json::from_value(args).unwrap()).unwrap();
    close(body_volume(&s, body), 1200.0, 1e-6, "patterned square volume");
    let spec = TransformSpec { entities: vec![source[0]], dx: n(1.0), dy: n(0.0) };
    let (_, rebuild) = s.sketch_edit(r.sketch, |s| s.sketch_transform_move(r.sketch, &spec)).unwrap();
    let detail = s.sketch_detail(r.sketch).unwrap();
    let copy = detail.entities.iter().find(|c| c.id == pattern.created_instances[0]).unwrap();
    assert!(copy.points.iter().any(|id| detail.points.iter().any(|p| p.id == *id && (p.x - 16.0).abs() < 1e-9)), "{copy:?}");
    let moved = rebuild.unwrap().bodies.into_iter().find(|b| b.id == body).unwrap();
    close(moved.volume.unwrap(), 1200.0, 1e-6, "moved patterned square volume");
}

/// golden_sketch_import::nested_contour_pick_semantics: the square and its nested circle, both picked, fill 10 x 10 x 2.
#[test]
fn nested_contour_pick_semantics() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    rect(&mut s, sk, n(0.0), 0.0, 10.0, 10.0);
    s.sketch_circle(sk, &n(0.0), &n(0.0), &n(2.0), false).unwrap();
    let contours = s.sketch_detail(sk).unwrap().summary.contours;
    assert_eq!(contours.len(), 2);
    assert!(contours.iter().any(|c| c.parent.is_some()), "circle must be nested: {contours:?}");
    let ids: Vec<Id> = contours.iter().map(|c| c.id).collect();
    let (body, _) =
        s.extrude(&serde_json::from_value(json!({"sketch": sk, "profiles": ids, "height": 2, "op": "new_body"})).unwrap()).unwrap();
    close(body_volume(&s, body), 200.0, 1e-6, "nested contour fill volume");
}

/// The diameter rows of a sketch: value and formula, in the order of `sketch_info`.
fn diameters(s: &Session, sk: Id) -> Vec<(usize, f64, Option<String>)> {
    let detail = s.sketch_detail(sk).unwrap();
    detail.constraints.iter().filter(|c| c.kind == "diameter").map(|c| (c.index, c.value.unwrap(), c.expr.clone())).collect()
}
/// The app writes the diameter of a pattern's copy as a number and keeps the formula of its laying beside it (`kept`);
/// an edit of the copy's row lands on the source. `sketch_info` says a formula only where one drives - at the source -
/// so a copy never shows the formula the source had when the copy was laid.
#[test]
fn a_copy_of_a_pattern_shows_no_formula_of_its_own() {
    let mut s = Session::new_part().unwrap();
    s.param_set("r", &4.0.into()).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let source = s.sketch_circle(sk, &n(0.0), &n(0.0), &e("2*r"), false).unwrap();
    s.sketch_pattern_create(sk, &[source], &linear(n(3.0), n(0.0), n(20.0))).unwrap();
    let rows = diameters(&s, sk);
    let said: Vec<_> = rows.iter().map(|(_, value, expr)| ((value * 1e6).round() / 1e6, expr.clone())).collect();
    assert_eq!(said, vec![(8.0, Some("2*r".to_owned())), (8.0, None), (8.0, None)]);
    let copy = DimensionTarget::Sketch { sketch: sk, constraint: rows[2].0 };
    s.dimension_set(&copy, Some(&n(9.0)), None).unwrap();
    let said: Vec<_> = diameters(&s, sk).iter().map(|(_, value, expr)| ((value * 1e6).round() / 1e6, expr.clone())).collect();
    assert_eq!(said, vec![(9.0, None), (9.0, None), (9.0, None)], "the edit of a copy's row is the source's");
}
