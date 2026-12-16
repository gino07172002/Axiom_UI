<p align="center">
  <img src="assets/axiom-ui-logo.jpg" alt="Axiom UI Framework Logo" width="760">
</p>

# Axiom UI Framework

**AI-first, Token-efficient, Retained-Mode, GPU-accelerated General-Purpose UI Framework in Rust (`wgpu 24` / `winit 0.30`).**

Axiom UI unifies three first-class product targets on **one single Typed IR and Retained Runtime** — without splitting into incompatible desktop, web, or game runtimes, and without hardcoding demos or game rules into UI Core:

1. **Professional Desktop & Studio Tools** (Qt / WPF / Unity Editor / Blender density): Dock/Tab/Split workspaces, MenuBar/ContextMenu, TreeView, PropertyGrid, IME/Clipboard/Shortcuts, AccessKit semantics, 100k+ virtualization.
2. **Modern Declarative Web / Dashboard UI** (CSS / QML / Slint semantics): Indentation-based AUL authoring, Flex/Grid/Block/Stack/Anchor layout, reactive typed bindings, reusable components & styles, responsive widths & 100–200% DPI scaling.
3. **AAA Game & Graphic UI** (UI Toolkit / UMG / RmlUi freedom): Decoupled `Control` semantics vs swappable `Skin` visuals (Classic / Studio / Modern / Arcane / Graphic), non-rectangular polygon/circle hit shapes, masks, group opacity layers, blend modes, custom WGSL materials (`naga`-validated), 9-slice, animations, and External Surface / `RenderTexture` compositing.

## Architecture Overview

```text
AUL / Visual Editor / ACL / Typed Rust API
                   │
                   ▼
  Authoring Document ─► Compiler ─► Canonical Typed IR
         │                                  │
  Revision / Patch / Undo              Reconciler (Keyed InstanceId)
         │                                  │
  Host Model ◄─► Typed Command/Binding ◄─► Control + Visual Instances
                                            │
       Event / Gesture / Focus / Layout / Animation / Dirty Graph
                                            │
                 Resolved Tree ─► Backend-Neutral Display List IR
                                            │
                      ┌─────────────────────┴──────────────────────┐
                      ▼                                            ▼
          CPU Reference Renderer                        Native wgpu 24 GPU Renderer
       (sRGB & Linear Golden Oracles)               (Offscreen PNG + winit 0.30 Surface)
```

### Workspace Crates

| Crate | Responsibility | Forbidden Dependencies |
|---|---|---|
| `axiom-ui-core` | Canonical Typed IR, Property/Widget/Layout/Material Registry, Keyed Identity & Reconciler, Property Cascade & Provenance, Reactive Binding DAG, Animation Overlay, Event/Gesture/Focus/Modal, Expression & Behavior VM, Skin/Control Contract, Layout Protocol, 2D Affine Hit Testing, Virtualization, Dirty Graph, Display List IR & Validator | `wgpu`, `winit`, `egui`, `axiom-runtime`, game crates |
| `axiom-ui-authoring` | AUL Lexer/Parser (source spans), Component/Style/`with` Expansion, Deterministic Canonical AUL Formatter, Atomic Property & Structural Patch Store (`set`/`insert`/`move`/`remove`/Undo/Redo), Scope-Separated Persistence, Bounded AI Inspect / `why` / Diff / Replay API | `wgpu`, `winit`, `egui`, game crates |
| `axiom-ui-render` | Display List Validator & Lowering, CPU Reference Renderer (exact sRGB & linear-premultiplied profiles), Native `wgpu 24` GPU Renderer (shapes, AA, clips, offscreen layers, alpha masks, blend modes, gradients, 9-slice, shadows, `naga`-validated WGSL materials, `ab_glyph`/`ttf-parser` glyph atlas, ExternalSurface, PNG readback) | `winit`, `egui`, game crates |
| `axiom-ui-platform` | `winit 0.30` Window/Surface/DPI/IME/Cursor Adapter, `arboard` Clipboard, `accesskit` Accessibility Tree Bridge, Multi-Window Surface Manager, Typed Gamepad/Keyboard Navigation | `egui`, game crates |
| `axiom-ui-widgets` | Built-in Composable Catalog (Studio/Desktop/Web/Game controls, Docking Workspace Serializer, TreeView, PropertyGrid, Grapheme-aware Text Input, Menus/Modals, VirtualList, NodeGraph, Timeline, Chart) & 5 Declarative Skins | `egui`, game crates |
| `axiom-ui-axiom-adapter` | Axiom Game Engine (`ui.document` v1/v2) Lowering Adapter, `RuntimeCommand` Bus, `observe.ui_layout` Projection, Coexistence & `egui` Fallback Contract (preserves `egui` until human visual parity approval) | Hard deps on `axiom-runtime`, `fps`, `rts`, `action`, `combat` |

## Build & Verification (Windows PowerShell)

