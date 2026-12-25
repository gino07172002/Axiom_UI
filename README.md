<p align="center">
  <img src="assets/axiom-ui-logo.jpg" alt="Axiom UI Framework Logo" width="760">
</p>

<p align="center">
  <strong>English</strong> | <a href="README.zh-TW.md">繁體中文 (Traditional Chinese)</a> | <a href="docs/AI_DESIGN_GUIDE.md">AI Design &amp; Token-Efficiency Guide</a> | <a href="docs/QUICKSTART.md">Quickstart</a>
</p>

# Axiom UI Framework

**AI-first, Token-efficient, Retained-Mode, GPU-accelerated General-Purpose UI Framework in Rust (`wgpu 24` / `winit 0.30` / `cosmic-text 0.19`).**

Axiom UI unifies three first-class product targets on **one single Typed IR, Unified Retained Runtime, and GPU Renderer** — with zero dependency on any game engine or `egui`:

1. **Standalone Desktop & Studio Tools** (Qt / WPF / Unity Editor / Blender density): Ergonomic `axiom-ui::App` SDK, 34 built-in standard widget kinds (`Button`, `Checkbox`, `Toggle`, `RadioButton`, `Slider`, `Input`, `TextArea`, `ComboBox`, `ListBox`, `ScrollView`, `TreeView`, `TableView`, `PropertyGrid`, `MenuBar`, `ContextMenu`, `Tabs`/`Dock`, `Splitter`, `Dialog`/`Modal`, `ColorPicker`, `FilePicker` via `rfd`, `Chart`, `Donut`), on-demand redraw (`ControlFlow::Wait` when idle), `cosmic-text` HarfBuzz/BiDi/CJK/Emoji shaping, OS clipboard (`arboard`), and AccessKit semantic snapshots.
2. **Industrial HMI & Modern Declarative Dashboards** (SCADA / CSS / QML / Slint semantics): Indentation-based **AUL (Axiom UI Language)** authoring, Flex/Grid/Block/Stack/Anchor layout, reactive typed bindings (`@path`, `<-> path`), high-frequency telemetry ticks, reusable data-viz widgets, and 100–200% DPI scaling.
3. **AAA Game & Graphic UI** (UI Toolkit / UMG / RmlUi freedom): Embeddable `UiSession` (`LoadOp::Load` over external `wgpu 24` scenes), decoupled `Control` semantics vs swappable `Skin` visuals (`Classic` / `Studio` / `Modern` / `Arcane` / `Graphic`), non-rectangular `hit_polygon` cutouts, circular/polygon masks, group opacity layers, blend modes, `naga`-validated WGSL materials, custom `layout=radial`/`path`, 9-slice, animations, and External Surface / `RenderTexture` compositing.

---

## Quickstart (`axiom-ui` SDK)

```toml
[dependencies]
# Full desktop SDK (Standalone winit + Embedded wgpu + Headless)
axiom-ui = { git = "https://github.com/gino07172002/Axiom_UI", tag = "v0.11.0-m11c" }

# Lightweight embedded / headless mode (zero winit / rfd / arboard dependencies!)
# axiom-ui = { git = "https://github.com/gino07172002/Axiom_UI", tag = "v0.11.0-m11c", default-features = false }
```

