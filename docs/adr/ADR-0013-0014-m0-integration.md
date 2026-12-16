# ADR-0013 & ADR-0014: M0 Engineering Decisions (Workspace, Color Profiles, Layout & Integration)

**Status:** Accepted  
**Date:** 2026-12-16  
**Context:** M0 Repository Audit of `D:\rust_learn` @ `d372853aad08feda04102d93aa57bdba8b1fcf35`

---

## ADR-0013: Exact Dependency Alignment with Axiom Engine & Zero-Drift Rendering Stack

### Decision
1. Pin `wgpu = "24"`, `naga = "24"`, `winit = "0.30"`, `glam = "0.29"`, `bytemuck = "1"`, `ab_glyph = "0.2"`, `ttf-parser = "0.25"`, `png = "0.17"`, `arboard = "3.7"`, `accesskit = "0.17"`, `unicode-segmentation = "1"` across `Axiom_UI`.
2. Define pluggable Rust traits in `axiom-ui-core` for `LayoutAlgorithm` (`measure` / `arrange`) and `TextMeasurer` / `FontProvider`, shipping deterministic native Flex, Grid, Block, Stack, Absolute/Anchor, Dock, and Domain-mapping engines inside `axiom-ui-core` without forcing an external `taffy` or `cosmic-text` dependency while remaining trivially swappable if an adapter elects to wrap them.
3. Explicitly parameterize `ColorProfile` (`SrgbCompatibility` vs `LinearPremultiplied`) on both CPU Reference and `wgpu` GPU renderers rather than silently blending sRGB values in linear space or vice versa.

### Rationale
- `D:\rust_learn\Cargo.lock` locks `wgpu 24.0.5` and `winit 0.30.13`; upgrading `wgpu` inside the UI crate would break single-device sharing with `axiom-runtime::Renderer`.
- Every chosen crate is already verified in the local D:-drive Cargo cache, eliminating version conflicts and C:-drive cache bloat (C: has <1.5 GB free).
- Explicit `ColorProfile` fulfills `SPECIFICATION.md` §9.2: sRGB compatibility fixtures from v0.5 (`[255,127,127]` groupAlpha, `[128,128,128]` multiply) and production linear-light golden fixtures (`~[255,188,188]` sRGB-encoded) each pass against their own mathematical oracle without conflating color spaces.

### Consequences
- Both CPU Reference and `wgpu 24` GPU renderers run identically in headless CI (`offscreen texture` readback) and windowed desktop runs (`winit 0.30` swapchain).
- Custom layout algorithms (`RadialLayout`, `TimelineLayout`, `GraphLayout`, unseen extensions) plug into the exact same `LayoutRegistry` without altering the AUL grammar or core IR.

---

## ADR-0014: Dual-Pass `egui` Coexistence, Transparent-Hole Viewports & `ui.document` Lowering Seam

### Decision
1. `AxiomUiRenderer` accepts `(&wgpu::Device, &wgpu::Queue, wgpu::TextureFormat)` and renders onto an existing `wgpu::TextureView` with `LoadOp::Load` (or `Clear` when standalone), supporting an explicit `UiViewport { origin_px, size_px, logical_size, scale_factor, scissor_px }`.
2. Transparent-hole viewports (Scene, Game, docked Inspector Camera Preview) are modeled as first-class `ViewportHole` regions in `DisplayList` / layout output so the UI pass never overwrites 3D swapchain passes, while floating popups/menus/tooltips composite cleanly above them.
3. `axiom-ui-axiom-adapter` models Axiom's `ui.document` v1/v2 JSON wire format and lowers it losslessly to Axiom UI's Canonical Typed IR + `RuntimeCommand` bus + `observe.ui_layout` diagnostics, while keeping `egui` intact behind a backend feature flag in `axiom-game-engine` until M7 acceptance.

### Rationale
- `axiom-runtime/src/render.rs` composites 3D views directly on the swapchain (`MAX_CAMERAS = 8`) followed by `Section::GameUi` and `Section::Ui`, and 6 native gameplay systems still implement `RuntimeSystem::draw_ui(&egui::Context)`.
- Sequential `LoadOp::Load` compositing enables incremental per-panel and per-system migration without breaking any existing `ui.document` pack, scenario, checkpoint, or `editor/parity.rs` test.
