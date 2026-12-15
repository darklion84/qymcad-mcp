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
    /// What the file holds otherwise than the document shows it (a clone written as its source's object, R7-14).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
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
    /// Written Part override in STEP/3MF/GLB, if any; face/triangle colours may override it.
    /// For colourless STL/OBJ this is the document's display colour.
    pub color_rgb: Option<[u8; 3]>,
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
use crate::history::Boundary;
use crate::session::words;
use crate::session::NATIVE_UNDO_CAP;
use qymcad_doc::{component_world, display_name, AnyId, ComponentRec, DocView, FeatureKind, Id as DocId};
use qymcad_doc::{BodyRef, Visibility};
use qymcad_io::FormatId;
use qymcad_io::{write_mesh, FileUnit, FileUnitSeen, Holds, MeshNode, MeshPiece, MeshTree, NodeContent, TreeIndex, FORMATS};
use qymcad_kernel_port::{Answer, Question};
use qymcad_math::Length;
use qymcad_math::{Placement, Point3, Rgb};
use qymcad_mesh::{Mesh, Triangle};
use qymcad_ops::VisibilityTarget;
use qymcad_phrase::{Said, Tone};
use qymcad_rebuild::{export_set, BodyKey, ExportShape, ExportTarget};
use qymcad_rebuild::{Derived, ExportItem};
use qymcad_session::{ExportAsk, FileOutcome, FileRequest, MeshDeflection, MeshDetail, ShownNames};
use std::collections::{BTreeMap, HashMap, HashSet};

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
            let eligible_ids: HashSet<BodyId> = eligible.iter().map(|key| BodyId::from(*key)).collect();
            let skipped: Vec<_> = self.result_bodies().iter().map(|b| b.body_id()).filter(|id| !eligible_ids.contains(id)).collect();
            (eligible, skipped)
        };
        if bodies.is_none() && !visible_only && !skipped_hidden.is_empty() {
            return Err(Error::Invalid("exporting hidden bodies is not available in QymCAD 0.2".into()));
        }
        // The sets are searched per listed body, so they are taken once: a list of many bodies would otherwise cost its
        // length times the number of bodies.
        let keys = self.body_keys();
        let eligible_keys: HashSet<BodyKey> = eligible.iter().copied().collect();
        // A body named twice is listed once: a repeat is no second body of its Part (`refuse_clone_repeats` counts them).
        let mut listed = Vec::new();
        let mut listed_keys: HashSet<BodyKey> = HashSet::new();
        for id in bodies.into_iter().flatten() {
            let key = keys.current(*id)?;
            if !eligible_keys.contains(&key) {
                if !visible_only {
                    return Err(Error::Invalid("exporting hidden bodies is not available in QymCAD 0.2".into()));
                }
                return Err(Error::Invalid(format!("body {} (`{}`) is hidden; show it first", BodyId::from(key), self.body_name(key))));
            }
            if listed_keys.insert(key) {
                listed.push(key);
            }
        }
        // QymCAD 0.2 writes the shown set (`export_set`): the shown bodies left out of the list are hidden for the write
        // by the tree's own visibility request and the step is taken back after it, whatever the write did.
        self.refuse_clone_repeats(if bodies.is_some() { &listed } else { &eligible })?;
        let others: Vec<BodyKey> = eligible.into_iter().filter(|key| bodies.is_some() && !listed_keys.contains(key)).collect();
        let stage = Scratch::in_dir(self.scratch.path())?;
        let staged = stage.path().join(format!("export.{}", format.extensions()[0]));
        let report = self.with_bodies_hidden(&others, |s| s.export_shown(format, path, &staged, quality, skipped_hidden))?;
        ordinary_file(path)?;
        publish_staged(&staged, path, None)?;
        Ok(report)
    }

    /// R5-1: QymCAD 0.2 writes a body of a clone written beside its source as the first written body of the source
    /// (`qymcad-session/src/export.rs` `repeated`, the STEP writer alike): right one to one, wrong for a source of several
    /// bodies. Such a set is refused before anything is written.
    fn refuse_clone_repeats(&self, written: &[BodyKey]) -> Result<()> {
        let read = self.native.read();
        let doc = read.doc();
        let derived = read.derived();
        let owner = |key: &BodyKey| derived.body(*key).map(|body| body.owner);
        // The three counts below are made once, as the tallies of the written bodies and of the current bodies of each
        // node: a count per clone would cost the number of clones times the number of bodies.
        let mut by_owner = HashMap::new();
        let mut by_node = HashMap::new();
        for key in written {
            if let Some(owner) = owner(key) {
                *by_owner.entry(owner).or_insert(0_usize) += 1;
            }
            *by_node.entry(key.node).or_insert(0_usize) += 1;
        }
        let mut outputs_of = HashMap::new();
        for (key, _) in derived.bodies().iter().filter(|(_, body)| body.consumed_by.is_none()) {
            *outputs_of.entry(key.node).or_insert(0_usize) += 1;
        }
        for key in written {
            let Some(FeatureKind::Instance(instance)) = doc.node(key.node).map(|node| &node.kind) else { continue };
            let of_source = by_owner.get(&instance.source).copied().unwrap_or(0);
            let of_clone = by_node.get(&key.node).copied().unwrap_or(0);
            let outputs = outputs_of.get(&key.node).copied().unwrap_or(0);
            if of_source == 0 || (of_source == 1 && of_clone == 1 && outputs == 1) {
                continue;
            }
            let name = |part| words().name(&display_name(&doc, AnyId::Component(part)));
            let clone = owner(key).map(name).unwrap_or_default();
            return Err(Error::Invalid(format!(
                "Part {clone} is a clone of Part {}, which has several bodies, and both are in this export: QymCAD 0.2 writes every body of such a clone as the first body of its source, so the file would be wrong; nothing was written and the document is unchanged. Make the copy with part_copy instead of part_instance, or export the clone and its source separately (bodies)",
                name(instance.source)
            )));
        }
        Ok(())
    }

    /// Write the shown bodies into private staging.
    fn export_shown(
        &mut self,
        format: ExportFormat,
        path: &Path,
        staged: &Path,
        quality: Quality,
        skipped_hidden: Vec<BodyId>,
    ) -> Result<ExportReport> {
        let final_path = path.to_str().ok_or_else(|| Error::Invalid(format!("path is not UTF-8: {}", path.display())))?;
        let read = self.native.read();
        let target = ExportTarget::Everything;
        let set = export_set(&read.doc(), read.derived(), target);
        let all = self.result_bodies();
        let names = ShownNames::of(&read.doc(), &|name| words().name(name));
        let told = read.board().told();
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
        // one tessellation per body: what the kernel answers the app is kept for the questions below (`export_meshes.rs`)
        let kept = mesh.then(|| self.export_meshes.keeping());
        match self.native.file(FileRequest::Export(ExportAsk { target, format: native_format, to: staged.to_owned(), names, detail })) {
            FileOutcome::Started(_) | FileOutcome::Queued => {}
            FileOutcome::Refused(error) => return Err(file_error(path, words().say(&error.phrase()))),
            outcome => return Err(Error::Internal(format!("unexpected QymCAD export outcome: {outcome:?}"))),
        }
        self.settle()?;
        if let Some(kept) = &kept {
            kept.give();
        }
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
            warnings: Vec::new(),
        };
        let repeats = if report.colors { repeated_bodies(&read, native_format, &set.items, mesh) } else { Vec::new() };
        // F-093: the meshes the file is laid from, by item, for the formats whose triangles share points by index
        let joins = matches!(format, ExportFormat::Obj | ExportFormat::ThreeMf | ExportFormat::Glb);
        let mut pieces: Vec<Option<MeshPiece>> = Vec::new();
        // The first row of each body and the first repeat of each body, taken once: a search of either per written body
        // would cost the square of their number.
        let mut row_of = HashMap::new();
        for row in &all {
            row_of.entry(row.body_id()).or_insert(row);
        }
        let mut repeat_of = HashMap::new();
        for repeat in &repeats {
            repeat_of.entry(repeat.body).or_insert(repeat);
        }
        for item in &set.items {
            let body = row_of
                .get(&BodyId::from(item.body))
                .copied()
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
                    if joins {
                        // as the app lays a piece (`qymcad-session/src/export.rs` `mesh_tree`, `triangle_colours`): the
                        // Part's colour, and the colour of every triangle where single faces carry their own
                        let colour = read.doc().colours().parts.get(&item.owner).copied();
                        let mut triangle_colours = Vec::new();
                        if !item.face_colours.is_empty() {
                            triangle_colours = vec![colour; m.triangles().len()];
                            for face in built.faces() {
                                let Some(own) = item.face_colours.get(&face.name) else { continue };
                                for t in face.face.triangles() {
                                    if let Some(slot) = usize::try_from(t.get()).ok().and_then(|t| triangle_colours.get_mut(t)) {
                                        *slot = Some(*own);
                                    }
                                }
                            }
                        }
                        pieces.push(Some(MeshPiece { mesh: m.clone(), colour, triangle_colours }));
                    }
                    (!body.sheet).then(|| m.volume().abs())
                } else {
                    pieces.push(None);
                    None
                }
            } else {
                None
            };
            let read = self.native.read();
            let doc = read.doc();
            let part_colour = |owner| doc.colours().parts.get(&owner).map(|rgb| [rgb.r, rgb.g, rgb.b]);
            let mut color_rgb = if report.colors { part_colour(item.owner) } else { Some(body.color_rgb) };
            if let Some(repeat) = repeat_of.get(&item.body).copied() {
                let source_colour = part_colour(repeat.of_owner);
                let mut lost = Vec::new();
                if source_colour != color_rgb {
                    let describe = |rgb: Option<[u8; 3]>| match rgb {
                        Some([r, g, b]) => format!("explicit colour #{r:02X}{g:02X}{b:02X}"),
                        None => "no explicit colour".into(),
                    };
                    lost.push(format!("{} from the source in place of its own {}", describe(source_colour), describe(color_rgb)));
                    color_rgb = source_colour;
                }
                if format == ExportFormat::ThreeMf && repeat.name != repeat.of_name {
                    lost.push(format!("the object name `{}`, not `{}`", repeat.of_name, repeat.name));
                }
                if !lost.is_empty() {
                    report.warnings.push(format!(
                        "body {} of Part `{}` is a clone written beside its source, body {} of Part `{}`, and QymCAD 0.2 writes it as the source's object placed again, so the file gives it {}. Export the clone apart from its source (bodies), or make it with part_copy, to keep its own",
                        body.body_id(),
                        repeat.name,
                        BodyId::from(repeat.of),
                        repeat.of_name,
                        lost.join(", and ")
                    ));
                }
            }
            let color_source = if report.colors {
                if color_rgb.is_some() {
                    "manual"
                } else {
                    "none"
                }
            } else {
                body.color_source
            };
            report.bodies.push(ExportedBody {
                id: body.body_id(),
                name: body.name.clone(),
                body_name: body.body_name.clone(),
                color_rgb,
                color_source,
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
        if joins {
            let pieces = pieces
                .into_iter()
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| file_error(path, "QymCAD gave no mesh for a written body, so its shared points could not be joined"))?;
            let triangles = self.join_shared_points(native_format, staged, &set.items, &pieces).map_err(|why| file_error(path, why))?;
            report.triangles = Some(triangles);
            // R7-17: the size of the file as joined, the one published
            report.bytes = staged.metadata().map_err(|error| file_error(path, error))?.len();
        }
        Ok(report)
    }

    /// F-093: QymCAD 0.2 writes every point of a body once per face beside it, so a slicer reads every edge between
    /// faces as open. The file in `staged` is laid again as the app laid it (`laid`), checked to be the same bytes, and
    /// written over with each body's copies of one point joined (`weld`): the names, colours, places, tree and unit
    /// are the app's. Answers the triangles written, as the report counts them (once per body).
    fn join_shared_points(
        &self,
        format: FormatId,
        staged: &Path,
        items: &[ExportItem],
        pieces: &[MeshPiece],
    ) -> std::result::Result<usize, String> {
        let read = self.native.read();
        let tree = format_row(format).is_some_and(|row| row.keeps.tree == Holds::Kept);
        #[cfg_attr(not(test), expect(unused_mut))]
        let mut laid = laid(&read.doc(), read.derived(), items, tree);
        #[cfg(test)]
        if MISLAY.with(|flag| flag.replace(false)) {
            laid.iter_mut().for_each(|node| node.name.push_str(" (mislaid)"));
        }
        {
            let as_app = write_mesh(&mesh_tree(&laid, pieces)?, format).map_err(|e| words().say(&e.phrase()))?;
            let written = std::fs::read(staged).map_err(|e| e.to_string())?;
            if as_app != written {
                return Err("the server could not lay the file as QymCAD did, so it could not join the points the faces \
                            share (F-093); nothing was published. Please report this document"
                    .into());
            }
        }
        let joined: Vec<MeshPiece> = pieces.iter().map(joined).collect::<Result<_>>().map_err(|e| e.to_string())?;
        let bytes = write_mesh(&mesh_tree(&laid, &joined)?, format).map_err(|e| words().say(&e.phrase()))?;
        std::fs::write(staged, bytes).map_err(|e| e.to_string())?;
        Ok(joined.iter().map(|piece| piece.mesh.triangles().len()).sum())
    }
}

