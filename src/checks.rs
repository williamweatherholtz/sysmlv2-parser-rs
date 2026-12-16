//! The policy checks: what content may hold, what a library may define, and
//! which connections are approved edges.

use crate::ast::{Element, Kind, Model, QName, RefRole};
use crate::expr::{ArrowArg, Expr};
use crate::policy::{ExpressionRules, Policy};
use crate::resolve::{visit, Resolver};

fn under(path: &str, dirs: &[String]) -> bool {
    dirs.iter()
        .any(|d| path.starts_with(&format!("{}/", d.trim_end_matches('/'))))
}

fn at(m: &Model, el: &Element, msg: String) -> String {
    format!("{}:{}:{}: {msg}", m.path, el.span.line, el.span.col)
}

/// Run every policy check over the models. Returns the fault lines.
#[must_use]
pub fn run(models: &[Model], policy: &Policy) -> Vec<String> {
    let ix = Resolver::build(models);
    let mut faults = Vec::new();
    visit(&ix, models, &mut |m, el, scope, own| {
        let in_library = under(&m.path, &policy.dirs.library);
        let in_content = under(&m.path, &policy.dirs.content);
        if in_library {
            check_library_element(&ix, policy, m, el, own, &mut faults);
        }
        if in_content {
            check_content_element(&ix, policy, m, el, scope, own, &mut faults);
            if let Some(v) = &el.value {
                check_expression(&ix, &policy.expressions, m, el, scope, v, &mut faults);
            }
        }
    });
    faults
}

/// The operators, functions and depth of one expression against the policy.
/// Nested bodies are walked here, since their members are not model scopes.
fn check_expression(
    ix: &Resolver,
    rules: &ExpressionRules,
    m: &Model,
    el: &Element,
    scope: Option<usize>,
    v: &Expr,
    faults: &mut Vec<String>,
) {
    if rules.max_depth > 0 {
        let depth = v.depth();
        if depth > rules.max_depth {
            faults.push(at(
                m,
                el,
                format!(
                    "expression depth {depth} is over the policy limit of {}",
                    rules.max_depth
                ),
            ));
        }
    }
    if rules.operators.is_empty() && rules.functions.is_empty() {
        return;
    }
    let mut seen_ops: Vec<String> = Vec::new();
    let mut seen_fns: Vec<&QName> = Vec::new();
    v.walk(&mut |e| {
        let op = match e {
            Expr::Unary(op, _) | Expr::Binary(op, _, _) | Expr::Classify(op, _, _) => {
                Some(op.clone())
            }
            Expr::Conditional(..) => Some("if".into()),
            Expr::Arrow(_, f, arg) => {
                seen_fns.push(f);
                if let ArrowArg::Function(g) = arg {
                    seen_fns.push(g);
                }
                Some("->".into())
            }
            Expr::Collect(..) => Some(".{".into()),
            Expr::Select(..) => Some(".?{".into()),
            Expr::Index(..) => Some("#".into()),
            Expr::Bracket(..) => Some("[".into()),
            Expr::New(..) => Some("new".into()),
            Expr::All(_) => Some("all".into()),
            Expr::Body(_) => Some("{".into()),
            Expr::Invoke(f, _) => {
                seen_fns.push(f);
                None
            }
            _ => None,
        };
        if let Some(op) = op {
            if !seen_ops.contains(&op) {
                seen_ops.push(op);
            }
        }
    });
    if !rules.operators.is_empty() {
        for op in seen_ops {
            if !rules.operators.contains(&op) {
                faults.push(at(
                    m,
                    el,
                    format!("operator {op} is not allowed in content expressions"),
                ));
            }
        }
    }
    if !rules.functions.is_empty() {
        for f in seen_fns {
            let written = f.text();
            let resolved = ix.resolve(scope, f).map(|id| ix.path_of(id));
            let ok = rules
                .functions
                .iter()
                .any(|a| *a == written || Some(a) == resolved.as_ref());
            if !ok {
                faults.push(at(
                    m,
                    el,
                    format!("function {written} is not allowed in content expressions"),
                ));
            }
        }
    }
}

fn metadata_allowed(
    ix: &Resolver,
    scope: Option<usize>,
    el: &Element,
    exceptions: &[String],
) -> bool {
    el.refs
        .iter()
        .filter(|r| r.role == RefRole::Typing)
        .all(|r| {
            let written = r.name.text();
            let resolved = ix.resolve(scope, &r.name).map(|id| ix.path_of(id));
            exceptions
                .iter()
                .any(|e| *e == written || Some(e) == resolved.as_ref())
        })
}

