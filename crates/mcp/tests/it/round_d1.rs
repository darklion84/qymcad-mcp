//! Round D1 of the QymCAD 0.2 port: the findings of review R5 (assemblies) and the notes on the visual samples, each
//! reproduced here first and then held: export of a clone of a several-body Part, the body a tool takes by default,
//! joints losing their anchors, part_delete and what other Parts build on it, volumes after assembly calls.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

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
fn close(actual: f64, expected: f64, tol: f64, what: &str) {
    assert!((actual - expected).abs() <= tol, "{what}: actual {actual}, expected {expected}");
}
fn boxes_close(got: &Value, want: [f64; 6], tol: f64, what: &str) {
    for (k, w) in want.iter().enumerate() {
        close(got[k].as_f64().unwrap_or_else(|| panic!("{what}: {got}")), *w, tol, what);
    }
}
fn body<'a>(info: &'a Value, name: &str) -> &'a Value {
    info["bodies"].as_array().unwrap().iter().find(|b| b["name"] == name).unwrap_or_else(|| panic!("{name}: {info}"))
}
/// A block `w` × `h` × `z` centred on (`cx`, `cy`) on XY of the active Part, its feature and body named `name`.
fn block(r: &mut Registry, name: &str, cx: f64, cy: f64, w: f64, h: f64, z: f64) -> Value {
    let sk = format!("{name}-sk");
    call(r, "sketch_create", json!({"plane":"XY","name":sk}));
    call(r, "sketch_add", json!({"sketch":sk,"entities":[{"type":"rect","cx":cx,"cy":cy,"w":w,"h":h}]}));
    call(r, "extrude", json!({"sketch":sk,"height":z,"op":"new_body","name":name}))
}
fn first_part(r: &mut Registry, name: &str) -> u64 {
    let id = call(r, "doc_info", json!({}))["active_component"].as_u64().unwrap();
    call(r, "rename", json!({"target":{"part":id},"name":name}));
    id
}
/// Every solid body of doc_info has an exact volume, and no warning says it has none.
fn volumes_known(r: &mut Registry, when: &str) {
    let info = call(r, "doc_info", json!({}));
    for b in info["bodies"].as_array().unwrap().iter().filter(|b| b["sheet"] == false) {
        assert!(b["volume_mm3"].is_number(), "{when}: {b}");
    }
    assert!(!info["warnings"].to_string().contains("Exact body volume is unavailable"), "{when}: {}", info["warnings"]);
}

/// D1-13 (R5-14, samples note 1): after part_new, part_place, part_instance, an empty sketch and a batch of them,
/// every solid still reports its exact volume, in doc_info and in the call's own local_metrics.
#[test]
fn d1_13_assembly_calls_keep_the_exact_volumes() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    first_part(&mut r, "A");
    block(&mut r, "a", 0., 0., 10., 10., 10.);
    volumes_known(&mut r, "after extrude");
    call(&mut r, "part_new", json!({"name":"B"}));
    volumes_known(&mut r, "after part_new");
    let placed = call(&mut r, "part_place", json!({"part":"A","translation_mm":[5, 0, 0]}));
    close(placed["local_metrics"][0]["volume_mm3"].as_f64().unwrap_or_else(|| panic!("{placed}")), 1000., 1e-6, "place metrics");
    volumes_known(&mut r, "after part_place");
    let clone = call(&mut r, "part_instance", json!({"source":"A","name":"A2"}));
    close(clone["local_metrics"][0]["volume_mm3"].as_f64().unwrap_or_else(|| panic!("{clone}")), 1000., 1e-6, "clone metrics");
    volumes_known(&mut r, "after part_instance");
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"empty"}));
    volumes_known(&mut r, "after an empty sketch");
    call(
        &mut r,
        "batch",
        json!({"steps":[{"tool":"part_place","args":{"part":"A","translation_mm":[0, 7, 0]}},
        {"tool":"part_new","args":{"name":"C"}}]}),
    );
    volumes_known(&mut r, "after a batch");
    let copied = call(&mut r, "part_copy", json!({"source":"A","name":"A3","translation_mm":[0, 50, 0]}));
    close(copied["local_metrics"][0]["volume_mm3"].as_f64().unwrap_or_else(|| panic!("{copied}")), 1000., 1e-6, "copy metrics");
    volumes_known(&mut r, "after part_copy");
    call(&mut r, "ground", json!({"part":"A3","grounded":true}));
    volumes_known(&mut r, "after ground");
}

