//! Stage 3 part C: `sketch_project` (the app's associative projection), `sketch_import` (the import door answered by
//! the server) and the font read limits, with the 0.1.1 oracles of golden_projections and golden_sketch_import where
//! 0.2 keeps them. Every tool: success read back from the session, refusal with nothing changed, undo.

use qymcad_engine::*;
use serde_json::json;
use std::f64::consts::PI;
use std::path::PathBuf;

fn n(v: f64) -> Num {
    Num::Value(v)
}
fn xy() -> PlaneRef {
    PlaneRef::Base(BaseName::XY)
}
fn close(actual: f64, expected: f64, what: &str) {
    assert!((actual - expected).abs() <= 1e-6 * expected.abs().max(1.0), "{what}: {actual} vs {expected}");
}
/// The document as the tools read it: timeline, sketches in detail, bodies (volumes aside: `sketch_create` leaves them
/// unmeasured until the next measuring call), diagnostics and parameters.
fn state(s: &Session) -> String {
    let info = s.info();
    let sketches: Vec<_> = info.sketches.iter().map(|sketch| format!("{:?}", s.sketch_detail(sketch.id).unwrap())).collect();
    let bodies: Vec<_> = info.bodies.iter().map(|b| (b.id, b.slot, b.name.clone(), b.bbox)).collect();
    format!("{:?} {bodies:?} {:?} {:?} {sketches:?}", info.timeline, info.errors, s.params())
}
/// Refused with these words, and the document, the parameters and every sketch are as they were.
fn refused<T: std::fmt::Debug>(s: &mut Session, words: &str, op: impl FnOnce(&mut Session) -> Result<T>) {
    let before = state(s);
    let error = op(s).unwrap_err().to_string();
    assert!(error.contains(words), "{words}: {error}");
    assert_eq!(state(s), before, "refusal changed the document: {error}");
}
fn rect(s: &mut Session, w: Num, h: f64) -> Id {
    let sk = s.sketch_create(&xy(), None).unwrap();
    let spec: RectSpec = serde_json::from_value(json!({"w": w, "h": h})).unwrap();
    s.sketch_rectangle(sk, &spec).unwrap();
    sk
}
fn extrude(s: &mut Session, args: serde_json::Value) -> Id {
    let args: Extrude = serde_json::from_value(args).unwrap();
    let (id, report) = s.extrude(&args).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    id
}
fn top_face(s: &mut Session, body: Id) -> TopoId {
    s.topology(Some(body.into()), false).unwrap().faces.iter().find(|f| f.normal.is_some_and(|n| n[2] > 0.99)).unwrap().id
}
fn file(name: &str, text: &str) -> PathBuf {
    let path = crate::scratch::path(name);
    std::fs::write(&path, text).unwrap();
    path
}
fn square_dxf(name: &str, size: f64) -> PathBuf {
    file(name, &format!("0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n{size}\n20\n0\n10\n{size}\n20\n{size}\n10\n0\n20\n{size}\n0\nENDSEC\n0\nEOF\n"))
}
const PLATE_DXF: &str = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n40\n20\n0\n10\n40\n20\n20\n10\n0\n20\n20\n0\nCIRCLE\n8\n0\n10\n20\n20\n10\n40\n5\n0\n";
fn import(s: &mut Session, path: &std::path::Path, name: Option<&str>, scale: Num) -> Result<SketchImportResult> {
    s.sketch_import(path, None, &xy(), name, &scale)
}

