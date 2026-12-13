//! Profiles of operations across a relaid sketch pattern, and the edits that leave a profile or a projection without
//! its curves.
//!
//! QymCAD 0.2 lays the copies of a sketch pattern again, with new ids, whenever its count or its step changes
//! (`qymcad-ops/src/sketch/counts.rs`, `relay_pattern`); an operation keeps the ids of the old contours and is built
//! from the source alone (`NodeNote::ContoursLost`). The 0.1.1 server took the profiles up again by pattern instance
//! (`legacy/engine-0.1.1/src/sketch/patterns.rs`, `rebind_pattern_profiles`); so does this, in the same call, with the
//! app's own `FeatureOp::Change`. An edit that still leaves an operation short of contours, or a driven projection
//! without its source edges, is refused by [`Session::check_health`].

use crate::error::Error;
use crate::session::Session;
use crate::Result;
use qymcad_doc::{
    ContourAsked, ContourClosure, ContourRec, ContourUse, DocView, EntityRec, Evaluation, FeatureKind, Id, Node, PatternField, PatternKind,
    PatternNumber, PatternRec, ProjectionFollow, ProjectionSource, SketchItem, SketchItemValue, SketchRec, ValueKey,
};
use qymcad_ops::{ChangeFeature, FeatureOp, OpRequest};
use qymcad_rebuild::{BodyKey, NodeOutcome};
use std::collections::{BTreeMap, BTreeSet};

type Curves = BTreeSet<Id<EntityRec>>;
type Contours = BTreeSet<Id<ContourRec>>;

/// The copies of one pattern as laid: instance `i` (the source is 0) holds `copies[(i - 1) * chunk..i * chunk]`, the
/// curves copied in the same order for every instance (`copy_through`).
#[derive(Clone, Debug, PartialEq)]
struct Laid {
    source: Vec<Id<EntityRec>>,
    copies: Vec<Id<EntityRec>>,
    /// Copy instances, the source not counted; `None` when the record and the layout's numbers do not agree on it.
    instances: Option<usize>,
    /// The columns of a linear pattern, the source counted: QymCAD lays a grid row by row (`pattern_maps`), so an
    /// instance's row and column are its quotient and remainder by them.
    columns: Option<usize>,
}

/// Where the copies of an instance went when a pattern was laid again.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Carry {
    /// To this instance.
    To(usize),
    /// Its place (its turn, or its row and column) is not laid any more.
    Gone,
    /// The copies cannot be paired: the source, the copied curves or the layout changed beyond the numbers.
    Unknown,
}

impl Laid {
    fn of(sketch: Id<SketchRec>, pattern: &PatternRec, evaluation: &Evaluation) -> Self {
        let number = |field| {
            let key =
                ValueKey::SketchItem(SketchItemValue { sketch, item: SketchItem::Pattern(PatternNumber { pattern: pattern.id, field }) });
            evaluation.number(&key).ok().filter(|n| n.is_finite() && *n >= 1.0).map(|n| n.round() as usize)
        };
        let (numbered, columns, exact) = match &pattern.kind {
            PatternKind::Linear(linear) => {
                let columns = number(PatternField::Count);
                let rows = if linear.second.is_some() { number(PatternField::SecondCount) } else { Some(1) };
                (columns.zip(rows).map(|(c, r)| c * r - 1), columns, true)
            }
            PatternKind::Circular(_) => (number(PatternField::Count).map(|n| n - 1), None, true),
            PatternKind::Path(_) => (number(PatternField::Count).map(|n| n - 1), None, false),
            PatternKind::Mirror(_) => (Some(usize::from(!pattern.copies.is_empty())), None, false),
        };
        // The images name the instance of every copied point that moves. A file brought up from format 2 may hold
        // none (`qymcad-compat` `to_v3/sketch.rs` leaves them to `held.rs`, which finds them by place): the layout's
        // numbers tell then, when the copies divide by them.
        let imaged = pattern.images.iter().map(|image| image.instance as usize).max();
        let divides = |n: usize| n > 0 && pattern.copies.len().is_multiple_of(n);
        let instances = match (numbered, imaged) {
            (_, None) if pattern.copies.is_empty() => Some(0),
            (Some(n), Some(m)) if exact => (n == m).then_some(n),
            (_, Some(m)) => Some(m),
            (Some(n), None) => divides(n).then_some(n),
            (None, None) => None,
        };
        Laid { source: pattern.source.clone(), copies: pattern.copies.clone(), instances, columns }
    }

