//! Production Standard Interactive Widget Library (`M8.2`).
//!
//! Every control implements `axiom_ui_core::WidgetPaintProvider` and plugs directly into
//! `UnifiedUiEngine` via `register_standard_widgets(&mut WidgetPaintRegistry)` — ZERO widget-name
//! switches in `axiom-ui-core` or `axiom-ui-render`.
//!
//! Included standard widgets (28 registered kinds):
//! - Actions & Toggles: `Button`, `Checkbox`, `Toggle`, `RadioButton`
//! - Inputs & Values: `Slider`, `Input`, `TextArea`, `ComboBox`, `ListBox`, `ColorPicker`, `FilePicker`
//! - Data Views: `ScrollView`, `Scroll`, `TreeView`, `TableView`, `Table`, `TreeTable`, `PropertyGrid`
//! - Chrome & Overlays: `MenuBar`, `Menu`, `ContextMenu`, `Dock`, `TabGroup`, `Tabs`, `Splitter`, `Dialog`, `Modal`, `Popup`, `Toolbar`, `StatusBar`
//! - Feedback & Visualization: `Progress`, `Badge`, `Divider`, `Chart`, `Donut`

use axiom_ui_core::{
    fixed_visible_range, ActionRef, Color, DisplayCmd, DropShadow, FileDialogRequest, FillRule,
    GradientStop, HeuristicTextMeasurer, Length, LinearGradient, PaintFill, PointerButton, Rect,
    Shape, StrokeStyle, TextAlign, TextMeasurer, TypedValue, UiKeyEvent, WidgetEventCtx,
    WidgetPaintCtx, WidgetPaintProvider, WidgetPaintRegistry,
};
use indexmap::IndexMap;
use std::borrow::Cow;
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

static FALLBACK_MEASURER: HeuristicTextMeasurer = HeuristicTextMeasurer;

/// Register the complete standard desktop/game/HMI widget catalog on a `WidgetPaintRegistry` (`M8.2`).
pub fn register_standard_widgets(reg: &mut WidgetPaintRegistry) {
    reg.register("Button", Arc::new(ButtonWidget));
    reg.register("Checkbox", Arc::new(CheckboxWidget { as_switch: false }));
    reg.register("Toggle", Arc::new(CheckboxWidget { as_switch: true }));
    reg.register("RadioButton", Arc::new(RadioButtonWidget));
    reg.register("Slider", Arc::new(SliderWidget));
    reg.register("Input", Arc::new(InputWidget));
    reg.register("TextArea", Arc::new(TextAreaWidget));
    reg.register("ComboBox", Arc::new(ComboBoxWidget));
    reg.register("ListBox", Arc::new(ListBoxWidget));
    reg.register("ScrollView", Arc::new(ScrollViewWidget));
    reg.register("Scroll", Arc::new(ScrollViewWidget));
    reg.register("TreeView", Arc::new(TreeViewWidget));
    reg.register("TableView", Arc::new(TableViewWidget));
    reg.register("Table", Arc::new(TableViewWidget));
    reg.register("TreeTable", Arc::new(TableViewWidget));
    reg.register("PropertyGrid", Arc::new(PropertyGridWidget));
    reg.register("MenuBar", Arc::new(MenuBarWidget));
    reg.register("Menu", Arc::new(ContextMenuWidget));
    reg.register("ContextMenu", Arc::new(ContextMenuWidget));
    reg.register("Dock", Arc::new(TabGroupWidget));
    reg.register("TabGroup", Arc::new(TabGroupWidget));
    reg.register("Tabs", Arc::new(TabGroupWidget));
    reg.register("Splitter", Arc::new(SplitterWidget));
    reg.register("Dialog", Arc::new(DialogWidget { modal_scrim: true }));
    reg.register("Modal", Arc::new(DialogWidget { modal_scrim: true }));
    reg.register("Popup", Arc::new(DialogWidget { modal_scrim: false }));
    reg.register("Toolbar", Arc::new(ChromeBarWidget { is_status: false }));
    reg.register("StatusBar", Arc::new(ChromeBarWidget { is_status: true }));
    reg.register("Progress", Arc::new(ProgressWidget));
    reg.register("Badge", Arc::new(BadgeWidget));
    reg.register("Divider", Arc::new(DividerWidget));
    reg.register("ColorPicker", Arc::new(ColorPickerWidget));
    reg.register("FilePicker", Arc::new(FilePickerWidget));
    reg.register("Chart", Arc::new(ChartWidget));
    reg.register("Donut", Arc::new(DonutWidget));
}

// ============================================================================
// Theme Palette & Property Helpers
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
struct WidgetPalette {
    bg: Color,
    surface: Color,
    surface_alt: Color,
    surface_hover: Color,
    surface_pressed: Color,
    input_bg: Color,
    border: Color,
    border_strong: Color,
    accent: Color,
    accent_hover: Color,
    accent_pressed: Color,
    text: Color,
    text_muted: Color,
    success: Color,
    warning: Color,
    danger: Color,
}

impl WidgetPalette {
    fn for_theme(theme: &str) -> Self {
        match theme {
            "Classic" => Self {
                bg: Color::rgb(242, 244, 248),
                surface: Color::rgb(255, 255, 255),
                surface_alt: Color::rgb(235, 239, 245),
                surface_hover: Color::rgb(228, 236, 248),
                surface_pressed: Color::rgb(210, 224, 242),
                input_bg: Color::rgb(255, 255, 255),
                border: Color::rgb(198, 206, 218),
                border_strong: Color::rgb(142, 156, 176),
                accent: Color::rgb(29, 108, 206),
                accent_hover: Color::rgb(44, 126, 226),
                accent_pressed: Color::rgb(20, 86, 172),
                text: Color::rgb(24, 30, 40),
                text_muted: Color::rgb(96, 108, 126),
                success: Color::rgb(34, 152, 92),
                warning: Color::rgb(212, 138, 24),
                danger: Color::rgb(208, 54, 60),
            },
            "Arcane" => Self {
                bg: Color::rgb(14, 12, 22),
                surface: Color::rgb(26, 22, 42),
                surface_alt: Color::rgb(35, 30, 56),
                surface_hover: Color::rgb(46, 39, 72),
                surface_pressed: Color::rgb(20, 17, 34),
                input_bg: Color::rgb(16, 14, 28),
                border: Color::rgb(112, 88, 52),
                border_strong: Color::rgb(186, 144, 68),
                accent: Color::rgb(218, 168, 72),
                accent_hover: Color::rgb(240, 192, 96),
                accent_pressed: Color::rgb(176, 132, 48),
                text: Color::rgb(244, 235, 214),
                text_muted: Color::rgb(164, 152, 184),
                success: Color::rgb(78, 196, 140),
                warning: Color::rgb(235, 168, 56),
                danger: Color::rgb(214, 62, 74),
            },
            "Graphic" => Self {
                bg: Color::rgb(15, 20, 26),
                surface: Color::rgb(24, 32, 42),
                surface_alt: Color::rgb(32, 42, 54),
                surface_hover: Color::rgb(40, 54, 68),
                surface_pressed: Color::rgb(18, 25, 33),
                input_bg: Color::rgb(14, 19, 25),
                border: Color::rgb(52, 68, 86),
                border_strong: Color::rgb(74, 98, 122),
                accent: Color::rgb(46, 196, 182),
                accent_hover: Color::rgb(72, 220, 206),
                accent_pressed: Color::rgb(32, 160, 148),
                text: Color::rgb(234, 242, 248),
                text_muted: Color::rgb(140, 162, 182),
                success: Color::rgb(52, 211, 153),
                warning: Color::rgb(245, 180, 56),
                danger: Color::rgb(238, 76, 86),
            },
            _ => Self {
                // Studio / Modern sleek dark desktop palette with stronger surface hierarchy (`M8.5`)
                bg: Color::rgb(16, 19, 25),
                surface: Color::rgb(28, 33, 42),
                surface_alt: Color::rgb(37, 43, 55),
                surface_hover: Color::rgb(47, 56, 72),
                surface_pressed: Color::rgb(22, 26, 34),
                input_bg: Color::rgb(13, 16, 22),
                border: Color::rgb(58, 68, 84),
                border_strong: Color::rgb(92, 108, 132),
                accent: Color::rgb(62, 136, 224),
                accent_hover: Color::rgb(88, 158, 242),
                accent_pressed: Color::rgb(44, 110, 192),
                text: Color::rgb(236, 240, 248),
                text_muted: Color::rgb(154, 166, 186),
                success: Color::rgb(58, 200, 132),
                warning: Color::rgb(238, 174, 54),
                danger: Color::rgb(228, 76, 86),
            },
        }
    }
}

fn prop_str<'a>(props: &'a IndexMap<String, TypedValue>, key: &str) -> Option<&'a str> {
    props.get(key).and_then(|v| match v {
        TypedValue::String(s) | TypedValue::Enum(s) => Some(s.as_str()),
        _ => None,
    })
}

fn prop_f32(props: &IndexMap<String, TypedValue>, key: &str) -> Option<f32> {
    props.get(key).and_then(|v| match v {
        TypedValue::Length(Length::Px(px)) => Some(*px),
        TypedValue::Float(f) => Some(*f as f32),
        TypedValue::Int(i) => Some(*i as f32),
        _ => None,
    })
}

fn prop_color(props: &IndexMap<String, TypedValue>, key: &str) -> Option<Color> {
    props.get(key).and_then(|v| match v {
        TypedValue::Color(c) => Some(*c),
        TypedValue::String(s) => Color::parse(s).ok(),
        _ => None,
    })
}

fn prop_bool(props: &IndexMap<String, TypedValue>, key: &str) -> Option<bool> {
    props.get(key).and_then(|v| match v {
        TypedValue::Bool(b) => Some(*b),
        _ => None,
    })
}

/// Zero-allocation list length helper (`M8.5`, avoids cloning 100k rows on wheel/paint).
fn prop_list_len(props: &IndexMap<String, TypedValue>, key: &str) -> usize {
    match props.get(key) {
        Some(TypedValue::List(items)) => items.len(),
        Some(TypedValue::String(s)) if !s.is_empty() => s.split('|').count(),
        _ => 0,
    }
}

/// Borrow a single list item by index without cloning the full list (`M8.5`).
fn prop_list_item_str<'a>(
    props: &'a IndexMap<String, TypedValue>,
    key: &str,
    idx: usize,
) -> Option<Cow<'a, str>> {
    match props.get(key) {
        Some(TypedValue::List(items)) => items.get(idx).map(|item| match item {
            TypedValue::String(s) | TypedValue::Enum(s) => Cow::Borrowed(s.as_str()),
            TypedValue::Int(i) => Cow::Owned(i.to_string()),
            TypedValue::Float(f) => Cow::Owned(format!("{f:.2}")),
            TypedValue::Bool(b) => Cow::Borrowed(if *b { "true" } else { "false" }),
            _ => Cow::Borrowed(""),
        }),
        Some(TypedValue::String(s)) if !s.is_empty() => {
            s.split('|').nth(idx).map(|p| Cow::Borrowed(p.trim()))
        }
        _ => None,
    }
}

fn prop_string_list(props: &IndexMap<String, TypedValue>, key: &str) -> Vec<String> {
    match props.get(key) {
        Some(TypedValue::List(items)) => items
            .iter()
            .map(|item| match item {
                TypedValue::String(s) | TypedValue::Enum(s) => s.clone(),
                TypedValue::Int(i) => i.to_string(),
                TypedValue::Float(f) => format!("{f:.2}"),
                TypedValue::Bool(b) => b.to_string(),
                _ => String::new(),
            })
            .collect(),
        Some(TypedValue::String(s)) if !s.is_empty() => {
            s.split('|').map(|p| p.trim().to_string()).collect()
        }
        _ => Vec::new(),
    }
}

fn prop_f32_list(props: &IndexMap<String, TypedValue>, key: &str) -> Vec<f32> {
    match props.get(key) {
        Some(TypedValue::List(items)) => items
            .iter()
            .filter_map(|i| i.as_f64().map(|v| v as f32))
            .collect(),
        Some(TypedValue::String(s)) if !s.is_empty() => s
            .split(['|', ','])
            .filter_map(|p| p.trim().parse::<f32>().ok())
            .collect(),
        _ => Vec::new(),
    }
}

fn brighten(c: Color, delta: i16) -> Color {
    Color::rgba(
        (c.r as i16 + delta).clamp(0, 255) as u8,
        (c.g as i16 + delta).clamp(0, 255) as u8,
        (c.b as i16 + delta).clamp(0, 255) as u8,
        c.a,
    )
}

fn with_alpha(c: Color, a: u8) -> Color {
    Color::rgba(c.r, c.g, c.b, a)
}

fn push_rect(
    out: &mut Vec<DisplayCmd>,
    r: Rect,
    radius: f32,
    fill: Option<PaintFill>,
    stroke: Option<StrokeStyle>,
    shadow: Option<DropShadow>,
) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    out.push(DisplayCmd::DrawGeometry {
        shape: Shape::Rect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: radius.max(0.0),
        },
        fill,
        stroke,
        shadow,
        antialias: true,
    });
}

#[allow(clippy::too_many_arguments)]
fn push_text(
    out: &mut Vec<DisplayCmd>,
    text: impl Into<String>,
    x: f32,
    y: f32,
    size: f32,
    weight: u16,
    color: Color,
    align: TextAlign,
    max_width: Option<f32>,
    font_family: &str,
) {
    let s = text.into();
    if s.is_empty() {
        return;
    }
    out.push(DisplayCmd::DrawGlyphRun {
        font_family: font_family.to_string(),
        text: s,
        x,
        y,
        size,
        weight,
        color,
        align,
        max_width,
        glyphs: Vec::new(),
    });
}

fn prop_label(props: &IndexMap<String, TypedValue>) -> &str {
    prop_str(props, "text")
        .or_else(|| prop_str(props, "label"))
        .unwrap_or("")
}

fn truncate_for_width_measured(
    s: &str,
    max_px: f32,
    font_size: f32,
    weight: u16,
    font_family: &str,
    measurer: &dyn TextMeasurer,
) -> String {
    if s.is_empty() || max_px <= 8.0 {
        return String::new();
    }
    let full_w = measurer.cursor_x_for_byte(s, s.len(), font_family, font_size, weight);
    if full_w <= max_px {
        return s.to_string();
    }
    let ellipsis = "…";
    let ell_w =
        measurer.cursor_x_for_byte(ellipsis, ellipsis.len(), font_family, font_size, weight);
    let avail = (max_px - ell_w).max(4.0);
    let mut cut = measurer.byte_offset_for_x(s, avail, font_family, font_size, weight);
    while cut > 0 && measurer.cursor_x_for_byte(s, cut, font_family, font_size, weight) > avail {
        cut -= 1;
        while cut > 0 && !s.is_char_boundary(cut) {
            cut -= 1;
        }
    }
    if cut == 0 {
        return ellipsis.to_string();
    }
    let mut out = s[..cut].trim_end().to_string();
    out.push_str(ellipsis);
    out
}

fn parse_widget_polygon(raw: &str, rect: Rect) -> Option<Shape> {
    let mut pts = Vec::new();
    for tok in raw.split_whitespace() {
        let (xs, ys) = tok.split_once(',')?;
        let x: f32 = xs.parse().ok()?;
        let y: f32 = ys.parse().ok()?;
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        pts.push([x, y]);
    }
    if pts.len() < 3 {
        return None;
    }
    let norm = pts
        .iter()
        .all(|[x, y]| (0.0..=1.0).contains(x) && (0.0..=1.0).contains(y));
    let world: Vec<[f32; 2]> = if norm {
        pts.into_iter()
            .map(|[nx, ny]| [rect.x + nx * rect.w, rect.y + ny * rect.h])
            .collect()
    } else {
        pts.into_iter()
            .map(|[lx, ly]| [rect.x + lx, rect.y + ly])
            .collect()
    };
    Some(Shape::polygon(world))
}

