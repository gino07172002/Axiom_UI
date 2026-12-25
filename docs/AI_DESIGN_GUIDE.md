# Axiom UI Design & AI Token-Efficiency Guide

> **Audience**: AI agents and human contributors extending `Axiom_UI` (adding widgets, properties, layouts, renderer features, or AUL syntax) or building applications with it.
>
> **Purpose**: Keep every future change aligned with Axiom UI's core thesis — **AI-first, token-efficient, retained-mode, general-purpose UI** — so adding features never bloats token cost, breaks architectural boundaries, or regresses usability.

---

## 1. Core Design Philosophy: Semantic Compression, Not Character Compression

Optimize for **total AI development task tokens**, not raw character count:

$$T_{\text{total}} = T_{\text{schema}} + T_{\text{context}} + T_{\text{query}} + T_{\text{generation}} + T_{\text{repair}} + T_{\text{verification}}$$

- **Keep natural, single-token semantic names**: Standard BPE tokenizers encode `Button`, `Column`, `Row`, `TreeView`, `TileGrid`, `Splitter`, `Dock`, `width`, and `background` efficiently. **Never** compress keywords into cryptic 1-letter codes (`B`, `C`, `PG`), numeric dictionaries (`12(31,42)`), or Base64/binary AUL — any savings in generation tokens are immediately wiped out by higher schema, context, and repair costs.
- **Keep language and transport separate**:
  ```text
  Human / AI Agent
        ↕
  AUL (.aul)                — Semantic & token-optimized authoring + local patch format
        ↕
  Canonical Typed UI IR     — Strongly typed, normalized, validated, lossless round-trip
        ↕
  UnifiedUiEngine / GPU     — Retained runtime, zero-clone caching, wgpu 24 / CPU-ref
  ```
- **Compress repeated semantics, never meaning**: Eliminate duplicated binding prefixes, boilerplate dimensions, repetitive chrome colors, and full-file rewrites.

---

## 2. The 7-Level Token-Efficiency Hierarchy

Whenever you design a new widget, property, or authoring capability, prioritize levers from **L7 down to L1**:

| Level | Mechanism | Required Practice When Adding Features |
|---|---|---|
| **L7 (Highest ROI)** | **Local Query, Inspect & Patch** | Every interactive/authorable element must work with stable `#id` (or deterministic `bind:<path>`), `AiInspector`, and `patch` ops so agents edit 2 lines instead of rewriting 200-line files. |
| **L6** | **Data-Driven & Repetition Compression** | Prefer structured data bindings (`items=@assets`, `rows=@rows`, `menu_items=@menu`), `for`/`repeat`, and `with <Prefix>:` over hardcoding repetitive child nodes. |
| **L5** | **Reusable `component`, `style`, `behavior`, `skin`** | Put recurring domain layouts (e.g., inspector cards, tool rows, HUD meters) into components/styles/skins — **never** add app-specific or game-specific syntax to AUL core grammar. |
| **L4** | **Theme Defaults & Intrinsic Sizing** | Every widget must pull sensible defaults from `WidgetPalette::for_theme(ctx.theme)` and implement `preferred_size` / `preferred_size_measured`. Authors should be able to omit `w=`, `h=`, `bg=`, `color=`, `radius=`, and `pad=` in the common case. |
| **L3** | **Data Scopes & Concise Identity** | Support relative bindings inside `scope=<prefix>` (`@field`, `<-> field`) and root escapes (`@/system.fps`). Prefer concise IDs without redundant type prefixes (`#play`, not `#btn_play`) and let unique `<-> path` derive deterministic identity. |
| **L2** | **Schema-Driven Positional Args & Verified Shorthands** | Every new widget with a primary text/list/data prop **must** declare `positional_prop` in `Catalog` (e.g., `TileGrid @assets`, `Tabs "A|B"`, `ComboBox "X|Y"`). Normalize aliases (`w`, `h`, `bg`, `pad`) and compound shorthands (`offset=x,y`, `range=a..b`) into Canonical IR at compile time. |
| **L1 (Do Not Over-Optimize)** | **Micro-character shaving** | Never sacrifice readability, explicitness, or first-pass AI generation accuracy to shave 1–2 characters. |

