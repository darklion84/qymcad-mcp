//! Round E, group 2 (review R7): files, export and Part copies, each finding reproduced here first and then held.
use qymcad_mcp::tools::Registry;
use serde_json::{json, Value};

pub(super) fn call(r: &mut Registry, tool: &str, args: Value) -> Value {
    let content = r.call(tool, args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
    serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap()
}
/// A block `w` × `h` × `z` centred on (`cx`, `cy`) on XY of the active Part, its feature and body named `name`.
pub(super) fn block(r: &mut Registry, name: &str, cx: f64, cy: f64, w: f64, h: f64, z: f64) -> Value {
    let sk = format!("{name}-sk");
    call(r, "sketch_create", json!({"plane":"XY","name":sk}));
    call(r, "sketch_add", json!({"sketch":sk,"entities":[{"type":"rect","cx":cx,"cy":cy,"w":w,"h":h}]}));
    call(r, "extrude", json!({"sketch":sk,"height":z,"op":"new_body","name":name}))
}
pub(super) fn first_part(r: &mut Registry, name: &str) -> u64 {
    let id = call(r, "doc_info", json!({}))["active_component"].as_u64().unwrap();
    call(r, "rename", json!({"target":{"part":id},"name":name}));
    id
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

/// R7-13 (not reproduced): the review took OBJ and STL to pass by the app's `repeated`, but QymCAD 0.2 lays the flat
/// formats through it too (`qymcad-session/src/export.rs` `lay` marks repeats after both nestings) and
/// `MeshTree::flattened` writes every repeat out as the source's first body: with the guard off, every one of these
/// formats wrote the clone's big block as its small one. So the guard stands for every mesh format; wherever an
/// export is let through, the file must hold the right bodies.
#[test]
fn r7_13_a_several_body_clone_export_is_right_or_refused_in_every_format() {
    let dir = crate::scratch::path("e2-r7-13-clone-export");
    std::fs::create_dir_all(&dir).unwrap();
    let small = |dy: f64| vec![-5., -5. + dy, 0., 5., 5. + dy, 10.];
    let big = |dy: f64| vec![30., -10. + dy, 0., 70., 10. + dy, 5.];
    let mut want = vec![small(0.), big(0.), small(100.), big(100.)];
    want.sort_by(|a, b| a.partial_cmp(b).unwrap());
    for format in ["stl", "glb", "obj", "3mf"] {
        let mut r = Registry::new();
        two_body_clone(&mut r);
        let path = dir.join(format!("all.{format}"));
        let _ = std::fs::remove_file(&path);
        match r.call("export", json!({"format":format,"path":path})).unwrap() {
            Err(error) => {
                assert!(error.contains("clone") && error.contains("part_copy"), "{format}: {error}");
                assert!(!path.exists(), "{format}");
            }
            Ok(_) if format == "stl" => {
                let got = read_back_mesh(&mut r, &path);
                assert_eq!(got, [vec![-5., -10., 0., 70., 110., 10.]], "{format}");
            }
            Ok(_) => assert_eq!(read_back_mesh(&mut r, &path), want, "{format}"),
        }
    }
}

/// The model part of a 3MF.
pub(super) fn threemf_model(path: &std::path::Path) -> String {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut model = String::new();
    archive.by_name("3D/3dmodel.model").unwrap().read_to_string(&mut model).unwrap();
    model
}
/// The JSON chunk of a GLB.
pub(super) fn glb_json(path: &std::path::Path) -> Value {
    let bytes = std::fs::read(path).unwrap();
    let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + length]).unwrap()
}

