//! Desktop Controls, Grapheme-Aware Text Input (IME/Clipboard/Undo), Modal Focus Trap,
//! Shortcut Scopes, TreeView, PropertyGrid, Menus & Studio/FileExplorer GPU DisplayList Builders
//! (`DESK-01`, `DESK-02`, `DESK-03`).

use crate::dock::{DockController, DockNode};
use axiom_ui_core::{
    Color, ColorProfile, DisplayCmd, DisplayList, DropShadow, PaintFill, Rect, Shape, StrokeStyle,
    TextAlign, TypedValue, VirtualListController,
};
use indexmap::{IndexMap, IndexSet};
use unicode_segmentation::UnicodeSegmentation;

// ============================================================================
// 1. Grapheme-Aware Text Input with Selection, Undo/Redo, IME & Clipboard (DESK-02)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextInputModel {
    pub text: String,
    /// Caret index measured in UAX #29 grapheme clusters (NEVER raw UTF-8 bytes or codepoints!).
    pub caret: usize,
    /// Optional selection anchor in grapheme indices.
    pub anchor: Option<usize>,
    /// Active IME preedit composition string (e.g. `"にほん"` before committing `"日本"`).
    pub ime_preedit: String,
    undo_stack: Vec<(String, usize)>,
    redo_stack: Vec<(String, usize)>,
}

impl Default for TextInputModel {
    fn default() -> Self {
        Self::new("")
    }
}

