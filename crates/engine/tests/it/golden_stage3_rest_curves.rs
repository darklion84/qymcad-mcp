//! Stage 3, the rest: native offsets (golden_offset_2: rectangle mitre, spline, arc, ellipse, refusals, save and open)
//! and trim, extend and break (golden_curve_edits_2), with the 0.1.1 oracles where QymCAD 0.2 keeps them. The app
//! (GUI) edits of the old tests are made through the engine on the saved and reopened document. Divergences are
//! asserted as 0.2 does them, each with a `0.1.1: …; QymCAD 0.2: …` comment.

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
/// The sketch, the bodies (volumes aside) and the parameters.
fn state(s: &Session, sketch: Id) -> String {
    let bodies: Vec<_> = s.result_bodies().iter().map(|b| (b.id, b.bbox)).collect();
    format!("{:?} {bodies:?} {:?}", s.sketch_detail(sketch).unwrap(), s.params())
}
/// Refused with these words, and the sketch, the bodies and the parameters are as they were.
fn refused<T: std::fmt::Debug>(s: &mut Session, sketch: Id, words: &str, op: impl FnOnce(&mut Session) -> Result<T>) {
    let before = state(s, sketch);
    let error = op(s).unwrap_err().to_string();
    assert!(error.contains(words), "{words}: {error}");
    assert_eq!(state(s, sketch), before, "refusal changed the document: {error}");
}
/// The old `extrude` of these tests: the whole sketch, height 3 (offsets) or 2 (curve edits); the volume.
fn extrude(s: &mut Session, sketch: Id, height: f64) -> f64 {
    let args: Extrude = serde_json::from_value(json!({"sketch": sketch, "height": height})).unwrap();
    let (_, report) = s.extrude(&args).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    volume(&report)
}
fn volume(rebuild: &Rebuild) -> f64 {
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    rebuild.bodies[0].volume.unwrap()
}
fn line(s: &mut Session, sketch: Id, spec: serde_json::Value) -> Added {
    s.sketch_line(sketch, &serde_json::from_value(spec).unwrap()).unwrap()
}
fn save(s: &mut Session, name: &str) -> std::path::PathBuf {
    let path = crate::scratch::path(name);
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    path
}
/// The saved file opened again, with its rebuild report.
fn open(path: &std::path::Path) -> (Session, Rebuild) {
    let (s, report) = Session::open(path).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    (s, report)
}
/// An app edit of a named dimension, made through the engine on the saved file; the volume.
fn set_named(path: &std::path::Path, name: &str, value: f64) -> f64 {
    let mut s = open(path).0;
    let target = s.named_dimensions().into_iter().find(|d| d.name == name).unwrap().target.unwrap();
    volume(&s.dimension_set(&target, Some(&n(value)), None).unwrap().rebuild)
}
/// An app parameter edit, made through the engine on the saved file; the volume.
fn set_param(path: &std::path::Path, name: &str, value: f64) -> f64 {
    volume(&open(path).0.param_set(name, &n(value)).unwrap())
}
fn fixture() -> (Session, Id) {
    let mut s = Session::new_part().unwrap();
    s.param_set("Gap", &n(2.0)).unwrap();
    s.param_set("R", &n(10.0)).unwrap();
    let sk = s.sketch_create(&xy(), Some("Offset")).unwrap();
    (s, sk)
}
fn spec(ids: Vec<Id>, toward: [f64; 2], name: Option<&str>) -> SketchOffsetSpec {
    SketchOffsetSpec {
        curves: SketchCurveSel::Ids(ids),
        distance: e("Gap"),
        toward: toward.map(n),
        dimension_name: name.map(str::to_string),
    }
}
fn ring(r: f64, d: f64) -> f64 {
    PI * ((r + d).powi(2) - r * r) * 3.0
}
fn pick(curve: Id, x: f64, y: f64) -> CurvePickSpec {
    CurvePickSpec { curve: EntityRef::Id(curve), at: [n(x), n(y)] }
}
fn break_at(curve: Id, at: Option<[f64; 2]>, intersections: bool) -> BreakSpec {
    BreakSpec { curve: EntityRef::Id(curve), at: at.map(|p| p.map(n)), intersections }
}
fn point(s: &Session, sketch: Id, id: Id) -> PointInfo {
    s.sketch_detail(sketch).unwrap().points.into_iter().find(|p| p.id == id).unwrap()
}

