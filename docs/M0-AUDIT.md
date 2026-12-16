# M0 Repository Audit & Formal Integration Plan

**Date:** 2026-12-16  
**Audited Axiom Engine Repository:** `D:\rust_learn` (`gino07172002/axiom-game-engine`)  
**Audited Git HEAD:** `d372853aad08feda04102d93aa57bdba8b1fcf35` (`Worklog: plugin SDK M5`; SDK tag `plugin-sdk-m5.1` at `93502d8`)  
**Target Axiom UI Repository:** `D:\Axiom_UI` (`https://github.com/gino07172002/Axiom_UI.git`)

---

## 1. Audited Dependency & Toolchain Baseline (`D:\rust_learn`)

| Component | Exact Version in `D:\rust_learn\Cargo.lock` | Integration Alignment in `D:\Axiom_UI` |
|---|---|---|
| Rust toolchain | `rustc 1.99.1` / `cargo 1.99.1` (GNU / MinGW64) | Shared via `scripts/env.ps1` (all caches on `D:`) |
| `wgpu` / `naga` | `wgpu 24.0.5` (`wgpu-hal 24.0.4`, `wgpu-types 24.0.0`), `naga 24.0.0` | **Exact match `wgpu 24` + `naga 24`** (zero GPU stack drift) |
| `winit` | `winit 0.30.13` (`ApplicationHandler`) | **Exact match `winit 0.30`** |
| `glam` / `bytemuck` / `pollster` | `glam 0.29.3`, `bytemuck 1.25.2`, `pollster 0.4.0` | **Exact match** |
| `egui` stack (retained fallback) | `egui 0.31.1`, `egui-wgpu 0.31.1`, `egui-winit 0.31.1`, `egui_dock =0.16.0` | **Never imported by `D:\Axiom_UI`**; preserved intact in `D:\rust_learn` until M7 acceptance |
| Fonts & Images | `ttf-parser 0.25.1`, `ab_glyph 0.2.32`, `png 0.17.16`, `image 0.25.10` | **Exact match** (`ttf-parser 0.25` + `ab_glyph 0.2` + `png 0.17`) |
| Platform / Accessibility | `arboard 3.7.0`, `accesskit 0.17.1` (cached; egui feature currently off) | Adopted directly in `axiom-ui-platform` |
| Layout / Text shaping | `taffy`, `cosmic-text`, `glyphon`, `vello`, `lyon` — **absent** | Implemented cleanly in `axiom-ui-core` + `axiom-ui-render` with pluggable `LayoutAlgorithm` & `TextShaper` traits (ADR-0013) |

---

## 2. Subsystem Audit Summary

### 2.1 Workspace Crate Graph & Boundary Coupling
- `D:\rust_learn` has 9 crates: `axiom-core`, `axiom-combat`, `axiom-fps`, `axiom-rts`, `axiom-action`, `axiom-animation`, `axiom-runtime`, `axiom` (`axiom-cli`), `axiom-player`.
- `axiom-core` is already completely free of `egui`, `wgpu`, and `winit`.
- All 58 `egui`-importing files live inside `axiom-runtime` (13 runtime, 43 `editor/*`, 2 `fps/*`).
- **Critical M0 rule (`ARCH-01`)**: Axiom UI lives in an independent workspace (`D:\Axiom_UI`) whose crates depend on **none** of `axiom-runtime`, `axiom-fps`, `axiom-rts`, `axiom-action`, `axiom-combat`, `editor`, or `egui`. Verified automatically by `scripts/check-deps.ps1`.

