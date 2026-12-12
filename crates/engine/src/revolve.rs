//! Revolve: sketch profiles turned about an axis in the sketch plane, as a new body or added to / cut from /
//! intersected with the part's body. Atomic like every feature.

use crate::error::Error;
use crate::error::Result;
use crate::features::Direction;
use crate::features::Op;
use crate::patterns::AxisRef;
use crate::session::Rebuild;
use crate::session::Session;
use crate::value::Num;
use crate::Id;

/// Arguments of `Session::revolve`.
#[derive(Clone, Debug, PartialEq)]
pub struct Revolve {
    /// The sketch whose contours are revolved.
    pub sketch: Id,
    /// Contour ids; default: every top-level contour (each minus the contours inside it).
    pub profiles: Option<Vec<Id>>,
    /// The axis; it must lie in the sketch plane and must not cross the profile.
    pub axis: AxisRef,
    /// Degrees, (0, 360].
    pub angle: Num,
    /// `Normal` turns by the right-hand rule about the axis direction (sketch x → +X, sketch y → +Y of the
    /// sketch); `Reverse` the other way; `Symmetric` half each way (F-026).
    pub direction: Direction,
    /// Add (creates the first body), cut, intersect, or a new body.
    pub op: Op,
    /// Body to modify (default: the current body).
    pub target: Option<Id>,
    /// Name for the new feature, usable instead of its id later.
    pub name: Option<String>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    pub fn revolve(&mut self, a: &Revolve) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("revolve"))
    }
}
