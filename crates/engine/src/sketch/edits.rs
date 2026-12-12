//! One-time native curve edits (trim, extend, break) and the report every sketch edit returns.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::ConstraintInfo;
use crate::sketch::EntityRef;
use crate::value::Num;
use crate::Id;
use qymcad_doc::{AnyId, ValueInput};
use qymcad_math::{Point2, Vec2};
use qymcad_ops::{BreakAt, ExtendCurve, ExtendEnds, ExtendTill, ItemTransform, SketchOp, TransformItems, TrimAt};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeSet;

/// A unique curve and a one-time location on the part to edit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurvePickSpec {
    /// Exactly one curve in the sketch.
    pub curve: EntityRef,
    /// One-time pick in sketch coordinates; it does not replay after parameter edits.
    pub at: [Num; 2],
}

/// Extend an open end with the native target and end-selection rules.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtendSpec {
    /// Exactly one open curve.
    pub curve: EntityRef,
    /// One-time point choosing the end to extend, in sketch coordinates.
    pub at: [Num; 2],
    /// The boundary to reach; otherwise the nearest boundary along the end.
    #[serde(default)]
    pub target: Option<EntityRef>,
    /// Extend both open ends instead of the end nearest `at`.
    #[serde(default)]
    pub both: bool,
}

/// Split a curve at a picked location or at all its intersections.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BreakSpec {
    /// Exactly one curve.
    pub curve: EntityRef,
    /// The split point; required unless `intersections` is true.
    #[serde(default)]
    pub at: Option<[Num; 2]>,
    /// Split at every intersection with other curves (construction curves included); excludes `at`.
    #[serde(default)]
    pub intersections: bool,
}

/// A one-shot translation of selected sketch curves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransformSpec {
    /// Non-empty curve entity ids in this sketch.
    pub entities: Vec<Id>,
    /// Translation in sketch coordinates, evaluated once.
    pub dx: Num,
    /// Translation in sketch coordinates, evaluated once.
    pub dy: Num,
}

/// A one-shot rotation of selected sketch curves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RotateSpec {
    /// Non-empty curve entity ids in this sketch.
    pub entities: Vec<Id>,
    /// Rotation centre in sketch coordinates, evaluated once.
    pub centre: [Num; 2],
    /// Counter-clockwise angle in degrees, evaluated once.
    pub angle: Num,
}

/// What a sketch edit changed, and the sketch's freedom afterwards.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct EditedSketch {
    /// Entity ids allocated by the edit.
    pub created_entities: Vec<Id>,
    /// Entity ids removed by the edit.
    pub removed_entities: Vec<Id>,
    /// Kept entity ids whose geometry changed.
    pub changed_entities: Vec<Id>,
    /// Point ids allocated by the edit.
    pub created_points: Vec<Id>,
    /// Point ids removed by the edit.
    pub removed_points: Vec<Id>,
    /// Indices of the driving dimensions that hold the sizes asked for (offset distance, corner sizes), in
    /// the order of the request; empty for trim, extend, break and mirror.
    pub dimensions: Vec<usize>,
    /// Formula dimensions that the edit removed, as they were before it (their old indices).
    pub dropped_formulas: Vec<ConstraintInfo>,
    /// Native offset associations released by the edit.
    pub released_offsets: Vec<Id>,
    /// Constraints or dimensions removed or released by the native edit.
    pub released_constraints: Vec<ConstraintInfo>,
    /// Remaining degrees of freedom and redundant constraints; freedom alone is never a refusal.
    pub dof: (i32, i32),
    /// Point ids that can still move.
    pub free_points: Vec<Id>,
}

impl Session {
    /// Split a curve at a pick (the app's break). Splitting at every intersection has no native door in 0.2.
    pub fn sketch_break(&mut self, sketch: Id, spec: &BreakSpec) -> Result<EditedSketch> {
        let id = self.sketch_id(sketch)?;
        let entity = self.one_curve(id, &spec.curve)?;
        if spec.intersections == spec.at.is_some() {
            return Err(Error::Invalid("break needs exactly one of `at` or `intersections: true`".into()));
        }
        let Some(at) = &spec.at else {
            return Err(Error::Invalid(
                "break at every intersection (`intersections: true`) is not available in QymCAD 0.2: break at each crossing with `at`"
                    .into(),
            ));
        };
        let at = self.xy(&at[0], &at[1])?;
        self.report_sketch_edit(sketch, |s, sketch| {
            s.sketch_op(SketchOp::Break(BreakAt { sketch, entity, at }), "sketch_edit")?;
            Ok(Vec::new())
        })
    }

    /// Extend an open end to a boundary, as the app's extend does.
    pub fn sketch_extend(&mut self, sketch: Id, spec: &ExtendSpec) -> Result<EditedSketch> {
        let id = self.sketch_id(sketch)?;
        let entity = self.one_curve(id, &spec.curve)?;
        let near = self.xy(&spec.at[0], &spec.at[1])?;
        let till = match &spec.target {
            Some(target) => {
                let target = self.one_curve(id, target)?;
                if target == entity {
                    return Err(Error::Invalid("the extension boundary must be a different curve".into()));
                }
                ExtendTill::Curve(target)
            }
            None => ExtendTill::Next,
        };
        let ends = if spec.both { ExtendEnds::Both } else { ExtendEnds::Nearer };
        self.report_sketch_edit(sketch, |s, sketch| {
            s.sketch_op(SketchOp::Extend(ExtendCurve { sketch, entity, near, ends, till }), "sketch_edit")?;
            Ok(Vec::new())
        })
    }

