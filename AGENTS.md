# Working on qymcad-mcp (for AI agents and humans)

qymcad-mcp is an MCP stdio server that builds native, parametric [QymCAD](https://github.com/QymIs-Tech/QymCAD)
parts (`.qcad`) headlessly, so an agent can model and a person can then edit the parameters in the QymCAD app.

## Before you change anything
1. Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) (layers, data flow) and [docs/FINDINGS.md](docs/FINDINGS.md)
   (QymCAD behaviour we depend on — most bugs here are a forgotten finding).
2. Check the pinned QymCAD version: `[workspace.dependencies]` in `Cargo.toml` and `QYMCAD_VERSION` in
   `crates/engine/src/lib.rs`. They must agree, and the installed QymCAD.app must be the same release.

## Build and test
- Prerequisites (macOS): `brew install cmake`, a C++17 compiler (Xcode command line tools), Rust 1.89+ via rustup.
- Build the QymCAD OCCT fork once: `scripts/build-occt.sh` (about 25 minutes, 120 MB). It installs under
  `~/.local/opt/qymcad-occt/<commit>` and links it as `./.occt`, which `.cargo/config.toml` points
  `OCCT_INCLUDE_DIR` / `OCCT_LIB_DIR` at. Set those variables to use another build. Nothing compiles without it.
- `scripts/check.sh` runs `cargo fmt --check`, `cargo clippy -D warnings` and all tests. It must be green before every commit.
- Integration tests live in one binary per crate (`crates/engine/tests/it/`, `crates/mcp/tests/it/`); each file is a
  module listed in that `main.rs`, so a new test file must be added there. Run one module with
  `cargo test -p qymcad-engine --test it golden_stage2::`, unit tests with `cargo test -p qymcad-engine --lib`.

## Rules
- **All QymCAD API calls live in `crates/engine`.** The `mcp` crate never imports `qymcad_*` directly. An
  upgrade of QymCAD must touch only the engine (and tests/docs).
- **Every behaviour of QymCAD you rely on goes into docs/FINDINGS.md** with evidence (test, observation or
  source path). A guess is not a finding.
- **Every modelling feature has a golden test** (`crates/engine/tests/it/golden_*.rs`) that builds a part and
  checks volume/bbox against a hand-computed or reference value. These are what catch QymCAD regressions.
- **Parameter names and expressions are case-sensitive** and match exactly, as in the app since v0.1.1-dev.20261026; a new name that differs from an existing one only by case is refused (ADR 0021, FINDINGS F-001). Do not lowercase.
- **Never trust "a shape exists"** — check the rebuild errors and the health the call returns (F-008).
- Significant decisions get an ADR in `docs/adr/` (copy the format of the existing ones).
- Tool schemas are generated from Rust types; after changing a tool run `cargo run -p qymcad-mcp -- --dump-tools
  > docs/TOOLS.md` (`crates/mcp/tests/it/docs_fresh.rs` fails when it is stale).
- MCP layer rules: argument structs `deny_unknown_fields`; doc comments on every field (they become the schema
  descriptions the model reads); a tool failure is `Err(String)` (→ `isError: true`), never a panic.
- Keep CHANGELOG.md updated under `Unreleased`.
- Diagnose broken sessions with the per-process JSONL call log (README); binary-spawning tests must set `QYMCAD_MCP_LOG=off`, except isolated call-log tests.

## Upgrading QymCAD
Follow [docs/UPGRADING.md](docs/UPGRADING.md). Never bump the tag without running the golden tests and the
manual GUI check listed there.
