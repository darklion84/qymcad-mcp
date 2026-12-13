//! Round D3 of the QymCAD 0.2 port: the findings of review R6 on the profiles across a relaid sketch pattern, the
//! projections of a modifier's edges, `split`, `facing` and the rest. Each test names its finding.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};
use std::f64::consts::PI;

fn call(r: &mut Registry, tool: &str, args: Value) -> Value {
    let content = r.call(tool, args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
    serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap()
}
/// A refused call: the error, with the document and the undo history as they were.
fn refused(r: &mut Registry, tool: &str, args: Value) -> String {
    let before = call(r, "doc_info", json!({}));
    let error = r.call(tool, args).unwrap().expect_err("call must be refused");
    assert_eq!(call(r, "doc_info", json!({})), before, "the refusal changed the document: {error}");
    error
}
fn close(actual: f64, expected: f64, what: &str) {
    assert!((actual - expected).abs() <= 1e-3, "{what}: actual {actual}, expected {expected}");
}
fn body<'a>(info: &'a Value, name: &str) -> &'a Value {
    info["bodies"].as_array().unwrap().iter().find(|b| b["name"] == name).unwrap_or_else(|| panic!("{name}: {info}"))
}
fn volume_of(r: &mut Registry, name: &str) -> f64 {
    body(&call(r, "doc_info", json!({})), name)["volume_mm3"].as_f64().unwrap()
}
/// The body's bounding box, rounded to 1e-6.
fn bbox_of(r: &mut Registry, name: &str) -> Vec<f64> {
    let info = call(r, "doc_info", json!({}));
    body(&info, name)["bbox"].as_array().unwrap().iter().map(|v| (v.as_f64().unwrap() * 1e6).round() / 1e6).collect()
}
fn clean(r: &mut Registry) {
    let info = call(r, "doc_info", json!({}));
    assert_eq!(info["warnings"], json!([]), "{info}");
    assert_eq!(info["errors"], json!([]), "{info}");
}
/// A peg: d 6, height 5.
const PEG: f64 = 45.0 * PI;

/// A d 6 circle at the origin, patterned in a grid of `c` columns 20 apart along x and `rows` rows 20 apart along y.
fn grid(r: &mut Registry) {
    call(r, "doc_new", json!({}));
    call(r, "param_set", json!({"name":"c","value":3}));
    call(r, "param_set", json!({"name":"rows","value":2}));
    call(r, "sketch_create", json!({"plane":"XY","name":"pegs"}));
    let circle = call(r, "sketch_add", json!({"sketch":"pegs","entities":[{"type":"circle","cx":0,"cy":0,"d":6}]}));
    let source = json!([circle["created"][0]["circle"]]);
    call(
        r,
        "sketch_pattern",
        json!({"sketch":"pegs","entities":source,"kind":"linear","count":"c","dx":20,"dy":0,"count2":"rows","dx2":0,"dy2":20}),
    );
}

/// D3-1 (R6-2): QymCAD lays a grid row by row, so a copy's place in the list moves when the column count changes
/// (`pattern_maps`). A profile of one copy keeps its cell (row, column), not its place: (0, 20) is instance 3 of a
/// 3 x 2 grid and instance 4 of a 4 x 2 one (instance 3 is then (60, 0)). Both counts are formulas.
#[test]
fn d3_1_a_grid_copy_keeps_its_row_and_column() {
    let mut r = Registry::new();
    grid(&mut r);
    call(&mut r, "extrude", json!({"sketch":"pegs","profiles_at":[[0,20]],"height":5,"op":"new_body","name":"peg"}));
    call(&mut r, "extrude", json!({"sketch":"pegs","profiles_at":[[40,0]],"height":5,"op":"new_body","name":"far"}));
    let cell = vec![-3.0, 17.0, 0.0, 3.0, 23.0, 5.0];
    let far = vec![37.0, -3.0, 0.0, 43.0, 3.0, 5.0];
    assert_eq!(bbox_of(&mut r, "peg"), cell);
    call(&mut r, "param_set", json!({"name":"c","value":4}));
    clean(&mut r);
    assert_eq!(bbox_of(&mut r, "peg"), cell, "the peg stays in row 1, column 0");
    assert_eq!(bbox_of(&mut r, "far"), far, "row 0, column 2");
    close(volume_of(&mut r, "peg"), PEG, "one peg");
    call(&mut r, "param_set", json!({"name":"rows","value":3}));
    clean(&mut r);
    assert_eq!(bbox_of(&mut r, "peg"), cell, "a new row leaves the cell where it was");
    call(&mut r, "param_set", json!({"name":"c","value":3}));
    assert_eq!(bbox_of(&mut r, "peg"), cell);
    assert_eq!(bbox_of(&mut r, "far"), far);
    // Two columns: column 2 is gone, though a 2 x 3 grid has an instance 2 (at (0, 20)).
    let error = refused(&mut r, "param_set", json!({"name":"c","value":2}));
    assert!(error.contains("far ("), "{error}");
    assert!(error.contains("1 of the 1 contours of this operation would lose their curves"), "{error}");
    assert!(error.contains("edit refused atomically, the document is unchanged"), "{error}");
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["arguments"]["value"], 3, "the refusal left no history entry");
}

