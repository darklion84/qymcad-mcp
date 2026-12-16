# ADR 0018: Persistent local call log for each stdio server process

- Status: accepted (2026-10-11).

## Context
When a later session returns wrong geometry, reports an error, crashes or hangs, the client's transcript is
the only available record. It need not preserve what the server actually received or answered, and may omit
stderr. We need an ordered record on local disk, including a call that never returned, without changing tool
behavior or adding dependencies to the synchronous transport (ADR 0002).

## Decision
- Log every stdio server process by default. `QYMCAD_MCP_LOG` selects a directory; unset or empty uses
  `~/Library/Logs/qymcad-mcp/` on macOS, otherwise `$XDG_STATE_HOME/qymcad-mcp/` or
  `~/.local/state/qymcad-mcp/`. Case-insensitive `off`, `0`, `false` and `no` disable logging and create no
  directory. Create the selected directory with `create_dir_all`. `--version` and `--dump-tools` never open
  a log or run retention.
- Open one append-mode file named `qymcad-mcp-YYYYMMDDTHHMMSSZ-pid.jsonl`, using UTC and
  `std::process::id()`. Every record has `t` (UTC RFC 3339 with milliseconds) and `kind`. UTC formatting uses
  Howard Hinnant's civil-date conversion from days since the Unix epoch, tested against fixed instants;
  directory and time handling use the standard library, with no new crates.
- Record `start` with server/QymCAD versions, pid, cwd, installed-app note and log path. If cwd lookup fails
  (for example, the working directory was deleted), record `cwd: null` and keep logging. Record `initialize`
  with client info and requested/answered protocol versions. Assign sequence numbers only to recognized
  tool calls; write `call` with the received arguments **before** invoking the tool, then `result` with the
  same sequence/tool, elapsed milliseconds, error flag and result content. Keep text content; replace every
  image with its MIME type and `base64_bytes`, meaning the original base64 string's UTF-8 byte length, never its data.
- Record `rpc_error` with code, message, request id and method when known, including parse failures of
  non-JSON input. A panic hook installed by `main` shares the logger with the transport and records message,
  source location and thread before chaining the previous hook. Handle a poisoned mutex without panicking.
  Record transport `stop` with `eof` or `io_error` and its error text. Ignore notifications, cancellations,
  `ping` and `tools/list` to keep the log useful.
- Serialize each entire JSON object plus newline, then make one `write_all` call on an unbuffered `File`.
  No `BufWriter` and no per-line fsync. Completed writes remain on disk if the server process dies; this is
  not a promise of durability through power loss. A `call` without its matching `result` is the signature of
  a call that crashed or hung, unless logging stopped due to an I/O failure or the file limit.
- Limit a serialized record, including newline, to less than 256 KiB. Truncate the largest string fields on
  UTF-8 boundaries with `…[truncated N bytes]` markers, preserving valid JSON. If numeric arrays, huge object
  keys or other structural data cannot be bounded by cutting string values, replace the largest field with
  a marked prefix of its serialized JSON text. The strict line-size bound takes priority over retaining that
  field's original type. Cache unchanged field sizes and cap truncation at 32 iterations; if the record
  still cannot fit, return a marked envelope retaining a bounded kind and timestamp. Bound each file to 64 MiB,
  reserving room for one final timestamped `log_limit` record before the log goes on in a next file or, when it
  cannot (see the update below), stops. Report the stop once on stderr.
- Before opening the new file, remove matching regular `qymcad-mcp-*.jsonl` files whose mtime is older than
  30 days, then delete the oldest above a cap of 200 previous files, then the oldest until the rest plus a
  full new file fit in 1 GiB. The walk runs newest first and, once one file is rejected, removes every older
  one. The new file is not counted. Never
  remove foreign files, directories or symlinks. Ignore deletion errors and report them at most once.
- Directory/file creation or write failure reports `qymcad-mcp: call log disabled: <reason>` once on stderr
  and disables logging for the process while serving continues. Print `off` on stderr when explicitly disabled;
  print the active path only after successfully writing the `start` record. A startup write failure returns
  no logger and emits only the disable note, with no advertised path. In `main`, use `instructions_with_log`
  with the active log's path to append exactly
  `"\nCall log of this server process (JSONL, for diagnosing problems): <path>."` to
  `initialize.result.instructions`; append nothing when logging is off. This sentence is the only permitted
  protocol-output difference between logging on and off: all other initialize fields match, and every
  response after initialize is byte-identical (compare raw lines without normalization). The original
  instruction helper stays usable from tests; generated tool schemas and docs remain unaffected.
- Logs contain tool arguments/results (file paths, parameter values, error texts) and process/client metadata.
  They stay on local disk; nothing is sent anywhere. Document the default and opt-out in README and SECURITY.
  Tests spawning the server disable logging, except call-log tests with fresh temporary directories.

## Alternatives considered
- **stderr only:** the MCP client can drop it, and it does not reliably preserve requests/results after a
  failed session.
