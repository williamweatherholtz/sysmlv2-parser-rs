//! The syntax tree the parser builds. One `Element` per definition, usage,
//! package, import or relationship statement. A value or an expression
//! statement carries an `Expr`.

use crate::expr::Expr;

/// A position in a file: line and column, both from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Line, from 1.
    pub line: usize,
    /// Column, from 1.
    pub col: usize,
}

/// A qualified name as written: `A::B::C`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QName {
    /// The segments between `::`.
    pub parts: Vec<String>,
    /// The feature chain after the name: the segments between `.`, as in
    /// `vehicle.engine.port`. Empty for a plain name.
    pub chain: Vec<String>,
    /// Where the name starts.
    pub span: Span,
}

impl QName {
    /// The name joined with `::`, then the chain joined with `.`.
    #[must_use]
    pub fn text(&self) -> String {
        let mut s = self.parts.join("::");
        for c in &self.chain {
            s.push('.');
            s.push_str(c);
        }
        s
    }
    /// The last segment.
    pub fn last(&self) -> &str {
        self.parts.last().map_or("", String::as_str)
    }
}

/// What an element is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// `package`.
    Package,
    /// `library package` or `standard library package`.
    LibraryPackage,
    /// `import`.
    Import,
    /// `alias`.
    Alias,
    /// `doc`, `comment`, a bare block comment, `locale`, or `rep`.
    Comment,
    /// A definition. The word is the kind, such as `part` or `requirement`.
    Definition(String),
    /// A usage. The word is the kind, empty for an inferred usage.
    Usage(String),
    /// A keyword statement such as `satisfy` or `connect`, or `expression`.
    Relationship(String),
    /// A run of tokens the recovering parser skipped after a fault, with no
    /// header parsed before the fault. It declares nothing. Its `lost`
    /// names say what the run may have declared.
    Skipped,
}

/// The role a referenced name plays on its element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefRole {
    /// `: T`, `defined by T`, `#T`, `@T`, `~T`.
    Typing,
    /// `:> T` on a definition, `specializes`, `subtype`, `subclassifier`.
    Specialization,
    /// `:>> f`, `redefines`.
    Redefinition,
    /// `:> f` on a usage, `::>`, `subsets`, `references`.
    Subsetting,
    /// The target of `import`.
    Import,
    /// A feature named in a tail, an alias, an `about` or a statement.
    Target,
}

/// A name an element refers to, with its role.
#[derive(Debug, Clone)]
pub struct Reference {
    /// The role.
    pub role: RefRole,
    /// The name as written.
    pub name: QName,
}

/// One node of the tree.
#[derive(Debug, Clone)]
pub struct Element {
    /// What the element is.
    pub kind: Kind,
    /// Prefix words such as `abstract`, `end`, `in`, `#Meta`, `end:name`.
    pub prefixes: Vec<String>,
    /// The declared name, when there is one.
    pub name: Option<String>,
    /// The short name in `<...>`, when written. A second name of the
    /// same element.
    pub short_name: Option<String>,
    /// An action shorthand word after the name, such as `send` in
    /// `action snd send ...`, which types the action by a library action.
    pub shorthand: Option<String>,
    /// Where the element starts.
    pub span: Span,
    /// Every name the element refers to.
    pub refs: Vec<Reference>,
    /// Owned members, in order.
    pub members: Vec<Element>,
    /// Whether a `{ ... }` body was written.
    pub has_body: bool,
    /// For `Import`: `*`, `**` or empty.
    pub import_scope: String,
    /// `public`, `private` or `protected`, when written.
    pub visibility: Option<String>,
    /// The feature value after `=`, `:=` or `default`, or the expression of
    /// an expression statement.
    pub value: Option<Box<Expr>>,
    /// The place of the fault the parser stopped at inside this element,
    /// when it could not finish it. A poisoned element may lack members,
    /// references or a value. The resolver and the checks report nothing
    /// that depends on it, so one fault gives one diagnostic.
    pub poisoned: Option<Span>,
    /// Names the parser skipped past after the fault, each written after a
    /// kind word: declarations the skipped run may have held. A reference
    /// to one of them is not reported.
    pub lost: Vec<String>,
}

impl Element {
    /// An element of `kind` at `span` with nothing else set.
    #[must_use]
    pub fn new(kind: Kind, span: Span) -> Self {
        Element {
            kind,
            prefixes: Vec::new(),
            name: None,
            short_name: None,
            shorthand: None,
            span,
            refs: Vec::new(),
            members: Vec::new(),
            has_body: false,
            import_scope: String::new(),
            visibility: None,
            value: None,
            poisoned: None,
            lost: Vec::new(),
        }
    }

    /// Whether the element is a definition.
    #[must_use]
    pub fn is_definition(&self) -> bool {
        matches!(self.kind, Kind::Definition(_))
    }

    /// Whether the element is a package of either kind.
    #[must_use]
    pub fn is_package(&self) -> bool {
        matches!(self.kind, Kind::Package | Kind::LibraryPackage)
    }

    /// Walk this element and every descendant, depth first.
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Element)) {
        f(self);
        for m in &self.members {
            m.walk(f);
        }
    }
}

/// One parsed file.
#[derive(Debug, Clone)]
pub struct Model {
    /// The path the file was read from, as given.
    pub path: String,
    /// The top-level elements.
    pub roots: Vec<Element>,
}