impl TextInputModel {
    pub fn new(initial: impl Into<String>) -> Self {
        let text = initial.into();
        let caret = text.graphemes(true).count();
        Self {
            text,
            caret,
            anchor: None,
            ime_preedit: String::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn grapheme_len(&self) -> usize {
        self.text.graphemes(true).count()
    }

    fn grapheme_byte_offset(&self, g_idx: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .nth(g_idx)
            .map(|(b, _)| b)
            .unwrap_or(self.text.len())
    }

    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        if a == self.caret {
            None
        } else {
            Some((a.min(self.caret), a.max(self.caret)))
        }
    }

    pub fn selected_text(&self) -> String {
        let Some((lo, hi)) = self.selection_range() else {
            return String::new();
        };
        let b0 = self.grapheme_byte_offset(lo);
        let b1 = self.grapheme_byte_offset(hi);
        self.text[b0..b1].to_string()
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.caret = self.grapheme_len();
    }

    pub fn move_left(&mut self, shift: bool) {
        if shift {
            if self.anchor.is_none() {
                self.anchor = Some(self.caret);
            }
        } else {
            self.anchor = None;
        }
        self.caret = self.caret.saturating_sub(1);
    }

    pub fn move_right(&mut self, shift: bool) {
        if shift {
            if self.anchor.is_none() {
                self.anchor = Some(self.caret);
            }
        } else {
            self.anchor = None;
        }
        self.caret = (self.caret + 1).min(self.grapheme_len());
    }

    fn push_undo(&mut self) {
        self.undo_stack.push((self.text.clone(), self.caret));
        if self.undo_stack.len() > 256 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn insert_text(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        self.push_undo();
        self.delete_selection_no_undo();
        let b = self.grapheme_byte_offset(self.caret);
        self.text.insert_str(b, s);
        self.caret += s.graphemes(true).count();
    }

    pub fn backspace(&mut self) {
        if self.selection_range().is_some() {
            self.push_undo();
            self.delete_selection_no_undo();
            return;
        }
        if self.caret == 0 {
            return;
        }
        self.push_undo();
        let b0 = self.grapheme_byte_offset(self.caret - 1);
        let b1 = self.grapheme_byte_offset(self.caret);
        self.text.replace_range(b0..b1, "");
        self.caret -= 1;
    }

    fn delete_selection_no_undo(&mut self) {
        if let Some((lo, hi)) = self.selection_range() {
            let b0 = self.grapheme_byte_offset(lo);
            let b1 = self.grapheme_byte_offset(hi);
            self.text.replace_range(b0..b1, "");
            self.caret = lo;
            self.anchor = None;
        }
    }

    pub fn set_ime_preedit(&mut self, preedit: impl Into<String>) {
        self.ime_preedit = preedit.into();
    }

    pub fn commit_ime(&mut self, committed: &str) {
        self.ime_preedit.clear();
        self.insert_text(committed);
    }

    pub fn display_text(&self) -> String {
        if self.ime_preedit.is_empty() {
            return self.text.clone();
        }
        let b = self.grapheme_byte_offset(self.caret);
        format!("{}{}{}", &self.text[..b], self.ime_preedit, &self.text[b..])
    }

    pub fn copy(&self) -> String {
        self.selected_text()
    }

    pub fn cut(&mut self) -> String {
        let sel = self.selected_text();
        if !sel.is_empty() {
            self.push_undo();
            self.delete_selection_no_undo();
        }
        sel
    }

    pub fn paste(&mut self, clip: &str) {
        self.insert_text(clip);
    }

    pub fn undo(&mut self) -> bool {
        let Some((prev_text, prev_caret)) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push((self.text.clone(), self.caret));
        self.text = prev_text;
        self.caret = prev_caret;
        self.anchor = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some((next_text, next_caret)) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push((self.text.clone(), self.caret));
        self.text = next_text;
        self.caret = next_caret;
        self.anchor = None;
        true
    }
}

// ============================================================================
// 2. Focus Scopes, Modal Focus Trap & Restore, Scoped Shortcut Router (DESK-02)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutScope {
    FocusScope,
    Document,
    App,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalScope {
    pub modal_id: String,
    pub focusables: Vec<String>,
    pub restore_focus: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct FocusAndShortcutManager {
    pub main_focusables: Vec<String>,
    pub current_focus: Option<String>,
    pub modal_stack: Vec<ModalScope>,
    pub text_input_focused: bool,
    pub shortcuts: IndexMap<(ShortcutScope, String), String>,
}

impl FocusAndShortcutManager {
    pub fn new(main_focusables: Vec<String>) -> Self {
        let first = main_focusables.first().cloned();
        Self {
            main_focusables,
            current_focus: first,
            modal_stack: Vec::new(),
            text_input_focused: false,
            shortcuts: IndexMap::new(),
        }
    }

    pub fn register_shortcut(
        &mut self,
        scope: ShortcutScope,
        chord: impl Into<String>,
        cmd: impl Into<String>,
    ) {
        self.shortcuts.insert((scope, chord.into()), cmd.into());
    }

    pub fn active_focusables(&self) -> &[String] {
        self.modal_stack
            .last()
            .map(|m| m.focusables.as_slice())
            .unwrap_or(&self.main_focusables)
    }

    /// Push a modal dialog: traps Tab traversal strictly inside `focusables` and remembers prior focus (`DESK-02`).
    pub fn open_modal(&mut self, modal_id: impl Into<String>, focusables: Vec<String>) {
        let restore_focus = self.current_focus.clone();
        let next_focus = focusables.first().cloned();
        self.modal_stack.push(ModalScope {
            modal_id: modal_id.into(),
            focusables,
            restore_focus,
        });
        self.current_focus = next_focus;
    }

    /// Close top modal and restore exact prior focus target (`DESK-02`).
    pub fn close_modal(&mut self) -> Option<String> {
        let closed = self.modal_stack.pop()?;
        self.current_focus = closed.restore_focus;
        Some(closed.modal_id)
    }

    /// Attempt to focus `id`; rejected if a modal trap is open and `id` is outside the modal!
    pub fn request_focus(&mut self, id: &str) -> bool {
        if !self.active_focusables().iter().any(|f| f == id) {
            return false;
        }
        self.current_focus = Some(id.to_string());
        true
    }

    pub fn tab_next(&mut self) -> Option<String> {
        let list = self.active_focusables();
        if list.is_empty() {
            return None;
        }
        let next_idx = match self
            .current_focus
            .as_deref()
            .and_then(|c| list.iter().position(|x| x == c))
        {
            Some(i) => (i + 1) % list.len(),
            None => 0,
        };
        let target = list[next_idx].clone();
        self.current_focus = Some(target.clone());
        Some(target)
    }

    pub fn tab_prev(&mut self) -> Option<String> {
        let list = self.active_focusables();
        if list.is_empty() {
            return None;
        }
        let next_idx = match self
            .current_focus
            .as_deref()
            .and_then(|c| list.iter().position(|x| x == c))
        {
            Some(0) | None => list.len() - 1,
            Some(i) => i - 1,
        };
        let target = list[next_idx].clone();
        self.current_focus = Some(target.clone());
        Some(target)
    }

    /// Route shortcut in deterministic scope order: `FocusScope -> Document -> App`.
    /// When `text_input_focused`, plain single-key shortcuts are suppressed so typing works (`DESK-02`).
    pub fn route_shortcut(&self, chord: &str) -> Option<String> {
        if self.text_input_focused
            && !chord.starts_with("Ctrl+")
            && !chord.starts_with("Alt+")
            && chord != "Escape"
        {
            return None;
        }
        for scope in [
            ShortcutScope::FocusScope,
            ShortcutScope::Document,
            ShortcutScope::App,
        ] {
            if let Some(cmd) = self.shortcuts.get(&(scope, chord.to_string())) {
                return Some(cmd.clone());
            }
        }
        None
    }
}

// ============================================================================
// 3. TreeView, PropertyGrid & Menu Models (DESK-01)
// ============================================================================

#[derive(Debug, Clone)]
pub struct TreeRow {
    pub id: String,
    pub label: String,
    pub depth: usize,
    pub has_children: bool,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct TreeViewModel {
    pub rows: Vec<TreeRow>,
    pub expanded: IndexSet<String>,
    pub selected: IndexSet<String>,
    pub anchor_id: Option<String>,
    pub search_filter: String,
}

impl TreeViewModel {
    pub fn visible_rows(&self) -> Vec<&TreeRow> {
        let filter = self.search_filter.to_lowercase();
        let mut out = Vec::new();
        for r in &self.rows {
            if !filter.is_empty() {
                if r.label.to_lowercase().contains(&filter) {
                    out.push(r);
                }
                continue;
            }
            // Check all ancestors are expanded
            let mut ancestor = r.parent.as_deref();
            let mut visible = true;
            while let Some(a) = ancestor {
                if !self.expanded.contains(a) {
                    visible = false;
                    break;
                }
                ancestor = self
                    .rows
                    .iter()
                    .find(|x| x.id == a)
                    .and_then(|x| x.parent.as_deref());
            }
            if visible {
                out.push(r);
            }
        }
        out
    }

    pub fn toggle_expand(&mut self, id: &str) {
        if self.expanded.contains(id) {
            self.expanded.shift_remove(id);
        } else {
            self.expanded.insert(id.to_string());
        }
    }

    /// Click selection supporting single, Ctrl-toggle, and Shift-range multi-select (`DESK-01`, §12.1).
    pub fn select(&mut self, id: &str, ctrl: bool, shift: bool) {
        if shift {
            if let Some(anchor) = self.anchor_id.clone() {
                let vis: Vec<String> = self.visible_rows().iter().map(|r| r.id.clone()).collect();
                if let (Some(i0), Some(i1)) = (
                    vis.iter().position(|x| x == &anchor),
                    vis.iter().position(|x| x == id),
                ) {
                    let (lo, hi) = (i0.min(i1), i0.max(i1));
                    if !ctrl {
                        self.selected.clear();
                    }
                    for item in &vis[lo..=hi] {
                        self.selected.insert(item.clone());
                    }
                    return;
                }
            }
        }
        if ctrl {
            if self.selected.contains(id) {
                self.selected.shift_remove(id);
            } else {
                self.selected.insert(id.to_string());
            }
        } else {
            self.selected.clear();
            self.selected.insert(id.to_string());
        }
        self.anchor_id = Some(id.to_string());
    }
}

#[derive(Debug, Clone)]
pub struct PropertyField {
    pub section: String,
    pub key: String,
    pub label: String,
    pub value: TypedValue,
}

#[derive(Debug, Clone, Default)]
pub struct PropertyGridModel {
    pub title: String,
    pub fields: Vec<PropertyField>,
    undo: Vec<(String, TypedValue)>,
}

impl PropertyGridModel {
    pub fn new(title: impl Into<String>, fields: Vec<PropertyField>) -> Self {
        Self {
            title: title.into(),
            fields,
            undo: Vec::new(),
        }
    }

    pub fn set_field(&mut self, key: &str, new_val: TypedValue) -> bool {
        if let Some(f) = self.fields.iter_mut().find(|f| f.key == key) {
            let old = std::mem::replace(&mut f.value, new_val);
            self.undo.push((key.to_string(), old));
            true
        } else {
            false
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some((key, old)) = self.undo.pop() else {
            return false;
        };
        if let Some(f) = self.fields.iter_mut().find(|f| f.key == key) {
            f.value = old;
            return true;
        }
        false
    }
}

// ============================================================================
// 4. Studio Editor & Standalone Qt-like File Explorer GPU DisplayList Builders
// ============================================================================

/// Build a crisp Studio-density Unity/Qt-style Editor shell DisplayList (`DESK-01`, `SPECIFICATION.md` §10)
/// with a simulated 3D perspective preview grid for standalone screenshots (no backing 3D swapchain).
pub fn build_studio_editor_display_list(
    dock: &DockController,
    tree: &TreeViewModel,
    inspector: &PropertyGridModel,
    w: f32,
    h: f32,
) -> DisplayList {
    build_studio_editor_inner(dock, tree, inspector, w, h, false)
}

/// Production swapchain overlay builder (`P2.9`, `ADR-0014`): leaves every `ViewportHole`
/// (`Scene`/`Game`) 100% transparent with zero opaque fill so the underlying 3D scene
/// renders unoccluded when composited with `LoadOp::Load`.
pub fn build_studio_editor_overlay_display_list(
    dock: &DockController,
    tree: &TreeViewModel,
    inspector: &PropertyGridModel,
    w: f32,
    h: f32,
) -> DisplayList {
    build_studio_editor_inner(dock, tree, inspector, w, h, true)
}

fn build_studio_editor_inner(
    dock: &DockController,
    tree: &TreeViewModel,
    inspector: &PropertyGridModel,
    w: f32,
    h: f32,
    transparent_viewport_hole: bool,
) -> DisplayList {
    let mut dl = DisplayList::new(w, h, ColorProfile::SrgbCompatibility);

    let c_bg = Color::parse("#1e2024").unwrap();
    let c_bar = Color::parse("#282a30").unwrap();
    let c_panel = Color::parse("#23252a").unwrap();
    let c_hdr = Color::parse("#2b2e34").unwrap();
    let c_field = Color::parse("#18191d").unwrap();
    let c_border = Color::parse("#393c44").unwrap();
    let c_accent = Color::parse("#4a86c8").unwrap();
    let c_text = Color::parse("#e2e4e9").unwrap();
    let c_muted = Color::parse("#8f95a1").unwrap();

    // Backdrop only for standalone preview; production overlay leaves 3D viewport holes transparent!
    if !transparent_viewport_hole {
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rect(0.0, 0.0, w, h),
            fill: Some(PaintFill::Solid(c_bg)),
            stroke: None,
            shadow: None,
            antialias: false,
        });
    }

    // 1. MenuBar (24px)
    let menubar_h = 24.0;
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, w, menubar_h),
        fill: Some(PaintFill::Solid(c_bar)),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    dl.push(DisplayCmd::DrawLine {
        x1: 0.0,
        y1: menubar_h,
        x2: w,
        y2: menubar_h,
        stroke: StrokeStyle {
            color: c_border,
            width: 1.0,
        },
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: "AXIOM".into(),
        x: 10.0,
        y: 12.0,
        size: 12.0,
        weight: 700,
        color: Color::parse("#ff5c78").unwrap(),
        align: TextAlign::Left,
        max_width: None,
        glyphs: vec![],
    });
    for (idx, m) in ["File", "Edit", "Scene", "View", "Window", "Help"]
        .iter()
        .enumerate()
    {
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: (*m).into(),
            x: 68.0 + idx as f32 * 48.0,
            y: 12.0,
            size: 12.0,
            weight: 400,
            color: c_text,
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
    }
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "monospace".into(),
        text: "REV 14 · Studio Workspace".into(),
        x: w - 12.0,
        y: 12.0,
        size: 11.0,
        weight: 400,
        color: c_muted,
        align: TextAlign::Right,
        max_width: None,
        glyphs: vec![],
    });

