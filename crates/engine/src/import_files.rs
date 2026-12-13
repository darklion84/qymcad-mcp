//! The import door for models (exact solids and mesh pieces). The server reads the file once, as a regular file within
//! a byte limit; a mesh is first read by the app's own reader (`qymcad_io::read_mesh`) with the server's caps and a
//! guard on the side files it names. Exactly those bytes are staged privately, the app reads the staged copy in its
//! import job (`FileRequest::Import`) and asks for the factor of the model (the session asks on every import,
//! `ImportAsk::Always`); the server answers from the tool's arguments and the model lands as one native step. Nothing is
//! left waiting: a question the server cannot answer is dropped and the call refused, and the call boundary takes back
//! every step.

use crate::error::{Error, Result};
use crate::files::{file_error, Scratch};
use crate::session::{words, Session};
use qymcad_doc::{AnyId, SideRec, ValueInput};
use qymcad_io::{FileRefusal, RelativeName, SideFiles, SideWhy};
use qymcad_ops::ImportScale;
use qymcad_phrase::{Said, Tone};
use qymcad_session::{
    ContextChange, FileOutcome, FileRequest, ImportFrom, ImportRequest, OpOutcome, PendingAnswer, PendingQuestion, ShownNames,
};
use qymcad_settings::{GeneralSettings, ImportAsk};
use std::cell::{Cell, RefCell};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// The bytes of `path`, a regular file (not a symbolic link) of at most `limit` bytes. The type is read without following
/// a link before the open, and the file opened must be that same file (device and inode), so a path swapped for a link
/// or a FIFO in between is refused; it is read with the limit. `label` names the input in the refusals.
pub(crate) fn read_checked(path: &Path, label: &str, limit: u64) -> Result<Vec<u8>> {
    let cannot = |e: std::io::Error| Error::Io(format!("cannot read {label} {}: {e}", path.display()));
    let too_large = |measured: String| Error::Invalid(format!("{label} byte limit is {limit}, measured {measured}"));
    let before = std::fs::symlink_metadata(path).map_err(cannot)?;
    if before.file_type().is_symlink() {
        return Err(Error::Invalid(format!("{label} is a symbolic link: {}", path.display())));
    }
    if !before.is_file() {
        return Err(Error::Invalid(format!("{label} is not a file: {}", path.display())));
    }
    if before.len() > limit {
        return Err(too_large(before.len().to_string()));
    }
    let file = std::fs::File::open(path).map_err(cannot)?;
    let after = file.metadata().map_err(cannot)?;
    if !after.is_file() || after.dev() != before.dev() || after.ino() != before.ino() {
        return Err(Error::Invalid(format!("{label} changed while it was opened: {}", path.display())));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(cannot)?;
    if bytes.len() as u64 > limit {
        return Err(too_large(format!("more than {limit}")));
    }
    if bytes.is_empty() {
        return Err(Error::Invalid(format!("{label} is empty")));
    }
    Ok(bytes)
}

/// The side files a mesh names, for the app's reader: one name directly in the mesh's folder, a regular file and no
/// symbolic link, read once, all of them together within `room` bytes. A name this refuses is told to the reader as
/// missing and the refusal is kept, so the import is refused even where the reader would skip the file (an OBJ's
/// materials).
pub(crate) struct GuardedSide<'a> {
    folder: &'a Path,
    room: Cell<u64>,
    refused: RefCell<Option<Error>>,
}

impl<'a> GuardedSide<'a> {
    pub(crate) fn new(folder: &'a Path, room: u64) -> Self {
        Self { folder, room: Cell::new(room), refused: RefCell::new(None) }
    }

    /// The first side file refused, if any.
    pub(crate) fn refused(&self) -> Option<Error> {
        self.refused.borrow().clone()
    }
}

