use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

fn call(registry: &mut Registry, tool: &str, args: Value) -> Value {
    let content = registry.call(tool, args).unwrap().unwrap_or_else(|error| panic!("{tool}: {error}"));
    serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn svgz_import_matches_svg_for_explicit_and_auto_formats() {
    let dir = crate::scratch::path("round-t-svgz");
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("drawing.svg");
    let svgz = dir.join("drawing.svgz");
    std::fs::write(
        &svg,
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><rect x="1" y="1" width="30" height="30"/><rect x="5" y="5" width="10" height="10"/></svg>"#,
    )
    .unwrap();
    // Fixed gzip bytes keep this test independent of external programs.
    const SVGZ: &[u8] = &[
        0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0xff, 0x4d, 0xcd, 0x4b, 0x0a, 0x80, 0x30, 0x0c, 0x45, 0xd1, 0xad, 0x84, 0x2c,
        0xc0, 0xb4, 0x6a, 0x27, 0x62, 0xdd, 0x8c, 0x4a, 0x5b, 0xf0, 0x87, 0x06, 0xa3, 0xbb, 0xb7, 0x16, 0x51, 0x27, 0x8f, 0x3b, 0x38, 0xf0,
        0xea, 0x6d, 0x77, 0x70, 0x8c, 0xc3, 0xb4, 0x59, 0xf4, 0xcc, 0x4b, 0x45, 0x24, 0x22, 0x99, 0x14, 0xd9, 0xbc, 0x3a, 0xca, 0x95, 0x52,
        0x14, 0x05, 0x82, 0x84, 0x8e, 0xbd, 0xc5, 0x52, 0x21, 0xf8, 0x3e, 0x38, 0xcf, 0xa9, 0x9b, 0x7a, 0xed, 0x5b, 0x86, 0xc3, 0xa2, 0x46,
        0x38, 0xd3, 0x3e, 0xb0, 0xf8, 0xc1, 0xd8, 0xf4, 0x49, 0x93, 0xa4, 0x79, 0xa5, 0xfe, 0x49, 0x9d, 0xe4, 0xfd, 0xd8, 0x5c, 0x15, 0x47,
        0x70, 0x58, 0x99, 0x00, 0x00, 0x00,
    ];
    std::fs::write(&svgz, SVGZ).unwrap();

    let mut registry = Registry::new();
    call(&mut registry, "doc_new", json!({}));
    let plain = call(&mut registry, "sketch_import", json!({"path":svg,"format":"svg","plane":"XY"}));
    for format in ["svg", "auto"] {
        let packed = call(&mut registry, "sketch_import", json!({"path":svgz,"format":format,"plane":"XY"}));
        assert_eq!(packed["format"], "svg", "{format}");
        assert_eq!(packed["entities"], plain["entities"], "{format}");
        let contour_shape = |result: &Value| {
            result["contours"]
                .as_array()
                .unwrap()
                .iter()
                .map(|contour| (contour["parent"].is_null(), contour["closed"].as_bool().unwrap(), contour["area"].as_f64().unwrap()))
                .collect::<Vec<_>>()
        };
        assert_eq!(contour_shape(&packed), contour_shape(&plain), "{format}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn piece_names_and_dimension_name_report_their_argument_on_length_refusal() {
    let mut registry = Registry::new();
    call(&mut registry, "doc_new", json!({}));
    let too_long = "x".repeat(257);
    for (tool, args, argument) in [
        ("split", json!({"plane":"XY","piece_names":["a","b",too_long]}), "piece_names[2]"),
        ("body_boolean", json!({"a":1,"b":2,"piece_names":["a",too_long]}), "piece_names[1]"),
        (
            "sketch_edit",
            json!({"op":"offset","sketch":1,"curves":[1],"distance":1,"toward":[0,0],"dimension_name":too_long}),
            "dimension_name",
        ),
    ] {
        let error = registry.call(tool, args).unwrap().unwrap_err();
        assert!(error.contains(argument), "{tool}: {error}");
        assert!(!error.contains("`name`"), "{error}");
    }
}

#[test]
fn named_piece_and_dimension_arguments_accept_256_characters() {
    let mut registry = Registry::new();
    call(&mut registry, "doc_new", json!({}));
    let name = "x".repeat(256);
    call(&mut registry, "sketch_create", json!({"plane":"XY","name":"section"}));
    call(&mut registry, "sketch_add", json!({"sketch":"section","entities":[{"type":"rect","w":20,"h":20}]}));
    call(&mut registry, "extrude", json!({"sketch":"section","height":20,"name":"stock"}));
    let split = call(&mut registry, "split", json!({"body":"stock","plane":"XY","offset":10,"piece_names":[name.clone(),"upper"]}));
    assert_eq!(split["pieces"][0]["name"], name);

    call(&mut registry, "sketch_create", json!({"plane":"XY","name":"offset sketch"}));
    let circle = call(&mut registry, "sketch_add", json!({"sketch":"offset sketch","entities":[{"type":"circle","cx":0,"cy":0,"d":10}]}));
    let circle = circle["created"][0]["circle"].clone();
    let offset = call(
        &mut registry,
        "sketch_edit",
        json!({"op":"offset","sketch":"offset sketch","curves":circle,"distance":2,"toward":[8,0],"dimension_name":name}),
    );
    assert_eq!(offset["edit"]["dimensions"].as_array().unwrap().len(), 1, "{offset}");
    assert!(
        call(&mut registry, "doc_info", json!({}))["named_dimensions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|dimension| dimension["name"] == name),
        "the 256-character dimension_name was not stored"
    );
}

#[test]
fn batch_rolls_back_first_step_when_later_piece_name_is_too_long() {
    let mut registry = Registry::new();
    call(&mut registry, "doc_new", json!({}));
    call(&mut registry, "sketch_create", json!({"plane":"XY","name":"profile"}));
    call(&mut registry, "sketch_add", json!({"sketch":"profile","entities":[{"type":"rect","w":20,"h":20}]}));
    call(&mut registry, "extrude", json!({"sketch":"profile","height":10,"name":"stock"}));
    let before = call(&mut registry, "doc_info", json!({}));
    let error = registry
        .call(
            "batch",
            json!({"steps":[
                {"tool":"param_set","args":{"name":"batch_marker","value":1}},
                {"tool":"split","args":{"body":"stock","plane":"XY","offset":5,"piece_names":["lower", "x".repeat(257)]}}
            ]}),
        )
        .unwrap()
        .unwrap_err();
    assert!(error.contains("step 2") && error.contains("piece_names[1]"), "{error}");
    assert_eq!(call(&mut registry, "doc_info", json!({})), before, "failed batch kept the first step");
}