fn clamp_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn prev_grapheme(s: &str, idx: usize) -> usize {
    let idx = clamp_boundary(s, idx);
    s[..idx]
        .grapheme_indices(true)
        .next_back()
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn next_grapheme(s: &str, idx: usize) -> usize {
    let idx = clamp_boundary(s, idx);
    if idx >= s.len() {
        return s.len();
    }
    s[idx..]
        .graphemes(true)
        .next()
        .map(|g| idx + g.len())
        .unwrap_or(s.len())
}

// ============================================================================
// 1. Button
// ============================================================================

struct ButtonWidget;

impl WidgetPaintProvider for ButtonWidget {
    fn preferred_size(
        &self,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        let label = prop_str(props, "text").unwrap_or("Button");
        let size = prop_f32(props, "font").unwrap_or(13.0);
        let est_w = (label.chars().count() as f32 * size * 0.62 + 28.0).max(76.0);
        Some((est_w, 30.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("button")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "Button",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let radius = prop_f32(ctx.props, "radius").unwrap_or(5.0);
        let base_bg = prop_color(ctx.props, "background").unwrap_or(pal.surface_alt);
        let fill_col = if ctx.disabled {
            with_alpha(pal.surface, 150)
        } else if ctx.pressed {
            brighten(base_bg, -14)
        } else if ctx.hovered {
            brighten(base_bg, 14)
        } else {
            base_bg
        };
        let border_col = if ctx.focus_visible {
            pal.accent_hover
        } else {
            prop_color(ctx.props, "border")
                .or_else(|| prop_color(ctx.props, "border_color"))
                .unwrap_or(if ctx.hovered {
                    pal.border_strong
                } else {
                    pal.border
                })
        };
        let r = if ctx.pressed {
            Rect::new(ctx.rect.x, ctx.rect.y + 0.5, ctx.rect.w, ctx.rect.h)
        } else {
            ctx.rect
        };
        let fill = match ctx.props.get("background") {
            Some(TypedValue::Gradient(g)) => PaintFill::LinearGradient {
                rect: r,
                gradient: g.clone(),
            },
            _ => PaintFill::Solid(fill_col),
        };
        let shape = prop_str(ctx.props, "hit_polygon")
            .and_then(|raw| parse_widget_polygon(raw, r))
            .unwrap_or(Shape::Rect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                radius: radius.max(0.0),
            });
        out.push(DisplayCmd::DrawGeometry {
            shape,
            fill: Some(fill),
            stroke: Some(StrokeStyle {
                color: border_col,
                width: if ctx.focus_visible { 1.5 } else { 1.0 },
            }),
            shadow: None,
            antialias: true,
        });
        let label = prop_label(ctx.props);
        let size = prop_f32(ctx.props, "font").unwrap_or(13.0);
        let color = prop_color(ctx.props, "color").unwrap_or(if ctx.disabled {
            pal.text_muted
        } else {
            pal.text
        });
        let weight = prop_f32(ctx.props, "weight").unwrap_or(600.0) as u16;
        push_text(
            out,
            label,
            r.x + r.w * 0.5,
            r.y + r.h * 0.5,
            size,
            weight,
            color,
            TextAlign::Center,
            Some((r.w - 12.0).max(8.0)),
            prop_str(ctx.props, "font_family").unwrap_or("sans"),
        );
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        if button != PointerButton::Left {
            return false;
        }
        if kind == "pointerdown" {
            ctx.request_capture = Some(true);
            ctx.dirty_paint = true;
            return true;
        }
        if kind == "pointerup" {
            ctx.request_capture = Some(false);
            ctx.dirty_paint = true;
            if ctx.press_matched {
                ctx.emit_node_action();
                return true;
            }
            return true;
        }
        false
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        if key.key == "Enter" || key.key == "Space" {
            ctx.emit_node_action();
            ctx.dirty_paint = true;
            return true;
        }
        false
    }
}

// ============================================================================
// 2. Checkbox & Toggle Switch
// ============================================================================

struct CheckboxWidget {
    as_switch: bool,
}

impl CheckboxWidget {
    fn is_checked(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> bool {
        prop_bool(props, "value")
            .or_else(|| prop_bool(props, "checked"))
            .or_else(|| {
                state.get("value").and_then(|v| match v {
                    TypedValue::Bool(b) => Some(*b),
                    _ => None,
                })
            })
            .unwrap_or(false)
    }

    fn toggle(&self, ctx: &mut WidgetEventCtx<'_>) {
        let cur = Self::is_checked(ctx.props, ctx.state);
        let next = !cur;
        ctx.state.insert("value".into(), TypedValue::Bool(next));
        ctx.propose_bind_write(TypedValue::Bool(next));
        ctx.emit_node_action();
        ctx.dirty_paint = true;
    }
}

impl WidgetPaintProvider for CheckboxWidget {
    fn preferred_size(
        &self,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        let label = prop_label(props);
        let extra = if self.as_switch { 48.0 } else { 28.0 };
        let w = extra + label.chars().count() as f32 * 8.0 + 8.0;
        Some((w.max(extra), 26.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("check_box")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: if self.as_switch { "Toggle" } else { "Checkbox" },
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let checked = Self::is_checked(ctx.props, ctx.state);
        let label = prop_label(ctx.props);
        let size = prop_f32(ctx.props, "font").unwrap_or(13.0);
        let text_col = prop_color(ctx.props, "color").unwrap_or(pal.text);
        let cy = ctx.rect.y + ctx.rect.h * 0.5;

        if self.as_switch {
            let tw = 38.0;
            let th = 20.0;
            let track = Rect::new(ctx.rect.x, cy - th * 0.5, tw, th);
            let track_col = if checked {
                if ctx.hovered {
                    pal.accent_hover
                } else {
                    pal.accent
                }
            } else if ctx.hovered {
                pal.surface_hover
            } else {
                pal.surface_alt
            };
            push_rect(
                out,
                track,
                th * 0.5,
                Some(PaintFill::Solid(track_col)),
                Some(StrokeStyle {
                    color: if ctx.focus_visible {
                        pal.accent_hover
                    } else {
                        pal.border
                    },
                    width: 1.0,
                }),
                None,
            );
            let knob_x = if checked {
                track.x + tw - 10.0
            } else {
                track.x + 10.0
            };
            out.push(DisplayCmd::DrawGeometry {
                shape: Shape::circle(knob_x, cy, 7.5),
                fill: Some(PaintFill::Solid(Color::WHITE)),
                stroke: None,
                shadow: Some(DropShadow {
                    blur: 3.0,
                    color: Color::rgba(0, 0, 0, 90),
                    offset_x: 0.0,
                    offset_y: 1.0,
                }),
                antialias: true,
            });
            if !label.is_empty() {
                push_text(
                    out,
                    label,
                    track.right() + 10.0,
                    cy,
                    size,
                    400,
                    text_col,
                    TextAlign::Left,
                    Some((ctx.rect.w - tw - 12.0).max(8.0)),
                    "sans",
                );
            }
        } else {
            let bs = 18.0;
            let bx = Rect::new(ctx.rect.x, cy - bs * 0.5, bs, bs);
            push_rect(
                out,
                bx,
                4.0,
                Some(PaintFill::Solid(if checked {
                    pal.accent
                } else {
                    pal.input_bg
                })),
                Some(StrokeStyle {
                    color: if ctx.focus_visible || checked {
                        pal.accent_hover
                    } else {
                        pal.border_strong
                    },
                    width: if ctx.focus_visible { 1.5 } else { 1.0 },
                }),
                None,
            );
            if checked {
                out.push(DisplayCmd::DrawLine {
                    x1: bx.x + 4.0,
                    y1: bx.y + 9.5,
                    x2: bx.x + 7.5,
                    y2: bx.y + 13.5,
                    stroke: StrokeStyle {
                        color: Color::WHITE,
                        width: 2.0,
                    },
                });
                out.push(DisplayCmd::DrawLine {
                    x1: bx.x + 7.5,
                    y1: bx.y + 13.5,
                    x2: bx.x + 14.0,
                    y2: bx.y + 5.0,
                    stroke: StrokeStyle {
                        color: Color::WHITE,
                        width: 2.0,
                    },
                });
            }
            if !label.is_empty() {
                push_text(
                    out,
                    label,
                    bx.right() + 8.0,
                    cy,
                    size,
                    400,
                    text_col,
                    TextAlign::Left,
                    Some((ctx.rect.w - bs - 10.0).max(8.0)),
                    "sans",
                );
            }
        }
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerup" && ctx.press_matched {
            self.toggle(ctx);
            return true;
        }
        button == PointerButton::Left && kind == "pointerdown"
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        if key.key == "Space" || key.key == "Enter" {
            self.toggle(ctx);
            return true;
        }
        false
    }
}

// ============================================================================
// 3. RadioButton
// ============================================================================

struct RadioButtonWidget;

impl RadioButtonWidget {
    fn is_selected(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> bool {
        let label = prop_str(props, "text").unwrap_or("");
        if let Some(TypedValue::String(cur)) = props.get("value").or_else(|| state.get("value")) {
            return cur == label;
        }
        prop_bool(props, "selected")
            .or_else(|| prop_bool(props, "checked"))
            .unwrap_or(false)
    }
}

impl WidgetPaintProvider for RadioButtonWidget {
    fn preferred_size(
        &self,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        let label = prop_str(props, "text").unwrap_or("Option");
        Some((28.0 + label.chars().count() as f32 * 8.0, 26.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("check_box")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "RadioButton",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let selected = Self::is_selected(ctx.props, ctx.state);
        let cy = ctx.rect.y + ctx.rect.h * 0.5;
        let cx = ctx.rect.x + 9.0;
        out.push(DisplayCmd::DrawGeometry {
            shape: Shape::circle(cx, cy, 8.0),
            fill: Some(PaintFill::Solid(pal.input_bg)),
            stroke: Some(StrokeStyle {
                color: if selected || ctx.focus_visible {
                    pal.accent_hover
                } else {
                    pal.border_strong
                },
                width: 1.5,
            }),
            shadow: None,
            antialias: true,
        });
        if selected {
            out.push(DisplayCmd::DrawGeometry {
                shape: Shape::circle(cx, cy, 4.2),
                fill: Some(PaintFill::Solid(pal.accent)),
                stroke: None,
                shadow: None,
                antialias: true,
            });
        }
        let label = prop_str(ctx.props, "text").unwrap_or("");
        let size = prop_f32(ctx.props, "font").unwrap_or(13.0);
        push_text(
            out,
            label,
            cx + 16.0,
            cy,
            size,
            400,
            prop_color(ctx.props, "color").unwrap_or(pal.text),
            TextAlign::Left,
            Some((ctx.rect.w - 28.0).max(8.0)),
            "sans",
        );
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerup" && ctx.press_matched {
            let label = prop_str(ctx.props, "text")
                .unwrap_or("selected")
                .to_string();
            ctx.state
                .insert("value".into(), TypedValue::String(label.clone()));
            ctx.propose_bind_write(TypedValue::String(label));
            ctx.emit_node_action();
            ctx.dirty_paint = true;
            return true;
        }
        button == PointerButton::Left && kind == "pointerdown"
    }
}

// ============================================================================
// 4. Slider
// ============================================================================

struct SliderWidget;

impl SliderWidget {
    fn bounds_and_val(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> (f32, f32, f32, f32) {
        let min = prop_f32(props, "min").unwrap_or(0.0);
        let max = prop_f32(props, "max").unwrap_or(100.0);
        let step = prop_f32(props, "step").unwrap_or(0.0);
        let raw = state
            .get("value")
            .and_then(TypedValue::as_f64)
            .or_else(|| props.get("value").and_then(TypedValue::as_f64))
            .unwrap_or(min as f64) as f32;
        let lo = min.min(max);
        let hi = max.max(min + 1e-4);
        (lo, hi, step, raw.clamp(lo, hi))
    }

    fn set_from_x(&self, ctx: &mut WidgetEventCtx<'_>, x: f32) {
        let (lo, hi, step, _) = Self::bounds_and_val(ctx.props, ctx.state);
        let track_x = ctx.rect.x + 8.0;
        let track_w = (ctx.rect.w - 60.0).max(24.0);
        let t = ((x - track_x) / track_w).clamp(0.0, 1.0);
        let mut v = lo + (hi - lo) * t;
        if step > 0.0 {
            v = ((v - lo) / step).round() * step + lo;
        }
        v = v.clamp(lo, hi);
        ctx.state
            .insert("value".into(), TypedValue::Float(v as f64));
        ctx.propose_bind_write(TypedValue::Float(v as f64));
        ctx.dirty_paint = true;
    }
}

impl WidgetPaintProvider for SliderWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((200.0, 26.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("slider")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "Slider",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let (lo, hi, _, val) = Self::bounds_and_val(ctx.props, ctx.state);
        let frac = ((val - lo) / (hi - lo)).clamp(0.0, 1.0);
        let cy = ctx.rect.y + ctx.rect.h * 0.5;
        let track_x = ctx.rect.x + 8.0;
        let track_w = (ctx.rect.w - 60.0).max(24.0);
        let fill_w = (track_w * frac).max(0.0);

        push_rect(
            out,
            Rect::new(track_x, cy - 3.0, track_w, 6.0),
            3.0,
            Some(PaintFill::Solid(pal.input_bg)),
            Some(StrokeStyle {
                color: pal.border,
                width: 1.0,
            }),
            None,
        );
        if fill_w > 0.5 {
            push_rect(
                out,
                Rect::new(track_x, cy - 3.0, fill_w, 6.0),
                3.0,
                Some(PaintFill::Solid(if ctx.hovered {
                    pal.accent_hover
                } else {
                    pal.accent
                })),
                None,
                None,
            );
        }
        let thumb_x = track_x + fill_w;
        out.push(DisplayCmd::DrawGeometry {
            shape: Shape::circle(thumb_x, cy, if ctx.pressed { 8.0 } else { 7.0 }),
            fill: Some(PaintFill::Solid(Color::WHITE)),
            stroke: Some(StrokeStyle {
                color: if ctx.focus_visible || ctx.pressed {
                    pal.accent_hover
                } else {
                    pal.accent
                },
                width: 2.0,
            }),
            shadow: Some(DropShadow {
                blur: 4.0,
                color: Color::rgba(0, 0, 0, 110),
                offset_x: 0.0,
                offset_y: 1.0,
            }),
            antialias: true,
        });
        let readout = if (val - val.round()).abs() < 0.01 {
            format!("{}", val.round() as i64)
        } else {
            format!("{val:.1}")
        };
        push_text(
            out,
            readout,
            ctx.rect.right() - 4.0,
            cy,
            12.0,
            500,
            pal.text_muted,
            TextAlign::Right,
            Some(46.0),
            "monospace",
        );
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        _y: f32,
    ) -> bool {
        if button != PointerButton::Left && kind != "pointermove" {
            return false;
        }
        match kind {
            "pointerdown" => {
                ctx.request_capture = Some(true);
                self.set_from_x(ctx, x);
                true
            }
            "pointermove" if ctx.pressed => {
                self.set_from_x(ctx, x);
                true
            }
            "pointerup" => {
                ctx.request_capture = Some(false);
                ctx.emit_node_action();
                true
            }
            _ => false,
        }
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        let (lo, hi, step, val) = Self::bounds_and_val(ctx.props, ctx.state);
        let inc = if step > 0.0 { step } else { (hi - lo) * 0.05 };
        let next = match key.key.as_str() {
            "ArrowRight" | "ArrowUp" => Some((val + inc).clamp(lo, hi)),
            "ArrowLeft" | "ArrowDown" => Some((val - inc).clamp(lo, hi)),
            "Home" => Some(lo),
            "End" => Some(hi),
            _ => None,
        };
        if let Some(v) = next {
            ctx.state
                .insert("value".into(), TypedValue::Float(v as f64));
            ctx.propose_bind_write(TypedValue::Float(v as f64));
            ctx.emit_node_action();
            ctx.dirty_paint = true;
            return true;
        }
        false
    }
}

// ============================================================================
// 5. Input (Single-line Text Editor with Caret, Selection, Clipboard, Undo, IME)
// ============================================================================

struct InputWidget;

impl InputWidget {
    fn current_text(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> String {
        if let Some(TypedValue::String(pv)) = props.get("value") {
            let last_prop = state.get("__last_prop").and_then(|v| match v {
                TypedValue::String(s) => Some(s.as_str()),
                _ => None,
            });
            if last_prop != Some(pv.as_str()) {
                return pv.clone();
            }
        }
        if let Some(TypedValue::String(s)) = state.get("text") {
            return s.clone();
        }
        if let Some(TypedValue::String(s)) = props.get("value") {
            return s.clone();
        }
        prop_str(props, "text").unwrap_or("").to_string()
    }

    fn sync_from_props(ctx: &mut WidgetEventCtx<'_>) -> (String, usize, usize) {
        let prop_val = ctx.props.get("value").and_then(|v| match v {
            TypedValue::String(s) => Some(s.clone()),
            _ => None,
        });
        let last_prop = ctx.state.get("__last_prop").and_then(|v| match v {
            TypedValue::String(s) => Some(s.clone()),
            _ => None,
        });
        let mut text = Self::current_text(ctx.props, ctx.state);
        if let Some(pv) = prop_val {
            if last_prop.as_deref() != Some(pv.as_str()) {
                text = pv.clone();
                ctx.state
                    .insert("text".into(), TypedValue::String(pv.clone()));
                ctx.state
                    .insert("__last_prop".into(), TypedValue::String(pv));
            }
        }
        let caret = clamp_boundary(
            &text,
            ctx.state
                .get("caret")
                .and_then(TypedValue::as_f64)
                .map(|n| n as usize)
                .unwrap_or(text.len()),
        );
        let anchor = clamp_boundary(
            &text,
            ctx.state
                .get("sel_anchor")
                .and_then(TypedValue::as_f64)
                .map(|n| n as usize)
                .unwrap_or(caret),
        );
        (text, caret, anchor)
    }

    fn commit_text(
        ctx: &mut WidgetEventCtx<'_>,
        prev: &str,
        new_text: String,
        caret: usize,
        anchor: usize,
        push_undo: bool,
    ) {
        if push_undo && prev != new_text {
            let mut hist = match ctx.state.get("undo_stack") {
                Some(TypedValue::List(l)) => l.clone(),
                _ => Vec::new(),
            };
            hist.push(TypedValue::String(prev.to_string()));
            if hist.len() > 64 {
                hist.remove(0);
            }
            ctx.state
                .insert("undo_stack".into(), TypedValue::List(hist));
        }
        ctx.state
            .insert("text".into(), TypedValue::String(new_text.clone()));
        ctx.state
            .insert("__last_prop".into(), TypedValue::String(new_text.clone()));
        ctx.state
            .insert("caret".into(), TypedValue::Int(caret as i64));
        ctx.state
            .insert("sel_anchor".into(), TypedValue::Int(anchor as i64));
        if prev != new_text {
            ctx.propose_bind_write(TypedValue::String(new_text));
        }
        ctx.dirty_paint = true;
    }

    fn insert_at(ctx: &mut WidgetEventCtx<'_>, insert: &str) {
        let clean: String = insert.chars().filter(|&c| c != '\n' && c != '\r').collect();
        if clean.is_empty() {
            return;
        }
        let (mut text, caret, anchor) = Self::sync_from_props(ctx);
        let prev = text.clone();
        let (lo, hi) = (caret.min(anchor), caret.max(anchor));
        text.replace_range(lo..hi, &clean);
        let next_caret = lo + clean.len();
        Self::commit_text(ctx, &prev, text, next_caret, next_caret, true);
    }
}

impl WidgetPaintProvider for InputWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((220.0, 30.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("text_input")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("text")
    }

    fn ime_cursor_area(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Option<Rect> {
        let text = Self::current_text(props, state);
        let caret = clamp_boundary(
            &text,
            state
                .get("caret")
                .and_then(TypedValue::as_f64)
                .map(|n| n as usize)
                .unwrap_or(text.len()),
        );
        let cx = rect.x + 8.0 + text[..caret].chars().count() as f32 * 7.2;
        Some(Rect::new(
            cx.min(rect.right() - 4.0),
            rect.y + 4.0,
            2.0,
            rect.h - 8.0,
        ))
    }

    fn ime_cursor_area_measured(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        measurer: &dyn TextMeasurer,
    ) -> Option<Rect> {
        let text = Self::current_text(props, state);
        let caret = clamp_boundary(
            &text,
            state
                .get("caret")
                .and_then(TypedValue::as_f64)
                .map(|n| n as usize)
                .unwrap_or(text.len()),
        );
        let cx = rect.x + 8.0 + measurer.cursor_x_for_byte(&text, caret, "sans", 13.0, 400);
        Some(Rect::new(
            cx.min(rect.right() - 4.0),
            rect.y + 4.0,
            2.0,
            rect.h - 8.0,
        ))
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "Input",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let radius = prop_f32(ctx.props, "radius").unwrap_or(4.0);
        let bg = prop_color(ctx.props, "background").unwrap_or(pal.input_bg);
        let border = if ctx.focused {
            pal.accent_hover
        } else if ctx.hovered {
            pal.border_strong
        } else {
            prop_color(ctx.props, "border").unwrap_or(pal.border)
        };
        push_rect(
            out,
            ctx.rect,
            radius,
            Some(PaintFill::Solid(bg)),
            Some(StrokeStyle {
                color: border,
                width: if ctx.focused { 1.5 } else { 1.0 },
            }),
            None,
        );

        let text = Self::current_text(ctx.props, ctx.state);
        let placeholder = prop_str(ctx.props, "placeholder").unwrap_or("");
        let size = prop_f32(ctx.props, "font").unwrap_or(13.0);
        let fam = prop_str(ctx.props, "font_family").unwrap_or("sans");
        let caret = clamp_boundary(
            &text,
            ctx.state
                .get("caret")
                .and_then(TypedValue::as_f64)
                .map(|n| n as usize)
                .unwrap_or(text.len()),
        );
        let anchor = clamp_boundary(
            &text,
            ctx.state
                .get("sel_anchor")
                .and_then(TypedValue::as_f64)
                .map(|n| n as usize)
                .unwrap_or(caret),
        );

        let mut inner = Vec::new();
        let baseline_y = ctx.rect.y + ctx.rect.h * 0.5;
        let tx = ctx.rect.x + 8.0;

        if ctx.focused && caret != anchor {
            let (lo, hi) = (caret.min(anchor), caret.max(anchor));
            let x0 = tx
                + ctx
                    .text_measurer
                    .cursor_x_for_byte(&text, lo, fam, size, 400);
            let x1 = tx
                + ctx
                    .text_measurer
                    .cursor_x_for_byte(&text, hi, fam, size, 400);
            push_rect(
                &mut inner,
                Rect::new(x0, ctx.rect.y + 4.0, (x1 - x0).max(2.0), ctx.rect.h - 8.0),
                2.0,
                Some(PaintFill::Solid(with_alpha(pal.accent, 105))),
                None,
                None,
            );
        }

        let display_str = if !ctx.ime_preedit.is_empty() && ctx.focused {
            format!("{}{}{}", &text[..caret], ctx.ime_preedit, &text[caret..])
        } else {
            text.clone()
        };

        if display_str.is_empty() {
            push_text(
                &mut inner,
                placeholder,
                tx,
                baseline_y,
                size,
                400,
                pal.text_muted,
                TextAlign::Left,
                None,
                fam,
            );
        } else {
            push_text(
                &mut inner,
                display_str.clone(),
                tx,
                baseline_y,
                size,
                400,
                prop_color(ctx.props, "color").unwrap_or(pal.text),
                TextAlign::Left,
                None,
                fam,
            );
        }

        if ctx.focused {
            let caret_byte_in_display = caret + ctx.ime_preedit.len();
            let caret_x = tx
                + ctx.text_measurer.cursor_x_for_byte(
                    &display_str,
                    caret_byte_in_display,
                    fam,
                    size,
                    400,
                );
            if !ctx.ime_preedit.is_empty() {
                let px0 = tx
                    + ctx
                        .text_measurer
                        .cursor_x_for_byte(&display_str, caret, fam, size, 400);
                let ul_y = baseline_y + size * 0.48;
                inner.push(DisplayCmd::DrawLine {
                    x1: px0,
                    y1: ul_y,
                    x2: caret_x,
                    y2: ul_y,
                    stroke: StrokeStyle {
                        color: pal.accent_hover,
                        width: 1.5,
                    },
                });
            }
            inner.push(DisplayCmd::DrawLine {
                x1: caret_x,
                y1: ctx.rect.y + 5.0,
                x2: caret_x,
                y2: ctx.rect.bottom() - 5.0,
                stroke: StrokeStyle {
                    color: pal.accent_hover,
                    width: 1.5,
                },
            });
        }

        out.push(DisplayCmd::Clip {
            shape: Shape::rect(
                ctx.rect.x + 2.0,
                ctx.rect.y + 1.0,
                (ctx.rect.w - 4.0).max(1.0),
                (ctx.rect.h - 2.0).max(1.0),
            ),
            rule: FillRule::EvenOdd,
            children: inner,
        });
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        _y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerdown" {
            let (text, _, _) = Self::sync_from_props(ctx);
            let size = prop_f32(ctx.props, "font").unwrap_or(13.0);
            let fam = prop_str(ctx.props, "font_family").unwrap_or("sans");
            let rel_x = (x - (ctx.rect.x + 8.0)).max(0.0);
            let byte_idx = ctx
                .text_measurer
                .byte_offset_for_x(&text, rel_x, fam, size, 400);
            ctx.state
                .insert("caret".into(), TypedValue::Int(byte_idx as i64));
            ctx.state
                .insert("sel_anchor".into(), TypedValue::Int(byte_idx as i64));
            ctx.dirty_paint = true;
            return true;
        }
        button == PointerButton::Left && kind == "pointerup"
    }

    fn on_text_input(&self, ctx: &mut WidgetEventCtx<'_>, text: &str) -> bool {
        Self::insert_at(ctx, text);
        true
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        let (mut text, caret, anchor) = Self::sync_from_props(ctx);
        let prev = text.clone();
        let (lo, hi) = (caret.min(anchor), caret.max(anchor));

        if key.modifiers.ctrl {
            match key.key.to_ascii_lowercase().as_str() {
                "a" => {
                    ctx.state.insert("sel_anchor".into(), TypedValue::Int(0));
                    ctx.state
                        .insert("caret".into(), TypedValue::Int(text.len() as i64));
                    ctx.dirty_paint = true;
                    return true;
                }
                "c" => {
                    if lo != hi {
                        ctx.clipboard_write = Some(text[lo..hi].to_string());
                    }
                    return true;
                }
                "x" => {
                    if lo != hi {
                        ctx.clipboard_write = Some(text[lo..hi].to_string());
                        text.replace_range(lo..hi, "");
                        Self::commit_text(ctx, &prev, text, lo, lo, true);
                    }
                    return true;
                }
                "v" => {
                    let clip = ctx.clipboard_text.to_string();
                    Self::insert_at(ctx, &clip);
                    return true;
                }
                "z" => {
                    if let Some(TypedValue::List(mut hist)) = ctx.state.get("undo_stack").cloned() {
                        if let Some(TypedValue::String(old)) = hist.pop() {
                            ctx.state
                                .insert("undo_stack".into(), TypedValue::List(hist));
                            let len = old.len();
                            Self::commit_text(ctx, &prev, old, len, len, false);
                        }
                    }
                    return true;
                }
                _ => return false,
            }
        }

        match key.key.as_str() {
            "Backspace" => {
                if lo != hi {
                    text.replace_range(lo..hi, "");
                    Self::commit_text(ctx, &prev, text, lo, lo, true);
                } else if caret > 0 {
                    let p = prev_grapheme(&text, caret);
                    text.replace_range(p..caret, "");
                    Self::commit_text(ctx, &prev, text, p, p, true);
                }
                true
            }
            "Delete" => {
                if lo != hi {
                    text.replace_range(lo..hi, "");
                    Self::commit_text(ctx, &prev, text, lo, lo, true);
                } else if caret < text.len() {
                    let n = next_grapheme(&text, caret);
                    text.replace_range(caret..n, "");
                    Self::commit_text(ctx, &prev, text, caret, caret, true);
                }
                true
            }
            "ArrowLeft" => {
                let next = prev_grapheme(&text, caret);
                ctx.state
                    .insert("caret".into(), TypedValue::Int(next as i64));
                if !key.modifiers.shift {
                    ctx.state
                        .insert("sel_anchor".into(), TypedValue::Int(next as i64));
                }
                ctx.dirty_paint = true;
                true
            }
            "ArrowRight" => {
                let next = next_grapheme(&text, caret);
                ctx.state
                    .insert("caret".into(), TypedValue::Int(next as i64));
                if !key.modifiers.shift {
                    ctx.state
                        .insert("sel_anchor".into(), TypedValue::Int(next as i64));
                }
                ctx.dirty_paint = true;
                true
            }
            "Home" => {
                ctx.state.insert("caret".into(), TypedValue::Int(0));
                if !key.modifiers.shift {
                    ctx.state.insert("sel_anchor".into(), TypedValue::Int(0));
                }
                ctx.dirty_paint = true;
                true
            }
            "End" => {
                let n = text.len() as i64;
                ctx.state.insert("caret".into(), TypedValue::Int(n));
                if !key.modifiers.shift {
                    ctx.state.insert("sel_anchor".into(), TypedValue::Int(n));
                }
                ctx.dirty_paint = true;
                true
            }
            "Enter" => {
                ctx.emit_node_action();
                true
            }
            _ => {
                if let Some(ref t) = key.text {
                    Self::insert_at(ctx, t);
                    return true;
                }
                false
            }
        }
    }
}

// ============================================================================
// 6. TextArea (Multi-Line Editor with Line Numbers, Scrolling, Caret, Selection, Undo/Redo, Clipboard)
// ============================================================================

struct TextAreaWidget;

impl TextAreaWidget {
    fn doc_key(props: &IndexMap<String, TypedValue>) -> Option<&str> {
        prop_str(props, "doc_id").filter(|s| !s.is_empty())
    }

    fn undo_key(props: &IndexMap<String, TypedValue>) -> String {
        match Self::doc_key(props) {
            Some(id) => format!("__undo:{id}"),
            None => "undo_stack".to_string(),
        }
    }

    fn redo_key(props: &IndexMap<String, TypedValue>) -> String {
        match Self::doc_key(props) {
            Some(id) => format!("__redo:{id}"),
            None => "redo_stack".to_string(),
        }
    }

    fn caret_key(props: &IndexMap<String, TypedValue>) -> String {
        match Self::doc_key(props) {
            Some(id) => format!("__caret:{id}"),
            None => "caret".to_string(),
        }
    }

    fn anchor_key(props: &IndexMap<String, TypedValue>) -> String {
        match Self::doc_key(props) {
            Some(id) => format!("__anchor:{id}"),
            None => "sel_anchor".to_string(),
        }
    }

    fn scroll_key(props: &IndexMap<String, TypedValue>) -> String {
        match Self::doc_key(props) {
            Some(id) => format!("__scroll:{id}"),
            None => "scroll_y".to_string(),
        }
    }

    fn current_text(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> String {
        let cur_doc = Self::doc_key(props);
        let last_doc = state.get("__last_doc_id").and_then(|v| match v {
            TypedValue::String(s) => Some(s.as_str()),
            _ => None,
        });
        if cur_doc != last_doc {
            if let Some(TypedValue::String(pv)) = props.get("value") {
                return pv.clone();
            }
        }
        if let Some(TypedValue::String(pv)) = props.get("value") {
            let last_prop = state.get("__last_prop").and_then(|v| match v {
                TypedValue::String(s) => Some(s.as_str()),
                _ => None,
            });
            if last_prop != Some(pv.as_str()) {
                return pv.clone();
            }
        }
        if let Some(TypedValue::String(s)) = state.get("text") {
            return s.clone();
        }
        if let Some(TypedValue::String(s)) = props.get("value") {
            return s.clone();
        }
        prop_str(props, "text").unwrap_or("").to_string()
    }

    fn sync_from_props(ctx: &mut WidgetEventCtx<'_>) -> (String, usize, usize) {
        let cur_doc = Self::doc_key(ctx.props).map(String::from);
        let last_doc = ctx.state.get("__last_doc_id").and_then(|v| match v {
            TypedValue::String(s) => Some(s.clone()),
            _ => None,
        });
        let doc_switched = cur_doc != last_doc;
        let prop_val = ctx.props.get("value").and_then(|v| match v {
            TypedValue::String(s) => Some(s.clone()),
            _ => None,
        });
        let last_prop = ctx.state.get("__last_prop").and_then(|v| match v {
            TypedValue::String(s) => Some(s.clone()),
            _ => None,
        });
        let mut text = Self::current_text(ctx.props, ctx.state);
        if doc_switched {
            if let Some(ref did) = cur_doc {
                ctx.state
                    .insert("__last_doc_id".into(), TypedValue::String(did.clone()));
            } else {
                ctx.state.shift_remove("__last_doc_id");
            }
            if let Some(ref pv) = prop_val {
                text = pv.clone();
                ctx.state
                    .insert("text".into(), TypedValue::String(pv.clone()));
                ctx.state
                    .insert("__last_prop".into(), TypedValue::String(pv.clone()));
            }
        } else if let Some(pv) = prop_val {
            if last_prop.as_deref() != Some(pv.as_str()) {
                text = pv.clone();
                ctx.state
                    .insert("text".into(), TypedValue::String(pv.clone()));
                ctx.state
                    .insert("__last_prop".into(), TypedValue::String(pv));
                // Without `doc_id`, an external replacement of `value` resets undo/redo so
                // snapshots from a previous buffer can NEVER leak into the new buffer (`P0` fix)!
                if cur_doc.is_none() {
                    ctx.state
                        .insert("undo_stack".into(), TypedValue::List(Vec::new()));
                    ctx.state
                        .insert("redo_stack".into(), TypedValue::List(Vec::new()));
                }
            }
        }
        let ck = Self::caret_key(ctx.props);
        let ak = Self::anchor_key(ctx.props);
        let caret = clamp_boundary(
            &text,
            ctx.state
                .get(&ck)
                .and_then(TypedValue::as_f64)
                .map(|n| n as usize)
                .unwrap_or(text.len()),
        );
        let anchor = clamp_boundary(
            &text,
            ctx.state
                .get(&ak)
                .and_then(TypedValue::as_f64)
                .map(|n| n as usize)
                .unwrap_or(caret),
        );
        (text, caret, anchor)
    }

    fn line_col_for_byte(text: &str, byte_idx: usize) -> (usize, usize) {
        let clamped = clamp_boundary(text, byte_idx);
        let prefix = &text[..clamped];
        let line = prefix.bytes().filter(|&b| b == b'\n').count();
        let line_start = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
        let col = prefix[line_start..].chars().count();
        (line, col)
    }

    fn byte_for_line_col(text: &str, target_line: usize, target_col: usize) -> usize {
        let mut cur_line = 0usize;
        let mut line_start = 0usize;
        for (idx, ch) in text.char_indices() {
            if cur_line == target_line {
                break;
            }
            if ch == '\n' {
                cur_line += 1;
                line_start = idx + 1;
            }
        }
        let rest = &text[line_start..];
        let line_end = rest.find('\n').unwrap_or(rest.len());
        let line_slice = &rest[..line_end];
        let byte_off = line_slice
            .char_indices()
            .nth(target_col)
            .map(|(i, _)| i)
            .unwrap_or(line_slice.len());
        line_start + byte_off
    }

    /// Build visual wrapped rows `(logical_line_idx, byte_start_in_text, byte_end_in_text, is_first_wrap)`
    /// using the SAME `TextMeasurer` as rendering (`M8.5`).
    fn build_visual_lines(
        text: &str,
        wrap_width: Option<f32>,
        fam: &str,
        size: f32,
        measurer: &dyn TextMeasurer,
    ) -> Vec<(usize, usize, usize, bool)> {
        let mut out = Vec::new();
        let mut byte_cursor = 0usize;
        for (li, line) in text.split('\n').enumerate() {
            let line_start = byte_cursor;
            let line_end = line_start + line.len();
            byte_cursor = line_end + 1;

            let Some(max_w) = wrap_width.filter(|&w| w > size * 2.0) else {
                out.push((li, line_start, line_end, true));
                continue;
            };
            if line.is_empty()
                || measurer.cursor_x_for_byte(line, line.len(), fam, size, 400) <= max_w
            {
                out.push((li, line_start, line_end, true));
                continue;
            }
            let mut seg_start = 0usize;
            let mut first = true;
            while seg_start < line.len() {
                let rem = &line[seg_start..];
                if measurer.cursor_x_for_byte(rem, rem.len(), fam, size, 400) <= max_w {
                    out.push((li, line_start + seg_start, line_end, first));
                    break;
                }
                let mut cut = measurer.byte_offset_for_x(rem, max_w, fam, size, 400);
                while cut > 0 && measurer.cursor_x_for_byte(rem, cut, fam, size, 400) > max_w {
                    cut -= 1;
                    while cut > 0 && !rem.is_char_boundary(cut) {
                        cut -= 1;
                    }
                }
                if cut == 0 {
                    cut = rem.chars().next().map(char::len_utf8).unwrap_or(1);
                } else if let Some(sp) = rem[..cut].rfind(' ') {
                    if sp > 0 {
                        cut = sp + 1;
                    }
                }
                out.push((
                    li,
                    line_start + seg_start,
                    line_start + seg_start + cut,
                    first,
                ));
                seg_start += cut;
                first = false;
            }
        }
        if out.is_empty() {
            out.push((0, 0, 0, true));
        }
        out
    }

    fn syntax_line_color(line: &str, syntax: &str, default_col: Color) -> Color {
        let trimmed = line.trim_start();
        if syntax.is_empty() || syntax == "plain" {
            return default_col;
        }
        if trimmed.starts_with("//") || trimmed.starts_with('#') {
            return Color::rgb(112, 168, 128);
        }
        if syntax == "rust" {
            if trimmed.starts_with("fn ")
                || trimmed.starts_with("pub ")
                || trimmed.starts_with("struct ")
                || trimmed.starts_with("impl ")
                || trimmed.starts_with("use ")
                || trimmed.starts_with("let ")
                || trimmed.starts_with("return ")
                || trimmed.starts_with("if ")
                || trimmed.starts_with("for ")
            {
                return Color::rgb(138, 186, 255);
            }
        } else if syntax == "aul" {
            if trimmed.starts_with("use ")
                || trimmed.starts_with("style ")
                || trimmed.starts_with("component ")
                || trimmed.starts_with("behavior ")
            {
                return Color::rgb(214, 158, 255);
            }
            if trimmed.contains("->") || trimmed.contains("<->") {
                return Color::rgb(136, 214, 232);
            }
        } else if syntax == "markdown" && trimmed.starts_with("- ") {
            return Color::rgb(154, 216, 184);
        }
        default_col
    }

    fn commit(
        ctx: &mut WidgetEventCtx<'_>,
        prev: &str,
        new_text: String,
        caret: usize,
        anchor: usize,
        push_undo: bool,
    ) {
        let uk = Self::undo_key(ctx.props);
        let rk = Self::redo_key(ctx.props);
        let ck = Self::caret_key(ctx.props);
        let ak = Self::anchor_key(ctx.props);
        if push_undo && prev != new_text {
            let mut undo = match ctx.state.get(&uk) {
                Some(TypedValue::List(l)) => l.clone(),
                _ => Vec::new(),
            };
            undo.push(TypedValue::String(prev.to_string()));
            if undo.len() > 128 {
                undo.remove(0);
            }
            ctx.state.insert(uk, TypedValue::List(undo));
            ctx.state.insert(rk, TypedValue::List(Vec::new()));
        }
        let (ln, col) = Self::line_col_for_byte(&new_text, caret);
        let line_count = new_text.split('\n').count();
        ctx.state
            .insert("cursor_line".into(), TypedValue::Int((ln + 1) as i64));
        ctx.state
            .insert("cursor_col".into(), TypedValue::Int((col + 1) as i64));
        ctx.state
            .insert("line_count".into(), TypedValue::Int(line_count as i64));
        ctx.state
            .insert("text".into(), TypedValue::String(new_text.clone()));
        ctx.state
            .insert("__last_prop".into(), TypedValue::String(new_text.clone()));
        ctx.state.insert(ck, TypedValue::Int(caret as i64));
        ctx.state.insert(ak, TypedValue::Int(anchor as i64));
        ctx.state
            .insert("caret".into(), TypedValue::Int(caret as i64));
        ctx.state
            .insert("sel_anchor".into(), TypedValue::Int(anchor as i64));
        if prev != new_text {
            ctx.propose_bind_write(TypedValue::String(new_text));
        }
        ctx.dirty_paint = true;
    }

    fn insert_text(ctx: &mut WidgetEventCtx<'_>, insert: &str) {
        let (mut text, caret, anchor) = Self::sync_from_props(ctx);
        let prev = text.clone();
        let (lo, hi) = (caret.min(anchor), caret.max(anchor));
        text.replace_range(lo..hi, insert);
        let next = lo + insert.len();
        Self::commit(ctx, &prev, text, next, next, true);
    }
}

impl WidgetPaintProvider for TextAreaWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((360.0, 180.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("text_input")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("text")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "TextArea",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let radius = prop_f32(ctx.props, "radius").unwrap_or(4.0);
        let bg = prop_color(ctx.props, "background").unwrap_or(pal.input_bg);
        push_rect(
            out,
            ctx.rect,
            radius,
            Some(PaintFill::Solid(bg)),
            Some(StrokeStyle {
                color: if ctx.focused {
                    pal.accent_hover
                } else {
                    pal.border
                },
                width: if ctx.focused { 1.5 } else { 1.0 },
            }),
            None,
        );

        let text = Self::current_text(ctx.props, ctx.state);
        let size = prop_f32(ctx.props, "font").unwrap_or(13.0).clamp(9.0, 32.0);
        let line_h = (size * 1.54).ceil();
        let fam = prop_str(ctx.props, "font_family").unwrap_or("monospace");
        let syntax = prop_str(ctx.props, "syntax").unwrap_or("");
        let find_q = prop_str(ctx.props, "find_query").unwrap_or("");
        let find_q_lower = find_q.to_ascii_lowercase();
        let wrap = prop_bool(ctx.props, "wrap").unwrap_or(false);
        let gutter_w = 44.0;
        let sk = Self::scroll_key(ctx.props);
        let ck = Self::caret_key(ctx.props);
        let ak = Self::anchor_key(ctx.props);
        let scroll_y = ctx
            .state
            .get(&sk)
            .or_else(|| ctx.state.get("scroll_y"))
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        let caret = clamp_boundary(
            &text,
            ctx.state
                .get(&ck)
                .and_then(TypedValue::as_f64)
                .map(|n| n as usize)
                .unwrap_or(text.len()),
        );
        let anchor = clamp_boundary(
            &text,
            ctx.state
                .get(&ak)
                .and_then(TypedValue::as_f64)
                .map(|n| n as usize)
                .unwrap_or(caret),
        );
        let (sel_lo, sel_hi) = (caret.min(anchor), caret.max(anchor));
        let wrap_w = if wrap {
            Some((ctx.rect.w - gutter_w - 24.0).max(80.0))
        } else {
            None
        };
        let visual_lines = Self::build_visual_lines(&text, wrap_w, fam, size, ctx.text_measurer);
        let caret_vis_idx = visual_lines
            .iter()
            .position(|&(_, s, e, _)| caret >= s && caret <= e)
            .unwrap_or(visual_lines.len().saturating_sub(1));

        let mut inner = Vec::new();
        // Gutter background
        push_rect(
            &mut inner,
            Rect::new(ctx.rect.x, ctx.rect.y, gutter_w, ctx.rect.h),
            0.0,
            Some(PaintFill::Solid(brighten(bg, 6))),
            None,
            None,
        );
        inner.push(DisplayCmd::DrawLine {
            x1: ctx.rect.x + gutter_w,
            y1: ctx.rect.y,
            x2: ctx.rect.x + gutter_w,
            y2: ctx.rect.bottom(),
            stroke: StrokeStyle {
                color: pal.border,
                width: 1.0,
            },
        });

        let text_x = ctx.rect.x + gutter_w + 10.0;
        let base_text_col = prop_color(ctx.props, "color").unwrap_or(pal.text);
        for (vi, &(li, line_start, line_end, is_first_wrap)) in visual_lines.iter().enumerate() {
            let ly = ctx.rect.y + 8.0 + vi as f32 * line_h - scroll_y;
            if ly + line_h < ctx.rect.y || ly > ctx.rect.bottom() {
                continue;
            }
            let line = &text[line_start..line_end];
            let is_caret_row = ctx.focused && vi == caret_vis_idx;
            if is_caret_row {
                push_rect(
                    &mut inner,
                    Rect::new(
                        ctx.rect.x + gutter_w + 1.0,
                        ly,
                        ctx.rect.w - gutter_w - 2.0,
                        line_h,
                    ),
                    0.0,
                    Some(PaintFill::Solid(with_alpha(pal.accent, 26))),
                    None,
                    None,
                );
            }
            // Find-query highlights on this visual line
            if !find_q_lower.is_empty() {
                let line_lower = line.to_ascii_lowercase();
                let mut search_from = 0usize;
                while let Some(pos) = line_lower[search_from..].find(&find_q_lower) {
                    let m0 = search_from + pos;
                    let m1 = (m0 + find_q_lower.len()).min(line.len());
                    if line.is_char_boundary(m0) && line.is_char_boundary(m1) {
                        let hx0 = text_x
                            + ctx
                                .text_measurer
                                .cursor_x_for_byte(line, m0, fam, size, 400);
                        let hx1 = text_x
                            + ctx
                                .text_measurer
                                .cursor_x_for_byte(line, m1, fam, size, 400);
                        push_rect(
                            &mut inner,
                            Rect::new(hx0, ly + 2.0, (hx1 - hx0).max(4.0), line_h - 4.0),
                            2.0,
                            Some(PaintFill::Solid(with_alpha(pal.warning, 95))),
                            Some(StrokeStyle {
                                color: with_alpha(pal.warning, 190),
                                width: 1.0,
                            }),
                            None,
                        );
                    }
                    search_from = m1.max(search_from + 1);
                    if search_from >= line_lower.len() {
                        break;
                    }
                }
            }
            // Selection highlight on this visual line using REAL shaped glyph offsets!
            if ctx.focused && sel_lo != sel_hi && sel_hi > line_start && sel_lo <= line_end {
                let s0 = clamp_boundary(line, sel_lo.max(line_start) - line_start);
                let s1 = clamp_boundary(line, sel_hi.min(line_end) - line_start);
                let x0 = text_x
                    + ctx
                        .text_measurer
                        .cursor_x_for_byte(line, s0, fam, size, 400);
                let x1 = text_x
                    + ctx
                        .text_measurer
                        .cursor_x_for_byte(line, s1, fam, size, 400);
                push_rect(
                    &mut inner,
                    Rect::new(x0, ly + 1.0, (x1 - x0).max(4.0), line_h - 2.0),
                    2.0,
                    Some(PaintFill::Solid(with_alpha(pal.accent, 110))),
                    None,
                    None,
                );
            }
            if is_first_wrap {
                push_text(
                    &mut inner,
                    format!("{}", li + 1),
                    ctx.rect.x + gutter_w - 8.0,
                    ly + line_h * 0.5,
                    size * 0.86,
                    400,
                    if is_caret_row {
                        pal.text
                    } else {
                        pal.text_muted
                    },
                    TextAlign::Right,
                    Some(gutter_w - 8.0),
                    "monospace",
                );
            }
            let display_line: Cow<'_, str> = if is_caret_row && !ctx.ime_preedit.is_empty() {
                let rel = clamp_boundary(line, caret.saturating_sub(line_start));
                Cow::Owned(format!(
                    "{}{}{}",
                    &line[..rel],
                    ctx.ime_preedit,
                    &line[rel..]
                ))
            } else {
                Cow::Borrowed(line)
            };
            let line_col = Self::syntax_line_color(line, syntax, base_text_col);
            push_text(
                &mut inner,
                display_line.as_ref(),
                text_x,
                ly + line_h * 0.5,
                size,
                400,
                line_col,
                TextAlign::Left,
                None,
                fam,
            );
            if is_caret_row {
                let rel = clamp_boundary(line, caret.saturating_sub(line_start));
                let caret_byte = rel + ctx.ime_preedit.len();
                let cx = text_x
                    + ctx.text_measurer.cursor_x_for_byte(
                        display_line.as_ref(),
                        caret_byte,
                        fam,
                        size,
                        400,
                    );
                if !ctx.ime_preedit.is_empty() {
                    let px0 = text_x
                        + ctx.text_measurer.cursor_x_for_byte(
                            display_line.as_ref(),
                            rel,
                            fam,
                            size,
                            400,
                        );
                    inner.push(DisplayCmd::DrawLine {
                        x1: px0,
                        y1: ly + line_h - 3.0,
                        x2: cx,
                        y2: ly + line_h - 3.0,
                        stroke: StrokeStyle {
                            color: pal.accent_hover,
                            width: 1.5,
                        },
                    });
                }
                inner.push(DisplayCmd::DrawLine {
                    x1: cx,
                    y1: ly + 2.0,
                    x2: cx,
                    y2: ly + line_h - 2.0,
                    stroke: StrokeStyle {
                        color: pal.accent_hover,
                        width: 1.5,
                    },
                });
            }
        }

        // Scrollbar thumb when content overflows
        let content_h = visual_lines.len() as f32 * line_h + 16.0;
        if content_h > ctx.rect.h {
            let thumb_h = (ctx.rect.h * (ctx.rect.h / content_h)).clamp(24.0, ctx.rect.h - 8.0);
            let max_scroll = (content_h - ctx.rect.h).max(1.0);
            let ty = ctx.rect.y
                + 4.0
                + (scroll_y / max_scroll).clamp(0.0, 1.0) * (ctx.rect.h - thumb_h - 8.0);
            push_rect(
                &mut inner,
                Rect::new(ctx.rect.right() - 8.0, ty, 6.0, thumb_h),
                3.0,
                Some(PaintFill::Solid(with_alpha(pal.border_strong, 200))),
                None,
                None,
            );
        }

        out.push(DisplayCmd::Clip {
            shape: Shape::rect(
                ctx.rect.x + 1.0,
                ctx.rect.y + 1.0,
                (ctx.rect.w - 2.0).max(1.0),
                (ctx.rect.h - 2.0).max(1.0),
            ),
            rule: FillRule::EvenOdd,
            children: inner,
        });
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerdown" {
            let (text, _, _) = Self::sync_from_props(ctx);
            let size = prop_f32(ctx.props, "font").unwrap_or(13.0).clamp(9.0, 32.0);
            let line_h = (size * 1.54).ceil();
            let fam = prop_str(ctx.props, "font_family").unwrap_or("monospace");
            let wrap = prop_bool(ctx.props, "wrap").unwrap_or(false);
            let gutter_w = 44.0;
            let wrap_w = if wrap {
                Some((ctx.rect.w - gutter_w - 24.0).max(80.0))
            } else {
                None
            };
            let sk = Self::scroll_key(ctx.props);
            let scroll_y = ctx
                .state
                .get(&sk)
                .or_else(|| ctx.state.get("scroll_y"))
                .and_then(TypedValue::as_f64)
                .unwrap_or(0.0) as f32;
            let visual_lines =
                Self::build_visual_lines(&text, wrap_w, fam, size, ctx.text_measurer);
            let vis_idx =
                (((y - (ctx.rect.y + 8.0) + scroll_y).max(0.0)) / line_h).floor() as usize;
            let vis_idx = vis_idx.min(visual_lines.len().saturating_sub(1));
            let (_, seg_start, seg_end, _) = visual_lines[vis_idx];
            let seg = &text[seg_start..seg_end];
            let rel_x = (x - (ctx.rect.x + gutter_w + 10.0)).max(0.0);
            let rel_byte = ctx
                .text_measurer
                .byte_offset_for_x(seg, rel_x, fam, size, 400);
            let byte_idx = (seg_start + rel_byte).min(text.len());
            let (ln, col) = Self::line_col_for_byte(&text, byte_idx);
            let ck = Self::caret_key(ctx.props);
            let ak = Self::anchor_key(ctx.props);
            ctx.state.insert(ck, TypedValue::Int(byte_idx as i64));
            ctx.state.insert(ak, TypedValue::Int(byte_idx as i64));
            ctx.state
                .insert("caret".into(), TypedValue::Int(byte_idx as i64));
            ctx.state
                .insert("sel_anchor".into(), TypedValue::Int(byte_idx as i64));
            ctx.state
                .insert("cursor_line".into(), TypedValue::Int((ln + 1) as i64));
            ctx.state
                .insert("cursor_col".into(), TypedValue::Int((col + 1) as i64));
            ctx.dirty_paint = true;
            return true;
        }
        button == PointerButton::Left && kind == "pointerup"
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, _dx: f32, dy: f32) -> bool {
        let sk = Self::scroll_key(ctx.props);
        let cur = ctx
            .state
            .get(&sk)
            .or_else(|| ctx.state.get("scroll_y"))
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0);
        let next = (cur - dy as f64).max(0.0);
        ctx.state.insert(sk, TypedValue::Float(next));
        ctx.state.insert("scroll_y".into(), TypedValue::Float(next));
        ctx.dirty_paint = true;
        true
    }

    fn on_text_input(&self, ctx: &mut WidgetEventCtx<'_>, text: &str) -> bool {
        Self::insert_text(ctx, text);
        true
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        let (mut text, caret, anchor) = Self::sync_from_props(ctx);
        let prev = text.clone();
        let (lo, hi) = (caret.min(anchor), caret.max(anchor));
        let uk = Self::undo_key(ctx.props);
        let rk = Self::redo_key(ctx.props);
        let ck = Self::caret_key(ctx.props);
        let ak = Self::anchor_key(ctx.props);

        if key.modifiers.ctrl {
            match key.key.to_ascii_lowercase().as_str() {
                "a" => {
                    ctx.state.insert(ak, TypedValue::Int(0));
                    ctx.state.insert(ck, TypedValue::Int(text.len() as i64));
                    ctx.state.insert("sel_anchor".into(), TypedValue::Int(0));
                    ctx.state
                        .insert("caret".into(), TypedValue::Int(text.len() as i64));
                    ctx.dirty_paint = true;
                    return true;
                }
                "c" => {
                    if lo != hi {
                        ctx.clipboard_write = Some(text[lo..hi].to_string());
                    }
                    return true;
                }
                "x" => {
                    if lo != hi {
                        ctx.clipboard_write = Some(text[lo..hi].to_string());
                        text.replace_range(lo..hi, "");
                        Self::commit(ctx, &prev, text, lo, lo, true);
                    }
                    return true;
                }
                "v" => {
                    let clip = ctx.clipboard_text.to_string();
                    Self::insert_text(ctx, &clip);
                    return true;
                }
                "z" => {
                    if let Some(TypedValue::List(mut undo)) = ctx.state.get(&uk).cloned() {
                        if let Some(TypedValue::String(old)) = undo.pop() {
                            let mut redo = match ctx.state.get(&rk) {
                                Some(TypedValue::List(l)) => l.clone(),
                                _ => Vec::new(),
                            };
                            redo.push(TypedValue::String(prev.clone()));
                            ctx.state.insert(uk, TypedValue::List(undo));
                            ctx.state.insert(rk, TypedValue::List(redo));
                            let len = old.len();
                            Self::commit(ctx, &prev, old, len, len, false);
                        }
                    }
                    return true;
                }
                "y" => {
                    if let Some(TypedValue::List(mut redo)) = ctx.state.get(&rk).cloned() {
                        if let Some(TypedValue::String(next)) = redo.pop() {
                            let mut undo = match ctx.state.get(&uk) {
                                Some(TypedValue::List(l)) => l.clone(),
                                _ => Vec::new(),
                            };
                            undo.push(TypedValue::String(prev.clone()));
                            ctx.state.insert(uk, TypedValue::List(undo));
                            ctx.state.insert(rk, TypedValue::List(redo));
                            let len = next.len();
                            Self::commit(ctx, &prev, next, len, len, false);
                        }
                    }
                    return true;
                }
                "s" => {
                    ctx.emit_node_action();
                    return true;
                }
                _ => return false,
            }
        }

        match key.key.as_str() {
            "Enter" => {
                Self::insert_text(ctx, "\n");
                true
            }
            "Tab" => {
                Self::insert_text(ctx, "  ");
                true
            }
            "Backspace" => {
                if lo != hi {
                    text.replace_range(lo..hi, "");
                    Self::commit(ctx, &prev, text, lo, lo, true);
                } else if caret > 0 {
                    let p = prev_grapheme(&text, caret);
                    text.replace_range(p..caret, "");
                    Self::commit(ctx, &prev, text, p, p, true);
                }
                true
            }
            "Delete" => {
                if lo != hi {
                    text.replace_range(lo..hi, "");
                    Self::commit(ctx, &prev, text, lo, lo, true);
                } else if caret < text.len() {
                    let n = next_grapheme(&text, caret);
                    text.replace_range(caret..n, "");
                    Self::commit(ctx, &prev, text, caret, caret, true);
                }
                true
            }
            "ArrowLeft" => {
                let next = prev_grapheme(&text, caret);
                Self::commit(
                    ctx,
                    &prev,
                    text,
                    next,
                    if key.modifiers.shift { anchor } else { next },
                    false,
                );
                true
            }
            "ArrowRight" => {
                let next = next_grapheme(&text, caret);
                Self::commit(
                    ctx,
                    &prev,
                    text,
                    next,
                    if key.modifiers.shift { anchor } else { next },
                    false,
                );
                true
            }
            "ArrowUp" => {
                let (ln, col) = Self::line_col_for_byte(&text, caret);
                let next = Self::byte_for_line_col(&text, ln.saturating_sub(1), col);
                Self::commit(
                    ctx,
                    &prev,
                    text,
                    next,
                    if key.modifiers.shift { anchor } else { next },
                    false,
                );
                true
            }
            "ArrowDown" => {
                let (ln, col) = Self::line_col_for_byte(&text, caret);
                let total_lines = text.split('\n').count();
                let next = Self::byte_for_line_col(
                    &text,
                    (ln + 1).min(total_lines.saturating_sub(1)),
                    col,
                );
                Self::commit(
                    ctx,
                    &prev,
                    text,
                    next,
                    if key.modifiers.shift { anchor } else { next },
                    false,
                );
                true
            }
            "Home" => {
                let (ln, _) = Self::line_col_for_byte(&text, caret);
                let next = Self::byte_for_line_col(&text, ln, 0);
                Self::commit(
                    ctx,
                    &prev,
                    text,
                    next,
                    if key.modifiers.shift { anchor } else { next },
                    false,
                );
                true
            }
            "End" => {
                let (ln, _) = Self::line_col_for_byte(&text, caret);
                let next = Self::byte_for_line_col(&text, ln, usize::MAX / 2);
                Self::commit(
                    ctx,
                    &prev,
                    text,
                    next,
                    if key.modifiers.shift { anchor } else { next },
                    false,
                );
                true
            }
            _ => {
                if let Some(ref t) = key.text {
                    Self::insert_text(ctx, t);
                    return true;
                }
                false
            }
        }
    }
}

// ============================================================================
// 7. ComboBox (Dropdown Select)
// ============================================================================

struct ComboBoxWidget;

impl ComboBoxWidget {
    fn is_open(state: &IndexMap<String, TypedValue>) -> bool {
        matches!(state.get("open"), Some(TypedValue::Bool(true)))
    }

    fn current_value(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        opts: &[String],
    ) -> String {
        if let Some(TypedValue::String(s)) = props.get("value").or_else(|| state.get("value")) {
            if !s.is_empty() {
                return s.clone();
            }
        }
        opts.first().cloned().unwrap_or_default()
    }
}

impl WidgetPaintProvider for ComboBoxWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((180.0, 30.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("combo_box")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn overlay_hit_shape(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Option<Shape> {
        if Self::is_open(state) {
            let opts = prop_string_list(props, "options");
            if !opts.is_empty() {
                let drop_h = opts.len() as f32 * 26.0 + 4.0;
                return Some(Shape::rect(rect.x, rect.bottom() + 2.0, rect.w, drop_h));
            }
        }
        None
    }

    fn emit_overlay_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        if !Self::is_open(ctx.state) {
            return;
        }
        let pal = WidgetPalette::for_theme(ctx.theme);
        let opts = prop_string_list(ctx.props, "options");
        if opts.is_empty() {
            return;
        }
        let cur = Self::current_value(ctx.props, ctx.state, &opts);
        let row_h = 26.0;
        let drop_r = Rect::new(
            ctx.rect.x,
            ctx.rect.bottom() + 2.0,
            ctx.rect.w,
            opts.len() as f32 * row_h + 4.0,
        );
        push_rect(
            out,
            drop_r,
            5.0,
            Some(PaintFill::Solid(pal.surface)),
            Some(StrokeStyle {
                color: pal.border_strong,
                width: 1.0,
            }),
            Some(DropShadow {
                blur: 10.0,
                color: Color::rgba(0, 0, 0, 140),
                offset_x: 0.0,
                offset_y: 4.0,
            }),
        );
        for (idx, opt) in opts.iter().enumerate() {
            let rr = Rect::new(
                drop_r.x + 2.0,
                drop_r.y + 2.0 + idx as f32 * row_h,
                drop_r.w - 4.0,
                row_h,
            );
            let active = *opt == cur;
            if active {
                push_rect(
                    out,
                    rr,
                    3.0,
                    Some(PaintFill::Solid(with_alpha(pal.accent, 140))),
                    None,
                    None,
                );
            }
            push_text(
                out,
                opt,
                rr.x + 8.0,
                rr.y + row_h * 0.5,
                12.5,
                if active { 600 } else { 400 },
                pal.text,
                TextAlign::Left,
                Some((rr.w - 14.0).max(8.0)),
                "sans",
            );
        }
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "ComboBox",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let opts = prop_string_list(ctx.props, "options");
        let cur = Self::current_value(ctx.props, ctx.state, &opts);
        let open = Self::is_open(ctx.state);

        push_rect(
            out,
            ctx.rect,
            4.0,
            Some(PaintFill::Solid(if ctx.hovered {
                pal.surface_hover
            } else {
                pal.surface_alt
            })),
            Some(StrokeStyle {
                color: if open || ctx.focused {
                    pal.accent_hover
                } else {
                    pal.border
                },
                width: 1.0,
            }),
            None,
        );
        push_text(
            out,
            &cur,
            ctx.rect.x + 10.0,
            ctx.rect.y + ctx.rect.h * 0.5,
            13.0,
            400,
            pal.text,
            TextAlign::Left,
            Some((ctx.rect.w - 30.0).max(8.0)),
            "sans",
        );
        push_text(
            out,
            if open { "^" } else { "v" },
            ctx.rect.right() - 12.0,
            ctx.rect.y + ctx.rect.h * 0.5,
            11.0,
            700,
            pal.text_muted,
            TextAlign::Center,
            None,
            "monospace",
        );
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        y: f32,
    ) -> bool {
        if button != PointerButton::Left || kind != "pointerup" || !ctx.press_matched {
            return button == PointerButton::Left && kind == "pointerdown";
        }
        let opts = prop_string_list(ctx.props, "options");
        let open = Self::is_open(ctx.state);
        if open && y > ctx.rect.bottom() {
            let idx = ((y - ctx.rect.bottom() - 4.0).max(0.0) / 26.0).floor() as usize;
            if let Some(chosen) = opts.get(idx) {
                ctx.state
                    .insert("value".into(), TypedValue::String(chosen.clone()));
                ctx.propose_bind_write(TypedValue::String(chosen.clone()));
                ctx.emit_node_action();
            }
            ctx.state.insert("open".into(), TypedValue::Bool(false));
            ctx.dirty_paint = true;
            return true;
        }
        ctx.state.insert("open".into(), TypedValue::Bool(!open));
        ctx.dirty_paint = true;
        true
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        let opts = prop_string_list(ctx.props, "options");
        if opts.is_empty() {
            return false;
        }
        let cur = Self::current_value(ctx.props, ctx.state, &opts);
        let idx = opts.iter().position(|o| o == &cur).unwrap_or(0);
        match key.key.as_str() {
            "ArrowDown" => {
                let next = &opts[(idx + 1) % opts.len()];
                ctx.state
                    .insert("value".into(), TypedValue::String(next.clone()));
                ctx.propose_bind_write(TypedValue::String(next.clone()));
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                true
            }
            "ArrowUp" => {
                let next = &opts[if idx == 0 { opts.len() - 1 } else { idx - 1 }];
                ctx.state
                    .insert("value".into(), TypedValue::String(next.clone()));
                ctx.propose_bind_write(TypedValue::String(next.clone()));
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                true
            }
            "Escape" => {
                ctx.state.insert("open".into(), TypedValue::Bool(false));
                ctx.dirty_paint = true;
                true
            }
            _ => false,
        }
    }
}

// ============================================================================
// 8. ListBox
// ============================================================================

struct ListBoxWidget;

impl WidgetPaintProvider for ListBoxWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((200.0, 140.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("list")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "ListBox",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let items = prop_string_list(ctx.props, "options");
        let row_h = prop_f32(ctx.props, "row").unwrap_or(26.0).max(18.0);
        let scroll_y = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        let selected = ctx
            .props
            .get("value")
            .or_else(|| ctx.state.get("value"))
            .and_then(|v| match v {
                TypedValue::String(s) => Some(s.as_str()),
                _ => None,
            })
            .unwrap_or("");

        push_rect(
            out,
            ctx.rect,
            4.0,
            Some(PaintFill::Solid(pal.input_bg)),
            Some(StrokeStyle {
                color: if ctx.focused {
                    pal.accent_hover
                } else {
                    pal.border
                },
                width: 1.0,
            }),
            None,
        );
        let mut inner = Vec::new();
        if let Ok(vis) = fixed_visible_range(items.len(), row_h, scroll_y, ctx.rect.h.max(1.0), 1) {
            for (off, item) in items[vis.start..vis.end].iter().enumerate() {
                let idx = vis.start + off;
                let y = ctx.rect.y + 2.0 + idx as f32 * row_h - scroll_y;
                let active = item == selected;
                let rr = Rect::new(ctx.rect.x + 2.0, y, ctx.rect.w - 4.0, row_h);
                if active {
                    push_rect(
                        &mut inner,
                        rr,
                        3.0,
                        Some(PaintFill::Solid(with_alpha(pal.accent, 145))),
                        None,
                        None,
                    );
                } else if idx % 2 == 1 {
                    push_rect(
                        &mut inner,
                        rr,
                        0.0,
                        Some(PaintFill::Solid(with_alpha(pal.surface, 90))),
                        None,
                        None,
                    );
                }
                push_text(
                    &mut inner,
                    item,
                    rr.x + 10.0,
                    rr.y + row_h * 0.5,
                    12.5,
                    if active { 600 } else { 400 },
                    pal.text,
                    TextAlign::Left,
                    Some((rr.w - 16.0).max(8.0)),
                    "sans",
                );
            }
        }
        out.push(DisplayCmd::Clip {
            shape: Shape::rect(
                ctx.rect.x + 1.0,
                ctx.rect.y + 1.0,
                (ctx.rect.w - 2.0).max(1.0),
                (ctx.rect.h - 2.0).max(1.0),
            ),
            rule: FillRule::EvenOdd,
            children: inner,
        });
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerup" && ctx.press_matched {
            let items = prop_string_list(ctx.props, "options");
            let row_h = prop_f32(ctx.props, "row").unwrap_or(26.0).max(18.0);
            let scroll_y = ctx
                .state
                .get("scroll_y")
                .and_then(TypedValue::as_f64)
                .unwrap_or(0.0) as f32;
            let idx = (((y - ctx.rect.y - 2.0 + scroll_y).max(0.0)) / row_h).floor() as usize;
            if let Some(item) = items.get(idx) {
                ctx.state
                    .insert("value".into(), TypedValue::String(item.clone()));
                ctx.propose_bind_write(TypedValue::String(item.clone()));
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                return true;
            }
        }
        kind == "pointerdown"
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, _dx: f32, dy: f32) -> bool {
        let cur = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0);
        ctx.state.insert(
            "scroll_y".into(),
            TypedValue::Float((cur - dy as f64).max(0.0)),
        );
        ctx.dirty_paint = true;
        true
    }
}

// ============================================================================
// 9. ScrollView
// ============================================================================

struct ScrollViewWidget;

impl WidgetPaintProvider for ScrollViewWidget {
    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "ScrollView",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        if let Some(bg) = prop_color(ctx.props, "background") {
            push_rect(
                out,
                ctx.rect,
                prop_f32(ctx.props, "radius").unwrap_or(0.0),
                Some(PaintFill::Solid(bg)),
                prop_color(ctx.props, "border").map(|c| StrokeStyle {
                    color: c,
                    width: 1.0,
                }),
                None,
            );
        }
        let scroll_y = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        if scroll_y > 0.5 || ctx.hovered {
            let thumb_y = ctx.rect.y + 4.0 + (scroll_y * 0.25).min((ctx.rect.h - 44.0).max(0.0));
            push_rect(
                out,
                Rect::new(
                    ctx.rect.right() - 7.0,
                    thumb_y,
                    5.0,
                    36.0_f32.min(ctx.rect.h * 0.5),
                ),
                2.5,
                Some(PaintFill::Solid(with_alpha(pal.border_strong, 170))),
                None,
                None,
            );
        }
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, dx: f32, dy: f32) -> bool {
        let sy = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0);
        let sx = ctx
            .state
            .get("scroll_x")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0);
        ctx.state.insert(
            "scroll_y".into(),
            TypedValue::Float((sy - dy as f64).max(0.0)),
        );
        ctx.state.insert(
            "scroll_x".into(),
            TypedValue::Float((sx - dx as f64).max(0.0)),
        );
        ctx.dirty_paint = true;
        true
    }
}

// ============================================================================
// 10. TreeView (Virtualized Hierarchical Tree with Expand/Collapse & Right-Click)
// ============================================================================

struct TreeViewWidget;

impl TreeViewWidget {
    /// Parse rows formatted as `"depth|icon|label"` or `"label"` (`depth` defaults to 0).
    fn parse_rows(props: &IndexMap<String, TypedValue>) -> Vec<(usize, String, String)> {
        prop_string_list(props, "rows")
            .into_iter()
            .map(|r| {
                let parts: Vec<&str> = r.split(':').collect();
                if parts.len() >= 3 {
                    let depth = parts[0].trim().parse::<usize>().unwrap_or(0);
                    (
                        depth,
                        parts[1].trim().to_string(),
                        parts[2..].join(":").trim().to_string(),
                    )
                } else {
                    (0, "item".into(), r)
                }
            })
            .collect()
    }
}

impl WidgetPaintProvider for TreeViewWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((220.0, 240.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("tree")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "TreeView",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let bg = prop_color(ctx.props, "background").unwrap_or(pal.surface);
        push_rect(
            out,
            ctx.rect,
            prop_f32(ctx.props, "radius").unwrap_or(4.0),
            Some(PaintFill::Solid(bg)),
            Some(StrokeStyle {
                color: if ctx.focused {
                    pal.accent_hover
                } else {
                    pal.border
                },
                width: 1.0,
            }),
            None,
        );

        let rows = Self::parse_rows(ctx.props);
        let row_h = prop_f32(ctx.props, "row").unwrap_or(24.0).max(18.0);
        let scroll_y = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        let selected = ctx
            .props
            .get("value")
            .or_else(|| ctx.state.get("value"))
            .and_then(|v| match v {
                TypedValue::String(s) => Some(s.as_str()),
                _ => None,
            })
            .unwrap_or("");

        let mut inner = Vec::new();
        if let Ok(vis) = fixed_visible_range(rows.len(), row_h, scroll_y, ctx.rect.h.max(1.0), 1) {
            for (off, &(depth, ref icon, ref label)) in rows[vis.start..vis.end].iter().enumerate()
            {
                let idx = vis.start + off;
                let y = ctx.rect.y + 4.0 + idx as f32 * row_h - scroll_y;
                let rr = Rect::new(ctx.rect.x + 2.0, y, ctx.rect.w - 4.0, row_h);
                let active = label == selected;
                if active {
                    // Distinguish focused selection vs inactive current folder (`M8.5`)
                    let sel_bg = if ctx.focused {
                        with_alpha(pal.accent, 115)
                    } else {
                        with_alpha(pal.surface_alt, 220)
                    };
                    push_rect(
                        &mut inner,
                        rr,
                        3.0,
                        Some(PaintFill::Solid(sel_bg)),
                        None,
                        None,
                    );
                    push_rect(
                        &mut inner,
                        Rect::new(rr.x + 1.0, rr.y + 3.0, 3.0, (rr.h - 6.0).max(4.0)),
                        1.5,
                        Some(PaintFill::Solid(if ctx.focused {
                            pal.accent_hover
                        } else {
                            with_alpha(pal.accent, 190)
                        })),
                        None,
                        None,
                    );
                }
                let indent = 10.0 + depth as f32 * 14.0;
                let glyph = match icon.as_str() {
                    "dir" | "folder" => "v",
                    "collapsed" => ">",
                    "cam" => "C",
                    "light" => "L",
                    _ => "•",
                };
                let glyph_col = match icon.as_str() {
                    "dir" | "folder" | "collapsed" => pal.warning,
                    "cam" => pal.accent_hover,
                    "light" => pal.success,
                    _ => pal.text_muted,
                };
                push_text(
                    &mut inner,
                    glyph,
                    rr.x + indent,
                    rr.y + row_h * 0.5,
                    11.0,
                    700,
                    glyph_col,
                    TextAlign::Left,
                    None,
                    "monospace",
                );
                push_text(
                    &mut inner,
                    label,
                    rr.x + indent + 14.0,
                    rr.y + row_h * 0.5,
                    12.5,
                    if active { 600 } else { 400 },
                    pal.text,
                    TextAlign::Left,
                    Some((rr.w - indent - 20.0).max(8.0)),
                    "sans",
                );
            }
        }
        out.push(DisplayCmd::Clip {
            shape: Shape::rect(
                ctx.rect.x + 1.0,
                ctx.rect.y + 1.0,
                (ctx.rect.w - 2.0).max(1.0),
                (ctx.rect.h - 2.0).max(1.0),
            ),
            rule: FillRule::EvenOdd,
            children: inner,
        });
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        y: f32,
    ) -> bool {
        if kind != "pointerup" || !ctx.press_matched {
            return kind == "pointerdown";
        }
        let rows = Self::parse_rows(ctx.props);
        let row_h = prop_f32(ctx.props, "row").unwrap_or(24.0).max(18.0);
        let scroll_y = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        let idx = (((y - ctx.rect.y - 4.0 + scroll_y).max(0.0)) / row_h).floor() as usize;
        if let Some((_, _, label)) = rows.get(idx) {
            ctx.state
                .insert("value".into(), TypedValue::String(label.clone()));
            ctx.propose_bind_write(TypedValue::String(label.clone()));
            if button == PointerButton::Right {
                if let Ok(act) = ActionRef::parse("context_menu") {
                    ctx.emitted_actions.push(act);
                }
            } else {
                ctx.emit_node_action();
            }
            ctx.dirty_paint = true;
            return true;
        }
        false
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, _dx: f32, dy: f32) -> bool {
        let cur = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0);
        ctx.state.insert(
            "scroll_y".into(),
            TypedValue::Float((cur - dy as f64).max(0.0)),
        );
        ctx.dirty_paint = true;
        true
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        let rows = Self::parse_rows(ctx.props);
        if rows.is_empty() {
            return false;
        }
        let cur = ctx
            .props
            .get("value")
            .or_else(|| ctx.state.get("value"))
            .and_then(|v| match v {
                TypedValue::String(s) => Some(s.as_str()),
                _ => None,
            })
            .unwrap_or("");
        let idx = rows.iter().position(|r| r.2 == cur).unwrap_or(0);
        let next_idx = match key.key.as_str() {
            "ArrowDown" => Some((idx + 1).min(rows.len() - 1)),
            "ArrowUp" => Some(idx.saturating_sub(1)),
            _ => None,
        };
        if let Some(ni) = next_idx {
            let lbl = rows[ni].2.clone();
            ctx.state
                .insert("value".into(), TypedValue::String(lbl.clone()));
            ctx.propose_bind_write(TypedValue::String(lbl));
            ctx.emit_node_action();
            ctx.dirty_paint = true;
            return true;
        }
        false
    }
}

// ============================================================================
// 11. TableView / Table / TreeTable (Virtualized 100k+ Rows, Sortable Headers, Right-Click)
// ============================================================================

struct TableViewWidget;

impl TableViewWidget {
    /// Resolve column pixel widths from `col_widths` (e.g. `"68,90,1*"`) or smart column-name defaults (`M8.5`).
    fn compute_col_widths(
        cols: &[String],
        props: &IndexMap<String, TypedValue>,
        total_w: f32,
    ) -> Vec<f32> {
        let n = cols.len().max(1);
        let avail = total_w.max(40.0);
        if let Some(spec) = prop_str(props, "col_widths").filter(|s| !s.is_empty()) {
            let tokens: Vec<&str> = spec.split([',', '|']).map(str::trim).collect();
            let mut fixed = vec![0.0f32; n];
            let mut weights = vec![0.0f32; n];
            let mut fixed_sum = 0.0f32;
            let mut weight_sum = 0.0f32;
            for i in 0..n {
                let tok = tokens.get(i).copied().unwrap_or("1*");
                if let Some(w_str) = tok.strip_suffix('*') {
                    let wt = w_str.trim().parse::<f32>().unwrap_or(1.0).max(0.1);
                    weights[i] = wt;
                    weight_sum += wt;
                } else if let Ok(px) = tok.trim_end_matches("px").parse::<f32>() {
                    let px = px.max(24.0);
                    fixed[i] = px;
                    fixed_sum += px;
                } else {
                    weights[i] = 1.0;
                    weight_sum += 1.0;
                }
            }
            let rem = (avail - fixed_sum).max(0.0);
            return (0..n)
                .map(|i| {
                    if weights[i] > 0.0 && weight_sum > 0.0 {
                        (rem * (weights[i] / weight_sum)).max(36.0)
                    } else if fixed[i] > 0.0 {
                        fixed[i]
                    } else {
                        avail / n as f32
                    }
                })
                .collect();
        }
        // Smart proportional defaults keyed on common column semantics (Message/Name stretch; Size/Level/Time compact)
        let mut weights = Vec::with_capacity(n);
        for c in cols {
            let lc = c.to_ascii_lowercase();
            let wt = if lc.contains("message") || lc.contains("description") || lc.contains("path")
            {
                2.8
            } else if lc == "name" || lc == "file" || lc == "service" {
                2.2
            } else if lc == "size"
                || lc == "level"
                || lc == "severity"
                || lc == "state"
                || lc == "code"
                || lc == "status"
            {
                0.78
            } else if lc == "time" || lc == "p95" || lc == "cpu" || lc == "type" || lc == "kind" {
                0.85
            } else {
                1.1
            };
            weights.push(wt);
        }
        if weights.is_empty() {
            return vec![avail];
        }
        let sum: f32 = weights.iter().sum();
        weights.into_iter().map(|w| avail * (w / sum)).collect()
    }

    fn col_alignments(cols: &[String], props: &IndexMap<String, TypedValue>) -> Vec<TextAlign> {
        let n = cols.len().max(1);
        if let Some(spec) = prop_str(props, "col_align").filter(|s| !s.is_empty()) {
            let toks: Vec<&str> = spec.split([',', '|']).map(str::trim).collect();
            return (0..n)
                .map(|i| match toks.get(i).copied().unwrap_or("left") {
                    "right" => TextAlign::Right,
                    "center" => TextAlign::Center,
                    _ => TextAlign::Left,
                })
                .collect();
        }
        cols.iter()
            .map(|c| {
                let lc = c.to_ascii_lowercase();
                if lc == "size" || lc == "bytes" || lc == "count" || lc == "p95" || lc == "cpu" {
                    TextAlign::Right
                } else {
                    TextAlign::Left
                }
            })
            .collect()
    }

    /// Split optional explicit stable row ID (`id::c0|c1|...`) from display cells (`M8.5`).
    fn split_row_id(row: &str) -> (&str, &str) {
        if let Some((id, rest)) = row.split_once("::") {
            (id.trim(), rest)
        } else {
            let first = row.split('|').next().unwrap_or(row).trim();
            (first, row)
        }
    }

    fn parse_sortable_number(cell: &str) -> Option<f64> {
        let s = cell.trim().replace(',', "");
        let lower = s.to_ascii_lowercase();
        if let Some(v) = lower
            .strip_suffix("gb")
            .and_then(|n| n.trim().parse::<f64>().ok())
        {
            return Some(v * 1_000_000_000.0);
        }
        if let Some(v) = lower
            .strip_suffix("mb")
            .and_then(|n| n.trim().parse::<f64>().ok())
        {
            return Some(v * 1_000_000.0);
        }
        if let Some(v) = lower
            .strip_suffix("kb")
            .and_then(|n| n.trim().parse::<f64>().ok())
        {
            return Some(v * 1_000.0);
        }
        if let Some(v) = lower
            .strip_suffix("ms")
            .and_then(|n| n.trim().parse::<f64>().ok())
        {
            return Some(v);
        }
        if let Some(v) = lower
            .strip_suffix('%')
            .and_then(|n| n.trim().parse::<f64>().ok())
        {
            return Some(v);
        }
        if let Some(v) = lower
            .strip_suffix('b')
            .and_then(|n| n.trim().parse::<f64>().ok())
        {
            return Some(v);
        }
        lower.parse::<f64>().ok()
    }

    /// Compute a lightweight O(1) content fingerprint for sort-cache invalidation (`M8.5`).
    fn rows_fingerprint(props: &IndexMap<String, TypedValue>, row_count: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        row_count.hash(&mut h);
        if row_count > 0 {
            for idx in [0usize, row_count / 3, (row_count * 2) / 3, row_count - 1] {
                if let Some(s) = prop_list_item_str(props, "rows", idx) {
                    s.as_ref().hash(&mut h);
                }
            }
        }
        h.finish()
    }

    /// Build or fetch cached sorted row-index permutation ONLY when sorting is active (`M8.5`).
    /// Amortizes sorting 100k rows to O(1) cache lookup across scrolling, selection, and repaints!
    fn sorted_indices(
        author_id: &str,
        props: &IndexMap<String, TypedValue>,
        row_count: usize,
        sort_col: Option<usize>,
        sort_asc: bool,
    ) -> Option<Arc<Vec<usize>>> {
        use std::collections::HashMap;
        use std::sync::{Mutex, OnceLock};
        #[derive(Clone)]
        struct CachedSort {
            sort_col: usize,
            sort_asc: bool,
            row_count: usize,
            fingerprint: u64,
            perm: Arc<Vec<usize>>,
        }
        static CACHE: OnceLock<Mutex<HashMap<String, CachedSort>>> = OnceLock::new();

        let sc = sort_col?;
        let fp = Self::rows_fingerprint(props, row_count);
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(guard) = cache.lock() {
            if let Some(hit) = guard.get(author_id) {
                if hit.sort_col == sc
                    && hit.sort_asc == sort_asc
                    && hit.row_count == row_count
                    && hit.fingerprint == fp
                {
                    return Some(Arc::clone(&hit.perm));
                }
            }
        }

        let mut idxs: Vec<usize> = (0..row_count).collect();
        idxs.sort_by(|&a, &b| {
            let ra = prop_list_item_str(props, "rows", a).unwrap_or(Cow::Borrowed(""));
            let rb = prop_list_item_str(props, "rows", b).unwrap_or(Cow::Borrowed(""));
            let (_, ca_row) = Self::split_row_id(&ra);
            let (_, cb_row) = Self::split_row_id(&rb);
            let ca = ca_row.split('|').nth(sc).unwrap_or("").trim();
            let cb = cb_row.split('|').nth(sc).unwrap_or("").trim();
            let ord = match (
                Self::parse_sortable_number(ca),
                Self::parse_sortable_number(cb),
            ) {
                (Some(na), Some(nb)) => na.partial_cmp(&nb).unwrap_or(std::cmp::Ordering::Equal),
                _ => ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase()),
            };
            if sort_asc {
                ord
            } else {
                ord.reverse()
            }
        });
        let perm = Arc::new(idxs);
        if let Ok(mut guard) = cache.lock() {
            if guard.len() > 64 {
                guard.clear();
            }
            guard.insert(
                author_id.to_string(),
                CachedSort {
                    sort_col: sc,
                    sort_asc,
                    row_count,
                    fingerprint: fp,
                    perm: Arc::clone(&perm),
                },
            );
        }
        Some(perm)
    }

    fn severity_badge_style(cell: &str, pal: &WidgetPalette) -> Option<(Color, Color)> {
        match cell.to_ascii_uppercase().as_str() {
            "CRIT" | "CRITICAL" | "FAULT" | "ERR" | "ERROR" | "FAIL" | "DEGRADED" => {
                Some((with_alpha(pal.danger, 56), brighten(pal.danger, 28)))
            }
            "WARN" | "WARNING" | "HIGH" => {
                Some((with_alpha(pal.warning, 52), brighten(pal.warning, 16)))
            }
            "OK" | "PASS" | "HEALTHY" | "ONLINE" | "ACK" | "CLEARED" => {
                Some((with_alpha(pal.success, 48), brighten(pal.success, 18)))
            }
            "INFO" | "ACTIVE" => Some((with_alpha(pal.accent, 52), pal.accent_hover)),
            _ => None,
        }
    }
}