/// golden_projections::engine_projection_api_projects_face_outline_and_is_idempotent: 4 lines 30, 30, 40, 40.
#[test]
fn face_outline_projection_is_associative_idempotent_and_undoable() {
    let mut s = Session::new_part().unwrap();
    let profile = rect(&mut s, n(40.0), 30.0);
    let body = extrude(&mut s, json!({"sketch": profile, "height": 10, "op": "new_body"}));
    let top = top_face(&mut s, body);
    let hosted = s.sketch_create(&PlaneRef::Face { body: body.into(), face: top }, None).unwrap();
    let before = state(&s);
    let result = s.sketch_project(hosted, body, &[ProjSource::Face(top)]).unwrap().0;
    assert_eq!(result.projections.len(), 1);
    assert_eq!(result.entities.len(), 4);
    assert_eq!(result.points.len(), 4, "the outline shares its corners");
    let detail = s.sketch_detail(hosted).unwrap();
    let mut lengths: Vec<f64> = detail
        .entities
        .iter()
        .filter(|e| result.entities.contains(&e.id))
        .map(|e| {
            let [a, b] = e.points.as_slice() else { panic!("outline edge should be a line") };
            let a = detail.points.iter().find(|p| p.id == *a).unwrap();
            let b = detail.points.iter().find(|p| p.id == *b).unwrap();
            (a.x - b.x).hypot(a.y - b.y)
        })
        .collect();
    lengths.sort_by(f64::total_cmp);
    for (got, want) in lengths.iter().zip([30.0, 30.0, 40.0, 40.0]) {
        close(*got, want, "outline length");
    }
    let projected: Vec<_> = detail.entities.iter().filter(|e| result.entities.contains(&e.id)).collect();
    assert!(projected.iter().all(|e| e.driven && e.projection_state == Some("attached") && e.projection.is_some()));
    assert!(projected.iter().all(|e| e.geometry.as_ref().is_some_and(|g| g["start"].is_array() && g["end"].is_array())));
    let records = s.sketch_projections(hosted, &result.projections);
    assert_eq!(records.len(), 1);
    assert_eq!((records[0].body, records[0].src), (BodyId::from(body), ProjSource::Face(top)));
    let mut entities = records[0].entities.clone();
    entities.sort_unstable();
    assert_eq!(entities, result.entities);

    // A repeated source reports the record it has, and changes nothing.
    let after = state(&s);
    let repeated = s.sketch_project(hosted, body, &[ProjSource::Face(top), ProjSource::Face(top)]).unwrap().0;
    assert_eq!(repeated, result);
    assert_eq!(state(&s), after, "a duplicate does not change the document");

    // It adds no undo step either (stage 3 review, finding 1): one undo takes the projection back.
    s.undo().unwrap();
    assert_eq!(state(&s), before, "undo takes the projection back");
}

/// golden_projections::engine_projection_api_projects_a_circular_edge_at_the_hole_radius: r = 5.
#[test]
fn circular_edge_projects_at_the_hole_radius_on_a_datum_plane() {
    let mut s = Session::new_part().unwrap();
    let profile = rect(&mut s, n(40.0), 30.0);
    s.sketch_circle(profile, &n(0.0), &n(0.0), &n(10.0), false).unwrap();
    let body = extrude(&mut s, json!({"sketch": profile, "height": 10, "op": "new_body"}));
    let hole = s
        .topology(Some(body.into()), false)
        .unwrap()
        .edges
        .iter()
        .find(|edge| edge.kind == EdgeKind::Circle && edge.radius.is_some_and(|r| (r - 5.0).abs() < 1e-6))
        .unwrap()
        .id;
    let plane = s.plane_offset_tilt(&xy(), &n(10.0), &n(0.0), &n(0.0), &n(0.0), None).unwrap().0;
    let sketch = s.sketch_create(&PlaneRef::Plane(plane), None).unwrap();
    let projection = s.sketch_project(sketch, body, &[ProjSource::Edge(hole)]).unwrap().0;
    let entity = s.sketch_detail(sketch).unwrap().entities.into_iter().find(|e| projection.entities.contains(&e.id)).unwrap();
    assert_eq!(entity.kind, "circle");
    close(entity.r.unwrap(), 5.0, "projected hole radius");
    assert_eq!(entity.geometry.unwrap()["radius"], 5.0);
}

