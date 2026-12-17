<p align="center">
  <img src="assets/axiom-ui-logo.jpg" alt="Axiom UI Framework Logo" width="760">
</p>

# Axiom UI Framework

**AI-first, Token-efficient, Retained-Mode, GPU-accelerated General-Purpose UI Framework in Rust (`wgpu 24` / `winit 0.30` / `cosmic-text 0.19`).**

Axiom UI unifies three first-class product targets on **one single Typed IR, Unified Retained Runtime, and GPU Renderer** — with zero dependency on any game engine or `egui`:

1. **Standalone Desktop & Studio Tools** (Qt / WPF / Unity Editor / Blender density): Ergonomic `axiom-ui::App` SDK, 34 built-in interactive standard widgets (`Button`, `Checkbox`, `Toggle`, `RadioButton`, `Slider`, `Input`, `TextArea`, `ComboBox`, `ListBox`, `ScrollView`, `TreeView`, `TableView` 100k+ virtualized, `PropertyGrid`, `MenuBar`, `ContextMenu`, `Tabs`/`Dock`, `Splitter`, `Dialog`/`Modal`, `ColorPicker`, `FilePicker` via `rfd`, `Chart`, `Donut`), on-demand redraw (`ControlFlow::Wait` when idle), `cosmic-text` HarfBuzz/BiDi/CJK/Emoji shaping, OS clipboard (`arboard`), and AccessKit semantics.
2. **Industrial HMI & Modern Declarative Dashboards** (SCADA / CSS / QML / Slint semantics): Indentation-based AUL authoring, Flex/Grid/Block/Stack/Anchor layout, reactive typed bindings (`@path`, `<-> path`), high-frequency telemetry ticks, reusable data-viz widgets, and 100–200% DPI scaling.
3. **AAA Game & Graphic UI** (UI Toolkit / UMG / RmlUi freedom): Embeddable `UiSession` (`LoadOp::Load` over external `wgpu 24` scenes), decoupled `Control` semantics vs swappable `Skin` visuals (Classic / Studio / Modern / Arcane / Graphic), non-rectangular `hit_polygon` cutouts, circular/polygon masks, group opacity layers, blend modes, `naga`-validated WGSL materials, custom `layout=radial`/`path`, 9-slice, animations, and External Surface / `RenderTexture` compositing.

## Quickstart (`axiom-ui` SDK)

```toml
[dependencies]
axiom-ui = { git = "https://github.com/gino07172002/Axiom_UI" }
```

```rust
use axiom_ui::App;

fn main() -> anyhow::Result<()> {
    App::new()
        .title("Settings")
        .size(640, 480)
        .load_aul(r#"
use Studio
Window #root "Settings":
  Column pad=16 gap=10 fill:
    Text "Application Settings" font=18 weight=700
    Input #name placeholder="Station name" <-> settings.name
    Toggle #mon "Enable monitoring" <-> settings.enabled
    Slider #interval min=1 max=60 step=1 <-> settings.interval
    Button #save "Save" bg=$accent color=#ffffff -> save
"#)
        .state("settings.name", "Axiom Station")
        .state("settings.enabled", true)
        .state("settings.interval", 15.0)
        .command("save", |ctx| {
            let name = ctx.get_str("settings.name").unwrap_or("");
            ctx.set("status", format!("Saved {name}"));
        })
        .run() // Or .into_session() for embedded wgpu, or .into_headless() for CI tests!
}
```

See [docs/QUICKSTART.md](docs/QUICKSTART.md) for Standalone (`App`), Embedded (`UiSession`), Headless (`HeadlessApp`), and Custom Widget (`WidgetPaintProvider`) guides.

## Architecture Overview

```text
AUL (.aul) / Typed Rust API / Atomic Patch
                    │
                    ▼
   AuthorDocument ─► Compiler ─► Canonical Typed IR
                    │
        UnifiedUiEngine (Single Retained Runtime)
   ├── Incremental Dirty Cache (Idle Cache Hit / Paint-Only Skip Layout)
   ├── Keyed InstanceTree + ReactiveGraph + AnimationEngine + GestureArbiter
   ├── Standard Widget Suite (34 Controls) + Custom WidgetPaintProvider Extensions
   ├── SkinDef Evaluation + Layer/Mask/Filter/Transform/Clip/Overlay Z-Order
   └── Live CoreAccessibleNode Tree -> accesskit::TreeUpdate
                    │
        Backend-Neutral Display List IR
                    │
      ┌─────────────┴──────────────┐
      ▼                            ▼
CPU Reference Renderer     Native wgpu 24 GPU Renderer
(sRGB & Linear Oracles)    (cosmic-text + swash + naga WGSL + winit 0.30)
```

