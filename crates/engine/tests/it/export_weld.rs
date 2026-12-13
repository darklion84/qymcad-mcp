//! F-093 on QymCAD 0.2: the app writes every corner of a body once per face, so a slicer reads every edge between faces
//! as open. The server joins each body's copies of one point (as 0.1.1 did) in OBJ, 3MF and GLB, read here by their
//! indices as written: every edge of a closed body has exactly two triangles, one each way; the bodies, their names,
//! colours, places and the tree are left as the app wrote them.

use super::golden_stage4a_body::{block, extrude, n, rect, xy};
use super::golden_stage7_hinge::extrude_named;
use qymcad_engine::*;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

/// One mesh object of a file: its name, its colour (3MF), its points and its triangles by places in them.
#[derive(Debug)]
struct Object {
    name: String,
    colour: Option<String>,
    points: Vec<[f64; 3]>,
    tris: Vec<[usize; 3]>,
}

/// The objects of an OBJ, every `f` checked to name only the points of its own object.
fn obj(path: &Path) -> Vec<Object> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut out: Vec<Object> = Vec::new();
    let mut base = 1;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("o") => {
                if let Some(last) = out.last() {
                    base += last.points.len();
                }
                out.push(Object { name: words.collect::<Vec<_>>().join(" "), colour: None, points: Vec::new(), tris: Vec::new() });
            }
            Some("v") => {
                let p: Vec<f64> = words.map(|w| w.parse().unwrap()).collect();
                out.last_mut().unwrap().points.push([p[0], p[1], p[2]]);
            }
            Some("f") => {
                let o = out.last_mut().unwrap();
                let k: Vec<usize> = words.map(|w| w.parse::<usize>().unwrap()).collect();
                assert_eq!(k.len(), 3, "{line}");
                for &i in &k {
                    assert!(i >= base && i < base + o.points.len(), "{line}: names a point of another object");
                }
                o.tris.push([k[0] - base, k[1] - base, k[2] - base]);
            }
            _ => {}
        }
    }
    out
}

/// The model part of a 3MF.
fn model(path: &Path) -> String {
    let out = std::process::Command::new("/usr/bin/unzip").arg("-p").arg(path).arg("3D/3dmodel.model").output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    Some(&tag[at..at + tag[at..].find('"').unwrap()])
}

/// The objects of a 3MF holding a mesh, each with its colour (`pid`/`pindex` into the base materials).
fn threemf(path: &Path) -> Vec<Object> {
    let model = model(path);
    let palette: Vec<&str> = model.lines().filter(|l| l.contains("<base ")).map(|l| attr(l, "displaycolor").unwrap()).collect();
    let mut out: Vec<Object> = Vec::new();
    for line in model.lines() {
        if line.contains("<object ") {
            let colour = attr(line, "pindex").map(|k| palette[k.parse::<usize>().unwrap()].to_owned());
            out.push(Object { name: attr(line, "name").unwrap_or("").into(), colour, points: Vec::new(), tris: Vec::new() });
        } else if line.contains("<vertex ") {
            let c = |a| attr(line, a).unwrap().parse::<f64>().unwrap();
            out.last_mut().unwrap().points.push([c("x"), c("y"), c("z")]);
        } else if line.contains("<triangle ") {
            let c = |a| attr(line, a).unwrap().parse::<usize>().unwrap();
            let o = out.last_mut().unwrap();
            let t = [c("v1"), c("v2"), c("v3")];
            assert!(t.iter().all(|&i| i < o.points.len()), "{line}");
            o.tris.push(t);
        }
    }
    out.retain(|o| !o.tris.is_empty());
    out
}

/// The meshes of a GLB: the points of each mesh's POSITION accessor and the triangles of all its primitives.
fn glb(path: &Path) -> Vec<Object> {
    let bytes = std::fs::read(path).unwrap();
    let u32_at = |k: usize| u32::from_le_bytes(bytes[k..k + 4].try_into().unwrap()) as usize;
    assert_eq!(&bytes[..4], b"glTF");
    let json_len = u32_at(12);
    let doc: serde_json::Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
    let bin = &bytes[20 + json_len + 8..];
    let view = |accessor: &serde_json::Value| {
        let v = &doc["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        let at = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        &bin[at..at + v["byteLength"].as_u64().unwrap() as usize]
    };
    let mut out = Vec::new();
    for mesh in doc["meshes"].as_array().unwrap() {
        let mut o = Object { name: String::new(), colour: None, points: Vec::new(), tris: Vec::new() };
        let position = mesh["primitives"][0]["attributes"]["POSITION"].as_u64().unwrap() as usize;
        let floats: Vec<f64> =
            view(&doc["accessors"][position]).chunks(4).map(|c| f64::from(f32::from_le_bytes(c.try_into().unwrap()))).collect();
        o.points = floats.chunks(3).map(|p| [p[0], p[1], p[2]]).collect();
        for primitive in mesh["primitives"].as_array().unwrap() {
            assert_eq!(primitive["attributes"]["POSITION"].as_u64().unwrap() as usize, position, "one point list per mesh");
            let indices = &doc["accessors"][primitive["indices"].as_u64().unwrap() as usize];
            let k: Vec<usize> = view(indices).chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as usize).collect();
            assert!(k.iter().all(|&i| i < o.points.len()));
            o.tris.extend(k.chunks(3).map(|t| [t[0], t[1], t[2]]));
        }
        out.push(o);
    }
    out
}