/// golden_projections::parameter_moves_projection_and_independent_cut_in_server_and_app (engine part): the projected
/// edge at x = w/2 follows w 40 -> 60 (the session lays it again as its own history step), and undo brings it back.
#[test]
fn projected_edge_follows_a_parameter_and_undo() {
    let mut s = Session::new_part().unwrap();
    s.param_set("w", &n(40.0)).unwrap();
    let profile = rect(&mut s, Num::Expr("w".into()), 30.0);
    let source = extrude(&mut s, json!({"sketch": profile, "height": 10, "op": "new_body"}));
    let plane = s.plane_offset_tilt(&xy(), &n(10.0), &n(0.0), &n(0.0), &n(0.0), None).unwrap().0;
    let pocket = s.sketch_create(&PlaneRef::Plane(plane), None).unwrap();
    let edge = s
        .topology(Some(source.into()), false)
        .unwrap()
        .edges
        .iter()
        .find(|e| e.a[0] == 20.0 && e.b[0] == 20.0 && e.a[2] == 10.0 && e.b[2] == 10.0)
        .expect("top Y edge at x = w/2")
        .id;
    let projected = s.sketch_project(pocket, source, &[ProjSource::Edge(edge)]).unwrap().0;
    assert_eq!((projected.entities.len(), projected.points.len()), (1, 2));
    let xs = |s: &Session| -> Vec<f64> {
        let detail = s.sketch_detail(pocket).unwrap();
        projected.points.iter().map(|id| detail.points.iter().find(|p| p.id == *id).unwrap().x).collect()
    };
    assert_eq!(xs(&s), vec![20.0, 20.0]);
    s.param_set("w", &n(60.0)).unwrap();
    for x in xs(&s) {
        close(x, 30.0, "projection at w/2");
    }
    s.undo().unwrap();
    assert_eq!(xs(&s), vec![20.0, 20.0], "undo of the edit takes back the laid projection too");
}

/// golden_projections::deleting_projection_source_is_refused_even_with_cascade and
/// session_projection_api_refuses_invalid_selection_without_changes; plus the 0.1.1 refusals the server keeps.
#[test]
fn projection_refusals_change_nothing() {
    let mut s = Session::new_part().unwrap();
    let profile = rect(&mut s, n(40.0), 30.0);
    let body = extrude(&mut s, json!({"sketch": profile, "height": 10, "op": "new_body"}));
    let sketch = s.sketch_create(&xy(), None).unwrap();
    let top = top_face(&mut s, body);
    refused(&mut s, "edge 4294967295 of body", |s| s.sketch_project(sketch, body, &[ProjSource::Edge(TopoId(u32::MAX as u64))]));
    refused(&mut s, "hosted", |s| s.sketch_project(sketch, body, &[ProjSource::Face(top)]));
    refused(&mut s, "resolved to nothing", |s| s.sketch_project(sketch, body, &[]));
    refused(&mut s, "body 999999", |s| s.sketch_project(sketch, 999_999, &[ProjSource::Face(top)]));
    refused(&mut s, "sketch 999999", |s| s.sketch_project(999_999, body, &[ProjSource::Face(top)]));
    let edges: Vec<_> =
        s.topology(Some(body.into()), false).unwrap().edges.iter().filter(|e| e.a[2] == 10.0 && e.b[2] == 10.0).map(|e| e.id).collect();
    let vertical = s
        .topology(Some(body.into()), false)
        .unwrap()
        .edges
        .iter()
        .find(|e| (e.a[0] - e.b[0]).abs() < 1e-9 && (e.a[1] - e.b[1]).abs() < 1e-9)
        .unwrap()
        .id;
    // An edge along the sketch normal lays no curve: refused in 0.1.1's words (0.2 itself would keep an empty record).
    refused(&mut s, "yielded no geometry", |s| s.sketch_project(sketch, body, &[ProjSource::Edge(vertical)]));
    s.sketch_project(sketch, body, &[ProjSource::Edge(edges[0])]).unwrap();
    for cascade in [false, true] {
        refused(&mut s, &format!("({sketch}); delete those sketches first"), |s| s.feature_delete(body, cascade));
    }
    s.feature_delete(sketch, true).unwrap();
    s.feature_delete(body, false).unwrap();
    assert!(s.result_bodies().is_empty());
}

/// 0.1.1 refused a body built after the sketch ("must be built above the sketch"); QymCAD 0.2 takes it (qymcad-ops
/// sketch/check.rs `projection`: a sketch is no step of the history), and the server follows the app.
#[test]
fn a_sketch_made_before_its_source_takes_the_projection() {
    let mut s = Session::new_part().unwrap();
    let early = s.sketch_create(&xy(), None).unwrap();
    let profile = rect(&mut s, n(20.0), 10.0);
    let body = extrude(&mut s, json!({"sketch": profile, "height": 10, "op": "new_body"}));
    let before = state(&s);
    let edge = s.topology(Some(body.into()), false).unwrap().edges.iter().find(|e| e.a[2] == 10.0 && e.b[2] == 10.0).unwrap().id;
    let projected = s.sketch_project(early, body, &[ProjSource::Edge(edge)]).unwrap().0;
    assert_eq!(projected.entities.len(), 1);
    let detail = s.sketch_detail(early).unwrap();
    assert!(detail.entities.iter().all(|e| e.driven && e.projection_state == Some("attached")));
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
    s.undo().unwrap();
    assert_eq!(state(&s), before);
}

