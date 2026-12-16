//! Retained Control/Visual Runtime Semantics:
//! - Keyed Identity & Lifecycle Reconciler (`LIFE-01`, `LIFE-02`)
//! - Property Cascade, Provenance & Animation Overlay (`PROP-01`, `PROP-02`)
//! - Typed Reactive Dependency Graph & Writable Ref Boundary (`BIND-01`)
//! - Snapshotted Capture/Target/Bubble Event Dispatcher (`EVENT-01`)
//! - Deterministic Gesture Arbiter with Injected Clock (`EVENT-02`, `EVENT-03`)

use crate::ir::InteractionState;
use crate::types::{TypedValue, UiError};
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

// ============================================================================
// 1. Keyed Identity & Lifecycle Reconciler (LIFE-01, LIFE-02)
// ============================================================================

/// Collision-free runtime instance identity (`SPECIFICATION.md` §7.1):
/// `InstanceId = (document, component_scope, typed_key_path, author_node_id)`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct InstanceId {
    pub document: String,
    pub component_scope: Vec<String>,
    pub key_path: Vec<String>,
    pub author_id: String,
}

impl InstanceId {
    pub fn simple(author_id: impl Into<String>) -> Self {
        Self {
            document: String::new(),
            component_scope: Vec::new(),
            key_path: Vec::new(),
            author_id: author_id.into(),
        }
    }

    pub fn scoped(scope: impl Into<String>, local: impl Into<String>) -> Self {
        Self {
            document: String::new(),
            component_scope: vec![scope.into()],
            key_path: Vec::new(),
            author_id: local.into(),
        }
    }

