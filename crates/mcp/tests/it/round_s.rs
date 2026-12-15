//! Round S (security audit, U6 F1, U7 F1, F2, F4, F6): every list, text and name an agent sends has a limit, said in
//! the argument's description and checked before any work; the document is unchanged by a refusal.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

fn call(r: &mut Registry, tool: &str, args: Value) -> Value {
    let c = r.call(tool, args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
    serde_json::from_str(c[0]["text"].as_str().unwrap()).unwrap()
}
/// Refused with these words, and the document reads as before.
fn refused(r: &mut Registry, tool: &str, args: Value, words: &str) {
    let before = call(r, "doc_info", json!({}));
    let error = r.call(tool, args.clone()).unwrap().expect_err(&format!("accepted {tool}"));
    assert!(error.contains(words), "{tool}: {words}: {}", &error[..error.len().min(400)]);
    assert_eq!(call(r, "doc_info", json!({})), before, "{tool}: a refusal changed the document");
}
fn block(r: &mut Registry) -> Value {
    call(r, "doc_new", json!({}));
    call(r, "sketch_create", json!({"plane":"XY","name":"s"}));
    call(r, "sketch_add", json!({"sketch":"s","entities":[{"type":"rect","w":20,"h":20}]}));
    call(r, "extrude", json!({"sketch":"s","height":10,"name":"stock"}))["body"].clone()
}
fn ids(n: usize) -> Value {
    json!((1..=n as u64).collect::<Vec<_>>())
}

/// U6 F1 / U7 F4: a text past 4096 characters is refused before the font is read or a glyph traced.
#[test]
fn text_past_4096_characters_is_refused() {
    let mut r = Registry::new();
    block(&mut r);
    let text = format!("A{}", " ".repeat(4096));
    let entity = json!({"type":"text","text":text,"at":[0,0],"height":5});
    refused(&mut r, "sketch_add", json!({"sketch":"s","entities":[entity]}), "text has 4097 characters, at most 4096");
}

/// U7 F1: the lists of sketch and feature tools hold at most 1000 items.
#[test]
fn list_arguments_past_1000_items_are_refused() {
    let mut r = Registry::new();
    block(&mut r);
    let points: Vec<Value> = (0..1001).map(|i| json!({"type":"point","x":i,"y":0})).collect();
    refused(&mut r, "sketch_add", json!({"sketch":"s","entities":points}), "`entities` has 1001 items, at most 1000");
    let line: Vec<Value> = (0..1001).map(|i| json!([i, i % 2])).collect();
    for kind in ["polyline", "spline"] {
        refused(
            &mut r,
            "sketch_add",
            json!({"sketch":"s","entities":[{"type":kind,"points":line}]}),
            "`points` has 1001 items, at most 1000",
        );
    }
    for op in ["move", "copy"] {
        refused(&mut r, "sketch_edit", json!({"op":op,"sketch":"s","entities":ids(1001),"dx":1,"dy":0}), "`entities` has 1001 items");
    }
    refused(
        &mut r,
        "sketch_edit",
        json!({"op":"rotate","sketch":"s","entities":ids(1001),"centre":[0,0],"angle":5}),
        "`entities` has 1001",
    );
    refused(&mut r, "sketch_edit", json!({"op":"construction","sketch":"s","entities":ids(1001),"to":true}), "`entities` has 1001");
    refused(
        &mut r,
        "sketch_edit",
        json!({"op":"offset","sketch":"s","curves":ids(1001),"distance":1,"toward":[0,0]}),
        "`curves` has 1001 items",
    );
    refused(
        &mut r,
        "sketch_pattern",
        json!({"sketch":"s","entities":ids(1001),"kind":"linear","count":2,"dx":30,"dy":0}),
        "`entities` has 1001",
    );
    let at: Vec<Value> = (0..1001).map(|_| json!([1, 1])).collect();
    refused(&mut r, "extrude", json!({"sketch":"s","height":1,"profiles_at":at}), "`profiles_at` has 1001 items");
    refused(&mut r, "extrude", json!({"sketch":"s","height":1,"profiles":ids(1001)}), "`profiles` has 1001 items");
    let sections: Vec<Value> = (0..1001).map(|_| json!({"sketch":"s"})).collect();
    refused(&mut r, "loft", json!({"sections":sections}), "`sections` has 1001 items");
    let parts: Vec<Value> = (0..1001).map(|_| json!("stock")).collect();
    refused(&mut r, "stitch", json!({"parts":parts}), "`parts` has 1001 items");
    // 1000 is still taken.
    let line: Vec<Value> = (0..1000).map(|i| json!([i, i % 2])).collect();
    call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"polyline","points":line,"dimensioned":false}]}));
}

