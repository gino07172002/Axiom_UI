//! Feature-flag coexistence & rollback contract with `egui`, typed `RuntimeCommandBus`,
//! and Axiom Editor `layout.rs` Spec v1 dock bridge (`INT-01`).

use crate::lowering::UiRuntimeSnapshot;
use crate::uidoc::{validate_command, AdapterError, RuntimeCommand, Scalar, UiDocument, Widget};
use axiom_ui_core::Rect;
use axiom_ui_widgets::dock::{DockController, DockNode, DockWorkspace, FloatingPane, SplitAxis};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Feature-flag backend mode preserving `egui` intact until human visual parity sign-off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum UiBackendMode {
    /// Default safe fallback: keeps Axiom's existing `egui` UI & Editor untouched.
    #[default]
    EguiLegacy,
    /// Coexistence stage: `ui.document` renders natively via `AxiomWgpuRenderer` (`LoadOp::Load`),
    /// while Editor chrome and legacy plugin `RuntimeSystem::draw_ui` remain on `egui`.
    AxiomHybrid {
        ui_document_native: bool,
        editor_chrome_egui: bool,
        legacy_draw_ui_egui: bool,
    },
    /// Post-sign-off full native mode (only enabled after human visual parity approval).
    AxiomFull,
}

/// Deterministic decision returned by `select_backend`, never silently dropping features.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendDecision {
    pub requested: UiBackendMode,
    pub effective: UiBackendMode,
    pub fell_back_to_egui: bool,
    pub reasons: Vec<String>,
}

/// Selects the active UI backend with explicit fallback safety when legacy plugin `draw_ui`
/// hooks exist or when human visual sign-off has not been explicitly granted.
pub fn select_backend(
    requested: UiBackendMode,
    doc: &UiDocument,
    has_legacy_plugin_draw_ui: bool,
    human_visual_parity_approved: bool,
) -> BackendDecision {
    let mut reasons = Vec::new();
    match requested {
        UiBackendMode::EguiLegacy => BackendDecision {
            requested,
            effective: UiBackendMode::EguiLegacy,
            fell_back_to_egui: false,
            reasons: vec!["default egui backend selected".into()],
        },
        UiBackendMode::AxiomHybrid {
            ui_document_native,
            editor_chrome_egui,
            legacy_draw_ui_egui,
        } => {
            if let Err(e) = doc.expand_templates().and_then(|d| {
                d.validate_expanded()?;
                Ok(())
            }) {
                reasons.push(format!(
                    "ui.document validation failed ({e}); falling back to egui"
                ));
                return BackendDecision {
                    requested,
                    effective: UiBackendMode::EguiLegacy,
                    fell_back_to_egui: true,
                    reasons,
                };
            }
            let effective_legacy = legacy_draw_ui_egui || has_legacy_plugin_draw_ui;
            if has_legacy_plugin_draw_ui && !legacy_draw_ui_egui {
                reasons.push(
                    "legacy plugin RuntimeSystem::draw_ui present; keeping egui overlay active"
                        .into(),
                );
            }
            BackendDecision {
                requested,
                effective: UiBackendMode::AxiomHybrid {
                    ui_document_native,
                    editor_chrome_egui,
                    legacy_draw_ui_egui: effective_legacy,
                },
                fell_back_to_egui: false,
                reasons,
            }
        }
        UiBackendMode::AxiomFull => {
            if !human_visual_parity_approved {
                reasons.push(
                    "human visual parity gate not yet signed off; preserving egui fallback per ADR-0014"
                        .into(),
                );
                return BackendDecision {
                    requested,
                    effective: UiBackendMode::AxiomHybrid {
                        ui_document_native: true,
                        editor_chrome_egui: true,
                        legacy_draw_ui_egui: has_legacy_plugin_draw_ui,
                    },
                    fell_back_to_egui: true,
                    reasons,
                };
            }
            if has_legacy_plugin_draw_ui {
                reasons.push(
                    "legacy plugin draw_ui detected; retaining egui overlay until plugin migrates"
                        .into(),
                );
                return BackendDecision {
                    requested,
                    effective: UiBackendMode::AxiomHybrid {
                        ui_document_native: true,
                        editor_chrome_egui: false,
                        legacy_draw_ui_egui: true,
                    },
                    fell_back_to_egui: true,
                    reasons,
                };
            }
            BackendDecision {
                requested,
                effective: UiBackendMode::AxiomFull,
                fell_back_to_egui: false,
                reasons,
            }
        }
    }
}

/// Typed host-side record produced when `RuntimeCommandBus` executes a `RuntimeCommand`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DispatchedCommand {
    pub command: RuntimeCommand,
    pub applied_locale: Option<String>,
    pub opened_page: Option<String>,
    pub closed_page: Option<String>,
}

/// Deterministic `RuntimeCommand` validator and dispatcher shared by UI clicks, scenarios, and
/// loopback commands — exact atomic `Batch` validation before applying any item.
#[derive(Default)]
pub struct RuntimeCommandBus {
    pub history: Vec<DispatchedCommand>,
}

