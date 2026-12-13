//! Native open and staged save, with a separate user-facing path and lineage.

use crate::error::{Error, Result};
use crate::session::{words, Rebuild, Session};
use crate::NodeIssue;
use qymcad_doc::{FeatureCode, Id, IdAlloc, Node, Producer};
use qymcad_phrase::{Said, Tone};
use qymcad_session::{FileOutcome, FileRequest, UnsavedAnswer};
use std::collections::BTreeSet;
use std::fs;
use std::hash::{DefaultHasher, Hasher};
use std::io;
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub(crate) struct FileAssociation {
    path: Option<PathBuf>,
    lineage: Option<(Id<Node>, FeatureCode)>,
    upgrade_source: Option<UpgradeSource>,
    save_note: Option<String>,
}

struct UpgradeSource {
    opened_as: PathBuf,
    resolved: PathBuf,
    stamp: FileStamp,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    bytes: u64,
    hash: u64,
}

impl FileStamp {
    fn of(bytes: &[u8]) -> Self {
        let mut hasher = DefaultHasher::new();
        hasher.write(bytes);
        Self { bytes: bytes.len() as u64, hash: hasher.finish() }
    }

    fn matches(self, path: &Path) -> bool {
        crate::import_files::read_checked(path, "upgrade source", self.bytes).is_ok_and(|bytes| Self::of(&bytes) == self)
    }
}

pub(crate) struct Scratch(PathBuf);

const SCRATCH_PREFIX: &str = ".qymcad-mcp-";
const RECOVERY_PREFIX: &str = ".qymcad-mcp-recovery-";

impl Scratch {
    pub(crate) fn in_dir(parent: &Path) -> Result<Self> {
        Self::with_prefix(parent, SCRATCH_PREFIX)
    }

    fn with_prefix(parent: &Path, prefix: &str) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        builder.mode(0o700);
        loop {
            let suffix = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!("{prefix}{}-{suffix}", std::process::id()));
            match builder.create(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(file_error(&dir, error)),
            }
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// Keep the directory and what it holds: it is not removed.
    pub(crate) fn keep(self) {
        let _kept = std::mem::ManuallyDrop::new(self);
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn sweep_scratch(temp: &Path) {
    let Ok(entries) = fs::read_dir(temp) else { return };
    let candidates: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                return None;
            }
            let name = entry.file_name();
            let (pid, suffix) = name.to_str()?.strip_prefix(SCRATCH_PREFIX)?.split_once('-')?;
            if !pid.bytes().all(|byte| byte.is_ascii_digit()) || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let pid: u32 = pid.parse().ok()?;
            suffix.parse::<u64>().ok()?;
            (pid != 0 && pid != std::process::id()).then(|| (pid, entry.path()))
        })
        .collect();
    if candidates.is_empty() {
        return;
    }
    // Snapshot the process table after listing candidates. A failed or unreadable listing proves no PID is dead.
    let Ok(processes) = std::process::Command::new("/bin/ps").args(["-ax", "-o", "pid="]).output() else { return };
    if !processes.status.success() {
        return;
    }
    let Ok(list) = std::str::from_utf8(&processes.stdout) else { return };
    let Ok(live) = list.split_whitespace().map(str::parse).collect::<std::result::Result<BTreeSet<u32>, _>>() else { return };
    if !live.contains(&std::process::id()) {
        return;
    }
    for (pid, path) in candidates {
        if !live.contains(&pid) {
            let _ = fs::remove_dir_all(path);
        }
    }
}

/// The most bytes of a project `doc_open` reads (R7-1): QymCAD reads a project whole into memory, and the server
/// with it.
pub const MAX_DOCUMENT_BYTES: u64 = 1 << 30;

/// What a project may unpack to before the server or the app unpacks it (U3 F1): QymCAD 0.2 reads a document with a
/// limit of 4 GiB on each entry and none on their number or sum (`ReadLimits::STANDARD`), and keeps what it read in
/// memory. One entry holds at most 256 MiB (an embedded STEP is imported within 64 MiB), all of them together 2 GiB.
pub const MAX_DOCUMENT_ENTRY_BYTES: u64 = 256 << 20;
pub const MAX_DOCUMENT_UNPACKED_BYTES: u64 = 2 << 30;
pub const MAX_DOCUMENT_ENTRIES: usize = 65_536;

