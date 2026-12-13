//! Round E, group 1, MCP side: the findings of review R7 on the memory of splits inside a batch and the re-picks of
//! stored references. Each test names its finding.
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
fn body<'a>(info: &'a Value, name: &str) -> &'a Value {
    info["bodies"].as_array().unwrap().iter().find(|b| b["name"] == name).unwrap_or_else(|| panic!("{name}: {info}"))
}
/// The body's bounding box, rounded to 1e-6.
fn bbox_of(r: &mut Registry, name: &str) -> Vec<f64> {
    let info = call(r, "doc_info", json!({}));
    body(&info, name)["bbox"].as_array().unwrap().iter().map(|v| (v.as_f64().unwrap() * 1e6).round() / 1e6).collect()
}

/// The U-shaped body of F-100 (legs `r - 10` and 10 tall on a 20 x 10 base): `stock`.
fn u_body(r: &mut Registry) {
    call(r, "doc_new", json!({}));
    call(r, "param_set", json!({"name":"r","value":22}));
    call(r, "sketch_create", json!({"plane":"XY","name":"base"}));
    call(r, "sketch_add", json!({"sketch":"base","entities":[{"type":"rect","cx":0,"cy":5,"w":20,"h":10}]}));
    call(r, "extrude", json!({"sketch":"base","height":10,"op":"new_body","name":"stock"}));
    for (name, cy, h) in [("left", json!(15), json!(10)), ("right", json!("(r+10)/2"), json!("r-10"))] {
        call(r, "sketch_create", json!({"plane":"XY","name":name}));
        call(
            r,
            "sketch_add",
            json!({"sketch":name,"entities":[{"type":"rect","cx":if name == "left" { -8 } else { 8 },"cy":cy,"w":4,"h":h}]}),
        );
        call(r, "extrude", json!({"sketch":name,"height":10,"op":"add","name":format!("{name} leg")}));
    }
}

fn step(tool: &str, args: Value) -> Value {
    json!({"tool":tool,"args":args})
}

/// R7-2: a batch makes a split of the U body, switches it off, edits `r` 22 → 18 (F-100: the two pieces above the plane
/// swap slots) and switches it on: the step is refused against the pieces the split had when the batch made it, and
/// nothing of the batch stays. With `r` 24 (the pieces in place) the same batch passes.
#[test]
fn r7_2_a_batch_that_makes_and_brings_back_a_split_is_checked() {
    let mut r = Registry::new();
    u_body(&mut r);
    let steps = |value: i64| {
        json!({"steps":[
            step("split", json!({"body":"right leg","plane":"XZ","offset":15,"name":"cut"})),
            step("feature_suppress", json!({"feature":"cut","suppressed":true})),
            step("param_set", json!({"name":"r","value":value})),
            step("feature_suppress", json!({"feature":"cut","suppressed":false})),
        ]})
    };
    let error = refused(&mut r, "batch", steps(18));
    assert!(error.contains("batch step 4 (`feature_suppress`)"), "{error}");
    assert!(error.contains("recreate the split for this change"), "{error}");
    let done = call(&mut r, "batch", steps(24));
    assert_eq!(done["bodies"].as_array().unwrap().len(), 3, "{done}");
    assert_eq!(done["errors"], json!([]), "{done}");
}

