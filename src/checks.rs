//! The policy checks: what content may hold, what a library may define, and
//! which connections are approved edges.

use crate::ast::{Element, Kind, Model, QName, RefRole};
use crate::diag::{Code, Diagnostic, Rule};
use crate::expr::{ArrowArg, Expr};
use crate::policy::{ExpressionRules, NamingRules, Policy};
use crate::resolve::{visit, Resolver};
use std::collections::HashSet;

fn under(path: &str, dirs: &[String]) -> bool {
    dirs.iter()
        .any(|d| path.starts_with(&format!("{}/", d.trim_end_matches('/'))))
}

/// A fault on an element is marked at its name, or at its header when it
/// has no name.
fn fault(code: Code, m: &Model, el: &Element, msg: String) -> Diagnostic {
    Diagnostic::at(code, m.path.clone(), el.name_span.unwrap_or(el.span), msg)
}

/// A policy fault with a help that names the policy key and the one-line
/// change that satisfies it.
fn policy_fault(r: Rule, m: &Model, el: &Element, msg: String, change: &str) -> Diagnostic {
    fault(rule(r), m, el, msg).help_text(format!("policy {}: {change}", r.key()))
}

const fn rule(r: Rule) -> Code {
    Code::Policy(r)
}

/// Run every policy check over the models. Returns the fault lines.
#[must_use]
pub fn run(models: &[Model], policy: &Policy) -> Vec<Diagnostic> {
    let ix = Resolver::build(models);
    let mut faults = Vec::new();
    // Coverage: the usages each rule asks about, and the first targets of
    // each statement kind, both as scope ids.
    let mut subjects: Vec<Vec<(usize, Diagnostic)>> = vec![Vec::new(); policy.coverage.len()];
    let mut covered: Vec<HashSet<usize>> = vec![HashSet::new(); policy.coverage.len()];
    let cover_defs: Vec<Option<usize>> = policy
        .coverage
        .iter()
        .map(|c| ix.id_of(&split(&c.every)))
        .collect();
    visit(&ix, models, &mut |m, el, scope, own| {
        // An element the parser could not finish is poisoned: no rule
        // runs on it or on what it holds, the syntax fault is the cause.
        if el.poisoned.is_some() || scope.is_some_and(|s| ix.syntax_poisoned(s)) {
            return;
        }
        let in_library = under(&m.path, &policy.dirs.library);
        let in_content = under(&m.path, &policy.dirs.content);
        if in_library || in_content {
            check_name(&policy.naming, m, el, &mut faults);
        }
        if in_library {
            check_library_element(&ix, policy, m, el, own, &mut faults);
        }
        if in_content {
            check_content_element(&ix, policy, m, el, scope, own, &mut faults);
            if let Some(v) = &el.value {
                check_expression(&ix, &policy.expressions, m, el, scope, v, &mut faults);
                if policy.expressions.quantity_kinds {
                    check_quantity_kinds(&ix, m, el, scope, own, v, &mut faults);
                }
            }
            for (i, c) in policy.coverage.iter().enumerate() {
                if let (Kind::Usage(_), Some(def), Some(id)) =
                    (&el.kind, cover_defs.get(i).copied().flatten(), own)
                {
                    if ix.type_of(id).is_some_and(|t| ix.specializes(t, def)) {
                        if let Some(v) = subjects.get_mut(i) {
                            v.push((
                                id,
                                policy_fault(
                                    Rule::Coverage,
                                    m,
                                    el,
                                    format!(
                                        "\"{}\" is not covered by any \"{}\" statement",
                                        el.name.clone().unwrap_or_default(),
                                        c.by
                                    ),
                                    &format!(
                                        "write a {} statement whose subject is {}, or declare the usage with the {} prefix",
                                        c.by,
                                        el.name.clone().unwrap_or_default(),
                                        c.by
                                    ),
                                ),
                            ));
                        }
                    }
                }
                // `satisfy r :>> need by t;` declares a usage: it covers
                // itself and every feature it redefines or subsets.
                if matches!(&el.kind, Kind::Usage(_)) && el.prefixes.contains(&c.by) {
                    if let (Some(id), Some(set)) = (own, covered.get_mut(i)) {
                        set.insert(id);
                        for r in el.refs.iter().filter(|r| {
                            matches!(r.role, RefRole::Redefinition | RefRole::Subsetting)
                        }) {
                            if let Some(t) = ix.feature(scope, &r.name) {
                                set.insert(t);
                            }
                        }
                    }
                }
                // `satisfy a, b by c`: every target but the last is a subject.
                if matches!(&el.kind, Kind::Relationship(k) if *k == c.by) {
                    let targets: Vec<_> = el
                        .refs
                        .iter()
                        .filter(|r| r.role == RefRole::Target)
                        .collect();
                    let subjects_of = if targets.len() > 1 {
                        targets
                            .get(..targets.len().saturating_sub(1))
                            .unwrap_or(&[])
                    } else {
                        &targets[..]
                    };
                    for t in subjects_of {
                        if let Some(id) = ix.feature(scope, &t.name) {
                            if let Some(set) = covered.get_mut(i) {
                                set.insert(id);
                            }
                        }
                    }
                }
            }
        }
    });
    for (i, c) in policy.coverage.iter().enumerate() {
        if cover_defs.get(i).copied().flatten().is_none() {
            faults.push(Diagnostic::file(
                Code::Config,
                "",
                format!(
                    "the policy names \"{}\", which is not in the model",
                    c.every
                ),
            ));
            continue;
        }
        for (id, msg) in subjects.get(i).into_iter().flatten() {
            if !covered.get(i).is_some_and(|set| set.contains(id)) {
                faults.push(msg.clone());
            }
        }
    }
    faults
}

