//! Review of steps 2 and 3 (`docs/port-0.2/STAGE3-REVIEW-FIXES.md`, numbers of `REVIEW-S2FIX-S3-ASTRA.md`): each
//! finding reproduced over the registry, the state read back from the session.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

fn call(r: &mut Registry, tool: &str, args: Value) -> Value {
    let c = r.call(tool, args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
    serde_json::from_str(c[0]["text"].as_str().unwrap()).unwrap()
}
fn refused(r: &mut Registry, tool: &str, args: Value) -> String {
    r.call(tool, args.clone()).unwrap().expect_err(&format!("accepted {tool} {args}"))
}
/// A 20 x 20 x 10 block named "stock" (sketch "profile"); returns its body id.
fn block(r: &mut Registry) -> Value {
    call(r, "doc_new", json!({}));
    call(r, "sketch_create", json!({"plane":"XY","name":"profile"}));
    call(r, "sketch_add", json!({"sketch":"profile","entities":[{"type":"rect","w":20,"h":20}]}));
    call(r, "extrude", json!({"sketch":"profile","height":10,"name":"stock"}))["body"].clone()
}
/// The block cut through by a 2 x 24 slot: the piece x in [1, 10] in slot 0, the piece x in [-10, -1] in slot 1.
fn split(r: &mut Registry) -> (Value, Value) {
    block(r);
    call(r, "sketch_create", json!({"plane":"XY","name":"cutter"}));
    call(r, "sketch_add", json!({"sketch":"cutter","entities":[{"type":"rect","w":2,"h":24}]}));
    let cut = call(r, "extrude", json!({"sketch":"cutter","height":1,"through":true,"op":"cut","name":"cut"}))["body"].clone();
    (cut.clone(), json!({"node":cut,"slot":1}))
}
fn edge_where(r: &mut Registry, body: &Value, keep: impl Fn(&Value) -> bool) -> Value {
    let topo = call(r, "topology", json!({"body":body}));
    topo["edges"].as_array().unwrap().iter().find(|e| keep(e)).unwrap_or_else(|| panic!("no such edge: {topo}"))["id"].clone()
}
fn points(info: &Value) -> Vec<(f64, f64)> {
    info["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["role"].is_null())
        .map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap()))
        .collect()
}

/// Finding 1: a call that changes nothing (the same projection again) adds no undo step: undo after it takes back the
/// last real edit.
#[test]
fn f1_a_call_that_changes_nothing_adds_no_undo_step() {
    let mut r = Registry::new();
    let body = block(&mut r);
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"s"}));
    let edge = edge_where(&mut r, &body, |e| e["a"][2] == 10.0 && e["b"][2] == 10.0 && e["a"][1] == -10.0 && e["b"][1] == -10.0);
    let first = call(&mut r, "sketch_project", json!({"sketch":"s","body":body,"edges":[edge.clone()]}));
    call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"line","x1":0,"y1":30,"x2":5,"y2":30}]}));
    let with_line = call(&mut r, "sketch_info", json!({"sketch":"s"}));
    let again = call(&mut r, "sketch_project", json!({"sketch":"s","body":body,"edges":[edge]}));
    assert_eq!(again["projections"], first["projections"], "the same source is reported, not projected again");
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"s"})), with_line, "the repeat changed the sketch");
    let undone = call(&mut r, "undo", json!({}));
    assert_eq!(undone["undone"]["tool"], "sketch_add", "{undone}");
    let after = call(&mut r, "sketch_info", json!({"sketch":"s"}));
    assert_eq!(after["entities"].as_array().unwrap().len(), with_line["entities"].as_array().unwrap().len() - 1, "{after}");
    assert!(!points(&after).contains(&(5.0, 30.0)), "the line is gone: {after}");
    assert!(after["entities"].as_array().unwrap().iter().all(|e| e["projection"].is_u64()), "the projection stays: {after}");
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "sketch_project");
}

