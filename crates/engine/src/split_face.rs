//! Split faces: the app's `SplitFace` node, which cuts every face a plane crosses and leaves the body in one piece (ADR 0057).
//! The native result is silently wrong in five ways (F-187..F-190); each is refused at creation and again on every
//! rebuild of the node: a creation, a parameter or dimension edit, an edit upstream, a reorder.

use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::sketch::PlaneRef;
use crate::value::Num;
use crate::Id;
use serde::Serialize;

/// Arguments of one Split faces action.
#[derive(Clone, Debug)]
pub struct SplitFaceOptions {
    /// Body to cut; defaults to the current body of the active Part.
    pub body: Option<Id>,
    /// Base plane, datum plane or one planar face.
    pub plane: PlaneRef,
    /// Signed offset, mm, along the plane's normal: XY +Z, XZ +Y, YZ +X; a datum or a face along its own normal.
    pub offset: Num,
    /// Timeline feature name.
    pub name: Option<String>,
}

/// How many faces the body had before and has after.
#[derive(Debug, Serialize)]
pub struct FaceCounts {
    pub before: usize,
    pub after: usize,
}

/// The Split faces node and what it did to the faces.
#[derive(Debug, Serialize)]
pub struct SplitFaceResult {
    /// Timeline feature id, which is also the id of the body it makes.
    pub feature: Id,
    /// The body after the split (the same id as `feature`).
    pub body: Id,
    /// Feature name.
    pub name: String,
    /// Evaluated signed plane offset, mm.
    pub offset: f64,
    /// Face counts of the source body and of the result.
    pub faces: FaceCounts,
    /// Ids of the faces the result has and the source did not: the new pieces, in ascending order.
    pub added_faces: Vec<u32>,
    /// Current document bodies and rebuild diagnostics.
    pub rebuild: Rebuild,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Add Split faces as the app's one action: the node, the plane reference, the offset formula and the name; refused with the
    /// document unchanged when the plane divides nothing, the result is not a clean split, or a general precondition fails.
    /// Precondition: the caller must not hold the kernel gate (`ask::splits_faces` acquires it).
    pub fn split_face(&mut self, options: &SplitFaceOptions) -> Result<SplitFaceResult> {
        Err(Error::NotPorted("split_face"))
    }
}