### Workspace Crates

| Crate | Responsibility | Forbidden Dependencies |
|---|---|---|
| **`axiom-ui`** | **Top-level Unified SDK facade**: `App` (Standalone desktop), `UiSession` (Embedded `wgpu 24`), `HeadlessApp` (CI / GPU readback), auto-registered standard widgets & layouts, ergonomic state/command/tick/file-drop API | `egui`, game crates |
| `axiom-ui-core` | Canonical Typed IR, Property/Widget/Layout/Material Registry, `UnifiedUiEngine` (incremental dirty cache, skins, gestures, focus/keyboard/wheel/IME, overlay pass, accessibility snapshot), Keyed Reconciler, Cascade, Reactive DAG, Animation Engine, Expression/Behavior VM, Layout Protocol, 2D Affine Hit Testing, Virtualization, Display List IR | `wgpu`, `winit`, `egui`, `axiom-runtime`, game crates |
| `axiom-ui-authoring` | AUL Lexer/Parser (source spans), Component/Style/`with` Expansion, Deterministic Canonical AUL Formatter, Atomic Property & Structural Patch Store (`set`/`insert`/`move`/`remove`/Undo/Redo), Scope-Separated Persistence, Bounded AI Inspect / `why` / Diff / Replay API | `wgpu`, `winit`, `egui`, game crates |
| `axiom-ui-render` | Display List Validator & Lowering, CPU Reference Renderer, Native `wgpu 24` GPU Renderer (shapes, AA, clips, offscreen layers, alpha masks, blend modes, gradients, 9-slice, shadows, `naga`-validated WGSL materials, `cosmic-text 0.19` + `harfrust` + `swash` + `unicode-bidi` shaping/rasterization, ExternalSurface, PNG readback) | `winit`, `egui`, game crates |
| `axiom-ui-platform` | `winit 0.30` On-Demand Redraw (`ControlFlow::Wait`/`Poll`), Multi-Window, Right/Middle Mouse, 2D Wheel, Full Keyboard/Shortcuts, OS Cursor Icons, Drag-and-Drop Files, Surface Error Recovery, Live `FrameMetrics` (FPS/DPI), `arboard` Clipboard, `rfd 0.18` Native File Dialogs, `accesskit` Bridge | `egui`, game crates |
| `axiom-ui-widgets` | 34 Production Standard Interactive Widgets (`standard_widgets.rs`), Docking Workspace Serializer, Virtualized Views, Custom Layouts (`RadialLayout`, `PathLayout`), & 5 Declarative Skins | `egui`, game crates |
| `axiom-ui-axiom-adapter` | Axiom Game Engine (`ui.document` v1/v2) Lowering Adapter, `RuntimeCommand` Bus, `observe.ui_layout` Projection, Coexistence & `egui` Fallback Contract (preserves `egui` until human visual parity approval) | Hard deps on `axiom-runtime`, `fps`, `rts`, `action`, `combat` |

## Build & Verification (Windows PowerShell)

```powershell
# Load workspace toolchain & D:-drive Cargo cache
. .\scripts\env.ps1

# Verify ARCH-01 dependency boundary (all 7 crates, 0 forbidden)
.\scripts\check-deps.ps1

# Format, strict clippy & full 47-test conformance suite
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Run the flagship AUL-driven standalone desktop Studio Editor
cargo run -p axiom-ui --example standalone_app
```

## M8.3 AUL-Driven Showcases (Zero Hand-Assembled DisplayLists)

Every screen below is authored purely in 30–49 lines of `.aul` using standard built-in widgets, live measured `@system.fps` / `@system.dpi`, and real hardware `wgpu 24` rendering (`crates/axiom-ui/examples/aul/`):

