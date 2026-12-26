//! # Axiom UI (`axiom-ui`)
//!
//! Unified, AI-first, retained-mode, GPU-accelerated UI Framework SDK for Rust.
//!
//! Supports three first-class execution modes from the **same** AUL source and application code:
//! 1. **Standalone Desktop (`App`)**: Native `winit 0.30` + `wgpu 24` window with on-demand redraw,
//!    DPI scaling, IME, OS clipboard (`arboard`), native file dialogs (`rfd`), AccessKit tree,
//!    and live measured `FrameMetrics`.
//! 2. **Embedded wgpu (`UiSession`)**: Overlay or composite directly onto any external `wgpu 24`
//!    render target (e.g. a 3D game engine or CAD viewport) with `LoadOp::Load` and external
//!    `RenderTexture` surfaces.
//! 3. **Headless / CI (`HeadlessApp`)**: Deterministic coordinate-only pointer, wheel, keyboard,
//!    shortcut, text, hot-patch, and hardware `wgpu 24` offscreen PNG readback testing.
//!
//! ## Quick Example
//! ```no_run
//! use axiom_ui::App;
//!
//! fn main() -> anyhow::Result<()> {
//!     App::new()
//!         .title("Settings")
//!         .size(640, 480)
//!         .load_aul(r#"
//! use Studio
//! Window #root "Settings":
//!   Column pad=16 gap=10 fill:
//!     Text "Application Settings" font=18 weight=700
//!     Input #name placeholder="Project name" <-> settings.name
//!     Toggle #mon "Enable monitoring" <-> settings.enabled
//!     Slider #interval min=1 max=60 <-> settings.interval
//!     Button #save "Save" -> save
//! "#)
//!         .state("settings.name", "Axiom Station")
//!         .state("settings.enabled", true)
//!         .state("settings.interval", 15.0)
//!         .command("save", |ctx| {
//!             let name = ctx.get_str("settings.name").unwrap_or_default();
//!             ctx.set("status", format!("Saved {name}"));
//!         })
//!         .run()
//! }
//! ```

use anyhow::{anyhow, Context, Result};
use indexmap::IndexMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(feature = "desktop")]
use std::time::Duration;

// ============================================================================
// Clean Public SDK Re-Exports (external apps only depend on `axiom-ui`!)
// ============================================================================

pub use axiom_ui_authoring::{
    compile_aul, compile_document, parse_aul, AiInspector, DocumentStore, WhyAspect,
};
pub use axiom_ui_core::{
    build_tooltip_display_list, ActionRef, ActiveDrag, Affine2D, AxisMapping, BlendMode, Catalog,
    Color, ColorProfile, CommandPermissions, CompositeChildLayer, Constraints, CoreAccessibleNode,
    CustomLayoutAlgorithm, DisplayCmd, DisplayList, DragDropEvent, DragPayload, DropShadow,
    FileDialogRequest, FillRule, FilterOp, FrameInputOutcome, GlyphItem, GradientStop,
    HeuristicTextMeasurer, Insets, KeyModifiers, LayoutNode, LayoutRegistry, LayoutStyle, Length,
    LinearGradient, MeshVertex, NineSlice, NineSliceCenter, NodeKindSpec, PaintFill, PointerButton,
    PropValue, Rect, ResourceHandle, Shape, SkinDef, SkinSlotDef, SourceSpan, StrokeStyle,
    TextAlign, TextMeasurer, TooltipOverlay, TypedValue, UiError, UiHitResult, UiKeyEvent,
    UnifiedFrameCounters, UnifiedUiEngine, ValueType, WidgetEventCtx, WidgetPaintCtx,
    WidgetPaintProvider, WidgetPaintRegistry, SCHEMA_VERSION,
};
#[cfg(feature = "desktop")]
pub use axiom_ui_platform::{
    accesskit, build_accesskit_update_from_core, run_standalone_window, ClipboardService,
    FileDialogService, FrameMetrics, StandaloneUiApp, UiNavEvent,
};
pub use axiom_ui_render::{
    validate_wgsl_material, AxiomWgpuRenderer, CpuImage, FontSystem, GpuFrameStats,
    HeadlessGpuContext, TextureFilter, UiViewport, DEFAULT_HOLO_MATERIAL_WGSL,
};

#[cfg(not(feature = "desktop"))]
mod embedded_platform_stubs {
    use std::path::PathBuf;

    /// Lightweight in-memory clipboard service used when compiled with `--no-default-features` (`G-14`, `B7`).
    #[derive(Debug, Default, Clone)]
    pub struct ClipboardService {
        text: String,
    }

    impl ClipboardService {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn new_memory_only() -> Self {
            Self::default()
        }

        pub fn get_text(&mut self) -> String {
            self.text.clone()
        }

        pub fn set_text(&mut self, text: String) -> Result<(), String> {
            self.text = text;
            Ok(())
        }
    }

    /// Lightweight mockable file dialog service used when compiled without `desktop` (`rfd`, `G-14`, `B7`).
    #[derive(Debug, Default, Clone)]
    pub struct FileDialogService {
        mock_queue: Vec<Option<PathBuf>>,
    }

    impl FileDialogService {
        pub fn native() -> Self {
            Self::default()
        }

        pub fn mock(paths: Vec<Option<PathBuf>>) -> Self {
            Self { mock_queue: paths }
        }

        pub fn push_mock_response(&mut self, path: Option<PathBuf>) {
            self.mock_queue.push(path);
        }

        pub fn pick_file(&mut self, _title: &str) -> Option<PathBuf> {
            if self.mock_queue.is_empty() {
                None
            } else {
                self.mock_queue.remove(0)
            }
        }

        pub fn pick_folder(&mut self, _title: &str) -> Option<PathBuf> {
            self.pick_file("")
        }

        pub fn save_file(&mut self, _title: &str, _default_name: Option<&str>) -> Option<PathBuf> {
            self.pick_file("")
        }
    }

    /// Live frame timing & DPI metrics (`G-14`, `B7`).
    #[derive(Debug, Clone, Copy)]
    pub struct FrameMetrics {
        pub fps: f32,
        pub frame_time_ms: f32,
        pub dpi_scale: f32,
        pub frame_index: u64,
    }
}

pub use axiom_ui_widgets::{
    register_standard_widgets, DockController, DockDragPreview, DockFloatingWindowLayout, DockNode,
    DockPaneMeta, DockSplitterLayout, DockTabGroupLayout, DockWorkspace, DropZone, FloatingPane,
    PathLayout, RadialLayout, SplitAxis,
};
#[cfg(not(feature = "desktop"))]
pub use embedded_platform_stubs::{ClipboardService, FileDialogService, FrameMetrics};
pub use indexmap;
pub use serde_json;
pub use wgpu;

// ============================================================================
// Ergonomic `IntoTypedValue` Conversions
// ============================================================================

pub trait IntoTypedValue {
    fn into_typed_value(self) -> TypedValue;
}

impl IntoTypedValue for TypedValue {
    fn into_typed_value(self) -> TypedValue {
        self
    }
}

impl IntoTypedValue for bool {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::Bool(self)
    }
}

impl IntoTypedValue for i32 {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::Int(self as i64)
    }
}

impl IntoTypedValue for i64 {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::Int(self)
    }
}

impl IntoTypedValue for usize {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::Int(self as i64)
    }
}

impl IntoTypedValue for f32 {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::Float(self as f64)
    }
}

impl IntoTypedValue for f64 {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::Float(self)
    }
}

impl IntoTypedValue for &str {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::String(self.to_string())
    }
}

impl IntoTypedValue for String {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::String(self)
    }
}

impl IntoTypedValue for Color {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::Color(self)
    }
}

impl IntoTypedValue for Vec<String> {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::List(self.into_iter().map(TypedValue::String).collect())
    }
}

impl IntoTypedValue for Vec<f32> {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::List(
            self.into_iter()
                .map(|v| TypedValue::Float(v as f64))
                .collect(),
        )
    }
}

impl IntoTypedValue for Vec<f64> {
    fn into_typed_value(self) -> TypedValue {
        TypedValue::List(self.into_iter().map(TypedValue::Float).collect())
    }
}

// ============================================================================
// Command, Tick & Event Callbacks
// ============================================================================

