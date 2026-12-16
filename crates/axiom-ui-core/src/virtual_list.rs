//! High-Scale Fixed & Variable-Height Virtualization (`VIRT-01`, `VIRT-02`, `P2.5`).
//!
//! Guarantees:
//! - 100k+ dataset mounts only `<= visible + 2*overscan` retained row instances (`mounted_rows`)
//! - O(log N) prefix-height queries via Fenwick tree even with variable measured row heights
//! - Measuring a row above the viewport compensates `scroll_y` so the visible anchor stays locked
//! - Stable key-based `anchor_key` + `anchor_offset`, selection & focus preservation across inserts/sorts
//! - Generation-tagged async page requests (`PageRequest { page, generation }`) rejecting stale completions
//!   after `update_keys`, plus `Failed` state with retry
//! - Explicit offscreen active-editor policies (`Pin` | `Commit` | `Cancel`).

use crate::types::UiError;
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisibleRange {
    pub start: usize,
    pub end: usize,
}

impl VisibleRange {
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }
    pub fn mounted_count(&self) -> usize {
        self.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Deterministic fixed-height visible window with overscan (`VIRT-01`).
pub fn fixed_visible_range(
    item_count: usize,
    row_height: f32,
    scroll_y: f32,
    viewport_height: f32,
    overscan: usize,
) -> Result<VisibleRange, UiError> {
    if !row_height.is_finite() || row_height <= 0.0 {
        return Err(UiError::code(
            "invalid_row_height",
            "row_height must be finite and > 0",
        ));
    }
    if !viewport_height.is_finite() || viewport_height < 0.0 || !scroll_y.is_finite() {
        return Err(UiError::code(
            "invalid_viewport",
            "scroll_y and viewport_height must be finite",
        ));
    }
    if item_count == 0 {
        return Ok(VisibleRange { start: 0, end: 0 });
    }
    let total_h = item_count as f32 * row_height;
    let clamped_scroll = scroll_y.clamp(0.0, (total_h - viewport_height).max(0.0));
    let first = (clamped_scroll / row_height).floor() as usize;
    let visible = (viewport_height / row_height).ceil() as usize;
    let start = first.saturating_sub(overscan);
    let end = (first + visible + overscan).min(item_count);
    Ok(VisibleRange { start, end })
}

/// Pure anchor-preserving fixed-height scroll offset helper (`VIRT-01`).
pub fn anchor_scroll_fixed(
    anchor_index: usize,
    anchor_offset: f32,
    row_height: f32,
    item_count: usize,
    viewport_height: f32,
) -> f32 {
    let max_scroll = (item_count as f32 * row_height - viewport_height).max(0.0);
    (anchor_index as f32 * row_height + anchor_offset).clamp(0.0, max_scroll)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffscreenEditorPolicy {
    Pin,
    Commit,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FetchState {
    NotLoaded,
    Loading,
    Loaded,
    Failed,
}

/// Generation-tagged async page load request (`P2.5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PageRequest {
    pub page: usize,
    pub generation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveRowEditor {
    pub key: String,
    pub draft_value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommittedEdit {
    pub key: String,
    pub value: String,
}

/// Retained row instance mounted inside the virtual window (`VIRT-01`, `P2.5`).
#[derive(Debug, Clone, PartialEq)]
pub struct MountedRowInstance {
    pub key: String,
    pub index: usize,
    pub top: f32,
    pub height: f32,
    pub pinned: bool,
}

/// O(log N) Fenwick tree storing per-index height deltas (`actual_height - default_row_height`).
#[derive(Debug, Clone, Default)]
struct HeightFenwick {
    bit: Vec<f64>,
    deltas: Vec<f64>,
}

impl HeightFenwick {
    fn new(len: usize) -> Self {
        Self {
            bit: vec![0.0; len + 1],
            deltas: vec![0.0; len],
        }
    }

    fn set_delta(&mut self, idx: usize, new_delta: f64) {
        if idx >= self.deltas.len() {
            return;
        }
        let diff = new_delta - self.deltas[idx];
        if diff.abs() < 1e-12 {
            return;
        }
        self.deltas[idx] = new_delta;
        let mut i = idx + 1;
        while i < self.bit.len() {
            self.bit[i] += diff;
            i += i.isolate_lowest_one();
        }
    }

    /// Prefix sum of deltas for `0..count`.
    fn prefix_sum(&self, count: usize) -> f64 {
        let mut i = count.min(self.deltas.len());
        let mut sum = 0.0;
        while i > 0 {
            sum += self.bit[i];
            i -= i.isolate_lowest_one();
        }
        sum
    }
}

/// Stateful virtualized list/table controller supporting fixed & variable heights (O(log N)),
/// anchor-compensated measurement updates, generation-tagged async range paging, pinned/committed/
/// canceled row editors, and real mounted row instance reconciliation (`VIRT-01`, `VIRT-02`, `P2.5`).
#[derive(Debug, Clone)]
pub struct VirtualListController {
    pub keys: Vec<String>,
    key_to_index: HashMap<String, usize>,
    pub default_row_height: f32,
    pub measured_heights: IndexMap<String, f32>,
    fenwick: HeightFenwick,
    pub scroll_y: f32,
    pub viewport_height: f32,
    pub overscan: usize,
    pub selected_keys: IndexSet<String>,
    pub focused_key: Option<String>,
    pub anchor_key: Option<String>,
    pub anchor_offset: f32,
    pub editor_policy: OffscreenEditorPolicy,
    pub active_editor: Option<ActiveRowEditor>,
    pub committed_edits: Vec<CommittedEdit>,
    pub page_size: usize,
    pub data_generation: u64,
    pub page_states: IndexMap<usize, FetchState>,
    /// Retained live mounted row instances (strictly bounded by visible window + pinned editor).
    pub mounted_rows: IndexMap<String, MountedRowInstance>,
}

impl VirtualListController {
    pub fn new(
        keys: Vec<String>,
        default_row_height: f32,
        viewport_height: f32,
        overscan: usize,
    ) -> Self {
        let anchor_key = keys.first().cloned();
        let len = keys.len();
        let mut key_to_index = HashMap::with_capacity(len);
        for (i, k) in keys.iter().enumerate() {
            key_to_index.insert(k.clone(), i);
        }
        let mut ctrl = Self {
            keys,
            key_to_index,
            default_row_height: default_row_height.max(1.0),
            measured_heights: IndexMap::new(),
            fenwick: HeightFenwick::new(len),
            scroll_y: 0.0,
            viewport_height: viewport_height.max(0.0),
            overscan,
            selected_keys: IndexSet::new(),
            focused_key: None,
            anchor_key,
            anchor_offset: 0.0,
            editor_policy: OffscreenEditorPolicy::Pin,
            active_editor: None,
            committed_edits: Vec::new(),
            page_size: 64,
            data_generation: 1,
            page_states: IndexMap::new(),
            mounted_rows: IndexMap::new(),
        };
        ctrl.reconcile_mounted_rows();
        ctrl
    }

    pub fn row_height_of(&self, idx: usize) -> f32 {
        self.keys
            .get(idx)
            .and_then(|k| self.measured_heights.get(k).copied())
            .unwrap_or(self.default_row_height)
    }

    /// Record a measured row height in O(log N) and compensate `scroll_y` when the row sits
    /// strictly above the visible anchor so the viewport does NOT jump (`P2.5`).
    pub fn set_measured_height(&mut self, key: impl Into<String>, height: f32) {
        if !height.is_finite() || height <= 0.0 {
            return;
        }
        let key = key.into();
        let old_h = self
            .measured_heights
            .get(&key)
            .copied()
            .unwrap_or(self.default_row_height);
        let delta = height - old_h;
        self.measured_heights.insert(key.clone(), height);

        if let Some(&idx) = self.key_to_index.get(&key) {
            let anchor_idx = self
                .anchor_key
                .as_ref()
                .and_then(|ak| self.key_to_index.get(ak).copied());
            self.fenwick
                .set_delta(idx, (height - self.default_row_height) as f64);
            if let Some(aidx) = anchor_idx {
                if idx < aidx {
                    let max_scroll = (self.total_height() - self.viewport_height).max(0.0);
                    self.scroll_y = (self.scroll_y + delta).clamp(0.0, max_scroll);
                }
            }
            self.reconcile_mounted_rows();
        }
    }

    /// O(log N) total scrollable height.
    pub fn total_height(&self) -> f32 {
        (self.keys.len() as f64 * self.default_row_height as f64
            + self.fenwick.prefix_sum(self.keys.len())) as f32
    }

    /// O(log N) top pixel offset of row `idx`.
    pub fn row_top(&self, idx: usize) -> f32 {
        let clamped = idx.min(self.keys.len());
        (clamped as f64 * self.default_row_height as f64 + self.fenwick.prefix_sum(clamped)) as f32
    }

    /// O(log^2 N) binary search for the first row intersecting `y`.
    fn first_row_at_y(&self, y: f32) -> usize {
        let count = self.keys.len();
        if count == 0 {
            return 0;
        }
        if self.measured_heights.is_empty() {
            return ((y / self.default_row_height).floor().max(0.0) as usize).min(count - 1);
        }
        let mut lo = 0usize;
        let mut hi = count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let bot = self.row_top(mid) + self.row_height_of(mid);
            if bot <= y {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo.min(count - 1)
    }

    /// Compute mounted row indices in O(log N + visible) (including pinned active editor if `Pin`).
    pub fn visible_indices(&self) -> Vec<usize> {
        let count = self.keys.len();
        if count == 0 {
            return Vec::new();
        }
        let (start, end) = if self.measured_heights.is_empty() {
            let r = fixed_visible_range(
                count,
                self.default_row_height,
                self.scroll_y,
                self.viewport_height,
                self.overscan,
            )
            .unwrap();
            (r.start, r.end)
        } else {
            let max_scroll = (self.total_height() - self.viewport_height).max(0.0);
            let sy = self.scroll_y.clamp(0.0, max_scroll);
            let first = self.first_row_at_y(sy);
            let mut last = first + 1;
            let mut y = self.row_top(first) + self.row_height_of(first);
            while last < count && y < sy + self.viewport_height {
                y += self.row_height_of(last);
                last += 1;
            }
            (
                first.saturating_sub(self.overscan),
                (last + self.overscan).min(count),
            )
        };

        let mut indices: Vec<usize> = (start..end).collect();
        if self.editor_policy == OffscreenEditorPolicy::Pin {
            if let Some(ref ed) = self.active_editor {
                if let Some(&pos) = self.key_to_index.get(&ed.key) {
                    if !indices.contains(&pos) {
                        indices.push(pos);
                    }
                }
            }
        }
        indices
    }

    /// Reconcile real retained `mounted_rows` instances to match the active virtual window,
    /// preserving surviving row records in-place (`P2.5`).
    pub fn reconcile_mounted_rows(&mut self) {
        let indices = self.visible_indices();
        let pinned_key = if self.editor_policy == OffscreenEditorPolicy::Pin {
            self.active_editor.as_ref().map(|e| e.key.as_str())
        } else {
            None
        };
        let mut prev = std::mem::take(&mut self.mounted_rows);
        let mut next = IndexMap::with_capacity(indices.len());
        for idx in indices {
            if let Some(key) = self.keys.get(idx) {
                let top = self.row_top(idx);
                let height = self.row_height_of(idx);
                let pinned = pinned_key == Some(key.as_str())
                    && (top + height <= self.scroll_y
                        || top >= self.scroll_y + self.viewport_height);
                let row = if let Some(mut existing) = prev.shift_remove(key) {
                    existing.index = idx;
                    existing.top = top;
                    existing.height = height;
                    existing.pinned = pinned;
                    existing
                } else {
                    MountedRowInstance {
                        key: key.clone(),
                        index: idx,
                        top,
                        height,
                        pinned,
                    }
                };
                next.insert(key.clone(), row);
            }
        }
        self.mounted_rows = next;
    }

    /// Scroll to `new_scroll_y`, update stable anchor, reconcile mounted row instances, request
    /// missing async pages (returning page numbers), and apply `OffscreenEditorPolicy`.
    pub fn set_scroll(&mut self, new_scroll_y: f32) -> Vec<usize> {
        self.set_scroll_requests(new_scroll_y)
            .into_iter()
            .map(|r| r.page)
            .collect()
    }

    /// Scroll and return generation-tagged `PageRequest`s (`P2.5`).
    pub fn set_scroll_requests(&mut self, new_scroll_y: f32) -> Vec<PageRequest> {
        let max_scroll = (self.total_height() - self.viewport_height).max(0.0);
        self.scroll_y = new_scroll_y.clamp(0.0, max_scroll);
        self.capture_anchor();

        if let Some(ed) = self.active_editor.clone() {
            let in_window = self.key_to_index.get(&ed.key).copied().is_some_and(|idx| {
                let top = self.row_top(idx);
                let bot = top + self.row_height_of(idx);
                bot > self.scroll_y && top < self.scroll_y + self.viewport_height
            });
            if !in_window {
                match self.editor_policy {
                    OffscreenEditorPolicy::Pin => {}
                    OffscreenEditorPolicy::Commit => {
                        self.committed_edits.push(CommittedEdit {
                            key: ed.key,
                            value: ed.draft_value,
                        });
                        self.active_editor = None;
                    }
                    OffscreenEditorPolicy::Cancel => {
                        self.active_editor = None;
                    }
                }
            }
        }

        self.reconcile_mounted_rows();

        let vis = self.visible_indices();
        let mut needed = Vec::new();
        for idx in vis {
            let page = idx / self.page_size.max(1);
            let state = self
                .page_states
                .get(&page)
                .copied()
                .unwrap_or(FetchState::NotLoaded);
            if matches!(state, FetchState::NotLoaded | FetchState::Failed) {
                self.page_states.insert(page, FetchState::Loading);
                needed.push(PageRequest {
                    page,
                    generation: self.data_generation,
                });
            }
        }
        needed
    }

    /// Complete an async page load for the current generation (legacy helper).
    pub fn mark_page_loaded(&mut self, page: usize) {
        let _ = self.complete_page_load(page, self.data_generation);
    }

    /// Complete a generation-tagged async page load; returns `false` and ignores stale completions
    /// from an older `data_generation` (`P2.5`).
    pub fn complete_page_load(&mut self, page: usize, generation: u64) -> bool {
        if generation != self.data_generation {
            return false;
        }
        self.page_states.insert(page, FetchState::Loaded);
        true
    }

    /// Mark an in-flight page failed so the next scroll/retry can re-request it (`P2.5`).
    pub fn mark_page_failed(&mut self, page: usize, generation: u64) -> bool {
        if generation != self.data_generation {
            return false;
        }
        self.page_states.insert(page, FetchState::Failed);
        true
    }

    pub fn capture_anchor(&mut self) {
        let count = self.keys.len();
        if count == 0 {
            self.anchor_key = None;
            self.anchor_offset = 0.0;
            return;
        }
        let idx = self.first_row_at_y(self.scroll_y);
        let top = self.row_top(idx);
        self.anchor_key = Some(self.keys[idx].clone());
        self.anchor_offset = (self.scroll_y - top).max(0.0);
    }

    /// Replace/insert/sort data keys while keeping `anchor_key` stationary, rebuilding O(log N)
    /// height index, invalidating stale async page cache (`data_generation += 1`), and reconciling
    /// mounted rows (`VIRT-01`, `VIRT-02`, `P2.5`).
    pub fn update_keys(&mut self, new_keys: Vec<String>) {
        self.data_generation += 1;
        self.page_states.clear();

        let len = new_keys.len();
        self.key_to_index.clear();
        self.key_to_index.reserve(len);
        self.fenwick = HeightFenwick::new(len);
        for (i, k) in new_keys.iter().enumerate() {
            self.key_to_index.insert(k.clone(), i);
            if let Some(&mh) = self.measured_heights.get(k) {
                self.fenwick
                    .set_delta(i, (mh - self.default_row_height) as f64);
            }
        }
        self.keys = new_keys;

        let max_scroll = (self.total_height() - self.viewport_height).max(0.0);
        if let Some(ref anchor) = self.anchor_key {
            if let Some(&pos) = self.key_to_index.get(anchor) {
                let top = self.row_top(pos);
                self.scroll_y = (top + self.anchor_offset).clamp(0.0, max_scroll);
            } else {
                self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);
            }
        } else {
            self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);
        }

        self.selected_keys
            .retain(|k| self.key_to_index.contains_key(k));
        if let Some(ref foc) = self.focused_key {
            if !self.key_to_index.contains_key(foc) {
                self.focused_key = None;
            }
        }
        self.reconcile_mounted_rows();
    }

    pub fn begin_edit(&mut self, key: impl Into<String>, initial: impl Into<String>) {
        self.active_editor = Some(ActiveRowEditor {
            key: key.into(),
            draft_value: initial.into(),
        });
        self.reconcile_mounted_rows();
    }
}
