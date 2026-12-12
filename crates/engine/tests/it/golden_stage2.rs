//! Numeric oracles from the 0.1.1 plate, sketch, fillet and two-sided extrusion suites.

use qymcad_engine::*;
use serde_json::json;
use std::f64::consts::PI;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!((actual - expected).abs() <= tolerance, "{actual} vs {expected} (±{tolerance})");
}

fn rectangle(s: &mut Session, plane: PlaneRef, width: Num, height: Num) -> Id {
    let sketch = s.sketch_create(&plane, None).unwrap();
    let spec =
        RectSpec { cx: 0.0.into(), cy: 0.0.into(), w: width, h: height, turn: 0.0.into(), anchor: RectAnchor::Centre, construction: false };
    assert_eq!(s.sketch_rectangle(sketch, &spec).unwrap().len(), 4);
    sketch
}

fn prism(s: &mut Session, args: serde_json::Value) -> Id {
    let args: Extrude = serde_json::from_value(args).unwrap();
    let (body, report) = s.extrude(&args).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.bodies, s.result_bodies());
    body
}

fn volume(s: &Session) -> f64 {
    let bodies = s.result_bodies();
    assert_eq!(bodies.len(), 1);
    bodies[0].volume.unwrap()
}

fn plane() -> PlaneRef {
    PlaneRef::Base(BaseName::XY)
}

fn stock(w: f64, d: f64, h: f64) -> (Session, Id) {
    let mut s = Session::new_part().unwrap();
    let sketch = rectangle(&mut s, plane(), w.into(), d.into());
    let body = prism(&mut s, json!({"sketch":sketch, "height":h}));
    (s, body)
}

#[test]
fn plate_volume_bbox_and_top_pocket_follow_the_driver() {
    // legacy golden_plate::plate_volume_and_bbox and its parameter rebuild.
    let mut s = Session::new_part().unwrap();
    for (name, value) in
        [("w", 60.0), ("l", 40.0), ("t", 6.0), ("d", 4.5), ("hx", 22.0), ("hy", 12.0), ("pw", 30.0), ("pl", 16.0), ("pd", 3.0)]
    {
        s.param_set(name, &value.into()).unwrap();
    }
    let sketch = rectangle(&mut s, plane(), "w".into(), "l".into());
    for (x, y) in [("hx", "hy"), ("-hx", "hy"), ("-hx", "-hy"), ("hx", "-hy")] {
        s.sketch_circle(sketch, &x.into(), &y.into(), &"d".into(), false).unwrap();
    }
    let detail = s.sketch_detail(sketch).unwrap();
    assert_eq!(detail.summary.dof, (0, 0));
    assert_eq!(detail.summary.contours.iter().filter(|c| c.parent.is_some()).count(), 4);
    prism(&mut s, json!({"sketch":sketch, "height":"t"}));
    let plate = |t| (60.0 * 40.0 - 4.0 * PI * 2.25f64.powi(2)) * t;
    close(volume(&s), plate(6.0), 1e-3);
    let (datum, _) = s.plane_offset_tilt(&plane(), &"t".into(), &0.0.into(), &0.0.into(), &0.0.into(), Some("Top")).unwrap();
    let pocket = rectangle(&mut s, PlaneRef::Plane(datum), "pw".into(), "pl".into());
    prism(&mut s, json!({"sketch":pocket, "height":"pd","op":"cut","direction":"reverse"}));
    for t in [6.0, 10.0] {
        s.param_set("t", &t.into()).unwrap();
        close(volume(&s), plate(t) - 30.0 * 16.0 * 3.0, 1e-3);
        for (actual, expected) in s.result_bodies()[0].bbox.into_iter().zip([-30.0, -20.0, 0.0, 30.0, 20.0, t]) {
            close(actual, expected, 0.05);
        }
        let topology = s.topology(None, false).unwrap();
        let floor = topology.faces.iter().find(|f| f.normal.is_some_and(|n| n[2] > 0.99) && (f.area - 480.0).abs() < 1e-3).unwrap();
        close(floor.centroid[2], t - 3.0, 1e-6);
        assert_eq!(topology.faces.len(), 15);
    }
}

