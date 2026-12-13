use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

fn call(r: &mut Registry, tool: &str, args: Value) -> Value {
    let c = r.call(tool, args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
    serde_json::from_str(c[0]["text"].as_str().unwrap()).unwrap()
}

fn refused(r: &mut Registry, tool: &str, args: Value, why: &str) {
    let e = r.call(tool, args).unwrap().unwrap_err();
    assert!(e.contains(why), "{tool}: {e}");
}

fn rect(r: &mut Registry, name: &str, plane: Value, w: f64, h: f64, x: f64) {
    call(r, "sketch_create", json!({"name":name,"plane":plane}));
    call(r, "sketch_add", json!({"sketch":name,"entities":[{"type":"rect","w":w,"h":h,"cx":x}]}));
}

fn block() -> Registry {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    rect(&mut r, "profile", json!("XY"), 20., 20., 0.);
    call(&mut r, "extrude", json!({"sketch":"profile","height":10,"name":"block"}));
    r
}

#[test]
fn suppressed_source_repick_is_a_normal_refusal() {
    for (tool, args, repick) in [
        (
            "chamfer",
            json!({"edges":{"edges_of":{"facing":"+z"}},"dist":1,"name":"finish"}),
            json!({"feature":"finish","edges":{"edges_of":{"facing":"+z"}}}),
        ),
        (
            "shell",
            json!({"open_faces":{"facing":"+z"},"thickness":1,"name":"finish"}),
            json!({"feature":"finish","open_faces":{"facing":"+z"}}),
        ),
    ] {
        let mut r = block();
        call(&mut r, tool, args);
        call(&mut r, "feature_suppress", json!({"feature":"block","suppressed":true}));
        let before = call(&mut r, "doc_info", json!({}));
        refused(&mut r, tool, repick, "not built");
        assert_eq!(call(&mut r, "doc_info", json!({})), before);
        assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "feature_suppress");
    }
}

#[test]
fn parallel_offset_axis_is_refused() {
    let mut r = block();
    rect(&mut r, "side", json!("XY"), 4., 4., 10.);
    let before = call(&mut r, "doc_info", json!({}));
    refused(
        &mut r,
        "revolve",
        json!({"sketch":"side","axis":{"origin":[0,0,5],"dir":[0,1,0]},"angle":90,"op":"new_body"}),
        "lie in the sketch plane",
    );
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
}

#[test]
fn recess_validation_survives_dimension_and_parameter_edits() {
    let mut r = block();
    call(&mut r, "param_set", json!({"name":"D","value":6}));
    refused(&mut r, "hole", json!({"face":{"facing":"+z"},"diameter":3,"depth":6,"dia2":5,"depth2":2}), "plain hole");
    call(&mut r, "hole", json!({"face":{"facing":"+z"},"diameter":3,"depth":"D","kind":"counterbore","dia2":5,"depth2":2,"name":"bore"}));
    let before = call(&mut r, "doc_info", json!({}));
    refused(&mut r, "dimension_set", json!({"target":{"feature":"bore","key":"depth"},"value":1}), "depth2");
    refused(&mut r, "param_set", json!({"name":"D","value":1}), "depth2");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
}

#[test]
fn circular_array_bounds_and_parameter_cap() {
    let mut r = block();
    call(&mut r, "param_set", json!({"name":"N","value":2}));
    for angle in [0.99, 360.01] {
        refused(&mut r, "circular_array", json!({"count":2,"angle":angle,"axis":{"origin":[50,0,0],"dir":[0,0,1]}}), "[1, 360]");
    }
    call(&mut r, "circular_array", json!({"count":"N","angle":1,"axis":{"origin":[10000,0,0],"dir":[0,0,1]},"name":"copies"}));
    call(&mut r, "dimension_set", json!({"target":{"feature":"copies","key":"angle"},"value":360}));
    call(&mut r, "undo", json!({}));
    call(&mut r, "undo", json!({}));
    call(&mut r, "linear_array", json!({"count":"N","dx":30}));
    let before = call(&mut r, "doc_info", json!({}));
    refused(&mut r, "param_set", json!({"name":"N","value":1001}), "at most 1000");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
}