impl WidgetPaintProvider for TableViewWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((420.0, 220.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("table")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "TableView",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let cols = prop_string_list(ctx.props, "columns");
        let row_count = prop_list_len(ctx.props, "rows");
        let header_h = 28.0;
        let row_h = prop_f32(ctx.props, "row").unwrap_or(26.0).max(18.0);
        let scroll_y = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        let sort_col = ctx
            .state
            .get("sort_col")
            .and_then(TypedValue::as_f64)
            .map(|v| v as usize);
        let sort_asc = ctx
            .state
            .get("sort_asc")
            .and_then(|v| match v {
                TypedValue::Bool(b) => Some(*b),
                _ => None,
            })
            .unwrap_or(true);
        let selected = ctx
            .props
            .get("value")
            .or_else(|| ctx.state.get("value"))
            .and_then(|v| match v {
                TypedValue::String(s) => Some(s.as_str()),
                _ => None,
            })
            .unwrap_or("");

        push_rect(
            out,
            ctx.rect,
            prop_f32(ctx.props, "radius").unwrap_or(4.0),
            Some(PaintFill::Solid(
                prop_color(ctx.props, "background").unwrap_or(pal.surface),
            )),
            Some(StrokeStyle {
                color: if ctx.focused {
                    pal.accent_hover
                } else {
                    pal.border
                },
                width: 1.0,
            }),
            None,
        );

        let body_y = ctx.rect.y + header_h;
        let body_h = (ctx.rect.h - header_h).max(1.0);
        let total_h = row_count as f32 * row_h;
        let sb_w = if total_h > body_h { 12.0 } else { 2.0 };
        let col_widths = Self::compute_col_widths(&cols, ctx.props, ctx.rect.w - sb_w - 2.0);
        let col_aligns = Self::col_alignments(&cols, ctx.props);
        let col_count = col_widths.len().max(1);
        let mut col_xs = Vec::with_capacity(col_count);
        let mut acc_x = ctx.rect.x + 1.0;
        for &w in &col_widths {
            col_xs.push(acc_x);
            acc_x += w;
        }

        // Sticky Header
        push_rect(
            out,
            Rect::new(
                ctx.rect.x + 1.0,
                ctx.rect.y + 1.0,
                (ctx.rect.w - 2.0).max(1.0),
                header_h,
            ),
            0.0,
            Some(PaintFill::Solid(pal.surface_alt)),
            None,
            None,
        );
        out.push(DisplayCmd::DrawLine {
            x1: ctx.rect.x,
            y1: ctx.rect.y + header_h,
            x2: ctx.rect.right(),
            y2: ctx.rect.y + header_h,
            stroke: StrokeStyle {
                color: pal.border_strong,
                width: 1.0,
            },
        });
        for (ci, cname) in cols.iter().enumerate() {
            let cw = col_widths[ci];
            let cx = col_xs[ci];
            let align = col_aligns.get(ci).copied().unwrap_or(TextAlign::Left);
            let label = if sort_col == Some(ci) {
                format!("{cname} {}", if sort_asc { "▲" } else { "▼" })
            } else {
                cname.clone()
            };
            let tx = match align {
                TextAlign::Right => cx + cw - 10.0,
                TextAlign::Center => cx + cw * 0.5,
                TextAlign::Left => cx + 10.0,
            };
            push_text(
                out,
                label,
                tx,
                ctx.rect.y + header_h * 0.5,
                11.5,
                600,
                if sort_col == Some(ci) {
                    pal.accent_hover
                } else {
                    pal.text_muted
                },
                align,
                Some((cw - 14.0).max(8.0)),
                "sans",
            );
        }

        // Virtualized body clip (`VIRT-01`: ZERO full-list clone when unsorted; O(visible) commands!)
        let sorted_perm =
            Self::sorted_indices(ctx.author_id, ctx.props, row_count, sort_col, sort_asc);
        let mut body_cmds = Vec::new();
        if let Ok(vis) = fixed_visible_range(row_count, row_h, scroll_y, body_h, 1) {
            for ri in vis.start..vis.end {
                let src_idx = sorted_perm.as_ref().map(|p| p[ri]).unwrap_or(ri);
                let Some(row_cow) = prop_list_item_str(ctx.props, "rows", src_idx) else {
                    continue;
                };
                let row_str = row_cow.as_ref();
                let (row_id, cells_str) = Self::split_row_id(row_str);
                let y = body_y + ri as f32 * row_h - scroll_y;
                let active = !selected.is_empty() && (row_id == selected || row_str == selected);
                let rr = Rect::new(
                    ctx.rect.x + 1.0,
                    y,
                    (ctx.rect.w - sb_w - 2.0).max(1.0),
                    row_h,
                );
                if active {
                    // Subtle accent tint + left indicator bar (never washes out severity badges, `M8.5`)
                    push_rect(
                        &mut body_cmds,
                        rr,
                        0.0,
                        Some(PaintFill::Solid(with_alpha(
                            pal.accent,
                            if ctx.focused { 66 } else { 42 },
                        ))),
                        None,
                        None,
                    );
                    push_rect(
                        &mut body_cmds,
                        Rect::new(rr.x, rr.y + 1.0, 3.0, (rr.h - 2.0).max(4.0)),
                        0.0,
                        Some(PaintFill::Solid(pal.accent_hover)),
                        None,
                        None,
                    );
                } else if ri % 2 == 1 {
                    push_rect(
                        &mut body_cmds,
                        rr,
                        0.0,
                        Some(PaintFill::Solid(with_alpha(pal.bg, 72))),
                        None,
                        None,
                    );
                }
                body_cmds.push(DisplayCmd::DrawLine {
                    x1: rr.x,
                    y1: rr.bottom(),
                    x2: rr.right(),
                    y2: rr.bottom(),
                    stroke: StrokeStyle {
                        color: with_alpha(pal.border, 65),
                        width: 1.0,
                    },
                });
                for (ci, raw_cell) in cells_str.split('|').take(col_count).enumerate() {
                    let cell = raw_cell.trim();
                    let cw = col_widths[ci];
                    let cx = col_xs[ci];
                    let align = col_aligns.get(ci).copied().unwrap_or(TextAlign::Left);
                    if let Some((badge_bg, badge_fg)) = Self::severity_badge_style(cell, &pal) {
                        let bw = (ctx.text_measurer.cursor_x_for_byte(
                            cell,
                            cell.len(),
                            "sans",
                            10.5,
                            700,
                        ) + 14.0)
                            .min(cw - 10.0)
                            .max(36.0);
                        let bh = (row_h - 8.0).clamp(15.0, 20.0);
                        let bx = cx + 8.0;
                        let by = y + (row_h - bh) * 0.5;
                        push_rect(
                            &mut body_cmds,
                            Rect::new(bx, by, bw, bh),
                            bh * 0.5,
                            Some(PaintFill::Solid(badge_bg)),
                            Some(StrokeStyle {
                                color: with_alpha(badge_fg, 145),
                                width: 1.0,
                            }),
                            None,
                        );
                        push_text(
                            &mut body_cmds,
                            cell,
                            bx + bw * 0.5,
                            y + row_h * 0.5,
                            10.5,
                            700,
                            badge_fg,
                            TextAlign::Center,
                            Some((bw - 6.0).max(8.0)),
                            "sans",
                        );
                        continue;
                    }
                    let col_name_lc = cols
                        .get(ci)
                        .map(|c| c.to_ascii_lowercase())
                        .unwrap_or_default();
                    let is_mono = col_name_lc == "size"
                        || col_name_lc == "time"
                        || col_name_lc == "code"
                        || col_name_lc == "p95"
                        || col_name_lc == "cpu";
                    let fam = if is_mono { "monospace" } else { "sans" };
                    let weight = if ci == 0 && active { 600 } else { 400 };
                    let display_cell = truncate_for_width_measured(
                        cell,
                        (cw - 18.0).max(16.0),
                        12.0,
                        weight,
                        fam,
                        ctx.text_measurer,
                    );
                    let tx = match align {
                        TextAlign::Right => cx + cw - 10.0,
                        TextAlign::Center => cx + cw * 0.5,
                        TextAlign::Left => cx + 10.0,
                    };
                    let cell_col = if ci == 0 || col_name_lc.contains("message") {
                        pal.text
                    } else {
                        pal.text_muted
                    };
                    push_text(
                        &mut body_cmds,
                        display_cell,
                        tx,
                        y + row_h * 0.5,
                        12.0,
                        weight,
                        cell_col,
                        align,
                        None,
                        fam,
                    );
                }
            }
        }

        // Virtual scrollbar track + wider grabbable thumb (`M8.5`)
        if total_h > body_h {
            let track_x = ctx.rect.right() - 10.0;
            push_rect(
                &mut body_cmds,
                Rect::new(track_x, body_y, 9.0, body_h),
                0.0,
                Some(PaintFill::Solid(with_alpha(pal.bg, 140))),
                None,
                None,
            );
            let thumb_h = (body_h * (body_h / total_h)).clamp(24.0, body_h - 8.0);
            let max_s = (total_h - body_h).max(1.0);
            let ty = body_y + 4.0 + (scroll_y / max_s).clamp(0.0, 1.0) * (body_h - thumb_h - 8.0);
            push_rect(
                &mut body_cmds,
                Rect::new(track_x + 1.5, ty, 6.0, thumb_h),
                3.0,
                Some(PaintFill::Solid(with_alpha(pal.border_strong, 225))),
                None,
                None,
            );
        }

        out.push(DisplayCmd::Clip {
            shape: Shape::rect(
                ctx.rect.x + 1.0,
                body_y,
                (ctx.rect.w - 2.0).max(1.0),
                body_h,
            ),
            rule: FillRule::EvenOdd,
            children: body_cmds,
        });
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        if kind != "pointerup" || !ctx.press_matched {
            return kind == "pointerdown";
        }
        let cols = prop_string_list(ctx.props, "columns");
        let row_count = prop_list_len(ctx.props, "rows");
        let header_h = 28.0;
        if y < ctx.rect.y + header_h && button == PointerButton::Left && !cols.is_empty() {
            let col_widths = Self::compute_col_widths(&cols, ctx.props, ctx.rect.w - 14.0);
            let mut acc_x = ctx.rect.x + 1.0;
            let mut ci = cols.len() - 1;
            for (idx, &w) in col_widths.iter().enumerate() {
                if x < acc_x + w {
                    ci = idx;
                    break;
                }
                acc_x += w;
            }
            let prev_col = ctx
                .state
                .get("sort_col")
                .and_then(TypedValue::as_f64)
                .map(|v| v as usize);
            let prev_asc = ctx
                .state
                .get("sort_asc")
                .and_then(|v| match v {
                    TypedValue::Bool(b) => Some(*b),
                    _ => None,
                })
                .unwrap_or(true);
            let next_asc = if prev_col == Some(ci) {
                !prev_asc
            } else {
                true
            };
            ctx.state
                .insert("sort_col".into(), TypedValue::Int(ci as i64));
            ctx.state
                .insert("sort_asc".into(), TypedValue::Bool(next_asc));
            if let Ok(act) = ActionRef::parse(&format!("sort:{ci}")) {
                ctx.emitted_actions.push(act);
            }
            ctx.dirty_paint = true;
            return true;
        }
        let row_h = prop_f32(ctx.props, "row").unwrap_or(26.0).max(18.0);
        let scroll_y = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        let sort_col = ctx
            .state
            .get("sort_col")
            .and_then(TypedValue::as_f64)
            .map(|v| v as usize);
        let sort_asc = ctx
            .state
            .get("sort_asc")
            .and_then(|v| match v {
                TypedValue::Bool(b) => Some(*b),
                _ => None,
            })
            .unwrap_or(true);
        let ri = (((y - (ctx.rect.y + header_h) + scroll_y).max(0.0)) / row_h).floor() as usize;
        if ri < row_count {
            let src_idx =
                Self::sorted_indices(ctx.author_id, ctx.props, row_count, sort_col, sort_asc)
                    .map(|p| p[ri])
                    .unwrap_or(ri);
            if let Some(row_cow) = prop_list_item_str(ctx.props, "rows", src_idx) {
                let (row_id, _) = Self::split_row_id(&row_cow);
                let id_owned = row_id.to_string();
                ctx.state
                    .insert("value".into(), TypedValue::String(id_owned.clone()));
                ctx.propose_bind_write(TypedValue::String(id_owned));
                if button == PointerButton::Right {
                    if let Ok(act) = ActionRef::parse("context_menu") {
                        ctx.emitted_actions.push(act);
                    }
                } else {
                    ctx.emit_node_action();
                }
                ctx.dirty_paint = true;
                return true;
            }
        }
        false
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, _dx: f32, dy: f32) -> bool {
        let cur = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0);
        let rows_len = prop_list_len(ctx.props, "rows");
        let row_h = prop_f32(ctx.props, "row").unwrap_or(26.0).max(18.0) as f64;
        let max_s = ((rows_len as f64 * row_h) - (ctx.rect.h as f64 - 28.0)).max(0.0);
        let next = (cur - dy as f64).clamp(0.0, max_s);
        ctx.state.insert("scroll_y".into(), TypedValue::Float(next));
        ctx.dirty_paint = true;
        true
    }
}