#[test]
fn fillet_vertical_edges_by_ids_and_by_direction() {
    // legacy golden_features::fillet_vertical_edges, unchanged analytic expectation.
    let expected = 40.0 * 30.0 * 10.0 - (4.0 - PI) * 3.0f64.powi(2) * 10.0;
    for explicit in [false, true] {
        let (mut s, id) = stock(40.0, 30.0, 10.0);
        let topology = s.topology(Some(id.into()), true).unwrap();
        assert_eq!((topology.faces.len(), topology.edges.len()), (6, 12));
        assert!(topology.faces.iter().all(|face| face.edges.as_ref().is_some_and(|e| e.len() == 4)));
        assert!(topology.edges.iter().all(|edge| edge.faces.is_some()));
        let selector = if explicit {
            let ids: Vec<_> = topology
                .edges
                .iter()
                .filter(|e| (e.a[2] - e.b[2]).abs() > 1.0)
                .map(|e| {
                    let wire = serde_json::to_value(e.id).unwrap();
                    assert!(wire.is_string());
                    serde_json::from_value(wire).unwrap()
                })
                .collect();
            assert_eq!(ids.len(), 4);
            Sel::Ids(ids)
        } else {
            Sel::Along { dir: [0.0, 0.0, 1.0], tol_deg: 1.0 }
        };
        let (_, _, mode) = s.fillet_body(Some(id.into()), &selector, &3.0.into(), Some("Round")).unwrap();
        assert_eq!(mode, "picks");
        close(volume(&s), expected, 1e-3);
        assert_eq!(s.topology(None, false).unwrap().faces.len(), 10);
        s.undo().unwrap();
        assert_eq!(s.topology(None, true).unwrap(), topology);
        close(volume(&s), 12000.0, 1e-6);
    }
}

#[test]
fn descriptive_fillet_survives_an_upstream_edit_and_reopen() {
    // legacy golden_features::descriptive_fillet_survives_an_upstream_edit.
    let mut s = Session::new_part().unwrap();
    s.param_set("h", &10.0.into()).unwrap();
    s.param_set("r", &2.0.into()).unwrap();
    let sketch = s.sketch_create(&plane(), None).unwrap();
    s.sketch_circle(sketch, &0.0.into(), &0.0.into(), &40.0.into(), false).unwrap();
    let cyl = prism(&mut s, json!({"sketch":sketch,"height":"h"}));
    let rim = Sel::EdgesOf(Box::new(Sel::OfFeature { feature: cyl, role: Some(Role::CapEnd) }));
    let (_, ids, mode) = s.select_body(None, Element::Edges, &rim).unwrap();
    assert_eq!(mode, "query");
    assert_eq!(ids.len(), 1);
    let (_, _, mode) = s.fillet_body(None, &rim, &"r".into(), None).unwrap();
    assert_eq!(mode, "query");
    let expected = |h, r| {
        let area = r * r * (1.0 - PI / 4.0);
        let centroid = r * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI));
        PI * 20.0 * 20.0 * h - 2.0 * PI * (20.0 - centroid) * area
    };
    close(volume(&s), expected(10.0, 2.0), 0.05);
    let path = crate::scratch::path("stage2-cylinder.qcad");
    s.save_with_overwrite(Some(&path), false, false).unwrap();
    let (mut s, _) = Session::open(&path).unwrap();
    s.param_set("h", &16.0.into()).unwrap();
    close(volume(&s), expected(16.0, 2.0), 0.05);
    let topology = s.topology(Some(cyl.into()), false).unwrap();
    let (_, ids, _) = s.select_body(Some(cyl.into()), Element::Edges, &rim).unwrap();
    assert_eq!(ids.len(), 1);
    close(topology.edges.iter().find(|e| e.id == ids[0]).unwrap().mid[2], 16.0, 1e-6);
    s.param_set("r", &3.0.into()).unwrap();
    close(volume(&s), expected(16.0, 3.0), 0.05);
}

