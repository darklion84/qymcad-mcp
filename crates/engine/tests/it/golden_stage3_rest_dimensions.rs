//! Stage 3, the rest: `dimension_set` on sketch rows, features and sketch items (golden_dimension_index: triangle,
//! formulas, undo, a row reading another's name; golden_dimensions_1: named drivers, the refusal list, ellipse items,
//! sketch and corner sizes). The app (GUI) edits of the old tests are made through the engine on the saved and reopened
//! document. Divergences are asserted as QymCAD 0.2 does them, each with a `0.1.1: …; QymCAD 0.2: …` comment.

use qymcad_engine::*;
use serde_json::json;
use std::collections::HashSet;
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
fn close(actual: f64, expected: f64, what: &str) {
    assert!((actual - expected).abs() <= 1e-6 * expected.abs().max(1.0), "{what}: {actual} vs {expected}");
}
/// The document as the tools read it: timeline, sketches in detail, bodies (volumes aside), diagnostics, parameters
/// and names.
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
fn extrude(s: &mut Session, args: serde_json::Value) -> Id {
    let args: Extrude = serde_json::from_value(args).unwrap();
    let (id, report) = s.extrude(&args).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    id
}
fn volume(rebuild: &Rebuild) -> f64 {
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    rebuild.bodies[0].volume.unwrap()
}
fn save(s: &mut Session, name: &str) -> std::path::PathBuf {
    let path = crate::scratch::path(name);
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    path
}
fn open(path: &std::path::Path) -> (Session, Rebuild) {
    let (s, report) = Session::open(path).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    (s, report)
}
fn named(s: &Session, name: &str) -> DimensionTarget {
    s.named_dimensions().into_iter().find(|d| d.name == name).unwrap().target.unwrap()
}
fn row(sketch: Id, constraint: usize) -> DimensionTarget {
    DimensionTarget::Sketch { sketch, constraint }
}
/// The rows with a value, in the sketch's order.
fn value_rows(s: &Session, sketch: Id) -> Vec<ConstraintInfo> {
    s.sketch_detail(sketch).unwrap().constraints.into_iter().filter(|c| c.value.is_some()).collect()
}
fn rounded_points(s: &Session, sketch: Id) -> HashSet<(i64, i64)> {
    s.sketch_detail(sketch).unwrap().points.iter().map(|p| ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64)).collect()
}
/// golden_dimension_index `circle`: centre (3, 4), diameter 2.
fn circle() -> (Session, Id) {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &n(3.0), &n(4.0), &n(2.0), false).unwrap();
    (s, sk)
}
/// The centre's x and y rows (the old "ambiguous" pair).
fn centre_rows(s: &Session, sketch: Id) -> Vec<usize> {
    value_rows(s, sketch).into_iter().filter(|c| c.kind != "diameter").map(|c| c.index).collect()
}
/// golden_dimension_index `triangle`: (3,4), (13,4), (13,14) extruded 2, 100.
fn triangle() -> (Session, Id) {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let spec: PolylineSpec = serde_json::from_value(json!({"points": [[3, 4], [13, 4], [13, 14]], "closed": true})).unwrap();
    s.sketch_polyline(sk, &spec).unwrap();
    extrude(&mut s, json!({"sketch": sk, "height": 2}));
    close(s.result_bodies()[0].volume.unwrap(), 100.0, "triangle 50 x 2");
    (s, sk)
}
/// golden_dimensions_1 `stock`: the centred 10 x 6 rectangle extruded 2 ("Prism"), its width row and the feature.
fn stock() -> (Session, Id, DimensionTarget, Id) {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), Some("Profile")).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"w": 10, "h": 6})).unwrap()).unwrap();
    let width = value_rows(&s, sk).into_iter().find(|c| c.value == Some(10.0)).unwrap().index;
    let feature = extrude(&mut s, json!({"sketch": sk, "height": 2, "op": "new_body", "name": "Prism"}));
    (s, sk, row(sk, width), feature)
}

