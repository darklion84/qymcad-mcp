//! Sweep and loft: solids from sketch profiles moved along a path, or passed through ordered sections. Atomic
//! like every feature. Neither has a size of its own: the profile, the path and the sections are sketches, so
//! their dimensions and the planes they stand on carry the formulas.

use crate::error::Error;
use crate::error::Result;
use crate::features::Op;
use crate::session::Rebuild;
use crate::session::Session;
use crate::topology::Sel;
use crate::Id;

/// What a sweep runs along.
#[derive(Clone, Debug, PartialEq)]
pub enum SweepPath {
    /// A contour of another sketch, open or closed. `profile`: its contour id; default the only path contour.
    Sketch {
        /// The path sketch.
        sketch: Id,
        /// The path contour; required when the sketch has more than one.
        profile: Option<Id>,
    },
    /// Edges of a body that join end to end into one chain, kept by their persistent names.
    Edges {
        /// The body (default: the part's current body).
        body: Option<Id>,
        /// The edges: ids or a description.
        edges: Sel,
    },
}

/// Arguments of `Session::sweep`.
#[derive(Clone, Debug, PartialEq)]
pub struct Sweep {
    /// The profile sketch.
    pub sketch: Id,
    /// Closed profile contours; default every top-level closed contour.
    pub profiles: Option<Vec<Id>>,
    /// The path.
    pub path: SweepPath,
    /// Add (creates the first body), cut, intersect, or a new body.
    pub op: Op,
    /// Body to modify (default: the current body). Not allowed with `Op::NewBody`.
    pub target: Option<Id>,
    /// Name for the new feature.
    pub name: Option<String>,
}

/// One section of a loft.
#[derive(Clone, Debug, PartialEq)]
pub struct LoftSection {
    /// The section sketch.
    pub sketch: Id,
    /// Its closed contour; required when the sketch has more than one.
    pub profile: Option<Id>,
}

/// Arguments of `Session::loft`.
#[derive(Clone, Debug, PartialEq)]
pub struct Loft {
    /// At least two sections, in the order the loft passes through them.
    pub sections: Vec<LoftSection>,
    /// Straight faces between sections instead of smooth ones.
    pub ruled: bool,
    /// Add (creates the first body), cut, intersect, or a new body.
    pub op: Op,
    /// Body to modify (default: the current body). Not allowed with `Op::NewBody`.
    pub target: Option<Id>,
    /// A sheet through the sections instead of a solid; only with `Op::NewBody`.
    pub surface: bool,
    /// Name for the new feature.
    pub name: Option<String>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Loft through closed section contours in order, as the app does (`add_loft`). Returns the new body id.
    pub fn loft(&mut self, a: &Loft) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("loft"))
    }

    // PORT-STUB
    /// Sweep closed profile contours along a sketch path or a chain of body edges, as the app does
    /// (`add_sweep_multi_op` / `add_sweep_along`). Returns the new body id.
    pub fn sweep(&mut self, a: &Sweep) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("sweep"))
    }
}
