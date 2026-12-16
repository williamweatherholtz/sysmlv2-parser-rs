//! Name resolution across a set of parsed files. Every typing, specialization
//! and import reference must name an element of the model or a standard
//! library package. The resolver also answers the questions the policy
//! checks ask: the type of a feature, and whether a definition specializes
//! another.

use crate::ast::{Element, Kind, Model, QName, RefRole, Span};
use crate::stdlib;
use std::collections::HashMap;

/// A reference that names nothing.
#[derive(Debug, Clone)]
pub struct Unresolved {
    /// File of the reference.
    pub path: String,
    /// Position of the reference.
    pub span: Span,
    /// The name as written.
    pub name: String,
}

impl std::fmt::Display for Unresolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}:{}:{}: unresolved name {}",
            self.path, self.span.line, self.span.col, self.name
        )
    }
}

/// A named scope: a package, definition or usage.
struct Scope {
    path: Vec<String>,
    kind: Kind,
    members: HashMap<String, usize>,
    imports: Vec<(Vec<String>, String)>,
    typings: Vec<QName>,
    specializations: Vec<QName>,
    parent: Option<usize>,
}

/// The symbol table of a set of models.
pub struct Resolver {
    scopes: Vec<Scope>,
    by_path: HashMap<Vec<String>, usize>,
    roots: HashMap<String, usize>,
}

impl Resolver {
    /// Build the symbol table of every named element.
    pub fn build(models: &[Model]) -> Resolver {
        let mut ix = Resolver {
            scopes: Vec::new(),
            by_path: HashMap::new(),
            roots: HashMap::new(),
        };
        for m in models {
            for r in &m.roots {
                ix.add(r, None, &[]);
            }
        }
        ix
    }

    fn add(
        &mut self,
        el: &Element,
        parent: Option<usize>,
        parent_path: &[String],
    ) -> Option<usize> {
        let name = el.name.clone()?;
        let mut path = parent_path.to_vec();
        path.push(name.clone());
        let id = self.scopes.len();
        self.scopes.push(Scope {
            path: path.clone(),
            kind: el.kind.clone(),
            members: HashMap::new(),
            imports: Vec::new(),
            typings: el
                .refs
                .iter()
                .filter(|r| r.role == RefRole::Typing)
                .map(|r| r.name.clone())
                .collect(),
            specializations: el
                .refs
                .iter()
                .filter(|r| r.role == RefRole::Specialization)
                .map(|r| r.name.clone())
                .collect(),
            parent,
        });
        self.by_path.insert(path.clone(), id);
        if let Some(p) = parent {
            if let Some(s) = self.scopes.get_mut(p) {
                s.members.insert(name.clone(), id);
            }
        } else {
            self.roots.insert(name, id);
        }
        for m in &el.members {
            if m.kind == Kind::Import {
                if let Some(r) = m.refs.first() {
                    if let Some(s) = self.scopes.get_mut(id) {
                        s.imports
                            .push((r.name.parts.clone(), m.import_scope.clone()));
                    }
                }
                continue;
            }
            if m.kind == Kind::Alias {
                if let (Some(n), Some(r)) = (&m.name, m.refs.first()) {
                    if let Some(s) = self.scopes.get_mut(id) {
                        s.imports.push((r.name.parts.clone(), format!("alias:{n}")));
                    }
                }
                continue;
            }
            self.add(m, Some(id), &path);
        }
        Some(id)
    }

    /// The scope id of a qualified path, when the path names an element.
    pub fn id_of(&self, path: &[String]) -> Option<usize> {
        self.by_path.get(path).copied()
    }

    /// The qualified name of a scope.
    pub fn path_of(&self, id: usize) -> String {
        self.scopes
            .get(id)
            .map(|s| s.path.join("::"))
            .unwrap_or_default()
    }

    /// The kind of a scope.
    pub fn kind_of(&self, id: usize) -> Option<&Kind> {
        self.scopes.get(id).map(|s| &s.kind)
    }

