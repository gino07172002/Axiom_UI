//! Lowers Axiom Game Engine `ui.document` v1 & v2 into:
//! 1. Canonical Axiom UI `AuthorDocument` (with stable IDs for AI inspection/patching),
//! 2. Deterministic native `DisplayList` (9-slice frames, panels, pages, effects/fade, widgets),
//! 3. Headless `LayoutObservation` matching Axiom's `observe.ui_layout` contract (window-px rects
//!    + up to 32 `ui_overlap` and `ui_offscreen` diagnostics).

use crate::uidoc::{
    AdapterError, Condition, FadeDirection, FrameCenter, Operand, PanelLayout, Region, Scalar,
    TextBinding, TextStyle, UiDocument, UiPanel, Widget,
};
use axiom_ui_core::{
    ActionRef, AuthorDocument, Color, ColorProfile, DisplayCmd, DisplayList, IrNode, Length,
    NineSlice, NineSliceCenter, PaintFill, PropValue, Rect, ResourceHandle, Shape, StrokeStyle,
    TextAlign, TypedValue,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_LAYOUT_DIAGNOSTICS: usize = 32;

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

/// Exact wire-format match for Axiom Engine's `observe.ui_layout` projection
/// (`D:\rust_learn\crates\axiom-runtime\src\bound_ui.rs:1670-1776`, `P1.14`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LayoutObservation {
    pub screen: [f32; 2],
    pub scale: f32,
    pub regions: Vec<ObservedRegion>,
    pub panels: Vec<ObservedPanel>,
    pub widgets: Vec<ObservedWidget>,
    pub diagnostics: Vec<UiLayoutDiagnostic>,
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

/// Evaluates an Axiom gameplay `Condition` against `snapshot`.
pub fn eval_condition(cond: &Condition, snapshot: &UiRuntimeSnapshot) -> bool {
    match cond {
        Condition::Always {} => true,
        Condition::Eq { left, right } => {
            eval_operand(left, snapshot) == eval_operand(right, snapshot)
        }
        Condition::Ge { left, right } => {
            let l = eval_operand(left, snapshot).and_then(|s| s.as_f64());
            let r = eval_operand(right, snapshot).and_then(|s| s.as_f64());
            match (l, r) {
                (Some(a), Some(b)) => a >= b,
                _ => false,
            }
        }
        Condition::All { conditions } => conditions.iter().all(|c| eval_condition(c, snapshot)),
        Condition::Not { condition } => !eval_condition(condition, snapshot),
    }
}

fn eval_operand(op: &Operand, snapshot: &UiRuntimeSnapshot) -> Option<Scalar> {
    match op {
        Operand::Literal { value } => Some(value.clone()),
        Operand::Variable { id } => snapshot.variables.get(id).cloned(),
        Operand::Event { .. } => None,
        Operand::Animation { entity, field, .. } => {
            let fname = serde_json::to_string(field)
                .ok()
                .map(|s| s.trim_matches('"').to_string())
                .unwrap_or_default();
            snapshot
                .animation_reads
                .get(&(entity.clone(), fname))
                .cloned()
        }
    }
}

/// Looks up a localization key in `snapshot.locale`, falling back to `doc.locale`, `"en"`, or raw key.
pub fn localize(doc: &UiDocument, snapshot: &UiRuntimeSnapshot, key: &str) -> String {
    if !snapshot.locale.is_empty() {
        if let Some(v) = doc.catalogs.get(&snapshot.locale).and_then(|c| c.get(key)) {
            return v.clone();
        }
    }
    if let Some(v) = doc.catalogs.get(&doc.locale).and_then(|c| c.get(key)) {
        return v.clone();
    }
    if let Some(v) = doc.catalogs.get("en").and_then(|c| c.get(key)) {
        return v.clone();
    }
    key.to_string()
}

pub fn resolve_text_binding(
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    binding: &TextBinding,
) -> String {
    match binding {
        TextBinding::Key { id } => localize(doc, snapshot, id),
        TextBinding::Variable { id } => snapshot
            .variables
            .get(id)
            .map(Scalar::display_string)
            .unwrap_or_default(),
        TextBinding::LocalizedVariable { id } => match snapshot.variables.get(id) {
            Some(Scalar::Text(k)) => localize(doc, snapshot, k),
            Some(other) => other.display_string(),
            None => String::new(),
        },
        TextBinding::Speaker {} => {
            if snapshot.speaker.is_empty() {
                String::new()
            } else {
                localize(doc, snapshot, &snapshot.speaker)
            }
        }
        TextBinding::Line {} => {
            if snapshot.line.is_empty() {
                String::new()
            } else {
                localize(doc, snapshot, &snapshot.line)
            }
        }
        TextBinding::Ending {} => snapshot
            .ending
            .as_deref()
            .map(|k| localize(doc, snapshot, k))
            .unwrap_or_default(),
        TextBinding::Prompt {} => snapshot
            .prompt
            .as_deref()
            .map(|k| localize(doc, snapshot, k))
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
        let mut reg_node = IrNode::new("Column").with_id(format!("region_{}", region_name(reg)));
        for w in widgets {
            reg_node
                .children
                .push(lower_widget_ir(w, &expanded, snapshot));
        }
        root.children.push(reg_node);
    }

    if !bottom_unplaced.is_empty() {
        let mut doc_panel = IrNode::new("Column").with_id("legacy_document_panel");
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
    let expanded = doc.expand_templates()?;
    expanded.validate_expanded()?;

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

    // Determine which panels belong to pages (hidden unless page is open)
    let mut page_owned_panels: BTreeSet<&str> = BTreeSet::new();
    for page in expanded.pages.values() {
        for pid in &page.panels {
            page_owned_panels.insert(pid.as_str());
        }
    }

    let mut dl = DisplayList::new(viewport[0], viewport[1], ColorProfile::SrgbCompatibility);
    let mut obs = LayoutObservation {
        screen: [round_tenth(viewport[0]), round_tenth(viewport[1])],
        scale: (scale * 1000.0).round() / 1000.0,
        regions: Vec::new(),
        panels: Vec::new(),
        widgets: Vec::new(),
        diagnostics: Vec::new(),
    };

    // Base HUD root panels (not owned by any page), sorted by z then authored order
    let mut base_roots: Vec<(usize, &UiPanel)> = expanded
        .panels
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            !child_panels.contains(p.id.as_str()) && !page_owned_panels.contains(p.id.as_str())
        })
        .collect();
    base_roots.sort_by_key(|(idx, p)| (p.z.unwrap_or(0), *idx));

    for (_, panel) in base_roots {
        render_root_panel(
            panel,
            &expanded,
            snapshot,
            &panel_map,
            &widget_map,
            ref_size,
            viewport,
            scale,
            textures,
            &mut dl,
            &mut obs,
        );
    }

    // Legacy v1 regions & unplaced bottom document panel
    let mut region_groups: BTreeMap<Region, Vec<&Widget>> = BTreeMap::new();
    let mut unplaced: Vec<&Widget> = Vec::new();
    for w in &expanded.widgets {
        if placed_widgets.contains(w.id()) {
            continue;
        }
        if !widget_visible(w, &expanded, snapshot) {
            continue;
        }
        if let Some(&reg) = expanded.regions.get(w.id()) {
            region_groups.entry(reg).or_default().push(w);
        } else {
            unplaced.push(w);
        }
    }

    for (reg, widgets) in region_groups {
        let synthetic = UiPanel {
            id: format!("region_{}", region_name(reg)),
            anchor: reg,
            offset: region_default_margin(reg),
            width: Some(crate::uidoc::DocLength::Px(280.0)),
            height: None,
            layout: PanelLayout::Column,
            columns: None,
            gap: Some(6.0),
            z: None,
            style: None,
            children: widgets.iter().map(|w| w.id().to_string()).collect(),
        };
        let rect = layout_and_draw_panel(
            &synthetic,
            None,
            &expanded,
            snapshot,
            &panel_map,
            &widget_map,
            ref_size,
            viewport,
            scale,
            textures,
            true,
            &mut dl,
            &mut obs,
        );
        obs.regions.push(ObservedRegion {
            region: region_name(reg).to_string(),
            rect: round_rect(rect),
        });
    }

    if !unplaced.is_empty() {
        let synthetic = UiPanel {
            id: "legacy_bottom_panel".into(),
            anchor: Region::Bottom,
            offset: [0.0, -14.0],
            width: Some(crate::uidoc::DocLength::Px(
                (viewport[0] / scale - 40.0).min(880.0),
            )),
            height: None,
            layout: PanelLayout::Column,
            columns: None,
            gap: Some(8.0),
            z: None,
            style: None,
            children: unplaced.iter().map(|w| w.id().to_string()).collect(),
        };
        let rect = layout_and_draw_panel(
            &synthetic,
            None,
            &expanded,
            snapshot,
            &panel_map,
            &widget_map,
            ref_size,
            viewport,
            scale,
            textures,
            true,
            &mut dl,
            &mut obs,
        );
        obs.regions.push(ObservedRegion {
            region: "document".into(),
            rect: round_rect(rect),
        });
    }

    // Open pages in stack order (with modal dim scrim if page.modal == true)
    for page_id in &snapshot.open_pages {
        if let Some(page) = expanded.pages.get(page_id) {
            if page.modal {
                dl.push(DisplayCmd::DrawGeometry {
                    shape: shape_rect(Rect::new(0.0, 0.0, viewport[0], viewport[1]), 0.0),
                    fill: Some(PaintFill::Solid(Color::rgba(8, 10, 16, 150))),
                    stroke: None,
                    shadow: None,
                    antialias: false,
                });
            }
            let mut page_panels: Vec<(usize, &UiPanel)> = page
                .panels
                .iter()
                .enumerate()
                .filter_map(|(idx, pid)| panel_map.get(pid.as_str()).map(|p| (idx, *p)))
                .collect();
            page_panels.sort_by_key(|(idx, p)| (p.z.unwrap_or(0), *idx));
            for (_, panel) in page_panels {
                render_root_panel(
                    panel,
                    &expanded,
                    snapshot,
                    &panel_map,
                    &widget_map,
                    ref_size,
                    viewport,
                    scale,
                    textures,
                    &mut dl,
                    &mut obs,
                );
            }
        }
    }

    // Full-screen ScreenFade curtain + optional caption
    if let Some(fade) = &expanded.fade {
        let raw = snapshot
            .variables
            .get(&fade.variable)
            .and_then(Scalar::as_f64)
            .unwrap_or(0.0) as f32;
        let alpha = match fade.direction {
            FadeDirection::ToColor => raw.clamp(0.0, 1.0),
            FadeDirection::FromColor => (1.0 - raw).clamp(0.0, 1.0),
        };
        if alpha > 0.001 {
            let [r, g, b, a] = fade.color;
            let eff_a = ((a as f32) * alpha).round().clamp(0.0, 255.0) as u8;
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(Rect::new(0.0, 0.0, viewport[0], viewport[1]), 0.0),
                fill: Some(PaintFill::Solid(Color::rgba(r, g, b, eff_a))),
                stroke: None,
                shadow: None,
                antialias: false,
            });
            let caption_text = fade
                .caption_variable
                .as_ref()
                .and_then(|v| snapshot.variables.get(v))
                .map(Scalar::display_string)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    fade.caption
                        .as_deref()
                        .map(|k| localize(&expanded, snapshot, k))
                });
            if let Some(cap) = caption_text {
                let tc = fade
                    .caption_class
                    .as_deref()
                    .and_then(|c| expanded.theme.as_ref().and_then(|t| t.text.get(c)));
                let size = tc.and_then(|t| t.size).unwrap_or(28.0) * scale;
                let col = tc
                    .and_then(|t| t.color)
                    .map(rgba_color)
                    .unwrap_or(Color::WHITE);
                let faded_a = ((col.a as f32) * alpha).round().clamp(0.0, 255.0) as u8;
                dl.push(DisplayCmd::DrawGlyphRun {
                    font_family: "sans".into(),
                    text: cap,
                    x: viewport[0] * 0.5,
                    y: viewport[1] * 0.5,
                    size,
                    weight: 700,
                    color: Color::rgba(col.r, col.g, col.b, faded_a),
                    align: TextAlign::Center,
                    max_width: Some(viewport[0] * 0.8),
                    glyphs: Vec::new(),
                });
            }
        }
    }

    // Compute `observe.ui_layout` overlap & offscreen diagnostics (capped at 32)
    compute_layout_diagnostics(&mut obs, &expanded, &child_panels, &page_owned_panels);

    dl.validate()
        .map_err(|e| AdapterError::Core(format!("display list validation failed: {e}")))?;
    Ok((dl, obs))
}