impl SideFiles for GuardedSide<'_> {
    fn read(&self, name: &RelativeName) -> std::result::Result<Vec<u8>, FileRefusal> {
        let written = name.written();
        let missing = FileRefusal::SideFile { name: written.clone(), why: SideWhy::Missing };
        let refuse = |why: String| {
            self.refused.borrow_mut().get_or_insert(Error::Invalid(format!(
                "mesh input refers to `{written}`: {why}; a secondary file must be a regular file named directly in the mesh's folder"
            )));
            Err(missing.clone())
        };
        let [file] = name.parts() else { return refuse("in a subfolder".into()) };
        let path = self.folder.join(file);
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(missing),
            Err(error) => return refuse(error.to_string()),
            Ok(meta) if meta.file_type().is_symlink() => return refuse("a symbolic link".into()),
            Ok(meta) if !meta.is_file() => return refuse("not a regular file".into()),
            Ok(_) => {}
        }
        match read_checked(&path, "mesh input", self.room.get()) {
            Ok(bytes) => {
                self.room.set(self.room.get() - bytes.len() as u64);
                Ok(bytes)
            }
            Err(Error::Invalid(why)) if why.contains("byte limit") => {
                refuse("the mesh input byte limit counts its secondary files and is exceeded".into())
            }
            Err(error) => refuse(error.to_string()),
        }
    }
}

/// A private folder holding exactly the checked bytes under the file's own name, with the side files the reader read
/// beside it. A side file that names the mesh itself, or a second name one case-insensitive file system folds into the
/// first, is refused rather than written over checked bytes.
pub(crate) fn stage(session: &Session, path: &Path, bytes: &[u8], side: &[SideRec]) -> Result<(Scratch, PathBuf)> {
    use std::io::Write;
    let name = path.file_name().ok_or_else(|| Error::Invalid(format!("import path has no file name: {}", path.display())))?;
    let stage = Scratch::in_dir(session.scratch.path())?;
    let write_new = |target: &Path, data: &[u8], what: &str| -> Result<()> {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(target) {
            Ok(mut file) => file.write_all(data).map_err(|error| file_error(target, error)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                Err(Error::Invalid(format!("mesh input refers to `{what}`, which names the mesh itself or another referenced file")))
            }
            Err(error) => Err(file_error(target, error)),
        }
    };
    let main = stage.path().join(name);
    write_new(&main, bytes, &name.to_string_lossy())?;
    for file in side {
        write_new(&stage.path().join(&file.name), &file.bytes, &file.name)?;
    }
    Ok((stage, main))
}

