//! Second review, round B (`docs/port-0.2/REVIEW2-FIXES-B.md`): `rename` of a feature by name, the `{node, slot}` body
//! address in `rename`, `appearance`, `measure` and `render`.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

fn content(registry: &mut Registry, tool: &str, args: Value) -> Vec<Value> {
    registry.call(tool, args).unwrap().unwrap_or_else(|error| panic!("{tool}: {error}"))
}

fn call(registry: &mut Registry, tool: &str, args: Value) -> Value {
    serde_json::from_str(content(registry, tool, args)[0]["text"].as_str().unwrap()).unwrap()
}

/// Refused with `words`, the document as it was; with `last`, the refusal left no undo step: the next undo takes back
/// the call `last` made before it (and the caller goes on from there).
fn refused(registry: &mut Registry, tool: &str, args: Value, words: &str, last: Option<&str>) {
    let before = call(registry, "doc_info", json!({}));
    let error = registry.call(tool, args).unwrap().expect_err("must be refused");
    assert!(error.contains(words), "{words}: {error}");
    assert_eq!(call(registry, "doc_info", json!({})), before, "{tool} refusal changed the document: {error}");
    if let Some(last) = last {
        assert_eq!(call(registry, "undo", json!({}))["undone"]["tool"], last, "{tool} refusal left an undo step");
    }
}

fn block(registry: &mut Registry, sketch: &str, cx: f64, name: &str) -> Value {
    call(registry, "sketch_create", json!({"plane":"XY","name":sketch}));
    call(registry, "sketch_add", json!({"sketch":sketch,"entities":[{"type":"rect","cx":cx,"w":10,"h":10}]}));
    call(registry, "extrude", json!({"sketch":sketch,"height":10,"op":"new_body","name":name}))["body"].clone()
}

fn node<'a>(info: &'a Value, id: &Value) -> &'a Value {
    info["timeline"].as_array().unwrap().iter().find(|n| n["id"] == *id).unwrap()
}

fn body<'a>(info: &'a Value, id: &Value) -> &'a Value {
    info["bodies"].as_array().unwrap().iter().find(|b| b["id"] == *id).unwrap_or_else(|| panic!("no body {id}: {info}"))
}

/// B2 (R2-6): `{feature: "X"}` looks among timeline nodes only. Feature A is named X while another feature's body is
/// named X: the rename reaches A, not the body's feature; a name only a body carries is no feature.
#[test]
fn b2_a_feature_name_is_looked_up_among_timeline_nodes_only() {
    let mut registry = Registry::new();
    call(&mut registry, "doc_new", json!({}));
    let a = block(&mut registry, "sa", 0., "X");
    let b = block(&mut registry, "sb", 30., "B");
    call(&mut registry, "rename", json!({"target":{"body":a},"name":"a-body"}));
    call(&mut registry, "rename", json!({"target":{"body":b},"name":"X"}));
    let renamed = call(&mut registry, "rename", json!({"target":{"feature":"X"},"name":"Y"}));
    assert_eq!((renamed["target"]["id"].clone(), renamed["previous_name"].clone()), (a.clone(), json!("X")), "{renamed}");
    let info = call(&mut registry, "doc_info", json!({}));
    assert_eq!((node(&info, &a)["name"].clone(), node(&info, &b)["name"].clone()), (json!("Y"), json!("B")));
    assert_eq!((body(&info, &a)["body_name"].clone(), body(&info, &b)["body_name"].clone()), (json!("a-body"), json!("X")));
    // X is now only a body's name, a-body only a body's: neither names a feature
    refused(&mut registry, "rename", json!({"target":{"feature":"X"},"name":"Z"}), "no feature named `X`", None);
    refused(&mut registry, "rename", json!({"target":{"feature":"a-body"},"name":"Z"}), "no feature named `a-body`", Some("rename"));
    assert_eq!(node(&call(&mut registry, "doc_info", json!({})), &a)["name"], "X", "the undo took back the rename to Y");
}

