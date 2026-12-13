//! Stage 2 review fixes over the registry: selection ids, canonical topology ids, body slots, undo of sketch and
//! extrude, export membership and face sketch axes.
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
fn vertical_edge(r: &mut Registry, body: &Value) -> Value {
    let topo = call(r, "topology", json!({"body":body}));
    topo["edges"].as_array().unwrap().iter().find(|e| e["kind"] == "line" && e["a"][2] != e["b"][2]).unwrap()["id"].clone()
}
/// The block cut through by a 2 x 24 slot: two pieces of 1800 mm³, the second in slot 1 of the cut.
fn split(r: &mut Registry) -> (Value, Value) {
    block(r);
    call(r, "sketch_create", json!({"plane":"XY","name":"cutter"}));
    call(r, "sketch_add", json!({"sketch":"cutter","entities":[{"type":"rect","w":2,"h":24}]}));
    let cut = call(r, "extrude", json!({"sketch":"cutter","height":1,"through":true,"op":"cut","name":"cut"}))["body"].clone();
    let bodies = call(r, "doc_info", json!({}))["bodies"].clone();
    let ids: Vec<_> = bodies.as_array().unwrap().iter().map(|b| b["id"].clone()).collect();
    assert_eq!(ids, vec![cut.clone(), json!({"node":cut,"slot":1})], "{bodies}");
    for b in bodies.as_array().unwrap() {
        assert!((b["volume_mm3"].as_f64().unwrap() - 1800.0).abs() < 1e-6, "{b}");
    }
    (ids[0].clone(), ids[1].clone())
}

#[test]
fn explicit_ids_must_name_current_elements_of_the_right_kind_on_the_body() {
    let mut r = Registry::new();
    let body = block(&mut r);
    let edge = vertical_edge(&mut r, &body);
    let face = call(&mut r, "select", json!({"faces":{"facing":"+z"}}))["faces"][0]["id"].clone();
    let before = call(&mut r, "doc_info", json!({}));
    let hint = "not on body";
    // One valid and one invented id: refused, naming the invented one, nothing changed.
    let e = refused(&mut r, "fillet", json!({"edges":[edge, "123"],"radius":1}));
    assert!(e.contains(&format!("edges [123] {hint} {body}")) && e.contains("call topology on the current body"), "{e}");
    // A face id among edges, an edge id among faces, and an id nested in a description.
    let e = refused(&mut r, "fillet", json!({"edges":[face],"radius":1}));
    assert!(e.contains(&format!("edges [{}] {hint}", face.as_str().unwrap())), "{e}");
    let e = refused(&mut r, "select", json!({"faces":[edge]}));
    assert!(e.contains(&format!("faces [{}] {hint}", edge.as_str().unwrap())), "{e}");
    let e = refused(&mut r, "fillet", json!({"edges":{"edges_of":[edge]},"radius":1}));
    assert!(e.contains(&format!("faces [{}] {hint}", edge.as_str().unwrap())), "{e}");
    let e = refused(&mut r, "fillet", json!({"edges":{"union":[{"along":"z"},["999"]]},"radius":1}));
    assert!(e.contains(&format!("edges [999] {hint}")), "{e}");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
    // An id read from another body is refused on this one.
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"other"}));
    call(&mut r, "sketch_add", json!({"sketch":"other","entities":[{"type":"rect","cx":40,"w":10,"h":10}]}));
    let other = call(&mut r, "extrude", json!({"sketch":"other","height":5,"op":"new_body","name":"other body"}))["body"].clone();
    let foreign = vertical_edge(&mut r, &other);
    let before = call(&mut r, "doc_info", json!({}));
    let e = refused(&mut r, "fillet", json!({"body":body,"edges":[foreign],"radius":1}));
    assert!(e.contains(&format!("edges [{}] {hint} {body}", foreign.as_str().unwrap())), "{e}");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
    // The valid id alone still works.
    let fillet = call(&mut r, "fillet", json!({"body":body,"edges":[edge],"radius":1}));
    assert_eq!(fillet["selection_storage"], "picks");
}

