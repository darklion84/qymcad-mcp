//! Round C of the QymCAD 0.2 port: profiles across a relaid sketch pattern (C1) and the guards against the live
//! defects of the sketch layer. The expected volumes of C1 are the 0.1.1 server's on the same calls.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};
use std::f64::consts::PI;

fn call(r: &mut Registry, tool: &str, args: Value) -> Value {
    let content = r.call(tool, args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
    serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap()
}
/// A refused call: the error, with the document as it was.
fn refused(r: &mut Registry, tool: &str, args: Value) -> String {
    let before = call(r, "doc_info", json!({}));
    let error = r.call(tool, args).unwrap().expect_err("call must be refused");
    assert_eq!(call(r, "doc_info", json!({})), before, "the refusal changed the document: {error}");
    error
}
fn close(actual: f64, expected: f64, what: &str) {
    assert!((actual - expected).abs() <= 1e-3, "{what}: actual {actual}, expected {expected}");
}
fn volume_of(info: &Value, name: &str) -> f64 {
    info["bodies"].as_array().unwrap().iter().find(|b| b["name"] == name).unwrap_or_else(|| panic!("{name}: {info}"))["volume_mm3"]
        .as_f64()
        .unwrap()
}
/// One hole: d 6, depth 5.
const HOLE: f64 = 45.0 * PI;

/// The analysis' minimal chain: a 60 x 20 x 5 plate, a hole pattern of `n` holes `step` apart, cut through it.
fn holes() -> (Registry, Value) {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"step","value":15}));
    call(&mut r, "param_set", json!({"name":"n","value":3}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"plate_sk"}));
    call(&mut r, "sketch_add", json!({"sketch":"plate_sk","entities":[{"type":"rect","cx":30,"cy":10,"w":60,"h":20}]}));
    call(&mut r, "extrude", json!({"sketch":"plate_sk","height":5,"op":"new_body","name":"plate"}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"holes"}));
    let circle = call(&mut r, "sketch_add", json!({"sketch":"holes","entities":[{"type":"circle","cx":10,"cy":10,"d":6}]}));
    let source = json!([circle["created"][0]["circle"]]);
    let pattern =
        call(&mut r, "sketch_pattern", json!({"sketch":"holes","entities":source,"kind":"linear","count":"n","dx":"step","dy":0}));
    call(&mut r, "extrude", json!({"sketch":"holes","height":5,"op":"cut","name":"holes_cut"}));
    (r, pattern["pattern"].clone())
}
/// The volume of the plate and that doc_info has no warning and no error.
fn clean_volume(r: &mut Registry) -> f64 {
    let info = call(r, "doc_info", json!({}));
    assert_eq!(info["warnings"], json!([]), "{info}");
    assert_eq!(info["errors"], json!([]), "{info}");
    volume_of(&info, "holes_cut")
}
fn contour_ids(r: &mut Registry, sketch: &str) -> Vec<u64> {
    let info = call(r, "sketch_info", json!({"sketch":sketch}));
    info["contours"].as_array().unwrap().iter().map(|c| c["id"].as_u64().unwrap()).collect()
}

/// C1: a step edit lays the copies again under new ids (QymCAD 0.2); the cut keeps all three holes (0.1.1: 5575.885),
/// not the source alone (0.2 without the rebinding: 5858.628), and the value restored restores the body.
#[test]
fn c1_a_step_edit_keeps_every_hole_of_the_pattern() {
    let (mut r, _) = holes();
    close(clean_volume(&mut r), 6000.0 - 3.0 * HOLE, "three holes");
    let ids = contour_ids(&mut r, "holes");
    let set = call(&mut r, "param_set", json!({"name":"step","value":16}));
    assert!(set["rebuild"].get("warnings").is_none_or(|w| w == &json!([])), "{set}");
    assert_ne!(contour_ids(&mut r, "holes"), ids, "the copies were laid again");
    close(clean_volume(&mut r), 6000.0 - 3.0 * HOLE, "three holes 16 apart");
    let bbox = |r: &mut Registry| volume_of(&call(r, "doc_info", json!({})), "holes_cut");
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "param_set", "one undo step for the edit");
    close(bbox(&mut r), 6000.0 - 3.0 * HOLE, "undo");
    assert_eq!(contour_ids(&mut r, "holes"), ids, "undo restores the contours");
    call(&mut r, "param_set", json!({"name":"step","value":16}));
    call(&mut r, "param_set", json!({"name":"step","value":15}));
    close(clean_volume(&mut r), 6000.0 - 3.0 * HOLE, "the value restored");
}

