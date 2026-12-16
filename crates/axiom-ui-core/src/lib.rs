//! `axiom-ui-core`: Backend-neutral Typed UI IR, Retained Runtime, Layout, Hit-Testing,
//! Expression/Behavior VM, Skin/Control Contract, Virtualization, and Display List IR.

pub mod catalog;
pub mod ir;
pub mod types;

pub use catalog::{AnimationSupport, Catalog, NodeKindSpec, PropertySpec, PropertyValidator};
pub use ir::{
    AuthorDocument, AxisMapping, BehaviorCmd, BehaviorDef, BehaviorUse, CompiledTemplate,
    ComponentDef, ComponentParam, Easing, InteractionState, IrNode, ParamType, PropValue,
    RepeatSpec, ShadowSpec, SkinDef, SkinSlotDef, StateRule, StyleDef, TransitionRule,
    SCHEMA_VERSION,
};
pub use types::{
    linear_to_srgb, point_in_polygon, srgb_to_linear, ActionRef, Affine2D, Color, ColorProfile,
    Diagnostic, DirtyFlags, FillRule, GradientStop, Insets, Length, LinearGradient, Rect, Severity,
    Shape, SourceSpan, TypedValue, UiError, ValueType, Vec2, Vec3,
};