    // 2. Toolbar (30px)
    let toolbar_y = menubar_h;
    let toolbar_h = 30.0;
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, toolbar_y, w, toolbar_h),
        fill: Some(PaintFill::Solid(c_panel)),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    dl.push(DisplayCmd::DrawLine {
        x1: 0.0,
        y1: toolbar_y + toolbar_h,
        x2: w,
        y2: toolbar_y + toolbar_h,
        stroke: StrokeStyle {
            color: c_border,
            width: 1.0,
        },
    });
    for (idx, tool) in ["Select", "Move", "Rotate", "Scale"].iter().enumerate() {
        let bx = 10.0 + idx as f32 * 60.0;
        let active = idx == 1;
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(bx, toolbar_y + 4.0, 54.0, 22.0, 2.0),
            fill: Some(PaintFill::Solid(if active { c_accent } else { c_bar })),
            stroke: Some(StrokeStyle {
                color: c_border,
                width: 1.0,
            }),
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: (*tool).into(),
            x: bx + 27.0,
            y: toolbar_y + 15.0,
            size: 11.5,
            weight: 500,
            color: if active { Color::WHITE } else { c_text },
            align: TextAlign::Center,
            max_width: None,
            glyphs: vec![],
        });
    }
    // Centered Play button
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rounded_rect(w * 0.5 - 36.0, toolbar_y + 4.0, 72.0, 22.0, 2.0),
        fill: Some(PaintFill::Solid(Color::parse("#2f6b47").unwrap())),
        stroke: Some(StrokeStyle {
            color: Color::parse("#48a16b").unwrap(),
            width: 1.0,
        }),
        shadow: None,
        antialias: true,
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: "Play".into(),
        x: w * 0.5,
        y: toolbar_y + 15.0,
        size: 12.0,
        weight: 600,
        color: Color::WHITE,
        align: TextAlign::Center,
        max_width: None,
        glyphs: vec![],
    });

    // 3. Dock Area
    let status_h = 22.0;
    let dock_bounds = Rect::new(
        0.0,
        toolbar_y + toolbar_h + 1.0,
        w,
        h - toolbar_y - toolbar_h - status_h - 2.0,
    );
    let pane_rects = dock.compute_pane_rects(dock_bounds);

    // Draw each docked TabGroup container
    let mut drawn_groups = Vec::new();
    if let Some(ref main) = dock.workspace.main {
        collect_tab_groups(main, dock_bounds, &mut drawn_groups);
    }
    for (rect, selected, panes) in drawn_groups {
        let active_pane = &panes[selected.min(panes.len() - 1)];
        let is_scene_hole = dock.transparent_panes.contains(active_pane);
        // Tab strip (24px)
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rect(rect.x, rect.y, rect.w, 24.0),
            fill: Some(PaintFill::Solid(c_hdr)),
            stroke: None,
            shadow: None,
            antialias: false,
        });
        let mut tx = rect.x + 2.0;
        for (i, pname) in panes.iter().enumerate() {
            let tw = (pname.len() as f32 * 7.5 + 22.0).max(68.0);
            let is_sel = i == selected;
            dl.push(DisplayCmd::DrawGeometry {
                shape: Shape::rect(tx, rect.y + 2.0, tw, 22.0),
                fill: Some(PaintFill::Solid(if is_sel { c_panel } else { c_hdr })),
                stroke: Some(StrokeStyle {
                    color: c_border,
                    width: 1.0,
                }),
                shadow: None,
                antialias: false,
            });
            if is_sel {
                dl.push(DisplayCmd::DrawGeometry {
                    shape: Shape::rect(tx, rect.y + 2.0, tw, 2.0),
                    fill: Some(PaintFill::Solid(c_accent)),
                    stroke: None,
                    shadow: None,
                    antialias: false,
                });
            }
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: "sans-serif".into(),
                text: pname.clone(),
                x: tx + tw * 0.5,
                y: rect.y + 13.0,
                size: 11.5,
                weight: if is_sel { 600 } else { 400 },
                color: if is_sel { c_text } else { c_muted },
                align: TextAlign::Center,
                max_width: None,
                glyphs: vec![],
            });
            tx += tw + 2.0;
        }

        let body = Rect::new(rect.x, rect.y + 24.0, rect.w, (rect.h - 24.0).max(1.0));
        if is_scene_hole {
            dl.push(DisplayCmd::ViewportHole {
                id: active_pane.clone(),
                rect: body,
            });
            if transparent_viewport_hole {
                // Production overlay: border stroke ONLY, interior remains 100% transparent!
                dl.push(DisplayCmd::DrawGeometry {
                    shape: Shape::rect(body.x, body.y, body.w, body.h),
                    fill: None,
                    stroke: Some(StrokeStyle {
                        color: c_border,
                        width: 1.0,
                    }),
                    shadow: None,
                    antialias: false,
                });
            } else {
                // Standalone preview: simulated dark 3D perspective grid
                dl.push(DisplayCmd::DrawGeometry {
                    shape: Shape::rect(body.x, body.y, body.w, body.h),
                    fill: Some(PaintFill::Solid(Color::parse("#171c24").unwrap())),
                    stroke: Some(StrokeStyle {
                        color: c_border,
                        width: 1.0,
                    }),
                    shadow: None,
                    antialias: false,
                });
                // Subtle perspective grid lines
                let grid_c = Color::parse("#283242").unwrap();
                for i in 1..10 {
                    let gx = body.x + body.w * (i as f32 / 10.0);
                    dl.push(DisplayCmd::DrawLine {
                        x1: gx,
                        y1: body.y,
                        x2: gx,
                        y2: body.bottom(),
                        stroke: StrokeStyle {
                            color: grid_c,
                            width: 1.0,
                        },
                    });
                }
                for j in 1..6 {
                    let gy = body.y + body.h * (j as f32 / 6.0);
                    dl.push(DisplayCmd::DrawLine {
                        x1: body.x,
                        y1: gy,
                        x2: body.right(),
                        y2: gy,
                        stroke: StrokeStyle {
                            color: grid_c,
                            width: 1.0,
                        },
                    });
                }
                // 3D Axis gizmo preview in center
                let cx = body.x + body.w * 0.5;
                let cy = body.y + body.h * 0.52;
                dl.push(DisplayCmd::DrawLine {
                    x1: cx,
                    y1: cy,
                    x2: cx + 56.0,
                    y2: cy + 10.0,
                    stroke: StrokeStyle {
                        color: Color::parse("#e05252").unwrap(),
                        width: 2.0,
                    },
                });
                dl.push(DisplayCmd::DrawLine {
                    x1: cx,
                    y1: cy,
                    x2: cx,
                    y2: cy - 58.0,
                    stroke: StrokeStyle {
                        color: Color::parse("#59b86c").unwrap(),
                        width: 2.0,
                    },
                });
                dl.push(DisplayCmd::DrawLine {
                    x1: cx,
                    y1: cy,
                    x2: cx - 44.0,
                    y2: cy + 24.0,
                    stroke: StrokeStyle {
                        color: Color::parse("#4d8ee0").unwrap(),
                        width: 2.0,
                    },
                });
                dl.push(DisplayCmd::DrawGlyphRun {
                    font_family: "monospace".into(),
                    text: "Scene Viewport · Perspective · 3D Hole Ready".into(),
                    x: body.x + 10.0,
                    y: body.y + 14.0,
                    size: 11.0,
                    weight: 400,
                    color: c_muted,
                    align: TextAlign::Left,
                    max_width: None,
                    glyphs: vec![],
                });
            }
        } else {
            dl.push(DisplayCmd::DrawGeometry {
                shape: Shape::rect(body.x, body.y, body.w, body.h),
                fill: Some(PaintFill::Solid(c_panel)),
                stroke: Some(StrokeStyle {
                    color: c_border,
                    width: 1.0,
                }),
                shadow: None,
                antialias: false,
            });
            match active_pane.as_str() {
                "Hierarchy" => {
                    // Search box
                    dl.push(DisplayCmd::DrawGeometry {
                        shape: Shape::rounded_rect(
                            body.x + 6.0,
                            body.y + 6.0,
                            body.w - 12.0,
                            22.0,
                            2.0,
                        ),
                        fill: Some(PaintFill::Solid(c_field)),
                        stroke: Some(StrokeStyle {
                            color: c_border,
                            width: 1.0,
                        }),
                        shadow: None,
                        antialias: true,
                    });
                    dl.push(DisplayCmd::DrawGlyphRun {
                        font_family: "sans-serif".into(),
                        text: "Search entities...".into(),
                        x: body.x + 12.0,
                        y: body.y + 17.0,
                        size: 11.5,
                        weight: 400,
                        color: c_muted,
                        align: TextAlign::Left,
                        max_width: None,
                        glyphs: vec![],
                    });
                    for (idx, row) in tree.visible_rows().iter().enumerate() {
                        let ry = body.y + 34.0 + idx as f32 * 22.0;
                        if ry + 22.0 > body.bottom() {
                            break;
                        }
                        let sel = tree.selected.contains(&row.id);
                        if sel {
                            dl.push(DisplayCmd::DrawGeometry {
                                shape: Shape::rect(body.x + 2.0, ry, body.w - 4.0, 21.0),
                                fill: Some(PaintFill::Solid(Color::parse("#2b4c73").unwrap())),
                                stroke: None,
                                shadow: None,
                                antialias: false,
                            });
                        }
                        let prefix = if row.has_children {
                            if tree.expanded.contains(&row.id) {
                                "v "
                            } else {
                                "> "
                            }
                        } else {
                            "  "
                        };
                        dl.push(DisplayCmd::DrawGlyphRun {
                            font_family: "sans-serif".into(),
                            text: format!("{prefix}{}", row.label),
                            x: body.x + 10.0 + row.depth as f32 * 14.0,
                            y: ry + 11.0,
                            size: 12.0,
                            weight: 400,
                            color: if sel { Color::WHITE } else { c_text },
                            align: TextAlign::Left,
                            max_width: None,
                            glyphs: vec![],
                        });
                    }
                }
                "Inspector" => {
                    dl.push(DisplayCmd::DrawGlyphRun {
                        font_family: "sans-serif".into(),
                        text: inspector.title.clone(),
                        x: body.x + 10.0,
                        y: body.y + 16.0,
                        size: 13.0,
                        weight: 600,
                        color: c_text,
                        align: TextAlign::Left,
                        max_width: None,
                        glyphs: vec![],
                    });
                    let mut ry = body.y + 34.0;
                    let mut last_sec = String::new();
                    for f in &inspector.fields {
                        if f.section != last_sec {
                            dl.push(DisplayCmd::DrawGeometry {
                                shape: Shape::rect(body.x + 1.0, ry, body.w - 2.0, 20.0),
                                fill: Some(PaintFill::Solid(c_hdr)),
                                stroke: None,
                                shadow: None,
                                antialias: false,
                            });
                            dl.push(DisplayCmd::DrawGlyphRun {
                                font_family: "sans-serif".into(),
                                text: f.section.clone(),
                                x: body.x + 10.0,
                                y: ry + 10.0,
                                size: 11.5,
                                weight: 600,
                                color: c_text,
                                align: TextAlign::Left,
                                max_width: None,
                                glyphs: vec![],
                            });
                            last_sec = f.section.clone();
                            ry += 24.0;
                        }
                        if ry + 24.0 > body.bottom() {
                            break;
                        }
                        dl.push(DisplayCmd::DrawGlyphRun {
                            font_family: "sans-serif".into(),
                            text: f.label.clone(),
                            x: body.x + 10.0,
                            y: ry + 11.0,
                            size: 12.0,
                            weight: 400,
                            color: c_muted,
                            align: TextAlign::Left,
                            max_width: None,
                            glyphs: vec![],
                        });
                        let fx = body.x + 96.0;
                        let fw = (body.w - 106.0).max(40.0);
                        dl.push(DisplayCmd::DrawGeometry {
                            shape: Shape::rounded_rect(fx, ry + 1.0, fw, 20.0, 2.0),
                            fill: Some(PaintFill::Solid(c_field)),
                            stroke: Some(StrokeStyle {
                                color: c_border,
                                width: 1.0,
                            }),
                            shadow: None,
                            antialias: true,
                        });
                        let val_txt = match &f.value {
                            TypedValue::Float(v) => format!("{v:.2}"),
                            TypedValue::Int(i) => i.to_string(),
                            TypedValue::Bool(b) => if *b { "Enabled" } else { "Disabled" }.into(),
                            TypedValue::String(s) => s.clone(),
                            TypedValue::Vec3(v) => format!("{:.1}, {:.1}, {:.1}", v.x, v.y, v.z),
                            other => format!("{other:?}"),
                        };
                        dl.push(DisplayCmd::DrawGlyphRun {
                            font_family: "monospace".into(),
                            text: val_txt,
                            x: fx + 6.0,
                            y: ry + 11.0,
                            size: 11.5,
                            weight: 400,
                            color: c_text,
                            align: TextAlign::Left,
                            max_width: None,
                            glyphs: vec![],
                        });
                        ry += 25.0;
                    }
                }
                "Console" => {
                    for (idx, msg) in [
                        "[info] Axiom UI wgpu 24 renderer active · 0 egui core deps",
                        "[info] Dock workspace spec v1 validated (7 panes, 0 cycles)",
                        "[ok]   Parity check: ops -> ACL -> Editor world equality passed",
                    ]
                    .iter()
                    .enumerate()
                    {
                        dl.push(DisplayCmd::DrawGlyphRun {
                            font_family: "monospace".into(),
                            text: (*msg).into(),
                            x: body.x + 10.0,
                            y: body.y + 14.0 + idx as f32 * 18.0,
                            size: 11.5,
                            weight: 400,
                            color: if idx == 2 {
                                Color::parse("#63c782").unwrap()
                            } else {
                                c_text
                            },
                            align: TextAlign::Left,
                            max_width: None,
                            glyphs: vec![],
                        });
                    }
                }
                _ => {}
            }
        }
    }

    // 4. StatusBar (22px)
    let sy = h - status_h;
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, sy, w, status_h),
        fill: Some(PaintFill::Solid(c_bar)),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    dl.push(DisplayCmd::DrawLine {
        x1: 0.0,
        y1: sy,
        x2: w,
        y2: sy,
        stroke: StrokeStyle {
            color: c_border,
            width: 1.0,
        },
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: format!(
            "Ready · {} docked panes · Axiom UI Native",
            pane_rects.len()
        ),
        x: 10.0,
        y: sy + 11.0,
        size: 11.0,
        weight: 400,
        color: Color::parse("#63c782").unwrap(),
        align: TextAlign::Left,
        max_width: None,
        glyphs: vec![],
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "monospace".into(),
        text: "60 FPS · DPI 200%".into(),
        x: w - 10.0,
        y: sy + 11.0,
        size: 11.0,
        weight: 400,
        color: c_muted,
        align: TextAlign::Right,
        max_width: None,
        glyphs: vec![],
    });
    dl
}