/// The row of `format` in QymCAD's table of formats.
fn format_row(format: FormatId) -> Option<&'static qymcad_io::Format> {
    FORMATS.iter().find(|row| row.id == format)
}

/// One node of a mesh file as the app lays it (`qymcad-session/src/export.rs` `Laid`): the item it carries (`None` for
/// an assembly or a part of several bodies) and the earlier node whose piece it repeats.
#[derive(Clone, Debug, PartialEq)]
struct Laid {
    name: String,
    parent: Option<usize>,
    place: Placement,
    item: Option<usize>,
    repeats: Option<usize>,
}

/// THE NODES `items` ARE WRITTEN AS, as the app lays them for the whole document (`qymcad-session/src/export.rs`
/// `lay`, `repeated`): in `tree` formats the components from the root down to each body's Part, a Part of one body
/// carrying it, a Part of several holding one node per body; else one node per body where it stands in the world. A
/// body repeated from another Part (an instance) repeats the first node carrying that Part's body. QymCAD keeps this
/// private; [`Session::join_shared_points`] checks every use against the app's own file.
fn laid(view: &DocView<'_>, derived: &Derived, items: &[ExportItem], tree: bool) -> Vec<Laid> {
    let name = |component: DocId<ComponentRec>| words().name(&display_name(view, AnyId::Component(component)));
    let world = |component| component_world(view, component, derived.assembly()).unwrap_or(Placement::IDENTITY);
    let top = view.root();
    let mut by_owner: BTreeMap<DocId<ComponentRec>, Vec<usize>> = BTreeMap::new();
    for (at, item) in items.iter().enumerate() {
        by_owner.entry(item.owner).or_default().push(at);
    }
    let mut nodes: Vec<Laid> = Vec::new();
    let mut made: BTreeMap<DocId<ComponentRec>, usize> = BTreeMap::new();
    for (owner, held) in by_owner {
        let named = |k: usize| if held.len() == 1 { name(owner) } else { format!("{} {}", name(owner), k + 1) };
        let body_world = |at: usize, or: Placement| items.get(at).map_or(or, |item| item.world);
        if !tree {
            for (k, &at) in held.iter().enumerate() {
                let place = body_world(at, Placement::IDENTITY);
                nodes.push(Laid { name: named(k), parent: None, place, item: Some(at), repeats: None });
            }
            continue;
        }
        let mut chain = view.components().ancestry(owner);
        chain.reverse();
        let Some(from) = chain.iter().position(|c| *c == top) else { continue };
        let mut parent: Option<usize> = None;
        let mut above = Placement::IDENTITY;
        let last = chain.len().saturating_sub(1);
        for (depth, &component) in chain.iter().enumerate().skip(from) {
            let here = world(component);
            if depth == last && held.len() == 1 {
                let at = held.first().copied();
                let place = at.map_or(here, |at| body_world(at, here)).then(above.inverse());
                nodes.push(Laid { name: name(owner), parent, place, item: at, repeats: None });
                break;
            }
            let index = *made.entry(component).or_insert_with(|| {
                let place = here.then(above.inverse());
                nodes.push(Laid { name: name(component), parent, place, item: None, repeats: None });
                nodes.len() - 1
            });
            parent = Some(index);
            above = here;
            if depth == last {
                for (k, &at) in held.iter().enumerate() {
                    let place = body_world(at, here).then(here.inverse());
                    nodes.push(Laid { name: named(k), parent, place, item: Some(at), repeats: None });
                }
            }
        }
    }
    let source_of = |at: usize| {
        let item = items.get(at)?;
        let FeatureKind::Instance(instance) = &view.node(item.body.node)?.kind else { return None };
        Some(instance.source)
    };
    link_repeats(&mut nodes, |at| items.get(at).map(|item| item.owner), source_of);
    nodes
}