/// The two pieces of a 20 mm cube split at z = 5 with names "low" and "high": the body id of each.
fn pieces(registry: &mut Registry) -> (Value, Value) {
    call(registry, "doc_new", json!({}));
    call(registry, "sketch_create", json!({"plane":"XY","name":"section"}));
    call(registry, "sketch_add", json!({"sketch":"section","entities":[{"type":"rect","w":20,"h":20}]}));
    call(registry, "extrude", json!({"sketch":"section","height":20,"name":"stock"}));
    let split = call(registry, "split", json!({"body":"stock","plane":"XY","offset":5,"name":"halves","piece_names":["low","high"]}));
    let ids: Vec<Value> = split["pieces"].as_array().unwrap().iter().map(|p| p["id"].clone()).collect();
    assert_eq!(ids.len(), 2, "{split}");
    assert!(ids[1]["slot"] == 1, "the second piece is slot 1 of the split: {split}");
    (ids[0].clone(), ids[1].clone())
}

/// B3 (R2-12): `rename`, `appearance`, `measure` and `render` take a body as `{node, slot}`, as the other tools do, and
/// `rename.duplicates` keeps the full address, so two pieces of one node under one name stay apart.
#[test]
fn b3_a_piece_is_addressed_by_node_and_slot_and_kept_apart_in_duplicates() {
    let mut registry = Registry::new();
    let (low, high) = pieces(&mut registry);
    // rename: slot 1 by its address; slot 0 given the same name lists slot 1, not the bare node
    let renamed = call(&mut registry, "rename", json!({"target":{"body":high},"name":"twin"}));
    assert_eq!((renamed["target"].clone(), renamed["duplicates"].clone()), (json!({"kind":"body","id":high}), json!([])));
    let twin = call(&mut registry, "rename", json!({"target":{"body":low},"name":"twin"}));
    assert_eq!((twin["target"]["id"].clone(), twin["duplicates"].clone()), (low.clone(), json!([high])), "{twin}");
    let info = call(&mut registry, "doc_info", json!({}));
    assert_eq!((body(&info, &low)["body_name"].clone(), body(&info, &high)["body_name"].clone()), (json!("twin"), json!("twin")));
    let node = high["node"].clone();
    // appearance: the piece's own tick by its address
    let hidden = call(&mut registry, "appearance", json!({"body":high,"visible":false}));
    assert_eq!((hidden["body"]["id"].clone(), hidden["visible"].clone()), (high.clone(), json!(false)));
    let info = call(&mut registry, "doc_info", json!({}));
    assert_eq!((body(&info, &low)["visible"].clone(), body(&info, &high)["visible"].clone()), (json!(true), json!(false)));
    call(&mut registry, "appearance", json!({"body":high,"visible":true}));
    // measure: the faces of slot 1 (z 5..20) by its address
    let gap = call(&mut registry, "measure", json!({"a":{"body":high,"face":{"facing":"+z"}},"b":{"body":high,"face":{"facing":"-z"}}}));
    assert!((gap["distance_mm"].as_f64().unwrap() - 15.).abs() < 1e-9, "{gap}");
    assert_eq!((gap["resolved"][0]["body"].clone(), gap["resolved"][1]["body"].clone()), (high.clone(), high.clone()));
    // render: slot 1 alone by its address; the caption names it and its box
    let picture = content(&mut registry, "render", json!({"view":"front","width":64,"height":64,"bodies":[high]}));
    let caption = picture[1]["text"].as_str().unwrap();
    assert!(caption.contains(&format!("bodies [{high}]")) && caption.contains("z 5..20 mm"), "{caption}");
    let error = registry.call("render", json!({"bodies":[{"node":node,"slot":7}]})).unwrap().unwrap_err();
    assert!(error.contains('7'), "{error}");
    // refusals: an unknown slot, an ambiguous name; each leaves no step (undo takes back the call before)
    let missing = json!({"node":node,"slot":7});
    refused(&mut registry, "appearance", json!({"body":missing,"visible":false}), "7", Some("appearance"));
    refused(&mut registry, "rename", json!({"target":{"body":missing},"name":"x"}), "7", Some("appearance"));
    refused(&mut registry, "rename", json!({"target":{"body":"twin"},"name":"x"}), "several bodies", Some("rename"));
    let info = call(&mut registry, "doc_info", json!({}));
    assert_eq!((body(&info, &low)["body_name"].clone(), body(&info, &high)["body_name"].clone()), (json!("low"), json!("twin")));
}
