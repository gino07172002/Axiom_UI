//! Canonical Typed UI IR (`IR-01`, `ADR-003`).
//!
//! Strictly separates persistent `AuthorDocument` from rebuildable `CompiledTemplate`.

use crate::types::{ActionRef, Color, Shape, SourceSpan, TypedValue};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;

/// Property value in authoring/compiled IR — explicitly distinguishes literal, binding, token, and expression.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "source", content = "data", rename_all = "snake_case")]
pub enum PropValue {
    Literal(TypedValue),
    Binding(String),
    WritableBinding(String),
    ThemeToken(String),
    Expr(String),
}

impl PropValue {
    pub fn validate_finite(&self) -> Result<(), String> {
        match self {
            Self::Literal(v) => v.validate_finite(),
            Self::Binding(p) | Self::WritableBinding(p) => {
                if p.is_empty() {
                    Err("empty binding path".to_string())
                } else {
                    Ok(())
                }
            }
            Self::ThemeToken(t) => {
                if t.is_empty() {
                    Err("empty theme token".to_string())
                } else {
                    Ok(())
                }
            }
            Self::Expr(e) => {
                if e.trim().is_empty() {
                    Err("empty expression".to_string())
                } else {
                    Ok(())
                }
            }
        }
    }
}

/// Interaction states in deterministic precedence order (`SPECIFICATION.md` §7.2):
/// `Normal < Selected < Hover < Focus < Pressed < Disabled`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionState {
    Normal = 0,
    Selected = 1,
    Hover = 2,
    Focus = 3,
    Pressed = 4,
    Disabled = 5,
}