/// U7 F2: a union of one-id lists counted as one part, each list checked against the body on its own: the ids and
/// parts of one selection are held to 10 000 in all.
#[test]
fn a_selection_past_10000_ids_and_parts_is_refused() {
    let mut r = Registry::new();
    let body = block(&mut r);
    let face = call(&mut r, "topology", json!({"body":body}))["faces"][0]["id"].clone();
    let union: Vec<Value> = (0..5000).map(|_| json!([face.clone()])).collect();
    refused(&mut r, "select", json!({"faces":{"union":union}}), "at most 10000");
    let union: Vec<Value> = (0..3000).map(|_| json!([face.clone()])).collect();
    assert_eq!(call(&mut r, "select", json!({"faces":{"union":union}}))["count"], 1);
}

/// U7 F6: every tool's `name` has the rule of `rename` and `part_new`: no control characters, at most 256
/// characters, in a single call and in a batch step; each tool's schema says so.
#[test]
fn names_have_one_rule_in_every_tool() {
    let mut r = Registry::new();
    block(&mut r);
    refused(&mut r, "extrude", json!({"sketch":"s","height":1,"name":"bell\u{7}"}), "`name` must not contain Unicode control characters");
    refused(&mut r, "plane_offset", json!({"base":"XY","dist":5,"name":"x".repeat(257)}), "`name` is 257 characters long, at most 256");
    let step = json!({"tool":"extrude","args":{"sketch":"s","height":1,"name":"two\nlines"}});
    refused(&mut r, "batch", json!({"steps":[step]}), "control characters");
    call(&mut r, "plane_offset", json!({"base":"XY","dist":5,"name":"x".repeat(256)}));
    // A character that reorders or hides text is refused in the words for a control character; a joiner is not.
    let hidden = "characters that reorder or hide text";
    refused(&mut r, "extrude", json!({"sketch":"s","height":1,"name":"gnp\u{202E}"}), hidden);
    refused(&mut r, "param_set", json!({"name":"new\u{200B}","value":1}), hidden);
    call(&mut r, "plane_offset", json!({"base":"XY","dist":6,"name":"a\u{200D}b"}));
    let list = r.list();
    let mut named = 0;
    for tool in &list {
        // `param_delete` names what is there (R11-6); every other `name` is created or set.
        if let Some(name) = tool["inputSchema"]["properties"].get("name").filter(|_| tool["name"] != "param_delete") {
            named += 1;
            assert!(name["description"].as_str().unwrap_or_default().contains("At most 256 chars, no control chars."), "{}", tool["name"]);
        }
    }
    assert!(named > 20, "{named} tools take a name");
}

/// U3 F2: the engine resolves the path it opens, so `doc_open` refuses a symbolic link at the end of the path before
/// it gets there (the tool's path check), as `docs/SECURITY.md` now says.
#[test]
fn doc_open_refuses_a_symbolic_link_at_the_end() {
    let dir = crate::scratch::path("round-s-open-link");
    std::fs::create_dir_all(&dir).unwrap();
    let saved = dir.join("part.qcad");
    let link = dir.join("link.qcad");
    let _ = std::fs::remove_file(&link);
    let mut r = Registry::new();
    block(&mut r);
    call(&mut r, "doc_save", json!({"path":saved, "overwrite":true}));
    std::os::unix::fs::symlink(&saved, &link).unwrap();
    let error = r.call("doc_open", json!({"path":link})).unwrap().expect_err("opened through a link");
    assert!(error.contains("symbolic link"), "{error}");
    call(&mut r, "doc_open", json!({"path":saved}));
}