    fn chunk(&self) -> Option<usize> {
        match self.instances? {
            0 => self.copies.is_empty().then_some(0),
            n => self.copies.len().is_multiple_of(n).then_some(self.copies.len() / n),
        }
    }

    /// The instance (from 1) and the place within it of a copied curve.
    fn slot(&self, curve: Id<EntityRec>) -> Option<(usize, usize)> {
        let at = self.copies.iter().position(|c| *c == curve)?;
        let chunk = self.chunk().filter(|c| *c > 0)?;
        Some((at / chunk + 1, at % chunk))
    }

    fn at(&self, instance: usize, place: usize) -> Option<Id<EntityRec>> {
        let chunk = self.chunk()?;
        if instance == 0 || instance > self.instances? || place >= chunk {
            return None;
        }
        self.copies.get((instance - 1) * chunk + place).copied()
    }

    /// The instance of `now` the copies of `instance` of `self` were laid again as: the same turn of a turn or place of
    /// a row, the same row and column of a grid.
    fn carry(&self, now: &Laid, instance: usize) -> Carry {
        if self.source != now.source || self.chunk().is_none() || self.chunk() != now.chunk() {
            return Carry::Unknown;
        }
        let Some(total) = now.instances else { return Carry::Unknown };
        match (self.columns, now.columns) {
            (Some(was), Some(columns)) => {
                let (row, column) = (instance / was, instance % was);
                if column < columns && row < (total + 1) / columns {
                    Carry::To(row * columns + column)
                } else {
                    Carry::Gone
                }
            }
            (None, None) if instance <= total => Carry::To(instance),
            (None, None) => Carry::Gone,
            _ => Carry::Unknown,
        }
    }

    /// The curves of the source and of each instance.
    fn groups(&self) -> Vec<Curves> {
        let mut groups = vec![self.source.iter().copied().collect()];
        if let Some(chunk) = self.chunk().filter(|c| *c > 0) {
            groups.extend(self.copies.chunks(chunk).map(|c| c.iter().copied().collect()));
        }
        groups
    }
}

/// A contour an operation reads, as it stood at a call boundary.
#[derive(Clone, Debug)]
struct Recorded {
    sketch: Id<SketchRec>,
    /// The curves of its boundary.
    curves: Curves,
    /// Another closed contour of the sketch is cut from the same curves (QymCAD tells them apart by where the region
    /// stood, `RegionMark`): the curves alone do not say which region it was.
    twins: bool,
}

/// What the profiles of the operations and the projections stand on, read at a call boundary.
#[derive(Default)]
pub(crate) struct ProfileHealth {
    patterns: BTreeMap<(Id<SketchRec>, Id<PatternRec>), Laid>,
    /// Every usable contour an operation reads.
    boundaries: BTreeMap<Id<ContourRec>, Recorded>,
    /// Operations whose contours in a sketch are every outermost closed contour of it, as an operation made without a
    /// pick takes them: they take every outermost contour again after a pattern of the sketch is laid again, as the
    /// 0.1.1 server gave such an operation every top-level contour (`legacy/engine-0.1.1/src/sketch/patterns.rs:380`).
    whole: BTreeSet<(Id<Node>, Id<SketchRec>)>,
    /// Operations holding every outer contour of a pattern's source and copies (a ring's outer circle, not its hole),
    /// with those contours: they take the outer contours of a new count up, and drop those of a count gone.
    full: BTreeMap<(Id<Node>, Id<PatternRec>), Contours>,
    /// Each operation with profile contours that are no region now: how many it names, and which are lost.
    lost: BTreeMap<Id<Node>, (usize, Contours)>,
    /// Driven projected curves whose source edges are gone while the body they were taken from stands.
    unknown: BTreeMap<Id<SketchRec>, Curves>,
}

