//! Second review, round B (`docs/port-0.2/REVIEW2-FIXES-B.md`) and the tails of stage 7: modelling in a placed Part
//! (B5), a joint's pose in mode align and a rigid joint (B6), history_rollback with one marker per Part (B6), a
//! released drive keeping the pose as the app's joint card does (B7) and part_place of a constrained Part (B8).

use super::golden_stage4a_body::{n, rect, refused, revolve, xy};
use super::golden_stage7_hinge::{door, extrude_named};
use qymcad_engine::*;
use serde_json::{json, Value};

fn boxes_close(got: [f64; 6], want: [f64; 6], tol: f64) {
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < tol, "{got:?} != {want:?}");
    }
}

fn world_box(s: &Session, name: &str) -> [f64; 6] {
    s.info().bodies.iter().find(|b| b.name == name).unwrap_or_else(|| panic!("no body {name}")).bbox_world
}

/// The active Part placed by R_x(90°) then (100, 50, 30): local (x, y, z) stands at world (x + 100, 50 - z, 30 + y).
fn placed_part(s: &mut Session) {
    let part = s.info().active_component.unwrap();
    s.part_place(&PartRef::Id(part), [100., 50., 30.], Some(&PartRotation { axis: [1., 0., 0.], angle_deg: 90. })).unwrap();
    let record = s.info().components.into_iter().find(|c| c.id == part).unwrap();
    boxes_close(record.world_transform[..6].try_into().unwrap(), [1., 0., 0., 100., 0., 0.], 1e-12);
    boxes_close(record.world_transform[6..].try_into().unwrap(), [-1., 50., 0., 1., 0., 30.], 1e-12);
}

/// A local box of the placed Part as the world sees it (the analytic image of its eight corners).
fn placed_box(l: [f64; 6]) -> [f64; 6] {
    [l[0] + 100., 50. - l[5], 30. + l[1], l[3] + 100., 50. - l[2], 30. + l[4]]
}

/// B5: in a moved and turned Part, `revolve` about "Y" and `circular_array` about "Z" take the Part's own axes (as the
/// app does: the sketch and the array stand in the Part): the local box is the one of an unplaced Part, the world box
/// its analytic image.
#[test]
fn b5_revolve_and_circular_array_in_a_placed_part_use_the_parts_axes() {
    let mut s = Session::new_part().unwrap();
    placed_part(&mut s);
    // a 10 × 5 profile at x 10..20, y 0..5 turned a full turn about the Part's Y: x, z -20..20
    let sk = rect(&mut s, &xy(), 15., 2.5, 10., 5.);
    s.revolve(&revolve(sk, AxisRef::World(Axis::Y), Direction::Normal, Op::NewBody, 360.)).unwrap();
    let ring = s.result_bodies()[0].clone();
    let local = [-20., 0., -20., 20., 5., 20.];
    boxes_close(ring.bbox_local, local, 1e-6);
    // QymCAD boxes a placed body by its display mesh (`BodyDerived::world_box`): the ring's chords stay within 0.05 mm
    boxes_close(ring.bbox_world, placed_box(local), 0.05);

    let mut s = Session::new_part().unwrap();
    placed_part(&mut s);
    // a 10 mm block at x 20..30 repeated 4 times about the Part's Z: x, y -30..30
    let sk = rect(&mut s, &xy(), 25., 0., 10., 10.);
    extrude_named(&mut s, sk, 10., "boss");
    s.circular_array(None, &n(4.), &n(360.), Some(&AxisRef::World(Axis::Z)), None).unwrap();
    let rows = s.result_bodies();
    assert_eq!(rows.len(), 1, "{rows:?}");
    let local = [-30., -30., 0., 30., 30., 10.];
    boxes_close(rows[0].bbox_local, local, 1e-6);
    boxes_close(rows[0].bbox_world, placed_box(local), 1e-6);
}

