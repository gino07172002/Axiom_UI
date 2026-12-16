//! `axiom-ui-core`: Backend-neutral Typed UI IR, Retained Runtime, Layout, Hit-Testing,
//! Expression/Behavior VM, Skin/Control Contract, Virtualization, and Display List IR.

pub mod animation;
pub mod behavior;
pub mod catalog;
pub mod display_list;
pub mod expr;
pub mod hit;
pub mod incremental;
pub mod ir;
pub mod layout;
pub mod runtime;
pub mod skin;
pub mod types;
pub mod virtual_list;

pub use animation::{ActiveAnimation, AnimationEngine, ClockDomain, WorldSurfacePlane};
pub use behavior::{ComposableProgram, ComposableRuntime, ResolvedPrimitive};
pub use catalog::{AnimationSupport, Catalog, NodeKindSpec, PropertySpec, PropertyValidator};
pub use display_list::{
    parse_and_validate_display_json, validate_display_list, BlendMode, DisplayCmd, DisplayList,
    DropShadow, FilterOp, GlyphItem, NineSlice, NineSliceCenter, PaintFill, ResourceHandle,
    StrokeStyle, TextAlign, DISPLAY_LIST_VERSION,
};
pub use expr::{eval_expr, parse_expr, ExprAst, ExprEnv, ExprVal};
pub use hit::{hit_test, HitNode};
pub use incremental::{IncrementalCounters, IncrementalScene, RetainedNode};
pub use ir::{
    AuthorDocument, AxisMapping, BehaviorCmd, BehaviorDef, BehaviorUse, CompiledTemplate,
    ComponentDef, ComponentParam, Easing, InteractionState, IrNode, ParamType, PropValue,
    RepeatSpec, ShadowSpec, SkinDef, SkinSlotDef, StateRule, StyleDef, TransitionRule,
    SCHEMA_VERSION,
};
pub use layout::{
    compute_layout, AlignItems, Anchor, Constraints, CustomLayoutAlgorithm, DomainProjection,
    HeuristicTextMeasurer, JustifyContent, LayoutNode, LayoutOutput, LayoutRegistry, LayoutStyle,
    TextMeasurer,
};
pub use runtime::{
    dispatch_event, resolve_property, state_map, AnimComposeMode, AnimOverlay, CascadeInput,
    DispatchResult, EventPhase, GestureAction, GestureArbiter, GestureConfig, GestureKind,
    HostWriteCommand, InstanceId, InstanceSpec, InstanceTree, LifecycleEvent, LiveInstance,
    PropResolution, ProvenanceStep, ReactiveGraph, RecognizerState, UiEvent,
};
pub use skin::{
    parse_skins_json, validate_skin, ControlSnapshot, SkinEventLog, SkinnedControlPair,
};
pub use types::{
    linear_to_srgb, point_in_polygon, srgb_to_linear, ActionRef, Affine2D, Color, ColorProfile,
    Diagnostic, DirtyFlags, FillRule, GradientStop, Insets, Length, LinearGradient, Rect, Severity,
    Shape, SourceSpan, TypedValue, UiError, ValueType, Vec2, Vec3,
};
pub use virtual_list::{
    anchor_scroll_fixed, fixed_visible_range, ActiveRowEditor, CommittedEdit, FetchState,
    OffscreenEditorPolicy, VirtualListController, VisibleRange,
};
