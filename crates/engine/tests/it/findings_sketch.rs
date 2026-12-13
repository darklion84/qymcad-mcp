//! Stage 8, the sketch layer: what QymCAD 0.2 does today under the conditions of the sketch findings of class "unknown"
//! (docs/FINDINGS.md F-040..F-141, see docs/port-0.2/FINDINGS-RECHECK-SKETCH.md). Each probe pins the present
//! behaviour; its first comment line says what 0.1.1 did.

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
fn line(s: &mut Session, sketch: Id, spec: serde_json::Value) -> Added {
    s.sketch_line(sketch, &serde_json::from_value(spec).unwrap()).unwrap()
}
fn point(s: &Session, sketch: Id, id: Id) -> PointInfo {
    s.sketch_detail(sketch).unwrap().points.into_iter().find(|p| p.id == id).unwrap()
}
fn entity(s: &Session, sketch: Id, id: Id) -> EntityInfo {
    s.sketch_detail(sketch).unwrap().entities.into_iter().find(|c| c.id == id).unwrap()
}
fn param(s: &mut Session, name: &str, value: f64) -> Rebuild {
    let r = s.param_set(name, &n(value)).unwrap();
    assert!(r.errors.is_empty(), "{r:?}");
    r
}
fn spec(kind: ConstraintKind, refs: Vec<SketchRef>, value: Option<Num>, axis: DistAxis, reference: bool) -> ConstrainSpec {
    ConstrainSpec { kind, refs, value, axis, reference }
}
/// The sketch and the bodies (volumes aside) as the tools read them.
fn state(s: &Session, sketch: Id) -> String {
    let bodies: Vec<_> = s.result_bodies().iter().map(|b| (b.id, b.bbox)).collect();
    format!("{:?} {bodies:?} {:?}", s.sketch_detail(sketch).unwrap(), s.params())
}
/// The whole sketch extruded 2 as a new body: its id and the rebuild.
fn extrude(s: &mut Session, sketch: Id, more: serde_json::Value) -> (Id, Rebuild) {
    let mut args = json!({"sketch": sketch, "height": 2, "op": "new_body"});
    for (k, v) in more.as_object().unwrap() {
        args[k] = v.clone();
    }
    let (id, report) = s.extrude(&serde_json::from_value(args).unwrap()).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    (id, report)
}
fn volume(s: &Session, body: Id) -> f64 {
    s.result_bodies().into_iter().find(|b| b.id == body).unwrap().volume.unwrap()
}
fn legacy_fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../legacy/engine-0.1.1/tests/fixtures").join(name)
}

// ---- portion 1: F-040 .. F-077 ----

/// 0.1.1-dev.20261001: one solve stopped short when an angle-held arm had to change length (fixed in 0.1.1).
#[test]
fn f040_an_angle_and_an_arc_driven_by_parameters_settle_in_one_edit() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "a", 30.0);
    param(&mut s, "R", 20.0);
    let sk = s.sketch_create(&xy(), None).unwrap();
    let base = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": 20, "y2": 0}));
    let arm = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": 8, "y2": 6, "dimensioned": false}));
    assert_eq!(arm.points[0], base.points[0], "the arm starts on the base's first point");
    let length = spec(
        ConstraintKind::Distance,
        vec![SketchRef::Id(arm.points[0]), SketchRef::Id(arm.points[1])],
        Some(n(10.0)),
        DistAxis::Aligned,
        false,
    );
    s.sketch_constrain(sk, &length).unwrap();
    let angle = spec(
        ConstraintKind::Angle,
        vec![SketchRef::Id(base.entities[0]), SketchRef::Id(arm.entities[0])],
        Some(e("a")),
        DistAxis::Aligned,
        false,
    );
    assert_eq!(s.sketch_constrain(sk, &angle).unwrap().dof, (0, 0));
    param(&mut s, "a", 60.0);
    let end = point(&s, sk, arm.points[1]);
    close(end.x, 5.0, 1e-9, "arm end x after one edit");
    close(end.y, 10.0 * (PI / 3.0).sin(), 1e-9, "arm end y after one edit");

    let arc = s
        .sketch_arc(sk, &serde_json::from_value(json!({"cx": 50, "cy": 0, "r": "R", "start_angle": 30, "end_angle": 120})).unwrap())
        .unwrap();
    param(&mut s, "R", 25.0);
    let detail = s.sketch_detail(sk).unwrap();
    let curve = detail.entities.iter().find(|c| c.id == arc.entities[0]).unwrap();
    close(curve.r.unwrap(), 25.0, 1e-9, "arc radius after one edit");
    let ends: Vec<_> = curve.points.iter().filter_map(|id| detail.points.iter().find(|p| p.id == *id)).map(|p| (p.x, p.y)).collect();
    for want in [30.0_f64, 120.0] {
        let (x, y) = (50.0 + 25.0 * want.to_radians().cos(), 25.0 * want.to_radians().sin());
        assert!(ends.iter().any(|p| (p.0 - x).abs() < 1e-9 && (p.1 - y).abs() < 1e-9), "no arc end at {want} deg: {ends:?}");
    }
}

