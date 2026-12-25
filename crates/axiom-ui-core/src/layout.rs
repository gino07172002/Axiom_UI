//! Pluggable Layout Protocol (`LAY-01`, `LAY-02`, `ADR-006`).
//!
//! Pure `measure(constraints) -> Size` and `arrange(rect) -> Placements` algorithms
//! registered in `LayoutRegistry`:
//! - Flex Row / Flex Column (`fill` grow, `gap`, `padding`, `align`, `justify`, min/max/percent/auto)
//! - CSS Grid (integer columns or explicit `[2fr, 1fr, 120px]` tracks + `gap`)
//! - Stack / Block / Absolute + 9-point Anchor
//! - Domain / Canvas projection (pan/zoom, timeline) preserving raw domain values
//! - Custom pluggable algorithms (e.g. Radial, Path) registered WITHOUT altering grammar!
//! - Directed constraint cycle detection returning explicit `UiError` diagnostics.

use crate::types::{Insets, Length, Rect, UiError};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Constraints {
    pub min_w: f32,
    pub max_w: f32,
    pub min_h: f32,
    pub max_h: f32,
}

impl Constraints {
    pub fn tight(w: f32, h: f32) -> Self {
        Self {
            min_w: w,
            max_w: w,
            min_h: h,
            max_h: h,
        }
    }

    pub fn loose(max_w: f32, max_h: f32) -> Self {
        Self {
            min_w: 0.0,
            max_w,
            min_h: 0.0,
            max_h,
        }
    }

