//! Lowers Axiom Game Engine `ui.document` v1 & v2 into:
//! 1. Canonical Axiom UI `AuthorDocument` (with stable IDs for AI inspection/patching),
//! 2. Deterministic native `DisplayList` (9-slice frames, panels, pages, effects/fade, widgets),
//! 3. Headless `LayoutObservation` matching Axiom's `observe.ui_layout` contract (window-px rects,
//!    ordered hit targets, slider tracks, modal focus order, and up to 32 `ui_overlap`/`ui_offscreen`
//!    diagnostics).
//!
//! Covers M10a gaps A1–A10 (`G-2`, `G-7`, `G-21`..`G-41`) and N1 (`screen_fade`).

use crate::uidoc::{
    AdapterError, ButtonLook, Condition, DocLength, FadeDirection, FrameCenter, Operand,
    PanelLayout, Region, RuntimeCommand, Scalar, TextBinding, TextStyle, UiDocument, UiPanel,
    Widget,
};
use axiom_ui_core::{
    ActionRef, Affine2D, AuthorDocument, BlendMode, Color, ColorProfile, DisplayCmd, DisplayList,
    HeuristicTextMeasurer, Insets, IrNode, Length, NineSlice, NineSliceCenter, PaintFill,
    PropValue, Rect, ResourceHandle, Shape, StrokeStyle, TextAlign, TextMeasurer, TypedValue,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_LAYOUT_DIAGNOSTICS: usize = 32;

/// Focus ring color matching Axiom's `bound_ui::FOCUS` (`#FFD666`).
const FOCUS_COLOR: Color = Color::rgba(255, 214, 102, 255);

/// Live runtime gameplay/session snapshot bound into a `UiDocument` for a single step/frame.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct UiRuntimeSnapshot {
    pub locale: String,
    pub variables: BTreeMap<String, Scalar>,
    pub speaker: String,
    pub line: String,
    pub ending: Option<String>,
    pub prompt: Option<String>,
    /// Current narrative choices `(choice_id, text_or_key)`.
    pub choices: Vec<(String, String)>,
    /// Open `UiPage` stack (checkpoint-compatible gameplay state).
    pub open_pages: Vec<String>,
    pub active_node: String,
    pub slider_values: BTreeMap<String, f64>,
    pub settings: BTreeMap<String, Value>,
    /// Optional animation reads `(entity_id, field_name) -> Scalar`.
    pub animation_reads: BTreeMap<(String, String), Scalar>,
}

impl UiRuntimeSnapshot {
    pub fn for_document(doc: &UiDocument) -> Self {
        Self {
            locale: doc.locale.clone(),
            ..Self::default()
        }
    }
}

/// Per-widget visual override driven by `ui.effects` without disturbing neighbor layout or gameplay
/// condition variables (`A5`, `G-21`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidgetVisualOverride {
    /// Opacity multiplier `[0.0, 1.0]`.
    pub alpha: f32,
    /// Post-layout visual translation in reference pixels.
    pub offset: [f32; 2],
    /// Post-layout visual scale pivoted about the widget's laid-out center.
    pub scale: f32,
    /// Rolled display number for `TextBinding::Variable` and `Progress` (never mutates conditions).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_override: Option<f64>,
    /// Keep widget drawn (and its parent panel alive) during an exit animation, while disabling
    /// pointer interaction and keyboard focus.
    #[serde(default)]
    pub forced_visible: bool,
}

impl Default for WidgetVisualOverride {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            offset: [0.0, 0.0],
            scale: 1.0,
            number_override: None,
            forced_visible: false,
        }
    }
}

impl WidgetVisualOverride {
    pub fn is_identity(&self) -> bool {
        (self.alpha - 1.0).abs() < 1e-4
            && self.offset[0].abs() < 1e-4
            && self.offset[1].abs() < 1e-4
            && (self.scale - 1.0).abs() < 1e-4
            && self.number_override.is_none()
            && !self.forced_visible
    }
}

/// Explicit full-screen fade override matching `bound_ui::draw_screen_fade` (`N1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScreenFadeOverride {
    pub color: [u8; 4],
    pub amount: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_class: Option<String>,
}

/// Map of animation reads keyed by `(entity_id, field_name, param)` (`A10`, `G-27`).
pub type AnimationParamReads = BTreeMap<(String, String, Option<String>), Scalar>;

/// Optional per-frame lowering configuration for `lower_to_display_list_ex` /
/// `CompiledUiDocument::lower` (`A1`–`A10`, `N1`).
///
/// Kept separate from `UiRuntimeSnapshot` so existing callers constructing `UiRuntimeSnapshot`
/// literals remain 100% source-compatible while opting into full parity features.
pub struct LoweringOptions<'a> {
    /// Text measurer shared with the renderer (e.g. `&FontSystem`) for exact wrapped text sizing (`A2`, `G-41`).
    pub measurer: Option<&'a dyn TextMeasurer>,
    /// Safe area inset in physical window pixels (e.g. top dev bar). `theme.reference` scale is
    /// still computed from the full window (`A6`, `G-38`).
    pub safe_inset: Insets,
    /// Whether document controls are currently interactive (`false` when paused or console open — `A3`, `G-29`).
    /// `session_controls` remain enabled even when `interactive == false`.
    pub interactive: bool,
    /// Currently hovered target ID (widget ID, `"choice:<widget_id>:<idx>"`, or session control ID — `A3`, `G-7`).
    pub hovered: Option<String>,
    /// Currently pressed target ID (`A3`, `G-7`).
    pub pressed: Option<String>,
    /// Currently keyboard-focused target ID (`A3`, `G-36`).
    pub focused: Option<String>,
    /// Currently selected target IDs (e.g. active locale button `"axiom.session.locale.<loc>"` — `A3`, `G-33`).
    pub selected: BTreeSet<String>,
    /// Per-widget effect overrides (fade/slide/scale/pulse/shake/number-roll/exit — `A5`, `G-21`).
    pub widget_effects: BTreeMap<String, WidgetVisualOverride>,
    /// Elapsed wall/UI clock in seconds for `ProgressFlash` cosine pulse (`A5`, `G-24`).
    pub time_s: f64,
    /// Animation reads keyed by `(entity_id, field_name, param)` (`A10`, `G-27`).
    pub animation_read_params: AnimationParamReads,
    /// If true, `speaker`, `line`, `choices`, `prompt`, and `ending` are treated as already
    /// localized and will NOT be looked up in `doc.catalogs` again (`A10`, `G-30`).
    pub pre_localized_text: bool,
    /// If true, localization only checks `snapshot.locale` and falls back directly to the raw key
    /// (matching `Gameplay::text`, instead of trying `doc.locale` / `"en"` — `A10`, `G-30`).
    pub strict_locale_fallback: bool,
    /// Render `doc.session_controls` (Save / Load / Locale bar) automatically (`A7`, `G-23`).
    pub draw_session_controls: bool,
    /// Optional host status/banner text rendered alongside the `session_controls` bar
    /// (e.g. `"PAUSED / 按 RUN 繼續"` or developer mode badge — `G-60`).
    pub session_status_text: Option<String>,
    /// Render default centered-bottom interaction prompt pill when no `{kind: prompt}` widget is bound (`A7`, `G-23`).
    pub draw_default_prompt: bool,
    /// Optional gameplay fault text shown in red (`A7`).
    pub fault: Option<String>,
    /// Optional last host status/output line shown in muted gray inside the bottom panel (`A7`).
    pub last_output: Option<String>,
    /// Explicit screen fade override from `Gameplay::screen_fade()` (`N1`).
    pub screen_fade: Option<ScreenFadeOverride>,
    /// Optional elapsed fade ticks used when `ScreenFade.ticks > 0` and `fade.variable` is a boolean
    /// trigger (`A10`, `G-53`).
    pub fade_elapsed_ticks: Option<f32>,
    /// Current vertical scroll offset (physical window px) for the unplaced bottom document panel
    /// when its content exceeds 87% of viewport height (`A11`, `G-50`).
    pub bottom_scroll_y: f32,
    /// Suppress empty panels (root, nested, and page panels) recursively (`A6`, `G-34`).
    pub hide_empty_panels: bool,
}

impl Default for LoweringOptions<'_> {
    fn default() -> Self {
        Self {
            measurer: None,
            safe_inset: Insets::default(),
            interactive: true,
            hovered: None,
            pressed: None,
            focused: None,
            selected: BTreeSet::new(),
            widget_effects: BTreeMap::new(),
            time_s: 0.0,
            animation_read_params: BTreeMap::new(),
            pre_localized_text: false,
            strict_locale_fallback: false,
            draw_session_controls: true,
            session_status_text: None,
            draw_default_prompt: true,
            fault: None,
            last_output: None,
            screen_fade: None,
            fade_elapsed_ticks: None,
            bottom_scroll_y: 0.0,
            hide_empty_panels: true,
        }
    }
}

/// Optional uploaded image texture info `(ResourceHandle, src_width, src_height)` keyed by
/// `ui.document.images` ID. When present, `DrawImage` + `NineSlice` emits genuine textured draws.
#[derive(Clone, Copy, Debug)]
pub struct UploadedTextureInfo {
    pub handle: ResourceHandle,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ObservedRegion {
    pub region: String,
    pub rect: [f32; 4],
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ObservedPanel {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub rect: [f32; 4],
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ObservedWidget {
    pub id: String,
    pub panel: Option<String>,
    pub rect: [f32; 4],
    /// Actual laid-out content bounds (useful when `rect` fills a grid cell or column — `A2`, `G-39`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_rect: Option<[f32; 4]>,
}

/// Classification of a hit-testable area emitted during lowering (`A4`, `G-2`, `G-28`, `G-35`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HitTargetKind {
    Button {
        command: RuntimeCommand,
    },
    Choice {
        index: usize,
        choice_id: String,
        node_id: String,
    },
    Slider {
        track_rect: [f32; 4],
        min: f64,
        max: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f64>,
        #[serde(default)]
        integer: bool,
    },
    SessionControl {
        action: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<RuntimeCommand>,
    },
    Panel,
    ModalScrim,
}

/// Draw-ordered hit target emitted by lowering so hosts never duplicate choice/slider math (`A4`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HitTarget {
    /// Target identifier (widget ID, `"choice:<widget_id>:<idx>"`, or `"axiom.session.*"`).
    pub id: String,
    /// Owning widget or panel ID.
    pub widget_id: String,
    /// Bounding rectangle in physical window pixels.
    pub rect: [f32; 4],
    /// True for clickable/draggable controls; false for opaque panels/scrims that only block 3D clicks.
    pub interactive: bool,
    /// True when currently enabled (not paused/blocked/exit-effect).
    pub enabled: bool,
    pub kind: HitTargetKind,
}

/// Exact Axiom Engine `observe.ui_layout` diagnostic wire variants (`bound_ui.rs:1727,1743`, `P1.14`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum UiLayoutDiagnostic {
    UiOffscreen { id: String, rect: [f32; 4] },
    UiOverlap { ids: [String; 2] },
}

impl UiLayoutDiagnostic {
    pub fn code(&self) -> &'static str {
        match self {
            UiLayoutDiagnostic::UiOffscreen { .. } => "ui_offscreen",
            UiLayoutDiagnostic::UiOverlap { .. } => "ui_overlap",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ObservedScrollRegion {
    pub viewport_rect: [f32; 4],
    pub content_height: f32,
    pub scroll_y: f32,
    pub max_scroll_y: f32,
    /// Content-space `[top_y, bottom_y]` offsets (relative to scroll content origin) for every
    /// focusable item inside this scroll region, enabling `scroll_bottom_to_focus` (`G-60`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub focus_spans: BTreeMap<String, [f32; 2]>,
}

/// Exact wire-format match for Axiom Engine's `observe.ui_layout` projection
/// (`D:\rust_learn\crates\axiom-runtime\src\bound_ui.rs:1670-1776`, `P1.14`), plus draw-ordered
/// `hit_targets`, modal `focus_order` (`A4`, `A9`), and bottom scroll metadata (`A11`, `G-50`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LayoutObservation {
    pub screen: [f32; 2],
    pub scale: f32,
    pub regions: Vec<ObservedRegion>,
    pub panels: Vec<ObservedPanel>,
    pub widgets: Vec<ObservedWidget>,
    pub diagnostics: Vec<UiLayoutDiagnostic>,
    /// Draw-ordered hit targets (later entries are on top — `A4`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hit_targets: Vec<HitTarget>,
    /// Ordered focusable target IDs for the active top modal page (`A9`, `G-26`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub focus_order: Vec<String>,
    /// Scroll metadata for the bottom document panel when content exceeds 87% viewport height (`A11`, `G-50`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_scroll: Option<ObservedScrollRegion>,
    /// Command lookup for focusable targets even when scrolled outside the visible viewport (`G-60`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub focus_commands: BTreeMap<String, RuntimeCommand>,
}

impl LayoutObservation {
    pub fn has_panel(&self, id: &str) -> bool {
        self.panels.iter().any(|p| p.id == id)
    }

    pub fn panel_rect(&self, id: &str) -> Option<[f32; 4]> {
        self.panels.iter().find(|p| p.id == id).map(|p| p.rect)
    }

    pub fn widget_rect(&self, id: &str) -> Option<[f32; 4]> {
        self.widgets.iter().find(|w| w.id == id).map(|w| w.rect)
    }

    pub fn region_rect(&self, name: &str) -> Option<[f32; 4]> {
        self.regions
            .iter()
            .find(|r| r.region == name)
            .map(|r| r.rect)
    }

    /// Topmost hit target at physical window coordinates `(x, y)` (includes blocking panels & scrims — `A4`).
    pub fn hit_test(&self, x: f32, y: f32) -> Option<&HitTarget> {
        self.hit_targets
            .iter()
            .rev()
            .find(|t| rect_contains(t.rect, x, y))
    }

    /// Topmost interactive widget hit target at `(x, y)` (`A4`, `G-2`, `G-28`).
    /// Respects modal scrims so widgets behind an open modal are never returned.
    pub fn hit_test_interactive(&self, x: f32, y: f32) -> Option<&HitTarget> {
        for t in self.hit_targets.iter().rev() {
            if !rect_contains(t.rect, x, y) {
                continue;
            }
            if matches!(t.kind, HitTargetKind::ModalScrim) {
                return None;
            }
            if t.interactive {
                return Some(t);
            }
        }
        None
    }

    /// Compute the snapped slider value at physical X coordinate `x` using the exact rendered track
    /// bounds, `step`, and `integer` rules (`A4`, `G-35`, matching `BoundSlider::snap`).
    pub fn slider_value_at(&self, widget_id: &str, x: f32) -> Option<f64> {
        let target =
            self.hit_targets.iter().rev().find(|t| {
                t.widget_id == widget_id && matches!(t.kind, HitTargetKind::Slider { .. })
            })?;
        if let HitTargetKind::Slider {
            track_rect,
            min,
            max,
            step,
            integer,
        } = target.kind
        {
            let w = track_rect[2].max(1e-4);
            let frac = ((x - track_rect[0]) / w).clamp(0.0, 1.0) as f64;
            let raw = min + (max - min) * frac;
            return Some(snap_slider_value(raw, min, max, step, integer));
        }
        None
    }

    /// Navigate keyboard focus by `delta` (`+1` Down/Right/Tab, `-1` Up/Left — `A9`, `G-26`).
    /// Covers modal pages when a modal is open, AND non-modal HUD buttons/choices/sliders otherwise.
    pub fn focus_next(&self, current: Option<&str>, delta: i32) -> Option<String> {
        let n = self.focus_order.len() as i32;
        if n == 0 {
            return None;
        }
        let next_idx = match current.and_then(|c| self.focus_order.iter().position(|id| id == c)) {
            None => {
                if delta < 0 {
                    (n - 1) as usize
                } else {
                    0
                }
            }
            Some(at) => (at as i32 + delta).rem_euclid(n) as usize,
        };
        Some(self.focus_order[next_idx].clone())
    }

    /// Backwards-compatible alias for `focus_next` (`A9`, `G-26`).
    pub fn modal_focus_next(&self, current: Option<&str>, delta: i32) -> Option<String> {
        self.focus_next(current, delta)
    }

