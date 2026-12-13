//! Stage 3 part B: native sketch patterns and `dimension_set`, with the 0.1.1 oracles of golden_sketch_pattern,
//! golden_dimensions_1, golden_dimension_index and golden_datum_tilt where 0.2 keeps them. Every tool: success read back
//! from the session, refusal with nothing changed, undo.

use qymcad_engine::*;
use serde_json::json;

fn n(v: f64) -> Num {
    Num::Value(v)
}
fn e(v: &str) -> Num {
    Num::Expr(v.into())
}
fn close(actual: f64, expected: f64, what: &str) {
    assert!((actual - expected).abs() <= 1e-6, "{what}: {actual} vs {expected}");
}
fn xy() -> PlaneRef {
    PlaneRef::Base(BaseName::XY)
}
fn state(s: &Session) -> String {
    format!("{:?} {:?} {:?}", s.info(), s.params(), s.named_dimensions())
}
fn rect(s: &mut Session, cx: f64, cy: f64, w: f64, h: f64) -> (Id, Vec<Id>) {
    let sk = s.sketch_create(&xy(), None).unwrap();
    let spec: RectSpec = serde_json::from_value(json!({"cx": cx, "cy": cy, "w": w, "h": h})).unwrap();
    let lines = s.sketch_rectangle(sk, &spec).unwrap();
    (sk, lines)
}
fn extrude(s: &mut Session, args: serde_json::Value) -> Id {
    let args: Extrude = serde_json::from_value(args).unwrap();
    let (id, report) = s.extrude(&args).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    id
}
fn volume(s: &Session) -> f64 {
    s.result_bodies().iter().map(|b| b.volume.unwrap()).sum()
}
fn linear(count: Num, dx: Num, dy: Num) -> SketchPatternKind {
    SketchPatternKind::Linear { count, dx, dy, count2: None, dx2: None, dy2: None }
}
/// Refused with these words, and the document, the parameters and the names are as they were.
fn refused<T: std::fmt::Debug>(s: &mut Session, words: &str, op: impl FnOnce(&mut Session) -> Result<T>) {
    let before = state(s);
    let error = op(s).unwrap_err().to_string();
    assert!(error.contains(words), "{words}: {error}");
    assert_eq!(state(s), before, "refusal changed the document: {error}");
}

/// golden_sketch_pattern::linear_pattern_has_hand_count_area_and_grid_coordinates: 4 x 10 x 6 x 5 = 1200.
#[test]
fn linear_pattern_has_hand_count_area_and_grid() {
    let mut s = Session::new_part().unwrap();
    let (sk, source) = rect(&mut s, 0.0, 0.0, 10.0, 6.0);
    let before = state(&s);
    let r = s.sketch_pattern_create(sk, &source, &linear(n(4.0), n(15.0), n(0.0))).unwrap();
    assert!(r.created_instances.len() > source.len());
    assert_eq!(r.source, source);
    assert_eq!(s.resolve(&r.pattern.to_string()).unwrap(), r.pattern, "a pattern id resolves");
    assert_eq!(r.formulas.get("dx").map(String::as_str), Some("15"));
    s.undo().unwrap();
    assert_eq!(state(&s), before, "undo takes the pattern back");
    s.sketch_pattern_create(sk, &source, &linear(n(4.0), n(15.0), n(0.0))).unwrap();
    extrude(&mut s, json!({"sketch": sk, "height": 5, "op": "new_body"}));
    close(volume(&s), 4.0 * 10.0 * 6.0 * 5.0, "linear pattern volume");

    // A diagonal literal step and a second row: 3 x 2 copies of a 2 x 1 rectangle at (5,7) and (20,30) steps.
    let (sk2, source2) = rect(&mut s, 0.0, 0.0, 2.0, 1.0);
    let kind =
        SketchPatternKind::Linear { count: n(3.0), dx: n(5.0), dy: n(7.0), count2: Some(n(2.0)), dx2: Some(n(20.0)), dy2: Some(n(30.0)) };
    let r2 = s.sketch_pattern_create(sk2, &source2, &kind).unwrap();
    // A rectangle copies as a whole figure: its four sides and its two construction diagonals.
    assert_eq!(r2.created_instances.len(), 5 * 6);
    let points = s.sketch_detail(sk2).unwrap().points;
    for (x, y) in [(5.0 * 2.0 + 20.0, 7.0 * 2.0 + 30.0), (20.0, 30.0), (10.0, 14.0)] {
        assert!(
            points.iter().any(|p| (p.x - (x + 1.0)).abs() < 1e-6 && (p.y - (y + 0.5)).abs() < 1e-6),
            "missing grid corner at ({x}, {y}) + (1, 0.5)"
        );
    }
}