fn split(path: &str) -> Vec<String> {
    path.split("::").map(str::to_string).collect()
}

/// Whether a name has the form the policy asks for.
fn name_has_form(name: &str, form: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return true;
    };
    let rest_ok = chars.all(char::is_alphanumeric);
    match form {
        "UpperCamel" => first.is_uppercase() && rest_ok,
        "lowerCamel" => first.is_lowercase() && rest_ok,
        _ => true,
    }
}

/// The name with its first letter in the case the form asks for, when that
/// alone gives the form.
fn recase(name: &str, form: &str) -> Option<String> {
    let mut chars = name.chars();
    let first = chars.next()?;
    let rest: String = chars.collect();
    let head: String = match form {
        "UpperCamel" => first.to_uppercase().collect(),
        "lowerCamel" => first.to_lowercase().collect(),
        _ => return None,
    };
    let fixed = format!("{head}{rest}");
    (fixed != name && name_has_form(&fixed, form)).then_some(fixed)
}

fn check_name(rules: &NamingRules, m: &Model, el: &Element, faults: &mut Vec<Diagnostic>) {
    let Some(name) = &el.name else {
        return;
    };
    let form = match &el.kind {
        Kind::Definition(_) => &rules.definitions,
        Kind::Usage(_) => &rules.usages,
        Kind::Package | Kind::LibraryPackage => &rules.packages,
        _ => return,
    };
    if form.is_empty() || form == "any" {
        return;
    }
    if !name_has_form(name, form) {
        let change = match recase(name, form) {
            Some(fixed) => format!("rename it in {form}, such as {fixed}"),
            None => format!("rename it in {form}"),
        };
        faults.push(policy_fault(
            Rule::Naming,
            m,
            el,
            format!("name \"{name}\" is not {form}"),
            &change,
        ));
    }
}

/// Whether a scope lives under a library package: a `library package` root
/// of the model, which includes the embedded standard library.
fn in_library_package(ix: &Resolver<'_>, id: usize) -> bool {
    let path = ix.path_of(id);
    let root: Vec<String> = path.split("::").take(1).map(str::to_string).collect();
    ix.id_of(&root)
        .and_then(|r| ix.kind_of(r))
        .is_some_and(|k| *k == Kind::LibraryPackage)
}

