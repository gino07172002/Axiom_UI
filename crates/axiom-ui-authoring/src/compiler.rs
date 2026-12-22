//! Compiler pipeline: symbol resolution -> type check -> template/component expansion ->
//! canonical normalization -> reference/cycle/budget validation (`GRAM-01`, `GRAM-02`, `IR-01`).

use axiom_ui_core::{
    parse_expr, ActionRef, AuthorDocument, Catalog, CompiledTemplate, ComponentDef, IrNode,
    ParamType, PropValue, RepeatSpec, SourceSpan, StateRule, TransitionRule, TypedValue, UiError,
    SCHEMA_VERSION,
};
use indexmap::{IndexMap, IndexSet};

pub const MAX_EXPANSION_DEPTH: usize = 32;
pub const MAX_COMPILED_NODES: usize = 50_000;

/// Compile an `AuthorDocument` into a validated, component-expanded `CompiledTemplate`.
pub fn compile_document(
    doc: &AuthorDocument,
    catalog: &Catalog,
) -> Result<CompiledTemplate, UiError> {
    if doc.schema_version != SCHEMA_VERSION {
        return Err(UiError::code(
            "unsupported_schema_version",
            format!(
                "unsupported document schema_version {} (expected {SCHEMA_VERSION})",
                doc.schema_version
            ),
        ));
    }
    if !catalog.has_theme(&doc.theme) {
        return Err(UiError::code(
            "unknown_theme",
            format!("unknown theme '{}'", doc.theme),
        ));
    }

    // Validate all style definitions
    for style in doc.styles.values() {
        for (k, v) in &style.props {
            validate_prop(k, v, style.span, catalog)?;
        }
        for sr in &style.states {
            for (k, v) in &sr.props {
                validate_prop(k, v, sr.span, catalog)?;
            }
        }
        for tr in &style.transitions {
            validate_transition(tr, tr.span.or(style.span), catalog)?;
        }
    }

    // Validate skin definitions if present
    for skin in doc.skins.values() {
        for slot in skin.slots.values() {
            slot.hit
                .validate()
                .map_err(|e| UiError::code("invalid_skin", e))?;
            if let Some(m) = &slot.mapping {
                m.validate().map_err(|e| UiError::code("invalid_skin", e))?;
            }
        }
    }

    let mut ctx = CompileCtx {
        doc,
        catalog,
        ids: IndexSet::new(),
        id_index: IndexMap::new(),
        anon_binds: IndexSet::new(),
        node_count: 0,
    };

    let mut stack = Vec::new();
    let env = IndexMap::new();
    let root = ctx.expand_node(&doc.root, &env, None, &mut stack, false, &mut Vec::new())?;

    Ok(CompiledTemplate {
        schema_version: doc.schema_version,
        document_id: doc.document_id.clone(),
        revision: doc.revision,
        theme: doc.theme.clone(),
        styles: doc.styles.clone(),
        behaviors: doc.behaviors.clone(),
        skins: doc.skins.clone(),
        root,
        id_index: ctx.id_index,
    })
}

/// Convenience helper: parse AUL source and immediately compile against `Catalog`.
pub fn compile_aul(
    document_id: impl Into<String>,
    src: &str,
    catalog: &Catalog,
) -> Result<(AuthorDocument, CompiledTemplate), UiError> {
    let doc = crate::parser::parse_aul(document_id, src, catalog)?;
    let compiled = compile_document(&doc, catalog)?;
    Ok((doc, compiled))
}

struct CompileCtx<'a> {
    doc: &'a AuthorDocument,
    catalog: &'a Catalog,
    ids: IndexSet<String>,
    id_index: IndexMap<String, Vec<usize>>,
    anon_binds: IndexSet<String>,
    node_count: usize,
}