/// D1-2 (R5-2): a tool without body works in the active Part only. In an empty Part B it does not reach the only body
/// of Part A; at the root of several Parts it asks for body.
#[test]
fn d1_2_a_tool_without_body_stays_in_the_active_part() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    first_part(&mut r, "A");
    block(&mut r, "a", 0., 0., 10., 10., 10.);
    call(&mut r, "part_new", json!({"name":"B"}));
    let error = refused(&mut r, "move", json!({"dx":5}));
    assert!(error.contains("Part B") && error.contains("pass body"), "{error}");
    let error = refused(&mut r, "topology", json!({}));
    assert!(error.contains("Part B") && error.contains("pass body"), "{error}");
    let error = refused(&mut r, "fillet", json!({"edges":{"extreme":"+z"},"radius":1}));
    assert!(error.contains("Part B"), "{error}");
    // The body named works across Parts as before.
    call(&mut r, "topology", json!({"body":"a"}));
    block(&mut r, "b", 0., 0., 4., 4., 4.);
    let moved = call(&mut r, "move", json!({"dx":5}));
    let info = call(&mut r, "doc_info", json!({}));
    assert_eq!(body(&info, "a")["bbox_local"], json!([-5.0, -5.0, 0.0, 5.0, 5.0, 10.0]), "A is untouched: {moved}");
    // At the root of several Parts: body is required.
    call(&mut r, "part_select", json!({"part":{"root":true}}));
    let error = refused(&mut r, "topology", json!({}));
    assert!(error.contains("root") && error.contains("pass body"), "{error}");
    call(&mut r, "topology", json!({"body":"a"}));
}