    /// Adjust a focused slider by `delta_steps` (`+1` Right/Up, `-1` Left/Down) using its authored
    /// `min`, `max`, `step`, and `integer` rules (`G-26`).
    pub fn slider_step(
        &self,
        widget_id: &str,
        current_value: f64,
        delta_steps: i32,
    ) -> Option<f64> {
        let target = self.hit_targets.iter().rev().find(|t| {
            t.widget_id == widget_id && t.enabled && matches!(t.kind, HitTargetKind::Slider { .. })
        })?;
        if let HitTargetKind::Slider {
            min,
            max,
            step,
            integer,
            ..
        } = target.kind
        {
            let inc =
                step.filter(|s| *s > 0.0)
                    .unwrap_or(if integer { 1.0 } else { (max - min) * 0.05 });
            let raw = current_value + inc * delta_steps as f64;
            return Some(snap_slider_value(raw, min, max, step, integer));
        }
        None
    }

    /// Resolve the `RuntimeCommand` associated with a hit or focused target ID (`A4`, `A9`, `G-60`).
    /// Works even when a focused choice is scrolled outside the visible bottom viewport!
    pub fn command_for_target(&self, target_id: &str) -> Option<RuntimeCommand> {
        if let Some(t) = self
            .hit_targets
            .iter()
            .rev()
            .find(|h| h.id == target_id && h.enabled)
        {
            match &t.kind {
                HitTargetKind::Button { command } => return Some(command.clone()),
                HitTargetKind::Choice {
                    choice_id, node_id, ..
                } => {
                    return Some(RuntimeCommand::Choose {
                        node: node_id.clone(),
                        choice: choice_id.clone(),
                    });
                }
                HitTargetKind::SessionControl { command, action } => {
                    return Some(command.clone().unwrap_or_else(|| RuntimeCommand::Host {
                        action: action.clone(),
                    }));
                }
                HitTargetKind::Slider { .. } | HitTargetKind::Panel | HitTargetKind::ModalScrim => {
                    return None
                }
            }
        }
        self.focus_commands.get(target_id).cloned()
    }

    /// Compute the next clamped bottom-panel `scroll_y` from a wheel delta (`dy > 0` scrolls up,
    /// `dy < 0` scrolls down — `A11`, `G-50`). Returns `None` if the bottom panel is not scrollable.
    pub fn scroll_bottom_by(&self, current_scroll_y: f32, wheel_delta_y: f32) -> Option<f32> {
        let sr = self.bottom_scroll.as_ref()?;
        Some((current_scroll_y - wheel_delta_y).clamp(0.0, sr.max_scroll_y))
    }

    /// Compute the `bottom_scroll_y` needed to bring a focused choice/button inside the scrollable
    /// bottom panel into view (`G-60`). Returns `None` if not in the bottom scroll region.
    pub fn scroll_bottom_to_focus(&self, current_scroll_y: f32, target_id: &str) -> Option<f32> {
        let sr = self.bottom_scroll.as_ref()?;
        let &[top, bot] = sr.focus_spans.get(target_id)?;
        let vp_h = sr.viewport_rect[3].max(1.0);
        let mut next = current_scroll_y.clamp(0.0, sr.max_scroll_y);
        if top < next {
            next = top;
        } else if bot > next + vp_h {
            next = bot - vp_h;
        }
        Some(next.clamp(0.0, sr.max_scroll_y))
    }
}

/// Pre-expanded, validated `UiDocument` cache that eliminates per-frame template expansion and
/// validation allocations (`A10`, `G-25`).
#[derive(Clone, Debug)]
pub struct CompiledUiDocument {
    pub expanded: UiDocument,
    child_panels: BTreeSet<String>,
    placed_widgets: BTreeSet<String>,
    page_owned_panels: BTreeSet<String>,
    has_prompt_widget: bool,
}

impl CompiledUiDocument {
    /// Expand templates and validate once per document revision (`A10`, `G-25`).
    pub fn compile(doc: &UiDocument) -> Result<Self, AdapterError> {
        let expanded = doc.expand_templates()?;
        expanded.validate_expanded()?;

        let panel_ids: BTreeSet<&str> = expanded.panels.iter().map(|p| p.id.as_str()).collect();
        let mut child_panels = BTreeSet::new();
        let mut placed_widgets = BTreeSet::new();
        for p in &expanded.panels {
            for ch in &p.children {
                if panel_ids.contains(ch.as_str()) {
                    child_panels.insert(ch.clone());
                } else {
                    placed_widgets.insert(ch.clone());
                }
            }
        }
        let mut page_owned_panels = BTreeSet::new();
        for page in expanded.pages.values() {
            for pid in &page.panels {
                page_owned_panels.insert(pid.clone());
            }
        }
        let has_prompt_widget = expanded.widgets.iter().any(|w| {
            matches!(
                w,
                Widget::Text {
                    binding: TextBinding::Prompt {},
                    ..
                }
            )
        });

        Ok(Self {
            expanded,
            child_panels,
            placed_widgets,
            page_owned_panels,
            has_prompt_widget,
        })
    }