/// 0.1.0: a slot's contact tangencies were invisible to the rank analysis (dof (4, 4)); fixed in 0.1.1 (#168).
#[test]
fn f041_a_dimensioned_slot_is_fully_defined_and_a_contact_tangent_counts() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_slot(sk, &serde_json::from_value(json!({"x1": 0, "y1": 0, "x2": 20, "y2": 0, "width": 6})).unwrap()).unwrap();
    let detail = s.sketch_detail(sk).unwrap();
    assert_eq!(detail.summary.dof, (0, 0), "{:?}", detail.constraints);
    let tangents = detail.constraints.iter().filter(|c| c.kind == "tangent").count();
    assert_eq!(tangents, 4, "the slot keeps its four native tangencies: {:?}", detail.constraints);
    // A tangency that holds, asked again: left out by the app and reported so (C2 measures it and lets it pass).
    let slot_curves: Vec<_> = detail.entities.iter().filter(|c| c.kind == "line" || c.kind == "arc").collect();
    let side = slot_curves.iter().find(|c| c.kind == "line" && !c.construction).unwrap().id;
    let cap = slot_curves.iter().find(|c| c.kind == "arc").unwrap().id;
    let again = spec(ConstraintKind::Tangent, vec![SketchRef::Id(side), SketchRef::Id(cap)], None, DistAxis::Aligned, false);
    let made = s.sketch_constrain(sk, &again).unwrap();
    assert_eq!(made.note.as_deref(), Some("the constraint already holds"));

    // A line ending on an arc end, made tangent there: one freedom goes, nothing redundant.
    let sk = s.sketch_create(&xy(), None).unwrap();
    let arc = s
        .sketch_arc(sk, &serde_json::from_value(json!({"cx": 0, "cy": 0, "r": 10, "start_angle": 30, "end_angle": 150})).unwrap())
        .unwrap();
    let detail = s.sketch_detail(sk).unwrap();
    let start =
        detail.points.iter().find(|p| arc.points.contains(&p.id) && (p.x - 10.0 * 30f64.to_radians().cos()).abs() < 1e-9).unwrap().clone();
    let tip = line(&mut s, sk, json!({"x1": start.x, "y1": start.y, "x2": start.x + 3.0, "y2": start.y - 8.0, "dimensioned": false}));
    assert_eq!(tip.points[0], start.id, "the line starts on the arc end");
    let before = s.sketch_detail(sk).unwrap().summary.dof;
    let tangent =
        spec(ConstraintKind::Tangent, vec![SketchRef::Id(tip.entities[0]), SketchRef::Id(arc.entities[0])], None, DistAxis::Aligned, false);
    let rows = s.sketch_detail(sk).unwrap().constraints.len();
    let unchanged = state(&s, sk);
    let error = s.sketch_constrain(sk, &tangent).unwrap_err().to_string();
    // QymCAD 0.2 judges this contact tangency held already (rank, `HeldTie::LeftOut`) and writes nothing although the
    // line still crosses the arc. The server answered "the constraint already holds"; since round C (C2) it measures
    // the tie the app left out and refuses it, the sketch as it was.
    assert!(error.contains("are not tangent"), "{error}");
    assert!(error.contains("judges this tangency held already and does not write it"), "{error}");
    assert_eq!(state(&s, sk), unchanged);
    assert_eq!((s.sketch_detail(sk).unwrap().summary.dof, s.sketch_detail(sk).unwrap().constraints.len()), (before, rows));
    let end = point(&s, sk, tip.points[1]);
    let (dx, dy) = (end.x - start.x, end.y - start.y);
    let along_tangent = (dx * -start.y + dy * start.x).abs() / (dx.hypot(dy) * 10.0);
    assert!(along_tangent < 0.99, "the line is not tangent: cos {along_tangent}");
}

/// 0.1.0/0.1.1: adders reuse any ordinary point within 1e-6 mm; a circle centred on a vertex takes the vertex.
#[test]
fn f042_adders_share_points_within_the_weld_tolerance() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let pl = s
        .sketch_polyline(sk, &serde_json::from_value(json!({"points": [[0, 0], [10, 0], [10, 10]], "dimensioned": false})).unwrap())
        .unwrap();
    let arc = s.sketch_arc(sk, &serde_json::from_value(json!({"cx": 5, "cy": 10, "r": 5, "start_angle": 0, "end_angle": 180})).unwrap());
    // A polyline end and an arc end at the same coordinates are one point.
    if let Ok(arc) = &arc {
        let shared: Vec<_> = arc.points.iter().filter(|p| pl.points.contains(p)).collect();
        assert_eq!(shared.len(), 1, "the arc's end at (10, 10) is the polyline's: {arc:?} {pl:?}");
    }
    // A circle centred on a polyline vertex: 0.1.1 took the vertex as its centre; QymCAD 0.2 gives the circle a centre
    // of its own, tied to the vertex by a coincidence.
    let c = s.sketch_circle(sk, &n(10.0), &n(0.0), &n(4.0), false).unwrap();
    let centre = entity(&s, sk, c).points[0];
    assert!(!pl.points.contains(&centre), "the circle has a centre of its own");
    let vertex = pl.points[1];
    let rows = s.sketch_detail(sk).unwrap().constraints;
    assert!(rows.iter().any(|r| r.kind == "coincident" && r.points.contains(&centre) && r.points.contains(&vertex)), "{rows:?}");
    // A line end 5e-4 mm off an existing point: QymCAD 0.2 welds within 1e-3 mm (0.1.1: 1e-6, a new point).
    let exact = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": -10, "y2": -10, "dimensioned": false}));
    assert_eq!(exact.points[0], pl.points[0], "a line end exactly on (0, 0) is the polyline's point");
    // 0.1.1 welded within 1e-6 mm; so does QymCAD 0.2 through these adders: 1e-7 off is the same point, 5e-4 off a new
    // free one (the 1e-3 mm weld of `tol.rs` does not reach here).
    let near = line(&mut s, sk, json!({"x1": 1e-7, "y1": 0, "x2": -10, "y2": 10, "dimensioned": false}));
    assert_eq!(near.points[0], pl.points[0]);
    let off = line(&mut s, sk, json!({"x1": 5e-4, "y1": 0, "x2": -10, "y2": 5, "dimensioned": false}));
    assert_ne!(off.points[0], pl.points[0]);
    assert!(s.sketch_detail(sk).unwrap().constraints.iter().all(|r| !r.points.contains(&off.points[0])), "untied");
    assert!(arc.is_ok(), "arc with start angle 0 and a literal radius: {arc:?}");
}

/// 0.1.0: angle dimensions were unsigned 0..180, a point-line distance kept its stored sign.
#[test]
fn f043_angle_and_point_line_dimension_values() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let base = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": 20, "y2": 0}));
    let arm = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": 8, "y2": 6, "dimensioned": false}));
    let refs = vec![SketchRef::Id(base.entities[0]), SketchRef::Id(arm.entities[0])];
    let before = state(&s, sk);
    let wide = s.sketch_constrain(sk, &spec(ConstraintKind::Angle, refs.clone(), Some(n(200.0)), DistAxis::Aligned, false));
    let wide_error = wide.as_ref().err().map(ToString::to_string);
    assert!(wide.is_err(), "an angle of 200 degrees is refused: {wide:?}");
    assert_eq!(state(&s, sk), before, "{wide_error:?}");
    let ok = s.sketch_constrain(sk, &spec(ConstraintKind::Angle, refs, Some(n(150.0)), DistAxis::Aligned, false)).unwrap();
    let row = s.sketch_detail(sk).unwrap().constraints.into_iter().find(|c| Some(c.index) == ok.index).unwrap();
    close(row.value.unwrap(), 150.0, 1e-9, "stored angle");
    let end = point(&s, sk, arm.points[1]);
    assert!(end.x < 0.0, "150 degrees opens the arm to -x: ({}, {})", end.x, end.y);
}