#[test]
fn all_native_two_side_paths_keep_the_old_rectangular_oracles() {
    // legacy golden_extrude_two_sides::all_native_paths_and_direction_positions.
    for direction in ["normal", "reverse"] {
        let reverse = direction == "reverse";
        for op in ["new_body", "first_add", "cut", "intersect", "add"] {
            let stock_needed = matches!(op, "cut" | "intersect" | "add");
            let mut s = if stock_needed { stock(20.0, 16.0, 20.0).0 } else { Session::new_part().unwrap() };
            s.param_set("front", &7.0.into()).unwrap();
            s.param_set("back", &3.0.into()).unwrap();
            let seat = if stock_needed {
                let offset = if op == "add" { 20.0 } else { 10.0 };
                let (id, _) = s.plane_offset_tilt(&plane(), &offset.into(), &0.0.into(), &0.0.into(), &0.0.into(), None).unwrap();
                PlaneRef::Plane(id)
            } else {
                plane()
            };
            let sketch = rectangle(&mut s, seat, 10.0.into(), 6.0.into());
            prism(
                &mut s,
                json!({"sketch":sketch,"height":"front","down":"back","direction":direction,"op":if op=="first_add" {"add"} else {op}}),
            );
            let (lo, hi) = if reverse { (-7.0, 3.0) } else { (-3.0, 7.0) };
            let (v, min, max) = match op {
                "cut" => (5800.0, 0.0, 20.0),
                "intersect" => (600.0, 10.0 + lo, 10.0 + hi),
                "add" => (if reverse { 6580.0 } else { 6820.0 }, 0.0, 20.0 + hi),
                _ => (600.0, lo, hi),
            };
            close(volume(&s), v, 1e-5);
            let bbox = s.result_bodies()[0].bbox;
            close(bbox[2], min, 1e-5);
            close(bbox[5], max, 1e-5);
            if op == "cut" {
                let mut caps: Vec<_> = s
                    .topology(None, false)
                    .unwrap()
                    .faces
                    .into_iter()
                    .filter(|f| (f.area - 60.0).abs() < 1e-4 && f.normal.is_some_and(|n| n[2].abs() > 0.999))
                    .map(|f| f.centroid[2])
                    .collect();
                caps.sort_by(f64::total_cmp);
                assert_eq!(caps.len(), 2);
                close(caps[0], 10.0 + lo, 1e-5);
                close(caps[1], 10.0 + hi, 1e-5);
            }
        }
    }
}

#[test]
fn l_shape_polyline_keeps_its_formula_area_and_volume() {
    // legacy golden_sketch::l_shape_polyline_is_fully_defined_and_extrudes and l_shape_follows_its_parameters.
    let mut s = Session::new_part().unwrap();
    for (name, value) in [("a", 40.0), ("b", 30.0), ("t", 8.0), ("h", 5.0)] {
        s.param_set(name, &value.into()).unwrap();
    }
    let sketch = s.sketch_create(&plane(), None).unwrap();
    let pts = vec![
        Xy(0.0.into(), 0.0.into()),
        Xy("a".into(), 0.0.into()),
        Xy("a".into(), "t".into()),
        Xy("t".into(), "t".into()),
        Xy("t".into(), "b".into()),
        Xy(0.0.into(), "b".into()),
    ];
    let added = s.sketch_polyline(sketch, &PolylineSpec { points: pts, closed: true, construction: false, dimensioned: true }).unwrap();
    assert_eq!((added.entities.len(), added.points.len()), (6, 6));
    let area = |a, t| (a + 30.0 - t) * t;
    let summary = s.sketch_detail(sketch).unwrap().summary;
    assert_eq!(summary.dof, (0, 0));
    assert_eq!(summary.contours.len(), 1);
    close(summary.contours[0].area, area(40.0, 8.0), 1e-6);
    prism(&mut s, json!({"sketch":sketch,"height":"h"}));
    close(volume(&s), area(40.0, 8.0) * 5.0, 1e-3);
    s.param_set("a", &50.0.into()).unwrap();
    close(volume(&s), area(50.0, 8.0) * 5.0, 1e-3);
    s.param_set("t", &10.0.into()).unwrap();
    close(volume(&s), area(50.0, 10.0) * 5.0, 1e-3);
}