/// D3-1 (R6-2): a circular pattern's copies are its turns in order; a profile of one keeps its turn, and a count that
/// drops it is refused.
#[test]
fn d3_1_a_turn_of_a_circular_pattern_keeps_its_place_in_the_turn() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"k","value":4}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"ring"}));
    let circle = call(&mut r, "sketch_add", json!({"sketch":"ring","entities":[{"type":"circle","cx":20,"cy":0,"d":6}]}));
    let source = json!([circle["created"][0]["circle"]]);
    call(&mut r, "sketch_pattern", json!({"sketch":"ring","entities":source,"kind":"circular","count":"k","centre":[0,0],"angle":360}));
    call(&mut r, "extrude", json!({"sketch":"ring","profiles_at":[[-20,0]],"height":5,"op":"new_body","name":"half"}));
    assert_eq!(bbox_of(&mut r, "half"), vec![-23.0, -3.0, 0.0, -17.0, 3.0, 5.0]);
    call(&mut r, "param_set", json!({"name":"k","value":6}));
    clean(&mut r);
    // The second turn of six: 120 degrees.
    let (x, y) = (20.0 * (120f64).to_radians().cos(), 20.0 * (120f64).to_radians().sin());
    let b = bbox_of(&mut r, "half");
    for (got, want) in b.iter().zip([x - 3.0, y - 3.0, 0.0, x + 3.0, y + 3.0, 5.0]) {
        close(*got, want, "the second turn of six");
    }
    let error = refused(&mut r, "param_set", json!({"name":"k","value":2}));
    assert!(error.contains("half ("), "{error}");
}

/// D3-2 (R6-3): an extrusion without `profiles` takes every outermost contour of the sketch; a pattern of two
/// concentric circles makes a ring per copy. A count edit gives the extrusion the rings of the new count, up and down
/// (0.1.1 gave an operation without a pick every top-level contour again, `patterns.rs:380-384`).
#[test]
fn d3_2_rings_of_a_pattern_follow_the_count_without_profiles() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"n","value":3}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"rings"}));
    let added = call(
        &mut r,
        "sketch_add",
        json!({"sketch":"rings","entities":[{"type":"circle","cx":0,"cy":0,"d":12},{"type":"circle","cx":0,"cy":0,"d":6}]}),
    );
    let source = json!([added["created"][0]["circle"], added["created"][1]["circle"]]);
    call(&mut r, "sketch_pattern", json!({"sketch":"rings","entities":source,"kind":"linear","count":"n","dx":20,"dy":0}));
    call(&mut r, "extrude", json!({"sketch":"rings","height":5,"op":"new_body","name":"rings_body"}));
    let ring = 27.0 * PI * 5.0;
    close(volume_of(&mut r, "rings_body"), 3.0 * ring, "three rings");
    for (n, rings) in [(4, 4.0), (2, 2.0), (3, 3.0)] {
        call(&mut r, "param_set", json!({"name":"n","value":n}));
        clean(&mut r);
        close(volume_of(&mut r, "rings_body"), rings * ring, &format!("n = {n}"));
    }
    assert_eq!(bbox_of(&mut r, "rings_body"), vec![-6.0, -6.0, 0.0, 46.0, 6.0, 5.0]);
}