/// golden_dimension_index::f2_triangle_second_vertex_y_edit_changes_volume_to_70: exactly one of the six rows moves
/// (13,4) to (13,7); 35 x 2 = 70, also after save and open.
#[test]
fn triangle_second_vertex_y_edit_changes_volume_to_70() {
    let (s0, sk) = triangle();
    let rows = value_rows(&s0, sk);
    assert!(rows.len() >= 6, "three vertices with x/y pins: {rows:?}");
    let target: HashSet<(i64, i64)> = [(3, 4), (13, 7), (13, 14)].into_iter().map(|(x, y)| (x * 1_000_000, y * 1_000_000)).collect();
    let mut hits = 0;
    for c in &rows {
        let (mut s, _) = triangle();
        let edit = s.dimension_set(&row(sk, c.index), Some(&n(7.0)), None).unwrap();
        assert!(edit.rebuild.errors.is_empty());
        if target.is_subset(&rounded_points(&s, sk)) {
            hits += 1;
            close(volume(&edit.rebuild), 70.0, "triangle 35 x 2");
            let (_, report) = open(&save(&mut s, "f2-triangle.qcad"));
            close(volume(&report), 70.0, "reopened");
        }
    }
    assert_eq!(hits, 1, "exactly one row is the second vertex's y");
}

/// golden_dimension_index::f2_formula_on_an_ambiguous_row_follows_its_parameter.
#[test]
fn a_formula_on_a_centre_row_follows_its_parameter() {
    let (s0, sk) = circle();
    let rows = centre_rows(&s0, sk);
    assert_eq!(rows.len(), 2);
    for ci in rows {
        let (mut s, _) = circle();
        s.param_set("yy", &n(7.0)).unwrap();
        let edit = s.dimension_set(&row(sk, ci), Some(&e("yy")), None).unwrap();
        assert_eq!(edit.dimension.expression.as_deref(), Some("yy"));
        assert_eq!(edit.dimension.value, Some(7.0));
        s.param_set("yy", &n(9.0)).unwrap();
        let c = s.sketch_detail(sk).unwrap().constraints.into_iter().find(|c| c.index == ci).unwrap();
        assert_eq!((c.value, c.expr.as_deref()), (Some(9.0), Some("yy")), "row {ci} follows yy");
    }
}

/// golden_dimension_index::f2_undo_restores_the_old_row_and_solid_in_one_step.
#[test]
fn undo_restores_the_old_row_and_solid_in_one_step() {
    let (mut s, sk) = triangle();
    let before = state(&s);
    let ci = value_rows(&s, sk)[3].index;
    let snapshot = s.begin_tool_edit().unwrap();
    s.dimension_set(&row(sk, ci), Some(&n(7.0)), None).unwrap();
    s.finish_tool_edit(snapshot, true).unwrap();
    s.undo().unwrap();
    assert_eq!(state(&s), before);
    close(s.result_bodies()[0].volume.unwrap(), 100.0, "old solid");
}

/// golden_dimension_index::f2_second_row_may_read_the_name_of_the_first_row: the y row reads `first_axis + 2` = 5; the
/// named row cannot read itself. (0.1.1 named the row by writing the file; here `dimension_set` names it.)
#[test]
fn a_second_row_may_read_the_name_of_the_first_row() {
    let (mut s, sk) = circle();
    let rows = centre_rows(&s, sk);
    let (first, second) = (rows[0], rows[1]);
    s.dimension_set(&row(sk, first), None, Some("first_axis")).unwrap();
    let mut s = open(&save(&mut s, "f2-first-row-name.qcad")).0;
    let first_value = value_rows(&s, sk).into_iter().find(|c| c.index == first).unwrap().value.unwrap();
    let edit = s.dimension_set(&row(sk, second), Some(&e("first_axis+2")), None).unwrap();
    assert_eq!(edit.dimension.value, Some(first_value + 2.0));
    assert_eq!(edit.dimension.name, "");
    assert_eq!(edit.dimension.expression.as_deref(), Some("first_axis+2"));
    assert_eq!(value_rows(&s, sk).into_iter().find(|c| c.index == first).unwrap().value, Some(first_value));
    // 0.1.1: "LeansOnItself"; QymCAD 0.2 words the same cycle as "comes back to itself".
    refused(&mut s, "The formula comes back to itself: first_axis -> first_axis", |s| {
        s.dimension_set(&row(sk, first), Some(&e("first_axis+2")), None)
    });
}