#[test]
fn topology_ids_are_only_canonical_decimal_strings() {
    let mut r = Registry::new();
    block(&mut r);
    for bad in [json!("007"), json!("18446744073709551616"), json!(" 1"), json!("+1"), json!("")] {
        let e = refused(&mut r, "select", json!({"edges":[bad]}));
        assert!(e.contains("decimal u64 topology id"), "{bad}: {e}");
    }
    let e = refused(&mut r, "select", json!({"edges":[7]}));
    assert!(e.contains("lose precision"), "{e}");
    let e = refused(&mut r, "select", json!({"edges":"0"}));
    assert!(e.contains("[0] not on body"), "zero is canonical and checked against the body: {e}");
}

#[test]
fn a_second_body_slot_is_an_object_on_input_and_output() {
    let mut r = Registry::new();
    let (first, piece) = split(&mut r);
    let topo = call(&mut r, "topology", json!({"body":piece}));
    assert_eq!(topo["body"], piece);
    assert_eq!(topo["faces"].as_array().unwrap().len(), 6);
    // Four edges the cut made on the piece have names QymCAD does not resolve back to themselves: an explicit pick
    // of one, or a description frozen to picks that contains one, is refused instead of silently losing it.
    let vertical: Vec<_> = topo["edges"].as_array().unwrap().iter().filter(|e| e["a"][2] != e["b"][2]).cloned().collect();
    assert_eq!(vertical.len(), 4);
    let cut_edge = vertical.iter().find(|e| e["a"][0] == -1.0).unwrap()["id"].clone();
    let before = call(&mut r, "doc_info", json!({}));
    let e = refused(&mut r, "select", json!({"body":piece,"edges":[cut_edge.clone()]}));
    assert!(e.contains(&format!("[{}] of body {piece} cannot be held by their persistent ids", cut_edge.as_str().unwrap())), "{e}");
    let e = refused(&mut r, "select", json!({"body":piece,"edges":{"along":"z"}}));
    assert!(e.contains("cannot be held by their persistent ids"), "{e}");
    let e = refused(&mut r, "fillet", json!({"body":piece,"edges":[cut_edge],"radius":0.5}));
    assert!(e.contains("cannot be held by their persistent ids"), "{e}");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
    let selected = call(&mut r, "select", json!({"body":piece,"edges":{"edges_of":{"facing":"+z"}}}));
    assert_eq!(selected["body"], piece);
    // QymCAD 0.2 finding: the native query also misses the top edge on the cut face, 3 of the 4 rim edges.
    assert_eq!(selected["count"], 3);
    assert!(selected["edges"].as_array().unwrap().iter().all(|e| e["mid"][0] != -1.0), "{selected}");
    // Round D3 (D3-9): a selection with `facing` is stored as the picks it found (was "query").
    assert_eq!(selected["selection_storage"], "picks");
    let top = call(&mut r, "select", json!({"body":piece,"faces":{"facing":"+z"}}));
    assert_eq!((top["body"].clone(), top["count"].clone()), (piece.clone(), json!(1)));
    // A body name stays a literal string, even one that reads as JSON.
    let e = refused(&mut r, "select", json!({"body":piece.to_string(),"faces":"largest"}));
    assert!(e.contains(&format!("no object named `{piece}`")), "{e}");
    let edge = vertical.iter().find(|e| e["a"][0] == -10.0).unwrap()["id"].clone();
    let e = refused(&mut r, "fillet", json!({"body":first,"edges":[edge.clone()],"radius":0.5}));
    assert!(e.contains("not on body"), "an id of the second piece is not on the first: {e}");
    let rounded = call(&mut r, "fillet", json!({"body":piece,"edges":[edge],"radius":0.5,"name":"round piece"}));
    let bodies = rounded["rebuild"]["bodies"].as_array().unwrap().clone();
    let volumes: Vec<f64> = bodies.iter().map(|b| b["volume_mm3"].as_f64().unwrap()).collect();
    // One vertical edge of 10 mm rounded with R0.5 removes (1 - pi/4) * 0.25 * 10 mm³ from the piece only.
    let cut = (1.0 - std::f64::consts::FRAC_PI_4) * 0.25 * 10.0;
    assert!(volumes.iter().any(|v| (v - 1800.0).abs() < 1e-6) && volumes.iter().any(|v| (v - (1800.0 - cut)).abs() < 1e-6), "{bodies:?}");
    assert!(bodies.iter().any(|b| b["id"] == rounded["body"]));
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "fillet");
    assert_eq!(call(&mut r, "topology", json!({"body":piece}))["body"], piece);
}