/// 0.1.0: removing an unrelated entity dropped spline control points and angle-reference helpers (fixed in 0.1.1).
#[test]
fn f046_removing_an_unrelated_entity_keeps_splines_and_a_polygon_turn() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "rot", 30.0);
    let sk = s.sketch_create(&xy(), None).unwrap();
    let spline = s.sketch_spline(sk, &serde_json::from_value(json!({"points": [[0, 0], [10, 5], [20, 0], [30, 5]]})).unwrap()).unwrap();
    let hex = s.sketch_polygon_sides(
        sk,
        &serde_json::from_value(json!({"cx": 50, "cy": 0, "sides": 6, "r": 5, "angle": "rot"})).unwrap(),
        &n(6.0),
    );
    let hex = hex.unwrap();
    let other = line(&mut s, sk, json!({"x1": 0, "y1": 20, "x2": 10, "y2": 20}));
    let nodes_before = entity(&s, sk, spline.entities[0]).nodes;
    s.sketch_remove_entity(sk, other.entities[0]).unwrap();
    assert_eq!(entity(&s, sk, spline.entities[0]).nodes, nodes_before, "spline nodes kept");
    param(&mut s, "rot", 120.0);
    let detail = s.sketch_detail(sk).unwrap();
    let xs: Vec<f64> = hex.points.iter().filter_map(|id| detail.points.iter().find(|p| p.id == *id)).map(|p| p.x).collect();
    let span = xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min);
    // Turn 120 puts a corner on the x axis: the x extent is 2r (at 30 it would be sqrt(3) r).
    close(span, 10.0, 1e-6, "hexagon x extent after the turn edit");
}

/// 0.1.0: a reference radius on an arc kept its creation value (fixed in 0.1.1; the server refused it before).
#[test]
fn f047_a_reference_radius_on_an_arc_follows_the_arc() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "R", 20.0);
    let sk = s.sketch_create(&xy(), None).unwrap();
    let arc = s
        .sketch_arc(sk, &serde_json::from_value(json!({"cx": 0, "cy": 0, "r": "R", "start_angle": 30, "end_angle": 120})).unwrap())
        .unwrap();
    let reference = spec(ConstraintKind::Diameter, vec![SketchRef::Id(arc.entities[0])], None, DistAxis::Aligned, true);
    let made = s.sketch_constrain(sk, &reference).unwrap();
    let index = made.index.unwrap();
    let value = |s: &Session| s.sketch_detail(sk).unwrap().constraints.into_iter().find(|c| c.index == index).unwrap();
    let row = value(&s);
    assert!(row.reference, "{row:?}");
    let first = row.value.unwrap();
    param(&mut s, "R", 25.0);
    let after = value(&s).value.unwrap();
    close(after / first, 25.0 / 20.0, 1e-9, "the reference size follows the arc");
}

/// 0.1.0: reference dimensions were left out of solving and of the dof count.
#[test]
fn f048_a_reference_dimension_changes_no_freedom() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let r = s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx": 0, "cy": 0, "w": 10, "h": 6})).unwrap()).unwrap();
    assert_eq!(s.sketch_detail(sk).unwrap().summary.dof, (0, 0));
    let a = entity(&s, sk, r[0]).points;
    let diagonal = spec(ConstraintKind::Distance, vec![SketchRef::Id(a[0]), SketchRef::Id(a[1])], None, DistAxis::Aligned, true);
    let made = s.sketch_constrain(sk, &diagonal).unwrap();
    assert_eq!(made.dof, (0, 0));
    let row = s.sketch_detail(sk).unwrap().constraints.into_iter().find(|c| Some(c.index) == made.index).unwrap();
    assert!(row.reference && row.value.is_some(), "{row:?}");
    // A driving copy of the same size is refused as redundant, and the sketch is unchanged.
    let before = state(&s, sk);
    let driving = spec(
        ConstraintKind::Distance,
        vec![SketchRef::Id(a[0]), SketchRef::Id(a[1])],
        Some(n(row.value.unwrap())),
        DistAxis::Aligned,
        false,
    );
    assert!(s.sketch_constrain(sk, &driving).is_err());
    assert_eq!(state(&s, sk), before);
}

/// 0.1.0: independence was the rank of a numeric Jacobian at the current geometry: a contradictory parallel on a
/// dimensioned vertical line was rank-dependent and judged without solving.
#[test]
fn f049_a_contradictory_constraint_is_refused_and_an_implied_one_changes_nothing() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let a = line(&mut s, sk, json!({"x1": 5, "y1": 0, "x2": 5, "y2": 10}));
    assert_eq!(s.sketch_detail(sk).unwrap().summary.dof, (0, 0));
    let before = state(&s, sk);
    let parallel = spec(
        ConstraintKind::Parallel,
        vec![SketchRef::Id(a.entities[0]), SketchRef::Frame(FrameRef::XAxis)],
        None,
        DistAxis::Aligned,
        false,
    );
    let error = s.sketch_constrain(sk, &parallel).unwrap_err().to_string();
    assert_eq!(state(&s, sk), before, "{error}");
    let vertical = spec(ConstraintKind::Vertical, vec![SketchRef::Id(a.entities[0])], None, DistAxis::Aligned, false);
    let implied = s.sketch_constrain(sk, &vertical);
    let after = s.sketch_detail(sk).unwrap().summary.dof;
    assert_eq!(after.0, 0, "{implied:?}");
    assert!(error.contains("contradicts"), "{error}");
    assert_eq!(implied.unwrap().note.as_deref(), Some("the constraint already holds"));
}

