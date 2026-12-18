//! Two-space indentation AUL lexer & parser with exact `SourceSpan` diagnostics (`GRAM-01`).

use axiom_ui_core::{
    catalog::{parse_duration_ms, parse_typed_literal},
    ActionRef, AuthorDocument, BehaviorCmd, BehaviorDef, BehaviorUse, Catalog, ComponentDef,
    ComponentParam, Easing, InteractionState, IrNode, ParamType, PropValue, RepeatSpec, SourceSpan,
    StateRule, StyleDef, TransitionRule, TypedValue, UiError, ValueType,
};
use indexmap::IndexMap;

#[derive(Debug, Clone)]
struct RawLine {
    indent: usize,
    text: String,
    span: SourceSpan,
}

#[derive(Debug, Clone)]
struct IndentedNode {
    text: String,
    span: SourceSpan,
    children: Vec<IndentedNode>,
}

/// Tokenize one AUL header/statement line respecting quoted strings and `()` / `[]` nesting.
pub fn tokenize_line(s: &str, span: SourceSpan) -> Result<Vec<String>, UiError> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut escaped = false;
    let mut paren_depth: i32 = 0;
    let mut bracket_depth: i32 = 0;

    for ch in s.chars() {
        if in_quote {
            cur.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quote = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_quote = true;
                cur.push(ch);
            }
            '(' => {
                paren_depth += 1;
                cur.push(ch);
            }
            ')' => {
                paren_depth -= 1;
                if paren_depth < 0 {
                    return Err(UiError::with_span("syntax_error", "unmatched ')'", span));
                }
                cur.push(ch);
            }
            '[' => {
                bracket_depth += 1;
                cur.push(ch);
            }
            ']' => {
                bracket_depth -= 1;
                if bracket_depth < 0 {
                    return Err(UiError::with_span("syntax_error", "unmatched ']'", span));
                }
                cur.push(ch);
            }
            c if c.is_ascii_whitespace() && paren_depth == 0 && bracket_depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if in_quote {
        return Err(UiError::with_span(
            "syntax_error",
            "unclosed string literal",
            span,
        ));
    }
    if paren_depth != 0 || bracket_depth != 0 {
        return Err(UiError::with_span(
            "syntax_error",
            "unclosed '(' or '[' group",
            span,
        ));
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    Ok(out)
}

fn preprocess_lines(src: &str) -> Result<Vec<RawLine>, UiError> {
    let mut raw_lines = Vec::new();
    let mut byte_offset = 0usize;

    for (idx, line_raw) in src.split('\n').enumerate() {
        let line_no = (idx + 1) as u32;
        let line = line_raw.strip_suffix('\r').unwrap_or(line_raw);
        let line_len = line_raw.len() + 1;

        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            byte_offset += line_len;
            continue;
        }
        // Reject tabs in indentation explicitly (`SPECIFICATION.md` §5.1)
        let leading_ws: String = line.chars().take_while(|c| c.is_whitespace()).collect();
        if leading_ws.contains('\t') {
            return Err(UiError::with_span(
                "indentation_error",
                "tabs are forbidden in AUL; use two spaces per indentation level",
                SourceSpan::new(
                    line_no,
                    1,
                    leading_ws.len() as u32 + 1,
                    byte_offset,
                    byte_offset + leading_ws.len(),
                ),
            ));
        }
        let indent = leading_ws.len();
        if !indent.is_multiple_of(2) {
            return Err(UiError::with_span(
                "indentation_error",
                format!("indentation must be a multiple of 2 spaces (found {indent})"),
                SourceSpan::new(
                    line_no,
                    1,
                    indent as u32 + 1,
                    byte_offset,
                    byte_offset + indent,
                ),
            ));
        }
        // Reject `#` as comment at line start
        if trimmed.starts_with('#') {
            return Err(UiError::with_span(
                "syntax_error",
                "line cannot start with '#'; use '//' for comments and '#id' as a node modifier",
                SourceSpan::new(
                    line_no,
                    indent as u32 + 1,
                    line.len() as u32 + 1,
                    byte_offset + indent,
                    byte_offset + line.len(),
                ),
            ));
        }

        // Strip trailing `// ...` comment outside quotes
        let content = strip_inline_comment(trimmed);
        let span = SourceSpan::new(
            line_no,
            indent as u32 + 1,
            (indent + content.len()) as u32 + 1,
            byte_offset + indent,
            byte_offset + indent + content.len(),
        );
        raw_lines.push(RawLine {
            indent,
            text: content.to_string(),
            span,
        });
        byte_offset += line_len;
    }

    // Expand `with Prefix:` blocks into flat leaf lines (same semantics as v0.2)
    expand_with_blocks(raw_lines)
}

fn strip_inline_comment(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut in_quote = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_quote = false;
            }
        } else if b == b'"' {
            in_quote = true;
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return s[..i].trim_end();
        }
        i += 1;
    }
    s.trim_end()
}