#[test]
fn undo_after_sketch_add_and_after_extrude_restores_the_document() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"profile"}));
    let doc = call(&mut r, "doc_info", json!({}));
    let sketch = call(&mut r, "sketch_info", json!({"sketch":"profile"}));
    call(&mut r, "sketch_add", json!({"sketch":"profile","entities":[{"type":"rect","w":20,"h":10},{"type":"circle","d":4}]}));
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"profile"}))["contours"].as_array().unwrap().len(), 2);
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "sketch_add");
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"profile"})), sketch);
    assert_eq!(call(&mut r, "doc_info", json!({})), doc);

    call(&mut r, "sketch_add", json!({"sketch":"profile","entities":[{"type":"rect","w":20,"h":10}]}));
    let doc = call(&mut r, "doc_info", json!({}));
    let sketch = call(&mut r, "sketch_info", json!({"sketch":"profile"}));
    let made = call(&mut r, "extrude", json!({"sketch":"profile","height":5,"name":"plate"}));
    assert!((made["rebuild"]["bodies"][0]["volume_mm3"].as_f64().unwrap() - 1000.0).abs() < 1e-6);
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "extrude");
    assert_eq!(call(&mut r, "doc_info", json!({})), doc);
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"profile"})), sketch);
    assert!(r.call("topology", json!({})).unwrap().is_err(), "no body after the undo");
}

/// The vertices of a binary STL file (80-byte header, triangle count, 50 bytes a triangle), checked against the
/// reported triangle count.
fn stl_vertices(path: &std::path::Path, report: &Value) -> Vec<[f32; 3]> {
    let bytes = std::fs::read(path).unwrap();
    let triangles = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
    assert_eq!(bytes.len(), 84 + 50 * triangles);
    assert_eq!(json!(triangles), report["triangles"], "{report}");
    bytes[84..]
        .chunks(50)
        .flat_map(|t| (0..3).map(move |v| std::array::from_fn(|k| f32::from_le_bytes(t[12 + 12 * v + 4 * k..][..4].try_into().unwrap()))))
        .collect()
}

fn vertex_box(vertices: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    vertices.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| {
        (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))
    })
}

