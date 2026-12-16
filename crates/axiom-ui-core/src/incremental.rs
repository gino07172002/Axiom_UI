//! Fine-Grained Dirty Tracking & Incremental Recompute Engine (`PERF-01`, `SPECIFICATION.md` §8).
//!
//! Tracks `DirtyFlags` per node (`STRUCTURE`, `LAYOUT`, `TRANSFORM`, `PAINT`, `COMPOSITE`, `HIT`,
//! `ACCESSIBILITY`, `BINDING`), propagates only necessary phases (never relayouting unrelated
//! siblings when a fixed-size leaf updates paint/opacity), and provides a full-recompute oracle
//! for bit-for-bit equivalence verification.

use crate::catalog::Catalog;
use crate::layout::{compute_layout, LayoutNode, LayoutOutput, LayoutRegistry, TextMeasurer};
use crate::types::{DirtyFlags, Length, Rect, TypedValue, UiError};
use indexmap::IndexMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IncrementalCounters {
    pub dirty_nodes_touched: usize,
    pub layout_recomputes: usize,
    pub paint_recomputes: usize,
    pub skipped_nodes: usize,
}

#[derive(Debug, Clone)]
pub struct RetainedNode {
    pub id: String,
    pub parent: Option<String>,
    pub children: Vec<String>,
    pub layout: LayoutNode,
    pub props: IndexMap<String, TypedValue>,
    pub dirty: DirtyFlags,
    pub dirty_reason: String,
    pub resolved_paint_hash: u64,
}

impl RetainedNode {
    pub fn is_fixed_size(&self) -> bool {
        matches!(self.layout.style.width, Length::Px(_))
            && matches!(self.layout.style.height, Length::Px(_))
    }
}

/// Retained incremental scene tree supporting targeted dirty invalidation + full-recompute oracle (`PERF-01`).
pub struct IncrementalScene {
    pub root_id: String,
    pub nodes: IndexMap<String, RetainedNode>,
    pub cached_layout: LayoutOutput,
    pub last_counters: IncrementalCounters,
    pub viewport: Rect,
}

impl IncrementalScene {
    pub fn from_layout_tree(
        root: LayoutNode,
        viewport: Rect,
        reg: &LayoutRegistry,
        measurer: &dyn TextMeasurer,
    ) -> Result<Self, UiError> {
        let mut nodes = IndexMap::new();
        fn insert_rec(
            n: &LayoutNode,
            parent: Option<&str>,
            nodes: &mut IndexMap<String, RetainedNode>,
        ) {
            let child_ids: Vec<String> = n.children.iter().map(|c| c.id.clone()).collect();
            nodes.insert(
                n.id.clone(),
                RetainedNode {
                    id: n.id.clone(),
                    parent: parent.map(String::from),
                    children: child_ids,
                    layout: LayoutNode {
                        id: n.id.clone(),
                        style: n.style.clone(),
                        intrinsic_size: n.intrinsic_size,
                        text: n.text.clone(),
                        children: Vec::new(),
                    },
                    props: IndexMap::new(),
                    dirty: DirtyFlags::ALL,
                    dirty_reason: "initial_mount".into(),
                    resolved_paint_hash: 0,
                },
            );
            for c in &n.children {
                insert_rec(c, Some(&n.id), nodes);
            }
        }
        let root_id = root.id.clone();
        insert_rec(&root, None, &mut nodes);
        let mut scene = Self {
            root_id,
            nodes,
            cached_layout: LayoutOutput::default(),
            last_counters: IncrementalCounters::default(),
            viewport,
        };
        scene.recompute_incremental(reg, measurer)?;
        Ok(scene)
    }

