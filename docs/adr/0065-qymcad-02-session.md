# ADR 0065: Use the QymCAD 0.2 session for edits and file persistence

- Status: accepted for port stage 1b (2026-12-12)

## Context

QymCAD 0.2 owns the committed document, derived bodies, operations, native history and file jobs in
`qymcad_session::Session`. An accepted request can commit a failed node or produce a follow-up projection step.
The native save path also removes the autosave beside its destination.

## Decision

Use an Inline native session with an isolated Home, autosave disabled and an embedded English catalogue.
Run edits through `OpRequest`. At each tool boundary record the settled key, undo depth and faults. Compare the
settled result with this baseline, including failed and unbuilt nodes. Rewind a refused call with `take_back`
and verify the restored key. Walk every native step in each retained server undo/redo group and verify the
destination key. Keep call metadata for the last 16 groups and use the native cap to drop the older prefix.

Open user files in a fresh session. Save with the native file job into a private directory. Once QymCAD confirms
the written key, publish the staged archive, retaining previous destination bytes in `.qcad.bak`. Keep the
external path and the first body-producing timeline node separately from native file state and modelling history.

## Consequences

Server groups account for automatic native steps. Native `take_back` restores the head but discards a previous
redo branch and does not roll back the allocator. A boundary mismatch is an internal error and the engine
requires a new destination for any recovery save. The publish operation changes the destination atomically on
one filesystem, including after a cross-device staging copy. Backup and destination are two separate renames.
The stage report describes the remaining wire-format and native API limits.
