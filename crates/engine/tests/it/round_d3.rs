//! Round D3 of the QymCAD 0.2 port, engine side: findings of review R6 that need a file of the 0.1.1 server.
use qymcad_engine::*;

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

/// The body's bbox rounded to 1e-3 (the 0.1.1 server saved this one with its tessellated bounds).
fn bbox(s: &Session) -> Vec<f64> {
    let bodies = s.result_bodies();
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    bodies[0].bbox.iter().map(|v| (v * 1e3).round() / 1e3).collect()
}

/// D3-3 (R6-5): a file of the 0.1.1 server (`pattern_copy_0.1.1.qcad`, made by its release build: a circle d 6
/// patterned 3 times `step` = 20 apart, the peg extruded from the second copy alone) is brought up from format 2. The
/// converter lays no images itself (`to_v3/sketch.rs`); `held.rs` finds them by place. A step edit lays the copies
/// again: the peg follows its copy, as on the 0.1.1 server (step 25: bbox x 22..28), and comes back.
#[test]
fn d3_3_a_peg_of_a_0_1_1_file_follows_its_copy_after_a_step_edit() {
    let path = crate::scratch::path("d3-pattern-copy-0.1.1.qcad");
    std::fs::copy(fixture("pattern_copy_0.1.1.qcad"), &path).unwrap();
    let (mut s, report) = Session::open(&path).unwrap();
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(bbox(&s), vec![17.0, -3.0, 0.0, 23.0, 3.0, 5.0]);
    let peg = 9.0 * std::f64::consts::PI * 5.0;
    let edited = s.param_set("step", &25.0.into()).unwrap();
    // The one warning is the app's note on the upgrade, which the file carries from its opening.
    assert!(edited.errors.is_empty(), "{edited:?}");
    assert_eq!(edited.warnings.len(), 1, "{edited:?}");
    assert!(edited.warnings[0].message.contains("brought to format 3"), "{edited:?}");
    assert_eq!(bbox(&s), vec![22.0, -3.0, 0.0, 28.0, 3.0, 5.0], "the peg of the second copy, 25 along");
    assert!((s.result_bodies()[0].volume.unwrap() - peg).abs() < 1e-6);
    s.param_set("step", &20.0.into()).unwrap();
    assert_eq!(bbox(&s), vec![17.0, -3.0, 0.0, 23.0, 3.0, 5.0]);
    std::fs::remove_file(&path).unwrap();
}
