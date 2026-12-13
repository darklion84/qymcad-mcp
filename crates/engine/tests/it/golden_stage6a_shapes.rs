//! Stage 6a sweep, loft and thread on the real kernel with the 0.1.1 golden numbers: closed-form volumes read from the
//! session, refusals with rollback, undo, feature_delete, dimensions and save/open with the next parameter edit.

use super::golden_stage4a_body::{close, snap, xy};
use super::golden_stage6a_faces::{lifecycle_here, refused_here};
use qymcad_engine::*;
use serde_json::json;
use std::f64::consts::PI;

fn e(s: &str) -> Num {
    Num::Expr(s.into())
}
fn v(x: f64) -> Num {
    x.into()
}
fn rect(s: &mut Session, plane: &PlaneRef, spec: serde_json::Value) -> Id {
    let sk = s.sketch_create(plane, None).unwrap();
    s.sketch_rectangle(sk, &serde_json::from_value(spec).unwrap()).unwrap();
    sk
}
fn line(s: &mut Session, sk: Id, spec: serde_json::Value) {
    s.sketch_line(sk, &serde_json::from_value(spec).unwrap()).unwrap();
}
fn plane_at(s: &mut Session, dist: Num) -> PlaneRef {
    PlaneRef::Plane(s.plane_offset_tilt(&xy(), &dist, &v(0.), &v(0.), &v(0.), None).unwrap().0)
}
fn sweep(sketch: Id, path: SweepPath, op: Op) -> Sweep {
    Sweep { sketch, profiles: None, path, op, target: None, name: None }
}
fn sections(sketches: &[Id]) -> Vec<LoftSection> {
    sketches.iter().map(|&sketch| LoftSection { sketch, profile: None }).collect()
}

/// The last body read from the session has volume `want`.
fn last_volume(s: &Session, want: f64, tol: f64) {
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
    close(s.result_bodies().last().unwrap().volume.unwrap(), want, tol);
}

/// Save, open: the same bodies and named dimensions; the same parameter edit on both gives `want` on both.
fn reopened(s: &mut Session, tag: &str, param: &str, value: f64, want: f64, tol: f64) {
    let path = crate::scratch::path(&format!("stage6a-{tag}.qcad"));
    s.save_with_overwrite(Some(&path), false, false).unwrap();
    let (mut opened, rebuild) = Session::open(&path).unwrap();
    assert!(rebuild.errors.is_empty(), "{tag}: {:?}", rebuild.errors);
    assert_eq!(format!("{:?}", opened.named_dimensions()), format!("{:?}", s.named_dimensions()), "{tag}");
    assert_eq!(opened.result_bodies().len(), s.result_bodies().len(), "{tag}");
    close(opened.result_bodies().last().unwrap().volume.unwrap(), s.result_bodies().last().unwrap().volume.unwrap(), 1e-6);
    s.param_set(param, &value.into()).unwrap();
    opened.param_set(param, &value.into()).unwrap();
    last_volume(s, want, tol);
    last_volume(&opened, want, tol);
}

/// A W×W square at x = 7 on XY swept up a line of length L on XZ: V = W²·L, x from 7 − W/2 to 7 + W/2.
#[test]
fn a_straight_sweep_is_a_prism_that_follows_its_profile_and_path() {
    let mut s = Session::new_part().unwrap();
    s.param_set("W", &v(4.)).unwrap();
    s.param_set("L", &v(40.)).unwrap();
    let profile = rect(&mut s, &xy(), json!({"cx":7,"cy":0,"w":"W","h":"W"}));
    let path = s.sketch_create(&PlaneRef::Base(BaseName::XZ), None).unwrap();
    line(&mut s, path, json!({"x1":0,"y1":0,"x2":0,"y2":"L"}));
    let before = snap(&s);
    let (feature, _) = s.sweep(&sweep(profile, SweepPath::Sketch { sketch: path, profile: None }, Op::Add)).unwrap();
    last_volume(&s, 640., 1e-6);
    let bb = s.result_bodies()[0].bbox;
    close(bb[0], 5., 1e-3);
    close(bb[3], 9., 1e-3);
    lifecycle_here(&mut s, feature, &before);
    reopened(&mut s, "sweep-straight", "L", 50., 800., 1e-6);
    s.param_set("W", &v(5.)).unwrap();
    last_volume(&s, 25. * 50., 1e-6);
}