/// Finding 2: an explicit id nested in a composed selection must come back as itself, as it must at the root.
#[test]
fn f2_an_explicit_id_inside_a_union_must_resolve_to_itself() {
    let mut r = Registry::new();
    let (_, piece) = split(&mut r);
    let cut_edge = edge_where(&mut r, &piece, |e| e["a"][2] != e["b"][2] && e["a"][0] == -1.0);
    let before = call(&mut r, "doc_info", json!({}));
    let union = json!({"union":[[cut_edge.clone()],{"edges_of":{"facing":"+z"}}]});
    let e = refused(&mut r, "select", json!({"body":piece,"edges":union}));
    assert!(e.contains(&format!("[{}] of body {piece} cannot be held by their persistent ids", cut_edge.as_str().unwrap())), "{e}");
    let e = refused(&mut r, "fillet", json!({"body":piece,"edges":union,"radius":0.5}));
    assert!(e.contains("cannot be held by their persistent ids"), "{e}");
    let minus = json!({"minus":[{"union":[[cut_edge.clone()],{"edges_of":{"facing":"+z"}}]},{"edges_of":{"facing":"-z"}}]});
    let e = refused(&mut r, "select", json!({"body":piece,"edges":minus}));
    assert!(e.contains("cannot be held by their persistent ids"), "{e}");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
}

/// Finding 3: a curve list with one id of another sketch is refused, and the curve stays.
#[test]
fn f3_sketch_edit_refuses_a_partly_foreign_curve_list() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"a"}));
    let line = call(&mut r, "sketch_add", json!({"sketch":"a","entities":[{"type":"line","x1":0,"y1":0,"x2":10,"y2":0}]}))["created"][0]
        ["entities"][0]
        .clone();
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"b"}));
    let foreign = call(&mut r, "sketch_add", json!({"sketch":"b","entities":[{"type":"line","x1":0,"y1":5,"x2":10,"y2":5}]}))["created"][0]
        ["entities"][0]
        .clone();
    let before = call(&mut r, "sketch_info", json!({"sketch":"a"}));
    for op in [json!({"op":"trim","at":[4,0]}), json!({"op":"break","at":[4,0]})] {
        let mut args = op.clone();
        args["sketch"] = json!("a");
        args["curve"] = json!([line, foreign]);
        let e = refused(&mut r, "sketch_edit", args);
        assert!(e.contains("entities must name curves in the selected sketch"), "{op}: {e}");
        assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"a"})), before, "{op}");
    }
}

/// Finding 4: sketch_project takes and returns a body slot; the projection is of the piece asked for.
#[test]
fn f4_sketch_project_keeps_the_body_slot() {
    let mut r = Registry::new();
    let (_, piece) = split(&mut r);
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"s"}));
    // The left edge of the piece's top face (x = -10, along y).
    let edge = edge_where(&mut r, &piece, |e| e["a"][0] == -10.0 && e["b"][0] == -10.0 && e["a"][2] == 10.0 && e["b"][2] == 10.0);
    let out = call(&mut r, "sketch_project", json!({"sketch":"s","body":piece,"edges":[edge]}));
    assert_eq!(out["body"], piece, "{out}");
    assert_eq!(out["projections"][0]["body"], piece, "{out}");
    let info = call(&mut r, "sketch_info", json!({"sketch":"s"}));
    let xs: Vec<f64> = points(&info).into_iter().map(|p| p.0).collect();
    assert!(!xs.is_empty() && xs.iter().all(|x| *x == -10.0), "{info}");
    assert_eq!(info["entities"][0]["projection_body"], piece, "{info}");
    // With no body, the latest body is the piece in slot 1: its outline, not the other piece's.
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"t"}));
    let out = call(&mut r, "sketch_project", json!({"sketch":"t","edges":{"edges_of":{"facing":"+z"}}}));
    assert_eq!(out["body"], piece, "{out}");
    let xs: Vec<f64> = points(&call(&mut r, "sketch_info", json!({"sketch":"t"}))).into_iter().map(|p| p.0).collect();
    assert!(!xs.is_empty() && xs.iter().all(|x| (-10.0..=-1.0).contains(x)), "{xs:?}");
}

