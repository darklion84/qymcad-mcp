//! Stage 8: the findings of docs/FINDINGS.md (QymCAD 0.1.1) re-checked on QymCAD 0.2 through the engine facade. Each test
//! pins what 0.2 (with this server) does NOW; its comment says what 0.1.1 did. Outcomes: docs/port-0.2/FINDINGS-RECHECK.md.

use super::golden_stage4a_body::{block, close, extrude, n, rect, xy};
use qymcad_engine::*;
use serde_json::json;
use std::f64::consts::PI;

pub(super) fn facing(dir: [f64; 3]) -> Sel {
    Sel::Facing { dir, tol_deg: 1. }
}
pub(super) fn only(s: &Session) -> BodyInfo {
    let bodies = s.result_bodies();
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    bodies[0].clone()
}
pub(super) fn clean(s: &Session) {
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
}
pub(super) fn plane(p: BaseName) -> PlaneRef {
    PlaneRef::Base(p)
}
pub(super) fn hole(face: Sel, diameter: f64, depth: Option<Num>) -> Hole {
    Hole {
        body: None,
        face,
        at: None,
        offset: None,
        diameter: n(diameter),
        depth,
        kind: HoleKind::Plain,
        dia2: None,
        depth2: None,
        name: None,
    }
}

/// 0.1.1: XZ x=+X y=+Z n=−Y; YZ n=+X (a plain extrude goes along the normal).
#[test]
fn f004_base_plane_normals_xz_is_minus_y_yz_is_plus_x() {
    let mut s = Session::new_part().unwrap();
    let sk = rect(&mut s, &plane(BaseName::XZ), 0., 5., 10., 10.);
    extrude(&mut s, sk, 4.);
    let b = only(&s).bbox;
    close(b[1], -4., 1e-6);
    close(b[4], 0., 1e-6);
    close(b[5], 10., 1e-6); // sketch y is +Z
    let mut s = Session::new_part().unwrap();
    let sk = rect(&mut s, &plane(BaseName::YZ), 0., 0., 10., 10.);
    extrude(&mut s, sk, 4.);
    let b = only(&s).bbox;
    close(b[0], 0., 1e-6);
    close(b[3], 4., 1e-6);
}

/// 0.1.1: the native bbox of a 60 x 40 x 6 plate with holes was 60.0126 x 40.0126 x 6.0126 (tolerances).
#[test]
fn f016_reported_bounds_of_a_drilled_plate_are_exact() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 60., 40., 6.);
    s.hole(&hole(facing([0., 0., 1.]), 4.5, None)).unwrap();
    let b = only(&s);
    for (got, want) in b.bbox.into_iter().zip([-30., -20., 0., 30., 20., 6.]) {
        close(got, want, 1e-6);
    }
    close(b.volume.unwrap(), 60. * 40. * 6. - PI * 2.25 * 2.25 * 6., 1e-6);
}

/// 0.1.1: OCCT printed "Statistics on Transfer (Write)" to fd 1 on every STEP write. The helper below writes a STEP
/// file; the probe runs it in a child process of this test binary and reads the child's stdout.
#[test]
fn f019_step_write_prints_to_stdout() {
    if std::env::var_os("F019_CHILD").is_some() {
        let mut s = Session::new_part().unwrap();
        block(&mut s, 10., 10., 10.);
        let path = crate::scratch::path("f019-child.step");
        s.export_visible(ExportFormat::Step, &path, Quality::Standard, None, false).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > 1000);
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "findings_recheck::f019_step_write_prints_to_stdout", "--nocapture", "--test-threads=1"])
        .env("F019_CHILD", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("1 passed"), "{stdout}");
    // 0.2: nothing from OCCT on fd 1.
    assert!(!stdout.contains("Statistics on Transfer") && !stdout.contains("Write Done") && !stdout.contains('\u{1b}'), "{stdout}");
}

/// 0.1.1: draft, standard and high gave the identical mesh for a plate with Ø4.5 holes (angular deflection 0.3 rad).
#[test]
fn f021_mesh_quality_presets_on_small_holes() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 60., 40., 6.);
    s.hole(&hole(facing([0., 0., 1.]), 4.5, None)).unwrap();
    let mut triangles = vec![];
    for (tag, q) in [("draft", Quality::Draft), ("standard", Quality::Standard), ("high", Quality::High), ("max", Quality::Max)] {
        let path = crate::scratch::path(&format!("f021-{tag}.stl"));
        let r = s.export_visible(ExportFormat::Stl, &path, q, None, false).unwrap();
        triangles.push((tag, r.triangles.unwrap_or(0), r.deflection_mm));
    }
    // 0.2: still the same mesh for draft, standard and high; only max refines the Ø4.5 bore.
    assert_eq!(triangles.iter().map(|t| t.1).collect::<Vec<_>>(), [184, 184, 184, 284], "{triangles:?}");
}

/// 0.1.1: Forward sweeps [0, angle] by the right-hand rule: a profile at +X on XY revolved 180° about sketch y lands
/// at z <= 0; Reverse at z >= 0; Symmetric on both sides.
#[test]
fn f026_revolve_direction_about_sketch_y() {
    let mut zs = vec![];
    for dir in [Direction::Normal, Direction::Reverse, Direction::Symmetric] {
        let mut s = Session::new_part().unwrap();
        let sk = rect(&mut s, &xy(), 7.5, 5., 5., 10.);
        s.revolve(&super::golden_stage4a_body::revolve(sk, AxisRef::SketchY, dir, Op::NewBody, 180.)).unwrap();
        let b = only(&s).bbox;
        zs.push((b[2], b[5]));
    }
    // 0.2: as 0.1.1.
    assert_eq!(zs, [(-10., 0.), (0., 10.), (-10., 10.)]);
}

/// 0.1.1: a countersink whose dia2 <= diameter (or depth2 <= 0) was silently left out (a plain hole).
#[test]
fn f028_countersink_narrower_than_the_bore() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 40., 30., 10.);
    let mut h = hole(facing([0., 0., 1.]), 6., Some(n(8.)));
    h.kind = HoleKind::Countersink;
    h.dia2 = Some(n(5.));
    h.depth2 = Some(n(2.));
    // The server's own pre-check answers first; QymCAD 0.2 refuses the same itself (`hole-recess-not-wider`).
    let err = s.hole(&h).unwrap_err().to_string();
    assert!(err.contains("dia2 (5) must be larger than the diameter (6)"), "{err}");
}

/// 0.1.1: a cylinder's closing line is an edge with the same face on both sides (a seam); seams are not blendable.
#[test]
fn f029_cylinder_seam_edges() {
    let mut s = Session::new_part().unwrap();
    s.primitive(&PrimitiveSpec::Cylinder { r: n(10.), h: n(20.) }, &Placement::Origin, None).unwrap();
    let t = s.topology(None, true).unwrap();
    // 0.2: the closing line is still an edge with the side face on both sides, reported as a seam.
    assert_eq!((t.faces.len(), t.edges.len()), (3, 3));
    let seam: Vec<_> = t.edges.iter().filter(|e| e.seam).collect();
    assert_eq!(seam.len(), 1);
    assert_eq!(seam[0].kind, EdgeKind::Line);
    let [a, b] = seam[0].faces.unwrap();
    assert_eq!(a, b);
}

/// 0.1.1: a shell without open faces was refused by the kernel (FacesNotFound): no closed hollow body.
#[test]
fn f035_shell_without_open_faces() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 20., 20., 20.);
    // The server refuses first; QymCAD 0.2 still has no closed shell (`qymcad-occt/cpp/shell.cpp:710` FacesNotFound).
    let err = s.shell(None, &Sel::Ids(vec![]), &n(2.), Side::Inward, None).unwrap_err().to_string();
    assert!(err.contains("the open-face selection matched no face"), "{err}");
}

/// 0.1.1: a two-distance chamfer put `dist` on a face the kernel chose per edge; flip/ref_face were not exposed.
#[test]
fn f036_two_distance_chamfer_takes_the_reference_face() {
    let mut setbacks = vec![];
    for reference in [[1., 0., 0.], [0., 1., 0.]] {
        let mut s = Session::new_part().unwrap();
        block(&mut s, 40., 30., 10.);
        let corner = Sel::And(
            Box::new(Sel::Along { dir: [0., 0., 1.], tol_deg: 1. }),
            Box::new(Sel::And(Box::new(Sel::Extreme { axis: Axis::X, max: true }), Box::new(Sel::Extreme { axis: Axis::Y, max: true }))),
        );
        s.chamfer_ex(&Chamfer {
            body: None,
            edges: corner,
            dist: n(2.),
            d2: Some(n(4.)),
            angle: None,
            reference_face: Some(facing(reference)),
            flip: false,
            name: None,
        })
        .unwrap();
        clean(&s);
        let t = s.topology(None, false).unwrap();
        let area =
            |dir: [f64; 3]| t.faces.iter().find(|f| f.normal.is_some_and(|n| (0..3).all(|i| (n[i] - dir[i]).abs() < 1e-6))).unwrap().area;
        // A face of width w loses its setback times the height 10.
        setbacks.push(((300. - area([1., 0., 0.])) / 10., (400. - area([0., 1., 0.])) / 10.));
    }
    // 0.2: the reference face takes `dist`, the other face `d2`: the side is the caller's choice.
    assert_eq!(setbacks, [(2., 4.), (4., 2.)]);
}

/// 0.1.1: a hole had no through-all; a "through" depth from the stock became blind after the stock grew.
#[test]
fn f037_default_depth_hole_stays_through_when_the_stock_grows() {
    let mut s = Session::new_part().unwrap();
    s.param_set("h", &n(10.)).unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 40., 30.);
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":"h","op":"new_body"})).unwrap()).unwrap();
    s.hole(&hole(facing([0., 0., 1.]), 6., None)).unwrap();
    close(only(&s).volume.unwrap(), 40. * 30. * 10. - PI * 9. * 10., 1e-6);
    s.param_set("h", &n(100.)).unwrap();
    clean(&s);
    close(only(&s).volume.unwrap(), 40. * 30. * 100. - PI * 9. * 100., 1e-3);
}

