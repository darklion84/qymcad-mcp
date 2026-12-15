//! Lower descriptive selections to native queries, or freeze unsupported predicates to picks.

use crate::error::Result;
use crate::session::words;
use crate::topology::{picked, Axis, EdgeKind, Element, FaceKind, Role, Sel, SelectionKind};
use crate::{BodyId, Error, Id, Session, TopoId};
use qymcad_doc::{Axis3, Cardinality, ExtremeEnd, Lean, RoleFilter, TopoQuery as Q, TopoRef, TopoRole};
use qymcad_math::{Angle, Unit3, Vec3};
use qymcad_phrase::Said;
use qymcad_rebuild::BodyKey;
use std::collections::{BTreeMap, BTreeSet};

fn unit(dir: [f64; 3]) -> Result<Unit3> {
    let [x, y, z] = dir;
    Vec3 { x, y, z }.unit().ok_or_else(|| Error::Invalid("a direction needs a length".into()))
}

fn picks(ids: impl IntoIterator<Item = TopoId>) -> Q {
    Q::Picks(ids.into_iter().map(picked).collect())
}

fn role(role: Role) -> TopoRole {
    match role {
        Role::CapStart => TopoRole::CapStart,
        Role::CapEnd => TopoRole::CapEnd,
        Role::Wall => TopoRole::Wall,
        Role::Revolved => TopoRole::Revolved,
        Role::Hole => TopoRole::Hole,
        Role::Blend => TopoRole::Blend,
        Role::ShellWall => TopoRole::ShellWall,
    }
}

fn edge_matches(wanted: SelectionKind, actual: EdgeKind) -> bool {
    matches!(
        (wanted, actual),
        (SelectionKind::Line, EdgeKind::Line)
            | (SelectionKind::Circle, EdgeKind::Circle)
            | (SelectionKind::Arc | SelectionKind::Curve, EdgeKind::Arc)
            | (SelectionKind::Other | SelectionKind::Curve, EdgeKind::Other)
    )
}

fn face_matches(wanted: SelectionKind, actual: FaceKind) -> bool {
    matches!(
        (wanted, actual),
        (SelectionKind::Plane, FaceKind::Plane)
            | (SelectionKind::Cylinder, FaceKind::Cylinder)
            | (SelectionKind::Cone, FaceKind::Cone)
            | (SelectionKind::Sphere, FaceKind::Sphere)
            | (SelectionKind::Other, FaceKind::Other)
    )
}

pub(crate) fn unbuilt_body(key: BodyKey) -> Error {
    Error::NotFound(format!("body {} is not built", BodyId::from(key)))
}

impl Session {
    pub fn select_body(&mut self, body: Option<BodyId>, el: Element, sel: &Sel) -> Result<(BodyId, Vec<TopoId>, &'static str)> {
        let key = self.body_or_current(body)?;
        let (_, mut ids, mode) = self.selection(key, el, sel)?;
        ids.sort_unstable();
        Ok((key.into(), ids, mode))
    }

    pub(crate) fn selection(&mut self, key: BodyKey, el: Element, sel: &Sel) -> Result<(TopoRef, Vec<TopoId>, &'static str)> {
        if self.native.read().derived().body(key).is_none() {
            return Err(unbuilt_body(key));
        }
        let parts = selection_parts(sel);
        if parts > 512 {
            return Err(Error::Invalid(format!("selection has {parts} parts, at most 512: use ids or a broader description")));
        }
        let items = selection_items(sel);
        if items > MAX_SELECTION_ITEMS {
            return Err(Error::Invalid(format!(
                "selection has {items} ids and parts in all, at most {MAX_SELECTION_ITEMS}: use a broader description"
            )));
        }
        self.check_ids(key, el, sel)?;
        let (query, frozen) = self.lower_selection(key, el, sel)?;
        let mut reference = TopoRef { query, expect: Cardinality::Any };
        self.picks_hold(key, el, &reference.query)?;
        let ids = self.evaluate_selection(key, el, &reference)?;
        if frozen {
            reference.query = picks(ids.iter().copied());
            self.picks_hold(key, el, &reference.query)?;
        }
        let mode = if frozen || sel.is_ids() { "picks" } else { "query" };
        Ok((reference, ids, mode))
    }