/// D3-2: an extrusion that picks the whole pattern's rings with `profiles` takes the rings of a new count too.
#[test]
fn d3_2_a_pick_of_every_ring_of_the_pattern_follows_the_count() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"n","value":2}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"rings"}));
    call(&mut r, "sketch_add", json!({"sketch":"rings","entities":[{"type":"rect","cx":100,"cy":0,"w":10,"h":10}]}));
    let added = call(
        &mut r,
        "sketch_add",
        json!({"sketch":"rings","entities":[{"type":"circle","cx":0,"cy":0,"d":12},{"type":"circle","cx":0,"cy":0,"d":6}]}),
    );
    let source = json!([added["created"][0]["circle"], added["created"][1]["circle"]]);
    call(&mut r, "sketch_pattern", json!({"sketch":"rings","entities":source,"kind":"linear","count":"n","dx":20,"dy":0}));
    call(&mut r, "extrude", json!({"sketch":"rings","profiles_at":[[4.5,0],[24.5,0]],"height":5,"op":"new_body","name":"rings_body"}));
    let ring = 27.0 * PI * 5.0;
    close(volume_of(&mut r, "rings_body"), 2.0 * ring, "two rings, not the square");
    call(&mut r, "param_set", json!({"name":"n","value":3}));
    clean(&mut r);
    close(volume_of(&mut r, "rings_body"), 3.0 * ring, "three rings, still not the square");
}

/// D3-4 (R6-6): one edit that changes the count of copies and the size of the source: the picked copy follows its
/// instance at the new size.
#[test]
fn d3_4_a_count_and_a_source_size_changed_together() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"k","value":3}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"pegs"}));
    let circle = call(&mut r, "sketch_add", json!({"sketch":"pegs","entities":[{"type":"circle","cx":0,"cy":0,"d":"k + 3"}]}));
    let source = json!([circle["created"][0]["circle"]]);
    call(&mut r, "sketch_pattern", json!({"sketch":"pegs","entities":source,"kind":"linear","count":"k","dx":20,"dy":0}));
    call(&mut r, "extrude", json!({"sketch":"pegs","profiles_at":[[20,0]],"height":5,"op":"new_body","name":"peg"}));
    assert_eq!(bbox_of(&mut r, "peg"), vec![17.0, -3.0, 0.0, 23.0, 3.0, 5.0]);
    call(&mut r, "param_set", json!({"name":"k","value":4}));
    clean(&mut r);
    assert_eq!(bbox_of(&mut r, "peg"), vec![16.5, -3.5, 0.0, 23.5, 3.5, 5.0], "copy 1 at d 7");
    close(volume_of(&mut r, "peg"), 3.5f64.powi(2) * PI * 5.0, "one peg d 7");
}

/// D3-4 (R6-6): a curve taken out of a pattern's source takes the copy's ring with it (observed: the app reports
/// its curves deleted); the profile of that copy is refused, not taken up by its place as another region (a disc).
#[test]
fn d3_4_a_source_curve_taken_away_is_refused_for_a_picked_copy() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"rings"}));
    let added = call(
        &mut r,
        "sketch_add",
        json!({"sketch":"rings","entities":[{"type":"circle","cx":0,"cy":0,"d":12},{"type":"circle","cx":0,"cy":0,"d":6}]}),
    );
    let source = json!([added["created"][0]["circle"], added["created"][1]["circle"]]);
    call(&mut r, "sketch_pattern", json!({"sketch":"rings","entities":source,"kind":"linear","count":3,"dx":20,"dy":0}));
    call(&mut r, "extrude", json!({"sketch":"rings","profiles_at":[[24.5,0]],"height":5,"op":"new_body","name":"ring"}));
    close(volume_of(&mut r, "ring"), 27.0 * PI * 5.0, "one ring");
    let error = refused(&mut r, "sketch_remove", json!({"sketch":"rings","entity":added["created"][1]["circle"]}));
    assert!(error.contains("ring ("), "{error}");
    assert!(error.contains("1 of the 1 contours of this operation would lose their curves"), "{error}");
    assert!(error.contains("edit refused atomically, the document is unchanged"), "{error}");
    close(volume_of(&mut r, "ring"), 27.0 * PI * 5.0, "still one ring");
}

