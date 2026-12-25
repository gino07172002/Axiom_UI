//! Retained Control/Visual Runtime Semantics:
//! - Keyed Identity & Lifecycle Reconciler (`LIFE-01`, `LIFE-02`)
//! - Property Cascade, Provenance & Animation Overlay (`PROP-01`, `PROP-02`)
//! - Typed Reactive Dependency Graph & Writable Ref Boundary (`BIND-01`)
//! - Snapshotted Capture/Target/Bubble Event Dispatcher (`EVENT-01`)
//! - Deterministic Gesture Arbiter with Injected Clock (`EVENT-02`, `EVENT-03`)

use crate::ir::InteractionState;
use crate::types::{TypedValue, UiError, ValueType};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};

// ============================================================================
// 1. Keyed Identity & Lifecycle Reconciler (LIFE-01, LIFE-02, P1.5)
// ============================================================================

/// Strongly typed repeat key so `RepeatKey::Int(42) != RepeatKey::Str("42")` (`P1.5`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "t", content = "v", rename_all = "snake_case")]
pub enum RepeatKey {
    Int(i64),
    Str(String),
}

/// Collision-free runtime instance identity (`SPECIFICATION.md` §7.1):
/// `InstanceId = (document, component_scope, typed_key_path, author_node_id)`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct InstanceId {
    pub document: String,
    pub component_scope: Vec<String>,
    pub key_path: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub typed_keys: Vec<RepeatKey>,
    pub author_id: String,
}

impl InstanceId {
    pub fn simple(author_id: impl Into<String>) -> Self {
        Self {
            document: String::new(),
            component_scope: Vec::new(),
            key_path: Vec::new(),
            typed_keys: Vec::new(),
            author_id: author_id.into(),
        }
    }

    pub fn scoped(scope: impl Into<String>, local: impl Into<String>) -> Self {
        Self {
            document: String::new(),
            component_scope: vec![scope.into()],
            key_path: Vec::new(),
            typed_keys: Vec::new(),
            author_id: local.into(),
        }
    }

    pub fn keyed(
        document: impl Into<String>,
        component_scope: Vec<String>,
        key_path: Vec<String>,
        author_id: impl Into<String>,
    ) -> Self {
        let typed_keys = key_path.iter().cloned().map(RepeatKey::Str).collect();
        Self {
            document: document.into(),
            component_scope,
            key_path,
            typed_keys,
            author_id: author_id.into(),
        }
    }

    pub fn keyed_typed(
        document: impl Into<String>,
        component_scope: Vec<String>,
        typed_keys: Vec<RepeatKey>,
        author_id: impl Into<String>,
    ) -> Self {
        let key_path = typed_keys
            .iter()
            .map(|k| match k {
                RepeatKey::Int(n) => format!("i:{n}"),
                RepeatKey::Str(s) => format!("s:{s}"),
            })
            .collect();
        Self {
            document: document.into(),
            component_scope,
            key_path,
            typed_keys,
            author_id: author_id.into(),
        }
    }
}

fn compute_state_schema_hash(state: &IndexMap<String, TypedValue>) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (k, v) in state {
        k.hash(&mut h);
        std::mem::discriminant(v).hash(&mut h);
    }
    h.finish()
}

