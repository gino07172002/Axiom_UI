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

    pub fn has_os_clipboard(&self) -> bool {
        self.os_clip.is_some()
    }

    /// Write text to OS clipboard (propagating real OS errors!) or in-memory fallback (`P1.12`).
    pub fn set_text(&mut self, text: impl Into<String>) -> Result<(), String> {
        let s = text.into();
        if let Some(cb) = &mut self.os_clip {
            cb.set_text(s.clone())
                .map_err(|e| format!("os_clipboard_write: {e}"))?;
        }
        self.fallback_buf = s;
        Ok(())
    }

    /// Read text from OS clipboard (propagating real OS errors) or in-memory fallback (`P1.12`).
    pub fn get_text_result(&mut self) -> Result<String, String> {
        if let Some(cb) = &mut self.os_clip {
            let s = cb
                .get_text()
                .map_err(|e| format!("os_clipboard_read: {e}"))?;
            self.fallback_buf = s.clone();
            return Ok(s);
        }
        Ok(self.fallback_buf.clone())
    }

    pub fn get_text(&mut self) -> String {
        self.get_text_result()
            .unwrap_or_else(|_| self.fallback_buf.clone())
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

    /// Handle OS window focus loss (`P1.12`): cancels pointer capture, cross-window drag owned by
    /// this surface, and any in-flight IME preedit, returning the canceled capture target if any.
    pub fn on_surface_focus_lost(&mut self, id: u64) -> Option<(u32, String)> {
        let mut canceled = None;
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.focused = false;
            canceled = s.captured_pointer.take();
            s.ime.preedit.clear();
            s.ime.preedit_cursor = None;
        }
        if self
            .cross_drag
            .as_ref()
            .is_some_and(|d| d.source_surface == id)
        {
            self.cross_drag = None;
        }
        canceled
    }

    /// Apply an `accesskit::ActionRequest` (`Click`, `Focus`, `SetValue`) against semantic nodes (`P1.12`).
    pub fn handle_accesskit_action(
        &mut self,
        nodes: &mut [AccessibleNodeInfo],
        focus_id: &mut u64,
        req: &accesskit::ActionRequest,
    ) -> Result<Option<String>, String> {
        let target_id = req.target.0;
        let Some(node) = nodes.iter_mut().find(|n| n.id == target_id) else {
            return Err(format!("unknown accesskit target node {target_id}"));
        };
        if node.disabled {
            return Err(format!("accesskit target node {target_id} is disabled"));
        }
        match req.action {
            accesskit::Action::Focus => {
                *focus_id = target_id;
                Ok(Some(format!("focus:{}", node.label)))
            }
            accesskit::Action::Click => {
                *focus_id = target_id;
                Ok(Some(format!("click:{}", node.label)))
            }
            accesskit::Action::SetValue => {
                if let Some(accesskit::ActionData::NumericValue(v)) = &req.data {
                    node.value_num = Some(*v);
                    Ok(Some(format!("set_value:{}:{v}", node.label)))
                } else if let Some(accesskit::ActionData::Value(s)) = &req.data {
                    node.label = s.to_string();
                    Ok(Some(format!("set_text:{s}")))
                } else {
                    Err("SetValue requires NumericValue or Value payload".into())
                }
            }
            other => Ok(Some(format!("action:{other:?}:{}", node.label))),
        }
    }
}

/// Callback interface for a standalone `winit 0.30` + `wgpu 24` Axiom UI application (`M3` standalone window).
pub trait StandaloneUiApp {
    fn title(&self) -> &str;
    fn initial_size(&self) -> (u32, u32) {
        (1120, 720)
    }
    /// Optional secondary windows `(title, logical_w, logical_h)` for multi-window hosts (`P1.12`).
    fn secondary_windows(&self) -> Vec<(String, u32, u32)> {
        Vec::new()
    }
    fn on_pointer_down(&mut self, _x: f32, _y: f32) {}
    fn on_pointer_move(&mut self, _x: f32, _y: f32) {}
    fn on_pointer_up(&mut self, _x: f32, _y: f32) {}
    fn on_window_pointer_down(&mut self, _surface_id: u64, x: f32, y: f32) {
        self.on_pointer_down(x, y);
    }
    fn on_window_pointer_move(&mut self, _surface_id: u64, x: f32, y: f32) {
        self.on_pointer_move(x, y);
    }
    fn on_window_pointer_up(&mut self, _surface_id: u64, x: f32, y: f32) {
        self.on_pointer_up(x, y);
    }
    /// Delivered on OS window focus loss so active pointer captures and IME preedit cancel cleanly (`P1.12`).
    fn on_pointer_cancel(&mut self, _surface_id: u64) {}
    fn on_dpi_changed(&mut self, _surface_id: u64, _new_dpi: f32) {}
    fn on_nav(&mut self, _nav: UiNavEvent) {}
    fn on_ime_enabled(&mut self, _surface_id: u64, _enabled: bool) {}
    fn on_ime_preedit(&mut self, _surface_id: u64, _text: &str, _cursor: Option<(usize, usize)>) {}
    fn on_ime_commit(&mut self, _text: &str) {}
    /// Optional logical caret/input rect used to position OS IME candidate windows (`P1.12`).
    fn ime_cursor_area(&self, _surface_id: u64) -> Option<Rect> {
        None
    }
    /// Optional AccessKit action handler wired for OS accessibility clients (`P1.12`).
    fn on_accesskit_action(&mut self, _surface_id: u64, _req: accesskit::ActionRequest) {}
    fn build_display_list(&mut self, logical_w: f32, logical_h: f32) -> DisplayList;
    fn build_window_display_list(
        &mut self,
        _surface_id: u64,
        logical_w: f32,
        logical_h: f32,
    ) -> DisplayList {
        self.build_display_list(logical_w, logical_h)
    }
}

