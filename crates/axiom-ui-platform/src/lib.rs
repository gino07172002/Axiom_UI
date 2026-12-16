//! `axiom-ui-platform`: `winit 0.30` Window/Surface/DPI/IME/Cursor Adapter,
//! `arboard` Clipboard, `accesskit` Accessibility Tree Bridge, and Multi-Window Surface Manager
//! (`REND-07`, `DESK-02`, `DESK-03`).

pub use accesskit;
use accesskit::{
    Node as AkNode, NodeId as AkNodeId, Rect as AkRect, Role as AkRole, Tree as AkTree, TreeUpdate,
};
use axiom_ui_core::{Color, DisplayList, Rect};
use axiom_ui_render::{AxiomWgpuRenderer, FontSystem, UiViewport};
use indexmap::IndexMap;
use std::sync::Arc;
pub use winit;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{CursorIcon, Window, WindowAttributes, WindowId};

/// Split input consumption flags (`M0-AUDIT` §4.2): allows background overlays
/// to pass pointer drags through while active text inputs suppress gameplay keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InputConsumption {
    pub consumed_pointer: bool,
    pub consumed_keyboard: bool,
    pub hit_region: HitRegionKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HitRegionKind {
    #[default]
    None,
    PassThrough,
    Interactive,
}

/// Unified typed navigation event from Keyboard or Gamepad (`M0-AUDIT` §4.2, `VIS-03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiNavEvent {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Cancel,
    TabNext,
    TabPrev,
    MenuToggle,
}

/// Real IME composition state tracked per surface (`DESK-02`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImeState {
    pub enabled: bool,
    pub preedit: String,
    pub preedit_cursor: Option<(usize, usize)>,
    pub last_committed: Option<String>,
    pub cursor_area_logical: Option<Rect>,
}

impl ImeState {
    pub fn on_winit_ime(&mut self, ime: &Ime) -> Option<String> {
        match ime {
            Ime::Enabled => {
                self.enabled = true;
                None
            }
            Ime::Disabled => {
                self.enabled = false;
                self.preedit.clear();
                self.preedit_cursor = None;
                None
            }
            Ime::Preedit(text, cursor) => {
                self.preedit = text.clone();
                self.preedit_cursor = *cursor;
                None
            }
            Ime::Commit(text) => {
                self.preedit.clear();
                self.preedit_cursor = None;
                self.last_committed = Some(text.clone());
                Some(text.clone())
            }
        }
    }
}

/// System clipboard wrapper (`arboard 3.7`) with deterministic in-memory fallback for headless CI (`DESK-02`).
pub struct ClipboardService {
    os_clip: Option<arboard::Clipboard>,
    fallback_buf: String,
}

impl Default for ClipboardService {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardService {
    pub fn new() -> Self {
        Self {
            os_clip: arboard::Clipboard::new().ok(),
            fallback_buf: String::new(),
        }
    }

    pub fn new_memory_only() -> Self {
        Self {
            os_clip: None,
            fallback_buf: String::new(),
        }
    }

    pub fn set_text(&mut self, text: impl Into<String>) -> Result<(), String> {
        let s = text.into();
        self.fallback_buf = s.clone();
        if let Some(cb) = &mut self.os_clip {
            let _ = cb.set_text(s);
        }
        Ok(())
    }

