//! Review of steps 2 and 3 (`docs/port-0.2/STAGE3-REVIEW-FIXES.md`): findings that need the native document or a
//! test-only fault to be reproduced.

use crate::session::faults;
use crate::*;
use qymcad_doc::{EntityUse, ProjectionFollow};
use qymcad_ops::{EdgeRef, OpRequest, ProjSource as NativeSource, ProjectInto, SketchOp};
use serde_json::json;

fn xy() -> PlaneRef {
    PlaneRef::Base(BaseName::XY)
}

/// A w x 20 x 10 block from sketch "Profile"; its body.
fn block(s: &mut Session) -> Id {
    s.param_set("w", &20.0.into()).unwrap();
    let sketch = s.sketch_create(&xy(), Some("Profile")).unwrap();
    s.sketch_rectangle(sketch, &serde_json::from_value(json!({"w": "w", "h": 20})).unwrap()).unwrap();
    s.extrude(&serde_json::from_value(json!({"sketch": sketch, "height": 10})).unwrap()).unwrap().0
}

fn sketch_rec(s: &Session, id: qymcad_doc::Id<qymcad_doc::SketchRec>) -> qymcad_doc::SketchRec {
    s.native.read().doc().sketch(id).expect("sketch").clone()
}

/// The x of the points of one projection record.
fn xs(s: &Session, sketch: Id, projection: Id) -> Vec<f64> {
    let id = s.sketch_id(sketch).unwrap();
    let rec = sketch_rec(s, id);
    let record = rec.projections.iter().find(|p| p.id.raw() == projection).expect("projection record");
    let detail = s.sketch_detail(sketch).unwrap();
    record.points.iter().map(|p| detail.points.iter().find(|q| q.id == p.raw()).expect("projected point").x).collect()
}

/// Finding 5: a fixed projection of the same edge (as the app lays one) is not taken for the associative one asked
/// for: a new associative record is made, and it follows the body while the fixed one stays.
#[test]
fn f5_a_fixed_projection_of_the_edge_is_not_the_associative_one_asked_for() {
    let mut s = Session::new_part().unwrap();
    let body = block(&mut s);
    let edge = s
        .topology(Some(body.into()), false)
        .unwrap()
        .edges
        .into_iter()
        .find(|e| e.a[0] == 10.0 && e.b[0] == 10.0 && e.a[2] == 10.0 && e.b[2] == 10.0)
        .expect("the right top edge")
        .id;
    let sketch = s.sketch_create(&xy(), Some("Projected")).unwrap();
    let id = s.sketch_id(sketch).unwrap();
    let key = s.body_key(body.into()).unwrap();
    let fixed = ProjectInto {
        sketch: id,
        source: NativeSource::Edges(vec![EdgeRef { body: key.into(), edges: crate::topology::one_pick(edge) }]),
        follow: ProjectionFollow::Fixed,
        usage: EntityUse::Geometry,
    };
    s.edit(&OpRequest::Sketch(SketchOp::Project(fixed)), "sketch_project", serde_json::Value::Null).unwrap();
    let held = sketch_rec(&s, id).projections.iter().map(|p| p.id.raw()).collect::<Vec<_>>();
    assert_eq!(held.len(), 1);
    let (made, _) = s.sketch_project(sketch, body, &[ProjSource::Edge(edge)]).unwrap();
    assert_eq!(made.projections.len(), 1);
    assert!(!held.contains(&made.projections[0]), "the fixed record was reported as the projection asked for");
    let rec = sketch_rec(&s, id);
    let record = rec.projections.iter().find(|p| p.id.raw() == made.projections[0]).unwrap();
    assert_eq!(record.follow, ProjectionFollow::Associative);
    let near = |got: Vec<f64>, x: f64| assert!(got.len() == 2 && got.iter().all(|g| (g - x).abs() < 1e-9), "{got:?} vs {x}");
    near(xs(&s, sketch, made.projections[0]), 10.0);
    // The body grows: the associative projection follows it, the fixed one stays where it was laid.
    s.param_set("w", &30.0.into()).unwrap();
    near(xs(&s, sketch, made.projections[0]), 15.0);
    near(xs(&s, sketch, held[0]), 10.0);
    // Asked again, the associative record is the one reported and nothing new is made.
    let (again, _) = s.sketch_project(sketch, body, &[ProjSource::Edge(edge)]).unwrap();
    assert_eq!(again.projections, made.projections);
    assert_eq!(sketch_rec(&s, id).projections.len(), 2);
}