/// A circle r 2 centred at (R, 0) on XZ swept a quarter turn about Z along an arc of radius R: Pappus πr²·R·θ.
#[test]
fn a_sweep_along_an_arc_obeys_pappus() {
    let mut s = Session::new_part().unwrap();
    s.param_set("R", &v(20.)).unwrap();
    let profile = s.sketch_create(&PlaneRef::Base(BaseName::XZ), None).unwrap();
    s.sketch_circle(profile, &e("R"), &v(5.), &v(4.), false).unwrap();
    let path = s.sketch_create(&xy(), None).unwrap();
    s.sketch_arc(path, &serde_json::from_value(json!({"cx":0,"cy":0,"r":"R","start_angle":0,"end_angle":90})).unwrap()).unwrap();
    let pappus = |r_big: f64| PI * 4. * r_big * PI / 2.;
    s.sweep(&sweep(profile, SweepPath::Sketch { sketch: path, profile: None }, Op::NewBody)).unwrap();
    last_volume(&s, pappus(20.), 1e-6);
    reopened(&mut s, "sweep-arc", "R", 25., pappus(25.), 1e-6);
}

/// A 4×4 rail on YZ at z 10..14 swept along the front top edge of a 40×30×T block; the edge is kept by its name and
/// follows T: V = 40·30·T + 40·4·(14 − max(T, 10)).
#[test]
fn a_sweep_along_a_body_edge_follows_the_edge() {
    let mut s = Session::new_part().unwrap();
    s.param_set("T", &v(10.)).unwrap();
    let stock = rect(&mut s, &xy(), json!({"cx":20,"cy":15,"w":40,"h":30}));
    let block = s.extrude(&serde_json::from_value(json!({"sketch":stock,"height":"T","op":"new_body"})).unwrap()).unwrap().0;
    let rail = rect(&mut s, &PlaneRef::Base(BaseName::YZ), json!({"cx":2,"cy":12,"w":4,"h":4}));
    let topo = s.topology(Some(block.into()), false).unwrap();
    let at = |e: &EdgeInfo, y: f64, z: f64| {
        (e.a[1] - y).abs() < 1e-6 && (e.b[1] - y).abs() < 1e-6 && (e.a[2] - z).abs() < 1e-6 && (e.b[2] - z).abs() < 1e-6
    };
    let edge = topo.edges.iter().find(|e| at(e, 0., 10.)).expect("the front top edge").id;
    let far = topo.edges.iter().find(|e| at(e, 30., 0.)).expect("a back bottom edge").id;
    // Two edges that do not touch are not a path: refused, nothing changes.
    let apart = SweepPath::Edges { body: Some(block), edges: Sel::Ids(vec![edge, far]) };
    refused_here(&mut s, "", |s| s.sweep(&sweep(rail, apart, Op::Add)));
    let along = SweepPath::Edges { body: Some(block), edges: Sel::Ids(vec![edge]) };
    s.sweep(&sweep(rail, along, Op::Add)).unwrap();
    let expected = |t: f64| 40. * 30. * t + 40. * 4. * (14. - t.max(10.));
    assert_eq!(s.result_bodies().len(), 1);
    last_volume(&s, expected(10.), 1e-6);
    reopened(&mut s, "sweep-edge", "T", 12., expected(12.), 1e-6);
}

/// Squares W and W/2 on planes H apart, ruled: a frustum H/3·(a² + ab + b²).
#[test]
fn a_ruled_loft_between_squares_is_a_frustum_that_follows_sizes_and_plane_distance() {
    let mut s = Session::new_part().unwrap();
    s.param_set("W", &v(20.)).unwrap();
    s.param_set("H", &v(10.)).unwrap();
    let low = rect(&mut s, &xy(), json!({"cx":0,"cy":0,"w":"W","h":"W"}));
    let plane = plane_at(&mut s, e("H"));
    let high = rect(&mut s, &plane, json!({"cx":0,"cy":0,"w":"W/2","h":"W/2"}));
    let frustum = |w: f64, h: f64| h / 3. * (w * w + w * w / 4. + w * w / 2.);
    let before = snap(&s);
    let loft =
        Loft { sections: sections(&[low, high]), ruled: true, op: Op::Add, target: None, surface: false, name: Some("frustum".into()) };
    let (feature, _) = s.loft(&loft).unwrap();
    assert_eq!(s.node_name(feature), "frustum");
    last_volume(&s, frustum(20., 10.), 1e-6);
    lifecycle_here(&mut s, feature, &before);
    s.param_set("W", &v(30.)).unwrap();
    last_volume(&s, frustum(30., 10.), 1e-6);
    s.param_set("W", &v(20.)).unwrap();
    reopened(&mut s, "loft-ruled", "H", 15., frustum(20., 15.), 1e-6);
}

