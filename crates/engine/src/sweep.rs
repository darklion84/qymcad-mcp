//! Sweep and loft: solids from sketch profiles moved along a path, or passed through ordered sections. Atomic
//! like every feature. Neither has a size of its own: the profile, the path and the sections are sketches, so
//! their dimensions and the planes they stand on carry the formulas.

use crate::error::Error;
use crate::error::Result;
use crate::features::Op;
use crate::session::Rebuild;
use crate::session::Session;
use crate::topology::Sel;
use crate::Id;
use crate::{BodyId, Element};
use qymcad_doc::{
    Combine, ContourClosure, ContourRec, EdgePath, FeatureKind, Id as NativeId, LoftFeature, LoftResult, LoftSection as LoftSectionRec,
    LoftWalls, SweepFeature, SweepPath as NativePath,
};
use serde_json::json;

/// What a sweep runs along.
#[derive(Clone, Debug, PartialEq)]
pub enum SweepPath {
    /// A contour of another sketch, open or closed. `profile`: its contour id; default the only path contour.
    Sketch {
        /// The path sketch.
        sketch: Id,
        /// The path contour; required when the sketch has more than one.
        profile: Option<Id>,
    },
    /// Edges of a body that join end to end into one chain, kept by their persistent names.
    Edges {
        /// The body (default: the part's current body).
        body: Option<Id>,
        /// The edges: ids or a description.
        edges: Sel,
    },
}

/// Arguments of `Session::sweep`.
#[derive(Clone, Debug, PartialEq)]
pub struct Sweep {
    /// The profile sketch.
    pub sketch: Id,
    /// Closed profile contours; default every top-level closed contour.
    pub profiles: Option<Vec<Id>>,
    /// The path.
    pub path: SweepPath,
    /// Add (creates the first body), cut, intersect, or a new body.
    pub op: Op,
    /// Body to modify (default: the current body). Not allowed with `Op::NewBody`.
    pub target: Option<Id>,
    /// Name for the new feature.
    pub name: Option<String>,
}

/// One section of a loft.
#[derive(Clone, Debug, PartialEq)]
pub struct LoftSection {
    /// The section sketch.
    pub sketch: Id,
    /// Its closed contour; required when the sketch has more than one.
    pub profile: Option<Id>,
}

/// Arguments of `Session::loft`.
#[derive(Clone, Debug, PartialEq)]
pub struct Loft {
    /// At least two sections, in the order the loft passes through them.
    pub sections: Vec<LoftSection>,
    /// Straight faces between sections instead of smooth ones.
    pub ruled: bool,
    /// Add (creates the first body), cut, intersect, or a new body.
    pub op: Op,
    /// Body to modify (default: the current body). Not allowed with `Op::NewBody`.
    pub target: Option<Id>,
    /// A sheet through the sections instead of a solid; only with `Op::NewBody`.
    pub surface: bool,
    /// Name for the new feature.
    pub name: Option<String>,
}

impl Session {
    /// Loft through closed section contours in order: the app's Loft record (`LoftFeature::of_sections`), a solid
    /// meeting the part's body by `op`, or with `surface` an open sheet of its own. Returns the new body id.
    pub fn loft(&mut self, a: &Loft) -> Result<(Id, Rebuild)> {
        if a.surface && a.target.is_some() {
            return Err(Error::Invalid("a surface loft excludes target".into()));
        }
        if a.sections.len() < 2 {
            return Err(Error::Invalid(format!("a loft needs at least two sections, got {}", a.sections.len())));
        }
        if a.surface && a.op != Op::NewBody {
            return Err(Error::Invalid("a surface loft is a separate sheet body: use op new_body".into()));
        }
        let mut ordered = Vec::new();
        let mut last: Option<(Id, NativeId<ContourRec>)> = None;
        for section in &a.sections {
            let sketch = self.sketch_id(section.sketch)?;
            let contour = match section.profile {
                Some(contour) => self.closed_profiles(sketch, section.sketch, Some(&[contour]))?[0],
                None => {
                    let read = self.native.read();
                    let rec = read.doc().sketch(sketch).expect("resolved sketch");
                    let closed: Vec<_> = rec.contours.iter().filter(|c| c.closure == ContourClosure::Closed).map(|c| c.id).collect();
                    match closed.as_slice() {
                        [one] => *one,
                        [] => return Err(Error::Invalid(format!("sketch {} has no closed contour", section.sketch))),
                        many => {
                            let ids: Vec<Id> = many.iter().map(|c| c.raw()).collect();
                            return Err(Error::Invalid(format!(
                                "sketch {} has several closed contours {ids:?}; give `profile` for this section",
                                section.sketch
                            )));
                        }
                    }
                }
            };
            if last == Some((section.sketch, contour)) {
                return Err(Error::Invalid(format!("section contour {} is given twice in a row", contour.raw())));
            }
            last = Some((section.sketch, contour));
            ordered.push(LoftSectionRec::Contour(contour));
        }
        let first = self.sketch_id(a.sections[0].sketch)?;
        let part = self.native_sketch_owner(first)?;
        let result = if a.surface { LoftResult::Surface } else { LoftResult::Solid(self.sweep_combine(part, a.op, a.target)?) };
        let walls = if a.ruled { LoftWalls::Ruled } else { LoftWalls::Smooth };
        let spec = LoftFeature::of_sections(ordered, walls, result, None);
        self.create_feature(part, FeatureKind::Loft(spec), a.name.as_deref(), "loft", json!({"name":a.name}))
    }