#[derive(Debug, Clone, PartialEq)]
pub struct InstanceSpec {
    pub id: InstanceId,
    pub kind: String,
    /// Optional explicit schema compatibility hash; when `0`, auto-derived from `initial_state`
    /// field names & scalar types so same-kind schema changes reset incompatible state (`P1.5`).
    pub schema_hash: u64,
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
            schema_hash: 0,
            initial_state: IndexMap::new(),
            props: IndexMap::new(),
            hidden: false,
            children: Vec::new(),
        }
    }

    pub fn effective_schema_hash(&self) -> u64 {
        if self.schema_hash != 0 {
            self.schema_hash
        } else {
            compute_state_schema_hash(&self.initial_state)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveInstance {
    pub id: InstanceId,
    pub kind: String,
    pub schema_hash: u64,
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

/// Retained instance table enforcing `LIFE-01`, `LIFE-02` & `P1.5`.
#[derive(Debug, Clone, Default)]
pub struct InstanceTree {
    pub nodes: IndexMap<InstanceId, LiveInstance>,
    pub root: Option<InstanceId>,
    pub focus: Option<InstanceId>,
    /// Legacy surface-0 view of active capture (kept in sync with `surface_capture`).
    pub capture: IndexMap<u32, InstanceId>,
    /// Multi-surface capture keyed by `(surface_id, pointer_id)` (`P1.5`).
    pub surface_capture: IndexMap<(u64, u32), InstanceId>,
    pub lifecycle_log: Vec<LifecycleEvent>,
}

fn is_effectively_hidden(nodes: &IndexMap<InstanceId, LiveInstance>, id: &InstanceId) -> bool {
    let mut cur = Some(id);
    while let Some(cid) = cur {
        let Some(n) = nodes.get(cid) else {
            return true;
        };
        if n.hidden {
            return true;
        }
        cur = n.parent.as_ref();
    }
    false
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
        self.reconcile_with_callbacks(spec, |_, _| {})
    }

    /// Reconcile atomically and invoke `on_lifecycle` synchronously:
    /// - `PointerCancel`, `Blur`, and child-first `Unmount` run WHILE the old live instance
    ///   still exists in `self.nodes` (`P1.5`).
    /// - Parent-first `Mount` runs right after the new tree is committed.
    pub fn reconcile_with_callbacks<F>(
        &mut self,
        spec: &InstanceSpec,
        mut on_lifecycle: F,
    ) -> Result<Vec<LifecycleEvent>, UiError>
    where
        F: FnMut(&LifecycleEvent, &InstanceTree),
    {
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
            let new_schema = s.effective_schema_hash();
            let prev = prev_nodes.get(&s.id);
            let compatible = prev.is_some_and(|p| p.kind == s.kind && p.schema_hash == new_schema);
            let state = if compatible {
                prev.unwrap().state.clone()
            } else {
                s.initial_state.clone()
            };
            let child_ids: Vec<InstanceId> = s.children.iter().map(|c| c.id.clone()).collect();
            next.insert(
                s.id.clone(),
                LiveInstance {
                    id: s.id.clone(),
                    kind: s.kind.clone(),
                    schema_hash: new_schema,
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
                (Some(old), Some(new)) => {
                    old.kind == new.kind && old.schema_hash == new.schema_hash
                }
                _ => false,
            }
        };

        let mut events = Vec::new();

        // 1. PointerCancel for any captured pointer whose owner is removed/replaced OR whose
        //    owner/ancestor becomes hidden (`P1.5`). Delivered while old live instance still exists!
        let mut cancel_entries = Vec::new();
        for (&(sid, pid), owner) in &self.surface_capture {
            let keep = surviving(owner) && !is_effectively_hidden(&next, owner);
            if !keep {
                cancel_entries.push((sid, pid, owner.clone()));
            }
        }
        for (sid, pid, owner) in cancel_entries {
            let ev = LifecycleEvent::PointerCancel {
                id: owner,
                pointer_id: pid,
            };
            on_lifecycle(&ev, self);
            events.push(ev);
            self.surface_capture.shift_remove(&(sid, pid));
            if sid == 0 {
                self.capture.shift_remove(&pid);
            }
        }

        // 2. Blur before unmount if focused node did not survive or became effectively hidden
        if let Some(foc) = self.focus.clone() {
            if !surviving(&foc) || is_effectively_hidden(&next, &foc) {
                let ev = LifecycleEvent::Blur { id: foc };
                on_lifecycle(&ev, self);
                events.push(ev);
                self.focus = None;
            }
        }

        // 3. Child-first unmount (reverse preorder of previous tree) while old tree is still readable
        let unmount_ids: Vec<InstanceId> = self
            .nodes
            .keys()
            .rev()
            .filter(|id| !surviving(id))
            .cloned()
            .collect();
        for id in unmount_ids {
            let ev = LifecycleEvent::Unmount { id };
            on_lifecycle(&ev, self);
            events.push(ev);
        }

        // Swap to new tree, then emit parent-first mounts
        let mount_ids: Vec<InstanceId> = preorder
            .iter()
            .filter(|id| !surviving(id))
            .cloned()
            .collect();
        self.nodes = next;
        self.root = Some(spec.id.clone());

        for id in mount_ids {
            let ev = LifecycleEvent::Mount { id };
            on_lifecycle(&ev, self);
            events.push(ev);
        }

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
            if is_effectively_hidden(&self.nodes, target) {
                return Err(UiError::code(
                    "hidden_focus",
                    format!("cannot focus hidden target {:?}", target),
                ));
            }
        }
        self.focus = id;
        Ok(())
    }

    pub fn set_capture(&mut self, pointer_id: u32, id: InstanceId) -> Result<(), UiError> {
        self.set_capture_on_surface(0, pointer_id, id)
    }

    pub fn set_capture_on_surface(
        &mut self,
        surface_id: u64,
        pointer_id: u32,
        id: InstanceId,
    ) -> Result<(), UiError> {
        if !self.nodes.contains_key(&id) {
            return Err(UiError::code(
                "unknown_capture",
                format!("unknown capture target {:?}", id),
            ));
        }
        if is_effectively_hidden(&self.nodes, &id) {
            return Err(UiError::code(
                "hidden_capture",
                format!("cannot capture hidden target {:?}", id),
            ));
        }
        if let Some(existing) = self.surface_capture.get(&(surface_id, pointer_id)) {
            if existing != &id {
                return Err(UiError::code(
                    "capture_conflict",
                    format!(
                        "pointer ({surface_id}, {pointer_id}) is already captured by {:?}",
                        existing
                    ),
                ));
            }
        }
        self.surface_capture
            .insert((surface_id, pointer_id), id.clone());
        if surface_id == 0 {
            self.capture.insert(pointer_id, id);
        }
        Ok(())
    }

    pub fn release_capture(&mut self, pointer_id: u32) {
        self.release_capture_on_surface(0, pointer_id);
    }

    pub fn release_capture_on_surface(&mut self, surface_id: u64, pointer_id: u32) {
        self.surface_capture.shift_remove(&(surface_id, pointer_id));
        if surface_id == 0 {
            self.capture.shift_remove(&pointer_id);
        }
    }

    pub fn capture_owner(&self, surface_id: u64, pointer_id: u32) -> Option<&InstanceId> {
        self.surface_capture.get(&(surface_id, pointer_id))
    }

    /// Whether another pointer than `pointer` (surface, pointer) has `id` captured, on any surface.
    pub fn is_captured_by_other(&self, pointer: (u64, u32), id: &InstanceId) -> bool {
        self.surface_capture
            .iter()
            .any(|(held_by, owner)| *held_by != pointer && owner == id)
    }

    pub fn is_node_effectively_hidden(&self, id: &InstanceId) -> bool {
        is_effectively_hidden(&self.nodes, id)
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
    pub instance_override: IndexMap<String, TypedValue>,
    pub binding: IndexMap<String, TypedValue>,
    pub runtime_debug: IndexMap<String, TypedValue>,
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
        "instance_override".into(),
        &input.instance_override,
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
    apply_layer(
        "runtime_debug".into(),
        &input.runtime_debug,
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

/// Topological reactive graph with cycle rejection, typed writable-ref authorization,
/// and strict host-authority write commit (`BIND-01`, `P1.4`).
pub struct ReactiveGraph {
    inputs: IndexMap<String, TypedValue>,
    path_revisions: IndexMap<String, u64>,
    computed: IndexMap<String, ComputedNode>,
    authorized_writable: IndexMap<String, Option<ValueType>>,
    pending_writes: Vec<HostWriteCommand>,
    in_flight_writes: IndexMap<String, TypedValue>,
    in_write_commit: bool,
    revision: u64,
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
            path_revisions: IndexMap::new(),
            computed: IndexMap::new(),
            authorized_writable: IndexMap::new(),
            pending_writes: Vec::new(),
            in_flight_writes: IndexMap::new(),
            in_write_commit: false,
            revision: 0,
        }
    }

    /// Monotonic input/computed revision counter for O(1) dirty-skip checks (`M8.5`).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn has_computed(&self) -> bool {
        !self.computed.is_empty()
    }

    pub(crate) fn is_computed(&self, path: &str) -> bool {
        self.computed.contains_key(path)
    }

    pub fn inputs(&self) -> &IndexMap<String, TypedValue> {
        &self.inputs
    }

    pub fn inputs_mut(&mut self) -> &mut IndexMap<String, TypedValue> {
        &mut self.inputs
    }

    pub fn path_revision(&self, path: &str) -> u64 {
        self.path_revisions.get(path).copied().unwrap_or(0)
    }

    pub fn set_input(&mut self, key: impl Into<String>, value: TypedValue) -> Result<(), UiError> {
        value
            .validate_finite()
            .map_err(|e| UiError::code("invalid_value", e))?;
        let k = key.into();
        self.in_flight_writes.shift_remove(&k);
        if self.inputs.get(&k) != Some(&value) {
            self.inputs.insert(k.clone(), value);
            self.revision = self.revision.wrapping_add(1);
            self.path_revisions.insert(k, self.revision);
        }
        Ok(())
    }

    /// Borrow a raw input value by binding path without cloning (`C1`).
    pub fn get_input(&self, path: &str) -> Option<&TypedValue> {
        self.inputs.get(path)
    }

    /// Return the current length of a list binding (`0` if absent or not a list, `C1`).
    pub fn list_len(&self, path: &str) -> usize {
        match self.inputs.get(path) {
            Some(TypedValue::List(items)) => items.len(),
            _ => 0,
        }
    }

    /// Incrementally append one item to a list binding in-place without cloning the full list (`C1`, `G-10`).
    pub fn list_push(&mut self, path: &str, item: TypedValue) -> Result<usize, UiError> {
        item.validate_finite()
            .map_err(|e| UiError::code("invalid_value", e))?;
        self.in_flight_writes.shift_remove(path);
        let entry = self
            .inputs
            .entry(path.to_string())
            .or_insert_with(|| TypedValue::List(Vec::new()));
        match entry {
            TypedValue::List(items) => {
                items.push(item);
                let len = items.len();
                self.revision = self.revision.wrapping_add(1);
                self.path_revisions.insert(path.to_string(), self.revision);
                Ok(len)
            }
            _ => {
                *entry = TypedValue::List(vec![item]);
                self.revision = self.revision.wrapping_add(1);
                self.path_revisions.insert(path.to_string(), self.revision);
                Ok(1)
            }
        }
    }

    /// Incrementally append a batch of items to a list binding in-place (`C1`, `G-10`).
    pub fn list_extend(
        &mut self,
        path: &str,
        new_items: Vec<TypedValue>,
    ) -> Result<usize, UiError> {
        for it in &new_items {
            it.validate_finite()
                .map_err(|e| UiError::code("invalid_value", e))?;
        }
        if new_items.is_empty() {
            return Ok(self.list_len(path));
        }
        self.in_flight_writes.shift_remove(path);
        let entry = self
            .inputs
            .entry(path.to_string())
            .or_insert_with(|| TypedValue::List(Vec::new()));
        match entry {
            TypedValue::List(items) => {
                items.extend(new_items);
                let len = items.len();
                self.revision = self.revision.wrapping_add(1);
                self.path_revisions.insert(path.to_string(), self.revision);
                Ok(len)
            }
            _ => {
                let len = new_items.len();
                *entry = TypedValue::List(new_items);
                self.revision = self.revision.wrapping_add(1);
                self.path_revisions.insert(path.to_string(), self.revision);
                Ok(len)
            }
        }
    }

    /// Incrementally splice a list binding in-place (`start`, `delete_count`, `insert` — `C1`, `G-10`).
    pub fn list_splice(
        &mut self,
        path: &str,
        start: usize,
        delete_count: usize,
        insert: Vec<TypedValue>,
    ) -> Result<usize, UiError> {
        for it in &insert {
            it.validate_finite()
                .map_err(|e| UiError::code("invalid_value", e))?;
        }
        if let Some(TypedValue::List(items)) = self.inputs.get(path) {
            let s = start.min(items.len());
            let e = s.saturating_add(delete_count).min(items.len());
            if s == e && insert.is_empty() {
                return Ok(items.len());
            }
        }
        self.in_flight_writes.shift_remove(path);
        let entry = self
            .inputs
            .entry(path.to_string())
            .or_insert_with(|| TypedValue::List(Vec::new()));
        if !matches!(entry, TypedValue::List(_)) {
            *entry = TypedValue::List(Vec::new());
        }
        if let TypedValue::List(items) = entry {
            let s = start.min(items.len());
            let e = s.saturating_add(delete_count).min(items.len());
            items.splice(s..e, insert);
            let len = items.len();
            self.revision = self.revision.wrapping_add(1);
            self.path_revisions.insert(path.to_string(), self.revision);
            return Ok(len);
        }
        Ok(0)
    }

    /// Incrementally remove one item at `index` from a list binding (`C1`, `G-10`).
    pub fn list_remove(&mut self, path: &str, index: usize) -> Option<TypedValue> {
        if let Some(TypedValue::List(items)) = self.inputs.get_mut(path) {
            if index < items.len() {
                self.in_flight_writes.shift_remove(path);
                let removed = items.remove(index);
                self.revision = self.revision.wrapping_add(1);
                self.path_revisions.insert(path.to_string(), self.revision);
                return Some(removed);
            }
        }
        None
    }

    /// Clear all items from a list binding in-place (`C1`, `G-10`).
    pub fn list_clear(&mut self, path: &str) {
        if let Some(TypedValue::List(items)) = self.inputs.get_mut(path) {
            if !items.is_empty() {
                self.in_flight_writes.shift_remove(path);
                items.clear();
                self.revision = self.revision.wrapping_add(1);
                self.path_revisions.insert(path.to_string(), self.revision);
            }
        }
    }

    pub fn authorize_writable(&mut self, path: impl Into<String>) {
        self.authorized_writable.insert(path.into(), None);
    }

    /// Authorize `path` as untyped writable ONLY if not already registered, preserving any
    /// explicit host `ValueType` constraint established via [`Self::authorize_writable_typed`].
    pub fn authorize_writable_if_absent(&mut self, path: impl Into<String>) {
        self.authorized_writable.entry(path.into()).or_insert(None);
    }

    /// Copy all writable authorizations (including explicit `ValueType` constraints) from another
    /// reactive graph (e.g. primary surface -> newly created secondary window surface).
    pub fn copy_writable_authorizations_from(&mut self, other: &ReactiveGraph) {
        for (path, ty) in &other.authorized_writable {
            self.authorized_writable.insert(path.clone(), ty.clone());
        }
    }

    /// Authorize a writable reference with an explicit declared `ValueType` (`P1.4`).
    pub fn authorize_writable_typed(&mut self, path: impl Into<String>, ty: ValueType) {
        self.authorized_writable.insert(path.into(), Some(ty));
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
        self.revision = self.revision.wrapping_add(1);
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

    /// Request a two-way `<->` write; rejects unauthorized refs, wrong types, and recursive
    /// setter re-entrancy (`BIND-01`, `P1.4`). Does NOT mutate `self.inputs` until the host
    /// explicitly acknowledges the write via `apply_host_ack`!
    pub fn request_write(&mut self, path: &str, value: TypedValue) -> Result<(), UiError> {
        let Some(expected_ty) = self.authorized_writable.get(path) else {
            return Err(UiError::code(
                "unauthorized_write",
                format!("writable binding '{path}' is not authorized by host"),
            ));
        };
        if self.in_write_commit {
            return Err(UiError::code(
                "recursive_write",
                "recursive two-way binding setter loop rejected",
            ));
        }
        value
            .validate_finite()
            .map_err(|e| UiError::code("invalid_value", e))?;
        if let Some(ty) = expected_ty {
            if !ty.matches(&value) {
                return Err(UiError::code(
                    "type_mismatch",
                    format!("writable binding '{path}' expected {ty:?}, got {value:?}"),
                ));
            }
        }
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

    /// Emit validated host write proposals at the frame boundary WITHOUT mutating `self.inputs`.
    /// Call `apply_host_ack` / `reject_host_write` (or `commit_with_host`) to apply host authority (`P1.4`).
    pub fn commit_writes(&mut self) -> Vec<HostWriteCommand> {
        let cmds = std::mem::take(&mut self.pending_writes);
        for c in &cmds {
            self.in_flight_writes
                .insert(c.path.clone(), c.value.clone());
        }
        cmds
    }

    /// Commit proposals through a host handler callback that may accept, normalize, or reject
    /// each write while rejecting re-entrant `request_write` recursion across the boundary (`P1.4`).
    pub fn commit_with_host<F>(
        &mut self,
        mut host_handler: F,
    ) -> Result<Vec<HostWriteCommand>, UiError>
    where
        F: FnMut(&HostWriteCommand, &mut ReactiveGraph) -> Result<Option<TypedValue>, UiError>,
    {
        let cmds = self.commit_writes();
        self.in_write_commit = true;
        let mut accepted = Vec::new();
        let mut result: Result<(), UiError> = Ok(());
        for cmd in cmds {
            match host_handler(&cmd, self) {
                Ok(Some(normalized)) => {
                    if let Err(e) = normalized.validate_finite() {
                        self.in_flight_writes.shift_remove(&cmd.path);
                        result = Err(UiError::code("invalid_value", e));
                        break;
                    }
                    if let Some(Some(expected_ty)) = self.authorized_writable.get(&cmd.path) {
                        if !expected_ty.matches(&normalized) {
                            self.in_flight_writes.shift_remove(&cmd.path);
                            result = Err(UiError::code(
                                "binding_type_mismatch",
                                format!(
                                    "host-normalized value for '{}' does not match declared {:?}",
                                    cmd.path, expected_ty
                                ),
                            ));
                            break;
                        }
                    }
                    self.in_flight_writes.shift_remove(&cmd.path);
                    self.inputs.insert(cmd.path.clone(), normalized.clone());
                    accepted.push(HostWriteCommand {
                        path: cmd.path,
                        value: normalized,
                    });
                }
                Ok(None) => {
                    self.in_flight_writes.shift_remove(&cmd.path);
                }
                Err(e) => {
                    self.in_flight_writes.shift_remove(&cmd.path);
                    result = Err(e);
                    break;
                }
            }
        }
        self.in_write_commit = false;
        result?;
        Ok(accepted)
    }

    /// Apply a host-acknowledged (optionally normalized) value after `commit_writes()` (`P1.4`).
    pub fn apply_host_ack(
        &mut self,
        path: &str,
        accepted_value: TypedValue,
    ) -> Result<(), UiError> {
        accepted_value
            .validate_finite()
            .map_err(|e| UiError::code("invalid_value", e))?;
        if let Some(Some(ty)) = self.authorized_writable.get(path) {
            if !ty.matches(&accepted_value) {
                return Err(UiError::code(
                    "type_mismatch",
                    format!("host ack for '{path}' failed type check ({ty:?})"),
                ));
            }
        }
        self.in_flight_writes.shift_remove(path);
        if self.inputs.get(path) != Some(&accepted_value) {
            self.inputs.insert(path.to_string(), accepted_value);
            self.revision = self.revision.wrapping_add(1);
            self.path_revisions.insert(path.to_string(), self.revision);
        }
        Ok(())
    }

    /// Reject an in-flight proposal so `self.inputs` remains untouched (`P1.4`).
    pub fn reject_host_write(&mut self, path: &str) {
        self.in_flight_writes.shift_remove(path);
    }

    pub fn in_flight_writes(&self) -> &IndexMap<String, TypedValue> {
        &self.in_flight_writes
    }

    pub(crate) fn inputs_and_in_flight_mut(
        &mut self,
    ) -> (
        &mut IndexMap<String, TypedValue>,
        &mut IndexMap<String, TypedValue>,
    ) {
        (&mut self.inputs, &mut self.in_flight_writes)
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
    handler: F,
) -> Result<DispatchResult, UiError>
where
    F: FnMut(&mut UiEvent),
{
    dispatch_event_on_surface(tree, 0, kind, hit_target, pointer_id, x, y, key, handler)
}

/// Surface-aware event dispatcher (`P1.5`): honors capture scoped to `(surface_id, pointer_id)`
/// so identical pointer IDs across separate windows/surfaces never cross-route.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_event_on_surface<F>(
    tree: &InstanceTree,
    surface_id: u64,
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
            tree.capture_owner(surface_id, pid)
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
    if tree.is_node_effectively_hidden(&effective_target) {
        return Err(UiError::code(
            "hidden_target",
            format!(
                "cannot dispatch event to hidden target {:?}",
                effective_target
            ),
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
    drag_target: InstanceId,
    scroll_target: InstanceId,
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
            target: target.clone(),
            drag_target: target.clone(),
            scroll_target: target,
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
        // and no single-pointer drag, scroll, or long-press has already been accepted (`P1.6`).
        if self.pointers.len() == 2 {
            let pts: Vec<&ActivePointer> = self.pointers.values().collect();
            let same_target = pts[0].target == pts[1].target;
            let locked_single = pts.iter().any(|p| {
                p.drag_state == RecognizerState::Accepted
                    || p.scroll_state == RecognizerState::Accepted
                    || p.long_press_state == RecognizerState::Accepted
            });
            if same_target && !locked_single {
                let d = (pts[0].last_x - pts[1].last_x).hypot(pts[0].last_y - pts[1].last_y);
                if d > 1.0 {
                    self.initial_pinch_dist = Some(d);
                }
            }
        }
    }

    /// Hierarchical gesture competition: child Drag target competes directly against ancestor
    /// Scroll target inside the same conflict group (`P1.6`, `EVENT-02`).
    #[allow(clippy::too_many_arguments)]
    pub fn pointer_down_hierarchy(
        &mut self,
        pointer_id: u32,
        child_drag_target: InstanceId,
        ancestor_scroll_target: InstanceId,
        x: f32,
        y: f32,
        now_ms: u64,
        allow_long_press: bool,
    ) {
        let ptr = ActivePointer {
            target: child_drag_target.clone(),
            drag_target: child_drag_target,
            scroll_target: ancestor_scroll_target,
            start_x: x,
            start_y: y,
            last_x: x,
            last_y: y,
            down_ms: now_ms,
            allow_drag: true,
            allow_long_press,
            click_state: RecognizerState::Possible,
            drag_state: RecognizerState::Possible,
            scroll_state: RecognizerState::Possible,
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

        // Multi-touch pinch arbitration (`P1.6`): accepting pinch REJECTS Click, LongPress,
        // Drag, and Scroll on ALL participating pointers so releasing in either order or
        // advancing `tick()` NEVER double-fires Click or LongPress!
        if self.pointers.len() == 2 {
            if let Some(init_d) = self.initial_pinch_dist {
                let pts: Vec<(f32, f32, InstanceId)> = self
                    .pointers
                    .values()
                    .map(|p| (p.last_x, p.last_y, p.target.clone()))
                    .collect();
                for p in self.pointers.values_mut() {
                    p.click_state = RecognizerState::Rejected;
                    p.long_press_state = RecognizerState::Rejected;
                    p.drag_state = RecognizerState::Rejected;
                    p.scroll_state = RecognizerState::Rejected;
                }
                let cur_d = (pts[0].0 - pts[1].0).hypot(pts[0].1 - pts[1].1);
                let scale = (cur_d / init_d).clamp(0.1, 10.0);
                let act = GestureAction {
                    kind: GestureKind::Pinch,
                    target: pts[0].2.clone(),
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
                    target: p.drag_target.clone(),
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
                    target: p.scroll_target.clone(),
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
                    target: p.scroll_target.clone(),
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
                    target: p.drag_target.clone(),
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
