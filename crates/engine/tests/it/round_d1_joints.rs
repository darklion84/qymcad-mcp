//! Round D1 of the QymCAD 0.2 port, joints (review R5 items 5, 6, 7, 8, 12, 13): a deleted joint or a deleted end Part
//! leaves the other Parts where the solve put them; both limits replaced at once; a slider held as built travels along
//! the axis it promises; a described anchor is kept as the element it resolved to; an angle formula outside (-180, 180]
//! is refused at creation and after a parameter edit; a joint kind the server does not make is refused by name.

use super::golden_stage4a_body::{n, rect, refused, xy};
use super::golden_stage7_hinge::{door, extrude_named};
use qymcad_engine::*;
use serde_json::{json, Value};

fn z_edge(s: &mut Session, body: Id, x: f64, y: f64) -> TopoId {
    let topo = s.topology(Some(BodyId::Node(body)), false).unwrap();
    topo.edges.iter().find(|e| (e.mid[0] - x).abs() < 1e-6 && (e.mid[1] - y).abs() < 1e-6).map(|e| e.id).expect("edge")
}

fn world_box(s: &Session, name: &str) -> [f64; 6] {
    s.info().bodies.iter().find(|b| b.name == name).unwrap_or_else(|| panic!("no body {name}")).bbox_world
}

fn boxes_close(got: [f64; 6], want: [f64; 6], tol: f64) {
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < tol, "{got:?} != {want:?}");
    }
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn hinge(side: Id, leaf: Id, ea: TopoId, eb: TopoId, angle: Num, limits: Option<JointLimits>) -> JointCreate {
    JointCreate {
        name: None,
        kind: AssemblyJointKind::Revolute,
        a: JointAnchor::edge(BodyId::Node(side), Sel::Ids(vec![ea])),
        b: JointAnchor::edge(BodyId::Node(leaf), Sel::Ids(vec![eb])),
        mode: JointMode::AsBuilt,
        axis: None,
        offset: None,
        angle: Some(angle),
        limits,
    }
}

/// The door of stage 7 on its hinge, driven to `angle`.
fn hung(s: &mut Session, angle: Num, limits: Option<JointLimits>) -> (Id, Id) {
    let (side, leaf) = door(s);
    let (ea, eb) = (z_edge(s, side, 10., -200.), z_edge(s, leaf, -200., 9.));
    s.joint_create(&hinge(side, leaf, ea, eb, angle, limits)).unwrap();
    (side, leaf)
}

/// The drawer of stage 7: a 600×800×700 carcass, a 500×600×150 drawer placed 100 up, nothing jointed yet.
fn drawer(s: &mut Session) -> (Id, Id) {
    let carcass = s.info().active_component.unwrap();
    s.rename(RenameTarget::Part(carcass), "carcass").unwrap();
    let sk = rect(s, &xy(), 0., 0., 600., 800.);
    let cbox = extrude_named(s, sk, 700., "carcass-box");
    s.part_new("drawer").unwrap();
    let sk = rect(s, &xy(), 0., 0., 500., 600.);
    let dbox = extrude_named(s, sk, 150., "drawer-box");
    s.part_place(&PartRef::Name("drawer".into()), [0., 0., 100.], None).unwrap();
    (cbox, dbox)
}

fn facing(dir: [f64; 3]) -> Sel {
    Sel::Facing { dir, tol_deg: 1. }
}

fn slider(cbox: Id, dbox: Id, offset: Option<Num>, limits: Option<JointLimits>) -> JointCreate {
    JointCreate {
        name: None,
        kind: AssemblyJointKind::Slider,
        a: JointAnchor::face(BodyId::Node(cbox), facing([1., 0., 0.])),
        b: JointAnchor::face(BodyId::Node(dbox), facing([-1., 0., 0.])),
        mode: JointMode::AsBuilt,
        axis: Some(BaseName::XZ),
        offset,
        angle: None,
        limits,
    }
}

fn limits(min: f64, max: f64) -> Option<JointLimits> {
    Some(JointLimits { min: Some(n(min)), max: Some(n(max)) })
}

// ---- D1-5 (R5-5): the reached pose stays when a joint or an end Part goes ----

