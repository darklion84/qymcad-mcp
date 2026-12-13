//! Round F, review R8, through normal MCP tools.
use super::round_e2::{block, call, first_part, glb_json, threemf_model};
use qymcad_mcp::tools::Registry;
use serde_json::json;

#[test]
fn r9_4_export_describes_face_colours_independently_of_the_part_override() {
    let docs = Registry::new().markdown();
    let export = docs.split_once("\n## export\n").unwrap().1.split("\n## ").next().unwrap();
    assert!(export.contains("Imported face colours are written independently of the Part override."), "{export}");
}

#[test]
fn r8_3_a_batch_can_roll_a_copied_split_back_and_forward() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    first_part(&mut r, "A");
    block(&mut r, "stock", 0., 0., 10., 10., 10.);
    call(&mut r, "split", json!({"body":"stock","plane":"XY","offset":4,"name":"cut"}));
    let before = call(&mut r, "doc_info", json!({}));

    let result = call(
        &mut r,
        "batch",
        json!({"steps":[
            {"tool":"part_copy","args":{"source":"A","name":"B"}},
            {"tool":"part_select","args":{"part":"B"}},
            {"tool":"history_rollback","args":{"position":"start"}},
            {"tool":"history_rollback","args":{"position":"end"}}
        ]}),
    );
    assert_eq!(result["errors"], json!([]), "{result}");
    assert_eq!(result["bodies"].as_array().unwrap().len(), 4, "{result}");
    let after = call(&mut r, "doc_info", json!({}));
    let copy = after["components"].as_array().unwrap().iter().find(|c| c["name"] == "B").unwrap();
    assert_eq!(after["active_component"], copy["id"]);
    call(&mut r, "undo", json!({}));
    assert_eq!(call(&mut r, "doc_info", json!({})), before);
}

#[test]
fn r8_5_an_uncoloured_source_exports_its_clone_without_an_explicit_colour() {
    let dir = crate::scratch::path("f-r8-5-clone-colour");
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    first_part(&mut r, "A");
    block(&mut r, "stock", 0., 0., 10., 10., 10.);
    call(&mut r, "part_instance", json!({"source":"A","name":"A2","translation_mm":[0,100,0]}));
    let info = call(&mut r, "doc_info", json!({}));
    let bodies = info["bodies"].as_array().unwrap();
    let clone = &bodies[1]["id"];
    call(&mut r, "appearance", json!({"body":clone,"color":[0,0,200]}));

    for format in ["glb", "3mf"] {
        let path = dir.join(format!("both.{format}"));
        let report = call(&mut r, "export", json!({"format":format,"path":path}));
        if format == "glb" {
            let gltf = glb_json(&path);
            let meshes = gltf["meshes"].as_array().unwrap();
            assert_eq!(meshes.len(), 1, "{gltf}");
            assert!(meshes[0]["primitives"].as_array().unwrap().iter().all(|p| p.get("material").is_none()), "{gltf}");
        } else {
            let model = threemf_model(&path);
            assert_eq!(model.matches("<mesh>").count(), 1, "{model}");
            assert!(!model.contains(" pid=") && !model.contains("<basematerials"), "{model}");
        }
        let rows = report["bodies"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        for row in rows {
            assert_eq!(row.get("color_rgb"), Some(&json!(null)), "{format}: {report}");
            assert_eq!(row["color_source"], "none", "{format}: {report}");
        }
        assert!(
            report["warnings"].as_array().unwrap().iter().any(|w| {
                let w = w.as_str().unwrap();
                w.contains("A2") && w.contains("no explicit colour") && w.contains("#0000C8")
            }),
            "{format}: {report}"
        );
    }
}