/// Sets `repeats` of each node that carries a clone: the first earlier node that repeats nothing and carries a body of
/// the clone's source Part, as the app searches for it. `owner_of` is the Part of an item; `source_of` the Part an
/// item is a clone of. The first such node of each Part is kept as the nodes are walked, so no node is searched for
/// its source (a mesh file of many clones took time with the square of them). A node that is a clone whose source
/// stands later repeats nothing, and so can itself be the first node of its own Part for the clones after it.
fn link_repeats<K: Ord>(nodes: &mut [Laid], mut owner_of: impl FnMut(usize) -> Option<K>, source_of: impl Fn(usize) -> Option<K>) {
    let mut first: BTreeMap<K, usize> = BTreeMap::new();
    for (here, node) in nodes.iter_mut().enumerate() {
        if let Some(source) = node.item.and_then(&source_of) {
            node.repeats = first.get(&source).copied();
        }
        if node.repeats.is_none() {
            if let Some(owner) = node.item.and_then(&mut owner_of) {
                first.entry(owner).or_insert(here);
            }
        }
    }
}

/// [`link_repeats`] as it was: for each clone, a search of the nodes before it. The oracle of the tests.
#[cfg(test)]
fn link_repeats_by_search<K: PartialEq>(nodes: &mut [Laid], owner_of: impl Fn(usize) -> Option<K>, source_of: impl Fn(usize) -> Option<K>) {
    for here in 0..nodes.len() {
        let Some(source) = nodes[here].item.and_then(&source_of) else { continue };
        let first = nodes[..here]
            .iter()
            .position(|node| node.repeats.is_none() && node.item.and_then(&owner_of).is_some_and(|owner| owner == source));
        nodes[here].repeats = first;
    }
}

/// A written body the app lays as a repeat of another Part's body (`Laid::repeats`): a clone beside its source.
struct Repeat {
    body: BodyKey,
    /// The node's own name, and the name of the node it repeats.
    name: String,
    of: BodyKey,
    of_owner: DocId<ComponentRec>,
    of_name: String,
}

/// R7-14: the bodies of `items` written as the object of another body placed again. A repeat carries the source's
/// piece, so in 3MF and GLB it takes the source's colour (3MF: its object and name too; GLB keeps the node's name); in
/// STEP it is the source's product, coloured as the source, under its own occurrence name
/// (`qymcad-occt/cpp/exchange_write.cpp` `same_as`). Laid over the bodies the writer takes: in STEP, those with an
/// exact shape.
fn repeated_bodies(read: &qymcad_session::SessionView<'_>, format: FormatId, items: &[ExportItem], mesh: bool) -> Vec<Repeat> {
    let written: Vec<ExportItem> = items.iter().filter(|item| !matches!(fate(mesh, item.shape), Fate::LeftOut(_))).cloned().collect();
    let tree = format_row(format).is_some_and(|row| row.keeps.tree == Holds::Kept);
    let nodes = laid(&read.doc(), read.derived(), &written, tree);
    nodes
        .iter()
        .filter_map(|node| {
            let of = nodes.get(node.repeats?)?;
            let source = written.get(of.item?)?;
            Some(Repeat {
                body: written.get(node.item?)?.body,
                name: node.name.clone(),
                of: source.body,
                of_owner: source.owner,
                of_name: of.name.clone(),
            })
        })
        .collect()
}

/// The mesh tree of `laid` nodes carrying `pieces` (by item), in millimetres (`mesh_tree` of the app).
fn mesh_tree(laid: &[Laid], pieces: &[MeshPiece]) -> std::result::Result<MeshTree, String> {
    let nodes = laid
        .iter()
        .map(|node| MeshNode {
            name: Some(node.name.clone()),
            parent: node.parent.map(|place| TreeIndex { place }),
            place: node.place,
            content: match (node.item.and_then(|at| pieces.get(at)), node.repeats) {
                (Some(_), Some(of)) => NodeContent::Repeat { of: TreeIndex { place: of } },
                (Some(piece), None) => NodeContent::Piece(piece.clone()),
                (None, _) => NodeContent::Group,
            },
        })
        .collect();
    MeshTree::new(nodes, FileUnitSeen::Stated(FileUnit::Millimetre)).map_err(|e| words().say(&e.phrase()))
}

/// `piece` with its copies of one point joined (`weld`); the triangle colours follow the triangles kept. The mesh is
/// made through QymCAD's checked door (`Mesh::new`), every point with its bits. The per-point normals are left out: no
/// mesh writer reads them.
fn joined(piece: &MeshPiece) -> Result<MeshPiece> {
    let mesh = &piece.mesh;
    let tris: Vec<[u32; 3]> = mesh.triangles().iter().map(|t| t.corners.map(|corner| corner.get())).collect();
    let mut triangle_colours = piece.triangle_colours.clone();
    let (points, tris) = weld(mesh.vertices(), &tris, &mut triangle_colours);
    let mesh = Mesh::new(points, tris.into_iter().map(Triangle::from).collect())
        .map_err(|e| Error::Internal(format!("QymCAD refused a joined mesh: {e:?}")))?;
    Ok(MeshPiece { mesh, colour: piece.colour, triangle_colours })
}