/// 0.1.1: `face_cylinder` gave the underlying surface's axis origin (z=25 for a cylinder z 25..35), not the face centre.
#[test]
fn f055_cylinder_axis_point_is_at_the_axial_centroid() {
    let mut s = Session::new_part().unwrap();
    let base = s.plane_offset_tilt(&xy(), &n(25.), &n(0.), &n(0.), &n(0.), None).unwrap().0;
    let sk = s.sketch_create(&PlaneRef::Plane(base), None).unwrap();
    s.sketch_circle(sk, &n(0.), &n(0.), &n(10.), false).unwrap();
    extrude(&mut s, sk, 10.);
    let t = s.topology(None, false).unwrap();
    let cyl = t.faces.iter().find(|f| f.kind == FaceKind::Cylinder).unwrap();
    assert_eq!(cyl.radius, Some(5.));
    close(cyl.axis.unwrap()[0][2], 30., 1e-6);
}

/// 0.1.1: shell counts told a sealed cavity (outer + inner shell) from an open pocket and from separate solids.
#[test]
fn f051_a_sealed_cavity_warns_an_open_pocket_does_not() {
    let mut out = vec![];
    for (z, h) in [(5., 3.), (17., 3.)] {
        let mut s = Session::new_part().unwrap();
        block(&mut s, 20., 20., 20.);
        let base = s.plane_offset_tilt(&xy(), &n(z), &n(0.), &n(0.), &n(0.), None).unwrap().0;
        let sk = rect(&mut s, &PlaneRef::Plane(base), 0., 0., 4., 6.);
        let (_, r) = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":h,"op":"cut"})).unwrap()).unwrap();
        out.push((only(&s).volume.unwrap(), r.warnings.iter().map(|w| w.message.clone()).collect::<Vec<_>>(), s.info().warnings));
    }
    // 0.2: the server's shell/solid count still tells them apart. Both cuts are 4 x 6 x 3.001: the 0.001 entry set-back
    // of a one-sided cut (F-061) is still there.
    for (volume, _, _) in &out {
        close(*volume, 8000. - 24. * 3.001, 1e-6);
    }
    assert_eq!(out[0].1, ["result body has 2 shells and 1 solids; may contain a sealed internal void"]);
    assert!(out[1].1.is_empty() && out[1].2.is_empty(), "{out:?}");
}

/// 0.1.1: a face sketch's origin was the world origin projected onto the face plane (n * dot(point, n)).
#[test]
fn f054_face_sketch_origin() {
    let mut s = Session::new_part().unwrap();
    let sk = rect(&mut s, &xy(), 30., 40., 20., 20.);
    let body = extrude(&mut s, sk, 10.);
    let top = s.select(Some(body), Element::Faces, &facing([0., 0., 1.])).unwrap().1[0];
    let side = s.select(Some(body), Element::Faces, &facing([1., 0., 0.])).unwrap().1[0];
    let mut frames = vec![];
    for face in [top, side] {
        let sk = s.sketch_create(&PlaneRef::Face { body: body.into(), face }, None).unwrap();
        frames.push(s.sketch_detail(sk).unwrap().summary.world_frame.unwrap());
    }
    // 0.2: as 0.1.1, the origin is the world origin projected onto the face plane; axes +Z: X/Y, +X: Y/Z.
    let o: Vec<_> = frames.iter().map(|f| (f.origin, f.x_axis, f.y_axis)).collect();
    assert_eq!(o, [([0., 0., 10.], [1., 0., 0.], [0., 1., 0.]), ([40., 0., 0.], [0., 1., 0.], [0., 0., 1.])]);
}

fn line(s: &mut Session, sk: Id, spec: serde_json::Value) -> Id {
    s.sketch_line(sk, &serde_json::from_value(spec).unwrap()).unwrap().entities[0]
}
fn poly(s: &mut Session, sk: Id, points: serde_json::Value) {
    s.sketch_polyline(sk, &serde_json::from_value(json!({"points": points, "closed": true})).unwrap()).unwrap();
}

/// 0.1.1: face areas summed mesh triangles (curved faces up to ~2 % low on small patches).
#[test]
fn f058_curved_face_area_comes_from_the_mesh() {
    let mut s = Session::new_part().unwrap();
    s.primitive(&PrimitiveSpec::Cylinder { r: n(5.), h: n(10.) }, &Placement::Origin, None).unwrap();
    let t = s.topology(None, false).unwrap();
    let side = t.faces.iter().find(|f| f.kind == FaceKind::Cylinder).unwrap();
    // 0.2: still the display mesh: 313.89 against 314.16 (−0.085 %).
    let err = side.area / (2. * PI * 50.) - 1.;
    assert!((-0.002..-1e-5).contains(&err), "{err}");
}

/// 0.1.1: the server guessed face kinds, sphere fits and corner signs from mesh vertices (F-059, F-060, F-063,
/// F-065) and the open-time bbox of torus corners was inflated (F-066).
#[test]
fn f065_rounded_pocket_floor_is_a_native_plane_and_bounds_hold_over_reopen() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 60., 40., 20.);
    let base = s.plane_offset_tilt(&xy(), &n(20.), &n(0.), &n(0.), &n(0.), None).unwrap().0;
    let sk = rect(&mut s, &PlaneRef::Plane(base), 0., 0., 30., 20.);
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"cut","direction":"reverse"})).unwrap()).unwrap();
    s.fillet(None, &Sel::Concave, &n(3.), None).unwrap();
    s.fillet(None, &Sel::And(Box::new(Sel::Convex), Box::new(Sel::Extreme { axis: Axis::Z, max: true })), &n(2.), None).unwrap();
    clean(&s);
    let t = s.topology(None, false).unwrap();
    let mut kinds = std::collections::BTreeMap::new();
    for f in &t.faces {
        *kinds.entry(format!("{:?}", f.kind)).or_insert(0) += 1;
    }
    let floor: Vec<_> = t.faces.iter().filter(|f| f.normal == Some([0., 0., 1.]) && (f.centroid[2] - 10.).abs() < 1e-6).collect();
    let before = only(&s).bbox;
    let path = crate::scratch::path("f065.qcad");
    s.save_with_overwrite(Some(&path), false, false).unwrap();
    let (opened, _) = Session::open(&path).unwrap();
    // 0.2: kinds are the kernel's own per face (no mesh fit): one plane floor, spheres at the convex corners; the
    // box is the same before and after reopening.
    assert_eq!(floor.len(), 1);
    assert_eq!(format!("{kinds:?}"), r#"{"Cylinder": 16, "Other": 4, "Plane": 11, "Sphere": 4}"#);
    assert_eq!(only(&opened).bbox, before);
    assert_eq!(before, [-30., -20., 0., 30., 20., 20.]);
    assert!(t.warnings.is_empty());
}

/// 0.1.1: the 0.001 mm entry set-back of a one-sided cut (internal floor at z = 3 − 0.001); a top-entry cut exact.
#[test]
fn f061_one_sided_cut_entry_setback() {
    let mut vols = vec![];
    for (z, dir) in [(3., "normal"), (20., "reverse")] {
        let mut s = Session::new_part().unwrap();
        block(&mut s, 20., 30., 20.);
        let base = s.plane_offset_tilt(&xy(), &n(z), &n(0.), &n(0.), &n(0.), None).unwrap().0;
        let sk = rect(&mut s, &PlaneRef::Plane(base), 0., 0., 4., 6.);
        s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":5,"op":"cut","direction":dir})).unwrap()).unwrap();
        vols.push(only(&s).volume.unwrap());
    }
    // 0.2: as 0.1.1: the internal cut is 4 x 6 x 5.001, the top-entry cut exact.
    close(vols[0], 12000. - 24. * 5.001, 1e-6);
    close(vols[1], 12000. - 24. * 5., 1e-6);
}

/// 0.1.1 (F-067, F-068): block 15×15×10, XZ cone profile on the −X side of a construction axis, revolve cut 360°,
/// chamfer 0.5 on both mouth circles: OCCT refused it or seam repair gave duplicate face names; the +X profile built.
#[test]
fn f067_revolved_cone_mouth_chamfer_both_sides() {
    let mut out = vec![];
    for sign in [-1., 1.] {
        let mut s = Session::new_part().unwrap();
        block(&mut s, 15., 15., 10.);
        let sk = s.sketch_create(&plane(BaseName::XZ), None).unwrap();
        poly(&mut s, sk, json!([[0, -1], [sign * 3.375, -1], [sign * 1.875, 11], [0, 11]]));
        let axis = line(&mut s, sk, json!({"x1":0,"y1":-2,"x2":0,"y2":12,"construction":true}));
        let rev = super::golden_stage4a_body::revolve(sk, AxisRef::Line(axis), Direction::Normal, Op::Cut, 360.);
        s.revolve(&rev).unwrap();
        clean(&s);
        let t = s.topology(None, false).unwrap();
        let cones = t.faces.iter().filter(|f| f.kind == FaceKind::Cone).count();
        let r = s.chamfer_ex(&Chamfer {
            body: None,
            edges: Sel::Kind(SelectionKind::Circle),
            dist: n(0.5),
            d2: None,
            angle: None,
            reference_face: None,
            flip: false,
            name: None,
        });
        let after = r.as_ref().map(|_| {
            let t = s.topology(None, false).unwrap();
            (only(&s).volume, t.faces.len(), t.faces.iter().filter(|f| f.ambiguous_id).count(), t.warnings.clone())
        });
        out.push((sign, cones, t.faces.len(), after.map_err(|e| e.to_string())));
    }
    // 0.2 (OCCT 8.0.1): the −X profile's mouth chamfer is still refused by the kernel (the app's own error, rolled
    // back); the +X profile builds with 9 faces and no shared face names (F-068's duplicates are gone).
    assert!(out[0].3.as_ref().unwrap_err().contains("the rounding stopped along an edge, at 2 edges"), "{out:?}");
    let built = out[1].3.as_ref().unwrap();
    assert_eq!((built.1, built.2, built.3.len()), (9, 0, 0), "{out:?}");
    assert_eq!((out[0].1, out[0].2, out[1].1, out[1].2), (1, 7, 1, 7));
}

