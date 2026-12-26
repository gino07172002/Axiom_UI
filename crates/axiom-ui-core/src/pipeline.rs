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
use crate::hit::{hit_test_slice_filtered, HitNode};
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

/// One z-ordered compositing layer emitted by a composite container widget (e.g. `Dock` with
/// floating windows stacked above main panes, `D1`, `G-82`).
#[derive(Debug, Clone)]
pub struct CompositeChildLayer {
    pub chrome_cmds: Vec<DisplayCmd>,
    pub chrome_hit_shape: Option<Shape>,
    pub child_ids: Vec<String>,
    /// When `true`, this layer (chrome and child subtrees) bypasses the parent container's
    /// `clip_shape` while preserving back-to-front z-order (e.g. `Dock` floating windows dragged
    /// beyond a `Dock clip=true` boundary).
    pub unclipped: bool,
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
    /// Button that ends it.
    button: PointerButton,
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

    /// Texture-dimension-aware paint hook for widgets (such as `Image`) that need real texel
    /// `(width, height)` metadata when fitting normalized UV textures. Defaults to
    /// [`Self::emit_display_cmds_ctx`] for full backwards compatibility.
    fn emit_display_cmds_with_textures(
        &self,
        ctx: &WidgetPaintCtx<'_>,
        _texture_sizes: &IndexMap<u32, (u32, u32)>,
        out: &mut Vec<DisplayCmd>,
    ) {
        self.emit_display_cmds_ctx(ctx, out);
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

    /// [`Self::ime_cursor_area_measured`] while `preedit` is composed at the caret, for widgets
    /// that scroll to keep the composition in view.
    fn ime_cursor_area_composing(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        measurer: &dyn TextMeasurer,
        _preedit: &str,
    ) -> Option<Rect> {
        self.ime_cursor_area_measured(rect, props, state, measurer)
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

    /// [`Self::on_pointer_event`] with the text the IME is composing in this widget (empty when it is
    /// not composing). Text fields paint it at the caret and need it to find the character under the
    /// pointer. This is what the pipeline calls; it defaults to `on_pointer_event`.
    fn on_pointer_event_with_preedit(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        _preedit: &str,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        self.on_pointer_event(ctx, kind, button, x, y)
    }

    /// Mouse wheel / trackpad scroll hook (`dx`, `dy` in logical pixels). Return `true` if consumed.
    fn on_wheel(&self, _ctx: &mut WidgetEventCtx<'_>, _dx: f32, _dy: f32) -> bool {
        false
    }

    /// Coordinate-aware mouse wheel / trackpad scroll hook receiving surface-space pointer
    /// coordinates `(x, y)` alongside `(dx, dy)` deltas. Defaults to [`Self::on_wheel`] for
    /// backwards compatibility without altering `WidgetEventCtx`.
    fn on_wheel_at(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        _x: f32,
        _y: f32,
        dx: f32,
        dy: f32,
    ) -> bool {
        self.on_wheel(ctx, dx, dy)
    }

    /// Keyboard input hook delivered to the focused widget (or bubbling ancestor). Return `true` if consumed.
    fn on_key(&self, _ctx: &mut WidgetEventCtx<'_>, _key: &UiKeyEvent) -> bool {
        false
    }

    /// Text / IME commit hook delivered to the focused widget. Return `true` if consumed.
    fn on_text_input(&self, _ctx: &mut WidgetEventCtx<'_>, _text: &str) -> bool {
        false
    }

    /// Another widget, or none, has the keyboard now. A widget that keeps what is typed to itself
    /// writes it here. When `ctx.disabled` is set nothing it writes or emits is used: the widget is
    /// disabled, or it was hidden and may stand for something else by now (`G-136`).
    fn on_focus_lost(&self, _ctx: &mut WidgetEventCtx<'_>) {}

    /// Start editing afresh: forget undo history, selection, caret and scroll offsets, keeping the
    /// text itself. Called through [`UnifiedUiEngine::reset_edit_state`] when the host lets the same
    /// field edit something else (`G-92`).
    fn reset_edit_state(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &mut IndexMap<String, TypedValue>,
    ) {
    }

    /// Whether dragging with the left button belongs to this widget (e.g. selecting text), so that a
    /// `draggable` ancestor must not start its drag and drop from here.
    fn owns_left_drag(&self) -> bool {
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

    /// Optional z-ordered child/chrome compositing groups for composite workspace containers
    /// (e.g. `Dock` floating windows above main panes). When returning `Some(layers)`, each layer's
    /// chrome and listed direct children are painted and hit-tested in back-to-front layer order.
    fn composite_child_layers_ctx(
        &self,
        _ctx: &WidgetPaintCtx<'_>,
        _child_ids: &[String],
    ) -> Option<Vec<CompositeChildLayer>> {
        None
    }

    /// Optional frame-sync hook allowing widgets to reconcile internal cached state against
    /// externally updated resolved properties (e.g. `Dock` adopting an external layout change
    /// or `TileGrid` invalidating its local keyboard cursor when bound selection changes).
    fn on_props_sync(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &mut IndexMap<String, TypedValue>,
    ) {
    }

    /// Whether this widget can currently open/accept overlay keyboard routing (e.g. `ContextMenu`
    /// returning `false` when it has no menu items). Receives a zero-clone property lookup so
    /// list bindings are inspected without copying. Defaults to `true`.
    fn can_open_overlay<'a>(
        &self,
        _prop_get: &(dyn Fn(&str) -> Option<&'a TypedValue> + 'a),
    ) -> bool {
        true
    }

    /// Whether an unhandled left `pointerup` click on this widget fires its authored `-> action`.
    /// Defaults to `true` (standard clickable widgets); widgets whose `-> action` is triggered
    /// exclusively by explicit internal gestures (such as `TileGrid` double-click/Enter
    /// activation) return `false` so clicks on empty space still bubble cleanly to ancestors.
    fn fires_default_click_action(&self) -> bool {
        true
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

impl FrameInputOutcome {
    /// This outcome with what `earlier` asked the host to do before it.
    fn after(mut self, mut earlier: Self) -> Self {
        earlier.emitted_actions.append(&mut self.emitted_actions);
        earlier.write_proposals.append(&mut self.write_proposals);
        earlier.gestures.append(&mut self.gestures);
        earlier
            .file_dialog_requests
            .append(&mut self.file_dialog_requests);
        earlier.drag_drop_events.append(&mut self.drag_drop_events);
        earlier.rejected_writes.append(&mut self.rejected_writes);
        Self {
            emitted_actions: earlier.emitted_actions,
            write_proposals: earlier.write_proposals,
            gestures: earlier.gestures,
            file_dialog_requests: earlier.file_dialog_requests,
            drag_drop_events: earlier.drag_drop_events,
            rejected_writes: earlier.rejected_writes,
            clipboard_write: self.clipboard_write.or(earlier.clipboard_write),
            ..self
        }
    }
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
    /// The lists of computed bindings the repeats were expanded from.
    last_computed_lists: IndexMap<String, TypedValue>,
    cancel_outcome: FrameInputOutcome,
    /// The layout of the last good frame, while the next one is resolved.
    good_layout: Option<LayoutOutput>,
    /// Widgets that lost the focus and have not heard of it yet ([`Self::tell_blurred`]).
    blurred: Vec<InstanceId>,
    borrowed_list_props: IndexMap<InstanceId, Vec<(String, String)>>,
    /// Revision snapshot `(bind_path, path_revision)` of borrowed list properties on non-fixed-box
    /// nodes so `check_borrowed_intrinsic_layout_changed` detects list edits without cloning lists.
    last_borrowed_list_revs: IndexMap<(InstanceId, String), (String, u64)>,
    /// Cached intrinsic `preferred_size_measured` results for non-fixed-box widgets with borrowed
    /// list properties so layout invalidates when and only when intrinsic size actually changes.
    last_borrowed_intrinsic_sizes: IndexMap<InstanceId, Option<(f32, f32)>>,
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
    drop_hit_tree: Vec<HitNode>,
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
    /// Direct children omitted by a container's `composite_child_layers_ctx` during the latest
    /// paint pass so focus traversal, `visible_rect`, and keyboard routing treat them as hidden.
    composite_hidden_nodes: IndexSet<String>,
    /// Nodes without room that hide what is in them: all of it with a layer (`true`), all that is
    /// clipped with a clip (`false`).
    without_room: IndexMap<String, bool>,
    /// Pairs `(parent_author_id, child_author_id)` emitted inside an unclipped composite layer
    /// during the latest paint pass so `visible_rect` skips the parent's clip while preserving
    /// clips from higher ancestors.
    unclipped_layer_children: IndexSet<(String, String)>,
    /// Pre-sync property backups recorded by `sync_bound_resolved_prop` so `resolve_frame_ref`
    /// always diffs against the true previous-frame snapshot for layout invalidation & transitions.
    synced_prop_backups: IndexMap<(InstanceId, String), Option<TypedValue>>,
    /// `true` once `resolve_all_props` has produced a full snapshot for the active template (reset
    /// on template reconciliation), distinguishing full snapshots from partial pre-frame entries
    /// inserted by `sync_bound_resolved_prop`.
    has_resolved_props_snapshot: bool,
    /// Per-overlay prior focus stack `(overlay_id, previous_focus)` so closing a child menu inside
    /// an open popup restores focus to the parent overlay (and `None` clears focus when nothing was
    /// focused before opening).
    overlay_restore_focus_stack: Vec<(InstanceId, Option<InstanceId>)>,
    /// Registered texture dimensions `(width, height)` in texels keyed by texture ID.
    texture_sizes: IndexMap<u32, (u32, u32)>,
    text_measurer: Arc<dyn TextMeasurer>,
    active_press_chains: IndexMap<(u64, u32, PointerButton), Vec<InstanceId>>,
    /// Button that took each `(surface_id, pointer_id)` capture: only its release ends it (`G-89`).
    capture_buttons: IndexMap<(u64, u32), PointerButton>,
    /// Button that ends `active_drag`.
    drag_button: PointerButton,
    id_to_node_index: IndexMap<InstanceId, Vec<usize>>,
    author_to_instance_id: IndexMap<String, InstanceId>,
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
            last_computed_lists: IndexMap::new(),
            cancel_outcome: FrameInputOutcome::default(),
            blurred: Vec::new(),
            good_layout: None,
            borrowed_list_props: IndexMap::new(),
            last_borrowed_list_revs: IndexMap::new(),
            last_borrowed_intrinsic_sizes: IndexMap::new(),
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
            drop_hit_tree: Vec::new(),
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
            composite_hidden_nodes: IndexSet::new(),
            without_room: IndexMap::new(),
            unclipped_layer_children: IndexSet::new(),
            synced_prop_backups: IndexMap::new(),
            has_resolved_props_snapshot: false,
            overlay_restore_focus_stack: Vec::new(),
            texture_sizes: IndexMap::new(),
            text_measurer: Arc::new(HeuristicTextMeasurer),
            active_press_chains: IndexMap::new(),
            capture_buttons: IndexMap::new(),
            drag_button: PointerButton::Left,
            id_to_node_index: IndexMap::new(),
            author_to_instance_id: IndexMap::new(),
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
    /// What the widgets that lose a capture do about it is for [`Self::take_cancel_outcome`].
    pub fn cancel_surface_interactions(&mut self, surface_id: u64) {
        let captured: Vec<u32> = self
            .instances
            .surface_capture
            .keys()
            .filter_map(|(sid, pid)| (*sid == surface_id).then_some(*pid))
            .collect();
        for pid in captured {
            let told = self.cancel_capture((surface_id, pid));
            self.keep_cancel_outcome(told);
        }
        self.active_press_chains
            .retain(|(sid, _, _), _| *sid != surface_id);
        let (chains, instances) = (&self.active_press_chains, &self.instances);
        let held = self.pressed.len();
        self.pressed.retain(|id| {
            chains.values().any(|chain| chain.first() == Some(id))
                || instances
                    .surface_capture
                    .iter()
                    .any(|((sid, _), owner)| *sid != surface_id && owner == id)
        });
        self.dirty_paint |= self.pressed.len() != held;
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
        let candidate = self.drag_candidate.take_if(|c| c.surface_id == surface_id);
        let drag = self.active_drag.take_if(|d| d.surface_id == surface_id);
        self.dirty_paint |= candidate.is_some() || drag.is_some();
    }

    fn keep_cancel_outcome(&mut self, told: FrameInputOutcome) {
        let earlier = std::mem::take(&mut self.cancel_outcome);
        self.cancel_outcome = told.after(earlier);
    }

    /// Every change of the focus goes through here, so that the widget that had it hears about it.
    fn move_focus(&mut self, to: Option<InstanceId>) -> Result<(), UiError> {
        let before = self.instances.focus.clone();
        self.instances.set_focus(to)?;
        if self.instances.focus != before {
            self.blurred.extend(before);
        }
        Ok(())
    }

    /// Tell the widgets that lost the focus. [`Writes::Drop`]: that was not in an event, so what they
    /// show may have changed since, and nothing they do about it is used.
    fn tell_blurred(&mut self, writes: Writes) {
        for id in std::mem::take(&mut self.blurred) {
            if self.instances.focus.as_ref() == Some(&id) {
                continue;
            }
            let mut told = FrameInputOutcome::default();
            self.call_widget(&id, writes, &mut told, |provider, ctx| {
                provider.on_focus_lost(ctx);
                true
            });
            self.keep_cancel_outcome(told);
        }
    }

    /// Let `call` tell the widget `id` something that no pointer brought. Whether it was handled.
    fn call_widget(
        &mut self,
        id: &InstanceId,
        then: Writes,
        outcome: &mut FrameInputOutcome,
        call: impl FnOnce(&dyn WidgetPaintProvider, &mut WidgetEventCtx<'_>) -> bool,
    ) -> bool {
        let node = self
            .id_to_node_index
            .get(id)
            .and_then(|path| node_at_path(&self.active_root, path))
            .cloned();
        let Some(node) = node else {
            return false;
        };
        let Some(provider) = self.widget_registry.get(&node.kind).cloned() else {
            return false;
        };
        let disabled = then == Writes::Drop || self.is_instance_disabled(id, &node);
        let viewport = self
            .last_viewport
            .unwrap_or(Rect::new(0.0, 0.0, 1280.0, 720.0));
        let rect = self
            .screen_rect_for_instance(id)
            .or_else(|| self.layout.rects.get(&id.author_id).copied())
            .unwrap_or_default();
        let parent_rect = self.parent_rect_for(id, viewport);
        let mut props = self
            .resolved_props
            .get_mut(id)
            .map(std::mem::take)
            .unwrap_or_default();
        let swapped_lists = self.swap_in_borrowed_lists(id, &mut props);
        let clipboard = self.clipboard_text.clone();
        let measurer = Arc::clone(&self.text_measurer);
        let mut state = self.instances.state(id).cloned().unwrap_or_default();
        let mut ctx = WidgetEventCtx {
            author_id: &id.author_id,
            kind: &node.kind,
            rect,
            parent_rect,
            props: &props,
            state: &mut state,
            hovered: self.hovered.contains(id),
            pressed: self.pressed.contains(id),
            focused: self.instances.focus.as_ref() == Some(id),
            disabled,
            press_matched: false,
            modifiers: self.current_modifiers,
            viewport,
            bind_path: node.bind.as_deref(),
            action: node.action.as_ref(),
            clipboard_text: &clipboard,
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
        let handled = call(provider.as_ref(), &mut ctx);
        if disabled {
            ctx.emitted_actions.clear();
            ctx.write_proposals.clear();
        }
        let (mut actions, mut writes) = (Vec::new(), Vec::new());
        self.apply_widget_event_side_effects(1, 0, id, ctx, &mut actions, &mut writes, outcome);
        self.swap_out_borrowed_lists(swapped_lists, &mut props);
        if let Some(slot) = self.resolved_props.get_mut(id) {
            *slot = props;
        }
        if let Some(live) = self.instances.nodes.get_mut(id) {
            live.state = state;
        }
        outcome.emitted_actions.extend(actions);
        for (path, value) in writes {
            if let Err(err) = self.reactive.request_write(&path, value) {
                outcome.rejected_writes.push((path, err.to_string()));
            }
        }
        if then == Writes::Commit {
            outcome.write_proposals = self.commit_and_sync_writes();
        }
        handled
    }

    /// What widgets did when [`Self::cancel_surface_interactions`] or [`Self::take_active_drag`]
    /// took the pointer away from them, or when the host moved the focus, for the host to apply like
    /// the outcome of a pointer event. When nobody asks, the outcome of the next event has it.
    pub fn take_cancel_outcome(&mut self) -> FrameInputOutcome {
        std::mem::take(&mut self.cancel_outcome)
    }

    /// Take the capture of `pointer` away. The widget that has it hears that its drag is over.
    fn cancel_capture(&mut self, pointer: (u64, u32)) -> FrameInputOutcome {
        if self.instances.capture_owner(pointer.0, pointer.1).is_none() {
            return FrameInputOutcome::default();
        }
        // What the other buttons do goes on.
        let presses = self.active_press_chains.clone();
        let candidate = self.drag_candidate.clone();
        let ([x, y], now_ms) = (self.last_pointer_pos, self.last_time_ms);
        let outcome = self.pointer_event_inner(
            pointer.0,
            pointer.1,
            "pointercancel",
            PointerButton::None,
            x,
            y,
            now_ms,
        );
        self.active_press_chains = presses;
        self.drag_candidate = candidate;
        self.instances
            .release_capture_on_surface(pointer.0, pointer.1);
        outcome.unwrap_or_default()
    }

    /// Let a text field start afresh because it now edits something else: its undo history, selection
    /// and scroll offsets are forgotten, its text stays until the bound value changes (`G-92`).
    /// Returns `false`, and forgets nothing, when there is no such widget or a computed binding has
    /// an error: nobody can say then what the field edits.
    pub fn reset_edit_state(&mut self, author_id: &str) -> bool {
        // The items of a repeat may be others than in the last frame.
        if self.sync_repeats().is_err() {
            return false;
        }
        let Some(id) = self.instance_id_by_author(author_id) else {
            return false;
        };
        let provider = self
            .id_to_node_index
            .get(&id)
            .and_then(|p| node_at_path(&self.active_root, p))
            .and_then(|n| self.widget_registry.get(&n.kind))
            .cloned();
        let props = self.current_props(&id);
        let (Some(provider), Some(props), Some(state)) =
            (provider, props, self.instances.state_mut(&id))
        else {
            return false;
        };
        provider.reset_edit_state(&props, state);
        self.keep_current_props(&id, props);
        if self.instances.focus.as_ref() == Some(&id) {
            self.ime_preedit.clear();
            self.ime_preedit_cursor = None;
        }
        self.dirty_paint = true;
        true
    }

    /// Events before the next frame go by `now` too. Left as the last frame had them: what a
    /// transition starts from, lists that are lent, and whether the widget is shown.
    fn keep_current_props(&mut self, id: &InstanceId, mut now: IndexMap<String, TypedValue>) {
        let node = self
            .id_to_node_index
            .get(id)
            .and_then(|p| node_at_path(&self.active_root, p));
        let lent = self.borrowed_list_props.get(id);
        let stays = |k: &str| {
            k == "visible"
                || node.is_some_and(|n| n.transitions.iter().any(|t| t.property == k))
                || lent.is_some_and(|l| l.iter().any(|(prop, _)| prop == k))
        };
        let Some(last) = self.resolved_props.get_mut(id) else {
            return;
        };
        now.retain(|k, _| !stays(k));
        last.retain(|k, _| stays(k));
        last.extend(now);
        // The next frame no longer sees what has changed.
        self.dirty_layout = true;
    }

    /// Properties of `id` by the bindings as they are now: the last frame may have seen older ones.
    /// `None` when they cannot be resolved.
    fn current_props(&mut self, id: &InstanceId) -> Option<IndexMap<String, TypedValue>> {
        let last = self.resolved_props.get(id).cloned().unwrap_or_default();
        let path = self.id_to_node_index.get(id).cloned();
        let node = path
            .as_ref()
            .and_then(|p| node_at_path(&self.active_root, p));
        let (node, mut path) = (node?, path?);
        let mut alone = node.clone();
        alone.children.clear();
        // Also while it is hidden.
        alone.condition = None;
        let bindings = self.reactive.evaluate_all().ok()?;
        // Without earlier values nothing starts a transition; the frame's own values come back after.
        let resolved = self.resolve_node_recursive(
            &alone,
            &mut path,
            &bindings,
            &IndexMap::new(),
            false,
            &mut ExecutionBudget::default(),
        );
        let now = self.resolved_props.insert(id.clone(), last);
        resolved.ok()?;
        now
    }

    /// Whether any button of this pointer is held on this session.
    fn is_pointer_held(&self, surface_id: u64, pointer_id: u32) -> bool {
        self.active_press_chains
            .keys()
            .any(|(sid, pid, _)| (*sid, *pid) == (surface_id, pointer_id))
    }

    /// Nothing is pressed any more, except what other pointers have captured or hold.
    fn clear_pressed(&mut self, pointer: (u64, u32)) {
        let (instances, held) = (&self.instances, self.pressed.len());
        let chains = &self.active_press_chains;
        self.pressed.retain(|id| {
            instances.is_captured_by_other(pointer, id)
                || chains.iter().any(|((sid, pid, _), chain)| {
                    (*sid, *pid) != pointer && chain.first() == Some(id)
                })
        });
        self.dirty_paint |= self.pressed.len() != held;
    }

    /// The button this pointer's capture goes by, or else the one it has held for the longest time
    /// (one that went down on nothing comes last).
    fn held_button(&self, pointer: (u64, u32)) -> Option<PointerButton> {
        let held = || {
            self.active_press_chains
                .iter()
                .filter(|((sid, pid, _), _)| (*sid, *pid) == pointer)
                .min_by_key(|(_, chain)| chain.is_empty())
                .map(|((_, _, button), _)| *button)
        };
        self.capture_buttons.get(&pointer).copied().or_else(held)
    }

    /// The first button of this pointer that went down on `id` and is still held, or else
    /// [`Self::held_button`].
    fn held_button_on(&self, pointer: (u64, u32), id: &InstanceId) -> Option<PointerButton> {
        self.active_press_chains
            .iter()
            .find(|((sid, pid, _), chain)| (*sid, *pid) == pointer && chain.contains(id))
            .map(|((_, _, button), _)| *button)
            .or_else(|| self.held_button(pointer))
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

    /// Register known texel dimensions `(width, height)` for a texture ID so `Image` widgets
    /// can compute accurate `fit="contain"` and `fit="cover"` aspect ratios even with normalized UVs.
    pub fn set_texture_size(&mut self, texture_id: u32, width: u32, height: u32) {
        if texture_id == 0 || width == 0 || height == 0 {
            return;
        }
        if self.texture_sizes.insert(texture_id, (width, height)) != Some((width, height)) {
            self.dirty_paint = true;
        }
    }

    /// Remove cached texel dimensions for a released texture ID.
    pub fn remove_texture_size(&mut self, texture_id: u32) {
        if self.texture_sizes.shift_remove(&texture_id).is_some() {
            self.dirty_paint = true;
        }
    }

    /// Inspect registered texture dimensions keyed by texture ID.
    pub fn texture_sizes(&self) -> &IndexMap<u32, (u32, u32)> {
        &self.texture_sizes
    }

    /// Programmatically open a `ContextMenu` or `Popup` node at `(x, y)` (`C7`, `N9`).
    pub fn open_context_menu(&mut self, author_id: &str, x: f32, y: f32) -> bool {
        let Some(id) = self.instance_id_by_author(author_id) else {
            return false;
        };
        if !self.is_node_visible_in_tree(&id) {
            return false;
        }
        if let Some(path) = self.id_to_node_index.get(&id) {
            if let Some(node) = node_at_path(&self.active_root, path) {
                if self.is_instance_disabled(&id, node) {
                    return false;
                }
                if !self.overlay_can_open(&id) {
                    return false;
                }
            }
        }
        let already_tracked = self
            .overlay_restore_focus_stack
            .iter()
            .any(|(oid, _)| oid == &id);
        let focus_inside_id =
            self.instances.focus.as_ref().is_some_and(|fid| {
                fid == &id || self.ancestor_chain(fid).iter().any(|anc| anc == &id)
            });
        if let Some(st) = self.instances.state_mut(&id) {
            st.insert("open".into(), TypedValue::Bool(true));
            st.insert("popup_x".into(), TypedValue::Float(x as f64));
            st.insert("popup_y".into(), TypedValue::Float(y as f64));
            st.shift_remove("hovered_path");
            st.shift_remove("menu_scrolls");
            // Preserve the original pre-overlay restore target when repositioning an already-open
            // popup/menu instead of replacing it with a child control inside the overlay.
            if !already_tracked && !focus_inside_id {
                self.overlay_restore_focus_stack
                    .push((id.clone(), self.instances.focus.clone()));
            }
            let _ = self.move_focus(Some(id));
            self.tell_blurred(Writes::Commit);
            self.dirty_paint = true;
            return true;
        }
        false
    }

    fn is_instance_disabled(&self, inst_id: &InstanceId, node: &IrNode) -> bool {
        node.flags.iter().any(|f| f == "disabled")
            || match self.resolve_prop_or_borrowed(inst_id, "disabled") {
                Some(TypedValue::Bool(b)) => *b,
                _ => matches!(
                    node.props.get("disabled"),
                    Some(PropValue::Literal(TypedValue::Bool(true)))
                ),
            }
    }

    fn is_node_visible_in_tree(&self, inst_id: &InstanceId) -> bool {
        let bindings_stale =
            !self.has_resolved_props_snapshot || self.reactive.revision() != self.last_reactive_rev;
        let fallback_bindings = self.reactive.has_computed().then_some(&self.last_bindings);
        // The room is that of the last frame: a container that opens now had none yet.
        if !bindings_stale && self.is_hidden_for_room(inst_id) {
            return false;
        }
        for anc in self.ancestor_chain(inst_id) {
            if self.instances.is_node_effectively_hidden(&anc)
                || self.hidden_override_nodes.contains(&anc.author_id)
                || self.composite_hidden_nodes.contains(&anc.author_id)
                || (anc != *inst_id && self.is_closed_popup_overlay(&anc))
            {
                return false;
            }
            let mut cond_suppressed_stale_visible = false;
            if bindings_stale {
                if let Some(node) = self
                    .id_to_node_index
                    .get(&anc)
                    .and_then(|p| node_at_path(&self.active_root, p))
                {
                    if node.flags.iter().any(|f| f == "hidden") {
                        return false;
                    }
                    if let Some(cond_str) = &node.condition {
                        let node_state = self
                            .instances
                            .state(&anc)
                            .map(typed_state_to_expr)
                            .unwrap_or_default();
                        let mut budget = ExecutionBudget::default();
                        let cond_res = eval_condition_with_fallback(
                            cond_str,
                            self.reactive.inputs(),
                            fallback_bindings,
                            &node_state,
                            &mut budget,
                        );
                        match cond_res {
                            Ok(false) => return false,
                            Ok(true) if !node.props.contains_key("visible") => {
                                cond_suppressed_stale_visible = true;
                            }
                            _ => {}
                        }
                    }
                }
            }
            if !cond_suppressed_stale_visible
                && matches!(
                    self.resolve_prop_or_borrowed(&anc, "visible"),
                    Some(TypedValue::Bool(false))
                )
            {
                return false;
            }
        }
        true
    }

    fn is_context_menu_open(&self, inst_id: &InstanceId) -> bool {
        let st = self.instances.state(inst_id);
        if let Some(TypedValue::Bool(b)) = st.and_then(|s| s.get("open")) {
            return *b;
        }
        if let Some(TypedValue::Bool(b)) = self.resolve_prop_or_borrowed(inst_id, "open") {
            return *b;
        }
        false
    }

    fn is_popup_open(&self, inst_id: &InstanceId) -> bool {
        let st = self.instances.state(inst_id);
        if let Some(TypedValue::Bool(b)) = st.and_then(|s| s.get("open")) {
            return *b;
        }
        if let Some(TypedValue::Bool(b)) = self.resolve_prop_or_borrowed(inst_id, "open") {
            return *b;
        }
        if let Some(TypedValue::Bool(b)) = self.resolve_prop_or_borrowed(inst_id, "value") {
            return *b;
        }
        true
    }

    fn is_overlay_open(&self, inst_id: &InstanceId) -> bool {
        let is_popup = self
            .id_to_node_index
            .get(inst_id)
            .and_then(|p| node_at_path(&self.active_root, p))
            .is_some_and(|n| n.kind == "Popup");
        if is_popup {
            self.is_popup_open(inst_id)
        } else {
            self.is_context_menu_open(inst_id)
        }
    }

    fn resolve_prop_or_borrowed<'a>(
        &'a self,
        inst_id: &InstanceId,
        prop_name: &str,
    ) -> Option<&'a TypedValue> {
        let lookup_binding = |bp: &str| -> Option<&'a TypedValue> {
            self.reactive
                .in_flight_writes()
                .get(bp)
                .or_else(|| self.reactive.inputs().get(bp))
                .or_else(|| self.last_bindings.get(bp))
        };
        let bindings_stale = !self.has_resolved_props_snapshot
            || self.reactive.revision() != self.last_reactive_rev
            || !self.reactive.in_flight_writes().is_empty();
        if bindings_stale {
            if let Some(node) = self
                .id_to_node_index
                .get(inst_id)
                .and_then(|p| node_at_path(&self.active_root, p))
            {
                if prop_name == "value" {
                    if let Some(bp) = &node.bind {
                        if let Some(v) = lookup_binding(bp) {
                            return Some(v);
                        }
                    }
                }
                let disabled = node.flags.iter().any(|f| f == "disabled")
                    || match node.props.get("disabled") {
                        Some(PropValue::Literal(TypedValue::Bool(b))) => *b,
                        Some(PropValue::Binding(bp) | PropValue::WritableBinding(bp)) => {
                            matches!(lookup_binding(bp), Some(TypedValue::Bool(true)))
                        }
                        _ => matches!(
                            self.resolved_props
                                .get(inst_id)
                                .and_then(|p| p.get("disabled")),
                            Some(TypedValue::Bool(true))
                        ),
                    };
                let is_hovered = self.hovered.contains(inst_id);
                let is_pressed = self.pressed.contains(inst_id);
                let is_focused = self.instances.focus.as_ref() == Some(inst_id);
                let is_selected = self
                    .instances
                    .state(inst_id)
                    .and_then(|s| s.get("selected"))
                    .and_then(TypedValue::as_bool)
                    .unwrap_or(false)
                    || match node.props.get("selected") {
                        Some(PropValue::Literal(TypedValue::Bool(b))) => *b,
                        Some(PropValue::Binding(bp) | PropValue::WritableBinding(bp)) => {
                            matches!(lookup_binding(bp), Some(TypedValue::Bool(true)))
                        }
                        _ => matches!(
                            self.resolved_props
                                .get(inst_id)
                                .and_then(|p| p.get("selected")),
                            Some(TypedValue::Bool(true))
                        ),
                    };
                let winning_state_pv = node
                    .states
                    .iter()
                    .filter(|sr| {
                        if disabled
                            && matches!(
                                sr.state,
                                InteractionState::Hover
                                    | InteractionState::Focus
                                    | InteractionState::Pressed
                            )
                        {
                            return false;
                        }
                        match sr.state {
                            InteractionState::Normal => true,
                            InteractionState::Selected => is_selected,
                            InteractionState::Hover => is_hovered,
                            InteractionState::Focus => is_focused,
                            InteractionState::Pressed => is_pressed,
                            InteractionState::Disabled => disabled,
                        }
                    })
                    .filter_map(|sr| sr.props.get(prop_name).map(|pv| (sr.state, pv)))
                    .max_by_key(|(st, _)| *st)
                    .map(|(_, pv)| pv);
                if let Some(pv) = winning_state_pv {
                    match pv {
                        PropValue::Literal(v) => return Some(v),
                        PropValue::Binding(bp) | PropValue::WritableBinding(bp) => {
                            if let Some(v) = lookup_binding(bp) {
                                return Some(v);
                            }
                        }
                        _ => {}
                    }
                } else {
                    if let Some(PropValue::Binding(bp) | PropValue::WritableBinding(bp)) =
                        node.props.get(prop_name)
                    {
                        if let Some(v) = lookup_binding(bp) {
                            return Some(v);
                        }
                    }
                    if let Some(PropValue::Binding(bp) | PropValue::WritableBinding(bp)) =
                        &node.positional
                    {
                        let pos_key = self
                            .catalog
                            .node_kind(&node.kind)
                            .and_then(|k| k.positional_prop.as_deref())
                            .unwrap_or("text");
                        let shadowed = node.props.contains_key(pos_key)
                            || self
                                .instance_overrides
                                .get(&inst_id.author_id)
                                .is_some_and(|m| m.contains_key(pos_key))
                            || (pos_key == "value" && node.bind.is_some());
                        if prop_name == pos_key && !shadowed {
                            if let Some(v) = lookup_binding(bp) {
                                return Some(v);
                            }
                        }
                    }
                }
            }
        }
        if let Some(v) = self
            .resolved_props
            .get(inst_id)
            .and_then(|p| p.get(prop_name))
        {
            return Some(v);
        }
        if let Some(bind_path) = self
            .borrowed_list_props
            .get(inst_id)
            .and_then(|list| list.iter().find(|(k, _)| k == prop_name))
            .map(|(_, bp)| bp.as_str())
        {
            if let Some(v) = lookup_binding(bind_path) {
                return Some(v);
            }
        }
        if self.has_resolved_props_snapshot && self.resolved_props.contains_key(inst_id) {
            return None;
        }
        // Pre-first-frame / previously-unmounted-if-branch fallback (including when
        // `sync_bound_resolved_prop` populated only a partial entry before `resolve_all_props`
        // has run): inspect authored props, positional prop, and two-way bind directly.
        let node = self
            .id_to_node_index
            .get(inst_id)
            .and_then(|p| node_at_path(&self.active_root, p))?;
        let lookup_pv = |pv: &'a PropValue| -> Option<&'a TypedValue> {
            match pv {
                PropValue::Literal(v) => Some(v),
                PropValue::Binding(bp) | PropValue::WritableBinding(bp) => lookup_binding(bp),
                _ => None,
            }
        };
        if let Some(pv) = node.props.get(prop_name) {
            if let Some(v) = lookup_pv(pv) {
                return Some(v);
            }
        }
        if let Some(pos) = &node.positional {
            let pos_key = self
                .catalog
                .node_kind(&node.kind)
                .and_then(|k| k.positional_prop.as_deref())
                .unwrap_or("text");
            if prop_name == pos_key {
                if let Some(v) = lookup_pv(pos) {
                    return Some(v);
                }
            }
        }
        if prop_name == "value" {
            if let Some(bp) = &node.bind {
                return lookup_binding(bp);
            }
        }
        None
    }

    fn overlay_can_open(&self, inst_id: &InstanceId) -> bool {
        let Some(node) = self
            .id_to_node_index
            .get(inst_id)
            .and_then(|p| node_at_path(&self.active_root, p))
        else {
            return false;
        };
        let Some(provider) = self.widget_registry.get(node.kind.as_str()) else {
            return true;
        };
        provider.can_open_overlay(&|k| self.resolve_prop_or_borrowed(inst_id, k))
    }

    fn active_open_context_menu(&self) -> Option<InstanceId> {
        let is_eligible = |inst_id: &InstanceId| -> bool {
            let Some(path) = self.id_to_node_index.get(inst_id) else {
                return false;
            };
            let Some(node) = node_at_path(&self.active_root, path) else {
                return false;
            };
            matches!(node.kind.as_str(), "ContextMenu" | "Menu")
                && self.is_context_menu_open(inst_id)
                && self.overlay_can_open(inst_id)
                && self.is_node_visible_in_tree(inst_id)
                && !self.is_instance_disabled(inst_id, node)
        };
        if let Some(focused) = self.instances.focus.as_ref() {
            if is_eligible(focused) {
                return Some(focused.clone());
            }
        }
        // If focus currently lives inside an open visible `Popup` (e.g. a newer Popup opened while
        // an older context menu is still open), only allow a context menu inside that Popup or
        // opened AFTER that Popup on `overlay_restore_focus_stack` to intercept keyboard input.
        let focused_popup = self
            .instances
            .focus
            .as_ref()
            .filter(|fid| self.is_node_visible_in_tree(fid))
            .and_then(|fid| {
                self.ancestor_chain(fid).into_iter().find(|anc| {
                    self.id_to_node_index
                        .get(anc)
                        .and_then(|p| node_at_path(&self.active_root, p))
                        .is_some_and(|n| n.kind == "Popup")
                        && self.is_popup_open(anc)
                        && self.is_node_visible_in_tree(anc)
                })
            });
        let menu_allowed_over_focus = |cand: &InstanceId| -> bool {
            let Some(ref pop_id) = focused_popup else {
                return true;
            };
            if self.ancestor_chain(cand).iter().any(|anc| anc == pop_id) {
                return true;
            }
            let pop_pos = self
                .overlay_restore_focus_stack
                .iter()
                .rposition(|(oid, _)| oid == pop_id);
            let cand_pos = self
                .overlay_restore_focus_stack
                .iter()
                .rposition(|(oid, _)| oid == cand);
            matches!((pop_pos, cand_pos), (Some(pp), Some(cp)) if cp > pp)
        };
        for (oid, _) in self.overlay_restore_focus_stack.iter().rev() {
            if is_eligible(oid) && menu_allowed_over_focus(oid) {
                return Some(oid.clone());
            }
        }
        for inst_id in self.id_to_node_index.keys().rev() {
            if is_eligible(inst_id) && menu_allowed_over_focus(inst_id) {
                return Some(inst_id.clone());
            }
        }
        None
    }

    fn remove_overlay_from_restore_stack(
        &mut self,
        closed_id: &InstanceId,
    ) -> Option<Option<InstanceId>> {
        let pos = self
            .overlay_restore_focus_stack
            .iter()
            .rposition(|(oid, _)| oid == closed_id)?;
        let (_, prev_opt) = self.overlay_restore_focus_stack.remove(pos);
        // Carry `prev_opt` forward into any remaining overlay whose restore target pointed into
        // `closed_id` so out-of-order overlay dismissal still restores the original pre-overlay focus.
        let mut relink_indices = Vec::new();
        for (idx, (_, saved_prev)) in self.overlay_restore_focus_stack.iter().enumerate() {
            if let Some(target) = saved_prev.as_ref() {
                if target == closed_id
                    || self
                        .ancestor_chain(target)
                        .iter()
                        .any(|anc| anc == closed_id)
                {
                    relink_indices.push(idx);
                }
            }
        }
        for idx in relink_indices {
            self.overlay_restore_focus_stack[idx].1 = prev_opt.clone();
        }
        Some(prev_opt)
    }

    fn restore_focus_for_closed_overlay(&mut self, closed_id: &InstanceId) {
        let Some(prev_opt) = self.remove_overlay_from_restore_stack(closed_id) else {
            return;
        };
        let cur_in_closed = self.instances.focus.as_ref().is_some_and(|fid| {
            fid == closed_id || self.ancestor_chain(fid).iter().any(|anc| anc == closed_id)
        });
        if cur_in_closed || self.instances.focus.is_none() {
            match prev_opt {
                Some(prev) if self.can_accept_focus(&prev) => {
                    let _ = self.move_focus(Some(prev));
                }
                _ => {
                    let _ = self.move_focus(None);
                }
            }
            self.dirty_paint = true;
        }
    }

    fn reconcile_hidden_overlay_focus(&mut self) {
        if self.overlay_restore_focus_stack.is_empty() {
            return;
        }
        let inactive_ids: Vec<InstanceId> = self
            .overlay_restore_focus_stack
            .iter()
            .rev()
            .filter_map(|(oid, _)| {
                let still_active = self.instances.nodes.contains_key(oid)
                    && self.is_node_visible_in_tree(oid)
                    && self.is_overlay_open(oid)
                    && self.overlay_can_open(oid);
                (!still_active).then(|| oid.clone())
            })
            .collect();
        for oid in inactive_ids {
            self.restore_focus_for_closed_overlay(&oid);
        }
    }

    fn restore_focus_after_overlay_close(&mut self, dismissed_ids: &[InstanceId]) {
        if dismissed_ids.is_empty() {
            return;
        }
        let saved = std::mem::take(&mut self.overlay_restore_focus_stack);
        let is_inside_dismissed = |cand: &InstanceId| -> bool {
            self.ancestor_chain(cand)
                .iter()
                .any(|anc| dismissed_ids.contains(anc))
        };
        let cur_is_dismissed = self.instances.focus.as_ref().is_some_and(|fid| {
            is_inside_dismissed(fid)
                || self
                    .id_to_node_index
                    .get(fid)
                    .and_then(|p| node_at_path(&self.active_root, p))
                    .is_some_and(|n| matches!(n.kind.as_str(), "ContextMenu" | "Menu" | "Popup"))
        });
        if cur_is_dismissed || self.instances.focus.is_none() {
            let valid_prev = saved.into_iter().rev().find_map(|(_, prev_opt)| {
                prev_opt.filter(|prev| self.can_accept_focus(prev) && !is_inside_dismissed(prev))
            });
            let _ = self.move_focus(valid_prev);
        }
    }

    fn menu_open_bind_path(node: &IrNode) -> Option<String> {
        if let Some(PropValue::WritableBinding(bp)) = node.props.get("open") {
            return Some(bp.clone());
        }
        // Only `Popup`'s `<->` binding controls open/close state; `ContextMenu` and `Menu` bind
        // `<->` to the chosen item label, so dismissing them without picking an item must never
        // overwrite that selection binding with `Bool(false)`.
        if node.kind == "Popup" {
            if let Some(bp) = &node.bind {
                return Some(bp.clone());
            }
        }
        None
    }

    fn close_single_context_menu(&mut self, menu_id: &InstanceId) {
        if let Some(st) = self.instances.state_mut(menu_id) {
            st.insert("open".into(), TypedValue::Bool(false));
            st.shift_remove("hovered_path");
        }
        if let Some(bp) = self
            .id_to_node_index
            .get(menu_id)
            .and_then(|p| node_at_path(&self.active_root, p))
            .and_then(Self::menu_open_bind_path)
        {
            let _ = self.reactive.request_write(&bp, TypedValue::Bool(false));
        }
        self.restore_focus_for_closed_overlay(menu_id);
        self.dirty_paint = true;
    }

    fn dismiss_focused_menu_without_restoring_focus(&mut self, menu_id: &InstanceId) {
        if let Some(st) = self.instances.state_mut(menu_id) {
            st.insert("open".into(), TypedValue::Bool(false));
            st.shift_remove("hovered_path");
        }
        if let Some(bp) = self
            .id_to_node_index
            .get(menu_id)
            .and_then(|p| node_at_path(&self.active_root, p))
            .and_then(Self::menu_open_bind_path)
        {
            let _ = self.reactive.request_write(&bp, TypedValue::Bool(false));
        }
        self.remove_overlay_from_restore_stack(menu_id);
        self.dirty_paint = true;
    }

    fn close_open_context_menus_without_restoring_focus(&mut self) -> bool {
        // Snapshot open context menus before mutating any of them so closing one cannot alter
        // visibility of a nested menu mid-pass.
        let to_close: Vec<(InstanceId, Option<String>)> = self
            .id_to_node_index
            .keys()
            .filter_map(|inst_id| {
                let path = self.id_to_node_index.get(inst_id)?;
                let node = node_at_path(&self.active_root, path)?;
                if !matches!(node.kind.as_str(), "ContextMenu" | "Menu") {
                    return None;
                }
                if !self.is_context_menu_open(inst_id) {
                    return None;
                }
                Some((inst_id.clone(), Self::menu_open_bind_path(node)))
            })
            .collect();
        if to_close.is_empty() {
            return false;
        }
        for (inst_id, bind_path) in to_close {
            if let Some(st) = self.instances.state_mut(&inst_id) {
                st.insert("open".into(), TypedValue::Bool(false));
                st.shift_remove("hovered_path");
            }
            if let Some(bp) = bind_path {
                let _ = self.reactive.request_write(&bp, TypedValue::Bool(false));
            }
            self.remove_overlay_from_restore_stack(&inst_id);
        }
        self.dirty_paint = true;
        true
    }

    /// Whether `node` is a popup, menu, dropdown or menu bar that has something open over the rest.
    fn has_open_overlay(&self, id: &InstanceId, node: &IrNode) -> bool {
        match node.kind.as_str() {
            "Popup" => self.overlay_can_open(id) && self.is_popup_open(id),
            "ContextMenu" | "Menu" | "ComboBox" | "ColorPicker" => {
                self.overlay_can_open(id) && self.is_context_menu_open(id)
            }
            // The title stays marked after its menu was closed.
            "MenuBar" => self.instances.state(id).is_some_and(|state| {
                state.contains_key("open_menu")
                    && state.get("menu_open") != Some(&TypedValue::Bool(false))
            }),
            _ => false,
        }
    }

    /// Author IDs of the visible popups, menus, dropdowns and menu bars that are open, in document
    /// order (`G-134`).
    pub fn open_overlays(&self) -> Vec<String> {
        let open = |(id, path): (&InstanceId, &Vec<usize>)| {
            let node = node_at_path(&self.active_root, path)?;
            (self.has_open_overlay(id, node) && self.is_node_visible_in_tree(id))
                .then(|| id.author_id.clone())
        };
        self.id_to_node_index.iter().filter_map(open).collect()
    }

    /// Close all currently open popups, context menus, combobox dropdowns, and menu bar dropdowns (`C7`, `N9`).
    ///
    /// Explicit host dismissal also clears stale `open=true` state on currently hidden overlays
    /// (such as a `ComboBox` whose `visible` binding turned `false` while open) so showing them
    /// later does not resurrect the dismissed dropdown.
    pub fn close_overlays(&mut self) -> bool {
        self.close_overlays_inner(true)
    }

    fn close_overlays_inner(&mut self, include_hidden: bool) -> bool {
        enum PendingOverlayClose {
            Standard {
                inst_id: InstanceId,
                track_dismissal: bool,
                bind_path: Option<String>,
            },
            MenuBar {
                inst_id: InstanceId,
            },
        }
        // Phase 1: Snapshot all open overlays under pre-dismissal visibility so closing an outer
        // `Popup` cannot hide a nested open overlay before it is inspected.
        let mut pending: Vec<PendingOverlayClose> = Vec::new();
        for (inst_id, path) in &self.id_to_node_index {
            let Some(node) = node_at_path(&self.active_root, path) else {
                continue;
            };
            let kind = node.kind.as_str();
            let is_visible = self.is_node_visible_in_tree(inst_id);
            if matches!(
                kind,
                "ContextMenu" | "Menu" | "Popup" | "ComboBox" | "ColorPicker"
            ) {
                let explicit_state_open = matches!(
                    self.instances.state(inst_id).and_then(|s| s.get("open")),
                    Some(TypedValue::Bool(true))
                );
                let is_open_now = if is_visible {
                    self.has_open_overlay(inst_id, node)
                } else if include_hidden {
                    explicit_state_open
                        || (Self::menu_open_bind_path(node).is_some()
                            && if kind == "Popup" {
                                self.is_popup_open(inst_id)
                            } else {
                                self.is_context_menu_open(inst_id)
                            })
                } else {
                    false
                };
                if is_open_now {
                    pending.push(PendingOverlayClose::Standard {
                        inst_id: inst_id.clone(),
                        track_dismissal: matches!(kind, "Popup" | "ContextMenu" | "Menu"),
                        bind_path: if matches!(kind, "Popup" | "ContextMenu" | "Menu") {
                            Self::menu_open_bind_path(node)
                        } else {
                            None
                        },
                    });
                }
            } else if kind == "MenuBar"
                && (is_visible || include_hidden)
                && self.has_open_overlay(inst_id, node)
            {
                pending.push(PendingOverlayClose::MenuBar {
                    inst_id: inst_id.clone(),
                });
            }
        }
        if pending.is_empty() {
            return false;
        }
        // Phase 2: Mutate every snapshotted overlay and emit its close writes.
        let mut dismissed_ids: Vec<InstanceId> = Vec::new();
        for item in pending {
            match item {
                PendingOverlayClose::Standard {
                    inst_id,
                    track_dismissal,
                    bind_path,
                } => {
                    if let Some(st) = self.instances.state_mut(&inst_id) {
                        st.insert("open".into(), TypedValue::Bool(false));
                        st.shift_remove("hovered_path");
                    }
                    if let Some(bp) = bind_path {
                        let _ = self.reactive.request_write(&bp, TypedValue::Bool(false));
                    }
                    if track_dismissal {
                        dismissed_ids.push(inst_id);
                    }
                }
                PendingOverlayClose::MenuBar { inst_id } => {
                    if let Some(st) = self.instances.state_mut(&inst_id) {
                        st.shift_remove("open_menu");
                        st.insert("menu_open".into(), TypedValue::Bool(false));
                        st.shift_remove("hovered_path");
                    }
                }
            }
        }
        self.restore_focus_after_overlay_close(&dismissed_ids);
        self.dirty_paint = true;
        true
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
    ///
    /// Releases the source session's corresponding pointer press chain, pressed state, capture,
    /// and gesture tracker without emitting a duplicate drop event.
    /// What the widget that had the capture does about it is for [`Self::take_cancel_outcome`].
    pub fn take_active_drag(&mut self) -> Option<ActiveDrag> {
        let drag = self.active_drag.take()?;
        // What another button of this pointer holds is not part of the drag.
        let pointer = (drag.surface_id, drag.pointer_id);
        let dragged_by = self.drag_button;
        self.drag_candidate
            .take_if(|c| (c.surface_id, c.pointer_id) == pointer && c.button == dragged_by);
        let captured_by_it = self
            .capture_buttons
            .get(&pointer)
            .is_none_or(|b| *b == dragged_by);
        let mut released_ids: Vec<InstanceId> = Vec::new();
        self.active_press_chains
            .retain(|(sid, pid, button), chain| {
                if (*sid, *pid) == pointer && *button == dragged_by {
                    released_ids.extend(chain.iter().cloned());
                    false
                } else {
                    true
                }
            });
        for id in released_ids {
            let still_pressed = self
                .active_press_chains
                .values()
                .any(|ch| ch.first() == Some(&id));
            if !still_pressed {
                self.pressed.shift_remove(&id);
            }
        }
        if let Some(src_id) = self.instance_id_by_author(&drag.source_author_id) {
            let still_pressed = self
                .active_press_chains
                .values()
                .any(|ch| ch.first() == Some(&src_id));
            if !still_pressed {
                self.pressed.shift_remove(&src_id);
            }
        }
        if captured_by_it {
            let told = self.cancel_capture(pointer);
            self.keep_cancel_outcome(told);
        }
        self.gestures.cancel_pointer(drag.pointer_id);
        self.dirty_paint = true;
        Some(drag)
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
            .and_then(|p| {
                self.screen_rect_for_instance(p)
                    .or_else(|| self.layout.rects.get(&p.author_id).copied())
            })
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
        if !self.instances.nodes.contains_key(&id) {
            return None;
        }
        Some(self.effective_scroll_for_instance(&id))
    }

    fn effective_scroll_for_instance(&self, inst_id: &InstanceId) -> (f32, f32) {
        let st = self.instances.state(inst_id);
        let props = self.resolved_props.get(inst_id);
        let sx = st
            .and_then(|s| s.get("scroll_x").and_then(TypedValue::as_f64))
            .or_else(|| props.and_then(|p| p.get("scroll_x").and_then(TypedValue::as_f64)))
            .unwrap_or(0.0) as f32;
        let sy = st
            .and_then(|s| s.get("scroll_y").and_then(TypedValue::as_f64))
            .or_else(|| props.and_then(|p| p.get("scroll_y").and_then(TypedValue::as_f64)))
            .unwrap_or(0.0) as f32;
        (sx, sy)
    }

    fn is_global_z_layer(&self, inst_id: &InstanceId) -> bool {
        matches!(
            self.resolved_props
                .get(inst_id)
                .and_then(|p| p.get("z_layer")),
            Some(TypedValue::Enum(s) | TypedValue::String(s))
                if s == "foreground" || s == "background"
        )
    }

    fn screen_rect_for_instance(&self, inst_id: &InstanceId) -> Option<Rect> {
        let mut r = *self.layout.rects.get(&inst_id.author_id)?;
        if self.is_global_z_layer(inst_id) {
            return Some(r);
        }
        let mut child_id = inst_id;
        let mut cur = self
            .instances
            .nodes
            .get(inst_id)
            .and_then(|n| n.parent.as_ref());
        while let Some(anc) = cur {
            let bypassed_scroll = !self.unclipped_layer_children.is_empty()
                && self
                    .unclipped_layer_children
                    .contains(&(anc.author_id.clone(), child_id.author_id.clone()));
            if !bypassed_scroll {
                let (sx, sy) = self.effective_scroll_for_instance(anc);
                if sx.abs() > 1e-4 || sy.abs() > 1e-4 {
                    r.x -= sx;
                    r.y -= sy;
                }
            }
            if self.is_global_z_layer(anc) {
                break;
            }
            child_id = anc;
            cur = self
                .instances
                .nodes
                .get(anc)
                .and_then(|n| n.parent.as_ref());
        }
        Some(r)
    }

    /// Return the live screen-space rectangle of `author_id` accounting for all ancestor
    /// `ScrollView` scroll offsets and global `z_layer` escapes (`F3`, `G-76`).
    pub fn screen_rect(&self, author_id: &str) -> Option<Rect> {
        let inst_id = self.instance_id_by_author(author_id)?;
        self.screen_rect_for_instance(&inst_id)
    }

    /// Return the visible (clipped) screen-space rectangle of `author_id`, intersecting its
    /// scrolled rect with all clipping/scrollable ancestors (`None` if hidden, inside an inactive
    /// Dock tab, or fully clipped out, `F3`, `G-76`).
    pub fn visible_rect(&self, author_id: &str) -> Option<Rect> {
        let inst_id = self.instance_id_by_author(author_id)?;
        if !self.is_node_visible_in_tree(&inst_id) {
            return None;
        }
        let chain = self.ancestor_chain(&inst_id);
        let mut vis = self.screen_rect(author_id)?;
        if self.is_global_z_layer(&inst_id) {
            return Some(vis);
        }
        for idx in 1..chain.len() {
            let anc = &chain[idx];
            let child_under_anc = &chain[idx - 1];
            // Stop walking ancestor clips once we cross a global z-layer boundary (`foreground` /
            // `background`), matching `emit_node_paint_and_hit` and `screen_rect_for_instance`.
            if self.is_global_z_layer(child_under_anc) {
                break;
            }
            // Children emitted inside an unclipped composite layer (e.g. floating Dock panes)
            // bypass `anc`'s own clip while still intersecting clips from higher ancestors.
            if self
                .unclipped_layer_children
                .contains(&(anc.author_id.clone(), child_under_anc.author_id.clone()))
            {
                continue;
            }
            let clips = self
                .id_to_node_index
                .get(anc)
                .and_then(|p| node_at_path(&self.active_root, p))
                .is_some_and(|n| {
                    matches!(n.kind.as_str(), "ScrollView" | "Scroll")
                        || self.resolved_props.get(anc).is_some_and(|pr| {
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

    /// Immediately propagate one committed `<->` write (or external `set_state`) into
    /// `resolved_props`, skipping properties currently on the zero-clone `borrowed_list_props`
    /// fast path while preserving the true previous-frame snapshot in `synced_prop_backups` so
    /// `resolve_frame_ref` detects layout and transition changes accurately (`I2`, `G-86`).
    pub fn sync_bound_resolved_prop(&mut self, path: &str, value: &TypedValue) {
        self.sync_bound_resolved_prop_inner(path, value);
    }

    fn sync_bound_resolved_prop_inner(&mut self, path: &str, value: &TypedValue) {
        struct PendingPropSync {
            inst_id: InstanceId,
            kind: String,
            synth_props: Option<IndexMap<String, TypedValue>>,
        }
        let is_list = matches!(value, TypedValue::List(_));
        let allow_borrow_lists = !self.reactive.has_computed();
        let mut to_sync: Vec<PendingPropSync> = Vec::new();
        for (inst_id, node_path) in &self.id_to_node_index {
            let Some(ir_node) = node_at_path(&self.active_root, node_path) else {
                continue;
            };
            let has_full_snapshot =
                !self.has_resolved_props_snapshot || self.resolved_props.contains_key(inst_id);
            let mut synth_props: Option<IndexMap<String, TypedValue>> = None;
            let mut updated_node = false;

            let is_hovered = self.hovered.contains(inst_id);
            let is_pressed = self.pressed.contains(inst_id);
            let is_focused = self.instances.focus.as_ref() == Some(inst_id);
            let disabled = ir_node.flags.iter().any(|f| f == "disabled")
                || match ir_node.props.get("disabled") {
                    Some(PropValue::Binding(bp) | PropValue::WritableBinding(bp)) if bp == path => {
                        matches!(value, TypedValue::Bool(true))
                    }
                    Some(PropValue::Literal(TypedValue::Bool(b))) => *b,
                    Some(PropValue::Binding(bp) | PropValue::WritableBinding(bp)) => matches!(
                        self.reactive
                            .in_flight_writes()
                            .get(bp)
                            .or_else(|| self.reactive.inputs().get(bp))
                            .or_else(|| self.last_bindings.get(bp)),
                        Some(TypedValue::Bool(true))
                    ),
                    _ => matches!(
                        self.resolved_props
                            .get(inst_id)
                            .and_then(|p| p.get("disabled")),
                        Some(TypedValue::Bool(true))
                    ),
                };
            let is_selected = self
                .instances
                .state(inst_id)
                .and_then(|s| s.get("selected"))
                .and_then(TypedValue::as_bool)
                .unwrap_or(false)
                || match ir_node.props.get("selected") {
                    Some(PropValue::Binding(bp) | PropValue::WritableBinding(bp)) if bp == path => {
                        matches!(value, TypedValue::Bool(true))
                    }
                    Some(PropValue::Literal(TypedValue::Bool(true))) => true,
                    _ => matches!(
                        self.resolved_props
                            .get(inst_id)
                            .and_then(|p| p.get("selected")),
                        Some(TypedValue::Bool(true))
                    ),
                };
            let is_state_active = |st: InteractionState| -> bool {
                if disabled
                    && matches!(
                        st,
                        InteractionState::Hover
                            | InteractionState::Focus
                            | InteractionState::Pressed
                    )
                {
                    return false;
                }
                match st {
                    InteractionState::Normal => true,
                    InteractionState::Selected => is_selected,
                    InteractionState::Hover => is_hovered,
                    InteractionState::Focus => is_focused,
                    InteractionState::Pressed => is_pressed,
                    InteractionState::Disabled => disabled,
                }
            };
            let winning_active_state_pv = |prop_k: &str| -> Option<&PropValue> {
                ir_node
                    .states
                    .iter()
                    .filter(|sr| is_state_active(sr.state))
                    .filter_map(|sr| sr.props.get(prop_k).map(|pv| (sr.state, pv)))
                    .max_by_key(|(st, _)| *st)
                    .map(|(_, pv)| pv)
            };

            let mut apply_prop_update =
                |prop_k: &str,
                 bp: &str,
                 can_borrow: bool,
                 resolved_props: &mut IndexMap<InstanceId, IndexMap<String, TypedValue>>,
                 borrowed_list_props: &mut IndexMap<InstanceId, Vec<(String, String)>>,
                 synced_prop_backups: &mut IndexMap<(InstanceId, String), Option<TypedValue>>,
                 synth_props: &mut Option<IndexMap<String, TypedValue>>| {
                    if !has_full_snapshot {
                        // Hidden `if`-branch node skipped last frame: deliver the synced property
                        // via a transient map so `on_props_sync` observes between-frame resets
                        // without polluting `resolved_props` with a partial snapshot.
                        if !is_list {
                            synth_props
                                .get_or_insert_with(IndexMap::new)
                                .insert(prop_k.to_string(), value.clone());
                            updated_node = true;
                        }
                        return;
                    }
                    let is_borrowed = borrowed_list_props
                        .get(inst_id)
                        .is_some_and(|v| v.iter().any(|(k, _)| k == prop_k));
                    if is_list && can_borrow {
                        if let Some(entry) = resolved_props.get_mut(inst_id) {
                            if entry.contains_key(prop_k) {
                                let backup_key = (inst_id.clone(), prop_k.to_string());
                                let prev = entry.swap_remove(prop_k);
                                synced_prop_backups.entry(backup_key).or_insert(prev);
                            }
                        }
                        if !is_borrowed {
                            let list = borrowed_list_props.entry(inst_id.clone()).or_default();
                            list.retain(|(ek, _)| ek != prop_k);
                            list.push((prop_k.to_string(), bp.to_string()));
                        }
                        updated_node = true;
                    } else if !is_borrowed || !is_list {
                        if is_borrowed {
                            if let Some(list) = borrowed_list_props.get_mut(inst_id) {
                                list.retain(|(ek, _)| ek != prop_k);
                            }
                        }
                        let entry = resolved_props.entry(inst_id.clone()).or_default();
                        let backup_key = (inst_id.clone(), prop_k.to_string());
                        synced_prop_backups
                            .entry(backup_key)
                            .or_insert_with(|| entry.get(prop_k).cloned());
                        entry.insert(prop_k.to_string(), value.clone());
                        updated_node = true;
                    }
                };

            // 1. Two-way `<->` binding (highest priority in `resolve_node_recursive`).
            if let Some(ref bp) = ir_node.bind {
                if bp == path {
                    apply_prop_update(
                        "value",
                        bp,
                        allow_borrow_lists,
                        &mut self.resolved_props,
                        &mut self.borrowed_list_props,
                        &mut self.synced_prop_backups,
                        &mut synth_props,
                    );
                }
            }

            // 2. Active state rules whose winning rule itself binds `path`.
            let mut state_prop_keys: IndexSet<&str> = IndexSet::new();
            for sr in &ir_node.states {
                if is_state_active(sr.state) {
                    for k in sr.props.keys() {
                        state_prop_keys.insert(k.as_str());
                    }
                }
            }
            for prop_k in state_prop_keys {
                if prop_k == "value" && ir_node.bind.is_some() {
                    continue;
                }
                if let Some(PropValue::Binding(bp) | PropValue::WritableBinding(bp)) =
                    winning_active_state_pv(prop_k)
                {
                    if bp == path {
                        apply_prop_update(
                            prop_k,
                            bp,
                            false,
                            &mut self.resolved_props,
                            &mut self.borrowed_list_props,
                            &mut self.synced_prop_backups,
                            &mut synth_props,
                        );
                    }
                }
            }

            // 3. Named properties not shadowed by `<->` or an active state rule.
            for (prop_k, prop_v) in &ir_node.props {
                if prop_k == "value" && ir_node.bind.is_some() {
                    continue;
                }
                if winning_active_state_pv(prop_k).is_some() {
                    continue;
                }
                if let PropValue::Binding(bp) | PropValue::WritableBinding(bp) = prop_v {
                    if bp == path {
                        let can_borrow = allow_borrow_lists
                            && !self
                                .instance_overrides
                                .get(&inst_id.author_id)
                                .is_some_and(|m| m.contains_key(prop_k))
                            && !ir_node.transitions.iter().any(|t| t.property == *prop_k);
                        apply_prop_update(
                            prop_k,
                            bp,
                            can_borrow,
                            &mut self.resolved_props,
                            &mut self.borrowed_list_props,
                            &mut self.synced_prop_backups,
                            &mut synth_props,
                        );
                    }
                }
            }

            // 4. Positional property (e.g. `Dock #dock @layout` -> `dock_layout`) when not
            // shadowed by named props, instance overrides, `<->`, or an active state rule.
            if let Some(PropValue::Binding(bp) | PropValue::WritableBinding(bp)) =
                &ir_node.positional
            {
                if bp == path {
                    let pos_key = self
                        .catalog
                        .node_kind(&ir_node.kind)
                        .and_then(|k| k.positional_prop.as_deref())
                        .unwrap_or("text");
                    let shadowed = ir_node.props.contains_key(pos_key)
                        || self
                            .instance_overrides
                            .get(&inst_id.author_id)
                            .is_some_and(|m| m.contains_key(pos_key))
                        || winning_active_state_pv(pos_key).is_some()
                        || (pos_key == "value" && ir_node.bind.is_some());
                    if !shadowed {
                        apply_prop_update(
                            pos_key,
                            bp,
                            allow_borrow_lists,
                            &mut self.resolved_props,
                            &mut self.borrowed_list_props,
                            &mut self.synced_prop_backups,
                            &mut synth_props,
                        );
                    }
                }
            }

            if updated_node {
                to_sync.push(PendingPropSync {
                    inst_id: inst_id.clone(),
                    kind: ir_node.kind.clone(),
                    synth_props,
                });
            }
        }
        // Immediately notify widget state sync hooks (including borrowed lists via zero-clone swap)
        // so between-frame external A -> B -> A resets and sibling scalar updates see the exact
        // same effective property map as the frame-time hook, carrying layout invalidation forward
        // when an auto-sized widget updates its intrinsic sizing state.
        for PendingPropSync {
            inst_id,
            kind,
            synth_props: synth_opt,
        } in to_sync
        {
            let Some(provider) = self.widget_registry.get(kind.as_str()).cloned() else {
                continue;
            };
            if let Some(synth) = synth_opt {
                if let Some(st) = self.instances.state_mut(&inst_id) {
                    provider.on_props_sync(&synth, st);
                }
                continue;
            }
            let has_borrowed = self
                .borrowed_list_props
                .get(&inst_id)
                .is_some_and(|v| !v.is_empty());
            if has_borrowed {
                let mut props = self
                    .resolved_props
                    .get_mut(&inst_id)
                    .map(std::mem::take)
                    .unwrap_or_default();
                let swapped = self.swap_in_borrowed_lists(&inst_id, &mut props);
                if let Some(st) = self.instances.state_mut(&inst_id) {
                    let is_auto_sized = !(is_explicit_fixed_dim(props.get("width"))
                        && is_explicit_fixed_dim(props.get("height")));
                    let before = is_auto_sized.then(|| st.clone());
                    provider.on_props_sync(&props, st);
                    if let Some(prev) = before {
                        if *st != prev {
                            self.dirty_layout = true;
                        }
                    }
                }
                self.swap_out_borrowed_lists(swapped, &mut props);
                if let Some(slot) = self.resolved_props.get_mut(&inst_id) {
                    *slot = props;
                }
            } else if let (Some(props), Some(st)) = (
                self.resolved_props.get(&inst_id),
                self.instances.state_mut(&inst_id),
            ) {
                let is_auto_sized = !(is_explicit_fixed_dim(props.get("width"))
                    && is_explicit_fixed_dim(props.get("height")));
                let before = is_auto_sized.then(|| st.clone());
                provider.on_props_sync(props, st);
                if let Some(prev) = before {
                    if *st != prev {
                        self.dirty_layout = true;
                    }
                }
            }
        }
    }

    /// Commit any queued reactive writes (e.g. after programmatic `close_overlays`) and sync them
    /// into `resolved_props`, returning the committed host write commands.
    pub fn commit_pending_writes(&mut self) -> Vec<crate::runtime::HostWriteCommand> {
        self.commit_and_sync_writes()
    }

    /// Immediately propagate committed `<->` writes (or external `set_state`) into `resolved_props`
    /// so consecutive `text_input` / `key_event` calls without an intervening `resolve_frame` always
    /// edit the latest value (`I2`, `G-86`).
    pub fn sync_bound_resolved_props(&mut self, writes: &[(String, TypedValue)]) {
        for (path, val) in writes {
            self.sync_bound_resolved_prop(path, val);
        }
    }

    fn commit_and_sync_writes(&mut self) -> Vec<crate::runtime::HostWriteCommand> {
        let committed = self.reactive.commit_writes();
        for w in &committed {
            self.sync_bound_resolved_prop_inner(&w.path, &w.value);
        }
        committed
    }
}

#[derive(Default)]
struct PaintLayerBuffers {
    cmds: Vec<DisplayCmd>,
    hits: Vec<HitNode>,
    query_hits: Vec<HitNode>,
    drop_hits: Vec<HitNode>,
}

/// What becomes of what a widget writes when it is told something outside of its own events.
#[derive(Clone, Copy, PartialEq)]
enum Writes {
    Commit,
    /// For the host to commit ([`UnifiedUiEngine::commit_pending_writes`]).
    Queue,
    Drop,
}

struct BorrowedListRestore {
    prop_k: String,
    /// `Some((bind_path, from_pending))` when this entry moved the list out of `pending` or `pool`;
    /// `None` when a second property on the same widget aliased an already-moved binding and
    /// received a temporary copy.
    bind_p: Option<(String, bool)>,
    prev_prop: Option<TypedValue>,
}

fn borrow_lists_into_props(
    entries: &[(String, String)],
    pool: &mut IndexMap<String, TypedValue>,
    pending: Option<&mut IndexMap<String, TypedValue>>,
    props: &mut IndexMap<String, TypedValue>,
) -> Vec<BorrowedListRestore> {
    let mut swapped: Vec<BorrowedListRestore> = Vec::with_capacity(entries.len());
    let mut pending = pending;
    for (prop_k, bind_p) in entries {
        if swapped.iter().any(|r| r.prop_k == *prop_k) {
            continue;
        }
        // Check already-borrowed alias FIRST so a second property referencing the same binding
        // receives the exact same value (including an in-flight optimistic write) rather than
        // falling back to an older host value in `pool`.
        if let Some(owner_k) = swapped
            .iter()
            .find(|r| {
                r.bind_p
                    .as_ref()
                    .is_some_and(|(bp, _)| bp == bind_p.as_str())
            })
            .map(|r| r.prop_k.clone())
        {
            if let Some(val) = props.get(&owner_k).cloned() {
                let prev_prop = props.insert(prop_k.clone(), val);
                swapped.push(BorrowedListRestore {
                    prop_k: prop_k.clone(),
                    bind_p: None,
                    prev_prop,
                });
            }
        } else if let Some(val) = pending.as_deref_mut().and_then(|p| p.swap_remove(bind_p)) {
            let prev_prop = props.insert(prop_k.clone(), val);
            swapped.push(BorrowedListRestore {
                prop_k: prop_k.clone(),
                bind_p: Some((bind_p.clone(), true)),
                prev_prop,
            });
        } else if let Some(val) = pool.swap_remove(bind_p) {
            let prev_prop = props.insert(prop_k.clone(), val);
            swapped.push(BorrowedListRestore {
                prop_k: prop_k.clone(),
                bind_p: Some((bind_p.clone(), false)),
                prev_prop,
            });
        }
    }
    swapped
}

fn return_lists_from_props(
    swapped: Vec<BorrowedListRestore>,
    pool: &mut IndexMap<String, TypedValue>,
    pending: Option<&mut IndexMap<String, TypedValue>>,
    props: &mut IndexMap<String, TypedValue>,
) {
    if swapped.is_empty() {
        return;
    }
    let mut pending = pending;
    for r in swapped.into_iter().rev() {
        if let Some(val) = props.swap_remove(&r.prop_k) {
            if let Some((bp, from_pending)) = r.bind_p {
                if from_pending {
                    if let Some(p) = pending.as_deref_mut() {
                        p.insert(bp, val);
                    }
                } else {
                    pool.insert(bp, val);
                }
            }
        }
        if let Some(old_prop) = r.prev_prop {
            props.insert(r.prop_k, old_prop);
        }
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
        self.last_computed_lists.clear();
        self.has_repeat_nodes = tree_has_repeat(&next.root);
        self.template = next;
        self.dirty_layout = true;
        self.dirty_paint = true;
        self.sync_template_reconcile()
    }

    /// Expand the repeats again when their items changed since the last time.
    fn expand_changed_repeats(&mut self) -> Result<(), UiError> {
        let changed = self.has_repeat_nodes
            && (self.repeat_sources.is_empty()
                || self.repeat_sources.iter().any(|src| {
                    self.last_repeat_revs.get(src).copied()
                        != Some(self.reactive.path_revision(src))
                        || self.reactive.is_computed(src)
                            && self.last_computed_lists.get(src) != self.last_bindings.get(src)
                }));
        if changed {
            self.sync_template_reconcile()?;
        }
        Ok(())
    }

    /// [`Self::expand_changed_repeats`] between two frames.
    fn sync_repeats(&mut self) -> Result<(), UiError> {
        if self.has_repeat_nodes && self.reactive.has_computed() {
            self.last_bindings = self.reactive.evaluate_all()?;
        }
        self.expand_changed_repeats()
    }

    fn sync_template_reconcile(&mut self) -> Result<Vec<LifecycleEvent>, UiError> {
        self.has_resolved_props_snapshot = false;
        self.composite_hidden_nodes.clear();
        self.without_room.clear();
        self.unclipped_layer_children.clear();
        self.last_borrowed_list_revs.clear();
        self.last_borrowed_intrinsic_sizes.clear();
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
            // Computed values have no revision of their own.
            if self.reactive.is_computed(src) {
                if let Some(list) = self.last_bindings.get(src) {
                    self.last_computed_lists.insert(src.clone(), list.clone());
                }
            }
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
            if let LifecycleEvent::Blur { id } = ev {
                self.blurred.push(id.clone());
            }
            if let LifecycleEvent::Unmount { id } = ev {
                self.animations.on_unmount(&id.author_id);
                self.hovered.shift_remove(id);
                self.pressed.shift_remove(id);
            }
        }
        let mut author_map = IndexMap::with_capacity(id_map.len());
        for id in id_map.keys() {
            author_map
                .entry(id.author_id.clone())
                .or_insert_with(|| id.clone());
        }
        self.id_to_node_index = id_map;
        self.author_to_instance_id = author_map;
        self.focus_order = focus_order;
        self.last_lifecycle = events.clone();
        self.dirty_layout = true;
        self.dirty_paint = true;
        Ok(events)
    }

    /// Look up the `InstanceId` for a given author ID (e.g. `"save_btn"`) in O(1).
    pub fn instance_id_by_author(&self, author_id: &str) -> Option<InstanceId> {
        self.author_to_instance_id.get(author_id).cloned()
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
        let resolved = self.resolve_cached_frame(
            viewport,
            ui_unscaled_dt_ms,
            game_sim_dt_ms,
            color_profile,
            measurer,
        );
        let good_layout = self.good_layout.take();
        if let Err(e) = resolved {
            // What is on the screen is still the last good frame: the pointer goes by that one
            // (`G-129`), and the next frame is laid out anew (`G-94`).
            if let Some(layout) = good_layout {
                self.layout = layout;
            }
            self.dirty_layout = true;
            return Err(e);
        }
        self.cached_display_list
            .as_ref()
            .ok_or_else(|| UiError::code("no_frame", "no display list was resolved"))
    }

    /// Bring `cached_display_list` up to date.
    fn resolve_cached_frame(
        &mut self,
        viewport: Rect,
        ui_unscaled_dt_ms: f64,
        game_sim_dt_ms: f64,
        color_profile: ColorProfile,
        measurer: &dyn TextMeasurer,
    ) -> Result<(), UiError> {
        self.counters.total_frames += 1;
        if !self.blurred.is_empty() {
            self.tell_blurred(Writes::Drop);
        }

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
            && self.cached_display_list.is_some()
        {
            self.counters.cache_hit_frames += 1;
            return Ok(());
        }

        if bindings_changed {
            if self.reactive.has_computed() {
                self.last_bindings = self.reactive.evaluate_all()?;
            }
            self.last_reactive_rev = reactive_rev;
            self.expand_changed_repeats()?;
        }

        // Paint-only fast-path (e.g. scrolling a 100k-row TableView or blinking a caret):
        // skip property re-resolution & layout entirely when only widget state / paint changed (`M8.5`)!
        let need_resolve = self.dirty_layout
            || bindings_changed
            || anim_changed
            || overrides_changed
            || pseudo_changed
            || !self.synced_prop_backups.is_empty()
            || self.resolved_props.is_empty();

        let layout_props_changed = if need_resolve {
            let props_layout_dirty = self.resolve_all_props()?;
            // Synchronize widget cached state BEFORE measuring intrinsic layout so
            // `preferred_size_measured` and painting always read the exact same state snapshot.
            let synced_state_layout_dirty = self.sync_all_widget_props();
            let borrowed_intrinsic_dirty = self.check_borrowed_intrinsic_layout_changed(measurer);
            self.dirty_layout
                || vp_changed
                || props_layout_dirty
                || synced_state_layout_dirty
                || borrowed_intrinsic_dirty
        } else {
            vp_changed
        };

        if layout_props_changed {
            let mut borrowed_pool = std::mem::take(self.reactive.inputs_mut());
            let layout_root = self.build_layout_node(
                &self.active_root,
                &mut Vec::new(),
                measurer,
                &mut borrowed_pool,
            );
            *self.reactive.inputs_mut() = borrowed_pool;
            let layout = compute_layout(&layout_root, viewport, &self.layout_registry, measurer)?;
            self.good_layout = Some(std::mem::replace(&mut self.layout, layout));
            self.counters.layout_passes += 1;
        }
        // Apply container widget child layout overrides (`Dock`, `FloatingWindow`, `Popup`) and refresh metadata (`C6`, `N5`, `N6`, `N9`).
        let focus_before_overrides = self.instances.focus.clone();
        self.apply_container_layout_overrides(viewport, measurer)?;
        if self.instances.focus != focus_before_overrides {
            // Focus was restored after an overlay became hidden during this frame: re-resolve
            // authored `:focus` styles immediately so the restored widget paints up-to-date.
            let focus_layout_changed = self.resolve_all_props()?;
            let focus_state_layout_changed = self.sync_all_widget_props();
            let focus_borrowed_changed = self.check_borrowed_intrinsic_layout_changed(measurer);
            if focus_layout_changed || focus_state_layout_changed || focus_borrowed_changed {
                let mut borrowed_pool = std::mem::take(self.reactive.inputs_mut());
                let layout_root = self.build_layout_node(
                    &self.active_root,
                    &mut Vec::new(),
                    measurer,
                    &mut borrowed_pool,
                );
                *self.reactive.inputs_mut() = borrowed_pool;
                self.layout =
                    compute_layout(&layout_root, viewport, &self.layout_registry, measurer)?;
                self.counters.layout_passes += 1;
                self.apply_container_layout_overrides(viewport, measurer)?;
            }
        }
        let resolved_focus = self.instances.focus.clone();
        self.sync_post_layout_widget_metadata(viewport);

        // Build paint-ordered hierarchical HitNode tree & DisplayList from the SAME resolved properties & layout!
        let mut dl = DisplayList::new(viewport.w, viewport.h, color_profile);
        let mut bg = PaintLayerBuffers::default();
        let mut normal = PaintLayerBuffers::default();
        let mut overlay = PaintLayerBuffers::default();
        let mut unclipped_children: IndexSet<(String, String)> = IndexSet::new();
        let mut composite_hidden: IndexSet<String> = IndexSet::new();
        let mut without_room: IndexMap<String, bool> = IndexMap::new();
        let mut uses_time_materials = false;
        let mut has_spinners = false;
        let mut borrowed_pool = std::mem::take(self.reactive.inputs_mut());
        self.emit_node_paint_and_hit(
            &self.active_root,
            &mut Vec::new(),
            color_profile,
            measurer,
            true,
            [0.0, 0.0],
            &mut borrowed_pool,
            &mut bg,
            &mut normal,
            &mut overlay,
            &mut unclipped_children,
            &mut composite_hidden,
            &mut without_room,
            &mut uses_time_materials,
            &mut has_spinners,
        );
        *self.reactive.inputs_mut() = borrowed_pool;
        self.unclipped_layer_children = unclipped_children;
        self.composite_hidden_nodes = composite_hidden;
        self.without_room = without_room;
        if !self.overlay_restore_focus_stack.is_empty() {
            self.reconcile_hidden_overlay_focus();
        }
        // Append framework Drag & Drop ghost pill and drop-target highlight overlay (`C5`, `G-45`, `G-102`)
        if let Some(ref drag) = self.active_drag {
            emit_active_drag_overlay(drag, &mut overlay.cmds);
        } else if let Some(ref drag) = self.external_drag {
            emit_active_drag_overlay(drag, &mut overlay.cmds);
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
                    &mut overlay.cmds,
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
                        &mut overlay.cmds,
                    );
                }
            }
        }
        dl.commands.extend(bg.cmds);
        dl.commands.extend(normal.cmds);
        dl.commands.extend(overlay.cmds);
        let mut all_hits = bg.hits;
        all_hits.extend(normal.hits);
        all_hits.extend(overlay.hits);
        let mut all_query_hits = bg.query_hits;
        all_query_hits.extend(normal.query_hits);
        all_query_hits.extend(overlay.query_hits);
        let mut all_drop_hits = bg.drop_hits;
        all_drop_hits.extend(normal.drop_hits);
        all_drop_hits.extend(overlay.drop_hits);
        dl.validate()?;
        self.hit_tree = all_hits;
        self.query_hit_tree = all_query_hits;
        self.drop_hit_tree = all_drop_hits;
        self.has_time_materials = uses_time_materials;
        self.has_spinners = has_spinners;

        self.counters.paint_passes += 1;
        self.dirty_layout = false;
        self.dirty_paint = false;
        self.last_viewport = Some(viewport);
        self.last_color_profile = Some(color_profile);
        if pseudo_changed || resolved_focus != self.last_focus {
            self.last_hovered = self.hovered.clone();
            self.last_pressed = self.pressed.clone();
            self.last_focus = resolved_focus;
            self.last_focus_visible = self.focus_visible;
        }
        if overrides_changed {
            self.last_overrides = self.instance_overrides.clone();
        }
        self.cached_display_list = Some(dl);
        Ok(())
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
        self.tell_blurred(Writes::Drop);
        let outcome =
            self.pointer_event_inner(surface_id, pointer_id, kind, button, x, y, now_ms)?;
        self.tell_blurred(Writes::Commit);
        Ok(outcome.after(self.take_cancel_outcome()))
    }

    #[allow(clippy::too_many_arguments)]
    fn pointer_event_inner(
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

        let pointer = (surface_id, pointer_id);
        let captured_before = self
            .instances
            .capture_owner(surface_id, pointer_id)
            .cloned();
        // A widget that was hidden while it was dragged learns that this is over (`G-130`).
        let hidden = |id: &InstanceId| !self.is_node_visible_in_tree(id);
        let captured_before =
            if kind != "pointercancel" && captured_before.as_ref().is_some_and(hidden) {
                let told = self.cancel_capture(pointer);
                self.keep_cancel_outcome(told);
                None
            } else {
                captured_before
            };
        if captured_before.is_none() {
            self.capture_buttons.shift_remove(&pointer);
        }
        // A press can move the focus: what is painted while it arrives belongs to the widget before.
        let composing = (!self.ime_preedit.is_empty())
            .then(|| self.instances.focus.clone())
            .flatten();
        // A release that names no button ends everything this pointer holds.
        let names_no_button = kind == "pointerup" && button == PointerButton::None;
        let button = if names_no_button {
            self.held_button(pointer).unwrap_or(button)
        } else {
            button
        };
        let ends_capture = names_no_button
            || self
                .capture_buttons
                .get(&pointer)
                .is_none_or(|b| *b == button);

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
        let pressed_chain = if kind == "pointerup" && !names_no_button {
            self.active_press_chains
                .shift_remove(&(surface_id, pointer_id, button))
        } else if kind == "pointerup" || kind == "pointercancel" {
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
            let hit_is_context_menu = hit_at_point.as_ref().is_some_and(|h| {
                self.ancestor_chain(h).iter().any(|anc| {
                    self.id_to_node_index
                        .get(anc)
                        .and_then(|p| node_at_path(&self.active_root, p))
                        .is_some_and(|n| matches!(n.kind.as_str(), "ContextMenu" | "Menu"))
                })
            });
            let hit_is_overlay_owner = hit_is_context_menu
                || hit_at_point.as_ref().is_some_and(|h| {
                    self.id_to_node_index
                        .get(h)
                        .and_then(|p| node_at_path(&self.active_root, p))
                        .is_some_and(|n| {
                            matches!(
                                n.kind.as_str(),
                                "Popup" | "ComboBox" | "MenuBar" | "ColorPicker"
                            )
                        })
                        || self.ancestor_chain(h).iter().any(|anc| {
                            self.id_to_node_index
                                .get(anc)
                                .and_then(|p| node_at_path(&self.active_root, p))
                                .is_some_and(|n| n.kind == "Popup")
                        })
                });
            if !hit_is_overlay_owner {
                self.close_overlays_inner(false);
            } else if !hit_is_context_menu {
                // Clicking an input or control inside a parent Popup (outside an open context menu)
                // dismisses only open context menus without closing the Popup.
                self.close_open_context_menus_without_restoring_focus();
            }
        }

        // The button that drags or was about to goes down again: its release never came.
        if kind == "pointerdown" {
            self.drag_candidate
                .take_if(|c| (c.surface_id, c.pointer_id) == pointer && c.button == button);
        }
        if kind == "pointerdown" && button == self.drag_button {
            if let Some(drag) = self
                .active_drag
                .take_if(|d| (d.surface_id, d.pointer_id) == pointer)
            {
                outcome.drag_drop_events.push(DragDropEvent::DragCancel {
                    source_id: drag.source_author_id,
                    payload: drag.payload,
                });
                self.dirty_paint = true;
            }
        }

        // 0b. Framework Drag & Drop tracking across pointermove / pointerup / pointercancel (`C5`, `G-45`)
        if kind == "pointermove" {
            if let Some(cand) = self.drag_candidate.clone() {
                if cand.surface_id == surface_id
                    && cand.pointer_id == pointer_id
                    // One drag at a time: that of another pointer or button goes on until it ends.
                    && self.active_drag.is_none()
                    && (x - cand.start_pos[0]).hypot(y - cand.start_pos[1]) >= 5.0
                {
                    self.drag_candidate = None;
                    self.drag_button = cand.button;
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
            if self.drag_candidate.as_ref().is_some_and(|c| {
                (c.surface_id, c.pointer_id) == pointer && (names_no_button || button == c.button)
            }) {
                self.drag_candidate = None;
            }
            if let Some(drag) = self.active_drag.take() {
                if (drag.surface_id, drag.pointer_id) == pointer
                    && (names_no_button || button == self.drag_button)
                {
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
                        if names_no_button {
                            self.gestures.cancel_pointer(pointer_id);
                        }
                        let owner = self.instances.capture_owner(surface_id, pointer_id);
                        let still_held = owner.filter(|_| !ends_capture).cloned();
                        self.clear_pressed(pointer);
                        if let Some(owner) = still_held {
                            // By another button than the one that dragged.
                            self.pressed.insert(owner);
                        } else {
                            // No `pointerup` reaches the widget that had it.
                            let told = self.cancel_capture(pointer);
                            outcome.emitted_actions.extend(told.emitted_actions);
                            outcome.rejected_writes.extend(told.rejected_writes);
                            outcome.write_proposals = told.write_proposals;
                        }
                        let written = self.commit_and_sync_writes();
                        outcome.write_proposals.extend(written);
                        return Ok(outcome);
                    }
                } else {
                    self.active_drag = Some(drag);
                }
            }
        } else if kind == "pointercancel" {
            if self
                .drag_candidate
                .as_ref()
                .is_some_and(|c| (c.surface_id, c.pointer_id) == pointer)
            {
                self.drag_candidate = None;
            }
            if let Some(drag) = self
                .active_drag
                .take_if(|d| (d.surface_id, d.pointer_id) == pointer)
            {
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
                // Held as well, on nothing.
                self.active_press_chains
                    .insert((surface_id, pointer_id, button), Vec::new());
                if self.tooltip_visible || self.hover_started_ms.is_some() {
                    self.tooltip_visible = false;
                    self.hover_started_ms = None;
                    self.dirty_paint = true;
                }
                if self.instances.focus.is_some() || self.focus_visible {
                    let _ = self.move_focus(None);
                    self.focus_visible = false;
                    self.dirty_paint = true;
                }
                self.tell_blurred(Writes::Commit);
            } else if kind == "pointerup" || kind == "pointercancel" {
                self.clear_pressed(pointer);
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
            outcome.write_proposals = self.commit_and_sync_writes();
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
                    // A press hides the tooltip; the next move without a button waits for it again.
                    let after_press = self.hover_started_ms.is_none()
                        && !self.is_pointer_held(surface_id, pointer_id);
                    if after_press || self.hover_target_for_tooltip.as_ref() != Some(&target) {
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
                    let _ = self.move_focus(Some(target.clone()));
                } else {
                    let _ = self.move_focus(None);
                }
                // Before the widget under the pointer sees the press: it may go by what this writes.
                self.tell_blurred(Writes::Commit);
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
                let orig = pressed_chain.as_ref().and_then(|c| c.first());
                for id in [Some(&target), orig].into_iter().flatten() {
                    // Another button does not end the press of a widget that has the capture.
                    let held = self.instances.is_captured_by_other(pointer, id)
                        || !ends_capture
                            && self.instances.capture_owner(surface_id, pointer_id) == Some(id);
                    if !held && self.pressed.shift_remove(id) {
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
                } else if names_no_button {
                    self.gestures.cancel_pointer(pointer_id);
                }
            }
            "pointercancel" => {
                self.clear_pressed(pointer);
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
        if let Some(r) = self
            .screen_rect_for_instance(&target)
            .or_else(|| self.layout.rects.get(&target.author_id).copied())
        {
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
                        button,
                    });
                    break;
                }
                let node = self
                    .id_to_node_index
                    .get(cand_id)
                    .and_then(|p| node_at_path(&self.active_root, p));
                if node.is_some_and(|n| {
                    !is_node_disabled(n, self.resolved_props.get(cand_id))
                        && self
                            .widget_registry
                            .get(&n.kind)
                            .is_some_and(|p| p.owns_left_drag())
                }) {
                    break;
                }
            }
        }

        // What a widget says about the thing under the pointer, before and after it sees the move.
        let said = |engine: &Self| {
            let state = engine.instances.state(&target)?;
            state.get("__hover_tooltip").cloned()
        };
        let said_before = if kind == "pointermove" {
            said(self)
        } else {
            None
        };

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
            // A widget that was disabled while it was held only learns that this is over.
            let held_until_now = kind == "pointercancel"
                || kind == "pointerup"
                    && ends_capture
                    && (pressed_chain
                        .as_ref()
                        .is_some_and(|ch| ch.contains(&inst_id))
                        || self.instances.capture_owner(surface_id, pointer_id) == Some(&inst_id));
            let told = match disabled {
                false => Some(kind),
                true => held_until_now.then_some("pointercancel"),
            };
            // While one pointer has a widget captured, the others do not disturb it.
            let told = told.filter(|_| !self.instances.is_captured_by_other(pointer, &inst_id));
            if let Some(told) = told {
                if let Some(provider) = self.widget_registry.get(&ir_node.kind).cloned() {
                    let was_ctx_menu_open = matches!(ir_node.kind.as_str(), "ContextMenu" | "Menu")
                        && self.is_context_menu_open(&inst_id);
                    let rect = self
                        .screen_rect_for_instance(&inst_id)
                        .or_else(|| self.layout.rects.get(&inst_id.author_id).copied())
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
                    let preedit = if composing.as_ref() == Some(&inst_id) {
                        self.ime_preedit.clone()
                    } else {
                        String::new()
                    };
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
                    let handled = provider
                        .on_pointer_event_with_preedit(&mut wctx, &preedit, told, button, x, y);
                    if disabled {
                        wctx.emitted_actions.clear();
                        wctx.write_proposals.clear();
                    }
                    if kind == "pointerup" && !ends_capture {
                        // Not the button that took the capture.
                        wctx.request_capture = wctx.request_capture.filter(|take| *take);
                    }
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
                    if was_ctx_menu_open && !self.is_context_menu_open(&inst_id) {
                        if let Some(bp) = Self::menu_open_bind_path(&ir_node) {
                            staged_writes.push((bp, TypedValue::Bool(false)));
                        }
                        self.restore_focus_for_closed_overlay(&inst_id);
                    }
                    if let Some(payload) = req_drag {
                        let button = match button {
                            // Asked for while moving.
                            PointerButton::None => self
                                .held_button_on(pointer, &inst_id)
                                .unwrap_or(PointerButton::Left),
                            pressed => pressed,
                        };
                        self.drag_candidate = Some(DragCandidate {
                            surface_id,
                            pointer_id,
                            source_author_id: inst_id.author_id.clone(),
                            payload,
                            start_pos: [x, y],
                            button,
                        });
                    }
                    if let Some((menu_id, mx, my)) = req_ctx_menu {
                        self.open_context_menu(&menu_id, mx, my);
                    }
                    if handled && !disabled {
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
            let allow_default_click = self
                .widget_registry
                .get(&ir_node.kind)
                .is_none_or(|p| p.fires_default_click_action());
            if !disabled
                && kind == "pointerup"
                && button == PointerButton::Left
                && !widget_handled
                && press_matched
                && allow_default_click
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
                        // One pointer at a time, as for the widget itself.
                        if !self.instances.is_captured_by_other(pointer, &inst_id) {
                            let _ = self.instances.set_capture_on_surface(
                                surface_id,
                                pointer_id,
                                inst_id.clone(),
                            );
                        }
                    } else if kind != "pointerup" || ends_capture {
                        self.instances
                            .release_capture_on_surface(surface_id, pointer_id);
                        self.capture_buttons.shift_remove(&pointer);
                    }
                }
            }
        }

        // Another thing under the pointer of the same widget waits for its own tooltip (`G-121`).
        if kind == "pointermove" && self.hover_started_ms.is_some() && said(self) != said_before {
            self.hover_started_ms = Some(self.last_time_ms);
            self.tooltip_visible = self
                .resolve_tooltip_for(&target)
                .is_some_and(|(_, delay)| delay == 0);
            self.dirty_paint = true;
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
                        // As with every event: not while another pointer has it captured.
                        if !is_node_disabled(&ir_node, self.resolved_props.get(&target))
                            && !self.instances.is_captured_by_other(pointer, &target)
                        {
                            if let Some(provider) = self.widget_registry.get(&ir_node.kind).cloned()
                            {
                                let rect = self
                                    .screen_rect_for_instance(&target)
                                    .or_else(|| self.layout.rects.get(&target.author_id).copied())
                                    .unwrap_or_default();
                                let mut props = self
                                    .resolved_props
                                    .get_mut(&target)
                                    .map(std::mem::take)
                                    .unwrap_or_default();
                                let swapped_lists =
                                    self.swap_in_borrowed_lists(&target, &mut props);
                                let clip_copy = self.clipboard_text.clone();
                                let preedit = self.preedit_in(&target);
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
                                let handled = provider.on_pointer_event_with_preedit(
                                    &mut wctx,
                                    &preedit,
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

        // A widget that took over the capture did not take it with the button of the one before.
        if self.instances.capture_owner(surface_id, pointer_id) != captured_before.as_ref() {
            self.capture_buttons.shift_remove(&pointer);
        }
        if kind == "pointerup" && ends_capture {
            self.instances
                .release_capture_on_surface(surface_id, pointer_id);
        } else if let Some(owner) = self
            .instances
            .capture_owner(surface_id, pointer_id)
            .filter(|_| !self.capture_buttons.contains_key(&pointer))
        {
            // The button of the event, when it is one that is held.
            let named = (surface_id, pointer_id, button);
            let taken_by = if self.active_press_chains.contains_key(&named) {
                Some(button)
            } else {
                self.held_button_on(pointer, owner)
            };
            if let Some(taken_by) = taken_by {
                self.capture_buttons.insert(pointer, taken_by);
            }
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
        self.last_pointer_pos = [x, y];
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
        let mut chain = std::collections::VecDeque::from(chain);
        let mut passed: Vec<InstanceId> = Vec::new();
        while let Some(inst_id) = chain.pop_front() {
            let Some(path) = self.id_to_node_index.get(&inst_id).cloned() else {
                continue;
            };
            let Some(ir_node) = node_at_path(&self.active_root, &path).cloned() else {
                continue;
            };
            if is_node_disabled(&ir_node, self.resolved_props.get(&inst_id)) {
                self.pass_wheel_beneath(inst_id, &ir_node, [x, y], &mut passed, &mut chain);
                continue;
            }
            if let Some(provider) = self.widget_registry.get(&ir_node.kind).cloned() {
                let rect = self
                    .screen_rect_for_instance(&inst_id)
                    .or_else(|| self.layout.rects.get(&inst_id.author_id).copied())
                    .unwrap_or_default();
                let parent_rect = self.parent_rect_for(&inst_id, viewport);
                let mut props = self
                    .resolved_props
                    .get_mut(&inst_id)
                    .map(std::mem::take)
                    .unwrap_or_default();
                let swapped_lists = self.swap_in_borrowed_lists(&inst_id, &mut props);
                let clip_copy = self.clipboard_text.clone();
                let measurer = Arc::clone(&self.text_measurer);
                let mut state_buf = self.instances.state(&inst_id).cloned().unwrap_or_default();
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
                let handled = provider.on_wheel_at(&mut wctx, x, y, eff_dx, eff_dy);
                // No button is held for a wheel turn, so nothing would ever end a capture.
                wctx.request_capture = None;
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
            self.pass_wheel_beneath(inst_id, &ir_node, [x, y], &mut passed, &mut chain);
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
        self.tell_blurred(Writes::Drop);
        let outcome = self.key_event_inner(key)?;
        self.tell_blurred(Writes::Commit);
        Ok(outcome.after(self.take_cancel_outcome()))
    }

    fn key_event_inner(&mut self, key: &UiKeyEvent) -> Result<FrameInputOutcome, UiError> {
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
            if self.close_overlays_inner(false) {
                // Escape gives up what was typed in there.
                self.tell_blurred(Writes::Drop);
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

        self.reconcile_hidden_overlay_focus();
        let key_target = self.active_open_context_menu().or_else(|| {
            self.instances
                .focus
                .clone()
                .filter(|fid| self.is_node_visible_in_tree(fid))
        });

        if let Some(focused_id) = key_target {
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
                if self.is_instance_disabled(&inst_id, &ir_node) {
                    continue;
                }
                if let Some(provider) = self.widget_registry.get(&ir_node.kind).cloned() {
                    let was_ctx_menu_open = matches!(ir_node.kind.as_str(), "ContextMenu" | "Menu")
                        && self.is_context_menu_open(&inst_id);
                    let rect = self
                        .screen_rect_for_instance(&inst_id)
                        .or_else(|| self.layout.rects.get(&inst_id.author_id).copied())
                        .unwrap_or_default();
                    let parent_rect = self.parent_rect_for(&inst_id, viewport);
                    let mut props = self
                        .resolved_props
                        .get_mut(&inst_id)
                        .map(std::mem::take)
                        .unwrap_or_default();
                    let swapped_lists = self.swap_in_borrowed_lists(&inst_id, &mut props);
                    let clip_copy = self.clipboard_text.clone();
                    let measurer = Arc::clone(&self.text_measurer);
                    let mut state_buf = self.instances.state(&inst_id).cloned().unwrap_or_default();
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
                    if was_ctx_menu_open && !self.is_context_menu_open(&inst_id) {
                        if let Some(bp) = Self::menu_open_bind_path(&ir_node) {
                            staged_writes.push((bp, TypedValue::Bool(false)));
                        }
                        self.restore_focus_for_closed_overlay(&inst_id);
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

        // Focus traversal on unconsumed Tab / Shift+Tab: dismiss only the active context menu
        // (leaving any parent Popup intact) and restore its saved focus before traversing.
        if !outcome.consumed && key.key == "Tab" {
            if let Some(menu_id) = self.active_open_context_menu() {
                self.close_single_context_menu(&menu_id);
            }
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
        self.reconcile_hidden_overlay_focus();
        let Some(focused_id) = self
            .instances
            .focus
            .clone()
            .filter(|fid| self.is_node_visible_in_tree(fid))
        else {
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
        if self.is_instance_disabled(&focused_id, &ir_node) {
            return Ok(outcome);
        }

        outcome.consumed = self.call_widget(
            &focused_id,
            Writes::Commit,
            &mut outcome,
            |provider, ctx| provider.on_text_input(ctx, text),
        );
        Ok(outcome)
    }

    /// The text being composed, if it is composed in `id`.
    fn preedit_in(&self, id: &InstanceId) -> String {
        if !self.ime_preedit.is_empty() && self.instances.focus.as_ref() == Some(id) {
            self.ime_preedit.clone()
        } else {
            String::new()
        }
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
                    if let Some(area) = provider.ime_cursor_area_composing(
                        rect,
                        props,
                        state,
                        self.text_measurer.as_ref(),
                        &self.ime_preedit,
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
        let aid = hit_test_slice_filtered(&self.query_hit_tree, [x, y], &|id| {
            self.is_hit_author_live(id)
        })?;
        let Some(inst_id) = self.author_to_instance_id.get(&aid).cloned() else {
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
        let disabled = self.is_instance_disabled(&inst_id, ir_node);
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
    ///
    /// Leaves any menu-dismissal `open=@!path` write, and what the widget writes that had the focus,
    /// queued on `self.reactive` so direct-engine hosts can drain it via [`Self::commit_pending_writes`] without silently dropping it.
    pub fn set_focus_by_author(&mut self, author_id: Option<&str>, focus_visible: bool) -> bool {
        self.set_focus_by_author_inner(author_id, focus_visible, false)
            .0
    }

    /// Programmatically set or clear focus by author ID and return any binding writes committed
    /// when dismissing a previously focused context menu (`N8`, `M10a`).
    pub fn set_focus_by_author_with_writes(
        &mut self,
        author_id: Option<&str>,
        focus_visible: bool,
    ) -> (bool, Vec<crate::runtime::HostWriteCommand>) {
        self.set_focus_by_author_inner(author_id, focus_visible, true)
    }

    fn set_focus_by_author_inner(
        &mut self,
        author_id: Option<&str>,
        focus_visible: bool,
        commit_writes: bool,
    ) -> (bool, Vec<crate::runtime::HostWriteCommand>) {
        let then = if commit_writes {
            Writes::Commit
        } else {
            Writes::Queue
        };
        match author_id {
            None => {
                let mut writes = Vec::new();
                if let Some(prev_focus) = self.instances.focus.clone() {
                    let prev_is_open_menu = self
                        .id_to_node_index
                        .get(&prev_focus)
                        .and_then(|p| node_at_path(&self.active_root, p))
                        .is_some_and(|n| matches!(n.kind.as_str(), "ContextMenu" | "Menu"))
                        && self.is_context_menu_open(&prev_focus);
                    if prev_is_open_menu {
                        self.dismiss_focused_menu_without_restoring_focus(&prev_focus);
                        if commit_writes {
                            writes = self.commit_and_sync_writes();
                        }
                    }
                }
                let changed = self.instances.focus.is_some() || self.focus_visible;
                let _ = self.move_focus(None);
                self.tell_blurred(then);
                self.focus_visible = false;
                if changed {
                    self.dirty_paint = true;
                }
                (changed, writes)
            }
            Some(aid) => {
                let Some(id) = self.instance_id_by_author(aid) else {
                    return (false, Vec::new());
                };
                if !self.can_accept_focus(&id) {
                    return (false, Vec::new());
                }
                let prev_focus = self.instances.focus.clone();
                // Validate and apply focus transfer BEFORE dismissing any previously focused
                // context menu so an invalid/hidden target leaves the menu open and unchanged.
                if self.move_focus(Some(id.clone())).is_err() {
                    return (false, Vec::new());
                }
                let mut writes = Vec::new();
                if let Some(prev_focus) = prev_focus {
                    if prev_focus != id {
                        let prev_is_open_menu = self
                            .id_to_node_index
                            .get(&prev_focus)
                            .and_then(|p| node_at_path(&self.active_root, p))
                            .is_some_and(|n| matches!(n.kind.as_str(), "ContextMenu" | "Menu"))
                            && self.is_context_menu_open(&prev_focus);
                        if prev_is_open_menu {
                            self.dismiss_focused_menu_without_restoring_focus(&prev_focus);
                            if commit_writes {
                                writes = self.commit_and_sync_writes();
                            }
                        }
                    }
                }
                self.tell_blurred(then);
                self.focus_visible = focus_visible;
                self.dirty_paint = true;
                (true, writes)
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
        if !self.is_node_visible_in_tree(&inst_id) || self.is_closed_popup_overlay(&inst_id) {
            return None;
        }
        let empty = IndexMap::new();
        let props = self.resolved_props.get(&inst_id).unwrap_or(&empty);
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

        let disabled = self.is_instance_disabled(&inst_id, node);
        out.push(CoreAccessibleNode {
            id,
            author_id: inst_id.author_id,
            role,
            label,
            bounds,
            disabled,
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

    fn is_closed_popup_overlay(&self, inst_id: &InstanceId) -> bool {
        let Some(node) = self
            .id_to_node_index
            .get(inst_id)
            .and_then(|p| node_at_path(&self.active_root, p))
        else {
            return false;
        };
        match node.kind.as_str() {
            "Popup" => !self.is_popup_open(inst_id),
            "ContextMenu" | "Menu" => {
                let st = self.instances.state(inst_id);
                let props = self.resolved_props.get(inst_id);
                let is_popup_mode = props
                    .is_some_and(|p| p.contains_key("open") || p.contains_key("popup_x"))
                    || st.is_some_and(|s| s.contains_key("open") || s.contains_key("popup_x"))
                    || node.props.contains_key("open")
                    || node.props.contains_key("popup_x");
                is_popup_mode
                    && (!self.is_context_menu_open(inst_id) || !self.overlay_can_open(inst_id))
            }
            _ => false,
        }
    }

    fn can_accept_focus(&self, inst_id: &InstanceId) -> bool {
        if !self.instances.nodes.contains_key(inst_id) {
            return false;
        }
        if !self.is_node_visible_in_tree(inst_id) || self.is_closed_popup_overlay(inst_id) {
            return false;
        }
        let Some(node) = self
            .id_to_node_index
            .get(inst_id)
            .and_then(|p| node_at_path(&self.active_root, p))
        else {
            return false;
        };
        if self.is_instance_disabled(inst_id, node) {
            return false;
        }
        if matches!(
            self.resolve_prop_or_borrowed(inst_id, "focusable"),
            Some(TypedValue::Bool(false))
        ) {
            return false;
        }
        true
    }

    fn is_hit_author_live(&self, author_id: &str) -> bool {
        let Some(inst_id) = self.author_to_instance_id.get(author_id) else {
            return true;
        };
        self.is_node_visible_in_tree(inst_id) && !self.is_closed_popup_overlay(inst_id)
    }

    fn cycle_focus(&mut self, reverse: bool) {
        let visible_focusable: Vec<InstanceId> = self
            .focus_order
            .iter()
            .filter(|id| self.can_accept_focus(id))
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
        let _ = self.move_focus(Some(visible_focusable[next].clone()));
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
                // One pointer at a time.
                if !self
                    .instances
                    .is_captured_by_other((surface_id, pointer_id), inst_id)
                {
                    let _ = self.instances.set_capture_on_surface(
                        surface_id,
                        pointer_id,
                        inst_id.clone(),
                    );
                }
            } else {
                self.instances
                    .release_capture_on_surface(surface_id, pointer_id);
                self.capture_buttons.shift_remove(&(surface_id, pointer_id));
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
        hit_test_slice_filtered(&self.hit_tree, [x, y], &|id| self.is_hit_author_live(id)).map(
            |aid| {
                self.author_to_instance_id
                    .get(&aid)
                    .cloned()
                    .unwrap_or_else(|| InstanceId::simple(aid))
            },
        )
    }

    /// A wheel turn that a leaf lying on its siblings in an `Overlay` did not use goes on to the
    /// sibling beneath it (`G-93`). Containers (panels, dialogs, scrims) and open drop-downs do not
    /// let it through. `chain` holds the ancestors of `leaf`; `passed` the leaves gone through.
    fn pass_wheel_beneath(
        &mut self,
        leaf: InstanceId,
        node: &IrNode,
        point: [f32; 2],
        passed: &mut Vec<InstanceId>,
        chain: &mut std::collections::VecDeque<InstanceId>,
    ) {
        let spec = self.catalog.node_kind(&node.kind);
        let is_leaf = node.children.is_empty()
            && spec.is_none_or(|s| {
                !s.is_container || matches!(s.kind.as_str(), "Button" | "ComboBox")
            });
        let Some(parent) = chain.front().cloned() else {
            return;
        };
        let stacked = self
            .id_to_node_index
            .get(&parent)
            .and_then(|p| node_at_path(&self.active_root, p))
            .and_then(|n| self.catalog.node_kind(&n.kind))
            .is_some_and(|s| s.layout_algorithm.as_deref() == Some("stack"));
        if !is_leaf || !stacked {
            return;
        }
        if let Some(provider) = self.widget_registry.get(&node.kind).cloned() {
            let rect = self.screen_rect_for_instance(&leaf).unwrap_or_default();
            let mut props = self
                .resolved_props
                .get_mut(&leaf)
                .map(std::mem::take)
                .unwrap_or_default();
            let swapped_lists = self.swap_in_borrowed_lists(&leaf, &mut props);
            let none = IndexMap::new();
            let state = self.instances.state(&leaf).unwrap_or(&none);
            let open = provider.overlay_hit_shape(rect, &props, state).is_some();
            self.swap_out_borrowed_lists(swapped_lists, &mut props);
            if let Some(slot) = self.resolved_props.get_mut(&leaf) {
                *slot = props;
            }
            if open {
                return;
            }
        }
        passed.push(leaf);
        let beneath = hit_test_slice_filtered(&self.hit_tree, point, &|id| {
            self.is_hit_author_live(id) && !passed.iter().any(|p| p.author_id == id)
        })
        .and_then(|id| self.author_to_instance_id.get(&id));
        if let Some(beneath) = beneath {
            let line = self.ancestor_chain(beneath);
            if self.is_covered(beneath, point, passed) {
                return;
            }
            if let Some(depth) = line.iter().position(|id| *id == parent) {
                for id in line.into_iter().take(depth).rev() {
                    chain.push_front(id);
                }
            }
        }
    }

    /// Whether a painted container (a scrim, a panel) lies on `beneath` at `point`, leaving out the
    /// leaves in `passed`.
    fn is_covered(&self, beneath: &InstanceId, point: [f32; 2], passed: &[InstanceId]) -> bool {
        let is_leaf = |id: &str| {
            let node = self.author_to_instance_id.get(id);
            let node = node.and_then(|id| self.id_to_node_index.get(id));
            node.and_then(|p| node_at_path(&self.active_root, p))
                .and_then(|n| self.catalog.node_kind(&n.kind))
                .is_some_and(|s| !s.is_container)
        };
        let top = hit_test_slice_filtered(&self.query_hit_tree, point, &|id| {
            id == beneath.author_id
                || self.is_hit_author_live(id)
                    && !is_leaf(id)
                    && !passed.iter().any(|p| p.author_id == id)
        })
        .and_then(|id| self.author_to_instance_id.get(&id));
        top.is_some_and(|top| {
            !self.ancestor_chain(top).contains(beneath)
                && !self.ancestor_chain(beneath).contains(top)
        })
    }

    /// `pointer_events` of the widget or the nearest container that sets it.
    fn takes_pointer_events(&self, id: &InstanceId) -> bool {
        self.ancestor_chain(id)
            .iter()
            .find_map(
                |id| match self.resolved_props.get(id)?.get("pointer_events")? {
                    TypedValue::Enum(s) | TypedValue::String(s) if s == "none" => Some(false),
                    TypedValue::Enum(s) | TypedValue::String(s) if s == "auto" => Some(true),
                    _ => None,
                },
            )
            .unwrap_or(true)
    }

    /// Whether `id` belongs to a container without room that hides it. What has a `z_layer` of its
    /// own is drawn elsewhere.
    fn is_hidden_for_room(&self, id: &InstanceId) -> bool {
        if self.without_room.is_empty() {
            return false;
        }
        let mut child: Option<InstanceId> = None;
        for id in self.ancestor_chain(id) {
            let hides = match (self.without_room.get(&id.author_id), &child) {
                (Some(true), _) => true,
                (Some(false), Some(child)) => !self
                    .unclipped_layer_children
                    .contains(&(id.author_id.clone(), child.author_id.clone())),
                _ => false,
            };
            if hides {
                return true;
            }
            if self.is_global_z_layer(&id) {
                return false;
            }
            child = Some(id);
        }
        false
    }

    fn deepest_container_at(&self, x: f32, y: f32) -> Option<InstanceId> {
        let at = |r: Option<Rect>| r.is_some_and(|r| r.contains(x, y));
        // Most nodes are elsewhere: the cheap test comes first.
        let mut last_to_first = self.id_to_node_index.keys().rev();
        last_to_first
            .find(|id| {
                at(self.screen_rect_for_instance(id))
                    && at(self.visible_rect(&id.author_id))
                    && self.is_hit_author_live(&id.author_id)
                    && self.takes_pointer_events(id)
            })
            .cloned()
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

        let disabled = node.flags.iter().any(|f| f == "disabled")
            || match node.props.get("disabled") {
                Some(pv) => matches!(
                    eval_prop_value(pv, &self.template.theme, bindings, &node_state, budget)?,
                    Some(TypedValue::Bool(true))
                ),
                None => false,
            };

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

        // Gather candidate property keys present on node, styles, overrides, or states first so
        // shadowed positional bindings never register duplicate entries in `borrowed_list_props`.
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

        // Resolve positional prop (e.g. Button/Text/Window label) unless shadowed by an explicit
        // named prop, instance override, two-way `bind`, or a CURRENTLY ACTIVE state rule.
        let pos_key_opt = node.positional.as_ref().map(|_| {
            self.catalog
                .node_kind(&node.kind)
                .and_then(|k| k.positional_prop.as_deref())
                .unwrap_or("text")
        });
        let is_state_active = |st: InteractionState| -> bool {
            if disabled
                && matches!(
                    st,
                    InteractionState::Hover | InteractionState::Focus | InteractionState::Pressed
                )
            {
                return false;
            }
            match st {
                InteractionState::Normal => true,
                InteractionState::Selected => is_selected,
                InteractionState::Hover => is_hovered,
                InteractionState::Focus => is_focused,
                InteractionState::Pressed => is_pressed,
                InteractionState::Disabled => disabled,
            }
        };
        if let (Some(pos), Some(pos_key)) = (&node.positional, pos_key_opt) {
            let shadowed_by_active = node.props.contains_key(pos_key)
                || self
                    .instance_overrides
                    .get(&inst_id.author_id)
                    .is_some_and(|m| m.contains_key(pos_key))
                || node
                    .states
                    .iter()
                    .any(|sr| is_state_active(sr.state) && sr.props.contains_key(pos_key))
                || (pos_key == "value" && node.bind.is_some());
            if !shadowed_by_active {
                let borrowed_pos = if allow_borrow_lists {
                    if let PropValue::Binding(bp) | PropValue::WritableBinding(bp) = pos {
                        if matches!(bindings.get(bp), Some(TypedValue::List(_))) {
                            let list = self.borrowed_list_props.entry(inst_id.clone()).or_default();
                            list.retain(|(ek, _)| ek != pos_key);
                            list.push((pos_key.to_string(), bp.clone()));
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
        }

        let prev_node_props = prev_resolved.get(&inst_id);

        for k in keys {
            // If `k` came solely from an INACTIVE state rule on the positional prop (e.g.
            // `TileGrid @assets` with `hover items=@alt` while not hovered), keep the positional
            // value / borrowed list instead of overwriting it with the catalog default.
            if pos_key_opt == Some(k.as_str())
                && !node.props.contains_key(&k)
                && !self
                    .instance_overrides
                    .get(&inst_id.author_id)
                    .is_some_and(|m| m.contains_key(&k))
                && !node
                    .states
                    .iter()
                    .any(|sr| is_state_active(sr.state) && sr.props.contains_key(&k))
            {
                continue;
            }
            // Zero-clone fast path for large `TypedValue::List` bindings (e.g. 4k+ TableView/TreeView rows, `C1`/`G-10`)
            if allow_borrow_lists
                && !(k == "value" && node.bind.is_some())
                && !node
                    .states
                    .iter()
                    .any(|sr| is_state_active(sr.state) && sr.props.contains_key(&k))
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
                        let list = self.borrowed_list_props.entry(inst_id.clone()).or_default();
                        list.retain(|(ek, _)| ek != &k);
                        list.push((k, bp.clone()));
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

        // Also inject `<->` two-way binding value if bound in ReactiveGraph (using the zero-clone
        // borrow fast path for `TypedValue::List` when `allow_borrow_lists` is enabled).
        if let Some(bind_path) = &node.bind {
            if let Some(tv) = bindings.get(bind_path) {
                if allow_borrow_lists && matches!(tv, TypedValue::List(_)) {
                    resolved.shift_remove("value");
                    let list = self.borrowed_list_props.entry(inst_id.clone()).or_default();
                    list.retain(|(ek, _)| ek != "value");
                    list.push(("value".into(), bind_path.clone()));
                } else {
                    resolved.insert("value".into(), tv.clone());
                }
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
        borrowed_pool: &mut IndexMap<String, TypedValue>,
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
            let blist = self
                .borrowed_list_props
                .get(&inst_id)
                .filter(|v| !v.is_empty());
            if let Some(entries) = blist {
                let mut temp_props = props.cloned().unwrap_or_default();
                let swapped =
                    borrow_lists_into_props(entries, borrowed_pool, None, &mut temp_props);
                let sz =
                    prov.preferred_size_measured(&temp_props, state.unwrap_or(&empty), measurer);
                return_lists_from_props(swapped, borrowed_pool, None, &mut temp_props);
                sz
            } else {
                prov.preferred_size_measured(
                    props.unwrap_or(&empty),
                    state.unwrap_or(&empty),
                    measurer,
                )
            }
        });

        let truncate =
            props.is_some_and(|p| matches!(p.get("truncate"), Some(TypedValue::Bool(true))));
        if truncate && node.children.is_empty() {
            style.algorithm = crate::layout::CUT_OFF_LINE.into();
        }

        let mut children = Vec::with_capacity(node.children.len());
        if style.visible && !collapsible_collapsed {
            for (i, c) in node.children.iter().enumerate() {
                path.push(i);
                children.push(self.build_layout_node(c, path, measurer, borrowed_pool));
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
        accum_scroll: [f32; 2],
        borrowed_pool: &mut IndexMap<String, TypedValue>,
        bg: &mut PaintLayerBuffers,
        normal: &mut PaintLayerBuffers,
        overlay: &mut PaintLayerBuffers,
        unclipped_children: &mut IndexSet<(String, String)>,
        composite_hidden: &mut IndexSet<String>,
        without_room: &mut IndexMap<String, bool>,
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
        let mut self_drop_shape: Option<Shape> = None;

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
        let mut composite_layers: Option<Vec<CompositeChildLayer>> = None;
        if node.kind == "Spinner" {
            *has_spinners = true;
        }
        if !rendered_by_skin {
            if let Some(provider) = self.widget_registry.get(&node.kind) {
                let mut temp_props_owned: Option<IndexMap<String, TypedValue>> = None;
                let mut swapped_entries: Vec<BorrowedListRestore> = Vec::new();
                if let Some(blist) = self.borrowed_list_props.get(&inst_id) {
                    if !blist.is_empty() {
                        let mut pclone = props.clone();
                        swapped_entries =
                            borrow_lists_into_props(blist, borrowed_pool, None, &mut pclone);
                        temp_props_owned = Some(pclone);
                    }
                }
                let eff_props = temp_props_owned.as_ref().unwrap_or(props);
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
                let child_author_ids: Vec<String> = node
                    .children
                    .iter()
                    .enumerate()
                    .map(|(i, ch)| {
                        path.push(i);
                        let cid = instance_id_for(&self.template.document_id, ch, path).author_id;
                        path.pop();
                        cid
                    })
                    .collect();
                if let Some(mut layers) =
                    provider.composite_child_layers_ctx(&pctx, &child_author_ids)
                {
                    if let Some(ref poly) = parsed_polygon {
                        if let Some(main_layer) = layers.first_mut() {
                            if main_layer.chrome_hit_shape.is_some() {
                                main_layer.chrome_hit_shape = Some(poly.clone());
                            }
                        }
                    }
                    composite_layers = Some(layers);
                } else {
                    let hit_shape = parsed_polygon
                        .clone()
                        .unwrap_or_else(|| provider.hit_shape_with_state(rect, eff_props, state));
                    if eff_pointer_events {
                        self_hit_shape = Some(hit_shape.clone());
                        self_query_shape = Some(hit_shape);
                    }
                    provider.emit_display_cmds_with_textures(
                        &pctx,
                        &self.texture_sizes,
                        &mut self_cmds,
                    );
                }
                let ov_rect = if z_layer == "normal" {
                    Rect::new(
                        rect.x - accum_scroll[0],
                        rect.y - accum_scroll[1],
                        rect.w,
                        rect.h,
                    )
                } else {
                    rect
                };
                if let Some(ov_shape) = provider.overlay_hit_shape(ov_rect, eff_props, state) {
                    let ov_pctx = WidgetPaintCtx {
                        rect: ov_rect,
                        ..pctx
                    };
                    provider.emit_overlay_cmds_ctx(&ov_pctx, &mut overlay.cmds);
                    if eff_pointer_events {
                        overlay.hits.push(
                            HitNode::new(inst_id.author_id.clone()).with_shape(ov_shape.clone()),
                        );
                        overlay.query_hits.push(
                            HitNode::new(inst_id.author_id.clone()).with_shape(ov_shape.clone()),
                        );
                        overlay
                            .drop_hits
                            .push(HitNode::new(inst_id.author_id.clone()).with_shape(ov_shape));
                    }
                }
                if let Some(mut owned) = temp_props_owned {
                    return_lists_from_props(swapped_entries, borrowed_pool, None, &mut owned);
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
                        TypedValue::Color(c) => Some(*c),
                        // As the widgets read it: `border` also takes the names of styles.
                        TypedValue::String(s) => Color::parse(s).ok(),
                        _ => None,
                    })
                    .map(|color| StrokeStyle {
                        color,
                        width: prop_f32(props, "stroke_width")
                            .or_else(|| prop_f32(props, "border_width"))
                            .unwrap_or(1.0),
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
                let explicit_drop = props.get("drop_target").and_then(TypedValue::as_bool);
                let has_drop_accept = props
                    .get("drop_accept")
                    .and_then(TypedValue::as_str)
                    .is_some_and(|s| !s.is_empty());
                let is_drop_target = explicit_drop.unwrap_or(has_drop_accept);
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
                } else if eff_pointer_events && is_drop_target && self_drop_shape.is_none() {
                    self_drop_shape = Some(geom_shape);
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

        // Emit children recursively into child buffers (preserving exact provider order for mixed
        // clipped / unclipped composite layers).
        let base_accum_scroll = if z_layer == "normal" {
            accum_scroll
        } else {
            [0.0, 0.0]
        };
        let child_accum_scroll = if has_scroll {
            [
                base_accum_scroll[0] + scroll_x,
                base_accum_scroll[1] + scroll_y,
            ]
        } else {
            base_accum_scroll
        };
        let mut child_buf = PaintLayerBuffers::default();
        let mut ordered_composite: Option<Vec<(bool, PaintLayerBuffers)>> = None;
        if let Some(layers) = composite_layers {
            let child_index_by_id: IndexMap<String, usize> = node
                .children
                .iter()
                .enumerate()
                .map(|(i, ch)| {
                    path.push(i);
                    let cid = instance_id_for(&self.template.document_id, ch, path).author_id;
                    path.pop();
                    (cid, i)
                })
                .collect();
            let mut emitted_child = vec![false; node.children.len()];
            let mut runs: Vec<(bool, PaintLayerBuffers)> = Vec::new();
            for layer in layers {
                let layer_unclipped = layer.unclipped;
                let layer_accum_scroll = if layer_unclipped {
                    base_accum_scroll
                } else {
                    child_accum_scroll
                };
                if runs.last().is_none_or(|(u, _)| *u != layer_unclipped) {
                    runs.push((layer_unclipped, PaintLayerBuffers::default()));
                }
                let dest_buf = &mut runs.last_mut().expect("non-empty runs").1;
                // Container chrome (e.g. Dock tab strips & splitters) belongs to the container's
                // own un-scrolled coordinate space; only clipped child subtrees receive scroll.
                dest_buf.cmds.extend(layer.chrome_cmds);
                if eff_pointer_events {
                    if let Some(cshape) = layer.chrome_hit_shape {
                        dest_buf.hits.push(
                            HitNode::new(inst_id.author_id.clone()).with_shape(cshape.clone()),
                        );
                        dest_buf.query_hits.push(
                            HitNode::new(inst_id.author_id.clone()).with_shape(cshape.clone()),
                        );
                        dest_buf
                            .drop_hits
                            .push(HitNode::new(inst_id.author_id.clone()).with_shape(cshape));
                    }
                }
                let scroll_layer_children = !layer_unclipped && has_scroll;
                let mut kids_buf = if scroll_layer_children {
                    Some(PaintLayerBuffers::default())
                } else {
                    None
                };
                for cid in layer.child_ids {
                    if layer_unclipped {
                        unclipped_children.insert((inst_id.author_id.clone(), cid.clone()));
                    }
                    if let Some(&ci) = child_index_by_id.get(&cid) {
                        emitted_child[ci] = true;
                        path.push(ci);
                        let child_target = kids_buf.as_mut().unwrap_or(dest_buf);
                        self.emit_node_paint_and_hit(
                            &node.children[ci],
                            path,
                            color_profile,
                            measurer,
                            eff_pointer_events,
                            layer_accum_scroll,
                            borrowed_pool,
                            bg,
                            child_target,
                            overlay,
                            unclipped_children,
                            composite_hidden,
                            without_room,
                            uses_time_materials,
                            has_spinners,
                        );
                        path.pop();
                    }
                }
                if let Some(kids) = kids_buf {
                    if !kids.cmds.is_empty() {
                        dest_buf.cmds.push(DisplayCmd::Group {
                            matrix: Affine2D::translate(-scroll_x, -scroll_y),
                            children: kids.cmds,
                        });
                    }
                    let wrap_scroll_hits = |dst: &mut Vec<HitNode>, nodes: Vec<HitNode>| {
                        if nodes.is_empty() {
                            return;
                        }
                        let mut scroll_group = HitNode::new("__scroll_offset");
                        scroll_group.matrix = Affine2D::translate(-scroll_x, -scroll_y);
                        scroll_group.pointer_events = false;
                        scroll_group.children = nodes;
                        dst.push(scroll_group);
                    };
                    wrap_scroll_hits(&mut dest_buf.hits, kids.hits);
                    wrap_scroll_hits(&mut dest_buf.query_hits, kids.query_hits);
                    wrap_scroll_hits(&mut dest_buf.drop_hits, kids.drop_hits);
                }
            }
            for (cid, ci) in &child_index_by_id {
                if !emitted_child[*ci] {
                    composite_hidden.insert(cid.clone());
                }
            }
            ordered_composite = Some(runs);
        } else {
            for (i, ch) in node.children.iter().enumerate() {
                path.push(i);
                self.emit_node_paint_and_hit(
                    ch,
                    path,
                    color_profile,
                    measurer,
                    eff_pointer_events,
                    child_accum_scroll,
                    borrowed_pool,
                    bg,
                    &mut child_buf,
                    overlay,
                    unclipped_children,
                    composite_hidden,
                    without_room,
                    uses_time_materials,
                    has_spinners,
                );
                path.pop();
            }
        }

        if (needs_layer || clip_shape.is_some()) && !rect.is_positive() {
            without_room.insert(inst_id.author_id.clone(), needs_layer);
        }
        if needs_layer && !rect.is_positive() {
            // Nothing of a layer without room is drawn: nothing of it can be hit.
            (self_hit_shape, self_query_shape, self_drop_shape) = (None, None, None);
            child_buf = PaintLayerBuffers::default();
            for (_, run) in ordered_composite.iter_mut().flatten() {
                *run = PaintLayerBuffers::default();
            }
        }

        // Compose scroll + clip around clipped children while preserving exact back-to-front order
        // across any mixed clipped/unclipped composite layers (composite child scroll was already
        // applied strictly to child subtrees, keeping container chrome un-scrolled).
        let mut combined_cmds = self_cmds;
        if let Some(ref mut runs) = ordered_composite {
            for (is_unclipped, lbuf) in runs.iter_mut() {
                let lcmds = std::mem::take(&mut lbuf.cmds);
                if lcmds.is_empty() {
                    continue;
                }
                if *is_unclipped {
                    combined_cmds.extend(lcmds);
                } else if let Some(ref cshape) = clip_shape {
                    combined_cmds.push(DisplayCmd::Clip {
                        shape: cshape.clone(),
                        rule: FillRule::EvenOdd,
                        children: lcmds,
                    });
                } else {
                    combined_cmds.extend(lcmds);
                }
            }
        } else if !child_buf.cmds.is_empty() {
            let scrolled_children = if has_scroll {
                vec![DisplayCmd::Group {
                    matrix: Affine2D::translate(-scroll_x, -scroll_y),
                    children: child_buf.cmds,
                }]
            } else {
                child_buf.cmds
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
        let target = match z_layer {
            "background" => bg,
            "foreground" => overlay,
            _ => normal,
        };

        // Wrap in Transform Group if needed
        if has_transform && !layered_cmds.is_empty() {
            target.cmds.push(DisplayCmd::Group {
                matrix: transform,
                children: layered_cmds,
            });
        } else {
            target.cmds.extend(layered_cmds);
        }

        let drop_shape = self_drop_shape.or_else(|| self_query_shape.clone());
        if let Some(runs) = ordered_composite {
            // Emit self hit shape first, then each composite run in exact provider order with
            // clipping applied only to clipped runs so mixed layers never reorder.
            let push_self_hit = |dst: &mut Vec<HitNode>, shape: Option<Shape>| {
                if let Some(s) = shape {
                    let mut h = HitNode::new(inst_id.author_id.clone());
                    h.pointer_events = eff_pointer_events;
                    if has_transform {
                        h.matrix = transform;
                    }
                    h.hit_shape = Some((s, FillRule::EvenOdd));
                    dst.push(h);
                }
            };
            push_self_hit(&mut target.hits, self_hit_shape);
            push_self_hit(&mut target.query_hits, self_query_shape);
            push_self_hit(&mut target.drop_hits, drop_shape);

            let push_run_hits =
                |dst: &mut Vec<HitNode>, is_unclipped: bool, nodes: Vec<HitNode>| {
                    if nodes.is_empty() {
                        return;
                    }
                    if is_unclipped {
                        if has_transform {
                            let mut wrap = HitNode::new("__unclipped_layer_transform");
                            wrap.matrix = transform;
                            wrap.pointer_events = eff_pointer_events;
                            wrap.children = nodes;
                            dst.push(wrap);
                        } else {
                            dst.extend(nodes);
                        }
                    } else {
                        let mut wrap = HitNode::new("__clipped_layer");
                        wrap.pointer_events = eff_pointer_events;
                        if has_transform {
                            wrap.matrix = transform;
                        }
                        if let Some(ref cshape) = clip_shape {
                            wrap.clip = Some((cshape.clone(), FillRule::EvenOdd));
                        }
                        wrap.children = nodes;
                        dst.push(wrap);
                    }
                };
            for (is_unclipped, lbuf) in runs {
                push_run_hits(&mut target.hits, is_unclipped, lbuf.hits);
                push_run_hits(&mut target.query_hits, is_unclipped, lbuf.query_hits);
                push_run_hits(&mut target.drop_hits, is_unclipped, lbuf.drop_hits);
            }
        } else {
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
            if has_scroll && !child_buf.hits.is_empty() {
                let mut scroll_group = HitNode::new("__scroll_offset");
                scroll_group.matrix = Affine2D::translate(-scroll_x, -scroll_y);
                scroll_group.pointer_events = false;
                scroll_group.children = child_buf.hits;
                hit_node.children = vec![scroll_group];
            } else {
                hit_node.children = child_buf.hits;
            }
            if hit_node.hit_shape.is_some()
                || !hit_node.children.is_empty()
                || hit_node.clip.is_some()
            {
                target.hits.push(hit_node);
            }

            // Build matching hierarchical Query HitNode (excludes transparent drop-only zones)!
            let mut qhit = HitNode::new(inst_id.author_id.clone());
            qhit.pointer_events = eff_pointer_events;
            if has_transform {
                qhit.matrix = transform;
            }
            if let Some(ref cshape) = clip_shape {
                qhit.clip = Some((cshape.clone(), FillRule::EvenOdd));
            }
            if let Some(qshape) = self_query_shape {
                qhit.hit_shape = Some((qshape, FillRule::EvenOdd));
            }
            if has_scroll && !child_buf.query_hits.is_empty() {
                let mut scroll_group = HitNode::new("__scroll_offset");
                scroll_group.matrix = Affine2D::translate(-scroll_x, -scroll_y);
                scroll_group.pointer_events = false;
                scroll_group.children = child_buf.query_hits;
                qhit.children = vec![scroll_group];
            } else {
                qhit.children = child_buf.query_hits;
            }
            if qhit.hit_shape.is_some() || !qhit.children.is_empty() || qhit.clip.is_some() {
                target.query_hits.push(qhit);
            }

            // Build matching Drop-Target HitNode (also includes transparent `drop_accept` drop zones)!
            let mut dhit = HitNode::new(inst_id.author_id);
            dhit.pointer_events = eff_pointer_events;
            if has_transform {
                dhit.matrix = transform;
            }
            if let Some(cshape) = clip_shape {
                dhit.clip = Some((cshape, FillRule::EvenOdd));
            }
            if let Some(dshape) = drop_shape {
                dhit.hit_shape = Some((dshape, FillRule::EvenOdd));
            }
            if has_scroll && !child_buf.drop_hits.is_empty() {
                let mut scroll_group = HitNode::new("__scroll_offset");
                scroll_group.matrix = Affine2D::translate(-scroll_x, -scroll_y);
                scroll_group.pointer_events = false;
                scroll_group.children = child_buf.drop_hits;
                dhit.children = vec![scroll_group];
            } else {
                dhit.children = child_buf.drop_hits;
            }
            if dhit.hit_shape.is_some() || !dhit.children.is_empty() || dhit.clip.is_some() {
                target.drop_hits.push(dhit);
            }
        }
    }

    fn resolve_drop_target_at(
        &self,
        x: f32,
        y: f32,
        payload_kind: &str,
        source_author_id: &str,
    ) -> (Option<String>, Option<Rect>, bool, bool) {
        let Some(hit_aid) = hit_test_slice_filtered(&self.drop_hit_tree, [x, y], &|id| {
            self.is_hit_author_live(id)
        }) else {
            return (None, None, false, false);
        };
        let Some(inst) = self.instance_id_by_author(&hit_aid) else {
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
                let rect = self
                    .visible_rect(&anc.author_id)
                    .or_else(|| self.screen_rect_for_instance(&anc))
                    .or_else(|| self.layout.rects.get(&anc.author_id).copied());
                return (Some(anc.author_id), rect, is_hole, accepted);
            }
        }
        (None, None, false, false)
    }

    fn swap_in_borrowed_lists(
        &mut self,
        inst_id: &InstanceId,
        props: &mut IndexMap<String, TypedValue>,
    ) -> Vec<BorrowedListRestore> {
        let Some(entries) = self.borrowed_list_props.get(inst_id).cloned() else {
            return Vec::new();
        };
        let (inputs, in_flight) = self.reactive.inputs_and_in_flight_mut();
        borrow_lists_into_props(&entries, inputs, Some(in_flight), props)
    }

    fn swap_out_borrowed_lists(
        &mut self,
        swapped: Vec<BorrowedListRestore>,
        props: &mut IndexMap<String, TypedValue>,
    ) {
        let (inputs, in_flight) = self.reactive.inputs_and_in_flight_mut();
        return_lists_from_props(swapped, inputs, Some(in_flight), props);
    }

    fn swap_in_borrowed_lists_authoritative(
        &mut self,
        inst_id: &InstanceId,
        props: &mut IndexMap<String, TypedValue>,
    ) -> Vec<BorrowedListRestore> {
        let Some(entries) = self.borrowed_list_props.get(inst_id).cloned() else {
            return Vec::new();
        };
        borrow_lists_into_props(&entries, self.reactive.inputs_mut(), None, props)
    }

    fn swap_out_borrowed_lists_authoritative(
        &mut self,
        swapped: Vec<BorrowedListRestore>,
        props: &mut IndexMap<String, TypedValue>,
    ) {
        return_lists_from_props(swapped, self.reactive.inputs_mut(), None, props);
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

    fn resolve_all_props(&mut self) -> Result<bool, UiError> {
        let mut prev_resolved = std::mem::take(&mut self.resolved_props);
        for ((inst_id, prop_k), orig_val) in self.synced_prop_backups.drain(..) {
            let entry = prev_resolved.entry(inst_id).or_default();
            match orig_val {
                Some(v) => {
                    entry.insert(prop_k, v);
                }
                None => {
                    entry.shift_remove(&prop_k);
                }
            }
        }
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
        self.has_resolved_props_snapshot = true;
        Ok(prev_resolved.len() != self.resolved_props.len()
            || layout_relevant_props_changed(&prev_resolved, &self.resolved_props))
    }

    /// Detect whether any non-fixed-box widget borrowing `TypedValue::List` inputs changed its
    /// intrinsic `preferred_size_measured` (zero-clone) or layout-key revision, invalidating
    /// layout generically for both standard and custom widgets without relayouting constant-size
    /// `fill` widgets like high-frequency `Chart`/`TableView`.
    fn check_borrowed_intrinsic_layout_changed(&mut self, measurer: &dyn TextMeasurer) -> bool {
        let mut changed = false;
        let mut next_revs: IndexMap<(InstanceId, String), (String, u64)> = IndexMap::new();
        let mut next_sizes: IndexMap<InstanceId, Option<(f32, f32)>> = IndexMap::new();
        let borrowed_ids: Vec<(InstanceId, Vec<(String, String)>)> = self
            .borrowed_list_props
            .iter()
            .map(|(id, entries)| (id.clone(), entries.clone()))
            .collect();
        let empty = IndexMap::new();
        for (inst_id, entries) in borrowed_ids {
            let fixed_box = self.resolved_props.get(&inst_id).is_some_and(|p| {
                is_explicit_fixed_dim(p.get("width")) && is_explicit_fixed_dim(p.get("height"))
            });
            if fixed_box {
                continue;
            }
            let mut any_rev_changed = false;
            let mut any_layout_key_changed = false;
            for (prop_k, bind_p) in &entries {
                let rev = self.reactive.path_revision(bind_p);
                let prev = self
                    .last_borrowed_list_revs
                    .get(&(inst_id.clone(), prop_k.clone()));
                if prev.map(|(p, r)| (p.as_str(), *r)) != Some((bind_p.as_str(), rev)) {
                    any_rev_changed = true;
                    if LAYOUT_KEYS.contains(&prop_k.as_str()) {
                        any_layout_key_changed = true;
                    }
                }
                next_revs.insert((inst_id.clone(), prop_k.clone()), (bind_p.clone(), rev));
            }
            let prev_size_entry = self.last_borrowed_intrinsic_sizes.get(&inst_id).copied();
            if !any_rev_changed {
                if let Some(sz) = prev_size_entry {
                    next_sizes.insert(inst_id, sz);
                    continue;
                }
            }
            if any_layout_key_changed {
                changed = true;
            }
            let provider = self
                .id_to_node_index
                .get(&inst_id)
                .and_then(|p| node_at_path(&self.active_root, p))
                .and_then(|n| self.widget_registry.get(n.kind.as_str()))
                .cloned();
            let measured = if let Some(prov) = provider {
                let mut props = self
                    .resolved_props
                    .get_mut(&inst_id)
                    .map(std::mem::take)
                    .unwrap_or_default();
                let swapped = self.swap_in_borrowed_lists_authoritative(&inst_id, &mut props);
                let state = self.instances.state(&inst_id).unwrap_or(&empty);
                let sz = prov.preferred_size_measured(&props, state, measurer);
                self.swap_out_borrowed_lists_authoritative(swapped, &mut props);
                if let Some(slot) = self.resolved_props.get_mut(&inst_id) {
                    *slot = props;
                }
                sz
            } else {
                None
            };
            if prev_size_entry != Some(measured) {
                changed = true;
            }
            next_sizes.insert(inst_id, measured);
        }
        for (old_id, old_sz) in &self.last_borrowed_intrinsic_sizes {
            if !next_sizes.contains_key(old_id) {
                let provider = self
                    .id_to_node_index
                    .get(old_id)
                    .and_then(|p| node_at_path(&self.active_root, p))
                    .and_then(|n| self.widget_registry.get(n.kind.as_str()));
                let cur_sz = provider.and_then(|prov| {
                    let props = self.resolved_props.get(old_id).unwrap_or(&empty);
                    let state = self.instances.state(old_id).unwrap_or(&empty);
                    prov.preferred_size_measured(props, state, measurer)
                });
                if cur_sz != *old_sz {
                    changed = true;
                }
            }
        }
        self.last_borrowed_list_revs = next_revs;
        self.last_borrowed_intrinsic_sizes = next_sizes;
        changed
    }

    fn sync_all_widget_props(&mut self) -> bool {
        let mut auto_sized_state_changed = false;
        let entries: Vec<(InstanceId, Vec<usize>)> = self
            .id_to_node_index
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (inst_id, path) in entries {
            // Borrow the node directly without `IrNode::clone()` (avoids quadratic subtree copies).
            let (provider, skipped_by_condition) = {
                let Some(node) = node_at_path(&self.active_root, &path) else {
                    continue;
                };
                let Some(provider) = self.widget_registry.get(node.kind.as_str()).cloned() else {
                    continue;
                };
                let skipped = self.resolved_props.get(&inst_id).is_some_and(|props| {
                    node.condition.is_some()
                        && matches!(props.get("visible"), Some(TypedValue::Bool(false)))
                        && (!node.props.is_empty() || node.bind.is_some())
                        && props.len() == 1
                });
                (provider, skipped)
            };
            let is_auto_sized = self.resolved_props.get(&inst_id).is_some_and(|p| {
                !(is_explicit_fixed_dim(p.get("width")) && is_explicit_fixed_dim(p.get("height")))
            });
            if self.resolved_props.contains_key(&inst_id) && !skipped_by_condition {
                let has_borrowed = self
                    .borrowed_list_props
                    .get(&inst_id)
                    .is_some_and(|v| !v.is_empty());
                if has_borrowed {
                    let mut props = self
                        .resolved_props
                        .get_mut(&inst_id)
                        .map(std::mem::take)
                        .unwrap_or_default();
                    let swapped = self.swap_in_borrowed_lists_authoritative(&inst_id, &mut props);
                    if let Some(st) = self.instances.state_mut(&inst_id) {
                        let before = is_auto_sized.then(|| st.clone());
                        provider.on_props_sync(&props, st);
                        if let Some(prev) = before {
                            if *st != prev {
                                auto_sized_state_changed = true;
                            }
                        }
                    }
                    self.swap_out_borrowed_lists_authoritative(swapped, &mut props);
                    if let Some(slot) = self.resolved_props.get_mut(&inst_id) {
                        *slot = props;
                    }
                } else if let Some(props) = self.resolved_props.get(&inst_id) {
                    if let Some(st) = self.instances.state_mut(&inst_id) {
                        let before = is_auto_sized.then(|| st.clone());
                        provider.on_props_sync(props, st);
                        if let Some(prev) = before {
                            if *st != prev {
                                auto_sized_state_changed = true;
                            }
                        }
                    }
                }
                continue;
            }
            // Node skipped by a false `if` condition (on itself or an ancestor): borrow `active_root`
            // disjointly from `instances`/`reactive` so we never clone `IrNode` subtrees.
            let Some(node) = node_at_path(&self.active_root, &path) else {
                continue;
            };
            let mut synth_props = IndexMap::new();
            let mut hidden_list_entries: Vec<(String, String)> = Vec::new();
            let node_state = self
                .instances
                .state(&inst_id)
                .map(typed_state_to_expr)
                .unwrap_or_default();
            let mut budget = ExecutionBudget::default();
            let use_computed = self.reactive.has_computed();
            let swapped_hidden = {
                let bindings = if use_computed {
                    &mut self.last_bindings
                } else {
                    self.reactive.inputs_mut()
                };
                if let Some(pos) = &node.positional {
                    let pos_key = self
                        .catalog
                        .node_kind(&node.kind)
                        .and_then(|k| k.positional_prop.as_deref())
                        .unwrap_or("text");
                    let shadowed = node.props.contains_key(pos_key)
                        || (pos_key == "value" && node.bind.is_some());
                    if !shadowed {
                        match pos {
                            PropValue::Literal(TypedValue::List(_)) => {}
                            PropValue::Binding(bp) | PropValue::WritableBinding(bp)
                                if matches!(bindings.get(bp), Some(TypedValue::List(_))) =>
                            {
                                hidden_list_entries.push((pos_key.to_string(), bp.clone()));
                            }
                            _ => {
                                if let Ok(Some(tv)) = eval_prop_value(
                                    pos,
                                    &self.template.theme,
                                    bindings,
                                    &node_state,
                                    &mut budget,
                                ) {
                                    if !matches!(tv, TypedValue::List(_)) {
                                        synth_props.insert(pos_key.to_string(), tv);
                                    }
                                }
                            }
                        }
                    }
                }
                for (prop_key, pv) in &node.props {
                    if prop_key == "visible" || (prop_key == "value" && node.bind.is_some()) {
                        continue;
                    }
                    match pv {
                        PropValue::Literal(TypedValue::List(_)) => continue,
                        PropValue::Binding(bp) | PropValue::WritableBinding(bp)
                            if matches!(bindings.get(bp), Some(TypedValue::List(_))) =>
                        {
                            hidden_list_entries.retain(|(k, _)| k != prop_key);
                            hidden_list_entries.push((prop_key.clone(), bp.clone()));
                            continue;
                        }
                        _ => {}
                    }
                    if let Ok(Some(tv)) = eval_prop_value(
                        pv,
                        &self.template.theme,
                        bindings,
                        &node_state,
                        &mut budget,
                    ) {
                        if !matches!(tv, TypedValue::List(_)) {
                            hidden_list_entries.retain(|(k, _)| k != prop_key);
                            synth_props.insert(prop_key.clone(), tv);
                        }
                    }
                }
                if let Some(bind_path) = &node.bind {
                    if matches!(bindings.get(bind_path), Some(TypedValue::List(_))) {
                        hidden_list_entries.retain(|(k, _)| k != "value");
                        hidden_list_entries.push(("value".into(), bind_path.clone()));
                    } else if let Some(tv) = bindings.get(bind_path).cloned() {
                        hidden_list_entries.retain(|(k, _)| k != "value");
                        synth_props.insert("value".into(), tv);
                    }
                }
                borrow_lists_into_props(&hidden_list_entries, bindings, None, &mut synth_props)
            };
            if !synth_props.is_empty() {
                if let Some(st) = self.instances.state_mut(&inst_id) {
                    provider.on_props_sync(&synth_props, st);
                }
            }
            if !swapped_hidden.is_empty() {
                let bindings = if use_computed {
                    &mut self.last_bindings
                } else {
                    self.reactive.inputs_mut()
                };
                return_lists_from_props(swapped_hidden, bindings, None, &mut synth_props);
            }
        }
        auto_sized_state_changed
    }

    fn apply_container_layout_overrides(
        &mut self,
        viewport: Rect,
        measurer: &dyn TextMeasurer,
    ) -> Result<(), UiError> {
        self.hidden_override_nodes.clear();
        let root_clone = self.active_root.clone();
        self.apply_container_layout_overrides_rec(
            &root_clone,
            &mut Vec::new(),
            viewport,
            measurer,
        )?;
        self.reconcile_hidden_overlay_focus();
        Ok(())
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
            if let Some(st) = self.instances.state_mut(&inst_id) {
                st.insert("__layout_x".into(), TypedValue::Float(wx as f64));
                st.insert("__layout_y".into(), TypedValue::Float(wy as f64));
            }
        }

        if !node.children.is_empty() {
            if let Some(provider) = self.widget_registry.get(&node.kind).cloned() {
                if let Some(&rect) = self.layout.rects.get(&inst_id.author_id) {
                    let empty = IndexMap::new();
                    let mut child_ids = Vec::with_capacity(node.children.len());
                    for (ci, ch) in node.children.iter().enumerate() {
                        path.push(ci);
                        let cid = instance_id_for(&self.template.document_id, ch, path);
                        child_ids.push(cid.author_id);
                        path.pop();
                    }
                    let mut borrowed_pool = std::mem::take(self.reactive.inputs_mut());
                    let override_map = {
                        let base_props = self.resolved_props.get(&inst_id).unwrap_or(&empty);
                        let state = self.instances.state(&inst_id).unwrap_or(&empty);
                        if let Some(entries) = self
                            .borrowed_list_props
                            .get(&inst_id)
                            .filter(|v| !v.is_empty())
                        {
                            let mut temp_props = base_props.clone();
                            let swapped = borrow_lists_into_props(
                                entries,
                                &mut borrowed_pool,
                                None,
                                &mut temp_props,
                            );
                            let res = provider.layout_children_override(
                                rect,
                                &temp_props,
                                state,
                                &child_ids,
                            );
                            return_lists_from_props(
                                swapped,
                                &mut borrowed_pool,
                                None,
                                &mut temp_props,
                            );
                            res
                        } else {
                            provider.layout_children_override(rect, base_props, state, &child_ids)
                        }
                    };
                    let mut loop_err: Option<UiError> = None;
                    if let Some(map) = override_map {
                        for (ci, ch) in node.children.iter().enumerate() {
                            path.push(ci);
                            let cid = instance_id_for(&self.template.document_id, ch, path);
                            if let Some(opt_sub) = map.get(&cid.author_id) {
                                match opt_sub {
                                    Some(sub_rect) => {
                                        let sub_ln = self.build_layout_node(
                                            ch,
                                            path,
                                            measurer,
                                            &mut borrowed_pool,
                                        );
                                        match compute_layout(
                                            &sub_ln,
                                            *sub_rect,
                                            &self.layout_registry,
                                            measurer,
                                        ) {
                                            Ok(sub_out) => {
                                                for (k, v) in sub_out.rects {
                                                    self.layout.rects.insert(k, v);
                                                }
                                                // Ensure direct child fills its assigned slot if it was auto-sized
                                                self.layout
                                                    .rects
                                                    .insert(cid.author_id.clone(), *sub_rect);
                                            }
                                            Err(err) => {
                                                path.pop();
                                                loop_err = Some(err);
                                                break;
                                            }
                                        }
                                    }
                                    None => {
                                        self.hidden_override_nodes.insert(cid.author_id.clone());
                                    }
                                }
                            }
                            path.pop();
                        }
                    }
                    *self.reactive.inputs_mut() = borrowed_pool;
                    if let Some(err) = loop_err {
                        return Err(err);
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
                let prop_sx = self
                    .resolved_props
                    .get(&inst_id)
                    .and_then(|p| p.get("scroll_x"))
                    .and_then(TypedValue::as_f64);
                let prop_sy = self
                    .resolved_props
                    .get(&inst_id)
                    .and_then(|p| p.get("scroll_y"))
                    .and_then(TypedValue::as_f64);
                if let Some(st) = self.instances.state_mut(&inst_id) {
                    let prev_max_sy = st
                        .get("__max_scroll_y")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0);
                    let cur_sx = st
                        .get("scroll_x")
                        .and_then(TypedValue::as_f64)
                        .or(prop_sx)
                        .unwrap_or(0.0);
                    let mut cur_sy = st
                        .get("scroll_y")
                        .and_then(TypedValue::as_f64)
                        .or(prop_sy)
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
    match props.get("cols") {
        Some(TypedValue::GridTracks(tracks)) => style.grid_cols = tracks.clone(),
        // `cols=3`: that many columns of equal width.
        Some(TypedValue::Int(n)) => {
            style.grid_cols =
                vec![Length::Fr(1.0); (*n).clamp(1, crate::catalog::MAX_GRID_COLS) as usize];
        }
        _ => {}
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
    "weight",
    "truncate",
    "direction",
    "tabs",
    "options",
    "icon",
    "icon_texture",
    "icon_size",
    "right_icon",
    "right_icon_texture",
    "right_icon_size",
];

fn is_explicit_fixed_dim(v: Option<&TypedValue>) -> bool {
    match v {
        Some(TypedValue::Length(Length::Auto)) | None => false,
        Some(TypedValue::Enum(s) | TypedValue::String(s)) if s == "auto" => false,
        Some(TypedValue::Length(_)) | Some(TypedValue::Float(_)) | Some(TypedValue::Int(_)) => true,
        _ => false,
    }
}

fn layout_relevant_props_changed(
    prev: &IndexMap<InstanceId, IndexMap<String, TypedValue>>,
    next: &IndexMap<InstanceId, IndexMap<String, TypedValue>>,
) -> bool {
    for (id, nprops) in next {
        let Some(pprops) = prev.get(id) else {
            return true;
        };
        let fixed_box = is_explicit_fixed_dim(nprops.get("width"))
            && is_explicit_fixed_dim(nprops.get("height"))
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
    eval_condition_with_fallback(cond, bindings, None, node_state, budget)
}

fn eval_condition_with_fallback(
    cond: &str,
    primary: &IndexMap<String, TypedValue>,
    fallback: Option<&IndexMap<String, TypedValue>>,
    node_state: &IndexMap<String, ExprVal>,
    budget: &mut ExecutionBudget,
) -> Result<bool, UiError> {
    let lookup = |k: &str| primary.get(k).or_else(|| fallback.and_then(|f| f.get(k)));
    let trimmed = cond.trim();
    if let Some(neg) = trimmed.strip_prefix('!') {
        return Ok(!eval_condition_with_fallback(
            neg, primary, fallback, node_state, budget,
        )?);
    }
    if let Some(bpath) = trimmed.strip_prefix('@') {
        return Ok(typed_truthy(lookup(bpath)));
    }
    if let Some(tv) = lookup(trimmed) {
        return Ok(typed_truthy(Some(tv)));
    }
    let ast = parse_expr(trimmed)?;
    let env = build_expr_env_with_fallback(primary, fallback, node_state);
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

fn typed_to_expr_scalar(v: &TypedValue) -> ExprVal {
    match v {
        TypedValue::Bool(b) => ExprVal::Bool(*b),
        TypedValue::Int(i) => ExprVal::Num(*i as f64),
        TypedValue::Float(f) => ExprVal::Num(*f),
        TypedValue::String(s) => ExprVal::Str(s.clone()),
        _ => ExprVal::Str(String::new()),
    }
}

fn build_expr_env(
    bindings: &IndexMap<String, TypedValue>,
    node_state: &IndexMap<String, ExprVal>,
) -> ExprEnv {
    build_expr_env_with_fallback(bindings, None, node_state)
}

fn build_expr_env_with_fallback(
    primary: &IndexMap<String, TypedValue>,
    fallback: Option<&IndexMap<String, TypedValue>>,
    node_state: &IndexMap<String, ExprVal>,
) -> ExprEnv {
    let mut env = ExprEnv::new();
    env.insert("s", ExprVal::Map(node_state.clone()));
    let mut bmap = IndexMap::new();
    if let Some(fb) = fallback {
        for (k, v) in fb {
            if !primary.contains_key(k) {
                bmap.insert(k.clone(), typed_to_expr_scalar(v));
            }
        }
    }
    for (k, v) in primary {
        bmap.insert(k.clone(), typed_to_expr_scalar(v));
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
