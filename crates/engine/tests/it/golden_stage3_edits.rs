//! Stage 3 part A: sketch edits on native ops, with the 0.1.1 oracles of golden_offset_2, golden_corner_2,
//! golden_sketch_construction, golden_mirror_point_2, golden_sketch_transform and golden_sketch_point where 0.2 keeps
//! them. Every op: success read back from the session, refusal with nothing changed, undo.

use qymcad_engine::*;
use serde_json::json;
use std::f64::consts::PI;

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
fn state(s: &Session, sketch: Id) -> String {
    format!("{:?} {:?}", s.sketch_detail(sketch).unwrap(), s.result_bodies())
}
fn extrude(s: &mut Session, sketch: Id, height: f64) -> f64 {
    let args: Extrude = serde_json::from_value(json!({"sketch": sketch, "height": height})).unwrap();
    let (_, report) = s.extrude(&args).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    s.result_bodies().iter().map(|b| b.volume.unwrap()).sum()
}
fn volume(s: &Session) -> f64 {
    s.result_bodies().iter().map(|b| b.volume.unwrap()).sum()
}
/// Refused, and the sketch, the bodies and the undo history are as they were.
fn refused<T: std::fmt::Debug>(s: &mut Session, sketch: Id, words: &str, op: impl FnOnce(&mut Session) -> Result<T>) {
    let before = state(s, sketch);
    let error = op(s).unwrap_err().to_string();
    assert!(error.contains(words), "{words}: {error}");
    assert_eq!(state(s, sketch), before, "refusal changed the document: {error}");
}

/// golden_offset_2: annulus ring(R, Gap) * 3 follows the formula; the 0.2 dimension kind is `edge_distance`, not the
/// old `curve_distance` (the 0.1.1 server rewrote the native EdgeDistance, F-076): that assertion is not ported.
#[test]
fn offset_circle_keeps_its_formula_and_the_old_annulus() {
    let ring = |r: f64, d: f64| PI * ((r + d).powi(2) - r * r) * 3.0;
    let mut s = Session::new_part().unwrap();
    s.param_set("Gap", &n(2.0)).unwrap();
    s.param_set("R", &n(10.0)).unwrap();
    let sk = s.sketch_create(&xy(), Some("Offset")).unwrap();
    let id = s.sketch_circle(sk, &n(0.0), &n(0.0), &e("2*R"), false).unwrap();
    let spec = |d: Num, name: Option<&str>| SketchOffsetSpec {
        curves: SketchCurveSel::Ids(vec![id]),
        distance: d,
        toward: [n(15.0), n(0.0)],
        dimension_name: name.map(str::to_string),
    };
    refused(&mut s, sk, "distance", |s| s.sketch_offset(sk, &spec(n(0.0), None)));
    let a = s.sketch_offset(sk, &spec(e("Gap"), Some("OffsetSize"))).unwrap();
    assert_eq!(a.created_entities.len(), 1);
    assert_eq!(a.dof, (0, 0));
    let d = s.sketch_detail(sk).unwrap();
    assert_eq!(d.constraints[a.dimensions[0]].expr.as_deref(), Some("Gap"));
    close(extrude(&mut s, sk, 3.0), ring(10.0, 2.0), "circle offset annulus");
    close(s.param_set("Gap", &n(3.0)).unwrap().bodies[0].volume.unwrap(), ring(10.0, 3.0), "offset parameter");
    close(s.param_set("R", &n(12.0)).unwrap().bodies[0].volume.unwrap(), ring(12.0, 3.0), "source radius");
    for _ in 0..3 {
        s.undo().unwrap();
    }
    let before = s.sketch_detail(sk).unwrap();
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "sketch_edit");
    assert_ne!(format!("{before:?}"), format!("{:?}", s.sketch_detail(sk).unwrap()));
    assert_eq!(s.sketch_detail(sk).unwrap().entities.len(), 1);
}

