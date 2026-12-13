//! Round D1 of the QymCAD 0.2 port over the tool registry, joints (review R5 items 5, 6, 7, 12): a deleted joint or
//! end Part leaves the door where its drive turned it, both limits move past the old range, a slider held as built
//! travels the promised way, and an angle formula a parameter edit takes outside (-180, 180] is refused atomically.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

fn call(r: &mut Registry, tool: &str, args: Value) -> Value {
    let content = r.call(tool, args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
    serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap()
}

/// doc_info and assembly_info without the exact volumes: QymCAD 0.2 drops them after an assembly edit until the next
/// rebuild (review R5 item 14, round D1-13, not this file's subject), as the engine tests' `snap` drops them.
fn state(r: &mut Registry) -> (Value, Value) {
    let mut info = call(r, "doc_info", json!({}));
    for body in info["bodies"].as_array_mut().unwrap() {
        body["volume_mm3"] = Value::Null;
    }
    info["warnings"].as_array_mut().unwrap().retain(|w| !w.as_str().unwrap().contains("Exact body volume is unavailable"));
    (info, call(r, "assembly_info", json!({})))
}

/// A refused call: the error, with the document and the mechanism as they were.
fn refused(r: &mut Registry, tool: &str, args: Value) -> String {
    let before = state(r);
    let error = r.call(tool, args).unwrap().expect_err("call must be refused");
    assert_eq!(state(r), before, "the refusal changed the document: {error}");
    error
}

fn world_box(r: &mut Registry, name: &str) -> Vec<f64> {
    let info = call(r, "doc_info", json!({}));
    let body = info["bodies"].as_array().unwrap().iter().find(|b| b["name"] == name).unwrap_or_else(|| panic!("{name}: {info}")).clone();
    body["bbox_world"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
}

fn same_box(got: &[f64], want: &[f64]) {
    assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-4), "{got:?} != {want:?}");
}

fn z_edge(r: &mut Registry, body: &str, x: f64, y: f64) -> Value {
    let topo = call(r, "topology", json!({"body":body}));
    let edges = topo["edges"].as_array().unwrap();
    let found = edges.iter().find(|e| {
        let m = &e["mid"];
        e["kind"] == "line" && (m[0].as_f64().unwrap() - x).abs() < 1e-6 && (m[1].as_f64().unwrap() - y).abs() < 1e-6
    });
    found.unwrap_or_else(|| panic!("no edge at ({x}, {y}): {topo}"))["id"].clone()
}

/// The h3 door: a carcass side and a door leaf placed on the hinge line, nothing jointed yet.
fn door() -> Registry {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    let carcass = call(&mut r, "doc_info", json!({}))["active_component"].as_u64().unwrap();
    call(&mut r, "rename", json!({"target":{"part":carcass}, "name":"carcass"}));
    call(&mut r, "sketch_create", json!({"plane":"XY", "name":"side-sk"}));
    call(&mut r, "sketch_add", json!({"sketch":"side-sk", "entities":[{"type":"rect", "w":20, "h":400}]}));
    call(&mut r, "extrude", json!({"sketch":"side-sk", "height":700, "name":"side"}));
    call(&mut r, "part_new", json!({"name":"door"}));
    call(&mut r, "sketch_create", json!({"plane":"XY", "name":"leaf-sk"}));
    call(&mut r, "sketch_add", json!({"sketch":"leaf-sk", "entities":[{"type":"rect", "w":400, "h":18}]}));
    call(&mut r, "extrude", json!({"sketch":"leaf-sk", "height":700, "name":"leaf"}));
    call(&mut r, "part_place", json!({"part":"door", "translation_mm":[210, -209, 0]}));
    r
}

fn hinge(r: &mut Registry, angle: Value, limits: Value) -> Value {
    let (ea, eb) = (z_edge(r, "side", 10.0, -200.0), z_edge(r, "leaf", -200.0, 9.0));
    let mut args =
        json!({"kind":"revolute", "mode":"as_built", "angle":angle, "a":{"body":"side", "edge":[ea]}, "b":{"body":"leaf", "edge":[eb]}});
    if !limits.is_null() {
        args["limits"] = limits;
    }
    call(r, "joint_create", args)
}

/// D1-5: a hinge driven to -90 and deleted without a release keeps the door turned; so does deleting the carcass.
/// Each is one undo step that brings the hinge back.
#[test]
fn d1_5_deleting_a_driven_hinge_or_its_fixed_part_keeps_the_door_turned() {
    let mut r = door();
    let placed = world_box(&mut r, "leaf");
    hinge(&mut r, json!(-90), Value::Null);
    let turned = world_box(&mut r, "leaf");
    assert!((turned[0] - placed[0]).abs() > 1.0, "{turned:?}");
    call(&mut r, "joint_delete", json!({"joint":"Revolute 1"}));
    same_box(&world_box(&mut r, "leaf"), &turned);
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "joint_delete");
    same_box(&world_box(&mut r, "leaf"), &turned);
    let removed = call(&mut r, "part_delete", json!({"part":"carcass"}));
    assert_eq!(removed["removed"]["joints"].as_array().unwrap().len(), 1, "{removed}");
    same_box(&world_box(&mut r, "leaf"), &turned);
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "part_delete");
    assert_eq!(call(&mut r, "assembly_info", json!({}))["joints"][0]["drive"][0], -90.0);
}