pub type CommandHandler = Box<dyn FnMut(&mut CommandCtx<'_>) + 'static>;
pub type StateChangeHandler = Box<dyn FnMut(&mut CommandCtx<'_>, &str, &TypedValue) + 'static>;
pub type TickHandler = Box<dyn FnMut(&mut CommandCtx<'_>, f64) + 'static>;
pub type FileDropHandler = Box<dyn FnMut(&mut CommandCtx<'_>, &Path) + 'static>;

/// Structured contract diagnostic produced when checking AUL `<->` / `@` bindings and
/// `-> command` references against Rust host state and command handlers (`M8.5`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractDiagnostic {
    pub severity: &'static str,
    pub code: &'static str,
    pub message: String,
    pub span: Option<SourceSpan>,
}

/// Mutable host context passed to `.command(...)`, `.on_state_change(...)`, `.on_tick(...)`,
/// and `.on_file_drop(...)` callbacks (`M8.2`, `M8.5`).
pub struct CommandCtx<'a> {
    pub action: ActionRef,
    engine: &'a mut UnifiedUiEngine,
    secondary_engines: &'a mut IndexMap<u64, UnifiedUiEngine>,
    store: &'a mut DocumentStore,
    state: &'a mut IndexMap<String, TypedValue>,
    clipboard: &'a mut ClipboardService,
    file_dialogs: &'a mut FileDialogService,
    metrics: FrameMetrics,
    pending_windows: &'a mut Vec<(String, u32, u32)>,
    close_windows: &'a mut Vec<u64>,
    tick_paused: &'a mut bool,
}

impl<'a> CommandCtx<'a> {
    pub fn get(&self, path: &str) -> Option<&TypedValue> {
        self.state.get(path)
    }

    pub fn get_str(&self, path: &str) -> Option<&str> {
        self.state.get(path).and_then(|v| match v {
            TypedValue::String(s) | TypedValue::Enum(s) => Some(s.as_str()),
            _ => None,
        })
    }

    pub fn get_f64(&self, path: &str) -> Option<f64> {
        self.state.get(path).and_then(TypedValue::as_f64)
    }

    pub fn get_i64(&self, path: &str) -> Option<i64> {
        self.state.get(path).and_then(|v| match v {
            TypedValue::Int(i) => Some(*i),
            TypedValue::Float(f) => Some(*f as i64),
            _ => None,
        })
    }

    pub fn get_bool(&self, path: &str) -> Option<bool> {
        self.state.get(path).and_then(|v| match v {
            TypedValue::Bool(b) => Some(*b),
            _ => None,
        })
    }

    /// Update a reactive host state value across primary and all secondary windows (immediately visible to `@path` / `<-> path`).
    pub fn set(&mut self, path: impl Into<String>, value: impl IntoTypedValue) {
        let key = path.into();
        let tv = value.into_typed_value();
        self.state.insert(key.clone(), tv.clone());
        let _ = self.engine.reactive.set_input(key.clone(), tv.clone());
        self.engine.sync_bound_resolved_prop(&key, &tv);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            let _ = eng.reactive.set_input(key.clone(), tv.clone());
            eng.sync_bound_resolved_prop(&key, &tv);
            eng.mark_dirty_paint();
        }
    }

    /// Incrementally append one item to a list binding in-place (`C1`, `G-10`).
    pub fn push_list_item(&mut self, path: &str, item: impl IntoTypedValue) -> usize {
        let tv = item.into_typed_value();
        let entry = self
            .state
            .entry(path.to_string())
            .or_insert_with(|| TypedValue::List(Vec::new()));
        if !matches!(entry, TypedValue::List(_)) {
            *entry = TypedValue::List(Vec::new());
        }
        if let TypedValue::List(v) = entry {
            v.push(tv.clone());
        }
        let len = self
            .engine
            .reactive
            .list_push(path, tv.clone())
            .unwrap_or(0);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            let _ = eng.reactive.list_push(path, tv.clone());
            eng.mark_dirty_paint();
        }
        len
    }

    /// Incrementally append multiple items to a list binding in-place (`C1`, `G-10`).
    pub fn extend_list(&mut self, path: &str, items: Vec<TypedValue>) -> usize {
        let entry = self
            .state
            .entry(path.to_string())
            .or_insert_with(|| TypedValue::List(Vec::new()));
        if !matches!(entry, TypedValue::List(_)) {
            *entry = TypedValue::List(Vec::new());
        }
        if let TypedValue::List(v) = entry {
            v.extend(items.iter().cloned());
        }
        let len = self
            .engine
            .reactive
            .list_extend(path, items.clone())
            .unwrap_or(0);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            let _ = eng.reactive.list_extend(path, items.clone());
            eng.mark_dirty_paint();
        }
        len
    }

    /// Incrementally splice a list binding in-place (`start`, `delete_count`, `insert` — `C1`, `G-10`).
    pub fn splice_list(
        &mut self,
        path: &str,
        start: usize,
        delete_count: usize,
        insert: Vec<TypedValue>,
    ) -> usize {
        let entry = self
            .state
            .entry(path.to_string())
            .or_insert_with(|| TypedValue::List(Vec::new()));
        if !matches!(entry, TypedValue::List(_)) {
            *entry = TypedValue::List(Vec::new());
        }
        if let TypedValue::List(v) = entry {
            let s = start.min(v.len());
            let e = s.saturating_add(delete_count).min(v.len());
            v.splice(s..e, insert.iter().cloned());
        }
        let len = self
            .engine
            .reactive
            .list_splice(path, start, delete_count, insert.clone())
            .unwrap_or(0);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            let _ = eng
                .reactive
                .list_splice(path, start, delete_count, insert.clone());
            eng.mark_dirty_paint();
        }
        len
    }

    /// Incrementally remove one item from a list binding in-place (`C1`, `G-10`).
    pub fn remove_list_item(&mut self, path: &str, index: usize) -> Option<TypedValue> {
        if let Some(TypedValue::List(v)) = self.state.get_mut(path) {
            if index < v.len() {
                v.remove(index);
            }
        }
        let out = self.engine.reactive.list_remove(path, index);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            let _ = eng.reactive.list_remove(path, index);
            eng.mark_dirty_paint();
        }
        out
    }

    /// Clear a list binding in-place (`C1`, `G-10`).
    pub fn clear_list(&mut self, path: &str) {
        if let Some(TypedValue::List(v)) = self.state.get_mut(path) {
            v.clear();
        }
        self.engine.reactive.list_clear(path);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            eng.reactive.list_clear(path);
            eng.mark_dirty_paint();
        }
    }

    /// Programmatically open a `ContextMenu` or `Popup` by author ID at `(x, y)` (`C7`, `N9`).
    pub fn open_context_menu(&mut self, author_id: &str, x: f32, y: f32) -> bool {
        self.engine.open_context_menu(author_id, x, y)
    }

    /// Programmatically scroll a `ScrollView` / `TableView` / `TreeView` (`N6`).
    pub fn scroll_to(&mut self, author_id: &str, x: f32, y: f32) -> bool {
        self.engine.scroll_to(author_id, x, y)
    }

    /// Let a text field start afresh because it now edits something else: its undo history,
    /// selection and scroll offsets are forgotten, its text stays (`G-92`).
    pub fn reset_edit_state(&mut self, author_id: &str) -> bool {
        self.engine.reset_edit_state(author_id)
    }

    /// Read private instance state from a widget by its AUL `#author_id` (e.g. `TextArea`'s `"cursor_line"`).
    pub fn widget_state(&self, author_id: &str, key: &str) -> Option<&TypedValue> {
        let id = self.engine.instance_id_by_author(author_id)?;
        self.engine.instances.state(&id)?.get(key)
    }

    /// Mutate private instance state on a widget by `#author_id`.
    pub fn set_widget_state(
        &mut self,
        author_id: &str,
        key: impl Into<String>,
        value: impl IntoTypedValue,
    ) {
        if let Some(id) = self.engine.instance_id_by_author(author_id) {
            if let Some(st) = self.engine.instances.state_mut(&id) {
                st.insert(key.into(), value.into_typed_value());
                self.engine.mark_dirty_paint();
            }
        }
    }

    /// Apply a live transactional AUL patch to the running UI tree (`PATCH-01`, `PATCH-02`).
    pub fn apply_patch_aul(&mut self, patch_src: &str) -> Result<(), UiError> {
        self.store.apply_patch_aul(patch_src)?;
        let compiled = compile_document(self.store.document(), &self.engine.catalog)?;
        let mut bind_paths = Vec::new();
        collect_bind_paths(&compiled.root, &mut bind_paths);
        for bp in &bind_paths {
            self.engine
                .reactive
                .authorize_writable_if_absent(bp.clone());
        }
        let _ = self.engine.update_template(compiled.clone())?;
        for eng in self.secondary_engines.values_mut() {
            for bp in &bind_paths {
                eng.reactive.authorize_writable_if_absent(bp.clone());
            }
            let _ = eng.update_template(compiled.clone())?;
        }
        Ok(())
    }

    pub fn open_window(&mut self, title: impl Into<String>, w: u32, h: u32) {
        self.pending_windows.push((title.into(), w, h));
    }

    pub fn close_window(&mut self, surface_id: u64) {
        self.close_windows.push(surface_id);
    }

    /// Pause or resume the scheduled `.on_tick` / `.on_tick_hz` timer (`M8.5`).
    pub fn set_tick_paused(&mut self, paused: bool) {
        *self.tick_paused = paused;
    }

    pub fn is_tick_paused(&self) -> bool {
        *self.tick_paused
    }

    pub fn metrics(&self) -> FrameMetrics {
        self.metrics
    }

    pub fn pick_file(&mut self, title: &str) -> Option<PathBuf> {
        self.file_dialogs.pick_file(title)
    }

    pub fn pick_folder(&mut self, title: &str) -> Option<PathBuf> {
        self.file_dialogs.pick_folder(title)
    }

    pub fn save_file(&mut self, title: &str, default_name: Option<&str>) -> Option<PathBuf> {
        self.file_dialogs.save_file(title, default_name)
    }

    pub fn clipboard_get(&mut self) -> String {
        self.clipboard.get_text()
    }

    pub fn clipboard_set(&mut self, text: impl Into<String>) {
        let s = text.into();
        let _ = self.clipboard.set_text(s.clone());
        self.engine.clipboard_text = s;
    }

    pub fn engine(&self) -> &UnifiedUiEngine {
        self.engine
    }
}

// ============================================================================
// App Builder (Standalone Desktop / Embedded Session / Headless CI)
// ============================================================================

struct PendingExternalRgba {
    handle: ResourceHandle,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// Unified declarative application builder (`M8.2`).
///
/// Build once and run as a native desktop window (`.run()`), embed inside an external `wgpu 24`
/// renderer (`.into_session()`), or drive deterministically in CI/tests (`.into_headless()`).
pub struct App {
    title: String,
    size: (u32, u32),
    color_profile: ColorProfile,
    doc_id: String,
    aul_source: Option<String>,
    secondary_windows: Vec<(String, u32, u32)>,
    custom_widgets: IndexMap<String, (NodeKindSpec, Arc<dyn WidgetPaintProvider>)>,
    custom_layouts: IndexMap<String, Arc<dyn CustomLayoutAlgorithm>>,
    skins: Vec<SkinDef>,
    materials: IndexMap<String, String>,
    external_rgba: Vec<PendingExternalRgba>,
    initial_state: IndexMap<String, TypedValue>,
    writable_types: IndexMap<String, Option<ValueType>>,
    commands: IndexMap<String, CommandHandler>,
    permissions: CommandPermissions,
    on_state_change: Option<StateChangeHandler>,
    on_tick: Option<TickHandler>,
    tick_interval_ms: Option<f64>,
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    on_file_drop: Option<FileDropHandler>,
    strict_contracts: bool,
    shared_fonts: Option<Arc<FontSystem>>,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub fn new() -> Self {
        Self {
            title: "Axiom UI Application".to_string(),
            size: (1120, 720),
            color_profile: ColorProfile::SrgbCompatibility,
            doc_id: "main".to_string(),
            aul_source: None,
            secondary_windows: Vec::new(),
            custom_widgets: IndexMap::new(),
            custom_layouts: IndexMap::new(),
            skins: Vec::new(),
            materials: IndexMap::new(),
            external_rgba: Vec::new(),
            initial_state: IndexMap::new(),
            writable_types: IndexMap::new(),
            commands: IndexMap::new(),
            permissions: CommandPermissions::default(),
            on_state_change: None,
            on_tick: None,
            tick_interval_ms: None,
            on_file_drop: None,
            strict_contracts: false,
            shared_fonts: None,
        }
    }