/// Circles R1 10 and R2 5 on planes 12 apart, smooth: a cone frustum πH/3·(R1² + R1R2 + R2²).
#[test]
fn a_smooth_loft_between_circles_is_a_cone_frustum_and_a_surface_loft_is_its_sheet() {
    let mut s = Session::new_part().unwrap();
    let low = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(low, &v(0.), &v(0.), &v(20.), false).unwrap();
    let plane = plane_at(&mut s, v(12.));
    let high = s.sketch_create(&plane, None).unwrap();
    s.sketch_circle(high, &v(0.), &v(0.), &v(10.), false).unwrap();
    let loft = Loft { sections: sections(&[low, high]), ruled: false, op: Op::NewBody, target: None, surface: false, name: None };
    s.loft(&loft).unwrap();
    last_volume(&s, PI * 12. / 3. * (100. + 50. + 25.), 1e-3);
    s.undo().unwrap();
    assert!(s.result_bodies().is_empty());
    // The same request as a surface: one sheet, volume 0, its area the frustum's side π(R1 + R2)·slant.
    s.loft(&Loft { surface: true, ..loft }).unwrap();
    let body = &s.result_bodies()[0];
    assert!(body.sheet);
    assert_eq!(body.volume, Some(0.));
    // The area is the meshed surface's: within 0.5% of the exact side.
    close(body.area, PI * 15. * (144f64 + 25.).sqrt(), 3.);
}

#[test]
fn loft_and_sweep_refuse_bad_input_and_change_nothing() {
    let mut s = Session::new_part().unwrap();
    let low = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(low, &v(0.), &v(0.), &v(20.), false).unwrap();
    s.sketch_circle(low, &v(40.), &v(0.), &v(20.), false).unwrap();
    let plane = plane_at(&mut s, v(12.));
    let high = s.sketch_create(&plane, None).unwrap();
    s.sketch_circle(high, &v(0.), &v(0.), &v(10.), false).unwrap();
    let loft = |sections: Vec<LoftSection>, op, surface| Loft { sections, ruled: false, op, target: None, surface, name: None };
    refused_here(&mut s, "at least two", |s| s.loft(&loft(sections(&[high]), Op::NewBody, false)));
    refused_here(&mut s, "several closed contours", |s| s.loft(&loft(sections(&[low, high]), Op::NewBody, false)));
    refused_here(&mut s, "new_body", |s| s.loft(&loft(sections(&[high, high]), Op::Add, true)));
    refused_here(&mut s, "twice in a row", |s| s.loft(&loft(sections(&[high, high]), Op::NewBody, false)));
    refused_here(&mut s, "another sketch", |s| s.sweep(&sweep(high, SweepPath::Sketch { sketch: high, profile: None }, Op::NewBody)));
}

/// An M8 stock rod d 8 × len, threaded from its bottom rim.
fn m8_rod(s: &mut Session, len: Num) -> (Id, Sel) {
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &v(0.), &v(0.), &v(8.), false).unwrap();
    let rod =
        s.extrude(&Extrude { height: len, ..serde_json::from_value(json!({"sketch":sk,"height":1,"op":"new_body"})).unwrap() }).unwrap().0;
    let rim = s
        .topology(Some(rod.into()), false)
        .unwrap()
        .edges
        .into_iter()
        .find(|e| e.kind == EdgeKind::Circle && e.center.unwrap()[2].abs() < 1e-6)
        .unwrap()
        .id;
    (rod, Sel::Ids(vec![rim]))
}

fn m8(length: Num) -> ThreadOptions {
    ThreadOptions { size: Some("M8".into()), length, ..Default::default() }
}

