//! Sketch entities beyond rectangles and circles: lines, polylines, arcs, regular polygons and slots.
//!
//! Each is drawn with QymCAD's own entity adders (so it carries the same intrinsic constraints as one drawn in
//! the GUI) and then, unless `dimensioned` is false, fixed by driving dimensions built from the given values and
//! expressions. Candidate dimensions are added only when they remove a degree of freedom
//! (`Session::add_independent`): a point shared with earlier geometry, or determined by the entity's own
//! constraints, is not dimensioned twice. The result lists the new entity and point ids; the sketch's remaining
//! degrees of freedom come from `sketch_info` / `sketch_dof`.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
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

/// A point `[x, y]` in sketch coordinates (mm); each coordinate is a number or an expression.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Xy(pub Num, pub Num);

/// A straight segment from (x1, y1) to (x2, y2). Both endpoints are dimensioned from the sketch origin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineSpec {
    /// Start x.
    pub x1: Num,
    /// Start y.
    pub y1: Num,
    /// End x.
    pub x2: Num,
    /// End y.
    pub y2: Num,
    /// Construction geometry: not part of any profile.
    #[serde(default)]
    pub construction: bool,
    /// Add driving dimensions that fix the entity (default true). With false only the entity's own shape
    /// constraints are added, and you dimension it yourself with `sketch_constrain`.
    #[serde(default = "yes")]
    pub dimensioned: bool,
}

/// Connected straight segments through `points` (consecutive segments share their endpoint). Each vertex is
/// dimensioned from the sketch origin, so expressions like `["w", "t"]` keep the profile parametric.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolylineSpec {
    /// Vertices `[[x, y], ...]`, at least 2 (3 when closed). Do not repeat the first point to close it; set
    /// `closed`.
    pub points: Vec<Xy>,
    /// Join the last point back to the first, forming a closed contour that can be extruded.
    #[serde(default)]
    pub closed: bool,
    /// Construction geometry: not part of any profile.
    #[serde(default)]
    pub construction: bool,
    /// Add driving dimensions that fix the entity (default true). With false only the entity's own shape
    /// constraints are added, and you dimension it yourself with `sketch_constrain`.
    #[serde(default = "yes")]
    pub dimensioned: bool,
}

/// A circular arc around (cx, cy). Give either `r` + `start_angle` + `end_angle`, or `start` + `end` points.
/// An endpoint that coincides with an existing point (e.g. a polyline end) is joined to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArcSpec {
    /// Centre x.
    #[serde(default = "zero")]
    pub cx: Num,
    /// Centre y.
    #[serde(default = "zero")]
    pub cy: Num,
    /// Radius (with `start_angle` and `end_angle`).
    #[serde(default)]
    pub r: Option<Num>,
    /// Start angle, degrees counter-clockwise from +x (with `r`).
    #[serde(default)]
    pub start_angle: Option<Num>,
    /// End angle, degrees counter-clockwise from +x (with `r`).
    #[serde(default)]
    pub end_angle: Option<Num>,
    /// Start point `[x, y]` (instead of `r` and the angles; the radius is |start − centre|).
    #[serde(default)]
    pub start: Option<Xy>,
    /// End point `[x, y]`; must lie on the circle through `start`.
    #[serde(default)]
    pub end: Option<Xy>,
    /// Direction from start to end: counter-clockwise (default true) or clockwise.
    #[serde(default = "yes")]
    pub ccw: bool,
    /// Construction geometry: not part of any profile.
    #[serde(default)]
    pub construction: bool,
    /// Add driving dimensions that fix the entity (default true). With false only the entity's own shape
    /// constraints are added, and you dimension it yourself with `sketch_constrain`.
    #[serde(default = "yes")]
    pub dimensioned: bool,
}

/// A regular polygon around (cx, cy): `sides` equal sides with the vertices on a construction circle. Give the
/// circumradius `r` (and optionally `angle`) or one `vertex`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolygonSpec {
    /// Centre x.
    #[serde(default = "zero")]
    pub cx: Num,
    /// Centre y.
    #[serde(default = "zero")]
    pub cy: Num,
    /// Number of sides, 3..=64.
    pub sides: u32,
    /// Circumradius: centre to vertex (a hexagon of circumradius R is 2R across corners, √3·R across flats).
    #[serde(default)]
    pub r: Option<Num>,
    /// Direction of the first vertex, degrees counter-clockwise from +x (default 0: a hexagon then has
    /// horizontal top and bottom sides). Only with `r`.
    #[serde(default)]
    pub angle: Option<Num>,
    /// One vertex `[x, y]` instead of `r` and `angle`.
    #[serde(default)]
    pub vertex: Option<Xy>,
    /// Construction geometry: not part of any profile.
    #[serde(default)]
    pub construction: bool,
    /// Add driving dimensions that fix the entity (default true). With false only the entity's own shape
    /// constraints are added (vertices on the circle, equal sides, the radius), and you dimension the rest
    /// yourself with `sketch_constrain`.
    #[serde(default = "yes")]
    pub dimensioned: bool,
}

/// A slot (stadium): two half-circle ends of diameter `width` around the centres (x1, y1) and (x2, y2),
/// joined by tangent lines. Area = π·(width/2)² + width·|c2 − c1|.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlotSpec {
    /// First end centre x.
    pub x1: Num,
    /// First end centre y.
    pub y1: Num,
    /// Second end centre x.
    pub x2: Num,
    /// Second end centre y.
    pub y2: Num,
    /// Slot width (= diameter of the round ends).
    pub width: Num,
    /// Construction geometry: not part of any profile.
    #[serde(default)]
    pub construction: bool,
    /// Add driving dimensions that fix the entity (default true). With false only the entity's own shape
    /// constraints are added (tangent sides, equal ends), and you dimension it yourself with `sketch_constrain`.
    #[serde(default = "yes")]
    pub dimensioned: bool,
}

/// What an entity call created.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Added {
    /// New entity ids in creation order (a polygon's construction circle comes first).
    pub entities: Vec<Id>,
    /// Point ids. line: `[start, end]`; polyline: the vertices in order; arc: `[centre, start, end]`; polygon:
    /// `[centre, vertices...]`; slot: `[centre 1, centre 2]`.
    pub points: Vec<Id>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Add a circular arc.
    pub fn sketch_arc(&mut self, sketch: Id, a: &ArcSpec) -> Result<Added> {
        Err(Error::NotPorted("sketch_arc"))
    }

    // PORT-STUB
    /// Add a straight segment.
    pub fn sketch_line(&mut self, sketch: Id, l: &LineSpec) -> Result<Added> {
        Err(Error::NotPorted("sketch_line"))
    }

    // PORT-STUB
    /// Add a regular polygon whose side count follows a native item-value formula.
    /// The evaluated count must be an integer in 3..=64; existing point and first-side ids survive count edits.
    pub fn sketch_polygon_sides(&mut self, sketch: Id, g: &PolygonSpec, sides: &Num) -> Result<Added> {
        Err(Error::NotPorted("sketch_polygon_sides"))
    }

    // PORT-STUB
    /// Add connected segments through the given points.
    pub fn sketch_polyline(&mut self, sketch: Id, pl: &PolylineSpec) -> Result<Added> {
        Err(Error::NotPorted("sketch_polyline"))
    }

    // PORT-STUB
    /// Add a slot.
    pub fn sketch_slot(&mut self, sketch: Id, sl: &SlotSpec) -> Result<Added> {
        Err(Error::NotPorted("sketch_slot"))
    }
}