#[test]
fn two_rows_can_be_reduced_and_restored() {
    let mut r = block();
    call(&mut r, "linear_array", json!({"dx":30,"count":2,"second":{"dy":30,"count":2},"name":"copies"}));
    call(&mut r, "dimension_set", json!({"target":{"feature":"copies","key":"count2"},"value":1}));
    call(&mut r, "dimension_set", json!({"target":{"feature":"copies","key":"dy2"},"value":40}));
    call(&mut r, "dimension_set", json!({"target":{"feature":"copies","key":"count2"},"value":2}));
    let info = call(&mut r, "doc_info", json!({}));
    let volume = info["bodies"][0]["volume_mm3"].as_f64().unwrap();
    assert!((volume - 16000.0).abs() < 1e-6, "{volume}");
    // Round D3 (D3-15): the volume is the same with the old dy2 = 30; the second row stands at y + 40, so the edit of
    // dy2 made while the row was off is kept (the block spans y -10..10).
    let bbox = &info["bodies"][0]["bbox"];
    assert_eq!((bbox[1].as_f64(), bbox[4].as_f64()), (Some(-10.0), Some(50.0)), "{bbox}");
}

#[test]
fn a_built_batch_step_can_be_suppressed_by_a_later_step() {
    let mut r = block();
    rect(&mut r, "cutter", json!("XY"), 4., 4., 0.);
    let before = call(&mut r, "doc_info", json!({}));
    let out = call(
        &mut r,
        "batch",
        json!({"steps":[
            {"tool":"extrude","args":{"sketch":"cutter","height":3,"op":"cut","name":"cut"}},
            {"tool":"feature_suppress","args":{"feature":"block","suppressed":true}}
        ]}),
    );
    assert!(out["bodies"].as_array().unwrap().is_empty(), "{out}");
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "batch");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
}

#[test]
fn a_surface_loft_excludes_target_and_numeric_names_stay_refused() {
    let mut r = block();
    let plane = call(&mut r, "plane_offset", json!({"base":"XY","dist":20}))["plane"].clone();
    rect(&mut r, "upper", json!({"plane":plane}), 16., 16., 0.);
    let mut args = json!({"sections":[{"sketch":"profile"},{"sketch":"upper"}],"surface":true,"op":"new_body"});
    args["target"] = json!("block");
    refused(&mut r, "loft", args.clone(), "target");
    args.as_object_mut().unwrap().remove("target");
    args["name"] = json!("42");
    refused(&mut r, "loft", args, "numeric");
    refused(&mut r, "chamfer", json!({"edges":{"edges_of":{"facing":"+z"}},"dist":1,"name":"42"}), "numeric");
}

#[test]
fn start_on_empty_part_does_not_move_marker() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    let out = call(&mut r, "history_rollback", json!({"position":"start"}));
    assert_eq!(out["position"], "end");
    assert_eq!(out["changed"], false);
}

#[test]
fn doc_open_refuses_special_files_before_reading() {
    let path = crate::scratch::path("review2.qcad");
    assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
    // Open a read/write end first: even an implementation that opens the FIFO can exit at EOF.
    let mut feed = std::process::Command::new("sh").arg("-c").arg("printf bad > \"$1\"").arg("fifo").arg(&path).spawn().unwrap();
    let mut r = block();
    let answer = r.call("doc_open", json!({"path":path})).unwrap().unwrap_err();
    let _ = feed.kill();
    let _ = feed.wait();
    assert!(answer.contains("regular file"), "{answer}");
}

#[test]
fn same_count_split_cannot_swap_slots() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"right_end","value":22}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"U"}));
    call(
        &mut r,
        "sketch_add",
        json!({"sketch":"U","entities":[{"type":"polyline","closed":true,"dimensioned":true,
            "points":[[-10,0],[10,0],[10,"right_end"],[6,"right_end"],[6,4],[-6,4],[-6,20],[-10,20]]
        }]}),
    );
    call(&mut r, "extrude", json!({"sketch":"U","height":10,"name":"stock"}));
    let out = call(&mut r, "split", json!({"plane":"XZ","offset":10,"name":"U split","piece_names":["bridge","left","right"]}));
    assert!(out["pieces"][1]["bbox"][3].as_f64().unwrap() < 0.0, "{out}");
    let before = call(&mut r, "doc_info", json!({}));
    refused(&mut r, "param_set", json!({"name":"right_end","value":18}), "split piece identity");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
    call(&mut r, "param_set", json!({"name":"right_end","value":24}));
    let after = call(&mut r, "doc_info", json!({}));
    for (i, volume) in [1280., 400., 560.].into_iter().enumerate() {
        let v = after["bodies"][i]["volume_mm3"].as_f64().unwrap();
        assert!((v - volume).abs() < 1e-6, "{after}");
    }
}

