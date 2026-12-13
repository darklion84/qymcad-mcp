//! Stage A2 wire contracts: tilted datum planes and native asymmetric chamfers.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
};

fn call(r: &mut Registry, tool: &str, args: Value) -> Value {
    let c = r.call(tool, args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
    serde_json::from_str(c[0]["text"].as_str().unwrap()).unwrap()
}
fn fresh() -> Registry {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    r
}
fn stock(r: &mut Registry) {
    call(r, "sketch_create", json!({"plane":"XY","name":"profile"}));
    call(r, "sketch_add", json!({"sketch":"profile","entities":[{"type":"rect","w":40,"h":30}]}));
    call(r, "extrude", json!({"sketch":"profile","height":10,"name":"stock"}));
}
fn edge() -> Value {
    json!({"between":[{"facing":"+x"},{"facing":"+y"}]})
}
fn volume(r: &mut Registry, expected: f64) {
    let b = call(r, "doc_info", json!({}))["bodies"][0].clone();
    assert!((b["volume_mm3"].as_f64().unwrap() - expected).abs() < 1e-6, "{b}, expected {expected}");
}
fn chain_bbox(r: &mut Registry, degrees: f64) {
    let a = degrees.to_radians();
    let (s, c) = a.sin_cos();
    // Native sketch origin projects world zero onto the child plane. Its signed
    // distance is parent offset * cos(a) + child offset; local axes are +X,(0,c,s).
    let d = 7.0 * c + 2.0;
    let expected = [-5.0, -d * s - 3.0 * c - 4.0 * s, d * c - 3.0 * s, 5.0, -d * s + 3.0 * c, d * c + 3.0 * s + 4.0 * c];
    let b = call(r, "doc_info", json!({}))["bodies"][0].clone();
    assert!((b["volume_mm3"].as_f64().unwrap() - 240.0).abs() < 1e-6);
    for (actual, expected) in b["bbox"].as_array().unwrap().iter().zip(expected) {
        assert!((actual.as_f64().unwrap() - expected).abs() < 1e-4, "{b}, expected {expected}");
    }
}
/// `v` turned by `deg` about the unit axis `k` (Rodrigues).
fn turned(k: [f64; 3], deg: f64, v: [f64; 3]) -> [f64; 3] {
    let (s, c) = deg.to_radians().sin_cos();
    let kv = k[0] * v[0] + k[1] * v[1] + k[2] * v[2];
    let kxv = [k[1] * v[2] - k[2] * v[1], k[2] * v[0] - k[0] * v[2], k[0] * v[1] - k[1] * v[0]];
    std::array::from_fn(|i| v[i] * c + kxv[i] * s + k[i] * kv * (1.0 - c))
}
/// The bbox of the 10x6x4 prism drawn centred on a plane `dist` over XY with [tilt_x, tilt_y, turn], by the
/// QymCAD 0.2 rule (qymcad-ops/src/feature/datum_frame.rs offset_plane): y1 = Rx(tilt_x)*Y; x2 = x turned by
/// tilt_y about y1 (the Y axis as the first tilt left it, not the world Y of 0.1.1); n = x2 x y1; the drawing axes
/// are x2, y1 turned by `turn` about n. The sketch origin is world zero projected onto the plane: (dist*n.z)*n.
fn tilted_prism_bbox(dist: f64, [tilt_x, tilt_y, turn]: [f64; 3]) -> [f64; 6] {
    let y1 = turned([1.0, 0.0, 0.0], tilt_x, [0.0, 1.0, 0.0]);
    let x2 = turned(y1, tilt_y, [1.0, 0.0, 0.0]);
    let n = [x2[1] * y1[2] - x2[2] * y1[1], x2[2] * y1[0] - x2[0] * y1[2], x2[0] * y1[1] - x2[1] * y1[0]];
    let (x, y) = (turned(n, turn, x2), turned(n, turn, y1));
    let mut b = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
    for (u, v, w) in [-5.0, 5.0].into_iter().flat_map(|u| [-3.0, 3.0].into_iter().flat_map(move |v| [(u, v, 0.0), (u, v, 4.0)])) {
        for i in 0..3 {
            let p = dist * n[2] * n[i] + u * x[i] + v * y[i] + w * n[i];
            b[i] = b[i].min(p);
            b[i + 3] = b[i + 3].max(p);
        }
    }
    b
}
fn archive(r: &mut Registry, path: &Path) -> BTreeMap<String, Vec<u8>> {
    call(r, "doc_save", json!({"path":path}));
    crate::archive::entries(path)
}
fn same_archive(actual: &BTreeMap<String, Vec<u8>>, expected: &BTreeMap<String, Vec<u8>>) {
    assert_eq!(actual.keys().collect::<Vec<_>>(), expected.keys().collect::<Vec<_>>());
    for (name, bytes) in expected {
        assert!(actual[name] == *bytes, "archive entry {name} differs");
    }
}

#[test]
fn a2_schema_strict_fields_and_json_string_leniency() {
    let mut r = fresh();
    let list = r.list();
    for (tool, fields) in [("plane_offset", vec!["tilt_x", "tilt_y", "turn"]), ("chamfer", vec!["angle", "reference_face", "flip"])] {
        let schema = &list.iter().find(|t| t["name"] == tool).unwrap()["inputSchema"];
        assert_eq!(schema["additionalProperties"], false);
        for field in fields {
            assert!(schema["properties"][field].is_object(), "{tool}.{field}");
        }
    }
    let p =
        call(&mut r, "plane_offset", json!({"base":"XY","dist":7,"tilt_x":30,"tilt_y":20,"turn":15,"name":"tilted"}).to_string().into());
    assert!(p["plane"].is_number());
    assert_eq!(p.as_object().unwrap().len(), 2, "legacy result remains plane/rebuild");
    call(&mut r, "sketch_create", json!({"plane":{"plane":"tilted"},"name":"mixed"}));
    call(&mut r, "sketch_add", json!({"sketch":"mixed","entities":[{"type":"rect","w":10,"h":6}]}));
    call(&mut r, "extrude", json!({"sketch":"mixed","height":4}));
    volume(&mut r, 240.0);
    // 0.1.1 tilted about the world axes (n=(sin20*cos30,-sin30,cos20*cos30)) and gave
    // [-3.8011,-9.8491,2.1998,8.3606,2.1525,10.3272]. QymCAD 0.2 tilts about the plane's own axes
    // (qymcad-ops/src/feature/datum_frame.rs offset_plane); see tilted_prism_bbox for the derivation.
    let mixed = call(&mut r, "doc_info", json!({}))["bodies"][0]["bbox"].clone();
    for (actual, expected) in mixed.as_array().unwrap().iter().zip(tilted_prism_bbox(7.0, [30.0, 20.0, 15.0])) {
        assert!((actual.as_f64().unwrap() - expected).abs() < 1e-4, "{mixed}");
    }
    assert!(r.call("plane_offset", json!({"base":"XY","dist":0,"tilt_z":30})).unwrap().unwrap_err().contains("unknown field"));
    let mut r = fresh();
    stock(&mut r);
    assert!(r
        .call("chamfer", json!({"edges":edge(),"dist":2,"angle":30,"flip":false,"unknown":1}))
        .unwrap()
        .unwrap_err()
        .contains("unknown field"));
}

/// QymCAD 0.2 tilts a child about its datum parent's frame as laid, Turn included (qymcad-rebuild/src/datum.rs
/// place_plane: `OffsetFrom::Frame(ctx.plane(parent))`, the parent's turned frame). A parent turned 90 degrees has
/// its X along world +Y, so the child's Tilt X of 30 turns +Z about +Y: n = (sin30, 0, cos30). 0.1.1 did not carry
/// the parent's Turn and gave (0, -sin30, cos30) (observed with the 0.1.1 server).
#[test]
fn a_datum_parents_turn_carries_to_the_childs_tilt() {
    let mut r = fresh();
    call(&mut r, "plane_offset", json!({"base":"XY","dist":0,"turn":90,"name":"parent"}));
    call(&mut r, "plane_offset", json!({"base":{"plane":"parent"},"dist":0,"tilt_x":30,"name":"child"}));
    call(&mut r, "sketch_create", json!({"plane":{"plane":"child"},"name":"on_child"}));
    let normal = call(&mut r, "sketch_info", json!({"sketch":"on_child"}))["world_frame"]["normal"].clone();
    let (s, c) = 30_f64.to_radians().sin_cos();
    for (actual, expected) in normal.as_array().unwrap().iter().zip([s, 0.0, c]) {
        assert!((actual.as_f64().unwrap() - expected).abs() < 1e-4, "{normal}");
    }
}

/// A 0.1.1 file (made by the 0.1.1 server: plane_offset XY dist 7, tilt_x 30, tilt_y 20, turn 15, the 10x6 rect,
/// extrude 4; 0.1.1 showed bbox [-3.8011,-9.8491,2.1998,8.3606,2.1525,10.3272], normal (0.2962,-0.5,0.8138)).
/// QymCAD 0.2 upgrades the tilt numbers as they are (qymcad-compat/src/v2/to_v3/datum.rs offset_def) and lays them
/// by its own rule, so the plane and the body move: this pins the 0.2 behaviour and that it is not the 0.1.1 one.
#[test]
fn a_0_1_1_file_with_two_tilts_opens_on_the_0_2_rule() {
    let path = crate::scratch::path("a2-tilted-0.1.1.qcad");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../engine/tests/fixtures/tilted_xy_plane_0.1.1.qcad"), &path).unwrap();
    let mut r = Registry::new();
    call(&mut r, "doc_open", json!({"path":path}));
    volume(&mut r, 240.0);
    let info = call(&mut r, "doc_info", json!({}));
    let bbox: Vec<f64> = info["bodies"][0]["bbox"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    for (actual, expected) in bbox.iter().zip(tilted_prism_bbox(7.0, [30.0, 20.0, 15.0])) {
        assert!((actual - expected).abs() < 1e-4, "{bbox:?}");
    }
    assert!((bbox[0] - -3.8011).abs() > 0.1, "the 0.1.1 plane would have been kept: {bbox:?}");
    assert!(info["warnings"].to_string().contains("earlier version"), "{info}");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn tilted_datum_chain_global_named_id_name_batch_and_undo() {
    let mut r = fresh();
    call(&mut r, "param_set", json!({"name":"ax","value":30}));
    let parent = call(&mut r, "plane_offset", json!({"base":"XY","dist":7,"tilt_x":"ax","name":"ancestor"}))["plane"].clone();
    call(&mut r, "plane_offset", json!({"base":{"plane":parent},"dist":2,"name":"child"}));
    call(&mut r, "sketch_create", json!({"plane":{"plane":"child"},"name":"profile"}));
    call(&mut r, "sketch_add", json!({"sketch":"profile","entities":[{"type":"rect","w":10,"h":6}]}));
    call(&mut r, "extrude", json!({"sketch":"profile","height":4}));
    chain_bbox(&mut r, 30.0);
    call(&mut r, "dimension_set", json!({"target":{"feature":parent,"key":"tilt_x"},"name":"lean"}));
    call(&mut r, "batch", json!({"steps":[{"tool":"param_set","args":{"name":"ax","value":40}}]}));
    chain_bbox(&mut r, 40.0);
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "batch");
    chain_bbox(&mut r, 30.0);
    call(&mut r, "dimension_set", json!({"target":{"feature":"ancestor","key":"tilt_x"},"value":45}));
    chain_bbox(&mut r, 45.0);
}

#[test]
fn chamfer_modes_reference_and_branch_aware_named_dimension() {
    for (extra, mode, expected) in [
        (json!({}), "symmetric", 11980.0),
        (json!({"d2":4}), "two_dist", 11960.0),
        (json!({"angle":30}), "dist_angle", 12000.0 - 20.0 * 30_f64.to_radians().tan()),
    ] {
        let mut r = fresh();
        stock(&mut r);
        let mut args = json!({"body":"stock","edges":edge(),"dist":2,"name":"bevel"});
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        if mode != "symmetric" {
            args["reference_face"] = json!({"facing":"+x"});
            args["flip"] = json!(true);
        }
        let result = call(&mut r, "chamfer", args);
        assert_eq!(result["chamfer"]["mode"], mode);
        assert_eq!(result["chamfer"]["flip"], mode != "symmetric");
        if mode == "symmetric" {
            assert!(result["chamfer"]["reference_face"].is_null());
        } else {
            assert!(result["chamfer"]["reference_face"].is_string());
        }
        volume(&mut r, expected);
        if mode != "symmetric" {
            let d = call(
                &mut r,
                "dimension_set",
                json!({"target":{"feature":"bevel","key":"d2"},"name":"other","value":if mode=="dist_angle" {45} else {5}}),
            );
            assert_eq!(d["dimension"]["mode"], mode);
            assert_eq!(d["dimension"]["unit"], if mode == "dist_angle" { "deg" } else { "mm" });
            volume(&mut r, if mode == "dist_angle" { 11980.0 } else { 11950.0 });
        }
    }
}

#[test]
fn angle_and_reference_refusals_restore_exact_archive_and_history() {
    let mut r = fresh();
    stock(&mut r);
    call(&mut r, "param_set", json!({"name":"angle_driver","value":30}));
    call(&mut r, "chamfer", json!({"edges":edge(),"dist":2,"angle":"angle_driver","reference_face":{"facing":"+x"},"name":"bevel"}));
    let path = crate::scratch::path("a2-refusals.qcad");
    let before = archive(&mut r, &path);
    for (tool, args) in [
        ("param_set", json!({"name":"angle_driver","value":181})),
        ("dimension_set", json!({"target":{"feature":"bevel","key":"d2"},"value":0})),
        ("dimension_set", json!({"target":{"feature":"bevel","key":"d2"},"value":90})),
        ("chamfer", json!({"edges":{"along":"z"},"dist":1,"angle":30,"d2":2})),
        ("chamfer", json!({"edges":{"along":"z"},"dist":1,"reference_face":{"facing":"+z"}})),
        ("chamfer", json!({"edges":{"along":"z"},"dist":1,"flip":true})),
        ("chamfer", json!({"edges":{"along":"z"},"dist":1,"angle":30,"reference_face":{"kind":"plane"}})),
        ("chamfer", json!({"edges":{"along":"z"},"dist":1,"angle":30,"reference_face":{"facing":"+z"}})),
        ("plane_offset", json!({"base":"XY","dist":100001})),
        ("plane_offset", json!({"base":"XY","dist":0,"tilt_x":361})),
        ("plane_offset", json!({"base":"XY","dist":0,"tilt_y":-361})),
        ("plane_offset", json!({"base":"XY","dist":0,"turn":361})),
        (
            "batch",
            json!({"steps":[{"tool":"param_set","args":{"name":"angle_driver","value":45}},{"tool":"dimension_set","args":{"target":{"feature":"bevel","key":"d2"},"value":181}}]}),
        ),
    ] {
        assert!(r.call(tool, args.clone()).unwrap().is_err(), "accepted {tool} {args}");
        // A refused rebuild rebuilds the chamfer again on rollback: OCCT writes it in another order (item 5).
        crate::archive::same_after_rollback(&archive(&mut r, &path), &before);
    }
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "chamfer");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn tilted_plane_evaluated_bounds_restore_exact_archive() {
    let mut r = fresh();
    call(&mut r, "param_set", json!({"name":"turn_driver","value":15}));
    call(&mut r, "plane_offset", json!({"base":"XY","dist":0,"turn":"turn_driver","name":"tilted"}));
    stock(&mut r);
    let path = crate::scratch::path("a2-plane-refusals.qcad");
    let before = archive(&mut r, &path);
    for (tool, args) in [
        ("dimension_set", json!({"target":{"feature":"tilted","key":"turn"},"value":-361})),
        ("dimension_set", json!({"target":{"feature":"tilted","key":"tilt_x"},"value":361})),
        ("dimension_set", json!({"target":{"feature":"tilted","key":"tilt_y"},"value":361})),
        ("dimension_set", json!({"target":{"feature":"tilted","key":"dist"},"value":100001})),
    ] {
        assert!(r.call(tool, args.clone()).unwrap().is_err(), "accepted {tool} {args}");
        same_archive(&archive(&mut r, &path), &before);
    }
    // QymCAD 0.2 takes a turn of 361 degrees from a parameter, as the app does; the stock does not read the plane,
    // so its bounds stay, and one undo restores the document.
    let info = call(&mut r, "doc_info", json!({}));
    let set = call(&mut r, "param_set", json!({"name":"turn_driver","value":361}));
    assert_eq!(set["rebuild"]["bodies"], info["bodies"]);
    let after = call(&mut r, "doc_info", json!({}));
    assert_eq!(after["params"], json!([{"name":"turn_driver","expr":"361","value":361.0}]));
    assert_eq!(after["bodies"][0]["bbox"], json!([-20.0, -15.0, 0.0, 20.0, 15.0, 10.0]));
    assert!((after["bodies"][0]["volume_mm3"].as_f64().unwrap() - 12000.0).abs() < 1e-6);
    assert!(after["errors"].as_array().unwrap().is_empty(), "{after}");
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "param_set");
    assert_eq!(call(&mut r, "doc_info", json!({})), info);
    crate::archive::same_but_revision(&archive(&mut r, &path), &before);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn stage_a2_real_stdio_batch_results_errors_and_undo() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_qymcad-mcp"))
        .env("QYMCAD_MCP_LOG", "off")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut request = |id: u64, name: &str, args: Value| -> Value {
        let message = json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}});
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], id);
        response
    };
    let payload = |v: &Value| -> Value { serde_json::from_str(v["result"]["content"][0]["text"].as_str().unwrap()).unwrap() };
    assert_ne!(request(1, "doc_new", json!({}))["result"]["isError"], true);
    let response = request(
        2,
        "batch",
        json!({"verbose":true,"steps":[
            {"tool":"plane_offset","args":{"base":"XY","dist":5,"tilt_x":30,"tilt_y":20,"turn":15,"name":"tilted"}},
            {"tool":"sketch_create","args":{"plane":"XY","name":"wire"}},
            {"tool":"sketch_add","args":{"sketch":"wire","entities":[{"type":"rect","w":40,"h":30}]}},
            {"tool":"extrude","args":{"sketch":"wire","height":10,"name":"stock"}},
            {"tool":"chamfer","args":{"body":"stock","edges":edge().to_string(),"dist":2,"angle":30,"reference_face":"{\"facing\":\"+x\"}","flip":false,"name":"bevel"}}
        ]}),
    );
    assert_ne!(response["result"]["isError"], true, "{response}");
    let batch = payload(&response);
    assert!(batch["steps"][0]["result"]["plane"].is_number());
    assert_eq!(batch["steps"][4]["result"]["chamfer"]["mode"], "dist_angle");
    assert!((batch["bodies"][0]["volume_mm3"].as_f64().unwrap() - (12000.0 - 20.0 * 30_f64.to_radians().tan())).abs() < 1e-6);
    let refused = request(3, "dimension_set", json!({"target":{"feature":"bevel","key":"d2"},"value":181}));
    assert_eq!(refused["result"]["isError"], true);
    assert!(refused["error"].is_null());
    assert_eq!(payload(&request(4, "undo", json!({})))["undone"]["tool"], "batch");
    let empty = payload(&request(5, "doc_info", json!({})));
    assert_eq!(empty["bodies"], json!([]));
    assert_eq!(empty["sketches"], json!([]));
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// STAGE4A-FIXES item 5: OCCT writes the same chamfer in another order in fresh builds of one document, with no
/// rollback at all; [`crate::archive::brep::same_shape`] takes these as one shape and still tells a changed chamfer.
#[test]
fn fresh_builds_of_one_chamfer_hold_one_shape_and_a_changed_angle_does_not() {
    let build = |angle: f64, name: &str| {
        let mut r = fresh();
        stock(&mut r);
        call(&mut r, "param_set", json!({"name":"angle_driver","value":angle}));
        call(&mut r, "chamfer", json!({"edges":edge(),"dist":2,"angle":"angle_driver","reference_face":{"facing":"+x"},"name":"bevel"}));
        let path = crate::scratch::path(name);
        let entries = archive(&mut r, &path);
        std::fs::remove_file(path).unwrap();
        entries.into_iter().filter(|(name, _)| name.starts_with("cache/brep/")).collect::<BTreeMap<_, _>>()
    };
    let builds: Vec<_> = (0..4).map(|i| build(30.0, &format!("a2-fresh-{i}.qcad"))).collect();
    for other in &builds[1..] {
        assert_eq!(other.keys().collect::<Vec<_>>(), builds[0].keys().collect::<Vec<_>>());
        for (name, bytes) in &builds[0] {
            crate::archive::brep::same_shape(&other[name], bytes).unwrap_or_else(|why| panic!("{name}: {why}"));
        }
    }
    let changed = build(31.0, "a2-fresh-31.qcad");
    let differs = builds[0].iter().any(|(name, bytes)| crate::archive::brep::same_shape(&changed[name], bytes).is_err());
    assert!(differs, "a chamfer of 31 degrees is another shape");
}