    /// Resolve now and store the same persistent picks as the app.
    pub(crate) fn frozen_selection(
        &mut self,
        body: BodyKey,
        element: Element,
        selection: &Sel,
    ) -> Result<(TopoRef, Vec<TopoId>, &'static str)> {
        let (_, ids, _) = self.selection(body, element, selection)?;
        let reference = TopoRef { query: picks(ids.iter().copied()), expect: Cardinality::Any };
        self.picks_hold(body, element, &reference.query)?;
        Ok((reference, ids, "picks"))
    }

    /// Every pick in `query`, at any depth, must come back as itself: the native resolver carries a name it cannot
    /// find to another one or drops it, and either would change the selection without a word (a sibling branch of a
    /// union would hide the loss).
    fn picks_hold(&self, key: BodyKey, el: Element, query: &Q) -> Result<()> {
        match query {
            Q::Picks(picked) => {
                let reference = TopoRef { query: query.clone(), expect: Cardinality::Any };
                let wanted: BTreeSet<TopoId> = picked.iter().map(|pick| TopoId(pick.name.bits())).collect();
                let got: BTreeSet<TopoId> = self.evaluate_selection(key, el, &reference)?.into_iter().collect();
                if wanted == got {
                    return Ok(());
                }
                let list = |set: Vec<&TopoId>| set.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
                let name = if el == Element::Faces { "faces" } else { "edges" };
                let mut message = format!(
                    "{name} [{}] of body {} cannot be held by their persistent ids: QymCAD does not resolve these names back to the same elements",
                    list(wanted.difference(&got).collect()),
                    BodyId::from(key)
                );
                let extra: Vec<_> = got.difference(&wanted).collect();
                if !extra.is_empty() {
                    message.push_str(&format!(" (it would take [{}] instead)", list(extra)));
                }
                message.push_str(
                    "; select them with a description QymCAD stores as a query (edges_of, between, concave/convex, tangent_chain)",
                );
                Err(Error::Invalid(message))
            }
            Q::Adjacent { faces } => self.picks_hold(key, Element::Faces, faces),
            Q::Between { first, second } => {
                self.picks_hold(key, Element::Faces, first).and_then(|()| self.picks_hold(key, Element::Faces, second))
            }
            Q::TangentChain { seed, .. } => self.picks_hold(key, Element::Edges, seed),
            Q::Leaning { edges, .. } => self.picks_hold(key, el, edges),
            Q::Union { first, second } | Q::Minus { from: first, take: second } | Q::Filter { from: first, keep: second } => {
                self.picks_hold(key, el, first).and_then(|()| self.picks_hold(key, el, second))
            }
            _ => Ok(()),
        }
    }

    /// Every explicit id, at any depth, must name a current element of the right kind on this body. The native
    /// resolver would otherwise carry an absent name to another one (absorption, same recipe, the other piece) or
    /// drop it, so a stale, foreign or invented id must be refused before it reaches the query.
    fn check_ids(&self, key: BodyKey, el: Element, sel: &Sel) -> Result<()> {
        match sel {
            Sel::Ids(ids) => {
                let read = self.native.read();
                let body = read.derived().body(key).ok_or_else(|| unbuilt_body(key))?;
                let live: BTreeSet<TopoId> = match el {
                    Element::Faces => body.built.faces().iter().map(|face| face.name.into()).collect(),
                    Element::Edges => body.built.edges().iter().map(|edge| edge.name.into()).collect(),
                };
                let unknown: Vec<String> = ids.iter().filter(|id| !live.contains(id)).map(ToString::to_string).collect();
                if unknown.is_empty() {
                    return Ok(());
                }
                let name = if el == Element::Faces { "faces" } else { "edges" };
                Err(Error::NotFound(format!(
                    "{name} [{}] not on body {} (ids belong to one body and change with every feature: call topology on the current body)",
                    unknown.join(", "),
                    BodyId::from(key)
                )))
            }
            Sel::EdgesOf(faces) => self.check_ids(key, Element::Faces, faces),
            Sel::Between(a, b) => self.check_ids(key, Element::Faces, a).and_then(|()| self.check_ids(key, Element::Faces, b)),
            Sel::TangentChain { seed, .. } => self.check_ids(key, Element::Edges, seed),
            Sel::Union(members) => members.iter().try_for_each(|member| self.check_ids(key, el, member)),
            Sel::Minus(a, b) | Sel::And(a, b) => self.check_ids(key, el, a).and_then(|()| self.check_ids(key, el, b)),
            Sel::OfFeature { .. }
            | Sel::Kind(_)
            | Sel::Facing { .. }
            | Sel::Along { .. }
            | Sel::Concave
            | Sel::Convex
            | Sel::Extreme { .. }
            | Sel::Largest => Ok(()),
        }
    }

