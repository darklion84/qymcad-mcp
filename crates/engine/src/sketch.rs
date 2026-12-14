//! Sketches: planar profiles. Every entity added here is fully dimensioned (size and position from the sketch
//! origin), with the given expressions as the driving values, so the sketch stays fully defined and editable
//! in the QymCAD GUI.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::value::Num;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

mod constrain;
mod constrain_native;
mod construction;
mod corner_edit;
mod detail;
mod draw_figures;
mod draw_native;
mod edit_report;
mod edits;
mod entities;
mod figures;
mod mirror_point;
mod native;
mod offset_edit;
pub(crate) mod outlines;
pub(crate) mod patterns;
mod project;
mod selectors;
mod splines;
mod text;

pub use construction::{ConstructionEdit, ConstructionState};
pub use corner_edit::{CornerSize, CornerSpec};
pub use edits::{BreakSpec, CurvePickSpec, EditedSketch, ExtendSpec, RotateSpec, TransformSpec};
pub use mirror_point::MirrorPointSpec;
pub use offset_edit::SketchOffsetSpec;
pub use patterns::{SketchPatternKind, SketchPatternResult};

pub use constrain::{ConstrainSpec, Constrained, ConstraintKind, DistAxis, FrameRef, SketchRef};
pub use detail::{ConstraintInfo, EntityInfo, PointInfo, SketchDetail};
pub use entities::{Added, ArcSpec, LineSpec, PolygonSpec, PolylineSpec, SlotSpec, Xy};
pub use figures::{EllipseArcSpec, EllipseSpec, RectAnchor, RectSpec};
pub use selectors::{
    CurveQuery, EntityRef, OriginRef, PointRole, PointRoleSel, PointSel, SketchCurveKind, SketchCurveSel, TangentCircleSpec,
};
pub use splines::SplineSpec;
pub use text::{TextFont, TextInfo, TextSpec};

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectionResult {
    pub projections: Vec<Id>,
    pub entities: Vec<Id>,
    pub points: Vec<Id>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AddedPoint {
    pub point: Id,
    pub reused: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct IsolatedPointInfo {
    pub id: Id,
    #[serde(serialize_with = "crate::session::serialize_coordinate")]
    pub x: f64,
    #[serde(serialize_with = "crate::session::serialize_coordinate")]
    pub y: f64,
    /// Whether native constraints leave this point no freedom to move.
    pub dimensioned: bool,
}

/// Where a sketch (or an offset plane) sits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlaneRef {
    /// A base plane: `XY` (normal +Z), `XZ` (normal −Y), `YZ` (normal +X).
    Base(BaseName),
    /// A datum plane by id (from `plane_offset`).
    Plane(Id),
    /// A planar face of a body (face id from `topology`).
    Face { body: crate::BodyId, face: crate::TopoId },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum BaseName {
    XY,
    XZ,
    YZ,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ContourInfo {
    pub id: Id,
    /// The enclosing contour, if any. Extruding a contour extrudes it minus its direct children (holes).
    pub parent: Option<Id>,
    /// Whether the contour is a closed profile.
    pub closed: bool,
    /// mm²
    pub area: f64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SketchWorldFrame {
    /// World origin in mm (including component placement and any GUI origin shift).
    #[serde(serialize_with = "crate::session::serialize_coordinates")]
    pub origin: [f64; 3],
    /// World unit direction of positive sketch x.
    #[serde(serialize_with = "crate::session::serialize_coordinates")]
    pub x_axis: [f64; 3],
    /// World unit direction of positive sketch y.
    #[serde(serialize_with = "crate::session::serialize_coordinates")]
    pub y_axis: [f64; 3],
    /// World unit normal, x cross y.
    #[serde(serialize_with = "crate::session::serialize_coordinates")]
    pub normal: [f64; 3],
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SketchInfo {
    pub id: Id,
    pub name: String,
    /// Owning Part; omitted in documents without assembly structure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_part: Option<Id>,
    pub plane: String,
    /// Resolved world frame, or null when the sketch's host cannot be resolved.
    pub world_frame: Option<SketchWorldFrame>,
    /// Remaining degrees of freedom (0 = fully defined) and redundant constraints.
    pub dof: (i32, i32),
    pub contours: Vec<ContourInfo>,
    /// Non-system points that belong to no entity.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub isolated_points: Vec<IsolatedPointInfo>,
    /// Native texts, including construction texts and their baked glyph contour counts.
    pub texts: Vec<TextInfo>,
}

/// What a projection takes from a body, by descriptor. Was `qymcad_core::model::ProjSource`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum ProjSource {
    /// A single edge of a body.
    Edge(crate::TopoId),
    /// A whole face: its entire outline is projected.
    Face(crate::TopoId),
}

#[allow(unused_variables)]
impl Session {
    /// The contours picked by points in the sketch plane, as a click in the app picks them: for each point,
    /// the innermost closed contour that contains it (its region, minus the contours inside it, is what a
    /// feature takes). Points are evaluated once; the ids are what the feature stores. A point outside every
    /// contour, or within 1e-6 mm of a contour's edge, is refused. Repeated contours are listed once.
    pub fn contours_at(&self, sketch: Id, points: &[[Num; 2]]) -> Result<Vec<Id>> {
        self.click_contours(sketch, points)
    }

    /// Create an empty sketch on `plane`. Returns the sketch id (also its timeline node id).
    pub fn sketch_create(&mut self, plane: &PlaneRef, name: Option<&str>) -> Result<Id> {
        self.create_sketch(plane, name)
    }

    /// Apply a sketch edit as one unit (restored on error). When features are built from the sketch they are
    /// rebuilt; if a feature that built before fails now, the edit is rolled back and the errors returned.
    pub fn sketch_edit<T>(&mut self, sketch: Id, edit: impl FnOnce(&mut Session) -> Result<T>) -> Result<(T, Option<Rebuild>)> {
        self.edit_sketch(sketch, edit)
    }

    /// Project body geometry into a sketch and rebuild its consumers as one atomic edit: the app's associative
    /// projection, its curves ordinary geometry. A source the sketch already projects is reported, not projected again.
    pub fn sketch_project(
        &mut self,
        sketch: Id,
        body: impl Into<crate::BodyId>,
        sources: &[ProjSource],
    ) -> Result<(ProjectionResult, Option<Rebuild>)> {
        self.project_into_sketch(sketch, body.into(), sources)
    }

    /// Add a circle centred at (`cx`, `cy`) with diameter `d`. Returns the circle entity id.
    pub fn sketch_circle(&mut self, sketch: Id, cx: &Num, cy: &Num, d: &Num, construction: bool) -> Result<Id> {
        self.draw_circle(sketch, cx, cy, d, construction)
    }

    /// Add a native isolated point or reuse an existing non-system point within 1e-6 mm.
    pub fn sketch_point(&mut self, sketch: Id, x: &Num, y: &Num, dimensioned: bool) -> Result<AddedPoint> {
        self.draw_point(sketch, x, y, dimensioned)
    }

    /// Delete only an isolated non-system point, preserving any entity incident to a refused point.
    pub fn sketch_remove_point(&mut self, sketch: Id, point: Id) -> Result<()> {
        let id = self.sketch_id(sketch)?;
        let rec = self.sketch_record(id);
        let found = rec
            .points
            .ids()
            .find(|p| p.raw() == point)
            .ok_or_else(|| Error::NotFound(format!("point {point} in sketch {sketch} (see sketch_info)")))?;
        if rec.frame.holds(found) {
            return Err(Error::Invalid(format!("point {point} anchors the sketch's origin/axes and cannot be removed")));
        }
        if let Some(entity) = rec.entities.iter().find(|e| e.kind.points().contains(&found)) {
            return Err(Error::Invalid(format!(
                "point {point} belongs to entity {}; remove that entity with sketch_remove instead",
                entity.id.raw()
            )));
        }
        let drilled = self.native.read().doc().timeline().nodes().iter().any(|node| {
            matches!(&node.kind, qymcad_doc::FeatureKind::Hole(hole)
                if matches!(hole.place, qymcad_doc::HolePlace::SketchPoints { sketch, .. } if sketch == id))
        });
        if drilled {
            return Err(Error::Invalid(format!("point {point} is used by a sketch hole; delete the hole first")));
        }
        let items = qymcad_ops::SketchItems { points: vec![found], ..Default::default() };
        self.sketch_op(qymcad_ops::SketchOp::DeleteItems(qymcad_ops::DeleteItems { sketch: id, items }), "sketch_remove")?;
        Ok(())
    }
}

/// A projection of body geometry into a sketch, as `sketch_project` reports it. Was `qymcad_core::model::SketchProjection`.
#[derive(Clone, Debug, PartialEq)]
pub struct SketchProjection {
    pub id: Id,
    /// Source body, with its slot.
    pub body: crate::BodyId,
    pub src: ProjSource,
    /// Derived points (driven).
    pub points: Vec<Id>,
    /// Derived entities (driven).
    pub entities: Vec<Id>,
}

/// Narrow replacements for the places where `qymcad-mcp` reached into the QymCAD `Project` through `Session::project()`.
#[allow(unused_variables)]
impl Session {
    /// The Part owning a sketch. Was `project().sketch_owner(sketch)`.
    pub fn sketch_owner(&self, sketch: Id) -> Option<Id> {
        self.native_sketch_owner(self.sketch_id(sketch).ok()?).ok().map(qymcad_doc::Id::raw)
    }

    /// The projections of `sketch` whose ids are in `ids`. Was `project().sketches[..].projections` filtered by id.
    pub fn sketch_projections(&self, sketch: Id, ids: &[Id]) -> Vec<SketchProjection> {
        self.projections_of(sketch, ids)
    }
}