- **Environment opt-in:** logging would be off when an unexpected future failure makes it necessary.
- **Tracing/OTel crates:** dependency weight and runtime/configuration machinery are unnecessary for a
  single-user local tool with synchronous calls and a JSONL file.

## Consequences
- Failures can be diagnosed from ordered requests, answers and timings independently of the client transcript.
  Abrupt exits and hangs remain diagnosable without a successful shutdown record or a Rust panic hook firing.
- Image payloads and oversized text are intentionally omitted/truncated; this diagnostic log is not a complete
  replay archive. After a write failure, or a size limit with no next file to go on in, later calls have no log records.
- The logging module belongs to `crates/mcp`; QymCAD API calls remain entirely inside `crates/engine`.
  Timestamp, truncation, image-redaction and retention selection are pure functions with unit coverage; I/O is thin.

## Update (round C2)
- A file at its 64 MiB limit no longer ends the log: it is closed with a `log_continues` record naming the next file
  (by name: the files stand in one directory; `qymcad-mcp-<UTC time>-<pid>.jsonl`, the time a second or more after the
  file before, the next second when a file has that name, so the names sort in the order written and fit the first's
  form), and the process writes on in it, which starts with a `log_continued` record (`previous`, `first`). The path
  announced at start stays the first file's. The log stops, with the `log_limit` record above, when the next file
  cannot be made or its first line cannot be written (then the next file is removed). When the closing line itself
  cannot be written the next file is removed too and the log is disabled as after any failed write, with no
  `log_limit` record.
- A process keeps its first file and its newest three: 4 files of 64 MiB each. Before it makes a next file it
  removes its own oldest after the first, each only while its name is still the file the process made (device and
  inode: the name can by then be another server's file), and without asking for a lock, since the file is its own and
  closed. A file already gone is not an error; the `log_continued` of the oldest one kept names a file that is gone.
  A file that cannot be removed stays listed and is tried again the next time; with six files after the first left
  the log does not go on and stops with `log_limit`, so a process never holds more than 7 files (448 MiB) of those
  it made and wrote on in. Room is made before the next file: when that then cannot be made, the log ends with one
  file of history less.
  Retention of the directory still runs only when a server starts.
- Each file is locked (`File::try_lock`, advisory, kept while the file is open) when created. The lock is never
  waited for without a bound: it is tried 50 times a millisecond apart, and a file whose lock stays held by another
  process is left to that process and the log takes the next name, so a writer never writes on in a file it does not
  hold. Where the file system has no locks the file is used unlocked. Retention removes a log only while it holds
  the lock on it (it opens the file for appending, or for reading when it may not be written to, never through a link
  at the file's own name and never waiting on a FIFO, takes the lock, unlinks, lets go) and only while the name is
  still the file it locked: of two servers that start together, the second finds the name gone or a writer's new
  file under it, and leaves that, and counts a log whose lock is held first against 200 files and
  1 GiB: a live server's log is not removed, and live logs alone can exceed the limits. A lock counts as held when it
  is refused three times a millisecond apart, so that the probe of another starting server is not taken for a live
  one. A probe lets its lock go by unlocking, not only by closing: a child process started at that moment holds a
  copy of the handle until it runs its program, and the lock would stay with the copy. A writer that finds its new
  file unlinked by such a removal before it had the lock makes it again. A new file is given mode 0600 whatever the
  umask, so that its own user can always open it to ask for the lock; where the file system keeps no modes (FAT: the
  mount gives them) the file has the modes of the mount, as a log there always had, and the note at start says when
  the file's mode lets other users read it (asked of the open file, not of its name).
  Only a lock refused as held marks a live log: where a file cannot be locked at all, or may not be opened at all,
  retention removes by age and size alone, as before, so the directory stays bounded.
- Retention leaves room for a full log of the starting server, 256 MiB (it left one file, 64 MiB). The 1 GiB is what
  a start leaves behind: every running server can add up to 256 MiB before the next start.
- Not covered: a file system where the lock of another process may not be seen (NFS, SMB), a server of an earlier release
  (it holds no lock), a live server's earlier files (only the file written now is locked), and a log that may not
  be opened, such as another user's in a shared directory: it cannot be asked for its lock, and leaving it would let
  the directory grow without bound, so it goes by age and size as every log did. The directory is meant for one user
  (the server makes it with mode 0700).
- Left as they are: retention is one pass over what a start sees (two servers that start together each count the
  same logs; a log locked between the look and the removal is not replaced by another); a write that fails part way
  can leave a partial last line or an empty next file; a name given up because its lock stayed held leaves an empty
  file for retention; any error of the lock other than "held" is taken as a file system without locks; retention
  leaves room for 4 files of the starting server, not for the 7 of one that cannot remove its own; on a file system
  that takes the mode at creation but refuses to change it, a umask that takes the owner's own bits away leaves a log
  its user cannot open, which retention removes by age and size as any log it cannot ask; a file of the window that
  is not found when it is to be removed is taken as gone, also when its directory was only moved away for a moment.
