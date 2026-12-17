//! Control / Visual / Skin Separation Contract & Live Skin Swap Runtime
//! (`SKIN-01`, `SKIN-02`, `SKIN-03`).
//!
//! One semantic `ControlPair` (or generic control set) drives arbitrary visual skins
//! (Classic, Studio, Modern, Arcane radial, Graphic vertical) with:
//! - Strict slot/role/shape/mapping/expression validation
//! - Live skin swap preserving Control `InstanceId`, state, and logical focus
//! - Active gesture cancellation on swap (stale release cannot activate)
//! - Atomic rollback on invalid skin (prior skin, state, and capture remain intact)
//! - Semantic role-based keyboard routing independent of skin geometry
//! - Backend-neutral validated `DisplayList` output.

use crate::display_list::{DisplayCmd, DisplayList, DropShadow, PaintFill, StrokeStyle, TextAlign};
use crate::expr::{eval_expr, parse_expr, ExprEnv, ExprVal};
use crate::ir::{AxisMapping, SkinDef, SkinSlotDef};
use crate::runtime::{InstanceId, InstanceSpec, InstanceTree};
use crate::types::{
    Color, ColorProfile, GradientStop, LinearGradient, Rect, Shape, TypedValue, UiError,
};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlSnapshot {
    pub count: i64,
    pub value: f64,
    pub focus: Option<String>,
    pub capture: Option<String>,
    pub skin: String,
    pub accessible_roles: IndexMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SkinEventLog {
    Skin(String),
    Press(String),
    Change(f64),
    Release(String),
    Cancel(String),
    Activate(i64),
}

const VALID_SKIN_PAINT_OPS: &[&str] = &["rect", "circle", "polygon", "text", "gradient", "arc"];

/// Parse a `skins.json` dictionary (matching v0.5 fixture schema) into typed `IndexMap<String, SkinDef>`.
pub fn parse_skins_json(src: &str) -> Result<IndexMap<String, SkinDef>, UiError> {
    let raw: IndexMap<String, JsonValue> = serde_json::from_str(src)
        .map_err(|e| UiError::code("invalid_skin_json", format!("bad skins JSON: {e}")))?;
    let mut out = IndexMap::new();
    for (name, val) in raw {
        let skin = parse_single_skin(&name, &val)?;
        out.insert(name, skin);
    }
    Ok(out)
}

pub fn parse_single_skin(name: &str, val: &JsonValue) -> Result<SkinDef, UiError> {
    let slots_val = val
        .get("slots")
        .and_then(|v| v.as_object())
        .ok_or_else(|| UiError::code("invalid_skin", format!("skin '{name}' missing slots")))?;
    let paint_val = val
        .get("paint")
        .and_then(|v| v.as_array())
        .ok_or_else(|| UiError::code("invalid_skin", format!("skin '{name}' missing paint")))?;

    let mut slots = IndexMap::new();
    for (slot_name, sv) in slots_val {
        let role = sv
            .get("role")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                UiError::code("invalid_skin", format!("slot '{slot_name}' missing role"))
            })?
            .to_string();
        let hit_val = sv.get("hit").ok_or_else(|| {
            UiError::code("invalid_skin", format!("slot '{slot_name}' missing hit"))
        })?;
        let hit: Shape = serde_json::from_value(hit_val.clone()).map_err(|e| {
            UiError::code(
                "invalid_skin",
                format!("slot '{slot_name}' invalid hit shape: {e}"),
            )
        })?;
        let mapping: Option<AxisMapping> = match sv.get("mapping") {
            Some(mv) => Some(serde_json::from_value(mv.clone()).map_err(|e| {
                UiError::code(
                    "invalid_skin",
                    format!("slot '{slot_name}' invalid mapping: {e}"),
                )
            })?),
            None => None,
        };
        slots.insert(slot_name.clone(), SkinSlotDef { role, hit, mapping });
    }

    Ok(SkinDef {
        name: name.to_string(),
        target_control: "ControlPair".into(),
        slots,
        paint: paint_val.clone(),
    })
}

/// Generic semantic control contract against which declarative `SkinDef`s are validated (`P2.3`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticControlSpec {
    pub control_kind: String,
    pub required_slots: Vec<(String, String)>,
}

