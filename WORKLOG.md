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

---

## M2 — Retained Runtime, Keyed Lifecycle, Reactive Graph, Gestures, Bounded Behaviors & 5-Skin Contract

- **Date:** 2026-12-16
- **Architecture & Modules Implemented (`axiom-ui-core`):**
  - `expr.rs`: pure bounded expression parser & evaluator (zero `eval`, max AST depth 64, op budget 4096, strict finite numeric checks, 16 whitelisted functions).
  - `display_list.rs`: backend-neutral tree-structured `DisplayList` IR (`Group`, `Clip`, `Layer`, `DrawGeometry`, `DrawArc`, `DrawLine`, `DrawGlyphRun`, `DrawImage`, `DrawMaterial`, `DrawExternalSurface`, `ViewportHole`) + strict validator (`MAX_DISPLAY_DEPTH = 64`).
  - `runtime.rs`: collision-free `InstanceId` + `InstanceTree` reconciler (parent-first mount, child-first unmount, `PointerCancel`/`Blur` before `Unmount`, kind-replacement state reset, duplicate-ID atomic rejection), `resolve_property` cascade with provenance trace & disabled gate, `AnimOverlay` (`Replace`/`Add`/`Multiply`), topological `ReactiveGraph` with cycle detection & `WritableRef` authorization, snapshotted `dispatch_event` (`Capture`/`Target`/`Bubble`), and deterministic `GestureArbiter` (`Click`/`Drag`/`Scroll`/`DoubleClick`/`LongPress`/`Pinch`).
  - `behavior.rs`: unified composable widget & behavior runtime with per-behavior private state, explicit write allowlist, atomic draft/validate/derived-geometry-check rollback, and backend-neutral `DisplayList` emission.
  - `skin.rs`: `SkinnedControlPair` declarative skin engine validating slot roles/hit shapes/mappings/expressions, live skin swap preserving Control identity/state/focus while canceling active gestures, and zero-side-effect rollback on invalid skin.
- **Verification:**
  - `cargo test --workspace --offline` -> **PASS** (14/14 M1+M2 test groups; includes all 7 v0.4 widgets + 8th custom widget, **516/516** shared-vs-inline equivalence cases, all **5 skins × 21 samples = 105** normalized inputs, live skin swap, non-rectangular polygon hit, and rollback tests).
  - `cargo clippy --workspace --all-targets --offline -- -D warnings` -> **PASS** (0 warnings).
  - `CONFORMANCE.csv`: `GRAM-03`, `LIFE-01`, `LIFE-02`, `PROP-01`, `PROP-02`, `BIND-01`, `EVENT-01`, `EVENT-02`, `SKIN-01`, `SKIN-02`, `SKIN-03`, `BEH-01`, `BEH-02` -> **Native-pass** (13 new P0 IDs, 20 total P0 passing).
- **Open items entering M3:** Implement layout protocol (`LAY-01`), 2D affine/clip/polygon hit-testing (`HIT-01`), CPU Reference Renderer (sRGB & linear profiles), native `wgpu 24` GPU Renderer (`REND-01`..`REND-07`), native font shaping/atlas (Latin + CJK + DPI 100–200%), standalone `winit 0.30` window shell, and capture real native GPU screenshots.

---

## M3 — Pluggable Layout, 2D Affine Hit-Test, CPU Reference Renderer, Native `wgpu 24` GPU Renderer & Standalone Window

