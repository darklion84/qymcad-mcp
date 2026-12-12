//! Native associative sketch offsets and their persisted formula-bearing distances.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::EditedSketch;
use crate::sketch::SketchCurveSel;
use crate::value::Num;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// Offset native sketch curves to the side selected by a one-time geometric hint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SketchOffsetSpec {
    /// Source chain, loop or individual native curves; construction chains are unsupported upstream.
    pub curves: SketchCurveSel,
    /// Nonzero distance in mm or a driving formula; a negative value reverses the selected side.
    pub distance: Num,
    /// One-time side-selection point in sketch coordinates, not a replayed driver.
    pub toward: [Num; 2],
    /// Name the created native distance only when the offset has exactly one driving dimension.
    #[serde(default)]
    pub dimension_name: Option<String>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Copy native curves at a formula-driven offset, retaining native associations and refusing tied sides.
    pub fn sketch_offset(&mut self, sketch: Id, spec: &SketchOffsetSpec) -> Result<EditedSketch> {
        Err(Error::NotPorted("sketch_offset"))
    }
}
