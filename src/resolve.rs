//! Name resolution across a set of parsed files. Every typing, specialization
//! and import reference must name an element of the model or a standard
//! library package. The resolver also answers the questions the policy
//! checks ask: the type of a feature, and whether a definition specializes
//! another.

use crate::ast::{Element, Kind, Model, QName, RefRole, Span};
use crate::diag::{Applicability, Code, Diagnostic};
use crate::expr::{Arg, ArrowArg, Body, Expr};
use crate::stdlib;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The visibility word of a member. A member with no word is public.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Visibility {
    Public,
    Private,
    Protected,
}

impl Visibility {
    fn of(word: Option<&str>) -> Self {
        match word {
            Some("private") => Visibility::Private,
            Some("protected") => Visibility::Protected,
            _ => Visibility::Public,
        }
    }

    /// The word as written, for a note.
    const fn word(self) -> &'static str {
        match self {
            Visibility::Public => "public",
            Visibility::Private => "private",
            Visibility::Protected => "protected",
        }
    }
}

/// How a lookup reaches a scope. KerML 7.2.5.2: a private member is
/// visible inside its namespace only, a protected one inside it and to
/// what inherits from it, a public one everywhere. `import all` reads the
/// target as from inside.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Access {
    /// From the scope itself or a scope it owns: every member.
    Inside,
    /// Through inheritance or a feature chain: public and protected.
    Inherit,
    /// By qualified name or import from outside: public only.
    Outside,
}

/// What a scope inherits, KerML 8.2.3.5.3: the public and protected
/// members of its bases at every depth, the first base first, and the
/// bases that hold imports, in the same order. One table per scope, built
/// once, shared with the base when the scope adds nothing to it.
#[derive(Default, Debug)]
struct Inherited {
    names: HashMap<String, usize>,
    importers: Vec<usize>,
}

/// A reference that names nothing: a `Diagnostic` with a name code. The
/// root cause comes first: an import that names nothing, or a namespace no
/// file defines, each once, with the references under it as notes.
pub type Unresolved = Diagnostic;

/// `variant x;` or `variant x { }` with no kind word and no type: a
/// reference to the usage `x` in scope.
fn is_bare_variant(el: &Element) -> bool {
    el.kind == Kind::Usage(String::new())
        && el.name.is_some()
        && el.prefixes.iter().any(|p| p == "variant")
        && !el
            .refs
            .iter()
            .any(|r| matches!(r.role, RefRole::Typing | RefRole::Specialization))
}

/// A miss, before the root-cause pass sorts it.
struct Miss {
    /// The scopes the lookup started from, in order.
    from: [Option<usize>; 2],
    /// The file.
    path: String,
    /// The name as written.
    name: QName,
    /// What the reference is.
    role: MissRole,
    /// For an import: `*`, `**` or empty, as written.
    import_scope: String,
    /// The scope the poison walk starts from. A header reference, such as
    /// a typing, is looked up from the owner of the element, so a fault in
    /// the element's own header never hides itself. A connector end or an
    /// expression name starts at the element, whose inherited members it
    /// may name.
    walk: Option<usize>,
}

enum MissRole {
    /// An `import` target.
    Import,
    /// A typing, specialization, connector end or expression name.
    Name,
    /// A statement target that resolves to a definition, not a usage.
    TargetIsDefinition,
    /// A feature named with `::` through a usage, and not an enumeration value.
    Inaccessible,
}

/// One import of a scope: the target as written, the scope suffix (``, `*`,
/// `**` or `alias:<name>`), and whether it is public, so re-exported.
#[derive(Debug)]
struct Import {
    target: Vec<String>,
    scope: String,
    public: bool,
    /// `import all`: private members of the target count too.
    all: bool,
}

/// A named scope: a package, definition or usage.
#[derive(Debug)]
struct Scope {
    path: Vec<String>,
    kind: Kind,
    shorthand: Option<String>,
    members: HashMap<String, usize>,
    imports: Vec<Import>,
    typings: Vec<QName>,
    specializations: Vec<QName>,
    parent: Option<usize>,
    /// An `end` feature.
    is_end: bool,
    /// The connector ends as written: `connect a to b` holds `a` and `b`.
    ends: Vec<QName>,
    /// For a metadata definition: the `baseType` its semantic metadata
    /// names, so `#tag x` subsets that feature.
    base_type: Option<QName>,
    /// A `variant` usage: a choice of a variation, named like an
    /// enumeration value.
    is_variant: bool,
    /// The parser could not finish this element, or one that owns it.
    /// What it holds is unknown, so nothing under it is reported.
    poisoned: bool,
    /// Names a skipped token run under this scope may have declared.
    lost: HashSet<String>,
    /// The visibility word of the element.
    visibility: Visibility,
    /// The index of the model the element sits in.
    file: usize,
    /// Where the element is declared: its name, else its header.
    span: Span,
}

/// The scopes an import target names, by importing scope and target.
type TargetsMemo = HashMap<(usize, Vec<String>), Vec<usize>>;

/// The symbol table of a set of models. It borrows the models: a scope id
/// is valid as long as they are.
///
/// A `Resolver` is for one thread. Its memo tables are `RefCell`s, so it
/// is not `Sync`. Build one per thread, or run the lookups on the thread
/// that built it.
#[derive(Debug)]
pub struct Resolver<'m> {
    models: &'m [Model],
    scopes: Vec<Scope>,
    by_path: HashMap<Vec<String>, usize>,
    roots: HashMap<String, Vec<usize>>,
    /// The scope id of every element, by the element's address.
    ids: HashMap<usize, usize>,
    /// The scope of each file: it holds the file's root imports.
    file_scopes: HashSet<usize>,
    /// Memo of member lookups: (scope, name, access) to the hit.
    memo: RefCell<HashMap<(usize, String, Access), Option<usize>>>,
    /// Memo of lookups whose result met a cycle cut. Valid only inside the
    /// outermost lookup that is running, and cleared when it returns.
    scratch: RefCell<HashMap<(usize, String, Access), Option<usize>>>,
    /// Lookups in progress, each with the depth of its frame, to cut a cycle.
    active: RefCell<HashMap<(usize, String, Access), usize>>,
    /// Memo of base scopes, the short results, and the frames in progress.
    bases_memo: RefCell<HashMap<usize, Vec<usize>>>,
    bases_scratch: RefCell<HashMap<usize, Vec<usize>>>,
    bases_active: RefCell<HashMap<usize, usize>>,
    /// Memo of the inherited table of a scope, the short tables, and the
    /// frames in progress.
    inherited_memo: RefCell<HashMap<usize, Rc<Inherited>>>,
    inherited_scratch: RefCell<HashMap<usize, Rc<Inherited>>>,
    inherited_active: RefCell<HashMap<usize, usize>>,
    /// Memo of the scopes an import target names, by scope and target.
    targets_memo: RefCell<TargetsMemo>,
    /// A plain name that two imports of a scope bring from two elements,
    /// by scope and name: the first hit, which wins, and the second.
    ambiguous: RefCell<HashMap<(usize, String), (usize, usize)>>,
    /// The count of memoized frames open, and the depth of the shallowest
    /// open frame a cut under the current one reached. A frame whose low
    /// mark is not below it is the root of its cycle: its result is
    /// complete and memoized. The frames inside the cycle keep theirs in
    /// the scratch maps, which clear when the outermost frame closes.
    depth: Cell<usize>,
    low: Cell<usize>,
}