    /// Share a pre-loaded or host-built `Arc<FontSystem>` across sessions to avoid redundant disk
    /// font loading (`B6`, `G-20`).
    pub fn fonts(mut self, fonts: Arc<FontSystem>) -> Self {
        self.shared_fonts = Some(fonts);
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    pub fn size(mut self, width: u32, height: u32) -> Self {
        self.size = (width.max(160), height.max(120));
        self
    }

    pub fn color_profile(mut self, profile: ColorProfile) -> Self {
        self.color_profile = profile;
        self
    }

    /// Load an `.aul` file from disk.
    pub fn load(mut self, path: impl AsRef<Path>) -> Result<Self> {
        let p = path.as_ref();
        let src = std::fs::read_to_string(p)
            .with_context(|| format!("failed to read AUL file {}", p.display()))?;
        self.doc_id = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("main")
            .to_string();
        self.aul_source = Some(src);
        Ok(self)
    }

    /// Load AUL directly from an inline or `include_str!` string.
    pub fn load_aul(mut self, aul_src: impl Into<String>) -> Self {
        self.aul_source = Some(aul_src.into());
        self
    }

    /// Register a custom extensible widget (`WidgetPaintProvider`) that can be referenced directly in AUL!
    /// Automatically registers its `NodeKindSpec` in `Catalog` so no core changes are needed (`GRAM-03`, `INT-02`).
    pub fn register_widget(
        mut self,
        kind: impl Into<String>,
        provider: Arc<dyn WidgetPaintProvider>,
    ) -> Self {
        let k = kind.into();
        let spec = NodeKindSpec {
            kind: k.clone(),
            positional_prop: Some("text".into()),
            default_role: provider.accessible_role().map(String::from),
            is_container: false,
            supports_text: false,
            layout_algorithm: None,
        };
        self.custom_widgets.insert(k, (spec, provider));
        self
    }

    /// Register a custom container widget (`is_container = true`) with an optional layout algorithm (`M8.5`).
    pub fn register_container_widget(
        mut self,
        kind: impl Into<String>,
        layout_algorithm: Option<&str>,
        provider: Arc<dyn WidgetPaintProvider>,
    ) -> Self {
        let k = kind.into();
        let spec = NodeKindSpec {
            kind: k.clone(),
            positional_prop: Some("text".into()),
            default_role: provider.accessible_role().map(String::from),
            is_container: true,
            supports_text: false,
            layout_algorithm: layout_algorithm.map(String::from),
        };
        self.custom_widgets.insert(k, (spec, provider));
        self
    }

    /// Register a custom pluggable layout algorithm (e.g. `layout=my_grid`).
    pub fn register_layout(
        mut self,
        name: impl Into<String>,
        algo: Arc<dyn CustomLayoutAlgorithm>,
    ) -> Self {
        self.custom_layouts.insert(name.into(), algo);
        self
    }

    /// Register a declarative `SkinDef` usable via `skin="my_skin"` in AUL.
    pub fn register_skin(mut self, skin: SkinDef) -> Self {
        self.skins.push(skin);
        self
    }

    /// Register a custom `naga`-validated WGSL fragment shader material usable via `material="id"` in AUL.
    pub fn register_material(
        mut self,
        material_id: impl Into<String>,
        wgsl_src: impl Into<String>,
    ) -> Self {
        self.materials.insert(material_id.into(), wgsl_src.into());
        self
    }

    /// Attach an external RGBA render texture usable via `external_surface=<id>` in AUL (`REND-09`).
    pub fn external_surface_rgba(
        mut self,
        surface_id: u32,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Self {
        self.external_rgba.push(PendingExternalRgba {
            handle: ResourceHandle::new(surface_id.max(1), 1),
            width,
            height,
            rgba,
        });
        self
    }

    /// Set an initial reactive state value accessible from AUL `@path` / `<-> path`.
    pub fn state(mut self, path: impl Into<String>, value: impl IntoTypedValue) -> Self {
        self.initial_state
            .insert(path.into(), value.into_typed_value());
        self
    }

    /// Explicitly authorize a writable `<->` path with strict `ValueType` checking.
    pub fn writable(mut self, path: impl Into<String>, ty: ValueType) -> Self {
        self.writable_types.insert(path.into(), Some(ty));
        self
    }

    /// Register an action handler invoked when AUL emits `-> name` or `on <event>: emit name`
    /// (use `"*"` as wildcard catch-all; registered names are automatically permitted in
    /// `CommandPermissions`, `G-70`).
    pub fn command<F>(mut self, name: impl Into<String>, handler: F) -> Self
    where
        F: FnMut(&mut CommandCtx<'_>) + 'static,
    {
        self.commands.insert(name.into(), Box::new(handler));
        self
    }

    /// Explicitly authorize an authored `on <event>: emit <action>` command (`G-70`).
    pub fn allow_emit(mut self, action: impl Into<String>) -> Self {
        self.permissions.allow_emit(action);
        self
    }

    /// Authorize all authored `on <event>: emit <action>` commands (`G-70`).
    pub fn allow_all_emits(mut self) -> Self {
        self.permissions.allow_all_emits();
        self
    }

    /// Explicitly authorize an authored `on <event>: set <target> = <expr>` state write (`G-70`).
    pub fn allow_state_write(mut self, target: impl Into<String>) -> Self {
        self.permissions.allow_state_write(target);
        self
    }

    /// Authorize authored `request_capture` / `release_capture` behavior commands (`G-70`).
    pub fn allow_capture_control(mut self, allow: bool) -> Self {
        self.permissions.allow_capture_control = allow;
        self
    }

    /// Replace the initial `CommandPermissions` applied to the session's `UnifiedUiEngine` (`G-70`).
    pub fn permissions(mut self, permissions: CommandPermissions) -> Self {
        self.permissions = permissions;
        self
    }

    /// Register a callback fired whenever any `<->` binding commits a new value.
    pub fn on_state_change<F>(mut self, handler: F) -> Self
    where
        F: FnMut(&mut CommandCtx<'_>, &str, &TypedValue) + 'static,
    {
        self.on_state_change = Some(Box::new(handler));
        self
    }

    /// Register a per-frame tick hook (`dt_ms` elapsed milliseconds).
    pub fn on_tick<F>(mut self, handler: F) -> Self
    where
        F: FnMut(&mut CommandCtx<'_>, f64) + 'static,
    {
        self.on_tick = Some(Box::new(handler));
        self
    }

    /// Register a fixed-frequency tick hook (e.g. `60.0` Hz) using `ControlFlow::WaitUntil` instead of unthrottled polling (`M8.5`).
    pub fn on_tick_hz<F>(mut self, hz: f32, handler: F) -> Self
    where
        F: FnMut(&mut CommandCtx<'_>, f64) + 'static,
    {
        self.on_tick = Some(Box::new(handler));
        self.tick_interval_ms = Some(1000.0 / (hz.max(0.1) as f64));
        self
    }

    /// Fail fast in `into_session()` / `into_headless()` / `run()` if any AUL `-> action` lacks a registered `.command(...)` handler (`M8.5`).
    pub fn strict_contracts(mut self, strict: bool) -> Self {
        self.strict_contracts = strict;
        self
    }

    /// Register an OS drag-and-drop file handler.
    pub fn on_file_drop<F>(mut self, handler: F) -> Self
    where
        F: FnMut(&mut CommandCtx<'_>, &Path) + 'static,
    {
        self.on_file_drop = Some(Box::new(handler));
        self
    }

    /// Declare an initial secondary desktop window `(title, logical_w, logical_h)`.
    pub fn secondary_window(mut self, title: impl Into<String>, w: u32, h: u32) -> Self {
        self.secondary_windows.push((title.into(), w, h));
        self
    }

    /// Build an embeddable `UiSession` (for custom `wgpu 24` hosts / game engines).
    pub fn into_session(self) -> Result<UiSession> {
        let aul_src = self.aul_source.ok_or_else(|| {
            anyhow!("App requires `.load(path)` or `.load_aul(src)` before running")
        })?;

        let mut catalog = Catalog::standard();
        let mut widget_registry = WidgetPaintRegistry::new();
        register_standard_widgets(&mut widget_registry);
        for (kind, (spec, provider)) in self.custom_widgets {
            if catalog.node_kind(&kind).is_none() {
                catalog.register_node_kind(spec);
            }
            widget_registry.register(kind, provider);
        }

        let mut layout_registry = LayoutRegistry::new();
        layout_registry.register(
            "radial",
            Arc::new(RadialLayout {
                radius: 88.0,
                start_deg: -90.0,
            }),
        );
        layout_registry.register(
            "path",
            Arc::new(PathLayout {
                waypoints: vec![[24.0, 56.0], [180.0, 20.0], [336.0, 56.0]],
            }),
        );
        for (name, algo) in self.custom_layouts {
            layout_registry.register(name, algo);
        }

        let (doc, compiled) = compile_aul(self.doc_id, &aul_src, &catalog)
            .map_err(|e| anyhow!("AUL compile error: {e}"))?;
        let store = DocumentStore::from_document(doc, catalog.clone())
            .map_err(|e| anyhow!("DocumentStore init error: {e}"))?;

        let mut bind_paths = Vec::new();
        collect_bind_paths(&compiled.root, &mut bind_paths);

        let fonts = self
            .shared_fonts
            .unwrap_or_else(|| Arc::new(FontSystem::with_system_defaults()));
        let mut engine = UnifiedUiEngine::new(compiled, catalog, layout_registry, widget_registry)
            .map_err(|e| anyhow!("UnifiedUiEngine init error: {e}"))?;
        engine.set_text_measurer(Arc::clone(&fonts) as Arc<dyn TextMeasurer>);

        for skin in self.skins {
            engine.register_skin(skin);
        }

        // Apply configured `CommandPermissions` and auto-authorize all registered `.command(...)`
        // names (including `"*"` wildcard catch-all) so authored `on <event>: emit <cmd>` handlers
        // are accepted without manual boilerplate while unpermitted emits remain blocked (`G-70`).
        engine.permissions = self.permissions;
        for cmd_name in self.commands.keys() {
            engine.permissions.allow_emit(cmd_name.clone());
        }

        // Auto-authorize all `<->` bindings in the compiled AUL, preserving explicit typed rules!
        for path in bind_paths {
            if !self.writable_types.contains_key(&path) {
                engine.reactive.authorize_writable(&path);
            }
        }
        for (path, ty_opt) in self.writable_types {
            match ty_opt {
                Some(ty) => engine.reactive.authorize_writable_typed(path, ty),
                None => engine.reactive.authorize_writable(path),
            }
        }

        let mut state = self.initial_state;
        // Provide live system metrics defaults so AUL `@system.fps` / `@system.dpi` always resolve!
        state
            .entry("system.fps".into())
            .or_insert_with(|| TypedValue::String("60 FPS".into()));
        state
            .entry("system.dpi".into())
            .or_insert_with(|| TypedValue::String("100%".into()));
        state
            .entry("system.frame_ms".into())
            .or_insert_with(|| TypedValue::Float(16.6));

        for (k, v) in &state {
            let _ = engine.reactive.set_input(k.clone(), v.clone());
        }

        // Validate custom WGSL materials up-front via `naga` so bad shaders fail early!
        for (mid, wgsl) in &self.materials {
            validate_wgsl_material(wgsl)
                .map_err(|e| anyhow!("WGSL material '{mid}' validation failed: {e}"))?;
        }

        let diagnostics =
            collect_contract_diagnostics(&engine.template.root, &self.commands, &state);
        if self.strict_contracts {
            let errs: Vec<String> = diagnostics
                .iter()
                .filter(|d| d.severity == "error")
                .map(|d| match d.span {
                    Some(sp) => format!("{}:{} [{}] {}", sp.line, sp.col, d.code, d.message),
                    None => format!("[{}] {}", d.code, d.message),
                })
                .collect();
            if !errs.is_empty() {
                return Err(anyhow!(
                    "AUL/Rust contract validation failed:\n  - {}",
                    errs.join("\n  - ")
                ));
            }
        }

        for ext in &self.external_rgba {
            engine.set_texture_size(ext.handle.id, ext.width, ext.height);
        }

        Ok(UiSession {
            title: self.title,
            initial_size: self.size,
            color_profile: self.color_profile,
            secondary_windows: self.secondary_windows,
            engine,
            secondary_engines: IndexMap::new(),
            surface_cursors: IndexMap::new(),
            active_surface_id: 1,
            store,
            fonts,
            state,
            commands: self.commands,
            on_state_change: self.on_state_change,
            on_tick: self.on_tick,
            tick_interval_ms: self.tick_interval_ms,
            tick_accum_ms: 0.0,
            tick_paused: false,
            on_file_drop: self.on_file_drop,
            clipboard: ClipboardService::new(),
            file_dialogs: FileDialogService::native(),
            metrics: FrameMetrics {
                fps: 60.0,
                frame_time_ms: 16.6,
                dpi_scale: 1.0,
                frame_index: 0,
            },
            materials: self.materials,
            external_rgba: self.external_rgba,
            embedded_renderer: None,
            embedded_format: None,
            embedded_device: None,
            cursor_pos: [0.0, 0.0],
            now_ms: 0,
            pending_windows: Vec::new(),
            close_windows: Vec::new(),
            diagnostics,
            runtime_errors: Vec::new(),
        })
    }

    /// Build a deterministic `HeadlessApp` (memory clipboard + mockable file dialogs + offscreen GPU).
    pub fn into_headless(self) -> Result<HeadlessApp> {
        let mut session = self.into_session()?;
        session.clipboard = ClipboardService::new_memory_only();
        session.file_dialogs = FileDialogService::mock(Vec::new());
        Ok(HeadlessApp {
            session,
            gpu_ctx: None,
            last_size: None,
        })
    }

    /// Run as a native `winit 0.30` + `wgpu 24` standalone desktop application (`M8.2`).
    #[cfg(feature = "desktop")]
    pub fn run(self) -> Result<()> {
        let session = self.into_session()?;
        run_standalone_window(session, None)
    }

    /// Run a bounded standalone window smoke test rendering `frames` GPU frames and exiting cleanly.
    #[cfg(feature = "desktop")]
    pub fn run_smoke(self, frames: u32) -> Result<()> {
        let session = self.into_session()?;
        run_standalone_window(session, Some(frames))
    }
}

fn collect_bind_paths(node: &axiom_ui_core::IrNode, out: &mut Vec<String>) {
    if let Some(b) = &node.bind {
        out.push(b.clone());
    }
    if let Some(PropValue::WritableBinding(b)) = &node.positional {
        out.push(b.clone());
    }
    for pv in node.props.values() {
        if let PropValue::WritableBinding(b) = pv {
            out.push(b.clone());
        }
    }
    for sr in &node.states {
        for pv in sr.props.values() {
            if let PropValue::WritableBinding(b) = pv {
                out.push(b.clone());
            }
        }
    }
    for ch in &node.children {
        collect_bind_paths(ch, out);
    }
}

fn collect_contract_diagnostics(
    node: &axiom_ui_core::IrNode,
    commands: &IndexMap<String, CommandHandler>,
    state: &IndexMap<String, TypedValue>,
) -> Vec<ContractDiagnostic> {
    let mut out = Vec::new();
    let has_wildcard = commands.contains_key("*");
    collect_contract_diagnostics_rec(node, commands, has_wildcard, state, &mut out);
    out
}

fn collect_contract_diagnostics_rec(
    node: &axiom_ui_core::IrNode,
    commands: &IndexMap<String, CommandHandler>,
    has_wildcard: bool,
    state: &IndexMap<String, TypedValue>,
    out: &mut Vec<ContractDiagnostic>,
) {
    if let Some(act) = &node.action {
        if !has_wildcard && !commands.contains_key(&act.name) {
            out.push(ContractDiagnostic {
                severity: "error",
                code: "unregistered_command",
                message: format!(
                    "node '{}' references unregistered command '-> {}'",
                    node.id.as_deref().unwrap_or(&node.kind),
                    act.name
                ),
                span: node.span,
            });
        }
    }
    if let Some(bind) = &node.bind {
        if !bind.starts_with("system.") && !state.contains_key(bind) {
            out.push(ContractDiagnostic {
                severity: "warning",
                code: "undeclared_binding",
                message: format!(
                    "node '{}' binds '<-> {}' which has no initial `.state(...)` value",
                    node.id.as_deref().unwrap_or(&node.kind),
                    bind
                ),
                span: node.span,
            });
        }
    }
    if let Some(PropValue::Binding(path)) = &node.positional {
        if !path.starts_with("system.") && !state.contains_key(path) {
            out.push(ContractDiagnostic {
                severity: "warning",
                code: "undeclared_binding",
                message: format!(
                    "node '{}' positional argument reads '@{path}' which has no initial `.state(...)` value",
                    node.id.as_deref().unwrap_or(&node.kind),
                ),
                span: node.span,
            });
        }
    }
    for (prop_k, prop_v) in &node.props {
        if let PropValue::Binding(path) = prop_v {
            if !path.starts_with("system.") && !state.contains_key(path) {
                out.push(ContractDiagnostic {
                    severity: "warning",
                    code: "undeclared_binding",
                    message: format!(
                        "node '{}' property '{prop_k}' reads '@{path}' which has no initial `.state(...)` value",
                        node.id.as_deref().unwrap_or(&node.kind),
                    ),
                    span: node.span,
                });
            }
        }
    }
    for ch in &node.children {
        collect_contract_diagnostics_rec(ch, commands, has_wildcard, state, out);
    }
}

// ============================================================================
// UiSession — Embeddable wgpu 24 Session & StandaloneUiApp Runtime
// ============================================================================

/// Retained UI runtime session usable either standalone (via `App::run`) or embedded inside any
/// external `wgpu 24` host (`render_to_texture` with `LoadOp::Load` support).
pub struct UiSession {
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    title: String,
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    initial_size: (u32, u32),
    color_profile: ColorProfile,
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    secondary_windows: Vec<(String, u32, u32)>,
    pub engine: UnifiedUiEngine,
    secondary_engines: IndexMap<u64, UnifiedUiEngine>,
    surface_cursors: IndexMap<u64, [f32; 2]>,
    active_surface_id: u64,
    pub store: DocumentStore,
    pub fonts: Arc<FontSystem>,
    state: IndexMap<String, TypedValue>,
    commands: IndexMap<String, CommandHandler>,
    on_state_change: Option<StateChangeHandler>,
    on_tick: Option<TickHandler>,
    tick_interval_ms: Option<f64>,
    tick_accum_ms: f64,
    tick_paused: bool,
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    on_file_drop: Option<FileDropHandler>,
    pub clipboard: ClipboardService,
    pub file_dialogs: FileDialogService,
    metrics: FrameMetrics,
    materials: IndexMap<String, String>,
    external_rgba: Vec<PendingExternalRgba>,
    embedded_renderer: Option<AxiomWgpuRenderer>,
    embedded_format: Option<wgpu::TextureFormat>,
    embedded_device: Option<wgpu::Device>,
    cursor_pos: [f32; 2],
    now_ms: u64,
    pending_windows: Vec<(String, u32, u32)>,
    close_windows: Vec<u64>,
    diagnostics: Vec<ContractDiagnostic>,
    runtime_errors: Vec<String>,
}

impl UiSession {
    /// Ensure an isolated per-window `UnifiedUiEngine` exists for `surface_id` (`M8.5` multi-window isolation).
    fn ensure_surface_engine(&mut self, surface_id: u64) -> &mut UnifiedUiEngine {
        if surface_id <= 1 {
            return &mut self.engine;
        }
        if !self.secondary_engines.contains_key(&surface_id) {
            let mut eng = UnifiedUiEngine::new(
                self.engine.template.clone(),
                self.engine.catalog.clone(),
                self.engine.layout_registry.clone(),
                self.engine.widget_registry.clone(),
            )
            .expect("create secondary window UnifiedUiEngine");
            eng.set_text_measurer(Arc::clone(&self.fonts) as Arc<dyn TextMeasurer>);
            eng.skins = self.engine.skins.clone();
            eng.permissions = self.engine.permissions.clone();
            eng.suppress_tooltip_overlay = self.engine.suppress_tooltip_overlay;
            for (&tex_id, &(tw, th)) in self.engine.texture_sizes() {
                eng.set_texture_size(tex_id, tw, th);
            }
            eng.reactive
                .copy_writable_authorizations_from(&self.engine.reactive);
            let mut bind_paths = Vec::new();
            collect_bind_paths(&eng.template.root, &mut bind_paths);
            for bp in bind_paths {
                eng.reactive.authorize_writable_if_absent(&bp);
            }
            for (k, v) in &self.state {
                let _ = eng.reactive.set_input(k.clone(), v.clone());
            }
            self.secondary_engines.insert(surface_id, eng);
        }
        self.secondary_engines
            .get_mut(&surface_id)
            .expect("secondary engine inserted")
    }

    fn engine_for_surface(&self, surface_id: u64) -> &UnifiedUiEngine {
        if surface_id <= 1 {
            &self.engine
        } else {
            self.secondary_engines
                .get(&surface_id)
                .unwrap_or(&self.engine)
        }
    }

    /// Structured AUL <-> Rust contract diagnostics from load/patch (`M8.5`).
    pub fn diagnostics(&self) -> &[ContractDiagnostic] {
        &self.diagnostics
    }

    /// Runtime errors recorded instead of silently discarded (unregistered commands, rejected writes, render failures, `M8.5`).
    pub fn runtime_errors(&self) -> &[String] {
        &self.runtime_errors
    }

    pub fn clear_runtime_errors(&mut self) {
        self.runtime_errors.clear();
    }

    pub fn set_tick_paused(&mut self, paused: bool) {
        self.tick_paused = paused;
    }

    /// Update a host reactive state value across primary and all secondary window engines.
    pub fn set_state(&mut self, path: impl Into<String>, value: impl IntoTypedValue) {
        let key = path.into();
        let tv = value.into_typed_value();
        self.state.insert(key.clone(), tv.clone());
        let _ = self.engine.reactive.set_input(key.clone(), tv.clone());
        self.engine.sync_bound_resolved_prop(&key, &tv);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            let _ = eng.reactive.set_input(key.clone(), tv.clone());
            eng.sync_bound_resolved_prop(&key, &tv);
            eng.mark_dirty_paint();
        }
    }

    /// Record a texture's dimensions `(width, height)` in texels on all surfaces so `Image`
    /// widgets can compute exact `fit="contain"` and `fit="cover"` aspect ratios (`G-80`).
    pub fn set_texture_size(&mut self, texture_id: u32, width: u32, height: u32) {
        self.engine.set_texture_size(texture_id, width, height);
        for eng in self.secondary_engines.values_mut() {
            eng.set_texture_size(texture_id, width, height);
        }
    }

    /// Remove cached texel dimensions for a released texture ID across all surfaces.
    pub fn remove_texture_size(&mut self, texture_id: u32) {
        self.engine.remove_texture_size(texture_id);
        for eng in self.secondary_engines.values_mut() {
            eng.remove_texture_size(texture_id);
        }
    }

    pub fn state(&self, path: &str) -> Option<&TypedValue> {
        self.state.get(path)
    }

    pub fn state_str(&self, path: &str) -> Option<&str> {
        self.state.get(path).and_then(|v| match v {
            TypedValue::String(s) | TypedValue::Enum(s) => Some(s.as_str()),
            _ => None,
        })
    }

    pub fn state_f64(&self, path: &str) -> Option<f64> {
        self.state.get(path).and_then(TypedValue::as_f64)
    }

    pub fn state_bool(&self, path: &str) -> Option<bool> {
        self.state.get(path).and_then(|v| match v {
            TypedValue::Bool(b) => Some(*b),
            _ => None,
        })
    }

    pub fn needs_redraw(&self) -> bool {
        let any_dirty = self.engine.needs_repaint()
            || self.secondary_engines.values().any(|e| e.needs_repaint());
        let unthrottled_tick =
            self.on_tick.is_some() && !self.tick_paused && self.tick_interval_ms.is_none();
        any_dirty || unthrottled_tick
    }

    /// Return `true` when any surface needs a repaint (dirty state, animations, spinners, active drag,
    /// or pending hover tooltip timer — `N14`).
    pub fn needs_repaint(&self) -> bool {
        self.needs_redraw()
    }

    /// Advance the session's hover/tooltip clock to `now_ms` (`C3`, `N14`).
    pub fn tick_time(&mut self, surface_id: u64, now_ms: u64) -> bool {
        if now_ms > self.now_ms {
            self.now_ms = now_ms;
        }
        self.ensure_surface_engine(surface_id).tick_time(now_ms)
    }

    /// Inspect the currently visible tooltip text on `surface_id`, if any (`C3`, `G-43`).
    pub fn active_tooltip(&self, surface_id: u64) -> Option<String> {
        self.engine_for_surface(surface_id).active_tooltip()
    }

    /// Inspect the currently visible tooltip overlay (text + pointer anchor + max_width) so a
    /// full-window host overlay session can render it outside clipped panel bounds (`A1`, `G-100`, `G-84`).
    pub fn active_tooltip_overlay(&self, surface_id: u64) -> Option<TooltipOverlay> {
        self.engine_for_surface(surface_id).active_tooltip_overlay()
    }

    /// Suppress in-session tooltip drawing (when a host overlay session draws tooltips across the
    /// full window instead, `A1`, `G-100`, `G-84`).
    pub fn set_suppress_tooltip_overlay(&mut self, suppress: bool) {
        self.engine.suppress_tooltip_overlay = suppress;
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            eng.suppress_tooltip_overlay = suppress;
            eng.mark_dirty_paint();
        }
    }

    /// Set or clear an external tooltip overlay rendered over `surface_id`'s full viewport (`A1`, `G-100`, `G-84`).
    pub fn set_external_tooltip(&mut self, surface_id: u64, overlay: Option<TooltipOverlay>) {
        self.ensure_surface_engine(surface_id)
            .set_external_tooltip(overlay);
    }

    /// Take ownership of any in-flight drag started on `surface_id` for cross-session delivery (`A3`, `G-102`).
    pub fn take_active_drag(&mut self, surface_id: u64) -> Option<ActiveDrag> {
        let engine = self.ensure_surface_engine(surface_id);
        let drag = engine.take_active_drag()?;
        let outcome = engine.take_cancel_outcome();
        self.process_input_outcome(&outcome);
        Some(drag)
    }

    /// Set or clear an external drag ghost pill rendered over `surface_id`'s full viewport (`A3`, `G-102`).
    pub fn set_external_drag_overlay(&mut self, surface_id: u64, drag: Option<ActiveDrag>) {
        self.ensure_surface_engine(surface_id)
            .set_external_drag_overlay(drag);
    }

    /// Preview an external drag payload hovering `(x, y)` inside `surface_id` (`A3`, `G-102`).
    pub fn external_drag_over(
        &mut self,
        surface_id: u64,
        payload: &DragPayload,
        x: f32,
        y: f32,
    ) -> FrameInputOutcome {
        self.ensure_surface_engine(surface_id)
            .external_drag_over(payload, x, y)
    }

    /// Deliver an external drag payload dropped at `(x, y)` inside `surface_id` (`A3`, `G-102`).
    pub fn external_drop(
        &mut self,
        surface_id: u64,
        payload: DragPayload,
        x: f32,
        y: f32,
    ) -> FrameInputOutcome {
        let outcome = self
            .ensure_surface_engine(surface_id)
            .external_drop(payload, x, y);
        self.process_input_outcome(&outcome);
        outcome
    }

    /// Explicitly authorize an authored `on <event>: emit <action>` command on all surfaces (`G-70`).
    pub fn allow_emit(&mut self, action: impl Into<String>) {
        let name = action.into();
        self.engine.permissions.allow_emit(name.clone());
        for eng in self.secondary_engines.values_mut() {
            eng.permissions.allow_emit(name.clone());
        }
    }

    /// Authorize all authored `on <event>: emit <action>` commands on all surfaces (`G-70`).
    pub fn allow_all_emits(&mut self) {
        self.engine.permissions.allow_all_emits();
        for eng in self.secondary_engines.values_mut() {
            eng.permissions.allow_all_emits();
        }
    }

    /// Explicitly authorize an authored `on <event>: set <target> = <expr>` write on all surfaces (`G-70`).
    pub fn allow_state_write(&mut self, target: impl Into<String>) {
        let name = target.into();
        self.engine.permissions.allow_state_write(name.clone());
        for eng in self.secondary_engines.values_mut() {
            eng.permissions.allow_state_write(name.clone());
        }
    }

    /// Replace `CommandPermissions` on all surfaces (`G-70`).
    pub fn set_permissions(&mut self, permissions: CommandPermissions) {
        self.engine.permissions = permissions.clone();
        for eng in self.secondary_engines.values_mut() {
            eng.permissions = permissions.clone();
        }
    }

    fn step_surface_tick(&mut self, surface_id: u64, dt_ms: f64) {
        if surface_id <= 1 && dt_ms > 0.0 {
            self.now_ms = self.now_ms.saturating_add(dt_ms.round() as u64);
            if !self.tick_paused && self.on_tick.is_some() {
                let fire_dt = if let Some(interval) = self.tick_interval_ms {
                    self.tick_accum_ms += dt_ms;
                    if self.tick_accum_ms + 0.05 >= interval {
                        let step = self.tick_accum_ms;
                        self.tick_accum_ms = 0.0;
                        Some(step)
                    } else {
                        None
                    }
                } else {
                    Some(dt_ms)
                };
                if let Some(step_dt) = fire_dt {
                    if let Some(mut tick_fn) = self.on_tick.take() {
                        let mut ctx = self.make_ctx(ActionRef {
                            name: "__tick".into(),
                            args: Vec::new(),
                        });
                        tick_fn(&mut ctx, step_dt);
                        self.on_tick = Some(tick_fn);
                    }
                }
            }
        }
    }

    /// Zero-clone display-list resolver for a specific window surface `(surface_id, logical_w, logical_h)` (`G-69`).
    pub fn resolve_surface_display_list_ref(
        &mut self,
        surface_id: u64,
        logical_w: f32,
        logical_h: f32,
        dt_ms: f64,
    ) -> Result<&DisplayList> {
        self.step_surface_tick(surface_id, dt_ms);
        let color_profile = self.color_profile;
        let fonts = Arc::clone(&self.fonts);
        let eng = self.ensure_surface_engine(surface_id);
        eng.resolve_frame_ref(
            Rect::new(0.0, 0.0, logical_w.max(1.0), logical_h.max(1.0)),
            dt_ms,
            dt_ms,
            color_profile,
            fonts.as_ref(),
        )
        .map_err(|e| anyhow!("resolve_frame failed on surface {surface_id}: {e}"))
    }

    /// Zero-clone display-list resolver for the primary window viewport `(w, h)` (`G-69`).
    pub fn resolve_display_list_ref(
        &mut self,
        logical_w: f32,
        logical_h: f32,
        dt_ms: f64,
    ) -> Result<&DisplayList> {
        self.resolve_surface_display_list_ref(1, logical_w, logical_h, dt_ms)
    }

    /// Resolve a validated `DisplayList` for a specific window surface `(surface_id, logical_w, logical_h)` (`M8.5`).
    pub fn resolve_surface_display_list(
        &mut self,
        surface_id: u64,
        logical_w: f32,
        logical_h: f32,
        dt_ms: f64,
    ) -> Result<DisplayList> {
        self.resolve_surface_display_list_ref(surface_id, logical_w, logical_h, dt_ms)
            .cloned()
    }

    /// Resolve a validated `DisplayList` for primary window logical viewport `(w, h)` advancing clocks by `dt_ms`.
    pub fn resolve_display_list(
        &mut self,
        logical_w: f32,
        logical_h: f32,
        dt_ms: f64,
    ) -> Result<DisplayList> {
        self.resolve_surface_display_list(1, logical_w, logical_h, dt_ms)
    }

    /// Pre-warm the embedded `wgpu 24` renderer, shader pipelines, persistent GPU buffers, and
    /// common glyph atlas entries before frame 0 so the first draw stays within the 16 ms frame
    /// budget (`B4`, `G-4`, `G-13`).
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        dpi_scale: f32,
        preload_chars: Option<&str>,
    ) {
        self.ensure_embedded_renderer(device, queue, format);
        if let Some(renderer) = self.embedded_renderer.as_mut() {
            renderer.warm_up(device, queue, self.fonts.as_ref(), preload_chars, dpi_scale);
        }
    }

    /// Explicitly release all cached embedded GPU resources (pipelines, buffers, textures, atlas)
    /// so the session can safely transition across GPU device recreation (`B5`, `G-18`).
    pub fn release_gpu_resources(&mut self) {
        self.embedded_renderer = None;
        self.embedded_format = None;
        self.embedded_device = None;
    }

    /// Record this session's UI directly into the host's `&mut wgpu::CommandEncoder` and
    /// `&wgpu::TextureView` with ZERO internal `queue.submit` calls (`B3`, `G-1`, `N11`).
    ///
    /// Supports optional `RenderPassTimestampWrites` so the host can include Axiom UI in its GPU
    /// profiler section, and sub-viewport clipping/scaling via `UiViewport` for Play-in-Tab (`N11`).
    #[allow(clippy::too_many_arguments)]
    pub fn encode_to_view<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        backdrop_texture: Option<&wgpu::Texture>,
        format: wgpu::TextureFormat,
        viewport: UiViewport,
        dt_ms: f64,
        clear_color: Option<Color>,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'a>>,
    ) -> Result<GpuFrameStats> {
        let [logical_w, logical_h] = viewport.logical_size;
        self.step_surface_tick(1, dt_ms);
        self.ensure_embedded_renderer(device, queue, format);
        let color_profile = self.color_profile;
        let fonts = self.fonts.as_ref();
        let dl = self
            .engine
            .resolve_frame_ref(
                Rect::new(0.0, 0.0, logical_w.max(1.0), logical_h.max(1.0)),
                dt_ms,
                dt_ms,
                color_profile,
                fonts,
            )
            .map_err(|e| anyhow!("resolve_frame failed on surface 1: {e}"))?;
        let renderer = self.embedded_renderer.as_mut().unwrap();
        renderer
            .encode_to_view(
                device,
                queue,
                encoder,
                target_view,
                backdrop_texture,
                viewport,
                dl,
                fonts,
                clear_color,
                timestamp_writes,
            )
            .map_err(|e| anyhow!("wgpu encode_to_view failed: {e}"))
    }

    /// Embedded wgpu host rendering: renders UI directly onto an external `wgpu::Texture`!
    /// Pass `clear_color: None` to composite transparently (`LoadOp::Load`) over your 3D scene!
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::Texture,
        format: wgpu::TextureFormat,
        viewport: UiViewport,
        dt_ms: f64,
        clear_color: Option<Color>,
    ) -> Result<GpuFrameStats> {
        let [logical_w, logical_h] = viewport.logical_size;
        self.step_surface_tick(1, dt_ms);
        self.ensure_embedded_renderer(device, queue, format);
        let color_profile = self.color_profile;
        let fonts = self.fonts.as_ref();
        let dl = self
            .engine
            .resolve_frame_ref(
                Rect::new(0.0, 0.0, logical_w.max(1.0), logical_h.max(1.0)),
                dt_ms,
                dt_ms,
                color_profile,
                fonts,
            )
            .map_err(|e| anyhow!("resolve_frame failed on surface 1: {e}"))?;
        let renderer = self.embedded_renderer.as_mut().unwrap();
        renderer
            .render_to_texture(device, queue, target, viewport, dl, fonts, clear_color)
            .map_err(|e| anyhow!("wgpu render_to_texture failed: {e}"))
    }

    /// Upload a host RGBA8 texture (with `Linear` or `Nearest` filtering) directly to the embedded
    /// renderer for custom icons, sprites, or asset thumbnails (`N10`).
    #[allow(clippy::too_many_arguments)]
    pub fn upload_texture_rgba(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        rgba: &[u8],
        premultiplied_input: bool,
        filter: TextureFilter,
    ) -> ResourceHandle {
        self.ensure_embedded_renderer(device, queue, target_format);
        let handle = self.embedded_renderer.as_mut().unwrap().upload_rgba_auto(
            device,
            queue,
            width,
            height,
            rgba,
            premultiplied_input,
            filter,
        );
        self.set_texture_size(handle.id, width, height);
        handle
    }

    /// Release a previously uploaded texture handle from the embedded renderer (`N10`).
    pub fn release_texture(&mut self, handle: ResourceHandle) {
        if let Some(renderer) = self.embedded_renderer.as_mut() {
            renderer.release_texture(handle);
        }
        self.remove_texture_size(handle.id);
    }

    /// Non-dispatching hit-test query at logical coordinates `(x, y)` (`B2`, `G-15`).
    /// Never mutates state or emits commands.
    pub fn hit_test(&self, surface_id: u64, x: f32, y: f32) -> Option<UiHitResult> {
        self.engine_for_surface(surface_id).hit_test_query(x, y)
    }

    /// Query the OS cursor icon name at the latest pointer position on `surface_id` (`N3`).
    pub fn current_cursor_icon(&self, surface_id: u64) -> &'static str {
        let [x, y] = self
            .surface_cursors
            .get(&surface_id)
            .copied()
            .unwrap_or(self.cursor_pos);
        self.engine_for_surface(surface_id).cursor_at(x, y)
    }

    /// Query whether a text-editing control (`Input` / `TextArea` / `NumberInput`) currently holds
    /// focus on `surface_id`, so host single-key shortcuts can stand down (`N8`).
    pub fn is_text_input_focused(&self, surface_id: u64) -> bool {
        self.engine_for_surface(surface_id).is_text_input_focused()
    }

    /// Return the author ID of the currently focused node on `surface_id` (`N8`).
    pub fn focused_id(&self, surface_id: u64) -> Option<&str> {
        self.engine_for_surface(surface_id).focused_author_id()
    }

    /// Programmatically move or clear focus by author ID (`N8`).
    pub fn set_focus(
        &mut self,
        surface_id: u64,
        author_id: Option<&str>,
        focus_visible: bool,
    ) -> bool {
        let engine = self.ensure_surface_engine(surface_id);
        let (ok, writes) = engine.set_focus_by_author_with_writes(author_id, focus_visible);
        // What the widget did that had the focus.
        let told = engine.take_cancel_outcome();
        self.process_input_outcome(&told);
        if !writes.is_empty() {
            let outcome = FrameInputOutcome {
                write_proposals: writes,
                ..FrameInputOutcome::default()
            };
            self.process_input_outcome(&outcome);
        }
        ok
    }

    /// Incrementally append one item to a list binding in-place without cloning the entire list (`C1`, `G-10`).
    pub fn push_list_item(&mut self, path: &str, item: impl IntoTypedValue) -> usize {
        let tv = item.into_typed_value();
        let entry = self
            .state
            .entry(path.to_string())
            .or_insert_with(|| TypedValue::List(Vec::new()));
        if !matches!(entry, TypedValue::List(_)) {
            *entry = TypedValue::List(Vec::new());
        }
        if let TypedValue::List(v) = entry {
            v.push(tv.clone());
        }
        let len = self
            .engine
            .reactive
            .list_push(path, tv.clone())
            .unwrap_or(0);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            let _ = eng.reactive.list_push(path, tv.clone());
            eng.mark_dirty_paint();
        }
        len
    }