#[allow(clippy::too_many_arguments)]
fn render_root_panel(
    panel: &UiPanel,
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    panel_map: &BTreeMap<&str, &UiPanel>,
    widget_map: &BTreeMap<&str, &Widget>,
    ref_size: [f32; 2],
    viewport: [f32; 2],
    scale: f32,
    textures: &BTreeMap<String, UploadedTextureInfo>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) {
    let rect = layout_and_draw_panel(
        panel, None, doc, snapshot, panel_map, widget_map, ref_size, viewport, scale, textures,
        false, dl, obs,
    );
    let parent_id = doc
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

#[allow(clippy::too_many_arguments)]
fn layout_and_draw_panel(
    panel: &UiPanel,
    forced_rect: Option<Rect>,
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    panel_map: &BTreeMap<&str, &UiPanel>,
    widget_map: &BTreeMap<&str, &Widget>,
    ref_size: [f32; 2],
    viewport: [f32; 2],
    scale: f32,
    textures: &BTreeMap<String, UploadedTextureInfo>,
    default_backdrop: bool,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) -> Rect {
    let style = panel
        .style
        .as_deref()
        .and_then(|s| doc.theme.as_ref().and_then(|t| t.panel.get(s)));
    let pad = style
        .and_then(|s| s.padding)
        .unwrap_or(if default_backdrop { 12.0 } else { 0.0 })
        * scale;
    let gap = panel.gap.unwrap_or(6.0) * scale;

    // Measure desired size in screen pixels
    let explicit_w = panel.width.map(|l| l.resolve(ref_size[0]) * scale);
    let explicit_h = panel.height.map(|l| l.resolve(ref_size[1]) * scale);
    let inner_max_w = explicit_w
        .map(|w| (w - pad * 2.0).max(40.0))
        .unwrap_or((viewport[0] * 0.72).max(160.0));

    let measured = measure_panel_content(
        panel,
        inner_max_w,
        gap,
        doc,
        snapshot,
        panel_map,
        widget_map,
        ref_size,
        scale,
    );

    let total_w = explicit_w.unwrap_or(measured.0 + pad * 2.0);
    let total_h = explicit_h.unwrap_or(measured.1 + pad * 2.0);

    let rect = forced_rect.unwrap_or_else(|| {
        anchor_rect(
            panel.anchor,
            [panel.offset[0] * scale, panel.offset[1] * scale],
            [total_w, total_h],
            viewport,
        )
    });

    // Draw panel fill & nine-slice frame
    if let Some(st) = style {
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
            draw_theme_frame(frame_id, rect, doc, textures, scale, dl);
        }
    } else if default_backdrop {
        dl.push(DisplayCmd::DrawGeometry {
            shape: shape_rect(rect, 8.0 * scale),
            fill: Some(PaintFill::Solid(Color::rgba(15, 20, 30, 215))),
            stroke: Some(StrokeStyle {
                color: Color::rgba(64, 86, 112, 220),
                width: (1.2 * scale).max(1.0),
            }),
            shadow: None,
            antialias: true,
        });
    }

    // Place children inside content box
    let inner = Rect::new(
        rect.x + pad,
        rect.y + pad,
        (rect.w - pad * 2.0).max(1.0),
        (rect.h - pad * 2.0).max(1.0),
    );

    let visible_children: Vec<&str> = panel
        .children
        .iter()
        .map(String::as_str)
        .filter(|ch| {
            panel_map.contains_key(*ch)
                || widget_map
                    .get(*ch)
                    .is_some_and(|w| widget_visible(w, doc, snapshot))
        })
        .collect();

    match panel.layout {
        PanelLayout::Column => {
            let mut cy = inner.y;
            for ch in visible_children {
                let (_, ch_h) = measure_child(
                    ch, inner.w, doc, snapshot, panel_map, widget_map, ref_size, scale,
                );
                let child_rect = Rect::new(inner.x, cy, inner.w, ch_h);
                draw_child(
                    ch, child_rect, doc, snapshot, panel_map, widget_map, ref_size, viewport,
                    scale, textures, dl, obs,
                );
                cy += ch_h + gap;
            }
        }
        PanelLayout::Row => {
            let mut cx = inner.x;
            let count = visible_children.len().max(1);
            let equal_w = ((inner.w - gap * (count - 1) as f32) / count as f32).max(24.0);
            for ch in visible_children {
                let (cw, ch_h) = measure_child(
                    ch, equal_w, doc, snapshot, panel_map, widget_map, ref_size, scale,
                );
                let w = if panel.width.is_some() {
                    equal_w
                } else {
                    cw.min(inner.w)
                };
                let child_rect = Rect::new(cx, inner.y, w, ch_h);
                draw_child(
                    ch, child_rect, doc, snapshot, panel_map, widget_map, ref_size, viewport,
                    scale, textures, dl, obs,
                );
                cx += w + gap;
            }
        }
        PanelLayout::Grid => {
            let cols = panel.columns.unwrap_or(2).max(1) as usize;
            let cell_w =
                ((inner.w - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(64.0 * scale);
            let mut row_y = inner.y;
            for chunk in visible_children.chunks(cols) {
                let mut row_h = 0.0f32;
                let mut heights = Vec::with_capacity(chunk.len());
                for &ch in chunk {
                    let (_, h) = measure_child(
                        ch, cell_w, doc, snapshot, panel_map, widget_map, ref_size, scale,
                    );
                    row_h = row_h.max(h);
                    heights.push(h);
                }
                for (col_idx, &ch) in chunk.iter().enumerate() {
                    let cx = inner.x + col_idx as f32 * (cell_w + gap);
                    let child_rect = Rect::new(cx, row_y, cell_w, heights[col_idx].max(row_h));
                    draw_child(
                        ch, child_rect, doc, snapshot, panel_map, widget_map, ref_size, viewport,
                        scale, textures, dl, obs,
                    );
                }
                row_y += row_h + gap;
            }
        }
        PanelLayout::Stack => {
            for ch in visible_children {
                let (cw, ch_h) = measure_child(
                    ch, inner.w, doc, snapshot, panel_map, widget_map, ref_size, scale,
                );
                let child_rect = Rect::new(inner.x, inner.y, cw.min(inner.w), ch_h);
                draw_child(
                    ch, child_rect, doc, snapshot, panel_map, widget_map, ref_size, viewport,
                    scale, textures, dl, obs,
                );
            }
        }
    }

    rect
}

#[allow(clippy::too_many_arguments)]
fn draw_child(
    ch: &str,
    rect: Rect,
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    panel_map: &BTreeMap<&str, &UiPanel>,
    widget_map: &BTreeMap<&str, &Widget>,
    ref_size: [f32; 2],
    viewport: [f32; 2],
    scale: f32,
    textures: &BTreeMap<String, UploadedTextureInfo>,
    dl: &mut DisplayList,
    obs: &mut LayoutObservation,
) {
    if let Some(sub) = panel_map.get(ch) {
        let r = layout_and_draw_panel(
            sub,
            Some(rect),
            doc,
            snapshot,
            panel_map,
            widget_map,
            ref_size,
            viewport,
            scale,
            textures,
            false,
            dl,
            obs,
        );
        let parent_id = doc
            .panels
            .iter()
            .find(|p| p.children.iter().any(|c| c == &sub.id))
            .map(|p| p.id.clone());
        obs.panels.push(ObservedPanel {
            id: sub.id.clone(),
            parent: parent_id,
            rect: round_rect(r),
        });
    } else if let Some(w) = widget_map.get(ch) {
        draw_widget(w, rect, doc, snapshot, scale, textures, dl);
        let parent_id = doc
            .panels
            .iter()
            .find(|p| p.children.iter().any(|c| c == w.id()))
            .map(|p| p.id.clone());
        obs.widgets.push(ObservedWidget {
            id: w.id().to_string(),
            panel: parent_id,
            rect: round_rect(rect),
        });
    }
}

fn draw_widget(
    widget: &Widget,
    rect: Rect,
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    scale: f32,
    textures: &BTreeMap<String, UploadedTextureInfo>,
    dl: &mut DisplayList,
) {
    let class_name = doc.classes.get(widget.id()).map(String::as_str);
    match widget {
        Widget::Text { id, binding, .. } => {
            let text = resolve_text_binding(doc, snapshot, binding);
            if text.is_empty() {
                return;
            }
            let tc = class_name.and_then(|c| doc.theme.as_ref().and_then(|t| t.text.get(c)));
            let style_preset = doc.styles.get(id);
            let size = tc
                .and_then(|t| t.size)
                .unwrap_or_else(|| preset_font_size(style_preset))
                * scale;
            let color = tc
                .and_then(|t| t.color)
                .map(rgba_color)
                .unwrap_or_else(|| preset_text_color(style_preset));
            let baseline_y = rect.y + size * 0.92;
            let font_family = tc
                .and_then(|t| t.font.as_deref())
                .unwrap_or("sans-serif")
                .to_string();
            if let Some(shadow) = tc.and_then(|t| t.shadow) {
                dl.push(DisplayCmd::DrawGlyphRun {
                    font_family: font_family.clone(),
                    text: text.clone(),
                    x: rect.x + 2.0 * scale,
                    y: baseline_y + 2.0 * scale,
                    size,
                    weight: 600,
                    color: rgba_color(shadow),
                    align: TextAlign::Left,
                    max_width: Some(rect.w),
                    glyphs: Vec::new(),
                });
            }
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family,
                text,
                x: rect.x,
                y: baseline_y,
                size,
                weight: 600,
                color,
                align: TextAlign::Left,
                max_width: Some(rect.w),
                glyphs: Vec::new(),
            });
        }
        Widget::Button { text, .. } => {
            let label = localize(doc, snapshot, text);
            draw_button_visual(rect, &label, class_name, doc, textures, scale, dl);
        }
        Widget::Choices { .. } => {
            let gap = 6.0 * scale;
            let n = snapshot.choices.len().max(1);
            let btn_h = ((rect.h - gap * (n - 1) as f32) / n as f32).max(28.0 * scale);
            for (i, (_, ctext)) in snapshot.choices.iter().enumerate() {
                let label = localize(doc, snapshot, ctext);
                let brect = Rect::new(rect.x, rect.y + i as f32 * (btn_h + gap), rect.w, btn_h);
                draw_button_visual(brect, &label, class_name, doc, textures, scale, dl);
            }
        }
        Widget::Image { image, .. } => {
            if let Some(tex) = textures.get(image) {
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
            variable,
            max,
            vertical,
            marks,
            label,
            ..
        } => {
            let pc = class_name.and_then(|c| doc.theme.as_ref().and_then(|t| t.progress.get(c)));
            let val = snapshot
                .variables
                .get(variable)
                .and_then(Scalar::as_f64)
                .unwrap_or(0.0);
            let frac = if *max > 0.0 {
                (val / *max).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let track_col = pc
                .and_then(|p| p.track)
                .map(rgba_color)
                .unwrap_or_else(|| Color::rgba(26, 34, 46, 235));
            let fill_col = pc
                .and_then(|p| p.fill)
                .map(rgba_color)
                .unwrap_or_else(|| Color::rgba(78, 198, 178, 255));
            let mark_col = pc
                .and_then(|p| p.mark)
                .map(rgba_color)
                .unwrap_or(Color::WHITE);
            let corner = pc.and_then(|p| p.corner).unwrap_or(4.0) * scale;

            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(rect, corner),
                fill: Some(PaintFill::Solid(track_col)),
                stroke: Some(StrokeStyle {
                    color: Color::rgba(72, 92, 114, 180),
                    width: 1.0,
                }),
                shadow: None,
                antialias: true,
            });
            let fill_rect = if *vertical {
                let fh = rect.h * frac;
                Rect::new(rect.x, rect.y + (rect.h - fh), rect.w, fh)
            } else {
                Rect::new(rect.x, rect.y, rect.w * frac, rect.h)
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
                    let my = rect.y + rect.h * (1.0 - m);
                    dl.push(DisplayCmd::DrawLine {
                        x1: rect.x,
                        y1: my,
                        x2: rect.x + rect.w,
                        y2: my,
                        stroke: StrokeStyle {
                            color: mark_col,
                            width: 1.5,
                        },
                    });
                } else {
                    let mx = rect.x + rect.w * m;
                    dl.push(DisplayCmd::DrawLine {
                        x1: mx,
                        y1: rect.y,
                        x2: mx,
                        y2: rect.y + rect.h,
                        stroke: StrokeStyle {
                            color: mark_col,
                            width: 1.5,
                        },
                    });
                }
            }
            if pc.and_then(|p| p.value).unwrap_or(true) {
                let pct_text = match label {
                    Some(k) => format!(
                        "{} {}%",
                        localize(doc, snapshot, k),
                        (frac * 100.0).round() as i32
                    ),
                    None => format!("{}%", (frac * 100.0).round() as i32),
                };
                dl.push(DisplayCmd::DrawGlyphRun {
                    font_family: "sans".into(),
                    text: pct_text,
                    x: rect.x + rect.w * 0.5,
                    y: rect.y + rect.h * 0.72,
                    size: (12.0 * scale).max(10.0),
                    weight: 600,
                    color: Color::WHITE,
                    align: TextAlign::Center,
                    max_width: Some(rect.w),
                    glyphs: Vec::new(),
                });
            }
        }
        Widget::Slider {
            id,
            text,
            min,
            max,
            variable,
            value,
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
            let frac = if max > min {
                ((current - min) / (max - min)).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let label = format!("{}: {:.2}", localize(doc, snapshot, text), current);
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: "sans".into(),
                text: label,
                x: rect.x,
                y: rect.y + 13.0 * scale,
                size: 13.0 * scale,
                weight: 500,
                color: Color::rgba(226, 232, 240, 255),
                align: TextAlign::Left,
                max_width: Some(rect.w),
                glyphs: Vec::new(),
            });
            let track_y = rect.y + 22.0 * scale;
            let track_h = 8.0 * scale;
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(Rect::new(rect.x, track_y, rect.w, track_h), 4.0 * scale),
                fill: Some(PaintFill::Solid(Color::rgba(36, 44, 58, 255))),
                stroke: None,
                shadow: None,
                antialias: true,
            });
            let fill_w = rect.w * frac;
            if fill_w > 0.5 {
                dl.push(DisplayCmd::DrawGeometry {
                    shape: shape_rect(Rect::new(rect.x, track_y, fill_w, track_h), 4.0 * scale),
                    fill: Some(PaintFill::Solid(Color::rgba(94, 184, 244, 255))),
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
                fill: Some(PaintFill::Solid(Color::WHITE)),
                stroke: Some(StrokeStyle {
                    color: Color::rgba(24, 32, 44, 255),
                    width: 1.5,
                }),
                shadow: None,
                antialias: true,
            });
        }
    }
}

