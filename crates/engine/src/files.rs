//! Native open and staged save, with a separate user-facing path and lineage.

use crate::error::{Error, Result};
use crate::session::{words, Rebuild, Session};
use crate::NodeIssue;
use qymcad_doc::{FeatureCode, Id, IdAlloc, Node, Producer};
use qymcad_phrase::{Said, Tone};
use qymcad_session::{FileOutcome, FileRequest, UnsavedAnswer};
use std::collections::BTreeSet;
use std::fs;
use std::io;
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub(crate) struct FileAssociation {
    path: Option<PathBuf>,
    lineage: Option<(Id<Node>, FeatureCode)>,
    upgrade_source: Option<PathBuf>,
    save_note: Option<String>,
}

pub(crate) struct Scratch(PathBuf);

const SCRATCH_PREFIX: &str = ".qymcad-mcp-";

impl Scratch {
    pub(crate) fn in_dir(parent: &Path) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        builder.mode(0o700);
        loop {
            let suffix = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!("{SCRATCH_PREFIX}{}-{suffix}", std::process::id()));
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

impl Session {
    /// Open directly for reading. A failed open leaves the caller's previous session intact.
    pub fn open(path: &Path) -> Result<(Self, Rebuild)> {
        let native_path = fs::canonicalize(path).map_err(|error| file_error(path, error))?;
        ordinary_file(&native_path)?;
        refuse_embedded_external_references(&native_path)?;
        let mut session = Self::new_part()?;
        let told = session.native.read().board().told();
        session.file_job(FileRequest::Open(native_path.clone()), &native_path, told)?;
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
        session.association.upgrade_source = upgraded.then_some(native_path);
        session.refresh_volumes();
        session.observe_splits(false);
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

    fn file_job(&mut self, request: FileRequest, path: &Path, told: u64) -> Result<()> {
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
            FileOutcome::Refused(error) => return Err(file_error(path, words().say(&error.phrase()))),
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
        Err(file_error(path, message))
    }

    /// Save a native project into private staging, then publish it with the user's overwrite policy.
    pub fn save_with_overwrite(&mut self, path: Option<&Path>, allow_empty: bool, overwrite: bool) -> Result<PathBuf> {
        self.association.save_note = None;
        self.settle()?;
        let target = path.or(self.path()).ok_or_else(|| Error::Invalid("the document has no file yet; give a path".into()))?.to_owned();
        let s = target.to_str().ok_or_else(|| Error::Invalid(format!("path is not UTF-8: {}", target.display())))?;
        let existing = ordinary_file(&target)?.is_some();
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
        self.file_job(FileRequest::SaveAs(staged.clone()), &staged, told)?;
        let upgrading = existing
            && self
                .association
                .upgrade_source
                .as_ref()
                .is_some_and(|source| fs::canonicalize(&target).is_ok_and(|target| target == *source));
        let original = upgrading.then(|| backup_path(&target, ".pre-0.2.bak"));
        publish(&staged, &target, existing, original.as_deref())?;
        self.association.path = Some(target.clone());
        self.association.lineage = self.first_body_feature();
        if let Some(original) = original {
            self.association.upgrade_source = None;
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

/// D2-1: a document whose embedded STEP holds external references is refused before the app opens it. A rebuild
/// reads an embedded original again (a document opened without a cache it takes: one written by another build), and
/// its reader then opens the files the references name. A file that is no bundle is left to the app to refuse.
fn refuse_embedded_external_references(path: &Path) -> Result<()> {
    let bytes = fs::read(path).map_err(|error| file_error(path, error))?;
    let Ok(bundle) = qymcad_io::read_bundle(&bytes, &qymcad_io::ReadLimits::STANDARD) else { return Ok(()) };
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

/// Publish a saved document at `target`, keeping the file it replaces as `.bak` and, on the first save of a 0.1.x
/// file, the original as `.pre-0.2.bak`. Everything that can run out of space or cross volumes is done first, in a
/// directory beside the target: the new file, the previous one and the original's copy. Only renames and one link in
/// that directory are left, and a failed last rename puts `.bak` back and takes the new `.pre-0.2.bak` away, so a
/// backup never changes without the document being written (round D3, D3-12).
fn publish(staged: &Path, target: &Path, existing: bool, original: Option<&Path>) -> Result<()> {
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
        if let Some(original) = original {
            if ordinary_file(original)?.is_none() {
                let copy = dir.path().join("pre-0.2.qcad");
                fs::copy(&previous, &copy).map_err(|error| file_error(original, error))?;
                preserved = Some((copy, original));
            }
        }
        backup = Some((previous, bak));
    }
    // From here on only renames and a link inside one directory; each step is undone if a later one fails.
    let mut linked = None;
    let mut moved_aside = None;
    let undo = |linked: Option<&Path>, moved_aside: Option<(&Path, &Path)>| {
        if let Some((aside, bak)) = moved_aside {
            let _ = fs::rename(aside, bak);
        }
        if let Some(original) = linked {
            let _ = fs::remove_file(original);
        }
    };
    if let Some((copy, original)) = preserved {
        match fs::hard_link(copy, original) {
            Ok(()) => linked = Some(original),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                ordinary_file(original)?;
            }
            Err(error) => return Err(file_error(original, error)),
        }
    }
    if let Some((previous, bak)) = &backup {
        let aside = dir.path().join("old.bak");
        if ordinary_file(bak)?.is_some() {
            if let Err(error) = fs::rename(bak, &aside) {
                undo(linked, None);
                return Err(file_error(bak, error));
            }
            moved_aside = Some((aside, bak.clone()));
        }
        if let Err(error) = fs::rename(previous, bak) {
            undo(linked, moved_aside.as_ref().map(|(a, b)| (a.as_path(), b.as_path())));
            return Err(file_error(bak, error));
        }
    }
    if let Err(error) = fs::rename(&new, target) {
        match &moved_aside {
            Some((aside, bak)) => undo(linked, Some((aside, bak))),
            None => {
                if let Some((_, bak)) = &backup {
                    let _ = fs::remove_file(bak);
                }
                undo(linked, None);
            }
        }
        return Err(file_error(target, error));
    }
    Ok(())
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
            assert!(publish(&staged, &target, true, Some(&original)).is_err());
            assert_eq!(fs::read(&target).unwrap(), b"current");
            assert_eq!(fs::read(&bak).unwrap(), b"older");
            assert!(!original.exists(), "no .pre-0.2.bak without the document");
            assert_eq!(listing(), before);
        }
        // The same save with the file staged writes all three.
        let staged = root.path().join("staged.qcad");
        fs::write(&staged, b"new").unwrap();
        publish(&staged, &target, true, Some(&original)).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(fs::read(&bak).unwrap(), b"current");
        assert_eq!(fs::read(&original).unwrap(), b"current");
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