#[test]
fn offset_plane_and_hole_refuse_a_cylinder_sector_side() {
    let mut r = block();
    rect(&mut r, "section", json!("XY"), 4., 4., 10.);
    let body = call(&mut r, "revolve", json!({"sketch":"section","axis":"sketch_y","angle":80,"op":"new_body"}))["body"].clone();
    let topo = call(&mut r, "topology", json!({"body":body}));
    let side = topo["faces"].as_array().unwrap().iter().find(|f| f["kind"] == "cylinder").unwrap()["id"].clone();
    let before = call(&mut r, "doc_info", json!({}));
    refused(&mut r, "plane_offset", json!({"base":{"body":body,"face":side},"dist":1}), "not planar");
    refused(&mut r, "hole", json!({"body":body,"face":[side],"diameter":0.5,"depth":1}), "not planar");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
}

#[test]
fn deleting_a_rolled_back_body_finds_its_datum() {
    let mut r = block();
    let topo = call(&mut r, "topology", json!({"body":"block"}));
    let top = topo["faces"].as_array().unwrap().iter().find(|face| face["normal"][2] == 1.0).unwrap();
    let datum = call(&mut r, "plane_offset", json!({"base":{"body":"block","face":top["id"]},"dist":1,"name":"support"}));
    call(&mut r, "history_rollback", json!({"position":"start"}));
    let before = call(&mut r, "doc_info", json!({}));
    refused(&mut r, "feature_delete", json!({"feature":"block","cascade":false}), "support");
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
    let out = call(&mut r, "feature_delete", json!({"feature":"block","cascade":true}));
    assert!(out["deleted"].as_array().unwrap().iter().any(|entry| entry["id"] == datum["plane"]), "{out}");
}

#[test]
fn negative_second_extrusion_length_is_signed_for_both_edit_paths() {
    let mut r = block();
    call(&mut r, "param_set", json!({"name":"D","value":2}));
    call(&mut r, "extrude", json!({"sketch":"profile","height":3,"down":"D","op":"new_body","name":"two"}));
    let before = call(&mut r, "doc_info", json!({}));
    call(&mut r, "param_set", json!({"name":"D","value":-1}));
    let from_param = call(&mut r, "doc_info", json!({}))["bodies"].clone();
    assert_eq!(from_param[1]["bbox"][2], 1.0);
    call(&mut r, "undo", json!({}));
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
    let edit = call(&mut r, "dimension_set", json!({"target":{"feature":"two","key":"down"},"value":-1}));
    assert_eq!(edit["dimension"]["value"], -1.0);
    assert_eq!(edit["rebuild"]["bodies"], from_param);
}

fn variable_loft() -> Registry {
    let mut r = block();
    call(&mut r, "param_set", json!({"name":"W","value":10}));
    let plane = call(&mut r, "plane_offset", json!({"base":"XY","dist":3}))["plane"].clone();
    call(&mut r, "sketch_create", json!({"plane":{"plane":plane},"name":"upper"}));
    call(&mut r, "sketch_add", json!({"sketch":"upper","entities":[{"type":"rect","w":"W","h":"W"}]}));
    call(&mut r, "loft", json!({"sections":[{"sketch":"profile"},{"sketch":"upper"}],"ruled":true,"op":"new_body","name":"stock"}));
    r
}