/// A DXF of `lines` short lines, big enough that the app's read is still running when a short wait gives up.
fn many_lines(name: &str, lines: usize) -> std::path::PathBuf {
    let mut text = String::from("0\nSECTION\n2\nENTITIES\n");
    for i in 0..lines {
        let y = i as f64 * 0.5;
        text.push_str(&format!("0\nLINE\n8\n0\n10\n0\n20\n{y}\n11\n10\n21\n{y}\n"));
    }
    text.push_str("0\nENDSEC\n0\nEOF\n");
    let path = crate::test_scratch::path(name);
    std::fs::write(&path, text).unwrap();
    path
}

/// Finding 6: when the wait for the app's read gives up, the read is let go: its late result asks nothing.
#[test]
fn f6_a_read_given_up_on_is_let_go_and_asks_nothing_later() {
    let path = many_lines("review-f6-late.dxf", 2_000);
    let mut s = Session::new_part().unwrap();
    let sketches = s.native.read().doc().sketches().len();
    faults::set_read_wait_fails(true);
    let result = s.sketch_import(&path, None, &xy(), Some("late"), &Num::Value(1.0));
    faults::set_read_wait_fails(false);
    assert!(result.is_err(), "the wait gave up, so the call fails");
    // Let the read run to its end and land.
    s.settle().unwrap();
    assert!(s.native.read().pending().is_none(), "a late read left a question: {:?}", s.native.read().pending().map(|p| p.question()));
    assert_eq!(s.native.read().doc().sketches().len(), sketches, "nothing landed");
    assert!(!s.history_is_broken());
    std::fs::remove_file(path).unwrap();
}

/// Finding 7: a reply field that fails to be read fails the call before it is kept: the document is as it was.
#[test]
fn f7_a_failing_reply_read_takes_the_edit_back() {
    let mut s = Session::new_part().unwrap();
    let sketch = s.sketch_create(&xy(), Some("s")).unwrap();
    let rect = s.sketch_rectangle(sketch, &serde_json::from_value(json!({"w": 2, "h": 2})).unwrap()).unwrap();
    let path = crate::test_scratch::path("review-f7.dxf");
    std::fs::write(&path, "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n0\n0\nENDSEC\n0\nEOF\n").unwrap();
    s.settle().unwrap();
    let key = s.native.read().head().key;
    let undo = s.native.read().names().undo.len();
    let detail = s.sketch_detail(sketch).unwrap();
    let kind = SketchPatternKind::Linear { count: 2.0.into(), dx: 5.0.into(), dy: 0.0.into(), count2: None, dx2: None, dy2: None };
    faults::set_detail_fails(true);
    let pattern = s.sketch_pattern_create(sketch, &rect, &kind);
    let import = s.sketch_import(&path, None, &xy(), Some("drawing"), &Num::Value(1.0));
    faults::set_detail_fails(false);
    assert!(pattern.is_err() && import.is_err(), "{pattern:?} {import:?}");
    assert_eq!(s.native.read().head().key, key, "a failed call left its edit");
    assert_eq!(s.native.read().names().undo.len(), undo);
    assert_eq!(s.sketch_detail(sketch).unwrap(), detail);
    assert_eq!(s.native.read().doc().sketches().len(), 1, "no drawing landed");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn review2_history_budget_rolls_back_calls_and_batches_without_losing_undo() {
    for batch in [false, true] {
        let mut s = Session::new_part().unwrap();
        s.param_set("kept", &1.0.into()).unwrap();
        let key = s.native.read().head().key;
        let depth = s.native.read().names().undo.len();
        s.history.step_limit = Some(2);
        let steps = |s: &mut Session| {
            s.param_set("first", &2.0.into())?;
            s.param_set("second", &3.0.into())?;
            Ok(())
        };
        let rejected = if batch {
            let mut snapshot = s.begin_tool_edit().unwrap();
            snapshot.record_call("batch", json!({"steps":[{},{}]}));
            let result = steps(&mut s);
            s.finish_tool_edit(snapshot, result.is_ok()).unwrap();
            result
        } else {
            s.edit_group("test_multi_step", json!(null), steps)
        };
        assert!(rejected.unwrap_err().to_string().contains("native history step budget exhausted"));
        assert_eq!(s.native.read().head().key, key);
        assert_eq!(s.native.read().names().undo.len(), depth);
        assert_eq!(s.params().len(), 1);
        assert_eq!(s.undo().unwrap().call.unwrap().tool, "param_set");
        assert!(s.params().is_empty());
    }
}

fn tube(s: &mut Session, base: f64) -> Id {
    let mut sections = Vec::new();
    for dist in [base, base + 10.] {
        let plane = s.plane_offset_tilt(&xy(), &dist.into(), &0.0.into(), &0.0.into(), &0.0.into(), None).unwrap().0;
        let sketch = s.sketch_create(&PlaneRef::Plane(plane), None).unwrap();
        s.sketch_rectangle(sketch, &serde_json::from_value(json!({"w":20,"h":16})).unwrap()).unwrap();
        sections.push(LoftSection { sketch, profile: None });
    }
    s.loft(&Loft { sections, ruled: true, op: Op::NewBody, target: None, surface: true, name: Some("tube".into()) }).unwrap().0
}

fn positive_x() -> Sel {
    Sel::Facing { dir: [1., 0., 0.], tol_deg: 1. }
}

#[test]
fn review2_inward_thickening_welds_one_solid_and_keeps_the_sheet() {
    let mut s = Session::new_part().unwrap();
    let sketch = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sketch, &serde_json::from_value(json!({"w":40,"h":40})).unwrap()).unwrap();
    s.extrude(&serde_json::from_value(json!({"sketch":sketch,"height":10})).unwrap()).unwrap();
    let sheet = tube(&mut s, 10.);
    let before = s.result_bodies().into_iter().find(|b| b.id == sheet).unwrap();
    let (plate, report) = s.thicken(Some(sheet.into()), &positive_x(), &(-1.0).into(), None).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(report.bodies.len(), 2);
    let unchanged = report.bodies.iter().find(|b| b.id == sheet).unwrap();
    assert_eq!(unchanged, &before);
    let solid = report.bodies.iter().find(|b| b.id == plate).unwrap();
    assert!((solid.volume.unwrap() - 16680.).abs() < 1e-6, "{solid:?}");
    for (got, expected) in solid.bbox.iter().zip([-20., -20., 0., 20., 20., 20.]) {
        assert!((got - expected).abs() < 1e-6, "{solid:?}");
    }
    let key = s.body_key(plate.into()).unwrap();
    assert_eq!(s.shells[&key], (1, 1), "native shell and connected solid counts");
}