    /// Lower this pre-compiled document for a single frame using `opts` (`A1`–`A10`, `N1`).
    pub fn lower(
        &self,
        snapshot: &UiRuntimeSnapshot,
        viewport: [f32; 2],
        textures: &BTreeMap<String, UploadedTextureInfo>,
        opts: &LoweringOptions<'_>,
    ) -> Result<(DisplayList, LayoutObservation), AdapterError> {
        lower_compiled(self, snapshot, viewport, textures, opts)
    }
}

fn rect_contains(r: [f32; 4], x: f32, y: f32) -> bool {
    x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
}

fn snap_slider_value(raw: f64, min: f64, max: f64, step: Option<f64>, integer: bool) -> f64 {
    let mut v = raw.clamp(min, max);
    if let Some(s) = step {
        if s.is_finite() && s > 0.0 {
            v = (min + ((v - min) / s).round() * s).clamp(min, max);
        }
    }
    if integer {
        let lo = min.ceil();
        let hi = max.floor();
        if lo <= hi {
            v = v.round().clamp(lo, hi);
        } else {
            v = v.round().clamp(min, max);
        }
    }
    v
}

/// Format a rolled or slider number matching `bound_ui::rolled`: whole for integers, else trimmed
/// up to two decimals (`A4`, `A5`, `G-35`).
fn format_rolled(n: f64, integer: bool) -> String {
    if integer {
        format!("{}", n.round() as i64)
    } else {
        let text = format!("{n:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

fn round_tenth(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

fn round_rect(r: Rect) -> [f32; 4] {
    [
        round_tenth(r.x),
        round_tenth(r.y),
        round_tenth(r.w),
        round_tenth(r.h),
    ]
}

/// Evaluates an Axiom gameplay `Condition` against `snapshot` (backwards-compatible helper).
pub fn eval_condition(cond: &Condition, snapshot: &UiRuntimeSnapshot) -> bool {
    eval_condition_with_params(cond, snapshot, None)
}

fn eval_condition_with_params(
    cond: &Condition,
    snapshot: &UiRuntimeSnapshot,
    anim_params: Option<&AnimationParamReads>,
) -> bool {
    match cond {
        Condition::Always {} => true,
        Condition::Eq { left, right } => {
            eval_operand(left, snapshot, anim_params) == eval_operand(right, snapshot, anim_params)
        }
        Condition::Ge { left, right } => {
            let l = eval_operand(left, snapshot, anim_params);
            let r = eval_operand(right, snapshot, anim_params);
            match (l, r) {
                // Exact 64-bit integer comparison preserves precision beyond 2^53 (`G-56`).
                (Some(Scalar::Int(a)), Some(Scalar::Int(b))) => a >= b,
                (Some(a), Some(b)) => match (a.as_f64(), b.as_f64()) {
                    (Some(fa), Some(fb)) => fa >= fb,
                    _ => false,
                },
                _ => false,
            }
        }
        Condition::All { conditions } => conditions
            .iter()
            .all(|c| eval_condition_with_params(c, snapshot, anim_params)),
        Condition::Not { condition } => {
            !eval_condition_with_params(condition, snapshot, anim_params)
        }
    }
}

fn eval_operand(
    op: &Operand,
    snapshot: &UiRuntimeSnapshot,
    anim_params: Option<&AnimationParamReads>,
) -> Option<Scalar> {
    match op {
        Operand::Literal { value } => Some(value.clone()),
        Operand::Variable { id } => snapshot.variables.get(id).cloned(),
        Operand::Event { .. } => None,
        Operand::Animation {
            entity,
            field,
            param,
        } => {
            let fname = serde_json::to_string(field)
                .ok()
                .map(|s| s.trim_matches('"').to_string())
                .unwrap_or_default();
            if let Some(map) = anim_params {
                if let Some(v) = map.get(&(entity.clone(), fname.clone(), param.clone())) {
                    return Some(v.clone());
                }
            }
            snapshot
                .animation_reads
                .get(&(entity.clone(), fname))
                .cloned()
        }
    }
}

/// Looks up a localization key in `snapshot.locale`, falling back to `doc.locale`, `"en"`, or raw key.
pub fn localize(doc: &UiDocument, snapshot: &UiRuntimeSnapshot, key: &str) -> String {
    localize_opt(doc, snapshot, key, false)
}

fn localize_opt(
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    key: &str,
    strict_locale: bool,
) -> String {
    if !snapshot.locale.is_empty() {
        if let Some(v) = doc.catalogs.get(&snapshot.locale).and_then(|c| c.get(key)) {
            return v.clone();
        }
        if strict_locale {
            return key.to_string();
        }
    }
    if let Some(v) = doc.catalogs.get(&doc.locale).and_then(|c| c.get(key)) {
        return v.clone();
    }
    if !strict_locale {
        if let Some(v) = doc.catalogs.get("en").and_then(|c| c.get(key)) {
            return v.clone();
        }
    }
    key.to_string()
}

fn chrome_string(
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    key: &str,
    default: &str,
    strict: bool,
) -> String {
    let text = localize_opt(doc, snapshot, key, strict);
    if text == key {
        default.to_string()
    } else {
        text
    }
}

pub fn resolve_text_binding(
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    binding: &TextBinding,
) -> String {
    resolve_text_binding_ex(doc, snapshot, binding, None, false, false)
}

fn resolve_text_binding_ex(
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    binding: &TextBinding,
    number_override: Option<f64>,
    pre_localized: bool,
    strict_locale: bool,
) -> String {
    match binding {
        TextBinding::Key { id } => localize_opt(doc, snapshot, id, strict_locale),
        TextBinding::Variable { id } => {
            if let Some(num) = number_override {
                let is_int = matches!(snapshot.variables.get(id), Some(Scalar::Int(_)));
                return format_rolled(num, is_int);
            }
            snapshot
                .variables
                .get(id)
                .map(Scalar::display_string)
                .unwrap_or_default()
        }
        TextBinding::LocalizedVariable { id } => match snapshot.variables.get(id) {
            Some(Scalar::Text(k)) => localize_opt(doc, snapshot, k, strict_locale),
            Some(other) => other.display_string(),
            None => String::new(),
        },
        TextBinding::Speaker {} => {
            if snapshot.speaker.is_empty() {
                String::new()
            } else if pre_localized {
                snapshot.speaker.clone()
            } else {
                localize_opt(doc, snapshot, &snapshot.speaker, strict_locale)
            }
        }
        TextBinding::Line {} => {
            if snapshot.line.is_empty() {
                String::new()
            } else if pre_localized {
                snapshot.line.clone()
            } else {
                localize_opt(doc, snapshot, &snapshot.line, strict_locale)
            }
        }
        TextBinding::Ending {} => snapshot
            .ending
            .as_deref()
            .map(|k| {
                if pre_localized || strict_locale {
                    k.to_string()
                } else {
                    localize_opt(doc, snapshot, k, strict_locale)
                }
            })
            .unwrap_or_default(),
        TextBinding::Prompt {} => snapshot
            .prompt
            .as_deref()
            .map(|k| {
                if pre_localized {
                    k.to_string()
                } else {
                    localize_opt(doc, snapshot, k, strict_locale)
                }
            })
            .unwrap_or_default(),
    }
}

/// Lowers an Axiom `UiDocument` (after expanding templates) into a canonical Axiom UI
/// `AuthorDocument` whose stable IDs preserve Axiom's original panel and widget IDs.
pub fn lower_to_author_document(
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    document_id: &str,
) -> Result<AuthorDocument, AdapterError> {
    let expanded = doc.expand_templates()?;
    expanded.validate_expanded()?;

    let widget_map: BTreeMap<&str, &Widget> =
        expanded.widgets.iter().map(|w| (w.id(), w)).collect();
    let panel_map: BTreeMap<&str, &UiPanel> =
        expanded.panels.iter().map(|p| (p.id.as_str(), p)).collect();

    let mut child_panels = BTreeSet::new();
    let mut placed_widgets = BTreeSet::new();
    for p in &expanded.panels {
        for ch in &p.children {
            if panel_map.contains_key(ch.as_str()) {
                child_panels.insert(ch.as_str());
            } else {
                placed_widgets.insert(ch.as_str());
            }
        }
    }

    let mut root = IrNode::new("Screen").with_id("axiom_ui_root");

    // 1. Lower v2 root panels
    for p in &expanded.panels {
        if !child_panels.contains(p.id.as_str()) {
            root.children.push(lower_panel_ir(
                p,
                &expanded,
                snapshot,
                &panel_map,
                &widget_map,
            ));
        }
    }

    // 2. Lower legacy v1 region-placed & unplaced widgets
    let mut region_groups: BTreeMap<Region, Vec<&Widget>> = BTreeMap::new();
    let mut bottom_unplaced: Vec<&Widget> = Vec::new();
    for w in &expanded.widgets {
        if placed_widgets.contains(w.id()) {
            continue;
        }
        if let Some(&reg) = expanded.regions.get(w.id()) {
            region_groups.entry(reg).or_default().push(w);
        } else {
            bottom_unplaced.push(w);
        }
    }

    for (reg, widgets) in region_groups {
        let (_, _, layout) = region_spec(reg);
        let kind = if layout == PanelLayout::Wrap {
            "WrapRow"
        } else {
            "Column"
        };
        let mut reg_node = IrNode::new(kind).with_id(format!("region_{}", region_name(reg)));
        for w in widgets {
            reg_node
                .children
                .push(lower_widget_ir(w, &expanded, snapshot));
        }
        root.children.push(reg_node);
    }

    if !bottom_unplaced.is_empty() {
        let kind = if expanded.flow { "WrapRow" } else { "Column" };
        let mut doc_panel = IrNode::new(kind).with_id("legacy_bottom_panel");
        for w in bottom_unplaced {
            doc_panel
                .children
                .push(lower_widget_ir(w, &expanded, snapshot));
        }
        root.children.push(doc_panel);
    }

    Ok(AuthorDocument::new(document_id, "Studio", root))
}

fn lower_panel_ir(
    panel: &UiPanel,
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    panel_map: &BTreeMap<&str, &UiPanel>,
    widget_map: &BTreeMap<&str, &Widget>,
) -> IrNode {
    let kind = match panel.layout {
        PanelLayout::Column => "Column",
        PanelLayout::Row => "Row",
        PanelLayout::Grid => "Grid",
        PanelLayout::Stack => "Stack",
        PanelLayout::Wrap => "WrapRow",
    };
    let mut node = IrNode::new(kind).with_id(&panel.id);
    if let Some(style) = &panel.style {
        node.classes.push(style.clone());
    }
    if let Some(gap) = panel.gap {
        node.props.insert(
            "gap".into(),
            PropValue::Literal(TypedValue::Length(Length::Px(gap))),
        );
    }
    for ch in &panel.children {
        if let Some(sub) = panel_map.get(ch.as_str()) {
            node.children
                .push(lower_panel_ir(sub, doc, snapshot, panel_map, widget_map));
        } else if let Some(w) = widget_map.get(ch.as_str()) {
            node.children.push(lower_widget_ir(w, doc, snapshot));
        }
    }
    node
}

fn lower_widget_ir(widget: &Widget, doc: &UiDocument, snapshot: &UiRuntimeSnapshot) -> IrNode {
    let mut node = match widget {
        Widget::Text { id, binding, .. } => {
            let text = resolve_text_binding(doc, snapshot, binding);
            let mut n = IrNode::new("Text").with_id(id);
            n.positional = Some(match binding {
                TextBinding::Variable { id: var_id } => {
                    PropValue::Binding(format!("data.variables.{var_id}"))
                }
                TextBinding::LocalizedVariable { id: var_id } => {
                    PropValue::Binding(format!("data.localized.{var_id}"))
                }
                _ => PropValue::Literal(TypedValue::String(text)),
            });
            n
        }
        Widget::Button {
            id, text, command, ..
        } => {
            let label = localize(doc, snapshot, text);
            let mut n = IrNode::new("Button").with_id(id);
            n.positional = Some(PropValue::Literal(TypedValue::String(label)));
            let cmd_name = serde_json::to_string(command).unwrap_or_default();
            n.action = Some(ActionRef {
                name: cmd_name,
                args: Vec::new(),
            });
            n
        }
        Widget::Choices { id } => {
            let mut n = IrNode::new("Choices").with_id(id);
            for (cid, ctext) in &snapshot.choices {
                let mut btn = IrNode::new("Button").with_id(format!("{id}__{cid}"));
                btn.positional = Some(PropValue::Literal(TypedValue::String(localize(
                    doc, snapshot, ctext,
                ))));
                n.children.push(btn);
            }
            n
        }
        Widget::Image { id, image } => {
            let mut n = IrNode::new("Image").with_id(id);
            n.props.insert(
                "image".into(),
                PropValue::Literal(TypedValue::AssetRef(image.clone())),
            );
            n
        }
        Widget::Progress {
            id, variable, max, ..
        } => {
            let val = snapshot
                .variables
                .get(variable)
                .and_then(Scalar::as_f64)
                .unwrap_or(0.0);
            let mut n = IrNode::new("Progress").with_id(id);
            n.props
                .insert("value".into(), PropValue::Literal(TypedValue::Float(val)));
            n.props
                .insert("max".into(), PropValue::Literal(TypedValue::Float(*max)));
            n
        }
        Widget::Slider {
            id,
            text,
            min,
            max,
            value,
            variable,
            ..
        } => {
            let current = snapshot
                .slider_values
                .get(id)
                .copied()
                .or_else(|| {
                    variable
                        .as_ref()
                        .and_then(|v| snapshot.variables.get(v))
                        .and_then(Scalar::as_f64)
                })
                .or(*value)
                .unwrap_or(*min);
            let mut n = IrNode::new("Slider").with_id(id);
            n.props.insert(
                "text".into(),
                PropValue::Literal(TypedValue::String(localize(doc, snapshot, text))),
            );
            n.props
                .insert("min".into(), PropValue::Literal(TypedValue::Float(*min)));
            n.props
                .insert("max".into(), PropValue::Literal(TypedValue::Float(*max)));
            n.props.insert(
                "value".into(),
                PropValue::Literal(TypedValue::Float(current)),
            );
            n
        }
    };
    if let Some(cls) = doc.classes.get(widget.id()) {
        node.classes.push(cls.clone());
    }
    node
}

/// Lowers an Axiom `UiDocument` + live `UiRuntimeSnapshot` into a validated native `DisplayList`
/// AND exact headless `LayoutObservation` (`observe.ui_layout` contract).
pub fn lower_to_display_list(
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    viewport: [f32; 2],
    textures: &BTreeMap<String, UploadedTextureInfo>,
) -> Result<(DisplayList, LayoutObservation), AdapterError> {
    let compiled = CompiledUiDocument::compile(doc)?;
    compiled.lower(snapshot, viewport, textures, &LoweringOptions::default())
}

/// Extended lowering accepting `LoweringOptions` (real `TextMeasurer`, safe inset, interactive
/// hover/press/focus/disabled/selected states, widget effects, `ProgressFlash`, `screen_fade`,
/// `session_controls`, and pre-localized text — `A1`–`A10`, `N1`).
pub fn lower_to_display_list_ex(
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    viewport: [f32; 2],
    textures: &BTreeMap<String, UploadedTextureInfo>,
    opts: &LoweringOptions<'_>,
) -> Result<(DisplayList, LayoutObservation), AdapterError> {
    let compiled = CompiledUiDocument::compile(doc)?;
    compiled.lower(snapshot, viewport, textures, opts)
}

#[derive(Clone, Copy)]
struct LowerCtx<'a> {
    doc: &'a UiDocument,
    snapshot: &'a UiRuntimeSnapshot,
    opts: &'a LoweringOptions<'a>,
    measurer: &'a dyn TextMeasurer,
    panel_map: &'a BTreeMap<&'a str, &'a UiPanel>,
    widget_map: &'a BTreeMap<&'a str, &'a Widget>,
    ref_size: [f32; 2],
    viewport: [f32; 2],
    scale: f32,
    textures: &'a BTreeMap<String, UploadedTextureInfo>,
    /// True when drawing inside the topmost open modal page.
    in_modal: bool,
    /// True when ANY modal page is open (disables non-modal widgets).
    modal_blocked: bool,
    /// True when emitting synthetic bottom document panel (excluded from `observe.ui_layout` widgets/panels).
    is_bottom_doc: bool,
}

impl<'a> LowerCtx<'a> {
    fn widget_override(&self, id: &str) -> WidgetVisualOverride {
        self.opts
            .widget_effects
            .get(id)
            .copied()
            .unwrap_or_default()
    }

    fn widget_condition_true(&self, w: &Widget) -> bool {
        let params = if self.opts.animation_read_params.is_empty() {
            None
        } else {
            Some(&self.opts.animation_read_params)
        };
        match w {
            Widget::Text { binding, when, .. } => {
                eval_condition_with_params(when, self.snapshot, params)
                    && !resolve_text_binding_ex(
                        self.doc,
                        self.snapshot,
                        binding,
                        self.widget_override(w.id()).number_override,
                        self.opts.pre_localized_text,
                        self.opts.strict_locale_fallback,
                    )
                    .is_empty()
            }
            Widget::Button { when, .. }
            | Widget::Progress { when, .. }
            | Widget::Slider { when, .. } => {
                eval_condition_with_params(when, self.snapshot, params)
            }
            Widget::Choices { .. } => !self.snapshot.choices.is_empty(),
            Widget::Image { .. } => true,
        }
    }

    fn widget_visible(&self, w: &Widget) -> bool {
        self.widget_override(w.id()).forced_visible || self.widget_condition_true(w)
    }

    fn widget_enabled(&self, w: &Widget) -> bool {
        let ov = self.widget_override(w.id());
        // Kept visible only by an exit effect -> shown, not usable (`A5`, `bound_ui.rs:899`)
        if ov.forced_visible && !self.widget_condition_true(w) {
            return false;
        }
        self.opts.interactive && (!self.modal_blocked || self.in_modal)
    }

    fn panel_has_visible_content(&self, panel: &UiPanel, depth: usize) -> bool {
        if depth > 8 {
            return false;
        }
        for ch in &panel.children {
            if let Some(sub) = self.panel_map.get(ch.as_str()) {
                if self.panel_has_visible_content(sub, depth + 1) {
                    return true;
                }
            } else if let Some(w) = self.widget_map.get(ch.as_str()) {
                if self.widget_visible(w) {
                    return true;
                }
            }
        }
        false
    }

    fn loc(&self, key: &str) -> String {
        localize_opt(
            self.doc,
            self.snapshot,
            key,
            self.opts.strict_locale_fallback,
        )
    }
}

fn lower_compiled(
    compiled: &CompiledUiDocument,
    snapshot: &UiRuntimeSnapshot,
    viewport: [f32; 2],
    textures: &BTreeMap<String, UploadedTextureInfo>,
    opts: &LoweringOptions<'_>,
) -> Result<(DisplayList, LayoutObservation), AdapterError> {
    let expanded = &compiled.expanded;
    // Scale is ALWAYS computed against the FULL viewport (never shrunk by safe_inset — `A6`, `G-38`).
    let scale = expanded
        .theme
        .as_ref()
        .map(|t| t.scale_factor(viewport))
        .unwrap_or(1.0);
    let ref_size = expanded
        .theme
        .as_ref()
        .and_then(|t| t.reference)
        .unwrap_or([viewport[0] / scale, viewport[1] / scale]);

    let widget_map: BTreeMap<&str, &Widget> =
        expanded.widgets.iter().map(|w| (w.id(), w)).collect();
    let panel_map: BTreeMap<&str, &UiPanel> =
        expanded.panels.iter().map(|p| (p.id.as_str(), p)).collect();

    let fallback_measurer = HeuristicTextMeasurer;
    let measurer: &dyn TextMeasurer = opts.measurer.unwrap_or(&fallback_measurer);

    // Determine topmost open modal page (`A3`, `bound_ui.rs:1443-1468`)
    let top_modal_idx = snapshot
        .open_pages
        .iter()
        .rposition(|pid| expanded.pages.get(pid).is_some_and(|p| p.modal));
    let modal_blocked = top_modal_idx.is_some();

    let mut dl = DisplayList::new(viewport[0], viewport[1], ColorProfile::SrgbCompatibility);
    let mut obs = LayoutObservation {
        screen: [round_tenth(viewport[0]), round_tenth(viewport[1])],
        scale: (scale * 1000.0).round() / 1000.0,
        regions: Vec::new(),
        panels: Vec::new(),
        widgets: Vec::new(),
        diagnostics: Vec::new(),
        hit_targets: Vec::new(),
        focus_order: Vec::new(),
        bottom_scroll: None,
        focus_commands: BTreeMap::new(),
    };

    let base_ctx = LowerCtx {
        doc: expanded,
        snapshot,
        opts,
        measurer,
        panel_map: &panel_map,
        widget_map: &widget_map,
        ref_size,
        viewport,
        scale,
        textures,
        in_modal: false,
        modal_blocked,
        is_bottom_doc: false,
    };

    // Partition unplaced widgets & legacy v1 regions up front so the unplaced bottom document panel
    // draws BELOW root panels, matching egui's `TopBottomPanel::bottom` vs floating `Area` (`G-59`).
    let mut region_groups: BTreeMap<Region, Vec<&Widget>> = BTreeMap::new();
    let mut unplaced: Vec<&Widget> = Vec::new();
    for w in &expanded.widgets {
        if compiled.placed_widgets.contains(w.id()) {
            continue;
        }
        if let Some(&reg) = expanded.regions.get(w.id()) {
            if base_ctx.widget_visible(w) {
                region_groups.entry(reg).or_default().push(w);
            }
        } else {
            unplaced.push(w);
        }
    }
    let has_any_unplaced = !unplaced.is_empty();
    let draw_bottom_doc =
        (expanded.regions.is_empty() && expanded.panels.is_empty()) || has_any_unplaced;
    let show_session_controls = expanded.session_controls && opts.draw_session_controls;
    let session_in_top_right = show_session_controls && !draw_bottom_doc;

    // 1. Unplaced widgets -> full-width bottom document panel (underneath root panels — `G-59`)
    if draw_bottom_doc {
        let visible_unplaced: Vec<String> = unplaced
            .iter()
            .filter(|w| base_ctx.widget_visible(w))
            .map(|w| w.id().to_string())
            .collect();
        let has_extras = show_session_controls
            || opts.session_status_text.is_some()
            || opts.fault.is_some()
            || opts.last_output.is_some();
        if !visible_unplaced.is_empty() || has_extras {
            let bottom_ctx = LowerCtx {
                is_bottom_doc: true,
                ..base_ctx
            };
            let full_w_ref =
                ((viewport[0] - opts.safe_inset.horizontal()) / scale - 16.0).max(160.0);
            let synthetic = UiPanel {
                id: "legacy_bottom_panel".into(),
                anchor: Region::Bottom,
                offset: [0.0, -8.0],
                width: Some(DocLength::Px(full_w_ref)),
                height: None,
                layout: if expanded.flow {
                    PanelLayout::Wrap
                } else {
                    PanelLayout::Column
                },
                columns: None,
                gap: Some(8.0),
                z: None,
                style: None,
                children: visible_unplaced,
            };
            let rect = layout_and_draw_panel(
                &synthetic,
                None,
                Some(full_w_ref * scale),
                show_session_controls,
                true,
                true,
                &bottom_ctx,
                &mut dl,
                &mut obs,
            );
            if let Some(rect) = rect {
                obs.regions.push(ObservedRegion {
                    region: "document".into(),
                    rect: round_rect(rect),
                });
            }
        }
    }

    // 2. Base HUD root panels + visible non-modal open page panels sorted together by z (`A12`, `G-55`, `G-59`).
    // Any non-modal page opened AFTER the topmost modal page also renders below the modal page (matching egui).
    let mut base_roots: Vec<(i16, usize, usize, &UiPanel)> = expanded
        .panels
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            !compiled.child_panels.contains(&p.id) && !compiled.page_owned_panels.contains(&p.id)
        })
        .map(|(idx, p)| (p.z.unwrap_or(0), 0usize, idx, p))
        .collect();
    let mut drawn_non_modal_pages: BTreeSet<usize> = BTreeSet::new();
    for (page_idx, page_id) in snapshot.open_pages.iter().enumerate() {
        if let Some(modal_idx) = top_modal_idx {
            if page_idx <= modal_idx {
                // Pages below the top modal are hidden (`A3`, `bound_ui.rs:1443-1468`)
                continue;
            }
        }
        if let Some(page) = expanded.pages.get(page_id) {
            if !page.modal {
                drawn_non_modal_pages.insert(page_idx);
                for (panel_idx, pid) in page.panels.iter().enumerate() {
                    if let Some(panel) = panel_map.get(pid.as_str()) {
                        base_roots.push((panel.z.unwrap_or(0), page_idx + 1, panel_idx, *panel));
                    }
                }
            }
        }
    }
    base_roots.sort_by_key(|(z, group, idx, _)| (*z, *group, *idx));

    for (_, _, _, panel) in base_roots {
        render_root_panel(panel, &base_ctx, &mut dl, &mut obs);
    }

    // 3. Legacy v1 anchored regions (and floating fault when no bottom doc panel exists)
    let all_regions = [
        Region::TopLeft,
        Region::Top,
        Region::TopRight,
        Region::Left,
        Region::Center,
        Region::Right,
        Region::BottomLeft,
        Region::Bottom,
        Region::BottomRight,
    ];
    for reg in all_regions {
        let widgets = region_groups.get(&reg).map(Vec::as_slice).unwrap_or(&[]);
        let include_session = reg == Region::TopRight && session_in_top_right;
        if widgets.is_empty() && !include_session {
            continue;
        }
        let (offset, max_w_ref, layout) = region_spec(reg);
        let synthetic = UiPanel {
            id: format!("region_{}", region_name(reg)),
            anchor: reg,
            offset,
            width: None,
            height: None,
            layout,
            columns: None,
            gap: Some(6.0),
            z: None,
            style: None,
            children: widgets.iter().map(|w| w.id().to_string()).collect(),
        };
        let rect = layout_and_draw_panel(
            &synthetic,
            None,
            Some(max_w_ref * scale),
            include_session,
            false,
            true,
            &base_ctx,
            &mut dl,
            &mut obs,
        );
        if let Some(rect) = rect {
            obs.regions.push(ObservedRegion {
                region: region_name(reg).to_string(),
                rect: round_rect(rect),
            });
        }
    }
    if !draw_bottom_doc {
        if let Some(ref fault) = opts.fault {
            draw_floating_fault(fault, &base_ctx, &mut dl);
        }
    }

    // 4. Default interaction prompt when no `{kind: prompt}` widget is authored (`A7`, `G-23`)
    if opts.draw_default_prompt && !compiled.has_prompt_widget {
        if let Some(ref raw_prompt) = snapshot.prompt {
            let prompt_text = if opts.pre_localized_text {
                raw_prompt.clone()
            } else {
                base_ctx.loc(raw_prompt)
            };
            if !prompt_text.is_empty() {
                draw_default_prompt_pill(&prompt_text, &base_ctx, &mut dl);
            }
        }
    }

    // 5. Topmost open modal page ALWAYS renders last on top of everything (`A3`, `G-59`)
    if let Some(modal_idx) = top_modal_idx {
        if let Some(page_id) = snapshot.open_pages.get(modal_idx) {
            if let Some(page) = expanded.pages.get(page_id) {
                let full_rect = Rect::new(0.0, 0.0, viewport[0], viewport[1]);
                dl.push(DisplayCmd::DrawGeometry {
                    shape: shape_rect(full_rect, 0.0),
                    fill: Some(PaintFill::Solid(Color::rgba(0, 0, 0, 120))),
                    stroke: None,
                    shadow: None,
                    antialias: false,
                });
                obs.hit_targets.push(HitTarget {
                    id: format!("modal_scrim:{page_id}"),
                    widget_id: page_id.clone(),
                    rect: round_rect(full_rect),
                    interactive: false,
                    enabled: true,
                    kind: HitTargetKind::ModalScrim,
                });
                let page_ctx = LowerCtx {
                    in_modal: true,
                    ..base_ctx
                };
                let mut page_panels: Vec<(usize, &UiPanel)> = page
                    .panels
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, pid)| panel_map.get(pid.as_str()).map(|p| (idx, *p)))
                    .collect();
                page_panels.sort_by_key(|(idx, p)| (p.z.unwrap_or(0), *idx));
                for (_, panel) in page_panels {
                    render_root_panel(panel, &page_ctx, &mut dl, &mut obs);
                }
            }
        }
    }
    let _ = drawn_non_modal_pages;