fn expand_with_blocks(lines: Vec<RawLine>) -> Result<Vec<RawLine>, UiError> {
    let mut out = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let l = &lines[i];
        if let Some(rest) = l.text.strip_prefix("with ") {
            let Some(prefix) = rest.strip_suffix(':') else {
                return Err(UiError::with_span(
                    "syntax_error",
                    "'with' block must end with ':'",
                    l.span,
                ));
            };
            let base_indent = l.indent;
            let expected_child = base_indent + 2;
            let mut count = 0usize;
            i += 1;
            while i < lines.len() && lines[i].indent > base_indent {
                let child = &lines[i];
                if child.indent != expected_child {
                    return Err(UiError::with_span(
                        "indentation_error",
                        "'with' expects direct leaf children at +2 spaces",
                        child.span,
                    ));
                }
                if child.text.ends_with(':') {
                    return Err(UiError::with_span(
                        "syntax_error",
                        "'with' expects leaf rows without nested ':' blocks",
                        child.span,
                    ));
                }
                out.push(RawLine {
                    indent: base_indent,
                    text: format!("{} {}", prefix.trim(), child.text),
                    span: child.span,
                });
                count += 1;
                i += 1;
            }
            if count == 0 {
                return Err(UiError::with_span(
                    "syntax_error",
                    "empty 'with' block",
                    l.span,
                ));
            }
            continue;
        }
        out.push(l.clone());
        i += 1;
    }
    Ok(out)
}

fn build_indented_tree(lines: &[RawLine]) -> Result<Vec<IndentedNode>, UiError> {
    // Recursive stack-based builder validating strict +2 nesting on `:` blocks.
    let mut idx = 0;
    build_level(lines, &mut idx, 0)
}

fn build_level(
    lines: &[RawLine],
    idx: &mut usize,
    expected_indent: usize,
) -> Result<Vec<IndentedNode>, UiError> {
    let mut nodes = Vec::new();
    while *idx < lines.len() {
        let line = &lines[*idx];
        if line.indent < expected_indent {
            break;
        }
        if line.indent > expected_indent {
            return Err(UiError::with_span(
                "indentation_error",
                format!(
                    "unexpected indentation: expected {} spaces, found {}",
                    expected_indent, line.indent
                ),
                line.span,
            ));
        }
        let is_block = line.text.ends_with(':');
        let text = if is_block {
            line.text[..line.text.len() - 1].trim_end().to_string()
        } else {
            line.text.clone()
        };
        let span = line.span;
        *idx += 1;
        let children = if is_block {
            build_level(lines, idx, expected_indent + 2)?
        } else {
            if *idx < lines.len() && lines[*idx].indent > expected_indent {
                return Err(UiError::with_span(
                    "indentation_error",
                    "indented children require trailing ':' on parent line",
                    lines[*idx].span,
                ));
            }
            Vec::new()
        };
        nodes.push(IndentedNode {
            text,
            span,
            children,
        });
    }
    Ok(nodes)
}

/// Parse an AUL source file into an unexpanded `AuthorDocument` (`GRAM-01`).
pub fn parse_aul(
    document_id: impl Into<String>,
    src: &str,
    catalog: &Catalog,
) -> Result<AuthorDocument, UiError> {
    let lines = preprocess_lines(src)?;
    let top = build_indented_tree(&lines)?;

    let mut theme: Option<String> = None;
    let mut styles: IndexMap<String, StyleDef> = IndexMap::new();
    let mut components: IndexMap<String, ComponentDef> = IndexMap::new();
    let mut behaviors: IndexMap<String, BehaviorDef> = IndexMap::new();
    let mut skins: IndexMap<String, axiom_ui_core::SkinDef> = IndexMap::new();
    let mut roots: Vec<IrNode> = Vec::new();

    for item in top {
        if let Some(rest) = item.text.strip_prefix("use ") {
            if !item.children.is_empty() {
                return Err(UiError::with_span(
                    "syntax_error",
                    "'use' theme directive cannot have children",
                    item.span,
                ));
            }
            if theme.is_some() {
                return Err(UiError::with_span(
                    "duplicate_theme",
                    "duplicate 'use <Theme>' declaration",
                    item.span,
                ));
            }
            let t = rest.trim();
            if t.is_empty() {
                return Err(UiError::with_span(
                    "syntax_error",
                    "missing theme name after 'use'",
                    item.span,
                ));
            }
            theme = Some(t.to_string());
            continue;
        }
        if item.text.starts_with("style ") {
            let style = parse_style_def(&item, catalog)?;
            if styles.contains_key(&style.name) {
                return Err(UiError::with_span(
                    "duplicate_definition",
                    format!("duplicate style '{}'", style.name),
                    item.span,
                ));
            }
            styles.insert(style.name.clone(), style);
            continue;
        }
        if item.text.starts_with("component ") {
            let comp = parse_component_def(&item, catalog)?;
            if components.contains_key(&comp.name) {
                return Err(UiError::with_span(
                    "duplicate_definition",
                    format!("duplicate component '{}'", comp.name),
                    item.span,
                ));
            }
            components.insert(comp.name.clone(), comp);
            continue;
        }
        if item.text.starts_with("behavior ") {
            let beh = parse_behavior_def(&item)?;
            if behaviors.contains_key(&beh.name) {
                return Err(UiError::with_span(
                    "duplicate_definition",
                    format!("duplicate behavior '{}'", beh.name),
                    item.span,
                ));
            }
            behaviors.insert(beh.name.clone(), beh);
            continue;
        }
        if let Some(rest) = item.text.strip_prefix("skin ") {
            if !item.children.is_empty() {
                return Err(UiError::with_span(
                    "syntax_error",
                    "'skin <name> <json>' must be a single line",
                    item.span,
                ));
            }
            let Some((name, json_str)) = rest.trim().split_once(' ') else {
                return Err(UiError::with_span(
                    "syntax_error",
                    "expected 'skin <name> <json>'",
                    item.span,
                ));
            };
            let skin: axiom_ui_core::SkinDef =
                serde_json::from_str(json_str.trim()).map_err(|e| {
                    UiError::with_span("invalid_skin", format!("invalid skin JSON: {e}"), item.span)
                })?;
            if skin.name != name {
                return Err(UiError::with_span(
                    "invalid_skin",
                    format!(
                        "skin name mismatch: header '{name}' vs payload '{}'",
                        skin.name
                    ),
                    item.span,
                ));
            }
            if skins.contains_key(&skin.name) {
                return Err(UiError::with_span(
                    "duplicate_definition",
                    format!("duplicate skin '{}'", skin.name),
                    item.span,
                ));
            }
            skins.insert(skin.name.clone(), skin);
            continue;
        }
        roots.push(parse_ir_node(&item, catalog)?);
    }

    let Some(theme_name) = theme else {
        return Err(UiError::code(
            "missing_theme",
            "missing 'use <Theme>' declaration at top of AUL document",
        ));
    };
    if roots.len() != 1 {
        return Err(UiError::code(
            "root_count",
            format!("expected exactly 1 root UI node, found {}", roots.len()),
        ));
    }

    let mut doc = AuthorDocument::new(document_id, theme_name, roots.remove(0));
    doc.styles = styles;
    doc.components = components;
    doc.behaviors = behaviors;
    doc.skins = skins;
    Ok(doc)
}

