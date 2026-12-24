//! Unified Production Retained UI Pipeline (`P1.1`, `GRAM-03`, `INT-02`, `M8.1`).
//!
//! Connects a single canonical `CompiledTemplate` (authored via AUL -> `AuthorDocument` ->
//! `compile_document`) through ALL runtime phases without any disconnected secondary runtime:
//!
//! `CompiledTemplate`
//!   -> `InstanceTree::reconcile` (keyed identity, schema hash, cancel/blur/unmount)
//!   -> `AnimationEngine::step` + automatic `IrNode.transitions` tweens + `ReactiveGraph::evaluate_all`
//!   -> Incremental dirty-flag cache (idle frames hit cache; paint-only changes skip layout!)
//!   -> `resolve_property` cascade (default -> theme -> style -> local -> instance_override -> binding -> states -> animations)
//!   -> `compute_layout` (using registered `LayoutRegistry` algorithms + `WidgetPaintProvider::preferred_size`)
//!   -> Hierarchical `HitNode` tree construction (transforms, clips, scroll offset, non-rectangular polygons)
//!   -> `GestureArbiter` + `dispatch_event_on_surface` + `WidgetPaintProvider` interactive hooks + bounded `BehaviorCmd` VM
//!   -> `DisplayList` emission (generic primitives, `SkinDef`, `Layer`/`Mask`/`Filter`/`Group`/`Clip`/`Material`/`ExternalSurface`/`ViewportHole`, and registered `WidgetPaintProvider` extensions)
//!   -> Live `CoreAccessibleNode` accessibility snapshot (`DESK-03`).

use crate::animation::{AnimationEngine, ClockDomain};
use crate::behavior::{
    execute_authoring_commands, typed_state_to_expr, CommandPermissions, ExecutionBudget,
};
use crate::catalog::Catalog;
use crate::display_list::{
    BlendMode, DisplayCmd, DisplayList, DropShadow, FilterOp, PaintFill, ResourceHandle,
    StrokeStyle, TextAlign,
};
use crate::expr::{eval_expr_budgeted, parse_expr, ExprEnv, ExprVal};
use crate::hit::{hit_test, HitNode};
use crate::ir::{CompiledTemplate, InteractionState, IrNode, PropValue, RepeatSpec, SkinDef};
use crate::layout::{
    compute_layout, AlignItems, Anchor, HeuristicTextMeasurer, JustifyContent, LayoutNode,
    LayoutOutput, LayoutRegistry, LayoutStyle, TextMeasurer,
};
use crate::runtime::{
    dispatch_event_on_surface, resolve_property, AnimComposeMode, CascadeInput, EventPhase,
    GestureAction, GestureArbiter, HostWriteCommand, InstanceId, InstanceSpec, InstanceTree,
    LifecycleEvent, ReactiveGraph,
};
use crate::skin::eval_skin_display_cmds;
use crate::types::{
    ActionRef, Affine2D, Color, ColorProfile, CoreAccessibleNode, FillRule, Insets, KeyModifiers,
    Length, PointerButton, Rect, Shape, TypedValue, UiError, UiKeyEvent,
};
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Request emitted by an interactive widget (e.g. `FilePicker`) asking the host/platform to
/// open a native OS file dialog (`M8.1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDialogRequest {
    pub author_id: String,
    pub bind_path: Option<String>,
    /// `"open_file"`, `"open_folder"`, or `"save_file"`.
    pub mode: String,
    pub title: String,
}

/// Non-dispatching hit-test query result (`B2`, `G-15`, `M10a`).
///
/// Allows embedded hosts (e.g. game engines, editors) to decide pointer ownership BEFORE
/// dispatching input events, cleanly distinguishing interactive controls, opaque panel
/// chrome that blocks 3D clicks, and transparent `ViewportHole` cutouts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiHitResult {
    pub author_id: String,
    pub kind: String,
    /// True if the hit node is an interactive widget or carries an action/binding/handler.
    pub interactive: bool,
    /// True if the hit node should block pointer clicks from falling through to a 3D viewport.
    pub blocks_pointer: bool,
    /// True if the hit node is a transparent `ViewportHole` cutout.
    pub viewport_hole: bool,
}

/// Read-only paint context delivered to `WidgetPaintProvider::emit_display_cmds_ctx` (`M8.1`, `M8.5`).
pub struct WidgetPaintCtx<'a> {
    pub author_id: &'a str,
    pub kind: &'a str,
    pub rect: Rect,
    pub props: &'a IndexMap<String, TypedValue>,
    pub state: &'a IndexMap<String, TypedValue>,
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    /// True only when focus was acquired via keyboard navigation (`:focus-visible`, `G-16`, `M10a`).
    pub focus_visible: bool,
    pub disabled: bool,
    pub theme: &'a str,
    pub elapsed_time_s: f32,
    pub ime_preedit: &'a str,
    pub text_measurer: &'a dyn TextMeasurer,
}

/// Typed drag payload carried by the framework Drag & Drop system (`C5`, `G-45`, `M10b`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DragPayload {
    /// Semantic kind matched against target `drop_accept` (e.g. `"asset"`, `"entity"`, `"tree_node"`, `"dock_pane"`).
    pub kind: String,
    /// Opaque payload data (e.g. asset path, entity ID, pane ID).
    pub data: String,
    /// Short human-readable label displayed inside the drag ghost pill.
    pub label: String,
}

/// Live in-flight drag operation tracked by `UnifiedUiEngine` (`C5`, `G-45`).
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveDrag {
    pub surface_id: u64,
    pub pointer_id: u32,
    pub source_author_id: String,
    pub payload: DragPayload,
    pub start_pos: [f32; 2],
    pub current_pos: [f32; 2],
    pub hovered_target: Option<String>,
    pub hovered_target_rect: Option<Rect>,
    pub hovered_is_viewport_hole: bool,
    pub accepted: bool,
}

/// Structured Drag & Drop lifecycle event emitted into `FrameInputOutcome::drag_drop_events` (`C5`).
#[derive(Debug, Clone, PartialEq)]
pub enum DragDropEvent {
    DragStart {
        source_id: String,
        payload: DragPayload,
        x: f32,
        y: f32,
    },
    DragOver {
        source_id: String,
        target_id: Option<String>,
        payload: DragPayload,
        accepted: bool,
        on_viewport_hole: bool,
        x: f32,
        y: f32,
    },
    Drop {
        source_id: String,
        target_id: String,
        payload: DragPayload,
        on_viewport_hole: bool,
        x: f32,
        y: f32,
    },
    DragCancel {
        source_id: String,
        payload: DragPayload,
    },
    /// Emitted when an in-flight drag is released outside this session's viewport so the host
    /// can route the payload to another panel session or 3D viewport (`A3`, `G-102`).
    DropExternal {
        source_id: String,
        payload: DragPayload,
        x: f32,
        y: f32,
    },
}

/// Active tooltip overlay descriptor reported by a session so a host overlay session can paint
/// auto-wrapped tooltips that extend beyond a clipped panel session's bounds (`A1`, `G-100`, `G-84`).
#[derive(Debug, Clone, PartialEq)]
pub struct TooltipOverlay {
    pub text: String,
    pub pointer_pos: [f32; 2],
    pub max_width: Option<f32>,
}

#[derive(Debug, Clone)]
struct DragCandidate {
    surface_id: u64,
    pointer_id: u32,
    source_author_id: String,
    payload: DragPayload,
    start_pos: [f32; 2],
}

/// Mutable interaction context delivered to `WidgetPaintProvider` event hooks (`M8.1`, `M8.5`, `M10b`).
pub struct WidgetEventCtx<'a> {
    pub author_id: &'a str,
    pub kind: &'a str,
    pub rect: Rect,
    /// Bounding rect of the widget's parent container (falls back to `viewport`, `A2`, `G-101`).
    pub parent_rect: Rect,
    pub props: &'a IndexMap<String, TypedValue>,
    pub state: &'a mut IndexMap<String, TypedValue>,
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
    /// True on `pointerup` ONLY when the same `(surface_id, pointer_id, button)` pressed
    /// on this widget (or a descendant) AND released while still over this widget's hit shape (`M8.5`).
    pub press_matched: bool,
    /// Active keyboard modifiers (e.g. `Ctrl`/`Shift` for multi-select & Shift+wheel — `C1`, `C2`, `N6`).
    pub modifiers: KeyModifiers,
    /// Logical viewport bounds for popup/menu/floating-window clamping (`C7`, `N5`, `N9`).
    pub viewport: Rect,
    pub bind_path: Option<&'a str>,
    pub action: Option<&'a ActionRef>,
    pub clipboard_text: &'a str,
    pub text_measurer: &'a dyn TextMeasurer,
    /// Currently active framework drag, if any (`C5`).
    pub active_drag: Option<&'a ActiveDrag>,
    pub emitted_actions: Vec<ActionRef>,
    pub write_proposals: Vec<(String, TypedValue)>,
    pub request_capture: Option<bool>,
    pub clipboard_write: Option<String>,
    pub request_file_dialog: Option<FileDialogRequest>,
    /// Widget-initiated framework drag request (e.g. `TreeView` row or `Dock` tab — `C2`, `C5`, `C6`).
    pub start_drag: Option<DragPayload>,
    /// Widget-initiated request to open a `ContextMenu` by author ID at `(x, y)` (`C7`).
    pub open_context_menu: Option<(String, f32, f32)>,
    pub dirty_layout: bool,
    pub dirty_paint: bool,
}

impl<'a> WidgetEventCtx<'a> {
    /// Propose a typed write to this widget's bound host path (`<->`), if bound.
    pub fn propose_bind_write(&mut self, value: TypedValue) {
        if let Some(path) = self.bind_path {
            self.write_proposals.push((path.to_string(), value));
        }
    }

    /// Emit the node's authored `->` action, if present.
    pub fn emit_node_action(&mut self) {
        if let Some(act) = self.action {
            self.emitted_actions.push(act.clone());
        }
    }
}

/// Extension hook allowing standard AND custom widgets registered in `Catalog` (e.g. `Button`,
/// `Slider`, `Input`, `TableView`, `CurveEditor`, `NodeCanvas`) to paint pure `DisplayCmd`s,
/// declare custom hit shapes, report intrinsic sizing/accessibility/cursor metadata, and handle
/// pointer/wheel/keyboard/text events through the unified pipeline without adding widget-name
/// switches to `axiom-ui-core` or `axiom-ui-render` (`GRAM-03`, `INT-02`, `M8.1`).
pub trait WidgetPaintProvider: Send + Sync {
    fn hit_shape(&self, rect: Rect, _props: &IndexMap<String, TypedValue>) -> Shape {
        Shape::Rect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            radius: 0.0,
        }
    }

    /// Optional state-aware hit shape (e.g. expanded dropdowns/menus). Defaults to `hit_shape`.
    fn hit_shape_with_state(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Shape {
        self.hit_shape(rect, props)
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    );

    /// Context-aware paint hook giving access to hover/press/focus/disabled/theme/IME state.
    /// Defaults to forwarding to `emit_display_cmds` for full backwards compatibility.
    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        self.emit_display_cmds(ctx.rect, ctx.props, ctx.state, out);
    }

    /// Optional top-layer overlay paint hook (e.g. open dropdowns, menus, tooltips) appended
    /// after the entire tree so overlays always render above later siblings (`M8.2`).
    fn emit_overlay_cmds_ctx(&self, _ctx: &WidgetPaintCtx<'_>, _out: &mut Vec<DisplayCmd>) {}

    /// Optional top-layer overlay hit shape corresponding to `emit_overlay_cmds_ctx` (`M8.2`).
    fn overlay_hit_shape(
        &self,
        _rect: Rect,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<Shape> {
        None
    }

    /// Optional intrinsic/preferred logical size `(w, h)` used when `w`/`h` are `auto`.
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        None
    }

    /// `TextMeasurer`-aware preferred size hook so widgets (e.g. `Button`, `Badge`, `Link`)
    /// size tightly to real shaped font widths instead of character-count estimates (`G-65`, `M10d`).
    fn preferred_size_measured(
        &self,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        _measurer: &dyn TextMeasurer,
    ) -> Option<(f32, f32)> {
        self.preferred_size(props, state)
    }

    /// Whether this widget participates in keyboard focus & `Tab` traversal.
    fn is_focusable(&self) -> bool {
        false
    }

    /// Semantic accessibility role (e.g. `"button"`, `"slider"`, `"text_input"`, `"check_box"`).
    fn accessible_role(&self) -> Option<&'static str> {
        None
    }

    /// Cursor icon name when hovered (`"default"`, `"pointer"`, `"text"`, `"ew-resize"`, `"ns-resize"`, `"grab"`, `"grabbing"`).
    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        None
    }

    /// Optional logical caret/input rect for OS IME candidate window positioning when focused.
    fn ime_cursor_area(
        &self,
        _rect: Rect,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<Rect> {
        None
    }

    /// Measured IME candidate rect hook receiving the active `TextMeasurer` (`M8.5`).
    fn ime_cursor_area_measured(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        _measurer: &dyn TextMeasurer,
    ) -> Option<Rect> {
        self.ime_cursor_area(rect, props, state)
    }

    /// Interactive pointer hook (`"pointerdown"`, `"pointermove"`, `"pointerup"`, `"pointercancel"`).
    /// Return `true` if handled.
    fn on_pointer_event(
        &self,
        _ctx: &mut WidgetEventCtx<'_>,
        _kind: &str,
        _button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        false
    }

    /// Mouse wheel / trackpad scroll hook (`dx`, `dy` in logical pixels). Return `true` if consumed.
    fn on_wheel(&self, _ctx: &mut WidgetEventCtx<'_>, _dx: f32, _dy: f32) -> bool {
        false
    }

    /// Keyboard input hook delivered to the focused widget (or bubbling ancestor). Return `true` if consumed.
    fn on_key(&self, _ctx: &mut WidgetEventCtx<'_>, _key: &UiKeyEvent) -> bool {
        false
    }

    /// Text / IME commit hook delivered to the focused widget. Return `true` if consumed.
    fn on_text_input(&self, _ctx: &mut WidgetEventCtx<'_>, _text: &str) -> bool {
        false
    }

    /// Optional container child-rect override hook for rich composite widgets (e.g. `Dock`,
    /// `FloatingWindow`, `Popup`) (`C6`, `N5`, `N9`).
    ///
    /// Returns `Some(map)` mapping each direct child's `author_id` to `Some(sub_rect)` (visible,
    /// re-laid-out inside `sub_rect`) or `None` (hidden, e.g. inactive tab or closed popup).
    fn layout_children_override(
        &self,
        _rect: Rect,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
        _child_ids: &[String],
    ) -> Option<IndexMap<String, Option<Rect>>> {
        None
    }
}

#[derive(Default, Clone)]
pub struct WidgetPaintRegistry {
    providers: IndexMap<String, Arc<dyn WidgetPaintProvider>>,
}

impl WidgetPaintRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, kind: impl Into<String>, provider: Arc<dyn WidgetPaintProvider>) {
        self.providers.insert(kind.into(), provider);
    }

    pub fn get(&self, kind: &str) -> Option<&Arc<dyn WidgetPaintProvider>> {
        self.providers.get(kind)
    }

    pub fn contains(&self, kind: &str) -> bool {
        self.providers.contains_key(kind)
    }

    pub fn len(&self) -> usize {
        self.providers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.providers.is_empty()
    }
}

/// Incremental pipeline performance counters exposed directly on `UnifiedUiEngine` (`M8.1`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnifiedFrameCounters {
    pub total_frames: u64,
    pub cache_hit_frames: u64,
    pub layout_passes: u64,
    pub paint_passes: u64,
}

/// Result returned from a single pointer, wheel, keyboard, or text interaction through `UnifiedUiEngine`.
#[derive(Debug, Clone, Default)]
pub struct FrameInputOutcome {
    pub hit_author_id: Option<String>,
    pub effective_target: Option<InstanceId>,
    pub emitted_actions: Vec<ActionRef>,
    pub write_proposals: Vec<HostWriteCommand>,
    pub dispatch_trace: Vec<(EventPhase, InstanceId)>,
    pub gestures: Vec<GestureAction>,
    pub consumed: bool,
    pub clipboard_write: Option<String>,
    pub file_dialog_requests: Vec<FileDialogRequest>,
    /// Structured framework Drag & Drop events (`C5`, `G-45`).
    pub drag_drop_events: Vec<DragDropEvent>,
    /// Rejected reactive binding writes (never silently dropped, `M8.5`).
    pub rejected_writes: Vec<(String, String)>,
}

/// One unified retained UI runtime driven strictly by canonical `CompiledTemplate`s (`P1.1`, `M8.1`).
pub struct UnifiedUiEngine {
    pub catalog: Catalog,
    pub layout_registry: LayoutRegistry,
    pub widget_registry: WidgetPaintRegistry,
    pub template: CompiledTemplate,
    active_root: IrNode,
    has_repeat_nodes: bool,
    repeat_sources: IndexSet<String>,
    last_repeat_revs: IndexMap<String, u64>,
    borrowed_list_props: IndexMap<InstanceId, Vec<(String, String)>>,
    pub instances: InstanceTree,
    pub reactive: ReactiveGraph,
    pub animations: AnimationEngine,
    pub gestures: GestureArbiter,
    pub skins: IndexMap<String, SkinDef>,
    pub permissions: CommandPermissions,
    pub instance_overrides: IndexMap<String, IndexMap<String, PropValue>>,
    pub hovered: IndexSet<InstanceId>,
    pub pressed: IndexSet<InstanceId>,
    pub resolved_props: IndexMap<InstanceId, IndexMap<String, TypedValue>>,
    pub layout: LayoutOutput,
    pub hit_tree: Vec<HitNode>,
    query_hit_tree: Vec<HitNode>,
    pub last_lifecycle: Vec<LifecycleEvent>,
    pub counters: UnifiedFrameCounters,
    pub elapsed_time_s: f32,
    pub clipboard_text: String,
    pub pending_clipboard_write: Option<String>,
    pub pending_file_dialogs: Vec<FileDialogRequest>,
    pub ime_preedit: String,
    pub ime_preedit_cursor: Option<(usize, usize)>,
    pub current_modifiers: KeyModifiers,
    drag_candidate: Option<DragCandidate>,
    active_drag: Option<ActiveDrag>,
    /// Optional external drag overlay rendered by a full-window host overlay session (`A3`, `G-102`).
    external_drag: Option<ActiveDrag>,
    /// When `true`, suppress drawing tooltips inside this session so a full-window host overlay
    /// session can draw them via [`Self::active_tooltip_overlay`] (`A1`, `G-100`, `G-84`).
    pub suppress_tooltip_overlay: bool,
    /// Optional external tooltip rendered by a full-window host overlay session (`A1`, `G-100`, `G-84`).
    external_tooltip: Option<TooltipOverlay>,
    hidden_override_nodes: IndexSet<String>,
    text_measurer: Arc<dyn TextMeasurer>,
    active_press_chains: IndexMap<(u64, u32, PointerButton), Vec<InstanceId>>,
    id_to_node_index: IndexMap<InstanceId, Vec<usize>>,
    focus_order: Vec<InstanceId>,
    focus_visible: bool,
    last_focus_visible: bool,
    last_pointer_down: Option<(u64, PointerButton, InstanceId, [f32; 2], u64)>,
    dirty_layout: bool,
    dirty_paint: bool,
    has_time_materials: bool,
    has_spinners: bool,
    last_pointer_pos: [f32; 2],
    hover_target_for_tooltip: Option<InstanceId>,
    hover_started_ms: Option<u64>,
    last_time_ms: u64,
    tooltip_visible: bool,
    last_viewport: Option<Rect>,
    last_color_profile: Option<ColorProfile>,
    last_reactive_rev: u64,
    last_hovered: IndexSet<InstanceId>,
    last_pressed: IndexSet<InstanceId>,
    last_focus: Option<InstanceId>,
    last_bindings: IndexMap<String, TypedValue>,
    last_overrides: IndexMap<String, IndexMap<String, PropValue>>,
    cached_display_list: Option<DisplayList>,
}

impl UnifiedUiEngine {
    pub fn new(
        template: CompiledTemplate,
        catalog: Catalog,
        layout_registry: LayoutRegistry,
        widget_registry: WidgetPaintRegistry,
    ) -> Result<Self, UiError> {
        let skins = template.skins.clone();
        let active_root = template.root.clone();
        let mut repeat_sources = IndexSet::new();
        collect_repeat_sources(&template.root, &mut repeat_sources);
        let has_repeat_nodes = tree_has_repeat(&template.root);
        let mut eng = Self {
            catalog,
            layout_registry,
            widget_registry,
            template,
            active_root,
            has_repeat_nodes,
            repeat_sources,
            last_repeat_revs: IndexMap::new(),
            borrowed_list_props: IndexMap::new(),
            instances: InstanceTree::new(),
            reactive: ReactiveGraph::new(),
            animations: AnimationEngine::new(),
            gestures: GestureArbiter::default(),
            skins,
            permissions: CommandPermissions::default(),
            instance_overrides: IndexMap::new(),
            hovered: IndexSet::new(),
            pressed: IndexSet::new(),
            resolved_props: IndexMap::new(),
            layout: LayoutOutput::default(),
            hit_tree: Vec::new(),
            query_hit_tree: Vec::new(),
            last_lifecycle: Vec::new(),
            counters: UnifiedFrameCounters::default(),
            elapsed_time_s: 0.0,
            clipboard_text: String::new(),
            pending_clipboard_write: None,
            pending_file_dialogs: Vec::new(),
            ime_preedit: String::new(),
            ime_preedit_cursor: None,
            current_modifiers: KeyModifiers::default(),
            drag_candidate: None,
            active_drag: None,
            external_drag: None,
            suppress_tooltip_overlay: false,
            external_tooltip: None,
            hidden_override_nodes: IndexSet::new(),
            text_measurer: Arc::new(HeuristicTextMeasurer),
            active_press_chains: IndexMap::new(),
            id_to_node_index: IndexMap::new(),
            focus_order: Vec::new(),
            focus_visible: false,
            last_focus_visible: false,
            last_pointer_down: None,
            dirty_layout: true,
            dirty_paint: true,
            has_time_materials: false,
            has_spinners: false,
            last_pointer_pos: [0.0, 0.0],
            hover_target_for_tooltip: None,
            hover_started_ms: None,
            last_time_ms: 0,
            tooltip_visible: false,
            last_viewport: None,
            last_color_profile: None,
            last_reactive_rev: u64::MAX,
            last_hovered: IndexSet::new(),
            last_pressed: IndexSet::new(),
            last_focus: None,
            last_bindings: IndexMap::new(),
            last_overrides: IndexMap::new(),
            cached_display_list: None,
        };
        eng.sync_template_reconcile()?;
        Ok(eng)
    }

    /// Inject a native shaped `TextMeasurer` (e.g. `FontSystem`) so widgets share identical
    /// HarfBuzz caret/selection/hit coordinates with the renderer (`M8.5`).
    pub fn set_text_measurer(&mut self, measurer: Arc<dyn TextMeasurer>) {
        self.text_measurer = measurer;
        self.dirty_layout = true;
        self.dirty_paint = true;
    }

    /// Cancel all active presses, pointer captures, gestures, and IME preedit for a surface
    /// (called on OS focus loss or window blur, `M8.5`).
    pub fn cancel_surface_interactions(&mut self, surface_id: u64) {
        self.active_press_chains
            .retain(|(sid, _, _), _| *sid != surface_id);
        if !self.pressed.is_empty() {
            self.pressed.clear();
            self.dirty_paint = true;
        }
        let stale_ptrs: Vec<u32> = self
            .instances
            .surface_capture
            .keys()
            .filter_map(|(sid, pid)| (*sid == surface_id).then_some(*pid))
            .collect();
        for pid in stale_ptrs {
            self.instances.release_capture_on_surface(surface_id, pid);
            self.gestures.cancel_pointer(pid);
        }
        if !self.ime_preedit.is_empty() || self.ime_preedit_cursor.is_some() {
            self.ime_preedit.clear();
            self.ime_preedit_cursor = None;
            self.dirty_paint = true;
        }
        if self.drag_candidate.take().is_some() || self.active_drag.take().is_some() {
            self.dirty_paint = true;
        }
    }