#[test]
fn review2_inward_sheet_thickness_allows_rollback_and_suppress() {
    let mut s = Session::new_part().unwrap();
    let sheet = tube(&mut s, 0.);
    s.thicken(Some(sheet.into()), &positive_x(), &(-1.0).into(), None).unwrap();
    let before = s.result_bodies();
    let out = s.history_rollback(None, Some("start")).unwrap();
    assert!(out.rebuild.bodies.is_empty());
    assert!(out.rebuild.errors.is_empty());
    s.history_rollback(None, Some("end")).unwrap();
    assert_eq!(s.result_bodies(), before);
    let suppressed = s.feature_suppress(sheet, true).unwrap();
    assert!(suppressed.rebuild.bodies.is_empty());
    assert!(suppressed.rebuild.errors.is_empty());
    s.undo().unwrap();
    assert_eq!(s.result_bodies(), before);
}

#[test]
fn review2_thickening_a_sheet_in_a_mesh_part_creates_an_independent_plate() {
    use qymcad_ops::{ImportScale, Imported, LandImport, LandOp, MeshPieceRead, MeshTree, SourceFile};
    use qymcad_session::{ContextChange, Navigated};
    let mut s = Session::new_part().unwrap();
    let root = s.native.read().doc().root();
    // A native embedded OBJ piece, as in an opened document with a mesh as the Part's body.
    let bytes = b"v 30 0 0\nv 32 0 0\nv 30 2 0\nf 1 2 3\n";
    let import = OpRequest::Land(LandOp::Import(LandImport {
        source: SourceFile { file_name: "triangle.obj".into(), extension: "obj".into(), bytes: bytes.as_slice().into(), side: vec![] },
        imported: Imported::Mesh(MeshTree {
            pieces: vec![MeshPieceRead {
                name: Some("triangle".into()),
                place: qymcad_math::Placement::IDENTITY,
                item: qymcad_doc::SourceItem { index: 0 },
                colour: None,
                triangles: None,
            }],
        }),
        scale: ImportScale::AsFile,
        into: root,
        shown: Default::default(),
    }));
    let made = s.edit(&import, "test_import", json!(null)).unwrap();
    let part = made.iter().find_map(|id| if let qymcad_doc::AnyId::Component(part) = id { Some(*part) } else { None }).unwrap();
    s.native.navigate(ContextChange::Leave);
    assert_eq!(s.native.navigate(ContextChange::Enter(part)), Navigated::Moved);
    let sheet = tube(&mut s, 0.);
    let mesh = s.native.read().derived().part_body(part).unwrap();
    assert_eq!(s.native.read().derived().body(mesh).unwrap().sheet, qymcad_rebuild::Sheetness::Mesh);
    let (_, report) = s.thicken(Some(sheet.into()), &positive_x(), &(-1.0).into(), None).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(report.bodies.len(), 3);
    assert!(report.bodies.iter().any(|b| b.body_id() == mesh.into()));
    assert!(report.bodies.iter().any(|b| b.id == sheet && b.sheet));
    assert!(report.bodies.iter().any(|b| b.volume.is_some_and(|v| (v - 680.).abs() < 1e-6)));
}