/// golden_offset_2::offset_circle_formula_is_native_curve_distance_and_survives_open_app_and_setdriver, the save and open
/// half (the creation half is in golden_stage3_edits): ring(10,2); Gap 3; OffsetSize 4; R 12.
#[test]
fn offset_circle_survives_save_open_and_its_drivers() {
    let (mut s, sk) = fixture();
    let id = s.sketch_circle(sk, &n(0.0), &n(0.0), &e("2*R"), false).unwrap();
    s.sketch_offset(sk, &spec(vec![id], [15.0, 0.0], Some("OffsetSize"))).unwrap();
    close(extrude(&mut s, sk, 3.0), ring(10.0, 2.0), 1e-6, "circle offset annulus");
    let path = save(&mut s, "offset-circle-2.qcad");
    let (mut opened, report) = open(&path);
    close(volume(&report), ring(10.0, 2.0), 1e-6, "opened offset");
    assert_eq!(opened.sketch_detail(sk).unwrap().summary.dof, (0, 0));
    close(volume(&opened.param_set("Gap", &n(3.0)).unwrap()), ring(10.0, 3.0), 1e-6, "server offset parameter");
    close(set_named(&path, "OffsetSize", 4.0), ring(10.0, 4.0), 1e-6, "named offset driver");
    close(set_param(&path, "R", 12.0), ring(12.0, 2.0), 1e-6, "source radius edit");
}

/// golden_offset_2::offset_rectangle_all_native_drivers_keep_formula_and_native_mitre_area: the mitred ring
/// ((20 + 2d)(10 + 2d) - 200) * 3 at d = 2 and 3; a name for many drivers is refused, nothing changed.
#[test]
fn offset_rectangle_keeps_every_driver_formula_and_the_mitre_area() {
    let (mut s, sk) = fixture();
    let ids = s.sketch_rectangle(sk, &serde_json::from_value(json!({"w": 20, "h": 10})).unwrap()).unwrap();
    let a = s.sketch_offset(sk, &spec(ids.clone(), [20.0, 10.0], None)).unwrap();
    assert_eq!(a.dof, (0, 0));
    assert!(a.dimensions.len() >= 4);
    let detail = s.sketch_detail(sk).unwrap();
    for ci in &a.dimensions {
        assert_eq!(detail.constraints[*ci].expr.as_deref(), Some("Gap"));
    }
    let ring = |d: f64| ((20.0 + 2.0 * d) * (10.0 + 2.0 * d) - 200.0) * 3.0;
    close(extrude(&mut s, sk, 3.0), ring(2.0), 1e-6, "native mitred rectangle offset ring");
    let path = save(&mut s, "offset-rectangle-2.qcad");
    let (mut opened, report) = open(&path);
    close(volume(&report), ring(2.0), 1e-6, "opened mitred offset");
    close(volume(&opened.param_set("Gap", &n(3.0)).unwrap()), ring(3.0), 1e-6, "all offset dimensions change");
    refused(&mut s, sk, "requires exactly one native offset driver", |s| {
        s.sketch_offset(sk, &spec(ids, [20.0, 10.0], Some("ManyDrivers")))
    });
}

/// golden_offset_2::offset_straight_spline_keeps_derived_record_and_formula_after_open_and_app: y = 2; strip 20 x 2 x 3
/// = 120; Gap 3 -> 180; SplineGap 4 -> 240.
#[test]
fn offset_straight_spline_keeps_its_formula_after_open() {
    let (mut s, sk) = fixture();
    let source = s.sketch_spline(sk, &serde_json::from_value(json!({"points": [[0, 0], [10, 0], [20, 0]]})).unwrap()).unwrap();
    let a = s.sketch_offset(sk, &spec(source.entities, [10.0, 5.0], Some("SplineGap"))).unwrap();
    assert_eq!(a.dof, (0, 0));
    for id in &a.created_points {
        close(point(&s, sk, *id).y, 2.0, 1e-6, "spline offset y");
    }
    for x in [0.0, 20.0] {
        line(&mut s, sk, json!({"x1": x, "y1": 0, "x2": x, "y2": "Gap", "dimensioned": false}));
    }
    close(extrude(&mut s, sk, 3.0), 20.0 * 2.0 * 3.0, 1e-6, "straight spline strip area");
    let path = save(&mut s, "offset-straight-spline-2.qcad");
    let (mut opened, report) = open(&path);
    close(volume(&report), 120.0, 1e-6, "opened spline offset");
    close(volume(&opened.param_set("Gap", &n(3.0)).unwrap()), 180.0, 1e-6, "derived spline relaid");
    close(set_named(&path, "SplineGap", 4.0), 240.0, 1e-6, "spline named driver");
}