| Showcase | AUL Source | Rendered GPU Output |
|---|---|---|
| **Studio Editor (38-line AUL · Live FPS/DPI · ViewportHole)** | [studio_editor.aul](crates/axiom-ui/examples/aul/studio_editor.aul) | ![M8 Studio Editor](docs/evidence/m8/m8_aul_studio_editor.png) |
| **100k Virtual File Explorer (30-line AUL · Modal · FilePicker)** | [file_explorer.aul](crates/axiom-ui/examples/aul/file_explorer.aul) | ![M8 File Explorer](docs/evidence/m8/m8_aul_file_explorer.png) |
| **Responsive Analytics Dashboard (44-line AUL · Live Chart & Donut)** | [responsive_dashboard.aul](crates/axiom-ui/examples/aul/responsive_dashboard.aul) | ![M8 Dashboard](docs/evidence/m8/m8_aul_responsive_dashboard.png) |
| **AAA Game UI (49-line AUL · WGSL Shader · 3D Surface · Slanted Polygon · Radial)** | [aaa_game_ui.aul](crates/axiom-ui/examples/aul/aaa_game_ui.aul) | ![M8 AAA Game UI](docs/evidence/m8/m8_aul_aaa_game_ui.png) |

## M8.4 Five External Self-Sufficiency Verification Apps (`D:\Axiom_UI_Samples`)

Built in a completely separate Cargo workspace depending **only** on `axiom-ui` (0 game-engine deps, 0 `egui` deps, 0 edits to `axiom-ui-core`, full interactive end-to-end tests passing; full breakdown in [docs/M8-SELF-SUFFICIENCY-REPORT.md](docs/M8-SELF-SUFFICIENCY-REPORT.md)):

| Independent App | AUL Size | Rendered Hardware `wgpu 24` Output |
|---|---|---|
| **1. File Explorer** (TreeView, 2k+ TableView, CJK IME Rename, ContextMenu, FilePicker) | 33 lines (`1,985 B`) | ![External File Explorer](docs/evidence/m8_samples/01_file_explorer.png) |
| **2. Code & Text Editor** (Multi-line TextArea, Ctrl+Z/Y/C/V/S, CJK + Emoji 🚀 `cosmic-text`) | 28 lines (`1,571 B`) | ![External Text Editor](docs/evidence/m8_samples/02_text_editor.png) |
| **3. Industrial Robotics SCADA HMI** (60Hz telemetry, Charts/Donut, 6-axis PropertyGrid, E-STOP) | 56 lines (`3,382 B`) | ![External HMI Monitor](docs/evidence/m8_samples/03_hmi_monitor.png) |
| **4. Visual Node Graph Editor** (Standard chrome + 1 custom `NodeCanvas` `WidgetPaintProvider`: pan/zoom/drag/wires) | 30 lines (`1,704 B`) | ![External Node Editor](docs/evidence/m8_samples/04_node_editor.png) |
| **5. AAA Game Character Menu** (Custom WGSL `astral_aura`, 3D turntable, circular mask, slanted polygon hit, radial wheel) | 49 lines (`3,052 B`) | ![External Game Character Menu](docs/evidence/m8_samples/05_game_character_menu.png) |

## Earlier Milestone Visual Evidence (M3–M7)

| Milestone & Slice | Rendered Output |
|---|---|
| **M3 · Render Primitives & 5 Skins (`REND-02..07`)** | ![M3 Render Fixtures](docs/evidence/m3/m3_render_fixtures_gpu.png) |
| **M5 · 5-Theme Visual Gallery (`VIS-01`)** | ![M5 Visual Gallery](docs/evidence/m5/m5_visual_gallery_gpu.png) |
| **M6 · Unseen Extensions (`CurveEditor` + `RadialColorPicker`, `INT-02`)** | ![M6 Unseen Extensions](docs/evidence/m6/m6_unseen_extensions_gpu.png) |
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

- **Quickstart & SDK Guide**: [docs/QUICKSTART.md](docs/QUICKSTART.md)
- **M8 Self-Sufficiency Report (5 External Apps)**: [docs/M8-SELF-SUFFICIENCY-REPORT.md](docs/M8-SELF-SUFFICIENCY-REPORT.md)
- **Specification**: [docs/research/axiom-ui/SPECIFICATION.md](docs/research/axiom-ui/SPECIFICATION.md)
- **Conformance Matrix**: [docs/research/axiom-ui/CONFORMANCE.csv](docs/research/axiom-ui/CONFORMANCE.csv) (**40 / 48 `Native-pass`**, **8 / 48 `Partial-native`**)
- **M0 Repository Audit & Integration Plan**: [docs/M0-AUDIT.md](docs/M0-AUDIT.md)
- **Axiom Engine Migration & `egui` Coexistence Guide**: [docs/MIGRATION-GUIDE.md](docs/MIGRATION-GUIDE.md)
- **Architecture Decision Records**: [docs/adr/](docs/adr/)
- **Engineering Worklog**: [WORKLOG.md](WORKLOG.md)
- **License**: [LICENSE](LICENSE) (MIT)
