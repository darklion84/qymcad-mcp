//! Profiles of operations across a relaid sketch pattern, and the edits that leave a profile or a projection without
//! its curves.
//!
//! QymCAD 0.2 lays the copies of a sketch pattern again, with new ids, whenever its count or its step changes
//! (`qymcad-ops/src/sketch/counts.rs`, `relay_pattern`); an operation keeps the ids of the old contours and is built
//! from the source alone (`NodeNote::ContoursLost`). The 0.1.1 server took the profiles up again by pattern instance
//! (`legacy/engine-0.1.1/src/sketch/patterns.rs`, `rebind_pattern_profiles`); so does this, in the same call, with the
//! app's own `FeatureOp::Change`. An edit that still leaves an operation short of contours, or a driven projection
//! without its source edges, is refused by [`Session::check_health`].

use crate::session::Session;
use crate::Result;
use qymcad_doc::{
    ContourAsked, ContourClosure, ContourRec, ContourUse, DocView, EntityRec, FeatureKind, Id, Node, PatternRec, ProjectionFollow,
    ProjectionSource, SketchRec,
};
use qymcad_ops::{ChangeFeature, FeatureOp, OpRequest};
use qymcad_rebuild::NodeOutcome;
use std::collections::{BTreeMap, BTreeSet};

type Curves = BTreeSet<Id<EntityRec>>;

/// The copies of one pattern as laid: instance `i` (the source is 0) holds `copies[(i - 1) * chunk..i * chunk]`, the
/// curves copied in the same order for every instance (`copy_through`).
#[derive(Clone, Debug, PartialEq)]
struct Laid {
    source: Vec<Id<EntityRec>>,
    copies: Vec<Id<EntityRec>>,
    /// Copy instances, the source not counted: the highest instance of an image point, or one for a mirror.
    instances: usize,
}

impl Laid {
    fn of(pattern: &PatternRec) -> Self {
        let imaged = pattern.images.iter().map(|image| image.instance as usize).max();
        let instances = imaged.unwrap_or(usize::from(!pattern.copies.is_empty()));
        Laid { source: pattern.source.clone(), copies: pattern.copies.clone(), instances }
    }

    fn chunk(&self) -> Option<usize> {
        match self.instances {
            0 => self.copies.is_empty().then_some(0),
            n => self.copies.len().is_multiple_of(n).then_some(self.copies.len() / n),
        }
    }

    /// The instance (from 1) and the place within it of a copied curve.
    fn slot(&self, curve: Id<EntityRec>) -> Option<(usize, usize)> {
        let chunk = self.chunk().filter(|c| *c > 0)?;
        let at = self.copies.iter().position(|c| *c == curve)?;
        Some((at / chunk + 1, at % chunk))
    }