impl Session {
    /// Open directly for reading. A failed open leaves the caller's previous session intact. R7-1: the file is read
    /// once, within [`MAX_DOCUMENT_BYTES`], with no wait on a FIFO and no link followed at its end once resolved; those
    /// bytes are checked and QymCAD opens a private copy of exactly them, so a file changed after the check is not what
    /// the app reads. The document's path stays the one given.
    pub fn open(path: &Path) -> Result<(Self, Rebuild)> {
        let native_path = fs::canonicalize(path).map_err(|error| file_error(path, error))?;
        ordinary_file(&native_path)?;
        let bytes = crate::import_files::read_checked(&native_path, "document", MAX_DOCUMENT_BYTES)?;
        refuse_unpacking_past_limits(&native_path, &bytes)?;
        refuse_embedded_external_references(&native_path, &bytes)?;
        let mut session = Self::new_part()?;
        let snapshot = Scratch::in_dir(session.scratch.path())?;
        let copy = snapshot.path().join(native_path.file_name().unwrap_or("document.qcad".as_ref()));
        {
            use std::io::Write;
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&copy).map_err(|error| file_error(path, error))?;
            file.write_all(&bytes).map_err(|error| file_error(path, error))?;
        }
        let stamp = FileStamp::of(&bytes);
        drop(bytes);
        let told = session.native.read().board().told();
        session.file_job(FileRequest::Open(copy.clone()), &copy, path, told)?;
        drop(snapshot);
        let notes: Vec<_> = session
            .native
            .read()
            .board()
            .told_since(told)
            .filter(|told| matches!(told.notice.phrase.key.text(), "upgrade-brought" | "upgrade-brought-left-out"))
            .map(|told| words().say(&told.notice.phrase))
            .collect();
        let upgraded = !notes.is_empty();
        session.association.path = Some(path.to_owned());
        session.association.lineage = session.first_body_feature();
        session.association.upgrade_source = upgraded.then(|| UpgradeSource { opened_as: path.to_owned(), resolved: native_path, stamp });
        session.refresh_volumes();
        session.observe_feature_results(false);
        let mut report = session.current_rebuild();
        if upgraded {
            report.warnings.extend(session.points_on_no_curve());
        }
        for note in notes {
            if !report.notes.contains(&note) {
                report.notes.push(note);
            }
        }
        Ok((session, report))
    }

    /// F-075: QymCAD 0.2 brings a QymCAD 0.1.0 file up without the splines of its old records and says only the
    /// general format note; their nodes stay as points on no curve. Per sketch of an upgraded file, the drawn points
    /// that stand on no curve and are tied by nothing, as the 0.1.1 server warned.
    fn points_on_no_curve(&self) -> Vec<NodeIssue> {
        let read = self.native.read();
        let doc = read.doc();
        doc.timeline()
            .in_order()
            .filter_map(|node| match node.kind {
                qymcad_doc::FeatureKind::Sketch(id) => Some((node.id, doc.sketch(id)?)),
                _ => None,
            })
            .filter_map(|(node, rec)| {
                let loose = rec
                    .points
                    .iter()
                    .filter(|point| point.made == qymcad_doc::PointMade::Drawn && !rec.frame.holds(point.id))
                    .filter(|point| !rec.entities.iter().any(|entity| entity.kind.points().contains(&point.id)))
                    .filter(|point| !rec.constraints.iter().any(|row| row.kind.ties_point(point.id)))
                    .count();
                (loose >= 2).then(|| NodeIssue {
                    node: node.raw(),
                    name: self.native_node_name(node),
                    message: format!(
                        "{loose} points of this sketch stand on no curve and are tied by nothing after the file was brought to the new format; a guess, not a finding: in a file saved by QymCAD 0.1.0 such points can be the nodes of its splines, since QymCAD 0.2 does not read the splines of a QymCAD 0.1.0 file and keeps only their points (F-075); if a spline is missing here, draw it again with sketch_add spline and save to a new path to keep the original file"
                    ),
                })
            })
            .collect()
    }

    pub fn path(&self) -> Option<&Path> {
        self.association.path.as_deref()
    }

    pub fn save_note(&self) -> Option<&str> {
        self.association.save_note.as_deref()
    }

    fn first_body_feature(&self) -> Option<(Id<Node>, FeatureCode)> {
        self.native.read().doc().timeline().in_order().find_map(|node| node.kind.code().makes_body().then_some((node.id, node.kind.code())))
    }

    /// Run a native file request on `path` to its end; a refusal names `named`.
    fn file_job(&mut self, request: FileRequest, path: &Path, named: &Path, told: u64) -> Result<()> {
        let opening = matches!(request, FileRequest::Open(_));
        let before = self.native.read();
        let replaced = before.replaced();
        let key = before.head().key;
        let mut outcome = self.native.file(request);
        if matches!(outcome, FileOutcome::Asking(_)) {
            outcome = self.native.unsaved(UnsavedAnswer::Discard);
        }
        match outcome {
            FileOutcome::Started(_) => {}
            FileOutcome::Refused(error) => return Err(file_error(named, words().say(&error.phrase()))),
            other => return Err(Error::Internal(format!("unexpected QymCAD file outcome: {other:?}"))),
        }
        self.settle()?;
        let read = self.native.read();
        let completed = if opening { read.replaced() != replaced } else { read.file().saved.key() == Some(key) && path.is_file() };
        if read.file().path.as_deref() == Some(path) && completed {
            return Ok(());
        }
        let message = read
            .board()
            .told_since(told)
            .filter(|told| told.notice.tone >= Tone::Refusal)
            .map(|told| words().say(&told.notice.phrase))
            .last()
            .unwrap_or_else(|| "QymCAD did not complete the file operation".into());
        Err(file_error(named, message))
    }

    /// Save a native project into private staging, then publish it with the user's overwrite policy.
    pub fn save_with_overwrite(&mut self, path: Option<&Path>, allow_empty: bool, overwrite: bool) -> Result<PathBuf> {
        self.association.save_note = None;
        self.settle()?;
        let target = path.or(self.path()).ok_or_else(|| Error::Invalid("the document has no file yet; give a path".into()))?.to_owned();
        let s = target.to_str().ok_or_else(|| Error::Invalid(format!("path is not UTF-8: {}", target.display())))?;
        let upgrade = self
            .association
            .upgrade_source
            .as_ref()
            .filter(|source| {
                target == source.opened_as
                    || target == source.resolved
                    || fs::canonicalize(&target).is_ok_and(|path| path == source.resolved)
            })
            .map(|source| source.stamp);
        let metadata = ordinary_file(&target)?;
        let existing = metadata.is_some();
        if upgrade.is_some_and(|stamp| metadata.is_some_and(|file| file.len() != stamp.bytes)) {
            return Err(upgrade_source_changed(&target));
        }
        if self.history_is_broken() && (path.is_none() || existing) {
            return Err(Error::Internal("native history is out of sync; use a new path for a recovery save".into()));
        }
        let empty = self.native.read().derived().bodies().values().all(|body| body.consumed_by.is_some());
        if empty && existing && !allow_empty {
            // Read the existing project through the same file door, with no user-file writes or autosave recovery.
            let (stored, report) =
                Self::open(&target).map_err(|error| Error::Io(format!("cannot inspect existing document {s}: {error}")))?;
            if !stored.native.read().derived().bodies().is_empty() {
                return Err(Error::Invalid(format!(
                    "document has no bodies; refusing to overwrite {}, which has bodies; set allow_empty=true to replace it",
                    target.display()
                )));
            }
            if !self.has_authored_content() && stored.has_authored_content() {
                return Err(Error::Invalid(format!(
                    "document is empty; refusing to overwrite {s}, which has authored content; set allow_empty=true to replace it"
                )));
            }
            if !report.errors.is_empty()
                || stored.native.read().faults().iter().any(|row| row.notice.phrase.key.text() == "upgrade-brought-left-out")
            {
                return Err(Error::Invalid(format!(
                    "could not establish that {} has no stored bodies; set allow_empty=true to replace it",
                    target.display()
                )));
            }
        }
        if path.is_none() && !overwrite && !(allow_empty && empty) {
            if let Some((id, kind)) = self.association.lineage {
                let read = self.native.read();
                if !read.doc().node(id).is_some_and(|node| node.kind.code() == kind) {
                    return Err(Error::Invalid(format!(
                        "this is a different model from the one last loaded or saved at {}; give a path or set overwrite=true to replace it",
                        target.display()
                    )));
                }
            }
        }

        let staging = Scratch::in_dir(self.scratch.path())?;
        let staged = staging.path().join("document.qcad");
        let told = self.native.read().board().told();
        self.file_job(FileRequest::SaveAs(staged.clone()), &staged, &staged, told)?;
        let archive = upgrade.filter(|_| existing).map(|stamp| (backup_path(&target, ".pre-0.2.bak"), stamp));
        publish(&staged, &target, existing, archive.as_ref().map(|(original, stamp)| (original.as_path(), *stamp)))?;
        self.association.path = Some(target.clone());
        self.association.lineage = self.first_body_feature();
        if upgrade.is_some() {
            self.association.upgrade_source = None;
        }
        if let Some((original, _)) = archive {
            self.association.save_note =
                Some(format!("Saved in QymCAD 0.2 format. The original 0.1.x file is preserved at {}.", original.display()));
        }
        Ok(target)
    }

    fn has_authored_content(&self) -> bool {
        let read = self.native.read();
        let file = qymcad_doc::to_file(&read.head().doc, &Producer { build: String::new() }, &IdAlloc::past(1, None));
        // QymCAD's count excludes the root assembly. A new part has one child part and no other records.
        qymcad_io::content_weight(&file).records > 1
            || file.components.items.len() != 2
            || !file.body_marks.is_empty()
            || file.colours != qymcad_doc::Colours::default()
            || !file.sections.is_empty()
            || [&file.meta.title, &file.meta.author, &file.meta.version, &file.meta.comment].iter().any(|text| !text.is_empty())
            || file.settings != qymcad_doc::DocSettings::FACTORY
            || file.components.items.values().any(|item| {
                let root = item.id == file.components.root;
                let kind = if root { qymcad_doc::ComponentKind::Assembly } else { qymcad_doc::ComponentKind::Part };
                let grounding = if root { qymcad_doc::Grounding::Grounded } else { qymcad_doc::Grounding::Free };
                item.kind != kind
                    || item.grounding != grounding
                    || matches!(item.name, qymcad_doc::Name::Given(_))
                    || item.placement != qymcad_math::Placement::IDENTITY
                    || item.visibility != qymcad_doc::Visibility::Shown
                    || !item.context_hidden.is_empty()
            })
    }
}

