//! Round B: the work of `select` and of `topology` with adjacency stays in step with the size of the body, and a long
//! list of bodies given to `render` or `export` is answered as the bodies themselves are. Each test builds a model
//! large enough that a search per row (the way these were first written) costs seconds, checks the answer against the
//! rows it must agree with, and bounds the time under what that search took. The searches of a list of bodies are
//! counted, not timed, in `crates/engine/src/round_b_tests.rs`: the time of those calls is the writing of the file or
//! the drawing, and here only guards against a gross slowdown.

use qymcad_engine::*;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

fn n(v: f64) -> Num {
    v.into()
}

/// One body of `side` x `side` separate blocks, 8 x 8 x 5 mm at a pitch of 12 mm, made by extruding one imported
/// drawing: 6 faces and 12 edges each, none sharing a persistent id.
fn blocks(side: usize) -> Session {
    let mut s = Session::new_part().unwrap();
    let mut svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{0}mm" height="{0}mm" viewBox="0 0 {0} {0}">"#, side * 12);
    for i in 0..side {
        for j in 0..side {
            svg += &format!(r#"<rect x="{}" y="{}" width="8" height="8"/>"#, i * 12, j * 12);
        }
    }
    svg += "</svg>";
    let path = crate::scratch::path(&format!("blocks-{side}.svg"));
    std::fs::write(&path, svg).unwrap();
    s.sketch_import(&path, Some(SketchImportFormat::Svg), &PlaneRef::Base(BaseName::XY), None, &Num::Value(1.0)).unwrap();
    let sketch = s.info().sketches[0].id;
    s.extrude(&serde_json::from_value(serde_json::json!({"sketch": sketch, "height": 5})).unwrap()).unwrap();
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
    assert_eq!(s.result_bodies().len(), 1);
    s
}

/// Time the call, and refuse a call slower than `limit`.
fn within<T>(limit: Duration, what: &str, call: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let out = call();
    let took = started.elapsed();
    eprintln!("{what}: {took:?}");
    assert!(took < limit, "{what} took {took:?}, at most {limit:?}");
    out
}

/// The faster of two runs of `call`, and its answer: one run can be held up by whatever else the machine does.
fn timed<T>(mut call: impl FnMut() -> T) -> (Duration, T) {
    let run = |call: &mut dyn FnMut() -> T| {
        let started = Instant::now();
        let out = call();
        (started.elapsed(), out)
    };
    let (first, _) = run(&mut call);
    let (second, out) = run(&mut call);
    (first.min(second), out)
}

/// The first version searched all 9,600 faces of the body once per matched face (and so the 19,200 edges once per
/// matched edge) in each of its evaluations of a selection: 1.9 s for each of the two selections below, ten times the
/// reading of the body's rows. One pass costs about as much as that reading, on any machine, so the time is held to
/// five readings and not to a number of seconds.
#[test]
fn a_wide_selection_is_resolved_without_a_search_per_match() {
    let mut s = blocks(40);
    let (reading, topology) = timed(|| s.topology(None, false).unwrap());
    assert_eq!((topology.faces.len(), topology.edges.len()), (9600, 19200));
    assert!(topology.warnings.is_empty(), "{:?}", topology.warnings);

    let (took, (_, faces, mode)) = timed(|| s.select_body(None, Element::Faces, &Sel::Kind(SelectionKind::Plane)).unwrap());
    eprintln!("reading the rows: {reading:?}; select every plane: {took:?}");
    assert!(took < 5 * reading, "select every plane took {took:?}, reading the rows {reading:?}");
    assert_eq!(mode, "picks");
    // Every face of a block is planar and ids come back in order: the rows `topology` lists.
    assert_eq!(faces, topology.faces.iter().map(|face| face.id).collect::<Vec<_>>());

    let (took, (_, edges, _)) = timed(|| s.select_body(None, Element::Edges, &Sel::Kind(SelectionKind::Line)).unwrap());
    eprintln!("select every line: {took:?}");
    assert!(took < 5 * reading, "select every line took {took:?}, reading the rows {reading:?}");
    assert_eq!(edges, topology.edges.iter().map(|edge| edge.id).collect::<Vec<_>>());

    // The ids a selection names are checked against the same rows: a few of each, in any order, with a repeat.
    let some: Vec<TopoId> = topology.faces.iter().step_by(1000).map(|face| face.id).collect();
    let mut asked = some.clone();
    asked.reverse();
    asked.push(some[0]);
    let (_, found, _) = s.select_body(None, Element::Faces, &Sel::Ids(asked)).unwrap();
    let mut want = some;
    want.sort_unstable();
    assert_eq!(found, want);
}

/// The first version looked through every line of the body for each face when `adjacency` was asked for: 9,600 faces
/// times 19,200 lines, 61 s.
#[test]
fn adjacency_lists_the_edges_of_each_face_without_a_search_per_face() {
    let mut s = blocks(40);
    let topology = within(Duration::from_secs(15), "topology with adjacency", || s.topology(None, true).unwrap());
    assert_eq!(topology.faces.len(), 9600);
    // Each edge names its two faces; each face names its edges: the two views of one adjacency agree.
    let mut from_edges: BTreeMap<TopoId, BTreeSet<TopoId>> = BTreeMap::new();
    for edge in &topology.edges {
        let [a, b] = edge.faces.expect("an edge between two faces");
        assert_ne!(a, b);
        for face in [a, b] {
            from_edges.entry(face).or_default().insert(edge.id);
        }
    }
    for face in &topology.faces {
        let listed = face.edges.as_ref().expect("adjacency asked for");
        assert_eq!(listed.len(), 4, "a face of a block has four edges");
        assert_eq!(&listed.iter().copied().collect::<BTreeSet<_>>(), &from_edges[&face.id], "face {}", face.id);
    }
    // Without `adjacency` there is no list.
    assert!(s.topology(None, false).unwrap().faces.iter().all(|face| face.edges.is_none()));
}

/// `count` Parts of one box each: that many bodies, and a timeline of as many nodes.
fn parts(count: usize) -> (Session, Vec<BodyId>) {
    let mut s = Session::new_part().unwrap();
    for i in 0..count {
        if i > 0 {
            s.part_new(&format!("P{i}")).unwrap();
        }
        s.primitive(&PrimitiveSpec::Box { dx: n(5.), dy: n(5.), dz: n(5.) }, &Placement::Origin, None).unwrap();
    }
    assert!(s.info().errors.is_empty(), "{:?}", s.info().errors);
    let ids: Vec<BodyId> = s.result_bodies().iter().map(|body| body.body_id()).collect();
    assert_eq!(ids.len(), count);
    (s, ids)
}

/// A list of 1,000 ids, the most the tools take: every body, last to first, again and again.
fn long_list(ids: &[BodyId]) -> Vec<BodyId> {
    ids.iter().rev().copied().cycle().take(1000).collect()
}

/// The first version searched the result rows, and each row's key through the timeline, once per listed body.
#[test]
fn render_with_a_long_list_of_bodies_makes_one_pass_over_the_rows() {
    let (mut s, ids) = parts(100);
    s.appearance(ids[7], Some(false), None).unwrap();
    s.appearance(ids[70], Some(false), None).unwrap();
    let shown: Vec<BodyId> = ids.iter().copied().filter(|id| *id != ids[7] && *id != ids[70]).collect();
    let all = s.render_visible(View::Iso, 100, 100, None, true).unwrap();
    assert_eq!(all.bodies, shown);
    assert_eq!(all.skipped_hidden, vec![ids[7], ids[70]]);

    let list = long_list(&shown);
    let listed =
        within(Duration::from_secs(5), "render, 1000 listed", || s.render_visible(View::Iso, 100, 100, Some(&list), true).unwrap());
    // The bodies come in the order of the list, once each; the picture is the same as of every shown body.
    let mut want = shown.clone();
    want.reverse();
    assert_eq!(listed.bodies, want);
    assert!(listed.skipped_hidden.is_empty());
    assert_eq!(listed.png, all.png);
    assert_eq!(listed.bbox, all.bbox);

    // A hidden body in the list is refused, a body that is no result is refused, with the words they had.
    let mut with_hidden = list.clone();
    with_hidden.push(ids[7]);
    let error = s.render_visible(View::Iso, 100, 100, Some(&with_hidden), true).unwrap_err().to_string();
    assert!(error.contains(&format!("body {} (`", ids[7])) && error.contains("is hidden"), "{error}");
    let error = s.render_visible(View::Iso, 100, 100, Some(&[BodyId::Piece { node: 1, slot: 9 }]), true).unwrap_err().to_string();
    assert!(error.contains("slot 9"), "{error}");
}

/// The first version searched the eligible bodies, the result rows and the clones' written bodies once per listed or
/// written body.
#[test]
fn export_with_a_long_list_of_bodies_makes_one_pass_over_the_bodies() {
    let (mut s, ids) = parts(100);
    s.appearance(ids[7], Some(false), None).unwrap();
    s.appearance(ids[70], Some(false), None).unwrap();
    let shown: Vec<BodyId> = ids.iter().copied().filter(|id| *id != ids[7] && *id != ids[70]).collect();

    let path = |name: &str| crate::scratch::path(&format!("round-b-{name}.stl"));
    let all = s.export_bodies(ExportFormat::Stl, &path("all"), Quality::default(), None, true).unwrap();
    assert_eq!(all.skipped_hidden, vec![ids[7], ids[70]]);
    assert_eq!(all.bodies.len(), 98);

    let list = long_list(&shown);
    let listed = within(Duration::from_secs(10), "export, 1000 listed", || {
        s.export_bodies(ExportFormat::Stl, &path("listed"), Quality::default(), Some(&list), true).unwrap()
    });
    // Every shown body, once, as when none is listed; the hidden ones are skipped as before.
    assert_eq!(listed.skipped_hidden, all.skipped_hidden);
    assert_eq!(listed.bodies.iter().map(|body| body.id).collect::<Vec<_>>(), all.bodies.iter().map(|body| body.id).collect::<Vec<_>>());
    assert_eq!((listed.triangles, listed.bytes), (all.triangles, all.bytes));
    assert_eq!(std::fs::read(path("listed")).unwrap(), std::fs::read(path("all")).unwrap());

    // A part of the bodies: the others are left out of the file, whatever the order and the repeats of the list.
    let some: Vec<BodyId> = shown.iter().step_by(3).chain(shown.iter().step_by(3)).copied().collect();
    let part = s.export_bodies(ExportFormat::Stl, &path("some"), Quality::default(), Some(&some), true).unwrap();
    assert_eq!(part.bodies.len(), 33);
    let kept: BTreeSet<String> = shown.iter().step_by(3).map(ToString::to_string).collect();
    assert_eq!(part.bodies.iter().map(|body| body.id.to_string()).collect::<BTreeSet<_>>(), kept);

    // A hidden body in the list is refused with the words it had.
    let error =
        s.export_bodies(ExportFormat::Stl, &path("hidden"), Quality::default(), Some(&[ids[0], ids[7]]), true).unwrap_err().to_string();
    assert!(error.contains(&format!("body {} (`", ids[7])) && error.contains("is hidden; show it first"), "{error}");
}