/// 0.1.1: a hole's shift counts from the face's area centroid as the face stands (another cut-out moves it).
#[test]
fn f087_hole_shift_counts_from_the_current_area_centroid() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 40., 40., 10.);
    let mut h = hole(facing([0., 0., 1.]), 10., Some(n(4.)));
    h.offset = Some([n(10.), n(0.)]);
    s.hole(&h).unwrap();
    let top = Sel::And(Box::new(facing([0., 0., 1.])), Box::new(Sel::Extreme { axis: Axis::Z, max: true }));
    let mut h2 = hole(top, 2., Some(n(4.)));
    h2.offset = Some([n(0.), n(0.)]);
    if let Err(e) = s.hole(&h2) {
        panic!("F087 second hole: {e}");
    }
    let t = s.topology(None, false).unwrap();
    let axes: Vec<_> = t.faces.iter().filter(|f| f.kind == FaceKind::Cylinder).map(|f| (f.radius, f.axis.unwrap()[0])).collect();
    let a1 = PI * 25.;
    // 0.2: as 0.1.1: the Ø2 hole at shift (0, 0) stands at the top face's area centroid after the Ø10 hole (x ≈ −0.51;
    // the mesh centroid, not the exact −0.516).
    let small = axes.iter().find(|a| a.0 == Some(1.)).unwrap().1;
    close(small[0], -a1 * 10. / (1600. - a1), 0.01);
    assert!(small[0] < -0.5);
}

/// 0.1.1: when the path starts on the profile's plane the profile stays where drawn; otherwise the sketch origin is
/// carried to the path's start.
#[test]
fn f088_sweep_profile_carried_to_an_off_plane_path_start() {
    let mut s = Session::new_part().unwrap();
    let profile = rect(&mut s, &xy(), 7., 0., 4., 4.);
    let path = s.sketch_create(&plane(BaseName::XZ), None).unwrap();
    line(&mut s, path, json!({"x1":0,"y1":5,"x2":0,"y2":25}));
    let r = s.sweep(&Sweep {
        sketch: profile,
        profiles: None,
        path: SweepPath::Sketch { sketch: path, profile: None },
        op: Op::NewBody,
        target: None,
        name: None,
    });
    // 0.2: as 0.1.1: the profile is carried to the path's start (z 5..25) and stays at x = 7.
    r.unwrap();
    assert_eq!(only(&s).bbox, [5., -2., 5., 9., 2., 25.]);
}

/// 0.1.1: loft sections must be closed contours (the app takes only closed ones).
#[test]
fn f089_loft_through_an_open_section() {
    let mut s = Session::new_part().unwrap();
    let low = rect(&mut s, &xy(), 0., 0., 10., 10.);
    let top = s.plane_offset_tilt(&xy(), &n(10.), &n(0.), &n(0.), &n(0.), None).unwrap().0;
    let high = s.sketch_create(&PlaneRef::Plane(top), None).unwrap();
    s.sketch_polyline(high, &serde_json::from_value(json!({"points": [[-5,-5],[5,-5],[5,5]], "closed": false})).unwrap()).unwrap();
    for surface in [false, true] {
        let r = s.loft(&Loft {
            sections: vec![LoftSection { sketch: low, profile: None }, LoftSection { sketch: high, profile: None }],
            ruled: true,
            op: Op::NewBody,
            target: None,
            surface,
            name: None,
        });
        // The server refuses first (its text); 0.2 lofts contours, which are closed.
        assert!(r.unwrap_err().to_string().contains("has no closed contour"));
    }
}

/// 0.1.1: the export mesh repeated every point once per face (slicers saw open edges); the server joined them.
#[test]
fn f093_obj_export_of_a_block_has_each_corner_once() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 10., 10., 10.);
    let path = crate::scratch::path("f093.obj");
    s.export_visible(ExportFormat::Obj, &path, Quality::Standard, None, false).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let v = text.lines().filter(|l| l.starts_with("v ")).count();
    let f = text.lines().filter(|l| l.starts_with("f ")).count();
    let tmf = crate::scratch::path("f093.3mf");
    s.export_visible(ExportFormat::ThreeMf, &tmf, Quality::Standard, None, false).unwrap();
    let model = std::process::Command::new("/usr/bin/unzip").arg("-p").arg(&tmf).arg("3D/3dmodel.model").output().unwrap();
    let model = String::from_utf8_lossy(&model.stdout);
    // 0.2: the app still writes every corner once per face (24 vertices for 8 corners); was: this server wrote that as
    // is; now: it joins them again, as 0.1.1 did (export_weld.rs).
    assert_eq!((v, f), (8, 12));
    assert_eq!((model.matches("<vertex ").count(), model.matches("<triangle ").count()), (8, 12));
}

/// A stock rod of diameter `d` and length 20 on XY; its bottom rim.
fn rod(s: &mut Session, d: f64) -> (Id, Sel) {
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &n(0.), &n(0.), &n(d), false).unwrap();
    let rod = extrude(s, sk, 20.);
    let rim = s
        .topology(Some(rod.into()), false)
        .unwrap()
        .edges
        .into_iter()
        .find(|e| e.kind == EdgeKind::Circle && e.center.unwrap()[2].abs() < 1e-6);
    (rod, Sel::Ids(vec![rim.unwrap().id]))
}
fn m8() -> ThreadOptions {
    ThreadOptions { size: Some("M8".into()), length: n(20.), ..Default::default() }
}

/// 0.1.1: the side came from stock mesh detection and a large print fit could leave a stock skin over the groove.
#[test]
fn f094_large_fit_external_thread_leaves_no_stock_skin() {
    let mut out = vec![];
    for fit in [0.2, 0.6, 1.0] {
        let mut s = Session::new_part().unwrap();
        let (r, rim) = rod(&mut s, 8.);
        let res = s.thread(Some(r), &rim, &ThreadOptions { fit: Some(n(fit)), ..m8() });
        let skin = res.as_ref().ok().map(|_| {
            let t = s.topology(None, false).unwrap();
            t.faces
                .iter()
                .filter(|f| f.kind == FaceKind::Cylinder && f.radius.is_some_and(|r| (r - 4.).abs() < 1e-3))
                .map(|f| f.area)
                .collect::<Vec<_>>()
        });
        out.push((
            fit,
            res.map(|r| (r.kind, r.radial_relief)).map_err(|e| e.to_string()),
            skin,
            s.result_bodies().last().map(|b| b.bbox[3]),
        ));
    }
    // 0.2: the side comes from the cylinder at the rim; no stock skin of radius 4 remains at any fit. What the pitch has
    // no room for moves the groove inward (`radial_relief`), so the crest shrinks: M8 at fit 1 is Ø4.76 across.
    for (fit, res, skin, top) in &out {
        let (kind, relief) = res.as_ref().unwrap();
        assert_eq!(kind, "external");
        assert_eq!(skin.as_deref(), Some(&[][..]), "fit {fit}");
        close(top.unwrap(), 4. - relief, 2e-3);
    }
    close(out[2].1.as_ref().unwrap().1, 1.61838497332217, 1e-9);
}

/// 0.1.1: an ISO internal thread in a bore below the basic minor diameter (accepted down to minor − 0.5 P) left the
/// groove buried behind the bore wall, with no error.
#[test]
fn f099_internal_thread_in_an_undersized_bore() {
    let mut out = vec![];
    let minor = 8. - 5. * 3f64.sqrt() * 1.25 / 8.;
    for bore in [minor, minor - 0.2 * 1.25, minor - 0.4 * 1.25] {
        let mut s = Session::new_part().unwrap();
        let sk = s.sketch_create(&xy(), None).unwrap();
        s.sketch_circle(sk, &n(0.), &n(0.), &n(16.), false).unwrap();
        s.sketch_circle(sk, &n(0.), &n(0.), &n(bore), false).unwrap();
        extrude(&mut s, sk, 20.);
        let initial = only(&s).volume.unwrap();
        let rim = s
            .topology(None, false)
            .unwrap()
            .edges
            .into_iter()
            .find(|e| e.kind == EdgeKind::Circle && (2. * e.radius.unwrap() - bore).abs() < 1e-3 && e.center.unwrap()[2] > 19.)
            .unwrap()
            .id;
        let r = s.thread(None, &Sel::Ids(vec![rim]), &m8());
        out.push((bore, r.map(|r| (r.kind, initial - only(&s).volume.unwrap())).map_err(|e| e.to_string())));
    }
    // 0.2: the bore at the basic minor threads (internal); 0.2 P and 0.4 P below it the kernel refuses itself.
    assert_eq!(out[0].1.as_ref().unwrap().0, "internal");
    for (_, r) in &out[1..] {
        assert!(r.as_ref().unwrap_err().contains("A thread of 8 mm does not fit a face of"), "{r:?}");
    }
}

