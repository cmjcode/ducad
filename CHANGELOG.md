# Changelog

All notable changes to **DuCAD Studio** (`ducad`, `ducad-cli`, `ducad-mcp`, and workspace crates) are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased] (target 0.9.0)

Versions 0.8.1 to 0.8.3 were bumped in-tree but never tagged; their changes are listed here.

### Fixed
- macOS release DMGs are always notarized and stapled: `build_macos.sh` checks the Apple credentials before building, stops when notarization fails, and refuses to upload a DMG without a ticket. The 0.10.1 DMG was signed but not notarized, so Gatekeeper blocked it.
- App icon no longer shows a black background on macOS and Windows; it is a white rounded plate with transparent corners.
- Status messages (import/export results, failed operations, autosave recovery) are visible again as a small stack under the canvas status pill; they had been set but never shown since the toast stack was removed.
- Dimension pills on iPad accept a Pencil tap that slips a few pixels (`TapResponse::tapped`, 14 px slop) instead of ignoring it.
- Activity history is kept per document and survives restarts; it used to be wiped on every launch and when opening a file.
- Drawing golden file restored to the structural format the test expects (CI on `main` had been failing on it).
- Release workflow: the update-signing step never ran (a step's `if` cannot read its own `env`); it now signs when the key is configured and fails loudly when only the public key is set.

### Added
- STEP/IGES/mesh imports show a busy indicator with elapsed time and a **Cancel** button; each import runs on its own thread, so a cancelled large file no longer blocks later imports.
- Crash dialog **Report…** button opens a prefilled GitHub issue (version, OS, action, message; never the document contents).
- `scripts/update-signing-setup.sh` to create the Minisign key pair and, on request, store it as GitHub secrets.
- macOS joins the blocking CI matrix; `.gitattributes` normalises line endings (fixes Windows `schema_file_is_up_to_date`).

### Removed
- MNEMONIC memory integration: the `memory` Cargo feature and `ducad-app/src/memory.rs`, the `mnemonic` MCP server in `.mcp.json`, its install line in `make install-agent-tools`, `scripts/init_memory_vault.sh`, and the eval runner's `--with-memory` option. The dependency had no license and pulled vulnerable `zip 8.6` / `calamine` / `pulldown-cmark` / `cfb` into the lockfile, which kept CI's `cargo-deny` red; no release build enabled it. The firm profile fallback `~/DUCAD-Memory/Standards/firm.json` is unchanged.

### Changed
- Dependencies moved to their latest releases (all open Dependabot PRs, #19–#25 and #32): `eframe`/`egui`/`egui-wgpu` 0.36 → 0.38, `epaint_default_fonts` 0.38, `resvg`/`usvg` 0.48 → 0.51, `schemars` 0.8 → 1.2, `criterion` 0.5 → 0.8, `dirs` 6 → 7, `miniz_oxide` 0.8 → 0.9, `pollster` 0.4 → 1.0, plus the minor/patch group (`zip` 9.10, `i_overlay` 9.5, `kurbo`, `glam`, `serde`, `clap`, `chrono`, …). wgpu stays on 30, shared with TextureCraft.
- `egui_icons` is vendored in `vendors/egui_icons` with egui 0.38 until a matching release is on crates.io.
- The op schema (`ops.schema.json`, `get_schema`) keeps its draft-07 shape (`definitions`, single-value `enum`) under schemars 1.x. `Load` and `ThermalBc` variants no longer carry `additionalProperties: false`, which made every valid load with `id`/`faces` fail strict validation.
- `rusqlite` 0.40 → 0.44 (it was held back only to share `libsqlite3-sys` with MNEMONIC); the `RUSTSEC-2026-0459` exception is gone.

### Performance
- Replay checkpoint cache in `ducad-engine`: undo, append and edits of downstream parameters resume from the deepest unchanged prefix instead of replaying the whole oplog (`DUCAD_REPLAY_CACHE=0` disables it).
- Hole op: validity/sheet checks are cached per shape and batched cutters are checked for overlap geometrically instead of by volume measurement.

### Security
- Unified repository license metadata to `AGPL-3.0-only` with bundled third-party attribution (`NOTICE` for SolidCraft, truck, matext4cgmath, and TextureCraft) across all archives and Windows MSI installers.
- Added `SECURITY.md` vulnerability disclosure policy, `.github/dependabot.yml`, and blocking `cargo deny check` + `release-gate.sh` verification in `.github/workflows/release.yml` and `scripts/release-tag.sh`.
- Upgraded `zip` (`9.5.1`) and `rustls` / `rustls-webpki` / `webpki-roots` to resolve security advisories.
- Hardened `ducad-cloud` client session storage (`0700` config dir, `0600` `session.json` permissions on Unix) and removed OAuth ticket/URL logging at `info` level.
- Added Ed25519 / Minisign manifest signature verification (`<package>.sha256.minisig` / `.sig`) in `ducad-update`.

### Added
- In-app permanent account deletion (**Delete Account** with explicit confirmation in `AccountDrawer` and `CloudSession::delete_account` calling `DELETE /api/v1/users/me`).
- English user, CLI, MCP, and Hardware CI documentation (`ducad-editor/docs/GUIDE_EN.md`).
- Cross-platform structural golden verification for 2D engineering drawing sheets (`drawing_golden`) alongside per-platform byte hashes.

### Changed
- Scoped active release targets to Linux `x86_64`, Windows `x86_64`, and macOS `arm64`; marked `ducad-android` and `aur/ducad` as paused, and labeled `ducad-photoreal`, modal/buckling/thermal FEA, `ducad-ink` freehand, Vector mode, and Cloud Sync as **Experimental**.
- Removed dead legacy UI modules (`feature_inspector`, `radial_menu`, unused `tool_popups` modals, and unused `history_drawer` widget) and hid the unimplemented desktop `palm_rejection` toggle.
- Replaced inaccurate `"CAD/CAM"` title-block and SVG generator strings with `"DUCAD Studio"` / `"DuCAD"` (DuCAD does not generate CNC G-code toolpaths).

---

## [0.8.0] - 2026-10-30

### Added
- Pure-Rust B-rep solid modeling kernel integration (**SolidCraft** on **truck**, vendored in-tree) replacing C++ OpenCASCADE dependencies.
- Shared atomic parametric oplog engine (`ducad-engine`) powering the desktop GUI (`ducad-app`), headless CLI (`ducad-cli`), and MCP server (`ducad-mcp`).
- Semantic topology selector DSL (`faces`, `edges`, directional/geometric filters) for resilient parametric history replay.
- 2D Engineering Drawing workbench with Hidden Line Removal (HLR), section views, detail views, BOM tables, callout balloons, and `SVG` / `PDF` / `DXF` export.
- Engineering assertion checks, DFM printability analysis, clash detection, and linear static FEA (`ducad-sim`).
- Complete bilingual localization (`en-US` and `id-ID` via `ducad-i18n`) and self-updater (`ducad-update`) for Windows, Linux, and macOS.