/// golden_sketch_pattern::circular_pattern_uses_full_and_sector_native_steps.
#[test]
fn circular_pattern_uses_full_and_sector_steps() {
    let mut s = Session::new_part().unwrap();
    let (sk, source) = rect(&mut s, 5.0, 0.0, 1.0, 1.0);
    let centre = [n(0.0), n(0.0)];
    let full =
        s.sketch_pattern_create(sk, &source, &SketchPatternKind::Circular { count: n(4.0), centre: centre.clone(), angle: n(360.0) });
    assert!(full.unwrap().created_instances.len() > source.len());
    extrude(&mut s, json!({"sketch": sk, "height": 1, "op": "new_body"}));
    close(volume(&s), 4.0, "four unit squares");
    let (sk2, source2) = rect(&mut s, 5.0, 0.0, 1.0, 1.0);
    let sector = s.sketch_pattern_create(sk2, &source2, &SketchPatternKind::Circular { count: n(3.0), centre, angle: n(90.0) }).unwrap();
    assert!(sector.created_instances.len() > source2.len());
    // A sector spreads total/max(count, 2): 90/3, the last copy at 60 degrees, one step short of the end.
    let (sin, cos) = 60_f64.to_radians().sin_cos();
    let (x, y) = (5.5 * cos - 0.5 * sin, 5.5 * sin + 0.5 * cos);
    let points = s.sketch_detail(sk2).unwrap().points;
    assert!(points.iter().any(|p| (p.x - x).abs() < 1e-6 && (p.y - y).abs() < 1e-6), "corner of the copy at 60 degrees");
}

/// golden_sketch_pattern::pattern_formulas_update_save_load_and_dimension_set.
#[test]
fn pattern_formulas_update_save_load_and_dimension_set() {
    let mut s = Session::new_part().unwrap();
    s.param_set("n", &n(3.0)).unwrap();
    s.param_set("step", &n(15.0)).unwrap();
    let (sk, source) = rect(&mut s, 0.0, 0.0, 2.0, 1.0);
    let r = s.sketch_pattern_create(sk, &source, &linear(e("n"), e("step"), n(0.0))).unwrap();
    assert_eq!(r.created_instances.len(), 2 * 6, "two copies of four sides and two diagonals");
    assert_eq!(r.formulas.get("count").map(String::as_str), Some("n"));
    assert_eq!(r.formulas.get("dx").map(String::as_str), Some("step"));
    assert_eq!(r.evaluated.get("dx"), Some(&15.0));
    assert!(s.param_set("n", &n(5.0)).unwrap().errors.is_empty());
    assert!(s.param_set("step", &n(20.0)).unwrap().errors.is_empty());
    let error = s.param_delete("n").unwrap_err().to_string();
    assert!(error.contains(&format!("used by feature {}", r.pattern)), "{error}");
    // Update by id: the stored source, a new count.
    let u = s.sketch_pattern_update(sk, r.pattern, None, &linear(e("n"), e("step"), n(0.0))).unwrap();
    assert_eq!(u.pattern, r.pattern);
    assert!(u.created_instances.is_empty() && u.removed_instances.is_empty(), "an unchanged layout keeps its copies");
    let path = qymcad_engine_scratch_path("stage3-pattern-formula.qcad");
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    let mut loaded = Session::open(&path).unwrap().0;
    loaded.param_set("n", &n(4.0)).unwrap();
    loaded.param_set("step", &n(10.0)).unwrap();
    let count = |s: &Session| s.sketch_detail(sk).unwrap().entities.len();
    assert_eq!(count(&loaded), 4 * 6);
    let target = |key: &str| DimensionTarget::Feature { feature: r.pattern, key: key.into() };
    let d = loaded.dimension_set(&target("count"), Some(&n(5.0)), Some("copies")).unwrap();
    assert_eq!((d.dimension.name.as_str(), d.dimension.value), ("copies", Some(5.0)));
    assert_eq!(count(&loaded), 5 * 6);
    let d = loaded.dimension_set(&target("dx"), Some(&e("step")), None).unwrap();
    assert_eq!(d.dimension.expression.as_deref(), Some("step"));
    assert_eq!(loaded.named_dimensions()[0].target, Some(target("count")));
    std::fs::remove_file(path).unwrap();
}