    /// Incrementally append a batch of items to a list binding in-place (`C1`, `G-10`).
    pub fn extend_list(&mut self, path: &str, items: Vec<TypedValue>) -> usize {
        let entry = self
            .state
            .entry(path.to_string())
            .or_insert_with(|| TypedValue::List(Vec::new()));
        if !matches!(entry, TypedValue::List(_)) {
            *entry = TypedValue::List(Vec::new());
        }
        if let TypedValue::List(v) = entry {
            v.extend(items.iter().cloned());
        }
        let len = self
            .engine
            .reactive
            .list_extend(path, items.clone())
            .unwrap_or(0);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            let _ = eng.reactive.list_extend(path, items.clone());
            eng.mark_dirty_paint();
        }
        len
    }

    /// Incrementally splice a list binding in-place (`start`, `delete_count`, `insert` — `C1`, `G-10`).
    pub fn splice_list(
        &mut self,
        path: &str,
        start: usize,
        delete_count: usize,
        insert: Vec<TypedValue>,
    ) -> usize {
        let entry = self
            .state
            .entry(path.to_string())
            .or_insert_with(|| TypedValue::List(Vec::new()));
        if !matches!(entry, TypedValue::List(_)) {
            *entry = TypedValue::List(Vec::new());
        }
        if let TypedValue::List(v) = entry {
            let s = start.min(v.len());
            let e = s.saturating_add(delete_count).min(v.len());
            v.splice(s..e, insert.iter().cloned());
        }
        let len = self
            .engine
            .reactive
            .list_splice(path, start, delete_count, insert.clone())
            .unwrap_or(0);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            let _ = eng
                .reactive
                .list_splice(path, start, delete_count, insert.clone());
            eng.mark_dirty_paint();
        }
        len
    }

    /// Incrementally remove one item from a list binding in-place (`C1`, `G-10`).
    pub fn remove_list_item(&mut self, path: &str, index: usize) -> Option<TypedValue> {
        if let Some(TypedValue::List(v)) = self.state.get_mut(path) {
            if index < v.len() {
                v.remove(index);
            }
        }
        let out = self.engine.reactive.list_remove(path, index);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            let _ = eng.reactive.list_remove(path, index);
            eng.mark_dirty_paint();
        }
        out
    }

    /// Clear a list binding in-place (`C1`, `G-10`).
    pub fn clear_list(&mut self, path: &str) {
        if let Some(TypedValue::List(v)) = self.state.get_mut(path) {
            v.clear();
        }
        self.engine.reactive.list_clear(path);
        self.engine.mark_dirty_paint();
        for eng in self.secondary_engines.values_mut() {
            eng.reactive.list_clear(path);
            eng.mark_dirty_paint();
        }
    }

    /// Programmatically open a `ContextMenu` or `Popup` by author ID at `(x, y)` (`C7`, `N9`).
    pub fn open_context_menu(&mut self, surface_id: u64, author_id: &str, x: f32, y: f32) -> bool {
        let engine = self.ensure_surface_engine(surface_id);
        let ok = engine.open_context_menu(author_id, x, y);
        let told = engine.take_cancel_outcome();
        self.process_input_outcome(&told);
        ok
    }

    /// Author IDs of the popups, menus, dropdowns and menu bars that are open on `surface_id`, in
    /// document order (`G-134`).
    pub fn open_overlays(&self, surface_id: u64) -> Vec<String> {
        self.engine_for_surface(surface_id).open_overlays()
    }

    /// Close all open popups, context menus, combobox dropdowns, and menu bar dropdowns (`C7`, `N9`).
    pub fn close_overlays(&mut self, surface_id: u64) -> bool {
        let eng = self.ensure_surface_engine(surface_id);
        let ok = eng.close_overlays();
        let writes = eng.commit_pending_writes();
        if !writes.is_empty() {
            let outcome = FrameInputOutcome {
                write_proposals: writes,
                ..FrameInputOutcome::default()
            };
            self.process_input_outcome(&outcome);
        }
        ok
    }

    /// Programmatically set the 2D scroll offset of a `ScrollView` / `TableView` / `TreeView` (`N6`).
    pub fn scroll_to(&mut self, surface_id: u64, author_id: &str, x: f32, y: f32) -> bool {
        self.ensure_surface_engine(surface_id)
            .scroll_to(author_id, x, y)
    }

    /// Let a text field start afresh because it now edits something else: its undo history,
    /// selection and scroll offsets are forgotten, its text stays (`G-92`).
    pub fn reset_edit_state(&mut self, surface_id: u64, author_id: &str) -> bool {
        self.ensure_surface_engine(surface_id)
            .reset_edit_state(author_id)
    }

    /// Read the current 2D scroll offset `(scroll_x, scroll_y)` of a node (`N6`).
    pub fn scroll_offset(&self, surface_id: u64, author_id: &str) -> Option<(f32, f32)> {
        self.engine_for_surface(surface_id).scroll_offset(author_id)
    }

    /// Update active keyboard modifiers on `surface_id` for `Ctrl`/`Shift` multi-select & `Shift+wheel` (`C1`, `C2`, `N6`).
    pub fn set_modifiers(&mut self, surface_id: u64, modifiers: KeyModifiers) {
        self.ensure_surface_engine(surface_id)
            .set_modifiers(modifiers);
    }

    /// Inspect the currently active framework drag operation on `surface_id`, if any (`C5`).
    pub fn active_drag(&self, surface_id: u64) -> Option<&ActiveDrag> {
        self.engine_for_surface(surface_id).active_drag()
    }

    /// Bind an external `wgpu::TextureView` (e.g. a 3D camera render target) for `external_surface=<id>` in AUL.
    #[allow(clippy::too_many_arguments)]
    pub fn bind_external_texture_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
        surface_id: u32,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        self.set_texture_size(surface_id.max(1), width, height);
        self.ensure_embedded_renderer(device, queue, target_format);
        if let Some(renderer) = self.embedded_renderer.as_mut() {
            renderer.bind_external_surface(
                device,
                ResourceHandle::new(surface_id.max(1), 1),
                view,
                width,
                height,
            );
        }
    }

    /// Cancel active presses, captures, gestures, and IME preedit on `surface_id` (e.g. window blur or mouse capture).
    pub fn cancel_pointer_on_surface(&mut self, surface_id: u64) {
        let [x, y] = self
            .surface_cursors
            .get(&surface_id)
            .copied()
            .unwrap_or(self.cursor_pos);
        // While it still has its capture: the widget must hear that its drag is over.
        let _ = self.pointer_event(surface_id, "pointercancel", PointerButton::None, x, y);
        let engine = self.ensure_surface_engine(surface_id);
        engine.cancel_surface_interactions(surface_id);
        let outcome = engine.take_cancel_outcome();
        self.process_input_outcome(&outcome);
    }

    pub fn pointer_event(
        &mut self,
        surface_id: u64,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> Result<FrameInputOutcome> {
        self.active_surface_id = surface_id;
        self.surface_cursors.insert(surface_id, [x, y]);
        if surface_id <= 1 {
            self.cursor_pos = [x, y];
        }
        let now_ms = self.now_ms;
        let outcome = self
            .ensure_surface_engine(surface_id)
            .pointer_event_ex(surface_id, 1, kind, button, x, y, now_ms)
            .map_err(|e| anyhow!("pointer_event failed: {e}"))?;
        self.process_input_outcome(&outcome);
        Ok(outcome)
    }

    pub fn wheel_event(
        &mut self,
        surface_id: u64,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    ) -> Result<FrameInputOutcome> {
        self.active_surface_id = surface_id;
        let outcome = self
            .ensure_surface_engine(surface_id)
            .wheel_event(surface_id, x, y, dx, dy)
            .map_err(|e| anyhow!("wheel_event failed: {e}"))?;
        self.process_input_outcome(&outcome);
        Ok(outcome)
    }

    pub fn key_event_on_surface(
        &mut self,
        surface_id: u64,
        key: &UiKeyEvent,
    ) -> Result<FrameInputOutcome> {
        self.active_surface_id = surface_id;
        let clip = self.clipboard.get_text();
        let eng = self.ensure_surface_engine(surface_id);
        eng.clipboard_text = clip;
        let outcome = eng
            .key_event(key)
            .map_err(|e| anyhow!("key_event failed: {e}"))?;
        self.process_input_outcome(&outcome);
        Ok(outcome)
    }

    pub fn key_event(&mut self, key: &UiKeyEvent) -> Result<FrameInputOutcome> {
        self.key_event_on_surface(1, key)
    }

    pub fn text_input_on_surface(
        &mut self,
        surface_id: u64,
        text: &str,
    ) -> Result<FrameInputOutcome> {
        self.active_surface_id = surface_id;
        let outcome = self
            .ensure_surface_engine(surface_id)
            .text_input_event(text)
            .map_err(|e| anyhow!("text_input failed: {e}"))?;
        self.process_input_outcome(&outcome);
        Ok(outcome)
    }

    pub fn text_input(&mut self, text: &str) -> Result<FrameInputOutcome> {
        self.text_input_on_surface(1, text)
    }

    pub fn apply_patch_aul(&mut self, patch_src: &str) -> Result<()> {
        self.store
            .apply_patch_aul(patch_src)
            .map_err(|e| anyhow!("patch failed: {e}"))?;
        let compiled = compile_document(self.store.document(), &self.engine.catalog)
            .map_err(|e| anyhow!("recompile after patch failed: {e}"))?;
        let mut bind_paths = Vec::new();
        collect_bind_paths(&compiled.root, &mut bind_paths);
        for bp in &bind_paths {
            self.engine
                .reactive
                .authorize_writable_if_absent(bp.clone());
        }
        let _ = self
            .engine
            .update_template(compiled.clone())
            .map_err(|e| anyhow!("reconcile after patch failed: {e}"))?;
        for eng in self.secondary_engines.values_mut() {
            for bp in &bind_paths {
                eng.reactive.authorize_writable_if_absent(bp.clone());
            }
            let _ = eng.update_template(compiled.clone());
        }
        self.diagnostics =
            collect_contract_diagnostics(&self.engine.template.root, &self.commands, &self.state);
        Ok(())
    }

    pub fn accessibility_tree(&self) -> (u64, u64, Vec<CoreAccessibleNode>) {
        self.engine.accessibility_tree()
    }

    pub fn surface_layout_rect(&self, surface_id: u64, author_id: &str) -> Option<Rect> {
        self.engine_for_surface(surface_id)
            .layout
            .rects
            .get(author_id)
            .copied()
    }

    pub fn layout_rect(&self, author_id: &str) -> Option<Rect> {
        self.surface_layout_rect(1, author_id)
    }

    /// Return the live screen-space rectangle of `author_id` on `surface_id` accounting for
    /// ancestor `ScrollView` scroll offsets (`F3`, `G-76`).
    pub fn surface_screen_rect(&self, surface_id: u64, author_id: &str) -> Option<Rect> {
        self.engine_for_surface(surface_id).screen_rect(author_id)
    }

    /// Return the live screen-space rectangle of `author_id` on the primary surface (`F3`, `G-76`).
    pub fn screen_rect(&self, author_id: &str) -> Option<Rect> {
        self.surface_screen_rect(1, author_id)
    }

    /// Return the visible (clipped) screen-space rectangle of `author_id` on `surface_id`, or
    /// `None` if completely scrolled/clipped out of view (`F3`, `G-76`).
    pub fn surface_visible_rect(&self, surface_id: u64, author_id: &str) -> Option<Rect> {
        self.engine_for_surface(surface_id).visible_rect(author_id)
    }

    /// Return the visible (clipped) screen-space rectangle of `author_id` on the primary surface (`F3`, `G-76`).
    pub fn visible_rect(&self, author_id: &str) -> Option<Rect> {
        self.surface_visible_rect(1, author_id)
    }

    /// Scroll ancestor `ScrollView`(s) on `surface_id` by the minimum offset needed to bring
    /// `author_id` fully into view (`F3`, `G-76`).
    pub fn surface_scroll_into_view(&mut self, surface_id: u64, author_id: &str) -> bool {
        self.ensure_surface_engine(surface_id)
            .scroll_into_view(author_id)
    }

    /// Scroll ancestor `ScrollView`(s) on the primary surface so `author_id` is visible (`F3`, `G-76`).
    pub fn scroll_into_view(&mut self, author_id: &str) -> bool {
        self.surface_scroll_into_view(1, author_id)
    }

    /// Update live IME composition preedit text and optional byte cursor range on `surface_id`.
    /// Available in both desktop and embedded (`default-features = false`) builds (`I1`, `G-85`).
    pub fn ime_preedit(&mut self, surface_id: u64, text: &str, cursor: Option<(usize, usize)>) {
        self.active_surface_id = surface_id;
        self.ensure_surface_engine(surface_id)
            .ime_preedit_event(text, cursor);
    }

    /// Commit IME text on `surface_id`, clearing any active preedit string (`I1`, `G-85`).
    pub fn ime_commit(&mut self, surface_id: u64, text: &str) -> Result<FrameInputOutcome> {
        self.active_surface_id = surface_id;
        self.ensure_surface_engine(surface_id)
            .ime_preedit_event("", None);
        self.text_input_on_surface(surface_id, text)
    }

    /// Return the screen-space logical cursor rect of the currently focused input on `surface_id`
    /// for OS IME candidate window placement (`I1`, `G-85`).
    pub fn ime_cursor_area(&self, surface_id: u64) -> Option<Rect> {
        self.engine_for_surface(surface_id).ime_cursor_area()
    }

    fn ensure_embedded_renderer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) {
        let device_changed = self.embedded_device.as_ref() != Some(device);
        if self.embedded_renderer.is_none()
            || self.embedded_format != Some(format)
            || device_changed
        {
            let mut r = AxiomWgpuRenderer::new(device, queue, format);
            self.upload_resources_to_renderer(device, queue, &mut r);
            self.embedded_renderer = Some(r);
            self.embedded_format = Some(format);
            self.embedded_device = Some(device.clone());
        }
    }

    fn upload_resources_to_renderer(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut AxiomWgpuRenderer,
    ) {
        for (mid, wgsl) in &self.materials {
            let _ = renderer.register_wgsl_material(device, mid, wgsl);
        }
        for ext in &self.external_rgba {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("axiom_ui_external_surface"),
                size: wgpu::Extent3d {
                    width: ext.width.max(1),
                    height: ext.height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &ext.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ext.width * 4),
                    rows_per_image: Some(ext.height),
                },
                wgpu::Extent3d {
                    width: ext.width.max(1),
                    height: ext.height.max(1),
                    depth_or_array_layers: 1,
                },
            );
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            renderer.bind_external_surface(device, ext.handle, &view, ext.width, ext.height);
        }
    }

    fn make_ctx(&mut self, action: ActionRef) -> CommandCtx<'_> {
        CommandCtx {
            action,
            engine: &mut self.engine,
            secondary_engines: &mut self.secondary_engines,
            store: &mut self.store,
            state: &mut self.state,
            clipboard: &mut self.clipboard,
            file_dialogs: &mut self.file_dialogs,
            metrics: self.metrics,
            pending_windows: &mut self.pending_windows,
            close_windows: &mut self.close_windows,
            tick_paused: &mut self.tick_paused,
        }
    }

    fn process_input_outcome(&mut self, outcome: &FrameInputOutcome) {
        for (path, reason) in &outcome.rejected_writes {
            self.runtime_errors
                .push(format!("rejected binding write '{path}': {reason}"));
        }
        if let Some(ref clip) = outcome.clipboard_write {
            if let Err(err) = self.clipboard.set_text(clip.clone()) {
                self.runtime_errors
                    .push(format!("clipboard write failed: {err}"));
            }
        }

        // 1. Apply validated host write proposals from `<->` bindings across primary + secondary engines
        for wp in &outcome.write_proposals {
            self.state.insert(wp.path.clone(), wp.value.clone());
            match self
                .engine
                .reactive
                .set_input(wp.path.clone(), wp.value.clone())
            {
                Ok(()) => {
                    self.engine.sync_bound_resolved_prop(&wp.path, &wp.value);
                }
                Err(err) => {
                    self.runtime_errors
                        .push(format!("binding write '{}' failed: {err}", wp.path));
                }
            }
            self.engine.mark_dirty_paint();
            for eng in self.secondary_engines.values_mut() {
                if eng
                    .reactive
                    .set_input(wp.path.clone(), wp.value.clone())
                    .is_ok()
                {
                    eng.sync_bound_resolved_prop(&wp.path, &wp.value);
                }
                eng.mark_dirty_paint();
            }
            if let Some(mut cb) = self.on_state_change.take() {
                let mut ctx = self.make_ctx(ActionRef {
                    name: "__state_change".into(),
                    args: Vec::new(),
                });
                cb(&mut ctx, &wp.path, &wp.value);
                self.on_state_change = Some(cb);
            }
        }

        // 2. Fulfill native / mock file dialog requests from `FilePicker` widgets
        for req in &outcome.file_dialog_requests {
            let chosen = match req.mode.as_str() {
                "open_folder" => self.file_dialogs.pick_folder(&req.title),
                "save_file" => self.file_dialogs.save_file(&req.title, None),
                _ => self.file_dialogs.pick_file(&req.title),
            };
            if let Some(path) = chosen {
                let path_str = path.to_string_lossy().to_string();
                if let Some(id) = self.engine.instance_id_by_author(&req.author_id) {
                    if let Some(st) = self.engine.instances.state_mut(&id) {
                        st.insert("value".into(), TypedValue::String(path_str.clone()));
                    }
                }
                if let Some(ref bp) = req.bind_path {
                    self.set_state(bp.clone(), path_str.clone());
                    if let Some(mut cb) = self.on_state_change.take() {
                        let tv = TypedValue::String(path_str);
                        let mut ctx = self.make_ctx(ActionRef {
                            name: "__file_picked".into(),
                            args: Vec::new(),
                        });
                        cb(&mut ctx, bp, &tv);
                        self.on_state_change = Some(cb);
                    }
                }
                self.engine.mark_dirty_paint();
            }
        }

        // 3. Dispatch emitted actions to registered `.command(...)` handlers (never silently swallow unknown commands!)
        for act in &outcome.emitted_actions {
            let exact_key = if self.commands.contains_key(&act.name) {
                Some(act.name.clone())
            } else if self.commands.contains_key("*") {
                Some("*".to_string())
            } else {
                None
            };
            if let Some(key) = exact_key {
                if let Some(mut handler) = self.commands.swap_remove(&key) {
                    let mut ctx = self.make_ctx(act.clone());
                    handler(&mut ctx);
                    self.commands.insert(key, handler);
                }
            } else if !is_optional_builtin_action(&act.name) {
                let msg = format!("unregistered command emitted: '{}'", act.name);
                self.runtime_errors.push(msg);
            }
        }
    }
}