impl<'a> CompileCtx<'a> {
    fn expand_node(
        &mut self,
        node: &IrNode,
        env: &IndexMap<String, PropValue>,
        parent_scope: Option<&str>,
        stack: &mut Vec<String>,
        in_loop: bool,
        path: &mut Vec<usize>,
    ) -> Result<IrNode, UiError> {
        self.node_count += 1;
        if self.node_count > MAX_COMPILED_NODES {
            return Err(UiError::code(
                "node_budget_exceeded",
                format!("compiled tree exceeded {MAX_COMPILED_NODES} nodes"),
            ));
        }

        // Compute effective compile-time data scope (`M9`: cleared from compiled IR)
        let mut cur = node.clone();
        let active_scope: Option<String> = match cur.scope.take() {
            Some(s) if s == "/" => None,
            Some(s) => {
                if let Some(abs) = s.strip_prefix('/') {
                    Some(abs.to_string())
                } else if let Some(parent) = parent_scope {
                    Some(format!("{parent}.{s}"))
                } else {
                    Some(s)
                }
            }
            None => parent_scope.map(str::to_string),
        };
        let scope_ref = active_scope.as_deref();

        // Substitute parameters (already scoped in caller) OR apply active compile-time scope
        if let Some(pos) = &cur.positional {
            cur.positional = Some(subst_and_scope_prop_value(pos, env, scope_ref, cur.span)?);
        }
        if let Some(RepeatSpec::ForEach {
            var,
            source,
            key_expr,
        }) = &mut cur.repeat
        {
            if env.contains_key(var) {
                return Err(opt_span(
                    "shadowed_variable",
                    format!("loop variable '{var}' shadows component parameter"),
                    cur.span,
                ));
            }
            *source = subst_and_scope_binding_path(source, env, scope_ref, cur.span)?;
            if let Some(k) = key_expr {
                *k = subst_binding_path(k, env, cur.span)?;
            }
        }
        if let Some(act) = &mut cur.action {
            subst_action(act, env, cur.span)?;
        }
        if let Some(b) = &mut cur.bind {
            *b = subst_and_scope_binding_path(b, env, scope_ref, cur.span)?;
        }
        let mut new_props = IndexMap::with_capacity(cur.props.len());
        for (k, v) in &cur.props {
            new_props.insert(
                k.clone(),
                subst_and_scope_prop_value(v, env, scope_ref, cur.span)?,
            );
        }
        cur.props = new_props;

        // If `cur.kind` is a user-defined component, expand it!
        if let Some(comp) = self.doc.components.get(&cur.kind) {
            return self.expand_component_call(&cur, comp, stack, in_loop, path);
        }

        // Validate built-in/registered node kind (plus control-flow pseudo-kinds `for`, `repeat`, `if`)
        let is_control_flow = matches!(cur.kind.as_str(), "for" | "repeat" | "if");
        if !is_control_flow && self.catalog.node_kind(&cur.kind).is_none() {
            return Err(opt_span(
                "unknown_node_kind",
                format!("unknown node kind '{}'", cur.kind),
                cur.span,
            ));
        }

        // Author ID validation & registration (plus deterministic binding-derived identity check, `M9`)
        if let Some(id) = &cur.id {
            if in_loop {
                return Err(opt_span(
                    "static_id_in_loop",
                    format!("static author ID '#{id}' is forbidden inside a loop"),
                    cur.span,
                ));
            }
            if !self.ids.insert(id.clone()) {
                return Err(opt_span(
                    "duplicate_id",
                    format!("duplicate author ID '#{id}'"),
                    cur.span,
                ));
            }
            self.id_index.insert(id.clone(), path.clone());
        } else if !in_loop {
            if let Some(bp) = &cur.bind {
                if !self.anon_binds.insert(bp.clone()) {
                    return Err(opt_span(
                        "duplicate_anonymous_binding",
                        format!(
                            "multiple anonymous nodes bind '<-> {bp}'; add an explicit '#id' to preserve stable patch and hot-reload identity"
                        ),
                        cur.span,
                    ));
                }
            }
        }

        // Validate all explicit node properties against Catalog and canonicalize keys
        let mut canonical_props = IndexMap::new();
        // Apply named style defaults in declaration order (document styles override built-in theme styles, `M9`)
        let mut inherited_states: Vec<StateRule> = Vec::new();
        let mut inherited_transitions: Vec<TransitionRule> = Vec::new();

        for cls in &cur.classes {
            if let Some(style) = self
                .doc
                .styles
                .get(cls)
                .or_else(|| self.catalog.theme_style(&self.doc.theme, cls))
            {
                for (sk, sv) in &style.props {
                    canonical_props.insert(sk.clone(), sv.clone());
                }
                for sr in &style.states {
                    merge_state_rule(&mut inherited_states, sr);
                }
                for tr in &style.transitions {
                    inherited_transitions.retain(|x| x.property != tr.property);
                    inherited_transitions.push(tr.clone());
                }
            }
        }
        // Local props override named style props
        for (k, v) in &cur.props {
            let canon_k = validate_prop(k, v, cur.span, self.catalog)?;
            canonical_props.insert(canon_k, v.clone());
        }
        cur.props = canonical_props;

        // Merge local state/transition rules BY (state, property) so local `hover opacity`
        // preserves inherited `hover bg` (`P2.1`)!
        for sr in &cur.states {
            let mut canonical_sr = StateRule {
                state: sr.state,
                props: IndexMap::new(),
                span: sr.span,
            };
            for (k, v) in &sr.props {
                let scoped_v = subst_and_scope_prop_value(v, env, scope_ref, sr.span.or(cur.span))?;
                let canon_k = validate_prop(k, &scoped_v, sr.span.or(cur.span), self.catalog)?;
                canonical_sr.props.insert(canon_k, scoped_v);
            }
            merge_state_rule(&mut inherited_states, &canonical_sr);
        }
        cur.states = inherited_states;

        for tr in &cur.transitions {
            validate_transition(tr, tr.span.or(cur.span), self.catalog)?;
            inherited_transitions.retain(|x| x.property != tr.property);
            inherited_transitions.push(tr.clone());
        }
        cur.transitions = inherited_transitions;

        // Validate positional value finiteness & references/expressions/tokens (`P1.3`)
        if let Some(pos) = &cur.positional {
            validate_prop_value_common(pos, cur.span, self.catalog)?;
        }

        // Validate skin reference if doc declares skins and node specifies a skin
        if let Some(skin_name) = &cur.skin {
            if !self.doc.skins.is_empty() && !self.doc.skins.contains_key(skin_name) {
                return Err(opt_span(
                    "unknown_skin",
                    format!("unknown skin '{skin_name}'"),
                    cur.span,
                ));
            }
        }

        // Validate behavior references
        for b_use in &cur.behaviors {
            let Some(b_def) = self.doc.behaviors.get(&b_use.name) else {
                return Err(opt_span(
                    "unknown_behavior",
                    format!("unknown behavior '{}'", b_use.name),
                    b_use.span.or(cur.span),
                ));
            };
            if b_use.fields.len() != b_def.args.len()
                || !b_def.args.iter().all(|a| b_use.fields.contains_key(a))
            {
                return Err(opt_span(
                    "behavior_arg_mismatch",
                    format!(
                        "behavior '{}' expects args [{}]",
                        b_use.name,
                        b_def.args.join(", ")
                    ),
                    b_use.span.or(cur.span),
                ));
            }
        }

        // Validate skin reference if explicit skin is set in document skins
        if let Some(skin_name) = &cur.skin {
            if !self.doc.skins.is_empty() && !self.doc.skins.contains_key(skin_name) {
                return Err(opt_span(
                    "unknown_skin",
                    format!("unknown skin '{skin_name}'"),
                    cur.span,
                ));
            }
        }

        // Recursively compile children (binding loop variable into child env so `scope=...` never prefixes it!)
        let child_in_loop = in_loop || cur.repeat.is_some();
        let mut child_env = env.clone();
        if let Some(RepeatSpec::ForEach { var, .. } | RepeatSpec::Count { var, .. }) = &cur.repeat {
            child_env.insert(var.clone(), PropValue::Binding(var.clone()));
        }
        let raw_children = std::mem::take(&mut cur.children);
        let mut compiled_children = Vec::with_capacity(raw_children.len());
        for (idx, child) in raw_children.iter().enumerate() {
            path.push(idx);
            let expanded =
                self.expand_node(child, &child_env, scope_ref, stack, child_in_loop, path)?;
            path.pop();
            compiled_children.push(expanded);
        }
        cur.children = compiled_children;
        Ok(cur)
    }