/// 0.1.1 (F-101, F-103): a custom angle ≤ 1° silently became 60°; a pitch ≤ 1e-9 was replaced by the standard pitch;
/// crest/root radii and the half-angle were clamped; buttress was a symmetric 52° profile.
/// 0.2: the app refuses a custom angle outside 5..170 itself (F-101 fixed); F-103 is alive: a custom pitch of 1e-10
/// silently becomes the standard 1.25 (`qymcad-curve2/src/thread.rs:437`), crest and root radii are clamped
/// (`thread/profile.rs:46,105`) and build the plain M8 volume.
/// Server: refuses before the app every input it would replace or ignore, with the document unchanged: an angle outside
/// (1, 148.97] degrees, a pitch of 1e-10, a crest or root radius the profile cannot hold, a custom depth the profile
/// cannot take, buttress (symmetric 52°).
#[test]
fn f101_f103_thread_inputs_the_geometry_would_replace() {
    let custom = || ThreadOptions { standard: Some("custom".into()), size: None, nominal: Some(n(8.)), pitch: Some(n(1.25)), ..m8() };
    let cases = [
        ("m8", m8()),
        ("custom", custom()),
        ("crest_r 0.3", ThreadOptions { crest_r: Some(n(0.3)), ..m8() }),
        ("angle 0.5", ThreadOptions { angle: Some(n(0.5)), ..custom() }),
        ("angle 1", ThreadOptions { angle: Some(n(1.)), ..custom() }),
        ("angle 175", ThreadOptions { angle: Some(n(175.)), ..custom() }),
        ("pitch 1e-10", ThreadOptions { pitch: Some(n(1e-10)), ..custom() }),
        ("crest_r 50", ThreadOptions { crest_r: Some(n(50.)), ..m8() }),
        ("root_r 50", ThreadOptions { root_r: Some(n(50.)), ..m8() }),
        ("depth 3", ThreadOptions { depth: Some(n(3.)), ..custom() }),
        ("buttress", ThreadOptions { standard: Some("buttress".into()), size: None, nominal: Some(n(8.)), ..m8() }),
    ];
    // Per case: the thread result (pitch, volume) or the refusal, and the timeline length after one undo, which tells
    // whether the call left a history entry (a refusal leaves none: the undo then takes back the rod).
    let mut out = vec![];
    for (tag, o) in cases {
        let mut s = Session::new_part().unwrap();
        let (r, rim) = rod(&mut s, 8.);
        let (rod_volume, rod_timeline) = (only(&s).volume.unwrap(), s.info().timeline.len());
        let made = s.thread(Some(r), &rim, &o).map(|t| (t.pitch, only(&s).volume.unwrap())).map_err(|e| e.to_string());
        if made.is_err() {
            // The document is as before the call.
            assert_eq!((only(&s).volume.unwrap(), s.info().timeline.len()), (rod_volume, rod_timeline), "{tag}");
            clean(&s);
        }
        s.undo().unwrap();
        out.push((tag, made, rod_volume, s.info().timeline.len(), rod_timeline));
    }
    let get = |tag: &str| out.iter().find(|o| o.0 == tag).unwrap().1.clone();
    let refusal = |tag: &str| get(tag).unwrap_err();
    // The two plain threads build: pitch 1.25 and less material than the rod (external).
    for tag in ["m8", "custom"] {
        let o = out.iter().find(|o| o.0 == tag).unwrap();
        let (pitch, volume) = o.1.clone().unwrap();
        assert_eq!(pitch, 1.25, "{tag}");
        assert!(volume < o.2 - 100., "{tag}: {volume} of {}", o.2);
        assert_eq!(o.3, o.4, "{tag}: one undo takes back the thread");
    }
    // A refusal leaves no entry: the same undo takes back the rod's extrusion.
    for o in out.iter().filter(|o| o.1.is_err()) {
        assert_eq!(o.3 + 1, o.4, "{}", o.0);
    }
    // F-101: the server's own range for a custom angle, before the app's 5..170.
    for tag in ["angle 0.5", "angle 1", "angle 175"] {
        assert_eq!(
            refusal(tag),
            "invalid request: custom thread angle must be greater than 1 degree and at most 148.969026734014 degrees",
            "{tag}"
        );
    }
    // F-103: no silent replacement of a tiny pitch, no clamped radius.
    assert_eq!(refusal("pitch 1e-10"), "invalid request: thread pitch is below the native minimum; use 0 for standard pitch");
    for (tag, key, mm) in [("crest_r 0.3", "crest_r", "0.3"), ("crest_r 50", "crest_r", "50"), ("root_r 50", "root_r", "50")] {
        assert_eq!(
            refusal(tag),
            format!("invalid request: thread {key} {mm} mm would be clamped or dropped; choose a radius the profile can hold"),
            "{tag}"
        );
    }
    assert_eq!(
        refusal("depth 3"),
        "invalid request: thread profile depth plus fit is infeasible: native maximum depth 1.060881119636 mm including fit"
    );
    assert_eq!(
        refusal("buttress"),
        "invalid request: thread standard buttress is refused: native builds a symmetric 52 degree profile, not the 7/45 degree buttress"
    );
}

/// 0.1.1: an asymmetric chamfer whose reference face was not beside the edge silently kept the automatic side.
#[test]
fn f115_chamfer_reference_face_not_beside_the_edge() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 40., 30., 10.);
    let corner = Sel::And(
        Box::new(Sel::Along { dir: [0., 0., 1.], tol_deg: 1. }),
        Box::new(Sel::And(Box::new(Sel::Extreme { axis: Axis::X, max: true }), Box::new(Sel::Extreme { axis: Axis::Y, max: true }))),
    );
    let r = s.chamfer_ex(&Chamfer {
        body: None,
        edges: corner,
        dist: n(2.),
        d2: Some(n(4.)),
        angle: None,
        reference_face: Some(facing([-1., 0., 0.])),
        flip: false,
        name: None,
    });
    // The server refuses; the 0.2 kernel still ignores a named face that is not one of the edge's two
    // (`qymcad-occt/cpp/blend_tools.cpp:148-156` `qym_first_leg` keeps the automatic face).
    assert!(r.unwrap_err().to_string().contains("is not adjacent to selected edge"));
}

/// 0.1.1: a second face hole's wall could be split by its seam into two cylinder faces; RemoveFace of one half plus
/// the bottom rebuilt a different shape with no error.
#[test]
fn f125_second_hole_wall_faces_and_partial_remove_face() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 40., 40., 20.);
    let top = || Sel::And(Box::new(facing([0., 0., 1.])), Box::new(Sel::Extreme { axis: Axis::Z, max: true }));
    let mut h = hole(top(), 6., Some(n(8.)));
    h.offset = Some([n(-10.), n(0.)]);
    s.hole(&h).unwrap();
    let mut h2 = hole(top(), 6., Some(n(8.)));
    h2.offset = Some([n(10.), n(0.)]);
    let (second, _) = s.hole(&h2).unwrap();
    let walls = s.select(None, Element::Faces, &Sel::OfFeature { feature: second, role: None }).unwrap().1;
    let t = s.topology(None, false).unwrap();
    let kinds: Vec<_> = t.faces.iter().filter(|f| walls.contains(&f.id)).map(|f| f.kind).collect();
    let cyl: Vec<_> = t.faces.iter().filter(|f| walls.contains(&f.id) && f.kind == FaceKind::Cylinder).map(|f| f.id).collect();
    let bottom: Vec<_> = t.faces.iter().filter(|f| walls.contains(&f.id) && f.kind == FaceKind::Plane).map(|f| f.id).collect();
    let partial = if cyl.len() > 1 {
        Some(s.remove_face(None, &Sel::Ids(vec![cyl[0], bottom[0]]), None).map(|_| only(&s).volume).map_err(|e| e.to_string()))
    } else {
        None
    };
    // 0.2: the second hole's wall is one cylinder face (seam inside it), so half a wall cannot be picked.
    assert_eq!(kinds, [FaceKind::Cylinder, FaceKind::Plane]);
    assert!(partial.is_none());
}

fn walls() -> Sel {
    Sel::Union(vec![facing([1., 0., 0.]), facing([-1., 0., 0.]), facing([0., 1., 0.]), facing([0., -1., 0.])])
}

/// 0.1.1: −45° on the four walls of a 20×20×10 box about its bottom closed the top face: a pyramid of 1333.33, no error.
#[test]
fn f149_a_draft_that_closes_the_top_face() {
    let mut out = vec![];
    for flip in [false, true] {
        let mut s = Session::new_part().unwrap();
        block(&mut s, 20., 20., 10.);
        let r = s.draft(&Draft { body: None, faces: walls(), neutral: facing([0., 0., -1.]), angle: n(45.), flip, name: None });
        let faces = s.topology(None, false).unwrap().faces.len();
        out.push((flip, r.map(|_| (only(&s).volume, faces, s.info().errors.len())).map_err(|e| e.to_string())));
    }
    // 0.2: the widening lean builds (V = ∫(20 + 2z)² dz = 9333.33, 6 faces); the shrinking lean that would close the
    // top is refused by the app itself ("The faces cannot be tilted by 45°"), rolled back.
    close(out[0].1.as_ref().unwrap().0.unwrap(), 4000. + 4000. + 4000. / 3., 1e-6);
    assert_eq!(out[0].1.as_ref().unwrap().1, 6);
    assert!(out[1].1.as_ref().unwrap_err().contains("The faces cannot be tilted by 45°"), "{out:?}");
}

/// 0.1.1: Thicken with a negative thickness could build material on the far side of a solid; a curved neutral face
/// drafted about an averaged plane.
#[test]
fn f150_f151_negative_thicken_and_curved_neutral_are_refused() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 20., 20., 10.);
    let err = s.thicken(None, &facing([0., 0., 1.]), &n(-15.), None).unwrap_err().to_string();
    assert!(err.contains("thicken thickness must be positive"), "{err}");
    let mut s = Session::new_part().unwrap();
    s.primitive(&PrimitiveSpec::Cylinder { r: n(10.), h: n(20.) }, &Placement::Origin, None).unwrap();
    let err = s
        .draft(&Draft {
            body: None,
            faces: facing([0., 0., 1.]),
            neutral: Sel::Kind(SelectionKind::Cylinder),
            angle: n(5.),
            flip: false,
            name: None,
        })
        .unwrap_err()
        .to_string();
    assert!(err.contains("is not planar; QymCAD would tilt about an averaged plane"), "{err}");
}