    // 6. Full-screen ScreenFade curtain + optional caption (`N1`, `bound_ui.rs:389-426`)
    draw_screen_fade(&base_ctx, &mut dl);

    // 7. Compute `observe.ui_layout` overlap & offscreen diagnostics (capped at 32).
    // Include currently open page panels (`G-51`): closed page panels are never pushed to `obs.panels`.
    let child_panel_refs: BTreeSet<&str> =
        compiled.child_panels.iter().map(String::as_str).collect();
    compute_layout_diagnostics(&mut obs, expanded, &child_panel_refs);

    dl.validate()
        .map_err(|e| AdapterError::Core(format!("display list validation failed: {e}")))?;
    Ok((dl, obs))
}

fn draw_screen_fade(ctx: &LowerCtx<'_>, dl: &mut DisplayList) {
    let resolved: Option<(Color, f32, Option<String>, Option<&str>)> =
        if let Some(ref ov) = ctx.opts.screen_fade {
            let alpha = ov.amount.clamp(0.0, 1.0);
            if alpha <= 0.001 {
                None
            } else {
                Some((
                    rgba_color(ov.color),
                    alpha,
                    ov.caption.clone(),
                    ov.caption_class.as_deref(),
                ))
            }
        } else if let Some(fade) = &ctx.doc.fade {
            let var_val = ctx.snapshot.variables.get(&fade.variable);
            let raw_progress = match (var_val, fade.ticks, ctx.opts.fade_elapsed_ticks) {
                (Some(Scalar::Bool(true)), ticks, Some(elapsed)) if ticks > 0 => {
                    (elapsed / ticks as f32).clamp(0.0, 1.0)
                }
                (Some(Scalar::Bool(b)), _, _) => {
                    if *b {
                        1.0
                    } else {
                        0.0
                    }
                }
                (Some(Scalar::Int(i)), ticks, _) if ticks > 0 => {
                    (*i as f32 / ticks as f32).clamp(0.0, 1.0)
                }
                (Some(Scalar::Number(f)), ticks, _) if ticks > 0 && *f > 1.0 => {
                    (*f as f32 / ticks as f32).clamp(0.0, 1.0)
                }
                (Some(v), _, _) => v.as_f64().unwrap_or(0.0) as f32,
                (None, _, _) => 0.0,
            };
            let raw_progress: f32 = raw_progress;
            let alpha = match fade.direction {
                FadeDirection::ToColor => raw_progress.clamp(0.0, 1.0),
                FadeDirection::FromColor => (1.0 - raw_progress).clamp(0.0, 1.0),
            };
            if alpha <= 0.001 {
                None
            } else {
                let caption = fade
                    .caption_variable
                    .as_ref()
                    .and_then(|v| ctx.snapshot.variables.get(v))
                    .map(Scalar::display_string)
                    .filter(|s| !s.is_empty())
                    .map(|k| ctx.loc(&k))
                    .or_else(|| fade.caption.as_deref().map(|k| ctx.loc(k)));
                Some((
                    rgba_color(fade.color),
                    alpha,
                    caption,
                    fade.caption_class.as_deref(),
                ))
            }
        } else {
            None
        };

    let Some((base_col, alpha, caption_text, caption_class)) = resolved else {
        return;
    };
    let eff_a = ((base_col.a as f32) * alpha).round().clamp(0.0, 255.0) as u8;
    dl.push(DisplayCmd::DrawGeometry {
        shape: shape_rect(Rect::new(0.0, 0.0, ctx.viewport[0], ctx.viewport[1]), 0.0),
        fill: Some(PaintFill::Solid(Color::rgba(
            base_col.r, base_col.g, base_col.b, eff_a,
        ))),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    if let Some(cap) = caption_text {
        if cap.is_empty() {
            return;
        }
        let tc = caption_class.and_then(|c| ctx.doc.theme.as_ref().and_then(|t| t.text.get(c)));
        let size = tc.and_then(|t| t.size).unwrap_or(28.0) * ctx.scale;
        let col = tc
            .and_then(|t| t.color)
            .map(rgba_color)
            .unwrap_or(Color::WHITE);
        let font_family = tc
            .and_then(|t| t.font.as_deref())
            .unwrap_or("sans-serif")
            .to_string();
        let max_w = ctx.viewport[0] * 0.9;
        let (_, measured_h) =
            ctx.measurer
                .measure_text_weighted(&cap, &font_family, size, 700, Some(max_w));
        let cx = ctx.viewport[0] * 0.5;
        let cy = (ctx.viewport[1] - measured_h) * 0.5 + size * 0.65;
        if let Some(shadow) = tc.and_then(|t| t.shadow) {
            let sa = ((shadow[3] as f32) * alpha).round().clamp(0.0, 255.0) as u8;
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: font_family.clone(),
                text: cap.clone(),
                x: cx + 2.0 * ctx.scale,
                y: cy + 2.0 * ctx.scale,
                size,
                weight: 700,
                color: Color::rgba(shadow[0], shadow[1], shadow[2], sa),
                align: TextAlign::Center,
                max_width: Some(max_w),
                glyphs: Vec::new(),
            });
        }
        let fa = ((col.a as f32) * alpha).round().clamp(0.0, 255.0) as u8;
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family,
            text: cap,
            x: cx,
            y: cy,
            size,
            weight: 700,
            color: Color::rgba(col.r, col.g, col.b, fa),
            align: TextAlign::Center,
            max_width: Some(max_w),
            glyphs: Vec::new(),
        });
    }
}

fn draw_floating_fault(fault: &str, ctx: &LowerCtx<'_>, dl: &mut DisplayList) {
    let size = 14.0 * ctx.scale;
    let pad = 8.0 * ctx.scale;
    let max_w = (ctx.viewport[0] * 0.6).max(120.0);
    let (tw, th) = ctx
        .measurer
        .measure_text_weighted(fault, "sans-serif", size, 500, Some(max_w));
    let rect = Rect::new(
        12.0 * ctx.scale + ctx.opts.safe_inset.left,
        ctx.viewport[1] - ctx.opts.safe_inset.bottom - th - pad * 2.0 - 12.0 * ctx.scale,
        tw + pad * 2.0,
        th + pad * 2.0,
    );
    dl.push(DisplayCmd::DrawGeometry {
        shape: shape_rect(rect, 6.0 * ctx.scale),
        fill: Some(PaintFill::Solid(Color::rgba(28, 12, 16, 220))),
        stroke: Some(StrokeStyle {
            color: Color::rgba(235, 92, 92, 220),
            width: 1.0,
        }),
        shadow: None,
        antialias: true,
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: fault.to_string(),
        x: rect.x + pad,
        y: rect.y + pad + size * 0.65,
        size,
        weight: 500,
        color: Color::rgba(255, 140, 140, 255),
        align: TextAlign::Left,
        max_width: Some(max_w),
        glyphs: Vec::new(),
    });
}

fn draw_default_prompt_pill(text: &str, ctx: &LowerCtx<'_>, dl: &mut DisplayList) {
    let pt = ctx.doc.theme.as_ref().and_then(|t| t.prompt.as_ref());
    let tc = pt
        .and_then(|p| p.class.as_deref())
        .and_then(|c| ctx.doc.theme.as_ref().and_then(|t| t.text.get(c)));
    let ps = pt
        .and_then(|p| p.style.as_deref())
        .and_then(|s| ctx.doc.theme.as_ref().and_then(|t| t.panel.get(s)));
    let size = tc.and_then(|t| t.size).unwrap_or(18.0) * ctx.scale;
    let font_family = tc
        .and_then(|t| t.font.as_deref())
        .unwrap_or("sans-serif")
        .to_string();
    let color = tc
        .and_then(|t| t.color)
        .map(rgba_color)
        .unwrap_or(Color::WHITE);
    let pad_x = ps.and_then(|p| p.padding).unwrap_or(14.0) * ctx.scale;
    let pad_y = ps.and_then(|p| p.padding).unwrap_or(8.0) * ctx.scale;
    let max_w = (ctx.viewport[0] * 0.7).max(160.0);
    let (tw, th) = ctx
        .measurer
        .measure_text_weighted(text, &font_family, size, 600, Some(max_w));
    let w = tw + pad_x * 2.0;
    let h = th + pad_y * 2.0;
    let rect = Rect::new(
        (ctx.viewport[0] - w) * 0.5,
        (ctx.viewport[1] - h) * 0.5 + 110.0 * ctx.scale,
        w,
        h,
    );
    if let Some(st) = ps {
        if let Some(fill) = st.fill {
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(rect, st.corner.unwrap_or(8.0) * ctx.scale),
                fill: Some(PaintFill::Solid(rgba_color(fill))),
                stroke: None,
                shadow: None,
                antialias: true,
            });
        }
        if let Some(frame_id) = &st.frame {
            draw_theme_frame(frame_id, rect, ctx.doc, ctx.textures, ctx.scale, dl);
        }
    } else {
        dl.push(DisplayCmd::DrawGeometry {
            shape: shape_rect(rect, 8.0 * ctx.scale),
            fill: Some(PaintFill::Solid(Color::rgba(12, 16, 24, 205))),
            stroke: None,
            shadow: None,
            antialias: true,
        });
    }
    if let Some(shadow) = tc.and_then(|t| t.shadow) {
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: font_family.clone(),
            text: text.to_string(),
            x: rect.x + rect.w * 0.5 + 2.0 * ctx.scale,
            y: rect.y + rect.h * 0.5 + 2.0 * ctx.scale,
            size,
            weight: 600,
            color: rgba_color(shadow),
            align: TextAlign::Center,
            max_width: Some(max_w),
            glyphs: Vec::new(),
        });
    }
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family,
        text: text.to_string(),
        x: rect.x + rect.w * 0.5,
        y: rect.y + rect.h * 0.5,
        size,
        weight: 600,
        color,
        align: TextAlign::Center,
        max_width: Some(max_w),
        glyphs: Vec::new(),
    });
}

fn render_root_panel(
    panel: &UiPanel,
    ctx: &LowerCtx<'_>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) {
    if ctx.opts.hide_empty_panels && !ctx.panel_has_visible_content(panel, 0) {
        return;
    }
    let Some(rect) = layout_and_draw_panel(panel, None, None, false, false, false, ctx, dl, obs)
    else {
        return;
    };
    let parent_id = ctx
        .doc
        .panels
        .iter()
        .find(|p| p.children.iter().any(|c| c == &panel.id))
        .map(|p| p.id.clone());
    obs.panels.push(ObservedPanel {
        id: panel.id.clone(),
        parent: parent_id,
        rect: round_rect(rect),
    });
}

#[derive(Clone)]
struct SessionBtnSpec {
    id: String,
    label: String,
    action: String,
    command: Option<RuntimeCommand>,
    selected: bool,
}

fn build_session_control_buttons(ctx: &LowerCtx<'_>) -> Vec<SessionBtnSpec> {
    let strict = ctx.opts.strict_locale_fallback;
    let mut btns = vec![
        SessionBtnSpec {
            id: "axiom.session.save".into(),
            label: chrome_string(ctx.doc, ctx.snapshot, "axiom.save", "Save", strict),
            action: "save".into(),
            command: Some(RuntimeCommand::Host {
                action: "save".into(),
            }),
            selected: false,
        },
        SessionBtnSpec {
            id: "axiom.session.load".into(),
            label: chrome_string(ctx.doc, ctx.snapshot, "axiom.load", "Load", strict),
            action: "load".into(),
            command: Some(RuntimeCommand::Host {
                action: "load".into(),
            }),
            selected: false,
        },
    ];
    if !ctx.doc.catalogs.is_empty() {
        let active_loc = if ctx.snapshot.locale.is_empty() {
            ctx.doc.locale.as_str()
        } else {
            ctx.snapshot.locale.as_str()
        };
        for loc in ctx.doc.catalogs.keys() {
            let id = format!("axiom.session.locale.{loc}");
            let is_sel = loc == active_loc || ctx.opts.selected.contains(&id);
            btns.push(SessionBtnSpec {
                id,
                // Preserve authored locale label casing (e.g. `zh-TW`, `en` — `G-60`).
                label: loc.clone(),
                action: format!("locale:{loc}"),
                command: Some(RuntimeCommand::Locale {
                    locale: loc.clone(),
                }),
                selected: is_sel,
            });
        }
    }
    btns
}

/// Default button label font size shared by session-bar measurement and `draw_button_visual_state` (`G-67`).
const DEFAULT_BUTTON_FONT_SIZE: f32 = 14.0;
const SESSION_STATUS_FONT_SIZE: f32 = 13.0;

fn measure_session_bar(btns: &[SessionBtnSpec], max_w: f32, ctx: &LowerCtx<'_>) -> (f32, f32) {
    let scale = ctx.scale;
    // Match `draw_button_visual_state`'s default font size (`14.0 * scale`, weight 600) and exceed its
    // horizontal inset (`12.0 * scale`) so CJK/bilingual labels like `"SAVE / 存檔"` never wrap (`G-67`).
    let btn_font_size = DEFAULT_BUTTON_FONT_SIZE * scale;
    let status_font_size = SESSION_STATUS_FONT_SIZE * scale;
    let pad_x = 10.0 * scale;
    let btn_h = 26.0 * scale;
    let gap = 6.0 * scale;
    let mut row_w = 0.0f32;
    let mut max_row_w = 0.0f32;
    let mut rows = 1usize;
    for b in btns {
        let (tw, _) =
            ctx.measurer
                .measure_text_weighted(&b.label, "sans-serif", btn_font_size, 600, None);
        let bw = (tw + pad_x * 2.0).max(40.0 * scale);
        let need = if row_w > 0.0 { row_w + gap + bw } else { bw };
        if row_w > 0.0 && need > max_w {
            max_row_w = max_row_w.max(row_w);
            row_w = bw;
            rows += 1;
        } else {
            row_w = need;
        }
    }
    if let Some(ref status) = ctx.opts.session_status_text {
        if !status.is_empty() {
            let (sw, _) = ctx.measurer.measure_text_weighted(
                status,
                "sans-serif",
                status_font_size,
                600,
                None,
            );
            let bw = sw + pad_x * 2.0;
            let need = if row_w > 0.0 { row_w + gap + bw } else { bw };
            if row_w > 0.0 && need > max_w {
                max_row_w = max_row_w.max(row_w);
                row_w = bw;
                rows += 1;
            } else {
                row_w = need;
            }
        }
    }
    max_row_w = max_row_w.max(row_w);
    let h = rows as f32 * btn_h + (rows.saturating_sub(1)) as f32 * gap;
    (max_row_w, h)
}

fn draw_session_bar(
    btns: &[SessionBtnSpec],
    x0: f32,
    y0: f32,
    max_w: f32,
    ctx: &LowerCtx<'_>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) -> f32 {
    let scale = ctx.scale;
    let btn_font_size = DEFAULT_BUTTON_FONT_SIZE * scale;
    let status_font_size = SESSION_STATUS_FONT_SIZE * scale;
    let pad_x = 10.0 * scale;
    let btn_h = 26.0 * scale;
    let gap = 6.0 * scale;
    let mut cx = x0;
    let mut cy = y0;
    for b in btns {
        let (tw, _) =
            ctx.measurer
                .measure_text_weighted(&b.label, "sans-serif", btn_font_size, 600, None);
        let bw = (tw + pad_x * 2.0).max(40.0 * scale);
        if cx > x0 && (cx - x0) + bw > max_w {
            cx = x0;
            cy += btn_h + gap;
        }
        let r = Rect::new(cx, cy, bw, btn_h);
        let hovered = ctx.opts.hovered.as_deref() == Some(b.id.as_str());
        let pressed = ctx.opts.pressed.as_deref() == Some(b.id.as_str());
        let focused = ctx.opts.focused.as_deref() == Some(b.id.as_str());
        draw_button_visual_state(
            r,
            &b.label,
            None,
            ButtonDrawState {
                enabled: true, // session controls stay enabled while paused (`A3`, `bound_ui.rs:720`)
                hovered,
                pressed,
                focused,
                selected: b.selected,
            },
            ctx,
            dl,
        );
        obs.hit_targets.push(HitTarget {
            id: b.id.clone(),
            widget_id: b.id.clone(),
            rect: round_rect(r),
            interactive: true,
            enabled: true,
            kind: HitTargetKind::SessionControl {
                action: b.action.clone(),
                command: b.command.clone(),
            },
        });
        cx += bw + gap;
    }
    if let Some(ref status) = ctx.opts.session_status_text {
        if !status.is_empty() {
            let (sw, _) = ctx.measurer.measure_text_weighted(
                status,
                "sans-serif",
                status_font_size,
                600,
                None,
            );
            let bw = (sw + pad_x * 2.0).min(max_w);
            if cx > x0 && (cx - x0) + bw > max_w {
                cx = x0;
                cy += btn_h + gap;
            }
            let r = Rect::new(cx, cy, bw, btn_h);
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(r, 4.0 * scale),
                fill: Some(PaintFill::Solid(Color::rgba(32, 42, 60, 210))),
                stroke: Some(StrokeStyle {
                    color: Color::rgba(92, 124, 168, 180),
                    width: 1.0,
                }),
                shadow: None,
                antialias: true,
            });
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: "sans-serif".into(),
                text: status.clone(),
                x: r.x + pad_x,
                y: r.y + r.h * 0.5,
                size: status_font_size,
                weight: 600,
                color: Color::rgba(232, 238, 248, 255),
                align: TextAlign::Left,
                max_width: Some((r.w - pad_x * 2.0 + 2.0 * scale).max(status_font_size)),
                glyphs: Vec::new(),
            });
        }
    }
    (cy - y0) + btn_h
}

