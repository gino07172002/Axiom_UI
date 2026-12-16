//! Deterministic Canonical AUL Formatter (`GRAM-02`).
//!
//! Guarantees `AUL -> IR -> Deterministic AUL -> IR` round-trip semantic equivalence
//! without reordering children, classes, state rules, or paint commands.

use axiom_ui_core::{
    types::{format_compact_f32, format_compact_f64},
    AuthorDocument, BehaviorCmd, CompiledTemplate, Easing, IrNode, PropValue, RepeatSpec,
    StateRule, TransitionRule, TypedValue,
};

/// Format an `AuthorDocument` to deterministic canonical AUL.
pub fn format_document(doc: &AuthorDocument) -> String {
    let mut out = String::new();
    out.push_str(&format!("use {}\n", doc.theme));

    for style in doc.styles.values() {
        out.push_str(&format!("style {}:\n", style.name));
        if !style.props.is_empty() {
            let kvs: Vec<String> = style
                .props
                .iter()
                .map(|(k, v)| format!("{k}={}", format_prop_value(v)))
                .collect();
            out.push_str(&format!("  {}\n", kvs.join(" ")));
        }
        for sr in &style.states {
            out.push_str(&format!("  {}\n", format_state_rule(sr)));
        }
        for tr in &style.transitions {
            out.push_str(&format!("  {}\n", format_transition_rule(tr)));
        }
    }

    for comp in doc.components.values() {
        let params: Vec<String> = comp
            .params
            .iter()
            .map(|p| {
                let mut s = format!("{}:{}", p.name, p.param_type.to_aul());
                if let Some(def) = &p.default {
                    s.push('=');
                    s.push_str(&format_prop_value(def));
                }
                s
            })
            .collect();
        out.push_str(&format!(
            "component {}({}):\n",
            comp.name,
            params.join(", ")
        ));
        format_node(&comp.root, 1, &mut out);
    }

    for beh in doc.behaviors.values() {
        out.push_str("behavior ");
        out.push_str(&beh.name);
        for a in &beh.args {
            out.push(' ');
            out.push_str(a);
        }
        out.push_str(":\n");
        if !beh.private_state.is_empty() {
            let kvs: Vec<String> = beh
                .private_state
                .iter()
                .map(|(k, v)| format!("{k}={}", format_typed_value(v)))
                .collect();
            out.push_str(&format!("  state {}\n", kvs.join(" ")));
        }
        for (evt, cmds) in &beh.handlers {
            out.push_str(&format!("  on {evt}:\n"));
            for cmd in cmds {
                out.push_str(&format!("    {}\n", format_behavior_cmd(cmd)));
            }
        }
    }

    for skin in doc.skins.values() {
        let json_skin = serde_json::to_string(skin).unwrap_or_else(|_| "{}".into());
        out.push_str(&format!("skin {} {json_skin}\n", skin.name));
    }

    format_node(&doc.root, 0, &mut out);
    out
}

/// Format a compiled (expanded) template back into canonical flat AUL for round-trip checks (`GRAM-02`).
pub fn format_compiled(tpl: &CompiledTemplate) -> String {
    let mut doc = AuthorDocument::new(&tpl.document_id, &tpl.theme, tpl.root.clone());
    doc.styles = tpl.styles.clone();
    doc.behaviors = tpl.behaviors.clone();
    doc.skins = tpl.skins.clone();
    format_document(&doc)
}

