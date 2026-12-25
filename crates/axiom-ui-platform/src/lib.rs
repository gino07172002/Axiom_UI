//! `axiom-ui-platform`: `winit 0.30` Window/Surface/DPI/IME/Cursor Adapter,
//! `arboard` Clipboard, `accesskit` Accessibility Tree Bridge, and Multi-Window Surface Manager
//! (`REND-07`, `DESK-02`, `DESK-03`).

pub use accesskit;
use accesskit::{
    Node as AkNode, NodeId as AkNodeId, Rect as AkRect, Role as AkRole, Tree as AkTree, TreeUpdate,
};
pub use accesskit_winit;
use axiom_ui_core::{
    Color, CoreAccessibleNode, DisplayList, KeyModifiers, PointerButton, Rect, UiKeyEvent,
};
use axiom_ui_render::{AxiomWgpuRenderer, FontSystem, UiViewport};
use indexmap::IndexMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
pub use winit;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey, PhysicalKey};
use winit::window::{CursorIcon, Window, WindowAttributes, WindowId};

/// Real measured frame timing & DPI metrics emitted per rendered frame (`M8.1`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrameMetrics {
    pub fps: f32,
    pub frame_time_ms: f32,
    pub dpi_scale: f32,
    pub frame_index: u64,
}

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

/// Native OS File Dialog service backed by `rfd` with deterministic mock queue for headless CI (`M8.1b`).
#[derive(Debug, Default)]
pub struct FileDialogService {
    mock_mode: bool,
    mock_responses: Vec<Option<std::path::PathBuf>>,
}

impl FileDialogService {
    /// Production service using native Win32 / macOS / XDG Portal dialogs via `rfd`.
    pub fn native() -> Self {
        Self {
            mock_mode: false,
            mock_responses: Vec::new(),
        }
    }

    /// Headless mock service returning queued deterministic paths without blocking on OS modals.
    pub fn mock(responses: Vec<Option<std::path::PathBuf>>) -> Self {
        Self {
            mock_mode: true,
            mock_responses: responses,
        }
    }

    pub fn push_mock_response(&mut self, path: Option<std::path::PathBuf>) {
        self.mock_mode = true;
        self.mock_responses.push(path);
    }

    pub fn pick_file(&mut self, title: &str) -> Option<std::path::PathBuf> {
        if self.mock_mode {
            return if self.mock_responses.is_empty() {
                None
            } else {
                self.mock_responses.remove(0)
            };
        }
        rfd::FileDialog::new().set_title(title).pick_file()
    }

    pub fn pick_folder(&mut self, title: &str) -> Option<std::path::PathBuf> {
        if self.mock_mode {
            return if self.mock_responses.is_empty() {
                None
            } else {
                self.mock_responses.remove(0)
            };
        }
        rfd::FileDialog::new().set_title(title).pick_folder()
    }