/// The 20 × 16 × 10 ruled tube sheet of F-196/F-197/F-201: a surface loft between two rectangles.
fn tube(s: &mut Session) -> Id {
    let low = rect(s, &xy(), 0., 0., 20., 16.);
    let top = s.plane_offset_tilt(&xy(), &n(10.), &n(0.), &n(0.), &n(0.), None).unwrap().0;
    let high = rect(s, &PlaneRef::Plane(top), 0., 0., 20., 16.);
    let sections = vec![LoftSection { sketch: low, profile: None }, LoftSection { sketch: high, profile: None }];
    s.loft(&Loft { sections, ruled: true, op: Op::NewBody, target: None, surface: true, name: None }).unwrap().0
}

/// 0.1.1: shell of a sheet built a smaller sheet (F-196); chamfer with sheet boundary edges skipped them (F-197); a
/// cut with a sheet as A whose B missed reported success and B was gone (F-205); thicken follows the sheet's own normal
/// (F-201: +2 → 24 × 20 × 10, −2 → 20 × 16 × 10 for the low-first loft).
#[test]
fn f196_f197_f201_f205_sheet_tools() {
    let mut s = Session::new_part().unwrap();
    let sheet = tube(&mut s);
    let e1 = s.shell(Some(sheet), &facing([1., 0., 0.]), &n(1.), Side::Inward, None).unwrap_err().to_string();
    let e2 = s
        .chamfer_ex(&Chamfer {
            body: Some(sheet.into()),
            edges: Sel::Kind(SelectionKind::Line),
            dist: n(1.),
            d2: None,
            angle: None,
            reference_face: None,
            flip: false,
            name: None,
        })
        .unwrap_err()
        .to_string();
    let block_sk = rect(&mut s, &xy(), 100., 0., 20., 10.);
    let other = extrude(&mut s, block_sk, 10.);
    let e3 = s
        .body_boolean(&BodyBooleanOptions { a: sheet.into(), b: other.into(), op: BooleanOp::Cut, name: None, piece_names: None })
        .unwrap_err()
        .to_string();
    let mut boxes = vec![];
    for t in [2., -2.] {
        let mut s = Session::new_part().unwrap();
        let sheet = tube(&mut s);
        let r = s.thicken(Some(sheet.into()), &facing([-1., 0., 0.]), &n(t), None);
        boxes.push((t, r.map(|_| s.result_bodies().iter().map(|b| (b.sheet, b.bbox)).collect::<Vec<_>>()).map_err(|e| e.to_string())));
    }
    // The server refuses all three before the app is asked (what 0.2 itself builds: see the guard-off probes).
    assert!(e1.contains("QymCAD offers no shell on a sheet (FINDINGS F-196)"), "{e1}");
    assert!(e2.contains("QymCAD offers no chamfer on a sheet (FINDINGS F-197)"), "{e2}");
    assert!(e3.contains("QymCAD builds no result with a sheet as the boolean's body A"), "{e3}");
    // F-201 as in 0.1.1: +2 on the −x wall grows the whole tube outward (24 × 20 × 10), −2 inward (20 × 16 × 10); the
    // sheet stays beside the solid (0.2 thicken does not consume it).
    let solid = |i: usize| boxes[i].1.as_ref().unwrap().iter().find(|b| !b.0).unwrap().1;
    for (got, want) in
        solid(0).into_iter().zip([-12., -10., 0., 12., 10., 10.]).chain(solid(1).into_iter().zip([-10., -8., 0., 10., 8., 10.]))
    {
        close(got, want, 1e-6);
    }
    assert!(boxes.iter().all(|b| b.1.as_ref().unwrap().iter().any(|b| b.0)));
}

fn err<T>(r: Result<T>) -> String {
    match r {
        Ok(_) => "OK".into(),
        Err(e) => e.to_string(),
    }
}

/// 0.1.1: a descriptive edge query resolving to nothing went on as an empty list, and an empty list meant every edge.
#[test]
fn f025_an_empty_description_is_not_every_edge() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 20., 20., 10.);
    let e = err(s.fillet(None, &Sel::Kind(SelectionKind::Circle), &n(1.), None));
    // The server refuses an empty match itself (`native_features.rs:221`); what 0.2 does with an empty edge query is
    // left to the guard-off probe.
    assert!(e.contains("the edge selection matched no edge"), "{e}");
}

/// 0.1.1: `Largest` ranked edges by chord: on a Ø20 × 10 cylinder the seam was "largest", not the rims.
#[test]
fn f030_largest_edge_is_a_rim() {
    let mut s = Session::new_part().unwrap();
    s.primitive(&PrimitiveSpec::Cylinder { r: n(10.), h: n(10.) }, &Placement::Origin, None).unwrap();
    let ids = s.select(None, Element::Edges, &Sel::Largest).unwrap().1;
    let t = s.topology(None, false).unwrap();
    let kinds: Vec<_> = t.edges.iter().filter(|e| ids.contains(&e.id)).map(|e| e.kind).collect();
    // 0.2: the server ranks edges by true length (`selection.rs`); the app's `Largest` is faces by area only.
    assert_eq!(kinds, [EdgeKind::Circle, EdgeKind::Circle]);
}

/// 0.1.1: 100 000 "(" crashed the process (no recursion limit); 0.1.1 capped nesting at 256.
#[test]
fn f031_deep_expression_is_refused_without_a_crash() {
    let mut s = Session::new_part().unwrap();
    let mut out = vec![];
    for depth in [60, 300, 100_000] {
        let expr = format!("{}1{}", "(".repeat(depth), ")".repeat(depth));
        out.push((depth, err(s.param_set("x", &Num::Expr(expr)))));
    }
    // 0.2: the app refuses past 256 levels, no crash even at 100 000.
    assert_eq!(out[0].1, "OK");
    for (_, e) in &out[1..] {
        assert!(e.contains("The formula nests deeper than 256 levels"), "{e}");
    }
}

/// 0.1.1: a stored query ladder of 300 unions could not be saved (RON recursion limit).
/// 0.2: the server caps a selection at 512 parts; a 250-deep union (501 parts) passes it and the app refuses a stored
/// query of that depth at creation with its generic fault ("would break the document"); nothing is stored, so save and
/// open are clean.
/// Server: `shell` no longer stores the query: it resolves the description and keeps the faces as persistent picks, so
/// the same 250-deep union now builds (a 1 mm wall box, 1084 mm³), saves and opens with the same volume. A tool that
/// still stores the description (the edges of a fillet) meets the app's refusal as before, document unchanged; 256 deep
/// (513 parts) is refused by the server's cap.
#[test]
fn f032_a_wide_union_of_descriptions_saves_and_opens() {
    let ladder = |depth: usize| (0..depth).fold(facing([0., 0., 1.]), |acc, _| Sel::Union(vec![acc, facing([0., 0., 1.])]));
    // (timeline length, volume) of the one body.
    let state = |s: &Session| (s.info().timeline.len(), only(s).volume.unwrap());
    let mut s = Session::new_part().unwrap();
    block(&mut s, 20., 20., 10.);
    let path = crate::scratch::path("f032.qcad");
    let plain = state(&s);
    close(plain.1, 4000., 1e-6);

    // A shell on the top face given as a 250-deep union: built, stored as picks, saved and opened.
    let (_, _, storage) = s.shell_with_selection(None, &ladder(250), &n(1.), Side::Inward, None).unwrap();
    assert_eq!(storage, "picks");
    clean(&s);
    let shelled = state(&s);
    assert_eq!(shelled.0, plain.0 + 1);
    close(shelled.1, 20. * 20. * 10. - 18. * 18. * 9., 1e-6);
    assert_eq!(err(s.save_with_overwrite(Some(&path), false, false)), "OK");
    let (opened, _) = Session::open(&path).unwrap();
    clean(&opened);
    let reopened = state(&opened);
    assert_eq!(reopened.0, shelled.0);
    close(reopened.1, shelled.1, 1e-6);
    s.undo().unwrap();
    assert_eq!(state(&s), plain);

    // A fillet whose edges are the edges_of a 250-deep union of `facing`: since round D3 (D3-9) a selection with facing
    // is stored as the picks it found, so the fillet is built, saved and opened (it was the stored description, which
    // the app refused: "The change is not made: it would break the document (one fault)...").
    let edges = Sel::EdgesOf(Box::new(ladder(250)));
    let (_, _, storage) = s.fillet_body(None, &edges, &n(1.), None).unwrap();
    assert_eq!(storage, "picks");
    clean(&s);
    let filleted = state(&s);
    assert_eq!(filleted.0, plain.0 + 1);
    assert!(filleted.1 < plain.1, "{filleted:?}");
    assert_eq!(err(s.save_with_overwrite(Some(&path), false, false)), "OK");
    let (opened, _) = Session::open(&path).unwrap();
    clean(&opened);
    assert_eq!(state(&opened).0, filleted.0);
    close(state(&opened).1, filleted.1, 1e-6);
    s.undo().unwrap();
    assert_eq!(state(&s), plain);

    // One level more is past the server's own cap (2 * 256 + 1 parts), whatever the tool.
    let e = err(s.shell(None, &ladder(256), &n(1.), Side::Inward, None));
    assert_eq!(e, "invalid request: selection has 513 parts, at most 512: use ids or a broader description");
    assert_eq!(state(&s), plain);
}

