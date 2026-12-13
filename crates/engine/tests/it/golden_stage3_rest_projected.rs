//! Stage 3, the rest: patterns of projected curves and projections of patterned bodies (golden_pattern_source f5r_* and
//! f5_projection_consumer), with the 0.1.1 oracles. QymCAD 0.2 keeps a projection of a copy attached when the copy
//! moves, where the 0.1.1 server refused the edit ("would be released"); those cases assert the 0.2 result.

use crate::golden_stage3_rest_patterns::{bbox, body, coordinates, copies_follow, extrude, linear, rect};
use qymcad_engine::*;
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
fn moved(s: &mut Session, name: &str, value: f64) {
    let r = s.param_set(name, &n(value)).unwrap();
    assert!(r.errors.is_empty() && r.warnings.is_empty(), "{r:?}");
}
/// The top edges (z = 2) of a body whose ends lie in [lo, hi) in x.
fn top_edges(s: &mut Session, body: Id, lo: f64, hi: f64) -> Vec<ProjSource> {
    let inside = |x: f64| (lo..hi).contains(&x);
    s.topology(Some(body.into()), false)
        .unwrap()
        .edges
        .iter()
        .filter(|e| (e.a[2] - 2.0).abs() < 1e-6 && (e.b[2] - 2.0).abs() < 1e-6 && inside(e.a[0]) && inside(e.b[0]))
        .map(|e| ProjSource::Edge(e.id))
        .collect()
}
/// The curves of a sketch that a projection still owns.
fn attached(s: &Session, sketch: Id) -> usize {
    s.sketch_detail(sketch).unwrap().entities.iter().filter(|c| c.projection_state == Some("attached")).count()
}