    fn evaluate_selection(&self, key: BodyKey, el: Element, reference: &TopoRef) -> Result<Vec<TopoId>> {
        let read = self.native.read();
        let derived = read.derived();
        let body = derived.body(key).ok_or_else(|| unbuilt_body(key))?;
        let matches = derived.resolve(reference, key).map_err(|error| Error::Invalid(words().say(&error.phrase())))?;
        // The faces of each name are counted once, not once per match: a body of many faces and a wide selection would
        // otherwise cost their product.
        let mut face_counts = BTreeMap::new();
        let mut edge_names = BTreeSet::new();
        if el == Element::Faces {
            for face in body.built.faces() {
                *face_counts.entry(face.name).or_insert(0_usize) += 1;
            }
        } else {
            edge_names.extend(body.built.edges().iter().map(|edge| edge.name));
        }
        let mut seen = BTreeSet::new();
        let mut ids = Vec::new();
        for name in matches {
            if !seen.insert(name) {
                continue;
            }
            if el == Element::Faces {
                let count = face_counts.get(&name).copied().unwrap_or(0);
                if count > 1 {
                    return Err(Error::Invalid(format!("ambiguous face id {}", name.bits())));
                }
                if count == 0 {
                    continue;
                }
            } else if !edge_names.contains(&name) {
                continue;
            }
            ids.push(name.into());
        }
        Ok(ids)
    }

    /// The answer of `evaluate_selection` as it was written first: the faces (or edges) of the body searched once per
    /// match. The test of the one-pass version holds it to this.
    #[cfg(test)]
    fn evaluate_selection_by_search(&self, key: BodyKey, el: Element, reference: &TopoRef) -> Result<Vec<TopoId>> {
        let read = self.native.read();
        let derived = read.derived();
        let body = derived.body(key).ok_or_else(|| unbuilt_body(key))?;
        let matches = derived.resolve(reference, key).map_err(|error| Error::Invalid(words().say(&error.phrase())))?;
        let mut seen = BTreeSet::new();
        let mut ids = Vec::new();
        for name in matches {
            if !seen.insert(name) {
                continue;
            }
            if el == Element::Faces {
                let count = body.built.faces().iter().filter(|face| face.name == name).count();
                if count > 1 {
                    return Err(Error::Invalid(format!("ambiguous face id {}", name.bits())));
                }
                if count == 0 {
                    continue;
                }
            } else if !body.built.edges().iter().any(|edge| edge.name == name) {
                continue;
            }
            ids.push(name.into());
        }
        Ok(ids)
    }