    /// Update tracked keyboard modifiers (`Ctrl`/`Shift`/`Alt`/`Meta`) for pointer multi-select
    /// and `Shift+wheel` horizontal scrolling (`C1`, `C2`, `N6`).
    pub fn set_modifiers(&mut self, modifiers: KeyModifiers) {
        self.current_modifiers = modifiers;
    }

    /// Return the currently active framework drag operation, if any (`C5`).
    pub fn active_drag(&self) -> Option<&ActiveDrag> {
        self.active_drag.as_ref()
    }

    /// Programmatically open a `ContextMenu` or `Popup` node at `(x, y)` (`C7`, `N9`).
    pub fn open_context_menu(&mut self, author_id: &str, x: f32, y: f32) -> bool {
        let Some(id) = self.instance_id_by_author(author_id) else {
            return false;
        };
        if let Some(st) = self.instances.state_mut(&id) {
            st.insert("open".into(), TypedValue::Bool(true));
            st.insert("popup_x".into(), TypedValue::Float(x as f64));
            st.insert("popup_y".into(), TypedValue::Float(y as f64));
            st.shift_remove("hovered_path");
            self.dirty_paint = true;
            return true;
        }
        false
    }

    /// Close all currently open popups, context menus, combobox dropdowns, and menu bar dropdowns (`C7`, `N9`).
    pub fn close_overlays(&mut self) -> bool {
        let mut closed_any = false;
        let ids: Vec<InstanceId> = self.id_to_node_index.keys().cloned().collect();
        for inst_id in ids {
            let Some(path) = self.id_to_node_index.get(&inst_id) else {
                continue;
            };
            let Some(node) = node_at_path(&self.active_root, path) else {
                continue;
            };
            let kind = node.kind.as_str();
            if matches!(
                kind,
                "ContextMenu" | "Menu" | "Popup" | "ComboBox" | "ColorPicker"
            ) {
                let prop_open = matches!(
                    self.resolved_props
                        .get(&inst_id)
                        .and_then(|p| p.get("open")),
                    Some(TypedValue::Bool(true))
                );
                let mut was_open = prop_open;
                if let Some(st) = self.instances.state_mut(&inst_id) {
                    if matches!(st.get("open"), Some(TypedValue::Bool(true))) || prop_open {
                        st.insert("open".into(), TypedValue::Bool(false));
                        st.shift_remove("hovered_path");
                        was_open = true;
                    }
                }
                if was_open {
                    if matches!(kind, "Popup" | "ContextMenu" | "Menu") {
                        if let Some(bp) = &node.bind {
                            let _ = self.reactive.request_write(bp, TypedValue::Bool(false));
                        }
                    }
                    closed_any = true;
                }
            } else if kind == "MenuBar" {
                if let Some(st) = self.instances.state_mut(&inst_id) {
                    if st.get("open_menu").is_some()
                        || matches!(st.get("menu_open"), Some(TypedValue::Bool(true)))
                    {
                        st.shift_remove("open_menu");
                        st.insert("menu_open".into(), TypedValue::Bool(false));
                        st.shift_remove("hovered_path");
                        closed_any = true;
                    }
                }
            }
        }
        if closed_any {
            self.dirty_paint = true;
        }
        closed_any
    }

    /// Return `true` when the UI has pending layout/paint/animation/spinner/tooltip work (`N14`).
    pub fn needs_repaint(&self) -> bool {
        self.dirty_layout
            || self.dirty_paint
            || self.has_time_materials
            || self.has_spinners
            || self.animations.active_count() > 0
            || self.active_drag.is_some()
            || self.cached_display_list.is_none()
            || self.reactive.revision() != self.last_reactive_rev
            || self.hovered != self.last_hovered
            || self.pressed != self.last_pressed
            || self.instances.focus != self.last_focus
            || self.focus_visible != self.last_focus_visible
            || self.instance_overrides != self.last_overrides
            || (self.hover_started_ms.is_some()
                && !self.tooltip_visible
                && self
                    .hover_target_for_tooltip
                    .as_ref()
                    .and_then(|id| self.resolve_tooltip_for(id))
                    .is_some())
    }

    /// Advance the hover/tooltip wall clock (ms) without triggering a full frame (`C3`, `N14`).
    pub fn tick_time(&mut self, now_ms: u64) -> bool {
        if now_ms > self.last_time_ms {
            self.last_time_ms = now_ms;
        }
        let mut changed = false;
        if let (Some(target), Some(started)) =
            (self.hover_target_for_tooltip.clone(), self.hover_started_ms)
        {
            if let Some((_, delay_ms)) = self.resolve_tooltip_for(&target) {
                let should_show = self.last_time_ms.saturating_sub(started) >= delay_ms;
                if should_show && !self.tooltip_visible {
                    self.tooltip_visible = true;
                    self.dirty_paint = true;
                    changed = true;
                }
            } else if self.tooltip_visible {
                self.tooltip_visible = false;
                self.dirty_paint = true;
                changed = true;
            }
        } else if self.tooltip_visible {
            self.tooltip_visible = false;
            self.dirty_paint = true;
            changed = true;
        }
        changed
    }

    /// Return the currently visible tooltip text, if any (`C3`, `G-43`).
    pub fn active_tooltip(&self) -> Option<String> {
        if !self.tooltip_visible {
            return None;
        }
        let target = self.hover_target_for_tooltip.as_ref()?;
        self.resolve_tooltip_for(target).map(|(text, _)| text)
    }

    /// Return the currently visible tooltip with its local pointer anchor and optional `tooltip_max_width`
    /// so a host can render it on an unclipped window overlay (`A1`, `G-100`, `G-84`).
    pub fn active_tooltip_overlay(&self) -> Option<TooltipOverlay> {
        if !self.tooltip_visible {
            return None;
        }
        let target = self.hover_target_for_tooltip.as_ref()?;
        let (text, _) = self.resolve_tooltip_for(target)?;
        let max_width = self.resolve_tooltip_max_width_for(target);
        Some(TooltipOverlay {
            text,
            pointer_pos: self.last_pointer_pos,
            max_width,
        })
    }

    /// Set or clear an external tooltip (typically forwarded from a clipped panel session)
    /// to be painted over this session's full viewport (`A1`, `G-100`, `G-84`).
    pub fn set_external_tooltip(&mut self, overlay: Option<TooltipOverlay>) {
        if self.external_tooltip != overlay {
            self.external_tooltip = overlay;
            self.dirty_paint = true;
        }
    }

    /// Take ownership of any live drag started inside this session for cross-session handoff (`A3`, `G-102`).
    pub fn take_active_drag(&mut self) -> Option<ActiveDrag> {
        let drag = self.active_drag.take();
        if drag.is_some() {
            self.dirty_paint = true;
        }
        drag
    }

    /// Set or clear an external drag ghost pill rendered over this overlay session (`A3`, `G-102`).
    pub fn set_external_drag_overlay(&mut self, drag: Option<ActiveDrag>) {
        if self.external_drag != drag {
            self.external_drag = drag;
            self.dirty_paint = true;
        }
    }

    /// Preview an external drag payload hovering `(x, y)` inside this target session (`A3`, `G-102`).
    pub fn external_drag_over(
        &mut self,
        payload: &DragPayload,
        x: f32,
        y: f32,
    ) -> FrameInputOutcome {
        let mut outcome = FrameInputOutcome::default();
        let (ht, hr, is_hole, acc) = self.resolve_drop_target_at(x, y, &payload.kind, "");
        self.external_drag = Some(ActiveDrag {
            surface_id: 1,
            pointer_id: 1,
            source_author_id: String::new(),
            payload: payload.clone(),
            start_pos: [x, y],
            current_pos: [x, y],
            hovered_target: ht.clone(),
            hovered_target_rect: hr,
            hovered_is_viewport_hole: is_hole,
            accepted: acc,
        });
        self.dirty_paint = true;
        outcome.drag_drop_events.push(DragDropEvent::DragOver {
            source_id: String::new(),
            target_id: ht,
            payload: payload.clone(),
            accepted: acc,
            on_viewport_hole: is_hole,
            x,
            y,
        });
        outcome.consumed = acc;
        outcome
    }

    /// Deliver an external drag payload dropped at `(x, y)` inside this target session (`A3`, `G-102`).
    pub fn external_drop(&mut self, payload: DragPayload, x: f32, y: f32) -> FrameInputOutcome {
        let mut outcome = FrameInputOutcome::default();
        self.external_drag = None;
        self.dirty_paint = true;
        let (ht, _hr, is_hole, acc) = self.resolve_drop_target_at(x, y, &payload.kind, "");
        if acc {
            if let Some(tid) = ht {
                outcome.drag_drop_events.push(DragDropEvent::Drop {
                    source_id: String::new(),
                    target_id: tid.clone(),
                    payload: payload.clone(),
                    on_viewport_hole: is_hole,
                    x,
                    y,
                });
                outcome.emitted_actions.push(ActionRef {
                    name: "drop".into(),
                    args: vec![tid.clone(), payload.kind.clone(), payload.data.clone()],
                });
                if let Some(target_inst) = self.instance_id_by_author(&tid) {
                    if let Some(path) = self.id_to_node_index.get(&target_inst).cloned() {
                        if let Some(ir_node) = node_at_path(&self.active_root, &path).cloned() {
                            if let Some(act) = &ir_node.action {
                                outcome.emitted_actions.push(self.interpolate_action(act));
                            }
                        }
                    }
                }
                outcome.consumed = true;
            }
        }
        outcome
    }

    fn resolve_tooltip_max_width_for(&self, inst_id: &InstanceId) -> Option<f32> {
        for candidate in self.ancestor_chain(inst_id) {
            if let Some(props) = self.resolved_props.get(&candidate) {
                if let Some(v) = prop_f32(props, "tooltip_max_width") {
                    if v > 0.0 {
                        return Some(v);
                    }
                }
            }
        }
        None
    }

    fn parent_rect_for(&self, inst_id: &InstanceId, fallback: Rect) -> Rect {
        self.instances
            .nodes
            .get(inst_id)
            .and_then(|n| n.parent.as_ref())
            .and_then(|p| self.layout.rects.get(&p.author_id))
            .copied()
            .unwrap_or(fallback)
    }

    /// Resolve tooltip text + delay (ms) for `inst_id`, honoring widget-dynamic `__hover_tooltip`
    /// (e.g. `TextArea` diagnostics), `disabled_tooltip` when disabled, and ancestor fallback (`C3`, `G-43`).
    fn resolve_tooltip_for(&self, inst_id: &InstanceId) -> Option<(String, u64)> {
        if let Some(st) = self.instances.state(inst_id) {
            if let Some(TypedValue::String(dyn_tt)) = st.get("__hover_tooltip") {
                if !dyn_tt.is_empty() {
                    let delay = self
                        .resolved_props
                        .get(inst_id)
                        .and_then(|p| p.get("tooltip_delay_ms"))
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(200.0)
                        .max(0.0) as u64;
                    return Some((dyn_tt.clone(), delay));
                }
            }
        }
        for candidate in self.ancestor_chain(inst_id) {
            let Some(path) = self.id_to_node_index.get(&candidate) else {
                continue;
            };
            let Some(ir_node) = node_at_path(&self.active_root, path) else {
                continue;
            };
            let props = self.resolved_props.get(&candidate);
            let disabled = is_node_disabled(ir_node, props);
            let delay = props
                .and_then(|p| p.get("tooltip_delay_ms"))
                .and_then(TypedValue::as_f64)
                .unwrap_or(400.0)
                .max(0.0) as u64;
            if disabled {
                if let Some(dt) = props
                    .and_then(|p| p.get("disabled_tooltip"))
                    .and_then(TypedValue::as_str)
                    .filter(|s| !s.is_empty())
                {
                    return Some((dt.to_string(), delay));
                }
            }
            if let Some(tt) = props
                .and_then(|p| p.get("tooltip"))
                .and_then(TypedValue::as_str)
                .filter(|s| !s.is_empty())
            {
                return Some((tt.to_string(), delay));
            }
        }
        None
    }

    /// Programmatically set the 2D scroll offset of a `ScrollView` / `TableView` / `TreeView` (`N6`).
    pub fn scroll_to(&mut self, author_id: &str, x: f32, y: f32) -> bool {
        let Some(id) = self.instance_id_by_author(author_id) else {
            return false;
        };
        if let Some(st) = self.instances.state_mut(&id) {
            let max_x = st
                .get("__max_scroll_x")
                .and_then(TypedValue::as_f64)
                .unwrap_or(f64::INFINITY);
            let max_y = st
                .get("__max_scroll_y")
                .and_then(TypedValue::as_f64)
                .unwrap_or(f64::INFINITY);
            let cx = (x.max(0.0) as f64).min(max_x.max(0.0));
            let cy = (y.max(0.0) as f64).min(max_y.max(0.0));
            st.insert("scroll_x".into(), TypedValue::Float(cx));
            st.insert("scroll_y".into(), TypedValue::Float(cy));
            let at_bottom = max_y.is_finite() && (max_y - cy) <= 2.0;
            st.insert("__pinned_bottom".into(), TypedValue::Bool(at_bottom));
            st.insert("user_scrolled_up".into(), TypedValue::Bool(!at_bottom));
            self.dirty_paint = true;
            return true;
        }
        false
    }

    /// Read the current 2D scroll offset `(scroll_x, scroll_y)` of a node (`N6`).
    pub fn scroll_offset(&self, author_id: &str) -> Option<(f32, f32)> {
        let id = self.instance_id_by_author(author_id)?;
        let st = self.instances.state(&id)?;
        let sx = st
            .get("scroll_x")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        let sy = st
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        Some((sx, sy))
    }

    /// Return the live screen-space rectangle of `author_id` accounting for all ancestor
    /// `ScrollView` scroll offsets (`F3`, `G-76`).
    pub fn screen_rect(&self, author_id: &str) -> Option<Rect> {
        let inst_id = self.instance_id_by_author(author_id)?;
        let mut r = *self.layout.rects.get(author_id)?;
        for anc in self.ancestor_chain(&inst_id).into_iter().skip(1) {
            if let Some(st) = self.instances.state(&anc) {
                let sx = st
                    .get("scroll_x")
                    .and_then(TypedValue::as_f64)
                    .unwrap_or(0.0) as f32;
                let sy = st
                    .get("scroll_y")
                    .and_then(TypedValue::as_f64)
                    .unwrap_or(0.0) as f32;
                if sx != 0.0 || sy != 0.0 {
                    r.x -= sx;
                    r.y -= sy;
                }
            }
        }
        Some(r)
    }

    /// Return the visible (clipped) screen-space rectangle of `author_id`, intersecting its
    /// scrolled rect with all clipping/scrollable ancestors (`None` if fully clipped out, `F3`, `G-76`).
    pub fn visible_rect(&self, author_id: &str) -> Option<Rect> {
        let inst_id = self.instance_id_by_author(author_id)?;
        let mut vis = self.screen_rect(author_id)?;
        for anc in self.ancestor_chain(&inst_id).into_iter().skip(1) {
            let clips = self
                .id_to_node_index
                .get(&anc)
                .and_then(|p| node_at_path(&self.active_root, p))
                .is_some_and(|n| {
                    matches!(n.kind.as_str(), "ScrollView" | "Scroll")
                        || self.resolved_props.get(&anc).is_some_and(|pr| {
                            matches!(pr.get("clip"), Some(TypedValue::Bool(true)))
                                || matches!(
                                    pr.get("overflow").and_then(TypedValue::as_str),
                                    Some("hidden" | "scroll" | "auto")
                                )
                        })
                });
            if clips {
                let anc_r = self.screen_rect(&anc.author_id)?;
                vis = intersect_rects(vis, anc_r)?;
            }
        }
        Some(vis)
    }

    /// Adjust ancestor `ScrollView` scroll offsets by the minimum amount required to bring
    /// `author_id` fully into view (`F3`, `G-76`). Returns `true` if any scroll offset changed.
    pub fn scroll_into_view(&mut self, author_id: &str) -> bool {
        let Some(inst_id) = self.instance_id_by_author(author_id) else {
            return false;
        };
        let Some(mut cur_r) = self.layout.rects.get(author_id).copied() else {
            return false;
        };
        let ancestors: Vec<InstanceId> =
            self.ancestor_chain(&inst_id).into_iter().skip(1).collect();
        let mut changed = false;
        for anc in ancestors {
            let is_scroll = self
                .id_to_node_index
                .get(&anc)
                .and_then(|p| node_at_path(&self.active_root, p))
                .is_some_and(|n| matches!(n.kind.as_str(), "ScrollView" | "Scroll"))
                || self.instances.state(&anc).is_some_and(|st| {
                    st.contains_key("__max_scroll_y") || st.contains_key("__max_scroll_x")
                });
            if !is_scroll {
                continue;
            }
            let Some(vp) = self.layout.rects.get(&anc.author_id).copied() else {
                continue;
            };
            let (sx, sy, max_sx, max_sy) = {
                let Some(st) = self.instances.state(&anc) else {
                    continue;
                };
                (
                    st.get("scroll_x")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0) as f32,
                    st.get("scroll_y")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0) as f32,
                    st.get("__max_scroll_x")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(f64::INFINITY) as f32,
                    st.get("__max_scroll_y")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(f64::INFINITY) as f32,
                )
            };
            let mut new_sx = sx;
            let mut new_sy = sy;
            let vis_top = cur_r.y - sy;
            let vis_bottom = cur_r.bottom() - sy;
            if vis_top < vp.y {
                new_sy = (cur_r.y - vp.y).clamp(0.0, max_sy.max(0.0));
            } else if vis_bottom > vp.bottom() {
                new_sy = (cur_r.bottom() - vp.bottom()).clamp(0.0, max_sy.max(0.0));
            }
            let vis_left = cur_r.x - sx;
            let vis_right = cur_r.right() - sx;
            if vis_left < vp.x {
                new_sx = (cur_r.x - vp.x).clamp(0.0, max_sx.max(0.0));
            } else if vis_right > vp.right() {
                new_sx = (cur_r.right() - vp.right()).clamp(0.0, max_sx.max(0.0));
            }
            if (new_sx - sx).abs() > 0.01 || (new_sy - sy).abs() > 0.01 {
                if let Some(st) = self.instances.state_mut(&anc) {
                    st.insert("scroll_x".into(), TypedValue::Float(new_sx as f64));
                    st.insert("scroll_y".into(), TypedValue::Float(new_sy as f64));
                    let at_bottom = max_sy.is_finite() && (max_sy - new_sy) <= 2.0;
                    st.insert("__pinned_bottom".into(), TypedValue::Bool(at_bottom));
                    st.insert("user_scrolled_up".into(), TypedValue::Bool(!at_bottom));
                }
                self.dirty_paint = true;
                changed = true;
            }
            cur_r = Rect::new(cur_r.x - new_sx, cur_r.y - new_sy, cur_r.w, cur_r.h);
        }
        changed
    }

    /// Immediately propagate committed `<->` writes (or external `set_state`) into `resolved_props`
    /// so consecutive `text_input` / `key_event` calls without an intervening `resolve_frame` always
    /// edit the latest value (`I2`, `G-86`).
    pub fn sync_bound_resolved_props(&mut self, writes: &[(String, TypedValue)]) {
        if writes.is_empty() {
            return;
        }
        for (inst_id, node_path) in &self.id_to_node_index {
            if let Some(ir_node) = node_at_path(&self.active_root, node_path) {
                if let Some(ref bp) = ir_node.bind {
                    if let Some((_, val)) = writes.iter().rev().find(|(p, _)| p == bp) {
                        self.resolved_props
                            .entry(inst_id.clone())
                            .or_default()
                            .insert("value".into(), val.clone());
                    }
                }
                for (prop_k, prop_v) in &ir_node.props {
                    if let PropValue::Binding(bp) = prop_v {
                        if let Some((_, val)) = writes.iter().rev().find(|(p, _)| p == bp) {
                            self.resolved_props
                                .entry(inst_id.clone())
                                .or_default()
                                .insert(prop_k.clone(), val.clone());
                        }
                    }
                }
            }
        }
    }

    fn commit_and_sync_writes(&mut self) -> Vec<crate::runtime::HostWriteCommand> {
        let committed = self.reactive.commit_writes();
        if !committed.is_empty() {
            let pairs: Vec<(String, TypedValue)> = committed
                .iter()
                .map(|w| (w.path.clone(), w.value.clone()))
                .collect();
            self.sync_bound_resolved_props(&pairs);
        }
        committed
    }
}

fn intersect_rects(a: Rect, b: Rect) -> Option<Rect> {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    if x1 > x0 && y1 > y0 {
        Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
    } else {
        None
    }
}

impl UnifiedUiEngine {
    /// Register or override a declarative `SkinDef` by name (`SKIN-01`, `M8.1`).
    pub fn register_skin(&mut self, skin: SkinDef) {
        self.skins.insert(skin.name.clone(), skin);
        self.dirty_paint = true;
    }

    /// Mark paint dirty (skips layout if layout-affecting props stay unchanged).
    pub fn mark_dirty_paint(&mut self) {
        self.dirty_paint = true;
    }

    /// Mark layout and paint dirty.
    pub fn mark_dirty_layout(&mut self) {
        self.dirty_layout = true;
        self.dirty_paint = true;
    }

    /// Returns `true` when the engine needs another frame rendered (dirty state, active animations,
    /// spinners, pending hover tooltips, or animated WGSL materials), allowing desktop hosts to sleep
    /// in `ControlFlow::Wait` when idle!
    pub fn needs_redraw(&self) -> bool {
        self.needs_repaint()
    }

    /// Replace the compiled template (e.g. after transactional patch or hot reload) and reconcile
    /// keyed instances atomically (`LIFE-01`, `LIFE-02`, `P1.1`).
    pub fn update_template(
        &mut self,
        next: CompiledTemplate,
    ) -> Result<Vec<LifecycleEvent>, UiError> {
        for (name, skin) in &next.skins {
            self.skins.insert(name.clone(), skin.clone());
        }
        self.repeat_sources.clear();
        collect_repeat_sources(&next.root, &mut self.repeat_sources);
        self.last_repeat_revs.clear();
        self.has_repeat_nodes = tree_has_repeat(&next.root);
        self.template = next;
        self.dirty_layout = true;
        self.dirty_paint = true;
        self.sync_template_reconcile()
    }

    fn sync_template_reconcile(&mut self) -> Result<Vec<LifecycleEvent>, UiError> {
        let bindings_ref = if self.reactive.has_computed() {
            &self.last_bindings
        } else {
            self.reactive.inputs()
        };
        self.active_root = if self.has_repeat_nodes {
            expand_repeats(&self.template.root, bindings_ref)
        } else {
            self.template.root.clone()
        };
        for src in &self.repeat_sources {
            self.last_repeat_revs
                .insert(src.clone(), self.reactive.path_revision(src));
        }
        let mut id_map = IndexMap::new();
        let mut focus_order = Vec::new();
        let spec = build_instance_spec(
            &self.template.document_id,
            &self.active_root,
            &mut Vec::new(),
            &mut id_map,
            &mut focus_order,
            &self.widget_registry,
        );
        let events = self.instances.reconcile(&spec)?;
        for ev in &events {
            if let LifecycleEvent::Unmount { id } = ev {
                self.animations.on_unmount(&id.author_id);
                self.hovered.shift_remove(id);
                self.pressed.shift_remove(id);
            }
        }
        self.id_to_node_index = id_map;
        self.focus_order = focus_order;
        self.last_lifecycle = events.clone();
        self.dirty_layout = true;
        self.dirty_paint = true;
        Ok(events)
    }

    /// Look up the `InstanceId` for a given author ID (e.g. `"save_btn"`).
    pub fn instance_id_by_author(&self, author_id: &str) -> Option<InstanceId> {
        self.id_to_node_index
            .keys()
            .find(|id| id.author_id == author_id)
            .cloned()
    }

    /// Advance animations, evaluate reactive bindings, resolve cascade with incremental dirty tracking,
    /// skip layout when only paint/composite changed, and return a cloned validated `DisplayList` (`P1.1`, `M8.1`).
    ///
    /// Prefer [`Self::resolve_frame_ref`] when rendering directly to avoid cloning the cached
    /// `DisplayList` on unchanged frames (`G-69`).
    pub fn resolve_frame(
        &mut self,
        viewport: Rect,
        ui_unscaled_dt_ms: f64,
        game_sim_dt_ms: f64,
        color_profile: ColorProfile,
        measurer: &dyn TextMeasurer,
    ) -> Result<DisplayList, UiError> {
        self.resolve_frame_ref(
            viewport,
            ui_unscaled_dt_ms,
            game_sim_dt_ms,
            color_profile,
            measurer,
        )
        .cloned()
    }

