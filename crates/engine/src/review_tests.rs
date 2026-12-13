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