#[test]
fn chamfer_cannot_fall_back_to_another_side_after_an_edit() {
    let mut r = block();
    call(&mut r, "param_set", json!({"name":"H","value":4}));
    rect(&mut r, "bevel profile", json!("XY"), 20., 10., 50.);
    let source = call(&mut r, "extrude", json!({"sketch":"bevel profile","height":"H","op":"new_body"}))["body"].clone();
    let top_or_front = json!({"union":[{"facing":"+z"},{"facing":"-y"}]});
    let selected = json!({"and":["largest",top_or_front]});
    call(
        &mut r,
        "chamfer",
        json!({"body":source,
            "edges":{"between":[selected,{"facing":"+x"}]},"reference_face":{"facing":"+z"},
            "dist":0.5,"d2":1,"name":"bevel"
        }),
    );
    // Round D3 (D3-9): a selection with `facing` is frozen to the edges it found at creation, so the edit cannot move the
    // bevel to the front edge (where the reference face is not beside it; this test was a refusal of that edit until
    // then). The bevel stays on the 10 mm top edge: 20 x 10 x 25 less 0.5 x 1 / 2 x 10 = 4997.5 (the 25 mm front
    // edge would take 6.25).
    let out = call(&mut r, "param_set", json!({"name":"H","value":25}));
    let bevel = out["rebuild"]["bodies"].as_array().unwrap().iter().find(|b| b["name"] == "bevel").unwrap().clone();
    assert!((bevel["volume_mm3"].as_f64().unwrap() - 4997.5).abs() < 1e-6, "{bevel}");
}

#[test]
fn hole_and_shell_keep_the_face_when_a_largest_query_switches() {
    for tool in ["hole", "shell"] {
        let mut r = variable_loft();
        let lower = call(&mut r, "select", json!({"body":"stock","faces":"largest"}))["faces"][0]["id"].clone();
        let out = if tool == "hole" {
            call(&mut r, "hole", json!({"body":"stock","face":"largest","diameter":1,"depth":1}))
        } else {
            call(&mut r, "shell", json!({"body":"stock","open_faces":"largest","thickness":0.2}))
        };
        assert_eq!(out["selection_storage"], "picks");
        call(&mut r, "param_set", json!({"name":"W","value":26}));
        call(&mut r, "param_set", json!({"name":"W","value":27}));
        let body = out["body"].clone();
        let faces = call(&mut r, "topology", json!({"body":body,"adjacency":true}));
        let faces = faces["faces"].as_array().unwrap();
        if tool == "hole" {
            let bore = faces.iter().find(|f| f["kind"] == "cylinder").unwrap();
            assert!(bore["centroid"][2].as_f64().unwrap() < 1.0, "{bore}");
        } else {
            let top = faces.iter().filter(|f| f["normal"][2] == 1.0 && f["centroid"][2] == 3.0).collect::<Vec<_>>();
            assert_eq!(top.len(), 1, "{faces:?}");
            assert_eq!(top[0]["edges"].as_array().unwrap().len(), 4, "top remained closed: {top:?}");
        }
        let mut control = variable_loft();
        call(&mut control, "param_set", json!({"name":"W","value":27}));
        let upper = call(&mut control, "select", json!({"body":"stock","faces":"largest"}))["faces"][0]["id"].clone();
        assert!(lower.is_string() && upper.is_string());
        assert_ne!(upper, lower, "the current query would choose the other face");
    }
}

#[test]
fn sweep_keeps_the_edge_after_the_description_switches_to_the_other_cap() {
    let mut r = variable_loft();
    let topo = call(&mut r, "topology", json!({"body":"stock"}));
    let side = topo["faces"].as_array().unwrap().iter().find(|f| f["centroid"][1].as_f64().unwrap() < -6.).unwrap();
    let edges = json!({"between":["largest",[side["id"]]]});
    let lower = call(&mut r, "select", json!({"body":"stock","edges":edges}))["edges"][0]["id"].clone();
    rect(&mut r, "rail", json!("YZ"), 1., 1., -10.);
    let swept = call(&mut r, "sweep", json!({"sketch":"rail","path":{"body":"stock","edges":edges},"op":"new_body","name":"rail solid"}));
    let before = swept["rebuild"]["bodies"].as_array().unwrap().iter().find(|b| b["id"] == swept["body"]).unwrap();
    assert!((before["volume_mm3"].as_f64().unwrap() - 20.).abs() < 1e-6, "{before}");
    let out = call(&mut r, "param_set", json!({"name":"W","value":26}));
    let after = out["rebuild"]["bodies"].as_array().unwrap().iter().find(|b| b["id"] == swept["body"]).unwrap();
    assert_eq!(after["bbox"], before["bbox"], "{after}");
    assert!((after["volume_mm3"].as_f64().unwrap() - 20.).abs() < 1e-6, "{after}");
    let upper = call(&mut r, "select", json!({"body":"stock","edges":edges}))["edges"][0]["id"].clone();
    assert!(lower.is_string() && upper.is_string());
    assert_ne!(upper, lower, "the current query would choose the other edge");
}