/// Part "base" (100 × 100 × bh block at the origin, bh = 50) and Part "cap" (a 20 × 40 × 10 block "cap-body") moved
/// away and turned 30° about Z.
fn base_and_cap(s: &mut Session) -> (Id, Id) {
    let base = s.info().active_component.unwrap();
    s.rename(RenameTarget::Part(base), "base").unwrap();
    s.param_set("bh", &n(50.)).unwrap();
    let sk = rect(s, &xy(), 0., 0., 100., 100.);
    let block =
        s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":"bh","op":"new_body","name":"base-body"})).unwrap()).unwrap().0;
    s.part_new("cap").unwrap();
    let sk = rect(s, &xy(), 0., 0., 20., 40.);
    let cap = extrude_named(s, sk, 10., "cap-body");
    s.part_place(&PartRef::Name("cap".into()), [300., 200., 80.], Some(&PartRotation { axis: [0., 0., 1.], angle_deg: 30. })).unwrap();
    (block, cap)
}

fn faces(base: Id, cap: Id, kind: AssemblyJointKind, mode: JointMode) -> JointCreate {
    JointCreate {
        name: None,
        kind,
        a: JointAnchor::face(BodyId::Node(base), Sel::Facing { dir: [0., 0., 1.], tol_deg: 1. }),
        b: JointAnchor::face(BodyId::Node(cap), Sel::Facing { dir: [0., 0., -1.], tol_deg: 1. }),
        mode,
        axis: None,
        offset: None,
        angle: None,
        limits: None,
    }
}

/// B6 and B8: a rigid joint in mode align puts the cap's bottom face on the base's top face, face to face, centre on
/// centre: the cap's world box is the analytic one. The rigid joint has no slot to drive, holds the cap where the base
/// takes it on a parameter edit, refuses a part_place of the cap (kept from 0.1.1: the solve would put it back) with
/// the document and its history as they were, and survives save and open.
#[test]
fn b6_a_rigid_joint_in_mode_align_seats_the_cap_on_the_base_and_follows_it() {
    let mut s = Session::new_part().unwrap();
    let (base, cap) = base_and_cap(&mut s);
    let made = s.joint_create(&faces(base, cap, AssemblyJointKind::Rigid, JointMode::Align)).unwrap();
    assert_eq!((made["joint"]["name"].clone(), made["joint"]["kind"].clone()), (json!("Rigid 1"), json!("rigid")), "{made}");
    let info = s.assembly_info();
    assert_eq!((info["joints"][0]["state"].clone(), info["healthy"].clone()), (json!("holds"), json!(true)), "{info}");
    let seated = |top: f64| [-10., -20., top, 10., 20., top + 10.];
    let got = world_box(&s, "cap-body");
    // the turn about the face normal the frames leave: the 20 × 40 footprint stands along x or along y
    let want = if (got[3] - got[0] - 20.).abs() < 1e-6 { seated(50.) } else { [-20., -10., 50., 20., 10., 60.] };
    boxes_close(got, want, 1e-6);
    let j = JointRef::Name("Rigid 1".into());
    refused(&mut s, "no editable offset slot", |s| s.joint_set(&j, Some(&n(5.)), None));
    s.redo().unwrap();
    refused(&mut s, "part_place requires a free, ungrounded part; part", |s| s.part_place(&PartRef::Name("cap".into()), [0.; 3], None));
    s.redo().unwrap();
    // the base grows 20 mm: the cap rides on its top face
    s.param_set("bh", &n(70.)).unwrap();
    let up = [0, 1, 2, 3, 4, 5].map(|i| want[i] + if i % 3 == 2 { 20. } else { 0. });
    boxes_close(world_box(&s, "cap-body"), up, 1e-6);
    let path = crate::scratch::path("review2-b6-rigid.qcad");
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    let (mut opened, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    assert_eq!(opened.assembly_info()["joints"], s.assembly_info()["joints"]);
    boxes_close(world_box(&opened, "cap-body"), up, 1e-6);
    opened.param_set("bh", &n(50.)).unwrap();
    boxes_close(world_box(&opened, "cap-body"), want, 1e-6);
    let _ = std::fs::remove_file(path);
}

fn marker(s: &Session) -> (String, Option<String>, usize) {
    let info = s.rollback_info().unwrap();
    (info.position.to_owned(), info.after.map(|a| a.name), info.active_nodes)
}

fn names(s: &Session) -> Vec<String> {
    let mut names: Vec<String> = s.info().bodies.into_iter().map(|b| b.name).collect();
    names.sort();
    names
}

/// B6: each Part keeps its own rollback marker. Part "one" (blocks a1, a2) and Part "two" (blocks b1, b2): two rolled
/// after b1 and one rolled to its start stand apart, each read back on its own Part; a marker after a node of the other
/// Part is refused with the document and its history as they were; undo takes back one marker at a time.
#[test]
fn b6_two_parts_keep_their_own_rollback_markers() {
    let mut s = Session::new_part().unwrap();
    let one = s.info().active_component.unwrap();
    s.rename(RenameTarget::Part(one), "one").unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 10., 10.);
    let a1 = extrude_named(&mut s, sk, 10., "a1");
    let sk = rect(&mut s, &xy(), 30., 0., 10., 10.);
    extrude_named(&mut s, sk, 10., "a2");
    let two = s.part_new("two").unwrap()["part"]["id"].as_u64().unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 4., 4.);
    let b1 = extrude_named(&mut s, sk, 4., "b1");
    let sk = rect(&mut s, &xy(), 20., 0., 4., 4.);
    extrude_named(&mut s, sk, 4., "b2");
    let all = names(&s);
    assert_eq!(all, ["a1", "a2", "b1", "b2"]);
    // two: after b1
    let rolled = s.history_rollback(Some(b1), None).unwrap();
    assert_eq!((rolled.marker.part.id, rolled.changed), (two, true));
    assert_eq!(marker(&s), ("after".into(), Some("b1".into()), 3), "two's sketches stay built");
    assert_eq!(names(&s), ["a1", "a2", "b1"]);
    refused(&mut s, "belongs to Part one", |s| s.history_rollback(Some(a1), None));
    s.redo().unwrap();
    // one: to its start; two keeps its marker
    s.part_select(&PartRef::Id(one)).unwrap();
    assert_eq!(marker(&s), ("end".into(), None, 4), "one's marker was never moved");
    let rolled = s.history_rollback(None, Some("start")).unwrap();
    assert_eq!((rolled.marker.part.id, rolled.marker.position), (one, "start"));
    assert_eq!(names(&s), ["b1"]);
    s.part_select(&PartRef::Id(two)).unwrap();
    assert_eq!(marker(&s), ("after".into(), Some("b1".into()), 3), "one's rollback left two's marker");
    // two to its end: one stays at its start
    s.history_rollback(None, Some("end")).unwrap();
    assert_eq!(names(&s), ["b1", "b2"]);
    s.part_select(&PartRef::Id(one)).unwrap();
    assert_eq!(marker(&s).0, "start");
    // undo takes the markers back one at a time, each in its own Part
    s.undo().unwrap();
    assert_eq!(names(&s), ["b1"]);
    s.undo().unwrap();
    assert_eq!(names(&s), ["a1", "a2", "b1"]);
    s.undo().unwrap();
    assert_eq!(names(&s), all);
}

