//! `axiom-ui-axiom-adapter` — Axiom Game Engine migration & coexistence crate (`INT-01`).
//!
//! Keeps all Axiom-specific `ui.document` schemas, `RuntimeCommand` semantics, `observe.ui_layout`
//! projections, and `egui` feature-flag fallback logic strictly outside `axiom-ui-core` (`ARCH-01`).

pub mod coexistence;
pub mod lowering;
pub mod uidoc;

pub use coexistence::{
    round_trip_editor_dock_spec_v1, select_backend, BackendDecision, DispatchedCommand,
    HostCommandContext, RuntimeCommandBus, UiBackendMode, AXIOM_EDITOR_DOCK_TABS,
};
pub use lowering::{
    eval_condition, localize, lower_to_author_document, lower_to_display_list,
    lower_to_display_list_ex, resolve_text_binding, CompiledUiDocument, HitTarget, HitTargetKind,
    LayoutObservation, LoweringOptions, ObservedPanel, ObservedRegion, ObservedScrollRegion,
    ObservedWidget, ScreenFadeOverride, UiLayoutDiagnostic, UiRuntimeSnapshot, UploadedTextureInfo,
    WidgetVisualOverride, MAX_LAYOUT_DIAGNOSTICS,
};
pub use uidoc::{
    validate_command, AdapterError, AnimationField, ButtonClass, ButtonLook, Chrome, Condition,
    DocLength, Ease, FadeDirection, FrameCenter, NameplateTheme, Operand, PanelLayout, PanelStyle,
    ProgressClass, ProgressFlash, PromptTheme, Region, RuntimeCommand, Scalar, ScreenFade,
    SlideDirection, TextBinding, TextClass, TextStyle, UiDocument, UiEffect, UiEffectKind, UiFont,
    UiFrame, UiPage, UiPanel, UiScale, UiTemplate, UiTheme, UiTrigger, UiUse, Widget,
};
