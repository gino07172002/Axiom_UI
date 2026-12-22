//! Real Docking / TabGroup / Split / Floating Workspace Engine (`DESK-01`, `DESK-03`).
//!
//! Serializes cleanly to JSON compatible with `SPECIFICATION.md` §10 & Axiom's `editor/layout.rs`
//! spec v1 (`Split(axis, ratio, children)`, `TabGroup(selected, panes)`, `Floating(surface, bounds)`),
//! validates unique pane IDs & acyclicity, supports drop-zone preview, reparenting, drag cancel/restore,
//! and emits transparent `ViewportHole` regions for 3D views (`ADR-0014`).

use axiom_ui_core::{Rect, UiError};
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitAxis {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DropZone {
    CenterTab,
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DockNode {
    Split {
        axis: SplitAxis,
        ratio: f32,
        first: Box<DockNode>,
        second: Box<DockNode>,
    },
    TabGroup {
        selected: usize,
        panes: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FloatingPane {
    pub surface_id: u64,
    pub bounds: Rect,
    pub root: DockNode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DockWorkspace {
    pub v: u32,
    #[serde(default)]
    pub main: Option<DockNode>,
    #[serde(default)]
    pub windows: Vec<FloatingPane>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DockDragPreview {
    pub pane_id: String,
    pub target_pane: String,
    pub zone: DropZone,
    pub highlight_rect: Rect,
}

/// Laid-out tab group geometry computed by `DockController::compute_layout_parts` (`C6`, `G-46`).
#[derive(Debug, Clone, PartialEq)]
pub struct DockTabGroupLayout {
    pub group_bounds: Rect,
    pub strip_rect: Rect,
    pub content_rect: Rect,
    pub panes: Vec<String>,
    pub selected: usize,
    pub active_pane: String,
}

/// Laid-out interactive split divider computed by `DockController::compute_layout_parts` (`C6`).
#[derive(Debug, Clone, PartialEq)]
pub struct DockSplitterLayout {
    /// Path of `0` (first) / `1` (second) hops from root to this `DockNode::Split`.
    pub path: Vec<u8>,
    pub axis: SplitAxis,
    pub rect: Rect,
    pub parent_bounds: Rect,
}

#[derive(Debug, Clone)]
pub struct DockController {
    pub workspace: DockWorkspace,
    /// Snapshot taken on drag begin so Cancel restores exact prior workspace (`DESK-01`).
    drag_backup: Option<DockWorkspace>,
    pub drag_preview: Option<DockDragPreview>,
    /// Panes that leave transparent holes for 3D swapchain rendering (e.g. `Scene`, `Game`).
    pub transparent_panes: IndexSet<String>,
}

impl DockController {
    pub fn new(workspace: DockWorkspace) -> Result<Self, UiError> {
        workspace.validate()?;
        let mut transparent_panes = IndexSet::new();
        transparent_panes.insert("Scene".into());
        transparent_panes.insert("Game".into());
        Ok(Self {
            workspace,
            drag_backup: None,
            drag_preview: None,
            transparent_panes,
        })
    }

    /// Standard Unity/Studio-like 4-pane Axiom Editor workspace.
    pub fn studio_default() -> Self {
        let ws = DockWorkspace {
            v: 1,
            main: Some(DockNode::Split {
                axis: SplitAxis::Horizontal,
                ratio: 0.18,
                first: Box::new(DockNode::TabGroup {
                    selected: 0,
                    panes: vec!["Hierarchy".into()],
                }),
                second: Box::new(DockNode::Split {
                    axis: SplitAxis::Horizontal,
                    ratio: 0.72,
                    first: Box::new(DockNode::Split {
                        axis: SplitAxis::Vertical,
                        ratio: 0.74,
                        first: Box::new(DockNode::TabGroup {
                            selected: 0,
                            panes: vec!["Scene".into(), "Game".into()],
                        }),
                        second: Box::new(DockNode::TabGroup {
                            selected: 0,
                            panes: vec!["Console".into(), "Assets".into(), "Profiler".into()],
                        }),
                    }),
                    second: Box::new(DockNode::TabGroup {
                        selected: 0,
                        panes: vec!["Inspector".into(), "World".into()],
                    }),
                }),
            }),
            windows: Vec::new(),
        };
        Self::new(ws).unwrap()
    }

    /// Compute pane rects across main surface AND floating windows (`P2.9`).
    pub fn compute_pane_rects(&self, bounds: Rect) -> IndexMap<String, Rect> {
        let mut out = IndexMap::new();
        if let Some(ref main) = self.workspace.main {
            layout_dock_node(main, bounds, &mut out);
        }
        for w in &self.workspace.windows {
            layout_dock_node(&w.root, w.bounds, &mut out);
        }
        out
    }

    /// Compute per-surface pane rects (`surface_id == 1` for main, `w.surface_id` for floating windows).
    pub fn compute_surface_pane_rects(
        &self,
        main_bounds: Rect,
    ) -> IndexMap<u64, IndexMap<String, Rect>> {
        let mut per_surface = IndexMap::new();
        if let Some(ref main) = self.workspace.main {
            let mut m = IndexMap::new();
            layout_dock_node(main, main_bounds, &mut m);
            per_surface.insert(1, m);
        }
        for w in &self.workspace.windows {
            let mut fm = IndexMap::new();
            layout_dock_node(&w.root, w.bounds, &mut fm);
            per_surface.insert(w.surface_id, fm);
        }
        per_surface
    }

    pub fn select_tab(&mut self, pane_id: &str) -> bool {
        self.workspace
            .main
            .as_mut()
            .is_some_and(|m| select_tab_in_node(m, pane_id))
            || self
                .workspace
                .windows
                .iter_mut()
                .any(|w| select_tab_in_node(&mut w.root, pane_id))
    }

    pub fn set_root_split_ratio(&mut self, new_ratio: f32) {
        if let Some(DockNode::Split { ref mut ratio, .. }) = self.workspace.main {
            *ratio = new_ratio.clamp(0.1, 0.9);
        }
    }

    /// Compute interactive tab groups and splitters for `DockWidget` (`C6`, `G-46`).
    pub fn compute_layout_parts(
        &self,
        bounds: Rect,
        strip_height: f32,
    ) -> (Vec<DockTabGroupLayout>, Vec<DockSplitterLayout>) {
        let mut groups = Vec::new();
        let mut splitters = Vec::new();
        if let Some(ref main) = self.workspace.main {
            let mut path = Vec::new();
            collect_dock_parts(
                main,
                bounds,
                strip_height,
                &mut path,
                &mut groups,
                &mut splitters,
            );
        }
        (groups, splitters)
    }

    /// Update a nested split node's ratio by its binary tree path (`0` = first, `1` = second, `C6`).
    pub fn set_split_ratio_at_path(&mut self, path: &[u8], new_ratio: f32) -> bool {
        let Some(ref mut root) = self.workspace.main else {
            return false;
        };
        let mut cur = root;
        for &step in path {
            match cur {
                DockNode::Split { first, second, .. } => {
                    cur = if step == 0 { first } else { second };
                }
                DockNode::TabGroup { .. } => return false,
            }
        }
        if let DockNode::Split { ref mut ratio, .. } = cur {
            *ratio = new_ratio.clamp(0.1, 0.9);
            return true;
        }
        false
    }

    /// Remove/close a pane from the workspace (refusing if it would empty the entire workspace, `C6`).
    pub fn close_pane(&mut self, pane_id: &str) -> Result<bool, UiError> {
        let mut draft = self.workspace.clone();
        if !remove_pane_from_workspace(&mut draft, pane_id, false) {
            return Ok(false);
        }
        draft.validate()?;
        self.workspace = draft;
        Ok(true)
    }

    /// Reorder a tab inside its owning `TabGroup` (`C6`).
    pub fn reorder_tab(&mut self, pane_id: &str, to_index: usize) -> bool {
        self.workspace
            .main
            .as_mut()
            .is_some_and(|m| reorder_tab_in_node(m, pane_id, to_index))
    }

    /// Determine which target pane and `DropZone` a pointer at `(x, y)` hovers (`C6`).
    pub fn hit_drop_zone(
        &self,
        x: f32,
        y: f32,
        bounds: Rect,
        strip_height: f32,
    ) -> Option<(String, DropZone, Rect)> {
        let (groups, _) = self.compute_layout_parts(bounds, strip_height);
        for g in groups {
            if !g.group_bounds.contains(x, y) {
                continue;
            }
            let r = g.group_bounds;
            let nx = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
            let ny = ((y - r.y) / r.h.max(1.0)).clamp(0.0, 1.0);
            let zone = if y <= g.strip_rect.bottom() {
                DropZone::CenterTab
            } else if nx < 0.25 {
                DropZone::Left
            } else if nx > 0.75 {
                DropZone::Right
            } else if ny < 0.25 {
                DropZone::Top
            } else if ny > 0.75 {
                DropZone::Bottom
            } else {
                DropZone::CenterTab
            };
            let hl = match zone {
                DropZone::CenterTab => r,
                DropZone::Left => Rect::new(r.x, r.y, r.w * 0.5, r.h),
                DropZone::Right => Rect::new(r.x + r.w * 0.5, r.y, r.w * 0.5, r.h),
                DropZone::Top => Rect::new(r.x, r.y, r.w, r.h * 0.5),
                DropZone::Bottom => Rect::new(r.x, r.y + r.h * 0.5, r.w, r.h * 0.5),
            };
            return Some((g.active_pane, zone, hl));
        }
        None
    }

    /// Begin dragging a pane, saving a snapshot for cancel/restore.
    pub fn begin_drag(&mut self, pane_id: &str) -> Result<(), UiError> {
        if !self.workspace.contains_pane(pane_id) {
            return Err(UiError::code(
                "unknown_pane",
                format!("unknown pane '{pane_id}'"),
            ));
        }
        self.drag_backup = Some(self.workspace.clone());
        self.drag_preview = None;
        Ok(())
    }

    /// Compute live drop-zone highlight rect for pointer hovering over `target_pane`.
    pub fn update_drag_preview(
        &mut self,
        pane_id: &str,
        target_pane: &str,
        zone: DropZone,
        bounds: Rect,
    ) -> Option<DockDragPreview> {
        let rects = self.compute_pane_rects(bounds);
        let tr = *rects.get(target_pane)?;
        let highlight = match zone {
            DropZone::CenterTab => tr,
            DropZone::Left => Rect::new(tr.x, tr.y, tr.w * 0.5, tr.h),
            DropZone::Right => Rect::new(tr.x + tr.w * 0.5, tr.y, tr.w * 0.5, tr.h),
            DropZone::Top => Rect::new(tr.x, tr.y, tr.w, tr.h * 0.5),
            DropZone::Bottom => Rect::new(tr.x, tr.y + tr.h * 0.5, tr.w, tr.h * 0.5),
        };
        let prev = DockDragPreview {
            pane_id: pane_id.to_string(),
            target_pane: target_pane.to_string(),
            zone,
            highlight_rect: highlight,
        };
        self.drag_preview = Some(prev.clone());
        Some(prev)
    }

    /// Cancel drag and restore exact workspace snapshot (`DESK-01`).
    pub fn cancel_drag(&mut self) {
        if let Some(backup) = self.drag_backup.take() {
            self.workspace = backup;
        }
        self.drag_preview = None;
    }

    /// Commit reparenting `pane_id` onto `target_pane` at `zone` atomically (`DESK-01`).
    pub fn dock_pane(
        &mut self,
        pane_id: &str,
        target_pane: &str,
        zone: DropZone,
    ) -> Result<(), UiError> {
        if pane_id == target_pane {
            self.drag_preview = None;
            self.drag_backup = None;
            return Ok(());
        }
        let mut draft = self.workspace.clone();
        if !remove_pane_from_workspace(&mut draft, pane_id, false) {
            return Err(UiError::code(
                "unknown_pane",
                format!("unknown pane '{pane_id}'"),
            ));
        }
        if !insert_pane_into_workspace(&mut draft, pane_id, target_pane, zone) {
            return Err(UiError::code(
                "unknown_pane",
                format!("unknown target pane '{target_pane}'"),
            ));
        }
        draft.validate()?;
        self.workspace = draft;
        self.drag_preview = None;
        self.drag_backup = None;
        Ok(())
    }

    /// Detach a pane into a floating window (`DESK-03`).
    pub fn float_pane(
        &mut self,
        pane_id: &str,
        surface_id: u64,
        bounds: Rect,
    ) -> Result<(), UiError> {
        if self.transparent_panes.contains(pane_id) {
            return Err(UiError::code(
                "cannot_float_viewport",
                format!("viewport pane '{pane_id}' stays docked to share swapchain"),
            ));
        }
        let mut draft = self.workspace.clone();
        if !remove_pane_from_workspace(&mut draft, pane_id, true) {
            return Err(UiError::code(
                "unknown_pane",
                format!("unknown pane '{pane_id}'"),
            ));
        }
        draft.windows.push(FloatingPane {
            surface_id,
            bounds,
            root: DockNode::TabGroup {
                selected: 0,
                panes: vec![pane_id.to_string()],
            },
        });
        draft.validate()?;
        self.workspace = draft;
        self.drag_preview = None;
        self.drag_backup = None;
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, UiError> {
        serde_json::to_string_pretty(&self.workspace)
            .map_err(|e| UiError::code("serialize_error", format!("dock serialize: {e}")))
    }

    pub fn from_json(json: &str) -> Result<Self, UiError> {
        let ws: DockWorkspace = serde_json::from_str(json)
            .map_err(|e| UiError::code("deserialize_error", format!("dock deserialize: {e}")))?;
        Self::new(ws)
    }
}

impl DockWorkspace {
    pub fn validate(&self) -> Result<(), UiError> {
        if self.v != 1 {
            return Err(UiError::code(
                "unsupported_version",
                format!("dock v={} != 1", self.v),
            ));
        }
        if self.main.is_none() && self.windows.is_empty() {
            return Err(UiError::code(
                "empty_workspace",
                "dock workspace must have either a main node or at least one floating window",
            ));
        }
        let mut seen = IndexSet::new();
        if let Some(ref main) = self.main {
            validate_node(main, &mut seen, 0)?;
        }
        let mut surfaces = IndexSet::new();
        for w in &self.windows {
            if !surfaces.insert(w.surface_id) {
                return Err(UiError::code(
                    "duplicate_surface",
                    "duplicate floating surface_id",
                ));
            }
            if !w.bounds.is_positive() {
                return Err(UiError::code(
                    "invalid_bounds",
                    "floating bounds must be positive",
                ));
            }
            validate_node(&w.root, &mut seen, 0)?;
        }
        Ok(())
    }

    pub fn contains_pane(&self, pane_id: &str) -> bool {
        let mut seen = IndexSet::new();
        if let Some(ref main) = self.main {
            let _ = validate_node(main, &mut seen, 0);
        }
        for w in &self.windows {
            let _ = validate_node(&w.root, &mut seen, 0);
        }
        seen.contains(pane_id)
    }

    pub fn pane_count(&self) -> usize {
        let mut seen = IndexSet::new();
        if let Some(ref main) = self.main {
            let _ = validate_node(main, &mut seen, 0);
        }
        for w in &self.windows {
            let _ = validate_node(&w.root, &mut seen, 0);
        }
        seen.len()
    }
}

fn validate_node(
    node: &DockNode,
    seen: &mut IndexSet<String>,
    depth: usize,
) -> Result<(), UiError> {
    if depth > 32 {
        return Err(UiError::code(
            "dock_depth",
            "dock tree exceeded depth limit",
        ));
    }
    match node {
        DockNode::Split {
            ratio,
            first,
            second,
            ..
        } => {
            if !ratio.is_finite() || *ratio <= 0.0 || *ratio >= 1.0 {
                return Err(UiError::code(
                    "invalid_ratio",
                    format!("bad split ratio {ratio}"),
                ));
            }
            validate_node(first, seen, depth + 1)?;
            validate_node(second, seen, depth + 1)?;
        }
        DockNode::TabGroup { selected, panes } => {
            if panes.is_empty() {
                return Err(UiError::code(
                    "empty_tab_group",
                    "tab group cannot be empty",
                ));
            }
            if *selected >= panes.len() {
                return Err(UiError::code("invalid_tab", "selected tab out of range"));
            }
            for p in panes {
                if p.is_empty() || !seen.insert(p.clone()) {
                    return Err(UiError::code(
                        "duplicate_pane",
                        format!("duplicate or empty pane ID '{p}'"),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn layout_dock_node(node: &DockNode, bounds: Rect, out: &mut IndexMap<String, Rect>) {
    match node {
        DockNode::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let sep = 1.0;
            let (r1, r2) = match axis {
                SplitAxis::Horizontal => {
                    let w1 = ((bounds.w - sep) * ratio).round().max(1.0);
                    let w2 = (bounds.w - sep - w1).max(1.0);
                    (
                        Rect::new(bounds.x, bounds.y, w1, bounds.h),
                        Rect::new(bounds.x + w1 + sep, bounds.y, w2, bounds.h),
                    )
                }
                SplitAxis::Vertical => {
                    let h1 = ((bounds.h - sep) * ratio).round().max(1.0);
                    let h2 = (bounds.h - sep - h1).max(1.0);
                    (
                        Rect::new(bounds.x, bounds.y, bounds.w, h1),
                        Rect::new(bounds.x, bounds.y + h1 + sep, bounds.w, h2),
                    )
                }
            };
            layout_dock_node(first, r1, out);
            layout_dock_node(second, r2, out);
        }
        DockNode::TabGroup { panes, .. } => {
            for p in panes {
                out.insert(p.clone(), bounds);
            }
        }
    }
}

fn collect_dock_parts(
    node: &DockNode,
    bounds: Rect,
    strip_height: f32,
    path: &mut Vec<u8>,
    groups: &mut Vec<DockTabGroupLayout>,
    splitters: &mut Vec<DockSplitterLayout>,
) {
    match node {
        DockNode::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let sep = 4.0;
            let (r1, sep_r, r2) = match axis {
                SplitAxis::Horizontal => {
                    let w1 = ((bounds.w - sep) * ratio).round().max(1.0);
                    let w2 = (bounds.w - sep - w1).max(1.0);
                    (
                        Rect::new(bounds.x, bounds.y, w1, bounds.h),
                        Rect::new(bounds.x + w1, bounds.y, sep, bounds.h),
                        Rect::new(bounds.x + w1 + sep, bounds.y, w2, bounds.h),
                    )
                }
                SplitAxis::Vertical => {
                    let h1 = ((bounds.h - sep) * ratio).round().max(1.0);
                    let h2 = (bounds.h - sep - h1).max(1.0);
                    (
                        Rect::new(bounds.x, bounds.y, bounds.w, h1),
                        Rect::new(bounds.x, bounds.y + h1, bounds.w, sep),
                        Rect::new(bounds.x, bounds.y + h1 + sep, bounds.w, h2),
                    )
                }
            };
            splitters.push(DockSplitterLayout {
                path: path.clone(),
                axis: *axis,
                rect: sep_r,
                parent_bounds: bounds,
            });
            path.push(0);
            collect_dock_parts(first, r1, strip_height, path, groups, splitters);
            path.pop();
            path.push(1);
            collect_dock_parts(second, r2, strip_height, path, groups, splitters);
            path.pop();
        }
        DockNode::TabGroup { selected, panes } => {
            let sh = strip_height.min(bounds.h);
            let active_pane = panes
                .get(*selected)
                .or_else(|| panes.first())
                .cloned()
                .unwrap_or_default();
            groups.push(DockTabGroupLayout {
                group_bounds: bounds,
                strip_rect: Rect::new(bounds.x, bounds.y, bounds.w, sh),
                content_rect: Rect::new(
                    bounds.x,
                    bounds.y + sh,
                    bounds.w,
                    (bounds.h - sh).max(1.0),
                ),
                panes: panes.clone(),
                selected: *selected,
                active_pane,
            });
        }
    }
}

fn reorder_tab_in_node(node: &mut DockNode, pane_id: &str, to_index: usize) -> bool {
    match node {
        DockNode::Split { first, second, .. } => {
            reorder_tab_in_node(first, pane_id, to_index)
                || reorder_tab_in_node(second, pane_id, to_index)
        }
        DockNode::TabGroup { selected, panes } => {
            let Some(from) = panes.iter().position(|p| p == pane_id) else {
                return false;
            };
            let target = to_index.min(panes.len().saturating_sub(1));
            if from != target {
                let item = panes.remove(from);
                panes.insert(target, item);
            }
            *selected = target;
            true
        }
    }
}

fn select_tab_in_node(node: &mut DockNode, pane_id: &str) -> bool {
    match node {
        DockNode::Split { first, second, .. } => {
            select_tab_in_node(first, pane_id) || select_tab_in_node(second, pane_id)
        }
        DockNode::TabGroup { selected, panes } => {
            if let Some(pos) = panes.iter().position(|p| p == pane_id) {
                *selected = pos;
                true
            } else {
                false
            }
        }
    }
}

enum RemoveOutcome {
    NotFound,
    RemovedStillValid,
    RemovedNowEmpty,
}

fn remove_pane_from_node(node: &mut DockNode, pane_id: &str) -> RemoveOutcome {
    match node {
        DockNode::TabGroup { selected, panes } => {
            let Some(pos) = panes.iter().position(|p| p == pane_id) else {
                return RemoveOutcome::NotFound;
            };
            // Preserve active tab by pane ID when removing a sibling before the active tab (`P2.9`)
            let prev_active_id = panes.get(*selected).cloned();
            panes.remove(pos);
            if panes.is_empty() {
                RemoveOutcome::RemovedNowEmpty
            } else {
                if let Some(active_id) = prev_active_id {
                    if let Some(new_idx) = panes.iter().position(|p| p == &active_id) {
                        *selected = new_idx;
                    } else {
                        *selected = (*selected).min(panes.len() - 1);
                    }
                } else {
                    *selected = (*selected).min(panes.len() - 1);
                }
                RemoveOutcome::RemovedStillValid
            }
        }
        DockNode::Split { first, second, .. } => {
            match remove_pane_from_node(first, pane_id) {
                RemoveOutcome::RemovedStillValid => return RemoveOutcome::RemovedStillValid,
                RemoveOutcome::RemovedNowEmpty => {
                    let replacement = (**second).clone();
                    *node = replacement;
                    return RemoveOutcome::RemovedStillValid;
                }
                RemoveOutcome::NotFound => {}
            }
            match remove_pane_from_node(second, pane_id) {
                RemoveOutcome::RemovedStillValid => RemoveOutcome::RemovedStillValid,
                RemoveOutcome::RemovedNowEmpty => {
                    let replacement = (**first).clone();
                    *node = replacement;
                    RemoveOutcome::RemovedStillValid
                }
                RemoveOutcome::NotFound => RemoveOutcome::NotFound,
            }
        }
    }
}

fn remove_pane_from_workspace(
    ws: &mut DockWorkspace,
    pane_id: &str,
    allow_empty_main: bool,
) -> bool {
    if let Some(ref mut main) = ws.main {
        match remove_pane_from_node(main, pane_id) {
            RemoveOutcome::RemovedStillValid => return true,
            RemoveOutcome::RemovedNowEmpty => {
                if allow_empty_main || !ws.windows.is_empty() {
                    ws.main = None;
                    return true;
                }
                return false;
            }
            RemoveOutcome::NotFound => {}
        }
    }
    let mut empty_idx = None;
    for (idx, w) in ws.windows.iter_mut().enumerate() {
        match remove_pane_from_node(&mut w.root, pane_id) {
            RemoveOutcome::RemovedStillValid => return true,
            RemoveOutcome::RemovedNowEmpty => {
                empty_idx = Some(idx);
                break;
            }
            RemoveOutcome::NotFound => {}
        }
    }
    if let Some(i) = empty_idx {
        ws.windows.remove(i);
        return true;
    }
    false
}

fn insert_pane_into_node(
    node: &mut DockNode,
    pane_id: &str,
    target_pane: &str,
    zone: DropZone,
) -> bool {
    match node {
        DockNode::Split { first, second, .. } => {
            insert_pane_into_node(first, pane_id, target_pane, zone)
                || insert_pane_into_node(second, pane_id, target_pane, zone)
        }
        DockNode::TabGroup { selected, panes } => {
            if !panes.iter().any(|p| p == target_pane) {
                return false;
            }
            match zone {
                DropZone::CenterTab => {
                    panes.push(pane_id.to_string());
                    *selected = panes.len() - 1;
                }
                DropZone::Left | DropZone::Right | DropZone::Top | DropZone::Bottom => {
                    let existing = DockNode::TabGroup {
                        selected: *selected,
                        panes: panes.clone(),
                    };
                    let new_leaf = DockNode::TabGroup {
                        selected: 0,
                        panes: vec![pane_id.to_string()],
                    };
                    let (axis, first, second) = match zone {
                        DropZone::Left => (SplitAxis::Horizontal, new_leaf, existing),
                        DropZone::Right => (SplitAxis::Horizontal, existing, new_leaf),
                        DropZone::Top => (SplitAxis::Vertical, new_leaf, existing),
                        DropZone::Bottom => (SplitAxis::Vertical, existing, new_leaf),
                        DropZone::CenterTab => unreachable!(),
                    };
                    *node = DockNode::Split {
                        axis,
                        ratio: 0.5,
                        first: Box::new(first),
                        second: Box::new(second),
                    };
                }
            }
            true
        }
    }
}

fn insert_pane_into_workspace(
    ws: &mut DockWorkspace,
    pane_id: &str,
    target_pane: &str,
    zone: DropZone,
) -> bool {
    if let Some(ref mut main) = ws.main {
        if insert_pane_into_node(main, pane_id, target_pane, zone) {
            return true;
        }
    }
    for w in &mut ws.windows {
        if insert_pane_into_node(&mut w.root, pane_id, target_pane, zone) {
            return true;
        }
    }
    false
}
