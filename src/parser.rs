//! Recursive-descent parser for the SysML v2 textual notation.
//!
//! It covers packages, imports, aliases, comments, definitions, usages with
//! typing, specialization, redefinition, subsetting, multiplicity and values,
//! and the keyword-led relationship statements. Expressions are not parsed:
//! a value or an expression body is consumed as a balanced token run.

use crate::ast::{Element, Kind, Model, QName, RefRole, Reference, Span};
use crate::lexer::{lex, Tok, Token};
use sysml_verified::{matching_close, Class, Cursor};

/// A fault in the token stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// Where the fault is.
    pub span: Span,
    /// What is wrong.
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
    "abstract",
    "variation",
    "individual",
    "ref",
    "in",
    "out",
    "inout",
    "derived",
    "readonly",
    "end",
    "nonunique",
    "ordered",
    "var",
    "constant",
    "portion",
    "snapshot",
    "timeslice",
    "event",
    "subject",
    "actor",
    "objective",
    "return",
    "require",
    "assume",
    "assert",
    "perform",
    "exhibit",
    "include",
    "satisfy",
    "verify",
    "allocate",
    "expose",
    "parallel",
    "nonunique",
    "sealed",
    "individual",
    "variant",
    "not",
    "composite",
    "sufficient",
    "all",
    "member",
    "chain",
    "var",
    "const",
];

const DEF_KINDS: &[&str] = &[
    "part",
    "attribute",
    "item",
    "port",
    "action",
    "state",
    "connection",
    "interface",
    "occurrence",
    "requirement",
    "constraint",
    "concern",
    "analysis",
    "verification",
    "allocation",
    "metadata",
    "calc",
    "flow",
    "enum",
    "case",
    "view",
    "viewpoint",
    "rendering",
    "use",
];

const USAGE_KINDS: &[&str] = &[
    "part",
    "attribute",
    "item",
    "port",
    "action",
    "state",
    "connection",
    "interface",
    "occurrence",
    "requirement",
    "constraint",
    "concern",
    "analysis",
    "verification",
    "allocation",
    "metadata",
    "calc",
    "flow",
    "enum",
    "case",
    "view",
    "viewpoint",
    "rendering",
    "use",
    "binding",
    "succession",
    "message",
    "transition",
];

/// KerML classifier kinds. They take no `def` keyword.
const KERML_CLASSIFIERS: &[&str] = &[
    "class",
    "classifier",
    "struct",
    "datatype",
    "type",
    "assoc",
    "behavior",
    "function",
    "predicate",
    "interaction",
    "metaclass",
    "namespace",
];

/// KerML feature kinds.
const KERML_FEATURES: &[&str] = &[
    "feature",
    "step",
    "expr",
    "connector",
    "binding",
    "succession",
    "flow",
    "multiplicity",
    "bool",
    "inv",
];

/// Statements led by a keyword that names a relationship or a control step.
const RELATIONSHIPS: &[&str] = &[
    "connect",
    "bind",
    "flow",
    "succession",
    "satisfy",
    "verify",
    "allocate",
    "then",
    "first",
    "send",
    "accept",
    "dependency",
    "transition",
    "entry",
    "exit",
    "do",
    "if",
    "else",
    "while",
    "for",
    "loop",
    "until",
    "assign",
    "filter",
    "default",
    "stakeholder",
    "frame",
    "expose",
    "render",
    "perform",
    "exhibit",
    "include",
    "require",
    "assume",
    "assert",
    "event",
    "merge",
    "decide",
    "join",
    "fork",
    "terminate",
    "message",
    "specialization",
    "subclassifier",
    "subtype",
    "redefinition",
    "typing",
    "subset",
    "conjugation",
    "disjoining",
    "inverting",
    "featuring",
    "disjoint",
    "inverse",
    "featured",
];

/// Words that open the tail of a usage: connector ends, triggers, messages.
const TAIL_WORDS: &[&str] = &[
    "connect",
    "to",
    "from",
    "of",
    "by",
    "first",
    "then",
    "via",
    "for",
    "about",
    "at",
    "after",
    "when",
    "accept",
    "send",
    "if",
    "crosses",
    "parallel",
    "terminate",
    "allocate",
    "bind",
    "assign",
    "new",
    "do",
    "entry",
    "exit",
    "else",
    "until",
    "while",
    "loop",
    "in",
];