impl<'m> Resolver<'m> {
    /// Build the symbol table of every named element.
    #[must_use]
    pub fn build(models: &'m [Model]) -> Resolver<'m> {
        let mut ix = Resolver {
            models,
            scopes: Vec::new(),
            by_path: HashMap::new(),
            roots: HashMap::new(),
            ids: HashMap::new(),
            file_scopes: HashSet::new(),
            memo: RefCell::new(HashMap::new()),
            scratch: RefCell::new(HashMap::new()),
            active: RefCell::new(HashMap::new()),
            bases_memo: RefCell::new(HashMap::new()),
            bases_scratch: RefCell::new(HashMap::new()),
            bases_active: RefCell::new(HashMap::new()),
            inherited_memo: RefCell::new(HashMap::new()),
            inherited_scratch: RefCell::new(HashMap::new()),
            inherited_active: RefCell::new(HashMap::new()),
            targets_memo: RefCell::new(HashMap::new()),
            ambiguous: RefCell::new(HashMap::new()),
            depth: Cell::new(0),
            low: Cell::new(usize::MAX),
        };
        for (index, m) in models.iter().enumerate() {
            let file = ix.scopes.len();
            ix.scopes.push(Scope {
                path: Vec::new(),
                kind: Kind::Package,
                shorthand: None,
                members: HashMap::new(),
                imports: Vec::new(),
                typings: Vec::new(),
                specializations: Vec::new(),
                parent: None,
                is_end: false,
                ends: Vec::new(),
                base_type: None,
                is_variant: false,
                poisoned: false,
                lost: HashSet::new(),
                visibility: Visibility::Public,
                file: index,
                span: Span::point(1, 1),
            });
            ix.file_scopes.insert(file);
            for r in &m.roots {
                ix.add_member(r, file, &[]);
            }
        }
        ix.bind_connector_ends();
        ix
    }

    /// Give every connector that names its ends a member per end, bound to
    /// what the end connects: in `connection c : Link connect a.p to b.q`,
    /// `source.x` is `a.p.x`. The end names come from the connector's
    /// definition, or from the library definition it implicitly specializes.
    fn bind_connector_ends(&mut self) {
        let mut synthetic: Vec<(usize, String, QName)> = Vec::new();
        for id in 0..self.scopes.len() {
            if self.scopes.get(id).is_none_or(|s| s.ends.is_empty()) {
                continue;
            }
            let mut names = self.end_names(id, 0);
            let ends = self
                .scopes
                .get(id)
                .map(|s| s.ends.clone())
                .unwrap_or_default();
            // A bare `connect a to b { }` is typed by the library's binary
            // connection, whose ends are `source` and `target`. Pilot w3_p5.
            if names.is_empty() && ends.len() == 2 {
                names = vec!["source".to_string(), "target".to_string()];
            }
            for (name, target) in names.into_iter().zip(ends) {
                let owned = self
                    .scopes
                    .get(id)
                    .is_some_and(|s| s.members.contains_key(&name));
                if !owned {
                    synthetic.push((id, name, target));
                }
            }
        }
        for (owner, name, target) in synthetic {
            let sid = self.scopes.len();
            let mut path = self
                .scopes
                .get(owner)
                .map(|s| s.path.clone())
                .unwrap_or_default();
            path.push(name.clone());
            self.scopes.push(Scope {
                path,
                kind: Kind::Usage("end".into()),
                shorthand: None,
                members: HashMap::new(),
                imports: Vec::new(),
                typings: Vec::new(),
                specializations: vec![target],
                parent: Some(owner),
                is_end: true,
                ends: Vec::new(),
                base_type: None,
                is_variant: false,
                poisoned: self.scopes.get(owner).is_some_and(|s| s.poisoned),
                lost: HashSet::new(),
                visibility: Visibility::Public,
                file: self.scopes.get(owner).map_or(0, |s| s.file),
                span: self.scopes.get(owner).map_or(Span::point(1, 1), |s| s.span),
            });
            if let Some(s) = self.scopes.get_mut(owner) {
                s.members.insert(name, sid);
            }
        }
        self.memo.borrow_mut().clear();
        self.bases_memo.borrow_mut().clear();
        self.inherited_memo.borrow_mut().clear();
        self.targets_memo.borrow_mut().clear();
    }

    /// The end names of a connector in declaration order: its own ends,
    /// else the ends of the first base that declares any.
    fn end_names(&self, id: usize, depth: usize) -> Vec<String> {
        if depth > 16 {
            return Vec::new();
        }
        let Some(scope) = self.scopes.get(id) else {
            return Vec::new();
        };
        let mut own: Vec<(usize, String)> = scope
            .members
            .iter()
            .filter(|(_, &m)| self.scopes.get(m).is_some_and(|e| e.is_end))
            .map(|(n, &m)| (m, n.clone()))
            .collect();
        if !own.is_empty() {
            own.sort();
            return own.into_iter().map(|(_, n)| n).collect();
        }
        for b in self.base_scopes(id) {
            let names = self.end_names(b, depth.saturating_add(1));
            if !names.is_empty() {
                return names;
            }
        }
        Vec::new()
    }

    /// Add a root element or a member: an import or alias joins the parent's
    /// import list, anything else gets a scope.
    fn add_member(&mut self, m: &Element, parent: usize, path: &[String]) {
        if !m.lost.is_empty() {
            if let Some(s) = self.scopes.get_mut(parent) {
                s.lost.extend(m.lost.iter().cloned());
            }
        }
        let public = m.visibility.as_deref() != Some("private")
            && m.visibility.as_deref() != Some("protected");
        if m.kind == Kind::Import {
            if let Some(r) = m.refs.first() {
                if let Some(s) = self.scopes.get_mut(parent) {
                    s.imports.push(Import {
                        target: r.name.parts.clone(),
                        scope: m.import_scope.clone(),
                        public,
                        all: m.prefixes.iter().any(|p| p == "all"),
                    });
                }
            }
            return;
        }
        if m.kind == Kind::Alias {
            if let (Some(n), Some(r)) = (&m.name, m.refs.first()) {
                if let Some(s) = self.scopes.get_mut(parent) {
                    s.imports.push(Import {
                        target: r.name.parts.clone(),
                        scope: format!("alias:{n}"),
                        public,
                        all: false,
                    });
                }
            }
            return;
        }
        self.add(m, Some(parent), path);
    }

    fn add(
        &mut self,
        el: &Element,
        parent: Option<usize>,
        parent_path: &[String],
    ) -> Option<usize> {
        // An unnamed statement such as `then action a {}` or `if x { ... }`
        // owns nothing: its members belong to the enclosing scope.
        let mut kind = el.kind.clone();
        // `timeslice rampUp;`: an occurrence, so `rampUp.startShot` resolves.
        if kind == Kind::Usage(String::new())
            && el
                .prefixes
                .iter()
                .any(|p| matches!(p.as_str(), "timeslice" | "snapshot" | "portion"))
        {
            kind = Kind::Usage("occurrence".into());
        }
        // `objective o { }` and `subject s;` are usages of those kinds.
        if kind == Kind::Usage(String::new()) {
            if let Some(k) = el
                .prefixes
                .iter()
                .find(|p| matches!(p.as_str(), "objective" | "subject"))
            {
                kind = Kind::Usage(k.clone());
            }
        }
        let mut extra_specialization: Option<QName> = None;
        let name = match (&el.name, &el.kind) {
            (Some(n), _) => Some(n.clone()),
            // `perform a.b;` performs the action `b`: a member named `b`
            // whose members are those of `a.b`.
            (None, Kind::Relationship(k))
                if matches!(
                    k.as_str(),
                    "perform" | "exhibit" | "include" | "do" | "entry" | "exit"
                ) =>
            {
                let r = el.refs.iter().find(|r| r.role == RefRole::Target)?;
                kind = Kind::Usage("action".into());
                extra_specialization = Some(r.name.clone());
                r.name.chain.last().or(r.name.parts.last()).cloned()
            }
            // `satisfy R by t { ... }`: a requirement usage that subsets `R`,
            // so its body sees the members of `R`.
            (None, Kind::Relationship(k))
                if el.has_body
                    && matches!(
                        k.as_str(),
                        "satisfy"
                            | "verify"
                            | "include"
                            | "assert"
                            | "require"
                            | "frame"
                            | "render"
                    ) =>
            {
                let r = el.refs.iter().find(|r| r.role == RefRole::Target)?;
                kind = Kind::Usage(
                    match k.as_str() {
                        "assert" => "constraint",
                        "render" => "rendering",
                        _ => "requirement",
                    }
                    .into(),
                );
                extra_specialization = Some(r.name.clone());
                r.name.chain.last().or(r.name.parts.last()).cloned()
            }
            // `connect a to b { flow source.x to target.y; }`: an unnamed
            // connector with a body is a scope of its own, so its ends bind
            // and its body sees them. The name cannot be written in source.
            (None, Kind::Relationship(k))
                if el.has_body
                    && matches!(k.as_str(), "connect" | "bind" | "flow" | "allocate") =>
            {
                kind = Kind::Usage(
                    match k.as_str() {
                        "connect" => "connection",
                        "bind" => "binding",
                        "allocate" => "allocation",
                        _ => "flow",
                    }
                    .into(),
                );
                Some(format!("{k}#{}", self.scopes.len()))
            }
            (None, Kind::Relationship(_)) => {
                for m in &el.members {
                    self.add_member(m, parent.unwrap_or(0), parent_path);
                }
                return None;
            }
            // An unnamed redefinition takes the name of what it redefines.
            // An unnamed `return` parameter is `result`.
            (None, _) => el
                .refs
                .iter()
                .find(|r| r.role == RefRole::Redefinition)
                .and_then(|r| r.name.chain.last().or(r.name.parts.last()).cloned())
                .or_else(|| {
                    el.prefixes
                        .iter()
                        .any(|p| p == "return")
                        .then(|| "result".to_string())
                }),
        };
        // `:>> baseType = systems meta SysML::Usage;` in a metadata
        // definition: `#tag x` then subsets `systems`.
        if name.as_deref() == Some("baseType") {
            if let (Some(p), Some(v)) = (parent, el.value.as_deref()) {
                let q = match v {
                    Expr::Classify(_, Some(inner), _) => match inner.as_ref() {
                        Expr::Ref(q) => Some(q.clone()),
                        _ => None,
                    },
                    Expr::Ref(q) => Some(q.clone()),
                    _ => None,
                };
                if let Some(ps) = self.scopes.get_mut(p) {
                    ps.base_type = q;
                }
            }
        }
        let id = self.scopes.len();
        let mut path = parent_path.to_vec();
        path.push(name.clone().unwrap_or_else(|| format!("#{id}")));
        let mut specializations: Vec<QName> = el
            .refs
            .iter()
            .filter(|r| {
                matches!(
                    r.role,
                    RefRole::Specialization | RefRole::Subsetting | RefRole::Redefinition
                )
            })
            .map(|r| r.name.clone())
            .collect();
        specializations.extend(extra_specialization);
        let has_type = el
            .refs
            .iter()
            .any(|r| matches!(r.role, RefRole::Typing | RefRole::Specialization));
        // `assert massLimitation { ... }`: a usage of the constraint it names.
        // `variant '6cylEngine' { ... }` in `part def EngineChoices`: a usage
        // of the variation definition that holds it.
        if let (Kind::Usage(_), false) = (&kind, has_type) {
            if el.prefixes.iter().any(|p| p == "assert") {
                if let Some(n) = &name {
                    specializations.push(QName {
                        parts: vec![n.clone()],
                        chain: Vec::new(),
                        span: el.name_span.unwrap_or(el.span),
                    });
                }
            }
            // `variant '6cylEngine' { ... }` with no kind word references
            // the usage of that name in scope, as the pilot reads it.
            if is_bare_variant(el) {
                if let Some(n) = &name {
                    specializations.push(QName {
                        parts: vec![n.clone()],
                        chain: Vec::new(),
                        span: el.name_span.unwrap_or(el.span),
                    });
                }
            }
        }
        // `ref action grind = grinder.grindBeans;`: an untyped usage bound
        // to a feature has that feature's members.
        if matches!(kind, Kind::Usage(_)) && !el.refs.iter().any(|r| r.role == RefRole::Typing) {
            if let Some(Expr::Ref(q)) = el.value.as_deref() {
                specializations.push(q.clone());
            }
        }
        let connector = match &kind {
            Kind::Usage(k) => matches!(
                k.as_str(),
                "connection"
                    | "interface"
                    | "binding"
                    | "flow"
                    | "succession flow"
                    | "allocation"
                    | "connector"
            ),
            Kind::Relationship(k) => matches!(k.as_str(), "connect" | "bind" | "allocate" | "flow"),
            _ => false,
        };
        let ends = if connector {
            el.refs
                .iter()
                .filter(|r| r.role == RefRole::Target)
                .map(|r| r.name.clone())
                .collect()
        } else {
            Vec::new()
        };
        self.scopes.push(Scope {
            path: path.clone(),
            kind,
            shorthand: el.shorthand.clone(),
            members: HashMap::new(),
            imports: Vec::new(),
            typings: el
                .refs
                .iter()
                .filter(|r| r.role == RefRole::Typing)
                .map(|r| r.name.clone())
                .collect(),
            specializations,
            parent,
            is_end: el.prefixes.iter().any(|p| p == "end"),
            ends,
            base_type: None,
            is_variant: el.prefixes.iter().any(|p| p == "variant"),
            poisoned: el.poisoned.is_some()
                || parent
                    .and_then(|p| self.scopes.get(p))
                    .is_some_and(|ps| ps.poisoned),
            lost: HashSet::new(),
            visibility: Visibility::of(el.visibility.as_deref()),
            file: parent
                .and_then(|p| self.scopes.get(p))
                .map_or(0, |ps| ps.file),
            span: el.name_span.unwrap_or(el.span),
        });
        self.ids.insert(std::ptr::from_ref(el) as usize, id);
        if let Some(name) = name {
            self.by_path.insert(path.clone(), id);
            let at_root = parent.is_none_or(|p| self.file_scopes.contains(&p));
            let typed = el.refs.iter().any(|r| r.role == RefRole::Typing);
            // `action pumpIn;` then `perform pumpIn;`, or `return r : R;`
            // then `r = f();`: an untyped member never hides an earlier one.
            let hides = !typed
                && parent
                    .and_then(|p| self.scopes.get(p))
                    .is_some_and(|ps| ps.members.contains_key(&name));
            if let Some(s) = parent.and_then(|p| self.scopes.get_mut(p)) {
                if !hides {
                    s.members.insert(name.clone(), id);
                }
                if let Some(short) = &el.short_name {
                    s.members.insert(short.clone(), id);
                }
            }
            if at_root {
                self.roots.entry(name).or_default().push(id);
                if let Some(short) = &el.short_name {
                    self.roots.entry(short.clone()).or_default().push(id);
                }
            }
        }
        for m in &el.members {
            self.add_member(m, id, &path);
        }
        Some(id)
    }

    /// The scope id of an element of the models the resolver was built from.
    pub fn id_of_element(&self, el: &Element) -> Option<usize> {
        self.ids.get(&(std::ptr::from_ref(el) as usize)).copied()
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

    /// The scope that owns a scope.
    #[must_use]
    pub fn parent_of(&self, id: usize) -> Option<usize> {
        self.scopes.get(id).and_then(|s| s.parent)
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
            None => self.under_root(None, first, name.parts.get(1..).unwrap_or(&[])),
        }
    }

    /// The names a plain name at a scope may resolve to: the members of the
    /// scope and of each scope that owns it, what they import and inherit,
    /// then the root packages. For the near-name help.
    #[must_use]
    pub fn names_in_scope(&self, from: Option<usize>) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut s = from;
        while let Some(id) = s {
            self.visible_members(id, &mut out, &mut seen);
            s = self.parent_of(id);
        }
        for r in self.roots.keys() {
            if seen.insert(r.clone()) {
                out.push(r.clone());
            }
        }
        out
    }

