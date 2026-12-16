//! Local, bounded JSONL diagnostics shared by the synchronous transport and the panic hook.

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const RECORD_LIMIT: usize = 256 * 1024;
const FILE_LIMIT: u64 = 64 * 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
// Bound work even when each pass makes only a tiny reduction in a wide record.
const MAX_TRUNCATION_ITERATIONS: usize = 32;
// Prefer a structural prefix when no single string can remove a useful chunk.
const STRING_SHRINK_CHUNK: usize = 64 * 1024;
// Keep a useful prefix and marker rather than repeatedly cutting tiny strings.
const MIN_STRING_BUDGET: usize = 64;
// Fixed-width timestamp/envelope lets normal writes reserve the final line without building it.
const LOG_LIMIT_ENVELOPE_BYTES: u64 = b"{\"kind\":\"log_limit\",\"limit\":,\"t\":\"1970-01-01T00:00:00.000Z\"}\n".len() as u64;

/// Cloneable handle to one process's unbuffered call log. Failures disable only logging.
#[derive(Clone)]
pub struct CallLog {
    path: PathBuf,
    writer: Arc<Mutex<LogWriter>>,
}

struct LogWriter {
    file: Option<File>,
    bytes: u64,
    limit: u64,
    /// Where the log goes on when the file is full; none: it stops there.
    rollover: Option<Rollover>,
    /// Bytes kept free at the end of the file for the line that closes it.
    reserve: u64,
}

/// The files of one process. Each name is later than the one before, so that they sort in the order written, and has
/// the form of the first (`file_name`), so that anything that reads a log's name reads these too. A process keeps its
/// first file (the one announced, with the `start` record) and its newest `KEPT_FILES`; it removes its own files
/// between, as it goes on, so that it holds `1 + KEPT_FILES` files whatever its run, and never more than
/// `2 * KEPT_FILES + 1`: a file it cannot remove is tried again each time, and with too many of them the log stops.
struct Rollover {
    directory: PathBuf,
    pid: u32,
    first: PathBuf,
    current: PathBuf,
    /// The time in the current file's name.
    stamp: SystemTime,
    /// The files after the first, oldest first, the current one last, each with what it is (a name can come to be
    /// another server's file).
    kept: VecDeque<(PathBuf, FileId)>,
}

/// What a file is, whatever its name: its device and inode.
type FileId = (u64, u64);

fn file_id(metadata: &fs::Metadata) -> FileId {
    use std::os::unix::fs::MetadataExt;
    (metadata.dev(), metadata.ino())
}

const KEPT_FILES: usize = 3;
/// What one process's log can come to: its first file and its newest `KEPT_FILES`, each full.
const PROCESS_LIMIT: u64 = FILE_LIMIT * (1 + KEPT_FILES as u64);
// A name taken by a file already is tried again for each of the seconds after it, this many times.
const NAME_TRIES: u32 = 8;
// A new file is made again this many times when a probe of `prune` removed it before it was locked.
const CREATE_TRIES: u32 = 3;
// A lock a probe of `prune` holds is waited for this many times, a millisecond apart: a probe holds it for microseconds.
const LOCK_TRIES: u32 = 50;
// A log counts as a live server's when its lock is refused this many times, a millisecond apart: once could be the
// probe of another server that starts at the same moment.
const HELD_TRIES: u32 = 3;

impl Rollover {
    /// The next file: named for `now`, but never for a second not later than the current file's.
    fn next(&self, now: SystemTime) -> (SystemTime, PathBuf) {
        let stamp = now.max(self.stamp + Duration::from_secs(1));
        (stamp, self.directory.join(file_name(stamp, self.pid)))
    }

    /// Make room for one more file: remove the oldest of this process's files after the first until fewer than
    /// `KEPT_FILES` are left. One that cannot be removed (the directory refuses) stays in the list and is tried again
    /// the next time. False: too many are left, and the log must not go on, or it would grow without bound.
    fn make_room(&mut self) -> bool {
        let mut left = Vec::new();
        while self.kept.len() >= KEPT_FILES {
            let Some((old, id)) = self.kept.pop_front() else { break };
            if remove_own(&old, id).is_err() {
                left.push((old, id));
            }
        }
        left.into_iter().rev().for_each(|old| self.kept.push_front(old));
        self.kept.len() < 2 * KEPT_FILES
    }
}

/// Remove a file this process made, if its name is still that file: retention of another server may have removed it,
/// and the name may since be another's. No lock is asked for: the file is this process's own and closed.
fn remove_own(path: &Path, id: FileId) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if file_id(&metadata) == id => gone_is_removed(fs::remove_file(path)),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// A file that someone else removed first is removed.
fn gone_is_removed(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|error| if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) })
}

impl CallLog {
    /// Choose the environment-configured directory, prune old logs, and write the startup record.
    /// Returns `None` when explicitly off or when initialization fails, reporting on stderr only.
    pub fn start(app_note: &str) -> Option<Self> {
        let chosen = std::env::var_os("QYMCAD_MCP_LOG");
        let directory = log_directory(
            chosen.as_deref(),
            std::env::var_os("HOME").as_deref(),
            std::env::var_os("XDG_STATE_HOME").as_deref(),
            cfg!(target_os = "macos"),
        );
        // The default directory is the server's own and is kept private; one the user names is only created private.
        let own = chosen.is_none_or(|value| value.is_empty());
        Self::start_with(directory, own, app_note, Self::open)
    }

    fn start_with(
        directory: io::Result<Option<PathBuf>>,
        own: bool,
        app_note: &str,
        open: impl FnMut(PathBuf, u64) -> io::Result<Self>,
    ) -> Option<Self> {
        Self::start_saying(directory, own, app_note, open, &mut note)
    }

    /// `start_with`, with what it says of the log (on stderr) given to `say`.
    fn start_saying(
        directory: io::Result<Option<PathBuf>>,
        own: bool,
        app_note: &str,
        mut open: impl FnMut(PathBuf, u64) -> io::Result<Self>,
        say: &mut dyn FnMut(&str),
    ) -> Option<Self> {
        let result = directory.and_then(|directory| {
            let Some(directory) = directory else {
                say("qymcad-mcp: call log: off");
                return Ok(None);
            };
            private_directory(&directory, own)?;
            prune(&directory, SystemTime::now());
            let pid = std::process::id();
            let (log, stamp) = create_named(&directory, pid, SystemTime::now(), |path| open(path.to_path_buf(), FILE_LIMIT))?;
            let log = log.with_rollover(stamp, pid);
            if !log.record(start_record(app_note, log.path(), std::env::current_dir())) {
                return Ok(None); // The writer already reported the failure once.
            }
            say(&format!("qymcad-mcp: call log: {}", log.path.display()));
            // Asked of the open file, not of its name: the name may be another file by now.
            let metadata = log.writer.lock().ok().and_then(|writer| writer.file.as_ref().and_then(|file| file.metadata().ok()));
            if let Some(warning) = metadata.and_then(|metadata| open_to_others(&log.path, &metadata)) {
                say(&warning);
            }
            Ok(Some(log))
        });
        match result {
            Ok(log) => log,
            Err(error) => {
                say(&format!("qymcad-mcp: call log disabled: {error}"));
                None
            }
        }
    }

    /// Create the log for appending: a new file readable by the user only (a file already at its path, an older log or
    /// someone else's, is neither appended to nor taken over), never through a symbolic link at its path, and only a
    /// regular file (a FIFO there is not waited on).
    fn open(path: PathBuf, limit: u64) -> io::Result<Self> {
        let (file, bytes) = create_file(&path)?;
        Ok(Self { path, writer: Arc::new(Mutex::new(LogWriter::new(file, bytes, limit))) })
    }

    /// Let the log go on in further files of this process when this one, named for `stamp`, is full.
    fn with_rollover(self, stamp: SystemTime, pid: u32) -> Self {
        {
            let mut writer = self.writer.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let directory = self.path.parent().map(Path::to_path_buf).unwrap_or_default();
            let (first, current, kept) = (self.path.clone(), self.path.clone(), VecDeque::new());
            writer.rollover = Some(Rollover { directory, pid, first, current, stamp, kept });
            writer.reserve = writer.closing_reserve();
        }
        self
    }

    /// File announced at startup; also usable when constructing client instructions.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Write one complete timestamped line, visible on disk before this method returns.
    /// Returns whether the requested record was written; false when logging is disabled.
    pub fn record(&self, record: Value) -> bool {
        let line = record_line(record);
        self.writer.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).write(&line)
    }

    /// Install the process panic hook, preserving the previous hook and avoiding a recursive lock.
    /// Main calls this only when a log has been opened.
    pub fn install_panic_hook(&self) {
        let log = self.clone();
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let message = info
                .payload()
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| info.payload().downcast_ref::<&str>().copied())
                .unwrap_or("non-string panic payload");
            let thread = std::thread::current();
            let line = record_line(json!({
                "kind": "panic", "message": message,
                "location": info.location().map(|location| format!("{}:{}", location.file(), location.line())),
                "thread": thread.name().map(str::to_owned).unwrap_or_else(|| format!("{:?}", thread.id())),
            }));
            match log.writer.try_lock() {
                Ok(mut writer) => {
                    writer.write(&line);
                }
                Err(TryLockError::Poisoned(poisoned)) => {
                    poisoned.into_inner().write(&line);
                }
                Err(TryLockError::WouldBlock) => {} // Never deadlock on a panic inside a logging write.
            }
            previous(info);
        }));
    }
}

impl LogWriter {
    fn new(file: File, bytes: u64, limit: u64) -> Self {
        let reserve = LOG_LIMIT_ENVELOPE_BYTES + u64::from(limit.checked_ilog10().unwrap_or(0) + 1);
        Self { file: Some(file), bytes, limit, rollover: None, reserve }
    }

    /// Room for the longer of the two lines that can close a file: the one that names the next file (its name has
    /// the width of every later name) and `log_limit`, which is the shorter.
    fn closing_reserve(&self) -> u64 {
        let Some(rollover) = &self.rollover else { return self.reserve };
        closing_line(self.limit, &rollover.next(rollover.stamp).1).len() as u64
    }

    fn fits(&self, line: &[u8]) -> bool {
        self.bytes.saturating_add(line.len() as u64).saturating_add(self.reserve) <= self.limit
    }

    fn write(&mut self, line: &[u8]) -> bool {
        if self.file.is_none() {
            return false;
        }
        // Normal writes keep the room for the closing line; an existing append file may already be full.
        if self.fits(line) || (self.continue_in_next_file() && self.fits(line)) {
            return self.append(line);
        }
        self.stop_at_limit();
        false
    }

    fn append(&mut self, line: &[u8]) -> bool {
        let Some(file) = self.file.as_mut() else { return false };
        match file.write_all(line) {
            Ok(()) => {
                self.bytes += line.len() as u64;
                true
            }
            Err(error) => {
                self.file = None;
                note(&format!("qymcad-mcp: call log disabled: {error}"));
                false
            }
        }
    }