/// golden_offset_2::offset_refuses_zero_tied_side_and_construction_chain_without_mutation.
#[test]
fn offset_refuses_zero_and_a_tied_side() {
    let (mut s, sk) = fixture();
    let id = s.sketch_circle(sk, &n(0.0), &n(0.0), &n(20.0), false).unwrap();
    let zero = SketchOffsetSpec { distance: n(0.0), ..spec(vec![id], [15.0, 0.0], None) };
    refused(&mut s, sk, "greater than 1e-9", |s| s.sketch_offset(sk, &zero));
    refused(&mut s, sk, "offset side is ambiguous", |s| s.sketch_offset(sk, &spec(vec![id], [10.0, 0.0], None)));
    let construction = line(&mut s, sk, json!({"x1": 0, "y1": 25, "x2": 10, "y2": 25, "construction": true}));
    // 0.1.1: a construction chain is refused; QymCAD 0.2 offsets it (the native offset takes construction curves),
    // one construction copy at y = 27.
    let done = s.sketch_offset(sk, &spec(construction.entities, [5.0, 30.0], None)).unwrap();
    let detail = s.sketch_detail(sk).unwrap();
    let copy = detail.entities.iter().find(|c| done.created_entities.contains(&c.id)).unwrap();
    assert!(copy.construction);
    assert!(copy.points.iter().all(|p| (point(&s, sk, *p).y - 27.0).abs() < 1e-6));
}

/// golden_offset_2::offset_arc_curve_distance_drives_exact_annular_sector_in_app: ring(10, d) / 4 for d = 2, 3, 4.
#[test]
fn offset_arc_drives_the_exact_annular_sector() {
    let (mut s, sk) = fixture();
    let by_angles: ArcSpec = serde_json::from_value(json!({"r": "R", "start_angle": 0, "end_angle": 90})).unwrap();
    // 0.1.1: the arc of r = R from 0 to 90 degrees; QymCAD 0.2 refuses it: the start's y formula `(0)+(R)*sin(0)`
    // evaluates to zero, and a coordinate dimension must be greater than zero. The same arc by its end points:
    refused(&mut s, sk, "A dimension must be greater than zero", |s| s.sketch_arc(sk, &by_angles));
    let by_points: ArcSpec = serde_json::from_value(json!({"start": ["R", 0], "end": [0, "R"]})).unwrap();
    let source = s.sketch_arc(sk, &by_points).unwrap();
    let a = s.sketch_offset(sk, &spec(source.entities, [15.0, 0.0], Some("ArcGap"))).unwrap();
    assert_eq!(a.dof, (0, 0));
    let detail = s.sketch_detail(sk).unwrap();
    // 0.1.1: kind `curve_distance` (the old server's rewrite, F-076); QymCAD 0.2: the native centre `distance`.
    assert_eq!(detail.constraints[a.dimensions[0]].kind, "distance");
    assert_eq!(detail.constraints[a.dimensions[0]].expr.as_deref(), Some("Gap"));
    line(&mut s, sk, json!({"x1": "R", "y1": 0, "x2": "R+Gap", "y2": 0, "dimensioned": false}));
    line(&mut s, sk, json!({"x1": 0, "y1": "R", "x2": 0, "y2": "R+Gap", "dimensioned": false}));
    close(extrude(&mut s, sk, 3.0), ring(10.0, 2.0) / 4.0, 1e-6, "exact circular offset arc sector");
    let path = save(&mut s, "offset-arc-2.qcad");
    let (mut opened, report) = open(&path);
    close(volume(&report), ring(10.0, 2.0) / 4.0, 1e-6, "opened arc sector");
    close(volume(&opened.param_set("Gap", &n(3.0)).unwrap()), ring(10.0, 3.0) / 4.0, 1e-6, "server arc offset edit");
    close(set_named(&path, "ArcGap", 4.0), ring(10.0, 4.0) / 4.0, 1e-6, "arc offset named driver");
}