    /// The names a member of a scope may have: owned, imported by name or
    /// with `::*`, aliased, or inherited. For the near-name help.
    #[must_use]
    pub fn member_names(&self, id: usize) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        self.visible_members(id, &mut out, &mut seen);
        out
    }

    fn visible_members(&self, id: usize, out: &mut Vec<String>, seen: &mut HashSet<String>) {
        let Some(scope) = self.scopes.get(id) else {
            return;
        };
        let mut add = |n: &String, out: &mut Vec<String>| {
            if seen.insert(n.clone()) {
                out.push(n.clone());
            }
        };
        for n in scope.members.keys() {
            add(n, out);
        }
        let inherited = self.inherited(id);
        for n in inherited.names.keys() {
            add(n, out);
        }
        for &s in std::iter::once(&id).chain(inherited.importers.iter()) {
            self.imported_names(s, out, seen);
        }
    }

    /// The names the imports of a scope may bring. For the near-name help.
    fn imported_names(&self, id: usize, out: &mut Vec<String>, seen: &mut HashSet<String>) {
        let Some(scope) = self.scopes.get(id) else {
            return;
        };
        let mut add = |n: &String, out: &mut Vec<String>| {
            if seen.insert(n.clone()) {
                out.push(n.clone());
            }
        };
        for imp in &scope.imports {
            if let Some(alias) = imp.scope.strip_prefix("alias:") {
                add(&alias.to_string(), out);
                continue;
            }
            match imp.scope.as_str() {
                "" => {
                    if let Some(n) = imp.target.last() {
                        add(n, out);
                    }
                }
                "*" | "**" => {
                    for t in self.import_targets(id, &imp.target) {
                        if let Some(ts) = self.scopes.get(t) {
                            for n in ts.members.keys() {
                                add(n, out);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Descend from a root package of that name. Two files may each declare
    /// a root of the same name: the first that holds the path wins. `origin`
    /// is the scope the name is written in, for the visibility of each step.
    fn under_root(&self, origin: Option<usize>, first: &str, rest: &[String]) -> Option<usize> {
        self.roots
            .get(first)?
            .iter()
            .find_map(|&r| self.descend(origin, r, rest))
    }

    /// Whether a scope is `origin` or owns it at any depth. A reference
    /// written inside a namespace sees its private members.
    fn encloses(&self, ns: usize, origin: Option<usize>) -> bool {
        let mut s = origin;
        while let Some(id) = s {
            if id == ns {
                return true;
            }
            s = self.parent_of(id);
        }
        false
    }

    /// Whether a member may be reached with an access mode.
    fn visible(&self, member: usize, access: Access) -> bool {
        let vis = self
            .scopes
            .get(member)
            .map_or(Visibility::Public, |s| s.visibility);
        match access {
            Access::Inside => true,
            Access::Inherit => vis != Visibility::Private,
            Access::Outside => vis == Visibility::Public,
        }
    }

    /// Whether a name resolves to a model element or a standard library package.
    pub fn resolves(&self, from: Option<usize>, name: &QName) -> bool {
        self.resolve(from, name).is_some() || self.standard_not_loaded(name)
    }

    /// The name starts with a standard library root that is not loaded, so
    /// its members cannot be checked.
    fn standard_not_loaded(&self, name: &QName) -> bool {
        name.parts
            .first()
            .is_some_and(|p| stdlib::is_standard(p) && !self.roots.contains_key(p))
    }

    /// A member of a scope by name, owned or inherited: public and protected.
    pub fn member(&self, id: usize, name: &str) -> Option<usize> {
        self.lookup_member(id, name, Access::Inherit)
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
            id = self.owned_or_inherited(id, seg)?;
        }
        Some(id)
    }

    /// A member named `seg` of `id`, of its type, or of what its type
    /// specializes.
    fn owned_or_inherited(&self, id: usize, seg: &str) -> Option<usize> {
        // `a.B::c`: a qualified segment descends through its parts.
        let mut parts = seg.split("::");
        let first = parts.next()?;
        if let Some(mut cur) = self.lookup_member(id, first, Access::Inherit) {
            for p in parts {
                cur = self.lookup_member(cur, p, Access::Inside)?;
            }
            return Some(cur);
        }
        // `p.p::d`: the qualified segment names the feature from the scope of
        // the element before it, walking outward as any name does. Pilot w3_p6.
        if !seg.contains("::") {
            return None;
        }
        let qualified = QName {
            parts: seg.split("::").map(str::to_string).collect(),
            chain: Vec::new(),
            span: Span::point(1, 1),
        };
        self.resolve(Some(id), &qualified).filter(|&t| {
            self.scopes
                .get(t)
                .is_some_and(|s| matches!(s.kind, Kind::Usage(_)))
        })
    }

    /// Whether a connector end or statement target names a feature.
    pub fn feature_resolves(&self, from: Option<usize>, name: &QName) -> bool {
        self.feature(from, name).is_some() || self.standard_not_loaded(name)
    }

    /// Whether a feature path reaches its target with `::` through a usage
    /// or a definition that the reference cannot access. The pilot's rule,
    /// `FeatureUtil.canAccess`: the crossed type must be a featuring type
    /// of the context, so the context itself, a scope that encloses it, or
    /// a base of one of those, and inside an invocation `X(...)` the type
    /// `X`. The pilot refuses the rest in an expression, "Must be an
    /// accessible feature (use dot notation for nesting)", and in a flow
    /// end, "Cannot identify flow end (use dot notation)". An enumeration
    /// value, a variant and a nested definition are named with `::` by
    /// design. Pilot probes p2, p5, p6, p10, p11, p12, v1 to v10, n1 to n3.
    pub fn inaccessible(&self, from: Option<usize>, name: &QName, invoke: Option<usize>) -> bool {
        let Some(first) = name.parts.first() else {
            return false;
        };
        let single = QName {
            parts: vec![first.clone()],
            chain: Vec::new(),
            span: name.span,
        };
        let Some(mut id) = self.resolve(from, &single) else {
            return false;
        };
        let mut allowed = HashSet::new();
        let mut stack: Vec<usize> = invoke.into_iter().collect();
        let mut s = from;
        while let Some(x) = s {
            stack.push(x);
            s = self.parent_of(x);
        }
        while let Some(x) = stack.pop() {
            if allowed.insert(x) {
                stack.extend(self.base_scopes(x));
            }
        }
        let mut crossed = false;
        for part in name.parts.iter().skip(1) {
            crossed |= self.is_nested_scope(id) && !allowed.contains(&id);
            let Some(next) = self.lookup_member(id, part, Access::Inside) else {
                return false;
            };
            id = next;
        }
        for seg in &name.chain {
            let mut parts = seg.split("::");
            let Some(head) = parts.next() else {
                return false;
            };
            let Some(mut cur) = self.lookup_member(id, head, Access::Inherit) else {
                return false;
            };
            for p in parts {
                crossed |= self.is_nested_scope(cur) && !allowed.contains(&cur);
                let Some(next) = self.lookup_member(cur, p, Access::Inside) else {
                    return false;
                };
                cur = next;
            }
            id = cur;
        }
        crossed && !self.is_enum_value(id) && !self.is_variant(id) && !self.is_definition(id)
    }

    /// Whether the parser could not finish the element of a scope, or an
    /// element that owns it.
    #[must_use]
    pub fn syntax_poisoned(&self, id: usize) -> bool {
        self.scopes.get(id).is_some_and(|s| s.poisoned)
    }

    /// Whether the meaning of a scope is unknown because of an earlier
    /// fault: the parser could not finish it or an owner, or it, or a base
    /// of it at any depth, has a typing or specialization that resolves to
    /// nothing or is itself unfinished. A fault that depends on such a
    /// scope is not reported: the earlier fault is the root cause.
    #[must_use]
    pub fn poisoned(&self, id: usize) -> bool {
        let mut seen = HashSet::new();
        let mut stack = vec![id];
        while let Some(x) = stack.pop() {
            if !seen.insert(x) {
                continue;
            }
            let Some(s) = self.scopes.get(x) else {
                continue;
            };
            if s.poisoned {
                return true;
            }
            let from = s.parent.or(Some(x));
            if s.typings
                .iter()
                .chain(s.specializations.iter())
                .any(|t| !self.resolves(from, t))
            {
                return true;
            }
            stack.extend(self.base_scopes(x));
        }
        false
    }

    /// Whether a plain name looked up from a scope may be one an earlier
    /// fault took away: a scope on the way out is poisoned, so the name may
    /// be inherited from an unknown type, or a skipped token run in one of
    /// them may have declared it.
    fn name_lost_from(&self, from: Option<usize>, name: &str) -> bool {
        let mut s = from;
        while let Some(id) = s {
            if self.poisoned(id) || self.scopes.get(id).is_some_and(|x| x.lost.contains(name)) {
                return true;
            }
            s = self.parent_of(id);
        }
        false
    }

    fn is_definition(&self, id: usize) -> bool {
        matches!(
            self.scopes.get(id).map(|s| &s.kind),
            Some(Kind::Definition(_))
        )
    }

    /// A usage or a definition: a scope whose members are features of it.
    fn is_nested_scope(&self, id: usize) -> bool {
        matches!(
            self.scopes.get(id).map(|s| &s.kind),
            Some(Kind::Usage(_) | Kind::Definition(_))
        )
    }

    fn is_variant(&self, id: usize) -> bool {
        self.scopes.get(id).is_some_and(|s| s.is_variant)
    }

    /// A member of an `enum def`, or of an `enum` usage with its own values.
    fn is_enum_value(&self, id: usize) -> bool {
        self.scopes
            .get(id)
            .and_then(|s| s.parent)
            .and_then(|p| self.scopes.get(p))
            .is_some_and(|p| matches!(&p.kind, Kind::Definition(k) | Kind::Usage(k) if k == "enum"))
    }

    /// Whether a redefinition or subsetting target names a feature other
    /// than the element itself. An unnamed redefinition carries the name it
    /// redefines, so a hit on the element is not a hit: the inherited member
    /// of the owner is looked for past it.
    pub fn redefinition_resolves(
        &self,
        scope: Option<usize>,
        own: Option<usize>,
        unnamed: bool,
        name: &QName,
    ) -> bool {
        let hit = self
            .feature(own.or(scope), name)
            .or_else(|| self.feature(scope, name));
        match (hit, own) {
            // A named element may name itself: the name resolves.
            (Some(h), Some(id)) if h != id || !unnamed => return true,
            (Some(_), None) => return true,
            _ => {}
        }
        // An unnamed redefinition carries the name it redefines, so the hit
        // above was the element itself. The target is an inherited member
        // of the owner, or of the prefix: look in every base, since a
        // feature redefined in one base is absent from another.
        if let (Some(sc), Some(id)) = (scope, own) {
            if name.chain.is_empty() {
                let last = name.last().to_string();
                let prefix_scope = match name.parts.len() {
                    0 => None,
                    1 => Some(sc),
                    n => {
                        let q = QName {
                            parts: name
                                .parts
                                .get(..n.saturating_sub(1))
                                .unwrap_or_default()
                                .to_vec(),
                            chain: Vec::new(),
                            span: name.span,
                        };
                        self.resolve(own.or(scope), &q)
                    }
                };
                if let Some(p) = prefix_scope {
                    let mut seen = HashSet::new();
                    let mut stack = self.base_scopes(p);
                    while let Some(b) = stack.pop() {
                        if !seen.insert(b) {
                            continue;
                        }
                        if let Some(h) = self.lookup_member(b, &last, Access::Inherit) {
                            if h != id {
                                return true;
                            }
                        }
                        stack.extend(self.base_scopes(b));
                    }
                }
            }
            if self
                .resolve_excluding(sc, name, id)
                .is_some_and(|h| h != id)
            {
                return true;
            }
        }
        self.standard_not_loaded(name)
    }

    /// Whether a statement target names a usage: `satisfy R by p` names a
    /// requirement usage, never a definition.
    pub fn target_resolves(&self, from: Option<usize>, name: &QName) -> bool {
        self.feature(from, name)
            .is_some_and(|id| self.is_feature(id))
            || self.standard_not_loaded(name)
    }

    /// As `target_resolves`, never through the scope `exclude`.
    pub fn target_resolves_excluding(
        &self,
        from: Option<usize>,
        name: &QName,
        exclude: usize,
    ) -> bool {
        let Some(from) = from else {
            return self.target_resolves(None, name);
        };
        self.resolve_excluding(from, name, exclude)
            .is_some_and(|id| self.is_feature(id))
            || self.standard_not_loaded(name)
    }

    /// Whether a scope is a feature: a usage, never a definition or package.
    fn is_feature(&self, id: usize) -> bool {
        self.scopes
            .get(id)
            .is_some_and(|s| matches!(s.kind, Kind::Usage(_)))
    }

    /// As `feature_resolves`, never through the scope `exclude`. A
    /// `perform nope;` is itself a member named `nope`: the target is looked
    /// up past it.
    pub fn feature_resolves_excluding(
        &self,
        from: Option<usize>,
        name: &QName,
        exclude: usize,
    ) -> bool {
        let Some(from) = from else {
            return self.feature_resolves(None, name);
        };
        self.resolve_excluding(from, name, exclude).is_some() || self.standard_not_loaded(name)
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
            self.resolve(s.parent.or(Some(def)), q).is_some_and(|d| {
                d != def && self.specializes_depth(d, target, depth.saturating_add(1))
            })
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
            if let Some(hit) = self.lookup_member(id, first, Access::Inside) {
                return self.descend(Some(scope), hit, rest);
            }
            s = self.scopes.get(id).and_then(|x| x.parent);
        }
        self.under_root(Some(scope), first, rest)
    }

    /// A member of a scope by name: owned, then inherited through typing
    /// and specialization, then imported. The pilot's order, KerML 7.3.2.1:
    /// an inherited membership hides an imported one of the same name.
    /// `access` says which members and imports count.
    fn lookup_member(&self, id: usize, name: &str, access: Access) -> Option<usize> {
        let key = (id, name.to_string(), access);
        if let Some(&hit) = self.memo.borrow().get(&key) {
            return hit;
        }
        if let Some(&hit) = self.scratch.borrow().get(&key) {
            return hit;
        }
        if let Some(&at) = self.active.borrow().get(&key) {
            self.cut(at);
            return None;
        }
        let frame = self.enter();
        self.active.borrow_mut().insert(key.clone(), frame.0);
        let hit = self.lookup_member_uncached(id, name, access);
        self.active.borrow_mut().remove(&key);
        if self.leave(frame) {
            self.memo.borrow_mut().insert(key, hit);
        } else {
            self.scratch.borrow_mut().insert(key, hit);
        }
        hit
    }

    fn lookup_member_uncached(&self, id: usize, name: &str, access: Access) -> Option<usize> {
        let scope = self.scopes.get(id)?;
        if let Some(&m) = scope.members.get(name) {
            if self.visible(m, access) {
                return Some(m);
            }
        }
        if let Some(m) = self.lookup_inherited(id, name, access) {
            return Some(m);
        }
        self.lookup_imports(id, name, access)
    }

    /// A member a scope inherits: from the table of its bases, else through
    /// the imports of a base. A private member of a base is never
    /// inherited, and from outside only a public one is visible.
    fn lookup_inherited(&self, id: usize, name: &str, access: Access) -> Option<usize> {
        let inherited = self.inherited(id);
        if let Some(&m) = inherited.names.get(name) {
            if self.visible(m, access) {
                return Some(m);
            }
        }
        for &s in &inherited.importers {
            if let Some(m) = self.lookup_imports(s, name, Access::Inherit) {
                if self.visible(m, access) {
                    return Some(m);
                }
            }
        }
        None
    }

    /// A member the imports of a scope bring. From outside, a private or
    /// protected import does not count. A `*` or `**` import sees the public
    /// members of its target, every member with `import all` or when the
    /// importing scope sits inside the target.
    fn lookup_imports(&self, id: usize, name: &str, access: Access) -> Option<usize> {
        let scope = self.scopes.get(id)?;
        let mut first: Option<usize> = None;
        for imp in &scope.imports {
            let Some(hit) = self.import_hit(id, imp, name, access) else {
                continue;
            };
            match first {
                None => first = Some(hit),
                Some(f) if f != hit => {
                    self.ambiguous
                        .borrow_mut()
                        .entry((id, name.to_string()))
                        .or_insert((f, hit));
                    break;
                }
                Some(_) => {}
            }
        }
        first
    }

    /// The member one import of a scope brings under a name, if any.
    fn import_hit(&self, id: usize, imp: &Import, name: &str, access: Access) -> Option<usize> {
        if access != Access::Inside && !imp.public {
            return None;
        }
        if let Some(alias) = imp.scope.strip_prefix("alias:") {
            if alias == name {
                if let Some(h) = self.lookup_from(id, &imp.target, 1) {
                    return Some(h);
                }
            }
            return None;
        }
        match imp.scope.as_str() {
            "" => {
                // A miss here is not the end: `import Real;` before
                // `import ScalarValues::*;` still finds `Real`.
                if imp.target.last().map(String::as_str) == Some(name) {
                    if let Some(h) = self.lookup_from(id, &imp.target, 1) {
                        return Some(h);
                    }
                }
                // `import SI::volt;` brings `V`, its short name.
                if let Some(t) = self.lookup_from(id, &imp.target, 1) {
                    let by_short = self
                        .scopes
                        .get(t)
                        .and_then(|ts| ts.parent)
                        .and_then(|p| self.scopes.get(p))
                        .is_some_and(|ps| ps.members.get(name) == Some(&t));
                    if by_short {
                        return Some(t);
                    }
                }
            }
            "*" => {
                for t in self.import_targets(id, &imp.target) {
                    let through = if imp.all || self.encloses(t, Some(id)) {
                        Access::Inside
                    } else {
                        Access::Outside
                    };
                    if let Some(m) = self.lookup_member(t, name, through) {
                        return Some(m);
                    }
                }
            }
            "**" => {
                for t in self.import_targets(id, &imp.target) {
                    // KerML 7.2.5.4: `import P::**` imports `P` itself,
                    // then its members at every depth.
                    if imp.target.last().map(String::as_str) == Some(name) {
                        return Some(t);
                    }
                    let through = if imp.all || self.encloses(t, Some(id)) {
                        Access::Inside
                    } else {
                        Access::Outside
                    };
                    if let Some(m) = self.find_recursive(t, name, through, 0) {
                        return Some(m);
                    }
                }
            }
            _ => {}
        }
        None
    }

    /// The two elements a plain name reaches through two imports of the
    /// scope that answers it, when the name is ambiguous there. The walk
    /// is the lookup's: the first scope up the chain that holds the name.
    pub fn ambiguity(&self, from: Option<usize>, name: &QName) -> Option<(usize, usize)> {
        let first = name.parts.first()?;
        let mut s = from;
        while let Some(id) = s {
            if self.lookup_member(id, first, Access::Inside).is_some() {
                return self.ambiguous.borrow().get(&(id, first.clone())).copied();
            }
            s = self.scopes.get(id).and_then(|x| x.parent);
        }
        None
    }

    /// The inherited table of a scope, built once. The bases come first
    /// base first, each with its own visible members before what it
    /// inherits. A scope that adds nothing to the table of its first base
    /// shares that table, so a chain of ten thousand specializations holds
    /// one.
    fn inherited(&self, id: usize) -> Rc<Inherited> {
        if let Some(v) = self.inherited_memo.borrow().get(&id) {
            return Rc::clone(v);
        }
        if let Some(v) = self.inherited_scratch.borrow().get(&id) {
            return Rc::clone(v);
        }
        if let Some(&at) = self.inherited_active.borrow().get(&id) {
            self.cut(at);
            return Rc::new(Inherited::default());
        }
        let frame = self.enter();
        self.inherited_active.borrow_mut().insert(id, frame.0);
        let out = self.inherited_uncached(id);
        self.inherited_active.borrow_mut().remove(&id);
        if self.leave(frame) {
            self.inherited_memo.borrow_mut().insert(id, Rc::clone(&out));
        } else {
            self.inherited_scratch
                .borrow_mut()
                .insert(id, Rc::clone(&out));
        }
        out
    }

    fn inherited_uncached(&self, id: usize) -> Rc<Inherited> {
        let mut out = Inherited::default();
        let mut first: Option<Rc<Inherited>> = None;
        let mut first_adds = false;
        for (k, t) in self.base_scopes(id).into_iter().enumerate() {
            let Some(ts) = self.scopes.get(t) else {
                continue;
            };
            let mut adds = false;
            for (n, &m) in &ts.members {
                if self.visible(m, Access::Inherit) && !out.names.contains_key(n) {
                    out.names.insert(n.clone(), m);
                    adds = true;
                }
            }
            if !ts.imports.is_empty() && !out.importers.contains(&t) {
                out.importers.push(t);
                adds = true;
            }
            let inner = self.inherited(t);
            for (n, &m) in &inner.names {
                if !out.names.contains_key(n) {
                    out.names.insert(n.clone(), m);
                }
            }
            for &s in &inner.importers {
                if !out.importers.contains(&s) {
                    out.importers.push(s);
                }
            }
            if k == 0 {
                first = Some(inner);
                first_adds = adds;
            }
        }
        match first {
            Some(f)
                if !first_adds
                    && out.names.len() == f.names.len()
                    && out.importers.len() == f.importers.len() =>
            {
                f
            }
            _ => Rc::new(out),
        }
    }

    /// Open a memoized frame: its depth, and the low mark of the frame
    /// that opened it.
    fn enter(&self) -> (usize, usize) {
        let depth = self.depth.get();
        self.depth.set(depth.saturating_add(1));
        (depth, self.low.replace(usize::MAX))
    }

    /// A lookup met a frame still open at `depth`: every frame above it is
    /// on a cycle and its result may be short.
    fn cut(&self, depth: usize) {
        self.low.set(self.low.get().min(depth));
    }

    /// Close a frame. True when its result is complete: no cut under it
    /// reached a frame below it, so it is the root of any cycle it met and
    /// may be memoized. A short result is kept in the scratch maps until
    /// the outermost frame closes.
    fn leave(&self, frame: (usize, usize)) -> bool {
        let (depth, saved_low) = frame;
        let low = self.low.get();
        self.low.set(saved_low.min(low));
        self.depth.set(depth);
        if depth == 0 {
            self.scratch.borrow_mut().clear();
            self.bases_scratch.borrow_mut().clear();
            self.inherited_scratch.borrow_mut().clear();
        }
        low >= depth
    }

    /// The scopes a scope inherits from: what it specializes, subsets or
    /// redefines, then its typings, then the implicit bases of its kind. A
    /// subsetted usage comes first because its redefinitions shadow the
    /// members of the type. `part :>> engine` redefines the `engine` the
    /// parent inherits or sees from outside, not itself: such a reference is
    /// resolved past the parent's own members.
    fn base_scopes(&self, id: usize) -> Vec<usize> {
        if let Some(v) = self.bases_memo.borrow().get(&id) {
            return v.clone();
        }
        if let Some(v) = self.bases_scratch.borrow().get(&id) {
            return v.clone();
        }
        if let Some(&at) = self.bases_active.borrow().get(&id) {
            self.cut(at);
            return Vec::new();
        }
        let frame = self.enter();
        self.bases_active.borrow_mut().insert(id, frame.0);
        let out = self.base_scopes_uncached(id);
        self.bases_active.borrow_mut().remove(&id);
        if self.leave(frame) {
            self.bases_memo.borrow_mut().insert(id, out.clone());
        } else {
            self.bases_scratch.borrow_mut().insert(id, out.clone());
        }
        out
    }

    fn base_scopes_uncached(&self, id: usize) -> Vec<usize> {
        let Some(scope) = self.scopes.get(id) else {
            return Vec::new();
        };
        let from = scope.parent.or(Some(id));
        let mut out = Vec::new();
        for q in scope.specializations.iter().chain(scope.typings.iter()) {
            let mut t = self.feature(from, q);
            if t == Some(id) {
                t = scope.parent.and_then(|p| self.resolve_excluding(p, q, id));
            }
            if let Some(t) = t {
                if t != id && !out.contains(&t) {
                    out.push(t);
                }
                // `#tag x` where `tag` is semantic metadata with a
                // `baseType`: `x` subsets that feature.
                if let Some(b) = self.semantic_base(t) {
                    if b != id && !out.contains(&b) {
                        out.push(b);
                    }
                }
            }
        }
        // A usage named as a member its parent inherits redefines that
        // member: `out item image;` in `action focus : Focus` is
        // `Focus::image`.
        if let (Some(name), Some(parent)) = (scope.path.last(), scope.parent) {
            if !name.starts_with('#') {
                if let Some(h) = self.lookup_inherited(parent, name, Access::Inside) {
                    if h != id && !out.contains(&h) {
                        out.push(h);
                    }
                }
            }
        }
        // A case has one `objective` and one `subject`: an `objective` or
        // `subject` usage redefines the one its parent inherits, whatever
        // its name.
        if let (Kind::Usage(k), Some(parent)) = (&scope.kind, scope.parent) {
            if matches!(k.as_str(), "objective" | "subject") {
                let mut seen = HashSet::new();
                for b in self.base_scopes(parent) {
                    for h in self.members_of_kind(b, k, &mut seen) {
                        if h != id && !out.contains(&h) {
                            out.push(h);
                        }
                    }
                }
            }
        }
        for t in self.implicit_base_ids(id) {
            if t != id && !out.contains(&t) {
                out.push(t);
            }
        }
        out
    }

    /// The members of a scope, and of its bases, whose usage kind is `kind`.
    fn members_of_kind(&self, id: usize, kind: &str, seen: &mut HashSet<usize>) -> Vec<usize> {
        if !seen.insert(id) {
            return Vec::new();
        }
        let mut out = Vec::new();
        if let Some(s) = self.scopes.get(id) {
            let mut ids: Vec<usize> = s.members.values().copied().collect();
            ids.sort_unstable();
            for m in ids {
                if self
                    .scopes
                    .get(m)
                    .is_some_and(|ms| matches!(&ms.kind, Kind::Usage(k) if k == kind))
                {
                    out.push(m);
                }
            }
        }
        for b in self.base_scopes(id) {
            out.extend(self.members_of_kind(b, kind, seen));
        }
        out
    }

    /// The feature a metadata definition's `baseType` names, resolved from
    /// the definition's own scope. Inherited from the definition's bases
    /// when it has none of its own.
    fn semantic_base(&self, t: usize) -> Option<usize> {
        let s = self.scopes.get(t)?;
        if !matches!(&s.kind, Kind::Definition(k) if k == "metadata") {
            return None;
        }
        if let Some(q) = &s.base_type {
            return self.feature(Some(t), q);
        }
        for b in self.base_scopes(t) {
            if let Some(h) = self.semantic_base(b) {
                return Some(h);
            }
        }
        None
    }

    /// The scopes of the implicit bases of a scope that are loaded.
    fn implicit_base_ids(&self, id: usize) -> Vec<usize> {
        let Some(scope) = self.scopes.get(id) else {
            return Vec::new();
        };
        implicit_bases(&scope.kind, scope.shorthand.as_deref())
            .into_iter()
            .filter_map(|base| {
                let parts: Vec<String> = base.split("::").map(str::to_string).collect();
                self.under_root(
                    None,
                    parts.first().map_or("", String::as_str),
                    parts.get(1..).unwrap_or(&[]),
                )
            })
            .collect()
    }

    /// The scopes an import target names, once per import. A root name
    /// that two files declare names both.
    fn import_targets(&self, from: usize, target: &[String]) -> Vec<usize> {
        let key = (from, target.to_vec());
        if let Some(v) = self.targets_memo.borrow().get(&key) {
            return v.clone();
        }
        let frame = self.enter();
        let mut out = Vec::new();
        if let Some(t) = self.lookup_from(from, target, 1) {
            out.push(t);
        }
        if let [first] = target {
            if let Some(roots) = self.roots.get(first) {
                for &r in roots {
                    if !out.contains(&r) {
                        out.push(r);
                    }
                }
            }
        }
        if self.leave(frame) {
            self.targets_memo.borrow_mut().insert(key, out.clone());
        }
        out
    }

    /// Resolve a feature path from a scope, never to `exclude`: the scope's
    /// inherited members count, and then the enclosing scopes.
    fn resolve_excluding(&self, from: usize, q: &QName, exclude: usize) -> Option<usize> {
        let first = q.parts.first()?;
        let rest = q.parts.get(1..).unwrap_or(&[]);
        let mut s = Some(from);
        let mut hit = None;
        while let Some(id) = s {
            match self.lookup_member(id, first, Access::Inside) {
                Some(h) if h != exclude => {
                    hit = Some(h);
                    break;
                }
                _ => {}
            }
            if let Some(h) = self.lookup_inherited(id, first, Access::Inside) {
                if h != exclude {
                    hit = Some(h);
                    break;
                }
            }
            s = self.scopes.get(id).and_then(|x| x.parent);
        }
        let mut id = match hit {
            Some(h) => self.descend(Some(from), h, rest)?,
            None => self.under_root(Some(from), first, rest)?,
        };
        for seg in &q.chain {
            id = self.owned_or_inherited(id, seg)?;
        }
        Some(id)
    }

    /// A member of a scope or of a member of it at any depth, through the
    /// members `access` lets a `**` import see.
    fn find_recursive(&self, id: usize, name: &str, access: Access, depth: usize) -> Option<usize> {
        if depth > 64 {
            return None;
        }
        let scope = self.scopes.get(id)?;
        if let Some(m) = self.lookup_member(id, name, access) {
            return Some(m);
        }
        for &m in scope.members.values() {
            if !self.visible(m, access) {
                continue;
            }
            if let Some(hit) = self.find_recursive(m, name, access, depth.saturating_add(1)) {
                return Some(hit);
            }
        }
        None
    }

    /// Follow a qualified name through its segments. A segment written
    /// inside the namespace it names sees every member, one written outside
    /// sees the public members only.
    fn descend(&self, origin: Option<usize>, mut id: usize, rest: &[String]) -> Option<usize> {
        for part in rest {
            let access = if self.encloses(id, origin) {
                Access::Inside
            } else {
                Access::Outside
            };
            id = self.lookup_member(id, part, access)?;
        }
        Some(id)
    }

    /// A member of a scope by name whatever its visibility: owned, inherited
    /// from a base at any depth, or brought by a `*` or `**` import. For the
    /// note that says why a name is not visible.
    fn any_member(&self, id: usize, name: &str, seen: &mut HashSet<usize>) -> Option<usize> {
        if !seen.insert(id) {
            return None;
        }
        let scope = self.scopes.get(id)?;
        if let Some(&m) = scope.members.get(name) {
            return Some(m);
        }
        for b in self.base_scopes(id) {
            if let Some(m) = self.any_member(b, name, seen) {
                return Some(m);
            }
        }
        for imp in &scope.imports {
            if !matches!(imp.scope.as_str(), "*" | "**") {
                continue;
            }
            for t in self.import_targets(id, &imp.target) {
                if let Some(m) = self.any_member(t, name, seen) {
                    return Some(m);
                }
            }
        }
        None
    }

    /// The hidden element a name would reach if visibility did not apply:
    /// a member of the prefix, or of a scope that encloses the reference,
    /// whose visibility word keeps it out of reach. With the word.
    fn hidden(&self, from: Option<usize>, name: &QName) -> Option<(usize, Visibility)> {
        let (owner, last) = match name.parts.as_slice() {
            [] => return None,
            [single] => (None, single),
            [prefix @ .., last] => {
                let q = QName {
                    parts: prefix.to_vec(),
                    chain: Vec::new(),
                    span: name.span,
                };
                (Some(self.resolve(from, &q)?), last)
            }
        };
        let mut seen = HashSet::new();
        let hit = match owner {
            Some(o) => self.any_member(o, last, &mut seen),
            None => {
                let mut s = from;
                let mut hit = None;
                while let Some(id) = s {
                    hit = self.any_member(id, last, &mut seen);
                    if hit.is_some() {
                        break;
                    }
                    s = self.parent_of(id);
                }
                hit
            }
        }?;
        let vis = self.scopes.get(hit)?.visibility;
        (vis != Visibility::Public).then_some((hit, vis))
    }

    /// Where a scope is declared: the path of its file and its span.
    fn declared_at(&self, id: usize) -> Option<(String, Span)> {
        let s = self.scopes.get(id)?;
        let path = self.models.get(s.file)?.path.clone();
        Some((path, s.span))
    }
}

/// Visit every element of every model with the scope it sits in and its own
/// scope id, when it has a name.
pub fn visit<'a>(
    ix: &Resolver<'_>,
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
    ix: &Resolver<'_>,
    m: &'a Model,
    el: &'a Element,
    scope: Option<usize>,
    f: &mut dyn FnMut(&'a Model, &'a Element, Option<usize>, Option<usize>),
) {
    let own = ix.id_of_element(el);
    f(m, el, scope, own);
    let inner = own.or(scope);
    for c in &el.members {
        visit_element(ix, m, c, inner, f);
    }
}

/// Resolve every typing, specialization and import reference of every model,
/// every end of a connector, and every name in an expression. A
/// redefinition or subsetting reference is not checked: its target may be
/// inherited, and when the parent is in scope the reference is right by
/// construction.
///
/// ```
/// use scanml::{parse_file, resolve};
///
/// let lib = parse_file("lib.sysml", "library package L { part def P; }")?;
/// let car = parse_file("car.sysml", "package Car { part p : L::P; part q : L::Q; }")?;
/// let faults = resolve::check(&[lib, car]);
/// assert_eq!(faults.len(), 1);
/// assert_eq!(faults[0].code.id(), "N002");
/// # Ok::<(), scanml::parser::ParseError>(())
/// ```
#[must_use]
pub fn check(models: &[Model]) -> Vec<Unresolved> {
    check_scoped(models, models.len())
}

/// As `check_scoped`, with the redefinition and subsetting targets checked
/// too. The gate turns this on by `[names] redefinitions`.
#[must_use]
pub fn check_with_redefinitions(models: &[Model], report: usize) -> Vec<Unresolved> {
    check_names_with(models, report, true, true)
}

/// As `check`, over the first `report` models, with the rest, such as the
/// standard library, loaded for resolution only.
#[must_use]
pub fn check_scoped(models: &[Model], report: usize) -> Vec<Unresolved> {
    check_names(models, report, true)
}

/// As `check_scoped`. With `expressions` false, names inside expressions
/// are not checked.
#[must_use]
pub fn check_names(models: &[Model], report: usize, expressions: bool) -> Vec<Unresolved> {
    check_names_with(models, report, expressions, false)
}

/// As `check_names`. With `redefinitions` true, a redefinition `:>>` or a
/// subsetting `:>` target must name a feature in scope or inherited.
#[must_use]
pub fn check_names_with(
    models: &[Model],
    report: usize,
    expressions: bool,
    redefinitions: bool,
) -> Vec<Unresolved> {
    let ix = Resolver::build(models);
    let mut out = Vec::new();
    let mut misses: Vec<Miss> = Vec::new();
    let reported = models.get(..report).unwrap_or(models);
    for m in reported {
        for r in &m.roots {
            if let Some(n) = &r.name {
                if stdlib::is_standard(n) && r.kind != Kind::LibraryPackage {
                    out.push(Diagnostic::at(
                        Code::RootShadowsStandard,
                        m.path.clone(),
                        r.name_span.unwrap_or(r.span),
                        format!("root package \"{n}\" shadows the standard library package"),
                    ));
                }
            }
        }
    }
    for m in reported {
        for r in &m.roots {
            duplicate_names(&m.path, r, &mut out);
        }
    }
    let mut ambig: Vec<Diagnostic> = Vec::new();
    visit(&ix, reported, &mut |m, el, scope, own| {
        // Inside an element the parser could not finish, every reference
        // is a follow-on of the syntax fault.
        if el.poisoned.is_some() || scope.is_some_and(|s| ix.syntax_poisoned(s)) {
            return;
        }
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
                    | "perform"
                    | "exhibit"
                    | "include"
            ),
            // A statement whose targets are features: the connectors, and
            // the statements that satisfy, verify, allocate, perform,
            // exhibit, include or order a feature.
            Kind::Relationship(k) => matches!(
                k.as_str(),
                "connect"
                    | "bind"
                    | "allocate"
                    | "flow"
                    | "satisfy"
                    | "verify"
                    | "perform"
                    | "exhibit"
                    | "include"
                    | "first"
                    | "then"
                    | "render"
            ),
            _ => false,
        };
        let expose = matches!(&el.kind, Kind::Relationship(k) if k == "expose");
        for r in &el.refs {
            let mut role = MissRole::Name;
            let walk = match r.role {
                RefRole::Target => own.or(scope),
                _ => scope,
            };
            let ok = match r.role {
                RefRole::Import => {
                    role = MissRole::Import;
                    ix.resolves(from, &r.name)
                }
                RefRole::Typing | RefRole::Specialization => ix.resolves(from, &r.name),
                // A redefinition or subsetting names an inherited feature.
                // When the owner is poisoned, its typing or a base failed,
                // every redefinition under it fails with it: that is the
                // earlier fault, so it is not reported again.
                RefRole::Redefinition | RefRole::Subsetting | RefRole::Crossing
                    if redefinitions =>
                {
                    scope.is_some_and(|sc| ix.poisoned(sc))
                        || ix.redefinition_resolves(scope, own, el.name.is_none(), &r.name)
                }
                // `expose P::*` names a namespace or a member.
                RefRole::Target if expose => ix.resolves(from, &r.name),
                // A connector end is a feature path, looked up from the connector's
                // own scope first, then from the enclosing scope.
                RefRole::Target if connector => {
                    // `hit`: the target names a usage. `any`: it names
                    // something, maybe a definition.
                    let (hit, any) = match (&el.kind, own) {
                        // The statement is a member named after its target.
                        (Kind::Relationship(k), Some(id))
                            if matches!(
                                k.as_str(),
                                "perform" | "exhibit" | "include" | "do" | "entry" | "exit"
                            ) =>
                        {
                            (
                                ix.target_resolves_excluding(scope, &r.name, id),
                                ix.feature_resolves_excluding(scope, &r.name, id),
                            )
                        }
                        _ => (
                            ix.target_resolves(own.or(scope), &r.name)
                                || ix.target_resolves(scope, &r.name),
                            ix.feature_resolves(own.or(scope), &r.name)
                                || ix.feature_resolves(scope, &r.name),
                        ),
                    };
                    if !hit && any {
                        role = MissRole::TargetIsDefinition;
                    }
                    let flow_end = matches!(&el.kind, Kind::Usage(k) if k == "flow" || k == "succession flow")
                        || matches!(&el.kind, Kind::Relationship(k) if k == "flow");
                    if hit && flow_end && ix.inaccessible(own.or(scope), &r.name, None) {
                        role = MissRole::Inaccessible;
                        false
                    } else {
                        hit
                    }
                }
                _ => true,
            };
            if !ok {
                misses.push(Miss {
                    from: [own.or(scope), scope],
                    path: m.path.clone(),
                    name: r.name.clone(),
                    role,
                    import_scope: el.import_scope.clone(),
                    walk,
                });
            }
            if ok
                && matches!(
                    r.role,
                    RefRole::Typing | RefRole::Specialization | RefRole::Target
                )
            {
                let start = if matches!(r.role, RefRole::Target) {
                    walk
                } else {
                    from
                };
                if let Some((a, b)) = ix.ambiguity(start, &r.name) {
                    let first = r.name.parts.first().cloned().unwrap_or_default();
                    let mut d = Diagnostic::at(
                        Code::AmbiguousName,
                        m.path.clone(),
                        r.name.span,
                        format!(
                            "\"{}\" names two elements through imports, \"{}\" and \"{}\"",
                            first,
                            ix.path_of(a),
                            ix.path_of(b)
                        ),
                    );
                    for id in [a, b] {
                        if let Some((p, sp)) = ix.declared_at(id) {
                            d = d.note(p, sp, "declared here");
                        }
                    }
                    ambig.push(d);
                }
            }
        }
        // A bare variant must name a usage in scope.
        if redefinitions && is_bare_variant(el) {
            if let Some(n) = &el.name {
                let q = QName {
                    parts: vec![n.clone()],
                    chain: Vec::new(),
                    span: el.name_span.unwrap_or(el.span),
                };
                if !ix.redefinition_resolves(scope, own, true, &q) {
                    misses.push(Miss {
                        from: [own.or(scope), scope],
                        path: m.path.clone(),
                        name: q,
                        role: MissRole::Name,
                        import_scope: String::new(),
                        walk: scope,
                    });
                }
            }
        }
        if !expressions {
            return;
        }
        if let Some(v) = &el.value {
            let mut ex = ExprCheck {
                ix: &ix,
                path: &m.path,
                from: [own.or(scope), scope],
                locals: Vec::new(),
                out: &mut misses,
                in_meta: matches!(&el.kind, Kind::Relationship(k) if k == "filter"),
                invoke: None,
            };
            ex.expr(v);
        }
    });
    let broken: Vec<&Miss> = misses
        .iter()
        .filter(|m| matches!(m.role, MissRole::Import))
        .collect();
    let kept: Vec<&Miss> = misses
        .iter()
        .filter(|m| !follow_on(&ix, m, &broken))
        .collect();
    out.extend(explain(&ix, &kept));
    out.extend(ambig);
    out
}

/// Two declared members of one namespace with one name or short name. A
/// member without a type is a shorthand for an earlier one, `r = f();`
/// after `return r : R;`, and does not count. The pilot warns, this is a
/// fault. The root of a file is not a namespace here: two roots of one
/// name across files are the policy rule `RootNames`.
fn duplicate_names(path: &str, owner: &Element, out: &mut Vec<Diagnostic>) {
    let mut seen: HashMap<&str, &Element> = HashMap::new();
    let owner_name = owner
        .name
        .clone()
        .or_else(|| owner.short_name.clone())
        .unwrap_or_default();
    for el in &owner.members {
        let declared = matches!(
            el.kind,
            Kind::Definition(_) | Kind::Package | Kind::LibraryPackage
        ) || (matches!(el.kind, Kind::Usage(_))
            && el.refs.iter().any(|r| r.role == RefRole::Typing));
        if declared && !owner_name.is_empty() {
            for n in el.name.iter().chain(el.short_name.iter()) {
                match seen.get(n.as_str()) {
                    Some(first) if !std::ptr::eq(*first, el) => {
                        out.push(
                            Diagnostic::at(
                                Code::DuplicateName,
                                path.to_string(),
                                el.name_span.unwrap_or(el.span),
                                format!("\"{n}\" is declared twice in \"{owner_name}\""),
                            )
                            .note(
                                path.to_string(),
                                first.name_span.unwrap_or(first.span),
                                "first declared here",
                            ),
                        );
                    }
                    Some(_) => {}
                    None => {
                        seen.insert(n.as_str(), el);
                    }
                }
            }
        }
        duplicate_names(path, el, out);
    }
}

/// Whether a miss depends on a poisoned node, so an earlier fault is its
/// cause and it is not reported. The longest prefix that resolves is
/// poisoned: `a.sub` where the type of `a` is unknown, `A::E` where `A`
/// did not close. Or the first segment is a plain name that a skipped run
/// declared, that may be inherited from an unknown type, or that a failed
/// import in scope would have supplied.
fn follow_on(ix: &Resolver<'_>, m: &Miss, broken: &[&Miss]) -> bool {
    if !matches!(m.role, MissRole::Name) {
        return false;
    }
    if let Some(id) = longest_prefix_id(ix, m) {
        return ix.poisoned(id);
    }
    let Some(first) = m.name.parts.first() else {
        return false;
    };
    if ix.name_lost_from(m.walk, first) {
        return true;
    }
    // A failed import in scope could have supplied the name, so the miss
    // is its follow-on. Except when a name within two edits is in scope:
    // then the likelier cause is the spelling, and the miss is reported
    // with the similar name as help and the import as a note.
    broken_import_supplies(ix, broken, m, first)
        && near_name(first, ix.names_in_scope(m.from.first().copied().flatten())).is_none()
}

/// The scope of the longest prefix of a name that resolves, when a
/// prefix shorter than the whole name resolves.
fn longest_prefix_id(ix: &Resolver<'_>, m: &Miss) -> Option<usize> {
    let parts = &m.name.parts;
    let chain = &m.name.chain;
    let mut k = parts.len().saturating_sub(1);
    while k >= 1 {
        let q = QName {
            parts: parts.get(..k).unwrap_or_default().to_vec(),
            chain: Vec::new(),
            span: m.name.span,
        };
        if let Some(id) = m.from.iter().find_map(|f| ix.resolve(*f, &q)) {
            return Some(id);
        }
        k = k.saturating_sub(1);
    }
    if chain.is_empty() {
        return None;
    }
    let mut c = chain.len().saturating_sub(1);
    loop {
        let q = QName {
            parts: parts.clone(),
            chain: chain.get(..c).unwrap_or_default().to_vec(),
            span: m.name.span,
        };
        if let Some(id) = m.from.iter().find_map(|f| ix.feature(*f, &q)) {
            return Some(id);
        }
        if c == 0 {
            return None;
        }
        c = c.saturating_sub(1);
    }
}

/// Whether a failed import in the scope of a miss, or in a scope that owns
/// it, would have supplied the name: a wildcard import supplies any name,
/// a plain import supplies its last segment. The namespace the import
/// itself names is not supplied by it: a reference under that namespace
/// is a note on the import fault, see `namespace_faults`.
fn broken_import_supplies(ix: &Resolver<'_>, broken: &[&Miss], m: &Miss, name: &str) -> bool {
    let mut s = m.from.first().copied().flatten();
    while let Some(id) = s {
        if broken.iter().any(|b| {
            b.from.get(1).copied().flatten() == Some(id)
                && b.name.parts.first().is_none_or(|f| f != name)
                && (!b.import_scope.is_empty() || b.name.last() == name)
        }) {
            return true;
        }
        s = ix.parent_of(id);
    }
    false
}

/// Sort the misses by root cause. An import that names nothing is reported
/// once. A namespace no file defines is reported once, with every reference
/// under it as a note. A name whose prefix resolves names the member that
/// is missing. A plain name that nothing declares points at a failed import
/// in its scope, when there is one.
fn explain(ix: &Resolver<'_>, misses: &[&Miss]) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let broken: Vec<&Miss> = misses
        .iter()
        .filter(|m| matches!(m.role, MissRole::Import))
        .copied()
        .collect();
    for b in &broken {
        let mut d = Diagnostic::at(
            Code::UnresolvedImport,
            b.path.clone(),
            b.name.span,
            format!("import \"{}\" names nothing", b.name.text()),
        );
        if let Some((path, span, text)) = hidden_note(ix, b) {
            d = d.note(path, span, text);
        }
        out.push(with_near_name(ix, b, d));
    }
    let mut namespaces: Vec<(String, Vec<&Miss>)> = Vec::new();
    let mut rest: Vec<Diagnostic> = Vec::new();
    for &m in misses {
        match m.role {
            MissRole::Import => {}
            MissRole::Inaccessible => {
                let d = Diagnostic::at(
                    Code::NotAccessible,
                    m.path.clone(),
                    m.name.span,
                    format!(
                        "\"{}\" reaches a nested feature with \"::\", only an enumeration value may be named that way",
                        m.name.text()
                    ),
                );
                let text = "use dot notation to reach the feature through the usage";
                rest.push(match dotted(ix, m) {
                    Some(fixed) => {
                        d.suggest(m.name.span, text, fixed, Applicability::MaybeIncorrect)
                    }
                    None => d.help(m.path.clone(), m.name.span, text),
                });
            }
            MissRole::TargetIsDefinition => rest.push(Diagnostic::at(
                Code::UnresolvedName,
                m.path.clone(),
                m.name.span,
                format!(
                    "\"{}\" names a definition, a statement target must be a usage",
                    m.name.text()
                ),
            )),
            MissRole::Name => match longest_prefix(ix, m) {
                Prefix::None => {
                    let first = m.name.parts.first().cloned().unwrap_or_default();
                    if m.name.parts.len() > 1 {
                        match namespaces.iter_mut().find(|(n, _)| *n == first) {
                            Some((_, v)) => v.push(m),
                            None => namespaces.push((first, vec![m])),
                        }
                    } else {
                        let mut d = Diagnostic::at(
                            Code::UnresolvedName,
                            m.path.clone(),
                            m.name.span,
                            format!("unresolved name \"{}\"", m.name.text()),
                        );
                        if let Some((path, span, text)) = hidden_note(ix, m) {
                            d = d.note(path, span, text);
                        }
                        if let Some(b) = broken_import_in_scope(ix, &broken, m) {
                            d = d.note(
                                b.path.clone(),
                                b.name.span,
                                format!(
                                    "maybe from this import, which names nothing: \"{}\"",
                                    b.name.text()
                                ),
                            );
                        }
                        rest.push(near_in_scope(ix, m, d));
                    }
                }
                Prefix::Some(prefix, missing, id) => {
                    let hidden = hidden_note(ix, m);
                    let visible = if hidden.is_some() { "visible " } else { "" };
                    let mut d = Diagnostic::at(
                        Code::NoSuchMember,
                        m.path.clone(),
                        m.name.span,
                        format!("\"{prefix}\" has no {visible}member \"{missing}\""),
                    );
                    if let Some((path, span, text)) = hidden {
                        d = d.note(path, span, text);
                    }
                    rest.push(near_member(ix, m, d, &prefix, &missing, id));
                }
            },
        }
    }
    namespace_faults(&broken, namespaces, &mut out);
    out.extend(rest);
    out
}

/// The note on a miss whose name a visibility word hides: where the hidden
/// element is declared, and the word. KerML 7.2.5.2.
fn hidden_note(ix: &Resolver<'_>, m: &Miss) -> Option<(String, Span, String)> {
    let from = m.from.first().copied().flatten();
    let (id, vis) = ix.hidden(from, &m.name)?;
    let (path, span) = ix.declared_at(id)?;
    Some((path, span, format!("declared {} here", vis.word())))
}

/// One fault per namespace no file defines, with the count and the first
/// places. A namespace whose import already failed is a note on that
/// fault instead: one cause, one diagnostic.
fn namespace_faults(
    broken: &[&Miss],
    namespaces: Vec<(String, Vec<&Miss>)>,
    out: &mut Vec<Diagnostic>,
) {
    for (ns, items) in namespaces {
        let Some(first) = items.first() else { continue };
        let n = items.len();
        // The import of that namespace already failed: the references
        // under it fail with it, one cause, so they are a note on it.
        if let Some(b) = broken
            .iter()
            .find(|b| b.name.parts.first().is_some_and(|f| *f == ns))
        {
            if let Some(d) = out
                .iter_mut()
                .find(|d| d.code == Code::UnresolvedImport && d.span == Some(b.name.span))
            {
                d.notes.push(crate::diag::Note {
                    path: first.path.clone(),
                    span: Some(first.name.span),
                    text: format!(
                        "{n} reference{} under {ns} fail{} with it, the first is here",
                        if n == 1 { "" } else { "s" },
                        if n == 1 { "s" } else { "" }
                    ),
                });
            }
            continue;
        }
        let mut d = Diagnostic::at(
            Code::UnknownNamespace,
            first.path.clone(),
            first.name.span,
            format!(
                "namespace \"{ns}\" is not defined in any file or library: {n} reference{}",
                if n == 1 { "" } else { "s" }
            ),
        );
        if let Some(b) = broken
            .iter()
            .find(|b| b.name.parts.first().is_some_and(|f| *f == ns))
        {
            d = d.note(
                b.path.clone(),
                b.name.span,
                format!(
                    "imported here, and the import names nothing: \"{}\"",
                    b.name.text()
                ),
            );
        }
        for extra in items.iter().skip(1).take(3) {
            d = d.note(
                extra.path.clone(),
                extra.name.span,
                format!("also here: \"{}\"", extra.name.text()),
            );
        }
        if n > 4 {
            d = d.note_text(format!("and {} more", n.saturating_sub(4)));
        }
        out.push(d);
    }
}

/// The longest prefix of a name that resolves, and the segment after it.
enum Prefix {
    /// Not even the first segment resolves.
    None,
    /// `(prefix as written, the segment that is not its member, the id of
    /// the prefix when it is a model element)`.
    Some(String, String, Option<usize>),
}

fn longest_prefix(ix: &Resolver<'_>, m: &Miss) -> Prefix {
    let parts = &m.name.parts;
    let chain = &m.name.chain;
    // Package path first: A::B::C. Try A::B, then A.
    let mut k = parts.len().saturating_sub(1);
    while k >= 1 {
        let q = QName {
            parts: parts.get(..k).unwrap_or_default().to_vec(),
            chain: Vec::new(),
            span: m.name.span,
        };
        if m.from.iter().any(|f| ix.resolves(*f, &q)) {
            let missing = parts.get(k).cloned().unwrap_or_default();
            let id = m.from.iter().find_map(|f| ix.resolve(*f, &q));
            return Prefix::Some(q.text(), missing, id);
        }
        k = k.saturating_sub(1);
    }
    // The whole path resolves and the chain does not: a.b.c. Try a.b, then a.
    if !chain.is_empty() {
        let mut c = chain.len();
        loop {
            let q = QName {
                parts: parts.clone(),
                chain: chain.get(..c).unwrap_or_default().to_vec(),
                span: m.name.span,
            };
            if m.from.iter().any(|f| ix.feature_resolves(*f, &q)) {
                let missing = chain.get(c).cloned().unwrap_or_default();
                let id = m.from.iter().find_map(|f| ix.feature(*f, &q));
                return Prefix::Some(q.text(), missing, id);
            }
            if c == 0 {
                break;
            }
            c = c.saturating_sub(1);
        }
    }
    Prefix::None
}

/// A failed import in the scope of a miss, or in a scope that owns it.
fn broken_import_in_scope<'a>(
    ix: &Resolver<'_>,
    broken: &[&'a Miss],
    m: &Miss,
) -> Option<&'a Miss> {
    let mut s = m.from.first().copied().flatten();
    while let Some(id) = s {
        if let Some(b) = broken
            .iter()
            .find(|b| b.from.get(1).copied().flatten() == Some(id))
        {
            return Some(b);
        }
        s = ix.parent_of(id);
    }
    None
}