> **Embedded `wgpu 24`, Editor Chrome, Full Floating Dock & Engine-Migration Parity (`v0.11.0-m11c`)**:
> - **Engine & Embedded Rendering (`M10a`)**: `UiSession` provides `prepare(...)` (`2.04 ms` release frame 0), `encode_to_view(...)` into host `&mut wgpu::CommandEncoder` + `&wgpu::TextureView` + timestamp writes with persistent GPU buffers and retained `DisplayList` batch caching (`0.11 ms` release cached avg), non-dispatching `hit_test(surface_id, x, y)`, HDR `Rgba16Float` targets, cross-device recovery, shared `App::fonts(Arc<FontSystem>)`, chrome-free `Overlay` root, `WrapRow`, `pointer_events=none`, and `:focus-visible`.
> - **Interactive Editor Widgets & Runtime (`M10b`)**: Structured `TableView` cells (colors/badges/icons/links/buttons/multi-select/`stick_to_bottom`) with incremental list APIs (`push_list_item`/`extend_list`/`splice_list`) and zero-clone list borrowing (`0.959 ms` release avg on 4,000-row Console append+resolve), runtime `for` arg interpolation, `TreeView` (stable IDs, expand/collapse, icons, multi-select, inline `F2`/double-click rename, drag reparent/reorder), framework Drag & Drop + `ViewportHole` drops, interactive `Dock`/`DockView` (`DockController` JSON save/load, live splitters, tab drag-to-dock), nested `MenuBar`/`ContextMenu`, `FloatingWindow`, 2D `ScrollView`, anchored `Popup`, texture icons on `Button`/`Tabs`, and `G-50`..`G-54` adapter/renderer follow-ups.
> - **Editor Polish, Arbitrary Meshes & Input (`M10c`)**: Universal plain/rich/disabled `tooltip` (`disabled_tooltip`, `tooltip_delay_ms`), drag-and-type `NumberInput` (`speed`/`step`/`unit`/`prefix`/`mixed` `"—"`/single commit), `Collapsible` sections & `Grid striped=true`, `TextArea` per-span WGSL/Rust/custom syntax colors + wavy diagnostic underlines + `word_wrap=false` horizontal scrolling, RGBA/HSV `ColorPicker` popup, indeterminate `Checkbox`, `Spinner`, `Link`, `Text truncate=true`, arbitrary indexed `DisplayCmd::DrawMesh` (GPU + CPU-ref parity), `UiKeyEvent::physical_key` + `capture_modifiers=true`, `needs_repaint()`, and `G-55` non-modal open-page `z`-order interleaving.
> - **Engine Live-Integration & Robustness (`M10d`–`M10e`)**: Weighted text measurement + caching (`G-58`/`G-61`), unified `Text` layout/paint padding (`G-64`), measured intrinsic `Button`/`Badge`/`Link`/`Checkbox` widths (`G-65`), solid/labeled `Progress` (`G-66`), exact `i64` conditions (`G-56`), pure-opacity `Layer` direct compositing (`G-63`), tiny-viewport scrollbar crash guards (`G-62`/`G-68`), single-line ADV session-bar measurement (`G-67`), `on press: emit` command permission auto-wiring & explicit `CommandPermissions` builders (`G-70`), and zero-clone `resolve_frame_ref` in `encode_to_view`/`render_to_texture` (`G-69`).
> - **Dock Floating Windows, Embedded IME, Keyboard/Scrollable Menus & Shaping Cache (`M11`–`M11c`)**: Full `Dock` floating windows (`DockWorkspace::windows` render/move/resize/tear-off/re-dock + z-ordered `CompositeChildLayer` compositing, `G-82`), per-tab `DockPaneMeta` (title, icon, per-tab `closable`) & clickable/scrollable `…` overflow popup (`G-83`), unconditional embedded `UiSession::{ime_preedit, ime_commit, ime_cursor_area}` (`G-85`), consecutive bound `Input` sync without re-layout (`G-86`), keyboard-navigable & scrollable `MenuBar`/`ContextMenu` with `disabled_tooltip` (`G-77`/`G-78`/`G-88`), `screen_rect`/`visible_rect`/`scroll_into_view` (`G-76`), bound `Slider` external sync + `decimals`/`show_value` (`G-74`/`G-75`), `Button` `text_align` + right icon (`G-73`/`G-81`), `seguisym.ttf` symbol fallback (`G-72`), `Image` widget + normalized `[0..1]` UV & texel-aspect `fit="contain"/"cover"` (`G-79`/`G-80`), `NineSlice`/`GlyphItem` re-exports (`G-71`), cached `FontSystem::shape_text_styled_cached` (`G-87`), auto-wrapping & cross-session `TooltipOverlay` (`G-100`/`G-84`), actual-container & pixel-mode `Splitter` (`G-101`), virtualized `TileGrid`/`GridView` with cross-session `DropExternal` drag-out (`G-102`), and 15-round Codex adversarial hardening (zero-clone indexed hit-testing, unified focus/overlay restoration, typed patch preservation, and 35 new regression suites).
> - **Text Editing, GPU Antialiasing & Layout Fixes (`M12`)**: Mouse text selection in `Input`/`TextArea` (`G-95`/`G-122`), `Input` text scrolling with the caret (`G-96`), `TextArea` caret following, draggable scroll bars and bounded wheel (`G-122`), `reset_edit_state` for a field that edits something else (`G-92`), antialiased geometry, lines and arcs on the GPU (`G-120`), wrapped text measured with the width its column really gets (`G-91`), parts without room are not an error (`G-94`), only the button that took a capture ends it (`G-89`), wheel turns reach the list under a leaf in an `Overlay` (`G-93`), tooltips return after a click (`G-121`), and `Grid cols=N` makes N columns.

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

> **Contributing or Extending Axiom UI (Mandatory for AI Agents)**: Before adding widgets, properties, layouts, or AUL syntax, read [docs/AI_DESIGN_GUIDE.md](docs/AI_DESIGN_GUIDE.md) ([繁體中文版](docs/AI_DESIGN_GUIDE.zh-TW.md)) for the **7-level AI Token-Efficiency Hierarchy** ("Semantic Compression, not Character Compression"), strict `ARCH-01` boundaries, zero-breaking-change extension rules, and the pre-flight verification checklist.

---

## AUL (Axiom UI Language) — Current UI Format

Axiom UI uses **AUL (`.aul`)**, a strict two-space indentation declarative UI language that compiles directly into a strongly typed Canonical IR (`AuthorDocument` -> `CompiledTemplate`) with exact `SourceSpan` error diagnostics and lossless canonical formatting.

### 1. Document Structure & Lexical Rules