impl InteractionState {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "normal" => Some(Self::Normal),
            "selected" => Some(Self::Selected),
            "hover" => Some(Self::Hover),
            "focus" => Some(Self::Focus),
            "pressed" => Some(Self::Pressed),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Selected => "selected",
            Self::Hover => "hover",
            Self::Focus => "focus",
            Self::Pressed => "pressed",
            Self::Disabled => "disabled",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateRule {
    pub state: InteractionState,
    pub props: IndexMap<String, PropValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<SourceSpan>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    Linear,
    #[default]
    EaseOutCubic,
    EaseInOutCubic,
    Spring,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionRule {
    pub property: String,
    pub duration_ms: f64,
    #[serde(default)]
    pub easing: Easing,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<SourceSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamType {
    Text,
    Ref,
    TypedRef(String),
    Number,
    Bool,
    Any,
}

impl ParamType {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if let Some(inner) = s.strip_prefix("ref<").and_then(|x| x.strip_suffix('>')) {
            return Some(Self::TypedRef(inner.trim().to_string()));
        }
        match s {
            "text" | "string" => Some(Self::Text),
            "ref" => Some(Self::Ref),
            "number" | "float" | "int" => Some(Self::Number),
            "bool" => Some(Self::Bool),
            "any" => Some(Self::Any),
            _ => None,
        }
    }

    pub fn to_aul(&self) -> String {
        match self {
            Self::Text => "text".into(),
            Self::Ref => "ref".into(),
            Self::TypedRef(inner) => format!("ref<{inner}>"),
            Self::Number => "number".into(),
            Self::Bool => "bool".into(),
            Self::Any => "any".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComponentParam {
    pub name: String,
    pub param_type: ParamType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<PropValue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComponentDef {
    pub name: String,
    pub params: Vec<ComponentParam>,
    pub root: IrNode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<SourceSpan>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyleDef {
    pub name: String,
    pub props: IndexMap<String, PropValue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<StateRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<TransitionRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<SourceSpan>,
}

/// Bounded command IR inside a `Behavior` or event handler (`BEH-02`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum BehaviorCmd {
    Set { target: String, expr: String },
    Emit { action: ActionRef },
    RequestCapture,
    ReleaseCapture,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BehaviorDef {
    pub name: String,
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub private_state: IndexMap<String, TypedValue>,
    pub handlers: IndexMap<String, Vec<BehaviorCmd>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<SourceSpan>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BehaviorUse {
    pub name: String,
    pub fields: IndexMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<SourceSpan>,
}

/// Coordinate mapping from pointer space to normalized `[0, 1]` semantic value (`SKIN-01`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "axis", rename_all = "snake_case")]
pub enum AxisMapping {
    X { lo: f32, hi: f32 },
    Y { lo: f32, hi: f32 },
    Angle { cx: f32, cy: f32, lo: f32, hi: f32 },
}

impl AxisMapping {
    pub fn validate(&self) -> Result<(), String> {
        match *self {
            Self::X { lo, hi } | Self::Y { lo, hi } => {
                if !lo.is_finite() || !hi.is_finite() || (lo - hi).abs() < 1e-9 {
                    return Err("axis mapping lo/hi must be finite and distinct".to_string());
                }
            }
            Self::Angle { cx, cy, lo, hi } => {
                if ![cx, cy, lo, hi].iter().all(|v| v.is_finite())
                    || lo < -180.0
                    || hi > 180.0
                    || hi <= lo
                {
                    return Err(
                        "angle mapping must be finite within [-180, 180] with hi > lo".to_string(),
                    );
                }
            }
        }
        Ok(())
    }

    pub fn sample(&self, x: f32, y: f32) -> f32 {
        let a = match *self {
            Self::X { .. } => x,
            Self::Y { .. } => y,
            Self::Angle { cx, cy, .. } => (y - cy).atan2(x - cx).to_degrees(),
        };
        let (lo, hi) = match *self {
            Self::X { lo, hi } | Self::Y { lo, hi } | Self::Angle { lo, hi, .. } => (lo, hi),
        };
        ((a - lo) / (hi - lo)).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkinSlotDef {
    pub role: String,
    pub hit: Shape,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mapping: Option<AxisMapping>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadowSpec {
    pub blur: f32,
    pub color: Color,
    #[serde(default)]
    pub offset_x: f32,
    #[serde(default)]
    pub offset_y: f32,
}

/// Declarative visual template bound to a semantic Control (`SKIN-01`, `SKIN-02`, `SKIN-03`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkinDef {
    pub name: String,
    #[serde(default)]
    pub target_control: String,
    pub slots: IndexMap<String, SkinSlotDef>,
    pub paint: Vec<serde_json::Value>,
}

/// Repeat / dynamic keyed list specification (`LIFE-01`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum RepeatSpec {
    ForEach {
        var: String,
        source: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        key_expr: Option<String>,
    },
    Count {
        var: String,
        count_expr: String,
    },
}

/// Canonical IR node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrNode {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub positional: Option<PropValue>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub props: IndexMap<String, PropValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<ActionRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<StateRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<TransitionRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat: Option<RepeatSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub behaviors: Vec<BehaviorUse>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub handlers: IndexMap<String, Vec<BehaviorCmd>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skin: Option<String>,
    /// Optional compile-time data binding scope prefix (e.g. `scope=editor`, `M9`).
    /// Resolved and cleared during compilation into canonical absolute binding paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<IrNode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<SourceSpan>,
}

impl IrNode {
    pub fn new(kind: impl Into<String>) -> Self {
        Self {
            id: None,
            kind: kind.into(),
            classes: Vec::new(),
            flags: Vec::new(),
            positional: None,
            props: IndexMap::new(),
            bind: None,
            action: None,
            states: Vec::new(),
            transitions: Vec::new(),
            repeat: None,
            condition: None,
            behaviors: Vec::new(),
            handlers: IndexMap::new(),
            skin: None,
            scope: None,
            children: Vec::new(),
            span: None,
        }
    }

    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn with_prop(mut self, k: impl Into<String>, v: PropValue) -> Self {
        self.props.insert(k.into(), v);
        self
    }

    pub fn with_children(mut self, children: Vec<IrNode>) -> Self {
        self.children = children;
        self
    }

    pub fn count_nodes(&self) -> usize {
        1 + self.children.iter().map(IrNode::count_nodes).sum::<usize>()
    }

    pub fn find_by_id(&self, target: &str) -> Option<&IrNode> {
        if self.id.as_deref() == Some(target) {
            return Some(self);
        }
        for c in &self.children {
            if let Some(found) = c.find_by_id(target) {
                return Some(found);
            }
        }
        None
    }

    pub fn find_by_id_mut(&mut self, target: &str) -> Option<&mut IrNode> {
        if self.id.as_deref() == Some(target) {
            return Some(self);
        }
        for c in &mut self.children {
            if let Some(found) = c.find_by_id_mut(target) {
                return Some(found);
            }
        }
        None
    }
}

/// Persistent, versioned Authoring Document (`SPECIFICATION.md` §4, §5.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuthorDocument {
    pub schema_version: u32,
    pub document_id: String,
    pub revision: u64,
    pub theme: String,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub styles: IndexMap<String, StyleDef>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub components: IndexMap<String, ComponentDef>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub behaviors: IndexMap<String, BehaviorDef>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub skins: IndexMap<String, SkinDef>,
    pub root: IrNode,
}

impl AuthorDocument {
    pub fn new(document_id: impl Into<String>, theme: impl Into<String>, root: IrNode) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            document_id: document_id.into(),
            revision: 0,
            theme: theme.into(),
            styles: IndexMap::new(),
            components: IndexMap::new(),
            behaviors: IndexMap::new(),
            skins: IndexMap::new(),
            root,
        }
    }
}

/// Compiled, template-expanded, validated canonical IR ready for runtime reconciliation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledTemplate {
    pub schema_version: u32,
    pub document_id: String,
    pub revision: u64,
    pub theme: String,
    pub styles: IndexMap<String, StyleDef>,
    pub behaviors: IndexMap<String, BehaviorDef>,
    pub skins: IndexMap<String, SkinDef>,
    pub root: IrNode,
    /// Stable author ID -> JSON-pointer-like structural path in `root`.
    pub id_index: IndexMap<String, Vec<usize>>,
}

impl CompiledTemplate {
    pub fn node_by_id(&self, id: &str) -> Option<&IrNode> {
        let path = self.id_index.get(id)?;
        let mut cur = &self.root;
        for &idx in path {
            cur = cur.children.get(idx)?;
        }
        Some(cur)
    }

    /// Structural executable semantic equivalence ignoring source spans, revision numbers,
    /// and compile-time style tables already lowered into `root` (`GRAM-02`).
    pub fn semantically_equal(&self, other: &Self) -> bool {
        self.schema_version == other.schema_version
            && self.theme == other.theme
            && behaviors_semantically_equal(&self.behaviors, &other.behaviors)
            && self.skins == other.skins
            && nodes_semantically_equal(&self.root, &other.root)
    }
}

#[allow(dead_code)]
fn styles_semantically_equal(
    a: &IndexMap<String, StyleDef>,
    b: &IndexMap<String, StyleDef>,
) -> bool {
    a.len() == b.len()
        && a.iter().all(|(k, sa)| {
            b.get(k).is_some_and(|sb| {
                sa.name == sb.name
                    && sa.props == sb.props
                    && states_semantically_equal(&sa.states, &sb.states)
                    && transitions_semantically_equal(&sa.transitions, &sb.transitions)
            })
        })
}

fn behaviors_semantically_equal(
    a: &IndexMap<String, BehaviorDef>,
    b: &IndexMap<String, BehaviorDef>,
) -> bool {
    a.len() == b.len()
        && a.iter().all(|(k, ba)| {
            b.get(k).is_some_and(|bb| {
                ba.name == bb.name
                    && ba.args == bb.args
                    && ba.private_state == bb.private_state
                    && ba.handlers == bb.handlers
            })
        })
}

fn states_semantically_equal(a: &[StateRule], b: &[StateRule]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.state == y.state && x.props == y.props)
}

fn transitions_semantically_equal(a: &[TransitionRule], b: &[TransitionRule]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.property == y.property
                && (x.duration_ms - y.duration_ms).abs() < 1e-9
                && x.easing == y.easing
        })
}

pub fn nodes_semantically_equal(a: &IrNode, b: &IrNode) -> bool {
    a.id == b.id
        && a.kind == b.kind
        && a.classes == b.classes
        && a.flags == b.flags
        && a.positional == b.positional
        && a.props == b.props
        && a.bind == b.bind
        && a.action == b.action
        && states_semantically_equal(&a.states, &b.states)
        && transitions_semantically_equal(&a.transitions, &b.transitions)
        && a.repeat == b.repeat
        && a.condition == b.condition
        && a.behaviors.len() == b.behaviors.len()
        && a.behaviors
            .iter()
            .zip(&b.behaviors)
            .all(|(x, y)| x.name == y.name && x.fields == y.fields)
        && a.handlers == b.handlers
        && a.skin == b.skin
        && a.children.len() == b.children.len()
        && a.children
            .iter()
            .zip(&b.children)
            .all(|(x, y)| nodes_semantically_equal(x, y))
}