/// The bboxes of the pieces a mesh file holds, read back by import_mesh into a new document, sorted.
fn read_back_mesh(r: &mut Registry, path: &std::path::Path) -> Vec<Vec<f64>> {
    call(r, "doc_new", json!({}));
    let landed = call(r, "import_mesh", json!({"path":path}));
    let mut boxes: Vec<Vec<f64>> = landed["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["bbox"].as_array().unwrap().iter().map(|v| (v.as_f64().unwrap() * 1000.).round() / 1000.).collect())
        .collect();
    boxes.sort_by(|a, b| a.partial_cmp(b).unwrap());
    boxes
}

/// Part A with two different blocks, "small" 10×10×10 at the origin and "big" 40×20×5 at x 50, and its clone A2 placed
/// at y 100.
fn two_body_clone(r: &mut Registry) {
    call(r, "doc_new", json!({}));
    first_part(r, "A");
    block(r, "small", 0., 0., 10., 10., 10.);
    block(r, "big", 50., 0., 40., 20., 5.);
    call(r, "part_instance", json!({"source":"A","name":"A2","translation_mm":[0, 100, 0]}));
}

/// D1-1 (R5-1): QymCAD 0.2 writes every body of a clone of a several-body Part as the first body of its source
/// (`qymcad-session/src/export.rs` `repeated`). Such a file is refused with the way out; the clone written without its
/// source (and the source without the clone) comes back with the right bodies.
#[test]
fn d1_1_a_clone_of_a_several_body_part_is_not_written_as_its_first_body() {
    let dir = crate::scratch::path("d1-1-clone-export");
    std::fs::create_dir_all(&dir).unwrap();
    let small = |dy: f64| vec![-5., -5. + dy, 0., 5., 5. + dy, 10.];
    let big = |dy: f64| vec![30., -10. + dy, 0., 70., 10. + dy, 5.];
    let mut want = vec![small(0.), big(0.), small(100.), big(100.)];
    want.sort_by(|a, b| a.partial_cmp(b).unwrap());
    for format in ["3mf", "obj", "glb", "stl", "step"] {
        let mut r = Registry::new();
        two_body_clone(&mut r);
        let path = dir.join(format!("all.{format}"));
        let before = call(&mut r, "doc_info", json!({}));
        match r.call("export", json!({"format":format,"path":path})).unwrap() {
            Err(error) => {
                assert!(error.contains("clone") && error.contains("part_copy") && error.contains("unchanged"), "{format}: {error}");
                assert_eq!(call(&mut r, "doc_info", json!({})), before, "{format}");
                assert!(!path.exists(), "{format}: no file is published");
            }
            Ok(_) if format == "step" => {
                call(&mut r, "doc_new", json!({}));
                let landed = call(&mut r, "import", json!({"path":path}));
                let mut volumes: Vec<f64> =
                    landed["bodies"].as_array().unwrap().iter().map(|b| b["volume_mm3"].as_f64().unwrap().round()).collect();
                volumes.sort_by(f64::total_cmp);
                assert_eq!(volumes, [1000., 1000., 4000., 4000.], "{format}: {landed}");
            }
            Ok(_) if format == "stl" => {
                let got = read_back_mesh(&mut r, &path);
                assert_eq!(got, [vec![-5., -10., 0., 70., 110., 10.]], "{format}");
            }
            Ok(_) => assert_eq!(read_back_mesh(&mut r, &path), want, "{format}"),
        }
    }
    // Without the clone or without its source the app writes every body as it is.
    let mut r = Registry::new();
    two_body_clone(&mut r);
    let info = call(&mut r, "doc_info", json!({}));
    let of = |owner: &str| -> Vec<Value> {
        let part = info["components"].as_array().unwrap().iter().find(|c| c["name"] == owner).unwrap()["id"].clone();
        info["bodies"].as_array().unwrap().iter().filter(|b| b["owner_part"] == part).map(|b| b["id"].clone()).collect()
    };
    let (source, clone) = (of("A"), of("A2"));
    assert_eq!((source.len(), clone.len()), (2, 2), "{info}");
    for (bodies, dy) in [(clone, 100.), (source, 0.)] {
        let path = dir.join(format!("part-{dy}.3mf"));
        call(&mut r, "export", json!({"format":"3mf","path":path,"bodies":bodies}));
        let mut want = vec![small(dy), big(dy)];
        want.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut back = Registry::new();
        assert_eq!(read_back_mesh(&mut back, &path), want, "{dy}");
    }
}

/// D1-4 (R5-4): part_delete does not take, without a word, the operations of other Parts built on the deleted Part (a
/// projection of its edges and the body extruded from it): it is refused and names them; with them gone it deletes.
#[test]
fn d1_4_part_delete_refuses_what_other_parts_build_on_it() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    first_part(&mut r, "A");
    block(&mut r, "a", 0., 0., 10., 10., 2.);
    call(&mut r, "part_new", json!({"name":"B"}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"in B"}));
    call(&mut r, "sketch_project", json!({"sketch":"in B","body":"a","edges":{"edges_of":{"facing":"+z"}}}));
    call(&mut r, "extrude", json!({"sketch":"in B","height":3,"op":"new_body","name":"b"}));
    let error = refused(&mut r, "part_delete", json!({"part":"A"}));
    assert!(error.contains("in B") && error.contains("b (") && error.contains("unchanged"), "{error}");
    // the undo after the refusal takes back the extrusion, not a part of the refused call
    call(&mut r, "undo", json!({}));
    assert!(call(&mut r, "doc_info", json!({}))["bodies"].as_array().unwrap().iter().all(|b| b["name"] != "b"));
    let sketch =
        call(&mut r, "doc_info", json!({}))["timeline"].as_array().unwrap().iter().find(|n| n["name"] == "in B").unwrap()["id"].clone();
    call(&mut r, "feature_delete", json!({"feature":sketch}));
    let deleted = call(&mut r, "part_delete", json!({"part":"A"}));
    assert_eq!(deleted["changed"], true, "{deleted}");
}