/// Was (0.1.1): fit 0.2 lowered to 0.15944 so the cutter's groove stayed open. Now: the fit stays 0.2 and QymCAD 0.2
/// moves the groove radially by what the pitch has no room for (`radial_relief`). The ISO basic diameters and the
/// volume bounds (more than the minor core, less than 0.95 of the stock) are the 0.1.1 checks.
#[test]
fn an_m8_thread_reports_iso_dimensions_and_cuts_the_rod() {
    let mut s = Session::new_part().unwrap();
    s.param_set("len", &v(20.)).unwrap();
    let (rod, rim) = m8_rod(&mut s, e("len"));
    let before = snap(&s);
    let r = s.thread(Some(rod), &rim, &m8(e("len"))).unwrap();
    lifecycle_here(&mut s, r.body, &before);
    assert_eq!((r.kind.as_str(), r.standard.as_str()), ("external", "metric_iso"));
    close(r.pitch, 1.25, 1e-9);
    close(r.lead, 1.25, 1e-9);
    close(r.basic_major_diameter, 8., 1e-9);
    close(r.basic_pitch_diameter, 8. - 3. * 3f64.sqrt() * 1.25 / 8., 2e-6);
    close(r.basic_minor_diameter, 8. - 17. * 3f64.sqrt() * 1.25 / 24., 2e-6);
    close(r.fit, 0.2, 1e-12);
    assert!(r.radial_relief > 0., "{}", r.radial_relief);
    close(r.available_length.unwrap(), 20., 1e-6);
    let bodies = s.result_bodies();
    assert_eq!(bodies.len(), 1, "the stock is consumed");
    let volume = bodies[0].volume.unwrap();
    let core = PI * (r.basic_minor_diameter / 2. - r.radial_relief).powi(2) * 20.;
    assert!(volume > core && volume < PI * 16. * 20. * 0.95, "{volume}");
    assert!(bodies[0].bbox[3] <= 4. + 1e-6);
    // Stored fields reach dimension_set; starts stays an integer on direct and evaluated edits.
    let starts = DimensionTarget::Feature { feature: r.body, key: "starts".into() };
    let error = s.dimension_set(&starts, Some(&v(1.5)), None).unwrap_err().to_string();
    assert!(error.contains("integer"), "{error}");
    let lead = DimensionTarget::Feature { feature: r.body, key: "lead_in".into() };
    let edit = s.dimension_set(&lead, Some(&v(1.)), Some("entry")).unwrap();
    close(edit.dimension.value.unwrap(), 1., 1e-9);
    assert!(s.named_dimensions().iter().any(|d| d.name == "entry"));
    for key in ["nominal", "fit", "length", "lead_out", "starts"] {
        let target = DimensionTarget::Feature { feature: r.body, key: key.into() };
        assert!(s.dimension_set(&target, None, Some(&format!("t_{key}"))).is_ok(), "{key}");
    }
    for key in ["pitch", "crest_r", "root_r", "angle"] {
        let target = DimensionTarget::Feature { feature: r.body, key: key.into() };
        let error = s.dimension_set(&target, Some(&e("20+40")), None).unwrap_err().to_string();
        assert!(error.contains(&format!("no numeric dimension `{key}`")), "{key}: {error}");
    }
    // A parameter that drives starts off the integers is refused after the edit (the `report.rs` range check).
    s.param_set("n", &v(1.)).unwrap();
    s.dimension_set(&starts, Some(&e("n")), None).unwrap();
    let built = snap(&s);
    let error = s.param_set("n", &v(1.5)).unwrap_err().to_string();
    assert!(error.contains("integer"), "{error}");
    assert_eq!(snap(&s), built);
    reopened(&mut s, "thread", "len", 25., 0., 1e9);
    let longer = s.result_bodies()[0].volume.unwrap();
    assert!(longer > volume * 1.15, "a longer rod and thread: {longer} vs {volume}");
}