/// golden_offset_2::offset_ellipse_circle_control_retains_native_record_and_analytic_annulus: a fitted spline within
/// perimeter * 0.01 * height of ring(10, d) for d = 2, 3, 4.
#[test]
fn offset_ellipse_keeps_its_record_and_the_analytic_annulus() {
    let (mut s, sk) = fixture();
    let source = s.sketch_ellipse(sk, &serde_json::from_value(json!({"rx": "R", "ry": "R"})).unwrap()).unwrap();
    let a = s.sketch_offset(sk, &spec(source.entities, [15.0, 0.0], Some("EllipseGap"))).unwrap();
    assert_eq!(a.dof, (0, 0));
    // The old check read the offset record (`offsets.len() == 1`); here: one fitted copy, driven by the named Gap.
    let detail = s.sketch_detail(sk).unwrap();
    assert_eq!(detail.entities.iter().filter(|c| a.created_entities.contains(&c.id)).map(|c| c.kind).collect::<Vec<_>>(), ["spline"]);
    assert_eq!(detail.constraints[a.dimensions[0]].expr.as_deref(), Some("Gap"));
    let tolerance = 2.0 * PI * 14.0 * 0.01 * 3.0;
    close(extrude(&mut s, sk, 3.0), ring(10.0, 2.0), tolerance, "ellipse circular control");
    let path = save(&mut s, "offset-ellipse-2.qcad");
    let (mut opened, report) = open(&path);
    assert_eq!(opened.named_dimensions().iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["EllipseGap"]);
    close(volume(&report), ring(10.0, 2.0), tolerance, "opened ellipse offset");
    close(volume(&opened.param_set("Gap", &n(3.0)).unwrap()), ring(10.0, 3.0), tolerance, "server ellipse offset edit");
    close(set_named(&path, "EllipseGap", 4.0), ring(10.0, 4.0), tolerance, "ellipse offset named driver");
}

/// golden_offset_2::a_circle_offset_takes_the_side_nearer_the_hint_by_exact_radius: the inner copy, r = 99.99.
#[test]
fn a_circle_offset_takes_the_side_nearer_the_hint() {
    let (mut s, sk) = fixture();
    let id = s.sketch_circle(sk, &n(0.0), &n(0.0), &n(200.0), false).unwrap();
    let hint = SketchOffsetSpec {
        curves: SketchCurveSel::Ids(vec![id]),
        distance: n(0.01),
        toward: [n(99.89982691707787), n(4.361720639596774)],
        dimension_name: None,
    };
    let out = s.sketch_offset(sk, &hint).unwrap();
    let copy = s.sketch_detail(sk).unwrap().entities.into_iter().find(|c| out.created_entities.contains(&c.id)).unwrap();
    close(copy.r.unwrap(), 99.99, 1e-9, "inner copy, nearer the hint");
}

