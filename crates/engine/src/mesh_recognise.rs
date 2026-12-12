use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::value::Num;
use crate::Id;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MeshRecogniseMode {
    Exact,
    Polyhedron,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshRecogniseResult {
    pub feature: Id,
    pub body: Id,
    pub name: String,
    pub mode: MeshRecogniseMode,
    pub source_mesh_body: Id,
    pub tolerance: f64,
    pub sharp: Option<f64>,
    pub simplify: f64,
    pub tolerance_formula: String,
    pub sharp_formula: Option<String>,
    pub simplify_formula: String,
    pub faces: u32,
    pub solids: u32,
    pub shells: u32,
    pub volume: f64,
    #[serde(serialize_with = "crate::session::serialize_coordinates")]
    pub bbox: [f64; 6],
    pub warnings: Vec<crate::session::NodeIssue>,
    pub rebuild: Rebuild,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    pub fn recognise_mesh(
        &mut self,
        body: Option<Id>,
        mode: MeshRecogniseMode,
        tolerance: &Num,
        sharp: &Num,
        simplify: &Num,
        name: Option<&str>,
    ) -> Result<(MeshRecogniseResult, Rebuild)> {
        Err(Error::NotPorted("recognise_mesh"))
    }
}