- **Date:** 2026-12-16
- **Architecture & Modules Implemented:**
  - `axiom-ui-core`: `hit.rs` (2D affine inverse hit, singular rejection, nested clip stack, reverse paint order, polygon cutout fallthrough), `layout.rs` (pluggable `LayoutRegistry` with Flex Row/Column, CSS Grid with `fr`/fixed tracks, Stack + 9-point Anchor, intrinsic text measurement via `TextMeasurer`, directed constraint cycle detection, `DomainProjection`).
  - `axiom-ui-render`: `text.rs` (`FontSystem` via `ab_glyph` + `ttf-parser` + `unicode-segmentation`: Latin/Mono/CJK fallback chain, UAX #29 grapheme clusters, visual RTL bidi reordering, shared `TextMeasurer` & glyph raster cache), `tessellate.rs` (ear-clipping concave/convex polygon + rounded-rect + arc + gradient + stroke GPU triangulator), `cpu_ref.rs` (mathematical sRGB & linear-premultiplied reference renderer), `wgpu_renderer.rs` (native `wgpu 24` GPU renderer with solid/gradient/polygon, `R8Unorm` glyph atlas, image/9-slice, offscreen layers with `composite.wgsl` exact W3C `SourceOver`/`Multiply`/`Screen`/`Lighter` + alpha mask + blur/brightness filters, `naga 24`-validated custom WGSL materials, ExternalSurface binding, `UiViewport`, headless offscreen PNG readback).
  - `axiom-ui-platform`: `winit 0.30` standalone window runner (`ScaleFactorChanged`, `Ime`, `arboard` clipboard, `accesskit` semantic tree builder, `MultiSurfaceManager`, typed `UiNavEvent`), plus `standalone_window` example.
- **Rendered GPU Visual Evidence (inspected):**
  - [m3_render_fixtures_gpu.png](docs/evidence/m3/m3_render_fixtures_gpu.png): Native `wgpu 24` captures of `groupAlpha`, `nestedClip`, `mask`, `multiply`, and `gradient` — all within `<= 1` channel of CPU reference & v0.5 mathematical oracles (both `SrgbCompatibility` and `LinearPremultiplied` verified!).
  - [m3_five_skins_gpu.png](docs/evidence/m3/m3_five_skins_gpu.png): Native `wgpu 24` 200%-DPI captures of all 5 declarative skins (`Classic`, `Studio`, `Modern`, `Arcane`, `Graphic`) from one shared semantic `ControlPair`.
  - [m3_text_dpi200_cjk_gpu.png](docs/evidence/m3/m3_text_dpi200_cjk_gpu.png): Native `wgpu 24` 200%-DPI Latin + Traditional Chinese + Japanese + Monospace glyph atlas + Button/Input/Slider vertical slice.
- **Verification:**
  - `cargo test -p axiom-ui-render --test m3_conformance --offline` -> **PASS** (5/5 test groups, 2.96s on real hardware GPU).
  - `cargo run -p axiom-ui-platform --example standalone_window --offline -- --smoke 3` -> real OS window + `wgpu::Surface` smoke check.
  - `CONFORMANCE.csv`: `HIT-01`, `LAY-01`, `REND-01`..`REND-07` -> **Native-pass** (9 new P0 IDs, **29/36 P0 IDs passing**).
- **Open items entering M4:** Implement real Docking/Tab/Split workspace engine & serialization (`DESK-01`), core desktop controls + grapheme-aware text editing + modal focus trap + shortcut scopes + IME/clipboard (`DESK-02`), multi-window floating drag + AccessKit (`DESK-03`), advanced gestures (`EVENT-03`), fixed & variable/async virtualization (`VIRT-01`, `VIRT-02`), and capture native GPU screenshots of the Desktop File Explorer + Studio Editor slices.

---

## M4 — Desktop Controls, Real Docking Engine, Virtualization, Modal/IME/Clipboard & Multi-Window/AccessKit

- **Date:** 2026-12-16
- **Architecture & Modules Implemented:**
  - `axiom-ui-core`: `virtual_list.rs` (fixed-height `fixed_visible_range`, `anchor_scroll_fixed`, `VirtualListController` supporting 100k rows with `<=27` mounted instances for 480/24/3, variable measured heights, async range loading states, and `OffscreenEditorPolicy::{Pin, Commit, Cancel}`).
  - `axiom-ui-widgets`: `dock.rs` (real `DockController` with `Split`/`TabGroup`/`FloatingPane`, drop-zone preview, live reparenting, drag cancel/restore, swapchain-safe `ViewportHole` protection, unique pane validation, spec v1 JSON persistence), `desktop.rs` (`TextInputModel` UAX #29 grapheme caret/selection/Undo/Redo/IME preedit+commit/clipboard, `FocusAndShortcutManager` modal trap+restore & `FocusScope -> Document -> App` routing, `TreeViewModel` with Shift/Ctrl multi-select & search, `PropertyGridModel` with Undo, Studio Editor & Standalone Qt-like File Explorer GPU DisplayList builders).
- **Rendered GPU Visual Evidence (inspected):**
  - [m4_studio_editor_gpu.png](docs/evidence/m4/m4_studio_editor_gpu.png): Native `wgpu 24` capture of Studio Editor shell (MenuBar, Toolbar, Hierarchy Tree, Scene ViewportHole + 3D axis preview, Console/Assets/Profiler TabGroup, Inspector PropertyGrid, StatusBar).
  - [m4_file_explorer_gpu.png](docs/evidence/m4/m4_file_explorer_gpu.png): Native `wgpu 24` capture of Standalone Qt-like File Explorer (100,000 virtualized rows with only 26 mounted instances, dimmed modal dialog with soft shadow and `"Scene_日本語_繁體中文"` CJK IME input).
- **Verification:**
  - `cargo test -p axiom-ui-widgets --test m4_conformance --offline` -> **PASS** (4/4 test groups, 1.51s).
  - `cargo clippy --workspace --all-targets --offline -- -D warnings` -> **PASS** (0 warnings).
  - `CONFORMANCE.csv`: `EVENT-03`, `VIRT-01`, `VIRT-02`, `DESK-01`, `DESK-02`, `DESK-03` -> **Native-pass** (**35/48 total IDs**, **31/36 P0 IDs passing**).
- **Open items entering M5:** Implement animation lifecycle engine (`ANIM-01`), domain/custom layouts (`LAY-02`), GPU materials/9-slice/filters/ExternalSurface + world-space ray mapping (`REND-08`, `REND-09`), and render Web Responsive Dashboard (320/768/1440px), 5-Skin Visual Gallery, and AAA Game UI showcase (`VIS-01`, `VIS-02`, `VIS-03`).

---

## M5 — Animation Lifecycle, Custom/Domain Layouts, GPU Materials & ExternalSurface, Responsive Dashboard & AAA Game UI

- **Date:** 2026-12-16
- **Architecture & Modules Implemented:**
  - `axiom-ui-core`: `animation.rs` (`AnimationEngine` with `ClockDomain::{UiUnscaled, GameSimulation}`, linear/cubic/velocity-preserving `Spring`, mid-flight retarget & reverse, `Replace`/`Add`/`Multiply` overlay ordering, pause/unmount/hot-reload transfer; `WorldSurfacePlane` 3D ray->UV projection without camera assumptions).
  - `axiom-ui-widgets`: `slices.rs` (pluggable `RadialLayout` & `PathLayout` via `LayoutRegistry`, Responsive Modern Dashboard across 320/768/1440px with programmatic zero-overflow checking, AAA Game UI "Astral Armory" combining `DrawExternalSurface`, `naga`-validated WGSL `DrawMaterial`, circular alpha mask, slanted non-rectangular glowing polygon button, 6-sector radial wheel & gamepad navigation).
- **Rendered GPU Visual Evidence (inspected):**
  - [m5_visual_gallery_gpu.png](docs/evidence/m5/m5_visual_gallery_gpu.png): 5-Skin Gallery (`Classic`/`Studio`/`Modern`/`Arcane`/`Graphic`) verified bit-identical across consecutive deterministic GPU runs.
  - [m5_dashboard_responsive_gpu.png](docs/evidence/m5/m5_dashboard_responsive_gpu.png): Responsive Dashboard side-by-side at 320px, 768px, and 1440px (plus 200% DPI verified) — zero horizontal overflow.
  - [m5_aaa_game_ui_gpu.png](docs/evidence/m5/m5_aaa_game_ui_gpu.png): AAA Game UI with 16:9 3D-lit RenderTexture ExternalSurface, custom WGSL holographic sheen shader, masked badge, slanted Equip button, glow shadow (zero hit expansion), and radial skill wheel.
- **Verification:**
  - `cargo test -p axiom-ui-widgets --test m5_conformance --offline` -> **PASS** (4/4 test groups, 2.46s).
  - `cargo clippy --workspace --all-targets --offline -- -D warnings` -> **PASS** (0 warnings).
  - `CONFORMANCE.csv`: `LAY-02`, `REND-08`, `REND-09`, `ANIM-01`, `VIS-01`, `VIS-02`, `VIS-03` -> **Native-pass** (**42/48 total IDs**, **33/36 P0 IDs passing**).
- **Open items entering M6:** Implement incremental dirty graph + full-recompute oracle (`PERF-01`), release-mode 600-frame native CPU/GPU benchmark suite (`PERF-02`), bounded read-only AI inspection API (`AI-01`), tokenizer benchmark report (`AI-02`), and 2 unseen extension widgets without core grammar/IR edits (`INT-02`).


### M6 — Incremental Invalidation, Release Performance Stress, AI Inspection/Tokenization & Unseen Extension Convergence (2026-12-16)
- **Implemented:**
  - `axiom-ui-core::incremental`: `IncrementalScene`, `RetainedNode`, `IncrementalCounters`, and full-recompute oracle (`PERF-01`) proving dirty recompute matches full recompute while fixed-size leaf paint updates cause **0** unrelated sibling relayouts.
  - `axiom-ui-authoring::inspect`: Strictly read-only `AiInspector` (`tree`, `find`, `inspect`, `style`, `why`, `diff`) with bounded depth/limit, stable IDs, explicit scope & revision, and zero hidden mutation (`AI-01`).
  - `axiom-ui-widgets::examples::m6_benchmarks`: Release-mode benchmark suite (`PERF-02`, `AI-02`) generating `docs/evidence/m6/perf_release_report.json` and `docs/evidence/m6/token_report.json`.
  - `axiom-ui-widgets::tests::m6_conformance`: `PERF-01`, `AI-01`, `AI-02`, and `INT-02` implementing two brand-new unseen controls (`CurveEditor` cubic Bezier handle editor + `RadialColorPicker` polar HSV wheel) purely via `Catalog` + `ComposableProgram` DSL with **zero** core grammar, IR, or renderer modifications, rendered on hardware `wgpu 24`.
- **Reproducible tests & verification:**
  - `cargo test -p axiom-ui-widgets --test m6_conformance --offline -- --nocapture`: 4/4 test groups PASS (`2.21s`, debug).
  - `cargo run --release -p axiom-ui-widgets --example m6_benchmarks --offline`: PASS on real hardware GPU.
- **Measured release performance (`release` profile, `rustc 1.99.1`, `NVIDIA GeForce MX150` Vulkan, 600 frames):**
  - Studio Editor `1920×1080` GPU encode+submit: `median = 3.001 ms`, `p95 = 4.230 ms`, `p99 = 4.984 ms`, `draw_calls = 46`, `triangles = 2,716`, `offscreen_bytes = 0`.
  - `10,000` mounted nodes @ 120 Hz telemetry updates: `median = 0.059 ms`, `p95 = 0.078 ms`, `p99 = 0.098 ms`, `total_layout_recomputes = 0`.
  - `1,000` concurrent animations: `median = 0.004 ms`, `p95 = 0.024 ms`, `p99 = 0.039 ms`.
  - `100,000`-row virtual list scroll: `max_mounted_rows = 27`, `median = 0.001 ms`, `p95 = 0.002 ms`, `p99 = 0.004 ms`.
- **Token benchmark (`deterministic_cl100k_style_local_v1` over identical compiled IR):**
  - `editor`: AUL `437` tokens (`1,803 B`) vs compact JSON IR `5,762` tokens (`10,596 B`) (`-92.4%`).
  - `dashboard`: AUL `374` tokens (`1,618 B`) vs compact JSON IR `5,099` tokens (`9,330 B`) (`-92.7%`).
  - `game`: AUL `329` tokens (`1,227 B`) vs compact JSON IR `3,617` tokens (`6,609 B`) (`-90.9%`).
  - Local patch scaling: constant `13` tokens (`O(1)`) across `10` / `100` / `1,000` / `10,000` nodes (while full AUL grows `106` -> `109,006` tokens).
- **Actual GPU screenshot evidence (visually inspected):**
  - `docs/evidence/m6/m6_unseen_extensions_gpu.png` — `CurveEditor` + `RadialColorPicker` rendered cleanly on `wgpu 24`.
- **Conformance progressed:** `PERF-01`, `PERF-02`, `AI-01`, `INT-02` -> `Native-pass`; `AI-02` -> `Partial-native` (honestly noting external live LLM API task trials require API keys/external runs).
- **Open items entering M7:** Implement `axiom-ui-axiom-adapter` (`INT-01`: `ui.document` v1/v2 lowering, `RuntimeCommand` bus, `observe.ui_layout`, `egui` coexistence/fallback contract, real `D:\rust_learn\content\*` verification, GPU render screenshot, and `docs/MIGRATION-GUIDE.md`); GPU hardware timestamp query readback in render passes and external live LLM API `AI-02` benchmark remain explicitly tracked future gates.


### M7 — Axiom Game Engine `ui.document` v1/v2 Adapter, `egui` Coexistence & Migration Guide (2026-12-16)
- **Implemented:**
  - `axiom-ui-axiom-adapter::uidoc`: Exact serde mirror of Axiom Game Engine's `ui.document` v1 & v2 (`theme`, `frames`, `panels`, `classes`, `templates`/`uses` expansion with `{PARAM}`/`{i}`/`count` & `MAX_EXPANDED_WIDGETS = 96`, `pages`, `effects`, `fade`, `RuntimeCommand`), plus `UiDocument::from_world_json` and budget/depth/cycle validation.
  - `axiom-ui-axiom-adapter::lowering`: Lowers expanded `ui.document` into canonical `AuthorDocument` (validating directly against `Catalog::standard()` so `AiInspector` queries Axiom game UIs by original IDs), validated native `DisplayList` (9-slice frames, `UiScale`, nested `Column`/`Row`/`Grid`/`Stack`, modal page scrims, `ScreenFade`, horizontal/vertical progress bars with marks, sliders, choices), and headless `LayoutObservation` (`observe.ui_layout` window-pixel rects + up to 32 `ui_overlap`/`ui_offscreen` diagnostics).
  - `axiom-ui-axiom-adapter::coexistence`: Feature-flag `UiBackendMode` (`EguiLegacy` default, `AxiomHybrid`, `AxiomFull` programmatically gated on explicit `human_visual_parity_approved`), atomic `RuntimeCommandBus` (validates full `Batch` before applying), and lossless Axiom Editor `layout.rs` Spec v1 JSON <-> native `DockController` bridge preserving all 21 built-in Axiom Editor dock tabs.
  - `docs/MIGRATION-GUIDE.md`: Phased Stage 0–3 coexistence, `wgpu 24` `LoadOp::Load` pass order, rollback, and human visual sign-off checklist.
- **Reproducible tests & verification:**
  - `cargo test -p axiom-ui-axiom-adapter --test m7_conformance --offline -- --nocapture`: 4/4 test groups PASS (`1.78s`).
  - Verified read-only against **all 10 real `D:\rust_learn\content\*` packs** (`adv`, `animation`, `animator-lab`, `axiom-town`, `character-lab`, `duet-lab`, `rts`, `rts-bench`, `street`, `style-lab`) without modifying `D:\rust_learn`.
- **Actual GPU screenshot evidence (visually inspected):**
  - `docs/evidence/m7/m7_axiom_uidoc_gpu.png` — Real `axiom-town` v2 `ui.document` (`1280×720`, Traditional Chinese, teal 9-slice tracker, top prompt bar, 3×2 template-expanded emote grid, gilded 96×96 9-slice dialogue frame with choices, 28 draw calls / 1,844 triangles on `wgpu 24`).
- **Conformance progressed:** `INT-01` -> `Partial-native` (adapter, 10 real content packs, `RuntimeCommandBus`, `observe.ui_layout`, Editor Spec v1 dock bridge, `egui` fallback, and GPU render all verified; explicit human visual parity sign-off & `D:\rust_learn` feature-flag wire-up intentionally remain open before removing `egui` per `ADR-0014`).
- **Honest open items (post-M7):**
  1. `INT-01` human visual parity acceptance + wiring `axiom-ui-axiom-adapter` behind a feature flag inside `D:\rust_learn` (preserving `egui` intact until signed off).
  2. `AI-02` external live LLM API multi-run task benchmarks (measuring cold/warm costs and first-pass success rate with real external model APIs beyond our deterministic local tokenizer + O(1) patch verification).
  3. Hardware GPU pass timestamp query readback inside `AxiomWgpuRenderer` (CPU encode+submit p95/p99 and draw/triangle/offscreen counters are measured in release mode; adapter supports GPU timestamps and hookup is tracked as a follow-up).


---

### Post-M7 Adversarial Review Hardening (Codex `gpt-6.2-sol` High — All 30 Findings P0–P3 Addressed) (2026-12-16)
- **Summary of fixes across all 6 crates & scripts:**
  1. **Persistence, AUL, Compiler, Scopes & AI Inspect (`P0.1`, `P1.2`, `P1.3`, `P2.1`, `P2.2`, `P2.11`):**
     - `persistence.rs`: Exclusive unique sibling temp files (`create_new(true)` + `AtomicU64` + PID), `sync_all()`, Win32 `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` eliminating canonical-path disappearance window, fault-injection hook, `v0 -> v1` migration, SHA-256 over `instance_overrides`.
     - `formatter.rs` / `parser.rs` / `compiler.rs` / `ir.rs`: Exact round-trip floats, explicit transition easing, gradient stop offsets, writable binding syntax (`@!path`), `skin` refs & top-level `skin` defs, full executable `semantically_equal`, schema version/theme token/`PropValue::Expr`/node transition validation, duplicate state-prop rejection with spans, and `(state, prop)` state-rule merging.
     - `patch.rs` / `inspect.rs`: Isolated `DocumentStore::instance_overrides` (never mutates `AuthorDocument`), `UpsertSkin`/`RemoveSkin` wired to `EditScope::SkinDef`, early-exit `max_work`/`visited_nodes` query bounds, unflattened local provenance, and identity-based `diff_bounded`.
  2. **Retained Runtime, Gestures, Behaviors, Skins, Layout, Virtualization & Animations (`P1.4`–`P1.7`, `P2.3`–`P2.6`):**
     - `runtime.rs`: Typed `authorize_writable_typed`, proposal-only `commit_writes` + `apply_host_ack`/`reject_host_write`/`commit_with_host`; typed `RepeatKey`, auto-derived `schema_hash`, `(surface_id, pointer_id)` capture, ancestor visibility cancellation, `reconcile_with_callbacks` before swap; pinch rejecting Click/LongPress on all participating pointers + `pointer_down_hierarchy`.
     - `expr.rs` / `behavior.rs` / `skin.rs` / `layout.rs` / `virtual_list.rs` / `animation.rs`: Shared `ExecutionBudget` across nested repeats/expressions + unified transactional `execute_authoring_commands` with `CommandPermissions`; generic `SemanticControlSpec` rejecting undeclared interactive slots + real visual child reconciliation in `InstanceTree`; duplicate layout ID / inverted min>max / placement cardinality checks + topological `constraint_deps`; O(log N) Fenwick tree variable heights, `scroll_y` anchor compensation, generation-tagged `PageRequest` + retry, real `mounted_rows`; default `FillPolicy::RemoveOnFinish` base reveal & stable repeated `reverse()`.
  3. **Unified Canonical Pipeline & Incremental Oracle (`P1.1`, `P1.8`):**
     - `pipeline.rs`: Added `UnifiedUiEngine` connecting canonical AUL `CompiledTemplate` -> `InstanceTree` -> `ReactiveGraph` -> `AnimationEngine` -> `resolve_property` -> `compute_layout` (`LayoutRegistry`) -> `HitNode` -> coordinate-only `pointer_event` -> `execute_authoring_commands` -> `DisplayList`, verified end-to-end with `CurveEditor` + `RadialColorPicker` + `RadialLayout` on `wgpu 24`.
     - `incremental.rs`: Full layout prop lowering (`padding`, etc.), `O(|dirty|)` traversal, moved-sibling `PAINT | HIT` dirtying, honest `actual_layout_nodes_visited`, and independent full-recompute oracle.
  4. **Native GPU Renderer, Color, Bounded Filters, Text Atlas & External Surfaces (`P1.9`–`P1.11`, `P2.7`, `P2.8`):**
     - `wgpu_renderer.rs` / `cpu_ref.rs` / `tessellate.rs` / `text.rs`: Strict `preflight_display_list`, `solid_pipeline_premul` + `image_pipeline_premul` + explicit `LinearPremultiplied` conversion on `Rgba8UnormSrgb` targets, bounded `BackdropBlur` leaving exterior pixels untouched, `FillRule::EvenOdd` clip parity, pooled offscreen textures, multi-page `GlyphAtlas` mid-frame rollover, bold weight & `max_width` wrapping, rotated `angle_deg` gradients, `NineSliceCenter::Tile`, `naga` material ABI + `@group(1)` textures, and external surface `sync_fence` + `on_device_recreated()` stale rejection & recovery.
  5. **Platform, Docking, Transparent ViewportHole & Axiom Engine Adapter (`P1.12`–`P1.14`, `P2.9`, `P2.10`):**
     - `axiom-ui-platform`: Multi-window `WinitRunner` keyed by `WindowId`, per-window DPI/IME preedit+cursor area/focus-loss cancellation, OS `ClipboardService` error propagation, and `handle_accesskit_action`.
     - `dock.rs` / `desktop.rs`: Pane-ID active tab preservation, floating drop rects, `main: Option<DockNode>` (`"main": null` support), and `build_studio_editor_overlay_display_list` verified over magenta `LoadOp::Load` backdrop with zero hole occlusion.
     - `axiom-ui-axiom-adapter`: Exact `ui_template.rs` budget/param validation, exact Axiom `observe.ui_layout` wire JSON (`screen`, `scale`, arrays, widget offscreen & non-stack overlap), `HostCommandContext` validation + integer slider snapping + `Call`/`arg` injection, unified `select_backend` validation (rejecting unsupported `effects` across all modes), **10/10** real Axiom content packs + real PNG textures from `D:\rust_learn\content\axiom-town\ui\*`.
  6. **Dependency Check, Test Golden Guard, Release Benchmarks & Honest Conformance (`P1.15`, `P2.12`, `P3.1`, `P3.2`):**
     - `scripts/check-deps.ps1` checks ALL dependency kinds (`normal`/`dev`/`build`) + `axiom-core` with dynamic forbidden counts.
     - All test `save_png` calls guarded behind `AXIOM_UI_UPDATE_GOLDENS` so `cargo test` never rewrites tracked PNGs.
     - `m6_benchmarks` sustains all `1,000` animations active through frame 600 (`p95 = 0.030 ms`), separates CPU encode (`p95 = 4.469 ms`) from GPU sync wait (`p95 = 5.540 ms`), measures `10k` incremental `O(|dirty|)` (`p95 = 0.003 ms`), `100k` retained `mounted_rows` (`26`), Windows peak working set (`269.62 MiB`), enforces explicit budgets, honestly labels `byte_heuristic_proxy_v1` (`is_real_bpe_tokenizer: false`), and applies real patches via `DocumentStore::apply_patch_aul`.
     - `CONFORMANCE.csv` accurately reconciled to **40 / 48 `Native-pass`** and **8 / 48 `Partial-native`** (33 / 38 P0 `Native-pass`; 5 P0 partials: `DESK-02`, `VIS-01`, `AI-02`, `INT-01`, `INT-02`; 3 P1 partials: `DESK-03`, `VIS-03`, `PERF-02`), fixing the previous P0 denominator (`38`, not `36`) and `INT-02` prerequisite contradiction.


### Post-Re-Review Follow-up Hardening (Codex `gpt-6.2-sol` High Re-Review on `67a3f0b`) (2026-12-16)
- Addressed all newly caught edge cases and regressions from the independent Codex re-review of `67a3f0b`:
  1. **Legacy `666a0c3` save compatibility (`persistence.rs`):** `load_store_verified` now verifies both current `(document, journal, instance_overrides)` SHA-256 and legacy `666a0c3` `(document, journal)` SHA-256 when `instance_overrides` is empty, backed by an explicit legacy-checksum regression test in `m1_conformance.rs`.
  2. **Surface-scoped event dispatch & multi-handler atomicity (`runtime.rs`, `pipeline.rs`):** Added `dispatch_event_on_surface` honoring `(surface_id, pointer_id)` capture so reused pointer IDs across surfaces never cross-route, and snapshot/rollback `InstanceTree` + staged actions/writes across all handlers in an event.
  3. **Binding commit unlock & type enforcement (`runtime.rs`):** `commit_with_host` unconditionally clears `in_write_commit` on error and validates host-normalized values against declared `ValueType` (`m2_conformance.rs` regression added).
  4. **Integer slider empty-integer-range guard (`coexistence.rs`):** Rejects `min.ceil() > max.floor()` cleanly instead of panicking in `clamp` (`m7_conformance.rs` regression added).
  5. **Additional table hardening:** Accepted `LongPress` blocks subsequent `Pinch` (`runtime.rs`); `validate_skin_for_spec` verifies `skin.target_control == spec.control_kind` (`skin.rs`); `VirtualListController::update_keys` always clamps `scroll_y` when anchor disappears and preserves surviving `MountedRowInstance` records in-place (`virtual_list.rs`); gradient stop offsets serialize raw exact `f32` (`formatter.rs`); `AiInspector::find` caps caller `max_work` at inspector `self.max_work` (`inspect.rs`); Batch 3 canonical AUL fixture invokes registered `layout=radial` through `UnifiedUiEngine` (`m6_conformance.rs`); `CONFORMANCE.csv` and `README.md` evidence wording tightened honestly.


## M8 — Standalone SDK, Single-Runtime Convergence & 5-App External Self-Sufficiency Verification

- **Motivation:** Addressed every architectural gap identified in the post-M7 external review (`999b54e`):
  1. Converged disconnected subsystems (`SkinDef`, `GestureArbiter`, incremental dirty caching, `Layer`/`Mask`/`Filter`/`Transform`/`Clip`/`DropShadow`/`DrawMaterial`/`DrawExternalSurface`/`ViewportHole`/`hit_polygon`, automatic `transition` tweens, overlay Z-order pass, and live `CoreAccessibleNode` snapshots) directly inside `UnifiedUiEngine` (`crates/axiom-ui-core/src/pipeline.rs`) with zero widget-name hardcoding.
  2. Upgraded `axiom-ui-platform` for on-demand desktop redraw (`ControlFlow::Wait` when idle, `ControlFlow::Poll` when dirty/animating), Left/Right/Middle mouse buttons, 2D `MouseWheel`, full keyboard + modifiers + shortcuts, OS cursor icons, OS drag-and-drop files, automatic `SurfaceError::Lost | Outdated` recovery, dynamic secondary windows, real measured `FrameMetrics` (FPS/frame time/DPI), and native OS file dialogs (`rfd 0.18` with mock CI queue).
  3. Replaced per-char text shaping in `axiom-ui-render/src/text.rs` with `cosmic-text 0.19` (`harfrust` HarfBuzz shaping + `skrifa` + `swash` + `fontdb`) and `unicode-bidi 0.3` (UAX #9), adding `glyph_id` keying in the GPU glyph atlas (`wgpu_renderer.rs`) and full Emoji/CJK/BiDi/multi-line wrapping/caret APIs.
  4. Implemented 34 interactive, theme-aware standard widgets in `crates/axiom-ui-widgets/src/standard_widgets.rs` registered strictly via `WidgetPaintProvider`.
  5. Created top-level `crates/axiom-ui` facade crate exposing **Standalone (`App`)**, **Embedded (`UiSession` with `LoadOp::Load`)**, and **Headless (`HeadlessApp`)** modes, plus root `LICENSE` (MIT) and `docs/QUICKSTART.md`.
  6. Rewrote all 4 flagship showcases (`Studio Editor`, `File Explorer`, `Responsive Dashboard`, `AAA Game UI`) into 30–49 line `.aul` files under `crates/axiom-ui/examples/aul/` with live measured FPS/DPI and flagship `examples/standalone_app.rs` (`--smoke 3` verified).
  7. Built and verified **5 completely independent standalone applications** in a separate workspace (`D:\Axiom_UI_Samples`: `file-explorer`, `text-editor`, `hmi-monitor`, `node-editor`, `game-character-menu`) depending ONLY on `axiom-ui` (`334` packages, `0` forbidden engine/egui deps, `0` edits to `axiom-ui-core`), catching and fixing 2 real standard-widget bugs (`Input`/`TextArea` pointerup action misfire and external bound-text refresh), and inspecting all 9 hardware `wgpu 24` screenshots (`docs/evidence/m8/` + `docs/evidence/m8_samples/`).
- **Verification:** `.\scripts\check-deps.ps1` (7/7 crates, 0 forbidden), `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), `cargo test --workspace` (47/47 tests + 1 doc-test PASS), and `D:\Axiom_UI_Samples` `cargo test --workspace` (5/5 external interactive + GPU tests PASS).

---

### Post-M8 Codex Review, Real BPE Token Verification & Bilingual AUL Documentation (2026-12-17)
- **Independent Codex Review (`gpt-6.2-sol`, `high`):**
  - Executed read-only adversarial code + 9-screenshot visual review across `D:\Axiom_UI` (`3a46aa6`) and `D:\Axiom_UI_Samples`, archiving the verbatim report to [docs/CODEX-M8-REVIEW.md](docs/CODEX-M8-REVIEW.md).
  - Identified 3 P0 defects (cross-widget `pointerup` button misfire, external TextEditor in-memory `SAVED` + cross-buffer undo leak, `FontSystem::cursor_x_for_byte()` nested `Mutex` deadlock path), 4 P1 SDK gaps (`Input`/`TextArea` char-width caret approximation, `TableView` full-row cloning & equal column widths / `PropertyGrid` click-only, single-engine multi-window & native `accesskit_winit` wiring, silent command/binding/render errors & continuous `on_tick` redraw), and specific visual polish items across all 9 screenshots.
- **Exact Pinned BPE Token Efficiency Benchmark (`tiktoken-rs 0.12.1`):**
  - Added dev-only `tiktoken-rs = "0.12"` to `crates/axiom-ui/Cargo.toml` and reproducible benchmark [crates/axiom-ui/examples/verify_tokens.rs](crates/axiom-ui/examples/verify_tokens.rs), saving raw JSON to [docs/evidence/m8/bpe_token_report.json](docs/evidence/m8/bpe_token_report.json).
  - Cross-format (`o200k_base` / `cl100k_base`):
    - Settings Dialog: AUL `142`/`137` vs Slint `308`/`302` (`-53.9%`), Rust `egui` `346`/`344` (`-59.0%`), HTML+CSS `399`/`398` (`-64.4%`), Canonical IR JSON `833`/`824` (`-83.0%`).
    - SCADA HMI Panel: AUL `370`/`367` vs Slint `602`/`599` (`-38.5%`), Rust `egui` `753`/`753` (`-50.9%`), HTML+CSS `969`/`971` (`-61.8%`), Canonical IR JSON `2,035`/`2,017` (`-81.8%`).
  - All 9 real M8.3 + M8.4 `.aul` apps: `481–1,030` `o200k` tokens (`-81.6%` to `-82.9%` vs compiled Canonical IR JSON).
  - Real applied `DocumentStore` O(1) patch scaling: `15–16` `o200k` tokens from `10` to `10,000` nodes (`-89.80%` to `-99.99%` vs full AUL rewrite); 1,000-node bounded AI agent read+edit round-trip `629` vs `28,014` `o200k` tokens (`-97.75%`).
  - Updated `CONFORMANCE.csv` (`AI-02`) honestly keeping `Partial-native` until live multi-model LLM API pass@1/retry trials run.
- **Documentation:**
  - Documented full AUL UI format, real BPE token tables, and Post-M8 Codex findings in [README.md](README.md) and created full Traditional Chinese [README.zh-TW.md](README.zh-TW.md) with bidirectional language links.

---

## M8.5 — Codex P0/P1 Remediation, Zero-Clone Pipeline, Independent Re-Review & 9-Screenshot Polish (2026-12-18)

- **Closed all 3 P0 blockers from [docs/CODEX-M8-REVIEW.md](docs/CODEX-M8-REVIEW.md) & [docs/CODEX-M8.5-REREVIEW.md](docs/CODEX-M8.5-REREVIEW.md):**
  1. **Event Activation Integrity (`pipeline.rs`, `standard_widgets.rs`):** Added per-`(surface_id, pointer_id, button)` press-chain matching (`press_matched`), focus-loss cancellation (`cancel_surface_interactions`), and strict `press_matched` enforcement across all clickable widgets and generic `-> action`.
  2. **Text Editor Persistence & Per-Path Undo Isolation (`standard_widgets.rs`, `D:\Axiom_UI_Samples\apps\text-editor`):** Added per-`doc_id` isolated Undo/Redo/caret stacks in `TextAreaWidget`; bound external `text-editor` to canonical path `doc_key`, real `std::fs::write`/`read_to_string`, startup disk reload (never overwriting prior saved files), non-destructive failed open (`OPEN ERR`), and explicit write-failure handling (`SAVE ERR`). Verified same-tab open-B + `Ctrl+Z` + Save-B never leaks A's undo snapshot.
  3. **Public Text API Deadlock (`text.rs`):** Eliminated nested `Mutex` re-entry in `FontSystem::cursor_x_for_byte()`, hardened `hit_test_text`, and implemented `TextMeasurer::cursor_x_for_byte` / `byte_offset_for_x`.
- **Closed all 4 P1 SDK gaps + real performance bottlenecks caught during verification:**
  - **Shaped Text & Single-Line Clipping:** Upgraded `Input`, `TextArea`, `ime_cursor_area_measured`, `TabGroup`, and single-line tail-truncated `FilePicker` to use real `cosmic-text` (`TextMeasurer`) offsets.
  - **Zero-Clone Pipeline & Cached 100k Sorting (`runtime.rs`, `pipeline.rs`, `standard_widgets.rs`):** Added `ReactiveGraph::revision()`, paint-only `resolve_frame` fast-path, fixed-box single-line `Text` layout-skip (0 redundant layout passes across 60 Hz HMI ticks), O(1) `std::mem::take` prop borrowing in event dispatch (eliminating a measured 159 ms/frame debug clone bottleneck on 100k-row `TableView` scrolling), cached sorted index permutations, proportional `col_widths`, right-aligned numerics, severity pill badges, and `PropertyGrid` `readonly=true` + inline bool/text editing.
  - **Multi-Window Isolation & Native `accesskit_winit 0.23.1` (`axiom-ui`, `axiom-ui-platform`):** Isolated per-surface `UnifiedUiEngine`s synchronized immediately via `CommandCtx::set`, surface-aware `on_ime_commit_on_surface`, AccessKit `Action` support flags (`Focus`/`Click`/`SetValue`), and targeted `SetValue` focusing the requested node first.
  - **Non-Silent Contracts & Throttled `on_tick_hz`:** Added `ContractDiagnostic`, `strict_contracts(true)`, `runtime_errors()` capturing unregistered commands, rejected reactive `request_write` errors, and native renderer errors, plus `ControlFlow::WaitUntil` + interval accumulator enforcement for `on_tick_hz`.
- **Visual Polish Across All 9 Hardware `wgpu 24` Screenshots:**
  - Fixed global optical vertical text centering across all 34 widgets (removed duplicate `+ size * 0.36` baseline shift).
  - Upgraded all 4 M8.3 AUL showcases (`studio_editor` with transparent `ViewportHole` over live 3D PBR backdrop, `file_explorer`, `responsive_dashboard` with axes/SLA line/multi-width check, `aaa_game_ui` with 512px Starfall Halberd & radial hub) and all 5 M8.4 external apps (`file-explorer` real disk `mkdir`/`rename`, `text-editor` syntax/find highlights/collapsible sidebar, `hmi-monitor` enforced Interlock & honest `-0.4s` timeline, `node-editor` auto Fit Graph + direct port-to-port wire dragging, `game-character-menu` 3D Celestial Grimoire & Astrolabe + synced rune wheel).
- **Independent Codex Re-Review & Post-Re-Review Closure:** Archived verbatim re-review in [docs/CODEX-M8.5-REREVIEW.md](docs/CODEX-M8.5-REREVIEW.md), then closed every remaining P0-2 edge case and P1 seam it flagged.
- **Verification:** `.\scripts\check-deps.ps1` (7/7 crates, 0 forbidden), `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings in both `D:\Axiom_UI` and `D:\Axiom_UI_Samples`), `cargo test --workspace` (**49/49** main tests + **5/5** external sample tests = **54/54 PASS**), live native `standalone_app --smoke 3` (PASS), external workspace `398` packages / `0` forbidden deps, and updated pinned BPE benchmark (`docs/evidence/m8/bpe_token_report.json`).

---

## M9 — AUL v1.1 Semantic Compression & Token-Oriented Ergonomics (2026-12-19)

- **Design Principle Verified Empirically (`Semantic Compression, not Character Compression`):**
  - Measured via `tiktoken-rs 0.12.1` (`o200k_base` & `cl100k_base`): extreme 1–2 char keyword abbreviation (`Button`→`B`, `Window`→`W`, `border`→`bd`) saved only `-1.9%` `o200k` tokens on `studio_editor.aul` while destroying readability; readable semantic compression cut **19.7%–26.7%** across real production UIs without losing clarity or creating dual-syntax `Compact` overfitting.
- **Core & Authoring Additions (100% Backward-Compatible):**
  1. **Built-In Theme Semantic Styles (`catalog.rs`, `compiler.rs`):** Registered reusable semantic classes across all 5 built-in themes (`Studio`, `Graphic`, `Arcane`, `Classic`, `Modern`): `.Primary`, `.Danger`, `.Secondary`, `.Subtle`, `.SidePanel`, `.BottomPanel`, `.CardPanel`, `.CardCompact`, `.Heading`, `.Subheading`, `.Muted`, `.Viewport`, `.ToolRow`, `.VDivider`, `.HDivider`; document-defined `style Name:` overrides built-in styles (`PROP-01`).
  2. **Compile-Time Data Scopes (`ir.rs`, `parser.rs`, `compiler.rs`, `formatter.rs`):** Added `scope=<prefix>` on any node with nested composition, `scope=/` reset, `@/abs.path` root escape, component caller-scope hygiene (no double-scoping), and lossless `formatter.rs` round-trip. Cleared in compiled Canonical IR for exact equivalence with long-hand AUL.
  3. **Schema-Driven Positional Arguments (`catalog.rs`, `axiom-ui/src/lib.rs`):** Calibrated `Catalog::positional_prop` (`MenuBar`/`ComboBox`/`ListBox`/`ContextMenu` → `options`, `Tabs` → `tabs`, `Input` → `placeholder`, `TableView` → `columns`, `TreeView`/`PropertyGrid` → `rows`, `StatusBar` → `text`) and added contract diagnostic checking on positional `@binding`s.
  4. **High-Value Compound Shorthands & Stable Binding Identity (`parser.rs`, `compiler.rs`, `pipeline.rs`):** Added `offset=x,y` (→ `x`/`y` `Length::Px`) and `range=min..max` (→ `min`/`max` finite `f64`); anonymous leaf controls with unique `<-> path` derive deterministic `bind:<path>` identity with compile-time `duplicate_anonymous_binding` guard.
  5. **Relative Atomic Patching (`patch.rs`):** Added `PatchOp::AdjustProp` (`#inspector w+=40`, `#slider value-=0.5`) with finite + validator checks, full atomic rollback, and monotonic Undo/Redo (**13 `o200k` tokens / 27 B** for single-line relative patch on a 1,000-node tree, `-99.91%`).
- **Migrated All 9 Real Production `.aul` Apps & Verified Real BPE Gains (`verify_tokens`):**
  - Cross-format M9 AUL (`o200k_base`):
    - Settings Dialog: `142` → **`121`** (`-14.8%` vs M8.5; `-60.7%` vs Slint, `-65.0%` vs `egui`, `-69.7%` vs HTML+CSS, `-85.5%` vs IR JSON).
    - SCADA HMI Panel: `370` → **`290`** (`-21.6%` vs M8.5; `-51.8%` vs Slint, `-61.5%` vs `egui`, `-70.1%` vs HTML+CSS, `-85.7%` vs IR JSON).
  - All 9 real apps (`studio_editor` `782→573` `-26.7%`, `file_explorer` `579→466` `-19.5%`, `responsive_dashboard` `872→745` `-14.6%`, `aaa_game_ui` `1280→1042` `-18.6%`, external `file-explorer` `597→504`, `text-editor` `556→424`, `hmi-monitor` `1124→884`, `node-editor` `494→383`, `game-character-menu` `1360→1118`): **total `7,644` → `6,139` `o200k` tokens (`-19.7%`, `-83.9%` to `-85.9%` vs Canonical IR JSON)** with 100% visually verified GPU pixel equivalence across all 9 screenshots.
- **Verification:** `.\scripts\check-deps.ps1` (7/7 crates, 0 forbidden), `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings in both repos), `cargo test --workspace` (**50/50** main tests incl. `m9_semantic_compression_equivalence_scope_theme_and_relative_patch` + **5/5** external sample tests = **55/55 PASS**), live native `standalone_app --smoke 3` (PASS).

---

## M10a — Engine Migration Gap Closure (`A1`–`A10`, `B1`–`B7`, `N1`–`N4`, `N7`, `N8`, `N10`, `N11`, Tag `v0.10.0-m10a`, 2026-12-22)

- **Scope:** Closed every Group A (`G-2`, `G-7`, `G-8`, `G-21`–`G-41`) and Group B (`G-1`, `G-4`, `G-5`, `G-13`–`G-20`, `G-31`) engine-migration gap plus newly audited M3/Play-in-Tab essentials (`screen_fade`, `pointer_events="none"`, `z_layer`, `WrapRow`, `current_cursor_icon`, `doubleclick`, `has_glyph`/`find_missing_glyphs`, `is_text_input_focused`/`set_focus`, `TextureFilter::Nearest`, sub-viewport `origin_px`+`scissor_px`), while preserving 100% `ARCH-01` engine independence and full backwards compatibility.
- **Core, Renderer, FontSystem, Adapter & SDK Additions:**
  - `axiom-ui-core`: Added generic `flex_wrap` (`WrapRow`) + `direction="rtl"` (`layout.rs`), `Overlay` chrome-free embedded root (`G-5`), `pointer_events` (`auto`/`none`, inherited), `z_layer` (`background`/`normal`/`foreground`), `focusable`, `:focus-visible` (`G-16` — pointer clicks never leave a blue focus box; keyboard `Tab` does), non-dispatching `UnifiedUiEngine::hit_test_query` (`B2`/`G-15`), `doubleclick` dispatch (`N3`), and focus helpers (`focused_author_id`, `is_text_input_focused`, `set_focus_by_author` — `N8`).
  - `axiom-ui-render`:
    - `wgpu_renderer.rs`: Added persistent growable `globals`/`vertex`/`index` GPU buffers + retained single-pass `CompiledBatchCache` (`B1`/`G-17`/`G-31`), `encode_to_view` into host `&mut CommandEncoder` + `&TextureView` + `RenderPassTimestampWrites` with zero internal `queue.submit` (`B3`/`G-1`), `warm_up` pre-rasterization (`B4`/`G-4`/`G-13`), fixed `dummy_white_tex` to `Rgba8Unorm` for HDR `Rgba16Float` compatibility (`B7`/`G-19`), and `TextureFilter::Linear|Nearest` + `upload_rgba_auto` (`G-37`/`N10`).
    - `text.rs`: Added `family_aliases` + TTF/OTF family extraction in `load_font_bytes`/`load_font_bytes_shared` (`A8`/`G-22`), `%WINDIR%\Fonts` lookup + `from_font_bytes` (`B6`/`G-20`), zero-rasterization `TextMeasurer::measure_text` (`A2`), `preload_chars` (`B4`), and `has_glyph`/`find_missing_glyphs` (`N7`).
  - `axiom-ui-axiom-adapter`: Added `CompiledUiDocument` cache (`A10`/`G-25`), `LoweringOptions` (`A1`–`A10`/`N1`), exact `bound_ui.rs` 9-region max widths & `PanelLayout::Wrap` (`A1`/`G-40`), real `TextMeasurer` multi-line sizing & full-width bottom panel (`A2`/`G-39`/`G-41`), theme button `normal`/`hover`/`pressed`/`disabled`/`selected`/focus states & modal page stacking (`A3`/`G-7`/`G-29`/`G-33`/`G-36`), draw-ordered `HitTarget`s + `hit_test`/`hit_test_interactive`/`slider_value_at` (`A4`/`G-2`/`G-28`/`G-35`), per-widget `WidgetVisualOverride` (`alpha`/`offset`/`scale`/`number_override`/`forced_visible`) & `ProgressFlash` (`fraction >= flash.at` glow+fill+label pulse — `A5`/`G-21`/`G-24`), recursive empty-panel suppression & full-scale `safe_inset` (`A6`/`G-34`/`G-38`), `session_controls` + `doc.flow` + default click-through `prompt` + `RuntimeCommand::Host` (`A7`/`G-23`/`G-32`), modal `focus_order`/`modal_focus_next`/`command_for_target` (`A9`/`G-26`), `AnimationParamReads` + `pre_localized_text`/`strict_locale_fallback` (`A10`/`G-27`/`G-30`), and `ScreenFadeOverride` (`N1`).
  - `axiom-ui`: Gated `axiom-ui-platform` (`winit`/`rfd`/`arboard`/`accesskit_winit`) behind `default = ["desktop"]` (`B7`/`G-14`, verified `0` forbidden desktop deps with `--no-default-features`); added `App::fonts(Arc<FontSystem>)` (`B6`), `UiSession::prepare` (`B4`), `encode_to_view` (`B3`), `(device, format)`-keyed renderer cache + `release_gpu_resources` (`B5`/`G-18`), `hit_test` (`B2`), `current_cursor_icon` (`N3`), `is_text_input_focused`/`focused_id`/`set_focus` (`N8`), and `upload_texture_rgba`/`release_texture` (`N10`).
- **Measured Hardware GPU & Verification Results:**
  - `m10a_migration_gaps` B1/B4 hardware GPU timing: prepared Frame 0 = **`2.04 ms`** (release) / **`5.87 ms`** (debug); unchanged `DisplayList` cached `encode_to_view` (30-frame avg, `batch_cache_hit = true`) = **`0.1117 ms`** (release) / **`0.1225 ms`** (debug).
  - Verified HDR `Rgba16Float` target, cross-device switch on same `UiSession`, and pixel-exact Play-in-Tab sub-viewport (`origin_px` + `scissor_px`).
  - `.\scripts\check-deps.ps1` (7/7 crates, 0 forbidden), `cargo clippy -p axiom-ui --no-default-features -- -D warnings` (0 warnings, `0` desktop deps), `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings in both repos), `cargo test --workspace` (**53/53** main tests + **5/5** external sample tests = **58/58 PASS**), live `standalone_app --smoke 3` (PASS). Tagged **`v0.10.0-m10a`**.

---

## M10b — Editor Chrome, Interactive Widgets, DnD/Dock & `G-50`..`G-54` Follow-ups (`C1`, `C2`, `C5`, `C6`, `C7`, `N5`, `N6`, `N9`, `N10`, `G-50`..`G-54`, Tag `v0.10.0-m10b`, 2026-12-23)

- **Scope:** Implemented the full M10b editor-chrome & interactive widget milestone (`C1`, `C2`, `C5`, `C6`, `C7`, `N5`, `N6`, `N9`, `N10`) plus the newly recorded adapter/renderer follow-up gaps (`G-50`..`G-54`), while preserving 100% `ARCH-01` engine independence and full source compatibility across all 5 external sample apps.
- **Adapter & Renderer Follow-ups (`G-50`..`G-54`):**
  - `axiom-ui-axiom-adapter` (`lowering.rs`, `lib.rs`): Added `LoweringOptions::{bottom_scroll_y, fade_elapsed_ticks}`, `ObservedScrollRegion`, and `LayoutObservation::{bottom_scroll, scroll_bottom_by}` with an 87% viewport height cap + clipping + scrollbar + shifted hit targets so 16 choices on 800×480 are all scrollable and clickable (`G-50`/`A11`); included panels owned by currently open pages in `compute_layout_diagnostics` overlap checks (`G-51`); added `ScreenFade.ticks` progress interpolation (`fade_elapsed_ticks`) and `caption_class` font family/size/color/alpha/shadow styling (`G-53`).
  - `axiom-ui-render` (`text.rs`, `wgpu_renderer.rs`): Proportional nine-slice margin clamping preserving a 1 px stretchable center band (`src >= 2 px`) instead of rejecting oversized margins with `invalid_nine_slice` (`G-52`); `FontSystem` per-family face replacement & `remove_font_family` + monotonic `font_generation()` triggering automatic `GlyphAtlas::clear_entries()` on hot reload (`G-54`).
- **Core Runtime & Authoring (`axiom-ui-core`, `axiom-ui-authoring`):**
  - `ReactiveGraph` (`runtime.rs`): Incremental list mutation API (`list_push`, `list_extend`, `list_splice`, `list_remove`, `list_clear`, `list_len`) plus per-path `path_revisions` (`C1`/`G-10`).
  - `UnifiedUiEngine` (`pipeline.rs`): Zero-clone borrowed `TypedValue::List` prop swapping (`borrowed_list_props`) + selective `repeat_sources` reconciliation (cutting 4,000-row structured Console incremental append+resolve from `220 ms` to **`0.959 ms`** isolated release / `1.214 ms` parallel test); runtime `RepeatSpec::ForEach`/`Count` keyed expansion with `@binding` / `@row.field` action arg interpolation (`C1`/`G-11`); full framework Drag & Drop lifecycle (`DragPayload`, `ActiveDrag`, `DragDropEvent`, 5 px threshold, ghost pill, drop highlight, `ViewportHole` drops, self-drop passthrough for internal reparenting, `Escape` cancel — `C5`/`G-45`); generic `WidgetPaintProvider::layout_children_override` child-rect hook; click-outside & `Escape` overlay dismissal (`close_overlays`); `open_context_menu`, `scroll_to`, `scroll_offset`, `set_modifiers`, `active_drag`, and `FloatingWindow` absolute geometry override.
  - `layout.rs` / `catalog.rs` / `compiler.rs`: Unbounded non-shrinking `"scroll"` layout (`N6`); registered `FloatingWindow`, `DockView`, and 26 M10b properties; protected `for`/`repeat` loop variables from `scope=...` prefixing.
- **Interactive Editor Widgets & Unified SDK (`axiom-ui-widgets`, `axiom-ui`):**
  - `TableViewWidget` (`C1`): Zero-copy structured `TypedValue::Record` rows/cells (`color`, `bg`, `badge`, `icon`, `icon_texture`, `font`, `bold`, clickable `link`/`button` custom `action`), `Ctrl`/`Shift` multi-select, `stick_to_bottom` auto-tail & user scroll-up unlock.
  - `TreeViewWidget` (`C2`): Structured records + `"id::depth:icon:label"` + legacy strings, stable ID selection distinguishing duplicate labels, real chevron & `ArrowLeft`/`ArrowRight` expand/collapse, custom icons/textures/badges, `Ctrl`/`Shift` multi-select, `F2`/double-click inline rename (`tree_rename`), drag reparent/reorder (`tree_reparent`).
  - `DockWidget` (`C6`) & `dock.rs`: Interactive `Dock`/`DockView` backed by `DockController` JSON (`compute_layout_parts`, `set_split_ratio_at_path`, `close_pane`, `reorder_tab`, `hit_drop_zone`), live splitter dragging, tab select/close/drag-to-dock/overflow `…`, `ViewportHole` center support, and child subtree layout via `layout_children_override`.
  - `MenuBarWidget` & `ContextMenuWidget` (`C7`): Nested `MenuItemSpec` submenus, separators, right-aligned shortcuts, checkmarks, disabled items, hover-switch, viewport-clamped cursor popup, click-outside & `Escape` dismiss.
  - `FloatingWindowWidget` (`N5`), 2D `ScrollViewWidget` (`N6`), anchored `PopupWidget` (`N9`), and texture icon (`icon_texture`/`icon_uv`/`icon_tint`/`icon_size`) + tab badges & close `×` on `Button`/`Tabs` (`N10`).
  - `axiom-ui` SDK (`lib.rs`): Re-exported DnD & Dock types and exposed `push_list_item`, `extend_list`, `splice_list`, `remove_list_item`, `clear_list`, `open_context_menu`, `close_overlays`, `scroll_to`, `scroll_offset`, `set_modifiers`, `active_drag` across `CommandCtx`, `UiSession`, and `HeadlessApp`.
- **Measured Performance & Verification Results:**
  - `m10b_editor_widgets` (`C1`) 4,000-row structured Console incremental append + resolve (avg over 25 appends): **`0.959 ms`** isolated `--release` (`1.214 ms` under parallel test load; down from `220 ms` pre-zero-clone optimization).
  - `.\scripts\check-deps.ps1` (7/7 crates, 0 forbidden), `cargo clippy -p axiom-ui --no-default-features -- -D warnings` (0 warnings), `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings in both `D:\Axiom_UI` and `D:\Axiom_UI_Samples`), `cargo test --workspace` (**59/59** main tests including `m10b_editor_widgets` 4/4 + `m10b_adapter_followups` 2/2 + **5/5** external sample tests = **64/64 PASS**), live `standalone_app --smoke 3` (PASS). Tagged **`v0.10.0-m10b`**.

---

## M10c — Tooltips, `NumberInput`, `Collapsible`/`Grid`, Code Editor Spans, `DrawMesh`, `N12`/`N14` & `G-55` (`C3`, `C4`, `C8`, `C9`, `N12`, `N13`, `N14`, `G-55`, Tag `v0.10.0-m10c`, 2026-12-23)

- **Scope:** Closed every remaining editor/engine-migration gap in `GAPS.md` (`G-43`, `G-44`, `G-48`, `G-49`, `G-55` — bringing `G-1`..`G-55` / `A1`–`A12` / `B1`–`B7` / `C1`–`C9` / `D1` to 100% upstream closure) plus `N12`–`N14` polish widgets, arbitrary 2D triangle mesh rendering, physical/modifier-only key capture, and `needs_repaint()` idle convergence.
- **Adapter, Core, Renderer, Platform, Widgets & SDK Additions:**
  - `axiom-ui-axiom-adapter` (`lowering.rs`): Non-modal open page panels now sort by `z` together with base root panels (`A12`/`G-55`), while modal pages (and pages stacked above the topmost modal) still render on top with scrims and hide pages beneath them.
  - `axiom-ui-core` & `axiom-ui-render` (`display_list.rs`, `wgpu_renderer.rs`, `cpu_ref.rs`): Added `MeshVertex` + `DisplayCmd::DrawMesh { vertices, indices, texture }` with strict validation (finite pos/uv, `indices.len() % 3 == 0`, bounds check, valid texture handle), full `wgpu 24` fast-batch + direct rendering (colored & textured), and matching CPU-reference barycentric rasterization (`N13`).
  - `axiom-ui-core` & `axiom-ui-platform` (`types.rs`, `pipeline.rs`, `platform/src/lib.rs`, `catalog.rs`):
    - Added `UiKeyEvent::{physical_key, release, with_physical_key, is_modifier_key}`, `capture_modifiers=true` press/release dispatch for standalone modifier keys, `winit` `PhysicalKey::Code` + `ModifiersChanged` forwarding, and unified `needs_repaint()` covering dirty state, animations, active drag, spinners, and pending hover tooltip timers (`N14`).
    - Added universal plain, rich multi-line (`title`/`body`/`Shortcut:` pill), and disabled (`disabled_tooltip`) hover tooltips with configurable `tooltip_delay_ms`, `tick_time(now_ms)`, `active_tooltip()`, and viewport clamping — working on any widget including disabled controls and non-interactive `Text` nodes (`C3`/`G-43`).
    - Added `Grid striped=true` alternating row bands (`C8`/`G-48`), `Collapsible` collapsed/expanded layout support, `Text truncate=true` real `TextMeasurer` `"…"` ellipsis (`N12`), and fixed `close_overlays()` / click-outside ownership for `ColorPicker` & `ComboBox` value bindings.
  - `axiom-ui-widgets` (`standard_widgets.rs`):
    - `NumberInputWidget` (`C4`/`G-44`): Horizontal drag-to-scrub (`Shift` 0.1× / `Ctrl` 10×, live preview write, **single commit** on `pointerup`), click/double-click inline numeric edit (`Enter` commit, `Escape` restore), range/step clamping, colored `prefix`/`unit`, `mixed=true` (`"—"`), and `ew-resize`/`text` cursor.
    - `CollapsibleWidget` (`C8`/`G-48`): Interactive `▾`/`▸` section header with persistent `collapsed` state, child hiding, and sibling reflow.
    - `TextAreaWidget` (`C9`/`G-49`): Per-span syntax colors (`spans` prop + built-in WGSL/Rust/AUL/JSON per-token highlighter), wavy error/warning underlines (`diagnostics` prop + hover diagnostic `__hover_tooltip`), and `word_wrap=false` horizontal scrolling (`scroll_x`, `Shift+Wheel`, horizontal scrollbar).
    - `N12` widgets: `ColorPickerWidget` floating RGBA/HSV popup rendered via `DisplayCmd::DrawMesh` (SV square, Hue bar, Alpha bar, live `#RRGGBBAA` readout, `Escape`/click-outside close), `CheckboxWidget` `indeterminate=true` dash, `SpinnerWidget` rotating `DrawArc` (keeps `needs_repaint() == true`), and `LinkWidget` underlined clickable action link.
  - `axiom-ui` SDK (`lib.rs`): Re-exported `MeshVertex`, wired `on_window_modifiers`, and exposed `needs_repaint()`, `tick_time()`, and `active_tooltip()` on `UiSession` and `HeadlessApp`.
- **Verification Results:**
  - `.\scripts\check-deps.ps1` (7/7 crates, 0 forbidden), `cargo fmt --all` clean, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings in both `D:\Axiom_UI` and `D:\Axiom_UI_Samples`), `cargo clippy -p axiom-ui --no-default-features -- -D warnings` (0 warnings).
  - `cargo test --workspace` (**66/66** main tests including `m10c_adapter_g55` 1/1 + `m10c_polish_and_mesh` 6/6 with hardware GPU + CPU-ref `DrawMesh` parity + **5/5** external sample tests = **71/71 PASS**), live `standalone_app --smoke 3` (PASS). Tagged **`v0.10.0-m10c`**.