/// A hinge driven to -90 and deleted without a release: the door stays turned (0.2's DeleteJoint alone returns it to
/// its stored placement); one undo step brings the joint back with the door still turned.
#[test]
fn d1_5_a_deleted_hinge_leaves_the_door_where_the_drive_turned_it() {
    let mut s = Session::new_part().unwrap();
    let placed = {
        let (side, leaf) = door(&mut s);
        let placed = world_box(&s, "leaf");
        let (ea, eb) = (z_edge(&mut s, side, 10., -200.), z_edge(&mut s, leaf, -200., 9.));
        s.joint_create(&hinge(side, leaf, ea, eb, n(-90.), None)).unwrap();
        placed
    };
    let turned = world_box(&s, "leaf");
    assert!((turned[0] - placed[0]).abs() > 1., "the drive turned the door: {turned:?}");
    let deleted = s.joint_delete(&JointRef::Name("Revolute 1".into())).unwrap();
    assert_eq!(deleted["diagnostics"]["healthy"], true, "{deleted}");
    boxes_close(world_box(&s, "leaf"), turned, 1e-6);
    assert_eq!(s.assembly_info()["joints"], json!([]));
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "joint_delete");
    assert_eq!(s.assembly_info()["joints"][0]["drive"][0], -90.0);
    boxes_close(world_box(&s, "leaf"), turned, 1e-6);
}

/// A slider driven to 100 and deleted without a release: the drawer stays out.
#[test]
fn d1_5_a_deleted_slider_leaves_the_drawer_where_the_drive_put_it() {
    let mut s = Session::new_part().unwrap();
    let (cbox, dbox) = drawer(&mut s);
    s.joint_create(&slider(cbox, dbox, Some(n(100.)), None)).unwrap();
    let out = world_box(&s, "drawer-box");
    boxes_close(out, [-250., -400., 100., 250., 200., 250.], 1e-6);
    s.joint_delete(&JointRef::Name("Slider 1".into())).unwrap();
    boxes_close(world_box(&s, "drawer-box"), out, 1e-6);
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "joint_delete");
    boxes_close(world_box(&s, "drawer-box"), out, 1e-6);
}

/// The fixed side of an isolated pair deleted: its hinge goes with it and the door stays turned; one undo step.
#[test]
fn d1_5_deleting_the_fixed_part_leaves_the_door_where_the_drive_turned_it() {
    let mut s = Session::new_part().unwrap();
    hung(&mut s, n(-90.), None);
    let turned = world_box(&s, "leaf");
    let before = s.info().bodies.len();
    let removed = s.part_delete(&PartRef::Name("carcass".into())).unwrap();
    assert_eq!(removed["removed"]["joints"].as_array().unwrap().len(), 1, "{removed}");
    assert_eq!(s.info().bodies.len(), before - 1);
    boxes_close(world_box(&s, "leaf"), turned, 1e-6);
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "part_delete");
    assert_eq!(s.assembly_info()["joints"][0]["drive"][0], -90.0);
    boxes_close(world_box(&s, "leaf"), turned, 1e-6);
}

// ---- D1-6 (R5-6): both bounds replaced at once ----

fn bounds(r: &Value) -> (Value, Value) {
    (r["limit_min"][1].clone(), r["limit_max"][1].clone())
}

