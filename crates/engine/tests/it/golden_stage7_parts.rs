//! Stage 7, Parts on QymCAD 0.2: part_new, part_select, part_place, ground, part_instance, part_copy and part_delete
//! read back from the session, refused without a trace, undone, and saved and opened; doc_info, export, render,
//! appearance and history_rollback with several Parts.

use super::golden_stage4a_body::{close, n, rect, refused, snap, xy};
use super::golden_stage7_hinge::{door, extrude_named};
use qymcad_engine::*;
use serde_json::json;

fn part(s: &Session, name: &str) -> ComponentInfo {
    s.info().components.into_iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no part {name}"))
}

fn body(s: &Session, name: &str) -> BodyInfo {
    s.info().bodies.into_iter().find(|b| b.name == name).unwrap_or_else(|| panic!("no body {name}"))
}

fn boxes_close(got: [f64; 6], want: [f64; 6]) {
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 1e-6, "{got:?} != {want:?}");
    }
}

/// Part "knob" (the first Part, renamed) with a kw × 30 × 20 block "knob-body", kw = 40.
fn knob(s: &mut Session) -> Id {
    let id = s.info().active_component.unwrap();
    s.rename(RenameTarget::Part(id), "knob").unwrap();
    s.param_set("kw", &n(40.)).unwrap();
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":0,"cy":0,"w":"kw","h":30})).unwrap()).unwrap();
    extrude_named(s, sk, 20., "knob-body");
    id
}

/// part_new makes and enters a root-child Part; part_select moves between Parts and the root without an undo step;
/// part_place and ground read back; a duplicate name, a placement of the root, of a grounded Part and a NaN are
/// refused; undo returns the Part worked in before.
#[test]
fn parts_are_made_entered_placed_and_grounded() {
    let mut s = Session::new_part().unwrap();
    let first = s.info().active_component.unwrap();
    let made = s.part_new("drawer").unwrap();
    let drawer = made["part"]["id"].as_u64().unwrap();
    let info = s.info();
    assert_eq!((info.active_component, info.components.len()), (Some(drawer), 3));
    let record = part(&s, "drawer");
    assert_eq!((record.parent, record.kind, record.grounded), (Some(info.components[0].id), "part", false));
    let sk = rect(&mut s, &xy(), 0., 0., 10., 20.);
    let bin = extrude_named(&mut s, sk, 4., "bin");
    assert_eq!(body(&s, "bin").owner_part, Some(drawer), "modelling lands in the Part entered");
    // selection: no undo step, the root has no active Part
    let selected = s.part_select(&PartRef::Root { root: true }).unwrap();
    assert_eq!((selected["changed"].clone(), selected["active_component"].clone()), (json!(true), json!(null)));
    assert_eq!(s.part_select(&PartRef::Root { root: true }).unwrap()["changed"], false);
    s.part_select(&PartRef::Id(first)).unwrap();
    assert_eq!(s.info().active_component, Some(first));
    // placement in the parent, read back as local and world transform and as the body's world box
    let placed =
        s.part_place(&PartRef::Name("drawer".into()), [5., 0., 10.], Some(&PartRotation { axis: [0., 0., 1.], angle_deg: 90. })).unwrap();
    assert_eq!(placed["changed"], true);
    let record = part(&s, "drawer");
    let want = [0., -1., 0., 5., 1., 0., 0., 0., 0., 0., 1., 10.];
    for (g, w) in record.world_transform.iter().zip(want).chain(record.local_transform.iter().zip(want)) {
        close(*g, w, 1e-9);
    }
    let bin_info = body(&s, "bin");
    boxes_close(bin_info.bbox_local, [-5., -10., 0., 5., 10., 4.]);
    boxes_close(bin_info.bbox_world, [-5., -5., 10., 15., 5., 14.]);
    let before = snap(&s);
    assert_eq!(
        s.part_place(&PartRef::Name("drawer".into()), [5., 0., 10.], Some(&PartRotation { axis: [0., 0., 1.], angle_deg: 90. })).unwrap()
            ["changed"],
        false
    );
    assert_eq!(snap(&s), before, "the same placement is no step");
    s.ground(&PartRef::Id(drawer), true).unwrap();
    assert!(part(&s, "drawer").grounded);
    refused(&mut s, "part_place requires a free, ungrounded part", |s| s.part_place(&PartRef::Id(drawer), [0.; 3], None));
    s.redo().unwrap();
    refused(&mut s, "drawer", |s| s.part_new("drawer"));
    s.redo().unwrap();
    refused(&mut s, "the root assembly is not a Part", |s| s.part_place(&PartRef::Root { root: true }, [0.; 3], None));
    s.redo().unwrap();
    s.ground(&PartRef::Id(drawer), false).unwrap();
    refused(&mut s, "finite", |s| s.part_place(&PartRef::Id(drawer), [f64::NAN, 0., 0.], None));
    s.redo().unwrap();
    // undo: ground, ground, place, the body, the rectangle, the sketch, part_new; the first Part is worked in again
    for _ in 0..7 {
        s.undo().unwrap();
    }
    let info = s.info();
    assert_eq!((info.components.len(), info.active_component, info.bodies.len()), (2, Some(first), 0));
    let _ = bin;
}

