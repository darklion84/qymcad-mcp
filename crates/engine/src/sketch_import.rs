//! DXF and SVG curves brought in as a sketch through the app's import door: the session reads the file in a job and
//! asks where the drawing lies (`read().pending()`); the server answers from the tool's arguments
//! (`answer(PendingAnswer::Seat)`) and the drawing lands as one native step. Nothing is left waiting: a question the
//! server cannot answer is dropped and the call refused, and the call boundary takes back every step.

use crate::error::Error;
use crate::error::Result;
use crate::files::{file_error, Scratch};
use crate::session::{words, Rebuild, Session};
use crate::sketch::ContourInfo;
use crate::sketch::PlaneRef;
use crate::value::Num;
use crate::Id;
use qymcad_doc::AnyId;
use qymcad_io::{read_drawing, EntityName, FormatId, LeftOutWhy, ReadLimits};
use qymcad_math::Point2;
use qymcad_ops::{ItemTransform, OpRequest, SketchOp, TransformItems};
use qymcad_phrase::{Said, Tone};
use qymcad_session::{
    FileOutcome, FileRequest, ImportFrom, ImportRequest, OpOutcome, PendingAnswer, PendingQuestion, SeatAnswer, ShownNames,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

pub(crate) const MAX_IMPORT_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum SketchImportFormat {
    Dxf,
    Svg,
}

impl SketchImportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Dxf => "dxf",
            Self::Svg => "svg",
        }
    }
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

/// What the app's reader left out of the file, by kind, in the 0.1.1 lists.
#[derive(Default)]
struct LeftOut {
    skipped: Vec<(String, usize)>,
    invalid: Vec<(String, usize)>,
    redrawn: Vec<(String, usize)>,
}