/// Join the copies of one point into one vertex (0.1.1 `export.rs` `weld_colored`, FINDINGS F-093). The kernel meshes
/// every face on its own and the export mesh only concatenates the faces, so two faces meet at copies of their common
/// edge's nodes. The copies are bit-identical, so they are matched exactly (-0 as 0), never within a tolerance that
/// could join two distinct points. A triangle left with two corners at one point is dropped (with its colour slot):
/// the kernel lays such zero-area triangles along a degenerate edge, the pole of a rounded corner.
///
/// Solids of one body that only touch (pattern copies meeting at an edge or a corner, a ring closing on itself along
/// an edge) must not share the point there: an edge of four triangles or a corner of two fans is non-manifold. So each
/// point is given once per fan of triangles around it, where a fan hangs together across the edges two triangles are
/// paired on: the only two of an edge, or around an edge of more, the two holding a wedge of solid (`wedges`). A pair
/// can join a new edge only when the triangles run it in opposite directions (R7-15). Triangles that already share
/// the same input edge stay connected regardless of winding (R8-4).
fn weld(verts: &[Point3], tris: &[[u32; 3]], colours: &mut Vec<Option<Rgb>>) -> (Vec<Point3>, Vec<[u32; 3]>) {
    let mut at = HashMap::with_capacity(verts.len());
    let mut points = Vec::with_capacity(verts.len());
    let index: Vec<u32> = verts
        .iter()
        .map(|p| {
            // `+ 0.0` makes -0.0 the same key as 0.0
            let key = [p.x, p.y, p.z].map(|c| (c + 0.0).to_bits());
            *at.entry(key).or_insert_with(|| {
                points.push(*p);
                (points.len() - 1) as u32
            })
        })
        .collect();
    let coloured = colours.len() == tris.len();
    let mut kept_colours = Vec::with_capacity(if coloured { colours.len() } else { 0 });
    let (tris, originals): (Vec<[u32; 3]>, Vec<[u32; 3]>) = tris
        .iter()
        .enumerate()
        .filter_map(|(k, t)| {
            let [a, b, c] = t.map(|i| index[i as usize]);
            if a == b || b == c || c == a {
                return None;
            }
            if coloured {
                kept_colours.push(colours[k]);
            }
            Some(([a, b, c], *t))
        })
        .unzip();
    if coloured {
        *colours = kept_colours;
    }

    // Group by coincident endpoints, then by the original edge within each group.
    let mut edges = Vec::with_capacity(tris.len() * 3);
    for (k, (triangle, original)) in tris.iter().zip(&originals).enumerate() {
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            let (u, v) = (triangle[i], triangle[j]);
            let (a, b) = (original[i], original[j]);
            edges.push((u.min(v), u.max(v), [a.min(b), a.max(b)], k as u32, u < v));
        }
    }
    edges.sort_unstable();
    // a corner of a triangle is `3 * triangle + k`; the corners at one point joined across paired edges are one fan
    let mut fan: Vec<u32> = (0..tris.len() as u32 * 3).collect();
    fn root(fan: &mut [u32], mut k: u32) -> u32 {
        while fan[k as usize] != k {
            fan[k as usize] = fan[fan[k as usize] as usize];
            k = fan[k as usize];
        }
        k
    }
    let corner = |t: u32, point: u32| 3 * t + tris[t as usize].iter().position(|&i| i == point).unwrap_or(0) as u32;
    for run in edges.chunk_by(|x, y| (x.0, x.1) == (y.0, y.1)) {
        let mut join = |a, b| {
            for end in [run[0].0, run[0].1] {
                let (a, b) = (root(&mut fan, corner(a, end)), root(&mut fan, corner(b, end)));
                fan[a as usize] = b;
            }
        };
        if let [a, b] = run {
            if a.2 == b.2 || a.4 != b.4 {
                join(a.3, b.3);
            }
        } else if run.len() > 2 {
            let mut shared = std::collections::HashSet::new();
            for group in run.chunk_by(|a, b| a.2 == b.2).filter(|group| group.len() > 1) {
                shared.insert(group[0].3);
                for edge in &group[1..] {
                    join(group[0].3, edge.3);
                    shared.insert(edge.3);
                }
            }
            // the way each triangle runs the edge (its first entry of the run, should it have two)
            let forward: HashMap<u32, bool> = run.iter().rev().map(|e| (e.3, e.4)).collect();
            for (a, b) in wedges(&points, &tris, &run.iter().map(|e| (e.0, e.1, e.3)).collect::<Vec<_>>()) {
                if !shared.contains(&a) && !shared.contains(&b) && forward.get(&a) != forward.get(&b) {
                    join(a, b);
                }
            }
        }
    }
    drop(edges);

    let mut own = vec![u32::MAX; fan.len()];
    let mut verts = Vec::with_capacity(points.len());
    let tris = (0..tris.len())
        .map(|t| {
            std::array::from_fn(|k| {
                let r = root(&mut fan, 3 * t as u32 + k as u32) as usize;
                if own[r] == u32::MAX {
                    own[r] = verts.len() as u32;
                    verts.push(points[tris[t][k] as usize]);
                }
                own[r]
            })
        })
        .collect();
    (verts, tris)
}

/// The pairs of triangles around an edge of more than two (`run`: the edge's ends and one triangle each) that hold a
/// wedge of solid between them (0.1.1 `export.rs` `wedges`). Each triangle has the solid against its outward normal,
/// so turning about the edge it faces the solid either ahead or behind; a triangle facing ahead and the next one round
/// facing back enclose solid. Closed solids touching along the edge alternate so and every triangle is paired; any
/// other triangle is left unpaired, as open as it was.
fn wedges(points: &[Point3], tris: &[[u32; 3]], run: &[(u32, u32, u32)]) -> Vec<(u32, u32)> {
    let p = |i: u32| {
        let q = points[i as usize];
        [q.x, q.y, q.z]
    };
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let (u, v) = (run[0].0, run[0].1);
    let (origin, d) = (p(u), sub(p(v), p(u)));
    // two directions square to the edge, `e2 = d × e1`, measure the turn about it
    let k = (0..3).min_by(|&i, &j| d[i].abs().total_cmp(&d[j].abs())).unwrap_or(0);
    let unit = |a: [f64; 3]| a.map(|c| c / dot(a, a).sqrt());
    let d = unit(d);
    let e1 = unit(cross(d, std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 })));
    let e2 = cross(d, e1);
    let mut round: Vec<(f64, bool, u32)> = run
        .iter()
        .map(|&(_, _, t)| {
            let tri = tris[t as usize];
            let w = tri.iter().copied().find(|&i| i != u && i != v).unwrap_or(u);
            let r = sub(p(w), origin);
            let normal = cross(sub(p(tri[1]), p(tri[0])), sub(p(tri[2]), p(tri[0])));
            // `d × r` points to a larger turn; the solid is against the normal
            (dot(r, e2).atan2(dot(r, e1)), dot(normal, cross(d, r)) < 0.0, t)
        })
        .collect();
    round.sort_by(|a, b| a.0.total_cmp(&b.0));
    let n = round.len();
    // Triangles at one turn (faces lying on each other, within rounding) hold no solid between them: the one with
    // its solid behind goes first, so no pair spans them. The list starts after its widest gap, so such a group never
    // straddles the ±π seam.
    const SAME: f64 = 1e-9;
    let gap = |i: usize| if i + 1 < n { round[i + 1].0 - round[i].0 } else { round[0].0 + std::f64::consts::TAU - round[i].0 };
    let widest = (0..n).max_by(|&i, &j| gap(i).total_cmp(&gap(j))).unwrap_or(0);
    round.rotate_left((widest + 1) % n);
    round.chunk_by_mut(|a, b| (b.0 - a.0).rem_euclid(std::f64::consts::TAU) <= SAME).for_each(|g| g.sort_by_key(|t| t.1));
    // a pair needs a turn between them: when every triangle lies at one turn the wrap pair would span the tie
    let apart = |i: usize, j: usize| (round[j].0 - round[i].0).rem_euclid(std::f64::consts::TAU) > SAME;
    (0..n)
        .map(|i| (i, (i + 1) % n))
        .filter(|&(i, j)| round[i].1 && !round[j].1 && apart(i, j))
        .map(|(i, j)| (round[i].2, round[j].2))
        .collect()
}

