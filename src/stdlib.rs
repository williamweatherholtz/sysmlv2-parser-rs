//! The `SysML` v2 and `KerML` standard library, embedded from `stdlib/` by
//! `scripts/stdlib.sh`. The gate loads the files a model set needs: the
//! roots its names and imports reference, the roots the implicit bases of
//! its element kinds live in, and transitively the files those import.

use crate::ast::{Element, Model};
use crate::diag::{Code, Diagnostic};
use crate::expr::{walk_element, Expr};
use crate::resolve::implicit_bases_roots;
use crate::stdlib_files::FILES;
use std::collections::HashSet;

/// Short names of root packages, which a reference may use instead.
const SHORT_NAMES: &[(&str, &str)] = &[("USCU", "USCustomaryUnits")];

/// Whether a name is the root package of a standard library file.
#[must_use]
pub fn is_standard(root: &str) -> bool {
    FILES.iter().any(|(r, _, _)| *r == root) || SHORT_NAMES.iter().any(|(s, _)| *s == root)
}

fn full_name(root: &str) -> &str {
    SHORT_NAMES
        .iter()
        .find(|(s, _)| *s == root)
        .map_or(root, |(_, full)| full)
}

/// The root names an element and its members reference: the first segment
/// of every name, in declarations and in expressions.
pub fn referenced_roots(el: &Element, out: &mut HashSet<String>) {
    for r in &el.refs {
        if let Some(first) = r.name.parts.first() {
            out.insert(first.clone());
        }
    }
    walk_element(el, &mut |e| {
        let q = match e {
            Expr::Ref(q)
            | Expr::Metadata(q)
            | Expr::All(q)
            | Expr::Classify(_, _, q)
            | Expr::Invoke(q, _)
            | Expr::New(q, _)
            | Expr::Arrow(_, q, _) => Some(q),
            _ => None,
        };
        if let Some(first) = q.and_then(|q| q.parts.first()) {
            out.insert(first.clone());
        }
        if let Expr::Body(b) | Expr::Collect(_, b) | Expr::Select(_, b) = e {
            for m in &b.members {
                referenced_roots(m, out);
            }
        }
        if let Expr::Arrow(_, _, crate::expr::ArrowArg::Body(b)) = e {
            for m in &b.members {
                referenced_roots(m, out);
            }
        }
    });
    for m in &el.members {
        referenced_roots(m, out);
    }
}

/// The roots a model set needs from the library.
pub fn roots_needed(models: &[Model]) -> HashSet<String> {
    let mut out = HashSet::new();
    for m in models {
        for r in &m.roots {
            referenced_roots(r, &mut out);
        }
    }
    out.extend(implicit_bases_roots().into_iter().map(str::to_string));
    out
}

/// Parse the library files the roots need, and transitively the files
/// those files reference.
///
/// # Errors
///
/// A library file that does not parse is a `Code::Io` diagnostic, with the
/// parse fault as a note.
pub fn load(needed: &HashSet<String>) -> Result<Vec<Model>, Box<Diagnostic>> {
    let mut loaded: HashSet<&str> = HashSet::new();
    let mut queue: Vec<String> = needed.iter().map(|n| full_name(n).to_string()).collect();
    let mut models = Vec::new();
    while let Some(root) = queue.pop() {
        let Some((r, path, text)) = FILES.iter().find(|(r, _, _)| *r == root) else {
            continue;
        };
        if !loaded.insert(r) {
            continue;
        }
        let model = crate::parse_file(&format!("stdlib/{path}"), text).map_err(|e| {
            Box::new(
                Diagnostic::file(Code::Io, "", "the standard library does not load")
                    .note_verbatim(format!("stdlib/{path}:{e}")),
            )
        })?;
        let mut refs = HashSet::new();
        for el in &model.roots {
            referenced_roots(el, &mut refs);
        }
        queue.extend(refs.into_iter().map(|n| full_name(&n).to_string()));
        models.push(model);
    }
    models.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(models)
}

/// The text of an embedded library file by the path its model carries,
/// `stdlib/<path>`.
#[must_use]
pub fn text(path: &str) -> Option<&'static str> {
    let p = path.strip_prefix("stdlib/")?;
    FILES.iter().find(|(_, q, _)| *q == p).map(|(_, _, t)| *t)
}

/// Every library file, parsed.
///
/// # Errors
///
/// As `load`.
pub fn load_all() -> Result<Vec<Model>, Box<Diagnostic>> {
    load(&FILES.iter().map(|(r, _, _)| (*r).to_string()).collect())
}
