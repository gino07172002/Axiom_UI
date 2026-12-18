//! Transactional Patch Engine, Scopes, Atomic Commit & Monotonic Undo/Redo
//! (`PATCH-01`, `PATCH-02`, `PATCH-03`).

use crate::compiler::compile_document;
use crate::parser::{parse_aul, parse_kv_prop, tokenize_line};
use axiom_ui_core::{
    ActionRef, AuthorDocument, Catalog, CompiledTemplate, ComponentDef, IrNode, PropValue, SkinDef,
    SourceSpan, StyleDef, TypedValue, UiError, SCHEMA_VERSION,
};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

/// Explicit target scope for mutations (`SPECIFICATION.md` §7.4, `PATCH-03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EditScope {
    #[default]
    DocumentNode,
    ComponentDef,
    StyleDef,
    SkinDef,
    InstanceOverride,
    RuntimeDebug,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PatchOp {
    SetProp {
        id: String,
        prop: String,
        value: PropValue,
    },
    /// Atomic relative numeric adjustment (`#inspector w+=40`, `#slider value-=0.5`, `M9`).
    AdjustProp {
        id: String,
        prop: String,
        delta: f64,
    },
    UnsetProp {
        id: String,
        prop: String,
    },
    SetText {
        id: String,
        value: PropValue,
    },
    SetBinding {
        id: String,
        bind: Option<String>,
    },
    SetAction {
        id: String,
        action: Option<ActionRef>,
    },
    InsertNode {
        parent_id: String,
        #[serde(default)]
        index: Option<usize>,
        node: IrNode,
    },
    MoveNode {
        id: String,
        new_parent_id: String,
        #[serde(default)]
        index: Option<usize>,
    },
    RemoveNode {
        id: String,
    },
    UpsertStyle {
        style: StyleDef,
    },
    RemoveStyle {
        name: String,
    },
    UpsertComponent {
        component: ComponentDef,
    },
    RemoveComponent {
        name: String,
    },
    UpsertSkin {
        skin: SkinDef,
    },
    RemoveSkin {
        name: String,
    },
    SetTheme {
        theme: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatchTransaction {
    pub scope: EditScope,
    pub document_id: String,
    pub expected_rev: u64,
    pub schema_version: u32,
    pub ops: Vec<PatchOp>,
}

impl PatchTransaction {
    pub fn document(document_id: impl Into<String>, expected_rev: u64, ops: Vec<PatchOp>) -> Self {
        Self {
            scope: EditScope::DocumentNode,
            document_id: document_id.into(),
            expected_rev,
            schema_version: SCHEMA_VERSION,
            ops,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatchReceipt {
    pub document_id: String,
    pub scope: EditScope,
    pub from_rev: u64,
    pub to_rev: u64,
    pub ops_applied: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum JournalEvent {
    Patch(PatchTransaction),
    Undo { resulting_rev: u64 },
    Redo { resulting_rev: u64 },
}

pub type InstanceOverrideMap = IndexMap<String, IndexMap<String, PropValue>>;
type HistorySnapshot = (AuthorDocument, InstanceOverrideMap);

/// Authoring store with atomic validation, monotonic revision history, scope-isolated
/// instance overrides, and runtime-debug isolation (`PATCH-01..03`, `P2.2`).
#[derive(Debug, Clone)]
pub struct DocumentStore {
    catalog: Catalog,
    initial_doc: AuthorDocument,
    doc: AuthorDocument,
    compiled: CompiledTemplate,
    /// Scope-isolated per-instance overrides (`EditScope::InstanceOverride`); never mutate `self.doc`!
    instance_overrides: InstanceOverrideMap,
    history: Vec<HistorySnapshot>,
    redo_stack: Vec<HistorySnapshot>,
    journal: Vec<JournalEvent>,
    /// Strictly separated from persisted `AuthorDocument` (`PATCH-03`).
    runtime_debug_overrides: InstanceOverrideMap,
}

impl DocumentStore {
    pub fn from_document(doc: AuthorDocument, catalog: Catalog) -> Result<Self, UiError> {
        let compiled = compile_document(&doc, &catalog)?;
        Ok(Self {
            catalog,
            initial_doc: doc.clone(),
            doc,
            compiled,
            instance_overrides: IndexMap::new(),
            history: Vec::new(),
            redo_stack: Vec::new(),
            journal: Vec::new(),
            runtime_debug_overrides: IndexMap::new(),
        })
    }

    pub fn from_aul(
        document_id: impl Into<String>,
        src: &str,
        catalog: Catalog,
    ) -> Result<Self, UiError> {
        let doc = parse_aul(document_id, src, &catalog)?;
        Self::from_document(doc, catalog)
    }

    pub fn revision(&self) -> u64 {
        self.doc.revision
    }

    pub fn document(&self) -> &AuthorDocument {
        &self.doc
    }

    pub fn initial_document(&self) -> &AuthorDocument {
        &self.initial_doc
    }

    pub fn compiled(&self) -> &CompiledTemplate {
        &self.compiled
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn journal(&self) -> &[JournalEvent] {
        &self.journal
    }

    /// Runtime-only debug override — NEVER alters persisted `AuthorDocument` or author revision (`PATCH-03`).
    pub fn set_runtime_debug_override(
        &mut self,
        node_id: impl Into<String>,
        prop: impl Into<String>,
        value: PropValue,
    ) -> Result<(), UiError> {
        let prop_str = prop.into();
        let spec = self.catalog.property(&prop_str).ok_or_else(|| {
            UiError::code("unknown_property", format!("unknown property '{prop_str}'"))
        })?;
        value
            .validate_finite()
            .map_err(|e| UiError::code("invalid_value", e))?;
        if let PropValue::Literal(tv) = &value {
            spec.validate_value(tv)
                .map_err(|e| UiError::code("type_mismatch", e))?;
        }
        self.runtime_debug_overrides
            .entry(node_id.into())
            .or_default()
            .insert(spec.id.clone(), value);
        Ok(())
    }

    pub fn runtime_debug_overrides(&self) -> &IndexMap<String, IndexMap<String, PropValue>> {
        &self.runtime_debug_overrides
    }

    pub fn instance_overrides(&self) -> &IndexMap<String, IndexMap<String, PropValue>> {
        &self.instance_overrides
    }

    pub fn clear_runtime_debug_overrides(&mut self) {
        self.runtime_debug_overrides.clear();
    }

    /// Apply a transaction atomically: either ALL ops validate & compile, or ZERO state changes (`PATCH-01`, `PATCH-02`).
    pub fn apply(&mut self, tx: PatchTransaction) -> Result<PatchReceipt, UiError> {
        if tx.scope == EditScope::RuntimeDebug {
            return Err(UiError::code(
                "scope_mismatch",
                "RuntimeDebug edits must use set_runtime_debug_override, not persisted document transactions",
            ));
        }
        if tx.schema_version != self.doc.schema_version {
            return Err(UiError::code(
                "schema_mismatch",
                format!(
                    "expected schema_version {}, got {}",
                    self.doc.schema_version, tx.schema_version
                ),
            ));
        }
        if tx.document_id != self.doc.document_id {
            return Err(UiError::code(
                "document_mismatch",
                format!(
                    "expected document_id '{}', got '{}'",
                    self.doc.document_id, tx.document_id
                ),
            ));
        }
        if tx.expected_rev != self.doc.revision {
            return Err(UiError::code(
                "revision_conflict",
                format!(
                    "stale revision: expected {}, current {}",
                    tx.expected_rev, self.doc.revision
                ),
            ));
        }

        // Work exclusively on cloned drafts; original state is untouched until validation/compilation succeeds.
        let mut draft = self.doc.clone();
        let mut draft_overrides = self.instance_overrides.clone();
        for op in &tx.ops {
            validate_op_scope(tx.scope, op)?;
            if tx.scope == EditScope::InstanceOverride {
                apply_instance_override_op(
                    &self.compiled,
                    &mut draft_overrides,
                    op,
                    &self.catalog,
                )?;
            } else {
                apply_op(&mut draft, op, &self.catalog)?;
            }
        }
        draft.revision = self.doc.revision + 1;

        // Full re-compile validates IDs, references, component cycles, tokens, expressions, and property types.
        let next_compiled = compile_document(&draft, &self.catalog)?;

        let from_rev = self.doc.revision;
        let to_rev = draft.revision;
        let ops_applied = tx.ops.len();
        let scope = tx.scope;

        self.history
            .push((self.doc.clone(), self.instance_overrides.clone()));
        self.redo_stack.clear();
        self.doc = draft;
        self.instance_overrides = draft_overrides;
        self.compiled = next_compiled;
        self.journal.push(JournalEvent::Patch(tx));

        Ok(PatchReceipt {
            document_id: self.doc.document_id.clone(),
            scope,
            from_rev,
            to_rev,
            ops_applied,
        })
    }

    /// Parse and apply an AUL text patch (`patch rev=N:` or `patch document rev=N:`).
    pub fn apply_patch_aul(&mut self, patch_src: &str) -> Result<PatchReceipt, UiError> {
        let tx = parse_patch_aul(&self.doc.document_id, patch_src, &self.catalog)?;
        self.apply(tx)
    }

    /// Undo restores the prior document & instance-override state with a FRESH monotonic revision (`PATCH-02`).
    pub fn undo(&mut self) -> Result<u64, UiError> {
        let Some((mut prev_doc, prev_ov)) = self.history.pop() else {
            return Err(UiError::code("nothing_to_undo", "undo history is empty"));
        };
        let next_rev = self.doc.revision + 1;
        prev_doc.revision = next_rev;
        let compiled = compile_document(&prev_doc, &self.catalog)?;
        self.redo_stack
            .push((self.doc.clone(), self.instance_overrides.clone()));
        self.doc = prev_doc;
        self.instance_overrides = prev_ov;
        self.compiled = compiled;
        self.journal.push(JournalEvent::Undo {
            resulting_rev: next_rev,
        });
        Ok(next_rev)
    }

    /// Redo reapplies an undone state with a FRESH monotonic revision.
    pub fn redo(&mut self) -> Result<u64, UiError> {
        let Some((mut next_doc, next_ov)) = self.redo_stack.pop() else {
            return Err(UiError::code("nothing_to_redo", "redo stack is empty"));
        };
        let next_rev = self.doc.revision + 1;
        next_doc.revision = next_rev;
        let compiled = compile_document(&next_doc, &self.catalog)?;
        self.history
            .push((self.doc.clone(), self.instance_overrides.clone()));
        self.doc = next_doc;
        self.instance_overrides = next_ov;
        self.compiled = compiled;
        self.journal.push(JournalEvent::Redo {
            resulting_rev: next_rev,
        });
        Ok(next_rev)
    }

    /// Deterministic replay from `initial_doc` + `journal` (`PATCH-03`).
    pub fn replay_from_journal(
        initial_doc: AuthorDocument,
        journal: &[JournalEvent],
        catalog: Catalog,
    ) -> Result<Self, UiError> {
        let mut store = Self::from_document(initial_doc, catalog)?;
        for evt in journal {
            match evt {
                JournalEvent::Patch(tx) => {
                    store.apply(tx.clone())?;
                }
                JournalEvent::Undo { .. } => {
                    store.undo()?;
                }
                JournalEvent::Redo { .. } => {
                    store.redo()?;
                }
            }
        }
        Ok(store)
    }
}

fn validate_op_scope(scope: EditScope, op: &PatchOp) -> Result<(), UiError> {
    match (scope, op) {
        (
            EditScope::DocumentNode,
            PatchOp::SetProp { .. }
            | PatchOp::AdjustProp { .. }
            | PatchOp::UnsetProp { .. }
            | PatchOp::SetText { .. }
            | PatchOp::SetBinding { .. }
            | PatchOp::SetAction { .. }
            | PatchOp::InsertNode { .. }
            | PatchOp::MoveNode { .. }
            | PatchOp::RemoveNode { .. }
            | PatchOp::SetTheme { .. },
        ) => Ok(()),
        (EditScope::InstanceOverride, PatchOp::SetProp { .. } | PatchOp::UnsetProp { .. }) => {
            Ok(())
        }
        (EditScope::StyleDef, PatchOp::UpsertStyle { .. } | PatchOp::RemoveStyle { .. }) => Ok(()),
        (
            EditScope::ComponentDef,
            PatchOp::UpsertComponent { .. } | PatchOp::RemoveComponent { .. },
        ) => Ok(()),
        (EditScope::SkinDef, PatchOp::UpsertSkin { .. } | PatchOp::RemoveSkin { .. }) => Ok(()),
        _ => Err(UiError::code(
            "scope_violation",
            format!("operation {op:?} is not permitted in scope {scope:?}"),
        )),
    }
}

fn apply_instance_override_op(
    compiled: &CompiledTemplate,
    overrides: &mut IndexMap<String, IndexMap<String, PropValue>>,
    op: &PatchOp,
    catalog: &Catalog,
) -> Result<(), UiError> {
    match op {
        PatchOp::SetProp { id, prop, value } => {
            if matches!(prop.as_str(), "__proto__" | "constructor" | "prototype") {
                return Err(UiError::code("invalid_property", "forbidden property key"));
            }
            if compiled.node_by_id(id).is_none() {
                return Err(UiError::code(
                    "unknown_id",
                    format!("unknown instance/node ID '#{id}'"),
                ));
            }
            let spec = catalog.property(prop).ok_or_else(|| {
                UiError::code("unknown_property", format!("unknown property '{prop}'"))
            })?;
            value
                .validate_finite()
                .map_err(|e| UiError::code("invalid_value", e))?;
            if let PropValue::Literal(tv) = value {
                spec.validate_value(tv)
                    .map_err(|e| UiError::code("type_mismatch", e))?;
            }
            overrides
                .entry(id.clone())
                .or_default()
                .insert(spec.id.clone(), value.clone());
        }
        PatchOp::UnsetProp { id, prop } => {
            let spec = catalog.property(prop).ok_or_else(|| {
                UiError::code("unknown_property", format!("unknown property '{prop}'"))
            })?;
            if let Some(map) = overrides.get_mut(id) {
                map.shift_remove(&spec.id);
                if map.is_empty() {
                    overrides.shift_remove(id);
                }
            }
        }
        _ => {
            return Err(UiError::code(
                "scope_violation",
                "only SetProp/UnsetProp are permitted in InstanceOverride scope",
            ));
        }
    }
    Ok(())
}

fn apply_op(doc: &mut AuthorDocument, op: &PatchOp, catalog: &Catalog) -> Result<(), UiError> {
    match op {
        PatchOp::SetProp { id, prop, value } => {
            if matches!(prop.as_str(), "__proto__" | "constructor" | "prototype") {
                return Err(UiError::code("invalid_property", "forbidden property key"));
            }
            let spec = catalog.property(prop).ok_or_else(|| {
                UiError::code("unknown_property", format!("unknown property '{prop}'"))
            })?;
            value
                .validate_finite()
                .map_err(|e| UiError::code("invalid_value", e))?;
            if let PropValue::Literal(tv) = value {
                spec.validate_value(tv)
                    .map_err(|e| UiError::code("type_mismatch", e))?;
            }
            let node = doc
                .root
                .find_by_id_mut(id)
                .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
            node.props.insert(spec.id.clone(), value.clone());
        }
        PatchOp::AdjustProp { id, prop, delta } => {
            if !delta.is_finite() {
                return Err(UiError::code(
                    "invalid_value",
                    "relative delta must be finite",
                ));
            }
            let spec = catalog.property(prop).ok_or_else(|| {
                UiError::code("unknown_property", format!("unknown property '{prop}'"))
            })?;
            let node = doc
                .root
                .find_by_id_mut(id)
                .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
            let cur = node
                .props
                .get(&spec.id)
                .and_then(|pv| match pv {
                    PropValue::Literal(tv) => Some(tv.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| spec.default.clone());
            let next_tv = match cur {
                TypedValue::Length(axiom_ui_core::Length::Px(v)) => {
                    let nv = (v as f64) + delta;
                    if !nv.is_finite() {
                        return Err(UiError::code(
                            "invalid_value",
                            "adjusted length is non-finite",
                        ));
                    }
                    TypedValue::Length(axiom_ui_core::Length::Px(nv as f32))
                }
                TypedValue::Float(v) => {
                    let nv = v + delta;
                    if !nv.is_finite() {
                        return Err(UiError::code(
                            "invalid_value",
                            "adjusted float is non-finite",
                        ));
                    }
                    TypedValue::Float(nv)
                }
                TypedValue::Int(v) => {
                    let nv = (v as f64) + delta;
                    if !nv.is_finite() {
                        return Err(UiError::code("invalid_value", "adjusted int is non-finite"));
                    }
                    TypedValue::Int(nv.round() as i64)
                }
                other => {
                    return Err(UiError::code(
                        "type_mismatch",
                        format!(
                            "AdjustProp requires numeric/px property on '#{id}.{}', got {other:?}",
                            spec.id
                        ),
                    ));
                }
            };
            spec.validate_value(&next_tv)
                .map_err(|e| UiError::code("invalid_value", e))?;
            node.props
                .insert(spec.id.clone(), PropValue::Literal(next_tv));
        }
        PatchOp::UnsetProp { id, prop } => {
            let spec = catalog.property(prop).ok_or_else(|| {
                UiError::code("unknown_property", format!("unknown property '{prop}'"))
            })?;
            let node = doc
                .root
                .find_by_id_mut(id)
                .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
            node.props.shift_remove(&spec.id);
        }
        PatchOp::SetText { id, value } => {
            let node = doc
                .root
                .find_by_id_mut(id)
                .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
            let supports = catalog
                .node_kind(&node.kind)
                .map(|k| k.supports_text)
                .unwrap_or(false);
            if !supports {
                return Err(UiError::code(
                    "unsupported_text",
                    format!("text is not supported on node kind '{}'", node.kind),
                ));
            }
            match value {
                PropValue::Literal(TypedValue::String(_)) | PropValue::Binding(_) => {
                    node.positional = Some(value.clone());
                }
                _ => {
                    return Err(UiError::code(
                        "type_mismatch",
                        "SetText requires string literal or binding",
                    ));
                }
            }
        }
        PatchOp::SetBinding { id, bind } => {
            let node = doc
                .root
                .find_by_id_mut(id)
                .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
            node.bind = bind.clone();
        }
        PatchOp::SetAction { id, action } => {
            let node = doc
                .root
                .find_by_id_mut(id)
                .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
            node.action = action.clone();
        }
        PatchOp::InsertNode {
            parent_id,
            index,
            node,
        } => {
            let parent = doc.root.find_by_id_mut(parent_id).ok_or_else(|| {
                UiError::code("unknown_id", format!("unknown parent ID '#{parent_id}'"))
            })?;
            let idx = index.unwrap_or(parent.children.len());
            if idx > parent.children.len() {
                return Err(UiError::code(
                    "invalid_index",
                    format!(
                        "insert index {idx} out of bounds (len={})",
                        parent.children.len()
                    ),
                ));
            }
            parent.children.insert(idx, node.clone());
        }
        PatchOp::RemoveNode { id } => {
            if doc.root.id.as_deref() == Some(id.as_str()) {
                return Err(UiError::code(
                    "cannot_remove_root",
                    "cannot remove root node",
                ));
            }
            if take_node_by_id(&mut doc.root, id).is_none() {
                return Err(UiError::code(
                    "unknown_id",
                    format!("unknown node ID '#{id}'"),
                ));
            }
        }
        PatchOp::MoveNode {
            id,
            new_parent_id,
            index,
        } => {
            if doc.root.id.as_deref() == Some(id.as_str()) {
                return Err(UiError::code("cannot_move_root", "cannot move root node"));
            }
            // Reject moving a node into itself or its own descendant (`PATCH-02` cycle protection)
            let moving_ref = doc
                .root
                .find_by_id(id)
                .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
            if moving_ref.find_by_id(new_parent_id).is_some() {
                return Err(UiError::code(
                    "structural_cycle",
                    format!("cannot move '#{id}' into its own descendant '#{new_parent_id}'"),
                ));
            }
            if doc.root.find_by_id(new_parent_id).is_none() {
                return Err(UiError::code(
                    "unknown_id",
                    format!("unknown destination parent ID '#{new_parent_id}'"),
                ));
            }
            let extracted = take_node_by_id(&mut doc.root, id)
                .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
            let dst = doc.root.find_by_id_mut(new_parent_id).unwrap();
            let idx = index.unwrap_or(dst.children.len());
            if idx > dst.children.len() {
                return Err(UiError::code(
                    "invalid_index",
                    format!(
                        "move index {idx} out of bounds (len={})",
                        dst.children.len()
                    ),
                ));
            }
            dst.children.insert(idx, extracted);
        }
        PatchOp::UpsertStyle { style } => {
            doc.styles.insert(style.name.clone(), style.clone());
        }
        PatchOp::RemoveStyle { name } => {
            if doc.styles.shift_remove(name).is_none() {
                return Err(UiError::code(
                    "unknown_style",
                    format!("unknown style '{name}'"),
                ));
            }
        }
        PatchOp::UpsertComponent { component } => {
            doc.components
                .insert(component.name.clone(), component.clone());
        }
        PatchOp::RemoveComponent { name } => {
            if doc.components.shift_remove(name).is_none() {
                return Err(UiError::code(
                    "unknown_component",
                    format!("unknown component '{name}'"),
                ));
            }
        }
        PatchOp::UpsertSkin { skin } => {
            doc.skins.insert(skin.name.clone(), skin.clone());
        }
        PatchOp::RemoveSkin { name } => {
            if doc.skins.shift_remove(name).is_none() {
                return Err(UiError::code(
                    "unknown_skin",
                    format!("unknown skin '{name}'"),
                ));
            }
        }
        PatchOp::SetTheme { theme } => {
            doc.theme = theme.clone();
        }
    }
    Ok(())
}

fn take_node_by_id(parent: &mut IrNode, target_id: &str) -> Option<IrNode> {
    if let Some(pos) = parent
        .children
        .iter()
        .position(|c| c.id.as_deref() == Some(target_id))
    {
        return Some(parent.children.remove(pos));
    }
    for child in &mut parent.children {
        if let Some(found) = take_node_by_id(child, target_id) {
            return Some(found);
        }
    }
    None
}

/// Parse AUL patch syntax (supports both v0.2 `patch rev=N:` and v1 `patch document rev=N:`).
pub fn parse_patch_aul(
    document_id: impl Into<String>,
    src: &str,
    catalog: &Catalog,
) -> Result<PatchTransaction, UiError> {
    let owned: Vec<(u32, String)> = src
        .split('\n')
        .enumerate()
        .map(|(i, l)| {
            (
                (i + 1) as u32,
                l.strip_suffix('\r').unwrap_or(l).to_string(),
            )
        })
        .filter(|(_, l)| !l.trim().is_empty() && !l.trim().starts_with("//"))
        .collect();
    if owned.is_empty() {
        return Err(UiError::code("syntax_error", "empty patch"));
    }

    let (hdr_line, hdr_text) = &owned[0];
    let hdr_span = SourceSpan::new(*hdr_line, 1, hdr_text.len() as u32 + 1, 0, hdr_text.len());
    let hdr_trimmed = hdr_text.trim();
    let Some(hdr_body) = hdr_trimmed
        .strip_prefix("patch ")
        .and_then(|s| s.strip_suffix(':'))
    else {
        return Err(UiError::with_span(
            "syntax_error",
            "expected 'patch [document|style|component] rev=N:'",
            hdr_span,
        ));
    };
    let hdr_tokens = tokenize_line(hdr_body, hdr_span)?;
    let mut scope = EditScope::DocumentNode;
    let mut expected_rev: Option<u64> = None;
    for tok in &hdr_tokens {
        if let Some(r) = tok.strip_prefix("rev=") {
            expected_rev =
                Some(r.parse::<u64>().map_err(|_| {
                    UiError::with_span("syntax_error", "invalid rev number", hdr_span)
                })?);
        } else {
            scope = match tok.as_str() {
                "document" => EditScope::DocumentNode,
                "style" => EditScope::StyleDef,
                "component" => EditScope::ComponentDef,
                "override" => EditScope::InstanceOverride,
                "runtime" => EditScope::RuntimeDebug,
                other => {
                    return Err(UiError::with_span(
                        "syntax_error",
                        format!("unknown patch scope '{other}'"),
                        hdr_span,
                    ));
                }
            };
        }
    }
    let Some(expected_rev) = expected_rev else {
        return Err(UiError::with_span(
            "syntax_error",
            "missing rev=N in patch header",
            hdr_span,
        ));
    };

    let mut ops = Vec::new();
    for (line_no, raw) in &owned[1..] {
        let span = SourceSpan::new(*line_no, 1, raw.len() as u32 + 1, 0, raw.len());
        if !raw.starts_with("  ") || raw.starts_with("   ") {
            return Err(UiError::with_span(
                "indentation_error",
                "patch operations must be indented by exactly 2 spaces",
                span,
            ));
        }
        let tokens = tokenize_line(raw.trim(), span)?;
        if tokens.is_empty() {
            continue;
        }
        match tokens[0].as_str() {
            "set" => {
                if tokens.len() < 3 {
                    return Err(UiError::with_span(
                        "syntax_error",
                        "expected 'set #id prop=val...'",
                        span,
                    ));
                }
                let id = parse_hash_id(&tokens[1], span)?;
                parse_set_assignments(&id, &tokens[2..], span, catalog, &mut ops)?;
            }
            "remove" => {
                if tokens.len() != 2 {
                    return Err(UiError::with_span(
                        "syntax_error",
                        "expected 'remove #id'",
                        span,
                    ));
                }
                let id = parse_hash_id(&tokens[1], span)?;
                ops.push(PatchOp::RemoveNode { id });
            }
            "move" => {
                if tokens.len() < 3 {
                    return Err(UiError::with_span(
                        "syntax_error",
                        "expected 'move #id parent=#dst [index=N]'",
                        span,
                    ));
                }
                let id = parse_hash_id(&tokens[1], span)?;
                let mut new_parent = None;
                let mut index = None;
                for tok in &tokens[2..] {
                    if let Some(p) = tok.strip_prefix("parent=") {
                        new_parent = Some(parse_hash_id(p, span)?);
                    } else if let Some(idx_s) = tok.strip_prefix("index=") {
                        index = Some(idx_s.parse::<usize>().map_err(|_| {
                            UiError::with_span("syntax_error", "invalid move index", span)
                        })?);
                    } else {
                        return Err(UiError::with_span(
                            "syntax_error",
                            format!("unexpected token '{tok}' in move"),
                            span,
                        ));
                    }
                }
                let new_parent_id = new_parent.ok_or_else(|| {
                    UiError::with_span("syntax_error", "missing parent=#dst in move", span)
                })?;
                ops.push(PatchOp::MoveNode {
                    id,
                    new_parent_id,
                    index,
                });
            }
            other if other.starts_with('#') => {
                // v0.2 compact syntax: `  #id w=300 text="After"`
                let id = parse_hash_id(other, span)?;
                parse_set_assignments(&id, &tokens[1..], span, catalog, &mut ops)?;
            }
            other => {
                return Err(UiError::with_span(
                    "syntax_error",
                    format!("unknown patch verb '{other}'"),
                    span,
                ));
            }
        }
    }

    Ok(PatchTransaction {
        scope,
        document_id: document_id.into(),
        expected_rev,
        schema_version: SCHEMA_VERSION,
        ops,
    })
}

fn parse_hash_id(tok: &str, span: SourceSpan) -> Result<String, UiError> {
    let Some(id) = tok.strip_prefix('#') else {
        return Err(UiError::with_span(
            "syntax_error",
            format!("expected '#id', got '{tok}'"),
            span,
        ));
    };
    if id.is_empty() {
        return Err(UiError::with_span("syntax_error", "empty '#id'", span));
    }
    Ok(id.to_string())
}

fn parse_set_assignments(
    id: &str,
    tokens: &[String],
    span: SourceSpan,
    catalog: &Catalog,
    ops: &mut Vec<PatchOp>,
) -> Result<(), UiError> {
    for tok in tokens {
        if let Some((raw_k, raw_v)) = tok.split_once("+=").or_else(|| tok.split_once("-=")) {
            let is_sub = tok.contains("-=") && !tok.contains("+=");
            let canon_k = catalog
                .resolve_property_id(raw_k)
                .ok_or_else(|| {
                    UiError::with_span(
                        "unknown_property",
                        format!("unknown property '{raw_k}'"),
                        span,
                    )
                })?
                .to_string();
            let mag: f64 = raw_v.trim().parse().map_err(|_| {
                UiError::with_span(
                    "invalid_value",
                    format!("invalid numeric delta '{raw_v}'"),
                    span,
                )
            })?;
            let delta = if is_sub { -mag } else { mag };
            if !delta.is_finite() {
                return Err(UiError::with_span(
                    "invalid_value",
                    "relative delta must be finite",
                    span,
                ));
            }
            ops.push(PatchOp::AdjustProp {
                id: id.to_string(),
                prop: canon_k,
                delta,
            });
            continue;
        }
        let Some((k, v)) = tok.split_once('=') else {
            return Err(UiError::with_span(
                "syntax_error",
                format!("expected key=value, got '{tok}'"),
                span,
            ));
        };
        if v == "unset" {
            ops.push(PatchOp::UnsetProp {
                id: id.to_string(),
                prop: k.to_string(),
            });
        } else if k == "text" {
            let pv = crate::parser::parse_generic_prop_value(v, span)?;
            ops.push(PatchOp::SetText {
                id: id.to_string(),
                value: pv,
            });
        } else {
            let (canon_k, pv) = parse_kv_prop(tok, span, catalog, true)?;
            ops.push(PatchOp::SetProp {
                id: id.to_string(),
                prop: canon_k,
                value: pv,
            });
        }
    }
    Ok(())
}