/// The near-name help for a miss, by where it fails: a plain name against
/// the names in scope, a member against the members of its prefix.
fn with_near_name(ix: &Resolver<'_>, m: &Miss, d: Diagnostic) -> Diagnostic {
    match longest_prefix(ix, m) {
        Prefix::None => near_in_scope(ix, m, d),
        Prefix::Some(prefix, missing, id) => near_member(ix, m, d, &prefix, &missing, id),
    }
}

/// A help that names a similar name in scope, when there is one.
fn near_in_scope(ix: &Resolver<'_>, m: &Miss, d: Diagnostic) -> Diagnostic {
    let Some(first) = m.name.parts.first() else {
        return d;
    };
    let from = m.from.first().copied().flatten();
    let Some(near) = near_name(first, ix.names_in_scope(from)) else {
        return d;
    };
    let mut parts = m.name.parts.clone();
    if let Some(f) = parts.first_mut() {
        f.clone_from(&near);
    }
    let fixed = QName {
        parts,
        chain: m.name.chain.clone(),
        span: m.name.span,
    }
    .text();
    d.suggest(
        m.name.span,
        format!("a similar name is in scope: {near}"),
        fixed,
        Applicability::MaybeIncorrect,
    )
}

/// A help that names a similar member of the prefix, when there is one.
fn near_member(
    ix: &Resolver<'_>,
    m: &Miss,
    d: Diagnostic,
    prefix: &str,
    missing: &str,
    id: Option<usize>,
) -> Diagnostic {
    let Some(id) = id else {
        return d;
    };
    let Some(near) = near_name(missing, ix.member_names(id)) else {
        return d;
    };
    // The text as written is the prefix, a separator, the missing segment
    // and the rest. The fix swaps the segment.
    let written = m.name.text();
    let Some(tail) = written.get(prefix.len()..) else {
        return d;
    };
    let sep = if tail.starts_with("::") { "::" } else { "." };
    let rest = tail
        .get(sep.len().saturating_add(missing.len())..)
        .unwrap_or_default();
    d.suggest(
        m.name.span,
        format!("a similar member of {prefix} exists: {near}"),
        format!("{prefix}{sep}{near}{rest}"),
        Applicability::MaybeIncorrect,
    )
}