    fn lower_selection(&mut self, key: BodyKey, el: Element, sel: &Sel) -> Result<(Q, bool)> {
        let query = match sel {
            Sel::Ids(ids) => picks(ids.iter().copied()),
            Sel::OfFeature { feature, role: wanted } if el == Element::Faces => {
                let read = self.native.read();
                let doc = read.doc();
                let node = doc
                    .timeline()
                    .nodes()
                    .ids()
                    .find(|node| node.raw() == *feature)
                    .ok_or_else(|| Error::NotFound(format!("feature {feature}")))?;
                Q::OfNode { node, roles: wanted.map_or(RoleFilter::Every, |r| RoleFilter::Only(role(r))) }
            }
            Sel::Facing { dir, tol_deg } if el == Element::Faces => return self.facing_query(key, *dir, *tol_deg),
            Sel::Extreme { axis, max } if el == Element::Faces => Q::Extreme {
                axis: match axis {
                    Axis::X => Axis3::X,
                    Axis::Y => Axis3::Y,
                    Axis::Z => Axis3::Z,
                },
                end: if *max { ExtremeEnd::Greatest } else { ExtremeEnd::Least },
            },
            Sel::Largest if el == Element::Faces => Q::Largest,
            Sel::Concave | Sel::Convex if el == Element::Edges => Q::Leaning {
                edges: Box::new(Q::Adjacent { faces: Box::new(Q::Whole) }),
                lean: if matches!(sel, Sel::Concave) { Lean::Concave } else { Lean::Convex },
            },
            Sel::EdgesOf(faces) if el == Element::Edges => {
                let (faces, frozen) = self.lower_selection(key, Element::Faces, faces)?;
                return Ok((Q::Adjacent { faces: Box::new(faces) }, frozen));
            }
            Sel::TangentChain { seed, tol_deg } if el == Element::Edges => {
                let (seed, frozen) = self.lower_selection(key, el, seed)?;
                return Ok((Q::TangentChain { seed: Box::new(seed), within: Angle::degrees(*tol_deg) }, frozen));
            }
            Sel::Between(a, b) | Sel::Minus(a, b) | Sel::And(a, b) => {
                let child = if matches!(sel, Sel::Between(..)) {
                    if el != Element::Edges {
                        return Err(Error::Invalid("between selects edges".into()));
                    }
                    Element::Faces
                } else {
                    el
                };
                let (a, fixed_a) = self.lower_selection(key, child, a)?;
                let (b, fixed_b) = self.lower_selection(key, child, b)?;
                let first = Box::new(a);
                let second = Box::new(b);
                let query = match sel {
                    Sel::Between(..) => Q::Between { first, second },
                    Sel::Minus(..) => Q::Minus { from: first, take: second },
                    _ => Q::Filter { from: first, keep: second },
                };
                return Ok((query, fixed_a || fixed_b));
            }
            Sel::Union(members) => {
                let mut frozen = false;
                let queries = members
                    .iter()
                    .map(|member| {
                        let (query, fixed) = self.lower_selection(key, el, member)?;
                        frozen |= fixed;
                        Ok(query)
                    })
                    .collect::<Result<Vec<_>>>()?;
                return Ok((balanced_union(queries), frozen));
            }
            Sel::Kind(_) | Sel::Along { .. } | Sel::Largest | Sel::Extreme { .. } => {
                return Ok((picks(self.local_selection(key, el, sel)?), true));
            }
            Sel::Concave | Sel::Convex => {
                let kind = if matches!(sel, Sel::Concave) { "concave" } else { "convex" };
                return Err(Error::Invalid(format!("`{kind}` cannot select faces: it tests how two faces meet at an edge")));
            }
            Sel::Facing { .. } => return Err(Error::Invalid(
                "`facing` cannot select edges: it tests face normals; use `along` for edge directions or {\"edges_of\": {\"facing\": ...}}"
                    .into(),
            )),
            _ => return Err(Error::Invalid("selection does not apply to this element type".into())),
        };
        Ok((query, false))
    }

    /// QymCAD 0.2 judges a face by the mean normal of its mesh (`qymcad-rebuild/src/resolve.rs:498-505`): a rounded rim
    /// about the direction lands in it, a full cylinder or torus with a sign set by mesh noise. Keep the planar faces, as
    /// 0.1.1 did in effect (round C, C10), and hold them as picks, as a kind is (round D3, D3-9): a stored mean-normal
    /// query would take a curved face that a later rebuild gives the body. Only the faces chosen are held, so only
    /// they must resolve back. Out of line: a deep union recurses through here.
    #[inline(never)]
    fn facing_query(&mut self, key: BodyKey, dir: [f64; 3], tol_deg: f64) -> Result<(Q, bool)> {
        let oriented = Q::Oriented { direction: unit(dir)?, within: Angle::degrees(tol_deg) };
        let planes: BTreeSet<TopoId> = self.local_selection(key, Element::Faces, &Sel::Kind(SelectionKind::Plane))?.into_iter().collect();
        let found = self.evaluate_selection(key, Element::Faces, &TopoRef { query: oriented, expect: Cardinality::Any })?;
        Ok((picks(found.into_iter().filter(|face| planes.contains(face))), true))
    }