    fn expand_component_call(
        &mut self,
        call: &IrNode,
        comp: &ComponentDef,
        stack: &mut Vec<String>,
        in_loop: bool,
        path: &mut Vec<usize>,
    ) -> Result<IrNode, UiError> {
        if stack.contains(&comp.name) {
            return Err(opt_span(
                "component_cycle",
                format!(
                    "recursive component cycle detected involving '{}'",
                    comp.name
                ),
                call.span,
            ));
        }
        if stack.len() >= MAX_EXPANSION_DEPTH {
            return Err(opt_span(
                "depth_limit",
                format!("component expansion exceeded depth {MAX_EXPANSION_DEPTH}"),
                call.span,
            ));
        }
        if !call.children.is_empty()
            || call.action.is_some()
            || call.bind.is_some()
            || !call.flags.is_empty()
            || !call.classes.is_empty()
        {
            return Err(opt_span(
                "unsupported_component_modifier",
                format!(
                    "component call '{}' does not support extra children/action/bind/flags/classes",
                    comp.name
                ),
                call.span,
            ));
        }

        let mut supplied = call.props.clone();
        if let Some(pos) = &call.positional {
            let Some(first) = comp.params.first() else {
                return Err(opt_span(
                    "unexpected_positional",
                    format!("component '{}' takes no positional parameters", comp.name),
                    call.span,
                ));
            };
            if supplied.contains_key(&first.name) {
                return Err(opt_span(
                    "duplicate_parameter",
                    format!(
                        "parameter '{}' supplied both positionally and by name",
                        first.name
                    ),
                    call.span,
                ));
            }
            supplied.insert(first.name.clone(), pos.clone());
        }

        let mut next_env = IndexMap::new();
        for p in &comp.params {
            let val = match supplied.shift_remove(&p.name) {
                Some(v) => v,
                None => match &p.default {
                    Some(def) => def.clone(),
                    None => {
                        return Err(opt_span(
                            "missing_parameter",
                            format!(
                                "missing parameter '{}' for component '{}'",
                                p.name, comp.name
                            ),
                            call.span,
                        ));
                    }
                },
            };
            validate_param_type(&p.param_type, &val, &p.name, call.span)?;
            next_env.insert(p.name.clone(), val);
        }

        if let Some((extra_key, _)) = supplied.first() {
            return Err(opt_span(
                "unknown_parameter",
                format!(
                    "unknown parameter '{extra_key}' for component '{}'",
                    comp.name
                ),
                call.span,
            ));
        }

        let mut root = comp.root.clone();
        if let Some(call_id) = &call.id {
            if root.id.is_some() {
                return Err(opt_span(
                    "component_id_conflict",
                    format!(
                        "cannot attach '#{call_id}' to component '{}' whose root already has an ID",
                        comp.name
                    ),
                    call.span,
                ));
            }
            root.id = Some(call_id.clone());
        }

        stack.push(comp.name.clone());
        let expanded = self.expand_node(&root, &next_env, None, stack, in_loop, path);
        stack.pop();
        expanded
    }
}