/// The dotted form of a name that reaches a feature with `::` through a
/// usage: the first prefix that names a feature, then `.` segments.
fn dotted(ix: &Resolver<'_>, m: &Miss) -> Option<String> {
    let parts = &m.name.parts;
    for k in 1..parts.len() {
        let q = QName {
            parts: parts.get(..k)?.to_vec(),
            chain: Vec::new(),
            span: m.name.span,
        };
        let Some(id) = m.from.iter().find_map(|f| ix.resolve(*f, &q)) else {
            continue;
        };
        if !ix.is_feature(id) {
            continue;
        }
        let mut fixed = q.text();
        for seg in parts.get(k..)?.iter().chain(m.name.chain.iter()) {
            fixed.push('.');
            fixed.push_str(seg);
        }
        return Some(fixed);
    }
    None
}

/// A name within two edits of the missed one, the closest first, then the
/// first by name. Case counts as an edit. A short name is near too much:
/// the distance must be under half the length of the miss.
fn near_name(missed: &str, candidates: impl IntoIterator<Item = String>) -> Option<String> {
    let len = missed.chars().count();
    let mut best: Option<(usize, String)> = None;
    for c in candidates {
        if c == missed || c.is_empty() {
            continue;
        }
        let d = edit_distance(missed, &c);
        if d > 2 || d.saturating_mul(2) >= len {
            continue;
        }
        let better = match &best {
            None => true,
            Some((bd, bn)) => d < *bd || (d == *bd && c < *bn),
        };
        if better {
            best = Some((d, c));
        }
    }
    best.map(|(_, n)| n)
}