/// Numeric literals outside a unit bracket or an index.
fn bare_literals(e: &Expr, unit_ok: bool, out: &mut Vec<String>) {
    match e {
        Expr::Int(n) | Expr::Real(n) => {
            if !unit_ok {
                out.push(n.clone());
            }
        }
        Expr::Bracket(a, i) => {
            bare_literals(a, true, out);
            bare_literals(i, true, out);
        }
        Expr::Index(a, i) => {
            bare_literals(a, false, out);
            bare_literals(i, true, out);
        }
        Expr::Unary(_, a) | Expr::Chain(a, _) | Expr::Classify(_, Some(a), _) => {
            bare_literals(a, unit_ok, out);
        }
        Expr::Binary(_, a, b) => {
            bare_literals(a, false, out);
            bare_literals(b, false, out);
        }
        Expr::Conditional(a, b, c) => {
            bare_literals(a, false, out);
            bare_literals(b, false, out);
            bare_literals(c, false, out);
        }
        Expr::Arrow(a, _, arg) => {
            bare_literals(a, false, out);
            match arg {
                ArrowArg::Body(b) => b.walk(&mut |x| bare_literals_top(x, out)),
                ArrowArg::Function(_) => {}
                ArrowArg::Args(args) => {
                    for x in args {
                        bare_literals(arg_expr(x), false, out);
                    }
                }
            }
        }
        Expr::Collect(a, b) | Expr::Select(a, b) => {
            bare_literals(a, false, out);
            b.walk(&mut |x| bare_literals_top(x, out));
        }
        Expr::Invoke(_, args) | Expr::New(_, args) => {
            for x in args {
                bare_literals(arg_expr(x), false, out);
            }
        }
        Expr::Body(b) => b.walk(&mut |x| bare_literals_top(x, out)),
        Expr::Sequence(items) => {
            for x in items {
                bare_literals(x, false, out);
            }
        }
        _ => {}
    }
}

/// `Body::walk` visits every nested expression on its own, so only a bare
/// literal at the top of a visited expression is reported here.
fn bare_literals_top(e: &Expr, out: &mut Vec<String>) {
    if let Expr::Int(n) | Expr::Real(n) = e {
        out.push(n.clone());
    }
}

fn arg_expr(a: &crate::expr::Arg) -> &Expr {
    match a {
        crate::expr::Arg::Positional(e) | crate::expr::Arg::Named(_, e) => e,
    }
}

/// The quantity kind of a unit: the definition that types it, such as
/// `MassUnit` for `kg`. A general measurement reference is unknown.
fn unit_kind(ix: &Resolver<'_>, scope: Option<usize>, unit: &QName) -> Option<usize> {
    let u = ix.feature(scope, unit)?;
    known_kind(ix, ix.type_of(u)?)
}

/// The quantity kind of a value type: the definition that types its `mRef`,
/// such as `MassUnit` for `MassValue`.
fn value_kind(ix: &Resolver<'_>, def: usize) -> Option<usize> {
    let m = ix.member(def, "mRef")?;
    known_kind(ix, ix.type_of(m)?)
}

/// A unit definition names a kind. The abstract references of the
/// `MeasurementReferences` library name none.
fn known_kind(ix: &Resolver<'_>, def: usize) -> Option<usize> {
    if ix.path_of(def).starts_with("MeasurementReferences::") {
        None
    } else {
        Some(def)
    }
}

