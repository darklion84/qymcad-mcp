//! Datum axes: the app's `part.datum-axis` command, from an edge, a round face, two datum points or by hand.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::Id;
use serde::Serialize;

/// How the axis is given.
#[derive(Clone, Debug, PartialEq)]
pub enum AxisSpec {
    /// Along a straight, non-seam, non-smooth edge of a current body of the active Part (persistent id from `topology`).
    Edge { edge: crate::TopoId, body: Option<Id> },
    /// Along the axis of a cylindrical or conical face of a current body of the active Part.
    Face { face: crate::TopoId, body: Option<Id> },
    /// Through two distinct datum points (ids of `datum_point` nodes); follows them.
    Points([Id; 2]),
    /// Origin and direction by hand, in the Part's frame. Numbers only: the app ignores formulas typed into a manual axis (F-170).
    Manual { origin: [f64; 3], dir: [f64; 3] },
}

/// A datum axis as it stands after the rebuild.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DatumAxisInfo {
    pub id: Id,
    pub name: String,
    /// `manual`, `two_points`, `edge` or `face`.
    pub def: &'static str,
    /// The Part that owns the axis (and whose frame it is in). Omitted in a document with a single, unplaced Part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_part: Option<Id>,
    /// A point on the axis, mm, in the Part's frame.
    pub origin: [f64; 3],
    /// Unit direction (a manual axis is normalised here; the app keeps what was typed).
    pub dir: [f64; 3],
    /// What the axis follows: `{body, edge}`, `{body, face}` or `{points: [a, b]}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<serde_json::Value>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Create a datum axis (one timeline node). Atomic like every feature.
    pub fn datum_axis(&mut self, spec: &AxisSpec, name: Option<&str>) -> Result<(DatumAxisInfo, Rebuild)> {
        Err(Error::NotPorted("datum_axis"))
    }
}
