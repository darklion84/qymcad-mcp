use crate::error::Error;
use crate::error::Result;
use crate::session::Rebuild;
use crate::session::Session;
use crate::Id;
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MeshFormat {
    Stl,
    Obj,
    Ply,
    Gltf,
    Glb,
    ThreeMf,
    Amf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MeshUnit {
    Mm,
    Cm,
    M,
    In,
    Ft,
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshPieceResult {
    pub body: Id,
    pub name: String,
    /// Localised native body label, independent of the imported component label.
    pub body_name: String,
    pub triangles: usize,
    pub vertices: usize,
    pub unit: MeshUnit,
    pub scale: f64,
    #[serde(serialize_with = "crate::session::serialize_coordinates")]
    pub bbox: [f64; 6],
}

#[derive(Clone, Debug, Serialize)]
pub struct MeshImportResult {
    pub source: Id,
    pub feature: Id,
    pub pieces: Vec<MeshPieceResult>,
    pub unit: MeshUnit,
    pub scale: f64,
    pub warnings: Vec<crate::session::NodeIssue>,
    pub rebuild: Rebuild,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    pub fn import_mesh(
        &mut self,
        path: &Path,
        format: Option<&str>,
        unit: Option<&str>,
        scale: f64,
        name: Option<&str>,
    ) -> Result<MeshImportResult> {
        Err(Error::NotPorted("import_mesh"))
    }
}
