# Axiom UI Engineering Worklog

Repository: `D:\Axiom_UI` (`https://github.com/gino07172002/Axiom_UI.git`)  
Audited Axiom Engine HEAD: `d372853aad08feda04102d93aa57bdba8b1fcf35` (`D:\rust_learn`, `plugin-sdk-m5.1`)  
Toolchain: `rustc 1.99.1` / `cargo 1.99.1` (Windows GNU / MinGW64, caches pinned to `D:`)

---

## M0 — Repository Audit, Architecture Decisions, Crate Boundaries & Workspace Bootstrap

- **Date:** 2026-12-16
- **Scope:**
  - Audited `D:\rust_learn` across `axiom-core` (`ui.document`, `ui_theme.rs`, `ui_template.rs`, `ops_ui.rs`, `acl.rs`, `protocol.rs`, `store.rs`, `local.rs`, `typed_schema.rs`), `axiom-runtime` (`egui 0.31`, `egui_dock 0.16.0`, `bound_ui.rs`, `ui.rs`, `ui_effects.rs`, `nameplate.rs`, `editor/*` 21 tabs + `parity.rs`, `render.rs` `wgpu 24.0.5`, `app.rs` `winit 0.30.13`, `gamepad.rs`), and Plugin SDK (`world.rs`, `registry.rs`, `shader.rs`, `packaging.rs`, `checkpoint.rs`).
  - Produced [docs/M0-AUDIT.md](docs/M0-AUDIT.md), [docs/adr/ADR-0001-0012-architecture-principles.md](docs/adr/ADR-0001-0012-architecture-principles.md), and [docs/adr/ADR-0013-0014-m0-integration.md](docs/adr/ADR-0013-0014-m0-integration.md).
  - Imported research handoff (`SPECIFICATION.md`, `CONFORMANCE.csv`, `README.md`, v0.2/v0.4/v0.5 text & JSON fixtures) into `docs/research/axiom-ui/`.
  - Compressed `Axiom UI Anime Tech Sticker.png` (1672x941, 1,101 KB) to `assets/axiom-ui-logo.jpg` (1200x675, 85.3 KB, JPEG Q84) and embedded it in `README.md`.
  - Created 6-crate Cargo workspace (`axiom-ui-core`, `axiom-ui-authoring`, `axiom-ui-render`, `axiom-ui-platform`, `axiom-ui-widgets`, `axiom-ui-axiom-adapter`) aligned 1:1 with Axiom's `wgpu 24` / `winit 0.30` / `glam 0.29` dependency versions.
  - Added automated `ARCH-01` boundary checker `scripts/check-deps.ps1` and standalone sample `standalone_smoke`.
- **Verification:**
  - `.\scripts\check-deps.ps1` -> **PASS** (`axiom-ui-core`: 21 deps, `authoring`: 31, `render`: 134, `platform`: 248, `widgets`: 32, `axiom-adapter`: 33; **0 forbidden** deps).
  - `cargo run -p axiom-ui-widgets --example standalone_smoke --offline` -> **PASS** (`schema_version=1`, zero game runtime dependency).
  - `cargo clippy --workspace --all-targets --offline -- -D warnings` -> **PASS** (0 warnings).
  - `CONFORMANCE.csv`: `ARCH-01` -> **Native-pass**.
- **Open items entering M1:** Implement canonical Typed IR, Property/Widget/Layout Registry, AUL parser/formatter/compiler, atomic property + structural patch store, Undo/Redo, and scope-separated persistence.

---

## M1 — Canonical Typed IR, Extensible Catalog, AUL Parser/Formatter & Transactional Patch Store

- **Date:** 2026-12-16
- **Architecture & Modules Implemented:**
  - `axiom-ui-core`: `types.rs` (`SourceSpan`, `Diagnostic`, `Color` with sRGB/linear/HSL/hex, `Length`, `Insets`, `Rect`, `Affine2D`, `Shape` with `EvenOdd`/`NonZero` polygon/circle/rect/sector hit, `LinearGradient`, `DirtyFlags`, finite-enforced `TypedValue` & `ValueType`), `catalog.rs` (extensible `Catalog` property/node-kind/theme/layout/material registry with canonical alias normalization `w->width`, `h->height`, `bg->background`, `pad->padding`, `sw->stroke_width`), `ir.rs` (`AuthorDocument`, `CompiledTemplate`, `IrNode`, `PropValue`, `StateRule`, `TransitionRule`, `ComponentDef`, `StyleDef`, `BehaviorDef`, `SkinDef`).
  - `axiom-ui-authoring`: `parser.rs` (two-space indentation AUL parser with exact `SourceSpan` errors, `with` expansion, `component`/`style`/`behavior`, `for`/`repeat`/`if`, state rules, `transition`, bindings/actions), `compiler.rs` (symbol resolution, type checking, cycle-checked component expansion, canonical normalization, ID indexing), `formatter.rs` (deterministic canonical AUL printer preserving semantic order), `patch.rs` (`DocumentStore`, `EditScope` separation, atomic property + structural `PatchOp`, AUL text patch parser for v0.2 & v1 syntax, monotonic revision Undo/Redo), `persistence.rs` (atomic temp-fsync-rename disk persistence with SHA-256 checksum & deterministic journal replay).
- **Verification:**
  - `cargo test --workspace --offline` -> **PASS** (7/7 M1 conformance test groups passing in 0.12s, covering all 14 v0.2 AUL fixtures, `SPECIFICATION.md` §5.1 syntax, `with` equivalence on 4/16/64/256 batches, full IR <-> AUL round-trips, source-span diagnostics, atomic rollback, cycle/duplicate rejection, Undo/Redo, scope isolation, SHA-256 persistence & replay).
  - `cargo clippy --workspace --all-targets --offline -- -D warnings` -> **PASS** (0 warnings).
  - `CONFORMANCE.csv`: `GRAM-01`, `GRAM-02`, `IR-01`, `PATCH-01`, `PATCH-02`, `PATCH-03` -> **Native-pass**.
- **Open items entering M2:** Implement retained Control/Visual reconciler (`LIFE-01`/`02`), property cascade & animation overlay (`PROP-01`/`02`), reactive binding DAG (`BIND-01`), event routing & gesture arbitration (`EVENT-01`/`02`), bounded expression/behavior VM (`BEH-01`/`02`, `GRAM-03`), and 5-skin Control/Visual runtime (`SKIN-01`/`02`/`03`).