    /// The last line of a full file when no next file can be written.
    fn stop_at_limit(&mut self) {
        let Some(file) = self.file.as_mut() else { return };
        let line = record_line(json!({"kind": "log_limit", "limit": self.limit}));
        let result = if self.bytes.saturating_add(line.len() as u64) <= self.limit { file.write_all(&line) } else { Ok(()) };
        self.file = None;
        match result {
            Err(error) => note(&format!("qymcad-mcp: call log disabled: {error}")),
            Ok(()) => note(&format!("qymcad-mcp: call log disabled: file limit ({} bytes)", self.limit)),
        }
    }

    /// Close the full file with a line that names the next one, and write on in that. The new file is opened first
    /// and gets its first line before the old one is closed, so that a failure anywhere leaves the old file as it was
    /// (for `stop_at_limit`) or, when the closing line cannot be written, the log disabled. False: not continued.
    /// Before that the process's own files between its first and its newest are removed (`Rollover::make_room`).
    fn continue_in_next_file(&mut self) -> bool {
        let Some(rollover) = self.rollover.as_mut() else { return false };
        if !rollover.make_room() {
            note("qymcad-mcp: call log: its earlier files cannot be removed");
            return false;
        }
        let base = SystemTime::now().max(rollover.stamp + Duration::from_secs(1));
        let ((mut next, _), stamp) = match create_named(&rollover.directory, rollover.pid, base, create_file) {
            Ok(created) => created,
            Err(error) => {
                note(&format!("qymcad-mcp: call log: next file not opened: {error}"));
                return false;
            }
        };
        let path = rollover.directory.join(file_name(stamp, rollover.pid));
        // The files stand in one directory: names are what a reader can follow, wherever the directory is found from.
        let head =
            record_line(json!({"kind": "log_continued", "previous": base_name(&rollover.current), "first": base_name(&rollover.first)}));
        let closing = closing_line(self.limit, &path);
        let Some(file) = self.file.as_mut() else { return false };
        let id = next.metadata().map(|metadata| file_id(&metadata));
        if id.is_err() || next.write_all(&head).is_err() || self.bytes.saturating_add(closing.len() as u64) > self.limit {
            let _ = fs::remove_file(&path);
            return false;
        }
        if let Err(error) = file.write_all(&closing) {
            let _ = fs::remove_file(&path);
            self.file = None;
            note(&format!("qymcad-mcp: call log disabled: {error}"));
            return false;
        }
        self.file = Some(next);
        self.bytes = head.len() as u64;
        if let (Some(rollover), Ok(id)) = (self.rollover.as_mut(), id) {
            rollover.current = path.clone();
            rollover.stamp = stamp;
            rollover.kept.push_back((path, id));
        }
        self.reserve = self.closing_reserve();
        true
    }
}

/// The last line of a file that the log goes on from: it says where, by name (the files stand in one directory).
fn closing_line(limit: u64, next: &Path) -> Vec<u8> {
    record_line(json!({"kind": "log_continues", "limit": limit, "next": base_name(next)}))
}

fn base_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Make the file named for `stamp` with `create`, or for one of the seconds after it when a file has that name
/// already; returns what `create` made and the second it was named for.
fn create_named<T>(
    directory: &Path,
    pid: u32,
    stamp: SystemTime,
    mut create: impl FnMut(&Path) -> io::Result<T>,
) -> io::Result<(T, SystemTime)> {
    let mut attempt = 0;
    loop {
        let at = stamp + Duration::from_secs(u64::from(attempt));
        match create(&directory.join(file_name(at, pid))) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && attempt + 1 < NAME_TRIES => attempt += 1,
            result => return result.map(|created| (created, at)),
        }
    }
}

/// Create a log file: new, readable by the user only, never through a symbolic link at its path, and only a regular
/// file; returns its length. It is locked (advisory, as long as the file is open) so that `prune` can tell a log a
/// live process writes. `prune` holds a lock for the moment it looks at a file, so a lock refused is tried again a few
/// times (not waited for: nothing here may block) and then done without. And `prune` removes a log it holds the lock
/// of: a file it removed between its creation and its lock is made again, so that a file is either locked here and
/// kept or removed there and made anew. On a file system without locks nothing is held and `prune` removes by age and
/// size alone, as it always did.
fn create_file(path: &Path) -> io::Result<(File, u64)> {
    create_file_with(path, || {})
}

/// `create_file`, with `between` run after each creation and before the lock: the moment a probe can take the file.
fn create_file_with(path: &Path, mut between: impl FnMut()) -> io::Result<(File, u64)> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    for _ in 0..CREATE_TRIES {
        let file =
            OpenOptions::new().create_new(true).append(true).mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
        // Whatever the umask took away: a log its own user cannot open could not be asked for its lock. Where the file
        // system has no modes to set (FAT: the mount gives them), the log is written all the same, as it was before
        // this call was made, with the modes of the mount; `start_with` says so when they let others read.
        let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::other(format!("{} is not a regular file", path.display())));
        }
        between();
        let mut refused = false;
        for attempt in 0..LOCK_TRIES {
            refused = matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock));
            if !refused || attempt + 1 == LOCK_TRIES {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        if refused {
            // Whoever holds the lock this long may be about to remove the file: it is left to them, and the log takes
            // the next name (`create_named`). Writing on without the lock could be writing into a removed file.
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} is held by another process", path.display())));
        }
        if file.metadata()?.nlink() > 0 {
            return Ok((file, metadata.len()));
        }
    }
    // The next name may fare better (`create_named`).
    Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} was removed as it was made", path.display())))
}

fn start_record(app_note: &str, log_path: &Path, cwd: io::Result<PathBuf>) -> Value {
    json!({
        "kind": "start", "version": env!("CARGO_PKG_VERSION"),
        "qymcad": qymcad_engine::QYMCAD_VERSION, "pid": std::process::id(),
        "cwd": cwd.ok().map(|path| path.to_string_lossy().into_owned()), "app_note": app_note,
        "log_path": log_path.to_string_lossy(),
    })
}

/// Create the log directory (and any missing parent) readable by the user only; the server's `own` default
/// directory, if it already exists, is made so too.
fn private_directory(directory: &Path, own: bool) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    fs::DirBuilder::new().recursive(true).mode(0o700).create(directory)?;
    if own && fs::symlink_metadata(directory)?.is_dir() {
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// What to say of a log whose mode lets others than its user read it (the group's or the others' read bit): the file
/// was asked for with mode 0600, and a file system that keeps no modes (FAT: the mount gives them) shows its own. The
/// log is written all the same, as it always was. The directory may still keep them out; the note is of the file.
fn open_to_others(path: &Path, metadata: &fs::Metadata) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = metadata.permissions().mode() & 0o777;
    (mode & 0o044 != 0)
        .then(|| format!("qymcad-mcp: call log: {} has mode {mode:03o} on this file system: it lets other users read it", path.display()))
}

fn note(message: &str) {
    let _ = writeln!(io::stderr().lock(), "{message}");
}

fn log_directory(log: Option<&OsStr>, home: Option<&OsStr>, state: Option<&OsStr>, macos: bool) -> io::Result<Option<PathBuf>> {
    if let Some(value) = log.filter(|value| !value.is_empty()) {
        if value.to_str().is_some_and(|value| ["off", "0", "false", "no"].iter().any(|off| value.eq_ignore_ascii_case(off))) {
            return Ok(None);
        }
        return Ok(Some(PathBuf::from(value)));
    }
    if !macos {
        if let Some(state) = state.filter(|value| !value.is_empty()) {
            return Ok(Some(PathBuf::from(state).join("qymcad-mcp")));
        }
    }
    let home = home.filter(|value| !value.is_empty()).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
    Ok(Some(PathBuf::from(home).join(if macos { "Library/Logs/qymcad-mcp" } else { ".local/state/qymcad-mcp" })))
}

// Howard Hinnant's civil_from_days: Gregorian date from days relative to 1970-01-01.
fn civil_date(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}

fn timestamp(time: SystemTime) -> String {
    let millis = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_millis() as i128,
        Err(error) => -(error.duration().as_millis() as i128),
    };
    let seconds = millis.div_euclid(1000);
    let (year, month, day) = civil_date(seconds.div_euclid(86400) as i64);
    let tod = seconds.rem_euclid(86400);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z", tod / 3600, tod / 60 % 60, tod % 60, millis.rem_euclid(1000))
}

fn file_name(time: SystemTime, pid: u32) -> String {
    let t = timestamp(time);
    format!("qymcad-mcp-{}T{}Z-{pid}.jsonl", t[..10].replace('-', ""), t[11..19].replace(':', ""))
}

fn retention_name(name: &str) -> bool {
    name.starts_with("qymcad-mcp-") && name.ends_with(".jsonl")
}

/// All logs together, the new one included, stay under this: older files go first.
const TOTAL_LIMIT: u64 = 1024 * 1024 * 1024;

/// The logs to delete before a new one starts: every log older than 30 days, then the oldest beyond 200, then the
/// oldest until the rest plus a full new log (`PROCESS_LIMIT`) fit in `TOTAL_LIMIT`. `files` are (name, mtime, bytes) of
/// the logs that may go; `live` is the count and bytes of those a live process holds, which stay and use up the limits
/// first. When they alone pass a limit, every other log goes.
fn retention_selection(files: &[(String, SystemTime, u64)], now: SystemTime, live: (usize, u64)) -> Vec<String> {
    let mut candidates: Vec<_> = files.iter().filter(|(name, _, _)| retention_name(name)).collect();
    // Newest first: the walk keeps files until a limit is reached and deletes everything older. A future mtime
    // counts as now, so a skewed clock cannot pin a file ahead of the real newest logs.
    candidates.sort_by(|a, b| b.1.min(now).cmp(&a.1.min(now)).then_with(|| b.0.cmp(&a.0)));
    let (mut kept, mut bytes, mut full) = (live.0, PROCESS_LIMIT.saturating_add(live.1), false);
    let mut deleted: Vec<String> = candidates
        .into_iter()
        .filter(|(_, mtime, size)| {
            // Once one log is rejected, every older one goes too: a newer large log never yields to an older small one.
            full = full
                || now.duration_since(*mtime).unwrap_or_default() > MAX_AGE
                || kept >= 200
                || bytes.saturating_add(*size) > TOTAL_LIMIT;
            let keep = !full;
            if keep {
                kept += 1;
                bytes = bytes.saturating_add(*size);
            }
            !keep
        })
        .map(|(name, _, _)| name.clone())
        .collect();
    deleted.reverse();
    deleted
}