#[test]
fn export_after_a_split_writes_both_pieces_or_only_the_listed_piece() {
    let mut r = Registry::new();
    let (first, piece) = split(&mut r);
    let path = crate::scratch::path("stage2-fixes-split.stl");
    let _ = std::fs::remove_file(&path);
    // Step 4b fixes, item 3: a partial list writes only the listed piece (QymCAD 0.2 writes the shown set; the server
    // hides the rest for the write and takes that step back). Was: refused, "exporting a specific list of bodies is
    // not available in QymCAD 0.2".
    let before = call(&mut r, "doc_info", json!({}));
    let one = call(&mut r, "export", json!({"format":"stl","path":path,"bodies":[piece]}));
    let ids: Vec<_> = one["bodies"].as_array().unwrap().iter().map(|b| b["id"].clone()).collect();
    assert_eq!(ids, vec![piece.clone()]);
    assert_eq!(one["skipped_hidden"], json!([]));
    assert!((one["bodies"][0]["mesh_volume_mm3"].as_f64().unwrap() - 1800.0).abs() < 1e-3, "{one}");
    let (lo, hi) = vertex_box(&stl_vertices(&path, &one));
    let side = if hi[0] > 0.0 { 1.0 } else { -1.0 };
    let (near, far) = (side, side * 10.0);
    assert_eq!(
        (lo, hi),
        if side > 0.0 { ([near, -10.0, 0.0], [far, 10.0, 10.0]) } else { ([far, -10.0, 0.0], [near, 10.0, 10.0]) },
        "one piece's box only"
    );
    assert_eq!(call(&mut r, "doc_info", json!({})), before, "the export leaves bodies and visibility as they were");
    std::fs::remove_file(&path).unwrap();
    let all = call(&mut r, "export", json!({"format":"stl","path":path,"bodies":[first, piece]}));
    let ids: Vec<_> = all["bodies"].as_array().unwrap().iter().map(|b| b["id"].clone()).collect();
    assert_eq!(ids, vec![first.clone(), piece.clone()]);
    assert_eq!(all["skipped_hidden"], json!([]));
    assert!(all.get("left_out").is_none());
    for b in all["bodies"].as_array().unwrap() {
        assert!((b["mesh_volume_mm3"].as_f64().unwrap() - 1800.0).abs() < 1e-3, "{b}");
    }
    assert!(path.metadata().unwrap().len() > 84);
    // The file itself holds both pieces: the reported triangles, the block's box, vertices on both sides of the 2 mm
    // slot and none inside it.
    let vertices = stl_vertices(&path, &all);
    assert_eq!(vertex_box(&vertices), ([-10.0, -10.0, 0.0], [10.0, 10.0, 10.0]), "the block's box");
    assert!(vertices.iter().any(|p| p[0] == -10.0) && vertices.iter().any(|p| p[0] == 10.0), "both pieces");
    assert!(vertices.iter().all(|p| p[0].abs() >= 1.0 - 1e-5), "nothing inside the slot");
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn face_sketch_axes_follow_the_face_seen_from_outside() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"p"}));
    call(&mut r, "sketch_add", json!({"sketch":"p","entities":[{"type":"rect","w":10,"h":10}]}));
    let body = call(&mut r, "extrude", json!({"sketch":"p","height":10,"direction":"symmetric"}))["body"].clone();
    // The table in the sketch_create description: outward normal -> sketch x / y.
    let table = [
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        ([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ];
    let faces = call(&mut r, "topology", json!({"body":body}))["faces"].clone();
    for (normal, x, y) in table {
        let face = faces.as_array().unwrap().iter().find(|f| f["normal"] == json!(normal)).unwrap();
        let sketch = call(&mut r, "sketch_create", json!({"plane":{"body":body,"face":face["id"]}}))["sketch"].clone();
        let frame = call(&mut r, "sketch_info", json!({"sketch":sketch}))["world_frame"].clone();
        assert_eq!((frame["x_axis"].clone(), frame["y_axis"].clone()), (json!(x), json!(y)), "normal {normal:?}: {frame}");
    }
}

/// QymCAD 0.2 has no zero and no signed distance dimension. A formula coordinate that is 0 is refused with the
/// formula named and nothing changed; a later parameter edit that takes a formula coordinate to zero or across it
/// is rolled back as a whole.
#[test]
fn a_formula_coordinate_cannot_be_zero_or_cross_zero() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"r","value":5}));
    call(&mut r, "param_set", json!({"name":"z","value":0}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"s"}));
    let before = call(&mut r, "sketch_info", json!({"sketch":"s"}));
    let error = refused(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"circle","cx":"z","cy":"r","d":4}]}));
    assert!(error.contains("is 0 here and QymCAD 0.2 has no zero dimension") && error.contains("`z`"), "{error}");
    assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"s"})), before, "a refused sketch_add left something behind");

    // The polar arc 0 -> 90 with a radius formula is held by its radius dimension `r` and its ends on the centre's axes
    // (stage 3 review, finding 8): created, its ends at (r, 0) and (0, r).
    call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"arc","cx":0,"cy":0,"r":"r","start_angle":0,"end_angle":90}]}));
    let arc = call(&mut r, "sketch_info", json!({"sketch":"s"}));
    let radius = arc["constraints"].as_array().unwrap().iter().filter(|c| c["expr"] == "r").count();
    let at = |x: f64, y: f64| arc["points"].as_array().unwrap().iter().any(|p| p["x"] == x && p["y"] == y);
    assert!(radius == 1 && at(5.0, 0.0) && at(0.0, 5.0), "{arc}");

    // The number 0 and a negative formula are accepted; the point lands where it was asked.
    call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"circle","cx":0,"cy":"r-2","d":4}]}));
    call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"circle","cx":"-r","cy":"r","d":4}]}));
    let placed = call(&mut r, "sketch_info", json!({"sketch":"s"}));
    let at = |x: f64, y: f64| placed["points"].as_array().unwrap().iter().any(|p| p["role"].is_null() && p["x"] == x && p["y"] == y);
    assert!(at(0.0, 3.0) && at(-5.0, 5.0), "{}", placed["points"]);

    // r = 2 takes `r-2` to zero, r = 1 takes it across zero: both are refused and the parameter stays 5.
    for value in [2, 1] {
        let error = refused(&mut r, "param_set", json!({"name":"r","value":value}));
        assert!(error.contains("rolled back"), "{error}");
        assert_eq!(call(&mut r, "sketch_info", json!({"sketch":"s"})), placed, "r = {value} was refused but the sketch changed");
    }
    assert_eq!(call(&mut r, "doc_info", json!({}))["params"][0], json!({"name":"r", "expr":"5", "value":5.0}));
}