/// R7-2, Split faces in a batch: made on the U stock at y 10, switched off, moved below the notch (y 2) and switched
/// on: the faces it would cut are not those it cut when made (F-188); refused, nothing stays.
#[test]
fn r7_2_a_batch_that_makes_and_brings_back_a_split_faces_is_checked() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"y","value":10}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"u"}));
    let points = json!([[-10, 0], [10, 0], [10, 20], [6, 20], [6, 4], [-6, 4], [-6, 20], [-10, 20]]);
    call(&mut r, "sketch_add", json!({"sketch":"u","entities":[{"type":"polyline","points":points,"closed":true}]}));
    call(&mut r, "extrude", json!({"sketch":"u","height":10,"op":"new_body","name":"stock"}));
    let error = refused(
        &mut r,
        "batch",
        json!({"steps":[
            step("split_face", json!({"plane":"XZ","offset":"y","name":"faces"})),
            step("feature_suppress", json!({"feature":"faces","suppressed":true})),
            step("param_set", json!({"name":"y","value":2})),
            step("feature_suppress", json!({"feature":"faces","suppressed":false})),
        ]}),
    );
    assert!(error.contains("batch step 4 (`feature_suppress`)") && error.contains("F-188"), "{error}");
}

/// R7-6: `trim` with `feature` and a new `keep` while the cutter stands past the rollback marker answers (the stored
/// cutter's Part read from its maker), and the server stays fully usable: no panic, no restricted mode.
#[test]
fn r7_6_a_trim_keep_past_the_marker_answers_without_a_panic() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"base"}));
    call(&mut r, "sketch_add", json!({"sketch":"base","entities":[{"type":"rect","w":60,"h":40}]}));
    call(&mut r, "extrude", json!({"sketch":"base","height":12,"name":"block"}));
    call(&mut r, "face_copy", json!({"faces":{"facing":"+z"},"name":"lid"}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"box"}));
    call(&mut r, "sketch_add", json!({"sketch":"box","entities":[{"type":"rect","cx":30,"w":60,"h":200}]}));
    call(&mut r, "extrude", json!({"sketch":"box","height":30,"op":"new_body","name":"cutter"}));
    call(&mut r, "trim", json!({"body":"lid","tool":"cutter","keep":[-15,0,12],"name":"left"}));
    call(&mut r, "history_rollback", json!({"after":"lid"}));
    call(&mut r, "trim", json!({"feature":"left","keep":[15,0,12]}));
    call(&mut r, "history_rollback", json!({"position":"end"}));
    assert_eq!(bbox_of(&mut r, "left"), vec![0.0, -20.0, 12.0, 30.0, 20.0, 12.0]);
    // Still a full server: a modelling call and a save go through.
    call(&mut r, "param_set", json!({"name":"free","value":1}));
}

/// R7-10 (not reproduced): two half discs cut from the same curves (a circle and its diameter) in a pattern laid
/// again by a count or a step edit. QymCAD 0.2 gives the old contour id to no region of the new copies, so the
/// operation is never taken to the other half by its kept id: the server refuses as D3-4 rules, and the half stays.
#[test]
fn r7_10_a_half_disc_of_a_relaid_copy_is_never_taken_as_its_twin() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"n","value":3}));
    call(&mut r, "param_set", json!({"name":"step","value":20}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"halves"}));
    let added = call(
        &mut r,
        "sketch_add",
        json!({"sketch":"halves","entities":[{"type":"circle","cx":0,"cy":0,"d":6},{"type":"line","x1":-3,"y1":0,"x2":3,"y2":0}]}),
    );
    let source = json!([added["created"][0]["circle"], added["created"][1]["entities"][0]]);
    call(&mut r, "sketch_pattern", json!({"sketch":"halves","entities":source,"kind":"linear","count":"n","dx":0,"dy":"step"}));
    call(&mut r, "extrude", json!({"sketch":"halves","profiles_at":[[0,21.5]],"height":5,"op":"new_body","name":"half"}));
    let upper = vec![-3.0, 20.0, 0.0, 3.0, 23.0, 5.0];
    assert_eq!(bbox_of(&mut r, "half"), upper);
    for (name, value) in [("n", 4), ("step", 23), ("step", 21), ("step", 17)] {
        let error = refused(&mut r, "param_set", json!({"name":name,"value":value}));
        assert!(error.contains("more than one region is cut from the curves it was cut from"), "{name} = {value}: {error}");
        assert_eq!(bbox_of(&mut r, "half"), upper);
    }
}
