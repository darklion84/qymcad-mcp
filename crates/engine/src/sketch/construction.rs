//! `sketch_edit` op construction: the app's toggle of sketch curves between ordinary and construction geometry.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::EditedSketch;
use crate::Id;
use serde::Serialize;

/// A curve and whether it is construction geometry after the edit.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConstructionState {
    pub id: Id,
    pub construction: bool,
}

/// What a construction edit did: the usual sketch-edit report and the final state of each named curve.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConstructionEdit {
    pub edit: EditedSketch,
    pub entities: Vec<ConstructionState>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// The app's `toggle_construction` (button, X key): one state for the whole set, construction while any
    /// member is ordinary, ordinary once all are construction. `to` states the state the caller wants; when the
    /// app's rule would give the other state the call is refused unchanged, so a repeated call cannot invert.
    pub fn sketch_construction(&mut self, sketch: Id, entities: &[Id], to: bool) -> Result<ConstructionEdit> {
        Err(Error::NotPorted("sketch_construction"))
    }
}