/// The most end of central directory records in an archive: an honest one has one; the zip library reads the
/// directory once for each it finds until one fits.
pub(crate) const MAX_ZIP_END_RECORDS: usize = 64;

/// Whether the zip directory in `bytes` holds at most `most` entries, as far as the zip library would reserve room for
/// them before reading one (R11-3, S3-2, S4-3): the records of the central directory are counted by their signatures
/// anywhere in the bytes, and every ZIP64 end record anywhere is held to `most` in both its counts (entries on this
/// disk at offset 24, in all at offset 32; which record the library takes is not guessed), and the end records
/// themselves to [`MAX_ZIP_END_RECORDS`]. Fail closed: a stored entry holding such bytes counts as well. `Err` says
/// why, for `whose` ("a document").
pub(crate) fn zip_directory_within(bytes: &[u8], most: usize, whose: &str) -> std::result::Result<(), String> {
    let records = bytes.windows(4).filter(|window| *window == b"PK\x01\x02").count();
    if records > most {
        return Err(format!("has {records} central directory records, more than the {most} {whose} may have"));
    }
    // The zip library tries each end record it finds, last first, and reads the directory again for each (R14).
    let ends = bytes.windows(4).filter(|window| *window == b"PK\x05\x06").count();
    if ends > MAX_ZIP_END_RECORDS {
        return Err(format!("has {ends} end of central directory records, more than the {MAX_ZIP_END_RECORDS} an archive may have"));
    }
    for (at, _) in bytes.windows(4).enumerate().filter(|(_, window)| *window == b"PK\x06\x06") {
        let declared =
            |offset: usize| bytes.get(at + offset..at + offset + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap_or_default()));
        for count in [declared(24), declared(32)].into_iter().flatten() {
            if count > most as u64 {
                return Err(format!("declares {count} entries in a ZIP64 end record, more than the {most} {whose} may have"));
            }
        }
    }
    Ok(())
}