/// Kinds whose body may hold a bare expression.
const EXPRESSION_BODIES: &[&str] = &[
    "expr",
    "function",
    "predicate",
    "step",
    "inv",
    "bool",
    "behavior",
    "interaction",
    "constraint",
    "calc",
    "requirement",
    "concern",
    "verification",
    "if",
    "while",
    "until",
    "assert",
    "assume",
    "require",
    "then",
    "transition",
    "do",
    "entry",
    "exit",
    "objective",
    "analysis",
    "case",
    "use case",
    "action",
    "return",
    "subject",
    "expression",
];

struct Parser {
    toks: Vec<Token>,
    classes: Vec<Class>,
    cur: Cursor,
    eof: Token,
}

/// Parse one file. `path` is kept on the model for messages.
pub fn parse_file(path: &str, src: &str) -> PResult<Model> {
    let toks = lex(src).map_err(|e| ParseError {
        span: e.span,
        message: e.message,
    })?;
    let eof = toks.last().cloned().unwrap_or(Token {
        tok: Tok::Eof,
        span: Span { line: 1, col: 1 },
    });
    let classes = toks.iter().map(|t| class_of(&t.tok)).collect();
    let len = toks.len().max(1);
    let mut p = Parser {
        toks,
        classes,
        cur: Cursor::new(len),
        eof,
    };
    let mut roots = Vec::new();
    while !p.at_eof() {
        roots.push(p.member(None)?);
    }
    Ok(Model {
        path: path.to_string(),
        roots,
    })
}

fn class_of(t: &Tok) -> Class {
    match t {
        Tok::Punct("(") => Class::OpenParen,
        Tok::Punct(")") => Class::CloseParen,
        Tok::Punct("[") => Class::OpenBracket,
        Tok::Punct("]") => Class::CloseBracket,
        Tok::Punct("{") => Class::OpenBrace,
        Tok::Punct("}") => Class::CloseBrace,
        _ => Class::Other,
    }
}

impl Parser {
    fn token_at(&self, i: usize) -> &Token {
        self.toks.get(i).unwrap_or(&self.eof)
    }
    fn peek(&self) -> &Tok {
        &self.token_at(self.cur.pos).tok
    }
    fn peek_at(&self, n: usize) -> &Tok {
        &self.token_at(self.cur.ahead(n)).tok
    }
    fn prev(&self) -> Option<&Tok> {
        self.cur.pos.checked_sub(1).map(|i| &self.token_at(i).tok)
    }
    fn span(&self) -> Span {
        self.token_at(self.cur.pos).span
    }
    fn at_eof(&self) -> bool {
        matches!(self.peek(), Tok::Eof)
    }
    fn bump(&mut self) -> Token {
        let t = self.token_at(self.cur.pos).clone();
        self.cur.bump();
        t
    }
    /// The index of the current position, for progress checks.
    fn pos(&self) -> usize {
        self.cur.pos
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
        ParseError {
            span: self.span(),
            message,
        }
    }
    fn describe(&self) -> String {
        match self.peek() {
            Tok::Ident(s) | Tok::Quoted(s) => format!("{s:?}"),
            Tok::Number(s) => format!("number {s}"),
            Tok::Str(s) => format!("string {s:?}"),
            Tok::Block(_) => "block comment".into(),
            Tok::Punct(p) => format!("{p:?}"),
            Tok::Eof => "end of file".into(),
        }
    }

    fn ident(&mut self) -> PResult<String> {
        match self.peek().clone() {
            Tok::Ident(s) | Tok::Quoted(s) => {
                self.bump();
                Ok(s)
            }
            _ => Err(self.err(format!("expected a name, found {}", self.describe()))),
        }
    }

    fn qname(&mut self) -> PResult<QName> {
        let span = self.span();
        if self.eat_punct("$") {
            self.expect_punct("::")?;
        }
        let mut parts = vec![self.ident()?];
        while self.is_punct("::") && matches!(self.peek_at(1), Tok::Ident(_) | Tok::Quoted(_)) {
            self.bump();
            parts.push(self.ident()?);
        }
        Ok(QName { parts, span })
    }