/// A 600×800×700 carcass in Part "carcass" and a 500×600×150 drawer in Part "drawer" 100 above it, held by a Rigid
/// joint between the carcass's +X face and the drawer's -X face as built.
fn rigid_pair(r: &mut Registry) {
    call(r, "doc_new", json!({}));
    first_part(r, "carcass");
    call(r, "param_set", json!({"name":"ch","value":700}));
    call(r, "sketch_create", json!({"plane":"XY","name":"carcass-sk"}));
    call(r, "sketch_add", json!({"sketch":"carcass-sk","entities":[{"type":"rect","cx":0,"cy":0,"w":600,"h":800}]}));
    call(r, "extrude", json!({"sketch":"carcass-sk","height":"ch","op":"new_body","name":"carcass-box"}));
    call(r, "part_new", json!({"name":"drawer"}));
    block(r, "drawer-box", 0., 0., 500., 600., 150.);
    call(r, "part_place", json!({"part":"drawer","translation_mm":[0, 0, 100]}));
    let made = call(
        r,
        "joint_create",
        json!({"kind":"rigid","mode":"as_built",
        "a":{"body":"carcass-box","face":{"facing":"+x"}},"b":{"body":"drawer-box","face":{"facing":"-x"}}}),
    );
    assert_eq!(made["diagnostics"]["healthy"], true, "{made}");
}

/// D1-3 (R5-3): an edit after which a joint first loses its anchor (QymCAD 0.2: Fault, "anchor not placed") is
/// refused atomically, as a new conflict is: a history_rollback or a suppression that takes the anchored body away
/// (the 0.1.1 rule of F-160: "edit would invalidate anchors of joints"). An edit that keeps the face goes through.
#[test]
fn d1_3_an_edit_that_takes_a_joints_anchor_away_is_refused() {
    let mut r = Registry::new();
    rigid_pair(&mut r);
    call(&mut r, "part_select", json!({"part":"carcass"}));
    let error = refused(&mut r, "history_rollback", json!({"position":"start"}));
    assert!(error.contains("joint") && error.contains("unchanged"), "{error}");
    let error = refused(&mut r, "feature_suppress", json!({"feature":"carcass-box","suppressed":true}));
    assert!(error.contains("joint") && error.contains("unchanged"), "{error}");
    let error = r.call("batch", json!({"steps":[{"tool":"feature_suppress","args":{"feature":"carcass-box","suppressed":true}}]})).unwrap();
    assert!(error.is_err(), "{error:?}");
    // the face stays where it was: the edit goes through and the joint holds
    call(&mut r, "param_set", json!({"name":"ch","value":650}));
    let info = call(&mut r, "assembly_info", json!({}));
    assert_eq!(info["healthy"], true, "{info}");
}

/// D1-14 (R5-15): a clone or a copy named "123" could not be reached by name (it reads as an id); the name check of
/// part_new and rename refuses it before anything is made.
#[test]
fn d1_14_a_clone_or_copy_name_that_reads_as_an_id_is_refused() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    first_part(&mut r, "A");
    block(&mut r, "a", 0., 0., 10., 10., 10.);
    for tool in ["part_instance", "part_copy"] {
        let error = refused(&mut r, tool, json!({"source":"A","name":" 123 "}));
        assert!(error.contains("interpreted as an id"), "{tool}: {error}");
    }
    let error = refused(&mut r, "part_new", json!({"name":"123"}));
    assert!(error.contains("interpreted as an id"), "{error}");
}

