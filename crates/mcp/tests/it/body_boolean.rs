use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

fn call(registry: &mut Registry, name: &str, args: Value) -> Value {
    let content = registry.call(name, args).unwrap().unwrap_or_else(|error| panic!("{name}: {error}"));
    serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap()
}

fn operands(registry: &mut Registry) {
    call(registry, "doc_new", json!({}));
    call(registry, "sketch_create", json!({"plane":"XY","name":"base sketch"}));
    call(registry, "sketch_add", json!({"sketch":"base sketch","entities":[{"type":"rect","w":30,"h":10}]}));
    call(registry, "extrude", json!({"sketch":"base sketch","height":20,"op":"new_body","name":"base"}));
    call(registry, "sketch_create", json!({"plane":"XY","name":"tool sketch"}));
    call(registry, "sketch_add", json!({"sketch":"tool sketch","entities":[{"type":"rect","cx":0,"cy":0,"w":2,"h":12}]}));
    call(registry, "extrude", json!({"sketch":"tool sketch","height":20,"op":"new_body","name":"tool"}));
}

fn cut() -> Value {
    json!({"tool":"body_boolean","args":{"a":"base","b":"tool","op":"cut","name":"split cut","piece_names":["left","right"]}})
}

/// Was: the batch chamfered `{"extreme": "+z"}` of piece "right" (x -15..-1), the four top edges. QymCAD 0.2 gives the
/// edges of the cut face (x = -1) no name it resolves: a pick of one is refused and no stored query reaches it
/// (FINDINGS-0.2-draft: `edges_of` reads edges through the name table, qymcad-rebuild/src/resolve.rs). Now: the top
/// edges by `edges_of`, a query the app stores, which holds the three named ones; the refusal is pinned below.
#[test]
fn body_boolean_tool_batches_with_named_piece_and_undo() {
    let mut registry = Registry::new();
    operands(&mut registry);
    let before = call(&mut registry, "doc_info", json!({}))["bodies"].clone();
    let top = json!({"edges_of":{"facing":"+z"}});
    let result = call(
        &mut registry,
        "batch",
        json!({"steps":[cut(), {"tool":"chamfer","args":{"body":"right","edges":top,"dist":0.5,"name":"piece chamfer"}}]}),
    );
    assert_eq!(result["steps"][0]["created"]["name"], "split cut");
    let bodies = result["bodies"].as_array().unwrap();
    assert_eq!(bodies.len(), 2);
    let piece = bodies.iter().find(|b| b["name"] == "piece chamfer").unwrap();
    assert_eq!(piece["body_name"], "right");
    assert_eq!(piece["bbox"], json!([-15.0, -5.0, 0.0, -1.0, 5.0, 20.0]));
    // Piece 14x10x20 = 2800; a 0.5 chamfer takes d^2/2 per mm of the three top edges (10 at x=-15, 14 and 14 along x),
    // less d^3/3 where two meet (the two corners at x=-15): 2800 - 0.125*38 + 2*0.125/3.
    let expected = 2800.0 - 0.125 * 38.0 + 2.0 * 0.125 / 3.0;
    assert!((piece["volume_mm3"].as_f64().unwrap() - expected).abs() < 1e-6, "{piece}");
    assert_eq!(call(&mut registry, "undo", json!({}))["undone"]["tool"], "batch");
    let after = call(&mut registry, "doc_info", json!({}))["bodies"].clone();
    assert_eq!(after, before, "undo restores the two operands");
}

/// The 0.2 refusal: an edge of the cut face, picked by id (or by `extreme`, which stores picks), cannot be held; the
/// batch that asks for it leaves the document as it was.
#[test]
fn a_cut_face_edge_of_a_piece_is_refused_by_id_and_rolls_back_the_batch() {
    let mut registry = Registry::new();
    operands(&mut registry);
    let before = call(&mut registry, "doc_info", json!({}));
    let refused = registry
        .call("batch", json!({"steps":[cut(), {"tool":"chamfer","args":{"body":"right","edges":{"extreme":"+z"},"dist":0.5}}]}))
        .unwrap()
        .unwrap_err();
    assert!(refused.contains("cannot be held by their persistent ids"), "{refused}");
    assert_eq!(call(&mut registry, "doc_info", json!({})), before);
    call(&mut registry, "batch", json!({"steps":[cut()]}));
    let topology = call(&mut registry, "topology", json!({"body":"right"}));
    let edge = topology["edges"].as_array().unwrap().iter().find(|e| e["mid"] == json!([-1.0, 0.0, 20.0])).unwrap()["id"].clone();
    let error = registry.call("chamfer", json!({"body":"right","edges":[edge.clone()],"dist":0.5})).unwrap().unwrap_err();
    let body = topology["body"].to_string();
    assert!(
        error.contains(&format!(
            "edges [{}] of body {body} cannot be held by their persistent ids: QymCAD does not resolve these names back to the same elements; select them with a description QymCAD stores as a query (edges_of, between, concave/convex, tangent_chain)",
            edge.as_str().unwrap()
        )),
        "{error}"
    );
    // No stored query reaches it either: the top face's edges are the three named ones.
    let top = call(&mut registry, "select", json!({"body":"right","edges":{"edges_of":{"facing":"+z"}}}));
    assert_eq!(top["count"], 3);
    assert!(top["edges"].as_array().unwrap().iter().all(|e| e["id"] != edge));
}