#[cfg(feature = "desktop")]
impl StandaloneUiApp for UiSession {
    fn title(&self) -> &str {
        &self.title
    }

    fn initial_size(&self) -> (u32, u32) {
        self.initial_size
    }

    fn secondary_windows(&self) -> Vec<(String, u32, u32)> {
        self.secondary_windows.clone()
    }

    fn needs_redraw(&self) -> bool {
        UiSession::needs_redraw(self)
    }

    fn next_redraw_after(&self) -> Option<Duration> {
        if self.on_tick.is_some() && !self.tick_paused {
            self.tick_interval_ms
                .map(|ms| Duration::from_secs_f64((ms / 1000.0).max(0.001)))
        } else {
            None
        }
    }

    fn on_render_error(&mut self, surface_id: u64, message: &str) {
        let msg = format!("surface {surface_id} render error: {message}");
        eprintln!("[axiom-ui] {msg}");
        self.runtime_errors.push(msg);
    }

    fn on_renderer_ready(
        &mut self,
        _surface_id: u64,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut AxiomWgpuRenderer,
    ) {
        self.upload_resources_to_renderer(device, queue, renderer);
    }

    fn on_window_pointer_move(&mut self, surface_id: u64, x: f32, y: f32) {
        if let Err(err) = self.pointer_event(surface_id, "pointermove", PointerButton::None, x, y) {
            self.runtime_errors.push(err.to_string());
        }
    }

