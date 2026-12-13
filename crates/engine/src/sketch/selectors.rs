//! Strict selectors for native sketch curves and their owned points.

use crate::error::Result;
use crate::session::Session;
use crate::value::Num;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// A radius-driven native circle touching two uniquely selected curves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TangentCircleSpec {
    /// Two different curves in the sketch.
    pub curves: [EntityRef; 2],
    /// Driving radius in mm (at least 0.01, the native minimum), or its formula.
    pub radius: Num,
    /// One-time centre-selection hint in sketch coordinates: QymCAD takes the solution nearest it; of equally near ones it takes one without a word.
    pub near: [Num; 2],
    /// Construction geometry: excluded from profiles.
    #[serde(default)]
    pub construction: bool,
}

/// Native sketch curves selected by ids or a geometric description.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SketchCurveSel {
    /// One native curve id.
    Id(Id),
    /// A nonempty set of native curve ids; duplicates are removed.
    Ids(Vec<Id>),
    /// Kind/construction filters, optionally choosing the unique nearest curve.
    Query(CurveQuery),
}

/// A curve selection used at a site that requires exactly one curve.
pub type EntityRef = SketchCurveSel;

/// The native kind of a selected sketch curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SketchCurveKind {
    /// Straight segment.
    Line,
    /// Circular arc.
    Arc,
    /// Whole circle.
    Circle,
    /// Whole ellipse.
    Ellipse,
    /// Directed elliptical arc.
    EllipseArc,
    /// Interpolating spline.
    Spline,
}

/// A geometric description of curves in one sketch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurveQuery {
    /// Native curve kind. A kind or nearest point is required.
    #[serde(default)]
    pub kind: Option<SketchCurveKind>,
    /// Limit to construction or profile geometry.
    #[serde(default)]
    pub construction: Option<bool>,
    /// A point in sketch coordinates; chooses the unique nearest analytic curve.
    #[serde(default)]
    pub nearest: Option<[Num; 2]>,
    /// Positive maximum distance in mm; required exactly when nearest is supplied.
    #[serde(default)]
    pub within: Option<Num>,
}

/// A native sketch point or an owned role on exactly one curve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PointSel {
    /// A point id belonging to the sketch.
    Id(Id),
    /// The sketch origin, when materialized.
    Origin(OriginRef),
    /// An owned point on a uniquely selected curve.
    Role(PointRoleSel),
}

/// The named sketch origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OriginRef {
    /// Sketch coordinate (0, 0).
    Origin,
}

/// Which owned point of a curve is requested.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PointRole {
    /// The start of an open curve.
    Start,
    /// The end of an open curve.
    End,
    /// Circle, arc or ellipse centre.
    Centre,
    /// Ellipse major semi-axis endpoint.
    Major,
    /// Ellipse minor semi-axis endpoint.
    Minor,
    /// A spline interpolation node; requires node_index.
    Node,
}

/// One curve and an available owned point role.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PointRoleSel {
    /// Select exactly one native curve.
    pub curve: EntityRef,
    /// Point role available on that native kind.
    pub role: PointRole,
    /// Zero-based spline node index; required for node and forbidden otherwise.
    #[serde(default)]
    pub node_index: Option<usize>,
}

impl Session {
    /// Add the native touching-circle recipe and its driving radius, refusing missing solutions; QymCAD takes one of
    /// equally near ones without a word (F-082; the candidates are not public).
    pub fn sketch_circle_tangent(&mut self, sketch: Id, spec: &TangentCircleSpec) -> Result<super::Added> {
        self.touching_circle(sketch, spec)
    }
}
