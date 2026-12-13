//! STL, OBJ, PLY, glTF/GLB, 3MF and AMF pieces brought in through the app's import door (`import_files.rs`): every piece
//! lands as a part with its mesh piece node; the original file and the side files its reader read are embedded.
//! The app's reader reads the file once more beforehand, with the server's caps and a guard on side files, so nothing
//! the caps refuse reaches the document.

use crate::error::Error;
use crate::error::Result;
use crate::import_files::GuardedSide;
use crate::session::{words, Rebuild, Session};
use crate::Id;
use qymcad_io::{ByteLimit, CountWhat, FileRefusal, FormatId, KeptSide, PieceLimit, ReadLimits, TriangleLimit};
use qymcad_phrase::Said;
use serde::Serialize;
use std::path::Path;

pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_ZIP_UNCOMPRESSED: u64 = 64 * 1024 * 1024;
pub const MAX_TRIANGLES: usize = 200_000;
/// The most "pieces" the app's reader may count in a mesh (R11-9, S3-5), as it counts them (`qymcad-io/src/mesh`):
/// AMF one per constellation it walks (the top one included) and one per instance, an object when no constellation
/// stands at the top none; 3MF one per build item, one per object it bakes and again per component baked under it, and one per
/// part it names (a plain build item counts twice, a named leaf component once as a part and once baked); glTF one per node visit. The reader lays down the vertices of each placement before
/// anything else counts them (upstream #422), so this bounds the placements, not the memory: one large object placed
/// many times is still read whole each time. 20 000 lets 10 000 objects be placed in every format (a printer plate
/// holds a few thousand at most); QymCAD's own default (1 000 000) is meant for whole assemblies.
pub const MAX_PIECES: u64 = 20_000;
/// The most entries the zip of a 3MF or zipped AMF may declare or hold, as for a document
/// ([`crate::files::MAX_DOCUMENT_ENTRIES`]): a mesh needs a handful.
pub const MAX_MESH_ZIP_ENTRIES: usize = crate::files::MAX_DOCUMENT_ENTRIES;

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

/// The limits the app's mesh reader runs under for an import.
fn read_limits() -> ReadLimits {
    ReadLimits {
        pieces: PieceLimit { most: MAX_PIECES },
        triangles: TriangleLimit { most: MAX_TRIANGLES as u64 },
        entry: ByteLimit { most: MAX_ZIP_UNCOMPRESSED },
        ..ReadLimits::STANDARD
    }
}