fn valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn parse_style_def(item: &IndentedNode, catalog: &Catalog) -> Result<StyleDef, UiError> {
    let rest = item.text["style ".len()..].trim();
    if rest.contains('(') {
        return Err(UiError::with_span(
            "syntax_error",
            "style definition takes no parameters",
            item.span,
        ));
    }
    if !valid_ident(rest) {
        return Err(UiError::with_span(
            "syntax_error",
            format!("invalid style name '{rest}'"),
            item.span,
        ));
    }
    if item.children.is_empty() {
        return Err(UiError::with_span(
            "empty_definition",
            format!("empty style definition '{rest}'"),
            item.span,
        ));
    }
    let mut props = IndexMap::new();
    let mut states = Vec::new();
    let mut transitions = Vec::new();
    for child in &item.children {
        if !child.children.is_empty() {
            return Err(UiError::with_span(
                "syntax_error",
                "style body lines must be inline statements",
                child.span,
            ));
        }
        let tokens = tokenize_line(&child.text, child.span)?;
        if tokens.is_empty() {
            continue;
        }
        if let Some(st) = InteractionState::parse(&tokens[0]) {
            let mut st_props = IndexMap::new();
            for tok in &tokens[1..] {
                let (k, v) = parse_kv_prop(tok, child.span, catalog, true)?;
                if st_props.insert(k.clone(), v).is_some() {
                    return Err(UiError::with_span(
                        "duplicate_property",
                        format!("duplicate property '{k}' in state '{}'", st.as_str()),
                        child.span,
                    ));
                }
            }
            states.push(StateRule {
                state: st,
                props: st_props,
                span: Some(child.span),
            });
        } else if tokens[0] == "transition" {
            transitions.push(parse_transition_tokens(&tokens[1..], child.span, catalog)?);
        } else {
            for tok in &tokens {
                let (k, v) = parse_kv_prop(tok, child.span, catalog, true)?;
                if props.insert(k.clone(), v).is_some() {
                    return Err(UiError::with_span(
                        "duplicate_property",
                        format!("duplicate property '{k}' in style '{rest}'"),
                        child.span,
                    ));
                }
            }
        }
    }
    Ok(StyleDef {
        name: rest.to_string(),
        props,
        states,
        transitions,
        span: Some(item.span),
    })
}