    fn local_selection(&mut self, key: BodyKey, el: Element, sel: &Sel) -> Result<Vec<TopoId>> {
        if let Sel::Kind(kind) = sel {
            let face_kind = matches!(kind, SelectionKind::Plane | SelectionKind::Cylinder | SelectionKind::Cone | SelectionKind::Sphere);
            if *kind != SelectionKind::Other && (el == Element::Faces) != face_kind {
                let name = format!("{kind:?}").to_lowercase();
                let element = if el == Element::Faces { "faces" } else { "edges" };
                return Err(Error::Invalid(format!("kind {name} cannot select {element}")));
            }
        }
        let topology = self.read_topology(key, false)?;
        Ok(match (el, sel) {
            (Element::Faces, Sel::Kind(kind)) => {
                topology.faces.iter().filter(|face| face_matches(*kind, face.kind)).map(|face| face.id).collect()
            }
            (Element::Edges, Sel::Kind(kind)) => {
                topology.edges.iter().filter(|edge| edge_matches(*kind, edge.kind)).map(|edge| edge.id).collect()
            }
            (Element::Edges, Sel::Along { dir, tol_deg }) => {
                let dir = unit(*dir)?.get();
                let cos = tol_deg.to_radians().cos();
                topology
                    .edges
                    .iter()
                    .filter(|edge| edge.kind == EdgeKind::Line)
                    .filter_map(|edge| {
                        let v = Vec3 { x: edge.b[0] - edge.a[0], y: edge.b[1] - edge.a[1], z: edge.b[2] - edge.a[2] }.unit()?;
                        (dir.dot(v.get()).abs() >= cos).then_some(edge.id)
                    })
                    .collect()
            }
            (Element::Edges, Sel::Largest) => {
                let unmeasured: Vec<String> = topology.edges.iter().filter(|e| e.length.is_none()).map(|e| e.id.to_string()).collect();
                if !unmeasured.is_empty() {
                    return Err(Error::Invalid(format!(
                        "\"largest\" cannot rank the edges of this body: QymCAD reports no length for edges [{}]; select by ids from topology or another description",
                        unmeasured.join(", ")
                    )));
                }
                let lengths = topology.edges.iter().filter_map(|e| Some((e.id, e.length?)));
                extremes(lengths, true)
            }
            (Element::Edges, Sel::Extreme { axis, max }) => {
                let index = match axis {
                    Axis::X => 0,
                    Axis::Y => 1,
                    Axis::Z => 2,
                };
                extremes(topology.edges.iter().map(|e| (e.id, e.mid[index])), *max)
            }
            _ => return Err(Error::Invalid("selection does not apply to this element type".into())),
        })
    }

    pub fn corner_omission_note(&self, body: Id, sel: &Sel) -> Result<Option<String>> {
        self.corner_note(body.into(), sel)
    }

    pub fn corner_note(&self, body: BodyId, sel: &Sel) -> Result<Option<String>> {
        let key = self.body_key(body)?;
        let read = self.native.read();
        let native = read.derived().body(key).ok_or_else(|| unbuilt_body(key))?;
        let count = native.lines.iter().filter(|line| matches!(line.junction, qymcad_kernel_port::Junction::Sharp { lean: None })).count();
        Ok((count > 0 && sel.corner_filters() != (false, false) && !requires_both_signs(sel))
            .then(|| format!("{count} {} an uncertain corner direction", if count == 1 { "edge has" } else { "edges have" })))
    }