#[test]
fn review2_split_trial_timeout_precedes_apply_and_leaves_the_next_trial_free() {
    let mut s = Session::new_part().unwrap();
    let solid = block(&mut s);
    let options = SplitOptions { body: Some(solid.into()), plane: xy(), offset: 5.0.into(), name: None, piece_names: None };
    let before = s.native.read().head().key;
    crate::split::TRIAL_TIMEOUT.with(|limit| limit.set(Some(std::time::Duration::ZERO)));
    let result = s.split(&options);
    crate::split::TRIAL_TIMEOUT.with(|limit| limit.set(None));
    assert!(result.unwrap_err().to_string().contains("preview timed out"));
    assert_eq!(s.native.read().head().key, before);
    let accepted = s.split(&options).unwrap();
    assert_eq!(accepted.pieces.len(), 2);
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "split");
}

#[test]
fn review2_thread_has_an_open_groove_in_the_middle_of_the_stock() {
    use qymcad_math::{AxisLine, Point3, Unit3};
    use qymcad_scene::{DocCurves, Editing, RayStart, SceneCache, SceneInput, SceneRay, ShowRules};
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &0.0.into(), &0.0.into(), &8.0.into(), false).unwrap();
    let rod = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":20})).unwrap()).unwrap().0;
    let rim = Sel::Extreme { axis: Axis::Z, max: false };
    let thread =
        s.thread(Some(rod), &rim, &ThreadOptions { size: Some("M8".into()), length: 20.0.into(), ..ThreadOptions::default() }).unwrap();
    assert!(thread.rebuild.errors.is_empty());
    let body = &thread.rebuild.bodies[0];
    let land = 4. - thread.radial_relief;
    assert!((body.bbox[0] + land).abs() < 0.02 && (body.bbox[3] - land).abs() < 0.02, "{body:?}");
    assert!((body.bbox[2]).abs() < 1e-6 && (body.bbox[5] - 20.).abs() < 1e-6, "{body:?}");

    // Trapezoidal approximation of the ISO groove section, neglecting the rounded root and end chamfers.
    let p = 1.25;
    let depth = 0.613_434 * p + 0.2;
    let half = 0.49 * p;
    let root = half - depth * 30f64.to_radians().tan();
    let removed = std::f64::consts::TAU * (land - depth / 2.) * (half + root) * depth * 20. / p;
    let expected = std::f64::consts::PI * land * land * 20. - removed;
    assert!((body.volume.unwrap() - expected).abs() < 75., "volume {:?}, approximate {expected}", body.volume);

    let read = s.native.read();
    let palette = qymcad_scheme::light();
    let input = SceneInput {
        doc: read.state(),
        derived: read.derived(),
        context: read.context(),
        editing: Editing::Nothing,
        section: None,
        tool_looks: &[],
        show: ShowRules::default(),
        hand: &[],
        palette: &palette,
        curves: &DocCurves::new(read.derived()),
        carried: &[],
    };
    let scene = qymcad_scene::scene_of(&input, &mut SceneCache::default());
    let section: Vec<_> = (0..32)
        .map(|i| {
            let z = 9. + p * f64::from(i) / 32.;
            let ray = SceneRay {
                line: AxisLine { origin: Point3 { x: 6., y: 0., z }, direction: Unit3::X.reversed() },
                start: RayStart::From { t: 0. },
            };
            scene.cast(ray, &|_| true).hit.unwrap()
        })
        .collect();
    let named: std::collections::BTreeSet<_> = section.iter().filter_map(|hit| hit.face).collect();
    assert!(named.len() >= 2, "{named:?}");
    let radii = section.iter().map(|hit| hit.at.x);
    let high = radii.clone().fold(f64::NEG_INFINITY, f64::max);
    let low = radii.fold(f64::INFINITY, f64::min);
    assert!((high - land).abs() < 0.08 && (low - (land - depth)).abs() < 0.14, "groove section radius {low}..{high}");
}