impl SemanticControlSpec {
    pub fn new(control_kind: impl Into<String>, slots: &[(&str, &str)]) -> Self {
        Self {
            control_kind: control_kind.into(),
            required_slots: slots
                .iter()
                .map(|(k, r)| ((*k).to_string(), (*r).to_string()))
                .collect(),
        }
    }
}

/// Strictly validate a declarative `SkinDef` against semantic control slot requirements (`SKIN-02`, `SKIN-03`, `P2.3`).
/// Rejects missing required slots, role mismatches, invalid hit shapes/mappings, unknown paint ops,
/// invalid expressions, AND undeclared interactive slots that could hijack hit targets!
pub fn validate_skin(skin: &SkinDef, required_slots: &[(&str, &str)]) -> Result<(), UiError> {
    let spec = SemanticControlSpec::new(&skin.target_control, required_slots);
    validate_skin_for_spec(skin, &spec)
}

pub fn validate_skin_for_spec(skin: &SkinDef, spec: &SemanticControlSpec) -> Result<(), UiError> {
    if !spec.control_kind.is_empty() && skin.target_control != spec.control_kind {
        return Err(UiError::code(
            "control_mismatch",
            format!(
                "skin '{}' targets '{}', expected '{}'",
                skin.name, skin.target_control, spec.control_kind
            ),
        ));
    }
    let allowed_names: std::collections::HashSet<&str> = spec
        .required_slots
        .iter()
        .map(|(n, _)| n.as_str())
        .collect();
    for slot_name in skin.slots.keys() {
        if !allowed_names.contains(slot_name.as_str()) {
            return Err(UiError::code(
                "undeclared_slot",
                format!(
                    "skin '{}' declares unauthorized interactive slot '{slot_name}' not in control '{}'",
                    skin.name, spec.control_kind
                ),
            ));
        }
    }
    for (slot_name, expected_role) in &spec.required_slots {
        let slot = skin.slots.get(slot_name).ok_or_else(|| {
            UiError::code(
                "missing_slot",
                format!("skin '{}' missing slot '{slot_name}'", skin.name),
            )
        })?;
        if &slot.role != expected_role {
            return Err(UiError::code(
                "role_mismatch",
                format!(
                    "slot '{slot_name}' role '{}' does not match required '{expected_role}'",
                    slot.role
                ),
            ));
        }
        slot.hit
            .validate()
            .map_err(|e| UiError::code("invalid_hit_shape", e))?;
        if expected_role == "slider" {
            let mapping = slot.mapping.as_ref().ok_or_else(|| {
                UiError::code(
                    "missing_mapping",
                    format!("slider slot '{slot_name}' requires coordinate mapping"),
                )
            })?;
            mapping
                .validate()
                .map_err(|e| UiError::code("invalid_mapping", e))?;
        }
    }

    for cmd in &skin.paint {
        let Some(obj) = cmd.as_object() else {
            return Err(UiError::code(
                "invalid_paint",
                "paint op must be JSON object",
            ));
        };
        let Some(op) = obj.get("op").and_then(|v| v.as_str()) else {
            return Err(UiError::code("invalid_paint", "paint op missing 'op'"));
        };
        if !VALID_SKIN_PAINT_OPS.contains(&op) {
            return Err(UiError::code(
                "unknown_paint_op",
                format!("unknown skin paint op '{op}'"),
            ));
        }
        // Validate every `=...` expression early (rejects `eval()`, syntax errors, etc.)
        validate_json_expressions(cmd)?;
    }

    Ok(())
}