/// D1-8 (samples note 6): topology and select of a body a later feature consumed answer that body as it was built,
/// as the 0.1.1 server did (`topo_body` checks that the body was built, not that it is current); a body that is not
/// built at all is refused.
#[test]
fn d1_8_topology_of_a_consumed_body_reads_it_as_built_as_0_1_1_did() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    let made = block(&mut r, "plate", 0., 0., 20., 20., 5.);
    let plate = made["body"].clone();
    call(&mut r, "fillet", json!({"edges":{"along":"z"},"radius":1}));
    let old = call(&mut r, "topology", json!({"body":plate}));
    assert_eq!(old["faces"].as_array().unwrap().len(), 6, "{old}");
    let current = call(&mut r, "topology", json!({}));
    assert_eq!(current["faces"].as_array().unwrap().len(), 10, "{current}");
    let error = r.call("topology", json!({"body":987654})).unwrap().unwrap_err();
    assert!(error.contains("987654"), "{error}");
}

/// D1-16 (samples note 10): the render caption normalises a negative zero as doc_info does ("z 0..10", not
/// "x -0..10"), for Parts turned half about Z whose boxes touch the zero plane.
#[test]
fn d1_16_the_render_caption_has_no_negative_zero() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    first_part(&mut r, "A");
    block(&mut r, "a", -5., 5., 10., 10., 10.);
    call(&mut r, "part_new", json!({"name":"B"}));
    block(&mut r, "b", -5., 5., 10., 10., 10.);
    // x -10..0 turned half about Z: x = -x - y sin(180°), the low end -1.2e-15 for y 10
    call(&mut r, "part_place", json!({"part":"B","translation_mm":[0, 0, 0],"rotation":{"axis":[0, 0, 1],"angle_deg":180}}));
    call(&mut r, "part_place", json!({"part":"A","translation_mm":[0, 0, 0],"rotation":{"axis":[0, 0, 1],"angle_deg":180}}));
    let content = r.call("render", json!({"view":"iso"})).unwrap().unwrap();
    let caption = content[1]["text"].as_str().unwrap().to_owned();
    assert!(!caption.contains("-0..") && !caption.contains("..-0 "), "{caption}");
    let info = call(&mut r, "doc_info", json!({}));
    assert!(!info["bodies"].to_string().contains("-0.0,"), "{info}");
}

/// D1-15/16: doc_info says when the placement fields appear (several Parts or a placed Part, as 0.1.1) and what its
/// boxes are measured on; a single-Part document gives bbox only, a second Part brings the fields.
#[test]
fn d1_15_doc_info_promises_the_placement_fields_where_it_gives_them() {
    let tools = Registry::new().list();
    let doc_info = tools.iter().find(|t| t["name"] == "doc_info").unwrap()["description"].as_str().unwrap().to_owned();
    assert!(doc_info.contains("once there are several Parts or a placed Part, also owner_part, world_transform, bbox_local, bbox_world"));
    assert!(!doc_info.contains("fresh tessellation with 0.005 mm"), "stale: {doc_info}");
    assert!(doc_info.contains("bbox_world is the display mesh's vertices placed in the world"));
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    block(&mut r, "a", 0., 0., 10., 10., 10.);
    let single = call(&mut r, "doc_info", json!({}));
    let fields = ["owner_part", "world_transform", "bbox_local", "bbox_world", "bbox_frame"];
    assert!(fields.iter().all(|f| single["bodies"][0].get(*f).is_none()), "{single}");
    call(&mut r, "part_new", json!({"name":"B"}));
    let several = call(&mut r, "doc_info", json!({}));
    assert!(fields.iter().all(|f| several["bodies"][0].get(*f).is_some()), "{several}");
    assert_eq!(several["bodies"][0]["bbox"], several["bodies"][0]["bbox_local"]);
}