#[allow(clippy::too_many_arguments)]
fn layout_and_draw_panel(
    panel: &UiPanel,
    forced_rect: Option<Rect>,
    max_width_px: Option<f32>,
    include_session_controls: bool,
    include_bottom_footer: bool,
    default_backdrop: bool,
    ctx: &LowerCtx<'_>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) -> Option<Rect> {
    let style = panel
        .style
        .as_deref()
        .and_then(|s| ctx.doc.theme.as_ref().and_then(|t| t.panel.get(s)));
    let scale = ctx.scale;
    let pad = style
        .and_then(|s| s.padding)
        .unwrap_or(if default_backdrop { 10.0 } else { 0.0 })
        * scale;
    let gap = panel.gap.unwrap_or(6.0) * scale;

    let visible_children: Vec<&str> = panel
        .children
        .iter()
        .map(String::as_str)
        .filter(|ch| {
            if let Some(sub) = ctx.panel_map.get(*ch) {
                !ctx.opts.hide_empty_panels || ctx.panel_has_visible_content(sub, 0)
            } else {
                ctx.widget_map
                    .get(*ch)
                    .is_some_and(|w| ctx.widget_visible(w))
            }
        })
        .collect();

    let session_btns = if include_session_controls {
        build_session_control_buttons(ctx)
    } else {
        Vec::new()
    };
    let footer_has_text =
        include_bottom_footer && (ctx.opts.fault.is_some() || ctx.opts.last_output.is_some());

    if ctx.opts.hide_empty_panels
        && visible_children.is_empty()
        && session_btns.is_empty()
        && !footer_has_text
    {
        return None;
    }

    let explicit_w = panel.width.map(|l| l.resolve(ctx.ref_size[0]) * scale);
    let explicit_h = panel.height.map(|l| l.resolve(ctx.ref_size[1]) * scale);
    let inner_max_w = explicit_w
        .map(|w| (w - pad * 2.0).max(40.0))
        .or_else(|| max_width_px.map(|mw| (mw - pad * 2.0).max(40.0)))
        .unwrap_or((ctx.viewport[0] * 0.72).max(160.0));

    let (mut content_w, mut content_h) = if visible_children.is_empty() {
        (0.0, 0.0)
    } else {
        measure_panel_content(panel, &visible_children, inner_max_w, gap, ctx)
    };

    if !session_btns.is_empty() {
        let (sw, sh) = measure_session_bar(&session_btns, inner_max_w, ctx);
        content_w = content_w.max(sw);
        if content_h > 0.0 {
            content_h += sh + gap;
        } else {
            content_h = sh;
        }
    }
    if include_bottom_footer {
        if let Some(ref fault) = ctx.opts.fault {
            let (fw, fh) = ctx.measurer.measure_text_weighted(
                fault,
                "sans-serif",
                13.0 * scale,
                500,
                Some(inner_max_w),
            );
            content_w = content_w.max(fw);
            content_h += if content_h > 0.0 { gap + fh } else { fh };
        }
        if let Some(ref out_msg) = ctx.opts.last_output {
            let (ow, oh) = ctx.measurer.measure_text_weighted(
                out_msg,
                "sans-serif",
                12.0 * scale,
                400,
                Some(inner_max_w),
            );
            content_w = content_w.max(ow);
            content_h += if content_h > 0.0 { gap + oh } else { oh };
        }
    }

    let mut total_w = explicit_w.unwrap_or(content_w + pad * 2.0);
    if let Some(mw) = max_width_px {
        total_w = total_w.min(mw);
    }
    let mut total_h = explicit_h.unwrap_or(content_h + pad * 2.0);
    let max_bottom_h = ((ctx.viewport[1] - ctx.opts.safe_inset.vertical()).max(1.0)) * 0.87;
    if ctx.is_bottom_doc {
        total_h = total_h.min(max_bottom_h).max(1.0);
    }

    let rect = forced_rect.unwrap_or_else(|| {
        anchor_rect_with_inset(
            panel.anchor,
            [panel.offset[0] * scale, panel.offset[1] * scale],
            [total_w, total_h],
            ctx.viewport,
            ctx.opts.safe_inset,
        )
    });

    // Draw panel fill & nine-slice frame
    let drew_bg = if let Some(st) = style {
        if let Some(fill) = st.fill {
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(rect, st.corner.unwrap_or(0.0) * scale),
                fill: Some(PaintFill::Solid(rgba_color(fill))),
                stroke: None,
                shadow: None,
                antialias: true,
            });
        }
        if let Some(frame_id) = &st.frame {
            draw_theme_frame(frame_id, rect, ctx.doc, ctx.textures, scale, dl);
        }
        st.fill.is_some() || st.frame.is_some()
    } else if default_backdrop {
        dl.push(DisplayCmd::DrawGeometry {
            shape: shape_rect(rect, 8.0 * scale),
            fill: Some(PaintFill::Solid(Color::rgba(12, 16, 24, 205))),
            stroke: Some(StrokeStyle {
                color: Color::rgba(64, 86, 112, 200),
                width: (1.0 * scale).max(1.0),
            }),
            shadow: None,
            antialias: true,
        });
        true
    } else {
        false
    };

    if drew_bg {
        obs.hit_targets.push(HitTarget {
            id: format!("panel:{}", panel.id),
            widget_id: panel.id.clone(),
            rect: round_rect(rect),
            interactive: false,
            enabled: true,
            kind: HitTargetKind::Panel,
        });
    }

    let mut inner = Rect::new(
        rect.x + pad,
        rect.y + pad,
        (rect.w - pad * 2.0).max(1.0),
        (rect.h - pad * 2.0).max(1.0),
    );

    // Optional session controls bar stays pinned at top of bottom panel (`A7`, `A11`, `G-60`)
    let mut session_bar_consumed = 0.0f32;
    if !session_btns.is_empty()
        || (include_session_controls
            && ctx
                .opts
                .session_status_text
                .as_deref()
                .is_some_and(|s| !s.is_empty()))
    {
        let bar_h = draw_session_bar(&session_btns, inner.x, inner.y, inner.w, ctx, dl, obs);
        session_bar_consumed = bar_h + gap;
        inner.y += session_bar_consumed;
        inner.h = (inner.h - session_bar_consumed).max(1.0);
    }

    // Bottom document scroll viewport (`A11`, `G-50`): clip & translate when content overflows 87% height
    let body_content_h = (content_h - session_bar_consumed).max(0.0);
    let scrollable = ctx.is_bottom_doc && body_content_h > inner.h + 1.0;
    let max_scroll_y = if scrollable {
        (body_content_h - inner.h).max(0.0)
    } else {
        0.0
    };
    let clamped_scroll_y = if scrollable {
        ctx.opts.bottom_scroll_y.clamp(0.0, max_scroll_y)
    } else {
        0.0
    };
    let scroll_vp = inner;
    if scrollable {
        let sb_gutter = 10.0 * scale;
        inner.w = (inner.w - sb_gutter).max(40.0);
        obs.bottom_scroll = Some(ObservedScrollRegion {
            viewport_rect: round_rect(scroll_vp),
            content_height: body_content_h,
            scroll_y: clamped_scroll_y,
            max_scroll_y,
            focus_spans: BTreeMap::new(),
        });
    }

    let cmd_start = dl.commands.len();
    let widget_start = obs.widgets.len();
    let hit_start = obs.hit_targets.len();
    let panel_start = obs.panels.len();

    // Place children inside content box
    let used_h = match panel.layout {
        PanelLayout::Column => layout_children_column(&visible_children, inner, gap, ctx, dl, obs),
        PanelLayout::Row => layout_children_row(
            &visible_children,
            inner,
            gap,
            panel.width.is_some(),
            ctx,
            dl,
            obs,
        ),
        PanelLayout::Wrap => layout_children_wrap(&visible_children, inner, gap, ctx, dl, obs),
        PanelLayout::Grid => {
            let cols = panel.columns.unwrap_or(2).max(1) as usize;
            layout_children_grid(&visible_children, inner, cols, gap, ctx, dl, obs)
        }
        PanelLayout::Stack => layout_children_stack(&visible_children, inner, ctx, dl, obs),
    };

    // Optional bottom document footer (fault + last_output)
    let mut footer_end_y = inner.y + used_h;
    if include_bottom_footer {
        let mut fy = inner.y + used_h + if used_h > 0.0 { gap } else { 0.0 };
        if let Some(ref fault) = ctx.opts.fault {
            let size = 13.0 * scale;
            let (_, fh) = ctx
                .measurer
                .measure_text(fault, "sans-serif", size, Some(inner.w));
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: "sans-serif".into(),
                text: fault.clone(),
                x: inner.x,
                y: fy + size * 0.65,
                size,
                weight: 500,
                color: Color::rgba(255, 130, 130, 255),
                align: TextAlign::Left,
                max_width: Some(inner.w),
                glyphs: Vec::new(),
            });
            fy += fh + gap;
            footer_end_y = fy;
        }
        if let Some(ref out_msg) = ctx.opts.last_output {
            let size = 12.0 * scale;
            let (_, oh) = ctx
                .measurer
                .measure_text(out_msg, "sans-serif", size, Some(inner.w));
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: "sans-serif".into(),
                text: out_msg.clone(),
                x: inner.x,
                y: fy + size * 0.65,
                size,
                weight: 400,
                color: Color::rgba(156, 166, 180, 255),
                align: TextAlign::Left,
                max_width: Some(inner.w),
                glyphs: Vec::new(),
            });
            footer_end_y = fy + oh;
        }
    }

    if scrollable {
        // Recompute exact content height from actual laid-out children & footer
        let actual_content_h = (footer_end_y - inner.y).max(body_content_h);
        let actual_max_scroll = (actual_content_h - scroll_vp.h).max(0.0);
        let eff_scroll = ctx.opts.bottom_scroll_y.clamp(0.0, actual_max_scroll);

        // Record content-space spans & focus commands for ALL interactive targets before clipping
        // offscreen pointer hit rects so keyboard Tab/Arrows + scroll_bottom_to_focus work (`G-60`).
        let mut focus_spans: BTreeMap<String, [f32; 2]> = BTreeMap::new();
        for ht in &obs.hit_targets[hit_start..] {
            if ht.interactive && ht.enabled {
                let rel_top = (ht.rect[1] - scroll_vp.y).max(0.0);
                let rel_bot = (ht.rect[1] + ht.rect[3] - scroll_vp.y).max(rel_top);
                focus_spans.insert(ht.id.clone(), [rel_top, rel_bot]);
                match &ht.kind {
                    HitTargetKind::Button { command } => {
                        obs.focus_commands.insert(ht.id.clone(), command.clone());
                    }
                    HitTargetKind::Choice {
                        choice_id, node_id, ..
                    } => {
                        obs.focus_commands.insert(
                            ht.id.clone(),
                            RuntimeCommand::Choose {
                                node: node_id.clone(),
                                choice: choice_id.clone(),
                            },
                        );
                    }
                    HitTargetKind::SessionControl { command, action } => {
                        obs.focus_commands.insert(
                            ht.id.clone(),
                            command.clone().unwrap_or_else(|| RuntimeCommand::Host {
                                action: action.clone(),
                            }),
                        );
                    }
                    _ => {}
                }
            }
        }

        obs.bottom_scroll = Some(ObservedScrollRegion {
            viewport_rect: round_rect(scroll_vp),
            content_height: actual_content_h,
            scroll_y: eff_scroll,
            max_scroll_y: actual_max_scroll,
            focus_spans,
        });

        let body_cmds: Vec<DisplayCmd> = dl.commands.drain(cmd_start..).collect();
        if scroll_vp.w > 0.5 && scroll_vp.h > 0.5 {
            let translated = if eff_scroll > 0.001 {
                vec![DisplayCmd::Group {
                    matrix: Affine2D::translate(0.0, -eff_scroll),
                    children: body_cmds,
                }]
            } else {
                body_cmds
            };
            dl.push(DisplayCmd::Clip {
                shape: shape_rect(scroll_vp, 0.0),
                rule: axiom_ui_core::FillRule::EvenOdd,
                children: translated,
            });

            // Draw scrollbar track & thumb — clamp minimum thumb height safely for very short
            // windows (`1280×1`..`1280×87`) so `.clamp(min, max)` NEVER panics (`G-62`).
            let track_w = (6.0 * scale).min(scroll_vp.w);
            let track_x = scroll_vp.right() - track_w;
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(Rect::new(track_x, scroll_vp.y, track_w, scroll_vp.h), 3.0),
                fill: Some(PaintFill::Solid(Color::rgba(255, 255, 255, 24))),
                stroke: None,
                shadow: None,
                antialias: true,
            });
            let min_thumb = (22.0 * scale).min(scroll_vp.h);
            let thumb_h = (scroll_vp.h * (scroll_vp.h / actual_content_h.max(1.0)))
                .clamp(min_thumb, scroll_vp.h);
            let frac = if actual_max_scroll > 0.001 {
                (eff_scroll / actual_max_scroll).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let thumb_y = scroll_vp.y + frac * (scroll_vp.h - thumb_h);
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(Rect::new(track_x, thumb_y, track_w, thumb_h), 3.0),
                fill: Some(PaintFill::Solid(Color::rgba(160, 180, 210, 190))),
                stroke: None,
                shadow: None,
                antialias: true,
            });
        }

        // Shift observed widgets, panels & hit targets by `-eff_scroll` and clip hit targets to viewport
        if eff_scroll > 0.001 {
            for w in &mut obs.widgets[widget_start..] {
                w.rect[1] = (w.rect[1] - eff_scroll).round();
                if let Some(ref mut cr) = w.content_rect {
                    cr[1] = (cr[1] - eff_scroll).round();
                }
            }
            for p in &mut obs.panels[panel_start..] {
                p.rect[1] = (p.rect[1] - eff_scroll).round();
            }
        }
        let vp_top = scroll_vp.y;
        let vp_bot = scroll_vp.bottom();
        let mut kept_hits = Vec::with_capacity(obs.hit_targets.len() - hit_start);
        for mut ht in obs.hit_targets.drain(hit_start..) {
            ht.rect[1] = (ht.rect[1] - eff_scroll).round();
            if let HitTargetKind::Slider {
                ref mut track_rect, ..
            } = ht.kind
            {
                track_rect[1] = (track_rect[1] - eff_scroll).round();
            }
            let r_top = ht.rect[1].max(vp_top);
            let r_bot = (ht.rect[1] + ht.rect[3]).min(vp_bot);
            if r_bot > r_top + 0.5 {
                ht.rect[1] = r_top.round();
                ht.rect[3] = (r_bot - r_top).round();
                kept_hits.push(ht);
            }
        }
        obs.hit_targets.extend(kept_hits);
    }

    Some(rect)
}

fn is_vertical_progress(ch: &str, ctx: &LowerCtx<'_>) -> bool {
    matches!(
        ctx.widget_map.get(ch),
        Some(Widget::Progress { vertical: true, .. })
    )
}