    pub fn save_file(
        &mut self,
        title: &str,
        default_name: Option<&str>,
    ) -> Option<std::path::PathBuf> {
        if self.mock_mode {
            return if self.mock_responses.is_empty() {
                None
            } else {
                self.mock_responses.remove(0)
            };
        }
        let mut dlg = rfd::FileDialog::new().set_title(title);
        if let Some(name) = default_name {
            dlg = dlg.set_file_name(name);
        }
        dlg.save_file()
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
        } else {
            match role {
                AkRole::Button
                | AkRole::CheckBox
                | AkRole::RadioButton
                | AkRole::Tab
                | AkRole::MenuItem
                | AkRole::TreeItem
                | AkRole::ListBoxOption
                | AkRole::Cell => {
                    node.add_action(accesskit::Action::Focus);
                    node.add_action(accesskit::Action::Click);
                }
                AkRole::TextInput | AkRole::MultilineTextInput | AkRole::ComboBox => {
                    node.add_action(accesskit::Action::Focus);
                    node.add_action(accesskit::Action::SetValue);
                }
                AkRole::Slider => {
                    node.add_action(accesskit::Action::Focus);
                    node.add_action(accesskit::Action::Increment);
                    node.add_action(accesskit::Action::Decrement);
                    node.add_action(accesskit::Action::SetValue);
                }
                _ => {}
            }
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

/// Convert `UnifiedUiEngine::accessibility_tree()` snapshots directly into an `accesskit::TreeUpdate` (`DESK-03`, `M8.1`).
pub fn build_accesskit_update_from_core(
    root_id: u64,
    focus_id: u64,
    nodes: &[CoreAccessibleNode],
) -> TreeUpdate {
    let infos: Vec<AccessibleNodeInfo> = nodes
        .iter()
        .map(|n| AccessibleNodeInfo {
            id: n.id,
            role: n.role.clone(),
            label: n.label.clone(),
            bounds: n.bounds,
            disabled: n.disabled,
            value_num: n.value_num,
            children: n.children.clone(),
        })
        .collect();
    build_accesskit_update(root_id, focus_id, &infos)
}

fn map_cursor_icon(name: &str) -> CursorIcon {
    match name {
        "pointer" | "hand" => CursorIcon::Pointer,
        "text" | "ibeam" => CursorIcon::Text,
        "ew-resize" | "col-resize" => CursorIcon::EwResize,
        "ns-resize" | "row-resize" => CursorIcon::NsResize,
        "grab" => CursorIcon::Grab,
        "grabbing" => CursorIcon::Grabbing,
        "crosshair" => CursorIcon::Crosshair,
        "not-allowed" => CursorIcon::NotAllowed,
        "move" => CursorIcon::Move,
        _ => CursorIcon::Default,
    }
}

fn map_winit_key(event: &KeyEvent, modifiers: KeyModifiers) -> UiKeyEvent {
    let key_str = match &event.logical_key {
        Key::Named(NamedKey::Enter) => "Enter".to_string(),
        Key::Named(NamedKey::Escape) => "Escape".to_string(),
        Key::Named(NamedKey::Tab) => "Tab".to_string(),
        Key::Named(NamedKey::Backspace) => "Backspace".to_string(),
        Key::Named(NamedKey::Delete) => "Delete".to_string(),
        Key::Named(NamedKey::ArrowUp) => "ArrowUp".to_string(),
        Key::Named(NamedKey::ArrowDown) => "ArrowDown".to_string(),
        Key::Named(NamedKey::ArrowLeft) => "ArrowLeft".to_string(),
        Key::Named(NamedKey::ArrowRight) => "ArrowRight".to_string(),
        Key::Named(NamedKey::Home) => "Home".to_string(),
        Key::Named(NamedKey::End) => "End".to_string(),
        Key::Named(NamedKey::PageUp) => "PageUp".to_string(),
        Key::Named(NamedKey::PageDown) => "PageDown".to_string(),
        Key::Named(NamedKey::Space) => "Space".to_string(),
        Key::Named(NamedKey::Shift) => "Shift".to_string(),
        Key::Named(NamedKey::Control) => "Control".to_string(),
        Key::Named(NamedKey::Alt) => "Alt".to_string(),
        Key::Named(NamedKey::Super) => "Super".to_string(),
        Key::Named(NamedKey::Meta) => "Meta".to_string(),
        Key::Named(NamedKey::F1) => "F1".to_string(),
        Key::Named(NamedKey::F2) => "F2".to_string(),
        Key::Named(NamedKey::F3) => "F3".to_string(),
        Key::Named(NamedKey::F4) => "F4".to_string(),
        Key::Named(NamedKey::F5) => "F5".to_string(),
        Key::Named(NamedKey::F6) => "F6".to_string(),
        Key::Named(NamedKey::F7) => "F7".to_string(),
        Key::Named(NamedKey::F8) => "F8".to_string(),
        Key::Named(NamedKey::F9) => "F9".to_string(),
        Key::Named(NamedKey::F10) => "F10".to_string(),
        Key::Named(NamedKey::F11) => "F11".to_string(),
        Key::Named(NamedKey::F12) => "F12".to_string(),
        Key::Character(s) => s.to_string(),
        other => format!("{other:?}"),
    };
    let physical_key = match event.physical_key {
        PhysicalKey::Code(code) => Some(format!("{code:?}")),
        PhysicalKey::Unidentified(_) => None,
    };
    let text = if event.state == ElementState::Pressed
        && !modifiers.ctrl
        && !modifiers.alt
        && !modifiers.meta
    {
        event
            .text
            .as_ref()
            .map(|t| t.to_string())
            .filter(|t| !t.is_empty() && !t.chars().all(|c| c.is_control()))
    } else {
        None
    };
    UiKeyEvent {
        key: key_str,
        physical_key,
        pressed: event.state == ElementState::Pressed,
        repeat: event.repeat,
        modifiers,
        text,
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

/// Callback interface for a standalone `winit 0.30` + `wgpu 24` Axiom UI application (`M3`, `M8.1`).
pub trait StandaloneUiApp {
    fn title(&self) -> &str;
    fn initial_size(&self) -> (u32, u32) {
        (1120, 720)
    }
    /// Optional secondary windows `(title, logical_w, logical_h)` for multi-window hosts (`P1.12`).
    fn secondary_windows(&self) -> Vec<(String, u32, u32)> {
        Vec::new()
    }
    /// Return `true` when animating or dirty; when `false`, the desktop runner sleeps in `ControlFlow::Wait` (`M8.1`).
    fn needs_redraw(&self) -> bool {
        false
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
    /// Full pointer button callback supporting Left, Right, and Middle mouse buttons (`M8.1`).
    fn on_window_pointer_button(
        &mut self,
        surface_id: u64,
        button: PointerButton,
        pressed: bool,
        x: f32,
        y: f32,
    ) {
        if button == PointerButton::Left {
            if pressed {
                self.on_window_pointer_down(surface_id, x, y);
            } else {
                self.on_window_pointer_up(surface_id, x, y);
            }
        }
    }
    /// Mouse wheel / trackpad 2D scroll callback in logical pixels (`M8.1`).
    fn on_window_wheel(&mut self, _surface_id: u64, _dx: f32, _dy: f32, _x: f32, _y: f32) {}
    /// Full keyboard event callback with modifiers & printable text (`M8.1`).
    fn on_window_key(&mut self, _surface_id: u64, _key: &UiKeyEvent) {}
    /// Modifier key state change notification (`N14`).
    fn on_window_modifiers(&mut self, _surface_id: u64, _modifiers: KeyModifiers) {}
    /// OS drag-and-drop file hover callback (`M8.1`).
    fn on_file_hovered(&mut self, _surface_id: u64, _path: Option<&Path>) {}
    /// OS drag-and-drop file dropped callback (`M8.1`).
    fn on_file_dropped(&mut self, _surface_id: u64, _path: &Path) {}
    /// Desired OS cursor icon name for `surface_id` (`"default"`, `"pointer"`, `"text"`, `"ew-resize"`, ...).
    fn cursor_icon(&self, _surface_id: u64) -> &'static str {
        "default"
    }
    /// Real measured per-frame timing & DPI metrics (`M8.1`).
    fn on_frame_metrics(&mut self, _surface_id: u64, _metrics: FrameMetrics) {}
    /// Dynamic child windows requested by the application at runtime (`M8.1`).
    fn take_pending_windows(&mut self) -> Vec<(String, u32, u32)> {
        Vec::new()
    }
    /// Surface IDs requested to be closed dynamically at runtime (`M8.1`).
    fn take_close_windows(&mut self) -> Vec<u64> {
        Vec::new()
    }
    /// Delivered on OS window focus loss so active pointer captures and IME preedit cancel cleanly (`P1.12`).
    fn on_pointer_cancel(&mut self, _surface_id: u64) {}
    fn on_dpi_changed(&mut self, _surface_id: u64, _new_dpi: f32) {}
    fn on_nav(&mut self, _nav: UiNavEvent) {}
    fn on_ime_enabled(&mut self, _surface_id: u64, _enabled: bool) {}
    fn on_ime_preedit(&mut self, _surface_id: u64, _text: &str, _cursor: Option<(usize, usize)>) {}
    fn on_ime_commit(&mut self, _text: &str) {}
    /// Multi-window surface-aware IME commit (`M8.5`); defaults to `on_ime_commit` for backward compatibility.
    fn on_ime_commit_on_surface(&mut self, _surface_id: u64, text: &str) {
        self.on_ime_commit(text);
    }
    /// Optional logical caret/input rect used to position OS IME candidate windows (`P1.12`).
    fn ime_cursor_area(&self, _surface_id: u64) -> Option<Rect> {
        None
    }
    /// Optional AccessKit action handler wired to native `accesskit_winit::Adapter` (`DESK-03`, `M8.5`).
    fn on_accesskit_action(&mut self, _surface_id: u64, _req: accesskit::ActionRequest) {}
    /// Export the current AccessKit semantic tree for `surface_id` (queried lazily only when an OS client attaches, `M8.5`).
    fn build_accessibility_tree(&self, _surface_id: u64) -> TreeUpdate {
        let root_id = AkNodeId(1);
        let mut root = AkNode::new(AkRole::Window);
        root.set_label(self.title().to_string());
        TreeUpdate {
            nodes: vec![(root_id, root)],
            tree: Some(AkTree::new(root_id)),
            focus: root_id,
        }
    }
    /// Optional scheduled wake interval (e.g. throttled `on_tick_hz`) so apps sleep via `ControlFlow::WaitUntil` instead of polling (`M8.5`).
    fn next_redraw_after(&self) -> Option<Duration> {
        None
    }
    /// Non-silent error hook invoked whenever native `wgpu` rendering fails (`M8.5`).
    fn on_render_error(&mut self, surface_id: u64, message: &str) {
        eprintln!("[axiom-ui-platform] render error on surface {surface_id}: {message}");
    }
    /// Optional hook called when a window's `AxiomWgpuRenderer` is initialized or recreated (`M8.2`).
    /// Allows registering custom WGSL materials or external `RenderTexture`s on live desktop windows.
    fn on_renderer_ready(
        &mut self,
        _surface_id: u64,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _renderer: &mut AxiomWgpuRenderer,
    ) {
    }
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
    accesskit: accesskit_winit::Adapter,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: AxiomWgpuRenderer,
    fonts: FontSystem,
    dpi: f32,
    cursor_logical: [f32; 2],
    modifiers: KeyModifiers,
    ime: ImeState,
    focused: bool,
    last_cursor: CursorIcon,
    last_frame_instant: Instant,
    smoothed_fps: f32,
    frame_index: u64,
}

struct WinitRunner<A: StandaloneUiApp> {
    app: A,
    proxy: EventLoopProxy<accesskit_winit::Event>,
    windows: IndexMap<WindowId, WindowGpu>,
    next_surface_id: u64,
    smoke_frames: Option<u32>,
    frames_rendered: u32,
    next_wake_at: Option<Instant>,
}

impl<A: StandaloneUiApp> WinitRunner<A> {
    fn create_window_gpu(
        event_loop: &ActiveEventLoop,
        proxy: &EventLoopProxy<accesskit_winit::Event>,
        title: &str,
        w: u32,
        h: u32,
        visible: bool,
        surface_id: u64,
    ) -> (WindowId, WindowGpu) {
        // AccessKit requires creating the adapter while the window is initially hidden, then showing it.
        let attrs = WindowAttributes::default()
            .with_title(title)
            .with_inner_size(LogicalSize::new(w as f64, h as f64))
            .with_visible(false);
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("create winit window"),
        );
        let accesskit = accesskit_winit::Adapter::with_event_loop_proxy(&window, proxy.clone());
        if visible {
            window.set_visible(true);
        }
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
                accesskit,
                surface,
                device,
                queue,
                config,
                renderer,
                fonts: FontSystem::with_system_defaults(),
                dpi,
                cursor_logical: [0.0, 0.0],
                modifiers: KeyModifiers::default(),
                ime: ImeState::default(),
                focused: true,
                last_cursor: CursorIcon::Default,
                last_frame_instant: Instant::now(),
                smoothed_fps: 60.0,
                frame_index: 0,
            },
        )
    }
}

impl<A: StandaloneUiApp> ApplicationHandler<accesskit_winit::Event> for WinitRunner<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.windows.is_empty() {
            return;
        }
        let visible = self.smoke_frames.is_none();
        let (w, h) = self.app.initial_size();
        let sid = self.next_surface_id;
        self.next_surface_id += 1;
        let (wid, mut gpu) = Self::create_window_gpu(
            event_loop,
            &self.proxy,
            self.app.title(),
            w,
            h,
            visible,
            sid,
        );
        self.app
            .on_renderer_ready(sid, &gpu.device, &gpu.queue, &mut gpu.renderer);
        gpu.window.request_redraw();
        self.windows.insert(wid, gpu);