impl Session {
    /// Run `action` with `bodies` hidden by one native visibility step, then take that step back and forget it, on
    /// success and on failure alike: the document key, the undo steps and every body's visibility are as before. The
    /// native redo steps are dropped by the step (a server `redo` then answers that the call is no longer reachable;
    /// MCP has no redo).
    fn with_bodies_hidden<T>(&mut self, bodies: &[BodyKey], action: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if bodies.is_empty() {
            return action(self);
        }
        self.settle()?;
        let request = {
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
            qymcad_ops::visibility_request(read.doc(), &targets, Visibility::Hidden)
        };
        let Some(request) = request else { return action(self) };
        let before = self.boundary();
        let mut guard = RestoreVisibility { session: self, before: Some(before) };
        let result = guard.session.run(&request).and_then(|_| action(guard.session));
        #[cfg(test)]
        let restored = if FAIL_RESTORE.with(|flag| flag.replace(false)) {
            Err(Error::Internal("injected visibility restoration failure".into()))
        } else {
            guard.restore()
        };
        #[cfg(not(test))]
        let restored = guard.restore();
        match (result, restored) {
            (result, Ok(())) => result,
            (Ok(_), Err(rollback)) => Err(rollback),
            (Err(error), Err(rollback)) => Err(Error::rollback_failed(error, &rollback)),
        }
    }
}

struct RestoreVisibility<'a> {
    session: &'a mut Session,
    before: Option<Boundary>,
}

impl RestoreVisibility<'_> {
    fn restore(&mut self) -> Result<()> {
        if let Some(before) = self.before {
            self.session.rollback_tool(before)?;
            self.before = None;
        }
        Ok(())
    }
}

impl Drop for RestoreVisibility<'_> {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