/// Open a log to take its lock: never through a link, never waiting on a FIFO, only a regular file. For appending (a
/// write handle, which a file system may want for an exclusive lock; nothing is written), and for reading when the
/// log may not be written to.
fn probe(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let open = |options: &mut OpenOptions| options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path);
    let file = match open(OpenOptions::new().append(true)) {
        Err(error) if matches!(error.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem) => {
            open(OpenOptions::new().read(true))?
        }
        result => result?,
    };
    if !file.metadata()?.is_file() {
        return Err(io::Error::other(format!("{} is not a regular file", path.display())));
    }
    Ok(file)
}

/// Whether a live process holds the log: each keeps an advisory lock on the file it writes, and a lock is released when
/// the process ends, however it ends. A handle of this process conflicts too: a lock belongs to an open file. Only a
/// lock refused as held, and still held a moment later, says so: a file that cannot be opened or locked (no locks on
/// its file system) is no live log, or every log there would stay for ever.
fn held(path: &Path) -> bool {
    probe(path).is_ok_and(|file| {
        (0..HELD_TRIES).all(|attempt| {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
            match file.try_lock() {
                // Let go by name, not by closing: a child this process starts at this moment holds a copy of the
                // handle until it runs its program, and the lock would stay with the copy.
                Ok(()) => {
                    let _ = file.unlock();
                    false
                }
                Err(error) => matches!(error, fs::TryLockError::WouldBlock),
            }
        })
    })
}

/// Remove a log only while holding its lock, so that a server that locked it after it was looked at keeps it, and one
/// that creates a log meanwhile finds it removed and makes it again (`create_file`). False: it is held, and stays.
/// The name is unlinked only while it is still the file that was locked: between the look and the lock another server
/// may have removed that file and a writer made a new one of the same name. True also when nothing is left to remove.
/// A log that may not be opened at all cannot be asked for its lock: it goes as every log went before there was one.
fn remove_unheld(path: &Path) -> io::Result<bool> {
    remove_probed(path, probe(path))
}

/// `remove_unheld`, given what `probe` said of `path`.
fn remove_probed(path: &Path, probed: io::Result<File>) -> io::Result<bool> {
    let file = match probed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            gone_is_removed(fs::remove_file(path))?;
            return Ok(true);
        }
        result => result?,
    };
    remove_looked_at(path, &file)
}

/// The second half of `remove_unheld`: `file` is the log as it was opened under the name `path`.
fn remove_looked_at(path: &Path, file: &File) -> io::Result<bool> {
    remove_after_lock(file.try_lock(), || remove_locked(path, file), || drop(file.unlock()))
}

/// `remove_looked_at`, given what asking for the lock came to, the removal to do under it and the way to let it go.
fn remove_after_lock(
    lock: Result<(), fs::TryLockError>,
    remove: impl FnOnce() -> io::Result<()>,
    unlock: impl FnOnce(),
) -> io::Result<bool> {
    let locked = match lock {
        Err(fs::TryLockError::WouldBlock) => return Ok(false),
        // Any other refusal: no lock is to be had (a file system without locks, or none left to give), and the log
        // goes by age and size as it always did.
        result => result.is_ok(),
    };
    let removed = remove();
    if locked {
        // Let go by name after the unlink, whatever came of it, and not only by closing (see `held`). A lock that
        // was not taken is not let go: on a network mount that call can wait for the server.
        unlock();
    }
    removed.map(|()| true)
}