/// golden_corner_2: the six size modes on the 30x20 rectangle corner, (600 - removed) * 2, and their formulas.
#[test]
fn corner_modes_keep_the_old_areas_and_follow_their_formulas() {
    let removed = |mode: usize, k: f64, other: f64, angle: f64| match mode {
        0 => k * k * (1.0 - PI / 4.0),
        1 => k * k / 2.0 * (1.0 - PI / 4.0),
        2 => (2.0 * k / PI).powi(2) * (1.0 - PI / 4.0),
        3 => k * k / 4.0,
        4 => k * other / 2.0,
        _ => k * k * f64::to_radians(angle).tan() / 2.0,
    };
    let modes = [
        CornerSize::Radius { value: e("K") },
        CornerSize::Chord { value: e("K") },
        CornerSize::ArcLength { value: e("K") },
        CornerSize::Symmetric { value: e("K") },
        CornerSize::TwoDist { first: e("K"), second: e("Other") },
        CornerSize::DistAngle { first: e("K"), second: e("Angle") },
    ];
    for (mode, size) in modes.into_iter().enumerate() {
        let mut s = Session::new_part().unwrap();
        s.param_set("K", &n(4.0)).unwrap();
        s.param_set("Other", &n(6.0)).unwrap();
        s.param_set("Angle", &n(30.0)).unwrap();
        let sk = s.sketch_create(&xy(), None).unwrap();
        let corners = [[0.0, 0.0], [30.0, 0.0], [30.0, 20.0], [0.0, 20.0]].map(|[x, y]| Xy(n(x), n(y))).to_vec();
        let lines = s.sketch_polyline(sk, &PolylineSpec { points: corners, closed: true, construction: false, dimensioned: true }).unwrap();
        let (curves, point) = ([lines.entities[0], lines.entities[3]], lines.points[0]);
        extrude(&mut s, sk, 2.0);
        let spec = |size: CornerSize, curves: [Id; 2]| CornerSpec { curves: curves.map(EntityRef::Id), point: PointSel::Id(point), size };
        refused(&mut s, sk, "two different curves", |s| s.sketch_corner(sk, &spec(size.clone(), [curves[0], curves[0]])));
        refused(&mut s, sk, "greater than 1e-9", |s| s.sketch_corner(sk, &spec(CornerSize::Radius { value: n(0.0) }, curves)));
        let done = s.sketch_edit(sk, |s| s.sketch_corner(sk, &spec(size.clone(), curves))).unwrap().0;
        assert_eq!(done.dof, (0, 0), "mode {mode}");
        assert!(done.free_points.is_empty(), "mode {mode}");
        assert_eq!(done.created_entities.len(), 1, "mode {mode}");
        let rows = s.sketch_detail(sk).unwrap().constraints;
        let exprs: Vec<_> = done.dimensions.iter().map(|i| rows[*i].expr.clone().unwrap_or_default()).collect();
        let want = match mode {
            4 => vec!["K", "Other"],
            5 => vec!["K", "Angle"],
            _ => vec!["K"],
        };
        assert_eq!(exprs, want, "mode {mode}");
        close(volume(&s), (600.0 - removed(mode, 4.0, 6.0, 30.0)) * 2.0, &format!("mode {mode}"));
        close(s.param_set("K", &n(5.0)).unwrap().bodies[0].volume.unwrap(), (600.0 - removed(mode, 5.0, 6.0, 30.0)) * 2.0, "K edit");
        s.undo().unwrap();
        // Outside the MCP registry, `Session::sketch_edit` labels its group `sketch_add` (stage 2).
        s.undo().unwrap();
        close(volume(&s), 1200.0, "corner undone");
    }
}

/// golden_sketch_construction: the toggle rule, its refusals, the hole that becomes construction, undo.
#[test]
fn construction_toggles_one_state_and_follows_the_hole() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let spec = RectSpec { cx: n(0.0), cy: n(0.0), w: n(20.0), h: n(10.0), turn: n(0.0), anchor: RectAnchor::Centre, construction: false };
    s.sketch_rectangle(sk, &spec).unwrap();
    let hole = s.sketch_circle(sk, &n(0.0), &n(0.0), &n(4.0), false).unwrap();
    close(extrude(&mut s, sk, 5.0), 1000.0 - PI * 20.0, "plate with hole");
    refused(&mut s, sk, "non-empty", |s| s.sketch_construction(sk, &[], true));
    refused(&mut s, sk, "would become construction", |s| s.sketch_construction(sk, &[hole], false));
    refused(&mut s, sk, "is not a curve of this sketch", |s| s.sketch_construction(sk, &[999_999], true));
    let done = s.sketch_edit(sk, |s| s.sketch_construction(sk, &[hole], true)).unwrap().0;
    assert_eq!(done.entities, vec![ConstructionState { id: hole, construction: true }]);
    assert_eq!(done.edit.changed_entities, vec![hole]);
    close(volume(&s), 1000.0, "the hole is construction");
    refused(&mut s, sk, "would become ordinary", |s| s.sketch_construction(sk, &[hole], true));
    s.undo().unwrap();
    close(volume(&s), 1000.0 - PI * 20.0, "undone");
}