#[cfg(test)]
thread_local! {
    static FAIL_RESTORE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Names the nodes of the next joined export otherwise than the app: the check against the app's file must refuse it.
    static MISLAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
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
            warnings: Vec::new(),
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

#[cfg(test)]
mod weld_tests {
    //! 0.1.1 `export.rs` `welding_*` on the joining of this port.
    use super::{wedges, weld};
    use qymcad_math::{Point3, Rgb};

    fn pt(p: [f64; 3]) -> Point3 {
        Point3 { x: p[0], y: p[1], z: p[2] }
    }

    /// A mesh as the kernel writes it: points and triangles.
    #[derive(Default)]
    struct Soup {
        verts: Vec<Point3>,
        tris: Vec<[u32; 3]>,
    }

    impl Soup {
        fn weld(&mut self) {
            let (verts, tris) = weld(&self.verts, &self.tris, &mut Vec::new());
            (self.verts, self.tris) = (verts, tris);
        }
        fn volume(&self) -> f64 {
            let p = |i: u32| self.verts[i as usize];
            self.tris
                .iter()
                .map(|&[a, b, c]| {
                    let (a, b, c) = (p(a), p(b), p(c));
                    (a.x * (b.y * c.z - b.z * c.y) - a.y * (b.x * c.z - b.z * c.x) + a.z * (b.x * c.y - b.y * c.x)) / 6.0
                })
                .sum()
        }
    }

    /// Every edge has exactly two triangles, running it in opposite directions, and the triangles around every point
    /// form one fan: a closed manifold.
    fn assert_manifold(m: &Soup) {
        let mut directed = std::collections::HashMap::new();
        for &[a, b, c] in &m.tris {
            for e in [(a, b), (b, c), (c, a)] {
                *directed.entry(e).or_insert(0) += 1;
            }
        }
        for (&(a, b), &n) in &directed {
            assert!(n == 1 && directed.get(&(b, a)) == Some(&1), "edge {a}-{b} is open or doubled");
        }
        for v in 0..m.verts.len() as u32 {
            let around: Vec<[u32; 3]> = m.tris.iter().copied().filter(|t| t.contains(&v)).collect();
            let (mut seen, mut t) = (1, around[0]);
            loop {
                let k = t.iter().position(|&i| i == v).unwrap();
                let out = t[(k + 2) % 3];
                t = *around.iter().find(|u| (0..3).any(|j| u[j] == v && u[(j + 1) % 3] == out)).unwrap();
                if t == around[0] {
                    break;
                }
                seen += 1;
            }
            assert_eq!(seen, around.len(), "point {v} is shared by {} fans", around.len());
        }
    }

    /// A closed tetrahedron, every face with its own copies of its corners; `f` keeps the handedness.
    fn tetra(f: impl Fn([f64; 3]) -> [f64; 3], m: &mut Soup) {
        let p = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(f);
        for face in [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]] {
            let at = m.verts.len() as u32;
            m.verts.extend(face.map(|i| pt(p[i])));
            m.tris.push([at, at + 1, at + 2]);
        }
    }

    /// The outer faces of unit cubes at `cells`, every face with its own corner copies, wound outward.
    fn cubes(cells: &[[i32; 3]], m: &mut Soup) {
        for c in cells {
            for (a, s) in (0..3).flat_map(|a| [(a, 1), (a, -1)]) {
                let mut n = *c;
                n[a] += s;
                if cells.contains(&n) {
                    continue;
                }
                let (b, d) = ((a + 1) % 3, (a + 2) % 3);
                let mut quad = [[0, 0], [1, 0], [1, 1], [0, 1]].map(|[i, j]| {
                    let mut p = c.map(f64::from);
                    p[a] += if s > 0 { 1.0 } else { 0.0 };
                    p[b] += f64::from(i);
                    p[d] += f64::from(j);
                    pt(p)
                });
                if s < 0 {
                    quad.reverse();
                }
                let at = m.verts.len() as u32;
                m.verts.extend(quad);
                m.tris.extend([[at, at + 1, at + 2], [at, at + 2, at + 3]]);
            }
        }
    }

    #[test]
    fn welding_closes_each_solid_and_keeps_touching_solids_apart() {
        type Place = fn([f64; 3]) -> [f64; 3];
        let cases: [(&str, Option<Place>); 4] = [
            ("one solid", None),
            ("apart", Some(|[x, y, z]| [x + 5.0, y, z])),
            ("touching along an edge", Some(|[x, y, z]| [-x, -y, z])),
            ("touching at a corner", Some(|[x, y, z]| [x + 1.0, y, z])),
        ];
        for (what, second) in cases {
            let mut m = Soup::default();
            tetra(|p| p, &mut m);
            if let Some(f) = second {
                tetra(f, &mut m);
            }
            let volume = m.volume();
            assert!(volume > 0.0, "{what}: outward winding");
            m.weld();
            let solids = if second.is_some() { 2 } else { 1 };
            assert_eq!((m.verts.len(), m.tris.len()), (4 * solids, 4 * solids), "{what}");
            assert!((m.volume() - volume).abs() < 1e-12, "{what}: volume");
            assert_manifold(&m);
        }
    }

    #[test]
    fn welding_pairs_the_triangles_around_an_edge_of_four() {
        let mut m = Soup::default();
        tetra(|p| p, &mut m);
        tetra(|[x, y, z]| [x, -y, -z], &mut m);
        tetra(|[x, y, z]| [-x, y, -z], &mut m);
        tetra(|[x, y, z]| [1.0 - y, 1.0 - x, -z], &mut m);
        let volume = m.volume();
        m.weld();
        assert_eq!((m.verts.len(), m.tris.len()), (16, 16), "four solids of their own points");
        assert!((m.volume() - volume).abs() < 1e-12);
        assert_manifold(&m);
    }

    #[test]
    fn welding_keeps_solids_apart_across_a_shared_face() {
        let mut m = Soup::default();
        tetra(|p| p, &mut m);
        tetra(|[x, y, z]| [y, x, -z], &mut m);
        m.weld();
        assert_eq!(m.verts.len(), 8);
        assert_manifold(&m);
    }

    #[test]
    fn welding_splits_a_connected_surface_touching_itself_along_an_edge() {
        let mut m = Soup::default();
        cubes(&[[0, 0, 0], [-1, 0, 0], [-1, 1, 0], [-1, 2, 0], [0, 2, 0], [1, 2, 0], [1, 1, 0]], &mut m);
        assert!((m.volume() - 7.0).abs() < 1e-12, "outward winding");
        m.weld();
        assert!((m.volume() - 7.0).abs() < 1e-12);
        assert_manifold(&m);
    }

    #[test]
    fn welding_leaves_a_stray_sheet_on_an_edge_of_three_unpaired() {
        for (sheet_first, flipped) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut m = Soup::default();
            let mut sheet = Soup::default();
            tetra(|p| p, &mut m);
            sheet.verts.extend([[0.0, 0.0, 0.0], [0.5, -1.0, -1.0], [1.0, 0.0, 0.0]].map(pt));
            sheet.tris.push(if flipped { [0, 2, 1] } else { [0, 1, 2] });
            if sheet_first {
                std::mem::swap(&mut m, &mut sheet);
            }
            let at = m.verts.len() as u32;
            m.verts.extend(sheet.verts);
            m.tris.extend(sheet.tris.iter().map(|t| t.map(|i| i + at)));
            m.weld();
            let k = if sheet_first { 0 } else { 4 };
            let solid: Vec<[u32; 3]> = m.tris.iter().enumerate().filter(|&(i, _)| i != k).map(|(_, t)| *t).collect();
            assert_eq!(m.verts.len(), 7, "the sheet keeps three points of its own");
            assert!(m.tris[k].iter().all(|i| !solid.iter().flatten().any(|j| j == i)));
            let used: Vec<u32> = (0..7).filter(|i| solid.iter().flatten().any(|j| j == i)).collect();
            let closed = Soup {
                verts: used.iter().map(|&i| m.verts[i as usize]).collect(),
                tris: solid.iter().map(|t| t.map(|i| used.iter().position(|&u| u == i).unwrap() as u32)).collect(),
            };
            assert_manifold(&closed);
        }
    }

    #[test]
    fn wedges_pair_nothing_when_every_triangle_lies_at_one_turn() {
        let points = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].map(pt);
        let tris = [[0, 1, 2], [1, 0, 2], [0, 1, 2], [1, 0, 2]];
        let run: Vec<(u32, u32, u32)> = (0..4).map(|t| (0, 1, t)).collect();
        assert!(wedges(&points, &tris, &run).is_empty());
    }

    #[test]
    fn welding_drops_the_slivers_at_a_pole_and_keeps_colour_slots_with_their_triangles() {
        let mut m = Soup::default();
        tetra(|p| p, &mut m);
        // a zero-area triangle BETWEEN two coloured faces, two corners copies of one point: a shifted list cannot pass
        m.verts.push(m.verts[0]);
        m.tris.insert(1, [0, 12, 1]);
        let rgb = |r, g, b| Some(Rgb { r, g, b });
        let expected = vec![rgb(17, 34, 51), rgb(71, 82, 93), None, rgb(10, 20, 30)];
        let mut colours = expected.clone();
        colours.insert(1, rgb(255, 0, 255));
        let (verts, tris) = weld(&m.verts, &m.tris, &mut colours);
        assert_eq!(colours, expected);
        (m.verts, m.tris) = (verts, tris);
        assert_eq!((m.tris.len(), m.verts.len()), (4, 4));
        assert!((m.volume() - 1.0 / 6.0).abs() < 1e-12);
        assert_manifold(&m);
    }

    /// -0 and 0 are one point; the first copy's bits are kept, and no two distinct points ever join. (The two
    /// triangles run their common edge opposite ways, R7-15.)
    #[test]
    fn welding_matches_points_exactly() {
        let next = f64::from_bits(1.0f64.to_bits() + 1);
        let verts = [[0.0, 0.0, 0.0], [-0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [next, 0.0, 0.0], [0.0, 1.0, 0.0]].map(pt);
        let (points, tris) = weld(&verts, &[[0, 2, 4], [1, 4, 3]], &mut Vec::new());
        assert_eq!(points.len(), 4, "{points:?}");
        assert_eq!(tris, [[0, 1, 2], [0, 2, 3]]);
        assert_eq!(points[0].x.to_bits(), 0.0f64.to_bits());
        assert_eq!(points[3].x, next);
    }
}

#[cfg(test)]
mod repeat_tests {
    use super::{link_repeats, link_repeats_by_search, Laid};
    use qymcad_math::Placement;
    use std::cell::Cell;

    /// Nodes carrying the items in `items` (`None`: a node that carries none, a group), none yet repeating.
    fn nodes(items: &[Option<usize>]) -> Vec<Laid> {
        items.iter().map(|&item| Laid { name: String::new(), parent: None, place: Placement::IDENTITY, item, repeats: None }).collect()
    }

    fn repeats(nodes: &[Laid]) -> Vec<Option<usize>> {
        nodes.iter().map(|node| node.repeats).collect()
    }

    /// Both ways over `owners` (the Part of each item) and `sources` (the Part an item is a clone of): the same answer.
    fn both(items: &[Option<usize>], owners: &[u32], sources: &[Option<u32>]) -> Vec<Option<usize>> {
        let (owner_of, source_of) = (|at: usize| owners.get(at).copied(), |at: usize| sources.get(at).copied().flatten());
        let (mut fast, mut slow) = (nodes(items), nodes(items));
        link_repeats(&mut fast, owner_of, source_of);
        link_repeats_by_search(&mut slow, owner_of, source_of);
        assert_eq!(repeats(&fast), repeats(&slow), "items {items:?} owners {owners:?} sources {sources:?}");
        repeats(&fast)
    }