fn parse_component_def(item: &IndentedNode, catalog: &Catalog) -> Result<ComponentDef, UiError> {
    let rest = item.text["component ".len()..].trim();
    let (name, param_str) = if let Some(open) = rest.find('(') {
        if !rest.ends_with(')') {
            return Err(UiError::with_span(
                "syntax_error",
                "unclosed component parameter list",
                item.span,
            ));
        }
        (rest[..open].trim(), Some(&rest[open + 1..rest.len() - 1]))
    } else {
        (rest, None)
    };
    if !valid_ident(name) {
        return Err(UiError::with_span(
            "syntax_error",
            format!("invalid component name '{name}'"),
            item.span,
        ));
    }
    if item.children.len() != 1 {
        return Err(UiError::with_span(
            "syntax_error",
            format!(
                "component '{name}' must have exactly 1 root node (found {})",
                item.children.len()
            ),
            item.span,
        ));
    }
    let mut params = Vec::new();
    let mut seen_names = std::collections::HashSet::new();
    if let Some(ps) = param_str {
        for raw_p in ps.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let Some((pname, ptype_raw)) = raw_p.split_once(':') else {
                return Err(UiError::with_span(
                    "syntax_error",
                    format!("component parameter '{raw_p}' must have 'name:type'"),
                    item.span,
                ));
            };
            let pname = pname.trim();
            if !valid_ident(pname) {
                return Err(UiError::with_span(
                    "syntax_error",
                    format!("invalid parameter name '{pname}'"),
                    item.span,
                ));
            }
            if !seen_names.insert(pname.to_string()) {
                return Err(UiError::with_span(
                    "duplicate_parameter",
                    format!("duplicate parameter '{pname}' in component '{name}'"),
                    item.span,
                ));
            }
            let (ptype_str, default_val) = if let Some((t, def)) = ptype_raw.split_once('=') {
                (
                    t.trim(),
                    Some(parse_generic_prop_value(def.trim(), item.span)?),
                )
            } else {
                (ptype_raw.trim(), None)
            };
            let Some(param_type) = ParamType::parse(ptype_str) else {
                return Err(UiError::with_span(
                    "unknown_type",
                    format!("unknown parameter type '{ptype_str}'"),
                    item.span,
                ));
            };
            params.push(ComponentParam {
                name: pname.to_string(),
                param_type,
                default: default_val,
            });
        }
    }
    let root = parse_ir_node(&item.children[0], catalog)?;
    Ok(ComponentDef {
        name: name.to_string(),
        params,
        root,
        span: Some(item.span),
    })
}

fn parse_behavior_def(item: &IndentedNode) -> Result<BehaviorDef, UiError> {
    let tokens = tokenize_line(&item.text, item.span)?;
    if tokens.len() < 2 {
        return Err(UiError::with_span(
            "syntax_error",
            "expected 'behavior <Name> [args...]:'",
            item.span,
        ));
    }
    let name = tokens[1].clone();
    if !valid_ident(&name) {
        return Err(UiError::with_span(
            "syntax_error",
            format!("invalid behavior name '{name}'"),
            item.span,
        ));
    }
    let args: Vec<String> = tokens[2..].to_vec();
    let mut private_state = IndexMap::new();
    let mut handlers: IndexMap<String, Vec<BehaviorCmd>> = IndexMap::new();

    for child in &item.children {
        if let Some(rest) = child.text.strip_prefix("state ") {
            if !child.children.is_empty() {
                return Err(UiError::with_span(
                    "syntax_error",
                    "state declaration must be a leaf line",
                    child.span,
                ));
            }
            for tok in tokenize_line(rest, child.span)? {
                let Some((k, v)) = tok.split_once('=') else {
                    return Err(UiError::with_span(
                        "syntax_error",
                        format!("expected state key=value, got '{tok}'"),
                        child.span,
                    ));
                };
                let tv = parse_typed_literal(&ValueType::Any, v)
                    .map_err(|e| UiError::with_span("invalid_value", e, child.span))?;
                tv.validate_finite()
                    .map_err(|e| UiError::with_span("invalid_value", e, child.span))?;
                private_state.insert(k.to_string(), tv);
            }
        } else if child.text.starts_with("on ") {
            parse_on_block(child, &mut handlers)?;
        } else {
            return Err(UiError::with_span(
                "syntax_error",
                format!("unexpected statement '{}' in behavior '{name}'", child.text),
                child.span,
            ));
        }
    }

    Ok(BehaviorDef {
        name,
        args,
        private_state,
        handlers,
        span: Some(item.span),
    })
}

fn parse_on_block(
    node: &IndentedNode,
    handlers: &mut IndexMap<String, Vec<BehaviorCmd>>,
) -> Result<(), UiError> {
    let tokens = tokenize_line(&node.text, node.span)?;
    if tokens.len() < 2 || tokens[0] != "on" {
        return Err(UiError::with_span(
            "syntax_error",
            "expected 'on <event> [event2...]:'",
            node.span,
        ));
    }
    if node.children.is_empty() {
        return Err(UiError::with_span(
            "syntax_error",
            "empty 'on' event handler",
            node.span,
        ));
    }
    let mut cmds = Vec::new();
    for line in &node.children {
        if !line.children.is_empty() {
            return Err(UiError::with_span(
                "syntax_error",
                "handler command must be a leaf line",
                line.span,
            ));
        }
        if let Some(rest) = line.text.strip_prefix("set ") {
            let Some((lhs, rhs)) = rest.split_once('=') else {
                return Err(UiError::with_span(
                    "syntax_error",
                    "expected 'set target = expr'",
                    line.span,
                ));
            };
            cmds.push(BehaviorCmd::Set {
                target: lhs.trim().to_string(),
                expr: rhs.trim().to_string(),
            });
        } else if let Some(rest) = line.text.strip_prefix("emit ") {
            let action = ActionRef::parse(rest.trim())
                .map_err(|e| UiError::with_span("syntax_error", e, line.span))?;
            cmds.push(BehaviorCmd::Emit { action });
        } else if line.text == "request_capture" {
            cmds.push(BehaviorCmd::RequestCapture);
        } else if line.text == "release_capture" {
            cmds.push(BehaviorCmd::ReleaseCapture);
        } else {
            return Err(UiError::with_span(
                "syntax_error",
                format!("unknown behavior command '{}'", line.text),
                line.span,
            ));
        }
    }
    for evt in &tokens[1..] {
        if handlers.contains_key(evt) {
            return Err(UiError::with_span(
                "duplicate_handler",
                format!("duplicate handler for event '{evt}'"),
                node.span,
            ));
        }
        handlers.insert(evt.clone(), cmds.clone());
    }
    Ok(())
}