    fn qname_list(&mut self, role: RefRole, el: &mut Element) -> PResult<()> {
        loop {
            let name = self.qname()?;
            el.refs.push(Reference {
                role: role.clone(),
                name,
            });
            // A feature chain `a.b.c` names a nested feature.
            while self.is_punct(".") && matches!(self.peek_at(1), Tok::Ident(_) | Tok::Quoted(_)) {
                self.bump();
                self.ident()?;
            }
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

        let mut el = if self.is_kw("package")
            || (self.is_kw("library") && self.is_kw_at(1, "package"))
            || (self.is_kw("standard")
                && self.is_kw_at(1, "library")
                && self.is_kw_at(2, "package"))
        {
            self.package()?
        } else if self.is_kw("import") {
            self.import()?
        } else if self.is_kw("alias") {
            self.alias()?
        } else if self.is_kw("doc") {
            self.doc()?
        } else if self.is_kw("comment") {
            self.comment()?
        } else if self.is_kw("locale") && matches!(self.peek_at(1), Tok::Str(_)) {
            let span = self.span();
            self.bump();
            self.string()?;
            self.block()?;
            Element::new(Kind::Comment, span)
        } else if self.is_kw("rep")
            || (self.is_kw("language") && matches!(self.peek_at(1), Tok::Str(_)))
        {
            self.rep()?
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
        self.eat_kw("standard");
        let kind = if self.eat_kw("library") {
            Kind::LibraryPackage
        } else {
            Kind::Package
        };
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
        while self.is_punct("::") {
            self.bump();
            if self.eat_punct("**") {
                el.import_scope = "**".into();
            } else if self.eat_punct("*") {
                if el.import_scope.is_empty() {
                    el.import_scope = "*".into();
                }
            } else {
                return Err(self.err("expected \"*\" or \"**\" after \"::\" in import".into()));
            }
        }
        while self.is_punct("[") {
            self.balanced("[", "]")?;
        }
        el.refs.push(Reference {
            role: RefRole::Import,
            name,
        });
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
        el.refs.push(Reference {
            role: RefRole::Target,
            name,
        });
        self.body_or_semicolon(&mut el, Some("alias"))?;
        Ok(el)
    }

    fn doc(&mut self) -> PResult<Element> {
        let span = self.span();
        self.bump();
        let mut el = Element::new(Kind::Comment, span);
        if self.is_punct("<") {
            el.name = Some(self.name_with_short()?);
        } else if let Tok::Ident(s) = self.peek() {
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
        if self.is_punct("<") {
            el.name = Some(self.name_with_short()?);
        } else if let Tok::Ident(s) = self.peek() {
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

    /// `rep name language "x" /* text */` or `language "x" /* text */`.
    fn rep(&mut self) -> PResult<Element> {
        let span = self.span();
        let mut el = Element::new(Kind::Comment, span);
        if self.eat_kw("rep") {
            if let Tok::Ident(s) = self.peek() {
                if s != "language" {
                    el.name = Some(self.ident()?);
                }
            }
        }
        if !self.eat_kw("language") {
            return Err(self.err("expected \"language\"".into()));
        }
        self.string()?;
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
            _ => Err(self.err(format!(
                "expected a block comment, found {}",
                self.describe()
            ))),
        }
    }

    /// `<short> name` or `name`. The short name is kept out of the tree.
    fn name_with_short(&mut self) -> PResult<String> {
        if self.eat_punct("<") {
            let short = self.ident()?;
            self.expect_punct(">")?;
            if !matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_)) {
                return Ok(short);
            }
            if let Tok::Ident(w) = self.peek() {
                if self.is_relation_word(w) || TAIL_WORDS.contains(&w.as_str()) {
                    return Ok(short);
                }
            }
        }
        self.ident()
    }

    /// A definition, a usage or a relationship statement.
    fn feature(&mut self, parent_kind: Option<&str>) -> PResult<Element> {
        let span = self.span();
        let mut el = Element::new(Kind::Usage(String::new()), span);

        loop {
            match self.peek().clone() {
                // Metadata prefix `#Name`.
                Tok::Punct("#") => {
                    self.bump();
                    let name = self.qname()?;
                    el.prefixes.push(format!("#{}", name.text()));
                    el.refs.push(Reference {
                        role: RefRole::Typing,
                        name,
                    });
                }
                // Multiplicity before the kind word, as in `end [1] part x`.
                Tok::Punct("[") => {
                    self.balanced("[", "]")?;
                }
                // `@Name;` is a metadata usage.
                Tok::Punct("@") => {
                    self.bump();
                    self.eat_punct(":");
                    let name = self.qname()?;
                    el.kind = Kind::Usage("metadata".into());
                    el.refs.push(Reference {
                        role: RefRole::Typing,
                        name,
                    });
                    if self.eat_kw("about") {
                        self.qname_list(RefRole::Target, &mut el)?;
                    }
                    self.body_or_semicolon(&mut el, Some("metadata"))?;
                    return Ok(el);
                }
                Tok::Ident(w) if PREFIXES.contains(&w.as_str()) => {
                    // A prefix word is a relationship when no kind word follows it.
                    if RELATIONSHIPS.contains(&w.as_str()) && !self.kind_word_follows(1) {
                        return self.relationship(parent_kind);
                    }
                    el.prefixes.push(w);
                    self.bump();
                }
                // `end name [mult] kind ...`: the end name precedes the kind word.
                Tok::Ident(w)
                    if el.prefixes.iter().any(|p| p == "end")
                        && !self.is_kind_word(&w)
                        && self.end_name_follows() =>
                {
                    el.name = Some(self.ident()?);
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
            if KERML_CLASSIFIERS.contains(&s.as_str()) {
                self.bump();
                if s == "assoc" {
                    self.eat_kw("struct");
                }
                let mut el = el;
                el.kind = Kind::Definition(s.clone());
                return self.after_kind_classifier(el, parent_kind);
            }
            if KERML_FEATURES.contains(&s.as_str()) {
                self.bump();
                return self.after_kind(el, &s, parent_kind);
            }
            if USAGE_KINDS.contains(&s.as_str()) {
                self.bump();
                if s == "succession" && self.eat_kw("flow") {
                    return self.after_kind(el, "succession flow", parent_kind);
                }
                return self.after_kind(el, &s, parent_kind);
            }
            if RELATIONSHIPS.contains(&s.as_str()) && el.prefixes.iter().all(|p| p.starts_with('#'))
            {
                let mut rel = self.relationship(parent_kind)?;
                rel.prefixes = el.prefixes;
                rel.refs.splice(0..0, el.refs);
                return Ok(rel);
            }
        }

        // No kind word: an inferred usage such as `a;` in an enum, or `x = 5;`.
        let expression_allowed = parent_kind
            .map(|pk| EXPRESSION_BODIES.contains(&pk))
            .unwrap_or(false);
        if matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_)) {
            let usage_follows = matches!(
                self.peek_at(1),
                Tok::Punct(";")
                    | Tok::Punct("=")
                    | Tok::Punct(":=")
                    | Tok::Punct(":")
                    | Tok::Punct(":>")
                    | Tok::Punct(":>>")
                    | Tok::Punct("::>")
                    | Tok::Punct("[")
                    | Tok::Punct("{")
            ) || self.is_kw_at(1, "default")
                || self.is_kw_at(1, "defined");
            if usage_follows || !expression_allowed {
                return self.after_kind(el, "", parent_kind);
            }
        }

        // Prefix words alone, such as `objective { ... }` or `return : Real;`,
        // and a shorthand redefinition such as `:>> mass = 10;`.
        if matches!(
            self.peek(),
            Tok::Punct(":>>") | Tok::Punct(":>") | Tok::Punct("::>") | Tok::Punct("=")
        ) || (!el.prefixes.is_empty()
            && matches!(
                self.peek(),
                Tok::Punct("{") | Tok::Punct(";") | Tok::Punct(":") | Tok::Punct("=")
            ))
        {
            return self.after_kind(el, "", parent_kind);
        }

        if expression_allowed {
            return self.expression_statement();
        }
        Err(self.err(format!("unexpected {}", self.describe())))
    }

    fn is_kind_word(&self, w: &str) -> bool {
        USAGE_KINDS.contains(&w)
            || DEF_KINDS.contains(&w)
            || KERML_CLASSIFIERS.contains(&w)
            || KERML_FEATURES.contains(&w)
    }

    /// A KerML classifier: the kind is set, no `def` keyword follows.
    fn after_kind_classifier(
        &mut self,
        el: Element,
        parent_kind: Option<&str>,
    ) -> PResult<Element> {
        let kind = match &el.kind {
            Kind::Definition(k) => k.clone(),
            _ => String::new(),
        };
        self.after_kind_inner(el, &kind, true, parent_kind)
    }

    /// After `end`, an identifier is the end name when a kind word or a
    /// multiplicity then a kind word follows it.
    fn end_name_follows(&self) -> bool {
        let mut n = 1;
        if matches!(self.peek_at(n), Tok::Punct("[")) {
            loop {
                n = n.saturating_add(1);
                match self.peek_at(n) {
                    Tok::Punct("]") => {
                        n = n.saturating_add(1);
                        break;
                    }
                    Tok::Eof => return false,
                    _ => {}
                }
            }
        }
        match self.peek_at(n) {
            Tok::Ident(w) => {
                self.is_kind_word(w)
                    || (PREFIXES.contains(&w.as_str()) && !RELATIONSHIPS.contains(&w.as_str()))
            }
            _ => false,
        }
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
    fn after_kind(
        &mut self,
        el: Element,
        kind: &str,
        parent_kind: Option<&str>,
    ) -> PResult<Element> {
        let is_def = self.eat_kw("def");
        self.after_kind_inner(el, kind, is_def, parent_kind)
    }

    fn after_kind_inner(
        &mut self,
        mut el: Element,
        kind: &str,
        is_def: bool,
        parent_kind: Option<&str>,
    ) -> PResult<Element> {
        el.kind = if is_def {
            Kind::Definition(kind.to_string())
        } else {
            Kind::Usage(kind.to_string())
        };

        if kind == "succession" && self.eat_kw("flow") {
            el.kind = Kind::Usage("succession flow".into());
        }
        // Name, optional for a usage. After an end name a second name may follow.
        self.eat_kw("all");
        if self.is_punct("[") {
            self.balanced("[", "]")?;
        }
        let is_name = match self.peek() {
            Tok::Quoted(_) => true,
            Tok::Ident(s) => !self.is_relation_word(s) && !TAIL_WORDS.contains(&s.as_str()),
            _ => false,
        };
        if is_name {
            {
                if matches!(self.peek_at(1), Tok::Punct(".")) {
                    // `flow a.b to c.d`: a feature chain, not a name.
                    let name = self.qname()?;
                    el.refs.push(Reference {
                        role: RefRole::Target,
                        name,
                    });
                    while self.eat_punct(".") {
                        self.ident()?;
                    }
                } else {
                    if let Some(end) = el.name.take() {
                        el.prefixes.push(format!("end:{end}"));
                    }
                    el.name = Some(self.name_with_short()?);
                }
            }
        } else if self.is_punct("<") {
            el.name = Some(self.name_with_short()?);
        }

        self.relations(&mut el, is_def)?;

        // `end a subsets X feature b : T`: the owned feature follows the end's relations.
        if el.prefixes.iter().any(|p| p == "end") {
            if let Tok::Ident(w) = self.peek().clone() {
                if self.is_kind_word(&w) {
                    self.bump();
                    el.kind = Kind::Usage(w);
                    if let Some(end) = el.name.take() {
                        el.prefixes.push(format!("end:{end}"));
                    }
                    if matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_)) {
                        el.name = Some(self.name_with_short()?);
                    }
                    self.relations(&mut el, is_def)?;
                }
            }
        }

        // Feature value.
        if self.is_punct("=") || self.is_punct(":=") || self.is_kw("default") {
            if self.eat_kw("default") {
                self.eat_punct("=");
            } else {
                self.bump();
            }
            if self.is_punct("{") {
                self.balanced("{", "}")?;
            }
            self.expression_until_body()?;
        }

        // Connector and relationship tails: `connect a to b`, `by x`, `of X from a to b`.
        self.tail(&mut el)?;

        let kind_name = match &el.kind {
            Kind::Definition(k) | Kind::Usage(k) => k.clone(),
            _ => String::new(),
        };
        let body_kind = if !kind_name.is_empty() {
            Some(kind_name)
        } else if let Some(p) = el.prefixes.first() {
            Some(p.clone())
        } else {
            parent_kind.map(str::to_string)
        };
        self.body_or_semicolon(&mut el, body_kind.as_deref())?;
        Ok(el)
    }

    /// Typing, specialization, redefinition, subsetting, in any order.
    fn relations(&mut self, el: &mut Element, is_def: bool) -> PResult<()> {
        loop {
            if self.eat_punct(":") {
                // `~Port` is a conjugated port type.
                if self.eat_punct("~") {
                    el.prefixes.push("~".into());
                }
                self.qname_list(RefRole::Typing, el)?;
            } else if self.eat_punct(":>>") {
                self.qname_list(RefRole::Redefinition, el)?;
            } else if self.eat_punct(":>") {
                let role = if is_def {
                    RefRole::Specialization
                } else {
                    RefRole::Subsetting
                };
                self.qname_list(role, el)?;
            } else if self.eat_punct("::>") {
                self.qname_list(RefRole::Subsetting, el)?;
            } else if (self.is_kw("defined") || self.is_kw("typed")) && self.is_kw_at(1, "by") {
                self.bump();
                self.bump();
                self.qname_list(RefRole::Typing, el)?;
            } else if self.eat_kw("specializes") {
                self.qname_list(RefRole::Specialization, el)?;
            } else if self.eat_kw("subsets") {
                self.qname_list(RefRole::Subsetting, el)?;
            } else if self.eat_kw("redefines") {
                self.qname_list(RefRole::Redefinition, el)?;
            } else if self.eat_kw("references") {
                self.qname_list(RefRole::Subsetting, el)?;
            } else if self.eat_kw("subtype") || self.eat_kw("subclassifier") {
                self.qname_list(RefRole::Specialization, el)?;
            } else if self.eat_kw("unions")
                || self.eat_kw("intersects")
                || self.eat_kw("differences")
                || self.eat_kw("chains")
                || self.eat_kw("conjugates")
            {
                self.qname_list(RefRole::Target, el)?;
            } else if (self.is_kw("disjoint") && self.is_kw_at(1, "from"))
                || (self.is_kw("inverse") && self.is_kw_at(1, "of"))
                || (self.is_kw("featured") && self.is_kw_at(1, "by"))
            {
                self.bump();
                self.bump();
                self.qname_list(RefRole::Target, el)?;
            } else if self.eat_punct("~") {
                self.qname_list(RefRole::Typing, el)?;
            } else if self.is_punct("[") {
                self.balanced("[", "]")?;
            } else if self.is_kw("ordered") || self.is_kw("nonunique") {
                self.bump();
            } else {
                break;
            }
        }

        Ok(())
    }

    fn is_relation_word(&self, s: &str) -> bool {
        matches!(
            s,
            "defined"
                | "typed"
                | "specializes"
                | "subsets"
                | "redefines"
                | "references"
                | "connect"
                | "to"
                | "from"
                | "of"
                | "by"
                | "first"
                | "then"
                | "ordered"
                | "nonunique"
                | "default"
                | "about"
                | "subtype"
                | "subclassifier"
                | "unions"
                | "intersects"
                | "differences"
                | "chains"
                | "conjugates"
                | "disjoint"
                | "inverse"
                | "featured"
        )
    }

    /// Words after the name that reference other features, up to the body.
    /// The tail is scanned generically: qualified names become targets.
    fn tail(&mut self, el: &mut Element) -> PResult<()> {
        match self.peek() {
            Tok::Punct(";") | Tok::Punct("{") | Tok::Eof => return Ok(()),
            Tok::Ident(w)
                if TAIL_WORDS.contains(&w.as_str())
                    || matches!(w.as_str(), "ordered" | "nonunique") => {}
            Tok::Punct("(") | Tok::Punct("=") | Tok::Punct(":=") => {}
            _ => return Err(self.err(format!("unexpected {} after a usage", self.describe()))),
        }
        self.scan_targets(el)
    }

    /// Consume tokens to the body or the semicolon at depth zero. Qualified
    /// names outside keywords become targets.
    fn scan_targets(&mut self, el: &mut Element) -> PResult<()> {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                Tok::Eof => return Err(self.err("unexpected end of file in a statement".into())),
                Tok::Punct(";") if depth == 0 => return Ok(()),
                Tok::Punct("{") if depth == 0 => return Ok(()),
                Tok::Punct("}") if depth == 0 => return Ok(()),
                Tok::Punct("(") | Tok::Punct("[") | Tok::Punct("{") => {
                    depth = depth.saturating_add(1);
                    self.bump();
                }
                Tok::Punct(")") | Tok::Punct("]") | Tok::Punct("}") => {
                    depth = depth.saturating_sub(1);
                    self.bump();
                }
                Tok::Ident(w)
                    if depth == 0
                        && !self.is_relation_word(w)
                        && !RELATIONSHIPS.contains(&w.as_str())
                        && !TAIL_WORDS.contains(&w.as_str())
                        && !PREFIXES.contains(&w.as_str())
                        && !self.is_kind_word(w) =>
                {
                    let name = self.qname()?;
                    el.refs.push(Reference {
                        role: RefRole::Target,
                        name,
                    });
                    while self.eat_punct(".") {
                        self.ident()?;
                    }
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    /// A statement led by a relationship keyword. Its tokens are consumed up
    /// to the body or the semicolon. Qualified names inside become targets.
    fn relationship(&mut self, parent_kind: Option<&str>) -> PResult<Element> {
        let span = self.span();
        let word = self.ident()?;
        let mut el = Element::new(Kind::Relationship(word.clone()), span);
        self.scan_targets(&mut el)?;
        // An expression such as `if a ? b else c` may end at the closing brace.
        if self.is_punct("}") {
            return Ok(el);
        }
        let body_kind = if EXPRESSION_BODIES.contains(&word.as_str()) {
            Some(word.as_str())
        } else {
            parent_kind
        };
        self.body_or_semicolon(&mut el, body_kind)?;
        Ok(el)
    }

    fn expression_statement(&mut self) -> PResult<Element> {
        let span = self.span();
        let el = Element::new(Kind::Relationship("expression".into()), span);
        loop {
            self.expression_until_body()?;
            if self.is_punct("{") {
                self.balanced("{", "}")?;
                continue;
            }
            break;
        }
        if self.is_punct(";") {
            self.bump();
        }
        Ok(el)
    }

    /// Consume an expression up to `;`, `{` or `}` at depth zero. A `{` that
    /// follows a collection operator such as `->select` belongs to the
    /// expression.
    fn expression_until_body(&mut self) -> PResult<()> {
        let mut depth = 0usize;
        let mut prev_arrow_op = false;
        loop {
            if matches!(self.peek(), Tok::Punct("{")) && depth == 0 && prev_arrow_op {
                self.balanced("{", "}")?;
                prev_arrow_op = false;
                continue;
            }
            prev_arrow_op = (matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_))
                && matches!(self.prev(), Some(Tok::Punct("->"))))
                || matches!(self.peek(), Tok::Punct(".") | Tok::Punct(".?"));
            match self.peek() {
                Tok::Eof => return Err(self.err("unexpected end of file in an expression".into())),
                Tok::Punct(";") | Tok::Punct("{") | Tok::Punct("}") if depth == 0 => return Ok(()),
                Tok::Punct("(") | Tok::Punct("[") | Tok::Punct("{") => {
                    depth = depth.saturating_add(1);
                    self.bump();
                }
                Tok::Punct(")") | Tok::Punct("]") | Tok::Punct("}") => {
                    if depth == 0 {
                        return Err(self.err(format!("unbalanced {}", self.describe())));
                    }
                    depth = depth.saturating_sub(1);
                    self.bump();
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    /// Consume a bracketed group from its opening token to its matching
    /// close. The match is computed by the verified `matching_close`.
    fn balanced(&mut self, open: &str, close: &str) -> PResult<()> {
        if !self.is_punct(open) {
            return Err(self.err(format!("expected {open:?}, found {}", self.describe())));
        }
        let start = self.cur.pos;
        let (o, c) = match open {
            "(" => (Class::OpenParen, Class::CloseParen),
            "[" => (Class::OpenBracket, Class::CloseBracket),
            _ => (Class::OpenBrace, Class::CloseBrace),
        };
        if start >= self.classes.len() || self.classes.get(start) != Some(&o) {
            return Err(self.err(format!("expected {open:?}, found {}", self.describe())));
        }
        match matching_close(&self.classes, start, o, c) {
            Some(end) => {
                while self.cur.pos < end {
                    self.cur.bump();
                }
                self.cur.bump();
                Ok(())
            }
            None => Err(self.err(format!("expected {close:?}, found end of file"))),
        }
    }

    fn body_or_semicolon(&mut self, el: &mut Element, kind: Option<&str>) -> PResult<()> {
        if self.is_punct("{") {
            self.body(el, kind)?;
            self.eat_punct(";");
            Ok(())
        } else if self.eat_punct(";") {
            Ok(())
        } else {
            Err(self.err(format!(
                "expected \";\" or \"{{\", found {}",
                self.describe()
            )))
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
            let before = self.pos();
            let m = self.member(kind)?;
            if self.pos() == before {
                return Err(self.err(format!("unexpected {}", self.describe())));
            }
            el.members.push(m);
        }
    }
}