// ============================================================================
// 12. PropertyGrid (Two-Column Inspector with Editable Rows)
// ============================================================================

struct PropertyGridWidget;

impl WidgetPaintProvider for PropertyGridWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((280.0, 220.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("grid")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "PropertyGrid",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        push_rect(
            out,
            ctx.rect,
            4.0,
            Some(PaintFill::Solid(
                prop_color(ctx.props, "background").unwrap_or(pal.surface),
            )),
            Some(StrokeStyle {
                color: pal.border,
                width: 1.0,
            }),
            None,
        );
        let rows = prop_string_list(ctx.props, "rows");
        let readonly = prop_bool(ctx.props, "readonly").unwrap_or(false);
        let row_h = 28.0;
        let split_x = ctx.rect.x + ctx.rect.w * 0.44;
        let selected_idx = ctx
            .state
            .get("selected_row")
            .and_then(TypedValue::as_f64)
            .map(|v| v as usize);
        let editing_idx = ctx
            .state
            .get("editing_row")
            .and_then(TypedValue::as_f64)
            .map(|v| v as usize);
        let edit_buf = ctx.state.get("edit_buf").and_then(|v| match v {
            TypedValue::String(s) => Some(s.as_str()),
            _ => None,
        });

        let mut inner = Vec::new();
        for (idx, row) in rows.iter().enumerate() {
            let y = ctx.rect.y + 4.0 + idx as f32 * row_h;
            if y > ctx.rect.bottom() {
                break;
            }
            let parts: Vec<&str> = row.split('|').collect();
            let key = parts.first().copied().unwrap_or("").trim();
            let override_key = format!("__ov:{key}");
            let val_cow: Cow<'_, str> =
                if let Some(TypedValue::String(ov)) = ctx.state.get(&override_key) {
                    Cow::Borrowed(ov.as_str())
                } else {
                    Cow::Borrowed(parts.get(1).copied().unwrap_or("").trim())
                };
            let val = if editing_idx == Some(idx) {
                edit_buf.unwrap_or(val_cow.as_ref())
            } else {
                val_cow.as_ref()
            };
            let ty = parts.get(2).copied().unwrap_or("str").trim();

            let rr = Rect::new(ctx.rect.x + 2.0, y, ctx.rect.w - 4.0, row_h);
            if selected_idx == Some(idx) {
                push_rect(
                    &mut inner,
                    rr,
                    3.0,
                    Some(PaintFill::Solid(with_alpha(pal.accent, 52))),
                    None,
                    None,
                );
            } else if idx % 2 == 1 {
                push_rect(
                    &mut inner,
                    rr,
                    0.0,
                    Some(PaintFill::Solid(with_alpha(pal.bg, 72))),
                    None,
                    None,
                );
            }
            push_text(
                &mut inner,
                key,
                ctx.rect.x + 10.0,
                y + row_h * 0.5,
                12.0,
                500,
                pal.text_muted,
                TextAlign::Left,
                Some((split_x - ctx.rect.x - 14.0).max(8.0)),
                "sans",
            );
            let val_rect = Rect::new(
                split_x,
                y + 3.0,
                (ctx.rect.right() - split_x - 8.0).max(20.0),
                row_h - 6.0,
            );
            if ty == "color" {
                let sw_col = Color::parse(val).unwrap_or(pal.accent);
                push_rect(
                    &mut inner,
                    Rect::new(val_rect.x, val_rect.y + 2.0, 18.0, val_rect.h - 4.0),
                    3.0,
                    Some(PaintFill::Solid(sw_col)),
                    Some(StrokeStyle {
                        color: pal.border_strong,
                        width: 1.0,
                    }),
                    None,
                );
                push_text(
                    &mut inner,
                    val,
                    val_rect.x + 24.0,
                    y + row_h * 0.5,
                    11.5,
                    400,
                    pal.text,
                    TextAlign::Left,
                    None,
                    "monospace",
                );
            } else if ty == "bool" {
                let on = val == "true";
                push_rect(
                    &mut inner,
                    Rect::new(val_rect.x, val_rect.y + 2.0, 34.0, 18.0),
                    9.0,
                    Some(PaintFill::Solid(if on {
                        pal.accent
                    } else {
                        pal.surface_alt
                    })),
                    None,
                    None,
                );
                inner.push(DisplayCmd::DrawGeometry {
                    shape: Shape::circle(
                        if on {
                            val_rect.x + 25.0
                        } else {
                            val_rect.x + 9.0
                        },
                        val_rect.y + 11.0,
                        6.5,
                    ),
                    fill: Some(PaintFill::Solid(Color::WHITE)),
                    stroke: None,
                    shadow: None,
                    antialias: true,
                });
            } else if readonly || ty == "ro" {
                // Clean telemetry readout style without fake editable border (`M8.5`)
                push_text(
                    &mut inner,
                    val,
                    val_rect.right() - 4.0,
                    y + row_h * 0.5,
                    12.0,
                    500,
                    pal.text,
                    TextAlign::Right,
                    Some((val_rect.w - 6.0).max(8.0)),
                    "monospace",
                );
            } else {
                let is_editing = ctx.focused && editing_idx == Some(idx);
                push_rect(
                    &mut inner,
                    val_rect,
                    3.0,
                    Some(PaintFill::Solid(pal.input_bg)),
                    Some(StrokeStyle {
                        color: if is_editing {
                            pal.accent_hover
                        } else {
                            pal.border
                        },
                        width: if is_editing { 1.5 } else { 1.0 },
                    }),
                    None,
                );
                push_text(
                    &mut inner,
                    val,
                    val_rect.x + 6.0,
                    y + row_h * 0.5,
                    12.0,
                    400,
                    pal.text,
                    TextAlign::Left,
                    Some((val_rect.w - 10.0).max(8.0)),
                    "monospace",
                );
                if is_editing {
                    let cx = val_rect.x
                        + 6.0
                        + ctx.text_measurer.cursor_x_for_byte(
                            val,
                            val.len(),
                            "monospace",
                            12.0,
                            400,
                        );
                    inner.push(DisplayCmd::DrawLine {
                        x1: cx.min(val_rect.right() - 4.0),
                        y1: val_rect.y + 3.0,
                        x2: cx.min(val_rect.right() - 4.0),
                        y2: val_rect.bottom() - 3.0,
                        stroke: StrokeStyle {
                            color: pal.accent_hover,
                            width: 1.5,
                        },
                    });
                }
            }
        }
        out.push(DisplayCmd::Clip {
            shape: Shape::rect(
                ctx.rect.x + 1.0,
                ctx.rect.y + 1.0,
                (ctx.rect.w - 2.0).max(1.0),
                (ctx.rect.h - 2.0).max(1.0),
            ),
            rule: FillRule::EvenOdd,
            children: inner,
        });
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerup" && ctx.press_matched {
            let rows = prop_string_list(ctx.props, "rows");
            let readonly = prop_bool(ctx.props, "readonly").unwrap_or(false);
            let split_x = ctx.rect.x + ctx.rect.w * 0.44;
            let idx = (((y - ctx.rect.y - 4.0).max(0.0)) / 28.0).floor() as usize;
            if let Some(row) = rows.get(idx) {
                ctx.state
                    .insert("selected_row".into(), TypedValue::Int(idx as i64));
                let parts: Vec<&str> = row.split('|').collect();
                let key = parts.first().copied().unwrap_or("").trim();
                let ty = parts.get(2).copied().unwrap_or("str").trim();
                let override_key = format!("__ov:{key}");
                let cur_val = ctx
                    .state
                    .get(&override_key)
                    .and_then(|v| match v {
                        TypedValue::String(s) => Some(s.clone()),
                        _ => None,
                    })
                    .unwrap_or_else(|| parts.get(1).copied().unwrap_or("").trim().to_string());

                if !readonly && ty != "ro" && x >= split_x {
                    if ty == "bool" {
                        let next_val = if cur_val == "true" { "false" } else { "true" };
                        ctx.state
                            .insert(override_key, TypedValue::String(next_val.into()));
                        ctx.state.shift_remove("editing_row");
                        let updated = format!("{key}|{next_val}|bool");
                        ctx.propose_bind_write(TypedValue::String(updated));
                        ctx.emit_node_action();
                        ctx.dirty_paint = true;
                        return true;
                    } else if ty != "color" {
                        ctx.state
                            .insert("editing_row".into(), TypedValue::Int(idx as i64));
                        ctx.state
                            .insert("edit_buf".into(), TypedValue::String(cur_val));
                        ctx.state
                            .insert("edit_key".into(), TypedValue::String(key.to_string()));
                        ctx.state
                            .insert("edit_ty".into(), TypedValue::String(ty.to_string()));
                        ctx.dirty_paint = true;
                        return true;
                    }
                }
                ctx.state.shift_remove("editing_row");
                ctx.propose_bind_write(TypedValue::String(row.clone()));
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                return true;
            }
        }
        button == PointerButton::Left && kind == "pointerdown"
    }

    fn on_text_input(&self, ctx: &mut WidgetEventCtx<'_>, text: &str) -> bool {
        if ctx.state.get("editing_row").is_none() {
            return false;
        }
        let mut buf = ctx
            .state
            .get("edit_buf")
            .and_then(|v| match v {
                TypedValue::String(s) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_default();
        buf.push_str(text);
        ctx.state.insert("edit_buf".into(), TypedValue::String(buf));
        ctx.dirty_paint = true;
        true
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        if ctx.state.get("editing_row").is_none() {
            return false;
        }
        match key.key.as_str() {
            "Backspace" => {
                let mut buf = ctx
                    .state
                    .get("edit_buf")
                    .and_then(|v| match v {
                        TypedValue::String(s) => Some(s.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                buf.pop();
                ctx.state.insert("edit_buf".into(), TypedValue::String(buf));
                ctx.dirty_paint = true;
                true
            }
            "Enter" => {
                let k = ctx
                    .state
                    .get("edit_key")
                    .and_then(|v| match v {
                        TypedValue::String(s) => Some(s.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let ty = ctx
                    .state
                    .get("edit_ty")
                    .and_then(|v| match v {
                        TypedValue::String(s) => Some(s.clone()),
                        _ => None,
                    })
                    .unwrap_or_else(|| "str".into());
                let val = ctx
                    .state
                    .get("edit_buf")
                    .and_then(|v| match v {
                        TypedValue::String(s) => Some(s.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                ctx.state
                    .insert(format!("__ov:{k}"), TypedValue::String(val.clone()));
                ctx.state.shift_remove("editing_row");
                ctx.propose_bind_write(TypedValue::String(format!("{k}|{val}|{ty}")));
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                true
            }
            "Escape" => {
                ctx.state.shift_remove("editing_row");
                ctx.dirty_paint = true;
                true
            }
            _ => {
                if let Some(ref t) = key.text {
                    let mut buf = ctx
                        .state
                        .get("edit_buf")
                        .and_then(|v| match v {
                            TypedValue::String(s) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    buf.push_str(t);
                    ctx.state.insert("edit_buf".into(), TypedValue::String(buf));
                    ctx.dirty_paint = true;
                    return true;
                }
                false
            }
        }
    }
}

// ============================================================================
// 13. MenuBar & ContextMenu
// ============================================================================

struct MenuBarWidget;

impl WidgetPaintProvider for MenuBarWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((400.0, 28.0))
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("menu_bar")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "MenuBar",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        push_rect(
            out,
            ctx.rect,
            0.0,
            Some(PaintFill::Solid(
                prop_color(ctx.props, "background").unwrap_or(pal.surface_alt),
            )),
            None,
            None,
        );
        out.push(DisplayCmd::DrawLine {
            x1: ctx.rect.x,
            y1: ctx.rect.bottom(),
            x2: ctx.rect.right(),
            y2: ctx.rect.bottom(),
            stroke: StrokeStyle {
                color: pal.border,
                width: 1.0,
            },
        });
        let items = prop_string_list(ctx.props, "options");
        let active_idx = ctx
            .state
            .get("active_menu")
            .and_then(TypedValue::as_f64)
            .map(|v| v as usize);
        let mut x = ctx.rect.x + 8.0;
        for (idx, item) in items.iter().enumerate() {
            let item_w = (item.chars().count() as f32 * 8.0 + 20.0).max(52.0);
            let ir = Rect::new(x, ctx.rect.y + 3.0, item_w, (ctx.rect.h - 6.0).max(16.0));
            if active_idx == Some(idx) {
                push_rect(
                    out,
                    ir,
                    4.0,
                    Some(PaintFill::Solid(with_alpha(pal.accent, 140))),
                    None,
                    None,
                );
            }
            push_text(
                out,
                item,
                ir.x + ir.w * 0.5,
                ir.y + ir.h * 0.5,
                12.5,
                500,
                pal.text,
                TextAlign::Center,
                None,
                "sans",
            );
            x += item_w + 2.0;
        }
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        _y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerup" && ctx.press_matched {
            let items = prop_string_list(ctx.props, "options");
            let mut cur_x = ctx.rect.x + 8.0;
            for (idx, item) in items.iter().enumerate() {
                let item_w = (item.chars().count() as f32 * 8.0 + 20.0).max(52.0);
                if x >= cur_x && x <= cur_x + item_w {
                    ctx.state
                        .insert("active_menu".into(), TypedValue::Int(idx as i64));
                    ctx.propose_bind_write(TypedValue::String(item.clone()));
                    if let Ok(act) =
                        ActionRef::parse(&format!("menu:{}", item.to_ascii_lowercase()))
                    {
                        ctx.emitted_actions.push(act);
                    }
                    ctx.emit_node_action();
                    ctx.dirty_paint = true;
                    return true;
                }
                cur_x += item_w + 2.0;
            }
        }
        kind == "pointerdown"
    }
}

struct ContextMenuWidget;

impl WidgetPaintProvider for ContextMenuWidget {
    fn preferred_size(
        &self,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        let count = prop_string_list(props, "options").len().max(1);
        Some((176.0, count as f32 * 28.0 + 10.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("menu")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "ContextMenu",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        push_rect(
            out,
            ctx.rect,
            6.0,
            Some(PaintFill::Solid(pal.surface)),
            Some(StrokeStyle {
                color: pal.border_strong,
                width: 1.0,
            }),
            Some(DropShadow {
                blur: 14.0,
                color: Color::rgba(0, 0, 0, 160),
                offset_x: 0.0,
                offset_y: 6.0,
            }),
        );
        let items = prop_string_list(ctx.props, "options");
        for (idx, item) in items.iter().enumerate() {
            let y = ctx.rect.y + 5.0 + idx as f32 * 28.0;
            push_text(
                out,
                item,
                ctx.rect.x + 14.0,
                y + 14.0,
                12.5,
                400,
                pal.text,
                TextAlign::Left,
                Some((ctx.rect.w - 24.0).max(8.0)),
                "sans",
            );
        }
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerup" && ctx.press_matched {
            let items = prop_string_list(ctx.props, "options");
            let idx = (((y - ctx.rect.y - 5.0).max(0.0)) / 28.0).floor() as usize;
            if let Some(chosen) = items.get(idx) {
                ctx.propose_bind_write(TypedValue::String(chosen.clone()));
                if let Ok(act) =
                    ActionRef::parse(&format!("context:{}", chosen.to_ascii_lowercase()))
                {
                    ctx.emitted_actions.push(act);
                }
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                return true;
            }
        }
        kind == "pointerdown"
    }
}

// ============================================================================
// 14. Dock / TabGroup / Tabs
// ============================================================================

struct TabGroupWidget;

impl TabGroupWidget {
    fn tab_list(props: &IndexMap<String, TypedValue>) -> Vec<String> {
        let t = prop_string_list(props, "tabs");
        if !t.is_empty() {
            return t;
        }
        prop_string_list(props, "options")
    }

    fn active_tab(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        tabs: &[String],
    ) -> String {
        if let Some(TypedValue::String(s)) = props
            .get("active_tab")
            .or_else(|| props.get("value"))
            .or_else(|| state.get("active_tab"))
            .or_else(|| state.get("value"))
        {
            if !s.is_empty() {
                return s.clone();
            }
        }
        tabs.first().cloned().unwrap_or_default()
    }
}

impl WidgetPaintProvider for TabGroupWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((280.0, 32.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("tab_list")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "Tabs",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let tabs = Self::tab_list(ctx.props);
        let active = Self::active_tab(ctx.props, ctx.state, &tabs);
        let strip_h = 30.0f32.min(ctx.rect.h);

        push_rect(
            out,
            ctx.rect,
            prop_f32(ctx.props, "radius").unwrap_or(4.0),
            Some(PaintFill::Solid(
                prop_color(ctx.props, "background").unwrap_or(pal.surface),
            )),
            Some(StrokeStyle {
                color: pal.border,
                width: 1.0,
            }),
            None,
        );
        push_rect(
            out,
            Rect::new(
                ctx.rect.x + 1.0,
                ctx.rect.y + 1.0,
                (ctx.rect.w - 2.0).max(1.0),
                strip_h,
            ),
            0.0,
            Some(PaintFill::Solid(pal.bg)),
            None,
            None,
        );

        let mut x = ctx.rect.x + 4.0;
        for tab in &tabs {
            let tw = (ctx
                .text_measurer
                .cursor_x_for_byte(tab, tab.len(), "sans", 12.0, 600)
                + 28.0)
                .max(74.0);
            let is_act = *tab == active;
            let tr = Rect::new(x, ctx.rect.y + 3.0, tw, (strip_h - 3.0).max(16.0));
            if is_act {
                push_rect(
                    out,
                    tr,
                    4.0,
                    Some(PaintFill::Solid(pal.surface)),
                    None,
                    None,
                );
                push_rect(
                    out,
                    Rect::new(tr.x + 2.0, tr.y, (tr.w - 4.0).max(4.0), 2.0),
                    1.0,
                    Some(PaintFill::Solid(pal.accent)),
                    None,
                    None,
                );
            }
            push_text(
                out,
                tab,
                tr.x + tr.w * 0.5,
                tr.y + tr.h * 0.5,
                12.0,
                if is_act { 600 } else { 400 },
                if is_act { pal.text } else { pal.text_muted },
                TextAlign::Center,
                Some((tr.w - 8.0).max(8.0)),
                "sans",
            );
            x += tw + 2.0;
        }
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        if button == PointerButton::Left
            && kind == "pointerup"
            && ctx.press_matched
            && y <= ctx.rect.y + 32.0
        {
            let tabs = Self::tab_list(ctx.props);
            let mut cur_x = ctx.rect.x + 4.0;
            for tab in &tabs {
                let tw = (ctx
                    .text_measurer
                    .cursor_x_for_byte(tab, tab.len(), "sans", 12.0, 600)
                    + 28.0)
                    .max(74.0);
                if x >= cur_x && x <= cur_x + tw {
                    ctx.state
                        .insert("active_tab".into(), TypedValue::String(tab.clone()));
                    ctx.state
                        .insert("value".into(), TypedValue::String(tab.clone()));
                    ctx.propose_bind_write(TypedValue::String(tab.clone()));
                    ctx.emit_node_action();
                    ctx.dirty_paint = true;
                    return true;
                }
                cur_x += tw + 2.0;
            }
        }
        kind == "pointerdown" && y <= ctx.rect.y + 32.0
    }
}

// ============================================================================
// 15. Splitter
// ============================================================================

struct SplitterWidget;

impl WidgetPaintProvider for SplitterWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((6.0, 6.0))
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("ew-resize")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "Splitter",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let col = if ctx.pressed {
            pal.accent
        } else if ctx.hovered {
            pal.border_strong
        } else {
            pal.border
        };
        push_rect(out, ctx.rect, 2.0, Some(PaintFill::Solid(col)), None, None);
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        _y: f32,
    ) -> bool {
        match kind {
            "pointerdown" if button == PointerButton::Left => {
                ctx.request_capture = Some(true);
                ctx.state
                    .insert("drag_x0".into(), TypedValue::Float(x as f64));
                true
            }
            "pointermove" if ctx.pressed => {
                let ratio = (x / 1200.0).clamp(0.15, 0.85);
                ctx.propose_bind_write(TypedValue::Float(ratio as f64));
                ctx.dirty_layout = true;
                true
            }
            "pointerup" => {
                ctx.request_capture = Some(false);
                true
            }
            _ => false,
        }
    }
}

// ============================================================================
// 16. Dialog / Modal / Popup
// ============================================================================

struct DialogWidget {
    modal_scrim: bool,
}

impl WidgetPaintProvider for DialogWidget {
    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("dialog")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "Dialog",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        if self.modal_scrim {
            push_rect(
                out,
                Rect::new(0.0, 0.0, 4096.0, 4096.0),
                0.0,
                Some(PaintFill::Solid(Color::rgba(8, 10, 14, 145))),
                None,
                None,
            );
        }
        push_rect(
            out,
            ctx.rect,
            8.0,
            Some(PaintFill::Solid(
                prop_color(ctx.props, "background").unwrap_or(pal.surface),
            )),
            Some(StrokeStyle {
                color: pal.border_strong,
                width: 1.0,
            }),
            Some(DropShadow {
                blur: 20.0,
                color: Color::rgba(0, 0, 0, 170),
                offset_x: 0.0,
                offset_y: 8.0,
            }),
        );
        let title = prop_str(ctx.props, "text").unwrap_or("");
        if !title.is_empty() {
            push_rect(
                out,
                Rect::new(
                    ctx.rect.x + 1.0,
                    ctx.rect.y + 1.0,
                    (ctx.rect.w - 2.0).max(1.0),
                    34.0,
                ),
                6.0,
                Some(PaintFill::Solid(pal.surface_alt)),
                None,
                None,
            );
            push_text(
                out,
                title,
                ctx.rect.x + 14.0,
                ctx.rect.y + 18.0,
                13.5,
                600,
                pal.text,
                TextAlign::Left,
                Some((ctx.rect.w - 48.0).max(8.0)),
                "sans",
            );
            push_text(
                out,
                "×",
                ctx.rect.right() - 18.0,
                ctx.rect.y + 18.0,
                14.0,
                700,
                pal.text_muted,
                TextAlign::Center,
                None,
                "sans",
            );
        }
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        if button == PointerButton::Left
            && kind == "pointerup"
            && ctx.press_matched
            && x >= ctx.rect.right() - 32.0
            && y <= ctx.rect.y + 34.0
        {
            ctx.propose_bind_write(TypedValue::Bool(false));
            ctx.emit_node_action();
            ctx.dirty_layout = true;
            return true;
        }
        false
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        if key.key == "Escape" {
            ctx.propose_bind_write(TypedValue::Bool(false));
            ctx.emit_node_action();
            ctx.dirty_layout = true;
            return true;
        }
        false
    }
}

// ============================================================================
// 17. Toolbar & StatusBar
// ============================================================================

struct ChromeBarWidget {
    is_status: bool,
}

impl WidgetPaintProvider for ChromeBarWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((400.0, if self.is_status { 26.0 } else { 38.0 }))
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some(if self.is_status { "status" } else { "toolbar" })
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: if self.is_status {
                "StatusBar"
            } else {
                "Toolbar"
            },
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let bg = prop_color(ctx.props, "background").unwrap_or(if self.is_status {
            pal.bg
        } else {
            pal.surface
        });
        push_rect(out, ctx.rect, 0.0, Some(PaintFill::Solid(bg)), None, None);
        let line_y = if self.is_status {
            ctx.rect.y
        } else {
            ctx.rect.bottom()
        };
        out.push(DisplayCmd::DrawLine {
            x1: ctx.rect.x,
            y1: line_y,
            x2: ctx.rect.right(),
            y2: line_y,
            stroke: StrokeStyle {
                color: pal.border,
                width: 1.0,
            },
        });
        if let Some(txt) = prop_str(ctx.props, "text") {
            let size = prop_f32(ctx.props, "font").unwrap_or(11.5);
            push_text(
                out,
                txt,
                ctx.rect.x + 12.0,
                ctx.rect.y + ctx.rect.h * 0.5,
                size,
                400,
                prop_color(ctx.props, "color").unwrap_or(pal.text_muted),
                TextAlign::Left,
                Some((ctx.rect.w - 24.0).max(8.0)),
                if self.is_status { "monospace" } else { "sans" },
            );
        }
    }
}

// ============================================================================
// 18. Progress, Badge, Divider
// ============================================================================

struct ProgressWidget;

impl WidgetPaintProvider for ProgressWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((180.0, 14.0))
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("progress_indicator")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "Progress",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let min = prop_f32(ctx.props, "min").unwrap_or(0.0);
        let max = prop_f32(ctx.props, "max").unwrap_or(100.0);
        let val = prop_f32(ctx.props, "value").unwrap_or(0.0);
        let frac = ((val - min) / (max - min).max(1e-4)).clamp(0.0, 1.0);
        let rad = prop_f32(ctx.props, "radius").unwrap_or(ctx.rect.h * 0.5);
        push_rect(
            out,
            ctx.rect,
            rad,
            Some(PaintFill::Solid(pal.input_bg)),
            Some(StrokeStyle {
                color: pal.border,
                width: 1.0,
            }),
            None,
        );
        let fw = ctx.rect.w * frac;
        if fw > 1.0 {
            let fill_col = prop_color(ctx.props, "color").unwrap_or(pal.accent);
            push_rect(
                out,
                Rect::new(ctx.rect.x, ctx.rect.y, fw, ctx.rect.h),
                rad,
                Some(PaintFill::LinearGradient {
                    rect: ctx.rect,
                    gradient: LinearGradient {
                        angle_deg: 0.0,
                        stops: vec![
                            GradientStop {
                                offset: 0.0,
                                color: fill_col,
                            },
                            GradientStop {
                                offset: 1.0,
                                color: brighten(fill_col, 24),
                            },
                        ],
                    },
                }),
                None,
                None,
            );
        }
    }
}

struct BadgeWidget;

impl WidgetPaintProvider for BadgeWidget {
    fn preferred_size(
        &self,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        let lbl = prop_str(props, "text").unwrap_or("OK");
        Some(((lbl.chars().count() as f32 * 7.2 + 18.0).max(36.0), 22.0))
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "Badge",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let col = prop_color(ctx.props, "background").unwrap_or(with_alpha(pal.accent, 52));
        let txt_col = prop_color(ctx.props, "color").unwrap_or(pal.accent_hover);
        push_rect(
            out,
            ctx.rect,
            prop_f32(ctx.props, "radius").unwrap_or(ctx.rect.h * 0.5),
            Some(PaintFill::Solid(col)),
            Some(StrokeStyle {
                color: with_alpha(txt_col, 130),
                width: 1.0,
            }),
            None,
        );
        push_text(
            out,
            prop_str(ctx.props, "text").unwrap_or(""),
            ctx.rect.x + ctx.rect.w * 0.5,
            ctx.rect.y + ctx.rect.h * 0.5,
            prop_f32(ctx.props, "font").unwrap_or(11.0),
            600,
            txt_col,
            TextAlign::Center,
            Some((ctx.rect.w - 8.0).max(8.0)),
            "sans",
        );
    }
}

struct DividerWidget;

impl WidgetPaintProvider for DividerWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((1.0, 1.0))
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "Divider",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let col = prop_color(ctx.props, "color")
            .or_else(|| prop_color(ctx.props, "border"))
            .unwrap_or(pal.border);
        if ctx.rect.w >= ctx.rect.h {
            let y = ctx.rect.y + ctx.rect.h * 0.5;
            out.push(DisplayCmd::DrawLine {
                x1: ctx.rect.x,
                y1: y,
                x2: ctx.rect.right(),
                y2: y,
                stroke: StrokeStyle {
                    color: col,
                    width: 1.0,
                },
            });
        } else {
            let x = ctx.rect.x + ctx.rect.w * 0.5;
            out.push(DisplayCmd::DrawLine {
                x1: x,
                y1: ctx.rect.y,
                x2: x,
                y2: ctx.rect.bottom(),
                stroke: StrokeStyle {
                    color: col,
                    width: 1.0,
                },
            });
        }
    }
}

// ============================================================================
// 19. ColorPicker (Interactive Swatches + Live Hex Readout)
// ============================================================================

const COLOR_SWATCHES: [&str; 8] = [
    "#4286d6", "#2ec4b6", "#3ec480", "#e8a834", "#e04c54", "#9b6df2", "#e2e6ef", "#232834",
];

struct ColorPickerWidget;

impl WidgetPaintProvider for ColorPickerWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((240.0, 34.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "ColorPicker",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let cur_hex = ctx
            .props
            .get("value")
            .or_else(|| ctx.state.get("value"))
            .and_then(|v| match v {
                TypedValue::String(s) => Some(s.clone()),
                TypedValue::Color(c) => Some(c.to_hex()),
                _ => None,
            })
            .unwrap_or_else(|| COLOR_SWATCHES[0].to_string());
        let cur_col = Color::parse(&cur_hex).unwrap_or(pal.accent);
        push_rect(
            out,
            ctx.rect,
            4.0,
            Some(PaintFill::Solid(pal.input_bg)),
            Some(StrokeStyle {
                color: pal.border,
                width: 1.0,
            }),
            None,
        );
        let sw_size = (ctx.rect.h - 10.0).clamp(14.0, 22.0);
        let mut x = ctx.rect.x + 6.0;
        for hex in COLOR_SWATCHES {
            let c = Color::parse(hex).unwrap_or(pal.accent);
            let active = hex.eq_ignore_ascii_case(&cur_hex);
            push_rect(
                out,
                Rect::new(
                    x,
                    ctx.rect.y + (ctx.rect.h - sw_size) * 0.5,
                    sw_size,
                    sw_size,
                ),
                4.0,
                Some(PaintFill::Solid(c)),
                if active {
                    Some(StrokeStyle {
                        color: Color::WHITE,
                        width: 2.0,
                    })
                } else {
                    None
                },
                None,
            );
            x += sw_size + 4.0;
        }
        push_rect(
            out,
            Rect::new(
                ctx.rect.right() - 78.0,
                ctx.rect.y + 5.0,
                14.0,
                ctx.rect.h - 10.0,
            ),
            3.0,
            Some(PaintFill::Solid(cur_col)),
            None,
            None,
        );
        push_text(
            out,
            cur_hex,
            ctx.rect.right() - 6.0,
            ctx.rect.y + ctx.rect.h * 0.5,
            11.0,
            500,
            pal.text_muted,
            TextAlign::Right,
            Some(60.0),
            "monospace",
        );
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        _y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerup" && ctx.press_matched {
            let sw_size = (ctx.rect.h - 10.0).clamp(14.0, 22.0);
            let idx = (((x - ctx.rect.x - 6.0).max(0.0)) / (sw_size + 4.0)).floor() as usize;
            if let Some(&hex) = COLOR_SWATCHES.get(idx) {
                ctx.state
                    .insert("value".into(), TypedValue::String(hex.to_string()));
                ctx.propose_bind_write(TypedValue::String(hex.to_string()));
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                return true;
            }
        }
        kind == "pointerdown"
    }
}

