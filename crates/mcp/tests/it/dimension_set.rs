//! Driver selectors are exclusive, strict, atomic, batchable and undoable.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};
fn call(r: &mut Registry, tool: &str, args: Value) -> Value {
    let content = r.call(tool, args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
    serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap()
}
#[test]
fn dimension_set_is_strict_batchable_and_undoable() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"name":"s","plane":"XY"}));
    call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"rect","cx":0,"cy":0,"w":10,"h":6}]}));
    call(&mut r, "extrude", json!({"sketch":"s","height":2,"name":"stock"}));
    let result = call(&mut r, "dimension_set", json!({"target":{"feature":"stock","key":"height"},"name":"Depth","value":3}));
    assert_eq!(result["dimension"]["name"], "Depth");
    let named = call(&mut r, "doc_info", json!({}))["named_dimensions"].clone();
    assert_eq!(named[0]["target"]["key"], "height");
    for target in [
        json!({"feature":"stock","key":"height","extra":true}),
        json!({"feature":"stock","key":"height","sketch":"s","constraint":0}),
        json!({"sketch":"s","constraint":0,"key":"height"}),
    ] {
        assert!(r.call("dimension_set", json!({"target":target,"value":4})).unwrap().is_err());
        assert_eq!(call(&mut r, "doc_info", json!({}))["named_dimensions"], named);
    }
    let result =
        call(&mut r, "batch", json!({"steps":[{"tool":"dimension_set","args":{"target":{"feature":"stock","key":"height"},"value":5}}]}));
    assert_eq!(result["ok"], true);
    assert_eq!(call(&mut r, "doc_info", json!({}))["named_dimensions"][0]["value"], 5.0);
    call(&mut r, "undo", json!({}));
    assert_eq!(call(&mut r, "doc_info", json!({}))["named_dimensions"], named);
    let failed = r
        .call(
            "batch",
            json!({"steps":[
                {"tool":"dimension_set","args":{"target":{"feature":"stock","key":"height"},"value":8}},
                {"tool":"dimension_set","args":{"target":{"feature":"stock","key":"unknown"},"value":4}}
            ]}),
        )
        .unwrap();
    assert!(failed.is_err());
    assert_eq!(call(&mut r, "doc_info", json!({}))["named_dimensions"], named, "failed batch restores dimensions");
}

/// 0.1.1 refused an edit that its sketch's driving constraints would not follow. QymCAD 0.2 does not get there: a
/// sketch row it cannot reach is refused by the app with nothing changed, and a tie that turns a side of a polygon
/// takes the polygon's turn (`qymcad-ops` sketch/prep.rs `polygon_gives_turn`), so the two never argue.
#[test]
fn edits_the_sketch_cannot_follow_are_refused_by_the_app_and_a_tied_polygon_gives_up_its_turn() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"name":"t","plane":"XY"}));
    let tri = call(
        &mut r,
        "sketch_add",
        json!({"sketch":"t","entities":[{"type":"polyline","closed":true,"points":[[0,0],[4,0],[0,3]],"dimensioned":false}]}),
    );
    let ids = tri["created"][0]["entities"].clone();
    for (i, v) in [(0, 4), (1, 5), (2, 3)] {
        call(&mut r, "sketch_constrain", json!({"sketch":"t","kind":"distance","refs":[ids[i]],"value":v}));
    }
    let before = call(&mut r, "sketch_info", json!({"sketch":"t"}));
    let rows: Vec<_> =
        before["constraints"].as_array().unwrap().iter().filter(|c| c["value"].is_number()).map(|c| c["index"].clone()).collect();
    assert_eq!(rows.len(), 3, "{before}");
    let doc = call(&mut r, "doc_info", json!({}));
    // A side longer than the other two together: no triangle has it.
    let error = r.call("dimension_set", json!({"target":{"sketch":"t","constraint":rows[2]},"value":20})).unwrap().unwrap_err();
    assert!(error.contains("The sketch cannot reach this value"), "{error}");
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"t"})), before);
    assert_eq!(call(&mut r, "doc_info", json!({})), doc);
    // A reachable value is taken.
    call(&mut r, "dimension_set", json!({"target":{"sketch":"t","constraint":rows[2]},"value":3.5}));
    let row = call(&mut r, "sketch_info", json!({"sketch":"t"}))["constraints"][rows[2].as_u64().unwrap() as usize].clone();
    assert_eq!(row["value"], 3.5, "{row}");

    call(&mut r, "sketch_create", json!({"name":"s","plane":"XY"}));
    let added = call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"polygon","cx":0,"cy":0,"r":2,"sides":6}]}));
    let centre = added["created"][0]["points"][0].clone();
    let side = added["created"][0]["entities"][1].clone();
    let turned = call(&mut r, "dimension_set", json!({"target":{"feature":centre,"key":"turn"},"value":5}));
    assert_eq!(turned["dimension"]["value"], 5.0, "{turned}");
    let figure = turned["dimension"]["target"]["feature"].clone();
    call(&mut r, "sketch_constrain", json!({"sketch":"s","kind":"horizontal","refs":[side]}));
    let held = call(&mut r, "sketch_info", json!({"sketch":"s"}));
    assert_eq!(held["dof"], json!([0, 0]), "{held}");
    let error = r.call("dimension_set", json!({"target":{"feature":figure,"key":"turn"},"value":15})).unwrap().unwrap_err();
    assert!(error.contains("no numeric dimension `turn`"), "{error}");
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"s"})), held);
    // The side count stays the polygon's to edit.
    call(&mut r, "dimension_set", json!({"target":{"feature":figure,"key":"sides"},"value":8}));
    let eight = call(&mut r, "sketch_info", json!({"sketch":"s"}));
    assert_eq!(eight["entities"].as_array().unwrap().len(), 9, "eight sides and the circle: {eight}");
    assert_eq!(eight["dof"], json!([0, 0]), "{eight}");
    assert!(call(&mut r, "doc_info", json!({}))["errors"].as_array().unwrap().is_empty());
}