/// A clone follows its source and stands beside it; a copy is a Part of its own that a parameter still drives but a
/// dimension of the source does not; the source of a clone cannot be deleted; deleting a jointed Part takes its joint.
#[test]
fn clones_follow_copies_stand_alone_and_delete_takes_the_joints() {
    let mut s = Session::new_part().unwrap();
    let source = knob(&mut s);
    let clone = s.part_instance(&PartRef::Name("knob".into()), "knob2", None, None).unwrap();
    let clone_id = clone["part"]["id"].as_u64().unwrap();
    assert_eq!(clone["part"]["instance_of"], json!(source));
    let info = s.info();
    let (src, cl) = (part(&s, "knob"), part(&s, "knob2"));
    assert_eq!((cl.instance_of, src.instances.clone()), (Some(source), vec![clone_id]));
    let clone_body = info.bodies.iter().find(|b| b.owner_part == Some(clone_id)).unwrap();
    assert!(clone_body.bbox_world[0] >= 20. - 1e-6, "the clone stands beside its source, clear of it: {:?}", clone_body.bbox_world);
    let copy = s.part_copy(&PartRef::Name("knob".into()), "knob-copy", Some([0., 100., 0.]), None).unwrap();
    let copy_id = copy["part"]["id"].as_u64().unwrap();
    assert_eq!(copy["copied_from"], json!(source));
    assert_eq!(copy["body_map"].as_array().unwrap().len(), 1, "{copy}");
    boxes_close(s.info().bodies.iter().find(|b| b.owner_part == Some(copy_id)).unwrap().bbox_world, [-20., 85., 0., 20., 115., 20.]);
    let volumes = |s: &Session| {
        [source, clone_id, copy_id].map(|p| s.info().bodies.iter().find(|b| b.owner_part == Some(p)).unwrap().volume.unwrap())
    };
    s.param_set("kw", &n(50.)).unwrap();
    assert_eq!(volumes(&s).map(|v| v.round()), [30000.; 3], "a parameter drives all three");
    let feature = s.info().timeline.iter().find(|node| node.name == "knob-body").unwrap().id;
    s.dimension_set(&DimensionTarget::Feature { feature, key: "height".into() }, Some(&n(10.)), None).unwrap();
    assert_eq!(volumes(&s).map(|v| v.round()), [15000., 15000., 30000.], "the clone follows the source, the copy does not");
    refused(&mut s, "F-154", |s| s.part_delete(&PartRef::Id(source)));
    s.redo().unwrap();
    let gone = s.part_delete(&PartRef::Id(clone_id)).unwrap();
    assert_eq!(gone["removed"]["part"], json!(clone_id));
    assert!(part(&s, "knob").instances.is_empty());
    s.undo().unwrap();
    assert_eq!(part(&s, "knob").instances, vec![clone_id]);

    // a jointed door: its delete takes the hinge and both connectors with it
    let mut s = Session::new_part().unwrap();
    let (side, leaf) = door(&mut s);
    let edge = |s: &mut Session, body: Id, x: f64, y: f64| {
        s.topology(Some(BodyId::Node(body)), false)
            .unwrap()
            .edges
            .iter()
            .find(|e| (e.mid[0] - x).abs() < 1e-6 && (e.mid[1] - y).abs() < 1e-6)
            .unwrap()
            .id
    };
    let (ea, eb) = (edge(&mut s, side, 10., -200.), edge(&mut s, leaf, -200., 9.));
    s.joint_create(&JointCreate {
        name: None,
        kind: AssemblyJointKind::Revolute,
        a: JointAnchor::edge(BodyId::Node(side), Sel::Ids(vec![ea])),
        b: JointAnchor::edge(BodyId::Node(leaf), Sel::Ids(vec![eb])),
        mode: JointMode::AsBuilt,
        axis: None,
        offset: None,
        angle: None,
        limits: None,
    })
    .unwrap();
    let door_id = part(&s, "door").id;
    let gone = s.part_delete(&PartRef::Name("door".into())).unwrap();
    assert_eq!((gone["removed"]["part"].clone(), gone["removed"]["joints"].as_array().unwrap().len()), (json!(door_id), 1), "{gone}");
    let info = s.assembly_info();
    assert_eq!((info["joints"].clone(), info["connectors"].clone()), (json!([]), json!([])), "{info}");
    refused(&mut s, "the root assembly cannot be deleted", |s| s.part_delete(&PartRef::Root { root: true }));
    s.redo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.assembly_info()["joints"][0]["name"], "Revolute 1");
}