/// 0.1.1: a 0.1.0 document opened with its splines gone (points kept, curves lost), no warning; the server warned.
#[test]
fn f075_a_0_1_0_spline_document_opens() {
    let path = legacy_fixture("legacy_spline_0.1.0.qcad");
    let opened = Session::open(&path);
    match opened {
        Ok((s, report)) => {
            let info = s.info();
            let sketches: Vec<_> = info.sketches.iter().map(|k| s.sketch_detail(k.id).unwrap()).collect();
            let splines: usize = sketches.iter().map(|d| d.entities.iter().filter(|c| c.kind == "spline").count()).sum();
            let points: usize = sketches.iter().map(|d| d.points.len()).sum();
            // QymCAD 0.2 (compat v2 -> v3) still drops the spline: its 4 points stay, the curve is gone, and the app
            // says only the general format note. Since round C (C3) the server warns per sketch, as 0.1.1 did, from what
            // it reads: points of an upgraded file that stand on no curve and are tied by nothing.
            assert_eq!(splines, 0, "the 0.1.0 spline is still lost in QymCAD 0.2");
            assert_eq!(points, 8);
            let said = format!("{:?} {:?}", report.warnings, report.notes);
            assert!(said.contains("format 2"), "{said}");
            assert_eq!(report.warnings.len(), 1, "{said}");
            let warning = &report.warnings[0].message;
            assert!(warning.starts_with("4 points of this sketch stand on no curve"), "{warning}");
            assert!(warning.contains("QymCAD 0.2 does not read the splines of a QymCAD 0.1.0 file"), "{warning}");
            // Round D3 (D3-14): the warning is a heuristic and says so; no unconditional advice to redraw.
            assert!(warning.contains("a guess, not a finding") && !warning.contains("draw them again"), "{warning}");
        }
        Err(error) => panic!("F-075 0.2 refuses the 0.1.0 file: {error}"),
    }
}

/// 0.1.1: a spline keeps ordered interpolation nodes; node pins carry independent formulas and give dof (0, 0).
#[test]
fn f077_spline_nodes_follow_their_formulas_and_weld_to_existing_points() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "v", 5.0);
    let sk = s.sketch_create(&xy(), None).unwrap();
    let chord = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": 20, "y2": 0}));
    let spline = s.sketch_spline(sk, &serde_json::from_value(json!({"points": [[0, 0], [10, "v"], [20, 0]]})).unwrap()).unwrap();
    let nodes = entity(&s, sk, spline.entities[0]).nodes.unwrap();
    assert_eq!(nodes.len(), 3);
    assert_eq!((nodes[0], nodes[2]), (chord.points[0], chord.points[1]), "the ends weld to the chord's points");
    assert_eq!(s.sketch_detail(sk).unwrap().summary.dof, (0, 0));
    let (body, _) = extrude(&mut s, sk, json!({}));
    let v5 = volume(&s, body);
    param(&mut s, "v", 8.0);
    close(point(&s, sk, nodes[1]).y, 8.0, 1e-9, "middle node follows v");
    let v8 = volume(&s, body);
    assert!(v8 > v5 * 1.4, "the body follows the spline: {v5} -> {v8}");
}

// ---- portion 2: F-045 (arc), F-078 .. F-102 ----

/// 0.1.0: an arc end given by a parametric angle could not cross 180 degrees (fixed by the old server with ArcLength).
#[test]
fn f045_an_arc_end_angle_formula_crosses_180_degrees() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "a1", 120.0);
    let sk = s.sketch_create(&xy(), None).unwrap();
    let before = state(&s, sk);
    let made = s.sketch_arc(sk, &serde_json::from_value(json!({"cx": 0, "cy": 0, "r": 10, "start_angle": 30, "end_angle": "a1"})).unwrap());
    // QymCAD 0.2 holds an arc end by the turn of its ray, a number: the server refuses an angle formula (no ArcLength
    // emulation), so no parametric arc end exists to cross 180 degrees.
    assert!(made.unwrap_err().to_string().contains("arc angle formulas are not available in QymCAD 0.2"));
    assert_eq!(state(&s, sk), before);
}

/// 0.1.1: ellipse arcs and turned figures needed explicit branch dimensions; formula turns and eccentric end angles
/// were held to (0, 180) by the server.
#[test]
fn f078_ellipse_turn_and_arc_ends() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "t", 30.0);
    let sk = s.sketch_create(&xy(), None).unwrap();
    let el = s.sketch_ellipse(sk, &serde_json::from_value(json!({"cx": 0, "cy": 0, "rx": 8, "ry": 4, "turn": "t"})).unwrap()).unwrap();
    let (body, _) = extrude(&mut s, sk, json!({}));
    close(volume(&s, body), 2.0 * PI * 32.0, 1e-6, "ellipse prism");
    let bounds = |s: &Session| s.result_bodies().into_iter().find(|b| b.id == body).unwrap().bbox;
    // Turn 150 (across 90): the x half-extent is sqrt(a^2 cos^2 + b^2 sin^2).
    param(&mut s, "t", 150.0);
    let half = |t: f64| (64.0 * t.to_radians().cos().powi(2) + 16.0 * t.to_radians().sin().powi(2)).sqrt();
    close(bounds(&s)[3], half(150.0), 1e-3, "x half-extent at turn 150");
    // Past 180: what QymCAD 0.2 does with turn 200 from a parameter edit.
    // Past 180 from a parameter edit: QymCAD 0.2 takes turn 200 and lays the ellipse right.
    param(&mut s, "t", 200.0);
    close(bounds(&s)[3], half(200.0), 1e-3, "x half-extent at turn 200");
    let _ = el;
    // The server still refuses the 0.1.1 ranges at creation.
    let before = state(&s, sk);
    let wide = s.sketch_ellipse(sk, &serde_json::from_value(json!({"cx": 30, "cy": 0, "rx": 8, "ry": 4, "turn": 200})).unwrap());
    assert!(wide.unwrap_err().to_string().contains("between 0 and 180"));
    let arc = s.sketch_ellipse_arc(
        sk,
        &serde_json::from_value(json!({"cx": 30, "cy": 0, "rx": 8, "ry": 4, "start_angle": 30, "end_angle": 200})).unwrap(),
    );
    assert!(arc.unwrap_err().to_string().contains("strictly between 0 and 180"));
    assert_eq!(state(&s, sk), before);
}

