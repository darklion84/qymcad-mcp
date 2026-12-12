//! The app's point mirror, with the copy tied to its source through the mirror centre.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::EditedSketch;
use crate::sketch::PointSel;
use crate::sketch::SketchCurveSel;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// Copy sketch curves through a half turn about a sketch point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MirrorPointSpec {
    /// Curves to copy; a whole native figure (rectangle, polygon, slot) carries its auxiliary geometry.
    pub curves: SketchCurveSel,
    /// The mirror centre: an existing sketch point, the origin, or a point of a curve.
    pub about: PointSel,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Mirror curves about a point through the app's own copy (`mirror_about_point`), which keeps the copy's
    /// own size dimensions but leaves where it stands free. Each copied point is then tied to its source point
    /// with the centre as their midpoint (and each copied circle to its source's radius), so the copy follows
    /// the source's position, the centre and any shared formula when parameters change; a size dimension the copy
    /// carried stays its own. Only independent ties are added.
    pub fn sketch_mirror_point(&mut self, sketch: Id, spec: &MirrorPointSpec) -> Result<EditedSketch> {
        Err(Error::NotPorted("sketch_mirror_point"))
    }
}