// ============================================================================
// 20. FilePicker (Wired to Native `rfd` / Mock `FileDialogService`)
// ============================================================================

struct FilePickerWidget;

impl WidgetPaintProvider for FilePickerWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((280.0, 30.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "FilePicker",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let btn_w = 82.0f32.min(ctx.rect.w * 0.4);
        let field_r = Rect::new(
            ctx.rect.x,
            ctx.rect.y,
            (ctx.rect.w - btn_w - 6.0).max(20.0),
            ctx.rect.h,
        );
        let btn_r = Rect::new(field_r.right() + 6.0, ctx.rect.y, btn_w, ctx.rect.h);
        push_rect(
            out,
            field_r,
            4.0,
            Some(PaintFill::Solid(pal.input_bg)),
            Some(StrokeStyle {
                color: pal.border,
                width: 1.0,
            }),
            None,
        );
        let cur_path = ctx
            .props
            .get("value")
            .or_else(|| ctx.state.get("value"))
            .and_then(|v| match v {
                TypedValue::String(s) => Some(s.as_str()),
                _ => None,
            })
            .unwrap_or("");
        let display_raw = if cur_path.is_empty() {
            prop_str(ctx.props, "placeholder").unwrap_or("Select file...")
        } else {
            cur_path
        };
        let avail_w = (field_r.w - 16.0).max(16.0);
        let display_fit = if ctx.text_measurer.cursor_x_for_byte(
            display_raw,
            display_raw.len(),
            "monospace",
            12.0,
            400,
        ) <= avail_w
        {
            display_raw.to_string()
        } else {
            // Single-line tail-preserving path truncation (keeps filename legible, never wraps!)
            let chars: Vec<char> = display_raw.chars().collect();
            let mut best = String::from("...");
            for start in (0..chars.len()).rev() {
                let cand = format!("...{}", chars[start..].iter().collect::<String>());
                if ctx
                    .text_measurer
                    .cursor_x_for_byte(&cand, cand.len(), "monospace", 12.0, 400)
                    <= avail_w
                {
                    best = cand;
                } else {
                    break;
                }
            }
            best
        };
        let mut field_cmds = Vec::with_capacity(1);
        push_text(
            &mut field_cmds,
            &display_fit,
            field_r.x + 8.0,
            field_r.y + field_r.h * 0.5,
            12.0,
            400,
            if cur_path.is_empty() {
                pal.text_muted
            } else {
                pal.text
            },
            TextAlign::Left,
            None,
            "monospace",
        );
        out.push(DisplayCmd::Clip {
            shape: Shape::rect(
                field_r.x + 1.0,
                field_r.y + 1.0,
                (field_r.w - 2.0).max(1.0),
                (field_r.h - 2.0).max(1.0),
            ),
            rule: FillRule::EvenOdd,
            children: field_cmds,
        });
        push_rect(
            out,
            btn_r,
            4.0,
            Some(PaintFill::Solid(if ctx.hovered {
                pal.surface
            } else {
                pal.surface_alt
            })),
            Some(StrokeStyle {
                color: if ctx.hovered { pal.accent } else { pal.border },
                width: 1.0,
            }),
            None,
        );
        push_text(
            out,
            prop_str(ctx.props, "text").unwrap_or("Browse"),
            btn_r.x + btn_r.w * 0.5,
            btn_r.y + btn_r.h * 0.5,
            12.0,
            600,
            pal.text,
            TextAlign::Center,
            None,
            "sans",
        );
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerup" && ctx.press_matched {
            ctx.request_file_dialog = Some(FileDialogRequest {
                author_id: ctx.author_id.to_string(),
                bind_path: ctx.bind_path.map(String::from),
                mode: prop_str(ctx.props, "mode")
                    .unwrap_or("open_file")
                    .to_string(),
                title: prop_str(ctx.props, "text")
                    .unwrap_or("Select File")
                    .to_string(),
            });
            ctx.dirty_paint = true;
            return true;
        }
        kind == "pointerdown"
    }
}