/// U3 F1: a document whose entries unpack past [`MAX_DOCUMENT_ENTRY_BYTES`] each or [`MAX_DOCUMENT_UNPACKED_BYTES`]
/// together, or that has more than [`MAX_DOCUMENT_ENTRIES`] entries, is refused before anything keeps what it unpacks.
/// Every entry is unpacked once and counted, not kept: the app's reader drops a cache entry it cannot read rather than
/// refusing the file, so its own limits do not hold for those. A file that is no zip is left to the app to refuse, and
/// so is an entry the zip library cannot open (the app's reader, the same library, cannot either).
/// The records of the central directory are counted in the bytes first (R11-3): the zip library reserves and reads
/// the whole directory before `len`, which counts each name once, so a directory of many records of one name passed.
/// The count is of signatures anywhere in the bytes, a stored entry's content included (fail closed), and so are the
/// entry counts a ZIP64 end record declares (S3-2).
fn refuse_unpacking_past_limits(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Read;
    let refuse = |why: String| Err(Error::Invalid(format!("{} {why}; the file was not opened", path.display())));
    if let Err(why) = zip_directory_within(bytes, MAX_DOCUMENT_ENTRIES, "a document") {
        return refuse(why);
    }
    let Ok(mut zip) = zip::ZipArchive::new(io::Cursor::new(bytes)) else { return Ok(()) };
    if zip.len() > MAX_DOCUMENT_ENTRIES {
        return refuse(format!("has {} entries, more than the {MAX_DOCUMENT_ENTRIES} a document may have", zip.len()));
    }
    let (mut total, mut buffer) = (0u64, vec![0u8; 64 * 1024]);
    for index in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(index) else { continue };
        let mut size = 0u64;
        while let Ok(read @ 1..) = entry.read(&mut buffer) {
            size += read as u64;
            total += read as u64;
            if size > MAX_DOCUMENT_ENTRY_BYTES {
                return refuse(format!(
                    "has an entry `{}` that unpacks past {MAX_DOCUMENT_ENTRY_BYTES} bytes (256 MiB), the most a document entry may hold",
                    entry.name()
                ));
            }
            if total > MAX_DOCUMENT_UNPACKED_BYTES {
                return refuse(format!("unpacks past {MAX_DOCUMENT_UNPACKED_BYTES} bytes (2 GiB) in all, the most a document may hold"));
            }
        }
    }
    Ok(())
}

