//! Datum points: the app's `part.datum-point` command, by coordinates or at a body vertex.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::value::Num;
use crate::Id;
use serde::Serialize;

/// Which end of an edge a vertex point stands at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VertexEnd {
    /// The edge's first end (`EdgeInfo.a`).
    Start,
    /// The edge's last end (`EdgeInfo.b`).
    End,
}

/// How the point is given.
#[derive(Clone, Debug, PartialEq)]
pub enum PointSpec {
    /// Coordinates x, y, z in the part's frame, mm (numbers or expressions kept as formulas).
    At([Num; 3]),
    /// A vertex of a body of the active part: an end of a persistent edge (ids from `topology`). The point follows the vertex.
    Vertex { edge: crate::TopoId, end: VertexEnd, body: Option<Id> },
}

/// A datum point as it stands after the rebuild.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DatumPointInfo {
    pub id: Id,
    pub name: String,
    /// `manual` or `vertex`.
    pub def: &'static str,
    /// The Part that owns the point (and whose frame `at` is in). Omitted in a document with a single, unplaced Part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_part: Option<Id>,
    /// Position in the part's frame, mm.
    pub at: [f64; 3],
    /// Vertex points: the body, edge and end the point follows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertex: Option<VertexInfo>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VertexInfo {
    pub body: Id,
    pub edge: crate::TopoId,
    pub end: &'static str,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Create a datum point (one timeline node, as the app's command does). Atomic like every feature.
    pub fn datum_point(&mut self, spec: &PointSpec, name: Option<&str>) -> Result<(DatumPointInfo, Rebuild)> {
        Err(Error::NotPorted("datum_point"))
    }
}