    /// Several sources, one of several bodies, several clones of one source, a clone listed before its source, and a
    /// clone of a clone: the node each repeats is the first earlier node that repeats nothing and carries the source.
    #[test]
    fn a_clone_repeats_the_first_earlier_node_of_its_source() {
        // Items 0 and 1: the two bodies of Part 1; 2: Part 2; 3, 4, 5: clones of Part 1 (Parts 10, 11, 12); 6: a clone of
        // Part 2; 7: a clone of Part 3 listed before Part 3's item 8; 9: a clone (Part 20) of Part 10, itself a clone.
        let owners = [1, 1, 2, 10, 11, 12, 13, 14, 3, 20];
        let sources = [None, None, None, Some(1), Some(1), Some(1), Some(2), Some(3), None, Some(10)];
        let items = [Some(0), Some(1), None, Some(2), Some(3), Some(4), Some(5), Some(6), Some(7), Some(8), Some(9), Some(99)];
        let found = both(&items, &owners, &sources);
        // Nodes 4 to 6 (clones of Part 1) repeat node 0, the first body of Part 1; node 7 (a clone of Part 2) repeats
        // node 3; node 8 (a clone of Part 3, listed before it) repeats nothing; node 10 (a clone of Part 10) repeats
        // nothing either, for node 4, the only one of Part 10, repeats Part 1 and so is not a source.
        assert_eq!(found, [None, None, None, None, Some(0), Some(0), Some(0), Some(3), None, None, None, None]);
    }

    /// A clone whose source stands later repeats nothing and, repeating nothing, is the first node of its own Part for
    /// a later clone of that Part.
    #[test]
    fn a_clone_before_its_source_can_be_the_source_of_a_later_clone() {
        // Items 0: Part 5, a clone of Part 6; 1: Part 6, a clone of Part 7; 2: Part 7; 3: Part 9, a clone of Part 6;
        // 4: Part 8, a clone of Part 5.
        let owners = [5, 6, 7, 9, 8];
        let sources = [Some(6), Some(7), None, Some(6), Some(5)];
        let found = both(&[Some(0), Some(1), Some(2), Some(3), Some(4)], &owners, &sources);
        assert_eq!(found, [None, None, None, Some(1), Some(0)]);
    }

    /// The same answer as the search for many shapes of input: any order, clones of clones, items missing.
    #[test]
    fn the_index_answers_as_the_search_does() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = |bound: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % bound
        };
        for _ in 0..500 {
            let count = 1 + next(24) as usize;
            let owners: Vec<u32> = (0..count).map(|_| next(8) as u32).collect();
            let sources: Vec<Option<u32>> = (0..count).map(|_| (next(5) < 2).then(|| next(8) as u32)).collect();
            let mut items: Vec<Option<usize>> = (0..count).map(Some).collect();
            items.extend((0..next(4)).map(|_| None));
            items.extend((0..next(3)).map(|_| Some(count + 5)));
            for at in (1..items.len()).rev() {
                items.swap(at, next(at as u64 + 1) as usize);
            }
            both(&items, &owners, &sources);
        }
    }

    /// The work is counted, not timed: each node's Part is asked for once, however many clones follow. The search asked
    /// for every node before each clone (here more than a million times).
    #[test]
    fn many_clones_of_one_source_cost_one_pass() {
        let others = 1000;
        let clones = 1000;
        // Items 0..others: a Part each; item `others`: the source, Part 5000; the rest: clones of Part 5000.
        let owners: Vec<u32> =
            (0..others).map(|part| part as u32).chain([5000]).chain((0..clones).map(|part| 6000 + part as u32)).collect();
        let sources: Vec<Option<u32>> = (0..=others).map(|_| None).chain((0..clones).map(|_| Some(5000))).collect();
        let items: Vec<Option<usize>> = (0..owners.len()).map(Some).collect();
        let mut laid = nodes(&items);
        let asked = Cell::new(0_usize);
        link_repeats(
            &mut laid,
            |at| {
                asked.set(asked.get() + 1);
                owners.get(at).copied()
            },
            |at| sources.get(at).copied().flatten(),
        );
        assert!(asked.get() <= laid.len(), "{} questions for {} nodes", asked.get(), laid.len());
        assert!(laid[others + 1..].iter().all(|node| node.repeats == Some(others)));
        assert!(laid[..=others].iter().all(|node| node.repeats.is_none()));
    }
}

#[cfg(test)]
mod joined_tests {
    use super::*;
    use serde_json::json;

    /// The kernel meshes each written body once per mesh export, for the app's question; the server reads that answer
    /// again (`export_meshes.rs`). Nothing is kept between exports, so the next one meshes anew.
    #[test]
    fn the_kernel_meshes_each_body_once_per_export() {
        let mut s = Session::new_part().unwrap();
        for x in [0, 10] {
            let sketch = s.sketch_create(&crate::PlaneRef::Base(crate::BaseName::XY), None).unwrap();
            s.sketch_rectangle(sketch, &serde_json::from_value(json!({"cx":x,"w":2,"h":3})).unwrap()).unwrap();
            s.extrude(&serde_json::from_value(json!({"sketch":sketch,"height":4,"op":"new_body"})).unwrap()).unwrap();
        }
        let bodies: Vec<_> = s.result_bodies().iter().map(|b| s.body_key(b.body_id()).unwrap().kernel().unwrap()).collect();
        let for_the_app: Vec<_> = bodies.iter().map(|body| (*body, true)).collect();
        let meshed = |s: &Session| s.export_meshes.meshed.lock().unwrap().clone();
        let formats = [ExportFormat::Stl, ExportFormat::Obj, ExportFormat::ThreeMf, ExportFormat::Glb];
        for (done, format) in formats.into_iter().enumerate() {
            let path = crate::test_scratch::path(&format!("once.{}", format.extensions()[0]));
            let report = s.export_visible(format, &path, Quality::Draft, None, false).unwrap();
            assert_eq!((report.bodies.len(), report.triangles), (2, Some(24)), "{format:?}");
            assert!(report.bodies.iter().all(|body| body.mesh_volume_mm3.is_some_and(|v| (v - 24.0).abs() < 1e-9)), "{format:?}");
            let mut last = meshed(&s).split_off(2 * done);
            last.sort();
            let mut expected = for_the_app.clone();
            expected.sort();
            assert_eq!(last, expected, "{format:?}: each body once, for the app");
        }
        let path = crate::test_scratch::path("once.step");
        s.export_visible(ExportFormat::Step, &path, Quality::Draft, None, false).unwrap();
        assert_eq!(meshed(&s).len(), 8, "an exact file asks for no mesh");
    }