fn qymcad_engine_scratch_path(name: &str) -> std::path::PathBuf {
    crate::scratch::path(name)
}

/// golden_sketch_pattern::refusals_keep_exact_archive: the old texts, nothing changed.
#[test]
fn pattern_refusals_change_nothing() {
    let mut s = Session::new_part().unwrap();
    s.param_set("g", &n(4.0)).unwrap();
    let (sk, source) = rect(&mut s, 0.0, 0.0, 2.0, 1.0);
    refused(&mut s, "count must be an integral count from 2 to 1000, got 1", |s| {
        s.sketch_pattern_create(sk, &source, &linear(n(1.0), n(5.0), n(0.0)))
    });
    refused(&mut s, "got 2.5", |s| s.sketch_pattern_create(sk, &source, &linear(n(2.5), n(5.0), n(0.0))));
    refused(&mut s, "got 1001", |s| s.sketch_pattern_create(sk, &source, &linear(n(1001.0), n(5.0), n(0.0))));
    let grid =
        SketchPatternKind::Linear { count: n(40.0), dx: n(5.0), dy: n(0.0), count2: Some(n(40.0)), dx2: Some(n(0.0)), dy2: Some(n(5.0)) };
    refused(&mut s, "1600 copies; a sketch pattern makes at most 1000", |s| s.sketch_pattern_create(sk, &source, &grid));
    for angle in [0.0, 361.0] {
        let kind = SketchPatternKind::Circular { count: n(3.0), centre: [n(0.0), n(0.0)], angle: n(angle) };
        refused(&mut s, "angle must be in (0, 360]", |s| s.sketch_pattern_create(sk, &source, &kind));
    }
    refused(&mut s, "is not available in QymCAD 0.2", |s| s.sketch_pattern_create(sk, &source, &linear(n(3.0), e("g"), n(1.0))));
    refused(&mut s, "entities must be non-empty", |s| s.sketch_pattern_create(sk, &[], &linear(n(3.0), n(5.0), n(0.0))));
    let r = s.sketch_pattern_create(sk, &source, &linear(n(3.0), n(5.0), n(0.0))).unwrap();
    refused(&mut s, "pattern update entities must equal the stored source", |s| {
        s.sketch_pattern_update(sk, r.pattern, Some(&source[..1]), &linear(n(4.0), n(5.0), n(0.0)))
    });
    let copy = r.created_instances[0];
    refused(&mut s, &format!("entity {copy} is an instance of sketch pattern {}; edit the pattern instead", r.pattern), |s| {
        s.sketch_pattern_create(sk, &[copy], &linear(n(3.0), n(5.0), n(0.0)))
    });
    refused(&mut s, "pattern 1 in sketch", |s| s.sketch_pattern_update(sk, 1, None, &linear(n(3.0), n(5.0), n(0.0))));
}