/// golden_sketch_import::dxf_import_preserves_circle_reports_text_and_extrudes: (800 - 25 pi) * 3.
#[test]
fn dxf_import_preserves_circle_reports_text_and_extrudes() {
    let mut s = Session::new_part().unwrap();
    let path = file("import-golden.dxf", &format!("{PLATE_DXF}TEXT\n8\n0\n10\n2\n20\n2\n40\n1\n1\nignored\n0\nENDSEC\n0\nEOF\n"));
    let before = state(&s);
    let r = import(&mut s, &path, Some("dxf"), n(1.0)).unwrap();
    assert_eq!(r.format, SketchImportFormat::Dxf);
    assert_eq!((r.name.as_str(), r.scale), ("dxf", 1.0));
    assert_eq!(r.entities["circle"], 1);
    assert_eq!(r.entities["line"], 4);
    assert!(r.skipped.iter().any(|(kind, count)| kind == "TEXT" && *count == 1), "{:?}", r.skipped);
    assert!(r.contours.iter().any(|c| c.parent.is_none()));
    assert_eq!(s.sketch_detail(r.sketch).unwrap().summary.contours, r.contours);
    let body = extrude(&mut s, json!({"sketch": r.sketch, "profiles_at": [[1, 1]], "height": 3, "op": "new_body"}));
    let volume = s.result_bodies().iter().find(|b| b.id == body).unwrap().volume.unwrap();
    close(volume, (800.0 - PI * 25.0) * 3.0, "DXF volume");
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(state(&s), before, "undo takes the import back");
}

/// golden_sketch_import::scale_is_evaluated_once_and_svg_flips_y_and_uses_px_units and dxf_scale_exact.
#[test]
fn scale_is_evaluated_once_and_svg_flips_y_and_uses_px_units() {
    let mut s = Session::new_part().unwrap();
    s.param_set("k", &n(2.0)).unwrap();
    let r = import(&mut s, &square_dxf("scale.dxf", 10.0), None, Num::Expr("k".into())).unwrap();
    assert_eq!((r.scale, r.name.as_str()), (2.0, "DXF sketch"));
    let before = s.sketch_detail(r.sketch).unwrap();
    s.param_set("k", &n(3.0)).unwrap();
    let after = s.sketch_detail(r.sketch).unwrap();
    assert_eq!(before.points.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>(), after.points.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>());
    let svg = file(
        "units.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96" viewBox="0 0 96 96"><path d="M 0 0 L 96 0 L 96 96 L 0 96 Z"/></svg>"#,
    );
    let r = import(&mut s, &svg, None, n(1.0)).unwrap();
    assert_eq!(r.name, "SVG sketch");
    let d = s.sketch_detail(r.sketch).unwrap();
    assert!(d.points.iter().any(|p| (p.x - 25.4).abs() < 1e-12), "{:?}", d.points);
    assert!(d.points.iter().any(|p| (p.y - 25.4).abs() < 1e-12), "{:?}", d.points);

    let r = import(&mut s, &square_dxf("scaled.dxf", 10.0), None, n(2.5)).unwrap();
    let d = s.sketch_detail(r.sketch).unwrap();
    for expected in [(0.0, 0.0), (25.0, 0.0), (25.0, 25.0), (0.0, 25.0)] {
        assert!(
            d.points.iter().any(|p| (p.x - expected.0).abs() < 1e-9 && (p.y - expected.1).abs() < 1e-9),
            "missing scaled corner {expected:?}: {:?}",
            d.points
        );
    }
}