/// The edges of `o` that do not have exactly one triangle each way (by the points' places, as a slicer reads them).
fn open_edges(o: &Object) -> Vec<[usize; 2]> {
    let mut directed: HashMap<[usize; 2], usize> = HashMap::new();
    for &[a, b, c] in &o.tris {
        for e in [[a, b], [b, c], [c, a]] {
            *directed.entry(e).or_default() += 1;
        }
    }
    let mut open: Vec<[usize; 2]> =
        directed.iter().filter(|(&[a, b], &k)| k != 1 || directed.get(&[b, a]) != Some(&1)).map(|(e, _)| *e).collect();
    open.sort();
    open
}

/// Closed by its indices, every point once.
fn closed(o: &Object, what: &str) {
    assert!(!o.tris.is_empty(), "{what}: no triangles");
    let open = open_edges(o);
    assert!(open.is_empty(), "{what}: {} open edges of {} triangles, {} points", open.len(), o.tris.len(), o.points.len());
    let distinct: BTreeSet<[u64; 3]> = o.points.iter().map(|p| p.map(|c| (c + 0.0).to_bits())).collect();
    assert_eq!(distinct.len(), o.points.len(), "{what}: a point written twice");
}

fn bounds(points: &[[f64; 3]]) -> [f64; 6] {
    let mut b = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
    for p in points {
        for k in 0..3 {
            b[k] = b[k].min(p[k]);
            b[k + 3] = b[k + 3].max(p[k]);
        }
    }
    b
}

fn export(s: &mut Session, format: ExportFormat, name: &str) -> (std::path::PathBuf, ExportReport) {
    let path = crate::scratch::path(name);
    let report = s.export_visible(format, &path, Quality::Standard, None, false).unwrap();
    (path, report)
}

/// The 10 mm cube of F-093: 8 points and 12 triangles in OBJ, 3MF and GLB, every edge between two triangles.
#[test]
fn a_cube_is_eight_points_and_twelve_triangles_closed_by_its_indices() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 10., 10., 10.);
    let (path, report) = export(&mut s, ExportFormat::Obj, "weld-cube.obj");
    assert_eq!(report.triangles, Some(12));
    let objects = obj(&path);
    let (p3, _) = export(&mut s, ExportFormat::ThreeMf, "weld-cube.3mf");
    let (pg, _) = export(&mut s, ExportFormat::Glb, "weld-cube.glb");
    for (what, objects) in [("obj", objects), ("3mf", threemf(&p3)), ("glb", glb(&pg))] {
        assert_eq!(objects.len(), 1, "{what}");
        assert_eq!((objects[0].points.len(), objects[0].tris.len()), (8, 12), "{what}");
        closed(&objects[0], what);
    }
    assert_eq!(bounds(&obj(&path)[0].points), [-5., -5., 0., 5., 5., 10.]);
}

/// A cylinder: its side closes on itself along a seam, and its rims join the side to the caps.
#[test]
fn a_cylinder_is_closed_across_its_seam() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &n(0.), &n(0.), &n(12.), false).unwrap();
    extrude(&mut s, sk, 7.);
    let (po, report) = export(&mut s, ExportFormat::Obj, "weld-rod.obj");
    let (p3, _) = export(&mut s, ExportFormat::ThreeMf, "weld-rod.3mf");
    let (pg, _) = export(&mut s, ExportFormat::Glb, "weld-rod.glb");
    for (what, objects) in [("obj", obj(&po)), ("3mf", threemf(&p3)), ("glb", glb(&pg))] {
        assert_eq!(objects.len(), 1, "{what}");
        assert_eq!(Some(objects[0].tris.len()), report.triangles, "{what}");
        closed(&objects[0], what);
    }
    let volume = report.bodies[0].mesh_volume_mm3.unwrap();
    assert!((volume - std::f64::consts::PI * 36. * 7.).abs() < 0.01 * volume, "{volume}");
}

