use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::Id;
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Debug, Serialize)]
pub struct ImportedBody {
    pub body: Id,
    pub name: String,
    /// Localised native body label, independent of the imported component label.
    pub body_name: String,
    pub solid: u32,
    pub scale: f64,
    #[serde(rename = "volume_mm3")]
    pub volume: f64,
    #[serde(serialize_with = "crate::session::serialize_coordinates")]
    pub bbox: [f64; 6],
}

#[derive(Clone, Debug, Serialize)]
pub struct ImportResult {
    pub source: Id,
    pub feature: Id,
    pub bodies: Vec<ImportedBody>,
    pub warnings: Vec<crate::session::NodeIssue>,
    pub rebuild: Rebuild,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    pub fn import(&mut self, path: &Path, scale: f64, solids: Option<&[u32]>, name: Option<&str>) -> Result<ImportResult> {
        Err(Error::NotPorted("import"))
    }
}