    fn on_window_pointer_button(
        &mut self,
        surface_id: u64,
        button: PointerButton,
        pressed: bool,
        x: f32,
        y: f32,
    ) {
        let kind = if pressed { "pointerdown" } else { "pointerup" };
        if let Err(err) = self.pointer_event(surface_id, kind, button, x, y) {
            self.runtime_errors.push(err.to_string());
        }
    }

    fn on_pointer_cancel(&mut self, surface_id: u64) {
        self.cancel_pointer_on_surface(surface_id);
    }

    fn on_window_wheel(&mut self, surface_id: u64, dx: f32, dy: f32, x: f32, y: f32) {
        if let Err(err) = self.wheel_event(surface_id, x, y, dx, dy) {
            self.runtime_errors.push(err.to_string());
        }
    }

    fn on_window_key(&mut self, surface_id: u64, key: &UiKeyEvent) {
        if let Err(err) = self.key_event_on_surface(surface_id, key) {
            self.runtime_errors.push(err.to_string());
        }
    }

    fn on_window_modifiers(&mut self, surface_id: u64, modifiers: KeyModifiers) {
        self.set_modifiers(surface_id, modifiers);
    }

    fn on_ime_preedit(&mut self, surface_id: u64, text: &str, cursor: Option<(usize, usize)>) {
        UiSession::ime_preedit(self, surface_id, text, cursor);
    }