/// golden_dimensions_1::named_sketch_driver_literal_formula_save_and_app_setdriver: 12 x 6 x 2; Base*2 at Base 9 is
/// 18 x 6 x 2; saved names and dof; the app edits through the engine: Base 10, Width 22, Width Base*3.
#[test]
fn named_sketch_driver_literal_formula_save_and_open() {
    let (mut s, sk, target, _) = stock();
    let edit = s.dimension_set(&target, Some(&n(12.0)), Some("Width")).unwrap();
    assert_eq!(edit.dimension.name, "Width");
    assert_eq!(edit.dimension.dof, Some((0, 0)));
    close(volume(&edit.rebuild), 12.0 * 6.0 * 2.0, "literal driver rebuild");
    s.param_set("Base", &n(8.0)).unwrap();
    s.dimension_set(&target, Some(&e("Base*2")), None).unwrap();
    assert_eq!(s.info().named_dimensions[0].expression.as_deref(), Some("Base*2"));
    close(volume(&s.param_set("Base", &n(9.0)).unwrap()), 18.0 * 6.0 * 2.0, "parameter reaches named formula");
    let path = save(&mut s, "named-sketch-driver.qcad");
    let (loaded, report) = open(&path);
    assert_eq!(loaded.info().named_dimensions, s.info().named_dimensions);
    close(volume(&report), 18.0 * 6.0 * 2.0, "saved named sketch geometry");
    assert_eq!(loaded.sketch_detail(sk).unwrap().summary.dof, (0, 0));
    close(volume(&open(&path).0.param_set("Base", &n(10.0)).unwrap()), 20.0 * 6.0 * 2.0, "parameter edit");
    for (value, width) in [(n(22.0), 22.0), (e("Base*3"), 27.0)] {
        let mut edited = open(&path).0;
        let edit = edited.dimension_set(&named(&edited, "Width"), Some(&value), None).unwrap();
        close(volume(&edit.rebuild), width * 6.0 * 2.0, "named driver edit");
    }
}