    /// Zero-clone frame resolver returning a borrow of the internally cached `DisplayList` (`G-69`).
    ///
    /// On idle frames (no dirty layout/paint, bindings, animation, viewport, or pseudo-state changes)
    /// this performs zero evaluations, zero layout, zero paint, and zero `DisplayList` clones.
    pub fn resolve_frame_ref(
        &mut self,
        viewport: Rect,
        ui_unscaled_dt_ms: f64,
        game_sim_dt_ms: f64,
        color_profile: ColorProfile,
        measurer: &dyn TextMeasurer,
    ) -> Result<&DisplayList, UiError> {
        self.counters.total_frames += 1;

        let anim_was_active = self.animations.active_count() > 0;
        if anim_was_active {
            self.animations.step(ui_unscaled_dt_ms, game_sim_dt_ms);
        }
        if ui_unscaled_dt_ms.is_finite() && ui_unscaled_dt_ms > 0.0 {
            self.elapsed_time_s += (ui_unscaled_dt_ms / 1000.0) as f32;
            let next_ms = self
                .last_time_ms
                .saturating_add(ui_unscaled_dt_ms.round() as u64);
            let _ = self.tick_time(next_ms);
        }
        let anim_now_active = self.animations.active_count() > 0;
        let anim_changed = anim_was_active || anim_now_active;

        let reactive_rev = self.reactive.revision();
        let bindings_changed = reactive_rev != self.last_reactive_rev;
        let vp_changed =
            self.last_viewport != Some(viewport) || self.last_color_profile != Some(color_profile);
        let overrides_changed = self.instance_overrides != self.last_overrides;
        let pseudo_changed = self.hovered != self.last_hovered
            || self.pressed != self.last_pressed
            || self.instances.focus != self.last_focus
            || self.focus_visible != self.last_focus_visible;

        // Idle fast-path: ZERO evaluate_all, ZERO resolve, ZERO layout, ZERO paint, ZERO clone (`G-69`)!
        if !self.dirty_layout
            && !self.dirty_paint
            && !vp_changed
            && !bindings_changed
            && !anim_changed
            && !overrides_changed
            && !pseudo_changed
            && !self.has_time_materials
            && !self.has_spinners
        {
            if let Some(ref cached) = self.cached_display_list {
                self.counters.cache_hit_frames += 1;
                return Ok(cached);
            }
        }

        if bindings_changed {
            if self.reactive.has_computed() {
                self.last_bindings = self.reactive.evaluate_all()?;
            }
            self.last_reactive_rev = reactive_rev;
            if self.has_repeat_nodes {
                let repeat_dirty = self.repeat_sources.is_empty()
                    || self.repeat_sources.iter().any(|src| {
                        self.last_repeat_revs.get(src).copied()
                            != Some(self.reactive.path_revision(src))
                    });
                if repeat_dirty {
                    let _ = self.sync_template_reconcile()?;
                }
            }
        }

        // Paint-only fast-path (e.g. scrolling a 100k-row TableView or blinking a caret):
        // skip property re-resolution & layout entirely when only widget state / paint changed (`M8.5`)!
        let need_resolve = self.dirty_layout
            || bindings_changed
            || anim_changed
            || overrides_changed
            || pseudo_changed
            || self.resolved_props.is_empty();

        let layout_props_changed = if need_resolve {
            let prev_resolved = std::mem::take(&mut self.resolved_props);
            self.borrowed_list_props.clear();
            let mut budget = ExecutionBudget::default();
            let root_clone = self.active_root.clone();
            let use_computed = self.reactive.has_computed();
            if use_computed {
                let binding_vals = std::mem::take(&mut self.last_bindings);
                let res = self.resolve_node_recursive(
                    &root_clone,
                    &mut Vec::new(),
                    &binding_vals,
                    &prev_resolved,
                    false,
                    &mut budget,
                );
                self.last_bindings = binding_vals;
                res?;
            } else {
                // Zero-clone fast path (`C1`, `G-10`): borrow `reactive.inputs()` directly without
                // cloning 4,000+ row lists on incremental append!
                let inputs_swap = std::mem::take(self.reactive.inputs_mut());
                let res = self.resolve_node_recursive(
                    &root_clone,
                    &mut Vec::new(),
                    &inputs_swap,
                    &prev_resolved,
                    true,
                    &mut budget,
                );
                *self.reactive.inputs_mut() = inputs_swap;
                res?;
            }
            self.dirty_layout
                || vp_changed
                || prev_resolved.len() != self.resolved_props.len()
                || layout_relevant_props_changed(&prev_resolved, &self.resolved_props)
        } else {
            vp_changed
        };

        if layout_props_changed {
            let layout_root = self.build_layout_node(&self.active_root, &mut Vec::new(), measurer);
            self.layout = compute_layout(&layout_root, viewport, &self.layout_registry, measurer)?;
            self.counters.layout_passes += 1;
        }
        // Apply container widget child layout overrides (`Dock`, `FloatingWindow`, `Popup`) and refresh metadata (`C6`, `N5`, `N6`, `N9`).
        self.apply_container_layout_overrides(viewport, measurer)?;
        self.sync_post_layout_widget_metadata(viewport);

        // Build paint-ordered hierarchical HitNode tree & DisplayList from the SAME resolved properties & layout!
        let mut dl = DisplayList::new(viewport.w, viewport.h, color_profile);
        let mut bg_cmds = Vec::new();
        let mut bg_hits = Vec::new();
        let mut bg_query_hits = Vec::new();
        let mut normal_cmds = Vec::new();
        let mut hit_nodes = Vec::new();
        let mut query_hits = Vec::new();
        let mut overlay_cmds = Vec::new();
        let mut overlay_hits = Vec::new();
        let mut overlay_query_hits = Vec::new();
        let mut uses_time_materials = false;
        let mut has_spinners = false;
        let mut borrowed_pool = std::mem::take(self.reactive.inputs_mut());
        self.emit_node_paint_and_hit(
            &self.active_root,
            &mut Vec::new(),
            color_profile,
            measurer,
            true,
            &mut borrowed_pool,
            &mut bg_cmds,
            &mut bg_hits,
            &mut bg_query_hits,
            &mut normal_cmds,
            &mut hit_nodes,
            &mut query_hits,
            &mut overlay_cmds,
            &mut overlay_hits,
            &mut overlay_query_hits,
            &mut uses_time_materials,
            &mut has_spinners,
        );
        *self.reactive.inputs_mut() = borrowed_pool;
        // Append framework Drag & Drop ghost pill and drop-target highlight overlay (`C5`, `G-45`, `G-102`)
        if let Some(ref drag) = self.active_drag {
            emit_active_drag_overlay(drag, &mut overlay_cmds);
        } else if let Some(ref drag) = self.external_drag {
            emit_active_drag_overlay(drag, &mut overlay_cmds);
        }
        // Append universal / rich / disabled / external Tooltip overlay (`C3`, `G-43`, `A1`, `G-100`)
        if self.active_drag.is_none() && self.external_drag.is_none() {
            if let Some(ref ext) = self.external_tooltip {
                emit_tooltip_overlay(
                    &ext.text,
                    ext.pointer_pos,
                    viewport,
                    &self.template.theme,
                    ext.max_width,
                    measurer,
                    &mut overlay_cmds,
                );
            } else if !self.suppress_tooltip_overlay {
                if let Some(ov) = self.active_tooltip_overlay() {
                    emit_tooltip_overlay(
                        &ov.text,
                        ov.pointer_pos,
                        viewport,
                        &self.template.theme,
                        ov.max_width,
                        measurer,
                        &mut overlay_cmds,
                    );
                }
            }
        }
        dl.commands.extend(bg_cmds);
        dl.commands.extend(normal_cmds);
        dl.commands.extend(overlay_cmds);
        let mut all_hits = bg_hits;
        all_hits.extend(hit_nodes);
        all_hits.extend(overlay_hits);
        let mut all_query_hits = bg_query_hits;
        all_query_hits.extend(query_hits);
        all_query_hits.extend(overlay_query_hits);
        self.hit_tree = all_hits;
        self.query_hit_tree = all_query_hits;
        self.has_time_materials = uses_time_materials;
        self.has_spinners = has_spinners;
        dl.validate()?;

        self.counters.paint_passes += 1;
        self.dirty_layout = false;
        self.dirty_paint = false;
        self.last_viewport = Some(viewport);
        self.last_color_profile = Some(color_profile);
        if pseudo_changed {
            self.last_hovered = self.hovered.clone();
            self.last_pressed = self.pressed.clone();
            self.last_focus = self.instances.focus.clone();
            self.last_focus_visible = self.focus_visible;
        }
        if overrides_changed {
            self.last_overrides = self.instance_overrides.clone();
        }
        Ok(&*self.cached_display_list.insert(dl))
    }

    /// Backwards-compatible coordinate-only pointer event entry point (left button, `now_ms = 0`).
    pub fn pointer_event(
        &mut self,
        surface_id: u64,
        pointer_id: u32,
        kind: &str,
        x: f32,
        y: f32,
    ) -> Result<FrameInputOutcome, UiError> {
        self.pointer_event_ex(surface_id, pointer_id, kind, PointerButton::Left, x, y, 0)
    }