    pub fn get_text(&mut self) -> String {
        if let Some(cb) = &mut self.os_clip {
            if let Ok(s) = cb.get_text() {
                return s;
            }
        }
        self.fallback_buf.clone()
    }
}

/// Semantic node descriptor for building an `accesskit::TreeUpdate` (`DESK-03`, `SKIN-03`).
#[derive(Debug, Clone)]
pub struct AccessibleNodeInfo {
    pub id: u64,
    pub role: String,
    pub label: String,
    pub bounds: Rect,
    pub disabled: bool,
    pub value_num: Option<f64>,
    pub children: Vec<u64>,
}

/// Convert Axiom UI semantic controls into an `accesskit::TreeUpdate` independent of visual skin (`DESK-03`).
pub fn build_accesskit_update(
    root_id: u64,
    focus_id: u64,
    nodes: &[AccessibleNodeInfo],
) -> TreeUpdate {
    let mut ak_nodes = Vec::with_capacity(nodes.len());
    for info in nodes {
        let role = map_role(&info.role);
        let mut node = AkNode::new(role);
        if !info.label.is_empty() {
            node.set_label(info.label.clone());
        }
        node.set_bounds(AkRect {
            x0: info.bounds.x as f64,
            y0: info.bounds.y as f64,
            x1: info.bounds.right() as f64,
            y1: info.bounds.bottom() as f64,
        });
        if info.disabled {
            node.set_disabled();
        }
        if let Some(v) = info.value_num {
            node.set_numeric_value(v);
        }
        if !info.children.is_empty() {
            node.set_children(
                info.children
                    .iter()
                    .map(|&c| AkNodeId(c))
                    .collect::<Vec<_>>(),
            );
        }
        ak_nodes.push((AkNodeId(info.id), node));
    }
    TreeUpdate {
        nodes: ak_nodes,
        tree: Some(AkTree::new(AkNodeId(root_id))),
        focus: AkNodeId(focus_id),
    }
}

fn map_role(role: &str) -> AkRole {
    match role {
        "window" => AkRole::Window,
        "button" => AkRole::Button,
        "slider" => AkRole::Slider,
        "text_input" | "textbox" => AkRole::TextInput,
        "label" | "text" => AkRole::Label,
        "check_box" | "toggle" => AkRole::CheckBox,
        "tree" => AkRole::Tree,
        "tree_item" => AkRole::TreeItem,
        "menu_bar" => AkRole::MenuBar,
        "menu" => AkRole::Menu,
        "menu_item" => AkRole::MenuItem,
        "dialog" | "modal" => AkRole::Dialog,
        "tab" => AkRole::Tab,
        "tab_list" => AkRole::TabList,
        "toolbar" => AkRole::Toolbar,
        "status" => AkRole::Status,
        "table" => AkRole::Table,
        "grid" => AkRole::Grid,
        "combo_box" => AkRole::ComboBox,
        "progress_indicator" => AkRole::ProgressIndicator,
        _ => AkRole::GenericContainer,
    }
}

/// Multi-window surface state supporting floating panes, per-surface DPI, and cross-window drag (`DESK-03`).
#[derive(Debug, Clone)]
pub struct SurfaceState {
    pub surface_id: u64,
    pub title: String,
    pub bounds_logical: Rect,
    pub dpi_scale: f32,
    pub focused: bool,
    pub captured_pointer: Option<(u32, String)>,
    pub ime: ImeState,
    pub cursor_icon: CursorIcon,
}

#[derive(Debug, Clone)]
pub struct CrossWindowDrag {
    pub source_surface: u64,
    pub payload_pane_id: String,
    pub pointer_id: u32,
    pub screen_x: f32,
    pub screen_y: f32,
}

#[derive(Debug, Default)]
pub struct MultiSurfaceManager {
    pub surfaces: IndexMap<u64, SurfaceState>,
    pub active_surface: Option<u64>,
    pub cross_drag: Option<CrossWindowDrag>,
}

impl MultiSurfaceManager {
    pub fn register_surface(&mut self, id: u64, title: impl Into<String>, bounds: Rect, dpi: f32) {
        self.surfaces.insert(
            id,
            SurfaceState {
                surface_id: id,
                title: title.into(),
                bounds_logical: bounds,
                dpi_scale: dpi.max(0.5),
                focused: self.surfaces.is_empty(),
                captured_pointer: None,
                ime: ImeState::default(),
                cursor_icon: CursorIcon::Default,
            },
        );
        if self.active_surface.is_none() {
            self.active_surface = Some(id);
        }
    }

    pub fn update_dpi(&mut self, id: u64, new_dpi: f32) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.dpi_scale = new_dpi.max(0.5);
        }
    }

    pub fn begin_cross_window_drag(
        &mut self,
        source: u64,
        pane_id: impl Into<String>,
        pointer_id: u32,
        sx: f32,
        sy: f32,
    ) {
        let pane = pane_id.into();
        if let Some(s) = self.surfaces.get_mut(&source) {
            s.captured_pointer = Some((pointer_id, pane.clone()));
        }
        self.cross_drag = Some(CrossWindowDrag {
            source_surface: source,
            payload_pane_id: pane,
            pointer_id,
            screen_x: sx,
            screen_y: sy,
        });
    }

    pub fn surface_at_screen(&self, sx: f32, sy: f32) -> Option<u64> {
        for (id, s) in self.surfaces.iter().rev() {
            if s.bounds_logical.contains(sx, sy) {
                return Some(*id);
            }
        }
        None
    }

    /// Complete a cross-window drag: releases source capture and returns `(target_surface_id, pane_id)`.
    pub fn finish_cross_window_drag(&mut self, sx: f32, sy: f32) -> Option<(u64, String)> {
        let drag = self.cross_drag.take()?;
        if let Some(src) = self.surfaces.get_mut(&drag.source_surface) {
            src.captured_pointer = None;
        }
        let target = self
            .surface_at_screen(sx, sy)
            .unwrap_or(drag.source_surface);
        Some((target, drag.payload_pane_id))
    }

    pub fn remove_surface(&mut self, id: u64) {
        self.surfaces.shift_remove(&id);
        if self.active_surface == Some(id) {
            self.active_surface = self.surfaces.keys().next().copied();
        }
        if self
            .cross_drag
            .as_ref()
            .is_some_and(|d| d.source_surface == id)
        {
            self.cross_drag = None;
        }
    }
}

/// Callback interface for a standalone `winit 0.30` + `wgpu 24` Axiom UI application (`M3` standalone window).
pub trait StandaloneUiApp {
    fn title(&self) -> &str;
    fn initial_size(&self) -> (u32, u32) {
        (1120, 720)
    }
    fn on_pointer_down(&mut self, _x: f32, _y: f32) {}
    fn on_pointer_move(&mut self, _x: f32, _y: f32) {}
    fn on_pointer_up(&mut self, _x: f32, _y: f32) {}
    fn on_nav(&mut self, _nav: UiNavEvent) {}
    fn on_ime_commit(&mut self, _text: &str) {}
    fn build_display_list(&mut self, logical_w: f32, logical_h: f32) -> DisplayList;
}

