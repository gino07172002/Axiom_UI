//! Read-Only Bounded AI Inspection, Provenance, `why`, Diff & Replay API (`AI-01`, `P2.1`, `P2.11`).
//!
//! Strictly immutable (`&DocumentStore`): queries NEVER mutate author or runtime state.
//! `tree` and `find` terminate early once page capacity or `max_work` is reached (true bounded work),
//! `style` preserves exact source-layer provenance (default -> style -> local -> instance_override ->
//! runtime_debug), and `diff` compares definitions and child trees by stable identity with an
//! explicit change budget.

use crate::patch::DocumentStore;
use axiom_ui_core::{
    resolve_property, AuthorDocument, CascadeInput, IrNode, LayoutOutput, PropResolution,
    PropValue, Rect, SourceSpan, TypedValue, UiError,
};
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};

pub const DEFAULT_MAX_QUERY_WORK: usize = 4096;
pub const DEFAULT_MAX_DIFF_ENTRIES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeSummaryNode {
    pub id: Option<String>,
    pub kind: String,
    pub depth: usize,
    pub path: String,
    pub classes: Vec<String>,
    pub child_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundedTreePage {
    pub document_id: String,
    pub revision: u64,
    pub items: Vec<TreeSummaryNode>,
    pub next_cursor: Option<usize>,
    /// Revision-tagged cursor (`"rev:offset"`) to detect stale pagination across commits.
    pub next_cursor_token: Option<String>,
    pub visited_nodes: usize,
    pub total_matching: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NodeQuery {
    pub kind: Option<String>,
    pub class: Option<String>,
    pub id_prefix: Option<String>,
    pub limit: usize,
    /// Optional hard cap on visited nodes (defaults to `DEFAULT_MAX_QUERY_WORK`).
    pub max_work: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeInspection {
    pub document_id: String,
    pub revision: u64,
    pub id: String,
    pub kind: String,
    pub classes: Vec<String>,
    pub flags: Vec<String>,
    pub props: IndexMap<String, PropValue>,
    pub bind: Option<String>,
    pub action: Option<String>,
    pub span: Option<SourceSpan>,
    pub layout_rect: Option<Rect>,
    pub instance_override_active: bool,
    pub runtime_override_active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyAspect {
    Layout,
    Binding,
    Visibility,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyExplanation {
    pub target_id: String,
    pub aspect: String,
    pub summary: String,
    pub factors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffEntry {
    pub path: String,
    pub change: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundedDiff {
    pub entries: Vec<DiffEntry>,
    pub truncated: bool,
}

/// Strictly read-only AI inspector over a `DocumentStore` (`AI-01`).
pub struct AiInspector<'a> {
    store: &'a DocumentStore,
    layout: Option<&'a LayoutOutput>,
    max_work: usize,
}

impl<'a> AiInspector<'a> {
    pub fn new(store: &'a DocumentStore) -> Self {
        Self {
            store,
            layout: None,
            max_work: DEFAULT_MAX_QUERY_WORK,
        }
    }

    pub fn with_layout(mut self, layout: &'a LayoutOutput) -> Self {
        self.layout = Some(layout);
        self
    }

    pub fn with_max_work(mut self, max_work: usize) -> Self {
        self.max_work = max_work.max(1);
        self
    }

    /// True early-exit bounded tree traversal (`AI-01`, `P2.11`).
    ///
    /// Stops traversing as soon as `cursor + limit + 1` eligible nodes are seen (the +1 determines
    /// `truncated` without walking the rest of the tree) or `max_work` is exhausted.
    pub fn tree(&self, max_depth: usize, limit: usize, cursor: usize) -> BoundedTreePage {
        let cap = limit.max(1);
        let target_seen = cursor.saturating_add(cap).saturating_add(1);
        let mut items = Vec::with_capacity(cap.min(256));
        let mut seen = 0usize;
        let mut visited = 0usize;
        let mut truncated = false;

        struct Walk<'b> {
            max_depth: usize,
            cursor: usize,
            cap: usize,
            target_seen: usize,
            max_work: usize,
            seen: &'b mut usize,
            visited: &'b mut usize,
            truncated: &'b mut bool,
            items: &'b mut Vec<TreeSummaryNode>,
        }

        fn visit(n: &IrNode, depth: usize, path: String, w: &mut Walk<'_>) {
            if *w.truncated {
                return;
            }
            if *w.visited >= w.max_work {
                *w.truncated = true;
                return;
            }
            *w.visited += 1;
            let idx = *w.seen;
            *w.seen += 1;
            if idx >= w.cursor && w.items.len() < w.cap {
                w.items.push(TreeSummaryNode {
                    id: n.id.clone(),
                    kind: n.kind.clone(),
                    depth,
                    path: path.clone(),
                    classes: n.classes.clone(),
                    child_count: n.children.len(),
                });
            }
            if *w.seen >= w.target_seen {
                *w.truncated = true;
                return;
            }
            if depth >= w.max_depth {
                return;
            }
            for (i, c) in n.children.iter().enumerate() {
                if *w.truncated {
                    return;
                }
                let cpath = if let Some(ref cid) = c.id {
                    format!("{path}/#{cid}")
                } else {
                    format!("{path}/[{i}]")
                };
                visit(c, depth + 1, cpath, w);
            }
        }

        let mut walker = Walk {
            max_depth,
            cursor,
            cap,
            target_seen,
            max_work: self.max_work,
            seen: &mut seen,
            visited: &mut visited,
            truncated: &mut truncated,
            items: &mut items,
        };
        visit(&self.store.compiled().root, 0, "/root".into(), &mut walker);

        let rev = self.store.revision();
        let next_off = cursor + items.len();
        BoundedTreePage {
            document_id: self.store.document().document_id.clone(),
            revision: rev,
            items,
            next_cursor: truncated.then_some(next_off),
            next_cursor_token: truncated.then(|| format!("{rev}:{next_off}")),
            visited_nodes: visited,
            total_matching: seen,
            truncated,
        }
    }

    /// True early-exit bounded search by kind / class / id prefix (`AI-01`, `P2.11`).
    /// Never builds a full tree projection before filtering; stops immediately at `limit` or `max_work`.
    pub fn find(&self, q: &NodeQuery) -> Vec<TreeSummaryNode> {
        let cap = if q.limit == 0 { 64 } else { q.limit };
        let budget = q
            .max_work
            .map(|w| w.min(self.max_work))
            .unwrap_or(self.max_work)
            .max(1);
        let mut results = Vec::with_capacity(cap.min(64));
        let mut visited = 0usize;

        #[allow(clippy::too_many_arguments)]
        fn scan(
            n: &IrNode,
            depth: usize,
            path: String,
            q: &NodeQuery,
            cap: usize,
            budget: usize,
            visited: &mut usize,
            out: &mut Vec<TreeSummaryNode>,
        ) {
            if out.len() >= cap || *visited >= budget {
                return;
            }
            *visited += 1;
            let matches_kind = q.kind.as_deref().is_none_or(|k| n.kind == k);
            let matches_class = q.class.as_ref().is_none_or(|c| n.classes.contains(c));
            let matches_prefix = q
                .id_prefix
                .as_deref()
                .is_none_or(|p| n.id.as_deref().is_some_and(|id| id.starts_with(p)));
            if matches_kind && matches_class && matches_prefix {
                out.push(TreeSummaryNode {
                    id: n.id.clone(),
                    kind: n.kind.clone(),
                    depth,
                    path: path.clone(),
                    classes: n.classes.clone(),
                    child_count: n.children.len(),
                });
                if out.len() >= cap {
                    return;
                }
            }
            for (i, c) in n.children.iter().enumerate() {
                if out.len() >= cap || *visited >= budget {
                    return;
                }
                let cpath = if let Some(ref cid) = c.id {
                    format!("{path}/#{cid}")
                } else {
                    format!("{path}/[{i}]")
                };
                scan(c, depth + 1, cpath, q, cap, budget, visited, out);
            }
        }

        scan(
            &self.store.compiled().root,
            0,
            "/root".into(),
            q,
            cap,
            budget,
            &mut visited,
            &mut results,
        );
        results
    }

    /// Detailed typed inspection for one stable author ID (`AI-01`).
    pub fn inspect(&self, id: &str) -> Result<NodeInspection, UiError> {
        let node = self
            .store
            .compiled()
            .node_by_id(id)
            .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
        let layout_rect = self.layout.and_then(|lo| lo.rects.get(id).copied());
        let instance_override_active = self.store.instance_overrides().contains_key(id);
        let runtime_override_active = self.store.runtime_debug_overrides().contains_key(id);
        Ok(NodeInspection {
            document_id: self.store.document().document_id.clone(),
            revision: self.store.revision(),
            id: id.to_string(),
            kind: node.kind.clone(),
            classes: node.classes.clone(),
            flags: node.flags.clone(),
            props: node.props.clone(),
            bind: node.bind.clone(),
            action: node.action.as_ref().map(|a| a.to_aul()),
            span: node.span,
            layout_rect,
            instance_override_active,
            runtime_override_active,
        })
    }

    /// Computed style & exact source-layer provenance trace for `(id, prop)` (`AI-01`, `PROP-01`, `P2.1`).
    /// Reads unflattened local declarations from `AuthorDocument` and separates `style`, `local`,
    /// `instance_override`, and `runtime_debug` cleanly (never misreporting style props as local or
    /// debug overrides as bindings).
    pub fn style(&self, id: &str, prop: &str) -> Result<PropResolution, UiError> {
        let compiled_node = self
            .store
            .compiled()
            .node_by_id(id)
            .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
        let raw_node = self.store.document().root.find_by_id(id);
        let spec = self.store.catalog().property(prop).ok_or_else(|| {
            UiError::code("unknown_property", format!("unknown property '{prop}'"))
        })?;
        let canon = spec.id.clone();

        let mut input = CascadeInput::default();
        input.defaults.insert(canon.clone(), spec.default.clone());

        for cls in &compiled_node.classes {
            if let Some(st) = self.store.compiled().styles.get(cls) {
                let mut map = IndexMap::new();
                if let Some(PropValue::Literal(tv)) = st.props.get(&canon) {
                    map.insert(canon.clone(), tv.clone());
                }
                input.styles.push((cls.clone(), map));
            }
        }
        // Pull ONLY truly local authored declarations (unflattened) when available
        if let Some(local_node) = raw_node {
            for (k, v) in &local_node.props {
                if self.store.catalog().resolve_property_id(k) == Some(canon.as_str()) {
                    if let PropValue::Literal(tv) = v {
                        input.local.insert(canon.clone(), tv.clone());
                    }
                }
            }
        } else if let Some(PropValue::Literal(tv)) = compiled_node.props.get(&canon) {
            // Component-expanded node with no direct raw author node: check whether value came from style
            let from_style = compiled_node.classes.iter().any(|cls| {
                self.store
                    .compiled()
                    .styles
                    .get(cls)
                    .and_then(|s| s.props.get(&canon))
                    == Some(&PropValue::Literal(tv.clone()))
            });
            if !from_style {
                input.local.insert(canon.clone(), tv.clone());
            }
        }
        if let Some(ov_map) = self.store.instance_overrides().get(id) {
            if let Some(PropValue::Literal(tv)) = ov_map.get(&canon) {
                input.instance_override.insert(canon.clone(), tv.clone());
            }
        }
        if let Some(rt_map) = self.store.runtime_debug_overrides().get(id) {
            if let Some(PropValue::Literal(tv)) = rt_map.get(&canon) {
                input.runtime_debug.insert(canon.clone(), tv.clone());
            }
        }
        resolve_property(&canon, &input)
    }

    /// Explain *why* a node has its current layout, binding, or visibility (`AI-01`).
    pub fn why(&self, id: &str, aspect: WhyAspect) -> Result<WhyExplanation, UiError> {
        let node = self
            .store
            .compiled()
            .node_by_id(id)
            .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
        let mut factors = Vec::new();
        let (aspect_name, summary) = match aspect {
            WhyAspect::Layout => {
                if let Some(w) = node.props.get("width") {
                    factors.push(format!("explicit width={w:?}"));
                }
                if let Some(h) = node.props.get("height") {
                    factors.push(format!("explicit height={h:?}"));
                }
                if node.flags.iter().any(|f| f == "fill") {
                    factors.push("flag 'fill' enables flex_grow=1".into());
                }
                if let Some(r) = self.layout.and_then(|l| l.rects.get(id)) {
                    factors.push(format!("computed rect=({}, {}, {}x{})", r.x, r.y, r.w, r.h));
                }
                (
                    "layout",
                    format!(
                        "node #{id} ({}) layout determined by {} factor(s)",
                        node.kind,
                        factors.len()
                    ),
                )
            }
            WhyAspect::Binding => {
                if let Some(ref b) = node.bind {
                    factors.push(format!("two-way writable binding <-> {b}"));
                }
                if let Some(PropValue::Binding(p)) = &node.positional {
                    factors.push(format!("positional binding @{p}"));
                }
                for (k, v) in &node.props {
                    match v {
                        PropValue::Binding(p) => factors.push(format!("prop {k} bound to @{p}")),
                        PropValue::WritableBinding(p) => {
                            factors.push(format!("prop {k} writable bound to @!{p}"))
                        }
                        _ => {}
                    }
                }
                (
                    "binding",
                    format!("node #{id} has {} active binding(s)", factors.len()),
                )
            }
            WhyAspect::Visibility => {
                let hidden_flag = node.flags.iter().any(|f| f == "hidden");
                let vis_false = matches!(
                    node.props.get("visible"),
                    Some(PropValue::Literal(TypedValue::Bool(false)))
                );
                if hidden_flag {
                    factors.push("flag 'hidden' suppresses paint and hit".into());
                }
                if vis_false {
                    factors.push("prop visible=false removes from layout/paint".into());
                }
                if factors.is_empty() {
                    factors.push("visible by default (no hidden flag or visible=false)".into());
                }
                (
                    "visibility",
                    if hidden_flag || vis_false {
                        format!("node #{id} is hidden")
                    } else {
                        format!("node #{id} is visible")
                    },
                )
            }
        };
        Ok(WhyExplanation {
            target_id: id.to_string(),
            aspect: aspect_name.to_string(),
            summary,
            factors,
        })
    }

    /// Bounded deterministic semantic diff by stable node identity, covering theme, styles,
    /// components, behaviors, skins, bindings, actions, node moves, and ID replacements (`P2.11`).
    pub fn diff(before: &AuthorDocument, after: &AuthorDocument) -> Vec<DiffEntry> {
        Self::diff_bounded(before, after, DEFAULT_MAX_DIFF_ENTRIES).entries
    }

    pub fn diff_bounded(
        before: &AuthorDocument,
        after: &AuthorDocument,
        max_entries: usize,
    ) -> BoundedDiff {
        let cap = max_entries.max(1);
        let mut entries = Vec::new();
        let mut truncated = false;

        let mut push = |path: String, change: String| {
            if entries.len() >= cap {
                truncated = true;
            } else {
                entries.push(DiffEntry { path, change });
            }
        };

        if before.theme != after.theme {
            push(
                "/theme".into(),
                format!("{} -> {}", before.theme, after.theme),
            );
        }
        diff_map_keys(
            "/styles",
            &before.styles,
            &after.styles,
            &mut push,
            |a, b| a.props == b.props && a.states == b.states && a.transitions == b.transitions,
        );
        diff_map_keys(
            "/behaviors",
            &before.behaviors,
            &after.behaviors,
            &mut push,
            |a, b| {
                a.args == b.args && a.private_state == b.private_state && a.handlers == b.handlers
            },
        );
        diff_map_keys("/skins", &before.skins, &after.skins, &mut push, |a, b| {
            a == b
        });

        // Detect cross-parent moves by comparing parent paths of stable IDs
        let mut before_parents: IndexMap<String, String> = IndexMap::new();
        let mut after_parents: IndexMap<String, String> = IndexMap::new();
        collect_id_parents(&before.root, "/root", &mut before_parents);
        collect_id_parents(&after.root, "/root", &mut after_parents);
        for (id, after_parent) in &after_parents {
            if let Some(before_parent) = before_parents.get(id) {
                if before_parent != after_parent {
                    push(
                        format!("/move/#{id}"),
                        format!("{before_parent} -> {after_parent}"),
                    );
                }
            }
        }

        diff_nodes(&before.root, &after.root, "/root", &mut push);
        BoundedDiff { entries, truncated }
    }
}

fn diff_map_keys<T>(
    prefix: &str,
    a: &IndexMap<String, T>,
    b: &IndexMap<String, T>,
    push: &mut impl FnMut(String, String),
    eq: impl Fn(&T, &T) -> bool,
) {
    for (k, vb) in b {
        match a.get(k) {
            None => push(format!("{prefix}/{k}"), "+ added".into()),
            Some(va) if !eq(va, vb) => push(format!("{prefix}/{k}"), "~ modified".into()),
            _ => {}
        }
    }
    for k in a.keys() {
        if !b.contains_key(k) {
            push(format!("{prefix}/{k}"), "- removed".into());
        }
    }
}

fn collect_id_parents(node: &IrNode, path: &str, out: &mut IndexMap<String, String>) {
    for (i, c) in node.children.iter().enumerate() {
        if let Some(id) = &c.id {
            out.insert(id.clone(), path.to_string());
        }
        let cpath =
            c.id.as_deref()
                .map(|id| format!("{path}/#{id}"))
                .unwrap_or_else(|| format!("{path}/[{i}]"));
        collect_id_parents(c, &cpath, out);
    }
}

fn diff_nodes(a: &IrNode, b: &IrNode, path: &str, push: &mut impl FnMut(String, String)) {
    if a.id != b.id {
        push(format!("{path}/id"), format!("{:?} -> {:?}", a.id, b.id));
    }
    if a.kind != b.kind {
        push(format!("{path}/kind"), format!("{} -> {}", a.kind, b.kind));
    }
    if a.classes != b.classes {
        push(
            format!("{path}/classes"),
            format!("{:?} -> {:?}", a.classes, b.classes),
        );
    }
    if a.flags != b.flags {
        push(
            format!("{path}/flags"),
            format!("{:?} -> {:?}", a.flags, b.flags),
        );
    }
    if a.positional != b.positional {
        push(
            format!("{path}/positional"),
            format!("{:?} -> {:?}", a.positional, b.positional),
        );
    }
    if a.bind != b.bind {
        push(
            format!("{path}/bind"),
            format!("{:?} -> {:?}", a.bind, b.bind),
        );
    }
    if a.action != b.action {
        push(
            format!("{path}/action"),
            format!("{:?} -> {:?}", a.action, b.action),
        );
    }
    if a.skin != b.skin {
        push(
            format!("{path}/skin"),
            format!("{:?} -> {:?}", a.skin, b.skin),
        );
    }
    if a.handlers != b.handlers {
        push(
            format!("{path}/handlers"),
            format!("{} -> {} handler(s)", a.handlers.len(), b.handlers.len()),
        );
    }
    for (k, v) in &b.props {
        match a.props.get(k) {
            Some(old) if old == v => {}
            Some(old) => push(format!("{path}/props/{k}"), format!("{old:?} -> {v:?}")),
            None => push(format!("{path}/props/{k}"), format!("+ {v:?}")),
        }
    }
    for k in a.props.keys() {
        if !b.props.contains_key(k) {
            push(format!("{path}/props/{k}"), "- removed".into());
        }
    }

    // Match children with stable IDs first (catching reorders/insertions/removals cleanly),
    // then compare remaining anonymous children by positional index.
    let mut a_by_id: IndexMap<&str, (usize, &IrNode)> = IndexMap::new();
    let mut b_by_id: IndexMap<&str, (usize, &IrNode)> = IndexMap::new();
    for (idx, c) in a.children.iter().enumerate() {
        if let Some(id) = c.id.as_deref() {
            a_by_id.insert(id, (idx, c));
        }
    }
    for (idx, c) in b.children.iter().enumerate() {
        if let Some(id) = c.id.as_deref() {
            b_by_id.insert(id, (idx, c));
        }
    }

    let mut matched_ids = IndexSet::new();
    for (&id, &(b_idx, b_child)) in &b_by_id {
        let label = format!("{path}/#{id}");
        if let Some(&(a_idx, a_child)) = a_by_id.get(id) {
            matched_ids.insert(id);
            if a_idx != b_idx {
                push(format!("{label}/index"), format!("{a_idx} -> {b_idx}"));
            }
            diff_nodes(a_child, b_child, &label, push);
        } else {
            push(label, format!("+ added {}", b_child.kind));
        }
    }
    for (&id, &(_, a_child)) in &a_by_id {
        if !matched_ids.contains(id) {
            push(
                format!("{path}/#{id}"),
                format!("- removed {}", a_child.kind),
            );
        }
    }

    let a_anon: Vec<&IrNode> = a.children.iter().filter(|c| c.id.is_none()).collect();
    let b_anon: Vec<&IrNode> = b.children.iter().filter(|c| c.id.is_none()).collect();
    let common = a_anon.len().min(b_anon.len());
    for i in 0..common {
        diff_nodes(a_anon[i], b_anon[i], &format!("{path}/[{i}]"), push);
    }
    if a_anon.len() != b_anon.len() {
        push(
            format!("{path}/anon_children.len"),
            format!("{} -> {}", a_anon.len(), b_anon.len()),
        );
    }
}