    /// Full coordinate-only pointer event entry point with button ID, gesture arbitration,
    /// interactive `WidgetPaintProvider` hooks, and atomic authored `BehaviorCmd` execution (`P1.1`, `M8.1`).
    #[allow(clippy::too_many_arguments)]
    pub fn pointer_event_ex(
        &mut self,
        surface_id: u64,
        pointer_id: u32,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
        now_ms: u64,
    ) -> Result<FrameInputOutcome, UiError> {
        let mut outcome = FrameInputOutcome::default();
        self.last_pointer_pos = [x, y];
        if now_ms > self.last_time_ms {
            self.last_time_ms = now_ms;
        }

        // 1. Determine target via surface capture or coordinate-only hit_test!
        let hit_at_point = self.hit_instance_at(x, y);
        let hit_chain: Vec<InstanceId> = hit_at_point
            .as_ref()
            .map(|h| self.ancestor_chain(h))
            .unwrap_or_default();
        let target_opt = if let Some(owner) = self.instances.capture_owner(surface_id, pointer_id) {
            Some(owner.clone())
        } else {
            hit_at_point.clone()
        };

        // Always consume press origin on pointerup/pointercancel even when releasing off-target (`M8.5`).
        let pressed_chain = if kind == "pointerup" {
            self.active_press_chains
                .shift_remove(&(surface_id, pointer_id, button))
        } else if kind == "pointercancel" {
            self.active_press_chains
                .retain(|(sid, pid, _), _| !(*sid == surface_id && *pid == pointer_id));
            None
        } else {
            None
        };

        // 0. Click-outside dismissal of open overlays (ContextMenu / Popup / ComboBox / MenuBar) (`C7`, `N9`)
        if kind == "pointerdown"
            && (button == PointerButton::Left || button == PointerButton::Right)
        {
            let hit_is_overlay_owner = hit_at_point.as_ref().is_some_and(|h| {
                self.id_to_node_index
                    .get(h)
                    .and_then(|p| node_at_path(&self.active_root, p))
                    .is_some_and(|n| {
                        matches!(
                            n.kind.as_str(),
                            "ContextMenu"
                                | "Menu"
                                | "Popup"
                                | "ComboBox"
                                | "MenuBar"
                                | "ColorPicker"
                        )
                    })
                    || self.ancestor_chain(h).iter().any(|anc| {
                        self.id_to_node_index
                            .get(anc)
                            .and_then(|p| node_at_path(&self.active_root, p))
                            .is_some_and(|n| matches!(n.kind.as_str(), "Popup" | "ContextMenu"))
                    })
            });
            if !hit_is_overlay_owner {
                self.close_overlays();
            }
        }

        // 0b. Framework Drag & Drop tracking across pointermove / pointerup / pointercancel (`C5`, `G-45`)
        if kind == "pointermove" {
            if let Some(cand) = self.drag_candidate.clone() {
                if cand.surface_id == surface_id
                    && cand.pointer_id == pointer_id
                    && (x - cand.start_pos[0]).hypot(y - cand.start_pos[1]) >= 5.0
                {
                    self.drag_candidate = None;
                    let (ht, hr, is_hole, acc) = self.resolve_drop_target_at(
                        x,
                        y,
                        &cand.payload.kind,
                        &cand.source_author_id,
                    );
                    outcome.drag_drop_events.push(DragDropEvent::DragStart {
                        source_id: cand.source_author_id.clone(),
                        payload: cand.payload.clone(),
                        x,
                        y,
                    });
                    self.active_drag = Some(ActiveDrag {
                        surface_id,
                        pointer_id,
                        source_author_id: cand.source_author_id,
                        payload: cand.payload,
                        start_pos: cand.start_pos,
                        current_pos: [x, y],
                        hovered_target: ht,
                        hovered_target_rect: hr,
                        hovered_is_viewport_hole: is_hole,
                        accepted: acc,
                    });
                    self.dirty_paint = true;
                }
            }
            if let Some(mut drag) = self.active_drag.take() {
                if drag.surface_id == surface_id && drag.pointer_id == pointer_id {
                    drag.current_pos = [x, y];
                    let (ht, hr, is_hole, acc) = self.resolve_drop_target_at(
                        x,
                        y,
                        &drag.payload.kind,
                        &drag.source_author_id,
                    );
                    drag.hovered_target = ht.clone();
                    drag.hovered_target_rect = hr;
                    drag.hovered_is_viewport_hole = is_hole;
                    drag.accepted = acc;
                    outcome.drag_drop_events.push(DragDropEvent::DragOver {
                        source_id: drag.source_author_id.clone(),
                        target_id: ht,
                        payload: drag.payload.clone(),
                        accepted: acc,
                        on_viewport_hole: is_hole,
                        x,
                        y,
                    });
                    self.active_drag = Some(drag);
                    self.dirty_paint = true;
                    outcome.consumed = true;
                } else {
                    self.active_drag = Some(drag);
                }
            }
        } else if kind == "pointerup" {
            if self
                .drag_candidate
                .as_ref()
                .is_some_and(|c| c.surface_id == surface_id && c.pointer_id == pointer_id)
            {
                self.drag_candidate = None;
            }
            if let Some(drag) = self.active_drag.take() {
                if drag.surface_id == surface_id && drag.pointer_id == pointer_id {
                    let is_self_drop = hit_at_point
                        .as_ref()
                        .is_some_and(|h| h.author_id == drag.source_author_id);
                    let (ht, _hr, is_hole, acc) = self.resolve_drop_target_at(
                        x,
                        y,
                        &drag.payload.kind,
                        &drag.source_author_id,
                    );
                    if acc {
                        if let Some(tid) = ht {
                            outcome.drag_drop_events.push(DragDropEvent::Drop {
                                source_id: drag.source_author_id.clone(),
                                target_id: tid.clone(),
                                payload: drag.payload.clone(),
                                on_viewport_hole: is_hole,
                                x,
                                y,
                            });
                            outcome.emitted_actions.push(ActionRef {
                                name: "drop".into(),
                                args: vec![
                                    tid.clone(),
                                    drag.payload.kind.clone(),
                                    drag.payload.data.clone(),
                                ],
                            });
                            // Also notify the drop target widget if it has an authored action
                            if let Some(target_inst) = self.instance_id_by_author(&tid) {
                                if let Some(path) = self.id_to_node_index.get(&target_inst).cloned()
                                {
                                    if let Some(ir_node) =
                                        node_at_path(&self.active_root, &path).cloned()
                                    {
                                        if let Some(act) = &ir_node.action {
                                            outcome
                                                .emitted_actions
                                                .push(self.interpolate_action(act));
                                        }
                                    }
                                }
                            }
                        }
                    } else if self.last_viewport.is_some_and(|vp| !vp.contains(x, y)) {
                        // Released outside this session's viewport -> hand payload to host (`A3`, `G-102`)
                        outcome.emitted_actions.push(ActionRef {
                            name: "drop_external".into(),
                            args: vec![
                                drag.payload.kind.clone(),
                                drag.payload.data.clone(),
                                drag.payload.label.clone(),
                            ],
                        });
                        outcome.drag_drop_events.push(DragDropEvent::DropExternal {
                            source_id: drag.source_author_id,
                            payload: drag.payload,
                            x,
                            y,
                        });
                    } else if !is_self_drop {
                        outcome.drag_drop_events.push(DragDropEvent::DragCancel {
                            source_id: drag.source_author_id,
                            payload: drag.payload,
                        });
                    }
                    self.dirty_paint = true;
                    if !is_self_drop {
                        outcome.consumed = true;
                        self.pressed.clear();
                        self.instances
                            .release_capture_on_surface(surface_id, pointer_id);
                        outcome.write_proposals = self.commit_and_sync_writes();
                        return Ok(outcome);
                    }
                } else {
                    self.active_drag = Some(drag);
                }
            }
        } else if kind == "pointercancel" {
            self.drag_candidate = None;
            if let Some(drag) = self.active_drag.take() {
                outcome.drag_drop_events.push(DragDropEvent::DragCancel {
                    source_id: drag.source_author_id,
                    payload: drag.payload,
                });
                self.dirty_paint = true;
            }
        }

        let Some(target) = target_opt else {
            if kind == "pointermove" {
                if !self.hovered.is_empty()
                    || self.hover_target_for_tooltip.is_some()
                    || self.tooltip_visible
                {
                    self.hovered.clear();
                    self.hover_target_for_tooltip = None;
                    self.hover_started_ms = None;
                    self.tooltip_visible = false;
                    self.dirty_paint = true;
                }
            } else if kind == "pointerdown" {
                if self.tooltip_visible || self.hover_started_ms.is_some() {
                    self.tooltip_visible = false;
                    self.hover_started_ms = None;
                    self.dirty_paint = true;
                }
                if self.instances.focus.is_some() || self.focus_visible {
                    let _ = self.instances.set_focus(None);
                    self.focus_visible = false;
                    self.dirty_paint = true;
                }
            } else if kind == "pointerup" || kind == "pointercancel" {
                if !self.pressed.is_empty() {
                    self.pressed.clear();
                    self.dirty_paint = true;
                }
                self.instances
                    .release_capture_on_surface(surface_id, pointer_id);
                if kind == "pointercancel" {
                    self.gestures.cancel_pointer(pointer_id);
                } else {
                    outcome
                        .gestures
                        .extend(self.gestures.pointer_up(pointer_id, None, x, y, now_ms));
                }
            }
            return Ok(outcome);
        };

        outcome.hit_author_id = Some(target.author_id.clone());
        outcome.effective_target = Some(target.clone());

        // Update interaction states & gesture arbiter
        match kind {
            "pointermove" => {
                let prev_same = self.hovered.len() == 1 && self.hovered.contains(&target);
                if !prev_same {
                    self.hovered.clear();
                    self.hovered.insert(target.clone());
                    self.hover_target_for_tooltip = Some(target.clone());
                    self.hover_started_ms = Some(self.last_time_ms);
                    let immediate = self
                        .resolve_tooltip_for(&target)
                        .is_some_and(|(_, d)| d == 0);
                    self.tooltip_visible = immediate;
                    self.dirty_paint = true;
                } else {
                    if self.hover_target_for_tooltip.as_ref() != Some(&target) {
                        self.hover_target_for_tooltip = Some(target.clone());
                        self.hover_started_ms = Some(self.last_time_ms);
                        self.tooltip_visible = false;
                    }
                    let _ = self.tick_time(self.last_time_ms);
                }
                outcome
                    .gestures
                    .extend(self.gestures.pointer_move(pointer_id, x, y));
            }
            "pointerdown" => {
                if self.tooltip_visible || self.hover_started_ms.is_some() {
                    self.tooltip_visible = false;
                    self.hover_started_ms = None;
                }
                self.pressed.insert(target.clone());
                let chain = self.ancestor_chain(&target);
                self.active_press_chains
                    .insert((surface_id, pointer_id, button), chain);
                let target_focusable = !matches!(
                    self.resolved_props
                        .get(&target)
                        .and_then(|p| p.get("focusable")),
                    Some(TypedValue::Bool(false))
                );
                if target_focusable {
                    let _ = self.instances.set_focus(Some(target.clone()));
                } else {
                    let _ = self.instances.set_focus(None);
                }
                // Pointer click never turns on keyboard `:focus-visible` ring (`G-16`, `M10a`)
                self.focus_visible = false;
                self.dirty_paint = true;
                if button == PointerButton::Left {
                    self.gestures.pointer_down(
                        pointer_id,
                        target.clone(),
                        x,
                        y,
                        now_ms,
                        true,
                        false,
                        true,
                    );
                }
            }
            "pointerup" => {
                if self.pressed.shift_remove(&target) {
                    self.dirty_paint = true;
                }
                if let Some(orig) = pressed_chain.as_ref().and_then(|c| c.first()) {
                    if self.pressed.shift_remove(orig) {
                        self.dirty_paint = true;
                    }
                }
                if button == PointerButton::Left {
                    outcome.gestures.extend(self.gestures.pointer_up(
                        pointer_id,
                        hit_at_point.as_ref(),
                        x,
                        y,
                        now_ms,
                    ));
                }
            }
            "pointercancel" => {
                if !self.pressed.is_empty() {
                    self.pressed.clear();
                    self.dirty_paint = true;
                }
                self.instances
                    .release_capture_on_surface(surface_id, pointer_id);
                self.gestures.cancel_pointer(pointer_id);
            }
            _ => {}
        }

        // 2. Dispatch across snapshotted Capture -> Target -> Bubble path on THIS surface
        let mut visited_targets = Vec::new();
        let res = dispatch_event_on_surface(
            &self.instances,
            surface_id,
            kind,
            &target,
            Some(pointer_id),
            x,
            y,
            None,
            |ev| {
                if ev.phase == EventPhase::Target || ev.phase == EventPhase::Bubble {
                    visited_targets.push(ev.current_target.clone());
                }
            },
        )?;
        outcome.dispatch_trace = res.trace;

        // 3. Execute registered `WidgetPaintProvider` interactive hooks + authored handlers atomically
        let mut budget = ExecutionBudget::default();
        let handler_key = match kind {
            "pointerdown" => "press",
            "pointermove" => "drag",
            "pointerup" => "release",
            other => other,
        };
        let mut event_map = IndexMap::new();
        event_map.insert("x".into(), ExprVal::Num(x as f64));
        event_map.insert("y".into(), ExprVal::Num(y as f64));
        if let Some(r) = self.layout.rects.get(&target.author_id) {
            event_map.insert("rx".into(), ExprVal::Num((x - r.x) as f64));
            event_map.insert("ry".into(), ExprVal::Num((y - r.y) as f64));
            event_map.insert("w".into(), ExprVal::Num(r.w as f64));
            event_map.insert("h".into(), ExprVal::Num(r.h as f64));
        }

        let snapshot_instances = self.instances.clone();
        let mut staged_actions = Vec::new();
        let mut staged_writes: Vec<(String, TypedValue)> = Vec::new();
        let mut widget_handled = false;
        let viewport = self
            .last_viewport
            .unwrap_or(Rect::new(0.0, 0.0, 1280.0, 720.0));

        // Register framework drag candidate on left pointerdown if node has `draggable=true` (`C5`)
        if kind == "pointerdown" && button == PointerButton::Left {
            for cand_id in &visited_targets {
                let is_draggable = matches!(
                    self.resolved_props
                        .get(cand_id)
                        .and_then(|p| p.get("draggable")),
                    Some(TypedValue::Bool(true))
                );
                if is_draggable {
                    let props = self.resolved_props.get(cand_id);
                    let drag_kind = props
                        .and_then(|p| p.get("drag_kind"))
                        .and_then(TypedValue::as_str)
                        .unwrap_or("generic")
                        .to_string();
                    let drag_data = props
                        .and_then(|p| p.get("drag_payload"))
                        .and_then(TypedValue::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&cand_id.author_id)
                        .to_string();
                    let label = props
                        .and_then(|p| p.get("text"))
                        .and_then(TypedValue::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&drag_data)
                        .to_string();
                    self.drag_candidate = Some(DragCandidate {
                        surface_id,
                        pointer_id,
                        source_author_id: cand_id.author_id.clone(),
                        payload: DragPayload {
                            kind: drag_kind,
                            data: drag_data,
                            label,
                        },
                        start_pos: [x, y],
                    });
                    break;
                }
            }
        }

        for inst_id in visited_targets {
            let Some(path) = self.id_to_node_index.get(&inst_id).cloned() else {
                continue;
            };
            let Some(ir_node) = node_at_path(&self.active_root, &path).cloned() else {
                continue;
            };
            let disabled = is_node_disabled(&ir_node, self.resolved_props.get(&inst_id));
            let press_matched = kind == "pointerup"
                && pressed_chain
                    .as_ref()
                    .is_some_and(|ch| ch.contains(&inst_id))
                && hit_chain.contains(&inst_id);

            // 3a. Registered widget interactive provider hook
            if !disabled {
                if let Some(provider) = self.widget_registry.get(&ir_node.kind).cloned() {
                    let rect = self
                        .layout
                        .rects
                        .get(&inst_id.author_id)
                        .copied()
                        .unwrap_or_default();
                    let mut props = self
                        .resolved_props
                        .get_mut(&inst_id)
                        .map(std::mem::take)
                        .unwrap_or_default();
                    let swapped_lists = self.swap_in_borrowed_lists(&inst_id, &mut props);
                    let hovered = self.hovered.contains(&inst_id);
                    let pressed = self.pressed.contains(&inst_id);
                    let focused = self.instances.focus.as_ref() == Some(&inst_id);
                    let clip_copy = self.clipboard_text.clone();
                    let measurer = Arc::clone(&self.text_measurer);
                    let mut state_buf = self.instances.state(&inst_id).cloned().unwrap_or_default();
                    let active_drag_clone = self.active_drag.clone();
                    let parent_rect = self.parent_rect_for(&inst_id, viewport);
                    let mut wctx = WidgetEventCtx {
                        author_id: &inst_id.author_id,
                        kind: &ir_node.kind,
                        rect,
                        parent_rect,
                        props: &props,
                        state: &mut state_buf,
                        hovered,
                        pressed,
                        focused,
                        disabled,
                        press_matched,
                        modifiers: self.current_modifiers,
                        viewport,
                        bind_path: ir_node.bind.as_deref(),
                        action: ir_node.action.as_ref(),
                        clipboard_text: &clip_copy,
                        text_measurer: measurer.as_ref(),
                        active_drag: active_drag_clone.as_ref(),
                        emitted_actions: Vec::new(),
                        write_proposals: Vec::new(),
                        request_capture: None,
                        clipboard_write: None,
                        request_file_dialog: None,
                        start_drag: None,
                        open_context_menu: None,
                        dirty_layout: false,
                        dirty_paint: false,
                    };
                    let handled = provider.on_pointer_event(&mut wctx, kind, button, x, y);
                    let req_drag = wctx.start_drag.take();
                    let req_ctx_menu = wctx.open_context_menu.take();
                    self.apply_widget_event_side_effects(
                        surface_id,
                        pointer_id,
                        &inst_id,
                        wctx,
                        &mut staged_actions,
                        &mut staged_writes,
                        &mut outcome,
                    );
                    self.swap_out_borrowed_lists(swapped_lists, &mut props);
                    if let Some(slot) = self.resolved_props.get_mut(&inst_id) {
                        *slot = props;
                    }
                    if let Some(live) = self.instances.nodes.get_mut(&inst_id) {
                        live.state = state_buf;
                    }
                    if let Some(payload) = req_drag {
                        self.drag_candidate = Some(DragCandidate {
                            surface_id,
                            pointer_id,
                            source_author_id: inst_id.author_id.clone(),
                            payload,
                            start_pos: [x, y],
                        });
                    }
                    if let Some((menu_id, mx, my)) = req_ctx_menu {
                        self.open_context_menu(&menu_id, mx, my);
                    }
                    if handled {
                        widget_handled = true;
                        outcome.consumed = true;
                    }
                }
            }

            // 3a-bis. Right-click `context_menu="..."` auto-open at pointer cursor (`C7`, `G-47`)
            if !disabled && kind == "pointerup" && button == PointerButton::Right && press_matched {
                if let Some(menu_id) = self
                    .resolved_props
                    .get(&inst_id)
                    .and_then(|p| p.get("context_menu"))
                    .and_then(TypedValue::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                {
                    if self.open_context_menu(&menu_id, x, y) {
                        outcome.consumed = true;
                    }
                }
            }

            // 3b. Default node `-> action` on left pointerup ONLY when press+release match (`M8.5`)
            if !disabled
                && kind == "pointerup"
                && button == PointerButton::Left
                && !widget_handled
                && press_matched
            {
                if let Some(act) = &ir_node.action {
                    staged_actions.push(self.interpolate_action(act));
                }
            }

            // 3c. Authored `on ...` handlers and attached `BehaviorDef` commands
            let mut cmds = Vec::new();
            for (evt_list, cvec) in &ir_node.handlers {
                if evt_list
                    .split_whitespace()
                    .any(|tok| tok == handler_key || tok == kind)
                {
                    cmds.extend(cvec.iter().cloned());
                }
            }
            for bu in &ir_node.behaviors {
                if let Some(bdef) = self.template.behaviors.get(&bu.name) {
                    for (evt_list, cvec) in &bdef.handlers {
                        if evt_list
                            .split_whitespace()
                            .any(|tok| tok == handler_key || tok == kind)
                        {
                            for c in cvec {
                                cmds.push(subst_behavior_cmd(c, &bu.fields));
                            }
                        }
                    }
                }
            }

            if !disabled && !cmds.is_empty() {
                let mut expr_state = self
                    .instances
                    .state(&inst_id)
                    .map(typed_state_to_expr)
                    .unwrap_or_default();
                let mut cap_held =
                    self.instances.capture_owner(surface_id, pointer_id) == Some(&inst_id);
                let mut env = ExprEnv::new();
                env.insert("e", ExprVal::Map(event_map.clone()));

                let beh_out = match execute_authoring_commands(
                    &cmds,
                    &mut expr_state,
                    &mut cap_held,
                    &env,
                    &self.permissions,
                    &mut budget,
                ) {
                    Ok(out) => out,
                    Err(e) => {
                        self.instances = snapshot_instances;
                        return Err(e);
                    }
                };
                staged_actions.extend(beh_out.emitted_actions);
                self.dirty_paint = true;
                outcome.consumed = true;

                if let Some(live) = self.instances.nodes.get_mut(&inst_id) {
                    for (k, ev) in &expr_state {
                        let tv = expr_val_to_typed(ev);
                        live.state.insert(k.clone(), tv.clone());
                        if let Some(bind_path) = &ir_node.bind {
                            if k == "value" || k == bind_path {
                                staged_writes.push((bind_path.clone(), tv));
                            }
                        }
                    }
                }
                if let Some(req_cap) = beh_out.capture_requested {
                    if req_cap {
                        let _ = self.instances.set_capture_on_surface(
                            surface_id,
                            pointer_id,
                            inst_id.clone(),
                        );
                    } else {
                        self.instances
                            .release_capture_on_surface(surface_id, pointer_id);
                    }
                }
            }
        }

        if kind == "pointerdown" {
            let is_dbl =
                self.last_pointer_down
                    .as_ref()
                    .is_some_and(|(ps, pb, pt, [px, py], pt_ms)| {
                        *ps == surface_id
                            && *pb == button
                            && *pt == target
                            && now_ms >= *pt_ms
                            && now_ms.saturating_sub(*pt_ms) <= 400
                            && (x - *px).hypot(y - *py) <= 6.0
                    });
            if is_dbl {
                self.last_pointer_down = None;
                // Deliver synthetic `doubleclick` to the same target widget if it handles it (`N3`, `M10a`)
                if let Some(path) = self.id_to_node_index.get(&target).cloned() {
                    if let Some(ir_node) = node_at_path(&self.active_root, &path).cloned() {
                        if !is_node_disabled(&ir_node, self.resolved_props.get(&target)) {
                            if let Some(provider) = self.widget_registry.get(&ir_node.kind).cloned()
                            {
                                let rect = self
                                    .layout
                                    .rects
                                    .get(&target.author_id)
                                    .copied()
                                    .unwrap_or_default();
                                let mut props = self
                                    .resolved_props
                                    .get_mut(&target)
                                    .map(std::mem::take)
                                    .unwrap_or_default();
                                let swapped_lists =
                                    self.swap_in_borrowed_lists(&target, &mut props);
                                let clip_copy = self.clipboard_text.clone();
                                let measurer = Arc::clone(&self.text_measurer);
                                let mut state_buf =
                                    self.instances.state(&target).cloned().unwrap_or_default();
                                let parent_rect = self.parent_rect_for(&target, viewport);
                                let mut wctx = WidgetEventCtx {
                                    author_id: &target.author_id,
                                    kind: &ir_node.kind,
                                    rect,
                                    parent_rect,
                                    props: &props,
                                    state: &mut state_buf,
                                    hovered: self.hovered.contains(&target),
                                    pressed: self.pressed.contains(&target),
                                    focused: self.instances.focus.as_ref() == Some(&target),
                                    disabled: false,
                                    press_matched: true,
                                    modifiers: self.current_modifiers,
                                    viewport,
                                    bind_path: ir_node.bind.as_deref(),
                                    action: ir_node.action.as_ref(),
                                    clipboard_text: &clip_copy,
                                    text_measurer: measurer.as_ref(),
                                    active_drag: None,
                                    emitted_actions: Vec::new(),
                                    write_proposals: Vec::new(),
                                    request_capture: None,
                                    clipboard_write: None,
                                    request_file_dialog: None,
                                    start_drag: None,
                                    open_context_menu: None,
                                    dirty_layout: false,
                                    dirty_paint: false,
                                };
                                let handled = provider.on_pointer_event(
                                    &mut wctx,
                                    "doubleclick",
                                    button,
                                    x,
                                    y,
                                );
                                self.apply_widget_event_side_effects(
                                    surface_id,
                                    pointer_id,
                                    &target,
                                    wctx,
                                    &mut staged_actions,
                                    &mut staged_writes,
                                    &mut outcome,
                                );
                                self.swap_out_borrowed_lists(swapped_lists, &mut props);
                                if let Some(slot) = self.resolved_props.get_mut(&target) {
                                    *slot = props;
                                }
                                if let Some(live) = self.instances.nodes.get_mut(&target) {
                                    live.state = state_buf;
                                }
                                if handled {
                                    outcome.consumed = true;
                                }
                            }
                        }
                    }
                }
            } else {
                self.last_pointer_down = Some((surface_id, button, target.clone(), [x, y], now_ms));
            }
        }

        outcome.emitted_actions.extend(staged_actions);
        for (path, tv) in staged_writes {
            if let Err(err) = self.reactive.request_write(&path, tv) {
                outcome.rejected_writes.push((path, err.to_string()));
            }
        }

        if kind == "pointerup" {
            self.instances
                .release_capture_on_surface(surface_id, pointer_id);
        }

        outcome.write_proposals = self.commit_and_sync_writes();
        Ok(outcome)
    }

    /// Advance injected gesture clock (e.g. for `LongPress` recognition, `EVENT-03`) and tooltip hover timer (`C3`).
    pub fn tick_gestures(&mut self, now_ms: u64) -> Vec<GestureAction> {
        let _ = self.tick_time(now_ms);
        self.gestures.tick(now_ms)
    }

    /// Mouse wheel / trackpad scroll dispatch at logical coordinate `(x, y)` (`M8.1`).
    pub fn wheel_event(
        &mut self,
        surface_id: u64,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    ) -> Result<FrameInputOutcome, UiError> {
        let mut outcome = FrameInputOutcome::default();
        let target = self
            .hit_instance_at(x, y)
            .or_else(|| self.deepest_container_at(x, y));
        let Some(target) = target else {
            return Ok(outcome);
        };
        outcome.hit_author_id = Some(target.author_id.clone());
        outcome.effective_target = Some(target.clone());

        let mut chain = Vec::new();
        let mut cur = Some(target);
        while let Some(id) = cur {
            chain.push(id.clone());
            cur = self.instances.nodes.get(&id).and_then(|n| n.parent.clone());
        }

        let mut staged_actions = Vec::new();
        let mut staged_writes = Vec::new();

        let viewport = self
            .last_viewport
            .unwrap_or(Rect::new(0.0, 0.0, 1280.0, 720.0));
        let (eff_dx, eff_dy) = if self.current_modifiers.shift && dx.abs() < 1e-4 {
            (dy, 0.0)
        } else {
            (dx, dy)
        };
        for inst_id in chain {
            let Some(path) = self.id_to_node_index.get(&inst_id).cloned() else {
                continue;
            };
            let Some(ir_node) = node_at_path(&self.active_root, &path).cloned() else {
                continue;
            };
            if is_node_disabled(&ir_node, self.resolved_props.get(&inst_id)) {
                continue;
            }
            if let Some(provider) = self.widget_registry.get(&ir_node.kind).cloned() {
                let mut props = self
                    .resolved_props
                    .get_mut(&inst_id)
                    .map(std::mem::take)
                    .unwrap_or_default();
                let swapped_lists = self.swap_in_borrowed_lists(&inst_id, &mut props);
                let rect = self
                    .layout
                    .rects
                    .get(&inst_id.author_id)
                    .copied()
                    .unwrap_or_default();
                let clip_copy = self.clipboard_text.clone();
                let measurer = Arc::clone(&self.text_measurer);
                let mut state_buf = self.instances.state(&inst_id).cloned().unwrap_or_default();
                let parent_rect = self.parent_rect_for(&inst_id, viewport);
                let mut wctx = WidgetEventCtx {
                    author_id: &inst_id.author_id,
                    kind: &ir_node.kind,
                    rect,
                    parent_rect,
                    props: &props,
                    state: &mut state_buf,
                    hovered: self.hovered.contains(&inst_id),
                    pressed: self.pressed.contains(&inst_id),
                    focused: self.instances.focus.as_ref() == Some(&inst_id),
                    disabled: false,
                    press_matched: false,
                    modifiers: self.current_modifiers,
                    viewport,
                    bind_path: ir_node.bind.as_deref(),
                    action: ir_node.action.as_ref(),
                    clipboard_text: &clip_copy,
                    text_measurer: measurer.as_ref(),
                    active_drag: None,
                    emitted_actions: Vec::new(),
                    write_proposals: Vec::new(),
                    request_capture: None,
                    clipboard_write: None,
                    request_file_dialog: None,
                    start_drag: None,
                    open_context_menu: None,
                    dirty_layout: false,
                    dirty_paint: false,
                };
                let handled = provider.on_wheel(&mut wctx, eff_dx, eff_dy);
                self.apply_widget_event_side_effects(
                    surface_id,
                    0,
                    &inst_id,
                    wctx,
                    &mut staged_actions,
                    &mut staged_writes,
                    &mut outcome,
                );
                self.swap_out_borrowed_lists(swapped_lists, &mut props);
                if let Some(slot) = self.resolved_props.get_mut(&inst_id) {
                    *slot = props;
                }
                if let Some(live) = self.instances.nodes.get_mut(&inst_id) {
                    live.state = state_buf;
                }
                if handled {
                    outcome.consumed = true;
                    break;
                }
            }
            // Generic clipped container wheel scroll fallback (when `clip=true` on a container)
            let is_clipped = matches!(
                self.resolved_props
                    .get(&inst_id)
                    .and_then(|p| p.get("clip")),
                Some(TypedValue::Bool(true))
            );
            if is_clipped {
                if let Some(live) = self.instances.nodes.get_mut(&inst_id) {
                    let cur_y = live
                        .state
                        .get("scroll_y")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0);
                    let cur_x = live
                        .state
                        .get("scroll_x")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0);
                    live.state.insert(
                        "scroll_y".into(),
                        TypedValue::Float((cur_y - dy as f64).max(0.0)),
                    );
                    live.state.insert(
                        "scroll_x".into(),
                        TypedValue::Float((cur_x - dx as f64).max(0.0)),
                    );
                    self.dirty_paint = true;
                    outcome.consumed = true;
                    break;
                }
            }
        }