/// [0, 300] → [400, 500] → [-500, -400] → formulas [lo, hi] → [-hi, -lo]: each call writes the bound that keeps the
/// range valid first; the app's words still refuse crossed bounds.
#[test]
fn d1_6_both_limits_move_past_the_old_range_up_and_down() {
    let mut s = Session::new_part().unwrap();
    let (cbox, dbox) = drawer(&mut s);
    s.joint_create(&slider(cbox, dbox, None, limits(0., 300.))).unwrap();
    let j = JointRef::Name("Slider 1".into());
    let set = |v: Num| LimitEdit::Set(v);
    let r = s.joint_limits(&j, None, &set(n(400.)), &set(n(500.))).unwrap();
    assert_eq!(bounds(&r), (json!(400.0), json!(500.0)), "{r}");
    let r = s.joint_limits(&j, None, &set(n(-500.)), &set(n(-400.))).unwrap();
    assert_eq!(bounds(&r), (json!(-500.0), json!(-400.0)), "{r}");
    s.param_set("lo", &n(400.)).unwrap();
    s.param_set("hi", &n(500.)).unwrap();
    let r = s.joint_limits(&j, None, &set(Num::Expr("lo".into())), &set(Num::Expr("hi".into()))).unwrap();
    assert_eq!(bounds(&r), (json!(400.0), json!(500.0)), "{r}");
    let r = s.joint_limits(&j, None, &set(Num::Expr("-hi".into())), &set(Num::Expr("-lo".into()))).unwrap();
    assert_eq!(bounds(&r), (json!(-500.0), json!(-400.0)), "{r}");
    assert_eq!(r["limit_formulas"], json!({"min": "-hi", "max": "-lo"}), "{r}");
    // the minimum above the old maximum while the maximum is taken off: the maximum goes first
    let r = s.joint_limits(&j, None, &set(n(0.)), &LimitEdit::Clear).unwrap();
    assert_eq!(bounds(&r), (json!(0.0), Value::Null), "{r}");
    assert_eq!(s.undo().unwrap().call.unwrap().tool, "joint_limits");
    refused(&mut s, "stands above the upper limit", |s| s.joint_limits(&j, None, &set(n(600.)), &set(n(550.))));
}

// ---- D1-7 (R5-7): a slider held as built travels along the axis it promises ----

/// A on the carcass top (normal +Z), B on the drawer side (normal +X), axis XY (the carcass Part's +Z): a positive
/// offset lifts the drawer along +Z, the axis the result reports.
#[test]
fn d1_7_an_as_built_slider_on_crossed_faces_travels_along_the_promised_axis() {
    let mut s = Session::new_part().unwrap();
    let (cbox, dbox) = drawer(&mut s);
    let start = world_box(&s, "drawer-box");
    let made = s
        .joint_create(&JointCreate {
            a: JointAnchor::face(BodyId::Node(cbox), facing([0., 0., 1.])),
            b: JointAnchor::face(BodyId::Node(dbox), facing([1., 0., 0.])),
            axis: Some(BaseName::XY),
            ..slider(cbox, dbox, None, None)
        })
        .unwrap();
    boxes_close(world_box(&s, "drawer-box"), start, 1e-6);
    let axis = &s.assembly_info()["joints"][0]["signed_world_axis"];
    assert_eq!([f(&axis[0]), f(&axis[1]), f(&axis[2])], [0., 0., 1.], "{made}");
    s.joint_set(&JointRef::Name("Slider 1".into()), Some(&n(50.)), None).unwrap();
    boxes_close(world_box(&s, "drawer-box"), [0, 1, 2, 3, 4, 5].map(|i| start[i] + if i % 3 == 2 { 50. } else { 0. }), 1e-6);
}

/// The drawer's bottom (normal -Z) on the carcass top, axis XY: B's normal points against +Z, so B's connector is
/// reversed (the app's facing switch) and a positive offset still lifts the drawer; the pose stays as built.
#[test]
fn d1_7_an_as_built_slider_against_its_normal_reverses_the_connector_and_travels_the_promised_way() {
    let mut s = Session::new_part().unwrap();
    let (cbox, dbox) = drawer(&mut s);
    let start = world_box(&s, "drawer-box");
    s.joint_create(&JointCreate {
        a: JointAnchor::face(BodyId::Node(cbox), facing([0., 0., 1.])),
        b: JointAnchor::face(BodyId::Node(dbox), facing([0., 0., -1.])),
        axis: Some(BaseName::XY),
        ..slider(cbox, dbox, None, None)
    })
    .unwrap();
    boxes_close(world_box(&s, "drawer-box"), start, 1e-6);
    let axis = &s.assembly_info()["joints"][0]["signed_world_axis"];
    assert_eq!([f(&axis[0]), f(&axis[1]), f(&axis[2])], [0., 0., 1.]);
    s.joint_set(&JointRef::Name("Slider 1".into()), Some(&n(30.)), None).unwrap();
    boxes_close(world_box(&s, "drawer-box"), [0, 1, 2, 3, 4, 5].map(|i| start[i] + if i % 3 == 2 { 30. } else { 0. }), 1e-6);
}