    fn at(&self, instance: usize, place: usize) -> Option<Id<EntityRec>> {
        let chunk = self.chunk()?;
        if instance == 0 || instance > self.instances || place >= chunk {
            return None;
        }
        self.copies.get((instance - 1) * chunk + place).copied()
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

/// A closed contour's sketch and the curves of its boundary.
type Boundary = (Id<SketchRec>, Vec<Id<EntityRec>>);

/// What the profiles of the operations and the projections stand on, read at a call boundary.
#[derive(Default)]
pub(crate) struct ProfileHealth {
    patterns: BTreeMap<(Id<SketchRec>, Id<PatternRec>), Laid>,
    /// The sketch and the boundary curves of every usable contour an operation reads.
    boundaries: BTreeMap<Id<ContourRec>, Boundary>,
    /// Operations that hold every contour of a pattern (the default profile is every top-level contour): they take up
    /// the copies of a new count, as the 0.1.1 server gave them every contour again.
    full: BTreeSet<(Id<Node>, Id<PatternRec>)>,
    /// Each operation with profile contours that are no region now: how many it names, and how many are lost.
    lost: BTreeMap<Id<Node>, (usize, usize)>,
    /// Driven projected curves whose source edges are gone while the body they were taken from is built.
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

/// The closed, usable contours of `sketch` cut from the curves of one group of `laid` alone.
fn pattern_contours(doc: &DocView<'_>, sketch: &SketchRec, laid: &Laid) -> Vec<Id<ContourRec>> {
    let groups = laid.groups();
    sketch
        .contours
        .iter()
        .filter(|c| c.closure == ContourClosure::Closed && !c.boundary.is_empty() && usable(doc, c.id))
        .filter(|c| groups.iter().any(|group| c.boundary.iter().all(|curve| group.contains(curve))))
        .map(|c| c.id)
        .collect()
}

impl Session {
    pub(crate) fn profile_health(&self) -> ProfileHealth {
        let read = self.native.read();
        let doc = read.doc();
        let derived = read.derived();
        let mut health = ProfileHealth::default();
        for sketch in doc.sketches().iter() {
            for pattern in sketch.patterns.iter() {
                health.patterns.insert((sketch.id, pattern.id), Laid::of(pattern));
            }
        }
        for node in doc.timeline().in_order() {
            let Some(contours) = profiles(&node.kind) else { continue };
            for contour in contours.iter().copied().filter(|c| usable(&doc, *c)) {
                let Some(sketch) = doc.sketch_of(qymcad_doc::AnyId::Contour(contour)).and_then(|id| doc.sketch(id)) else { continue };
                let boundary = sketch.contours.get(contour).map(|c| c.boundary.clone()).unwrap_or_default();
                health.boundaries.insert(contour, (sketch.id, boundary));
            }
            for sketch in doc.sketches().iter().filter(|s| contours.iter().any(|c| s.contours.get(*c).is_some())) {
                for pattern in sketch.patterns.iter() {
                    let all = pattern_contours(&doc, sketch, &Laid::of(pattern));
                    if !all.is_empty() && all.iter().all(|c| contours.contains(c)) {
                        health.full.insert((node.id, pattern.id));
                    }
                }
            }
        }
        for node in doc.timeline().in_order() {
            // What the app says in `NodeNote::ContoursLost`, and also when every contour is lost and the node fails.
            let Some(contours) = profiles(&node.kind).filter(|c| !c.is_empty()) else { continue };
            let lost = contours.iter().filter(|c| !usable(&doc, **c)).count();
            if lost > 0 {
                health.lost.insert(node.id, (contours.len(), lost));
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
                    derived.nodes().get(&body.node).is_some_and(|n| n.outcome == NodeOutcome::Built)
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
    /// contour of instance `i` becomes the new contour of instance `i`; an operation that held every contour of the
    /// pattern holds every contour of the new count; a contour of an instance that is gone from a partial pick, or one
    /// that cannot be matched, is left for [`Self::profile_problems`] to refuse.
    pub(crate) fn rebind_profiles(&mut self, before: &ProfileHealth) -> Result<()> {
        let changes = {
            let read = self.native.read();
            let doc = read.doc();
            let mut now = BTreeMap::new();
            for sketch in doc.sketches().iter() {
                for pattern in sketch.patterns.iter() {
                    now.insert((sketch.id, pattern.id), Laid::of(pattern));
                }
            }
            let relaid: BTreeSet<_> =
                before.patterns.iter().filter(|(key, laid)| now.get(*key).is_some_and(|n| n != *laid)).map(|(key, _)| *key).collect();
            if relaid.is_empty() {
                return Ok(());
            }
            let mut changes = Vec::new();
            for node in doc.timeline().in_order() {
                let Some(contours) = profiles(&node.kind) else { continue };
                let mut rebound = Vec::with_capacity(contours.len());
                for contour in contours.iter().copied() {
                    let Some((sketch, boundary)) = before.boundaries.get(&contour).filter(|_| !usable(&doc, contour)) else {
                        rebound.push(contour);
                        continue;
                    };
                    let Some(rec) = doc.sketch(*sketch) else {
                        rebound.push(contour);
                        continue;
                    };
                    let mut mapped = Curves::new();
                    let mut vanished = None;
                    let mut unknown = false;
                    for curve in boundary {
                        let owner =
                            relaid.iter().filter(|(s, _)| s == sketch).find_map(|key| Some((key, before.patterns[key].slot(*curve)?)));
                        match owner {
                            None => {
                                mapped.insert(*curve);
                            }
                            Some((key, (instance, place))) => match now[key].at(instance, place) {
                                Some(new) => {
                                    mapped.insert(new);
                                }
                                None if now[key].chunk().is_some() && instance > now[key].instances => vanished = Some(key.1),
                                None => unknown = true,
                            },
                        }
                    }
                    if let Some(pattern) = vanished.filter(|_| !unknown) {
                        // A copy the new count no longer lays: the profile drops it when it held the whole pattern.
                        if !before.full.contains(&(node.id, pattern)) {
                            rebound.push(contour);
                        }
                        continue;
                    }
                    let found: Vec<_> = rec
                        .contours
                        .iter()
                        .filter(|c| c.closure == ContourClosure::Closed && usable(&doc, c.id))
                        .filter(|c| c.boundary.iter().copied().collect::<Curves>() == mapped)
                        .map(|c| c.id)
                        .collect();
                    rebound.push(if let ([one], false) = (found.as_slice(), unknown) { *one } else { contour });
                }
                for ((sketch, pattern), laid) in now.iter().filter(|(key, _)| relaid.contains(key)) {
                    if before.full.contains(&(node.id, *pattern)) {
                        let rec = doc.sketch(*sketch).expect("listed sketch");
                        rebound.extend(pattern_contours(&doc, rec, laid).into_iter().filter(|c| !rebound.contains(c)).collect::<Vec<_>>());
                    }
                }
                let mut seen = BTreeSet::new();
                rebound.retain(|c| seen.insert(*c));
                if rebound != *contours && !rebound.is_empty() {
                    changes.push(ChangeFeature { node: node.id, spec: with_profiles(node.kind.clone(), rebound) });
                }
            }
            changes
        };
        for change in changes {
            self.run(&OpRequest::Feature(FeatureOp::Change(Box::new(change))))?;
        }
        Ok(())
    }

    /// An operation that lost more contours than before the edit, and driven projected curves that lost their edges.
    pub(crate) fn profile_problems(&self, before: &ProfileHealth, now: &ProfileHealth) -> Vec<String> {
        let relaid = now.patterns.iter().any(|(key, laid)| before.patterns.get(key).is_some_and(|was| was != laid));
        let why = if relaid {
            "QymCAD 0.2 lays the copies of a sketch pattern again with new ids when its count or step changes, and the server could not take these contours up again by pattern instance"
        } else {
            "their curves were removed, made construction or redrawn by this edit"
        };
        let mut problems = Vec::new();
        for (node, (asked, lost)) in &now.lost {
            if before.lost.get(node).is_some_and(|(_, was)| was >= lost) {
                continue;
            }
            problems.push(format!(
                "{} ({}): {lost} of the {asked} contours of this operation would lose their curves in the sketch and be left out ({why}); edit refused atomically, the document is unchanged; {}",
                self.native_node_name(*node),
                node.raw(),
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