        outcome.emitted_actions.extend(staged_actions);
        for (path, tv) in staged_writes {
            if let Err(err) = self.reactive.request_write(&path, tv) {
                outcome.rejected_writes.push((path, err.to_string()));
            }
        }
        outcome.write_proposals = self.commit_and_sync_writes();
        Ok(outcome)
    }

    /// Keyboard event routing to focused widget + `Tab` / `Shift+Tab` focus traversal + fallback actions (`M8.1`, `N14`).
    pub fn key_event(&mut self, key: &UiKeyEvent) -> Result<FrameInputOutcome, UiError> {
        let mut outcome = FrameInputOutcome::default();
        self.current_modifiers = key.modifiers;
        let focused_captures_modifiers = self
            .instances
            .focus
            .as_ref()
            .and_then(|fid| self.resolved_props.get(fid))
            .and_then(|p| p.get("capture_modifiers"))
            .and_then(TypedValue::as_bool)
            .unwrap_or(false);
        if !key.pressed && !focused_captures_modifiers {
            return Ok(outcome);
        }

        // Escape cancels active drag or dismisses open overlays first (`C5`, `C7`, `N9`)
        if key.key == "Escape" {
            self.drag_candidate = None;
            if let Some(drag) = self.active_drag.take() {
                outcome.drag_drop_events.push(DragDropEvent::DragCancel {
                    source_id: drag.source_author_id,
                    payload: drag.payload,
                });
                self.dirty_paint = true;
                outcome.consumed = true;
                return Ok(outcome);
            }
            if self.close_overlays() {
                outcome.consumed = true;
                outcome.write_proposals = self.commit_and_sync_writes();
                return Ok(outcome);
            }
        }

        let mut staged_actions = Vec::new();
        let mut staged_writes = Vec::new();
        let viewport = self
            .last_viewport
            .unwrap_or(Rect::new(0.0, 0.0, 1280.0, 720.0));

        if let Some(focused_id) = self.instances.focus.clone() {
            outcome.effective_target = Some(focused_id.clone());
            outcome.hit_author_id = Some(focused_id.author_id.clone());

            let mut chain = Vec::new();
            let mut cur = Some(focused_id.clone());
            while let Some(id) = cur {
                chain.push(id.clone());
                cur = self.instances.nodes.get(&id).and_then(|n| n.parent.clone());
            }

            for inst_id in chain {
                let Some(path) = self.id_to_node_index.get(&inst_id).cloned() else {
                    continue;
                };
                let Some(ir_node) = node_at_path(&self.active_root, &path).cloned() else {
                    continue;
                };
                if is_node_disabled(&ir_node, self.resolved_props.get(&inst_id)) {
                    continue;
                }
                if let Some(provider) = self.widget_registry.get(&ir_node.kind).cloned() {
                    let mut props = self
                        .resolved_props
                        .get_mut(&inst_id)
                        .map(std::mem::take)
                        .unwrap_or_default();
                    let swapped_lists = self.swap_in_borrowed_lists(&inst_id, &mut props);
                    let rect = self
                        .layout
                        .rects
                        .get(&inst_id.author_id)
                        .copied()
                        .unwrap_or_default();
                    let clip_copy = self.clipboard_text.clone();
                    let measurer = Arc::clone(&self.text_measurer);
                    let mut state_buf = self.instances.state(&inst_id).cloned().unwrap_or_default();
                    let parent_rect = self.parent_rect_for(&inst_id, viewport);
                    let mut wctx = WidgetEventCtx {
                        author_id: &inst_id.author_id,
                        kind: &ir_node.kind,
                        rect,
                        parent_rect,
                        props: &props,
                        state: &mut state_buf,
                        hovered: self.hovered.contains(&inst_id),
                        pressed: self.pressed.contains(&inst_id),
                        focused: self.instances.focus.as_ref() == Some(&inst_id),
                        disabled: false,
                        press_matched: false,
                        modifiers: key.modifiers,
                        viewport,
                        bind_path: ir_node.bind.as_deref(),
                        action: ir_node.action.as_ref(),
                        clipboard_text: &clip_copy,
                        text_measurer: measurer.as_ref(),
                        active_drag: None,
                        emitted_actions: Vec::new(),
                        write_proposals: Vec::new(),
                        request_capture: None,
                        clipboard_write: None,
                        request_file_dialog: None,
                        start_drag: None,
                        open_context_menu: None,
                        dirty_layout: false,
                        dirty_paint: false,
                    };
                    let handled = provider.on_key(&mut wctx, key);
                    self.apply_widget_event_side_effects(
                        1,
                        0,
                        &inst_id,
                        wctx,
                        &mut staged_actions,
                        &mut staged_writes,
                        &mut outcome,
                    );
                    self.swap_out_borrowed_lists(swapped_lists, &mut props);
                    if let Some(slot) = self.resolved_props.get_mut(&inst_id) {
                        *slot = props;
                    }
                    if let Some(live) = self.instances.nodes.get_mut(&inst_id) {
                        live.state = state_buf;
                    }
                    if handled {
                        outcome.consumed = true;
                        break;
                    }
                }
                // Fallback keyboard activation on focused actionable node
                if inst_id == focused_id && (key.key == "Enter" || key.key == "Space") {
                    if let Some(act) = &ir_node.action {
                        staged_actions.push(self.interpolate_action(act));
                        outcome.consumed = true;
                        break;
                    }
                }
            }
        }

        // Focus traversal on unconsumed Tab / Shift+Tab
        if !outcome.consumed && key.key == "Tab" {
            self.cycle_focus(key.modifiers.shift);
            if let Some(focused_author) = self.instances.focus.as_ref().map(|i| i.author_id.clone())
            {
                self.scroll_into_view(&focused_author);
            }
            outcome.consumed = true;
            outcome.effective_target = self.instances.focus.clone();
            outcome.hit_author_id = self.instances.focus.as_ref().map(|i| i.author_id.clone());
        }

        outcome.emitted_actions.extend(staged_actions);
        for (path, tv) in staged_writes {
            if let Err(err) = self.reactive.request_write(&path, tv) {
                outcome.rejected_writes.push((path, err.to_string()));
            }
        }
        outcome.write_proposals = self.commit_and_sync_writes();
        Ok(outcome)
    }

    /// Deliver committed printable text or IME text to the currently focused widget (`M8.1`).
    pub fn text_input_event(&mut self, text: &str) -> Result<FrameInputOutcome, UiError> {
        let mut outcome = FrameInputOutcome::default();
        if text.is_empty() {
            return Ok(outcome);
        }
        let Some(focused_id) = self.instances.focus.clone() else {
            return Ok(outcome);
        };
        outcome.effective_target = Some(focused_id.clone());
        outcome.hit_author_id = Some(focused_id.author_id.clone());

        let Some(path) = self.id_to_node_index.get(&focused_id).cloned() else {
            return Ok(outcome);
        };
        let Some(ir_node) = node_at_path(&self.active_root, &path).cloned() else {
            return Ok(outcome);
        };
        if is_node_disabled(&ir_node, self.resolved_props.get(&focused_id)) {
            return Ok(outcome);
        }

        let mut staged_actions = Vec::new();
        let mut staged_writes = Vec::new();
        let viewport = self
            .last_viewport
            .unwrap_or(Rect::new(0.0, 0.0, 1280.0, 720.0));

        if let Some(provider) = self.widget_registry.get(&ir_node.kind).cloned() {
            let props = self
                .resolved_props
                .get_mut(&focused_id)
                .map(std::mem::take)
                .unwrap_or_default();
            let rect = self
                .layout
                .rects
                .get(&focused_id.author_id)
                .copied()
                .unwrap_or_default();
            let clip_copy = self.clipboard_text.clone();
            let measurer = Arc::clone(&self.text_measurer);
            let mut state_buf = self
                .instances
                .state(&focused_id)
                .cloned()
                .unwrap_or_default();
            let parent_rect = self.parent_rect_for(&focused_id, viewport);
            let mut wctx = WidgetEventCtx {
                author_id: &focused_id.author_id,
                kind: &ir_node.kind,
                rect,
                parent_rect,
                props: &props,
                state: &mut state_buf,
                hovered: self.hovered.contains(&focused_id),
                pressed: self.pressed.contains(&focused_id),
                focused: true,
                disabled: false,
                press_matched: false,
                modifiers: self.current_modifiers,
                viewport,
                bind_path: ir_node.bind.as_deref(),
                action: ir_node.action.as_ref(),
                clipboard_text: &clip_copy,
                text_measurer: measurer.as_ref(),
                active_drag: None,
                emitted_actions: Vec::new(),
                write_proposals: Vec::new(),
                request_capture: None,
                clipboard_write: None,
                request_file_dialog: None,
                start_drag: None,
                open_context_menu: None,
                dirty_layout: false,
                dirty_paint: false,
            };
            let handled = provider.on_text_input(&mut wctx, text);
            self.apply_widget_event_side_effects(
                1,
                0,
                &focused_id,
                wctx,
                &mut staged_actions,
                &mut staged_writes,
                &mut outcome,
            );
            if let Some(slot) = self.resolved_props.get_mut(&focused_id) {
                *slot = props;
            }
            if let Some(live) = self.instances.nodes.get_mut(&focused_id) {
                live.state = state_buf;
            }
            outcome.consumed = handled;
        }

        outcome.emitted_actions.extend(staged_actions);
        for (path, tv) in staged_writes {
            if let Err(err) = self.reactive.request_write(&path, tv) {
                outcome.rejected_writes.push((path, err.to_string()));
            }
        }
        outcome.write_proposals = self.commit_and_sync_writes();
        Ok(outcome)
    }

    /// Update live IME preedit composition state (`DESK-02`, `M8.1`).
    pub fn ime_preedit_event(&mut self, preedit: &str, cursor: Option<(usize, usize)>) {
        if self.ime_preedit != preedit || self.ime_preedit_cursor != cursor {
            self.ime_preedit = preedit.to_string();
            self.ime_preedit_cursor = cursor;
            self.dirty_paint = true;
        }
    }

    /// Return the logical screen-space caret/input rect of the currently focused widget for OS IME positioning (`G-76`, `G-85`).
    pub fn ime_cursor_area(&self) -> Option<Rect> {
        let focused = self.instances.focus.as_ref()?;
        let rect = self.screen_rect(&focused.author_id)?;
        if let Some(path) = self.id_to_node_index.get(focused) {
            if let Some(ir_node) = node_at_path(&self.active_root, path) {
                if let Some(provider) = self.widget_registry.get(&ir_node.kind) {
                    let empty = IndexMap::new();
                    let props = self.resolved_props.get(focused).unwrap_or(&empty);
                    let state = self.instances.state(focused).unwrap_or(&empty);
                    if let Some(area) = provider.ime_cursor_area_measured(
                        rect,
                        props,
                        state,
                        self.text_measurer.as_ref(),
                    ) {
                        return Some(area);
                    }
                }
            }
        }
        Some(rect)
    }

    /// Non-dispatching hit-test query at logical coordinate `(x, y)` (`B2`, `G-15`, `M10a`).
    ///
    /// Never mutates state or fires commands. Respects transforms, clips, scroll offsets,
    /// `z_layer`, `pointer_events="none"`, opaque panels, and `ViewportHole` cutouts.
    pub fn hit_test_query(&self, x: f32, y: f32) -> Option<UiHitResult> {
        let mut root_hit = HitNode::new("__query_hit_root");
        root_hit.children = self.query_hit_tree.clone();
        let aid = hit_test(&root_hit, [x, y])?;
        let inst_id = self
            .id_to_node_index
            .keys()
            .find(|id| id.author_id == aid)
            .cloned();
        let Some(inst_id) = inst_id else {
            return Some(UiHitResult {
                author_id: aid,
                kind: "Unknown".into(),
                interactive: false,
                blocks_pointer: true,
                viewport_hole: false,
            });
        };
        let path = self.id_to_node_index.get(&inst_id)?;
        let ir_node = node_at_path(&self.active_root, path)?;
        let props = self.resolved_props.get(&inst_id);
        let is_hole = matches!(
            props.and_then(|p| p.get("viewport_hole")),
            Some(TypedValue::Bool(true))
        ) || ir_node.flags.iter().any(|f| f == "viewport_hole");
        let disabled = is_node_disabled(ir_node, props);
        let interactive = !is_hole
            && !disabled
            && (self.widget_registry.contains(&ir_node.kind)
                || ir_node.action.is_some()
                || !ir_node.handlers.is_empty()
                || !ir_node.behaviors.is_empty()
                || ir_node.bind.is_some()
                || ir_node.flags.iter().any(|f| f == "hit" || f == "focus"));
        Some(UiHitResult {
            author_id: aid,
            kind: ir_node.kind.clone(),
            interactive,
            blocks_pointer: !is_hole,
            viewport_hole: is_hole,
        })
    }

    /// Return the currently focused node's author ID, if any (`N8`, `M10a`).
    pub fn focused_author_id(&self) -> Option<&str> {
        self.instances.focus.as_ref().map(|i| i.author_id.as_str())
    }

    /// Return `true` when focus is on a text-editing control (`Input` / `TextArea` / `NumberInput`)
    /// so host single-key shortcuts can yield cleanly (`N8`, `M10a`).
    pub fn is_text_input_focused(&self) -> bool {
        let Some(ref fid) = self.instances.focus else {
            return false;
        };
        let Some(path) = self.id_to_node_index.get(fid) else {
            return false;
        };
        let Some(node) = node_at_path(&self.active_root, path) else {
            return false;
        };
        if matches!(node.kind.as_str(), "Input" | "TextArea" | "NumberInput") {
            return true;
        }
        self.instances
            .state(fid)
            .is_some_and(|st| st.contains_key("renaming_id") || st.contains_key("editing_row"))
    }

    /// Programmatically set or clear focus by author ID (`N8`, `M10a`).
    pub fn set_focus_by_author(&mut self, author_id: Option<&str>, focus_visible: bool) -> bool {
        match author_id {
            None => {
                let changed = self.instances.focus.is_some() || self.focus_visible;
                let _ = self.instances.set_focus(None);
                self.focus_visible = false;
                if changed {
                    self.dirty_paint = true;
                }
                changed
            }
            Some(aid) => {
                let Some(id) = self.instance_id_by_author(aid) else {
                    return false;
                };
                if matches!(
                    self.resolved_props
                        .get(&id)
                        .and_then(|p| p.get("focusable")),
                    Some(TypedValue::Bool(false))
                ) {
                    return false;
                }
                let _ = self.instances.set_focus(Some(id));
                self.focus_visible = focus_visible;
                self.dirty_paint = true;
                true
            }
        }
    }

    /// Determine the OS cursor icon name at logical coordinate `(x, y)` (`M8.1`).
    pub fn cursor_at(&self, x: f32, y: f32) -> &'static str {
        let Some(target) = self.hit_instance_at(x, y) else {
            return "default";
        };
        let empty = IndexMap::new();
        let props = self.resolved_props.get(&target).unwrap_or(&empty);
        if let Some(TypedValue::String(c) | TypedValue::Enum(c)) = props.get("cursor") {
            return canonical_cursor_name(c);
        }
        if let Some(path) = self.id_to_node_index.get(&target) {
            if let Some(ir_node) = node_at_path(&self.active_root, path) {
                if let Some(provider) = self.widget_registry.get(&ir_node.kind) {
                    let state = self.instances.state(&target).unwrap_or(&empty);
                    if let Some(icon) = provider.cursor_icon(props, state) {
                        return icon;
                    }
                }
                if ir_node.action.is_some() {
                    return "pointer";
                }
            }
        }
        "default"
    }

    /// Export a live semantic accessibility tree snapshot `(root_id, focus_id, nodes)` (`DESK-03`, `M8.1`).
    pub fn accessibility_tree(&self) -> (u64, u64, Vec<CoreAccessibleNode>) {
        let mut nodes = Vec::new();
        let mut next_id = 1u64;
        let mut focus_id = 1u64;
        let root_id = self.collect_accessible_recursive(
            &self.active_root,
            &mut Vec::new(),
            &mut next_id,
            &mut focus_id,
            &mut nodes,
        );
        (root_id.unwrap_or(1), focus_id, nodes)
    }

    fn collect_accessible_recursive(
        &self,
        node: &IrNode,
        path: &mut Vec<usize>,
        next_id: &mut u64,
        focus_id: &mut u64,
        out: &mut Vec<CoreAccessibleNode>,
    ) -> Option<u64> {
        let inst_id = instance_id_for(&self.template.document_id, node, path);
        let empty = IndexMap::new();
        let props = self.resolved_props.get(&inst_id).unwrap_or(&empty);
        if matches!(props.get("visible"), Some(TypedValue::Bool(false)))
            || self.instances.is_node_effectively_hidden(&inst_id)
        {
            return None;
        }
        let id = *next_id;
        *next_id += 1;
        let focused = self.instances.focus.as_ref() == Some(&inst_id);
        if focused {
            *focus_id = id;
        }

        let mut child_ids = Vec::new();
        for (i, ch) in node.children.iter().enumerate() {
            path.push(i);
            if let Some(cid) = self.collect_accessible_recursive(ch, path, next_id, focus_id, out) {
                child_ids.push(cid);
            }
            path.pop();
        }

        let role = self
            .widget_registry
            .get(&node.kind)
            .and_then(|p| p.accessible_role())
            .or_else(|| {
                props.get("role").and_then(|v| match v {
                    TypedValue::String(s) | TypedValue::Enum(s) => Some(s.as_str()),
                    _ => None,
                })
            })
            .or_else(|| {
                self.catalog
                    .node_kind(&node.kind)
                    .and_then(|k| k.default_role.as_deref())
            })
            .unwrap_or("container")
            .to_string();

        let label = props
            .get("text")
            .or_else(|| props.get("label"))
            .and_then(|v| match v {
                TypedValue::String(s) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_default();

        let value_num = props.get("value").and_then(TypedValue::as_f64);
        let value_text = props.get("value").and_then(|v| match v {
            TypedValue::String(s) => Some(s.clone()),
            _ => None,
        });

        let bounds = self
            .layout
            .rects
            .get(&inst_id.author_id)
            .copied()
            .unwrap_or_default();

        out.push(CoreAccessibleNode {
            id,
            author_id: inst_id.author_id,
            role,
            label,
            bounds,
            disabled: is_node_disabled(node, Some(props)),
            focused,
            value_num,
            value_text,
            children: child_ids,
        });
        Some(id)
    }

    fn ancestor_chain(&self, start: &InstanceId) -> Vec<InstanceId> {
        let mut chain = Vec::new();
        let mut cur = Some(start.clone());
        while let Some(id) = cur {
            chain.push(id.clone());
            cur = self.instances.nodes.get(&id).and_then(|n| n.parent.clone());
        }
        chain
    }

    fn cycle_focus(&mut self, reverse: bool) {
        let visible_focusable: Vec<InstanceId> = self
            .focus_order
            .iter()
            .filter(|id| {
                let props = self.resolved_props.get(*id);
                !self.instances.is_node_effectively_hidden(id)
                    && !matches!(
                        props.and_then(|p| p.get("visible")),
                        Some(TypedValue::Bool(false))
                    )
                    && !matches!(
                        props.and_then(|p| p.get("disabled")),
                        Some(TypedValue::Bool(true))
                    )
                    && !matches!(
                        props.and_then(|p| p.get("focusable")),
                        Some(TypedValue::Bool(false))
                    )
            })
            .cloned()
            .collect();
        if visible_focusable.is_empty() {
            return;
        }
        let next = match self
            .instances
            .focus
            .as_ref()
            .and_then(|cur| visible_focusable.iter().position(|x| x == cur))
        {
            Some(idx) if reverse => {
                if idx == 0 {
                    visible_focusable.len() - 1
                } else {
                    idx - 1
                }
            }
            Some(idx) => (idx + 1) % visible_focusable.len(),
            None if reverse => visible_focusable.len() - 1,
            None => 0,
        };
        let _ = self
            .instances
            .set_focus(Some(visible_focusable[next].clone()));
        self.focus_visible = true;
        self.dirty_paint = true;
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_widget_event_side_effects(
        &mut self,
        surface_id: u64,
        pointer_id: u32,
        inst_id: &InstanceId,
        wctx: WidgetEventCtx<'_>,
        staged_actions: &mut Vec<ActionRef>,
        staged_writes: &mut Vec<(String, TypedValue)>,
        outcome: &mut FrameInputOutcome,
    ) {
        staged_actions.extend(wctx.emitted_actions);
        staged_writes.extend(wctx.write_proposals);
        if let Some(req_cap) = wctx.request_capture {
            if req_cap {
                let _ =
                    self.instances
                        .set_capture_on_surface(surface_id, pointer_id, inst_id.clone());
            } else {
                self.instances
                    .release_capture_on_surface(surface_id, pointer_id);
            }
        }
        if let Some(cw) = wctx.clipboard_write {
            self.clipboard_text = cw.clone();
            self.pending_clipboard_write = Some(cw.clone());
            outcome.clipboard_write = Some(cw);
        }
        if let Some(fd) = wctx.request_file_dialog {
            self.pending_file_dialogs.push(fd.clone());
            outcome.file_dialog_requests.push(fd);
        }
        if wctx.dirty_layout {
            self.dirty_layout = true;
            self.dirty_paint = true;
        } else if wctx.dirty_paint {
            self.dirty_paint = true;
        }
    }

    fn hit_instance_at(&self, x: f32, y: f32) -> Option<InstanceId> {
        let mut root_hit = HitNode::new("__hit_root");
        root_hit.children = self.hit_tree.clone();
        hit_test(&root_hit, [x, y]).map(|aid| {
            self.id_to_node_index
                .keys()
                .find(|id| id.author_id == aid)
                .cloned()
                .unwrap_or_else(|| InstanceId::simple(aid))
        })
    }

    fn deepest_container_at(&self, x: f32, y: f32) -> Option<InstanceId> {
        let mut found: Option<InstanceId> = None;
        for id in self.id_to_node_index.keys() {
            if let Some(r) = self.layout.rects.get(&id.author_id) {
                if r.contains(x, y) {
                    found = Some(id.clone());
                }
            }
        }
        found
    }

    fn resolve_node_recursive(
        &mut self,
        node: &IrNode,
        path: &mut Vec<usize>,
        bindings: &IndexMap<String, TypedValue>,
        prev_resolved: &IndexMap<InstanceId, IndexMap<String, TypedValue>>,
        allow_borrow_lists: bool,
        budget: &mut ExecutionBudget,
    ) -> Result<(), UiError> {
        let inst_id = instance_id_for(&self.template.document_id, node, path);
        let disabled = node.flags.iter().any(|f| f == "disabled")
            || matches!(
                node.props.get("disabled"),
                Some(PropValue::Literal(TypedValue::Bool(true)))
            );
        let is_hovered = self.hovered.contains(&inst_id);
        let is_pressed = self.pressed.contains(&inst_id);
        let is_focused = self.instances.focus.as_ref() == Some(&inst_id);

        let mut resolved = IndexMap::new();
        let node_state = self
            .instances
            .state(&inst_id)
            .map(typed_state_to_expr)
            .unwrap_or_default();

        // Evaluate `if <condition>:` control-flow node visibility live!
        if let Some(cond_str) = &node.condition {
            let cond_truth = eval_condition(cond_str, bindings, &node_state, budget)?;
            if !cond_truth {
                resolved.insert("visible".into(), TypedValue::Bool(false));
                self.resolved_props.insert(inst_id, resolved);
                return Ok(());
            }
        }

        let is_selected = node_state
            .get("selected")
            .and_then(|v| match v {
                ExprVal::Bool(b) => Some(*b),
                _ => None,
            })
            .unwrap_or(false)
            || match node.props.get("selected") {
                Some(pv) => matches!(
                    eval_prop_value(pv, &self.template.theme, bindings, &node_state, budget)?,
                    Some(TypedValue::Bool(true))
                ),
                None => false,
            };

        // Resolve positional prop (e.g. Button/Text/Window label)
        if let Some(pos) = &node.positional {
            let pos_key = self
                .catalog
                .node_kind(&node.kind)
                .and_then(|k| k.positional_prop.as_deref())
                .unwrap_or("text");
            let borrowed_pos = if allow_borrow_lists {
                if let PropValue::Binding(bp) | PropValue::WritableBinding(bp) = pos {
                    if matches!(bindings.get(bp), Some(TypedValue::List(_))) {
                        self.borrowed_list_props
                            .entry(inst_id.clone())
                            .or_default()
                            .push((pos_key.to_string(), bp.clone()));
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            };
            if !borrowed_pos {
                if let Some(tv) =
                    eval_prop_value(pos, &self.template.theme, bindings, &node_state, budget)?
                {
                    resolved.insert(pos_key.to_string(), tv);
                }
            }
        }

        // Gather candidate property keys present on node, styles, overrides, or states
        let mut keys: IndexSet<String> = IndexSet::new();
        for k in node.props.keys() {
            keys.insert(k.clone());
        }
        for sr in &node.states {
            for k in sr.props.keys() {
                keys.insert(k.clone());
            }
        }
        if let Some(ov) = self.instance_overrides.get(&inst_id.author_id) {
            for k in ov.keys() {
                keys.insert(k.clone());
            }
        }

        let prev_node_props = prev_resolved.get(&inst_id);

        for k in keys {
            // Zero-clone fast path for large `TypedValue::List` bindings (e.g. 4k+ TableView/TreeView rows, `C1`/`G-10`)
            if allow_borrow_lists
                && !node.states.iter().any(|sr| sr.props.contains_key(&k))
                && !self
                    .instance_overrides
                    .get(&inst_id.author_id)
                    .is_some_and(|m| m.contains_key(&k))
                && !node.transitions.iter().any(|t| t.property == k)
            {
                if let Some(PropValue::Binding(bp) | PropValue::WritableBinding(bp)) =
                    node.props.get(&k)
                {
                    if matches!(bindings.get(bp), Some(TypedValue::List(_))) {
                        self.borrowed_list_props
                            .entry(inst_id.clone())
                            .or_default()
                            .push((k, bp.clone()));
                        continue;
                    }
                }
            }
            let mut input = CascadeInput {
                disabled,
                ..CascadeInput::default()
            };
            if let Some(spec) = self.catalog.property(&k) {
                input.defaults.insert(k.clone(), spec.default.clone());
            }
            if let Some(pv) = node.props.get(&k) {
                if let Some(tv) =
                    eval_prop_value(pv, &self.template.theme, bindings, &node_state, budget)?
                {
                    match pv {
                        PropValue::Binding(_) | PropValue::WritableBinding(_) => {
                            input.binding.insert(k.clone(), tv);
                        }
                        _ => {
                            input.local.insert(k.clone(), tv);
                        }
                    }
                }
            }
            if let Some(ov) = self
                .instance_overrides
                .get(&inst_id.author_id)
                .and_then(|m| m.get(&k))
            {
                if let Some(tv) =
                    eval_prop_value(ov, &self.template.theme, bindings, &node_state, budget)?
                {
                    input.instance_override.insert(k.clone(), tv);
                }
            }
            for sr in &node.states {
                let active = match sr.state {
                    InteractionState::Normal => true,
                    InteractionState::Selected => is_selected,
                    InteractionState::Hover => is_hovered,
                    InteractionState::Focus => is_focused,
                    InteractionState::Pressed => is_pressed,
                    InteractionState::Disabled => disabled,
                };
                if active {
                    if let Some(pv) = sr.props.get(&k) {
                        if let Some(tv) = eval_prop_value(
                            pv,
                            &self.template.theme,
                            bindings,
                            &node_state,
                            budget,
                        )? {
                            let mut sm = IndexMap::new();
                            sm.insert(k.clone(), tv);
                            input.active_states.push((sr.state, sm));
                        }
                    }
                }
            }

            // Trigger automatic CSS-like transition tweens when a numeric base property changes!
            if let Some(tr) = node.transitions.iter().find(|t| t.property == k) {
                if let Ok(base_res) = resolve_property(&k, &input) {
                    if let (Some(prev_num), Some(next_num)) = (
                        prev_node_props
                            .and_then(|pm| pm.get(&k))
                            .and_then(TypedValue::as_f64),
                        base_res.base.as_f64(),
                    ) {
                        let anim_id = format!("__tr:{}:{k}", inst_id.author_id);
                        let already_targeting = self
                            .animations
                            .get(&anim_id)
                            .is_some_and(|a| !a.finished && (a.to - next_num).abs() < 1e-4);
                        if (prev_num - next_num).abs() > 1e-4 && !already_targeting {
                            self.animations.start_tween(
                                anim_id,
                                &inst_id.author_id,
                                &k,
                                prev_num,
                                next_num,
                                tr.duration_ms,
                                tr.easing,
                                AnimComposeMode::Replace,
                                ClockDomain::UiUnscaled,
                                0,
                            );
                        }
                    }
                }
            }

            input.animations = self.animations.overlays_for(&inst_id.author_id, &k);
            if let Ok(res) = resolve_property(&k, &input) {
                resolved.insert(k, res.value);
            }
        }

        // Also inject `<->` two-way binding value if bound in ReactiveGraph
        if let Some(bind_path) = &node.bind {
            if let Some(tv) = bindings.get(bind_path) {
                resolved.insert("value".into(), tv.clone());
            }
        }

        self.resolved_props.insert(inst_id, resolved);

        for (i, ch) in node.children.iter().enumerate() {
            path.push(i);
            self.resolve_node_recursive(
                ch,
                path,
                bindings,
                prev_resolved,
                allow_borrow_lists,
                budget,
            )?;
            path.pop();
        }
        Ok(())
    }

    fn build_layout_node(
        &self,
        node: &IrNode,
        path: &mut Vec<usize>,
        measurer: &dyn TextMeasurer,
    ) -> LayoutNode {
        let inst_id = instance_id_for(&self.template.document_id, node, path);
        let props = self.resolved_props.get(&inst_id);
        let state = self.instances.state(&inst_id);
        let default_algo = self
            .catalog
            .node_kind(&node.kind)
            .and_then(|s| s.layout_algorithm.clone())
            .unwrap_or_else(|| "flex_column".into());
        let mut style = LayoutStyle {
            algorithm: default_algo,
            ..LayoutStyle::default()
        };
        if node.flags.iter().any(|f| f == "fill") {
            style.flex_grow = 1.0;
        }
        if node.flags.iter().any(|f| f == "hidden") {
            style.visible = false;
        }
        let mut text = None;
        if let Some(p) = props {
            apply_resolved_props_to_layout_style(p, &mut style, &mut text);
        }
        let text_weight = props
            .and_then(|p| p.get("weight"))
            .and_then(TypedValue::as_f64)
            .map(|w| w.clamp(100.0, 900.0) as u16)
            .unwrap_or(400);
        // Generic leaf text nodes (e.g. `Text`) must include the same horizontal inset used when
        // painting so auto-width `Text` in `Stack`/`Row` never spuriously wraps (`G-64`).
        // Authoring `pad=0` sets `padding` explicitly to 0 and keeps text flush with the left edge.
        if node.children.is_empty()
            && text.is_some()
            && !self.widget_registry.contains(&node.kind)
            && props.is_none_or(|p| !p.contains_key("padding"))
        {
            style.padding.left = 8.0;
            style.padding.right = 8.0;
        }
        // Also honor FloatingWindow runtime geometry overrides from instance state (`N5`)
        if let Some(st) = state {
            if let Some(wx) = st.get("__win_x").and_then(TypedValue::as_f64) {
                style.anchor = Some(Anchor::TopLeft);
                style.offset_x = wx as f32;
            }
            if let Some(wy) = st.get("__win_y").and_then(TypedValue::as_f64) {
                style.anchor = Some(Anchor::TopLeft);
                style.offset_y = wy as f32;
            }
            if let Some(ww) = st.get("__win_w").and_then(TypedValue::as_f64) {
                style.width = Length::Px(ww as f32);
            }
            if let Some(wh) = st.get("__win_h").and_then(TypedValue::as_f64) {
                style.height = Length::Px(wh as f32);
            }
        }

        // Honor Collapsible collapsed/expanded layout (`C8`, `G-48`)
        let collapsible_collapsed = node.kind == "Collapsible"
            && state
                .and_then(|st| st.get("collapsed"))
                .and_then(TypedValue::as_bool)
                .or_else(|| {
                    props
                        .and_then(|p| p.get("collapsed"))
                        .and_then(TypedValue::as_bool)
                })
                .unwrap_or(false);
        if collapsible_collapsed {
            style.height = Length::Px(28.0);
        } else if node.kind == "Collapsible" {
            style.padding.top = style.padding.top.max(32.0);
            style.padding.left = style.padding.left.max(8.0);
            style.padding.right = style.padding.right.max(8.0);
            style.padding.bottom = style.padding.bottom.max(6.0);
        }

        let empty = IndexMap::new();
        let intrinsic_size = self.widget_registry.get(&node.kind).and_then(|prov| {
            prov.preferred_size_measured(props.unwrap_or(&empty), state.unwrap_or(&empty), measurer)
        });

        let mut children = Vec::with_capacity(node.children.len());
        if style.visible && !collapsible_collapsed {
            for (i, c) in node.children.iter().enumerate() {
                path.push(i);
                children.push(self.build_layout_node(c, path, measurer));
                path.pop();
            }
        }
        LayoutNode {
            id: inst_id.author_id,
            style,
            intrinsic_size,
            text,
            text_weight,
            children,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_node_paint_and_hit(
        &self,
        node: &IrNode,
        path: &mut Vec<usize>,
        color_profile: ColorProfile,
        measurer: &dyn TextMeasurer,
        parent_pointer_events: bool,
        borrowed_pool: &mut IndexMap<String, TypedValue>,
        bg_cmds: &mut Vec<DisplayCmd>,
        bg_hits: &mut Vec<HitNode>,
        bg_query_hits: &mut Vec<HitNode>,
        cmds: &mut Vec<DisplayCmd>,
        hits: &mut Vec<HitNode>,
        query_hits: &mut Vec<HitNode>,
        overlay_cmds: &mut Vec<DisplayCmd>,
        overlay_hits: &mut Vec<HitNode>,
        overlay_query_hits: &mut Vec<HitNode>,
        uses_time_materials: &mut bool,
        has_spinners: &mut bool,
    ) {
        let inst_id = instance_id_for(&self.template.document_id, node, path);
        if self.instances.is_node_effectively_hidden(&inst_id)
            || self.hidden_override_nodes.contains(&inst_id.author_id)
        {
            return;
        }
        let empty = IndexMap::new();
        let props = self.resolved_props.get(&inst_id).unwrap_or(&empty);
        if matches!(props.get("visible"), Some(TypedValue::Bool(false))) {
            return;
        }
        let Some(&rect) = self.layout.rects.get(&inst_id.author_id) else {
            return;
        };
        let eff_pointer_events = match props.get("pointer_events") {
            Some(TypedValue::Enum(s) | TypedValue::String(s)) if s == "none" => false,
            Some(TypedValue::Enum(s) | TypedValue::String(s)) if s == "auto" => true,
            _ => parent_pointer_events,
        };
        let z_layer = match props.get("z_layer") {
            Some(TypedValue::Enum(s) | TypedValue::String(s)) => s.as_str(),
            _ => "normal",
        };
        let state = self.instances.state(&inst_id).unwrap_or(&empty);
        let hovered = self.hovered.contains(&inst_id);
        let pressed = self.pressed.contains(&inst_id);
        let focused = self.instances.focus.as_ref() == Some(&inst_id);
        let focus_visible = focused && self.focus_visible;
        let disabled = is_node_disabled(node, Some(props));

        // Check transforms (`translate_x`, `translate_y`, `rotation`, `scale`, `scale_x`, `scale_y`)
        let tx = prop_f32(props, "translate_x").unwrap_or(0.0);
        let ty = prop_f32(props, "translate_y").unwrap_or(0.0);
        let rot_deg = prop_f32(props, "rotation").unwrap_or(0.0);
        let uniform_scale = prop_f32(props, "scale").unwrap_or(1.0);
        let sx = prop_f32(props, "scale_x").unwrap_or(uniform_scale);
        let sy = prop_f32(props, "scale_y").unwrap_or(uniform_scale);
        let has_transform = tx.abs() > 1e-4
            || ty.abs() > 1e-4
            || rot_deg.abs() > 1e-4
            || (sx - 1.0).abs() > 1e-4
            || (sy - 1.0).abs() > 1e-4;
        let transform = if has_transform {
            let cx = rect.x + rect.w * 0.5;
            let cy = rect.y + rect.h * 0.5;
            let to_origin = Affine2D::translate(-cx, -cy);
            let scale_m = Affine2D::scale(sx, sy);
            let rot_m = Affine2D::trs(0.0, 0.0, 1.0, rot_deg.to_radians());
            let back = Affine2D::translate(cx + tx, cy + ty);
            back.compose(rot_m).compose(scale_m).compose(to_origin)
        } else {
            Affine2D::IDENTITY
        };

        // Check layer effects (`opacity`, `blend_mode`, `mask_shape`, `blur`, `backdrop_blur`, `brightness`)
        let opacity = props
            .get("opacity")
            .and_then(TypedValue::as_f64)
            .unwrap_or(1.0)
            .clamp(0.0, 1.0) as f32;
        let blend = props
            .get("blend_mode")
            .and_then(|v| match v {
                TypedValue::Enum(s) | TypedValue::String(s) => BlendMode::parse(s).ok(),
                _ => None,
            })
            .unwrap_or(BlendMode::SourceOver);
        let radius = prop_f32(props, "radius").unwrap_or(0.0);
        let parsed_polygon = props.get("hit_polygon").and_then(|v| match v {
            TypedValue::String(s) if !s.is_empty() => parse_hit_polygon(s, rect),
            _ => None,
        });
        let mask_shape = match props.get("mask_shape").and_then(|v| match v {
            TypedValue::Enum(s) | TypedValue::String(s) => Some(s.as_str()),
            _ => None,
        }) {
            Some("circle") => Some(Shape::circle(
                rect.x + rect.w * 0.5,
                rect.y + rect.h * 0.5,
                rect.w.min(rect.h) * 0.5,
            )),
            Some("rounded") => Some(Shape::rounded_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                radius.max(8.0),
            )),
            Some("polygon") => parsed_polygon.clone(),
            _ => None,
        };
        let mut filters = Vec::new();
        if let Some(b) = prop_f32(props, "blur") {
            if b > 0.0 {
                filters.push(FilterOp::Blur { radius: b });
            }
        }
        if let Some(bb) = prop_f32(props, "backdrop_blur") {
            if bb > 0.0 {
                filters.push(FilterOp::BackdropBlur { radius: bb });
            }
        }
        if let Some(br) = prop_f32(props, "brightness") {
            if (br - 1.0).abs() > 1e-4 {
                filters.push(FilterOp::Brightness { factor: br });
            }
        }
        let needs_layer = opacity < 0.999
            || blend != BlendMode::SourceOver
            || mask_shape.is_some()
            || !filters.is_empty();

        // Check clipping & scroll offset
        let scroll_x = state
            .get("scroll_x")
            .and_then(TypedValue::as_f64)
            .or_else(|| props.get("scroll_x").and_then(TypedValue::as_f64))
            .unwrap_or(0.0) as f32;
        let scroll_y = state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .or_else(|| props.get("scroll_y").and_then(TypedValue::as_f64))
            .unwrap_or(0.0) as f32;
        let has_scroll = scroll_x.abs() > 1e-4 || scroll_y.abs() > 1e-4;
        let clip_shape = match props.get("clip_shape").and_then(|v| match v {
            TypedValue::Enum(s) | TypedValue::String(s) => Some(s.as_str()),
            _ => None,
        }) {
            Some("circle") => Some(Shape::circle(
                rect.x + rect.w * 0.5,
                rect.y + rect.h * 0.5,
                rect.w.min(rect.h) * 0.5,
            )),
            Some("rounded") => Some(Shape::rounded_rect(rect.x, rect.y, rect.w, rect.h, radius)),
            Some("rect") => Some(Shape::Rect {
                x: rect.x,
                y: rect.y,
                w: rect.w,
                h: rect.h,
                radius,
            }),
            _ if matches!(props.get("clip"), Some(TypedValue::Bool(true))) || has_scroll => {
                Some(Shape::Rect {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: rect.h,
                    radius,
                })
            }
            _ => None,
        };

        // Emit self commands into `self_cmds` and determine self hit shape
        let mut self_cmds = Vec::new();
        let mut self_hit_shape: Option<Shape> = None;
        let mut self_query_shape: Option<Shape> = None;

        // 1. ViewportHole (transparent 3D swapchain cutout)
        let is_viewport_hole = matches!(props.get("viewport_hole"), Some(TypedValue::Bool(true)))
            || node.flags.iter().any(|f| f == "viewport_hole");
        if is_viewport_hole {
            self_cmds.push(DisplayCmd::ViewportHole {
                id: inst_id.author_id.clone(),
                rect,
            });
            if eff_pointer_events {
                self_query_shape = Some(Shape::Rect {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: rect.h,
                    radius,
                });
            }
        }

        // 2. External RenderTexture surface (`DrawExternalSurface`)
        if let Some(TypedValue::Int(surf_id)) = props.get("external_surface") {
            if *surf_id > 0 {
                self_cmds.push(DisplayCmd::DrawExternalSurface {
                    surface: ResourceHandle::new(*surf_id as u32, 1),
                    src_rect: Rect::new(0.0, 0.0, 1.0, 1.0),
                    dst_rect: rect,
                    color_profile,
                    sync_fence: 0,
                });
            }
        }

        // 3. Custom WGSL Material (`DrawMaterial`)
        if let Some(TypedValue::String(mat_id) | TypedValue::AssetRef(mat_id)) =
            props.get("material")
        {
            if !mat_id.is_empty() {
                *uses_time_materials = true;
                let mat_shape = parsed_polygon.clone().unwrap_or(Shape::Rect {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: rect.h,
                    radius,
                });
                let mut uniforms = IndexMap::new();
                uniforms.insert("time".into(), self.elapsed_time_s);
                uniforms.insert(
                    "intensity".into(),
                    prop_f32(props, "material_intensity").unwrap_or(1.0),
                );
                uniforms.insert("hovered".into(), if hovered { 1.0 } else { 0.0 });
                uniforms.insert("pressed".into(), if pressed { 1.0 } else { 0.0 });
                if let Some(v) = props.get("value").and_then(TypedValue::as_f64) {
                    uniforms.insert("value".into(), v as f32);
                }
                self_cmds.push(DisplayCmd::DrawMaterial {
                    shape: mat_shape,
                    material_id: mat_id.clone(),
                    uniforms,
                    textures: Vec::new(),
                });
            }
        }

        // 4. Declarative `SkinDef` (if attached via `node.skin` or `skin=...` prop)
        let skin_name = node.skin.as_deref().or_else(|| {
            props.get("skin").and_then(|v| match v {
                TypedValue::String(s) if !s.is_empty() => Some(s.as_str()),
                _ => None,
            })
        });
        let mut rendered_by_skin = false;
        if let Some(sname) = skin_name {
            if let Some(skin_def) = self.skins.get(sname) {
                if eval_skin_display_cmds(
                    skin_def,
                    rect,
                    props,
                    state,
                    hovered,
                    pressed,
                    focused,
                    &mut self_cmds,
                )
                .is_ok()
                {
                    rendered_by_skin = true;
                }
            }
        }

        // 5. Registered `WidgetPaintProvider` OR generic primitive rendering
        if node.kind == "Spinner" {
            *has_spinners = true;
        }
        if !rendered_by_skin {
            if let Some(provider) = self.widget_registry.get(&node.kind) {
                let mut temp_props_owned: Option<IndexMap<String, TypedValue>> = None;
                let mut swapped_entries: Vec<(String, String)> = Vec::new();
                if let Some(blist) = self.borrowed_list_props.get(&inst_id) {
                    if !blist.is_empty() {
                        let mut pclone = props.clone();
                        for (prop_k, bind_p) in blist {
                            if let Some(val) = borrowed_pool.swap_remove(bind_p) {
                                pclone.insert(prop_k.clone(), val);
                                swapped_entries.push((prop_k.clone(), bind_p.clone()));
                            }
                        }
                        temp_props_owned = Some(pclone);
                    }
                }
                let eff_props = temp_props_owned.as_ref().unwrap_or(props);
                let hit_shape = parsed_polygon
                    .clone()
                    .unwrap_or_else(|| provider.hit_shape_with_state(rect, eff_props, state));
                if eff_pointer_events {
                    self_hit_shape = Some(hit_shape.clone());
                    self_query_shape = Some(hit_shape);
                }
                let pctx = WidgetPaintCtx {
                    author_id: &inst_id.author_id,
                    kind: &node.kind,
                    rect,
                    props: eff_props,
                    state,
                    hovered,
                    pressed,
                    focused,
                    focus_visible,
                    disabled,
                    theme: &self.template.theme,
                    elapsed_time_s: self.elapsed_time_s,
                    ime_preedit: if focused { &self.ime_preedit } else { "" },
                    text_measurer: measurer,
                };
                provider.emit_display_cmds_ctx(&pctx, &mut self_cmds);
                if let Some(ov_shape) = provider.overlay_hit_shape(rect, eff_props, state) {
                    provider.emit_overlay_cmds_ctx(&pctx, overlay_cmds);
                    if eff_pointer_events {
                        overlay_hits.push(
                            HitNode::new(inst_id.author_id.clone()).with_shape(ov_shape.clone()),
                        );
                        overlay_query_hits
                            .push(HitNode::new(inst_id.author_id.clone()).with_shape(ov_shape));
                    }
                }
                if let Some(mut owned) = temp_props_owned {
                    for (prop_k, bind_p) in swapped_entries {
                        if let Some(val) = owned.swap_remove(&prop_k) {
                            borrowed_pool.insert(bind_p, val);
                        }
                    }
                }
            } else {
                let bg = props.get("background").and_then(|v| match v {
                    TypedValue::Color(c) => Some(PaintFill::Solid(*c)),
                    TypedValue::Gradient(g) => Some(PaintFill::LinearGradient {
                        rect,
                        gradient: g.clone(),
                    }),
                    _ => None,
                });
                let stroke = props
                    .get("border")
                    .or_else(|| props.get("border_color"))
                    .and_then(|v| match v {
                        TypedValue::Color(c) => {
                            let w = prop_f32(props, "stroke_width")
                                .or_else(|| prop_f32(props, "border_width"))
                                .unwrap_or(1.0);
                            Some(StrokeStyle {
                                color: *c,
                                width: w,
                            })
                        }
                        _ => None,
                    });
                let shadow_blur = prop_f32(props, "shadow_blur")
                    .unwrap_or(0.0)
                    .max(prop_f32(props, "glow").unwrap_or(0.0));
                let shadow = if shadow_blur > 0.0 {
                    let scol = props
                        .get("shadow_color")
                        .and_then(|v| match v {
                            TypedValue::Color(c) => Some(*c),
                            _ => None,
                        })
                        .unwrap_or(Color::rgba(0, 0, 0, 140));
                    Some(DropShadow {
                        blur: shadow_blur,
                        color: scol,
                        offset_x: prop_f32(props, "shadow_offset_x").unwrap_or(0.0),
                        offset_y: prop_f32(props, "shadow_offset_y").unwrap_or(0.0),
                    })
                } else {
                    None
                };

                let geom_shape = parsed_polygon.clone().unwrap_or(Shape::Rect {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: rect.h,
                    radius,
                });

                let has_opaque_chrome = bg.is_some() || stroke.is_some();
                if has_opaque_chrome || shadow.is_some() {
                    self_cmds.push(DisplayCmd::DrawGeometry {
                        shape: geom_shape.clone(),
                        fill: bg,
                        stroke,
                        shadow,
                        antialias: true,
                    });
                }

                // Grid striped=true alternating row bands (`C8`, `G-48`)
                if node.kind == "Grid"
                    && matches!(props.get("striped"), Some(TypedValue::Bool(true)))
                {
                    let mut row_bands: Vec<(f32, f32)> = Vec::new();
                    for (ci, child) in node.children.iter().enumerate() {
                        path.push(ci);
                        let cid = instance_id_for(&self.template.document_id, child, path);
                        path.pop();
                        if let Some(cr) = self.layout.rects.get(&cid.author_id) {
                            if let Some(existing) = row_bands
                                .iter_mut()
                                .find(|(ry, _)| (*ry - cr.y).abs() < 2.0)
                            {
                                existing.1 = existing.1.max(cr.h);
                            } else {
                                row_bands.push((cr.y, cr.h));
                            }
                        }
                    }
                    row_bands.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let stripe_col = if matches!(self.template.theme.as_str(), "Classic" | "Modern")
                    {
                        Color::rgba(0, 0, 0, 10)
                    } else {
                        Color::rgba(255, 255, 255, 11)
                    };
                    for (ri, (ry, rh)) in row_bands.into_iter().enumerate() {
                        if ri % 2 == 1 && rh > 0.5 {
                            self_cmds.push(DisplayCmd::DrawGeometry {
                                shape: Shape::Rect {
                                    x: rect.x + 1.0,
                                    y: ry,
                                    w: (rect.w - 2.0).max(1.0),
                                    h: rh,
                                    radius: 3.0,
                                },
                                fill: Some(PaintFill::Solid(stripe_col)),
                                stroke: None,
                                shadow: None,
                                antialias: false,
                            });
                        }
                    }
                }

                if let Some(TypedValue::String(label)) = props.get("text") {
                    if !label.is_empty() {
                        let size = prop_f32(props, "font")
                            .or_else(|| prop_f32(props, "font_size"))
                            .unwrap_or(14.0);
                        let font_family = props
                            .get("font_family")
                            .and_then(|v| match v {
                                TypedValue::String(s) if !s.is_empty() => Some(s.clone()),
                                _ => None,
                            })
                            .unwrap_or_else(|| "sans".into());
                        let weight = props
                            .get("weight")
                            .and_then(TypedValue::as_f64)
                            .map(|w| w.clamp(100.0, 900.0) as u16)
                            .unwrap_or(400);
                        let color = props
                            .get("color")
                            .and_then(|v| match v {
                                TypedValue::Color(c) => Some(*c),
                                _ => None,
                            })
                            .unwrap_or_else(|| default_text_color(&self.template.theme));
                        let align = match props.get("text_align").and_then(|v| match v {
                            TypedValue::Enum(s) | TypedValue::String(s) => Some(s.as_str()),
                            _ => None,
                        }) {
                            Some("center") => TextAlign::Center,
                            Some("right") => TextAlign::Right,
                            _ => TextAlign::Left,
                        };
                        let (pad_l, pad_r) = match props.get("padding") {
                            Some(TypedValue::Insets(ins)) => (ins.left, ins.right),
                            Some(TypedValue::Length(Length::Px(px))) => (*px, *px),
                            Some(TypedValue::Float(f)) => (*f as f32, *f as f32),
                            _ => (8.0, 8.0),
                        };
                        let text_x = match align {
                            TextAlign::Center => rect.x + pad_l + (rect.w - pad_l - pad_r) * 0.5,
                            TextAlign::Right => rect.x + rect.w - pad_r,
                            TextAlign::Left => rect.x + pad_l,
                        };
                        let max_w = (rect.w - pad_l - pad_r).max(1.0);
                        let truncate =
                            matches!(props.get("truncate"), Some(TypedValue::Bool(true)));
                        let rendered_text = if truncate {
                            truncate_text_ellipsis(
                                label,
                                max_w,
                                &font_family,
                                size,
                                weight,
                                measurer,
                            )
                        } else {
                            label.clone()
                        };
                        let text_y = if !truncate && rect.h > size * 2.2 {
                            rect.y + size * 0.68
                        } else {
                            rect.y + rect.h * 0.5
                        };
                        self_cmds.push(DisplayCmd::DrawGlyphRun {
                            font_family,
                            text: rendered_text,
                            x: text_x,
                            y: text_y,
                            size,
                            weight,
                            color,
                            align,
                            max_width: if truncate { None } else { Some(max_w) },
                            glyphs: Vec::new(),
                        });
                    }
                }

                let has_tooltip = props
                    .get("tooltip")
                    .and_then(TypedValue::as_str)
                    .is_some_and(|s| !s.is_empty())
                    || props
                        .get("disabled_tooltip")
                        .and_then(TypedValue::as_str)
                        .is_some_and(|s| !s.is_empty());
                let interactive = node.action.is_some()
                    || !node.handlers.is_empty()
                    || !node.behaviors.is_empty()
                    || node.bind.is_some()
                    || parsed_polygon.is_some()
                    || node.flags.iter().any(|f| f == "hit" || f == "focus");
                if eff_pointer_events && (interactive || has_tooltip) {
                    self_hit_shape = Some(geom_shape.clone());
                    self_query_shape = Some(geom_shape);
                } else if eff_pointer_events && has_opaque_chrome && self_query_shape.is_none() {
                    self_query_shape = Some(geom_shape);
                }
            }
        } else if eff_pointer_events {
            let s = parsed_polygon.unwrap_or(Shape::Rect {
                x: rect.x,
                y: rect.y,
                w: rect.w,
                h: rect.h,
                radius,
            });
            self_hit_shape = Some(s.clone());
            self_query_shape = Some(s);
        }

        // Emit children recursively into child buffers
        let mut child_cmds = Vec::new();
        let mut child_hits = Vec::new();
        let mut child_query_hits = Vec::new();
        for (i, ch) in node.children.iter().enumerate() {
            path.push(i);
            self.emit_node_paint_and_hit(
                ch,
                path,
                color_profile,
                measurer,
                eff_pointer_events,
                borrowed_pool,
                bg_cmds,
                bg_hits,
                bg_query_hits,
                &mut child_cmds,
                &mut child_hits,
                &mut child_query_hits,
                overlay_cmds,
                overlay_hits,
                overlay_query_hits,
                uses_time_materials,
                has_spinners,
            );
            path.pop();
        }

        // Compose scroll + clip around children
        let mut combined_cmds = self_cmds;
        if !child_cmds.is_empty() {
            let scrolled_children = if has_scroll {
                vec![DisplayCmd::Group {
                    matrix: Affine2D::translate(-scroll_x, -scroll_y),
                    children: child_cmds,
                }]
            } else {
                child_cmds
            };
            if let Some(ref cshape) = clip_shape {
                combined_cmds.push(DisplayCmd::Clip {
                    shape: cshape.clone(),
                    rule: FillRule::EvenOdd,
                    children: scrolled_children,
                });
            } else {
                combined_cmds.extend(scrolled_children);
            }
        }

        // Wrap in Layer if needed
        let layered_cmds = if needs_layer && !combined_cmds.is_empty() {
            vec![DisplayCmd::Layer {
                bounds: Some(rect),
                opacity,
                blend,
                mask: mask_shape,
                filters,
                children: combined_cmds,
            }]
        } else {
            combined_cmds
        };

        // Route into target z-layer (`background`, `normal`, or `foreground`)
        let (target_cmds, target_hits, target_query_hits) = match z_layer {
            "background" => (bg_cmds, bg_hits, bg_query_hits),
            "foreground" => (overlay_cmds, overlay_hits, overlay_query_hits),
            _ => (cmds, hits, query_hits),
        };

        // Wrap in Transform Group if needed
        if has_transform && !layered_cmds.is_empty() {
            target_cmds.push(DisplayCmd::Group {
                matrix: transform,
                children: layered_cmds,
            });
        } else {
            target_cmds.extend(layered_cmds);
        }

        // Build matching hierarchical HitNode!
        let mut hit_node = HitNode::new(inst_id.author_id.clone());
        hit_node.pointer_events = eff_pointer_events;
        if has_transform {
            hit_node.matrix = transform;
        }
        if let Some(ref cshape) = clip_shape {
            hit_node.clip = Some((cshape.clone(), FillRule::EvenOdd));
        }
        if let Some(hshape) = self_hit_shape {
            hit_node.hit_shape = Some((hshape, FillRule::EvenOdd));
        }
        if has_scroll && !child_hits.is_empty() {
            let mut scroll_group = HitNode::new("__scroll_offset");
            scroll_group.matrix = Affine2D::translate(-scroll_x, -scroll_y);
            scroll_group.pointer_events = false;
            scroll_group.children = child_hits;
            hit_node.children = vec![scroll_group];
        } else {
            hit_node.children = child_hits;
        }
        if hit_node.hit_shape.is_some() || !hit_node.children.is_empty() || hit_node.clip.is_some()
        {
            target_hits.push(hit_node);
        }

        // Build matching hierarchical Query HitNode (includes opaque panels & ViewportHole)!
        let mut qhit = HitNode::new(inst_id.author_id);
        qhit.pointer_events = eff_pointer_events;
        if has_transform {
            qhit.matrix = transform;
        }
        if let Some(cshape) = clip_shape {
            qhit.clip = Some((cshape, FillRule::EvenOdd));
        }
        if let Some(qshape) = self_query_shape {
            qhit.hit_shape = Some((qshape, FillRule::EvenOdd));
        }
        if has_scroll && !child_query_hits.is_empty() {
            let mut scroll_group = HitNode::new("__scroll_offset");
            scroll_group.matrix = Affine2D::translate(-scroll_x, -scroll_y);
            scroll_group.pointer_events = false;
            scroll_group.children = child_query_hits;
            qhit.children = vec![scroll_group];
        } else {
            qhit.children = child_query_hits;
        }
        if qhit.hit_shape.is_some() || !qhit.children.is_empty() || qhit.clip.is_some() {
            target_query_hits.push(qhit);
        }
    }

    fn resolve_drop_target_at(
        &self,
        x: f32,
        y: f32,
        payload_kind: &str,
        source_author_id: &str,
    ) -> (Option<String>, Option<Rect>, bool, bool) {
        let Some(hit) = self.hit_test_query(x, y) else {
            return (None, None, false, false);
        };
        let Some(inst) = self.instance_id_by_author(&hit.author_id) else {
            return (None, None, false, false);
        };
        let chain = self.ancestor_chain(&inst);
        for anc in chain {
            if anc.author_id == source_author_id {
                continue;
            }
            let props = self.resolved_props.get(&anc);
            let is_hole = matches!(
                props.and_then(|p| p.get("viewport_hole")),
                Some(TypedValue::Bool(true))
            );
            let explicit_drop = props
                .and_then(|p| p.get("drop_target"))
                .and_then(TypedValue::as_bool);
            let has_accept = props
                .and_then(|p| p.get("drop_accept"))
                .and_then(TypedValue::as_str)
                .is_some_and(|s| !s.is_empty());
            let is_drop = explicit_drop.unwrap_or(has_accept) || is_hole;
            if is_drop {
                let accept_spec = props
                    .and_then(|p| p.get("drop_accept"))
                    .and_then(TypedValue::as_str)
                    .unwrap_or("*");
                let accepted = drop_accepts_kind(accept_spec, payload_kind);
                let rect = self.layout.rects.get(&anc.author_id).copied();
                return (Some(anc.author_id), rect, is_hole, accepted);
            }
        }
        (None, None, false, false)
    }

    fn swap_in_borrowed_lists(
        &mut self,
        inst_id: &InstanceId,
        props: &mut IndexMap<String, TypedValue>,
    ) -> Vec<(String, String)> {
        let mut swapped = Vec::new();
        if let Some(entries) = self.borrowed_list_props.get(inst_id).cloned() {
            let inputs = self.reactive.inputs_mut();
            for (prop_k, bind_p) in entries {
                if let Some(val) = inputs.swap_remove(&bind_p) {
                    props.insert(prop_k.clone(), val);
                    swapped.push((prop_k, bind_p));
                }
            }
        }
        swapped
    }

    fn swap_out_borrowed_lists(
        &mut self,
        swapped: Vec<(String, String)>,
        props: &mut IndexMap<String, TypedValue>,
    ) {
        if swapped.is_empty() {
            return;
        }
        let inputs = self.reactive.inputs_mut();
        for (prop_k, bind_p) in swapped {
            if let Some(val) = props.swap_remove(&prop_k) {
                inputs.insert(bind_p, val);
            }
        }
    }

    fn interpolate_action(&self, act: &ActionRef) -> ActionRef {
        if act.args.is_empty() {
            return act.clone();
        }
        let bindings = if self.reactive.has_computed() {
            &self.last_bindings
        } else {
            self.reactive.inputs()
        };
        let args = act
            .args
            .iter()
            .map(|a| {
                let t = a.trim();
                if let Some(bp) = t.strip_prefix('@') {
                    if let Some(tv) = bindings.get(bp) {
                        return typed_value_to_arg_string(tv);
                    }
                }
                a.clone()
            })
            .collect();
        ActionRef {
            name: act.name.clone(),
            args,
        }
    }

    fn apply_container_layout_overrides(
        &mut self,
        viewport: Rect,
        measurer: &dyn TextMeasurer,
    ) -> Result<(), UiError> {
        self.hidden_override_nodes.clear();
        let root_clone = self.active_root.clone();
        self.apply_container_layout_overrides_rec(&root_clone, &mut Vec::new(), viewport, measurer)
    }

    fn apply_container_layout_overrides_rec(
        &mut self,
        node: &IrNode,
        path: &mut Vec<usize>,
        viewport: Rect,
        measurer: &dyn TextMeasurer,
    ) -> Result<(), UiError> {
        let inst_id = instance_id_for(&self.template.document_id, node, path);
        if self.hidden_override_nodes.contains(&inst_id.author_id) {
            return Ok(());
        }
        // Inject viewport & anchor rect into state BEFORE calling `layout_children_override`
        if let Some(props) = self.resolved_props.get(&inst_id).cloned() {
            let anchor_rect = props
                .get("anchor_id")
                .and_then(TypedValue::as_str)
                .filter(|s| !s.is_empty())
                .and_then(|aid| self.layout.rects.get(aid).copied());
            if let Some(st) = self.instances.state_mut(&inst_id) {
                st.insert("__viewport_w".into(), TypedValue::Float(viewport.w as f64));
                st.insert("__viewport_h".into(), TypedValue::Float(viewport.h as f64));
                if let Some(ar) = anchor_rect {
                    st.insert("__anchor_x".into(), TypedValue::Float(ar.x as f64));
                    st.insert("__anchor_y".into(), TypedValue::Float(ar.y as f64));
                    st.insert("__anchor_w".into(), TypedValue::Float(ar.w as f64));
                    st.insert("__anchor_h".into(), TypedValue::Float(ar.h as f64));
                }
            }
        }

        // Apply FloatingWindow absolute position/size (`__win_x/y/w/h` or `x`/`y` props) regardless of parent container (`N5`)
        if node.kind == "FloatingWindow" {
            let cur_r = self
                .layout
                .rects
                .get(&inst_id.author_id)
                .copied()
                .unwrap_or(Rect::new(0.0, 0.0, 320.0, 240.0));
            let st = self.instances.state(&inst_id);
            let props = self.resolved_props.get(&inst_id);
            let wx = st
                .and_then(|s| s.get("__win_x").and_then(TypedValue::as_f64))
                .or_else(|| props.and_then(|p| p.get("x").and_then(TypedValue::as_f64)))
                .map(|v| v as f32)
                .unwrap_or(cur_r.x);
            let wy = st
                .and_then(|s| s.get("__win_y").and_then(TypedValue::as_f64))
                .or_else(|| props.and_then(|p| p.get("y").and_then(TypedValue::as_f64)))
                .map(|v| v as f32)
                .unwrap_or(cur_r.y);
            let ww = st
                .and_then(|s| s.get("__win_w").and_then(TypedValue::as_f64))
                .map(|v| v as f32)
                .unwrap_or(cur_r.w);
            let wh = st
                .and_then(|s| s.get("__win_h").and_then(TypedValue::as_f64))
                .map(|v| v as f32)
                .unwrap_or(cur_r.h);
            self.layout
                .rects
                .insert(inst_id.author_id.clone(), Rect::new(wx, wy, ww, wh));
        }

        if !node.children.is_empty() {
            if let Some(provider) = self.widget_registry.get(&node.kind).cloned() {
                if let Some(&rect) = self.layout.rects.get(&inst_id.author_id) {
                    let empty = IndexMap::new();
                    let props = self.resolved_props.get(&inst_id).unwrap_or(&empty);
                    let state = self.instances.state(&inst_id).unwrap_or(&empty);
                    let mut child_ids = Vec::with_capacity(node.children.len());
                    for (ci, ch) in node.children.iter().enumerate() {
                        path.push(ci);
                        let cid = instance_id_for(&self.template.document_id, ch, path);
                        child_ids.push(cid.author_id);
                        path.pop();
                    }
                    if let Some(map) =
                        provider.layout_children_override(rect, props, state, &child_ids)
                    {
                        for (ci, ch) in node.children.iter().enumerate() {
                            path.push(ci);
                            let cid = instance_id_for(&self.template.document_id, ch, path);
                            if let Some(opt_sub) = map.get(&cid.author_id) {
                                match opt_sub {
                                    Some(sub_rect) => {
                                        let sub_ln = self.build_layout_node(ch, path, measurer);
                                        let sub_out = compute_layout(
                                            &sub_ln,
                                            *sub_rect,
                                            &self.layout_registry,
                                            measurer,
                                        )?;
                                        for (k, v) in sub_out.rects {
                                            self.layout.rects.insert(k, v);
                                        }
                                        // Ensure direct child fills its assigned slot if it was auto-sized
                                        self.layout.rects.insert(cid.author_id.clone(), *sub_rect);
                                    }
                                    None => {
                                        self.hidden_override_nodes.insert(cid.author_id.clone());
                                    }
                                }
                            }
                            path.pop();
                        }
                    }
                }
            }
        }

        for (ci, ch) in node.children.iter().enumerate() {
            path.push(ci);
            self.apply_container_layout_overrides_rec(ch, path, viewport, measurer)?;
            path.pop();
        }
        Ok(())
    }

    fn sync_post_layout_widget_metadata(&mut self, viewport: Rect) {
        let ids: Vec<InstanceId> = self.id_to_node_index.keys().cloned().collect();
        for inst_id in ids {
            let Some(path) = self.id_to_node_index.get(&inst_id).cloned() else {
                continue;
            };
            let Some(node) = node_at_path(&self.active_root, &path).cloned() else {
                continue;
            };
            let Some(&rect) = self.layout.rects.get(&inst_id.author_id) else {
                continue;
            };
            if matches!(node.kind.as_str(), "ScrollView" | "Scroll") {
                let mut max_r = rect.x;
                let mut max_b = rect.y;
                for (ci, ch) in node.children.iter().enumerate() {
                    let mut cpath = path.clone();
                    cpath.push(ci);
                    let cid = instance_id_for(&self.template.document_id, ch, &cpath);
                    if let Some(&cr) = self.layout.rects.get(&cid.author_id) {
                        max_r = max_r.max(cr.right());
                        max_b = max_b.max(cr.bottom());
                    }
                }
                let content_w = (max_r - rect.x).max(rect.w);
                let content_h = (max_b - rect.y).max(rect.h);
                let max_sx = (content_w - rect.w).max(0.0);
                let max_sy = (content_h - rect.h).max(0.0);
                let stick_bottom = matches!(
                    self.resolved_props
                        .get(&inst_id)
                        .and_then(|p| p.get("stick_to_bottom")),
                    Some(TypedValue::Bool(true))
                );
                if let Some(st) = self.instances.state_mut(&inst_id) {
                    let prev_max_sy = st
                        .get("__max_scroll_y")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0);
                    let cur_sx = st
                        .get("scroll_x")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0);
                    let mut cur_sy = st
                        .get("scroll_y")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0);
                    let was_pinned = st
                        .get("__pinned_bottom")
                        .and_then(TypedValue::as_bool)
                        .unwrap_or(true);
                    if stick_bottom && (was_pinned || (prev_max_sy - cur_sy).abs() <= 2.0) {
                        cur_sy = max_sy as f64;
                    }
                    let clamped_sx = cur_sx.clamp(0.0, max_sx as f64);
                    let clamped_sy = cur_sy.clamp(0.0, max_sy as f64);
                    st.insert("__content_w".into(), TypedValue::Float(content_w as f64));
                    st.insert("__content_h".into(), TypedValue::Float(content_h as f64));
                    st.insert("__max_scroll_x".into(), TypedValue::Float(max_sx as f64));
                    st.insert("__max_scroll_y".into(), TypedValue::Float(max_sy as f64));
                    st.insert("scroll_x".into(), TypedValue::Float(clamped_sx));
                    st.insert("scroll_y".into(), TypedValue::Float(clamped_sy));
                    st.insert(
                        "__pinned_bottom".into(),
                        TypedValue::Bool((max_sy as f64 - clamped_sy) <= 2.0),
                    );
                }
            } else if matches!(
                node.kind.as_str(),
                "Popup" | "ContextMenu" | "Menu" | "MenuBar"
            ) {
                if let Some(st) = self.instances.state_mut(&inst_id) {
                    st.insert("__viewport_w".into(), TypedValue::Float(viewport.w as f64));
                    st.insert("__viewport_h".into(), TypedValue::Float(viewport.h as f64));
                }
            }
        }
    }
}

fn drop_accepts_kind(accept_spec: &str, payload_kind: &str) -> bool {
    let trimmed = accept_spec.trim();
    if trimmed.is_empty() || trimmed == "*" {
        return true;
    }
    trimmed
        .split([',', '|'])
        .map(str::trim)
        .any(|tok| tok == "*" || tok.eq_ignore_ascii_case(payload_kind))
}

fn typed_value_to_arg_string(tv: &TypedValue) -> String {
    match tv {
        TypedValue::String(s)
        | TypedValue::Enum(s)
        | TypedValue::PathRef(s)
        | TypedValue::AssetRef(s) => s.clone(),
        TypedValue::Int(i) => i.to_string(),
        TypedValue::Float(f) => format!("{f}"),
        TypedValue::Bool(b) => b.to_string(),
        TypedValue::Color(c) => c.to_hex(),
        _ => String::new(),
    }
}

fn tree_has_repeat(node: &IrNode) -> bool {
    if node.repeat.is_some() {
        return true;
    }
    node.children.iter().any(tree_has_repeat)
}

fn collect_repeat_sources(node: &IrNode, out: &mut IndexSet<String>) {
    if let Some(ref rep) = node.repeat {
        match rep {
            RepeatSpec::ForEach { source, .. } => {
                out.insert(source.clone());
            }
            RepeatSpec::Count { count_expr, .. } => {
                if let Some(bp) = count_expr.trim().strip_prefix('@') {
                    out.insert(bp.to_string());
                }
            }
        }
    }
    for ch in &node.children {
        collect_repeat_sources(ch, out);
    }
}

fn expand_repeats(node: &IrNode, bindings: &IndexMap<String, TypedValue>) -> IrNode {
    let mut out = node.clone();
    out.children = Vec::new();
    for ch in &node.children {
        if let Some(ref rep) = ch.repeat {
            match rep {
                RepeatSpec::ForEach {
                    var,
                    source,
                    key_expr,
                } => {
                    if let Some(TypedValue::List(items)) = bindings.get(source) {
                        for (idx, item) in items.iter().enumerate() {
                            let item_key = key_expr
                                .as_deref()
                                .and_then(|ke| resolve_loop_var_value(ke, var, item, idx))
                                .map(|v| typed_value_to_arg_string(&v))
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| idx.to_string());
                            for (body_idx, body_child) in ch.children.iter().enumerate() {
                                let mut inst =
                                    subst_loop_node(body_child, var, item, idx, &item_key);
                                if inst.id.is_none() {
                                    inst.id = Some(format!(
                                        "{}_{}_{}",
                                        source.replace('.', "_"),
                                        item_key,
                                        body_idx
                                    ));
                                }
                                out.children.push(expand_repeats(&inst, bindings));
                            }
                        }
                    }
                }
                RepeatSpec::Count { var, count_expr } => {
                    let count = count_expr
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .or_else(|| {
                            bindings
                                .get(count_expr.trim().trim_start_matches('@'))
                                .and_then(TypedValue::as_f64)
                                .map(|v| v.max(0.0) as usize)
                        })
                        .unwrap_or(0)
                        .min(4096);
                    for idx in 0..count {
                        let item = TypedValue::Int(idx as i64);
                        let item_key = idx.to_string();
                        for (body_idx, body_child) in ch.children.iter().enumerate() {
                            let mut inst = subst_loop_node(body_child, var, &item, idx, &item_key);
                            if inst.id.is_none() {
                                inst.id = Some(format!("repeat_{var}_{idx}_{body_idx}"));
                            }
                            out.children.push(expand_repeats(&inst, bindings));
                        }
                    }
                }
            }
        } else {
            out.children.push(expand_repeats(ch, bindings));
        }
    }
    out
}

fn resolve_loop_var_value(
    expr_path: &str,
    var: &str,
    item: &TypedValue,
    idx: usize,
) -> Option<TypedValue> {
    let clean = expr_path.trim().trim_start_matches('@');
    if clean == var {
        return Some(item.clone());
    }
    if clean == format!("{var}_index") || clean == "index" {
        return Some(TypedValue::Int(idx as i64));
    }
    if let Some(rest) = clean.strip_prefix(var).and_then(|s| s.strip_prefix('.')) {
        let mut cur = item;
        for seg in rest.split('.') {
            match cur {
                TypedValue::Record(map) => {
                    cur = map.get(seg)?;
                }
                _ => return None,
            }
        }
        return Some(cur.clone());
    }
    None
}

fn subst_loop_prop_value(pv: &PropValue, var: &str, item: &TypedValue, idx: usize) -> PropValue {
    match pv {
        PropValue::Binding(p) | PropValue::WritableBinding(p) => {
            if let Some(val) = resolve_loop_var_value(p, var, item, idx) {
                PropValue::Literal(val)
            } else {
                pv.clone()
            }
        }
        PropValue::Literal(TypedValue::String(s)) => {
            if let Some(val) = s
                .strip_prefix('@')
                .and_then(|p| resolve_loop_var_value(p, var, item, idx))
            {
                PropValue::Literal(val)
            } else {
                pv.clone()
            }
        }
        _ => pv.clone(),
    }
}

fn subst_loop_node(
    node: &IrNode,
    var: &str,
    item: &TypedValue,
    idx: usize,
    item_key: &str,
) -> IrNode {
    let mut out = node.clone();
    if let Some(ref base_id) = out.id {
        out.id = Some(format!("{base_id}_{item_key}"));
    }
    if let Some(ref pos) = out.positional {
        out.positional = Some(subst_loop_prop_value(pos, var, item, idx));
    }
    let mut new_props = IndexMap::with_capacity(out.props.len());
    for (k, v) in &out.props {
        new_props.insert(k.clone(), subst_loop_prop_value(v, var, item, idx));
    }
    out.props = new_props;
    if let Some(ref mut act) = out.action {
        for arg in &mut act.args {
            if let Some(val) = resolve_loop_var_value(arg, var, item, idx) {
                *arg = typed_value_to_arg_string(&val);
            }
        }
    }
    out.children = out
        .children
        .iter()
        .map(|c| subst_loop_node(c, var, item, idx, item_key))
        .collect();
    out
}

fn emit_active_drag_overlay(drag: &ActiveDrag, out: &mut Vec<DisplayCmd>) {
    if let Some(tr) = drag.hovered_target_rect {
        let stroke_col = if drag.accepted {
            Color::rgba(72, 184, 255, 230)
        } else {
            Color::rgba(228, 76, 86, 220)
        };
        let fill_col = if drag.accepted {
            Color::rgba(72, 184, 255, 34)
        } else {
            Color::rgba(228, 76, 86, 28)
        };
        out.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(tr.x, tr.y, tr.w, tr.h, 4.0),
            fill: Some(PaintFill::Solid(fill_col)),
            stroke: Some(StrokeStyle {
                color: stroke_col,
                width: 2.0,
            }),
            shadow: None,
            antialias: true,
        });
    }
    let label = if drag.payload.label.is_empty() {
        drag.payload.data.as_str()
    } else {
        drag.payload.label.as_str()
    };
    let pill_w = (label.chars().count() as f32 * 7.2 + 28.0).clamp(72.0, 260.0);
    let pill_h = 26.0;
    let px = drag.current_pos[0] + 12.0;
    let py = drag.current_pos[1] + 12.0;
    let border_col = if drag.accepted {
        Color::rgba(88, 190, 255, 240)
    } else if drag.hovered_target.is_some() {
        Color::rgba(228, 76, 86, 240)
    } else {
        Color::rgba(140, 158, 184, 220)
    };
    out.push(DisplayCmd::DrawGeometry {
        shape: Shape::rounded_rect(px, py, pill_w, pill_h, 6.0),
        fill: Some(PaintFill::Solid(Color::rgba(22, 27, 36, 232))),
        stroke: Some(StrokeStyle {
            color: border_col,
            width: 1.5,
        }),
        shadow: Some(DropShadow {
            blur: 12.0,
            color: Color::rgba(0, 0, 0, 160),
            offset_x: 0.0,
            offset_y: 4.0,
        }),
        antialias: true,
    });
    out.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans".into(),
        text: label.to_string(),
        x: px + 10.0,
        y: py + pill_h * 0.5,
        size: 12.0,
        weight: 600,
        color: Color::rgb(236, 240, 248),
        align: TextAlign::Left,
        max_width: Some(pill_w - 18.0),
        glyphs: Vec::new(),
    });
}