### 2.2 `ui.document`, Schema, Ops, ACL & Parity Contract
- `crates/axiom-core/src/gameplay.rs` defines `UiDocument` (`#[serde(deny_unknown_fields)]`), `Widget` (`Text`, `Button`, `Choices`, `Image`, `Progress`, `Slider`), `TextBinding`, `Region`, `TextStyle`, `Chrome`, `UiEffect`, `ScreenFade`, `RuntimeCommand`, and compile-time `CompiledGameplay`.
- `ui_theme.rs` & `ui_template.rs` define `UiTheme`, `UiFrame` (9-slice: `Stretch`/`Tile`/`Hidden`), `PanelStyle`, `UiPanel` (`Column`/`Row`/`Grid`/`Stack`, depth <= 4), `UiScale`, `UiFont` (open-license allowlist), `TextClass`/`ButtonClass`/`ProgressClass`, `UiPage` (`modal`/`pause`/`escape`), and compile-time `UiTemplate` + `UiUse` expansion (budget `MAX_EXPANDED_WIDGETS = 96`).
- `ops_ui.rs` (25 pure `fn(&World, ..) -> Result<Vec<Edit>>`) and `acl.rs` (`ui_command_edits`) enforce strict GUI/headless parity (`editor/parity.rs` + `docs/editor-parity.zh-TW.md`).
- **Identified Coupling to Decouple in Axiom UI**:
  1. `gameplay.rs:2202-2218` currently requires `behavior.program` + `behavior.execute` whenever `ui.document` exists. Axiom UI allows standalone UI documents without any narrative/behavior system while keeping full backward compatibility via `axiom-ui-axiom-adapter`.
  2. `local.rs` exposes `Target::Widget { id }` only; panels/pages/styles/templates require whole-resource JSON edits. Axiom UI provides first-class stable-ID targeting for nodes, styles, components, skins, and panels.
  3. `observe.ui_layout` is currently only computed inside live `egui::Context::run` (unavailable headless). Axiom UI computes deterministic layout headless and live identically.

### 2.3 `wgpu 24` Renderer & Swapchain Integration
- `crates/axiom-runtime/src/render.rs` owns `wgpu::Device`, `wgpu::Queue`, `wgpu::Surface` (`Bgra8UnormSrgb` / `Rgba8UnormSrgb`, `Backends::PRIMARY`, `TIMESTAMP_QUERY`).
- Pass order on swapchain `&view`: 3D World / Shadows / IBL / HDR / Bloom / Tonemap / PostFX / FXAA -> `Section::GameUi` (`game_egui`, Editor Game tab) -> `Section::Ui` (`self.egui`, Editor chrome or standalone Play) -> Screenshot readback (`COPY_SRC`).
- **Critical Architecture Fact**: Editor Scene, Game, and Inspector Camera Preview tabs do **not** render into separate offscreen textures; they paint 3D viewports directly into swapchain sub-rects and rely on the UI pass leaving transparent holes around them (`LoadOp::Load`).
- **Color Space Contract**: Rendering to an sRGB swapchain (`Bgra8UnormSrgb` / `Rgba8UnormSrgb`) performs hardware linear blending and linear->sRGB encode. `axiom-ui-render` explicitly supports **two documented color profiles** (per `SPECIFICATION.md` §9.2):
  - `ColorProfile::SrgbCompatibility`: reproduces v0.5 browser Canvas sRGB pixel fixtures within `<= 1` channel (`groupAlpha` = `[255,127,127,255]`, `multiply` = `[128,128,128,255]`).
  - `ColorProfile::LinearPremultiplied`: production linear-light compositing on sRGB GPU render targets (with separate mathematical golden fixtures, e.g. 50% red over white ≈ `[255,188,188,255]` after sRGB encode).

### 2.4 `winit 0.30` Input, DPI, IME & Gamepad Routing
- `app.rs` currently forwards all `WindowEvent`s to `egui_state.on_window_event` and reads `ctx.pixels_per_point()`, omitting explicit `WindowEvent::ScaleFactorChanged` and `WindowEvent::Ime` handling.
- `KeyboardInput` does not currently gate `self.keys` on `consumed`, and Play-in-Game-Tab drops `game_ctx`'s `platform_output` (cursor/IME/clipboard).
- `axiom-ui-platform` resolves all three issues:
  - Explicit `ScaleFactorChanged` + `Ime` (`Preedit` / `Commit` / `Enabled` / `Disabled`) + `window.set_ime_allowed` / `set_ime_cursor_area`.
  - Split consumption result `{ consumed_pointer, consumed_keyboard, hit_region }` so background overlays (like 3D nameplates) pass pointer drags through to the 3D camera while active text inputs suppress gameplay key bindings.
  - Typed `UiNavEvent` directly from XInput/gamepad instead of synthesizing `egui::Event::Key`.
  - Parameterized `UiViewport { origin_px, size_px, logical_size, scale_factor, scissor_px }` so one renderer drives full-window Play, scaled Editor Game tab, and UI Editor WYSIWYG canvas.

