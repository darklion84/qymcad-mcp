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
    Vertex { edge: crate::TopoId, end: VertexEnd, body: Option<Id> },
}

/// What the union with the Part's body did.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Joined {
    /// The Part's body the primitive was united with.
    pub prior: Id,
    /// The union node, which is the resulting body.
    pub union: Id,
}

/// A primitive as it stands after the rebuild.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PrimitiveInfo {
    /// The primitive's node: the target of `dimension_set` (keys are the size names).
    pub feature: Id,
    /// The Part's body after the action: the primitive itself (first, unplaced), its placement `Move` (first, placed), or the union
    /// node (the Part already had a body).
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

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Create a primitive, as one app action: the node, its formulas, the placement move and the union with the Part's body.
    pub fn primitive(&mut self, spec: &PrimitiveSpec, place: &Placement, name: Option<&str>) -> Result<(PrimitiveInfo, Rebuild)> {
        Err(Error::NotPorted("primitive"))
    }
}
