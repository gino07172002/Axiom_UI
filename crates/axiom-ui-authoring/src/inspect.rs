//! Read-Only Bounded AI Inspection, Provenance, `why`, Diff & Replay API (`AI-01`, `SPECIFICATION.md` §7.4).
//!
//! Strictly immutable (`&DocumentStore`): queries NEVER mutate author or runtime state.

use crate::patch::DocumentStore;
use axiom_ui_core::{
    resolve_property, AuthorDocument, CascadeInput, IrNode, LayoutOutput, PropResolution,
    PropValue, Rect, SourceSpan, TypedValue, UiError,
};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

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
    pub total_matching: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NodeQuery {
    pub kind: Option<String>,
    pub class: Option<String>,
    pub id_prefix: Option<String>,
    pub limit: usize,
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

/// Strictly read-only AI inspector over a `DocumentStore` (`AI-01`).
pub struct AiInspector<'a> {
    store: &'a DocumentStore,
    layout: Option<&'a LayoutOutput>,
}

impl<'a> AiInspector<'a> {
    pub fn new(store: &'a DocumentStore) -> Self {
        Self {
            store,
            layout: None,
        }
    }

    pub fn with_layout(mut self, layout: &'a LayoutOutput) -> Self {
        self.layout = Some(layout);
        self
    }

    /// Bounded tree traversal with explicit `max_depth`, `limit`, and pagination `cursor` (`AI-01`).
    pub fn tree(&self, max_depth: usize, limit: usize, cursor: usize) -> BoundedTreePage {
        let mut all = Vec::new();
        fn collect(
            n: &IrNode,
            depth: usize,
            max_depth: usize,
            path: String,
            out: &mut Vec<TreeSummaryNode>,
        ) {
            out.push(TreeSummaryNode {
                id: n.id.clone(),
                kind: n.kind.clone(),
                depth,
                path: path.clone(),
                classes: n.classes.clone(),
                child_count: n.children.len(),
            });
            if depth >= max_depth {
                return;
            }
            for (i, c) in n.children.iter().enumerate() {
                let cpath = if let Some(ref cid) = c.id {
                    format!("{path}/#{cid}")
                } else {
                    format!("{path}/[{i}]")
                };
                collect(c, depth + 1, max_depth, cpath, out);
            }
        }
        collect(
            &self.store.compiled().root,
            0,
            max_depth,
            "/root".into(),
            &mut all,
        );
        let total = all.len();
        let cap = limit.max(1);
        let items: Vec<TreeSummaryNode> = all.into_iter().skip(cursor).take(cap).collect();
        let consumed = cursor + items.len();
        let truncated = consumed < total;
        BoundedTreePage {
            document_id: self.store.document().document_id.clone(),
            revision: self.store.revision(),
            items,
            next_cursor: truncated.then_some(consumed),
            total_matching: total,
            truncated,
        }
    }

    /// Bounded search by kind / class / id prefix (`AI-01`).
    pub fn find(&self, q: &NodeQuery) -> Vec<TreeSummaryNode> {
        let page = self.tree(usize::MAX, usize::MAX, 0);
        let cap = if q.limit == 0 { 64 } else { q.limit };
        page.items
            .into_iter()
            .filter(|item| {
                if let Some(ref k) = q.kind {
                    if &item.kind != k {
                        return false;
                    }
                }
                if let Some(ref c) = q.class {
                    if !item.classes.contains(c) {
                        return false;
                    }
                }
                if let Some(ref pref) = q.id_prefix {
                    if !item.id.as_deref().is_some_and(|id| id.starts_with(pref)) {
                        return false;
                    }
                }
                true
            })
            .take(cap)
            .collect()
    }

    /// Detailed typed inspection for one stable author ID (`AI-01`).
    pub fn inspect(&self, id: &str) -> Result<NodeInspection, UiError> {
        let node = self
            .store
            .compiled()
            .node_by_id(id)
            .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
        let layout_rect = self.layout.and_then(|lo| lo.rects.get(id).copied());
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
            runtime_override_active,
        })
    }

    /// Computed style & full provenance trace for `(id, prop)` (`AI-01`, `PROP-01`).
    pub fn style(&self, id: &str, prop: &str) -> Result<PropResolution, UiError> {
        let node = self
            .store
            .compiled()
            .node_by_id(id)
            .ok_or_else(|| UiError::code("unknown_id", format!("unknown node ID '#{id}'")))?;
        let spec = self.store.catalog().property(prop).ok_or_else(|| {
            UiError::code("unknown_property", format!("unknown property '{prop}'"))
        })?;
        let canon = spec.id.clone();

        let mut input = CascadeInput::default();
        input.defaults.insert(canon.clone(), spec.default.clone());

        for cls in &node.classes {
            if let Some(st) = self.store.compiled().styles.get(cls) {
                let mut map = IndexMap::new();
                if let Some(PropValue::Literal(tv)) = st.props.get(&canon) {
                    map.insert(canon.clone(), tv.clone());
                }
                input.styles.push((cls.clone(), map));
            }
        }
        if let Some(PropValue::Literal(tv)) = node.props.get(&canon) {
            input.local.insert(canon.clone(), tv.clone());
        }
        if let Some(rt_map) = self.store.runtime_debug_overrides().get(id) {
            if let Some(PropValue::Literal(tv)) = rt_map.get(&canon) {
                input.binding.insert(canon.clone(), tv.clone());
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
                    if let PropValue::Binding(p) = v {
                        factors.push(format!("prop {k} bound to @{p}"));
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

    /// Compact deterministic diff between two revisions of an `AuthorDocument` (`AI-01`).
    pub fn diff(before: &AuthorDocument, after: &AuthorDocument) -> Vec<DiffEntry> {
        let mut out = Vec::new();
        if before.theme != after.theme {
            out.push(DiffEntry {
                path: "/theme".into(),
                change: format!("{} -> {}", before.theme, after.theme),
            });
        }
        diff_nodes(&before.root, &after.root, "/root", &mut out);
        out
    }
}

fn diff_nodes(a: &IrNode, b: &IrNode, path: &str, out: &mut Vec<DiffEntry>) {
    if a.kind != b.kind {
        out.push(DiffEntry {
            path: format!("{path}/kind"),
            change: format!("{} -> {}", a.kind, b.kind),
        });
    }
    if a.positional != b.positional {
        out.push(DiffEntry {
            path: format!("{path}/positional"),
            change: format!("{:?} -> {:?}", a.positional, b.positional),
        });
    }
    for (k, v) in &b.props {
        match a.props.get(k) {
            Some(old) if old == v => {}
            Some(old) => out.push(DiffEntry {
                path: format!("{path}/props/{k}"),
                change: format!("{old:?} -> {v:?}"),
            }),
            None => out.push(DiffEntry {
                path: format!("{path}/props/{k}"),
                change: format!("+ {v:?}"),
            }),
        }
    }
    for k in a.props.keys() {
        if !b.props.contains_key(k) {
            out.push(DiffEntry {
                path: format!("{path}/props/{k}"),
                change: "- removed".into(),
            });
        }
    }
    let common = a.children.len().min(b.children.len());
    for i in 0..common {
        let label = b.children[i]
            .id
            .as_deref()
            .map(|id| format!("{path}/#{id}"))
            .unwrap_or_else(|| format!("{path}/[{i}]"));
        diff_nodes(&a.children[i], &b.children[i], &label, out);
    }
    if a.children.len() != b.children.len() {
        out.push(DiffEntry {
            path: format!("{path}/children.len"),
            change: format!("{} -> {}", a.children.len(), b.children.len()),
        });
    }
}