// ============================================================================
// 21. Chart & Donut (Reusable Data-Driven Telemetry / Analytics Widgets)
// ============================================================================

struct ChartWidget;

impl WidgetPaintProvider for ChartWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((320.0, 160.0))
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "Chart",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        push_rect(
            out,
            ctx.rect,
            prop_f32(ctx.props, "radius").unwrap_or(6.0),
            Some(PaintFill::Solid(
                prop_color(ctx.props, "background").unwrap_or(pal.surface),
            )),
            Some(StrokeStyle {
                color: pal.border,
                width: 1.0,
            }),
            None,
        );
        let title = prop_str(ctx.props, "text").unwrap_or("Telemetry");
        let unit = prop_str(ctx.props, "unit").unwrap_or("");
        let stroke_col = prop_color(ctx.props, "color").unwrap_or(pal.accent_hover);
        let data = prop_f32_list(ctx.props, "series");
        let latest = data.last().copied().unwrap_or(0.0);
        let readout = if unit.is_empty() {
            format!("{latest:.1}")
        } else {
            format!("{latest:.1} {unit}")
        };

        push_text(
            out,
            title,
            ctx.rect.x + 12.0,
            ctx.rect.y + 16.0,
            12.0,
            600,
            pal.text,
            TextAlign::Left,
            Some((ctx.rect.w - 110.0).max(20.0)),
            "sans",
        );
        push_text(
            out,
            readout,
            ctx.rect.right() - 12.0,
            ctx.rect.y + 16.0,
            12.0,
            600,
            stroke_col,
            TextAlign::Right,
            Some(96.0),
            "monospace",
        );

        let y_axis_w = 38.0;
        let x_axis_h = 20.0;
        let plot = Rect::new(
            ctx.rect.x + y_axis_w + 6.0,
            ctx.rect.y + 30.0,
            (ctx.rect.w - y_axis_w - 18.0).max(16.0),
            (ctx.rect.h - 30.0 - x_axis_h - 6.0).max(16.0),
        );

        let min_v = prop_f32(ctx.props, "min")
            .unwrap_or_else(|| data.iter().copied().fold(f32::INFINITY, f32::min).min(0.0));
        let max_v = prop_f32(ctx.props, "max").unwrap_or_else(|| {
            data.iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max)
                .max(min_v + 1.0)
        });
        let span = (max_v - min_v).max(1e-3);

        // Horizontal gridlines + Y-axis tick values (`M8.5`)
        for i in 0..=2 {
            let frac = i as f32 / 2.0;
            let gy = plot.y + plot.h * frac;
            let tick_val = max_v - frac * span;
            out.push(DisplayCmd::DrawLine {
                x1: plot.x,
                y1: gy,
                x2: plot.right(),
                y2: gy,
                stroke: StrokeStyle {
                    color: with_alpha(pal.border, 115),
                    width: 1.0,
                },
            });
            push_text(
                out,
                format!("{tick_val:.0}"),
                plot.x - 5.0,
                gy,
                10.0,
                400,
                pal.text_muted,
                TextAlign::Right,
                Some(y_axis_w),
                "monospace",
            );
        }

        // Optional warning & critical threshold lines (`warn_line`, `crit_line`, `M8.5`)
        for (prop_k, line_col, tag) in [
            ("warn_line", pal.warning, "WARN"),
            ("crit_line", pal.danger, "LIMIT"),
        ] {
            if let Some(lim) = prop_f32(ctx.props, prop_k) {
                let norm = ((lim - min_v) / span).clamp(0.0, 1.0);
                let ly = plot.bottom() - norm * plot.h;
                out.push(DisplayCmd::DrawLine {
                    x1: plot.x,
                    y1: ly,
                    x2: plot.right(),
                    y2: ly,
                    stroke: StrokeStyle {
                        color: with_alpha(line_col, 195),
                        width: 1.2,
                    },
                });
                push_text(
                    out,
                    format!("{tag} {lim:.0}"),
                    plot.right() - 4.0,
                    (ly - 8.0).max(plot.y + 6.0),
                    9.5,
                    600,
                    line_col,
                    TextAlign::Right,
                    Some(68.0),
                    "monospace",
                );
            }
        }

        if data.len() >= 2 {
            let step_x = plot.w / (data.len() - 1) as f32;

            let mut poly = Vec::with_capacity(data.len() + 2);
            poly.push([plot.x, plot.bottom()]);
            let mut pts = Vec::with_capacity(data.len());
            for (i, &v) in data.iter().enumerate() {
                let px = plot.x + i as f32 * step_x;
                let norm = ((v - min_v) / span).clamp(0.0, 1.0);
                let py = plot.bottom() - norm * plot.h;
                pts.push([px, py]);
                poly.push([px, py]);
            }
            poly.push([plot.right(), plot.bottom()]);
            out.push(DisplayCmd::DrawGeometry {
                shape: Shape::polygon(poly),
                fill: Some(PaintFill::Solid(with_alpha(stroke_col, 42))),
                stroke: None,
                shadow: None,
                antialias: true,
            });
            for pair in pts.windows(2) {
                out.push(DisplayCmd::DrawLine {
                    x1: pair[0][0],
                    y1: pair[0][1],
                    x2: pair[1][0],
                    y2: pair[1][1],
                    stroke: StrokeStyle {
                        color: stroke_col,
                        width: 2.0,
                    },
                });
            }
            if let Some(&[lx, ly]) = pts.last() {
                out.push(DisplayCmd::DrawGeometry {
                    shape: Shape::circle(lx, ly, 4.0),
                    fill: Some(PaintFill::Solid(Color::WHITE)),
                    stroke: Some(StrokeStyle {
                        color: stroke_col,
                        width: 2.0,
                    }),
                    shadow: None,
                    antialias: true,
                });
            }
        }

        // X-axis time labels (`x_labels` or default `-60s | -30s | now`, `M8.5`)
        let x_spec = prop_str(ctx.props, "x_labels").unwrap_or("-60s|-30s|now");
        let x_ticks: Vec<&str> = x_spec
            .split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if !x_ticks.is_empty() {
            let last_i = x_ticks.len().saturating_sub(1).max(1);
            for (i, lbl) in x_ticks.iter().enumerate() {
                let align = if i == 0 {
                    TextAlign::Left
                } else if i + 1 == x_ticks.len() {
                    TextAlign::Right
                } else {
                    TextAlign::Center
                };
                let tx = plot.x + plot.w * (i as f32 / last_i as f32);
                push_text(
                    out,
                    *lbl,
                    tx,
                    ctx.rect.bottom() - 10.0,
                    10.0,
                    400,
                    pal.text_muted,
                    align,
                    Some(56.0),
                    "monospace",
                );
            }
        }
    }
}

