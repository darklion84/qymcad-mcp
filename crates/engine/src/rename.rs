//! Independent native feature, sketch, body, Part and joint label edits.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::Id;
use serde::Serialize;

#[derive(Clone, Copy, Debug)]
pub enum RenameTarget {
    Feature(Id),
    Sketch(Id),
    Body(Id),
    Part(Id),
    Joint(Id),
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RenamedTarget {
    pub kind: &'static str,
    pub id: Id,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RenameResult {
    pub target: RenamedTarget,
    pub previous_name: String,
    pub name: String,
    pub display_name: String,
    pub changed: bool,
    pub duplicates: Vec<Id>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Rename one native label store, without rebuilding geometry.
    pub fn rename(&mut self, target: RenameTarget, raw_name: &str) -> Result<RenameResult> {
        Err(Error::NotPorted("rename"))
    }
}
