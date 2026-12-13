//! Round I live-test output contracts.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};
fn call(r: &mut Registry, name: &str, args: Value) -> Value {
    let content = r.call(name, args).unwrap().unwrap();
    serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap()
}
/// 0.1.1 gave this cone two blend rims split into two patches of one name each: four faces flagged `ambiguous_id`, a
/// warning, and a select by such an id refused. QymCAD 0.2 names every piece of a split face apart - one keeps the name
/// of the whole, every other is named after what cut it off (`qymcad-occt/src/naming/pieces.rs:1-4`) - so no face id is
/// shared: on this fixture and on a top face a slot splits in two, every face has its own id, none is flagged, no
/// warning is given, and each face selects alone by its id. Should a shared id come back, this test fails and the
/// refusal path is to be checked again.
#[test]
fn duplicate_face_warning_and_flags_survive_protocol_formatting() {
    let mut r = Registry::new();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/fixtures/cone_negative_chamfer.qcad");
    call(&mut r, "doc_open", json!({"path":path}));
    let distinct = |r: &mut Registry, body: &Value| {
        let topology = call(r, "topology", json!({"body":body}));
        assert!(topology.get("warnings").is_none_or(Value::is_null), "{topology}");
        let faces = topology["faces"].as_array().unwrap().clone();
        let ids: std::collections::BTreeSet<_> = faces.iter().map(|f| f["id"].to_string()).collect();
        assert_eq!(ids.len(), faces.len(), "every face has its own id");
        for f in &faces {
            assert_ne!(f["ambiguous_id"], true, "{f}");
            assert_eq!(call(r, "select", json!({"body":body,"faces":f["id"]}))["count"], 1, "{f}");
        }
        faces.len()
    };
    let cone = call(&mut r, "doc_info", json!({}))["bodies"][0]["id"].clone();
    assert!(distinct(&mut r, &cone) > 1);
    assert!(call(&mut r, "topology", json!({}))["faces"].as_array().unwrap().iter().all(|f| f["kind"] != "sphere"));
    // Unique stock planes still select normally.
    assert_eq!(call(&mut r, "select", json!({"faces":{"facing":"+z"}}))["count"], 1);
    // A slot 5 deep across the top of a 10×20×20 block splits the top in two pieces: 6 − 1 + 2 + 3 = 10 faces.
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY","name":"p"}));
    call(&mut r, "sketch_add", json!({"sketch":"p","entities":[{"type":"rect","w":10,"h":20}]}));
    let block = call(&mut r, "extrude", json!({"sketch":"p","height":20}))["body"].clone();
    call(&mut r, "plane_offset", json!({"base":"XY","dist":20,"name":"top"}));
    call(&mut r, "sketch_create", json!({"plane":{"plane":"top"},"name":"s"}));
    call(&mut r, "sketch_add", json!({"sketch":"s","entities":[{"type":"rect","w":2,"h":30}]}));
    let slotted = call(&mut r, "extrude", json!({"sketch":"s","height":5,"op":"cut","target":block,"direction":"reverse"}))["body"].clone();
    assert_eq!(distinct(&mut r, &slotted), 10);
    assert_eq!(
        call(&mut r, "select", json!({"body":slotted,"faces":{"facing":"+z"}}))["count"],
        3,
        "the two top pieces and the floor of the slot"
    );
}

#[test]
fn revolve_description_gives_concrete_conditional_workaround() {
    let tools = Registry::new().list();
    let description = tools.iter().find(|t| t["name"] == "revolve").unwrap()["description"].as_str().unwrap();
    for text in ["sketch's +y", "larger x", "endpoints", "overlapping", "orientation alone", "partial turn"] {
        assert!(description.contains(text), "{text}: {description}");
    }
    assert!(!description.contains("F-067") && !description.contains("negative side"));
}

#[test]
fn bbox_json_uses_one_four_decimal_precision_on_build_open_info_and_undo() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "sketch_create", json!({"plane":"XY", "name":"stock"}));
    call(&mut r, "sketch_add", json!({"sketch":"stock", "entities":[{"type":"rect", "w":72.345,"h":7.2}]}));
    let built = call(&mut r, "extrude", json!({"sketch":"stock","height":1.23456}));
    // Centered prism extrema are ±width/2, ±depth/2, [0,height].
    // Decimal reporting rounds 1.23456 to 1.2346; ±36.1725 must retain the fourth decimal.
    let expected = json!([-72.345 / 2.0, -7.2 / 2.0, 0.0, 72.345 / 2.0, 7.2 / 2.0, 1.2346]);
    assert_eq!(built["rebuild"]["bodies"][0]["bbox"], expected, "feature bbox has four decimals");
    assert_eq!(call(&mut r, "doc_info", json!({}))["bodies"][0]["bbox"], expected, "info removes f32 noise");
    call(&mut r, "param_set", json!({"name":"unused","value":1}));
    assert_eq!(call(&mut r, "undo", json!({}))["bodies"][0]["bbox"], expected);
    let path = crate::scratch::path("qymcad-round-i-bbox.qcad");
    call(&mut r, "doc_save", json!({"path":path}));
    let opened = call(&mut r, "doc_open", json!({"path":path}));
    assert_eq!(opened["doc"]["bodies"][0]["bbox"], expected);
    assert_eq!(opened["rebuild"]["bodies"][0]["bbox"], expected);
}

#[test]
fn bbox_descriptions_explain_decimal_rounding_and_display_caption() {
    let tools = Registry::new().list();
    let info = tools.iter().find(|t| t["name"] == "doc_info").unwrap()["description"].as_str().unwrap();
    for text in ["4 decimal", "half away from zero", "negative zero", "over-bound"] {
        assert!(info.contains(text), "{text}: {info}");
    }
    let render = tools.iter().find(|t| t["name"] == "render").unwrap()["description"].as_str().unwrap();
    assert!(render.contains("caption") && render.contains("rounded") && render.contains("display"));
}

#[test]
fn curved_area_descriptions_do_not_understate_small_face_error() {
    let tools = Registry::new().list();
    for name in ["topology", "sketch_info"] {
        let description = tools.iter().find(|t| t["name"] == name).unwrap()["description"].as_str().unwrap();
        for text in ["tessellation", "up to ~2%", "small curved", "flat faces with curved boundaries", "not a guaranteed bound"] {
            assert!(description.contains(text), "{name} {text}: {description}");
        }
        assert!(!description.contains("0.1–0.2%"), "{description}");
    }
}