/// A refusal of the app's reader in the 0.1.1 words where the server's caps refused it.
fn read_refusal(format: MeshFormat, refusal: &FileRefusal) -> Error {
    match refusal {
        FileRefusal::TooMany { what: CountWhat::Triangles, limit } => {
            Error::Invalid(format!("mesh triangle limit is {limit}, measured more than {limit}"))
        }
        FileRefusal::TooMany { what: CountWhat::Pieces, limit } => Error::Invalid(format!(
            "mesh placement limit is {limit}: the {} places its objects more than the app's reader counts in {limit} (AMF: \
             one per constellation and per instance; 3MF: one per build item, per object or component baked and per named \
             part, so two per plain build item; glTF: one per node visit); nothing was imported, the document is unchanged",
            format.name()
        )),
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
        // S4-3: the app's 3MF and zipped AMF readers open the zip directory through the zip library, which reserves room
        // for the entries it declares before any limit of the reader holds; the same count as `doc_open`'s first.
        if matches!(detected, MeshFormat::ThreeMf | MeshFormat::Amf) {
            if let Err(why) = crate::files::zip_directory_within(&bytes, MAX_MESH_ZIP_ENTRIES, "a mesh archive") {
                return Err(Error::Invalid(format!(
                    "the {} {why}; nothing was imported, the document is unchanged",
                    detected.name().to_ascii_uppercase()
                )));
            }
        }
        let folder = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        // Only what the format reads beside it: an OBJ's material libraries, a glTF's buffers (D2-8).
        let (kinds, needed): (&[&str], bool) = match detected {
            MeshFormat::Obj => (&["mtl"], false),
            MeshFormat::Gltf | MeshFormat::Glb => (&["bin"], true),
            MeshFormat::Stl | MeshFormat::Ply | MeshFormat::ThreeMf | MeshFormat::Amf => (&[], true),
        };
        let guard = GuardedSide::new(folder, MAX_BYTES - bytes.len() as u64, kinds, needed);
        let kept = KeptSide::new(&guard);
        let read = qymcad_io::read_mesh(&bytes, detected.native(), &read_limits(), &kept);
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

#[cfg(test)]
mod piece_tests {
    use super::*;

    const TRIANGLE: &str = "<vertices><vertex><coordinates><x>0</x><y>0</y><z>0</z></coordinates></vertex>\
        <vertex><coordinates><x>1</x><y>0</y><z>0</z></coordinates></vertex>\
        <vertex><coordinates><x>0</x><y>1</y><z>0</z></coordinates></vertex></vertices>";

    /// What the reader counts under [`read_limits`], or its refusal in the server's words.
    fn read(format: MeshFormat, bytes: &[u8]) -> std::result::Result<usize, String> {
        let guard = GuardedSide::new(Path::new("."), MAX_BYTES, &[], true);
        let kept = KeptSide::new(&guard);
        qymcad_io::read_mesh(bytes, format.native(), &read_limits(), &kept)
            .map(|tree| tree.numbered_pieces().len())
            .map_err(|refusal| read_refusal(format, &refusal).to_string())
    }

    fn amf(instances: usize) -> String {
        let mut text = format!(
            "<amf unit=\"millimeter\"><object id=\"1\"><mesh>{TRIANGLE}<volume><triangle><v1>0</v1><v2>1</v2><v3>2</v3>\
             </triangle></volume></mesh></object><constellation id=\"2\">"
        );
        for k in 0..instances {
            text += &format!("<instance objectid=\"1\"><deltax>{k}</deltax></instance>");
        }
        text + "</constellation></amf>"
    }

    fn three_mf(items: usize) -> Vec<u8> {
        let mut model = String::from(
            "<model unit=\"millimeter\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\"><resources>\
             <object id=\"1\" type=\"model\"><mesh><vertices><vertex x=\"0\" y=\"0\" z=\"0\"/><vertex x=\"1\" y=\"0\" z=\"0\"/>\
             <vertex x=\"0\" y=\"1\" z=\"0\"/></vertices><triangles><triangle v1=\"0\" v2=\"1\" v3=\"2\"/></triangles></mesh>\
             </object></resources><build>",
        );
        for k in 0..items {
            model += &format!("<item objectid=\"1\" transform=\"1 0 0 0 1 0 0 0 1 {k} 0 0\"/>");
        }
        model += "</build></model>";
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        out.start_file("3D/3dmodel.model", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut out, model.as_bytes()).unwrap();
        out.finish().unwrap().into_inner()
    }

    /// S3-5: the reader counts an AMF constellation and each of its instances, so 19 999 instances (20 000 counted)
    /// come in and 20 000 do not; a plain 3MF build item counts twice, so 10 000 items come in and 10 001 do not.
    #[test]
    fn the_placement_limit_counts_as_the_reader_does() {
        assert_eq!(read(MeshFormat::Amf, amf(19_999).as_bytes()), Ok(19_999));
        let refused = read(MeshFormat::Amf, amf(20_000).as_bytes()).unwrap_err();
        assert!(refused.contains("mesh placement limit is 20000"), "{refused}");
        assert_eq!(read(MeshFormat::ThreeMf, &three_mf(10_000)), Ok(10_000));
        let refused = read(MeshFormat::ThreeMf, &three_mf(10_001)).unwrap_err();
        assert!(refused.contains("mesh placement limit is 20000"), "{refused}");
    }
}