- **Header**: Every AUL document begins with `use <Theme>` (`Classic`, `Studio`, `Modern`, `Arcane`, `Graphic`, or a custom registered theme) and contains **exactly one root UI node** (e.g., `Window` or `Panel`).
- **Indentation**: Strictly **2 spaces per level** (tabs are rejected with `indentation_error`). Any line with nested children, inline properties, states, or handlers ends with `:`.
- **Comments**: Line or trailing `// ...` comments (`#` is reserved for stable node IDs `#id`, never comments).
- **Compact leaf lists (`with`)**: `with <Prefix>:` expands each indented child line into `<Prefix> <child>` before tree building (eliminating boilerplate on repetitive rows).

### 2. Node Line Grammar

```aul
<Kind> [#stable_id] [.style_class...] ["positional" | @read.path] [prop=value...] [flags...] [<-> two_way.path] [-> action_name][:]
```

- **Stable ID (`#id`)**: Author-defined identifier used by reactive patching (`patch`), AI inspection (`AiInspector`), headless testing (`click_id`), and keyed reconciliation. Anonymous leaf controls with a unique `<-> path` automatically receive deterministic `bind:<path>` identity (and compile-time duplicate checks reject ambiguous anonymous bindings).
- **Style Classes (`.name`) & Built-In Theme Semantic Styles (`M9`)**: Apply reusable `style` rules in deterministic cascade order. Every built-in theme (`Studio`, `Graphic`, `Arcane`, `Classic`, `Modern`) ships standard semantic classes: `.Primary`, `.Danger`, `.Secondary`, `.Subtle`, `.SidePanel`, `.BottomPanel`, `.CardPanel`, `.CardCompact`, `.Heading`, `.Subheading`, `.Muted`, `.Viewport`, `.ToolRow`, `.VDivider`, `.HDivider` (document-defined `style Name:` rules override built-ins).
- **Schema-Driven Positional Arguments (`M9`)**: `"Literal"` or `@state.path` maps automatically via `Catalog::positional_prop` (`text` on `Text`/`Button`/`StatusBar`, `options` on `MenuBar`/`ComboBox`/`ListBox`/`ContextMenu`, `tabs` on `Tabs`, `placeholder` on `Input`, `columns` on `TableView`, `rows` on `TreeView`/`PropertyGrid`).
- **Data Scopes, Bindings & Commands (`M9`)**:
  - `scope=editor` on any container prefixes descendant relative bindings (`@play_label` → `editor.play_label`, `<-> show_grid` → `editor.show_grid`) at compile time into canonical IR. Use leading `/` (`@/system.fps`) to reference absolute root paths or `scope=/` to reset scope.
  - `@path` — Read-only reactive binding (e.g. `rows=@console_rows`, `value=@stat_atk`, `Text @/system.fps`).
  - `<-> path` — Two-way typed binding between a control (`Input`, `TextArea`, `Slider`, `Toggle`, `Checkbox`, `ComboBox`, `Tabs`, `TreeView`, `TableView`, `ColorPicker`, `FilePicker`, etc.) and host state.
  - `-> action` or `-> action(arg)` — Typed host command dispatched on activation.
  - Built-in live window metrics in `App::run`: `@system.fps`, `@system.dpi`, `@system.frame_ms`.
- **Theme Tokens, Expressions & Compound Shorthands**:
  - `$token` — Semantic theme token validated against the `Catalog` (`$bg`, `$surface`, `$text`, `$muted`, `$border`, `$accent`, `$danger`, `$success`, `$warning`, `$radius.md`, `$space.md`, ...).
  - `=expr` — Bounded pure expression (no `eval`, max AST depth 64, finite numeric checks).
  - Gradients: `bg=linear(135, #1e293b 0%, #0f172a 100%)`.
  - Compound shorthands normalized into canonical IR: `offset=10,-10` (`x`/`y` `Length::Px`), `range=0.2..3.0` (`min`/`max` finite `f64`).
- **Short Property Aliases & Flags**:
  - Aliases normalize automatically into canonical IR: `w` (`width`), `h` (`height`), `min_w`/`max_w`/`min_h`/`max_h`, `pad` (`padding`), `bg`/`fill` (`background`), `fg` (`color`), `stroke` (`border`), `sw` (`stroke_width`), `rot` (`rotation`), `z` (`z_index`), `row` (`row_height`).
  - Boolean layout/behavior flags: `fill`, `center`, `wrap`, `virtual`, `pan`, `zoom`, `modal`, `hidden`, `disabled`, `pause`, `escape`, `hit`, `focus`.

### 3. States, Transitions, Control Flow & Reusable Definitions

