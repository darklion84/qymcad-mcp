//! STL, OBJ, PLY, glTF/GLB, 3MF and AMF pieces brought in through the app's import door (`import_files.rs`): every piece
//! lands as a part with its mesh piece node; the original file and the side files its reader read are embedded.
//! The app's reader reads the file once more beforehand, with the server's caps and a guard on side files, so nothing
//! the caps refuse reaches the document.

use crate::error::Error;
use crate::error::Result;
use crate::import_files::GuardedSide;
use crate::session::{words, Rebuild, Session};
use crate::Id;
use qymcad_io::{ByteLimit, CountWhat, FileRefusal, FormatId, KeptSide, ReadLimits, TriangleLimit};
use qymcad_phrase::Said;
use serde::Serialize;
use std::path::Path;

pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_ZIP_UNCOMPRESSED: u64 = 64 * 1024 * 1024;
pub const MAX_TRIANGLES: usize = 200_000;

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

impl MeshFormat {
    fn name(self) -> &'static str {
        match self {
            Self::Stl => "stl",
            Self::Obj => "obj",
            Self::Ply => "ply",
            Self::Gltf => "gltf",
            Self::Glb => "glb",
            Self::ThreeMf => "3mf",
            Self::Amf => "amf",
        }
    }

    /// The app's format: glTF and GLB are one row of its table.
    fn native(self) -> FormatId {
        match self {
            Self::Stl => FormatId::Stl,
            Self::Obj => FormatId::Obj,
            Self::Ply => FormatId::Ply,
            Self::Gltf | Self::Glb => FormatId::Glb,
            Self::ThreeMf => FormatId::ThreeMf,
            Self::Amf => FormatId::Amf,
        }
    }

    /// A format whose file states its unit: its numbers come in as millimetres already.
    fn embedded_unit(self) -> bool {
        matches!(self, Self::Gltf | Self::Glb | Self::ThreeMf | Self::Amf)
    }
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

impl MeshUnit {
    fn factor(self) -> f64 {
        match self {
            Self::Mm => 1.0,
            Self::Cm => 10.0,
            Self::M => 1000.0,
            Self::In => 25.4,
            Self::Ft => 304.8,
        }
    }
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
    /// The side files read and embedded in the document with the mesh (material libraries, buffers), by the names the
    /// mesh gives them (D2-8).
    pub side_files: Vec<String>,
    pub warnings: Vec<crate::session::NodeIssue>,
    pub rebuild: Rebuild,
}

fn extension(path: &Path) -> Result<MeshFormat> {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("stl") => Ok(MeshFormat::Stl),
        Some("obj") => Ok(MeshFormat::Obj),
        Some("ply") => Ok(MeshFormat::Ply),
        Some("gltf") => Ok(MeshFormat::Gltf),
        Some("glb") => Ok(MeshFormat::Glb),
        Some("3mf") => Ok(MeshFormat::ThreeMf),
        Some("amf") => Ok(MeshFormat::Amf),
        _ => Err(Error::Invalid("mesh import path must end in .stl, .obj, .ply, .gltf, .glb, .3mf or .amf".into())),
    }
}

/// A refusal of the app's reader in the 0.1.1 words where the server's caps refused it.
fn read_refusal(format: MeshFormat, refusal: &FileRefusal) -> Error {
    match refusal {
        FileRefusal::TooMany { what: CountWhat::Triangles, limit } => {
            Error::Invalid(format!("mesh triangle limit is {limit}, measured more than {limit}"))
        }
        FileRefusal::TooMany { what: CountWhat::Bytes, limit } => {
            Error::Invalid(format!("{} uncompressed limit is {limit}, inflated more than {limit}", format.name()))
        }
        other => Error::Invalid(format!("cannot read {} mesh: {}", format.name(), words().say(&other.phrase()))),
    }
}