    pub fn empty_corner_hint(&self, body: BodyId, sel: &Sel) -> Option<String> {
        let (concave, convex) = sel.corner_filters();
        if !concave && !convex {
            return None;
        }
        let key = self.body_key(body).ok()?;
        let read = self.native.read();
        let lines = &read.derived().body(key)?.lines;
        let count = |lean| lines.iter().filter(|line| line.junction == qymcad_kernel_port::Junction::Sharp { lean: Some(lean) }).count();
        let (inward, outward) = (count(Lean::Concave), count(Lean::Convex));
        let single = |count, side, opposite, other| {
            let other_word = edge_word(opposite);
            if count == 0 {
                format!("0 {side} edges; this body has {opposite} {other} {other_word}")
            } else {
                format!(
                    "this body has {count} {side} {}, but none survives the rest of the selection; it has {opposite} {other} {other_word}",
                    edge_word(count)
                )
            }
        };
        let mut hint = match (concave, convex) {
            (true, false) => single(inward, "concave (inward)", outward, "convex"),
            (false, true) => single(outward, "convex (outward)", inward, "concave"),
            _ => {
                let contradiction = if requires_both_signs(sel) { " (no edge is both)" } else { "" };
                format!("0 selected concave (inward) or convex (outward) edges{contradiction}; this body has {inward} concave and {outward} convex edges")
            }
        };
        let doc = read.doc();
        let mut makers = std::collections::BTreeSet::new();
        for face in read.derived().body(key)?.built.faces() {
            if let Some(name) = read.derived().names().face_name(face.name) {
                makers.insert(name.node.bits());
            }
        }
        let matching = doc
            .timeline()
            .in_order()
            .filter(|node| {
                matches!(node.kind, qymcad_doc::FeatureKind::Prism(_) | qymcad_doc::FeatureKind::Revolve(_))
                    && makers.contains(&node.id.raw())
            })
            .take(2)
            .count();
        if matching > 1 {
            hint.push_str("; for a junction between named features use {\"between\": [{\"of_feature\": \"X\", \"role\": \"wall\"}, {\"of_feature\": \"Y\", \"role\": \"cap_end\"}]}");
        }
        Some(hint)
    }
}

fn extremes(rows: impl Iterator<Item = (TopoId, f64)> + Clone, max: bool) -> Vec<TopoId> {
    let best = rows.clone().map(|(_, v)| v).reduce(if max { f64::max } else { f64::min });
    rows.filter_map(|(id, v)| best.filter(|best| (v - best).abs() <= 1e-6).map(|_| id)).collect()
}

fn balanced_union(mut queries: Vec<Q>) -> Q {
    match queries.len() {
        0 => Q::Picks(Vec::new()),
        1 => queries.pop().expect("single query"),
        n => {
            let second = queries.split_off(n / 2);
            Q::Union { first: Box::new(balanced_union(queries)), second: Box::new(balanced_union(second)) }
        }
    }
}

/// The most ids and parts one selection holds in all (U7 F2): a union of id lists counts as one part above, and each
/// of its lists is checked against the body on its own.
pub const MAX_SELECTION_ITEMS: usize = 10_000;

/// Every id and every part of a selection, an id list and each of its ids included.
fn selection_items(sel: &Sel) -> usize {
    match sel {
        Sel::Ids(ids) => 1 + ids.len(),
        Sel::Union(v) => 1 + v.iter().map(selection_items).sum::<usize>(),
        Sel::EdgesOf(a) | Sel::TangentChain { seed: a, .. } => 1 + selection_items(a),
        Sel::Between(a, b) | Sel::Minus(a, b) | Sel::And(a, b) => 1 + selection_items(a) + selection_items(b),
        _ => 1,
    }
}

fn selection_parts(sel: &Sel) -> usize {
    match sel {
        Sel::Union(v) if v.iter().all(Sel::is_ids) => 1,
        Sel::Union(v) => 1 + v.iter().map(selection_parts).sum::<usize>(),
        Sel::EdgesOf(a) | Sel::TangentChain { seed: a, .. } => 1 + selection_parts(a),
        Sel::Between(a, b) | Sel::Minus(a, b) | Sel::And(a, b) => 1 + selection_parts(a) + selection_parts(b),
        _ => 1,
    }
}

fn edge_word(count: usize) -> &'static str {
    if count == 1 {
        "edge"
    } else {
        "edges"
    }
}

fn requires_both_signs(sel: &Sel) -> bool {
    fn required(sel: &Sel) -> (bool, bool) {
        match sel {
            Sel::Concave => (true, false),
            Sel::Convex => (false, true),
            Sel::And(first, second) => {
                let (a, b) = required(first);
                let (c, d) = required(second);
                (a || c, b || d)
            }
            _ => (false, false),
        }
    }
    required(sel) == (true, true)
}