    /// Resolve a qualified name from a scope. `None` when nothing matches.
    pub fn resolve(&self, from: Option<usize>, name: &QName) -> Option<usize> {
        let first = name.parts.first()?;
        match from {
            Some(s) => self.lookup_from(s, &name.parts, 0),
            None => self
                .roots
                .get(first)
                .and_then(|&r| self.descend(r, name.parts.get(1..).unwrap_or(&[]))),
        }
    }

    /// Whether a name resolves to a model element or a standard library package.
    pub fn resolves(&self, from: Option<usize>, name: &QName) -> bool {
        if name
            .parts
            .first()
            .map(|p| stdlib::is_standard(p))
            .unwrap_or(false)
        {
            return true;
        }
        self.resolve(from, name).is_some()
    }

    /// The definition that types a scope, resolved from its parent scope.
    pub fn type_of(&self, id: usize) -> Option<usize> {
        let s = self.scopes.get(id)?;
        let t = s.typings.first()?;
        self.resolve(s.parent.or(Some(id)), t)
    }

    /// The scope a feature path such as `a.b.c` names from a scope. The
    /// qualified part resolves in scope. Each chain segment is a member of
    /// the element before it, of that element's type, or of a definition
    /// the type specializes.
    pub fn feature(&self, from: Option<usize>, name: &QName) -> Option<usize> {
        let mut id = self.resolve(from, name)?;
        for seg in &name.chain {
            id = self.owned_or_inherited(id, seg, 0)?;
        }
        Some(id)
    }

    /// A member named `seg` of `id`, of its type, or of what its type
    /// specializes.
    fn owned_or_inherited(&self, id: usize, seg: &str, depth: usize) -> Option<usize> {
        if depth > 32 {
            return None;
        }
        let s = self.scopes.get(id)?;
        if let Some(&m) = s.members.get(seg) {
            return Some(m);
        }
        let from = s.parent.or(Some(id));
        for q in s.typings.iter().chain(s.specializations.iter()) {
            if let Some(t) = self.resolve(from, q) {
                if t != id {
                    if let Some(m) = self.owned_or_inherited(t, seg, depth.saturating_add(1)) {
                        return Some(m);
                    }
                }
            }
        }
        None
    }

    /// Whether a connector end or statement target names a feature.
    pub fn feature_resolves(&self, from: Option<usize>, name: &QName) -> bool {
        if name
            .parts
            .first()
            .map(|p| stdlib::is_standard(p))
            .unwrap_or(false)
        {
            return true;
        }
        self.feature(from, name).is_some()
    }

    /// Whether `def` is `target` or specializes it, directly or through a chain.
    pub fn specializes(&self, def: usize, target: usize) -> bool {
        self.specializes_depth(def, target, 0)
    }

    fn specializes_depth(&self, def: usize, target: usize, depth: usize) -> bool {
        if def == target {
            return true;
        }
        if depth > 32 {
            return false;
        }
        let Some(s) = self.scopes.get(def) else {
            return false;
        };
        s.specializations.iter().chain(s.typings.iter()).any(|q| {
            self.resolve(s.parent.or(Some(def)), q)
                .map(|d| d != def && self.specializes_depth(d, target, depth.saturating_add(1)))
                .unwrap_or(false)
        })
    }

    fn lookup_from(&self, scope: usize, parts: &[String], depth: usize) -> Option<usize> {
        if depth > 32 {
            return None;
        }
        let first = parts.first()?;
        let rest = parts.get(1..).unwrap_or(&[]);
        let mut s = Some(scope);
        while let Some(id) = s {
            if let Some(hit) = self.lookup_member(id, first, depth) {
                return self.descend(hit, rest);
            }
            s = self.scopes.get(id).and_then(|x| x.parent);
        }
        if let Some(&r) = self.roots.get(first) {
            return self.descend(r, rest);
        }
        None
    }