/// golden_dimensions_1::feature_driver_scope_formula_and_atomic_refusals: Depth = Width/4 = 2.5, 150; Width 12, 216;
/// fifteen refusals change nothing; saved names; Depth Width/3 through the engine, 288; an empty name clears.
#[test]
fn feature_driver_scope_formula_and_atomic_refusals() {
    let (mut s, sk, width, feature) = stock();
    s.param_set("Base", &n(4.0)).unwrap();
    s.dimension_set(&width, None, Some("Width")).unwrap();
    let depth = DimensionTarget::Feature { feature, key: "height".into() };
    let edit = s.dimension_set(&depth, Some(&e("Width/4")), Some("Depth")).unwrap();
    assert_eq!(edit.dimension.value, Some(2.5));
    close(volume(&edit.rebuild), 10.0 * 6.0 * 2.5, "named feature dimension");
    let edit = s.dimension_set(&width, Some(&n(12.0)), None).unwrap();
    close(volume(&edit.rebuild), 12.0 * 6.0 * 3.0, "named feature follows sketch driver");
    let bodies = format!("{:?}", s.result_bodies());
    let cases: [(&DimensionTarget, Option<Num>, Option<&str>, &str); 15] = [
        (&width, Some(e("Depth*2")), None, "comes back to itself"),
        (&depth, Some(e("missing+1")), None, "unknown name: missing"),
        (&depth, None, Some("width"), "collides with existing named dimension `Width`"),
        (&depth, None, Some("Width"), "collides with existing named dimension `Width`"),
        (&depth, None, Some("Base"), "collides with existing parameter `Base`"),
        (&depth, None, Some("base"), "collides with existing parameter `Base`"),
        (&depth, Some(e("Depth+1")), None, "comes back to itself"),
        (&depth, Some(e("width+1")), None, "unknown name: width"),
        (&depth, None, Some("pi"), "invalid dimension name `pi`"),
        (&depth, None, Some("2Bad"), "invalid dimension name `2Bad`"),
        (&depth, Some(Num::Value(f64::INFINITY)), None, "not finite"),
        (&depth, Some(e("1e400")), None, "is not a number"),
        (&depth, Some(e("1/0")), None, "division by zero"),
        (&depth, Some(n(0.0)), Some("InvalidDepth"), "zero is no value here"),
        (&width, Some(n(-4.0)), None, "must be greater than zero"),
    ];
    for (target, value, name, words) in cases {
        refused(&mut s, words, |s| s.dimension_set(target, value.as_ref(), name));
        assert_eq!(format!("{:?}", s.result_bodies()), bodies, "failed edit preserves live bodies");
    }
    refused(&mut s, "no numeric dimension `unknown`", |s| {
        s.dimension_set(&DimensionTarget::Feature { feature, key: "unknown".into() }, Some(&n(1.0)), None)
    });
    refused(&mut s, "sketch 0", |s| s.dimension_set(&row(0, 0), Some(&n(1.0)), None));
    refused(&mut s, &format!("constraint {} in sketch", usize::MAX), |s| s.dimension_set(&row(sk, usize::MAX), Some(&n(1.0)), None));
    let geometric = s.sketch_detail(sk).unwrap().constraints.into_iter().find(|c| c.value.is_none()).unwrap().index;
    refused(&mut s, "is not a dimensional constraint", |s| s.dimension_set(&row(sk, geometric), Some(&n(1.0)), None));
    refused(&mut s, "needs value or name", |s| s.dimension_set(&depth, None, None));
    let path = save(&mut s, "named-feature-driver.qcad");
    let (loaded, report) = open(&path);
    assert_eq!(loaded.info().named_dimensions, s.info().named_dimensions);
    close(volume(&report), 12.0 * 6.0 * 3.0, "saved named feature geometry");
    let mut edited = open(&path).0;
    let edit = edited.dimension_set(&named(&edited, "Depth"), Some(&e("Width/3")), None).unwrap();
    close(volume(&edit.rebuild), 12.0 * 6.0 * 4.0, "feature formula driver edit");
    s.dimension_set(&depth, None, Some("")).unwrap();
    assert_eq!(s.info().named_dimensions.len(), 1, "empty name clears it");
}

