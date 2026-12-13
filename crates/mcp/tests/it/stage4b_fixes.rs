//! Step 4b fixes over the registry: `move` adds numbers as numbers (item 4); `mirror` keep and the `circular_array`
//! angle reach the body (item 5).
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

fn call(r: &mut Registry, tool: &str, args: Value) -> Value {
    let c = r.call(tool, args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
    serde_json::from_str(c[0]["text"].as_str().unwrap()).unwrap()
}

/// A `side`×`side`×`height` block centred at (`cx`, `cy`).
fn block(r: &mut Registry, name: &str, cx: f64, cy: f64, side: f64, height: f64) -> Value {
    call(r, "sketch_create", json!({"plane":"XY","name":format!("{name} profile")}));
    call(r, "sketch_add", json!({"sketch":format!("{name} profile"),"entities":[{"type":"rect","cx":cx,"cy":cy,"w":side,"h":side}]}));
    call(r, "extrude", json!({"sketch":format!("{name} profile"),"height":height,"name":name}))["body"].clone()
}

/// The one current body: its volume and box.
fn only(r: &mut Registry) -> (f64, Vec<f64>) {
    let info = call(r, "doc_info", json!({}));
    let bodies = info["bodies"].as_array().unwrap();
    assert_eq!(bodies.len(), 1, "{info}");
    let bbox = bodies[0]["bbox"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    (bodies[0]["volume_mm3"].as_f64().unwrap(), bbox)
}

fn assert_body(r: &mut Registry, volume: f64, bbox: [f64; 6]) {
    let (v, b) = only(r);
    assert!((v - volume).abs() < 1e-3, "volume {v} vs {volume}");
    for (got, want) in b.iter().zip(bbox) {
        assert!((got - want).abs() < 1e-3, "bbox {b:?} vs {bbox:?}");
    }
}

/// The text of `document.ron` in the document saved at `path`.
fn document(path: &std::path::Path) -> String {
    String::from_utf8(crate::archive::entries(path)["document.ron"].clone()).unwrap()
}

#[test]
fn a_repeated_numeric_move_stores_the_sum_as_a_number_and_a_formula_keeps_its_text() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    call(&mut r, "param_set", json!({"name":"step","value":2}));
    block(&mut r, "stock", 0., 0., 10., 10.);
    let first = call(&mut r, "move", json!({"dx":10}));
    let second = call(&mut r, "move", json!({"dx":5.5}));
    assert_eq!(second["reused"], true);
    assert_eq!(second["body"], first["body"]);
    assert_eq!(second["transform"][3], 15.5);
    assert_body(&mut r, 1000., [10.5, -5., 0., 20.5, 5., 10.]);
    let path = crate::scratch::path("stage4b-fixes-move.qcad");
    call(&mut r, "doc_save", json!({"path":path}));
    let text = document(&path);
    // As the app's own accumulation (`with_change`): 10 + 5.5 is stored as the number 15.5, not as a sum formula.
    assert!(!text.contains("(10) + (5.5)") && !text.contains("10 + 5.5"), "{text}");
    assert!(text.contains("15.5"), "{text}");
    // A formula step keeps both terms and follows the parameter.
    call(&mut r, "move", json!({"dx":"step"}));
    assert_body(&mut r, 1000., [12.5, -5., 0., 22.5, 5., 10.]);
    call(&mut r, "doc_save", json!({"path":path}));
    assert!(document(&path).contains("(15.5) + (step)"), "{}", document(&path));
    call(&mut r, "param_set", json!({"name":"step","value":4}));
    assert_body(&mut r, 1000., [14.5, -5., 0., 24.5, 5., 10.]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn mirror_keep_false_leaves_only_the_image_and_keep_true_both_halves() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    block(&mut r, "stock", 10., 0., 10., 10.);
    assert_body(&mut r, 1000., [5., -5., 0., 15., 5., 10.]);
    call(&mut r, "mirror", json!({"plane":"YZ","keep":false,"name":"image"}));
    assert_body(&mut r, 1000., [-15., -5., 0., -5., 5., 10.]);
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "mirror");
    call(&mut r, "mirror", json!({"plane":"YZ","keep":true,"name":"both"}));
    assert_body(&mut r, 2000., [-15., -5., 0., 15., 5., 10.]);
    assert_eq!(call(&mut r, "undo", json!({}))["undone"]["tool"], "mirror");
    // keep defaults to true.
    call(&mut r, "mirror", json!({"plane":"YZ"}));
    assert_body(&mut r, 2000., [-15., -5., 0., 15., 5., 10.]);
}

#[test]
fn circular_array_angle_is_the_span_and_follows_dimension_set() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    block(&mut r, "seed", 30., 0., 4., 4.);
    // Three copies over 90°: at 0°, 45° and 90° (QymCAD 0.2: a part turn is the span, the last copy on the angle).
    call(&mut r, "circular_array", json!({"count":3,"angle":90,"name":"fan"}));
    // The 90° copy reaches y = 32 (0.1.1's rule, copies at 0°, 30° and 60°, reached 30·sin 60° + 2·√2 ≈ 28.8).
    assert_body(&mut r, 3. * 64., [-2., -2., 0., 32., 32., 4.]);
    // 180°: copies at 0°, 90° and 180°.
    call(&mut r, "dimension_set", json!({"target":{"feature":"fan","key":"angle"},"value":180}));
    assert_body(&mut r, 3. * 64., [-32., -2., 0., 32., 32., 4.]);
    // A full turn: 120° apart, the copies at 120° and 240° turned with their place.
    call(&mut r, "dimension_set", json!({"target":{"feature":"fan","key":"angle"},"value":360}));
    let (s60, c60) = (60f64.to_radians().sin(), 60f64.to_radians().cos());
    let half = 2. * (s60 + c60);
    assert_body(&mut r, 3. * 64., [-30. * c60 - half, -30. * s60 - half, 0., 32., 30. * s60 + half, 4.]);
}