    fn lookup_member(&self, id: usize, name: &str, depth: usize) -> Option<usize> {
        let scope = self.scopes.get(id)?;
        if let Some(&m) = scope.members.get(name) {
            return Some(m);
        }
        for (target, import_scope) in &scope.imports {
            if let Some(alias) = import_scope.strip_prefix("alias:") {
                if alias == name {
                    return self.lookup_from(id, target, depth.saturating_add(1));
                }
                continue;
            }
            match import_scope.as_str() {
                "" => {
                    if target.last().map(String::as_str) == Some(name) {
                        return self.lookup_from(id, target, depth.saturating_add(1));
                    }
                }
                "*" => {
                    if let Some(t) = self.lookup_from(id, target, depth.saturating_add(1)) {
                        if let Some(&m) = self.scopes.get(t).and_then(|s| s.members.get(name)) {
                            return Some(m);
                        }
                    }
                }
                "**" => {
                    if let Some(t) = self.lookup_from(id, target, depth.saturating_add(1)) {
                        if let Some(m) = self.find_recursive(t, name, 0) {
                            return Some(m);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn find_recursive(&self, id: usize, name: &str, depth: usize) -> Option<usize> {
        if depth > 64 {
            return None;
        }
        let scope = self.scopes.get(id)?;
        if let Some(&m) = scope.members.get(name) {
            return Some(m);
        }
        for &m in scope.members.values() {
            if let Some(hit) = self.find_recursive(m, name, depth.saturating_add(1)) {
                return Some(hit);
            }
        }
        None
    }

    fn descend(&self, mut id: usize, rest: &[String]) -> Option<usize> {
        for part in rest {
            id = self.lookup_member(id, part, 0)?;
        }
        Some(id)
    }
}

/// Visit every element of every model with the scope it sits in and its own
/// scope id, when it has a name.
pub fn visit<'a>(
    ix: &Resolver,
    models: &'a [Model],
    f: &mut dyn FnMut(&'a Model, &'a Element, Option<usize>, Option<usize>),
) {
    for m in models {
        for r in &m.roots {
            visit_element(ix, m, r, None, f);
        }
    }
}

fn visit_element<'a>(
    ix: &Resolver,
    m: &'a Model,
    el: &'a Element,
    scope: Option<usize>,
    f: &mut dyn FnMut(&'a Model, &'a Element, Option<usize>, Option<usize>),
) {
    let own = el.name.as_ref().and_then(|n| {
        let mut path = scope
            .and_then(|s| ix.scopes.get(s))
            .map(|s| s.path.clone())
            .unwrap_or_default();
        path.push(n.clone());
        ix.id_of(&path)
    });
    f(m, el, scope, own);
    let inner = own.or(scope);
    for c in &el.members {
        visit_element(ix, m, c, inner, f);
    }
}

/// Resolve every typing, specialization and import reference of every model,
/// and every end of a connector. A redefinition or subsetting reference is
/// not checked: its target may be inherited, and when the parent is in scope
/// the reference is right by construction.
pub fn check(models: &[Model]) -> Vec<Unresolved> {
    let ix = Resolver::build(models);
    let mut out = Vec::new();
    visit(&ix, models, &mut |m, el, scope, own| {
        let from = scope.or(own);
        let connector = match &el.kind {
            Kind::Usage(k) => matches!(
                k.as_str(),
                "connection"
                    | "interface"
                    | "allocation"
                    | "binding"
                    | "flow"
                    | "succession"
                    | "succession flow"
            ),
            Kind::Relationship(k) => matches!(k.as_str(), "connect" | "bind" | "allocate" | "flow"),
            _ => false,
        };
        for r in &el.refs {
            let ok = match r.role {
                RefRole::Typing | RefRole::Specialization | RefRole::Import => {
                    ix.resolves(from, &r.name)
                }
                // A connector end is a feature path, looked up from the connector's
                // own scope first, then from the enclosing scope.
                RefRole::Target if connector => {
                    ix.feature_resolves(own.or(scope), &r.name)
                        || ix.feature_resolves(scope, &r.name)
                }
                _ => true,
            };
            if !ok {
                out.push(Unresolved {
                    path: m.path.clone(),
                    span: r.name.span,
                    name: r.name.text(),
                });
            }
        }
    });
    out
}