/// C1: a count edit takes the copies of the new count up (0.1.1: n 4 → 5434.513, n 2 → 5717.257), back and forth.
#[test]
fn c1_a_count_edit_follows_the_pattern_up_and_down() {
    let (mut r, pattern) = holes();
    for (count, holes) in [(4, 4.0), (2, 2.0), (3, 3.0), (5, 4.0)] {
        // Five holes 15 apart: the fifth (x 70) is off the plate, the cut keeps four.
        let set = call(&mut r, "param_set", json!({"name":"n","value":count}));
        assert!(set["rebuild"].get("errors").is_none_or(|w| w == &json!([])), "{set}");
        close(clean_volume(&mut r), 6000.0 - holes * HOLE, &format!("n = {count}"));
    }
    // The app's own route for a count edit does the same.
    call(&mut r, "sketch_pattern", json!({"sketch":"holes","pattern":pattern,"kind":"linear","count":3,"dx":"step","dy":0}));
    close(clean_volume(&mut r), 6000.0 - 3.0 * HOLE, "sketch_pattern count 3");
}

/// C1: a batch is one undo step with the rebinding inside it; a batch that fails after the edit rolls it back whole;
/// the rebound file saves and opens without warnings.
#[test]
fn c1_batch_undo_and_save_open_keep_the_rebound_profile() {
    let (mut r, _) = holes();
    let before = call(&mut r, "doc_info", json!({}));
    let steps = json!({"steps":[
        {"tool":"param_set","args":{"name":"n","value":4}},
        {"tool":"param_set","args":{"name":"step","value":14}}
    ]});
    call(&mut r, "batch", steps);
    close(clean_volume(&mut r), 6000.0 - 4.0 * HOLE, "batch n 4, step 14");
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "batch");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
    let error = refused(
        &mut r,
        "batch",
        json!({"steps":[
            {"tool":"param_set","args":{"name":"n","value":4}},
            {"tool":"extrude","args":{"sketch":"missing","height":2}}
        ]}),
    );
    assert!(error.contains("step 2"), "{error}");
    call(&mut r, "param_set", json!({"name":"n","value":4}));
    let path = crate::scratch::path("qymcad-round-c-rebound.qcad");
    call(&mut r, "doc_save", json!({"path":path}));
    let mut reopened = Registry::new();
    call(&mut reopened, "doc_open", json!({"path":path}));
    std::fs::remove_file(&path).unwrap();
    close(clean_volume(&mut reopened), 6000.0 - 4.0 * HOLE, "reopened");
    call(&mut reopened, "param_set", json!({"name":"n","value":3}));
    close(clean_volume(&mut reopened), 6000.0 - 3.0 * HOLE, "reopened, n 3");
}

/// C1: a profile that picks one copy follows that instance; a count that drops the instance is refused (0.1.1:
/// "instance index … no longer exists"), with the document and the history as they were.
#[test]
fn c1_a_picked_copy_follows_its_instance_and_a_count_that_drops_it_is_refused() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"n","value":3}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"pegs"}));
    let circle = call(&mut r, "sketch_add", json!({"sketch":"pegs","entities":[{"type":"circle","cx":0,"cy":0,"d":6}]}));
    let source = json!([circle["created"][0]["circle"]]);
    call(&mut r, "sketch_pattern", json!({"sketch":"pegs","entities":source,"kind":"linear","count":"n","dx":20,"dy":0}));
    let peg = call(&mut r, "extrude", json!({"sketch":"pegs","profiles_at":[[40,0]],"height":5,"op":"new_body","name":"peg"}));
    let bbox = |r: &mut Registry| {
        let info = call(r, "doc_info", json!({}));
        info["bodies"].as_array().unwrap().iter().find(|b| b["name"] == "peg").unwrap()["bbox"].clone()
    };
    assert_eq!(bbox(&mut r), json!([37.0, -3.0, 0.0, 43.0, 3.0, 5.0]), "{peg}");
    call(&mut r, "param_set", json!({"name":"n","value":4}));
    assert_eq!(bbox(&mut r), json!([37.0, -3.0, 0.0, 43.0, 3.0, 5.0]), "still the third peg, alone");
    close(volume_of(&call(&mut r, "doc_info", json!({})), "peg"), HOLE, "one peg");
    let error = refused(&mut r, "param_set", json!({"name":"n","value":2}));
    assert!(error.contains("peg ("), "{error}");
    assert!(error.contains("1 of the 1 contours of this operation would lose their curves"), "{error}");
    assert!(error.contains("QymCAD 0.2 lays the copies of a sketch pattern again with new ids"), "{error}");
    assert!(error.contains("edit refused atomically, the document is unchanged"), "{error}");
    assert!(error.contains("delete the pattern and the operations on it and create them again"), "{error}");
    // The refused edit left no history entry: undo takes back n = 4.
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["arguments"]["value"], 4);
    assert_eq!(bbox(&mut r), json!([37.0, -3.0, 0.0, 43.0, 3.0, 5.0]));
    // In a batch the refusal takes the whole batch back.
    let error = refused(
        &mut r,
        "batch",
        json!({"steps":[{"tool":"param_set","args":{"name":"n","value":5}},{"tool":"param_set","args":{"name":"n","value":2}}]}),
    );
    assert!(error.contains("would lose their curves"), "{error}");
}

