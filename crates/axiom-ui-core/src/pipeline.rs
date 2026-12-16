//! Unified Production Retained UI Pipeline (`P1.1`, `GRAM-03`, `INT-02`).
//!
//! Connects a single canonical `CompiledTemplate` (authored via AUL -> `AuthorDocument` ->
//! `compile_document`) through ALL runtime phases without any disconnected secondary runtime:
//!
//! `CompiledTemplate`
//!   -> `InstanceTree::reconcile_with_callbacks` (keyed identity, schema hash, cancel/blur/unmount)
//!   -> `AnimationEngine::step` + `ReactiveGraph::evaluate_all`
//!   -> `resolve_property` cascade (default -> theme -> style -> local -> instance_override -> binding -> states -> animations)
//!   -> `compute_layout` (using registered `LayoutRegistry` algorithms!)
//!   -> `HitNode` tree construction + coordinate-only `hit_test`
//!   -> `dispatch_event` (Capture/Target/Bubble) + `execute_authoring_commands` (atomic bounded VM)
//!   -> `DisplayList` emission (generic primitives + registered `WidgetPaintProvider` extensions).

use crate::animation::AnimationEngine;
use crate::behavior::{
    execute_authoring_commands, typed_state_to_expr, CommandPermissions, ExecutionBudget,
};
use crate::catalog::Catalog;
use crate::display_list::{DisplayCmd, DisplayList, PaintFill, StrokeStyle, TextAlign};
use crate::expr::{eval_expr_budgeted, parse_expr, ExprEnv, ExprVal};
use crate::hit::{hit_test, HitNode};
use crate::ir::{CompiledTemplate, InteractionState, IrNode, PropValue};
use crate::layout::{
    compute_layout, AlignItems, Anchor, JustifyContent, LayoutNode, LayoutOutput, LayoutRegistry,
    LayoutStyle, TextMeasurer,
};
use crate::runtime::{
    dispatch_event_on_surface, resolve_property, CascadeInput, EventPhase, HostWriteCommand,
    InstanceId, InstanceSpec, InstanceTree, LifecycleEvent, ReactiveGraph,
};
use crate::types::{
    ActionRef, Color, ColorProfile, Insets, Length, Rect, Shape, TypedValue, UiError,
};
use indexmap::{IndexMap, IndexSet};
use std::sync::Arc;

/// Extension hook allowing new custom widgets registered in `Catalog` (e.g. `CurveEditor`,
/// `RadialColorPicker`, `RotaryDial`) to emit pure `DisplayCmd`s and custom hit shapes through
/// the unified pipeline without adding widget-name switches to core or renderer (`GRAM-03`, `INT-02`).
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

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    );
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
}

/// Result returned from a single coordinate-only pointer interaction through `UnifiedUiEngine`.
#[derive(Debug, Clone, Default)]
pub struct FrameInputOutcome {
    pub hit_author_id: Option<String>,
    pub effective_target: Option<InstanceId>,
    pub emitted_actions: Vec<ActionRef>,
    pub write_proposals: Vec<HostWriteCommand>,
    pub dispatch_trace: Vec<(EventPhase, InstanceId)>,
}

/// One unified retained UI runtime driven strictly by canonical `CompiledTemplate`s (`P1.1`).
pub struct UnifiedUiEngine {
    pub catalog: Catalog,
    pub layout_registry: LayoutRegistry,
    pub widget_registry: WidgetPaintRegistry,
    pub template: CompiledTemplate,
    pub instances: InstanceTree,
    pub reactive: ReactiveGraph,
    pub animations: AnimationEngine,
    pub permissions: CommandPermissions,
    pub instance_overrides: IndexMap<String, IndexMap<String, PropValue>>,
    pub hovered: IndexSet<InstanceId>,
    pub pressed: IndexSet<InstanceId>,
    pub resolved_props: IndexMap<InstanceId, IndexMap<String, TypedValue>>,
    pub layout: LayoutOutput,
    pub hit_tree: Vec<HitNode>,
    pub last_lifecycle: Vec<LifecycleEvent>,
    id_to_node_index: IndexMap<InstanceId, Vec<usize>>,
}