fn layout_children_column(
    visible_children: &[&str],
    inner: Rect,
    gap: f32,
    ctx: &LowerCtx<'_>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) -> f32 {
    let mut cy = inner.y;
    let mut i = 0usize;
    while i < visible_children.len() {
        // Group consecutive vertical progress bars side-by-side (`bound_ui.rs:783-797`)
        if is_vertical_progress(visible_children[i], ctx) {
            let start = i;
            while i < visible_children.len() && is_vertical_progress(visible_children[i], ctx) {
                i += 1;
            }
            if i - start > 1 {
                let mut cx = inner.x;
                let mut row_h = 0.0f32;
                for &ch in &visible_children[start..i] {
                    let (cw, ch_h) = measure_child(ch, inner.w, true, ctx);
                    if cx > inner.x && (cx - inner.x) + cw > inner.w {
                        cx = inner.x;
                        cy += row_h + gap;
                        row_h = 0.0;
                    }
                    let r = Rect::new(cx, cy, cw, ch_h);
                    draw_child(ch, r, r, ctx, dl, obs);
                    cx += cw + gap;
                    row_h = row_h.max(ch_h);
                }
                cy += row_h + gap;
                continue;
            }
            i = start;
        }
        let ch = visible_children[i];
        let (cw, ch_h) = measure_child(ch, inner.w, false, ctx);
        let slot_w = match ctx.widget_map.get(ch) {
            Some(Widget::Text { .. } | Widget::Button { .. }) => cw.min(inner.w),
            _ => inner.w,
        };
        let slot_rect = Rect::new(inner.x, cy, slot_w, ch_h);
        let content_rect = Rect::new(inner.x, cy, cw.min(inner.w), ch_h);
        draw_child(ch, slot_rect, content_rect, ctx, dl, obs);
        cy += ch_h + gap;
        i += 1;
    }
    (cy - inner.y
        - if visible_children.is_empty() {
            0.0
        } else {
            gap
        })
    .max(0.0)
}

fn layout_children_row(
    visible_children: &[&str],
    inner: Rect,
    gap: f32,
    fixed_width: bool,
    ctx: &LowerCtx<'_>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) -> f32 {
    let mut cx = inner.x;
    let count = visible_children.len().max(1);
    let equal_w = ((inner.w - gap * (count - 1) as f32) / count as f32).max(24.0);
    let mut max_h = 0.0f32;
    for &ch in visible_children {
        let (cw, ch_h) = measure_child(ch, equal_w, true, ctx);
        let w = if fixed_width {
            equal_w
        } else {
            cw.min(inner.w)
        };
        let r = Rect::new(cx, inner.y, w, ch_h);
        let cr = Rect::new(cx, inner.y, cw.min(w), ch_h);
        draw_child(ch, r, cr, ctx, dl, obs);
        cx += w + gap;
        max_h = max_h.max(ch_h);
    }
    max_h
}

/// Horizontal wrapping layout matching `bound_ui.rs`'s `Flow::Wrap` (`A1`, `G-40`):
/// - `TextStyle::Banner` starts a fresh row
/// - `TextStyle::Value` adds `10.0 * scale` horizontal breathing space
/// - `Choices` breaks before and after itself
fn layout_children_wrap(
    visible_children: &[&str],
    inner: Rect,
    gap: f32,
    ctx: &LowerCtx<'_>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) -> f32 {
    let scale = ctx.scale;
    let mut cx = inner.x;
    let mut cy = inner.y;
    let mut row_h = 0.0f32;

    for &ch in visible_children {
        let w_opt = ctx.widget_map.get(ch).copied();
        let style_preset = w_opt.and_then(|w| ctx.doc.styles.get(w.id())).copied();
        let is_choices = matches!(w_opt, Some(Widget::Choices { .. }));
        let is_banner = matches!(style_preset, Some(TextStyle::Banner));
        let is_value = matches!(style_preset, Some(TextStyle::Value));

        if (is_choices || is_banner) && cx > inner.x {
            cx = inner.x;
            cy += row_h + gap;
            row_h = 0.0;
        }

        let (cw, ch_h) = measure_child(ch, inner.w, true, ctx);
        let item_w = if is_choices { inner.w } else { cw.min(inner.w) };
        if cx > inner.x && (cx - inner.x) + item_w > inner.w + 0.5 {
            cx = inner.x;
            cy += row_h + gap;
            row_h = 0.0;
        }

        let r = Rect::new(cx, cy, item_w, ch_h);
        let cr = Rect::new(cx, cy, cw.min(item_w), ch_h);
        draw_child(ch, r, cr, ctx, dl, obs);

        row_h = row_h.max(ch_h);
        if is_choices {
            cx = inner.x;
            cy += row_h + gap;
            row_h = 0.0;
        } else {
            let extra = if is_value { 10.0 * scale } else { 0.0 };
            cx += item_w + gap + extra;
        }
    }

    (cy - inner.y + row_h).max(0.0)
}

fn layout_children_grid(
    visible_children: &[&str],
    inner: Rect,
    cols: usize,
    gap: f32,
    ctx: &LowerCtx<'_>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) -> f32 {
    let cell_w =
        ((inner.w - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(64.0 * ctx.scale);
    let mut row_y = inner.y;
    for chunk in visible_children.chunks(cols) {
        let mut row_h = 0.0f32;
        let mut sizes = Vec::with_capacity(chunk.len());
        for &ch in chunk {
            let sz = measure_child(ch, cell_w, true, ctx);
            row_h = row_h.max(sz.1);
            sizes.push(sz);
        }
        for (col_idx, &ch) in chunk.iter().enumerate() {
            let cx = inner.x + col_idx as f32 * (cell_w + gap);
            let slot_rect = Rect::new(cx, row_y, cell_w, sizes[col_idx].1.max(row_h));
            let content_rect = Rect::new(cx, row_y, sizes[col_idx].0.min(cell_w), sizes[col_idx].1);
            draw_child(ch, slot_rect, content_rect, ctx, dl, obs);
        }
        row_y += row_h + gap;
    }
    (row_y
        - inner.y
        - if visible_children.is_empty() {
            0.0
        } else {
            gap
        })
    .max(0.0)
}

fn layout_children_stack(
    visible_children: &[&str],
    inner: Rect,
    ctx: &LowerCtx<'_>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) -> f32 {
    let mut max_h = 0.0f32;
    for &ch in visible_children {
        let (cw, ch_h) = measure_child(ch, inner.w, false, ctx);
        let r = Rect::new(inner.x, inner.y, cw.min(inner.w), ch_h);
        draw_child(ch, r, r, ctx, dl, obs);
        max_h = max_h.max(ch_h);
    }
    max_h
}

fn draw_child(
    ch: &str,
    rect: Rect,
    content_rect: Rect,
    ctx: &LowerCtx<'_>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) {
    if let Some(sub) = ctx.panel_map.get(ch) {
        let Some(r) =
            layout_and_draw_panel(sub, Some(rect), None, false, false, false, ctx, dl, obs)
        else {
            return;
        };
        let parent_id = ctx
            .doc
            .panels
            .iter()
            .find(|p| p.children.iter().any(|c| c == &sub.id))
            .map(|p| p.id.clone());
        if !ctx.is_bottom_doc {
            obs.panels.push(ObservedPanel {
                id: sub.id.clone(),
                parent: parent_id,
                rect: round_rect(r),
            });
        }
    } else if let Some(w) = ctx.widget_map.get(ch) {
        let ov = ctx.widget_override(w.id());
        let needs_layer = ov.alpha < 0.999;
        let needs_xform =
            (ov.scale - 1.0).abs() > 1e-4 || ov.offset[0].abs() > 1e-4 || ov.offset[1].abs() > 1e-4;

        if needs_layer || needs_xform {
            let mut sub_dl = DisplayList::new(ctx.viewport[0], ctx.viewport[1], dl.color_profile);
            draw_widget(w, rect, ctx, &mut sub_dl, obs);
            let mut cmds = sub_dl.commands;
            if needs_xform && !cmds.is_empty() {
                let s = ov.scale.max(0.0);
                let cx = rect.x + rect.w * 0.5;
                let cy = rect.y + rect.h * 0.5;
                let mat = Affine2D::translate(
                    cx + ov.offset[0] * ctx.scale,
                    cy + ov.offset[1] * ctx.scale,
                )
                .compose(Affine2D::scale(s, s))
                .compose(Affine2D::translate(-cx, -cy));
                cmds = vec![DisplayCmd::Group {
                    matrix: mat,
                    children: cmds,
                }];
            }
            if needs_layer && !cmds.is_empty() {
                cmds = vec![DisplayCmd::Layer {
                    // Omit tight layout bounds so translated/sliding fading widgets are never clipped (`G-63`).
                    bounds: None,
                    opacity: ov.alpha.clamp(0.0, 1.0),
                    blend: BlendMode::SourceOver,
                    mask: None,
                    filters: Vec::new(),
                    children: cmds,
                }];
            }
            dl.commands.extend(cmds);
        } else {
            draw_widget(w, rect, ctx, dl, obs);
        }

        if !ctx.is_bottom_doc {
            let parent_id = ctx
                .doc
                .panels
                .iter()
                .find(|p| p.children.iter().any(|c| c == w.id()))
                .map(|p| p.id.clone());
            obs.widgets.push(ObservedWidget {
                id: w.id().to_string(),
                panel: parent_id,
                rect: round_rect(rect),
                content_rect: Some(round_rect(content_rect)),
            });
        }
    }
}

#[derive(Clone, Copy, Default)]
struct ButtonDrawState {
    enabled: bool,
    hovered: bool,
    pressed: bool,
    focused: bool,
    selected: bool,
}

fn draw_widget(
    widget: &Widget,
    rect: Rect,
    ctx: &LowerCtx<'_>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) {
    let scale = ctx.scale;
    let class_name = ctx.doc.classes.get(widget.id()).map(String::as_str);
    let enabled = ctx.widget_enabled(widget);

    match widget {
        Widget::Text { id, binding, .. } => {
            let ov = ctx.widget_override(id);
            let text = resolve_text_binding_ex(
                ctx.doc,
                ctx.snapshot,
                binding,
                ov.number_override,
                ctx.opts.pre_localized_text,
                ctx.opts.strict_locale_fallback,
            );
            if text.is_empty() {
                return;
            }
            let tc = class_name.and_then(|c| ctx.doc.theme.as_ref().and_then(|t| t.text.get(c)));
            let style_preset = ctx.doc.styles.get(id);
            let size = tc
                .and_then(|t| t.size)
                .unwrap_or_else(|| preset_font_size(style_preset, binding))
                * scale;
            let color = tc
                .and_then(|t| t.color)
                .map(rgba_color)
                .unwrap_or_else(|| preset_text_color(style_preset));
            let font_family = tc
                .and_then(|t| t.font.as_deref())
                .unwrap_or("sans-serif")
                .to_string();
            let weight = if style_preset.is_some_and(preset_is_strong) {
                700
            } else {
                500
            };
            let baseline_y = rect.y + size * 0.65;
            if let Some(shadow) = tc.and_then(|t| t.shadow) {
                dl.push(DisplayCmd::DrawGlyphRun {
                    font_family: font_family.clone(),
                    text: text.clone(),
                    x: rect.x + 2.0 * scale,
                    y: baseline_y + 2.0 * scale,
                    size,
                    weight,
                    color: rgba_color(shadow),
                    align: TextAlign::Left,
                    max_width: Some(rect.w.max(size)),
                    glyphs: Vec::new(),
                });
            }
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family,
                text,
                x: rect.x,
                y: baseline_y,
                size,
                weight,
                color,
                align: TextAlign::Left,
                max_width: Some(rect.w.max(size)),
                glyphs: Vec::new(),
            });
        }
        Widget::Button {
            id, text, command, ..
        } => {
            let label = ctx.loc(text);
            let state = ButtonDrawState {
                enabled,
                hovered: enabled && ctx.opts.hovered.as_deref() == Some(id.as_str()),
                pressed: enabled && ctx.opts.pressed.as_deref() == Some(id.as_str()),
                focused: enabled && ctx.opts.focused.as_deref() == Some(id.as_str()),
                selected: ctx.opts.selected.contains(id),
            };
            draw_button_visual_state(rect, &label, class_name, state, ctx, dl);
            if (ctx.in_modal || !ctx.modal_blocked) && enabled {
                obs.focus_order.push(id.clone());
            }
            obs.hit_targets.push(HitTarget {
                id: id.clone(),
                widget_id: id.clone(),
                rect: round_rect(rect),
                interactive: true,
                enabled,
                kind: HitTargetKind::Button {
                    command: command.clone(),
                },
            });
        }
        Widget::Choices { id } => {
            let gap = 6.0 * scale;
            let n = ctx.snapshot.choices.len();
            if n == 0 {
                return;
            }
            let btn_h = ((rect.h - gap * (n - 1) as f32) / n as f32).max(32.0 * scale);
            for (i, (choice_id, ctext)) in ctx.snapshot.choices.iter().enumerate() {
                let label = if ctx.opts.pre_localized_text {
                    ctext.clone()
                } else {
                    ctx.loc(ctext)
                };
                let brect = Rect::new(rect.x, rect.y + i as f32 * (btn_h + gap), rect.w, btn_h);
                let target_id = format!("choice:{id}:{i}");
                let state = ButtonDrawState {
                    enabled,
                    hovered: enabled && ctx.opts.hovered.as_deref() == Some(target_id.as_str()),
                    pressed: enabled && ctx.opts.pressed.as_deref() == Some(target_id.as_str()),
                    focused: enabled && ctx.opts.focused.as_deref() == Some(target_id.as_str()),
                    selected: ctx.opts.selected.contains(&target_id),
                };
                draw_button_visual_state(brect, &label, class_name, state, ctx, dl);
                if (ctx.in_modal || !ctx.modal_blocked) && enabled {
                    obs.focus_order.push(target_id.clone());
                }
                obs.hit_targets.push(HitTarget {
                    id: target_id,
                    widget_id: id.clone(),
                    rect: round_rect(brect),
                    interactive: true,
                    enabled,
                    kind: HitTargetKind::Choice {
                        index: i,
                        choice_id: choice_id.clone(),
                        node_id: ctx.snapshot.active_node.clone(),
                    },
                });
            }
        }
        Widget::Image { image, .. } => {
            if let Some(tex) = ctx.textures.get(image) {
                dl.push(DisplayCmd::DrawImage {
                    texture: tex.handle,
                    src_rect: Rect::new(0.0, 0.0, tex.width, tex.height),
                    dst_rect: rect,
                    tint: Color::WHITE,
                    nine_slice: None,
                });
            } else {
                dl.push(DisplayCmd::DrawGeometry {
                    shape: shape_rect(rect, 4.0 * scale),
                    fill: Some(PaintFill::Solid(Color::rgba(34, 46, 62, 240))),
                    stroke: Some(StrokeStyle {
                        color: Color::rgba(86, 128, 160, 220),
                        width: 1.0,
                    }),
                    shadow: None,
                    antialias: true,
                });
            }
        }
        Widget::Progress {
            id,
            variable,
            max,
            vertical,
            marks,
            flash,
            label,
            ..
        } => {
            let pc =
                class_name.and_then(|c| ctx.doc.theme.as_ref().and_then(|t| t.progress.get(c)));
            let ov = ctx.widget_override(id);
            let val = ov.number_override.unwrap_or_else(|| {
                ctx.snapshot
                    .variables
                    .get(variable)
                    .and_then(Scalar::as_f64)
                    .unwrap_or(0.0)
            });
            let frac_f64 = if *max > 0.0 {
                (val / *max).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let frac = frac_f64 as f32;
            let track_col = pc
                .and_then(|p| p.track)
                .map(rgba_color)
                .unwrap_or_else(|| Color::rgba(26, 34, 46, 235));
            let base_fill = pc
                .and_then(|p| p.fill)
                .map(rgba_color)
                .unwrap_or_else(|| Color::rgba(78, 198, 178, 255));
            let mark_col = pc
                .and_then(|p| p.mark)
                .map(rgba_color)
                .unwrap_or(Color::WHITE);
            let corner = pc.and_then(|p| p.corner).unwrap_or(4.0) * scale;

            // ProgressFlash triggers when `fraction >= flash.at` (`A5`, `G-24`, `bound_ui.rs:997-1015`)
            let flash_state = flash.filter(|f| frac_f64 >= f.at).map(|f| {
                let pulse =
                    ((ctx.opts.time_s * f.hz * std::f64::consts::TAU).cos() * 0.5 + 0.5) as f32;
                let mix = |ch: u8| {
                    (f32::from(ch) + (255.0 - f32::from(ch)) * (0.25 + 0.60 * pulse))
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                (
                    Color::rgba(
                        mix(base_fill.r),
                        mix(base_fill.g),
                        mix(base_fill.b),
                        base_fill.a,
                    ),
                    pulse,
                )
            });
            let fill_col = flash_state.map(|(c, _)| c).unwrap_or(base_fill);

            let mut bar_rect = rect;
            if let Some(lbl_key) = label {
                let lbl_txt = ctx.loc(lbl_key);
                let lsize = 13.0 * scale;
                let lbl_col = flash_state
                    .map(|(c, _)| c)
                    .unwrap_or_else(|| Color::rgba(220, 228, 238, 255));
                dl.push(DisplayCmd::DrawGlyphRun {
                    font_family: "sans-serif".into(),
                    text: lbl_txt,
                    x: rect.x,
                    y: rect.y + lsize * 0.65,
                    size: lsize,
                    weight: 600,
                    color: lbl_col,
                    align: TextAlign::Left,
                    max_width: Some(rect.w.max(lsize)),
                    glyphs: Vec::new(),
                });
                let lh = (lsize * 1.35).ceil();
                bar_rect.y += lh + 2.0 * scale;
                bar_rect.h = (bar_rect.h - lh - 2.0 * scale).max(6.0 * scale);
            }

            // Legacy styled progress shows `value / max` (`bound_ui.rs:1024-1034`)
            if let Some(style_preset) = ctx.doc.styles.get(id) {
                let is_int = matches!(ctx.snapshot.variables.get(variable), Some(Scalar::Int(_)));
                let txt = format!(
                    "{} / {}",
                    format_rolled(val, is_int),
                    format_rolled(*max, is_int)
                );
                let sz = preset_font_size(
                    Some(style_preset),
                    &TextBinding::Variable {
                        id: variable.clone(),
                    },
                ) * scale;
                dl.push(DisplayCmd::DrawGlyphRun {
                    font_family: "sans-serif".into(),
                    text: txt,
                    x: bar_rect.x,
                    y: bar_rect.y + sz * 0.65,
                    size: sz,
                    weight: if preset_is_strong(style_preset) {
                        700
                    } else {
                        500
                    },
                    color: preset_text_color(Some(style_preset)),
                    align: TextAlign::Left,
                    max_width: Some(bar_rect.w.max(sz)),
                    glyphs: Vec::new(),
                });
                let lh = (sz * 1.35).ceil();
                bar_rect.y += lh + 2.0 * scale;
                bar_rect.h = (bar_rect.h - lh - 2.0 * scale).max(6.0 * scale);
            }

            // Outer pulsing glow stroke when flashing
            if let Some((fcol, pulse)) = flash_state {
                let exp = (2.5 + 1.8 * pulse) * scale;
                let glow_rect = Rect::new(
                    bar_rect.x - exp,
                    bar_rect.y - exp,
                    bar_rect.w + exp * 2.0,
                    bar_rect.h + exp * 2.0,
                );
                let ga = ((120.0 + 115.0 * pulse).round().clamp(0.0, 255.0)) as u8;
                dl.push(DisplayCmd::DrawGeometry {
                    shape: shape_rect(glow_rect, corner + exp * 0.5),
                    fill: None,
                    stroke: Some(StrokeStyle {
                        color: Color::rgba(fcol.r, fcol.g, fcol.b, ga),
                        width: (2.0 * scale).max(1.5),
                    }),
                    shadow: None,
                    antialias: true,
                });
            }

            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(bar_rect, corner),
                fill: Some(PaintFill::Solid(track_col)),
                stroke: Some(StrokeStyle {
                    color: Color::rgba(72, 92, 114, 180),
                    width: 1.0,
                }),
                shadow: None,
                antialias: true,
            });
            let fill_rect = if *vertical {
                let fh = bar_rect.h * frac;
                Rect::new(bar_rect.x, bar_rect.y + (bar_rect.h - fh), bar_rect.w, fh)
            } else {
                Rect::new(bar_rect.x, bar_rect.y, bar_rect.w * frac, bar_rect.h)
            };
            if fill_rect.w > 0.5 && fill_rect.h > 0.5 {
                dl.push(DisplayCmd::DrawGeometry {
                    shape: shape_rect(fill_rect, corner),
                    fill: Some(PaintFill::Solid(fill_col)),
                    stroke: None,
                    shadow: None,
                    antialias: true,
                });
            }
            for &m in marks {
                let m = m.clamp(0.0, 1.0);
                if *vertical {
                    let my = bar_rect.y + bar_rect.h * (1.0 - m);
                    dl.push(DisplayCmd::DrawLine {
                        x1: bar_rect.x,
                        y1: my,
                        x2: bar_rect.x + bar_rect.w,
                        y2: my,
                        stroke: StrokeStyle {
                            color: mark_col,
                            width: 1.5,
                        },
                    });
                } else {
                    let mx = bar_rect.x + bar_rect.w * m;
                    dl.push(DisplayCmd::DrawLine {
                        x1: mx,
                        y1: bar_rect.y,
                        x2: mx,
                        y2: bar_rect.y + bar_rect.h,
                        stroke: StrokeStyle {
                            color: mark_col,
                            width: 1.5,
                        },
                    });
                }
            }
            if let Some(frame_id) = pc.and_then(|p| p.frame.as_deref()) {
                draw_theme_frame(frame_id, bar_rect, ctx.doc, ctx.textures, scale, dl);
            }
            if pc.and_then(|p| p.value).unwrap_or(true) {
                let pct_text = format!("{}%", (frac * 100.0).round() as i32);
                dl.push(DisplayCmd::DrawGlyphRun {
                    font_family: "sans-serif".into(),
                    text: pct_text,
                    x: bar_rect.x + bar_rect.w * 0.5,
                    y: bar_rect.y + bar_rect.h * 0.5,
                    size: (12.0 * scale).max(10.0),
                    weight: 600,
                    color: Color::WHITE,
                    align: TextAlign::Center,
                    max_width: Some(bar_rect.w),
                    glyphs: Vec::new(),
                });
            }
        }
        Widget::Slider {
            id,
            text,
            min,
            max,
            step,
            variable,
            value,
            ..
        } => {
            let is_int = variable
                .as_ref()
                .and_then(|v| ctx.snapshot.variables.get(v))
                .is_some_and(|s| matches!(s, Scalar::Int(_)));
            let current = ctx
                .snapshot
                .slider_values
                .get(id)
                .copied()
                .or_else(|| {
                    variable
                        .as_ref()
                        .and_then(|v| ctx.snapshot.variables.get(v))
                        .and_then(Scalar::as_f64)
                })
                .or(*value)
                .unwrap_or(*min);
            let frac = if max > min {
                ((current - min) / (max - min)).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let label = format!("{}: {}", ctx.loc(text), format_rolled(current, is_int));
            let label_col = if enabled {
                Color::rgba(226, 232, 240, 255)
            } else {
                Color::rgba(130, 140, 152, 200)
            };
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: "sans-serif".into(),
                text: label,
                x: rect.x,
                y: rect.y + 8.5 * scale,
                size: 13.0 * scale,
                weight: 500,
                color: label_col,
                align: TextAlign::Left,
                max_width: Some(rect.w),
                glyphs: Vec::new(),
            });
            let track_y = rect.y + 22.0 * scale;
            let track_h = 8.0 * scale;
            let track_rect = Rect::new(rect.x, track_y, rect.w, track_h);
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(track_rect, 4.0 * scale),
                fill: Some(PaintFill::Solid(Color::rgba(36, 44, 58, 255))),
                stroke: None,
                shadow: None,
                antialias: true,
            });
            let fill_w = rect.w * frac;
            let active_col = if enabled {
                Color::rgba(94, 184, 244, 255)
            } else {
                Color::rgba(82, 102, 122, 210)
            };
            if fill_w > 0.5 {
                dl.push(DisplayCmd::DrawGeometry {
                    shape: shape_rect(Rect::new(rect.x, track_y, fill_w, track_h), 4.0 * scale),
                    fill: Some(PaintFill::Solid(active_col)),
                    stroke: None,
                    shadow: None,
                    antialias: true,
                });
            }
            dl.push(DisplayCmd::DrawGeometry {
                shape: Shape::Circle {
                    x: rect.x + rect.w * frac,
                    y: track_y + track_h * 0.5,
                    r: 6.0 * scale,
                },
                fill: Some(PaintFill::Solid(if enabled {
                    Color::WHITE
                } else {
                    Color::rgba(170, 178, 188, 220)
                })),
                stroke: Some(StrokeStyle {
                    color: if enabled && ctx.opts.focused.as_deref() == Some(id.as_str()) {
                        Color::rgba(112, 200, 255, 255)
                    } else {
                        Color::rgba(24, 32, 44, 255)
                    },
                    width: if enabled && ctx.opts.focused.as_deref() == Some(id.as_str()) {
                        2.5
                    } else {
                        1.5
                    },
                }),
                shadow: None,
                antialias: true,
            });
            if (ctx.in_modal || !ctx.modal_blocked) && enabled {
                obs.focus_order.push(id.clone());
            }
            obs.hit_targets.push(HitTarget {
                id: id.clone(),
                widget_id: id.clone(),
                rect: round_rect(rect),
                interactive: true,
                enabled,
                kind: HitTargetKind::Slider {
                    track_rect: round_rect(track_rect),
                    min: *min,
                    max: *max,
                    step: *step,
                    integer: is_int,
                },
            });
        }
    }
}