/// A 40 x 30 x 10 block with a d 6 depth 4 hole in its top, and a sketch on XY projecting the hole's top rim, with
/// a disc extruded from it.
fn drilled_rim() -> Registry {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"base"}));
    call(&mut r, "sketch_add", json!({"sketch":"base","entities":[{"type":"rect","w":40,"h":30}]}));
    call(&mut r, "extrude", json!({"sketch":"base","height":10,"name":"block"}));
    let drilled = call(&mut r, "hole", json!({"face":{"facing":"+z"},"diameter":6,"depth":4,"name":"drill"}));
    let drilled_body = drilled["rebuild"]["bodies"][0]["id"].clone();
    let topo = call(&mut r, "topology", json!({"body":drilled_body}));
    let rim: Vec<Value> = topo["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "circle" && (e["a"][2].as_f64().unwrap() - 10.0).abs() < 1e-6)
        .map(|e| e["id"].clone())
        .collect();
    assert_eq!(rim.len(), 1, "{topo}");
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"rim"}));
    call(&mut r, "sketch_project", json!({"sketch":"rim","body":drilled_body,"edges":rim}));
    call(&mut r, "extrude", json!({"sketch":"rim","height":2,"op":"new_body","name":"disc"}));
    close(volume_of(&mut r, "disc"), 9.0 * PI * 2.0, "the disc on the rim");
    r
}

/// D3-5 (R6-7): a switched-off hole passes the block through, without the rim its sketch projects: the projected
/// curve would stay where it was, unknown. Refused as a lost projection is; a switched-off body as a whole leaves the
/// projection waiting (protocol `sketch_info_reports_a_lost_hole_edge_as_unknown_over_stdio`).
#[test]
fn d3_5_suppressing_the_modifier_whose_edge_a_sketch_projects_is_refused() {
    let mut r = drilled_rim();
    let error = refused(&mut r, "feature_suppress", json!({"feature":"drill","suppressed":true}));
    assert!(error.contains("rim ("), "{error}");
    assert!(error.contains("1 projected curves would lose the body edges they follow and stay where they were"), "{error}");
    assert!(error.contains("edit refused atomically, the document is unchanged"), "{error}");
    let info = call(&mut r, "sketch_info", json!({"sketch":"rim"}));
    assert!(info["entities"].as_array().unwrap().iter().all(|e| e["projection_state"] == "attached"), "{info}");
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "extrude", "the refusal left no history entry");
}

/// A 40 x 30 x 10 block with a sphere r 5 united at the middle of its top: a dome whose face has the mean normal +z
/// (QymCAD judges `facing` by the mean normal of a face's mesh, `qymcad-rebuild/src/resolve.rs:498`).
fn domed(r: &mut Registry) -> Value {
    call(r, "doc_new", json!({}));
    call(r, "sketch_create", json!({"plane":"XY","name":"base"}));
    call(r, "sketch_add", json!({"sketch":"base","entities":[{"type":"rect","w":40,"h":30}]}));
    call(r, "extrude", json!({"sketch":"base","height":10,"name":"block"}));
    call(r, "datum_point", json!({"at":[0,0,10],"name":"top"}));
    call(r, "primitive", json!({"kind":"sphere","r":5,"place":{"point":"top"},"name":"dome"}))
}