impl Session {
    pub(crate) fn vertex_pick(&mut self, body: BodyKey, edge: TopoId, end: crate::VertexEnd) -> Result<(TopoRef, qymcad_math::Point3)> {
        self.explicit_datum_pick(body, Element::Edges, edge)?;
        let read = self.native.read();
        let derived = read.derived();
        let native = derived.body(body).ok_or_else(|| unbuilt_body(body))?;
        let wanted = match end {
            crate::VertexEnd::Start => qymcad_kernel_port::EdgeEnds::Start,
            crate::VertexEnd::End => qymcad_kernel_port::EdgeEnds::Finish,
        };
        let vertex = native
            .vertices
            .iter()
            .find(|v| v.edges.iter().any(|e| e.edge.bits() == edge.0 && (e.ends == wanted || e.ends == qymcad_kernel_port::EdgeEnds::Both)))
            .ok_or_else(|| Error::NotFound(format!("{} vertex of edge {edge} of body {}", end.label(), BodyId::from(body))))?;
        let pick = crate::topology::one_pick(vertex.name.into());
        let matches = derived.resolve(&pick, body).map_err(|error| Error::Invalid(words().say(&error.phrase())))?;
        if matches.iter().copied().ne([vertex.name]) {
            return Err(Error::Invalid(format!("the {} vertex of edge {edge} cannot be held by its persistent id", end.label())));
        }
        Ok((pick, vertex.at))
    }

    pub(crate) fn single_face(&mut self, body: BodyKey, selection: &Sel) -> Result<(TopoRef, TopoId, &'static str)> {
        let (mut reference, ids, storage) = self.selection(body, Element::Faces, selection)?;
        let [id] = ids.as_slice() else {
            return Err(Error::Invalid(format!(
                "the face selection must match exactly one face of body {}, it matched {ids:?}",
                BodyId::from(body)
            )));
        };
        reference.expect = Cardinality::One;
        Ok((reference, *id, storage))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ArrayDir, PrimitiveSpec};

    /// The one-pass count answers as the search per match did, on a body of several faces and edges, for a selection
    /// of every kind of match: all the ids, some that are no element of the body, a native query of faces, one of edges.
    #[test]
    fn counting_the_faces_once_answers_as_the_search_per_match_did() {
        let mut s = Session::new_part().unwrap();
        s.primitive(&PrimitiveSpec::Prism { r: 10.0.into(), h: 5.0.into(), n: 12.0.into() }, &crate::Placement::Origin, None).unwrap();
        let dir = |dx: f64, count: f64| ArrayDir { dx: dx.into(), dy: 0.0.into(), dz: 0.0.into(), count: count.into() };
        s.linear_array(None, &dir(30.0, 4.0), None, None).unwrap();
        let key = s.body_or_current(None).unwrap();
        let topology = s.read_topology(key, false).unwrap();
        assert!(topology.faces.len() >= 4 * 14, "{}", topology.faces.len());
        let all_faces: Vec<TopoId> = topology.faces.iter().map(|face| face.id).collect();
        let all_edges: Vec<TopoId> = topology.edges.iter().map(|edge| edge.id).collect();
        let mut stray = all_faces.clone();
        stray.push(TopoId(7));
        let queries = [
            (Element::Faces, picks(all_faces.iter().copied())),
            (Element::Faces, picks(stray)),
            (Element::Faces, picks(all_faces.iter().rev().step_by(3).copied())),
            (Element::Faces, Q::Largest),
            (Element::Faces, Q::Extreme { axis: Axis3::Z, end: ExtremeEnd::Greatest }),
            (Element::Edges, picks(all_edges.iter().copied())),
            (Element::Edges, picks(all_edges.iter().step_by(2).copied())),
            (Element::Edges, Q::Adjacent { faces: Box::new(Q::Whole) }),
        ];
        for (el, query) in queries {
            let reference = TopoRef { query, expect: Cardinality::Any };
            let now = s.evaluate_selection(key, el, &reference);
            let before = s.evaluate_selection_by_search(key, el, &reference);
            assert_eq!(format!("{now:?}"), format!("{before:?}"), "{el:?} {reference:?}");
            assert!(now.is_ok(), "{now:?}");
        }
    }
}
