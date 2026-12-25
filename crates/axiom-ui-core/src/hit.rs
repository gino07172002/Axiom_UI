//! 2D Affine Transform, Clip & Non-Rectangular Shape Hit-Testing (`HIT-01`, `ADR-006`).
//!
//! Enforces:
//! - `world = parent.compose(local)`
//! - Inverse affine hit; singular transforms (`|det| <= 1e-10`) are never hittable
//! - Ancestor clip stack tested before descending
//! - Reverse paint order (topmost child tested first)
//! - Explicit `hit_shape` decoupled from `paint_bounds` (shadows/glows never expand hit area)
//! - Polygon cutouts fall through to lower siblings/ancestors.

use crate::types::{Affine2D, FillRule, Shape};

#[derive(Debug, Clone)]
pub struct HitNode {
    pub id: String,
    pub matrix: Affine2D,
    pub hidden: bool,
    pub pointer_events: bool,
    pub clip: Option<(Shape, FillRule)>,
    pub hit_shape: Option<(Shape, FillRule)>,
    pub children: Vec<HitNode>,
}

impl HitNode {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            matrix: Affine2D::IDENTITY,
            hidden: false,
            pointer_events: true,
            clip: None,
            hit_shape: None,
            children: Vec::new(),
        }
    }

    pub fn with_matrix(mut self, m: Affine2D) -> Self {
        self.matrix = m;
        self
    }

    pub fn with_shape(mut self, shape: Shape) -> Self {
        self.hit_shape = Some((shape, FillRule::EvenOdd));
        self
    }

    pub fn with_clip(mut self, shape: Shape) -> Self {
        self.clip = Some((shape, FillRule::EvenOdd));
        self
    }

    pub fn with_children(mut self, children: Vec<HitNode>) -> Self {
        self.children = children;
        self
    }
}

struct ActiveClip<'a> {
    inv_world: Affine2D,
    shape: &'a Shape,
    rule: FillRule,
}

/// Perform topmost hit-test in surface space returning the winning node ID (`HIT-01`).
pub fn hit_test(root: &HitNode, surface_point: [f32; 2]) -> Option<String> {
    if !surface_point[0].is_finite() || !surface_point[1].is_finite() {
        return None;
    }
    let mut clips = Vec::new();
    visit_hit_filtered(root, Affine2D::IDENTITY, surface_point, &mut clips, &|_| {
        true
    })
}

/// Perform topmost hit-test directly over a slice of root `HitNode`s without cloning the tree,
/// pruning any node/subtree for which `allow_node(&node.id)` returns `false` (`HIT-01`).
pub fn hit_test_slice_filtered<F>(
    nodes: &[HitNode],
    surface_point: [f32; 2],
    allow_node: &F,
) -> Option<String>
where
    F: Fn(&str) -> bool,
{
    if !surface_point[0].is_finite() || !surface_point[1].is_finite() {
        return None;
    }
    let mut clips = Vec::new();
    for node in nodes.iter().rev() {
        if let Some(found) = visit_hit_filtered(
            node,
            Affine2D::IDENTITY,
            surface_point,
            &mut clips,
            allow_node,
        ) {
            return Some(found);
        }
    }
    None
}

fn visit_hit_filtered<'a, F>(
    node: &'a HitNode,
    parent_world: Affine2D,
    surface_point: [f32; 2],
    clips: &mut Vec<ActiveClip<'a>>,
    allow_node: &F,
) -> Option<String>
where
    F: Fn(&str) -> bool,
{
    if node.hidden {
        return None;
    }
    let world = parent_world.compose(node.matrix);
    // Singular or nonfinite transform is never hittable (`HIT-01`)
    let inv_world = world.inverse()?;
    let local = inv_world.transform_point(surface_point);

    // Must be inside every active ancestor clip
    for c in clips.iter() {
        let cp = c.inv_world.transform_point(surface_point);
        if !c.shape.contains_point_with_rule(cp[0], cp[1], c.rule) {
            return None;
        }
    }

    // Leaf fast path: test local clip & hit shape BEFORE `allow_node` so large flat scenes perform
    // zero visibility lookups on non-hit leaves.
    if node.children.is_empty() {
        if !node.pointer_events {
            return None;
        }
        if let Some((ref clip_shape, clip_rule)) = node.clip {
            if !clip_shape.contains_point_with_rule(local[0], local[1], clip_rule) {
                return None;
            }
        }
        if let Some((ref shape, rule)) = node.hit_shape {
            if shape.contains_point_with_rule(local[0], local[1], rule) && allow_node(&node.id) {
                return Some(node.id.clone());
            }
        }
        return None;
    }

    // If this container clips its subtree, test local point against node's own clip first
    let pushed_clip = if let Some((ref clip_shape, clip_rule)) = node.clip {
        if !clip_shape.contains_point_with_rule(local[0], local[1], clip_rule) {
            return None;
        }
        if !allow_node(&node.id) {
            return None;
        }
        clips.push(ActiveClip {
            inv_world,
            shape: clip_shape,
            rule: clip_rule,
        });
        true
    } else {
        if !allow_node(&node.id) {
            return None;
        }
        false
    };

    // Reverse paint order: topmost child wins
    let mut hit = None;
    for child in node.children.iter().rev() {
        if let Some(found) = visit_hit_filtered(child, world, surface_point, clips, allow_node) {
            hit = Some(found);
            break;
        }
    }

    if pushed_clip {
        clips.pop();
    }

    if hit.is_some() {
        return hit;
    }

    // Self hit test (respecting `pointer_events` and explicit `hit_shape`)
    if node.pointer_events {
        if let Some((ref shape, rule)) = node.hit_shape {
            if shape.contains_point_with_rule(local[0], local[1], rule) {
                return Some(node.id.clone());
            }
        }
    }
    None
}
