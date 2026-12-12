//! Checked native feature menu reorder.

use crate::error::Error;
use crate::error::Result;
use crate::history::LostBodyMetadata;
use crate::history::RollbackInfo;
use crate::history::SuppressedFeature;
use crate::session::Rebuild;
use crate::session::Session;
use crate::Id;

#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct RewiredFeature {
    pub feature: Id,
    pub before_inputs: Vec<Id>,
    pub after_inputs: Vec<Id>,
}

#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct RehostedSketch {
    pub sketch: Id,
    pub before_body: Id,
    pub after_body: Id,
}

#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct ReorderResult {
    pub feature: SuppressedFeature,
    pub direction: String,
    pub changed: bool,
    pub from_index: usize,
    pub to_index: usize,
    pub order: Vec<Id>,
    pub rewired: Vec<RewiredFeature>,
    pub rehosted_sketches: Vec<RehostedSketch>,
    pub rollback: RollbackInfo,
    pub lost_body_metadata: Vec<LostBodyMetadata>,
    pub rebuild: Rebuild,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Move a body feature across its same-parent GUI neighbour using native history rewriting.
    pub fn feature_reorder(&mut self, feature: Id, direction: &str) -> Result<ReorderResult> {
        Err(Error::NotPorted("feature_reorder"))
    }
}
