//! Unified Composable Widget & Bounded Behavior Runtime (`BEH-01`, `BEH-02`, `GRAM-03`).
//!
//! Compiles declarative widgets and reusable behaviors (including v0.4 `widgets.aul` syntax)
//! into a single bounded typed VM with:
//! - No `eval` (pure whitelisted `expr.rs`)
//! - Per-behavior-instance private state
//! - Explicit command permission boundary & execution budgets
//! - Atomic draft -> type/finite check -> derived geometry check -> commit (or full rollback)
//! - Backend-neutral `DisplayList` output (renderer never switches on widget names).

use crate::display_list::{DisplayCmd, DisplayList, PaintFill, StrokeStyle, TextAlign};
use crate::expr::{eval_expr, eval_expr_budgeted, parse_expr, ExprAst, ExprEnv, ExprVal};
use crate::ir::BehaviorCmd;
use crate::types::{ActionRef, Color, ColorProfile, Shape, TypedValue, UiError};
use indexmap::{IndexMap, IndexSet};
use std::collections::HashSet;

pub const MAX_REPEAT_COUNT: usize = 1000;
pub const MAX_PRIMITIVES_PER_FRAME: usize = 2048;
pub const MAX_AGGREGATE_EXPR_OPS: usize = 16_384;
pub const MAX_COMMANDS_PER_DISPATCH: usize = 256;

/// Shared aggregate work budget across nested `repeat` expansion, expression evaluation,
/// and command preparation (`P1.7`).
#[derive(Debug, Clone, Copy)]
pub struct ExecutionBudget {
    pub remaining_primitives: usize,
    pub remaining_expr_ops: usize,
}

impl Default for ExecutionBudget {
    fn default() -> Self {
        Self {
            remaining_primitives: MAX_PRIMITIVES_PER_FRAME,
            remaining_expr_ops: MAX_AGGREGATE_EXPR_OPS,
        }
    }
}

/// Explicit permission boundary for executing authoring IR `BehaviorCmd`s (`BEH-02`, `P1.7`).
///
/// Use `"*"` in `allowed_emit_actions` / `allowed_state_writes` (or the helper methods below) to
/// authorize wildcard commands when a host installs a catch-all command dispatcher (`G-70`).
#[derive(Debug, Clone, Default)]
pub struct CommandPermissions {
    pub allowed_state_writes: IndexSet<String>,
    pub allowed_emit_actions: IndexSet<String>,
    pub allow_capture_control: bool,
}

impl CommandPermissions {
    pub fn allow_emit(&mut self, action: impl Into<String>) -> &mut Self {
        self.allowed_emit_actions.insert(action.into());
        self
    }

    pub fn allow_all_emits(&mut self) -> &mut Self {
        self.allowed_emit_actions.insert("*".into());
        self
    }

    pub fn allows_emit(&self, action: &str) -> bool {
        self.allowed_emit_actions.contains("*") || self.allowed_emit_actions.contains(action)
    }

    pub fn allow_state_write(&mut self, target: impl Into<String>) -> &mut Self {
        self.allowed_state_writes.insert(target.into());
        self
    }