fn parse_ir_node(item: &IndentedNode, catalog: &Catalog) -> Result<IrNode, UiError> {
    let tokens = tokenize_line(&item.text, item.span)?;
    if tokens.is_empty() {
        return Err(UiError::with_span(
            "syntax_error",
            "empty node line",
            item.span,
        ));
    }
    let kind = tokens[0].clone();

    // Control-flow statements: `for`, `repeat`, `if`
    if kind == "for" {
        return parse_for_node(&tokens, item, catalog);
    }
    if kind == "repeat" {
        return parse_repeat_node(&tokens, item, catalog);
    }
    if kind == "if" {
        return parse_if_node(&tokens, item, catalog);
    }

    let mut node = IrNode::new(kind);
    node.span = Some(item.span);

    let mut k = 1;
    while k < tokens.len() {
        let tok = &tokens[k];
        if tok == "->" {
            k += 1;
            let Some(act_raw) = tokens.get(k) else {
                return Err(UiError::with_span(
                    "syntax_error",
                    "missing action after '->'",
                    item.span,
                ));
            };
            if node.action.is_some() {
                return Err(UiError::with_span(
                    "duplicate_action",
                    "duplicate '->' action on node",
                    item.span,
                ));
            }
            node.action = Some(
                ActionRef::parse(act_raw)
                    .map_err(|e| UiError::with_span("syntax_error", e, item.span))?,
            );
        } else if tok == "<->" {
            k += 1;
            let Some(bind_raw) = tokens.get(k) else {
                return Err(UiError::with_span(
                    "syntax_error",
                    "missing writable path after '<->'",
                    item.span,
                ));
            };
            if node.bind.is_some() {
                return Err(UiError::with_span(
                    "duplicate_binding",
                    "duplicate '<->' binding on node",
                    item.span,
                ));
            }
            let cleaned = bind_raw.strip_prefix('@').unwrap_or(bind_raw);
            if !valid_binding_path(cleaned) {
                return Err(UiError::with_span(
                    "invalid_binding",
                    format!("invalid writable binding path '{bind_raw}'"),
                    item.span,
                ));
            }
            node.bind = Some(cleaned.to_string());
        } else if let Some(id) = tok.strip_prefix('#') {
            if id.is_empty() || !valid_id(id) {
                return Err(UiError::with_span(
                    "invalid_id",
                    format!("invalid author ID '#{id}'"),
                    item.span,
                ));
            }
            if node.id.is_some() {
                return Err(UiError::with_span(
                    "duplicate_id",
                    "node cannot declare more than one '#id'",
                    item.span,
                ));
            }
            node.id = Some(id.to_string());
        } else if let Some(cls) = tok.strip_prefix('.') {
            if !valid_ident(cls) {
                return Err(UiError::with_span(
                    "invalid_class",
                    format!("invalid style class '.{cls}'"),
                    item.span,
                ));
            }
            node.classes.push(cls.to_string());
        } else if let Some(scope_val) = tok.strip_prefix("scope=") {
            if scope_val != "/" && !valid_binding_path(scope_val) {
                return Err(UiError::with_span(
                    "invalid_scope",
                    format!("invalid data scope '{scope_val}'"),
                    item.span,
                ));
            }
            if node.scope.is_some() {
                return Err(UiError::with_span(
                    "duplicate_property",
                    format!("duplicate 'scope' on '{}'", node.kind),
                    item.span,
                ));
            }
            node.scope = Some(scope_val.to_string());
        } else if let Some(off_val) = tok.strip_prefix("offset=") {
            let Some((xs, ys)) = off_val.split_once(',') else {
                return Err(UiError::with_span(
                    "invalid_value",
                    format!("offset shorthand expects 'offset=x,y', got '{tok}'"),
                    item.span,
                ));
            };
            let ox: f64 = xs.trim().parse().map_err(|_| {
                UiError::with_span(
                    "invalid_value",
                    format!("invalid offset x '{xs}'"),
                    item.span,
                )
            })?;
            let oy: f64 = ys.trim().parse().map_err(|_| {
                UiError::with_span(
                    "invalid_value",
                    format!("invalid offset y '{ys}'"),
                    item.span,
                )
            })?;
            if !ox.is_finite() || !oy.is_finite() {
                return Err(UiError::with_span(
                    "invalid_value",
                    "offset values must be finite",
                    item.span,
                ));
            }
            if node
                .props
                .insert(
                    "x".into(),
                    PropValue::Literal(TypedValue::Length(axiom_ui_core::Length::Px(ox as f32))),
                )
                .is_some()
                || node
                    .props
                    .insert(
                        "y".into(),
                        PropValue::Literal(TypedValue::Length(axiom_ui_core::Length::Px(
                            oy as f32,
                        ))),
                    )
                    .is_some()
            {
                return Err(UiError::with_span(
                    "duplicate_property",
                    format!("duplicate offset property on '{}'", node.kind),
                    item.span,
                ));
            }
        } else if let Some(rng_val) = tok.strip_prefix("range=") {
            let Some((lo_s, hi_s)) = rng_val.split_once("..") else {
                return Err(UiError::with_span(
                    "invalid_value",
                    format!("range shorthand expects 'range=min..max', got '{tok}'"),
                    item.span,
                ));
            };
            let lo: f64 = lo_s.trim().parse().map_err(|_| {
                UiError::with_span(
                    "invalid_value",
                    format!("invalid range min '{lo_s}'"),
                    item.span,
                )
            })?;
            let hi: f64 = hi_s.trim().parse().map_err(|_| {
                UiError::with_span(
                    "invalid_value",
                    format!("invalid range max '{hi_s}'"),
                    item.span,
                )
            })?;
            if !lo.is_finite() || !hi.is_finite() || lo >= hi {
                return Err(UiError::with_span(
                    "invalid_value",
                    format!("range requires finite min < max (got {lo}..{hi})"),
                    item.span,
                ));
            }
            if node
                .props
                .insert("min".into(), PropValue::Literal(TypedValue::Float(lo)))
                .is_some()
                || node
                    .props
                    .insert("max".into(), PropValue::Literal(TypedValue::Float(hi)))
                    .is_some()
            {
                return Err(UiError::with_span(
                    "duplicate_property",
                    format!("duplicate min/max range property on '{}'", node.kind),
                    item.span,
                ));
            }
        } else if tok.contains('=') && !tok.starts_with('"') {
            // Component calls may accept arbitrary parameter names; defer strict catalog check to compiler
            let (prop_k, prop_v) = parse_kv_prop(tok, item.span, catalog, false)?;
            if prop_k == "skin" {
                if let PropValue::Literal(TypedValue::String(s)) = prop_v {
                    if node.skin.is_some() {
                        return Err(UiError::with_span(
                            "duplicate_property",
                            format!("duplicate property 'skin' on '{}'", node.kind),
                            item.span,
                        ));
                    }
                    node.skin = Some(s);
                } else if node.props.insert(prop_k.clone(), prop_v).is_some() {
                    return Err(UiError::with_span(
                        "duplicate_property",
                        format!("duplicate property '{prop_k}' on '{}'", node.kind),
                        item.span,
                    ));
                }
            } else if node.props.insert(prop_k.clone(), prop_v).is_some() {
                return Err(UiError::with_span(
                    "duplicate_property",
                    format!("duplicate property '{prop_k}' on '{}'", node.kind),
                    item.span,
                ));
            }
        } else if tok.starts_with('"') || tok.starts_with('@') {
            if node.positional.is_some() {
                return Err(UiError::with_span(
                    "syntax_error",
                    "multiple positional arguments on node",
                    item.span,
                ));
            }
            node.positional = Some(parse_generic_prop_value(tok, item.span)?);
        } else if catalog.has_flag(tok) {
            if !node.flags.contains(tok) {
                node.flags.push(tok.clone());
            }
        } else {
            return Err(UiError::with_span(
                "unknown_token",
                format!("unknown token '{tok}' on '{}'", node.kind),
                item.span,
            ));
        }
        k += 1;
    }

    for child in &item.children {
        let child_tokens = tokenize_line(&child.text, child.span)?;
        if child_tokens.is_empty() {
            continue;
        }
        if let Some(st) = InteractionState::parse(&child_tokens[0]) {
            if !child.children.is_empty() {
                return Err(UiError::with_span(
                    "syntax_error",
                    "state rule must be inline",
                    child.span,
                ));
            }
            let mut st_props = IndexMap::new();
            for tok in &child_tokens[1..] {
                let (pk, pv) = parse_kv_prop(tok, child.span, catalog, true)?;
                if st_props.insert(pk.clone(), pv).is_some() {
                    return Err(UiError::with_span(
                        "duplicate_property",
                        format!("duplicate property '{pk}' in state '{}'", st.as_str()),
                        child.span,
                    ));
                }
            }
            node.states.push(StateRule {
                state: st,
                props: st_props,
                span: Some(child.span),
            });
        } else if child_tokens[0] == "transition" {
            node.transitions.push(parse_transition_tokens(
                &child_tokens[1..],
                child.span,
                catalog,
            )?);
        } else if child_tokens[0] == "on" {
            parse_on_block(child, &mut node.handlers)?;
        } else if child_tokens[0] == "use" {
            if !child.children.is_empty() || child_tokens.len() < 2 {
                return Err(UiError::with_span(
                    "syntax_error",
                    "expected 'use <BehaviorName> arg=val...'",
                    child.span,
                ));
            }
            let mut fields = IndexMap::new();
            for arg in &child_tokens[2..] {
                let Some((ak, av)) = arg.split_once('=') else {
                    return Err(UiError::with_span(
                        "syntax_error",
                        format!("behavior argument '{arg}' expects key=value"),
                        child.span,
                    ));
                };
                fields.insert(ak.to_string(), av.to_string());
            }
            node.behaviors.push(BehaviorUse {
                name: child_tokens[1].clone(),
                fields,
                span: Some(child.span),
            });
        } else if child.children.is_empty()
            && child_tokens
                .iter()
                .all(|t| t.contains('=') && !t.starts_with('"'))
        {
            // Inline property line inside block (`SPECIFICATION.md` §5.1)
            for tok in &child_tokens {
                let (pk, pv) = parse_kv_prop(tok, child.span, catalog, false)?;
                if node.props.insert(pk.clone(), pv).is_some() {
                    return Err(UiError::with_span(
                        "duplicate_property",
                        format!("duplicate property '{pk}'"),
                        child.span,
                    ));
                }
            }
        } else {
            node.children.push(parse_ir_node(child, catalog)?);
        }
    }

    Ok(node)
}

