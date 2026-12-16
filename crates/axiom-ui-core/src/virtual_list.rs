//! Fixed-Height & Variable/Async Virtualization (`VIRT-01`, `VIRT-02`, `SPECIFICATION.md` §8).
//!
//! Ensures 100,000+ rows mount only viewport-visible + overscan instances (<=27 for 480/24/3),
//! preserves stable `(anchor_key, offset)` & selection across insertions/sorting, and supports
//! variable measured row heights, async range loading, and offscreen active-editor policies.

use crate::types::UiError;
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VisibleRange {
    pub start: usize,
    pub end: usize,
    pub scroll: f32,
    pub total_height: f32,
}

impl VisibleRange {
    pub fn mounted_count(&self) -> usize {
        self.end.saturating_sub(self.start)
    }
}

/// Pure fixed-height viewport window calculation (`VIRT-01`, matching v0.3 reference).
pub fn fixed_visible_range(
    count: usize,
    row_height: f32,
    scroll: f32,
    viewport_height: f32,
    overscan: usize,
) -> Result<VisibleRange, UiError> {
    if !row_height.is_finite()
        || row_height <= 0.0
        || !scroll.is_finite()
        || !viewport_height.is_finite()
        || viewport_height < 0.0
    {
        return Err(UiError::code(
            "invalid_range",
            "invalid virtual range parameters",
        ));
    }
    let total = count as f32 * row_height;
    let max_scroll = (total - viewport_height).max(0.0);
    let clamped_scroll = scroll.clamp(0.0, max_scroll);
    if count == 0 {
        return Ok(VisibleRange {
            start: 0,
            end: 0,
            scroll: 0.0,
            total_height: 0.0,
        });
    }
    let first = (clamped_scroll / row_height).floor() as usize;
    let last = ((clamped_scroll + viewport_height) / row_height).ceil() as usize;
    let start = first.saturating_sub(overscan);
    let end = (last + overscan).min(count);
    Ok(VisibleRange {
        start,
        end,
        scroll: clamped_scroll,
        total_height: total,
    })
}

/// Recompute scroll offset so `anchor_key` stays at the same intra-row pixel `offset` after insertion/sort (`VIRT-01`).
pub fn anchor_scroll_fixed(
    keys: &[String],
    anchor_key: &str,
    intra_row_offset: f32,
    row_height: f32,
) -> Option<f32> {
    let idx = keys.iter().position(|k| k == anchor_key)?;
    Some((idx as f32 * row_height + intra_row_offset).max(0.0))
}