/// C1: an explicit removal of a curve of a profile contour leaves the operation short of it (QymCAD 0.2 builds from
/// the rest and warns); it is refused as the pattern case is, with its own reason.
#[test]
fn c1_removing_a_curve_of_a_profile_is_refused() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"two"}));
    let added = call(
        &mut r,
        "sketch_add",
        json!({"sketch":"two","entities":[{"type":"rect","cx":-20,"w":10,"h":10},{"type":"circle","cx":20,"d":10}]}),
    );
    let disc = added["created"][1]["circle"].clone();
    call(&mut r, "extrude", json!({"sketch":"two","height":5,"op":"new_body","name":"two_body"}));
    let error = refused(&mut r, "sketch_remove", json!({"sketch":"two","entity":disc}));
    assert!(error.contains("two_body ("), "{error}");
    assert!(error.contains("1 of the 2 contours of this operation would lose their curves in the sketch"), "{error}");
    assert!(error.contains("removed, made construction or redrawn by this edit"), "{error}");
    assert!(error.contains("edit refused atomically, the document is unchanged"), "{error}");
}

/// C1 with F-140: a count edit under a projection of a copy's edges. The extrusion of the pattern is rebound, but the
/// projection in the other sketch loses its edges: refused, the document as it was.
#[test]
fn c1_a_count_edit_under_a_projection_of_a_copy_is_refused() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"cnt","value":3}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"A"}));
    let square = call(&mut r, "sketch_add", json!({"sketch":"A","entities":[{"type":"rect","cx":3,"cy":0,"w":2,"h":2}]}));
    let source = square["created"][0]["rect_lines"].clone();
    call(&mut r, "sketch_pattern", json!({"sketch":"A","entities":source,"kind":"linear","count":"cnt","dx":10,"dy":0}));
    call(&mut r, "extrude", json!({"sketch":"A","height":2,"op":"new_body","name":"a_body"}));
    let topo = call(&mut r, "topology", json!({"body":"a_body"}));
    let edges: Vec<Value> = topo["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| {
            let x = |p: &Value| p[0].as_f64().unwrap();
            let z = |p: &Value| p[2].as_f64().unwrap();
            (z(&e["a"]) - 2.0).abs() < 1e-6
                && (z(&e["b"]) - 2.0).abs() < 1e-6
                && (11.0..15.0).contains(&x(&e["a"]))
                && (11.0..15.0).contains(&x(&e["b"]))
        })
        .map(|e| e["id"].clone())
        .collect();
    assert_eq!(edges.len(), 4, "{topo}");
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"B"}));
    call(&mut r, "sketch_project", json!({"sketch":"B","body":"a_body","edges":edges}));
    call(&mut r, "extrude", json!({"sketch":"B","height":2,"op":"new_body","name":"b_body"}));
    let error = refused(&mut r, "param_set", json!({"name":"cnt","value":4}));
    assert!(error.contains("B ("), "{error}");
    assert!(error.contains("4 projected curves would lose the body edges they follow and stay where they were"), "{error}");
    assert!(error.contains("QymCAD 0.2 gives the edges new names when a sketch pattern's copies are laid again"), "{error}");
    assert!(error.contains("edit refused atomically, the document is unchanged"), "{error}");
    let info = call(&mut r, "sketch_info", json!({"sketch":"B"}));
    assert!(info["entities"].as_array().unwrap().iter().all(|e| e["projection_state"] == "attached"), "{info}");
}

/// The kind of each face of `body`, by id.
fn face_kinds(r: &mut Registry, body: &Value) -> std::collections::BTreeMap<String, Value> {
    let topo = call(r, "topology", json!({"body":body,"edges":false}));
    topo["faces"].as_array().unwrap().iter().map(|f| (f["id"].as_str().unwrap().to_string(), f["kind"].clone())).collect()
}

