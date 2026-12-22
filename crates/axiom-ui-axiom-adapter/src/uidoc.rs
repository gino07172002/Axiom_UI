//! Exact schema mirror of Axiom Game Engine's `ui.document` v1 & v2, `RuntimeCommand`,
//! `UiTheme`, `UiPanel`, `UiPage`, `UiTemplate`/`UiUse`, `UiEffect`, and `ScreenFade`.
//!
//! Kept self-contained inside `axiom-ui-axiom-adapter` so `axiom-ui-core` stays 100%
//! engine-agnostic (`ARCH-01`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

pub const MAX_FRAMES: usize = 32;
pub const MAX_PANEL_STYLES: usize = 32;
pub const MAX_PANELS: usize = 32;
pub const MAX_PANEL_CHILDREN: usize = 64;
pub const MAX_PANEL_DEPTH: usize = 4;
pub const MAX_PAGES: usize = 8;
pub const MAX_UI_EFFECTS: usize = 64;
pub const MAX_UI_EFFECT_TICKS: u32 = 1200;
pub const MAX_TEMPLATES: usize = 16;
pub const MAX_TEMPLATE_WIDGETS: usize = 16;
pub const MAX_PARAMS: usize = 8;
pub const MAX_USES: usize = 32;
pub const MAX_INSTANCES: usize = 32;
pub const MAX_EXPANDED_WIDGETS: usize = 96;
pub const MAX_BATCH: usize = 16;

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("missing /resources/ui.document in world JSON")]
    MissingUiDocument,
    #[error("validation error at {path}: {message}")]
    Validation { path: String, message: String },
    #[error("core error: {0}")]
    Core(String),
}