```aul
use Studio

// Reusable style with inline interaction states and animated transitions
style PrimaryBtn:
  bg=$accent color=#ffffff radius=6 pad=8
  hover bg=$accentHover
  pressed bg=$accentActive
  disabled opacity=0.45
  transition bg 140ms ease-out

// Typed reusable component with parameter defaults
component MetricCard(title:string, val:string, accent:color=$accent):
  Card bg=$surface border=$border radius=8 pad=12 gap=6 fill:
    Text @title font=12 color=$muted
    Text @val font=22 weight=700 color=@accent

// Declarative bounded behavior (safe state writes + command emission)
behavior PressCounter:
  on pointerdown:
    request_capture
  on pointerup:
    release_capture
    emit increment

// Root UI tree with conditional rendering, keyed loops, and custom game effects
Window #root "Axiom Dashboard":
  Column bg=$bg pad=14 gap=10 fill:
    Row gap=10 h=96:
      MetricCard title="Throughput" val=@kpi.rps
      MetricCard title="Latency" val=@kpi.p95 accent=#3ec480
    if @alerts.has_active:
      Panel #alert_banner bg=#3b1820 border=$danger radius=6 pad=8:
        Text @alerts.headline color=#ffb4bd
    Column #list gap=4:
      for item in @services key=item.id:
        Text @item.name font=13
    Row gap=12 align=center:
      Button #deploy .PrimaryBtn "Deploy" w=120 h=34 -> deploy_now
      Button #equip "EQUIP" w=160 h=38 hit_polygon="0.10,0 1,0 0.90,1 0,1" -> equip
```

Additional supported top-level and inline constructs:
- `repeat i 6:` — Fixed-count keyed repetition.
- `with Button w=64 h=30:` — Shorthand prefix expansion for uniform sibling rows.
- `skin <name> <json>` — Declarative `SkinDef` swapping a control's visuals without changing its semantics or keyboard role.
- Game/graphics attributes: `viewport_hole=true`, `external_surface=<id>`, `material="<wgsl_id>"`, `mask_shape=circle|rounded|polygon`, `hit_polygon="x0,y0 ..."`, `layout=radial|path`, `anchor=top-left|center|bottom-right|...`.

### 4. Transactional Atomic Patch Format (AI Local Editing)

Instead of rewriting an entire UI file, AI agents and tooling submit revision-checked atomic patches (`DocumentStore::apply_patch_aul`):

```aul
patch document rev=3:
  #inspector w+=40
  set #deploy text="Deploy v2" w=150 bg=#2563eb
  set #alert_banner border=unset
  move #deploy parent=#footer index=0
  remove #legacy_hint
```

- Supports both absolute assignments (`w=150`) and relative numeric deltas (`w+=40`, `w-=15`, `PatchOp::AdjustProp`, **13 `o200k` tokens** for a single-line relative patch!).
- Supported scopes: `document`, `style`, `component`, `override`, plus structural `PatchOp::InsertNode` via typed JSON/Rust transactions.
- Stale `rev=N`, unknown `#id`, type mismatch, non-negative length violation, or duplicate ID atomically rolls back the entire transaction; `undo()` / `redo()` preserve monotonic revisions.

### 5. Built-In Standard Widget & Layout Catalog

| Category | Built-In AUL Node Kinds |
|---|---|
| **Layout & Containers** | `Window`, `Column`, `Row`, `Grid`, `Stack`, `Overlay`, `Box`, `Panel`, `Card`, `ScrollView` (`Scroll`), `Splitter` |
| **Actions & Selection** | `Button`, `Checkbox`, `Toggle`, `RadioButton`, `ComboBox`, `ListBox`, `ColorPicker`, `FilePicker` |
| **Text & Feedback** | `Text`, `Input`, `TextArea`, `Slider`, `Progress`, `Badge`, `Divider` |
| **Desktop & Data Views** | `MenuBar`, `Menu`, `ContextMenu`, `Toolbar`, `StatusBar`, `Tabs` (`TabGroup`/`Dock`), `Dialog` (`Modal`/`Popup`), `TreeView`, `TableView` (`Table`/`TreeTable`), `PropertyGrid` |
| **Data Visualization** | `Chart`, `Donut` |
| **Custom Extensions** | Any domain widget registered via `App::register_widget("NodeCanvas", ...)` (`WidgetPaintProvider`) or `LayoutRegistry` — zero grammar edits |

---

## Verified Real BPE Token Efficiency (`o200k_base` & `cl100k_base`)

Unlike earlier heuristic proxy counts, all numbers below are **exact pinned OpenAI BPE token counts** computed with **`tiktoken-rs 0.12.1`** (`o200k_base` for GPT-4o / o-series / modern models and `cl100k_base` for GPT-4 / Claude-class baseline) by compiling every AUL document and applying real `DocumentStore` patches.

Reproduce locally:

```powershell
. .\scripts\env.ps1
cargo run -p axiom-ui --example verify_tokens
```

Raw machine-readable report: [docs/evidence/m8/bpe_token_report.json](docs/evidence/m8/bpe_token_report.json) · Source: [verify_tokens.rs](crates/axiom-ui/examples/verify_tokens.rs).

### 1. Cross-Format Apples-to-Apples Comparison (M9 Semantic Compression AUL vs Equivalents)