    /// Copy curves once by an evaluated shift; the copy is not linked to its source.
    pub fn sketch_transform_copy(&mut self, sketch: Id, spec: &TransformSpec) -> Result<EditedSketch> {
        let by = Vec2 { x: self.eval_num(&spec.dx)?, y: self.eval_num(&spec.dy)? };
        let id = self.sketch_id(sketch)?;
        let entities = self.curve_ids(id, &spec.entities)?;
        self.refuse_pattern_copies(id, &entities)?;
        self.report_sketch_edit(sketch, |s, sketch| {
            let how = ItemTransform::Copy { by };
            let items = TransformItems { sketch, entities, texts: Vec::new(), points: Vec::new(), how };
            if !s.sketch_op(SketchOp::Transform(items), "sketch_edit")?.iter().any(|made| matches!(made, AnyId::Entity(_))) {
                return Err(Error::Invalid("the selected curves could not be copied".into()));
            }
            Ok(Vec::new())
        })
    }

    /// Move curves once by an evaluated shift; this is not parametric.
    pub fn sketch_transform_move(&mut self, sketch: Id, spec: &TransformSpec) -> Result<EditedSketch> {
        let by = Vec2 { x: self.eval_num(&spec.dx)?, y: self.eval_num(&spec.dy)? };
        self.transform_in_place(sketch, &spec.entities, ItemTransform::Move { by }, move |p| p + by)
    }

    /// Rotate curves once by an evaluated angle about an evaluated centre; this is not parametric.
    pub fn sketch_transform_rotate(&mut self, sketch: Id, spec: &RotateSpec) -> Result<EditedSketch> {
        let about = self.xy(&spec.centre[0], &spec.centre[1])?;
        let angle = self.eval_num(&spec.angle)?;
        let (sin, cos) = angle.to_radians().sin_cos();
        let how = ItemTransform::Rotate { about, by: ValueInput::Literal(angle) };
        self.transform_in_place(sketch, &spec.entities, how, move |p| {
            let (x, y) = (p.x - about.x, p.y - about.y);
            Point2 { x: about.x + x * cos - y * sin, y: about.y + x * sin + y * cos }
        })
    }

    /// Remove the part of a curve between the intersections around a pick, as the app's trim does. A curve with
    /// no intersection is removed whole.
    pub fn sketch_trim(&mut self, sketch: Id, spec: &CurvePickSpec) -> Result<EditedSketch> {
        let id = self.sketch_id(sketch)?;
        let entity = self.one_curve(id, &spec.curve)?;
        let near = self.xy(&spec.at[0], &spec.at[1])?;
        self.report_sketch_edit(sketch, |s, sketch| {
            s.sketch_op(SketchOp::Trim(TrimAt { sketch, entity, near }), "sketch_edit")?;
            Ok(Vec::new())
        })
    }

    /// A native move or turn of curves, refused when the solver leaves a requested point where the map does not take it.
    fn transform_in_place(
        &mut self,
        sketch: Id,
        raw: &[Id],
        how: ItemTransform,
        expected: impl Fn(Point2) -> Point2,
    ) -> Result<EditedSketch> {
        let id = self.sketch_id(sketch)?;
        let entities = self.curve_ids(id, raw)?;
        self.refuse_pattern_copies(id, &entities)?;
        let before = self.sketch_record(id);
        let moved_points: BTreeSet<_> = entities.iter().filter_map(|e| before.entities.get(*e)).flat_map(|e| e.kind.points()).collect();
        let held = |s: &Self| {
            let detail = s.sketch_detail(sketch).ok();
            let names: Vec<String> = detail
                .map(|d| d.constraints)
                .unwrap_or_default()
                .into_iter()
                .filter(|c| c.points.iter().any(|p| moved_points.iter().any(|m| m.raw() == *p)))
                .map(|c| match c.expr {
                    Some(expr) => format!("{}={} (constraint {})", c.kind, expr, c.index),
                    None => format!("{} (constraint {})", c.kind, c.index),
                })
                .collect();
            if names.is_empty() {
                "constraints or dimensions".to_string()
            } else {
                names.join(", ")
            }
        };
        self.report_sketch_edit(sketch, |s, sketch| {
            s.sketch_op(
                SketchOp::Transform(TransformItems { sketch, entities: entities.clone(), texts: Vec::new(), points: Vec::new(), how }),
                "sketch_edit",
            )?;
            let after = s.sketch_record(sketch);
            let (mut requested, mut moved) = (false, false);
            for point in &moved_points {
                let (Some(a), Some(b)) = (before.points.get(*point), after.points.get(*point)) else { continue };
                let want = expected(a.at);
                requested |= (want - a.at).length() > 1e-6;
                moved |= (b.at - a.at).length() > 1e-6;
                if (b.at - want).length() > 1e-6 {
                    let curve = entities.iter().find(|e| before.entities.get(**e).is_some_and(|e| e.kind.points().contains(point)));
                    return Err(Error::Invalid(format!(
                        "native solver did not place curve {} at the requested transform; held by {}",
                        curve.map_or(0, |c| c.raw()),
                        held(s)
                    )));
                }
            }
            if requested && !moved {
                return Err(Error::Invalid(format!("native solver left the requested transform as a no-op; held by {}", held(s))));
            }
            Ok(Vec::new())
        })
    }
}
