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
    GradientStop, Length, LinearGradient, PaintFill, PointerButton, Rect, Shape, StrokeStyle,
    TextAlign, TypedValue, UiKeyEvent, WidgetEventCtx, WidgetPaintCtx, WidgetPaintProvider,
    WidgetPaintRegistry,
};
use indexmap::IndexMap;
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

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
                // Studio / Modern sleek dark desktop palette
                bg: Color::rgb(20, 23, 29),
                surface: Color::rgb(32, 37, 46),
                surface_alt: Color::rgb(39, 45, 56),
                surface_hover: Color::rgb(48, 56, 70),
                surface_pressed: Color::rgb(26, 30, 38),
                input_bg: Color::rgb(18, 21, 27),
                border: Color::rgb(58, 66, 80),
                border_strong: Color::rgb(86, 98, 118),
                accent: Color::rgb(66, 134, 214),
                accent_hover: Color::rgb(88, 156, 234),
                accent_pressed: Color::rgb(48, 110, 186),
                text: Color::rgb(230, 234, 242),
                text_muted: Color::rgb(150, 162, 182),
                success: Color::rgb(62, 196, 128),
                warning: Color::rgb(234, 168, 52),
                danger: Color::rgb(224, 76, 84),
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

fn truncate_for_width(s: &str, max_px: f32, font_size: f32) -> String {
    let char_w = (font_size * 0.58).max(4.0);
    let max_chars = (max_px / char_w).floor().max(3.0) as usize;
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(2)).collect();
        out.push_str("..");
        out
    }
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
        let border_col = if ctx.focused {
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
                width: if ctx.focused { 1.5 } else { 1.0 },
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
            r.y + (r.h + size * 0.72) * 0.5,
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
        x: f32,
        y: f32,
    ) -> bool {
        if button != PointerButton::Left {
            return false;
        }
        if kind == "pointerup" && ctx.rect.contains(x, y) {
            ctx.emit_node_action();
            ctx.dirty_paint = true;
            return true;
        }
        kind == "pointerdown"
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
                    color: if ctx.focused {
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
                    cy + size * 0.35,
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
                    color: if ctx.focused || checked {
                        pal.accent_hover
                    } else {
                        pal.border_strong
                    },
                    width: if ctx.focused { 1.5 } else { 1.0 },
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
                    cy + size * 0.35,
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
        x: f32,
        y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerup" && ctx.rect.contains(x, y) {
            self.toggle(ctx);
            return true;
        }
        kind == "pointerdown"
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
                color: if selected || ctx.focused {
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
            cy + size * 0.35,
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
        x: f32,
        y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerup" && ctx.rect.contains(x, y) {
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
        kind == "pointerdown"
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
                color: if ctx.focused || ctx.pressed {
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
            cy + 4.5,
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
        ctx.propose_bind_write(TypedValue::String(new_text));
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
        let char_w = size * 0.56;
        let baseline_y = ctx.rect.y + (ctx.rect.h + size * 0.72) * 0.5;
        let tx = ctx.rect.x + 8.0;

        if ctx.focused && caret != anchor {
            let (lo, hi) = (caret.min(anchor), caret.max(anchor));
            let x0 = tx + text[..lo].chars().count() as f32 * char_w;
            let x1 = tx + text[..hi].chars().count() as f32 * char_w;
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
                display_str,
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
            let pre_chars = ctx.ime_preedit.chars().count();
            let caret_x = tx + (text[..caret].chars().count() + pre_chars) as f32 * char_w;
            if !ctx.ime_preedit.is_empty() {
                let px0 = tx + text[..caret].chars().count() as f32 * char_w;
                inner.push(DisplayCmd::DrawLine {
                    x1: px0,
                    y1: baseline_y + 2.0,
                    x2: caret_x,
                    y2: baseline_y + 2.0,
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
            let char_idx = (((x - (ctx.rect.x + 8.0)).max(0.0)) / (size * 0.56)).round() as usize;
            let byte_idx = text
                .char_indices()
                .nth(char_idx)
                .map(|(i, _)| i)
                .unwrap_or(text.len());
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

    fn commit(
        ctx: &mut WidgetEventCtx<'_>,
        prev: &str,
        new_text: String,
        caret: usize,
        anchor: usize,
        push_undo: bool,
    ) {
        if push_undo && prev != new_text {
            let mut undo = match ctx.state.get("undo_stack") {
                Some(TypedValue::List(l)) => l.clone(),
                _ => Vec::new(),
            };
            undo.push(TypedValue::String(prev.to_string()));
            if undo.len() > 128 {
                undo.remove(0);
            }
            ctx.state
                .insert("undo_stack".into(), TypedValue::List(undo));
            ctx.state
                .insert("redo_stack".into(), TypedValue::List(Vec::new()));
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
        ctx.state
            .insert("caret".into(), TypedValue::Int(caret as i64));
        ctx.state
            .insert("sel_anchor".into(), TypedValue::Int(anchor as i64));
        ctx.propose_bind_write(TypedValue::String(new_text));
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
        let size = prop_f32(ctx.props, "font").unwrap_or(13.0);
        let line_h = (size * 1.5).ceil();
        let fam = prop_str(ctx.props, "font_family").unwrap_or("monospace");
        let char_w = size * 0.60;
        let gutter_w = 42.0;
        let scroll_y = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0) as f32;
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
        let (caret_line, caret_col) = Self::line_col_for_byte(&text, caret);
        let (sel_lo, sel_hi) = (caret.min(anchor), caret.max(anchor));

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
        let mut byte_cursor = 0usize;
        let lines: Vec<&str> = text.split('\n').collect();
        for (li, line) in lines.iter().enumerate() {
            let ly = ctx.rect.y + 8.0 + li as f32 * line_h - scroll_y;
            let line_start = byte_cursor;
            let line_end = line_start + line.len();
            byte_cursor = line_end + 1;

            if ly + line_h < ctx.rect.y || ly > ctx.rect.bottom() {
                continue;
            }
            if ctx.focused && li == caret_line {
                push_rect(
                    &mut inner,
                    Rect::new(
                        ctx.rect.x + gutter_w + 1.0,
                        ly,
                        ctx.rect.w - gutter_w - 2.0,
                        line_h,
                    ),
                    0.0,
                    Some(PaintFill::Solid(with_alpha(pal.accent, 24))),
                    None,
                    None,
                );
            }
            // Selection highlight on this line
            if ctx.focused && sel_lo != sel_hi && sel_hi > line_start && sel_lo <= line_end {
                let s0 = sel_lo.max(line_start) - line_start;
                let s1 = sel_hi.min(line_end) - line_start;
                let x0 = text_x + line[..clamp_boundary(line, s0)].chars().count() as f32 * char_w;
                let x1 = text_x + line[..clamp_boundary(line, s1)].chars().count() as f32 * char_w;
                push_rect(
                    &mut inner,
                    Rect::new(x0, ly + 1.0, (x1 - x0).max(4.0), line_h - 2.0),
                    2.0,
                    Some(PaintFill::Solid(with_alpha(pal.accent, 110))),
                    None,
                    None,
                );
            }
            push_text(
                &mut inner,
                format!("{}", li + 1),
                ctx.rect.x + gutter_w - 8.0,
                ly + size * 1.02,
                size * 0.88,
                400,
                if li == caret_line && ctx.focused {
                    pal.text
                } else {
                    pal.text_muted
                },
                TextAlign::Right,
                Some(gutter_w - 8.0),
                "monospace",
            );
            push_text(
                &mut inner,
                *line,
                text_x,
                ly + size * 1.02,
                size,
                400,
                prop_color(ctx.props, "color").unwrap_or(pal.text),
                TextAlign::Left,
                None,
                fam,
            );
            if ctx.focused && li == caret_line {
                let cx = text_x + caret_col as f32 * char_w;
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
        let content_h = lines.len() as f32 * line_h + 16.0;
        if content_h > ctx.rect.h {
            let thumb_h = (ctx.rect.h * (ctx.rect.h / content_h)).clamp(24.0, ctx.rect.h - 8.0);
            let max_scroll = (content_h - ctx.rect.h).max(1.0);
            let ty = ctx.rect.y
                + 4.0
                + (scroll_y / max_scroll).clamp(0.0, 1.0) * (ctx.rect.h - thumb_h - 8.0);
            push_rect(
                &mut inner,
                Rect::new(ctx.rect.right() - 7.0, ty, 5.0, thumb_h),
                2.5,
                Some(PaintFill::Solid(with_alpha(pal.border_strong, 180))),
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
            let size = prop_f32(ctx.props, "font").unwrap_or(13.0);
            let line_h = (size * 1.5).ceil();
            let scroll_y = ctx
                .state
                .get("scroll_y")
                .and_then(TypedValue::as_f64)
                .unwrap_or(0.0) as f32;
            let line_idx =
                (((y - (ctx.rect.y + 8.0) + scroll_y).max(0.0)) / line_h).floor() as usize;
            let col_idx = (((x - (ctx.rect.x + 52.0)).max(0.0)) / (size * 0.60)).round() as usize;
            let byte_idx = Self::byte_for_line_col(&text, line_idx, col_idx);
            let (ln, col) = Self::line_col_for_byte(&text, byte_idx);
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
        let cur = ctx
            .state
            .get("scroll_y")
            .and_then(TypedValue::as_f64)
            .unwrap_or(0.0);
        let next = (cur - dy as f64).max(0.0);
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
                    if let Some(TypedValue::List(mut undo)) = ctx.state.get("undo_stack").cloned() {
                        if let Some(TypedValue::String(old)) = undo.pop() {
                            let mut redo = match ctx.state.get("redo_stack") {
                                Some(TypedValue::List(l)) => l.clone(),
                                _ => Vec::new(),
                            };
                            redo.push(TypedValue::String(prev.clone()));
                            ctx.state
                                .insert("undo_stack".into(), TypedValue::List(undo));
                            ctx.state
                                .insert("redo_stack".into(), TypedValue::List(redo));
                            let len = old.len();
                            Self::commit(ctx, &prev, old, len, len, false);
                        }
                    }
                    return true;
                }
                "y" => {
                    if let Some(TypedValue::List(mut redo)) = ctx.state.get("redo_stack").cloned() {
                        if let Some(TypedValue::String(next)) = redo.pop() {
                            let mut undo = match ctx.state.get("undo_stack") {
                                Some(TypedValue::List(l)) => l.clone(),
                                _ => Vec::new(),
                            };
                            undo.push(TypedValue::String(prev.clone()));
                            ctx.state
                                .insert("undo_stack".into(), TypedValue::List(undo));
                            ctx.state
                                .insert("redo_stack".into(), TypedValue::List(redo));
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
                rr.y + 17.0,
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
            ctx.rect.y + (ctx.rect.h + 9.0) * 0.5,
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
            ctx.rect.y + (ctx.rect.h + 8.0) * 0.5,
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
        if button != PointerButton::Left || kind != "pointerup" {
            return kind == "pointerdown";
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
                    rr.y + row_h * 0.66,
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
        if button == PointerButton::Left && kind == "pointerup" {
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
                    push_rect(
                        &mut inner,
                        rr,
                        3.0,
                        Some(PaintFill::Solid(with_alpha(pal.accent, 140))),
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
                    rr.y + row_h * 0.68,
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
                    rr.y + row_h * 0.68,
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
        if kind != "pointerup" {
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
        };
        self.emit_display_cmds_ctx(&ctx, out);
    }

    fn emit_display_cmds_ctx(&self, ctx: &WidgetPaintCtx<'_>, out: &mut Vec<DisplayCmd>) {
        let pal = WidgetPalette::for_theme(ctx.theme);
        let cols = prop_string_list(ctx.props, "columns");
        let rows = prop_string_list(ctx.props, "rows");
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

        let col_count = cols.len().max(1);
        let col_w = (ctx.rect.w - 10.0) / col_count as f32;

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
            let label = if sort_col == Some(ci) {
                format!("{cname} {}", if sort_asc { "^" } else { "v" })
            } else {
                cname.clone()
            };
            push_text(
                out,
                label,
                ctx.rect.x + 10.0 + ci as f32 * col_w,
                ctx.rect.y + 18.0,
                12.0,
                600,
                pal.text_muted,
                TextAlign::Left,
                Some((col_w - 10.0).max(8.0)),
                "sans",
            );
        }

        // Virtualized body clip (`VIRT-01`: O(visible) commands even for 100k rows!)
        let body_y = ctx.rect.y + header_h;
        let body_h = (ctx.rect.h - header_h).max(1.0);
        let mut body_cmds = Vec::new();
        if let Ok(vis) = fixed_visible_range(rows.len(), row_h, scroll_y, body_h, 1) {
            for (off, row_str) in rows[vis.start..vis.end].iter().enumerate() {
                let ri = vis.start + off;
                let y = body_y + ri as f32 * row_h - scroll_y;
                let first_cell = row_str.split('|').next().unwrap_or(row_str).trim();
                let active = first_cell == selected || row_str == selected;
                let rr = Rect::new(ctx.rect.x + 1.0, y, (ctx.rect.w - 2.0).max(1.0), row_h);
                if active {
                    push_rect(
                        &mut body_cmds,
                        rr,
                        0.0,
                        Some(PaintFill::Solid(with_alpha(pal.accent, 130))),
                        None,
                        None,
                    );
                } else if ri % 2 == 1 {
                    push_rect(
                        &mut body_cmds,
                        rr,
                        0.0,
                        Some(PaintFill::Solid(with_alpha(pal.bg, 110))),
                        None,
                        None,
                    );
                }
                for (ci, cell) in row_str.split('|').take(col_count).enumerate() {
                    let display_cell =
                        truncate_for_width(cell.trim(), (col_w - 14.0).max(16.0), 12.5);
                    push_text(
                        &mut body_cmds,
                        display_cell,
                        ctx.rect.x + 10.0 + ci as f32 * col_w,
                        y + row_h * 0.68,
                        12.5,
                        if ci == 0 && active { 600 } else { 400 },
                        if ci == 0 { pal.text } else { pal.text_muted },
                        TextAlign::Left,
                        None,
                        if ci > 1 { "monospace" } else { "sans" },
                    );
                }
            }
        }

        // Virtual scrollbar indicator
        let total_h = rows.len() as f32 * row_h;
        if total_h > body_h {
            let thumb_h = (body_h * (body_h / total_h)).clamp(20.0, body_h - 8.0);
            let max_s = (total_h - body_h).max(1.0);
            let ty = body_y + 4.0 + (scroll_y / max_s).clamp(0.0, 1.0) * (body_h - thumb_h - 8.0);
            push_rect(
                &mut body_cmds,
                Rect::new(ctx.rect.right() - 7.0, ty, 5.0, thumb_h),
                2.5,
                Some(PaintFill::Solid(with_alpha(pal.border_strong, 190))),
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
        if kind != "pointerup" {
            return kind == "pointerdown";
        }
        let cols = prop_string_list(ctx.props, "columns");
        let rows = prop_string_list(ctx.props, "rows");
        let header_h = 28.0;
        if y < ctx.rect.y + header_h && button == PointerButton::Left && !cols.is_empty() {
            let col_w = (ctx.rect.w - 10.0) / cols.len() as f32;
            let ci = (((x - ctx.rect.x).max(0.0)) / col_w).floor() as usize;
            let ci = ci.min(cols.len() - 1);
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
        let ri = (((y - (ctx.rect.y + header_h) + scroll_y).max(0.0)) / row_h).floor() as usize;
        if let Some(row_str) = rows.get(ri) {
            let first_cell = row_str
                .split('|')
                .next()
                .unwrap_or(row_str)
                .trim()
                .to_string();
            ctx.state
                .insert("value".into(), TypedValue::String(first_cell.clone()));
            ctx.propose_bind_write(TypedValue::String(first_cell));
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
        let rows_len = prop_string_list(ctx.props, "rows").len();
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
        let row_h = 28.0;
        let split_x = ctx.rect.x + ctx.rect.w * 0.44;
        let selected_idx = ctx
            .state
            .get("selected_row")
            .and_then(TypedValue::as_f64)
            .map(|v| v as usize);

        let mut inner = Vec::new();
        for (idx, row) in rows.iter().enumerate() {
            let y = ctx.rect.y + 4.0 + idx as f32 * row_h;
            if y > ctx.rect.bottom() {
                break;
            }
            let parts: Vec<&str> = row.split('|').collect();
            let key = parts.first().copied().unwrap_or("").trim();
            let val = parts.get(1).copied().unwrap_or("").trim();
            let ty = parts.get(2).copied().unwrap_or("str").trim();

            let rr = Rect::new(ctx.rect.x + 2.0, y, ctx.rect.w - 4.0, row_h);
            if selected_idx == Some(idx) {
                push_rect(
                    &mut inner,
                    rr,
                    3.0,
                    Some(PaintFill::Solid(with_alpha(pal.accent, 60))),
                    None,
                    None,
                );
            } else if idx % 2 == 1 {
                push_rect(
                    &mut inner,
                    rr,
                    0.0,
                    Some(PaintFill::Solid(with_alpha(pal.bg, 80))),
                    None,
                    None,
                );
            }
            push_text(
                &mut inner,
                key,
                ctx.rect.x + 10.0,
                y + 18.0,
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
                    y + 18.0,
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
            } else {
                push_rect(
                    &mut inner,
                    val_rect,
                    3.0,
                    Some(PaintFill::Solid(pal.input_bg)),
                    Some(StrokeStyle {
                        color: pal.border,
                        width: 1.0,
                    }),
                    None,
                );
                push_text(
                    &mut inner,
                    val,
                    val_rect.x + 6.0,
                    y + 17.5,
                    12.0,
                    400,
                    pal.text,
                    TextAlign::Left,
                    Some((val_rect.w - 10.0).max(8.0)),
                    "monospace",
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
        if button == PointerButton::Left && kind == "pointerup" {
            let rows = prop_string_list(ctx.props, "rows");
            let idx = (((y - ctx.rect.y - 4.0).max(0.0)) / 28.0).floor() as usize;
            if let Some(row) = rows.get(idx) {
                ctx.state
                    .insert("selected_row".into(), TypedValue::Int(idx as i64));
                ctx.propose_bind_write(TypedValue::String(row.clone()));
                ctx.emit_node_action();
                ctx.dirty_paint = true;
                return true;
            }
        }
        kind == "pointerdown"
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
                ir.y + (ir.h + 8.5) * 0.5,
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
        if button == PointerButton::Left && kind == "pointerup" {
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
                y + 18.0,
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
        if button == PointerButton::Left && kind == "pointerup" {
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
            let tw = (tab.chars().count() as f32 * 8.0 + 24.0).max(74.0);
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
                tr.y + (tr.h + 8.5) * 0.5,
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
        if button == PointerButton::Left && kind == "pointerup" && y <= ctx.rect.y + 32.0 {
            let tabs = Self::tab_list(ctx.props);
            let mut cur_x = ctx.rect.x + 4.0;
            for tab in &tabs {
                let tw = (tab.chars().count() as f32 * 8.0 + 24.0).max(74.0);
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
                ctx.rect.y + 22.0,
                13.5,
                600,
                pal.text,
                TextAlign::Left,
                Some((ctx.rect.w - 48.0).max(8.0)),
                "sans",
            );
            push_text(
                out,
                "x",
                ctx.rect.right() - 18.0,
                ctx.rect.y + 22.0,
                13.0,
                700,
                pal.text_muted,
                TextAlign::Center,
                None,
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
        y: f32,
    ) -> bool {
        if button == PointerButton::Left
            && kind == "pointerup"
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
                ctx.rect.y + (ctx.rect.h + size * 0.72) * 0.5,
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
            ctx.rect.y + (ctx.rect.h + 8.0) * 0.5,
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
            ctx.rect.y + (ctx.rect.h + 8.0) * 0.5,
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
        if button == PointerButton::Left && kind == "pointerup" {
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
        let display = if cur_path.is_empty() {
            prop_str(ctx.props, "placeholder").unwrap_or("Select file...")
        } else {
            cur_path
        };
        push_text(
            out,
            display,
            field_r.x + 8.0,
            field_r.y + (field_r.h + 8.5) * 0.5,
            12.0,
            400,
            if cur_path.is_empty() {
                pal.text_muted
            } else {
                pal.text
            },
            TextAlign::Left,
            Some((field_r.w - 14.0).max(8.0)),
            "monospace",
        );
        push_rect(
            out,
            btn_r,
            4.0,
            Some(PaintFill::Solid(if ctx.hovered {
                pal.accent_hover
            } else {
                pal.accent
            })),
            None,
            None,
        );
        push_text(
            out,
            prop_str(ctx.props, "text").unwrap_or("Browse"),
            btn_r.x + btn_r.w * 0.5,
            btn_r.y + (btn_r.h + 8.5) * 0.5,
            12.0,
            600,
            Color::WHITE,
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
        x: f32,
        y: f32,
    ) -> bool {
        if button == PointerButton::Left && kind == "pointerup" && ctx.rect.contains(x, y) {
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
        let stroke_col = prop_color(ctx.props, "color").unwrap_or(pal.accent_hover);
        let data = prop_f32_list(ctx.props, "series");
        let latest = data.last().copied().unwrap_or(0.0);

        push_text(
            out,
            title,
            ctx.rect.x + 12.0,
            ctx.rect.y + 20.0,
            12.5,
            600,
            pal.text,
            TextAlign::Left,
            Some((ctx.rect.w - 90.0).max(20.0)),
            "sans",
        );
        push_text(
            out,
            format!("{latest:.1}"),
            ctx.rect.right() - 12.0,
            ctx.rect.y + 20.0,
            12.5,
            600,
            stroke_col,
            TextAlign::Right,
            Some(70.0),
            "monospace",
        );

        let plot = Rect::new(
            ctx.rect.x + 14.0,
            ctx.rect.y + 32.0,
            (ctx.rect.w - 28.0).max(16.0),
            (ctx.rect.h - 46.0).max(16.0),
        );
        // Subtle horizontal gridlines
        for i in 0..=3 {
            let gy = plot.y + plot.h * (i as f32 / 3.0);
            out.push(DisplayCmd::DrawLine {
                x1: plot.x,
                y1: gy,
                x2: plot.right(),
                y2: gy,
                stroke: StrokeStyle {
                    color: with_alpha(pal.border, 120),
                    width: 1.0,
                },
            });
        }

        if data.len() >= 2 {
            let min_v = prop_f32(ctx.props, "min")
                .unwrap_or_else(|| data.iter().copied().fold(f32::INFINITY, f32::min).min(0.0));
            let max_v = prop_f32(ctx.props, "max").unwrap_or_else(|| {
                data.iter()
                    .copied()
                    .fold(f32::NEG_INFINITY, f32::max)
                    .max(min_v + 1.0)
            });
            let span = (max_v - min_v).max(1e-3);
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
            disabled: false,
            theme: "Studio",
            elapsed_time_s: 0.0,
            ime_preedit: "",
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
        let cy = ctx.rect.y + ctx.rect.h * 0.5 - 4.0;
        let r = (ctx.rect.w.min(ctx.rect.h) * 0.34).max(16.0);
        let sw = (r * 0.22).clamp(5.0, 12.0);
        out.push(DisplayCmd::DrawArc {
            cx,
            cy,
            r,
            start_deg: -90.0,
            end_deg: 269.5,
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
                end_deg: -90.0 + frac * 359.0,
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
            cy + 5.0,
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
                ctx.rect.bottom() - 10.0,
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