/// 0.1.1: generic curve relations: a point on an ellipse uses PointOnEllipse; ties must keep drawn spans.
#[test]
fn f079_a_point_on_an_ellipse_follows_its_axis() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "A", 8.0);
    let sk = s.sketch_create(&xy(), None).unwrap();
    let el = s.sketch_ellipse(sk, &serde_json::from_value(json!({"cx": 0, "cy": 0, "rx": "A", "ry": 4})).unwrap()).unwrap();
    let p = s.sketch_point(sk, &n(3.0), &n(1.0), false).unwrap().point;
    let on = spec(ConstraintKind::PointOnCurve, vec![SketchRef::Id(p), SketchRef::Id(el.entities[0])], None, DistAxis::Aligned, false);
    s.sketch_constrain(sk, &on).unwrap();
    let kinds: Vec<_> = s.sketch_detail(sk).unwrap().constraints.into_iter().filter(|c| c.points.contains(&p)).map(|c| c.kind).collect();
    let on_curve = |s: &Session, a: f64| {
        let q = point(s, sk, p);
        (q.x / a).powi(2) + (q.y / 4.0).powi(2)
    };
    close(on_curve(&s, 8.0), 1.0, 1e-9, "on the ellipse");
    param(&mut s, "A", 12.0);
    close(on_curve(&s, 12.0), 1.0, 1e-9, "still on the ellipse after A 12");
    assert_eq!(kinds, ["point_on_curve"]);
}

/// 0.1.1: the native touching circle had no driving radius and took the centre nearest the hint, ties silently.
#[test]
fn f082_a_touching_circle_has_a_driving_radius_and_a_tie_is_taken_silently() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "R", 3.0);
    let sk = s.sketch_create(&xy(), None).unwrap();
    let h = line(&mut s, sk, json!({"x1": -20, "y1": 0, "x2": 20, "y2": 0}));
    let v = line(&mut s, sk, json!({"x1": 0, "y1": -20, "x2": 0, "y2": 20}));
    let spec = |near: [f64; 2]| -> TangentCircleSpec {
        serde_json::from_value(json!({"curves": [h.entities[0], v.entities[0]], "radius": "R", "near": near})).unwrap()
    };
    let made = s.sketch_circle_tangent(sk, &spec([5.0, 4.0])).unwrap();
    let centre = |s: &Session, c: Id| {
        let id = entity(s, sk, c).points[0];
        let p = point(s, sk, id);
        (p.x, p.y)
    };
    let c = centre(&s, made.entities[0]);
    close(c.0, 3.0, 1e-9, "centre x");
    close(c.1, 3.0, 1e-9, "centre y");
    // The radius is a driving dimension that follows R (fixed natively: `draw.rs` writes Diameter{Radius}).
    param(&mut s, "R", 4.0);
    let c = centre(&s, made.entities[0]);
    close(c.0, 4.0, 1e-9, "centre x after R 4");
    close(c.1, 4.0, 1e-9, "centre y after R 4");
    // A hint equally near all four solutions: QymCAD 0.2 takes one (`check.rs` circle_at: min_by), and so does the
    // server, although its schema says tied solutions are refused.
    let tied = s.sketch_circle_tangent(sk, &spec([0.0, 0.0]));
    let c = centre(&s, tied.as_ref().unwrap().entities[0]);
    assert!((c.0.abs() - 4.0).abs() < 1e-9 && (c.1.abs() - 4.0).abs() < 1e-9, "one of the four: {c:?}");
}

/// 0.1.1: native trim tied new ends only for lines and round curves; extend tied nothing.
#[test]
fn f083_a_trimmed_ellipse_end_and_its_cutter() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "Cut", 1.0);
    let sk = s.sketch_create(&xy(), None).unwrap();
    let el = s.sketch_ellipse(sk, &serde_json::from_value(json!({"cx": 0, "cy": 0, "rx": 8, "ry": 4})).unwrap()).unwrap();
    line(&mut s, sk, json!({"x1": -20, "y1": "Cut", "x2": 20, "y2": "Cut", "construction": true}));
    let out = s.sketch_trim(sk, &CurvePickSpec { curve: EntityRef::Id(el.entities[0]), at: [n(0.0), n(-4.0)] }).unwrap();
    let d = s.sketch_detail(sk).unwrap();
    let piece = d.entities.iter().find(|x| x.kind == "ellipse_arc" || x.kind == "ellipse").unwrap();
    let ends: Vec<Id> =
        piece.points.iter().copied().filter(|id| d.points.iter().any(|p| p.id == *id && (p.y - 1.0).abs() < 1e-9)).collect();
    assert_eq!(ends.len(), 2, "{piece:?} {out:?}");
    let tied: Vec<_> =
        ends.iter().map(|id| d.constraints.iter().filter(|c| c.points.contains(id)).map(|c| c.kind.clone()).collect::<Vec<_>>()).collect();
    assert!(tied.iter().all(|rows| rows.iter().any(|k| k == "point_on_line")), "{tied:?}");
    param(&mut s, "Cut", 2.0);
    let ys: Vec<f64> = ends.iter().map(|id| point(&s, sk, *id).y).collect();
    // QymCAD 0.2 ties the trimmed ellipse's ends to the cutter: they follow it to y 2.
    for y in ys {
        close(y, 2.0, 1e-9, "trimmed end on the cutter");
    }
}

/// 0.1.1: extend kept an end that is joined or held by a driving dimension (reported, no growth).
#[test]
fn f084_extend_of_a_dimension_held_end() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let a = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": 10, "y2": 0}));
    let b = line(&mut s, sk, json!({"x1": 20, "y1": -5, "x2": 20, "y2": 10, "construction": true}));
    let before = state(&s, sk);
    let spec =
        ExtendSpec { curve: EntityRef::Id(a.entities[0]), at: [n(10.0), n(0.0)], target: Some(EntityRef::Id(b.entities[0])), both: false };
    let error = s.sketch_extend(sk, &spec).unwrap_err().to_string();
    assert!(error.contains("This end is joined to another curve"), "{error}");
    assert_eq!(state(&s, sk), before);
    close(point(&s, sk, a.points[1]).x, 10.0, 1e-12, "the held end stays");
}