/// Unlink `path` if it still names `file`, whose lock the caller holds.
fn remove_locked(path: &Path, file: &File) -> io::Result<()> {
    let id = file_id(&file.metadata()?);
    match fs::symlink_metadata(path) {
        Ok(named) if file_id(&named) == id => gone_is_removed(fs::remove_file(path)),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn prune(directory: &Path, now: SystemTime) {
    let mut failed = false;
    let mut files = Vec::new();
    let mut live = (0usize, 0u64);
    match fs::read_dir(directory) {
        Ok(entries) => {
            for entry in entries {
                let result = entry.and_then(|entry| {
                    let kind = entry.file_type()?;
                    if !kind.is_file() {
                        return Ok(());
                    }
                    let name = entry.file_name();
                    let Some(name) = name.to_str().filter(|name| retention_name(name)) else { return Ok(()) };
                    let metadata = entry.metadata()?;
                    if held(&entry.path()) {
                        live = (live.0 + 1, live.1.saturating_add(metadata.len()));
                        return Ok(());
                    }
                    files.push((name.to_owned(), metadata.modified()?, metadata.len()));
                    Ok(())
                });
                failed |= result.is_err();
            }
        }
        Err(_) => failed = true,
    }
    for name in retention_selection(&files, now, live) {
        failed |= remove_unheld(&directory.join(name)).is_err();
    }
    if failed {
        note("qymcad-mcp: call log retention: some files could not be inspected or deleted");
    }
}

/// Redact images from a result's content without changing text or the protocol response.
/// `base64_bytes` counts UTF-8 bytes in the original base64 string, not decoded image bytes.
pub fn redact_images(content: &Value) -> Value {
    let Some(items) = content.as_array() else { return content.clone() };
    Value::Array(
        items
            .iter()
            .map(|item| {
                if item.get("type").and_then(Value::as_str) == Some("image") {
                    json!({"type": "image", "mimeType": item.get("mimeType").cloned().unwrap_or(Value::Null),
                "base64_bytes": item.get("data").and_then(Value::as_str).map_or(0, str::len)})
                } else {
                    item.clone()
                }
            })
            .collect(),
    )
}

fn record_line(mut record: Value) -> Vec<u8> {
    if !record.is_object() {
        record = json!({"kind":"diagnostic", "value":record});
    }
    if !record.get("kind").is_some_and(Value::is_string) {
        record["kind"] = json!("diagnostic");
    }
    record["t"] = json!(timestamp(SystemTime::now()));
    bounded_line(record, RECORD_LIMIT)
}

// Largest strings are cut on UTF-8 boundaries using their serialized (escaped) size.
// If structural JSON alone exceeds the budget, retain a marked JSON-text prefix of the largest field.
fn bounded_line(mut record: Value, limit: usize) -> Vec<u8> {
    let line = format!("{record}\n").into_bytes();
    if line.len() < limit {
        return line;
    }
    let Some(fields) = record.as_object() else { return truncated_envelope(&record, line.len()) };
    let mut sizes: Vec<_> =
        fields.iter().filter(|(key, _)| *key != "t" && *key != "kind").map(|(key, value)| (key.clone(), value.to_string().len())).collect();
    let mut line_bytes = line.len();
    for _ in 0..MAX_TRUNCATION_ITERATIONS {
        let excess = line_bytes - limit + 1;
        let Some((key, size)) = sizes.iter_mut().max_by_key(|(_, size)| *size) else {
            return truncated_envelope(&record, line_bytes);
        };
        let biggest = &mut record[key.as_str()];
        let budget = size.saturating_sub(excess);
        if !shrink_string(biggest, budget, *size) {
            let serialized = biggest.to_string();
            *biggest = Value::String(cut_string(&serialized, budget));
        }
        let new_size = biggest.to_string().len();
        // Oversized top-level keys or protected fields cannot be fixed by cutting values.
        if new_size >= *size {
            return truncated_envelope(&record, line_bytes);
        }
        // Only this field changed; JSON separators and keys retain their serialized size.
        line_bytes -= *size - new_size;
        *size = new_size;
        if line_bytes < limit {
            return format!("{record}\n").into_bytes();
        }
    }
    truncated_envelope(&record, line_bytes)
}

fn truncated_envelope(record: &Value, bytes: usize) -> Vec<u8> {
    let kind = record.get("kind").and_then(Value::as_str).filter(|kind| kind.len() <= 24).unwrap_or("truncated");
    let t = record.get("t").and_then(Value::as_str).filter(|t| t.len() <= 24).unwrap_or("1970-01-01T00:00:00.000Z");
    format!("{}\n", json!({"kind":kind, "t":t, "message":format!("…[truncated {bytes} bytes]")})).into_bytes()
}

fn largest_string(value: &mut Value) -> Option<&mut String> {
    match value {
        Value::String(string) => Some(string),
        Value::Array(items) => items.iter_mut().filter_map(largest_string).max_by_key(|s| json!(s).to_string().len()),
        Value::Object(fields) => fields.values_mut().filter_map(largest_string).max_by_key(|s| json!(s).to_string().len()),
        _ => None,
    }
}

fn shrink_string(value: &mut Value, budget: usize, total: usize) -> bool {
    let Some(string) = largest_string(value) else { return false };
    let string_size = json!(string).to_string().len();
    let overhead = total - string_size;
    // Do not iterate over thousands of tiny strings when structural fallback can bound the field once.
    if string_size < total.saturating_sub(budget).min(STRING_SHRINK_CHUNK) || string_size <= MIN_STRING_BUDGET {
        return false;
    }
    *string = cut_string(string, budget.saturating_sub(overhead).max(MIN_STRING_BUDGET));
    true
}

fn cut_string(string: &str, budget: usize) -> String {
    let mut low = 0;
    let mut high = string.len();
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        let mut end = mid;
        while !string.is_char_boundary(end) {
            end -= 1
        }
        let candidate = format!("{}…[truncated {} bytes]", &string[..end], string.len() - end);
        if json!(candidate).to_string().len() <= budget {
            low = mid
        } else {
            high = mid - 1
        }
    }
    while !string.is_char_boundary(low) {
        low -= 1
    }
    format!("{}…[truncated {} bytes]", &string[..low], string.len() - low)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("qymcad-calllog-unit-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn log(&self, limit: u64) -> CallLog {
            CallLog::open(self.0.join("log.jsonl"), limit).unwrap()
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn startup_write_failure_returns_none_and_reports_once() {
        const CHILD_DIR: &str = "QYMCAD_TEST_START_DIR";
        if let Some(directory) = std::env::var_os(CHILD_DIR) {
            let log = CallLog::start_with(Ok(Some(PathBuf::from(directory))), true, "app note", |path, limit| {
                fs::write(&path, "")?;
                let writer = LogWriter::new(File::open(&path)?, 0, limit);
                Ok(CallLog { path, writer: Arc::new(Mutex::new(writer)) })
            });
            assert!(log.is_none(), "failed startup record must not return an active log");
            assert!(!crate::instructions_with_log("app note", log.as_ref().map(CallLog::path)).contains("Call log of this server process"));
            return;
        }
        let temp = TempDir::new();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "calllog::tests::startup_write_failure_returns_none_and_reports_once", "--nocapture"])
            .env(CHILD_DIR, &temp.0)
            .env("QYMCAD_MCP_LOG", "off")
            .output()
            .unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{stderr}");
        let notes: Vec<_> = stderr.lines().collect();
        assert_eq!(notes.len(), 1, "exactly one stderr line: {stderr}");
        assert!(notes[0].starts_with("qymcad-mcp: call log disabled: "), "{stderr}");
        for entry in fs::read_dir(&temp.0).unwrap() {
            assert!(fs::read(entry.unwrap().path()).unwrap().is_empty());
        }
    }

    /// What a start says goes to stderr, each as one line: the path of the log, and that others may read it.
    #[test]
    fn a_start_says_the_path_and_the_mode_on_stderr() {
        use std::os::unix::fs::PermissionsExt;
        const CHILD_DIR: &str = "QYMCAD_TEST_SAID_DIR";
        if let Some(directory) = std::env::var_os(CHILD_DIR) {
            let log = CallLog::start_with(Ok(Some(PathBuf::from(directory))), false, "app note", |path, limit| {
                let log = CallLog::open(path.clone(), limit)?;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
                Ok(log)
            });
            assert!(log.is_some());
            return;
        }
        let temp = TempDir::new();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "calllog::tests::a_start_says_the_path_and_the_mode_on_stderr", "--nocapture"])
            .env(CHILD_DIR, &temp.0)
            .env("QYMCAD_MCP_LOG", "off")
            .output()
            .unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{stderr}");
        // Nothing of it on stdout, which is the protocol's.
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(!stdout.contains("call log"), "{stdout}");
        let logs: Vec<_> = fs::read_dir(&temp.0).unwrap().map(|entry| entry.unwrap().path().display().to_string()).collect();
        assert_eq!(logs.len(), 1, "{logs:?}");
        let notes: Vec<_> = stderr.lines().collect();
        assert_eq!(notes.len(), 2, "exactly two stderr lines: {stderr}");
        assert_eq!(notes[0], format!("qymcad-mcp: call log: {}", logs[0]), "{stderr}");
        assert!(notes[1].starts_with(&format!("qymcad-mcp: call log: {} has mode 644", logs[0])), "{stderr}");
        assert!(notes[1].ends_with("it lets other users read it"), "{stderr}");
    }

    #[test]
    fn pathological_medium_strings_are_bounded_quickly() {
        let args = Value::Array((0..2048).map(|i| json!("x".repeat(65 + i % 936))).collect());
        let record = json!({"kind":"call", "t":"1970-01-01T00:00:00.000Z", "args":args});
        assert_pathological_record(record, "medium strings", false);
    }

    #[test]
    fn pathological_nested_fields_hit_iteration_cap_quickly() {
        let mut record = json!({"kind":"call", "t":"1970-01-01T00:00:00.000Z"});
        for i in 0..2048 {
            record[format!("args_{i:04}")] = json!({"outer":{"inner":["x".repeat(512)]}});
        }
        assert_pathological_record(record, "nested fields", true);
    }

    fn assert_pathological_record(record: Value, name: &str, expect_envelope: bool) {
        let original_bytes = record.to_string().len() + 1;
        let start = std::time::Instant::now();
        let line = bounded_line(record, RECORD_LIMIT);
        let elapsed = start.elapsed();
        eprintln!("{name}: {original_bytes} input bytes, {} output bytes, {elapsed:?}", line.len());
        assert!(line.len() < RECORD_LIMIT);
        assert_eq!(line.last(), Some(&b'\n'));
        let record: Value = serde_json::from_slice(&line).unwrap();
        assert_eq!(record["kind"], "call");
        assert_eq!(record["t"], "1970-01-01T00:00:00.000Z");
        assert!(elapsed < Duration::from_millis(200), "{name} took {elapsed:?}, must finish in <200 ms");
        if expect_envelope {
            assert!(
                record["message"].as_str().is_some_and(|message| message.contains("…[truncated ")),
                "iteration cap returns a truncated envelope"
            );
            assert_eq!(record.as_object().unwrap().len(), 3);
        }
    }

    #[test]
    fn start_record_keeps_logging_when_cwd_is_unavailable() {
        let path = Path::new("/logs/process.jsonl");
        let record = start_record("app note", path, Err(io::Error::new(io::ErrorKind::NotFound, "deleted working directory")));
        assert_eq!(record["cwd"], Value::Null, "unavailable cwd is null");
        assert_eq!(record["kind"], "start");
        assert_eq!(record["log_path"], json!(path));
        assert_eq!(record["app_note"], "app note");
        assert_eq!(record["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(record["qymcad"], qymcad_engine::QYMCAD_VERSION);
        assert_eq!(record["pid"], std::process::id());
        let record = start_record("app note", path, Ok(PathBuf::from("/existing/cwd")));
        assert_eq!(record["cwd"], "/existing/cwd", "available cwd is preserved");
    }

    #[test]
    fn fixed_utc_instants_and_filename() {
        for (ms, expected) in [
            (0, "1970-01-01T00:00:00.000Z"),
            (951782400000, "2000-02-29T00:00:00.000Z"),
            (1791727387123, "2026-10-11T14:03:07.123Z"),
            (2208988800000, "2040-01-01T00:00:00.000Z"),
        ] {
            assert_eq!(timestamp(UNIX_EPOCH + Duration::from_millis(ms)), expected);
        }
        assert_eq!(timestamp(UNIX_EPOCH - Duration::from_millis(1)), "1969-12-31T23:59:59.999Z");
        assert_eq!(file_name(UNIX_EPOCH + Duration::from_millis(1791727387123), 42), "qymcad-mcp-20261011T140307Z-42.jsonl");
        assert!(retention_name("qymcad-mcp-anything.jsonl"));
        assert!(!retention_name("other-qymcad-mcp-a.jsonl"));
        assert!(!retention_name("qymcad-mcp-a.jsonl.bak"));
    }

    #[test]
    fn directory_selection() {
        let home = Some(OsStr::new("/home/test"));
        let state = Some(OsStr::new("/state"));
        for off in ["off", "OFF", "fAlSe", "0", "no", "NO"] {
            assert_eq!(log_directory(Some(OsStr::new(off)), None, None, true).unwrap(), None);
        }
        for log in [None, Some(OsStr::new(""))] {
            assert_eq!(log_directory(log, home, state, true).unwrap().unwrap(), Path::new("/home/test/Library/Logs/qymcad-mcp"));
            assert_eq!(log_directory(log, home, state, false).unwrap().unwrap(), Path::new("/state/qymcad-mcp"));
            assert_eq!(log_directory(log, home, None, false).unwrap().unwrap(), Path::new("/home/test/.local/state/qymcad-mcp"));
        }
        assert_eq!(log_directory(Some(OsStr::new("custom")), None, None, true).unwrap().unwrap(), Path::new("custom"));
        assert!(log_directory(None, None, None, true).is_err());
    }

    #[test]
    fn truncation_preserves_json_utf8_and_small_fields() {
        let original = "é\n\"\\".repeat(100_000);
        let value =
            json!({"kind":"call", "t":"2026-10-11T14:03:07.123Z", "seq":1, "tool":"test", "args":{"large":original, "small":"kept"}});
        let line = bounded_line(value, RECORD_LIMIT);
        assert!(line.len() < RECORD_LIMIT);
        assert_eq!(line.last(), Some(&b'\n'));
        let record: Value = serde_json::from_slice(&line).unwrap();
        assert_eq!(record["seq"], 1);
        assert_eq!(record["tool"], "test");
        assert_eq!(record["args"]["small"], "kept");
        let cut = record["args"]["large"].as_str().unwrap();
        assert!(cut.contains("…[truncated "));
        let marker = cut.rfind("…[truncated ").unwrap();
        let count: usize = cut[marker + "…[truncated ".len()..].strip_suffix(" bytes]").unwrap().parse().unwrap();
        assert_eq!(count, original.len() - marker);
        let small = json!({"kind":"call", "args":{"x":"\""}});
        assert_eq!(bounded_line(small.clone(), RECORD_LIMIT), format!("{small}\n").into_bytes());
    }

    #[test]
    fn truncation_bounds_structural_json_and_huge_keys() {
        for args in [json!([0]), Value::Array(vec![json!(0); 200_000]), json!({"x".repeat(300_000): 0})] {
            let line = bounded_line(json!({"kind":"call", "t":"1970-01-01T00:00:00.000Z", "seq":1, "args":args}), RECORD_LIMIT);
            assert!(line.len() < RECORD_LIMIT);
            let record: Value = serde_json::from_slice(&line).unwrap();
            assert_eq!(record["kind"], "call");
            assert_eq!(record["seq"], 1);
            assert!(record["t"].is_string());
        }
    }

    #[test]
    fn images_have_only_mime_and_base64_byte_count() {
        let content = json!([
            {"type":"image", "mimeType":"image/png", "data":"YWJjZA==", "extra":"removed"},
            {"type":"text", "text":"kept", "annotations":{"audience":["user"]}},
            {"type":"image", "mimeType":"image/jpeg", "data":""}
        ]);
        let redacted = redact_images(&content);
        assert_eq!(redacted[0], json!({"type":"image", "mimeType":"image/png", "base64_bytes":8}));
        assert_eq!(redacted[1], content[1]);
        assert_eq!(redacted[2], json!({"type":"image", "mimeType":"image/jpeg", "base64_bytes":0}));
        assert_eq!(content[0]["data"], "YWJjZA==");
    }

    #[test]
    fn retention_age_cap_foreign_files_and_new_file_exclusion() {
        let now = UNIX_EPOCH + Duration::from_secs(100 * 86400);
        let mut files = vec![
            ("qymcad-mcp-old.jsonl".into(), now - MAX_AGE - Duration::from_secs(1), 1),
            ("foreign.jsonl".into(), UNIX_EPOCH, 1),
            ("qymcad-mcp-note.txt".into(), UNIX_EPOCH, 1),
        ];
        for i in 0..202 {
            files.push((format!("qymcad-mcp-{i:03}.jsonl"), now - MAX_AGE + Duration::from_secs(i), 1));
        }
        let deleted = retention_selection(&files, now, (0, 0));
        assert_eq!(deleted, ["qymcad-mcp-old.jsonl", "qymcad-mcp-000.jsonl", "qymcad-mcp-001.jsonl"]);
        let kept: Vec<_> = files.into_iter().filter(|(name, _, _)| !deleted.contains(name)).collect();
        assert!(retention_selection(&kept, now, (0, 0)).is_empty(), "200 existing files retained before new file is created");
        assert!(retention_selection(
            &[("qymcad-mcp-boundary.jsonl".into(), now - MAX_AGE, 1), ("qymcad-mcp-future.jsonl".into(), now + MAX_AGE, 1)],
            now,
            (0, 0)
        )
        .is_empty());
    }

    #[test]
    fn retention_keeps_all_logs_under_the_total_limit_newest_first() {
        let now = UNIX_EPOCH + Duration::from_secs(100 * 86400);
        // 20 full files (1.25 GiB): with room for a full new log (four files), the 12 newest fit in 1 GiB.
        let files: Vec<_> = (0..20).map(|i| (format!("qymcad-mcp-{i:02}.jsonl"), now - Duration::from_secs(100 - i), FILE_LIMIT)).collect();
        let deleted = retention_selection(&files, now, (0, 0));
        assert_eq!(deleted, (0..8).map(|i| format!("qymcad-mcp-{i:02}.jsonl")).collect::<Vec<_>>());
        let kept: u64 = files.iter().filter(|(name, _, _)| !deleted.contains(name)).map(|(_, _, size)| size).sum();
        assert!(kept + PROCESS_LIMIT <= TOTAL_LIMIT);
    }

    #[test]
    fn retention_by_size_never_keeps_an_older_log_after_dropping_a_newer_one() {
        let now = UNIX_EPOCH + Duration::from_secs(100 * 86400);
        // Newest first: 11 full files and a full new log leave 64 MiB. A newer double-size file does not fit; an older
        // 1-byte file would, but it goes too.
        let mut files: Vec<_> =
            (0..11).map(|i| (format!("qymcad-mcp-big{i:02}.jsonl"), now - Duration::from_secs(10 + i), FILE_LIMIT)).collect();
        files.push(("qymcad-mcp-double.jsonl".into(), now - Duration::from_secs(50), 2 * FILE_LIMIT));
        files.push(("qymcad-mcp-small.jsonl".into(), now - Duration::from_secs(100), 1));
        assert_eq!(retention_selection(&files, now, (0, 0)), ["qymcad-mcp-small.jsonl", "qymcad-mcp-double.jsonl"]);
    }

    #[test]
    fn call_is_on_disk_before_result_without_closing_log() {
        let temp = TempDir::new();
        let log = temp.log(FILE_LIMIT);
        log.record(json!({"kind":"call", "seq":1, "tool":"blocked", "args":{}}));
        let text = fs::read_to_string(log.path()).unwrap();
        let records: Vec<Value> = text.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["kind"], "call");
        log.record(json!({"kind":"result", "seq":1}));
        assert_eq!(fs::read_to_string(log.path()).unwrap().lines().count(), 2);
    }

    #[test]
    fn file_limit_reserves_exactly_one_final_line() {
        let temp = TempDir::new();
        let path = temp.0.join("boundary.jsonl");
        let limit = 512;
        let call = json!({"kind":"call", "seq":1});
        let call_bytes = record_line(call.clone()).len();
        let final_bytes = record_line(json!({"kind":"log_limit", "limit":limit})).len();
        let existing_bytes = limit as usize - call_bytes - final_bytes;
        let log = CallLog::open(path, limit).unwrap();
        {
            // A log is always created anew (R11-7): the bytes already in it are written through its own writer.
            let mut writer = log.writer.lock().unwrap();
            writer.file.as_mut().unwrap().write_all(&vec![b' '; existing_bytes]).unwrap();
            writer.bytes = existing_bytes as u64;
        }
        assert!(log.record(call), "a call fitting exactly with the reserved line must be written");
        assert!(!log.record(json!({"kind":"result", "seq":1})), "the requested result is replaced by log_limit");
        assert!(!log.record(json!({"kind":"stop"})), "disabled writes return false");
        let bytes = fs::read(log.path()).unwrap();
        assert_eq!(bytes.len(), limit as usize);
        let records: Vec<Value> = bytes[existing_bytes..]
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0]["kind"], "call");
        assert_eq!(records[1]["kind"], "log_limit");
    }

    #[test]
    fn cap_writes_one_final_line_and_disables_writes() {
        let temp = TempDir::new();
        let log = temp.log(512);
        for seq in 0..20 {
            log.record(json!({"kind":"call", "seq":seq, "args":{"value":"x".repeat(80)}}));
        }
        let before = fs::read(log.path()).unwrap();
        assert!(before.len() <= 512);
        let records: Vec<Value> =
            before.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()).map(|line| serde_json::from_slice(line).unwrap()).collect();
        assert_eq!(records.last().unwrap()["kind"], "log_limit");
        assert_eq!(records.iter().filter(|record| record["kind"] == "log_limit").count(), 1);
        assert!(log.writer.lock().unwrap().file.is_none());
        log.record(json!({"kind":"stop", "reason":"eof"}));
        assert_eq!(before, fs::read(log.path()).unwrap());
    }

    #[test]
    fn append_mode_keeps_existing_lines() {
        // R11-7: the log is created anew; a second open of the same path is refused and leaves its lines as they are.
        let temp = TempDir::new();
        let log = temp.log(FILE_LIMIT);
        log.record(json!({"kind":"call", "seq":1}));
        log.record(json!({"kind":"result", "seq":1}));
        let path = log.path().to_path_buf();
        drop(log);
        assert!(CallLog::open(path.clone(), FILE_LIMIT).is_err());
        assert_eq!(fs::read_to_string(path).unwrap().lines().count(), 2);
    }

    #[test]
    fn write_failure_disables_future_writes() {
        let temp = TempDir::new();
        let path = temp.0.join("readonly.jsonl");
        fs::write(&path, "").unwrap();
        let writer = LogWriter::new(File::open(&path).unwrap(), 0, FILE_LIMIT);
        let log = CallLog { path, writer: Arc::new(Mutex::new(writer)) };
        assert!(!log.record(json!({"kind":"call"})));
        assert!(log.writer.lock().unwrap().file.is_none());
        assert!(!log.record(json!({"kind":"result"})));
        assert_eq!(fs::read(log.path()).unwrap().len(), 0);
    }

    #[test]
    fn poisoned_log_mutex_is_recovered() {
        let temp = TempDir::new();
        let log = temp.log(FILE_LIMIT);
        let writer = log.writer.clone();
        let _ = std::thread::spawn(move || {
            let _guard = writer.lock().unwrap();
            panic!("poison test");
        })
        .join();
        log.record(json!({"kind":"panic", "message":"recovered"}));
        assert_eq!(serde_json::from_str::<Value>(&fs::read_to_string(log.path()).unwrap()).unwrap()["message"], "recovered");
    }

    #[test]
    fn transport_logs_read_write_and_flush_errors() {
        use crate::{tools::Registry, transport::Server};
        struct FailingOutput(bool);
        impl Write for FailingOutput {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if self.0 {
                    Ok(bytes.len())
                } else {
                    Err(io::Error::other("write failed"))
                }
            }
            fn flush(&mut self) -> io::Result<()> {
                Err(io::Error::other("flush failed"))
            }
        }
        let message = b"{\"id\":1,\"method\":\"initialize\"}\n";
        for fail_flush in [false, true] {
            let temp = TempDir::new();
            let log = temp.log(FILE_LIMIT);
            let mut server = Server::with_log(Registry::new(), String::new(), Some(log.clone()));
            let error = server.run(&message[..], FailingOutput(fail_flush)).unwrap_err();
            let records: Vec<Value> =
                fs::read_to_string(log.path()).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
            assert_eq!(records.len(), 2);
            assert_eq!(records[0]["kind"], "initialize");
            assert_eq!(records[1]["kind"], "stop");
            assert_eq!(records[1]["reason"], "io_error");
            assert_eq!(records[1]["error"], error.to_string());
        }
        let temp = TempDir::new();
        let log = temp.log(FILE_LIMIT);
        let mut server = Server::with_log(Registry::new(), String::new(), Some(log.clone()));
        // A line not in UTF-8 is a parse error the server answers and goes on from (U1 F2), not a read failure.
        server.run(&b"\xff\n"[..], Vec::new()).unwrap();
        let records: Vec<Value> = fs::read_to_string(log.path()).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0]["kind"], "rpc_error");
        assert_eq!(records[0]["code"], -32700);
        assert_eq!(records[1]["kind"], "stop");
        assert_eq!(records[1]["reason"], "eof");
        struct FailingInput;
        impl io::Read for FailingInput {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("read failed"))
            }
        }
        let temp = TempDir::new();
        let log = temp.log(FILE_LIMIT);
        let mut server = Server::with_log(Registry::new(), String::new(), Some(log.clone()));
        let error = server.run(io::BufReader::new(FailingInput), Vec::new()).unwrap_err();
        let record: Value = serde_json::from_str(&fs::read_to_string(log.path()).unwrap()).unwrap();
        assert_eq!(record["kind"], "stop");
        assert_eq!(record["reason"], "io_error");
        assert_eq!(record["error"], error.to_string());
    }

    // Run global panic-hook changes in an isolated test process, not alongside other Rust tests.
    #[test]
    fn panic_hook_records_chains_and_recovers_poison_without_deadlock() {
        const CHILD_LOG: &str = "QYMCAD_TEST_PANIC_LOG";
        if let Some(path) = std::env::var_os(CHILD_LOG) {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                note("previous panic hook ran");
                previous(info);
            }));
            let log = CallLog::open(PathBuf::from(path), FILE_LIMIT).unwrap();
            log.install_panic_hook();
            let _ = std::panic::catch_unwind(|| panic!("first panic"));
            let writer = log.writer.clone();
            let _ = std::thread::Builder::new()
                .name("poison-worker".into())
                .spawn(move || {
                    let _guard = writer.lock().unwrap();
                    panic!("panic while holding log lock");
                })
                .unwrap()
                .join();
            let _ = std::panic::catch_unwind(|| panic!("panic after poison"));
            return;
        }
        let temp = TempDir::new();
        let path = temp.0.join("panic.jsonl");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "calllog::tests::panic_hook_records_chains_and_recovers_poison_without_deadlock", "--nocapture"])
            .env(CHILD_LOG, &path)
            .env("QYMCAD_MCP_LOG", "off")
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stderr).matches("previous panic hook ran").count(), 3);
        let records: Vec<Value> = fs::read_to_string(path).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(records.len(), 2, "a hook entered while the log is locked must skip logging instead of deadlocking");
        assert_eq!(records[0]["message"], "first panic");
        assert_eq!(records[1]["message"], "panic after poison");
        for record in records {
            assert_eq!(record["kind"], "panic");
            assert!(record["location"].as_str().unwrap().contains("calllog.rs:"));
            assert!(record["thread"].as_str().unwrap().contains("panic_hook_records"));
            assert!(record["t"].as_str().unwrap().ends_with('Z'));
        }
    }

    #[test]
    fn truncation_handles_oversized_envelope_without_losing_timestamp() {
        for record in [
            json!({"kind":"x".repeat(300_000), "t":"1970-01-01T00:00:00.000Z"}),
            json!({"kind":"call", "t":"1970-01-01T00:00:00.000Z", "x".repeat(300_000):null}),
        ] {
            let line = bounded_line(record, RECORD_LIMIT);
            assert!(line.len() < RECORD_LIMIT);
            let record: Value = serde_json::from_slice(&line).unwrap();
            assert_eq!(record["t"], "1970-01-01T00:00:00.000Z", "fallback preserves timestamp");
            assert!(record["kind"].is_string());
            assert!(record.to_string().contains("…[truncated "));
        }
    }

    #[test]
    fn truncation_cuts_multiple_large_strings_without_replacing_their_object() {
        let line = bounded_line(
            json!({"kind":"call", "t":"1970-01-01T00:00:00.000Z", "args":{"a":"a".repeat(300_000), "b":"b".repeat(300_000)}}),
            RECORD_LIMIT,
        );
        assert!(line.len() < RECORD_LIMIT);
        let record: Value = serde_json::from_slice(&line).unwrap();
        assert!(record["args"].is_object());
        assert!(record["args"]["a"].as_str().unwrap().contains("…[truncated "));
        assert!(record["args"]["b"].as_str().unwrap().contains("…[truncated "));
    }

    /// U1 F3: the log directory and file are the user's alone, and the file is never written through a link.
    #[test]
    fn the_log_directory_and_file_are_private_and_no_link_is_followed() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777;
        let temp = TempDir::new();
        let directory = temp.0.join("state/qymcad-mcp");
        let log = CallLog::start_with(Ok(Some(directory.clone())), false, "app note", CallLog::open).unwrap();
        assert_eq!(mode(&directory), 0o700, "a new directory is created private");
        assert_eq!(mode(log.path()), 0o600, "the log file is created private");
        // R11-7: a file already at the log's path (an older log, someone else's file) is neither appended to nor
        // taken over with its permissions: the log is created anew or not at all.
        fs::set_permissions(log.path(), fs::Permissions::from_mode(0o644)).unwrap();
        let before = fs::read(log.path()).unwrap();
        assert!(CallLog::open(log.path().to_path_buf(), FILE_LIMIT).is_err(), "an existing file is not opened");
        assert_eq!(fs::read(log.path()).unwrap(), before);
        // The log of the same second and process is removed before the server starts again here.
        fs::remove_file(log.path()).unwrap();
        // The server's own directory, left open by an older version, is made private; one the user named is not touched.
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
        let again = CallLog::start_with(Ok(Some(directory.clone())), false, "app note", CallLog::open).unwrap();
        assert_eq!(mode(&directory), 0o755);
        fs::remove_file(again.path()).unwrap();
        CallLog::start_with(Ok(Some(directory.clone())), true, "app note", CallLog::open).unwrap();
        assert_eq!(mode(&directory), 0o700);
        // A link put at the log's path is not followed: its target stays as it was.
        let target = temp.0.join("victim.txt");
        fs::write(&target, "keep").unwrap();
        let link = temp.0.join("qymcad-mcp-link.jsonl");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(CallLog::open(link, FILE_LIMIT).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
    }

    #[test]
    fn retention_io_prunes_before_new_log_and_preserves_foreign_entries() {
        let temp = TempDir::new();
        let now = SystemTime::now();
        let old = temp.0.join("qymcad-mcp-old.jsonl");
        fs::write(&old, "old").unwrap();
        File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(now - MAX_AGE - Duration::from_secs(1)))
            .unwrap();
        let foreign = temp.0.join("notes.txt");
        fs::write(&foreign, "keep").unwrap();
        let directory = temp.0.join("qymcad-mcp-directory.jsonl");
        fs::create_dir(&directory).unwrap();
        let symlink = temp.0.join("qymcad-mcp-link.jsonl");
        std::os::unix::fs::symlink(&foreign, &symlink).unwrap();
        for i in 0..201 {
            let path = temp.0.join(format!("qymcad-mcp-{i:03}.jsonl"));
            fs::write(&path, "recent").unwrap();
            File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_times(fs::FileTimes::new().set_modified(now - Duration::from_secs(1000 - i)))
                .unwrap();
        }
        prune(&temp.0, now);
        assert!(!old.exists());
        assert!(!temp.0.join("qymcad-mcp-000.jsonl").exists());
        assert!(directory.is_dir());
        assert!(fs::symlink_metadata(symlink).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(foreign).unwrap(), "keep");
        let new_path = temp.0.join(file_name(now, std::process::id()));
        let _log = CallLog::open(new_path, FILE_LIMIT).unwrap();
        assert_eq!(
            fs::read_dir(&temp.0)
                .unwrap()
                .filter(|entry| {
                    let entry = entry.as_ref().unwrap();
                    entry.file_type().unwrap().is_file() && retention_name(&entry.file_name().to_string_lossy())
                })
                .count(),
            201,
            "new process log is not included in the 200-file retention cap"
        );
    }

    /// The names of the log files in `directory`, in the order they sort.
    fn log_files(directory: &Path) -> Vec<PathBuf> {
        let mut paths: Vec<_> = fs::read_dir(directory).unwrap().map(|entry| entry.unwrap().path()).collect();
        paths.sort();
        paths
    }

    fn read_records(path: &Path) -> Vec<Value> {
        fs::read_to_string(path).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    fn small_log(directory: &Path, limit: u64) -> CallLog {
        CallLog::start_with(Ok(Some(directory.to_path_buf())), false, "app note", |path, _| CallLog::open(path, limit)).unwrap()
    }

    #[test]
    fn a_full_log_goes_on_in_a_next_file_that_the_last_record_names() {
        let temp = TempDir::new();
        let directory = temp.0.join("logs");
        let limit = 2048;
        let log = small_log(&directory, limit);
        for seq in 0..24 {
            assert!(log.record(json!({"kind":"call", "seq":seq, "args":{"value":"x".repeat(100)}})), "call {seq} is written");
        }
        let files = log_files(&directory);
        assert!((3..=4).contains(&files.len()), "24 records need three or four files of {limit} bytes: {files:?}");
        assert_eq!(files[0], log.path(), "the path announced stays the first file's");
        let pid = std::process::id();
        let mut seqs = Vec::new();
        for (i, path) in files.iter().enumerate() {
            let name = path.file_name().unwrap().to_str().unwrap();
            let time = name.strip_prefix("qymcad-mcp-").and_then(|name| name.strip_suffix(&format!("-{pid}.jsonl"))).unwrap();
            assert!(time.len() == 16 && time.as_bytes()[8] == b'T' && time.ends_with('Z'), "a name of the first file's form: {name}");
            assert!(fs::metadata(path).unwrap().len() <= limit);
            let records = read_records(path);
            if i == 0 {
                assert_eq!(records[0]["kind"], "start");
                assert_eq!(records[0]["log_path"], files[0].to_str().unwrap());
            } else {
                assert!(*path > files[i - 1], "each file sorts after the one before");
                assert_eq!(records[0]["kind"], "log_continued");
                assert_eq!(records[0]["previous"], base_name(&files[i - 1]), "files are named, not given by path");
                assert_eq!(records[0]["first"], base_name(&files[0]));
            }
            let last = records.last().unwrap();
            if i + 1 < files.len() {
                assert_eq!((last["kind"].as_str(), last["limit"].as_u64()), (Some("log_continues"), Some(limit)));
                assert_eq!(last["next"], base_name(&files[i + 1]), "the closing record names the next file");
            } else {
                assert_eq!(last["kind"], "call");
            }
            assert!(records.iter().all(|record| record["kind"] != "log_limit"));
            seqs.extend(records.iter().filter(|record| record["kind"] == "call").map(|record| record["seq"].as_u64().unwrap()));
            if i + 1 == files.len() {
                assert!(matches!(File::open(path).unwrap().try_lock(), Err(fs::TryLockError::WouldBlock)), "{name} is the one written");
            }
        }
        assert_eq!(seqs, (0..24).collect::<Vec<_>>(), "no call is lost, in order");
    }

    #[test]
    fn when_no_next_file_can_be_opened_the_log_stops_at_its_limit_and_calls_go_on() {
        use std::os::unix::fs::PermissionsExt;
        let temp = TempDir::new();
        let directory = temp.0.join("logs");
        let log = small_log(&directory, 2048);
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o500)).unwrap();
        if File::create(directory.join("probe")).is_ok() {
            return; // Root creates a file in a directory that is not writable.
        }
        let written: Vec<_> = (0..40).map(|seq| log.record(json!({"kind":"call", "seq":seq, "args":{"value":"x".repeat(100)}}))).collect();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(log_files(&directory), [log.path()], "no second file");
        let records = read_records(log.path());
        assert_eq!(records.last().unwrap()["kind"], "log_limit");
        assert!(fs::metadata(log.path()).unwrap().len() <= 2048);
        let calls = records.iter().filter(|record| record["kind"] == "call").count();
        assert!(calls > 0 && calls < 40);
        assert_eq!(written.iter().filter(|written| **written).count(), calls, "a call that was not written is reported, not failed");
        assert!(!log.record(json!({"kind":"stop"})));
    }

    #[test]
    fn a_log_is_locked_by_its_writer_against_a_second_handle_of_the_same_process() {
        let temp = TempDir::new();
        let log = temp.log(FILE_LIMIT);
        log.record(json!({"kind":"call", "seq":1}));
        // The writer opened the file in append mode; a handle opened apart conflicts, for reading or for appending.
        for other in [File::open(log.path()).unwrap(), OpenOptions::new().append(true).open(log.path()).unwrap()] {
            assert!(matches!(other.try_lock(), Err(fs::TryLockError::WouldBlock)));
            assert!(matches!(other.try_lock_shared(), Err(fs::TryLockError::WouldBlock)));
        }
    }

    /// That a lock is let go is checked in a process of its own: a test of this one that starts a program passes the
    /// files it has open to it until it runs the program, and a lock goes with the last handle of its open file.
    #[test]
    fn a_lock_is_let_go_when_the_log_is_closed_or_gone_on_from() {
        const CHILD_DIR: &str = "QYMCAD_TEST_LOCK_DIR";
        let free = |path: &Path| File::open(path).unwrap().try_lock().is_ok();
        if let Some(directory) = std::env::var_os(CHILD_DIR) {
            let directory = PathBuf::from(directory);
            let log = CallLog::open(directory.join("closed.jsonl"), FILE_LIMIT).unwrap();
            assert!(!free(log.path()));
            let path = log.path().to_path_buf();
            drop(log);
            assert!(free(&path), "the lock goes with the writer's handle");
            let log = small_log(&directory.join("logs"), 2048);
            for seq in 0..40 {
                log.record(json!({"kind":"call", "seq":seq, "args":{"value":"x".repeat(100)}}));
            }
            let files = log_files(&directory.join("logs"));
            assert!(files.len() >= 3);
            let (last, before) = files.split_last().unwrap();
            assert!(before.iter().all(|path| free(path)), "a file the log has gone on from is let go");
            assert!(!free(last));
            drop(log);
            assert!(free(last));
            return;
        }
        let temp = TempDir::new();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "calllog::tests::a_lock_is_let_go_when_the_log_is_closed_or_gone_on_from", "--nocapture"])
            .env(CHILD_DIR, &temp.0)
            .env("QYMCAD_MCP_LOG", "off")
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "the child ran the test: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }

    #[test]
    fn retention_never_removes_the_log_a_live_process_writes() {
        let temp = TempDir::new();
        let now = SystemTime::now();
        let set_mtime = |path: &Path, mtime: SystemTime| {
            File::options().write(true).open(path).unwrap().set_times(fs::FileTimes::new().set_modified(mtime)).unwrap();
        };
        // The oldest log, past the age limit and quiet, but held by its server.
        let live = CallLog::open(temp.0.join("qymcad-mcp-live.jsonl"), FILE_LIMIT).unwrap();
        live.record(json!({"kind":"call", "seq":1}));
        set_mtime(live.path(), now - MAX_AGE - Duration::from_secs(10));
        let old = temp.0.join("qymcad-mcp-old.jsonl");
        fs::write(&old, "old").unwrap();
        set_mtime(&old, now - MAX_AGE - Duration::from_secs(5));
        for i in 0..201 {
            let path = temp.0.join(format!("qymcad-mcp-{i:03}.jsonl"));
            fs::write(&path, "recent").unwrap();
            set_mtime(&path, now - Duration::from_secs(1000 - i));
        }
        prune(&temp.0, now);
        assert!(!old.exists(), "a log nobody holds goes by the age limit");
        assert!(live.path().exists(), "the live log stays though it is the oldest and past the age limit");
        assert!(live.record(json!({"kind":"call", "seq":2})));
        assert_eq!(read_records(live.path()).len(), 2);
        assert_eq!(log_files(&temp.0).len(), 200, "the live log counts among the 200");
        assert!(!temp.0.join("qymcad-mcp-001.jsonl").exists() && temp.0.join("qymcad-mcp-002.jsonl").exists());
    }

    #[test]
    fn live_logs_use_up_the_limits_first_and_alone_they_remove_every_other_log() {
        let now = UNIX_EPOCH + Duration::from_secs(100 * 86400);
        let recent = |n: u64, size: u64| -> Vec<_> {
            (0..n).map(|i| (format!("qymcad-mcp-{i:03}.jsonl"), now - Duration::from_secs(1000 - i), size)).collect()
        };
        let names = |range: std::ops::Range<u64>| range.map(|i| format!("qymcad-mcp-{i:03}.jsonl")).collect::<Vec<_>>();
        assert_eq!(retention_selection(&recent(200, 1), now, (5, 0)), names(0..5), "5 live logs leave room for 195");
        assert_eq!(retention_selection(&recent(20, FILE_LIMIT), now, (1, 2 * FILE_LIMIT)), names(0..10), "and 128 MiB for 10 of 64 MiB");
        assert_eq!(retention_selection(&recent(3, 1), now, (250, 0)), names(0..3), "past 200 live logs, none else stays");
        assert_eq!(retention_selection(&recent(3, 1), now, (1, TOTAL_LIMIT)), names(0..3), "past 1 GiB of live logs, none else stays");
    }

    #[test]
    fn a_process_keeps_its_first_file_and_its_newest_three() {
        let temp = TempDir::new();
        let directory = temp.0.join("logs");
        let log = small_log(&directory, 2048);
        for seq in 0..120 {
            assert!(log.record(json!({"kind":"call", "seq":seq, "args":{"value":"x".repeat(100)}})), "call {seq} is written");
        }
        let files = log_files(&directory);
        assert_eq!(files.len(), 1 + KEPT_FILES, "the first file and the newest three: {files:?}");
        assert_eq!(files[0], log.path());
        assert_eq!(read_records(&files[0])[0]["kind"], "start");
        // The newest calls are all there, in order, and the last file is the one written.
        let seqs: Vec<u64> = files[1..]
            .iter()
            .flat_map(|path| read_records(path))
            .filter(|record| record["kind"] == "call")
            .map(|record| record["seq"].as_u64().unwrap())
            .collect();
        assert_eq!(seqs.last(), Some(&119));
        assert!(seqs.len() > 10 && seqs.windows(2).all(|pair| pair[1] == pair[0] + 1), "no gap among the newest: {seqs:?}");
        // The record after a removed file names a file that is gone.
        let second = read_records(&files[1]);
        assert!(!directory.join(second[0]["previous"].as_str().unwrap()).exists());
        assert!(log.record(json!({"kind":"stop"})), "the log goes on after the removals");
    }

    #[test]
    fn a_closing_line_that_cannot_be_written_leaves_no_next_file() {
        let temp = TempDir::new();
        let directory = temp.0.join("logs");
        fs::create_dir(&directory).unwrap();
        let stamp = UNIX_EPOCH + Duration::from_secs(4_000_000_000);
        let path = directory.join(file_name(stamp, std::process::id()));
        fs::write(&path, "").unwrap();
        // A first file the process cannot write to, and full to the room kept for its closing line: the next call goes on
        // in a next file, which is made, and then the closing line fails.
        let writer = LogWriter::new(File::open(&path).unwrap(), 0, 2048);
        let log = CallLog { path, writer: Arc::new(Mutex::new(writer)) }.with_rollover(stamp, std::process::id());
        {
            let mut writer = log.writer.lock().unwrap();
            writer.bytes = 2048 - writer.reserve;
        }
        assert!(!log.record(json!({"kind":"call", "seq":1, "args":{"value":"x".repeat(100)}})));
        assert!(log.writer.lock().unwrap().file.is_none(), "the log is disabled");
        assert_eq!(log_files(&directory), [log.path()], "the next file that was made is removed");
    }

    #[test]
    fn a_probe_opens_neither_a_link_nor_a_fifo() {
        let temp = TempDir::new();
        let log = temp.log(FILE_LIMIT);
        assert!(held(log.path()));
        let link = temp.0.join("qymcad-mcp-link.jsonl");
        std::os::unix::fs::symlink(log.path(), &link).unwrap();
        assert!(!held(&link), "a link is not followed");
        assert!(remove_unheld(&link).is_err());
        assert!(link.exists() && log.path().exists());
        let fifo = temp.0.join("qymcad-mcp-fifo.jsonl");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        assert!(!held(&fifo), "a FIFO is not waited on");
        assert!(remove_unheld(&fifo).is_err());
    }

    #[test]
    fn a_file_whose_lock_stays_held_is_left_for_the_next_name_and_never_waited_for() {
        let temp = TempDir::new();
        let stamp = UNIX_EPOCH + Duration::from_secs(4_000_000_000);
        let taken = temp.0.join(file_name(stamp, 7));
        let mut probes = Vec::new();
        // A probe that never lets go of the first name: an unbounded `lock()` would wait for ever, and a writer that
        // went on without the lock could have its file removed under it.
        let ((file, _), at) = create_named(&temp.0, 7, stamp, |path| {
            create_file_with(path, || {
                if path == taken.as_path() && probes.is_empty() {
                    let probe = probe(path).unwrap();
                    probe.try_lock().unwrap();
                    probes.push(probe);
                }
            })
        })
        .unwrap();
        assert_eq!(at, stamp + Duration::from_secs(1), "the log takes the next name");
        assert!(taken.exists(), "the file whose lock is held is left to its holder");
        assert!(held(&temp.0.join(file_name(at, 7))), "and the log holds the lock of the file it goes on with");
        drop(file);
    }

    /// The logs removed here never had a writer's lock: a process started by another test holds copies of this one's
    /// open files for a moment, and with them a writer's lock after the writer is dropped.
    #[test]
    fn a_log_that_may_not_be_written_is_still_asked_for_its_lock_and_removed_when_free() {
        use std::os::unix::fs::PermissionsExt;
        let temp = TempDir::new();
        let live = temp.0.join("qymcad-mcp-live.jsonl");
        let (writer, _) = create_file(&live).unwrap();
        fs::set_permissions(&live, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(held(&live), "a read-only log of a live writer is live");
        assert!(!remove_unheld(&live).unwrap());
        assert!(live.exists());
        drop(writer);
        let readonly = temp.0.join("qymcad-mcp-readonly.jsonl");
        fs::write(&readonly, b"{}\n").unwrap();
        fs::set_permissions(&readonly, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(!held(&readonly));
        assert!(remove_unheld(&readonly).unwrap(), "retention removes a read-only log, as it did before there was a lock");
        assert!(!readonly.exists());
        // No bit at all: it cannot be opened (unless the tests run as root), and goes all the same.
        let closed = temp.0.join("qymcad-mcp-closed.jsonl");
        fs::write(&closed, b"{}\n").unwrap();
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
        assert!(!held(&closed));
        assert!(remove_unheld(&closed).unwrap());
        assert!(!closed.exists());
    }

    #[test]
    fn retention_does_not_remove_a_new_file_of_the_name_it_looked_at() {
        let temp = TempDir::new();
        let path = temp.0.join("qymcad-mcp-twice.jsonl");
        fs::write(&path, b"old\n").unwrap();
        let looked = probe(&path).unwrap();
        // Another starting server removes the log meanwhile, and a writer makes its own of the same name.
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"new\n").unwrap();
        assert!(remove_looked_at(&path, &looked).unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"new\n", "the name is another file by now, and stays");
        drop(looked);
        assert!(remove_unheld(&path).unwrap());
        assert!(!path.exists());
        assert!(remove_unheld(&path).unwrap(), "a log that is gone already is no failure");
    }

    #[test]
    fn a_window_file_that_cannot_be_removed_is_tried_again_and_too_many_stop_the_log() {
        use std::os::unix::fs::PermissionsExt;
        let temp = TempDir::new();
        let closed = temp.0.join("closed");
        fs::create_dir(&closed).unwrap();
        let made = |name: &str| {
            let path = closed.join(name);
            fs::write(&path, b"{}\n").unwrap();
            let id = file_id(&fs::metadata(&path).unwrap());
            (path, id)
        };
        let kept: VecDeque<_> = (0..2 * KEPT_FILES).map(|i| made(&format!("qymcad-mcp-{i}.jsonl"))).collect();
        let first = temp.0.join("first.jsonl");
        let mut rollover =
            Rollover { directory: temp.0.clone(), pid: 1, first: first.clone(), current: first, stamp: UNIX_EPOCH, kept: kept.clone() };
        // A directory that lets nothing be removed (it does for root, who is not held by this).
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o500)).unwrap();
        let refused = fs::write(closed.join("none"), b"").is_err_and(|error| error.kind() == io::ErrorKind::PermissionDenied);
        if refused {
            assert!(!rollover.make_room(), "with all its files left the log does not go on");
            assert_eq!(rollover.kept, kept, "and each is still in the list, in order, to be tried again");
        }
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
        let _ = fs::remove_file(closed.join("none"));
        // One of them is by now another's file of the same name: it is not this process's to remove. (The old one
        // is held open, so that the new one cannot be given its inode again.)
        let _old = File::open(&kept[0].0).unwrap();
        fs::remove_file(&kept[0].0).unwrap();
        fs::write(&kept[0].0, b"another's\n").unwrap();
        assert!(rollover.make_room());
        assert_eq!(rollover.kept, kept.iter().skip(2 * KEPT_FILES - (KEPT_FILES - 1)).cloned().collect::<VecDeque<_>>());
        let left: Vec<_> = kept.iter().filter(|(path, _)| path.exists()).map(|(path, _)| path.clone()).collect();
        let expected: Vec<_> = [0, 2 * KEPT_FILES - 2, 2 * KEPT_FILES - 1].iter().map(|&i| kept[i].0.clone()).collect();
        assert_eq!(left, expected, "the newest stay, and so does the name that is another's file");
    }

    #[test]
    fn a_writer_that_locks_first_keeps_its_file_and_retention_that_locks_first_makes_it_made_again() {
        let temp = TempDir::new();
        // The writer locks first: retention finds the lock held and leaves the file.
        let (kept, _) = create_file(&temp.0.join("qymcad-mcp-kept.jsonl")).unwrap();
        assert!(!remove_unheld(&temp.0.join("qymcad-mcp-kept.jsonl")).unwrap());
        assert!(temp.0.join("qymcad-mcp-kept.jsonl").exists());
        drop(kept);
        // Retention locks first: it removes the file between its creation and its lock, and the writer makes it anew.
        let path = temp.0.join("qymcad-mcp-raced.jsonl");
        let mut made = 0;
        let (file, _) = create_file_with(&path, || {
            made += 1;
            if made == 1 {
                assert!(remove_unheld(&path).unwrap());
            }
        })
        .unwrap();
        assert_eq!(made, 2, "the file was made again once");
        assert!(path.exists(), "the writer's file is linked");
        assert!(held(&path), "and locked");
        drop(file);
        // Without a lock to be had the file is not made again for ever.
        let path = temp.0.join("qymcad-mcp-always.jsonl");
        assert!(create_file_with(&path, || {
            remove_unheld(&path).unwrap();
        })
        .is_err());
    }

    #[test]
    fn a_next_name_that_exists_is_skipped() {
        let temp = TempDir::new();
        let pid = std::process::id();
        // A first file named for a far time keeps the clock out of it: the next names are the seconds after it.
        let stamp = UNIX_EPOCH + Duration::from_secs(4_000_000_000);
        let at = |seconds| temp.0.join(file_name(stamp + Duration::from_secs(seconds), pid));
        let log = CallLog::open(at(0), 2048).unwrap().with_rollover(stamp, pid);
        fs::write(at(1), "taken").unwrap();
        fs::write(at(2), "taken").unwrap();
        for seq in 0..12 {
            assert!(log.record(json!({"kind":"call", "seq":seq, "args":{"value":"x".repeat(100)}})), "call {seq} is written");
        }
        assert_eq!(fs::read_to_string(at(1)).unwrap(), "taken");
        assert_eq!(fs::read_to_string(at(2)).unwrap(), "taken");
        assert_eq!(read_records(&at(0)).last().unwrap()["next"], base_name(&at(3)));
        assert_eq!(read_records(&at(3))[0]["kind"], "log_continued");
    }

    /// A file that is gone when it is to be removed counts as removed; any other refusal stays an error.
    #[test]
    fn a_file_gone_first_is_removed_and_another_error_is_kept() {
        let temp = TempDir::new();
        let gone = temp.0.join("gone.jsonl");
        assert!(gone_is_removed(fs::remove_file(&gone)).is_ok());
        assert!(matches!(remove_unheld(&gone), Ok(true)));
        // A log that may not be opened and is gone by the time it is unlinked: removed, not a failure.
        assert!(matches!(remove_probed(&gone, Err(io::Error::from(io::ErrorKind::PermissionDenied))), Ok(true)));
        // One that may not be opened and is there goes without its lock being asked.
        fs::write(&gone, "").unwrap();
        assert!(matches!(remove_probed(&gone, Err(io::Error::from(io::ErrorKind::PermissionDenied))), Ok(true)));
        assert!(!gone.exists());
        let refused = gone_is_removed(Err(io::Error::from(io::ErrorKind::PermissionDenied))).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    }

    /// A probe lets its lock go by name when it has done, whether it unlinked or not: the handle may live on (the
    /// caller's, or a copy in a child started at that moment), and the lock would stay with it.
    #[test]
    fn a_probe_lets_its_lock_go_while_its_handle_lives() {
        let temp = TempDir::new();
        let path = temp.0.join("log.jsonl");
        // Unlinked; the name gone before the probe has the lock.
        for gone in [false, true] {
            fs::write(&path, "x").unwrap();
            let looked_at = probe(&path).unwrap();
            let _copy = looked_at.try_clone().unwrap();
            // Another opening of the same file, to ask for the lock once the probe has done.
            let again = OpenOptions::new().append(true).open(&path).unwrap();
            if gone {
                fs::remove_file(&path).unwrap();
            }
            let removed = remove_looked_at(&path, &looked_at);
            assert!(matches!(removed, Ok(true)) && !path.exists(), "gone {gone}: {removed:?}");
            assert!(again.try_lock().is_ok(), "the lock is still held, gone: {gone}");
        }
        // A removal that is refused is an error, not a log removed: the name is a directory, which `remove_file`
        // does not remove for root either.
        let directory = temp.0.join("a-directory");
        fs::create_dir(&directory).unwrap();
        let refused = remove_looked_at(&directory, &File::open(&directory).unwrap()).unwrap_err();
        assert_ne!(refused.kind(), io::ErrorKind::NotFound, "{refused}");
        assert!(directory.is_dir());
    }

    /// What asking for the lock came to decides: held by another, nothing is removed or let go; taken, the removal is
    /// done and the lock let go after it, also when the removal is refused; not to be had, the removal is done all the
    /// same and no lock is let go.
    #[test]
    fn a_lock_is_let_go_after_the_removal_and_one_that_was_not_taken_is_not() {
        type Lock = fn() -> Result<(), fs::TryLockError>;
        let held: Lock = || Err(fs::TryLockError::WouldBlock);
        let taken: Lock = || Ok(());
        let none: Lock = || Err(fs::TryLockError::Error(io::Error::other("no locks here")));
        // The lock, whether the removal succeeds, what is returned (none: the removal's error), what is done in turn.
        type Case = (&'static str, Lock, bool, Option<bool>, &'static [&'static str]);
        let cases: [Case; 5] = [
            ("held", held, true, Some(false), &[]),
            ("taken", taken, true, Some(true), &["remove", "unlock"]),
            ("taken, the removal refused", taken, false, None, &["remove", "unlock"]),
            ("none", none, true, Some(true), &["remove"]),
            ("none, the removal refused", none, false, None, &["remove"]),
        ];
        for (case, lock, removes, expected, order) in cases {
            let done = std::cell::RefCell::new(Vec::new());
            let result = remove_after_lock(
                lock(),
                || {
                    done.borrow_mut().push("remove");
                    if removes {
                        Ok(())
                    } else {
                        Err(io::Error::from(io::ErrorKind::PermissionDenied))
                    }
                },
                || done.borrow_mut().push("unlock"),
            );
            match expected {
                Some(removed) => assert!(matches!(result, Ok(r) if r == removed), "{case}: {result:?}"),
                None => assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied, "{case}"),
            }
            assert_eq!(done.into_inner(), order, "{case}");
        }
    }

    /// What a start says: the path of the log, and after it that others may read the log when its mode lets them. The
    /// mode is that of the file the log writes, whatever the name is by then.
    #[test]
    fn a_start_says_that_others_may_read_the_log_it_writes() {
        use std::os::unix::fs::PermissionsExt;
        // What is done to the log between its opening and the note: nothing; its mode opened to others; the same and
        // the name then given to a private file; the name given to a file open to others.
        type Change = fn(&Path);
        let cases: [(&str, Change, bool); 4] = [
            ("private", |_| {}, false),
            ("open to others", |path| fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap(), true),
            (
                "open to others, the name now a private file",
                |path| {
                    fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
                    fs::remove_file(path).unwrap();
                    fs::write(path, "").unwrap();
                    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
                },
                true,
            ),
            (
                "private, the name now a file open to others",
                |path| {
                    fs::remove_file(path).unwrap();
                    fs::write(path, "").unwrap();
                    fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
                },
                false,
            ),
        ];
        for (case, change, warned) in cases {
            let temp = TempDir::new();
            let mut said = Vec::new();
            let log = CallLog::start_saying(
                Ok(Some(temp.0.clone())),
                false,
                "app note",
                |path, limit| {
                    let log = CallLog::open(path.clone(), limit)?;
                    change(&path);
                    Ok(log)
                },
                &mut |message| said.push(message.to_owned()),
            )
            .unwrap();
            let path = log.path().display().to_string();
            assert_eq!(said[0], format!("qymcad-mcp: call log: {path}"), "{case}");
            if warned {
                assert_eq!(said.len(), 2, "{case}: {said:?}");
                assert!(
                    said[1].contains(&path) && said[1].contains("has mode 644") && said[1].contains("lets other users read it"),
                    "{case}: {said:?}"
                );
            } else {
                assert_eq!(said.len(), 1, "{case}: {said:?}");
            }
        }
        // A log that is off or cannot be started says so through the same way.
        let mut said = Vec::new();
        let mut keep = |message: &str| said.push(message.to_owned());
        assert!(CallLog::start_saying(Ok(None), false, "app note", CallLog::open, &mut keep).is_none());
        assert!(CallLog::start_saying(Err(io::Error::other("no home")), false, "app note", CallLog::open, &mut keep).is_none());
        assert_eq!(said, ["qymcad-mcp: call log: off", "qymcad-mcp: call log disabled: no home"]);
    }

    /// A log whose mode lets others read is said so; one of mode 0600, or with no read bit for them, is not.
    #[test]
    fn a_log_that_others_may_read_is_said_so() {
        use std::os::unix::fs::PermissionsExt;
        let temp = TempDir::new();
        let path = temp.0.join("log.jsonl");
        fs::write(&path, "").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(open_to_others(&path, &fs::metadata(&path).unwrap()), None);
        for mode in [0o620, 0o601, 0o633] {
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(open_to_others(&path, &fs::metadata(&path).unwrap()), None, "{mode:o}");
        }
        for (mode, shown) in [(0o644, "644"), (0o604, "604"), (0o660, "660")] {
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            let said = open_to_others(&path, &fs::metadata(&path).unwrap()).unwrap();
            assert!(said.contains(&format!("has mode {shown}")) && said.contains("lets other users read it"), "{said}");
        }
    }

    #[test]
    fn sizes_that_overflow_are_summed_saturating() {
        let now = UNIX_EPOCH + Duration::from_secs(100 * 86400);
        let files = [("qymcad-mcp-a.jsonl".to_string(), now, u64::MAX), ("qymcad-mcp-b.jsonl".to_string(), now, u64::MAX)];
        assert_eq!(retention_selection(&files, now, (0, u64::MAX)), ["qymcad-mcp-a.jsonl", "qymcad-mcp-b.jsonl"]);
        assert_eq!(retention_selection(&files[..1], now, (0, 0)), ["qymcad-mcp-a.jsonl"]);
    }
}
