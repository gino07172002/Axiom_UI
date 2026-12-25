//! Extensible Catalog & Property/Widget/Layout/Material Registry (`IR-01`, `GRAM-03`).
//!
//! New widgets, properties, layouts, and materials are registered purely via data/traits —
//! never by adding parser keywords or renderer switches keyed on widget names.

use crate::ir::{PropValue, StyleDef};
use crate::types::{
    Color, DirtyFlags, GradientStop, Length, LinearGradient, TypedValue, ValueType,
};
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};

/// Most columns `Grid cols=N` makes: a bound number may be anything.
pub(crate) const MAX_GRID_COLS: i64 = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyValidator {
    Any,
    Finite,
    NonNegative,
    Positive,
    UnitInterval,
    NonEmptyString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationSupport {
    None,
    ReplaceOnly,
    NumericAll,
    ColorLerp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PropertySpec {
    pub id: String,
    pub aliases: Vec<String>,
    pub value_type: ValueType,
    pub default: TypedValue,
    pub inherited: bool,
    pub validator: PropertyValidator,
    pub animation: AnimationSupport,
    pub dirty: DirtyFlags,
}

impl PropertySpec {
    pub fn validate_value(&self, val: &TypedValue) -> Result<(), String> {
        val.validate_finite()?;
        if !self.value_type.matches(val) {
            return Err(format!(
                "property '{}' expects {:?}, got {:?}",
                self.id, self.value_type, val
            ));
        }
        match self.validator {
            PropertyValidator::Any | PropertyValidator::Finite => Ok(()),
            PropertyValidator::NonNegative => match val {
                TypedValue::Float(v) | TypedValue::DurationMs(v) if *v < 0.0 => {
                    Err(format!("property '{}' must be >= 0 (got {v})", self.id))
                }
                TypedValue::Int(v) if *v < 0 => {
                    Err(format!("property '{}' must be >= 0 (got {v})", self.id))
                }
                TypedValue::Length(l) => {
                    if l.numeric_value().is_some_and(|v| v < 0.0) {
                        Err(format!("property '{}' must be >= 0", self.id))
                    } else {
                        Ok(())
                    }
                }
                _ => Ok(()),
            },
            PropertyValidator::Positive => match val {
                TypedValue::Float(v) | TypedValue::DurationMs(v) if *v <= 0.0 => {
                    Err(format!("property '{}' must be > 0 (got {v})", self.id))
                }
                TypedValue::Int(v) if *v <= 0 => {
                    Err(format!("property '{}' must be > 0 (got {v})", self.id))
                }
                TypedValue::Length(l) => {
                    if l.numeric_value().is_some_and(|v| v <= 0.0) {
                        Err(format!("property '{}' must be > 0", self.id))
                    } else {
                        Ok(())
                    }
                }
                _ => Ok(()),
            },
            PropertyValidator::UnitInterval => {
                if let Some(v) = val.as_f64() {
                    if !(0.0..=1.0).contains(&v) {
                        return Err(format!(
                            "property '{}' must be in [0, 1] (got {v})",
                            self.id
                        ));
                    }
                }
                Ok(())
            }
            PropertyValidator::NonEmptyString => {
                if val.as_str().is_some_and(|s| s.is_empty()) {
                    return Err(format!("property '{}' must not be empty", self.id));
                }
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeKindSpec {
    pub kind: String,
    pub positional_prop: Option<String>,
    pub default_role: Option<String>,
    pub is_container: bool,
    pub supports_text: bool,
    pub layout_algorithm: Option<String>,
}

/// Unified schema registry for properties, node kinds, themes, layouts, and extensions.
#[derive(Debug, Clone)]
pub struct Catalog {
    properties: IndexMap<String, PropertySpec>,
    aliases: IndexMap<String, String>,
    node_kinds: IndexMap<String, NodeKindSpec>,
    themes: IndexSet<String>,
    layouts: IndexSet<String>,
    materials: IndexSet<String>,
    allowed_flags: IndexSet<String>,
    theme_tokens: IndexSet<String>,
    theme_styles: IndexMap<String, IndexMap<String, StyleDef>>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self::standard()
    }
}

impl Catalog {
    pub fn empty() -> Self {
        Self {
            properties: IndexMap::new(),
            aliases: IndexMap::new(),
            node_kinds: IndexMap::new(),
            themes: IndexSet::new(),
            layouts: IndexSet::new(),
            materials: IndexSet::new(),
            allowed_flags: IndexSet::new(),
            theme_tokens: IndexSet::new(),
            theme_styles: IndexMap::new(),
        }
    }

    /// Standard Axiom UI catalog covering Desktop, Web/CSS, and AAA Game primitives.
    pub fn standard() -> Self {
        let mut c = Self::empty();

        // Standard themes (extensible via `register_theme`)
        for t in ["Classic", "Studio", "Modern", "Arcane", "Graphic"] {
            c.register_theme(t);
        }

        // Standard semantic theme tokens (extensible via `register_theme_token`)
        for tok in [
            "accent",
            "accentHover",
            "accentActive",
            "accent.primary",
            "accent.secondary",
            "bg",
            "bg.canvas",
            "bg.panel",
            "bg.elevated",
            "surface",
            "surfaceHover",
            "surface.card",
            "surface.hover",
            "text",
            "text.primary",
            "text.secondary",
            "text.muted",
            "muted",
            "border",
            "border.subtle",
            "danger",
            "success",
            "warning",
            "primary",
            "secondary",
            "panel",
            "card",
            "radius.sm",
            "radius.md",
            "radius.lg",
            "space.xs",
            "space.sm",
            "space.md",
            "space.lg",
        ] {
            c.register_theme_token(tok);
        }

        // Standard layout algorithms (extensible via `register_layout`)
        for l in [
            "flex_row",
            "flex_column",
            "flex_wrap",
            "grid",
            "stack",
            "block",
            "absolute",
            "dock",
            "domain",
            "scroll",
        ] {
            c.register_layout(l);
        }

        // Standard flags
        for f in [
            "fill", "center", "pan", "zoom", "virtual", "hidden", "disabled", "modal", "pause",
            "escape", "hit", "focus", "wrap",
        ] {
            c.allowed_flags.insert(f.to_string());
        }

        // --- Layout / Geometry Properties ---
        c.reg_prop(PropertySpec {
            id: "width".into(),
            aliases: vec!["w".into()],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Auto),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "height".into(),
            aliases: vec!["h".into()],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Auto),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "min_width".into(),
            aliases: vec!["min_w".into()],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "max_width".into(),
            aliases: vec!["max_w".into()],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Auto),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "min_height".into(),
            aliases: vec!["min_h".into()],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "max_height".into(),
            aliases: vec!["max_h".into()],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Auto),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "x".into(),
            aliases: vec!["offset_x".into()],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::TRANSFORM | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "y".into(),
            aliases: vec!["offset_y".into()],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::TRANSFORM | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "x2".into(),
            aliases: vec![],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "y2".into(),
            aliases: vec![],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "r".into(),
            aliases: vec![],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "gap".into(),
            aliases: vec![],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "padding".into(),
            aliases: vec!["pad".into()],
            value_type: ValueType::Insets,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "margin".into(),
            aliases: vec![],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "cols".into(),
            aliases: vec![],
            value_type: ValueType::GridTracks,
            default: TypedValue::Int(1),
            inherited: false,
            validator: PropertyValidator::Positive,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "anchor".into(),
            aliases: vec![],
            value_type: ValueType::Enum(vec![
                "top-left".into(),
                "top".into(),
                "top-right".into(),
                "left".into(),
                "center".into(),
                "right".into(),
                "bottom-left".into(),
                "bottom".into(),
                "bottom-right".into(),
            ]),
            default: TypedValue::Enum("top-left".into()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "align".into(),
            aliases: vec![],
            value_type: ValueType::Enum(vec![
                "start".into(),
                "left".into(),
                "center".into(),
                "middle".into(),
                "end".into(),
                "right".into(),
                "stretch".into(),
            ]),
            default: TypedValue::Enum("start".into()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "justify".into(),
            aliases: vec![],
            value_type: ValueType::Enum(vec![
                "start".into(),
                "center".into(),
                "end".into(),
                "space-between".into(),
                "space-around".into(),
            ]),
            default: TypedValue::Enum("start".into()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "overflow".into(),
            aliases: vec![],
            value_type: ValueType::Enum(vec!["visible".into(), "hidden".into(), "scroll".into()]),
            default: TypedValue::Enum("visible".into()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "layout".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String("flex_column".into()),
            inherited: false,
            validator: PropertyValidator::NonEmptyString,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "row".into(),
            aliases: vec!["row_height".into()],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(24.0)),
            inherited: false,
            validator: PropertyValidator::Positive,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "z".into(),
            aliases: vec!["z_index".into()],
            value_type: ValueType::Int,
            default: TypedValue::Int(0),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::COMPOSITE | DirtyFlags::HIT,
        });

        // --- Visual / Paint / Composite Properties ---
        c.reg_prop(PropertySpec {
            id: "background".into(),
            aliases: vec!["bg".into(), "fill".into()],
            value_type: ValueType::ColorOrGradient,
            default: TypedValue::Color(Color::TRANSPARENT),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::ColorLerp,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "color".into(),
            aliases: vec!["fg".into()],
            value_type: ValueType::Color,
            default: TypedValue::Color(Color::rgb(225, 226, 229)),
            inherited: true,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::ColorLerp,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "border".into(),
            aliases: vec!["stroke".into()],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::ColorLerp,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "stroke_width".into(),
            aliases: vec!["sw".into()],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(1.0)),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "radius".into(),
            aliases: vec![],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "opacity".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(1.0),
            inherited: false,
            validator: PropertyValidator::UnitInterval,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::COMPOSITE,
        });
        c.reg_prop(PropertySpec {
            id: "scale".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(1.0),
            inherited: false,
            validator: PropertyValidator::Positive,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::TRANSFORM | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "rotation".into(),
            aliases: vec!["rot".into()],
            value_type: ValueType::Float,
            default: TypedValue::Float(0.0),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::TRANSFORM | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "glow".into(),
            aliases: vec![],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT | DirtyFlags::COMPOSITE,
        });
        c.reg_prop(PropertySpec {
            id: "blur".into(),
            aliases: vec![],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(0.0)),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::COMPOSITE,
        });
        c.reg_prop(PropertySpec {
            id: "font".into(),
            aliases: vec!["font_size".into(), "size".into()],
            value_type: ValueType::Length,
            default: TypedValue::Length(Length::Px(13.0)),
            inherited: true,
            validator: PropertyValidator::Positive,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "font_family".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String("sans-serif".into()),
            inherited: true,
            validator: PropertyValidator::NonEmptyString,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "weight".into(),
            aliases: vec!["font_weight".into()],
            value_type: ValueType::Int,
            default: TypedValue::Int(400),
            inherited: true,
            validator: PropertyValidator::Positive,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "text".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::ACCESSIBILITY,
        });
        c.reg_prop(PropertySpec {
            id: "label".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::ACCESSIBILITY | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "value".into(),
            aliases: vec![],
            value_type: ValueType::Any,
            default: TypedValue::Null,
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::BINDING | DirtyFlags::PAINT | DirtyFlags::ACCESSIBILITY,
        });
        c.reg_prop(PropertySpec {
            id: "min".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(0.0),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::BINDING | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "max".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(1.0),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::BINDING | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "step".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(0.05),
            inherited: false,
            validator: PropertyValidator::Positive,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::BINDING,
        });
        c.reg_prop(PropertySpec {
            id: "visible".into(),
            aliases: vec![],
            value_type: ValueType::Bool,
            default: TypedValue::Bool(true),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::ReplaceOnly,
            dirty: DirtyFlags::LAYOUT
                | DirtyFlags::PAINT
                | DirtyFlags::HIT
                | DirtyFlags::ACCESSIBILITY,
        });
        c.reg_prop(PropertySpec {
            id: "disabled".into(),
            aliases: vec![],
            value_type: ValueType::Bool,
            default: TypedValue::Bool(false),
            inherited: true,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT | DirtyFlags::ACCESSIBILITY,
        });
        c.reg_prop(PropertySpec {
            id: "hit".into(),
            aliases: vec![],
            value_type: ValueType::Bool,
            default: TypedValue::Bool(false),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "focus".into(),
            aliases: vec!["focusable".into()],
            value_type: ValueType::Bool,
            default: TypedValue::Bool(false),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::ACCESSIBILITY,
        });
        c.reg_prop(PropertySpec {
            id: "skin".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::STRUCTURE | DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "material".into(),
            aliases: vec![],
            value_type: ValueType::AssetRef,
            default: TypedValue::AssetRef(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "image".into(),
            aliases: vec!["src".into()],
            value_type: ValueType::AssetRef,
            default: TypedValue::AssetRef(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT | DirtyFlags::LAYOUT,
        });
        c.reg_prop(PropertySpec {
            id: "d".into(),
            aliases: vec!["path".into()],
            value_type: ValueType::PathRef,
            default: TypedValue::PathRef(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "key".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::STRUCTURE,
        });
        c.reg_prop(PropertySpec {
            id: "pos".into(),
            aliases: vec![],
            value_type: ValueType::Any,
            default: TypedValue::Null,
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::TRANSFORM,
        });
        c.reg_prop(PropertySpec {
            id: "role".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String("generic".into()),
            inherited: false,
            validator: PropertyValidator::NonEmptyString,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::ACCESSIBILITY,
        });

        // --- M8.1 Full CSS/AAA/Desktop Visual & Interactive Properties ---
        c.reg_prop(PropertySpec {
            id: "border_color".into(),
            aliases: vec!["bc".into()],
            value_type: ValueType::Color,
            default: TypedValue::Color(Color::TRANSPARENT),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::ColorLerp,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "text_align".into(),
            aliases: vec![],
            value_type: ValueType::Enum(vec!["left".into(), "center".into(), "right".into()]),
            default: TypedValue::Enum("left".into()),
            inherited: true,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "placeholder".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "options".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "checked".into(),
            aliases: vec![],
            value_type: ValueType::Bool,
            default: TypedValue::Bool(false),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT | DirtyFlags::ACCESSIBILITY,
        });
        c.reg_prop(PropertySpec {
            id: "selected".into(),
            aliases: vec![],
            value_type: ValueType::Bool,
            default: TypedValue::Bool(false),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT | DirtyFlags::ACCESSIBILITY,
        });
        c.reg_prop(PropertySpec {
            id: "group".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::BINDING,
        });
        c.reg_prop(PropertySpec {
            id: "clip".into(),
            aliases: vec![],
            value_type: ValueType::Bool,
            default: TypedValue::Bool(false),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "clip_shape".into(),
            aliases: vec![],
            value_type: ValueType::Enum(vec!["rect".into(), "circle".into(), "polygon".into()]),
            default: TypedValue::Enum("rect".into()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "mask_shape".into(),
            aliases: vec!["mask".into()],
            value_type: ValueType::Enum(vec![
                "none".into(),
                "rect".into(),
                "circle".into(),
                "polygon".into(),
            ]),
            default: TypedValue::Enum("none".into()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::COMPOSITE | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "blend_mode".into(),
            aliases: vec!["blend".into()],
            value_type: ValueType::Enum(vec![
                "source_over".into(),
                "multiply".into(),
                "screen".into(),
                "lighter".into(),
            ]),
            default: TypedValue::Enum("source_over".into()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::COMPOSITE,
        });
        c.reg_prop(PropertySpec {
            id: "backdrop_blur".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(0.0),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::COMPOSITE,
        });
        c.reg_prop(PropertySpec {
            id: "brightness".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(1.0),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::COMPOSITE,
        });
        c.reg_prop(PropertySpec {
            id: "shadow_blur".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(0.0),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "shadow_offset_x".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(0.0),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "shadow_offset_y".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(4.0),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "shadow_color".into(),
            aliases: vec![],
            value_type: ValueType::Color,
            default: TypedValue::Color(Color::rgba(0, 0, 0, 120)),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::ColorLerp,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "translate_x".into(),
            aliases: vec!["tx".into()],
            value_type: ValueType::Float,
            default: TypedValue::Float(0.0),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::TRANSFORM | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "translate_y".into(),
            aliases: vec!["ty".into()],
            value_type: ValueType::Float,
            default: TypedValue::Float(0.0),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::TRANSFORM | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "scale_x".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(1.0),
            inherited: false,
            validator: PropertyValidator::Positive,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::TRANSFORM | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "scale_y".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(1.0),
            inherited: false,
            validator: PropertyValidator::Positive,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::TRANSFORM | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "scroll_x".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(0.0),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "scroll_y".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(0.0),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "viewport_hole".into(),
            aliases: vec![],
            value_type: ValueType::Bool,
            default: TypedValue::Bool(false),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "cursor".into(),
            aliases: vec![],
            value_type: ValueType::Enum(vec![
                "default".into(),
                "pointer".into(),
                "text".into(),
                "ew_resize".into(),
                "ns_resize".into(),
                "grab".into(),
                "grabbing".into(),
                "not_allowed".into(),
            ]),
            default: TypedValue::Enum("default".into()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "hit_polygon".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "external_surface".into(),
            aliases: vec![],
            value_type: ValueType::Int,
            default: TypedValue::Int(0),
            inherited: false,
            validator: PropertyValidator::NonNegative,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "row_height".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(24.0),
            inherited: false,
            validator: PropertyValidator::Positive,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "columns".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "rows".into(),
            aliases: vec![],
            value_type: ValueType::Any,
            default: TypedValue::Null,
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "series".into(),
            aliases: vec![],
            value_type: ValueType::Any,
            default: TypedValue::Null,
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "active_tab".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "tabs".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "material_intensity".into(),
            aliases: vec![],
            value_type: ValueType::Float,
            default: TypedValue::Float(0.85),
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::NumericAll,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "doc_id".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "wrap".into(),
            aliases: vec![],
            value_type: ValueType::Bool,
            default: TypedValue::Bool(false),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "find_query".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "syntax".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "col_widths".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "col_align".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "readonly".into(),
            aliases: vec![],
            value_type: ValueType::Bool,
            default: TypedValue::Bool(false),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "unit".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "x_labels".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "warn_line".into(),
            aliases: vec![],
            value_type: ValueType::Any,
            default: TypedValue::Null,
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "crit_line".into(),
            aliases: vec![],
            value_type: ValueType::Any,
            default: TypedValue::Null,
            inherited: false,
            validator: PropertyValidator::Finite,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "active_item".into(),
            aliases: vec![],
            value_type: ValueType::String,
            default: TypedValue::String(String::new()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT,
        });
        c.reg_prop(PropertySpec {
            id: "pointer_events".into(),
            aliases: vec![],
            value_type: ValueType::Enum(vec!["auto".into(), "none".into()]),
            default: TypedValue::Enum("auto".into()),
            inherited: true,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "z_layer".into(),
            aliases: vec![],
            value_type: ValueType::Enum(vec![
                "background".into(),
                "normal".into(),
                "foreground".into(),
            ]),
            default: TypedValue::Enum("normal".into()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "focusable".into(),
            aliases: vec![],
            value_type: ValueType::Bool,
            default: TypedValue::Bool(true),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::HIT,
        });
        c.reg_prop(PropertySpec {
            id: "direction".into(),
            aliases: vec![],
            value_type: ValueType::Enum(vec!["ltr".into(), "rtl".into()]),
            default: TypedValue::Enum("ltr".into()),
            inherited: false,
            validator: PropertyValidator::Any,
            animation: AnimationSupport::None,
            dirty: DirtyFlags::LAYOUT,
        });
        // M10b: Drag & Drop, Multi-Select, Scroll, Icons, Dock, Menus, FloatingWindow, Popup
        for (id, vt, def, dirty) in [
            (
                "draggable",
                ValueType::Bool,
                TypedValue::Bool(false),
                DirtyFlags::HIT,
            ),
            (
                "drag_payload",
                ValueType::String,
                TypedValue::String(String::new()),
                DirtyFlags::HIT,
            ),
            (
                "drag_kind",
                ValueType::String,
                TypedValue::String("generic".into()),
                DirtyFlags::HIT,
            ),
            (
                "drop_target",
                ValueType::Bool,
                TypedValue::Bool(false),
                DirtyFlags::HIT,
            ),
            (
                "drop_accept",
                ValueType::String,
                TypedValue::String("*".into()),
                DirtyFlags::HIT,
            ),
            (
                "multi_select",
                ValueType::Bool,
                TypedValue::Bool(false),
                DirtyFlags::PAINT,
            ),
            (
                "editable",
                ValueType::Bool,
                TypedValue::Bool(false),
                DirtyFlags::PAINT,
            ),
            (
                "stick_to_bottom",
                ValueType::Bool,
                TypedValue::Bool(false),
                DirtyFlags::PAINT,
            ),
            (
                "scroll_x",
                ValueType::Float,
                TypedValue::Float(0.0),
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "scroll_y",
                ValueType::Float,
                TypedValue::Float(0.0),
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "scroll_bars",
                ValueType::Enum(vec![
                    "auto".into(),
                    "both".into(),
                    "vertical".into(),
                    "horizontal".into(),
                    "none".into(),
                ]),
                TypedValue::Enum("auto".into()),
                DirtyFlags::PAINT,
            ),
            (
                "icon",
                ValueType::String,
                TypedValue::String(String::new()),
                DirtyFlags::PAINT,
            ),
            (
                "icon_texture",
                ValueType::Int,
                TypedValue::Int(0),
                DirtyFlags::PAINT,
            ),
            (
                "icon_uv",
                ValueType::Any,
                TypedValue::Null,
                DirtyFlags::PAINT,
            ),
            (
                "icon_tint",
                ValueType::Color,
                TypedValue::Color(Color::WHITE),
                DirtyFlags::PAINT,
            ),
            (
                "icon_size",
                ValueType::Length,
                TypedValue::Length(Length::Px(16.0)),
                DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            ),
            (
                "right_icon",
                ValueType::String,
                TypedValue::String(String::new()),
                DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            ),
            (
                "right_icon_texture",
                ValueType::Int,
                TypedValue::Int(0),
                DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            ),
            (
                "right_icon_uv",
                ValueType::Any,
                TypedValue::Null,
                DirtyFlags::PAINT,
            ),
            (
                "right_icon_tint",
                ValueType::Color,
                TypedValue::Color(Color::WHITE),
                DirtyFlags::PAINT,
            ),
            (
                "right_icon_size",
                ValueType::Length,
                TypedValue::Length(Length::Px(14.0)),
                DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            ),
            (
                "decimals",
                ValueType::Int,
                TypedValue::Null,
                DirtyFlags::PAINT,
            ),
            (
                "show_value",
                ValueType::Bool,
                TypedValue::Bool(true),
                DirtyFlags::PAINT,
            ),
            (
                "texture",
                ValueType::Int,
                TypedValue::Int(0),
                DirtyFlags::PAINT,
            ),
            ("uv", ValueType::Any, TypedValue::Null, DirtyFlags::PAINT),
            (
                "src_rect",
                ValueType::Any,
                TypedValue::Null,
                DirtyFlags::PAINT,
            ),
            (
                "tint",
                ValueType::Color,
                TypedValue::Color(Color::WHITE),
                DirtyFlags::PAINT,
            ),
            (
                "fit",
                ValueType::Enum(vec!["stretch".into(), "contain".into(), "cover".into()]),
                TypedValue::Enum("stretch".into()),
                DirtyFlags::PAINT,
            ),
            (
                "pane_meta",
                ValueType::Any,
                TypedValue::Null,
                DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            ),
            (
                "tooltip_max_width",
                ValueType::Length,
                TypedValue::Length(Length::Px(360.0)),
                DirtyFlags::PAINT,
            ),
            (
                "orientation",
                ValueType::Enum(vec!["horizontal".into(), "vertical".into()]),
                TypedValue::Enum("horizontal".into()),
                DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "invert",
                ValueType::Bool,
                TypedValue::Bool(false),
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "mode",
                ValueType::String,
                TypedValue::String(String::new()),
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "items",
                ValueType::Any,
                TypedValue::List(Vec::new()),
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "tile_w",
                ValueType::Length,
                TypedValue::Length(Length::Px(96.0)),
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "tile_h",
                ValueType::Length,
                TypedValue::Length(Length::Px(108.0)),
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "drag_type",
                ValueType::String,
                TypedValue::String("tile".into()),
                DirtyFlags::HIT,
            ),
            (
                "anchor_id",
                ValueType::String,
                TypedValue::String(String::new()),
                DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            ),
            (
                "open",
                ValueType::Bool,
                TypedValue::Bool(false),
                DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "popup_x",
                ValueType::Float,
                TypedValue::Float(0.0),
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "popup_y",
                ValueType::Float,
                TypedValue::Float(0.0),
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "resizable",
                ValueType::Bool,
                TypedValue::Bool(true),
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "closable",
                ValueType::Bool,
                TypedValue::Bool(true),
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "dock_layout",
                ValueType::Any,
                TypedValue::Null,
                DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "menu_items",
                ValueType::Any,
                TypedValue::Null,
                DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "selected_ids",
                ValueType::Any,
                TypedValue::List(Vec::new()),
                DirtyFlags::PAINT,
            ),
            (
                "context_menu",
                ValueType::String,
                TypedValue::String(String::new()),
                DirtyFlags::HIT,
            ),
        ] {
            c.reg_prop(PropertySpec {
                id: id.into(),
                aliases: vec![],
                value_type: vt,
                default: def,
                inherited: false,
                validator: PropertyValidator::Any,
                animation: AnimationSupport::None,
                dirty,
            });
        }

        // --- M10c Editor & Polish Properties (`C3`, `C4`, `C8`, `C9`, `N12`, `N14`) ---
        for (id, vt, def, inherited, validator, dirty) in [
            (
                "tooltip",
                ValueType::String,
                TypedValue::String(String::new()),
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "disabled_tooltip",
                ValueType::String,
                TypedValue::String(String::new()),
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "tooltip_delay_ms",
                ValueType::Float,
                TypedValue::Float(400.0),
                true,
                PropertyValidator::NonNegative,
                DirtyFlags::PAINT,
            ),
            (
                "speed",
                ValueType::Float,
                TypedValue::Float(0.1),
                false,
                PropertyValidator::Positive,
                DirtyFlags::NONE,
            ),
            (
                "precision",
                ValueType::Int,
                TypedValue::Int(2),
                false,
                PropertyValidator::NonNegative,
                DirtyFlags::PAINT,
            ),
            (
                "unit",
                ValueType::String,
                TypedValue::String(String::new()),
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "prefix",
                ValueType::String,
                TypedValue::String(String::new()),
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "mixed",
                ValueType::Bool,
                TypedValue::Bool(false),
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "commit_action",
                ValueType::String,
                TypedValue::String(String::new()),
                false,
                PropertyValidator::Any,
                DirtyFlags::NONE,
            ),
            (
                "collapsed",
                ValueType::Bool,
                TypedValue::Bool(false),
                false,
                PropertyValidator::Any,
                DirtyFlags::LAYOUT | DirtyFlags::PAINT | DirtyFlags::HIT,
            ),
            (
                "striped",
                ValueType::Bool,
                TypedValue::Bool(false),
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "spans",
                ValueType::Any,
                TypedValue::Null,
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "diagnostics",
                ValueType::Any,
                TypedValue::Null,
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "texture_width",
                ValueType::Float,
                TypedValue::Float(0.0),
                false,
                PropertyValidator::NonNegative,
                DirtyFlags::PAINT,
            ),
            (
                "texture_height",
                ValueType::Float,
                TypedValue::Float(0.0),
                false,
                PropertyValidator::NonNegative,
                DirtyFlags::PAINT,
            ),
            (
                "word_wrap",
                ValueType::Bool,
                TypedValue::Bool(false),
                false,
                PropertyValidator::Any,
                DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            ),
            (
                "indeterminate",
                ValueType::Bool,
                TypedValue::Bool(false),
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "truncate",
                ValueType::Bool,
                TypedValue::Bool(false),
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "show_alpha",
                ValueType::Bool,
                TypedValue::Bool(true),
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "capture_modifiers",
                ValueType::Bool,
                TypedValue::Bool(false),
                false,
                PropertyValidator::Any,
                DirtyFlags::NONE,
            ),
            (
                "bar_color",
                ValueType::ColorOrGradient,
                TypedValue::Null,
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
            (
                "text_color",
                ValueType::Color,
                TypedValue::Color(Color::WHITE),
                false,
                PropertyValidator::Any,
                DirtyFlags::PAINT,
            ),
        ] {
            c.reg_prop(PropertySpec {
                id: id.into(),
                aliases: vec![],
                value_type: vt,
                default: def,
                inherited,
                validator,
                animation: AnimationSupport::None,
                dirty,
            });
        }

        // --- Standard Built-In Node Kinds (extensible via `register_node_kind`) ---
        type KindRow<'a> = (
            &'a str,
            Option<&'a str>,
            Option<&'a str>,
            bool,
            bool,
            Option<&'a str>,
        );
        let kinds: &[KindRow<'_>] = &[
            (
                "Window",
                Some("text"),
                Some("window"),
                true,
                false,
                Some("flex_column"),
            ),
            ("Screen", None, Some("window"), true, false, Some("stack")),
            ("Overlay", None, Some("group"), true, false, Some("stack")),
            (
                "Column",
                None,
                Some("group"),
                true,
                false,
                Some("flex_column"),
            ),
            ("Row", None, Some("group"), true, false, Some("flex_row")),
            (
                "WrapRow",
                None,
                Some("group"),
                true,
                false,
                Some("flex_wrap"),
            ),
            ("Grid", None, Some("grid"), true, false, Some("grid")),
            ("Stack", None, Some("group"), true, false, Some("stack")),
            (
                "Scroll",
                None,
                Some("scroll_view"),
                true,
                false,
                Some("scroll"),
            ),
            ("Box", None, Some("group"), true, false, Some("block")),
            ("Spacer", None, None, false, false, None),
            ("Text", Some("text"), Some("label"), false, true, None),
            ("Icon", Some("text"), Some("image"), false, true, None),
            (
                "Button",
                Some("text"),
                Some("button"),
                true,
                true,
                Some("flex_row"),
            ),
            (
                "Input",
                Some("placeholder"),
                Some("text_input"),
                false,
                true,
                None,
            ),
            (
                "NumberInput",
                Some("value"),
                Some("spin_button"),
                false,
                true,
                None,
            ),
            ("Slider", Some("value"), Some("slider"), false, false, None),
            ("Toggle", Some("text"), Some("check_box"), false, true, None),
            (
                "ComboBox",
                Some("options"),
                Some("combo_box"),
                true,
                true,
                None,
            ),
            (
                "Progress",
                Some("value"),
                Some("progress_indicator"),
                false,
                false,
                None,
            ),
            ("Image", Some("image"), Some("image"), false, false, None),
            ("Viewport", None, Some("canvas"), true, false, Some("stack")),
            ("Chart", None, Some("image"), false, false, None),
            ("Donut", None, Some("image"), false, false, None),
            ("Canvas", None, Some("canvas"), true, false, Some("domain")),
            (
                "Table",
                Some("columns"),
                Some("table"),
                true,
                false,
                Some("flex_column"),
            ),
            (
                "Field",
                Some("text"),
                Some("column_header"),
                false,
                true,
                None,
            ),
            (
                "TreeView",
                Some("rows"),
                Some("tree"),
                true,
                false,
                Some("flex_column"),
            ),
            (
                "PropertyGrid",
                Some("rows"),
                Some("grid"),
                true,
                false,
                Some("flex_column"),
            ),
            ("TileGrid", Some("items"), Some("grid"), false, false, None),
            ("GridView", Some("items"), Some("grid"), false, false, None),
            (
                "MenuBar",
                Some("options"),
                Some("menu_bar"),
                true,
                false,
                Some("flex_row"),
            ),
            (
                "Menu",
                Some("text"),
                Some("menu"),
                true,
                true,
                Some("flex_column"),
            ),
            (
                "Toolbar",
                None,
                Some("toolbar"),
                true,
                false,
                Some("flex_row"),
            ),
            (
                "StatusBar",
                Some("text"),
                Some("status"),
                true,
                false,
                Some("flex_row"),
            ),
            (
                "Dock",
                Some("dock_layout"),
                Some("group"),
                true,
                false,
                Some("dock"),
            ),
            (
                "DockView",
                Some("dock_layout"),
                Some("group"),
                true,
                false,
                Some("dock"),
            ),
            (
                "FloatingWindow",
                Some("text"),
                Some("window"),
                true,
                true,
                Some("flex_column"),
            ),
            (
                "Pane",
                Some("text"),
                Some("pane"),
                true,
                true,
                Some("flex_column"),
            ),
            ("Splitter", None, Some("splitter"), false, false, None),
            (
                "Popup",
                None,
                Some("dialog"),
                true,
                false,
                Some("flex_column"),
            ),
            (
                "Modal",
                Some("text"),
                Some("dialog"),
                true,
                true,
                Some("flex_column"),
            ),
            ("Rect", None, None, true, false, None),
            ("Circle", None, None, true, false, None),
            ("Line", None, None, true, false, None),
            ("Path", None, None, true, false, None),
            ("Slot", Some("text"), None, true, false, None),
            (
                "Choices",
                None,
                Some("list"),
                true,
                false,
                Some("flex_column"),
            ),
            // M8.1 Standard Desktop / Web / Game Widget Kinds
            (
                "Checkbox",
                Some("text"),
                Some("check_box"),
                false,
                true,
                None,
            ),
            (
                "RadioButton",
                Some("text"),
                Some("radio"),
                false,
                true,
                None,
            ),
            (
                "TextArea",
                Some("text"),
                Some("text_input"),
                false,
                true,
                None,
            ),
            ("ListBox", Some("options"), Some("list"), true, true, None),
            (
                "ScrollView",
                None,
                Some("scroll_view"),
                true,
                false,
                Some("scroll"),
            ),
            (
                "TableView",
                Some("columns"),
                Some("table"),
                true,
                false,
                Some("flex_column"),
            ),
            (
                "TreeTable",
                Some("columns"),
                Some("tree_grid"),
                true,
                false,
                Some("flex_column"),
            ),
            (
                "ContextMenu",
                Some("options"),
                Some("menu"),
                true,
                true,
                Some("flex_column"),
            ),
            (
                "TabGroup",
                Some("tabs"),
                Some("tab_list"),
                true,
                true,
                Some("flex_column"),
            ),
            (
                "Tabs",
                Some("tabs"),
                Some("tab_list"),
                true,
                true,
                Some("flex_column"),
            ),
            (
                "Dialog",
                Some("text"),
                Some("dialog"),
                true,
                true,
                Some("flex_column"),
            ),
            (
                "ColorPicker",
                Some("value"),
                Some("color_well"),
                false,
                false,
                None,
            ),
            (
                "FilePicker",
                Some("text"),
                Some("button"),
                false,
                true,
                None,
            ),
            ("Badge", Some("text"), Some("status"), false, true, None),
            ("Divider", None, Some("splitter"), false, false, None),
            ("Chart", Some("text"), Some("img"), false, false, None),
            (
                "Donut",
                Some("text"),
                Some("progress_indicator"),
                false,
                false,
                None,
            ),
            (
                "Panel",
                Some("text"),
                Some("region"),
                true,
                false,
                Some("flex_column"),
            ),
            (
                "Card",
                Some("text"),
                Some("region"),
                true,
                false,
                Some("flex_column"),
            ),
            // M10c Editor & Utility Widgets (`C8`, `N12`)
            (
                "Collapsible",
                Some("text"),
                Some("group"),
                true,
                true,
                Some("flex_column"),
            ),
            (
                "Spinner",
                Some("text"),
                Some("progress_indicator"),
                false,
                false,
                None,
            ),
            ("Link", Some("text"), Some("link"), false, true, None),
        ];
        for &(kind, pos, role, container, text, layout) in kinds {
            c.register_node_kind(NodeKindSpec {
                kind: kind.into(),
                positional_prop: pos.map(String::from),
                default_role: role.map(String::from),
                is_container: container,
                supports_text: text,
                layout_algorithm: layout.map(String::from),
            });
        }

        // Built-in reusable semantic styles per theme (M9 Semantic Compression;
        // document-defined `style Name:` rules always override built-in theme styles).
        c.register_default_theme_styles();

        c
    }

    fn register_default_theme_styles(&mut self) {
        let mk = |name: &str, pairs: Vec<(&str, PropValue)>| -> StyleDef {
            let mut props = IndexMap::new();
            for (k, v) in pairs {
                props.insert(k.to_string(), v);
            }
            StyleDef {
                name: name.to_string(),
                props,
                states: Vec::new(),
                transitions: Vec::new(),
                span: None,
            }
        };
        let px = |v: f32| PropValue::Literal(TypedValue::Length(Length::Px(v)));
        let i_v = |v: i64| PropValue::Literal(TypedValue::Int(v));
        let col = |r: u8, g: u8, b: u8| PropValue::Literal(TypedValue::Color(Color::rgb(r, g, b)));
        let tok = |t: &str| PropValue::ThemeToken(t.to_string());
        let en = |s: &str| PropValue::Literal(TypedValue::Enum(s.to_string()));
        let bl = |b: bool| PropValue::Literal(TypedValue::Bool(b));

        for theme in ["Classic", "Studio", "Modern", "Arcane", "Graphic"] {
            let primary_fg = match theme {
                "Graphic" => col(11, 16, 22),
                "Arcane" => col(18, 15, 28),
                _ => col(255, 255, 255),
            };
            let card_radius = match theme {
                "Graphic" | "Arcane" => 8.0,
                _ => 6.0,
            };
            let styles = vec![
                mk(
                    "Primary",
                    vec![("background", tok("accent")), ("color", primary_fg)],
                ),
                mk(
                    "Danger",
                    vec![
                        ("background", col(217, 56, 67)),
                        ("color", col(255, 255, 255)),
                    ],
                ),
                mk(
                    "Secondary",
                    vec![
                        ("background", tok("surface")),
                        ("border", tok("border")),
                        ("color", tok("text")),
                    ],
                ),
                mk(
                    "Subtle",
                    vec![("background", tok("surface")), ("color", tok("muted"))],
                ),
                mk(
                    "SidePanel",
                    vec![
                        ("background", tok("bg")),
                        ("border", tok("border")),
                        ("padding", px(8.0)),
                        ("gap", px(6.0)),
                    ],
                ),
                mk(
                    "BottomPanel",
                    vec![
                        ("background", tok("bg")),
                        ("border", tok("border")),
                        ("padding", px(6.0)),
                        ("gap", px(4.0)),
                    ],
                ),
                mk(
                    "CardPanel",
                    vec![
                        ("background", tok("surface")),
                        ("border", tok("border")),
                        ("radius", px(card_radius)),
                        ("padding", px(10.0)),
                        ("gap", px(8.0)),
                    ],
                ),
                mk(
                    "CardCompact",
                    vec![
                        ("background", tok("surface")),
                        ("border", tok("border")),
                        ("radius", px(card_radius)),
                        ("padding", px(10.0)),
                        ("gap", px(4.0)),
                    ],
                ),
                mk(
                    "Heading",
                    vec![
                        ("font", px(11.0)),
                        ("weight", i_v(700)),
                        ("color", tok("accent")),
                    ],
                ),
                mk(
                    "Subheading",
                    vec![
                        ("font", px(12.0)),
                        ("weight", i_v(600)),
                        ("color", tok("text")),
                    ],
                ),
                mk("Muted", vec![("font", px(11.0)), ("color", tok("muted"))]),
                mk(
                    "Viewport",
                    vec![("viewport_hole", bl(true)), ("border", tok("border"))],
                ),
                mk(
                    "ToolRow",
                    vec![
                        ("padding", px(6.0)),
                        ("gap", px(8.0)),
                        ("align", en("center")),
                    ],
                ),
                mk("VDivider", vec![("width", px(1.0)), ("height", px(22.0))]),
                mk("HDivider", vec![("height", px(1.0))]),
            ];
            for st in styles {
                self.register_theme_style(theme, st);
            }
        }
    }

    pub fn register_theme_style(&mut self, theme: impl Into<String>, style: StyleDef) {
        self.theme_styles
            .entry(theme.into())
            .or_default()
            .insert(style.name.clone(), style);
    }

    pub fn theme_style(&self, theme: &str, name: &str) -> Option<&StyleDef> {
        self.theme_styles
            .get(theme)
            .and_then(|styles| styles.get(name))
    }

    pub fn reg_prop(&mut self, spec: PropertySpec) {
        let id = spec.id.clone();
        for a in &spec.aliases {
            self.aliases.insert(a.clone(), id.clone());
        }
        self.properties.insert(id, spec);
    }

    pub fn register_property(&mut self, spec: PropertySpec) {
        self.reg_prop(spec);
    }

    pub fn register_node_kind(&mut self, spec: NodeKindSpec) {
        self.node_kinds.insert(spec.kind.clone(), spec);
    }

    pub fn register_theme(&mut self, name: impl Into<String>) {
        self.themes.insert(name.into());
    }

    pub fn register_layout(&mut self, name: impl Into<String>) {
        self.layouts.insert(name.into());
    }

    pub fn register_material(&mut self, name: impl Into<String>) {
        self.materials.insert(name.into());
    }

    pub fn register_flag(&mut self, flag: impl Into<String>) {
        self.allowed_flags.insert(flag.into());
    }

    pub fn register_theme_token(&mut self, token: impl Into<String>) {
        self.theme_tokens.insert(token.into());
    }

    pub fn resolve_property_id<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        if self.properties.contains_key(name) {
            Some(name)
        } else {
            self.aliases.get(name).map(|s| s.as_str())
        }
    }

    pub fn property(&self, name: &str) -> Option<&PropertySpec> {
        let canon = self.resolve_property_id(name)?;
        self.properties.get(canon)
    }

    pub fn all_properties(&self) -> impl Iterator<Item = &PropertySpec> {
        self.properties.values()
    }

    pub fn all_node_kinds(&self) -> impl Iterator<Item = &NodeKindSpec> {
        self.node_kinds.values()
    }

    pub fn node_kind(&self, kind: &str) -> Option<&NodeKindSpec> {
        self.node_kinds.get(kind)
    }

    pub fn has_theme(&self, name: &str) -> bool {
        self.themes.contains(name)
    }

    pub fn has_layout(&self, name: &str) -> bool {
        self.layouts.contains(name)
    }

    pub fn has_flag(&self, flag: &str) -> bool {
        self.allowed_flags.contains(flag)
    }

    pub fn has_theme_token(&self, token: &str) -> bool {
        self.theme_tokens.contains(token)
    }

    /// Parse a raw AUL literal RHS according to a registered property's `ValueType`.
    pub fn parse_property_literal(
        &self,
        prop_name: &str,
        raw: &str,
    ) -> Result<(String, TypedValue), String> {
        let spec = self
            .property(prop_name)
            .ok_or_else(|| format!("unknown property '{prop_name}'"))?;
        let canon = spec.id.clone();
        let val = parse_typed_literal(&spec.value_type, raw)?;
        spec.validate_value(&val)?;
        Ok((canon, val))
    }
}

pub fn parse_typed_literal(ty: &ValueType, raw: &str) -> Result<TypedValue, String> {
    let s = raw.trim();
    match ty {
        ValueType::Bool => match s {
            "true" => Ok(TypedValue::Bool(true)),
            "false" => Ok(TypedValue::Bool(false)),
            _ => Err(format!("expected bool, got '{s}'")),
        },
        ValueType::Int => {
            let v: i64 = s
                .parse()
                .map_err(|_| format!("expected integer, got '{s}'"))?;
            Ok(TypedValue::Int(v))
        }
        ValueType::Float => {
            let v: f64 = s
                .parse()
                .map_err(|_| format!("expected finite float, got '{s}'"))?;
            if !v.is_finite() {
                return Err(format!("nonfinite float '{s}'"));
            }
            Ok(TypedValue::Float(v))
        }
        ValueType::Duration => {
            let ms = parse_duration_ms(s)?;
            Ok(TypedValue::DurationMs(ms))
        }
        ValueType::Length => Ok(TypedValue::Length(Length::parse(s)?)),
        ValueType::Insets => {
            if let Ok(l) = Length::parse(s) {
                Ok(TypedValue::Length(l))
            } else {
                Err(format!("invalid padding/insets '{s}'"))
            }
        }
        ValueType::Color => Ok(TypedValue::Color(Color::parse(s)?)),
        ValueType::ColorOrGradient => {
            if let Some(grad) = try_parse_linear_gradient(s)? {
                Ok(TypedValue::Gradient(grad))
            } else if let Ok(c) = Color::parse(s) {
                Ok(TypedValue::Color(c))
            } else {
                // Allow string tokens like unquoted CSS keywords/references if quoted
                if s.starts_with('"') && s.ends_with('"') {
                    let unq: String =
                        serde_json::from_str(s).map_err(|e| format!("bad string: {e}"))?;
                    Ok(TypedValue::String(unq))
                } else {
                    Err(format!("invalid color or gradient '{s}'"))
                }
            }
        }
        ValueType::Enum(allowed) => {
            let clean = unquote_if_quoted(s)?;
            if allowed.iter().any(|a| a == &clean) {
                Ok(TypedValue::Enum(clean))
            } else {
                Err(format!(
                    "invalid enum value '{clean}', expected one of: {}",
                    allowed.join(", ")
                ))
            }
        }
        ValueType::GridTracks => {
            if s.starts_with('[') && s.ends_with(']') {
                let inner = &s[1..s.len() - 1];
                let mut tracks = Vec::new();
                for part in inner.split(',') {
                    let p = part.trim();
                    if !p.is_empty() {
                        tracks.push(Length::parse(p)?);
                    }
                }
                if tracks.is_empty() {
                    return Err("empty grid tracks".to_string());
                }
                Ok(TypedValue::GridTracks(tracks))
            } else {
                let n: i64 = s
                    .parse()
                    .map_err(|_| format!("invalid cols '{s}' (expected int or [tracks])"))?;
                if n <= 0 {
                    return Err(format!("cols must be positive, got {n}"));
                }
                if n > MAX_GRID_COLS {
                    return Err(format!("cols must be at most {MAX_GRID_COLS}, got {n}"));
                }
                Ok(TypedValue::Int(n))
            }
        }
        ValueType::String | ValueType::PathRef | ValueType::AssetRef => {
            let clean = unquote_if_quoted(s)?;
            match ty {
                ValueType::PathRef => Ok(TypedValue::PathRef(clean)),
                ValueType::AssetRef => Ok(TypedValue::AssetRef(clean)),
                _ => Ok(TypedValue::String(clean)),
            }
        }
        ValueType::Any => {
            if s == "true" {
                Ok(TypedValue::Bool(true))
            } else if s == "false" {
                Ok(TypedValue::Bool(false))
            } else if s.starts_with('"') && s.ends_with('"') {
                let unq: String = serde_json::from_str(s).map_err(|e| e.to_string())?;
                Ok(TypedValue::String(unq))
            } else if let Ok(v) = s.parse::<i64>() {
                Ok(TypedValue::Int(v))
            } else if let Ok(v) = s.parse::<f64>() {
                if !v.is_finite() {
                    return Err(format!("nonfinite number '{s}'"));
                }
                Ok(TypedValue::Float(v))
            } else if let Ok(c) = Color::parse(s) {
                Ok(TypedValue::Color(c))
            } else {
                Ok(TypedValue::String(s.to_string()))
            }
        }
        ValueType::Optional(inner) => {
            if s == "null" || s == "none" {
                Ok(TypedValue::Null)
            } else {
                parse_typed_literal(inner, s)
            }
        }
        _ => Ok(TypedValue::String(unquote_if_quoted(s)?)),
    }
}

pub fn parse_duration_ms(s: &str) -> Result<f64, String> {
    let s = s.trim();
    if let Some(ms) = s.strip_suffix("ms") {
        let v: f64 = ms.parse().map_err(|_| format!("invalid duration '{s}'"))?;
        if !v.is_finite() || v < 0.0 {
            return Err(format!("invalid duration '{s}'"));
        }
        Ok(v)
    } else if let Some(sec) = s.strip_suffix('s') {
        let v: f64 = sec.parse().map_err(|_| format!("invalid duration '{s}'"))?;
        if !v.is_finite() || v < 0.0 {
            return Err(format!("invalid duration '{s}'"));
        }
        Ok(v * 1000.0)
    } else {
        let v: f64 = s.parse().map_err(|_| format!("invalid duration '{s}'"))?;
        if !v.is_finite() || v < 0.0 {
            return Err(format!("invalid duration '{s}'"));
        }
        Ok(v)
    }
}

fn try_parse_linear_gradient(s: &str) -> Result<Option<LinearGradient>, String> {
    let Some(inner) = s.strip_prefix("linear(").and_then(|x| x.strip_suffix(')')) else {
        return Ok(None);
    };
    let parts: Vec<&str> = inner.split(',').map(|p| p.trim()).collect();
    if parts.len() < 3 {
        return Err(format!("linear() needs angle and >=2 colors: '{s}'"));
    }
    let angle_deg: f32 = parts[0]
        .trim_end_matches("deg")
        .parse()
        .map_err(|_| format!("invalid linear gradient angle in '{s}'"))?;
    let color_parts = &parts[1..];
    let n = color_parts.len();
    let mut stops = Vec::with_capacity(n);
    for (idx, cp) in color_parts.iter().enumerate() {
        // Support both `#ff0000` (evenly spaced) and `#ff0000@25%` / `#ff0000 25%` (explicit offset)
        let (color_str, explicit_off) = if let Some((c, o)) = cp.split_once('@') {
            (c.trim(), Some(o.trim()))
        } else {
            let mut ws = cp.split_whitespace();
            let c = ws.next().unwrap_or(cp);
            (c, ws.next())
        };
        let color = Color::parse(color_str)?;
        let offset = if let Some(off_str) = explicit_off {
            if let Some(pct) = off_str.strip_suffix('%') {
                let p: f32 = pct
                    .parse()
                    .map_err(|_| format!("invalid gradient stop offset '{off_str}'"))?;
                p / 100.0
            } else {
                off_str
                    .parse::<f32>()
                    .map_err(|_| format!("invalid gradient stop offset '{off_str}'"))?
            }
        } else if n == 1 {
            0.0
        } else {
            idx as f32 / (n - 1) as f32
        };
        stops.push(GradientStop { offset, color });
    }
    let grad = LinearGradient { angle_deg, stops };
    grad.validate()?;
    Ok(Some(grad))
}

fn unquote_if_quoted(s: &str) -> Result<String, String> {
    if s.starts_with('"') {
        serde_json::from_str(s).map_err(|e| format!("invalid quoted string '{s}': {e}"))
    } else {
        Ok(s.to_string())
    }
}