| UI Scenario | **AUL M9** (`o200k` / `cl100k`) | **Slint** (`o200k` / `cl100k`) | **Rust `egui`** (`o200k` / `cl100k`) | **HTML + CSS** (`o200k` / `cl100k`) | **Canonical IR JSON** (`o200k` / `cl100k`) |
|---|---:|---:|---:|---:|---:|
| **Settings Dialog** (Window, Input, Toggle, Slider, ComboBox, 2 Buttons, StatusBar) | **121** / 116 *(12 lines, 431 B; -14.8% vs M8.5)* | 308 / 302 *(AUL **-60.7%**)* | 346 / 344 *(AUL **-65.0%**)* | 399 / 398 *(AUL **-69.7%**)* | 833 / 824 *(AUL **-85.5%**)* |
| **SCADA HMI Panel** (Toolbar, Tabs, Toggle, E-STOP, Sliders, PropertyGrid, Chart, Donut, Alarm Table) | **290** / 286 *(21 lines, 940 B; -21.6% vs M8.5)* | 602 / 599 *(AUL **-51.8%**)* | 753 / 753 *(AUL **-61.5%**)* | 969 / 971 *(AUL **-70.1%**)* | 2,035 / 2,017 *(AUL **-85.7%**)* |

### 2. All 9 Real Production `.aul` Apps (M9 Semantic Compression vs M8.5 & Canonical IR JSON)

| Real Application UI (`.aul`) | Lines | UTF-8 Bytes | **M9 AUL (`o200k` / `cl100k`)** | vs M8.5 Baseline | Canonical IR JSON (`o200k`) | AUL Savings vs IR JSON |
|---|---:|---:|---:|---:|---:|---:|
| M8.3 `studio_editor.aul` | 44 | 1,950 B | **573** / 560 | **-26.7%** *(782 → 573)* | 3,977 | **-85.6%** |
| M8.3 `file_explorer.aul` | 32 | 1,597 B | **466** / 454 | **-19.5%** *(579 → 466)* | 2,921 | **-84.0%** |
| M8.3 `responsive_dashboard.aul` | 48 | 2,430 B | **745** / 739 | **-14.6%** *(872 → 745)* | 4,745 | **-84.3%** |
| M8.3 `aaa_game_ui.aul` | 62 | 3,359 B | **1,042** / 1,038 | **-18.6%** *(1,280 → 1,042)* | 7,256 | **-85.6%** |
| M8.4 `external/file-explorer` | 34 | 1,734 B | **504** / 492 | **-15.6%** *(597 → 504)* | 3,139 | **-83.9%** |
| M8.4 `external/text-editor` | 33 | 1,482 B | **424** / 417 | **-23.7%** *(556 → 424)* | 2,932 | **-85.5%** |
| M8.4 `external/hmi-monitor` | 58 | 2,947 B | **884** / 883 | **-21.4%** *(1,124 → 884)* | 6,290 | **-85.9%** |
| M8.4 `external/node-editor` | 31 | 1,356 B | **383** / 374 | **-22.5%** *(494 → 383)* | 2,646 | **-85.5%** |
| M8.4 `external/game-character-menu` | 62 | 3,538 B | **1,118** / 1,120 | **-17.8%** *(1,360 → 1,118)* | 7,351 | **-84.8%** |

> **Semantic Compression, not Character Compression (`M9`)**: Replacing readable keywords with 1–2 char abbreviations (`Button`→`B`, `Window`→`W`, `border`→`bd`) saved only **-1.9%** `o200k` tokens on `studio_editor.aul` while destroying readability (`Button` vs `B`, `width=80` vs `w=80`, `#ffffff` vs `#fff` all have **0 token difference**!). By contrast, M9's human-readable semantic compression (`scope=`, built-in Theme classes, schema positional args, `offset=`, `range=`, `with`) cut total tokens across all 9 real production UIs from **7,644 → 6,139 `o200k` tokens (-19.7%, up to -26.7% on Studio Editor)** with **100% identical visuals and behavior**.

### 3. O(1) Local Atomic Patch & Bounded AI Agent Round-Trip Scaling

| Tree Size (Nodes) | **Applied AUL Patch (`o200k` / `cl100k`)** | Full AUL Rewrite (`o200k`) | Full IR JSON (`o200k`) | Patch Savings vs Full AUL |
|---:|---:|---:|---:|---:|
| `10` nodes | **15** / 15 *(38 B)* | 147 | 867 | **-89.80%** |
| `100` nodes | **15** / 15 *(39 B)* | 1,407 | 8,466 | **-98.93%** |
| `1,000` nodes | **15** / 15 *(40 B)* | 14,007 | 84,969 | **-99.89%** |
| `10,000` nodes | **16** / 16 *(41 B)* | 158,007 | 876,969 | **-99.99%** |

- **Relative Numeric Patch (`M9`)**: `patch rev=0:\n  #n500 w+=40` requires just **13 `o200k` tokens (27 B)** vs **14,007** for full 1,000-node AUL (**-99.91%**).
- **1,000-Node AI Agent Read + Edit Round-Trip**: Using `AiInspector::tree(depth=2, limit=16)` + `inspect("n500")` + atomic `patch` totals **629 `o200k` tokens** vs **28,014 `o200k` tokens** to read and rewrite the full 1,000-node AUL file (**-97.75%**).
- **Honesty boundary (`AI-02`)**: Static BPE token counts above are exact and reproducible, while multi-model live LLM API **first-pass success (`pass@1`) and retry-cost** experiments remain explicitly tracked as `Partial-native` under `AI-02`.

