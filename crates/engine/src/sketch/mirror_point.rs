//! The app's point mirror, with the copy tied to its source through the mirror centre by the app itself.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::EditedSketch;
use crate::sketch::PointSel;
use crate::sketch::SketchCurveSel;
use crate::Id;
use qymcad_doc::AnyId;
use qymcad_ops::{MirrorAbout, MirrorItems, SketchOp};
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

impl Session {
    /// Mirror curves about a point through the app's own mirror (`MirrorAbout::Point`): the copy keeps the size
    /// dimensions it carries, and the app ties each copied point to its source with the centre as their midpoint (and
    /// each copied circle to its source's radius), so the copy follows the source's position and the centre.
    pub fn sketch_mirror_point(&mut self, sketch: Id, spec: &MirrorPointSpec) -> Result<EditedSketch> {
        let id = self.sketch_id(sketch)?;
        let entities = self.some_curves(id, &spec.curves)?;
        let centre = self.one_point(id, &spec.about)?;
        self.report_sketch_edit(sketch, |s, sketch| {
            let mirror = MirrorItems { sketch, entities, points: Vec::new(), about: MirrorAbout::Point(centre), mirror: None };
            if !s.sketch_op(SketchOp::Mirror(mirror), "sketch_edit")?.iter().any(|made| matches!(made, AnyId::Entity(_))) {
                return Err(Error::Invalid("the mirror made no copy of the selected curves".into()));
            }
            Ok(Vec::new())
        })
    }
}
