# Axiom UI — Quickstart & SDK Guide

Axiom UI is a standalone, AI-first, retained-mode, `wgpu 24` GPU-accelerated UI framework for Rust.
It has **zero** dependency on any game engine or `egui`.

## 1. Add Dependency

```toml
[dependencies]
axiom-ui = { git = "https://github.com/gino07172002/Axiom_UI" }
# Or locally:
# axiom-ui = { path = "../Axiom_UI/crates/axiom-ui" }
```

## 2. Standalone Desktop App (`App::run`)

Write your layout and controls declaratively in `.aul`:

```aul
use Studio

Window #root "Settings":
  Column pad=16 gap=10 fill:
    Text "Application Settings" font=18 weight=700
    Input #name placeholder="Station name" <-> settings.name
    Toggle #mon "Enable monitoring" <-> settings.enabled
    Slider #interval min=1 max=60 step=1 <-> settings.interval
    ComboBox #mode options="Normal|Turbo|Safe" <-> settings.mode
    Button #save "Save" bg=$accent color=#ffffff -> save
    StatusBar #status text=@status_text h=26
```

Wire your Rust state and commands in ~20 lines:

```rust
use axiom_ui::App;

fn main() -> anyhow::Result<()> {
    App::new()
        .title("Settings")
        .size(640, 480)
        .load("main.aul")? // or .load_aul(include_str!("main.aul"))
        .state("settings.name", "Axiom Station")
        .state("settings.enabled", true)
        .state("settings.interval", 15.0)
        .state("settings.mode", "Normal")
        .state("status_text", "Ready")
        .command("save", |ctx| {
            let name = ctx.get_str("settings.name").unwrap_or("");
            ctx.set("status_text", format!("Saved configuration for {name}"));
        })
        .run()
}
```

### Live Built-In Runtime Metrics
`App::run` automatically updates these reactive paths with real measured window telemetry:
- `@system.fps` (e.g. `"60 FPS"`)
- `@system.dpi` (e.g. `"150%"`)
- `@system.frame_ms` (`f64` milliseconds)

When idle (no dirty state, active animations, or animated WGSL shaders), the desktop runner switches to `ControlFlow::Wait` to avoid unnecessary GPU work.

## 3. Embedded wgpu 24 Mode (`UiSession`)

Embed Axiom UI directly on top of your own `wgpu 24` swapchain or 3D scene (`LoadOp::Load` when `clear_color = None`):

```rust
let mut session = App::new()
    .load_aul(include_str!("hud.aul"))
    .state("hp", 85.0)
    .into_session()?;

// Inside your host render loop:
session.render_to_texture(
    &device,
    &queue,
    &scene_texture,
    target_format,
    UiViewport::full(width, height, dpi_scale),
    dt_ms,
    None, // None = LoadOp::Load transparent overlay over 3D scene!
)?;
```

## 4. Headless / CI / AI Verification Mode (`HeadlessApp`)

Test real coordinate-only clicks, drags, wheel scroll, typing, keyboard shortcuts, mock native file dialogs, live transactional patches, and hardware `wgpu 24` PNG readback with zero window popup:

```rust
let mut app = App::new()
    .load_aul(include_str!("main.aul"))
    .state("settings.name", "Initial")
    .command("save", |ctx| ctx.set("saved", true))
    .into_headless()?;

app.frame(800.0, 600.0)?;
app.click_id("name")?;
app.type_text(" v2")?;
app.click_id("save")?;
assert_eq!(app.state_bool("saved"), Some(true));

app.render_gpu_png(800.0, 600.0, 1.5, "output.png")?;
```

## 5. Standard Built-In Widgets (Registered Automatically)

| Category | AUL Node Kinds |
|---|---|
| Layout & Containers | `Window`, `Column`, `Row`, `Grid`, `Stack`, `Overlay`, `Box`, `Panel`, `Card`, `ScrollView`, `Splitter` |
| Actions & Selection | `Button`, `Checkbox`, `Toggle`, `RadioButton`, `ComboBox`, `ListBox`, `ColorPicker`, `FilePicker` |
| Text & Value Inputs | `Text`, `Input`, `TextArea`, `Slider`, `Progress`, `Badge`, `Divider` |
| Desktop & Data Views | `MenuBar`, `Menu`, `ContextMenu`, `Toolbar`, `StatusBar`, `Tabs`/`TabGroup`/`Dock`, `Dialog`/`Modal`/`Popup`, `TreeView`, `TableView` (virtualized 100k+ rows), `PropertyGrid` |
| Data Visualization | `Chart` (reactive time-series), `Donut` (reactive arc gauge) |
| Visual & Game Effects | `mask_shape=circle\|rounded\|polygon`, `material="<wgsl_id>"`, `external_surface=<id>`, `viewport_hole=true`, `hit_polygon="x0,y0 ..."`, `layout=radial\|path`, `skin="<name>"`, `transition <prop> <ms> <easing>` |

## 6. Extending with Custom Widgets (`WidgetPaintProvider`)

For domain-specific interactive surfaces (e.g. a node graph canvas, oscilloscope, or CAD viewport), implement `WidgetPaintProvider` and register it via `.register_widget("NodeCanvas", Arc::new(MyCanvas))` — no changes to Axiom UI core or grammar are required.