impl AdapterError {
    pub fn validation(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Validation {
            path: path.into(),
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Scalar {
    Bool(bool),
    Int(i64),
    Number(f64),
    Text(String),
}

impl Scalar {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Scalar::Int(i) => Some(*i as f64),
            Scalar::Number(n) => Some(*n),
            Scalar::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Scalar::Text(_) => None,
        }
    }

    pub fn display_string(&self) -> String {
        match self {
            Scalar::Bool(b) => b.to_string(),
            Scalar::Int(i) => i.to_string(),
            Scalar::Number(n) => {
                if (n - n.round()).abs() < 1e-6 {
                    format!("{}", n.round() as i64)
                } else {
                    format!("{n:.2}")
                }
            }
            Scalar::Text(s) => s.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnimationField {
    Clip,
    Time,
    Normalized,
    Speed,
    Playing,
    Finished,
    State,
    Param,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operand {
    Literal {
        value: Scalar,
    },
    Variable {
        id: String,
    },
    Event {
        field: String,
    },
    Animation {
        entity: String,
        field: AnimationField,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        param: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Condition {
    Always {},
    Eq { left: Operand, right: Operand },
    Ge { left: Operand, right: Operand },
    All { conditions: Vec<Condition> },
    Not { condition: Box<Condition> },
}

impl Default for Condition {
    fn default() -> Self {
        Self::Always {}
    }
}

fn is_always(c: &Condition) -> bool {
    matches!(c, Condition::Always {})
}
fn is_false(v: &bool) -> bool {
    !*v
}
fn is_true(v: &bool) -> bool {
    *v
}
fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuntimeCommand {
    Call {
        capability: String,
        action: String,
        #[serde(default)]
        args: Value,
    },
    Choose {
        node: String,
        choice: String,
    },
    Emit {
        event: String,
        #[serde(default)]
        fields: BTreeMap<String, Scalar>,
    },
    Locale {
        locale: String,
    },
    Batch {
        commands: Vec<RuntimeCommand>,
    },
    Slide {
        widget: String,
        value: f64,
    },
    Open {
        page: String,
    },
    Close {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page: Option<String>,
    },
    Setting {
        key: String,
        #[serde(default, skip_serializing_if = "Value::is_null")]
        value: Value,
    },
    /// Host-owned UI action (e.g. `"save"`, `"load"`, `"quit"`) without faking a gameplay command (`A7`, `G-32`).
    Host {
        action: String,
    },
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Chrome {
    #[default]
    Full,
    Compact,
}

fn is_full(c: &Chrome) -> bool {
    *c == Chrome::Full
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TextStyle {
    Title,
    Heading,
    Banner,
    Value,
    Label,
    Muted,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Region {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FadeDirection {
    #[default]
    ToColor,
    FromColor,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ScreenFade {
    pub variable: String,
    pub color: [u8; 4],
    #[serde(default)]
    pub ticks: u32,
    #[serde(default)]
    pub direction: FadeDirection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_variable: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_class: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    #[default]
    Linear,
    Step,
    EaseIn,
    EaseOut,
    EaseInOut,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UiEffectKind {
    FadeIn,
    FadeOut,
    SlideIn,
    SlideOut,
    ScaleIn,
    ScaleOut,
    Pulse,
    Shake,
    NumberRoll,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UiTrigger {
    Show,
    Hide,
    Change,
    Event,
    When,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SlideDirection {
    #[default]
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UiEffect {
    pub id: String,
    pub widget: String,
    pub kind: UiEffectKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<UiTrigger>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    #[serde(default, skip_serializing_if = "is_always")]
    pub when: Condition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticks: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<Ease>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<SlideDirection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TextBinding {
    Key { id: String },
    Variable { id: String },
    LocalizedVariable { id: String },
    Speaker {},
    Line {},
    Ending {},
    Prompt {},
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressFlash {
    pub at: f64,
    #[serde(default = "default_flash_hz")]
    pub hz: f64,
}
fn default_flash_hz() -> f64 {
    5.0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Widget {
    Text {
        id: String,
        binding: TextBinding,
        #[serde(default)]
        when: Condition,
    },
    Button {
        id: String,
        text: String,
        command: RuntimeCommand,
        #[serde(default)]
        when: Condition,
    },
    Choices {
        id: String,
    },
    Image {
        id: String,
        image: String,
    },
    Progress {
        id: String,
        variable: String,
        max: f64,
        #[serde(default, skip_serializing_if = "is_always")]
        when: Condition,
        #[serde(default, skip_serializing_if = "is_false")]
        vertical: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        marks: Vec<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flash: Option<ProgressFlash>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Slider {
        id: String,
        text: String,
        min: f64,
        max: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        variable: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<RuntimeCommand>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arg: Option<String>,
        #[serde(default)]
        when: Condition,
    },
}

impl Widget {
    pub fn id(&self) -> &str {
        match self {
            Widget::Text { id, .. }
            | Widget::Button { id, .. }
            | Widget::Choices { id }
            | Widget::Image { id, .. }
            | Widget::Progress { id, .. }
            | Widget::Slider { id, .. } => id,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UiScale {
    #[default]
    FitHeight,
    FitWidth,
    Fit,
    None,
}

impl UiScale {
    pub fn factor(self, reference: [f32; 2], screen: [f32; 2]) -> f32 {
        let [rw, rh] = [reference[0].max(1.0), reference[1].max(1.0)];
        let f = match self {
            UiScale::FitHeight => screen[1] / rh,
            UiScale::FitWidth => screen[0] / rw,
            UiScale::Fit => (screen[0] / rw).min(screen[1] / rh),
            UiScale::None => 1.0,
        };
        if f.is_finite() {
            f.clamp(0.1, 8.0)
        } else {
            1.0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DocLength {
    Px(f32),
    Percent(f32),
}

impl DocLength {
    pub fn resolve(self, of: f32) -> f32 {
        match self {
            DocLength::Px(v) => v,
            DocLength::Percent(p) => of * p / 100.0,
        }
    }
}

impl Serialize for DocLength {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            DocLength::Px(v) => s.serialize_f32(*v),
            DocLength::Percent(p) => s.serialize_str(&format!("{p}%")),
        }
    }
}

impl<'de> Deserialize<'de> for DocLength {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Number(f32),
            Text(String),
        }
        match Raw::deserialize(d)? {
            Raw::Number(v) => Ok(DocLength::Px(v)),
            Raw::Text(t) if t.ends_with('%') => {
                let n = t
                    .trim_end_matches('%')
                    .trim()
                    .parse::<f32>()
                    .map_err(serde::de::Error::custom)?;
                Ok(DocLength::Percent(n))
            }
            Raw::Text(t) => Err(serde::de::Error::custom(format!(
                "length '{t}' must be pixels or percentage"
            ))),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PanelLayout {
    #[default]
    Column,
    Row,
    Grid,
    Stack,
    /// Horizontal wrapping flow (`A1`, `G-40`, `doc.flow`).
    Wrap,
}

fn is_column(l: &PanelLayout) -> bool {
    *l == PanelLayout::Column
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FrameCenter {
    #[default]
    Stretch,
    Tile,
    Hidden,
}

fn is_stretch(c: &FrameCenter) -> bool {
    *c == FrameCenter::Stretch
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UiFont {
    pub path: String,
    pub license: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TextClass {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<[u8; 4]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ButtonLook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<[u8; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<[u8; 4]>,
}

impl ButtonLook {
    pub fn is_empty(&self) -> bool {
        self.frame.is_none() && self.fill.is_none() && self.text.is_none()
    }
    pub fn over(&self, base: &ButtonLook) -> ButtonLook {
        ButtonLook {
            frame: self.frame.clone().or_else(|| base.frame.clone()),
            fill: self.fill.or(base.fill),
            text: self.text.or(base.text),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ButtonClass {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<f32>,
    #[serde(default, skip_serializing_if = "ButtonLook::is_empty")]
    pub normal: ButtonLook,
    #[serde(default, skip_serializing_if = "ButtonLook::is_empty")]
    pub hover: ButtonLook,
    #[serde(default, skip_serializing_if = "ButtonLook::is_empty")]
    pub pressed: ButtonLook,
    #[serde(default, skip_serializing_if = "ButtonLook::is_empty")]
    pub disabled: ButtonLook,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ProgressClass {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<[u8; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<[u8; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<[u8; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PromptTheme {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct NameplateTheme {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_from: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_beyond: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UiFrame {
    pub image: String,
    pub slice: [u16; 4],
    #[serde(default, skip_serializing_if = "is_stretch")]
    pub center: FrameCenter,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PanelStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<[u8; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UiTheme {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub frames: BTreeMap<String, UiFrame>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub panel: BTreeMap<String, PanelStyle>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub text: BTreeMap<String, TextClass>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub button: BTreeMap<String, ButtonClass>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fonts: BTreeMap<String, UiFont>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<UiScale>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nameplate: Option<NameplateTheme>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub progress: BTreeMap<String, ProgressClass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<PromptTheme>,
}

impl UiTheme {
    pub fn scale_factor(&self, screen: [f32; 2]) -> f32 {
        match self.reference {
            Some(r) => self.scale.unwrap_or_default().factor(r, screen),
            None => 1.0,
        }
    }
}

fn is_origin(o: &[f32; 2]) -> bool {
    *o == [0.0, 0.0]
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UiPanel {
    pub id: String,
    pub anchor: Region,
    #[serde(default, skip_serializing_if = "is_origin")]
    pub offset: [f32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<DocLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<DocLength>,
    #[serde(default, skip_serializing_if = "is_column")]
    pub layout: PanelLayout,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default)]
    pub children: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UiPage {
    pub panels: Vec<String>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub modal: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub pause: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub escape: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UiTemplate {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<String>,
    pub widgets: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UiUse {
    pub id: String,
    pub template: String,
    pub instances: Vec<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UiDocument {
    #[serde(default, skip_serializing_if = "is_false")]
    pub flow: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub session_controls: bool,
    pub locale: String,
    pub catalogs: BTreeMap<String, BTreeMap<String, String>>,
    pub widgets: Vec<Widget>,
    #[serde(default)]
    pub images: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub regions: BTreeMap<String, Region>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub styles: BTreeMap<String, TextStyle>,
    #[serde(default, skip_serializing_if = "is_full")]
    pub chrome: Chrome,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<UiEffect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade: Option<ScreenFade>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<UiTheme>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panels: Vec<UiPanel>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub templates: BTreeMap<String, UiTemplate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<UiUse>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pages: BTreeMap<String, UiPage>,
}

impl UiDocument {
    /// Extracts `/resources/ui.document` from a full Axiom `world.json` string.
    pub fn from_world_json(world_json: &str) -> Result<Self, AdapterError> {
        let v: Value = serde_json::from_str(world_json)?;
        let ui = v
            .get("resources")
            .and_then(|r| r.get("ui.document"))
            .ok_or(AdapterError::MissingUiDocument)?;
        Ok(serde_json::from_value(ui.clone())?)
    }

    /// Expands `templates` + `uses` into ordinary widgets/panels/classes (exact Axiom M5 semantics).
    pub fn expand_templates(&self) -> Result<Self, AdapterError> {
        if self.widgets.len() > MAX_EXPANDED_WIDGETS {
            return Err(AdapterError::validation(
                "/resources/ui.document/widgets",
                format!(
                    "{} widgets exceeds limit {MAX_EXPANDED_WIDGETS}",
                    self.widgets.len()
                ),
            ));
        }
        if self.templates.is_empty() && self.uses.is_empty() {
            return Ok(self.clone());
        }
        if self.templates.len() > MAX_TEMPLATES || self.uses.len() > MAX_USES {
            return Err(AdapterError::validation(
                "/resources/ui.document/templates",
                format!("at most {MAX_TEMPLATES} templates and {MAX_USES} uses"),
            ));
        }

        // Exact Axiom `ui_template.rs` per-template validation (`P2.10`)
        let is_valid_id = |s: &str| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        };
        let is_valid_param_value = |s: &str| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/'))
        };
        for (id, t) in &self.templates {
            let path = format!("/resources/ui.document/templates/{id}");
            if !is_valid_id(id) {
                return Err(AdapterError::validation(
                    path,
                    format!("invalid template id '{id}'"),
                ));
            }
            if t.widgets.is_empty() || t.widgets.len() > MAX_TEMPLATE_WIDGETS {
                return Err(AdapterError::validation(
                    format!("{path}/widgets"),
                    format!("a template has 1..={MAX_TEMPLATE_WIDGETS} widgets"),
                ));
            }
            if t.params.len() > MAX_PARAMS {
                return Err(AdapterError::validation(
                    format!("{path}/params"),
                    format!("at most {MAX_PARAMS} parameters"),
                ));
            }
            for p in &t.params {
                if !is_valid_id(p) {
                    return Err(AdapterError::validation(
                        format!("{path}/params"),
                        format!("invalid parameter name '{p}'"),
                    ));
                }
                if p == "i" {
                    return Err(AdapterError::validation(
                        format!("{path}/params"),
                        "'i' is the instance index; pick another parameter name",
                    ));
                }
            }
            if t.panel
                .as_ref()
                .is_some_and(|p| p.get("children").is_some())
            {
                return Err(AdapterError::validation(
                    format!("{path}/panel/children"),
                    "a template panel's children are its widgets; leave children out",
                ));
            }
        }

        let mut total = self.widgets.len();
        for u in &self.uses {
            if let Some(t) = self.templates.get(&u.template) {
                total += u.instances.len().min(MAX_INSTANCES) * t.widgets.len();
            }
        }
        if total > MAX_EXPANDED_WIDGETS {
            return Err(AdapterError::validation(
                "/resources/ui.document/uses",
                format!("{total} widgets after expansion (max {MAX_EXPANDED_WIDGETS})"),
            ));
        }

        let mut out = self.clone();
        out.templates.clear();
        out.uses.clear();

        for (n, u) in self.uses.iter().enumerate() {
            let path = format!("/resources/ui.document/uses/{n}");
            if !is_valid_id(&u.id) {
                return Err(AdapterError::validation(
                    format!("{path}/id"),
                    format!("invalid use id '{}'", u.id),
                ));
            }
            if self.uses[..n].iter().any(|o| o.id == u.id) {
                return Err(AdapterError::validation(
                    format!("{path}/id"),
                    format!("duplicate use id '{}'", u.id),
                ));
            }
            let Some(t) = self.templates.get(&u.template) else {
                return Err(AdapterError::validation(
                    format!("{path}/template"),
                    format!("unknown template '{}'", u.template),
                ));
            };
            if u.instances.is_empty() || u.instances.len() > MAX_INSTANCES {
                return Err(AdapterError::validation(
                    format!("{path}/instances"),
                    format!("1..={MAX_INSTANCES} instances required"),
                ));
            }
            if t.panel.is_none() && u.into.is_none() {
                return Err(AdapterError::validation(
                    format!("{path}/into"),
                    format!(
                        "template '{}' has no panel and no 'into' target",
                        u.template
                    ),
                ));
            }
            if let Some(var) = &u.count {
                if !is_valid_id(var) {
                    return Err(AdapterError::validation(
                        format!("{path}/count"),
                        format!("invalid count variable '{var}'"),
                    ));
                }
            }
            for (i, params) in u.instances.iter().enumerate() {
                let at = format!("{path}/instances/{i}");
                for p in &t.params {
                    if !params.contains_key(p) {
                        return Err(AdapterError::validation(
                            &at,
                            format!("missing parameter '{p}'"),
                        ));
                    }
                }
                for (k, v) in params {
                    if !t.params.contains(k) {
                        return Err(AdapterError::validation(
                            &at,
                            format!(
                                "unknown parameter '{k}' (template '{}' takes {})",
                                u.template,
                                t.params.join(", ")
                            ),
                        ));
                    }
                    if !is_valid_param_value(v) {
                        return Err(AdapterError::validation(
                            format!("{at}/{k}"),
                            "parameter values are 1..=64 of A-Z a-z 0-9 _ - . /",
                        ));
                    }
                }
                let mut ids = Vec::new();
                for (j, w) in t.widgets.iter().enumerate() {
                    let mut v = w.clone();
                    substitute_value(&mut v, params, i);
                    if let Some(var) = &u.count {
                        let kind = v.get("kind").and_then(Value::as_str).unwrap_or_default();
                        if matches!(kind, "text" | "button" | "slider") {
                            let shown = json!({
                                "kind": "ge",
                                "left": {"kind": "variable", "id": var},
                                "right": {"kind": "literal", "value": i + 1}
                            });
                            let when = match v.get("when") {
                                Some(w) => json!({"kind": "all", "conditions": [w, shown]}),
                                None => shown,
                            };
                            v["when"] = when;
                        }
                    }
                    let widget: Widget = serde_json::from_value(v).map_err(|e| {
                        AdapterError::validation(
                            format!(
                                "/resources/ui.document/templates/{}/widgets/{j}",
                                u.template
                            ),
                            format!("instance {i} of use '{}': {e}", u.id),
                        )
                    })?;
                    ids.push(widget.id().to_owned());
                    out.widgets.push(widget);
                }
                for (k, c) in &t.classes {
                    out.classes.insert(
                        fill_placeholders(k, params, i),
                        fill_placeholders(c, params, i),
                    );
                }
                let placed = match &t.panel {
                    Some(panel_tpl) => {
                        let mut v = panel_tpl.clone();
                        substitute_value(&mut v, params, i);
                        v["children"] = json!(ids);
                        let p: UiPanel = serde_json::from_value(v).map_err(|e| {
                            AdapterError::validation(
                                format!("/resources/ui.document/templates/{}/panel", u.template),
                                format!("instance {i} of use '{}': {e}", u.id),
                            )
                        })?;
                        let pid = p.id.clone();
                        out.panels.push(p);
                        vec![pid]
                    }
                    None => ids,
                };
                if let Some(into) = &u.into {
                    let Some(target) = out.panels.iter_mut().find(|p| &p.id == into) else {
                        return Err(AdapterError::validation(
                            format!("{path}/into"),
                            format!("unknown target panel '{into}'"),
                        ));
                    };
                    target.children.extend(placed);
                }
            }
        }
        Ok(out)
    }

    /// Validates expanded document budgets, ID uniqueness, theme frame references,
    /// panel nesting depth (<= 4), and page panel references.
    pub fn validate_expanded(&self) -> Result<(), AdapterError> {
        if self.widgets.len() > MAX_EXPANDED_WIDGETS {
            return Err(AdapterError::validation(
                "/resources/ui.document/widgets",
                format!("exceeds max {MAX_EXPANDED_WIDGETS} widgets"),
            ));
        }
        if self.panels.len() > MAX_PANELS {
            return Err(AdapterError::validation(
                "/resources/ui.document/panels",
                format!("exceeds max {MAX_PANELS} panels"),
            ));
        }
        if self.pages.len() > MAX_PAGES {
            return Err(AdapterError::validation(
                "/resources/ui.document/pages",
                format!("exceeds max {MAX_PAGES} pages"),
            ));
        }
        if self.effects.len() > MAX_UI_EFFECTS {
            return Err(AdapterError::validation(
                "/resources/ui.document/effects",
                format!("exceeds max {MAX_UI_EFFECTS} effects"),
            ));
        }

        let mut widget_ids = BTreeSet::new();
        for w in &self.widgets {
            if !widget_ids.insert(w.id()) {
                return Err(AdapterError::validation(
                    format!("/resources/ui.document/widgets/{}", w.id()),
                    "duplicate widget id",
                ));
            }
            if let Widget::Button { command, .. } = w {
                validate_command(command, 0)?;
            }
        }

        if let Some(theme) = &self.theme {
            if theme.frames.len() > MAX_FRAMES || theme.panel.len() > MAX_PANEL_STYLES {
                return Err(AdapterError::validation(
                    "/resources/ui.document/theme",
                    "exceeds frame or panel style budget",
                ));
            }
            for (fid, frame) in &theme.frames {
                if !self.images.contains_key(&frame.image) {
                    return Err(AdapterError::validation(
                        format!("/resources/ui.document/theme/frames/{fid}/image"),
                        format!("unknown image '{}'", frame.image),
                    ));
                }
            }
        }

        let mut panel_map = BTreeMap::new();
        for p in &self.panels {
            if panel_map.insert(p.id.as_str(), p).is_some() {
                return Err(AdapterError::validation(
                    format!("/resources/ui.document/panels/{}", p.id),
                    "duplicate panel id",
                ));
            }
            if p.children.len() > MAX_PANEL_CHILDREN {
                return Err(AdapterError::validation(
                    format!("/resources/ui.document/panels/{}/children", p.id),
                    format!("exceeds max {MAX_PANEL_CHILDREN} children"),
                ));
            }
        }

        for p in &self.panels {
            check_panel_depth(
                p.id.as_str(),
                &panel_map,
                &widget_ids,
                1,
                &mut BTreeSet::new(),
            )?;
        }

        for (page_id, page) in &self.pages {
            for pid in &page.panels {
                if !panel_map.contains_key(pid.as_str()) {
                    return Err(AdapterError::validation(
                        format!("/resources/ui.document/pages/{page_id}"),
                        format!("unknown panel '{pid}'"),
                    ));
                }
            }
        }
        Ok(())
    }
}

fn check_panel_depth<'a>(
    panel_id: &'a str,
    panels: &BTreeMap<&'a str, &'a UiPanel>,
    widgets: &BTreeSet<&str>,
    depth: usize,
    stack: &mut BTreeSet<&'a str>,
) -> Result<(), AdapterError> {
    if depth > MAX_PANEL_DEPTH {
        return Err(AdapterError::validation(
            format!("/resources/ui.document/panels/{panel_id}"),
            format!("panel nesting exceeds max depth {MAX_PANEL_DEPTH}"),
        ));
    }
    if !stack.insert(panel_id) {
        return Err(AdapterError::validation(
            format!("/resources/ui.document/panels/{panel_id}"),
            "panel cycle detected",
        ));
    }
    if let Some(panel) = panels.get(panel_id) {
        for ch in &panel.children {
            if panels.contains_key(ch.as_str()) {
                check_panel_depth(ch.as_str(), panels, widgets, depth + 1, stack)?;
            } else if !widgets.contains(ch.as_str()) {
                return Err(AdapterError::validation(
                    format!("/resources/ui.document/panels/{panel_id}/children"),
                    format!("unknown child '{ch}'"),
                ));
            }
        }
    }
    stack.remove(panel_id);
    Ok(())
}

pub fn validate_command(cmd: &RuntimeCommand, depth: usize) -> Result<(), AdapterError> {
    match cmd {
        RuntimeCommand::Batch { commands } => {
            if depth > 0 {
                return Err(AdapterError::validation(
                    "/command/batch",
                    "nested batch commands are forbidden",
                ));
            }
            if commands.is_empty() || commands.len() > MAX_BATCH {
                return Err(AdapterError::validation(
                    "/command/batch",
                    format!("batch requires 1..={MAX_BATCH} commands"),
                ));
            }
            for c in commands {
                if matches!(
                    c,
                    RuntimeCommand::Batch { .. }
                        | RuntimeCommand::Slide { .. }
                        | RuntimeCommand::Setting { .. }
                ) {
                    return Err(AdapterError::validation(
                        "/command/batch",
                        "batch cannot contain nested batch, slide, or setting commands",
                    ));
                }
                validate_command(c, depth + 1)?;
            }
        }
        RuntimeCommand::Slide { value, .. } if !value.is_finite() => {
            return Err(AdapterError::validation(
                "/command/slide",
                "slider value must be finite",
            ));
        }
        _ => {}
    }
    Ok(())
}

fn substitute_value(value: &mut Value, params: &BTreeMap<String, String>, index: usize) {
    match value {
        Value::String(s) if s.contains('{') => *s = fill_placeholders(s, params, index),
        Value::Array(items) => items
            .iter_mut()
            .for_each(|v| substitute_value(v, params, index)),
        Value::Object(map) => map
            .values_mut()
            .for_each(|v| substitute_value(v, params, index)),
        _ => {}
    }
}

fn fill_placeholders(text: &str, params: &BTreeMap<String, String>, index: usize) -> String {
    let mut out = text.replace("{i}", &index.to_string());
    for (k, v) in params {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}
