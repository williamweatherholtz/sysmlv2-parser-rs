//! Name resolution across a set of parsed files. Every typing, specialization
//! and import reference must name an element of the model or a standard
//! library package.

use crate::ast::{Element, Kind, Model, QName, RefRole, Span};
use crate::stdlib;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Unresolved {
    pub path: String,
    pub span: Span,
    pub name: String,
}

impl std::fmt::Display for Unresolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}: unresolved name {}", self.path, self.span.line, self.span.col, self.name)
    }
}

/// A named scope: a package, definition or usage with a body.
struct Scope {
    path: Vec<String>,
    members: HashMap<String, usize>,
    imports: Vec<(Vec<String>, String)>,
    parent: Option<usize>,
}

struct Index {
    scopes: Vec<Scope>,
    by_path: HashMap<Vec<String>, usize>,
    roots: HashMap<String, usize>,
}

impl Index {
    fn build(models: &[Model]) -> Index {
        let mut ix = Index { scopes: Vec::new(), by_path: HashMap::new(), roots: HashMap::new() };
        for m in models {
            for r in &m.roots {
                ix.add(r, None, &[]);
            }
        }
        ix
    }

    fn add(&mut self, el: &Element, parent: Option<usize>, parent_path: &[String]) -> Option<usize> {
        let name = el.name.clone()?;
        let mut path = parent_path.to_vec();
        path.push(name.clone());
        let id = self.scopes.len();
        self.scopes.push(Scope { path: path.clone(), members: HashMap::new(), imports: Vec::new(), parent });
        self.by_path.insert(path.clone(), id);
        if let Some(p) = parent {
            self.scopes[p].members.insert(name.clone(), id);
        } else {
            self.roots.insert(name, id);
        }
        for m in &el.members {
            if m.kind == Kind::Import {
                if let Some(r) = m.refs.first() {
                    self.scopes[id].imports.push((r.name.parts.clone(), m.import_scope.clone()));
                }
                continue;
            }
            if m.kind == Kind::Alias {
                if let (Some(n), Some(r)) = (&m.name, m.refs.first()) {
                    // An alias points at another element. Register the alias as a member
                    // resolved by its target path later. Keep it simple: a member named n
                    // with the target's scope id when that exists after the full build.
                    self.scopes[id].imports.push((r.name.parts.clone(), format!("alias:{n}")));
                }
                continue;
            }
            self.add(m, Some(id), &path);
        }
        Some(id)
    }

    /// Find the scope of a qualified path starting from a scope.
    fn lookup_from(&self, scope: usize, parts: &[String], depth: usize) -> Option<usize> {
        if depth > 32 {
            return None;
        }
        let first = &parts[0];
        let mut s = Some(scope);
        while let Some(id) = s {
            if let Some(hit) = self.lookup_member(id, first, depth) {
                return self.descend(hit, &parts[1..]);
            }
            s = self.scopes[id].parent;
        }
        if let Some(&r) = self.roots.get(first) {
            return self.descend(r, &parts[1..]);
        }
        None
    }

    fn lookup_member(&self, id: usize, name: &str, depth: usize) -> Option<usize> {
        if let Some(&m) = self.scopes[id].members.get(name) {
            return Some(m);
        }
        for (target, scope) in &self.scopes[id].imports {
            if let Some(alias) = scope.strip_prefix("alias:") {
                if alias == name {
                    return self.lookup_from(id, target, depth + 1);
                }
                continue;
            }
            match scope.as_str() {
                "" => {
                    if target.last().map(String::as_str) == Some(name) {
                        return self.lookup_from(id, target, depth + 1);
                    }
                }
                "*" => {
                    if let Some(t) = self.lookup_from(id, target, depth + 1) {
                        if let Some(&m) = self.scopes[t].members.get(name) {
                            return Some(m);
                        }
                    }
                }
                "**" => {
                    if let Some(t) = self.lookup_from(id, target, depth + 1) {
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
        if let Some(&m) = self.scopes[id].members.get(name) {
            return Some(m);
        }
        for (_, &m) in &self.scopes[id].members {
            if let Some(hit) = self.find_recursive(m, name, depth + 1) {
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

/// Resolve every typing, specialization and import reference of every model.
pub fn check(models: &[Model]) -> Vec<Unresolved> {
    let ix = Index::build(models);
    let mut out = Vec::new();
    for m in models {
        for r in &m.roots {
            walk(&ix, m, r, None, &mut out);
        }
    }
    out
}

fn walk(ix: &Index, m: &Model, el: &Element, scope: Option<usize>, out: &mut Vec<Unresolved>) {
    let own = el.name.as_ref().and_then(|n| {
        let mut path = scope.map(|s| ix.scopes[s].path.clone()).unwrap_or_default();
        path.push(n.clone());
        ix.by_path.get(&path).copied()
    });
    // References are resolved from the enclosing scope, not from the element itself.
    let from = scope.or(own);
    for r in &el.refs {
        let must = matches!(r.role, RefRole::Typing | RefRole::Specialization | RefRole::Import);
        if !must {
            continue;
        }
        if !resolves(ix, from, &r.name) {
            out.push(Unresolved { path: m.path.clone(), span: r.name.span, name: r.name.text() });
        }
    }
    let inner = own.or(scope);
    for c in &el.members {
        walk(ix, m, c, inner, out);
    }
}

fn resolves(ix: &Index, from: Option<usize>, name: &QName) -> bool {
    if stdlib::is_standard(&name.parts[0]) {
        return true;
    }
    match from {
        Some(s) => ix.lookup_from(s, &name.parts, 0).is_some(),
        None => {
            let first = &name.parts[0];
            ix.roots.get(first).and_then(|&r| ix.descend(r, &name.parts[1..])).is_some()
        }
    }
}