    fn on_ime_commit(&mut self, text: &str) {
        let sid = self.active_surface_id;
        self.on_ime_commit_on_surface(sid, text);
    }

    fn on_ime_commit_on_surface(&mut self, surface_id: u64, text: &str) {
        if let Err(err) = UiSession::ime_commit(self, surface_id, text) {
            self.runtime_errors.push(err.to_string());
        }
    }

    fn ime_cursor_area(&self, surface_id: u64) -> Option<Rect> {
        UiSession::ime_cursor_area(self, surface_id)
    }

    fn build_accessibility_tree(&self, surface_id: u64) -> accesskit::TreeUpdate {
        let (root_id, focus_id, nodes) = self.engine_for_surface(surface_id).accessibility_tree();
        build_accesskit_update_from_core(root_id, focus_id, &nodes)
    }

    fn on_accesskit_action(&mut self, surface_id: u64, req: accesskit::ActionRequest) {
        let (_, _, nodes) = self.engine_for_surface(surface_id).accessibility_tree();
        let Some(target) = nodes.into_iter().find(|n| n.id == req.target.0) else {
            return;
        };
        match req.action {
            accesskit::Action::Focus => {
                let eng = self.ensure_surface_engine(surface_id);
                if let Some(inst) = eng.instance_id_by_author(&target.author_id) {
                    let _ = eng.instances.set_focus(Some(inst));
                    eng.mark_dirty_paint();
                }
            }
            accesskit::Action::Click => {
                let cx = target.bounds.x + target.bounds.w * 0.5;
                let cy = target.bounds.y + target.bounds.h * 0.5;
                let _ = self.pointer_event(surface_id, "pointerdown", PointerButton::Left, cx, cy);
                let _ = self.pointer_event(surface_id, "pointerup", PointerButton::Left, cx, cy);
            }
            accesskit::Action::SetValue => {
                if let Some(accesskit::ActionData::Value(val)) = req.data {
                    // Focus the exact target node first so SetValue NEVER writes to an unrelated widget (`M8.5`)
                    let focused_ok = {
                        let eng = self.ensure_surface_engine(surface_id);
                        if let Some(inst) = eng.instance_id_by_author(&target.author_id) {
                            let _ = eng.instances.set_focus(Some(inst));
                            eng.mark_dirty_paint();
                            true
                        } else {
                            false
                        }
                    };
                    if focused_ok {
                        let select_all = UiKeyEvent {
                            key: "a".into(),
                            physical_key: Some("KeyA".into()),
                            text: None,
                            pressed: true,
                            repeat: false,
                            modifiers: KeyModifiers {
                                ctrl: true,
                                shift: false,
                                alt: false,
                                meta: false,
                            },
                        };
                        let _ = self.key_event_on_surface(surface_id, &select_all);
                        let _ = self.text_input_on_surface(surface_id, &val);
                    }
                }
            }
            _ => {}
        }
    }

    fn on_file_dropped(&mut self, _surface_id: u64, path: &Path) {
        if let Some(mut cb) = self.on_file_drop.take() {
            let mut ctx = self.make_ctx(ActionRef {
                name: "__file_drop".into(),
                args: Vec::new(),
            });
            cb(&mut ctx, path);
            self.on_file_drop = Some(cb);
        }
    }

    fn cursor_icon(&self, surface_id: u64) -> &'static str {
        let [x, y] = self
            .surface_cursors
            .get(&surface_id)
            .copied()
            .unwrap_or(self.cursor_pos);
        self.engine_for_surface(surface_id).cursor_at(x, y)
    }

    fn on_frame_metrics(&mut self, _surface_id: u64, metrics: FrameMetrics) {
        self.metrics = metrics;
        let fps_str = format!("{:.0} FPS", metrics.fps);
        let dpi_str = format!("{:.0}%", metrics.dpi_scale * 100.0);
        self.set_state("system.fps", fps_str);
        self.set_state("system.dpi", dpi_str);
        self.set_state("system.frame_ms", metrics.frame_time_ms);
    }

    fn take_pending_windows(&mut self) -> Vec<(String, u32, u32)> {
        std::mem::take(&mut self.pending_windows)
    }

    fn take_close_windows(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.close_windows)
    }

    fn build_display_list(&mut self, logical_w: f32, logical_h: f32) -> DisplayList {
        self.build_window_display_list(1, logical_w, logical_h)
    }

    fn build_window_display_list(
        &mut self,
        surface_id: u64,
        logical_w: f32,
        logical_h: f32,
    ) -> DisplayList {
        let dt = self.metrics.frame_time_ms as f64;
        match self.resolve_surface_display_list(surface_id, logical_w, logical_h, dt) {
            Ok(dl) => dl,
            Err(err) => {
                self.runtime_errors.push(err.to_string());
                DisplayList::new(logical_w, logical_h, self.color_profile)
            }
        }
    }
}

// ============================================================================
// HeadlessApp — Deterministic Interactive & Hardware wgpu 24 CI Runner
// ============================================================================

/// Headless application harness for deterministic interaction tests, AI verification, and
/// real hardware `wgpu 24` offscreen PNG readback (`M8.2`, `M8.4`).
pub struct HeadlessApp {
    pub session: UiSession,
    gpu_ctx: Option<HeadlessGpuContext>,
    last_size: Option<(f32, f32)>,
}

impl HeadlessApp {
    /// Resolve one frame at logical size `(w, h)` with `dt_ms = 0.0`.
    pub fn frame(&mut self, w: f32, h: f32) -> Result<DisplayList> {
        self.step_ms(0.0, w, h)
    }

    /// Advance clocks by `dt_ms` and resolve one frame at logical size `(w, h)`.
    pub fn step_ms(&mut self, dt_ms: f64, w: f32, h: f32) -> Result<DisplayList> {
        self.last_size = Some((w, h));
        self.session.resolve_display_list(w, h, dt_ms)
    }

    /// Simulate a real coordinate-only left click (`pointermove -> pointerdown -> pointerup`) at `(x, y)`.
    pub fn click(&mut self, x: f32, y: f32) -> Result<FrameInputOutcome> {
        self.session
            .pointer_event(1, "pointermove", PointerButton::None, x, y)?;
        self.session
            .pointer_event(1, "pointerdown", PointerButton::Left, x, y)?;
        let out = self
            .session
            .pointer_event(1, "pointerup", PointerButton::Left, x, y)?;
        self.refresh_if_sized()?;
        Ok(out)
    }

    /// Simulate a right click at `(x, y)`.
    pub fn right_click(&mut self, x: f32, y: f32) -> Result<FrameInputOutcome> {
        self.session
            .pointer_event(1, "pointermove", PointerButton::None, x, y)?;
        self.session
            .pointer_event(1, "pointerdown", PointerButton::Right, x, y)?;
        let out = self
            .session
            .pointer_event(1, "pointerup", PointerButton::Right, x, y)?;
        self.refresh_if_sized()?;
        Ok(out)
    }

    /// Look up the laid-out center of `#author_id` and perform a real coordinate-only left click!
    pub fn click_id(&mut self, author_id: &str) -> Result<FrameInputOutcome> {
        let r = self
            .session
            .layout_rect(author_id)
            .ok_or_else(|| anyhow!("no layout rect found for '#{author_id}'"))?;
        self.click(r.x + r.w * 0.5, r.y + r.h * 0.5)
    }

    /// Look up the laid-out center of `#author_id` and perform a real coordinate-only right click!
    pub fn right_click_id(&mut self, author_id: &str) -> Result<FrameInputOutcome> {
        let r = self
            .session
            .layout_rect(author_id)
            .ok_or_else(|| anyhow!("no layout rect found for '#{author_id}'"))?;
        self.right_click(r.x + r.w * 0.5, r.y + r.h * 0.5)
    }

    /// Move pointer to `(x, y)` (updates hover states & cursor icon).
    pub fn move_pointer(&mut self, x: f32, y: f32) -> Result<FrameInputOutcome> {
        let out = self
            .session
            .pointer_event(1, "pointermove", PointerButton::None, x, y)?;
        self.refresh_if_sized()?;
        Ok(out)
    }

    /// Hover over `#author_id`'s center.
    pub fn hover_id(&mut self, author_id: &str) -> Result<FrameInputOutcome> {
        let r = self
            .session
            .layout_rect(author_id)
            .ok_or_else(|| anyhow!("no layout rect found for '#{author_id}'"))?;
        self.move_pointer(r.x + r.w * 0.5, r.y + r.h * 0.5)
    }