fn profiles(kind: &FeatureKind) -> Option<&Vec<Id<ContourRec>>> {
    match kind {
        FeatureKind::Prism(spec) => Some(&spec.profiles),
        FeatureKind::Revolve(spec) => Some(&spec.profiles),
        FeatureKind::Sweep(spec) => Some(&spec.profiles),
        FeatureKind::Loft(spec) => Some(&spec.sections),
        _ => None,
    }
}

/// Whether the operation's profile is a region set that grows with the sketch: a loft takes one section a sketch.
fn regions(kind: &FeatureKind) -> bool {
    matches!(kind, FeatureKind::Prism(_) | FeatureKind::Revolve(_) | FeatureKind::Sweep(_))
}

fn with_profiles(mut kind: FeatureKind, contours: Vec<Id<ContourRec>>) -> FeatureKind {
    match &mut kind {
        FeatureKind::Prism(spec) => spec.profiles = contours,
        FeatureKind::Revolve(spec) => spec.profiles = contours,
        FeatureKind::Sweep(spec) => spec.profiles = contours,
        FeatureKind::Loft(spec) => spec.sections = contours,
        _ => {}
    }
    kind
}

fn usable(doc: &DocView<'_>, contour: Id<ContourRec>) -> bool {
    doc.contour_use(contour, ContourAsked::Region) == ContourUse::Usable
}

fn closed_usable<'s>(doc: &'s DocView<'_>, sketch: &'s SketchRec) -> impl Iterator<Item = &'s ContourRec> + 's {
    sketch.contours.iter().filter(move |c| c.closure == ContourClosure::Closed && usable(doc, c.id))
}

/// The outermost closed contours of a sketch: what an operation made without a pick takes (`closed_profiles`).
fn roots(doc: &DocView<'_>, sketch: &SketchRec) -> Contours {
    closed_usable(doc, sketch).filter(|c| c.parent.is_none()).map(|c| c.id).collect()
}

/// The closed, usable contours of `sketch` cut from the curves of one group of `laid` alone whose parent is not of the
/// same group: the outer contour of each copy (a ring's outer circle, a peg inside a plate), not a hole of one.
fn pattern_outer(doc: &DocView<'_>, sketch: &SketchRec, laid: &Laid) -> Contours {
    let groups = laid.groups();
    let group_of =
        |c: &ContourRec| groups.iter().position(|group| !c.boundary.is_empty() && c.boundary.iter().all(|curve| group.contains(curve)));
    closed_usable(doc, sketch)
        .filter_map(|c| {
            let group = group_of(c)?;
            let parent = c.parent.and_then(|p| sketch.contours.get(p)).and_then(group_of);
            (parent != Some(group)).then_some(c.id)
        })
        .collect()
}

fn curve_set(contour: &ContourRec) -> Curves {
    contour.boundary.iter().copied().collect()
}

impl Session {
    fn laid_patterns(&self) -> BTreeMap<(Id<SketchRec>, Id<PatternRec>), Laid> {
        let read = self.native.read();
        let doc = read.doc();
        let evaluation = &read.head().evaluation;
        let mut laid = BTreeMap::new();
        for sketch in doc.sketches().iter() {
            for pattern in sketch.patterns.iter() {
                laid.insert((sketch.id, pattern.id), Laid::of(sketch.id, pattern, evaluation));
            }
        }
        laid
    }