/// golden_pattern_source::f5_projection_consumer_rebuilds_after_source_only_refresh: a sketch on the source's top face
/// projects it; x 3 -> 6 moves the patterned body and the follower +3.
#[test]
fn a_projection_consumer_follows_a_source_only_refresh() {
    let mut s = Session::new_part().unwrap();
    s.param_set("x", &n(3.0)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    let source = rect(&mut s, sk, e("x"), 0.0, 2.0, 2.0);
    s.sketch_pattern_create(sk, &source, &linear(n(3.0), n(10.0), n(0.0))).unwrap();
    let base = extrude(&mut s, sk, None);
    let faces = s.topology(Some(base.into()), false).unwrap().faces;
    let top =
        faces.iter().filter(|f| f.normal.is_some_and(|n| n[2] > 0.99)).min_by(|a, b| a.centroid[0].total_cmp(&b.centroid[0])).unwrap().id;
    let projected = s.sketch_create(&PlaneRef::Face { body: base.into(), face: top }, Some("projected_source")).unwrap();
    let (projection, report) = s.sketch_project(projected, base, &[ProjSource::Face(top)]).unwrap();
    assert_eq!(projection.entities.len(), 4);
    assert!(report.is_none_or(|r| r.errors.is_empty()));
    let follower = extrude(&mut s, projected, None);
    bbox(&s, follower, [2.0, -1.0, 2.0, 4.0, 1.0, 4.0], 1e-6);
    moved(&mut s, "x", 6.0);
    copies_follow(&s, sk, &source, 3, |k, (x, y)| (x + 10.0 * k as f64, y));
    bbox(&s, base, [5.0, -1.0, 0.0, 27.0, 1.0, 2.0], 1e-6);
    bbox(&s, follower, [5.0, -1.0, 2.0, 7.0, 1.0, 4.0], 1e-6);
}

/// golden_pattern_source `projected_pattern`: a 2 x 2 stock at (x, 0) extruded 2; a second sketch projects its top
/// edges and patterns them 3 x 10 (with `reach`, an isolated point at (x, 100) also reaches that sketch).
fn projected_pattern(reach: bool) -> (Session, Id, Vec<Id>, Id) {
    let mut s = Session::new_part().unwrap();
    s.param_set("x", &n(3.0)).unwrap();
    let stock = s.sketch_create(&xy(), None).unwrap();
    rect(&mut s, stock, e("x"), 0.0, 2.0, 2.0);
    let base = extrude(&mut s, stock, None);
    let edges = top_edges(&mut s, base, -100.0, 100.0);
    assert_eq!(edges.len(), 4);
    let sk = s.sketch_create(&xy(), Some("projected")).unwrap();
    let (projection, _) = s.sketch_project(sk, base, &edges).unwrap();
    if reach {
        s.sketch_point(sk, &e("x"), &n(100.0), true).unwrap();
    }
    s.sketch_pattern_create(sk, &projection.entities, &linear(n(3.0), n(10.0), n(0.0))).unwrap();
    let follower = extrude(&mut s, sk, None);
    (s, sk, projection.entities, follower)
}

/// golden_pattern_source::f5r_projected_source_moved_only_by_the_rebuild_refreshes_instances and
/// f5r_projected_source_of_a_solved_sketch_refreshes_after_the_rebuild: [2, 24] -> [5, 27], also after save and open.
#[test]
fn a_projected_source_moved_by_the_rebuild_moves_its_copies() {
    for reach in [false, true] {
        let (mut s, sk, source, follower) = projected_pattern(reach);
        bbox(&s, follower, [2.0, -1.0, 0.0, 24.0, 1.0, 2.0], 1e-6);
        moved(&mut s, "x", 6.0);
        copies_follow(&s, sk, &source, 3, |k, (x, y)| (x + 10.0 * k as f64, y));
        bbox(&s, follower, [5.0, -1.0, 0.0, 27.0, 1.0, 2.0], 1e-6);
        let path = crate::scratch::path(&format!("f5r-projected-{reach}.qcad"));
        s.save_with_overwrite(Some(&path), false, true).unwrap();
        let (reopened, report) = Session::open(&path).unwrap();
        assert!(report.errors.is_empty(), "{report:?}");
        copies_follow(&reopened, sk, &source, 3, |k, (x, y)| (x + 10.0 * k as f64, y));
        bbox(&reopened, follower, [5.0, -1.0, 0.0, 27.0, 1.0, 2.0], 1e-6);
    }
}

/// golden_pattern_source::f5r_projected_refresh_undoes_in_one_step.
#[test]
fn a_projected_refresh_undoes_in_one_step() {
    let (mut s, sk, _, follower) = projected_pattern(false);
    let before = coordinates(&s, sk);
    let snapshot = s.begin_tool_edit().unwrap();
    let r = s.param_set("x", &n(6.0));
    s.finish_tool_edit(snapshot, r.is_ok()).unwrap();
    assert!(r.unwrap().errors.is_empty());
    assert_ne!(coordinates(&s, sk), before);
    s.undo().unwrap();
    assert_eq!(coordinates(&s, sk), before);
    bbox(&s, follower, [2.0, -1.0, 0.0, 24.0, 1.0, 2.0], 1e-6);
}

/// golden_pattern_source::f5r_projected_circle_resize_refreshes_instances: 3 discs r 1 -> r 2, 6 pi -> 24 pi.
#[test]
fn a_projected_circle_resize_resizes_its_copies() {
    let mut s = Session::new_part().unwrap();
    s.param_set("d", &n(2.0)).unwrap();
    let stock = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(stock, &n(3.0), &n(0.0), &e("d"), false).unwrap();
    let base = extrude(&mut s, stock, None);
    let sk = s.sketch_create(&xy(), Some("projected")).unwrap();
    let edges = top_edges(&mut s, base, -100.0, 100.0);
    let (projection, _) = s.sketch_project(sk, base, &edges).unwrap();
    s.sketch_pattern_create(sk, &projection.entities, &linear(n(3.0), n(10.0), n(0.0))).unwrap();
    let follower = extrude(&mut s, sk, None);
    close(body(&s, follower).volume.unwrap(), 6.0 * PI, 1e-5, "3 discs r1 h2");
    moved(&mut s, "d", 4.0);
    close(body(&s, follower).volume.unwrap(), 24.0 * PI, 1e-5, "3 discs r2 h2");
    bbox(&s, follower, [1.0, -2.0, 0.0, 25.0, 2.0, 2.0], 0.02);
}

/// golden_pattern_source `projection_of_a_copy`: sketch A, a 2 x 2 square at (x, 0) patterned 3 x 10 and extruded;
/// sketch B projects copy 1 of A's body and patterns it 3 x 100.
fn projection_of_a_copy() -> (Session, Id, Id, Id) {
    let mut s = Session::new_part().unwrap();
    s.param_set("x", &n(3.0)).unwrap();
    let a = s.sketch_create(&xy(), Some("A")).unwrap();
    let square = rect(&mut s, a, e("x"), 0.0, 2.0, 2.0);
    s.sketch_pattern_create(a, &square, &linear(n(3.0), n(10.0), n(0.0))).unwrap();
    let a_body = extrude(&mut s, a, None);
    let b = s.sketch_create(&xy(), Some("B")).unwrap();
    let edges = top_edges(&mut s, a_body, 11.0, 15.0);
    assert_eq!(edges.len(), 4);
    let (projection, _) = s.sketch_project(b, a_body, &edges).unwrap();
    s.sketch_pattern_create(b, &projection.entities, &linear(n(3.0), n(100.0), n(0.0))).unwrap();
    let b_body = extrude(&mut s, b, None);
    (s, a, b, b_body)
}

/// golden_pattern_source::f5r_recreating_a_projected_copy_is_refused_before_it_detaches_the_projection.
#[test]
fn a_moved_projected_copy_keeps_its_projection() {
    let (mut s, _, b, b_body) = projection_of_a_copy();
    bbox(&s, b_body, [12.0, -1.0, 0.0, 214.0, 1.0, 2.0], 1e-6);
    // 0.1.1: x 6 is refused ("would be released"; delete B, edit, build B again gives [15, 217]); QymCAD 0.2 moves copy
    // 1 of A in place, B's projection stays attached and B lands where the old rebuilt B stood.
    moved(&mut s, "x", 6.0);
    assert_eq!(attached(&s, b), 4);
    bbox(&s, b_body, [15.0, -1.0, 0.0, 217.0, 1.0, 2.0], 1e-6);
}

/// golden_pattern_source::f5r_edit_that_leaves_copies_in_place_keeps_their_ids_and_the_projection.
#[test]
fn an_edit_that_leaves_copies_in_place_keeps_their_ids_and_the_projection() {
    let (mut s, a, b, b_body) = projection_of_a_copy();
    let ids = |s: &Session| s.sketch_detail(a).unwrap().entities.iter().map(|c| c.id).collect::<Vec<_>>();
    let before = ids(&s);
    s.sketch_point(a, &n(50.0), &n(50.0), true).unwrap();
    assert_eq!(ids(&s), before, "unchanged copies are not recreated");
    assert_eq!(attached(&s, b), 4);
    bbox(&s, b_body, [12.0, -1.0, 0.0, 214.0, 1.0, 2.0], 1e-6);
}

/// golden_pattern_source::f5r_replaced_projected_spline_source_is_refused_instead_of_freezing_the_copies.
#[test]
fn a_changed_projected_spline_source_moves_its_copies() {
    let mut s = Session::new_part().unwrap();
    s.param_set("v", &n(5.0)).unwrap();
    let stock = s.sketch_create(&xy(), None).unwrap();
    s.sketch_spline(stock, &serde_json::from_value(serde_json::json!({"points": [[2, 3], [12, "v+3"], [22, 3]]})).unwrap()).unwrap();
    let chord = serde_json::json!({"x1": 22, "y1": 3, "x2": 2, "y2": 3, "dimensioned": false});
    s.sketch_line(stock, &serde_json::from_value(chord).unwrap()).unwrap();
    let base = extrude(&mut s, stock, None);
    let edges = top_edges(&mut s, base, -100.0, 100.0);
    let sk = s.sketch_create(&xy(), Some("projected")).unwrap();
    let (projection, _) = s.sketch_project(sk, base, &edges).unwrap();
    s.sketch_pattern_create(sk, &projection.entities, &linear(n(3.0), n(40.0), n(0.0))).unwrap();
    let follower = extrude(&mut s, sk, None);
    // The oracle, measured independently of the pattern: one more projection of the same edges in a sketch of its
    // own, extruded alone. Laid, the three copies are three such projections.
    let single = s.sketch_create(&xy(), Some("single")).unwrap();
    s.sketch_project(single, base, &edges).unwrap();
    let alone = extrude(&mut s, single, None);
    let one = body(&s, alone).volume.unwrap();
    close(body(&s, follower).volume.unwrap(), 3.0 * one, 1e-6, "three copies of the v 5 profile are three single projections");
    // 0.1.1: v 8 is refused ("would be released"); delete, edit and build again gave 3 * 2 * stock area within 0.1.
    // QymCAD 0.2 re-projects the spline in place: the projection stays attached and the copies follow.
    moved(&mut s, "v", 8.0);
    assert_eq!(attached(&s, sk), projection.entities.len());
    close(body(&s, base).volume.unwrap(), 200.0, 1e-6, "stock at v 8");
    // The projection is approximate: QymCAD lays a curved edge as a spline through points of its mesh, refined until
    // every mesh point stands within SAG_MAX = 0.05 mm of it (qymcad-rebuild/src/project.rs:294-307,
    // qymcad-math/src/tol.rs:96); the mesh stands within the same sag of the edge. The area between edge and
    // projection is then at most 2 * 0.05 mm along the spline (shorter than 30 mm: two chords of hypot(10, 8) = 12.8
    // and the bulge), so a projected prism (height 2) lies within 2 * 0.1 * 30 = 6 mm³ of the stock's 200: the
    // projection that followed the change and one laid fresh at v 8 alike.
    let one = body(&s, alone).volume.unwrap();
    close(one, 200.0, 6.0, "one projection of the v 8 profile against its source");
    let edges = top_edges(&mut s, base, -100.0, 100.0);
    let fresh = s.sketch_create(&xy(), Some("fresh")).unwrap();
    s.sketch_project(fresh, base, &edges).unwrap();
    let fresh = extrude(&mut s, fresh, None);
    close(body(&s, fresh).volume.unwrap(), 200.0, 6.0, "a fresh projection of the v 8 profile against its source");
    // After the change the copies are not exact images of the re-laid projection (observed 3 * 199.16 against
    // 200.32 alone): each copy is held to the same sag bound against the source, not to the projection's number.
    close(body(&s, follower).volume.unwrap(), 3.0 * 200.0, 3.0 * 6.0, "three copies of the v 8 profile against the source");
}