```powershell
# Load workspace toolchain & D:-drive Cargo cache
. .\scripts\env.ps1

# Verify ARCH-01 dependency boundary
.\scripts\check-deps.ps1

# Build, format check, clippy & full conformance test suite
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Visual Evidence (Hardware `wgpu 24` GPU Renders)

All screenshots below were rendered directly by `axiom-ui-render`'s native `wgpu 24` backend (`NVIDIA GeForce MX150` Vulkan) from the single unified Display List IR:

| Milestone & Slice | Rendered Output |
|---|---|
| **M3 · Render Primitives & 5 Skins (`REND-02..07`)** | ![M3 Render Fixtures](docs/evidence/m3/m3_render_fixtures_gpu.png) |
| **M4 · Studio Editor & 100k Virtual File Explorer (`DESK-01..02`, `VIRT-01`)** | ![M4 Studio Editor](docs/evidence/m4/m4_studio_editor_gpu.png) |
| **M5 · 5-Theme Visual Gallery (`VIS-01`)** | ![M5 Visual Gallery](docs/evidence/m5/m5_visual_gallery_gpu.png) |
| **M5 · Responsive Dashboard 320 / 768 / 1440 (`VIS-02`)** | ![M5 Dashboard Responsive](docs/evidence/m5/m5_dashboard_responsive_gpu.png) |
| **M5 · AAA Game UI — 3D RenderTexture, WGSL Material, Mask & Radial Wheel (`VIS-03`, `REND-08..09`)** | ![M5 AAA Game UI](docs/evidence/m5/m5_aaa_game_ui_gpu.png) |
| **M6 · Unseen Extensions (`CurveEditor` + `RadialColorPicker`, zero core IR changes, `INT-02`)** | ![M6 Unseen Extensions](docs/evidence/m6/m6_unseen_extensions_gpu.png) |
| **M7 · Lowered Axiom Game Engine `axiom-town` v2 `ui.document` HUD (`INT-01`)** | ![M7 Axiom ui.document](docs/evidence/m7/m7_axiom_uidoc_gpu.png) |

## Measured Release Performance & Local Patch Scaling (M6)

Measured in `release` profile (`rustc 1.99.1`, `NVIDIA GeForce MX150` Vulkan, 600 frames per scenario, process peak working set `269.62 MiB`; raw JSON in [perf_release_report.json](docs/evidence/m6/perf_release_report.json) & [token_report.json](docs/evidence/m6/token_report.json)):

| Benchmark Scenario | Median | p95 | p99 | Key Counters |
|---|---:|---:|---:|---|
| Studio Editor `1920×1080` GPU encode+submit (CPU) | `2.544 ms` | `4.469 ms` | `5.699 ms` | `46` draw calls, `2,716` tris, `0 B` offscreen |
| Studio Editor `1920×1080` CPU + `device.poll(Wait)` | `3.405 ms` | `5.540 ms` | `8.066 ms` | Includes full GPU queue drain per frame |
| `10,000` mounted nodes @ 120 Hz incremental update | `0.003 ms` | `0.003 ms` | `0.012 ms` | `O(|dirty|)` traversal, `0` unrelated sibling relayouts (`PERF-01`) |
| `1,000` concurrent animations (sustained active 600f) | `0.023 ms` | `0.030 ms` | `0.041 ms` | `1,000 / 1,000` active at frame 600 (retargeted every 30f) |
| `100,000`-row virtual list scroll | `0.007 ms` | `0.008 ms` | `0.017 ms` | `26` max retained `mounted_rows` (`VIRT-01`) |
| Applied local patch scaling (`byte_heuristic_proxy_v1`) | — | — | — | Real `DocumentStore::apply_patch_aul` stays `38–41 B` (`13` proxy units, `O(1)`) from `10` to `10,000` nodes (NOT a BPE model tokenizer) |

> **Transparency note:** GPU hardware render-pass timestamp query readback (`PERF-02`), pinned BPE tokenizer + live LLM agent trials (`AI-02`), live OS desktop IME/screen-reader QA (`DESK-02`/`DESK-03`), human visual rubric sign-off (`VIS-01`), live 3D engine pass (`VIS-03`), and `D:\rust_learn` feature-flag wire-up (`INT-01`) are explicitly tracked as `Partial-native` gates rather than extrapolated.

## Documentation & Conformance

- **Specification**: [docs/research/axiom-ui/SPECIFICATION.md](docs/research/axiom-ui/SPECIFICATION.md)
- **Conformance Matrix**: [docs/research/axiom-ui/CONFORMANCE.csv](docs/research/axiom-ui/CONFORMANCE.csv) (**40 / 48 `Native-pass`**, **8 / 48 `Partial-native`** — 33 / 38 P0 `Native-pass`, 5 / 38 P0 `Partial-native`: `DESK-02`, `VIS-01`, `AI-02`, `INT-01`, `INT-02`; 7 / 10 P1 `Native-pass`, 3 / 10 P1 `Partial-native`: `DESK-03`, `VIS-03`, `PERF-02`)
- **M0 Repository Audit & Integration Plan**: [docs/M0-AUDIT.md](docs/M0-AUDIT.md)
- **Axiom Engine Migration & `egui` Coexistence Guide**: [docs/MIGRATION-GUIDE.md](docs/MIGRATION-GUIDE.md)
- **Architecture Decision Records**: [docs/adr/](docs/adr/)
- **Engineering Worklog**: [WORKLOG.md](WORKLOG.md)
- **Visual & Benchmark Evidence**: [docs/evidence/](docs/evidence/)

## Status

Milestones **M0–M7** and post-M7 adversarial Codex (`gpt-6.2-sol`, `high`) review hardening are implemented and verified on real hardware `wgpu 24`. Eight conformance gates (`DESK-02`, `DESK-03`, `VIS-01`, `VIS-03`, `PERF-02`, `AI-02`, `INT-01`, `INT-02`) remain explicitly `Partial-native` pending OS/hardware/LLM/human sign-off and engine integration. Existing `egui` backend in `D:\rust_learn` remains untouched behind `UiBackendMode::EguiLegacy` until engine wire-up and human visual parity acceptance are completed (`INT-01`, `ADR-0014`).