/// Policy when a row currently being edited scrolls out of the visible viewport (`VIRT-02`, `SPECIFICATION.md` §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffscreenEditorPolicy {
    /// Keep the editing row instance pinned/mounted until editing finishes.
    Pin,
    /// Commit pending draft text to the data model and unmount the row.
    Commit,
    /// Discard pending draft text and unmount the row.
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FetchState {
    NotLoaded,
    Loading,
    Loaded,
    Failed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActiveRowEditor {
    pub key: String,
    pub draft_value: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CommittedEdit {
    pub key: String,
    pub value: String,
}

/// Variable-height + Async + Editor-aware Virtualized List controller (`VIRT-01`, `VIRT-02`).
#[derive(Debug, Clone)]
pub struct VirtualListController {
    pub keys: Vec<String>,
    pub default_row_height: f32,
    pub measured_heights: IndexMap<String, f32>,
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
    /// Async page states keyed by chunk/range index (`start / page_size`).
    pub page_size: usize,
    pub page_states: IndexMap<usize, FetchState>,
}

impl VirtualListController {
    pub fn new(
        keys: Vec<String>,
        default_row_height: f32,
        viewport_height: f32,
        overscan: usize,
    ) -> Self {
        let anchor_key = keys.first().cloned();
        Self {
            keys,
            default_row_height: default_row_height.max(1.0),
            measured_heights: IndexMap::new(),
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
            page_states: IndexMap::new(),
        }
    }

    pub fn row_height_of(&self, idx: usize) -> f32 {
        self.keys
            .get(idx)
            .and_then(|k| self.measured_heights.get(k).copied())
            .unwrap_or(self.default_row_height)
    }

    pub fn set_measured_height(&mut self, key: impl Into<String>, height: f32) {
        if height.is_finite() && height > 0.0 {
            self.measured_heights.insert(key.into(), height);
        }
    }

    pub fn total_height(&self) -> f32 {
        if self.measured_heights.is_empty() {
            self.keys.len() as f32 * self.default_row_height
        } else {
            (0..self.keys.len()).map(|i| self.row_height_of(i)).sum()
        }
    }

    pub fn row_top(&self, idx: usize) -> f32 {
        if self.measured_heights.is_empty() {
            idx as f32 * self.default_row_height
        } else {
            (0..idx.min(self.keys.len()))
                .map(|i| self.row_height_of(i))
                .sum()
        }
    }

    /// Compute mounted row indices (including pinned active editor if `OffscreenEditorPolicy::Pin`).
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
            let mut y = 0.0f32;
            let mut first = count;
            let mut last = 0usize;
            for i in 0..count {
                let h = self.row_height_of(i);
                if y + h > sy && first == count {
                    first = i;
                }
                if y < sy + self.viewport_height {
                    last = i + 1;
                } else {
                    break;
                }
                y += h;
            }
            if first == count {
                first = count.saturating_sub(1);
                last = count;
            }
            (
                first.saturating_sub(self.overscan),
                (last + self.overscan).min(count),
            )
        };

        let mut indices: Vec<usize> = (start..end).collect();
        if self.editor_policy == OffscreenEditorPolicy::Pin {
            if let Some(ref ed) = self.active_editor {
                if let Some(pos) = self.keys.iter().position(|k| k == &ed.key) {
                    if !indices.contains(&pos) {
                        indices.push(pos);
                    }
                }
            }
        }
        indices
    }

    /// Scroll to `new_scroll_y`, update stable anchor, request missing async pages,
    /// and apply `OffscreenEditorPolicy` if an active editor scrolls offscreen (`VIRT-02`).
    pub fn set_scroll(&mut self, new_scroll_y: f32) -> Vec<usize> {
        let max_scroll = (self.total_height() - self.viewport_height).max(0.0);
        self.scroll_y = new_scroll_y.clamp(0.0, max_scroll);
        self.capture_anchor();

        // Check active editor visibility
        if let Some(ed) = self.active_editor.clone() {
            let in_window = self
                .keys
                .iter()
                .position(|k| k == &ed.key)
                .is_some_and(|idx| {
                    let top = self.row_top(idx);
                    let bot = top + self.row_height_of(idx);
                    bot > self.scroll_y && top < self.scroll_y + self.viewport_height
                });
            if !in_window {
                match self.editor_policy {
                    OffscreenEditorPolicy::Pin => {
                        // Kept mounted in `visible_indices()`
                    }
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

        // Compute async pages needed for the visible range
        let vis = self.visible_indices();
        let mut needed_pages = Vec::new();
        for idx in vis {
            let page = idx / self.page_size.max(1);
            let state = self
                .page_states
                .get(&page)
                .copied()
                .unwrap_or(FetchState::NotLoaded);
            if state == FetchState::NotLoaded {
                self.page_states.insert(page, FetchState::Loading);
                needed_pages.push(page);
            }
        }
        needed_pages
    }

    pub fn mark_page_loaded(&mut self, page: usize) {
        self.page_states.insert(page, FetchState::Loaded);
    }

    pub fn capture_anchor(&mut self) {
        let count = self.keys.len();
        if count == 0 {
            self.anchor_key = None;
            self.anchor_offset = 0.0;
            return;
        }
        if self.measured_heights.is_empty() {
            let idx = ((self.scroll_y / self.default_row_height).floor() as usize).min(count - 1);
            self.anchor_key = Some(self.keys[idx].clone());
            self.anchor_offset = self.scroll_y - idx as f32 * self.default_row_height;
        } else {
            let mut y = 0.0f32;
            for i in 0..count {
                let h = self.row_height_of(i);
                if y + h > self.scroll_y || i + 1 == count {
                    self.anchor_key = Some(self.keys[i].clone());
                    self.anchor_offset = (self.scroll_y - y).max(0.0);
                    return;
                }
                y += h;
            }
        }
    }

    /// Replace/insert/sort data keys while keeping `anchor_key` stationary and preserving `selected_keys` & `focused_key` (`VIRT-01`, `VIRT-02`).
    pub fn update_keys(&mut self, new_keys: Vec<String>) {
        self.keys = new_keys;
        // Restore scroll to keep anchor stationary
        if let Some(ref anchor) = self.anchor_key {
            if let Some(pos) = self.keys.iter().position(|k| k == anchor) {
                let top = self.row_top(pos);
                let max_scroll = (self.total_height() - self.viewport_height).max(0.0);
                self.scroll_y = (top + self.anchor_offset).clamp(0.0, max_scroll);
            }
        }
        // Drop selection/focus only for keys that no longer exist
        let key_set: IndexSet<&str> = self.keys.iter().map(String::as_str).collect();
        self.selected_keys.retain(|k| key_set.contains(k.as_str()));
        if let Some(ref foc) = self.focused_key {
            if !key_set.contains(foc.as_str()) {
                self.focused_key = None;
            }
        }
    }

    pub fn begin_edit(&mut self, key: impl Into<String>, initial: impl Into<String>) {
        self.active_editor = Some(ActiveRowEditor {
            key: key.into(),
            draft_value: initial.into(),
        });
    }
}
