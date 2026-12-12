//! Fixed-count native body splitting and native output-body names.

use crate::error::Error;
use crate::error::Result;
use crate::session::BodyInfo;
use crate::session::Rebuild;
use crate::session::Session;
use crate::sketch::PlaneRef;
use crate::value::Num;
use crate::Id;
use serde::Serialize;

/// Arguments for a fixed-count split of one current body.
#[derive(Clone, Debug)]
pub struct SplitOptions {
    /// Stock body; defaults to the current tip. Use an explicit body after splitting.
    pub body: Option<Id>,
    /// Base plane, datum plane or planar body face.
    pub plane: PlaneRef,
    /// Signed offset, mm: XY +Z, XZ +Y, YZ +X; datum/face along its own normal.
    pub offset: Num,
    /// Timeline feature name.
    pub name: Option<String>,
    /// One distinct native body name per measured piece; defaults to feature name plus the next unused positive numbers.
    pub piece_names: Option<Vec<String>>,
}

/// Split feature, its independently addressable pieces and rebuild diagnostics.
#[derive(Debug, Serialize)]
pub struct SplitResult {
    /// First output body; also the feature id for existing creation/history clients.
    pub body: Id,
    /// Timeline feature id.
    pub feature: Id,
    /// Feature name.
    pub name: String,
    /// Output bodies in the native plane-normal ordering.
    pub pieces: Vec<BodyInfo>,
    /// Evaluated signed plane offset, mm.
    pub offset: f64,
    /// Current document bodies and rebuild diagnostics.
    pub rebuild: Rebuild,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Split a current body by a plane, fixing the measured output count and native piece ids at creation.
    /// Later count-changing edits fail through the normal atomic rebuild path; recreate the split to change count.
    /// Precondition: the caller must not hold the kernel gate (`ask::split_pieces` acquires it).
    pub fn split(&mut self, options: &SplitOptions) -> Result<SplitResult> {
        Err(Error::NotPorted("split"))
    }
}
