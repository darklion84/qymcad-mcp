//! Edit and discover native sketch, feature and sketch-item driving dimensions.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::value::Num;
use crate::Id;
use serde::Serialize;

/// A dimension selected by its current sketch constraint index or native feature/item key.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(untagged)]
pub enum DimensionTarget {
    /// A dimensional constraint from `sketch_detail` (zero-based index).
    Sketch {
        /// Sketch id.
        sketch: Id,
        /// Current constraint index; persistence uses the native reference ids.
        constraint: usize,
    },
    /// A native numeric field of a feature or sketch item.
    Feature {
        /// Timeline node id, or the centre/item id for sketch item values.
        feature: Id,
        /// Native key such as `height`, `sides`, `w`, `h` or `turn` (ellipse axes are full sizes).
        key: String,
    },
}

/// A discoverable native named dimension, including its current value and sketch freedom.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DimensionInfo {
    /// Current selector, absent only for a stale or ambiguous imported sketch target.
    pub target: Option<DimensionTarget>,
    /// Stable native references, retained even for a stale imported dimension.
    pub references: Vec<Id>,
    /// Its case-sensitive name, empty for an unnamed dimension.
    pub name: String,
    /// Evaluated numeric value, absent when an imported target is gone.
    pub value: Option<f64>,
    /// Retained expression, absent for a literal sketch dimension.
    pub expression: Option<String>,
    /// Remaining degrees of freedom and redundant constraints of the owning sketch.
    pub dof: Option<(i32, i32)>,
    /// Chamfer branch for dist/d2 targets; d2 is effective only in asymmetric modes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Unit of a chamfer numeric target: mm, or deg for DistAngle d2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// The edited dimension and the dependent geometry rebuilt atomically with it.
#[derive(Clone, Debug, Serialize)]
pub struct DimensionEdit {
    /// Current dimension state.
    pub dimension: DimensionInfo,
    /// Dependent bodies and diagnostics.
    pub rebuild: Rebuild,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Resolve a feature or sketch-item reference for `dimension_set`; sketch items have ids but no names.
    pub fn dimension_feature_resolve(&self, reference: &str) -> Result<Id> {
        Err(Error::NotPorted("dimension_feature_resolve"))
    }

    // PORT-STUB
    /// Set or name a dimension using the app's SetDriver write, target solve and parameter-edit path.
    /// Errors restore the project and original live geometry; an empty name explicitly removes its name.
    pub fn dimension_set(&mut self, target: &DimensionTarget, value: Option<&Num>, name: Option<&str>) -> Result<DimensionEdit> {
        Err(Error::NotPorted("dimension_set"))
    }
}
