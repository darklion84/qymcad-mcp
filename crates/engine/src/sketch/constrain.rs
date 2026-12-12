//! Geometric constraints and driving dimensions between existing sketch points and entities, and removal of
//! entities and constraints.
//!
//! A constraint that would over-constrain the sketch is refused (rank analysis: `sketch_dof` before and after),
//! except a geometric one that is already implied and satisfied, which is simply not added. A dimension that
//! is independent but cannot be satisfied fails the solve and is rolled back.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::PointRoleSel;
use crate::sketch::SketchCurveSel;
use crate::value::Num;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// A reference to sketch geometry: a point or entity id from `sketch_info`, or the sketch's frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SketchRef {
    /// A point id or an entity id (line, arc, circle) from `sketch_info`.
    Id(Id),
    /// `"origin"` (a point), `"x_axis"` or `"y_axis"` (lines).
    Frame(FrameRef),
    /// One uniquely selected native curve, by ids or a strict description.
    Curve(SketchCurveSel),
    /// An owned point role on exactly one native curve.
    Point(PointRoleSel),
}

/// The origin or a coordinate axis of the selected sketch.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FrameRef {
    /// The sketch origin (0, 0), a point.
    Origin,
    /// The x axis, a line through the origin.
    XAxis,
    /// The y axis, a line through the origin.
    YAxis,
}

/// What to constrain. Geometric constraints take no value; dimensions (`distance`, `angle`, `diameter`,
/// `radius`) take one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintKind {
    /// [point, point]: the points coincide (two circles/arcs: concentric).
    Coincident,
    /// [line] or [point, point]: horizontal.
    Horizontal,
    /// [line] or [point, point]: vertical.
    Vertical,
    /// [line, line].
    Parallel,
    /// [line, line].
    Perpendicular,
    /// [line, line]: on one straight line.
    Collinear,
    /// [line, line]: equal length; [circle/arc, circle/arc]: equal radius.
    Equal,
    /// Two curves, including ellipses and splines; the current geometry chooses the contact branch.
    Tangent,
    /// [circle/arc or point, circle/arc or point]: same centre.
    Concentric,
    /// [point, line]: the point is the middle of the line.
    Midpoint,
    /// [point, line]: the point lies on the (infinite) line; [point, circle/arc]: on the circle.
    PointOnLine,
    /// [point, curve]: the point lies on a native line, circle, arc, ellipse or spline.
    PointOnCurve,
    /// [point, curve] or [curve, curve]: least distance, measured on the drawn curves.
    CurveDistance,
    /// [point, point, line]: the points are mirror images about the line.
    Symmetric,
    /// [point]: pinned where it is now.
    Fix,
    /// [point, point], [line] (its length), [point, line] or [line, line] (perpendicular distance; the lines are
    /// made parallel too unless they already are constrained so). Circles and arcs stand for their centre. `axis`
    /// x/y measures only along that axis (point pairs and lines).
    Distance,
    /// [line, line]: the angle between them, degrees (0..180). The line directions are picked from the
    /// current geometry so the closer of θ and 180−θ is meant.
    Angle,
    /// [circle/arc].
    Diameter,
    /// [circle/arc].
    Radius,
}

/// Direction of a distance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DistAxis {
    /// The straight distance (default).
    #[default]
    Aligned,
    /// Only the x difference.
    X,
    /// Only the y difference.
    Y,
}

/// A request to `sketch_constrain`.
#[derive(Clone, Debug, PartialEq)]
pub struct ConstrainSpec {
    /// Constraint or dimension to create.
    pub kind: ConstraintKind,
    /// Point and curve selectors in the argument order required by kind.
    pub refs: Vec<SketchRef>,
    /// A driving dimension value, or an optional reference measurement.
    pub value: Option<Num>,
    /// Coordinate axis used only for ordinary distances.
    pub axis: DistAxis,
    /// A reference (driven) dimension: shows the measured value, constrains nothing.
    pub reference: bool,
}

/// The outcome of `sketch_constrain`.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Constrained {
    /// Index of the new constraint (`sketch_info.constraints`); `None` when it was already implied.
    pub index: Option<usize>,
    /// All appended constraint indices; native tangency can also append endpoint membership.
    pub indices: Vec<usize>,
    /// Set when nothing was added, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The sketch's degrees of freedom and redundant constraints afterwards.
    pub dof: (i32, i32),
}

impl Session {
    /// Add a geometric constraint or a driving dimension between existing points/entities of a sketch. Refused
    /// (and nothing changes) when it over-constrains the sketch or cannot be satisfied.
    pub fn sketch_constrain(&mut self, sketch: Id, c: &ConstrainSpec) -> Result<Constrained> {
        self.constrain_native(sketch, c)
    }

    /// Delete constraint `index` (indices of later constraints shift down by one).
    pub fn sketch_remove_constraint(&mut self, sketch: Id, index: usize) -> Result<()> {
        let id = self.sketch_id(sketch)?;
        let read = self.native.read();
        let rec = read.doc().sketch(id).expect("resolved sketch");
        let constraint =
            rec.constraints.iter().nth(index).ok_or_else(|| Error::NotFound(format!("constraint {index} in sketch {sketch}")))?.id;
        let items = qymcad_ops::SketchItems { constraints: vec![constraint], ..Default::default() };
        self.sketch_op(qymcad_ops::SketchOp::DeleteItems(qymcad_ops::DeleteItems { sketch: id, items }), "sketch_remove")?;
        Ok(())
    }

    /// Delete a text object, or an entity with what the app's delete takes along: the points only it used, the
    /// constraints on them and the own constraints of a figure it broke.
    pub fn sketch_remove_entity(&mut self, sketch: Id, entity: Id) -> Result<()> {
        let id = self.sketch_id(sketch)?;
        let rec = self.sketch_record(id);
        let items = if let Some(text) = rec.texts.ids().find(|t| t.raw() == entity) {
            qymcad_ops::SketchItems { texts: vec![text], ..Default::default() }
        } else if let Some(curve) = rec.entities.ids().find(|e| e.raw() == entity) {
            qymcad_ops::SketchItems { entities: vec![curve], ..Default::default() }
        } else {
            return Err(Error::NotFound(format!("entity {entity} in sketch {sketch} (see sketch_info)")));
        };
        self.sketch_op(qymcad_ops::SketchOp::DeleteItems(qymcad_ops::DeleteItems { sketch: id, items }), "sketch_remove")?;
        Ok(())
    }
}