### The 1-Line Ergonomics Litmus Test

Before shipping any new widget, write how an AI agent will declare it in AUL:

- **Good (low-token, self-describing, theme-defaulted):**
  ```aul
  TileGrid #assets @browser.items <-> browser.selected tile_w=92 tile_h=104 context_menu="asset_menu" -> open_asset
  ```
- **Bad (high-token, fragile, low-level):**
  - Requiring callers to manually emit `DisplayCmd::DrawGeometry` / `DrawGlyphRun`, hardcode pixel hit rectangles, repeat theme hex colors on every item, or pass 6 mandatory props just to render a working control.

---

## 3. Architectural Boundaries (Non-Negotiable Invariants)

1. **Zero Game-Engine or `egui` Coupling (`ARCH-01`)**
   - `axiom-ui-core`, `axiom-ui-authoring`, `axiom-ui-render`, `axiom-ui-platform`, `axiom-ui-widgets`, and `axiom-ui` must NEVER depend on any game engine or `egui`.
   - Always run `.\scripts\check-deps.ps1` and `cargo clippy -p axiom-ui --no-default-features -- -D warnings`.
   - Keep embedded/headless mode (`default-features = false`) 100% functional without `winit`, `rfd`, or `arboard` (including IME, tooltips, drag-and-drop, and `UiSession::encode_to_view`).

2. **One Unified Retained Pipeline — No "Demo Bypass"**
   - Every capability must work through `AUL -> Compiler -> Canonical IR -> UnifiedUiEngine -> WidgetPaintProvider / SkinDef -> DisplayList -> GPU/CPU Renderer`.
   - Do not add hand-assembled Rust `DisplayList` builders to fake framework capability. Ordinary UI belongs in AUL + standard widgets; only genuine domain canvases (curves, node graphs, custom charts) should emit custom `DisplayCmd`s via `WidgetPaintProvider`.

3. **Widget-Agnostic Core Extension Hooks**
   - `axiom-ui-core` and `axiom-ui-render` must provide **generic mechanisms**, not widget-specific hardcoding.
   - When a widget needs a new engine capability, add a **minimal, reusable trait method with a backwards-compatible default** on `WidgetPaintProvider` — e.g.:
     - `layout_children_override` (container slot layout & tab hiding)
     - `composite_child_layers_ctx` (z-ordered chrome + child compositing & hit-testing)
     - `on_props_sync` (reconciling widget-local state with external property updates)
     - `emit_display_cmds_with_textures` (accessing registered texture dimensions)
   - **Never break downstream struct literals** (`WidgetPaintCtx`, `DisplayCmd::DrawImage`, etc.) used by external crates or custom widgets (`D:\Axiom_UI_Samples`, embedded hosts). Prefer default trait methods or new opt-in APIs.

4. **Strict Single Source of Truth for Layout, Paint, Hit-Test & State**
   - **Scroll alignment**: Surface-space input (`pointer_event_ex`, `wheel_event`, `doubleclick`), `parent_rect`, and root-level overlays (`overlay_hit_shape`, `emit_overlay_cmds_ctx`) must all use `screen_rect` so controls inside scrolled `ScrollView`s align 1:1.
   - **Visibility alignment**: `visible_rect`, `hit_test_query`, `accessibility_tree`, `cycle_focus`, and overlay keyboard routing (`active_open_context_menu`) must all share the same visibility check (`is_node_effectively_hidden`, `hidden_override_nodes`, `visible=false`).
   - **Selection & binding authority**: Every stateful widget must maintain **one authoritative selection/state model** and track external prop changes separately from local edits (`on_props_sync`), so one-way bindings (`prop=@path`) retain local interactions without resurrecting stale state after an external `A -> B -> A` reset.
   - **Focus restoration**: Opening a transient overlay (`ContextMenu`/`Popup`) must distinguish "no prior focus (`Some(None)`)" from "had prior focus (`Some(Some(id))`)" and restore/clear focus cleanly on close.