/// Word- and CJK-aware line wrapping for auto-wrapping tooltips (`A1`, `G-100`).
fn wrap_tooltip_line(
    line: &str,
    max_w: f32,
    font_family: &str,
    size: f32,
    weight: u16,
    measurer: &dyn TextMeasurer,
) -> Vec<String> {
    if line.is_empty() {
        return vec![String::new()];
    }
    if measurer
        .measure_text_weighted(line, font_family, size, weight, None)
        .0
        <= max_w
    {
        return vec![line.to_string()];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut token = String::new();
    let flush_token = |tok: &mut String, cur: &mut String, out: &mut Vec<String>| {
        if tok.is_empty() {
            return;
        }
        let candidate = if cur.is_empty() {
            tok.clone()
        } else {
            format!("{cur}{tok}")
        };
        if measurer
            .measure_text_weighted(&candidate, font_family, size, weight, None)
            .0
            <= max_w
        {
            *cur = candidate;
        } else if !cur.is_empty()
            && measurer
                .measure_text_weighted(tok.trim_start(), font_family, size, weight, None)
                .0
                <= max_w
        {
            out.push(cur.trim_end().to_string());
            *cur = tok.trim_start().to_string();
        } else {
            // Token itself is wider than `max_w` (e.g. CJK run or long URL/identifier) -> wrap per char.
            for ch in tok.chars() {
                if cur.is_empty() && ch.is_whitespace() {
                    continue;
                }
                let mut next = cur.clone();
                next.push(ch);
                if !cur.is_empty()
                    && measurer
                        .measure_text_weighted(&next, font_family, size, weight, None)
                        .0
                        > max_w
                {
                    out.push(cur.trim_end().to_string());
                    cur.clear();
                    if !ch.is_whitespace() {
                        cur.push(ch);
                    }
                } else {
                    *cur = next;
                }
            }
        }
        tok.clear();
    };
    for ch in line.chars() {
        if ch.is_whitespace() || (!ch.is_ascii() && !token.is_empty() && token.is_ascii()) {
            flush_token(&mut token, &mut cur, &mut out);
        }
        token.push(ch);
    }
    flush_token(&mut token, &mut cur, &mut out);
    if !cur.is_empty() || out.is_empty() {
        out.push(cur.trim_end().to_string());
    }
    out
}

/// Build a standalone validated `DisplayList` containing only an auto-wrapped tooltip overlay,
/// suitable for rendering a clipped panel session's tooltip on an unclipped window pass (`A1`, `G-100`, `G-84`).
pub fn build_tooltip_display_list(
    text: &str,
    pointer_pos: [f32; 2],
    viewport: Rect,
    theme: &str,
    max_width: Option<f32>,
    color_profile: ColorProfile,
    measurer: &dyn TextMeasurer,
) -> DisplayList {
    let mut dl = DisplayList::new(viewport.w.max(1.0), viewport.h.max(1.0), color_profile);
    emit_tooltip_overlay(
        text,
        pointer_pos,
        viewport,
        theme,
        max_width,
        measurer,
        &mut dl.commands,
    );
    dl
}

/// Emit a viewport-clamped, auto-wrapped plain or rich multi-line Tooltip overlay (`C3`, `G-43`, `A1`, `G-100`).
fn emit_tooltip_overlay(
    text: &str,
    pointer_pos: [f32; 2],
    viewport: Rect,
    theme: &str,
    max_width_override: Option<f32>,
    measurer: &dyn TextMeasurer,
    out: &mut Vec<DisplayCmd>,
) {
    let raw_lines: Vec<&str> = text.lines().collect();
    if raw_lines.is_empty() {
        return;
    }
    let is_rich = raw_lines.len() > 1;
    let pad_x = 10.0f32;
    let pad_y = 7.0f32;
    let line_h = 16.0f32;
    let max_text_w = max_width_override
        .unwrap_or(360.0)
        .min((viewport.w - pad_x * 2.0 - 16.0).max(80.0))
        .max(80.0);

    // Wrap each paragraph to `max_text_w` while preserving title / shortcut styling (`A1`, `G-100`).
    let mut visual_lines: Vec<(String, bool, bool)> = Vec::new();
    let mut max_line_w = 0.0f32;
    for (idx, raw) in raw_lines.iter().enumerate() {
        let is_title = is_rich && idx == 0;
        let is_shortcut = raw.starts_with("Shortcut:") || raw.starts_with("Key:");
        let sz = if is_title { 12.0 } else { 11.5 };
        let weight = if is_title { 700 } else { 400 };
        let fam = if is_shortcut { "mono" } else { "sans" };
        for wline in wrap_tooltip_line(raw, max_text_w, fam, sz, weight, measurer) {
            let w = measurer
                .measure_text_weighted(&wline, fam, sz, weight, None)
                .0;
            max_line_w = max_line_w.max(w);
            visual_lines.push((wline, is_title, is_shortcut));
        }
    }
    if visual_lines.is_empty() {
        return;
    }
    let box_w =
        (max_line_w + pad_x * 2.0 + 4.0).clamp(64.0, (max_text_w + pad_x * 2.0 + 4.0).max(64.0));
    let box_h = (visual_lines.len() as f32 * line_h + pad_y * 2.0).max(26.0);
    let mut x = pointer_pos[0] + 14.0;
    let mut y = pointer_pos[1] + 18.0;
    if x + box_w > viewport.right() - 6.0 {
        x = (viewport.right() - box_w - 6.0).max(viewport.x + 6.0);
    }
    if y + box_h > viewport.bottom() - 6.0 {
        y = (pointer_pos[1] - box_h - 10.0).max(viewport.y + 6.0);
    }
    let light = matches!(theme, "Classic" | "Modern");
    let bg = if light {
        Color::rgba(250, 252, 255, 248)
    } else {
        Color::rgba(22, 27, 38, 248)
    };
    let border = if light {
        Color::rgb(176, 186, 202)
    } else {
        Color::rgb(72, 86, 114)
    };
    let fg_title = if light {
        Color::rgb(20, 24, 34)
    } else {
        Color::rgb(242, 246, 252)
    };
    let fg_body = if light {
        Color::rgb(68, 78, 96)
    } else {
        Color::rgb(186, 198, 220)
    };
    out.push(DisplayCmd::DrawGeometry {
        shape: Shape::Rect {
            x,
            y,
            w: box_w,
            h: box_h,
            radius: 5.0,
        },
        fill: Some(PaintFill::Solid(bg)),
        stroke: Some(StrokeStyle {
            color: border,
            width: 1.0,
        }),
        shadow: Some(DropShadow {
            blur: 10.0,
            color: Color::rgba(0, 0, 0, 140),
            offset_x: 0.0,
            offset_y: 3.0,
        }),
        antialias: true,
    });
    for (idx, (line, is_title, is_shortcut)) in visual_lines.iter().enumerate() {
        let ly = y + pad_y + idx as f32 * line_h + line_h * 0.5;
        let color = if *is_shortcut {
            Color::rgb(112, 186, 255)
        } else if *is_title || !is_rich {
            fg_title
        } else {
            fg_body
        };
        out.push(DisplayCmd::DrawGlyphRun {
            font_family: if *is_shortcut { "mono" } else { "sans" }.into(),
            text: line.clone(),
            x: x + pad_x,
            y: ly,
            size: if *is_title { 12.0 } else { 11.5 },
            weight: if *is_title { 700 } else { 400 },
            color,
            align: TextAlign::Left,
            max_width: Some((box_w - pad_x * 2.0 + 2.0).max(16.0)),
            glyphs: Vec::new(),
        });
    }
}

/// Truncate single-line text to `max_w` with a trailing `"…"` using real `TextMeasurer` widths (`N12`).
fn truncate_text_ellipsis(
    text: &str,
    max_w: f32,
    family: &str,
    size: f32,
    weight: u16,
    measurer: &dyn TextMeasurer,
) -> String {
    if text.is_empty()
        || measurer
            .measure_text_weighted(text, family, size, weight, None)
            .0
            <= max_w
    {
        return text.to_string();
    }
    let ell = "…";
    let ell_w = measurer
        .measure_text_weighted(ell, family, size, weight, None)
        .0;
    let budget = (max_w - ell_w).max(0.0);
    let mut end = 0usize;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        if measurer
            .measure_text_weighted(&text[..next], family, size, weight, None)
            .0
            > budget
        {
            break;
        }
        end = next;
    }
    format!("{}{}", &text[..end], ell)
}