struct WindowGpu {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: AxiomWgpuRenderer,
    fonts: FontSystem,
}

struct WinitRunner<A: StandaloneUiApp> {
    app: A,
    gpu: Option<WindowGpu>,
    dpi: f32,
    cursor_logical: [f32; 2],
    ime: ImeState,
    smoke_frames: Option<u32>,
    frames_rendered: u32,
}

impl<A: StandaloneUiApp> ApplicationHandler for WinitRunner<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let (w, h) = self.app.initial_size();
        let attrs = WindowAttributes::default()
            .with_title(self.app.title())
            .with_inner_size(LogicalSize::new(w as f64, h as f64))
            .with_visible(self.smoke_frames.is_none());
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("create winit window"),
        );
        self.dpi = window.scale_factor() as f32;
        window.set_ime_allowed(true);

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let surface = instance
            .create_surface(window.clone())
            .expect("create wgpu surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .expect("request wgpu adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("axiom_ui_window_device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::default(),
            },
            None,
        ))
        .expect("request wgpu device");

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let renderer = AxiomWgpuRenderer::new(&device, &queue, format);
        self.gpu = Some(WindowGpu {
            window,
            surface,
            device,
            queue,
            config,
            renderer,
            fonts: FontSystem::with_system_defaults(),
        });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.dpi = scale_factor as f32;
            }
            WindowEvent::Resized(new_size) => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.config.width = new_size.width.max(1);
                    gpu.config.height = new_size.height.max(1);
                    gpu.surface.configure(&gpu.device, &gpu.config);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_logical = [
                    position.x as f32 / self.dpi.max(0.5),
                    position.y as f32 / self.dpi.max(0.5),
                ];
                self.app
                    .on_pointer_move(self.cursor_logical[0], self.cursor_logical[1]);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => {
                    self.app
                        .on_pointer_down(self.cursor_logical[0], self.cursor_logical[1]);
                }
                ElementState::Released => {
                    self.app
                        .on_pointer_up(self.cursor_logical[0], self.cursor_logical[1]);
                }
            },
            WindowEvent::Ime(ref ime) => {
                if let Some(committed) = self.ime.on_winit_ime(ime) {
                    self.app.on_ime_commit(&committed);
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                let nav = match logical_key {
                    Key::Named(NamedKey::ArrowUp) => Some(UiNavEvent::Up),
                    Key::Named(NamedKey::ArrowDown) => Some(UiNavEvent::Down),
                    Key::Named(NamedKey::ArrowLeft) => Some(UiNavEvent::Left),
                    Key::Named(NamedKey::ArrowRight) => Some(UiNavEvent::Right),
                    Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space) => {
                        Some(UiNavEvent::Confirm)
                    }
                    Key::Named(NamedKey::Escape) => Some(UiNavEvent::Cancel),
                    Key::Named(NamedKey::Tab) => Some(UiNavEvent::TabNext),
                    _ => None,
                };
                if let Some(n) = nav {
                    self.app.on_nav(n);
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_one(event_loop);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.smoke_frames.is_some() {
            self.render_one(event_loop);
        } else if let Some(gpu) = &self.gpu {
            gpu.window.request_redraw();
        }
    }
}

impl<A: StandaloneUiApp> WinitRunner<A> {
    fn render_one(&mut self, event_loop: &ActiveEventLoop) {
        let Some(gpu) = &mut self.gpu else {
            return;
        };
        let logical_w = gpu.config.width as f32 / self.dpi.max(0.5);
        let logical_h = gpu.config.height as f32 / self.dpi.max(0.5);
        let dl = self.app.build_display_list(logical_w, logical_h);
        if let Ok(frame) = gpu.surface.get_current_texture() {
            let vp = UiViewport::full(gpu.config.width, gpu.config.height, self.dpi);
            let _ = gpu.renderer.render_to_texture(
                &gpu.device,
                &gpu.queue,
                &frame.texture,
                vp,
                &dl,
                &gpu.fonts,
                Some(Color::rgb(20, 22, 26)),
            );
            frame.present();
            self.frames_rendered += 1;
            if let Some(limit) = self.smoke_frames {
                if self.frames_rendered >= limit {
                    event_loop.exit();
                }
            }
        }
    }
}

/// Run a standalone `winit 0.30` + `wgpu 24` desktop window without loading any game runtime (`ARCH-01`, `M3`).
pub fn run_standalone_window<A: StandaloneUiApp>(
    app: A,
    smoke_frames: Option<u32>,
) -> anyhow::Result<()> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut runner = WinitRunner {
        app,
        gpu: None,
        dpi: 1.0,
        cursor_logical: [0.0, 0.0],
        ime: ImeState::default(),
        smoke_frames,
        frames_rendered: 0,
    };
    event_loop.run_app(&mut runner)?;
    Ok(())
}
