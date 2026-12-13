//! Stage 7, joints on QymCAD 0.2: a door on a hinge turns by the analytic rotation about the axis the joint reports, a
//! drawer on a slider travels along its reported axis, a number past a limit is refused while a formula is held at
//! it, a release keeps the reached pose, every refusal leaves the document and its history as they were, undo takes a
//! step back, and a saved mechanism opens, holds and follows a parameter edit.

use super::golden_stage4a_body::{close, n, rect, refused, snap, xy};
use qymcad_engine::*;
use serde_json::{json, Value};

pub(super) fn extrude_named(s: &mut Session, sk: Id, height: f64, name: &str) -> Id {
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":height,"op":"new_body","name":name})).unwrap()).unwrap().0
}

fn z_edge(s: &mut Session, body: Id, x: f64, y: f64) -> TopoId {
    let topo = s.topology(Some(BodyId::Node(body)), false).unwrap();
    topo.edges.iter().find(|e| (e.mid[0] - x).abs() < 1e-6 && (e.mid[1] - y).abs() < 1e-6).map(|e| e.id).expect("edge")
}

/// Part "carcass" with a 20×400×700 side at the origin; Part "door" with a 400×18×700 leaf placed so that its edge
/// (-200, 9) stands on the side's edge (10, -200): the hinge line x = 10, y = -200, along z.
pub(super) fn door(s: &mut Session) -> (Id, Id) {
    let carcass = s.info().active_component.unwrap();
    s.rename(RenameTarget::Part(carcass), "carcass").unwrap();
    let sk = rect(s, &xy(), 0., 0., 20., 400.);
    let side = extrude_named(s, sk, 700., "side");
    s.part_new("door").unwrap();
    let sk = rect(s, &xy(), 0., 0., 400., 18.);
    let leaf = extrude_named(s, sk, 700., "leaf");
    s.part_place(&PartRef::Name("door".into()), [210., -209., 0.], None).unwrap();
    (side, leaf)
}

fn hinge(side: Id, leaf: Id, ea: TopoId, eb: TopoId, angle: Num) -> JointCreate {
    JointCreate {
        name: None,
        kind: AssemblyJointKind::Revolute,
        a: JointAnchor::edge(BodyId::Node(side), Sel::Ids(vec![ea])),
        b: JointAnchor::edge(BodyId::Node(leaf), Sel::Ids(vec![eb])),
        mode: JointMode::AsBuilt,
        axis: None,
        offset: None,
        angle: Some(angle),
        limits: Some(JointLimits { min: Some(n(-110.)), max: Some(n(0.)) }),
    }
}

fn hung(s: &mut Session) -> (Id, Id) {
    let (side, leaf) = door(s);
    let (ea, eb) = (z_edge(s, side, 10., -200.), z_edge(s, leaf, -200., 9.));
    s.joint_create(&hinge(side, leaf, ea, eb, n(-90.))).unwrap();
    (side, leaf)
}

fn world_box(s: &Session, name: &str) -> [f64; 6] {
    s.info().bodies.iter().find(|b| b.name == name).unwrap().bbox_world
}

fn boxes_close(got: [f64; 6], want: [f64; 6], tol: f64) {
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < tol, "{got:?} != {want:?}");
    }
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

/// The world box of the placed leaf ([10, 410] × [-218, -200] × [0, 700]) turned by `deg` about `axis` through the
/// hinge line (Rodrigues' formula on its eight corners): the analytic pose the joint must reach.
fn turned_leaf(axis: [f64; 3], deg: f64) -> [f64; 6] {
    let (sin, cos) = deg.to_radians().sin_cos();
    let mut out = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
    for x in [10., 410.] {
        for y in [-218., -200.] {
            for z in [0., 700.] {
                let v = [x - 10., y + 200., z];
                let dot = axis[0] * v[0] + axis[1] * v[1] + axis[2] * v[2];
                let cross = [axis[1] * v[2] - axis[2] * v[1], axis[2] * v[0] - axis[0] * v[2], axis[0] * v[1] - axis[1] * v[0]];
                let p = [0, 1, 2].map(|i| v[i] * cos + cross[i] * sin + axis[i] * dot * (1. - cos));
                let p = [p[0] + 10., p[1] - 200., p[2]];
                for i in 0..3 {
                    out[i] = out[i].min(p[i]);
                    out[i + 3] = out[i + 3].max(p[i]);
                }
            }
        }
    }
    out
}

