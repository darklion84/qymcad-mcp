//! Export of result bodies to exchange files: STEP (exact B-rep) and meshes (STL, 3MF, GLB, OBJ).
//!
//! Mirrors QymCAD.app's File > Export (`crates/qymcad/src/gui/io_jobs.rs` `write_exact_to` / `write_mesh_to`):
//! every body goes out with its world transform (`body_world_transform`); meshes are re-tessellated from the live
//! B-rep at the chosen deflection. Native tree writers carry body (manual or palette) and imported face/triangle
//! colours in STEP/3MF/GLB, using a flat node per selected body. STL/OBJ remain colourless. Meshes are welded and
//! placed in world coordinates once; their nodes have identity placement. STEP places independent named Shape
//! copies in world coordinates too: both STEP and 3MF ignore root-node placement. Hidden current bodies remain
//! included unless `visible_only` is true.
//! See FINDINGS F-020/F-133 and ADR 0045.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::Id;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use std::path::Path;

/// An export file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    /// STEP AP214, exact B-rep, millimetres (`.step`, `.stp`).
    Step,
    /// Binary STL, millimetres (`.stl`).
    Stl,
    /// 3MF package, millimetres, one object per body (`.3mf`).
    #[serde(rename = "3mf")]
    ThreeMf,
    /// Binary glTF, metres, +Y up (`.glb`).
    Glb,
    /// Wavefront OBJ, millimetres (`.obj`).
    Obj,
}

impl ExportFormat {
    /// File extensions a path for this format may have (lowercase, without the dot).
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            ExportFormat::Step => &["step", "stp"],
            ExportFormat::Stl => &["stl"],
            ExportFormat::ThreeMf => &["3mf"],
            ExportFormat::Glb => &["glb"],
            ExportFormat::Obj => &["obj"],
        }
    }

    pub fn is_mesh(self) -> bool {
        self != ExportFormat::Step
    }
}

/// Mesh detail: the chordal deflection used to tessellate curved faces. The presets of QymCAD.app's mesh export
/// dialog (`crates/qymcad/src/gui/panels_windows.rs` `mesh_quality_dialog`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// 0.2 mm
    Draft,
    /// 0.05 mm (default)
    #[default]
    Standard,
    /// 0.02 mm
    High,
    /// 0.005 mm
    Max,
}

impl Quality {
    /// The deflection in mm.
    pub fn deflection(self) -> f64 {
        match self {
            Quality::Draft => 0.2,
            Quality::Standard => 0.05,
            Quality::High => 0.02,
            Quality::Max => 0.005,
        }
    }
}

/// What an export wrote.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ExportReport {
    pub format: ExportFormat,
    pub path: String,
    /// The bodies written, in file order.
    pub bodies: Vec<ExportedBody>,
    /// Whether this format carries colours (STEP/3MF/GLB).
    pub colors: bool,
    /// Hidden current bodies omitted by the opt-in visibility filter.
    pub skipped_hidden: Vec<Id>,
    /// Mesh formats: the deflection used, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deflection_mm: Option<f64>,
    /// Mesh formats: triangles written in total.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub triangles: Option<usize>,
    /// Size of the written file.
    pub bytes: u64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ExportedBody {
    pub id: Id,
    pub name: String,
    /// Localised native body label, independent of the existing display name.
    pub body_name: String,
    /// Native body sRGB bytes; imported face/triangle colours may override these.
    pub color_rgb: [u8; 3],
    pub color_source: &'static str,
    /// A sheet: an open surface, written like any other body but with no volume and not printable as it stands.
    pub sheet: bool,
    /// The body's surface area, mm² (the sum of the face areas of the exact reporting mesh, as `doc_info`).
    pub area_mm2: f64,
    /// Mesh formats: volume of the written mesh (sum of tetrahedra, absolute), mm³. Compare with the B-rep volume to see
    /// the tessellation error. Omitted for a sheet: the tetrahedron sum of an open mesh means nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mesh_volume_mm3: Option<f64>,
    /// Only on a sheet: what that means for the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<&'static str>,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Export with opt-in visibility filtering. Explicitly selected hidden bodies are refused before staging.
    /// Precondition: the current thread must not hold the kernel gate (F-069/F-073).
    pub fn export_visible(
        &self,
        format: ExportFormat,
        path: &Path,
        quality: Quality,
        bodies: Option<&[Id]>,
        visible_only: bool,
    ) -> Result<ExportReport> {
        Err(Error::NotPorted("export_visible"))
    }
}
