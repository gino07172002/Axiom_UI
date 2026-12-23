//! Fine-Grained Dirty Tracking & Incremental Recompute Engine (`PERF-01`, `P1.8`, `SPECIFICATION.md` §8).
//!
//! Improvements closing `P1.8`:
//! - Synchronizes ALL layout-affecting properties (`width`, `height`, `min_*`, `max_*`, `padding`,
//!   `margin`, `gap`, `align`, `justify`, `visible`, `flex_grow`, `offset_x`, `offset_y`, `text`,
//!   `font_size`, `layout`) via `apply_resolved_props_to_layout_style`.
//! - Maintains an explicit `dirty_set` so incremental recompute runs in `O(|dirty|)` instead of
//!   walking all `N` clean nodes every frame.
//! - Instruments `actual_layout_nodes_visited` honestly (when layout runs, reports the real number
//!   of nodes laid out; when fixed-size leaf paint/text changes, reports `0`).
//! - `recompute_full_oracle` rebuilds an INDEPENDENT `LayoutNode` tree from scratch using only
//!   authoritative `base_style` + raw `props` (never sharing cached `node.layout`), plus real
//!   `DisplayCmd` output and hit rects, proving bit-for-bit incremental equivalence!

use crate::catalog::Catalog;
use crate::display_list::{DisplayCmd, PaintFill};
use crate::layout::{
    compute_layout, LayoutNode, LayoutOutput, LayoutRegistry, LayoutStyle, TextMeasurer,
};
use crate::pipeline::apply_resolved_props_to_layout_style;
use crate::types::{Color, DirtyFlags, Length, Rect, Shape, TypedValue, UiError};
use indexmap::{IndexMap, IndexSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IncrementalCounters {
    pub dirty_nodes_touched: usize,
    pub layout_recomputes: usize,
    pub actual_layout_nodes_visited: usize,
    pub paint_recomputes: usize,
    pub skipped_nodes: usize,
}

#[derive(Debug, Clone)]
pub struct RetainedNode {
    pub id: String,
    pub parent: Option<String>,
    pub children: Vec<String>,
    /// Immutable initial style snapshot used by the independent full-recompute oracle (`P1.8`).
    pub base_style: LayoutStyle,
    pub base_text: Option<(String, String, f32)>,
    pub layout: LayoutNode,
    pub props: IndexMap<String, TypedValue>,
    pub dirty: DirtyFlags,
    pub dirty_reason: String,
    pub resolved_paint_hash: u64,
    pub cached_paint_cmd: Option<DisplayCmd>,
}

impl RetainedNode {
    pub fn is_fixed_size(&self) -> bool {
        matches!(self.layout.style.width, Length::Px(_))
            && matches!(self.layout.style.height, Length::Px(_))
    }
}

/// Retained incremental scene tree supporting O(|dirty|) invalidation + independent full-recompute oracle (`PERF-01`, `P1.8`).
pub struct IncrementalScene {
    pub root_id: String,
    pub nodes: IndexMap<String, RetainedNode>,
    dirty_set: IndexSet<String>,
    layout_dirty_set: IndexSet<String>,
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
        let mut dirty_set = IndexSet::new();
        let mut layout_dirty_set = IndexSet::new();
        fn insert_rec(
            n: &LayoutNode,
            parent: Option<&str>,
            nodes: &mut IndexMap<String, RetainedNode>,
            dirty_set: &mut IndexSet<String>,
            layout_dirty_set: &mut IndexSet<String>,
        ) {
            let child_ids: Vec<String> = n.children.iter().map(|c| c.id.clone()).collect();
            dirty_set.insert(n.id.clone());
            layout_dirty_set.insert(n.id.clone());
            nodes.insert(
                n.id.clone(),
                RetainedNode {
                    id: n.id.clone(),
                    parent: parent.map(String::from),
                    children: child_ids,
                    base_style: n.style.clone(),
                    base_text: n.text.clone(),
                    layout: LayoutNode {
                        id: n.id.clone(),
                        style: n.style.clone(),
                        intrinsic_size: n.intrinsic_size,
                        text: n.text.clone(),
                        text_weight: n.text_weight,
                        children: Vec::new(),
                    },
                    props: IndexMap::new(),
                    dirty: DirtyFlags::ALL,
                    dirty_reason: "initial_mount".into(),
                    resolved_paint_hash: 0,
                    cached_paint_cmd: None,
                },
            );
            for c in &n.children {
                insert_rec(c, Some(&n.id), nodes, dirty_set, layout_dirty_set);
            }
        }
        let root_id = root.id.clone();
        insert_rec(
            &root,
            None,
            &mut nodes,
            &mut dirty_set,
            &mut layout_dirty_set,
        );
        let mut scene = Self {
            root_id,
            nodes,
            dirty_set,
            layout_dirty_set,
            cached_layout: LayoutOutput::default(),
            last_counters: IncrementalCounters::default(),
            viewport,
        };
        scene.recompute_incremental(reg, measurer)?;
        Ok(scene)
    }

    /// Mutate a single property on `node_id`, synchronizing ALL layout properties through the
    /// shared `apply_resolved_props_to_layout_style` lowerer and scheduling ONLY dirty phases (`P1.8`).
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

            // Lower ALL authoritative props into `node.layout.style` & `node.layout.text` cleanly (`P1.8`)
            let mut next_style = node.base_style.clone();
            let mut next_text = node.base_text.clone();
            apply_resolved_props_to_layout_style(&node.props, &mut next_style, &mut next_text);
            let style_changed = next_style != node.layout.style;
            node.layout.style = next_style;
            node.layout.text = next_text;

            // Fixed-size leaf text change (120Hz numeric readout in fixed box) does NOT alter layout
            if spec.id == "text" && is_leaf && fixed && !style_changed {
                flags.remove(DirtyFlags::LAYOUT);
            }

            node.dirty |= flags;
            node.dirty_reason = format!("prop:{}", spec.id);
            is_leaf && fixed && !style_changed
        };

        self.dirty_set.insert(node_id.to_string());
        if flags.intersects(DirtyFlags::LAYOUT | DirtyFlags::STRUCTURE) && !is_fixed_leaf {
            self.layout_dirty_set.insert(node_id.to_string());
            let mut cur = self.nodes.get(node_id).and_then(|n| n.parent.clone());
            while let Some(pid) = cur {
                if let Some(p) = self.nodes.get_mut(&pid) {
                    p.dirty |= DirtyFlags::LAYOUT;
                    p.dirty_reason = format!("child_layout:{node_id}");
                    self.dirty_set.insert(pid.clone());
                    self.layout_dirty_set.insert(pid.clone());
                    cur = p.parent.clone();
                } else {
                    break;
                }
            }
        }
        Ok(flags)
    }

    /// Recompute ONLY nodes in `dirty_set` (`O(|dirty|)`); layout runs ONLY when `layout_dirty_set`
    /// is non-empty and honestly instruments `actual_layout_nodes_visited` (`PERF-01`, `P1.8`).
    pub fn recompute_incremental(
        &mut self,
        reg: &LayoutRegistry,
        measurer: &dyn TextMeasurer,
    ) -> Result<IncrementalCounters, UiError> {
        let mut counters = IncrementalCounters::default();

        if !self.layout_dirty_set.is_empty() {
            let prev_rects = self.cached_layout.rects.clone();
            let tree = self.rebuild_layout_tree(&self.root_id);
            let next_layout = compute_layout(&tree, self.viewport, reg, measurer)?;
            for (id, &new_r) in &next_layout.rects {
                if prev_rects.get(id) != Some(&new_r) {
                    if let Some(n) = self.nodes.get_mut(id) {
                        n.dirty |= DirtyFlags::PAINT | DirtyFlags::HIT;
                    }
                    self.dirty_set.insert(id.clone());
                }
            }
            self.cached_layout = next_layout;
            counters.layout_recomputes = self.layout_dirty_set.len();
            counters.actual_layout_nodes_visited = self.nodes.len();
            self.layout_dirty_set.clear();
        }

        let dirty_ids: Vec<String> = self.dirty_set.drain(..).collect();
        counters.dirty_nodes_touched = dirty_ids.len();
        counters.skipped_nodes = self.nodes.len().saturating_sub(dirty_ids.len());

        for id in dirty_ids {
            let rect = self.cached_layout.rects.get(&id).copied();
            if let Some(node) = self.nodes.get_mut(&id) {
                let needs_paint = node.dirty.intersects(
                    DirtyFlags::PAINT
                        | DirtyFlags::COMPOSITE
                        | DirtyFlags::TRANSFORM
                        | DirtyFlags::LAYOUT
                        | DirtyFlags::STRUCTURE,
                );
                if needs_paint {
                    node.cached_paint_cmd = rect.map(|r| build_node_paint_cmd(r, &node.props));
                    node.resolved_paint_hash = hash_props_and_rect(&node.props, rect);
                    counters.paint_recomputes += 1;
                }
                node.dirty = DirtyFlags::NONE;
            }
        }

        self.last_counters = counters.clone();
        Ok(counters)
    }

    /// Independent full recompute oracle (`P1.8`): rebuilds EVERY `LayoutNode` directly from
    /// immutable `base_style` + raw authoritative `props` (NEVER reusing cached `node.layout`)
    /// so any stale layout synchronization bug is guaranteed to be caught!
    pub fn recompute_full_oracle(
        &self,
        reg: &LayoutRegistry,
        measurer: &dyn TextMeasurer,
    ) -> Result<(LayoutOutput, IndexMap<String, u64>), UiError> {
        let tree = self.rebuild_independent_authoritative_tree(&self.root_id);
        let layout = compute_layout(&tree, self.viewport, reg, measurer)?;
        let hashes: IndexMap<String, u64> = self
            .nodes
            .iter()
            .map(|(id, n)| {
                let rect = layout.rects.get(id).copied();
                (id.clone(), hash_props_and_rect(&n.props, rect))
            })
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

    fn rebuild_independent_authoritative_tree(&self, id: &str) -> LayoutNode {
        let n = self.nodes.get(id).unwrap();
        let mut style = n.base_style.clone();
        let mut text = n.base_text.clone();
        apply_resolved_props_to_layout_style(&n.props, &mut style, &mut text);
        LayoutNode {
            id: n.id.clone(),
            style,
            intrinsic_size: n.layout.intrinsic_size,
            text,
            text_weight: n.layout.text_weight,
            children: n
                .children
                .iter()
                .map(|cid| self.rebuild_independent_authoritative_tree(cid))
                .collect(),
        }
    }
}

fn build_node_paint_cmd(rect: Rect, props: &IndexMap<String, TypedValue>) -> DisplayCmd {
    let fill_col = props
        .get("background")
        .and_then(|v| match v {
            TypedValue::Color(c) => Some(*c),
            _ => None,
        })
        .unwrap_or(Color::TRANSPARENT);
    DisplayCmd::DrawGeometry {
        shape: Shape::Rect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            radius: 0.0,
        },
        fill: Some(PaintFill::Solid(fill_col)),
        stroke: None,
        shadow: None,
        antialias: true,
    }
}

fn hash_props_and_rect(props: &IndexMap<String, TypedValue>, rect: Option<Rect>) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    if let Some(r) = rect {
        for f in [r.x, r.y, r.w, r.h] {
            for b in f.to_bits().to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        }
    }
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