impl Session {
    pub fn sketch_import(
        &mut self,
        path: &Path,
        format: Option<SketchImportFormat>,
        plane: &PlaneRef,
        name: Option<&str>,
        scale: &Num,
    ) -> Result<SketchImportResult> {
        let format = format
            .or_else(|| match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
                Some("dxf") => Some(SketchImportFormat::Dxf),
                Some("svg" | "svgz") => Some(SketchImportFormat::Svg),
                _ => None,
            })
            .ok_or_else(|| Error::Invalid("sketch import format must be dxf or svg, or path must end in .dxf, .svg or .svgz".into()))?;
        let bytes = read_source(path)?;
        // A compressed drawing is decompressed here within the limit, and the app gets the checked bytes.
        let bytes = if format == SketchImportFormat::Svg { crate::svg_guard::checked_svg(bytes)? } else { bytes };
        // The app's own reader, for what it leaves out (the session says that only in words) and for an empty file.
        let (native_format, label) = match format {
            SketchImportFormat::Dxf => (FormatId::Dxf, "DXF"),
            SketchImportFormat::Svg => (FormatId::Svg, "SVG"),
        };
        let read = read_drawing(&bytes, native_format, &ReadLimits::STANDARD)
            .map_err(|error| Error::Invalid(format!("cannot parse {label}: {}", words().say(&error.phrase()))))?;
        let scale_value = self.eval_num(scale)?;
        if !scale_value.is_finite() || scale_value <= 0.0 {
            return Err(Error::Invalid(format!("scale must be finite and positive, got {scale_value}")));
        }
        if read.curves.is_empty() {
            return Err(Error::Invalid("sketch import contains no curves".into()));
        }
        let (part, seat) = self.sketch_seat(plane)?;
        let default_name = match format {
            SketchImportFormat::Dxf => "DXF sketch",
            SketchImportFormat::Svg => "SVG sketch",
        };
        let given = name.filter(|name| !name.trim().is_empty());
        let requested = given.unwrap_or(default_name).to_string();
        if requested.trim().parse::<Id>().is_ok() {
            return Err(Error::Invalid(format!("object name `{requested}` is interpreted as an id; choose a nonnumeric name")));
        }
        if requested != requested.trim() {
            return Err(Error::Invalid(format!("object name `{requested}` must not have leading or trailing whitespace")));
        }
        let mut left = LeftOut::default();
        for count in &read.left_out {
            let kind = match &count.what {
                EntityName::Named { name } => name.clone(),
                EntityName::IgesType { number } => number.to_string(),
            };
            let list = match count.why {
                LeftOutWhy::NotRead => &mut left.skipped,
                LeftOutWhy::Invalid => &mut left.invalid,
                LeftOutWhy::Redrawn => &mut left.redrawn,
            };
            list.push((kind, usize::try_from(count.count).unwrap_or(usize::MAX)));
        }
        // The session reads its own copy, under the file's name with the extension of the format asked for (the app
        // decides the format by extension), so the bytes reported on are the bytes landed.
        let stage = Scratch::in_dir(self.scratch.path())?;
        let stem = path.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or("drawing");
        let staged = stage.path().join(format!("{stem}.{}", format.extension()));
        std::fs::write(&staged, &bytes).map_err(|error| file_error(path, error))?;
        let arguments = serde_json::json!({"path": path, "plane": plane, "name": name});
        // Every field of the reply is read inside the group: a read that fails takes the import back.
        let result = self.edit_group("sketch_import", arguments, |s| {
            let landed = s.land_drawing(path, &staged, SeatAnswer { seat, part });
            if s.native.read().pending().is_some() {
                // Never leave a question waiting: the drawing is dropped and the boundary takes back every step.
                let _ = s.native.answer(PendingAnswer::Drop);
            }
            let sketch = landed?;
            let node = s.sketch_node(sketch)?;
            // QymCAD 0.2 names are unique: a default name another node holds already leaves the app's own name (a
            // name asked for is refused by the app in its words).
            let taken = s.native.read().doc().timeline().nodes().iter().any(|n| n.id != node && s.node_name(n.id.raw()) == requested);
            if given.is_some() || !taken {
                s.rename_sketch(node, &requested)?;
            }
            if scale_value != 1.0 {
                let entities = s.native.read().doc().sketch(sketch).expect("landed sketch").entities.ids().collect();
                let how = ItemTransform::Scale { about: Point2::ORIGIN, factor: scale_value };
                let op = TransformItems { sketch, entities, texts: Vec::new(), points: Vec::new(), how };
                s.edit(&OpRequest::Sketch(SketchOp::Transform(op)), "sketch_import", serde_json::Value::Null)?;
            }
            let sketch = node.raw();
            let detail = s.sketch_detail(sketch)?;
            let mut entities = BTreeMap::new();
            for entity in &detail.entities {
                let kind = if entity.kind == "ellipse_arc" { "ellipse" } else { entity.kind };
                *entities.entry(kind.to_string()).or_insert(0) += 1;
            }
            s.refresh_volumes();
            Ok(SketchImportResult {
                sketch,
                name: s.node_name(sketch),
                format,
                entities,
                contours: detail.summary.contours,
                skipped: left.skipped,
                invalid: left.invalid,
                redrawn: left.redrawn,
                scale: scale_value,
                unit_note: match format {
                    SketchImportFormat::Dxf => "DXF drawing units are interpreted as mm; $INSUNITS is not applied".into(),
                    SketchImportFormat::Svg => "SVG units use 25.4/96 mm per px; SVG Y is flipped to CAD-up".into(),
                },
                rebuild: s.current_rebuild(),
            })
        });
        drop(stage);
        result
    }

    /// Bring `staged` in through the import door and answer the app's question about its plane and part.
    fn land_drawing(&mut self, path: &Path, staged: &Path, seat: SeatAnswer) -> Result<qymcad_doc::Id<qymcad_doc::SketchRec>> {
        let (told, names) = {
            let read = self.native.read();
            (read.board().told(), ShownNames::of(&read.doc(), &|name| words().name(name)))
        };
        let request = FileRequest::Import(ImportRequest { from: ImportFrom::File(staged.to_owned()), names });
        let read = match self.native.file(request) {
            FileOutcome::Started(id) => Some(id),
            FileOutcome::Queued => None,
            FileOutcome::Refused(error) => return Err(file_error(path, words().say(&error.phrase()))),
            other => return Err(Error::Internal(format!("unexpected QymCAD import outcome: {other:?}"))),
        };
        let waited = if crate::session::faults::read_wait_fails() {
            Err(Error::Internal("QymCAD did not settle (test fault)".into()))
        } else {
            self.settle()
        };
        if let Err(error) = waited {
            // The read may still be running: let it go, so that its late result lands as nothing and asks nothing
            // (the app's "Cancel import", `drop_read`). A read that already landed asks now; the caller drops that.
            if let Some(id) = read {
                self.native.drop_read(id);
            }
            return Err(error);
        }
        let refusal = |s: &Self, fallback: &str| {
            let read = s.native.read();
            let said = read
                .board()
                .told_since(told)
                .filter(|entry| entry.notice.tone >= Tone::Refusal)
                .map(|entry| words().say(&entry.notice.phrase))
                .last();
            Error::Invalid(said.unwrap_or_else(|| fallback.to_owned()))
        };
        match self.native.read().pending().map(|pending| pending.question()) {
            Some(PendingQuestion::Seat) => {}
            Some(PendingQuestion::Scale(_)) => {
                return Err(Error::Internal("QymCAD asked for the units of a model, not the plane of a drawing".into()))
            }
            None => return Err(refusal(self, "QymCAD did not read the drawing")),
        }
        let health = self.measured_health();
        let outcome = self.native.answer(PendingAnswer::Seat(seat));
        self.settle()?;
        let made = match outcome {
            OpOutcome::Done { made, .. } => made,
            OpOutcome::Refused(error) => return Err(Error::Invalid(words().say(&error.phrase()))),
            other => return Err(Error::Internal(format!("unexpected QymCAD landing outcome: {other:?}"))),
        };
        self.check_health(&health)?;
        made.iter()
            .find_map(|id| if let AnyId::Sketch(id) = id { Some(*id) } else { None })
            .ok_or_else(|| Error::Internal("QymCAD did not land a sketch".into()))
    }
}