fn draw_button_visual(
    rect: Rect,
    label: &str,
    class_name: Option<&str>,
    doc: &UiDocument,
    textures: &BTreeMap<String, UploadedTextureInfo>,
    scale: f32,
    dl: &mut DisplayList,
) {
    let bc = class_name.and_then(|c| doc.theme.as_ref().and_then(|t| t.button.get(c)));
    if let Some(bc) = bc {
        if let Some(fill) = bc.normal.fill {
            dl.push(DisplayCmd::DrawGeometry {
                shape: shape_rect(rect, 6.0 * scale),
                fill: Some(PaintFill::Solid(rgba_color(fill))),
                stroke: None,
                shadow: None,
                antialias: true,
            });
        }
        if let Some(frame_id) = &bc.normal.frame {
            draw_theme_frame(frame_id, rect, doc, textures, scale, dl);
        } else if bc.normal.fill.is_none() {
            draw_default_button_bg(rect, scale, dl);
        }
    } else {
        draw_default_button_bg(rect, scale, dl);
    }

    let size = bc.and_then(|b| b.size).unwrap_or(14.0) * scale;
    let font_family = bc
        .and_then(|b| b.font.as_deref())
        .unwrap_or("sans-serif")
        .to_string();
    let text_col = bc
        .and_then(|b| b.normal.text)
        .map(rgba_color)
        .unwrap_or_else(|| Color::rgba(242, 236, 224, 255));
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family,
        text: label.to_string(),
        x: rect.x + rect.w * 0.5,
        y: rect.y + (rect.h + size * 0.72) * 0.5,
        size,
        weight: 600,
        color: text_col,
        align: TextAlign::Center,
        max_width: Some((rect.w - 12.0 * scale).max(8.0)),
        glyphs: Vec::new(),
    });
}