/// golden_dimensions_1::feature_driver_scope_formula_and_atomic_refusals, on a 10 x 6 extrusion.
#[test]
fn feature_dimension_value_formula_name_and_refusals() {
    let mut s = Session::new_part().unwrap();
    let (sk, _) = rect(&mut s, 0.0, 0.0, 10.0, 6.0);
    let body = extrude(&mut s, json!({"sketch": sk, "height": 2, "name": "stock"}));
    let height = DimensionTarget::Feature { feature: body, key: "height".into() };
    let d = s.dimension_set(&height, Some(&n(3.0)), Some("Depth")).unwrap();
    assert_eq!((d.dimension.name.as_str(), d.dimension.value, d.dimension.target.as_ref()), ("Depth", Some(3.0), Some(&height)));
    close(volume(&s), 180.0, "height 3");
    s.param_set("t", &n(4.0)).unwrap();
    s.dimension_set(&height, Some(&e("t+1")), None).unwrap();
    close(volume(&s), 300.0, "height t+1");
    s.param_set("Twice", &e("Depth*2")).unwrap();
    assert_eq!(s.params()[1].value, Some(10.0), "a named dimension is read by formulas");
    refused(&mut s, "no numeric dimension `unknown` on feature or sketch item", |s| {
        s.dimension_set(&DimensionTarget::Feature { feature: body, key: "unknown".into() }, Some(&n(4.0)), None)
    });
    refused(&mut s, "no numeric dimension `down`", |s| {
        s.dimension_set(&DimensionTarget::Feature { feature: body, key: "down".into() }, Some(&n(4.0)), None)
    });
    for label in ["__pattern_profile_0", "datum_dist_x"] {
        refused(&mut s, "label of the old server", |s| {
            s.dimension_set(&DimensionTarget::Feature { feature: body, key: label.into() }, Some(&n(4.0)), None)
        });
    }
    refused(&mut s, "collides with existing parameter `t`", |s| s.dimension_set(&height, None, Some("T")));
    refused(&mut s, "invalid dimension name", |s| s.dimension_set(&height, None, Some("1bad")));
    refused(&mut s, "needs value or name", |s| s.dimension_set(&height, None, None));
    refused(&mut s, "", |s| s.dimension_set(&height, Some(&e("missing_name")), None));
    // Undo takes back the last edit only: height t+1 again after a literal.
    s.dimension_set(&height, Some(&n(1.0)), None).unwrap();
    close(volume(&s), 60.0, "height 1");
    s.undo().unwrap();
    close(volume(&s), 300.0, "undo restores t+1");
    // Renaming keeps the one name; an empty name removes it only after its reader goes.
    s.param_delete("Twice").unwrap();
    s.dimension_set(&height, None, Some("Depth2")).unwrap();
    assert_eq!(s.named_dimensions().iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Depth2"]);
    s.dimension_set(&height, None, Some("")).unwrap();
    assert!(s.named_dimensions().is_empty());
}

/// golden_dimensions_1 two sides and a reversed prism: `down` stays signed on edits, with magnitude above 1e-9. A reversed height is QymCAD's signed
/// distance, the number formulas read (stage 3 review, finding 12: QymCAD 0.2 has no side flag on a one-sided prism;
/// the 0.1.1 oracle and the first port kept it a positive length).
#[test]
fn two_sides_and_reversed_heights() {
    let mut s = Session::new_part().unwrap();
    let (sk, _) = rect(&mut s, 0.0, 0.0, 10.0, 6.0);
    let body = extrude(&mut s, json!({"sketch": sk, "height": 7, "down": 3, "name": "two"}));
    let down = DimensionTarget::Feature { feature: body, key: "down".into() };
    for v in [0.0, 1e-10, -1e-10] {
        refused(&mut s, "|down| must be finite and greater than 1e-9", |s| s.dimension_set(&down, Some(&n(v)), None));
    }
    s.dimension_set(&down, Some(&n(5.0)), None).unwrap();
    close(volume(&s), 720.0, "7 + 5");
    let (sk2, _) = rect(&mut s, 30.0, 0.0, 10.0, 6.0);
    let rev = extrude(&mut s, json!({"sketch": sk2, "height": 2, "direction": "reverse", "op": "new_body"}));
    let height = DimensionTarget::Feature { feature: rev, key: "height".into() };
    let d = s.dimension_set(&height, Some(&n(-4.0)), None).unwrap();
    assert_eq!(d.dimension.value, Some(-4.0));
    let b = s.result_bodies().into_iter().find(|b| b.bbox[0] > 20.0).unwrap();
    assert_eq!((b.bbox[2], b.bbox[5]), (-4.0, 0.0), "the reversed prism grows against the normal");
    let d = s.dimension_set(&height, Some(&n(4.0)), None).unwrap();
    assert_eq!(d.dimension.value, Some(4.0));
    let b = s.result_bodies().into_iter().find(|b| b.bbox[0] > 20.0).unwrap();
    assert_eq!((b.bbox[2], b.bbox[5]), (0.0, 4.0), "a positive height grows along the normal");
}

/// golden_dimension_index: each pin of one point is a row of its own, now also nameable (0.2 keys a dimension by its
/// constraint, not by its points).
#[test]
fn sketch_rows_edit_and_name_each_pin() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &n(10.0), &n(5.0), &n(4.0), false).unwrap();
    let rows: Vec<_> = s.sketch_detail(sk).unwrap().constraints.into_iter().filter(|c| c.value.is_some()).collect();
    let pins: Vec<_> = rows.iter().filter(|c| [10.0, 5.0].contains(&c.value.unwrap().abs())).map(|c| c.index).collect();
    assert_eq!(pins.len(), 2, "{rows:?}");
    for (i, name) in pins.iter().zip(["cx", "cy"]) {
        s.dimension_set(&DimensionTarget::Sketch { sketch: sk, constraint: *i }, None, Some(name)).unwrap();
    }
    s.dimension_set(&DimensionTarget::Sketch { sketch: sk, constraint: pins[0] }, Some(&n(12.0)), None).unwrap();
    let centre = s.sketch_detail(sk).unwrap().points.into_iter().find(|p| (p.x - 12.0).abs() < 1e-9).expect("moved centre");
    close(centre.y, 5.0, "the other pin stays");
    let names: Vec<_> = s.named_dimensions().into_iter().map(|d| (d.name, d.value, d.dof)).collect();
    assert_eq!(names, [("cx".into(), Some(12.0), Some((0, 0))), ("cy".into(), Some(5.0), Some((0, 0)))]);
    let diameter = rows.iter().find(|c| c.value == Some(4.0)).unwrap().index;
    refused(&mut s, "diameter must be positive, got 0", |s| {
        s.dimension_set(&DimensionTarget::Sketch { sketch: sk, constraint: diameter }, Some(&n(0.0)), None)
    });
    refused(&mut s, "constraint 99 in sketch", |s| {
        s.dimension_set(&DimensionTarget::Sketch { sketch: sk, constraint: 99 }, Some(&n(1.0)), None)
    });
}