/// 0.1.1: a sketch fillet's centre was laid on any point standing there; the server moved such a point 1 um aside.
#[test]
fn f090_a_fillet_centre_on_the_source_corner_of_an_offset() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let r = s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx": 0, "cy": 0, "w": 20, "h": 10})).unwrap()).unwrap();
    let sides: Vec<Id> = r.iter().copied().filter(|id| entity(&s, sk, *id).kind == "line").collect();
    let offset =
        SketchOffsetSpec { curves: SketchCurveSel::Ids(sides.clone()), distance: n(2.0), toward: [n(30.0), n(0.0)], dimension_name: None };
    let out = s.sketch_offset(sk, &offset).unwrap();
    assert_eq!(s.sketch_detail(sk).unwrap().summary.dof.1, 0);
    // The offset corner (12, 7): a radius 2 puts its centre exactly on the source corner (10, 5).
    let d = s.sketch_detail(sk).unwrap();
    let corner = d.points.iter().find(|p| (p.x - 12.0).abs() < 1e-9 && (p.y - 7.0).abs() < 1e-9).unwrap().id;
    let source_corner = d.points.iter().find(|p| (p.x - 10.0).abs() < 1e-9 && (p.y - 5.0).abs() < 1e-9).unwrap().id;
    let meeting: Vec<Id> =
        out.created_entities.iter().copied().filter(|id| d.entities.iter().any(|c| c.id == *id && c.points.contains(&corner))).collect();
    assert_eq!(meeting.len(), 2);
    let before = state(&s, sk);
    let corner_spec = CornerSpec {
        curves: [EntityRef::Id(meeting[0]), EntityRef::Id(meeting[1])],
        point: PointSel::Id(corner),
        size: CornerSize::Radius { value: n(2.0) },
    };
    let error = s.sketch_corner(sk, &corner_spec).unwrap_err().to_string();
    // QymCAD 0.2 lays the fillet centre on the source corner standing there (that point is the arc's centre) and the
    // sketch becomes redundant by two; the 0.1.1 set-aside is not ported. Since round C (C6) the server refuses a corner
    // that adds redundant constraints, the sketch as it was.
    assert!(error.contains("2 redundant constraints"), "{error}");
    assert!(error.contains("edit refused atomically, the sketch is unchanged"), "{error}");
    assert_eq!(state(&s, sk), before);
    assert_eq!(s.sketch_detail(sk).unwrap().summary.dof, (0, 0));
    assert!(d.points.iter().any(|p| p.id == source_corner));
    // A radius that puts the centre elsewhere passes.
    let other = CornerSpec { size: CornerSize::Radius { value: n(1.0) }, ..corner_spec };
    let cut = s.sketch_corner(sk, &other).unwrap();
    assert_eq!(cut.dof.1, 0);
}

fn text(s: &mut Session, sketch: Id, label: &str, height: f64, font: Option<TextFont>) -> Result<Id> {
    s.sketch_text(sketch, &TextSpec { text: label.into(), at: [0.0, 0.0], height, angle: 0.0, font, construction: false })
}

/// 0.1.1: text glyphs are baked; a mapped glyph without outlines (bitmap-only) was skipped silently; the server
/// refused any character that gives no contour.
#[test]
fn f096_a_glyph_without_outlines_is_refused_by_the_server_and_a_missing_one_by_the_app() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let gap = TextFont { path: legacy_fixture("glyph-gap.ttf").to_string_lossy().into_owned(), index: 0 };
    let before = state(&s, sk);
    // B is mapped but bitmap-only: QymCAD 0.2 `writes` passes it and `flattened` lays nothing for it; the server's own
    // check refuses.
    let error = text(&mut s, sk, "AB", 10.0, Some(gap.clone())).unwrap_err().to_string();
    assert!(error.contains("font has no outline contours for \"B\""), "{error}");
    // A character the face has no glyph for is refused by QymCAD 0.2 itself (`TextRefusal::MissingGlyph`).
    let error = text(&mut s, sk, "AZ", 10.0, Some(gap.clone())).unwrap_err().to_string();
    assert!(!error.contains("font has no outline contours"), "the app's refusal: {error}");
    assert_eq!(state(&s, sk), before);
    let a = text(&mut s, sk, "A", 10.0, Some(gap)).unwrap();
    assert!(s.sketch_detail(sk).unwrap().summary.texts.iter().any(|t| t.id == a && t.contours > 0));
}

/// The ten capitals at Arial height `h`, extruded 2: the sketch, its text and the body's volume.
fn letters(h: f64) -> (Session, Id, Id, Id) {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let t = text(&mut s, sk, "ABCDEFGHIJ", h, None).unwrap();
    let (body, _) = extrude(&mut s, sk, json!({}));
    (s, sk, t, body)
}

/// 0.1.1: a text-height edit could exchange glyph and counter contour ids (H10 -> 20: 1301.36 instead of 1210.96, no
/// error); the server refused text-height edits. QymCAD 0.2 names a letter contour by its text and loop (`GlyphOf`,
/// qymcad-ops/src/sketch/glyphs.rs), so the edit equals a fresh build; the refusal is gone.
#[test]
fn f097_a_text_height_edit() {
    let (mut s, sk, t, body) = letters(10.0);
    let fresh = |h: f64| {
        let (s, _, _, body) = letters(h);
        volume(&s, body)
    };
    close(volume(&s, body), fresh(10.0), 1e-9, "h 10");
    let target = DimensionTarget::Feature { feature: t, key: "height".into() };
    let edit = s.dimension_set(&target, Some(&n(20.0)), None);
    let edit = edit.unwrap();
    assert!(edit.rebuild.errors.is_empty(), "{:?}", edit.rebuild);
    close(volume(&s, body), fresh(20.0), 1e-6, "h 20 against a fresh build");
    close(volume(&s, body), 4.0 * fresh(10.0), 1e-6, "h 20 is four times the area");
    // A small step (10 -> 11 in 0.1.1 exchanged outer ids with the right total) also matches a fresh build.
    let contours = |s: &Session| {
        let summary = s.sketch_detail(sk).unwrap().summary;
        summary.contours.iter().map(|c| (c.id, (c.parent, c.area))).collect::<std::collections::BTreeMap<_, _>>()
    };
    let at_20 = contours(&s);
    s.dimension_set(&target, Some(&n(11.0)), None).unwrap();
    close(volume(&s, body), fresh(11.0), 1e-6, "h 11 against a fresh build");
    // Round D3 (D3-15): the total cannot see an exchange of ids; every contour id keeps its parent and its own
    // boundary, its area scaled by (11 / 20)^2.
    let at_11 = contours(&s);
    assert_eq!(at_11.keys().collect::<Vec<_>>(), at_20.keys().collect::<Vec<_>>());
    for (id, (parent, area)) in &at_20 {
        assert_eq!(at_11[id].0, *parent, "contour {id}");
        close(at_11[id].1, area * 0.3025, area * 1e-6, &format!("contour {id}"));
    }
}