fn reported_axis(s: &Session) -> [f64; 3] {
    let axis = &s.assembly_info()["joints"][0]["signed_world_axis"];
    [f(&axis[0]), f(&axis[1]), f(&axis[2])]
}

/// The leaf stands at the analytic rotation by the read angle about the reported axis, at -90, -45 and -20 degrees;
/// the app named the joint and grounded the carcass; undo takes the joint back and the door returns to its placement.
#[test]
fn a_door_on_a_hinge_turns_by_the_analytic_rotation_about_its_reported_axis() {
    let mut s = Session::new_part().unwrap();
    let (side, leaf) = door(&mut s);
    let placed = world_box(&s, "leaf");
    boxes_close(placed, [10., -218., 0., 410., -200., 700.], 1e-6);
    let (ea, eb) = (z_edge(&mut s, side, 10., -200.), z_edge(&mut s, leaf, -200., 9.));
    let made = s.joint_create(&hinge(side, leaf, ea, eb, n(-90.))).unwrap();
    assert_eq!((made["joint"]["name"].clone(), made["joint"]["kind"].clone()), (json!("Revolute 1"), json!("revolute")));
    let info = s.assembly_info();
    let joint = &info["joints"][0];
    assert_eq!(
        (joint["drive"].clone(), joint["limit_min"].clone(), joint["limit_max"].clone()),
        (json!([-90.0, null, null]), json!([-110.0, null, null]), json!([0.0, null, null]))
    );
    assert_eq!((joint["state"].clone(), info["healthy"].clone()), (json!("holds"), json!(true)), "{info}");
    let carcass = info["parts"].as_array().unwrap().iter().find(|p| p["name"] == "carcass").unwrap();
    assert_eq!(carcass["grounded"], true, "the app grounds the first end's Part when nothing is grounded: {info}");
    let axis = reported_axis(&s);
    assert!((axis[2].abs() - 1.).abs() < 1e-9, "the hinge axis is the z line: {axis:?}");
    for deg in [-90., -45., -20.] {
        let set = s.joint_set_slot(&JointRef::Name("Revolute 1".into()), JointSlot::Angle, Some(&n(deg)), false).unwrap();
        close(f(&set["read"]), deg, 1e-6);
        boxes_close(world_box(&s, "leaf"), turned_leaf(axis, deg), 1e-4);
    }
    boxes_close(world_box(&s, "leaf"), turned_leaf([0., 0., 1.], -20.), 1e-4);
    // -90 again changed nothing and made no step: two undo steps back to the joint as made
    for _ in 0..2 {
        s.undo().unwrap();
    }
    boxes_close(world_box(&s, "leaf"), turned_leaf(axis, -90.), 1e-4);
    s.undo().unwrap();
    assert_eq!(s.assembly_info()["joints"], json!([]));
    boxes_close(world_box(&s, "leaf"), placed, 1e-6);
}