/// golden_mirror_point_2: a copy through the origin stands at the negated points and stays tied (dof 0).
#[test]
fn mirror_point_copies_through_the_centre_and_stays_tied() {
    let mut s = Session::new_part().unwrap();
    s.param_set("L", &n(10.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let line = s.sketch_line(sk, &serde_json::from_value(json!({"x1": 2, "y1": 1, "x2": "L", "y2": 1})).unwrap()).unwrap();
    let curves = SketchCurveSel::Ids(line.entities.clone());
    refused(&mut s, sk, "point 999999", |s| {
        s.sketch_mirror_point(sk, &MirrorPointSpec { curves: curves.clone(), about: PointSel::Id(999_999) })
    });
    let done = s.sketch_mirror_point(sk, &MirrorPointSpec { curves, about: PointSel::Origin(OriginRef::Origin) }).unwrap();
    assert_eq!(done.created_entities.len(), 1);
    assert_eq!(done.dof, (0, 0));
    let d = s.sketch_detail(sk).unwrap();
    let copy = d.entities.iter().find(|c| c.id == done.created_entities[0]).unwrap();
    let at: Vec<_> = copy.points.iter().map(|p| d.points.iter().find(|q| q.id == *p).map(|q| (q.x, q.y)).unwrap()).collect();
    let near = |x: f64, y: f64| at.iter().any(|(a, b)| (a - x).abs() < 1e-9 && (b - y).abs() < 1e-9);
    assert!(near(-2.0, -1.0) && near(-10.0, -1.0), "{at:?}");
    s.param_set("L", &n(14.0)).unwrap();
    let d = s.sketch_detail(sk).unwrap();
    assert!(d.points.iter().any(|p| (p.x + 14.0).abs() < 1e-9 && (p.y + 1.0).abs() < 1e-9), "the copy follows L");
    s.undo().unwrap();
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "sketch_edit");
    assert_eq!(s.sketch_detail(sk).unwrap().entities.len(), 1);
}

/// golden_sketch_transform: a one-shot move of a free line, its refusal on unknown curves, undo.
#[test]
fn transform_moves_once_and_refuses_atomically() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let line = s
        .sketch_line(sk, &serde_json::from_value(json!({"x1": 1, "y1": 2, "x2": 3, "y2": 2, "dimensioned": false})).unwrap())
        .unwrap()
        .entities;
    refused(&mut s, sk, "entities must name curves", |s| {
        s.sketch_transform_move(sk, &TransformSpec { entities: vec![999_999], dx: n(1.0), dy: n(0.0) })
    });
    let done = s.sketch_transform_move(sk, &TransformSpec { entities: line.clone(), dx: n(2.0), dy: n(3.0) }).unwrap();
    assert_eq!(done.changed_entities, line);
    let d = s.sketch_detail(sk).unwrap();
    assert!(d.points.iter().any(|p| (p.x - 3.0).abs() < 1e-9 && (p.y - 5.0).abs() < 1e-9), "moved start");
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "sketch_edit");
    assert!(s.sketch_detail(sk).unwrap().points.iter().any(|p| (p.x - 1.0).abs() < 1e-9 && (p.y - 2.0).abs() < 1e-9));
}

/// golden_sketch_point and sketch_remove: only isolated non-system points; entities and texts by id; undo.
#[test]
fn remove_point_and_entity_keep_the_old_refusals() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let marker = s.sketch_point(sk, &n(20.0), &n(20.0), true).unwrap().point;
    let line = s.sketch_line(sk, &serde_json::from_value(json!({"x1": 0, "y1": 0, "x2": 5, "y2": 0})).unwrap()).unwrap();
    let end = line.points[1];
    let origin = s.sketch_detail(sk).unwrap().points.iter().find(|p| p.role == Some("origin")).unwrap().id;
    refused(&mut s, sk, &format!("belongs to entity {}", line.entities[0]), |s| s.sketch_remove_point(sk, end));
    refused(&mut s, sk, "anchors the sketch's origin/axes", |s| s.sketch_remove_point(sk, origin));
    refused(&mut s, sk, "point 99999999 in sketch", |s| s.sketch_remove_point(sk, 99_999_999));
    refused(&mut s, sk, "entity 99999999 in sketch", |s| s.sketch_remove_entity(sk, 99_999_999));
    let before = s.sketch_detail(sk).unwrap();
    s.sketch_remove_point(sk, marker).unwrap();
    let d = s.sketch_detail(sk).unwrap();
    assert!(!d.points.iter().any(|p| p.id == marker));
    assert_eq!(d.entities, before.entities);
    s.sketch_remove_entity(sk, line.entities[0]).unwrap();
    let d = s.sketch_detail(sk).unwrap();
    assert!(d.entities.is_empty());
    assert!(!d.points.iter().any(|p| line.points.contains(&p.id)), "the line's own points go with it");
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "sketch_remove");
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "sketch_remove");
    assert_eq!(format!("{:?}", s.sketch_detail(sk).unwrap()), format!("{before:?}"));
}