/// 0.1.1: SetDriver on a named text height changed the metadata and left the solid stale (the owner sketch was not
/// dirtied); the server refused text-height names and formulas.
#[test]
fn f098_a_named_text_height_driven_by_a_parameter_rebuilds_the_letters() {
    let fresh = |h: f64| {
        let (s, _, _, body) = letters(h);
        volume(&s, body)
    };
    let (mut s, _, t, body) = letters(10.0);
    param(&mut s, "H", 10.0);
    let target = DimensionTarget::Feature { feature: t, key: "height".into() };
    let named = s.dimension_set(&target, Some(&e("H")), Some("text_h")).unwrap();
    assert!(named.rebuild.errors.is_empty(), "{:?}", named.rebuild);
    param(&mut s, "H", 15.0);
    close(volume(&s, body), fresh(15.0), 1e-6, "H 15 against a fresh build");
    let path = crate::scratch::path("f098-text-height.qcad");
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    let (mut opened, report) = Session::open(&path).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    close(volume(&opened, body), fresh(15.0), 1e-6, "reopened");
    let by_name = opened.named_dimensions().into_iter().find(|d| d.name == "text_h").unwrap().target.unwrap();
    let edit = opened.dimension_set(&by_name, Some(&n(11.0)), None).unwrap();
    assert!(edit.rebuild.errors.is_empty());
    close(volume(&opened, body), fresh(11.0), 1e-6, "named edit to 11 against a fresh build");
}

/// 0.1.1: a text id exposed only its height and was no constraint selector; other text values were refused.
#[test]
fn f102_a_text_is_no_constraint_selector_and_has_only_a_height_key() {
    let (mut s, sk, t, _) = letters(10.0);
    let before = state(&s, sk);
    let tie = spec(ConstraintKind::Distance, vec![SketchRef::Frame(FrameRef::Origin), SketchRef::Id(t)], Some(n(5.0)), DistAxis::X, false);
    let error = s.sketch_constrain(sk, &tie).unwrap_err().to_string();
    for key in ["angle", "x", "at", "font"] {
        let target = DimensionTarget::Feature { feature: t, key: key.into() };
        assert!(s.dimension_set(&target, Some(&n(5.0)), None).is_err(), "{key}");
    }
    assert_eq!(state(&s, sk), before, "{error}");
}

// ---- portion 3: F-109 .. F-141 ----

/// 0.1.1: a cross-part projection was taken in the source part's local coordinates (placement ignored, a warning per
/// projection); the server refused new ones.
#[test]
fn f109_a_projection_from_another_part_is_carried_through_the_placements() {
    let mut s = Session::new_part().unwrap();
    let first = s.info().active_component.unwrap();
    param(&mut s, "w", 10.0);
    let stock = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(stock, &serde_json::from_value(json!({"cx": 0, "cy": 0, "w": "w", "h": 10})).unwrap()).unwrap();
    let (a_body, _) = extrude(&mut s, stock, json!({}));
    s.part_new("B").unwrap();
    s.part_place(&PartRef::Id(first), [50.0, 0.0, 0.0], None).unwrap();
    let top: Vec<ProjSource> = s
        .topology(Some(a_body.into()), false)
        .unwrap()
        .edges
        .iter()
        .filter(|e| (e.a[2] - 2.0).abs() < 1e-6 && (e.b[2] - 2.0).abs() < 1e-6)
        .map(|e| ProjSource::Edge(e.id))
        .collect();
    assert_eq!(top.len(), 4);
    let sk = s.sketch_create(&xy(), Some("in B")).unwrap();
    let (projection, report) = s.sketch_project(sk, a_body, &top).unwrap();
    assert!(report.is_none_or(|r| r.errors.is_empty()));
    let d = s.sketch_detail(sk).unwrap();
    let xs: Vec<f64> = d.points.iter().filter(|p| p.role.is_none()).map(|p| p.x).collect();
    let (lo, hi) = (xs.iter().cloned().fold(f64::MAX, f64::min), xs.iter().cloned().fold(f64::MIN, f64::max));
    let marked = d.entities.iter().filter(|c| projection.entities.contains(&c.id) && c.cross_part).count();
    assert!(d.entities.iter().filter(|c| projection.entities.contains(&c.id)).all(|c| c.projection_state == Some("attached")));
    // QymCAD 0.2 carries the edges through the Parts' placements (qymcad-rebuild/src/project.rs carry_of): A stands at
    // x 45..55 in B's frame (0.1.1: -5..5, the placement ignored).
    close(lo, 45.0, 1e-6, "projected x min");
    close(hi, 55.0, 1e-6, "projected x max");
    assert_eq!(marked, 4, "sketch_info marks them cross_part");
    // Moving A's Part alone does not lay the projection again: B's curves and B's body stay where A stood, without a
    // word, through extrusion and save and open; the next rebuild of A carries them through the new placement.
    s.part_place(&PartRef::Id(first), [60.0, 0.0, 0.0], None).unwrap();
    let span = |s: &Session| {
        let xs: Vec<f64> = s.sketch_detail(sk).unwrap().points.iter().filter(|p| p.role.is_none()).map(|p| p.x).collect();
        (xs.iter().cloned().fold(f64::MAX, f64::min), xs.iter().cloned().fold(f64::MIN, f64::max))
    };
    assert_eq!(span(&s), (45.0, 55.0), "stale after part_place");
    let (b_body, report) = extrude(&mut s, sk, json!({}));
    assert!(report.warnings.is_empty(), "{report:?}");
    let b_box = |s: &Session| s.result_bodies().into_iter().find(|x| x.id == b_body).unwrap().bbox;
    close(b_box(&s)[0], 45.0, 1e-9, "B built at the old place");
    param(&mut s, "w", 12.0);
    let (lo, hi) = span(&s);
    close(lo, 54.0, 1e-9, "after A rebuilds, x min");
    close(hi, 66.0, 1e-9, "after A rebuilds, x max");
    close(b_box(&s)[0], 54.0, 1e-6, "B follows");
}

