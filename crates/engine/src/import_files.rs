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
    let file = open_final(path).map_err(cannot)?;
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

/// `O_NOFOLLOW | O_NONBLOCK` of the platform (std names no such constants and the engine takes no `libc`): the open
/// refuses a symbolic link in the last component and does not wait on a FIFO (D2-6, R4-6). On Linux `O_NOFOLLOW`
/// depends on the architecture (`asm-generic/fcntl.h` against `arch/arm64/include/uapi/asm/fcntl.h`); a platform not
/// listed here does not build, rather than open without the flags.
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
const NO_FOLLOW_NO_WAIT: i32 = 0x0100 | 0x0004;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const NO_FOLLOW_NO_WAIT: i32 = 0o400000 | 0o4000;
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const NO_FOLLOW_NO_WAIT: i32 = 0o100000 | 0o4000;
#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))
)))]
compile_error!("O_NOFOLLOW | O_NONBLOCK is not known for this platform: add its values to NO_FOLLOW_NO_WAIT");

/// Opens `path` for reading without following a symbolic link at its end and without waiting on a FIFO; the caller
/// checks the type and the size on the open file. The swap of a folder above it is not closed here (as in 0.1.1).
pub(crate) fn open_final(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).custom_flags(NO_FOLLOW_NO_WAIT).open(path)
}

/// The entity types of a STEP file whose external references the pinned OCCT follows while QymCAD 0.2 transfers the
/// file (`STEPConstruct_ExternRefs::LoadExternRefs` gathers exactly these, then `STEPCAFControl_Reader::Transfer` opens
/// each file they name with `ReadFile`, outside the checked path, its folder and its byte limit: D2-1, R4-1), with the
/// short names the reader also takes (`RWStepAP214_ReadWriteModule`).
const STEP_EXTERNAL_REFERENCES: [&str; 4] =
    ["APPLIED_DOCUMENT_REFERENCE", "APDCRF", "PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS", "PDWAD"];

/// The first entity type name in the STEP text `bytes` through which the app's reader would open another file, if any.
/// Fails closed: the name counts wherever it stands as a whole word, also inside a string or a comment. The reader's
/// own rules for where a string or a comment ends differ from any second reading of them, and a difference would let
/// a reference through; a file that only mentions such a name is refused with it.
pub(crate) fn step_external_reference(bytes: &[u8]) -> Option<&'static str> {
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut first: Option<(usize, &'static str)> = None;
    for kind in STEP_EXTERNAL_REFERENCES {
        let name = kind.as_bytes();
        let found = bytes.windows(name.len()).enumerate().find(|(at, window)| {
            window.eq_ignore_ascii_case(name)
                && (*at == 0 || !(bytes[at - 1].is_ascii_alphabetic() || bytes[at - 1] == b'_'))
                && bytes.get(at + name.len()).is_none_or(|next| !word(*next))
        });
        if let Some((at, _)) = found {
            if first.is_none_or(|(best, _)| at < best) {
                first = Some((at, kind));
            }
        }
    }
    first.map(|(_, kind)| kind)
}

/// Refuses a STEP file holding external references before the app reads it: QymCAD 0.2 offers no switch that keeps
/// its reader from opening the files they name (D2-1). `what` names the file in the refusal, `exit` says what to do.
pub(crate) fn refuse_step_external_references(bytes: &[u8], what: &str, exit: &str) -> Result<()> {
    match step_external_reference(bytes) {
        None => Ok(()),
        Some(kind) => Err(Error::Invalid(format!(
            "{what} holds external references ({kind}, counted wherever the name stands, a string or a comment too); external references are not read: QymCAD 0.2 would open the files they name itself, past the checked path, its folder and the byte limit; nothing was read, {exit}"
        ))),
    }
}