fn draw_button_visual_state(
    rect: Rect,
    label: &str,
    class_name: Option<&str>,
    state: ButtonDrawState,
    ctx: &LowerCtx<'_>,
    dl: &mut DisplayList,
) {
    let scale = ctx.scale;
    let bc = class_name.and_then(|c| ctx.doc.theme.as_ref().and_then(|t| t.button.get(c)));
    if let Some(bc) = bc {
        // Match `bound_ui::themed_button`: focused themed buttons render with the `hover` look (`A3`).
        let look: ButtonLook = if !state.enabled {
            bc.disabled.over(&bc.normal)
        } else if state.pressed {
            bc.pressed.over(&bc.normal)
        } else if state.hovered || state.focused {
            bc.hover.over(&bc.normal)
        } else {
            bc.normal.clone()
        };
        if let Some(fill) = look.fill {
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(rect, 6.0 * scale),
                fill: Some(PaintFill::Solid(rgba_color(fill))),
                stroke: None,
                shadow: None,
                antialias: true,
            });
        }
        if let Some(frame_id) = &look.frame {
            draw_theme_frame(frame_id, rect, ctx.doc, ctx.textures, scale, dl);
        } else if look.fill.is_none() {
            draw_default_button_bg(rect, state, scale, dl);
        }
        if state.selected {
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(rect, 6.0 * scale),
                fill: None,
                stroke: Some(StrokeStyle {
                    color: FOCUS_COLOR,
                    width: (2.0 * scale).max(1.5),
                }),
                shadow: None,
                antialias: true,
            });
        }
        let size = bc.size.unwrap_or(DEFAULT_BUTTON_FONT_SIZE) * scale;
        let font_family = bc.font.as_deref().unwrap_or("sans-serif").to_string();
        let text_col = look.text.map(rgba_color).unwrap_or_else(|| {
            if state.enabled {
                Color::rgba(242, 236, 224, 255)
            } else {
                Color::rgba(148, 152, 160, 200)
            }
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family,
            text: label.to_string(),
            x: rect.x + rect.w * 0.5,
            y: rect.y + rect.h * 0.5,
            size,
            weight: 600,
            color: text_col,
            align: TextAlign::Center,
            max_width: Some((rect.w - 12.0 * scale).max(8.0)),
            glyphs: Vec::new(),
        });
    } else {
        draw_default_button_bg(rect, state, scale, dl);
        if state.focused {
            let exp = 2.0 * scale;
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(
                    Rect::new(
                        rect.x - exp,
                        rect.y - exp,
                        rect.w + exp * 2.0,
                        rect.h + exp * 2.0,
                    ),
                    6.0 * scale,
                ),
                fill: None,
                stroke: Some(StrokeStyle {
                    color: FOCUS_COLOR,
                    width: (2.0 * scale).max(1.5),
                }),
                shadow: None,
                antialias: true,
            });
        }
        let size = DEFAULT_BUTTON_FONT_SIZE * scale;
        let text_col = if !state.enabled {
            Color::rgba(138, 146, 158, 195)
        } else if state.selected {
            Color::WHITE
        } else {
            Color::rgba(242, 236, 224, 255)
        };
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: label.to_string(),
            x: rect.x + rect.w * 0.5,
            y: rect.y + rect.h * 0.5,
            size,
            weight: 600,
            color: text_col,
            align: TextAlign::Center,
            max_width: Some((rect.w - 12.0 * scale).max(8.0)),
            glyphs: Vec::new(),
        });
    }
}

fn draw_default_button_bg(rect: Rect, state: ButtonDrawState, scale: f32, dl: &mut DisplayList) {
    let (fill, stroke) = if !state.enabled {
        (Color::rgba(26, 30, 38, 185), Color::rgba(66, 74, 88, 160))
    } else if state.pressed {
        (
            Color::rgba(52, 84, 128, 245),
            Color::rgba(148, 196, 245, 255),
        )
    } else if state.selected {
        (
            Color::rgba(46, 92, 144, 245),
            Color::rgba(134, 194, 255, 255),
        )
    } else if state.hovered {
        (
            Color::rgba(48, 62, 86, 245),
            Color::rgba(134, 174, 224, 250),
        )
    } else {
        (
            Color::rgba(34, 44, 62, 235),
            Color::rgba(102, 134, 174, 230),
        )
    };
    dl.push(DisplayCmd::DrawGeometry {
        shape: shape_rect(rect, 6.0 * scale),
        fill: Some(PaintFill::Solid(fill)),
        stroke: Some(StrokeStyle {
            color: stroke,
            width: (1.2 * scale).max(1.0),
        }),
        shadow: None,
        antialias: true,
    });
}

fn draw_theme_frame(
    frame_id: &str,
    rect: Rect,
    doc: &UiDocument,
    textures: &BTreeMap<String, UploadedTextureInfo>,
    scale: f32,
    dl: &mut DisplayList,
) {
    if let Some(frame) = doc.theme.as_ref().and_then(|t| t.frames.get(frame_id)) {
        if let Some(tex) = textures.get(&frame.image) {
            let center = match frame.center {
                FrameCenter::Stretch => NineSliceCenter::Stretch,
                FrameCenter::Tile => NineSliceCenter::Tile,
                FrameCenter::Hidden => NineSliceCenter::Hidden,
            };
            dl.push(DisplayCmd::DrawImage {
                texture: tex.handle,
                src_rect: Rect::new(0.0, 0.0, tex.width, tex.height),
                dst_rect: rect,
                tint: Color::WHITE,
                nine_slice: Some(NineSlice {
                    margins: frame.slice,
                    center,
                }),
            });
            return;
        }
    }
    dl.push(DisplayCmd::DrawGeometry {
        shape: shape_rect(rect, 7.0 * scale),
        fill: Some(PaintFill::Solid(Color::rgba(20, 26, 38, 228))),
        stroke: Some(StrokeStyle {
            color: Color::rgba(198, 166, 108, 235),
            width: (2.0 * scale).max(1.5),
        }),
        shadow: None,
        antialias: true,
    });
}