fn validate_json_expressions(v: &JsonValue) -> Result<(), UiError> {
    match v {
        JsonValue::String(s) => {
            if let Some(expr) = s.strip_prefix('=') {
                parse_expr(expr)?;
            }
        }
        JsonValue::Array(arr) => {
            for item in arr {
                validate_json_expressions(item)?;
            }
        }
        JsonValue::Object(map) => {
            for val in map.values() {
                validate_json_expressions(val)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct ActiveSlotGesture {
    slot: String,
    pointer_id: u32,
}

/// Semantic ControlPair (Button `activate` + Slider `adjust`) backed by Retained `InstanceTree`
/// and hot-swappable declarative `SkinDef`s (`SKIN-01`, `SKIN-02`, `SKIN-03`).
#[derive(Debug, Clone)]
pub struct SkinnedControlPair {
    pub skins: IndexMap<String, SkinDef>,
    pub instances: InstanceTree,
    active_skin: String,
    active_gesture: Option<ActiveSlotGesture>,
    pub log: Vec<SkinEventLog>,
    pub viewport_w: f32,
    pub viewport_h: f32,
}

impl SkinnedControlPair {
    const REQUIRED_SLOTS: &'static [(&'static str, &'static str)] =
        &[("activate", "button"), ("adjust", "slider")];

    pub fn new(skins: IndexMap<String, SkinDef>, initial_skin: &str) -> Result<Self, UiError> {
        let mut instances = InstanceTree::new();
        let mut btn = InstanceSpec::new(InstanceId::simple("activate"), "Button");
        btn.initial_state.insert("count".into(), TypedValue::Int(0));
        let mut sld = InstanceSpec::new(InstanceId::simple("adjust"), "Slider");
        sld.initial_state
            .insert("value".into(), TypedValue::Float(0.4));
        let mut root = InstanceSpec::new(InstanceId::simple("root"), "Root");
        root.children = vec![btn, sld];
        instances.reconcile(&root)?;

        let mut pair = Self {
            skins,
            instances,
            active_skin: String::new(),
            active_gesture: None,
            log: Vec::new(),
            viewport_w: 320.0,
            viewport_h: 184.0,
        };
        pair.swap_skin(initial_skin)?;
        Ok(pair)
    }

    pub fn count(&self) -> i64 {
        match self
            .instances
            .state(&InstanceId::simple("activate"))
            .and_then(|m| m.get("count"))
        {
            Some(TypedValue::Int(n)) => *n,
            _ => 0,
        }
    }

    pub fn value(&self) -> f64 {
        match self
            .instances
            .state(&InstanceId::simple("adjust"))
            .and_then(|m| m.get("value"))
        {
            Some(TypedValue::Float(v)) => *v,
            _ => 0.0,
        }
    }

    pub fn snapshot(&self) -> ControlSnapshot {
        let mut accessible_roles = IndexMap::new();
        // Accessible roles belong to semantic Control, independent of visual skin (`SKIN-03`)
        accessible_roles.insert("activate".into(), "button".into());
        accessible_roles.insert("adjust".into(), "slider".into());
        ControlSnapshot {
            count: self.count(),
            value: self.value(),
            focus: self.instances.focus.as_ref().map(|id| id.author_id.clone()),
            capture: self.active_gesture.as_ref().map(|g| g.slot.clone()),
            skin: self.active_skin.clone(),
            accessible_roles,
        }
    }

    /// Live skin swap (`SKIN-02`):
    /// 1. Validates target skin & dry-renders its `DisplayList` BEFORE mutating anything.
    /// 2. If invalid, returns error with ZERO side effects (prior skin, state, focus & capture intact!).
    /// 3. If valid, cancels active pointer gesture (so stale release cannot activate), keeps Control identity/state/focus!
    pub fn swap_skin(&mut self, name: &str) -> Result<(), UiError> {
        let skin = self
            .skins
            .get(name)
            .ok_or_else(|| UiError::code("unknown_skin", format!("unknown skin '{name}'")))?
            .clone();
        validate_skin(&skin, Self::REQUIRED_SLOTS)?;
        // Dry-build & validate display list BEFORE touching capture or active_skin
        let dl = self.build_display_list_for(&skin, ColorProfile::SrgbCompatibility)?;
        dl.validate()?;

        if self.active_gesture.is_some() {
            self.cancel();
        }
        // Reconcile visual child subtree inside `self.instances` so old skin visual instances
        // genuinely unmount and new skin visual instances mount while semantic Control nodes
        // (`activate`, `adjust`) preserve identity, state, and focus (`P2.3`, `SKIN-02`)!
        let mut btn = InstanceSpec::new(InstanceId::simple("activate"), "Button");
        btn.initial_state
            .insert("count".into(), TypedValue::Int(self.count()));
        btn.children.push(InstanceSpec::new(
            InstanceId::scoped(format!("skin:{name}"), "activate_visual"),
            format!("SkinVisual:{name}"),
        ));
        let mut sld = InstanceSpec::new(InstanceId::simple("adjust"), "Slider");
        sld.initial_state
            .insert("value".into(), TypedValue::Float(self.value()));
        sld.children.push(InstanceSpec::new(
            InstanceId::scoped(format!("skin:{name}"), "adjust_visual"),
            format!("SkinVisual:{name}"),
        ));
        let mut root = InstanceSpec::new(InstanceId::simple("root"), "Root");
        root.children = vec![btn, sld];
        self.instances.reconcile(&root)?;

        self.active_skin = name.to_string();
        self.log.push(SkinEventLog::Skin(name.to_string()));
        Ok(())
    }

    pub fn current_skin(&self) -> &SkinDef {
        self.skins.get(&self.active_skin).unwrap()
    }

    /// Build backend-neutral validated `DisplayList` for the active skin (`SKIN-01`, `REND-01`).
    pub fn display_list(&self, profile: ColorProfile) -> Result<DisplayList, UiError> {
        self.build_display_list_for(self.current_skin(), profile)
    }

    fn build_display_list_for(
        &self,
        skin: &SkinDef,
        profile: ColorProfile,
    ) -> Result<DisplayList, UiError> {
        let mut s_map = IndexMap::new();
        s_map.insert("count".into(), ExprVal::Num(self.count() as f64));
        s_map.insert("value".into(), ExprVal::Num(self.value()));
        s_map.insert(
            "focus".into(),
            ExprVal::Str(
                self.instances
                    .focus
                    .as_ref()
                    .map(|id| id.author_id.clone())
                    .unwrap_or_default(),
            ),
        );
        let mut env = ExprEnv::new();
        env.insert("s", ExprVal::Map(s_map));

        let mut dl = DisplayList::new(self.viewport_w, self.viewport_h, profile);
        for raw_cmd in &skin.paint {
            let resolved = resolve_json_val(raw_cmd, &env)?;
            let cmd = json_to_display_cmd(&resolved)?;
            dl.push(cmd);
        }
        dl.validate()?;
        Ok(dl)
    }

    pub fn hit_slot(&self, x: f32, y: f32) -> Option<String> {
        let skin = self.current_skin();
        // Reverse order (topmost slot wins)
        for (slot_name, def) in skin.slots.iter().rev() {
            if def.hit.contains_point(x, y) {
                return Some(slot_name.clone());
            }
        }
        None
    }

    pub fn pointer_down(&mut self, x: f32, y: f32, pointer_id: u32) {
        if self.active_gesture.is_some() {
            return;
        }
        let Some(slot) = self.hit_slot(x, y) else {
            return;
        };
        let inst_id = InstanceId::simple(&slot);
        let _ = self.instances.set_focus(Some(inst_id.clone()));
        let _ = self.instances.set_capture(pointer_id, inst_id);
        self.active_gesture = Some(ActiveSlotGesture {
            slot: slot.clone(),
            pointer_id,
        });
        self.log.push(SkinEventLog::Press(slot.clone()));
        if slot == "adjust" {
            self.adjust_at(x, y);
        }
    }

    pub fn pointer_move(&mut self, x: f32, y: f32, pointer_id: u32) {
        let Some(ref active) = self.active_gesture else {
            return;
        };
        if active.pointer_id == pointer_id && active.slot == "adjust" {
            self.adjust_at(x, y);
        }
    }

    pub fn pointer_up(&mut self, x: f32, y: f32, pointer_id: u32) {
        let Some(active) = self.active_gesture.clone() else {
            return;
        };
        if active.pointer_id != pointer_id {
            return;
        }
        if active.slot == "activate" && self.hit_slot(x, y).as_deref() == Some("activate") {
            self.activate();
        }
        self.instances.release_capture(pointer_id);
        self.active_gesture = None;
        self.log.push(SkinEventLog::Release(active.slot));
    }

    pub fn cancel(&mut self) {
        let Some(active) = self.active_gesture.take() else {
            return;
        };
        self.instances.release_capture(active.pointer_id);
        self.log.push(SkinEventLog::Cancel(active.slot));
    }

    pub fn activate(&mut self) {
        let next = self.count() + 1;
        if let Some(st) = self.instances.state_mut(&InstanceId::simple("activate")) {
            st.insert("count".into(), TypedValue::Int(next));
        }
        self.log.push(SkinEventLog::Activate(next));
    }

    fn adjust_at(&mut self, x: f32, y: f32) {
        let mapping = self
            .current_skin()
            .slots
            .get("adjust")
            .and_then(|s| s.mapping.clone());
        if let Some(m) = mapping {
            let v = m.sample(x, y) as f64;
            if let Some(st) = self.instances.state_mut(&InstanceId::simple("adjust")) {
                st.insert("value".into(), TypedValue::Float(v));
            }
            self.log.push(SkinEventLog::Change(v));
        }
    }

    /// Semantic role-based keyboard handling — identical across all skins (`SKIN-01`, `SKIN-03`).
    pub fn key(&mut self, key: &str) {
        let Some(focus) = self.instances.focus.as_ref().map(|id| id.author_id.clone()) else {
            return;
        };
        if focus == "activate" && matches!(key, "Enter" | " ") {
            self.activate();
        } else if focus == "adjust" {
            let cur = self.value();
            let next = match key {
                "Home" => Some(0.0),
                "End" => Some(1.0),
                "ArrowRight" | "ArrowUp" => Some((cur + 0.05).clamp(0.0, 1.0)),
                "ArrowLeft" | "ArrowDown" => Some((cur - 0.05).clamp(0.0, 1.0)),
                _ => None,
            };
            if let Some(v) = next {
                if let Some(st) = self.instances.state_mut(&InstanceId::simple("adjust")) {
                    st.insert("value".into(), TypedValue::Float(v));
                }
                self.log.push(SkinEventLog::Change(v));
            }
        }
    }
}

fn resolve_json_val(v: &JsonValue, env: &ExprEnv) -> Result<JsonValue, UiError> {
    match v {
        JsonValue::String(s) => {
            if let Some(expr) = s.strip_prefix('=') {
                let ast = parse_expr(expr)?;
                let val = eval_expr(&ast, env)?;
                match val {
                    ExprVal::Num(n) => {
                        if !n.is_finite() {
                            return Err(UiError::code("nonfinite", "nonfinite skin expression"));
                        }
                        Ok(serde_json::json!(n))
                    }
                    ExprVal::Bool(b) => Ok(JsonValue::Bool(b)),
                    ExprVal::Str(st) => Ok(JsonValue::String(st)),
                    ExprVal::List(_) | ExprVal::Map(_) => serde_json::to_value(&val)
                        .map_err(|e| UiError::code("serialize_error", e.to_string())),
                }
            } else {
                Ok(v.clone())
            }
        }
        JsonValue::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                out.push(resolve_json_val(item, env)?);
            }
            Ok(JsonValue::Array(out))
        }
        JsonValue::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, val) in map {
                out.insert(k.clone(), resolve_json_val(val, env)?);
            }
            Ok(JsonValue::Object(out))
        }
        _ => Ok(v.clone()),
    }
}