5. **Retained Performance & Safety Invariants**
   - **Zero-clone idle frames**: Never break `resolve_frame_ref` cache hits or `needs_repaint()` dormancy (`ControlFlow::Wait` when idle).
   - **Zero-clone large lists**: Preserve `borrowed_list_props` and incremental list APIs (`push_list_item`, `extend_list`, `splice_list`, `remove_list_item`). Never bypass borrowed lists by eagerly cloning `TypedValue::List` into `resolved_props`.
   - **Preserve previous-frame diffs**: Any immediate pre-frame binding sync (`sync_bound_resolved_prop`) must record pre-sync backups in `synced_prop_backups` so `resolve_frame_ref` detects `layout_relevant_props_changed` and CSS transitions accurately.
   - **2D/1D Virtualization**: Lists, tables, trees, and grids (`TileGrid`) must paint and hit-test strictly $O(\text{visible})$ items.
   - **Tiny-viewport & math safety**: Never call `.clamp(min, max)` where `min > max` can occur on small rects (`G-68`); never distort image aspect ratios with arbitrary clamps when computing `fit="contain"` / `fit="cover"`.
   - **GPU / CPU Reference Parity**: Every `DisplayCmd` behavior (including normalized `[0..1]` UV vs nine-slice texel coordinates) must match identically between `AxiomWgpuRenderer` and `CpuReferenceRenderer`.

---

## 4. Pre-Flight Checklist for Agents Adding Features

Before considering any feature or fix complete, verify every item:

1. **Catalog & Schema**: Registered new `NodeKindSpec` (with `positional_prop`, `default_role`) and `PropertySpec` (canonical name, short aliases, `ValueType`, default, `DirtyFlags`) in `axiom-ui-core/src/catalog.rs`.
2. **Canonical IR & Formatter**: New AUL syntax compiles cleanly into Canonical IR and round-trips losslessly through `formatter.rs` with exact `SourceSpan` errors on invalid input.
3. **Widget Completeness**: Implements `preferred_size_measured`, theme palette styling, keyboard navigation, accessible role, cursor icon, safe tiny-viewport clamping, and single authoritative state/selection handling.
4. **Zero Breaking Changes**: Existing `WidgetPaintProvider` implementations (including external custom widgets in `Axiom_UI_Samples`) and `DisplayCmd` consumers compile unchanged.
5. **Headless & Cross-Session Parity**: Works identically in `App::run`, embedded `UiSession` (`default-features = false`), and `HeadlessApp`.
6. **Measured Evidence — Never Guess**:
   - Run `.\scripts\check-deps.ps1` (0 forbidden deps).
   - Run `cargo fmt --all`.
   - Run `cargo clippy --workspace --all-targets --offline -- -D warnings` AND `cargo clippy -p axiom-ui --no-default-features --offline -- -D warnings`.
   - Run `cargo test --workspace --offline` (including targeted regression tests for new edge cases).
   - Run `cargo run -p axiom-ui --example standalone_app --offline -- --smoke 3`.
   - Verify downstream standalone samples (`Axiom_UI_Samples` clippy + tests).
   - If modifying AUL syntax or token efficiency, measure real tokenizer counts with `cargo run -p axiom-ui-authoring --example token_benchmark --offline` and record measured numbers — never claim unmeasured savings.

---

## 5. Key Reference Documents

- [README.md](../README.md) — SDK quickstart, AUL syntax reference, measured token benchmarks & visual gallery.
- [docs/QUICKSTART.md](QUICKSTART.md) — Standalone, Embedded (`wgpu 24`), Headless, and custom `WidgetPaintProvider` tutorials.
- [docs/adr/ADR-0001-0012-architecture-principles.md](adr/ADR-0001-0012-architecture-principles.md) — Foundational architecture decisions.
- [docs/research/axiom-ui/SPECIFICATION.md](research/axiom-ui/SPECIFICATION.md) & [CONFORMANCE.csv](research/axiom-ui/CONFORMANCE.csv) — Formal specification and 48-item conformance matrix.
- [WORKLOG.md](../WORKLOG.md) — Chronological engineering log and verified milestone measurements.