    pub fn clamp(self, w: f32, h: f32) -> (f32, f32) {
        (
            w.clamp(self.min_w, self.max_w.max(self.min_w)),
            h.clamp(self.min_h, self.max_h.max(self.min_h)),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AlignItems {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum JustifyContent {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    pub fn parse(s: &str) -> Self {
        match s {
            "top" => Self::Top,
            "top-right" => Self::TopRight,
            "left" => Self::Left,
            "center" => Self::Center,
            "right" => Self::Right,
            "bottom-left" => Self::BottomLeft,
            "bottom" => Self::Bottom,
            "bottom-right" => Self::BottomRight,
            _ => Self::TopLeft,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutStyle {
    pub algorithm: String,
    pub width: Length,
    pub height: Length,
    pub min_width: f32,
    pub max_width: f32,
    pub min_height: f32,
    pub max_height: f32,
    pub padding: Insets,
    pub margin: Insets,
    pub gap: f32,
    pub flex_grow: f32,
    pub align: AlignItems,
    pub justify: JustifyContent,
    pub grid_cols: Vec<Length>,
    pub anchor: Option<Anchor>,
    pub offset_x: f32,
    pub offset_y: f32,
    pub visible: bool,
    /// Right-to-left horizontal flow for `flex_row` / `flex_wrap` (`M10a`).
    #[serde(default)]
    pub rtl: bool,
    /// Optional explicit directed constraint dependencies (checked for cycles in `LAY-01`).
    pub constraint_deps: Vec<String>,
}

impl Default for LayoutStyle {
    fn default() -> Self {
        Self {
            algorithm: "flex_column".into(),
            width: Length::Auto,
            height: Length::Auto,
            min_width: 0.0,
            max_width: f32::INFINITY,
            min_height: 0.0,
            max_height: f32::INFINITY,
            padding: Insets::default(),
            margin: Insets::default(),
            gap: 0.0,
            flex_grow: 0.0,
            align: AlignItems::Stretch,
            justify: JustifyContent::Start,
            grid_cols: Vec::new(),
            anchor: None,
            offset_x: 0.0,
            offset_y: 0.0,
            visible: true,
            rtl: false,
            constraint_deps: Vec::new(),
        }
    }
}

/// Optional text intrinsic measurement hook so Layout uses identical font metrics to Rendering (`REND-07`).
pub trait TextMeasurer: Send + Sync {
    fn measure_text(
        &self,
        text: &str,
        font_family: &str,
        font_size: f32,
        max_width: Option<f32>,
    ) -> (f32, f32);

    /// Measure text using an explicit font weight (`400` regular, `600` semibold, `700` bold) so
    /// layout & wrapping match rendered glyph widths (`G-58`, `M10d`).
    fn measure_text_weighted(
        &self,
        text: &str,
        font_family: &str,
        font_size: f32,
        _weight: u16,
        max_width: Option<f32>,
    ) -> (f32, f32) {
        self.measure_text(text, font_family, font_size, max_width)
    }

    /// Compute logical caret X offset for a UTF-8 byte offset on a single line (`M8.5`).
    fn cursor_x_for_byte(
        &self,
        text: &str,
        byte_offset: usize,
        font_family: &str,
        font_size: f32,
        _weight: u16,
    ) -> f32 {
        let mut idx = byte_offset.min(text.len());
        while idx > 0 && !text.is_char_boundary(idx) {
            idx -= 1;
        }
        if idx == 0 {
            return 0.0;
        }
        self.measure_text(&text[..idx], font_family, font_size, None)
            .0
    }

    /// Hit-test a logical X offset on a single line, returning the nearest UTF-8 byte boundary (`M8.5`).
    fn byte_offset_for_x(
        &self,
        text: &str,
        x: f32,
        font_family: &str,
        font_size: f32,
        weight: u16,
    ) -> usize {
        if x <= 0.0 || text.is_empty() {
            return 0;
        }
        let mut best_idx = 0usize;
        let mut best_dist = x.abs();
        for (idx, ch) in text.char_indices() {
            let next_idx = idx + ch.len_utf8();
            let cx = self.cursor_x_for_byte(text, next_idx, font_family, font_size, weight);
            let dist = (cx - x).abs();
            if dist < best_dist {
                best_dist = dist;
                best_idx = next_idx;
            }
            if cx > x + font_size * 2.0 {
                break;
            }
        }
        best_idx
    }
}

/// Deterministic heuristic fallback text measurer when no native font is injected.
#[derive(Debug, Default)]
pub struct HeuristicTextMeasurer;

impl TextMeasurer for HeuristicTextMeasurer {
    fn measure_text(
        &self,
        text: &str,
        _font_family: &str,
        font_size: f32,
        max_width: Option<f32>,
    ) -> (f32, f32) {
        let mut line_w = 0.0f32;
        let mut max_line_w = 0.0f32;
        let mut lines = 1usize;
        for ch in text.chars() {
            if ch == '\n' {
                max_line_w = max_line_w.max(line_w);
                line_w = 0.0;
                lines += 1;
                continue;
            }
            let adv = if ch.is_ascii_whitespace()
                || matches!(
                    ch,
                    '.' | ',' | ':' | ';' | '/' | '-' | '|' | '·' | '!' | 'i' | 'l'
                ) {
                font_size * 0.30
            } else if ch as u32 > 0x2E7F {
                font_size * 0.96
            } else {
                font_size * 0.52
            };
            if let Some(mw) = max_width {
                if line_w + adv > mw && line_w > 0.0 {
                    max_line_w = max_line_w.max(line_w);
                    line_w = adv;
                    lines += 1;
                    continue;
                }
            }
            line_w += adv;
        }
        max_line_w = max_line_w.max(line_w);
        (max_line_w.ceil(), (lines as f32 * font_size * 1.35).ceil())
    }
    fn measure_text_weighted(
        &self,
        text: &str,
        font_family: &str,
        font_size: f32,
        weight: u16,
        max_width: Option<f32>,
    ) -> (f32, f32) {
        let scale = if weight >= 600 { 1.06 } else { 1.0 };
        let (w, h) = self.measure_text(text, font_family, font_size * scale, max_width);
        let lh = (font_size * 1.32).ceil().max(font_size + 2.0);
        (w.ceil(), h.max(lh))
    }
}

#[derive(Debug, Clone)]
pub struct LayoutNode {
    pub id: String,
    pub style: LayoutStyle,
    pub intrinsic_size: Option<(f32, f32)>,
    pub text: Option<(String, String, f32)>, // (text, font_family, font_size)
    pub text_weight: u16,
    pub children: Vec<LayoutNode>,
}

impl LayoutNode {
    pub fn new(id: impl Into<String>, algorithm: impl Into<String>) -> Self {
        let style = LayoutStyle {
            algorithm: algorithm.into(),
            ..Default::default()
        };
        Self {
            id: id.into(),
            style,
            intrinsic_size: None,
            text: None,
            text_weight: 400,
            children: Vec::new(),
        }
    }

    pub fn leaf(id: impl Into<String>, w: f32, h: f32) -> Self {
        let mut n = Self::new(id, "block");
        n.style.width = Length::Px(w);
        n.style.height = Length::Px(h);
        n
    }
}

/// Pluggable custom layout algorithm trait (`LAY-01`, `LAY-02`, `GRAM-03`).
pub trait CustomLayoutAlgorithm: Send + Sync {
    fn measure(
        &self,
        node: &LayoutNode,
        constraints: Constraints,
        child_sizes: &[(f32, f32)],
    ) -> (f32, f32);

    fn arrange(&self, node: &LayoutNode, rect: Rect, child_sizes: &[(f32, f32)]) -> Vec<Rect>;
}

/// Registry holding pluggable layout algorithms without modifying parser/core (`LAY-02`).
#[derive(Default, Clone)]
pub struct LayoutRegistry {
    custom: IndexMap<String, Arc<dyn CustomLayoutAlgorithm>>,
}

impl LayoutRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, name: impl Into<String>, algo: Arc<dyn CustomLayoutAlgorithm>) {
        self.custom.insert(name.into(), algo);
    }

    pub fn get(&self, name: &str) -> Option<&Arc<dyn CustomLayoutAlgorithm>> {
        self.custom.get(name)
    }
}

#[derive(Debug, Clone, Default)]
pub struct LayoutOutput {
    pub rects: IndexMap<String, Rect>,
    pub measured: IndexMap<String, (f32, f32)>,
}

/// Compute layout for a `LayoutNode` tree inside `viewport`, validating directed constraints for cycles (`LAY-01`).
pub fn compute_layout(
    root: &LayoutNode,
    viewport: Rect,
    registry: &LayoutRegistry,
    measurer: &dyn TextMeasurer,
) -> Result<LayoutOutput, UiError> {
    let topo_order = validate_layout_tree_and_cycles(root)?;
    let mut out = LayoutOutput::default();
    let root_constraints = Constraints::tight(viewport.w, viewport.h);
    measure_node(
        root,
        root_constraints,
        registry,
        measurer,
        &mut out.measured,
    )?;
    fit_heights(
        root,
        viewport.w,
        viewport.h,
        registry,
        measurer,
        &mut out.measured,
    );
    // The root always fills the viewport.
    out.measured
        .insert(root.id.clone(), (viewport.w, viewport.h));
    arrange_node(root, viewport, registry, &out.measured, &mut out.rects)?;

    // Apply directed constraint dependencies in topological order (`P2.4`):
    // if node N declares `constraint_deps: [target]`, align N's left edge / non-overlap with target.
    let mut dep_map: IndexMap<String, Vec<String>> = IndexMap::new();
    fn collect_deps(n: &LayoutNode, m: &mut IndexMap<String, Vec<String>>) {
        if !n.style.constraint_deps.is_empty() {
            m.insert(n.id.clone(), n.style.constraint_deps.clone());
        }
        for c in &n.children {
            collect_deps(c, m);
        }
    }
    collect_deps(root, &mut dep_map);
    for id in topo_order {
        if let Some(deps) = dep_map.get(&id) {
            if let Some(first_dep) = deps.first() {
                if let (Some(&dep_r), Some(mut cur_r)) =
                    (out.rects.get(first_dep), out.rects.get(&id).copied())
                {
                    if cur_r.x < dep_r.x {
                        cur_r.x = dep_r.x;
                        out.rects.insert(id, cur_r);
                    }
                }
            }
        }
    }

    Ok(out)
}

fn validate_layout_tree_and_cycles(root: &LayoutNode) -> Result<Vec<String>, UiError> {
    let mut deps_map: IndexMap<String, Vec<String>> = IndexMap::new();
    fn collect(n: &LayoutNode, map: &mut IndexMap<String, Vec<String>>) -> Result<(), UiError> {
        if map.contains_key(&n.id) {
            return Err(UiError::code(
                "duplicate_layout_id",
                format!("duplicate layout node ID '{}'", n.id),
            ));
        }
        let s = &n.style;
        let max_w_ok = !s.max_width.is_nan() && s.max_width >= 0.0;
        let max_h_ok = !s.max_height.is_nan() && s.max_height >= 0.0;
        if !s.min_width.is_finite()
            || !s.min_height.is_finite()
            || !max_w_ok
            || !max_h_ok
            || s.min_width < 0.0
            || s.min_height < 0.0
            || s.min_width > s.max_width
            || s.min_height > s.max_height
        {
            return Err(UiError::code(
                "invalid_bounds",
                format!(
                    "invalid min/max bounds on '{}' (w: {}..{}, h: {}..{})",
                    n.id, s.min_width, s.max_width, s.min_height, s.max_height
                ),
            ));
        }
        map.insert(n.id.clone(), s.constraint_deps.clone());
        for c in &n.children {
            collect(c, map)?;
        }
        Ok(())
    }
    collect(root, &mut deps_map)?;

    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    let mut topo = Vec::with_capacity(deps_map.len());

    fn dfs(
        id: &str,
        map: &IndexMap<String, Vec<String>>,
        visiting: &mut HashSet<String>,
        visited: &mut HashSet<String>,
        topo: &mut Vec<String>,
    ) -> Result<(), UiError> {
        if visited.contains(id) {
            return Ok(());
        }
        if !visiting.insert(id.to_string()) {
            return Err(UiError::code(
                "layout_cycle",
                format!("cyclic layout constraint detected at '{id}'"),
            ));
        }
        if let Some(deps) = map.get(id) {
            for d in deps {
                if !map.contains_key(d) {
                    return Err(UiError::code(
                        "unknown_layout_dep",
                        format!("unknown layout constraint target '{d}' from '{id}'"),
                    ));
                }
                dfs(d, map, visiting, visited, topo)?;
            }
        }
        visiting.remove(id);
        visited.insert(id.to_string());
        topo.push(id.to_string());
        Ok(())
    }

    let ids: Vec<String> = deps_map.keys().cloned().collect();
    for id in ids {
        dfs(&id, &deps_map, &mut visiting, &mut visited, &mut topo)?;
    }
    Ok(topo)
}

fn resolve_dim(len: Length, avail: f32, min_v: f32, max_v: f32) -> Option<f32> {
    let resolved = match len {
        Length::Px(px) => Some(px),
        Length::Percent(p) if avail.is_finite() => Some(avail * p / 100.0),
        Length::Rem(r) => Some(r * 16.0),
        _ => None,
    }?;
    Some(resolved.clamp(min_v, max_v.max(min_v)))
}

/// `LayoutStyle::algorithm` of a text that is cut off with an ellipsis: as wide as its lines would be
/// if it wrapped, so that it leaves room for its neighbours, but one line high.
pub(crate) const CUT_OFF_LINE: &str = "cut_off_line";

fn measure_node(
    node: &LayoutNode,
    constraints: Constraints,
    registry: &LayoutRegistry,
    measurer: &dyn TextMeasurer,
    measured: &mut IndexMap<String, (f32, f32)>,
) -> Result<(f32, f32), UiError> {
    if !node.style.visible {
        measured.insert(node.id.clone(), (0.0, 0.0));
        return Ok((0.0, 0.0));
    }

    let s = &node.style;
    let explicit_w = resolve_dim(s.width, constraints.max_w, s.min_width, s.max_width);
    let explicit_h = resolve_dim(s.height, constraints.max_h, s.min_height, s.max_height);

    let pad_h = s.padding.horizontal();
    let pad_v = s.padding.vertical();
    let inner_max_w = (explicit_w.unwrap_or(constraints.max_w) - pad_h).max(0.0);
    let inner_max_h = (explicit_h.unwrap_or(constraints.max_h) - pad_v).max(0.0);

    // Measure leaf intrinsic / text
    if node.children.is_empty() {
        let (intr_w, intr_h) = if let Some((iw, ih)) = node.intrinsic_size {
            (iw, ih)
        } else if let Some((ref txt, ref fam, sz)) = node.text {
            // The lines break at the width the text ends up with, so `max_w` counts too.
            let widest = inner_max_w.min((s.max_width - pad_h).max(0.0));
            let wrap_w = widest.is_finite().then_some(widest);
            let measure =
                |wrap_w| measurer.measure_text_weighted(txt, fam, sz, node.text_weight, wrap_w);
            let (w, h) = measure(wrap_w);
            if s.algorithm == CUT_OFF_LINE {
                (w, measure(None).1)
            } else {
                (w, h)
            }
        } else {
            (0.0, 0.0)
        };
        let w = explicit_w
            .unwrap_or(intr_w + pad_h)
            .clamp(s.min_width, s.max_width);
        let h = explicit_h
            .unwrap_or(intr_h + pad_v)
            .clamp(s.min_height, s.max_height);
        let clamped = constraints.clamp(w, h);
        measured.insert(node.id.clone(), clamped);
        return Ok(clamped);
    }

    // Measure children (`scroll` gives children unbounded scroll space so overflowing content measures accurately, `N6`)
    let child_constraints = if s.algorithm == "scroll" {
        Constraints::loose(1_000_000.0, 1_000_000.0)
    } else {
        Constraints::loose(inner_max_w, inner_max_h)
    };
    let mut child_sizes = Vec::with_capacity(node.children.len());
    for c in &node.children {
        child_sizes.push(measure_node(
            c,
            child_constraints,
            registry,
            measurer,
            measured,
        )?);
    }

    let (content_w, content_h) = if let Some(custom) = registry.get(&s.algorithm) {
        custom.measure(node, child_constraints, &child_sizes)
    } else {
        content_size(node, inner_max_w, &child_sizes)
    };

    let w = explicit_w
        .unwrap_or(content_w + pad_h)
        .clamp(s.min_width, s.max_width);
    let h = explicit_h
        .unwrap_or(content_h + pad_v)
        .clamp(s.min_height, s.max_height);
    let final_size = constraints.clamp(w, h);
    measured.insert(node.id.clone(), final_size);
    Ok(final_size)
}

/// Natural content size of a built-in container from the sizes of its children.
fn content_size(node: &LayoutNode, inner_max_w: f32, child_sizes: &[(f32, f32)]) -> (f32, f32) {
    let s = &node.style;
    match s.algorithm.as_str() {
        "flex_row" => {
            let vis_cnt = node.children.iter().filter(|c| c.style.visible).count();
            let gaps = if vis_cnt > 1 {
                s.gap * (vis_cnt - 1) as f32
            } else {
                0.0
            };
            let sum_w: f32 = child_sizes.iter().map(|(w, _)| *w).sum::<f32>() + gaps;
            let max_h: f32 = child_sizes.iter().map(|(_, h)| *h).fold(0.0, f32::max);
            (sum_w, max_h)
        }
        "flex_wrap" => measure_flex_wrap(node, inner_max_w, child_sizes),
        "flex_column" | "scroll" | "dock" => {
            let vis_cnt = node.children.iter().filter(|c| c.style.visible).count();
            let gaps = if vis_cnt > 1 {
                s.gap * (vis_cnt - 1) as f32
            } else {
                0.0
            };
            let max_w: f32 = child_sizes.iter().map(|(w, _)| *w).fold(0.0, f32::max);
            let sum_h: f32 = child_sizes.iter().map(|(_, h)| *h).sum::<f32>() + gaps;
            (max_w, sum_h)
        }
        "grid" => {
            let cols = s.grid_cols.len().max(1);
            let rows = node.children.len().div_ceil(cols);
            let mut total_h = 0.0f32;
            for r in 0..rows {
                let mut row_h = 0.0f32;
                for c in 0..cols {
                    if let Some((_, ch)) = child_sizes.get(r * cols + c) {
                        row_h = row_h.max(*ch);
                    }
                }
                total_h += row_h;
            }
            if rows > 1 {
                total_h += s.gap * (rows - 1) as f32;
            }
            let w = if inner_max_w.is_finite() {
                inner_max_w
            } else {
                child_sizes.iter().map(|(w, _)| *w).sum()
            };
            (w, total_h)
        }
        // stack / block / absolute / domain
        _ => {
            let max_w = child_sizes.iter().map(|(w, _)| *w).fold(0.0, f32::max);
            let max_h = child_sizes.iter().map(|(_, h)| *h).fold(0.0, f32::max);
            (max_w, max_h)
        }
    }
}

/// Second measuring step (`G-91`): `measure_node` offers every child the full width of its parent,
/// but a `Row` or `Grid` then divides that width. Walks down with the width each node is arranged
/// with and corrects the measured height of text that wraps onto more lines there, and of the
/// containers around it. Returns the height of `node` when it is `width` wide.
///
/// Children of a custom layout keep their measured size: their width is not known before arranging.
fn fit_heights(
    node: &LayoutNode,
    width: f32,
    max_h: f32,
    registry: &LayoutRegistry,
    measurer: &dyn TextMeasurer,
    measured: &mut IndexMap<String, (f32, f32)>,
) -> f32 {
    let Some(&(measured_w, measured_h)) = measured.get(&node.id) else {
        return 0.0;
    };
    let s = &node.style;
    if !s.visible {
        return measured_h;
    }
    let explicit_h = resolve_dim(s.height, max_h, s.min_height, s.max_height);
    let inner_w = (width - s.padding.horizontal()).max(0.0);
    let pad_v = s.padding.vertical();
    let content_h = if node.children.is_empty() {
        // As wide as its longest line or wider: the lines break where they did, unless `w` or `max_w`
        // broke them and the container does not go by it.
        let explicit_w = resolve_dim(s.width, width, s.min_width, s.max_width);
        let widest = explicit_w.unwrap_or(s.max_width);
        let needed = explicit_w.map_or(measured_w, |w| w.max(measured_w));
        let fits = width + 0.01 >= needed && width <= widest + 0.01;
        let one_line = node.intrinsic_size.is_some() || s.algorithm == CUT_OFF_LINE;
        if explicit_h.is_some() || one_line || fits {
            return measured_h;
        }
        let Some((ref txt, ref fam, sz)) = node.text else {
            return measured_h;
        };
        measurer
            .measure_text_weighted(txt, fam, sz, node.text_weight, Some(inner_w))
            .1
    } else {
        if registry.get(&s.algorithm).is_some() {
            return measured_h;
        }
        let inner_max_h = if s.algorithm == "scroll" {
            1_000_000.0
        } else {
            (explicit_h.unwrap_or(max_h) - pad_v).max(0.0)
        };
        let mut child_sizes: Vec<(f32, f32)> = node
            .children
            .iter()
            .map(|c| measured.get(&c.id).copied().unwrap_or((0.0, 0.0)))
            .collect();
        let widths = child_widths(node, inner_w, &child_sizes);
        let mut changed = false;
        for ((c, w), size) in node.children.iter().zip(widths).zip(&mut child_sizes) {
            let h = fit_heights(c, w, inner_max_h, registry, measurer, measured);
            changed |= h != size.1;
            size.1 = h;
            if s.algorithm == "flex_wrap" {
                // The lines break by these widths: `w=50%` was measured in another width.
                size.0 = w;
            }
        }
        // A wrapping row can also need more lines without any of its children changing.
        if explicit_h.is_some() || !(changed || s.algorithm == "flex_wrap") {
            return measured_h;
        }
        content_size(node, inner_w, &child_sizes).1
    };
    let h = (content_h + pad_v)
        .clamp(s.min_height, s.max_height.max(s.min_height))
        .min(max_h);
    if let Some(size) = measured.get_mut(&node.id) {
        size.1 = h;
    }
    h
}

/// Width a child of a wrapping row gets in a line of `limit`.
fn wrapped_child_width(child: &LayoutNode, limit: f32, measured_w: f32) -> f32 {
    let s = &child.style;
    resolve_dim(s.width, limit, s.min_width, s.max_width)
        .unwrap_or(measured_w)
        .min(limit.max(measured_w))
}

/// Widths the children of a built-in container are arranged with when it is `inner_w` wide inside.
fn child_widths(node: &LayoutNode, inner_w: f32, child_sizes: &[(f32, f32)]) -> Vec<f32> {
    let s = &node.style;
    let explicit =
        |c: &LayoutNode| resolve_dim(c.style.width, inner_w, c.style.min_width, c.style.max_width);
    match s.algorithm.as_str() {
        "flex_row" => {
            let mut widths = vec![0.0; node.children.len()];
            let (order, sizes) = flex_main_sizes(node, inner_w, inner_w, true, child_sizes);
            for (i, w) in order.into_iter().zip(sizes) {
                widths[i] = w;
            }
            widths
        }
        "grid" => {
            let cols = grid_col_widths(s, inner_w);
            (0..node.children.len())
                .map(|i| cols[i % cols.len()])
                .collect()
        }
        "flex_wrap" => node
            .children
            .iter()
            .zip(child_sizes)
            .map(|(c, &(mw, _))| wrapped_child_width(c, inner_w, mw))
            .collect(),
        algorithm => node
            .children
            .iter()
            .zip(child_sizes)
            .map(|(c, &(mw, _))| {
                explicit(c).unwrap_or(match algorithm {
                    "flex_column" | "dock" if s.align == AlignItems::Stretch => inner_w,
                    "flex_column" | "dock" => mw.min(inner_w),
                    "scroll" => mw.max(inner_w),
                    _ if c.style.flex_grow > 0.0 => inner_w,
                    _ => mw,
                })
            })
            .collect(),
    }
}

fn arrange_node(
    node: &LayoutNode,
    rect: Rect,
    registry: &LayoutRegistry,
    measured: &IndexMap<String, (f32, f32)>,
    rects: &mut IndexMap<String, Rect>,
) -> Result<(), UiError> {
    rects.insert(node.id.clone(), rect);
    if !node.style.visible || node.children.is_empty() {
        return Ok(());
    }

    let s = &node.style;
    let inner = Rect::new(
        rect.x + s.padding.left,
        rect.y + s.padding.top,
        (rect.w - s.padding.horizontal()).max(0.0),
        (rect.h - s.padding.vertical()).max(0.0),
    );
    let child_sizes: Vec<(f32, f32)> = node
        .children
        .iter()
        .map(|c| measured.get(&c.id).copied().unwrap_or((0.0, 0.0)))
        .collect();

    if let Some(custom) = registry.get(&s.algorithm) {
        let placements = custom.arrange(node, inner, &child_sizes);
        if placements.len() != node.children.len() {
            return Err(UiError::code(
                "invalid_layout_placements",
                format!(
                    "custom layout '{}' returned {} placements for {} children on '{}'",
                    s.algorithm,
                    placements.len(),
                    node.children.len(),
                    node.id
                ),
            ));
        }
        for (c, cr) in node.children.iter().zip(placements) {
            if !cr.is_valid() {
                return Err(UiError::code(
                    "invalid_layout_placements",
                    format!(
                        "custom layout '{}' produced invalid rect for '{}'",
                        s.algorithm, c.id
                    ),
                ));
            }
            arrange_node(c, cr, registry, measured, rects)?;
        }
        return Ok(());
    }

    match s.algorithm.as_str() {
        "flex_row" => {
            arrange_flex(node, inner, true, &child_sizes, registry, measured, rects)?;
        }
        "flex_wrap" => {
            arrange_flex_wrap(node, inner, &child_sizes, registry, measured, rects)?;
        }
        "flex_column" | "dock" => {
            arrange_flex(node, inner, false, &child_sizes, registry, measured, rects)?;
        }
        "scroll" => {
            let mut cy = inner.y;
            for (c, &(mw, mh)) in node.children.iter().zip(&child_sizes) {
                if !c.style.visible {
                    continue;
                }
                let cw = resolve_dim(c.style.width, inner.w, c.style.min_width, c.style.max_width)
                    .unwrap_or(mw.max(inner.w));
                let ch = resolve_dim(
                    c.style.height,
                    inner.h,
                    c.style.min_height,
                    c.style.max_height,
                )
                .unwrap_or(mh);
                let cr = Rect::new(inner.x + c.style.offset_x, cy + c.style.offset_y, cw, ch);
                arrange_node(c, cr, registry, measured, rects)?;
                cy += ch + s.gap;
            }
        }
        "grid" => {
            arrange_grid(node, inner, &child_sizes, registry, measured, rects)?;
        }
        // stack / absolute / block / domain
        _ => {
            for (c, &(mw, mh)) in node.children.iter().zip(&child_sizes) {
                let cw = resolve_dim(c.style.width, inner.w, c.style.min_width, c.style.max_width)
                    .unwrap_or(if c.style.flex_grow > 0.0 { inner.w } else { mw });
                let ch = resolve_dim(
                    c.style.height,
                    inner.h,
                    c.style.min_height,
                    c.style.max_height,
                )
                .unwrap_or(if c.style.flex_grow > 0.0 { inner.h } else { mh });
                let anchor = c.style.anchor.unwrap_or(Anchor::TopLeft);
                let (ax, ay) = match anchor {
                    Anchor::TopLeft => (inner.x, inner.y),
                    Anchor::Top => (inner.x + (inner.w - cw) * 0.5, inner.y),
                    Anchor::TopRight => (inner.right() - cw, inner.y),
                    Anchor::Left => (inner.x, inner.y + (inner.h - ch) * 0.5),
                    Anchor::Center => (
                        inner.x + (inner.w - cw) * 0.5,
                        inner.y + (inner.h - ch) * 0.5,
                    ),
                    Anchor::Right => (inner.right() - cw, inner.y + (inner.h - ch) * 0.5),
                    Anchor::BottomLeft => (inner.x, inner.bottom() - ch),
                    Anchor::Bottom => (inner.x + (inner.w - cw) * 0.5, inner.bottom() - ch),
                    Anchor::BottomRight => (inner.right() - cw, inner.bottom() - ch),
                };
                let cr = Rect::new(ax + c.style.offset_x, ay + c.style.offset_y, cw, ch);
                arrange_node(c, cr, registry, measured, rects)?;
            }
        }
    }
    Ok(())
}

fn measure_flex_wrap(node: &LayoutNode, max_w: f32, child_sizes: &[(f32, f32)]) -> (f32, f32) {
    let gap = node.style.gap;
    let limit = if max_w.is_finite() && max_w > 0.0 {
        max_w
    } else {
        f32::INFINITY
    };
    let mut line_w = 0.0f32;
    let mut line_h = 0.0f32;
    let mut max_line_w = 0.0f32;
    let mut total_h = 0.0f32;
    let mut lines = 0usize;
    let mut line_empty = true;

    for (c, &(cw, ch)) in node.children.iter().zip(child_sizes) {
        if !c.style.visible {
            continue;
        }
        let need_w = if line_empty { cw } else { line_w + gap + cw };
        if !line_empty && need_w > limit + 0.5 {
            max_line_w = max_line_w.max(line_w);
            total_h += line_h;
            lines += 1;
            line_w = cw;
            line_h = ch;
        } else {
            line_w = need_w;
            line_h = line_h.max(ch);
        }
        line_empty = false;
    }
    if !line_empty {
        max_line_w = max_line_w.max(line_w);
        total_h += line_h;
        lines += 1;
    }
    if lines > 1 {
        total_h += gap * (lines - 1) as f32;
    }
    (max_line_w, total_h)
}

#[allow(clippy::too_many_arguments)]
fn arrange_flex_wrap(
    node: &LayoutNode,
    inner: Rect,
    child_sizes: &[(f32, f32)],
    registry: &LayoutRegistry,
    measured: &IndexMap<String, (f32, f32)>,
    rects: &mut IndexMap<String, Rect>,
) -> Result<(), UiError> {
    let s = &node.style;
    let gap = s.gap;
    let limit = inner.w.max(0.0);

    // Group visible children into wrapped rows
    type WrapRowLine = (Vec<(usize, f32, f32)>, f32, f32);
    let mut rows: Vec<WrapRowLine> = Vec::new();
    let mut cur_row: Vec<(usize, f32, f32)> = Vec::new();
    let mut row_w = 0.0f32;
    let mut row_h = 0.0f32;

    for (i, c) in node.children.iter().enumerate() {
        if !c.style.visible {
            continue;
        }
        let cw = wrapped_child_width(c, limit, child_sizes[i].0);
        let ch = resolve_dim(
            c.style.height,
            inner.h,
            c.style.min_height,
            c.style.max_height,
        )
        .unwrap_or(child_sizes[i].1);
        let need_w = if cur_row.is_empty() {
            cw
        } else {
            row_w + gap + cw
        };
        if !cur_row.is_empty() && need_w > limit + 0.5 {
            rows.push((std::mem::take(&mut cur_row), row_w, row_h));
            row_w = cw;
            row_h = ch;
            cur_row.push((i, cw, ch));
        } else {
            row_w = need_w;
            row_h = row_h.max(ch);
            cur_row.push((i, cw, ch));
        }
    }
    if !cur_row.is_empty() {
        rows.push((cur_row, row_w, row_h));
    }

    let mut y = inner.y;
    for (row_items, rw, rh) in rows {
        let leftover = (inner.w - rw).max(0.0);
        let (start_x, step_gap) = match s.justify {
            JustifyContent::Start => (0.0, gap),
            JustifyContent::Center => (leftover * 0.5, gap),
            JustifyContent::End => (leftover, gap),
            JustifyContent::SpaceBetween => {
                if row_items.len() > 1 {
                    (0.0, gap + leftover / (row_items.len() - 1) as f32)
                } else {
                    (0.0, gap)
                }
            }
            JustifyContent::SpaceAround => {
                let pad = leftover / (row_items.len() as f32 * 2.0);
                (pad, gap + pad * 2.0)
            }
        };
        if s.rtl {
            let mut right_cursor = inner.right() - start_x;
            for (idx, cw, ch) in row_items {
                let c = &node.children[idx];
                let x = right_cursor - cw;
                let cy = match s.align {
                    AlignItems::Start | AlignItems::Stretch => y,
                    AlignItems::Center => y + (rh - ch) * 0.5,
                    AlignItems::End => y + (rh - ch),
                };
                let eff_h = if s.align == AlignItems::Stretch {
                    rh
                } else {
                    ch
                };
                arrange_node(c, Rect::new(x, cy, cw, eff_h), registry, measured, rects)?;
                right_cursor = x - step_gap;
            }
        } else {
            let mut x = inner.x + start_x;
            for (idx, cw, ch) in row_items {
                let c = &node.children[idx];
                let cy = match s.align {
                    AlignItems::Start | AlignItems::Stretch => y,
                    AlignItems::Center => y + (rh - ch) * 0.5,
                    AlignItems::End => y + (rh - ch),
                };
                let eff_h = if s.align == AlignItems::Stretch {
                    rh
                } else {
                    ch
                };
                arrange_node(c, Rect::new(x, cy, cw, eff_h), registry, measured, rects)?;
                x += cw + step_gap;
            }
        }
        y += rh + gap;
    }
    Ok(())
}

/// Visible children of a `Row` / `Column` and the size each one gets along it.
fn flex_main_sizes(
    node: &LayoutNode,
    inner_w: f32,
    inner_h: f32,
    is_row: bool,
    child_sizes: &[(f32, f32)],
) -> (Vec<usize>, Vec<f32>) {
    let vis_indices: Vec<usize> = node
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| c.style.visible)
        .map(|(i, _)| i)
        .collect();
    let main_avail = if is_row { inner_w } else { inner_h };
    let total_gap = node.style.gap * (vis_indices.len().saturating_sub(1)) as f32;

    let mut base_main = Vec::with_capacity(vis_indices.len());
    let mut total_fixed = 0.0f32;
    let mut total_grow = 0.0f32;
    for &i in &vis_indices {
        let c = &node.children[i];
        let m = if is_row {
            resolve_dim(c.style.width, inner_w, c.style.min_width, c.style.max_width).unwrap_or(
                if c.style.flex_grow > 0.0 {
                    0.0
                } else {
                    child_sizes[i].0
                },
            )
        } else {
            resolve_dim(
                c.style.height,
                inner_h,
                c.style.min_height,
                c.style.max_height,
            )
            .unwrap_or(if c.style.flex_grow > 0.0 {
                0.0
            } else {
                child_sizes[i].1
            })
        };
        base_main.push(m);
        total_fixed += m;
        total_grow += c.style.flex_grow.max(0.0);
    }

    let free = (main_avail - total_fixed - total_gap).max(0.0);
    let mut main_sizes = Vec::with_capacity(vis_indices.len());
    for (k, &i) in vis_indices.iter().enumerate() {
        let c = &node.children[i];
        let extra = if total_grow > 0.0 && c.style.flex_grow > 0.0 {
            free * (c.style.flex_grow / total_grow)
        } else {
            0.0
        };
        let (min_m, max_m) = if is_row {
            (c.style.min_width, c.style.max_width)
        } else {
            (c.style.min_height, c.style.max_height)
        };
        main_sizes.push((base_main[k] + extra).clamp(min_m, max_m));
    }
    (vis_indices, main_sizes)
}

fn arrange_flex(
    node: &LayoutNode,
    inner: Rect,
    is_row: bool,
    child_sizes: &[(f32, f32)],
    registry: &LayoutRegistry,
    measured: &IndexMap<String, (f32, f32)>,
    rects: &mut IndexMap<String, Rect>,
) -> Result<(), UiError> {
    let s = &node.style;
    let main_avail = if is_row { inner.w } else { inner.h };
    let cross_avail = if is_row { inner.h } else { inner.w };
    let (vis_indices, main_sizes) = flex_main_sizes(node, inner.w, inner.h, is_row, child_sizes);
    if vis_indices.is_empty() {
        return Ok(());
    }
    let total_gap = s.gap * (vis_indices.len().saturating_sub(1)) as f32;
    let used_main: f32 = main_sizes.iter().sum::<f32>() + total_gap;
    let leftover = (main_avail - used_main).max(0.0);
    let (mut cursor, step_gap) = match s.justify {
        JustifyContent::Start => (0.0, s.gap),
        JustifyContent::Center => (leftover * 0.5, s.gap),
        JustifyContent::End => (leftover, s.gap),
        JustifyContent::SpaceBetween => {
            if vis_indices.len() > 1 {
                (0.0, s.gap + leftover / (vis_indices.len() - 1) as f32)
            } else {
                (0.0, s.gap)
            }
        }
        JustifyContent::SpaceAround => {
            let pad = leftover / (vis_indices.len() as f32 * 2.0);
            (pad, s.gap + pad * 2.0)
        }
    };

    for (k, &i) in vis_indices.iter().enumerate() {
        let c = &node.children[i];
        let main_sz = main_sizes[k];
        let cross_explicit = if is_row {
            resolve_dim(
                c.style.height,
                inner.h,
                c.style.min_height,
                c.style.max_height,
            )
        } else {
            resolve_dim(c.style.width, inner.w, c.style.min_width, c.style.max_width)
        };
        let cross_sz = match (cross_explicit, s.align) {
            (Some(v), _) => v,
            (None, AlignItems::Stretch) => cross_avail,
            (None, _) => {
                if is_row {
                    child_sizes[i].1.min(cross_avail)
                } else {
                    child_sizes[i].0.min(cross_avail)
                }
            }
        };
        let cross_off = match s.align {
            AlignItems::Start | AlignItems::Stretch => 0.0,
            AlignItems::Center => ((cross_avail - cross_sz) * 0.5).max(0.0),
            AlignItems::End => (cross_avail - cross_sz).max(0.0),
        };

        let cr = if is_row {
            Rect::new(inner.x + cursor, inner.y + cross_off, main_sz, cross_sz)
        } else {
            Rect::new(inner.x + cross_off, inner.y + cursor, cross_sz, main_sz)
        };
        arrange_node(c, cr, registry, measured, rects)?;
        cursor += main_sz + step_gap;
    }
    Ok(())
}

/// Width of every `Grid` column when the grid is `inner_w` wide inside (never empty).
fn grid_col_widths(s: &LayoutStyle, inner_w: f32) -> Vec<f32> {
    let tracks = if s.grid_cols.is_empty() {
        vec![Length::Fr(1.0)]
    } else {
        s.grid_cols.clone()
    };
    let cols = tracks.len();
    let total_gap_x = s.gap * cols.saturating_sub(1) as f32;
    let mut fixed_w = 0.0f32;
    let mut total_fr = 0.0f32;
    for t in &tracks {
        match *t {
            Length::Px(px) => fixed_w += px,
            Length::Percent(p) => fixed_w += inner_w * p / 100.0,
            Length::Rem(r) => fixed_w += r * 16.0,
            Length::Fr(fr) => total_fr += fr.max(0.0),
            Length::Auto => total_fr += 1.0,
        }
    }
    let rem_w = (inner_w - fixed_w - total_gap_x).max(0.0);
    tracks
        .iter()
        .map(|t| match *t {
            Length::Px(px) => px,
            Length::Percent(p) => inner_w * p / 100.0,
            Length::Rem(r) => r * 16.0,
            Length::Fr(fr) => {
                if total_fr > 0.0 {
                    rem_w * (fr / total_fr)
                } else {
                    0.0
                }
            }
            Length::Auto => {
                if total_fr > 0.0 {
                    rem_w / total_fr
                } else {
                    0.0
                }
            }
        })
        .collect()
}

fn arrange_grid(
    node: &LayoutNode,
    inner: Rect,
    child_sizes: &[(f32, f32)],
    registry: &LayoutRegistry,
    measured: &IndexMap<String, (f32, f32)>,
    rects: &mut IndexMap<String, Rect>,
) -> Result<(), UiError> {
    let s = &node.style;
    let col_widths = grid_col_widths(s, inner.w);
    let cols = col_widths.len();
    let rows = node.children.len().div_ceil(cols);
    let mut y = inner.y;
    for r in 0..rows {
        let mut row_h = 0.0f32;
        for c in 0..cols {
            let idx = r * cols + c;
            if let Some((_, ch)) = child_sizes.get(idx) {
                row_h = row_h.max(*ch);
            }
        }
        let mut x = inner.x;
        for (c, &cw) in col_widths.iter().enumerate() {
            let idx = r * cols + c;
            if let Some(child) = node.children.get(idx) {
                let cr = Rect::new(x, y, cw, row_h);
                arrange_node(child, cr, registry, measured, rects)?;
            }
            x += cw + s.gap;
        }
        y += row_h + s.gap;
    }
    Ok(())
}

/// Domain-space linear projection helper (Graph pan/zoom, Timeline scrubbing — `LAY-02`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DomainProjection {
    pub origin_x: f32,
    pub origin_y: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
}

impl Default for DomainProjection {
    fn default() -> Self {
        Self {
            origin_x: 0.0,
            origin_y: 0.0,
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
        }
    }
}

impl DomainProjection {
    pub fn domain_to_layout(&self, dx: f32, dy: f32) -> [f32; 2] {
        [
            self.origin_x + (dx + self.pan_x) * self.zoom,
            self.origin_y + (dy + self.pan_y) * self.zoom,
        ]
    }

    pub fn layout_to_domain(&self, lx: f32, ly: f32) -> [f32; 2] {
        let z = self.zoom.max(1e-5);
        [
            (lx - self.origin_x) / z - self.pan_x,
            (ly - self.origin_y) / z - self.pan_y,
        ]
    }

    /// Pointer-centric zoom keeping the domain point under `(px, py)` stationary (`SPECIFICATION.md` §12.1).
    pub fn zoom_at(&mut self, px: f32, py: f32, factor: f32) {
        let before = self.layout_to_domain(px, py);
        self.zoom = (self.zoom * factor).clamp(0.1, 20.0);
        let after = self.layout_to_domain(px, py);
        self.pan_x += after[0] - before[0];
        self.pan_y += after[1] - before[1];
    }
}
