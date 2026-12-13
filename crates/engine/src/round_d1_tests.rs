//! Round D1, cases only the app makes: a Part placed by a pattern of components (R5-11).

use crate::assembly::PartRef;
use crate::session::Session;
use qymcad_doc::{CompPatternLayout, CompRow, CompRows, CopiesMade, Value};
use qymcad_math::Unit3;
use qymcad_ops::{AssemblyOp, CompPatternSpec, OpRequest};

/// R5-11: a copy laid by a pattern of components stands where the pattern lays it, whatever placement is stored for
/// it; a part_place of it would report a move that did not happen. It is refused before anything is written.
#[test]
fn a_part_a_component_pattern_lays_is_not_placed() {
    let mut s = Session::new_part().unwrap();
    let part = s.native.read().context().active().unwrap();
    let sk = s.sketch_create(&crate::PlaneRef::Base(crate::BaseName::XY), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(serde_json::json!({"cx":0,"cy":0,"w":10,"h":10})).unwrap()).unwrap();
    s.extrude(&serde_json::from_value(serde_json::json!({"sketch":sk,"height":5,"op":"new_body"})).unwrap()).unwrap();
    let row = |count: f64| CompRow { direction: Unit3::X, step: Value::literal(30.0), count: Value::literal(count), along: None };
    let layout = CompPatternLayout::Linear(Box::new(CompRows { first: row(3.0), second: row(1.0), third: row(1.0) }));
    let spec = CompPatternSpec { pattern: None, source: part, layout, made: CopiesMade::Clones };
    s.edit_group("test", serde_json::Value::Null, |s| s.assembly_run(&OpRequest::Assembly(AssemblyOp::Pattern(spec)))).unwrap();
    let copy = s.native.read().doc().comp_patterns().iter().next().unwrap().copies[0];
    let world = |s: &Session| s.placements().into_iter().find(|p| p["id"] == copy.raw()).unwrap()["world_transform"].clone();
    let before = world(&s);
    let undo_depth = s.native.read().names().undo.len();
    match s.part_place(&PartRef::Id(copy.raw()), [0.0, 100.0, 0.0], None) {
        Err(error) => {
            let error = error.to_string();
            assert!(error.contains("pattern") && error.contains("unchanged"), "{error}");
            assert_eq!(s.native.read().names().undo.len(), undo_depth, "no step is left");
        }
        Ok(placed) => assert_ne!(world(&s), before, "part_place reported {placed} but the Part did not move"),
    }
    assert_eq!(world(&s), before);
}