/// The hinge of `door` with the two ends given: a revolute on the z edges, as built, driven to -90°.
fn hinge(s: &mut Session, a: Id, b: Id) -> Value {
    let edge = |s: &mut Session, body: Id, x: f64, y: f64| {
        let topo = s.topology(Some(BodyId::Node(body)), false).unwrap();
        topo.edges.iter().find(|e| (e.mid[0] - x).abs() < 1e-6 && (e.mid[1] - y).abs() < 1e-6).map(|e| e.id).expect("edge")
    };
    let side = s.info().bodies.iter().find(|row| row.name == "side").unwrap().id;
    let leaf = s.info().bodies.iter().find(|row| row.name == "leaf").unwrap().id;
    let (es, el) = (edge(s, side, 10., -200.), edge(s, leaf, -200., 9.));
    let anchor = |body: Id| JointAnchor::edge(BodyId::Node(body), Sel::Ids(vec![if body == side { es } else { el }]));
    s.joint_create(&JointCreate {
        name: None,
        kind: AssemblyJointKind::Revolute,
        a: anchor(a),
        b: anchor(b),
        mode: JointMode::AsBuilt,
        axis: None,
        offset: None,
        angle: Some(n(-90.)),
        limits: None,
    })
    .unwrap()
}

/// B7: releasing a drive keeps every Part where the solve left it, as the app's joint card does (`ClearValue` and
/// `stay_where_solved` in one step, `qymcad-assembly/src/joint_card.rs:46-66`). The free Part is the joint's first end
/// here (the carcass grounded beforehand is the second): the door must not go back to where it was placed. Saved,
/// opened and rebuilt, the door stands where the release left it; undo puts the drive back.
#[test]
fn b7_a_release_keeps_every_part_where_the_solve_left_it_and_the_file_holds_that_pose() {
    for door_first in [false, true] {
        eprintln!("the door is the joint's first end: {door_first}");
        let mut s = Session::new_part().unwrap();
        let (side, leaf) = door(&mut s);
        let placed = world_box(&s, "leaf");
        s.ground(&PartRef::Name("carcass".into()), true).unwrap();
        let (a, b) = if door_first { (leaf, side) } else { (side, leaf) };
        hinge(&mut s, a, b);
        let driven = world_box(&s, "leaf");
        assert!(driven.iter().zip(placed).any(|(d, p)| (d - p).abs() > 1.), "the drive turned the door: {driven:?}");
        let j = JointRef::Name("Revolute 1".into());
        let released = s.joint_set_slot(&j, JointSlot::Angle, None, true).unwrap();
        assert_eq!((released["state"].clone(), released["changed"].clone()), (json!("free"), json!(true)), "{released}");
        boxes_close(world_box(&s, "leaf"), driven, 1e-6);
        let path = crate::scratch::path(&format!("review2-b7-release-{door_first}.qcad"));
        s.save_with_overwrite(Some(&path), false, true).unwrap();
        let (opened, rebuild) = Session::open(&path).unwrap();
        assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
        boxes_close(world_box(&opened, "leaf"), driven, 1e-6);
        assert_eq!(opened.assembly_info()["joints"][0]["drive"], json!([null, null, null]));
        let _ = std::fs::remove_file(path);
        s.undo().unwrap();
        assert_eq!(s.assembly_info()["joints"][0]["drive"][0], json!(-90.0));
        boxes_close(world_box(&s, "leaf"), driven, 1e-6);
    }
}