### 2.5 Plugin SDK & `egui` Coexistence Plan
- `RuntimeSystem::draw_ui(&self, ctx: &egui::Context, ...)` (`world.rs:728`) currently couples 6 native systems (`nameplate`, `fps`, `action`, `rhythm`, `rts`, `showcase`) to `egui`.
- Because `AxiomUiRenderer` depends only on `(&wgpu::Device, &wgpu::Queue, wgpu::TextureFormat)` and renders via `LoadOp::Load`, it composes cleanly **alongside** `egui_wgpu::Renderer` in `Renderer::render`:
  - **Phase 1 (M0–M6)**: Build, verify, benchmark, and visually validate Axiom UI standalone in `D:\Axiom_UI` across Desktop, Web/Dashboard, and AAA Game slices.
  - **Phase 2 (M7 Adapter)**: Lower `ui.document` (v1 regions + v2 panels/frames/pages/classes/templates/effects/fade/prompt/nameplates) into Axiom UI IR behind a runtime feature flag (`--ui-backend=axiom|egui`, defaulting to `egui` fallback until visual sign-off).
  - **Phase 3 (Incremental Editor Migration)**: Decouple `Editor` core state (`Rect`, `Shortcut`, `layout.rs` spec v1 — already egui-independent JSON!, `PreparedImage`/`PreparedFont` raw bytes) and migrate panels progressively while keeping all `editor/parity.rs` tests green.
  - **Phase 4 (Post-Approval)**: Remove `egui` only after every P0/migration gate and human visual review are explicitly approved.

---

## 3. Conformance ID Mapping (`CONFORMANCE.csv`)

All 48 requirement IDs in `docs/research/axiom-ui/CONFORMANCE.csv` are mapped to exact target crates and milestones:

| Milestone | Conformance IDs | Primary Crate(s) |
|---|---|---|
| **M0** | `ARCH-01` | Workspace + `scripts/check-deps.ps1` |
| **M1** | `GRAM-01`, `GRAM-02`, `IR-01`, `PATCH-01`, `PATCH-02`, `PATCH-03` | `axiom-ui-core`, `axiom-ui-authoring` |
| **M2** | `GRAM-03`, `LIFE-01`, `LIFE-02`, `PROP-01`, `PROP-02`, `BIND-01`, `EVENT-01`, `EVENT-02`, `SKIN-01`, `SKIN-02`, `SKIN-03`, `BEH-01`, `BEH-02` | `axiom-ui-core`, `axiom-ui-widgets` |
| **M3** | `HIT-01`, `LAY-01`, `REND-01`, `REND-02`, `REND-03`, `REND-04`, `REND-05`, `REND-06`, `REND-07` | `axiom-ui-core`, `axiom-ui-render`, `axiom-ui-platform` |
| **M4** | `EVENT-03`, `VIRT-01`, `VIRT-02`, `DESK-01`, `DESK-02`, `DESK-03` | `axiom-ui-core`, `axiom-ui-widgets`, `axiom-ui-platform` |
| **M5** | `LAY-02`, `REND-08`, `REND-09`, `ANIM-01`, `VIS-01`, `VIS-02`, `VIS-03` | `axiom-ui-core`, `axiom-ui-render`, `axiom-ui-widgets` |
| **M6** | `PERF-01`, `PERF-02`, `AI-01`, `AI-02`, `INT-02` | All crates + benchmark harness |
| **M7** | `INT-01` | `axiom-ui-axiom-adapter` |
