# Backlog

Known follow-ups that were consciously deferred. None is reachable as a defect today.

- `batch` closes its undo group through `state.doc()?` (`crates/mcp/src/tools/batch.rs`). No step allowed in a batch
  replaces the session, so the snapshot is always restored or finished. If one ever could, hold the session across
  execute and finish, or use a guard that finishes on drop.
- `tools/list` is within 100 bytes of its budget of 220,000 (`crates/mcp/tests/it/tools_list_budget.rs`): the next
  longer description needs a shorter one elsewhere, or a decision to raise the budget.
- The server refuses a new parameter or named dimension that differs from an existing one only by letter case (ADR
  0021), comparing by Unicode lowercase: `ss` and `ß`, or `σ` and `ς`, are not twins. QymCAD itself holds names of
  another case apart (`params::tests`), so the guard is the server's own and full case folding would not mirror the
  app. Dropping the guard to mirror the app is a decision, not a fix.
- The call log's directory is trimmed only when a server starts (ADR 0018): until the next start every running
  server can add up to 256 MiB (448 MiB one that cannot remove its own files), so 1 GiB is what a start leaves, not a
  ceiling. Trimming when a log goes on into a next file would hold it closer; live logs alone can still pass it.
- A live server's log is known by its advisory lock. Where the lock of another process may not be seen (some network
  mounts) or the log may not be opened (another user's, in a shared directory), retention goes by age and size alone
  and can remove a live log. The directory is meant to be one user's, on a local disk.

## Security audit, deferred (round S)
Found by the security audit of the 0.2 port and left for later; each is a resource or durability limit, not a way past
a path check.
- The server sets no budget of triangles, memory or time for a mesh export (the app's writers have their own format
  limits). A budget could only act when QymCAD's kernel is done, since the count of an exact body is not known before,
  and the kernel is the cost: on a curved face its time grows nearly with the square of the face's triangles (a sphere
  of 320,000 triangles at `quality: max`: 8 s; of a million: minutes and gigabytes) and its question cannot be stopped
  (QymCAD issue #446). The kernel no longer meshes a body twice (`export_meshes.rs`), at the price of one more copy of
  each mesh from the app's question to the server's; the server's own joining and writing stay unbounded.
- A mesh export of many clones is still quadratic in the app's writer: its own `repeated`
  (`qymcad-session/src/export.rs`) searches the nodes before each clone for its source. The server's `laid`
  (`export.rs`) no longer does, and cannot change the app's.

## Decided: left as the releases have it
Weighed on 2026-12-16; each stays as it is. A change would refuse or alter what a release answers.
- `topology`'s `limit` has no upper bound (`tools/topology.rs`): a caller that asks for every row of a body of 10^5
  faces gets a reply of tens of MiB in one message. The body is read whole, in one pass, whatever the `limit`; what a
  huge `limit` adds is the size of the reply. A bound would refuse or cut short what the release answers, and a reply
  that large is not expected often.
- Undo history keeps each call's arguments whole (`history.rs`): 16 groups bound the count, not their size (a message
  is at most 8 MiB of text, so 128 MiB of text; parsed, it takes more). Not keeping large ones would change what
  `undo` returns (`undone.arguments`).
- A name may hold format characters (U+202E turns the text after it around, U+200B shows nothing): `char::is_control`
  does not count them, and the app takes them. Refusing them would refuse a name a release took, and the emoji flags
  that are spelt with tag characters.
