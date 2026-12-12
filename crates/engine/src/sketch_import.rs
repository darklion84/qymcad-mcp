use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::sketch::ContourInfo;
use crate::sketch::PlaneRef;
use crate::value::Num;
use crate::Id;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum SketchImportFormat {
    Dxf,
    Svg,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SketchImportResult {
    pub sketch: Id,
    pub name: String,
    pub format: SketchImportFormat,
    pub entities: BTreeMap<String, usize>,
    pub contours: Vec<ContourInfo>,
    pub skipped: Vec<(String, usize)>,
    pub invalid: Vec<(String, usize)>,
    pub redrawn: Vec<(String, usize)>,
    pub scale: f64,
    pub unit_note: String,
    pub rebuild: Rebuild,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    pub fn sketch_import(
        &mut self,
        path: &Path,
        format: Option<SketchImportFormat>,
        plane: &PlaneRef,
        name: Option<&str>,
        scale: &Num,
    ) -> Result<SketchImportResult> {
        Err(Error::NotPorted("sketch_import"))
    }
}
