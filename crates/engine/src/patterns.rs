//! Copies of a whole body: linear and circular arrays, mirror. QymCAD patterns the source BODY (not a single
//! feature): the result is one body holding every copy. Atomic like every feature.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::sketch::PlaneRef;
use crate::topology::Axis;
use crate::value::Num;
use crate::Id;

/// One direction of a linear array: the step between copies and how many copies (the original included).
#[derive(Clone, Debug, PartialEq)]
pub struct ArrayDir {
    /// Step along X between copies, mm (number or expression).
    pub dx: Num,
    /// Step along Y between copies, mm (number or expression).
    pub dy: Num,
    /// Step along Z between copies, mm (number or expression).
    pub dz: Num,
    /// Copies along this direction, the original included (number or expression); at most 1000 per array.
    pub count: Num,
}

/// An axis to turn about.
#[derive(Clone, Debug, PartialEq)]
pub enum AxisRef {
    /// The sketch's x axis (revolve only).
    SketchX,
    /// The sketch's y axis (revolve only).
    SketchY,
    /// A line entity of the revolved sketch, usually a construction line (revolve only).
    Line(Id),
    /// A world axis through the origin.
    World(Axis),
    /// An existing datum axis.
    Datum(Id),
    /// A fixed axis through `origin` along `dir` (creates a datum axis).
    Through { origin: [f64; 3], dir: [f64; 3] },
    /// The axis of a cylindrical or conical face (creates a datum axis that follows the face). `body` defaults
    /// to the current body of the active part.
    FaceAxis { body: Option<crate::BodyId>, face: crate::TopoId },
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// `count` copies of the whole body turned about `axis` (default world Z). QymCAD's step is `360/count` when
    /// `angle` ≥ 359.9°, otherwise `angle/count` (so the last copy stands at `angle·(count−1)/count`, F-027).
    pub fn circular_array(
        &mut self,
        body: Option<Id>,
        count: &Num,
        angle: &Num,
        axis: Option<&AxisRef>,
        name: Option<&str>,
    ) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("circular_array"))
    }

    // PORT-STUB
    /// `count` copies along `d1` (and `d2`, if given) of the whole body, as one body.
    pub fn linear_array(&mut self, body: Option<Id>, d1: &ArrayDir, d2: Option<&ArrayDir>, name: Option<&str>) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("linear_array"))
    }

    // PORT-STUB
    /// Mirror the whole body about a base plane, a datum plane or a planar face. `keep` keeps the original too
    /// (one body holding both halves); otherwise only the image remains.
    pub fn mirror(&mut self, body: Option<Id>, plane: &PlaneRef, keep: bool, name: Option<&str>) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("mirror"))
    }
}
