//! Native sketch corner cuts with the app's six driving size modes.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::EditedSketch;
use crate::sketch::EntityRef;
use crate::sketch::PointSel;
use crate::value::Num;
use crate::Id;
use qymcad_ops::{CornerCut, CornerSet, CornerTool, SketchOp};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// Size of a sketch fillet or chamfer, using the native app's measurement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum CornerSize {
    /// Fillet radius, in mm.
    Radius {
        /// Driving radius or formula.
        value: Num,
    },
    /// Straight chord between the fillet's touching points, in mm.
    Chord {
        /// Driving chord length or formula.
        value: Num,
    },
    /// Length along the fillet arc, in mm.
    ArcLength {
        /// Driving arc length or formula.
        value: Num,
    },
    /// Equal-setback chamfer measured by the cut's length, as in the app.
    Symmetric {
        /// Driving cut length, not setback, or formula.
        value: Num,
    },
    /// Chamfer measured along the two ordered original sides.
    TwoDist {
        /// Setback along the first selected side, or formula.
        first: Num,
        /// Setback along the second selected side, or formula.
        second: Num,
    },
    /// Chamfer measured by its first setback and angle from that side.
    DistAngle {
        /// Setback along the first selected side, or formula.
        first: Num,
        /// Angle in degrees, or formula.
        second: Num,
    },
}

/// One corner identified without an ambiguous cursor-sector guess.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CornerSpec {
    /// Ordered pair of different curves ending at the selected point.
    pub curves: [EntityRef; 2],
    /// Shared endpoint of the two selected curves.
    pub point: PointSel,
    /// Native measurement and its driving sizes.
    pub size: CornerSize,
}

impl Session {
    /// Round or bevel a shared endpoint through the same native corner path as the app: the corner of the two curves
    /// nearest the shared point. Returns the new driving size dimensions in the order of the request.
    pub fn sketch_corner(&mut self, sketch: Id, spec: &CornerSpec) -> Result<EditedSketch> {
        let id = self.sketch_id(sketch)?;
        let first = self.one_curve(id, &spec.curves[0])?;
        let second = self.one_curve(id, &spec.curves[1])?;
        let point = self.one_point(id, &spec.point)?;
        let near = {
            let read = self.native.read();
            let rec = read.doc().sketch(id).expect("resolved sketch");
            let ending = qymcad_ops::curves_ending_at(rec, point);
            if first == second || !ending.contains(&first) || !ending.contains(&second) {
                return Err(Error::Invalid("corner requires two different curves ending at the selected shared point".into()));
            }
            rec.points.get(point).expect("resolved point").at
        };
        let sizes: Vec<&Num> = match &spec.size {
            CornerSize::Radius { value }
            | CornerSize::Chord { value }
            | CornerSize::ArcLength { value }
            | CornerSize::Symmetric { value } => {
                vec![value]
            }
            CornerSize::TwoDist { first, second } | CornerSize::DistAngle { first, second } => vec![first, second],
        };
        for size in &sizes {
            if self.eval_num(size)? <= 1e-9 {
                return Err(Error::Invalid("corner sizes must be greater than 1e-9 (lengths in mm, angles in degrees)".into()));
            }
        }
        let tool = match &spec.size {
            CornerSize::Radius { value } => CornerTool::Fillet { radius: value.input()? },
            CornerSize::Chord { value } => CornerTool::FilletChord { chord: value.input()? },
            CornerSize::ArcLength { value } => CornerTool::FilletArc { length: value.input()? },
            CornerSize::Symmetric { value } => CornerTool::ChamferEqual { cut: value.input()? },
            CornerSize::TwoDist { first, second } => CornerTool::Chamfer { first: first.input()?, second: second.input()? },
            CornerSize::DistAngle { first, second } => CornerTool::ChamferAngle { leg: first.input()?, angle: second.input()? },
        };
        let redundant = self.sketch_detail(sketch)?.summary.dof.1;
        self.report_sketch_edit(sketch, |s, sketch_id| {
            let before = s.sketch_record(sketch_id);
            let corners = CornerSet::Pair { first, second, near };
            s.sketch_op(SketchOp::Corner(CornerCut { sketch: sketch_id, corners, tool }), "sketch_edit")?;
            // QymCAD 0.2 lays a fillet's centre on a point standing exactly there and ties both (F-090): the sketch
            // gains redundant constraints. The 0.1.1 server set such a point aside by 1 um; this one refuses.
            let now = s.sketch_detail(sketch)?.summary.dof.1;
            if now > redundant {
                return Err(Error::Invalid(format!(
                    "the corner would leave the sketch with {} redundant constraints it did not have; edit refused atomically, the sketch is unchanged; a known cause is a point standing exactly where QymCAD 0.2 lays the new centre or end (F-090): choose another size, or move such a point first",
                    now - redundant
                )));
            }
            // The app lays the sizes in the order of its tool: the radius, chord, arc or cut; the first leg, then the
            // second leg or the angle.
            let dimensions = Self::new_driving_dimensions(&before, &s.sketch_record(sketch_id));
            if dimensions.len() != sizes.len() {
                return Err(Error::Invalid("native corner driving dimension is missing or ambiguous".into()));
            }
            Ok(dimensions)
        })
    }
}