    /// Sweep closed profile contours along a contour of another sketch or a chain of body edges: the app's Sweep record.
    /// Returns the new body id.
    pub fn sweep(&mut self, a: &Sweep) -> Result<(Id, Rebuild)> {
        let sketch = self.sketch_id(a.sketch)?;
        let part = self.native_sketch_owner(sketch)?;
        let profiles = self.closed_profiles(sketch, a.sketch, a.profiles.as_deref())?;
        let combine = self.sweep_combine(part, a.op, a.target)?;
        let path = match &a.path {
            SweepPath::Sketch { sketch: raw, profile } => {
                if *raw == a.sketch {
                    return Err(Error::Invalid("the path must be a contour of another sketch than the profile".into()));
                }
                let path_sketch = self.sketch_id(*raw)?;
                let read = self.native.read();
                let rec = read.doc().sketch(path_sketch).expect("resolved sketch");
                let paths: Vec<NativeId<ContourRec>> = rec.contours.iter().map(|c| c.id).collect();
                let raws: Vec<Id> = paths.iter().map(|c| c.raw()).collect();
                let contour = match profile {
                    Some(c) => *paths
                        .iter()
                        .find(|p| p.raw() == *c)
                        .ok_or_else(|| Error::NotFound(format!("path contour {c} in sketch {raw} (candidates {raws:?})")))?,
                    None => match paths.as_slice() {
                        [one] => *one,
                        [] => return Err(Error::Invalid(format!("sketch {raw} has no contour to sweep along"))),
                        _ => {
                            return Err(Error::Invalid(format!(
                                "sketch {raw} has several path contours {raws:?}; give `profile` in `path`"
                            )))
                        }
                    },
                };
                NativePath::Contour(contour)
            }
            SweepPath::Edges { body, edges } => {
                let source = self.modifier_source(body.map(BodyId::from))?;
                let (mut reference, ids, _) = self.frozen_selection(source, Element::Edges, edges)?;
                if ids.is_empty() {
                    return Err(Error::Invalid(format!("the edge selection matched no edge of body {}", BodyId::from(source))));
                }
                reference.expect = qymcad_doc::Cardinality::AtLeastOne;
                NativePath::Edges(EdgePath { body: source.into(), edges: reference })
            }
        };
        let spec = SweepFeature { profiles, faces: Vec::new(), path, combine };
        self.create_feature(part, FeatureKind::Sweep(spec), a.name.as_deref(), "sweep", json!({"name":a.name}))
    }

    /// How a sweep or a solid loft meets the part: the extrude rule, the target in the profile's part.
    fn sweep_combine(&self, part: NativeId<qymcad_doc::ComponentRec>, op: Op, target: Option<Id>) -> Result<Combine> {
        if let Some(target) = target.filter(|_| op != Op::NewBody) {
            let source = self.require_current_body(target.into())?;
            if self.body_owner(source) != part {
                return Err(Error::Invalid(format!("target body {target} must belong to the sketch's part")));
            }
        }
        self.profile_combine(part, op, target.map(BodyId::from), false)
    }
}

impl Session {
    /// Sweeps along body edges that no longer find every edge of their path. The path is stored as picks with
    /// `AtLeastOne`, and QymCAD sweeps along what is left of the chain (`qymcad-rebuild/src/translate/profile.rs`): the
    /// kernel never learns the path was longer. Checked at every call boundary (round D3, D3-10).
    pub(crate) fn sweep_path_faults(&self) -> std::collections::BTreeSet<(qymcad_doc::Id<qymcad_doc::Node>, String)> {
        let read = self.native.read();
        let derived = read.derived();
        let mut out = std::collections::BTreeSet::new();
        for node in read.doc().timeline().in_order() {
            let FeatureKind::Sweep(spec) = &node.kind else { continue };
            let NativePath::Edges(path) = &spec.path else { continue };
            let qymcad_doc::TopoQuery::Picks(picked) = &path.edges.query else { continue };
            let key = qymcad_rebuild::BodyKey::from(path.body);
            let Some(body) = derived.body(key) else { continue };
            let Ok(found) = derived.resolve(&path.edges, key) else { continue };
            let found: std::collections::BTreeSet<_> =
                found.into_iter().filter(|name| body.built.edges().iter().any(|edge| edge.name == *name)).collect();
            let lost = picked.iter().filter(|pick| !found.contains(&pick.name)).count();
            if lost > 0 {
                out.insert((
                    node.id,
                    format!(
                        "{lost} of the {} edges of the sweep path would be gone, and QymCAD would sweep along the rest of the chain; edit refused atomically, the document is unchanged; sweep again along the edges as they are",
                        picked.len()
                    ),
                ));
            }
        }
        out
    }
}