fn parse_for_node(
    tokens: &[String],
    item: &IndentedNode,
    catalog: &Catalog,
) -> Result<IrNode, UiError> {
    if tokens.len() < 4 || tokens[2] != "in" {
        return Err(UiError::with_span(
            "syntax_error",
            "expected 'for <var> in @<source> [key=<expr>]:'",
            item.span,
        ));
    }
    let var = tokens[1].clone();
    if !valid_ident(&var) {
        return Err(UiError::with_span(
            "syntax_error",
            format!("invalid loop variable '{var}'"),
            item.span,
        ));
    }
    let source = tokens[3]
        .strip_prefix('@')
        .ok_or_else(|| {
            UiError::with_span(
                "syntax_error",
                format!("'for' source must start with '@', got '{}'", tokens[3]),
                item.span,
            )
        })?
        .to_string();
    let mut key_expr = None;
    for extra in &tokens[4..] {
        if let Some(ke) = extra.strip_prefix("key=") {
            key_expr = Some(ke.to_string());
        } else {
            return Err(UiError::with_span(
                "syntax_error",
                format!("unexpected token '{extra}' in 'for' header"),
                item.span,
            ));
        }
    }
    let mut node = IrNode::new("for");
    node.span = Some(item.span);
    node.repeat = Some(RepeatSpec::ForEach {
        var,
        source,
        key_expr,
    });
    for c in &item.children {
        node.children.push(parse_ir_node(c, catalog)?);
    }
    Ok(node)
}

