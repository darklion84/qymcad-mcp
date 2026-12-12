//! `Session`: the open document handle. QymCAD 0.2 port, stage 1a: a stub, every method is tagged as a stub in its source.

use crate::error::Error;
use crate::error::Result;
use crate::Id;
use serde::Serialize;
use std::path::Path;
use std::path::PathBuf;

/// A problem attached to a timeline node after a rebuild.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct NodeIssue {
    pub node: Id,
    pub name: String,
    pub message: String,
}

/// `name (id): message`, the one way a node's problem reads in an error or a warning list.
impl std::fmt::Display for NodeIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({}): {}", self.name, self.node, self.message)
    }
}

/// A body that is a current result of the model (not consumed by a later feature).
/// Serialized through [`BodyWire`]: placement fields appear only in documents with assembly structure.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyInfo {
    pub id: Id,
    pub name: String,
    /// Native Part owning this body's producing feature, when present.
    pub owner_part: Option<Id>,
    /// Body-local to world rigid placement, row-major 3×4.
    pub world_transform: [f64; 12],
    /// Localised native body label, independent of the producing feature's name.
    pub body_name: String,
    /// This body id's own persisted visibility, independent of consumed sources.
    pub visible: bool,
    /// Native resolved lineage colour, including palette fallback.
    pub color_rgb: [u8; 3],
    /// Map membership of the lineage root: manual or palette.
    pub color_source: &'static str,
    /// mm³, serialized as `volume_mm3` at native floating-point precision. A sheet has no volume: 0.
    pub volume: f64,
    /// A sheet (an open surface with faces and no solid), the document's own `Body.sheet` flag.
    pub sheet: bool,
    /// mm², serialized as `area_mm2`: the sum of the body's face areas from the exact reporting mesh (0.005 mm; the same figure whatever the
    /// document's `GeomQuality` and face cache; a mesh body: its triangles).
    pub area: f64,
    /// `[xmin, ymin, zmin, xmax, ymax, zmax]` in mm, from fresh nominal-deflection tessellation
    /// (.005 mm, scaled to 1e-5 of diagonals over 500 mm) plus f32 coordinate rounding; native bounds are a fallback if meshing fails (F-066).
    /// JSON coordinates use four decimals, rounded half away from zero, with negative zero normalized.
    pub bbox: [f64; 6],
    /// Frame of legacy `bbox`: B-reps remain part-local; mesh bodies remain world-space.
    pub bbox_frame: &'static str,
    /// Bounds in the owning Part's local frame, mm.
    pub bbox_local: [f64; 6],
    /// Bounds in world space, mm; rotated B-reps use the transformed local bound corners.
    pub bbox_world: [f64; 6],
    /// Whether the document has assembly structure (several Parts or a non-identity placement). Plain
    /// single-Part documents omit the placement fields so their results keep the pre-assembly shape.
    pub placement_fields: bool,
}

#[derive(Serialize)]
struct BodyWire<'a> {
    id: Id,
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    owner_part: Option<Option<Id>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    world_transform: Option<&'a [f64; 12]>,
    body_name: &'a str,
    visible: bool,
    color_rgb: [u8; 3],
    color_source: &'static str,
    volume_mm3: f64,
    sheet: bool,
    area_mm2: f64,
    #[serde(serialize_with = "serialize_coordinates")]
    bbox: &'a [f64; 6],
    #[serde(skip_serializing_if = "Option::is_none")]
    bbox_frame: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_coordinates")]
    bbox_local: Option<&'a [f64; 6]>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_coordinates")]
    bbox_world: Option<&'a [f64; 6]>,
}

fn serialize_opt_coordinates<S: serde::Serializer>(values: &Option<&[f64; 6]>, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    values.map(|v| v.map(round_coordinate)).serialize(serializer)
}

impl Serialize for BodyInfo {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let extra = self.placement_fields;
        BodyWire {
            id: self.id,
            name: &self.name,
            owner_part: extra.then_some(self.owner_part),
            world_transform: extra.then_some(&self.world_transform),
            body_name: &self.body_name,
            visible: self.visible,
            color_rgb: self.color_rgb,
            color_source: self.color_source,
            volume_mm3: self.volume,
            sheet: self.sheet,
            area_mm2: self.area,
            bbox: &self.bbox,
            bbox_frame: extra.then_some(self.bbox_frame),
            bbox_local: extra.then_some(&self.bbox_local),
            bbox_world: extra.then_some(&self.bbox_world),
        }
        .serialize(serializer)
    }
}