---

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
| `axiom-ui-core` | Canonical Typed IR, Property/Widget/Layout/Material Registry, `UnifiedUiEngine`, Keyed Reconciler, Cascade, Reactive DAG, Animation Engine, Expression/Behavior VM, Layout Protocol, 2D Affine Hit Testing, Virtualization, Display List IR | `wgpu`, `winit`, `egui`, `axiom-runtime`, game crates |
| `axiom-ui-authoring` | AUL Lexer/Parser (source spans), Component/Style/`with` Expansion, Deterministic Canonical AUL Formatter, Atomic Property & Structural Patch Store (`set`/`insert`/`move`/`remove`/Undo/Redo), Scope-Separated Persistence, Bounded AI Inspect / `why` / Diff / Replay API | `wgpu`, `winit`, `egui`, game crates |
| `axiom-ui-render` | Display List Validator & Lowering, CPU Reference Renderer, Native `wgpu 24` GPU Renderer (`cosmic-text 0.19` + `harfrust` + `swash` + `unicode-bidi` shaping/rasterization, offscreen layers, alpha masks, blend modes, gradients, 9-slice, shadows, `naga`-validated WGSL materials, ExternalSurface, PNG readback) | `winit`, `egui`, game crates |
| `axiom-ui-platform` | `winit 0.30` On-Demand Redraw (`ControlFlow::Wait`/`Poll`), Multi-Window, Right/Middle Mouse, 2D Wheel, Full Keyboard/Shortcuts, OS Cursor Icons, Drag-and-Drop Files, Surface Error Recovery, Live `FrameMetrics` (FPS/DPI), `arboard` Clipboard, `rfd 0.18` Native File Dialogs, `accesskit` Bridge | `egui`, game crates |
| `axiom-ui-widgets` | 34 Standard Interactive Widget Registrations (`standard_widgets.rs`), Docking Workspace Serializer, Virtualized Views, Custom Layouts (`RadialLayout`, `PathLayout`), & 5 Declarative Skins | `egui`, game crates |
| `axiom-ui-axiom-adapter` | Axiom Game Engine (`ui.document` v1/v2) Lowering Adapter, `RuntimeCommand` Bus, `observe.ui_layout` Projection, Coexistence & `egui` Fallback Contract (preserves `egui` until human visual parity approval) | Hard deps on `axiom-runtime`, `fps`, `rts`, `action`, `combat` |

---

## Build & Verification (Windows PowerShell)

```powershell
# Load workspace toolchain & D:-drive Cargo cache
. .\scripts\env.ps1

# Verify ARCH-01 dependency boundary (all 7 crates, 0 forbidden)
.\scripts\check-deps.ps1

# Strict clippy & full 50-test conformance suite (+ 5 external sample apps = 55 tests)
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Run real BPE token efficiency verification (tiktoken-rs)
cargo run -p axiom-ui --example verify_tokens

# Run the flagship AUL-driven standalone desktop Studio Editor
cargo run -p axiom-ui --example standalone_app
```

---

## M8.3 AUL-Driven Showcases (Zero Hand-Assembled DisplayLists)

Every screen below is authored purely in 32–61 lines of `.aul` using standard built-in widgets, reactive telemetry, and hardware `wgpu 24` rendering (`crates/axiom-ui/examples/aul/`):

| Showcase | AUL Source | Rendered GPU Output |
|---|---|---|
| **Studio Editor (44-line M9 AUL · 573 `o200k` tokens · Live 3D Backdrop via ViewportHole)** | [studio_editor.aul](crates/axiom-ui/examples/aul/studio_editor.aul) | ![M8 Studio Editor](docs/evidence/m8/m8_aul_studio_editor.png) |
| **100k Virtual File Explorer (32-line M9 AUL · 466 `o200k` tokens · Cached Sort · Modal)** | [file_explorer.aul](crates/axiom-ui/examples/aul/file_explorer.aul) | ![M8 File Explorer](docs/evidence/m8/m8_aul_file_explorer.png) |
| **Responsive Analytics Dashboard (48-line M9 AUL · 745 `o200k` tokens · Axes & SLA Line)** | [responsive_dashboard.aul](crates/axiom-ui/examples/aul/responsive_dashboard.aul) | ![M8 Dashboard](docs/evidence/m8/m8_aul_responsive_dashboard.png) |
| **AAA Game UI (62-line M9 AUL · 1,042 `o200k` tokens · Halberd Turntable · WGSL · Radial)** | [aaa_game_ui.aul](crates/axiom-ui/examples/aul/aaa_game_ui.aul) | ![M8 AAA Game UI](docs/evidence/m8/m8_aul_aaa_game_ui.png) |

## M8.4 / M8.5 / M9 Five External Self-Sufficiency Verification Apps (`D:\Axiom_UI_Samples`)

Built in a completely separate Cargo workspace depending **only** on `axiom-ui` (`398` packages, `0` game-engine deps, `0` `egui` deps, `0` clippy warnings, all 5 interactive + GPU tests passing; breakdown in [docs/M8-SELF-SUFFICIENCY-REPORT.md](docs/M8-SELF-SUFFICIENCY-REPORT.md)):

