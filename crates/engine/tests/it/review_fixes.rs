//! Review of steps 2 and 3 (`docs/port-0.2/STAGE3-REVIEW-FIXES.md`): each finding reproduced on the engine, the state
//! read back from the session.

use qymcad_engine::*;

fn n(v: f64) -> Num {
    Num::Value(v)
}
fn xy() -> PlaneRef {
    PlaneRef::Base(BaseName::XY)
}

fn e(v: &str) -> Num {
    Num::Expr(v.into())
}
fn arc(s: &mut Session, sketch: Id, spec: serde_json::Value) -> Result<Added> {
    s.sketch_arc(sketch, &serde_json::from_value(spec).unwrap())
}
/// The arc's end points as (angle in degrees from +x in 0..360, distance) about the centre, start first.
fn ends(s: &Session, sketch: Id, added: &Added) -> Vec<(f64, f64)> {
    let d = s.sketch_detail(sketch).unwrap();
    let at = |id: Id| d.points.iter().find(|p| p.id == id).map(|p| (p.x, p.y)).unwrap();
    let (cx, cy) = at(added.points[0]);
    added.points[1..]
        .iter()
        .map(|id| {
            let (x, y) = at(*id);
            (((y - cy).atan2(x - cx).to_degrees() + 360.0) % 360.0, (x - cx).hypot(y - cy))
        })
        .collect()
}
fn same(actual: &[(f64, f64)], expected: &[(f64, f64)], what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}: {actual:?}");
    for (a, b) in actual.iter().zip(expected) {
        let turn = (a.0 - b.0).rem_euclid(360.0).min((b.0 - a.0).rem_euclid(360.0));
        assert!(turn < 1e-6 && (a.1 - b.1).abs() < 1e-6, "{what}: {actual:?} vs {expected:?}");
    }
}
fn radius_row(s: &Session, sketch: Id) -> ConstraintInfo {
    let rows: Vec<_> = s.sketch_detail(sketch).unwrap().constraints.into_iter().filter(|c| c.kind == "radius").collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    rows[0].clone()
}