/// The edit distance of two names: the count of inserts, deletes and
/// replacements of one character that turn one into the other.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i.saturating_add(1)];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            let sub = prev.get(j).copied().unwrap_or(0).saturating_add(cost);
            let del = prev
                .get(j.saturating_add(1))
                .copied()
                .unwrap_or(0)
                .saturating_add(1);
            let ins = cur.last().copied().unwrap_or(0).saturating_add(1);
            cur.push(sub.min(del).min(ins));
        }
        prev = cur;
    }
    prev.last().copied().unwrap_or(0)
}

/// Name checks inside one expression, with the names its bodies declare.
struct ExprCheck<'a, 'm> {
    ix: &'a Resolver<'m>,
    path: &'a str,
    from: [Option<usize>; 2],
    locals: Vec<String>,
    out: &'a mut Vec<Miss>,
    /// Inside the operand of `meta`, a metadata access `@X::f`, or a
    /// `filter`: an element reference, not a feature access, so the
    /// accessibility rule does not apply. Pilot v4, corpus Filtering.kerml.
    in_meta: bool,
    /// The type of the enclosing invocation `X(...)`: its features are
    /// accessible from the arguments. Pilot n1.
    invoke: Option<usize>,
}

impl ExprCheck<'_, '_> {
    fn name(&mut self, q: &QName) {
        if let [first] = q.parts.as_slice() {
            if self.locals.iter().any(|l| l == first) {
                return;
            }
        }
        let ok = self.from.iter().any(|f| self.ix.feature_resolves(*f, q));
        if ok
            && !self.in_meta
            && self
                .from
                .iter()
                .any(|f| self.ix.inaccessible(*f, q, self.invoke))
        {
            self.out.push(Miss {
                from: self.from,
                path: self.path.to_string(),
                name: q.clone(),
                role: MissRole::Inaccessible,
                import_scope: String::new(),
                walk: self.from.first().copied().flatten(),
            });
            return;
        }
        if !ok {
            self.out.push(Miss {
                from: self.from,
                path: self.path.to_string(),
                name: q.clone(),
                role: MissRole::Name,
                import_scope: String::new(),
                walk: self.from.first().copied().flatten(),
            });
        }
    }

