//! Export native world-placed bodies through private staging.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::{BodyId, Id};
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
    pub skipped_hidden: Vec<BodyId>,
    /// Mesh formats: the deflection used, mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deflection_mm: Option<f64>,
    /// Mesh formats: triangles written in total.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub triangles: Option<usize>,
    /// Size of the written file.
    pub bytes: u64,
    /// Shown bodies QymCAD did not write into this file, with the reason (STEP holds exact shapes only).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<LeftOutBody>,
}

/// A shown body the export did not write.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct LeftOutBody {
    pub id: BodyId,
    pub name: String,
    pub reason: &'static str,
}

/// What the native writer does with one shown body (`qymcad-session/src/export.rs` `exact_items`, `mesh_items`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    Exact,
    /// Written from its display mesh.
    Mesh(Option<&'static str>),
    LeftOut(&'static str),
}

fn fate(mesh_format: bool, shape: ExportShape) -> Fate {
    const STALE: &str = "its exact shape is not rebuilt yet; the file holds its display mesh";
    match (mesh_format, shape) {
        (_, ExportShape::Exact) => Fate::Exact,
        (true, ExportShape::Mesh) => Fate::Mesh(None),
        (true, ExportShape::Stale) => Fate::Mesh(Some(STALE)),
        (false, ExportShape::Mesh) => Fate::LeftOut("a mesh body has no exact shape; STEP holds exact shapes only"),
        (false, ExportShape::Stale) => {
            Fate::LeftOut("its exact shape is not rebuilt yet; STEP holds exact shapes only (rebuild, or use a mesh format)")
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ExportedBody {
    pub id: BodyId,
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
    /// Only when the file holds this body's display mesh instead of a mesh of its exact shape: why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written_from_display_mesh: Option<&'static str>,
}

use crate::files::{file_error, ordinary_file, publish_staged, Scratch};
use crate::session::words;
use crate::session::NATIVE_UNDO_CAP;
use qymcad_doc::{BodyRef, UndoOutcome, Visibility};
use qymcad_io::FormatId;
use qymcad_kernel_port::{Answer, Question};
use qymcad_math::Length;
use qymcad_ops::VisibilityTarget;
use qymcad_phrase::{Said, Tone};
use qymcad_rebuild::{export_set, BodyKey, ExportShape, ExportTarget};
use qymcad_session::{ExportAsk, FileOutcome, FileRequest, MeshDeflection, MeshDetail, ShownNames};

impl Session {
    pub fn export_visible(
        &mut self,
        format: ExportFormat,
        path: &Path,
        quality: Quality,
        bodies: Option<&[Id]>,
        visible_only: bool,
    ) -> Result<ExportReport> {
        let ids = bodies.map(|ids| ids.iter().copied().map(BodyId::from).collect::<Vec<_>>());
        self.export_bodies(format, path, quality, ids.as_deref(), visible_only)
    }

    pub fn export_bodies(
        &mut self,
        format: ExportFormat,
        path: &Path,
        quality: Quality,
        bodies: Option<&[BodyId]>,
        visible_only: bool,
    ) -> Result<ExportReport> {
        let ext = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
        if !format.extensions().contains(&ext.as_str()) {
            return Err(Error::Invalid(format!("a {format:?} file must end in .{}", format.extensions().join(" or ."))));
        }
        path.to_str().ok_or_else(|| Error::Invalid(format!("path is not UTF-8: {}", path.display())))?;
        ordinary_file(path)?;
        let errors = self.diagnostics().errors;
        if !errors.is_empty() {
            return Err(Error::Rebuild(errors.iter().map(ToString::to_string).collect()));
        }
        let (eligible, skipped_hidden) = {
            let read = self.native.read();
            let set = export_set(&read.doc(), read.derived(), ExportTarget::Everything);
            let eligible: Vec<BodyKey> = set.items.iter().map(|item| item.body).collect();
            let skipped: Vec<_> =
                self.result_bodies().iter().map(|b| b.body_id()).filter(|id| !eligible.iter().any(|k| BodyId::from(*k) == *id)).collect();
            (eligible, skipped)
        };
        let Some(bodies) = bodies else {
            if !visible_only && !skipped_hidden.is_empty() {
                return Err(Error::Invalid("exporting hidden bodies is not available in QymCAD 0.2".into()));
            }
            return self.export_shown(format, path, quality, skipped_hidden);
        };
        let mut listed = Vec::new();
        for id in bodies {
            let key = self.require_current_body(*id)?;
            if !eligible.contains(&key) {
                if !visible_only {
                    return Err(Error::Invalid("exporting hidden bodies is not available in QymCAD 0.2".into()));
                }
                return Err(Error::Invalid(format!("body {} (`{}`) is hidden; show it first", BodyId::from(key), self.body_name(key))));
            }
            listed.push(key);
        }
        // QymCAD 0.2 writes the shown set (`export_set`): the shown bodies left out of the list are hidden for the write
        // by the tree's own visibility request and the step is taken back after it, whatever the write did.
        let others: Vec<BodyKey> = eligible.into_iter().filter(|key| !listed.contains(key)).collect();
        self.with_bodies_hidden(&others, |s| s.export_shown(format, path, quality, skipped_hidden))
    }

    /// Write the shown bodies: QymCAD's export of the whole document, staged and published.
    fn export_shown(&mut self, format: ExportFormat, path: &Path, quality: Quality, skipped_hidden: Vec<BodyId>) -> Result<ExportReport> {
        let final_path = path.to_str().ok_or_else(|| Error::Invalid(format!("path is not UTF-8: {}", path.display())))?;
        let read = self.native.read();
        let target = ExportTarget::Everything;
        let set = export_set(&read.doc(), read.derived(), target);
        let all = self.result_bodies();
        let names = ShownNames::of(&read.doc(), &|name| words().name(name));
        let told = read.board().told();
        let stage = Scratch::in_dir(self.scratch.path())?;
        let staged = stage.path().join(format!("export.{}", format.extensions()[0]));
        let mesh = format.is_mesh();
        let deflection = Length::mm(quality.deflection());
        let detail =
            if mesh { MeshDetail::Deflection(MeshDeflection::new(deflection).expect("positive presets")) } else { MeshDetail::AsShown };
        let native_format = match format {
            ExportFormat::Step => FormatId::Step,
            ExportFormat::Stl => FormatId::Stl,
            ExportFormat::ThreeMf => FormatId::ThreeMf,
            ExportFormat::Glb => FormatId::Glb,
            ExportFormat::Obj => FormatId::Obj,
        };
        match self.native.file(FileRequest::Export(ExportAsk { target, format: native_format, to: staged.clone(), names, detail })) {
            FileOutcome::Started(_) | FileOutcome::Queued => {}
            FileOutcome::Refused(error) => return Err(file_error(path, words().say(&error.phrase()))),
            outcome => return Err(Error::Internal(format!("unexpected QymCAD export outcome: {outcome:?}"))),
        }
        self.settle()?;
        let read = self.native.read();
        let problem = read
            .board()
            .told_since(told)
            .filter(|entry| entry.notice.tone >= Tone::Refusal)
            .map(|entry| words().say(&entry.notice.phrase))
            .last();
        // What the app says it wrote: "exported N bodies" and "M left out" (`landed_export`).
        let count_of = |key: &str| {
            read.board().told_since(told).filter(|entry| entry.notice.phrase.key.text() == key).last().and_then(|entry| {
                entry.notice.phrase.args.iter().find(|arg| arg.name == "count").and_then(|arg| match arg.value {
                    qymcad_phrase::Arg::Count(n) => usize::try_from(n).ok(),
                    _ => None,
                })
            })
        };
        let said = count_of("session-exported").map(|written| (written, count_of("session-export-left-out").unwrap_or(0)));
        let bytes = staged.metadata().map_err(|error| file_error(path, problem.unwrap_or_else(|| error.to_string())))?.len();
        let mut report = ExportReport {
            format,
            path: final_path.into(),
            bodies: Vec::new(),
            colors: matches!(format, ExportFormat::Step | ExportFormat::ThreeMf | ExportFormat::Glb),
            skipped_hidden,
            deflection_mm: mesh.then_some(quality.deflection()),
            triangles: mesh.then_some(0),
            bytes,
            left_out: Vec::new(),
        };
        for item in set.items {
            let body = all
                .iter()
                .find(|row| row.body_id() == BodyId::from(item.body))
                .ok_or_else(|| Error::Internal(format!("exported body {} is not a current body", BodyId::from(item.body))))?;
            let fate = fate(mesh, item.shape);
            if let Fate::LeftOut(reason) = fate {
                report.left_out.push(LeftOutBody { id: body.body_id(), name: body.name.clone(), reason });
                continue;
            }
            let mesh_volume_mm3 = if mesh {
                let key = item.body;
                let tessellation = if item.shape == ExportShape::Exact {
                    let kernel = key.kernel().map_err(|error| Error::Internal(format!("{error:?}")))?;
                    match self.ask_body(key, Question::ExportMesh { body: kernel, deflection })? {
                        Some(Answer::ExportMesh(mesh)) => Some(mesh),
                        _ => return Err(file_error(path, "QymCAD could not read the exported mesh metrics")),
                    }
                } else {
                    None
                };
                let read = self.native.read();
                let built = tessellation.as_ref().or_else(|| read.derived().body(key).map(|body| body.built.as_ref()));
                if let Some(built) = built {
                    let m = built.mesh();
                    report.triangles = report.triangles.map(|n| n + m.triangles().len());
                    (!body.sheet).then(|| m.volume().abs())
                } else {
                    None
                }
            } else {
                None
            };
            report.bodies.push(ExportedBody {
                id: body.body_id(),
                name: body.name.clone(),
                body_name: body.body_name.clone(),
                color_rgb: body.color_rgb,
                color_source: body.color_source,
                sheet: body.sheet,
                area_mm2: body.area,
                mesh_volume_mm3,
                note: body.sheet.then_some("sheet: an open surface (faces, no solid, no volume); written as is, not a printable solid, so there is no mesh_volume_mm3"),
                written_from_display_mesh: match fate {
                    Fate::Mesh(why) => why,
                    Fate::Exact | Fate::LeftOut(_) => None,
                },
            });
        }
        written_as_reported(said, &report).map_err(|why| file_error(path, why))?;
        ordinary_file(path)?;
        publish_staged(&staged, path, None)?;
        Ok(report)
    }
}

impl Session {
    /// Run `action` with `bodies` hidden by one native visibility step, then take that step back and forget it, on
    /// success and on failure alike: the document key, the undo steps and every body's visibility are as before. The
    /// native redo steps are dropped by the step (a server `redo` then answers that the call is no longer reachable;
    /// MCP has no redo).
    fn with_bodies_hidden<T>(&mut self, bodies: &[BodyKey], action: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.settle()?;
        let (key, undo, request) = {
            let read = self.native.read();
            if read.sketch_scope().is_some() || read.names().gesture.is_some() {
                return Err(Error::Internal("cannot hide bodies while a native sketch scope or gesture is open".into()));
            }
            let undo = read.names().undo.len();
            if undo + 1 >= NATIVE_UNDO_CAP as usize {
                return Err(Error::Invalid(
                    "the native undo history is full; save and reopen the document to export a list of bodies".into(),
                ));
            }
            let targets: Vec<_> = bodies.iter().map(|key| VisibilityTarget::Body(BodyRef::from(*key))).collect();
            (read.head().key, undo, qymcad_ops::visibility_request(read.doc(), &targets, Visibility::Hidden))
        };
        let Some(request) = request else { return action(self) };
        let result = self.run(&request).and_then(|_| action(self));
        let restored = (|| {
            while self.native.read().names().undo.len() > undo {
                if !matches!(self.native.take_back(), UndoOutcome::Undone { .. }) {
                    break;
                }
                self.settle()?;
            }
            let read = self.native.read();
            if read.head().key != key || read.names().undo.len() != undo {
                return Err(Error::Internal(
                    "the bodies hidden for the export could not be shown again; save under a new name and reopen the document".into(),
                ));
            }
            self.refresh_volumes();
            Ok(())
        })();
        match (result, restored) {
            (result, Ok(())) => result,
            (Ok(_), Err(rollback)) => Err(rollback),
            (Err(error), Err(rollback)) => Err(Error::rollback_failed(error, &rollback)),
        }
    }
}

/// The file holds what the report lists: the app's own count of the bodies it wrote and of those it left out (a body
/// whose exact shape it could not get is left out by the writer, `Wanted::NoShape`) must match, or nothing is published.
fn written_as_reported(said: Option<(usize, usize)>, report: &ExportReport) -> std::result::Result<(), String> {
    let listed = (report.bodies.len(), report.left_out.len());
    match said {
        Some(said) if said == listed => Ok(()),
        Some((written, left)) => Err(format!(
            "QymCAD wrote {written} bodies and left out {left}, but the export set lists {} written and {} left out; nothing was published",
            listed.0, listed.1
        )),
        None => Err("QymCAD did not say what it wrote; nothing was published".into()),
    }
}

#[cfg(test)]
mod fate_tests {
    use super::{fate, written_as_reported, ExportFormat, ExportReport, ExportShape, Fate, LeftOutBody};

    /// Finding 13: a body the writer skipped (or any other mismatch with the app's count) refuses the export.
    #[test]
    fn the_file_must_hold_what_the_report_lists() {
        let mut report = ExportReport {
            format: ExportFormat::Step,
            path: "x.step".into(),
            bodies: Vec::new(),
            colors: true,
            skipped_hidden: Vec::new(),
            deflection_mm: None,
            triangles: None,
            bytes: 1,
            left_out: vec![LeftOutBody { id: 7.into(), name: "b".into(), reason: "r" }],
        };
        assert!(written_as_reported(Some((0, 1)), &report).is_ok());
        let error = written_as_reported(Some((0, 2)), &report).unwrap_err();
        assert!(error.contains("QymCAD wrote 0 bodies and left out 2, but the export set lists 0 written and 1 left out"), "{error}");
        report.left_out.clear();
        assert!(written_as_reported(None, &report).unwrap_err().contains("did not say what it wrote"));
    }

    #[test]
    fn step_lists_what_it_leaves_out_and_meshes_say_which_mesh_they_wrote() {
        assert_eq!(fate(false, ExportShape::Exact), Fate::Exact);
        assert_eq!(fate(true, ExportShape::Exact), Fate::Exact);
        assert_eq!(fate(true, ExportShape::Mesh), Fate::Mesh(None));
        assert!(matches!(fate(true, ExportShape::Stale), Fate::Mesh(Some(why)) if why.contains("display mesh")));
        assert!(matches!(fate(false, ExportShape::Mesh), Fate::LeftOut(why) if why.contains("exact shapes only")));
        assert!(matches!(fate(false, ExportShape::Stale), Fate::LeftOut(why) if why.contains("not rebuilt")));
    }
}