impl UnifiedUiEngine {
    pub fn new(
        template: CompiledTemplate,
        catalog: Catalog,
        layout_registry: LayoutRegistry,
        widget_registry: WidgetPaintRegistry,
    ) -> Result<Self, UiError> {
        let mut eng = Self {
            catalog,
            layout_registry,
            widget_registry,
            template,
            instances: InstanceTree::new(),
            reactive: ReactiveGraph::new(),
            animations: AnimationEngine::new(),
            permissions: CommandPermissions::default(),
            instance_overrides: IndexMap::new(),
            hovered: IndexSet::new(),
            pressed: IndexSet::new(),
            resolved_props: IndexMap::new(),
            layout: LayoutOutput::default(),
            hit_tree: Vec::new(),
            last_lifecycle: Vec::new(),
            id_to_node_index: IndexMap::new(),
        };
        eng.sync_template_reconcile()?;
        Ok(eng)
    }

    /// Replace the compiled template (e.g. after transactional patch or hot reload) and reconcile
    /// keyed instances atomically (`LIFE-01`, `LIFE-02`, `P1.1`).
    pub fn update_template(
        &mut self,
        next: CompiledTemplate,
    ) -> Result<Vec<LifecycleEvent>, UiError> {
        self.template = next;
        self.sync_template_reconcile()
    }

    fn sync_template_reconcile(&mut self) -> Result<Vec<LifecycleEvent>, UiError> {
        let mut id_map = IndexMap::new();
        let spec = build_instance_spec(
            &self.template.document_id,
            &self.template.root,
            &mut Vec::new(),
            &mut id_map,
        );
        let events = self.instances.reconcile(&spec)?;
        // Clean up animations & hover/pressed for unmounted nodes
        for ev in &events {
            if let LifecycleEvent::Unmount { id } = ev {
                self.animations.on_unmount(&id.author_id);
                self.hovered.shift_remove(id);
                self.pressed.shift_remove(id);
            }
        }
        self.id_to_node_index = id_map;
        self.last_lifecycle = events.clone();
        Ok(events)
    }

    /// Resolve reactive bindings, animation overlays, property cascade, layout, hit tree, and
    /// backend-neutral `DisplayList` in one deterministic frame pass (`P1.1`).
    pub fn resolve_frame(
        &mut self,
        viewport: Rect,
        ui_unscaled_dt_ms: f64,
        game_sim_dt_ms: f64,
        color_profile: ColorProfile,
        measurer: &dyn TextMeasurer,
    ) -> Result<DisplayList, UiError> {
        self.animations.step(ui_unscaled_dt_ms, game_sim_dt_ms);
        let binding_vals = self.reactive.evaluate_all()?;

        self.resolved_props.clear();
        let mut budget = ExecutionBudget::default();
        self.resolve_node_recursive(
            &self.template.root.clone(),
            &mut Vec::new(),
            &binding_vals,
            &mut budget,
        )?;

        let layout_root = self.build_layout_node(&self.template.root, &mut Vec::new());
        self.layout = compute_layout(&layout_root, viewport, &self.layout_registry, measurer)?;

        // Build paint-ordered HitNode tree & DisplayList from the SAME resolved properties & layout!
        let mut dl = DisplayList::new(viewport.w, viewport.h, color_profile);
        let mut hit_nodes = Vec::new();
        self.emit_node_paint_and_hit(
            &self.template.root,
            &mut Vec::new(),
            &mut dl.commands,
            &mut hit_nodes,
        );
        self.hit_tree = hit_nodes;
        dl.validate()?;
        Ok(dl)
    }