    pub(crate) fn profile_health(&self) -> ProfileHealth {
        let mut health = ProfileHealth { patterns: self.laid_patterns(), ..ProfileHealth::default() };
        let read = self.native.read();
        let doc = read.doc();
        let derived = read.derived();
        // Each sketch's outermost contours and its patterns' outer contours, read once.
        let mut sketch_roots: BTreeMap<Id<SketchRec>, Contours> = BTreeMap::new();
        let mut outer: BTreeMap<Id<SketchRec>, Vec<(Id<PatternRec>, Contours)>> = BTreeMap::new();
        for node in doc.timeline().in_order() {
            let Some(contours) = profiles(&node.kind).filter(|c| !c.is_empty()) else { continue };
            let mut by_sketch: BTreeMap<Id<SketchRec>, Contours> = BTreeMap::new();
            let mut lost = Contours::new();
            for contour in contours.iter().copied() {
                if !usable(&doc, contour) {
                    // What the app says in `NodeNote::ContoursLost`, and also when every contour is lost and the node fails.
                    lost.insert(contour);
                    continue;
                }
                let Some(sketch) = doc.sketch_of(qymcad_doc::AnyId::Contour(contour)).and_then(|id| doc.sketch(id)) else { continue };
                by_sketch.entry(sketch.id).or_default().insert(contour);
                if let std::collections::btree_map::Entry::Vacant(entry) = health.boundaries.entry(contour) {
                    let curves = sketch.contours.get(contour).map(curve_set).unwrap_or_default();
                    let twins = closed_usable(&doc, sketch).any(|c| c.id != contour && curve_set(c) == curves);
                    entry.insert(Recorded { sketch: sketch.id, curves, twins });
                }
            }
            if !lost.is_empty() {
                health.lost.insert(node.id, (contours.len(), lost));
            }
            if !regions(&node.kind) {
                continue;
            }
            for (sketch_id, held) in by_sketch {
                let sketch = doc.sketch(sketch_id).expect("listed sketch");
                if sketch.patterns.is_empty() {
                    continue;
                }
                let all = sketch_roots.entry(sketch_id).or_insert_with(|| roots(&doc, sketch));
                if !all.is_empty() && *all == held {
                    health.whole.insert((node.id, sketch_id));
                }
                let outers = outer.entry(sketch_id).or_insert_with(|| {
                    sketch.patterns.iter().map(|p| (p.id, pattern_outer(&doc, sketch, &health.patterns[&(sketch_id, p.id)]))).collect()
                });
                for (pattern, contours) in outers.iter() {
                    if !contours.is_empty() && contours.is_subset(&held) {
                        health.full.insert((node.id, *pattern), contours.clone());
                    }
                }
            }
        }
        for sketch in doc.sketches().iter() {
            let laid = derived.sketch(sketch.id);
            let gone: Curves = sketch
                .projections
                .iter()
                .filter(|p| p.follow == ProjectionFollow::Associative)
                .filter(|p| {
                    let body = match p.source {
                        ProjectionSource::Edge { body, .. } | ProjectionSource::Face { body, .. } => body,
                    };
                    // A body as built, or passed through by a switched-off modifier, which keeps the body but not
                    // the edges the modifier made (a hole's rim); a body switched off whole leaves its projections
                    // waiting for it, as the person asked.
                    derived.nodes().get(&body.node).is_some_and(|n| {
                        n.outcome == NodeOutcome::Built
                            || (n.outcome == NodeOutcome::Suppressed && n.outputs.contains(&BodyKey::from(body)))
                    })
                })
                .flat_map(|p| p.curves.iter().map(|c| c.entity))
                .filter(|entity| laid.is_some_and(|d| !d.projected.contains_key(entity)))
                .collect();
            if !gone.is_empty() {
                health.unknown.insert(sketch.id, gone);
            }
        }
        health
    }