fn measure_panel_content(
    panel: &UiPanel,
    visible: &[&str],
    max_w: f32,
    gap: f32,
    ctx: &LowerCtx<'_>,
) -> (f32, f32) {
    if visible.is_empty() {
        return (0.0, 0.0);
    }
    let scale = ctx.scale;
    match panel.layout {
        PanelLayout::Column => {
            let mut w = 0.0f32;
            let mut h = 0.0f32;
            let mut i = 0usize;
            let mut rows_drawn = 0usize;
            while i < visible.len() {
                if is_vertical_progress(visible[i], ctx) {
                    let start = i;
                    while i < visible.len() && is_vertical_progress(visible[i], ctx) {
                        i += 1;
                    }
                    if i - start > 1 {
                        let mut rw = 0.0f32;
                        let mut rh = 0.0f32;
                        for &ch in &visible[start..i] {
                            let (cw, ch_h) = measure_child(ch, max_w, true, ctx);
                            if rw > 0.0 && rw + gap + cw > max_w {
                                w = w.max(rw);
                                h += rh + if rows_drawn > 0 { gap } else { 0.0 };
                                rows_drawn += 1;
                                rw = cw;
                                rh = ch_h;
                            } else {
                                rw = if rw > 0.0 { rw + gap + cw } else { cw };
                                rh = rh.max(ch_h);
                            }
                        }
                        w = w.max(rw);
                        h += rh + if rows_drawn > 0 { gap } else { 0.0 };
                        rows_drawn += 1;
                        continue;
                    }
                    i = start;
                }
                let (cw, ch_h) = measure_child(visible[i], max_w, false, ctx);
                w = w.max(cw);
                h += ch_h + if rows_drawn > 0 { gap } else { 0.0 };
                rows_drawn += 1;
                i += 1;
            }
            (w, h)
        }
        PanelLayout::Row => {
            let mut w = 0.0f32;
            let mut h = 0.0f32;
            for (i, &ch) in visible.iter().enumerate() {
                let (cw, ch_h) = measure_child(ch, max_w, true, ctx);
                w += cw;
                if i + 1 < visible.len() {
                    w += gap;
                }
                h = h.max(ch_h);
            }
            (w, h)
        }
        PanelLayout::Wrap => {
            let mut line_w = 0.0f32;
            let mut line_h = 0.0f32;
            let mut max_line_w = 0.0f32;
            let mut total_h = 0.0f32;
            let mut lines = 0usize;
            for &ch in visible {
                let w_opt = ctx.widget_map.get(ch).copied();
                let style_preset = w_opt.and_then(|w| ctx.doc.styles.get(w.id())).copied();
                let is_choices = matches!(w_opt, Some(Widget::Choices { .. }));
                let is_banner = matches!(style_preset, Some(TextStyle::Banner));
                let is_value = matches!(style_preset, Some(TextStyle::Value));

                if (is_choices || is_banner) && line_w > 0.0 {
                    max_line_w = max_line_w.max(line_w);
                    total_h += line_h + if lines > 0 { gap } else { 0.0 };
                    lines += 1;
                    line_w = 0.0;
                    line_h = 0.0;
                }
                let (cw, ch_h) = measure_child(ch, max_w, true, ctx);
                let item_w = if is_choices { max_w } else { cw.min(max_w) };
                let need = if line_w > 0.0 {
                    line_w + gap + item_w
                } else {
                    item_w
                };
                if line_w > 0.0 && need > max_w + 0.5 {
                    max_line_w = max_line_w.max(line_w);
                    total_h += line_h + if lines > 0 { gap } else { 0.0 };
                    lines += 1;
                    line_w = item_w;
                    line_h = ch_h;
                } else {
                    line_w = need;
                    line_h = line_h.max(ch_h);
                }
                if is_choices {
                    max_line_w = max_line_w.max(line_w);
                    total_h += line_h + if lines > 0 { gap } else { 0.0 };
                    lines += 1;
                    line_w = 0.0;
                    line_h = 0.0;
                } else if is_value {
                    line_w += 10.0 * scale;
                }
            }
            if line_w > 0.0 || line_h > 0.0 {
                max_line_w = max_line_w.max(line_w);
                total_h += line_h + if lines > 0 { gap } else { 0.0 };
            }
            (max_line_w.min(max_w), total_h)
        }
        PanelLayout::Grid => {
            let cols = panel.columns.unwrap_or(2).max(1) as usize;
            let cell_w = (96.0 * scale).min(max_w / cols as f32).max(76.0 * scale);
            let mut total_h = 0.0f32;
            let rows = visible.len().div_ceil(cols);
            for (r, chunk) in visible.chunks(cols).enumerate() {
                let mut rh = 0.0f32;
                for &ch in chunk {
                    let (_, ch_h) = measure_child(ch, cell_w, true, ctx);
                    rh = rh.max(ch_h);
                }
                total_h += rh;
                if r + 1 < rows {
                    total_h += gap;
                }
            }
            let total_w = cols as f32 * cell_w + (cols.saturating_sub(1)) as f32 * gap;
            (total_w, total_h)
        }
        PanelLayout::Stack => {
            let mut w = 0.0f32;
            let mut h = 0.0f32;
            for &ch in visible {
                let (cw, ch_h) = measure_child(ch, max_w, false, ctx);
                w = w.max(cw);
                h = h.max(ch_h);
            }
            (w, h)
        }
    }
}

fn measure_child(ch: &str, max_w: f32, compact: bool, ctx: &LowerCtx<'_>) -> (f32, f32) {
    let scale = ctx.scale;
    if let Some(sub) = ctx.panel_map.get(ch) {
        let pad = sub
            .style
            .as_deref()
            .and_then(|s| ctx.doc.theme.as_ref().and_then(|t| t.panel.get(s)))
            .and_then(|s| s.padding)
            .unwrap_or(0.0)
            * scale;
        let gap = sub.gap.unwrap_or(6.0) * scale;
        let sub_visible: Vec<&str> = sub
            .children
            .iter()
            .map(String::as_str)
            .filter(|c| {
                if let Some(sp) = ctx.panel_map.get(*c) {
                    !ctx.opts.hide_empty_panels || ctx.panel_has_visible_content(sp, 0)
                } else {
                    ctx.widget_map
                        .get(*c)
                        .is_some_and(|w| ctx.widget_visible(w))
                }
            })
            .collect();
        let (mw, mh) =
            measure_panel_content(sub, &sub_visible, (max_w - pad * 2.0).max(24.0), gap, ctx);
        let w = sub
            .width
            .map(|l| l.resolve(ctx.ref_size[0]) * scale)
            .unwrap_or(mw + pad * 2.0);
        let h = sub
            .height
            .map(|l| l.resolve(ctx.ref_size[1]) * scale)
            .unwrap_or(mh + pad * 2.0);
        return (w, h);
    }
    if let Some(w) = ctx.widget_map.get(ch) {
        let cls = ctx.doc.classes.get(w.id()).map(String::as_str);
        return match w {
            Widget::Text { id, binding, .. } => {
                let ov = ctx.widget_override(id);
                let text = resolve_text_binding_ex(
                    ctx.doc,
                    ctx.snapshot,
                    binding,
                    ov.number_override,
                    ctx.opts.pre_localized_text,
                    ctx.opts.strict_locale_fallback,
                );
                let tc = cls.and_then(|c| ctx.doc.theme.as_ref().and_then(|t| t.text.get(c)));
                let size = tc
                    .and_then(|t| t.size)
                    .unwrap_or_else(|| preset_font_size(ctx.doc.styles.get(id), binding))
                    * scale;
                let font_family = tc.and_then(|t| t.font.as_deref()).unwrap_or("sans-serif");
                let weight = if ctx.doc.styles.get(id).is_some_and(preset_is_strong) {
                    700
                } else {
                    500
                };
                let (tw, th) = ctx.measurer.measure_text_weighted(
                    &text,
                    font_family,
                    size,
                    weight,
                    Some(max_w.max(size)),
                );
                (tw.min(max_w).max(size * 0.5), th.max(size * 1.32))
            }
            Widget::Button { text, .. } => {
                let label = ctx.loc(text);
                let bc = cls.and_then(|c| ctx.doc.theme.as_ref().and_then(|t| t.button.get(c)));
                let size = bc.and_then(|b| b.size).unwrap_or(14.0) * scale;
                let pad = bc.and_then(|b| b.padding).unwrap_or(8.0) * scale;
                let font_family = bc.and_then(|b| b.font.as_deref()).unwrap_or("sans-serif");
                let (tw, th) =
                    ctx.measurer
                        .measure_text_weighted(&label, font_family, size, 600, None);
                let min_w = if compact { 0.0 } else { 220.0 * scale };
                let bw = (tw + pad * 2.4).max(min_w).min(max_w);
                let bh = (th + pad * 1.5).max(32.0 * scale);
                (bw, bh)
            }
            Widget::Choices { .. } => {
                let n = ctx.snapshot.choices.len();
                let h = if n == 0 {
                    0.0
                } else {
                    n as f32 * 38.0 * scale + (n - 1) as f32 * 6.0 * scale
                };
                (max_w.min(900.0 * scale), h)
            }
            Widget::Image { image, .. } => {
                if let Some(tex) = ctx.textures.get(image) {
                    let max_img_w = max_w.min(900.0 * scale);
                    let max_img_h = 170.0 * scale;
                    let s = (max_img_w / tex.width.max(1.0))
                        .min(max_img_h / tex.height.max(1.0))
                        .min(1.0);
                    (tex.width * s, tex.height * s)
                } else {
                    (max_w.min(240.0 * scale), 120.0 * scale)
                }
            }
            Widget::Progress {
                id,
                vertical,
                label,
                ..
            } => {
                let pc = cls.and_then(|c| ctx.doc.theme.as_ref().and_then(|t| t.progress.get(c)));
                let h = pc.and_then(|p| p.height).unwrap_or(18.0) * scale;
                let len = pc.and_then(|p| p.length).unwrap_or(120.0) * scale;
                let mut extra_h = 0.0f32;
                if label.is_some() {
                    extra_h += (13.0 * scale * 1.35).ceil() + 2.0 * scale;
                }
                if let Some(st) = ctx.doc.styles.get(id) {
                    let sz =
                        preset_font_size(Some(st), &TextBinding::Key { id: String::new() }) * scale;
                    extra_h += (sz * 1.35).ceil() + 2.0 * scale;
                }
                if *vertical {
                    (h.max(24.0 * scale), len + extra_h)
                } else {
                    let bar_w = if compact { len.min(max_w) } else { max_w };
                    (bar_w, h + extra_h)
                }
            }
            Widget::Slider { .. } => (
                if compact {
                    (220.0 * scale).min(max_w)
                } else {
                    max_w
                },
                36.0 * scale,
            ),
        };
    }
    (0.0, 0.0)
}

fn anchor_rect_with_inset(
    anchor: Region,
    offset: [f32; 2],
    size: [f32; 2],
    vp: [f32; 2],
    inset: Insets,
) -> Rect {
    let x = match anchor {
        Region::TopLeft | Region::Left | Region::BottomLeft => inset.left + offset[0],
        Region::Top | Region::Center | Region::Bottom => (vp[0] - size[0]) * 0.5 + offset[0],
        Region::TopRight | Region::Right | Region::BottomRight => {
            vp[0] - inset.right - size[0] + offset[0]
        }
    };
    let y = match anchor {
        Region::TopLeft | Region::Top | Region::TopRight => inset.top + offset[1],
        Region::Left | Region::Center | Region::Right => (vp[1] - size[1]) * 0.5 + offset[1],
        Region::BottomLeft | Region::Bottom | Region::BottomRight => {
            vp[1] - inset.bottom - size[1] + offset[1]
        }
    };
    Rect::new(x, y, size[0], size[1])
}

/// Region defaults matching `bound_ui.rs:688-700` (`A1`, `G-40`): `(offset, max_width, layout)`.
fn region_spec(reg: Region) -> ([f32; 2], f32, PanelLayout) {
    match reg {
        Region::TopLeft => ([12.0, 10.0], 300.0, PanelLayout::Column),
        Region::Top => ([0.0, 10.0], 760.0, PanelLayout::Wrap),
        Region::TopRight => ([-12.0, 10.0], 340.0, PanelLayout::Column),
        Region::Left => ([12.0, 0.0], 240.0, PanelLayout::Wrap),
        Region::Center => ([0.0, 0.0], 560.0, PanelLayout::Column),
        Region::Right => ([-12.0, 0.0], 240.0, PanelLayout::Wrap),
        Region::BottomLeft => ([12.0, -12.0], 340.0, PanelLayout::Column),
        Region::Bottom => ([0.0, -12.0], 900.0, PanelLayout::Wrap),
        Region::BottomRight => ([-12.0, -12.0], 420.0, PanelLayout::Column),
    }
}

fn region_name(r: Region) -> &'static str {
    match r {
        Region::TopLeft => "top_left",
        Region::Top => "top",
        Region::TopRight => "top_right",
        Region::Left => "left",
        Region::Center => "center",
        Region::Right => "right",
        Region::BottomLeft => "bottom_left",
        Region::Bottom => "bottom",
        Region::BottomRight => "bottom_right",
    }
}

fn preset_font_size(style: Option<&TextStyle>, binding: &TextBinding) -> f32 {
    match style {
        Some(TextStyle::Title) => 24.0,
        Some(TextStyle::Heading) => 17.0,
        Some(TextStyle::Banner) => 20.0,
        Some(TextStyle::Value) => 20.0,
        Some(TextStyle::Label) => 13.0,
        Some(TextStyle::Muted) => 13.0,
        None if matches!(binding, TextBinding::Speaker {}) => 22.0,
        None => 18.0,
    }
}

fn preset_is_strong(style: &TextStyle) -> bool {
    matches!(
        style,
        TextStyle::Title | TextStyle::Heading | TextStyle::Banner | TextStyle::Value
    )
}

fn preset_text_color(style: Option<&TextStyle>) -> Color {
    match style {
        Some(TextStyle::Title) => Color::rgba(255, 214, 102, 255),
        Some(TextStyle::Heading) => Color::rgba(102, 245, 205, 255),
        Some(TextStyle::Banner) => Color::rgba(255, 118, 84, 255),
        Some(TextStyle::Value) => Color::WHITE,
        Some(TextStyle::Label) => Color::rgba(158, 176, 182, 255),
        Some(TextStyle::Muted) => Color::rgba(130, 142, 148, 255),
        None => Color::rgba(236, 238, 244, 255),
    }
}

fn rgba_color(c: [u8; 4]) -> Color {
    Color::rgba(c[0], c[1], c[2], c[3])
}

fn shape_rect(r: Rect, radius: f32) -> Shape {
    Shape::Rect {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
        radius,
    }
}

fn compute_layout_diagnostics(
    obs: &mut LayoutObservation,
    doc: &UiDocument,
    child_panels: &BTreeSet<&str>,
) {
    let vp = obs.screen;
    let mut push_diag = |diag: UiLayoutDiagnostic| {
        if obs.diagnostics.len() < MAX_LAYOUT_DIAGNOSTICS {
            obs.diagnostics.push(diag);
        }
    };

    // 1. Check ALL regions (excluding bottom document), panels, AND widgets for ui_offscreen (`bound_ui.rs:1725`)
    let mut named: Vec<(String, [f32; 4])> = Vec::new();
    for r in &obs.regions {
        if r.region != "document" {
            named.push((format!("region:{}", r.region), r.rect));
        }
    }
    for p in &obs.panels {
        named.push((format!("panel:{}", p.id), p.rect));
    }
    for w in &obs.widgets {
        named.push((format!("widget:{}", w.id), w.rect));
    }
    for (name, r) in &named {
        if r[0] < -0.5 || r[1] < -0.5 || r[0] + r[2] > vp[0] + 0.5 || r[1] + r[3] > vp[1] + 0.5 {
            push_diag(UiLayoutDiagnostic::UiOffscreen {
                id: name.clone(),
                rect: *r,
            });
        }
    }

    let overlap_area = |a: [f32; 4], b: [f32; 4]| {
        let ox = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
        let oy = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
        ox > 0.0 && oy > 0.0 && (ox * oy) > 1.0
    };

    // 2. Widgets against widgets (excluding siblings inside one PanelLayout::Stack panel — `bound_ui.rs:1735`)
    let parent_panel = |wid: &str| {
        doc.panels
            .iter()
            .find(|p| p.children.iter().any(|c| c == wid))
    };
    let widgets_snapshot = obs.widgets.clone();
    for a in 0..widgets_snapshot.len() {
        for b in (a + 1)..widgets_snapshot.len() {
            let wa = &widgets_snapshot[a];
            let wb = &widgets_snapshot[b];
            let stacked = parent_panel(&wa.id).is_some_and(|p| {
                p.layout == PanelLayout::Stack && p.children.iter().any(|c| c == &wb.id)
            });
            if !stacked && overlap_area(wa.rect, wb.rect) {
                push_diag(UiLayoutDiagnostic::UiOverlap {
                    ids: [format!("widget:{}", wa.id), format!("widget:{}", wb.id)],
                });
            }
        }
    }

    // 3. Root panels and regions against each other (`bound_ui.rs:1749`)
    let roots: Vec<(String, [f32; 4])> = obs
        .regions
        .iter()
        .filter(|r| r.region != "document")
        .map(|r| (format!("region:{}", r.region), r.rect))
        .chain(
            obs.panels
                .iter()
                .filter(|p| !child_panels.contains(p.id.as_str()))
                .map(|p| (format!("panel:{}", p.id), p.rect)),
        )
        .collect();
    for i in 0..roots.len() {
        for j in (i + 1)..roots.len() {
            if overlap_area(roots[i].1, roots[j].1) {
                push_diag(UiLayoutDiagnostic::UiOverlap {
                    ids: [roots[i].0.clone(), roots[j].0.clone()],
                });
            }
        }
    }
}