/// Every refusal leaves the document as it was and adds no undo step (`refused` undoes the step before; redo puts it
/// back): a number past a limit and crossed limits with the app's words, grounding the door (the solve then cannot
/// hold the hinge: the narrow conflict check), an angle outside (-180, 180], a name, a face on a revolute, a slot the
/// kind lacks.
#[test]
fn hinge_refusals_leave_the_document_and_its_history() {
    let mut s = Session::new_part().unwrap();
    let (side, leaf) = hung(&mut s);
    let j = JointRef::Name("Revolute 1".into());
    let (ea, eb) = (z_edge(&mut s, side, 10., -200.), z_edge(&mut s, leaf, -200., 9.));
    let check = |s: &mut Session, words: &str, op: &dyn Fn(&mut Session) -> Result<Value>| {
        refused(s, words, op);
        s.redo().unwrap();
    };
    check(&mut s, "outside the limits of this motion, from -110 to 0", &|s| s.joint_set_slot(&j, JointSlot::Angle, Some(&n(-150.)), false));
    check(&mut s, "The lower limit -10 stands above the upper limit -20", &|s| {
        s.joint_limits(&j, None, &LimitEdit::Set(n(-10.)), &LimitEdit::Set(n(-20.)))
    });
    check(&mut s, "(conflict)", &|s| s.ground(&PartRef::Name("door".into()), true));
    check(&mut s, "F-158", &|s| s.joint_limits(&j, None, &LimitEdit::Set(n(-270.)), &LimitEdit::Keep));
    check(&mut s, "no editable offset slot", &|s| s.joint_set_slot(&j, JointSlot::Offset, Some(&n(10.)), false));
    check(&mut s, "naming a joint is not available in QymCAD 0.2", &|s| {
        let mut named = hinge(side, leaf, ea, eb, n(-90.));
        named.name = Some("hinge".into());
        s.joint_create(&named)
    });
    check(&mut s, "is not available in QymCAD 0.2", &|s| {
        s.rename(RenameTarget::Joint(s.assembly_info()["joints"][0]["id"].as_u64().unwrap()), "hinge").map(|r| json!(r.name))
    });
    check(&mut s, "straight edge", &|s| {
        let face = JointAnchor::face(BodyId::Node(side), Sel::Facing { dir: [1., 0., 0.], tol_deg: 1. });
        s.joint_create(&JointCreate { a: face, ..hinge(side, leaf, ea, eb, n(-90.)) })
    });
    // a call that changes nothing is no step
    let before = snap(&s);
    let same = s.joint_set_slot(&j, JointSlot::Angle, Some(&n(-90.)), false).unwrap();
    assert_eq!((same["changed"].clone(), snap(&s)), (json!(false), before));
}

/// A slider: the drawer travels along the reported axis; a number past the upper limit is refused and a formula past
/// it is held there and reported as clamped; taking the limit off lets the formula through; a release keeps the pose
/// the drive reached; deleting the joint takes its connectors.
#[test]
fn a_drawer_travels_along_its_reported_axis_and_a_formula_is_held_at_the_limit() {
    let mut s = Session::new_part().unwrap();
    let carcass = s.info().active_component.unwrap();
    s.rename(RenameTarget::Part(carcass), "carcass").unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 600., 800.);
    let cbox = extrude_named(&mut s, sk, 700., "carcass-box");
    s.part_new("drawer").unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 500., 600.);
    let dbox = extrude_named(&mut s, sk, 150., "drawer-box");
    s.part_place(&PartRef::Name("drawer".into()), [0., 0., 100.], None).unwrap();
    s.param_set("reach", &n(400.)).unwrap();
    let made = s
        .joint_create(&JointCreate {
            name: None,
            kind: AssemblyJointKind::Slider,
            a: JointAnchor::face(BodyId::Node(cbox), Sel::Facing { dir: [1., 0., 0.], tol_deg: 1. }),
            b: JointAnchor::face(BodyId::Node(dbox), Sel::Facing { dir: [-1., 0., 0.], tol_deg: 1. }),
            mode: JointMode::AsBuilt,
            axis: Some(BaseName::XZ),
            offset: Some(n(0.)),
            angle: None,
            limits: Some(JointLimits { min: Some(n(0.)), max: Some(n(300.)) }),
        })
        .unwrap();
    assert_eq!((made["joint"]["name"].clone(), made["limit_max"].clone()), (json!("Slider 1"), json!([null, 300.0, null])));
    let start = world_box(&s, "drawer-box");
    boxes_close(start, [-250., -300., 100., 250., 300., 250.], 1e-6);
    let axis = reported_axis(&s);
    assert_eq!(axis.map(|v| v.round()), [0., -1., 0.], "XZ travels -Y: {axis:?}");
    let j = JointRef::Name("Slider 1".into());
    let moved = |by: f64| [0, 1, 2, 3, 4, 5].map(|i| start[i] + axis[i % 3] * by);
    s.joint_set(&j, Some(&n(100.)), None).unwrap();
    boxes_close(world_box(&s, "drawer-box"), moved(100.), 1e-6);
    refused(&mut s, "outside the limits of this motion, from 0 to 300", |s| s.joint_set(&j, Some(&n(400.)), None));
    s.redo().unwrap();
    let held = s.joint_set(&j, Some(&Num::Expr("reach".into())), None).unwrap();
    assert_eq!(held["clamped"], json!({"joint": made["joint"]["id"], "slot": 1, "requested": 400.0, "applied": 300.0}));
    assert_eq!((held["read"].clone(), held["state"].clone(), held["expression"].clone()), (json!(300.0), json!("formula"), json!("reach")));
    boxes_close(world_box(&s, "drawer-box"), moved(300.), 1e-6);
    let report = s.current_rebuild().assembly;
    assert_eq!(report["at_limit"], json!([{"joint": made["joint"]["id"], "slot": "offset"}]), "{report}");
    let open = s.joint_limits(&j, None, &LimitEdit::Keep, &LimitEdit::Clear).unwrap();
    assert_eq!(
        (open["limit_max"].clone(), open["read"].clone(), open["clamped"].clone()),
        (json!([null, null, null]), json!(400.0), Value::Null)
    );
    boxes_close(world_box(&s, "drawer-box"), moved(400.), 1e-6);
    let released = s.joint_set(&j, None, Some("offset")).unwrap();
    assert_eq!((released["drive"].clone(), released["state"].clone()), (json!([null, null, null]), json!("free")));
    boxes_close(world_box(&s, "drawer-box"), moved(400.), 1e-6);
    let deleted = s.joint_delete(&j).unwrap();
    assert_eq!(deleted["removed_connectors"].as_array().unwrap().len(), 2, "{deleted}");
    assert_eq!(s.assembly_info()["connectors"], json!([]));
    s.undo().unwrap();
    assert_eq!(s.assembly_info()["joints"][0]["name"], "Slider 1");
}