/// D3-9 (R6-9): `facing` resolves to the planar faces of that direction at the call and is stored as picks, as `kind`
/// is: a fillet on {"edges_of": {"facing": "+z"}} made while the dome is switched off rounds the top outline, and
/// keeps those edges when the dome comes back (a stored mean-normal query would take the dome and its rim then).
#[test]
fn d3_9_a_stored_facing_selection_does_not_take_a_curved_face_later() {
    let mut r = Registry::new();
    domed(&mut r);
    call(&mut r, "feature_suppress", json!({"feature":"dome","suppressed":true}));
    let filleted = call(&mut r, "fillet", json!({"edges":{"edges_of":{"facing":"+z"}},"radius":1,"name":"round"}));
    assert_eq!(filleted["selection_storage"], "picks", "{filleted}");
    call(&mut r, "feature_suppress", json!({"feature":"dome","suppressed":false}));
    clean(&mut r);
    let got = volume_of(&mut r, "round");
    // The same fillet on the four outline edges picked by id, with the dome standing.
    let mut reference = Registry::new();
    domed(&mut reference);
    let topo = call(&mut reference, "topology", json!({}));
    let outline: Vec<Value> = topo["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "line" && e["a"][2] == 10.0 && e["b"][2] == 10.0)
        .map(|e| e["id"].clone())
        .collect();
    assert_eq!(outline.len(), 4, "{topo}");
    call(&mut reference, "fillet", json!({"edges":outline,"radius":1,"name":"round"}));
    close(got, volume_of(&mut reference, "round"), "the outline alone is rounded");
}

/// D3-10 (R6-10): a revolve about the part's Y axis on a sketch whose datum plane stands at z = `p`: with p = 0 the
/// axis lies in the plane; p = 5 would leave it parallel to the plane 5 below, an axis `revolve` refuses to take.
#[test]
fn d3_10_an_edit_that_takes_the_revolve_axis_off_the_sketch_plane_is_refused() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"p","value":0}));
    let plane = call(&mut r, "plane_offset", json!({"base":"XY","dist":"p"}))["plane"].clone();
    call(&mut r, "sketch_create", json!({"plane":{"plane":plane},"name":"ring"}));
    call(&mut r, "sketch_add", json!({"sketch":"ring","entities":[{"type":"rect","cx":7.5,"cy":0,"w":5,"h":4}]}));
    call(&mut r, "revolve", json!({"sketch":"ring","axis":"Y","op":"new_body","name":"turned"}));
    let turned = volume_of(&mut r, "turned");
    close(turned, 2.0 * PI * 7.5 * 20.0, "a ring about Y");
    let error = refused(&mut r, "param_set", json!({"name":"p","value":5}));
    assert!(error.contains("turned ("), "{error}");
    assert!(error.contains("the revolve axis would no longer lie in the sketch plane"), "{error}");
    assert!(error.contains("edit refused atomically, the document is unchanged"), "{error}");
    close(volume_of(&mut r, "turned"), turned, "as it was");
}

/// D3-10 (R6-11): a sweep along two top edges of a notched block (the right edge and the notch's edge, end to end).
/// Switching the notch off takes its edge away: QymCAD would sweep along the right edge alone (`AtLeastOne`); refused.
#[test]
fn d3_10_an_edit_that_takes_an_edge_off_a_sweep_path_is_refused() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"base"}));
    call(&mut r, "sketch_add", json!({"sketch":"base","entities":[{"type":"rect","w":40,"h":30}]}));
    call(&mut r, "extrude", json!({"sketch":"base","height":10,"name":"block"}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"notch_sk"}));
    call(&mut r, "sketch_add", json!({"sketch":"notch_sk","entities":[{"type":"rect","cx":15,"cy":10,"w":10,"h":10}]}));
    let notched = call(&mut r, "extrude", json!({"sketch":"notch_sk","height":10,"op":"cut","name":"notch"}));
    let stock = notched["body"].clone();
    let topo = call(&mut r, "topology", json!({"body":stock}));
    let top = |e: &&Value| e["a"][2] == 10.0 && e["b"][2] == 10.0;
    let at = |e: &Value, i: usize| (e["a"][i].as_f64().unwrap(), e["b"][i].as_f64().unwrap());
    let edges = topo["edges"].as_array().unwrap();
    let right = edges.iter().filter(top).find(|e| at(e, 0) == (20.0, 20.0)).unwrap()["id"].clone();
    let notch = edges.iter().filter(top).find(|e| at(e, 1) == (5.0, 5.0)).unwrap()["id"].clone();
    call(&mut r, "sketch_create", json!({"plane":"XZ","name":"rail"}));
    call(&mut r, "sketch_add", json!({"sketch":"rail","entities":[{"type":"rect","cx":20,"cy":10,"w":1,"h":1}]}));
    let swept =
        call(&mut r, "sweep", json!({"sketch":"rail","path":{"body":stock,"edges":[right,notch]},"op":"new_body","name":"rail solid"}));
    let volume = volume_of(&mut r, "rail solid");
    assert!(volume > 20.0, "along both edges (20 + 10 long): {swept}");
    let error = refused(&mut r, "feature_suppress", json!({"feature":"notch","suppressed":true}));
    assert!(error.contains("rail solid ("), "{error}");
    assert!(error.contains("1 of the 2 edges of the sweep path would be gone"), "{error}");
    close(volume_of(&mut r, "rail solid"), volume, "as it was");
}