struct DonutWidget;

impl WidgetPaintProvider for DonutWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((140.0, 140.0))
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("progress_indicator")
    }

    fn emit_display_cmds(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        out: &mut Vec<DisplayCmd>,
    ) {
        let ctx = WidgetPaintCtx {
            author_id: "",
            kind: "Donut",
            rect,
            props,
            state,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
            text_measurer: &FALLBACK_MEASURER,
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let min = prop_f32(ctx.props, "min").unwrap_or(0.0);
        let max = prop_f32(ctx.props, "max").unwrap_or(100.0);
        let val = prop_f32(ctx.props, "value").unwrap_or(0.0);
        let frac = ((val - min) / (max - min).max(1e-4)).clamp(0.0, 1.0);
        let ring_col = prop_color(ctx.props, "color").unwrap_or(pal.accent);

        push_rect(
            out,
            ctx.rect,
            prop_f32(ctx.props, "radius").unwrap_or(8.0),
            Some(PaintFill::Solid(
                prop_color(ctx.props, "background").unwrap_or(pal.surface),
            )),
            Some(StrokeStyle {
                color: pal.border,
                width: 1.0,
            }),
            None,
        );
        let cx = ctx.rect.x + ctx.rect.w * 0.5;
        let has_lbl = prop_str(ctx.props, "text").is_some_and(|s| !s.is_empty());
        let cy = ctx.rect.y + ctx.rect.h * 0.5 - if has_lbl { 10.0 } else { 0.0 };
        let r = (ctx
            .rect
            .w
            .min(ctx.rect.h - if has_lbl { 22.0 } else { 0.0 })
            * 0.34)
            .max(16.0);
        let sw = (r * 0.22).clamp(5.0, 11.0);
        // Closed seamless track ring (`M8.5` — no 0.5-deg gap!)
        out.push(DisplayCmd::DrawArc {
            cx,
            cy,
            r,
            start_deg: -90.0,
            end_deg: 272.0,
            stroke: StrokeStyle {
                color: pal.input_bg,
                width: sw,
            },
        });
        if frac > 0.005 {
            out.push(DisplayCmd::DrawArc {
                cx,
                cy,
                r,
                start_deg: -90.0,
                end_deg: -90.0 + frac * 360.0,
                stroke: StrokeStyle {
                    color: ring_col,
                    width: sw,
                },
            });
        }
        let pct_str = format!("{}%", (frac * 100.0).round() as i32);
        push_text(
            out,
            pct_str,
            cx,
            cy,
            (r * 0.44).clamp(12.0, 22.0),
            700,
            pal.text,
            TextAlign::Center,
            None,
            "monospace",
        );
        if let Some(lbl) = prop_str(ctx.props, "text") {
            push_text(
                out,
                lbl,
                cx,
                ctx.rect.bottom() - 16.0,
                11.5,
                500,
                pal.text_muted,
                TextAlign::Center,
                Some((ctx.rect.w - 16.0).max(8.0)),
                "sans",
            );
        }
    }
}