/// golden_datum_tilt and golden_dimensions_1 item sides: creation ranges, datum edits by key, polygon side counts.
#[test]
fn datum_and_item_dimensions() {
    let mut s = Session::new_part().unwrap();
    refused(&mut s, "datum dist must be finite within ±100000 mm, got 100001", |s| {
        s.plane_offset_tilt(&xy(), &n(100001.0), &n(0.0), &n(0.0), &n(0.0), None)
    });
    refused(&mut s, "datum tilt_x must be finite within ±360 degrees, got 361", |s| {
        s.plane_offset_tilt(&xy(), &n(0.0), &n(361.0), &n(0.0), &n(0.0), None)
    });
    let (plane, _) = s.plane_offset_tilt(&xy(), &n(7.0), &n(30.0), &n(0.0), &n(0.0), Some("lean")).unwrap();
    let tilt = DimensionTarget::Feature { feature: plane, key: "tilt_x".into() };
    let d = s.dimension_set(&tilt, Some(&n(45.0)), Some("lean_x")).unwrap();
    assert_eq!((d.dimension.value, d.dimension.target), (Some(45.0), Some(tilt.clone())));
    refused(&mut s, "datum turn must be finite within ±360 degrees, got -361", |s| {
        s.dimension_set(&DimensionTarget::Feature { feature: plane, key: "turn".into() }, Some(&n(-361.0)), None)
    });
    refused(&mut s, "datum dist must be finite within ±100000 mm", |s| {
        s.dimension_set(&DimensionTarget::Feature { feature: plane, key: "dist".into() }, Some(&n(100001.0)), None)
    });

    let sk = s.sketch_create(&xy(), None).unwrap();
    let spec: PolygonSpec = serde_json::from_value(json!({"cx": 0, "cy": 0, "r": 2, "sides": 6})).unwrap();
    s.sketch_polygon_sides(sk, &spec, &n(6.0)).unwrap();
    let detail = s.sketch_detail(sk).unwrap();
    let circle = detail.entities.iter().find(|e| e.kind == "circle").expect("construction circle");
    let centre = s.dimension_feature_resolve(&circle.points[0].to_string()).unwrap();
    let sides = DimensionTarget::Feature { feature: centre, key: "sides".into() };
    for v in [2.5, 2.0, 65.0] {
        refused(&mut s, "a polygon needs an integral side count in 3..=64", |s| s.dimension_set(&sides, Some(&n(v)), None));
    }
    s.dimension_set(&sides, Some(&n(8.0)), None).unwrap();
    assert_eq!(s.sketch_detail(sk).unwrap().entities.len(), 9, "eight sides and the circle");
    s.undo().unwrap();
    assert_eq!(s.sketch_detail(sk).unwrap().entities.len(), 7, "undo: six sides and the circle");
}