/// D3-10 (R6-12): the thickness of a thicken of a sheet past the rollback marker (the sheet not built) is a sheet's
/// thickness, read from the record: −1 → −2 is taken, and builds when the marker comes back (the tube 20 x 16 x 10
/// thickened 2 inward: (320 − 16·12)·10 = 1280).
#[test]
fn d3_10_a_sheet_thickness_past_the_marker_is_judged_as_a_sheet() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane": "XY", "name": "low"}));
    call(&mut r, "sketch_add", json!({"sketch": "low", "entities": [{"type": "rect", "w": 20, "h": 16}]}));
    let plane = call(&mut r, "plane_offset", json!({"base": "XY", "dist": 10}));
    call(&mut r, "sketch_create", json!({"plane": {"plane": plane["plane"]}, "name": "high"}));
    call(&mut r, "sketch_add", json!({"sketch": "high", "entities": [{"type": "rect", "w": 20, "h": 16}]}));
    let loft =
        json!({"sections": [{"sketch": "low"}, {"sketch": "high"}], "ruled": true, "surface": true, "op": "new_body", "name": "tube"});
    call(&mut r, "loft", loft);
    call(&mut r, "thicken", json!({"body": "tube", "face": {"facing": "+x"}, "thickness": -1, "name":"plate"}));
    close(volume_of(&mut r, "plate"), 680.0, "1 inward");
    call(&mut r, "history_rollback", json!({"position":"start"}));
    call(&mut r, "dimension_set", json!({"target":{"feature":"plate","key":"thickness"},"value":-2}));
    call(&mut r, "history_rollback", json!({"position":"end"}));
    clean(&mut r);
    close(volume_of(&mut r, "plate"), 1280.0, "2 inward");
}

/// D3-11 (R6-14): the 1000-instance limit of `sketch_pattern` holds on the `param_set` path too.
#[test]
fn d3_11_a_parameter_cannot_grow_a_sketch_pattern_past_1000() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"n","value":2}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"dots"}));
    let circle = call(&mut r, "sketch_add", json!({"sketch":"dots","entities":[{"type":"circle","cx":0,"cy":0,"d":1}]}));
    let source = json!([circle["created"][0]["circle"]]);
    call(
        &mut r,
        "sketch_pattern",
        json!({"sketch":"dots","entities":source,"kind":"linear","count":"n","dx":2,"dy":0,"count2":2,"dx2":0,"dy2":2}),
    );
    call(&mut r, "param_set", json!({"name":"n","value":500}));
    let error = refused(&mut r, "param_set", json!({"name":"n","value":501}));
    assert!(error.contains("1002 copies; a sketch pattern makes at most 1000"), "{error}");
    assert!(error.contains("edit refused atomically, the document is unchanged"), "{error}");
    let info = call(&mut r, "doc_info", json!({}));
    let n = info["params"].as_array().unwrap().iter().find(|p| p["name"] == "n").unwrap()["value"].clone();
    assert_eq!(n, 500.0);
}