/// 0.1.1: arrays had no size limit upstream (0.1.1 added a native cap of 10 000).
/// 0.2: the app's own cap is 10 000 copies on creation and on a parameter edit.
/// Server: refuses a count over 1000 itself, on creation and on an edit through a parameter, before the app; the
/// document stays as it was.
#[test]
fn f033_array_counts_past_the_limits() {
    let mut s = Session::new_part().unwrap();
    s.primitive(&PrimitiveSpec::Cylinder { r: n(1.), h: n(2.) }, &Placement::Origin, None).unwrap();
    // (timeline length, number of bodies, their total volume)
    let state =
        |s: &Session| (s.info().timeline.len(), s.result_bodies().len(), s.result_bodies().iter().map(|b| b.volume.unwrap()).sum::<f64>());
    let cylinder = 2. * PI;
    let single = state(&s);
    assert_eq!(single.0, 1);
    close(single.2, cylinder, 1e-9);
    for count in [1001., 10001.] {
        let row = ArrayDir { dx: n(3.), dy: n(0.), dz: n(0.), count: n(count) };
        assert_eq!(
            err(s.linear_array(None, &row, None, None)),
            format!("invalid request: count must be a whole number from 1 to 1000, got {count}")
        );
        assert_eq!(state(&s), single, "{count}");
    }
    // A parameter that grows a small array past the limit.
    s.param_set("c", &n(3.)).unwrap();
    s.linear_array(None, &ArrayDir { dx: n(3.), dy: n(0.), dz: n(0.), count: Num::Expr("c".into()) }, None, None).unwrap();
    let array = state(&s);
    assert_eq!((array.0, array.1), (2, 1));
    close(array.2, 3. * cylinder, 1e-9);
    assert_eq!(err(s.param_set("c", &n(20000.))), "invalid request: 20000 copies; an array makes at most 1000");
    // The refused edit changed nothing: the parameter, the three copies, and no history entry was added (one undo
    // takes back the array, not the edit).
    assert_eq!(state(&s), array);
    assert_eq!(s.info().params.iter().find(|p| p.name == "c").unwrap().value, Some(3.));
    s.undo().unwrap();
    assert_eq!(state(&s), single);
}

/// 0.1.1: a parameter named `e`, `pi` or `tau` was shadowed by the constant (0.1.1 refused the names).
#[test]
fn f039_constant_names_are_refused_as_parameters() {
    let mut s = Session::new_part().unwrap();
    let out: Vec<_> = ["e", "pi", "tau", "PI"].iter().map(|name| (*name, err(s.param_set(name, &n(8.))))).collect();
    // 0.2: the app refuses the constant names (`IdentError::Constant`, reworded by `params.rs:82`); `PI` is a name.
    for (name, e) in &out[..3] {
        assert!(e.contains(&format!("`{name}` is a built-in constant")), "{e}");
    }
    assert_eq!(out[3].1, "OK");
}

/// 0.1.1: corner signs needed local face geometry (no concave/convex query): an L profile's inner corner.
#[test]
fn f053_concave_and_convex_edges_of_an_l() {
    let mut s = Session::new_part().unwrap();
    let sk = s.sketch_create(&plane(BaseName::XZ), None).unwrap();
    poly(&mut s, sk, json!([[0, 0], [20, 0], [20, 5], [5, 5], [5, 20], [0, 20]]));
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"new_body","direction":"reverse"})).unwrap()).unwrap();
    let concave = s.select(None, Element::Edges, &Sel::Concave).unwrap().1.len();
    let convex = s.select(None, Element::Edges, &Sel::Convex).unwrap().1.len();
    let body = only(&s).body_id();
    let note = s.corner_note(body, &Sel::Concave).unwrap();
    // 0.2: the kernel's own junction lean: 1 concave, 17 convex edges of the 18, no uncertain corner.
    assert_eq!((concave, convex, note), (1, 17, None));
}

/// 0.1.1: a fillet seed propagated along its tangent chain (kernel contours), beyond the picked edges.
#[test]
fn f064_a_fillet_on_one_edge_of_a_rounded_outline() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 40., 30., 10.);
    s.fillet(None, &Sel::Along { dir: [0., 0., 1.], tol_deg: 1. }, &n(5.), None).unwrap();
    let before = only(&s).volume.unwrap();
    let one = Sel::And(Box::new(Sel::Extreme { axis: Axis::Z, max: true }), Box::new(Sel::Extreme { axis: Axis::X, max: true }));
    let picked = s.select(None, Element::Edges, &one).unwrap().1.len();
    let r = s.fillet(None, &one, &n(1.), None).map(|(id, _)| id);
    let faces = s.topology(None, false).unwrap().faces.len();
    // 0.2 with this server: one straight top edge picked, the R1 runs round the whole tangent chain of the top outline
    // (removed (1 − π/4)·L with L ≈ 131 mm): the server lays `EdgeReach::TangentChain` (`native_features.rs:267`).
    r.unwrap();
    assert_eq!((picked, faces), (1, 18));
    let removed = before - only(&s).volume.unwrap();
    // One edge alone would remove (1 − π/4)·20 = 4.3; the whole loop (100 straight + 31.4 round) about 28.
    assert!((27.0..28.5).contains(&removed), "{removed}");
}

/// 0.1.1: R15 on the four vertical edges of a 20 mm cube built overlapping blends (4363.25 mm³), no error.
#[test]
fn f074_a_fillet_too_big_for_its_neighbours() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 20., 20., 20.);
    let e = err(s.fillet(None, &Sel::Along { dir: [0., 0., 1.], tol_deg: 1. }, &n(15.), None));
    // 0.2: the app refuses it itself, naming the largest radius the edges take.
    assert!(e.contains("A fillet of 15 mm does not take on 4 edges: the largest radius they take is 10 mm"), "{e}");
    close(only(&s).volume.unwrap(), 8000., 1e-6);
}

/// 0.1.1: split pieces on the same side were ordered by their box centre: an edit could swap their ids.
/// 0.2: still ordered by place; an edit that swaps two same-side pieces moves their slots, the app builds it and
/// warns of nothing (F-100 is alive in the app).
/// Server: refuses such an edit and rolls it back, naming the pieces; the document stays as it was.
#[test]
fn f100_same_side_split_pieces_keep_their_slots_over_an_edit() {
    let mut s = Session::new_part().unwrap();
    s.param_set("r", &n(22.)).unwrap();
    let base = rect(&mut s, &xy(), 0., 5., 20., 10.);
    let stock = extrude(&mut s, base, 10.);
    for (cx, cy, h) in [(n(-8.), n(15.), n(10.)), (n(8.), Num::Expr("(r+10)/2".into()), Num::Expr("r-10".into()))] {
        let sk = s.sketch_create(&xy(), None).unwrap();
        s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":cx,"cy":cy,"w":4,"h":h})).unwrap()).unwrap();
        s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"add"})).unwrap()).unwrap();
    }
    let _ = stock;
    let merged = s.result_bodies();
    let node = match merged[..] {
        [ref b] => match b.body_id() {
            BodyId::Node(id) => id,
            other => panic!("{other:?}"),
        },
        ref all => panic!("F100 {:?}", all.iter().map(|b| (b.body_id(), b.bbox)).collect::<Vec<_>>()),
    };
    let r = s
        .split(&SplitOptions { body: Some(node.into()), plane: plane(BaseName::XZ), offset: n(15.), name: None, piece_names: None })
        .unwrap();
    let right = |s: &Session| s.result_bodies().iter().filter(|b| b.bbox[0] > 0. && b.bbox[1] > 14.).map(|b| b.slot).collect::<Vec<_>>();
    // (timeline length, per body: slot, box and volume) and the parameter, to compare the document before and after.
    let state = |s: &Session| {
        let bodies: Vec<_> = s.result_bodies().iter().map(|b| (b.body_id(), b.slot, b.bbox, b.volume)).collect();
        let r = s.info().params.iter().find(|p| p.name == "r").unwrap().value;
        (s.info().timeline.len(), bodies, r)
    };
    assert_eq!((r.pieces.len(), right(&s)), (3, vec![2]));
    let before = state(&s);
    assert_eq!(before.2, Some(22.));
    let e = err(s.param_set("r", &n(18.)));
    let feature = r.feature;
    assert_eq!(
        e,
        "the model did not rebuild (operation rolled back): split piece identity would change or is ambiguous for \
         `Split body 1 2` ({\"node\":%F,\"slot\":1}), `Split body 1 3` ({\"node\":%F,\"slot\":2}); recreate the split for this change"
            .replace("%F", &feature.to_string())
    );
    // Nothing changed: the same pieces in the same slots, r still 22, the right leg's top still slot 2, and no history
    // entry was added (one undo takes back the split, leaving the merged body).
    assert_eq!(state(&s), before);
    assert_eq!(right(&s), vec![2]);
    clean(&s);
    s.undo().unwrap();
    assert_eq!(s.result_bodies().len(), 1);
    assert_eq!(s.result_bodies()[0].bbox, merged[0].bbox);
}

/// The U-shaped body of F-100 (legs `r - 10` and 10 tall on a 20 x 10 base) split at y 15 into three pieces: the split
/// feature and the last operation before it.
fn split_u_body(s: &mut Session) -> (Id, Id) {
    s.param_set("r", &n(22.)).unwrap();
    let base = rect(s, &xy(), 0., 5., 20., 10.);
    extrude(s, base, 10.);
    let mut last = 0;
    for (cx, cy, h) in [(n(-8.), n(15.), n(10.)), (n(8.), Num::Expr("(r+10)/2".into()), Num::Expr("r-10".into()))] {
        let sk = s.sketch_create(&xy(), None).unwrap();
        s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":cx,"cy":cy,"w":4,"h":h})).unwrap()).unwrap();
        last = s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"add"})).unwrap()).unwrap().0;
    }
    let node = match only(s).body_id() {
        BodyId::Node(id) => id,
        other => panic!("{other:?}"),
    };
    let r = s
        .split(&SplitOptions { body: Some(node.into()), plane: plane(BaseName::XZ), offset: n(15.), name: None, piece_names: None })
        .unwrap();
    assert_eq!(r.pieces.len(), 3);
    (r.feature, last)
}

