# M8 Self-Sufficiency Verification Report (`D:\Axiom_UI_Samples`)

This report documents the independent verification of **Axiom UI Framework** (`M8 — Standalone SDK & Integration Convergence`) against the five external application criteria proposed in the post-M7 architectural review.

## 1. Strict Verification Constraints

| Constraint | Verified Result |
|---|---|
| Completely separate Cargo workspace (`D:\Axiom_UI_Samples`) | **PASS** — independent `Cargo.toml` and `Cargo.lock` depending **only** on `axiom-ui = { path = "../Axiom_UI/crates/axiom-ui" }` and `anyhow` |
| Zero dependency on Axiom Game Engine or `egui` | **PASS** — `cargo metadata --format-version 1 --offline` reports **334 packages, 0 forbidden** (`axiom-core`, `axiom-runtime`, `axiom-fps`, `axiom-rts`, `axiom-action`, `axiom-combat`, `egui*`, `bevy`) |
| Zero edits to `axiom-ui-core` during external app build | **PASS** — `axiom-ui-core` remained completely untouched |
| Zero widget rewrites & zero direct `DisplayList` for ordinary UI | **PASS** — all 5 apps author ordinary UI purely in `.aul` + built-in standard widgets; only `node-editor` implements 1 formal `WidgetPaintProvider` extension (`NodeCanvas`) for its pan/zoom/wired graph canvas |
| Real interactive operation (not static screenshots) | **PASS** — every app executes coordinate-only clicks, drags, wheel scrolls, text/CJK typing, keyboard shortcuts, clipboard/file-dialog hooks, state assertions, and hardware `wgpu 24` PNG readback |

## 2. Measured Application Sizes & Interactive Coverage

| # | Standalone App | AUL Lines (Bytes) | Rust App Lines (Bytes) | Custom `WidgetPaintProvider` | Verified Interactive Flows | Hardware `wgpu 24` Render |
|---|---|---:|---:|---:|---|---|
| 1 | `file-explorer` | **33** (`1,985 B`) | `263` (`12,261 B`) | `0` | Mock `FilePicker` mount, `TreeView` folder switch, 2,003-row virtualized `TableView`, CJK IME Rename `Dialog` (`核心模組.rs`), right-click `ContextMenu` -> `Copy Path` clipboard | ![File Explorer](evidence/m8_samples/01_file_explorer.png) |
| 2 | `text-editor` | **28** (`1,571 B`) | `176` (`8,150 B`) | `0` | Multi-line `TextArea` editing (`// 新增功能測試`), `Ctrl+Z`/`Ctrl+Y` Undo/Redo, `Ctrl+S` save command, clipboard copy, `Find Next` search bar, buffer switch to `中文筆記.md` (Traditional Chinese + Emoji 🚀 via `cosmic-text`) | ![Text Editor](evidence/m8_samples/02_text_editor.png) |
| 3 | `hmi-monitor` | **56** (`3,382 B`) | `233` (`10,030 B`) | `0` | 60-tick high-frequency 60Hz SCADA telemetry stream (`on_tick`), live `Chart`s (Torque & Temp) + `Donut` (Servo Load %), 6-axis `PropertyGrid`, `AUTO`/`MANUAL`/`TEACH` `Tabs`, `E-STOP` power cut + critical alarm + cycle start interlock refusal + fault reset | ![HMI Monitor](evidence/m8_samples/03_hmi_monitor.png) |
| 4 | `node-editor` | **30** (`1,704 B`) | `636` (`24,081 B`) | `1` (`NodeCanvas`) | Toolbar `+ Math Node` & `Auto-Wire`, coordinate drag moving `Color Grade` node with live cubic Bezier wires, mouse-wheel zoom (`100% -> 112%`), `Bypass` toggle + `PropertyGrid` inspector sync | ![Node Editor](evidence/m8_samples/04_node_editor.png) |
| 5 | `game-character-menu` | **49** (`3,052 B`) | `211` (`9,152 B`) | `0` | Custom `naga`-validated `astral_aura` WGSL shader, circular `mask_shape=circle` crest, 3D `ExternalSurface` turntable, `ListBox` gear stats swap, slanted `hit_polygon` cutout miss vs center hit, 6-node `layout=radial` rune wheel, `Tab` keyboard traversal | ![Game Character Menu](evidence/m8_samples/05_game_character_menu.png) |

## 3. Real Standard-Widget Bugs Caught & Fixed by External Testing

Building and visually inspecting the 5 external apps caught **two genuine widget UX bugs** in `crates/axiom-ui-widgets/src/standard_widgets.rs` (neither required any change to `axiom-ui-core`):

1. **`Input` / `TextArea` click-focus misfiring `-> action`:** `on_pointer_event` consumed `"pointerdown"` but returned `false` for `"pointerup"`, causing `UnifiedUiEngine`'s generic left-`pointerup` action fallback to fire `-> commit_rename` / `-> save_doc` on click-focus instead of waiting for `Enter` / `Ctrl+S`. Fixed cleanly by returning `true` for left `"pointerup"` in `InputWidget` and `TextAreaWidget`.
2. **`Input` / `TextArea` external bound-text refresh:** `current_text()` checked internal `state["text"]` before detecting when host `props["value"]` changed externally (e.g. switching open file buffers in `text-editor`), causing stale buffer text to render until the user clicked inside the editor. Fixed cleanly by checking `state["__last_prop"] != props["value"]` in `current_text()`.

## 4. Honest Remaining Gaps

- **Real LLM Multi-Turn BPE Token Benchmark (`AI-02`):** Table §2 reports measured AUL/Rust line and UTF-8 byte sizes for all 5 external apps, NOT live multi-model BPE token counts. Actual cold/warm LLM prompt+completion trials across third-party frameworks (Slint / egui / Qt) remain tracked under `AI-02` (`Partial-native`).
- **Cross-Platform CI & Live OS QA (`DESK-02`, `DESK-03`):** All 5 apps compiled and rendered on Windows 11 (`NVIDIA GeForce MX150` Vulkan, `rustc 1.99.1`); Linux X11/Wayland and macOS Metal CI runners plus live two-monitor drag and screen-reader client QA remain pending.
- **Axiom Game Engine Feature-Flag Wire-Up (`INT-01`):** `D:\rust_learn` remains untouched with `egui` preserved behind `UiBackendMode::EguiLegacy` until explicit engine integration and human visual parity approval.