fn parse_repeat_node(
    tokens: &[String],
    item: &IndentedNode,
    catalog: &Catalog,
) -> Result<IrNode, UiError> {
    if tokens.len() != 3 {
        return Err(UiError::with_span(
            "syntax_error",
            "expected 'repeat <var> <count_expr>:'",
            item.span,
        ));
    }
    let var = tokens[1].clone();
    if !valid_ident(&var) {
        return Err(UiError::with_span(
            "syntax_error",
            format!("invalid repeat variable '{var}'"),
            item.span,
        ));
    }
    let mut node = IrNode::new("repeat");
    node.span = Some(item.span);
    node.repeat = Some(RepeatSpec::Count {
        var,
        count_expr: tokens[2].clone(),
    });
    for c in &item.children {
        node.children.push(parse_ir_node(c, catalog)?);
    }
    Ok(node)
}

fn parse_if_node(
    tokens: &[String],
    item: &IndentedNode,
    catalog: &Catalog,
) -> Result<IrNode, UiError> {
    if tokens.len() < 2 {
        return Err(UiError::with_span(
            "syntax_error",
            "expected 'if <condition>:'",
            item.span,
        ));
    }
    let mut node = IrNode::new("if");
    node.span = Some(item.span);
    node.condition = Some(tokens[1..].join(" "));
    for c in &item.children {
        node.children.push(parse_ir_node(c, catalog)?);
    }
    Ok(node)
}

fn parse_transition_tokens(
    tokens: &[String],
    span: SourceSpan,
    catalog: &Catalog,
) -> Result<TransitionRule, UiError> {
    if tokens.len() < 2 || tokens.len() > 3 {
        return Err(UiError::with_span(
            "syntax_error",
            "expected 'transition <property> <duration> [easing]'",
            span,
        ));
    }
    let prop = catalog
        .resolve_property_id(&tokens[0])
        .ok_or_else(|| {
            UiError::with_span(
                "unknown_property",
                format!("unknown transition property '{}'", tokens[0]),
                span,
            )
        })?
        .to_string();
    let duration_ms =
        parse_duration_ms(&tokens[1]).map_err(|e| UiError::with_span("invalid_value", e, span))?;
    let easing = match tokens.get(2).map(String::as_str) {
        None | Some("ease-out") | Some("ease_out") => Easing::EaseOutCubic,
        Some("linear") => Easing::Linear,
        Some("ease-in-out") | Some("ease_in_out") => Easing::EaseInOutCubic,
        Some("spring") => Easing::Spring,
        Some(other) => {
            return Err(UiError::with_span(
                "invalid_value",
                format!("unknown easing '{other}'"),
                span,
            ));
        }
    };
    Ok(TransitionRule {
        property: prop,
        duration_ms,
        easing,
        span: Some(span),
    })
}