/// D2-1: a document whose embedded STEP holds external references is refused before the app opens it. A rebuild
/// reads an embedded original again (a document opened without a cache it takes: one written by another build), and
/// its reader then opens the files the references name. The bundle is read with the server's entry limit; a file that
/// is no bundle, or one the reader refuses for another reason, is left to the app to refuse in its words.
fn refuse_embedded_external_references(path: &Path, bytes: &[u8]) -> Result<()> {
    let limits =
        qymcad_io::ReadLimits { entry: qymcad_io::ByteLimit { most: MAX_DOCUMENT_ENTRY_BYTES }, ..qymcad_io::ReadLimits::STANDARD };
    let bundle = match qymcad_io::read_bundle(bytes, &limits) {
        Ok(bundle) => bundle,
        Err(qymcad_io::FileRefusal::TooMany { limit, .. }) => {
            return Err(Error::Invalid(format!(
                "{} has an entry that unpacks past {limit} bytes, the most a document entry may hold; the file was not opened",
                path.display()
            )))
        }
        Err(_) => return Ok(()),
    };
    for source in bundle.document.sources.values() {
        if qymcad_io::format_of_extension(&source.extension).is_some_and(|format| format.id == qymcad_io::FormatId::Step) {
            crate::import_files::refuse_step_external_references(
                &source.bytes,
                &format!("{}: its embedded STEP `{}`", path.display(), source.file_name),
                "the file was not opened; open it in the QymCAD app, delete that import and import the parts from one STEP file that holds them",
            )?;
        }
    }
    Ok(())
}

pub(crate) fn ordinary_file(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(meta)),
        Ok(_) => Err(Error::Invalid(format!("{} is a symbolic link or is not a regular file", path.display()))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(file_error(path, error)),
    }
}