    /// Take the profiles that lost contours to a relaid pattern up again by instance, as the 0.1.1 server did: the
    /// contour of a copy becomes the new contour of the same turn, place in a row, or row and column of a grid; an
    /// operation that held every outermost contour of the sketch, or every outer contour of the pattern, holds them
    /// again at the new count. A contour of a picked copy whose place is gone is left for [`Self::profile_problems`] to
    /// refuse; one that cannot be told again (the source changed, regions cut from the same curves, its id given to
    /// another region) is refused here. The edit is then taken back whole by the caller.
    pub(crate) fn rebind_profiles(&mut self, before: &ProfileHealth) -> Result<()> {
        let now_laid = self.laid_patterns();
        let relaid: BTreeSet<_> =
            before.patterns.iter().filter(|(key, laid)| now_laid.get(*key).is_some_and(|n| n != *laid)).map(|(key, _)| *key).collect();
        if relaid.is_empty() {
            return Ok(());
        }
        let (changes, problems) = {
            let read = self.native.read();
            let doc = read.doc();
            let relaid_sketches: BTreeSet<_> = relaid.iter().map(|(sketch, _)| *sketch).collect();
            // The copies of a relaid pattern, before and after: a contour that touches none keeps its curves.
            let old_copies: Curves = relaid.iter().flat_map(|key| before.patterns[key].copies.iter().copied()).collect();
            let new_copies: Curves = relaid.iter().flat_map(|key| now_laid[key].copies.iter().copied()).collect();
            let boundary = |sketch: Id<SketchRec>, contour: Id<ContourRec>| {
                doc.sketch(sketch).and_then(|s| s.contours.get(contour)).filter(|_| usable(&doc, contour)).map(curve_set)
            };
            let mut changes = Vec::new();
            let mut problems = Vec::new();
            for node in doc.timeline().in_order() {
                let Some(contours) = profiles(&node.kind) else { continue };
                let whole: BTreeSet<_> =
                    relaid_sketches.iter().filter(|sketch| before.whole.contains(&(node.id, **sketch))).copied().collect();
                let full: Vec<_> = relaid.iter().filter(|(_, pattern)| before.full.contains_key(&(node.id, *pattern))).copied().collect();
                let replaced: Contours = full.iter().flat_map(|(_, pattern)| before.full[&(node.id, *pattern)].iter().copied()).collect();
                let mut refuse = |contour: Id<ContourRec>, why: &str| {
                    problems.push(format!(
                        "{} ({}): contour {} of this operation cannot be taken up again by pattern instance: QymCAD 0.2 lays the copies of a sketch pattern again with new ids when its count or step changes, and {why}; edit refused atomically, the document is unchanged; delete the pattern and the operations on it and create them again",
                        self.native_node_name(node.id),
                        node.id.raw(),
                        contour.raw()
                    ));
                };
                let mut rebound = Vec::with_capacity(contours.len());
                for contour in contours.iter().copied() {
                    let Some(was) = before.boundaries.get(&contour) else {
                        // Lost before this edit: it stays as it was, reported by the app.
                        rebound.push(contour);
                        continue;
                    };
                    if whole.contains(&was.sketch) || replaced.contains(&contour) {
                        // Taken again below with the new count.
                        continue;
                    }
                    let current = boundary(was.sketch, contour);
                    if !relaid_sketches.contains(&was.sketch) || was.curves.is_disjoint(&old_copies) {
                        // Not cut from copies laid again: it keeps its curves, and an id it kept must not have moved
                        // onto the new copies.
                        if current.as_ref().is_some_and(|c| *c != was.curves && !c.is_disjoint(&new_copies)) {
                            refuse(contour, "its id now names a region of the new copies");
                        }
                        rebound.push(contour);
                        continue;
                    }
                    let mut expected = Curves::new();
                    let mut carried = Carry::To(0);
                    for curve in &was.curves {
                        let owner = relaid
                            .iter()
                            .filter(|(sketch, _)| *sketch == was.sketch)
                            .find(|key| before.patterns[*key].copies.contains(curve));
                        let Some(key) = owner else {
                            expected.insert(*curve);
                            continue;
                        };
                        match before.patterns[key].slot(*curve) {
                            None => carried = Carry::Unknown,
                            Some((instance, place)) => match before.patterns[key].carry(&now_laid[key], instance) {
                                Carry::To(to) => match now_laid[key].at(to, place) {
                                    Some(new) => {
                                        expected.insert(new);
                                    }
                                    None => carried = Carry::Unknown,
                                },
                                Carry::Gone if carried != Carry::Unknown => carried = Carry::Gone,
                                Carry::Gone | Carry::Unknown => carried = Carry::Unknown,
                            },
                        }
                    }
                    match carried {
                        Carry::Unknown => {
                            refuse(contour, "the copies it was cut from were laid with other curves (the source changed)");
                            rebound.push(contour);
                            continue;
                        }
                        Carry::Gone => {
                            // A copy the new count no longer lays: the pick names a place that is gone.
                            if current.is_some() {
                                refuse(contour, "the copy it was cut from is not laid any more and its id names another region");
                            }
                            rebound.push(contour);
                            continue;
                        }
                        Carry::To(_) => {}
                    }
                    if current.as_ref() == Some(&expected) {
                        rebound.push(contour);
                        continue;
                    }
                    if was.twins {
                        refuse(contour, "more than one region is cut from the curves it was cut from");
                        rebound.push(contour);
                        continue;
                    }
                    let sketch = doc.sketch(was.sketch).expect("recorded sketch");
                    let found: Vec<_> = closed_usable(&doc, sketch).filter(|c| curve_set(c) == expected).map(|c| c.id).collect();
                    match found.as_slice() {
                        [one] => rebound.push(*one),
                        [] if current.is_none() => rebound.push(contour),
                        [] => {
                            refuse(contour, "its id now names another region");
                            rebound.push(contour);
                        }
                        _ => {
                            refuse(contour, "more than one region is cut from the curves of its copy");
                            rebound.push(contour);
                        }
                    }
                }
                for sketch in &whole {
                    rebound.extend(roots(&doc, doc.sketch(*sketch).expect("relaid sketch")));
                }
                for (sketch, pattern) in full.iter().filter(|(sketch, _)| !whole.contains(sketch)) {
                    let rec = doc.sketch(*sketch).expect("relaid sketch");
                    rebound.extend(pattern_outer(&doc, rec, &now_laid[&(*sketch, *pattern)]));
                }
                let mut seen = BTreeSet::new();
                rebound.retain(|c| seen.insert(*c));
                if rebound != *contours && !rebound.is_empty() {
                    changes.push(ChangeFeature { node: node.id, spec: with_profiles(node.kind.clone(), rebound) });
                }
            }
            (changes, problems)
        };
        if !problems.is_empty() {
            return Err(Error::Rebuild(problems));
        }
        for change in changes {
            self.run(&OpRequest::Feature(FeatureOp::Change(Box::new(change))))?;
        }
        Ok(())
    }