/// Finding 10: a linear row's dx keeps its sign when read and when set; the copy lands on that side.
#[test]
fn f10_a_pattern_step_keeps_its_sign() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"s"}));
    let rect =
        call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"rect","w":2,"h":2}]}))["created"][0]["rect_lines"].clone();
    let made = call(&mut r, "sketch_pattern", json!({"sketch":"s","kind":"linear","entities":rect,"count":2,"dx":-10,"dy":0}));
    assert_eq!(made["evaluated"]["dx"], json!(10.0), "{made}");
    assert_eq!(made["directions"]["dx"], "against");
    let xs = |r: &mut Registry| points(&call(r, "sketch_info", json!({"sketch":"s"}))).into_iter().map(|p| p.0).collect::<Vec<_>>();
    let min = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, f64::min);
    let max = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert_eq!((min(&xs(&mut r)), max(&xs(&mut r))), (-11.0, 1.0));
    let dx = json!({"feature":made["pattern"],"key":"dx"});
    let set = call(&mut r, "dimension_set", json!({"target":dx,"value":-4,"name":"Step"}));
    assert_eq!(set["dimension"]["value"], json!(4.0), "{set}");
    assert_eq!(set["dimension"]["direction"], "against");
    call(&mut r, "param_set", json!({"name":"Check","value":"Step"}));
    let info = call(&mut r, "doc_info", json!({}));
    assert_eq!(info["params"][0]["value"], json!(4.0), "{info}");
    assert_eq!((min(&xs(&mut r)), max(&xs(&mut r))), (-5.0, 1.0));
    let set = call(&mut r, "dimension_set", json!({"target":dx,"value":4}));
    assert_eq!(set["dimension"]["value"], json!(4.0), "{set}");
    assert_eq!((min(&xs(&mut r)), max(&xs(&mut r))), (-1.0, 5.0));
    let set = call(&mut r, "dimension_set", json!({"target":dx,"value":"-3 * 2"}));
    assert_eq!(set["dimension"]["value"], json!(6.0), "{set}");
    assert_eq!(set["dimension"]["direction"], "against");
    assert_eq!((min(&xs(&mut r)), max(&xs(&mut r))), (-7.0, 1.0));
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "dimension_set");
    assert_eq!((min(&xs(&mut r)), max(&xs(&mut r))), (-1.0, 5.0));
}

/// Finding 11: a count set through dimension_set meets the sketch_pattern rules (2..=1000, at most 1000 copies).
#[test]
fn f11_pattern_counts_set_by_dimension_keep_the_pattern_rules() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"s"}));
    let rect =
        call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"rect","w":2,"h":2}]}))["created"][0]["rect_lines"].clone();
    let made = call(
        &mut r,
        "sketch_pattern",
        json!({"sketch":"s","kind":"linear","entities":rect,"count":2,"dx":5,"dy":0,"count2":2,"dx2":0,"dy2":5}),
    );
    let before = call(&mut r, "sketch_info", json!({"sketch":"s"}));
    let target = |key: &str| json!({"feature":made["pattern"],"key":key});
    for (key, value, words) in [
        ("count", json!(1), "count must be an integral count from 2 to 1000, got 1"),
        ("count2", json!(2.5), "count2 must be an integral count from 2 to 1000, got 2.5"),
        ("count2", json!(1001), "count2 must be an integral count from 2 to 1000, got 1001"),
        ("count2", json!(600), "1200 copies; a sketch pattern makes at most 1000"),
        ("count", json!(600), "1200 copies; a sketch pattern makes at most 1000"),
    ] {
        let e = refused(&mut r, "dimension_set", json!({"target":target(key),"value":value}));
        assert!(e.contains(words), "{key}={value}: {e}");
        assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"s"})), before);
    }
    call(&mut r, "dimension_set", json!({"target":target("count"),"value":3}));
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"s"}))["entities"].as_array().unwrap().len(), 6 * 6, "3 x 2 rectangles");
}