impl RuntimeCommandBus {
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates and executes `cmd` against `doc` and `snapshot`.
    /// For `Batch`, validates every command first so partial failures never mutate state.
    pub fn execute(
        &mut self,
        doc: &UiDocument,
        snapshot: &mut UiRuntimeSnapshot,
        cmd: RuntimeCommand,
    ) -> Result<Vec<DispatchedCommand>, AdapterError> {
        validate_command(&cmd, 0)?;
        self.validate_against_doc(doc, &cmd)?;

        let mut emitted = Vec::new();
        match cmd {
            RuntimeCommand::Batch { commands } => {
                for c in commands {
                    emitted.push(self.apply_single(doc, snapshot, c)?);
                }
            }
            other => {
                emitted.push(self.apply_single(doc, snapshot, other)?);
            }
        }
        self.history.extend(emitted.clone());
        Ok(emitted)
    }

    fn validate_against_doc(
        &self,
        doc: &UiDocument,
        cmd: &RuntimeCommand,
    ) -> Result<(), AdapterError> {
        match cmd {
            RuntimeCommand::Batch { commands } => {
                for c in commands {
                    self.validate_against_doc(doc, c)?;
                }
            }
            RuntimeCommand::Locale { locale } => {
                if !doc.catalogs.contains_key(locale) {
                    return Err(AdapterError::validation(
                        "/command/locale",
                        format!("unknown locale '{locale}'"),
                    ));
                }
            }
            RuntimeCommand::Open { page } => {
                if !doc.pages.contains_key(page) {
                    return Err(AdapterError::validation(
                        "/command/open",
                        format!("unknown page '{page}'"),
                    ));
                }
            }
            RuntimeCommand::Close { page: Some(page) } => {
                if !doc.pages.contains_key(page) {
                    return Err(AdapterError::validation(
                        "/command/close",
                        format!("unknown page '{page}'"),
                    ));
                }
            }
            RuntimeCommand::Slide { widget, value } => {
                let Some(Widget::Slider { min, max, .. }) =
                    doc.widgets.iter().find(|w| w.id() == widget)
                else {
                    return Err(AdapterError::validation(
                        "/command/slide",
                        format!("unknown slider widget '{widget}'"),
                    ));
                };
                if !value.is_finite() || min > max {
                    return Err(AdapterError::validation(
                        "/command/slide",
                        "invalid slider range or non-finite value",
                    ));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn apply_single(
        &self,
        doc: &UiDocument,
        snapshot: &mut UiRuntimeSnapshot,
        cmd: RuntimeCommand,
    ) -> Result<DispatchedCommand, AdapterError> {
        let mut applied_locale = None;
        let mut opened_page = None;
        let mut closed_page = None;

        match &cmd {
            RuntimeCommand::Locale { locale } => {
                snapshot.locale = locale.clone();
                applied_locale = Some(locale.clone());
            }
            RuntimeCommand::Open { page } => {
                if !snapshot.open_pages.contains(page) {
                    snapshot.open_pages.push(page.clone());
                }
                opened_page = Some(page.clone());
            }
            RuntimeCommand::Close { page } => match page {
                Some(p) => {
                    snapshot.open_pages.retain(|x| x != p);
                    closed_page = Some(p.clone());
                }
                None => {
                    closed_page = snapshot.open_pages.pop();
                }
            },
            RuntimeCommand::Slide { widget, value } => {
                if let Some(Widget::Slider {
                    min,
                    max,
                    step,
                    variable,
                    command,
                    ..
                }) = doc.widgets.iter().find(|w| w.id() == widget)
                {
                    let mut v = value.clamp(*min, *max);
                    if let Some(s) = step {
                        if *s > 0.0 {
                            v = (*min + ((v - *min) / *s).round() * *s).clamp(*min, *max);
                        }
                    }
                    snapshot.slider_values.insert(widget.clone(), v);
                    if let Some(var) = variable {
                        snapshot.variables.insert(var.clone(), Scalar::Number(v));
                    }
                    if let Some(RuntimeCommand::Setting { key, .. }) = command {
                        snapshot.settings.insert(key.clone(), Value::from(v));
                    }
                }
            }
            RuntimeCommand::Setting { key, value } => {
                snapshot.settings.insert(key.clone(), value.clone());
            }
            RuntimeCommand::Call { .. }
            | RuntimeCommand::Choose { .. }
            | RuntimeCommand::Emit { .. }
            | RuntimeCommand::Batch { .. } => {}
        }

        Ok(DispatchedCommand {
            command: cmd,
            applied_locale,
            opened_page,
            closed_page,
        })
    }
}

/// All 21 built-in dock tab names from Axiom Editor (`crates/axiom-runtime/src/editor/layout.rs`).
pub const AXIOM_EDITOR_DOCK_TABS: [&str; 21] = [
    "hierarchy",
    "scene",
    "game",
    "inspector",
    "changes",
    "proposals",
    "history",
    "problems",
    "scenarios",
    "graphs",
    "assets",
    "agent",
    "world",
    "ui_editor",
    "console",
    "profiler",
    "trace",
    "input_map",
    "localization",
    "animation",
    "vfx",
];

/// Verifies and round-trips Axiom Editor's `layout.rs` Spec v1 JSON
/// (`{"v":1,"main":NODE,"windows":[{"rect":[x,y,w,h],"node":NODE}]}`)
/// losslessly through Axiom UI's native `DockController` (`DockWorkspace`).
pub fn round_trip_editor_dock_spec_v1(spec_json: &str) -> Result<String, AdapterError> {
    let raw: Value = serde_json::from_str(spec_json)?;
    let v = raw.get("v").and_then(Value::as_u64).unwrap_or(0) as u32;
    if v != 1 {
        return Err(AdapterError::validation("/dock/v", "expected Spec v1"));
    }
    let main_val = raw
        .get("main")
        .ok_or_else(|| AdapterError::validation("/dock/main", "missing main dock node"))?;
    let main = parse_axiom_spec_node(main_val)?;
    let mut windows = Vec::new();
    if let Some(arr) = raw.get("windows").and_then(Value::as_array) {
        for (idx, w) in arr.iter().enumerate() {
            let rect = w
                .get("rect")
                .and_then(Value::as_array)
                .filter(|r| r.len() == 4)
                .ok_or_else(|| {
                    AdapterError::validation(
                        format!("/dock/windows/{idx}/rect"),
                        "expected [x,y,w,h]",
                    )
                })?;
            let bounds = Rect::new(
                rect[0].as_f64().unwrap_or(0.0) as f32,
                rect[1].as_f64().unwrap_or(0.0) as f32,
                rect[2].as_f64().unwrap_or(400.0) as f32,
                rect[3].as_f64().unwrap_or(400.0) as f32,
            );
            let node_val = w.get("node").ok_or_else(|| {
                AdapterError::validation(format!("/dock/windows/{idx}/node"), "missing node")
            })?;
            windows.push(FloatingPane {
                surface_id: (idx + 2) as u64,
                bounds,
                root: parse_axiom_spec_node(node_val)?,
            });
        }
    }

    // Validate through native Axiom UI DockController (checks unique pane IDs, positive bounds, depth)
    let ws = DockWorkspace {
        v: 1,
        main,
        windows,
    };
    let ctrl = DockController::new(ws)
        .map_err(|e| AdapterError::Core(format!("dock validation failed: {e}")))?;
    // Also exercise DockController native JSON persistence round-trip
    let native_json = ctrl
        .to_json()
        .map_err(|e| AdapterError::Core(format!("dock native serialize failed: {e}")))?;
    let reloaded = DockController::from_json(&native_json)
        .map_err(|e| AdapterError::Core(format!("dock native deserialize failed: {e}")))?;

    let spec_out = json!({
        "v": 1,
        "main": emit_axiom_spec_node(&reloaded.workspace.main),
        "windows": reloaded.workspace.windows.iter().map(|w| json!({
            "rect": [w.bounds.x, w.bounds.y, w.bounds.w, w.bounds.h],
            "node": emit_axiom_spec_node(&w.root),
        })).collect::<Vec<_>>()
    });
    Ok(serde_json::to_string(&spec_out)?)
}

fn parse_axiom_spec_node(val: &Value) -> Result<DockNode, AdapterError> {
    if let Some(tabs) = val.get("tabs").and_then(Value::as_array) {
        let panes: Vec<String> = tabs
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect();
        let selected = val.get("active").and_then(Value::as_u64).unwrap_or(0) as usize;
        return Ok(DockNode::TabGroup { selected, panes });
    }
    if let Some(split) = val.get("split").and_then(Value::as_str) {
        let axis = match split {
            "h" => SplitAxis::Horizontal,
            "v" => SplitAxis::Vertical,
            other => {
                return Err(AdapterError::validation(
                    "/dock/split",
                    format!("unknown split axis '{other}'"),
                ))
            }
        };
        let ratio = val.get("fraction").and_then(Value::as_f64).unwrap_or(0.5) as f32;
        let a = val
            .get("a")
            .ok_or_else(|| AdapterError::validation("/dock/a", "missing split child a"))?;
        let b = val
            .get("b")
            .ok_or_else(|| AdapterError::validation("/dock/b", "missing split child b"))?;
        return Ok(DockNode::Split {
            axis,
            ratio,
            first: Box::new(parse_axiom_spec_node(a)?),
            second: Box::new(parse_axiom_spec_node(b)?),
        });
    }
    Err(AdapterError::validation(
        "/dock/node",
        "expected either {tabs,active} or {split,fraction,a,b}",
    ))
}

fn emit_axiom_spec_node(node: &DockNode) -> Value {
    match node {
        DockNode::TabGroup { selected, panes } => json!({
            "tabs": panes,
            "active": selected,
        }),
        DockNode::Split {
            axis,
            ratio,
            first,
            second,
        } => json!({
            "split": match axis { SplitAxis::Horizontal => "h", SplitAxis::Vertical => "v" },
            "fraction": ratio,
            "a": emit_axiom_spec_node(first),
            "b": emit_axiom_spec_node(second),
        }),
    }
}