fn validate_param_type(
    ty: &ParamType,
    val: &PropValue,
    name: &str,
    span: Option<SourceSpan>,
) -> Result<(), UiError> {
    val.validate_finite()
        .map_err(|e| opt_span("invalid_value", e, span))?;
    let ok = match ty {
        ParamType::Text => matches!(
            val,
            PropValue::Literal(TypedValue::String(_)) | PropValue::Binding(_)
        ),
        ParamType::Ref | ParamType::TypedRef(_) => {
            matches!(val, PropValue::Binding(_) | PropValue::WritableBinding(_))
        }
        ParamType::Number => matches!(
            val,
            PropValue::Literal(TypedValue::Int(_) | TypedValue::Float(_)) | PropValue::Binding(_)
        ),
        ParamType::Bool => matches!(
            val,
            PropValue::Literal(TypedValue::Bool(_)) | PropValue::Binding(_)
        ),
        ParamType::Any => true,
    };
    if !ok {
        return Err(opt_span(
            "param_type_mismatch",
            format!("invalid argument for parameter '{name}' (expected {ty:?})"),
            span,
        ));
    }
    Ok(())
}

fn merge_state_rule(target: &mut Vec<StateRule>, incoming: &StateRule) {
    if let Some(existing) = target.iter_mut().find(|r| r.state == incoming.state) {
        for (k, v) in &incoming.props {
            existing.props.insert(k.clone(), v.clone());
        }
        if incoming.span.is_some() {
            existing.span = incoming.span;
        }
    } else {
        target.push(incoming.clone());
    }
}

fn validate_transition(
    tr: &TransitionRule,
    span: Option<SourceSpan>,
    catalog: &Catalog,
) -> Result<(), UiError> {
    if catalog.property(&tr.property).is_none() {
        return Err(opt_span(
            "unknown_property",
            format!("unknown transition property '{}'", tr.property),
            span,
        ));
    }
    if !tr.duration_ms.is_finite() || tr.duration_ms < 0.0 {
        return Err(opt_span(
            "invalid_value",
            format!(
                "invalid transition duration '{}' on '{}'",
                tr.duration_ms, tr.property
            ),
            span,
        ));
    }
    Ok(())
}