---

## M10d — Engine Integration Feedback Fixes (`G-56`, `G-58`–`G-66`, `G-26`, Tag `v0.10.0-m10d`, 2026-12-23)

- **Scope:** Closed every single live-integration gap discovered when the Axiom Game Engine upgraded to `v0.10.0-m10c` (`E0` `G-62`, `E1` `G-58`, `E1b` `G-64`, `E2` `G-56`, `E3` `G-59`, `E4` `G-60`/`G-26`, `E5` `G-61`, plus `G-63`, `G-65`, `G-66`).
- **Core, Renderer, Widgets & Adapter Fixes:**
  - `G-62` (E0 Crash): Clamped scrollable bottom-panel thumb minimum height to `(22.0 * scale).min(scroll_vp.h)` and guarded zero-height viewports so windows down to `1280×1` lay out without panicking.
  - `G-58` (E1) + `G-61` (E5): Added `TextMeasurer::measure_text_weighted` (with real `Weight(weight)` in `FontSystem`, `+0.5 px` safety margin before `.ceil()`, and bounded 4,096-entry `measure_cache` automatically invalidated on font hot-reload) and wired matching draw weights across `layout.rs` (`LayoutNode::text_weight`) and `lowering.rs`.
  - `G-64` (E1b): Unified generic `Text` horizontal padding between `build_layout_node` and `emit_node_paint_and_hit` (default `8 px` left/right included in layout width; explicit `pad=0` aligns text flush to `rect.x`), preventing auto-width `Text` in `Stack`/`Row` from spuriously wrapping.
  - `G-65`: Added `WidgetPaintProvider::preferred_size_measured` and wired real `measure_text_weighted` widths into `Button`, `Badge`, `Link`, and `Checkbox`/`Toggle`, replacing inflated character-count estimates and the 76 px minimum button floor.
  - `G-66`: Upgraded `ProgressWidget` to render explicit `color` / `bar_color` as `PaintFill::Solid` (or explicit `LinearGradient`), track `background`, and optional centered `text` label (`text_color`, `font`, `weight`, `text_align`).
  - `G-56` (E2): `eval_condition_with_params` now compares `Scalar::Int` vs `Scalar::Int` with exact 64-bit `i64` arithmetic instead of lossy `f64` beyond `2^53`.
  - `G-59` (E3): Lowered unplaced bottom document panels *below* root panels (matching egui `TopBottomPanel::bottom` vs floating `Area`), and ensured the topmost open modal page ALWAYS renders last on top even when non-modal pages appear after it in `open_pages`.
  - `G-60` & `G-26` (E4): Added `LoweringOptions::session_status_text`, preserved authored locale casing (including single-locale documents), added non-modal + slider entries to `obs.focus_order`, added `focus_next`, `slider_step`, `scroll_bottom_to_focus`, and `focus_commands` lookup for offscreen scrolled choices.
  - `G-63`: Extended pure-opacity `SourceOver` `DisplayCmd::Layer` fast direct compositing to `render_to_texture` (no `COPY_SRC` texture copy required) and omitted tight layout bounds on effect layers so fading + sliding widgets are never clipped.
