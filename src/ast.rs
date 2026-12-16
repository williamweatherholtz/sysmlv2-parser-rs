//! The syntax tree the parser builds. One `Element` per definition, usage,
//! package, import or relationship statement. Expressions are kept as text.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

/// A qualified name as written: `A::B::C`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QName {
    pub parts: Vec<String>,
    pub span: Span,
}

impl QName {
    pub fn text(&self) -> String {
        self.parts.join("::")
    }
    pub fn last(&self) -> &str {
        self.parts.last().map(String::as_str).unwrap_or("")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Package,
    LibraryPackage,
    Import,
    Alias,
    Comment,
    Definition(String),
    Usage(String),
    Relationship(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefRole {
    Typing,
    Specialization,
    Redefinition,
    Subsetting,
    Import,
    Target,
}

#[derive(Debug, Clone)]
pub struct Reference {
    pub role: RefRole,
    pub name: QName,
}

#[derive(Debug, Clone)]
pub struct Element {
    pub kind: Kind,
    pub prefixes: Vec<String>,
    pub name: Option<String>,
    pub span: Span,
    pub refs: Vec<Reference>,
    pub members: Vec<Element>,
    pub has_body: bool,
    /// For `Import`: `*`, `**` or empty.
    pub import_scope: String,
    pub visibility: Option<String>,
}

impl Element {
    pub fn new(kind: Kind, span: Span) -> Self {
        Element {
            kind,
            prefixes: Vec::new(),
            name: None,
            span,
            refs: Vec::new(),
            members: Vec::new(),
            has_body: false,
            import_scope: String::new(),
            visibility: None,
        }
    }

    pub fn is_definition(&self) -> bool {
        matches!(self.kind, Kind::Definition(_))
    }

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

#[derive(Debug, Clone)]
pub struct Model {
    pub path: String,
    pub roots: Vec<Element>,
}