/// Two Parts, one placed: two objects whose points stay apart, each where doc_info puts it, the placed Part in its
/// colour; the tree (the root assembly's object of components) is the app's.
#[test]
fn two_placed_parts_stay_two_objects_where_doc_info_puts_them() {
    let mut s = Session::new_part().unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 10., 10.);
    extrude_named(&mut s, sk, 10., "a");
    s.part_new("other").unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 4., 4.);
    let b = extrude_named(&mut s, sk, 4., "b");
    s.part_place(&PartRef::Name("other".into()), [30., 0., 50.], None).unwrap();
    s.appearance(BodyId::Node(b), None, Some(Some([200, 30, 30]))).unwrap();
    let info = s.info();
    let (po, _) = export(&mut s, ExportFormat::Obj, "weld-parts.obj");
    let objects = obj(&po);
    assert_eq!(objects.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["Part 1", "other"]);
    for (o, body) in objects.iter().zip(&info.bodies) {
        assert_eq!((o.points.len(), o.tris.len()), (8, 12), "{}", o.name);
        closed(o, &o.name);
        assert_eq!(bounds(&o.points), body.bbox_world, "{}", o.name);
    }
    let (p3, _) = export(&mut s, ExportFormat::ThreeMf, "weld-parts.3mf");
    let objects = threemf(&p3);
    assert_eq!(objects.len(), 2);
    for o in &objects {
        assert_eq!((o.points.len(), o.tris.len()), (8, 12), "{}", o.name);
        closed(o, &o.name);
    }
    let other = objects.iter().find(|o| o.name == "other").unwrap();
    assert_eq!(other.colour.as_deref(), Some("#C81E1E"), "the Part's colour");
    let model = model(&p3);
    assert_eq!(model.matches("<component ").count(), 2, "the root assembly places both Parts: {model}");
    assert!(model.contains("transform=\"1 0 0 0 1 0 0 0 1 30 0 50\""), "{model}");
    let (pg, _) = export(&mut s, ExportFormat::Glb, "weld-parts.glb");
    for o in glb(&pg) {
        closed(&o, "glb");
    }
}

/// A Part placed again (an instance) is one mesh written once and placed twice, joined once.
#[test]
fn an_instance_is_written_once_and_joined() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 6., 8., 4.);
    let first = s.info().components[1].name.clone();
    s.part_instance(&PartRef::Name(first), "again", Some([0., 40., 0.]), None).unwrap();
    for format in [ExportFormat::ThreeMf, ExportFormat::Glb, ExportFormat::Obj] {
        let name = format!("weld-instance.{}", format.extensions()[0]);
        let (path, report) = export(&mut s, format, &name);
        assert_eq!(report.bodies.len(), 2);
        let objects = match format {
            ExportFormat::ThreeMf => threemf(&path),
            ExportFormat::Glb => glb(&path),
            _ => obj(&path),
        };
        // 3MF and GLB hold a repeated mesh once; OBJ writes it again where it stands
        assert_eq!(objects.len(), if format == ExportFormat::Obj { 2 } else { 1 }, "{format:?}");
        for o in &objects {
            assert_eq!((o.points.len(), o.tris.len()), (8, 12), "{format:?}");
            closed(o, &name);
        }
    }
}

/// A sheet stays open, and only along its rim: a disc copied off a cylinder's top. The cylinder beside it is closed.
#[test]
fn a_sheet_is_open_only_along_its_rim() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &n(0.), &n(0.), &n(20.), false).unwrap();
    extrude(&mut s, sk, 5.);
    s.face_copy(None, &Sel::Facing { dir: [0., 0., 1.], tol_deg: 1. }, Some("lid")).unwrap();
    for format in [ExportFormat::Obj, ExportFormat::ThreeMf] {
        let name = format!("weld-sheet.{}", format.extensions()[0]);
        let (path, report) = export(&mut s, format, &name);
        let objects = if format == ExportFormat::Obj { obj(&path) } else { threemf(&path) };
        assert_eq!(objects.len(), 2, "{format:?}");
        let sheet = report.bodies.iter().position(|b| b.sheet).unwrap();
        closed(&objects[1 - sheet], "the cylinder");
        let lid = &objects[sheet];
        let open = open_edges(lid);
        assert!(open.len() >= 16, "{format:?}: the rim is open: {}", open.len());
        for [a, b] in open {
            for p in [lid.points[a], lid.points[b]] {
                assert!((p[0].hypot(p[1]) - 10.).abs() < 1e-6 && (p[2] - 5.).abs() < 1e-9, "{format:?}: open inside the disc at {p:?}");
            }
        }
        let distinct: BTreeSet<[u64; 3]> = lid.points.iter().map(|p| p.map(|c| (c + 0.0).to_bits())).collect();
        assert_eq!(distinct.len(), lid.points.len(), "{format:?}: the sheet's points once each");
    }
}