/// R7-14: a one-body clone written beside its source is the source's object placed again (QymCAD 0.2 `repeated`, STEP
/// `same_as`), so in 3MF, GLB and STEP it carries the source's colour, and in 3MF the source's name too. The report says the colour the file
/// holds and warns of what the clone lost; a clone of the source's own colour and a file of the clone alone warn of
/// nothing.
#[test]
fn r7_14_a_clone_written_as_its_sources_object_is_reported_as_written() {
    let dir = crate::scratch::path("e2-r7-14-clone-colour");
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    first_part(&mut r, "A");
    block(&mut r, "a", 0., 0., 10., 10., 10.);
    call(&mut r, "part_instance", json!({"source":"A","name":"A2","translation_mm":[0, 100, 0]}));
    let info = call(&mut r, "doc_info", json!({}));
    let bodies: Vec<Value> = info["bodies"].as_array().unwrap().iter().map(|b| b["id"].clone()).collect();
    assert_eq!(bodies.len(), 2, "{info}");
    let (source, clone) = (bodies[0].clone(), bodies[1].clone());
    call(&mut r, "appearance", json!({"body":source,"color":[200, 0, 0]}));
    call(&mut r, "appearance", json!({"body":clone,"color":[0, 0, 200]}));
    let warned = |report: &Value| report["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("A2"));
    for format in ["3mf", "glb", "step"] {
        let path = dir.join(format!("both.{format}"));
        let report = call(&mut r, "export", json!({"format":format,"path":path}));
        let row = report["bodies"].as_array().unwrap().iter().find(|b| b["id"] == clone).unwrap().clone();
        assert_eq!(row["color_rgb"], json!([200, 0, 0]), "{format}: the colour the file holds: {report}");
        let warning = report["warnings"].to_string();
        assert!(warned(&report) && warning.contains("colour"), "{format}: {report}");
        assert_eq!(warning.contains("name"), format == "3mf", "{format}: {warning}");
        if format == "3mf" {
            let model = threemf_model(&path);
            assert_eq!(model.matches("<mesh>").count(), 1, "one object for both: {model}");
            assert!(model.contains("#C80000") && !model.contains("#0000C8") && !model.contains("name=\"A2\""), "{model}");
        } else if format == "step" {
            // one product for both, coloured as the source: no colour of the clone's
            let text = std::fs::read_to_string(&path).unwrap();
            let colours: Vec<&str> = text.lines().filter(|l| l.contains("COLOUR_RGB")).collect();
            assert!(!colours.is_empty() && colours.iter().all(|l| !l.contains(",0.,0.,0.78")), "{colours:?}");
        } else {
            let gltf = glb_json(&path);
            let nodes = gltf["nodes"].as_array().unwrap();
            let mesh_of = |name: &str| nodes.iter().find(|n| n["name"] == name).unwrap()["mesh"].clone();
            assert_eq!(mesh_of("A2"), mesh_of("A"), "{gltf}");
        }
    }
    // the clone alone is its own object, in its own colour
    let path = dir.join("clone.3mf");
    let report = call(&mut r, "export", json!({"format":"3mf","path":path,"bodies":[clone]}));
    assert_eq!(report["bodies"][0]["color_rgb"], json!([0, 0, 200]), "{report}");
    assert!(!warned(&report), "{report}");
    // same colour: in GLB nothing is lost; in 3MF the name still is
    call(&mut r, "appearance", json!({"body":clone,"color":[200, 0, 0]}));
    let report = call(&mut r, "export", json!({"format":"glb","path":dir.join("same.glb")}));
    assert!(!warned(&report), "{report}");
    let report = call(&mut r, "export", json!({"format":"3mf","path":dir.join("same.3mf")}));
    assert!(warned(&report) && !report["warnings"].to_string().contains("colour"), "{report}");
}

/// The current bodies of Part `part`.
fn part_bodies(r: &mut Registry, part: &str) -> Vec<Value> {
    let info = call(r, "doc_info", json!({}));
    let id = info["components"].as_array().unwrap().iter().find(|c| c["name"] == part).unwrap_or_else(|| panic!("{part}"))["id"].clone();
    info["bodies"].as_array().unwrap().iter().filter(|b| b.get("owner_part").is_none() || b["owner_part"] == id).cloned().collect()
}

/// R7-16: the body marks of a body a later operation consumed (its own name, its hidden tick) reach the copy too, so a
/// body that comes back in the copy (its consumer deleted) has the source's marks, not the defaults.
#[test]
fn r7_16_a_copy_keeps_the_marks_of_consumed_bodies() {
    let mut r = Registry::new();
    call(&mut r, "doc_new", json!({}));
    first_part(&mut r, "A");
    block(&mut r, "a", 0., 0., 10., 10., 10.);
    block(&mut r, "c", 30., 0., 4., 4., 4.);
    let bodies = part_bodies(&mut r, "A");
    let (a, c) = (bodies[0]["id"].clone(), bodies[1]["id"].clone());
    call(&mut r, "rename", json!({"target":{"body":a},"name":"lid"}));
    call(&mut r, "rename", json!({"target":{"body":c},"name":"cap"}));
    call(&mut r, "appearance", json!({"body":c,"visible":false}));
    call(&mut r, "chamfer", json!({"body":a,"edges":{"extreme":"+z"},"dist":1,"name":"bevel-a"}));
    call(&mut r, "chamfer", json!({"body":c,"edges":{"extreme":"+z"},"dist":1,"name":"bevel-c"}));
    let copied = call(&mut r, "part_copy", json!({"source":"A","name":"A3","translation_mm":[0, 50, 0]}));
    let info = call(&mut r, "doc_info", json!({}));
    let a3 = info["components"].as_array().unwrap().iter().find(|cp| cp["name"] == "A3").unwrap()["id"].clone();
    let bevels: Vec<Value> = info["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["owner_part"] == a3 && n["name"].as_str().unwrap().starts_with("bevel"))
        .map(|n| n["id"].clone())
        .collect();
    assert_eq!(bevels.len(), 2, "{copied} {info}");
    for bevel in bevels {
        call(&mut r, "feature_delete", json!({"feature":bevel}));
    }
    let marks = |bodies: &[Value]| {
        let mut m: Vec<(Value, Value)> = bodies.iter().map(|b| (b["body_name"].clone(), b["visible"].clone())).collect();
        m.sort_by_key(|p| p.0.to_string());
        m
    };
    let copy = part_bodies(&mut r, "A3");
    assert_eq!(marks(&copy), [(json!("cap"), json!(false)), (json!("lid"), json!(true))], "{copy:?}");
}