/// The side files a mesh names, for the app's reader: one name directly in the mesh's folder, a regular file and no
/// symbolic link, read once, all of them together within `room` bytes, counted each time a name is given. A name this refuses is told to the reader as
/// missing and the refusal is kept, so the import is refused even where the reader would skip the file (an OBJ's
/// materials).
pub(crate) struct GuardedSide<'a> {
    folder: &'a Path,
    room: Cell<u64>,
    refused: RefCell<Option<Error>>,
    /// The extensions a side file of this mesh may have (D2-8): `mtl` for an OBJ, `bin` for a glTF; and whether the
    /// mesh needs them (a glTF's buffers hold its geometry: one of another kind is refused, not skipped).
    kinds: &'static [&'static str],
    needed: bool,
    /// The bytes given for each name, so that a name read twice gives the reader and the document the same bytes.
    given: RefCell<std::collections::BTreeMap<String, Vec<u8>>>,
    /// Names the mesh gives that are no side file of its kind: not read.
    skipped: RefCell<Vec<String>>,
}

impl<'a> GuardedSide<'a> {
    pub(crate) fn new(folder: &'a Path, room: u64, kinds: &'static [&'static str], needed: bool) -> Self {
        let (given, skipped) = (RefCell::default(), RefCell::default());
        Self { folder, room: Cell::new(room), refused: RefCell::new(None), kinds, needed, given, skipped }
    }

    /// The names the mesh gave that were not read, each once.
    pub(crate) fn skipped(&self) -> Vec<String> {
        self.skipped.borrow().clone()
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
        // A name read again is given the same bytes, and charged again: the reader keeps each copy (a glTF naming one
        // buffer file many times holds it that many times, U5 F6).
        if let Some(bytes) = self.given.borrow().get(&written) {
            let Some(room) = self.room.get().checked_sub(bytes.len() as u64) else {
                return refuse("the mesh input byte limit counts its secondary files, each time they are named, and is exceeded".into());
            };
            self.room.set(room);
            return Ok(bytes.clone());
        }
        let kind = Path::new(&written).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        if !kind.is_some_and(|kind| self.kinds.contains(&kind.as_str())) {
            if self.needed {
                let kinds = self.kinds.iter().map(|k| format!(".{k}")).collect::<Vec<_>>().join(", ");
                return refuse(format!("a side file of this mesh is a {kinds} file"));
            }
            let mut skipped = self.skipped.borrow_mut();
            if !skipped.contains(&written) {
                skipped.push(written.clone());
            }
            return Err(missing);
        }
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
                self.given.borrow_mut().insert(written, bytes.clone());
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
    /// group, and drop any question left waiting afterwards. Returns what landed and the warnings the app said of this
    /// import on its board (the products of a model file that came in empty: D2-12).
    pub(crate) fn land_model(&mut self, path: &Path, staged: &Path, factor: f64) -> Result<(Vec<AnyId>, Vec<String>)> {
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
        let health = self.measured_health();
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
        let warned = self
            .native
            .read()
            .board()
            .told_since(told)
            .filter(|entry| entry.notice.tone == Tone::Warning)
            .map(|entry| words().say(&entry.notice.phrase))
            .collect();
        Ok((made, warned))
    }

    /// Wait for the import job: until the app asks its question (it shows the model landed at the factor it starts
    /// from as a preview gesture, whose revision is not the head's, so [`Self::settle`] would not end) or, with nothing
    /// asked, until the document settles. The 30 s are a limit on a wait without progress, not on the read: the session
    /// runs its jobs inline (`RunMode::Inline`), so the native read itself runs inside `file()` before this wait, and the
    /// server's own pre-read of a mesh (`read_mesh`, under the triangle and byte caps) runs before that; neither is cut
    /// short by a clock (D2-7).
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
        if name.chars().any(crate::rename::refused_in_name) {
            return Err(Error::Invalid(
                "object name must not contain Unicode control characters or characters that reorder or hide text".into(),
            ));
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

#[cfg(test)]
mod tests {
    use super::step_external_reference;

    /// D2-6 (R4-6): the open of the file read neither waits on a FIFO put in its place nor follows a link put there (the
    /// type is checked before the open, and a swap in between is the race this closes); it answers at once.
    #[test]
    fn the_open_neither_waits_on_a_fifo_nor_follows_a_link() {
        let dir = crate::test_scratch::path("d2-6-open");
        std::fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("swapped.step");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        let (sent, got) = std::sync::mpsc::channel();
        let at = fifo.clone();
        std::thread::spawn(move || sent.send(super::open_final(&at).map(|file| file.metadata().unwrap().is_file())));
        let opened = got.recv_timeout(std::time::Duration::from_secs(3)).expect("the open of a FIFO answers at once");
        assert!(!opened.unwrap_or(false), "a FIFO is no file");
        // Unblock an open left waiting (without the fix), so that the thread ends; a writer that finds no reader is
        // refused at once rather than waited for.
        {
            use std::os::unix::fs::OpenOptionsExt;
            let _ = std::fs::OpenOptions::new().write(true).custom_flags(super::NO_FOLLOW_NO_WAIT).open(&fifo);
        }
        let target = dir.join("target.step");
        std::fs::write(&target, "x").unwrap();
        let link = dir.join("link.step");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(super::open_final(&link).is_err(), "a link put in the file's place is not followed");
    }

    /// U5 F10: the flags are the platform's own (`libc` names them for each target; on Linux aarch64 `O_NOFOLLOW` is
    /// 0o100000, where 0o400000 is `O_LARGEFILE` and a link would be followed).
    #[test]
    fn the_open_flags_are_the_platforms_own() {
        assert_eq!(super::NO_FOLLOW_NO_WAIT, libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }

    /// D2-1: the names through which the reader opens another file are found in any spelling it takes and wherever
    /// they stand as whole words, strings and comments included (a second reading of where those end could be told
    /// apart from the reader's); longer names that only begin with them are not.
    #[test]
    fn external_references_are_told_by_the_entity_types_the_reader_follows() {
        let found = |text: &str| step_external_reference(text.as_bytes());
        assert_eq!(found("#90 = APPLIED_DOCUMENT_REFERENCE(#68,'',(#31));"), Some("APPLIED_DOCUMENT_REFERENCE"));
        assert_eq!(
            found("#74=PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS('1','',#70,#75,(#76));"),
            Some("PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS")
        );
        assert_eq!(
            found("#5=(PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS('1','',#70,#75,(#76)) X());"),
            Some("PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS")
        );
        assert_eq!(found("#9 = pdwad('1','',#70,#75,(#76));"), Some("PDWAD"));
        assert_eq!(found("#9 = APDCRF(#68,'',(#31));"), Some("APDCRF"));
        assert_eq!(found("#7 = PRODUCT('APPLIED_DOCUMENT_REFERENCE','it''s PDWAD','',(#8));"), Some("APPLIED_DOCUMENT_REFERENCE"));
        assert_eq!(
            found("/* APPLIED_DOCUMENT_REFERENCE */ #3 = DOCUMENT_FILE('x.stp','',$,#77,'',$);"),
            Some("APPLIED_DOCUMENT_REFERENCE")
        );
        assert_eq!(found("#24 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) ); #1 = X(1.E-07, \"0PDWAD\");"), Some("PDWAD"));
        // A string the reader ends where a second reading would not, and a stray double quote before the name.
        assert_eq!(found("#1 = X('a'',#2); #9 = APDCRF(#68,'',(#31)); #3 = X('b');"), Some("APDCRF"));
        assert_eq!(found("#1 = X(\"); #9 = PDWAD('1','',#70,#75,(#76));"), Some("PDWAD"));
        assert_eq!(found("#24 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) ); #1 = X(1.E-07);"), None);
        assert_eq!(found("#1 = EXTERNAL_SOURCE(IDENTIFIER('a.stp')); #2 = APPLIED_DOCUMENT_REFERENCE_X(#1);"), None);
    }
}
