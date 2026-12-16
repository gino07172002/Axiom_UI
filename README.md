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

## Documentation & Conformance

- **Specification**: [docs/research/axiom-ui/SPECIFICATION.md](docs/research/axiom-ui/SPECIFICATION.md)
- **Conformance Matrix**: [docs/research/axiom-ui/CONFORMANCE.csv](docs/research/axiom-ui/CONFORMANCE.csv)
- **M0 Repository Audit & Integration Plan**: [docs/M0-AUDIT.md](docs/M0-AUDIT.md)
- **Architecture Decision Records**: [docs/adr/](docs/adr/)
- **Engineering Worklog**: [WORKLOG.md](WORKLOG.md)
- **Visual & Benchmark Evidence**: [docs/evidence/](docs/evidence/)

## Status

Active engineering development following Milestones **M0–M7** against `CONFORMANCE.csv`. Existing `egui` backend in `axiom-game-engine` remains intact until all compatibility, interaction, and human visual parity gates pass.