/// The 32-byte header and triangle count, then 50 bytes per triangle, of a binary STL: the box of its vertices.
fn stl_box(path: &std::path::Path) -> [f64; 6] {
    let bytes = std::fs::read(path).unwrap();
    let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
    let mut out = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
    for t in 0..count {
        for v in 0..3 {
            for (i, at) in (0..3).map(|i| (i, 84 + t * 50 + 12 + v * 12 + i * 4)) {
                let x = f64::from(f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()));
                out[i] = out[i].min(x);
                out[i + 3] = out[i + 3].max(x);
            }
        }
    }
    out
}

/// Two placed Parts: doc_info reports each body's local and world box; an export applies the placement once (the STL
/// box is the union of the world boxes); a render draws both; the colour is set on each Part apart; a history rollback
/// in one Part leaves the other Part's bodies.
#[test]
fn two_placed_parts_export_render_colour_and_roll_back_apart() {
    let mut s = Session::new_part().unwrap();
    let first = s.info().active_component.unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 10., 10.);
    extrude_named(&mut s, sk, 10., "a");
    s.part_new("other").unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 4., 4.);
    let b = extrude_named(&mut s, sk, 4., "b");
    s.part_place(&PartRef::Name("other".into()), [30., 0., 50.], None).unwrap();
    boxes_close(body(&s, "b").bbox_local, [-2., -2., 0., 2., 2., 4.]);
    boxes_close(body(&s, "b").bbox_world, [28., -2., 50., 32., 2., 54.]);
    assert_eq!(body(&s, "b").world_transform, [1., 0., 0., 30., 0., 1., 0., 0., 0., 0., 1., 50.]);
    let path = crate::scratch::path("stage7-two-parts.stl");
    let report = s.export_bodies(ExportFormat::Stl, &path, Quality::Standard, None, false).unwrap();
    assert_eq!(report.bodies.len(), 2);
    boxes_close(stl_box(&path), [-5., -5., 0., 32., 5., 54.]);
    let _ = std::fs::remove_file(path);
    let picture = s.render_visible(View::Iso, 128, 128, None, false).unwrap();
    assert_eq!(picture.bodies.len(), 2);
    let red = s.appearance(BodyId::Node(b), None, Some(Some([200, 30, 30]))).unwrap();
    assert_eq!((red.color_rgb, red.color_source), ([200, 30, 30], "manual"));
    let (a, b_info) = (body(&s, "a"), body(&s, "b"));
    assert_eq!((b_info.color_rgb, b_info.color_source), ([200, 30, 30], "manual"));
    assert_eq!(a.color_source, "palette", "the colour is the other Part's alone");
    assert_ne!(a.color_rgb, b_info.color_rgb);
    // rollback in "other": its body goes, "a" stays; the marker names the Part it belongs to
    let rolled = s.history_rollback(None, Some("start")).unwrap();
    assert_eq!(rolled.marker.part.id, part(&s, "other").id);
    let names: Vec<_> = s.info().bodies.into_iter().map(|b| b.name).collect();
    assert_eq!(names, ["a"]);
    s.part_select(&PartRef::Id(first)).unwrap();
    assert_eq!(s.info().bodies.len(), 1, "a marker is per Part: moving to the first Part does not roll it forward");
    s.undo().unwrap();
    assert_eq!(s.info().bodies.len(), 2);
}

/// Placed, grounded, cloned and copied Parts survive save and open, and a parameter edit after open rebuilds both
/// documents alike.
#[test]
fn parts_survive_save_and_open_and_follow_a_parameter() {
    let mut s = Session::new_part().unwrap();
    knob(&mut s);
    s.part_instance(&PartRef::Name("knob".into()), "knob2", Some([0., 60., 0.]), None).unwrap();
    s.part_copy(&PartRef::Name("knob".into()), "knob-copy", Some([0., -60., 0.]), None).unwrap();
    s.ground(&PartRef::Name("knob".into()), true).unwrap();
    let path = crate::scratch::path("stage7-parts.qcad");
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    let (mut opened, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    let same = |a: &Session, b: &Session| {
        let (x, y) = (a.info(), b.info());
        assert_eq!(format!("{:?}", x.components), format!("{:?}", y.components));
        for (p, q) in x.bodies.iter().zip(&y.bodies) {
            assert_eq!((&p.name, p.owner_part), (&q.name, q.owner_part));
            boxes_close(p.bbox_world, q.bbox_world);
        }
    };
    same(&s, &opened);
    assert!(part(&opened, "knob").grounded);
    for session in [&mut s, &mut opened] {
        session.param_set("kw", &n(60.)).unwrap();
    }
    same(&s, &opened);
    boxes_close(body(&opened, "knob-body").bbox_world, [-30., -15., 0., 30., 15., 20.]);
    let _ = std::fs::remove_file(path);
}