/// Shared layout property application used by BOTH `UnifiedUiEngine` and `IncrementalScene` (`P1.8`).
pub fn apply_resolved_props_to_layout_style(
    props: &IndexMap<String, TypedValue>,
    style: &mut LayoutStyle,
    text: &mut Option<(String, String, f32)>,
) {
    if let Some(TypedValue::Enum(alg) | TypedValue::String(alg)) = props.get("layout") {
        style.algorithm = alg.clone();
    }
    if let Some(TypedValue::Enum(dir) | TypedValue::String(dir)) = props.get("direction") {
        style.rtl = dir == "rtl";
    }
    match props.get("width") {
        Some(TypedValue::Length(l)) => style.width = *l,
        Some(TypedValue::Float(f)) if f.is_finite() => style.width = Length::Px(*f as f32),
        Some(TypedValue::Int(i)) => style.width = Length::Px(*i as f32),
        _ => {}
    }
    match props.get("height") {
        Some(TypedValue::Length(l)) => style.height = *l,
        Some(TypedValue::Float(f)) if f.is_finite() => style.height = Length::Px(*f as f32),
        Some(TypedValue::Int(i)) => style.height = Length::Px(*i as f32),
        _ => {}
    }
    match props.get("min_width") {
        Some(TypedValue::Length(Length::Px(v))) => style.min_width = *v,
        Some(TypedValue::Float(f)) if f.is_finite() => style.min_width = *f as f32,
        Some(TypedValue::Int(i)) => style.min_width = *i as f32,
        _ => {}
    }
    match props.get("max_width") {
        Some(TypedValue::Length(Length::Px(v))) => style.max_width = *v,
        Some(TypedValue::Float(f)) if f.is_finite() => style.max_width = *f as f32,
        Some(TypedValue::Int(i)) => style.max_width = *i as f32,
        _ => {}
    }
    match props.get("min_height") {
        Some(TypedValue::Length(Length::Px(v))) => style.min_height = *v,
        Some(TypedValue::Float(f)) if f.is_finite() => style.min_height = *f as f32,
        Some(TypedValue::Int(i)) => style.min_height = *i as f32,
        _ => {}
    }
    match props.get("max_height") {
        Some(TypedValue::Length(Length::Px(v))) => style.max_height = *v,
        Some(TypedValue::Float(f)) if f.is_finite() => style.max_height = *f as f32,
        Some(TypedValue::Int(i)) => style.max_height = *i as f32,
        _ => {}
    }
    if let Some(v) = props.get("padding") {
        match v {
            TypedValue::Insets(ins) => style.padding = *ins,
            TypedValue::Length(Length::Px(px)) => style.padding = Insets::all(*px),
            TypedValue::Float(f) => style.padding = Insets::all(*f as f32),
            _ => {}
        }
    }
    if let Some(v) = props.get("margin") {
        match v {
            TypedValue::Insets(ins) => style.margin = *ins,
            TypedValue::Length(Length::Px(px)) => style.margin = Insets::all(*px),
            TypedValue::Float(f) => style.margin = Insets::all(*f as f32),
            _ => {}
        }
    }
    if let Some(v) = props.get("gap") {
        match v {
            TypedValue::Length(Length::Px(px)) => style.gap = *px,
            TypedValue::Float(f) => style.gap = *f as f32,
            _ => {}
        }
    }
    if let Some(TypedValue::Float(g)) = props.get("flex_grow") {
        style.flex_grow = *g as f32;
    }
    if let Some(TypedValue::Bool(vis)) = props.get("visible") {
        style.visible = *vis;
    }
    if let Some(TypedValue::Enum(a) | TypedValue::String(a)) = props.get("align") {
        style.align = match a.as_str() {
            "center" => AlignItems::Center,
            "end" => AlignItems::End,
            "stretch" => AlignItems::Stretch,
            _ => AlignItems::Start,
        };
    }
    if let Some(TypedValue::Enum(j) | TypedValue::String(j)) = props.get("justify") {
        style.justify = match j.as_str() {
            "center" => JustifyContent::Center,
            "end" => JustifyContent::End,
            "space_between" | "space-between" => JustifyContent::SpaceBetween,
            "space_around" | "space-around" => JustifyContent::SpaceAround,
            _ => JustifyContent::Start,
        };
    }
    if let Some(TypedValue::Enum(an) | TypedValue::String(an)) = props.get("anchor") {
        style.anchor = Some(Anchor::parse(an));
    }
    if let Some(v) = props.get("offset_x").or_else(|| props.get("x")) {
        if let Some(f) = v.as_f64() {
            style.offset_x = f as f32;
        }
    }
    if let Some(v) = props.get("offset_y").or_else(|| props.get("y")) {
        if let Some(f) = v.as_f64() {
            style.offset_y = f as f32;
        }
    }
    if let Some(TypedValue::GridTracks(tracks)) = props.get("cols") {
        style.grid_cols = tracks.clone();
    }
    if let Some(TypedValue::String(s)) = props.get("text") {
        let size = prop_f32(props, "font")
            .or_else(|| prop_f32(props, "font_size"))
            .unwrap_or(14.0);
        let fam = props
            .get("font_family")
            .and_then(|v| match v {
                TypedValue::String(f) if !f.is_empty() => Some(f.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "sans".into());
        *text = Some((s.clone(), fam, size));
    }
}

const LAYOUT_KEYS: &[&str] = &[
    "layout",
    "width",
    "height",
    "min_width",
    "max_width",
    "min_height",
    "max_height",
    "padding",
    "margin",
    "gap",
    "flex_grow",
    "visible",
    "align",
    "justify",
    "anchor",
    "offset_x",
    "offset_y",
    "x",
    "y",
    "cols",
    "text",
    "font",
    "font_size",
    "font_family",
    "tabs",
    "options",
];

fn layout_relevant_props_changed(
    prev: &IndexMap<InstanceId, IndexMap<String, TypedValue>>,
    next: &IndexMap<InstanceId, IndexMap<String, TypedValue>>,
) -> bool {
    for (id, nprops) in next {
        let Some(pprops) = prev.get(id) else {
            return true;
        };
        let fixed_box = nprops.contains_key("width")
            && nprops.contains_key("height")
            && !matches!(nprops.get("wrap"), Some(TypedValue::Bool(true)));
        for &k in LAYOUT_KEYS {
            if k == "text" && fixed_box {
                continue;
            }
            if pprops.get(k) != nprops.get(k) {
                return true;
            }
        }
    }
    false
}

fn is_node_disabled(node: &IrNode, resolved: Option<&IndexMap<String, TypedValue>>) -> bool {
    node.flags.iter().any(|f| f == "disabled")
        || matches!(
            resolved.and_then(|p| p.get("disabled")),
            Some(TypedValue::Bool(true))
        )
        || matches!(
            node.props.get("disabled"),
            Some(PropValue::Literal(TypedValue::Bool(true)))
        )
}

fn prop_f32(props: &IndexMap<String, TypedValue>, key: &str) -> Option<f32> {
    props.get(key).and_then(|v| match v {
        TypedValue::Length(Length::Px(px)) => Some(*px),
        TypedValue::Float(f) => Some(*f as f32),
        TypedValue::Int(i) => Some(*i as f32),
        _ => None,
    })
}

fn parse_hit_polygon(raw: &str, rect: Rect) -> Option<Shape> {
    let mut pts = Vec::new();
    for tok in raw.split_whitespace() {
        let (xs, ys) = tok.split_once(',')?;
        let x: f32 = xs.parse().ok()?;
        let y: f32 = ys.parse().ok()?;
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        pts.push([x, y]);
    }
    if pts.len() < 3 {
        return None;
    }
    let normalized = pts
        .iter()
        .all(|[x, y]| (0.0..=1.0).contains(x) && (0.0..=1.0).contains(y));
    let world_pts: Vec<[f32; 2]> = if normalized {
        pts.into_iter()
            .map(|[nx, ny]| [rect.x + nx * rect.w, rect.y + ny * rect.h])
            .collect()
    } else {
        pts.into_iter()
            .map(|[lx, ly]| [rect.x + lx, rect.y + ly])
            .collect()
    };
    Some(Shape::polygon(world_pts))
}

fn canonical_cursor_name(s: &str) -> &'static str {
    match s {
        "pointer" | "hand" => "pointer",
        "text" | "ibeam" => "text",
        "ew-resize" | "col-resize" => "ew-resize",
        "ns-resize" | "row-resize" => "ns-resize",
        "grab" => "grab",
        "grabbing" => "grabbing",
        "crosshair" => "crosshair",
        "not-allowed" => "not-allowed",
        "move" => "move",
        _ => "default",
    }
}

fn instance_id_for(doc_id: &str, node: &IrNode, path: &[usize]) -> InstanceId {
    let author_id = node.id.clone().unwrap_or_else(|| {
        if let Some(bind_path) = &node.bind {
            format!("bind:{bind_path}")
        } else if path.is_empty() {
            "root".to_string()
        } else {
            format!(
                "anon_{}",
                path.iter()
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join("_")
            )
        }
    });
    InstanceId::keyed(doc_id, Vec::new(), Vec::new(), author_id)
}

fn build_instance_spec(
    doc_id: &str,
    node: &IrNode,
    path: &mut Vec<usize>,
    id_map: &mut IndexMap<InstanceId, Vec<usize>>,
    focus_order: &mut Vec<InstanceId>,
    widget_registry: &WidgetPaintRegistry,
) -> InstanceSpec {
    let id = instance_id_for(doc_id, node, path);
    id_map.insert(id.clone(), path.clone());
    let focusable = node.flags.iter().any(|f| f == "focus")
        || widget_registry
            .get(&node.kind)
            .is_some_and(|p| p.is_focusable());
    if focusable {
        focus_order.push(id.clone());
    }
    let mut spec = InstanceSpec::new(id, &node.kind);
    spec.hidden = node.flags.iter().any(|f| f == "hidden")
        || matches!(
            node.props.get("visible"),
            Some(PropValue::Literal(TypedValue::Bool(false)))
        );
    for (i, c) in node.children.iter().enumerate() {
        path.push(i);
        spec.children.push(build_instance_spec(
            doc_id,
            c,
            path,
            id_map,
            focus_order,
            widget_registry,
        ));
        path.pop();
    }
    spec
}

fn node_at_path<'a>(root: &'a IrNode, path: &[usize]) -> Option<&'a IrNode> {
    let mut cur = root;
    for &idx in path {
        cur = cur.children.get(idx)?;
    }
    Some(cur)
}