#[test]
fn a_profile_picked_by_click_makes_a_through_cut_with_a_second_body_slot() {
    let (mut s, stock) = stock(20.0, 20.0, 10.0);
    let cutter = rectangle(&mut s, plane(), 2.0.into(), 24.0.into());
    let detail = s.sketch_detail(cutter).unwrap();
    assert_eq!(s.contours_at(cutter, &[[0.0.into(), 0.0.into()]]).unwrap(), vec![detail.summary.contours[0].id]);
    assert!(s.contours_at(cutter, &[[1.0.into(), 0.0.into()]]).unwrap_err().to_string().contains("edge"));
    let node = prism(&mut s, json!({"sketch":cutter,"through":true,"height":1,"op":"cut","profiles_at":[[0,0]]}));
    let bodies = s.result_bodies();
    assert_eq!(bodies.len(), 2);
    for body in &bodies {
        close(body.volume.unwrap(), 1800.0, 1e-6);
    }
    let piece = bodies.iter().find(|body| body.slot > 0).unwrap().body_id();
    assert_eq!(serde_json::to_value(piece).unwrap(), json!({"node":node,"slot":1}));
    assert_eq!(s.topology(Some(piece), false).unwrap().faces.len(), 6);
    assert_eq!(s.select_body(Some(piece), Element::Faces, &Sel::Largest).unwrap().0, piece);
    s.undo().unwrap();
    assert_eq!(s.result_bodies()[0].id, stock);
    close(volume(&s), 4000.0, 1e-6);
}

#[test]
fn topology_classifies_round_faces_and_edges() {
    // legacy golden_features::topology_classifies_round_faces_and_edges.
    let (mut s, _) = stock(40.0, 30.0, 10.0);
    let along = Sel::Along { dir: [0.0, 0.0, 1.0], tol_deg: 1.0 };
    s.fillet(None, &along, &3.0.into(), None).unwrap();
    let t = s.topology(None, false).unwrap();
    let cylinders: Vec<_> = t.faces.iter().filter(|f| f.kind == FaceKind::Cylinder).collect();
    assert_eq!(cylinders.len(), 4);
    for f in cylinders {
        close(f.radius.unwrap(), 3.0, 1e-9);
        let [_, dir] = f.axis.unwrap();
        close(dir[2].abs(), 1.0, 1e-9);
    }
    let arcs: Vec<_> = t.edges.iter().filter(|edge| edge.kind == EdgeKind::Arc).collect();
    assert_eq!(arcs.len(), 8);
    for e in arcs {
        close(e.length.unwrap(), PI / 2.0 * 3.0, 1e-6);
    }
    let mut s = Session::new_part().unwrap();
    let sketch = s.sketch_create(&plane(), None).unwrap();
    s.sketch_circle(sketch, &0.0.into(), &0.0.into(), &20.0.into(), false).unwrap();
    prism(&mut s, json!({"sketch":sketch, "height":10}));
    let t = s.topology(None, false).unwrap();
    assert_eq!(t.faces.iter().filter(|f| f.kind == FaceKind::Cylinder).count(), 1);
    assert_eq!(t.faces.iter().filter(|f| f.kind == FaceKind::Plane).count(), 2);
    let circles: Vec<_> = t.edges.iter().filter(|edge| edge.kind == EdgeKind::Circle).collect();
    assert_eq!(circles.len(), 2);
    close(circles[0].length.unwrap(), 2.0 * PI * 10.0, 1e-6);
}

