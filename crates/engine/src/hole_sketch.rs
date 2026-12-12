//! Native hole placement at isolated sketch points and persisted parameter dependencies.

use crate::error::Error;
use crate::error::Result;
use crate::modifiers::HoleKind;
use crate::session::Rebuild;
use crate::session::Session;
use crate::value::Num;
use crate::Id;

/// Sketch placement for the native Hole feature.
#[derive(Clone, Debug, PartialEq)]
pub struct HoleSketch {
    /// Current stock body, defaulting to the active part.
    pub body: Option<Id>,
    /// Marker sketch in the same part as the stock.
    pub sketch: Id,
    /// Explicit complete isolated-point set; the pin cannot filter a subset.
    pub points: Option<Vec<Id>>,
    /// Reverse the drill direction (default cuts against sketch normal).
    pub flip: bool,
    /// Bore diameter in mm.
    pub diameter: Num,
    /// Depth from the marker plane; absent means fixed 10000 mm with directed-span guard.
    pub depth: Option<Num>,
    /// Plain, counterbore or countersink.
    pub kind: HoleKind,
    /// Recess diameter in mm.
    pub dia2: Option<Num>,
    /// Recess depth in mm.
    pub depth2: Option<Num>,
    /// Optional native feature name.
    pub name: Option<String>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Drill every isolated marker with the app's native sketch-hole recipe.
    pub fn hole_by_sketch(&mut self, a: &HoleSketch) -> Result<(Id, Rebuild)> {
        Err(Error::NotPorted("hole_by_sketch"))
    }
}