fn eval_condition(
    cond: &str,
    bindings: &IndexMap<String, TypedValue>,
    node_state: &IndexMap<String, ExprVal>,
    budget: &mut ExecutionBudget,
) -> Result<bool, UiError> {
    let trimmed = cond.trim();
    if let Some(neg) = trimmed.strip_prefix('!') {
        return Ok(!eval_condition(neg, bindings, node_state, budget)?);
    }
    if let Some(bpath) = trimmed.strip_prefix('@') {
        return Ok(typed_truthy(bindings.get(bpath)));
    }
    if let Some(tv) = bindings.get(trimmed) {
        return Ok(typed_truthy(Some(tv)));
    }
    let ast = parse_expr(trimmed)?;
    let env = build_expr_env(bindings, node_state);
    let ev = eval_expr_budgeted(&ast, &env, &mut budget.remaining_expr_ops)?;
    Ok(match ev {
        ExprVal::Bool(b) => b,
        ExprVal::Num(n) => n != 0.0,
        ExprVal::Str(s) => !s.is_empty(),
        ExprVal::List(l) => !l.is_empty(),
        ExprVal::Map(m) => !m.is_empty(),
    })
}

fn typed_truthy(tv: Option<&TypedValue>) -> bool {
    match tv {
        Some(TypedValue::Bool(b)) => *b,
        Some(TypedValue::Int(i)) => *i != 0,
        Some(TypedValue::Float(f)) => *f != 0.0,
        Some(TypedValue::String(s)) => !s.is_empty(),
        Some(TypedValue::List(l)) => !l.is_empty(),
        _ => false,
    }
}

fn build_expr_env(
    bindings: &IndexMap<String, TypedValue>,
    node_state: &IndexMap<String, ExprVal>,
) -> ExprEnv {
    let mut env = ExprEnv::new();
    env.insert("s", ExprVal::Map(node_state.clone()));
    let mut bmap = IndexMap::new();
    for (k, v) in bindings {
        bmap.insert(
            k.clone(),
            match v {
                TypedValue::Bool(b) => ExprVal::Bool(*b),
                TypedValue::Int(i) => ExprVal::Num(*i as f64),
                TypedValue::Float(f) => ExprVal::Num(*f),
                TypedValue::String(s) => ExprVal::Str(s.clone()),
                _ => ExprVal::Str(String::new()),
            },
        );
    }
    env.insert("b", ExprVal::Map(bmap));
    env
}

fn eval_prop_value(
    pv: &PropValue,
    theme: &str,
    bindings: &IndexMap<String, TypedValue>,
    node_state: &IndexMap<String, ExprVal>,
    budget: &mut ExecutionBudget,
) -> Result<Option<TypedValue>, UiError> {
    match pv {
        PropValue::Literal(tv) => Ok(Some(tv.clone())),
        PropValue::Binding(p) | PropValue::WritableBinding(p) => Ok(bindings.get(p).cloned()),
        PropValue::ThemeToken(tok) => Ok(Some(resolve_theme_token(theme, tok))),
        PropValue::Expr(src) => {
            let ast = parse_expr(src)?;
            let env = build_expr_env(bindings, node_state);
            let ev = eval_expr_budgeted(&ast, &env, &mut budget.remaining_expr_ops)?;
            Ok(Some(expr_val_to_typed(&ev)))
        }
    }
}

fn default_text_color(theme: &str) -> Color {
    match theme {
        "Classic" => Color::rgb(28, 34, 44),
        "Arcane" => Color::rgb(242, 232, 210),
        _ => Color::rgb(228, 232, 240),
    }
}

/// Resolve standard `$theme` tokens across the 5 built-in theme palettes (`Studio`, `Classic`, `Modern`, `Arcane`, `Graphic`).
pub fn resolve_theme_token(theme: &str, tok: &str) -> TypedValue {
    match theme {
        "Classic" => match tok {
            "accent" | "accent.primary" => TypedValue::Color(Color::rgb(29, 108, 206)),
            "accentHover" => TypedValue::Color(Color::rgb(46, 128, 228)),
            "bg" | "bg.canvas" => TypedValue::Color(Color::rgb(242, 244, 248)),
            "bg.panel" | "surface" | "panel" => TypedValue::Color(Color::rgb(255, 255, 255)),
            "surface.alt" | "surface2" => TypedValue::Color(Color::rgb(232, 236, 242)),
            "border" => TypedValue::Color(Color::rgb(198, 206, 218)),
            "text" | "text.primary" => TypedValue::Color(Color::rgb(24, 30, 40)),
            "muted" | "text.muted" => TypedValue::Color(Color::rgb(96, 108, 126)),
            "danger" => TypedValue::Color(Color::rgb(208, 54, 60)),
            "success" => TypedValue::Color(Color::rgb(34, 152, 92)),
            "warning" => TypedValue::Color(Color::rgb(212, 138, 24)),
            _ => TypedValue::Color(Color::rgb(82, 114, 156)),
        },
        "Arcane" => match tok {
            "accent" | "accent.primary" => TypedValue::Color(Color::rgb(218, 168, 72)),
            "accentHover" => TypedValue::Color(Color::rgb(242, 196, 98)),
            "bg" | "bg.canvas" => TypedValue::Color(Color::rgb(14, 12, 22)),
            "bg.panel" | "surface" | "panel" => TypedValue::Color(Color::rgb(24, 21, 38)),
            "surface.alt" | "surface2" => TypedValue::Color(Color::rgb(36, 31, 56)),
            "border" => TypedValue::Color(Color::rgb(112, 88, 52)),
            "text" | "text.primary" => TypedValue::Color(Color::rgb(244, 235, 214)),
            "muted" | "text.muted" => TypedValue::Color(Color::rgb(164, 152, 184)),
            "danger" => TypedValue::Color(Color::rgb(214, 62, 74)),
            "success" => TypedValue::Color(Color::rgb(78, 196, 140)),
            "warning" => TypedValue::Color(Color::rgb(235, 168, 56)),
            _ => TypedValue::Color(Color::rgb(166, 124, 212)),
        },
        "Graphic" => match tok {
            "accent" | "accent.primary" => TypedValue::Color(Color::rgb(46, 196, 182)),
            "accentHover" => TypedValue::Color(Color::rgb(72, 220, 206)),
            "bg" | "bg.canvas" => TypedValue::Color(Color::rgb(15, 20, 26)),
            "bg.panel" | "surface" | "panel" => TypedValue::Color(Color::rgb(23, 30, 39)),
            "surface.alt" | "surface2" => TypedValue::Color(Color::rgb(32, 42, 54)),
            "border" => TypedValue::Color(Color::rgb(52, 68, 86)),
            "text" | "text.primary" => TypedValue::Color(Color::rgb(234, 242, 248)),
            "muted" | "text.muted" => TypedValue::Color(Color::rgb(140, 162, 182)),
            "danger" => TypedValue::Color(Color::rgb(238, 76, 86)),
            "success" => TypedValue::Color(Color::rgb(52, 211, 153)),
            "warning" => TypedValue::Color(Color::rgb(245, 180, 56)),
            _ => TypedValue::Color(Color::rgb(82, 174, 216)),
        },
        _ => match tok {
            "accent" | "accent.primary" => TypedValue::Color(Color::rgb(85, 145, 207)),
            "accentHover" => TypedValue::Color(Color::rgb(110, 170, 232)),
            "bg" | "bg.canvas" => TypedValue::Color(Color::rgb(20, 23, 29)),
            "bg.panel" | "surface" | "panel" => TypedValue::Color(Color::rgb(30, 34, 42)),
            "surface.alt" | "surface2" => TypedValue::Color(Color::rgb(38, 44, 55)),
            "border" => TypedValue::Color(Color::rgb(57, 64, 77)),
            "text" | "text.primary" => TypedValue::Color(Color::rgb(226, 230, 239)),
            "muted" | "text.muted" => TypedValue::Color(Color::rgb(154, 165, 184)),
            "danger" => TypedValue::Color(Color::rgb(224, 76, 84)),
            "success" => TypedValue::Color(Color::rgb(64, 196, 128)),
            "warning" => TypedValue::Color(Color::rgb(232, 166, 52)),
            _ => TypedValue::Color(Color::rgb(120, 140, 170)),
        },
    }
}

fn expr_val_to_typed(v: &ExprVal) -> TypedValue {
    match v {
        ExprVal::Bool(b) => TypedValue::Bool(*b),
        ExprVal::Num(n) => TypedValue::Float(*n),
        ExprVal::Str(s) => TypedValue::String(s.clone()),
        _ => TypedValue::Null,
    }
}

fn subst_behavior_cmd(
    cmd: &crate::ir::BehaviorCmd,
    fields: &IndexMap<String, String>,
) -> crate::ir::BehaviorCmd {
    match cmd {
        crate::ir::BehaviorCmd::Set { target, expr } => {
            let resolved_target = target
                .strip_prefix('$')
                .and_then(|k| fields.get(k))
                .cloned()
                .unwrap_or_else(|| target.clone());
            let mut resolved_expr = expr.clone();
            for (k, v) in fields {
                resolved_expr = resolved_expr.replace(&format!("b.{k}"), v);
            }
            crate::ir::BehaviorCmd::Set {
                target: resolved_target,
                expr: resolved_expr,
            }
        }
        other => other.clone(),
    }
}
