# Upgrading the pinned QymCAD release

Do this only for a published QymCAD release (the app ships as release builds; ADR 0003).

What is pinned, in three places that must agree:
- the QymCAD crates: 21 `qymcad-*` git dependencies in `[workspace.dependencies]` of the root `Cargo.toml`, all with
  the same `tag = "v<release>"`; `Cargo.lock` records the commit;
- the kernel: `OCCT_REPO` and `OCCT_COMMIT` in `scripts/build-occt.sh`, which are the fork and commit QymCAD pins for
  that tag;
- the release number: `QYMCAD_VERSION` in `crates/engine/src/lib.rs` and the workspace `version` in `Cargo.toml`
  (equal to it, or `<release>.N` for a server fix; a unit test checks this).

## Steps

1. **Read what changed upstream.** `gh api repos/QymIs-Tech/QymCAD/compare/<old>...<new> --jq '.commits[].commit.message'`
   and the release notes. Note anything touching `qymcad-session` (the door this server uses), `qymcad-ops` (the
   requests), `qymcad-doc` and `qymcad-io` (records and the file format), `qymcad-compat` (how older files are
   brought up), `qymcad-rebuild` and `qymcad-occt` (building, naming, the kernel bridge), the kernel pin in
   `packaging/occt.env`, and the English catalogue (`i18n/en`): the engine matches a few message keys and the tests
   assert some of QymCAD's wording. If the file-format schema number moves, plan the file checks of step 8 first.

2. **Move the pin.** Set the new tag in all 21 `qymcad-*` entries of the root `Cargo.toml`, `QYMCAD_VERSION` in
   `crates/engine/src/lib.rs`, and the workspace `version` to the same release number. Let Cargo re-resolve (run
   `cargo update -p qymcad-session` if the build does not do it) and check that every `qymcad-*` package in
   `Cargo.lock` names the new tag and one commit.

3. **Rebuild the kernel.** Read `packaging/occt.env` in the new QymCAD tag (the fork repository and commit) and put
   them in `OCCT_REPO` and `OCCT_COMMIT` of `scripts/build-occt.sh`, with the tag name in its comment. Compare the
   cmake options of the script with the "The kernel" section of QymCAD's `packaging/README.md` and update them if they
   differ. Then run `scripts/build-occt.sh` (about 25 minutes, 120 MB; it installs under
   `~/.local/opt/qymcad-occt/<commit>` and relinks `./.occt`). The previous install stays where it is and can be
   deleted once nothing needs it. The kernel bridge in QymCAD warns at build time when the OCCT version differs from
   the one it expects; do not go on past that warning.

4. **Build.** `cargo build`. Fix compile errors in `crates/engine` only: `crates/mcp` must not import any QymCAD crate.

5. **Run the gate.** `scripts/check.sh` (fmt, clippy, all tests). Sort the red tests before changing any of them:
   - A golden test (`crates/engine/tests/it/golden_*.rs`) that moves a volume, a box or a face count: a kernel or
     naming change. Find out whether the new value is right before updating it, and say so in the CHANGELOG.
   - A test that asserts QymCAD's wording: the catalogue changed; update the text if the meaning is the same.
   - A probe (`findings_recheck.rs`, `findings_sketch.rs` and the regression files beside them) that pins a QymCAD
     defect or property: it is red when the app changed. See step 6.
   - `docs_fresh.rs` in `crates/mcp/tests/it`: `docs/TOOLS.md` is stale. Regenerate it with
     `cargo run -p qymcad-mcp -- --dump-tools > docs/TOOLS.md`.

6. **Re-verify FINDINGS.** The table at the end of `docs/FINDINGS.md` gives each entry's status on the pinned release.
   For each entry, run its probe (named in its "On v..." line), and write a new "On v<new release>" line with the
   status. Entries "live in 0.2, server guards" are where the server makes up for the app: when the probe shows the app
   fixed the defect, switch the guard off, run the whole suite on the new release, and remove the guard only if the
   tests stay green; add an assertion that is red with the guard restored. Entries "live in 0.2, not guarded" and "not
   rechecked" are the cheapest to settle now. Do not renumber or delete an entry: code and tests refer to F-numbers.

7. **Re-read the upstream paths the engine leans on.** Engine comments cite QymCAD source paths. Find them with
   `rg 'qymcad-[a-z-]+/src' crates/engine/src` and re-read the ones a behaviour rests on: the native history steps
   an edit adds on its own (`qymcad-session/src/lay.rs`, which the step budget in `history.rs` reserves for), the
   session's own undo after a rebuild fault (`qymcad-session/src/rollback.rs`), what a save does beside its destination
   (`qymcad-session/src/files.rs`), what the STEP reader opens by itself, the writers behind `export`, the solve's
   joint states (`qymcad-rebuild/src/holding.rs`) and how a switched-off node passes its source through
   (`qymcad-rebuild/src/pass.rs`). Line numbers in the comments drift; the behaviour is what to check.

8. **Check files across the pin.**
   - Open the fixtures written by QymCAD 0.1.x (`crates/engine/tests/fixtures`) with the new release and compare
     bodies, volumes and notes; the golden tests that open them must stay green.
   - Save a part with the previous server release before the bump and open it with the new one, and in the other direction
     if the schema moved: a file-format number that does not change says nothing about compatibility. Record
     in README "Versions and compatibility" what does not open in what.
   - Keep the rule that the server never writes a user's file except through the staged, backed-up save of
     `files.rs`; re-run the backup tests after any change in QymCAD's save path.

9. **Check by eye in the app.** Install the same QymCAD.app release; the server's startup line on stderr, and
   `initialize.instructions`, say whether the installed app matches. Build a part with the server, `doc_save` it, open
   it with File > Open in the app, change a parameter and confirm the part rebuilds. Open a file saved by the app
   with `doc_open` and compare `doc_info` with what the app shows.

10. **Release.** Add the row to README "Versions and compatibility" and update "Changes for tool users" if a tool
    behaves differently; write the CHANGELOG entry (mark an incompatible change as such); regenerate `docs/TOOLS.md`;
    tag the release `v<QymCAD release>` (or `v<QymCAD release>.N` for a server fix).

## Lessons that still apply
- Behaviour that the app reports as green is not proof: keep the boundary checks (`report.rs`, `result_checks.rs`)
  and add one when a probe shows a new silent defect.
- Before removing a workaround, disable it and run the whole suite on the new release; remove it only when its tests
  stay green.
- Capture real saved parts with the old server first (volumes, boxes, face and edge names), then compare after opening
  and after a full rebuild on the new release.
- A probe test pins what the app does today, not what it should do. When a probe goes red, decide first whether the
  app or the server changed.
