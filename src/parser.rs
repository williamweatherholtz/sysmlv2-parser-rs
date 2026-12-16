//! Recursive-descent parser for the SysML v2 textual notation.
//!
//! It covers packages, imports, aliases, comments, definitions, usages with
//! typing, specialization, redefinition, subsetting, multiplicity and values,
//! and the keyword-led relationship statements. Expressions are not parsed:
//! a value or an expression body is consumed as a balanced token run.

use crate::ast::{Element, Kind, Model, QName, RefRole, Reference, Span};
use crate::lexer::{lex, Tok, Token};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub span: Span,
    pub message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.span.line, self.span.col, self.message)
    }
}

type PResult<T> = Result<T, ParseError>;

const VISIBILITY: &[&str] = &["public", "private", "protected"];

const PREFIXES: &[&str] = &[
    "abstract", "variation", "individual", "ref", "in", "out", "inout", "derived", "readonly",
    "end", "nonunique", "ordered", "var", "constant", "portion", "snapshot", "timeslice",
    "event", "subject", "actor", "objective", "return", "require", "assume", "assert",
    "perform", "exhibit", "include", "satisfy", "verify", "allocate", "expose",
];

const DEF_KINDS: &[&str] = &[
    "part", "attribute", "item", "port", "action", "state", "connection", "interface",
    "occurrence", "requirement", "constraint", "concern", "analysis", "verification",
    "allocation", "metadata", "calc", "flow", "enum", "case", "view", "viewpoint", "rendering",
    "use",
];

const USAGE_KINDS: &[&str] = &[
    "part", "attribute", "item", "port", "action", "state", "connection", "interface",
    "occurrence", "requirement", "constraint", "concern", "analysis", "verification",
    "allocation", "metadata", "calc", "flow", "enum", "case", "view", "viewpoint", "rendering",
    "use", "binding", "succession", "message", "transition",
];

/// Statements led by a keyword that names a relationship or a control step.
const RELATIONSHIPS: &[&str] = &[
    "connect", "bind", "flow", "succession", "satisfy", "verify", "allocate", "then", "first",
    "send", "accept", "dependency", "transition", "entry", "exit", "do", "if", "else", "while",
    "for", "loop", "until", "assign", "filter", "default", "stakeholder", "frame", "expose",
    "render", "perform", "exhibit", "include",
    "require", "assume", "assert", "event", "merge", "decide", "join", "fork", "terminate",
    "message",
];

/// Kinds whose body may hold a bare expression.
const EXPRESSION_BODIES: &[&str] = &[
    "constraint", "calc", "requirement", "concern", "verification", "if", "while", "until",
    "assert", "assume", "require", "then", "transition", "do", "entry", "exit",
];

struct Parser {
    toks: Vec<Token>,
    pos: usize,
}

