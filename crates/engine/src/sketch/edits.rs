//! One-time native curve edits (trim, extend, break) and the report every sketch edit returns.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::ConstraintInfo;
use crate::sketch::EntityRef;
use crate::value::Num;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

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

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Split a curve at a pick (the app's break) or at all its intersections.
    pub fn sketch_break(&mut self, sketch: Id, spec: &BreakSpec) -> Result<EditedSketch> {
        Err(Error::NotPorted("sketch_break"))
    }

    // PORT-STUB
    /// Extend an open end to a boundary, as the app's extend does. An end that is joined or held by a driving
    /// dimension stays, and is refused here with the reason.
    pub fn sketch_extend(&mut self, sketch: Id, spec: &ExtendSpec) -> Result<EditedSketch> {
        Err(Error::NotPorted("sketch_extend"))
    }

    // PORT-STUB
    pub fn sketch_transform_copy(&mut self, sketch: Id, spec: &TransformSpec) -> Result<EditedSketch> {
        Err(Error::NotPorted("sketch_transform_copy"))
    }

    // PORT-STUB
    pub fn sketch_transform_move(&mut self, sketch: Id, spec: &TransformSpec) -> Result<EditedSketch> {
        Err(Error::NotPorted("sketch_transform_move"))
    }

    // PORT-STUB
    pub fn sketch_transform_rotate(&mut self, sketch: Id, spec: &RotateSpec) -> Result<EditedSketch> {
        Err(Error::NotPorted("sketch_transform_rotate"))
    }

    // PORT-STUB
    /// Remove the part of a curve between the intersections around a pick, as the app's trim does. A curve with
    /// no intersection is removed whole.
    pub fn sketch_trim(&mut self, sketch: Id, spec: &CurvePickSpec) -> Result<EditedSketch> {
        Err(Error::NotPorted("sketch_trim"))
    }
}