    pub fn allows_state_write(&self, target: &str) -> bool {
        self.allowed_state_writes.contains("*") || self.allowed_state_writes.contains(target)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BehaviorDispatchOutcome {
    pub emitted_actions: Vec<ActionRef>,
    pub capture_requested: Option<bool>,
}

/// Unified bounded transactional interpreter for authoring IR `BehaviorCmd`s (`BEH-02`, `P1.7`).
/// Drafts state writes, capture transitions, and typed action proposals, validating ALL permissions,
/// types, finite numbers, and aggregate op budget before committing atomically (or rolling back).
pub fn execute_authoring_commands(
    cmds: &[BehaviorCmd],
    state: &mut IndexMap<String, ExprVal>,
    capture_held: &mut bool,
    env_base: &ExprEnv,
    permissions: &CommandPermissions,
    budget: &mut ExecutionBudget,
) -> Result<BehaviorDispatchOutcome, UiError> {
    if cmds.len() > MAX_COMMANDS_PER_DISPATCH {
        return Err(UiError::code(
            "command_budget",
            format!("command list exceeded limit {MAX_COMMANDS_PER_DISPATCH}"),
        ));
    }
    let mut draft_state = state.clone();
    let mut draft_capture = *capture_held;
    let mut capture_changed: Option<bool> = None;
    let mut emitted_actions = Vec::new();

    for cmd in cmds {
        match cmd {
            BehaviorCmd::Set { target, expr } => {
                if !permissions.allows_state_write(target) {
                    return Err(UiError::code(
                        "permission_denied",
                        format!("command write to '{target}' is not permitted"),
                    ));
                }
                let ast = parse_expr(expr)?;
                let mut env = env_base.clone();
                env.insert("s", ExprVal::Map(draft_state.clone()));
                let val = eval_expr_budgeted(&ast, &env, &mut budget.remaining_expr_ops)?;
                validate_scalar(&val)?;
                if let Some(existing) = draft_state.get(target) {
                    if !existing.is_same_scalar_kind(&val) {
                        return Err(UiError::code(
                            "type_mismatch",
                            format!("state type mismatch on '{target}'"),
                        ));
                    }
                }
                draft_state.insert(target.clone(), val);
            }
            BehaviorCmd::Emit { action } => {
                if !permissions.allows_emit(&action.name) {
                    return Err(UiError::code(
                        "permission_denied",
                        format!("emitting action '{}' is not permitted", action.name),
                    ));
                }
                emitted_actions.push(action.clone());
            }
            BehaviorCmd::RequestCapture => {
                if !permissions.allow_capture_control {
                    return Err(UiError::code(
                        "permission_denied",
                        "request_capture is not permitted",
                    ));
                }
                draft_capture = true;
                capture_changed = Some(true);
            }
            BehaviorCmd::ReleaseCapture => {
                if !permissions.allow_capture_control {
                    return Err(UiError::code(
                        "permission_denied",
                        "release_capture is not permitted",
                    ));
                }
                draft_capture = false;
                capture_changed = Some(false);
            }
        }
    }

    *state = draft_state;
    *capture_held = draft_capture;
    Ok(BehaviorDispatchOutcome {
        emitted_actions,
        capture_requested: capture_changed,
    })
}

/// Convert `TypedValue` map into `ExprVal` map for unified pipeline invocation.
pub fn typed_state_to_expr(map: &IndexMap<String, TypedValue>) -> IndexMap<String, ExprVal> {
    let mut out = IndexMap::with_capacity(map.len());
    for (k, v) in map {
        let ev = match v {
            TypedValue::Bool(b) => ExprVal::Bool(*b),
            TypedValue::Int(i) => ExprVal::Num(*i as f64),
            TypedValue::Float(f) => ExprVal::Num(*f),
            TypedValue::String(s) => ExprVal::Str(s.clone()),
            _ => ExprVal::Str(String::new()),
        };
        out.insert(k.clone(), ev);
    }
    out
}

#[derive(Debug, Clone)]
pub struct BehaviorCommand {
    pub target: String,
    pub expr: ExprAst,
}

#[derive(Debug, Clone)]
pub struct CompiledBehavior {
    pub name: String,
    pub args: Vec<String>,
    pub private_state: IndexMap<String, ExprVal>,
    pub handlers: IndexMap<String, Vec<BehaviorCommand>>,
}

#[derive(Debug, Clone)]
pub struct CompiledBehaviorUse {
    pub name: String,
    pub fields: IndexMap<String, String>,
    pub value_exprs: IndexMap<String, ExprAst>,
}

#[derive(Debug, Clone)]
pub enum WidgetNodeDef {
    Repeat {
        var: String,
        count: ExprAst,
        children: Vec<WidgetNodeDef>,
    },
    Primitive {
        prim: String,
        id: String,
        props: IndexMap<String, ExprAst>,
        uses: Vec<CompiledBehaviorUse>,
        handlers: IndexMap<String, Vec<BehaviorCommand>>,
    },
}

#[derive(Debug, Clone)]
pub struct CompiledWidgetDef {
    pub name: String,
    pub width: f32,
    pub height: f32,
    pub initial_state: IndexMap<String, ExprVal>,
    pub nodes: Vec<WidgetNodeDef>,
}

/// Extensible widget & behavior registry (`GRAM-03`).
#[derive(Debug, Clone, Default)]
pub struct ComposableProgram {
    pub behaviors: IndexMap<String, CompiledBehavior>,
    pub widgets: IndexMap<String, CompiledWidgetDef>,
}

impl ComposableProgram {
    pub fn compile(src: &str) -> Result<Self, UiError> {
        let mut prog = Self::default();
        prog.register_from_source(src)?;
        Ok(prog)
    }

    /// Dynamically register new behaviors and widgets without modifying parser or renderer (`GRAM-03`).
    pub fn register_from_source(&mut self, src: &str) -> Result<(), UiError> {
        let lines = parse_indented(src)?;
        let mut new_behaviors = self.behaviors.clone();
        let mut new_widgets = self.widgets.clone();

        for top in &lines {
            let toks = split_line(&top.text)?;
            if toks.len() < 2 {
                return Err(UiError::code(
                    "syntax_error",
                    format!("bad declaration '{}'", top.text),
                ));
            }
            let kind = toks[0].as_str();
            let name = &toks[1];
            if !valid_name(name) {
                return Err(UiError::code(
                    "invalid_name",
                    format!("invalid name '{name}'"),
                ));
            }
            if kind == "behavior" {
                if new_behaviors.contains_key(name) {
                    return Err(UiError::code(
                        "duplicate_behavior",
                        format!("duplicate behavior '{name}'"),
                    ));
                }
                let args = toks[2..].to_vec();
                let mut private_state = IndexMap::new();
                let mut handler_lines = Vec::new();
                for c in &top.children {
                    if let Some(rest) = c.text.strip_prefix("state ") {
                        if !c.children.is_empty() {
                            return Err(UiError::code("syntax_error", "state must be leaf"));
                        }
                        for (k, ast) in parse_prop_exprs(&split_line(rest)?)? {
                            let val = eval_expr(&ast, &ExprEnv::new())?;
                            validate_scalar(&val)?;
                            if private_state.insert(k.clone(), val).is_some() {
                                return Err(UiError::code(
                                    "duplicate_state",
                                    format!("duplicate private state '{k}'"),
                                ));
                            }
                        }
                    } else {
                        handler_lines.push(c.clone());
                    }
                }
                let handlers = parse_handlers(&handler_lines)?;
                new_behaviors.insert(
                    name.clone(),
                    CompiledBehavior {
                        name: name.clone(),
                        args,
                        private_state,
                        handlers,
                    },
                );
            } else if kind == "widget" {
                if new_widgets.contains_key(name) || toks.len() != 4 {
                    return Err(UiError::code(
                        "syntax_error",
                        format!("expected 'widget <Name> <w> <h>:', got '{}'", top.text),
                    ));
                }
                let w: f32 = toks[2]
                    .parse()
                    .map_err(|_| UiError::code("invalid_dimensions", "bad widget width"))?;
                let h: f32 = toks[3]
                    .parse()
                    .map_err(|_| UiError::code("invalid_dimensions", "bad widget height"))?;
                if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
                    return Err(UiError::code(
                        "invalid_dimensions",
                        "dimensions must be > 0",
                    ));
                }
                let mut initial_state = IndexMap::new();
                let mut node_lines = Vec::new();
                for c in &top.children {
                    if let Some(rest) = c.text.strip_prefix("state ") {
                        if !c.children.is_empty() {
                            return Err(UiError::code("syntax_error", "state must be leaf"));
                        }
                        for (k, ast) in parse_prop_exprs(&split_line(rest)?)? {
                            let val = eval_expr(&ast, &ExprEnv::new())?;
                            validate_scalar(&val)?;
                            if initial_state.insert(k.clone(), val).is_some() {
                                return Err(UiError::code(
                                    "duplicate_state",
                                    format!("duplicate state '{k}'"),
                                ));
                            }
                        }
                    } else {
                        node_lines.push(c.clone());
                    }
                }
                let nodes = parse_widget_nodes(&node_lines)?;
                new_widgets.insert(
                    name.clone(),
                    CompiledWidgetDef {
                        name: name.clone(),
                        width: w,
                        height: h,
                        initial_state,
                        nodes,
                    },
                );
            } else {
                return Err(UiError::code(
                    "syntax_error",
                    format!("expected 'behavior' or 'widget', got '{kind}'"),
                ));
            }
        }

        // Cross-validate all widgets against all behaviors atomically
        for w in new_widgets.values_mut() {
            validate_widget_nodes(&mut w.nodes, &w.initial_state, &new_behaviors)?;
        }

        self.behaviors = new_behaviors;
        self.widgets = new_widgets;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedPrimitive {
    pub id: String,
    pub prim: String,
    pub props: IndexMap<String, ExprVal>,
    pub locals: IndexMap<String, ExprVal>,
    pub hit: bool,
    pub focusable: bool,
    pub label: Option<String>,
}

#[derive(Debug, Clone)]
struct ActiveGesture {
    id: String,
    pointer_id: u32,
    start_x: f32,
    start_y: f32,
    dragging: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DispatchTrace {
    pub id: String,
    pub event: String,
    pub state: IndexMap<String, ExprVal>,
}

type NodeDefEntry = (
    Vec<CompiledBehaviorUse>,
    IndexMap<String, Vec<BehaviorCommand>>,
);

/// Composable widget runtime executing bounded behaviors & emitting validated `DisplayList`s.
#[derive(Debug, Clone)]
pub struct ComposableRuntime {
    program: ComposableProgram,
    widget_name: String,
    pub state: IndexMap<String, ExprVal>,
    /// Private state isolated per `(node_id, behavior_index)` instance (`BEH-02`).
    pub behavior_private_state: IndexMap<String, IndexMap<String, ExprVal>>,
    /// Explicit writable-state allowlist (empty = all declared widget states permitted).
    pub allowed_writes: Option<IndexSet<String>>,
    pub focus: Option<String>,
    active: Option<ActiveGesture>,
    pub nodes: IndexMap<String, ResolvedPrimitive>,
    node_defs: IndexMap<String, NodeDefEntry>,
    pub trace: Vec<DispatchTrace>,
}

impl ComposableRuntime {
    pub fn new(program: ComposableProgram, widget_name: &str) -> Result<Self, UiError> {
        let def = program.widgets.get(widget_name).ok_or_else(|| {
            UiError::code("unknown_widget", format!("unknown widget '{widget_name}'"))
        })?;
        let state = def.initial_state.clone();
        let mut rt = Self {
            program,
            widget_name: widget_name.to_string(),
            state,
            behavior_private_state: IndexMap::new(),
            allowed_writes: None,
            focus: None,
            active: None,
            nodes: IndexMap::new(),
            node_defs: IndexMap::new(),
            trace: Vec::new(),
        };
        rt.rebuild_frame()?;
        Ok(rt)
    }

    pub fn def(&self) -> &CompiledWidgetDef {
        self.program.widgets.get(&self.widget_name).unwrap()
    }

    pub fn has_active_gesture(&self) -> bool {
        self.active.is_some()
    }

    pub fn rebuild_frame(&mut self) -> Result<Vec<ResolvedPrimitive>, UiError> {
        let def = self.def().clone();
        let mut out = Vec::new();
        let mut defs_map = IndexMap::new();
        let mut seen = HashSet::new();
        let mut budget = ExecutionBudget::default();

        #[allow(clippy::too_many_arguments)]
        fn visit(
            nodes: &[WidgetNodeDef],
            state: &IndexMap<String, ExprVal>,
            locals: &IndexMap<String, ExprVal>,
            suffix: &str,
            out: &mut Vec<ResolvedPrimitive>,
            defs_map: &mut IndexMap<String, NodeDefEntry>,
            seen: &mut HashSet<String>,
            priv_state: &mut IndexMap<String, IndexMap<String, ExprVal>>,
            behaviors: &IndexMap<String, CompiledBehavior>,
            budget: &mut ExecutionBudget,
        ) -> Result<(), UiError> {
            for n in nodes {
                let mut env = ExprEnv::new();
                env.insert("s", ExprVal::Map(state.clone()));
                for (k, v) in locals {
                    env.insert(k.clone(), v.clone());
                }
                match n {
                    WidgetNodeDef::Repeat {
                        var,
                        count,
                        children,
                    } => {
                        let cnt_f =
                            eval_expr_budgeted(count, &env, &mut budget.remaining_expr_ops)?
                                .as_num()?;
                        if cnt_f < 0.0
                            || cnt_f.fract() != 0.0
                            || (cnt_f as usize) > MAX_REPEAT_COUNT
                        {
                            return Err(UiError::code(
                                "invalid_repeat",
                                format!("repeat count {cnt_f} out of [0, {MAX_REPEAT_COUNT}]"),
                            ));
                        }
                        let cnt = cnt_f as usize;
                        for i in 0..cnt {
                            let mut next_locals = locals.clone();
                            next_locals.insert(var.clone(), ExprVal::Num(i as f64));
                            let next_suffix = format!("{suffix}/{var}:{i}");
                            visit(
                                children,
                                state,
                                &next_locals,
                                &next_suffix,
                                out,
                                defs_map,
                                seen,
                                priv_state,
                                behaviors,
                                budget,
                            )?;
                        }
                    }
                    WidgetNodeDef::Primitive {
                        prim,
                        id,
                        props,
                        uses,
                        handlers,
                    } => {
                        if budget.remaining_primitives == 0 {
                            return Err(UiError::code(
                                "primitive_budget_exceeded",
                                format!(
                                    "widget expansion exceeded aggregate limit of {MAX_PRIMITIVES_PER_FRAME} primitives"
                                ),
                            ));
                        }
                        budget.remaining_primitives -= 1;
                        let mut evaluated = IndexMap::with_capacity(props.len());
                        for (k, ast) in props {
                            let v = eval_expr_budgeted(ast, &env, &mut budget.remaining_expr_ops)?;
                            if let ExprVal::Num(num) = v {
                                if !num.is_finite() {
                                    return Err(UiError::code(
                                        "nonfinite",
                                        format!("nonfinite geometry property '{k}'"),
                                    ));
                                }
                            }
                            evaluated.insert(k.clone(), v);
                        }
                        if matches!(evaluated.get("visible"), Some(ExprVal::Bool(false))) {
                            continue;
                        }
                        // Validate derived geometric positivity where applicable
                        if let Some(ExprVal::Num(w)) = evaluated.get("w") {
                            if !w.is_finite() || *w < 0.0 {
                                return Err(UiError::code(
                                    "invalid_geometry",
                                    "negative/nonfinite width",
                                ));
                            }
                        }
                        if let Some(ExprVal::Num(h)) = evaluated.get("h") {
                            if !h.is_finite() || *h < 0.0 {
                                return Err(UiError::code(
                                    "invalid_geometry",
                                    "negative/nonfinite height",
                                ));
                            }
                        }
                        if let Some(ExprVal::Num(r)) = evaluated.get("r") {
                            if !r.is_finite() || *r < 0.0 {
                                return Err(UiError::code(
                                    "invalid_geometry",
                                    "negative/nonfinite radius",
                                ));
                            }
                        }

                        let full_id = format!("{id}{suffix}");
                        if !seen.insert(full_id.clone()) {
                            return Err(UiError::code(
                                "duplicate_node",
                                format!("duplicate primitive ID '{full_id}'"),
                            ));
                        }
                        // Initialize private state for any attached behaviors if not yet mounted
                        for (b_idx, u) in uses.iter().enumerate() {
                            if let Some(b_def) = behaviors.get(&u.name) {
                                if !b_def.private_state.is_empty() {
                                    let pkey = format!("{full_id}#b{b_idx}");
                                    priv_state
                                        .entry(pkey)
                                        .or_insert_with(|| b_def.private_state.clone());
                                }
                            }
                        }

                        let hit = matches!(evaluated.get("hit"), Some(ExprVal::Bool(true)));
                        let focusable = matches!(evaluated.get("focus"), Some(ExprVal::Bool(true)));
                        let label = evaluated
                            .get("label")
                            .and_then(|v| v.as_str().ok())
                            .map(String::from);

                        defs_map.insert(full_id.clone(), (uses.clone(), handlers.clone()));
                        out.push(ResolvedPrimitive {
                            id: full_id,
                            prim: prim.clone(),
                            props: evaluated,
                            locals: locals.clone(),
                            hit,
                            focusable,
                            label,
                        });
                    }
                }
            }
            Ok(())
        }

        visit(
            &def.nodes,
            &self.state,
            &IndexMap::new(),
            "",
            &mut out,
            &mut defs_map,
            &mut seen,
            &mut self.behavior_private_state,
            &self.program.behaviors,
            &mut budget,
        )?;
        self.nodes = out.iter().cloned().map(|n| (n.id.clone(), n)).collect();
        self.node_defs = defs_map;
        Ok(out)
    }

    /// Emit a backend-neutral validated `DisplayList` (zero widget-specific switches!).
    pub fn to_display_list(&self, profile: ColorProfile) -> Result<DisplayList, UiError> {
        let def = self.def();
        let mut dl = DisplayList::new(def.width, def.height, profile);
        for node in self.nodes.values() {
            let p = &node.props;
            let num = |k: &str, d: f32| -> f32 {
                p.get(k)
                    .and_then(|v| v.as_num().ok())
                    .map(|n| n as f32)
                    .unwrap_or(d)
            };
            let color_opt = |k: &str| -> Option<Color> {
                p.get(k)
                    .and_then(|v| v.as_str().ok())
                    .and_then(|s| Color::parse(s).ok())
                    .filter(|c| c.a > 0)
            };
            let stroke = color_opt("stroke").map(|color| StrokeStyle {
                color,
                width: num("sw", 1.0),
            });

            match node.prim.as_str() {
                "Rect" => {
                    let w = num("w", 0.0);
                    let h = num("h", 0.0);
                    if w <= 0.0 || h <= 0.0 {
                        continue;
                    }
                    let fill = color_opt("fill").map(PaintFill::Solid);
                    if fill.is_none() && stroke.is_none() {
                        continue;
                    }
                    dl.push(DisplayCmd::DrawGeometry {
                        shape: Shape::rounded_rect(
                            num("x", 0.0),
                            num("y", 0.0),
                            w,
                            h,
                            num("radius", 0.0),
                        ),
                        fill,
                        stroke,
                        shadow: None,
                        antialias: true,
                    });
                }
                "Circle" => {
                    let r = num("r", 0.0);
                    if r <= 0.0 {
                        continue;
                    }
                    let fill = color_opt("fill").map(PaintFill::Solid);
                    if fill.is_none() && stroke.is_none() {
                        continue;
                    }
                    dl.push(DisplayCmd::DrawGeometry {
                        shape: Shape::circle(num("x", 0.0), num("y", 0.0), r),
                        fill,
                        stroke,
                        shadow: None,
                        antialias: true,
                    });
                }
                "Line" => {
                    if let Some(st) = stroke {
                        dl.push(DisplayCmd::DrawLine {
                            x1: num("x", 0.0),
                            y1: num("y", 0.0),
                            x2: num("x2", 0.0),
                            y2: num("y2", 0.0),
                            stroke: st,
                        });
                    }
                }
                "Text" => {
                    let text = p
                        .get("text")
                        .map(ExprVal::to_display_string)
                        .unwrap_or_default();
                    let align = match p.get("align").and_then(|v| v.as_str().ok()) {
                        Some("center") | Some("middle") => TextAlign::Center,
                        Some("right") | Some("end") => TextAlign::Right,
                        _ => TextAlign::Left,
                    };
                    dl.push(DisplayCmd::DrawGlyphRun {
                        font_family: "sans-serif".into(),
                        text,
                        x: num("x", 0.0),
                        y: num("y", 0.0),
                        size: num("size", 13.0).max(1.0),
                        weight: num("weight", 400.0) as u16,
                        color: color_opt("fill").unwrap_or(Color::WHITE),
                        align,
                        max_width: None,
                        glyphs: Vec::new(),
                    });
                }
                "Path" => {
                    // Convert simple closed M/L/A/Z paths or sector paths into polygon display geometry
                    if let Some(d_str) = p.get("d").and_then(|v| v.as_str().ok()) {
                        let pts = sample_svg_path_points(d_str);
                        if pts.len() >= 3 {
                            let fill = color_opt("fill").map(PaintFill::Solid);
                            if fill.is_some() || stroke.is_some() {
                                dl.push(DisplayCmd::DrawGeometry {
                                    shape: Shape::polygon(pts),
                                    fill,
                                    stroke,
                                    shadow: None,
                                    antialias: true,
                                });
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        dl.validate()?;
        Ok(dl)
    }

    /// Atomic behavior dispatch: drafts state writes, enforces permissions & types,
    /// validates derived geometry (`rebuild_frame`), and rolls back completely on any error (`BEH-02`).
    pub fn dispatch(
        &mut self,
        id: &str,
        event: &str,
        event_payload: IndexMap<String, ExprVal>,
    ) -> Result<bool, UiError> {
        let Some(node) = self.nodes.get(id).cloned() else {
            return Ok(false);
        };
        let Some((uses, handlers)) = self.node_defs.get(id).cloned() else {
            return Ok(false);
        };

        struct Task {
            cmd: BehaviorCommand,
            target: String,
            is_private: bool,
            priv_key: String,
            b_args: IndexMap<String, ExprVal>,
        }

        let mut tasks = Vec::new();
        if let Some(cmds) = handlers.get(event) {
            for c in cmds {
                tasks.push(Task {
                    cmd: c.clone(),
                    target: c.target.clone(),
                    is_private: false,
                    priv_key: String::new(),
                    b_args: IndexMap::new(),
                });
            }
        }

        for (b_idx, u) in uses.iter().enumerate() {
            let b_def = self.program.behaviors.get(&u.name).unwrap();
            let mut env = ExprEnv::new();
            env.insert("s", ExprVal::Map(self.state.clone()));
            for (k, v) in &node.locals {
                env.insert(k.clone(), v.clone());
            }
            env.insert("e", ExprVal::Map(event_payload.clone()));
            let mut b_args = IndexMap::new();
            for (k, ast) in &u.value_exprs {
                b_args.insert(k.clone(), eval_expr(ast, &env)?);
            }
            let priv_key = format!("{id}#b{b_idx}");
            if let Some(cmds) = b_def.handlers.get(event) {
                for c in cmds {
                    if let Some(param_name) = c.target.strip_prefix('$') {
                        let mapped_target = u.fields.get(param_name).cloned().ok_or_else(|| {
                            UiError::code(
                                "unknown_target",
                                format!("unmapped target '{param_name}'"),
                            )
                        })?;
                        tasks.push(Task {
                            cmd: c.clone(),
                            target: mapped_target,
                            is_private: false,
                            priv_key: priv_key.clone(),
                            b_args: b_args.clone(),
                        });
                    } else if let Some(priv_field) = c.target.strip_prefix("p.") {
                        tasks.push(Task {
                            cmd: c.clone(),
                            target: priv_field.to_string(),
                            is_private: true,
                            priv_key: priv_key.clone(),
                            b_args: b_args.clone(),
                        });
                    }
                }
            }
        }

        if tasks.is_empty() {
            return Ok(false);
        }
        if tasks.len() > MAX_COMMANDS_PER_DISPATCH {
            return Err(UiError::code(
                "command_budget",
                "behavior dispatch exceeded command budget",
            ));
        }

        let before_state = self.state.clone();
        let before_priv = self.behavior_private_state.clone();
        let mut draft_state = before_state.clone();
        let mut draft_priv = before_priv.clone();
        let mut dispatch_ops_budget = MAX_AGGREGATE_EXPR_OPS;

        for task in tasks {
            if !task.is_private {
                if let Some(allow) = &self.allowed_writes {
                    if !allow.contains(&task.target) {
                        return Err(UiError::code(
                            "permission_denied",
                            format!("behavior write to '{}' is not permitted", task.target),
                        ));
                    }
                }
            }

            let mut env = ExprEnv::new();
            env.insert("s", ExprVal::Map(draft_state.clone()));
            for (k, v) in &node.locals {
                env.insert(k.clone(), v.clone());
            }
            env.insert("e", ExprVal::Map(event_payload.clone()));
            env.insert("b", ExprVal::Map(task.b_args));
            if let Some(pm) = draft_priv.get(&task.priv_key) {
                env.insert("p", ExprVal::Map(pm.clone()));
            }

            let val = eval_expr_budgeted(&task.cmd.expr, &env, &mut dispatch_ops_budget)?;
            validate_scalar(&val)?;

            if task.is_private {
                let pmap = draft_priv.get_mut(&task.priv_key).ok_or_else(|| {
                    UiError::code("unknown_private_state", "missing behavior private state")
                })?;
                let existing = pmap.get(&task.target).ok_or_else(|| {
                    UiError::code(
                        "unknown_private_state",
                        format!("unknown private state '{}'", task.target),
                    )
                })?;
                if !existing.is_same_scalar_kind(&val) {
                    return Err(UiError::code(
                        "type_mismatch",
                        format!("private state type mismatch on '{}'", task.target),
                    ));
                }
                pmap.insert(task.target, val);
            } else {
                let existing = before_state.get(&task.target).ok_or_else(|| {
                    UiError::code("unknown_state", format!("unknown state '{}'", task.target))
                })?;
                if !existing.is_same_scalar_kind(&val) {
                    return Err(UiError::code(
                        "type_mismatch",
                        format!("state type mismatch on '{}'", task.target),
                    ));
                }
                draft_state.insert(task.target, val);
            }
        }

        // Commit draft and verify derived geometry; rollback atomically on any failure (`BEH-02`)
        self.state = draft_state;
        self.behavior_private_state = draft_priv;
        if let Err(err) = self.rebuild_frame() {
            self.state = before_state;
            self.behavior_private_state = before_priv;
            let _ = self.rebuild_frame();
            return Err(err);
        }

        self.trace.push(DispatchTrace {
            id: id.to_string(),
            event: event.to_string(),
            state: self.state.clone(),
        });
        Ok(true)
    }

    /// Pointer gesture routing (4px drag slop, click-vs-drag exclusion, single-pointer capture).
    pub fn pointer(
        &mut self,
        kind: &str,
        target_id: Option<&str>,
        x: f32,
        y: f32,
        pointer_id: u32,
    ) -> Result<bool, UiError> {
        let mut payload = IndexMap::new();
        payload.insert("x".into(), ExprVal::Num(x as f64));
        payload.insert("y".into(), ExprVal::Num(y as f64));
        payload.insert("pointerId".into(), ExprVal::Num(pointer_id as f64));

        match kind {
            "down" => {
                if self.active.is_some() {
                    return Ok(false);
                }
                let Some(tid) = target_id else {
                    return Ok(false);
                };
                let Some(n) = self.nodes.get(tid) else {
                    return Ok(false);
                };
                if n.focusable {
                    self.focus = Some(tid.to_string());
                }
                self.active = Some(ActiveGesture {
                    id: tid.to_string(),
                    pointer_id,
                    start_x: x,
                    start_y: y,
                    dragging: false,
                });
                self.dispatch(tid, "press", payload)
            }
            "move" => {
                let Some(a) = self.active.clone() else {
                    return Ok(false);
                };
                if a.pointer_id != pointer_id {
                    return Ok(false);
                }
                let mut dragging = a.dragging;
                if !dragging && (x - a.start_x).hypot(y - a.start_y) >= 4.0 {
                    dragging = true;
                    if let Some(act) = &mut self.active {
                        act.dragging = true;
                    }
                    let _ = self.dispatch(&a.id, "dragstart", payload.clone())?;
                }
                if dragging {
                    self.dispatch(&a.id, "drag", payload)
                } else {
                    Ok(false)
                }
            }
            "cancel" => {
                let Some(a) = self.active.clone() else {
                    return Ok(false);
                };
                if a.pointer_id != pointer_id {
                    return Ok(false);
                }
                self.active = None;
                self.dispatch(&a.id, "cancel", payload)
            }
            "up" => {
                let Some(a) = self.active.clone() else {
                    return Ok(false);
                };
                if a.pointer_id != pointer_id {
                    return Ok(false);
                }
                self.active = None;
                let mut r = self.dispatch(&a.id, "release", payload.clone())?;
                if !a.dragging && target_id == Some(a.id.as_str()) {
                    r = self.dispatch(&a.id, "click", payload)? || r;
                }
                Ok(r)
            }
            _ => Ok(false),
        }
    }

    pub fn key(&mut self, key: &str) -> Result<bool, UiError> {
        let Some(foc) = self.focus.clone() else {
            return Ok(false);
        };
        let mut payload = IndexMap::new();
        payload.insert("key".into(), ExprVal::Str(key.to_string()));
        self.dispatch(&foc, "key", payload)
    }
}

// ---------- Parser Helpers for Declarative Behavior/Widget Definitions ----------

#[derive(Debug, Clone)]
struct LineNode {
    text: String,
    children: Vec<LineNode>,
}

fn parse_indented(src: &str) -> Result<Vec<LineNode>, UiError> {
    let mut rows: Vec<(usize, String)> = Vec::new();
    for (idx, raw) in src.split('\n').enumerate() {
        let l = raw.strip_suffix('\r').unwrap_or(raw);
        let t = l.trim();
        if t.is_empty() || t.starts_with("//") {
            continue;
        }
        let ws: String = l.chars().take_while(|c| c.is_whitespace()).collect();
        if ws.contains('\t') || !ws.len().is_multiple_of(2) {
            return Err(UiError::code(
                "indentation_error",
                format!("bad indentation on line {}", idx + 1),
            ));
        }
        rows.push((ws.len(), t.to_string()));
    }
    let mut i = 0;
    build_nodes(&rows, &mut i, 0)
}

fn build_nodes(
    rows: &[(usize, String)],
    idx: &mut usize,
    expected: usize,
) -> Result<Vec<LineNode>, UiError> {
    let mut out = Vec::new();
    while *idx < rows.len() {
        let (ind, ref txt) = rows[*idx];
        if ind < expected {
            break;
        }
        if ind > expected {
            return Err(UiError::code("indentation_error", "unexpected indent"));
        }
        let is_block = txt.ends_with(':');
        let clean = if is_block {
            txt[..txt.len() - 1].trim_end().to_string()
        } else {
            txt.clone()
        };
        *idx += 1;
        let children = if is_block {
            build_nodes(rows, idx, expected + 2)?
        } else {
            Vec::new()
        };
        out.push(LineNode {
            text: clean,
            children,
        });
    }
    Ok(out)
}

fn split_line(s: &str) -> Result<Vec<String>, UiError> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    let mut esc = false;
    let mut depth = 0i32;
    for ch in s.chars() {
        if q {
            cur.push(ch);
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                q = false;
            }
            continue;
        }
        match ch {
            '"' => {
                q = true;
                cur.push(ch);
            }
            '(' | '[' => {
                depth += 1;
                cur.push(ch);
            }
            ')' | ']' => {
                depth -= 1;
                cur.push(ch);
            }
            c if c.is_ascii_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if q || depth != 0 {
        return Err(UiError::code("syntax_error", "unclosed quote or group"));
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    Ok(out)
}

fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && !matches!(s, "constructor" | "prototype" | "__proto__")
        && s.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn validate_scalar(v: &ExprVal) -> Result<(), UiError> {
    match v {
        ExprVal::Num(n) if n.is_finite() => Ok(()),
        ExprVal::Num(_) => Err(UiError::code("nonfinite", "state must be finite scalar")),
        ExprVal::Bool(_) | ExprVal::Str(_) => Ok(()),
        _ => Err(UiError::code("type_mismatch", "state must be scalar")),
    }
}

fn parse_prop_exprs(toks: &[String]) -> Result<IndexMap<String, ExprAst>, UiError> {
    let mut out = IndexMap::new();
    for t in toks {
        let Some((k, v)) = t.split_once('=') else {
            return Err(UiError::code(
                "syntax_error",
                format!("expected key=expr, got '{t}'"),
            ));
        };
        if !valid_name(k) || out.contains_key(k) {
            return Err(UiError::code(
                "invalid_property",
                format!("bad/duplicate prop '{k}'"),
            ));
        }
        out.insert(k.to_string(), parse_expr(v)?);
    }
    Ok(out)
}

fn allowed_props_for(prim: &str) -> Option<&'static [&'static str]> {
    match prim {
        "Rect" => Some(&["x", "y", "w", "h", "radius", "fill", "stroke", "sw"]),
        "Circle" => Some(&["x", "y", "r", "fill", "stroke", "sw"]),
        "Line" => Some(&["x", "y", "x2", "y2", "stroke", "sw"]),
        "Path" => Some(&["d", "fill", "stroke", "sw"]),
        "Text" => Some(&["x", "y", "text", "size", "fill", "weight", "align"]),
        _ => None,
    }
}

const VALID_EVENTS: &[&str] = &[
    "press",
    "drag",
    "dragstart",
    "click",
    "release",
    "cancel",
    "key",
];

fn parse_handlers(nodes: &[LineNode]) -> Result<IndexMap<String, Vec<BehaviorCommand>>, UiError> {
    let mut out = IndexMap::new();
    for n in nodes {
        let toks = split_line(&n.text)?;
        if toks.len() < 2 || toks[0] != "on" {
            return Err(UiError::code(
                "syntax_error",
                format!("expected 'on <event>:', got '{}'", n.text),
            ));
        }
        if n.children.is_empty() {
            return Err(UiError::code("syntax_error", "empty event handler"));
        }
        let mut cmds = Vec::new();
        for c in &n.children {
            if !c.children.is_empty() {
                return Err(UiError::code("syntax_error", "set command must be leaf"));
            }
            let Some(rest) = c.text.strip_prefix("set ") else {
                return Err(UiError::code(
                    "syntax_error",
                    format!("expected 'set ...', got '{}'", c.text),
                ));
            };
            let Some((lhs, rhs)) = rest.split_once('=') else {
                return Err(UiError::code(
                    "syntax_error",
                    "expected 'set target = expr'",
                ));
            };
            cmds.push(BehaviorCommand {
                target: lhs.trim().to_string(),
                expr: parse_expr(rhs.trim())?,
            });
        }
        for evt in &toks[1..] {
            if !VALID_EVENTS.contains(&evt.as_str()) || out.contains_key(evt) {
                return Err(UiError::code(
                    "invalid_event",
                    format!("unknown or duplicate event '{evt}'"),
                ));
            }
            out.insert(evt.clone(), cmds.clone());
        }
    }
    Ok(out)
}

fn parse_widget_nodes(lines: &[LineNode]) -> Result<Vec<WidgetNodeDef>, UiError> {
    let mut out = Vec::new();
    for c in lines {
        let toks = split_line(&c.text)?;
        if toks.len() < 2 {
            return Err(UiError::code(
                "syntax_error",
                format!("bad node line '{}'", c.text),
            ));
        }
        if toks[0] == "repeat" {
            if toks.len() != 3 || !valid_name(&toks[1]) {
                return Err(UiError::code(
                    "syntax_error",
                    "expected 'repeat <var> <count>:'",
                ));
            }
            out.push(WidgetNodeDef::Repeat {
                var: toks[1].clone(),
                count: parse_expr(&toks[2])?,
                children: parse_widget_nodes(&c.children)?,
            });
            continue;
        }
        let prim = &toks[0];
        let id = &toks[1];
        let Some(allowed) = allowed_props_for(prim) else {
            return Err(UiError::code(
                "unknown_primitive",
                format!("unknown primitive '{prim}'"),
            ));
        };
        if !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        {
            return Err(UiError::code(
                "invalid_id",
                format!("invalid primitive id '{id}'"),
            ));
        }
        let props = parse_prop_exprs(&toks[2..])?;
        for k in props.keys() {
            if !allowed.contains(&k.as_str())
                && !matches!(k.as_str(), "visible" | "focus" | "hit" | "label")
            {
                return Err(UiError::code(
                    "unknown_property",
                    format!("unknown property '{k}' on '{prim}'"),
                ));
            }
        }
        let mut uses = Vec::new();
        let mut direct = Vec::new();
        for ch in &c.children {
            if let Some(rest) = ch.text.strip_prefix("use ") {
                if !ch.children.is_empty() {
                    return Err(UiError::code("syntax_error", "'use' must be leaf"));
                }
                let utoks = split_line(rest)?;
                if utoks.is_empty() {
                    return Err(UiError::code("syntax_error", "missing behavior name"));
                }
                let mut fields = IndexMap::new();
                for a in &utoks[1..] {
                    let Some((k, v)) = a.split_once('=') else {
                        return Err(UiError::code("syntax_error", "bad behavior argument"));
                    };
                    fields.insert(k.to_string(), v.to_string());
                }
                uses.push(CompiledBehaviorUse {
                    name: utoks[0].clone(),
                    fields,
                    value_exprs: IndexMap::new(),
                });
            } else {
                direct.push(ch.clone());
            }
        }
        let handlers = parse_handlers(&direct)?;
        out.push(WidgetNodeDef::Primitive {
            prim: prim.clone(),
            id: id.clone(),
            props,
            uses,
            handlers,
        });
    }
    Ok(out)
}

fn validate_widget_nodes(
    nodes: &mut [WidgetNodeDef],
    state: &IndexMap<String, ExprVal>,
    behaviors: &IndexMap<String, CompiledBehavior>,
) -> Result<(), UiError> {
    for n in nodes {
        match n {
            WidgetNodeDef::Repeat { children, .. } => {
                validate_widget_nodes(children, state, behaviors)?;
            }
            WidgetNodeDef::Primitive {
                id, uses, handlers, ..
            } => {
                let mut used_events: HashSet<String> = handlers.keys().cloned().collect();
                for cmds in handlers.values() {
                    for c in cmds {
                        if !state.contains_key(&c.target) {
                            return Err(UiError::code(
                                "unknown_state",
                                format!("unknown state write target '{}'", c.target),
                            ));
                        }
                    }
                }
                for u in uses {
                    let b = behaviors.get(&u.name).ok_or_else(|| {
                        UiError::code("unknown_behavior", format!("unknown behavior '{}'", u.name))
                    })?;
                    if u.fields.len() != b.args.len()
                        || !b.args.iter().all(|a| u.fields.contains_key(a))
                    {
                        return Err(UiError::code(
                            "behavior_arg_mismatch",
                            format!("behavior '{}' argument mismatch", u.name),
                        ));
                    }
                    let mut target_params = HashSet::new();
                    for (evt, cmds) in &b.handlers {
                        if !used_events.insert(evt.clone()) {
                            return Err(UiError::code(
                                "conflicting_event",
                                format!("conflicting handler for '{evt}' on '{id}'"),
                            ));
                        }
                        for c in cmds {
                            if let Some(pname) = c.target.strip_prefix('$') {
                                target_params.insert(pname.to_string());
                                let mapped = u.fields.get(pname).ok_or_else(|| {
                                    UiError::code(
                                        "unknown_state",
                                        format!("unknown param '{pname}'"),
                                    )
                                })?;
                                if !state.contains_key(mapped) {
                                    return Err(UiError::code(
                                        "unknown_state",
                                        format!("behavior target '{mapped}' not in widget state"),
                                    ));
                                }
                            } else if let Some(priv_k) = c.target.strip_prefix("p.") {
                                if !b.private_state.contains_key(priv_k) {
                                    return Err(UiError::code(
                                        "unknown_private_state",
                                        format!("unknown behavior private state '{priv_k}'"),
                                    ));
                                }
                            } else {
                                return Err(UiError::code(
                                    "invalid_behavior_target",
                                    format!(
                                        "behavior write target must use $param or p.field: '{}'",
                                        c.target
                                    ),
                                ));
                            }
                        }
                    }
                    for a in &b.args {
                        if !target_params.contains(a) {
                            let raw = u.fields.get(a).unwrap();
                            u.value_exprs.insert(a.clone(), parse_expr(raw)?);
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Parse simple SVG `M / L / A / Z` path strings (e.g. produced by `sector()`) into polygon vertices.
pub fn sample_svg_path_points(d: &str) -> Vec<[f32; 2]> {
    let toks: Vec<&str> = d.split_whitespace().collect();
    let mut pts = Vec::new();
    let mut i = 0;
    let mut cur = [0.0f32, 0.0f32];
    while i < toks.len() {
        match toks[i] {
            "M" | "L" if i + 2 < toks.len() => {
                if let (Ok(x), Ok(y)) = (toks[i + 1].parse::<f32>(), toks[i + 2].parse::<f32>()) {
                    cur = [x, y];
                    pts.push(cur);
                }
                i += 3;
            }
            "A" if i + 7 < toks.len() => {
                // `A rx ry xrot large sweep ex ey`
                let rx: f32 = toks[i + 1].parse().unwrap_or(0.0);
                let ry: f32 = toks[i + 2].parse().unwrap_or(0.0);
                let large: i32 = toks[i + 4].parse().unwrap_or(0);
                let sweep: i32 = toks[i + 5].parse().unwrap_or(1);
                let ex: f32 = toks[i + 6].parse().unwrap_or(cur[0]);
                let ey: f32 = toks[i + 7].parse().unwrap_or(cur[1]);
                let arc_pts = sample_svg_arc(cur, [ex, ey], rx, ry, large != 0, sweep != 0, 20);
                pts.extend(arc_pts);
                cur = [ex, ey];
                i += 8;
            }
            "Z" | "z" => {
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    pts
}

fn sample_svg_arc(
    p0: [f32; 2],
    p1: [f32; 2],
    rx_in: f32,
    ry_in: f32,
    large_arc: bool,
    sweep: bool,
    steps: usize,
) -> Vec<[f32; 2]> {
    let r = rx_in.abs().max(ry_in.abs());
    if r <= 1e-4 {
        return vec![p1];
    }
    let dx = (p0[0] - p1[0]) * 0.5;
    let dy = (p0[1] - p1[1]) * 0.5;
    let d2 = dx * dx + dy * dy;
    if d2 <= 1e-8 {
        return vec![p1];
    }
    let r_eff = r.max(d2.sqrt());
    let h = ((r_eff * r_eff - d2).max(0.0)).sqrt();
    let d = d2.sqrt();
    let mx = (p0[0] + p1[0]) * 0.5;
    let my = (p0[1] + p1[1]) * 0.5;
    // Perpendicular unit vector
    let ux = -(p1[1] - p0[1]) / (2.0 * d);
    let uy = (p1[0] - p0[0]) / (2.0 * d);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let cx = mx + sign * h * ux;
    let cy = my + sign * h * uy;

    let a0 = (p0[1] - cy).atan2(p0[0] - cx);
    let a1 = (p1[1] - cy).atan2(p1[0] - cx);
    let mut delta = a1 - a0;
    if sweep && delta < 0.0 {
        delta += std::f32::consts::TAU;
    } else if !sweep && delta > 0.0 {
        delta -= std::f32::consts::TAU;
    }
    (1..=steps)
        .map(|s| {
            let a = a0 + delta * (s as f32 / steps as f32);
            [cx + r_eff * a.cos(), cy + r_eff * a.sin()]
        })
        .collect()
}
