//! Primitives: the app's six commands `part.box|cylinder|sphere|cone|torus|prism` (ADR 0056).
//!
//! One action in the app: the primitive node, the sizes' formulas, an optional `Move` to the clicked vertex or datum point,
//! and a union with the single body of the Part (`apply_prim_cmd`). The GUI's field limits hold at creation and on every
//! later edit; the core itself checks only `> 1e-9` (probes j0).

use crate::datum_point::VertexEnd;
use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::value::Num;
use crate::Id;
use serde::Serialize;
use std::collections::BTreeMap;

/// A primitive's sizes: each a number or an expression, stored on the node's `feat_dims` keys (the field names).
#[derive(Clone, Debug, PartialEq)]
pub enum PrimitiveSpec {
    Box { dx: Num, dy: Num, dz: Num },
    Cylinder { r: Num, h: Num },
    Sphere { r: Num },
    Cone { r1: Num, r2: Num, h: Num },
    Torus { major: Num, minor: Num },
    Prism { r: Num, h: Num, n: Num },
}

/// Where the primitive stands. As in the app a click gives a pure translation and no association: the point or vertex does not
/// lead the primitive afterwards.
#[derive(Clone, Debug, PartialEq)]
pub enum Placement {
    /// On the Part's origin: box, cylinder, cone and prism on z = 0 centred on XY, sphere and torus centred on the origin.
    Origin,
    /// At a datum point of the active Part.
    Point(Id),
    /// At an end of a persistent edge of a current body of the active Part.
    Vertex { edge: crate::TopoId, end: VertexEnd, body: Option<crate::BodyId> },
}

/// What the union with the Part's body did.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Joined {
    /// The Part's body the primitive was united with.
    pub prior: crate::BodyId,
    /// The union node, which is the resulting body.
    pub union: Id,
}

/// A primitive as it stands after the rebuild.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PrimitiveInfo {
    /// The primitive's node: the target of `dimension_set` (keys are the size names).
    pub feature: Id,
    /// The primitive's node, which carries the Part's body after the action (QymCAD 0.2 makes one node that adds to it).
    pub body: Id,
    pub kind: &'static str,
    pub name: String,
    /// Evaluated sizes after the rebuild.
    pub sizes: BTreeMap<&'static str, f64>,
    /// The translation applied (omitted for the origin).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placed_at: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joined: Option<Joined>,
}

/// The longest size QymCAD 0.2 takes for a primitive (`qymcad-ops` `feature/table.rs` `LONGEST`, the longest sketch length).
/// QymCAD 0.1.1 took up to 100000 mm.
pub(crate) const PRIMITIVE_MAX: f64 = 10_000.0;
/// The app's number field accepts a value within this of its bounds and a whole number within this of an integer.
const FIELD_TOL: f64 = 1.0e-9;

impl PrimitiveSpec {
    fn kind(&self) -> &'static str {
        match self {
            PrimitiveSpec::Box { .. } => "box",
            PrimitiveSpec::Cylinder { .. } => "cylinder",
            PrimitiveSpec::Sphere { .. } => "sphere",
            PrimitiveSpec::Cone { .. } => "cone",
            PrimitiveSpec::Torus { .. } => "torus",
            PrimitiveSpec::Prism { .. } => "prism",
        }
    }

    /// The sizes by key.
    fn fields(&self) -> Vec<(&'static str, &Num)> {
        match self {
            PrimitiveSpec::Box { dx, dy, dz } => vec![("dx", dx), ("dy", dy), ("dz", dz)],
            PrimitiveSpec::Cylinder { r, h } => vec![("r", r), ("h", h)],
            PrimitiveSpec::Sphere { r } => vec![("r", r)],
            PrimitiveSpec::Cone { r1, r2, h } => vec![("r1", r1), ("r2", r2), ("h", h)],
            PrimitiveSpec::Torus { major, minor } => vec![("major", major), ("minor", minor)],
            PrimitiveSpec::Prism { r, h, n } => vec![("r", r), ("n", n), ("h", h)],
        }
    }
}

/// The lower bound of a size, as QymCAD 0.2 declares it (`qymcad-ops` `feature/profile.rs`: `SIDE` 0.1, `ROUND` 0.05,
/// `CONE_BASE` 0.01, `CONE_TOP` 0).
fn lower(kind: &str, key: &str) -> f64 {
    match (kind, key) {
        ("cylinder", "r") | ("sphere", "r") => 0.05,
        ("cone", "r1") => 0.01,
        ("cone", "r2") => 0.0,
        _ => 0.1,
    }
}