    /// A clone written beside its source is a repeat of the source's piece: the app asks the kernel for the source
    /// alone, so the server's question for the clone finds nothing kept and is the kernel's. Each body is still meshed
    /// once, and nothing kept outlives a refused export.
    #[test]
    fn a_clone_is_meshed_for_the_server_alone() {
        let mut s = Session::new_part().unwrap();
        s.part_new("knob").unwrap();
        let sketch = s.sketch_create(&crate::PlaneRef::Base(crate::BaseName::XY), None).unwrap();
        s.sketch_rectangle(sketch, &serde_json::from_value(json!({"w":2,"h":3})).unwrap()).unwrap();
        s.extrude(&serde_json::from_value(json!({"sketch":sketch,"height":4,"op":"new_body"})).unwrap()).unwrap();
        let source = s.body_key(s.result_bodies()[0].body_id()).unwrap().kernel().unwrap();
        s.part_instance(&crate::PartRef::Name("knob".into()), "knob2", Some([10.0, 0.0, 0.0]), None).unwrap();
        let bodies: Vec<_> = s.result_bodies().iter().map(|b| s.body_key(b.body_id()).unwrap().kernel().unwrap()).collect();
        let clone = *bodies.iter().find(|body| **body != source).unwrap();
        let meshed = |s: &Session| s.export_meshes.meshed.lock().unwrap().clone();
        for format in [ExportFormat::Stl, ExportFormat::Obj, ExportFormat::Glb, ExportFormat::ThreeMf] {
            s.export_meshes.meshed.lock().unwrap().clear();
            let path = crate::test_scratch::path(&format!("clone-once.{}", format.extensions()[0]));
            let report = s.export_visible(format, &path, Quality::Draft, None, false).unwrap();
            assert_eq!((report.bodies.len(), report.triangles), (2, Some(24)), "{format:?}");
            let expected = [(source, true), (clone, false)];
            assert_eq!(meshed(&s), expected, "{format:?}: the source for the app, the clone for the server");
        }
        let path = crate::test_scratch::path("clone-once.3mf");
        MISLAY.with(|flag| flag.set(true));
        let error = s.export_visible(ExportFormat::ThreeMf, &path, Quality::Draft, None, false).unwrap_err().to_string();
        assert!(error.contains("could not lay the file as QymCAD did"), "{error}");
        assert!(matches!(*s.export_meshes.phase(), crate::export_meshes::Phase::Off), "nothing is kept after a refusal");
        assert_eq!(meshed(&s).len(), 4);
    }

    /// The pieces written are a block's: joined, read back through QymCAD's own mesh type, every point keeps its bits.
    #[test]
    fn a_joined_piece_keeps_every_point_to_the_bit_and_drops_the_normals() {
        let mut s = Session::new_part().unwrap();
        let sketch = s.sketch_create(&crate::PlaneRef::Base(crate::BaseName::XY), None).unwrap();
        s.sketch_rectangle(sketch, &serde_json::from_value(json!({"cx":0.1,"cy":-0.3,"w":2.7,"h":3.3})).unwrap()).unwrap();
        s.extrude(&serde_json::from_value(json!({"sketch":sketch,"height":4.9,"op":"new_body"})).unwrap()).unwrap();
        let key = s.result_bodies()[0].body_id();
        let key = s.body_key(key).unwrap();
        let read = s.native.read();
        let mesh = read.derived().body(key).unwrap().built.mesh().clone();
        let piece = MeshPiece { mesh, colour: None, triangle_colours: Vec::new() };
        let joined = joined(&piece).unwrap();
        assert_eq!((piece.mesh.vertices().len(), joined.mesh.vertices().len()), (24, 8));
        assert!(joined.mesh.normals().is_empty());
        let bits = |p: &Point3| [p.x, p.y, p.z].map(f64::to_bits);
        let before: std::collections::BTreeSet<_> = piece.mesh.vertices().iter().map(bits).collect();
        let after: std::collections::BTreeSet<_> = joined.mesh.vertices().iter().map(bits).collect();
        assert_eq!(before, after);
        assert!((joined.mesh.volume() - piece.mesh.volume()).abs() < 1e-12);
    }

    /// A file the server cannot lay as the app did is refused and nothing is published; the next export is joined.
    #[test]
    fn a_file_laid_otherwise_than_the_app_is_refused() {
        let mut s = Session::new_part().unwrap();
        s.part_new("second").unwrap();
        for _ in 0..2 {
            let sketch = s.sketch_create(&crate::PlaneRef::Base(crate::BaseName::XY), None).unwrap();
            s.sketch_rectangle(sketch, &serde_json::from_value(json!({"w":2,"h":3})).unwrap()).unwrap();
            s.extrude(&serde_json::from_value(json!({"sketch":sketch,"height":4,"op":"new_body"})).unwrap()).unwrap();
            s.part_select(&crate::PartRef::Root { root: true }).unwrap();
            let first = s.info().components[1].id;
            s.part_select(&crate::PartRef::Id(first)).unwrap();
        }
        let path = crate::test_scratch::path("mislaid.3mf");
        let _ = std::fs::remove_file(&path);
        MISLAY.with(|flag| flag.set(true));
        let error = s.export_visible(ExportFormat::ThreeMf, &path, Quality::Draft, None, false).unwrap_err().to_string();
        assert!(error.contains("could not lay the file as QymCAD did"), "{error}");
        assert!(!path.exists(), "nothing published");
        let report = s.export_visible(ExportFormat::ThreeMf, &path, Quality::Draft, None, false).unwrap();
        assert_eq!((report.bodies.len(), report.triangles), (2, Some(24)));
    }
}

#[cfg(test)]
mod selected_tests {
    use super::*;
    use crate::{BaseName, PlaneRef};
    use serde_json::json;

    fn two_blocks() -> (Session, Id, Id) {
        let mut s = Session::new_part().unwrap();
        let mut make = |name, x| {
            let sketch = s.sketch_create(&PlaneRef::Base(BaseName::XY), None).unwrap();
            s.sketch_rectangle(sketch, &serde_json::from_value(json!({"cx":x,"w":2,"h":3})).unwrap()).unwrap();
            s.extrude(&serde_json::from_value(json!({"sketch":sketch,"height":4,"op":"new_body","name":name})).unwrap()).unwrap().0
        };
        let a = make("A", 0);
        let b = make("B", 10);
        (s, a, b)
    }

    #[test]
    fn selected_export_checks_restoration_before_replacing_a_file() {
        let (mut s, a, _) = two_blocks();
        let prior = s.result_bodies();
        let key = s.native.read().head().key;
        let path = crate::test_scratch::path("export-existing.stl");
        std::fs::write(&path, "original").unwrap();
        FAIL_RESTORE.with(|flag| flag.set(true));
        let error = s.export_visible(ExportFormat::Stl, &path, Quality::Draft, Some(&[a]), false).unwrap_err();
        assert!(error.to_string().contains("injected visibility restoration failure"), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        assert_eq!(s.native.read().head().key, key);
        assert_eq!(s.result_bodies(), prior);
        s.export_visible(ExportFormat::Stl, &path, Quality::Draft, Some(&[a]), false).unwrap();
        assert_ne!(std::fs::read(&path).unwrap(), b"original");
    }

    #[test]
    fn selected_export_restores_visibility_on_unwind() {
        let (mut s, _, b) = two_blocks();
        let before = s.result_bodies();
        let other = s.body_key(b.into()).unwrap();
        let error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            s.with_bodies_hidden(&[other], |s| -> Result<()> {
                assert!(s.result_bodies().iter().any(|b| !b.visible));
                panic!("injected export panic");
            })
        }));
        assert!(error.is_err());
        assert_eq!(s.result_bodies(), before);
        assert_eq!(s.undo().unwrap().call.unwrap().tool, "extrude");
    }
}