/// sRGB byte to the linear factor glTF stores (`baseColorFactor` is linear, KHR glTF 2.0 §3.9.2).
fn linear(byte: u8) -> f64 {
    let c = f64::from(byte) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// The colour each file format holds for the Part (step 4b fixes, item 8; STEP is checked in the engine tests):
/// 3MF a base material whose display colour the object takes, GLB the linear base colour of the mesh's material, OBJ
/// none (no material library, no `usemtl`, no vertex colours). A palette colour (no override) is written by none.
#[test]
fn the_part_colour_is_in_the_3mf_and_glb_files_and_obj_stays_colourless() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    let body = block(&mut r, "stock", 0., 0., 10., 10.);
    let dir = crate::scratch::path("stage4b-colour-files");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let palette = call(&mut r, "doc_info", json!({}))["bodies"][0]["color_rgb"].clone();
    let palette: Vec<u8> = palette.as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect();
    for (colour, source) in [(vec![17u8, 34, 51], "manual"), (palette, "palette")] {
        if source == "manual" {
            call(&mut r, "appearance", json!({"body":body,"color":colour}));
        } else {
            call(&mut r, "appearance", json!({"body":body,"color":null}));
        }
        let hex = format!("#{:02X}{:02X}{:02X}", colour[0], colour[1], colour[2]);
        let (written_rgb, written_source) = if source == "manual" { (json!(colour), "manual") } else { (Value::Null, "none") };
        let path = dir.join("part.3mf");
        let report = call(&mut r, "export", json!({"format":"3mf","path":path}));
        assert_eq!(report["colors"], true);
        assert_eq!(report["bodies"][0]["color_source"], written_source);
        assert_eq!(report["bodies"][0].get("color_rgb"), Some(&written_rgb));
        let model = String::from_utf8(crate::archive::entries(&path)["3D/3dmodel.model"].clone()).unwrap();
        if source == "palette" {
            // Only an override colour is written: the palette colour leaves the object without a material.
            assert!(!model.contains("basematerials") && !model.contains("pid="), "{source}: {model}");
            assert!(!model.contains(&hex), "{model}");
        } else {
            assert!(model.contains(&format!("<base name=\"{hex}\" displaycolor=\"{hex}\"/>")), "{source}: {model}");
            assert!(model.contains("<basematerials id=\"1\">") && model.contains("pid=\"1\" pindex=\"0\""), "{model}");
            assert_eq!(model.matches("<base ").count(), 1, "{model}");
        }

        let path = dir.join("part.glb");
        let report = call(&mut r, "export", json!({"format":"glb","path":path}));
        assert_eq!(report["bodies"][0]["color_source"], written_source);
        assert_eq!(report["bodies"][0].get("color_rgb"), Some(&written_rgb));
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"glTF");
        let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        assert_eq!(&bytes[16..20], b"JSON");
        let gltf: Value = serde_json::from_slice(&bytes[20..20 + length]).unwrap();
        if source == "palette" {
            assert!(gltf.get("materials").is_none() && gltf["meshes"][0]["primitives"][0].get("material").is_none(), "{gltf}");
        } else {
            let materials = gltf["materials"].as_array().unwrap();
            assert_eq!(materials.len(), 1, "{gltf}");
            assert_eq!(gltf["meshes"][0]["primitives"][0]["material"], 0);
            let factor = materials[0]["pbrMetallicRoughness"]["baseColorFactor"].as_array().unwrap();
            for (got, byte) in factor.iter().zip(&colour) {
                assert!((got.as_f64().unwrap() - linear(*byte)).abs() < 1e-6, "{source}: {factor:?} vs {colour:?}");
            }
            assert_eq!(factor[3], 1.0);
        }

        let path = dir.join("part.obj");
        let report = call(&mut r, "export", json!({"format":"obj","path":path}));
        assert_eq!(report["colors"], false);
        let obj = std::fs::read_to_string(&path).unwrap();
        assert!(!obj.contains("mtllib") && !obj.contains("usemtl"), "{obj}");
        assert!(obj.lines().filter(|l| l.starts_with("v ")).all(|l| l.split_whitespace().count() == 4), "no vertex colours");
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        assert!(files.iter().all(|f| !f.ends_with(".mtl")), "{files:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