/// A list of bodies and visible_only write what they wrote before, each body joined.
#[test]
fn listed_and_visible_only_exports_are_joined_too() {
    let mut s = Session::new_part().unwrap();
    let make = |s: &mut Session, name: &str, x: f64| {
        let sk = rect(s, &xy(), x, 0., 4., 6.);
        extrude_named(s, sk, 3., name)
    };
    let a = make(&mut s, "A", 0.);
    let b = make(&mut s, "B", 20.);
    let path = crate::scratch::path("weld-listed.3mf");
    let report = s.export_visible(ExportFormat::ThreeMf, &path, Quality::Standard, Some(&[a]), false).unwrap();
    assert_eq!(report.bodies.iter().map(|b| b.id).collect::<Vec<_>>(), [BodyId::Node(a)]);
    let objects = threemf(&path);
    assert_eq!(objects.len(), 1);
    closed(&objects[0], "A alone");
    assert_eq!(bounds(&objects[0].points), [-2., -3., 0., 2., 3., 3.]);
    assert!(s.result_bodies().iter().all(|b| b.visible), "the other body is shown again");
    s.appearance(BodyId::Node(b), Some(false), None).unwrap();
    let path = crate::scratch::path("weld-visible.obj");
    let report = s.export_visible(ExportFormat::Obj, &path, Quality::Standard, None, true).unwrap();
    assert_eq!(report.skipped_hidden, [BodyId::Node(b)]);
    let objects = obj(&path);
    assert_eq!(objects.len(), 1);
    closed(&objects[0], "the shown body");
    assert_eq!(bounds(&objects[0].points), [-2., -3., 0., 2., 3., 3.]);
}

/// STL holds no shared points: it is written as the app writes it, every triangle with its own three corners.
#[test]
fn stl_is_left_as_the_app_writes_it() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 10., 10., 10.);
    let (path, report) = export(&mut s, ExportFormat::Stl, "weld-cube.stl");
    assert_eq!(report.triangles, Some(12));
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 84 + 50 * 12);
}

/// A mesh body (a 3MF of a tetrahedron, every corner once per face, one face of its own colour) is written from its
/// display mesh, laid as the app lays it and closed. (QymCAD 0.2 writes such a part in its own colour alone: the
/// app's file holds no triangle colour for it, and the server's check holds it to the app's file.)
#[test]
fn a_mesh_body_is_written_joined() {
    let dir = crate::scratch::path("weld-coloured");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("3D")).unwrap();
    std::fs::create_dir_all(dir.join("_rels")).unwrap();
    let p = [[0., 0., 0.], [10., 0., 0.], [0., 10., 0.], [0., 0., 10.]];
    let mut vertices = String::new();
    let mut triangles = String::new();
    for (k, face) in [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]].iter().enumerate() {
        for i in face {
            vertices += &format!("<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>\n", p[*i][0], p[*i][1], p[*i][2]);
        }
        let paint = if k == 3 { " pid=\"1\" p1=\"1\"" } else { "" };
        triangles += &format!("<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"{paint}/>\n", 3 * k, 3 * k + 1, 3 * k + 2);
    }
    let source_model = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n\
         <resources><basematerials id=\"1\"><base name=\"g\" displaycolor=\"#30A050\"/><base name=\"r\" displaycolor=\"#D02020\"/></basematerials>\n\
         <object id=\"2\" type=\"model\" pid=\"1\" pindex=\"0\"><mesh><vertices>\n{vertices}</vertices><triangles>\n{triangles}</triangles></mesh></object>\n\
         </resources><build><item objectid=\"2\"/></build></model>\n"
    );
    std::fs::write(dir.join("3D/3dmodel.model"), source_model).unwrap();
    std::fs::write(
        dir.join("_rels/.rels"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("[Content_Types].xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>\n",
    )
    .unwrap();
    let source = dir.join("tetra.3mf");
    let zipped = std::process::Command::new("/usr/bin/zip")
        .current_dir(&dir)
        .args(["-q", "-X", "tetra.3mf", "[Content_Types].xml", "_rels/.rels", "3D/3dmodel.model"])
        .status()
        .unwrap();
    assert!(zipped.success());
    let mut s = Session::new_part().unwrap();
    s.import_mesh(&source, None, None, 1.0, None).unwrap();
    let path = dir.join("out.3mf");
    let report = s.export_visible(ExportFormat::ThreeMf, &path, Quality::Standard, None, false).unwrap();
    assert_eq!(report.triangles, Some(4));
    let model = model(&path);
    let objects = threemf(&path);
    assert_eq!(objects.len(), 1, "{model}");
    assert_eq!((objects[0].points.len(), objects[0].tris.len()), (4, 4), "{model}");
    closed(&objects[0], "the tetrahedron");
    assert!(!model.contains(" p1="), "{model}");
}