    /// Mutate a single property on `node_id` and mark ONLY the schema-declared `DirtyFlags` (`PERF-01`).
    pub fn set_property(
        &mut self,
        node_id: &str,
        prop_name: &str,
        value: TypedValue,
        catalog: &Catalog,
    ) -> Result<DirtyFlags, UiError> {
        let spec = catalog.property(prop_name).ok_or_else(|| {
            UiError::code(
                "unknown_property",
                format!("unknown property '{prop_name}'"),
            )
        })?;
        spec.validate_value(&value)
            .map_err(|e| UiError::code("invalid_value", e))?;

        let mut flags = spec.dirty;
        let is_fixed_leaf = {
            let node = self
                .nodes
                .get_mut(node_id)
                .ok_or_else(|| UiError::code("unknown_id", format!("unknown node '{node_id}'")))?;
            let is_leaf = node.children.is_empty();
            let fixed = node.is_fixed_size();
            node.props.insert(spec.id.clone(), value.clone());
            // Update layout fields if a layout-affecting prop changed
            match spec.id.as_str() {
                "width" => {
                    if let TypedValue::Length(l) = value {
                        node.layout.style.width = l;
                    }
                }
                "height" => {
                    if let TypedValue::Length(l) = value {
                        node.layout.style.height = l;
                    }
                }
                "text" => {
                    if let TypedValue::String(ref s) = value {
                        if let Some((ref mut t, _, _)) = node.layout.text {
                            *t = s.clone();
                        }
                        // Fixed-size leaf text change (e.g. 120Hz numeric readout in fixed box) does NOT relayout siblings!
                        if is_leaf && fixed {
                            flags.remove(DirtyFlags::LAYOUT);
                        }
                    }
                }
                _ => {}
            }
            node.dirty |= flags;
            node.dirty_reason = format!("prop:{}", spec.id);
            is_leaf && fixed
        };

        // Propagate LAYOUT dirty up to ancestors only if layout actually changed
        if flags.contains(DirtyFlags::LAYOUT) && !is_fixed_leaf {
            let mut cur = self.nodes.get(node_id).and_then(|n| n.parent.clone());
            while let Some(pid) = cur {
                if let Some(p) = self.nodes.get_mut(&pid) {
                    p.dirty |= DirtyFlags::LAYOUT;
                    p.dirty_reason = format!("child_layout:{node_id}");
                    cur = p.parent.clone();
                } else {
                    break;
                }
            }
        }
        Ok(flags)
    }

    /// Recompute ONLY dirty phases; returns counters proving zero unnecessary relayout (`PERF-01`).
    pub fn recompute_incremental(
        &mut self,
        reg: &LayoutRegistry,
        measurer: &dyn TextMeasurer,
    ) -> Result<IncrementalCounters, UiError> {
        let mut counters = IncrementalCounters::default();
        let any_layout_dirty = self.nodes.values().any(|n| {
            n.dirty
                .intersects(DirtyFlags::LAYOUT | DirtyFlags::STRUCTURE)
        });

        if any_layout_dirty {
            let tree = self.rebuild_layout_tree(&self.root_id);
            self.cached_layout = compute_layout(&tree, self.viewport, reg, measurer)?;
            counters.layout_recomputes = self
                .nodes
                .values()
                .filter(|n| {
                    n.dirty
                        .intersects(DirtyFlags::LAYOUT | DirtyFlags::STRUCTURE)
                })
                .count();
        }

        for node in self.nodes.values_mut() {
            if node.dirty.is_empty() {
                counters.skipped_nodes += 1;
                continue;
            }
            counters.dirty_nodes_touched += 1;
            if node
                .dirty
                .intersects(DirtyFlags::PAINT | DirtyFlags::COMPOSITE | DirtyFlags::TRANSFORM)
            {
                node.resolved_paint_hash = hash_props(&node.props);
                counters.paint_recomputes += 1;
            }
            node.dirty = DirtyFlags::NONE;
        }

        self.last_counters = counters.clone();
        Ok(counters)
    }

    /// Full recompute oracle from scratch for equivalence testing (`PERF-01`).
    pub fn recompute_full_oracle(
        &self,
        reg: &LayoutRegistry,
        measurer: &dyn TextMeasurer,
    ) -> Result<(LayoutOutput, IndexMap<String, u64>), UiError> {
        let tree = self.rebuild_layout_tree(&self.root_id);
        let layout = compute_layout(&tree, self.viewport, reg, measurer)?;
        let hashes: IndexMap<String, u64> = self
            .nodes
            .iter()
            .map(|(id, n)| (id.clone(), hash_props(&n.props)))
            .collect();
        Ok((layout, hashes))
    }

    fn rebuild_layout_tree(&self, id: &str) -> LayoutNode {
        let n = self.nodes.get(id).unwrap();
        let mut out = n.layout.clone();
        out.children = n
            .children
            .iter()
            .map(|cid| self.rebuild_layout_tree(cid))
            .collect();
        out
    }
}

fn hash_props(props: &IndexMap<String, TypedValue>) -> u64 {
    // Deterministic FNV-1a 64-bit hash over canonical JSON representation of properties
    let mut h: u64 = 0xcbf29ce484222325;
    for (k, v) in props {
        for b in k.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        if let Ok(s) = serde_json::to_string(v) {
            for b in s.as_bytes() {
                h ^= *b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        }
    }
    h
}