    fn args(&mut self, args: &[Arg]) {
        for a in args {
            match a {
                Arg::Positional(e) | Arg::Named(_, e) => self.expr(e),
            }
        }
    }

    fn body(&mut self, b: &Body) {
        let depth = self.locals.len();
        for m in &b.members {
            if let Some(n) = &m.name {
                self.locals.push(n.clone());
            }
            for r in &m.refs {
                if matches!(r.role, RefRole::Typing | RefRole::Specialization) {
                    self.name(&r.name);
                }
            }
            if let Some(v) = &m.value {
                self.expr(v);
            }
        }
        if let Some(r) = &b.result {
            self.expr(r);
        }
        self.locals.truncate(depth);
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Ref(q) | Expr::All(q) => self.name(q),
            Expr::Metadata(q) => {
                let was = self.in_meta;
                self.in_meta = true;
                self.name(q);
                self.in_meta = was;
            }
            Expr::Classify(op, a, q) => {
                if let Some(a) = a {
                    let was = self.in_meta;
                    self.in_meta = was || op == "meta";
                    self.expr(a);
                    self.in_meta = was;
                }
                self.name(q);
            }
            Expr::Invoke(q, args) | Expr::New(q, args) => {
                self.name(q);
                let was = self.invoke;
                self.invoke = self.from.iter().find_map(|f| self.ix.resolve(*f, q));
                self.args(args);
                self.invoke = was;
            }
            Expr::Arrow(a, f, arg) => {
                self.expr(a);
                self.name(f);
                match arg {
                    ArrowArg::Body(b) => self.body(b),
                    ArrowArg::Function(q) => self.name(q),
                    ArrowArg::Args(args) => self.args(args),
                }
            }
            Expr::Collect(a, b) | Expr::Select(a, b) => {
                self.expr(a);
                self.body(b);
            }
            Expr::Body(b) => self.body(b),
            Expr::Chain(a, _) | Expr::Unary(_, a) => self.expr(a),
            Expr::Binary(_, a, b) | Expr::Index(a, b) | Expr::Bracket(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            Expr::Conditional(a, b, c) => {
                self.expr(a);
                self.expr(b);
                self.expr(c);
            }
            Expr::Sequence(items) => {
                for i in items {
                    self.expr(i);
                }
            }
            Expr::Null
            | Expr::Bool(_)
            | Expr::Int(_)
            | Expr::Real(_)
            | Expr::Str(_)
            | Expr::Infinity => {}
        }
    }
}

