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
    fixed_visible_range, ActionRef, Color, CompositeChildLayer, DisplayCmd, DragPayload,
    DropShadow, FileDialogRequest, FillRule, GradientStop, HeuristicTextMeasurer, Length,
    LinearGradient, MeshVertex, PaintFill, PointerButton, Rect, ResourceHandle, Shape, StrokeStyle,
    TextAlign, TextMeasurer, TypedValue, UiKeyEvent, WidgetEventCtx, WidgetPaintCtx,
    WidgetPaintProvider, WidgetPaintRegistry,
};
use indexmap::IndexMap;
use std::borrow::Cow;
use std::sync::{Arc, LazyLock};
use unicode_segmentation::UnicodeSegmentation;

static FALLBACK_MEASURER: HeuristicTextMeasurer = HeuristicTextMeasurer;
static EMPTY_TEXTURE_SIZES: LazyLock<IndexMap<u32, (u32, u32)>> = LazyLock::new(IndexMap::new);

/// Register the complete standard desktop/game/HMI widget catalog on a `WidgetPaintRegistry` (`M8.2`).
pub fn register_standard_widgets(reg: &mut WidgetPaintRegistry) {
    reg.register("Button", Arc::new(ButtonWidget));
    reg.register("Checkbox", Arc::new(CheckboxWidget { as_switch: false }));
    reg.register("Toggle", Arc::new(CheckboxWidget { as_switch: true }));
    reg.register("RadioButton", Arc::new(RadioButtonWidget));
    reg.register("Slider", Arc::new(SliderWidget));
    reg.register("NumberInput", Arc::new(NumberInputWidget));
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
    reg.register("Dock", Arc::new(DockWidget));
    reg.register("DockView", Arc::new(DockWidget));
    reg.register("TabGroup", Arc::new(TabGroupWidget));
    reg.register("Tabs", Arc::new(TabGroupWidget));
    reg.register("Splitter", Arc::new(SplitterWidget));
    reg.register("Dialog", Arc::new(DialogWidget { modal_scrim: true }));
    reg.register("Modal", Arc::new(DialogWidget { modal_scrim: true }));
    reg.register("Popup", Arc::new(PopupWidget));
    reg.register("FloatingWindow", Arc::new(FloatingWindowWidget));
    reg.register("Toolbar", Arc::new(ChromeBarWidget { is_status: false }));
    reg.register("StatusBar", Arc::new(ChromeBarWidget { is_status: true }));
    reg.register("Progress", Arc::new(ProgressWidget));
    reg.register("Badge", Arc::new(BadgeWidget));
    reg.register("Divider", Arc::new(DividerWidget));
    reg.register("ColorPicker", Arc::new(ColorPickerWidget));
    reg.register("FilePicker", Arc::new(FilePickerWidget));
    reg.register("Chart", Arc::new(ChartWidget));
    reg.register("Donut", Arc::new(DonutWidget));
    reg.register("Collapsible", Arc::new(CollapsibleWidget));
    reg.register("Spinner", Arc::new(SpinnerWidget));
    reg.register("Link", Arc::new(LinkWidget));
    reg.register("Image", Arc::new(ImageWidget));
    reg.register("TileGrid", Arc::new(TileGridWidget));
    reg.register("GridView", Arc::new(TileGridWidget));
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

fn parse_uv_value(val: Option<&TypedValue>) -> Rect {
    match val {
        Some(TypedValue::Rect(r)) => *r,
        Some(TypedValue::List(items)) if items.len() >= 4 => {
            let x = items[0].as_f64().unwrap_or(0.0) as f32;
            let y = items[1].as_f64().unwrap_or(0.0) as f32;
            let w = items[2].as_f64().unwrap_or(1.0) as f32;
            let h = items[3].as_f64().unwrap_or(1.0) as f32;
            Rect::new(x, y, w.max(0.001), h.max(0.001))
        }
        Some(TypedValue::String(s)) => {
            let nums: Vec<f32> = s
                .split([',', ' ', '|'])
                .filter_map(|p| p.trim().parse::<f32>().ok())
                .collect();
            if nums.len() >= 4 {
                Rect::new(nums[0], nums[1], nums[2].max(0.001), nums[3].max(0.001))
            } else {
                Rect::new(0.0, 0.0, 1.0, 1.0)
            }
        }
        _ => Rect::new(0.0, 0.0, 1.0, 1.0),
    }
}

fn prop_nonneg_u32(props: &IndexMap<String, TypedValue>, key: &str) -> Option<u32> {
    props.get(key).and_then(|v| match v {
        TypedValue::Int(i) if *i >= 0 => Some(*i as u32),
        TypedValue::Float(f) if f.is_finite() && *f >= 0.0 => Some(*f as u32),
        _ => None,
    })
}

fn prop_u32(props: &IndexMap<String, TypedValue>, key: &str) -> Option<u32> {
    props.get(key).and_then(|v| match v {
        TypedValue::Int(i) if *i > 0 => Some(*i as u32),
        TypedValue::Float(f) if *f >= 1.0 => Some(*f as u32),
        _ => None,
    })
}

fn emit_icon_cmd(
    out: &mut Vec<DisplayCmd>,
    dst: Rect,
    tex_id: Option<u32>,
    uv: Rect,
    tint: Color,
    glyph_icon: Option<&str>,
    glyph_size: f32,
) {
    if let Some(id) = tex_id.filter(|&v| v > 0) {
        out.push(DisplayCmd::DrawImage {
            texture: ResourceHandle::new(id, 1),
            src_rect: uv,
            dst_rect: dst,
            tint,
            nine_slice: None,
        });
    } else if let Some(sym) = glyph_icon.filter(|s| !s.is_empty()) {
        push_text(
            out,
            sym,
            dst.x + dst.w * 0.5,
            dst.y + dst.h * 0.5,
            glyph_size,
            700,
            tint,
            TextAlign::Center,
            None,
            "monospace",
        );
    }
}

fn rec_str<'a>(rec: &'a IndexMap<String, TypedValue>, key: &str) -> Option<&'a str> {
    rec.get(key).and_then(TypedValue::as_str)
}

fn rec_color(rec: &IndexMap<String, TypedValue>, key: &str) -> Option<Color> {
    rec.get(key).and_then(|v| match v {
        TypedValue::Color(c) => Some(*c),
        TypedValue::String(s) => Color::parse(s).ok(),
        _ => None,
    })
}

fn rec_bool(rec: &IndexMap<String, TypedValue>, key: &str) -> Option<bool> {
    rec.get(key).and_then(TypedValue::as_bool)
}

fn rec_u32(rec: &IndexMap<String, TypedValue>, key: &str) -> Option<u32> {
    rec.get(key).and_then(|v| match v {
        TypedValue::Int(i) if *i > 0 => Some(*i as u32),
        TypedValue::Float(f) if *f >= 1.0 => Some(*f as u32),
        _ => None,
    })
}

fn state_string_list(state: &IndexMap<String, TypedValue>, key: &str) -> Vec<String> {
    match state.get(key) {
        Some(TypedValue::List(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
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
        state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        self.preferred_size_measured(props, state, &FALLBACK_MEASURER)
    }

    fn preferred_size_measured(
        &self,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
        measurer: &dyn TextMeasurer,
    ) -> Option<(f32, f32)> {
        let label = prop_str(props, "text").unwrap_or("Button");
        let size = prop_f32(props, "font").unwrap_or(13.0);
        let weight = prop_f32(props, "weight").unwrap_or(600.0) as u16;
        let font_family = prop_str(props, "font_family").unwrap_or("sans");
        let pad_x = prop_f32(props, "padding").unwrap_or(10.0);
        let has_icon = prop_u32(props, "icon_texture").is_some()
            || prop_str(props, "icon").is_some_and(|s| !s.is_empty());
        let has_right_icon = prop_u32(props, "right_icon_texture").is_some()
            || prop_str(props, "right_icon").is_some_and(|s| !s.is_empty());
        let icon_extra = if has_icon {
            prop_f32(props, "icon_size").unwrap_or(16.0)
                + if label.is_empty() && !has_right_icon {
                    14.0
                } else {
                    8.0
                }
        } else {
            0.0
        };
        let right_icon_extra = if has_right_icon {
            prop_f32(props, "right_icon_size").unwrap_or(14.0)
                + if label.is_empty() && !has_icon {
                    14.0
                } else {
                    8.0
                }
        } else {
            0.0
        };
        let total_icon_extra = icon_extra + right_icon_extra;
        let (w, h) = if label.is_empty() && (has_icon || has_right_icon) {
            (total_icon_extra.max(30.0), 30.0)
        } else {
            let (tw, th) = measurer.measure_text_weighted(label, font_family, size, weight, None);
            (
                (tw + pad_x * 2.0 + total_icon_extra).max(32.0),
                (th + 10.0).max(28.0),
            )
        };
        Some((w, h))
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
        let font_family = prop_str(ctx.props, "font_family").unwrap_or("sans");
        let icon_tex = prop_u32(ctx.props, "icon_texture");
        let icon_glyph = prop_str(ctx.props, "icon").filter(|s| !s.is_empty());
        let has_icon = icon_tex.is_some() || icon_glyph.is_some();
        let right_icon_tex = prop_u32(ctx.props, "right_icon_texture");
        let right_icon_glyph = prop_str(ctx.props, "right_icon").filter(|s| !s.is_empty());
        let has_right_icon = right_icon_tex.is_some() || right_icon_glyph.is_some();
        let align = match prop_str(ctx.props, "text_align") {
            Some("left") | Some("start") => TextAlign::Left,
            Some("right") | Some("end") => TextAlign::Right,
            _ => TextAlign::Center,
        };
        let pad_x = prop_f32(ctx.props, "padding")
            .unwrap_or(8.0)
            .clamp(4.0, 24.0);
        let gap = 6.0;
        let icon_sz = if has_icon {
            prop_f32(ctx.props, "icon_size")
                .unwrap_or(16.0)
                .min((r.h - 6.0).max(10.0))
        } else {
            0.0
        };
        let right_icon_sz = if has_right_icon {
            prop_f32(ctx.props, "right_icon_size")
                .unwrap_or(14.0)
                .min((r.h - 6.0).max(10.0))
        } else {
            0.0
        };

        let emit_left = |x: f32, out: &mut Vec<DisplayCmd>| {
            if has_icon {
                let uv = parse_uv_value(ctx.props.get("icon_uv"));
                let tint = prop_color(ctx.props, "icon_tint").unwrap_or(if icon_tex.is_some() {
                    if ctx.disabled {
                        with_alpha(Color::WHITE, 130)
                    } else {
                        Color::WHITE
                    }
                } else {
                    color
                });
                let dst = Rect::new(x, r.y + (r.h - icon_sz) * 0.5, icon_sz, icon_sz);
                emit_icon_cmd(
                    out,
                    dst,
                    icon_tex,
                    uv,
                    tint,
                    icon_glyph,
                    if label.is_empty() { size } else { size * 0.95 },
                );
            }
        };
        let emit_right = |x: f32, out: &mut Vec<DisplayCmd>| {
            if has_right_icon {
                let uv = parse_uv_value(ctx.props.get("right_icon_uv"));
                let tint = prop_color(ctx.props, "right_icon_tint").unwrap_or(
                    if right_icon_tex.is_some() {
                        if ctx.disabled {
                            with_alpha(Color::WHITE, 130)
                        } else {
                            Color::WHITE
                        }
                    } else {
                        color
                    },
                );
                let dst = Rect::new(
                    x,
                    r.y + (r.h - right_icon_sz) * 0.5,
                    right_icon_sz,
                    right_icon_sz,
                );
                emit_icon_cmd(
                    out,
                    dst,
                    right_icon_tex,
                    uv,
                    tint,
                    right_icon_glyph,
                    if label.is_empty() { size } else { size * 0.92 },
                );
            }
        };

        if label.is_empty() {
            if has_icon && has_right_icon {
                let total_w = icon_sz + gap + right_icon_sz;
                let sx = r.x + ((r.w - total_w) * 0.5).max(4.0);
                emit_left(sx, out);
                emit_right(sx + icon_sz + gap, out);
            } else if has_icon {
                emit_left(r.x + (r.w - icon_sz) * 0.5, out);
            } else if has_right_icon {
                emit_right(r.x + (r.w - right_icon_sz) * 0.5, out);
            }
        } else if !has_icon && !has_right_icon {
            let max_w = (r.w - pad_x * 2.0 + 4.0).min(r.w - 4.0).max(8.0);
            let tx = match align {
                TextAlign::Left => r.x + pad_x,
                TextAlign::Right => r.right() - pad_x,
                TextAlign::Center => r.x + r.w * 0.5,
            };
            push_text(
                out,
                label,
                tx,
                r.y + r.h * 0.5,
                size,
                weight,
                color,
                align,
                Some(max_w),
                font_family,
            );
        } else {
            let left_slot = if has_icon { icon_sz + gap } else { 0.0 };
            let right_slot = if has_right_icon {
                right_icon_sz + gap
            } else {
                0.0
            };
            let avail_text_w = (r.w - pad_x * 2.0 - left_slot - right_slot).max(8.0);
            let (measured_tw, _) =
                ctx.text_measurer
                    .measure_text_weighted(label, font_family, size, weight, None);
            let text_w = measured_tw.min(avail_text_w);
            match align {
                TextAlign::Left => {
                    let mut cx = r.x + pad_x;
                    if has_icon {
                        emit_left(cx, out);
                        cx += left_slot;
                    }
                    push_text(
                        out,
                        label,
                        cx,
                        r.y + r.h * 0.5,
                        size,
                        weight,
                        color,
                        TextAlign::Left,
                        Some(avail_text_w),
                        font_family,
                    );
                    if has_right_icon {
                        emit_right((r.right() - pad_x - right_icon_sz).max(cx), out);
                    }
                }
                TextAlign::Right => {
                    let mut rx = r.right() - pad_x;
                    if has_right_icon {
                        emit_right(rx - right_icon_sz, out);
                        rx -= right_slot;
                    }
                    push_text(
                        out,
                        label,
                        rx,
                        r.y + r.h * 0.5,
                        size,
                        weight,
                        color,
                        TextAlign::Right,
                        Some(avail_text_w),
                        font_family,
                    );
                    if has_icon {
                        emit_left((r.x + pad_x).min(rx - text_w - left_slot), out);
                    }
                }
                TextAlign::Center => {
                    let total_w = left_slot + text_w + right_slot;
                    let mut cx = r.x + ((r.w - total_w) * 0.5).max(pad_x * 0.5);
                    if has_icon {
                        emit_left(cx, out);
                        cx += left_slot;
                    }
                    push_text(
                        out,
                        label,
                        cx,
                        r.y + r.h * 0.5,
                        size,
                        weight,
                        color,
                        TextAlign::Left,
                        Some((r.right() - cx - right_slot - 4.0).max(8.0)),
                        font_family,
                    );
                    if has_right_icon {
                        emit_right(
                            (cx + text_w + gap).min(r.right() - right_icon_sz - 4.0),
                            out,
                        );
                    }
                }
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
        state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        self.preferred_size_measured(props, state, &FALLBACK_MEASURER)
    }

    fn preferred_size_measured(
        &self,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
        measurer: &dyn TextMeasurer,
    ) -> Option<(f32, f32)> {
        let label = prop_label(props);
        let size = prop_f32(props, "font").unwrap_or(13.0);
        let extra = if self.as_switch { 48.0 } else { 28.0 };
        let tw = if label.is_empty() {
            0.0
        } else {
            measurer
                .measure_text_weighted(label, "sans", size, 400, None)
                .0
                + 8.0
        };
        Some(((extra + tw).max(extra), 26.0))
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
            let indeterminate = prop_bool(ctx.props, "indeterminate").unwrap_or(false);
            let active_fill = checked || indeterminate;
            push_rect(
                out,
                bx,
                4.0,
                Some(PaintFill::Solid(if active_fill {
                    pal.accent
                } else {
                    pal.input_bg
                })),
                Some(StrokeStyle {
                    color: if ctx.focus_visible || active_fill {
                        pal.accent_hover
                    } else {
                        pal.border_strong
                    },
                    width: if ctx.focus_visible { 1.5 } else { 1.0 },
                }),
                None,
            );
            if indeterminate {
                out.push(DisplayCmd::DrawLine {
                    x1: bx.x + 4.0,
                    y1: bx.y + bs * 0.5,
                    x2: bx.right() - 4.0,
                    y2: bx.y + bs * 0.5,
                    stroke: StrokeStyle {
                        color: Color::WHITE,
                        width: 2.2,
                    },
                });
            } else if checked {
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
    fn show_value(props: &IndexMap<String, TypedValue>) -> bool {
        prop_bool(props, "show_value").unwrap_or(true)
    }

    fn track_geom(rect: Rect, props: &IndexMap<String, TypedValue>) -> (f32, f32) {
        let track_x = rect.x + 8.0;
        let reserve_right = if Self::show_value(props) { 60.0 } else { 16.0 };
        let track_w = (rect.w - reserve_right).max(24.0);
        (track_x, track_w)
    }

    fn bounds_and_val(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> (f32, f32, f32, f32) {
        let min = prop_f32(props, "min").unwrap_or(0.0);
        let max = prop_f32(props, "max").unwrap_or(100.0);
        let step = prop_f32(props, "step").unwrap_or(0.0);
        // `G-75`: Only use local `drag_value` while actively dragging; once released (or on host
        // `set_state`/undo/write failure), bound sliders follow live `props["value"]`. Unbound
        // sliders fall back to `state["value"]` when no bound value exists.
        let dragging = state
            .get("dragging")
            .and_then(TypedValue::as_bool)
            .unwrap_or(false);
        let raw = if dragging {
            state
                .get("drag_value")
                .and_then(TypedValue::as_f64)
                .or_else(|| props.get("value").and_then(TypedValue::as_f64))
                .or_else(|| state.get("value").and_then(TypedValue::as_f64))
        } else {
            state
                .get("value")
                .and_then(TypedValue::as_f64)
                .or_else(|| props.get("value").and_then(TypedValue::as_f64))
        }
        .unwrap_or(min as f64) as f32;
        let lo = min.min(max);
        let hi = max.max(min + 1e-4);
        (lo, hi, step, raw.clamp(lo, hi))
    }

    fn set_from_x(&self, ctx: &mut WidgetEventCtx<'_>, x: f32) {
        let (lo, hi, step, _) = Self::bounds_and_val(ctx.props, ctx.state);
        let (track_x, track_w) = Self::track_geom(ctx.rect, ctx.props);
        let t = ((x - track_x) / track_w).clamp(0.0, 1.0);
        let mut v = lo + (hi - lo) * t;
        if step > 0.0 {
            v = ((v - lo) / step).round() * step + lo;
        }
        v = v.clamp(lo, hi);
        ctx.state.insert("dragging".into(), TypedValue::Bool(true));
        ctx.state
            .insert("drag_value".into(), TypedValue::Float(v as f64));
        if ctx.bind_path.is_none() {
            ctx.state
                .insert("value".into(), TypedValue::Float(v as f64));
        } else {
            ctx.state.shift_remove("value");
        }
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
        let (track_x, track_w) = Self::track_geom(ctx.rect, ctx.props);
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
        if Self::show_value(ctx.props) {
            let readout = match prop_nonneg_u32(ctx.props, "decimals") {
                Some(d) => {
                    let prec = (d as usize).min(6);
                    format!("{val:.prec$}")
                }
                None => {
                    if (val - val.round()).abs() < 0.01 {
                        format!("{}", val.round() as i64)
                    } else {
                        format!("{val:.1}")
                    }
                }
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
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        _y: f32,
    ) -> bool {
        if button != PointerButton::Left && kind != "pointermove" && kind != "pointercancel" {
            return false;
        }
        match kind {
            "pointerdown" => {
                ctx.request_capture = Some(true);
                self.set_from_x(ctx, x);
                true
            }
            // Pressed by another button it does not drag.
            "pointermove"
                if ctx.pressed && ctx.state.get("dragging") == Some(&TypedValue::Bool(true)) =>
            {
                self.set_from_x(ctx, x);
                true
            }
            "pointerup" => {
                ctx.request_capture = Some(false);
                ctx.state.insert("dragging".into(), TypedValue::Bool(false));
                ctx.state.shift_remove("drag_value");
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                true
            }
            "pointercancel" => {
                ctx.request_capture = Some(false);
                ctx.state.insert("dragging".into(), TypedValue::Bool(false));
                ctx.state.shift_remove("drag_value");
                ctx.dirty_paint = true;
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
            if ctx.bind_path.is_none() {
                ctx.state
                    .insert("value".into(), TypedValue::Float(v as f64));
            } else {
                ctx.state.shift_remove("value");
            }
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

/// Place in the text for a place in the line shown with composed text at `caret`.
fn without_composed(byte: usize, caret: usize, composed_len: usize) -> usize {
    if byte <= caret {
        byte
    } else {
        byte.saturating_sub(composed_len).max(caret)
    }
}

/// Smallest change of `scroll` that shows `caret_x` in a view that is `view_w` wide.
fn scroll_to_caret(scroll: f32, caret_x: f32, view_w: f32) -> f32 {
    scroll.min(caret_x).max(caret_x - view_w.max(1.0))
}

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

    /// Distance of the text from the sides of the field.
    const PAD: f32 = 8.0;

    fn font(props: &IndexMap<String, TypedValue>) -> (&str, f32) {
        (
            prop_str(props, "font_family").unwrap_or("sans"),
            prop_f32(props, "font").unwrap_or(13.0),
        )
    }

    /// How far `text` is shifted to the left: painting, clicking and the IME all use this offset.
    fn scroll_x(
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        text: &str,
        measurer: &dyn TextMeasurer,
    ) -> f32 {
        let number = |key: &str| state.get(key).and_then(TypedValue::as_f64);
        let stored = number("scroll_x").unwrap_or(0.0) as f32;
        let view_w = (rect.w - 2.0 * Self::PAD).max(1.0);
        let (fam, size) = Self::font(props);
        let x_of = |byte| measurer.cursor_x_for_byte(text, byte, fam, size, 400);
        let caret_x = number("caret").map(|caret| x_of(clamp_boundary(text, caret as usize)));
        // The offset was chosen for another width of the field, or the caret is somewhere else now
        // (another text or font): go to the caret again.
        let differs = |key, now: f32| number(key).is_some_and(|v| (v as f32 - now).abs() > 0.01);
        let moved = differs("__scroll_view_w", view_w)
            || caret_x.is_some_and(|x| differs("__scroll_caret_x", x));
        if stored <= 0.0 && !moved {
            return 0.0;
        }
        let scroll = stored.clamp(0.0, (x_of(text.len()) - view_w).max(0.0));
        match caret_x {
            Some(x) if moved => scroll_to_caret(scroll, x, view_w),
            _ => scroll,
        }
    }

    /// Keep `scroll` for as long as the caret stays at `caret` in `text`.
    fn store_scroll(ctx: &mut WidgetEventCtx<'_>, scroll: f32, text: &str, caret: usize) {
        let view_w = (ctx.rect.w - 2.0 * Self::PAD).max(1.0);
        let (fam, size) = Self::font(ctx.props);
        let caret_x = ctx
            .text_measurer
            .cursor_x_for_byte(text, caret, fam, size, 400);
        for (key, value) in [
            ("scroll_x", scroll),
            ("__scroll_view_w", view_w),
            ("__scroll_caret_x", caret_x),
        ] {
            ctx.state
                .insert(key.into(), TypedValue::Float(value as f64));
        }
    }

    /// Scroll offset ([`Self::scroll_x`]) and caret (from the start of the text) while `preedit` is
    /// composed at `caret`: its end is the caret and stays in view.
    fn composing_caret(
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        (text, caret): (&str, usize),
        preedit: &str,
        measurer: &dyn TextMeasurer,
    ) -> (f32, f32) {
        let scroll = Self::scroll_x(rect, props, state, text, measurer);
        let (fam, size) = Self::font(props);
        if preedit.is_empty() {
            let caret_x = measurer.cursor_x_for_byte(text, caret, fam, size, 400);
            return (scroll, caret_x);
        }
        let shown = format!("{}{preedit}{}", &text[..caret], &text[caret..]);
        let end_x = measurer.cursor_x_for_byte(&shown, caret + preedit.len(), fam, size, 400);
        let scroll = scroll_to_caret(scroll, end_x, rect.w - 2.0 * Self::PAD);
        (scroll, end_x)
    }

    fn follow_caret(ctx: &mut WidgetEventCtx<'_>, text: &str, caret: usize) {
        let (fam, size) = Self::font(ctx.props);
        let caret_x = ctx
            .text_measurer
            .cursor_x_for_byte(text, caret, fam, size, 400);
        let scroll = Self::scroll_x(ctx.rect, ctx.props, ctx.state, text, ctx.text_measurer);
        let next = scroll_to_caret(scroll, caret_x, ctx.rect.w - 2.0 * Self::PAD);
        Self::store_scroll(ctx, next, text, caret);
    }

    /// Put the caret at `caret` without moving the text.
    fn place_caret(ctx: &mut WidgetEventCtx<'_>, text: &str, caret: usize, select: bool) {
        let scroll = Self::scroll_x(ctx.rect, ctx.props, ctx.state, text, ctx.text_measurer);
        Self::store_scroll(ctx, scroll, text, caret);
        ctx.state
            .insert("caret".into(), TypedValue::Int(caret as i64));
        if !select {
            ctx.state
                .insert("sel_anchor".into(), TypedValue::Int(caret as i64));
        }
        ctx.dirty_paint = true;
    }

    fn move_caret(ctx: &mut WidgetEventCtx<'_>, text: &str, caret: usize, select: bool) {
        Self::place_caret(ctx, text, caret, select);
        Self::follow_caret(ctx, text, caret);
    }

    fn byte_at(ctx: &WidgetEventCtx<'_>, preedit: &str, text: &str, x: f32) -> usize {
        let (fam, size) = Self::font(ctx.props);
        let caret = ctx.state.get("caret").and_then(TypedValue::as_f64);
        let caret = clamp_boundary(text, caret.map_or(text.len(), |c| c as usize));
        let (scroll, _) = Self::composing_caret(
            ctx.rect,
            ctx.props,
            ctx.state,
            (text, caret),
            preedit,
            ctx.text_measurer,
        );
        let rel_x = (x - (ctx.rect.x + Self::PAD) + scroll).max(0.0);
        let at = |shown: &str| {
            ctx.text_measurer
                .byte_offset_for_x(shown, rel_x, fam, size, 400)
        };
        if preedit.is_empty() {
            return at(text);
        }
        // The composed text is painted at the caret but is not part of the text yet.
        let byte = at(&format!("{}{preedit}{}", &text[..caret], &text[caret..]));
        without_composed(byte, caret, preedit.len())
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
        Self::follow_caret(ctx, &new_text, caret);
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

    /// The text, the selection and the caret, without the frame around them.
    fn paint_text(ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let text = Self::current_text(ctx.props, ctx.state);
        let placeholder = prop_str(ctx.props, "placeholder").unwrap_or("");
        let (fam, size) = Self::font(ctx.props);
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
        let display_str = if !ctx.ime_preedit.is_empty() && ctx.focused {
            format!("{}{}{}", &text[..caret], ctx.ime_preedit, &text[caret..])
        } else {
            text.clone()
        };
        let (scroll, caret_x) = Self::composing_caret(
            ctx.rect,
            ctx.props,
            ctx.state,
            (&text, caret),
            if ctx.focused { ctx.ime_preedit } else { "" },
            ctx.text_measurer,
        );
        let tx = ctx.rect.x + Self::PAD - scroll;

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
            let caret_x = tx + caret_x;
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
        self.ime_cursor_area_composing(rect, props, state, measurer, "")
    }

    fn ime_cursor_area_composing(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        measurer: &dyn TextMeasurer,
        preedit: &str,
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
        let (scroll, caret_x) =
            Self::composing_caret(rect, props, state, (&text, caret), preedit, measurer);
        let cx = rect.x + Self::PAD + caret_x - scroll;
        Some(Rect::new(
            cx.max(rect.x).min(rect.right() - 4.0),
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

        Self::paint_text(ctx, out);
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        self.on_pointer_event_with_preedit(ctx, "", kind, button, x, y)
    }

    fn on_pointer_event_with_preedit(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        preedit: &str,
        kind: &str,
        button: PointerButton,
        x: f32,
        _y: f32,
    ) -> bool {
        match kind {
            "pointerdown" if button == PointerButton::Left => {
                let (text, _, _) = Self::sync_from_props(ctx);
                let caret = Self::byte_at(ctx, preedit, &text, x);
                Self::place_caret(ctx, &text, caret, false);
                if !preedit.is_empty() {
                    // The composition may have scrolled further than the text alone.
                    Self::follow_caret(ctx, &text, caret);
                }
                ctx.state
                    .insert("__selecting".into(), TypedValue::Bool(true));
                ctx.request_capture = Some(true);
                true
            }
            "pointermove" if ctx.pressed && ctx.state.contains_key("__selecting") => {
                let (text, _, _) = Self::sync_from_props(ctx);
                let caret = Self::byte_at(ctx, preedit, &text, x);
                Self::place_caret(ctx, &text, caret, true);
                // Only a pointer past the edge scrolls: the text under it stays put otherwise.
                if x < ctx.rect.x + Self::PAD || x > ctx.rect.right() - Self::PAD {
                    Self::follow_caret(ctx, &text, caret);
                }
                true
            }
            "pointerup" if button == PointerButton::Left => {
                ctx.state.shift_remove("__selecting");
                true
            }
            "pointercancel" => {
                ctx.state.shift_remove("__selecting");
                false
            }
            _ => false,
        }
    }

    fn owns_left_drag(&self) -> bool {
        true
    }

    fn reset_edit_state(
        &self,
        _props: &IndexMap<String, TypedValue>,
        state: &mut IndexMap<String, TypedValue>,
    ) {
        for key in [
            "undo_stack",
            "caret",
            "sel_anchor",
            "scroll_x",
            "__scroll_view_w",
            "__scroll_caret_x",
            "__selecting",
        ] {
            state.shift_remove(key);
        }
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
                Self::move_caret(ctx, &text, next, key.modifiers.shift);
                true
            }
            "ArrowRight" => {
                let next = next_grapheme(&text, caret);
                Self::move_caret(ctx, &text, next, key.modifiers.shift);
                true
            }
            "Home" => {
                Self::move_caret(ctx, &text, 0, key.modifiers.shift);
                true
            }
            "End" => {
                Self::move_caret(ctx, &text, text.len(), key.modifiers.shift);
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

/// A scroll bar along one axis: where its track and its thumb start, and how long they are.
struct TextAreaBar {
    track: [f32; 2],
    thumb: [f32; 2],
    max_scroll: f32,
}

impl TextAreaBar {
    fn new(track: [f32; 2], shown: f32, scroll: f32, max_scroll: f32) -> Self {
        // Never all of the track: something is left to drag along.
        let len = (track[1] * shown).clamp(24.0_f32.min(track[1] * 0.5), track[1]);
        let at = track[0] + (scroll / max_scroll).clamp(0.0, 1.0) * (track[1] - len);
        Self {
            track,
            thumb: [at, len],
            max_scroll,
        }
    }

    /// Scroll offset that puts the start of the thumb at `at`.
    fn scroll_at(&self, at: f32) -> f32 {
        let room = self.track[1] - self.thumb[1];
        if room <= 0.0 {
            return 0.0;
        }
        ((at - self.track[0]) / room).clamp(0.0, 1.0) * self.max_scroll
    }
}

/// Where the rows, the scroll bars and the shown part of a `TextArea` are. Painting, the pointer,
/// the wheel and the keyboard all go by this (`G-122`).
struct TextAreaView<'a> {
    rect: Rect,
    text: &'a str,
    fam: &'a str,
    size: f32,
    line_h: f32,
    wrap: bool,
    /// See `TextAreaWidget::build_visual_lines`.
    lines: Vec<(usize, usize, usize, bool)>,
    /// Offsets of the shown part, never past the end of the text.
    scroll: [f32; 2],
    /// Width of the longest line and its row.
    longest: std::cell::OnceCell<(f32, usize)>,
    composing: Option<ComposingLine>,
    measurer: &'a dyn TextMeasurer,
}

/// The line with the caret while the IME composes text there, as it is painted.
struct ComposingLine {
    row: usize,
    shown: String,
    /// Caret in the line without the composed text.
    caret: usize,
    composed_len: usize,
}

impl<'a> TextAreaView<'a> {
    const GUTTER_W: f32 = 44.0;
    const PAD_X: f32 = 10.0;
    const PAD_Y: f32 = 8.0;
    /// Space behind the longest line when it is scrolled to its end.
    const SPACE_AT_END: f32 = 24.0;

    fn new(
        rect: Rect,
        props: &'a IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        text: &'a str,
        measurer: &'a dyn TextMeasurer,
    ) -> Self {
        let size = prop_f32(props, "font").unwrap_or(13.0).clamp(9.0, 32.0);
        let fam = prop_str(props, "font_family").unwrap_or("monospace");
        // A field without room for a single character scrolls sideways instead.
        let has_room = rect.w - Self::GUTTER_W - Self::PAD_X - 2.0 >= size;
        let wrap = TextAreaWidget::wraps(props) && has_room;
        let wrap_w = wrap.then(|| (rect.w - Self::GUTTER_W - 24.0).max(size));
        let mut view = Self {
            rect,
            text,
            fam,
            size,
            line_h: (size * 1.54).ceil(),
            wrap,
            lines: TextAreaWidget::build_visual_lines(text, wrap_w, fam, size, measurer),
            scroll: [0.0, 0.0],
            longest: std::cell::OnceCell::new(),
            composing: None,
            measurer,
        };
        let x = TextAreaWidget::stored_scroll(props, state, 0);
        let y = TextAreaWidget::stored_scroll(props, state, 1);
        if x > 0.0 {
            let known_row = state.get("__longest_row").and_then(TypedValue::as_f64);
            view.scroll[0] = if view.reaches(x, known_row.map(|row| row as usize)) {
                x
            } else {
                x.min(view.max_scroll(0))
            };
        }
        if y > 0.0 {
            view.scroll[1] = y.min(view.max_scroll(1));
        }
        view
    }

    /// Show `preedit` at the caret, with its end in view.
    fn compose(&mut self, caret: usize, preedit: &str) {
        if preedit.is_empty() {
            return;
        }
        let row = self.row_of_byte(caret);
        let (_, s, e, _) = self.lines[row];
        let line = ComposingLine {
            row,
            shown: format!("{}{preedit}{}", &self.text[s..caret], &self.text[caret..e]),
            caret: caret - s,
            composed_len: preedit.len(),
        };
        if !self.wrap {
            let end_x = self.x_in_line(&line.shown, line.caret + line.composed_len);
            self.scroll[0] = scroll_to_caret(self.scroll[0], end_x, self.code_w());
        }
        self.composing = Some(line);
    }

    /// Whether the text can be scrolled sideways as far as `x`, going by the row that was the longest
    /// one and the row with the most bytes: that saves measuring all of them. `false` when these two
    /// do not tell.
    fn reaches(&self, x: f32, known_row: Option<usize>) -> bool {
        if self.wrap {
            return false;
        }
        let most_bytes = || self.lines.iter().max_by_key(|&&(_, s, e, _)| e - s);
        let known = known_row.and_then(|row| self.lines.get(row));
        known
            .into_iter()
            .chain(std::iter::once_with(most_bytes).flatten())
            .any(|&(_, s, e, _)| {
                let w = self.line_w(s, e);
                w > self.code_w() && x <= w - self.code_w() + Self::SPACE_AT_END
            })
    }

    fn line_w(&self, start: usize, end: usize) -> f32 {
        self.measurer
            .measure_text(&self.text[start..end], self.fam, self.size, None)
            .0
    }

    fn code_w(&self) -> f32 {
        (self.rect.w - Self::GUTTER_W - 2.0 * Self::PAD_X).max(1.0)
    }

    fn content_h(&self) -> f32 {
        self.lines.len() as f32 * self.line_h + 2.0 * Self::PAD_Y
    }

    fn longest(&self) -> f32 {
        let measure = || {
            let mut longest = (0.0, 0);
            for (row, &(_, s, e, _)) in self.lines.iter().enumerate() {
                let w = self.line_w(s, e);
                if w > longest.0 {
                    longest = (w, row);
                }
            }
            longest
        };
        self.longest.get_or_init(measure).0
    }

    /// How far the text can be scrolled along `axis` (0 across, 1 down).
    fn max_scroll(&self, axis: usize) -> f32 {
        if axis == 1 {
            return (self.content_h() - self.rect.h).max(0.0);
        }
        if self.wrap || self.longest() <= self.code_w() {
            0.0
        } else {
            self.longest() - self.code_w() + Self::SPACE_AT_END
        }
    }

    fn text_x(&self) -> f32 {
        self.rect.x + Self::GUTTER_W + Self::PAD_X - self.scroll[0]
    }

    fn row_y(&self, row: usize) -> f32 {
        self.rect.y + Self::PAD_Y + row as f32 * self.line_h - self.scroll[1]
    }

    /// Row at `y`, which may be past the last one.
    fn row_at(&self, y: f32) -> usize {
        ((y - self.row_y(0)).max(0.0) / self.line_h).floor() as usize
    }

    fn row_of_byte(&self, byte: usize) -> usize {
        self.lines
            .iter()
            .position(|&(_, s, e, _)| byte >= s && byte <= e)
            .unwrap_or(self.lines.len().saturating_sub(1))
    }

    fn x_in_line(&self, line: &str, byte: usize) -> f32 {
        self.measurer
            .cursor_x_for_byte(line, byte, self.fam, self.size, 400)
    }

    fn byte_in_line(&self, line: &str, x: f32) -> usize {
        let x = (x - self.text_x()).max(0.0);
        self.measurer
            .byte_offset_for_x(line, x, self.fam, self.size, 400)
    }

    fn byte_at(&self, x: f32, y: f32) -> usize {
        let row = self.row_at(y).min(self.lines.len().saturating_sub(1));
        let (_, s, e, _) = self.lines[row];
        match self.composing.as_ref().filter(|c| c.row == row) {
            Some(c) => {
                s + without_composed(self.byte_in_line(&c.shown, x), c.caret, c.composed_len)
            }
            None => s + self.byte_in_line(&self.text[s..e], x),
        }
    }

    /// Smallest change of the scroll offsets that shows the caret at `byte`.
    fn scroll_showing(&self, byte: usize) -> [f32; 2] {
        let row = self.row_of_byte(byte);
        let (_, s, e, _) = self.lines[row];
        let x = if self.wrap {
            0.0
        } else {
            let caret_x = self.x_in_line(&self.text[s..e], byte - s);
            scroll_to_caret(self.scroll[0], caret_x, self.code_w())
        };
        // Space kept above and below the row; a view lower than that centres it.
        let pad = ((self.rect.h - self.line_h) * 0.5).clamp(0.0, Self::PAD_Y);
        let top = Self::PAD_Y + row as f32 * self.line_h - pad;
        let bottom = top + self.line_h + 2.0 * pad - self.rect.h;
        let y = self.scroll[1].min(top).max(bottom);
        [x, y.min(self.max_scroll(1)).max(0.0)]
    }

    /// The scroll bar along `axis`, if that much text does not fit.
    fn bar(&self, axis: usize) -> Option<TextAreaBar> {
        if axis == 0 && self.wrap {
            return None;
        }
        let max_scroll = self.max_scroll(axis);
        let (track, shown) = if axis == 1 {
            (
                [self.rect.y + 4.0, self.rect.h - 8.0],
                self.rect.h / self.content_h(),
            )
        } else {
            (
                [
                    self.rect.x + Self::GUTTER_W + 4.0,
                    self.rect.w - Self::GUTTER_W - 16.0,
                ],
                self.code_w() / self.longest().max(1.0),
            )
        };
        (max_scroll > 0.0 && track[1] > 2.0)
            .then(|| TextAreaBar::new(track, shown, self.scroll[axis], max_scroll))
    }

    /// The scroll bar under the pointer and its axis.
    fn bar_at(&self, x: f32, y: f32) -> Option<(usize, TextAreaBar)> {
        let axis = if x >= self.rect.right() - 10.0 {
            1
        } else if y >= self.rect.bottom() - 10.0 && x >= self.rect.x + Self::GUTTER_W {
            0
        } else {
            return None;
        };
        Some((axis, self.bar(axis)?))
    }
}

struct TextAreaWidget;

impl TextAreaWidget {
    fn wraps(props: &IndexMap<String, TypedValue>) -> bool {
        prop_bool(props, "word_wrap")
            .or_else(|| prop_bool(props, "wrap"))
            .unwrap_or(false)
    }

    fn view<'a>(ctx: &WidgetEventCtx<'a>, text: &'a str) -> TextAreaView<'a> {
        TextAreaView::new(ctx.rect, ctx.props, ctx.state, text, ctx.text_measurer)
    }

    /// Where the offset along `axis` is kept: that of this document, and the last one set.
    fn scroll_keys(props: &IndexMap<String, TypedValue>, axis: usize) -> (String, &'static str) {
        if axis == 1 {
            (Self::scroll_key(props), "scroll_y")
        } else {
            (Self::scroll_x_key(props), "scroll_x")
        }
    }

    fn stored_scroll(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        axis: usize,
    ) -> f32 {
        let (of_doc, last) = Self::scroll_keys(props, axis);
        state
            .get(&of_doc)
            .or_else(|| state.get(last))
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32
    }

    fn set_scroll(ctx: &mut WidgetEventCtx<'_>, axis: usize, to: f32) {
        let (of_doc, last) = Self::scroll_keys(ctx.props, axis);
        ctx.state.insert(of_doc, TypedValue::Float(to as f64));
        ctx.state.insert(last.into(), TypedValue::Float(to as f64));
        ctx.dirty_paint = true;
    }

    fn place_caret(ctx: &mut WidgetEventCtx<'_>, text: &str, caret: usize, anchor: usize) {
        let (ln, col) = Self::line_col_for_byte(text, caret);
        for (key, value) in [
            ("cursor_line", ln + 1),
            ("cursor_col", col + 1),
            (Self::caret_key(ctx.props).as_str(), caret),
            (Self::anchor_key(ctx.props).as_str(), anchor),
            ("caret", caret),
            ("sel_anchor", anchor),
        ] {
            ctx.state.insert(key.into(), TypedValue::Int(value as i64));
        }
        ctx.dirty_paint = true;
    }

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

            let Some(max_w) = wrap_width else {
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

    fn scroll_x_key(props: &IndexMap<String, TypedValue>) -> String {
        Self::doc_key(props)
            .map(|k| format!("scroll_x::{k}"))
            .unwrap_or_else(|| "scroll_x".into())
    }

    /// Per-span syntax color & optional underline segment (`C9`, `G-49`).
    fn collect_line_spans(
        props: &IndexMap<String, TypedValue>,
        line_idx: usize,
        line: &str,
        syntax: &str,
        default_col: Color,
    ) -> Vec<(usize, usize, Color, Option<Color>, bool, u16)> {
        let mut out: Vec<(usize, usize, Color, Option<Color>, bool, u16)> = Vec::new();
        if let Some(TypedValue::List(items)) = props.get("spans") {
            for item in items {
                let TypedValue::Record(rec) = item else {
                    continue;
                };
                let ln = rec
                    .get("line")
                    .and_then(TypedValue::as_f64)
                    .map(|n| n.max(0.0) as usize);
                if ln != Some(line_idx) {
                    continue;
                }
                let start = rec
                    .get("start")
                    .or_else(|| rec.get("col"))
                    .and_then(TypedValue::as_f64)
                    .unwrap_or(0.0)
                    .max(0.0) as usize;
                let end = rec
                    .get("end")
                    .or_else(|| rec.get("end_col"))
                    .and_then(TypedValue::as_f64)
                    .map(|n| n.max(0.0) as usize)
                    .unwrap_or(line.len());
                let s = clamp_boundary(line, start.min(line.len()));
                let e = clamp_boundary(line, end.min(line.len()));
                if e <= s {
                    continue;
                }
                let col = rec
                    .get("color")
                    .and_then(|v| match v {
                        TypedValue::Color(c) => Some(*c),
                        TypedValue::String(s) => Color::parse(s).ok(),
                        _ => None,
                    })
                    .unwrap_or(default_col);
                let ul = rec.get("underline_color").and_then(|v| match v {
                    TypedValue::Color(c) => Some(*c),
                    TypedValue::String(s) => Color::parse(s).ok(),
                    _ => None,
                });
                let wavy = rec
                    .get("wavy")
                    .and_then(TypedValue::as_bool)
                    .unwrap_or(false);
                let weight = if rec
                    .get("bold")
                    .and_then(TypedValue::as_bool)
                    .unwrap_or(false)
                {
                    700
                } else {
                    400
                };
                out.push((s, e, col, ul, wavy, weight));
            }
            if !out.is_empty() {
                out.sort_by_key(|t| t.0);
                return out;
            }
        }

        // Built-in per-token syntax highlighting fallback (WGSL / Rust / AUL / JSON / Markdown)
        if syntax.is_empty() || syntax == "plain" {
            return out;
        }
        let kw_col = Color::rgb(138, 186, 255);
        let ty_col = Color::rgb(112, 220, 206);
        let str_col = Color::rgb(232, 184, 120);
        let num_col = Color::rgb(208, 166, 255);
        let cmt_col = Color::rgb(112, 168, 128);
        let attr_col = Color::rgb(235, 164, 198);
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            // Line comments
            if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                out.push((i, bytes.len(), cmt_col, None, false, 400));
                break;
            }
            // Strings
            if bytes[i] == b'"' {
                let start = i;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                out.push((start, i, str_col, None, false, 400));
                continue;
            }
            // WGSL / AUL `@attribute` / `@binding`
            if bytes[i] == b'@' {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
                {
                    i += 1;
                }
                out.push((start, i, attr_col, None, false, 400));
                continue;
            }
            // Numbers
            if bytes[i].is_ascii_digit() {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
                {
                    i += 1;
                }
                out.push((start, i, num_col, None, false, 400));
                continue;
            }
            // Identifiers / keywords / types
            if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let tok = &line[start..i];
                let is_kw = match syntax {
                    "wgsl" => matches!(
                        tok,
                        "fn" | "let"
                            | "var"
                            | "const"
                            | "struct"
                            | "return"
                            | "if"
                            | "else"
                            | "for"
                            | "while"
                            | "loop"
                            | "break"
                            | "continue"
                            | "uniform"
                            | "storage"
                            | "workgroup"
                            | "true"
                            | "false"
                    ),
                    "rust" => matches!(
                        tok,
                        "fn" | "pub"
                            | "struct"
                            | "enum"
                            | "impl"
                            | "trait"
                            | "use"
                            | "mod"
                            | "let"
                            | "mut"
                            | "const"
                            | "return"
                            | "if"
                            | "else"
                            | "match"
                            | "for"
                            | "while"
                            | "loop"
                            | "true"
                            | "false"
                            | "self"
                            | "Self"
                    ),
                    "aul" => matches!(
                        tok,
                        "use"
                            | "style"
                            | "component"
                            | "behavior"
                            | "for"
                            | "if"
                            | "with"
                            | "scope"
                            | "true"
                            | "false"
                    ),
                    "json" => matches!(tok, "true" | "false" | "null"),
                    _ => false,
                };
                let is_ty = matches!(
                    tok,
                    "f32"
                        | "f64"
                        | "u32"
                        | "i32"
                        | "usize"
                        | "bool"
                        | "vec2"
                        | "vec3"
                        | "vec4"
                        | "mat3x3"
                        | "mat4x4"
                        | "texture_2d"
                        | "sampler"
                        | "String"
                        | "Option"
                        | "Result"
                        | "Vec"
                );
                if is_kw {
                    out.push((start, i, kw_col, None, false, 600));
                } else if is_ty {
                    out.push((start, i, ty_col, None, false, 400));
                }
                continue;
            }
            i += 1;
        }
        out
    }

    /// Collect inline error/warning diagnostics for a line (`C9`, `G-49`).
    fn collect_line_diagnostics(
        props: &IndexMap<String, TypedValue>,
        line_idx: usize,
        line: &str,
    ) -> Vec<(usize, usize, Color, String)> {
        let mut out = Vec::new();
        let Some(TypedValue::List(items)) = props.get("diagnostics") else {
            return out;
        };
        for item in items {
            let TypedValue::Record(rec) = item else {
                continue;
            };
            let ln = rec
                .get("line")
                .and_then(TypedValue::as_f64)
                .map(|n| n.max(0.0) as usize);
            if ln != Some(line_idx) {
                continue;
            }
            let start = rec
                .get("col")
                .or_else(|| rec.get("start"))
                .and_then(TypedValue::as_f64)
                .unwrap_or(0.0)
                .max(0.0) as usize;
            let end = rec
                .get("end_col")
                .or_else(|| rec.get("end"))
                .and_then(TypedValue::as_f64)
                .map(|n| n.max(0.0) as usize)
                .unwrap_or_else(|| (start + 4).min(line.len()).max(start));
            let s = clamp_boundary(line, start.min(line.len()));
            let mut e = clamp_boundary(line, end.min(line.len()));
            if e <= s && !line.is_empty() {
                e = next_grapheme(line, s.min(line.len().saturating_sub(1)));
            }
            let sev = rec
                .get("severity")
                .and_then(TypedValue::as_str)
                .unwrap_or("error");
            let col = match sev {
                "warn" | "warning" => Color::rgb(245, 190, 74),
                "info" | "hint" => Color::rgb(96, 178, 255),
                _ => Color::rgb(244, 92, 92),
            };
            let msg = rec
                .get("message")
                .and_then(TypedValue::as_str)
                .unwrap_or("")
                .to_string();
            out.push((s, e, col, msg));
        }
        out
    }

    fn emit_wavy_underline(
        out: &mut Vec<DisplayCmd>,
        x0: f32,
        x1: f32,
        base_y: f32,
        color: Color,
        wavy: bool,
    ) {
        let end_x = x1.max(x0 + 6.0);
        if !wavy {
            out.push(DisplayCmd::DrawLine {
                x1: x0,
                y1: base_y,
                x2: end_x,
                y2: base_y,
                stroke: StrokeStyle { color, width: 1.4 },
            });
            return;
        }
        let step = 4.0f32;
        let amp = 1.6f32;
        let mut x = x0;
        let mut up = true;
        while x < end_x {
            let nx = (x + step).min(end_x);
            let y1 = if up { base_y - amp } else { base_y + amp };
            let y2 = if up { base_y + amp } else { base_y - amp };
            out.push(DisplayCmd::DrawLine {
                x1: x,
                y1,
                x2: nx,
                y2,
                stroke: StrokeStyle { color, width: 1.3 },
            });
            x = nx;
            up = !up;
        }
    }

    #[allow(dead_code)]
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
        let line_count = new_text.split('\n').count();
        ctx.state
            .insert("line_count".into(), TypedValue::Int(line_count as i64));
        ctx.state
            .insert("text".into(), TypedValue::String(new_text.clone()));
        ctx.state
            .insert("__last_prop".into(), TypedValue::String(new_text.clone()));
        Self::place_caret(ctx, &new_text, caret, anchor);
        let [x, y] = Self::view(ctx, &new_text).scroll_showing(caret);
        Self::set_scroll(ctx, 0, x);
        Self::set_scroll(ctx, 1, y);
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

    fn ime_cursor_area_composing(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        measurer: &dyn TextMeasurer,
        preedit: &str,
    ) -> Option<Rect> {
        let text = Self::current_text(props, state);
        let caret = state
            .get(&Self::caret_key(props))
            .and_then(TypedValue::as_f64);
        let caret = clamp_boundary(&text, caret.map_or(text.len(), |c| c as usize));
        let mut view = TextAreaView::new(rect, props, state, &text, measurer);
        view.compose(caret, preedit);
        let row = view.row_of_byte(caret);
        let x = match &view.composing {
            Some(line) => view.x_in_line(&line.shown, line.caret + line.composed_len),
            None => {
                let (_, s, e, _) = view.lines[row];
                view.x_in_line(&text[s..e], caret - s)
            }
        };
        // A caret that is scrolled out of view has its window at the edge.
        let inside = |at: f32, from: f32, len: f32| at.min(from + len).max(from);
        Some(Rect::new(
            inside(view.text_x() + x, rect.x, rect.w - 2.0),
            inside(view.row_y(row), rect.y, rect.h - view.line_h),
            2.0,
            view.line_h,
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
        let syntax = prop_str(ctx.props, "syntax").unwrap_or("");
        let find_q = prop_str(ctx.props, "find_query").unwrap_or("");
        let find_q_lower = find_q.to_ascii_lowercase();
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
        let (sel_lo, sel_hi) = (caret.min(anchor), caret.max(anchor));
        let mut view = TextAreaView::new(ctx.rect, ctx.props, ctx.state, &text, ctx.text_measurer);
        let caret_vis_idx = view.row_of_byte(caret);
        if ctx.focused {
            view.compose(caret, ctx.ime_preedit);
        }
        let (size, line_h, fam) = (view.size, view.line_h, view.fam);
        let gutter_w = TextAreaView::GUTTER_W;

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

        let text_x = view.text_x();
        let base_text_col = prop_color(ctx.props, "color").unwrap_or(pal.text);
        let mut code_cmds = Vec::new();
        for (vi, &(li, line_start, line_end, is_first_wrap)) in view.lines.iter().enumerate() {
            let line = &text[line_start..line_end];
            let ly = view.row_y(vi);
            if ly + line_h < ctx.rect.y || ly > ctx.rect.bottom() {
                continue;
            }
            let is_caret_row = ctx.focused && vi == caret_vis_idx;
            if is_caret_row {
                push_rect(
                    &mut code_cmds,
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
                            &mut code_cmds,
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
                    &mut code_cmds,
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
            let composing = view.composing.as_ref().filter(|c| c.row == vi);
            let display_line = composing.map_or(line, |c| c.shown.as_str());
            let spans = if composing.is_some() {
                Vec::new()
            } else {
                Self::collect_line_spans(ctx.props, li, line, syntax, base_text_col)
            };
            if spans.is_empty() {
                push_text(
                    &mut code_cmds,
                    display_line,
                    text_x,
                    ly + line_h * 0.5,
                    size,
                    400,
                    base_text_col,
                    TextAlign::Left,
                    None,
                    fam,
                );
            } else {
                let mut cursor = 0usize;
                for (s, e, col, ul, wavy, weight) in spans {
                    if s > cursor {
                        let seg = &line[cursor..s];
                        let sx = text_x
                            + ctx
                                .text_measurer
                                .cursor_x_for_byte(line, cursor, fam, size, 400);
                        push_text(
                            &mut code_cmds,
                            seg,
                            sx,
                            ly + line_h * 0.5,
                            size,
                            400,
                            base_text_col,
                            TextAlign::Left,
                            None,
                            fam,
                        );
                    }
                    let seg_s = s.max(cursor);
                    if e > seg_s {
                        let seg = &line[seg_s..e];
                        let sx0 = text_x
                            + ctx
                                .text_measurer
                                .cursor_x_for_byte(line, seg_s, fam, size, 400);
                        push_text(
                            &mut code_cmds,
                            seg,
                            sx0,
                            ly + line_h * 0.5,
                            size,
                            weight,
                            col,
                            TextAlign::Left,
                            None,
                            fam,
                        );
                        if let Some(ul_col) = ul {
                            let sx1 = text_x
                                + ctx.text_measurer.cursor_x_for_byte(line, e, fam, size, 400);
                            Self::emit_wavy_underline(
                                &mut code_cmds,
                                sx0,
                                sx1,
                                ly + line_h - 2.5,
                                ul_col,
                                wavy,
                            );
                        }
                        cursor = e;
                    }
                }
                if cursor < line.len() {
                    let seg = &line[cursor..];
                    let sx = text_x
                        + ctx
                            .text_measurer
                            .cursor_x_for_byte(line, cursor, fam, size, 400);
                    push_text(
                        &mut code_cmds,
                        seg,
                        sx,
                        ly + line_h * 0.5,
                        size,
                        400,
                        base_text_col,
                        TextAlign::Left,
                        None,
                        fam,
                    );
                }
            }
            // Inline diagnostics wavy underlines (`C9`, `G-49`)
            for (ds, de, dcol, _msg) in Self::collect_line_diagnostics(ctx.props, li, line) {
                let dx0 = text_x
                    + ctx
                        .text_measurer
                        .cursor_x_for_byte(line, ds, fam, size, 400);
                let dx1 = text_x
                    + ctx
                        .text_measurer
                        .cursor_x_for_byte(line, de, fam, size, 400);
                Self::emit_wavy_underline(&mut code_cmds, dx0, dx1, ly + line_h - 2.5, dcol, true);
            }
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
                    code_cmds.push(DisplayCmd::DrawLine {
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
                code_cmds.push(DisplayCmd::DrawLine {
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
        // Clip code area strictly to the right of the gutter so horizontal scrolling never bleeds over line numbers
        inner.push(DisplayCmd::Clip {
            shape: Shape::rect(
                ctx.rect.x + gutter_w + 1.0,
                ctx.rect.y + 1.0,
                (ctx.rect.w - gutter_w - 2.0).max(1.0),
                (ctx.rect.h - 2.0).max(1.0),
            ),
            rule: FillRule::EvenOdd,
            children: code_cmds,
        });

        // Scroll bars when the text overflows (`C9`, `G-68`: safe on short and narrow viewports)
        let down = view.bar(1).map(|bar| {
            let [at, len] = bar.thumb;
            Rect::new(ctx.rect.right() - 8.0, at, 6.0, len)
        });
        let across = view.bar(0).map(|bar| {
            let [at, len] = bar.thumb;
            Rect::new(at, ctx.rect.bottom() - 8.0, len, 5.5)
        });
        for thumb in down.into_iter().chain(across) {
            push_rect(
                &mut inner,
                thumb,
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
        self.on_pointer_event_with_preedit(ctx, "", kind, button, x, y)
    }

    fn on_pointer_event_with_preedit(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        preedit: &str,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        if kind == "pointerdown" && button == PointerButton::Left {
            let (text, caret, _) = Self::sync_from_props(ctx);
            let mut view = Self::view(ctx, &text);
            view.compose(caret, preedit);
            for key in ["__selecting", "__drag_bar", "__drag_bar_at"] {
                ctx.state.shift_remove(key);
            }
            if let Some((axis, bar)) = view.bar_at(x, y) {
                let on_thumb = [x, y][axis] - bar.thumb[0];
                // A press beside the thumb brings its middle under the pointer.
                let grab = if (0.0..=bar.thumb[1]).contains(&on_thumb) {
                    on_thumb
                } else {
                    let half = bar.thumb[1] * 0.5;
                    Self::set_scroll(ctx, axis, bar.scroll_at([x, y][axis] - half));
                    half
                };
                ctx.state
                    .insert("__drag_bar".into(), TypedValue::Int(axis as i64));
                ctx.state
                    .insert("__drag_bar_at".into(), TypedValue::Float(grab as f64));
            } else {
                let caret = view.byte_at(x, y);
                Self::place_caret(ctx, &text, caret, caret);
                if !preedit.is_empty() {
                    // The composition may have scrolled further than the text alone.
                    Self::set_scroll(ctx, 0, view.scroll_showing(caret)[0]);
                }
                ctx.state
                    .insert("__selecting".into(), TypedValue::Bool(true));
            }
            ctx.request_capture = Some(true);
            return true;
        }

        if kind == "pointermove" && ctx.pressed {
            let number = |key: &str| ctx.state.get(key).and_then(TypedValue::as_f64);
            if let (Some(axis), Some(grab)) = (number("__drag_bar"), number("__drag_bar_at")) {
                let axis = usize::from(axis >= 1.0);
                let text = Self::current_text(ctx.props, ctx.state);
                let bar = Self::view(ctx, &text).bar(axis);
                if let Some(bar) = bar {
                    Self::set_scroll(ctx, axis, bar.scroll_at([x, y][axis] - grab as f32));
                }
                return true;
            }
            if ctx.state.contains_key("__selecting") {
                let (text, caret, anchor) = Self::sync_from_props(ctx);
                let mut view = Self::view(ctx, &text);
                view.compose(caret, preedit);
                let caret = view.byte_at(x, y);
                let to = view.scroll_showing(caret);
                Self::place_caret(ctx, &text, caret, anchor);
                // Only a pointer at the edge scrolls: the text under it stays put otherwise.
                let r = ctx.rect;
                if x < r.x + TextAreaView::GUTTER_W || x > r.right() - 4.0 {
                    Self::set_scroll(ctx, 0, to[0]);
                }
                if y < r.y + 4.0 || y > r.bottom() - 4.0 {
                    Self::set_scroll(ctx, 1, to[1]);
                }
                return true;
            }
        }

        // Hover over diagnostic underline populates `__hover_tooltip` for C3 Tooltip system (`C9`)
        if kind == "pointermove" {
            if !matches!(ctx.props.get("diagnostics"), Some(TypedValue::List(l)) if !l.is_empty()) {
                ctx.state.shift_remove("__hover_tooltip");
                return false;
            }
            let (text, caret) = if preedit.is_empty() {
                (Self::current_text(ctx.props, ctx.state), 0)
            } else {
                let (text, caret, _) = Self::sync_from_props(ctx);
                (text, caret)
            };
            let mut view = Self::view(ctx, &text);
            if !view.wrap && view.scroll[0] < Self::stored_scroll(ctx.props, ctx.state, 0) {
                // The text got narrower: remember where it is shown, so as not to look again.
                Self::set_scroll(ctx, 0, view.scroll[0]);
            }
            view.compose(caret, preedit);
            if let Some((_, row)) = view.longest.get() {
                // The next move finds it at once.
                ctx.state
                    .insert("__longest_row".into(), TypedValue::Int(*row as i64));
            }
            let mut found_msg: Option<String> = None;
            if y >= ctx.rect.y + TextAreaView::PAD_Y && x >= ctx.rect.x + TextAreaView::GUTTER_W {
                if let Some(&(li, seg_start, seg_end, _)) = view.lines.get(view.row_at(y)) {
                    let seg = &text[seg_start..seg_end];
                    let rel_byte = view.byte_in_line(seg, x);
                    for (ds, de, _, msg) in Self::collect_line_diagnostics(ctx.props, li, seg) {
                        if !msg.is_empty() && rel_byte >= ds && rel_byte <= de.max(ds + 1) {
                            found_msg = Some(msg);
                            break;
                        }
                    }
                }
            }
            match found_msg {
                Some(m) => {
                    ctx.state
                        .insert("__hover_tooltip".into(), TypedValue::String(m));
                }
                None => {
                    ctx.state.shift_remove("__hover_tooltip");
                }
            }
            return false;
        }

        let released = kind == "pointerup" && button == PointerButton::Left;
        if released || kind == "pointercancel" {
            for key in ["__selecting", "__drag_bar", "__drag_bar_at"] {
                ctx.state.shift_remove(key);
            }
        }
        released
    }

    fn owns_left_drag(&self) -> bool {
        true
    }

    fn reset_edit_state(
        &self,
        props: &IndexMap<String, TypedValue>,
        state: &mut IndexMap<String, TypedValue>,
    ) {
        for key in [
            Self::undo_key(props),
            Self::redo_key(props),
            Self::caret_key(props),
            Self::anchor_key(props),
            Self::scroll_key(props),
            Self::scroll_x_key(props),
        ] {
            state.shift_remove(&key);
        }
        for key in [
            "caret",
            "sel_anchor",
            "cursor_line",
            "cursor_col",
            "scroll_y",
            "scroll_x",
            "__selecting",
            "__drag_bar",
            "__drag_bar_at",
        ] {
            state.shift_remove(key);
        }
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, dx: f32, dy: f32) -> bool {
        let text = Self::current_text(ctx.props, ctx.state);
        let view = Self::view(ctx, &text);
        let (eff_dx, eff_dy) = if !view.wrap && ctx.modifiers.shift && dx.abs() < 1e-4 {
            (dy, 0.0)
        } else {
            (dx, dy)
        };
        for (axis, by) in [(1, eff_dy), (0, eff_dx)] {
            if by.abs() > 1e-4 {
                let to = (view.scroll[axis] - by).min(view.max_scroll(axis)).max(0.0);
                Self::set_scroll(ctx, axis, to);
            }
        }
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
// 9. ScrollView (2D Scrollbars, Draggable Thumbs, Stick-to-Bottom, Programmatic Scroll — N6)
// ============================================================================

struct ScrollViewWidget;

impl ScrollViewWidget {
    fn metrics(
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> (f32, f32, f32, f32, bool, bool) {
        let mode = prop_str(props, "scroll_bars").unwrap_or("auto");
        let content_w = state
            .get("__content_w")
            .and_then(TypedValue::as_f64)
            .unwrap_or(rect.w as f64) as f32;
        let content_h = state
            .get("__content_h")
            .and_then(TypedValue::as_f64)
            .unwrap_or(rect.h as f64) as f32;
        let max_sx = (content_w - rect.w).max(0.0);
        let max_sy = (content_h - rect.h).max(0.0);
        let show_v = match mode {
            "none" | "horizontal" => false,
            "both" | "vertical" => true,
            _ => max_sy > 1.0,
        };
        let show_h = match mode {
            "none" | "vertical" => false,
            "both" | "horizontal" => true,
            _ => max_sx > 1.0,
        };
        (content_w, content_h, max_sx, max_sy, show_v, show_h)
    }
}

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
        let (content_w, content_h, max_sx, max_sy, show_v, show_h) =
            Self::metrics(ctx.rect, ctx.props, ctx.state);
        let scroll_x = ctx
            .state
            .get("scroll_x")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        let scroll_y = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        let corner_pad = if show_v && show_h { 10.0 } else { 2.0 };
        if show_v || scroll_y > 0.5 {
            let track_h = (ctx.rect.h - corner_pad - 4.0).max(0.0);
            if track_h > 2.0 {
                let track_x = ctx.rect.right() - 9.0;
                push_rect(
                    out,
                    Rect::new(track_x, ctx.rect.y + 2.0, 7.0, track_h),
                    3.5,
                    Some(PaintFill::Solid(with_alpha(pal.bg, 120))),
                    None,
                    None,
                );
                let min_thumb = 22.0_f32.min(track_h);
                let thumb_h = (track_h * (ctx.rect.h / content_h.max(ctx.rect.h).max(1.0)))
                    .clamp(min_thumb, track_h);
                let frac = if max_sy > 0.5 {
                    (scroll_y / max_sy).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let thumb_y = ctx.rect.y + 2.0 + frac * (track_h - thumb_h).max(0.0);
                push_rect(
                    out,
                    Rect::new(track_x + 1.0, thumb_y, 5.0, thumb_h),
                    2.5,
                    Some(PaintFill::Solid(with_alpha(
                        pal.border_strong,
                        if ctx.hovered || ctx.pressed { 230 } else { 175 },
                    ))),
                    None,
                    None,
                );
            }
        }
        if show_h || scroll_x > 0.5 {
            let track_w = (ctx.rect.w - corner_pad - 4.0).max(0.0);
            if track_w > 2.0 {
                let track_y = ctx.rect.bottom() - 9.0;
                push_rect(
                    out,
                    Rect::new(ctx.rect.x + 2.0, track_y, track_w, 7.0),
                    3.5,
                    Some(PaintFill::Solid(with_alpha(pal.bg, 120))),
                    None,
                    None,
                );
                let min_thumb = 22.0_f32.min(track_w);
                let thumb_w = (track_w * (ctx.rect.w / content_w.max(ctx.rect.w).max(1.0)))
                    .clamp(min_thumb, track_w);
                let frac = if max_sx > 0.5 {
                    (scroll_x / max_sx).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let thumb_x = ctx.rect.x + 2.0 + frac * (track_w - thumb_w).max(0.0);
                push_rect(
                    out,
                    Rect::new(thumb_x, track_y + 1.0, thumb_w, 5.0),
                    2.5,
                    Some(PaintFill::Solid(with_alpha(
                        pal.border_strong,
                        if ctx.hovered || ctx.pressed { 230 } else { 175 },
                    ))),
                    None,
                    None,
                );
            }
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
        let (_, _, max_sx, max_sy, show_v, show_h) = Self::metrics(ctx.rect, ctx.props, ctx.state);
        match kind {
            "pointerdown" if button == PointerButton::Left => {
                if show_v && x >= ctx.rect.right() - 12.0 && max_sy > 0.5 {
                    ctx.state
                        .insert("drag_sb".into(), TypedValue::String("v".into()));
                    ctx.request_capture = Some(true);
                    let frac = ((y - ctx.rect.y) / ctx.rect.h.max(1.0)).clamp(0.0, 1.0);
                    let next_y = (frac * max_sy) as f64;
                    ctx.state
                        .insert("scroll_y".into(), TypedValue::Float(next_y));
                    ctx.state.insert(
                        "__pinned_bottom".into(),
                        TypedValue::Bool((max_sy as f64 - next_y) <= 2.0),
                    );
                    ctx.dirty_paint = true;
                    return true;
                }
                if show_h && y >= ctx.rect.bottom() - 12.0 && max_sx > 0.5 {
                    ctx.state
                        .insert("drag_sb".into(), TypedValue::String("h".into()));
                    ctx.request_capture = Some(true);
                    let frac = ((x - ctx.rect.x) / ctx.rect.w.max(1.0)).clamp(0.0, 1.0);
                    ctx.state
                        .insert("scroll_x".into(), TypedValue::Float((frac * max_sx) as f64));
                    ctx.dirty_paint = true;
                    return true;
                }
                false
            }
            "pointermove" => {
                let axis = ctx
                    .state
                    .get("drag_sb")
                    .and_then(TypedValue::as_str)
                    .map(str::to_string);
                if axis.as_deref() == Some("v") && max_sy > 0.5 {
                    let frac = ((y - ctx.rect.y) / ctx.rect.h.max(1.0)).clamp(0.0, 1.0);
                    let next_y = (frac * max_sy) as f64;
                    ctx.state
                        .insert("scroll_y".into(), TypedValue::Float(next_y));
                    ctx.state.insert(
                        "__pinned_bottom".into(),
                        TypedValue::Bool((max_sy as f64 - next_y) <= 2.0),
                    );
                    ctx.dirty_paint = true;
                    return true;
                }
                if axis.as_deref() == Some("h") && max_sx > 0.5 {
                    let frac = ((x - ctx.rect.x) / ctx.rect.w.max(1.0)).clamp(0.0, 1.0);
                    ctx.state
                        .insert("scroll_x".into(), TypedValue::Float((frac * max_sx) as f64));
                    ctx.dirty_paint = true;
                    return true;
                }
                false
            }
            "pointerup" if button != PointerButton::Left => false,
            "pointerup" | "pointercancel" => {
                if ctx.state.shift_remove("drag_sb").is_some() {
                    ctx.request_capture = Some(false);
                    ctx.dirty_paint = true;
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, dx: f32, dy: f32) -> bool {
        let (_, _, max_sx, max_sy, _, _) = Self::metrics(ctx.rect, ctx.props, ctx.state);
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
        let next_y = if max_sy > 0.5 {
            (sy - dy as f64).clamp(0.0, max_sy as f64)
        } else {
            (sy - dy as f64).max(0.0)
        };
        let next_x = if max_sx > 0.5 {
            (sx - dx as f64).clamp(0.0, max_sx as f64)
        } else {
            (sx - dx as f64).max(0.0)
        };
        ctx.state
            .insert("scroll_y".into(), TypedValue::Float(next_y));
        ctx.state
            .insert("scroll_x".into(), TypedValue::Float(next_x));
        ctx.state.insert(
            "__pinned_bottom".into(),
            TypedValue::Bool((max_sy as f64 - next_y) <= 2.0),
        );
        ctx.dirty_paint = true;
        true
    }
}

// ============================================================================
// 10. TreeView (Stable IDs, Expand/Collapse, Multi-Select, Inline Rename, Drag Reparent — C2/G-42)
// ============================================================================

#[derive(Debug, Clone)]
struct TreeNodeRow {
    id: String,
    depth: usize,
    icon: String,
    icon_color: Option<Color>,
    icon_texture: Option<u32>,
    icon_uv: Rect,
    icon_tint: Color,
    label: String,
    badge: Option<String>,
    has_children: bool,
    default_expanded: bool,
}

struct TreeViewWidget;

impl TreeViewWidget {
    /// Parse rows from `TypedValue::Record`, `"id::depth:icon:label"`, or legacy `"depth:icon:label"`.
    fn parse_rows(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Vec<TreeNodeRow> {
        let mut raw: Vec<TreeNodeRow> = match props.get("rows") {
            Some(TypedValue::List(items)) => items
                .iter()
                .enumerate()
                .map(|(idx, item)| match item {
                    TypedValue::Record(rec) => {
                        let label = rec_str(rec, "label")
                            .or_else(|| rec_str(rec, "text"))
                            .unwrap_or("")
                            .to_string();
                        let id = rec
                            .get("id")
                            .map(|v| match v {
                                TypedValue::Int(i) => i.to_string(),
                                _ => v.as_str().unwrap_or(&label).to_string(),
                            })
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| {
                                if label.is_empty() {
                                    format!("row_{idx}")
                                } else {
                                    label.clone()
                                }
                            });
                        let depth = rec
                            .get("depth")
                            .and_then(TypedValue::as_f64)
                            .unwrap_or(0.0)
                            .max(0.0) as usize;
                        let icon = rec_str(rec, "icon").unwrap_or("item").to_string();
                        let icon_color = rec_color(rec, "icon_color");
                        let icon_texture = rec_u32(rec, "icon_texture");
                        let icon_uv = parse_uv_value(rec.get("icon_uv"));
                        let icon_tint = rec_color(rec, "icon_tint").unwrap_or(Color::WHITE);
                        let badge = rec_str(rec, "badge").map(str::to_string);
                        let has_children = rec_bool(rec, "has_children").unwrap_or(false);
                        let default_expanded = rec_bool(rec, "expanded").unwrap_or(true);
                        let display_label = state
                            .get(&format!("__rename:{id}"))
                            .and_then(TypedValue::as_str)
                            .map(str::to_string)
                            .unwrap_or(label);
                        TreeNodeRow {
                            id,
                            depth,
                            icon,
                            icon_color,
                            icon_texture,
                            icon_uv,
                            icon_tint,
                            label: display_label,
                            badge,
                            has_children,
                            default_expanded,
                        }
                    }
                    other => {
                        let s = match other {
                            TypedValue::String(s) | TypedValue::Enum(s) => s.as_str(),
                            _ => "",
                        };
                        Self::parse_string_row(s, state)
                    }
                })
                .collect(),
            Some(TypedValue::String(s)) if !s.is_empty() => s
                .split('|')
                .map(|part| Self::parse_string_row(part.trim(), state))
                .collect(),
            _ => Vec::new(),
        };
        // Infer `has_children` when a subsequent row is deeper
        for i in 0..raw.len() {
            if i + 1 < raw.len() && raw[i + 1].depth > raw[i].depth {
                raw[i].has_children = true;
            }
        }
        raw
    }

    fn parse_string_row(raw: &str, state: &IndexMap<String, TypedValue>) -> TreeNodeRow {
        let (explicit_id, body) = if let Some((id, rest)) = raw.split_once("::") {
            (Some(id.trim().to_string()), rest.trim())
        } else {
            (None, raw)
        };
        let parts: Vec<&str> = body.split(':').collect();
        let (depth, icon, label) = if parts.len() >= 3 {
            let depth = parts[0].trim().parse::<usize>().unwrap_or(0);
            (
                depth,
                parts[1].trim().to_string(),
                parts[2..].join(":").trim().to_string(),
            )
        } else {
            (0, "item".into(), body.to_string())
        };
        let default_expanded = icon != "collapsed";
        let id = explicit_id.unwrap_or_else(|| label.clone());
        let display_label = state
            .get(&format!("__rename:{id}"))
            .and_then(TypedValue::as_str)
            .map(str::to_string)
            .unwrap_or(label);
        TreeNodeRow {
            id,
            depth,
            icon,
            icon_color: None,
            icon_texture: None,
            icon_uv: Rect::new(0.0, 0.0, 1.0, 1.0),
            icon_tint: Color::WHITE,
            label: display_label,
            badge: None,
            has_children: false,
            default_expanded,
        }
    }

    fn is_expanded(row: &TreeNodeRow, state: &IndexMap<String, TypedValue>) -> bool {
        if let Some(TypedValue::Bool(ov)) = state.get(&format!("__exp:{}", row.id)) {
            return *ov;
        }
        let collapsed = state_string_list(state, "collapsed_ids");
        if collapsed.iter().any(|c| c == &row.id) {
            return false;
        }
        row.default_expanded
    }

    fn visible_rows(
        all: &[TreeNodeRow],
        state: &IndexMap<String, TypedValue>,
    ) -> Vec<(usize, bool)> {
        let mut vis = Vec::with_capacity(all.len());
        let mut hidden_below_depth: Option<usize> = None;
        for (i, row) in all.iter().enumerate() {
            if let Some(hd) = hidden_below_depth {
                if row.depth > hd {
                    continue;
                }
                hidden_below_depth = None;
            }
            let expanded = Self::is_expanded(row, state);
            vis.push((i, expanded));
            if row.has_children && !expanded {
                hidden_below_depth = Some(row.depth);
            }
        }
        vis
    }

    fn selected_set(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Vec<String> {
        let from_state = state_string_list(state, "selected_ids");
        if !from_state.is_empty() {
            return from_state;
        }
        if let Some(TypedValue::List(items)) = props.get("selected_ids") {
            let v: Vec<String> = items
                .iter()
                .filter_map(|i| i.as_str().map(str::to_string))
                .collect();
            if !v.is_empty() {
                return v;
            }
        }
        let primary = props
            .get("value")
            .or_else(|| state.get("value"))
            .and_then(TypedValue::as_str)
            .unwrap_or("");
        if primary.is_empty() {
            Vec::new()
        } else {
            vec![primary.to_string()]
        }
    }

    fn toggle_expand(ctx: &mut WidgetEventCtx<'_>, id: &str, currently_expanded: bool) {
        let next = !currently_expanded;
        ctx.state
            .insert(format!("__exp:{id}"), TypedValue::Bool(next));
        let mut collapsed = state_string_list(ctx.state, "collapsed_ids");
        if next {
            collapsed.retain(|c| c != id);
        } else if !collapsed.iter().any(|c| c == id) {
            collapsed.push(id.to_string());
        }
        ctx.state.insert(
            "collapsed_ids".into(),
            TypedValue::List(collapsed.into_iter().map(TypedValue::String).collect()),
        );
        ctx.emitted_actions.push(ActionRef {
            name: "tree_toggle".into(),
            args: vec![id.to_string(), next.to_string()],
        });
        ctx.dirty_paint = true;
    }

    fn select_row(
        ctx: &mut WidgetEventCtx<'_>,
        all: &[TreeNodeRow],
        vis: &[(usize, bool)],
        vis_idx: usize,
        multi: bool,
    ) {
        let Some(&(row_idx, _)) = vis.get(vis_idx) else {
            return;
        };
        let id = all[row_idx].id.clone();
        let mut sel = Self::selected_set(ctx.props, ctx.state);
        if multi && ctx.modifiers.ctrl {
            if let Some(pos) = sel.iter().position(|s| s == &id) {
                sel.remove(pos);
            } else {
                sel.push(id.clone());
            }
        } else if multi && ctx.modifiers.shift {
            let anchor = ctx
                .state
                .get("anchor_vis_idx")
                .and_then(TypedValue::as_f64)
                .map(|v| v as usize)
                .unwrap_or(vis_idx);
            let lo = anchor.min(vis_idx);
            let hi = anchor.max(vis_idx).min(vis.len().saturating_sub(1));
            sel = (lo..=hi).map(|vi| all[vis[vi].0].id.clone()).collect();
        } else {
            sel = vec![id.clone()];
            ctx.state
                .insert("anchor_vis_idx".into(), TypedValue::Int(vis_idx as i64));
        }
        ctx.state
            .insert("value".into(), TypedValue::String(id.clone()));
        ctx.state.insert(
            "selected_ids".into(),
            TypedValue::List(sel.into_iter().map(TypedValue::String).collect()),
        );
        ctx.propose_bind_write(TypedValue::String(id));
        ctx.dirty_paint = true;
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

        let all_rows = Self::parse_rows(ctx.props, ctx.state);
        let vis_rows = Self::visible_rows(&all_rows, ctx.state);
        let row_h = prop_f32(ctx.props, "row").unwrap_or(24.0).max(18.0);
        let scroll_y = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        let selected_ids = Self::selected_set(ctx.props, ctx.state);
        let renaming_id = ctx.state.get("renaming_id").and_then(TypedValue::as_str);
        let rename_buf = ctx
            .state
            .get("rename_buf")
            .and_then(TypedValue::as_str)
            .unwrap_or("");
        let drop_target_id = ctx.state.get("drop_target_id").and_then(TypedValue::as_str);
        let drop_zone = ctx.state.get("drop_zone").and_then(TypedValue::as_str);

        let mut inner = Vec::new();
        if let Ok(vis) =
            fixed_visible_range(vis_rows.len(), row_h, scroll_y, ctx.rect.h.max(1.0), 1)
        {
            for (vi, &(row_idx, expanded)) in
                vis_rows.iter().enumerate().take(vis.end).skip(vis.start)
            {
                let row = &all_rows[row_idx];
                let y = ctx.rect.y + 4.0 + vi as f32 * row_h - scroll_y;
                let rr = Rect::new(ctx.rect.x + 2.0, y, ctx.rect.w - 4.0, row_h);
                let active = selected_ids.iter().any(|s| s == &row.id);
                if active {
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

                // Drag reparent / reorder drop feedback (`C2`, `C5`)
                if drop_target_id == Some(row.id.as_str()) {
                    match drop_zone {
                        Some("before") => {
                            push_rect(
                                &mut inner,
                                Rect::new(rr.x + 4.0, rr.y, (rr.w - 8.0).max(4.0), 2.0),
                                1.0,
                                Some(PaintFill::Solid(pal.accent_hover)),
                                None,
                                None,
                            );
                        }
                        Some("after") => {
                            push_rect(
                                &mut inner,
                                Rect::new(
                                    rr.x + 4.0,
                                    rr.bottom() - 2.0,
                                    (rr.w - 8.0).max(4.0),
                                    2.0,
                                ),
                                1.0,
                                Some(PaintFill::Solid(pal.accent_hover)),
                                None,
                                None,
                            );
                        }
                        _ => {
                            push_rect(
                                &mut inner,
                                rr,
                                3.0,
                                Some(PaintFill::Solid(with_alpha(pal.accent, 42))),
                                Some(StrokeStyle {
                                    color: pal.accent_hover,
                                    width: 1.5,
                                }),
                                None,
                            );
                        }
                    }
                }

                let indent = 8.0 + row.depth as f32 * 14.0;
                // Disclosure chevron for parent nodes (`C2`)
                if row.has_children {
                    push_text(
                        &mut inner,
                        if expanded { "▾" } else { "▸" },
                        rr.x + indent,
                        rr.y + row_h * 0.5,
                        11.0,
                        700,
                        pal.text_muted,
                        TextAlign::Left,
                        None,
                        "sans",
                    );
                }
                let icon_x = rr.x + indent + 14.0;
                if row.icon_texture.is_some() {
                    let isz = (row_h - 8.0).clamp(12.0, 16.0);
                    emit_icon_cmd(
                        &mut inner,
                        Rect::new(icon_x, rr.y + (row_h - isz) * 0.5, isz, isz),
                        row.icon_texture,
                        row.icon_uv,
                        row.icon_tint,
                        None,
                        11.0,
                    );
                } else {
                    let glyph = match row.icon.as_str() {
                        "dir" | "folder" => {
                            if expanded {
                                "▾"
                            } else {
                                "▸"
                            }
                        }
                        "collapsed" => "▸",
                        "cam" | "camera" => "C",
                        "light" => "L",
                        "mesh" | "cube" => "M",
                        "audio" => "A",
                        "script" => "S",
                        "prefab" => "P",
                        "vfx" => "*",
                        "item" | "" => "•",
                        other => other,
                    };
                    let glyph_col = row.icon_color.unwrap_or(match row.icon.as_str() {
                        "dir" | "folder" | "collapsed" => pal.warning,
                        "cam" | "camera" => pal.accent_hover,
                        "light" => pal.success,
                        "mesh" | "cube" => pal.accent,
                        "vfx" => pal.danger,
                        _ => pal.text_muted,
                    });
                    // Avoid double chevron when `has_children` already drew disclosure arrow for folder icon
                    if !(row.has_children
                        && matches!(row.icon.as_str(), "dir" | "folder" | "collapsed"))
                    {
                        push_text(
                            &mut inner,
                            glyph,
                            icon_x,
                            rr.y + row_h * 0.5,
                            11.0,
                            700,
                            glyph_col,
                            TextAlign::Left,
                            None,
                            "monospace",
                        );
                    }
                }

                let label_x = icon_x + 16.0;
                let badge_w = row
                    .badge
                    .as_ref()
                    .map(|b| (b.chars().count() as f32 * 7.0 + 12.0).max(24.0))
                    .unwrap_or(0.0);
                let label_max_w = (rr.right() - label_x - badge_w - 8.0).max(16.0);

                if renaming_id == Some(row.id.as_str()) {
                    let er = Rect::new(label_x - 3.0, rr.y + 2.0, label_max_w + 4.0, row_h - 4.0);
                    push_rect(
                        &mut inner,
                        er,
                        3.0,
                        Some(PaintFill::Solid(pal.input_bg)),
                        Some(StrokeStyle {
                            color: pal.accent_hover,
                            width: 1.5,
                        }),
                        None,
                    );
                    push_text(
                        &mut inner,
                        rename_buf,
                        er.x + 5.0,
                        er.y + er.h * 0.5,
                        12.0,
                        500,
                        pal.text,
                        TextAlign::Left,
                        Some((er.w - 10.0).max(8.0)),
                        "sans",
                    );
                    let cx = (er.x
                        + 5.0
                        + ctx.text_measurer.cursor_x_for_byte(
                            rename_buf,
                            rename_buf.len(),
                            "sans",
                            12.0,
                            500,
                        ))
                    .min(er.right() - 4.0);
                    inner.push(DisplayCmd::DrawLine {
                        x1: cx,
                        y1: er.y + 3.0,
                        x2: cx,
                        y2: er.bottom() - 3.0,
                        stroke: StrokeStyle {
                            color: pal.accent_hover,
                            width: 1.5,
                        },
                    });
                } else {
                    push_text(
                        &mut inner,
                        &row.label,
                        label_x,
                        rr.y + row_h * 0.5,
                        12.5,
                        if active { 600 } else { 400 },
                        pal.text,
                        TextAlign::Left,
                        Some(label_max_w),
                        "sans",
                    );
                }

                if let Some(ref b) = row.badge {
                    let br = Rect::new(
                        rr.right() - badge_w - 4.0,
                        rr.y + (row_h - 16.0) * 0.5,
                        badge_w,
                        16.0,
                    );
                    push_rect(
                        &mut inner,
                        br,
                        8.0,
                        Some(PaintFill::Solid(with_alpha(pal.surface_alt, 220))),
                        Some(StrokeStyle {
                            color: pal.border,
                            width: 1.0,
                        }),
                        None,
                    );
                    push_text(
                        &mut inner,
                        b,
                        br.x + br.w * 0.5,
                        br.y + br.h * 0.5,
                        10.0,
                        600,
                        pal.text_muted,
                        TextAlign::Center,
                        None,
                        "monospace",
                    );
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
        let all_rows = Self::parse_rows(ctx.props, ctx.state);
        let vis_rows = Self::visible_rows(&all_rows, ctx.state);
        let row_h = prop_f32(ctx.props, "row").unwrap_or(24.0).max(18.0);
        let scroll_y = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
        let vi = (((y - ctx.rect.y - 4.0 + scroll_y).max(0.0)) / row_h).floor() as usize;

        if kind == "doubleclick" && button == PointerButton::Left {
            if prop_bool(ctx.props, "editable").unwrap_or(false) {
                if let Some(&(row_idx, _)) = vis_rows.get(vi) {
                    let row = &all_rows[row_idx];
                    ctx.state
                        .insert("renaming_id".into(), TypedValue::String(row.id.clone()));
                    ctx.state
                        .insert("rename_buf".into(), TypedValue::String(row.label.clone()));
                    ctx.dirty_paint = true;
                    return true;
                }
            }
            return false;
        }

        if kind == "pointerdown" && button == PointerButton::Left {
            if let Some(&(row_idx, _)) = vis_rows.get(vi) {
                let row = &all_rows[row_idx];
                if prop_bool(ctx.props, "draggable").unwrap_or(false) {
                    ctx.state
                        .insert("drag_row_id".into(), TypedValue::String(row.id.clone()));
                    ctx.state
                        .insert("drag_start_y".into(), TypedValue::Float(y as f64));
                    ctx.start_drag = Some(DragPayload {
                        kind: prop_str(ctx.props, "drag_kind")
                            .unwrap_or("tree_node")
                            .to_string(),
                        data: row.id.clone(),
                        label: row.label.clone(),
                    });
                }
            }
            return true;
        }

        if kind == "pointermove" {
            if let Some(drag_id) = ctx
                .state
                .get("drag_row_id")
                .and_then(TypedValue::as_str)
                .map(str::to_string)
            {
                let start_y = ctx
                    .state
                    .get("drag_start_y")
                    .and_then(TypedValue::as_f64)
                    .unwrap_or(y as f64) as f32;
                if (y - start_y).abs() >= 5.0 {
                    if let Some(&(row_idx, _)) = vis_rows.get(vi) {
                        let target = &all_rows[row_idx];
                        if target.id != drag_id {
                            let row_top = ctx.rect.y + 4.0 + vi as f32 * row_h - scroll_y;
                            let frac = ((y - row_top) / row_h).clamp(0.0, 1.0);
                            let zone = if frac < 0.25 {
                                "before"
                            } else if frac > 0.75 {
                                "after"
                            } else {
                                "into"
                            };
                            ctx.state.insert(
                                "drop_target_id".into(),
                                TypedValue::String(target.id.clone()),
                            );
                            ctx.state
                                .insert("drop_zone".into(), TypedValue::String(zone.into()));
                            ctx.dirty_paint = true;
                            return true;
                        }
                    }
                }
            }
            return false;
        }

        if kind != "pointerup" {
            return kind == "pointerdown";
        }
        if button != PointerButton::Left && ctx.state.contains_key("drag_row_id") {
            return false;
        }

        // Complete internal tree reparent / reorder if active (`C2`)
        let drag_row = ctx
            .state
            .shift_remove("drag_row_id")
            .and_then(|v| v.as_str().map(str::to_string));
        let drop_target = ctx
            .state
            .shift_remove("drop_target_id")
            .and_then(|v| v.as_str().map(str::to_string));
        let drop_zone = ctx
            .state
            .shift_remove("drop_zone")
            .and_then(|v| v.as_str().map(str::to_string));
        if let (Some(src), Some(dst), Some(zone)) = (drag_row, drop_target, drop_zone) {
            if src != dst {
                ctx.emitted_actions.push(ActionRef {
                    name: "tree_reparent".into(),
                    args: vec![src, dst, zone],
                });
                ctx.dirty_paint = true;
                return true;
            }
        }

        if !ctx.press_matched {
            return false;
        }
        let Some(&(row_idx, expanded)) = vis_rows.get(vi) else {
            return false;
        };
        let row = &all_rows[row_idx];
        let indent = 8.0 + row.depth as f32 * 14.0;
        let chevron_end = ctx.rect.x + 2.0 + indent + 16.0;
        if button == PointerButton::Left && row.has_children && x <= chevron_end {
            Self::toggle_expand(ctx, &row.id, expanded);
            return true;
        }

        let multi = prop_bool(ctx.props, "multi_select").unwrap_or(false);
        Self::select_row(ctx, &all_rows, &vis_rows, vi, multi);
        if button == PointerButton::Right {
            if let Some(menu_id) = prop_str(ctx.props, "context_menu").filter(|s| !s.is_empty()) {
                ctx.open_context_menu = Some((menu_id.to_string(), x, y));
            }
            ctx.emitted_actions.push(ActionRef {
                name: "context_menu".into(),
                args: vec![row.id.clone()],
            });
        } else {
            ctx.emit_node_action();
        }
        true
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, _dx: f32, dy: f32) -> bool {
        let all_rows = Self::parse_rows(ctx.props, ctx.state);
        let vis_len = Self::visible_rows(&all_rows, ctx.state).len();
        let row_h = prop_f32(ctx.props, "row").unwrap_or(24.0).max(18.0) as f64;
        let max_s = (vis_len as f64 * row_h - ctx.rect.h as f64 + 8.0).max(0.0);
        let cur = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0);
        ctx.state.insert(
            "scroll_y".into(),
            TypedValue::Float((cur - dy as f64).clamp(0.0, max_s)),
        );
        ctx.dirty_paint = true;
        true
    }

    fn on_text_input(&self, ctx: &mut WidgetEventCtx<'_>, text: &str) -> bool {
        if !ctx.state.contains_key("renaming_id") {
            return false;
        }
        let mut buf = ctx
            .state
            .get("rename_buf")
            .and_then(TypedValue::as_str)
            .unwrap_or("")
            .to_string();
        buf.push_str(text);
        ctx.state
            .insert("rename_buf".into(), TypedValue::String(buf));
        ctx.dirty_paint = true;
        true
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        // Inline rename key handling (`C2`)
        if let Some(ren_id) = ctx
            .state
            .get("renaming_id")
            .and_then(TypedValue::as_str)
            .map(str::to_string)
        {
            match key.key.as_str() {
                "Backspace" => {
                    let mut buf = ctx
                        .state
                        .get("rename_buf")
                        .and_then(TypedValue::as_str)
                        .unwrap_or("")
                        .to_string();
                    buf.pop();
                    ctx.state
                        .insert("rename_buf".into(), TypedValue::String(buf));
                    ctx.dirty_paint = true;
                    return true;
                }
                "Enter" => {
                    let new_name = ctx
                        .state
                        .get("rename_buf")
                        .and_then(TypedValue::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    ctx.state.shift_remove("renaming_id");
                    ctx.state.shift_remove("rename_buf");
                    if !new_name.is_empty() {
                        ctx.state.insert(
                            format!("__rename:{ren_id}"),
                            TypedValue::String(new_name.clone()),
                        );
                        ctx.emitted_actions.push(ActionRef {
                            name: "tree_rename".into(),
                            args: vec![ren_id, new_name],
                        });
                    }
                    ctx.dirty_paint = true;
                    return true;
                }
                "Escape" => {
                    ctx.state.shift_remove("renaming_id");
                    ctx.state.shift_remove("rename_buf");
                    ctx.dirty_paint = true;
                    return true;
                }
                _ => {
                    if let Some(ref t) = key.text {
                        return self.on_text_input(ctx, t);
                    }
                    return false;
                }
            }
        }

        let all_rows = Self::parse_rows(ctx.props, ctx.state);
        let vis_rows = Self::visible_rows(&all_rows, ctx.state);
        if vis_rows.is_empty() {
            return false;
        }
        let cur = ctx
            .props
            .get("value")
            .or_else(|| ctx.state.get("value"))
            .and_then(TypedValue::as_str)
            .unwrap_or("");
        let vi = vis_rows
            .iter()
            .position(|(ri, _)| all_rows[*ri].id == cur)
            .unwrap_or(0);
        let (cur_row_idx, cur_expanded) = vis_rows[vi];
        let cur_row = &all_rows[cur_row_idx];
        match key.key.as_str() {
            "ArrowDown" => {
                let ni = (vi + 1).min(vis_rows.len() - 1);
                Self::select_row(ctx, &all_rows, &vis_rows, ni, false);
                ctx.emit_node_action();
                true
            }
            "ArrowUp" => {
                let ni = vi.saturating_sub(1);
                Self::select_row(ctx, &all_rows, &vis_rows, ni, false);
                ctx.emit_node_action();
                true
            }
            "ArrowRight" => {
                if cur_row.has_children && !cur_expanded {
                    Self::toggle_expand(ctx, &cur_row.id, false);
                    return true;
                }
                if vi + 1 < vis_rows.len() {
                    Self::select_row(ctx, &all_rows, &vis_rows, vi + 1, false);
                    ctx.emit_node_action();
                    return true;
                }
                false
            }
            "ArrowLeft" => {
                if cur_row.has_children && cur_expanded {
                    Self::toggle_expand(ctx, &cur_row.id, true);
                    return true;
                }
                if cur_row.depth > 0 {
                    if let Some(parent_vi) = (0..vi)
                        .rev()
                        .find(|&pvi| all_rows[vis_rows[pvi].0].depth < cur_row.depth)
                    {
                        Self::select_row(ctx, &all_rows, &vis_rows, parent_vi, false);
                        ctx.emit_node_action();
                        return true;
                    }
                }
                false
            }
            "F2" if prop_bool(ctx.props, "editable").unwrap_or(false) => {
                ctx.state
                    .insert("renaming_id".into(), TypedValue::String(cur_row.id.clone()));
                ctx.state.insert(
                    "rename_buf".into(),
                    TypedValue::String(cur_row.label.clone()),
                );
                ctx.dirty_paint = true;
                true
            }
            _ => false,
        }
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

    /// Zero-copy row accessor returning either a structured `TypedValue::Record` or a raw string (`C1`, `G-12`).
    fn row_item_at(props: &IndexMap<String, TypedValue>, idx: usize) -> Option<&TypedValue> {
        match props.get("rows") {
            Some(TypedValue::List(items)) => items.get(idx),
            _ => None,
        }
    }

    fn row_stable_id<'a>(props: &'a IndexMap<String, TypedValue>, idx: usize) -> Cow<'a, str> {
        if let Some(TypedValue::Record(rec)) = Self::row_item_at(props, idx) {
            if let Some(idv) = rec.get("id") {
                return match idv {
                    TypedValue::String(s) | TypedValue::Enum(s) => Cow::Borrowed(s.as_str()),
                    TypedValue::Int(i) => Cow::Owned(i.to_string()),
                    _ => Cow::Owned(format!("row_{idx}")),
                };
            }
            if let Some(TypedValue::List(cells)) = rec.get("cells") {
                if let Some(first) = cells.first() {
                    return match first {
                        TypedValue::String(s) => Cow::Borrowed(s.as_str()),
                        TypedValue::Record(cr) => Cow::Borrowed(rec_str(cr, "text").unwrap_or("")),
                        _ => Cow::Owned(format!("row_{idx}")),
                    };
                }
            }
            return Cow::Owned(format!("row_{idx}"));
        }
        if let Some(s) = prop_list_item_str(props, "rows", idx) {
            return match s {
                Cow::Borrowed(b) => Cow::Borrowed(Self::split_row_id(b).0),
                Cow::Owned(o) => Cow::Owned(Self::split_row_id(&o).0.to_string()),
            };
        }
        Cow::Owned(format!("row_{idx}"))
    }

    fn row_cell_text<'a>(
        props: &'a IndexMap<String, TypedValue>,
        idx: usize,
        col: usize,
    ) -> Cow<'a, str> {
        if let Some(TypedValue::Record(rec)) = Self::row_item_at(props, idx) {
            if let Some(TypedValue::List(cells)) = rec.get("cells") {
                if let Some(c) = cells.get(col) {
                    return match c {
                        TypedValue::String(s) | TypedValue::Enum(s) => Cow::Borrowed(s.as_str()),
                        TypedValue::Int(i) => Cow::Owned(i.to_string()),
                        TypedValue::Float(f) => Cow::Owned(format!("{f:.2}")),
                        TypedValue::Record(cr) => Cow::Borrowed(rec_str(cr, "text").unwrap_or("")),
                        _ => Cow::Borrowed(""),
                    };
                }
            }
            return Cow::Borrowed("");
        }
        if let Some(s) = prop_list_item_str(props, "rows", idx) {
            let owned = match s {
                Cow::Borrowed(b) => Self::split_row_id(b)
                    .1
                    .split('|')
                    .nth(col)
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                Cow::Owned(o) => Self::split_row_id(&o)
                    .1
                    .split('|')
                    .nth(col)
                    .unwrap_or("")
                    .trim()
                    .to_string(),
            };
            return Cow::Owned(owned);
        }
        Cow::Borrowed("")
    }

    fn effective_scroll_y(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        row_count: usize,
        row_h: f32,
        body_h: f32,
    ) -> f32 {
        let max_s = ((row_count as f32 * row_h) - body_h).max(0.0);
        let stick = prop_bool(props, "stick_to_bottom").unwrap_or(false);
        let user_up = state
            .get("user_scrolled_up")
            .and_then(TypedValue::as_bool)
            .unwrap_or(false);
        if stick && !user_up {
            max_s
        } else {
            (state
                .get("scroll_y")
                .and_then(TypedValue::as_f64)
                .unwrap_or(0.0) as f32)
                .clamp(0.0, max_s)
        }
    }

    fn selected_ids(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Vec<String> {
        let from_state = state_string_list(state, "selected_ids");
        if !from_state.is_empty() {
            return from_state;
        }
        if let Some(TypedValue::List(items)) = props.get("selected_ids") {
            let v: Vec<String> = items
                .iter()
                .filter_map(|i| i.as_str().map(str::to_string))
                .collect();
            if !v.is_empty() {
                return v;
            }
        }
        let primary = props
            .get("value")
            .or_else(|| state.get("value"))
            .and_then(TypedValue::as_str)
            .unwrap_or("");
        if primary.is_empty() {
            Vec::new()
        } else {
            vec![primary.to_string()]
        }
    }

    /// Compute a lightweight O(1) content fingerprint for sort-cache invalidation (`M8.5`).
    fn rows_fingerprint(props: &IndexMap<String, TypedValue>, row_count: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        row_count.hash(&mut h);
        if row_count > 0 {
            for idx in [0usize, row_count / 3, (row_count * 2) / 3, row_count - 1] {
                let id = Self::row_stable_id(props, idx);
                id.as_ref().hash(&mut h);
                let c0 = Self::row_cell_text(props, idx, 0);
                c0.as_ref().hash(&mut h);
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
            let ca = Self::row_cell_text(props, a, sc);
            let cb = Self::row_cell_text(props, b, sc);
            let ord = match (
                Self::parse_sortable_number(ca.as_ref()),
                Self::parse_sortable_number(cb.as_ref()),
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
        let body_y = ctx.rect.y + header_h;
        let body_h = (ctx.rect.h - header_h).max(1.0);
        let scroll_y = Self::effective_scroll_y(ctx.props, ctx.state, row_count, row_h, body_h);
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
        let selected_list = Self::selected_ids(ctx.props, ctx.state);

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

        // Virtualized body clip (`VIRT-01`, `C1`: ZERO full-list clone; O(visible) commands for both String & Record rows!)
        let sorted_perm =
            Self::sorted_indices(ctx.author_id, ctx.props, row_count, sort_col, sort_asc);
        let mut body_cmds = Vec::new();
        if let Ok(vis) = fixed_visible_range(row_count, row_h, scroll_y, body_h, 1) {
            for ri in vis.start..vis.end {
                let src_idx = sorted_perm.as_ref().map(|p| p[ri]).unwrap_or(ri);
                let y = body_y + ri as f32 * row_h - scroll_y;
                let rr = Rect::new(
                    ctx.rect.x + 1.0,
                    y,
                    (ctx.rect.w - sb_w - 2.0).max(1.0),
                    row_h,
                );
                let row_id = Self::row_stable_id(ctx.props, src_idx);
                let raw_item = Self::row_item_at(ctx.props, src_idx);
                let rec_opt = match raw_item {
                    Some(TypedValue::Record(rec)) => Some(rec),
                    _ => None,
                };
                let active = selected_list.iter().any(|s| s == row_id.as_ref());
                let custom_row_bg = rec_opt.and_then(|rec| rec_color(rec, "bg"));
                let custom_row_color = rec_opt.and_then(|rec| rec_color(rec, "row_color"));

                if active {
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
                } else if let Some(rbg) = custom_row_bg {
                    push_rect(
                        &mut body_cmds,
                        rr,
                        0.0,
                        Some(PaintFill::Solid(rbg)),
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

                if let Some(rec) = rec_opt {
                    let row_icon = rec_str(rec, "icon");
                    let row_icon_tex = rec_u32(rec, "icon_texture");
                    let row_icon_uv = parse_uv_value(rec.get("icon_uv"));
                    let row_icon_tint = rec_color(rec, "icon_tint").unwrap_or(Color::WHITE);
                    if let Some(TypedValue::List(cells)) = rec.get("cells") {
                        for (ci, cell_val) in cells.iter().take(col_count).enumerate() {
                            let cw = col_widths[ci];
                            let cx = col_xs[ci];
                            let align = col_aligns.get(ci).copied().unwrap_or(TextAlign::Left);
                            let col_name_lc = cols
                                .get(ci)
                                .map(|c| c.to_ascii_lowercase())
                                .unwrap_or_default();
                            let (
                                text_str,
                                cell_color,
                                cell_bg,
                                is_badge,
                                is_link,
                                is_btn,
                                cell_icon,
                                cell_icon_col,
                                cell_icon_tex,
                                cell_icon_uv,
                                cell_icon_tint,
                                font_override,
                                bold_override,
                            ) = match cell_val {
                                TypedValue::Record(cr) => (
                                    Cow::Borrowed(rec_str(cr, "text").unwrap_or("")),
                                    rec_color(cr, "color"),
                                    rec_color(cr, "bg"),
                                    rec_bool(cr, "badge").unwrap_or(false),
                                    rec_bool(cr, "link").unwrap_or(false),
                                    rec_bool(cr, "button").unwrap_or(false),
                                    rec_str(cr, "icon"),
                                    rec_color(cr, "icon_color"),
                                    rec_u32(cr, "icon_texture"),
                                    parse_uv_value(cr.get("icon_uv")),
                                    rec_color(cr, "icon_tint").unwrap_or(Color::WHITE),
                                    rec_str(cr, "font"),
                                    rec_bool(cr, "bold").unwrap_or(false),
                                ),
                                TypedValue::String(s) | TypedValue::Enum(s) => (
                                    Cow::Borrowed(s.as_str()),
                                    None,
                                    None,
                                    false,
                                    false,
                                    false,
                                    None,
                                    None,
                                    None,
                                    Rect::new(0.0, 0.0, 1.0, 1.0),
                                    Color::WHITE,
                                    None,
                                    false,
                                ),
                                TypedValue::Int(i) => (
                                    Cow::Owned(i.to_string()),
                                    None,
                                    None,
                                    false,
                                    false,
                                    false,
                                    None,
                                    None,
                                    None,
                                    Rect::new(0.0, 0.0, 1.0, 1.0),
                                    Color::WHITE,
                                    None,
                                    false,
                                ),
                                TypedValue::Float(f) => (
                                    Cow::Owned(format!("{f:.2}")),
                                    None,
                                    None,
                                    false,
                                    false,
                                    false,
                                    None,
                                    None,
                                    None,
                                    Rect::new(0.0, 0.0, 1.0, 1.0),
                                    Color::WHITE,
                                    None,
                                    false,
                                ),
                                _ => (
                                    Cow::Borrowed(""),
                                    None,
                                    None,
                                    false,
                                    false,
                                    false,
                                    None,
                                    None,
                                    None,
                                    Rect::new(0.0, 0.0, 1.0, 1.0),
                                    Color::WHITE,
                                    None,
                                    false,
                                ),
                            };
                            let cell = text_str.as_ref();
                            let eff_icon = cell_icon.or(if ci == 0 { row_icon } else { None });
                            let eff_icon_tex =
                                cell_icon_tex.or(if ci == 0 { row_icon_tex } else { None });
                            let eff_icon_uv = if cell_icon_tex.is_some() {
                                cell_icon_uv
                            } else {
                                row_icon_uv
                            };
                            let eff_icon_tint = if cell_icon_tex.is_some() {
                                cell_icon_tint
                            } else {
                                row_icon_tint
                            };

                            if is_btn {
                                let bh = (row_h - 6.0).clamp(16.0, 22.0);
                                let bw = (ctx.text_measurer.cursor_x_for_byte(
                                    cell,
                                    cell.len(),
                                    "sans",
                                    11.0,
                                    600,
                                ) + 16.0)
                                    .min((cw - 12.0).max(24.0))
                                    .max(36.0);
                                let br = Rect::new(cx + 6.0, y + (row_h - bh) * 0.5, bw, bh);
                                push_rect(
                                    &mut body_cmds,
                                    br,
                                    4.0,
                                    Some(PaintFill::Solid(cell_bg.unwrap_or(pal.surface_alt))),
                                    Some(StrokeStyle {
                                        color: pal.border_strong,
                                        width: 1.0,
                                    }),
                                    None,
                                );
                                push_text(
                                    &mut body_cmds,
                                    cell,
                                    br.x + br.w * 0.5,
                                    br.y + br.h * 0.5,
                                    11.0,
                                    600,
                                    cell_color.unwrap_or(pal.text),
                                    TextAlign::Center,
                                    Some((br.w - 6.0).max(8.0)),
                                    font_override.unwrap_or("sans"),
                                );
                                continue;
                            }

                            if is_badge
                                || (cell_color.is_none()
                                    && cell_bg.is_none()
                                    && Self::severity_badge_style(cell, &pal).is_some())
                            {
                                let (badge_bg, badge_fg) = match (cell_bg, cell_color) {
                                    (Some(b), Some(f)) => (b, f),
                                    (None, Some(f)) => (with_alpha(f, 52), f),
                                    (Some(b), None) => (b, pal.text),
                                    (None, None) => Self::severity_badge_style(cell, &pal)
                                        .unwrap_or((with_alpha(pal.accent, 52), pal.accent_hover)),
                                };
                                let bw = (ctx.text_measurer.cursor_x_for_byte(
                                    cell,
                                    cell.len(),
                                    "sans",
                                    10.5,
                                    700,
                                ) + 14.0)
                                    .min((cw - 10.0).max(24.0))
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
                                    font_override.unwrap_or("sans"),
                                );
                                continue;
                            }

                            if let Some(cbg) = cell_bg {
                                push_rect(
                                    &mut body_cmds,
                                    Rect::new(cx + 1.0, y + 1.0, (cw - 2.0).max(1.0), row_h - 2.0),
                                    2.0,
                                    Some(PaintFill::Solid(cbg)),
                                    None,
                                    None,
                                );
                            }

                            let mut text_left_pad = 10.0;
                            if eff_icon_tex.is_some() || eff_icon.is_some() {
                                let isz = (row_h - 10.0).clamp(12.0, 16.0);
                                emit_icon_cmd(
                                    &mut body_cmds,
                                    Rect::new(cx + 8.0, y + (row_h - isz) * 0.5, isz, isz),
                                    eff_icon_tex,
                                    eff_icon_uv,
                                    cell_icon_col.unwrap_or(if eff_icon_tex.is_some() {
                                        eff_icon_tint
                                    } else {
                                        cell_color.or(custom_row_color).unwrap_or(pal.accent_hover)
                                    }),
                                    eff_icon,
                                    11.0,
                                );
                                text_left_pad += isz + 5.0;
                            }

                            let is_mono = col_name_lc == "size"
                                || col_name_lc == "time"
                                || col_name_lc == "code"
                                || col_name_lc == "p95"
                                || col_name_lc == "cpu";
                            let fam =
                                font_override.unwrap_or(if is_mono { "monospace" } else { "sans" });
                            let weight = if bold_override || (ci == 0 && active) {
                                600
                            } else {
                                400
                            };
                            let display_cell = truncate_for_width_measured(
                                cell,
                                (cw - text_left_pad - 8.0).max(16.0),
                                12.0,
                                weight,
                                fam,
                                ctx.text_measurer,
                            );
                            let tx = match align {
                                TextAlign::Right => cx + cw - 10.0,
                                TextAlign::Center => cx + cw * 0.5,
                                TextAlign::Left => cx + text_left_pad,
                            };
                            let fg = cell_color
                                .or(if is_link {
                                    Some(pal.accent_hover)
                                } else {
                                    None
                                })
                                .or(custom_row_color)
                                .unwrap_or(if ci == 0 || col_name_lc.contains("message") {
                                    pal.text
                                } else {
                                    pal.text_muted
                                });
                            push_text(
                                &mut body_cmds,
                                &display_cell,
                                tx,
                                y + row_h * 0.5,
                                12.0,
                                weight,
                                fg,
                                align,
                                None,
                                fam,
                            );
                            if is_link && !display_cell.is_empty() {
                                let lw = ctx.text_measurer.cursor_x_for_byte(
                                    &display_cell,
                                    display_cell.len(),
                                    fam,
                                    12.0,
                                    weight,
                                );
                                let ux0 = match align {
                                    TextAlign::Right => tx - lw,
                                    TextAlign::Center => tx - lw * 0.5,
                                    TextAlign::Left => tx,
                                };
                                body_cmds.push(DisplayCmd::DrawLine {
                                    x1: ux0,
                                    y1: y + row_h * 0.5 + 7.0,
                                    x2: (ux0 + lw).min(cx + cw - 6.0),
                                    y2: y + row_h * 0.5 + 7.0,
                                    stroke: StrokeStyle {
                                        color: fg,
                                        width: 1.0,
                                    },
                                });
                            }
                        }
                    }
                    continue;
                }

                // Legacy pipe-delimited string row path (zero-clone borrow)
                let Some(row_cow) = prop_list_item_str(ctx.props, "rows", src_idx) else {
                    continue;
                };
                let row_str = row_cow.as_ref();
                let (_, cells_str) = Self::split_row_id(row_str);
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
        let v_track_h = (body_h - 8.0).max(0.0);
        if total_h > body_h && v_track_h > 2.0 {
            let track_x = ctx.rect.right() - 10.0;
            push_rect(
                &mut body_cmds,
                Rect::new(track_x, body_y, 9.0, body_h),
                0.0,
                Some(PaintFill::Solid(with_alpha(pal.bg, 140))),
                None,
                None,
            );
            let min_thumb = 24.0_f32.min(v_track_h);
            let thumb_h = (v_track_h * (body_h / total_h.max(1.0))).clamp(min_thumb, v_track_h);
            let max_s = (total_h - body_h).max(1.0);
            let ty =
                body_y + 4.0 + (scroll_y / max_s).clamp(0.0, 1.0) * (v_track_h - thumb_h).max(0.0);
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
        let body_h = (ctx.rect.h - header_h).max(1.0);
        let scroll_y = Self::effective_scroll_y(ctx.props, ctx.state, row_count, row_h, body_h);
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
            let perm =
                Self::sorted_indices(ctx.author_id, ctx.props, row_count, sort_col, sort_asc);
            let src_idx = perm.as_ref().map(|p| p[ri]).unwrap_or(ri);
            let id_owned = Self::row_stable_id(ctx.props, src_idx).into_owned();
            // Multi-select support (`C1`): Ctrl+Click toggle, Shift+Click range
            let multi = prop_bool(ctx.props, "multi_select").unwrap_or(false);
            let mut sel = Self::selected_ids(ctx.props, ctx.state);
            if multi && ctx.modifiers.ctrl {
                if let Some(pos) = sel.iter().position(|s| s == &id_owned) {
                    sel.remove(pos);
                } else {
                    sel.push(id_owned.clone());
                }
            } else if multi && ctx.modifiers.shift {
                let anchor = ctx
                    .state
                    .get("anchor_row")
                    .and_then(TypedValue::as_f64)
                    .map(|v| v as usize)
                    .unwrap_or(ri);
                let lo = anchor.min(ri);
                let hi = anchor.max(ri).min(row_count.saturating_sub(1));
                sel = (lo..=hi)
                    .map(|r| {
                        let sidx = perm.as_ref().map(|p| p[r]).unwrap_or(r);
                        Self::row_stable_id(ctx.props, sidx).into_owned()
                    })
                    .collect();
            } else {
                sel = vec![id_owned.clone()];
                ctx.state
                    .insert("anchor_row".into(), TypedValue::Int(ri as i64));
            }
            ctx.state
                .insert("value".into(), TypedValue::String(id_owned.clone()));
            ctx.state.insert(
                "selected_ids".into(),
                TypedValue::List(sel.into_iter().map(TypedValue::String).collect()),
            );
            ctx.propose_bind_write(TypedValue::String(id_owned.clone()));

            // Check clickable link / button cell action in structured Record rows (`C1`, `G-12`)
            if button == PointerButton::Left && !cols.is_empty() {
                if let Some(TypedValue::Record(rec)) = Self::row_item_at(ctx.props, src_idx) {
                    if let Some(TypedValue::List(cells)) = rec.get("cells") {
                        let total_h = row_count as f32 * row_h;
                        let sb_w = if total_h > body_h { 12.0 } else { 2.0 };
                        let col_widths =
                            Self::compute_col_widths(&cols, ctx.props, ctx.rect.w - sb_w - 2.0);
                        let mut acc_x = ctx.rect.x + 1.0;
                        let mut clicked_col = None;
                        for (ci, &cw) in col_widths.iter().enumerate() {
                            if x >= acc_x && x <= acc_x + cw {
                                clicked_col = Some(ci);
                                break;
                            }
                            acc_x += cw;
                        }
                        if let Some(ci) = clicked_col {
                            if let Some(TypedValue::Record(cr)) = cells.get(ci) {
                                let is_clickable = rec_bool(cr, "link").unwrap_or(false)
                                    || rec_bool(cr, "button").unwrap_or(false)
                                    || rec_str(cr, "action").is_some();
                                if is_clickable {
                                    if let Some(act_str) = rec_str(cr, "action") {
                                        if let Ok(act) = ActionRef::parse(act_str) {
                                            ctx.emitted_actions.push(act);
                                        }
                                    } else {
                                        ctx.emitted_actions.push(ActionRef {
                                            name: "table_cell".into(),
                                            args: vec![id_owned.clone(), ci.to_string()],
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if button == PointerButton::Right {
                if let Some(menu_id) = prop_str(ctx.props, "context_menu").filter(|s| !s.is_empty())
                {
                    ctx.open_context_menu = Some((menu_id.to_string(), x, y));
                }
                ctx.emitted_actions.push(ActionRef {
                    name: "context_menu".into(),
                    args: vec![id_owned],
                });
            } else {
                ctx.emit_node_action();
            }
            ctx.dirty_paint = true;
            return true;
        }
        false
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, _dx: f32, dy: f32) -> bool {
        let rows_len = prop_list_len(ctx.props, "rows");
        let row_h = prop_f32(ctx.props, "row").unwrap_or(26.0).max(18.0);
        let body_h = (ctx.rect.h - 28.0).max(1.0);
        let cur = Self::effective_scroll_y(ctx.props, ctx.state, rows_len, row_h, body_h) as f64;
        let max_s = ((rows_len as f64 * row_h as f64) - body_h as f64).max(0.0);
        let next = (cur - dy as f64).clamp(0.0, max_s);
        ctx.state.insert("scroll_y".into(), TypedValue::Float(next));
        ctx.state.insert(
            "user_scrolled_up".into(),
            TypedValue::Bool(next < max_s - 2.0),
        );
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
// 13. MenuBar & ContextMenu (Nested Submenus, Separators, Shortcuts, Checkmarks, Disabled — C7/G-47)
// ============================================================================

#[derive(Debug, Clone)]
struct MenuItemSpec {
    label: String,
    action: Option<String>,
    shortcut: Option<String>,
    checked: Option<bool>,
    disabled: bool,
    separator: bool,
    tooltip: Option<String>,
    disabled_tooltip: Option<String>,
    children: Vec<MenuItemSpec>,
}

impl MenuItemSpec {
    fn from_typed_value(v: &TypedValue) -> Self {
        match v {
            TypedValue::Record(rec) => {
                let separator = rec_bool(rec, "separator").unwrap_or(false)
                    || rec_str(rec, "label").is_some_and(|l| l == "---");
                let label = rec_str(rec, "label")
                    .or_else(|| rec_str(rec, "text"))
                    .unwrap_or("")
                    .to_string();
                let children = match rec.get("children").or_else(|| rec.get("items")) {
                    Some(TypedValue::List(list)) => {
                        list.iter().map(Self::from_typed_value).collect()
                    }
                    _ => Vec::new(),
                };
                Self {
                    label,
                    action: rec_str(rec, "action").map(str::to_string),
                    shortcut: rec_str(rec, "shortcut").map(str::to_string),
                    checked: rec_bool(rec, "checked"),
                    disabled: rec_bool(rec, "disabled").unwrap_or(false),
                    separator,
                    tooltip: rec_str(rec, "tooltip").map(str::to_string),
                    disabled_tooltip: rec_str(rec, "disabled_tooltip").map(str::to_string),
                    children,
                }
            }
            other => {
                let s = other.as_str().unwrap_or("").trim();
                Self::from_shorthand(s)
            }
        }
    }

    fn from_shorthand(s: &str) -> Self {
        if s == "---" || s == "-" {
            return Self {
                label: String::new(),
                action: None,
                shortcut: None,
                checked: None,
                disabled: false,
                separator: true,
                tooltip: None,
                disabled_tooltip: None,
                children: Vec::new(),
            };
        }
        let mut label = s.to_string();
        let mut action = None;
        let mut shortcut = None;
        let mut checked = None;
        let mut disabled = false;
        let mut tooltip = None;
        let mut disabled_tooltip = None;
        if s.contains(';') {
            let mut parts = s.split(';');
            label = parts.next().unwrap_or("").trim().to_string();
            for kv in parts {
                if let Some((k, val)) = kv.split_once('=') {
                    match k.trim() {
                        "action" => action = Some(val.trim().to_string()),
                        "shortcut" => shortcut = Some(val.trim().to_string()),
                        "checked" => checked = Some(val.trim() == "true"),
                        "disabled" => disabled = val.trim() == "true",
                        "tooltip" => tooltip = Some(val.trim().to_string()),
                        "disabled_tooltip" => disabled_tooltip = Some(val.trim().to_string()),
                        _ => {}
                    }
                }
            }
        }
        Self {
            label,
            action,
            shortcut,
            checked,
            disabled,
            separator: false,
            tooltip,
            disabled_tooltip,
            children: Vec::new(),
        }
    }

    fn effective_tooltip(&self) -> Option<&str> {
        if self.disabled {
            self.disabled_tooltip
                .as_deref()
                .filter(|s| !s.is_empty())
                .or_else(|| self.tooltip.as_deref().filter(|s| !s.is_empty()))
        } else {
            self.tooltip.as_deref().filter(|s| !s.is_empty())
        }
    }

    fn row_height(&self) -> f32 {
        if self.separator {
            9.0
        } else {
            26.0
        }
    }

    fn is_selectable(&self) -> bool {
        !self.separator && !self.disabled
    }
}

fn parse_menu_items(props: &IndexMap<String, TypedValue>) -> Vec<MenuItemSpec> {
    if let Some(TypedValue::List(list)) = props.get("menu_items") {
        return list.iter().map(MenuItemSpec::from_typed_value).collect();
    }
    match props.get("options") {
        Some(TypedValue::List(list)) => list.iter().map(MenuItemSpec::from_typed_value).collect(),
        Some(TypedValue::String(s)) if !s.is_empty() => s
            .split('|')
            .map(|p| MenuItemSpec::from_shorthand(p.trim()))
            .collect(),
        _ => Vec::new(),
    }
}

fn menu_content_height(items: &[MenuItemSpec]) -> f32 {
    let mut total_h = 8.0f32;
    for it in items {
        total_h += it.row_height();
    }
    total_h.max(24.0)
}

fn menu_panel_size(items: &[MenuItemSpec], measurer: &dyn TextMeasurer) -> (f32, f32) {
    let mut max_w = 168.0f32;
    let mut total_h = 8.0f32;
    for it in items {
        total_h += it.row_height();
        if !it.separator {
            let lw = measurer.cursor_x_for_byte(&it.label, it.label.len(), "sans", 12.5, 400);
            let sw = it
                .shortcut
                .as_deref()
                .map(|s| measurer.cursor_x_for_byte(s, s.len(), "monospace", 11.0, 400) + 18.0)
                .unwrap_or(0.0);
            let sub_w = if it.children.is_empty() { 0.0 } else { 16.0 };
            max_w = max_w.max(lw + sw + sub_w + 46.0);
        }
    }
    (max_w.min(340.0), total_h.max(24.0))
}

/// Clamp a menu popup into the viewport; if taller than the viewport, cap height so the menu
/// scrolls internally rather than pushing items offscreen (`F6`, `G-78`).
fn clamp_menu_rect(x: f32, y: f32, w: f32, h: f32, vp_w: f32, vp_h: f32) -> Rect {
    let max_w = (vp_w - 8.0).max(80.0);
    let max_h = (vp_h - 8.0).max(48.0);
    let eff_w = w.min(max_w);
    let eff_h = h.min(max_h);
    let cx = if x + eff_w > vp_w {
        (vp_w - eff_w - 4.0).max(4.0)
    } else {
        x.max(4.0)
    };
    let cy = if y + eff_h > vp_h {
        (vp_h - eff_h - 4.0).max(4.0)
    } else {
        y.max(4.0)
    };
    Rect::new(cx, cy, eff_w, eff_h)
}

fn parse_hovered_path(state: &IndexMap<String, TypedValue>) -> Vec<usize> {
    state
        .get("hovered_path")
        .and_then(TypedValue::as_str)
        .map(|s| {
            s.split(',')
                .filter_map(|p| p.trim().parse::<usize>().ok())
                .collect()
        })
        .unwrap_or_default()
}

fn format_hovered_path(path: &[usize]) -> String {
    path.iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_menu_scrolls(state: &IndexMap<String, TypedValue>) -> Vec<f32> {
    state
        .get("menu_scrolls")
        .and_then(TypedValue::as_str)
        .map(|s| {
            s.split(',')
                .filter_map(|p| p.trim().parse::<f32>().ok())
                .collect()
        })
        .unwrap_or_default()
}

fn format_menu_scrolls(scrolls: &[f32]) -> String {
    scrolls
        .iter()
        .map(|v| format!("{v:.1}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn set_menu_hover_tooltip(state: &mut IndexMap<String, TypedValue>, tip: Option<&str>) {
    match tip {
        Some(t) if !t.is_empty() => {
            state.insert("__hover_tooltip".into(), TypedValue::String(t.to_string()));
        }
        _ => {
            state.shift_remove("__hover_tooltip");
        }
    }
}

fn first_selectable_menu_item(items: &[MenuItemSpec]) -> Option<usize> {
    items.iter().position(MenuItemSpec::is_selectable)
}

fn step_selectable_menu_item(
    items: &[MenuItemSpec],
    cur: Option<usize>,
    forward: bool,
) -> Option<usize> {
    let n = items.len();
    if n == 0 {
        return None;
    }
    let start = match cur {
        Some(i) => {
            if forward {
                (i + 1) % n
            } else {
                (i + n - 1) % n
            }
        }
        None => {
            if forward {
                0
            } else {
                n - 1
            }
        }
    };
    for step in 0..n {
        let idx = if forward {
            (start + step) % n
        } else {
            (start + n - step) % n
        };
        if items[idx].is_selectable() {
            return Some(idx);
        }
    }
    None
}

fn menu_item_y_span(items: &[MenuItemSpec], target_idx: usize) -> (f32, f32) {
    let mut y = 4.0f32;
    for (idx, it) in items.iter().enumerate() {
        let rh = it.row_height();
        if idx == target_idx {
            return (y, y + rh);
        }
        y += rh;
    }
    (4.0, 30.0)
}

fn ensure_menu_item_visible(
    panel_rect: Rect,
    items: &[MenuItemSpec],
    target_idx: usize,
    cur_scroll: f32,
) -> f32 {
    let content_h = menu_content_height(items);
    let max_scroll = (content_h - panel_rect.h).max(0.0);
    if max_scroll <= 0.5 {
        return 0.0;
    }
    let (top, bottom) = menu_item_y_span(items, target_idx);
    let view_h = (panel_rect.h - 4.0).max(16.0);
    let mut sy = cur_scroll.clamp(0.0, max_scroll);
    if top < sy + 4.0 {
        sy = (top - 4.0).clamp(0.0, max_scroll);
    } else if bottom > sy + view_h {
        sy = (bottom - view_h).clamp(0.0, max_scroll);
    }
    sy
}

/// Compute cascaded menu panel rects `(panel_rect, items, hovered_idx, scroll_y)` for a root menu + open submenus.
fn collect_open_menu_panels<'a>(
    root_items: &'a [MenuItemSpec],
    root_origin: (f32, f32),
    hovered_path: &[usize],
    scrolls: &[f32],
    vp_w: f32,
    vp_h: f32,
    measurer: &dyn TextMeasurer,
) -> Vec<(Rect, &'a [MenuItemSpec], Option<usize>, f32)> {
    let mut panels = Vec::new();
    if root_items.is_empty() {
        return panels;
    }
    let (rw, rh) = menu_panel_size(root_items, measurer);
    let mut cur_rect = clamp_menu_rect(root_origin.0, root_origin.1, rw, rh, vp_w, vp_h);
    let mut cur_items = root_items;
    for depth in 0..=hovered_path.len() {
        let content_h = menu_content_height(cur_items);
        let max_scroll = (content_h - cur_rect.h).max(0.0);
        let sy = scrolls
            .get(depth)
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, max_scroll);
        let hov = hovered_path.get(depth).copied();
        panels.push((cur_rect, cur_items, hov, sy));
        let Some(hidx) = hov else { break };
        let Some(item) = cur_items.get(hidx) else {
            break;
        };
        if item.children.is_empty() || item.disabled {
            break;
        }
        let (item_top, _) = menu_item_y_span(cur_items, hidx);
        let item_y = cur_rect.y + item_top - sy;
        let (sw, sh) = menu_panel_size(&item.children, measurer);
        let sub_x = if cur_rect.right() + sw <= vp_w {
            cur_rect.right() - 2.0
        } else {
            (cur_rect.x - sw + 2.0).max(4.0)
        };
        cur_rect = clamp_menu_rect(sub_x, item_y - 4.0, sw, sh, vp_w, vp_h);
        cur_items = &item.children;
    }
    panels
}

fn draw_menu_panel(
    panel_rect: Rect,
    items: &[MenuItemSpec],
    hovered_idx: Option<usize>,
    scroll_y: f32,
    pal: &WidgetPalette,
    out: &mut Vec<DisplayCmd>,
) {
    let content_h = menu_content_height(items);
    let max_scroll = (content_h - panel_rect.h).max(0.0);
    let scrollable = max_scroll > 0.5;
    let sy = scroll_y.clamp(0.0, max_scroll);
    let right_pad = if scrollable { 10.0 } else { 3.0 };

    push_rect(
        out,
        panel_rect,
        6.0,
        Some(PaintFill::Solid(pal.surface)),
        Some(StrokeStyle {
            color: pal.border_strong,
            width: 1.0,
        }),
        Some(DropShadow {
            blur: 14.0,
            color: Color::rgba(0, 0, 0, 165),
            offset_x: 0.0,
            offset_y: 6.0,
        }),
    );

    let mut inner = Vec::new();
    let mut y = panel_rect.y + 4.0 - sy;
    for (idx, it) in items.iter().enumerate() {
        let rh = it.row_height();
        if y + rh < panel_rect.y - 4.0 || y > panel_rect.bottom() + 4.0 {
            y += rh;
            continue;
        }
        if it.separator {
            inner.push(DisplayCmd::DrawLine {
                x1: panel_rect.x + 8.0,
                y1: y + rh * 0.5,
                x2: panel_rect.right() - right_pad - 5.0,
                y2: y + rh * 0.5,
                stroke: StrokeStyle {
                    color: pal.border,
                    width: 1.0,
                },
            });
            y += rh;
            continue;
        }
        let rr = Rect::new(
            panel_rect.x + 3.0,
            y,
            (panel_rect.w - 3.0 - right_pad).max(16.0),
            rh,
        );
        if hovered_idx == Some(idx) && !it.disabled {
            push_rect(
                &mut inner,
                rr,
                4.0,
                Some(PaintFill::Solid(with_alpha(pal.accent, 145))),
                None,
                None,
            );
        }
        let fg = if it.disabled {
            with_alpha(pal.text_muted, 130)
        } else {
            pal.text
        };
        if it.checked == Some(true) {
            push_text(
                &mut inner,
                "✓",
                rr.x + 11.0,
                rr.y + rh * 0.5,
                12.0,
                700,
                if it.disabled { fg } else { pal.accent_hover },
                TextAlign::Center,
                None,
                "sans",
            );
        }
        let sc_w = it
            .shortcut
            .as_deref()
            .map(|s| s.chars().count() as f32 * 6.8 + 14.0)
            .unwrap_or(0.0);
        let sub_w = if it.children.is_empty() { 0.0 } else { 14.0 };
        push_text(
            &mut inner,
            &it.label,
            rr.x + 24.0,
            rr.y + rh * 0.5,
            12.5,
            400,
            fg,
            TextAlign::Left,
            Some((rr.w - 30.0 - sc_w - sub_w).max(16.0)),
            "sans",
        );
        if let Some(ref sc) = it.shortcut {
            push_text(
                &mut inner,
                sc,
                rr.right() - 10.0 - sub_w,
                rr.y + rh * 0.5,
                11.0,
                400,
                if it.disabled { fg } else { pal.text_muted },
                TextAlign::Right,
                None,
                "monospace",
            );
        }
        if !it.children.is_empty() {
            push_text(
                &mut inner,
                "▸",
                rr.right() - 8.0,
                rr.y + rh * 0.5,
                11.0,
                700,
                pal.text_muted,
                TextAlign::Center,
                None,
                "sans",
            );
        }
        y += rh;
    }

    if scrollable {
        out.push(DisplayCmd::Clip {
            shape: Shape::rect(
                panel_rect.x + 1.0,
                panel_rect.y + 2.0,
                (panel_rect.w - 2.0).max(1.0),
                (panel_rect.h - 4.0).max(1.0),
            ),
            rule: FillRule::EvenOdd,
            children: inner,
        });
        let track_h = (panel_rect.h - 8.0).max(0.0);
        if track_h > 2.0 {
            let min_thumb = 20.0_f32.min(track_h);
            let thumb_h = (track_h * (panel_rect.h / content_h.max(1.0))).clamp(min_thumb, track_h);
            let ty = panel_rect.y
                + 4.0
                + (sy / max_scroll.max(1.0)).clamp(0.0, 1.0) * (track_h - thumb_h).max(0.0);
            push_rect(
                out,
                Rect::new(panel_rect.right() - 7.0, ty, 4.5, thumb_h),
                2.25,
                Some(PaintFill::Solid(with_alpha(pal.border_strong, 210))),
                None,
                None,
            );
        }
    } else {
        out.extend(inner);
    }
}

fn hit_menu_panels<'a>(
    panels: &[(Rect, &'a [MenuItemSpec], Option<usize>, f32)],
    x: f32,
    y: f32,
) -> Option<(usize, usize, &'a MenuItemSpec)> {
    // Check deepest submenu first
    for (depth, (rect, items, _, scroll_y)) in panels.iter().enumerate().rev() {
        if !rect.contains(x, y) {
            continue;
        }
        let mut cy = rect.y + 4.0 - *scroll_y;
        for (idx, it) in items.iter().enumerate() {
            let rh = it.row_height();
            if y >= cy && y < cy + rh {
                return Some((depth, idx, it));
            }
            cy += rh;
        }
    }
    None
}

fn scroll_menu_panel_at(
    panels: &[(Rect, &[MenuItemSpec], Option<usize>, f32)],
    state: &mut IndexMap<String, TypedValue>,
    x: f32,
    y: f32,
    dy: f32,
) -> bool {
    let mut scrolls = parse_menu_scrolls(state);
    if scrolls.len() < panels.len() {
        scrolls.resize(panels.len(), 0.0);
    }
    // 1. Prefer the deepest panel containing the wheel pointer coordinates `(x, y)`.
    for (depth, (rect, items, _, _)) in panels.iter().enumerate().rev() {
        if !rect.contains(x, y) {
            continue;
        }
        let content_h = menu_content_height(items);
        let max_scroll = (content_h - rect.h).max(0.0);
        if max_scroll > 0.5 {
            let cur = scrolls[depth];
            let next = (cur - dy).clamp(0.0, max_scroll);
            scrolls[depth] = next;
            state.insert(
                "menu_scrolls".into(),
                TypedValue::String(format_menu_scrolls(&scrolls)),
            );
            return true;
        }
        return false;
    }
    // 2. Fallback when wheel coordinates lie outside all panels (e.g. synthetic scroll):
    // scroll the deepest overflowing panel.
    for (depth, (rect, items, _, _)) in panels.iter().enumerate().rev() {
        let content_h = menu_content_height(items);
        let max_scroll = (content_h - rect.h).max(0.0);
        if max_scroll > 0.5 {
            let cur = scrolls[depth];
            let next = (cur - dy).clamp(0.0, max_scroll);
            scrolls[depth] = next;
            state.insert(
                "menu_scrolls".into(),
                TypedValue::String(format_menu_scrolls(&scrolls)),
            );
            return true;
        }
    }
    false
}

/// Shared keyboard navigation over an open cascaded menu (`I3`, `G-88`, `F6`, `G-78`).
/// Returns `Some(true)` if handled, `Some(false)` if left/right should switch sibling top-level
/// menus in `MenuBar`, or `None` if unhandled.
enum MenuKeyResult {
    Handled,
    SwitchTopMenu(i32),
    CloseMenu,
    Invoke(MenuItemSpec),
    Ignored,
}

fn navigate_open_menu_key(
    root_items: &[MenuItemSpec],
    root_origin: (f32, f32),
    state: &mut IndexMap<String, TypedValue>,
    vp_w: f32,
    vp_h: f32,
    measurer: &dyn TextMeasurer,
    key: &str,
) -> MenuKeyResult {
    let mut hpath = parse_hovered_path(state);
    let mut scrolls = parse_menu_scrolls(state);
    let panels = collect_open_menu_panels(
        root_items,
        root_origin,
        &hpath,
        &scrolls,
        vp_w,
        vp_h,
        measurer,
    );
    if panels.is_empty() {
        return MenuKeyResult::Ignored;
    }

    // Active editing depth: if `hpath` is empty, operate on depth 0; if the last item in `hpath`
    // has an open submenu panel at `depth == hpath.len()`, operate on `hpath.len() - 1` until
    // ArrowRight explicitly enters it.
    let active_depth = hpath.len().saturating_sub(1).min(panels.len() - 1);
    let (panel_rect, panel_items, _, cur_scroll) = panels[active_depth];
    let cur_idx = hpath.get(active_depth).copied();

    match key {
        "ArrowDown" | "ArrowUp" => {
            let forward = key == "ArrowDown";
            if let Some(next_idx) = step_selectable_menu_item(panel_items, cur_idx, forward) {
                hpath.truncate(active_depth);
                hpath.push(next_idx);
                if scrolls.len() <= active_depth {
                    scrolls.resize(active_depth + 1, 0.0);
                }
                scrolls[active_depth] =
                    ensure_menu_item_visible(panel_rect, panel_items, next_idx, cur_scroll);
                state.insert(
                    "hovered_path".into(),
                    TypedValue::String(format_hovered_path(&hpath)),
                );
                state.insert(
                    "menu_scrolls".into(),
                    TypedValue::String(format_menu_scrolls(&scrolls)),
                );
                if let Some(item) = panel_items.get(next_idx) {
                    set_menu_hover_tooltip(state, item.effective_tooltip());
                }
                return MenuKeyResult::Handled;
            }
            MenuKeyResult::Handled
        }
        "Home" | "End" => {
            let target = if key == "Home" {
                first_selectable_menu_item(panel_items)
            } else {
                panel_items.iter().rposition(MenuItemSpec::is_selectable)
            };
            if let Some(next_idx) = target {
                hpath.truncate(active_depth);
                hpath.push(next_idx);
                if scrolls.len() <= active_depth {
                    scrolls.resize(active_depth + 1, 0.0);
                }
                scrolls[active_depth] =
                    ensure_menu_item_visible(panel_rect, panel_items, next_idx, cur_scroll);
                state.insert(
                    "hovered_path".into(),
                    TypedValue::String(format_hovered_path(&hpath)),
                );
                state.insert(
                    "menu_scrolls".into(),
                    TypedValue::String(format_menu_scrolls(&scrolls)),
                );
            }
            MenuKeyResult::Handled
        }
        "ArrowRight" => {
            if let Some(idx) = cur_idx {
                if let Some(item) = panel_items.get(idx) {
                    if !item.children.is_empty() && !item.disabled {
                        if let Some(first_sub) = first_selectable_menu_item(&item.children) {
                            hpath.truncate(active_depth + 1);
                            hpath.push(first_sub);
                            state.insert(
                                "hovered_path".into(),
                                TypedValue::String(format_hovered_path(&hpath)),
                            );
                            return MenuKeyResult::Handled;
                        }
                    }
                }
            }
            MenuKeyResult::SwitchTopMenu(1)
        }
        "ArrowLeft" => {
            if hpath.len() > 1 {
                hpath.pop();
                state.insert(
                    "hovered_path".into(),
                    TypedValue::String(format_hovered_path(&hpath)),
                );
                return MenuKeyResult::Handled;
            }
            MenuKeyResult::SwitchTopMenu(-1)
        }
        "Enter" | "Space" => {
            if let Some(idx) = cur_idx {
                if let Some(item) = panel_items.get(idx) {
                    if !item.is_selectable() {
                        return MenuKeyResult::Handled;
                    }
                    if !item.children.is_empty() {
                        if let Some(first_sub) = first_selectable_menu_item(&item.children) {
                            hpath.truncate(active_depth + 1);
                            hpath.push(first_sub);
                            state.insert(
                                "hovered_path".into(),
                                TypedValue::String(format_hovered_path(&hpath)),
                            );
                        }
                        return MenuKeyResult::Handled;
                    }
                    return MenuKeyResult::Invoke(item.clone());
                }
            }
            MenuKeyResult::Handled
        }
        "Escape" => {
            if hpath.len() > 1 {
                hpath.pop();
                state.insert(
                    "hovered_path".into(),
                    TypedValue::String(format_hovered_path(&hpath)),
                );
                MenuKeyResult::Handled
            } else {
                MenuKeyResult::CloseMenu
            }
        }
        _ => MenuKeyResult::Ignored,
    }
}

struct MenuBarWidget;

impl MenuBarWidget {
    fn top_item_rect(base: Rect, items: &[MenuItemSpec], target_idx: usize) -> Option<Rect> {
        let mut x = base.x + 8.0;
        for (idx, item) in items.iter().enumerate() {
            let item_w = (item.label.chars().count() as f32 * 8.0 + 20.0).max(52.0);
            let ir = Rect::new(x, base.y + 3.0, item_w, (base.h - 6.0).max(16.0));
            if idx == target_idx {
                return Some(ir);
            }
            x += item_w + 2.0;
        }
        None
    }

    fn open_menu_idx(state: &IndexMap<String, TypedValue>) -> Option<usize> {
        if state.get("menu_open") == Some(&TypedValue::Bool(false)) {
            return None;
        }
        state
            .get("open_menu")
            .and_then(TypedValue::as_f64)
            .map(|v| v as usize)
    }

    fn step_top_menu(items: &[MenuItemSpec], cur: usize, delta: i32) -> Option<usize> {
        let n = items.len();
        if n == 0 {
            return None;
        }
        for step in 1..=n {
            let idx = if delta >= 0 {
                (cur + step) % n
            } else {
                (cur + n - (step % n)) % n
            };
            if !items[idx].disabled {
                return Some(idx);
            }
        }
        None
    }

    fn open_top_menu(
        state: &mut IndexMap<String, TypedValue>,
        items: &[MenuItemSpec],
        idx: usize,
        select_first: bool,
    ) {
        state.insert("open_menu".into(), TypedValue::Int(idx as i64));
        state.insert("active_menu".into(), TypedValue::Int(idx as i64));
        state.insert("menu_open".into(), TypedValue::Bool(true));
        state.shift_remove("menu_scrolls");
        state.shift_remove("__hover_tooltip");
        if select_first {
            if let Some(first) = items
                .get(idx)
                .and_then(|top| first_selectable_menu_item(&top.children))
            {
                state.insert("hovered_path".into(), TypedValue::String(first.to_string()));
                return;
            }
        }
        state.shift_remove("hovered_path");
    }

    fn close_dropdown(state: &mut IndexMap<String, TypedValue>) {
        state.shift_remove("open_menu");
        state.insert("menu_open".into(), TypedValue::Bool(false));
        state.shift_remove("hovered_path");
        state.shift_remove("menu_scrolls");
        state.shift_remove("__hover_tooltip");
    }
}

impl WidgetPaintProvider for MenuBarWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((400.0, 28.0))
    }

    fn is_focusable(&self) -> bool {
        true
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

    fn overlay_hit_shape(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Option<Shape> {
        let open_idx = Self::open_menu_idx(state)?;
        let items = parse_menu_items(props);
        let top = items.get(open_idx)?;
        if top.children.is_empty() {
            return None;
        }
        let ir = Self::top_item_rect(rect, &items, open_idx)?;
        let vp_w = state
            .get("__viewport_w")
            .and_then(TypedValue::as_f64)
            .unwrap_or(1280.0) as f32;
        let vp_h = state
            .get("__viewport_h")
            .and_then(TypedValue::as_f64)
            .unwrap_or(720.0) as f32;
        let hpath = parse_hovered_path(state);
        let scrolls = parse_menu_scrolls(state);
        let panels = collect_open_menu_panels(
            &top.children,
            (ir.x, rect.bottom() + 1.0),
            &hpath,
            &scrolls,
            vp_w,
            vp_h,
            &FALLBACK_MEASURER,
        );
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (pr, _, _, _) in panels {
            min_x = min_x.min(pr.x);
            min_y = min_y.min(pr.y);
            max_x = max_x.max(pr.right());
            max_y = max_y.max(pr.bottom());
        }
        if max_x > min_x && max_y > min_y {
            Some(Shape::rect(min_x, min_y, max_x - min_x, max_y - min_y))
        } else {
            None
        }
    }

    fn emit_overlay_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let Some(open_idx) = Self::open_menu_idx(ctx.state) else {
            return;
        };
        let items = parse_menu_items(ctx.props);
        let Some(top) = items.get(open_idx) else {
            return;
        };
        if top.children.is_empty() {
            return;
        }
        let Some(ir) = Self::top_item_rect(ctx.rect, &items, open_idx) else {
            return;
        };
        let pal = WidgetPalette::for_theme(ctx.theme);
        let vp_w = ctx
            .state
            .get("__viewport_w")
            .and_then(TypedValue::as_f64)
            .unwrap_or(1280.0) as f32;
        let vp_h = ctx
            .state
            .get("__viewport_h")
            .and_then(TypedValue::as_f64)
            .unwrap_or(720.0) as f32;
        let hpath = parse_hovered_path(ctx.state);
        let scrolls = parse_menu_scrolls(ctx.state);
        let panels = collect_open_menu_panels(
            &top.children,
            (ir.x, ctx.rect.bottom() + 1.0),
            &hpath,
            &scrolls,
            vp_w,
            vp_h,
            ctx.text_measurer,
        );
        for (pr, pitems, hidx, sy) in panels {
            draw_menu_panel(pr, pitems, hidx, sy, &pal, out);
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
        let items = parse_menu_items(ctx.props);
        let active_idx = Self::open_menu_idx(ctx.state)
            .or_else(|| {
                ctx.state
                    .get("active_menu")
                    .and_then(TypedValue::as_f64)
                    .map(|v| v as usize)
            })
            .or(if ctx.focused { Some(0) } else { None });
        let mut x = ctx.rect.x + 8.0;
        for (idx, item) in items.iter().enumerate() {
            let item_w = (item.label.chars().count() as f32 * 8.0 + 20.0).max(52.0);
            let ir = Rect::new(x, ctx.rect.y + 3.0, item_w, (ctx.rect.h - 6.0).max(16.0));
            if active_idx == Some(idx) {
                let stroke = if ctx.focus_visible {
                    Some(StrokeStyle {
                        color: pal.accent_hover,
                        width: 1.5,
                    })
                } else {
                    None
                };
                push_rect(
                    out,
                    ir,
                    4.0,
                    Some(PaintFill::Solid(with_alpha(pal.accent, 140))),
                    stroke,
                    None,
                );
            }
            push_text(
                out,
                &item.label,
                ir.x + ir.w * 0.5,
                ir.y + ir.h * 0.5,
                12.5,
                500,
                if item.disabled {
                    pal.text_muted
                } else {
                    pal.text
                },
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
        y: f32,
    ) -> bool {
        let items = parse_menu_items(ctx.props);
        let open_idx = Self::open_menu_idx(ctx.state);

        if kind == "pointermove" {
            if y >= ctx.rect.y && y <= ctx.rect.bottom() {
                let mut cur_x = ctx.rect.x + 8.0;
                for (idx, item) in items.iter().enumerate() {
                    let item_w = (item.label.chars().count() as f32 * 8.0 + 20.0).max(52.0);
                    if x >= cur_x && x <= cur_x + item_w {
                        set_menu_hover_tooltip(ctx.state, item.effective_tooltip());
                        if let Some(oidx) = open_idx {
                            if idx != oidx && !item.disabled {
                                Self::open_top_menu(ctx.state, &items, idx, false);
                                ctx.dirty_paint = true;
                                return true;
                            }
                        }
                        return false;
                    }
                    cur_x += item_w + 2.0;
                }
            }
            if let Some(oidx) = open_idx {
                if let (Some(top), Some(ir)) =
                    (items.get(oidx), Self::top_item_rect(ctx.rect, &items, oidx))
                {
                    let hpath = parse_hovered_path(ctx.state);
                    let scrolls = parse_menu_scrolls(ctx.state);
                    let panels = collect_open_menu_panels(
                        &top.children,
                        (ir.x, ctx.rect.bottom() + 1.0),
                        &hpath,
                        &scrolls,
                        ctx.viewport.w,
                        ctx.viewport.h,
                        ctx.text_measurer,
                    );
                    if let Some((depth, idx, item)) = hit_menu_panels(&panels, x, y) {
                        set_menu_hover_tooltip(ctx.state, item.effective_tooltip());
                        let mut next_path = hpath.into_iter().take(depth).collect::<Vec<_>>();
                        next_path.push(idx);
                        ctx.state.insert(
                            "hovered_path".into(),
                            TypedValue::String(format_hovered_path(&next_path)),
                        );
                        ctx.dirty_paint = true;
                        return true;
                    }
                }
            }
            set_menu_hover_tooltip(ctx.state, None);
            return false;
        }

        if button == PointerButton::Left && kind == "pointerup" && ctx.press_matched {
            // Check open dropdown / nested submenu item click first
            if let Some(oidx) = open_idx {
                if let (Some(top), Some(ir)) =
                    (items.get(oidx), Self::top_item_rect(ctx.rect, &items, oidx))
                {
                    let hpath = parse_hovered_path(ctx.state);
                    let scrolls = parse_menu_scrolls(ctx.state);
                    let panels = collect_open_menu_panels(
                        &top.children,
                        (ir.x, ctx.rect.bottom() + 1.0),
                        &hpath,
                        &scrolls,
                        ctx.viewport.w,
                        ctx.viewport.h,
                        ctx.text_measurer,
                    );
                    if let Some((depth, idx, item)) = hit_menu_panels(&panels, x, y) {
                        if item.separator || item.disabled {
                            return true;
                        }
                        if !item.children.is_empty() {
                            let mut next_path = hpath.into_iter().take(depth).collect::<Vec<_>>();
                            next_path.push(idx);
                            ctx.state.insert(
                                "hovered_path".into(),
                                TypedValue::String(format_hovered_path(&next_path)),
                            );
                            ctx.dirty_paint = true;
                            return true;
                        }
                        Self::close_dropdown(ctx.state);
                        ctx.propose_bind_write(TypedValue::String(item.label.clone()));
                        let act_str = item
                            .action
                            .clone()
                            .unwrap_or_else(|| format!("menu:{}", item.label.to_ascii_lowercase()));
                        if let Ok(act) = ActionRef::parse(&act_str) {
                            ctx.emitted_actions.push(act);
                        }
                        ctx.emit_node_action();
                        ctx.dirty_paint = true;
                        return true;
                    }
                }
            }
            // Top-level bar click
            let mut cur_x = ctx.rect.x + 8.0;
            for (idx, item) in items.iter().enumerate() {
                let item_w = (item.label.chars().count() as f32 * 8.0 + 20.0).max(52.0);
                if x >= cur_x && x <= cur_x + item_w && !item.disabled {
                    if !item.children.is_empty() {
                        if open_idx == Some(idx) {
                            Self::close_dropdown(ctx.state);
                        } else {
                            Self::open_top_menu(ctx.state, &items, idx, false);
                        }
                    } else {
                        ctx.state
                            .insert("active_menu".into(), TypedValue::Int(idx as i64));
                        ctx.propose_bind_write(TypedValue::String(item.label.clone()));
                        let act_str = item
                            .action
                            .clone()
                            .unwrap_or_else(|| format!("menu:{}", item.label.to_ascii_lowercase()));
                        if let Ok(act) = ActionRef::parse(&act_str) {
                            ctx.emitted_actions.push(act);
                        }
                        ctx.emit_node_action();
                    }
                    ctx.dirty_paint = true;
                    return true;
                }
                cur_x += item_w + 2.0;
            }
        }
        kind == "pointerdown"
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, _dx: f32, dy: f32) -> bool {
        self.on_wheel_at(ctx, -1.0, -1.0, _dx, dy)
    }

    fn on_wheel_at(&self, ctx: &mut WidgetEventCtx<'_>, x: f32, y: f32, _dx: f32, dy: f32) -> bool {
        let Some(oidx) = Self::open_menu_idx(ctx.state) else {
            return false;
        };
        let items = parse_menu_items(ctx.props);
        let (Some(top), Some(ir)) = (items.get(oidx), Self::top_item_rect(ctx.rect, &items, oidx))
        else {
            return false;
        };
        let hpath = parse_hovered_path(ctx.state);
        let scrolls = parse_menu_scrolls(ctx.state);
        let panels = collect_open_menu_panels(
            &top.children,
            (ir.x, ctx.rect.bottom() + 1.0),
            &hpath,
            &scrolls,
            ctx.viewport.w,
            ctx.viewport.h,
            ctx.text_measurer,
        );
        if scroll_menu_panel_at(&panels, ctx.state, x, y, dy) {
            ctx.dirty_paint = true;
            return true;
        }
        false
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        let items = parse_menu_items(ctx.props);
        if items.is_empty() {
            return false;
        }
        if let Some(oidx) = Self::open_menu_idx(ctx.state) {
            if let (Some(top), Some(ir)) =
                (items.get(oidx), Self::top_item_rect(ctx.rect, &items, oidx))
            {
                match navigate_open_menu_key(
                    &top.children,
                    (ir.x, ctx.rect.bottom() + 1.0),
                    ctx.state,
                    ctx.viewport.w,
                    ctx.viewport.h,
                    ctx.text_measurer,
                    &key.key,
                ) {
                    MenuKeyResult::Handled => {
                        ctx.dirty_paint = true;
                        return true;
                    }
                    MenuKeyResult::SwitchTopMenu(delta) => {
                        if let Some(next_idx) = Self::step_top_menu(&items, oidx, delta) {
                            Self::open_top_menu(ctx.state, &items, next_idx, true);
                            ctx.dirty_paint = true;
                        }
                        return true;
                    }
                    MenuKeyResult::CloseMenu => {
                        Self::close_dropdown(ctx.state);
                        ctx.dirty_paint = true;
                        return true;
                    }
                    MenuKeyResult::Invoke(chosen) => {
                        Self::close_dropdown(ctx.state);
                        ctx.propose_bind_write(TypedValue::String(chosen.label.clone()));
                        let act_str = chosen.action.clone().unwrap_or_else(|| {
                            format!("menu:{}", chosen.label.to_ascii_lowercase())
                        });
                        if let Ok(act) = ActionRef::parse(&act_str) {
                            ctx.emitted_actions.push(act);
                        }
                        ctx.emit_node_action();
                        ctx.dirty_paint = true;
                        return true;
                    }
                    MenuKeyResult::Ignored => return false,
                }
            }
        }

        // Closed MenuBar keyboard navigation (`I3`, `G-88`)
        let cur = ctx
            .state
            .get("active_menu")
            .and_then(TypedValue::as_f64)
            .map(|v| (v as usize).min(items.len().saturating_sub(1)))
            .unwrap_or(0);
        match key.key.as_str() {
            "ArrowRight" => {
                if let Some(next) = Self::step_top_menu(&items, cur, 1) {
                    ctx.state
                        .insert("active_menu".into(), TypedValue::Int(next as i64));
                    ctx.dirty_paint = true;
                }
                true
            }
            "ArrowLeft" => {
                if let Some(prev) = Self::step_top_menu(&items, cur, -1) {
                    ctx.state
                        .insert("active_menu".into(), TypedValue::Int(prev as i64));
                    ctx.dirty_paint = true;
                }
                true
            }
            "ArrowDown" | "Enter" | "Space" => {
                if let Some(top) = items.get(cur) {
                    if top.disabled {
                        return true;
                    }
                    if !top.children.is_empty() {
                        Self::open_top_menu(ctx.state, &items, cur, true);
                    } else {
                        ctx.propose_bind_write(TypedValue::String(top.label.clone()));
                        let act_str = top
                            .action
                            .clone()
                            .unwrap_or_else(|| format!("menu:{}", top.label.to_ascii_lowercase()));
                        if let Ok(act) = ActionRef::parse(&act_str) {
                            ctx.emitted_actions.push(act);
                        }
                        ctx.emit_node_action();
                    }
                    ctx.dirty_paint = true;
                    return true;
                }
                false
            }
            _ => false,
        }
    }
}

struct ContextMenuWidget;

impl ContextMenuWidget {
    fn is_popup_mode(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> bool {
        props.contains_key("open")
            || props.contains_key("popup_x")
            || state.contains_key("open")
            || state.contains_key("popup_x")
    }

    fn is_open(props: &IndexMap<String, TypedValue>, state: &IndexMap<String, TypedValue>) -> bool {
        if let Some(TypedValue::Bool(b)) = state.get("open") {
            return *b;
        }
        if let Some(b) = prop_bool(props, "open") {
            return b;
        }
        !Self::is_popup_mode(props, state)
    }

    fn popup_origin(
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> (f32, f32) {
        let px = state
            .get("popup_x")
            .and_then(TypedValue::as_f64)
            .or_else(|| props.get("popup_x").and_then(TypedValue::as_f64))
            .map(|v| v as f32)
            .unwrap_or(rect.x);
        let py = state
            .get("popup_y")
            .and_then(TypedValue::as_f64)
            .or_else(|| props.get("popup_y").and_then(TypedValue::as_f64))
            .map(|v| v as f32)
            .unwrap_or(rect.y);
        (px, py)
    }

    fn close_popup(props: &IndexMap<String, TypedValue>, state: &mut IndexMap<String, TypedValue>) {
        if Self::is_popup_mode(props, state) {
            state.insert("open".into(), TypedValue::Bool(false));
        }
        state.shift_remove("hovered_path");
        state.shift_remove("menu_scrolls");
        state.shift_remove("__hover_tooltip");
    }
}

impl WidgetPaintProvider for ContextMenuWidget {
    fn preferred_size(
        &self,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        if Self::is_popup_mode(props, state) {
            return Some((0.0, 0.0));
        }
        let items = parse_menu_items(props);
        Some(menu_panel_size(&items, &FALLBACK_MEASURER))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("menu")
    }

    fn on_props_sync(
        &self,
        props: &IndexMap<String, TypedValue>,
        state: &mut IndexMap<String, TypedValue>,
    ) {
        if let Some(po) = prop_bool(props, "open") {
            let last = state.get("__last_open_prop").and_then(TypedValue::as_bool);
            if last != Some(po) {
                let preserve_preframe_override = last.is_none() && state.contains_key("open");
                state.insert("__last_open_prop".into(), TypedValue::Bool(po));
                if !preserve_preframe_override {
                    state.insert("open".into(), TypedValue::Bool(po));
                }
            }
        }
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
        if !Self::is_open(props, state) {
            return None;
        }
        let items = parse_menu_items(props);
        if items.is_empty() {
            return None;
        }
        let vp_w = state
            .get("__viewport_w")
            .and_then(TypedValue::as_f64)
            .unwrap_or(1280.0) as f32;
        let vp_h = state
            .get("__viewport_h")
            .and_then(TypedValue::as_f64)
            .unwrap_or(720.0) as f32;
        let hpath = parse_hovered_path(state);
        let scrolls = parse_menu_scrolls(state);
        let origin = Self::popup_origin(rect, props, state);
        let panels = collect_open_menu_panels(
            &items,
            origin,
            &hpath,
            &scrolls,
            vp_w,
            vp_h,
            &FALLBACK_MEASURER,
        );
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (pr, _, _, _) in panels {
            min_x = min_x.min(pr.x);
            min_y = min_y.min(pr.y);
            max_x = max_x.max(pr.right());
            max_y = max_y.max(pr.bottom());
        }
        if max_x > min_x && max_y > min_y {
            Some(Shape::rect(min_x, min_y, max_x - min_x, max_y - min_y))
        } else {
            None
        }
    }

    fn emit_overlay_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        if !Self::is_open(ctx.props, ctx.state) {
            return;
        }
        let items = parse_menu_items(ctx.props);
        if items.is_empty() {
            return;
        }
        let pal = WidgetPalette::for_theme(ctx.theme);
        let vp_w = ctx
            .state
            .get("__viewport_w")
            .and_then(TypedValue::as_f64)
            .unwrap_or(1280.0) as f32;
        let vp_h = ctx
            .state
            .get("__viewport_h")
            .and_then(TypedValue::as_f64)
            .unwrap_or(720.0) as f32;
        let hpath = parse_hovered_path(ctx.state);
        let scrolls = parse_menu_scrolls(ctx.state);
        let origin = Self::popup_origin(ctx.rect, ctx.props, ctx.state);
        let panels = collect_open_menu_panels(
            &items,
            origin,
            &hpath,
            &scrolls,
            vp_w,
            vp_h,
            ctx.text_measurer,
        );
        for (pr, pitems, hidx, sy) in panels {
            draw_menu_panel(pr, pitems, hidx, sy, &pal, out);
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

    fn emit_display_cmds_ctx(&self, _ctx: &WidgetPaintCtx<'_>, _out: &mut Vec<DisplayCmd>) {
        // Painted cleanly in top overlay pass (`emit_overlay_cmds_ctx`) so menus float above siblings!
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        if !Self::is_open(ctx.props, ctx.state) {
            return false;
        }
        let items = parse_menu_items(ctx.props);
        let hpath = parse_hovered_path(ctx.state);
        let scrolls = parse_menu_scrolls(ctx.state);
        let origin = Self::popup_origin(ctx.rect, ctx.props, ctx.state);
        let panels = collect_open_menu_panels(
            &items,
            origin,
            &hpath,
            &scrolls,
            ctx.viewport.w,
            ctx.viewport.h,
            ctx.text_measurer,
        );
        if kind == "pointermove" {
            if let Some((depth, idx, item)) = hit_menu_panels(&panels, x, y) {
                set_menu_hover_tooltip(ctx.state, item.effective_tooltip());
                let mut next_path = hpath.into_iter().take(depth).collect::<Vec<_>>();
                next_path.push(idx);
                ctx.state.insert(
                    "hovered_path".into(),
                    TypedValue::String(format_hovered_path(&next_path)),
                );
                ctx.dirty_paint = true;
                return true;
            }
            set_menu_hover_tooltip(ctx.state, None);
            return false;
        }
        if button == PointerButton::Left && kind == "pointerup" && ctx.press_matched {
            if let Some((depth, idx, chosen)) = hit_menu_panels(&panels, x, y) {
                if chosen.separator || chosen.disabled {
                    return true;
                }
                if !chosen.children.is_empty() {
                    let mut next_path = hpath.into_iter().take(depth).collect::<Vec<_>>();
                    next_path.push(idx);
                    ctx.state.insert(
                        "hovered_path".into(),
                        TypedValue::String(format_hovered_path(&next_path)),
                    );
                    ctx.dirty_paint = true;
                    return true;
                }
                Self::close_popup(ctx.props, ctx.state);
                ctx.propose_bind_write(TypedValue::String(chosen.label.clone()));
                let act_str = chosen
                    .action
                    .clone()
                    .unwrap_or_else(|| format!("context:{}", chosen.label.to_ascii_lowercase()));
                if let Ok(act) = ActionRef::parse(&act_str) {
                    ctx.emitted_actions.push(act);
                }
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                return true;
            }
        }
        kind == "pointerdown"
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, dx: f32, dy: f32) -> bool {
        self.on_wheel_at(ctx, -1.0, -1.0, dx, dy)
    }

    fn on_wheel_at(&self, ctx: &mut WidgetEventCtx<'_>, x: f32, y: f32, _dx: f32, dy: f32) -> bool {
        if !Self::is_open(ctx.props, ctx.state) {
            return false;
        }
        let items = parse_menu_items(ctx.props);
        let hpath = parse_hovered_path(ctx.state);
        let scrolls = parse_menu_scrolls(ctx.state);
        let origin = Self::popup_origin(ctx.rect, ctx.props, ctx.state);
        let panels = collect_open_menu_panels(
            &items,
            origin,
            &hpath,
            &scrolls,
            ctx.viewport.w,
            ctx.viewport.h,
            ctx.text_measurer,
        );
        if scroll_menu_panel_at(&panels, ctx.state, x, y, dy) {
            ctx.dirty_paint = true;
            return true;
        }
        false
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        if !Self::is_open(ctx.props, ctx.state) {
            return false;
        }
        let items = parse_menu_items(ctx.props);
        if items.is_empty() {
            return false;
        }
        let origin = Self::popup_origin(ctx.rect, ctx.props, ctx.state);
        match navigate_open_menu_key(
            &items,
            origin,
            ctx.state,
            ctx.viewport.w,
            ctx.viewport.h,
            ctx.text_measurer,
            &key.key,
        ) {
            MenuKeyResult::Handled => {
                ctx.dirty_paint = true;
                true
            }
            MenuKeyResult::CloseMenu => {
                Self::close_popup(ctx.props, ctx.state);
                ctx.dirty_paint = true;
                true
            }
            MenuKeyResult::Invoke(chosen) => {
                Self::close_popup(ctx.props, ctx.state);
                ctx.propose_bind_write(TypedValue::String(chosen.label.clone()));
                let act_str = chosen
                    .action
                    .clone()
                    .unwrap_or_else(|| format!("context:{}", chosen.label.to_ascii_lowercase()));
                if let Ok(act) = ActionRef::parse(&act_str) {
                    ctx.emitted_actions.push(act);
                }
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                true
            }
            MenuKeyResult::SwitchTopMenu(_) | MenuKeyResult::Ignored => false,
        }
    }

    fn can_open_overlay<'a>(
        &self,
        prop_get: &(dyn Fn(&str) -> Option<&'a TypedValue> + 'a),
    ) -> bool {
        if let Some(TypedValue::List(list)) = prop_get("menu_items") {
            return !list.is_empty();
        }
        match prop_get("options") {
            Some(TypedValue::List(list)) => !list.is_empty(),
            Some(TypedValue::String(s)) => !s.is_empty(),
            _ => false,
        }
    }
}

// ============================================================================
// 13b. Interactive DockWidget (Backed by DockController — C6/G-46)
// ============================================================================

struct DockWidget;

impl DockWidget {
    const STRIP_H: f32 = 28.0;
    const OVERFLOW_BTN_W: f32 = 22.0;

    fn load_controller(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> crate::DockController {
        let prop_js = prop_str(props, "value").or_else(|| prop_str(props, "dock_layout"));
        let last_prop = state.get("__last_dock_prop").and_then(TypedValue::as_str);
        let local_js = state.get("dock_json").and_then(TypedValue::as_str);
        if let Some(pjs) = prop_js {
            if last_prop != Some(pjs) && local_js != Some(pjs) {
                if let Ok(ctrl) = crate::DockController::from_json(pjs) {
                    return ctrl;
                }
            }
        }
        if let Some(js) = local_js {
            if let Ok(ctrl) = crate::DockController::from_json(js) {
                return ctrl;
            }
        }
        if let Some(pjs) = prop_js {
            if let Ok(ctrl) = crate::DockController::from_json(pjs) {
                return ctrl;
            }
        }
        crate::DockController::studio_default()
    }

    fn save_controller(
        ctrl: &crate::DockController,
        ctx: &mut WidgetEventCtx<'_>,
        emit_change: bool,
    ) {
        if let Ok(js) = ctrl.to_json() {
            // Track the last observed external property separately from local edits so one-way
            // `dock_layout=@d.layout` does not discard local interactions on the next frame, while
            // two-way `<->` still tracks the committed value.
            let observed_prop = prop_str(ctx.props, "value")
                .or_else(|| prop_str(ctx.props, "dock_layout"))
                .map(str::to_string);
            let two_way_value = ctx.bind_path.is_some() && prop_str(ctx.props, "value").is_some();
            ctx.state
                .insert("dock_json".into(), TypedValue::String(js.clone()));
            if two_way_value {
                ctx.state
                    .insert("__last_dock_prop".into(), TypedValue::String(js.clone()));
            } else if let Some(obs) = observed_prop {
                ctx.state
                    .insert("__last_dock_prop".into(), TypedValue::String(obs));
            }
            ctx.propose_bind_write(TypedValue::String(js));
            if emit_change {
                ctx.emitted_actions.push(ActionRef {
                    name: "dock_change".into(),
                    args: Vec::new(),
                });
                ctx.emit_node_action();
            }
            ctx.dirty_layout = true;
            ctx.dirty_paint = true;
        }
    }

    fn parse_meta_record(rec: &IndexMap<String, TypedValue>) -> crate::DockPaneMeta {
        let icon_uv = rec.get("icon_uv").map(|v| {
            let r = parse_uv_value(Some(v));
            [r.x, r.y, r.w, r.h]
        });
        crate::DockPaneMeta {
            title: rec_str(rec, "title")
                .or_else(|| rec_str(rec, "label"))
                .map(str::to_string),
            icon: rec_str(rec, "icon").map(str::to_string),
            icon_texture: rec
                .get("icon_texture")
                .and_then(TypedValue::as_f64)
                .map(|v| v as u32)
                .filter(|&id| id > 0),
            icon_uv,
            closable: rec_bool(rec, "closable"),
        }
    }

    fn resolved_pane_meta(
        ctrl: &crate::DockController,
        props: &IndexMap<String, TypedValue>,
        pane_id: &str,
    ) -> crate::DockPaneMeta {
        let mut meta = ctrl.pane_meta(pane_id).cloned().unwrap_or_default();
        if let Some(pm) = props.get("pane_meta") {
            let prop_meta = match pm {
                TypedValue::Record(map) => map.get(pane_id).and_then(|v| match v {
                    TypedValue::Record(rec) => Some(Self::parse_meta_record(rec)),
                    TypedValue::String(t) => Some(crate::DockPaneMeta {
                        title: Some(t.clone()),
                        ..Default::default()
                    }),
                    _ => None,
                }),
                TypedValue::List(list) => list.iter().find_map(|item| match item {
                    TypedValue::Record(rec) if rec_str(rec, "id") == Some(pane_id) => {
                        Some(Self::parse_meta_record(rec))
                    }
                    _ => None,
                }),
                _ => None,
            };
            if let Some(pm) = prop_meta {
                if pm.title.is_some() {
                    meta.title = pm.title;
                }
                if pm.icon.is_some() {
                    meta.icon = pm.icon;
                }
                if pm.icon_texture.is_some() {
                    meta.icon_texture = pm.icon_texture;
                }
                if pm.icon_uv.is_some() {
                    meta.icon_uv = pm.icon_uv;
                }
                if pm.closable.is_some() {
                    meta.closable = pm.closable;
                }
            }
        }
        meta
    }

    fn tab_width(title: &str, has_icon: bool, closable: bool, measurer: &dyn TextMeasurer) -> f32 {
        let (tw, _) = measurer.measure_text_weighted(title, "sans", 11.5, 600, None);
        let base = tw + 20.0;
        let icon_w = if has_icon { 18.0 } else { 0.0 };
        let close_w = if closable { 16.0 } else { 0.0 };
        (base + icon_w + close_w).clamp(58.0, 180.0)
    }

    /// Compute the visible tab slots `(pane_idx, tab_rect, title, meta, is_closable)` for a strip,
    /// plus `Option<Rect>` for the clickable `…` overflow button when not all tabs fit (`D2`, `G-83`).
    #[allow(clippy::type_complexity)]
    fn layout_strip_tabs(
        g: &crate::DockTabGroupLayout,
        ctrl: &crate::DockController,
        props: &IndexMap<String, TypedValue>,
        default_closable: bool,
        measurer: &dyn TextMeasurer,
    ) -> (
        Vec<(usize, Rect, String, crate::DockPaneMeta, bool)>,
        Option<Rect>,
    ) {
        let infos: Vec<(String, crate::DockPaneMeta, bool, f32)> = g
            .panes
            .iter()
            .map(|pid| {
                let meta = Self::resolved_pane_meta(ctrl, props, pid);
                let title = meta
                    .title
                    .as_deref()
                    .filter(|t| !t.is_empty())
                    .unwrap_or(pid.as_str())
                    .to_string();
                let has_icon = meta.icon_texture.is_some()
                    || meta.icon.as_deref().is_some_and(|s| !s.is_empty());
                let is_closable = meta.closable.unwrap_or(default_closable);
                let w = Self::tab_width(&title, has_icon, is_closable, measurer);
                (title, meta, is_closable, w)
            })
            .collect();

        let total_w: f32 = infos.iter().map(|i| i.3 + 2.0).sum();
        let avail_no_ov = (g.strip_rect.w - 6.0).max(1.0);
        let overflowed = total_w > avail_no_ov && infos.len() > 1;
        let avail = if overflowed {
            (g.strip_rect.w - 6.0 - Self::OVERFLOW_BTN_W - 4.0).max(1.0)
        } else {
            avail_no_ov
        };

        // Pick a contiguous starting window that keeps the selected tab visible when overflowed!
        let mut start_idx = 0usize;
        if overflowed && g.selected < infos.len() {
            let mut sum = 0.0f32;
            let mut fit_from_zero = false;
            for (i, info) in infos.iter().enumerate() {
                if i > 0 && sum + info.3 > avail {
                    break;
                }
                sum += info.3 + 2.0;
                if i == g.selected {
                    fit_from_zero = true;
                    break;
                }
            }
            if !fit_from_zero {
                // Walk backwards from `g.selected` to pack as many tabs before it as fit.
                let mut back_sum = infos[g.selected].3 + 2.0;
                start_idx = g.selected;
                while start_idx > 0 {
                    let prev_w = infos[start_idx - 1].3 + 2.0;
                    if back_sum + prev_w > avail {
                        break;
                    }
                    back_sum += prev_w;
                    start_idx -= 1;
                }
            }
        }

        let mut slots = Vec::new();
        let mut tx = g.strip_rect.x + 3.0;
        let max_right = g.strip_rect.x + 3.0 + avail;
        for (idx, (title, meta, is_closable, tw)) in infos.into_iter().enumerate().skip(start_idx) {
            if !slots.is_empty() && tx + tw > max_right {
                break;
            }
            let draw_w = tw.min((max_right - tx).max(24.0));
            let tr = Rect::new(
                tx,
                g.strip_rect.y + 3.0,
                draw_w,
                (g.strip_rect.h - 3.0).max(16.0),
            );
            slots.push((idx, tr, title, meta, is_closable));
            tx += draw_w + 2.0;
        }

        let ov_btn = if overflowed {
            Some(Rect::new(
                (g.strip_rect.right() - Self::OVERFLOW_BTN_W - 3.0).max(g.strip_rect.x + 2.0),
                g.strip_rect.y + 4.0,
                Self::OVERFLOW_BTN_W,
                (g.strip_rect.h - 8.0).max(14.0),
            ))
        } else {
            None
        };
        (slots, ov_btn)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_group(
        g: &crate::DockTabGroupLayout,
        ctrl: &crate::DockController,
        props: &IndexMap<String, TypedValue>,
        default_closable: bool,
        pal: &WidgetPalette,
        measurer: &dyn TextMeasurer,
        is_floating: bool,
        out: &mut Vec<DisplayCmd>,
    ) {
        let is_transparent = !is_floating && ctrl.transparent_panes.contains(&g.active_pane);
        if is_transparent {
            out.push(DisplayCmd::ViewportHole {
                id: format!("dock_hole:{}", g.active_pane),
                rect: g.content_rect,
            });
            push_rect(
                out,
                g.group_bounds,
                0.0,
                None,
                Some(StrokeStyle {
                    color: pal.border,
                    width: 1.0,
                }),
                None,
            );
        } else {
            push_rect(
                out,
                g.group_bounds,
                if is_floating { 6.0 } else { 0.0 },
                Some(PaintFill::Solid(pal.surface)),
                Some(StrokeStyle {
                    color: if is_floating {
                        pal.border_strong
                    } else {
                        pal.border
                    },
                    width: 1.0,
                }),
                None,
            );
        }
        // Tab strip bar
        push_rect(
            out,
            g.strip_rect,
            0.0,
            Some(PaintFill::Solid(if is_floating {
                pal.surface_alt
            } else {
                pal.bg
            })),
            None,
            None,
        );
        out.push(DisplayCmd::DrawLine {
            x1: g.strip_rect.x,
            y1: g.strip_rect.bottom(),
            x2: g.strip_rect.right(),
            y2: g.strip_rect.bottom(),
            stroke: StrokeStyle {
                color: pal.border,
                width: 1.0,
            },
        });

        let (slots, ov_btn) = Self::layout_strip_tabs(g, ctrl, props, default_closable, measurer);
        for (ti, tr, title, meta, is_closable) in slots {
            let is_act = ti == g.selected;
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
            let mut text_x = tr.x + 8.0;
            let icon_glyph = meta.icon.as_deref().filter(|s| !s.is_empty());
            if meta.icon_texture.is_some() || icon_glyph.is_some() {
                let isz = 13.0_f32.min((tr.h - 6.0).max(10.0));
                let uv = meta
                    .icon_uv
                    .map(|u| Rect::new(u[0], u[1], u[2].max(0.001), u[3].max(0.001)))
                    .unwrap_or_else(|| Rect::new(0.0, 0.0, 1.0, 1.0));
                let tint = if meta.icon_texture.is_some() {
                    Color::WHITE
                } else if is_act {
                    pal.text
                } else {
                    pal.text_muted
                };
                emit_icon_cmd(
                    out,
                    Rect::new(text_x, tr.y + (tr.h - isz) * 0.5, isz, isz),
                    meta.icon_texture,
                    uv,
                    tint,
                    icon_glyph,
                    11.5,
                );
                text_x += isz + 4.0;
            }
            let close_pad = if is_closable { 18.0 } else { 6.0 };
            let text_w = (tr.right() - text_x - close_pad).max(10.0);
            push_text(
                out,
                &title,
                text_x,
                tr.y + tr.h * 0.5,
                11.5,
                if is_act { 600 } else { 400 },
                if is_act { pal.text } else { pal.text_muted },
                TextAlign::Left,
                Some(text_w),
                "sans",
            );
            if is_closable {
                push_text(
                    out,
                    "×",
                    tr.right() - 10.0,
                    tr.y + tr.h * 0.5,
                    11.5,
                    700,
                    pal.text_muted,
                    TextAlign::Center,
                    None,
                    "sans",
                );
            }
        }
        if let Some(ov_r) = ov_btn {
            push_rect(
                out,
                ov_r,
                3.0,
                Some(PaintFill::Solid(pal.surface_alt)),
                Some(StrokeStyle {
                    color: pal.border,
                    width: 1.0,
                }),
                None,
            );
            push_text(
                out,
                "…",
                ov_r.x + ov_r.w * 0.5,
                ov_r.y + ov_r.h * 0.5,
                12.0,
                700,
                pal.text,
                TextAlign::Center,
                None,
                "sans",
            );
        }
    }

    #[allow(clippy::type_complexity)]
    fn overflow_popup_info(
        ctrl: &crate::DockController,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        vp_w: f32,
        vp_h: f32,
        measurer: &dyn TextMeasurer,
    ) -> Option<(Rect, Vec<(String, String, bool)>, f32)> {
        let key = state
            .get("dock_overflow_group")
            .and_then(TypedValue::as_str)?;
        let (main_groups, _) = ctrl.compute_layout_parts(rect, Self::STRIP_H);
        let float_wins = ctrl.compute_floating_window_parts(Self::STRIP_H);
        let target_group = if let Some(rest) = key.strip_prefix("main:") {
            let idx: usize = rest.parse().ok()?;
            main_groups.get(idx)?.clone()
        } else {
            let rest = key.strip_prefix("win:")?;
            let (sid_s, gi_s) = rest.split_once(':')?;
            let sid: u64 = sid_s.parse().ok()?;
            let gi: usize = gi_s.parse().ok()?;
            float_wins
                .iter()
                .find(|w| w.surface_id == sid)?
                .groups
                .get(gi)?
                .clone()
        };

        let items: Vec<(String, String, bool)> = target_group
            .panes
            .iter()
            .enumerate()
            .map(|(i, pid)| {
                let meta = Self::resolved_pane_meta(ctrl, props, pid);
                let title = meta
                    .title
                    .as_deref()
                    .filter(|t| !t.is_empty())
                    .unwrap_or(pid.as_str())
                    .to_string();
                (pid.clone(), title, i == target_group.selected)
            })
            .collect();
        if items.is_empty() {
            return None;
        }
        let mut w = 160.0f32;
        for (_, title, _) in &items {
            let (tw, _) = measurer.measure_text_weighted(title, "sans", 12.0, 500, None);
            w = w.max(tw + 44.0);
        }
        w = w.min(300.0);
        let content_h = items.len() as f32 * 26.0 + 8.0;
        let anchor_x = target_group.strip_rect.right() - w;
        let anchor_y = target_group.strip_rect.bottom() + 2.0;
        let popup_rect = clamp_menu_rect(anchor_x, anchor_y, w, content_h, vp_w, vp_h);
        let max_scroll = (content_h - popup_rect.h).max(0.0);
        let scroll_y = (state
            .get("dock_overflow_scroll")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32)
            .clamp(0.0, max_scroll);
        Some((popup_rect, items, scroll_y))
    }

    fn parse_split_path(s: &str) -> Vec<u8> {
        if s.is_empty() {
            return Vec::new();
        }
        s.split(',')
            .filter_map(|p| p.trim().parse::<u8>().ok())
            .collect()
    }

    fn clear_drag_preview(state: &mut IndexMap<String, TypedValue>) -> bool {
        state.shift_remove("dock_target").is_some()
            | state.shift_remove("dock_zone").is_some()
            | state.shift_remove("dock_float_preview").is_some()
            | state.shift_remove("dock_hl_x").is_some()
            | state.shift_remove("dock_hl_y").is_some()
            | state.shift_remove("dock_hl_w").is_some()
            | state.shift_remove("dock_hl_h").is_some()
    }

    fn clear_drag_state(state: &mut IndexMap<String, TypedValue>) {
        state.shift_remove("drag_split_path");
        state.shift_remove("drag_float_move");
        state.shift_remove("drag_float_resize");
        state.shift_remove("drag_pane");
        state.shift_remove("drag_pane_x0");
        state.shift_remove("drag_pane_y0");
        state.shift_remove("drag_origin_strip_bottom");
        Self::clear_drag_preview(state);
    }

    fn paint_floating_window_chrome(
        win: &crate::DockFloatingWindowLayout,
        ctrl: &crate::DockController,
        props: &IndexMap<String, TypedValue>,
        default_closable: bool,
        pal: &WidgetPalette,
        measurer: &dyn TextMeasurer,
        out: &mut Vec<DisplayCmd>,
    ) {
        // Outer drop shadow & chrome frame
        push_rect(
            out,
            win.bounds,
            6.0,
            Some(PaintFill::Solid(pal.surface)),
            Some(StrokeStyle {
                color: pal.accent,
                width: 1.5,
            }),
            Some(DropShadow {
                blur: 16.0,
                color: Color::rgba(0, 0, 0, 175),
                offset_x: 0.0,
                offset_y: 6.0,
            }),
        );
        if win.body_rect.y > win.bounds.y + 0.5 {
            // Dedicated drag title bar when a floating window contains a split tree
            push_rect(
                out,
                win.title_rect,
                0.0,
                Some(PaintFill::Solid(pal.surface_alt)),
                None,
                None,
            );
            let title = win
                .groups
                .first()
                .map(|g| ctrl.pane_title(&g.active_pane))
                .unwrap_or("Floating");
            push_text(
                out,
                title,
                win.title_rect.x + 10.0,
                win.title_rect.y + win.title_rect.h * 0.5,
                11.5,
                600,
                pal.text,
                TextAlign::Left,
                Some((win.title_rect.w - 20.0).max(16.0)),
                "sans",
            );
        }
        for sp in &win.splitters {
            push_rect(
                out,
                sp.rect,
                0.0,
                Some(PaintFill::Solid(pal.border)),
                None,
                None,
            );
        }
        for g in &win.groups {
            Self::draw_tab_group(g, ctrl, props, default_closable, pal, measurer, true, out);
        }
        // Bottom-right resize grip diagonal marks
        let rr = win.resize_rect;
        for d in [4.0f32, 8.0] {
            out.push(DisplayCmd::DrawLine {
                x1: rr.right() - d - 2.0,
                y1: rr.bottom() - 2.0,
                x2: rr.right() - 2.0,
                y2: rr.bottom() - d - 2.0,
                stroke: StrokeStyle {
                    color: pal.border_strong,
                    width: 1.2,
                },
            });
        }
    }
}

impl WidgetPaintProvider for DockWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((640.0, 400.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("group")
    }

    fn on_props_sync(
        &self,
        props: &IndexMap<String, TypedValue>,
        state: &mut IndexMap<String, TypedValue>,
    ) {
        let prop_js = prop_str(props, "value").or_else(|| prop_str(props, "dock_layout"));
        let last_prop = state.get("__last_dock_prop").and_then(TypedValue::as_str);
        if let Some(pjs) = prop_js {
            if last_prop != Some(pjs) && crate::DockController::from_json(pjs).is_ok() {
                let owned = pjs.to_string();
                state.insert("dock_json".into(), TypedValue::String(owned.clone()));
                state.insert("__last_dock_prop".into(), TypedValue::String(owned));
            }
        }
    }

    fn layout_children_override(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        child_ids: &[String],
    ) -> Option<IndexMap<String, Option<Rect>>> {
        let ctrl = Self::load_controller(props, state);
        let (groups, _) = ctrl.compute_layout_parts(rect, Self::STRIP_H);
        let float_wins = ctrl.compute_floating_window_parts(Self::STRIP_H);
        let mut active_rects: IndexMap<String, Rect> = IndexMap::new();
        for g in &groups {
            active_rects.insert(g.active_pane.clone(), g.content_rect);
        }
        for win in &float_wins {
            for g in &win.groups {
                active_rects.insert(g.active_pane.clone(), g.content_rect);
            }
        }
        let mut out = IndexMap::with_capacity(child_ids.len());
        for cid in child_ids {
            out.insert(cid.clone(), active_rects.get(cid).copied());
        }
        Some(out)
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
            kind: "Dock",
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

    fn composite_child_layers_ctx(
        &self,
        ctx: &WidgetPaintCtx<'_>,
        _child_ids: &[String],
    ) -> Option<Vec<CompositeChildLayer>> {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let ctrl = Self::load_controller(ctx.props, ctx.state);
        let default_closable = prop_bool(ctx.props, "closable").unwrap_or(true);
        let (groups, splitters) = ctrl.compute_layout_parts(ctx.rect, Self::STRIP_H);
        let float_wins = ctrl.compute_floating_window_parts(Self::STRIP_H);

        let mut layers = Vec::with_capacity(1 + float_wins.len());

        // Layer 0: main dock chrome + main active pane subtrees
        let mut main_chrome = Vec::new();
        for sp in &splitters {
            push_rect(
                &mut main_chrome,
                sp.rect,
                0.0,
                Some(PaintFill::Solid(pal.border)),
                None,
                None,
            );
        }
        let mut main_children = Vec::with_capacity(groups.len());
        for g in &groups {
            Self::draw_tab_group(
                g,
                &ctrl,
                ctx.props,
                default_closable,
                &pal,
                ctx.text_measurer,
                false,
                &mut main_chrome,
            );
            main_children.push(g.active_pane.clone());
        }
        layers.push(CompositeChildLayer {
            chrome_cmds: main_chrome,
            chrome_hit_shape: Some(Shape::Rect {
                x: ctx.rect.x,
                y: ctx.rect.y,
                w: ctx.rect.w,
                h: ctx.rect.h,
                radius: 0.0,
            }),
            child_ids: main_children,
            unclipped: false,
        });

        // Layers 1..=N: floating windows in workspace z-order, each pairing chrome with its active panes
        for win in &float_wins {
            let mut win_chrome = Vec::new();
            Self::paint_floating_window_chrome(
                win,
                &ctrl,
                ctx.props,
                default_closable,
                &pal,
                ctx.text_measurer,
                &mut win_chrome,
            );
            let win_children: Vec<String> =
                win.groups.iter().map(|g| g.active_pane.clone()).collect();
            layers.push(CompositeChildLayer {
                chrome_cmds: win_chrome,
                chrome_hit_shape: Some(Shape::Rect {
                    x: win.bounds.x,
                    y: win.bounds.y,
                    w: win.bounds.w,
                    h: win.bounds.h,
                    radius: 6.0,
                }),
                child_ids: win_children,
                unclipped: true,
            });
        }

        Some(layers)
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let ctrl = Self::load_controller(ctx.props, ctx.state);
        let default_closable = prop_bool(ctx.props, "closable").unwrap_or(true);
        let (groups, splitters) = ctrl.compute_layout_parts(ctx.rect, Self::STRIP_H);

        for sp in &splitters {
            push_rect(
                out,
                sp.rect,
                0.0,
                Some(PaintFill::Solid(pal.border)),
                None,
                None,
            );
        }

        for g in &groups {
            Self::draw_tab_group(
                g,
                &ctrl,
                ctx.props,
                default_closable,
                &pal,
                ctx.text_measurer,
                false,
                out,
            );
        }

        // Paint floating windows (`DockWorkspace::windows`) in z-order above the main dock (`D1`, `G-82`)
        let float_wins = ctrl.compute_floating_window_parts(Self::STRIP_H);
        for win in &float_wins {
            Self::paint_floating_window_chrome(
                win,
                &ctrl,
                ctx.props,
                default_closable,
                &pal,
                ctx.text_measurer,
                out,
            );
        }
    }

    fn emit_overlay_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        // 1. Live drop-zone / floating tear-off preview overlay
        if let (Some(hl_x), Some(hl_y), Some(hl_w), Some(hl_h)) = (
            ctx.state.get("dock_hl_x").and_then(TypedValue::as_f64),
            ctx.state.get("dock_hl_y").and_then(TypedValue::as_f64),
            ctx.state.get("dock_hl_w").and_then(TypedValue::as_f64),
            ctx.state.get("dock_hl_h").and_then(TypedValue::as_f64),
        ) {
            let is_float_preview = ctx
                .state
                .get("dock_float_preview")
                .and_then(TypedValue::as_bool)
                .unwrap_or(false);
            push_rect(
                out,
                Rect::new(hl_x as f32, hl_y as f32, hl_w as f32, hl_h as f32),
                if is_float_preview { 6.0 } else { 4.0 },
                Some(PaintFill::Solid(with_alpha(
                    pal.accent,
                    if is_float_preview { 48 } else { 64 },
                ))),
                Some(StrokeStyle {
                    color: pal.accent_hover,
                    width: 2.0,
                }),
                None,
            );
        }

        // 2. Interactive `…` tab overflow popup menu (`D2`, `G-83`)
        let vp_w = ctx
            .state
            .get("__viewport_w")
            .and_then(TypedValue::as_f64)
            .unwrap_or(1280.0) as f32;
        let vp_h = ctx
            .state
            .get("__viewport_h")
            .and_then(TypedValue::as_f64)
            .unwrap_or(720.0) as f32;
        let ctrl = Self::load_controller(ctx.props, ctx.state);
        if let Some((popup_r, items, scroll_y)) = Self::overflow_popup_info(
            &ctrl,
            ctx.rect,
            ctx.props,
            ctx.state,
            vp_w,
            vp_h,
            ctx.text_measurer,
        ) {
            let content_h = items.len() as f32 * 26.0 + 8.0;
            let scrollable = content_h > popup_r.h + 0.5;
            push_rect(
                out,
                popup_r,
                6.0,
                Some(PaintFill::Solid(pal.surface)),
                Some(StrokeStyle {
                    color: pal.border_strong,
                    width: 1.0,
                }),
                Some(DropShadow {
                    blur: 14.0,
                    color: Color::rgba(0, 0, 0, 175),
                    offset_x: 0.0,
                    offset_y: 6.0,
                }),
            );
            let mut inner = Vec::new();
            let mut cy = popup_r.y + 4.0 - scroll_y;
            for (_pid, title, is_sel) in &items {
                if cy + 26.0 >= popup_r.y && cy <= popup_r.bottom() {
                    let row_r = Rect::new(popup_r.x + 3.0, cy, popup_r.w - 6.0, 26.0);
                    if *is_sel {
                        push_rect(
                            &mut inner,
                            row_r,
                            4.0,
                            Some(PaintFill::Solid(with_alpha(pal.accent, 130))),
                            None,
                            None,
                        );
                        push_text(
                            &mut inner,
                            "✓",
                            row_r.x + 11.0,
                            row_r.y + 13.0,
                            11.5,
                            700,
                            pal.accent_hover,
                            TextAlign::Center,
                            None,
                            "sans",
                        );
                    }
                    push_text(
                        &mut inner,
                        title,
                        row_r.x + 24.0,
                        row_r.y + 13.0,
                        12.0,
                        if *is_sel { 600 } else { 400 },
                        pal.text,
                        TextAlign::Left,
                        Some((row_r.w - 30.0).max(16.0)),
                        "sans",
                    );
                }
                cy += 26.0;
            }
            if scrollable {
                out.push(DisplayCmd::Clip {
                    shape: Shape::rect(
                        popup_r.x + 1.0,
                        popup_r.y + 2.0,
                        (popup_r.w - 2.0).max(1.0),
                        (popup_r.h - 4.0).max(1.0),
                    ),
                    rule: FillRule::EvenOdd,
                    children: inner,
                });
            } else {
                out.extend(inner);
            }
        }
    }

    fn overlay_hit_shape(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Option<Shape> {
        let vp_w = state
            .get("__viewport_w")
            .and_then(TypedValue::as_f64)
            .unwrap_or(1280.0) as f32;
        let vp_h = state
            .get("__viewport_h")
            .and_then(TypedValue::as_f64)
            .unwrap_or(720.0) as f32;
        let ctrl = Self::load_controller(props, state);
        if let Some((popup_r, _, _)) =
            Self::overflow_popup_info(&ctrl, rect, props, state, vp_w, vp_h, &FALLBACK_MEASURER)
        {
            return Some(Shape::rect(popup_r.x, popup_r.y, popup_r.w, popup_r.h));
        }
        if state.contains_key("dock_hl_x") {
            Some(Shape::rect(0.0, 0.0, 0.0, 0.0))
        } else {
            None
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
        let mut ctrl = Self::load_controller(ctx.props, ctx.state);
        let default_closable = prop_bool(ctx.props, "closable").unwrap_or(true);
        let (groups, splitters) = ctrl.compute_layout_parts(ctx.rect, Self::STRIP_H);
        let float_wins = ctrl.compute_floating_window_parts(Self::STRIP_H);

        match kind {
            "pointerdown" if button == PointerButton::Left => {
                // 0. If `…` overflow popup is open, hit-test it first (`D2`, `G-83`)
                if let Some((popup_r, items, scroll_y)) = Self::overflow_popup_info(
                    &ctrl,
                    ctx.rect,
                    ctx.props,
                    ctx.state,
                    ctx.viewport.w,
                    ctx.viewport.h,
                    ctx.text_measurer,
                ) {
                    if popup_r.contains(x, y) {
                        let rel_y = y - (popup_r.y + 4.0 - scroll_y);
                        if rel_y >= 0.0 {
                            let idx = (rel_y / 26.0) as usize;
                            if let Some((pid, _, _)) = items.get(idx) {
                                if ctrl.select_tab(pid) {
                                    Self::save_controller(&ctrl, ctx, false);
                                    ctx.emitted_actions.push(ActionRef {
                                        name: "dock_select".into(),
                                        args: vec![pid.clone()],
                                    });
                                }
                                ctx.state.shift_remove("dock_overflow_group");
                                ctx.state.shift_remove("dock_overflow_scroll");
                                ctx.dirty_paint = true;
                                return true;
                            }
                        }
                        return true;
                    } else {
                        ctx.state.shift_remove("dock_overflow_group");
                        ctx.state.shift_remove("dock_overflow_scroll");
                        ctx.dirty_paint = true;
                    }
                }

                // 1. Floating windows in reverse z-order (topmost first — `D1`, `G-82`)
                let topmost_float = float_wins.last().map(|w| w.surface_id);
                for win in float_wins.iter().rev() {
                    if !win.bounds.contains(x, y) {
                        continue;
                    }
                    if topmost_float != Some(win.surface_id)
                        && ctrl.bring_floating_to_front(win.surface_id)
                    {
                        Self::save_controller(&ctrl, ctx, false);
                    }
                    // 1a. Resize corner grip
                    let resize_hit = Rect::new(
                        win.resize_rect.x - 4.0,
                        win.resize_rect.y - 4.0,
                        win.resize_rect.w + 4.0,
                        win.resize_rect.h + 4.0,
                    );
                    if resize_hit.contains(x, y) {
                        ctx.state.insert(
                            "drag_float_resize".into(),
                            TypedValue::Int(win.surface_id as i64),
                        );
                        ctx.state
                            .insert("drag_pane_x0".into(), TypedValue::Float(x as f64));
                        ctx.state
                            .insert("drag_pane_y0".into(), TypedValue::Float(y as f64));
                        ctx.state.insert(
                            "drag_float_w0".into(),
                            TypedValue::Float(win.bounds.w as f64),
                        );
                        ctx.state.insert(
                            "drag_float_h0".into(),
                            TypedValue::Float(win.bounds.h as f64),
                        );
                        ctx.request_capture = Some(true);
                        ctx.dirty_paint = true;
                        return true;
                    }
                    // 1b. Floating window tab strips (select, close, overflow, or drag tab to re-dock!)
                    for (gi, g) in win.groups.iter().enumerate() {
                        if !g.strip_rect.contains(x, y) {
                            continue;
                        }
                        let (slots, ov_btn) = Self::layout_strip_tabs(
                            g,
                            &ctrl,
                            ctx.props,
                            default_closable,
                            ctx.text_measurer,
                        );
                        if let Some(ov_r) = ov_btn {
                            if ov_r.contains(x, y) {
                                let gkey = format!("win:{}:{gi}", win.surface_id);
                                ctx.state
                                    .insert("dock_overflow_group".into(), TypedValue::String(gkey));
                                ctx.state
                                    .insert("dock_overflow_scroll".into(), TypedValue::Float(0.0));
                                ctx.dirty_paint = true;
                                return true;
                            }
                        }
                        for (ti, tr, _, _, is_closable) in slots {
                            if tr.contains(x, y) {
                                let pane_id = &g.panes[ti];
                                if is_closable && x >= tr.right() - 18.0 {
                                    ctx.state.insert(
                                        "pending_close_pane".into(),
                                        TypedValue::String(pane_id.clone()),
                                    );
                                    return true;
                                }
                                if ctrl.select_tab(pane_id) {
                                    Self::save_controller(&ctrl, ctx, false);
                                    ctx.emitted_actions.push(ActionRef {
                                        name: "dock_select".into(),
                                        args: vec![pane_id.clone()],
                                    });
                                }
                                ctx.state.insert(
                                    "drag_pane".into(),
                                    TypedValue::String(pane_id.clone()),
                                );
                                ctx.state
                                    .insert("drag_pane_x0".into(), TypedValue::Float(x as f64));
                                ctx.state
                                    .insert("drag_pane_y0".into(), TypedValue::Float(y as f64));
                                ctx.state.insert(
                                    "drag_origin_strip_bottom".into(),
                                    TypedValue::Float(g.strip_rect.bottom() as f64),
                                );
                                ctx.request_capture = Some(true);
                                return true;
                            }
                        }
                        // Empty strip space on floating window -> move window!
                        ctx.state.insert(
                            "drag_float_move".into(),
                            TypedValue::Int(win.surface_id as i64),
                        );
                        ctx.state
                            .insert("drag_pane_x0".into(), TypedValue::Float(x as f64));
                        ctx.state
                            .insert("drag_pane_y0".into(), TypedValue::Float(y as f64));
                        ctx.state.insert(
                            "drag_float_x0".into(),
                            TypedValue::Float(win.bounds.x as f64),
                        );
                        ctx.state.insert(
                            "drag_float_y0".into(),
                            TypedValue::Float(win.bounds.y as f64),
                        );
                        ctx.request_capture = Some(true);
                        return true;
                    }
                    // 1c. Dedicated split-window title bar -> move window!
                    if win.title_rect.contains(x, y) {
                        ctx.state.insert(
                            "drag_float_move".into(),
                            TypedValue::Int(win.surface_id as i64),
                        );
                        ctx.state
                            .insert("drag_pane_x0".into(), TypedValue::Float(x as f64));
                        ctx.state
                            .insert("drag_pane_y0".into(), TypedValue::Float(y as f64));
                        ctx.state.insert(
                            "drag_float_x0".into(),
                            TypedValue::Float(win.bounds.x as f64),
                        );
                        ctx.state.insert(
                            "drag_float_y0".into(),
                            TypedValue::Float(win.bounds.y as f64),
                        );
                        ctx.request_capture = Some(true);
                        return true;
                    }
                    // Click inside floating window body: stop main dock behind it from stealing click
                    return false;
                }

                // 2. Main dock splitters (with generous 4px grab margin)
                for sp in &splitters {
                    let hit = Rect::new(
                        sp.rect.x - 2.0,
                        sp.rect.y - 2.0,
                        sp.rect.w + 4.0,
                        sp.rect.h + 4.0,
                    );
                    if hit.contains(x, y) {
                        let path_str = sp
                            .path
                            .iter()
                            .map(|b| b.to_string())
                            .collect::<Vec<_>>()
                            .join(",");
                        ctx.state
                            .insert("drag_split_path".into(), TypedValue::String(path_str));
                        ctx.request_capture = Some(true);
                        ctx.dirty_paint = true;
                        return true;
                    }
                }
                // 3. Main dock tab strips (overflow / close / select / start tab drag)
                for (gi, g) in groups.iter().enumerate() {
                    if !g.strip_rect.contains(x, y) {
                        continue;
                    }
                    let (slots, ov_btn) = Self::layout_strip_tabs(
                        g,
                        &ctrl,
                        ctx.props,
                        default_closable,
                        ctx.text_measurer,
                    );
                    if let Some(ov_r) = ov_btn {
                        if ov_r.contains(x, y) {
                            let gkey = format!("main:{gi}");
                            ctx.state
                                .insert("dock_overflow_group".into(), TypedValue::String(gkey));
                            ctx.state
                                .insert("dock_overflow_scroll".into(), TypedValue::Float(0.0));
                            ctx.dirty_paint = true;
                            return true;
                        }
                    }
                    for (ti, tr, _, _, is_closable) in slots {
                        if tr.contains(x, y) {
                            let pane_id = &g.panes[ti];
                            if is_closable && x >= tr.right() - 18.0 {
                                ctx.state.insert(
                                    "pending_close_pane".into(),
                                    TypedValue::String(pane_id.clone()),
                                );
                                return true;
                            }
                            if ctrl.select_tab(pane_id) {
                                Self::save_controller(&ctrl, ctx, false);
                                ctx.emitted_actions.push(ActionRef {
                                    name: "dock_select".into(),
                                    args: vec![pane_id.clone()],
                                });
                            }
                            ctx.state
                                .insert("drag_pane".into(), TypedValue::String(pane_id.clone()));
                            ctx.state
                                .insert("drag_pane_x0".into(), TypedValue::Float(x as f64));
                            ctx.state
                                .insert("drag_pane_y0".into(), TypedValue::Float(y as f64));
                            ctx.state.insert(
                                "drag_origin_strip_bottom".into(),
                                TypedValue::Float(g.strip_rect.bottom() as f64),
                            );
                            ctx.request_capture = Some(true);
                            return true;
                        }
                    }
                }
                false
            }
            "pointermove" => {
                // Move floating window (`D1`, `G-82`)
                if let Some(sid) = ctx
                    .state
                    .get("drag_float_move")
                    .and_then(TypedValue::as_f64)
                    .map(|v| v as u64)
                {
                    let x0 = ctx
                        .state
                        .get("drag_pane_x0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(x as f64) as f32;
                    let y0 = ctx
                        .state
                        .get("drag_pane_y0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(y as f64) as f32;
                    let bx0 = ctx
                        .state
                        .get("drag_float_x0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0) as f32;
                    let by0 = ctx
                        .state
                        .get("drag_float_y0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0) as f32;
                    let nx = (bx0 + (x - x0)).clamp(0.0, (ctx.viewport.w - 64.0).max(0.0));
                    let ny = (by0 + (y - y0)).clamp(0.0, (ctx.viewport.h - 32.0).max(0.0));
                    if ctrl.move_floating_window(sid, nx, ny) {
                        Self::save_controller(&ctrl, ctx, false);
                    }
                    return true;
                }
                // Resize floating window (`D1`, `G-82`)
                if let Some(sid) = ctx
                    .state
                    .get("drag_float_resize")
                    .and_then(TypedValue::as_f64)
                    .map(|v| v as u64)
                {
                    let x0 = ctx
                        .state
                        .get("drag_pane_x0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(x as f64) as f32;
                    let y0 = ctx
                        .state
                        .get("drag_pane_y0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(y as f64) as f32;
                    let w0 = ctx
                        .state
                        .get("drag_float_w0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(320.0) as f32;
                    let h0 = ctx
                        .state
                        .get("drag_float_h0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(220.0) as f32;
                    if ctrl.resize_floating_window(sid, w0 + (x - x0), h0 + (y - y0)) {
                        Self::save_controller(&ctrl, ctx, false);
                    }
                    return true;
                }
                // Split divider resize
                if let Some(path_str) = ctx
                    .state
                    .get("drag_split_path")
                    .and_then(TypedValue::as_str)
                    .map(str::to_string)
                {
                    let sp_path = Self::parse_split_path(&path_str);
                    if let Some(sp) = splitters.iter().find(|s| s.path == sp_path) {
                        let ratio = match sp.axis {
                            crate::SplitAxis::Horizontal => {
                                (x - sp.parent_bounds.x) / sp.parent_bounds.w.max(1.0)
                            }
                            crate::SplitAxis::Vertical => {
                                (y - sp.parent_bounds.y) / sp.parent_bounds.h.max(1.0)
                            }
                        };
                        if ctrl.set_split_ratio_at_path(&sp_path, ratio) {
                            Self::save_controller(&ctrl, ctx, false);
                        }
                    }
                    return true;
                }
                // Tab drag: dock onto target drop zone OR tear off into a floating window (`D1`, `G-82`)
                if let Some(pane_id) = ctx
                    .state
                    .get("drag_pane")
                    .and_then(TypedValue::as_str)
                    .map(str::to_string)
                {
                    let had_preview = Self::clear_drag_preview(ctx.state);
                    let x0 = ctx
                        .state
                        .get("drag_pane_x0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(x as f64) as f32;
                    let y0 = ctx
                        .state
                        .get("drag_pane_y0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(y as f64) as f32;
                    let dist = (x - x0).hypot(y - y0);
                    if dist >= 6.0 {
                        let is_floating = ctrl.floating_surface_of_pane(&pane_id).is_some();
                        let strip_bottom = ctx
                            .state
                            .get("drag_origin_strip_bottom")
                            .and_then(TypedValue::as_f64)
                            .unwrap_or(y0 as f64) as f32;
                        if let Some((target, zone, hl)) =
                            ctrl.hit_drop_zone(x, y, ctx.rect, Self::STRIP_H)
                        {
                            if target != pane_id {
                                ctx.state
                                    .insert("dock_target".into(), TypedValue::String(target));
                                ctx.state.insert(
                                    "dock_zone".into(),
                                    TypedValue::String(format!("{zone:?}")),
                                );
                                ctx.state
                                    .insert("dock_hl_x".into(), TypedValue::Float(hl.x as f64));
                                ctx.state
                                    .insert("dock_hl_y".into(), TypedValue::Float(hl.y as f64));
                                ctx.state
                                    .insert("dock_hl_w".into(), TypedValue::Float(hl.w as f64));
                                ctx.state
                                    .insert("dock_hl_h".into(), TypedValue::Float(hl.h as f64));
                                ctx.dirty_paint = true;
                                return true;
                            } else if !is_floating
                                && dist >= 28.0
                                && y > strip_bottom + 20.0
                                && !ctrl.transparent_panes.contains(&pane_id)
                                && ctrl.workspace.pane_count() > 1
                            {
                                // Dragged off its own tab strip into open space -> float preview!
                                let fw = 340.0_f32.min(ctx.viewport.w * 0.6).max(180.0);
                                let fh = 240.0_f32.min(ctx.viewport.h * 0.6).max(120.0);
                                let fx = (x - fw * 0.35)
                                    .clamp(8.0, (ctx.viewport.w - fw - 8.0).max(8.0));
                                let fy =
                                    (y - 14.0).clamp(8.0, (ctx.viewport.h - fh - 8.0).max(8.0));
                                ctx.state
                                    .insert("dock_float_preview".into(), TypedValue::Bool(true));
                                ctx.state
                                    .insert("dock_hl_x".into(), TypedValue::Float(fx as f64));
                                ctx.state
                                    .insert("dock_hl_y".into(), TypedValue::Float(fy as f64));
                                ctx.state
                                    .insert("dock_hl_w".into(), TypedValue::Float(fw as f64));
                                ctx.state
                                    .insert("dock_hl_h".into(), TypedValue::Float(fh as f64));
                                ctx.dirty_paint = true;
                                return true;
                            }
                        } else if is_floating
                            && ctrl.workspace.main.is_none()
                            && ctx.rect.contains(x, y)
                        {
                            // Re-docking into an empty main root
                            ctx.state.insert(
                                "dock_target".into(),
                                TypedValue::String("__main_root__".into()),
                            );
                            ctx.state
                                .insert("dock_zone".into(), TypedValue::String("CenterTab".into()));
                            ctx.state
                                .insert("dock_hl_x".into(), TypedValue::Float(ctx.rect.x as f64));
                            ctx.state
                                .insert("dock_hl_y".into(), TypedValue::Float(ctx.rect.y as f64));
                            ctx.state
                                .insert("dock_hl_w".into(), TypedValue::Float(ctx.rect.w as f64));
                            ctx.state
                                .insert("dock_hl_h".into(), TypedValue::Float(ctx.rect.h as f64));
                            ctx.dirty_paint = true;
                            return true;
                        } else if !is_floating
                            && !ctrl.transparent_panes.contains(&pane_id)
                            && ctrl.workspace.pane_count() > 1
                        {
                            // Dragged outside main dock drop zones -> float preview!
                            let fw = 340.0_f32.min(ctx.viewport.w * 0.6).max(180.0);
                            let fh = 240.0_f32.min(ctx.viewport.h * 0.6).max(120.0);
                            let fx =
                                (x - fw * 0.35).clamp(8.0, (ctx.viewport.w - fw - 8.0).max(8.0));
                            let fy = (y - 14.0).clamp(8.0, (ctx.viewport.h - fh - 8.0).max(8.0));
                            ctx.state
                                .insert("dock_float_preview".into(), TypedValue::Bool(true));
                            ctx.state
                                .insert("dock_hl_x".into(), TypedValue::Float(fx as f64));
                            ctx.state
                                .insert("dock_hl_y".into(), TypedValue::Float(fy as f64));
                            ctx.state
                                .insert("dock_hl_w".into(), TypedValue::Float(fw as f64));
                            ctx.state
                                .insert("dock_hl_h".into(), TypedValue::Float(fh as f64));
                            ctx.dirty_paint = true;
                            return true;
                        }
                    }
                    if had_preview {
                        ctx.dirty_paint = true;
                    }
                    return true;
                }
                false
            }
            "pointerup" if button != PointerButton::Left => false,
            "pointerup" => {
                ctx.request_capture = Some(false);
                if ctx.state.shift_remove("drag_float_move").is_some()
                    || ctx.state.shift_remove("drag_float_resize").is_some()
                    || ctx.state.shift_remove("drag_split_path").is_some()
                {
                    Self::clear_drag_state(ctx.state);
                    Self::save_controller(&ctrl, ctx, true);
                    return true;
                }
                if let Some(close_id) = ctx
                    .state
                    .shift_remove("pending_close_pane")
                    .and_then(|v| v.as_str().map(str::to_string))
                {
                    if ctrl.close_pane(&close_id).unwrap_or(false) {
                        Self::save_controller(&ctrl, ctx, true);
                        ctx.emitted_actions.push(ActionRef {
                            name: "dock_close".into(),
                            args: vec![close_id],
                        });
                    }
                    return true;
                }
                let drag_pane = ctx
                    .state
                    .get("drag_pane")
                    .and_then(TypedValue::as_str)
                    .map(str::to_string);
                let target_pane = ctx
                    .state
                    .get("dock_target")
                    .and_then(TypedValue::as_str)
                    .map(str::to_string);
                let zone_str = ctx
                    .state
                    .get("dock_zone")
                    .and_then(TypedValue::as_str)
                    .map(str::to_string);
                let float_preview = ctx
                    .state
                    .get("dock_float_preview")
                    .and_then(TypedValue::as_bool)
                    .unwrap_or(false);
                let hl_rect = match (
                    ctx.state.get("dock_hl_x").and_then(TypedValue::as_f64),
                    ctx.state.get("dock_hl_y").and_then(TypedValue::as_f64),
                    ctx.state.get("dock_hl_w").and_then(TypedValue::as_f64),
                    ctx.state.get("dock_hl_h").and_then(TypedValue::as_f64),
                ) {
                    (Some(hx), Some(hy), Some(hw), Some(hh)) => {
                        Some(Rect::new(hx as f32, hy as f32, hw as f32, hh as f32))
                    }
                    _ => None,
                };
                Self::clear_drag_state(ctx.state);

                if let Some(pid) = drag_pane {
                    if float_preview {
                        let bounds = hl_rect.unwrap_or_else(|| {
                            Rect::new((x - 120.0).max(8.0), (y - 14.0).max(8.0), 340.0, 240.0)
                        });
                        let sid = ctrl.next_floating_surface_id();
                        if ctrl.float_pane(&pid, sid, bounds).is_ok() {
                            Self::save_controller(&ctrl, ctx, true);
                            ctx.emitted_actions.push(ActionRef {
                                name: "dock_float".into(),
                                args: vec![pid],
                            });
                            return true;
                        }
                    } else if let (Some(tid), Some(zstr)) = (target_pane, zone_str) {
                        let res = if tid == "__main_root__" {
                            ctrl.dock_pane_to_main_root(&pid)
                        } else {
                            let zone = match zstr.as_str() {
                                "Left" => crate::DropZone::Left,
                                "Right" => crate::DropZone::Right,
                                "Top" => crate::DropZone::Top,
                                "Bottom" => crate::DropZone::Bottom,
                                _ => crate::DropZone::CenterTab,
                            };
                            ctrl.dock_pane(&pid, &tid, zone)
                        };
                        if res.is_ok() {
                            Self::save_controller(&ctrl, ctx, true);
                            return true;
                        }
                    }
                }
                ctx.dirty_paint = true;
                false
            }
            "pointercancel" => {
                ctx.request_capture = Some(false);
                Self::clear_drag_state(ctx.state);
                ctx.dirty_paint = true;
                false
            }
            _ => false,
        }
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, _dx: f32, dy: f32) -> bool {
        let ctrl = Self::load_controller(ctx.props, ctx.state);
        if let Some((popup_r, items, cur_scroll)) = Self::overflow_popup_info(
            &ctrl,
            ctx.rect,
            ctx.props,
            ctx.state,
            ctx.viewport.w,
            ctx.viewport.h,
            ctx.text_measurer,
        ) {
            let content_h = items.len() as f32 * 26.0 + 8.0;
            let max_s = (content_h - popup_r.h).max(0.0);
            if max_s > 0.5 {
                let next = (cur_scroll - dy).clamp(0.0, max_s);
                ctx.state.insert(
                    "dock_overflow_scroll".into(),
                    TypedValue::Float(next as f64),
                );
                ctx.dirty_paint = true;
                return true;
            }
        }
        false
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        if key.key == "Escape" && ctx.state.contains_key("dock_overflow_group") {
            ctx.state.shift_remove("dock_overflow_group");
            ctx.state.shift_remove("dock_overflow_scroll");
            ctx.dirty_paint = true;
            return true;
        }
        false
    }
}

// ============================================================================
// 14. TabGroup / Tabs (Icons, Texture UV+Tint, Badges, Closable Tabs — N10)
// ============================================================================

#[derive(Debug, Clone)]
struct TabSpec {
    id: String,
    label: String,
    icon: Option<String>,
    icon_texture: Option<u32>,
    icon_uv: Rect,
    icon_tint: Color,
    badge: Option<String>,
    closable: bool,
}

struct TabGroupWidget;

impl TabGroupWidget {
    fn tab_specs(props: &IndexMap<String, TypedValue>) -> Vec<TabSpec> {
        let raw_val = props.get("tabs").or_else(|| props.get("options"));
        match raw_val {
            Some(TypedValue::List(items)) => items
                .iter()
                .map(|it| match it {
                    TypedValue::Record(rec) => {
                        let label = rec_str(rec, "label")
                            .or_else(|| rec_str(rec, "text"))
                            .unwrap_or("")
                            .to_string();
                        let id = rec_str(rec, "id").unwrap_or(&label).to_string();
                        TabSpec {
                            id,
                            label,
                            icon: rec_str(rec, "icon").map(str::to_string),
                            icon_texture: rec_u32(rec, "icon_texture"),
                            icon_uv: parse_uv_value(rec.get("icon_uv")),
                            icon_tint: rec_color(rec, "icon_tint").unwrap_or(Color::WHITE),
                            badge: rec_str(rec, "badge").map(str::to_string),
                            closable: rec_bool(rec, "closable").unwrap_or(false),
                        }
                    }
                    other => {
                        let s = other.as_str().unwrap_or("").to_string();
                        Self::parse_tab_str(&s)
                    }
                })
                .collect(),
            Some(TypedValue::String(s)) if !s.is_empty() => s
                .split('|')
                .map(|p| Self::parse_tab_str(p.trim()))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn parse_tab_str(raw: &str) -> TabSpec {
        let (id, label) = if let Some((i, l)) = raw.split_once("::") {
            (i.trim().to_string(), l.trim().to_string())
        } else {
            (raw.to_string(), raw.to_string())
        };
        TabSpec {
            id,
            label,
            icon: None,
            icon_texture: None,
            icon_uv: Rect::new(0.0, 0.0, 1.0, 1.0),
            icon_tint: Color::WHITE,
            badge: None,
            closable: false,
        }
    }

    fn active_tab(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        tabs: &[TabSpec],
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
        tabs.first().map(|t| t.id.clone()).unwrap_or_default()
    }

    fn tab_width(tab: &TabSpec, measurer: &dyn TextMeasurer) -> f32 {
        let mut w =
            measurer.cursor_x_for_byte(&tab.label, tab.label.len(), "sans", 12.0, 600) + 26.0;
        if tab.icon_texture.is_some() || tab.icon.is_some() {
            w += 18.0;
        }
        if let Some(ref b) = tab.badge {
            w += (b.chars().count() as f32 * 6.5 + 14.0).max(20.0);
        }
        if tab.closable {
            w += 16.0;
        }
        w.max(74.0)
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
        let tabs = Self::tab_specs(ctx.props);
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
            let tw = Self::tab_width(tab, ctx.text_measurer);
            let is_act = tab.id == active || tab.label == active;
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
            let has_extras = tab.icon_texture.is_some()
                || tab.icon.is_some()
                || tab.badge.is_some()
                || tab.closable;
            if has_extras {
                let mut cx = tr.x + 8.0;
                if tab.icon_texture.is_some() || tab.icon.is_some() {
                    let isz = 14.0;
                    emit_icon_cmd(
                        out,
                        Rect::new(cx, tr.y + (tr.h - isz) * 0.5, isz, isz),
                        tab.icon_texture,
                        tab.icon_uv,
                        if tab.icon_texture.is_some() {
                            tab.icon_tint
                        } else if is_act {
                            pal.accent_hover
                        } else {
                            pal.text_muted
                        },
                        tab.icon.as_deref(),
                        11.0,
                    );
                    cx += isz + 5.0;
                }
                let right_res = if tab.closable { 18.0 } else { 6.0 }
                    + tab
                        .badge
                        .as_ref()
                        .map(|b| (b.chars().count() as f32 * 6.5 + 14.0).max(20.0))
                        .unwrap_or(0.0);
                push_text(
                    out,
                    &tab.label,
                    cx,
                    tr.y + tr.h * 0.5,
                    12.0,
                    if is_act { 600 } else { 400 },
                    if is_act { pal.text } else { pal.text_muted },
                    TextAlign::Left,
                    Some((tr.right() - cx - right_res).max(8.0)),
                    "sans",
                );
                if let Some(ref b) = tab.badge {
                    let bw = (b.chars().count() as f32 * 6.5 + 10.0).max(18.0);
                    let bx = tr.right() - bw - if tab.closable { 20.0 } else { 6.0 };
                    let br = Rect::new(bx, tr.y + (tr.h - 15.0) * 0.5, bw, 15.0);
                    push_rect(
                        out,
                        br,
                        7.5,
                        Some(PaintFill::Solid(with_alpha(pal.accent, 70))),
                        None,
                        None,
                    );
                    push_text(
                        out,
                        b,
                        br.x + br.w * 0.5,
                        br.y + br.h * 0.5,
                        10.0,
                        700,
                        pal.accent_hover,
                        TextAlign::Center,
                        None,
                        "monospace",
                    );
                }
                if tab.closable {
                    push_text(
                        out,
                        "×",
                        tr.right() - 10.0,
                        tr.y + tr.h * 0.5,
                        12.0,
                        700,
                        pal.text_muted,
                        TextAlign::Center,
                        None,
                        "sans",
                    );
                }
            } else {
                push_text(
                    out,
                    &tab.label,
                    tr.x + tr.w * 0.5,
                    tr.y + tr.h * 0.5,
                    12.0,
                    if is_act { 600 } else { 400 },
                    if is_act { pal.text } else { pal.text_muted },
                    TextAlign::Center,
                    Some((tr.w - 8.0).max(8.0)),
                    "sans",
                );
            }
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
            let tabs = Self::tab_specs(ctx.props);
            let mut cur_x = ctx.rect.x + 4.0;
            for tab in &tabs {
                let tw = Self::tab_width(tab, ctx.text_measurer);
                if x >= cur_x && x <= cur_x + tw {
                    if tab.closable && x >= cur_x + tw - 18.0 {
                        ctx.emitted_actions.push(ActionRef {
                            name: "tab_close".into(),
                            args: vec![tab.id.clone()],
                        });
                        ctx.dirty_paint = true;
                        return true;
                    }
                    ctx.state
                        .insert("active_tab".into(), TypedValue::String(tab.id.clone()));
                    ctx.state
                        .insert("value".into(), TypedValue::String(tab.id.clone()));
                    ctx.propose_bind_write(TypedValue::String(tab.id.clone()));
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

impl SplitterWidget {
    fn is_vertical(props: &IndexMap<String, TypedValue>) -> bool {
        matches!(
            prop_str(props, "orientation").or_else(|| prop_str(props, "axis")),
            Some("vertical" | "row" | "y")
        )
    }

    fn is_pixel_mode(props: &IndexMap<String, TypedValue>) -> bool {
        matches!(
            prop_str(props, "unit").or_else(|| prop_str(props, "mode")),
            Some("px" | "pixel" | "pixels")
        )
    }
}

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
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        if Self::is_vertical(props) {
            Some("ns-resize")
        } else {
            Some("ew-resize")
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
        y: f32,
    ) -> bool {
        let vertical = Self::is_vertical(ctx.props);
        let pixel_mode = Self::is_pixel_mode(ctx.props);
        let invert = prop_bool(ctx.props, "invert").unwrap_or(false);
        let pos = if vertical { y } else { x };
        let parent_origin = if vertical {
            ctx.parent_rect.y
        } else {
            ctx.parent_rect.x
        };
        let parent_span = if vertical {
            ctx.parent_rect.h
        } else {
            ctx.parent_rect.w
        }
        .max(1.0);

        match kind {
            "pointerdown" if button == PointerButton::Left => {
                ctx.request_capture = Some(true);
                ctx.state
                    .insert("drag_pos0".into(), TypedValue::Float(pos as f64));
                let cur_val = ctx
                    .props
                    .get("value")
                    .and_then(TypedValue::as_f64)
                    .or_else(|| ctx.state.get("value").and_then(TypedValue::as_f64))
                    .unwrap_or_else(|| {
                        if pixel_mode {
                            let bar_pos = if vertical { ctx.rect.y } else { ctx.rect.x };
                            if invert {
                                ((parent_origin + parent_span) - bar_pos).max(0.0) as f64
                            } else {
                                (bar_pos - parent_origin).max(0.0) as f64
                            }
                        } else {
                            ((pos - parent_origin) / parent_span).clamp(0.0, 1.0) as f64
                        }
                    });
                ctx.state
                    .insert("drag_val0".into(), TypedValue::Float(cur_val));
                true
            }
            "pointermove" if ctx.pressed && ctx.state.contains_key("drag_pos0") => {
                if pixel_mode {
                    let pos0 = ctx
                        .state
                        .get("drag_pos0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(pos as f64) as f32;
                    let val0 = ctx
                        .state
                        .get("drag_val0")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0) as f32;
                    let raw_delta = pos - pos0;
                    let delta = if invert { -raw_delta } else { raw_delta };
                    let lo = prop_f32(ctx.props, "min").unwrap_or(40.0);
                    let hi = prop_f32(ctx.props, "max")
                        .unwrap_or_else(|| parent_span.max(lo))
                        .max(lo);
                    let next_px = (val0 + delta).clamp(lo, hi);
                    if ctx.bind_path.is_none() {
                        ctx.state
                            .insert("value".into(), TypedValue::Float(next_px as f64));
                    }
                    ctx.propose_bind_write(TypedValue::Float(next_px as f64));
                } else {
                    // Ratio mode computed against actual parent container width/height (`A2`, `G-101`)
                    let lo = prop_f32(ctx.props, "min").unwrap_or(0.15);
                    let hi = prop_f32(ctx.props, "max").unwrap_or(0.85).max(lo);
                    let raw = (pos - parent_origin) / parent_span;
                    let ratio = if invert { 1.0 - raw } else { raw }.clamp(lo, hi);
                    if ctx.bind_path.is_none() {
                        ctx.state
                            .insert("value".into(), TypedValue::Float(ratio as f64));
                    }
                    ctx.propose_bind_write(TypedValue::Float(ratio as f64));
                }
                ctx.dirty_layout = true;
                ctx.dirty_paint = true;
                true
            }
            "pointerup" if button != PointerButton::Left => false,
            "pointerup" => {
                ctx.request_capture = Some(false);
                ctx.state.shift_remove("drag_pos0");
                ctx.emit_node_action();
                true
            }
            "pointercancel" => {
                ctx.request_capture = Some(false);
                ctx.state.shift_remove("drag_pos0");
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
// 16b. Anchored Popup (Click-Outside & Esc Dismiss, Viewport-Clamped — N9)
// ============================================================================

struct PopupWidget;

impl PopupWidget {
    fn is_open(props: &IndexMap<String, TypedValue>, state: &IndexMap<String, TypedValue>) -> bool {
        if let Some(TypedValue::Bool(b)) = state.get("open") {
            return *b;
        }
        if let Some(b) = prop_bool(props, "open") {
            return b;
        }
        if let Some(TypedValue::Bool(b)) = props.get("value") {
            return *b;
        }
        true
    }

    fn popup_rect(
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Rect {
        let vp_w = state
            .get("__viewport_w")
            .and_then(TypedValue::as_f64)
            .unwrap_or(1280.0) as f32;
        let vp_h = state
            .get("__viewport_h")
            .and_then(TypedValue::as_f64)
            .unwrap_or(720.0) as f32;
        let pw = prop_f32(props, "width")
            .unwrap_or(rect.w.max(220.0))
            .max(120.0);
        let ph = prop_f32(props, "height")
            .unwrap_or(rect.h.max(120.0))
            .max(40.0);
        if let (Some(ax), Some(ay), Some(aw), Some(ah)) = (
            state.get("__anchor_x").and_then(TypedValue::as_f64),
            state.get("__anchor_y").and_then(TypedValue::as_f64),
            state.get("__anchor_w").and_then(TypedValue::as_f64),
            state.get("__anchor_h").and_then(TypedValue::as_f64),
        ) {
            let ax = ax as f32;
            let ay = ay as f32;
            let _aw = aw as f32;
            let ah = ah as f32;
            let below_y = ay + ah + 4.0;
            let py = if below_y + ph <= vp_h {
                below_y
            } else {
                (ay - ph - 4.0).max(4.0)
            };
            let px = ax.min((vp_w - pw - 4.0).max(4.0)).max(4.0);
            return Rect::new(px, py, pw, ph);
        }
        if let (Some(px), Some(py)) = (
            state
                .get("popup_x")
                .and_then(TypedValue::as_f64)
                .or_else(|| props.get("popup_x").and_then(TypedValue::as_f64)),
            state
                .get("popup_y")
                .and_then(TypedValue::as_f64)
                .or_else(|| props.get("popup_y").and_then(TypedValue::as_f64)),
        ) {
            return clamp_menu_rect(px as f32, py as f32, pw, ph, vp_w, vp_h);
        }
        clamp_menu_rect(rect.x, rect.y, pw, ph, vp_w, vp_h)
    }
}

impl WidgetPaintProvider for PopupWidget {
    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("dialog")
    }

    fn on_props_sync(
        &self,
        props: &IndexMap<String, TypedValue>,
        state: &mut IndexMap<String, TypedValue>,
    ) {
        let prop_open =
            prop_bool(props, "open").or_else(|| props.get("value").and_then(TypedValue::as_bool));
        if let Some(po) = prop_open {
            let last = state.get("__last_open_prop").and_then(TypedValue::as_bool);
            if last != Some(po) {
                let preserve_preframe_override = last.is_none() && state.contains_key("open");
                state.insert("__last_open_prop".into(), TypedValue::Bool(po));
                if !preserve_preframe_override {
                    state.insert("open".into(), TypedValue::Bool(po));
                }
            }
        }
    }

    fn hit_shape_with_state(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Shape {
        if !Self::is_open(props, state) {
            return Shape::rect(0.0, 0.0, 0.0, 0.0);
        }
        let pr = Self::popup_rect(rect, props, state);
        Shape::rounded_rect(pr.x, pr.y, pr.w, pr.h, 6.0)
    }

    fn layout_children_override(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        child_ids: &[String],
    ) -> Option<IndexMap<String, Option<Rect>>> {
        let mut out = IndexMap::with_capacity(child_ids.len());
        if !Self::is_open(props, state) {
            for cid in child_ids {
                out.insert(cid.clone(), None);
            }
            return Some(out);
        }
        let pr = Self::popup_rect(rect, props, state);
        let pad = prop_f32(props, "padding").unwrap_or(8.0);
        let inner = Rect::new(
            pr.x + pad,
            pr.y + pad,
            (pr.w - pad * 2.0).max(16.0),
            (pr.h - pad * 2.0).max(16.0),
        );
        let n = child_ids.len().max(1) as f32;
        let each_h = (inner.h / n).max(16.0);
        for (i, cid) in child_ids.iter().enumerate() {
            out.insert(
                cid.clone(),
                Some(Rect::new(
                    inner.x,
                    inner.y + i as f32 * each_h,
                    inner.w,
                    each_h,
                )),
            );
        }
        Some(out)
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
            kind: "Popup",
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
        if !Self::is_open(ctx.props, ctx.state) {
            return;
        }
        let pal = WidgetPalette::for_theme(ctx.theme);
        let pr = Self::popup_rect(ctx.rect, ctx.props, ctx.state);
        push_rect(
            out,
            pr,
            prop_f32(ctx.props, "radius").unwrap_or(6.0),
            Some(PaintFill::Solid(
                prop_color(ctx.props, "background").unwrap_or(pal.surface),
            )),
            Some(StrokeStyle {
                color: pal.border_strong,
                width: 1.0,
            }),
            Some(DropShadow {
                blur: 16.0,
                color: Color::rgba(0, 0, 0, 165),
                offset_x: 0.0,
                offset_y: 6.0,
            }),
        );
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        if key.key == "Escape" && Self::is_open(ctx.props, ctx.state) {
            ctx.state.insert("open".into(), TypedValue::Bool(false));
            ctx.propose_bind_write(TypedValue::Bool(false));
            ctx.emit_node_action();
            ctx.dirty_layout = true;
            ctx.dirty_paint = true;
            return true;
        }
        false
    }
}

// ============================================================================
// 16c. FloatingWindow (Movable Titlebar, Resizable Corner/Edges, Closable — N5)
// ============================================================================

struct FloatingWindowWidget;

impl FloatingWindowWidget {
    const TITLE_H: f32 = 30.0;
    const GRIP: f32 = 12.0;
}

impl WidgetPaintProvider for FloatingWindowWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((320.0, 240.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("window")
    }

    fn layout_children_override(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
        child_ids: &[String],
    ) -> Option<IndexMap<String, Option<Rect>>> {
        let pad = prop_f32(props, "padding").unwrap_or(8.0);
        let body = Rect::new(
            rect.x + pad,
            rect.y + Self::TITLE_H + pad,
            (rect.w - pad * 2.0).max(16.0),
            (rect.h - Self::TITLE_H - pad * 2.0).max(16.0),
        );
        let mut out = IndexMap::with_capacity(child_ids.len());
        let n = child_ids.len().max(1) as f32;
        let each_h = (body.h / n).max(16.0);
        for (i, cid) in child_ids.iter().enumerate() {
            out.insert(
                cid.clone(),
                Some(Rect::new(
                    body.x,
                    body.y + i as f32 * each_h,
                    body.w,
                    each_h,
                )),
            );
        }
        Some(out)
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
            kind: "FloatingWindow",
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
        let closable = prop_bool(ctx.props, "closable").unwrap_or(true);
        let resizable = prop_bool(ctx.props, "resizable").unwrap_or(true);
        push_rect(
            out,
            ctx.rect,
            6.0,
            Some(PaintFill::Solid(
                prop_color(ctx.props, "background").unwrap_or(pal.surface),
            )),
            Some(StrokeStyle {
                color: if ctx.focused {
                    pal.accent
                } else {
                    pal.border_strong
                },
                width: 1.0,
            }),
            Some(DropShadow {
                blur: 18.0,
                color: Color::rgba(0, 0, 0, 175),
                offset_x: 0.0,
                offset_y: 8.0,
            }),
        );
        // Titlebar
        push_rect(
            out,
            Rect::new(
                ctx.rect.x + 1.0,
                ctx.rect.y + 1.0,
                (ctx.rect.w - 2.0).max(1.0),
                Self::TITLE_H,
            ),
            5.0,
            Some(PaintFill::Solid(pal.surface_alt)),
            None,
            None,
        );
        out.push(DisplayCmd::DrawLine {
            x1: ctx.rect.x,
            y1: ctx.rect.y + Self::TITLE_H,
            x2: ctx.rect.right(),
            y2: ctx.rect.y + Self::TITLE_H,
            stroke: StrokeStyle {
                color: pal.border,
                width: 1.0,
            },
        });
        let title = prop_str(ctx.props, "text").unwrap_or("Window");
        push_text(
            out,
            title,
            ctx.rect.x + 12.0,
            ctx.rect.y + Self::TITLE_H * 0.5,
            12.5,
            600,
            pal.text,
            TextAlign::Left,
            Some((ctx.rect.w - 44.0).max(16.0)),
            "sans",
        );
        if closable {
            push_text(
                out,
                "×",
                ctx.rect.right() - 16.0,
                ctx.rect.y + Self::TITLE_H * 0.5,
                14.0,
                700,
                pal.text_muted,
                TextAlign::Center,
                None,
                "sans",
            );
        }
        // Bottom-right resize grip indicator
        if resizable {
            out.push(DisplayCmd::DrawLine {
                x1: ctx.rect.right() - 10.0,
                y1: ctx.rect.bottom() - 3.0,
                x2: ctx.rect.right() - 3.0,
                y2: ctx.rect.bottom() - 10.0,
                stroke: StrokeStyle {
                    color: pal.border_strong,
                    width: 1.2,
                },
            });
            out.push(DisplayCmd::DrawLine {
                x1: ctx.rect.right() - 6.0,
                y1: ctx.rect.bottom() - 3.0,
                x2: ctx.rect.right() - 3.0,
                y2: ctx.rect.bottom() - 6.0,
                stroke: StrokeStyle {
                    color: pal.border_strong,
                    width: 1.2,
                },
            });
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
        let closable = prop_bool(ctx.props, "closable").unwrap_or(true);
        let resizable = prop_bool(ctx.props, "resizable").unwrap_or(true);
        match kind {
            "pointerdown" if button == PointerButton::Left => {
                // Close button
                if closable && x >= ctx.rect.right() - 28.0 && y <= ctx.rect.y + Self::TITLE_H {
                    ctx.state
                        .insert("pending_close".into(), TypedValue::Bool(true));
                    return true;
                }
                // Resize corner
                if resizable
                    && x >= ctx.rect.right() - Self::GRIP
                    && y >= ctx.rect.bottom() - Self::GRIP
                {
                    ctx.state
                        .insert("win_drag_mode".into(), TypedValue::String("resize".into()));
                    ctx.state
                        .insert("win_drag_x0".into(), TypedValue::Float(x as f64));
                    ctx.state
                        .insert("win_drag_y0".into(), TypedValue::Float(y as f64));
                    ctx.state
                        .insert("win_orig_w".into(), TypedValue::Float(ctx.rect.w as f64));
                    ctx.state
                        .insert("win_orig_h".into(), TypedValue::Float(ctx.rect.h as f64));
                    ctx.request_capture = Some(true);
                    return true;
                }
                // Titlebar move drag (keep stored `__win_x`/`__win_y` in layout coordinates even inside scrolled ancestors)
                if y <= ctx.rect.y + Self::TITLE_H {
                    let layout_x = ctx
                        .state
                        .get("__win_x")
                        .and_then(TypedValue::as_f64)
                        .or_else(|| ctx.state.get("__layout_x").and_then(TypedValue::as_f64))
                        .unwrap_or(ctx.rect.x as f64) as f32;
                    let layout_y = ctx
                        .state
                        .get("__win_y")
                        .and_then(TypedValue::as_f64)
                        .or_else(|| ctx.state.get("__layout_y").and_then(TypedValue::as_f64))
                        .unwrap_or(ctx.rect.y as f64) as f32;
                    let scroll_x = layout_x - ctx.rect.x;
                    let scroll_y = layout_y - ctx.rect.y;
                    ctx.state
                        .insert("win_drag_mode".into(), TypedValue::String("move".into()));
                    ctx.state
                        .insert("win_drag_x0".into(), TypedValue::Float(x as f64));
                    ctx.state
                        .insert("win_drag_y0".into(), TypedValue::Float(y as f64));
                    ctx.state
                        .insert("win_orig_x".into(), TypedValue::Float(layout_x as f64));
                    ctx.state
                        .insert("win_orig_y".into(), TypedValue::Float(layout_y as f64));
                    ctx.state
                        .insert("win_scroll_x".into(), TypedValue::Float(scroll_x as f64));
                    ctx.state
                        .insert("win_scroll_y".into(), TypedValue::Float(scroll_y as f64));
                    ctx.request_capture = Some(true);
                    return true;
                }
                false
            }
            "pointermove" => {
                let Some(mode) = ctx
                    .state
                    .get("win_drag_mode")
                    .and_then(TypedValue::as_str)
                    .map(str::to_string)
                else {
                    return false;
                };
                let x0 = ctx
                    .state
                    .get("win_drag_x0")
                    .and_then(TypedValue::as_f64)
                    .unwrap_or(x as f64) as f32;
                let y0 = ctx
                    .state
                    .get("win_drag_y0")
                    .and_then(TypedValue::as_f64)
                    .unwrap_or(y as f64) as f32;
                if mode == "move" {
                    let ox = ctx
                        .state
                        .get("win_orig_x")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(ctx.rect.x as f64) as f32;
                    let oy = ctx
                        .state
                        .get("win_orig_y")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(ctx.rect.y as f64) as f32;
                    let sx = ctx
                        .state
                        .get("win_scroll_x")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0) as f32;
                    let sy = ctx
                        .state
                        .get("win_scroll_y")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(0.0) as f32;
                    let nx = (ox + (x - x0)).clamp(sx, sx + (ctx.viewport.w - ctx.rect.w).max(0.0));
                    let ny =
                        (oy + (y - y0)).clamp(sy, sy + (ctx.viewport.h - Self::TITLE_H).max(0.0));
                    ctx.state
                        .insert("__win_x".into(), TypedValue::Float(nx as f64));
                    ctx.state
                        .insert("__win_y".into(), TypedValue::Float(ny as f64));
                    ctx.dirty_layout = true;
                    return true;
                }
                if mode == "resize" {
                    let ow = ctx
                        .state
                        .get("win_orig_w")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(ctx.rect.w as f64) as f32;
                    let oh = ctx
                        .state
                        .get("win_orig_h")
                        .and_then(TypedValue::as_f64)
                        .unwrap_or(ctx.rect.h as f64) as f32;
                    let nw = (ow + (x - x0)).clamp(140.0, (ctx.viewport.w - ctx.rect.x).max(140.0));
                    let nh = (oh + (y - y0)).clamp(80.0, (ctx.viewport.h - ctx.rect.y).max(80.0));
                    ctx.state
                        .insert("__win_w".into(), TypedValue::Float(nw as f64));
                    ctx.state
                        .insert("__win_h".into(), TypedValue::Float(nh as f64));
                    ctx.dirty_layout = true;
                    return true;
                }
                false
            }
            "pointerup" if button != PointerButton::Left => false,
            "pointerup" => {
                ctx.request_capture = Some(false);
                if ctx.state.shift_remove("pending_close").is_some() {
                    ctx.propose_bind_write(TypedValue::Bool(false));
                    ctx.emitted_actions.push(ActionRef {
                        name: "window_close".into(),
                        args: vec![ctx.author_id.to_string()],
                    });
                    ctx.emit_node_action();
                    ctx.dirty_layout = true;
                    return true;
                }
                if ctx.state.shift_remove("win_drag_mode").is_some() {
                    ctx.dirty_paint = true;
                    return true;
                }
                false
            }
            "pointercancel" => {
                ctx.request_capture = Some(false);
                ctx.state.shift_remove("win_drag_mode");
                ctx.state.shift_remove("pending_close");
                false
            }
            _ => false,
        }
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
        let track_fill = match ctx.props.get("background") {
            Some(TypedValue::Color(c)) => PaintFill::Solid(*c),
            Some(TypedValue::Gradient(g)) => PaintFill::LinearGradient {
                rect: ctx.rect,
                gradient: g.clone(),
            },
            _ => PaintFill::Solid(pal.input_bg),
        };
        push_rect(
            out,
            ctx.rect,
            rad,
            Some(track_fill),
            Some(StrokeStyle {
                color: prop_color(ctx.props, "border")
                    .or_else(|| prop_color(ctx.props, "border_color"))
                    .unwrap_or(pal.border),
                width: 1.0,
            }),
            None,
        );
        let fw = ctx.rect.w * frac;
        if fw > 1.0 {
            // Explicit `bar_color` or `color` renders as a solid color (or explicit gradient);
            // default (unspecified) retains the theme accent gradient (`G-66`).
            let bar_fill = match ctx
                .props
                .get("bar_color")
                .or_else(|| ctx.props.get("color"))
            {
                Some(TypedValue::Color(c)) => PaintFill::Solid(*c),
                Some(TypedValue::Gradient(g)) => PaintFill::LinearGradient {
                    rect: ctx.rect,
                    gradient: g.clone(),
                },
                _ => PaintFill::LinearGradient {
                    rect: ctx.rect,
                    gradient: LinearGradient {
                        angle_deg: 0.0,
                        stops: vec![
                            GradientStop {
                                offset: 0.0,
                                color: pal.accent,
                            },
                            GradientStop {
                                offset: 1.0,
                                color: brighten(pal.accent, 24),
                            },
                        ],
                    },
                },
            };
            push_rect(
                out,
                Rect::new(ctx.rect.x, ctx.rect.y, fw, ctx.rect.h),
                rad,
                Some(bar_fill),
                None,
                None,
            );
        }
        // Optional label text rendered inside the progress bar (`G-66`)
        if let Some(lbl) = prop_str(ctx.props, "text").filter(|s| !s.is_empty()) {
            let size = prop_f32(ctx.props, "font").unwrap_or((ctx.rect.h * 0.62).clamp(10.0, 14.0));
            let weight = prop_f32(ctx.props, "weight").unwrap_or(600.0) as u16;
            let font_family = prop_str(ctx.props, "font_family").unwrap_or("sans");
            let text_col = prop_color(ctx.props, "text_color").unwrap_or(Color::WHITE);
            let align = match prop_str(ctx.props, "text_align") {
                Some("left") => TextAlign::Left,
                Some("right") => TextAlign::Right,
                _ => TextAlign::Center,
            };
            let tx = match align {
                TextAlign::Left => ctx.rect.x + 6.0,
                TextAlign::Right => ctx.rect.right() - 6.0,
                TextAlign::Center => ctx.rect.x + ctx.rect.w * 0.5,
            };
            push_text(
                out,
                lbl,
                tx,
                ctx.rect.y + ctx.rect.h * 0.5,
                size,
                weight,
                text_col,
                align,
                Some((ctx.rect.w - 8.0).max(12.0)),
                font_family,
            );
        }
    }
}

struct BadgeWidget;

impl WidgetPaintProvider for BadgeWidget {
    fn preferred_size(
        &self,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        self.preferred_size_measured(props, state, &FALLBACK_MEASURER)
    }

    fn preferred_size_measured(
        &self,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
        measurer: &dyn TextMeasurer,
    ) -> Option<(f32, f32)> {
        let lbl = prop_str(props, "text").unwrap_or("OK");
        let size = prop_f32(props, "font").unwrap_or(11.0);
        let tw = measurer
            .measure_text_weighted(lbl, "sans", size, 600, None)
            .0;
        Some(((tw + 16.0).max(28.0), 22.0))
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

impl ColorPickerWidget {
    fn rgb_to_hsv(c: Color) -> (f32, f32, f32) {
        let r = c.r as f32 / 255.0;
        let g = c.g as f32 / 255.0;
        let b = c.b as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let h = if d < 1e-5 {
            0.0
        } else if (max - r).abs() < 1e-5 {
            60.0 * (((g - b) / d).rem_euclid(6.0))
        } else if (max - g).abs() < 1e-5 {
            60.0 * (((b - r) / d) + 2.0)
        } else {
            60.0 * (((r - g) / d) + 4.0)
        };
        let s = if max < 1e-5 { 0.0 } else { d / max };
        (h, s, max)
    }

    fn hsv_to_rgb(h: f32, s: f32, v: f32, a: f32) -> Color {
        let h = h.rem_euclid(360.0);
        let s = s.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = v - c;
        let (r1, g1, b1) = if h < 60.0 {
            (c, x, 0.0)
        } else if h < 120.0 {
            (x, c, 0.0)
        } else if h < 180.0 {
            (0.0, c, x)
        } else if h < 240.0 {
            (0.0, x, c)
        } else if h < 300.0 {
            (x, 0.0, c)
        } else {
            (c, 0.0, x)
        };
        Color::rgba(
            ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            (a.clamp(0.0, 1.0) * 255.0).round().clamp(0.0, 255.0) as u8,
        )
    }

    fn current_color(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        fallback: Color,
    ) -> (Color, String) {
        let cur_hex = state
            .get("value")
            .or_else(|| props.get("value"))
            .and_then(|v| match v {
                TypedValue::String(s) => Some(s.clone()),
                TypedValue::Color(c) => Some(c.to_hex()),
                _ => None,
            })
            .unwrap_or_else(|| COLOR_SWATCHES[0].to_string());
        let col = Color::parse(&cur_hex).unwrap_or(fallback);
        (col, cur_hex)
    }

    fn popup_rect(
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Rect {
        let show_alpha = prop_bool(props, "show_alpha").unwrap_or(true);
        let pw = 224.0f32;
        let ph = if show_alpha { 216.0 } else { 190.0 };
        let vp_w = state
            .get("__viewport_w")
            .and_then(TypedValue::as_f64)
            .unwrap_or(1280.0) as f32;
        let vp_h = state
            .get("__viewport_h")
            .and_then(TypedValue::as_f64)
            .unwrap_or(720.0) as f32;
        let mut x = (rect.right() - pw).max(rect.x);
        if x + pw > vp_w - 6.0 {
            x = (vp_w - pw - 6.0).max(6.0);
        }
        let mut y = rect.bottom() + 4.0;
        if y + ph > vp_h - 6.0 {
            y = (rect.y - ph - 4.0).max(6.0);
        }
        Rect::new(x, y, pw, ph)
    }

    fn is_open(state: &IndexMap<String, TypedValue>) -> bool {
        matches!(state.get("open"), Some(TypedValue::Bool(true)))
    }

    fn hsva_from_state(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        fallback: Color,
    ) -> (f32, f32, f32, f32) {
        let (col, _) = Self::current_color(props, state, fallback);
        let (dh, ds, dv) = Self::rgb_to_hsv(col);
        let h = state
            .get("__h")
            .and_then(TypedValue::as_f64)
            .map(|v| v as f32)
            .unwrap_or(dh);
        let s = state
            .get("__s")
            .and_then(TypedValue::as_f64)
            .map(|v| v as f32)
            .unwrap_or(ds);
        let v = state
            .get("__v")
            .and_then(TypedValue::as_f64)
            .map(|v| v as f32)
            .unwrap_or(dv);
        let a = state
            .get("__a")
            .and_then(TypedValue::as_f64)
            .map(|v| v as f32)
            .unwrap_or(col.a as f32 / 255.0);
        (h, s, v, a)
    }

    fn apply_hsva(ctx: &mut WidgetEventCtx<'_>, h: f32, s: f32, v: f32, a: f32) {
        let h = h.clamp(0.0, 360.0);
        let s = s.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let a = a.clamp(0.0, 1.0);
        let col = Self::hsv_to_rgb(h, s, v, a);
        let hex = col.to_hex();
        ctx.state.insert("__h".into(), TypedValue::Float(h as f64));
        ctx.state.insert("__s".into(), TypedValue::Float(s as f64));
        ctx.state.insert("__v".into(), TypedValue::Float(v as f64));
        ctx.state.insert("__a".into(), TypedValue::Float(a as f64));
        ctx.state
            .insert("value".into(), TypedValue::String(hex.clone()));
        ctx.propose_bind_write(TypedValue::String(hex));
        ctx.emit_node_action();
        ctx.dirty_paint = true;
    }
}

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

    fn overlay_hit_shape(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Option<Shape> {
        if Self::is_open(state) {
            let p = Self::popup_rect(rect, props, state);
            Some(Shape::rect(p.x, p.y, p.w, p.h))
        } else {
            None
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
        let (cur_col, cur_hex) = Self::current_color(ctx.props, ctx.state, pal.accent);
        push_rect(
            out,
            ctx.rect,
            4.0,
            Some(PaintFill::Solid(pal.input_bg)),
            Some(StrokeStyle {
                color: if Self::is_open(ctx.state) {
                    pal.accent
                } else {
                    pal.border
                },
                width: 1.0,
            }),
            None,
        );
        let sw_size = (ctx.rect.h - 10.0).clamp(14.0, 22.0);
        let mut x = ctx.rect.x + 6.0;
        let max_sw_x = ctx.rect.right() - 88.0;
        for hex in COLOR_SWATCHES {
            if x + sw_size > max_sw_x {
                break;
            }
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
        // Right-side current color preview swatch + hex label (clicking opens RGBA/HSV popup — `N12`)
        push_rect(
            out,
            Rect::new(
                ctx.rect.right() - 82.0,
                ctx.rect.y + 5.0,
                16.0,
                ctx.rect.h - 10.0,
            ),
            3.0,
            Some(PaintFill::Solid(cur_col)),
            Some(StrokeStyle {
                color: pal.border_strong,
                width: 1.0,
            }),
            None,
        );
        push_text(
            out,
            cur_hex,
            ctx.rect.right() - 6.0,
            ctx.rect.y + ctx.rect.h * 0.5,
            10.5,
            500,
            pal.text_muted,
            TextAlign::Right,
            Some(62.0),
            "monospace",
        );
    }

    fn emit_overlay_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        if !Self::is_open(ctx.state) {
            return;
        }
        let pal = WidgetPalette::for_theme(ctx.theme);
        let show_alpha = prop_bool(ctx.props, "show_alpha").unwrap_or(true);
        let p = Self::popup_rect(ctx.rect, ctx.props, ctx.state);
        let (h, s, v, a) = Self::hsva_from_state(ctx.props, ctx.state, pal.accent);
        let cur = Self::hsv_to_rgb(h, s, v, a);

        push_rect(
            out,
            p,
            6.0,
            Some(PaintFill::Solid(pal.surface)),
            Some(StrokeStyle {
                color: pal.border_strong,
                width: 1.0,
            }),
            Some(DropShadow {
                blur: 14.0,
                color: Color::rgba(0, 0, 0, 150),
                offset_x: 0.0,
                offset_y: 4.0,
            }),
        );

        // 1. 2D Saturation-Value square rendered via `DisplayCmd::DrawMesh` (`N12` + `N13`)
        let sv = Rect::new(p.x + 10.0, p.y + 10.0, p.w - 20.0, 120.0);
        let hue_col = Self::hsv_to_rgb(h, 1.0, 1.0, 1.0);
        out.push(DisplayCmd::DrawMesh {
            vertices: vec![
                MeshVertex {
                    pos: [sv.x, sv.y],
                    uv: [0.0, 0.0],
                    color: Color::WHITE,
                },
                MeshVertex {
                    pos: [sv.right(), sv.y],
                    uv: [1.0, 0.0],
                    color: hue_col,
                },
                MeshVertex {
                    pos: [sv.right(), sv.bottom()],
                    uv: [1.0, 1.0],
                    color: Color::BLACK,
                },
                MeshVertex {
                    pos: [sv.x, sv.bottom()],
                    uv: [0.0, 1.0],
                    color: Color::BLACK,
                },
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            texture: None,
        });
        let sx = sv.x + s * sv.w;
        let sy = sv.y + (1.0 - v) * sv.h;
        out.push(DisplayCmd::DrawGeometry {
            shape: Shape::circle(sx, sy, 5.5),
            fill: Some(PaintFill::Solid(cur)),
            stroke: Some(StrokeStyle {
                color: Color::WHITE,
                width: 2.0,
            }),
            shadow: None,
            antialias: true,
        });

        // 2. Hue spectrum bar via `DisplayCmd::DrawMesh` (`N13`)
        let hue_bar = Rect::new(p.x + 10.0, sv.bottom() + 10.0, p.w - 20.0, 16.0);
        let stops = [
            Color::rgb(255, 0, 0),
            Color::rgb(255, 255, 0),
            Color::rgb(0, 255, 0),
            Color::rgb(0, 255, 255),
            Color::rgb(0, 0, 255),
            Color::rgb(255, 0, 255),
            Color::rgb(255, 0, 0),
        ];
        let mut h_verts = Vec::with_capacity(stops.len() * 2);
        let mut h_idx = Vec::with_capacity((stops.len() - 1) * 6);
        for (i, &c) in stops.iter().enumerate() {
            let x = hue_bar.x + (i as f32 / (stops.len() - 1) as f32) * hue_bar.w;
            h_verts.push(MeshVertex {
                pos: [x, hue_bar.y],
                uv: [0.0, 0.0],
                color: c,
            });
            h_verts.push(MeshVertex {
                pos: [x, hue_bar.bottom()],
                uv: [0.0, 1.0],
                color: c,
            });
            if i + 1 < stops.len() {
                let b = (i * 2) as u32;
                h_idx.extend_from_slice(&[b, b + 2, b + 3, b, b + 3, b + 1]);
            }
        }
        out.push(DisplayCmd::DrawMesh {
            vertices: h_verts,
            indices: h_idx,
            texture: None,
        });
        let hx = hue_bar.x + (h / 360.0).clamp(0.0, 1.0) * hue_bar.w;
        push_rect(
            out,
            Rect::new(hx - 3.0, hue_bar.y - 1.5, 6.0, hue_bar.h + 3.0),
            2.0,
            Some(PaintFill::Solid(Color::WHITE)),
            Some(StrokeStyle {
                color: Color::BLACK,
                width: 1.0,
            }),
            None,
        );

        // 3. Alpha bar (`show_alpha=true`)
        let mut readout_y = hue_bar.bottom() + 10.0;
        if show_alpha {
            let alpha_bar = Rect::new(p.x + 10.0, hue_bar.bottom() + 10.0, p.w - 20.0, 16.0);
            push_rect(
                out,
                alpha_bar,
                2.0,
                Some(PaintFill::Solid(Color::rgb(68, 72, 82))),
                None,
                None,
            );
            let opaque = Color::rgba(cur.r, cur.g, cur.b, 255);
            let transp = Color::rgba(cur.r, cur.g, cur.b, 0);
            out.push(DisplayCmd::DrawMesh {
                vertices: vec![
                    MeshVertex {
                        pos: [alpha_bar.x, alpha_bar.y],
                        uv: [0.0, 0.0],
                        color: transp,
                    },
                    MeshVertex {
                        pos: [alpha_bar.right(), alpha_bar.y],
                        uv: [1.0, 0.0],
                        color: opaque,
                    },
                    MeshVertex {
                        pos: [alpha_bar.right(), alpha_bar.bottom()],
                        uv: [1.0, 1.0],
                        color: opaque,
                    },
                    MeshVertex {
                        pos: [alpha_bar.x, alpha_bar.bottom()],
                        uv: [0.0, 1.0],
                        color: transp,
                    },
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
                texture: None,
            });
            let ax = alpha_bar.x + a.clamp(0.0, 1.0) * alpha_bar.w;
            push_rect(
                out,
                Rect::new(ax - 3.0, alpha_bar.y - 1.5, 6.0, alpha_bar.h + 3.0),
                2.0,
                Some(PaintFill::Solid(Color::WHITE)),
                Some(StrokeStyle {
                    color: Color::BLACK,
                    width: 1.0,
                }),
                None,
            );
            readout_y = alpha_bar.bottom() + 10.0;
        }

        // 4. Live RGBA & Hex readout
        let rgba_txt = format!(
            "RGBA({},{},{},{})  {}",
            cur.r,
            cur.g,
            cur.b,
            cur.a,
            cur.to_hex()
        );
        push_text(
            out,
            rgba_txt,
            p.x + 10.0,
            readout_y + 10.0,
            10.5,
            500,
            pal.text,
            TextAlign::Left,
            Some(p.w - 20.0),
            "monospace",
        );
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        if button != PointerButton::Left {
            return false;
        }
        let pal = WidgetPalette::for_theme("Studio");
        let open = Self::is_open(ctx.state);
        if open {
            let p = Self::popup_rect(ctx.rect, ctx.props, ctx.state);
            let show_alpha = prop_bool(ctx.props, "show_alpha").unwrap_or(true);
            let sv = Rect::new(p.x + 10.0, p.y + 10.0, p.w - 20.0, 120.0);
            let hue_bar = Rect::new(p.x + 10.0, sv.bottom() + 10.0, p.w - 20.0, 16.0);
            let alpha_bar = Rect::new(p.x + 10.0, hue_bar.bottom() + 10.0, p.w - 20.0, 16.0);
            let drag_mode = ctx
                .state
                .get("__cp_drag")
                .and_then(TypedValue::as_str)
                .map(str::to_string);

            if kind == "pointerdown" && p.contains(x, y) {
                let mode = if sv.contains(x, y) {
                    "sv"
                } else if hue_bar.contains(x, y) {
                    "hue"
                } else if show_alpha && alpha_bar.contains(x, y) {
                    "alpha"
                } else {
                    ""
                };
                if !mode.is_empty() {
                    ctx.state
                        .insert("__cp_drag".into(), TypedValue::String(mode.into()));
                    ctx.request_capture = Some(true);
                    let (mut h, mut s, mut v, mut a) =
                        Self::hsva_from_state(ctx.props, ctx.state, pal.accent);
                    match mode {
                        "sv" => {
                            s = ((x - sv.x) / sv.w.max(1.0)).clamp(0.0, 1.0);
                            v = (1.0 - (y - sv.y) / sv.h.max(1.0)).clamp(0.0, 1.0);
                        }
                        "hue" => {
                            h = (((x - hue_bar.x) / hue_bar.w.max(1.0)).clamp(0.0, 1.0)) * 360.0;
                        }
                        "alpha" => {
                            a = ((x - alpha_bar.x) / alpha_bar.w.max(1.0)).clamp(0.0, 1.0);
                        }
                        _ => {}
                    }
                    Self::apply_hsva(ctx, h, s, v, a);
                }
                return true;
            }
            if kind == "pointermove" {
                if let Some(mode) = drag_mode {
                    let (mut h, mut s, mut v, mut a) =
                        Self::hsva_from_state(ctx.props, ctx.state, pal.accent);
                    match mode.as_str() {
                        "sv" => {
                            s = ((x - sv.x) / sv.w.max(1.0)).clamp(0.0, 1.0);
                            v = (1.0 - (y - sv.y) / sv.h.max(1.0)).clamp(0.0, 1.0);
                        }
                        "hue" => {
                            h = (((x - hue_bar.x) / hue_bar.w.max(1.0)).clamp(0.0, 1.0)) * 360.0;
                        }
                        "alpha" => {
                            a = ((x - alpha_bar.x) / alpha_bar.w.max(1.0)).clamp(0.0, 1.0);
                        }
                        _ => {}
                    }
                    Self::apply_hsva(ctx, h, s, v, a);
                    return true;
                }
            }
            if kind == "pointerup" && drag_mode.is_some() {
                ctx.state.shift_remove("__cp_drag");
                ctx.request_capture = Some(false);
                return true;
            }
        }

        if kind == "pointerup" && ctx.press_matched && ctx.rect.contains(x, y) {
            // Clicking right-hand preview/hex toggles RGBA/HSV popup (`N12`)
            if x >= ctx.rect.right() - 86.0 {
                let next_open = !open;
                ctx.state.insert("open".into(), TypedValue::Bool(next_open));
                if next_open {
                    let (col, _) = Self::current_color(ctx.props, ctx.state, pal.accent);
                    let (h, s, v) = Self::rgb_to_hsv(col);
                    ctx.state.insert("__h".into(), TypedValue::Float(h as f64));
                    ctx.state.insert("__s".into(), TypedValue::Float(s as f64));
                    ctx.state.insert("__v".into(), TypedValue::Float(v as f64));
                    ctx.state
                        .insert("__a".into(), TypedValue::Float(col.a as f64 / 255.0));
                }
                ctx.dirty_paint = true;
                return true;
            }
            let sw_size = (ctx.rect.h - 10.0).clamp(14.0, 22.0);
            let idx = (((x - ctx.rect.x - 6.0).max(0.0)) / (sw_size + 4.0)).floor() as usize;
            if let Some(&hex) = COLOR_SWATCHES.get(idx) {
                let c = Color::parse(hex).unwrap_or(pal.accent);
                let (h, s, v) = Self::rgb_to_hsv(c);
                ctx.state.insert("__h".into(), TypedValue::Float(h as f64));
                ctx.state.insert("__s".into(), TypedValue::Float(s as f64));
                ctx.state.insert("__v".into(), TypedValue::Float(v as f64));
                ctx.state.insert("__a".into(), TypedValue::Float(1.0));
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

// ============================================================================
// 23. NumberInput (Drag-to-Scrub + Inline Text Edit + Mixed "—" + Single Commit, `C4`, `G-44`)
// ============================================================================

struct NumberInputWidget;

/// What a `NumberInput` remembers while it is dragged.
const NUMBER_DRAG: [&str; 5] = [
    "__dragging",
    "__drag_moved",
    "__drag_x",
    "__drag_raw",
    "drag_value",
];

impl NumberInputWidget {
    /// The bound value, except while it is dragged (as in `Slider`, `G-75`): the host may change it,
    /// or refuse a change, at any time (`G-135`).
    fn value_of(props: &IndexMap<String, TypedValue>, state: &IndexMap<String, TypedValue>) -> f64 {
        let dragged = state.get("drag_value");
        (dragged.or_else(|| state.get("value")))
            .and_then(TypedValue::as_f64)
            .or_else(|| props.get("value").and_then(TypedValue::as_f64))
            .unwrap_or(0.0)
    }

    fn number(props: &IndexMap<String, TypedValue>, key: &str) -> Option<f64> {
        props.get(key).and_then(TypedValue::as_f64)
    }

    fn limit(props: &IndexMap<String, TypedValue>, mut v: f64) -> f64 {
        if let Some(min) = Self::number(props, "min").filter(|min| v < *min) {
            v = min;
        }
        if let Some(max) = Self::number(props, "max").filter(|max| v > *max) {
            v = max;
        }
        v
    }

    fn step(props: &IndexMap<String, TypedValue>) -> Option<f64> {
        Self::number(props, "step").filter(|step| *step > 0.0)
    }

    fn clamp_and_snap(props: &IndexMap<String, TypedValue>, mut v: f64) -> f64 {
        if let Some(step) = Self::step(props) {
            v = (v / step).round() * step;
        }
        v = Self::limit(props, v);
        if v.is_finite() {
            v
        } else {
            0.0
        }
    }

    /// A value that was not typed: without a `step` it is what the field shows of it.
    fn nudged(props: &IndexMap<String, TypedValue>, v: f64) -> f64 {
        let shown = match Self::step(props) {
            Some(_) => v,
            None => Self::format_value(props, v).parse().unwrap_or(v),
        };
        Self::clamp_and_snap(props, shown)
    }

    fn format_value(props: &IndexMap<String, TypedValue>, val: f64) -> String {
        let prec = Self::number(props, "precision")
            .map(|p| (p.max(0.0) as usize).min(6))
            .unwrap_or(2);
        format!("{val:.prec$}")
    }

    fn is_set(state: &IndexMap<String, TypedValue>, key: &str) -> bool {
        state.get(key) == Some(&TypedValue::Bool(true))
    }

    fn is_editing(state: &IndexMap<String, TypedValue>) -> bool {
        Self::is_set(state, "editing")
    }

    fn emit_commit(ctx: &mut WidgetEventCtx<'_>, final_val: f64) {
        let commit_name = prop_str(ctx.props, "commit_action")
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(name) = commit_name {
            ctx.emitted_actions.push(ActionRef {
                name,
                args: vec![format!("{final_val}")],
            });
        } else if let Some(act) = ctx.action {
            let mut a = act.clone();
            if a.args.is_empty() {
                a.args.push(format!("{final_val}"));
            }
            ctx.emitted_actions.push(a);
        } else {
            ctx.emitted_actions.push(ActionRef {
                name: "number_commit".into(),
                args: vec![ctx.author_id.to_string(), format!("{final_val}")],
            });
        }
    }

    /// Write `v`. Only a field without a binding keeps it itself.
    fn write(ctx: &mut WidgetEventCtx<'_>, v: f64) {
        if ctx.bind_path.is_none() {
            ctx.state.insert("value".into(), TypedValue::Float(v));
        } else {
            ctx.state.shift_remove("value");
        }
        ctx.propose_bind_write(TypedValue::Float(v));
        ctx.dirty_paint = true;
    }

    fn prefix_width(props: &IndexMap<String, TypedValue>) -> Option<f32> {
        let prefix = prop_str(props, "prefix").filter(|p| !p.is_empty())?;
        Some((prefix.chars().count() as f32 * 8.0 + 10.0).clamp(18.0, 36.0))
    }

    fn font_size(props: &IndexMap<String, TypedValue>) -> f32 {
        prop_f32(props, "font").unwrap_or(12.5)
    }

    /// The text field in `rect`, behind the prefix, and its properties: editing is that of `Input`.
    fn editor(
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
    ) -> (Rect, IndexMap<String, TypedValue>) {
        let prefix = Self::prefix_width(props).map_or(0.0, |w| w - 1.0);
        let rect = Rect::new(rect.x + prefix, rect.y, (rect.w - prefix).max(1.0), rect.h);
        let mut own = IndexMap::new();
        own.insert(
            "font_family".to_string(),
            TypedValue::String("monospace".into()),
        );
        let size = TypedValue::Float(Self::font_size(props) as f64);
        own.insert("font".to_string(), size);
        if let Some(color) = props.get("color") {
            own.insert("color".to_string(), color.clone());
        }
        (rect, own)
    }

    fn numeric(text: &str) -> String {
        let fits = |c: &char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E');
        text.chars().filter(fits).collect()
    }

    /// Let `run` edit the text of the field.
    fn edit(
        ctx: &mut WidgetEventCtx<'_>,
        run: impl FnOnce(&mut WidgetEventCtx<'_>) -> bool,
    ) -> bool {
        let (rect, props) = Self::editor(ctx.rect, ctx.props);
        let clipboard = Self::numeric(ctx.clipboard_text);
        let mut inner = WidgetEventCtx {
            author_id: ctx.author_id,
            kind: ctx.kind,
            rect,
            parent_rect: ctx.parent_rect,
            props: &props,
            state: &mut *ctx.state,
            hovered: ctx.hovered,
            pressed: ctx.pressed,
            focused: ctx.focused,
            disabled: ctx.disabled,
            press_matched: ctx.press_matched,
            modifiers: ctx.modifiers,
            viewport: ctx.viewport,
            bind_path: None,
            action: None,
            clipboard_text: &clipboard,
            text_measurer: ctx.text_measurer,
            active_drag: ctx.active_drag,
            emitted_actions: Vec::new(),
            write_proposals: Vec::new(),
            request_capture: None,
            clipboard_write: None,
            request_file_dialog: None,
            start_drag: None,
            open_context_menu: None,
            dirty_layout: false,
            dirty_paint: false,
        };
        let handled = run(&mut inner);
        let (capture, copied) = (inner.request_capture, inner.clipboard_write.take());
        let paint = inner.dirty_paint;
        ctx.request_capture = capture.or(ctx.request_capture);
        ctx.clipboard_write = copied.or(ctx.clipboard_write.take());
        ctx.dirty_paint |= paint;
        handled
    }

    fn select_all(state: &mut IndexMap<String, TypedValue>) {
        let len = state.get("text").and_then(TypedValue::as_str);
        let len = len.map_or(0, str::len);
        state.insert("sel_anchor".into(), TypedValue::Int(0));
        state.insert("caret".into(), TypedValue::Int(len as i64));
    }

    /// Turn the field into a text field with all of its text selected.
    fn start_edit(ctx: &mut WidgetEventCtx<'_>) {
        Self::forget_edit(ctx.state);
        let text = if prop_bool(ctx.props, "mixed").unwrap_or(false) {
            String::new()
        } else {
            Self::format_value(ctx.props, Self::value_of(ctx.props, ctx.state))
        };
        ctx.state
            .insert("edit_from".into(), TypedValue::String(text.clone()));
        ctx.state.insert("text".into(), TypedValue::String(text));
        ctx.state.insert("editing".into(), TypedValue::Bool(true));
        Self::select_all(ctx.state);
        ctx.dirty_paint = true;
    }

    fn forget_edit(state: &mut IndexMap<String, TypedValue>) {
        InputWidget.reset_edit_state(&IndexMap::new(), state);
        for key in ["editing", "edit_from", "text", "__last_prop"] {
            state.shift_remove(key);
        }
    }

    /// Stop editing the text. The value is written when `commit` is set and the text is another
    /// number now: the text alone does not have all digits of the value it stands for.
    fn end_edit(ctx: &mut WidgetEventCtx<'_>, commit: bool) {
        if !Self::is_editing(ctx.state) {
            return;
        }
        let text = |key: &str| ctx.state.get(key).and_then(TypedValue::as_str);
        let typed = text("text").filter(|typed| commit && Some(*typed) != text("edit_from"));
        let typed = typed.and_then(|typed| typed.trim().parse::<f64>().ok());
        Self::forget_edit(ctx.state);
        if let Some(v) = typed.filter(|v| v.is_finite()) {
            let v = Self::clamp_and_snap(ctx.props, v);
            Self::write(ctx, v);
            Self::emit_commit(ctx, v);
        }
        ctx.dirty_paint = true;
    }

    fn drag_to(ctx: &mut WidgetEventCtx<'_>, x: f64) {
        let number = |key: &str| ctx.state.get(key).and_then(TypedValue::as_f64);
        let (last, raw) = (number("__drag_x"), number("__drag_raw"));
        let (Some(last), Some(raw)) = (last, raw) else {
            return;
        };
        if !Self::is_set(ctx.state, "__drag_moved") {
            if (x - last).abs() <= 3.0 {
                return;
            }
            ctx.state
                .insert("__drag_moved".into(), TypedValue::Bool(true));
        }
        let scale = if ctx.modifiers.shift {
            0.1
        } else if ctx.modifiers.ctrl {
            10.0
        } else {
            1.0
        };
        let speed = Self::number(ctx.props, "speed").unwrap_or(0.1);
        // Each move by the keys held now: pressing one does not make the value jump.
        let raw = Self::limit(ctx.props, raw + (x - last) * speed * scale);
        let next = Self::nudged(ctx.props, raw);
        for (key, value) in [("__drag_x", x), ("__drag_raw", raw), ("drag_value", next)] {
            ctx.state.insert(key.into(), TypedValue::Float(value));
        }
        // Live preview: the action comes once, with the release (`C4`, `G-44`).
        ctx.propose_bind_write(TypedValue::Float(next));
        ctx.dirty_paint = true;
    }

    fn end_drag(state: &mut IndexMap<String, TypedValue>) {
        for key in NUMBER_DRAG {
            state.shift_remove(key);
        }
    }
}

impl WidgetPaintProvider for NumberInputWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((104.0, 26.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("spin_button")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        if Self::is_editing(state) {
            Some("text")
        } else {
            Some("ew-resize")
        }
    }

    fn ime_cursor_area_composing(
        &self,
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        measurer: &dyn TextMeasurer,
        preedit: &str,
    ) -> Option<Rect> {
        if !Self::is_editing(state) {
            return None;
        }
        let (rect, props) = Self::editor(rect, props);
        InputWidget.ime_cursor_area_composing(rect, &props, state, measurer, preedit)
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
            kind: "NumberInput",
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
        let editing = Self::is_editing(ctx.state);
        let dragging = Self::is_set(ctx.state, "__dragging");
        let mixed = prop_bool(ctx.props, "mixed").unwrap_or(false) && !dragging;
        let unit = prop_str(ctx.props, "unit").unwrap_or("");
        let radius = prop_f32(ctx.props, "radius").unwrap_or(4.0);

        push_rect(
            out,
            ctx.rect,
            radius,
            Some(PaintFill::Solid(if ctx.disabled {
                brighten(pal.input_bg, -6)
            } else if ctx.hovered || dragging {
                brighten(pal.input_bg, 8)
            } else {
                pal.input_bg
            })),
            Some(StrokeStyle {
                color: if editing || dragging || ctx.focus_visible {
                    pal.accent_hover
                } else if ctx.hovered {
                    pal.border_strong
                } else {
                    pal.border
                },
                width: if editing || dragging { 1.5 } else { 1.0 },
            }),
            None,
        );

        let mut text_left = ctx.rect.x + 8.0;
        if let Some(pw) = Self::prefix_width(ctx.props) {
            let prefix = prop_str(ctx.props, "prefix").unwrap_or("");
            let p_col = match prefix {
                "X" | "R" => Color::rgb(218, 78, 78),
                "Y" | "G" => Color::rgb(78, 186, 98),
                "Z" | "B" => Color::rgb(74, 146, 232),
                _ => pal.surface_alt,
            };
            push_rect(
                out,
                Rect::new(ctx.rect.x + 1.0, ctx.rect.y + 1.0, pw, ctx.rect.h - 2.0),
                radius.min(3.0),
                Some(PaintFill::Solid(p_col)),
                None,
                None,
            );
            push_text(
                out,
                prefix,
                ctx.rect.x + 1.0 + pw * 0.5,
                ctx.rect.y + ctx.rect.h * 0.5,
                11.0,
                700,
                Color::WHITE,
                TextAlign::Center,
                Some(pw),
                "sans",
            );
            text_left = ctx.rect.x + pw + 7.0;
        }

        if editing {
            let (rect, props) = Self::editor(ctx.rect, ctx.props);
            let field = WidgetPaintCtx {
                rect,
                props: &props,
                ..*ctx
            };
            InputWidget::paint_text(&field, out);
            return;
        }
        let val = Self::value_of(ctx.props, ctx.state);
        let display = if mixed {
            "—".to_string()
        } else if unit.is_empty() {
            Self::format_value(ctx.props, val)
        } else {
            format!("{} {unit}", Self::format_value(ctx.props, val))
        };
        let fg = if ctx.disabled {
            pal.text_muted
        } else {
            prop_color(ctx.props, "color").unwrap_or(pal.text)
        };
        push_text(
            out,
            display.as_str(),
            text_left,
            ctx.rect.y + ctx.rect.h * 0.5,
            Self::font_size(ctx.props),
            500,
            fg,
            TextAlign::Left,
            Some((ctx.rect.right() - text_left - 6.0).max(12.0)),
            "monospace",
        );
    }

    fn on_pointer_event(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        self.on_pointer_event_with_preedit(ctx, "", kind, button, x, y)
    }

    fn on_pointer_event_with_preedit(
        &self,
        ctx: &mut WidgetEventCtx<'_>,
        preedit: &str,
        kind: &str,
        button: PointerButton,
        x: f32,
        y: f32,
    ) -> bool {
        let left = button == PointerButton::Left;
        let dragging = Self::is_set(ctx.state, "__dragging");
        match kind {
            "pointerdown" if left && !Self::is_editing(ctx.state) => {
                let cur = Self::value_of(ctx.props, ctx.state);
                ctx.state
                    .insert("__dragging".into(), TypedValue::Bool(true));
                ctx.state
                    .insert("__drag_x".into(), TypedValue::Float(x as f64));
                ctx.state
                    .insert("__drag_raw".into(), TypedValue::Float(cur));
                ctx.request_capture = Some(true);
                ctx.dirty_paint = true;
                true
            }
            "pointermove" if dragging => {
                Self::drag_to(ctx, x as f64);
                true
            }
            "pointerup" if left && dragging => {
                let moved = Self::is_set(ctx.state, "__drag_moved");
                let value = Self::value_of(ctx.props, ctx.state);
                Self::end_drag(ctx.state);
                ctx.request_capture = Some(false);
                if moved {
                    if ctx.bind_path.is_none() {
                        ctx.state.insert("value".into(), TypedValue::Float(value));
                    }
                    Self::emit_commit(ctx, value);
                } else if ctx.press_matched {
                    Self::start_edit(ctx);
                }
                ctx.dirty_paint = true;
                true
            }
            "pointercancel" if dragging => {
                Self::end_drag(ctx.state);
                ctx.request_capture = Some(false);
                ctx.dirty_paint = true;
                true
            }
            "doubleclick" if left => {
                if Self::is_editing(ctx.state) {
                    Self::select_all(ctx.state);
                    ctx.dirty_paint = true;
                } else {
                    Self::start_edit(ctx);
                }
                true
            }
            _ if Self::is_editing(ctx.state) => Self::edit(ctx, |ctx| {
                InputWidget.on_pointer_event_with_preedit(ctx, preedit, kind, button, x, y)
            }),
            _ => false,
        }
    }

    fn owns_left_drag(&self) -> bool {
        true
    }

    fn reset_edit_state(
        &self,
        _props: &IndexMap<String, TypedValue>,
        state: &mut IndexMap<String, TypedValue>,
    ) {
        Self::forget_edit(state);
    }

    fn on_focus_lost(&self, ctx: &mut WidgetEventCtx<'_>) {
        Self::end_edit(ctx, !ctx.disabled);
    }

    fn on_text_input(&self, ctx: &mut WidgetEventCtx<'_>, text: &str) -> bool {
        let text = Self::numeric(text);
        if !Self::is_editing(ctx.state) {
            if text.is_empty() {
                return false;
            }
            // Typing replaces the value.
            Self::start_edit(ctx);
        }
        Self::edit(ctx, |ctx| InputWidget.on_text_input(ctx, &text))
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        let name = key.key.as_str();
        if Self::is_editing(ctx.state) {
            return match name {
                "Enter" => {
                    Self::end_edit(ctx, true);
                    true
                }
                "Escape" => {
                    Self::end_edit(ctx, false);
                    true
                }
                "Backspace" | "Delete" | "ArrowLeft" | "ArrowRight" | "Home" | "End" => {
                    Self::edit(ctx, |ctx| InputWidget.on_key(ctx, key))
                }
                _ if key.modifiers.ctrl => Self::edit(ctx, |ctx| InputWidget.on_key(ctx, key)),
                _ => match &key.text {
                    Some(text) => self.on_text_input(ctx, text),
                    None => false,
                },
            };
        }
        match name {
            "Enter" => {
                Self::start_edit(ctx);
                true
            }
            "ArrowUp" | "ArrowRight" | "ArrowDown" | "ArrowLeft" => {
                let up = matches!(name, "ArrowUp" | "ArrowRight");
                let step = Self::step(ctx.props)
                    .or_else(|| Self::number(ctx.props, "speed"))
                    .unwrap_or(1.0);
                let cur = Self::value_of(ctx.props, ctx.state);
                let next = Self::nudged(ctx.props, if up { cur + step } else { cur - step });
                Self::write(ctx, next);
                Self::emit_commit(ctx, next);
                true
            }
            _ => false,
        }
    }
}

// ============================================================================
// 24. Collapsible Section (`C8`, `G-48`)
// ============================================================================

struct CollapsibleWidget;

impl CollapsibleWidget {
    const HEADER_H: f32 = 28.0;

    fn is_collapsed(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> bool {
        state
            .get("collapsed")
            .and_then(TypedValue::as_bool)
            .or_else(|| prop_bool(props, "collapsed"))
            .unwrap_or(false)
    }
}

impl WidgetPaintProvider for CollapsibleWidget {
    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("group")
    }

    fn cursor_icon(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<&'static str> {
        Some("pointer")
    }

    fn layout_children_override(
        &self,
        _rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        child_ids: &[String],
    ) -> Option<IndexMap<String, Option<Rect>>> {
        if Self::is_collapsed(props, state) {
            let mut hidden = IndexMap::with_capacity(child_ids.len());
            for cid in child_ids {
                hidden.insert(cid.clone(), None);
            }
            Some(hidden)
        } else {
            None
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
            kind: "Collapsible",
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
        let collapsed = Self::is_collapsed(ctx.props, ctx.state);
        let title = prop_label(ctx.props);
        let radius = prop_f32(ctx.props, "radius").unwrap_or(5.0);
        let bg = prop_color(ctx.props, "background").unwrap_or(pal.surface);
        let hdr = Rect::new(ctx.rect.x, ctx.rect.y, ctx.rect.w, Self::HEADER_H);

        push_rect(
            out,
            ctx.rect,
            radius,
            Some(PaintFill::Solid(bg)),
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
        push_rect(
            out,
            hdr,
            radius,
            Some(PaintFill::Solid(if ctx.hovered {
                pal.surface_hover
            } else {
                pal.surface_alt
            })),
            None,
            None,
        );
        let glyph = if collapsed { "▸" } else { "▾" };
        push_text(
            out,
            glyph,
            hdr.x + 10.0,
            hdr.y + hdr.h * 0.5,
            12.0,
            700,
            pal.text_muted,
            TextAlign::Left,
            Some(16.0),
            "sans",
        );
        push_text(
            out,
            title,
            hdr.x + 26.0,
            hdr.y + hdr.h * 0.5,
            12.5,
            600,
            prop_color(ctx.props, "color").unwrap_or(pal.text),
            TextAlign::Left,
            Some((hdr.w - 34.0).max(16.0)),
            "sans",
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
        if button == PointerButton::Left
            && kind == "pointerup"
            && ctx.press_matched
            && y <= ctx.rect.y + Self::HEADER_H + 2.0
        {
            let next = !Self::is_collapsed(ctx.props, ctx.state);
            ctx.state.insert("collapsed".into(), TypedValue::Bool(next));
            ctx.propose_bind_write(TypedValue::Bool(next));
            ctx.emit_node_action();
            ctx.dirty_layout = true;
            ctx.dirty_paint = true;
            return true;
        }
        button == PointerButton::Left
            && kind == "pointerdown"
            && y <= ctx.rect.y + Self::HEADER_H + 2.0
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        if matches!(key.key.as_str(), "Enter" | "Space") {
            let next = !Self::is_collapsed(ctx.props, ctx.state);
            ctx.state.insert("collapsed".into(), TypedValue::Bool(next));
            ctx.propose_bind_write(TypedValue::Bool(next));
            ctx.emit_node_action();
            ctx.dirty_layout = true;
            ctx.dirty_paint = true;
            return true;
        }
        false
    }
}

// ============================================================================
// 25. Spinner (`N12`) & Link (`N12`)
// ============================================================================

struct SpinnerWidget;

impl WidgetPaintProvider for SpinnerWidget {
    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((24.0, 24.0))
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
            kind: "Spinner",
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
        let cx = ctx.rect.x + ctx.rect.w * 0.5;
        let cy = ctx.rect.y + ctx.rect.h * 0.5;
        let r = (ctx.rect.w.min(ctx.rect.h) * 0.5 - 3.0).max(4.0);
        let sw = prop_f32(ctx.props, "stroke_width").unwrap_or((r * 0.28).clamp(2.0, 4.0));
        let col = prop_color(ctx.props, "color").unwrap_or(pal.accent);
        out.push(DisplayCmd::DrawGeometry {
            shape: Shape::circle(cx, cy, r),
            fill: None,
            stroke: Some(StrokeStyle {
                color: with_alpha(pal.border_strong, 110),
                width: sw,
            }),
            shadow: None,
            antialias: true,
        });
        let start_deg = (ctx.elapsed_time_s * 300.0) % 360.0;
        out.push(DisplayCmd::DrawArc {
            cx,
            cy,
            r,
            start_deg,
            end_deg: start_deg + 110.0,
            stroke: StrokeStyle {
                color: col,
                width: sw,
            },
        });
    }
}

struct LinkWidget;

impl WidgetPaintProvider for LinkWidget {
    fn preferred_size(
        &self,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        self.preferred_size_measured(props, state, &FALLBACK_MEASURER)
    }

    fn preferred_size_measured(
        &self,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
        measurer: &dyn TextMeasurer,
    ) -> Option<(f32, f32)> {
        let label = prop_label(props);
        let size = prop_f32(props, "font").unwrap_or(13.0);
        let tw = measurer
            .measure_text_weighted(label, "sans", size, 500, None)
            .0;
        Some(((tw + 4.0).max(20.0), (size * 1.5).max(20.0)))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("link")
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
            kind: "Link",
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
        let label = prop_label(ctx.props);
        let size = prop_f32(ctx.props, "font").unwrap_or(13.0);
        let col = if ctx.disabled {
            pal.text_muted
        } else if ctx.hovered || ctx.pressed {
            pal.accent_hover
        } else {
            prop_color(ctx.props, "color").unwrap_or(pal.accent)
        };
        let cy = ctx.rect.y + ctx.rect.h * 0.5;
        let tw = ctx
            .text_measurer
            .measure_text(label, "sans", size, None)
            .0
            .min(ctx.rect.w);
        push_text(
            out,
            label,
            ctx.rect.x,
            cy,
            size,
            500,
            col,
            TextAlign::Left,
            Some(ctx.rect.w),
            "sans",
        );
        out.push(DisplayCmd::DrawLine {
            x1: ctx.rect.x,
            y1: cy + size * 0.56,
            x2: ctx.rect.x + tw,
            y2: cy + size * 0.56,
            stroke: StrokeStyle {
                color: col,
                width: if ctx.hovered { 1.4 } else { 1.0 },
            },
        });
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
            ctx.emit_node_action();
            ctx.dirty_paint = true;
            return true;
        }
        button == PointerButton::Left && kind == "pointerdown"
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        if matches!(key.key.as_str(), "Enter" | "Space") {
            ctx.emit_node_action();
            ctx.dirty_paint = true;
            return true;
        }
        false
    }
}

// ============================================================================
// 26. Image (Non-interactive Texture Display — G-80)
// ============================================================================

struct ImageWidget;

impl ImageWidget {
    fn resolve_texture_id(props: &IndexMap<String, TypedValue>) -> Option<u32> {
        prop_u32(props, "texture")
            .or_else(|| prop_u32(props, "icon_texture"))
            .or_else(|| prop_u32(props, "image"))
            .or_else(|| prop_u32(props, "src"))
            .or_else(|| {
                prop_str(props, "image")
                    .or_else(|| prop_str(props, "src"))
                    .and_then(|s| {
                        s.strip_prefix("tex:")
                            .unwrap_or(s)
                            .trim()
                            .parse::<u32>()
                            .ok()
                    })
                    .filter(|&id| id > 0)
            })
    }
}

impl WidgetPaintProvider for ImageWidget {
    fn preferred_size(
        &self,
        props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        let sz = prop_f32(props, "icon_size").unwrap_or(24.0).max(8.0);
        Some((sz, sz))
    }

    fn is_focusable(&self) -> bool {
        false
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("image")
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
            kind: "Image",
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
        self.emit_display_cmds_with_textures(ctx, &EMPTY_TEXTURE_SIZES, out);
    }

    fn emit_display_cmds_with_textures(
        &self,
        ctx: &WidgetPaintCtx<'_>,
        texture_sizes: &IndexMap<u32, (u32, u32)>,
        out: &mut Vec<DisplayCmd>,
    ) {
        if !ctx.rect.is_positive() {
            return;
        }
        let Some(tex_id) = Self::resolve_texture_id(ctx.props) else {
            return;
        };
        let src_rect = parse_uv_value(
            ctx.props
                .get("uv")
                .or_else(|| ctx.props.get("src_rect"))
                .or_else(|| ctx.props.get("icon_uv")),
        );
        let tint = prop_color(ctx.props, "tint")
            .or_else(|| prop_color(ctx.props, "icon_tint"))
            .unwrap_or(if ctx.disabled {
                with_alpha(Color::WHITE, 130)
            } else {
                Color::WHITE
            });
        let radius = prop_f32(ctx.props, "radius").unwrap_or(0.0).max(0.0);
        let is_normalized_uv = src_rect.x >= 0.0
            && src_rect.y >= 0.0
            && src_rect.right() <= 1.0001
            && src_rect.bottom() <= 1.0001;
        let tex_dims = texture_sizes.get(&tex_id).copied().or_else(|| {
            let tw = prop_f32(ctx.props, "texture_width")?;
            let th = prop_f32(ctx.props, "texture_height")?;
            (tw > 0.0 && th > 0.0).then_some((tw.round() as u32, th.round() as u32))
        });
        let (effective_src_rect, effective_is_norm, src_tw, src_th) = if is_normalized_uv {
            if let Some((tw, th)) = tex_dims {
                let stw = src_rect.w * tw as f32;
                let sth = src_rect.h * th as f32;
                // Both GPU and CPU renderers treat `[0, 1]` rects as normalized UVs ONLY when
                // `tw > 1 && th > 1`. For 1-texel-wide or 1-texel-tall strips (e.g. `1x64`),
                // convert explicitly to texel coordinates so fitting and sampling agree.
                if (tw == 1 && th > 1) || (th == 1 && tw > 1) {
                    (
                        Rect::new(src_rect.x * tw as f32, src_rect.y * th as f32, stw, sth),
                        false,
                        stw,
                        sth,
                    )
                } else {
                    (src_rect, true, stw, sth)
                }
            } else {
                (src_rect, true, src_rect.w, src_rect.h)
            }
        } else {
            (src_rect, false, src_rect.w, src_rect.h)
        };
        let (final_src_rect, dst_rect, clip_to_box) = match prop_str(ctx.props, "fit") {
            Some("contain")
                if effective_src_rect.is_positive()
                    && src_tw > 0.0
                    && src_th > 0.0
                    && ctx.rect.w > 0.0
                    && ctx.rect.h > 0.0 =>
            {
                let aspect = src_tw / src_th;
                let box_aspect = ctx.rect.w / ctx.rect.h;
                let dst = if box_aspect > aspect {
                    let w = ctx.rect.h * aspect;
                    Rect::new(
                        ctx.rect.x + (ctx.rect.w - w) * 0.5,
                        ctx.rect.y,
                        w,
                        ctx.rect.h,
                    )
                } else {
                    let h = ctx.rect.w / aspect;
                    Rect::new(
                        ctx.rect.x,
                        ctx.rect.y + (ctx.rect.h - h) * 0.5,
                        ctx.rect.w,
                        h,
                    )
                };
                (effective_src_rect, dst, false)
            }
            Some("cover")
                if effective_src_rect.is_positive()
                    && src_tw > 0.0
                    && src_th > 0.0
                    && ctx.rect.w > 0.0
                    && ctx.rect.h > 0.0 =>
            {
                let aspect = src_tw / src_th;
                let box_aspect = ctx.rect.w / ctx.rect.h;
                let cropped = if aspect > box_aspect {
                    let keep = (box_aspect / aspect).min(1.0);
                    let nw = (effective_src_rect.w * keep).max(1e-6);
                    Rect::new(
                        effective_src_rect.x + (effective_src_rect.w - nw) * 0.5,
                        effective_src_rect.y,
                        nw,
                        effective_src_rect.h,
                    )
                } else if aspect < box_aspect {
                    let keep = (aspect / box_aspect).min(1.0);
                    let nh = (effective_src_rect.h * keep).max(1e-6);
                    Rect::new(
                        effective_src_rect.x,
                        effective_src_rect.y + (effective_src_rect.h - nh) * 0.5,
                        effective_src_rect.w,
                        nh,
                    )
                } else {
                    effective_src_rect
                };
                let cropped_looks_normalized = cropped.x >= 0.0
                    && cropped.y >= 0.0
                    && cropped.right() <= 1.0001
                    && cropped.bottom() <= 1.0001;
                if !effective_is_norm && cropped_looks_normalized {
                    if let Some((tw, th)) = tex_dims.filter(|&(w, h)| w > 1 && h > 1) {
                        let twf = tw as f32;
                        let thf = th as f32;
                        (
                            Rect::new(
                                cropped.x / twf,
                                cropped.y / thf,
                                cropped.w / twf,
                                cropped.h / thf,
                            ),
                            ctx.rect,
                            false,
                        )
                    } else {
                        let cover_dst = if aspect > box_aspect {
                            let w = ctx.rect.h * aspect;
                            Rect::new(
                                ctx.rect.x + (ctx.rect.w - w) * 0.5,
                                ctx.rect.y,
                                w,
                                ctx.rect.h,
                            )
                        } else {
                            let h = ctx.rect.w / aspect;
                            Rect::new(
                                ctx.rect.x,
                                ctx.rect.y + (ctx.rect.h - h) * 0.5,
                                ctx.rect.w,
                                h,
                            )
                        };
                        (effective_src_rect, cover_dst, true)
                    }
                } else {
                    (cropped, ctx.rect, false)
                }
            }
            _ => (effective_src_rect, ctx.rect, false),
        };
        let img_cmd = DisplayCmd::DrawImage {
            texture: ResourceHandle::new(tex_id, 1),
            src_rect: final_src_rect,
            dst_rect,
            tint,
            nine_slice: None,
        };
        if radius > 0.0 || clip_to_box {
            let clip_r = if clip_to_box { ctx.rect } else { dst_rect };
            out.push(DisplayCmd::Clip {
                shape: Shape::Rect {
                    x: clip_r.x,
                    y: clip_r.y,
                    w: clip_r.w,
                    h: clip_r.h,
                    radius,
                },
                rule: FillRule::EvenOdd,
                children: vec![img_cmd],
            });
        } else {
            out.push(img_cmd);
        }
    }

    fn on_pointer_event(
        &self,
        _ctx: &mut WidgetEventCtx<'_>,
        _kind: &str,
        _button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        false
    }
}

// ============================================================================
// 27. TileGrid / GridView (Virtualized Thumbnail Grid with Drag-Out — A3 / G-102)
// ============================================================================

struct TileItemSpec {
    id: String,
    label: String,
    icon: Option<String>,
    icon_texture: Option<u32>,
    icon_uv: Rect,
    icon_tint: Option<Color>,
    badge: Option<String>,
    drag_type: Option<String>,
    drag_payload: Option<String>,
    tooltip: Option<String>,
}

impl TileItemSpec {
    fn from_typed_value(idx: usize, v: &TypedValue) -> Self {
        match v {
            TypedValue::Record(rec) => {
                let id = rec_str(rec, "id")
                    .or_else(|| rec_str(rec, "path"))
                    .or_else(|| rec_str(rec, "label"))
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("tile_{idx}"));
                let label = rec_str(rec, "label")
                    .or_else(|| rec_str(rec, "name"))
                    .or_else(|| rec_str(rec, "text"))
                    .map(str::to_string)
                    .unwrap_or_else(|| id.clone());
                let icon_texture = rec
                    .get("icon_texture")
                    .or_else(|| rec.get("texture"))
                    .and_then(TypedValue::as_f64)
                    .map(|n| n as u32)
                    .filter(|&id| id > 0);
                let icon_uv = parse_uv_value(rec.get("icon_uv").or_else(|| rec.get("uv")));
                let icon_tint = rec
                    .get("icon_tint")
                    .or_else(|| rec.get("tint"))
                    .and_then(|tv| match tv {
                        TypedValue::Color(c) => Some(*c),
                        TypedValue::String(s) => Color::parse(s).ok(),
                        _ => None,
                    });
                Self {
                    id,
                    label,
                    icon: rec_str(rec, "icon").map(str::to_string),
                    icon_texture,
                    icon_uv,
                    icon_tint,
                    badge: rec_str(rec, "badge").map(str::to_string),
                    drag_type: rec_str(rec, "drag_type").map(str::to_string),
                    drag_payload: rec_str(rec, "drag_payload").map(str::to_string),
                    tooltip: rec_str(rec, "tooltip").map(str::to_string),
                }
            }
            other => {
                let s = other.as_str().unwrap_or("").to_string();
                let id = if s.is_empty() {
                    format!("tile_{idx}")
                } else {
                    s.clone()
                };
                Self {
                    id,
                    label: s,
                    icon: None,
                    icon_texture: None,
                    icon_uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                    icon_tint: None,
                    badge: None,
                    drag_type: None,
                    drag_payload: None,
                    tooltip: None,
                }
            }
        }
    }
}

struct TileGridWidget;

impl TileGridWidget {
    fn items_slice(props: &IndexMap<String, TypedValue>) -> &[TypedValue] {
        match props.get("items").or_else(|| props.get("rows")) {
            Some(TypedValue::List(list)) => list.as_slice(),
            _ => &[],
        }
    }

    fn grid_metrics(
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
    ) -> (f32, f32, f32, f32, usize) {
        let tile_w = prop_f32(props, "tile_w").unwrap_or(96.0).max(40.0);
        let tile_h = prop_f32(props, "tile_h").unwrap_or(108.0).max(48.0);
        let gap = prop_f32(props, "gap").unwrap_or(8.0).max(2.0);
        let pad = prop_f32(props, "padding").unwrap_or(8.0).max(2.0);
        let usable_w = (rect.w - pad * 2.0 - 12.0).max(tile_w);
        let cols = (((usable_w + gap) / (tile_w + gap)).floor() as usize).max(1);
        (tile_w, tile_h, gap, pad, cols)
    }

    fn scroll_bounds(
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        item_count: usize,
    ) -> (f32, f32, f32) {
        let (_, tile_h, gap, pad, cols) = Self::grid_metrics(rect, props);
        let total_rows = item_count.div_ceil(cols);
        let total_h = if total_rows == 0 {
            pad * 2.0
        } else {
            pad * 2.0 + total_rows as f32 * tile_h + (total_rows.saturating_sub(1)) as f32 * gap
        };
        let max_s = (total_h - rect.h).max(0.0);
        let sy = (state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32)
            .clamp(0.0, max_s);
        (sy, max_s, total_h)
    }

    fn hit_tile_index(
        rect: Rect,
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
        item_count: usize,
        x: f32,
        y: f32,
    ) -> Option<usize> {
        if !rect.contains(x, y) || item_count == 0 {
            return None;
        }
        let (tile_w, tile_h, gap, pad, cols) = Self::grid_metrics(rect, props);
        let (scroll_y, _, _) = Self::scroll_bounds(rect, props, state, item_count);
        let lx = x - (rect.x + pad);
        let ly = (y - (rect.y + pad)) + scroll_y;
        if lx < 0.0 || ly < 0.0 {
            return None;
        }
        let col_stride = tile_w + gap;
        let row_stride = tile_h + gap;
        let col = (lx / col_stride).floor() as usize;
        let row = (ly / row_stride).floor() as usize;
        if col >= cols {
            return None;
        }
        let in_col = lx - col as f32 * col_stride;
        let in_row = ly - row as f32 * row_stride;
        if in_col > tile_w || in_row > tile_h {
            return None;
        }
        let idx = row * cols + col;
        (idx < item_count).then_some(idx)
    }

    fn selected_id(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Option<String> {
        let prop_val = props.get("value").and_then(TypedValue::as_str);
        let last_prop = state.get("__last_tile_prop").and_then(TypedValue::as_str);
        if let Some(pv) = prop_val {
            if last_prop != Some(pv) || !state.contains_key("selected_id") {
                return (!pv.is_empty()).then(|| pv.to_string());
            }
        }
        state
            .get("selected_id")
            .and_then(TypedValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    fn focused_id(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Option<String> {
        let prop_val = props.get("value").and_then(TypedValue::as_str);
        let last_prop = state.get("__last_tile_prop").and_then(TypedValue::as_str);
        if prop_val.is_some() && prop_val != last_prop {
            return Self::selected_id(props, state);
        }
        state
            .get("focused_tile_id")
            .and_then(TypedValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| Self::selected_id(props, state))
    }

    fn authoritative_selection(
        props: &IndexMap<String, TypedValue>,
        state: &IndexMap<String, TypedValue>,
    ) -> Vec<String> {
        let multi = prop_bool(props, "multi_select").unwrap_or(false);
        let sel_id = Self::selected_id(props, state);
        if !multi {
            return sel_id.into_iter().collect();
        }
        let prop_val = props.get("value").and_then(TypedValue::as_str);
        let last_prop = state.get("__last_tile_prop").and_then(TypedValue::as_str);
        if prop_val.is_some() && prop_val != last_prop {
            return sel_id.into_iter().collect();
        }
        if state.contains_key("selected_ids") {
            return state_string_list(state, "selected_ids");
        }
        sel_id.into_iter().collect()
    }

    fn record_last_tile_prop(ctx: &mut WidgetEventCtx<'_>, next_written: &str) {
        if ctx.bind_path.is_some() {
            ctx.state.insert(
                "__last_tile_prop".into(),
                TypedValue::String(next_written.to_string()),
            );
        } else if let Some(obs) = ctx.props.get("value").and_then(TypedValue::as_str) {
            ctx.state.insert(
                "__last_tile_prop".into(),
                TypedValue::String(obs.to_string()),
            );
        }
    }

    fn set_single_selection(ctx: &mut WidgetEventCtx<'_>, id: &str) {
        ctx.state
            .insert("focused_tile_id".into(), TypedValue::String(id.to_string()));
        ctx.state
            .insert("selected_id".into(), TypedValue::String(id.to_string()));
        ctx.state.insert(
            "selected_ids".into(),
            TypedValue::List(vec![TypedValue::String(id.to_string())]),
        );
        Self::record_last_tile_prop(ctx, id);
        ctx.propose_bind_write(TypedValue::String(id.to_string()));
    }
}

impl WidgetPaintProvider for TileGridWidget {
    fn fires_default_click_action(&self) -> bool {
        false
    }

    fn preferred_size(
        &self,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
    ) -> Option<(f32, f32)> {
        Some((420.0, 260.0))
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessible_role(&self) -> Option<&'static str> {
        Some("grid")
    }

    fn on_props_sync(
        &self,
        props: &IndexMap<String, TypedValue>,
        state: &mut IndexMap<String, TypedValue>,
    ) {
        if let Some(p) = props.get("value").and_then(TypedValue::as_str) {
            let last = state.get("__last_tile_prop").and_then(TypedValue::as_str);
            if last != Some(p) {
                let owned = p.to_string();
                state.insert("__last_tile_prop".into(), TypedValue::String(owned.clone()));
                if owned.is_empty() {
                    state.shift_remove("selected_id");
                    state.shift_remove("focused_tile_id");
                    state.insert("selected_ids".into(), TypedValue::List(Vec::new()));
                } else {
                    state.insert("selected_id".into(), TypedValue::String(owned.clone()));
                    state.insert("focused_tile_id".into(), TypedValue::String(owned.clone()));
                    state.insert(
                        "selected_ids".into(),
                        TypedValue::List(vec![TypedValue::String(owned)]),
                    );
                }
            }
        }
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
            kind: "TileGrid",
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
                prop_color(ctx.props, "background").unwrap_or(pal.bg),
            )),
            Some(StrokeStyle {
                color: if ctx.focus_visible {
                    pal.accent
                } else {
                    pal.border
                },
                width: 1.0,
            }),
            None,
        );

        let raw_items = Self::items_slice(ctx.props);
        let item_count = raw_items.len();
        let (tile_w, tile_h, gap, pad, cols) = Self::grid_metrics(ctx.rect, ctx.props);
        let (scroll_y, max_s, total_h) =
            Self::scroll_bounds(ctx.rect, ctx.props, ctx.state, item_count);
        let row_stride = tile_h + gap;
        let total_rows = item_count.div_ceil(cols);
        let first_row = ((scroll_y - pad).max(0.0) / row_stride).floor() as usize;
        let last_row = (((scroll_y + ctx.rect.h - pad).max(0.0) / row_stride).ceil() as usize + 1)
            .min(total_rows);

        let selected_set = Self::authoritative_selection(ctx.props, ctx.state);
        let hovered_idx = ctx
            .state
            .get("hovered_tile")
            .and_then(TypedValue::as_f64)
            .map(|n| n as usize);

        let mut inner = Vec::new();
        for row in first_row..last_row {
            let ty = ctx.rect.y + pad + row as f32 * row_stride - scroll_y;
            if ty + tile_h < ctx.rect.y - 2.0 || ty > ctx.rect.bottom() + 2.0 {
                continue;
            }
            for col in 0..cols {
                let idx = row * cols + col;
                if idx >= item_count {
                    break;
                }
                let item = TileItemSpec::from_typed_value(idx, &raw_items[idx]);
                let tx = ctx.rect.x + pad + col as f32 * (tile_w + gap);
                let tr = Rect::new(tx, ty, tile_w, tile_h);
                let is_selected = selected_set.iter().any(|s| s == &item.id);
                let is_hovered = hovered_idx == Some(idx);

                let card_bg = if is_selected {
                    with_alpha(pal.accent, 75)
                } else if is_hovered {
                    pal.surface_hover
                } else {
                    pal.surface
                };
                let card_border = if is_selected {
                    pal.accent_hover
                } else if is_hovered {
                    pal.border_strong
                } else {
                    pal.border
                };
                push_rect(
                    &mut inner,
                    tr,
                    6.0,
                    Some(PaintFill::Solid(card_bg)),
                    Some(StrokeStyle {
                        color: card_border,
                        width: if is_selected { 1.5 } else { 1.0 },
                    }),
                    None,
                );

                // Top thumbnail region
                let label_h = 24.0f32;
                let thumb_area_h = (tr.h - label_h - 10.0).max(20.0);
                let thumb_sz = thumb_area_h.min(tr.w - 14.0).max(18.0);
                let thumb_r = Rect::new(
                    tr.x + (tr.w - thumb_sz) * 0.5,
                    tr.y + 6.0 + (thumb_area_h - thumb_sz) * 0.5,
                    thumb_sz,
                    thumb_sz,
                );
                let tint = item.icon_tint.unwrap_or(Color::WHITE);
                let fallback_icon = item.icon.as_deref().or(Some("◻"));
                emit_icon_cmd(
                    &mut inner,
                    thumb_r,
                    item.icon_texture,
                    item.icon_uv,
                    if item.icon_texture.is_some() {
                        tint
                    } else {
                        pal.text_muted
                    },
                    fallback_icon,
                    (thumb_sz * 0.45).clamp(14.0, 28.0),
                );

                // Optional corner badge
                if let Some(ref b) = item.badge {
                    if !b.is_empty() {
                        let bw = (b.chars().count() as f32 * 6.5 + 8.0).clamp(22.0, tr.w - 8.0);
                        let br = Rect::new(tr.right() - bw - 4.0, tr.y + 4.0, bw, 15.0);
                        push_rect(
                            &mut inner,
                            br,
                            3.0,
                            Some(PaintFill::Solid(with_alpha(pal.bg, 215))),
                            None,
                            None,
                        );
                        push_text(
                            &mut inner,
                            b,
                            br.x + br.w * 0.5,
                            br.y + br.h * 0.5,
                            9.5,
                            700,
                            pal.accent_hover,
                            TextAlign::Center,
                            None,
                            "sans",
                        );
                    }
                }

                // Bottom centered label
                push_text(
                    &mut inner,
                    &item.label,
                    tr.x + tr.w * 0.5,
                    tr.bottom() - label_h * 0.5 - 2.0,
                    11.5,
                    if is_selected { 600 } else { 400 },
                    if is_selected {
                        pal.text
                    } else {
                        pal.text_muted
                    },
                    TextAlign::Center,
                    Some((tr.w - 10.0).max(16.0)),
                    "sans",
                );
            }
        }

        // Safe G-68-guarded vertical scrollbar when overflowing
        let v_track_h = (ctx.rect.h - 8.0).max(0.0);
        if total_h > ctx.rect.h + 0.5 && v_track_h > 2.0 {
            let track_x = ctx.rect.right() - 9.0;
            push_rect(
                &mut inner,
                Rect::new(track_x, ctx.rect.y + 4.0, 7.0, v_track_h),
                3.5,
                Some(PaintFill::Solid(with_alpha(pal.surface, 140))),
                None,
                None,
            );
            let min_thumb = 24.0_f32.min(v_track_h);
            let thumb_h = (v_track_h * (ctx.rect.h / total_h.max(1.0))).clamp(min_thumb, v_track_h);
            let ty = ctx.rect.y
                + 4.0
                + (scroll_y / max_s.max(1.0)).clamp(0.0, 1.0) * (v_track_h - thumb_h).max(0.0);
            push_rect(
                &mut inner,
                Rect::new(track_x + 1.0, ty, 5.0, thumb_h),
                2.5,
                Some(PaintFill::Solid(with_alpha(pal.border_strong, 215))),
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
        let raw_items = Self::items_slice(ctx.props);
        let item_count = raw_items.len();
        let hit = Self::hit_tile_index(ctx.rect, ctx.props, ctx.state, item_count, x, y);

        match kind {
            "pointermove" => {
                let prev = ctx
                    .state
                    .get("hovered_tile")
                    .and_then(TypedValue::as_f64)
                    .map(|n| n as usize);
                if prev != hit {
                    match hit {
                        Some(idx) => {
                            ctx.state
                                .insert("hovered_tile".into(), TypedValue::Int(idx as i64));
                            let spec = TileItemSpec::from_typed_value(idx, &raw_items[idx]);
                            if let Some(tt) = spec.tooltip.as_deref().filter(|s| !s.is_empty()) {
                                ctx.state.insert(
                                    "__hover_tooltip".into(),
                                    TypedValue::String(tt.to_string()),
                                );
                            } else {
                                ctx.state.shift_remove("__hover_tooltip");
                            }
                        }
                        None => {
                            ctx.state.shift_remove("hovered_tile");
                            ctx.state.shift_remove("__hover_tooltip");
                        }
                    }
                    ctx.dirty_paint = true;
                }
                false
            }
            "pointerdown" if button == PointerButton::Left => {
                if let Some(idx) = hit {
                    ctx.state
                        .insert("__tile_pressed".into(), TypedValue::Bool(true));
                    let spec = TileItemSpec::from_typed_value(idx, &raw_items[idx]);
                    if prop_bool(ctx.props, "multi_select").unwrap_or(false) && ctx.modifiers.ctrl {
                        let mut list = Self::authoritative_selection(ctx.props, ctx.state);
                        if let Some(pos) = list.iter().position(|s| s == &spec.id) {
                            list.remove(pos);
                        } else {
                            list.push(spec.id.clone());
                        }
                        let active_sel = list.last().cloned().unwrap_or_default();
                        ctx.state.insert(
                            "focused_tile_id".into(),
                            TypedValue::String(spec.id.clone()),
                        );
                        ctx.state
                            .insert("selected_id".into(), TypedValue::String(active_sel.clone()));
                        Self::record_last_tile_prop(ctx, &active_sel);
                        ctx.state.insert(
                            "selected_ids".into(),
                            TypedValue::List(list.into_iter().map(TypedValue::String).collect()),
                        );
                        ctx.propose_bind_write(TypedValue::String(active_sel));
                    } else {
                        Self::set_single_selection(ctx, &spec.id);
                    }
                    ctx.emitted_actions.push(ActionRef {
                        name: "tile_select".into(),
                        args: vec![spec.id.clone()],
                    });
                    if prop_bool(ctx.props, "draggable").unwrap_or(true) {
                        let drag_kind = spec
                            .drag_type
                            .or_else(|| prop_str(ctx.props, "drag_type").map(str::to_string))
                            .unwrap_or_else(|| "tile".into());
                        let data = spec.drag_payload.unwrap_or_else(|| spec.id.clone());
                        ctx.start_drag = Some(DragPayload {
                            kind: drag_kind,
                            data,
                            label: spec.label,
                        });
                    }
                    ctx.dirty_paint = true;
                    return true;
                }
                ctx.state.shift_remove("__tile_pressed");
                false
            }
            "pointerup" if button == PointerButton::Left => {
                let was_tile_pressed = matches!(
                    ctx.state.shift_remove("__tile_pressed"),
                    Some(TypedValue::Bool(true))
                );
                was_tile_pressed || hit.is_some()
            }
            "pointercancel" => {
                ctx.state.shift_remove("__tile_pressed");
                false
            }
            "doubleclick" if button == PointerButton::Left => {
                if let Some(idx) = hit {
                    let spec = TileItemSpec::from_typed_value(idx, &raw_items[idx]);
                    Self::set_single_selection(ctx, &spec.id);
                    ctx.emitted_actions.push(ActionRef {
                        name: "tile_activate".into(),
                        args: vec![spec.id],
                    });
                    ctx.emit_node_action();
                    ctx.dirty_paint = true;
                    return true;
                }
                false
            }
            "pointerup" if button == PointerButton::Right && ctx.press_matched => {
                if let Some(idx) = hit {
                    let spec = TileItemSpec::from_typed_value(idx, &raw_items[idx]);
                    let existing = Self::authoritative_selection(ctx.props, ctx.state);
                    let keep_multi = prop_bool(ctx.props, "multi_select").unwrap_or(false)
                        && existing.iter().any(|s| s == &spec.id);
                    if keep_multi {
                        ctx.state.insert(
                            "focused_tile_id".into(),
                            TypedValue::String(spec.id.clone()),
                        );
                        ctx.state
                            .insert("selected_id".into(), TypedValue::String(spec.id.clone()));
                        Self::record_last_tile_prop(ctx, &spec.id);
                        ctx.propose_bind_write(TypedValue::String(spec.id.clone()));
                    } else {
                        Self::set_single_selection(ctx, &spec.id);
                    }
                    ctx.emitted_actions.push(ActionRef {
                        name: "tile_context".into(),
                        args: vec![spec.id],
                    });
                    if let Some(menu_id) =
                        prop_str(ctx.props, "context_menu").filter(|s| !s.is_empty())
                    {
                        ctx.open_context_menu = Some((menu_id.to_string(), x, y));
                    }
                    ctx.dirty_paint = true;
                    return true;
                }
                false
            }
            "pointerdown" if button == PointerButton::Right => hit.is_some(),
            _ => false,
        }
    }

    fn on_wheel(&self, ctx: &mut WidgetEventCtx<'_>, _dx: f32, dy: f32) -> bool {
        let item_count = Self::items_slice(ctx.props).len();
        let (cur, max_s, _) = Self::scroll_bounds(ctx.rect, ctx.props, ctx.state, item_count);
        let next = (cur - dy).clamp(0.0, max_s);
        ctx.state
            .insert("scroll_y".into(), TypedValue::Float(next as f64));
        ctx.dirty_paint = true;
        true
    }

    fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        let raw_items = Self::items_slice(ctx.props);
        let n = raw_items.len();
        if n == 0 {
            return false;
        }
        let (_, tile_h, gap, pad, cols) = Self::grid_metrics(ctx.rect, ctx.props);
        let sel = Self::focused_id(ctx.props, ctx.state);
        let cur_idx = sel
            .as_deref()
            .and_then(|sid| {
                raw_items
                    .iter()
                    .enumerate()
                    .position(|(i, v)| TileItemSpec::from_typed_value(i, v).id == sid)
            })
            .unwrap_or(0);
        let next_idx = match key.key.as_str() {
            "ArrowRight" => Some((cur_idx + 1).min(n - 1)),
            "ArrowLeft" => Some(cur_idx.saturating_sub(1)),
            "ArrowDown" => Some((cur_idx + cols).min(n - 1)),
            "ArrowUp" => Some(cur_idx.saturating_sub(cols)),
            "Home" => Some(0),
            "End" => Some(n - 1),
            "Enter" | "Space" => {
                let spec = TileItemSpec::from_typed_value(cur_idx, &raw_items[cur_idx]);
                ctx.emitted_actions.push(ActionRef {
                    name: "tile_activate".into(),
                    args: vec![spec.id],
                });
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                return true;
            }
            _ => None,
        };
        if let Some(ni) = next_idx {
            let spec = TileItemSpec::from_typed_value(ni, &raw_items[ni]);
            Self::set_single_selection(ctx, &spec.id);
            ctx.emitted_actions.push(ActionRef {
                name: "tile_select".into(),
                args: vec![spec.id],
            });
            // Keep selected tile scrolled into view
            let row = ni / cols;
            let row_stride = tile_h + gap;
            let top = pad + row as f32 * row_stride;
            let bot = top + tile_h;
            let (mut sy, max_s, _) = Self::scroll_bounds(ctx.rect, ctx.props, ctx.state, n);
            if top < sy {
                sy = top.clamp(0.0, max_s);
            } else if bot > sy + ctx.rect.h {
                sy = (bot - ctx.rect.h).clamp(0.0, max_s);
            }
            ctx.state
                .insert("scroll_y".into(), TypedValue::Float(sy as f64));
            ctx.dirty_paint = true;
            return true;
        }
        false
    }
}