/// Judge evaluated sizes against the limits QymCAD 0.2 holds the primitive to, with the field's tolerance. `value` gives a
/// size by key, `None` for one that does not evaluate (judged elsewhere; a check that needs it is skipped).
pub(crate) fn primitive_faults(kind: &str, value: &dyn Fn(&str) -> Option<f64>) -> Vec<Error> {
    let keys: &[&'static str] = match kind {
        "box" => &["dx", "dy", "dz"],
        "cylinder" => &["r", "h"],
        "sphere" => &["r"],
        "cone" => &["r1", "r2", "h"],
        "torus" => &["major", "minor"],
        _ => &["r", "h"],
    };
    let mut faults = Vec::new();
    for key in keys {
        let Some(v) = value(key) else { continue };
        let lo = lower(kind, key);
        if !(lo - FIELD_TOL..=PRIMITIVE_MAX + FIELD_TOL).contains(&v) {
            faults.push(Error::Invalid(format!("{kind} {key} must be within {lo}..={PRIMITIVE_MAX} mm, as QymCAD 0.2 requires, got {v}")));
        }
    }
    match kind {
        "prism" => {
            if let Some(n) = value("n").filter(|n| (n - n.round()).abs() > FIELD_TOL || !(3.0..=64.0).contains(&n.round())) {
                faults.push(Error::Invalid(format!("prism n must be a whole number of sides in 3..=64, got {n}")));
            }
        }
        "torus" => {
            // QymCAD 0.2 refuses a tube that is not under its ring (`torus-tube-not-under-ring`).
            if let Some((major, minor)) = value("major").zip(value("minor")).filter(|(major, minor)| minor >= major) {
                faults.push(Error::Invalid(format!(
                    "torus minor must be within 0.1..{major} mm: the tube stays under the ring's radius `major`, got {minor}"
                )));
            }
        }
        _ => {}
    }
    faults
}

use qymcad_doc::{Combine, ComponentKind, FeatureField, FeatureKind, PrimitiveFeature, PrimitiveShape, Target, Value};
use qymcad_math::Vec3;
use serde_json::json;

