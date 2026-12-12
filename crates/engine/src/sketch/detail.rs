//! `SketchDetail`: everything `sketch_constrain` needs to refer to — entities, points, constraints — on top of
//! the compact `SketchInfo` summary.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::SketchInfo;
use crate::Id;
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PointInfo {
    pub id: Id,
    #[serde(serialize_with = "crate::session::serialize_coordinate")]
    pub x: f64,
    #[serde(serialize_with = "crate::session::serialize_coordinate")]
    pub y: f64,
    /// Frame points: `origin` (0,0), `frame` (the axes' anchor at 0,0), `x_axis` (1,0), `y_axis` (0,1);
    /// `angle_reference`: a construction point on the +x side of a centre, the zero of its direction dimensions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct EntityInfo {
    pub id: Id,
    /// `line`, `arc`, `circle`, `ellipse`, `ellipse_arc` or `spline`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// line: [start, end]; arc: [centre, start, end]; circle: [centre]; ellipse: [centre, major, minor].
    pub points: Vec<Id>,
    /// Ordered interpolation node ids of a spline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nodes: Option<Vec<Id>>,
    /// Whether a spline is closed; its ordered nodes are also listed in `points`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
    /// Radius of a circle or arc.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r: Option<f64>,
    /// Arc direction from start to end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ccw: Option<bool>,
    /// Construction geometry (not part of any profile).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub construction: bool,
    /// Native projection record still owns this curve (also true for unknown sources).
    pub driven: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// attached / unknown while associated; detached after a release observed in this Session.
    pub projection_state: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection_body: Option<Id>,
    /// Associated projection reads another part's local coordinates and ignores its placement.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cross_part: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geometry: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ConstraintInfo {
    /// Position in the sketch's constraint list (`sketch_remove` takes it; later ones shift on removal).
    pub index: usize,
    /// e.g. `distance_x`, `radius`, `angle`, `horizontal`, `point_on_line`, `tangent`.
    pub kind: String,
    /// The point ids it acts on.
    pub points: Vec<Id>,
    /// A dimension's value (mm or degrees; a point-line distance is signed by side).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// A dimension's expression.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expr: Option<String>,
    /// A reference dimension: measures, constrains nothing.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reference: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SketchDetail {
    #[serde(flatten)]
    pub summary: SketchInfo,
    pub entities: Vec<EntityInfo>,
    pub points: Vec<PointInfo>,
    pub constraints: Vec<ConstraintInfo>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// The sketch summary plus its entities, points and constraints.
    pub fn sketch_detail(&self, sketch: Id) -> Result<SketchDetail> {
        Err(Error::NotPorted("sketch_detail"))
    }
}