        for (stitle, sw, sh) in self.app.secondary_windows() {
            let sid2 = self.next_surface_id;
            self.next_surface_id += 1;
            let (wid2, mut gpu2) =
                Self::create_window_gpu(event_loop, &self.proxy, &stitle, sw, sh, visible, sid2);
            self.app
                .on_renderer_ready(sid2, &gpu2.device, &gpu2.queue, &mut gpu2.renderer);
            gpu2.window.request_redraw();
            self.windows.insert(wid2, gpu2);
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: accesskit_winit::Event) {
        let Some(win) = self.windows.get_mut(&event.window_id) else {
            return;
        };
        let sid = win.surface_id;
        match event.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                win.accesskit
                    .update_if_active(|| self.app.build_accessibility_tree(sid));
            }
            accesskit_winit::WindowEvent::ActionRequested(req) => {
                self.app.on_accesskit_action(sid, req);
                win.window.request_redraw();
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(win) = self.windows.get_mut(&id) {
            win.accesskit.process_event(&win.window, &event);
        }
        let mut request_redraw = false;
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
                    request_redraw = true;
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.dpi = scale_factor as f32;
                    self.app.on_dpi_changed(win.surface_id, win.dpi);
                    request_redraw = true;
                }
            }
            WindowEvent::Resized(new_size) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.config.width = new_size.width.max(1);
                    win.config.height = new_size.height.max(1);
                    win.surface.configure(&win.device, &win.config);
                    request_redraw = true;
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    let s = mods.state();
                    win.modifiers = KeyModifiers {
                        ctrl: s.control_key(),
                        shift: s.shift_key(),
                        alt: s.alt_key(),
                        meta: s.super_key(),
                    };
                    let sid = win.surface_id;
                    let m = win.modifiers;
                    self.app.on_window_modifiers(sid, m);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.cursor_logical = [
                        position.x as f32 / win.dpi.max(0.5),
                        position.y as f32 / win.dpi.max(0.5),
                    ];
                    let [x, y] = win.cursor_logical;
                    let sid = win.surface_id;
                    self.app.on_window_pointer_move(sid, x, y);
                    let wanted = map_cursor_icon(self.app.cursor_icon(sid));
                    if wanted != win.last_cursor {
                        win.last_cursor = wanted;
                        win.window.set_cursor(wanted);
                    }
                    request_redraw = true;
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(win) = self.windows.get(&id) {
                    let [x, y] = win.cursor_logical;
                    let sid = win.surface_id;
                    let btn = match button {
                        MouseButton::Left => Some(PointerButton::Left),
                        MouseButton::Right => Some(PointerButton::Right),
                        MouseButton::Middle => Some(PointerButton::Middle),
                        // `PointerButton` has no names for side buttons. A release without a name
                        // would end what the other buttons hold.
                        _ => None,
                    };
                    if let Some(btn) = btn {
                        self.app.on_window_pointer_button(
                            sid,
                            btn,
                            state == ElementState::Pressed,
                            x,
                            y,
                        );
                        request_redraw = true;
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(win) = self.windows.get(&id) {
                    let (dx, dy) = match delta {
                        MouseScrollDelta::LineDelta(lx, ly) => (lx * 32.0, ly * 32.0),
                        MouseScrollDelta::PixelDelta(p) => {
                            (p.x as f32 / win.dpi.max(0.5), p.y as f32 / win.dpi.max(0.5))
                        }
                    };
                    let [x, y] = win.cursor_logical;
                    self.app.on_window_wheel(win.surface_id, dx, dy, x, y);
                    request_redraw = true;
                }
            }
            WindowEvent::HoveredFile(path) => {
                if let Some(win) = self.windows.get(&id) {
                    self.app.on_file_hovered(win.surface_id, Some(&path));
                    request_redraw = true;
                }
            }
            WindowEvent::HoveredFileCancelled => {
                if let Some(win) = self.windows.get(&id) {
                    self.app.on_file_hovered(win.surface_id, None);
                    request_redraw = true;
                }
            }
            WindowEvent::DroppedFile(path) => {
                if let Some(win) = self.windows.get(&id) {
                    self.app.on_file_dropped(win.surface_id, &path);
                    request_redraw = true;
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
                                self.app.on_ime_commit_on_surface(sid, &c);
                            }
                        }
                    }
                    request_redraw = true;
                }
            }
            WindowEvent::KeyboardInput { ref event, .. } => {
                if let Some(win) = self.windows.get(&id) {
                    let sid = win.surface_id;
                    let mods = win.modifiers;
                    let ui_key = map_winit_key(event, mods);
                    self.app.on_window_key(sid, &ui_key);

                    if event.state == ElementState::Pressed {
                        let nav = match &event.logical_key {
                            Key::Named(NamedKey::ArrowUp) => Some(UiNavEvent::Up),
                            Key::Named(NamedKey::ArrowDown) => Some(UiNavEvent::Down),
                            Key::Named(NamedKey::ArrowLeft) => Some(UiNavEvent::Left),
                            Key::Named(NamedKey::ArrowRight) => Some(UiNavEvent::Right),
                            Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space) => {
                                Some(UiNavEvent::Confirm)
                            }
                            Key::Named(NamedKey::Escape) => Some(UiNavEvent::Cancel),
                            Key::Named(NamedKey::Tab) => Some(if mods.shift {
                                UiNavEvent::TabPrev
                            } else {
                                UiNavEvent::TabNext
                            }),
                            _ => None,
                        };
                        if let Some(n) = nav {
                            self.app.on_nav(n);
                        }
                    }
                    request_redraw = true;
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_window(event_loop, id);
            }
            _ => {}
        }

        if request_redraw {
            if let Some(win) = self.windows.get(&id) {
                win.window.request_redraw();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Dynamic window creation & closure (`M8.1`)
        let visible = self.smoke_frames.is_none();
        for (title, w, h) in self.app.take_pending_windows() {
            let sid = self.next_surface_id;
            self.next_surface_id += 1;
            let (wid, mut gpu) =
                Self::create_window_gpu(event_loop, &self.proxy, &title, w, h, visible, sid);
            self.app
                .on_renderer_ready(sid, &gpu.device, &gpu.queue, &mut gpu.renderer);
            gpu.window.request_redraw();
            self.windows.insert(wid, gpu);
        }
        let close_ids = self.app.take_close_windows();
        if !close_ids.is_empty() {
            self.windows
                .retain(|_, w| !close_ids.contains(&w.surface_id));
            if self.windows.is_empty() {
                event_loop.exit();
                return;
            }
        }

        if self.smoke_frames.is_some() {
            event_loop.set_control_flow(ControlFlow::Poll);
            let ids: Vec<WindowId> = self.windows.keys().copied().collect();
            for wid in ids {
                self.render_window(event_loop, wid);
            }
        } else if self.app.needs_redraw() {
            self.next_wake_at = None;
            event_loop.set_control_flow(ControlFlow::Poll);
            for win in self.windows.values() {
                win.window.request_redraw();
            }
        } else if let Some(interval) = self.app.next_redraw_after() {
            let now = Instant::now();
            let due = self.next_wake_at.get_or_insert(now + interval);
            if now >= *due {
                *due = now + interval;
                for win in self.windows.values() {
                    win.window.request_redraw();
                }
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(*due));
        } else {
            self.next_wake_at = None;
            // Idle desktop efficiency: sleep until OS input/event arrives (`M8.1`)!
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

impl<A: StandaloneUiApp> WinitRunner<A> {
    fn render_window(&mut self, event_loop: &ActiveEventLoop, id: WindowId) {
        let Some(win) = self.windows.get_mut(&id) else {
            return;
        };
        let now = Instant::now();
        let dt_ms = (now
            .saturating_duration_since(win.last_frame_instant)
            .as_secs_f32()
            * 1000.0)
            .clamp(0.1, 1000.0);
        win.last_frame_instant = now;
        let inst_fps = (1000.0 / dt_ms).clamp(1.0, 1000.0);
        win.smoothed_fps = if win.frame_index == 0 {
            inst_fps
        } else {
            win.smoothed_fps * 0.85 + inst_fps * 0.15
        };
        win.frame_index += 1;
        let metrics = FrameMetrics {
            fps: win.smoothed_fps,
            frame_time_ms: dt_ms,
            dpi_scale: win.dpi,
            frame_index: win.frame_index,
        };
        self.app.on_frame_metrics(win.surface_id, metrics);

        let logical_w = win.config.width as f32 / win.dpi.max(0.5);
        let logical_h = win.config.height as f32 / win.dpi.max(0.5);
        let dl = self
            .app
            .build_window_display_list(win.surface_id, logical_w, logical_h);

        match win.surface.get_current_texture() {
            Ok(frame) => {
                let vp = UiViewport::full(win.config.width, win.config.height, win.dpi);
                let sid = win.surface_id;
                let render_res = win.renderer.render_to_texture(
                    &win.device,
                    &win.queue,
                    &frame.texture,
                    vp,
                    &dl,
                    &win.fonts,
                    Some(Color::rgb(16, 19, 25)),
                );
                if let Err(err) = render_res {
                    self.app.on_render_error(sid, &err.to_string());
                } else {
                    frame.present();
                    self.frames_rendered += 1;
                    win.accesskit
                        .update_if_active(|| self.app.build_accessibility_tree(sid));
                }
                if let Some(limit) = self.smoke_frames {
                    if self.frames_rendered >= limit {
                        event_loop.exit();
                    }
                }
            }
            Err(wgpu::SurfaceError::Lost) => {
                win.surface.configure(&win.device, &win.config);
                win.renderer.on_device_recreated();
                win.window.request_redraw();
            }
            Err(wgpu::SurfaceError::Outdated) => {
                win.surface.configure(&win.device, &win.config);
                win.window.request_redraw();
            }
            Err(wgpu::SurfaceError::Timeout | wgpu::SurfaceError::Other) => {}
            Err(wgpu::SurfaceError::OutOfMemory) => {
                event_loop.exit();
            }
        }
    }
}

/// Run a standalone `winit 0.30` + `wgpu 24` desktop window without loading any game runtime (`ARCH-01`, `M3`, `M8.1`).
pub fn run_standalone_window<A: StandaloneUiApp>(
    app: A,
    smoke_frames: Option<u32>,
) -> anyhow::Result<()> {
    let event_loop = EventLoop::<accesskit_winit::Event>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    event_loop.set_control_flow(if smoke_frames.is_some() {
        ControlFlow::Poll
    } else {
        ControlFlow::Wait
    });
    let mut runner = WinitRunner {
        app,
        proxy,
        windows: IndexMap::new(),
        next_surface_id: 1,
        smoke_frames,
        frames_rendered: 0,
        next_wake_at: None,
    };
    event_loop.run_app(&mut runner)?;
    Ok(())
}
