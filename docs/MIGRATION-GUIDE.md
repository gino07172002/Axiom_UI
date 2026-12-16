# Axiom Game Engine Migration & `egui` Coexistence Guide (`INT-01`)

This guide defines the phased, reversible migration path for adopting **Axiom UI Framework** inside Axiom Game Engine (`D:\rust_learn`) while keeping the existing `egui` backend intact until every compatibility, interaction, and human visual parity gate is signed off (`ADR-0014`).

## 1. Crate Boundary (`ARCH-01`)

- `axiom-ui-core`, `axiom-ui-authoring`, `axiom-ui-render`, `axiom-ui-platform`, and `axiom-ui-widgets` have **zero** dependencies on `axiom-core`, `axiom-runtime`, `egui`, or any gameplay crate.
- All Axiom-specific adapters live strictly inside **`axiom-ui-axiom-adapter`**:
  - `uidoc.rs`: Exact serde mirror of `ui.document` v1 & v2 (`theme`, `frames`, `panels`, `classes`, `templates`/`uses`, `pages`, `effects`, `fade`, `RuntimeCommand`).
  - `lowering.rs`: Lowers `ui.document` into canonical `AuthorDocument` (stable IDs for AI inspection/patching), validated native `DisplayList`, and headless `observe.ui_layout` (`LayoutObservation` with window-pixel rects and bounded `ui_overlap`/`ui_offscreen` diagnostics).
  - `coexistence.rs`: Feature-flag selection (`UiBackendMode`), deterministic `RuntimeCommandBus`, and Axiom Editor `layout.rs` Spec v1 dock bridge.

## 2. Feature Flag & Coexistence Stages

`UiBackendMode` defaults to `EguiLegacy` so existing Axiom builds experience zero behavior change until explicitly opted in:

| Stage | `UiBackendMode` | `ui.document` HUD | Editor Chrome | Plugin `RuntimeSystem::draw_ui` | Rollback |
|---|---|---|---|---|---|
| **Stage 0 (Default)** | `EguiLegacy` | `egui` | `egui` + `egui_dock` | `egui` | Default |
| **Stage 1 (Hybrid HUD)** | `AxiomHybrid { ui_document_native: true, editor_chrome_egui: true, legacy_draw_ui_egui: true }` | `AxiomWgpuRenderer` (`LoadOp::Load` over 3D) | `egui` + `egui_dock` | `egui` | 1 flag toggle back to `EguiLegacy` |
| **Stage 2 (Hybrid Editor)** | `AxiomHybrid { ui_document_native: true, editor_chrome_egui: false, legacy_draw_ui_egui: true }` | `AxiomWgpuRenderer` | Axiom UI `DockController` (Spec v1 JSON) + `ViewportHole` | `egui` overlay for unmigrated plugins | 1 flag toggle |
| **Stage 3 (Full Native)** | `AxiomFull` | `AxiomWgpuRenderer` | Axiom UI `DockController` | Native plugin UI | Only unlocked after `human_visual_parity_approved = true` and zero legacy `draw_ui` plugins |

### Render Pass Coexistence (`wgpu 24`)
Both Axiom Game Engine and `axiom-ui-render` share `wgpu 24` and `winit 0.30`:
1. Render 3D scene pass into swapchain (`LoadOp::Clear`).
2. Render Axiom UI `DisplayList` over the swapchain (`LoadOp::Load`), respecting `ViewportHole` rects for Editor `Scene`, `Game`, and Inspector Camera Preview panes.
3. In `AxiomHybrid`, run `egui_wgpu::Renderer` pass (`LoadOp::Load`) strictly for unmigrated Editor chrome or plugin `draw_ui` callbacks.
4. Input dispatch routes pointer/keyboard events to the topmost non-hole Axiom UI hit target first; unhandled events fall through to `egui` (if active) and then to 3D viewport/gameplay input.

## 3. Compatibility Contracts Verified in `m7_conformance.rs`

1. **`ui.document` v1 & v2 Parity:** Parses, expands (`{PARAM}`/`{i}`, `count`, `MAX_EXPANDED_WIDGETS = 96`), validates (`MAX_PANEL_DEPTH = 4`, `MAX_PAGES = 8`, `MAX_FRAMES = 32`, `MAX_UI_EFFECTS = 64`), and lowers real Axiom content packs (`adv`, `animation`, `animator-lab`, `axiom-town`, `character-lab`, `duet-lab`, `rts`, `rts-bench`, `street`, `style-lab`).
2. **Typed `RuntimeCommand` Parity:** `RuntimeCommandBus` validates entire `Batch` commands before mutating any state (`Locale`, `Open`, `Close`, `Slide`, `Setting`, `Call`, `Choose`, `Emit`) and preserves checkpointable `open_pages`, `locale`, and `slider_values`.
3. **`observe.ui_layout` Parity:** Emits window-pixel `[x, y, w, h]` rects for regions/panels/widgets plus up to 32 `ui_overlap` / `ui_offscreen` diagnostics.
4. **Editor Preferences Spec v1 Parity:** `round_trip_editor_dock_spec_v1` preserves all 21 Axiom Editor built-in dock tabs (`hierarchy`, `scene`, `game`, `inspector`, `ui_editor`, `profiler`, `vfx`, etc.) without breaking saved user preferences.

## 4. Human Visual Sign-Off Checklist (Required Before Removing `egui` in `D:\rust_learn`)

`select_backend` programmatically blocks `UiBackendMode::AxiomFull` until `human_visual_parity_approved == true`. Before removing `egui` from `D:\rust_learn`:
- [ ] Run `scripts/m0-smoke-test.ps1`, `m1-smoke-test.ps1`, `m15-smoke-test.ps1`, `m2-smoke-test.ps1`, `combat-smoke-test.ps1`, and `effects-smoke-test.ps1` in `D:\rust_learn` with `AxiomHybrid` enabled.
- [ ] Visually inspect side-by-side screenshots (`egui` vs `AxiomNative`) across `adv`, `axiom-town`, `duet-lab`, `rts`, and Editor views at 100% and 200% DPI.
- [ ] Migrate remaining plugin `RuntimeSystem::draw_ui` hooks (e.g., debug overlays) onto declarative `DisplayList` / `ui.document` bindings.
- [ ] Obtain explicit user sign-off to flip `human_visual_parity_approved = true` and deprecate `egui`.