fn backup_path(target: &Path, suffix: &str) -> PathBuf {
    let mut name = target.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn upgrade_source_changed(target: &Path) -> Error {
    file_error(target, "the legacy file changed since it was opened; save to a different path to keep both versions")
}

/// Whether the migration archive already holds the original, refusing a different file.
fn matching_archive(path: &Path, stamp: FileStamp) -> Result<bool> {
    let exists = ordinary_file(path)?.is_some();
    if exists && !stamp.matches(path) {
        return Err(file_error(path, "the .pre-0.2.bak already holds a different original; move it away or save to a different path"));
    }
    Ok(exists)
}

/// Publish a saved document at `target`, keeping the file it replaces as `.bak` and, on the first save of a 0.1.x
/// file, the original as `.pre-0.2.bak`. Stage all file contents beside the target before touching the backups.
/// A failed publication puts `.bak` back and takes the new `.pre-0.2.bak` away (D3-12). Should the undoing fail
/// too, the error names the remaining changes and the location of the previous backup (R7-5).
fn publish(staged: &Path, target: &Path, existing: bool, upgrade: Option<(&Path, FileStamp)>) -> Result<()> {
    let metadata = ordinary_file(target)?;
    if metadata.is_some() != existing {
        return Err(file_error(target, "save target appeared or disappeared during staging"));
    }
    if let Some(metadata) = metadata {
        fs::set_permissions(staged, metadata.permissions()).map_err(|error| file_error(staged, error))?;
    }
    let parent = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let dir = Scratch::in_dir(parent)?;
    let new = dir.path().join("document.qcad");
    publish_staged(staged, &new, Some(&dir))?;
    let mut backup = None;
    let mut preserved = None;
    if existing {
        let bak = backup_path(target, ".bak");
        ordinary_file(&bak)?;
        let previous = dir.path().join("previous.qcad");
        fs::copy(target, &previous).map_err(|error| file_error(target, error))?;
        if let Some((original, stamp)) = upgrade {
            // Check the very bytes that will become both backups, before changing either public name.
            if !stamp.matches(&previous) {
                return Err(upgrade_source_changed(target));
            }
            if !matching_archive(original, stamp)? {
                let copy = dir.path().join("pre-0.2.qcad");
                fs::copy(&previous, &copy).map_err(|error| file_error(original, error))?;
                preserved = Some((copy, original, stamp));
            }
        }
        backup = Some((previous, bak));
    }
    // Every change to a backup name is undone if a later step fails, and every step of the undoing is checked.
    let mut done = Done::default();
    if let Some((copy, original, stamp)) = preserved {
        match fs::hard_link(copy, original) {
            Ok(()) => done.linked = Some(original.to_owned()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                if !matching_archive(original, stamp)? {
                    return Err(file_error(original, "the migration backup disappeared during publication; try saving again"));
                }
            }
            Err(error) => return Err(file_error(original, error)),
        }
    }
    if let Some((previous, bak)) = &backup {
        let held = match ordinary_file(bak) {
            Ok(held) => held,
            Err(error) => return Err(done.undo(error)),
        };
        if held.is_some() {
            // Once moved, the previous backup must survive even a failed rollback followed by startup cleanup.
            let recovery = match Scratch::with_prefix(parent, RECOVERY_PREFIX) {
                Ok(recovery) => recovery,
                Err(error) => return Err(done.undo(error)),
            };
            if let Err(error) = fs::rename(bak, recovery.path().join("old.bak")) {
                return Err(done.undo(file_error(bak, error)));
            }
            done.aside = Some((recovery, bak.clone()));
        }
        if let Err(error) = fs::rename(previous, bak) {
            return Err(done.undo(file_error(bak, error)));
        }
        if done.aside.is_none() {
            done.placed = Some(bak.clone());
        }
    }
    if let Err(error) = fs::rename(&new, target) {
        return Err(done.undo(file_error(target, error)));
    }
    Ok(())
}

/// The steps of a [`publish`] taken so far, to undo when a later one fails.
#[derive(Default)]
struct Done {
    /// The `.pre-0.2.bak` this save linked.
    linked: Option<PathBuf>,
    /// The `.bak` there was, moved into the directory beside the target, and where it stood.
    aside: Option<(Scratch, PathBuf)>,
    /// The `.bak` this save made where there was none.
    placed: Option<PathBuf>,
}

impl Done {
    /// Undo every step, each checked: `error` alone when all are undone. A step that cannot be undone is told beside
    /// it, and the previous `.bak` that cannot be put back is kept, with the directory beside the target holding it,
    /// and its path is told.
    fn undo(self, error: Error) -> Error {
        let mut failed = Vec::new();
        if let Some((recovery, bak)) = self.aside {
            let aside = recovery.path().join("old.bak");
            if let Err(why) = undo_step(|| fs::rename(&aside, &bak)) {
                failed.push(format!("the previous {} could not be put back ({why}); it is kept at {}", bak.display(), aside.display()));
                recovery.keep();
            }
        }
        for made in [&self.placed, &self.linked].into_iter().flatten() {
            if let Err(why) = undo_step(|| fs::remove_file(made)) {
                failed.push(format!("{} was made by this save and could not be removed ({why})", made.display()));
            }
        }
        if failed.is_empty() {
            return error;
        }
        let error = match error {
            Error::Io(said) => said,
            other => other.to_string(),
        };
        Error::Io(format!("{error}; undoing the save failed too: {}", failed.join("; ")))
    }
}

/// One step of undoing a publish.
fn undo_step(step: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    #[cfg(test)]
    if FAIL_UNDO.with(|flag| flag.get()) {
        return Err(io::Error::other("injected undo failure"));
    }
    step()
}

#[cfg(test)]
thread_local! {
    /// Fails every step of undoing a publish: the test of a restoration that fails itself.
    static FAIL_UNDO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn publish_staged(staged: &Path, target: &Path, sibling_dir: Option<&Scratch>) -> Result<()> {
    match fs::rename(staged, target) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            let parent = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let owned;
            let dir = match sibling_dir {
                Some(dir) => dir,
                None => {
                    owned = Scratch::in_dir(parent)?;
                    &owned
                }
            };
            let sibling = dir.path().join("publish");
            fs::copy(staged, &sibling).map_err(|error| file_error(target, error))?;
            fs::rename(sibling, target).map_err(|error| file_error(target, error))
        }
        Err(error) => Err(file_error(target, error)),
    }
}