/// golden_curve_edits_2::trim_circle_to_half_disk_tracks_boundary_and_radius_in_app: 25 pi, after open and R 6: 36 pi.
#[test]
fn trim_circle_to_half_disk_tracks_boundary_and_radius() {
    let mut s = Session::new_part().unwrap();
    s.param_set("R", &n(5.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let c = s.sketch_circle(sk, &n(0.0), &n(0.0), &e("2*R"), false).unwrap();
    line(&mut s, sk, json!({"x1": -20, "y1": 0, "x2": 20, "y2": 0, "construction": true}));
    let out = s.sketch_trim(sk, &pick(c, 0.0, -5.0)).unwrap();
    // 0.1.1: the half is a new arc entity; QymCAD 0.2: the circle keeps its id and becomes the arc.
    assert!(out.created_entities.is_empty());
    assert_eq!(out.changed_entities, [c]);
    assert_eq!(out.dof.1, 0, "the trim leaves no redundant constraint");
    let d = s.sketch_detail(sk).unwrap();
    let arc = d.entities.iter().find(|x| x.kind == "arc").unwrap();
    for id in &arc.points[1..] {
        assert!(d.constraints.iter().any(|c| c.kind == "point_on_line" && c.points.contains(id)), "trimmed end {id} on the cutter");
    }
    let (a, b) = (point(&s, sk, arc.points[1]), point(&s, sk, arc.points[2]));
    line(&mut s, sk, json!({"x1": a.x, "y1": a.y, "x2": b.x, "y2": b.y, "dimensioned": false}));
    close(extrude(&mut s, sk, 2.0), PI * 25.0, 1e-6, "half disk extrusion");
    let path = save(&mut s, "stage2-trim.qcad");
    let (mut opened, report) = open(&path);
    close(volume(&report), PI * 25.0, 1e-6, "trim reopen");
    close(volume(&opened.param_set("R", &n(6.0)).unwrap()), PI * 36.0, 1e-6, "trim radius edit");
}

/// golden_curve_edits_2::extend_free_end_attaches_to_formula_boundary_and_refuses_held_end and
/// an_extended_end_follows_its_boundary_when_the_boundary_moves.
#[test]
fn extend_free_end_reaches_the_boundary_and_refuses_a_held_end() {
    let mut s = Session::new_part().unwrap();
    s.param_set("L", &n(20.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let a = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": 10, "y2": 0, "dimensioned": false}));
    let b = line(&mut s, sk, json!({"x1": "L", "y1": -5, "x2": "L", "y2": 10, "construction": true}));
    let spec =
        ExtendSpec { curve: EntityRef::Id(a.entities[0]), at: [n(10.0), n(0.0)], target: Some(EntityRef::Id(b.entities[0])), both: false };
    let out = s.sketch_extend(sk, &spec).unwrap();
    assert!(!out.free_points.is_empty());
    close(point(&s, sk, a.points[1]).x, 20.0, 1e-6, "extended x");
    // 0.1.1: the server tied the new end to the boundary (point_on_line); QymCAD 0.2 lays no tie (the app's extend).
    let ties = s.sketch_detail(sk).unwrap().constraints.into_iter().filter(|c| c.points.contains(&a.points[1])).count();
    assert_eq!(ties, 0);
    let held = line(&mut s, sk, json!({"x1": 30, "y1": 0, "x2": 40, "y2": 0}));
    let spec = ExtendSpec { curve: EntityRef::Id(held.entities[0]), at: [n(40.0), n(0.0)], target: None, both: false };
    refused(&mut s, sk, "meets nothing", |s| s.sketch_extend(sk, &spec));
    let path = save(&mut s, "stage2-extend-follow.qcad");
    let mut opened = open(&path).0;
    opened.param_set("L", &n(26.0)).unwrap();
    // 0.1.1: the end follows the boundary to 26; QymCAD 0.2: untied, it stays at 20.
    close(point(&opened, sk, a.points[1]).x, 20.0, 1e-6, "the extended end after the boundary moved");
}

/// golden_curve_edits_2::break_line_keeps_original_id_and_reports_free_cut_point.
#[test]
fn break_line_keeps_its_id_and_reports_the_free_cut_point() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let a = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": 10, "y2": 0}));
    let out = s.sketch_break(sk, &break_at(a.entities[0], Some([4.0, 0.0]), false)).unwrap();
    assert_eq!(out.created_entities.len(), 1);
    assert!(s.sketch_detail(sk).unwrap().entities.iter().any(|x| x.id == a.entities[0]));
    assert!(out.dof.0 > 0);
    assert!(!out.free_points.is_empty());
}

/// golden_curve_edits_2::a_trimmed_circle_follows_its_cutting_line_after_open_and_in_app: 2 * segment(5, 1).
#[test]
fn a_trimmed_circle_and_its_cutting_line() {
    let segment = |r: f64, c: f64| r * r * (c / r).acos() - c * (r * r - c * c).sqrt();
    let mut s = Session::new_part().unwrap();
    s.param_set("R", &n(5.0)).unwrap();
    s.param_set("Cut", &n(1.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let c = s.sketch_circle(sk, &n(0.0), &n(0.0), &e("2*R"), false).unwrap();
    let cutter = line(&mut s, sk, json!({"x1": -20, "y1": "Cut", "x2": 20, "y2": "Cut"}));
    let out = s.sketch_trim(sk, &pick(c, 0.0, -5.0)).unwrap();
    assert!(out.dropped_formulas.is_empty(), "the radius formula survives the trim: {:?}", out.dropped_formulas);
    for x in [-15.0, 15.0] {
        let out = s.sketch_trim(sk, &pick(cutter.entities[0], x, 1.0)).unwrap();
        // 0.1.1: the tails go and `Cut` stays; QymCAD 0.2: each tail takes the `Cut` height of its own end with it.
        assert_eq!(out.dropped_formulas.iter().map(|d| d.expr.as_deref()).collect::<Vec<_>>(), [Some("Cut")]);
    }
    let d = s.sketch_detail(sk).unwrap();
    assert_eq!(d.entities.iter().filter(|x| x.kind == "line").count(), 1, "only the chord of the cutter is left");
    // 0.1.1: (0, 0), fully defined; QymCAD 0.2: (2, 2), the chord ends lost their heights and keep the trim's ties.
    assert_eq!(d.summary.dof, (2, 2));
    close(extrude(&mut s, sk, 2.0), 2.0 * segment(5.0, 1.0), 1e-6, "circular segment above y=1");
    let path = save(&mut s, "stage2-trim-follow.qcad");
    let (mut opened, report) = open(&path);
    close(volume(&report), 2.0 * segment(5.0, 1.0), 1e-6, "reopened segment");
    // 0.1.1: Cut 2 gives 2 * segment(5, 2); QymCAD 0.2: `Cut` no longer drives the chord, the segment stays.
    close(volume(&opened.param_set("Cut", &n(2.0)).unwrap()), 2.0 * segment(5.0, 1.0), 1e-6, "Cut no longer drives the arc");
}

/// golden_curve_edits_2::a_broken_ellipse_keeps_its_area_and_its_axis_formula: 2 pi 8 4, A 10 -> 2 pi 10 4.
#[test]
fn a_broken_ellipse_keeps_its_area_and_its_axis_formula() {
    let mut s = Session::new_part().unwrap();
    s.param_set("A", &n(8.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let el = s.sketch_ellipse(sk, &serde_json::from_value(json!({"rx": "A", "ry": 4})).unwrap()).unwrap();
    let out = s.sketch_break(sk, &break_at(el.entities[0], Some([0.0, 4.0]), false)).unwrap();
    assert!(!out.created_entities.is_empty(), "the ellipse is split into pieces");
    assert!(out.dropped_formulas.is_empty(), "no formula is lost: {:?}", out.dropped_formulas);
    close(extrude(&mut s, sk, 2.0), 2.0 * PI * 8.0 * 4.0, 1e-6, "pi*a*b*h of the split ellipse");
    let path = save(&mut s, "stage2-break-ellipse.qcad");
    close(set_param(&path, "A", 10.0), 2.0 * PI * 10.0 * 4.0, 1e-6, "the axis formula drives both pieces");
}

/// golden_curve_edits_2::breaking_at_intersections_splits_a_circle_into_its_pieces.
#[test]
fn breaking_at_intersections_is_refused() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let c = s.sketch_circle(sk, &n(0.0), &n(0.0), &n(10.0), false).unwrap();
    line(&mut s, sk, json!({"x1": -10, "y1": 0, "x2": 10, "y2": 0, "construction": true}));
    line(&mut s, sk, json!({"x1": 0, "y1": -10, "x2": 0, "y2": 10, "construction": true}));
    // 0.1.1: four arcs; QymCAD 0.2 has no break-at-every-intersection door (STAGE3-REPORT): refused, nothing changed.
    refused(&mut s, sk, "is not available in QymCAD 0.2", |s| s.sketch_break(sk, &break_at(c, None, true)));
    refused(&mut s, sk, "exactly one of `at` or `intersections: true`", |s| s.sketch_break(sk, &break_at(c, Some([5.0, 0.0]), true)));
}

/// golden_curve_edits_2::a_formula_dimension_removed_by_an_edit_is_reported.
#[test]
fn a_formula_dimension_removed_by_an_edit_is_reported() {
    let mut s = Session::new_part().unwrap();
    s.param_set("R", &n(5.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let c = s.sketch_circle(sk, &n(0.0), &n(0.0), &e("2*R"), false).unwrap();
    let out = s.sketch_trim(sk, &pick(c, 5.0, 0.0)).unwrap();
    assert_eq!(out.removed_entities, vec![c]);
    assert_eq!(out.dropped_formulas.iter().map(|d| d.expr.as_deref()).collect::<Vec<_>>(), vec![Some("2*R")]);
}

/// golden_curve_edits_2::a_dropped_formula_is_the_one_that_was_removed.
#[test]
fn a_dropped_formula_is_the_one_that_was_removed() {
    let mut s = Session::new_part().unwrap();
    s.param_set("d", &n(6.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let first = s.sketch_circle(sk, &n(0.0), &n(0.0), &e("d"), false).unwrap();
    s.sketch_circle(sk, &n(20.0), &n(0.0), &e("d"), false).unwrap();
    let before = s.sketch_detail(sk).unwrap();
    let centre = before.entities.iter().find(|x| x.id == first).unwrap().points[0];
    let expected = before.constraints.iter().find(|c| c.kind == "diameter" && c.points.contains(&centre)).unwrap().index;
    let out = s.sketch_trim(sk, &pick(first, 3.0, 0.0)).unwrap();
    assert_eq!(out.dropped_formulas.iter().map(|c| c.index).collect::<Vec<_>>(), vec![expected]);
}

/// golden_curve_edits_2::the_pieces_of_a_broken_line_stay_on_the_line.
#[test]
fn the_pieces_of_a_broken_line() {
    let mut s = Session::new_part().unwrap();
    s.param_set("W", &n(20.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let a = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": "W", "y2": 10}));
    assert_eq!(s.sketch_detail(sk).unwrap().summary.dof, (0, 0));
    let out = s.sketch_break(sk, &break_at(a.entities[0], Some([10.0, 5.0]), false)).unwrap();
    // 0.1.1: (1, 0), the old server tied the cut point to the line; QymCAD 0.2: (2, 0), the app's break lays no tie.
    assert_eq!(out.dof, (2, 0));
    let cut = out.created_points[0];
    let spec = ConstrainSpec {
        kind: ConstraintKind::Distance,
        refs: vec![SketchRef::Frame(FrameRef::Origin), SketchRef::Id(cut)],
        value: Some(e("W/4")),
        axis: DistAxis::X,
        reference: false,
    };
    // 0.1.1: (0, 0) after x = W/4; QymCAD 0.2: (1, 0).
    assert_eq!(s.sketch_constrain(sk, &spec).unwrap().dof, (1, 0));
    s.param_set("W", &n(40.0)).unwrap();
    let p = point(&s, sk, cut);
    close(p.x, 10.0, 1e-9, "cut point x");
    // 0.1.1: y 2.5, on the line to (40, 10); QymCAD 0.2: untied, the cut point stays at y 5 and the pieces bend.
    close(p.y, 5.0, 1e-9, "cut point y");

    let sk = s.sketch_create(&xy(), None).unwrap();
    let a = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": "W", "y2": 10}));
    line(&mut s, sk, json!({"x1": 10, "y1": -5, "x2": 10, "y2": 20}));
    line(&mut s, sk, json!({"x1": 30, "y1": -5, "x2": 30, "y2": 20}));
    // 0.1.1: two new points, (0, 0); QymCAD 0.2 has no break-at-every-intersection door.
    refused(&mut s, sk, "is not available in QymCAD 0.2", |s| s.sketch_break(sk, &break_at(a.entities[0], None, true)));
}

/// golden_curve_edits_2::a_line_broken_at_a_driven_point_is_refused_rather_than_bent.
#[test]
fn a_line_broken_at_a_driven_point() {
    let mut s = Session::new_part().unwrap();
    s.param_set("K", &n(5.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let a = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": 20, "y2": 10}));
    let driven = line(&mut s, sk, json!({"x1": 10, "y1": "K", "x2": 10, "y2": 30, "construction": true}));
    // 0.1.1: refused ("would bend"); QymCAD 0.2 welds the pieces to the driven point, fully defined, so K now bends
    // the line at that point.
    let out = s.sketch_break(sk, &break_at(a.entities[0], Some([10.0, 5.0]), false)).unwrap();
    assert!(out.created_points.is_empty());
    assert_eq!(out.dof, (0, 0));
    s.param_set("K", &n(8.0)).unwrap();
    close(point(&s, sk, driven.points[0]).y, 8.0, 1e-9, "the joint follows K off the old line");

    // A point already tied to the line keeps the pieces straight, and the break is accepted.
    let sk = s.sketch_create(&xy(), None).unwrap();
    let a = line(&mut s, sk, json!({"x1": 0, "y1": 0, "x2": 20, "y2": 10}));
    let b = line(&mut s, sk, json!({"x1": 10, "y1": 5, "x2": 10, "y2": 30, "dimensioned": false}));
    let spec = ConstrainSpec {
        kind: ConstraintKind::PointOnCurve,
        refs: vec![SketchRef::Id(b.points[0]), SketchRef::Id(a.entities[0])],
        value: None,
        axis: DistAxis::Aligned,
        reference: false,
    };
    s.sketch_constrain(sk, &spec).unwrap();
    let out = s.sketch_break(sk, &break_at(a.entities[0], Some([10.0, 5.0]), false)).unwrap();
    assert!(out.created_points.is_empty(), "the pieces meet at the existing point");
}

/// The old horizontal line: its far end's height is replaced by a horizontal (the row is found by its point; 0.2 lists
/// the frame point first).
fn horizontal_line(s: &mut Session, sketch: Id) -> Added {
    let a = line(s, sketch, json!({"x1": -10, "y1": 5, "x2": 10, "y2": 5}));
    let rows = s.sketch_detail(sketch).unwrap().constraints;
    let height = rows.iter().find(|c| c.kind == "distance_y" && c.points.contains(&a.points[1])).unwrap().index;
    s.sketch_remove_constraint(sketch, height).unwrap();
    let horizontal = ConstrainSpec {
        kind: ConstraintKind::Horizontal,
        refs: vec![SketchRef::Id(a.entities[0])],
        value: None,
        axis: DistAxis::Aligned,
        reference: false,
    };
    s.sketch_constrain(sketch, &horizontal).unwrap();
    a
}

/// golden_curve_edits_2::a_horizontal_line_broken_at_a_driven_point_is_refused_both_ways.
#[test]
fn a_horizontal_line_broken_at_a_driven_point() {
    for intersections in [true, false] {
        let mut s = Session::new_part().unwrap();
        s.param_set("K", &n(5.0)).unwrap();
        let sk = s.sketch_create(&xy(), None).unwrap();
        let a = horizontal_line(&mut s, sk);
        line(&mut s, sk, json!({"x1": 0, "y1": "K", "x2": 0, "y2": 20, "construction": true}));
        assert_eq!(s.sketch_detail(sk).unwrap().summary.dof, (0, 0));
        let spec = break_at(a.entities[0], (!intersections).then_some([0.0, 5.0]), intersections);
        if intersections {
            // 0.1.1: refused ("would bend"); QymCAD 0.2: refused, there is no break-at-every-intersection door.
            refused(&mut s, sk, "is not available in QymCAD 0.2", |s| s.sketch_break(sk, &spec));
        } else {
            // 0.1.1: refused ("redundant constraints"); QymCAD 0.2 takes the break and reports the redundant row.
            let out = s.sketch_break(sk, &spec).unwrap();
            assert!(out.created_points.is_empty());
            assert_eq!(out.dof, (0, 1));
        }
    }
}

/// golden_curve_edits_2::a_horizontal_line_broken_at_a_free_existing_point_is_accepted.
#[test]
fn a_horizontal_line_broken_at_a_free_existing_point_is_accepted() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let a = horizontal_line(&mut s, sk);
    let free = line(&mut s, sk, json!({"x1": 0, "y1": 5, "x2": 3, "y2": 20, "construction": true, "dimensioned": false}));
    let dof = s.sketch_detail(sk).unwrap().summary.dof;
    let out = s.sketch_break(sk, &break_at(a.entities[0], Some([0.0, 5.0]), false)).unwrap();
    assert!(out.created_points.is_empty(), "the pieces meet at the existing point");
    assert_eq!(out.dof.1, 0);
    assert!(out.dof.0 <= dof.0);
    close(point(&s, sk, free.points[0]).y, 5.0, 1e-9, "the split point stays on the line");
}