/// The h2 drawer on its slider with limits [0, 300].
fn drawer() -> Registry {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    let carcass = call(&mut r, "doc_info", json!({}))["active_component"].as_u64().unwrap();
    call(&mut r, "rename", json!({"target":{"part":carcass}, "name":"carcass"}));
    call(&mut r, "sketch_create", json!({"plane":"XY", "name":"carcass-sk"}));
    call(&mut r, "sketch_add", json!({"sketch":"carcass-sk", "entities":[{"type":"rect", "w":600, "h":800}]}));
    call(&mut r, "extrude", json!({"sketch":"carcass-sk", "height":700, "name":"carcass-box"}));
    call(&mut r, "part_new", json!({"name":"drawer"}));
    call(&mut r, "sketch_create", json!({"plane":"XY", "name":"drawer-sk"}));
    call(&mut r, "sketch_add", json!({"sketch":"drawer-sk", "entities":[{"type":"rect", "w":500, "h":600}]}));
    call(&mut r, "extrude", json!({"sketch":"drawer-sk", "height":150, "name":"drawer-box"}));
    call(&mut r, "part_place", json!({"part":"drawer", "translation_mm":[0, 0, 100]}));
    r
}

/// D1-6: {min:400, max:500} over [0, 300] and back to {min:-500, max:-400}, numbers and formulas, one undo step each.
#[test]
fn d1_6_joint_limits_moves_both_bounds_past_the_old_range() {
    let mut r = drawer();
    call(
        &mut r,
        "joint_create",
        json!({"kind":"slider", "mode":"as_built", "axis":{"base_plane":"XZ"}, "limits":{"min":0, "max":300},
               "a":{"body":"carcass-box", "face":{"facing":[1, 0, 0]}}, "b":{"body":"drawer-box", "face":{"facing":[-1, 0, 0]}}}),
    );
    let bounds = |v: &Value| (v["limit_min"][1].clone(), v["limit_max"][1].clone());
    let up = call(&mut r, "joint_limits", json!({"joint":"Slider 1", "min":400, "max":500}));
    assert_eq!(bounds(&up), (json!(400.0), json!(500.0)), "{up}");
    let down = call(&mut r, "joint_limits", json!({"joint":"Slider 1", "min":-500, "max":-400}));
    assert_eq!(bounds(&down), (json!(-500.0), json!(-400.0)), "{down}");
    call(&mut r, "param_set", json!({"name":"lo", "value":400}));
    call(&mut r, "param_set", json!({"name":"hi", "value":500}));
    let up = call(&mut r, "joint_limits", json!({"joint":"Slider 1", "min":"lo", "max":"hi"}));
    assert_eq!(bounds(&up), (json!(400.0), json!(500.0)), "{up}");
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "joint_limits");
    assert_eq!(bounds(&call(&mut r, "assembly_info", json!({}))["joints"][0]), (json!(-500.0), json!(-400.0)));
}

/// D1-7: the drawer's bottom held as built on the carcass top, axis XY: +Z, as promised, for a positive offset.
#[test]
fn d1_7_an_as_built_slider_on_the_carcass_top_lifts_the_drawer() {
    let mut r = drawer();
    let start = world_box(&mut r, "drawer-box");
    let made = call(
        &mut r,
        "joint_create",
        json!({"kind":"slider", "mode":"as_built", "axis":{"base_plane":"XY"}, "offset":40,
               "a":{"body":"carcass-box", "face":{"facing":[0, 0, 1]}}, "b":{"body":"drawer-box", "face":{"facing":[0, 0, -1]}}}),
    );
    assert_eq!(made["signed_world_axis"], json!([0.0, 0.0, 1.0]), "{made}");
    let lifted: Vec<f64> = start.iter().enumerate().map(|(i, v)| if i % 3 == 2 { v + 40.0 } else { *v }).collect();
    same_box(&world_box(&mut r, "drawer-box"), &lifted);
}

/// D1-11: a drive or a limit formula a parameter edit takes outside (-180, 180] is refused (F-158), the document
/// unchanged and the next undo takes the step before; an edit within the range passes.
#[test]
fn d1_11_param_set_that_takes_a_hinge_angle_out_of_the_turn_is_refused() {
    let mut r = door();
    call(&mut r, "param_set", json!({"name":"swing", "value":45}));
    call(&mut r, "param_set", json!({"name":"stop", "value":110}));
    let (ea, eb) = (z_edge(&mut r, "side", 10.0, -200.0), z_edge(&mut r, "leaf", -200.0, 9.0));
    let error = refused(
        &mut r,
        "joint_create",
        json!({"kind":"revolute", "mode":"as_built", "angle":"360", "a":{"body":"side", "edge":[ea]}, "b":{"body":"leaf", "edge":[eb]}}),
    );
    assert!(error.contains("F-158"), "{error}");
    hinge(&mut r, json!("-swing"), json!({"min":"-stop", "max":0}));
    let error = refused(&mut r, "param_set", json!({"name":"swing", "value":200}));
    assert!(error.contains("angle drive -200 is outside (-180, 180] degrees") && error.contains("F-158"), "{error}");
    let error = refused(&mut r, "param_set", json!({"name":"stop", "value":270}));
    assert!(error.contains("angle limit -270 is outside (-180, 180] degrees"), "{error}");
    let batch = r.call("batch", json!({"steps":[{"tool":"param_set", "args":{"name":"stop", "value":200}}]})).unwrap();
    assert!(batch.is_err(), "{batch:?}");
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "joint_create", "the refusals left no step");
    hinge(&mut r, json!("-swing"), json!({"min":"-stop", "max":0}));
    call(&mut r, "param_set", json!({"name":"swing", "value":60}));
    assert_eq!(call(&mut r, "assembly_info", json!({}))["joints"][0]["drive"][0], -60.0);
}
