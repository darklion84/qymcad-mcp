//! Primitives, body booleans, datum points and axes and offset planes on the real kernel, with the 0.1.1 golden
//! dimensions (`legacy/engine-0.1.1/tests/it/golden_primitives.rs`, `golden_body_boolean.rs`, `golden_datum_point.rs`,
//! `golden_datum_axis.rs`, `golden_datum.rs`) and hand-computed volumes.

use super::golden_stage4a_body::{bbox, block, close, extrude, lifecycle, n, rect, refused, snap, xy};
use qymcad_engine::*;
use serde_json::json;
use std::f64::consts::PI;

fn e(s: &str) -> Num {
    Num::Expr(s.into())
}
fn total(s: &Session) -> f64 {
    s.result_bodies().iter().map(|b| b.volume.unwrap()).sum()
}
fn make(s: &mut Session, spec: PrimitiveSpec) -> PrimitiveInfo {
    let (info, report) = s.primitive(&spec, &Placement::Origin, None).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    info
}
fn cube(side: f64) -> PrimitiveSpec {
    PrimitiveSpec::Box { dx: n(side), dy: n(side), dz: n(side) }
}

/// golden `each_primitive_has_the_hand_volume_box_and_faces`: one node, which is the body.
#[test]
fn each_primitive_has_the_hand_volume_box_and_faces() {
    use PrimitiveSpec::*;
    let cases = [
        (Box { dx: n(30.), dy: n(20.), dz: n(10.) }, 6000.0, [-15., -10., 0., 15., 10., 10.], 6),
        (Cylinder { r: n(10.), h: n(20.) }, PI * 100. * 20., [-10., -10., 0., 10., 10., 20.], 3),
        (Sphere { r: n(10.) }, 4. / 3. * PI * 1000., [-10., -10., -10., 10., 10., 10.], 1),
        (Cone { r1: n(10.), r2: n(4.), h: n(20.) }, PI * 20. / 3. * (100. + 40. + 16.), [-10., -10., 0., 10., 10., 20.], 3),
        (Cone { r1: n(10.), r2: n(0.), h: n(20.) }, PI * 100. * 20. / 3., [-10., -10., 0., 10., 10., 20.], 2),
        (Torus { major: n(12.), minor: n(4.) }, 2. * PI * PI * 12. * 16., [-16., -16., -4., 16., 16., 4.], 1),
        (Prism { r: n(10.), h: n(20.), n: n(6.) }, 6. * 0.5 * 100. * (PI / 3.).sin() * 20., [-10., -8.6603, 0., 10., 8.6603, 20.], 8),
        (Prism { r: n(10.), h: n(20.), n: n(3.) }, 3. * 0.5 * 100. * (2. * PI / 3.).sin() * 20., [-5., -8.6603, 0., 10., 8.6603, 20.], 5),
    ];
    for (spec, volume, bb, faces) in cases {
        let mut s = Session::new_part().unwrap();
        let before = snap(&s);
        let info = make(&mut s, spec);
        assert_eq!((info.feature, info.joined.clone(), info.placed_at), (info.body, None, None));
        assert_eq!(s.result_bodies().len(), 1);
        close(total(&s), volume, volume * 1e-6);
        bbox(&s, bb, 0.1);
        assert_eq!(s.topology(None, false).unwrap().faces.len(), faces, "{}", info.kind);
        assert_eq!(s.info().timeline.len(), 1);
        lifecycle(&mut s, info.feature, &before);
    }
}

/// golden `sizes_are_reported_after_the_rebuild_and_formulas_follow_parameters` and the prism's side count.
#[test]
fn sizes_keep_formulas_and_follow_parameters_and_dimension_set() {
    let mut s = Session::new_part().unwrap();
    s.param_set("w", &n(30.)).unwrap();
    let (info, _) = s.primitive(&PrimitiveSpec::Box { dx: e("w"), dy: e("w/2"), dz: n(10.) }, &Placement::Origin, Some("slab")).unwrap();
    assert_eq!(info.name, "slab");
    assert_eq!(info.sizes.values().copied().collect::<Vec<_>>(), [30., 15., 10.]);
    close(total(&s), 4500., 1e-6);
    s.param_set("w", &n(40.)).unwrap();
    close(total(&s), 40. * 20. * 10., 1e-6);
    let dz = DimensionTarget::Feature { feature: info.feature, key: "dz".into() };
    s.dimension_set(&dz, Some(&n(25.)), None).unwrap();
    close(total(&s), 40. * 20. * 25., 1e-6);
    s.dimension_set(&dz, Some(&e("w/4")), None).unwrap();
    close(total(&s), 40. * 20. * 10., 1e-6);

    let area = |k: f64| k * 0.5 * 100. * (2. * PI / k).sin();
    let mut s = Session::new_part().unwrap();
    s.param_set("k", &n(5.)).unwrap();
    let prism = make(&mut s, PrimitiveSpec::Prism { r: n(10.), h: n(20.), n: e("k") });
    close(total(&s), area(5.) * 20., 1e-6);
    assert_eq!(s.topology(None, false).unwrap().faces.len(), 7);
    s.param_set("k", &n(8.)).unwrap();
    close(total(&s), area(8.) * 20., 1e-6);
    let sides = DimensionTarget::Feature { feature: prism.feature, key: "n".into() };
    // 0.1.1 refused every value below on both paths. QymCAD 0.2 holds a side count to 3..=64 when a parameter drives
    // it, but rounds a fractional one (`count_of`): 2.5 builds a triangle, 3.5 a square. A typed number is a field
    // value and stays refused when it is not whole.
    for bad in [2., 65., 0., -4.] {
        refused(&mut s, "past the limits: from 3 to 64", |s| s.param_set("k", &n(bad)));
        s.redo().unwrap();
    }
    for (fraction, rounded) in [(2.5, 3.), (3.5, 4.)] {
        s.param_set("k", &n(fraction)).unwrap();
        close(total(&s), area(rounded) * 20., 1e-6);
    }
    for bad in [2.5, 2., 65., 0., -4., 3.5] {
        refused(&mut s, "prism n must be a whole number of sides in 3..=64", |s| s.dimension_set(&sides, Some(&n(bad)), None));
        s.redo().unwrap();
    }
    s.dimension_set(&sides, Some(&n(12.)), None).unwrap();
    close(total(&s), area(12.) * 20., 1e-6);
    assert_eq!(s.topology(None, false).unwrap().faces.len(), 14);
}

