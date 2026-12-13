//! Native interpolation splines with formula-carrying node dimensions.

use crate::error::Result;
use crate::session::Session;
use crate::sketch::Added;
use crate::sketch::Xy;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

fn yes() -> bool {
    true
}

/// An interpolating spline through ordered sketch points, with native automatic tangent handles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SplineSpec {
    /// Interpolation nodes `[[x,y],…]`: at least two, or three for a closed spline, and at most 1000. Do not repeat the
    /// first node.
    pub points: Vec<Xy>,
    /// Join the last node to the first with a smooth periodic curve (default false).
    #[serde(default)]
    pub closed: bool,
    /// Construction geometry, excluded from profiles (default false).
    #[serde(default)]
    pub construction: bool,
    /// Add independent x/y driving dimensions for the nodes (default true).
    #[serde(default = "yes")]
    pub dimensioned: bool,
}

impl Session {
    /// Add one native spline, retaining each node's coordinate formulas; refusal restores the sketch.
    pub fn sketch_spline(&mut self, sketch: Id, spec: &SplineSpec) -> Result<Added> {
        self.draw_spline(sketch, spec)
    }
}