/// Axis XZ (-Y) held as built on B's +X face: -Y is B's in-face X the other way round, which no connector switch the
/// server uses turns; refused before writing, the document and its history unchanged.
#[test]
fn d1_7_an_as_built_slider_that_cannot_travel_the_promised_way_is_refused() {
    let mut s = Session::new_part().unwrap();
    let (cbox, dbox) = drawer(&mut s);
    refused(&mut s, "not an axis of anchor B's connector frame pointing that way", |s| {
        s.joint_create(&JointCreate {
            a: JointAnchor::face(BodyId::Node(cbox), facing([0., 0., 1.])),
            b: JointAnchor::face(BodyId::Node(dbox), facing([1., 0., 0.])),
            axis: Some(BaseName::XZ),
            ..slider(cbox, dbox, None, None)
        })
    });
}

// ---- D1-8 (R5-8): a described anchor is kept as the element it resolved to ----

/// A stepped body (two blocks side by side, heights `h1` 50 and `h2` 30); the drawer stands on the top face the
/// highest-face description picks (the first block's). After h2 grows to 80 the description would pick the second
/// block's top: the joint keeps the first, as the app keeps a picked face.
#[test]
fn d1_8_a_described_anchor_stays_on_its_face_after_a_dimension_edit() {
    let mut s = Session::new_part().unwrap();
    let base = s.info().active_component.unwrap();
    s.rename(RenameTarget::Part(base), "base").unwrap();
    s.param_set("h1", &n(50.)).unwrap();
    s.param_set("h2", &n(30.)).unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 100., 100.);
    let first = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":"h1","op":"new_body","name":"step1"})).unwrap()).unwrap().0;
    let sk = rect(&mut s, &xy(), 100., 0., 100., 100.);
    let stepped = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":"h2","op":"add","name":"step2"})).unwrap()).unwrap().0;
    s.part_new("lid").unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 40., 40.);
    let lid = extrude_named(&mut s, sk, 10., "lid-box");
    s.part_place(&PartRef::Name("lid".into()), [0., 0., 200.], None).unwrap();
    let top = Sel::Extreme { axis: Axis::Z, max: true };
    let rigid = |body: Id| JointCreate {
        name: None,
        kind: AssemblyJointKind::Rigid,
        a: JointAnchor::face(BodyId::Node(body), top.clone()),
        b: JointAnchor::face(BodyId::Node(lid), facing([0., 0., -1.])),
        mode: JointMode::Align,
        axis: None,
        offset: None,
        angle: None,
        limits: None,
    };
    // an explicit id of a body a later feature consumed is refused, as every feature refuses it
    refused(&mut s, "was consumed by a later feature", |s| s.joint_create(&rigid(first)));
    s.redo().unwrap();
    let made = s.joint_create(&rigid(stepped)).unwrap();
    let face = made["a"]["face"].clone();
    let on = world_box(&s, "lid-box");
    close_x(on, 0.);
    close_z(on, 50.);
    s.param_set("h2", &n(80.)).unwrap();
    let info = s.assembly_info();
    assert_eq!(info["joints"][0]["a"]["face"], face, "{info}");
    let after = world_box(&s, "lid-box");
    close_x(after, 0.);
    close_z(after, 50.);
}

fn close_x(b: [f64; 6], centre: f64) {
    assert!(((b[0] + b[3]) / 2. - centre).abs() < 1e-6, "x centre of {b:?} is not {centre}");
}

fn close_z(b: [f64; 6], bottom: f64) {
    assert!((b[2] - bottom).abs() < 1e-6, "bottom of {b:?} is not {bottom}");
}

// ---- D1-11 (R5-12): angle formulas outside (-180, 180] ----

/// A drive formula of 360 is refused at creation as a number is (F-158).
#[test]
fn d1_11_an_angle_formula_outside_the_turn_is_refused_at_creation() {
    let mut s = Session::new_part().unwrap();
    let (side, leaf) = door(&mut s);
    let (ea, eb) = (z_edge(&mut s, side, 10., -200.), z_edge(&mut s, leaf, -200., 9.));
    refused(&mut s, "F-158", |s| s.joint_create(&hinge(side, leaf, ea, eb, Num::Expr("360".into()), None)));
    s.redo().unwrap();
    s.param_set("swing", &n(200.)).unwrap();
    refused(&mut s, "F-158", |s| s.joint_create(&hinge(side, leaf, ea, eb, Num::Expr("-swing".into()), None)));
}