fn validate_prop_value_common(
    val: &PropValue,
    span: Option<SourceSpan>,
    catalog: &Catalog,
) -> Result<(), UiError> {
    val.validate_finite()
        .map_err(|e| opt_span("invalid_value", e, span))?;
    match val {
        PropValue::ThemeToken(tok) => {
            if !catalog.has_theme_token(tok) {
                return Err(opt_span(
                    "unknown_token",
                    format!("unknown theme token '${tok}'"),
                    span,
                ));
            }
        }
        PropValue::Expr(src) => {
            parse_expr(src).map_err(|e| {
                opt_span(
                    "invalid_expression",
                    format!("invalid expression '{src}': {e}"),
                    span,
                )
            })?;
        }
        PropValue::Binding(p) | PropValue::WritableBinding(p) => {
            if !crate::parser::valid_binding_path(p) {
                return Err(opt_span(
                    "invalid_binding",
                    format!("invalid binding path '{p}'"),
                    span,
                ));
            }
        }
        PropValue::Literal(_) => {}
    }
    Ok(())
}

fn validate_prop(
    key: &str,
    val: &PropValue,
    span: Option<SourceSpan>,
    catalog: &Catalog,
) -> Result<String, UiError> {
    let Some(spec) = catalog.property(key) else {
        return Err(opt_span(
            "unknown_property",
            format!("unknown property '{key}'"),
            span,
        ));
    };
    validate_prop_value_common(val, span, catalog)?;
    if let PropValue::Literal(tv) = val {
        spec.validate_value(tv)
            .map_err(|e| opt_span("type_mismatch", e, span))?;
    }
    Ok(spec.id.clone())
}

fn resolve_scoped_path(path: &str, scope: Option<&str>) -> String {
    if let Some(abs) = path.strip_prefix('/') {
        abs.to_string()
    } else if let Some(sc) = scope {
        format!("{sc}.{path}")
    } else {
        path.to_string()
    }
}

fn subst_and_scope_prop_value(
    val: &PropValue,
    env: &IndexMap<String, PropValue>,
    scope: Option<&str>,
    span: Option<SourceSpan>,
) -> Result<PropValue, UiError> {
    match val {
        PropValue::Binding(path) => {
            let mut segs = path.split('.');
            let first = segs.next().unwrap_or("");
            let rest: Vec<&str> = segs.collect();
            if let Some(bound) = env.get(first) {
                if rest.is_empty() {
                    return Ok(bound.clone());
                }
                match bound {
                    PropValue::Binding(base) => {
                        return Ok(PropValue::Binding(format!("{base}.{}", rest.join("."))));
                    }
                    PropValue::WritableBinding(base) => {
                        return Ok(PropValue::Binding(format!("{base}.{}", rest.join("."))));
                    }
                    _ => {
                        return Err(opt_span(
                            "invalid_reference",
                            format!(
                                "cannot access '.{}' on non-reference parameter '{first}'",
                                rest.join(".")
                            ),
                            span,
                        ));
                    }
                }
            }
            Ok(PropValue::Binding(resolve_scoped_path(path, scope)))
        }
        PropValue::WritableBinding(path) => {
            let resolved = subst_and_scope_binding_path(path, env, scope, span)?;
            Ok(PropValue::WritableBinding(resolved))
        }
        _ => Ok(val.clone()),
    }
}

fn subst_and_scope_binding_path(
    path: &str,
    env: &IndexMap<String, PropValue>,
    scope: Option<&str>,
    span: Option<SourceSpan>,
) -> Result<String, UiError> {
    let mut segs = path.split('.');
    let first = segs.next().unwrap_or("");
    let rest: Vec<&str> = segs.collect();
    if let Some(bound) = env.get(first) {
        match bound {
            PropValue::Binding(base) | PropValue::WritableBinding(base) => {
                if rest.is_empty() {
                    Ok(base.clone())
                } else {
                    Ok(format!("{base}.{}", rest.join(".")))
                }
            }
            _ => Err(opt_span(
                "invalid_reference",
                format!("parameter '{first}' must be a reference in path '{path}'"),
                span,
            )),
        }
    } else {
        Ok(resolve_scoped_path(path, scope))
    }
}

fn subst_binding_path(
    path: &str,
    env: &IndexMap<String, PropValue>,
    span: Option<SourceSpan>,
) -> Result<String, UiError> {
    subst_and_scope_binding_path(path, env, None, span)
}

fn subst_action(
    act: &mut ActionRef,
    env: &IndexMap<String, PropValue>,
    span: Option<SourceSpan>,
) -> Result<(), UiError> {
    for arg in &mut act.args {
        let mut segs = arg.split('.');
        let first = segs.next().unwrap_or("");
        if env.contains_key(first) {
            *arg = subst_binding_path(arg, env, span)?;
        }
    }
    Ok(())
}

fn opt_span(code: &str, msg: String, span: Option<SourceSpan>) -> UiError {
    match span {
        Some(s) => UiError::with_span(code, msg, s),
        None => UiError::code(code, msg),
    }
}