/// golden `the_apps_field_limits_refuse_at_creation_with_the_document_unchanged`, with the limits of QymCAD 0.2
/// (`qymcad-ops` `feature/profile.rs`): the longest size is 10000 mm (0.1.1: 100000), a tube stays under its ring
/// (0.1.1: up to major - 0.001), and a cone with equal radii builds (0.1.1 refused it, F-182).
#[test]
fn the_02_limits_refuse_at_creation_and_on_edits() {
    use PrimitiveSpec::*;
    let mut s = Session::new_part().unwrap();
    s.param_set("w", &n(2.)).unwrap();
    for (spec, words) in [
        (Box { dx: n(0.05), dy: n(10.), dz: n(10.) }, "box dx must be within 0.1..=10000"),
        (Box { dx: n(10.), dy: n(10001.), dz: n(10.) }, "box dy must be within 0.1..=10000"),
        (Box { dx: e("w*100000"), dy: n(10.), dz: n(10.) }, "box dx must be within"),
        (Cylinder { r: n(0.04), h: n(10.) }, "cylinder r must be within 0.05"),
        (Sphere { r: n(0.) }, "sphere r must be within 0.05"),
        (Cone { r1: n(0.), r2: n(5.), h: n(10.) }, "cone r1 must be within 0.01"),
        (Cone { r1: n(5.), r2: n(-1.), h: n(10.) }, "cone r2 must be within 0"),
        (Torus { major: n(0.05), minor: n(0.01) }, "torus major must be within 0.1"),
        (Torus { major: n(12.), minor: n(12.) }, "torus minor must be within 0.1..12"),
        (Torus { major: n(12.), minor: n(15.) }, "torus minor must be within"),
        (Prism { r: n(5.), h: n(10.), n: n(2.5) }, "prism n must be a whole number"),
        (Prism { r: n(5.), h: n(10.), n: n(65.) }, "prism n must be a whole number"),
        (Box { dx: e("nope+1"), dy: n(1.), dz: n(1.) }, "nope"),
    ] {
        let before = snap(&s);
        let error = s.primitive(&spec, &Placement::Origin, None).unwrap_err().to_string();
        assert!(error.contains(words), "{words}: {error}");
        assert_eq!(snap(&s), before);
    }
    for (spec, volume) in [
        (Box { dx: n(0.1), dy: n(10000.), dz: n(0.1) }, 100.),
        (Cylinder { r: n(0.05), h: n(0.1) }, PI * 0.0025 * 0.1),
        (Cone { r1: n(10.), r2: n(10.), h: n(10.) }, PI * 100. * 10.),
        (Torus { major: n(12.), minor: n(11.99) }, 2. * PI * PI * 12. * 11.99 * 11.99),
    ] {
        let mut s = Session::new_part().unwrap();
        make(&mut s, spec);
        close(total(&s), volume, volume * 1e-5);
    }
    let mut s = Session::new_part().unwrap();
    s.param_set("w", &n(30.)).unwrap();
    let slab = make(&mut s, Box { dx: e("w"), dy: n(20.), dz: n(20.) });
    let dy = DimensionTarget::Feature { feature: slab.feature, key: "dy".into() };
    refused(&mut s, "past the limits: from 0.1 to 10000", |s| s.param_set("w", &n(10001.)));
    s.redo().unwrap();
    refused(&mut s, "box dy must be within 0.1..=10000", |s| s.dimension_set(&dy, Some(&n(0.05)), None));
}