/// A drive or a limit formula a later parameter edit takes outside (-180, 180] is refused at the call, the document
/// and its history unchanged; an edit that keeps it inside passes.
#[test]
fn d1_11_a_parameter_edit_that_takes_an_angle_out_of_the_turn_is_refused() {
    let mut s = Session::new_part().unwrap();
    s.param_set("swing", &n(45.)).unwrap();
    s.param_set("stop", &n(110.)).unwrap();
    hung(&mut s, Num::Expr("-swing".into()), Some(JointLimits { min: Some(Num::Expr("-stop".into())), max: Some(n(0.)) }));
    refused(&mut s, "F-158", |s| s.param_set("swing", &n(200.)));
    s.redo().unwrap();
    refused(&mut s, "F-158", |s| s.param_set("stop", &n(270.)));
    s.redo().unwrap();
    s.param_set("swing", &n(60.)).unwrap();
    assert_eq!(s.assembly_info()["joints"][0]["drive"][0], -60.0);
}

// ---- D1-12 (R5-13): joints of kinds the server does not make ----

mod native {
    //! A Cylindrical joint written through QymCAD's own operation door, as the app's joint box would make it.
    use qymcad_home::{Home, RunId, UnixSecs};
    use qymcad_jobs::RunMode;
    use qymcad_kernel_port::DiagnosticSink;
    use qymcad_math::{Angle, Placement, Point3};
    use qymcad_occt::OcctFactory;
    use qymcad_ops::{AssemblyOp, ChangeJoint, JointChange, OpRequest};
    use qymcad_session::{FileOutcome, FileRequest, NoJournal, NoRunsSeen, OpOutcome, Session, SessionStart};
    use qymcad_settings::{AutosaveEvery, GeneralSettings};
    use qymcad_threads::{ThreadCount, ThreadPool};
    use qymcad_view::{Camera, Orbit, Projection, Scale, SceneExtent, ScreenPoint, ScreenRect, ScreenVec, View};
    use std::path::Path;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Open `from`, make its only joint Cylindrical, save it to `to`.
    pub(super) fn make_cylindrical(from: &Path, to: &Path) {
        OcctFactory::bound_heaps();
        let pool = ThreadPool::start(ThreadCount::new(2)).unwrap();
        let kernels = Arc::new(OcctFactory::start(&pool.budget(), &DiagnosticSink::silent()).unwrap());
        let mut native = Session::new(SessionStart {
            run: RunId::of_this_process(UnixSecs::now()),
            home: Home::under(to.with_extension("home")),
            general: GeneralSettings { autosave: AutosaveEvery::Never, ..GeneralSettings::default() },
            kernels,
            threads: pool.budget(),
            mode: RunMode::Inline,
            view: View::Space(Camera {
                frame: Placement::IDENTITY,
                orbit: Orbit { yaw: Angle::degrees(-45.0), pitch: Angle::degrees(30.0), roll: Angle::degrees(0.0) },
                target: Point3::ORIGIN,
                scale: Scale::px_per_mm(4.0),
                framed_at: Scale::px_per_mm(4.0),
                projection: Projection::Ortho,
                viewport: ScreenRect::at(ScreenPoint { x: 0.0, y: 0.0 }, ScreenVec { x: 800.0, y: 600.0 }),
                scene: SceneExtent::Unmeasured,
            }),
            journal: Box::new(NoJournal),
            diagnostics: DiagnosticSink::silent(),
            producer: qymcad_doc::Producer { build: "round D1 joints fixture".into() },
            now: Instant::now(),
            runs: Arc::new(NoRunsSeen),
        })
        .unwrap();
        settle(&mut native);
        let opened = native.file(FileRequest::Open(from.to_owned()));
        assert!(matches!(opened, FileOutcome::Started(_)), "{opened:?}");
        settle(&mut native);
        let joint = native.read().doc().joints().iter().next().expect("a joint").id;
        // the app changes a joint in the assembly that holds it: the root
        let _ = native.navigate(qymcad_session::ContextChange::To(qymcad_ops::ContextPath::root()));
        let change = OpRequest::Assembly(AssemblyOp::ChangeJoint(ChangeJoint {
            joint,
            change: JointChange::Kind(qymcad_doc::JointKind::Cylindrical),
        }));
        let outcome = native.run(&change);
        settle(&mut native);
        assert!(matches!(outcome, OpOutcome::Done { .. }), "{outcome:?}");
        let saved = native.file(FileRequest::SaveAs(to.to_owned()));
        assert!(matches!(saved, FileOutcome::Started(_)), "{saved:?}");
        settle(&mut native);
        assert_eq!(native.read().file().saved.key(), Some(native.read().head().key));
    }

