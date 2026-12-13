//! Surface tools that make a NEW sheet beside their source: the app's FaceCopy, OffsetSurface and Patch records
//! (`qymcad-part/src/dress/sheets.rs`), with re-picks. The source is read, not consumed; several faces make ONE sheet.
//! Faces and edges are stored as the app stores them, as picks of the persistent names they matched. The joins that
//! consume their inputs (Replace face, Stitch, Trim) are in `sheet_joins.rs`.

use crate::error::{Error, Result};
use crate::session::{words, Rebuild, Session};
use crate::topology::{Element, Sel, TopoId};
use crate::value::Num;
use crate::{BodyId, Id};
use qymcad_doc::{Cardinality, FaceCopyFeature, FeatureKind, Node, OffsetSurfaceFeature, PatchFeature, PatchMeeting, TopoRef};
use qymcad_phrase::{key, Phrase};
use qymcad_rebuild::BodyKey;
use serde_json::json;

/// The app's Offset surface field range (`qymcad-ops/src/feature/surface.rs`: an offset either way up to `LONGEST`,
/// `Limits::MAX_SKETCH_LENGTH` = 10000 mm). Zero is allowed: a copy in place.
pub(crate) const OFFSET_LIMIT: f64 = 10_000.0;

/// The app's Stitch gap field (`qymcad-ops/src/feature/surface.rs`, `GAP`; default `STITCH_GAP`,
/// `qymcad-part/src/dress/sheets.rs:33`): the default and the range.
pub const STITCH_TOLERANCE_DEFAULT: f64 = 0.01;
const STITCH_TOLERANCE_RANGE: (f64, f64) = (1e-6, 10.0);

/// The app's weld of edge ends in the Patch pre-check (`qymcad-math` `tol::WELD`): ends within it meet, an edge whose ends
/// lie within it is a ring.
const WELD: f64 = 1e-4;

/// An edge as the Patch pre-check reads it: its id and its two ends.
type EdgeEnds = (TopoId, [f64; 3], [f64; 3]);

pub(crate) fn stitch_tolerance(v: f64) -> Result<f64> {
    let (lo, hi) = STITCH_TOLERANCE_RANGE;
    if !(v.is_finite() && (lo..=hi).contains(&v)) {
        return Err(Error::Invalid(format!("stitch tolerance must be finite and within 1e-6..10 mm (the app's range), got {v}")));
    }
    Ok(v)
}