/// D3-7 (R6-4): an edit made while the split stands past the rollback marker, or is switched off, is checked by
/// nobody (the split is in neither snapshot); the split coming back is then checked against the pieces it had when
/// last checked. `r` 22 → 18 swaps the two pieces above the plane (F-100): the return is refused, the document as it
/// was; an edit that keeps them in place comes back.
#[test]
fn d3_7_a_split_coming_back_after_an_edit_is_checked_against_its_last_pieces() {
    let mut s = Session::new_part().unwrap();
    let (split, last) = split_u_body(&mut s);
    let slots = |s: &Session| s.result_bodies().iter().map(|b| (b.slot, b.bbox)).collect::<Vec<_>>();
    let pieces = slots(&s);
    s.history_rollback(Some(last), None).unwrap();
    s.param_set("r", &n(18.)).unwrap();
    let inactive = slots(&s);
    let e = err(s.history_rollback(None, Some("end")));
    assert!(e.contains("split piece identity would change or is ambiguous for"), "{e}");
    assert!(e.contains("recreate the split for this change"), "{e}");
    assert_eq!(slots(&s), inactive, "the marker stays before the split");
    // Back to 22, the split comes back with the pieces it had.
    s.param_set("r", &n(22.)).unwrap();
    s.history_rollback(None, Some("end")).unwrap();
    assert_eq!(slots(&s), pieces);
    // Switched off, edited and switched on: the same rule.
    s.feature_suppress(split, true).unwrap();
    s.param_set("r", &n(18.)).unwrap();
    let e = err(s.feature_suppress(split, false));
    assert!(e.contains("recreate the split for this change"), "{e}");
    s.param_set("r", &n(24.)).unwrap();
    s.feature_suppress(split, false).unwrap();
    clean(&s);
    assert_eq!(s.result_bodies().len(), 3);
}

/// D3-8 (R6-8): a block 10 tall split at z = 2 by a parameter, moved to z = 8: the piece below stays below and the
/// piece above stays above. The overlap of the boxes alone (2 + 2 against 0 + 6) called that a swap; the side of the
/// plane is compared first.
#[test]
fn d3_8_a_split_plane_moved_through_the_body_keeps_its_two_sides() {
    let mut s = Session::new_part().unwrap();
    s.param_set("z", &n(2.)).unwrap();
    block(&mut s, 20., 20., 10.);
    let node = match only(&s).body_id() {
        BodyId::Node(id) => id,
        other => panic!("{other:?}"),
    };
    s.split(&SplitOptions {
        body: Some(node.into()),
        plane: plane(BaseName::XY),
        offset: Num::Expr("z".into()),
        name: None,
        piece_names: None,
    })
    .unwrap();
    let heights = |s: &Session| s.result_bodies().iter().map(|b| (b.slot, b.bbox[2], b.bbox[5])).collect::<Vec<_>>();
    assert_eq!(heights(&s), vec![(0, 0., 2.), (1, 2., 10.)]);
    s.param_set("z", &n(8.)).unwrap();
    assert_eq!(heights(&s), vec![(0, 0., 8.), (1, 8., 10.)]);
    clean(&s);
}

/// 0.1.1: extrude `down` took abs, dropped values ≤ 1e-9; the server checked it on every edit.
#[test]
fn f111_two_sided_down_after_a_parameter_edit() {
    let mut s = Session::new_part().unwrap();
    s.param_set("d", &n(2.)).unwrap();
    let sk = rect(&mut s, &xy(), 0., 0., 10., 6.);
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":7,"down":"d","op":"new_body"})).unwrap()).unwrap();
    let mut out = vec![(2., Ok(only(&s).bbox))];
    for d in [-1., 1e-12] {
        out.push((d, s.param_set("d", &n(d)).map(|_| only(&s).bbox).map_err(|e| e.to_string())));
    }
    // 0.2: lengths are signed: down −1 after an edit gives z 1..7 with no error, as the server's instructions say
    // (both lengths stay signed on later edits); 1e-12 is refused by the app ("zero is no value here").
    assert_eq!(out[1].1.as_ref().unwrap(), &[-5., -3., 1., 5., 3., 7.]);
    assert!(out[2].1.as_ref().unwrap_err().contains("zero is no value here"));
}

/// 0.1.1: a split_face plane taken from a face stayed at its creation place after the face was gone, green.
#[test]
fn f190_a_plane_face_that_disappears() {
    // One body: a 20 × 20 × 10 block with a w × w × 10 box on top; the block's top face (around the box) is the plane.
    let mut s = Session::new_part().unwrap();
    s.param_set("w", &n(10.)).unwrap();
    block(&mut s, 20., 20., 10.);
    let up = s.plane_offset_tilt(&xy(), &n(10.), &n(0.), &n(0.), &n(0.), None).unwrap().0;
    let sk = s.sketch_create(&PlaneRef::Plane(up), None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(json!({"cx":0,"cy":0,"w":"w","h":"w"})).unwrap()).unwrap();
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":10,"op":"add"})).unwrap()).unwrap();
    let body = only(&s).body_id();
    let t = s.topology(Some(body), false).unwrap();
    let ring = t.faces.iter().find(|f| f.normal == Some([0., 0., 1.]) && (f.centroid[2] - 10.).abs() < 1e-6).unwrap().id;
    let r = s.split_face(&SplitFaceOptions { body: Some(body), plane: PlaneRef::Face { body, face: ring }, offset: n(-5.), name: None });
    let made = r.map(|r| (r.feature, s.topology(None, false).unwrap().faces.len())).map_err(|e| e.to_string());
    let edit = err(s.param_set("w", &n(30.)));
    // 0.2 builds the edit (the plane's face is gone) and the pieces get other names: the server's F-188 check refuses
    // it and rolls back. What the app does without that check: the guard-off probe.
    assert_eq!(made.unwrap().1, 15);
    assert!(edit.contains("the edit makes this split cut another set of faces"), "{edit}");
    close(only(&s).volume.unwrap(), 5000., 1e-6);
}

/// Part "src" (active): a 20 × 20 × 10 block, then a 10 × 10 pocket 5 deep; the block and pocket node ids.
fn src_part(s: &mut Session) -> (Id, Id, Id) {
    let part = s.info().active_component.unwrap();
    s.rename(RenameTarget::Part(part), "src").unwrap();
    let sk = rect(s, &xy(), 0., 0., 20., 20.);
    let base = extrude(s, sk, 10.);
    let top = s.plane_offset_tilt(&xy(), &n(10.), &n(0.), &n(0.), &n(0.), None).unwrap().0;
    let pk = rect(s, &PlaneRef::Plane(top), 0., 0., 10., 10.);
    let pocket = s.extrude(&serde_json::from_value(json!({"sketch":pk,"height":5,"op":"cut","direction":"reverse"})).unwrap()).unwrap().0;
    (part, base, pocket)
}
fn part_volumes(s: &Session) -> Vec<(Option<Id>, Option<f64>)> {
    s.info().bodies.iter().map(|b| (b.owner_part, b.volume.map(|v| v.round()))).collect()
}

/// 0.1.1: a PartInstance copied only the active body of a multi-body Part (F-146); a clone made under a rollback bar
/// missed the source's later features (F-152); suppressing the source's base left the clone's old body (F-153).
#[test]
fn f146_f152_f153_clones() {
    let mut s = Session::new_part().unwrap();
    let (_, _, _) = src_part(&mut s);
    let sk = rect(&mut s, &xy(), 50., 0., 10., 10.);
    extrude(&mut s, sk, 10.);
    let multi = s.part_instance(&PartRef::Name("src".into()), "clone", None, None).map(|_| part_volumes(&s)).map_err(|e| e.to_string());
    let mut s = Session::new_part().unwrap();
    let (_, base, pocket) = src_part(&mut s);
    s.history_rollback(Some(base), None).unwrap();
    let under_bar = s
        .part_instance(&PartRef::Name("src".into()), "clone", Some([50., 0., 0.]), None)
        .map(|_| part_volumes(&s))
        .map_err(|e| e.to_string());
    let forward = s.history_rollback(None, Some("end")).map(|_| part_volumes(&s)).map_err(|e| e.to_string());
    let mut s = Session::new_part().unwrap();
    let (_, base, _) = src_part(&mut s);
    s.part_instance(&PartRef::Name("src".into()), "clone", Some([50., 0., 0.]), None).unwrap();
    let suppressed =
        s.feature_suppress(base, true).map(|_| (part_volumes(&s), s.info().errors.len(), s.info().warnings)).map_err(|e| e.to_string());
    let _ = pocket;
    // F-146 fixed: the clone repeats both bodies of its source.
    let multi = multi.unwrap();
    let clone_part = multi.last().unwrap().0;
    assert_eq!(multi.iter().filter(|b| b.0 == clone_part).count(), 2, "{multi:?}");
    // F-152 fixed: rolled forward, the clone made under the bar has the source's later pocket (4000 − 500).
    under_bar.unwrap();
    assert_eq!(forward.unwrap().iter().map(|b| b.1).collect::<Vec<_>>(), [Some(3500.), Some(3500.)]);
    // F-153 fixed: with the source's base suppressed the clone has no body either (no stale body), no error.
    let (bodies, errors, _) = suppressed.unwrap();
    assert_eq!((bodies.len(), errors), (0, 0));
}