/// C10: QymCAD 0.2 judges `facing` by a face's mean mesh normal (`qymcad-rebuild/src/resolve.rs:498-505`), so the
/// rounded rim of a cylinder (a torus face, mean normal +z) and a full cylinder or torus (mean normal noise) could
/// land in `+z`. `facing` keeps planar faces only, as 0.1.1 did in effect.
#[test]
fn c10_facing_selects_planar_faces_only() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    let body = call(&mut r, "primitive", json!({"kind":"cylinder","r":10,"h":10}))["body"].clone();
    let rounded = call(&mut r, "fillet", json!({"body":body,"edges":{"edges_of":{"extreme":"+z"}},"radius":2}));
    let body = rounded["body"].clone();
    let kinds = face_kinds(&mut r, &body);
    assert!(kinds.values().any(|k| k != "plane" && k != "cylinder"), "the rounded rim is a curved face: {kinds:?}");
    for (dir, tol) in [("+z", 5.0), ("-z", 5.0), ("+z", 89.0)] {
        let faces = call(&mut r, "select", json!({"body":body,"faces":{"facing":dir,"tol_deg":tol}}))["faces"].clone();
        let ids: Vec<String> =
            faces.as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap_or_else(|| f.as_str().unwrap()).to_string()).collect();
        assert_eq!(ids.len(), 1, "{dir} within {tol}: one cap, {faces}");
        assert!(ids.iter().all(|id| kinds[id] == "plane"), "{dir}: {faces} of {kinds:?}");
    }
    call(&mut r, "doc_new", json!({}));
    let torus = call(&mut r, "primitive", json!({"kind":"torus","major":20,"minor":5}))["body"].clone();
    match r.call("select", json!({"body":torus,"faces":{"facing":"+z","tol_deg":89}})).unwrap() {
        Ok(content) => {
            let out: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(out["faces"], json!([]), "a torus has no planar face: {out}");
        }
        Err(error) => assert!(error.contains("no") || error.contains("empty"), "{error}"),
    }
}

/// The whole `tools/list` as one string.
fn tool_texts() -> String {
    serde_json::to_string(&Registry::new().list()).unwrap()
}

/// C4 (F-082): QymCAD 0.2 takes one of equally near touching circles without a word (`check.rs` `circle_at`, `min_by`,
/// not public), so the hint's description promises no refusal of a tie.
#[test]
fn c4_the_touching_circle_hint_does_not_promise_to_refuse_a_tie() {
    let texts = tool_texts();
    assert!(!texts.contains("tied solutions are refused"), "stale promise");
    assert!(texts.contains("QymCAD takes the solution nearest it; of equally near ones it takes one without a word"));
}

/// C5 and C8: the server instructions say what QymCAD 0.2 does: trim ties its new ends, extend and break do not
/// (F-083, F-091); sketch-item dimensions take names (stage 3); a rectangle's turn takes no formula.
#[test]
fn c5_c8_the_instructions_say_what_qymcad_0_2_does() {
    let text = qymcad_mcp::instructions("");
    for stale in ["new ends are tied to the curves they lie on", "New sketch-item names are refused", "Ellipse/rectangle turn formulas"] {
        assert!(!text.contains(stale), "stale: {stale}");
    }
    for now in [
        "trim ties its new ends to the curves they lie on; extend and break leave the new end or split point free",
        "Sketch-item dimensions take names too.",
        "Rectangle turn is a number 0..180 degrees",
    ] {
        assert!(text.contains(now), "missing: {now}");
    }
}

/// C7 (F-109): a projection in another Part follows its source Part's placement only when the source rebuilds;
/// `part_place` says so when the placed Part has such consumers, and only then.
#[test]
fn c7_part_place_warns_of_projections_in_other_parts_that_wait_for_a_rebuild() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    let first = call(&mut r, "doc_info", json!({}))["active_component"].as_u64().unwrap();
    call(&mut r, "rename", json!({"target":{"part":first},"name":"A"}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"stock"}));
    call(&mut r, "sketch_add", json!({"sketch":"stock","entities":[{"type":"rect","cx":0,"cy":0,"w":10,"h":10}]}));
    call(&mut r, "extrude", json!({"sketch":"stock","height":2,"op":"new_body","name":"body"}));
    call(&mut r, "part_new", json!({"name":"B"}));
    // Before any consumer: no warning.
    let placed = call(&mut r, "part_place", json!({"part":"A","translation_mm":[50, 0, 0]}));
    assert!(placed.get("warnings").is_none(), "{placed}");
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"in B"}));
    call(&mut r, "sketch_project", json!({"sketch":"in B","body":"body","edges":{"edges_of":{"facing":"+z"}}}));
    let placed = call(&mut r, "part_place", json!({"part":"A","translation_mm":[60, 0, 0]}));
    let warnings = placed["warnings"].to_string();
    assert!(warnings.contains("in B"), "{placed}");
    assert!(warnings.contains("keep the place they had until Part A rebuilds"), "{placed}");
    // The consumer Part itself has no consumers.
    let placed = call(&mut r, "part_place", json!({"part":"B","translation_mm":[0, 5, 0]}));
    assert!(placed.get("warnings").is_none(), "{placed}");
}

/// C8 (F-058): the face area is the display mesh's on QymCAD 0.2 too; the description says it was measured there.
#[test]
fn c8_the_face_area_phrase_says_what_0_2_measures() {
    let texts = tool_texts();
    assert!(!texts.contains("not re-measured on 0.2"), "stale");
    assert!(texts.contains("on 0.2 a cylinder r5 h10 side reads 0.085% low"));
}