fn json_to_display_cmd(v: &JsonValue) -> Result<DisplayCmd, UiError> {
    let obj = v
        .as_object()
        .ok_or_else(|| UiError::code("invalid_paint", "paint op must be object"))?;
    let op = obj
        .get("op")
        .and_then(|x| x.as_str())
        .ok_or_else(|| UiError::code("invalid_paint", "missing op"))?;
    let f = |k: &str, d: f32| -> f32 {
        obj.get(k)
            .and_then(|x| x.as_f64())
            .map(|n| n as f32)
            .unwrap_or(d)
    };
    let color = |k: &str| -> Result<Option<Color>, UiError> {
        match obj.get(k).and_then(|x| x.as_str()) {
            Some(s) => Color::parse(s)
                .map(Some)
                .map_err(|e| UiError::code("invalid_color", e)),
            None => Ok(None),
        }
    };
    let stroke = color("stroke")?.map(|c| StrokeStyle {
        color: c,
        width: f("strokeWidth", 1.0),
    });
    let shadow = match obj.get("shadow").and_then(|x| x.as_object()) {
        Some(sh) => {
            let blur = sh.get("blur").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
            let c_str = sh.get("color").and_then(|x| x.as_str()).unwrap_or("#000");
            let col = Color::parse(c_str).map_err(|e| UiError::code("invalid_color", e))?;
            Some(DropShadow {
                blur,
                color: col,
                offset_x: sh.get("offsetX").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
                offset_y: sh.get("offsetY").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
            })
        }
        None => None,
    };

    match op {
        "rect" => {
            let w = f("w", 0.0).max(0.0001);
            let h = f("h", 0.0).max(0.0001);
            let fill = color("fill")?.map(PaintFill::Solid);
            Ok(DisplayCmd::DrawGeometry {
                shape: Shape::rounded_rect(f("x", 0.0), f("y", 0.0), w, h, f("radius", 0.0)),
                fill,
                stroke,
                shadow,
                antialias: true,
            })
        }
        "circle" => {
            let fill = color("fill")?.map(PaintFill::Solid);
            Ok(DisplayCmd::DrawGeometry {
                shape: Shape::circle(f("x", 0.0), f("y", 0.0), f("r", 1.0)),
                fill,
                stroke,
                shadow,
                antialias: true,
            })
        }
        "polygon" => {
            let pts_val = obj
                .get("points")
                .and_then(|x| x.as_array())
                .ok_or_else(|| UiError::code("invalid_paint", "polygon missing points"))?;
            let mut pts = Vec::with_capacity(pts_val.len());
            for pt in pts_val {
                let arr = pt
                    .as_array()
                    .ok_or_else(|| UiError::code("invalid_paint", "polygon point must be [x,y]"))?;
                if arr.len() != 2 {
                    return Err(UiError::code("invalid_paint", "polygon point len != 2"));
                }
                let px = arr[0].as_f64().unwrap_or(f64::NAN) as f32;
                let py = arr[1].as_f64().unwrap_or(f64::NAN) as f32;
                pts.push([px, py]);
            }
            let fill = color("fill")?.map(PaintFill::Solid);
            Ok(DisplayCmd::DrawGeometry {
                shape: Shape::polygon(pts),
                fill,
                stroke,
                shadow,
                antialias: true,
            })
        }
        "arc" => {
            let st = stroke.unwrap_or(StrokeStyle {
                color: Color::WHITE,
                width: f("strokeWidth", 1.0),
            });
            Ok(DisplayCmd::DrawArc {
                cx: f("x", 0.0),
                cy: f("y", 0.0),
                r: f("r", 1.0),
                start_deg: f("start", 0.0),
                end_deg: f("end", 90.0),
                stroke: st,
            })
        }
        "gradient" => {
            let rect = Rect::new(f("x", 0.0), f("y", 0.0), f("w", 1.0), f("h", 1.0));
            let stops_arr = obj
                .get("stops")
                .and_then(|x| x.as_array())
                .ok_or_else(|| UiError::code("invalid_paint", "gradient missing stops"))?;
            let mut stops = Vec::with_capacity(stops_arr.len());
            for s in stops_arr {
                let pair = s.as_array().ok_or_else(|| {
                    UiError::code("invalid_paint", "stop must be [offset, color]")
                })?;
                let off = pair[0].as_f64().unwrap_or(f64::NAN) as f32;
                let col_str = pair[1].as_str().unwrap_or("#000");
                let col = Color::parse(col_str).map_err(|e| UiError::code("invalid_color", e))?;
                stops.push(GradientStop {
                    offset: off,
                    color: col,
                });
            }
            let gradient = LinearGradient {
                angle_deg: f("angle", 45.0),
                stops,
            };
            Ok(DisplayCmd::DrawGeometry {
                shape: Shape::rounded_rect(rect.x, rect.y, rect.w, rect.h, f("radius", 0.0)),
                fill: Some(PaintFill::LinearGradient { rect, gradient }),
                stroke,
                shadow,
                antialias: true,
            })
        }
        "text" => {
            let text = obj
                .get("text")
                .map(|x| match x {
                    JsonValue::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .unwrap_or_default();
            let align = match obj.get("align").and_then(|x| x.as_str()) {
                Some("center") | Some("middle") => TextAlign::Center,
                Some("right") | Some("end") => TextAlign::Right,
                _ => TextAlign::Left,
            };
            Ok(DisplayCmd::DrawGlyphRun {
                font_family: obj
                    .get("font")
                    .and_then(|x| x.as_str())
                    .unwrap_or("sans-serif")
                    .to_string(),
                text,
                x: f("x", 0.0),
                y: f("y", 0.0),
                size: f("size", 14.0),
                weight: f("weight", 400.0) as u16,
                color: color("fill")?.unwrap_or(Color::BLACK),
                align,
                max_width: None,
                glyphs: Vec::new(),
            })
        }
        other => Err(UiError::code(
            "unknown_paint_op",
            format!("unknown skin paint op '{other}'"),
        )),
    }
}

/// Evaluate a declarative `SkinDef`'s paint list against a node's layout `rect`, resolved `props`,
/// and instance `state`, emitting pure `DisplayCmd`s into `out` (`SKIN-01`, `M8.1`).
///
/// Expressions prefixed with `=` can reference:
/// - `r.x`, `r.y`, `r.w`, `r.h` (node layout rect)
/// - `p.<prop>` (resolved properties such as `p.value`, `p.text`, `p.radius`)
/// - `s.<key>` (node instance state plus `s.value`, `s.hovered`, `s.pressed`, `s.focused`)
#[allow(clippy::too_many_arguments)]
pub fn eval_skin_display_cmds(
    skin: &SkinDef,
    rect: Rect,
    props: &IndexMap<String, TypedValue>,
    state: &IndexMap<String, TypedValue>,
    hovered: bool,
    pressed: bool,
    focused: bool,
    out: &mut Vec<DisplayCmd>,
) -> Result<(), UiError> {
    let mut r_map = IndexMap::new();
    r_map.insert("x".into(), ExprVal::Num(rect.x as f64));
    r_map.insert("y".into(), ExprVal::Num(rect.y as f64));
    r_map.insert("w".into(), ExprVal::Num(rect.w as f64));
    r_map.insert("h".into(), ExprVal::Num(rect.h as f64));

    let typed_to_expr = |v: &TypedValue| -> ExprVal {
        match v {
            TypedValue::Bool(b) => ExprVal::Bool(*b),
            TypedValue::Int(i) => ExprVal::Num(*i as f64),
            TypedValue::Float(f) => ExprVal::Num(*f),
            TypedValue::String(s) | TypedValue::Enum(s) => ExprVal::Str(s.clone()),
            TypedValue::Length(l) => ExprVal::Num(l.numeric_value().unwrap_or(0.0) as f64),
            TypedValue::Color(c) => ExprVal::Str(c.to_hex()),
            _ => ExprVal::Str(String::new()),
        }
    };

    let mut p_map = IndexMap::new();
    for (k, v) in props {
        p_map.insert(k.clone(), typed_to_expr(v));
    }

    let mut s_map = IndexMap::new();
    s_map.insert("hovered".into(), ExprVal::Bool(hovered));
    s_map.insert("pressed".into(), ExprVal::Bool(pressed));
    s_map.insert("focused".into(), ExprVal::Bool(focused));
    if let Some(v) = props.get("value") {
        s_map.insert("value".into(), typed_to_expr(v));
    }
    for (k, v) in state {
        s_map.insert(k.clone(), typed_to_expr(v));
    }

    let mut env = ExprEnv::new();
    env.insert("r", ExprVal::Map(r_map));
    env.insert("p", ExprVal::Map(p_map));
    env.insert("s", ExprVal::Map(s_map));

    for raw_cmd in &skin.paint {
        let resolved = resolve_json_val(raw_cmd, &env)?;
        out.push(json_to_display_cmd(&resolved)?);
    }
    Ok(())
}