pub(crate) fn offset_distance(v: f64) -> Result<f64> {
    if !(v.is_finite() && v.abs() <= OFFSET_LIMIT) {
        return Err(Error::Invalid(format!(
            "offset distance must be finite and within -{OFFSET_LIMIT}..{OFFSET_LIMIT} mm (the app's range), got {v}"
        )));
    }
    Ok(v)
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

fn is_ring(edge: &EdgeEnds) -> bool {
    dist(edge.1, edge.2) <= WELD
}

/// WHETHER THE PICKED EDGES CLOSE A BOUNDARY, the app's rule (`Patch::check`, `qymcad-part/src/dress/sheets.rs:305-325`):
/// a ring closes on itself, and every end of an open edge meets exactly one other end within the weld.
pub(crate) fn patch_boundary(edges: &[EdgeEnds]) -> bool {
    let ends: Vec<[f64; 3]> = edges.iter().filter(|e| !is_ring(e)).flat_map(|e| [e.1, e.2]).collect();
    !edges.is_empty() && ends.iter().all(|at| ends.iter().filter(|other| dist(**other, *at) <= WELD).count() == 2)
}

/// How many separate boundaries the picked edges make: every ring is one, and the other edges join into one where their
/// ends meet. A patch spans ONE (F-199).
pub(crate) fn patch_loops(edges: &[EdgeEnds]) -> usize {
    let open: Vec<&EdgeEnds> = edges.iter().filter(|e| !is_ring(e)).collect();
    let rings = edges.len() - open.len();
    let mut group: Vec<usize> = (0..open.len()).collect();
    fn root(group: &mut [usize], i: usize) -> usize {
        let mut r = i;
        while group[r] != r {
            r = group[r];
        }
        group[i] = r;
        r
    }
    for i in 0..open.len() {
        for j in i + 1..open.len() {
            let (p, q) = (open[i], open[j]);
            if [(p.1, q.1), (p.1, q.2), (p.2, q.1), (p.2, q.2)].iter().any(|(a, b)| dist(*a, *b) <= WELD) {
                let (ri, rj) = (root(&mut group, i), root(&mut group, j));
                group[ri] = rj;
            }
        }
    }
    let chains: std::collections::BTreeSet<usize> = (0..open.len()).map(|i| root(&mut group, i)).collect();
    rings + chains.len()
}

impl Session {
    /// The node `feature` when it is of the tool `word`.
    pub(crate) fn surface_node(&self, feature: Id, word: &str) -> Result<(qymcad_doc::Id<Node>, FeatureKind)> {
        let node = self.timeline_node(feature).ok_or_else(|| Error::NotFound(format!("feature {feature}")))?;
        let matches = matches!(
            (&node.kind, word),
            (FeatureKind::FaceCopy(_), "face_copy")
                | (FeatureKind::OffsetSurface(_), "offset_surface")
                | (FeatureKind::Patch(_), "patch")
                | (FeatureKind::SurfaceReplace(_), "surface_replace")
                | (FeatureKind::Stitch(_), "stitch")
                | (FeatureKind::Trim(_), "trim")
        );
        if !matches {
            return Err(Error::Invalid(format!("feature {feature} is not a {word} feature")));
        }
        Ok((node.id, node.kind))
    }

    /// The faces of `source` that `sel` resolves to, as ids and as the app's stored picks. An empty set is refused (the
    /// app's `msg-faces-not-found`).
    pub(crate) fn surface_faces(&mut self, source: BodyKey, sel: &Sel, what: &str) -> Result<(TopoRef, Vec<TopoId>)> {
        let (_, mut ids, _) = self.selection(source, Element::Faces, sel)?;
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return Err(Error::Invalid(format!("the {what} face selection matched no face of body {}", BodyId::from(source))));
        }
        let (mut reference, ids, _) = self.selection(source, Element::Faces, &Sel::Ids(ids))?;
        reference.expect = Cardinality::AtLeastOne;
        Ok((reference, ids))
    }

    /// Copy faces into a new sheet body (the app's Copy faces). Returns the node (also the sheet's id), the face ids and
    /// the report.
    pub fn face_copy(&mut self, body: Option<BodyId>, faces: &Sel, name: Option<&str>) -> Result<(Id, Vec<TopoId>, Rebuild)> {
        let source = self.modifier_source(body)?;
        let (faces, ids) = self.surface_faces(source, faces, "copy")?;
        let spec = FeatureKind::FaceCopy(FaceCopyFeature { source: source.into(), faces });
        let (id, report) = self.create_feature(self.body_owner(source), spec, name, "face_copy", json!({"name":name}))?;
        Ok((id, ids, report))
    }

    /// Replace the faces of an existing FaceCopy node, rebuilding what depends on it.
    pub fn repick_face_copy(&mut self, feature: Id, faces: &Sel) -> Result<(Id, Vec<TopoId>, Rebuild)> {
        let (node, kind) = self.surface_node(feature, "face_copy")?;
        let FeatureKind::FaceCopy(mut spec) = kind else { unreachable!("checked kind") };
        let (reference, ids) = self.surface_faces(spec.source.into(), faces, "copy")?;
        spec.faces = reference;
        self.change_finish(node, FeatureKind::FaceCopy(spec), "face_copy")?;
        Ok((feature, ids, self.current_rebuild()))
    }

    /// Move faces along their normals into a new sheet body (the app's Offset surface): outward of a solid is positive,
    /// zero is a copy in place. `dist` is a feature dimension (`dist`), editable with `dimension_set`.
    pub fn offset_surface(
        &mut self,
        body: Option<BodyId>,
        faces: &Sel,
        dist: &Num,
        name: Option<&str>,
    ) -> Result<(Id, Vec<TopoId>, Rebuild)> {
        let source = self.modifier_source(body)?;
        offset_distance(self.eval_num(dist)?)?;
        let (faces, ids) = self.surface_faces(source, faces, "offset")?;
        let spec = FeatureKind::OffsetSurface(OffsetSurfaceFeature {
            source: source.into(),
            faces,
            offset: qymcad_doc::Value::typed(dist.input()?),
        });
        let (id, report) = self.create_feature(self.body_owner(source), spec, name, "offset_surface", json!({"name":name}))?;
        Ok((id, ids, report))
    }

    /// Replace the faces of an existing OffsetSurface node; the distance formula stays.
    pub fn repick_offset_surface(&mut self, feature: Id, faces: &Sel) -> Result<(Id, Vec<TopoId>, Rebuild)> {
        let (node, kind) = self.surface_node(feature, "offset_surface")?;
        let FeatureKind::OffsetSurface(mut spec) = kind else { unreachable!("checked kind") };
        let (reference, ids) = self.surface_faces(spec.source.into(), faces, "offset")?;
        spec.faces = reference;
        self.change_finish(node, FeatureKind::OffsetSurface(spec), "offset_surface")?;
        Ok((feature, ids, self.current_rebuild()))
    }

    /// The edges a Patch spans, as the app's picks: a selection of edges of `source` (each once) that the app's pre-check
    /// accepts on creation (`Patch::check`; the app's edit mode does not ask, the rebuild judges a re-pick). F-199 is held
    /// either way: the edges make ONE boundary.
    fn patch_edges(&mut self, source: BodyKey, sel: &Sel, check: bool) -> Result<(TopoRef, Vec<TopoId>)> {
        let (_, mut ids, _) = self.selection(source, Element::Edges, sel)?;
        ids.sort_unstable();
        ids.dedup();
        let topology = self.topology(Some(source.into()), false)?;
        let picked: Vec<EdgeEnds> = topology.edges.iter().filter(|e| ids.contains(&e.id)).map(|e| (e.id, e.a, e.b)).collect();
        let list = ids.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let body = BodyId::from(source);
        let needs = words().say(&Phrase::new(key!("msg-patch-needs-edges")));
        let closes = patch_boundary(&picked);
        if ids.is_empty() || (check && !closes) {
            return Err(Error::Invalid(format!("{needs} (edges [{list}] of body {body})")));
        }
        let loops = patch_loops(&picked);
        if loops > 1 && !closes {
            // Only a re-pick gets here (a new patch is refused above): edges that do not close AND fall apart.
            return Err(Error::Invalid(format!(
                "{needs} (edges [{list}] of body {body}; they also fall into {loops} separate chains, and QymCAD would span one of them and drop the rest without a word, F-199)"
            )));
        }
        if loops > 1 {
            return Err(Error::Invalid(format!(
                "the edges [{list}] of body {body} make {loops} separate boundaries (a ring, or a chain of edges that meet end to end, is one); a patch \
                 spans one: QymCAD builds the surface over one of them and drops the other edges without a word (F-199). Pick one boundary: \
                 on a shelled opening the outer outline or the inner one, not both"
            )));
        }
        let (mut reference, ids, _) = self.selection(source, Element::Edges, &Sel::Ids(ids))?;
        reference.expect = Cardinality::AtLeastOne;
        Ok((reference, ids))
    }

    /// Span a surface over a boundary of edges (the app's Patch): a NEW sheet body of one face, `tangent` meeting the
    /// neighbouring faces smoothly instead of flat. The source is not consumed. Returns the node (also the sheet's id), the
    /// edge ids and the report.
    pub fn patch(&mut self, body: Option<BodyId>, edges: &Sel, tangent: bool, name: Option<&str>) -> Result<(Id, Vec<TopoId>, Rebuild)> {
        let source = self.modifier_source(body)?;
        let (edges, ids) = self.patch_edges(source, edges, true)?;
        let meeting = if tangent { PatchMeeting::Tangent } else { PatchMeeting::Touching };
        let spec = FeatureKind::Patch(PatchFeature { source: source.into(), edges, meeting });
        let (id, report) = self.create_feature(self.body_owner(source), spec, name, "patch", json!({"name":name}))?;
        Ok((id, ids, report))
    }

    /// Re-pick the edges and/or the mode of an existing Patch node (the app's edit mode sets both). `ids` are empty when
    /// only the mode changes.
    pub fn repick_patch(&mut self, feature: Id, edges: Option<&Sel>, tangent: Option<bool>) -> Result<(Id, Vec<TopoId>, Rebuild)> {
        let (node, kind) = self.surface_node(feature, "patch")?;
        let FeatureKind::Patch(mut spec) = kind else { unreachable!("checked kind") };
        let mut ids = Vec::new();
        if let Some(sel) = edges {
            let (reference, picked) = self.patch_edges(spec.source.into(), sel, false)?;
            spec.edges = reference;
            ids = picked;
        }
        if let Some(tangent) = tangent {
            spec.meeting = if tangent { PatchMeeting::Tangent } else { PatchMeeting::Touching };
        }
        self.change_finish(node, FeatureKind::Patch(spec), "patch")?;
        Ok((feature, ids, self.current_rebuild()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(id: u64, a: [f64; 3], b: [f64; 3]) -> EdgeEnds {
        (TopoId(id), a, b)
    }

    /// The four edges of a square of side 10 at z 0, ids 1..=4; ids 11..=14 the same square at x offset 100.
    fn squares() -> Vec<EdgeEnds> {
        let q = |dx: f64, base: u64| {
            [
                edge(base, [dx, 0., 0.], [dx + 10., 0., 0.]),
                edge(base + 1, [dx + 10., 0., 0.], [dx + 10., 10., 0.]),
                edge(base + 2, [dx + 10., 10., 0.], [dx, 10., 0.]),
                edge(base + 3, [dx, 10., 0.], [dx, 0., 0.]),
            ]
        };
        q(0., 1).into_iter().chain(q(100., 11)).collect()
    }

    fn pick(all: &[EdgeEnds], ids: &[u64]) -> Vec<EdgeEnds> {
        all.iter().filter(|e| ids.contains(&e.0 .0)).copied().collect()
    }

    /// The app's rule (`Patch::check`, `qymcad-part/src/dress/sheets.rs:305-325`): a ring is an edge whose ends lie
    /// within the 1e-4 weld; every other end meets exactly one other end within it.
    #[test]
    fn the_app_pre_check_rules() {
        let mut e = squares();
        e.push(edge(21, [50., 0., 0.], [50., 0., 0.]));
        e.push(edge(22, [70., 0., 0.], [70., 0., 5e-5]));
        e.push(edge(24, [90., 0., 0.], [90., 0., 3e-4]));
        assert!(patch_boundary(&pick(&e, &[1, 2, 3, 4])), "a closed chain");
        assert!(patch_boundary(&pick(&e, &[21])), "one ring");
        assert!(patch_boundary(&pick(&e, &[22])), "a ring within the weld");
        assert!(!patch_boundary(&pick(&e, &[24])), "ends 3e-4 apart: each met by itself only");
        assert!(patch_boundary(&pick(&e, &[1, 2, 3, 4, 11, 12, 13, 14])), "two closed chains pass the app's check");
        assert!(!patch_boundary(&pick(&e, &[1])), "one straight edge");
        assert!(!patch_boundary(&pick(&e, &[1, 2, 3])), "an open chain");
        assert!(!patch_boundary(&pick(&e, &[1, 3])), "two opposite edges");
        assert!(!patch_boundary(&pick(&e, &[1, 2, 3, 4, 11])), "an edge past the loop");
        assert!(!patch_boundary(&[]), "no edge");
        let near = |gap: f64| vec![edge(1, [0., 0., 0.], [10., 0., 0.]), edge(2, [10. + gap, 0., 0.], [0., 0., 0.])];
        assert!(patch_boundary(&near(9e-5)), "ends within the weld meet");
        assert!(!patch_boundary(&near(2e-4)), "ends past the weld do not");
    }

    #[test]
    fn separate_boundaries_are_counted() {
        let mut e = squares();
        e.push(edge(21, [50., 0., 0.], [50., 0., 0.]));
        e.push(edge(22, [60., 0., 0.], [60., 0., 0.]));
        assert_eq!(patch_loops(&pick(&e, &[1, 2, 3, 4])), 1);
        assert_eq!(patch_loops(&pick(&e, &[1, 2, 3])), 1, "an open chain is one");
        assert_eq!(patch_loops(&pick(&e, &[21])), 1);
        assert_eq!(patch_loops(&pick(&e, &[1, 2, 3, 4, 11, 12, 13, 14])), 2, "two squares");
        assert_eq!(patch_loops(&pick(&e, &[1, 2, 3, 4, 21])), 2, "a chain and a ring");
        assert_eq!(patch_loops(&pick(&e, &[21, 22])), 2, "two rings");
        assert_eq!(patch_loops(&pick(&e, &[1, 3])), 2, "two edges that do not meet");
        assert_eq!(patch_loops(&pick(&e, &[1, 2, 3, 4, 11, 12, 13, 14, 21, 22])), 4);
    }
}
