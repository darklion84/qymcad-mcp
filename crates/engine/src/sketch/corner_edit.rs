//! Native sketch corner cuts with the app's six driving size modes.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::EditedSketch;
use crate::sketch::EntityRef;
use crate::sketch::PointSel;
use crate::value::Num;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// Size of a sketch fillet or chamfer, using the native app's measurement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum CornerSize {
    /// Fillet radius, in mm.
    Radius {
        /// Driving radius or formula.
        value: Num,
    },
    /// Straight chord between the fillet's touching points, in mm.
    Chord {
        /// Driving chord length or formula.
        value: Num,
    },
    /// Length along the fillet arc, in mm.
    ArcLength {
        /// Driving arc length or formula.
        value: Num,
    },
    /// Equal-setback chamfer measured by the cut's length, as in the app.
    Symmetric {
        /// Driving cut length, not setback, or formula.
        value: Num,
    },
    /// Chamfer measured along the two ordered original sides.
    TwoDist {
        /// Setback along the first selected side, or formula.
        first: Num,
        /// Setback along the second selected side, or formula.
        second: Num,
    },
    /// Chamfer measured by its first setback and angle from that side.
    DistAngle {
        /// Setback along the first selected side, or formula.
        first: Num,
        /// Angle in degrees, or formula.
        second: Num,
    },
}

/// One corner identified without an ambiguous cursor-sector guess.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CornerSpec {
    /// Ordered pair of different curves ending at the selected point.
    pub curves: [EntityRef; 2],
    /// Shared endpoint of the two selected curves.
    pub point: PointSel,
    /// Native measurement and its driving sizes.
    pub size: CornerSize,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Round or bevel a shared endpoint through the same native corner path as the app.
    pub fn sketch_corner(&mut self, sketch: Id, spec: &CornerSpec) -> Result<EditedSketch> {
        Err(Error::NotPorted("sketch_corner"))
    }
}