#[test]
fn repick_replaces_the_fillet_edge_set_and_preserves_its_formula() {
    // legacy golden_repick::fillet_repick_replaces_edges_and_preserves_formula.
    let (mut s, body) = stock(20.0, 20.0, 10.0);
    s.param_set("r", &2.0.into()).unwrap();
    let along = Sel::Along { dir: [0.0, 0.0, 1.0], tol_deg: 1.0 };
    let (_, edges) = s.select(Some(body), Element::Edges, &along).unwrap();
    let (feature, _) = s.fillet(None, &Sel::Ids(vec![edges[0]]), &"r".into(), Some("Round")).unwrap();
    close(volume(&s), 4000.0 - (4.0 - PI) * 10.0, 1e-3);
    let first = s.topology(None, false).unwrap();
    let timeline = s.timeline();
    let picked = vec![edges[1], edges[2]];
    let (same, selected, report, storage) = s.replace_fillet_edges(feature, &Sel::Ids(picked.clone())).unwrap();
    assert_eq!((same, selected, storage), (feature, picked, "picks"));
    assert_eq!(report.bodies, s.result_bodies());
    assert_eq!(s.timeline(), timeline);
    close(volume(&s), 4000.0 - 2.0 * (4.0 - PI) * 10.0, 1e-3);
    s.param_set("r", &1.0.into()).unwrap();
    close(volume(&s), 4000.0 - 2.0 * (1.0 - PI / 4.0) * 10.0, 1e-3);
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.topology(None, false).unwrap(), first);
    close(volume(&s), 4000.0 - (4.0 - PI) * 10.0, 1e-3);
}

#[test]
fn slot_follows_its_parameters() {
    // legacy golden_sketch::slot_is_fully_defined_and_extrudes and slot_follows_its_parameters.
    let mut s = Session::new_part().unwrap();
    for (name, value) in [("l", 30.0), ("w", 10.0), ("h", 4.0)] {
        s.param_set(name, &value.into()).unwrap();
    }
    let sketch = s.sketch_create(&plane(), None).unwrap();
    let spec = SlotSpec {
        x1: "-l/2".into(),
        y1: 0.0.into(),
        x2: "l/2".into(),
        y2: 0.0.into(),
        width: "w".into(),
        construction: false,
        dimensioned: true,
    };
    let added = s.sketch_slot(sketch, &spec).unwrap();
    assert_eq!((added.entities.len(), added.points.len()), (4, 2));
    let detail = s.sketch_detail(sketch).unwrap();
    assert_eq!(detail.summary.dof, (0, 0));
    assert_eq!(detail.constraints.iter().filter(|c| c.kind == "tangent").count(), 4);
    let oracle = |l, w: f64| (PI * (w / 2.0).powi(2) + w * l) * 4.0;
    prism(&mut s, json!({"sketch":sketch,"height":"h"}));
    close(volume(&s), oracle(30.0, 10.0), 1e-3);
    s.param_set("w", &12.0.into()).unwrap();
    close(volume(&s), oracle(30.0, 12.0), 1e-3);
    s.param_set("l", &40.0.into()).unwrap();
    close(volume(&s), oracle(40.0, 12.0), 1e-3);
    let bbox = s.result_bodies()[0].bbox;
    close(bbox[3] - bbox[0], 52.0, 0.05);
    close(bbox[4] - bbox[1], 12.0, 0.05);
}

#[test]
fn three_lines_close_a_triangle() {
    // legacy golden_sketch::three_lines_close_a_triangle.
    let mut s = Session::new_part().unwrap();
    s.param_set("a", &30.0.into()).unwrap();
    let sketch = s.sketch_create(&plane(), None).unwrap();
    for (x1, y1, x2, y2) in [
        (0.0.into(), 0.0.into(), "a".into(), 0.0.into()),
        ("a".into(), 0.0.into(), 0.0.into(), 20.0.into()),
        (0.0.into(), 20.0.into(), 0.0.into(), 0.0.into()),
    ] {
        let added = s.sketch_line(sketch, &LineSpec { x1, y1, x2, y2, construction: false, dimensioned: true }).unwrap();
        assert_eq!(added.points.len(), 2);
    }
    let detail = s.sketch_detail(sketch).unwrap();
    assert_eq!(detail.summary.dof, (0, 0));
    assert_eq!(detail.entities.len(), 3);
    assert_eq!(detail.points.iter().filter(|p| p.role.is_none()).count(), 3);
    prism(&mut s, json!({"sketch":sketch,"height":2}));
    close(volume(&s), 600.0, 1e-3);
    s.param_set("a", &45.0.into()).unwrap();
    close(volume(&s), 900.0, 1e-3);
}