fn check_library_element(
    ix: &Resolver,
    policy: &Policy,
    m: &Model,
    el: &Element,
    own: Option<usize>,
    faults: &mut Vec<String>,
) {
    let path = own.map(|id| ix.path_of(id)).unwrap_or_default();
    match &el.kind {
        Kind::Definition(k) if k == "metadata" && !policy.library.metadata => {
            if !policy.library.metadata_exceptions.contains(&path) {
                faults.push(at(m, el, format!("metadata definition {path} is not allowed, the policy names the exceptions")));
            }
        }
        Kind::Definition(k)
            if policy.library.connections_approved
                && matches!(k.as_str(), "connection" | "interface" | "allocation")
                && policy.approved(&path).is_none() =>
        {
            faults.push(at(
                m,
                el,
                format!(
                    "{k} definition {path} is not an approved connection, add it to the policy"
                ),
            ));
        }
        _ => {}
    }
}

fn check_content_element(
    ix: &Resolver,
    policy: &Policy,
    m: &Model,
    el: &Element,
    scope: Option<usize>,
    own: Option<usize>,
    faults: &mut Vec<String>,
) {
    let c = &policy.content;
    match &el.kind {
        Kind::Usage(k) => {
            if !c.usages.is_empty() && !c.usages.contains(k) {
                let shown = if k.is_empty() {
                    "an inferred usage"
                } else {
                    k.as_str()
                };
                faults.push(at(
                    m,
                    el,
                    format!("{shown} is not an allowed usage kind in content"),
                ));
            }
            if k == "metadata"
                && !c.metadata
                && !metadata_allowed(ix, scope, el, &c.metadata_exceptions)
            {
                faults.push(at(
                    m,
                    el,
                    "metadata is not allowed in content, the policy names the exceptions".into(),
                ));
            }
            if matches!(k.as_str(), "connection" | "interface" | "allocation") {
                check_connection(ix, policy, m, el, scope, own, faults);
            }
        }
        Kind::Relationship(k) => {
            if k == "connect" && !policy.connections.untyped {
                faults.push(at(m, el, "an untyped connect is not allowed, use a connection typed by an approved connection".into()));
            } else if !c.statements.is_empty() && k != "expression" && !c.statements.contains(k) {
                faults.push(at(
                    m,
                    el,
                    format!("{k} is not an allowed statement in content"),
                ));
            }
        }
        _ => {}
    }
    if !c.metadata && el.prefixes.iter().any(|p| p.starts_with('#')) {
        let meta: Vec<_> = el
            .refs
            .iter()
            .filter(|r| r.role == RefRole::Typing)
            .take(el.prefixes.iter().filter(|p| p.starts_with('#')).count())
            .collect();
        let ok = meta.iter().all(|r| {
            let written = r.name.text();
            let resolved = ix.resolve(scope, &r.name).map(|id| ix.path_of(id));
            c.metadata_exceptions
                .iter()
                .any(|e| *e == written || Some(e) == resolved.as_ref())
        });
        if !ok {
            faults.push(at(
                m,
                el,
                "a metadata prefix is not allowed in content, the policy names the exceptions"
                    .into(),
            ));
        }
    }
}

fn check_connection(
    ix: &Resolver,
    policy: &Policy,
    m: &Model,
    el: &Element,
    scope: Option<usize>,
    own: Option<usize>,
    faults: &mut Vec<String>,
) {
    let typing = el.refs.iter().find(|r| r.role == RefRole::Typing);
    let Some(t) = typing else {
        if !policy.connections.untyped {
            faults.push(at(
                m,
                el,
                "a connection without a type is not allowed".into(),
            ));
        }
        return;
    };
    if !policy.connections.typed_by_approved {
        return;
    }
    let Some(def) = ix.resolve(scope, &t.name) else {
        return;
    };
    let approved = policy.approved.iter().find(|a| {
        ix.id_of(&a.def.split("::").map(str::to_string).collect::<Vec<_>>())
            .is_some_and(|id| ix.specializes(def, id))
    });
    let Some(approved) = approved else {
        faults.push(at(
            m,
            el,
            format!(
                "connection type {} is not an approved connection",
                t.name.text()
            ),
        ));
        return;
    };
    let ends: Vec<_> = el
        .refs
        .iter()
        .filter(|r| r.role == RefRole::Target)
        .take(2)
        .collect();
    for (end, want) in ends.iter().zip([&approved.from, &approved.to]) {
        if want == "*" {
            continue;
        }
        let Some(want_id) = ix.id_of(&want.split("::").map(str::to_string).collect::<Vec<_>>())
        else {
            faults.push(at(
                m,
                el,
                format!("the policy names {want}, which is not in the model"),
            ));
            continue;
        };
        let feature = ix
            .feature(own.or(scope), &end.name)
            .or_else(|| ix.feature(scope, &end.name));
        let Some(f) = feature else {
            faults.push(at(
                m,
                el,
                format!("connection end {} names nothing", end.name.text()),
            ));
            continue;
        };
        let typed_ok = ix.type_of(f).is_some_and(|ty| ix.specializes(ty, want_id))
            || ix.specializes(f, want_id);
        if !typed_ok {
            faults.push(at(
                m,
                el,
                format!("connection end {} is not a {want}", end.name.text()),
            ));
        }
    }
}