/// golden_sketch_import::import_refusals_are_atomic, import_refuses_file_over_16_mib and
/// valid_import_just_under_limit_succeeds.
#[test]
fn import_refusals_are_atomic() {
    let mut s = Session::new_part().unwrap();
    let path = square_dxf("refusal-seed.dxf", 10.0);
    import(&mut s, &path, None, n(1.0)).unwrap();
    for (name, scale) in [("zero", n(0.0)), ("negative", n(-1.0)), ("nan", Num::Value(f64::NAN))] {
        // 0.1.1 asserted "scale" or "finite"; NaN is refused by the evaluator ("number NaN is not finite").
        refused(&mut s, if name == "nan" { "finite" } else { "scale must be finite and positive" }, |s| {
            import(s, &path, Some(name), scale)
        });
    }
    let empty = file("empty.dxf", "0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n");
    refused(&mut s, "no curves", |s| import(s, &empty, Some("empty"), n(1.0)));
    let unknown = file("unknown.dat", "not an import");
    refused(&mut s, "format", |s| import(s, &unknown, Some("unknown"), n(1.0)));
    refused(&mut s, "cannot read", |s| import(s, std::path::Path::new("missing.dxf"), None, n(1.0)));
    refused(&mut s, "interpreted as an id", |s| import(s, &path, Some("12"), n(1.0)));
    // QymCAD 0.2 lays a drawing on a face (0.1.1 refused every face); a face of no body is refused.
    refused(&mut s, "body 1 (slot 0)", |s| {
        s.sketch_import(&path, None, &PlaneRef::Face { body: 1.into(), face: TopoId(1) }, None, &n(1.0))
    });

    let huge = crate::scratch::path("huge-import.dxf");
    let mut bytes = vec![b' '; 16 * 1024 * 1024 + 1];
    bytes[..12].copy_from_slice(b"0\nSECTION\n2\n");
    std::fs::write(&huge, bytes).unwrap();
    refused(&mut s, "16 MiB", |s| import(s, &huge, None, n(1.0)));
    std::fs::remove_file(huge).unwrap();

    let near = crate::scratch::path("near-limit.dxf");
    let mut bytes = b"0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n0\n0\nENDSEC\n0\nEOF\n".to_vec();
    bytes.resize(16 * 1024 * 1024, b' ');
    std::fs::write(&near, bytes).unwrap();
    let imported = import(&mut s, &near, None, n(1.0)).unwrap();
    assert_eq!(imported.entities.get("line"), Some(&1));
    std::fs::remove_file(near).unwrap();
}

/// QymCAD 0.2 lays a drawing on a planar face, as the app's import does (0.1.1 refused: "base and datum planes
/// only"): the sketch stands on the top of a 40 x 30 x 5 block, and a 10 mm square extruded 2 from it adds 200 mm³
/// above z = 5. One undo takes the import back.
#[test]
fn a_drawing_lands_on_a_face_and_stands_on_it() {
    let mut s = Session::new_part().unwrap();
    let base = rect(&mut s, n(40.0), 30.0);
    let body = extrude(&mut s, json!({"sketch": base, "height": 5}));
    let face = top_face(&mut s, body);
    let before = state(&s);
    let path = square_dxf("on-face.dxf", 10.0);
    let r = s.sketch_import(&path, None, &PlaneRef::Face { body: body.into(), face }, Some("on top"), &n(1.0)).unwrap();
    assert_eq!(r.entities["line"], 4);
    let frame = s.sketch_detail(r.sketch).unwrap().summary.world_frame.expect("the face resolves");
    close(frame.origin[2], 5.0, "the sketch stands at the top face");
    close(frame.normal[2], 1.0, "facing +z");
    extrude(&mut s, json!({"sketch": r.sketch, "height": 2}));
    let bodies = s.result_bodies();
    assert_eq!(bodies.len(), 1, "the boss joins the block");
    let b = &bodies[0];
    close(b.volume.unwrap(), 40.0 * 30.0 * 5.0 + 200.0, "block and boss");
    close(b.bbox[5], 7.0, "boss top");
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(state(&s), before, "undo takes the import back");
}

/// golden_sketch_import::svg_rect_circle_text_exact: 30 x 10 mm, CAD-up, no circle.
#[test]
fn svg_rect_circle_text_exact() {
    let svg = file(
        "exact.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="30mm" height="10mm" viewBox="0 0 30 10"><path d="M0 0 L30 0 L30 10 L0 10 Z"/><circle cx="15" cy="5" r="2"/><text x="1" y="2">ignored</text></svg>"#,
    );
    let mut s = Session::new_part().unwrap();
    let r = import(&mut s, &svg, None, n(1.0)).unwrap();
    let d = s.sketch_detail(r.sketch).unwrap();
    let xs: Vec<f64> = d.points.iter().map(|p| p.x).collect();
    let ys: Vec<f64> = d.points.iter().map(|p| p.y).collect();
    let span = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max) - v.iter().copied().fold(f64::INFINITY, f64::min);
    assert!((span(&xs) - 30.0).abs() < 1e-6, "SVG width {}", span(&xs));
    assert!((span(&ys) - 10.0).abs() < 2e-6, "SVG height {}", span(&ys));
    assert!(d.points.iter().any(|p| p.x.abs() < 1e-5 && (p.y - 10.0).abs() < 1e-5), "SVG top-left is CAD-up: {:?}", d.points);
    assert_eq!(d.entities.iter().filter(|e| e.kind == "circle").count(), 0);
    assert!(d.entities.iter().any(|e| e.kind == "spline" || e.kind == "line"));
    assert!(r.skipped.is_empty(), "SVG text is ignored by the pinned importer: {:?}", r.skipped);
}