/// The x extents of the body's bbox after a circular array of a 2 x 2 x 2 box at (20, 0) about Z, 4 copies.
fn quarter_box_array(angle: f64) -> Vec<f64> {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"cube"}));
    call(&mut r, "sketch_add", json!({"sketch":"cube","entities":[{"type":"rect","cx":20,"cy":0,"w":2,"h":2}]}));
    call(&mut r, "extrude", json!({"sketch":"cube","height":2,"name":"cube"}));
    call(&mut r, "circular_array", json!({"count":4,"angle":angle,"name":"ring"}));
    let info = call(&mut r, "doc_info", json!({}));
    info["bodies"][0]["bbox"].as_array().unwrap().iter().map(|v| (v.as_f64().unwrap() * 1e3).round() / 1e3).collect()
}

/// The bbox (x and y) of four 2 x 2 squares at (20, 0) turned about Z by `step * k`.
fn turned_squares(step: f64) -> Vec<f64> {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for k in 0..4 {
        let (s, c) = (step * k as f64).to_radians().sin_cos();
        for (x, y) in [(19.0, -1.0), (21.0, -1.0), (21.0, 1.0), (19.0, 1.0)] {
            let (u, v) = (x * c - y * s, x * s + y * c);
            b = [b[0].min(u), b[1].min(v), b[2].max(u), b[3].max(v)];
        }
    }
    b.iter().map(|v| (v * 1e3).round() / 1e3).collect()
}

/// D3-11 (R6-13): QymCAD takes an angle within 0.001° of 360 as a whole turn (`translate/copies.rs`, `WHOLE_TURN`):
/// 359.9 spreads 4 copies over 3 steps of 359.9/3, 359.9995 and 360 over 4 steps of angle/4.
#[test]
fn d3_11_a_circular_array_is_a_whole_turn_within_a_thousandth_of_a_degree() {
    for (angle, step) in [(359.9, 359.9 / 3.0), (359.9995, 359.9995 / 4.0), (360.0, 90.0)] {
        let b = quarter_box_array(angle);
        let want = turned_squares(step);
        for (got, want) in [b[0], b[1], b[3], b[4]].into_iter().zip(want) {
            assert!((got - want).abs() <= 2e-3, "angle {angle}: bbox {b:?}, squares {:?}", turned_squares(step));
        }
    }
    let schema = Registry::new().list().iter().find(|t| t["name"] == "circular_array").unwrap().to_string();
    assert!(schema.contains("Within 0.001° of 360 is a whole turn"), "{schema}");
    assert!(!schema.contains("At least 359.9° is a full turn"), "{schema}");
}

/// D3-11 (R6-17): a standard profile stores no depth, so `depth:"d"` with d = 0 now would be dropped and later edits of
/// d would do nothing: refused; the literal 0 (the default) is taken.
#[test]
fn d3_11_a_depth_formula_on_a_standard_thread_is_refused() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"d","value":0}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"section"}));
    call(&mut r, "sketch_add", json!({"sketch":"section","entities":[{"type":"circle","d":8}]}));
    call(&mut r, "extrude", json!({"sketch":"section","height":20,"name":"stock"}));
    let thread = json!({"body":"stock","edge":{"extreme":"-z"},"size":"M8","length":20,"depth":"d"});
    let error = refused(&mut r, "thread", thread);
    assert!(error.contains("thread angle and depth apply only to standard custom"), "{error}");
    call(&mut r, "thread", json!({"body":"stock","edge":{"extreme":"-z"},"size":"M8","length":20,"depth":0,"name":"bolt"}));
}

/// D3-11 (R6-15, R6-17): the `export` text names the refusal of a hidden body in `bodies`; the instructions say what
/// QymCAD 0.2 does with the fit instead of the 0.1.1 lowering.
#[test]
fn d3_11_the_export_and_thread_texts_say_what_happens() {
    let list = Registry::new().list();
    let text = |name: &str| list.iter().find(|t| t["name"] == name).unwrap().to_string();
    assert!(text("export").contains("a hidden body named in it is refused, also with visible_only"));
    let instructions = qymcad_mcp::instructions("");
    assert!(!instructions.contains("is lowered to keep the groove exposed"), "{instructions}");
    assert!(instructions.contains("Default fit 0.2 is kept"), "{instructions}");
}