/// The root packages the implicit bases live in.
#[must_use]
pub fn implicit_bases_roots() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for kind in ALL_KINDS {
        for def in [true, false] {
            let k = if def {
                Kind::Definition((*kind).to_string())
            } else {
                Kind::Usage((*kind).to_string())
            };
            for base in implicit_bases(&k, None) {
                if let Some(root) = base.split("::").next() {
                    if !out.contains(&root) {
                        out.push(root);
                    }
                }
            }
        }
    }
    for sh in [
        "send",
        "accept",
        "assign",
        "if",
        "while",
        "for",
        "terminate",
    ] {
        for base in implicit_bases(&Kind::Usage("action".into()), Some(sh)) {
            if let Some(root) = base.split("::").next() {
                if !out.contains(&root) {
                    out.push(root);
                }
            }
        }
    }
    out
}

/// Every kind word the implicit base table knows.
const ALL_KINDS: &[&str] = &[
    "part",
    "item",
    "attribute",
    "enum",
    "port",
    "action",
    "perform",
    "merge",
    "decide",
    "join",
    "fork",
    "send",
    "accept",
    "assign",
    "terminate",
    "state",
    "exhibit",
    "transition",
    "occurrence",
    "requirement",
    "concern",
    "constraint",
    "calc",
    "case",
    "analysis",
    "verification",
    "use",
    "include",
    "connection",
    "connect",
    "interface",
    "allocation",
    "allocate",
    "flow",
    "succession",
    "binding",
    "bind",
    "message",
    "metadata",
    "view",
    "viewpoint",
    "rendering",
    "class",
    "struct",
    "classifier",
    "type",
    "namespace",
    "datatype",
    "assoc",
    "behavior",
    "function",
    "predicate",
    "interaction",
    "metaclass",
    "feature",
    "",
    "step",
    "expr",
    "bool",
    "inv",
    "connector",
    "multiplicity",
];

/// The library elements an element of a kind implicitly specializes, by
/// qualified name. From the `SysML` v2 Systems Library and the `KerML`
/// Kernel Semantic Library. An action with a shorthand word, such as
/// `send`, specializes the matching library action.
#[must_use]
pub fn implicit_bases(kind: &Kind, shorthand: Option<&str>) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    if let Some(sh) = shorthand {
        out.extend(match sh {
            "send" => vec!["Actions::SendAction"],
            "accept" => vec!["Actions::AcceptAction"],
            "assign" => vec!["Actions::AssignmentAction"],
            "if" => vec!["Actions::IfThenElseAction", "Actions::IfThenAction"],
            "while" | "loop" | "until" => vec!["Actions::WhileLoopAction"],
            "for" => vec!["Actions::ForLoopAction"],
            "terminate" => vec!["Actions::TerminateAction"],
            _ => vec![],
        });
    }
    let k = match kind {
        Kind::Definition(k) | Kind::Usage(k) | Kind::Relationship(k) => k.as_str(),
        _ => return out,
    };
    let def = matches!(kind, Kind::Definition(_));
    out.extend(match (k, def) {
        ("part", true) => vec!["Parts::Part"],
        ("part", false) => vec!["Parts::parts", "Parts::Part"],
        ("item", true) => vec!["Items::Item"],
        ("item", false) => vec!["Items::items", "Items::Item"],
        ("attribute" | "enum", true) => vec!["Attributes::AttributeValue"],
        ("attribute" | "enum", false) => {
            vec!["Attributes::attributeValues", "Attributes::AttributeValue"]
        }
        ("port", true) => vec!["Ports::Port"],
        ("port", false) => vec!["Ports::ports", "Ports::Port"],
        ("action", true) => vec!["Actions::Action"],
        ("action" | "perform", false) => vec!["Actions::actions", "Actions::Action"],
        ("merge", false) => vec!["Actions::MergeAction"],
        ("decide", false) => vec!["Actions::DecisionAction"],
        ("join", false) => vec!["Actions::JoinAction"],
        ("fork", false) => vec!["Actions::ForkAction"],
        ("send", false) => vec!["Actions::SendAction"],
        ("accept", false) => vec!["Actions::AcceptAction"],
        ("assign", false) => vec!["Actions::AssignmentAction"],
        ("terminate", false) => vec!["Actions::TerminateAction"],
        ("state", true) => vec!["States::StateAction"],
        ("state" | "exhibit", false) => {
            vec!["States::stateActions", "States::StateAction"]
        }
        ("transition", false) => vec!["Actions::transitionActions", "Actions::TransitionAction"],
        ("occurrence", true) => vec!["Occurrences::Occurrence"],
        ("occurrence", false) => vec!["Occurrences::occurrences", "Occurrences::Occurrence"],
        ("requirement", true) => vec!["Requirements::RequirementCheck"],
        ("requirement", false) => vec![
            "Requirements::requirementChecks",
            "Requirements::RequirementCheck",
        ],
        ("concern", true) => vec!["Requirements::ConcernCheck"],
        ("concern", false) => vec!["Requirements::concernChecks", "Requirements::ConcernCheck"],
        ("constraint", true) => vec!["Constraints::ConstraintCheck"],
        ("constraint", false) => vec![
            "Constraints::constraintChecks",
            "Constraints::ConstraintCheck",
        ],
        ("calc", true) => vec!["Calculations::Calculation"],
        ("calc", false) => vec!["Calculations::calculations", "Calculations::Calculation"],
        ("case", true) => vec!["Cases::Case"],
        ("case", false) => vec!["Cases::cases", "Cases::Case"],
        ("analysis", true) => vec!["AnalysisCases::AnalysisCase"],
        ("analysis", false) => vec![
            "AnalysisCases::analysisCases",
            "AnalysisCases::AnalysisCase",
        ],
        ("verification", true) => vec!["VerificationCases::VerificationCase"],
        ("verification", false) => vec![
            "VerificationCases::verificationCases",
            "VerificationCases::VerificationCase",
        ],
        ("use" | "use case", true) => vec!["UseCases::UseCase"],
        ("use" | "use case" | "include", false) => {
            vec!["UseCases::useCases", "UseCases::UseCase"]
        }
        ("connection", true) => vec!["Connections::Connection", "Connections::BinaryConnection"],
        ("connection" | "connect", false) => vec![
            "Connections::connections",
            "Connections::binaryConnections",
            "Connections::Connection",
        ],
        ("interface", true) => vec!["Interfaces::Interface", "Interfaces::BinaryInterface"],
        ("interface", false) => vec![
            "Interfaces::interfaces",
            "Interfaces::binaryInterfaces",
            "Interfaces::Interface",
        ],
        ("allocation", true) => vec!["Allocations::Allocation"],
        ("allocation" | "allocate", false) => {
            vec!["Allocations::allocations", "Allocations::Allocation"]
        }
        ("flow", true) => vec!["Flows::Flow"],
        ("flow", false) => vec!["Flows::flows", "Flows::Flow"],
        ("succession", false) => vec![
            "Occurrences::happensBeforeLinks",
            "Occurrences::HappensBefore",
        ],
        ("binding" | "bind", false) => vec!["Links::selfLinks", "Links::SelfLink"],
        ("message", false) => vec!["Flows::messages", "Flows::Message"],
        ("metadata", true) => vec!["Metadata::MetadataItem"],
        ("metadata", false) => vec!["Metadata::metadataItems", "Metadata::MetadataItem"],
        ("view", true) => vec!["Views::View"],
        ("view", false) => vec!["Views::views", "Views::View"],
        ("viewpoint", true) => vec!["Views::ViewpointCheck"],
        ("viewpoint", false) => vec!["Views::viewpointChecks", "Views::ViewpointCheck"],
        ("rendering", true) => vec!["Views::Rendering"],
        ("rendering", false) => vec!["Views::renderings", "Views::Rendering"],
        // KerML
        ("class" | "struct", true) => vec!["Objects::Object"],
        ("classifier" | "type" | "namespace", true) => vec!["Base::Anything"],
        ("datatype", true) => vec!["Base::DataValue"],
        ("assoc", true) => vec!["Links::Link", "Links::BinaryLink"],
        ("behavior", true) => vec!["Performances::Performance"],
        ("function", true) => vec!["Performances::Evaluation"],
        ("predicate", true) => vec!["Performances::BooleanEvaluation"],
        ("interaction", true) => vec!["Transfers::Transfer"],
        ("metaclass", true) => vec!["Metaobjects::Metaobject"],
        ("feature" | "", false) => vec!["Base::things"],
        ("step", false) => vec!["Performances::performances", "Performances::Performance"],
        ("expr", false) => vec!["Performances::evaluations", "Performances::Evaluation"],
        ("bool" | "inv", false) => vec![
            "Performances::booleanEvaluations",
            "Performances::BooleanEvaluation",
        ],
        ("connector", false) => vec!["Links::links", "Links::Link"],
        ("multiplicity", false) => vec!["Base::naturals"],
        _ => vec![],
    });
    out
}