impl Session {
    pub fn import_mesh(
        &mut self,
        path: &Path,
        format: Option<&str>,
        unit: Option<&str>,
        scale: f64,
        name: Option<&str>,
    ) -> Result<MeshImportResult> {
        let detected = extension(path)?;
        if let Some(requested) = format.map(str::to_ascii_lowercase).filter(|requested| requested != "auto") {
            if requested != detected.name() {
                return Err(Error::Invalid(format!("mesh format `{requested}` does not agree with .{} extension", detected.name())));
            }
        }
        if !(scale.is_finite() && scale > 0.0) {
            return Err(Error::Invalid(format!("scale must be finite and positive, got {scale}")));
        }
        let embedded = detected.embedded_unit();
        let chosen_unit = match unit.unwrap_or("mm") {
            "mm" => MeshUnit::Mm,
            "cm" => MeshUnit::Cm,
            "m" => MeshUnit::M,
            "in" => MeshUnit::In,
            "ft" => MeshUnit::Ft,
            other => return Err(Error::Invalid(format!("unknown mesh unit `{other}`"))),
        };
        if embedded && unit.is_some() {
            return Err(Error::Invalid(format!("explicit unit for {} is refused; the file declares its own unit", detected.name())));
        }
        let bytes = crate::import_files::read_checked(path, "mesh input", MAX_BYTES)?;
        let folder = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        // Only what the format reads beside it: an OBJ's material libraries, a glTF's buffers (D2-8).
        let (kinds, needed): (&[&str], bool) = match detected {
            MeshFormat::Obj => (&["mtl"], false),
            MeshFormat::Gltf | MeshFormat::Glb => (&["bin"], true),
            MeshFormat::Stl | MeshFormat::Ply | MeshFormat::ThreeMf | MeshFormat::Amf => (&[], true),
        };
        let guard = GuardedSide::new(folder, MAX_BYTES - bytes.len() as u64, kinds, needed);
        let kept = KeptSide::new(&guard);
        let limits = ReadLimits {
            triangles: TriangleLimit { most: MAX_TRIANGLES as u64 },
            entry: ByteLimit { most: MAX_ZIP_UNCOMPRESSED },
            ..ReadLimits::STANDARD
        };
        let read = qymcad_io::read_mesh(&bytes, detected.native(), &limits, &kept);
        if let Some(refused) = guard.refused() {
            return Err(refused);
        }
        let tree = read.map_err(|refusal| read_refusal(detected, &refusal))?;
        if tree.numbered_pieces().is_empty() {
            return Err(Error::Invalid("mesh contains no pieces".into()));
        }
        // D2-7: QymCAD 0.2's 3MF reader counts the triangles of every placement but not the vertices it lays down first,
        // so nested components multiply the vertices of one object past any triangle limit. Three corners a triangle
        // bound every honest mesh; past them the read is refused before the app reads the file a second time to build it.
        let (vertices, triangles) = tree
            .numbered_pieces()
            .iter()
            .fold((0usize, 0usize), |(v, t), p| (v + p.piece.mesh.vertices().len(), t + p.piece.mesh.triangles().len()));
        // U5 F1: the triangle cap of the reader is spent once per object of an AMF, however often a constellation places
        // it; the pieces read are held to the cap together, in every format.
        if triangles > MAX_TRIANGLES {
            return Err(Error::Invalid(format!(
                "mesh triangle limit is {MAX_TRIANGLES}, measured {triangles} over all placed pieces; nothing was imported, \
                 the document is unchanged"
            )));
        }
        if vertices > 3 * MAX_TRIANGLES {
            return Err(Error::Invalid(format!(
                "mesh input reads as {triangles} triangles over {vertices} vertices, more than three a triangle: its placements \
                 copy vertices no triangle uses (QymCAD 0.2 counts the triangles of a 3MF placed by nested components, not \
                 its vertices); nothing was imported, the document is unchanged; export the mesh with its instances \
                 flattened and its unused vertices removed"
            )));
        }
        let side = kept.into_read();
        let skipped = guard.skipped();
        let side_files: Vec<String> = side.iter().map(|file| file.name.clone()).collect();
        let name = Self::given_name(name)?;
        let unit = if embedded { MeshUnit::Mm } else { chosen_unit };
        let factor = unit.factor() * scale;
        let (stage, staged) = crate::import_files::stage(self, path, &bytes, &side)?;
        let arguments = serde_json::json!({"path": path, "format": format, "unit": unit, "scale": scale, "name": name});
        let result = self.edit_group("import_mesh", arguments, |s| {
            let landed = s.land_model(path, &staged, factor);
            s.drop_pending();
            let (made, warned) = landed?;
            let landed = s.name_landing(&made, name)?;
            s.refresh_volumes();
            let rebuild = s.current_rebuild();
            let read = s.native.read();
            let mut pieces = Vec::new();
            for node in &landed.nodes {
                let key = qymcad_rebuild::BodyKey { node: *node, slot: qymcad_doc::BodySlot { index: 0 } };
                let body = read.derived().body(key).ok_or_else(|| Error::Internal(format!("mesh piece {} built no body", node.raw())))?;
                let report = rebuild
                    .bodies
                    .iter()
                    .find(|body| body.id == node.raw() && body.slot == 0)
                    .ok_or_else(|| Error::Internal(format!("mesh piece {} is not reported", node.raw())))?;
                let mesh = body.built.mesh();
                pieces.push(MeshPieceResult {
                    body: node.raw(),
                    name: report.name.clone(),
                    body_name: report.body_name.clone(),
                    triangles: mesh.triangles().len(),
                    vertices: mesh.vertices().len(),
                    unit,
                    scale,
                    bbox: report.bbox_world,
                });
            }
            Ok(MeshImportResult {
                source: landed.source,
                feature: landed.top,
                pieces,
                unit,
                scale,
                side_files: side_files.clone(),
                warnings: rebuild
                    .warnings
                    .iter()
                    .cloned()
                    .chain(
                        skipped
                            .iter()
                            .map(|name| {
                                let kinds = kinds.iter().map(|k| format!(".{k}")).collect::<Vec<_>>().join(", ");
                                format!(
                                    "the mesh names `{name}` beside it; it was not read nor embedded: a side file of a .{} is a {kinds} file",
                                    detected.name()
                                )
                            })
                            .chain(warned)
                            .map(|message| crate::session::NodeIssue { node: landed.top, name: s.node_name(landed.top), message }),
                    )
                    .collect(),
                rebuild,
            })
        });
        drop(stage);
        result
    }
}