/// golden `a_second_primitive_unites_with_the_parts_body_and_an_apart_one_stays_one_body_of_two_pieces` and
/// `placement_at_a_vertex_or_a_datum_point_is_a_pure_translation_without_association`. 0.1.1 made a primitive, a Move
/// and a union node (timeline 3 and 5); QymCAD 0.2's primitive command makes one node that adds to the Part's body.
#[test]
fn a_second_primitive_unites_and_a_placement_is_a_pure_translation() {
    let mut s = Session::new_part().unwrap();
    let first = make(&mut s, cube(20.));
    let before = snap(&s);
    let ball = make(&mut s, PrimitiveSpec::Sphere { r: n(5.) });
    assert_eq!(ball.joined, Some(Joined { prior: first.body.into(), union: ball.feature }));
    assert_eq!(s.result_bodies().len(), 1);
    close(total(&s), 8000. + 2. / 3. * PI * 125., 1e-3);
    assert_eq!(s.info().timeline.len(), 2);
    lifecycle(&mut s, ball.feature, &before);

    let mut s = Session::new_part().unwrap();
    make(&mut s, cube(20.));
    let (point, _) = s.datum_point(&PointSpec::At([n(100.), n(0.), n(0.)]), None).unwrap();
    let (info, report) = s.primitive(&PrimitiveSpec::Cylinder { r: n(5.), h: n(10.) }, &Placement::Point(point.id), None).unwrap();
    assert!(report.errors.is_empty() && report.warnings.is_empty(), "{report:?}");
    assert_eq!(info.placed_at, Some([100., 0., 0.]));
    // 0.1.1: one body of two pieces, box [-10, -10, 0, 105, 10, 20]. QymCAD 0.2 keeps apart pieces as output slots of
    // the node: the box in slot 0, the cylinder in slot 1.
    let pieces: Vec<_> = s.result_bodies().into_iter().map(|b| (b.id, b.slot, b.bbox)).collect();
    assert_eq!(pieces, [(info.feature, 0, [-10., -10., 0., 10., 10., 20.]), (info.feature, 1, [95., -5., 0., 105., 5., 10.])]);
    close(total(&s), 8000. + PI * 25. * 10., 1e-3);

    let mut s = Session::new_part().unwrap();
    s.param_set("w", &n(10.)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":0,"cy":0,"w":"w","h":6})).unwrap()).unwrap();
    let block = extrude(&mut s, sk, 4.);
    let edge = s.topology(None, false).unwrap().edges.into_iter().find(|e| e.kind == EdgeKind::Line && e.b[2] > 3. && e.a[2] < 1.).unwrap();
    let place = Placement::Vertex { edge: edge.id, end: VertexEnd::End, body: None };
    let (info, _) = s.primitive(&cube(2.), &place, Some("cube")).unwrap();
    assert_eq!(info.placed_at, Some(edge.b));
    assert_eq!(info.joined.as_ref().unwrap().prior, block.into());
    assert_eq!(s.info().timeline.len(), 3);
    close(s.result_bodies()[0].bbox[5], edge.b[2] + 2., 1e-3);
    s.param_set("w", &n(30.)).unwrap();
    close(total(&s), 30. * 6. * 4. + 8., 1e-3);
    close(s.result_bodies()[0].bbox[3], 15., 1e-3);
}

/// golden `refusals_of_placement_and_context_leave_the_document_untouched` (the Part-local cases) and
/// `a_vertex_the_apps_click_cannot_reach_is_refused`.
#[test]
fn placement_refusals_leave_the_document_untouched() {
    let mut s = Session::new_part().unwrap();
    make(&mut s, PrimitiveSpec::Cylinder { r: n(10.), h: n(20.) });
    let edges = s.topology(None, false).unwrap().edges;
    let rim = edges.iter().find(|e| e.kind == EdgeKind::Circle).unwrap().id;
    let at = |s: &mut Session, place: Placement| s.primitive(&cube(2.), &place, None);
    refused(&mut s, "datum point 9999", |s| at(s, Placement::Point(9999)));
    s.redo().unwrap();
    // 0.1.1 refused a circle's single vertex and a seam's vertex (its app skipped them). QymCAD 0.2 builds them as
    // named vertices of the body and its primitive command takes any corner it is given: placed there.
    let (info, _) = at(&mut s, Placement::Vertex { edge: rim, end: VertexEnd::Start, body: None }).unwrap();
    let [x, y, z] = info.placed_at.unwrap();
    close(x.hypot(y), 10., 1e-6);
    assert!(z.abs() < 1e-6 || (z - 20.).abs() < 1e-6, "{z}");
}

/// A typed fractional side count is refused; one a parameter gives is built as QymCAD 0.2 builds it (the nearest whole
/// number) and the answer says so in a warning, read from the formula's number beside the count the app took.
#[test]
fn a_prism_side_count_from_a_parameter_is_rounded_with_a_warning() {
    let prism = |n: f64| n / 2. * 100. * (2. * PI / n).sin() * 5.;
    let mut s = Session::new_part().unwrap();
    s.param_set("k", &n(6.)).unwrap();
    let info = make(&mut s, PrimitiveSpec::Prism { r: n(10.), h: n(5.), n: e("k") });
    close(total(&s), prism(6.), 1e-6);
    assert!(s.info().warnings.iter().all(|w| !w.contains("prism n")), "{:?}", s.info().warnings);
    for (k, sides) in [(6.4, 6.), (6.6, 7.)] {
        let rebuild = s.param_set("k", &n(k)).unwrap();
        close(total(&s), prism(sides), 1e-6);
        assert_eq!(s.topology(None, false).unwrap().faces.len(), sides as usize + 2);
        let said = format!("prism n evaluates to {k}; QymCAD 0.2 builds the nearest whole number of sides, {sides}");
        assert!(rebuild.warnings.iter().any(|w| w.node == info.feature && w.message == said), "{:?}", rebuild.warnings);
    }
    s.param_set("k", &n(5.)).unwrap();
    assert!(s.info().warnings.iter().all(|w| !w.contains("prism n")), "{:?}", s.info().warnings);
    let key = DimensionTarget::Feature { feature: info.feature, key: "n".into() };
    refused(&mut s, "prism n must be a whole number", |s| s.dimension_set(&key, Some(&n(5.5)), None));
    s.redo().unwrap();
    refused(&mut s, "prism n must be a whole number", |s| make_prism(s, 2.5));
}

fn make_prism(s: &mut Session, sides: f64) -> Result<(PrimitiveInfo, Rebuild)> {
    s.primitive(&PrimitiveSpec::Prism { r: n(10.), h: n(5.), n: n(sides) }, &Placement::Origin, None)
}

fn box_body(s: &mut Session, cx: f64, cy: f64, w: f64, h: f64, name: &str) -> BodyId {
    let sk = rect(s, &xy(), cx, cy, w, h);
    let args = json!({"sketch":sk,"height":20,"op":"new_body","name":name});
    s.extrude(&serde_json::from_value(args).unwrap()).unwrap().0.into()
}

/// golden `overlapping_box_booleans_have_hand_computed_geometry_and_consumed_inputs`, `cut_returns_named_pieces…`
/// and `body_boolean_refuses_invalid_and_noop_inputs_without_mutation`.
#[test]
fn body_booleans_have_hand_volumes_named_pieces_and_refusals() {
    for (op, volume, bb) in [
        (BooleanOp::Cut, 4000., [0., 0., 0., 10., 20., 20.]),
        (BooleanOp::Union, 12000., [0., 0., 0., 30., 20., 20.]),
        (BooleanOp::Intersect, 4000., [10., 0., 0., 20., 20., 20.]),
    ] {
        let mut s = Session::new_part().unwrap();
        let a = box_body(&mut s, 10., 10., 20., 20., "A");
        let b = box_body(&mut s, 20., 10., 20., 20., "B");
        let before = snap(&s);
        let options = BodyBooleanOptions { a, b, op, name: Some("boolean result".into()), piece_names: None };
        let result = s.body_boolean(&options).unwrap();
        assert_eq!((result.body, result.consumed, result.pieces.len()), (result.feature, [a, b], 1));
        assert!(result.rebuild.errors.is_empty(), "{:?}", result.rebuild.errors);
        assert_eq!(s.result_bodies().len(), 1);
        close(total(&s), volume, 1e-5);
        bbox(&s, bb, 1e-3);
        lifecycle(&mut s, result.feature, &before);
    }

    let mut s = Session::new_part().unwrap();
    let a = box_body(&mut s, 0., 0., 30., 10., "base");
    let b = box_body(&mut s, 0., 0., 2., 12., "tool");
    let names = Some(vec!["east".to_string(), "west".to_string()]);
    let result = s.body_boolean(&BodyBooleanOptions { a, b, op: BooleanOp::Cut, name: None, piece_names: names }).unwrap();
    assert_eq!(result.pieces.len(), 2);
    for (piece, name) in result.pieces.iter().zip(["east", "west"]) {
        let address = if piece.slot == 0 { BodyId::Node(piece.id) } else { BodyId::Piece { node: piece.id, slot: piece.slot } };
        assert_eq!(s.resolve_body(name).unwrap(), address);
        close(piece.volume.unwrap(), 14. * 10. * 20., 1e-5);
    }

    let mut s = Session::new_part().unwrap();
    let a = box_body(&mut s, 0., 0., 10., 10., "A");
    let b = box_body(&mut s, 30., 0., 10., 10., "B");
    let boolean = |a: BodyId, b: BodyId, op| BodyBooleanOptions { a, b, op, name: None, piece_names: None };
    for (options, words) in [
        (boolean(a, a, BooleanOp::Union), "two distinct bodies"),
        (boolean(a, BodyId::Node(999_999), BooleanOp::Cut), "999999"),
        (boolean(a, b, BooleanOp::Cut), "removed no material"),
        (boolean(a, b, BooleanOp::Intersect), "share no volume"),
    ] {
        refused(&mut s, words, |s| s.body_boolean(&options));
        s.redo().unwrap();
    }
    let union = s.body_boolean(&boolean(a, b, BooleanOp::Union)).unwrap();
    // A union of two apart bodies stays one body (of two solids), as the tool description says.
    assert_eq!((union.pieces.len(), s.result_bodies().len()), (1, 1));
    close(total(&s), 4000., 1e-5);
}

/// golden `cut_returns_named_pieces_and_refuses_changed_piece_count_atomically`: a later edit that would change the
/// number of pieces of a boolean is refused atomically, before and after save and open. QymCAD 0.2 builds such an edit
/// (a slot appears or goes, and what stood on it moves or is lost); the server keeps the 0.1.1 refusal.
#[test]
fn a_later_edit_that_changes_the_piece_count_is_refused_before_and_after_open() {
    let mut s = Session::new_part().unwrap();
    // The sketch keeps a formula's sign (QymCAD 0.2 has no zero dimension): the cut starts off centre at x = 1.
    s.param_set("x", &n(1.)).unwrap();
    let a = box_body(&mut s, 0., 0., 30., 10., "base");
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":"x","cy":0,"w":2,"h":12})).unwrap()).unwrap();
    let args = json!({"sketch":sk,"height":20,"op":"new_body","name":"tool"});
    let b: BodyId = s.extrude(&serde_json::from_value(args).unwrap()).unwrap().0.into();
    let names = Some(vec!["east".to_string(), "west".to_string()]);
    let result = s.body_boolean(&BodyBooleanOptions { a, b, op: BooleanOp::Cut, name: None, piece_names: names }).unwrap();
    assert_eq!(result.pieces.len(), 2);
    // Moving the cut within the base keeps two pieces: accepted.
    s.param_set("x", &n(5.)).unwrap();
    assert_eq!(s.result_bodies().len(), 2);
    close(total(&s), 28. * 10. * 20., 1e-5);
    let path = crate::scratch::path("piece-count.qcad");
    s.save_with_overwrite(Some(&path), false, false).unwrap();
    let (opened, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    for mut s in [s, opened] {
        // At x = 14.5 the tool spans 13.5..15.5 and only notches the end of the base: one piece.
        let words = "body_boolean output count changed from 2 to 1";
        let before = snap(&s);
        let error = s.param_set("x", &n(14.5)).unwrap_err().to_string();
        assert!(error.contains(words) && error.contains("recreate the boolean"), "{error}");
        assert_eq!(snap(&s), before);
        assert_eq!(s.result_bodies().len(), 2);
        assert_eq!(s.resolve_body("west").unwrap(), BodyId::Piece { node: result.feature, slot: 1 });
        s.param_set("x", &n(3.)).unwrap();
        close(total(&s), 28. * 10. * 20., 1e-5);
    }
}

/// golden `a_point_by_coordinates_keeps_its_formulas…`, `coordinates_beyond_the_apps_field_are_refused…`,
/// `a_vertex_point_follows_its_vertex…` and `dimension_set_on_a_vertex_point_is_refused_f174`.
#[test]
fn datum_points_follow_formulas_and_vertices() {
    let mut s = Session::new_part().unwrap();
    s.param_set("w", &n(40.)).unwrap();
    let before = snap(&s);
    let (point, _) = s.datum_point(&PointSpec::At([e("w/2"), n(5.), e("-w")]), Some("anchor")).unwrap();
    assert_eq!((point.def, point.at, point.name.as_str()), ("manual", [20., 5., -40.], "anchor"));
    let at = |s: &Session| s.info().datums.points[0].at;
    s.param_set("w", &n(10.)).unwrap();
    assert_eq!(at(&s), [5., 5., -10.]);
    s.dimension_set(&DimensionTarget::Feature { feature: point.id, key: "y".into() }, Some(&e("w+1")), None).unwrap();
    assert_eq!(at(&s), [5., 11., -10.]);
    s.undo().unwrap();
    s.undo().unwrap();
    lifecycle(&mut s, point.id, &before);
    refused(&mut s, "datum x must be finite within ±10000000", |s| s.datum_point(&PointSpec::At([n(10_000_001.), n(0.), n(0.)]), None));

    let mut s = Session::new_part().unwrap();
    s.param_set("w", &n(10.)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":0,"cy":0,"w":"w","h":6})).unwrap()).unwrap();
    let body = extrude(&mut s, sk, 4.);
    let edge =
        s.topology(None, false).unwrap().edges.into_iter().find(|e| e.kind == EdgeKind::Line && (e.a[2] - e.b[2]).abs() > 1.).unwrap();
    let (corner, _) = s.datum_point(&PointSpec::Vertex { edge: edge.id, end: VertexEnd::End, body: None }, Some("corner")).unwrap();
    assert_eq!(corner.def, "vertex");
    assert_eq!(corner.vertex.as_ref().map(|v| (v.body, v.edge, v.end)), Some((body.into(), edge.id, "end")));
    assert_eq!(corner.at, edge.b);
    s.param_set("w", &n(30.)).unwrap();
    let moved = s.topology(None, false).unwrap().edges.into_iter().find(|e| e.id == edge.id).unwrap();
    assert_ne!(moved.b, edge.b);
    assert_eq!(s.info().datums.points[0].at, moved.b);
    let x = DimensionTarget::Feature { feature: corner.id, key: "x".into() };
    refused(&mut s, "F-174", |s| s.dimension_set(&x, Some(&n(5.)), None));
}

/// golden `revolve_about_a_datum_axis_has_the_hand_volume`, `a_two_point_axis_follows_its_points…` (a revolve in
/// place of the array, which is not ported yet), `an_edge_axis_follows_the_edge…`, `a_face_axis_is_the_cylinders_axis`
/// and `refusals_leave_the_document_untouched`.
#[test]
fn datum_axes_carry_revolves_follow_their_sources_and_refuse() {
    let mut s = Session::new_part().unwrap();
    let (axis, _) = s.datum_axis(&AxisSpec::Manual { origin: [0.; 3], dir: [0., 2., 0.] }, Some("pivot")).unwrap();
    assert_eq!((axis.def, axis.origin, axis.dir), ("manual", [0.; 3], [0., 1., 0.]));
    let sk = rect(&mut s, &xy(), 5., 0., 2., 10.);
    let spin = Revolve {
        sketch: sk,
        profiles: None,
        axis: AxisRef::Datum(axis.id),
        angle: n(360.),
        direction: Direction::Normal,
        op: Op::NewBody,
        target: None,
        name: None,
    };
    s.revolve(&spin).unwrap();
    close(total(&s), PI * 20. * 10., 1e-3);
    bbox(&s, [-6., -5., -6., 6., 5., 6.], 0.05);

    // Two points at x = px: a ring of radii 4..6 about x = 30; at px = 20 the axis moves and the ring is 14..16.
    let mut s = Session::new_part().unwrap();
    s.param_set("px", &n(30.)).unwrap();
    let (p, _) = s.datum_point(&PointSpec::At([e("px"), n(0.), n(0.)]), None).unwrap();
    let (q, _) = s.datum_point(&PointSpec::At([e("px"), n(0.), n(10.)]), None).unwrap();
    let (through, _) = s.datum_axis(&AxisSpec::Points([p.id, q.id]), Some("through")).unwrap();
    assert_eq!((through.def, through.origin, through.dir), ("two_points", [30., 0., 0.], [0., 0., 1.]));
    let sk = rect(&mut s, &PlaneRef::Base(BaseName::XZ), 35., 5., 2., 10.);
    s.revolve(&Revolve { sketch: sk, axis: AxisRef::Datum(through.id), ..spin.clone() }).unwrap();
    close(total(&s), PI * (36. - 16.) * 10., 1e-3);
    bbox(&s, [24., -6., 0., 36., 6., 10.], 0.05);
    s.param_set("px", &n(20.)).unwrap();
    close(total(&s), PI * (256. - 196.) * 10., 1e-3);

    // An edge of the Part's body (the last one made) and the axis of a cylinder.
    let mut s = Session::new_part().unwrap();
    block(&mut s, 10., 6., 4.);
    s.param_set("w", &n(10.)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":30,"cy":0,"w":"w","h":10})).unwrap()).unwrap();
    let d = extrude(&mut s, sk, 10.);
    let edge = s
        .topology(Some(d.into()), false)
        .unwrap()
        .edges
        .into_iter()
        .find(|e| e.kind == EdgeKind::Line && (e.a[2] - e.b[2]).abs() > 5. && e.a[0] > 30. && e.a[1] > 0.)
        .unwrap();
    let (along, _) = s.datum_axis(&AxisSpec::Edge { edge: edge.id, body: None }, None).unwrap();
    assert_eq!((along.def, along.origin[0], along.origin[1], along.dir[2].abs()), ("edge", 35., 5., 1.));
    s.param_set("w", &n(20.)).unwrap();
    let axis = s.info().datums.axes.into_iter().find(|a| a.id == along.id).unwrap();
    assert_eq!((axis.origin[0], axis.origin[1]), (40., 5.));
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &n(60.), &n(0.), &n(10.), false).unwrap();
    let boss = extrude(&mut s, sk, 10.);
    let faces = s.topology(Some(boss.into()), false).unwrap().faces;
    let wall = faces.iter().find(|f| f.kind == FaceKind::Cylinder).unwrap().id;
    let plane = faces.iter().find(|f| f.kind == FaceKind::Plane).unwrap().id;
    let (round, _) = s.datum_axis(&AxisSpec::Face { face: wall, body: None }, None).unwrap();
    assert_eq!(round.def, "face");
    close(round.origin[0], 60., 1e-6);
    close(round.origin[1], 0., 1e-6);

    let edges = s.topology(Some(boss.into()), false).unwrap().edges;
    let seam = edges.iter().find(|e| e.kind == EdgeKind::Line).unwrap().id;
    let circle = edges.iter().find(|e| e.kind == EdgeKind::Circle).unwrap().id;
    let (p, _) = s.datum_point(&PointSpec::At([n(0.), n(0.), n(0.)]), None).unwrap();
    let (q, _) = s.datum_point(&PointSpec::At([n(0.), n(0.), n(0.)]), None).unwrap();
    for (spec, words) in [
        (AxisSpec::Edge { edge: seam, body: None }, "seam"),
        (AxisSpec::Edge { edge: circle, body: None }, "not a straight line"),
        (AxisSpec::Face { face: plane, body: None }, "not a cylinder or cone"),
        (AxisSpec::Points([p.id, p.id]), "two different"),
        (AxisSpec::Points([p.id, q.id]), "coincide"),
        (AxisSpec::Manual { origin: [0.; 3], dir: [0.; 3] }, "no length"),
        (AxisSpec::Manual { origin: [1e8, 0., 0.], dir: [0., 0., 1.] }, "within"),
    ] {
        refused(&mut s, words, |s| s.datum_axis(&spec, None));
        s.redo().unwrap();
    }
    let ox = DimensionTarget::Feature { feature: round.id, key: "ox".into() };
    refused(&mut s, "datum axis", |s| s.dimension_set(&ox, Some(&n(1.)), None));
    s.redo().unwrap();
    let marker = DimensionTarget::Feature { feature: round.id, key: "__explicit".into() };
    refused(&mut s, "marker", |s| s.dimension_set(&marker, Some(&n(0.)), None));
}

/// QymCAD 0.2 holds a manual axis's point and direction as values (`DatumNumber::At`, `DatumNumber::Direction`), so
/// `dimension_set` reaches them under the old keys ox, oy, oz, dx, dy, dz; a formula follows its parameter; a zero
/// direction or a coordinate beyond the field is refused atomically, also after save and open.
#[test]
fn a_manual_axis_takes_its_numbers_by_dimension_set_and_refuses_a_zero_direction() {
    let mut s = Session::new_part().unwrap();
    s.param_set("a", &n(4.)).unwrap();
    let (axis, _) = s.datum_axis(&AxisSpec::Manual { origin: [0.; 3], dir: [0., 0., 1.] }, None).unwrap();
    let key = |key: &str| DimensionTarget::Feature { feature: axis.id, key: key.into() };
    let placed = |s: &Session| {
        let axis = s.info().datums.axes.into_iter().find(|a| a.id == axis.id).unwrap();
        (axis.origin, axis.dir)
    };
    s.dimension_set(&key("ox"), Some(&n(5.)), None).unwrap();
    s.dimension_set(&key("oy"), Some(&e("a")), Some("axis_y")).unwrap();
    s.dimension_set(&key("dx"), Some(&n(1.)), None).unwrap();
    s.dimension_set(&key("dz"), Some(&n(0.)), None).unwrap();
    let (origin, dir) = placed(&s);
    for (got, want) in origin.into_iter().zip([5., 4., 0.]).chain(dir.into_iter().zip([1., 0., 0.])) {
        close(got, want, 1e-9);
    }
    s.param_set("a", &n(7.)).unwrap();
    close(placed(&s).0[1], 7., 1e-9);
    let named = s.named_dimensions().into_iter().find(|d| d.name == "axis_y").unwrap();
    assert_eq!((named.target, named.value, named.expression.as_deref()), (Some(key("oy")), Some(7.), Some("a")));
    let path = crate::scratch::path("manual-axis.qcad");
    s.save_with_overwrite(Some(&path), false, false).unwrap();
    let (opened, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    assert_eq!(placed(&opened), placed(&s));
    assert_eq!(format!("{:?}", opened.named_dimensions()), format!("{:?}", s.named_dimensions()));
    refused(&mut s, "no length", |s| s.dimension_set(&key("dx"), Some(&n(0.)), None));
    s.redo().unwrap();
    refused(&mut s, "within", |s| s.dimension_set(&key("oz"), Some(&n(1e8)), None));
    s.redo().unwrap();
    // The opened document has no undo history: the refusal leaves it as it was.
    let mut opened = opened;
    for (k, v, words) in [("dx", 0., "no length"), ("oz", 1e8, "within")] {
        let before = (snap(&opened), placed(&opened));
        let error = opened.dimension_set(&key(k), Some(&n(v)), None).unwrap_err().to_string();
        assert!(error.contains(words), "{words}: {error}");
        assert_eq!((snap(&opened), placed(&opened)), before);
    }
}

/// golden `a_param_that_collapses_the_points_of_an_axis…` (F-172) and the three F-176 cases (an edge under an axis or a
/// vertex point, a face under an axis that the edit takes away while the body stays). QymCAD 0.2 refuses the collapse
/// and the lost edge itself (the datum is not placed, the rebuild fails and the server rolls back); a lost face it
/// re-takes by place (the outer wall of the tube) with only a warning, so the server refuses that edit.
#[test]
fn lost_datum_supports_and_coincident_axis_points_are_refused_atomically() {
    let mut s = Session::new_part().unwrap();
    s.param_set("h", &n(10.)).unwrap();
    let (p, _) = s.datum_point(&PointSpec::At([n(0.), n(0.), n(0.)]), None).unwrap();
    let (q, _) = s.datum_point(&PointSpec::At([n(0.), n(0.), e("h")]), None).unwrap();
    s.datum_axis(&AxisSpec::Points([p.id, q.id]), None).unwrap();
    refused(&mut s, "could not be placed", |s| s.param_set("h", &n(0.)));
    s.redo().unwrap();

    let mut s = Session::new_part().unwrap();
    s.param_set("n", &n(6.)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_polygon_sides(sk, &serde_json::from_value(json!({"cx":0,"cy":0,"r":10,"sides":6})).unwrap(), &e("n")).unwrap();
    let body = extrude(&mut s, sk, 5.);
    let upright: Vec<TopoId> =
        s.topology(Some(body.into()), false).unwrap().edges.into_iter().filter(|e| (e.a[2] - e.b[2]).abs() > 1.).map(|e| e.id).collect();
    assert_eq!(upright.len(), 6);
    let mut doomed = Vec::new();
    for edge in &upright {
        let (axis, _) = s.datum_axis(&AxisSpec::Edge { edge: *edge, body: None }, None).unwrap();
        // Some of the six edges stay on the square, the others go: those edits are refused by QymCAD 0.2 itself.
        if let Some(error) = s.param_set("n", &n(4.)).err() {
            assert!(error.to_string().contains("not found"), "{error}");
            doomed.push((*edge, axis.id));
        } else {
            s.undo().unwrap();
        }
        s.feature_delete(axis.id, false).unwrap();
    }
    assert!(!doomed.is_empty() && doomed.len() < 6, "{doomed:?}");
    let (lost, _) = s.datum_point(&PointSpec::Vertex { edge: doomed[0].0, end: VertexEnd::End, body: None }, None).unwrap();
    refused(&mut s, "not found", |s| s.param_set("n", &n(4.)));
    s.redo().unwrap();
    s.feature_delete(lost.id, false).unwrap();
    s.param_set("n", &n(4.)).unwrap();

    let mut s = Session::new_part().unwrap();
    s.param_set("ri", &n(3.)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":"(ri+10)/2","cy":5,"w":"10-ri","h":10})).unwrap()).unwrap();
    let rev = super::golden_stage4a_body::revolve(sk, AxisRef::SketchY, Direction::Normal, Op::NewBody, 360.);
    let (tube, _) = s.revolve(&rev).unwrap();
    let faces = s.topology(Some(tube.into()), false).unwrap().faces;
    let bore = faces.iter().filter(|f| f.kind == FaceKind::Cylinder).min_by(|a, b| a.area.total_cmp(&b.area)).unwrap().id;
    let (axis, _) = s.datum_axis(&AxisSpec::Face { face: bore, body: None }, None).unwrap();
    let words = format!("datum axis {} follows face {} of body {tube}", axis.id, bore.0);
    refused(&mut s, &words, |s| s.param_set("ri", &n(0.)));
    s.redo().unwrap();
    assert!(refused_text(&mut s, |s| s.param_set("ri", &n(0.))).contains("(F-176)"));
    s.param_set("ri", &n(2.)).unwrap();
    let after = s.info().datums.axes.into_iter().find(|a| a.id == axis.id).unwrap();
    assert_eq!(after.source, Some(json!({"body": tube, "face": bore.0.to_string()})));
}

fn refused_text<T: std::fmt::Debug>(s: &mut Session, op: impl FnOnce(&mut Session) -> Result<T>) -> String {
    op(s).unwrap_err().to_string()
}

/// golden `datum_only_param_moves_a_literal_extrusion` (the four ways a plane can stand on a parameter) and an offset
/// from a planar face, which follows the face.
#[test]
fn offset_planes_follow_parameters_and_faces() {
    let check = |s: &mut Session, t: f64| {
        let faces = s.topology(None, false).unwrap().faces;
        assert_eq!(faces.len(), 6);
        let cap = |down: bool| {
            faces.iter().find(|f| f.normal.is_some_and(|v| (v[2] + if down { 1. } else { -1. }).abs() < 1e-9)).unwrap().centroid[2]
        };
        close(cap(true), t, 1e-6);
        close(cap(false), t + 3., 1e-6);
        close(total(s), 900., 1e-6);
        assert!(s.info().errors.is_empty());
    };
    let plane = |s: &mut Session, base: &PlaneRef, dist: Num| {
        PlaneRef::Plane(s.plane_offset_tilt(base, &dist, &n(0.), &n(0.), &n(0.), None).unwrap().0)
    };
    for mode in ["direct", "parent", "child", "both"] {
        let mut s = Session::new_part().unwrap();
        s.param_set("t", &n(6.)).unwrap();
        let p = match mode {
            "direct" => plane(&mut s, &xy(), e("t")),
            "parent" => {
                let a = plane(&mut s, &xy(), e("t-2"));
                plane(&mut s, &a, n(2.))
            }
            "child" => {
                let a = plane(&mut s, &xy(), n(2.));
                plane(&mut s, &a, e("t-2"))
            }
            _ => {
                let a = plane(&mut s, &xy(), e("t/2"));
                plane(&mut s, &a, e("t/2"))
            }
        };
        let sk = rect(&mut s, &p, 0., 0., 30., 10.);
        extrude(&mut s, sk, 3.);
        check(&mut s, 6.);
        s.param_set("t", &n(10.)).unwrap();
        check(&mut s, 10.);
    }

    let mut s = Session::new_part().unwrap();
    s.param_set("h", &n(10.)).unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 40., 30.);
    let stock: BodyId = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":"h","op":"new_body"})).unwrap()).unwrap().0.into();
    let top = s.topology(None, false).unwrap().faces.into_iter().find(|f| f.normal == Some([0., 0., 1.])).unwrap().id;
    let before = snap(&s);
    let (id, _) = s.plane_offset_tilt(&PlaneRef::Face { body: stock, face: top }, &n(5.), &n(0.), &n(0.), &n(0.), None).unwrap();
    lifecycle(&mut s, id, &before);
    s.redo().unwrap();
    let sk = rect(&mut s, &PlaneRef::Plane(id), 0., 0., 10., 10.);
    extrude(&mut s, sk, 3.);
    let lowest = |s: &Session| s.result_bodies().iter().map(|b| b.bbox[2]).fold(f64::MIN, f64::max);
    close(lowest(&s), 15., 1e-6);
    s.param_set("h", &n(20.)).unwrap();
    close(lowest(&s), 25., 1e-6);
}