/// Finding 8: a polar arc keeps a native radius dimension with its formula, and its ends keep their angles when the
/// radius changes (by parameter, by dimension_set, across a global axis, after save and open), in both turnings, for
/// reflex sweeps and for ends on an axis of the centre.
#[test]
fn f8_a_polar_arc_keeps_its_radius_formula_and_its_end_angles() {
    let mut s = Session::new_part().unwrap();
    s.param_set("r", &n(6.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let cases = [
        // centre (-4, 2), 60 -> 200 counter-clockwise: the start x crosses the y axis when r goes 6 -> 10.
        (serde_json::json!({"cx": -4, "cy": 2, "r": "r", "start_angle": 60, "end_angle": 200}), [60.0, 200.0]),
        // clockwise, a reflex sweep of 270 degrees.
        (serde_json::json!({"cx": 40, "cy": 2, "r": "r", "start_angle": 300, "end_angle": 30, "ccw": false}), [300.0, 30.0]),
        // the case finding 8 names: centre at the origin, 0 -> 90, ends on the axes.
        (serde_json::json!({"cx": 0, "cy": 0, "r": "r", "start_angle": 0, "end_angle": 90}), [0.0, 90.0]),
        // ends on the centre's own axes, 180 -> 270, reflex the other way round.
        (serde_json::json!({"cx": 80, "cy": -30, "r": "r", "start_angle": 180, "end_angle": 270, "ccw": false}), [180.0, 270.0]),
    ];
    let mut arcs = Vec::new();
    for (spec, angles) in &cases {
        let added = arc(&mut s, sk, spec.clone()).unwrap_or_else(|e| panic!("{spec}: {e}"));
        same(&ends(&s, sk, &added), &[(angles[0], 6.0), (angles[1], 6.0)], &spec.to_string());
        arcs.push(added);
    }
    let detail = s.sketch_detail(sk).unwrap();
    let radii: Vec<_> = detail.constraints.iter().filter(|c| c.kind == "radius").collect();
    assert_eq!(radii.len(), 4, "a radius dimension per arc: {radii:?}");
    assert!(radii.iter().all(|c| c.expr.as_deref() == Some("r") && c.value == Some(6.0)), "{radii:?}");
    assert_eq!(detail.summary.dof.0, 0, "fully defined");
    s.param_set("r", &n(10.0)).unwrap();
    for ((spec, angles), added) in cases.iter().zip(&arcs) {
        same(&ends(&s, sk, added), &[(angles[0], 10.0), (angles[1], 10.0)], &format!("r = 10: {spec}"));
    }
    // dimension_set on the radius row of the first arc: its ends move along their rays.
    let sk1 = s.sketch_create(&xy(), None).unwrap();
    let added = arc(&mut s, sk1, cases[0].0.clone()).unwrap();
    let row = radius_row(&s, sk1);
    s.dimension_set(&DimensionTarget::Sketch { sketch: sk1, constraint: row.index }, Some(&n(8.0)), None).unwrap();
    same(&ends(&s, sk1, &added), &[(60.0, 8.0), (200.0, 8.0)], "dimension_set 8");
    s.dimension_set(&DimensionTarget::Sketch { sketch: sk1, constraint: row.index }, Some(&e("r/2")), None).unwrap();
    same(&ends(&s, sk1, &added), &[(60.0, 5.0), (200.0, 5.0)], "dimension_set r/2");
    // Saved and opened: the same ends and the same radius formulas, and they still follow r.
    let path = crate::scratch::path("review-f8-arcs.qcad");
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    let (mut t, report) = Session::open(&path).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    for ((spec, angles), added) in cases.iter().zip(&arcs) {
        same(&ends(&t, sk, added), &[(angles[0], 10.0), (angles[1], 10.0)], &format!("opened: {spec}"));
    }
    assert_eq!(radius_row(&t, sk1).expr.as_deref(), Some("r/2"));
    t.param_set("r", &n(7.0)).unwrap();
    same(&ends(&t, sk1, &added), &[(60.0, 3.5), (200.0, 3.5)], "opened, r = 7");
    for ((spec, angles), added) in cases.iter().zip(&arcs) {
        same(&ends(&t, sk, added), &[(angles[0], 7.0), (angles[1], 7.0)], &format!("opened, r = 7: {spec}"));
    }
}

/// Finding 8: what QymCAD 0.2 cannot hold is refused with words that say so; a free arc keeps the old checks.
#[test]
fn f8_arc_angle_formulas_are_refused_and_a_radius_must_be_positive() {
    let mut s = Session::new_part().unwrap();
    s.param_set("a", &n(30.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let before = format!("{:?}", s.sketch_detail(sk).unwrap());
    for (spec, words) in [
        (serde_json::json!({"r": 5, "start_angle": "a", "end_angle": 90}), "arc angle formulas are not available in QymCAD 0.2"),
        (serde_json::json!({"r": -5, "start_angle": 0, "end_angle": 90}), "arc radius must be positive, got -5"),
        (serde_json::json!({"r": -5, "start_angle": 0, "end_angle": 90, "dimensioned": false}), "arc radius must be positive, got -5"),
        (serde_json::json!({"r": 5, "start_angle": 10, "end_angle": 370}), "start and end angles coincide; use a circle for a full circle"),
    ] {
        let error = arc(&mut s, sk, spec.clone()).unwrap_err().to_string();
        assert!(error.contains(words), "{spec}: {error}");
        assert_eq!(format!("{:?}", s.sketch_detail(sk).unwrap()), before, "{spec}");
    }
    // A free arc evaluates the formulas once: it is drawn there and keeps no dimension.
    let added = arc(&mut s, sk, serde_json::json!({"r": 5, "start_angle": "a", "end_angle": 90, "dimensioned": false})).unwrap();
    same(&ends(&s, sk, &added), &[(30.0, 5.0), (90.0, 5.0)], "free arc");
    assert!(s.sketch_detail(sk).unwrap().constraints.iter().all(|c| c.value.is_none()));
}

/// Finding 9: QymCAD 0.2 holds no end angle of an elliptical arc: its ends stay near where they were when the axes or
/// the turn change (observed: 30 degrees became 50.9 when the width went 20 -> 30). So a dimensioned elliptical arc
/// takes numbers only, and dimension_set does not change its w, h or turn; a whole ellipse keeps them.
#[test]
fn f9_an_elliptical_arc_takes_numbers_and_keeps_its_end_angles() {
    let mut s = Session::new_part().unwrap();
    s.param_set("k", &n(10.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let before = format!("{:?}", s.sketch_detail(sk).unwrap());
    let spec = |rx: serde_json::Value, cx: serde_json::Value| -> EllipseArcSpec {
        serde_json::from_value(serde_json::json!({
            "cx": cx, "cy": 2, "rx": rx, "ry": 5, "turn": 30, "start_angle": 30, "end_angle": 120
        }))
        .unwrap()
    };
    for (rx, cx) in [(serde_json::json!("k"), serde_json::json!(3)), (serde_json::json!(10), serde_json::json!("k-7"))] {
        let error = s.sketch_ellipse_arc(sk, &spec(rx.clone(), cx.clone())).unwrap_err().to_string();
        assert!(error.contains("a dimensioned elliptical arc takes numbers only in QymCAD 0.2"), "{rx} {cx}: {error}");
        assert_eq!(format!("{:?}", s.sketch_detail(sk).unwrap()), before);
    }
    let added = s.sketch_ellipse_arc(sk, &spec(serde_json::json!(10), serde_json::json!(3))).unwrap();
    let eccentric = |s: &Session| -> Vec<f64> {
        let d = s.sketch_detail(sk).unwrap();
        let ends: Vec<_> = d.points.iter().filter(|p| added.points[3..].contains(&p.id)).map(|p| (p.x, p.y)).collect();
        let (sin, cos) = 30f64.to_radians().sin_cos();
        ends.iter()
            .map(|(x, y)| {
                let (u, v) = (x - 3.0, y - 2.0);
                let (along, across) = (u * cos + v * sin, -u * sin + v * cos);
                ((across / 5.0).atan2(along / 10.0).to_degrees() + 360.0) % 360.0
            })
            .collect()
    };
    let angles = eccentric(&s);
    assert!((angles[0] - 30.0).abs() < 1e-6 && (angles[1] - 120.0).abs() < 1e-6, "{angles:?}");
    let detail = format!("{:?}", s.sketch_detail(sk).unwrap());
    for key in ["w", "h", "turn"] {
        let target = DimensionTarget::Feature { feature: added.entities[0], key: key.into() };
        let error = s.dimension_set(&target, Some(&n(24.0)), None).unwrap_err().to_string();
        assert!(error.contains("QymCAD 0.2 does not hold the end angles of an elliptical arc"), "{key}: {error}");
        assert_eq!(format!("{:?}", s.sketch_detail(sk).unwrap()), detail, "{key}");
    }
    // A whole ellipse still takes its sizes.
    let whole: EllipseSpec = serde_json::from_value(serde_json::json!({"cx": 40, "rx": "k", "ry": 5})).unwrap();
    let ellipse = s.sketch_ellipse(sk, &whole).unwrap();
    s.dimension_set(&DimensionTarget::Feature { feature: ellipse.entities[0], key: "w".into() }, Some(&n(30.0)), None).unwrap();
}