| Independent App | M9 AUL Size (`o200k` tokens) | Rendered Hardware `wgpu 24` Output |
|---|---|---|
| **1. File Explorer** (TreeView, real disk mount/mkdir/rename, 2k+ TableView, CJK Rename, ContextMenu, FilePicker) | 34 lines (`504` tokens) | ![External File Explorer](docs/evidence/m8_samples/01_file_explorer.png) |
| **2. Code & Text Editor** (Real disk persistence, per-canonical-path isolated Undo/Redo, Word Wrap, Syntax, Find highlights, CJK + Emoji 🚀) | 33 lines (`424` tokens) | ![External Text Editor](docs/evidence/m8_samples/02_text_editor.png) |
| **3. Industrial Robotics SCADA HMI** (Throttled 60 Hz cadence, 0-relayout telemetry ticks, enforced Interlock, Charts w/ limits, isolated E-STOP) | 58 lines (`884` tokens) | ![External HMI Monitor](docs/evidence/m8_samples/03_hmi_monitor.png) |
| **4. Visual Node Graph Editor** (Auto Fit Graph framing, direct port-to-port wire dragging, typed ports, read-only PropertyGrid + `NodeCanvas`) | 31 lines (`383` tokens) | ![External Node Editor](docs/evidence/m8_samples/04_node_editor.png) |
| **5. AAA Game Character Menu** (3D Celestial Grimoire & Astrolabe turntable, WGSL `astral_aura`, circular mask, slanted polygon hit, synced rune wheel) | 62 lines (`1,118` tokens) | ![External Game Character Menu](docs/evidence/m8_samples/05_game_character_menu.png) |

## Earlier Milestone Visual Evidence (M3–M7)

| Milestone & Slice | Rendered Output |
|---|---|
| **M3 · Render Primitives & 5 Skins (`REND-02..07`)** | ![M3 Render Fixtures](docs/evidence/m3/m3_render_fixtures_gpu.png) |
| **M5 · 5-Theme Visual Gallery (`VIS-01`)** | ![M5 Visual Gallery](docs/evidence/m5/m5_visual_gallery_gpu.png) |
| **M6 · Unseen Extensions (`CurveEditor` + `RadialColorPicker`, `INT-02`)** | ![M6 Unseen Extensions](docs/evidence/m6/m6_unseen_extensions_gpu.png) |
| **M7 · Lowered Axiom Game Engine `axiom-town` v2 `ui.document` HUD (`INT-01`)** | ![M7 Axiom ui.document](docs/evidence/m7/m7_axiom_uidoc_gpu.png) |

---

## M8.5 Codex Remediation, Re-Review & Remaining Release Gates

An adversarial static + 9-screenshot review by Codex (`gpt-6.2-sol`, `high`) was archived in [docs/CODEX-M8-REVIEW.md](docs/CODEX-M8-REVIEW.md), followed by full M8.5 remediation, an independent Codex re-review in [docs/CODEX-M8.5-REREVIEW.md](docs/CODEX-M8.5-REREVIEW.md), and immediate closure of every remaining P0/P1 seam caught in the re-review:

- **All 3 P0 Defects Closed & Regression-Tested:**
  1. **Cross-widget press/release activation (`FIXED`)**: `UnifiedUiEngine` tracks `(surface_id, pointer_id, button)` press chains; `Button` and generic `-> action` require `press_matched`, and focus loss cancels presses, captures, gestures, and IME preedit (`m8_sdk_conformance.rs`, `hmi-monitor`).
  2. **External Text Editor disk integrity & isolated Undo (`FIXED`)**: Real `std::fs::write`/`read_to_string` persistence (loading existing disk files on startup instead of clobbering), `doc_id` keyed by canonical file path so opening file B in the **same tab** or switching tabs isolates Undo/Redo completely, failed open preserves active save path (`OPEN ERR`), and disk write failure reports `SAVE ERR` without faking `SAVED`.
  3. **`FontSystem::cursor_x_for_byte()` deadlock (`FIXED`)**: Shapes prefix directly with the already-locked font engine (never re-locking `Mutex`); tested with control chars, CJK, Emoji, BiDi, and out-of-bounds offsets.
- **All 4 P1 SDK Seams Hardened:**
  - **Shaped text metrics**: `Input`/`TextArea` caret, pointer hit-testing, IME candidate rect (`ime_cursor_area_measured`), `TabGroup` widths, and single-line tail-truncated `FilePicker` all share real `cosmic-text` (`TextMeasurer`) metrics.
  - **Zero-clone reactive/event pipeline & cached 100k sorting**: `ReactiveGraph::revision()` skips unchanged `evaluate_all()`, paint-only frames (scrolling, fixed-box 60 Hz HMI readouts) skip property re-resolution and layout, event dispatch uses O(1) `std::mem::take` (zero 100k-row clones), `TableView` caches sorted index permutations + proportional `col_widths` + right-aligned numerics + severity pill badges, and `PropertyGrid` supports both `readonly=true` and inline bool/text editing.
  - **Multi-window & native `accesskit_winit 0.23.1`**: Isolated per-surface `UnifiedUiEngine`s synchronized by `CommandCtx::set`, per-surface IME commits (`on_ime_commit_on_surface`), AccessKit nodes advertising real `Action::Focus`/`Click`/`SetValue` flags, and targeted `SetValue` focusing the requested control first.
  - **Non-silent contracts & throttled cadence**: `ContractDiagnostic`, `strict_contracts(true)`, non-silent `runtime_errors()` (unregistered commands, rejected reactive `request_write`, renderer failures), `on_tick_hz(hz, ...)` with `ControlFlow::WaitUntil` + accumulator cadence enforcement, and enforced HMI `Interlock`.