fn part_bodies(r: &mut Registry, part: &str) -> Vec<Value> {
    let info = call(r, "doc_info", json!({}));
    let id = info["components"].as_array().unwrap().iter().find(|c| c["name"] == part).unwrap_or_else(|| panic!("{part}"))["id"].clone();
    let all = info["bodies"].as_array().unwrap();
    // a single-Part document has no owner_part fields: every body is the Part's
    all.iter().filter(|b| b.get("owner_part").is_none() || b["owner_part"] == id).cloned().collect()
}

/// D1-9 (R5-9): with the source's rollback marker before its chamfer, the app's paste copies the chamfer and builds
/// it in the copy (the marker is not copied), so the copy is not the source as it stands and body_map would pair the
/// bodies wrongly: such a copy is refused; with the marker at the end it copies.
#[test]
fn d1_9_a_copy_of_a_part_with_its_rollback_marker_moved_is_refused() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    first_part(&mut r, "A");
    block(&mut r, "a", 0., 0., 10., 10., 10.);
    call(&mut r, "chamfer", json!({"edges":{"extreme":"+z"},"dist":1}));
    call(&mut r, "part_new", json!({"name":"B"}));
    block(&mut r, "b", 40., 0., 4., 4., 4.);
    call(&mut r, "part_select", json!({"part":"A"}));
    call(&mut r, "history_rollback", json!({"after":"a"}));
    let source = part_bodies(&mut r, "A");
    assert_eq!(source.len(), 1);
    match r.call("part_copy", json!({"source":"A","name":"A3","translation_mm":[0, 50, 0]})).unwrap() {
        Err(error) => assert!(error.contains("rollback") && error.contains("unchanged"), "{error}"),
        Ok(_) => {
            let copy = part_bodies(&mut r, "A3");
            assert_eq!(copy.len(), 1, "{copy:?}");
            close(
                copy[0]["volume_mm3"].as_f64().unwrap_or_else(|| panic!("{copy:?}")),
                source[0]["volume_mm3"].as_f64().unwrap(),
                1e-6,
                "the copy is the source as it stands",
            );
        }
    }
    call(&mut r, "history_rollback", json!({"position":"end"}));
    let copied = call(&mut r, "part_copy", json!({"source":"A","name":"A4","translation_mm":[0, 80, 0]}));
    let source = part_bodies(&mut r, "A");
    let copy = part_bodies(&mut r, "A4");
    assert_eq!(copied["body_map"], json!([[source[0]["id"], copy[0]["id"]]]), "{copied}");
    close(copy[0]["volume_mm3"].as_f64().unwrap(), source[0]["volume_mm3"].as_f64().unwrap(), 1e-6, "chamfered copy");
}

/// D1-9 (R5-10): a body's own name given by rename and its hidden flag reach the copy, as the description promises
/// ("body names are copied verbatim").
#[test]
fn d1_9_a_copy_keeps_the_body_names_and_the_hidden_flag() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    first_part(&mut r, "A");
    block(&mut r, "a", 0., 0., 10., 10., 10.);
    block(&mut r, "c", 30., 0., 4., 4., 4.);
    let bodies = part_bodies(&mut r, "A");
    call(&mut r, "rename", json!({"target":{"body":bodies[0]["id"]},"name":"lid"}));
    call(&mut r, "appearance", json!({"body":bodies[1]["id"],"visible":false}));
    call(&mut r, "part_copy", json!({"source":"A","name":"A3","translation_mm":[0, 50, 0]}));
    let source = part_bodies(&mut r, "A");
    let copy = part_bodies(&mut r, "A3");
    let marks = |bodies: &[Value]| bodies.iter().map(|b| (b["body_name"].clone(), b["visible"].clone())).collect::<Vec<_>>();
    assert_eq!(marks(&copy), marks(&source), "{copy:?}");
    assert_eq!(marks(&source)[0], (json!("lid"), json!(true)));
    assert_eq!(marks(&source)[1].1, json!(false));
}