/// golden_sketch_import::imported_square_pattern_move_extrude (pattern and extrude) and
/// imported_profile_app_path_height_edit (engine path): 1200 and (800 - 25 pi) * 3 -> * 5, also after save and open.
#[test]
fn imported_profiles_pattern_extrude_and_follow_a_height_edit() {
    let mut s = Session::new_part().unwrap();
    let r = import(&mut s, &square_dxf("pattern.dxf", 10.0), None, n(1.0)).unwrap();
    let source: Vec<Id> = s.sketch_detail(r.sketch).unwrap().entities.iter().map(|e| e.id).collect();
    let kind = SketchPatternKind::Linear { count: n(3.0), dx: n(15.0), dy: n(0.0), count2: None, dx2: None, dy2: None };
    s.sketch_pattern_create(r.sketch, &source, &kind).unwrap();
    let body = extrude(&mut s, json!({"sketch": r.sketch, "height": 4, "op": "new_body"}));
    close(s.result_bodies().iter().find(|b| b.id == body).unwrap().volume.unwrap(), 1200.0, "patterned square volume");

    let mut s = Session::new_part().unwrap();
    s.param_set("h", &n(3.0)).unwrap();
    let r = import(&mut s, &file("profile.dxf", &format!("{PLATE_DXF}ENDSEC\n0\nEOF\n")), None, n(1.0)).unwrap();
    let body = extrude(&mut s, json!({"sketch": r.sketch, "height": "h", "op": "new_body"}));
    let volume = |s: &Session| s.result_bodies().iter().find(|b| b.id == body).unwrap().volume.unwrap();
    close(volume(&s), (800.0 - PI * 25.0) * 3.0, "imported profile initial volume");
    let path = crate::scratch::path("imported-profile.qcad");
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    let (mut loaded, report) = Session::open(&path).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    let result = loaded.param_set("h", &n(5.0)).unwrap();
    assert!(result.errors.is_empty(), "{result:?}");
    close(volume(&loaded), (800.0 - PI * 25.0) * 5.0, "imported profile engine height edit");
}

/// Brief decision 5, engine half: only a regular font file of at most 64 MiB is read.
#[test]
fn font_reads_only_regular_files_up_to_64_mib() {
    let mut s = Session::new_part().unwrap();
    let sketch = s.sketch_create(&xy(), None).unwrap();
    let spec = |path: &std::path::Path| TextSpec {
        text: "A".into(),
        at: [0.0, 0.0],
        height: 10.0,
        angle: 0.0,
        font: Some(TextFont { path: path.to_str().unwrap().into(), index: 0 }),
        construction: false,
    };
    let folder = crate::scratch::path("font-folder.ttf");
    std::fs::create_dir_all(&folder).unwrap();
    refused(&mut s, "is not a regular file", |s| s.sketch_edit(sketch, |s| s.sketch_text(sketch, &spec(&folder))));
    let huge = crate::scratch::path("huge-font.ttf");
    std::fs::File::create(&huge).unwrap().set_len(64 * 1024 * 1024 + 1).unwrap();
    refused(&mut s, "64 MiB", |s| s.sketch_edit(sketch, |s| s.sketch_text(sketch, &spec(&huge))));
    std::fs::remove_file(huge).unwrap();
    let arial = std::path::Path::new(TextFont::DEFAULT_PATH);
    s.sketch_edit(sketch, |s| s.sketch_text(sketch, &spec(arial))).unwrap();
    assert_eq!(s.sketch_detail(sketch).unwrap().summary.texts.len(), 1);
}