fn format_node(node: &IrNode, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    let has_block = !node.children.is_empty()
        || !node.states.is_empty()
        || !node.transitions.is_empty()
        || !node.behaviors.is_empty()
        || !node.handlers.is_empty();

    if let Some(rep) = &node.repeat {
        match rep {
            RepeatSpec::ForEach {
                var,
                source,
                key_expr,
            } => {
                out.push_str(&format!("{indent}for {var} in @{source}"));
                if let Some(k) = key_expr {
                    out.push_str(&format!(" key={k}"));
                }
                out.push_str(":\n");
            }
            RepeatSpec::Count { var, count_expr } => {
                out.push_str(&format!("{indent}repeat {var} {count_expr}:\n"));
            }
        }
        for c in &node.children {
            format_node(c, depth + 1, out);
        }
        return;
    }

    if let Some(cond) = &node.condition {
        out.push_str(&format!("{indent}if {cond}:\n"));
        for c in &node.children {
            format_node(c, depth + 1, out);
        }
        return;
    }

    let mut parts = Vec::new();
    parts.push(node.kind.clone());
    if let Some(id) = &node.id {
        parts.push(format!("#{id}"));
    }
    if let Some(pos) = &node.positional {
        parts.push(format_prop_value(pos));
    }
    for cls in &node.classes {
        parts.push(format!(".{cls}"));
    }
    for flag in &node.flags {
        parts.push(flag.clone());
    }
    for (k, v) in &node.props {
        parts.push(format!("{k}={}", format_prop_value(v)));
    }
    if let Some(skin) = &node.skin {
        if !node.props.contains_key("skin") {
            let quoted = serde_json::to_string(skin).unwrap_or_else(|_| format!("\"{skin}\""));
            parts.push(format!("skin={quoted}"));
        }
    }
    if let Some(bind) = &node.bind {
        parts.push(format!("<-> {bind}"));
    }
    if let Some(act) = &node.action {
        parts.push(format!("-> {}", act.to_aul()));
    }

    out.push_str(&indent);
    out.push_str(&parts.join(" "));
    if has_block {
        out.push_str(":\n");
    } else {
        out.push('\n');
    }

    let child_indent = "  ".repeat(depth + 1);
    for sr in &node.states {
        out.push_str(&format!("{child_indent}{}\n", format_state_rule(sr)));
    }
    for tr in &node.transitions {
        out.push_str(&format!("{child_indent}{}\n", format_transition_rule(tr)));
    }
    for bu in &node.behaviors {
        let args: Vec<String> = bu.fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
        if args.is_empty() {
            out.push_str(&format!("{child_indent}use {}\n", bu.name));
        } else {
            out.push_str(&format!(
                "{child_indent}use {} {}\n",
                bu.name,
                args.join(" ")
            ));
        }
    }
    for (evt, cmds) in &node.handlers {
        out.push_str(&format!("{child_indent}on {evt}:\n"));
        for cmd in cmds {
            out.push_str(&format!("{child_indent}  {}\n", format_behavior_cmd(cmd)));
        }
    }
    for c in &node.children {
        format_node(c, depth + 1, out);
    }
}

fn format_state_rule(sr: &StateRule) -> String {
    let kvs: Vec<String> = sr
        .props
        .iter()
        .map(|(k, v)| format!("{k}={}", format_prop_value(v)))
        .collect();
    format!("{} {}", sr.state.as_str(), kvs.join(" "))
}

fn format_transition_rule(tr: &TransitionRule) -> String {
    let easing = match tr.easing {
        Easing::Linear => "linear",
        Easing::EaseOutCubic => "ease-out",
        Easing::EaseInOutCubic => "ease-in-out",
        Easing::Spring => "spring",
    };
    format!(
        "transition {} {}ms {easing}",
        tr.property,
        format_compact_f64(tr.duration_ms)
    )
}

fn format_behavior_cmd(cmd: &BehaviorCmd) -> String {
    match cmd {
        BehaviorCmd::Set { target, expr } => format!("set {target} = {expr}"),
        BehaviorCmd::Emit { action } => format!("emit {}", action.to_aul()),
        BehaviorCmd::RequestCapture => "request_capture".to_string(),
        BehaviorCmd::ReleaseCapture => "release_capture".to_string(),
    }
}

pub fn format_prop_value(v: &PropValue) -> String {
    match v {
        PropValue::Literal(tv) => format_typed_value(tv),
        PropValue::Binding(path) => format!("@{path}"),
        PropValue::WritableBinding(path) => format!("@!{path}"),
        PropValue::ThemeToken(t) => format!("${t}"),
        PropValue::Expr(e) => format!("={e}"),
    }
}

pub fn format_typed_value(v: &TypedValue) -> String {
    match v {
        TypedValue::Null => "null".into(),
        TypedValue::Bool(b) => b.to_string(),
        TypedValue::Int(i) => i.to_string(),
        TypedValue::Float(f) => format_compact_f64(*f),
        TypedValue::DurationMs(ms) => format!("{}ms", format_compact_f64(*ms)),
        TypedValue::String(s) | TypedValue::PathRef(s) | TypedValue::AssetRef(s) => {
            serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
        }
        TypedValue::Enum(e) => e.clone(),
        TypedValue::Color(c) => c.to_hex(),
        TypedValue::Length(l) => l.to_aul(),
        TypedValue::GridTracks(tracks) => {
            let items: Vec<String> = tracks.iter().map(|t| t.to_aul()).collect();
            format!("[{}]", items.join(","))
        }
        TypedValue::Gradient(g) => {
            let stops: Vec<String> = g
                .stops
                .iter()
                .map(|s| {
                    format!(
                        "{}@{}%",
                        s.color.to_hex(),
                        format_compact_f32(s.offset * 100.0)
                    )
                })
                .collect();
            format!(
                "linear({}deg,{})",
                format_compact_f32(g.angle_deg),
                stops.join(",")
            )
        }
        TypedValue::Action(a) => a.to_aul(),
        other => serde_json::to_string(other).unwrap_or_else(|_| "null".into()),
    }
}