/// The bytes of the file asked for, refused past 16 MiB (0.1.1 texts). Read as `import_files::read_checked` reads: the
/// path is a regular file and no symbolic link before it is opened, the open neither follows a link nor waits on a
/// FIFO, and the file opened must be the one checked (device and inode); it is read with the limit.
fn read_source(path: &Path) -> Result<Vec<u8>> {
    use std::os::unix::fs::MetadataExt;
    let cannot = |e: std::io::Error| Error::Io(format!("cannot read sketch import source {}: {e}", path.display()));
    let not_a_file = || Error::Invalid(format!("sketch import source {} is not a regular file", path.display()));
    let before = std::fs::symlink_metadata(path).map_err(cannot)?;
    if before.file_type().is_symlink() {
        return Err(Error::Invalid(format!("sketch import source {} is a symbolic link", path.display())));
    }
    if !before.is_file() {
        return Err(not_a_file());
    }
    let file = crate::import_files::open_final(path).map_err(cannot)?;
    let meta = file.metadata().map_err(cannot)?;
    if !meta.is_file() || meta.dev() != before.dev() || meta.ino() != before.ino() {
        return Err(not_a_file());
    }
    let size = meta.len();
    let too_large = |size: u64| {
        Error::Invalid(format!("sketch import file is {size} bytes; the maximum supported size is {MAX_IMPORT_BYTES} bytes (16 MiB)"))
    };
    if size > MAX_IMPORT_BYTES {
        return Err(too_large(size));
    }
    let mut bytes = Vec::new();
    file.take(MAX_IMPORT_BYTES + 1).read_to_end(&mut bytes).map_err(cannot)?;
    if bytes.len() as u64 > MAX_IMPORT_BYTES {
        return Err(too_large(bytes.len() as u64));
    }
    Ok(bytes)
}