/// 0.1.1: points of an explicit Point could be erased by native cleanup (`prune_orphan_sketch_points`) during an
/// offset relay; the server kept them with a reference row.
#[test]
fn f112_free_points_survive_an_offset_relay() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "g", 2.0);
    param(&mut s, "bend", 0.0);
    let sk = s.sketch_create(&xy(), None).unwrap();
    let curve = s.sketch_spline(sk, &serde_json::from_value(json!({"points": [[0, 0], [20, "bend+1"], [40, 0]]})).unwrap()).unwrap();
    let held = s.sketch_point(sk, &n(50.0), &n(60.0), true).unwrap().point;
    let free = s.sketch_point(sk, &n(70.0), &n(60.0), false).unwrap().point;
    let offset = SketchOffsetSpec {
        curves: SketchCurveSel::Ids(curve.entities.clone()),
        distance: e("g"),
        toward: [n(20.0), n(10.0)],
        dimension_name: None,
    };
    s.sketch_offset(sk, &offset).unwrap();
    param(&mut s, "bend", 2.0);
    param(&mut s, "g", 3.0);
    let d = s.sketch_detail(sk).unwrap();
    for (id, x) in [(held, 50.0), (free, 70.0)] {
        let p = d.points.iter().find(|p| p.id == id).unwrap_or_else(|| panic!("point {id} was erased"));
        close(p.x, x, 1e-9, "point x");
        close(p.y, 60.0, 1e-9, "point y");
    }
    let isolated: Vec<Id> = d.summary.isolated_points.iter().map(|p| p.id).collect();
    assert!(isolated.contains(&held) && isolated.contains(&free), "{isolated:?}");
}

/// 0.1.1 (both entries): a count edit recreated the copies and left the extrusion's stored contours stale (the body
/// fell back to the source); the server rebound the profiles. So does this server since round C.
#[test]
fn f123_a_count_edit_leaves_the_extrusion_with_the_source_and_says_so() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "cnt", 3.0);
    let sk = s.sketch_create(&xy(), None).unwrap();
    let r = s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx": 0, "cy": 0, "w": 10, "h": 6})).unwrap()).unwrap();
    s.sketch_pattern_create(
        sk,
        &r,
        &SketchPatternKind::Linear { count: e("cnt"), dx: n(20.0), dy: n(0.0), count2: None, dx2: None, dy2: None },
    )
    .unwrap();
    let (body, _) = extrude(&mut s, sk, json!({}));
    close(volume(&s, body), 3.0 * 120.0, 1e-6, "three prisms");
    let r = s.param_set("cnt", &n(4.0)).unwrap();
    assert!(r.errors.is_empty(), "{r:?}");
    assert_eq!(s.sketch_detail(sk).unwrap().summary.contours.len(), 4, "the sketch holds four rectangles");
    // QymCAD 0.2 alone would keep only the source contour (`NodeNote::ContoursLost`, 120 mm³); the server takes the
    // profile up again by pattern instance in the same call, as 0.1.1 did (round C, C1): four prisms, no warning.
    close(volume(&s, body), 4.0 * 120.0, 1e-6, "four prisms");
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert!(s.info().warnings.is_empty(), "{:?}", s.info().warnings);
    let r = s.param_set("cnt", &n(2.0)).unwrap();
    assert!(r.errors.is_empty() && r.warnings.is_empty(), "{r:?}");
    close(volume(&s, body), 2.0 * 120.0, 1e-6, "the whole pattern drops the third copy");
}

/// 0.1.1: recreating pattern copies released a later projection of their body's edges (curves left at the old place,
/// no error); the server refused such an edit.
#[test]
fn f140_a_count_edit_under_a_projection_of_a_copy() {
    let mut s = Session::new_part().unwrap();
    param(&mut s, "cnt", 3.0);
    let a = s.sketch_create(&xy(), Some("A")).unwrap();
    let square = s.sketch_rectangle(a, &serde_json::from_value(json!({"cx": 3, "cy": 0, "w": 2, "h": 2})).unwrap()).unwrap();
    s.sketch_pattern_create(
        a,
        &square,
        &SketchPatternKind::Linear { count: e("cnt"), dx: n(10.0), dy: n(0.0), count2: None, dx2: None, dy2: None },
    )
    .unwrap();
    let (a_body, _) = extrude(&mut s, a, json!({}));
    let copy_edges: Vec<ProjSource> = s
        .topology(Some(a_body.into()), false)
        .unwrap()
        .edges
        .iter()
        .filter(|e| {
            (e.a[2] - 2.0).abs() < 1e-6 && (e.b[2] - 2.0).abs() < 1e-6 && (11.0..15.0).contains(&e.a[0]) && (11.0..15.0).contains(&e.b[0])
        })
        .map(|e| ProjSource::Edge(e.id))
        .collect();
    assert_eq!(copy_edges.len(), 4);
    let b = s.sketch_create(&xy(), Some("B")).unwrap();
    s.sketch_project(b, a_body, &copy_edges).unwrap();
    let (b_body, _) = extrude(&mut s, b, json!({}));
    close(volume(&s, b_body), 8.0, 1e-6, "B: one 2 x 2 x 2 prism over copy 1");
    let before = format!("{:?} {:?}", s.sketch_detail(b).unwrap(), s.result_bodies());
    let error = s.param_set("cnt", &n(4.0)).unwrap_err().to_string();
    // QymCAD 0.2 alone: A kept only its source contour (F-123); the edges B projected were gone, its projection stayed
    // "unknown" (not released) and B was built on at the old place with no word about B. The server rebinds A, but
    // B's projection cannot be taken up again: the edit is refused (round C, C1), as 0.1.1 refused it.
    assert!(error.contains("4 projected curves would lose the body edges they follow"), "{error}");
    assert!(error.contains("edit refused atomically, the document is unchanged"), "{error}");
    assert_eq!(format!("{:?} {:?}", s.sketch_detail(b).unwrap(), s.result_bodies()), before);
    close(volume(&s, a_body), 3.0 * 8.0, 1e-6, "A: three prisms");
    let states: Vec<_> = s.sketch_detail(b).unwrap().entities.iter().map(|c| c.projection_state).collect();
    assert_eq!(states, [Some("attached"); 4]);
    let b_box = s.result_bodies().into_iter().find(|x| x.id == b_body).unwrap().bbox;
    assert_eq!(b_box, [12.0, -1.0, 0.0, 14.0, 1.0, 2.0]);
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "extrude", "the refusal left no history entry");
}
