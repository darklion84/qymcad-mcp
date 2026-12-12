//! Read-only native ruler over current topology. See ADR 0043 for support-geometry semantics.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::topology::Sel;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MeasureAt {
    Start,
    End,
    Mid,
    Center,
}

#[derive(Clone, Debug)]
pub enum MeasureOperand {
    Point([f64; 3]),
    Face { body: Id, selection: Sel },
    Edge { body: Id, selection: Sel, at: Option<MeasureAt> },
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct ResolvedMeasure {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge: Option<u32>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MeasureResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance_kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle_kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_mm: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diameter_mm: Option<f64>,
    pub resolved: Vec<ResolvedMeasure>,
    pub coordinate_frame: &'static str,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Measure current analytic support geometry with the native ruler, in world coordinates.
    /// Caller must not hold a kernel gate. Does not create history or modify the modelling recipe.
    pub fn measure(&mut self, a: MeasureOperand, b: Option<MeasureOperand>) -> Result<MeasureResult> {
        Err(Error::NotPorted("measure"))
    }
}