/// Four-decimal presentation only; internal model values retain full precision.
fn round_coordinate(value: f64) -> f64 {
    let scaled = value * 10_000.0;
    let rounded = if scaled.is_finite() { scaled.round() / 10_000.0 } else { value };
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

pub(crate) fn serialize_coordinates<const N: usize, S: serde::Serializer>(
    values: &[f64; N],
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    values.map(round_coordinate).serialize(serializer)
}

pub(crate) fn serialize_coordinate<S: serde::Serializer>(value: &f64, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    round_coordinate(*value).serialize(serializer)
}

/// What a rebuild produced.
#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct Rebuild {
    pub errors: Vec<NodeIssue>,
    pub warnings: Vec<NodeIssue>,
    /// Information about this call's resolved selection; not a persistent document warning.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    pub bodies: Vec<BodyInfo>,
    /// Native assembly state and separate joint diagnostics.
    /// Null (and omitted) for documents without joints, mates or relations.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub assembly: serde_json::Value,
}

/// One open document. Stage 1a of the QymCAD 0.2 port: it holds nothing, every method is a stub.
#[derive(Debug, Default)]
pub struct Session {}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// Current bodies and regeneration diagnostics, including live topology naming warnings, without
    /// another rebuild. The current thread must not hold the native kernel gate (metrics acquire it).
    pub fn current_rebuild(&self) -> Rebuild {
        Rebuild::default()
    }

    // PORT-STUB
    /// While set, [`Self::result_bodies`] skips the exact reporting tessellation: `bbox` is zero and `area` the cached
    /// display mesh's, everything else as usual. For `batch`, which discards its steps' body reports (review item E2.5:
    /// a quarter of a 50-step batch on an 8-body assembly); no decision may read those fields while it is set.
    pub fn defer_body_metrics(&mut self, deferred: bool) {}

    // PORT-STUB
    /// Several Parts, or any non-identity placement: body results then report owner and frames.
    pub fn has_assembly_structure(&self) -> bool {
        false
    }

    // PORT-STUB
    /// A new document with one empty part, ready to model in.
    pub fn new_part() -> Session {
        Session::default()
    }

    // PORT-STUB
    /// Localized timeline node name for creation results and diagnostics.
    pub fn node_name(&self, id: Id) -> String {
        String::new()
    }

    // PORT-STUB
    /// Open a `.qcad`, restoring live bodies from the file as the app does (FINDINGS F-007), and rebuilding
    /// whatever has no stored geometry. Imports without stored B-reps are restored from embedded originals
    /// first; unavailable originals produce persistent warnings while retaining the document data.
    /// Precondition: the current thread must not hold `qymcad_kernel::kernel_gate()` (F-069).
    pub fn open(path: &Path) -> Result<(Session, Rebuild)> {
        Err(Error::NotPorted("open"))
    }

    // PORT-STUB
    pub fn path(&self) -> Option<&Path> {
        None
    }

    // PORT-STUB
    /// Resolve a timeline/sketch id or name, or any output-body id/native/imported-part name. Current body aliases take precedence
    /// over inherited historical body names; different live objects sharing an alias require an explicit id.
    pub fn resolve(&self, r: &str) -> Result<Id> {
        Err(Error::NotPorted("resolve"))
    }

    // PORT-STUB
    /// Bodies that are current results: built, and not consumed by a later feature.
    /// Precondition: the current thread must not hold `qymcad_kernel::kernel_gate()`;
    /// bbox reporting acquires that non-reentrant mutex.
    pub fn result_bodies(&self) -> Vec<BodyInfo> {
        Vec::new()
    }

    // PORT-STUB
    /// Save with explicit permission to reuse the associated path for a different model.
    /// `allow_empty` independently controls replacing stored bodies with an empty document.
    /// Precondition: the current thread must not hold `qymcad_kernel::kernel_gate()` (F-069).
    pub fn save_with_overwrite(&mut self, path: Option<&Path>, allow_empty: bool, overwrite: bool) -> Result<PathBuf> {
        Err(Error::NotPorted("save_with_overwrite"))
    }
}

/// Narrow replacements for the places where `qymcad-mcp` reached into the QymCAD `Project` through `Session::project()`.
#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    /// The id the next created node will get: an id below it existed before the call. Was `project().next_id`.
    pub fn next_id(&self) -> Id {
        0
    }

    // PORT-STUB
    /// The number of timeline nodes, active or not. Was `project().timeline.len()`.
    pub fn timeline_len(&self) -> usize {
        0
    }

    // PORT-STUB
    /// The serialized B-rep of a body, for tests that compare exact geometry. Was `shape(body).to_brep_bytes()`.
    pub fn brep_bytes(&self, body: Id) -> Option<Vec<u8>> {
        None
    }
}