    /// Coordinate-only pointer event entry point (`P1.1`):
    /// NEVER trusts a caller-provided hit target ID; uses active surface capture or `hit_test(x, y)`.
    pub fn pointer_event(
        &mut self,
        surface_id: u64,
        pointer_id: u32,
        kind: &str,
        x: f32,
        y: f32,
    ) -> Result<FrameInputOutcome, UiError> {
        let mut outcome = FrameInputOutcome::default();

        // 1. Determine target via surface capture or coordinate-only hit_test!
        let hit_id = if let Some(owner) = self.instances.capture_owner(surface_id, pointer_id) {
            Some(owner.clone())
        } else {
            let mut root_hit = HitNode::new("__hit_root");
            root_hit.children = self.hit_tree.clone();
            hit_test(&root_hit, [x, y]).map(|aid| {
                self.id_to_node_index
                    .keys()
                    .find(|id| id.author_id == aid)
                    .cloned()
                    .unwrap_or_else(|| InstanceId::simple(aid))
            })
        };

        let Some(target) = hit_id else {
            if kind == "pointermove" {
                self.hovered.clear();
            } else if kind == "pointerup" || kind == "pointercancel" {
                self.pressed.clear();
                self.instances
                    .release_capture_on_surface(surface_id, pointer_id);
            }
            return Ok(outcome);
        };

        outcome.hit_author_id = Some(target.author_id.clone());
        outcome.effective_target = Some(target.clone());

        // Update interaction states
        match kind {
            "pointermove" => {
                self.hovered.clear();
                self.hovered.insert(target.clone());
            }
            "pointerdown" => {
                self.pressed.insert(target.clone());
                let _ = self.instances.set_focus(Some(target.clone()));
            }
            "pointerup" => {
                self.pressed.shift_remove(&target);
            }
            "pointercancel" => {
                self.pressed.shift_remove(&target);
                self.instances
                    .release_capture_on_surface(surface_id, pointer_id);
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

        // 3. Execute authored handlers & node actions via unified bounded BehaviorCmd interpreter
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

        // Snapshot instances + reactive proposals before running ALL handlers in this event
        // so any rejection in a later handler rolls back earlier handler effects atomically (`P1.7`).
        let snapshot_instances = self.instances.clone();
        let mut staged_actions = Vec::new();
        let mut staged_writes: Vec<(String, TypedValue)> = Vec::new();

        for inst_id in visited_targets {
            let Some(path) = self.id_to_node_index.get(&inst_id).cloned() else {
                continue;
            };
            let Some(ir_node) = node_at_path(&self.template.root, &path).cloned() else {
                continue;
            };
            if kind == "pointerup" {
                if let Some(act) = &ir_node.action {
                    staged_actions.push(act.clone());
                }
            }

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

            if !cmds.is_empty() {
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

        // All handlers succeeded -> publish actions & validated host write proposals atomically
        outcome.emitted_actions.extend(staged_actions);
        for (path, tv) in staged_writes {
            let _ = self.reactive.request_write(&path, tv);
        }

        if kind == "pointerup" {
            self.instances
                .release_capture_on_surface(surface_id, pointer_id);
        }

        outcome.write_proposals = self.reactive.commit_writes();
        Ok(outcome)
    }

    fn resolve_node_recursive(
        &mut self,
        node: &IrNode,
        path: &mut Vec<usize>,
        bindings: &IndexMap<String, TypedValue>,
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

        // Resolve positional prop (e.g. Button/Text label)
        if let Some(pos) = &node.positional {
            let pos_key = self
                .catalog
                .node_kind(&node.kind)
                .and_then(|k| k.positional_prop.as_deref())
                .unwrap_or("text");
            if let Some(tv) = eval_prop_value(pos, bindings, &node_state, budget)? {
                resolved.insert(pos_key.to_string(), tv);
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

        for k in keys {
            let mut input = CascadeInput {
                disabled,
                ..CascadeInput::default()
            };
            if let Some(spec) = self.catalog.property(&k) {
                input.defaults.insert(k.clone(), spec.default.clone());
            }
            if let Some(pv) = node.props.get(&k) {
                if let Some(tv) = eval_prop_value(pv, bindings, &node_state, budget)? {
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
                if let Some(tv) = eval_prop_value(ov, bindings, &node_state, budget)? {
                    input.instance_override.insert(k.clone(), tv);
                }
            }
            for sr in &node.states {
                let active = match sr.state {
                    InteractionState::Normal => true,
                    InteractionState::Selected => false,
                    InteractionState::Hover => is_hovered,
                    InteractionState::Focus => is_focused,
                    InteractionState::Pressed => is_pressed,
                    InteractionState::Disabled => disabled,
                };
                if active {
                    if let Some(pv) = sr.props.get(&k) {
                        if let Some(tv) = eval_prop_value(pv, bindings, &node_state, budget)? {
                            let mut sm = IndexMap::new();
                            sm.insert(k.clone(), tv);
                            input.active_states.push((sr.state, sm));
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
            self.resolve_node_recursive(ch, path, bindings, budget)?;
            path.pop();
        }
        Ok(())
    }

    fn build_layout_node(&self, node: &IrNode, path: &mut Vec<usize>) -> LayoutNode {
        let inst_id = instance_id_for(&self.template.document_id, node, path);
        let props = self.resolved_props.get(&inst_id);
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
        let mut children = Vec::with_capacity(node.children.len());
        for (i, c) in node.children.iter().enumerate() {
            path.push(i);
            children.push(self.build_layout_node(c, path));
            path.pop();
        }
        LayoutNode {
            id: inst_id.author_id,
            style,
            intrinsic_size: None,
            text,
            children,
        }
    }

    fn emit_node_paint_and_hit(
        &self,
        node: &IrNode,
        path: &mut Vec<usize>,
        cmds: &mut Vec<DisplayCmd>,
        hits: &mut Vec<HitNode>,
    ) {
        let inst_id = instance_id_for(&self.template.document_id, node, path);
        if self.instances.is_node_effectively_hidden(&inst_id) {
            return;
        }
        let Some(&rect) = self.layout.rects.get(&inst_id.author_id) else {
            return;
        };
        let empty = IndexMap::new();
        let props = self.resolved_props.get(&inst_id).unwrap_or(&empty);
        let state = self.instances.state(&inst_id).unwrap_or(&empty);

        if let Some(provider) = self.widget_registry.get(&node.kind) {
            let hit_shape = provider.hit_shape(rect, props);
            hits.push(HitNode::new(inst_id.author_id.clone()).with_shape(hit_shape));
            provider.emit_display_cmds(rect, props, state, cmds);
        } else {
            let radius = props
                .get("radius")
                .and_then(|v| match v {
                    TypedValue::Length(Length::Px(r)) => Some(*r),
                    TypedValue::Float(r) => Some(*r as f32),
                    _ => None,
                })
                .unwrap_or(0.0);
            let opacity = props
                .get("opacity")
                .and_then(TypedValue::as_f64)
                .unwrap_or(1.0)
                .clamp(0.0, 1.0) as f32;
            let bg = props.get("background").and_then(|v| match v {
                TypedValue::Color(c) => Some(PaintFill::Solid(Color::rgba(
                    c.r,
                    c.g,
                    c.b,
                    ((c.a as f32) * opacity).round() as u8,
                ))),
                TypedValue::Gradient(g) => Some(PaintFill::LinearGradient {
                    rect,
                    gradient: g.clone(),
                }),
                _ => None,
            });
            let stroke = props.get("border_color").and_then(|v| match v {
                TypedValue::Color(c) => {
                    let w = props
                        .get("border_width")
                        .and_then(|bw| match bw {
                            TypedValue::Length(Length::Px(px)) => Some(*px),
                            TypedValue::Float(f) => Some(*f as f32),
                            _ => None,
                        })
                        .unwrap_or(1.0);
                    Some(StrokeStyle {
                        color: *c,
                        width: w,
                    })
                }
                _ => None,
            });

            if bg.is_some() || stroke.is_some() {
                cmds.push(DisplayCmd::DrawGeometry {
                    shape: Shape::Rect {
                        x: rect.x,
                        y: rect.y,
                        w: rect.w,
                        h: rect.h,
                        radius,
                    },
                    fill: bg,
                    stroke,
                    shadow: None,
                    antialias: true,
                });
            }

            if let Some(TypedValue::String(label)) = props.get("text") {
                if !label.is_empty() {
                    let size = props
                        .get("font_size")
                        .and_then(|v| match v {
                            TypedValue::Length(Length::Px(px)) => Some(*px),
                            TypedValue::Float(f) => Some(*f as f32),
                            _ => None,
                        })
                        .unwrap_or(14.0);
                    let color = props
                        .get("color")
                        .and_then(|v| match v {
                            TypedValue::Color(c) => Some(*c),
                            _ => None,
                        })
                        .unwrap_or(Color::rgba(232, 236, 244, 255));
                    cmds.push(DisplayCmd::DrawGlyphRun {
                        font_family: "sans".into(),
                        text: label.clone(),
                        x: rect.x + 8.0,
                        y: rect.y + (rect.h + size * 0.72) * 0.5,
                        size,
                        weight: 500,
                        color,
                        align: TextAlign::Left,
                        max_width: Some((rect.w - 16.0).max(8.0)),
                        glyphs: Vec::new(),
                    });
                }
            }

            let interactive = node.action.is_some()
                || !node.handlers.is_empty()
                || !node.behaviors.is_empty()
                || node.bind.is_some()
                || node.flags.iter().any(|f| f == "hit" || f == "focus");
            if interactive {
                hits.push(
                    HitNode::new(inst_id.author_id.clone()).with_shape(Shape::Rect {
                        x: rect.x,
                        y: rect.y,
                        w: rect.w,
                        h: rect.h,
                        radius,
                    }),
                );
            }
        }

        for (i, ch) in node.children.iter().enumerate() {
            path.push(i);
            self.emit_node_paint_and_hit(ch, path, cmds, hits);
            path.pop();
        }
    }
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
    if let Some(TypedValue::Length(l)) = props.get("width") {
        style.width = *l;
    }
    if let Some(TypedValue::Length(l)) = props.get("height") {
        style.height = *l;
    }
    if let Some(TypedValue::Length(Length::Px(v))) = props.get("min_width") {
        style.min_width = *v;
    }
    if let Some(TypedValue::Length(Length::Px(v))) = props.get("max_width") {
        style.max_width = *v;
    }
    if let Some(TypedValue::Length(Length::Px(v))) = props.get("min_height") {
        style.min_height = *v;
    }
    if let Some(TypedValue::Length(Length::Px(v))) = props.get("max_height") {
        style.max_height = *v;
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
        let size = props
            .get("font_size")
            .and_then(TypedValue::as_f64)
            .unwrap_or(14.0) as f32;
        *text = Some((s.clone(), "sans".into(), size));
    }
}

fn instance_id_for(doc_id: &str, node: &IrNode, path: &[usize]) -> InstanceId {
    let author_id = node.id.clone().unwrap_or_else(|| {
        if path.is_empty() {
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
) -> InstanceSpec {
    let id = instance_id_for(doc_id, node, path);
    id_map.insert(id.clone(), path.clone());
    let mut spec = InstanceSpec::new(id, &node.kind);
    spec.hidden = node.flags.iter().any(|f| f == "hidden")
        || matches!(
            node.props.get("visible"),
            Some(PropValue::Literal(TypedValue::Bool(false)))
        );
    for (i, c) in node.children.iter().enumerate() {
        path.push(i);
        spec.children
            .push(build_instance_spec(doc_id, c, path, id_map));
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

fn eval_prop_value(
    pv: &PropValue,
    bindings: &IndexMap<String, TypedValue>,
    node_state: &IndexMap<String, ExprVal>,
    budget: &mut ExecutionBudget,
) -> Result<Option<TypedValue>, UiError> {
    match pv {
        PropValue::Literal(tv) => Ok(Some(tv.clone())),
        PropValue::Binding(p) | PropValue::WritableBinding(p) => Ok(bindings.get(p).cloned()),
        PropValue::ThemeToken(tok) => Ok(Some(resolve_standard_theme_token(tok))),
        PropValue::Expr(src) => {
            let ast = parse_expr(src)?;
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
            let ev = eval_expr_budgeted(&ast, &env, &mut budget.remaining_expr_ops)?;
            Ok(Some(expr_val_to_typed(&ev)))
        }
    }
}

fn resolve_standard_theme_token(tok: &str) -> TypedValue {
    match tok {
        "accent" | "accent.primary" => TypedValue::Color(Color::rgb(85, 145, 207)),
        "accentHover" => TypedValue::Color(Color::rgb(110, 170, 232)),
        "bg" | "bg.canvas" => TypedValue::Color(Color::rgb(20, 23, 29)),
        "bg.panel" | "surface" | "panel" => TypedValue::Color(Color::rgb(30, 34, 42)),
        "border" => TypedValue::Color(Color::rgb(57, 64, 77)),
        "text" | "text.primary" => TypedValue::Color(Color::rgb(226, 230, 239)),
        "muted" | "text.muted" => TypedValue::Color(Color::rgb(154, 165, 184)),
        _ => TypedValue::Color(Color::rgb(120, 140, 170)),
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