    fn settle(native: &mut Session) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let tick = native.tick(Instant::now());
            let read = native.read();
            if tick.running.is_empty() && tick.landed == 0 && read.derived().whole() && read.derived().for_doc() == Some(read.head().rev) {
                return;
            }
            assert!(Instant::now() < deadline, "native fixture did not settle");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// The drawer's slider made Cylindrical in the app: joint_set and joint_limits refuse it by its kind and name the
/// kinds they edit, instead of writing one slot and reporting another; document and history unchanged.
#[test]
fn d1_12_a_cylindrical_joint_from_the_app_is_refused_by_kind() {
    let mut s = Session::new_part().unwrap();
    let (cbox, dbox) = drawer(&mut s);
    s.joint_create(&slider(cbox, dbox, None, None)).unwrap();
    let (from, to) = (crate::scratch::path("d1-12-slider.qcad"), crate::scratch::path("d1-12-cylindrical.qcad"));
    s.save_with_overwrite(Some(&from), false, true).unwrap();
    native::make_cylindrical(&from, &to);
    let (mut s, rebuild) = Session::open(&to).unwrap();
    assert!(rebuild.errors.is_empty(), "{:?}", rebuild.errors);
    let joint = s.assembly_info()["joints"][0].clone();
    assert_eq!(joint["kind"], "cylindrical", "{joint}");
    let j = JointRef::Id(joint["id"].as_u64().unwrap());
    // a step to undo, so that `refused` can check that the refusal made none
    s.param_set("probe", &n(1.)).unwrap();
    let words = "edit only a slider's offset and a revolute's angle";
    refused(&mut s, words, |s| s.joint_set(&j, Some(&n(10.)), None));
    s.redo().unwrap();
    refused(&mut s, words, |s| s.joint_set_slot(&j, JointSlot::Angle, Some(&n(10.)), false));
    s.redo().unwrap();
    refused(&mut s, words, |s| s.joint_set(&j, None, Some("offset")));
    s.redo().unwrap();
    refused(&mut s, words, |s| s.joint_limits(&j, None, &LimitEdit::Set(n(-10.)), &LimitEdit::Keep));
    s.redo().unwrap();
    refused(&mut s, words, |s| s.joint_limits(&j, Some(JointSlot::Offset), &LimitEdit::Keep, &LimitEdit::Set(n(10.))));
    let _ = (std::fs::remove_file(from), std::fs::remove_file(to));
}

/// A free slider (no drive) a new bound moves: the Part goes to the bound, which at_limit lists; clamped stays empty,
/// as it is a drive a limit holds. With a drive past the new bound, clamped reports it.
#[test]
fn d1_12_a_bound_that_moves_a_free_part_is_at_limit_and_a_held_drive_is_clamped() {
    let mut s = Session::new_part().unwrap();
    let (cbox, dbox) = drawer(&mut s);
    s.joint_create(&slider(cbox, dbox, Some(n(200.)), None)).unwrap();
    let j = JointRef::Name("Slider 1".into());
    s.joint_set(&j, None, Some("offset")).unwrap();
    let id = s.assembly_info()["joints"][0]["id"].clone();
    let r = s.joint_limits(&j, None, &LimitEdit::Keep, &LimitEdit::Set(n(150.))).unwrap();
    assert_eq!(r["read"], 150.0, "{r}");
    assert_eq!(r["clamped"], Value::Null, "{r}");
    assert_eq!(r["at_limit"], json!([{"joint": id, "slot": "offset"}]), "{r}");
    s.undo().unwrap();
    s.joint_set(&j, Some(&Num::Expr("200".into())), None).unwrap();
    let r = s.joint_limits(&j, None, &LimitEdit::Keep, &LimitEdit::Set(n(150.))).unwrap();
    assert_eq!(r["clamped"], json!({"joint": id, "slot": 1, "requested": 200.0, "applied": 150.0}), "{r}");
}