pub(crate) fn file_error(path: &Path, error: impl std::fmt::Display) -> Error {
    Error::Io(format!("{}: {error}", path.display()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// R14: the zip library reads the directory again for every end record it finds, so their number is held too; a
    /// stored entry holding such bytes counts as well (fail closed).
    #[test]
    fn end_records_of_an_archive_are_counted() {
        let ends = |n: usize| b"PK\x05\x06".repeat(n);
        assert!(zip_directory_within(&ends(MAX_ZIP_END_RECORDS), 65_536, "a document").is_ok());
        let why = zip_directory_within(&ends(MAX_ZIP_END_RECORDS + 1), 65_536, "a document").unwrap_err();
        assert!(why.contains("has 65 end of central directory records, more than the 64 an archive may have"), "{why}");
    }

    /// Round D3 (D3-12): a save that cannot write the document leaves the document, `.bak` and `.pre-0.2.bak` as they
    /// were, and nothing beside them. A staged directory in place of the staged file makes the last rename onto the
    /// document fail, after the backups are prepared (the old order had already replaced both by then); a missing
    /// staged file fails before anything.
    #[test]
    fn a_save_that_fails_changes_no_backup() {
        let root = Scratch::in_dir(&std::env::temp_dir()).unwrap();
        let target = root.path().join("part.qcad");
        let bak = backup_path(&target, ".bak");
        let original = backup_path(&target, ".pre-0.2.bak");
        fs::write(&target, b"current").unwrap();
        fs::write(&bak, b"older").unwrap();
        let listing = || {
            let mut names: Vec<_> = fs::read_dir(root.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
            names.sort();
            names
        };
        let before = listing();
        let elsewhere = Scratch::in_dir(&std::env::temp_dir()).unwrap();
        let not_a_file = elsewhere.path().join("staged.qcad");
        fs::create_dir(&not_a_file).unwrap();
        for staged in [elsewhere.path().join("never-staged.qcad"), not_a_file] {
            assert!(publish(&staged, &target, true, Some((&original, FileStamp::of(b"current")))).is_err());
            assert_eq!(fs::read(&target).unwrap(), b"current");
            assert_eq!(fs::read(&bak).unwrap(), b"older");
            assert!(!original.exists(), "no .pre-0.2.bak without the document");
            assert_eq!(listing(), before);
        }
        // The same save with the file staged writes all three.
        let staged = root.path().join("staged.qcad");
        fs::write(&staged, b"new").unwrap();
        publish(&staged, &target, true, Some((&original, FileStamp::of(b"current")))).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(fs::read(&bak).unwrap(), b"current");
        assert_eq!(fs::read(&original).unwrap(), b"current");
    }

    /// R7-5: a save whose last rename fails and whose undoing fails too says so, names the backup left changed and keeps
    /// the previous `.bak` where it says, instead of removing it with the directory beside the target. Without a
    /// previous `.bak`, the `.bak` made and not removed is named.
    #[test]
    fn a_save_whose_undoing_fails_keeps_the_previous_backup_and_says_where() {
        let root = Scratch::in_dir(&std::env::temp_dir()).unwrap();
        let target = root.path().join("part.qcad");
        let bak = backup_path(&target, ".bak");
        let original = backup_path(&target, ".pre-0.2.bak");
        fs::write(&target, b"current").unwrap();
        fs::write(&bak, b"older").unwrap();
        let elsewhere = Scratch::in_dir(&std::env::temp_dir()).unwrap();
        let not_a_file = elsewhere.path().join("staged.qcad");
        fs::create_dir(&not_a_file).unwrap();
        FAIL_UNDO.with(|flag| flag.set(true));
        let error = publish(&not_a_file, &target, true, Some((&original, FileStamp::of(b"current")))).unwrap_err().to_string();
        FAIL_UNDO.with(|flag| flag.set(false));
        assert!(error.contains("undoing the save failed too"), "{error}");
        assert_eq!(fs::read(&target).unwrap(), b"current", "the document is not written");
        let kept = error.split("it is kept at ").nth(1).unwrap().split(&[';', ')'][..]).next().unwrap().trim();
        assert_eq!(fs::read(kept).unwrap(), b"older", "{error}");
        assert!(error.contains(&format!("{} was made by this save", original.display())), "{error}");
        // without a .bak before, the one made is named
        fs::remove_file(&bak).unwrap();
        fs::remove_file(&original).unwrap();
        fs::create_dir(&not_a_file).unwrap();
        FAIL_UNDO.with(|flag| flag.set(true));
        let error = publish(&not_a_file, &target, true, None).unwrap_err().to_string();
        FAIL_UNDO.with(|flag| flag.set(false));
        assert!(error.contains(&format!("{} was made by this save", bak.display())), "{error}");
        assert!(!error.contains("kept at"), "{error}");
        assert_eq!(fs::read(&target).unwrap(), b"current");
        fs::remove_dir_all(std::path::Path::new(kept).parent().unwrap()).unwrap();
    }

    #[test]
    fn r8_2_the_previous_backup_survives_startup_sweep_after_failed_undo() {
        let root = Scratch::in_dir(&std::env::temp_dir()).unwrap();
        let target = root.path().join("part.qcad");
        fs::write(&target, b"current").unwrap();
        fs::write(backup_path(&target, ".bak"), b"older").unwrap();
        let elsewhere = Scratch::in_dir(&std::env::temp_dir()).unwrap();
        let not_a_file = elsewhere.path().join("staged.qcad");
        fs::create_dir(&not_a_file).unwrap();
        FAIL_UNDO.with(|flag| flag.set(true));
        let error = publish(&not_a_file, &target, true, None).unwrap_err().to_string();
        FAIL_UNDO.with(|flag| flag.set(false));

        let kept = Path::new(error.split_once("it is kept at ").unwrap().1);
        assert_eq!(fs::read(kept).unwrap(), b"older", "{error}");
        let directory = kept.parent().unwrap();
        let name = directory.file_name().unwrap().to_str().unwrap();
        // Simulate the prior process's exit without depending on PID reuse.
        let dead = root.path().join(name.replacen(&std::process::id().to_string(), "4294967295", 1));
        assert_ne!(dead, directory);
        fs::rename(directory, &dead).unwrap();
        let stale = root.path().join(".qymcad-mcp-4294967295-999");
        fs::create_dir(&stale).unwrap();
        sweep_scratch(root.path());
        assert!(!stale.exists(), "startup sweep actually ran");
        assert_eq!(fs::read(dead.join(kept.file_name().unwrap())).unwrap(), b"older", "{error}");
    }

    /// R7-1: QymCAD opens a private copy of the bytes the server read and checked, not the user's path again, and the
    /// document's path stays the one given.
    #[test]
    fn the_app_opens_a_private_copy_of_the_bytes_checked() {
        let root = Scratch::in_dir(&std::env::temp_dir()).unwrap();
        let target = root.path().join("part.qcad");
        let mut s = Session::new_part().unwrap();
        let sketch = s.sketch_create(&crate::PlaneRef::Base(crate::BaseName::XY), None).unwrap();
        s.sketch_rectangle(sketch, &serde_json::from_value(serde_json::json!({"w":2,"h":3})).unwrap()).unwrap();
        s.extrude(&serde_json::from_value(serde_json::json!({"sketch":sketch,"height":4,"op":"new_body"})).unwrap()).unwrap();
        s.save_with_overwrite(Some(&target), false, false).unwrap();
        let (opened, _) = Session::open(&target).unwrap();
        let native = opened.native.read().file().path.clone().unwrap();
        assert_ne!(native, fs::canonicalize(&target).unwrap());
        assert!(native.starts_with(opened.scratch.path()), "{native:?}");
        assert!(!native.exists(), "the copy is gone once opened: {native:?}");
        assert_eq!(opened.path(), Some(target.as_path()));
        assert_eq!(opened.result_bodies().len(), 1);
    }

    #[test]
    fn scratch_sweep_is_limited_to_matching_directories_of_dead_processes() {
        let root = Scratch::in_dir(&std::env::temp_dir()).unwrap();
        let dead = root.path().join(".qymcad-mcp-4294967295-61");
        let live = root.path().join(".qymcad-mcp-1-0");
        let own = root.path().join(format!(".qymcad-mcp-{}-0", std::process::id()));
        let other = root.path().join(".qymcad-mcp-4294967295-not-an-id");
        let link = root.path().join(".qymcad-mcp-4294967295-62");
        for path in [&dead, &live, &own, &other] {
            fs::create_dir(path).unwrap();
        }
        fs::write(dead.join("left-behind"), b"staged").unwrap();
        std::os::unix::fs::symlink(&other, &link).unwrap();
        sweep_scratch(root.path());
        assert!(!dead.exists());
        for path in [live, own, other, link] {
            assert!(path.exists(), "preserve {path:?}");
        }
    }
}