/// Part A: a 10×10×10 block at the origin; Part B: a 20×10×5 block turned a quarter about Z and placed at x 100, so
/// its world box is x 95..105, y -10..10, z 0..5.
fn placed_pair(r: &mut Registry) {
    call(r, "doc_new", json!({}));
    first_part(r, "A");
    block(r, "a", 0., 0., 10., 10., 10.);
    call(r, "part_new", json!({"name":"B"}));
    block(r, "b", 0., 0., 20., 10., 5.);
    call(r, "part_place", json!({"part":"B","translation_mm":[100, 0, 0],"rotation":{"axis":[0, 0, 1],"angle_deg":90}}));
}

/// D1-17 (R5 tests): a placed and turned Part is written where it stands, read back from STEP (bodies' world boxes)
/// and from 3MF (pieces' boxes).
#[test]
fn d1_17_a_placed_turned_part_reads_back_where_it_stands() {
    let dir = crate::scratch::path("d1-17-placed-export");
    std::fs::create_dir_all(&dir).unwrap();
    let a = [-5., -5., 0., 5., 5., 10.];
    let b = [95., -10., 0., 105., 10., 5.];
    let mut r = Registry::new();
    placed_pair(&mut r);
    let info = call(&mut r, "doc_info", json!({}));
    boxes_close(&body(&info, "b")["bbox_world"], b, 1e-6, "B in the document");
    let step = dir.join("pair.step");
    call(&mut r, "export", json!({"format":"step","path":step}));
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "import", json!({"path":step}));
    let back = call(&mut r, "doc_info", json!({}));
    // the import keeps the file's Parts and their placements: the world box is the one to read
    let mut boxes: Vec<&Value> = back["bodies"].as_array().unwrap().iter().map(|b| &b["bbox_world"]).collect();
    assert_eq!(boxes.len(), 2, "{back}");
    boxes.sort_by(|x, y| x[0].as_f64().partial_cmp(&y[0].as_f64()).unwrap());
    boxes_close(boxes[0], a, 1e-6, "A from STEP");
    boxes_close(boxes[1], b, 1e-6, "B from STEP");
    let mut r = Registry::new();
    placed_pair(&mut r);
    let mesh = dir.join("pair.3mf");
    call(&mut r, "export", json!({"format":"3mf","path":mesh}));
    let got = read_back_mesh(&mut r, &mesh);
    assert_eq!(got.len(), 2, "{got:?}");
    boxes_close(&json!(got[0]), a, 1e-3, "A from 3MF");
    boxes_close(&json!(got[1]), b, 1e-3, "B from 3MF");
}

/// D1-17 (R5 tests): measure between faces of two placed Parts works in the world: the gap between A's +X face and
/// B's -X face (B at x 95..105 after its turn) is 90 mm, and the face normals are parallel.
#[test]
fn d1_17_measure_between_faces_of_two_placed_parts_is_in_the_world() {
    let mut r = Registry::new();
    placed_pair(&mut r);
    let info = call(&mut r, "doc_info", json!({}));
    let (a, b) = (body(&info, "a")["id"].clone(), body(&info, "b")["id"].clone());
    // the quarter turn about Z takes (x, y) to (-y, x): B's world -X face is its part-local +Y face
    let gap = call(&mut r, "measure", json!({"a":{"body":a,"face":{"extreme":"+x"}},"b":{"body":b,"face":{"extreme":"+y"}}}));
    close(gap["distance_mm"].as_f64().unwrap_or_else(|| panic!("{gap}")), 90., 1e-9, "gap");
    close(gap["angle_deg"].as_f64().unwrap_or_else(|| panic!("{gap}")), 0., 1e-9, "parallel faces");
    assert_eq!(gap["coordinate_frame"], "world", "{gap}");
    call(&mut r, "part_place", json!({"part":"A","translation_mm":[10, 0, 0]}));
    let moved = call(&mut r, "measure", json!({"a":{"body":a,"face":{"extreme":"+x"}},"b":{"body":b,"face":{"extreme":"+y"}}}));
    close(moved["distance_mm"].as_f64().unwrap(), 80., 1e-9, "gap after A moves 10 mm toward B");
}
