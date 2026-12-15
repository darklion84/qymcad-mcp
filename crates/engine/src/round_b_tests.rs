//! Round B: a list of bodies given to `render` or `export` is looked up with one search of the timeline, not one per
//! listed body (and, for `render`, per result row). Counted, not timed: the work is the number of searches.

use crate::body_id::TIMELINE_SEARCHES;
use crate::{BodyId, ExportFormat, Placement, PrimitiveSpec, Quality, Session, View};

/// `count` Parts of one box each: that many bodies and as many nodes in the timeline.
fn parts(count: usize) -> (Session, Vec<BodyId>) {
    let mut s = Session::new_part().unwrap();
    for i in 0..count {
        if i > 0 {
            s.part_new(&format!("P{i}")).unwrap();
        }
        s.primitive(&PrimitiveSpec::Box { dx: 5.0.into(), dy: 5.0.into(), dz: 5.0.into() }, &Placement::Origin, None).unwrap();
    }
    let ids: Vec<BodyId> = s.result_bodies().iter().map(|body| body.body_id()).collect();
    assert_eq!(ids.len(), count);
    (s, ids)
}

fn searches() -> usize {
    TIMELINE_SEARCHES.with(std::cell::Cell::get)
}

/// 1,000 ids (the most a tool takes): every body, last to first, again and again.
fn long_list(ids: &[BodyId]) -> Vec<BodyId> {
    ids.iter().rev().copied().cycle().take(1000).collect()
}

/// Before: one search per listed body, and one per result row for each of them (some 100,000 for this list).
#[test]
fn render_looks_a_list_of_bodies_up_with_one_search_of_the_timeline() {
    let (s, ids) = parts(100);
    let list = long_list(&ids);
    let before = searches();
    let picture = s.render_visible(View::Iso, 64, 64, Some(&list), false).unwrap();
    let used = searches() - before;
    assert_eq!(picture.bodies.len(), 100);
    assert!(used <= 5, "{used} searches of the timeline for 1000 listed bodies");
}

/// Before: one search per listed body (1,000 for this list).
#[test]
fn export_looks_a_list_of_bodies_up_with_one_search_of_the_timeline() {
    let (mut s, ids) = parts(100);
    let list = long_list(&ids);
    let path = crate::test_scratch::path("round-b-count.stl");
    let before = searches();
    let report = s.export_bodies(ExportFormat::Stl, &path, Quality::default(), Some(&list), false).unwrap();
    let used = searches() - before;
    assert_eq!(report.bodies.len(), 100);
    assert!(used <= 5, "{used} searches of the timeline for 1000 listed bodies");
}