/// Build a Standalone Qt-like File Explorer DisplayList (100k virtualized rows + modal CJK IME dialog, `DESK-01`/`02`).
pub fn build_file_explorer_display_list(
    vlist: &VirtualListController,
    rename_input: &TextInputModel,
    show_modal: bool,
    w: f32,
    h: f32,
) -> DisplayList {
    let mut dl = DisplayList::new(w, h, ColorProfile::SrgbCompatibility);
    let c_bg = Color::parse("#f3f4f6").unwrap();
    let c_surface = Color::WHITE;
    let c_hdr = Color::parse("#e9ecf0").unwrap();
    let c_border = Color::parse("#cfd5de").unwrap();
    let c_sel = Color::parse("#d7e8ff").unwrap();
    let c_accent = Color::parse("#2864b8").unwrap();
    let c_text = Color::parse("#1e232a").unwrap();
    let c_muted = Color::parse("#636c79").unwrap();

    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, w, h),
        fill: Some(PaintFill::Solid(c_bg)),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    // Toolbar
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, w, 32.0),
        fill: Some(PaintFill::Solid(c_hdr)),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: "Axiom Explorer  |  D:\\Workspace\\Assets  (100,000 items virtualized)".into(),
        x: 12.0,
        y: 16.0,
        size: 12.5,
        weight: 600,
        color: c_text,
        align: TextAlign::Left,
        max_width: None,
        glyphs: vec![],
    });

    // Left sidebar tree (190px)
    let side_w = 190.0;
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 32.0, side_w, h - 54.0),
        fill: Some(PaintFill::Solid(c_surface)),
        stroke: Some(StrokeStyle {
            color: c_border,
            width: 1.0,
        }),
        shadow: None,
        antialias: false,
    });
    for (idx, folder) in [
        "v Workspace",
        "  > crates",
        "  v assets (100k)",
        "    textures",
        "    shaders",
        "  > docs",
    ]
    .iter()
    .enumerate()
    {
        let ry = 42.0 + idx as f32 * 22.0;
        if idx == 2 {
            dl.push(DisplayCmd::DrawGeometry {
                shape: Shape::rect(2.0, ry - 8.0, side_w - 4.0, 20.0),
                fill: Some(PaintFill::Solid(c_sel)),
                stroke: None,
                shadow: None,
                antialias: false,
            });
        }
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: (*folder).into(),
            x: 10.0,
            y: ry + 2.0,
            size: 12.0,
            weight: 400,
            color: c_text,
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
    }

    // Main virtualized table header + rows (clipped strictly to table viewport)
    let tx = side_w + 1.0;
    let tw = w - tx;
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(tx, 32.0, tw, 24.0),
        fill: Some(PaintFill::Solid(c_hdr)),
        stroke: Some(StrokeStyle {
            color: c_border,
            width: 1.0,
        }),
        shadow: None,
        antialias: false,
    });
    for (col_x, label) in [
        (tx + 10.0, "Name"),
        (tx + 280.0, "Type"),
        (tx + 410.0, "Size"),
    ] {
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: label.into(),
            x: col_x,
            y: 44.0,
            size: 12.0,
            weight: 600,
            color: c_muted,
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
    }

    let table_body = Rect::new(tx, 56.0, tw, h - 78.0);
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(table_body.x, table_body.y, table_body.w, table_body.h),
        fill: Some(PaintFill::Solid(c_surface)),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    let mut row_cmds = Vec::new();
    let vis = vlist.visible_indices();
    for idx in &vis {
        let key = &vlist.keys[*idx];
        let y = table_body.y + vlist.row_top(*idx) - vlist.scroll_y;
        let rh = vlist.row_height_of(*idx);
        if y + rh < table_body.y || y > table_body.bottom() {
            continue;
        }
        let is_sel = vlist.selected_keys.contains(key);
        if is_sel || idx % 2 == 1 {
            row_cmds.push(DisplayCmd::DrawGeometry {
                shape: Shape::rect(table_body.x, y, table_body.w, rh),
                fill: Some(PaintFill::Solid(if is_sel {
                    c_sel
                } else {
                    Color::parse("#f8f9fb").unwrap()
                })),
                stroke: None,
                shadow: None,
                antialias: false,
            });
        }
        row_cmds.push(DisplayCmd::DrawGlyphRun {
            font_family: "monospace".into(),
            text: key.clone(),
            x: table_body.x + 10.0,
            y: y + rh * 0.5,
            size: 12.0,
            weight: 400,
            color: c_text,
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        row_cmds.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: "Asset".into(),
            x: table_body.x + 280.0,
            y: y + rh * 0.5,
            size: 11.5,
            weight: 400,
            color: c_muted,
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        row_cmds.push(DisplayCmd::DrawGlyphRun {
            font_family: "monospace".into(),
            text: format!("{} KB", 12 + (*idx % 900)),
            x: table_body.x + 410.0,
            y: y + rh * 0.5,
            size: 11.5,
            weight: 400,
            color: c_muted,
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
    }
    dl.push(DisplayCmd::Clip {
        shape: Shape::rect(table_body.x, table_body.y, table_body.w, table_body.h),
        rule: Default::default(),
        children: row_cmds,
    });

    // Status bar
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, h - 22.0, w, 22.0),
        fill: Some(PaintFill::Solid(c_hdr)),
        stroke: Some(StrokeStyle {
            color: c_border,
            width: 1.0,
        }),
        shadow: None,
        antialias: false,
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: format!(
            "{} total rows · {} mounted instances · Standalone Desktop (0 game runtime)",
            vlist.keys.len(),
            vis.len()
        ),
        x: 10.0,
        y: h - 11.0,
        size: 11.5,
        weight: 400,
        color: c_muted,
        align: TextAlign::Left,
        max_width: None,
        glyphs: vec![],
    });

    // Optional Modal Dialog with CJK IME Preedit & Shadow
    if show_modal {
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rect(0.0, 0.0, w, h),
            fill: Some(PaintFill::Solid(Color::rgba(15, 20, 30, 110))),
            stroke: None,
            shadow: None,
            antialias: false,
        });
        let mw = 360.0;
        let mh = 136.0;
        let mx = (w - mw) * 0.5;
        let my = (h - mh) * 0.5;
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(mx, my, mw, mh, 4.0),
            fill: Some(PaintFill::Solid(c_surface)),
            stroke: Some(StrokeStyle {
                color: c_border,
                width: 1.0,
            }),
            shadow: Some(DropShadow {
                blur: 14.0,
                color: Color::rgba(0, 0, 0, 90),
                offset_x: 0.0,
                offset_y: 4.0,
            }),
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: "Rename Asset (Modal Focus Trap + IME)".into(),
            x: mx + 14.0,
            y: my + 22.0,
            size: 13.0,
            weight: 600,
            color: c_text,
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(mx + 14.0, my + 44.0, mw - 28.0, 28.0, 2.0),
            fill: Some(PaintFill::Solid(Color::WHITE)),
            stroke: Some(StrokeStyle {
                color: c_accent,
                width: 1.5,
            }),
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: rename_input.display_text(),
            x: mx + 22.0,
            y: my + 58.0,
            size: 13.0,
            weight: 400,
            color: c_text,
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(mx + mw - 88.0, my + mh - 36.0, 74.0, 24.0, 2.0),
            fill: Some(PaintFill::Solid(c_accent)),
            stroke: None,
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: "Confirm".into(),
            x: mx + mw - 51.0,
            y: my + mh - 24.0,
            size: 12.0,
            weight: 600,
            color: Color::WHITE,
            align: TextAlign::Center,
            max_width: None,
            glyphs: vec![],
        });
    }
    dl
}

fn collect_tab_groups(node: &DockNode, bounds: Rect, out: &mut Vec<(Rect, usize, Vec<String>)>) {
    match node {
        DockNode::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let sep = 1.0;
            let (r1, r2) = match axis {
                crate::dock::SplitAxis::Horizontal => {
                    let w1 = ((bounds.w - sep) * ratio).round().max(1.0);
                    let w2 = (bounds.w - sep - w1).max(1.0);
                    (
                        Rect::new(bounds.x, bounds.y, w1, bounds.h),
                        Rect::new(bounds.x + w1 + sep, bounds.y, w2, bounds.h),
                    )
                }
                crate::dock::SplitAxis::Vertical => {
                    let h1 = ((bounds.h - sep) * ratio).round().max(1.0);
                    let h2 = (bounds.h - sep - h1).max(1.0);
                    (
                        Rect::new(bounds.x, bounds.y, bounds.w, h1),
                        Rect::new(bounds.x, bounds.y + h1 + sep, bounds.w, h2),
                    )
                }
            };
            collect_tab_groups(first, r1, out);
            collect_tab_groups(second, r2, out);
        }
        DockNode::TabGroup { selected, panes } => {
            out.push((bounds, *selected, panes.clone()));
        }
    }
}
