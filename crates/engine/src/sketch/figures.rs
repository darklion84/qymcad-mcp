//! Native ellipse and rectangle figures, held by ordinary driving dimensions.

use crate::error::Result;
use crate::session::Session;
use crate::sketch::Added;
use crate::value::Num;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

fn zero() -> Num {
    Num::Value(0.0)
}

fn yes() -> bool {
    true
}

/// An ellipse whose radii are the semi-axis lengths, in its rotated local frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EllipseSpec {
    /// Centre x, in mm.
    #[serde(default = "zero")]
    pub cx: Num,
    /// Centre y, in mm.
    #[serde(default = "zero")]
    pub cy: Num,
    /// Positive first semi-axis length, in mm.
    pub rx: Num,
    /// Positive perpendicular semi-axis length, in mm.
    pub ry: Num,
    /// First axis rotation in degrees: a literal 0 or 180, or a value strictly between 0 and 180.
    #[serde(default = "zero")]
    pub turn: Num,
    /// Construction geometry does not participate in profiles.
    #[serde(default)]
    pub construction: bool,
    /// Add the complete set of driving dimensions (default true).
    #[serde(default = "yes")]
    pub dimensioned: bool,
}

/// An elliptical arc with eccentric (not polar) endpoint angles, in degrees.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EllipseArcSpec {
    /// Centre x, in mm.
    #[serde(default = "zero")]
    pub cx: Num,
    /// Centre y, in mm.
    #[serde(default = "zero")]
    pub cy: Num,
    /// Positive first semi-axis length, in mm.
    pub rx: Num,
    /// Positive perpendicular semi-axis length, in mm.
    pub ry: Num,
    /// First axis rotation in degrees, in the same range as an ellipse.
    #[serde(default = "zero")]
    pub turn: Num,
    /// Start eccentric angle, strictly between 0 and 180 degrees.
    pub start_angle: Num,
    /// End eccentric angle, strictly between 0 and 180 degrees; distinct from start.
    pub end_angle: Num,
    /// Counter-clockwise directed span (default true); otherwise clockwise.
    #[serde(default = "yes")]
    pub ccw: bool,
    /// Construction geometry does not participate in profiles.
    #[serde(default)]
    pub construction: bool,
    /// Add the complete set of driving dimensions (default true).
    #[serde(default = "yes")]
    pub dimensioned: bool,
}

/// The anchor retained by the native rectangle figure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RectAnchor {
    /// Size changes grow equally about the given centre.
    #[default]
    Centre,
    /// The given coordinate is the first corner; the first side follows the turn.
    Corner,
}

/// A native rectangle, preserving its anchor, four sides and figure metadata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RectSpec {
    /// Anchor x, in mm (centre by default, first corner with `anchor: corner`).
    #[serde(default = "zero")]
    pub cx: Num,
    /// Anchor y, in mm.
    #[serde(default = "zero")]
    pub cy: Num,
    /// Positive first-side length, in mm.
    pub w: Num,
    /// Positive second-side length, in mm.
    pub h: Num,
    /// Turn in degrees: literal 0 or 180, or strictly between 0 and 180.
    #[serde(default = "zero")]
    pub turn: Num,
    /// Centre or corner anchor (default centre).
    #[serde(default)]
    pub anchor: RectAnchor,
    /// Construction geometry does not participate in profiles.
    #[serde(default)]
    pub construction: bool,
}

impl Session {
    /// Add a native ellipse and, by default, fully define its frame with formula dimensions.
    pub fn sketch_ellipse(&mut self, sketch: Id, spec: &EllipseSpec) -> Result<Added> {
        self.draw_ellipse(sketch, spec, None)
    }

    /// Add a native elliptical arc on the upper eccentric half-plane, with a retained directed span.
    pub fn sketch_ellipse_arc(&mut self, sketch: Id, spec: &EllipseArcSpec) -> Result<Added> {
        self.draw_ellipse(
            sketch,
            &EllipseSpec {
                cx: spec.cx.clone(),
                cy: spec.cy.clone(),
                rx: spec.rx.clone(),
                ry: spec.ry.clone(),
                turn: spec.turn.clone(),
                construction: spec.construction,
                dimensioned: spec.dimensioned,
            },
            Some(spec),
        )
    }

    /// Add a native rectangle using the same anchor, side dimensions and turn-transfer path as the app.
    pub fn sketch_rectangle(&mut self, sketch: Id, spec: &RectSpec) -> Result<Vec<Id>> {
        self.draw_rectangle(sketch, spec)
    }
}