/// Finding 12: a reversed extrusion's named height is one signed number everywhere: the reply, doc_info and every
/// formula that reads the name.
#[test]
fn f12_a_reversed_height_is_one_signed_number_everywhere() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"s"}));
    call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"rect","w":10,"h":6}]}));
    let body = call(&mut r, "extrude", json!({"sketch":"s","height":4,"direction":"reverse","name":"rev"}))["body"].clone();
    let height = json!({"feature":body,"key":"height"});
    let named = call(&mut r, "dimension_set", json!({"target":height,"name":"Depth"}));
    assert_eq!(named["dimension"]["value"], json!(-4.0), "{named}");
    call(&mut r, "param_set", json!({"name":"copy","value":"Depth"}));
    let info = call(&mut r, "doc_info", json!({}));
    assert_eq!(info["params"][0]["value"], json!(-4.0), "{info}");
    assert_eq!(info["named_dimensions"][0]["value"], json!(-4.0), "{info}");
    let set = call(&mut r, "dimension_set", json!({"target":height,"value":-6}));
    assert_eq!(set["dimension"]["value"], json!(-6.0), "{set}");
    let info = call(&mut r, "doc_info", json!({}));
    assert_eq!(info["params"][0]["value"], json!(-6.0), "{info}");
    let bbox = info["bodies"][0]["bbox"].clone();
    assert_eq!((bbox[2].clone(), bbox[5].clone()), (json!(-6.0), json!(0.0)), "{info}");
    call(&mut r, "param_set", json!({"name":"t","value":6}));
    let set = call(&mut r, "dimension_set", json!({"target":height,"value":"-t/2"}));
    assert_eq!((set["dimension"]["value"].clone(), set["dimension"]["expression"].clone()), (json!(-3.0), json!("-t/2")), "{set}");
    assert_eq!(call(&mut r, "doc_info", json!({}))["params"][0]["value"], json!(-3.0));
}

/// Finding 14: a FIFO with a font or a drawing extension is refused before it is opened, so the call cannot block.
#[test]
fn f14_a_fifo_is_refused_before_it_is_opened() {
    let dir = crate::scratch::path("review-fifo");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"s"}));
    for (name, tool, args) in [
        (
            "font.ttf",
            "sketch_add",
            json!({"sketch":"s","entities":[{"type":"text","text":"A","at":[0,0],"height":10,"font":{"path":dir.join("font.ttf")}}]}),
        ),
        ("drawing.dxf", "sketch_import", json!({"path":dir.join("drawing.dxf"),"plane":"XY"})),
    ] {
        let fifo = dir.join(name);
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        // Should the server open the FIFO, a writer that appears 3 s later releases it.
        let writer = {
            let fifo = fifo.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(3));
                let _ = std::fs::OpenOptions::new().read(true).write(true).open(fifo);
            })
        };
        let started = std::time::Instant::now();
        let e = refused(&mut r, tool, args);
        let waited = started.elapsed();
        assert!(e.contains("not a regular file"), "{name}: {e}");
        assert!(waited < std::time::Duration::from_secs(2), "{name}: the call waited {waited:?} on the FIFO");
        writer.join().unwrap();
    }
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"s"}))["entities"], json!([]));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Finding 17: a batch step that updates an existing pattern does not report it as created; a create does.
#[test]
fn f17_batch_reports_a_pattern_created_only_by_a_create() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"s"}));
    let rect =
        call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"rect","w":2,"h":2}]}))["created"][0]["rect_lines"].clone();
    let created = call(
        &mut r,
        "batch",
        json!({"steps":[{"tool":"sketch_pattern","args":{"sketch":"s","kind":"linear","entities":rect,"count":2,"dx":5,"dy":0}}]}),
    );
    let pattern = created["steps"][0]["created"]["id"].clone();
    assert!(pattern.is_u64(), "a create reports the pattern: {created}");
    let updated = call(
        &mut r,
        "batch",
        json!({"steps":[{"tool":"sketch_pattern","args":{"sketch":"s","pattern":pattern,"kind":"linear","count":3,"dx":5,"dy":0}}]}),
    );
    assert!(updated["steps"][0].get("created").is_none(), "an update created nothing: {updated}");
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"s"}))["entities"].as_array().unwrap().len(), 3 * 6);
}

/// Finding 18: a sketch name that reads as an id is refused, as sketch_import refuses it.
#[test]
fn f18_a_numeric_sketch_name_is_refused() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    let before = call(&mut r, "doc_info", json!({}));
    let e = refused(&mut r, "sketch_create", json!({"plane":"XY","name":"12345"}));
    assert!(e.contains("object name `12345` is interpreted as an id; choose a nonnumeric name"), "{e}");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
    let made = call(&mut r, "sketch_create", json!({"plane":"XY","name":"s12345"}));
    assert_eq!(
        call(&mut r, "sketch_info", json!({"sketch":"s12345"}))["dof"],
        call(&mut r, "sketch_info", json!({"sketch":made["sketch"]}))["dof"]
    );
}