    /// Simulate a left-button pointer drag from `(x0, y0)` to `(x1, y1)` in `steps` increments.
    pub fn drag(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        steps: u32,
    ) -> Result<FrameInputOutcome> {
        self.session
            .pointer_event(1, "pointermove", PointerButton::None, x0, y0)?;
        self.session
            .pointer_event(1, "pointerdown", PointerButton::Left, x0, y0)?;
        let n = steps.max(1);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let x = x0 + (x1 - x0) * t;
            let y = y0 + (y1 - y0) * t;
            self.session
                .pointer_event(1, "pointermove", PointerButton::Left, x, y)?;
        }
        let out = self
            .session
            .pointer_event(1, "pointerup", PointerButton::Left, x1, y1)?;
        self.refresh_if_sized()?;
        Ok(out)
    }

    /// Simulate mouse wheel scroll at `(x, y)`.
    pub fn wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> Result<FrameInputOutcome> {
        let out = self.session.wheel_event(1, x, y, dx, dy)?;
        self.refresh_if_sized()?;
        Ok(out)
    }

    /// Deliver a structured `UiKeyEvent`.
    pub fn key(&mut self, key: UiKeyEvent) -> Result<FrameInputOutcome> {
        let out = self.session.key_event(&key)?;
        self.refresh_if_sized()?;
        Ok(out)
    }

    /// Press a named key (e.g. `"Enter"`, `"Tab"`, `"Escape"`, `"ArrowDown"`, `"Backspace"`).
    pub fn press_key(&mut self, key: &str) -> Result<FrameInputOutcome> {
        self.key(UiKeyEvent::press(key))
    }

    /// Press a keyboard shortcut string such as `"Ctrl+S"`, `"Ctrl+C"`, `"Ctrl+V"`, `"Ctrl+Z"`, `"Shift+Tab"`.
    pub fn shortcut(&mut self, combo: &str) -> Result<FrameInputOutcome> {
        let mut mods = KeyModifiers::default();
        let mut main_key = String::new();
        for part in combo.split('+') {
            match part.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "control" => mods.ctrl = true,
                "shift" => mods.shift = true,
                "alt" => mods.alt = true,
                "meta" | "cmd" | "super" => mods.meta = true,
                other => main_key = other.to_string(),
            }
        }
        // Normalize named keys
        let canonical = match main_key.as_str() {
            "tab" => "Tab".to_string(),
            "enter" => "Enter".to_string(),
            "escape" | "esc" => "Escape".to_string(),
            "space" => "Space".to_string(),
            "backspace" => "Backspace".to_string(),
            "delete" => "Delete".to_string(),
            "arrowup" => "ArrowUp".to_string(),
            "arrowdown" => "ArrowDown".to_string(),
            "arrowleft" => "ArrowLeft".to_string(),
            "arrowright" => "ArrowRight".to_string(),
            _ => main_key,
        };
        self.key(UiKeyEvent::press(canonical).with_modifiers(mods))
    }

    /// Type printable UTF-8 text (including CJK / Emoji) into the currently focused widget.
    pub fn type_text(&mut self, text: &str) -> Result<FrameInputOutcome> {
        let out = self.session.text_input(text)?;
        self.refresh_if_sized()?;
        Ok(out)
    }

    /// Queue a deterministic path returned the next time a `FilePicker` or `ctx.pick_file()` triggers.
    pub fn push_mock_file_dialog(&mut self, path: Option<PathBuf>) {
        self.session.file_dialogs.push_mock_response(path);
    }

    pub fn set_state(&mut self, path: impl Into<String>, value: impl IntoTypedValue) {
        self.session.set_state(path, value);
    }

    pub fn push_list_item(&mut self, path: &str, item: impl IntoTypedValue) -> usize {
        self.session.push_list_item(path, item)
    }

    pub fn extend_list(&mut self, path: &str, items: Vec<TypedValue>) -> usize {
        self.session.extend_list(path, items)
    }

    pub fn splice_list(
        &mut self,
        path: &str,
        start: usize,
        delete_count: usize,
        insert: Vec<TypedValue>,
    ) -> usize {
        self.session.splice_list(path, start, delete_count, insert)
    }

    pub fn remove_list_item(&mut self, path: &str, index: usize) -> Option<TypedValue> {
        self.session.remove_list_item(path, index)
    }

    pub fn clear_list(&mut self, path: &str) {
        self.session.clear_list(path);
    }

    pub fn open_context_menu(&mut self, author_id: &str, x: f32, y: f32) -> Result<bool> {
        let ok = self.session.open_context_menu(1, author_id, x, y);
        self.refresh_if_sized()?;
        Ok(ok)
    }

    pub fn close_overlays(&mut self) -> Result<bool> {
        let ok = self.session.close_overlays(1);
        self.refresh_if_sized()?;
        Ok(ok)
    }

    pub fn scroll_to(&mut self, author_id: &str, x: f32, y: f32) -> Result<bool> {
        let ok = self.session.scroll_to(1, author_id, x, y);
        self.refresh_if_sized()?;
        Ok(ok)
    }

    pub fn reset_edit_state(&mut self, author_id: &str) -> Result<bool> {
        let ok = self.session.reset_edit_state(1, author_id);
        self.refresh_if_sized()?;
        Ok(ok)
    }

    pub fn scroll_offset(&self, author_id: &str) -> Option<(f32, f32)> {
        self.session.scroll_offset(1, author_id)
    }

    pub fn set_modifiers(&mut self, modifiers: KeyModifiers) {
        self.session.set_modifiers(1, modifiers);
    }

    pub fn active_drag(&self) -> Option<&ActiveDrag> {
        self.session.active_drag(1)
    }

    pub fn state(&self, path: &str) -> Option<&TypedValue> {
        self.session.state(path)
    }

    pub fn state_str(&self, path: &str) -> Option<&str> {
        self.session.state_str(path)
    }

    pub fn state_f64(&self, path: &str) -> Option<f64> {
        self.session.state_f64(path)
    }

    pub fn state_bool(&self, path: &str) -> Option<bool> {
        self.session.state_bool(path)
    }

    pub fn layout_rect(&self, author_id: &str) -> Option<Rect> {
        self.session.layout_rect(author_id)
    }

    pub fn screen_rect(&self, author_id: &str) -> Option<Rect> {
        self.session.screen_rect(author_id)
    }

    pub fn visible_rect(&self, author_id: &str) -> Option<Rect> {
        self.session.visible_rect(author_id)
    }

    pub fn scroll_into_view(&mut self, author_id: &str) -> bool {
        self.session.scroll_into_view(author_id)
    }

    pub fn ime_preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        self.session.ime_preedit(1, text, cursor);
    }

    pub fn ime_commit(&mut self, text: &str) -> Result<FrameInputOutcome> {
        self.session.ime_commit(1, text)
    }

    pub fn ime_cursor_area(&self) -> Option<Rect> {
        self.session.ime_cursor_area(1)
    }

    pub fn counters(&self) -> UnifiedFrameCounters {
        self.session.engine.counters
    }

    pub fn needs_redraw(&self) -> bool {
        self.session.needs_redraw()
    }

    pub fn needs_repaint(&self) -> bool {
        self.session.needs_repaint()
    }

    pub fn tick_time(&mut self, now_ms: u64) -> bool {
        self.session.tick_time(1, now_ms)
    }

    pub fn active_tooltip(&self) -> Option<String> {
        self.session.active_tooltip(1)
    }

    pub fn active_tooltip_overlay(&self) -> Option<TooltipOverlay> {
        self.session.active_tooltip_overlay(1)
    }

    pub fn set_suppress_tooltip_overlay(&mut self, suppress: bool) {
        self.session.set_suppress_tooltip_overlay(suppress);
    }

    pub fn set_external_tooltip(&mut self, overlay: Option<TooltipOverlay>) {
        self.session.set_external_tooltip(1, overlay);
    }

    pub fn external_drag_over(
        &mut self,
        payload: &DragPayload,
        x: f32,
        y: f32,
    ) -> FrameInputOutcome {
        self.session.external_drag_over(1, payload, x, y)
    }

    pub fn external_drop(&mut self, payload: DragPayload, x: f32, y: f32) -> FrameInputOutcome {
        self.session.external_drop(1, payload, x, y)
    }

    pub fn accessibility_tree(&self) -> (u64, u64, Vec<CoreAccessibleNode>) {
        self.session.accessibility_tree()
    }

    pub fn diagnostics(&self) -> &[ContractDiagnostic] {
        self.session.diagnostics()
    }

    pub fn runtime_errors(&self) -> &[String] {
        self.session.runtime_errors()
    }

    /// Low-level left press at `(x, y)` (for testing cross-control release & drag-off cancellation, `M8.5`).
    pub fn press_at(&mut self, x: f32, y: f32) -> Result<FrameInputOutcome> {
        self.session
            .pointer_event(1, "pointermove", PointerButton::None, x, y)?;
        let out = self
            .session
            .pointer_event(1, "pointerdown", PointerButton::Left, x, y)?;
        self.refresh_if_sized()?;
        Ok(out)
    }

    /// Low-level left release at `(x, y)` (for testing cross-control release & drag-off cancellation, `M8.5`).
    pub fn release_at(&mut self, x: f32, y: f32) -> Result<FrameInputOutcome> {
        self.session
            .pointer_event(1, "pointermove", PointerButton::Left, x, y)?;
        let out = self
            .session
            .pointer_event(1, "pointerup", PointerButton::Left, x, y)?;
        self.refresh_if_sized()?;
        Ok(out)
    }

    /// Simulate OS window focus loss on surface `surface_id` (cancels active press, captures, and IME preedit, `M8.5`).
    pub fn focus_lost(&mut self, surface_id: u64) -> Result<()> {
        self.session.cancel_pointer_on_surface(surface_id);
        self.refresh_if_sized()?;
        Ok(())
    }

    /// Resolve a frame on a secondary window surface (`surface_id > 1`) with independent layout & hit-tree (`M8.5`).
    pub fn surface_frame(&mut self, surface_id: u64, w: f32, h: f32) -> Result<DisplayList> {
        self.session
            .resolve_surface_display_list(surface_id, w, h, 0.0)
    }

    /// Render the current UI transparently (`LoadOp::Load`) on top of an RGBA backdrop (e.g. live 3D scene behind a `ViewportHole`, `M8.5`).
    pub fn render_gpu_over_backdrop(
        &mut self,
        w: f32,
        h: f32,
        dpi: f32,
        backdrop_rgba: &[u8],
    ) -> Result<(CpuImage, GpuFrameStats)> {
        let dl = self.frame(w, h)?;
        if self.gpu_ctx.is_none() {
            self.gpu_ctx = Some(
                HeadlessGpuContext::new()
                    .map_err(|e| anyhow!("no hardware wgpu adapter available: {e}"))?,
            );
        }
        let ctx = self.gpu_ctx.as_ref().unwrap();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        self.session
            .ensure_embedded_renderer(&ctx.device, &ctx.queue, format);
        let phys_w = (w * dpi).round().max(1.0) as u32;
        let phys_h = (h * dpi).round().max(1.0) as u32;
        let tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("axiom_ui_headless_backdrop_target"),
            size: wgpu::Extent3d {
                width: phys_w,
                height: phys_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            backdrop_rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(phys_w * 4),
                rows_per_image: Some(phys_h),
            },
            wgpu::Extent3d {
                width: phys_w,
                height: phys_h,
                depth_or_array_layers: 1,
            },
        );
        let vp = UiViewport::full(phys_w, phys_h, dpi);
        let renderer = self.session.embedded_renderer.as_mut().unwrap();
        let stats = renderer
            .render_to_texture(
                &ctx.device,
                &ctx.queue,
                &tex,
                vp,
                &dl,
                self.session.fonts.as_ref(),
                None, // LoadOp::Load! Preserves 3D backdrop through ViewportHole!
            )
            .map_err(|e| anyhow!("render_to_texture over backdrop failed: {e}"))?;
        let img =
            axiom_ui_render::readback_texture_rgba8(&ctx.device, &ctx.queue, &tex, phys_w, phys_h)
                .map_err(|e| anyhow!("readback_texture_rgba8 failed: {e}"))?;
        Ok((img, stats))
    }

    pub fn render_gpu_over_backdrop_png(
        &mut self,
        w: f32,
        h: f32,
        dpi: f32,
        backdrop_rgba: &[u8],
        path: impl AsRef<Path>,
    ) -> Result<(CpuImage, GpuFrameStats)> {
        let (img, stats) = self.render_gpu_over_backdrop(w, h, dpi, backdrop_rgba)?;
        if let Some(parent) = path.as_ref().parent() {
            std::fs::create_dir_all(parent)?;
        }
        img.save_png(path.as_ref())
            .map_err(|e| anyhow!("save_png failed: {e}"))?;
        Ok((img, stats))
    }

    pub fn set_texture_size(&mut self, texture_id: u32, width: u32, height: u32) {
        self.session.set_texture_size(texture_id, width, height);
    }

    pub fn apply_patch_aul(&mut self, patch_src: &str) -> Result<()> {
        self.session.apply_patch_aul(patch_src)?;
        self.refresh_if_sized()?;
        Ok(())
    }

    /// Render the current UI via real hardware `wgpu 24` offscreen GPU readback!
    pub fn render_gpu(&mut self, w: f32, h: f32, dpi: f32) -> Result<(CpuImage, GpuFrameStats)> {
        let dl = self.frame(w, h)?;
        if self.gpu_ctx.is_none() {
            self.gpu_ctx = Some(
                HeadlessGpuContext::new()
                    .map_err(|e| anyhow!("no hardware wgpu adapter available: {e}"))?,
            );
        }
        let ctx = self.gpu_ctx.as_ref().unwrap();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        self.session
            .ensure_embedded_renderer(&ctx.device, &ctx.queue, format);
        let renderer = self.session.embedded_renderer.as_mut().unwrap();
        renderer
            .render_offscreen_readback(
                ctx,
                &dl,
                self.session.fonts.as_ref(),
                dpi,
                Some(Color::rgb(16, 19, 25)),
            )
            .map_err(|e| anyhow!("render_offscreen_readback failed: {e}"))
    }

    /// Render via hardware `wgpu 24` and save directly to a PNG file!
    pub fn render_gpu_png(
        &mut self,
        w: f32,
        h: f32,
        dpi: f32,
        path: impl AsRef<Path>,
    ) -> Result<(CpuImage, GpuFrameStats)> {
        let (img, stats) = self.render_gpu(w, h, dpi)?;
        if let Some(parent) = path.as_ref().parent() {
            std::fs::create_dir_all(parent)?;
        }
        img.save_png(path.as_ref())
            .map_err(|e| anyhow!("save_png failed: {e}"))?;
        Ok((img, stats))
    }

    fn refresh_if_sized(&mut self) -> Result<()> {
        if let Some((w, h)) = self.last_size {
            let _ = self.session.resolve_display_list(w, h, 0.0)?;
        }
        Ok(())
    }
}

fn is_optional_builtin_action(name: &str) -> bool {
    matches!(
        name,
        "tree_toggle"
            | "tree_rename"
            | "tree_reparent"
            | "table_cell"
            | "tab_close"
            | "dock_select"
            | "dock_close"
            | "dock_change"
            | "window_close"
            | "number_commit"
            | "drop"
            | "context_menu"
    ) || name.starts_with("sort:")
        || name.starts_with("menu:")
        || name.starts_with("context:")
}