/// 0.1.1: deleting a Part left its joints' formulas and the other side's connector (F-155); under an active rollback
/// it slid the bar (F-156).
#[test]
fn f155_f156_part_delete_with_a_joint_and_under_a_bar() {
    let mut s = Session::new_part().unwrap();
    s.param_set("a", &n(-45.)).unwrap();
    let (side, leaf) = super::golden_stage7_hinge::door(&mut s);
    let ea = s
        .topology(Some(BodyId::Node(side)), false)
        .unwrap()
        .edges
        .into_iter()
        .find(|e| (e.mid[0] - 10.).abs() < 1e-6 && (e.mid[1] + 200.).abs() < 1e-6)
        .unwrap()
        .id;
    let eb = s
        .topology(Some(BodyId::Node(leaf)), false)
        .unwrap()
        .edges
        .into_iter()
        .find(|e| (e.mid[0] + 200.).abs() < 1e-6 && (e.mid[1] - 9.).abs() < 1e-6)
        .unwrap()
        .id;
    s.joint_create(&JointCreate {
        name: None,
        kind: AssemblyJointKind::Revolute,
        a: JointAnchor::edge(BodyId::Node(side), Sel::Ids(vec![ea])),
        b: JointAnchor::edge(BodyId::Node(leaf), Sel::Ids(vec![eb])),
        mode: JointMode::AsBuilt,
        axis: None,
        offset: None,
        angle: Some(Num::Expr("a".into())),
        limits: None,
    })
    .unwrap();
    let before = s.assembly_info();
    let gone = err(s.part_delete(&PartRef::Name("door".into())));
    let after = s.assembly_info();
    // F-155 fixed: the joint, both connectors and the joint's formula go with the Part; the parameter stays.
    assert_eq!(gone, "OK");
    let count = |v: &serde_json::Value, k: &str| v[k].as_array().unwrap().len();
    assert_eq!((count(&before, "connectors"), count(&before, "joints")), (2, 1));
    assert_eq!((count(&after, "connectors"), count(&after, "joints")), (0, 0));
    assert!(s.named_dimensions().is_empty());
    assert_eq!(s.params().len(), 1);
    // F-156: a second Part, the bar after the first Part's first node, then delete the second Part.
    let mut s = Session::new_part().unwrap();
    let (_, base, _) = src_part(&mut s);
    s.part_new("other").unwrap();
    let sk = rect(&mut s, &xy(), 60., 0., 10., 10.);
    extrude(&mut s, sk, 10.);
    s.part_select(&PartRef::Name("src".into())).unwrap();
    s.history_rollback(Some(base), None).unwrap();
    let bar = s.info().rollback;
    let gone = err(s.part_delete(&PartRef::Name("other".into())));
    // F-156 fixed: the bar stays after the src Part's first node.
    assert_eq!(gone, "OK");
    assert!(bar.is_some());
    assert_eq!(format!("{bar:?}"), format!("{:?}", s.info().rollback));
}

/// The stage 7 door on an as-built hinge driven by `angle`; the leaf's body id.
fn hinged(s: &mut Session, angle: Num, limits: Option<JointLimits>) -> Id {
    let (side, leaf) = super::golden_stage7_hinge::door(s);
    let edge = |s: &mut Session, body: Id, x: f64, y: f64| {
        s.topology(Some(BodyId::Node(body)), false)
            .unwrap()
            .edges
            .into_iter()
            .find(|e| (e.mid[0] - x).abs() < 1e-6 && (e.mid[1] - y).abs() < 1e-6)
            .unwrap()
            .id
    };
    let (ea, eb) = (edge(s, side, 10., -200.), edge(s, leaf, -200., 9.));
    s.joint_create(&JointCreate {
        name: None,
        kind: AssemblyJointKind::Revolute,
        a: JointAnchor::edge(BodyId::Node(side), Sel::Ids(vec![ea])),
        b: JointAnchor::edge(BodyId::Node(leaf), Sel::Ids(vec![eb])),
        mode: JointMode::AsBuilt,
        axis: None,
        offset: None,
        angle: Some(angle),
        limits,
    })
    .unwrap();
    leaf
}
fn joint0(s: &Session) -> serde_json::Value {
    s.assembly_info()["joints"][0].clone()
}

/// 0.1.1: a feature that consumed the anchored body (a fillet on the leaf) left the joint on the old body's edge.
#[test]
fn f160_a_fillet_on_the_hinged_leaf_keeps_the_joint() {
    let mut s = Session::new_part().unwrap();
    hinged(&mut s, n(-45.), None);
    let before = joint0(&s);
    let leaf = s.info().bodies.iter().find(|b| b.name == "leaf").unwrap().body_id();
    let anchored =
        Sel::Ids(vec![serde_json::from_value::<String>(before["b"]["edge"][0].clone()).unwrap().parse::<u64>().map(TopoId).unwrap()]);
    let r = err(s.fillet_body(Some(leaf), &anchored, &n(2.), None).map(|_| ()));
    let after = joint0(&s);
    // 0.2: a fillet on the anchored edge itself builds; the joint still "holds" at −45° on its anchor's old body id and
    // edge name, healthy, no warning. Which geometry the anchor now stands on is not established by this probe.
    assert_eq!(r, "OK");
    assert_eq!(before, after);
    assert_eq!((after["state"].clone(), s.assembly_info()["healthy"].clone()), (json!("holds"), json!(true)));
}

/// 0.1.1: a ticked-off limit kept its formula dormant (F-164); a revolute read wraps to (−180, 180] (F-158).
#[test]
fn f158_f164_limits_off_and_wrapped_angles() {
    let mut s = Session::new_part().unwrap();
    s.param_set("lo", &n(-100.)).unwrap();
    hinged(&mut s, n(-45.), Some(JointLimits { min: Some(Num::Expr("lo".into())), max: Some(n(0.)) }));
    let j = JointRef::Name("Revolute 1".into());
    let with = joint0(&s);
    let off = err(s.joint_limits(&j, None, &LimitEdit::Clear, &LimitEdit::Keep));
    let cleared = joint0(&s);
    let lo = err(s.param_set("lo", &n(-30.)));
    let after = joint0(&s);
    let wrap = err(s.joint_set_slot(&j, JointSlot::Angle, Some(&n(190.)), false));
    let limit = err(s.joint_limits(&j, None, &LimitEdit::Set(n(-200.)), &LimitEdit::Keep));
    // F-164: the server's Clear drops the bound and its formula (no dormant formula left, the report has a
    // `dormant_limit_formulas` field); a later edit of `lo` changes nothing. The GUI tick itself is not reproduced.
    assert_eq!((with["limit_formulas"].clone(), with["limit_min"][0].clone()), (json!({"min":"lo"}), json!(-100.0)));
    assert_eq!((off.as_str(), lo.as_str()), ("OK", "OK"));
    for j in [&cleared, &after] {
        assert_eq!(
            (j["limit_formulas"].clone(), j["dormant_limit_formulas"].clone(), j["limit_min"][0].clone()),
            (json!({}), json!({}), json!(null))
        );
    }
    // F-158: the server keeps the 0.1.1 rule (drives and limits in (−180, 180]).
    for e in [wrap, limit] {
        assert!(e.contains("is outside (-180, 180] degrees") && e.contains("(F-158)"), "{e}");
    }
}

/// 0.1.1: a patch over two boundaries spanned one and dropped the other with no error. 0.2 still does: with the
/// server's check taken out (stage 8 probe, not kept) the 8 edges of a shelled box's top (outer 40 × 30 and inner
/// 36 × 26 rims) gave a green sheet of 1200 mm² = the outer rim only. The server refuses.
#[test]
fn f199_a_patch_over_two_rims_is_refused() {
    let mut s = Session::new_part().unwrap();
    block(&mut s, 40., 30., 10.);
    s.shell(None, &facing([0., 0., 1.]), &n(2.), Side::Inward, None).unwrap();
    let rims = Sel::EdgesOf(Box::new(Sel::And(Box::new(facing([0., 0., 1.])), Box::new(Sel::Extreme { axis: Axis::Z, max: true }))));
    let ids = s.select(None, Element::Edges, &rims).unwrap().1;
    assert_eq!(ids.len(), 8);
    let e = err(s.patch(None, &Sel::Ids(ids), false, None));
    assert!(e.contains("make 2 separate boundaries"), "{e}");
}

/// 0.1.1: deleting a datum axis turned its consumers about another axis (revolve → sketch axis, array → world Z).
#[test]
fn f173_deleting_the_axis_under_a_circular_array() {
    let mut s = Session::new_part().unwrap();
    let sk = rect(&mut s, &xy(), 40., 0., 4., 4.);
    extrude(&mut s, sk, 4.);
    let (axis, _) = s.datum_axis(&AxisSpec::Manual { origin: [30., 0., 0.], dir: [0., 0., 1.] }, None).unwrap();
    s.circular_array(None, &n(4.), &n(360.), Some(&AxisRef::Datum(axis.id)), None).unwrap();
    let plain = err(s.feature_delete(axis.id, false));
    // The server refuses a plain delete of an axis with consumers (cascade deletes them with it); what 0.2 itself does
    // with a consumer whose axis is gone is not reached here.
    assert!(plain.contains("has dependents: Circular pattern 1") && plain.contains("cascade=true"), "{plain}");
}

/// 0.1.1: the app's pre-check of a Split faces plane measured in world, the build cut in the body's local frame.
#[test]
fn f194_split_face_on_a_placed_part_cuts_at_the_local_offset() {
    let mut s = Session::new_part().unwrap();
    s.part_new("lifted").unwrap();
    block(&mut s, 20., 20., 10.);
    s.part_place(&PartRef::Name("lifted".into()), [0., 0., 100.], None).unwrap();
    let r = s.split_face(&SplitFaceOptions { body: None, plane: xy(), offset: n(5.), name: None });
    let t = s.topology(None, false).unwrap();
    let mid_z: std::collections::BTreeSet<i64> = t.edges.iter().map(|e| e.mid[2].round() as i64).collect();
    // 0.2: the app's trial and the build agree in the Part's local frame: XY at 5 cuts the four walls at local z = 5
    // (6 → 10 faces) of a Part placed at world z 100..110.
    assert_eq!(r.map(|r| (r.faces.before, r.faces.after)).unwrap(), (6, 10));
    assert_eq!(mid_z.into_iter().collect::<Vec<_>>(), [0, 3, 5, 8, 10]);
    assert_eq!(only(&s).bbox_world, [-10., -10., 100., 10., 10., 110.]);
}