    /// An operation that lost a contour it had, and driven projected curves that lost their edges.
    pub(crate) fn profile_problems(&self, before: &ProfileHealth, now: &ProfileHealth) -> Vec<String> {
        let relaid = now.patterns.iter().any(|(key, laid)| before.patterns.get(key).is_some_and(|was| was != laid));
        let why = if relaid {
            "QymCAD 0.2 lays the copies of a sketch pattern again with new ids when its count or step changes, and the server could not take these contours up again by pattern instance"
        } else {
            "their curves were removed, made construction or redrawn by this edit"
        };
        let mut problems = Vec::new();
        for (node, (asked, lost)) in &now.lost {
            // By id: an edit that brings one lost contour back and loses another is no better than before.
            if before.lost.get(node).is_some_and(|(_, was)| lost.is_subset(was)) {
                continue;
            }
            problems.push(format!(
                "{} ({}): {} of the {asked} contours of this operation would lose their curves in the sketch and be left out ({why}); edit refused atomically, the document is unchanged; {}",
                self.native_node_name(*node),
                node.raw(),
                lost.len(),
                if relaid {
                    "delete the pattern and the operations on it and create them again"
                } else {
                    "keep those curves, or pick the profile again in a new operation"
                }
            ));
        }
        for (sketch, gone) in &now.unknown {
            let new: Vec<_> = gone.iter().filter(|c| before.unknown.get(sketch).is_none_or(|was| !was.contains(c))).collect();
            if new.is_empty() {
                continue;
            }
            let node = self.sketch_node(*sketch).map_or(sketch.raw(), |n| n.raw());
            problems.push(format!(
                "{} ({node}): {} projected curves would lose the body edges they follow and stay where they were{}; edit refused atomically, the document is unchanged; delete the projection and what is built on it, make the edit, then project again",
                self.node_name(node),
                new.len(),
                if relaid { " (QymCAD 0.2 gives the edges new names when a sketch pattern's copies are laid again)" } else { "" }
            ));
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use crate::{test_scratch, BaseName, Num, PlaneRef, Session, SketchPatternKind};
    use qymcad_doc::{ValueInput, ValueKey};
    use qymcad_ops::{OpRequest, SetValue, ValueOp};

    /// D3-4 (R6-6): losses are compared by contour, not by count: a state that brings one lost contour back and loses
    /// another is a new loss. Both states are the app's own, reached with the native construction switch.
    #[test]
    fn a_loss_traded_for_another_is_a_new_loss() {
        use qymcad_doc::EntityUse;
        use qymcad_ops::{SetUse, SketchOp};
        let mut s = Session::new_part().unwrap();
        let sk = s.sketch_create(&PlaneRef::Base(BaseName::XY), None).unwrap();
        let a = s.sketch_circle(sk, &(-20.0).into(), &0.0.into(), &6.0.into(), false).unwrap();
        let b = s.sketch_circle(sk, &20.0.into(), &0.0.into(), &6.0.into(), false).unwrap();
        s.extrude(&serde_json::from_value(serde_json::json!({"sketch": sk, "height": 5, "op": "new_body"})).unwrap()).unwrap();
        let id = s.sketch_id(sk).unwrap();
        let entity = |s: &Session, raw| s.native.read().doc().sketch(id).unwrap().entities.ids().find(|e| e.raw() == raw).unwrap();
        let switch = |s: &mut Session, raw, usage| {
            let entities = vec![entity(s, raw)];
            s.run(&OpRequest::Sketch(SketchOp::SetConstruction(SetUse { sketch: id, entities, usage }))).unwrap();
            s.settle().unwrap();
        };
        switch(&mut s, a, EntityUse::Construction);
        let one = s.profile_health();
        assert!(s.profile_problems(&one, &one).is_empty());
        switch(&mut s, a, EntityUse::Geometry);
        switch(&mut s, b, EntityUse::Construction);
        let other = s.profile_health();
        let problems = s.profile_problems(&one, &other);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("1 of the 2 contours of this operation would lose their curves"), "{problems:?}");
    }

    /// A file that already holds an operation short of contours opens with the app's warning and is not refused, and an
    /// edit that does not add to the loss passes (round C, C1). The loss is authored with the native API, past the
    /// server boundary that would refuse it.
    #[test]
    fn a_document_opened_with_lost_contours_is_reported_and_stays_editable() {
        let path = test_scratch::path("lost-contours.qcad");
        let mut s = Session::new_part().unwrap();
        s.param_set("n", &3.0.into()).unwrap();
        s.param_set("free", &1.0.into()).unwrap();
        let sk = s.sketch_create(&PlaneRef::Base(BaseName::XY), None).unwrap();
        let circle = s.sketch_circle(sk, &0.0.into(), &0.0.into(), &6.0.into(), false).unwrap();
        let kind =
            SketchPatternKind::Linear { count: Num::Expr("n".into()), dx: 20.0.into(), dy: 0.0.into(), count2: None, dx2: None, dy2: None };
        s.sketch_pattern_create(sk, &[circle], &kind).unwrap();
        s.extrude(&serde_json::from_value(serde_json::json!({"sketch": sk, "height": 5, "op": "new_body"})).unwrap()).unwrap();
        let key = ValueKey::Param(s.param_id("n").unwrap());
        s.run(&OpRequest::Value(ValueOp::SetValue(SetValue { key, input: ValueInput::Literal(4.0) }))).unwrap();
        let lost = |rebuild: &crate::Rebuild| rebuild.warnings.iter().any(|w| w.message.contains("2 of the 3 contours"));
        assert!(lost(&s.current_rebuild()), "{:?}", s.current_rebuild().warnings);
        s.save_with_overwrite(Some(&path), false, false).unwrap();
        let (mut opened, report) = Session::open(&path).unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let edited = opened.param_set("free", &2.0.into()).unwrap();
        assert!(lost(&opened.current_rebuild()), "the loss is still reported: {:?}", edited.warnings);
        std::fs::remove_file(path).unwrap();
    }
}