/// B4 (R2-15, not reproduced): `render` says a sheet seen from behind is not drawn. A frustum sheet (circles R10 at z = 0
/// and R5 at z = 12, a surface loft) from the top and from the bottom: from the side its faces turn away from, QymCAD's
/// renderer culls the fill (`qymcad-raster/src/prepare.rs:192`). Edges have a pass of their own (`prepare.rs:283`), but
/// QymCAD lists only the seam of this sheet (drawn as no edge), not its rims, so from behind not one pixel of it is
/// drawn. Should QymCAD list the rims, this fails and the description must say the outline shows.
#[test]
fn b4_a_sheet_seen_from_behind_is_not_drawn() {
    use qymcad_raster::Picture;
    let mut s = Session::new_part().unwrap();
    let low = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(low, &n(0.), &n(0.), &n(20.), false).unwrap();
    let plane = s.plane_offset_tilt(&xy(), &n(12.), &n(0.), &n(0.), &n(0.), None).unwrap().0;
    let high = s.sketch_create(&PlaneRef::Plane(plane), None).unwrap();
    s.sketch_circle(high, &n(0.), &n(0.), &n(10.), false).unwrap();
    let sections = vec![LoftSection { sketch: low, profile: None }, LoftSection { sketch: high, profile: None }];
    s.loft(&Loft { sections, ruled: false, op: Op::NewBody, target: None, surface: true, name: None }).unwrap();
    assert!(s.result_bodies()[0].sheet);
    let [r, g, b] = render_background();
    let drawn = |view: View| {
        let picture = Picture::from_png(&s.render_visible(view, 160, 160, None, false).unwrap().png).unwrap();
        picture.pixels().iter().filter(|p| (p.r, p.g, p.b) != (r, g, b)).count()
    };
    let (top, bottom) = (drawn(View::Top), drawn(View::Bottom));
    // the annulus between R5 and R10 seen from the front covers thousands of pixels; from behind nothing is drawn
    assert!(top.max(bottom) > 1000 && top.min(bottom) == 0, "top {top}, bottom {bottom}");
}