/// The kind of a primitive and its size keys with their native fields.
pub(crate) fn primitive_fields(shape: &PrimitiveShape) -> (&'static str, &'static [(&'static str, FeatureField)]) {
    use FeatureField::*;
    match shape {
        PrimitiveShape::Box { .. } => ("box", &[("dx", Width), ("dy", Depth), ("dz", Height)]),
        PrimitiveShape::Cylinder { .. } => ("cylinder", &[("r", Radius), ("h", Height)]),
        PrimitiveShape::Sphere { .. } => ("sphere", &[("r", Radius)]),
        PrimitiveShape::Cone { .. } => ("cone", &[("r1", Radius), ("r2", SecondRadius), ("h", Height)]),
        PrimitiveShape::Torus { .. } => ("torus", &[("major", Radius), ("minor", SecondRadius)]),
        PrimitiveShape::Prism { .. } => ("prism", &[("r", Radius), ("h", Height), ("n", Sides)]),
    }
}

impl Session {
    /// Create a primitive as the app's primitive command does: one node holding the shape, its sizes (formulas kept), a
    /// fixed placement and the union with the Part's body (`Combine::Add(Target::PartBody)`).
    pub fn primitive(&mut self, spec: &PrimitiveSpec, place: &Placement, name: Option<&str>) -> Result<(PrimitiveInfo, Rebuild)> {
        let part = {
            let read = self.native.read();
            read.context().active().filter(|id| read.doc().component(*id).is_some_and(|c| c.kind == ComponentKind::Part))
        }
        .ok_or_else(|| {
            Error::Invalid(
                "the active context is an assembly, not a Part; the app would create a Part for the primitive, which is not covered here (part_select a Part first)".into(),
            )
        })?;
        let kind = spec.kind();
        let mut sizes = BTreeMap::new();
        for (key, input) in spec.fields() {
            sizes.insert(key, self.eval_num(input).map_err(|e| Error::Expr(format!("{kind} {key}: {e}")))?);
        }
        if let Some(error) = primitive_faults(kind, &|key| sizes.get(key).copied()).into_iter().next() {
            return Err(error);
        }
        let value = |num: &Num| num.input().map(Value::typed);
        let shape = match spec {
            PrimitiveSpec::Box { dx, dy, dz } => PrimitiveShape::Box { width: value(dx)?, depth: value(dy)?, height: value(dz)? },
            PrimitiveSpec::Cylinder { r, h } => PrimitiveShape::Cylinder { radius: value(r)?, height: value(h)? },
            PrimitiveSpec::Sphere { r } => PrimitiveShape::Sphere { radius: value(r)? },
            PrimitiveSpec::Cone { r1, r2, h } => PrimitiveShape::Cone { radius: value(r1)?, top_radius: value(r2)?, height: value(h)? },
            PrimitiveSpec::Torus { major, minor } => PrimitiveShape::Torus { radius: value(major)?, tube_radius: value(minor)? },
            PrimitiveSpec::Prism { r, h, n } => PrimitiveShape::Prism { radius: value(r)?, height: value(h)?, sides: value(n)? },
        };
        let placed_at = self.primitive_place(place, part)?.filter(|at| *at != [0.0; 3]);
        let [x, y, z] = placed_at.unwrap_or_default();
        let placement = qymcad_math::Placement { shift: Vec3 { x, y, z }, ..qymcad_math::Placement::IDENTITY };
        let prior = self.native.read().derived().part_body(part);
        let feature = FeatureKind::Primitive(PrimitiveFeature { shape, placement, combine: Combine::Add(Target::PartBody) });
        let (id, report) = self.create_feature(part, feature, name, "primitive", json!({ "name": name }))?;
        let joined = prior.map(|body| Joined { prior: body.into(), union: id });
        if let Some(n) = sizes.get_mut("n") {
            *n = n.round();
        }
        let info = PrimitiveInfo { feature: id, body: id, kind, name: self.node_name(id), sizes, placed_at, joined };
        Ok((info, report))
    }

    /// A warning for each prism whose side count is a formula that does not give a whole number. QymCAD 0.2 builds the
    /// nearest whole count without a word (`qymcad-doc` `evaluate/table.rs` `judge_given`); the server reads the formula's
    /// own number beside the count the app took.
    pub(crate) fn rounded_prism_sides(&self) -> Vec<crate::report::NodeIssue> {
        let read = self.native.read();
        let evaluation = read.head().evaluation.as_ref();
        read.doc()
            .timeline()
            .nodes()
            .iter()
            .filter_map(|node| {
                let FeatureKind::Primitive(PrimitiveFeature { shape: PrimitiveShape::Prism { sides, .. }, .. }) = &node.kind else {
                    return None;
                };
                let given = sides.input().number(evaluation).ok()?;
                let key = qymcad_doc::ValueKey::Feature(qymcad_doc::FeatureValue { node: node.id, field: FeatureField::Sides });
                let taken = read.head().evaluation.number(&key).ok()?;
                ((given - taken).abs() > FIELD_TOL).then(|| crate::report::NodeIssue {
                    node: node.id.raw(),
                    name: self.native_node_name(node.id),
                    message: format!("prism n evaluates to {given}; QymCAD 0.2 builds the nearest whole number of sides, {taken}"),
                })
            })
            .collect()
    }

    /// The translation a placement asks for, in the Part's frame. As the app's click, a fixed point: the primitive does not
    /// follow the datum point or the vertex afterwards.
    fn primitive_place(&mut self, place: &Placement, part: qymcad_doc::Id<qymcad_doc::ComponentRec>) -> Result<Option<[f64; 3]>> {
        match *place {
            Placement::Origin => Ok(None),
            Placement::Point(id) => {
                let (node, point) = self
                    .timeline_node(id)
                    .and_then(|node| match node.kind {
                        FeatureKind::Point(point) => Some((node, point)),
                        _ => None,
                    })
                    .ok_or_else(|| Error::NotFound(format!("datum point {id} (make one with datum_point)")))?;
                if node.part != part {
                    return Err(Error::Invalid(format!(
                        "datum point {id} belongs to another Part; the primitive would take its coordinates in the wrong frame (part_select first)"
                    )));
                }
                self.point_at(point).map(Some).map_err(|_| {
                    Error::Invalid(format!(
                        "datum point {id} is not built: it lies beyond the rollback bar, so the app does not have it in the active history (move the bar past it first)"
                    ))
                })
            }
            Placement::Vertex { edge, end, body } => {
                let source = self.part_pick_body(body, part, "vertex", true)?;
                let (_, at) = self.vertex_pick(source, edge, end)?;
                Ok(Some([at.x, at.y, at.z]))
            }
        }
    }
}
