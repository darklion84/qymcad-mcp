//! Native rigid body Move: formula translations and literal rotations in the source part frame.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::topology::Axis;
use crate::value::Num;
use crate::Id;
use serde::Serialize;

/// One literal, right-handed rotation, like a single app gizmo step.
#[derive(Clone, Debug, PartialEq)]
pub struct Rotation {
    /// Degrees; formulas are not supported by the native recipe.
    pub angle: f64,
    /// Axis in the source part's local frame.
    pub axis: Axis,
    /// Fixed local pivot; defaults to the current display mesh's bounding-box centre.
    pub pivot: Option<[f64; 3]>,
}

/// Move the current body, reusing its native Move node when possible.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    /// Source body, defaulting to the active part's current body.
    pub body: Option<Id>,
    /// Incremental X/Y/Z translations, exclusive with rotation.
    pub translation: Option<[Num; 3]>,
    /// Literal rotation, exclusive with translation.
    pub rotation: Option<Rotation>,
    /// Native feature name, also applied when the node is reused.
    pub name: Option<String>,
}

/// Identity and evaluated total affine transform of the resulting native Move.
#[derive(Clone, Debug, Serialize)]
pub struct MoveResult {
    /// Output body and native feature id.
    pub body: Id,
    /// Original native source body (also retained on node reuse).
    pub source_body: Id,
    /// Whether native accumulation reused the existing node.
    pub reused: bool,
    /// Total row-major 3x4 affine transform; dx/dy/dz are slots 3/7/11.
    pub transform: [f64; 12],
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Apply the app's native add/accumulate path. No kernel gate may be held by the caller.
    pub fn move_body(&mut self, options: &Move) -> Result<(MoveResult, Rebuild)> {
        Err(Error::NotPorted("move_body"))
    }
}