/// golden_dimensions_1::free_ellipse_item_formula_follows_globals_but_app_named_item_driver_keeps_old_body.
#[test]
fn a_free_ellipse_has_no_item_driver() {
    let mut s = Session::new_part().unwrap();
    s.param_set("R", &n(5.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let spec = json!({"rx": 5, "ry": 3, "turn": 30, "dimensioned": false});
    let ellipse = s.sketch_ellipse(sk, &serde_json::from_value(spec).unwrap()).unwrap();
    let target = DimensionTarget::Feature { feature: ellipse.points[0], key: "w".into() };
    // 0.1.1: `w` is an item driver of the free ellipse (a name refused, R*2 followed R, 16 rebuilt the owner, pi 8 3 2);
    // QymCAD 0.2 keeps no item driver on an undimensioned ellipse: every edit is refused, nothing changed.
    let words = format!("no numeric dimension `w` on feature or sketch item {}", ellipse.points[0]);
    refused(&mut s, &words, |s| s.dimension_set(&target, Some(&e("R*2")), Some("AxisW")));
    refused(&mut s, &words, |s| s.dimension_set(&target, Some(&e("R*2")), None));
    extrude(&mut s, json!({"sketch": sk, "height": 2, "op": "new_body"}));
    close(volume(&s.param_set("R", &n(6.0)).unwrap()), PI * 5.0 * 3.0 * 2.0, "R reaches nothing");
    refused(&mut s, &words, |s| s.dimension_set(&target, Some(&n(16.0)), None));
}

/// golden_dimensions_1::fully_dimensioned_ellipse_refuses_an_item_edit_that_solver_would_discard.
#[test]
fn a_fully_dimensioned_ellipse_takes_its_item_edits() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let ellipse = s.sketch_ellipse(sk, &serde_json::from_value(json!({"rx": 8, "ry": 4, "turn": 30})).unwrap()).unwrap();
    let curve = s.sketch_detail(sk).unwrap().entities.into_iter().find(|c| c.kind == "ellipse").unwrap();
    let feature = ellipse.points[0];
    // 0.1.1: each edit refused ("driving constraints"); QymCAD 0.2 edits the item and its sketch dimensions follow:
    // width 20 and height 12 (the full axes), turn 60.
    for (key, value) in [("w", 20.0), ("h", 12.0), ("turn", 60.0)] {
        let edit = s.dimension_set(&DimensionTarget::Feature { feature, key: key.into() }, Some(&n(value)), None).unwrap();
        assert_eq!((edit.dimension.value, edit.dimension.dof), (Some(value), Some((0, 0))), "{key}");
    }
    let detail = s.sketch_detail(sk).unwrap();
    let at = |id: Id| detail.points.iter().find(|p| p.id == id).map(|p| (p.x, p.y)).unwrap();
    let [centre, major, minor] = [0, 1, 2].map(|i| at(curve.points[i]));
    close((major.0 - centre.0).hypot(major.1 - centre.1), 10.0, "major semi-axis");
    close((minor.0 - centre.0).hypot(minor.1 - centre.1), 6.0, "minor semi-axis");
    close((major.1 - centre.1).atan2(major.0 - centre.0).to_degrees(), 60.0, "turn");
}

/// golden_dimensions_1::a_non_positive_sketch_diameter_is_refused_by_name: -1 and 0.
#[test]
fn a_non_positive_sketch_diameter_is_refused_by_name() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &n(0.0), &n(0.0), &n(4.0), false).unwrap();
    let ci = value_rows(&s, sk).into_iter().find(|c| c.kind == "diameter").unwrap().index;
    for value in [-1.0, 0.0] {
        refused(&mut s, "diameter must be positive", |s| s.dimension_set(&row(sk, ci), Some(&n(value)), None));
    }
}

/// golden_dimensions_1::every_named_size_refusal_has_its_case, its sketch half (the chamfer half needs `chamfer`):
/// a corner radius and arc length of -1 are refused by name, nothing changed.
#[test]
fn corner_size_refusals_name_their_size() {
    for (size, word) in [(CornerSize::Radius { value: n(2.0) }, "radius"), (CornerSize::ArcLength { value: n(3.0) }, "arc length")] {
        let mut s = Session::new_part().unwrap();
        let sk = s.sketch_create(&xy(), None).unwrap();
        let sides = s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx": 15, "cy": 10, "w": 30, "h": 20})).unwrap()).unwrap();
        let point = s.sketch_detail(sk).unwrap().entities.iter().find(|c| c.id == sides[0]).unwrap().points[0];
        let spec = CornerSpec { curves: [EntityRef::Id(sides[0]), EntityRef::Id(sides[3])], point: PointSel::Id(point), size };
        let cut = s.sketch_corner(sk, &spec).unwrap();
        let before = state(&s);
        let error = s.dimension_set(&row(sk, cut.dimensions[0]), Some(&n(-1.0)), None).unwrap_err();
        assert_eq!(error.to_string(), format!("invalid request: {word} must be positive, got -1"));
        assert_eq!(state(&s), before);
    }
}