pub fn parse_file(path: &str, src: &str) -> PResult<Model> {
    let toks = lex(src).map_err(|e| ParseError { span: e.span, message: e.message })?;
    let mut p = Parser { toks, pos: 0 };
    let mut roots = Vec::new();
    while !p.at_eof() {
        roots.push(p.member(None)?);
    }
    Ok(Model { path: path.to_string(), roots })
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }
    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i].tok
    }
    fn span(&self) -> Span {
        self.toks[self.pos].span
    }
    fn at_eof(&self) -> bool {
        matches!(self.peek(), Tok::Eof)
    }
    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn is_kw(&self, kw: &str) -> bool {
        matches!(self.peek(), Tok::Ident(s) if s == kw)
    }
    fn is_kw_at(&self, n: usize, kw: &str) -> bool {
        matches!(self.peek_at(n), Tok::Ident(s) if s == kw)
    }
    fn is_punct(&self, p: &str) -> bool {
        matches!(self.peek(), Tok::Punct(q) if *q == p)
    }
    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.is_kw(kw) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn eat_punct(&mut self, p: &str) -> bool {
        if self.is_punct(p) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn expect_punct(&mut self, p: &str) -> PResult<()> {
        if self.eat_punct(p) {
            Ok(())
        } else {
            Err(self.err(format!("expected {p:?}, found {}", self.describe())))
        }
    }
    fn err(&self, message: String) -> ParseError {
        ParseError { span: self.span(), message }
    }
    fn describe(&self) -> String {
        match self.peek() {
            Tok::Ident(s) => format!("{s:?}"),
            Tok::Number(s) => format!("number {s}"),
            Tok::Str(s) => format!("string {s:?}"),
            Tok::Block(_) => "block comment".into(),
            Tok::Punct(p) => format!("{p:?}"),
            Tok::Eof => "end of file".into(),
        }
    }

    fn ident(&mut self) -> PResult<String> {
        match self.peek().clone() {
            Tok::Ident(s) => {
                self.bump();
                Ok(s)
            }
            _ => Err(self.err(format!("expected a name, found {}", self.describe()))),
        }
    }

    fn qname(&mut self) -> PResult<QName> {
        let span = self.span();
        let mut parts = vec![self.ident()?];
        while self.is_punct("::") && matches!(self.peek_at(1), Tok::Ident(_)) {
            self.bump();
            parts.push(self.ident()?);
        }
        Ok(QName { parts, span })
    }

    fn qname_list(&mut self, role: RefRole, el: &mut Element) -> PResult<()> {
        loop {
            let name = self.qname()?;
            el.refs.push(Reference { role: role.clone(), name });
            if !self.eat_punct(",") {
                break;
            }
        }
        Ok(())
    }

    /// One member of a package or of a body. `parent_kind` is the kind word
    /// of the enclosing element, when it has one.
    fn member(&mut self, parent_kind: Option<&str>) -> PResult<Element> {
        let span = self.span();

        if let Tok::Block(_) = self.peek() {
            self.bump();
            return Ok(Element::new(Kind::Comment, span));
        }

        let mut visibility = None;
        if let Tok::Ident(s) = self.peek() {
            if VISIBILITY.contains(&s.as_str()) {
                visibility = Some(s.clone());
                self.bump();
            }
        }

        let mut el = if self.is_kw("package") || (self.is_kw("library") && self.is_kw_at(1, "package")) {
            self.package()?
        } else if self.is_kw("import") {
            self.import()?
        } else if self.is_kw("alias") {
            self.alias()?
        } else if self.is_kw("doc") {
            self.doc()?
        } else if self.is_kw("comment") {
            self.comment()?
        } else if self.is_kw("abstract") && self.is_kw_at(1, "package") {
            self.bump();
            self.package()?
        } else {
            self.feature(parent_kind)?
        };
        el.span = span;
        el.visibility = visibility;
        Ok(el)
    }

    fn package(&mut self) -> PResult<Element> {
        let span = self.span();
        let kind = if self.eat_kw("library") { Kind::LibraryPackage } else { Kind::Package };
        self.bump(); // package
        let mut el = Element::new(kind, span);
        el.name = Some(self.name_with_short()?);
        self.body_or_semicolon(&mut el, Some("package"))?;
        Ok(el)
    }

    fn import(&mut self) -> PResult<Element> {
        let span = self.span();
        self.bump();
        let mut el = Element::new(Kind::Import, span);
        if self.eat_kw("all") {
            el.prefixes.push("all".into());
        }
        let name = self.qname()?;
        if self.eat_punct("::") {
            if self.eat_punct("**") {
                el.import_scope = "**".into();
            } else if self.eat_punct("*") {
                el.import_scope = "*".into();
            } else {
                return Err(self.err("expected \"*\" or \"**\" after \"::\" in import".into()));
            }
        }
        el.refs.push(Reference { role: RefRole::Import, name });
        self.body_or_semicolon(&mut el, Some("import"))?;
        Ok(el)
    }

    fn alias(&mut self) -> PResult<Element> {
        let span = self.span();
        self.bump();
        let mut el = Element::new(Kind::Alias, span);
        el.name = Some(self.name_with_short()?);
        if !self.eat_kw("for") {
            return Err(self.err("expected \"for\" in alias".into()));
        }
        let name = self.qname()?;
        el.refs.push(Reference { role: RefRole::Target, name });
        self.body_or_semicolon(&mut el, Some("alias"))?;
        Ok(el)
    }

    fn doc(&mut self) -> PResult<Element> {
        let span = self.span();
        self.bump();
        let mut el = Element::new(Kind::Comment, span);
        if let Tok::Ident(s) = self.peek() {
            if s != "locale" {
                el.name = Some(self.ident()?);
            }
        }
        if self.eat_kw("locale") {
            self.string()?;
        }
        self.block()?;
        Ok(el)
    }

    fn comment(&mut self) -> PResult<Element> {
        let span = self.span();
        self.bump();
        let mut el = Element::new(Kind::Comment, span);
        if let Tok::Ident(s) = self.peek() {
            if s != "about" && s != "locale" {
                el.name = Some(self.ident()?);
            }
        }
        if self.eat_kw("about") {
            self.qname_list(RefRole::Target, &mut el)?;
        }
        if self.eat_kw("locale") {
            self.string()?;
        }
        self.block()?;
        Ok(el)
    }

    fn string(&mut self) -> PResult<String> {
        match self.peek().clone() {
            Tok::Str(s) => {
                self.bump();
                Ok(s)
            }
            _ => Err(self.err(format!("expected a string, found {}", self.describe()))),
        }
    }

    fn block(&mut self) -> PResult<String> {
        match self.peek().clone() {
            Tok::Block(s) => {
                self.bump();
                Ok(s)
            }
            _ => Err(self.err(format!("expected a block comment, found {}", self.describe()))),
        }
    }

    /// `<short> name` or `name`. The short name is kept out of the tree.
    fn name_with_short(&mut self) -> PResult<String> {
        if self.eat_punct("<") {
            self.ident()?;
            self.expect_punct(">")?;
        }
        self.ident()
    }

    /// A definition, a usage or a relationship statement.
    fn feature(&mut self, parent_kind: Option<&str>) -> PResult<Element> {
        let span = self.span();
        let mut el = Element::new(Kind::Usage(String::new()), span);

        // Metadata prefixes: `#Name` before the kind word.
        while self.is_punct("#") {
            self.bump();
            let name = self.qname()?;
            el.prefixes.push(format!("#{}", name.text()));
            el.refs.push(Reference { role: RefRole::Typing, name });
        }

        // `@Name;` is a metadata usage.
        if self.eat_punct("@") {
            let name = self.qname()?;
            el.kind = Kind::Usage("metadata".into());
            el.refs.push(Reference { role: RefRole::Typing, name });
            if self.eat_kw("about") {
                self.qname_list(RefRole::Target, &mut el)?;
            }
            self.body_or_semicolon(&mut el, Some("metadata"))?;
            return Ok(el);
        }

        loop {
            match self.peek() {
                Tok::Ident(s) if PREFIXES.contains(&s.as_str()) => {
                    let s = s.clone();
                    // A prefix word is a relationship when no kind word follows it.
                    if RELATIONSHIPS.contains(&s.as_str()) && !self.kind_word_follows(1) {
                        return self.relationship(parent_kind);
                    }
                    el.prefixes.push(s);
                    self.bump();
                }
                _ => break,
            }
        }

        // Kind word.
        if let Tok::Ident(s) = self.peek().clone() {
            if s == "use" && self.is_kw_at(1, "case") {
                self.bump();
                self.bump();
                return self.after_kind(el, "use case", parent_kind);
            }
            if s == "enum" && !self.is_kw_at(1, "def") && !el.prefixes.is_empty() {
                // `enum` as a prefix is unusual; treat as the kind word.
            }
            if DEF_KINDS.contains(&s.as_str()) && self.is_kw_at(1, "def") {
                self.bump();
                return self.after_kind(el, &s, parent_kind);
            }
            if USAGE_KINDS.contains(&s.as_str()) {
                self.bump();
                return self.after_kind(el, &s, parent_kind);
            }
            if RELATIONSHIPS.contains(&s.as_str()) && el.prefixes.is_empty() {
                return self.relationship(parent_kind);
            }
        }

        // No kind word: an inferred usage such as `a;` in an enum, or `x = 5;`.
        let expression_allowed = parent_kind.map(|pk| EXPRESSION_BODIES.contains(&pk)).unwrap_or(false);
        if matches!(self.peek(), Tok::Ident(_)) {
            let usage_follows = matches!(
                self.peek_at(1),
                Tok::Punct(";") | Tok::Punct("=") | Tok::Punct(":=") | Tok::Punct(":") | Tok::Punct(":>")
                    | Tok::Punct(":>>") | Tok::Punct("::>") | Tok::Punct("[") | Tok::Punct("{")
            ) || self.is_kw_at(1, "default") || self.is_kw_at(1, "defined");
            if usage_follows || !expression_allowed {
                return self.after_kind(el, "", parent_kind);
            }
        }

        // Prefix words alone, such as `objective { ... }` or `return : Real;`.
        if !el.prefixes.is_empty() && matches!(self.peek(), Tok::Punct("{") | Tok::Punct(";") | Tok::Punct(":") | Tok::Punct("=")) {
            return self.after_kind(el, "", parent_kind);
        }

        if expression_allowed {
            return self.expression_statement();
        }
        Err(self.err(format!("unexpected {}", self.describe())))
    }

    fn kind_word_follows(&self, n: usize) -> bool {
        match self.peek_at(n) {
            Tok::Ident(s) => {
                USAGE_KINDS.contains(&s.as_str())
                    || DEF_KINDS.contains(&s.as_str())
                    || PREFIXES.contains(&s.as_str()) && !RELATIONSHIPS.contains(&s.as_str())
            }
            Tok::Punct("#") => true,
            _ => false,
        }
    }

    /// The part of a definition or usage after its kind word.
    fn after_kind(&mut self, mut el: Element, kind: &str, parent_kind: Option<&str>) -> PResult<Element> {
        let is_def = self.eat_kw("def");
        el.kind = if is_def { Kind::Definition(kind.to_string()) } else { Kind::Usage(kind.to_string()) };

        // Name, optional for a usage.
        if let Tok::Ident(s) = self.peek() {
            if !self.is_relation_word(s) {
                el.name = Some(self.name_with_short()?);
            }
        } else if self.is_punct("<") {
            el.name = Some(self.name_with_short()?);
        }

        // Typing, specialization, redefinition, subsetting, in any order.
        loop {
            if self.eat_punct(":") {
                // `~Port` is a conjugated port type.
                if self.eat_punct("~") {
                    el.prefixes.push("~".into());
                }
                self.qname_list(RefRole::Typing, &mut el)?;
            } else if self.eat_punct(":>>") {
                self.qname_list(RefRole::Redefinition, &mut el)?;
            } else if self.eat_punct(":>") {
                let role = if is_def { RefRole::Specialization } else { RefRole::Subsetting };
                self.qname_list(role, &mut el)?;
            } else if self.eat_punct("::>") {
                self.qname_list(RefRole::Subsetting, &mut el)?;
            } else if self.is_kw("defined") && self.is_kw_at(1, "by") {
                self.bump();
                self.bump();
                self.qname_list(RefRole::Typing, &mut el)?;
            } else if self.is_kw("typed") && self.is_kw_at(1, "by") {
                self.bump();
                self.bump();
                self.qname_list(RefRole::Typing, &mut el)?;
            } else if self.eat_kw("specializes") {
                self.qname_list(RefRole::Specialization, &mut el)?;
            } else if self.eat_kw("subsets") {
                self.qname_list(RefRole::Subsetting, &mut el)?;
            } else if self.eat_kw("redefines") {
                self.qname_list(RefRole::Redefinition, &mut el)?;
            } else if self.eat_kw("references") {
                self.qname_list(RefRole::Subsetting, &mut el)?;
            } else if self.is_punct("[") {
                self.balanced("[", "]")?;
            } else if self.is_kw("ordered") || self.is_kw("nonunique") {
                self.bump();
            } else {
                break;
            }
        }

        // Feature value.
        if self.is_punct("=") || self.is_punct(":=") || self.is_kw("default") {
            if self.eat_kw("default") {
                self.eat_punct("=");
            } else {
                self.bump();
            }
            self.expression_until_body()?;
        }

        // Connector and relationship tails: `connect a to b`, `by x`, `of X from a to b`.
        self.tail(&mut el)?;

        let kind_name = match &el.kind {
            Kind::Definition(k) | Kind::Usage(k) => k.clone(),
            _ => String::new(),
        };
        let body_kind = if kind_name.is_empty() { parent_kind.map(str::to_string) } else { Some(kind_name) };
        self.body_or_semicolon(&mut el, body_kind.as_deref())?;
        Ok(el)
    }

    fn is_relation_word(&self, s: &str) -> bool {
        matches!(
            s,
            "defined" | "typed" | "specializes" | "subsets" | "redefines" | "references" | "connect"
                | "to" | "from" | "of" | "by" | "first" | "then" | "ordered" | "nonunique"
                | "default" | "about"
        )
    }

    /// Words after the name that reference other features, up to the body.
    fn tail(&mut self, el: &mut Element) -> PResult<()> {
        loop {
            match self.peek() {
                Tok::Ident(s) if matches!(s.as_str(), "connect" | "to" | "from" | "of" | "by" | "first" | "then" | "via" | "for" | "about" | "at" | "after" | "when" | "accept" | "send" | "if") => {
                    self.bump();
                    self.target(el)?;
                }
                Tok::Punct("(") => {
                    self.balanced("(", ")")?;
                }
                Tok::Punct(";") | Tok::Punct("{") | Tok::Eof => return Ok(()),
                _ => {
                    return Err(self.err(format!("unexpected {} after a usage", self.describe())));
                }
            }
        }
    }

    /// A feature path such as `a.b.c` or a qualified name, possibly in parentheses.
    fn target(&mut self, el: &mut Element) -> PResult<()> {
        if self.is_punct("(") {
            self.balanced("(", ")")?;
            return Ok(());
        }
        if matches!(self.peek(), Tok::Ident(_)) {
            let name = self.qname()?;
            el.refs.push(Reference { role: RefRole::Target, name });
            while self.eat_punct(".") {
                self.ident()?;
            }
            if self.is_punct("[") {
                self.balanced("[", "]")?;
            }
            return Ok(());
        }
        if matches!(self.peek(), Tok::Number(_) | Tok::Str(_)) {
            self.bump();
            return Ok(());
        }
        Err(self.err(format!("expected a feature reference, found {}", self.describe())))
    }

    /// A statement led by a relationship keyword. Its tokens are consumed up
    /// to the body or the semicolon. Qualified names inside become targets.
    fn relationship(&mut self, parent_kind: Option<&str>) -> PResult<Element> {
        let span = self.span();
        let word = self.ident()?;
        let mut el = Element::new(Kind::Relationship(word.clone()), span);
        let mut depth = 0usize;
        loop {
            match self.peek() {
                Tok::Eof => return Err(self.err("unexpected end of file in a statement".into())),
                Tok::Punct(";") if depth == 0 => break,
                Tok::Punct("{") if depth == 0 => break,
                Tok::Punct("(") | Tok::Punct("[") => {
                    depth += 1;
                    self.bump();
                }
                Tok::Punct(")") | Tok::Punct("]") => {
                    depth = depth.saturating_sub(1);
                    self.bump();
                }
                Tok::Ident(s) if depth == 0 && !self.is_relation_word(s) && !RELATIONSHIPS.contains(&s.as_str()) => {
                    let name = self.qname()?;
                    el.refs.push(Reference { role: RefRole::Target, name });
                    while self.eat_punct(".") {
                        self.ident()?;
                    }
                }
                _ => {
                    self.bump();
                }
            }
        }
        let body_kind = if EXPRESSION_BODIES.contains(&word.as_str()) { Some(word.as_str()) } else { parent_kind };
        self.body_or_semicolon(&mut el, body_kind)?;
        Ok(el)
    }

    fn expression_statement(&mut self) -> PResult<Element> {
        let span = self.span();
        let el = Element::new(Kind::Relationship("expression".into()), span);
        self.expression_until_body()?;
        if self.is_punct(";") {
            self.bump();
        }
        Ok(el)
    }

    /// Consume an expression up to `;`, `{` or `}` at depth zero.
    fn expression_until_body(&mut self) -> PResult<()> {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                Tok::Eof => return Err(self.err("unexpected end of file in an expression".into())),
                Tok::Punct(";") | Tok::Punct("{") | Tok::Punct("}") if depth == 0 => return Ok(()),
                Tok::Punct("(") | Tok::Punct("[") | Tok::Punct("{") => {
                    depth += 1;
                    self.bump();
                }
                Tok::Punct(")") | Tok::Punct("]") | Tok::Punct("}") => {
                    if depth == 0 {
                        return Err(self.err(format!("unbalanced {}", self.describe())));
                    }
                    depth -= 1;
                    self.bump();
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn balanced(&mut self, open: &str, close: &str) -> PResult<()> {
        self.expect_punct(open)?;
        let mut depth = 1usize;
        loop {
            match self.peek() {
                Tok::Eof => return Err(self.err(format!("expected {close:?}, found end of file"))),
                Tok::Punct(p) if *p == open => {
                    depth += 1;
                    self.bump();
                }
                Tok::Punct(p) if *p == close => {
                    depth -= 1;
                    self.bump();
                    if depth == 0 {
                        return Ok(());
                    }
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn body_or_semicolon(&mut self, el: &mut Element, kind: Option<&str>) -> PResult<()> {
        if self.is_punct("{") {
            self.body(el, kind)
        } else if self.eat_punct(";") {
            Ok(())
        } else {
            Err(self.err(format!("expected \";\" or \"{{\", found {}", self.describe())))
        }
    }

    fn body(&mut self, el: &mut Element, kind: Option<&str>) -> PResult<()> {
        self.expect_punct("{")?;
        el.has_body = true;
        loop {
            if self.eat_punct("}") {
                return Ok(());
            }
            if self.at_eof() {
                return Err(self.err("expected \"}\", found end of file".into()));
            }
            let m = self.member(kind)?;
            el.members.push(m);
        }
    }
}