- **Verification Results:**
  - `.\scripts\check-deps.ps1` (7/7 crates, 0 forbidden), `cargo fmt --all` clean, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings in both `D:\Axiom_UI` and `D:\Axiom_UI_Samples`), `cargo clippy -p axiom-ui --no-default-features -- -D warnings` (0 warnings).
  - `cargo test --workspace` (**75/75** main tests including `m10d_engine_feedback` 5/5 + `m10d_text_button_progress_and_layer` 4/4 + **5/5** external sample tests = **80/80 PASS**), live `standalone_app --smoke 3` (PASS). Tagged **`v0.10.0-m10d`**.

---

## M10e — Scrollbar Crash Guard, ADV Session-Bar Measurement, `on press: emit` Permissions & Zero-Clone Frame Caching (`G-67`, `G-68`, `G-69`, `G-70`, Tag `v0.10.0-m10e`, 2026-12-24)

- **Scope:** Closed the four follow-up items recorded in `GAPS.md` after Axiom Game Engine live validation on `v0.10.0-m10d`: `G-68` (F0 crash), `G-67` (F1 ADV session bar wrap), `G-70` (F2 `on press: emit` permission gate), and `G-69` (idle `DisplayList` clone elimination).
- **Fixes Applied:**
  - `G-68` (F0 Crash — `axiom-ui-widgets`, `axiom-ui-core`): Guarded every scrollbar thumb `.clamp(min, max)` across `ScrollView` (vertical & horizontal), `TextArea` (vertical & horizontal), and `TableView` (`standard_widgets.rs`) so `min_thumb = min.min(track)` always satisfies `min <= max`, skipped drawing zero/tiny tracks (`track <= 2.0`), and hardened `Constraints::clamp` and `resolve_dim` (`layout.rs`) against inverted bounds.
  - `G-67` (F1 ADV Session Bar — `axiom-ui-axiom-adapter`): Unified `measure_session_bar`, `draw_session_bar`, and `draw_button_visual_state` (`lowering.rs`) on a shared `DEFAULT_BUTTON_FONT_SIZE` (`14.0 * scale`) with `pad_x = 10.0 * scale` (exceeding `draw_button_visual_state`'s `12.0 * scale` inset), keeping bilingual/CJK labels like `"SAVE / 存檔"` and `"LOAD / 讀檔"` strictly on one line at 1.0× and 1.5× scale.
  - `G-70` (F2 `on press: emit` — `axiom-ui-core`, `axiom-ui`): Added `"*"` wildcard support and ergonomic helper methods (`allow_emit`, `allow_all_emits`, `allows_emit`, `allow_state_write`, `allows_state_write`) on `CommandPermissions` (`behavior.rs`) while preserving default-deny on bare `UnifiedUiEngine`; wired `App::into_session` to auto-authorize registered `.command(...)` names (including `"*"` catch-all), synced permissions to secondary windows, re-exported `CommandPermissions`, and exposed explicit permission builders on `App` and `UiSession`.
  - `G-69` (Zero-Clone Idle Frame — `axiom-ui-core`, `axiom-ui`): Added `UnifiedUiEngine::resolve_frame_ref(...) -> Result<&DisplayList, UiError>` (`pipeline.rs`) and `UiSession::resolve_surface_display_list_ref` / `resolve_display_list_ref` (`lib.rs`), and updated `UiSession::encode_to_view` and `UiSession::render_to_texture` to borrow `&DisplayList` directly into the `wgpu` renderer with zero `DisplayList::clone()` on both idle and dirty frames.
- **Verification Results:**
  - `.\scripts\check-deps.ps1` (7/7 crates, 0 forbidden), `cargo fmt --all` clean, `cargo clippy --workspace --all-targets --offline -- -D warnings` (0 warnings in both `D:\Axiom_UI` and `D:\Axiom_UI_Samples`), `cargo clippy -p axiom-ui --no-default-features --offline -- -D warnings` (0 warnings).
  - `cargo test --workspace --offline` (**79/79** main tests including new `m10e_session_bar` 1/1 + `m10e_scroll_emit_and_zero_clone` 3/3 + **5/5** external sample tests = **84/84 PASS**), live `standalone_app --smoke 3` (PASS). Tagged **`v0.10.0-m10e`**.

---

## M11 — Dock Floating Windows & Tab Overflow, Embedded IME, Keyboard/Scrollable Menus, Text Shaping Cache & Widget Polish (`D1`–`D2`, `F1`–`F11`, `I1`–`I3`, `H1`: `G-71`..`G-83`, `G-85`..`G-88`, Tag `v0.11.0-m11`, 2026-12-24)

- **Scope:** Closed all 17 upstream items recorded in `GAPS.md` against `v0.10.0-m10e` (`D1` `G-82`, `D2` `G-83`, `I1` `G-85`, `I2` `G-86`, `I3` `G-88`, `F1`–`F11` `G-72`..`G-81`/`G-87`, `H1` `G-71`).
- **Highlights:**
  - **Dock Floating Windows & Per-Tab Metadata (`D1` `G-82`, `D2` `G-83` — `dock.rs`, `standard_widgets.rs`, `axiom-ui`):**
    - Added `DockController::compute_floating_window_parts`, `next_floating_surface_id`, `floating_surface_of_pane`, `move_floating_window`, `resize_floating_window`, `bring_floating_to_front`, `dock_pane_to_main_root`, and `DockPaneMeta` (`title`, `icon`, `icon_texture`, `icon_uv`, per-tab `closable`) on `DockWorkspace::pane_meta` (and AUL `pane_meta` prop).
    - `DockWidget` now renders and lays out all floating windows in `DockWorkspace::windows` (including child subtrees via `layout_children_override`), supports dragging title bars to move, dragging the bottom-right grip to resize, tearing docked tabs off into floating windows, re-docking floating tabs back into the main workspace, per-tab titles/icons/closable flags, and an interactive clickable/scrollable `…` overflow popup reaching every tab (verified with 15 tabs in a 600 px group).
  - **Embedded IME, Consecutive Bound Input & Keyboard/Scrollable Menus (`I1` `G-85`, `I2` `G-86`, `I3` `G-88`, `F6` `G-78`, `F7` `G-77`):**
    - Exposed `UiSession::ime_preedit`, `ime_commit`, and `ime_cursor_area` unconditionally (available with `default-features = false` as well as desktop).
    - Added `UnifiedUiEngine::sync_bound_resolved_props` (invoked on every `commit_writes` and `UiSession::set_state`) so consecutive `text_input` / `key_event` calls without intervening `resolve_*` edit the latest bound value (`"a"` + `"b"` → `"ab"`).
    - Made `MenuBarWidget` focusable with full keyboard traversal (`Tab`, `ArrowLeft`/`Right`/`Up`/`Down`, `Home`/`End`, `Enter`/`Space`, `Escape`), added matching keyboard navigation to `ContextMenuWidget`, capped tall menu popups to viewport height with wheel/keyboard scrolling and scrollbar thumb (verified with 40 items in 600 px), and added `tooltip` / `disabled_tooltip` to `MenuItemSpec` surfaced through `__hover_tooltip`.
  - **Widgets, Scroll Queries, Symbols, Normalized UV & Shaping Cache (`F1`–`F5`, `F8`–`F11`, `H1` — `G-71`..`G-76`, `G-79`..`G-81`, `G-87`):**
    - `G-71`: Re-exported `NineSlice`, `NineSliceCenter`, and `GlyphItem` from `axiom-ui`.
    - `G-72` / `G-81`: Added `seguisym.ttf` to Windows fallback fonts (`◀`, `▶`, `▾` shape cleanly) and added right-side icon props (`right_icon`, `right_icon_texture`, `right_icon_uv`, `right_icon_tint`, `right_icon_size`) + `text_align` (`left`/`center`/`right`, `G-73`) to `ButtonWidget`.
    - `G-74` / `G-75`: Bound `SliderWidget` only holds draft value while actively dragging (following host `set_state`/undo/write rejection once released), and supports `decimals` and `show_value=false`.
    - `G-76`: Added `screen_rect`, `visible_rect`, and `scroll_into_view` across `UnifiedUiEngine`, `UiSession`, and `HeadlessApp` (also auto-called on Tab focus traversal and used by `ime_cursor_area`).
    - `G-79` / `G-80`: Accepted normalized `[0..1]` UV rects in `wgpu_renderer.rs` and `cpu_ref.rs` while keeping pixel-coordinate compatibility; registered non-interactive `ImageWidget` (`Image texture=@id uv=... fit=...`).
    - `G-87`: Added bounded 4,096-entry `shape_cache` (`FontSystem::shape_text_styled_cached -> Arc<ShapedLine>`) invalidated on font hot-reload and wired it into `wgpu_renderer.rs` and `cpu_ref.rs` so partial DisplayList updates reuse shaped glyph runs in O(1).
- **Verification Results:**
  - `.\scripts\check-deps.ps1` (7/7 crates, 0 forbidden), `cargo fmt --all` clean, `cargo clippy --workspace --all-targets --offline -- -D warnings` (0 warnings in both `D:\Axiom_UI` and `D:\Axiom_UI_Samples`), `cargo clippy -p axiom-ui --no-default-features --offline -- -D warnings` (0 warnings).
  - `cargo test --workspace --offline` (**88/88** main tests including new `m11_gaps_and_dock` 9/9 + **5/5** external sample tests = **93/93 PASS**), live `standalone_app --smoke 3` (PASS). Tagged **`v0.11.0-m11`**.

---

## M11b — Auto-Wrapping & Cross-Session Tooltips, Container-Aware Pixel `Splitter`, and Virtualized `TileGrid` with Drag-Out (`A1` `G-100`/`G-84`, `A2` `G-101`, `A3` `G-102`, Tag `v0.11.0-m11b`, 2026-12-24)

- **Scope:** Closed the three newly added `A+D` items in `GAPS.md` (`A1` `G-100`/`G-84`, `A2` `G-101`, `A3` `G-102`).
- **Highlights:**
  - **`A1` (`G-100`, `G-84`) — Auto-Wrapping Tooltips + Cross-Session Overlay (`pipeline.rs`, `axiom-ui`):**
    - Upgraded `emit_tooltip_overlay` with word- & CJK-aware line wrapping (`tooltip_max_width`, default `360 px`) and exact multi-line height calculation so 300–600 char descriptions display completely without manual `\n` breaks.
    - Added `TooltipOverlay`, `build_tooltip_display_list`, `UiSession::set_suppress_tooltip_overlay`, `active_tooltip_overlay`, and `set_external_tooltip` so a clipped panel session can hand off its active tooltip to a full-window host overlay session without clipping to panel bounds.
  - **`A2` (`G-101`) — Container-Aware & Pixel-Mode `Splitter` (`pipeline.rs`, `standard_widgets.rs`, `catalog.rs`):**
    - Added `WidgetEventCtx::parent_rect` so `Splitter` computes ratio mode against its actual parent container span (instead of hardcoded `1200 px`) and supports `orientation="vertical"`.
    - Added pixel mode (`unit="px"` / `mode="px"`, `min`/`max`, and `invert=true` for right/bottom sidebars) writing exact pixel deltas, and updated `apply_resolved_props_to_layout_style` so numeric `Float`/`Int` bindings on `width`/`height`/`min_*`/`max_*` resolve directly to `Length::Px` (keeping fixed pixel columns unchanged when the window resizes).
  - **`A3` (`G-102`) — Virtualized `TileGrid`/`GridView` & Cross-Session Drag-Out (`standard_widgets.rs`, `pipeline.rs`, `axiom-ui`, `catalog.rs`):**
    - Registered `TileGrid` (alias `GridView`) with true O(visible) 2D row virtualization (verified 600 items emit `<= 35` visible images), thumbnail texture/icon + badge + centered label, single/multi select, double-click (`tile_activate`), right-click (`tile_context` + `context_menu`), wheel scroll + safe scrollbar, keyboard navigation, and drag start (`start_drag`).
    - Added `DragDropEvent::DropExternal` (+ `"drop_external"` action) when releasing a drag outside a session's viewport, plus `take_active_drag`, `set_external_drag_overlay`, `external_drag_over`, and `external_drop` (and implicit `drop_target` whenever `drop_accept` is set) for full cross-session / host drag-and-drop.
- **Verification Results:**
  - `.\scripts\check-deps.ps1` (7/7 crates, 0 forbidden), `cargo fmt --all` clean, `cargo clippy --workspace --all-targets --offline -- -D warnings` (0 warnings in both `D:\Axiom_UI` and `D:\Axiom_UI_Samples`), `cargo clippy -p axiom-ui --no-default-features --offline -- -D warnings` (0 warnings).
  - `cargo test --workspace --offline` (**91/91** main tests including new `m11b_tooltip_splitter_tilegrid` 3/3 + **5/5** external sample tests = **96/96 PASS**), live `standalone_app --smoke 3` (PASS). Tagged **`v0.11.0-m11b`**.

---

## M11c — Multi-Round Codex Review Hardening & AI Token-Efficiency Design Guide (Tag `v0.11.0-m11c`, 2026-12-25)

- **Scope:** Remediated every finding from the initial Codex review (`gpt-6.3-astra`, 18 findings) plus **15 iterative adversarial review rounds** with Codex `gpt-6.2-sol` (`high` reasoning effort) — resolving all P1/P2/P3 defects through Round 15 (Round 16 deferred after hitting Codex usage limit) — and published the mandatory bilingual AI Design & Token-Efficiency Guide linked directly from the root READMEs.
- **Highlights:**
  - **AI Design & Token-Efficiency Guide (`docs/AI_DESIGN_GUIDE.md`, `docs/AI_DESIGN_GUIDE.zh-TW.md`, `README.md`, `README.zh-TW.md`):**
    - Documented the 7-level AI Token-Efficiency Hierarchy (*"Semantic Compression, not Character Compression"*), non-negotiable `ARCH-01` & zero-breaking-change extension rules, single-source-of-truth layout/paint/hit/focus invariants, retained zero-clone invariants, and the pre-flight verification checklist.
  - **Zero-Clone Borrowed Lists, Reactive Authority & Typed Patch Preservation (`runtime.rs`, `pipeline.rs`, `axiom-ui/src/lib.rs`):**
    - Unified in-flight optimistic list borrowing directly against `ReactiveGraph::in_flight_writes` (cleared on `apply_host_ack`, `reject_host_write`, `set_input`, and mutating list operations while preserved on no-op list calls) with consistent aliasing order (`borrow_lists_into_props` / `return_lists_from_props`).
    - Added generic zero-clone intrinsic measurement change detection (`check_borrowed_intrinsic_layout_changed`) so auto-sized widgets measuring borrowed lists invalidate layout immediately while high-frequency `fill` widgets (`Chart`/`PropertyGrid`/`TableView` @ 60 Hz) trigger **0** redundant layout passes.
    - Added `ReactiveGraph::{authorize_writable_if_absent, copy_writable_authorizations_from}` so `UiSession::apply_patch_aul`, `CommandCtx::apply_patch_aul`, and secondary surfaces preserve explicit `App::writable(..., ValueType)` constraints.
    - Added cascade-respecting live `resolve_prop_or_borrowed`, `sync_bound_resolved_prop` (with `synced_prop_backups`, positional bindings, disabled-state gating, and `CommandCtx::set` parity), and zero-clone `eval_condition_with_fallback`.
  - **Overlay Focus Stack, Live Visibility & Indexed Zero-Clone Hit-Testing (`hit.rs`, `pipeline.rs`, `standard_widgets.rs`):**
    - Added `overlay_restore_focus_stack` with out-of-order relinking (`remove_overlay_from_restore_stack`), unified focus eligibility (`can_accept_focus`), two-phase snapshot overlay dismissal (`close_overlays_inner`), newer-`Popup` keyboard isolation (`active_open_context_menu`), and bound `Popup`/`ContextMenu` `on_props_sync` reopen reconciliation.
    - Added `author_to_instance_id` O(1) index and zero-clone `hit_test_slice_filtered` aligning live visibility across `visible_rect`, `hit_test_query`, `hit_instance_at`, `resolve_drop_target_at`, `accessibility_tree`, `cycle_focus`, and `set_focus`.
  - **Widget, Compositing & Renderer Parity Hardening (`standard_widgets.rs`, `dock.rs`, `cpu_ref.rs`, `catalog.rs`):**
    - Added `CompositeChildLayer` (`composite_child_layers_ctx` with `unclipped` layers) for z-ordered floating `Dock` chrome/panes + `DockController::dock_pane_to_main_root` guards + `DockWidget::on_props_sync` one-way/A-B-A reconciliation.
    - Hardened `TileGrid` (`multi_select` right-click two-way binding preservation, authoritative selection, ancestor-scroll hit alignment, `fires_default_click_action` empty-space bubbling), `ImageWidget` (`emit_display_cmds_with_textures`, `texture_width`/`texture_height`, 1×N strip & `fit="contain"/"cover"` texel aspect ratio), `CpuReferenceRenderer` nine-slice 1 px margin texel coordinates, `FloatingWindow` scrolled-parent dragging, `Slider` `decimals=0`, `MenuBar`/`ContextMenu` coordinate-aware `on_wheel_at` + `can_open_overlay`, and multi-pointer `take_active_drag` handoff.
- **Verification Results:**
  - `.\scripts\check-deps.ps1` (7/7 crates, 0 forbidden), `cargo fmt --all` clean, `cargo clippy --workspace --all-targets --offline -- -D warnings` (0 warnings in both `D:\Axiom_UI` and `D:\Axiom_UI_Samples`), `cargo clippy -p axiom-ui --no-default-features --offline -- -D warnings` (0 warnings).
  - `cargo test --workspace --offline`: **125** main unit/integration tests + **1** doc-test (**126/126**, including **35/35** new regression tests in `crates/axiom-ui/tests/m11c_codex_review_fixes.rs`) + **5/5** external sample apps (`file-explorer`, `game-character-menu`, `hmi-monitor`, `node-editor`, `text-editor`) = **131/131 PASS**, live `standalone_app --smoke 3` (PASS). Tagged **`v0.11.0-m11c`**.

---

## M12 — Text Editing, GPU Antialiasing & Layout Fixes from the Engine Migration (`G-89`, `G-91`–`G-96`, `G-120`–`G-122`, 2026-12-25)

- **Scope:** First batch of gaps the Axiom editor recorded while moving off egui that `M11`–`M11c` did not cover, plus two defects found on the way (stroke width on the GPU, `Grid cols=N`).
- **Highlights:**
  - **Text fields (`standard_widgets.rs`):**
    - `G-95` / `G-96`: `InputWidget` selects with the mouse (captured drag) and scrolls sideways with the caret. Painting, hit-testing and the IME rect share one offset (`InputWidget::scroll_x`), which goes to the caret again when the field changes its width or the caret moves with a new text or font; the IME rect uses the field's own font and follows the caret of the composition.
    - `G-122`: `TextAreaView` is the one description of rows, scroll offsets and scroll bars for painting, pointer, wheel and keyboard. Drag selection, caret kept in view, draggable scroll bars, wheel bounded by the content; text shortened by the host is never left scrolled out of view.
    - `G-92`: `WidgetPaintProvider::reset_edit_state` (default no-op), exposed on `UnifiedUiEngine`, `UiSession`, `CommandCtx` and `HeadlessApp`. It resolves the widget's properties anew, so a `doc_id` changed since the last frame (also that of a repeated item) is the one reset, also while the field is hidden. While a computed binding has an error it resets nothing and returns `false`.
    - `WidgetPaintProvider::owns_left_drag` (default `false`): selecting text inside a `draggable` card does not drag the card.
  - **Pointer routing (`pipeline.rs`):**
    - What a widget does when a drag handed over or a cancelled surface takes its capture away reaches the host: `UnifiedUiEngine::take_cancel_outcome`, or else the outcome of the next pointer event has it (`UiSession` applies it at once).
    - A capture a widget asks for in its wheel hook is ignored: no button is held that could end it.
    - Repeats over a computed list are expanded again when the list changes (they followed only lists that are inputs).
    - `G-89`: the engine remembers which button took a capture or started a drag; only its release (or one that names no button) ends it, and other pointers do not disturb a widget one pointer has captured. `ScrollView`, `TreeView`, `Dock`, `Splitter` and `FloatingWindow` ignore other buttons' releases, and a widget cannot give its capture away on one. A second pointer's or button's drag starts when the first one's has ended; a drag whose release got lost is cancelled by the next press of its button. A widget disabled while it is held gets `pointercancel` at the release. An authored `release_capture` on another button's release does nothing. `cancel_pointer_on_surface`, `cancel_surface_interactions`, a drop and a drag handed to the host (`take_active_drag`) send `pointercancel` to the widget with the capture before they take it away; the last two leave what another button holds or has asked to drag. Cancelling one surface leaves the presses and drags of another. A drag or capture a widget asks for without a button goes by the first one that went down on it. An authored `request_capture` waits too while another pointer has the widget captured. Only the left button drags a `Slider` or `Splitter`. The desktop host leaves out mouse side buttons: `PointerButton` has no names for them.
    - `G-93`: a wheel turn not used by a leaf lying on its siblings in an `Overlay` goes on to the sibling beneath. Containers (also a painted one lying between, such as a scrim) and open drop-downs keep it. A list that is hidden or has `pointer_events=none` is no longer found by its rectangle.
    - `WidgetPaintProvider::ime_cursor_area_composing` (defaults to `ime_cursor_area_measured`): the IME rect of a field that scrolls while text is composed. `WidgetPaintProvider::on_pointer_event_with_preedit` (defaults to `on_pointer_event`) is what the pipeline calls and brings the text composed in the widget: a click in `Input` or `TextArea` goes by what is painted. `WidgetEventCtx` has no new fields.
    - `G-121`: a tooltip comes back after a click once the pointer moves without a button, and another thing under the pointer of the same widget waits for its own.
  - **Layout (`layout.rs`):** `G-91`: second measuring step `fit_heights` measures wrapped text with the width its column is arranged with and corrects the containers around it. `Text truncate=true` is one line high; its width is measured as before. `Grid cols=N` makes N equal columns (it made one), at most 1024: a larger number in the document is an error, a larger bound one is cut. A bound `truncate`, `weight` or `direction` lays out again.
  - **No room is not an error (`types.rs`, `display_list.rs`, renderers):** `G-94`: shapes, clips and images without extent are valid and draw nothing, and so do layers whose `bounds` have none (nothing in them can be hit either); negative or non-finite sizes are still refused. A failed frame never leaves its layout behind as current.
  - **Antialiasing (`tessellate.rs`, `wgpu_renderer.rs`, `cpu_ref.rs`):** `G-120`: `DrawGeometry antialias=true`, `DrawLine` and `DrawArc` get a one pixel fading band on slanted and curved edges; horizontal and vertical edges of rects and lines stay hard. Both renderers honour `antialias=false`. Both blend a stroke once where two of its segments meet, with and without antialiasing (`raster_path`, `stroke_path`, `tessellate_shape_stroke`). Stroke width on the GPU now follows the DPI scale, as the CPU reference always did. Gradients on the GPU are cut at their stops (`paint_gradient`): every colour is seen in any shape at any angle. A closed ring (`Sector` of 360°) is drawn between its two circles (`fill_ring`), also without antialiasing, which was wrong before.
  - **Blank pictures (`wgpu_renderer.rs`):** `render_offscreen_readback` runs one at a time. With 8 threads and a device each, about 1 in 150 pictures came back as zeros (NVIDIA, Vulkan); with the lock none in 10,000.
- **Known limits:** dragging past the edge of a `TextArea` or `Input` scrolls while the pointer moves, not while it rests there. Children of custom layouts keep the height measured with the full width. Until the next good frame, `screen_rect` and hit queries after a failed frame answer with the failed frame's geometry (as before `M12`). A widget that is hidden while it has the pointer captured still gets its moves (as before). Rects and lines between whole pixels have soft edges on the CPU reference and hard ones on the GPU (as before). A colour stop with less than a millionth of the gradient to its neighbours (thinner than 1/256 pixel up to 3900 pixels) can be lost on the GPU. A polygon that crosses itself is cut into other triangles on the GPU than the even-odd rule of the CPU reference gives, with hard edges where its lobes cancel out (as before). A painted container without `hit` lets the wheel through where it is itself the topmost thing under the pointer, as it does clicks (as before). A polygon that is thinner than a pixel on average but solid in one place (a square with a very long hair) is faded as a whole on the GPU. Corners of a stroke are pointed on the GPU (up to four times as far out as its edge) and round on the CPU reference. Two taps by two pointers on the same item can make a double click (as before). A polygon with a part much thinner than the rest (under a pixel) has hard edges on the GPU, as without antialiasing. Ctrl+A in a `TextArea` leaves the view where it is, as editors do. The GPU blends a translucent stroke that is wider than its shape more than once where it crosses the middle (as before).
- **Cost (release, median of 100 frames, one machine):** tree of 300 rows with two columns each, width changing every frame: 28.5 → 28.6 ms where no text wraps, 28.4 → 36.9 ms where all 300 descriptions wrap. `TextArea` with 3000 lines, one key or wheel step plus frame: 0.86 → 0.95 ms and 0.69 → 0.76 ms.
- **Verification Results:**
  - `.\scripts\check-deps.ps1` (0 forbidden), `cargo fmt --all` clean, `cargo clippy --workspace --all-targets --offline -- -D warnings` and `cargo clippy -p axiom-ui --no-default-features --offline -- -D warnings` (0 warnings), `D:\Axiom_UI_Samples` clippy (0 warnings) and tests (5/5).
  - `cargo test --workspace --offline`: **235/235** (new: `m12_engine_gaps` 93, `m12_antialias` 16), live `standalone_app --smoke 3` (PASS). Offscreen GPU pictures at 1.0 and 1.5 scale looked at.

---

## M13 — Number Fields & Focus Loss from the Engine Migration (`G-126`, `G-129`, `G-130`, `G-132`–`G-136`, 2026-12-26)

- **Scope:** Second batch of gaps the Axiom editor recorded while moving off egui. The number field came first: every property panel of the editor needs it.
- **Highlights:**
  - **`NumberInput` (`standard_widgets.rs`):**
    - `G-135`: the field shows what it is bound to. Before, it kept its own copy after its first use, so a value set, refused or undone by the host never showed again. A field without a binding still keeps its value itself.
    - A drag goes on with moves that name no button (all moves of a real window), moves by the keys held at that moment (`Shift` ×0.1, `Ctrl` ×10; pressing one no longer makes the value jump) and writes what the field shows: without a `step` it is rounded to `precision`.
    - The text is edited as in `Input`: caret, selection, copy, paste, undo, IME rect; all of it is selected at the start, and only what can be part of a number is taken. Typing on a focused field starts editing. `Enter` writes, `Escape` gives up. A text left as it was writes nothing, so looking at `1.23456` with two digits no longer makes it `1.23`.
  - **Losing the keyboard (`pipeline.rs`):**
    - `G-136`: `WidgetPaintProvider::on_focus_lost` (default: nothing). `NumberInput` writes there what was typed: a click elsewhere or `Tab` no longer loses it. It is called before the widget under the pointer gets its press. When the widget is disabled, or it lost the focus outside of an event (hidden, or unmounted), `ctx.disabled` is set and nothing it writes is used.
    - What it writes and emits comes with the outcome of the event; after `UiSession::set_focus` and `open_context_menu` it is applied at once. Hosts of the engine itself find it in `commit_pending_writes` after `set_focus_by_author` and in `take_cancel_outcome`.
  - `G-129`: after a frame that failed, `screen_rect` and the pointer go by the last good one, which is what the screen still shows.
  - `G-130`: a widget hidden while it is dragged gets `pointercancel` with the next pointer event and no more moves.
  - `G-126`: `TextArea` reports the IME rect at its caret, behind the text being composed.
  - `G-132`: containers take a colour string in `border=`, as widgets do.
  - `G-133`: a `Button` whose bound icon comes later is laid out again.
  - `G-134`: `UiSession::open_overlays(surface)` names the popups, menus, dropdowns and menu bars that are open.
- **Known limits:** `TextArea` with wrapped rows moves up and down by lines of the text (`G-127`); a selection dragged past the edge scrolls only while the pointer moves (`G-128`).
- **Verification Results:**
  - `.\scripts\check-deps.ps1` (0 forbidden), `cargo fmt --all` clean, `cargo clippy --workspace --all-targets --offline -- -D warnings` and `cargo clippy -p axiom-ui --no-default-features --offline -- -D warnings` (0 warnings), `D:\Axiom_UI_Samples` clippy (0 warnings) and tests (5/5).
  - `cargo test --workspace --offline`: **247/247** (new: `m13_engine_gaps_2` 12; against the sources before this batch the first 11 were run and all fail), live `standalone_app --smoke 3` (PASS). GPU pictures of number fields at rest and while edited looked at.