impl Session {
    /// Bring the staged model in through the import door and answer the app's question about its factor; `path` is the
    /// file asked for, named in refusals. The active part stays the one worked in (QymCAD 0.2 enters the part a model
    /// lands as; the server keeps the 0.1.1 behaviour, where tools without `body` keep their part). Call inside an edit
    /// group, and drop any question left waiting afterwards.
    pub(crate) fn land_model(&mut self, path: &Path, staged: &Path, factor: f64) -> Result<Vec<AnyId>> {
        let (told, names, context) = {
            let read = self.native.read();
            (read.board().told(), ShownNames::of(&read.doc(), &|name| words().name(name)), read.context().clone())
        };
        let request = FileRequest::Import(ImportRequest { from: ImportFrom::File(staged.to_owned()), names });
        // The app asks the factor of this import, which the server answers from the tool's arguments; the setting is
        // the person's own again once the read has landed (it is read at landing, `qymcad-session/src/import.rs:521`).
        let general = self.native.read().general().clone();
        self.native.settings_changed(GeneralSettings { import_ask: ImportAsk::Always, ..general.clone() });
        let read = match self.native.file(request) {
            FileOutcome::Started(id) => Some(id),
            FileOutcome::Queued => None,
            FileOutcome::Refused(error) => {
                self.native.settings_changed(general);
                return Err(file_error(path, words().say(&error.phrase())));
            }
            other => {
                self.native.settings_changed(general);
                return Err(Error::Internal(format!("unexpected QymCAD import outcome: {other:?}")));
            }
        };
        let settled = self.settle_read();
        self.native.settings_changed(general);
        if let Err(error) = settled {
            // The read may still be running: let it go, so that its late result lands as nothing and asks nothing.
            if let Some(id) = read {
                self.native.drop_read(id);
            }
            return Err(error);
        }
        let said = |s: &Self| {
            s.native
                .read()
                .board()
                .told_since(told)
                .filter(|entry| entry.notice.tone >= Tone::Refusal)
                .map(|entry| words().say(&entry.notice.phrase))
                .last()
        };
        match self.native.read().pending().map(|pending| pending.question()) {
            Some(PendingQuestion::Scale(_)) => {}
            // An IGES file holding no solid is a drawing to QymCAD 0.2 (`qymcad-session/src/import.rs:329-334`).
            Some(PendingQuestion::Seat) => return Err(Error::Invalid("import contains no exact solids".into())),
            None => {
                let why = said(self).unwrap_or_else(|| "QymCAD did not read the model".into());
                return Err(Error::Invalid(format!("cannot read import source: {why}")));
            }
        }
        let health = self.health();
        let scale = if factor == 1.0 { ImportScale::AsFile } else { ImportScale::Factor(ValueInput::Literal(factor)) };
        let outcome = self.native.answer(PendingAnswer::Scale(scale));
        self.settle()?;
        let made = match outcome {
            OpOutcome::Done { made, .. } => made,
            OpOutcome::Refused(error) => return Err(Error::Invalid(words().say(&error.phrase()))),
            other => return Err(Error::Internal(format!("unexpected QymCAD landing outcome: {other:?}"))),
        };
        self.check_health(&health)?;
        if self.native.read().context() != &context {
            self.native.navigate(ContextChange::To(context));
        }
        Ok(made)
    }

    /// Wait for the import job: until the app asks its question (it shows the model landed at the factor it starts
    /// from as a preview gesture, whose revision is not the head's, so [`Self::settle`] would not end) or, with nothing
    /// asked, until the document settles.
    fn settle_read(&mut self) -> Result<()> {
        let inactivity = std::time::Duration::from_secs(30);
        let mut last_progress = std::time::Instant::now();
        let mut running = Vec::new();
        loop {
            let tick = self.native.tick(std::time::Instant::now());
            if tick.landed != 0 || tick.running != running {
                last_progress = std::time::Instant::now();
                running = tick.running;
            }
            let read = self.native.read();
            if running.is_empty() && tick.landed == 0 {
                if read.pending().is_some() {
                    return Ok(());
                }
                if read.derived().whole() && read.derived().for_doc() == Some(read.head().rev) {
                    return self.settle();
                }
            }
            if last_progress.elapsed() >= inactivity {
                return Err(Error::Internal("QymCAD did not finish reading the import".into()));
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Drop a question the app still asks, so that none outlives the call.
    pub(crate) fn drop_pending(&mut self) {
        if self.native.read().pending().is_some() {
            let _ = self.native.answer(PendingAnswer::Drop);
        }
    }

    /// The name rule of the old server for an object name (`check_object_name`): blank means the default; a name that
    /// reads as an id or has leading or trailing whitespace is refused.
    pub(crate) fn given_name(name: Option<&str>) -> Result<Option<&str>> {
        let Some(name) = name.filter(|name| !name.trim().is_empty()) else { return Ok(None) };
        if name.chars().any(char::is_control) {
            return Err(Error::Invalid("object name must not contain Unicode control characters".into()));
        }
        if name != name.trim() {
            return Err(Error::Invalid(format!("object name `{name}` must not have leading or trailing whitespace")));
        }
        if name.parse::<crate::Id>().is_ok() {
            return Err(Error::Invalid(format!("object name `{name}` is interpreted as an id; choose a nonnumeric name")));
        }
        Ok(Some(name))
    }
}