#[test]
fn thread_refuses_wrong_rims_side_and_sizes_atomically() {
    let mut s = Session::new_part().unwrap();
    let (rod, rim) = m8_rod(&mut s, v(20.));
    let bad: [(Sel, ThreadOptions, &str); 7] = [
        (Sel::Kind(SelectionKind::Circle), m8(v(20.)), "exactly one"),
        (rim.clone(), ThreadOptions { kind: "internal".into(), ..m8(v(20.)) }, "internal"),
        (rim.clone(), ThreadOptions { starts: Some(v(1.5)), ..m8(v(20.)) }, "integer"),
        (rim.clone(), ThreadOptions { nominal: Some(v(8.)), ..m8(v(20.)) }, "size"),
        (rim.clone(), ThreadOptions { size: None, ..m8(v(20.)) }, "nominal or size"),
        (rim.clone(), ThreadOptions { standard: Some("buttress".into()), nominal: Some(v(8.)), size: None, ..m8(v(20.)) }, "buttress"),
        (rim.clone(), ThreadOptions { fit: Some(v(-0.1)), ..m8(v(20.)) }, "nonnegative"),
    ];
    for (edge, options, words) in bad {
        refused_here(&mut s, words, |s| s.thread(Some(rod), &edge, &options));
    }
    // The kernel's own refusals: off-size stock and a thread longer than the face.
    refused_here(&mut s, "", |s| s.thread(Some(rod), &rim, &ThreadOptions { size: Some("M3".into()), ..m8(v(10.)) }));
    refused_here(&mut s, "", |s| s.thread(Some(rod), &rim, &m8(v(21.))));
}

/// A bore of the M8 minor diameter in a d16 rod: detected internal, cut outward.
#[test]
fn an_internal_thread_detects_the_side_and_cuts_the_bore() {
    let mut s = Session::new_part().unwrap();
    let minor = 8. - 5. * 3f64.sqrt() * 1.25 / 8.;
    let sk = s.sketch_create(&xy(), None).unwrap();
    s.sketch_circle(sk, &v(0.), &v(0.), &v(16.), false).unwrap();
    s.sketch_circle(sk, &v(0.), &v(0.), &v(minor), false).unwrap();
    s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":20,"op":"new_body"})).unwrap()).unwrap();
    let initial = s.result_bodies()[0].volume.unwrap();
    let rim = s
        .topology(None, false)
        .unwrap()
        .edges
        .into_iter()
        .find(|e| e.kind == EdgeKind::Circle && (2. * e.radius.unwrap() - minor).abs() < 1e-3 && e.center.unwrap()[2] > 19.)
        .unwrap()
        .id;
    refused_here(&mut s, "external", |s| s.thread(None, &Sel::Ids(vec![rim]), &ThreadOptions { kind: "external".into(), ..m8(v(20.)) }));
    let r = s.thread(None, &Sel::Ids(vec![rim]), &m8(v(20.))).unwrap();
    assert_eq!(r.kind, "internal");
    let volume = s.result_bodies()[0].volume.unwrap();
    assert!(volume < initial - 50. && volume > PI * (64. - 4.4f64.powi(2)) * 20., "{volume} of {initial}");
}

/// Review of A20: the app's metric profile closes its root to a point on small pitches at the default fit 0.2; the
/// root-collapse refusal is for custom profiles only, so M3-M5 (external, and M3 internal) are cut, not refused.
#[test]
fn small_metric_threads_take_the_default_fit() {
    for (d, p, internal) in [(3., 0.5, false), (4., 0.7, false), (5., 0.8, false), (3., 0.5, true)] {
        let mut s = Session::new_part().unwrap();
        let sk = s.sketch_create(&xy(), None).unwrap();
        let bore = d - 1.082532 * p;
        let rim_d = if internal { bore } else { d };
        if internal {
            s.sketch_circle(sk, &v(0.), &v(0.), &v(2. * d), false).unwrap();
        }
        s.sketch_circle(sk, &v(0.), &v(0.), &v(rim_d), false).unwrap();
        s.extrude(&serde_json::from_value(json!({"sketch":sk,"height":20,"op":"new_body"})).unwrap()).unwrap();
        let rim = s
            .topology(None, false)
            .unwrap()
            .edges
            .into_iter()
            .find(|e| {
                e.kind == EdgeKind::Circle && (2. * e.radius.unwrap() - rim_d).abs() < 1e-3 && (e.center.unwrap()[2] > 19.) == internal
            })
            .unwrap()
            .id;
        let before = s.result_bodies()[0].volume.unwrap();
        let options = ThreadOptions { size: Some(format!("M{d}")), length: v(20.), ..Default::default() };
        let r = s.thread(None, &Sel::Ids(vec![rim]), &options).unwrap_or_else(|e| panic!("M{d} internal {internal}: {e}"));
        close(r.fit, 0.2, 1e-12);
        assert_eq!(r.kind, if internal { "internal" } else { "external" });
        assert!(s.result_bodies()[0].volume.unwrap() < before - 1., "M{d} internal {internal}: the thread removed nothing");
    }
}