struct WindowGpu {
    surface_id: u64,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: AxiomWgpuRenderer,
    fonts: FontSystem,
    dpi: f32,
    cursor_logical: [f32; 2],
    ime: ImeState,
    focused: bool,
}

struct WinitRunner<A: StandaloneUiApp> {
    app: A,
    windows: IndexMap<WindowId, WindowGpu>,
    next_surface_id: u64,
    smoke_frames: Option<u32>,
    frames_rendered: u32,
}

impl<A: StandaloneUiApp> WinitRunner<A> {
    fn create_window_gpu(
        event_loop: &ActiveEventLoop,
        title: &str,
        w: u32,
        h: u32,
        visible: bool,
        surface_id: u64,
    ) -> (WindowId, WindowGpu) {
        let attrs = WindowAttributes::default()
            .with_title(title)
            .with_inner_size(LogicalSize::new(w as f64, h as f64))
            .with_visible(visible);
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("create winit window"),
        );
        let win_id = window.id();
        let dpi = window.scale_factor() as f32;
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
        (
            win_id,
            WindowGpu {
                surface_id,
                window,
                surface,
                device,
                queue,
                config,
                renderer,
                fonts: FontSystem::with_system_defaults(),
                dpi,
                cursor_logical: [0.0, 0.0],
                ime: ImeState::default(),
                focused: true,
            },
        )
    }
}

impl<A: StandaloneUiApp> ApplicationHandler for WinitRunner<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.windows.is_empty() {
            return;
        }
        let visible = self.smoke_frames.is_none();
        let (w, h) = self.app.initial_size();
        let sid = self.next_surface_id;
        self.next_surface_id += 1;
        let (wid, gpu) = Self::create_window_gpu(event_loop, self.app.title(), w, h, visible, sid);
        self.windows.insert(wid, gpu);

        for (stitle, sw, sh) in self.app.secondary_windows() {
            let sid2 = self.next_surface_id;
            self.next_surface_id += 1;
            let (wid2, gpu2) = Self::create_window_gpu(event_loop, &stitle, sw, sh, visible, sid2);
            self.windows.insert(wid2, gpu2);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.windows.shift_remove(&id);
                if self.windows.is_empty() {
                    event_loop.exit();
                }
            }
            WindowEvent::Focused(focused) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.focused = focused;
                    if !focused {
                        win.ime.preedit.clear();
                        win.ime.preedit_cursor = None;
                        self.app.on_pointer_cancel(win.surface_id);
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.dpi = scale_factor as f32;
                    self.app.on_dpi_changed(win.surface_id, win.dpi);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.config.width = new_size.width.max(1);
                    win.config.height = new_size.height.max(1);
                    win.surface.configure(&win.device, &win.config);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.cursor_logical = [
                        position.x as f32 / win.dpi.max(0.5),
                        position.y as f32 / win.dpi.max(0.5),
                    ];
                    let [x, y] = win.cursor_logical;
                    self.app.on_window_pointer_move(win.surface_id, x, y);
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(win) = self.windows.get(&id) {
                    let [x, y] = win.cursor_logical;
                    let sid = win.surface_id;
                    match state {
                        ElementState::Pressed => self.app.on_window_pointer_down(sid, x, y),
                        ElementState::Released => self.app.on_window_pointer_up(sid, x, y),
                    }
                }
            }
            WindowEvent::Ime(ref ime) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    let sid = win.surface_id;
                    let committed = win.ime.on_winit_ime(ime);
                    match ime {
                        Ime::Enabled => self.app.on_ime_enabled(sid, true),
                        Ime::Disabled => self.app.on_ime_enabled(sid, false),
                        Ime::Preedit(text, cursor) => {
                            self.app.on_ime_preedit(sid, text, *cursor);
                            if let Some(r) = self.app.ime_cursor_area(sid) {
                                win.ime.cursor_area_logical = Some(r);
                                win.window.set_ime_cursor_area(
                                    winit::dpi::LogicalPosition::new(r.x as f64, r.y as f64),
                                    LogicalSize::new(r.w as f64, r.h as f64),
                                );
                            }
                        }
                        Ime::Commit(_) => {
                            if let Some(c) = committed {
                                self.app.on_ime_commit(&c);
                            }
                        }
                    }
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
                self.render_window(event_loop, id);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.smoke_frames.is_some() {
            let ids: Vec<WindowId> = self.windows.keys().copied().collect();
            for wid in ids {
                self.render_window(event_loop, wid);
            }
        } else {
            for win in self.windows.values() {
                win.window.request_redraw();
            }
        }
    }
}

impl<A: StandaloneUiApp> WinitRunner<A> {
    fn render_window(&mut self, event_loop: &ActiveEventLoop, id: WindowId) {
        let Some(win) = self.windows.get_mut(&id) else {
            return;
        };
        let logical_w = win.config.width as f32 / win.dpi.max(0.5);
        let logical_h = win.config.height as f32 / win.dpi.max(0.5);
        let dl = self
            .app
            .build_window_display_list(win.surface_id, logical_w, logical_h);
        if let Ok(frame) = win.surface.get_current_texture() {
            let vp = UiViewport::full(win.config.width, win.config.height, win.dpi);
            let _ = win.renderer.render_to_texture(
                &win.device,
                &win.queue,
                &frame.texture,
                vp,
                &dl,
                &win.fonts,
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
        windows: IndexMap::new(),
        next_surface_id: 1,
        smoke_frames,
        frames_rendered: 0,
    };
    event_loop.run_app(&mut runner)?;
    Ok(())
}