/// R11-6: the name rule holds for names a call creates or sets, not for a name that refers to what is there: a
/// parameter with a longer name (written by the app, here by the engine) can still be changed and deleted, while a new
/// one is held to the rule. `hole.points` is a list like the others.
#[test]
fn a_name_that_refers_to_an_existing_parameter_is_not_held_to_the_rule() {
    let long = format!("p{}", "x".repeat(299));
    let path = crate::scratch::path("round-s-long-parameter.qcad");
    let mut s = qymcad_engine::Session::new_part().unwrap();
    s.param_set(&long, &qymcad_engine::Num::Value(5.0)).unwrap();
    s.save_with_overwrite(Some(&path), true, true).unwrap();
    let mut r = Registry::new();
    call(&mut r, "doc_open", json!({"path":path}));
    call(&mut r, "param_set", json!({"name":long, "value":6}));
    // S3-4: the engine looks a parameter up by its trimmed name; so does the check of whether it is there.
    call(&mut r, "param_set", json!({"name":format!(" {long}\t"), "value":6}));
    let step = json!({"tool":"param_set","args":{"name":long, "value":7}});
    call(&mut r, "batch", json!({"steps":[step]}));
    refused(&mut r, "param_set", json!({"name":format!("q{}", "x".repeat(299)), "value":1}), "`name` is 300 characters long, at most 256");
    refused(&mut r, "param_set", json!({"name":"new\u{7}", "value":1}), "control characters");
    call(&mut r, "param_delete", json!({"name":long}));
    assert!(call(&mut r, "doc_info", json!({}))["params"].as_array().is_none_or(|p| p.is_empty()));
    block(&mut r);
    let points = ids(1001);
    refused(&mut r, "hole", json!({"sketch":"s","points":points,"depth":1,"diameter":2}), "`points` has 1001 items, at most 1000");
    // The other lists left without a limit by round S.
    let step = crate::scratch::path("round-s-none.step");
    let bodies: Vec<Value> = (0..1001).map(|_| json!("stock")).collect();
    let names: Vec<Value> = (0..1001).map(|i| json!(format!("piece{i}"))).collect();
    let kinds: Vec<Value> = (0..1001).map(|_| json!("plane")).collect();
    for (tool, args, words) in [
        ("import", json!({"path":step, "solids":ids(1001)}), "`solids` has 1001 items"),
        ("export", json!({"path":crate::scratch::path("round-s.stl"), "format":"stl", "bodies":bodies}), "`bodies` has 1001 items"),
        ("render", json!({"bodies":bodies}), "`bodies` has 1001 items"),
        ("body_boolean", json!({"a":"stock","b":"stock","piece_names":names}), "`piece_names` has 1001 items"),
        ("split", json!({"plane":"XY","offset":5,"piece_names":names}), "`piece_names` has 1001 items"),
        ("sketch_constrain", json!({"sketch":"s","kind":"fix","refs":ids(1001)}), "`refs` has 1001 items"),
        ("topology", json!({"face_kind":kinds}), "`face_kind` has 1001 items"),
        ("topology", json!({"edge_kind":(0..1001).map(|_| json!("line")).collect::<Vec<_>>()}), "`edge_kind` has 1001 items"),
    ] {
        let error = r.call(tool, args).unwrap().expect_err(tool);
        assert!(error.contains(words), "{tool}: {}", &error[..error.len().min(300)]);
    }
    let list = r.list();
    let delete = list.iter().find(|t| t["name"] == "param_delete").unwrap();
    assert!(!delete["inputSchema"]["properties"]["name"]["description"].as_str().unwrap().contains("At most 256"));
}
