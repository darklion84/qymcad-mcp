//! Forward sources through the actual modelling-tool handler. QymCAD 0.2 takes an edge of a body built after the
//! sketch, as the app does (0.1.1 refused "body must be built above the sketch"); the timeline order stays.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

fn call(r: &mut Registry, tool: &str, args: Value) -> Value {
    let content = r.call(tool, args).unwrap().unwrap_or_else(|error| panic!("{tool}: {error}"));
    serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap()
}

fn order(doc: &Value) -> Vec<Value> {
    doc["timeline"].as_array().unwrap().iter().map(|node| node["name"].clone()).collect()
}

#[test]
fn r1_1_forward_projection_tool_takes_an_edge_as_the_app_does_and_one_undo_takes_it_back() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"early"}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"profile"}));
    call(&mut r, "sketch_add", json!({"sketch":"profile","entities":[{"type":"rect","w":20,"h":10}]}));
    call(&mut r, "extrude", json!({"sketch":"profile","height":10,"name":"body"}));
    let edges = call(&mut r, "select", json!({"body":"body","edges":{"edges_of":{"facing":"+z"}}}))["edges"].clone();
    let edge = edges.as_array().unwrap().iter().find(|e| (e["length"].as_f64().unwrap() - 20.0).abs() < 1e-6).unwrap()["id"].clone();
    let face = call(&mut r, "select", json!({"body":"body","faces":{"facing":"+z"}}))["faces"][0]["id"].clone();
    let doc = call(&mut r, "doc_info", json!({}));
    let sketch = call(&mut r, "sketch_info", json!({"sketch":"early"}));
    assert_eq!(sketch["entities"], json!([]));

    // A face outline needs a sketch standing on that face: refused as before, nothing changes.
    let error = r.call("sketch_project", json!({"sketch":"early","body":"body","face":face})).unwrap().unwrap_err();
    assert!(error.contains("face projection requires sketch") && error.contains("to be hosted on face"), "{error}");
    assert_eq!(call(&mut r, "doc_info", json!({})), doc);
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"early"})), sketch);

    // The edge of the later body is projected and stays associated; the timeline order does not change.
    let projected = call(&mut r, "sketch_project", json!({"sketch":"early","body":"body","edges":[edge]}));
    assert_eq!(projected["entities"].as_array().unwrap().len(), 1, "{projected}");
    let info = call(&mut r, "sketch_info", json!({"sketch":"early"}));
    let entities = info["entities"].as_array().unwrap();
    assert_eq!(entities.len(), 1, "{info}");
    assert_eq!(entities[0]["type"], "line");
    assert_eq!(entities[0]["driven"], true);
    assert_eq!(entities[0]["projection_state"], "attached");
    assert_eq!(entities[0]["projection"], projected["projections"][0]["id"]);
    let points = info["points"].as_array().unwrap();
    let ends: Vec<(f64, f64)> = entities[0]["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| points.iter().find(|p| p["id"] == *id).unwrap())
        .map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap()))
        .collect();
    assert_eq!(ends.len(), 2);
    assert!(((ends[0].0 - ends[1].0).abs() - 20.0).abs() < 1e-6 && (ends[0].1 - ends[1].1).abs() < 1e-6, "{ends:?}");
    assert!((ends[0].1.abs() - 5.0).abs() < 1e-6, "an edge of the top face at y = ±5: {ends:?}");
    let after = call(&mut r, "doc_info", json!({}));
    assert_eq!(order(&after), order(&doc), "the timeline order stays");
    assert_eq!(after["bodies"], doc["bodies"]);
    assert_eq!(after["errors"], json!([]), "{after}");

    let undone = call(&mut r, "undo", json!({}));
    assert_eq!(undone["undone"]["tool"], "sketch_project");
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"early"})), sketch);
    assert_eq!(call(&mut r, "doc_info", json!({})), doc);
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "extrude", "the refusal added no undo entry");
}