pub fn parse_kv_prop(
    tok: &str,
    span: SourceSpan,
    catalog: &Catalog,
    strict_prop: bool,
) -> Result<(String, PropValue), UiError> {
    let Some((raw_key, raw_val)) = tok.split_once('=') else {
        return Err(UiError::with_span(
            "syntax_error",
            format!("expected property 'key=value', got '{tok}'"),
            span,
        ));
    };
    if !valid_ident(raw_key) || matches!(raw_key, "__proto__" | "constructor" | "prototype") {
        return Err(UiError::with_span(
            "invalid_property",
            format!("invalid property name '{raw_key}'"),
            span,
        ));
    }
    let val = if let Some(b) = raw_val.strip_prefix("@!") {
        if !valid_binding_path(b) {
            return Err(UiError::with_span(
                "invalid_binding",
                format!("invalid writable binding '{raw_val}'"),
                span,
            ));
        }
        PropValue::WritableBinding(b.to_string())
    } else if let Some(b) = raw_val.strip_prefix('@') {
        if !valid_binding_path(b) {
            return Err(UiError::with_span(
                "invalid_binding",
                format!("invalid binding '{raw_val}'"),
                span,
            ));
        }
        PropValue::Binding(b.to_string())
    } else if let Some(tok_name) = raw_val.strip_prefix('$') {
        if tok_name.starts_with('/') || !valid_binding_path(tok_name) {
            return Err(UiError::with_span(
                "invalid_token",
                format!("invalid theme token '{raw_val}'"),
                span,
            ));
        }
        PropValue::ThemeToken(tok_name.to_string())
    } else if let Some(expr) = raw_val.strip_prefix('=') {
        if expr.trim().is_empty() {
            return Err(UiError::with_span(
                "syntax_error",
                "empty expression after '='",
                span,
            ));
        }
        PropValue::Expr(expr.to_string())
    } else if let Some(spec) = catalog.property(raw_key) {
        let tv = parse_typed_literal(&spec.value_type, raw_val)
            .map_err(|e| UiError::with_span("type_mismatch", e, span))?;
        spec.validate_value(&tv)
            .map_err(|e| UiError::with_span("invalid_value", e, span))?;
        return Ok((spec.id.clone(), PropValue::Literal(tv)));
    } else if strict_prop {
        return Err(UiError::with_span(
            "unknown_property",
            format!("unknown property '{raw_key}'"),
            span,
        ));
    } else {
        // Defer unknown prop key check to compiler (could be a component parameter name)
        parse_generic_prop_value(raw_val, span)?
    };

    let key = catalog
        .resolve_property_id(raw_key)
        .unwrap_or(raw_key)
        .to_string();
    Ok((key, val))
}

pub fn parse_generic_prop_value(raw: &str, span: SourceSpan) -> Result<PropValue, UiError> {
    if let Some(b) = raw.strip_prefix("@!") {
        if !valid_binding_path(b) {
            return Err(UiError::with_span(
                "invalid_binding",
                format!("invalid writable binding '{raw}'"),
                span,
            ));
        }
        Ok(PropValue::WritableBinding(b.to_string()))
    } else if let Some(b) = raw.strip_prefix('@') {
        if !valid_binding_path(b) {
            return Err(UiError::with_span(
                "invalid_binding",
                format!("invalid binding '{raw}'"),
                span,
            ));
        }
        Ok(PropValue::Binding(b.to_string()))
    } else if let Some(tok_name) = raw.strip_prefix('$') {
        if tok_name.starts_with('/') || !valid_binding_path(tok_name) {
            return Err(UiError::with_span(
                "invalid_token",
                format!("invalid theme token '{raw}'"),
                span,
            ));
        }
        Ok(PropValue::ThemeToken(tok_name.to_string()))
    } else if let Some(expr) = raw.strip_prefix('=') {
        Ok(PropValue::Expr(expr.to_string()))
    } else {
        let tv = parse_typed_literal(&ValueType::Any, raw)
            .map_err(|e| UiError::with_span("invalid_value", e, span))?;
        tv.validate_finite()
            .map_err(|e| UiError::with_span("invalid_value", e, span))?;
        Ok(PropValue::Literal(tv))
    }
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn valid_binding_path(path: &str) -> bool {
    let trimmed = path.strip_prefix('/').unwrap_or(path);
    !trimmed.is_empty()
        && trimmed.split('.').all(|seg| {
            !seg.is_empty() && seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}