fn kind_name(ix: &Resolver<'_>, def: usize) -> String {
    ix.path_of(def)
        .rsplit("::")
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The quantity kind an expression carries, with a fault for every `+`, `-`
/// or comparison whose sides carry two kinds. `*`, `/`, a call and a
/// conditional are unknown and pass.
fn expression_kind(
    ix: &Resolver<'_>,
    m: &Model,
    el: &Element,
    scope: Option<usize>,
    e: &Expr,
    faults: &mut Vec<Diagnostic>,
) -> Option<usize> {
    match e {
        Expr::Bracket(l, r) => match (l.as_ref(), r.as_ref()) {
            (Expr::Int(_) | Expr::Real(_), Expr::Ref(unit)) => unit_kind(ix, scope, unit),
            _ => None,
        },
        Expr::Ref(q) => {
            let f = ix.feature(scope, q)?;
            value_kind(ix, ix.type_of(f)?)
        }
        Expr::Unary(_, inner) => expression_kind(ix, m, el, scope, inner, faults),
        Expr::Binary(op, l, r) => {
            let kl = expression_kind(ix, m, el, scope, l, faults);
            let kr = expression_kind(ix, m, el, scope, r, faults);
            let additive = matches!(op.as_str(), "+" | "-");
            let comparison = matches!(op.as_str(), "==" | "!=" | "<" | "<=" | ">" | ">=");
            if !additive && !comparison {
                return None;
            }
            if let (Some(a), Some(b)) = (kl, kr) {
                if a != b {
                    faults.push(policy_fault(
                        Rule::QuantityKinds,
                        m,
                        el,
                        format!(
                            "\"{op}\" joins quantity kind \"{}\" with quantity kind \"{}\"",
                            kind_name(ix, a),
                            kind_name(ix, b)
                        ),
                        "give both sides one quantity kind, or set expressions.quantity_kinds = false",
                    ));
                    return None;
                }
            }
            if additive {
                kl.or(kr)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// `[expressions] quantity_kinds`: the value of a typed usage carries the
/// quantity kind of its type, and every `+`, `-` and comparison inside it
/// joins one kind.
fn check_quantity_kinds(
    ix: &Resolver<'_>,
    m: &Model,
    el: &Element,
    scope: Option<usize>,
    own: Option<usize>,
    v: &Expr,
    faults: &mut Vec<Diagnostic>,
) {
    let value = expression_kind(ix, m, el, scope, v, faults);
    let typed = own
        .and_then(|id| ix.type_of(id))
        .and_then(|t| value_kind(ix, t));
    if let (Some(a), Some(b)) = (typed, value) {
        if a != b {
            faults.push(policy_fault(
                Rule::QuantityKinds,
                m,
                el,
                format!(
                    "value of \"{}\" carries quantity kind \"{}\", its type carries \"{}\"",
                    el.name.clone().unwrap_or_default(),
                    kind_name(ix, b),
                    kind_name(ix, a)
                ),
                "write the value in a unit of the type's kind, or set expressions.quantity_kinds = false",
            ));
        }
    }
}

/// The operators, functions and depth of one expression against the policy.
/// Nested bodies are walked here, since their members are not model scopes.
fn check_expression(
    ix: &Resolver<'_>,
    rules: &ExpressionRules,
    m: &Model,
    el: &Element,
    scope: Option<usize>,
    v: &Expr,
    faults: &mut Vec<Diagnostic>,
) {
    if rules.literals_need_units {
        let mut bare = Vec::new();
        bare_literals(v, false, &mut bare);
        for n in bare {
            faults.push(policy_fault(
                Rule::LiteralsNeedUnits,
                m,
                el,
                format!("literal {n} carries no unit"),
                &format!("write the literal with a unit, {n}[unit]"),
            ));
        }
    }
    if rules.max_depth > 0 {
        let depth = v.depth();
        if depth > rules.max_depth {
            faults.push(policy_fault(
                Rule::Expressions,
                m,
                el,
                format!(
                    "expression depth {depth} is over the policy limit of {}",
                    rules.max_depth
                ),
                "split the expression over named attributes, or raise expressions.max_depth",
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
                faults.push(policy_fault(
                    Rule::Expressions,
                    m,
                    el,
                    format!("operator \"{op}\" is not allowed in content expressions"),
                    &format!("use an operator that expressions.operators lists, or add {op} there"),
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
                faults.push(policy_fault(
                    Rule::Expressions,
                    m,
                    el,
                    format!("function \"{written}\" is not allowed in content expressions"),
                    &format!(
                        "use a function that expressions.functions lists, or add {written} there"
                    ),
                ));
            }
        }
    }
}

fn metadata_allowed(
    ix: &Resolver<'_>,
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
    ix: &Resolver<'_>,
    policy: &Policy,
    m: &Model,
    el: &Element,
    own: Option<usize>,
    faults: &mut Vec<Diagnostic>,
) {
    let path = own.map(|id| ix.path_of(id)).unwrap_or_default();
    match &el.kind {
        Kind::Definition(k) if k == "metadata" && !policy.library.metadata => {
            if !policy.library.metadata_exceptions.contains(&path) {
                faults.push(policy_fault(
                    Rule::Metadata,
                    m,
                    el,
                    format!("metadata definition \"{path}\" is not allowed"),
                    &format!(
                        "add {path} to library.metadata_exceptions, or set library.metadata = true"
                    ),
                ));
            }
        }
        // A definition that specializes an approved connection is approved
        // through it: its ends narrow the approved ends.
        Kind::Definition(k)
            if policy.library.connections_approved
                && matches!(k.as_str(), "connection" | "interface" | "allocation")
                && policy.approved(&path).is_none()
                && !own.is_some_and(|id| {
                    policy.approved.iter().any(|a| {
                        ix.id_of(&split(&a.def))
                            .is_some_and(|want| want != id && ix.specializes(id, want))
                    })
                }) =>
        {
            faults.push(policy_fault(
                Rule::Connections,
                m,
                el,
                format!("{k} definition \"{path}\" is not an approved connection"),
                &format!(
                    "add a [[connection]] with type = \"{path}\", or specialize an approved connection"
                ),
            ));
        }
        _ => {}
    }
}

fn check_content_element(
    ix: &Resolver<'_>,
    policy: &Policy,
    m: &Model,
    el: &Element,
    scope: Option<usize>,
    own: Option<usize>,
    faults: &mut Vec<Diagnostic>,
) {
    let c = &policy.content;
    if let Kind::Import = el.kind {
        if c.imports_from_library {
            // An import that names nothing is the resolver's fault to
            // report, not a rule fault on top of it.
            let target = el.refs.iter().find(|r| r.role == RefRole::Import);
            let ok = target.is_none_or(|r| {
                ix.resolves(scope, &r.name)
                    && ix
                        .resolve(scope, &r.name)
                        .is_none_or(|id| in_library_package(ix, id))
            });
            if !ok {
                let written = target.map(|r| r.name.text()).unwrap_or_default();
                faults.push(policy_fault(
                    Rule::LibraryImports,
                    m,
                    el,
                    format!("import \"{written}\" names no library package"),
                    "import a library package or one of its members, or set content.imports_from_library = false",
                ));
            }
        }
        return;
    }
    match &el.kind {
        Kind::Usage(k) => {
            if !c.references && el.prefixes.iter().any(|p| p == "ref") {
                faults.push(policy_fault(
                    Rule::Owned,
                    m,
                    el,
                    format!(
                        "ref usage \"{}\" is not allowed in content",
                        el.name.clone().unwrap_or_default()
                    ),
                    "drop \"ref\" so the usage is owned, or set content.references = true",
                ));
            }
            let typing = el.refs.iter().find(|r| r.role == RefRole::Typing);
            // An end names its type on the connection. A redefinition or a
            // subset inherits the type of the feature it narrows.
            let is_end = el.prefixes.iter().any(|p| p == "end")
                || el
                    .refs
                    .iter()
                    .any(|r| matches!(r.role, RefRole::Redefinition | RefRole::Subsetting));
            match typing {
                // A constraint is written inline, a metadata usage carries its
                // kind as its type, an inferred usage names its kind by context.
                None if c.typed
                    && !is_end
                    && !matches!(k.as_str(), "metadata" | "constraint" | "") =>
                {
                    faults.push(policy_fault(
                        Rule::Typed,
                        m,
                        el,
                        format!(
                            "{k} \"{}\" carries no type",
                            el.name.clone().unwrap_or_default()
                        ),
                        &format!(
                            "write a type after the name, {k} {} : Type",
                            el.name.clone().unwrap_or_default()
                        ),
                    ));
                }
                // A type that names nothing, or that is poisoned, is an
                // earlier fault: the rules on the type do not run.
                Some(t)
                    if !ix.resolves(scope, &t.name)
                        || ix.resolve(scope, &t.name).is_some_and(|id| ix.poisoned(id)) => {}
                Some(t) => {
                    let resolved = ix.resolve(scope, &t.name);
                    if c.typed_by_library && !resolved.is_some_and(|id| in_library_package(ix, id))
                    {
                        faults.push(policy_fault(
                            Rule::TypedByLibrary,
                            m,
                            el,
                            format!("type \"{}\" is not in a library package", t.name.text()),
                            "type it by a definition under a library package",
                        ));
                    }
                    if !c.types.is_empty() {
                        let ok = resolved.is_some_and(|id| {
                            c.types.iter().any(|a| {
                                ix.id_of(&split(a))
                                    .is_some_and(|want| ix.specializes(id, want))
                            })
                        });
                        if !ok {
                            faults.push(policy_fault(
                                Rule::TypedByLibrary,
                                m,
                                el,
                                format!(
                                    "type \"{}\" is not in the policy's list of types",
                                    t.name.text()
                                ),
                                &format!(
                                    "type it by one of content.types, or add {} there",
                                    t.name.text()
                                ),
                            ));
                        }
                    }
                }
                None => {}
            }
            if c.requirement_constraint && k == "requirement" {
                let has = el.members.iter().any(|x| {
                    matches!(&x.kind, Kind::Usage(u) if u == "constraint")
                        || x.prefixes.iter().any(|p| p == "require" || p == "assume")
                });
                if !has {
                    faults.push(policy_fault(
                        Rule::RequirementsConstrained,
                        m,
                        el,
                        format!(
                            "requirement \"{}\" holds no constraint",
                            el.name.clone().unwrap_or_default()
                        ),
                        "add a \"require constraint\" or a constraint usage to its body",
                    ));
                }
            }
            let requirement_form =
                k == "constraint" && el.prefixes.iter().any(|p| p == "require" || p == "assume");
            if !c.usages.is_empty() && !c.usages.contains(k) && !requirement_form {
                let shown = if k.is_empty() {
                    "an inferred usage"
                } else {
                    k.as_str()
                };
                faults.push(policy_fault(
                    Rule::Usages,
                    m,
                    el,
                    format!("{shown} is not an allowed usage kind in content"),
                    "use a usage kind that content.usages lists, or add this one there",
                ));
            }
            if k == "metadata"
                && !c.metadata
                && !metadata_allowed(ix, scope, el, &c.metadata_exceptions)
            {
                faults.push(policy_fault(
                    Rule::Metadata,
                    m,
                    el,
                    "a metadata usage is not allowed in content".into(),
                    "add its definition to content.metadata_exceptions, or set content.metadata = true",
                ));
            }
            if matches!(k.as_str(), "connection" | "interface" | "allocation") {
                check_connection(ix, policy, m, el, scope, own, faults);
            }
        }
        Kind::Relationship(k) => {
            if k == "connect" {
                if !policy.connections.untyped {
                    faults.push(policy_fault(
                        Rule::Connections,
                        m,
                        el,
                        "an untyped connect is not allowed".into(),
                        "write a connection usage typed by an approved connection definition, or set connections.untyped = true",
                    ));
                }
            } else if !c.statements.is_empty() && k != "expression" && !c.statements.contains(k) {
                faults.push(policy_fault(
                    Rule::Statements,
                    m,
                    el,
                    format!("{k} is not an allowed statement in content"),
                    &format!("use a statement that content.statements lists, or add {k} there"),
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
            // A prefix that names nothing is the resolver's fault.
            !ix.resolves(scope, &r.name)
                || c.metadata_exceptions
                    .iter()
                    .any(|e| *e == written || Some(e) == resolved.as_ref())
        });
        if !ok {
            faults.push(policy_fault(
                Rule::Metadata,
                m,
                el,
                "a metadata prefix is not allowed in content".into(),
                "add its definition to content.metadata_exceptions, or set content.metadata = true",
            ));
        }
    }
}

fn check_connection(
    ix: &Resolver<'_>,
    policy: &Policy,
    m: &Model,
    el: &Element,
    scope: Option<usize>,
    own: Option<usize>,
    faults: &mut Vec<Diagnostic>,
) {
    let typing = el.refs.iter().find(|r| r.role == RefRole::Typing);
    let Some(t) = typing else {
        if !policy.connections.untyped {
            faults.push(policy_fault(
                Rule::Connections,
                m,
                el,
                "a connection without a type is not allowed".into(),
                "type it by an approved connection definition, or set connections.untyped = true",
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
    if ix.poisoned(def) {
        return;
    }
    let approved = policy.approved.iter().find(|a| {
        ix.id_of(&a.def.split("::").map(str::to_string).collect::<Vec<_>>())
            .is_some_and(|id| ix.specializes(def, id))
    });
    let Some(approved) = approved else {
        faults.push(policy_fault(
            Rule::Connections,
            m,
            el,
            format!(
                "connection type \"{}\" is not an approved connection",
                t.name.text()
            ),
            "type it by a [[connection]] def, or by a definition that specializes one",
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
            faults.push(fault(
                Code::Config,
                m,
                el,
                format!("the policy names \"{want}\", which is not in the model"),
            ));
            continue;
        };
        let feature = ix
            .feature(own.or(scope), &end.name)
            .or_else(|| ix.feature(scope, &end.name));
        let Some(f) = feature else {
            // The resolver reports an end that names nothing.
            continue;
        };
        // An end whose type is unknown is an earlier fault.
        if ix.poisoned(f) {
            continue;
        }
        let typed_ok = ix.type_of(f).is_some_and(|ty| ix.specializes(ty, want_id))
            || ix.specializes(f, want_id);
        if !typed_ok {
            faults.push(policy_fault(
                Rule::Connections,
                m,
                el,
                format!("connection end \"{}\" is not a \"{want}\"", end.name.text()),
                &format!("connect a feature typed by {want}, as the [[connection]] names"),
            ));
        }
    }
}