/// A hinge (edge anchors) with a formula drive survives save and open: the same joint, drive, limits and pose; the
/// opened joint holds (QymCAD 0.1.1 lost an edge anchor on open until Rebuild all, F-166; 0.2 does not), and the same
/// parameter edit after open turns both doors alike, as does a joint_set.
#[test]
fn a_saved_hinge_opens_holds_and_follows_a_parameter() {
    let mut s = Session::new_part().unwrap();
    hung(&mut s);
    s.param_set("swing", &n(45.)).unwrap();
    s.joint_set_slot(&JointRef::Name("Revolute 1".into()), JointSlot::Angle, Some(&Num::Expr("-swing".into())), false).unwrap();
    let path = crate::scratch::path("stage7-hinge.qcad");
    s.save_with_overwrite(Some(&path), false, true).unwrap();
    let (mut opened, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    let (a, b) = (s.assembly_info(), opened.assembly_info());
    assert_eq!(a["joints"], b["joints"]);
    assert_eq!((b["joints"][0]["state"].clone(), b["joints"][0]["expressions"]["angle"].clone()), (json!("holds"), json!("-swing")), "{b}");
    boxes_close(world_box(&opened, "leaf"), world_box(&s, "leaf"), 1e-6);
    boxes_close(world_box(&opened, "leaf"), turned_leaf(reported_axis(&opened), -45.), 1e-4);
    for session in [&mut s, &mut opened] {
        session.param_set("swing", &n(60.)).unwrap();
        boxes_close(world_box(session, "leaf"), turned_leaf(reported_axis(session), -60.), 1e-4);
    }
    let j = JointRef::Name("Revolute 1".into());
    opened.joint_set_slot(&j, JointSlot::Angle, Some(&n(-100.)), false).unwrap();
    boxes_close(world_box(&opened, "leaf"), turned_leaf(reported_axis(&opened), -100.), 1e-4);
    opened.undo().unwrap();
    boxes_close(world_box(&opened, "leaf"), world_box(&s, "leaf"), 1e-6);
    let _ = std::fs::remove_file(path);
}