fn draw_default_button_bg(rect: Rect, scale: f32, dl: &mut DisplayList) {
    dl.push(DisplayCmd::DrawGeometry {
        shape: shape_rect(rect, 6.0 * scale),
        fill: Some(PaintFill::Solid(Color::rgba(34, 44, 62, 235))),
        stroke: Some(StrokeStyle {
            color: Color::rgba(102, 134, 174, 230),
            width: 1.2 * scale,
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
    // Stylized RPG/HUD nine-slice fallback when texture image is not uploaded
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

#[allow(clippy::too_many_arguments)]
fn measure_panel_content(
    panel: &UiPanel,
    max_w: f32,
    gap: f32,
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    panel_map: &BTreeMap<&str, &UiPanel>,
    widget_map: &BTreeMap<&str, &Widget>,
    ref_size: [f32; 2],
    scale: f32,
) -> (f32, f32) {
    let visible: Vec<&str> = panel
        .children
        .iter()
        .map(String::as_str)
        .filter(|ch| {
            panel_map.contains_key(*ch)
                || widget_map
                    .get(*ch)
                    .is_some_and(|w| widget_visible(w, doc, snapshot))
        })
        .collect();
    if visible.is_empty() {
        return (40.0 * scale, 24.0 * scale);
    }
    match panel.layout {
        PanelLayout::Column => {
            let mut w = 0.0f32;
            let mut h = 0.0f32;
            for (i, ch) in visible.iter().enumerate() {
                let (cw, ch_h) = measure_child(
                    ch, max_w, doc, snapshot, panel_map, widget_map, ref_size, scale,
                );
                w = w.max(cw);
                h += ch_h;
                if i + 1 < visible.len() {
                    h += gap;
                }
            }
            (w, h)
        }
        PanelLayout::Row => {
            let mut w = 0.0f32;
            let mut h = 0.0f32;
            for (i, ch) in visible.iter().enumerate() {
                let (cw, ch_h) = measure_child(
                    ch, max_w, doc, snapshot, panel_map, widget_map, ref_size, scale,
                );
                w += cw;
                if i + 1 < visible.len() {
                    w += gap;
                }
                h = h.max(ch_h);
            }
            (w, h)
        }
        PanelLayout::Grid => {
            let cols = panel.columns.unwrap_or(2).max(1) as usize;
            let cell_w = (96.0 * scale).min(max_w / cols as f32).max(76.0 * scale);
            let mut total_h = 0.0f32;
            let rows = visible.len().div_ceil(cols);
            for (r, chunk) in visible.chunks(cols).enumerate() {
                let mut rh = 0.0f32;
                for &ch in chunk {
                    let (_, ch_h) = measure_child(
                        ch, cell_w, doc, snapshot, panel_map, widget_map, ref_size, scale,
                    );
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
            for ch in visible {
                let (cw, ch_h) = measure_child(
                    ch, max_w, doc, snapshot, panel_map, widget_map, ref_size, scale,
                );
                w = w.max(cw);
                h = h.max(ch_h);
            }
            (w, h)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn measure_child(
    ch: &str,
    max_w: f32,
    doc: &UiDocument,
    snapshot: &UiRuntimeSnapshot,
    panel_map: &BTreeMap<&str, &UiPanel>,
    widget_map: &BTreeMap<&str, &Widget>,
    ref_size: [f32; 2],
    scale: f32,
) -> (f32, f32) {
    if let Some(sub) = panel_map.get(ch) {
        let pad = sub
            .style
            .as_deref()
            .and_then(|s| doc.theme.as_ref().and_then(|t| t.panel.get(s)))
            .and_then(|s| s.padding)
            .unwrap_or(0.0)
            * scale;
        let gap = sub.gap.unwrap_or(6.0) * scale;
        let (mw, mh) = measure_panel_content(
            sub,
            (max_w - pad * 2.0).max(24.0),
            gap,
            doc,
            snapshot,
            panel_map,
            widget_map,
            ref_size,
            scale,
        );
        let w = sub
            .width
            .map(|l| l.resolve(ref_size[0]) * scale)
            .unwrap_or(mw + pad * 2.0);
        let h = sub
            .height
            .map(|l| l.resolve(ref_size[1]) * scale)
            .unwrap_or(mh + pad * 2.0);
        return (w, h);
    }
    if let Some(w) = widget_map.get(ch) {
        let cls = doc.classes.get(w.id()).map(String::as_str);
        return match w {
            Widget::Text { id, binding, .. } => {
                let text = resolve_text_binding(doc, snapshot, binding);
                let size = cls
                    .and_then(|c| doc.theme.as_ref().and_then(|t| t.text.get(c)))
                    .and_then(|t| t.size)
                    .unwrap_or_else(|| preset_font_size(doc.styles.get(id)))
                    * scale;
                let est_units: f32 = text
                    .chars()
                    .map(|c| {
                        if c.is_ascii_whitespace() || c == '.' || c == ',' || c == ':' || c == '/' {
                            0.35
                        } else if c.is_ascii() {
                            0.55
                        } else {
                            1.0
                        }
                    })
                    .sum();
                let est_w = (est_units * size + 4.0 * scale).min(max_w).max(size);
                (est_w, size * 1.35)
            }
            Widget::Button { text, .. } => {
                let label = localize(doc, snapshot, text);
                let bc = cls.and_then(|c| doc.theme.as_ref().and_then(|t| t.button.get(c)));
                let size = bc.and_then(|b| b.size).unwrap_or(14.0) * scale;
                let pad = bc.and_then(|b| b.padding).unwrap_or(8.0) * scale;
                let w = (label.chars().count() as f32 * size * 0.68 + pad * 2.4)
                    .max(76.0 * scale)
                    .min(max_w);
                (w, size + pad * 2.0)
            }
            Widget::Choices { .. } => {
                let n = snapshot.choices.len();
                let h = if n == 0 {
                    0.0
                } else {
                    n as f32 * 34.0 * scale + (n - 1) as f32 * 6.0 * scale
                };
                (max_w, h)
            }
            Widget::Image { .. } => (max_w.min(240.0 * scale), 120.0 * scale),
            Widget::Progress { vertical, .. } => {
                let pc = cls.and_then(|c| doc.theme.as_ref().and_then(|t| t.progress.get(c)));
                let h = pc.and_then(|p| p.height).unwrap_or(18.0) * scale;
                let len = pc.and_then(|p| p.length).unwrap_or(120.0) * scale;
                if *vertical {
                    (h, len)
                } else {
                    (max_w, h)
                }
            }
            Widget::Slider { .. } => (max_w, 36.0 * scale),
        };
    }
    (0.0, 0.0)
}

fn widget_visible(w: &Widget, doc: &UiDocument, snapshot: &UiRuntimeSnapshot) -> bool {
    match w {
        Widget::Text { binding, when, .. } => {
            eval_condition(when, snapshot)
                && !resolve_text_binding(doc, snapshot, binding).is_empty()
        }
        Widget::Button { when, .. }
        | Widget::Progress { when, .. }
        | Widget::Slider { when, .. } => eval_condition(when, snapshot),
        Widget::Choices { .. } => !snapshot.choices.is_empty(),
        Widget::Image { .. } => true,
    }
}

fn anchor_rect(anchor: Region, offset: [f32; 2], size: [f32; 2], vp: [f32; 2]) -> Rect {
    let x = match anchor {
        Region::TopLeft | Region::Left | Region::BottomLeft => offset[0],
        Region::Top | Region::Center | Region::Bottom => (vp[0] - size[0]) * 0.5 + offset[0],
        Region::TopRight | Region::Right | Region::BottomRight => vp[0] - size[0] + offset[0],
    };
    let y = match anchor {
        Region::TopLeft | Region::Top | Region::TopRight => offset[1],
        Region::Left | Region::Center | Region::Right => (vp[1] - size[1]) * 0.5 + offset[1],
        Region::BottomLeft | Region::Bottom | Region::BottomRight => vp[1] - size[1] + offset[1],
    };
    Rect::new(x, y, size[0], size[1])
}

fn region_default_margin(reg: Region) -> [f32; 2] {
    match reg {
        Region::TopLeft => [14.0, 14.0],
        Region::Top => [0.0, 14.0],
        Region::TopRight => [-14.0, 14.0],
        Region::Left => [14.0, 0.0],
        Region::Center => [0.0, 0.0],
        Region::Right => [-14.0, 0.0],
        Region::BottomLeft => [14.0, -14.0],
        Region::Bottom => [0.0, -14.0],
        Region::BottomRight => [-14.0, -14.0],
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

fn preset_font_size(style: Option<&TextStyle>) -> f32 {
    match style {
        Some(TextStyle::Title) => 24.0,
        Some(TextStyle::Heading) => 18.0,
        Some(TextStyle::Banner) => 16.0,
        Some(TextStyle::Value) => 18.0,
        Some(TextStyle::Label) => 13.0,
        Some(TextStyle::Muted) => 12.0,
        None => 15.0,
    }
}

fn preset_text_color(style: Option<&TextStyle>) -> Color {
    match style {
        Some(TextStyle::Title) => Color::rgba(246, 240, 214, 255),
        Some(TextStyle::Heading) => Color::rgba(136, 224, 214, 255),
        Some(TextStyle::Banner) => Color::rgba(255, 198, 108, 255),
        Some(TextStyle::Value) => Color::WHITE,
        Some(TextStyle::Label) => Color::rgba(186, 198, 216, 255),
        Some(TextStyle::Muted) => Color::rgba(138, 150, 168, 255),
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
    page_owned_panels: &BTreeSet<&str>,
) {
    let vp = obs.screen;
    let mut push_diag = |diag: UiLayoutDiagnostic| {
        if obs.diagnostics.len() < MAX_LAYOUT_DIAGNOSTICS {
            obs.diagnostics.push(diag);
        }
    };

    // 1. Check ALL regions, panels, AND widgets for ui_offscreen (`bound_ui.rs:1725`)
    let mut named: Vec<(String, [f32; 4])> = Vec::new();
    for r in &obs.regions {
        named.push((format!("region:{}", r.region), r.rect));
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
        .map(|r| (format!("region:{}", r.region), r.rect))
        .chain(
            obs.panels
                .iter()
                .filter(|p| {
                    !child_panels.contains(p.id.as_str())
                        && !page_owned_panels.contains(p.id.as_str())
                })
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