    pub fn keyed(
        document: impl Into<String>,
        component_scope: Vec<String>,
        key_path: Vec<String>,
        author_id: impl Into<String>,
    ) -> Self {
        Self {
            document: document.into(),
            component_scope,
            key_path,
            author_id: author_id.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct InstanceSpec {
    pub id: InstanceId,
    pub kind: String,
    pub initial_state: IndexMap<String, TypedValue>,
    pub props: IndexMap<String, TypedValue>,
    pub hidden: bool,
    pub children: Vec<InstanceSpec>,
}

impl InstanceSpec {
    pub fn new(id: InstanceId, kind: impl Into<String>) -> Self {
        Self {
            id,
            kind: kind.into(),
            initial_state: IndexMap::new(),
            props: IndexMap::new(),
            hidden: false,
            children: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveInstance {
    pub id: InstanceId,
    pub kind: String,
    pub parent: Option<InstanceId>,
    pub children: Vec<InstanceId>,
    pub state: IndexMap<String, TypedValue>,
    pub props: IndexMap<String, TypedValue>,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleEvent {
    PointerCancel { id: InstanceId, pointer_id: u32 },
    Blur { id: InstanceId },
    Unmount { id: InstanceId },
    Mount { id: InstanceId },
}

/// Retained instance table enforcing `LIFE-01` & `LIFE-02`.
#[derive(Debug, Clone, Default)]
pub struct InstanceTree {
    pub nodes: IndexMap<InstanceId, LiveInstance>,
    pub root: Option<InstanceId>,
    pub focus: Option<InstanceId>,
    pub capture: IndexMap<u32, InstanceId>,
    pub lifecycle_log: Vec<LifecycleEvent>,
}

impl InstanceTree {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reconcile a declarative `InstanceSpec` tree atomically.
    ///
    /// Invariants (`LIFE-01`, `LIFE-02`):
    /// - Duplicate `InstanceId` rejects the entire reconcile without modifying live instances.
    /// - Same ID + same kind preserves local `state`, `focus`, and valid `capture`.
    /// - Same ID + different kind resets local `state` (and emits cancel/blur/unmount -> mount).
    /// - Removal emits `PointerCancel` and `Blur` BEFORE child-first `Unmount`; new nodes `Mount` parent-first.
    pub fn reconcile(&mut self, spec: &InstanceSpec) -> Result<Vec<LifecycleEvent>, UiError> {
        let mut next: IndexMap<InstanceId, LiveInstance> = IndexMap::new();
        let mut preorder: Vec<InstanceId> = Vec::new();

        fn visit(
            s: &InstanceSpec,
            parent: Option<&InstanceId>,
            prev_nodes: &IndexMap<InstanceId, LiveInstance>,
            next: &mut IndexMap<InstanceId, LiveInstance>,
            preorder: &mut Vec<InstanceId>,
        ) -> Result<(), UiError> {
            if s.id.author_id.is_empty() {
                return Err(UiError::code(
                    "invalid_id",
                    "instance author_id cannot be empty",
                ));
            }
            if next.contains_key(&s.id) {
                return Err(UiError::code(
                    "duplicate_instance",
                    format!("duplicate instance ID {:?}", s.id),
                ));
            }
            let prev = prev_nodes.get(&s.id);
            let state = match prev {
                Some(p) if p.kind == s.kind => p.state.clone(),
                _ => s.initial_state.clone(),
            };
            let child_ids: Vec<InstanceId> = s.children.iter().map(|c| c.id.clone()).collect();
            next.insert(
                s.id.clone(),
                LiveInstance {
                    id: s.id.clone(),
                    kind: s.kind.clone(),
                    parent: parent.cloned(),
                    children: child_ids,
                    state,
                    props: s.props.clone(),
                    hidden: s.hidden,
                },
            );
            preorder.push(s.id.clone());
            for c in &s.children {
                visit(c, Some(&s.id), prev_nodes, next, preorder)?;
            }
            Ok(())
        }

        visit(spec, None, &self.nodes, &mut next, &mut preorder)?;

        let surviving = |id: &InstanceId| -> bool {
            match (self.nodes.get(id), next.get(id)) {
                (Some(old), Some(new)) => old.kind == new.kind,
                _ => false,
            }
        };

        let mut events = Vec::new();

        // 1. PointerCancel for any captured pointer whose owner is removed/replaced or hidden
        let mut cancel_pointers = Vec::new();
        for (&pid, owner) in &self.capture {
            let keep = surviving(owner) && !next.get(owner).is_some_and(|n| n.hidden);
            if !keep {
                cancel_pointers.push((pid, owner.clone()));
            }
        }
        for (pid, owner) in cancel_pointers {
            events.push(LifecycleEvent::PointerCancel {
                id: owner,
                pointer_id: pid,
            });
            self.capture.shift_remove(&pid);
        }

        // 2. Blur before unmount if focused node did not survive
        if let Some(foc) = &self.focus {
            if !surviving(foc) {
                events.push(LifecycleEvent::Blur { id: foc.clone() });
                self.focus = None;
            }
        }

        // 3. Child-first unmount (reverse preorder of previous tree)
        for id in self.nodes.keys().rev() {
            if !surviving(id) {
                events.push(LifecycleEvent::Unmount { id: id.clone() });
            }
        }

        // 4. Parent-first mount (preorder of new tree)
        for id in &preorder {
            if !surviving(id) {
                events.push(LifecycleEvent::Mount { id: id.clone() });
            }
        }

        self.nodes = next;
        self.root = Some(spec.id.clone());
        self.lifecycle_log.extend(events.iter().cloned());
        Ok(events)
    }

    pub fn set_focus(&mut self, id: Option<InstanceId>) -> Result<(), UiError> {
        if let Some(ref target) = id {
            if !self.nodes.contains_key(target) {
                return Err(UiError::code(
                    "unknown_focus",
                    format!("unknown focus {:?}", target),
                ));
            }
        }
        self.focus = id;
        Ok(())
    }

    pub fn set_capture(&mut self, pointer_id: u32, id: InstanceId) -> Result<(), UiError> {
        if !self.nodes.contains_key(&id) {
            return Err(UiError::code(
                "unknown_capture",
                format!("unknown capture target {:?}", id),
            ));
        }
        self.capture.insert(pointer_id, id);
        Ok(())
    }

    pub fn release_capture(&mut self, pointer_id: u32) {
        self.capture.shift_remove(&pointer_id);
    }

    pub fn state(&self, id: &InstanceId) -> Option<&IndexMap<String, TypedValue>> {
        self.nodes.get(id).map(|n| &n.state)
    }

    pub fn state_mut(&mut self, id: &InstanceId) -> Option<&mut IndexMap<String, TypedValue>> {
        self.nodes.get_mut(id).map(|n| &mut n.state)
    }
}

// ============================================================================
// 2. Property Cascade, Provenance & Animation Overlay (PROP-01, PROP-02)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimComposeMode {
    Replace,
    Add,
    Multiply,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnimOverlay {
    pub id: String,
    pub mode: AnimComposeMode,
    pub value: TypedValue,
    pub priority: i32,
    pub sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceStep {
    pub layer: String,
    pub applied: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PropResolution {
    pub value: TypedValue,
    pub base: TypedValue,
    pub source: String,
    pub disabled_gated: bool,
    pub trace: Vec<ProvenanceStep>,
}

#[derive(Debug, Clone, Default)]
pub struct CascadeInput {
    pub defaults: IndexMap<String, TypedValue>,
    pub theme: IndexMap<String, TypedValue>,
    pub styles: Vec<(String, IndexMap<String, TypedValue>)>,
    pub local: IndexMap<String, TypedValue>,
    pub binding: IndexMap<String, TypedValue>,
    /// Active interaction states and their property overrides; sorted deterministically by `InteractionState`.
    pub active_states: Vec<(InteractionState, IndexMap<String, TypedValue>)>,
    pub disabled: bool,
    pub animations: Vec<AnimOverlay>,
}

/// Resolve a property with deterministic precedence, disabled gate, provenance trace,
/// and animation overlay composition (`PROP-01`, `PROP-02`).
pub fn resolve_property(prop: &str, input: &CascadeInput) -> Result<PropResolution, UiError> {
    let mut value: Option<TypedValue> = None;
    let mut source = String::from("unset");
    let mut trace = Vec::new();

    let apply_layer = |layer: String,
                       map: &IndexMap<String, TypedValue>,
                       value: &mut Option<TypedValue>,
                       source: &mut String,
                       trace: &mut Vec<ProvenanceStep>| {
        if let Some(v) = map.get(prop) {
            *value = Some(v.clone());
            *source = layer.clone();
            trace.push(ProvenanceStep {
                layer,
                applied: true,
            });
        }
    };

    apply_layer(
        "default".into(),
        &input.defaults,
        &mut value,
        &mut source,
        &mut trace,
    );
    apply_layer(
        "theme".into(),
        &input.theme,
        &mut value,
        &mut source,
        &mut trace,
    );
    for (idx, (name, st)) in input.styles.iter().enumerate() {
        apply_layer(
            format!("style:{idx}:{name}"),
            st,
            &mut value,
            &mut source,
            &mut trace,
        );
    }
    apply_layer(
        "local".into(),
        &input.local,
        &mut value,
        &mut source,
        &mut trace,
    );
    apply_layer(
        "binding".into(),
        &input.binding,
        &mut value,
        &mut source,
        &mut trace,
    );

    // Deterministic state precedence: Normal < Selected < Hover < Focus < Pressed < Disabled.
    // When `disabled` is true, interactive hover/focus/pressed overrides are suppressed.
    let mut sorted_states = input.active_states.clone();
    sorted_states.sort_by_key(|(s, _)| *s);
    let mut disabled_gated = false;
    for (st, map) in &sorted_states {
        if input.disabled
            && matches!(
                st,
                InteractionState::Hover | InteractionState::Focus | InteractionState::Pressed
            )
        {
            if map.contains_key(prop) {
                disabled_gated = true;
                trace.push(ProvenanceStep {
                    layer: format!("state:{}:suppressed_by_disabled", st.as_str()),
                    applied: false,
                });
            }
            continue;
        }
        apply_layer(
            format!("state:{}", st.as_str()),
            map,
            &mut value,
            &mut source,
            &mut trace,
        );
    }

    let base = value.ok_or_else(|| {
        UiError::code(
            "unresolved_property",
            format!("property '{prop}' has no value/default"),
        )
    })?;

    // Disabled boolean itself cannot be re-enabled by an animation overlay (`SPECIFICATION.md` §7.2)
    if prop == "disabled" && input.disabled {
        return Ok(PropResolution {
            value: TypedValue::Bool(true),
            base: TypedValue::Bool(true),
            source: "disabled_gate".into(),
            disabled_gated: true,
            trace,
        });
    }

    let mut cur = base.clone();
    if !input.animations.is_empty() {
        let mut sorted = input.animations.clone();
        // Sort: Replace first, then Add/Multiply; within each group by (priority, sequence)
        sorted.sort_by_key(|a| {
            let phase = match a.mode {
                AnimComposeMode::Replace => 0u8,
                AnimComposeMode::Add | AnimComposeMode::Multiply => 1u8,
            };
            (phase, a.priority, a.sequence)
        });
        for anim in &sorted {
            anim.value
                .validate_finite()
                .map_err(|e| UiError::code("invalid_animation", e))?;
            match anim.mode {
                AnimComposeMode::Replace => {
                    cur = anim.value.clone();
                    source = format!("animation:replace:{}", anim.id);
                }
                AnimComposeMode::Add => {
                    let b_num = cur.as_f64().ok_or_else(|| {
                        UiError::code("invalid_animation", "Add animation requires numeric base")
                    })?;
                    let a_num = anim.value.as_f64().ok_or_else(|| {
                        UiError::code("invalid_animation", "Add animation requires numeric value")
                    })?;
                    let out = b_num + a_num;
                    if !out.is_finite() {
                        return Err(UiError::code("invalid_animation", "nonfinite add result"));
                    }
                    cur = TypedValue::Float(out);
                    source = format!("animation:add:{}", anim.id);
                }
                AnimComposeMode::Multiply => {
                    let b_num = cur.as_f64().ok_or_else(|| {
                        UiError::code(
                            "invalid_animation",
                            "Multiply animation requires numeric base",
                        )
                    })?;
                    let a_num = anim.value.as_f64().ok_or_else(|| {
                        UiError::code(
                            "invalid_animation",
                            "Multiply animation requires numeric value",
                        )
                    })?;
                    let out = b_num * a_num;
                    if !out.is_finite() {
                        return Err(UiError::code(
                            "invalid_animation",
                            "nonfinite multiply result",
                        ));
                    }
                    cur = TypedValue::Float(out);
                    source = format!("animation:multiply:{}", anim.id);
                }
            }
            trace.push(ProvenanceStep {
                layer: source.clone(),
                applied: true,
            });
        }
    }

    Ok(PropResolution {
        value: cur,
        base,
        source,
        disabled_gated,
        trace,
    })
}

// ============================================================================
// 3. Typed Reactive Binding Graph & Writable Ref Boundary (BIND-01)
// ============================================================================

pub type ComputeFn = Box<dyn Fn(&[TypedValue]) -> Result<TypedValue, UiError> + Send + Sync>;

pub struct ComputedNode {
    pub deps: Vec<String>,
    pub compute: ComputeFn,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HostWriteCommand {
    pub path: String,
    pub value: TypedValue,
}

/// Topological reactive graph with cycle rejection and authorized writable-ref boundary (`BIND-01`).
pub struct ReactiveGraph {
    inputs: IndexMap<String, TypedValue>,
    computed: IndexMap<String, ComputedNode>,
    authorized_writable: IndexSet<String>,
    pending_writes: Vec<HostWriteCommand>,
    in_write_commit: bool,
}

impl Default for ReactiveGraph {
    fn default() -> Self {
        Self::new()
    }
}

impl ReactiveGraph {
    pub fn new() -> Self {
        Self {
            inputs: IndexMap::new(),
            computed: IndexMap::new(),
            authorized_writable: IndexSet::new(),
            pending_writes: Vec::new(),
            in_write_commit: false,
        }
    }

    pub fn set_input(&mut self, key: impl Into<String>, value: TypedValue) -> Result<(), UiError> {
        value
            .validate_finite()
            .map_err(|e| UiError::code("invalid_value", e))?;
        self.inputs.insert(key.into(), value);
        Ok(())
    }

    pub fn authorize_writable(&mut self, path: impl Into<String>) {
        self.authorized_writable.insert(path.into());
    }

    pub fn define_computed<F>(&mut self, key: impl Into<String>, deps: Vec<String>, compute: F)
    where
        F: Fn(&[TypedValue]) -> Result<TypedValue, UiError> + Send + Sync + 'static,
    {
        self.computed.insert(
            key.into(),
            ComputedNode {
                deps,
                compute: Box::new(compute),
            },
        );
    }

    /// Evaluate all computed nodes strictly in topological order; reject cycles & unknown deps.
    pub fn evaluate_all(&self) -> Result<IndexMap<String, TypedValue>, UiError> {
        let mut out = self.inputs.clone();
        let mut visiting: HashSet<String> = HashSet::new();
        let mut done: HashSet<String> = HashSet::new();

        fn eval_key(
            k: &str,
            graph: &ReactiveGraph,
            out: &mut IndexMap<String, TypedValue>,
            visiting: &mut HashSet<String>,
            done: &mut HashSet<String>,
        ) -> Result<TypedValue, UiError> {
            if done.contains(k) || !graph.computed.contains_key(k) {
                return out.get(k).cloned().ok_or_else(|| {
                    UiError::code(
                        "unknown_dependency",
                        format!("unknown binding dependency '{k}'"),
                    )
                });
            }
            if visiting.contains(k) {
                return Err(UiError::code(
                    "binding_cycle",
                    format!("cyclic reactive binding detected at '{k}'"),
                ));
            }
            visiting.insert(k.to_string());
            let node = graph.computed.get(k).unwrap();
            let mut dep_vals = Vec::with_capacity(node.deps.len());
            for d in &node.deps {
                dep_vals.push(eval_key(d, graph, out, visiting, done)?);
            }
            let val = (node.compute)(&dep_vals)?;
            val.validate_finite()
                .map_err(|e| UiError::code("nonfinite", e))?;
            visiting.remove(k);
            done.insert(k.to_string());
            out.insert(k.to_string(), val.clone());
            Ok(val)
        }

        let keys: Vec<String> = self.computed.keys().cloned().collect();
        for k in keys {
            eval_key(&k, self, &mut out, &mut visiting, &mut done)?;
        }
        Ok(out)
    }

    /// Request a two-way `<->` write; rejects unauthorized refs and recursive setter re-entrancy (`BIND-01`).
    pub fn request_write(&mut self, path: &str, value: TypedValue) -> Result<(), UiError> {
        if !self.authorized_writable.contains(path) {
            return Err(UiError::code(
                "unauthorized_write",
                format!("writable binding '{path}' is not authorized by host"),
            ));
        }
        if self.in_write_commit {
            return Err(UiError::code(
                "recursive_write",
                "recursive two-way binding setter loop rejected",
            ));
        }
        value
            .validate_finite()
            .map_err(|e| UiError::code("invalid_value", e))?;
        // Coalesce multiple writes to same path within one commit boundary
        if let Some(existing) = self.pending_writes.iter_mut().find(|c| c.path == path) {
            existing.value = value;
        } else {
            self.pending_writes.push(HostWriteCommand {
                path: path.to_string(),
                value,
            });
        }
        Ok(())
    }

    /// Commit coalesced host writes once at the safe frame boundary without triggering setter recursion.
    pub fn commit_writes(&mut self) -> Vec<HostWriteCommand> {
        self.in_write_commit = true;
        let cmds = std::mem::take(&mut self.pending_writes);
        for c in &cmds {
            self.inputs.insert(c.path.clone(), c.value.clone());
        }
        self.in_write_commit = false;
        cmds
    }
}

// ============================================================================
// 4. Event Routing: Snapshotted Capture / Target / Bubble (EVENT-01)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventPhase {
    Capture,
    Target,
    Bubble,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiEvent {
    pub kind: String,
    pub target: InstanceId,
    pub current_target: InstanceId,
    pub phase: EventPhase,
    pub pointer_id: Option<u32>,
    pub x: f32,
    pub y: f32,
    pub key: Option<String>,
    pub stopped: bool,
    pub default_prevented: bool,
}

impl UiEvent {
    pub fn stop_propagation(&mut self) {
        self.stopped = true;
    }

    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchResult {
    pub effective_target: InstanceId,
    pub trace: Vec<(EventPhase, InstanceId)>,
    pub default_prevented: bool,
}

/// Dispatch an event across the snapshotted root->target->root path (`EVENT-01`).
///
/// Pointer events route to the active capture owner if `pointer_id` is captured.
/// `stop_propagation` halts traversal without conflating with `prevent_default`.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_event<F>(
    tree: &InstanceTree,
    kind: &str,
    hit_target: &InstanceId,
    pointer_id: Option<u32>,
    x: f32,
    y: f32,
    key: Option<String>,
    mut handler: F,
) -> Result<DispatchResult, UiError>
where
    F: FnMut(&mut UiEvent),
{
    let effective_target = if kind.starts_with("pointer") {
        if let Some(pid) = pointer_id {
            tree.capture
                .get(&pid)
                .cloned()
                .unwrap_or_else(|| hit_target.clone())
        } else {
            hit_target.clone()
        }
    } else {
        hit_target.clone()
    };

    if !tree.nodes.contains_key(&effective_target) {
        return Err(UiError::code(
            "unknown_target",
            format!("unknown dispatch target {:?}", effective_target),
        ));
    }

    // Snapshot ancestor chain at dispatch start (`SPECIFICATION.md` §7.3)
    let mut chain = Vec::new();
    let mut cur = Some(effective_target.clone());
    while let Some(id) = cur {
        chain.push(id.clone());
        cur = tree.nodes.get(&id).and_then(|n| n.parent.clone());
    }

    let mut ev = UiEvent {
        kind: kind.to_string(),
        target: effective_target.clone(),
        current_target: effective_target.clone(),
        phase: EventPhase::Capture,
        pointer_id,
        x,
        y,
        key,
        stopped: false,
        default_prevented: false,
    };
    let mut trace = Vec::new();

    // Capture phase: root -> direct parent
    for id in chain[1..].iter().rev() {
        ev.phase = EventPhase::Capture;
        ev.current_target = id.clone();
        trace.push((EventPhase::Capture, id.clone()));
        handler(&mut ev);
        if ev.stopped {
            return Ok(DispatchResult {
                effective_target,
                trace,
                default_prevented: ev.default_prevented,
            });
        }
    }

    // Target phase
    ev.phase = EventPhase::Target;
    ev.current_target = effective_target.clone();
    trace.push((EventPhase::Target, effective_target.clone()));
    handler(&mut ev);
    if ev.stopped {
        return Ok(DispatchResult {
            effective_target,
            trace,
            default_prevented: ev.default_prevented,
        });
    }

    // Bubble phase: direct parent -> root
    for id in &chain[1..] {
        ev.phase = EventPhase::Bubble;
        ev.current_target = id.clone();
        trace.push((EventPhase::Bubble, id.clone()));
        handler(&mut ev);
        if ev.stopped {
            break;
        }
    }

    Ok(DispatchResult {
        effective_target,
        trace,
        default_prevented: ev.default_prevented,
    })
}

// ============================================================================
// 5. Deterministic Gesture Arbitration with Injected Clock (EVENT-02, EVENT-03)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecognizerState {
    Possible,
    Accepted,
    Rejected,
    Canceled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GestureKind {
    Click,
    DoubleClick,
    LongPress,
    Drag,
    Scroll,
    Pinch,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GestureAction {
    pub kind: GestureKind,
    pub target: InstanceId,
    pub pointer_id: u32,
    pub x: f32,
    pub y: f32,
    pub delta_x: f32,
    pub delta_y: f32,
    pub scale: f32,
}

#[derive(Debug, Clone)]
pub struct GestureConfig {
    pub drag_threshold_px: f32,
    pub scroll_threshold_px: f32,
    pub double_click_ms: u64,
    pub double_click_distance_px: f32,
    pub long_press_ms: u64,
}

impl Default for GestureConfig {
    fn default() -> Self {
        Self {
            drag_threshold_px: 4.0,
            scroll_threshold_px: 6.0,
            double_click_ms: 350,
            double_click_distance_px: 8.0,
            long_press_ms: 500,
        }
    }
}

#[derive(Debug, Clone)]
struct ActivePointer {
    target: InstanceId,
    start_x: f32,
    start_y: f32,
    last_x: f32,
    last_y: f32,
    down_ms: u64,
    allow_drag: bool,
    allow_long_press: bool,
    click_state: RecognizerState,
    drag_state: RecognizerState,
    scroll_state: RecognizerState,
    long_press_state: RecognizerState,
}

#[derive(Debug, Clone)]
struct LastClick {
    target: InstanceId,
    x: f32,
    y: f32,
    time_ms: u64,
}

/// Deterministic gesture arbiter preventing Click/Drag double-firing, supporting nested
/// Drag vs Scroll, competing-pointer immunity, and injected clock (`EVENT-02`, `EVENT-03`).
#[derive(Debug, Clone)]
pub struct GestureArbiter {
    pub config: GestureConfig,
    primary_owner: Option<u32>,
    pointers: BTreeMap<u32, ActivePointer>,
    last_click: Option<LastClick>,
    initial_pinch_dist: Option<f32>,
    pub actions: Vec<GestureAction>,
}

impl Default for GestureArbiter {
    fn default() -> Self {
        Self::new(GestureConfig::default())
    }
}

impl GestureArbiter {
    pub fn new(config: GestureConfig) -> Self {
        Self {
            config,
            primary_owner: None,
            pointers: BTreeMap::new(),
            last_click: None,
            initial_pinch_dist: None,
            actions: Vec::new(),
        }
    }

    pub fn active_owner(&self) -> Option<(u32, &InstanceId)> {
        let pid = self.primary_owner?;
        self.pointers.get(&pid).map(|p| (pid, &p.target))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn pointer_down(
        &mut self,
        pointer_id: u32,
        target: InstanceId,
        x: f32,
        y: f32,
        now_ms: u64,
        allow_drag: bool,
        allow_scroll: bool,
        allow_long_press: bool,
    ) {
        let ptr = ActivePointer {
            target,
            start_x: x,
            start_y: y,
            last_x: x,
            last_y: y,
            down_ms: now_ms,
            allow_drag,
            allow_long_press,
            click_state: RecognizerState::Possible,
            drag_state: if allow_drag {
                RecognizerState::Possible
            } else {
                RecognizerState::Rejected
            },
            scroll_state: if allow_scroll {
                RecognizerState::Possible
            } else {
                RecognizerState::Rejected
            },
            long_press_state: if allow_long_press {
                RecognizerState::Possible
            } else {
                RecognizerState::Rejected
            },
        };
        if self.primary_owner.is_none() {
            self.primary_owner = Some(pointer_id);
        }
        self.pointers.insert(pointer_id, ptr);

        // Multi-touch pinch activates only when 2 pointers land on the SAME target
        // and no single-pointer drag/scroll has already been accepted.
        if self.pointers.len() == 2 {
            let pts: Vec<&ActivePointer> = self.pointers.values().collect();
            let same_target = pts[0].target == pts[1].target;
            let locked_single = pts[0].drag_state == RecognizerState::Accepted
                || pts[0].scroll_state == RecognizerState::Accepted;
            if same_target && !locked_single {
                let d = (pts[0].last_x - pts[1].last_x).hypot(pts[0].last_y - pts[1].last_y);
                if d > 1.0 {
                    self.initial_pinch_dist = Some(d);
                }
            }
        }
    }

    pub fn pointer_move(&mut self, pointer_id: u32, x: f32, y: f32) -> Vec<GestureAction> {
        let mut emitted = Vec::new();
        let (dx, dy) = match self.pointers.get_mut(&pointer_id) {
            Some(p) => {
                let d = (x - p.last_x, y - p.last_y);
                p.last_x = x;
                p.last_y = y;
                d
            }
            None => return emitted,
        };

        // Multi-touch pinch arbitration
        if self.pointers.len() == 2 {
            if let Some(init_d) = self.initial_pinch_dist {
                let pts: Vec<&ActivePointer> = self.pointers.values().collect();
                let cur_d = (pts[0].last_x - pts[1].last_x).hypot(pts[0].last_y - pts[1].last_y);
                let scale = (cur_d / init_d).clamp(0.1, 10.0);
                let act = GestureAction {
                    kind: GestureKind::Pinch,
                    target: pts[0].target.clone(),
                    pointer_id,
                    x,
                    y,
                    delta_x: dx,
                    delta_y: dy,
                    scale,
                };
                self.actions.push(act.clone());
                emitted.push(act);
                return emitted;
            }
        }

        // Competing single pointer cannot hijack primary capture owner (`EVENT-02`)
        if self.primary_owner != Some(pointer_id) {
            return emitted;
        }

        if let Some(p) = self.pointers.get_mut(&pointer_id) {
            let dist = (x - p.start_x).hypot(y - p.start_y);
            let abs_dx = (x - p.start_x).abs();
            let abs_dy = (y - p.start_y).abs();

            // Already accepted gesture continues exclusively
            if p.drag_state == RecognizerState::Accepted {
                let act = GestureAction {
                    kind: GestureKind::Drag,
                    target: p.target.clone(),
                    pointer_id,
                    x,
                    y,
                    delta_x: dx,
                    delta_y: dy,
                    scale: 1.0,
                };
                self.actions.push(act.clone());
                emitted.push(act);
                return emitted;
            }
            if p.scroll_state == RecognizerState::Accepted {
                let act = GestureAction {
                    kind: GestureKind::Scroll,
                    target: p.target.clone(),
                    pointer_id,
                    x,
                    y,
                    delta_x: dx,
                    delta_y: dy,
                    scale: 1.0,
                };
                self.actions.push(act.clone());
                emitted.push(act);
                return emitted;
            }

            // Conflict-group arbitration: Drag vs Scroll vs Click vs LongPress
            // Dominant vertical motion favors Scroll when both Scroll and Drag are Possible;
            // otherwise Drag wins at `drag_threshold_px`. Accepting either rejects Click & LongPress.
            if p.scroll_state == RecognizerState::Possible
                && dist >= self.config.scroll_threshold_px
                && (!p.allow_drag || abs_dy > abs_dx * 1.25)
            {
                p.scroll_state = RecognizerState::Accepted;
                p.drag_state = RecognizerState::Rejected;
                p.click_state = RecognizerState::Rejected;
                p.long_press_state = RecognizerState::Rejected;
                let act = GestureAction {
                    kind: GestureKind::Scroll,
                    target: p.target.clone(),
                    pointer_id,
                    x,
                    y,
                    delta_x: dx,
                    delta_y: dy,
                    scale: 1.0,
                };
                self.actions.push(act.clone());
                emitted.push(act);
            } else if p.drag_state == RecognizerState::Possible
                && dist >= self.config.drag_threshold_px
            {
                p.drag_state = RecognizerState::Accepted;
                p.scroll_state = RecognizerState::Rejected;
                p.click_state = RecognizerState::Rejected;
                p.long_press_state = RecognizerState::Rejected;
                let act = GestureAction {
                    kind: GestureKind::Drag,
                    target: p.target.clone(),
                    pointer_id,
                    x,
                    y,
                    delta_x: dx,
                    delta_y: dy,
                    scale: 1.0,
                };
                self.actions.push(act.clone());
                emitted.push(act);
            } else if dist >= self.config.drag_threshold_px {
                // Moved beyond click slop even if neither drag nor scroll is allowed
                p.click_state = RecognizerState::Rejected;
                p.long_press_state = RecognizerState::Rejected;
            }
        }
        emitted
    }

    /// Advance injected clock for `LongPress` recognition (`EVENT-03`).
    pub fn tick(&mut self, now_ms: u64) -> Vec<GestureAction> {
        let mut emitted = Vec::new();
        let Some(pid) = self.primary_owner else {
            return emitted;
        };
        if let Some(p) = self.pointers.get_mut(&pid) {
            if p.allow_long_press
                && p.long_press_state == RecognizerState::Possible
                && now_ms.saturating_sub(p.down_ms) >= self.config.long_press_ms
            {
                p.long_press_state = RecognizerState::Accepted;
                p.click_state = RecognizerState::Rejected;
                p.drag_state = RecognizerState::Rejected;
                p.scroll_state = RecognizerState::Rejected;
                let act = GestureAction {
                    kind: GestureKind::LongPress,
                    target: p.target.clone(),
                    pointer_id: pid,
                    x: p.last_x,
                    y: p.last_y,
                    delta_x: 0.0,
                    delta_y: 0.0,
                    scale: 1.0,
                };
                self.actions.push(act.clone());
                emitted.push(act);
            }
        }
        emitted
    }

    pub fn pointer_up(
        &mut self,
        pointer_id: u32,
        hit_target: Option<&InstanceId>,
        x: f32,
        y: f32,
        now_ms: u64,
    ) -> Vec<GestureAction> {
        let mut emitted = Vec::new();
        let Some(mut p) = self.pointers.remove(&pointer_id) else {
            return emitted;
        };
        if self.pointers.len() < 2 {
            self.initial_pinch_dist = None;
        }
        let was_primary = self.primary_owner == Some(pointer_id);
        if was_primary {
            self.primary_owner = self.pointers.keys().next().copied();
        }
        if !was_primary {
            return emitted;
        }
        // Only fire Click / DoubleClick if Click recognizer is still Possible AND release hit original target
        if p.click_state == RecognizerState::Possible
            && hit_target == Some(&p.target)
            && p.drag_state != RecognizerState::Accepted
            && p.scroll_state != RecognizerState::Accepted
            && p.long_press_state != RecognizerState::Accepted
        {
            p.click_state = RecognizerState::Accepted;
            let is_double = self.last_click.as_ref().is_some_and(|lc| {
                lc.target == p.target
                    && now_ms.saturating_sub(lc.time_ms) <= self.config.double_click_ms
                    && (x - lc.x).hypot(y - lc.y) <= self.config.double_click_distance_px
            });
            if is_double {
                self.last_click = None;
                let act = GestureAction {
                    kind: GestureKind::DoubleClick,
                    target: p.target.clone(),
                    pointer_id,
                    x,
                    y,
                    delta_x: 0.0,
                    delta_y: 0.0,
                    scale: 1.0,
                };
                self.actions.push(act.clone());
                emitted.push(act);
            } else {
                self.last_click = Some(LastClick {
                    target: p.target.clone(),
                    x,
                    y,
                    time_ms: now_ms,
                });
                let act = GestureAction {
                    kind: GestureKind::Click,
                    target: p.target.clone(),
                    pointer_id,
                    x,
                    y,
                    delta_x: 0.0,
                    delta_y: 0.0,
                    scale: 1.0,
                };
                self.actions.push(act.clone());
                emitted.push(act);
            }
        }
        emitted
    }

    pub fn cancel_pointer(&mut self, pointer_id: u32) {
        if let Some(mut p) = self.pointers.remove(&pointer_id) {
            p.click_state = RecognizerState::Canceled;
            p.drag_state = RecognizerState::Canceled;
            p.scroll_state = RecognizerState::Canceled;
            p.long_press_state = RecognizerState::Canceled;
        }
        if self.primary_owner == Some(pointer_id) {
            self.primary_owner = self.pointers.keys().next().copied();
        }
        if self.pointers.len() < 2 {
            self.initial_pinch_dist = None;
        }
    }

    pub fn cancel_all(&mut self) {
        self.pointers.clear();
        self.primary_owner = None;
        self.initial_pinch_dist = None;
        self.last_click = None;
    }

    pub fn state_of(&self, pointer_id: u32, kind: GestureKind) -> Option<RecognizerState> {
        let p = self.pointers.get(&pointer_id)?;
        Some(match kind {
            GestureKind::Click | GestureKind::DoubleClick => p.click_state,
            GestureKind::Drag => p.drag_state,
            GestureKind::Scroll => p.scroll_state,
            GestureKind::LongPress => p.long_press_state,
            GestureKind::Pinch => {
                if self.initial_pinch_dist.is_some() {
                    RecognizerState::Accepted
                } else {
                    RecognizerState::Possible
                }
            }
        })
    }
}

/// Helper to build a `HashMap` for quick lookups when testing.
pub fn state_map(pairs: &[(&str, TypedValue)]) -> IndexMap<String, TypedValue> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect()
}

pub type StateSnapshot = HashMap<String, TypedValue>;
