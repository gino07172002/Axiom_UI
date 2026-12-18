# M8 Self-Sufficiency Verification Report (`D:\Axiom_UI_Samples`)

This report documents the independent verification of **Axiom UI Framework** (`M8 — Standalone SDK & Integration Convergence`) against the five external application criteria proposed in the post-M7 architectural review.

## 1. Strict Verification Constraints

| Constraint | Verified Result |
|---|---|
| Completely separate Cargo workspace (`D:\Axiom_UI_Samples`) | **PASS** — independent `Cargo.toml` and `Cargo.lock` depending **only** on `axiom-ui = { path = "../Axiom_UI/crates/axiom-ui" }` and `anyhow` |
| Zero dependency on Axiom Game Engine or `egui` | **PASS** — `cargo metadata --format-version 1 --offline` reports **398 packages, 0 forbidden** (`axiom-core`, `axiom-runtime`, `axiom-fps`, `axiom-rts`, `axiom-action`, `axiom-combat`, `egui*`, `bevy`) |
| Zero edits to `axiom-ui-core` during external app build | **PASS** — `axiom-ui-core` remained completely untouched |
| Zero widget rewrites & zero direct `DisplayList` for ordinary UI | **PASS** — all 5 apps author ordinary UI purely in `.aul` + built-in standard widgets; only `node-editor` implements 1 formal `WidgetPaintProvider` extension (`NodeCanvas`) for its pan/zoom/wired graph canvas |
| Real interactive operation (not static screenshots) | **PASS** — every app executes coordinate-only clicks, drags, wheel scrolls, text/CJK typing, keyboard shortcuts, clipboard/file-dialog hooks, state assertions, and hardware `wgpu 24` PNG readback |

## 2. Measured Application Sizes & Interactive Coverage

| # | Standalone App | M9 AUL Lines (`o200k` BPE) | Custom `WidgetPaintProvider` | Verified Interactive Flows (M8.4 + M8.5 + M9 Semantic Compression) | Hardware `wgpu 24` Render |
|---|---|---:|---:|---|---|
| 1 | `file-explorer` | **34** (`504` tokens) | `0` | Real `std::fs::read_dir`/`create_dir`/`rename` disk mount, `TreeView`, 2k+ virtual `TableView` w/ proportional widths & badges, CJK Rename `Dialog`, `ContextMenu` -> clean copyable path | ![File Explorer](evidence/m8_samples/01_file_explorer.png) |
| 2 | `text-editor` | **33** (`424` tokens) | `0` | Real `std::fs::write`/`read_to_string` persistence + startup reload, per-canonical-path `doc_id` Undo/Redo isolation (tab switch + same-tab open), `OPEN ERR` / `SAVE ERR` integrity, Word Wrap, Syntax, Find highlights, CJK + Emoji 🚀 | ![Text Editor](evidence/m8_samples/02_text_editor.png) |
| 3 | `hmi-monitor` | **58** (`884` tokens) | `0` | Throttled `on_tick_hz(60.0)` cadence + 0-relayout steady-state ticks, enforced `Interlock`, cross-widget `Reset -> E-STOP` non-trigger check, honest `-0.4s` Charts w/ WARN/LIMIT lines, read-only 6-axis `PropertyGrid` | ![HMI Monitor](evidence/m8_samples/03_hmi_monitor.png) |
| 4 | `node-editor` | **31** (`383` tokens) | `1` (`NodeCanvas`) | Auto `Fit Graph` framing (all 5 nodes centered), direct pointer port-to-port wire dragging, typed ports (`RGBA`/`Mask`/`HDR`), wheel zoom, read-only `PropertyGrid` + `NODE PARAMETERS` sync | ![Node Editor](evidence/m8_samples/04_node_editor.png) |
| 5 | `game-character-menu` | **62** (`1,118` tokens) | `0` | 512px 3D Celestial Grimoire & Astrolabe turntable, `naga`-validated `astral_aura` WGSL, circular mask crest, slanted `hit_polygon`, synced 6-node `layout=radial` rune wheel (`Nix`/`NIX`), `Tab` traversal | ![Game Character Menu](evidence/m8_samples/05_game_character_menu.png) |

## 3. Real Standard-Widget Bugs Caught & Fixed by External Testing

Building and visually inspecting the 5 external apps caught **two genuine widget UX bugs** in `crates/axiom-ui-widgets/src/standard_widgets.rs` (neither required any change to `axiom-ui-core`):

1. **`Input` / `TextArea` click-focus misfiring `-> action`:** `on_pointer_event` consumed `"pointerdown"` but returned `false` for `"pointerup"`, causing `UnifiedUiEngine`'s generic left-`pointerup` action fallback to fire `-> commit_rename` / `-> save_doc` on click-focus instead of waiting for `Enter` / `Ctrl+S`. Fixed cleanly by returning `true` for left `"pointerup"` in `InputWidget` and `TextAreaWidget`.
2. **`Input` / `TextArea` external bound-text refresh:** `current_text()` checked internal `state["text"]` before detecting when host `props["value"]` changed externally (e.g. switching open file buffers in `text-editor`), causing stale buffer text to render until the user clicked inside the editor. Fixed cleanly by checking `state["__last_prop"] != props["value"]` in `current_text()`.

## 4. Honest Remaining Gaps

- **Real LLM Multi-Turn `pass@1` Trials (`AI-02`):** Exact pinned OpenAI BPE static token counts (`tiktoken-rs 0.12.1`, `o200k_base` & `cl100k_base`) are now verified in [docs/evidence/m8/bpe_token_report.json](evidence/m8/bpe_token_report.json), while live multi-model LLM API `pass@1` & retry-cost experiments remain explicitly tracked under `AI-02` (`Partial-native`).
- **Cross-Platform CI & Live OS QA (`DESK-02`, `DESK-03`):** All 5 apps compiled and rendered on Windows 11 (`NVIDIA GeForce MX150` Vulkan, `rustc 1.99.1`); Linux X11/Wayland and macOS Metal CI runners plus live two-monitor drag and screen-reader client QA remain pending.
- **Axiom Game Engine Feature-Flag Wire-Up (`INT-01`):** `D:\rust_learn` remains untouched with `egui` preserved behind `UiBackendMode::EguiLegacy` until explicit engine integration and human visual parity approval.