- **All 9 GPU Screenshots Visually Polished**: Global optical vertical text centering fixed (eliminated double baseline offset), live 3D scene shining through transparent `ViewportHole`, 512px Starfall Halberd & 3D Celestial Grimoire/Astrolabe turntables, real disk `mkdir`/`rename` in external `file-explorer`, honest `-0.4s` HMI chart x-axis, auto `Fit Graph` + direct port-to-port wire dragging in `node-editor`, and clean card/table spacing.
- **Honest Remaining Production Release Gates**: Live Windows/Linux/macOS desktop IME & assistive-technology manual QA (`DESK-02`/`DESK-03`), live multi-model LLM API `pass@1` trials (`AI-02`), GPU hardware timestamp query readback (`PERF-02`), human visual rubric sign-off (`VIS-01`), live 3D engine camera pass (`VIS-03`), and `D:\rust_learn` feature-flag wire-up (`INT-01`).

---

## Measured Release Performance (M6)

Measured in `release` profile (`rustc 1.99.1`, `NVIDIA GeForce MX150` Vulkan, 600 frames per scenario, process peak working set `269.62 MiB`; raw JSON in [perf_release_report.json](docs/evidence/m6/perf_release_report.json)):

| Benchmark Scenario | Median | p95 | p99 | Key Counters |
|---|---:|---:|---:|---|
| Studio Editor `1920×1080` GPU encode+submit (CPU) | `2.544 ms` | `4.469 ms` | `5.699 ms` | `46` draw calls, `2,716` tris, `0 B` offscreen |
| Studio Editor `1920×1080` CPU + `device.poll(Wait)` | `3.405 ms` | `5.540 ms` | `8.066 ms` | Includes full GPU queue drain per frame |
| `10,000` mounted nodes @ 120 Hz incremental update | `0.003 ms` | `0.003 ms` | `0.012 ms` | `O(\|dirty\|)` traversal, `0` unrelated sibling relayouts (`PERF-01`) |
| `1,000` concurrent animations (sustained active 600f) | `0.023 ms` | `0.030 ms` | `0.041 ms` | `1,000 / 1,000` active at frame 600 (retargeted every 30f) |
| `100,000`-row virtual list scroll | `0.007 ms` | `0.008 ms` | `0.017 ms` | `26` max retained `mounted_rows` (`VIRT-01`) |

> **Transparency note:** GPU hardware render-pass timestamp query readback (`PERF-02`), live multi-model LLM API pass@1 trials (`AI-02`), live OS desktop IME/screen-reader QA (`DESK-02`/`DESK-03`), human visual rubric sign-off (`VIS-01`), live 3D engine camera pass (`VIS-03`), and `D:\rust_learn` feature-flag wire-up (`INT-01`) are explicitly tracked as `Partial-native` gates rather than extrapolated.

---

## Documentation & Conformance

- **繁體中文版 README**: [README.zh-TW.md](README.zh-TW.md)
- **Quickstart & SDK Guide**: [docs/QUICKSTART.md](docs/QUICKSTART.md)
- **Post-M8 Codex Adversarial Review**: [docs/CODEX-M8-REVIEW.md](docs/CODEX-M8-REVIEW.md)
- **M8.5 Independent Codex Re-Review**: [docs/CODEX-M8.5-REREVIEW.md](docs/CODEX-M8.5-REREVIEW.md)
- **Real BPE Token Benchmark Evidence**: [docs/evidence/m8/bpe_token_report.json](docs/evidence/m8/bpe_token_report.json)
- **M8 Self-Sufficiency Report (5 External Apps)**: [docs/M8-SELF-SUFFICIENCY-REPORT.md](docs/M8-SELF-SUFFICIENCY-REPORT.md)
- **Specification**: [docs/research/axiom-ui/SPECIFICATION.md](docs/research/axiom-ui/SPECIFICATION.md)
- **Conformance Matrix**: [docs/research/axiom-ui/CONFORMANCE.csv](docs/research/axiom-ui/CONFORMANCE.csv) (**40 / 48 `Native-pass`**, **8 / 48 `Partial-native`**)
- **M0 Repository Audit & Integration Plan**: [docs/M0-AUDIT.md](docs/M0-AUDIT.md)
- **Axiom Engine Migration & `egui` Coexistence Guide**: [docs/MIGRATION-GUIDE.md](docs/MIGRATION-GUIDE.md)
- **Architecture Decision Records**: [docs/adr/](docs/adr/)
- **Engineering Worklog**: [WORKLOG.md](WORKLOG.md)
- **License**: [LICENSE](LICENSE) (MIT)
