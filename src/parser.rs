//! Recursive-descent parser for the `SysML` v2 textual notation.
//!
//! It covers packages, imports, aliases, comments, definitions, usages with
//! typing, specialization, redefinition, subsetting, multiplicity and values,
//! and the keyword-led relationship statements. Expressions are not parsed:
//! a value or an expression body is consumed as a balanced token run.

use crate::ast::{Element, Kind, Model, QName, RefRole, Reference, Span};
use crate::diag::{Applicability, Code, Diagnostic};
use crate::expr::{Arg, ArrowArg, Body, Expr};
use crate::lexer::{lex, Tok, Token};
use scanml_verified::{matching_close, Class, Cursor};
use std::collections::HashSet;

/// A fault in the token stream: a `Diagnostic` with a syntax code. Boxed,
/// so that every `Result` on the recursive descent is one word wide on the
/// `Ok` path. The parser is recursive, and the stack it needs per nesting
/// level is the sum of its frames.
pub type ParseError = Box<Diagnostic>;

/// The deepest nesting the parser follows: `{`, `(` and `[` levels
/// together. Past it the parse reports `S009` and stops at that level. The
/// release corpus nests ten levels deep. `with_stack` gives room for this
/// depth in a debug build.
pub const MAX_DEPTH: usize = 512;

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
    "merge",
    "decide",
    "join",
    "fork",
];

/// `KerML` classifier kinds. They take no `def` keyword.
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

/// `KerML` feature kinds.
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

/// Kinds whose body holds expressions: a bare expression is a result, and
/// `if` opens a conditional expression.
const EXPRESSION_BODIES: &[&str] = &[
    "expr",
    "function",
    "predicate",
    "inv",
    "bool",
    "constraint",
    "calc",
    "requirement",
    "concern",
    "verification",
    "assert",
    "assume",
    "require",
    "objective",
    "analysis",
    "case",
    "use case",
    "return",
    "subject",
    "expression",
];

/// Kinds whose body holds control steps: `if`, `while` and `then` are
/// statements, and a bare expression is a step.
const CONTROL_BODIES: &[&str] = &[
    "action",
    "use case",
    "case",
    "analysis",
    "state",
    "transition",
    "then",
    "do",
    "entry",
    "exit",
    "if",
    "while",
    "until",
    "for",
    "loop",
    "step",
    "behavior",
    "interaction",
];

/// Prefix words that only modify a declaration, so they never stand for an
/// unnamed usage on their own, unlike `return : T` or `subject;`.
const MODIFIER_PREFIXES: &[&str] = &[
    "timeslice",
    "snapshot",
    "portion",
    "individual",
    "event",
    "variation",
    "derived",
    "readonly",
    "constant",
    "var",
];

/// Statement words that may lead a usage declaration: `then action a {}`,
/// `perform action b;`, `entry action c;`.
const STATEMENT_PREFIXES: &[&str] = &[
    "then", "first", "else", "do", "entry", "exit", "perform", "exhibit", "include", "member",
    "loop", "satisfy", "verify", "render",
];

/// Action shorthand words after a usage name. They type the action by a
/// library action, see the resolver.
const SHORTHANDS: &[&str] = &[
    "send",
    "accept",
    "assign",
    "if",
    "while",
    "for",
    "loop",
    "until",
    "terminate",
];

/// Words that open an expression and never a member.
const EXPRESSION_STARTERS: &[&str] = &[
    "not", "all", "null", "true", "false", "new", "istype", "hastype", "as", "meta",
];

struct Parser {
    /// The file, for diagnostics.
    path: String,
    /// Recover at the next member after a fault, and keep going.
    recover: bool,
    /// The faults recovered from, in order.
    faults: Vec<Diagnostic>,
    /// The element whose header parsed before the fault the parser is
    /// unwinding from. The member loop keeps it, poisoned, so the names it
    /// declares still resolve.
    partial: Option<Element>,
    /// Keywords already reported as names in this file. The first use is
    /// the fault, every later use of the same word is the same fault.
    keyword_names: HashSet<String>,
    /// The file is KerML: its own keywords are reserved, not SysML's.
    kerml: bool,
    /// The short name of the name just read, see `name_with_short`.
    last_short: Option<String>,
    /// The span of the name token `ident` last read.
    last_ident: Span,
    /// Inside the effect of a transition: a `then` ends the effect, it
    /// belongs to the transition.
    in_effect: bool,
    /// The statement word before the usage being parsed, such as `satisfy`
    /// in `satisfy need :>> r by t;`, see `relationship`.
    statement_word: Option<String>,
    /// The nesting level, see `MAX_DEPTH`.
    depth: usize,
    toks: Vec<Token>,
    classes: Vec<Class>,
    cur: Cursor,
    eof: Token,
}

/// Keywords of the grammar, in byte order: none is a name unless quoted.
const RESERVED_SYSML: &[&str] = &[
    "about",
    "abstract",
    "accept",
    "action",
    "actor",
    "after",
    "alias",
    "all",
    "allocate",
    "allocation",
    "analysis",
    "and",
    "as",
    "assert",
    "assign",
    "assume",
    "at",
    "attribute",
    "bind",
    "binding",
    "by",
    "calc",
    "case",
    "comment",
    "concern",
    "connect",
    "connection",
    "constant",
    "constraint",
    "crosses",
    "decide",
    "def",
    "default",
    "defined",
    "dependency",
    "derived",
    "do",
    "doc",
    "else",
    "end",
    "entry",
    "enum",
    "event",
    "exhibit",
    "exit",
    "expose",
    "false",
    "filter",
    "first",
    "flow",
    "for",
    "fork",
    "frame",
    "from",
    "hastype",
    "if",
    "implies",
    "import",
    "in",
    "include",
    "individual",
    "inout",
    "interface",
    "istype",
    "item",
    "join",
    "language",
    "library",
    "locale",
    "loop",
    "merge",
    "message",
    "meta",
    "metadata",
    "new",
    "nonunique",
    "not",
    "null",
    "objective",
    "occurrence",
    "of",
    "or",
    "ordered",
    "out",
    "package",
    "parallel",
    "part",
    "perform",
    "port",
    "private",
    "protected",
    "public",
    "redefines",
    "ref",
    "references",
    "render",
    "rendering",
    "rep",
    "require",
    "requirement",
    "return",
    "satisfy",
    "send",
    "snapshot",
    "specializes",
    "stakeholder",
    "standard",
    "state",
    "subject",
    "subsets",
    "succession",
    "terminate",
    "then",
    "timeslice",
    "to",
    "transition",
    "true",
    "until",
    "use",
    "variant",
    "variation",
    "verification",
    "verify",
    "via",
    "view",
    "viewpoint",
    "when",
    "while",
    "xor",
];
/// Keywords of the grammar, in byte order: none is a name unless quoted.
const RESERVED_KERML: &[&str] = &[
    "about",
    "abstract",
    "alias",
    "all",
    "and",
    "as",
    "assoc",
    "behavior",
    "binding",
    "bool",
    "by",
    "chains",
    "class",
    "classifier",
    "comment",
    "composite",
    "conjugate",
    "conjugates",
    "conjugation",
    "connector",
    "const",
    "crosses",
    "datatype",
    "default",
    "dependency",
    "derived",
    "differences",
    "disjoining",
    "disjoint",
    "doc",
    "else",
    "end",
    "expr",
    "false",
    "feature",
    "featured",
    "featuring",
    "filter",
    "first",
    "flow",
    "for",
    "from",
    "function",
    "hastype",
    "if",
    "implies",
    "import",
    "in",
    "inout",
    "interaction",
    "intersects",
    "inv",
    "inverse",
    "inverting",
    "istype",
    "language",
    "library",
    "locale",
    "member",
    "meta",
    "metaclass",
    "metadata",
    "multiplicity",
    "namespace",
    "new",
    "nonunique",
    "not",
    "null",
    "of",
    "or",
    "ordered",
    "out",
    "package",
    "portion",
    "predicate",
    "private",
    "protected",
    "public",
    "redefines",
    "redefinition",
    "references",
    "rep",
    "return",
    "specialization",
    "specializes",
    "standard",
    "step",
    "struct",
    "subclassifier",
    "subset",
    "subsets",
    "subtype",
    "succession",
    "then",
    "to",
    "true",
    "type",
    "typed",
    "typing",
    "unions",
    "var",
    "xor",
];

/// Parse one file, and stop at its first fault. `path` is kept on the model
/// for messages.
pub fn parse_file(path: &str, src: &str) -> PResult<Model> {
    let (model, mut faults) = parse_with(path, src, false);
    match faults.pop() {
        Some(d) => Err(Box::new(d)),
        None => Ok(model),
    }
}

/// Parse one file and report every fault: after a fault the parser skips to
/// the end of the member, at its `;` or its matching `}`, and goes on. The
/// model holds every member that parsed. A fault in the character stream,
/// such as a string that never closes, ends the file.
///
/// ```
/// use scanml::parse_file_all;
///
/// let (model, faults) = parse_file_all("p.sysml", "package P { part p }");
/// assert_eq!(model.roots.len(), 1);
/// assert_eq!(faults.len(), 1);
/// assert_eq!(faults[0].code.id(), "S001");
/// ```
#[must_use]
pub fn parse_file_all(path: &str, src: &str) -> (Model, Vec<Diagnostic>) {
    parse_with(path, src, true)
}

fn parse_with(path: &str, src: &str, recover: bool) -> (Model, Vec<Diagnostic>) {
    let empty = Model {
        path: path.to_string(),
        roots: Vec::new(),
    };
    let toks = match lex(src) {
        Ok(t) => t,
        Err(e) => return (empty, vec![Diagnostic::at(e.code, path, e.span, e.message)]),
    };
    let eof = toks.last().cloned().unwrap_or(Token {
        tok: Tok::Eof,
        span: Span::point(1, 1),
    });
    let classes = toks.iter().map(|t| class_of(&t.tok)).collect();
    let len = toks.len().max(1);
    let mut p = Parser {
        path: path.to_string(),
        recover,
        faults: Vec::new(),
        partial: None,
        keyword_names: HashSet::new(),
        kerml: path.ends_with(".kerml"),
        last_short: None,
        last_ident: Span::point(1, 1),
        in_effect: false,
        statement_word: None,
        depth: 0,
        toks,
        classes,
        cur: Cursor::new(len),
        eof,
    };
    let mut roots = Vec::new();
    while !p.at_eof() {
        let before = p.pos();
        let span = p.span();
        match p.member(None) {
            Ok(m) => roots.push(m),
            Err(d) => {
                if !p.recover {
                    p.faults.push(*d);
                    break;
                }
                let fault = d.span.unwrap_or(span);
                p.faults.push(*d);
                let lost = p.skip_member(before, true);
                roots.push(p.poisoned_member(span, fault, lost));
            }
        }
    }
    (
        Model {
            path: path.to_string(),
            roots,
        },
        p.faults,
    )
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
        } else if matches!(p, ";" | ",") {
            Err(self.err_missing(&format!("{p:?}")))
        } else {
            Err(self.err_expected(p))
        }
    }
    /// A token the grammar asks for is not at the current token. The help
    /// proposes it there.
    fn err_expected(&self, token: &str) -> ParseError {
        self.err_expected_msg(
            token,
            format!("expected {token:?}, found {}", self.describe()),
        )
    }
    /// A fault with its own message, and a help that proposes the token at
    /// the current token.
    fn err_expected_msg(&self, token: &str, message: String) -> ParseError {
        let span = self.span();
        Box::new(self.diag(Code::ExpectedToken, message).suggest(
            span,
            format!("write {token:?} here"),
            token,
            insert_applicability(token),
        ))
    }
    /// A fault at the current token, with the default syntax code.
    fn err(&self, message: String) -> ParseError {
        self.err_code(Code::UnexpectedToken, message)
    }
    /// A fault at the current token.
    fn err_code(&self, code: Code, message: String) -> ParseError {
        Box::new(self.diag(code, message))
    }
    /// A fault at a place.
    fn err_at(&self, code: Code, span: Span, message: String) -> ParseError {
        Box::new(Diagnostic::at(code, self.path.clone(), span, message))
    }
    /// The diagnostic of a fault at the current token, not yet boxed, for
    /// a site that adds a note or a help first.
    fn diag(&self, code: Code, message: String) -> Diagnostic {
        Diagnostic::at(code, self.path.clone(), self.span(), message)
    }
    /// The diagnostic of a fault at a place, not yet boxed.
    fn diag_at(&self, code: Code, span: Span, message: String) -> Diagnostic {
        Diagnostic::at(code, self.path.clone(), span, message)
    }
    /// After a fault inside a member: skip to the end of that member. The
    /// member ends at its `;`, or before the `}` that closes its owner. A
    /// bracketed group on the way is skipped whole, by the verified
    /// `matching_close`. At the top level a stray `}` is skipped too. At
    /// least one token goes, so the parse makes progress. Returns the
    /// names the skipped run may have declared.
    fn skip_member(&mut self, start: usize, top: bool) -> Vec<String> {
        let from = self.pos();
        self.skip_member_tokens(start, top);
        self.lost_names(from, self.pos())
    }

    /// Names written after a kind word or `def` in a token run: what the
    /// run would have declared, had it parsed.
    fn lost_names(&self, from: usize, to: usize) -> Vec<String> {
        let mut out = Vec::new();
        for i in from..to {
            let Tok::Ident(w) = &self.token_at(i).tok else {
                continue;
            };
            if !(self.is_kind_word(w) || w == "def" || w == "package") {
                continue;
            }
            match &self.token_at(i.saturating_add(1)).tok {
                Tok::Ident(n) if !self.reserved(n) => out.push(n.clone()),
                Tok::Quoted(n) => out.push(n.clone()),
                _ => {}
            }
        }
        out
    }

    /// The element the member loop keeps after a fault: the partial whose
    /// header parsed, else a `Skipped` stub. Either is poisoned at the
    /// fault, and carries the names the skipped run may have declared.
    fn poisoned_member(&mut self, span: Span, fault: Span, lost: Vec<String>) -> Element {
        let mut el = self
            .partial
            .take()
            .unwrap_or_else(|| Element::new(Kind::Skipped, span));
        el.poisoned = Some(fault);
        el.lost = lost;
        el
    }

    /// Whether the current token can only start a member or end a body.
    /// A missing `;` before such a token is reported and the member is
    /// kept whole, nothing is skipped.
    fn member_starts(&self) -> bool {
        match self.peek() {
            Tok::Punct("}" | "#" | "@") | Tok::Eof | Tok::Block(_) => true,
            Tok::Ident(w) => {
                let w = w.as_str();
                VISIBILITY.contains(&w)
                    || self.is_kind_word(w)
                    || matches!(
                        w,
                        "package" | "library" | "standard" | "import" | "alias" | "doc" | "comment"
                    )
                    || (PREFIXES.contains(&w) && !TAIL_WORDS.contains(&w))
            }
            _ => false,
        }
    }

    fn skip_member_tokens(&mut self, start: usize, top: bool) {
        loop {
            let tok = self.peek().clone();
            match &tok {
                Tok::Eof => return,
                Tok::Punct(";") => {
                    self.bump();
                    return;
                }
                Tok::Punct("}") => {
                    if top || self.pos() == start {
                        self.bump();
                        if top {
                            return;
                        }
                    } else {
                        return;
                    }
                }
                Tok::Punct(open @ ("{" | "(" | "[")) => {
                    let open: &str = open;
                    let (o, c) = match open {
                        "(" => (Class::OpenParen, Class::CloseParen),
                        "[" => (Class::OpenBracket, Class::CloseBracket),
                        _ => (Class::OpenBrace, Class::CloseBrace),
                    };
                    match matching_close(&self.classes, self.cur.pos, o, c) {
                        Some(end) => {
                            while self.cur.pos <= end {
                                self.cur.bump();
                            }
                            if open == "{" {
                                // A body ends the member.
                                self.eat_punct(";");
                                return;
                            }
                        }
                        None => {
                            while !self.at_eof() {
                                self.bump();
                            }
                            return;
                        }
                    }
                }
                _ => {
                    self.bump();
                }
            }
        }
    }
    /// A close that is missing. When the statement or file ends first, the
    /// open is the root cause and a note points at it.
    fn expect_close(&mut self, close: &str, open: &str, open_span: Span) -> PResult<()> {
        if self.eat_punct(close) {
            return Ok(());
        }
        if matches!(self.peek(), Tok::Punct(";" | "}") | Tok::Eof) {
            let span = self.span();
            return Err(Box::new(
                self.diag(
                    Code::UnclosedBlock,
                    format!("expected {close:?}, found {}", self.describe()),
                )
                .note(
                    self.path.clone(),
                    open_span,
                    format!("the {open:?} opens here"),
                )
                .suggest(
                    span,
                    format!("write {close:?} here"),
                    close,
                    insert_applicability(close),
                ),
            ));
        }
        Err(self.err_code(
            Code::ExpressionSyntax,
            format!("expected {close:?}, found {}", self.describe()),
        ))
    }
    /// A missing token is reported where it belongs: right after the token
    /// before, not at the token found instead. The message names both.
    fn err_missing(&self, what: &str) -> ParseError {
        let (token, applicability) = missing_token(what);
        if self.cur.pos == 0 {
            let span = self.span();
            return self
                .diag(
                    Code::ExpectedToken,
                    format!("expected {what}, found {}", self.describe()),
                )
                .suggest(span, format!("write {token:?} here"), token, applicability)
                .into();
        }
        let span = self.prev_end();
        self.err_at(
            Code::ExpectedToken,
            span,
            format!(
                "expected {what} after {}, found {}",
                self.describe_prev(),
                self.describe()
            ),
        )
        .suggest(
            span,
            format!("write {token:?} after {}", self.describe_prev()),
            token,
            applicability,
        )
        .into()
    }
    /// The point right after the token before the current one.
    fn prev_end(&self) -> Span {
        let Some(i) = self.cur.pos.checked_sub(1) else {
            return self.span();
        };
        self.token_at(i).span.end()
    }
    /// The span from `start` through the token last consumed.
    fn since(&self, start: Span) -> Span {
        start.to(self.prev_end())
    }
    /// Record the name as written: the token last consumed.
    fn take_name_span(&mut self, el: &mut Element) {
        el.name_span = Some(self.last_ident);
        el.span = self.since(el.span);
    }
    fn describe_prev(&self) -> String {
        let Some(i) = self.cur.pos.checked_sub(1) else {
            return "start of file".into();
        };
        match &self.token_at(i).tok {
            Tok::Ident(s) | Tok::Quoted(s) => format!("{s:?}"),
            Tok::Number(s) => format!("number {s}"),
            Tok::Str(s) => format!("string {s:?}"),
            Tok::Block(_) => "block comment".into(),
            Tok::Punct(p) => format!("{p:?}"),
            Tok::Eof => "end of file".into(),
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

    /// Whether a word is a keyword of the file's grammar.
    fn reserved(&self, w: &str) -> bool {
        let table = if self.kerml {
            RESERVED_KERML
        } else {
            RESERVED_SYSML
        };
        table.binary_search(&w).is_ok()
    }

    /// A name: a plain word that is not a keyword, or a quoted name.
    fn ident(&mut self) -> PResult<String> {
        match self.peek().clone() {
            Tok::Ident(s) if self.reserved(&s) => {
                let span = self.span();
                let d = self
                    .diag(
                        Code::KeywordAsName,
                        format!("\"{s}\" is a keyword, not a name"),
                    )
                    .suggest(
                        span,
                        "quote it to use it as a name",
                        format!("'{s}'"),
                        Applicability::MaybeIncorrect,
                    );
                if !self.recover {
                    return Err(Box::new(d));
                }
                // The name is the fault, not each place it is written: a
                // later use of the same word refers to the same element.
                if self.keyword_names.insert(s.clone()) {
                    self.faults.push(d);
                }
                self.last_ident = self.span();
                self.bump();
                Ok(s)
            }
            Tok::Ident(s) | Tok::Quoted(s) => {
                self.last_ident = self.span();
                self.bump();
                Ok(s)
            }
            _ => Err(self.err_code(
                Code::ExpectedToken,
                format!("expected a name, found {}", self.describe()),
            )),
        }
    }

    /// A word, keyword or not.
    fn word(&mut self) -> PResult<String> {
        match self.peek().clone() {
            Tok::Ident(s) | Tok::Quoted(s) => {
                self.bump();
                Ok(s)
            }
            _ => Err(self.err_code(
                Code::ExpectedToken,
                format!("expected a word, found {}", self.describe()),
            )),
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
        Ok(QName {
            parts,
            chain: Vec::new(),
            span: self.since(span),
        })
    }

    /// A qualified name with an optional feature chain: `A::b.c.d`. The
    /// span covers the chain too.
    fn feature_path(&mut self) -> PResult<QName> {
        let mut name = self.qname()?;
        while self.is_punct(".") && matches!(self.peek_at(1), Tok::Ident(_) | Tok::Quoted(_)) {
            self.bump();
            let mut seg = self.ident()?;
            // `a.b.C::d`: a chain segment may be a qualified name.
            while self.is_punct("::") && matches!(self.peek_at(1), Tok::Ident(_) | Tok::Quoted(_)) {
                self.bump();
                seg.push_str("::");
                seg.push_str(&self.ident()?);
            }
            name.chain.push(seg);
        }
        name.span = self.since(name.span);
        Ok(name)
    }

    fn qname_list(&mut self, role: RefRole, el: &mut Element) -> PResult<()> {
        loop {
            let name = self.feature_path()?;
            el.refs.push(Reference {
                role: role.clone(),
                name,
            });
            if !self.eat_punct(",") {
                break;
            }
        }
        Ok(())
    }

    /// One level deeper. Past `MAX_DEPTH` the fault is `S009` at the
    /// current token, and the caller unwinds.
    fn descend(&mut self) -> PResult<()> {
        if self.depth >= MAX_DEPTH {
            return Err(self.err_code(
                Code::TooDeep,
                format!("nesting is deeper than {MAX_DEPTH} levels"),
            ));
        }
        self.depth = self.depth.saturating_add(1);
        Ok(())
    }

    fn ascend(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// One member of a package or of a body. `parent_kind` is the kind word
    /// of the enclosing element, when it has one.
    fn member(&mut self, parent_kind: Option<&str>) -> PResult<Element> {
        self.descend()?;
        let r = self.member_at_depth(parent_kind);
        self.ascend();
        r
    }

    fn member_at_depth(&mut self, parent_kind: Option<&str>) -> PResult<Element> {
        let span = self.span();
        self.partial = None;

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

        let mut el = if self.package_starts(0) {
            self.package()?
        } else if self.is_kw("import") {
            if visibility.is_none() {
                let span = self.span();
                let d = self
                    .diag(
                        Code::ImportNeedsVisibility,
                        "an import carries no visibility word".into(),
                    )
                    .suggest(
                        span,
                        "write \"private\" or \"public\" before it",
                        "private import",
                        Applicability::MaybeIncorrect,
                    );
                // In a recovering parse the import still counts, as
                // private: the names it brings are not follow-on faults.
                if !self.recover {
                    return Err(Box::new(d));
                }
                self.faults.push(d);
            }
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
        } else {
            self.feature(parent_kind)?
        };
        el.span = span.to(el.span);
        el.visibility = visibility;
        Ok(el)
    }

    /// Whether a package declaration starts at offset `n`: `package`,
    /// `library package` or `standard library package`, with prefix
    /// metadata allowed after `library`, SysML.xtext line 181.
    fn package_starts(&self, n: usize) -> bool {
        let mut i = n;
        if self.is_kw_at(i, "standard") {
            i = i.saturating_add(1);
            if !self.is_kw_at(i, "library") {
                return false;
            }
        }
        if self.is_kw_at(i, "library") {
            i = i.saturating_add(1);
            // `library #M package L`: skip the prefix metadata.
            while matches!(self.peek_at(i), Tok::Punct("#")) {
                i = i.saturating_add(2);
                while matches!(self.peek_at(i), Tok::Punct("::")) {
                    i = i.saturating_add(2);
                }
            }
        }
        self.is_kw_at(i, "package")
    }

    fn package(&mut self) -> PResult<Element> {
        let span = self.span();
        self.eat_kw("standard");
        let kind = if self.eat_kw("library") {
            Kind::LibraryPackage
        } else {
            Kind::Package
        };
        let mut el = Element::new(kind, span);
        // SysML.xtext line 187 `LibraryPackage`: prefix metadata after `library`.
        while self.eat_punct("#") {
            let name = self.qname()?;
            el.prefixes.push(format!("#{}", name.text()));
            el.refs.push(Reference {
                role: RefRole::Typing,
                name,
            });
        }
        if !self.eat_kw("package") {
            return Err(self.err_expected("package"));
        }
        el.name = Some(self.name_with_short()?);
        el.short_name = self.last_short.take();
        self.take_name_span(&mut el);
        if let Err(d) = self.body_or_semicolon(&mut el, Some("package")) {
            self.partial = Some(el);
            return Err(d);
        }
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
                return Err(self.err_code(
                    Code::ExpectedToken,
                    "expected \"*\" or \"**\" after \"::\" in import".into(),
                ));
            }
        }
        el.span = self.since(el.span);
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
        // SysML.xtext line 234 `AliasMember`: the name is optional.
        if !self.is_kw("for") {
            el.name = Some(self.name_with_short()?);
            el.short_name = self.last_short.take();
            self.take_name_span(&mut el);
        }
        if let Err(d) = self.alias_target(&mut el) {
            self.partial = Some(el);
            return Err(d);
        }
        Ok(el)
    }

    fn alias_target(&mut self, el: &mut Element) -> PResult<()> {
        if !self.eat_kw("for") {
            return Err(self.err_expected_msg("for", "expected \"for\" in alias".into()));
        }
        let name = self.qname()?;
        el.refs.push(Reference {
            role: RefRole::Target,
            name,
        });
        self.body_or_semicolon(el, Some("alias"))
    }

    fn doc(&mut self) -> PResult<Element> {
        let span = self.span();
        self.bump();
        let mut el = Element::new(Kind::Comment, span);
        if self.is_punct("<") {
            el.name = Some(self.name_with_short()?);
            el.short_name = self.last_short.take();
            self.take_name_span(&mut el);
        } else if let Tok::Ident(s) = self.peek() {
            if s != "locale" {
                el.name = Some(self.ident()?);
                self.take_name_span(&mut el);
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
            el.short_name = self.last_short.take();
            self.take_name_span(&mut el);
        } else if let Tok::Ident(s) = self.peek() {
            if s != "about" && s != "locale" {
                el.name = Some(self.ident()?);
                self.take_name_span(&mut el);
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
                    self.take_name_span(&mut el);
                }
            }
        }
        if !self.eat_kw("language") {
            return Err(self.err_expected_msg("language", "expected \"language\"".into()));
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
            _ => Err(self.err_code(
                Code::ExpectedToken,
                format!("expected a string, found {}", self.describe()),
            )),
        }
    }

    fn block(&mut self) -> PResult<String> {
        match self.peek().clone() {
            Tok::Block(s) => {
                self.bump();
                Ok(s)
            }
            _ => Err(self.err_code(
                Code::ExpectedToken,
                format!("expected a block comment, found {}", self.describe()),
            )),
        }
    }

    /// `<short> name` or `name`. With only a short name, that is the name.
    /// Otherwise the short name is stored in `self.last_short`.
    fn name_with_short(&mut self) -> PResult<String> {
        self.last_short = None;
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
            self.last_short = Some(short);
        }
        self.ident()
    }

    /// A definition, a usage or a relationship statement.
    fn feature(&mut self, parent_kind: Option<&str>) -> PResult<Element> {
        let span = self.span();
        let mut el = Element::new(Kind::Usage(String::new()), span);

        let in_expression_body = parent_kind.is_some_and(|pk| EXPRESSION_BODIES.contains(&pk));
        let in_control_body = parent_kind.is_some_and(|pk| CONTROL_BODIES.contains(&pk));
        if in_expression_body || in_control_body {
            let starts_expression = match self.peek() {
                Tok::Number(_) | Tok::Str(_) => true,
                Tok::Punct("(" | "{" | "-" | "+" | "~" | "*") => true,
                Tok::Punct(".") => matches!(self.peek_at(1), Tok::Number(_)),
                Tok::Ident(w) => {
                    EXPRESSION_STARTERS.contains(&w.as_str())
                        || (w == "if" && in_expression_body && !in_control_body)
                        || (in_expression_body && matches!(self.peek_at(1), Tok::Punct("}")))
                }
                _ => false,
            };
            if starts_expression {
                return self.expression_statement();
            }
        }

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
                    // `@reqInfo : RequirementInfo { }`: a named metadata usage.
                    if matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_))
                        && matches!(self.peek_at(1), Tok::Punct(":"))
                    {
                        el.name = Some(self.ident()?);
                        el.name_span = Some(self.last_ident);
                    }
                    self.eat_punct(":");
                    let name = self.qname()?;
                    el.span = self.since(el.span);
                    el.kind = Kind::Usage("metadata".into());
                    el.refs.push(Reference {
                        role: RefRole::Typing,
                        name,
                    });
                    if self.eat_kw("about") {
                        self.qname_list(RefRole::Target, &mut el)?;
                    }
                    self.body_or_semicolon(&mut el, Some("metadata usage"))?;
                    return Ok(el);
                }
                // A modifier word such as `timeslice` or `portion` is a name
                // when a declaration continues after it: `in timeslice : T;`.
                Tok::Ident(w)
                    if MODIFIER_PREFIXES.contains(&w.as_str())
                        && !self.reserved(w.as_str())
                        && matches!(self.peek_at(1), Tok::Punct(":" | ";" | "[" | "=")) =>
                {
                    break;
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

        // SysML.xtext line 181 `Package`: prefix metadata, then the
        // declaration. No other prefix word applies to a package.
        if self.package_starts(0) {
            if let Some(p) = el.prefixes.iter().find(|p| !p.starts_with('#')) {
                return Err(self.err(format!("\"{p}\" does not apply to a package")));
            }
            let mut pkg = self.package()?;
            pkg.prefixes.splice(0..0, el.prefixes);
            pkg.refs.splice(0..0, el.refs);
            return Ok(pkg);
        }

        // Kind word.
        if let Tok::Ident(s) = self.peek().clone() {
            if s == "use" && self.is_kw_at(1, "case") {
                self.bump();
                self.bump();
                self.after_kind(&mut el, "use case", parent_kind)?;
                return Ok(el);
            }
            if s == "enum" && !self.is_kw_at(1, "def") && !el.prefixes.is_empty() {
                // `enum` as a prefix is unusual; treat as the kind word.
            }
            if DEF_KINDS.contains(&s.as_str()) && self.is_kw_at(1, "def") {
                self.bump();
                self.after_kind(&mut el, &s, parent_kind)?;
                return Ok(el);
            }
            // KerML kind words are names in a SysML file: `inout ref type : T;`.
            if self.kerml && KERML_CLASSIFIERS.contains(&s.as_str()) {
                self.bump();
                if s == "assoc" {
                    self.eat_kw("struct");
                }
                el.kind = Kind::Definition(s.clone());
                self.after_kind_classifier(&mut el, parent_kind)?;
                return Ok(el);
            }
            if parent_kind == Some("metadata usage")
                && s != "ref"
                && (KERML_FEATURES.contains(&s.as_str()) || USAGE_KINDS.contains(&s.as_str()))
            {
                let span = self.span();
                return Err(Box::new(
                    self.diag(
                        Code::MetadataBodyRedefinesOnly,
                        format!("a metadata body holds redefinitions only, found \"{s}\""),
                    )
                    .suggest(
                        span,
                        format!("write \":>> name = value\", not \"{s} name = value\""),
                        ":>>",
                        Applicability::MaybeIncorrect,
                    ),
                ));
            }
            if self.kerml && KERML_FEATURES.contains(&s.as_str()) {
                self.bump();
                self.after_kind(&mut el, &s, parent_kind)?;
                return Ok(el);
            }
            if USAGE_KINDS.contains(&s.as_str()) {
                self.bump();
                if s == "succession" && self.eat_kw("flow") {
                    self.after_kind(&mut el, "succession flow", parent_kind)?;
                    return Ok(el);
                }
                self.after_kind(&mut el, &s, parent_kind)?;
                return Ok(el);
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
        let expression_allowed = in_expression_body || in_control_body;
        if let Tok::Ident(w) = self.peek() {
            // `in redefines ifTest;`: a relation word opens the relations of
            // an unnamed usage.
            if self.is_relation_word(w) && !matches!(w.as_str(), "then" | "first") {
                self.after_kind(&mut el, "", parent_kind)?;
                return Ok(el);
            }
        }
        // `<o2> Oxygen;`, `#tag <'OBJ-1'> 'Name' { }`: a short name, then the name.
        if self.is_punct("<") && matches!(self.peek_at(1), Tok::Ident(_) | Tok::Quoted(_)) {
            self.after_kind(&mut el, "", parent_kind)?;
            return Ok(el);
        }
        if matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_)) {
            let usage_follows = matches!(
                self.peek_at(1),
                Tok::Punct(";" | "=" | ":=" | ":" | ":>" | ":>>" | "::>" | "[" | "{")
            ) || self.is_kw_at(1, "default")
                || self.is_kw_at(1, "defined");
            if usage_follows || !expression_allowed {
                self.after_kind(&mut el, "", parent_kind)?;
                return Ok(el);
            }
        }

        // Prefix words alone, such as `objective { ... }` or `return : Real;`,
        // and a shorthand redefinition such as `:>> mass = 10;`.
        if matches!(self.peek(), Tok::Punct(":>>" | ":>" | "::>" | "="))
            || (!el.prefixes.is_empty() && matches!(self.peek(), Tok::Punct("{" | ";" | ":" | "=")))
        {
            self.after_kind(&mut el, "", parent_kind)?;
            return Ok(el);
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

    /// A `KerML` classifier: the kind is set, no `def` keyword follows.
    fn after_kind_classifier(
        &mut self,
        el: &mut Element,
        parent_kind: Option<&str>,
    ) -> PResult<()> {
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

    /// The part of a definition or usage after its kind word. The element
    /// stays with the caller: a body level holds one `Element`, not a copy
    /// in every frame of the descent.
    fn after_kind(
        &mut self,
        el: &mut Element,
        kind: &str,
        parent_kind: Option<&str>,
    ) -> PResult<()> {
        let is_def = self.eat_kw("def");
        self.after_kind_inner(el, kind, is_def, parent_kind)
    }

    fn after_kind_inner(
        &mut self,
        el: &mut Element,
        kind: &str,
        is_def: bool,
        parent_kind: Option<&str>,
    ) -> PResult<()> {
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
        // KerML.xtext line 981 `Invariant`: `inv true` or `inv false`.
        if kind == "inv" && (self.is_kw("true") || self.is_kw("false")) {
            let word = self.word()?;
            el.prefixes.push(word);
        }
        if self.is_punct("[") {
            self.balanced("[", "]")?;
        }
        // A reserved word such as `exit` or `do` is still a name when a
        // declaration continues after it: `step exit[1];`.
        let declaration_next = matches!(
            self.peek_at(1),
            Tok::Punct("[" | ":" | ";" | "{" | ":>" | ":>>" | "::>")
        );
        // `ref VerificationMethod::kind = (...)` in a metadata body: a
        // qualified name is the redefined feature, not a name. Pilot w3_p4.
        let metadata_redefinition = parent_kind == Some("metadata usage")
            && kind.is_empty()
            && matches!(self.peek(), Tok::Ident(_))
            && matches!(self.peek_at(1), Tok::Punct("::"));
        // `action send;` is an unnamed send node with an empty body. Pilot w3_p12.
        let empty_send = matches!(self.peek(), Tok::Ident(s) if s == "send")
            && matches!(self.peek_at(1), Tok::Punct(";" | "{"));
        let is_name = match self.peek() {
            Tok::Quoted(_) => true,
            Tok::Ident(_) if metadata_redefinition => false,
            Tok::Ident(s) => {
                (!self.is_relation_word(s) && !TAIL_WORDS.contains(&s.as_str()))
                    || (declaration_next
                        && !empty_send
                        && (SHORTHANDS.contains(&s.as_str())
                            || matches!(
                                s.as_str(),
                                "entry" | "exit" | "do" | "at" | "when" | "after" | "new"
                            )))
            }
            _ => false,
        };
        if is_name {
            {
                // `flow a.b to c.d`, `succession a then b`, `flow a to b`,
                // `binding a = b`: a connector end, not a name.
                let connector = matches!(
                    kind,
                    "succession" | "succession flow" | "flow" | "binding" | "message" | "connector"
                );
                // `flow a::b to c::d`: a qualified end. Pilot p2: syntax
                // accepted, the end then fails as not accessible.
                let end_follows = matches!(self.peek_at(1), Tok::Punct("."))
                    || ((kind == "transition" || connector)
                        && matches!(self.peek_at(1), Tok::Punct("::")))
                    || (connector
                        && (self.is_kw_at(1, "then")
                            || self.is_kw_at(1, "to")
                            || (kind == "binding" && matches!(self.peek_at(1), Tok::Punct("=")))));
                // KerML writes `succession a then b`. SysML needs `first`.
                if !self.kerml && kind == "succession" && self.is_kw_at(1, "then") {
                    let span = self.span();
                    let d = self
                        .diag(
                            Code::SuccessionNeedsFirst,
                            "a succession names its source without \"first\"".into(),
                        )
                        .suggest(
                            span,
                            "write \"first\" before the source: succession first a then b",
                            "first",
                            Applicability::MaybeIncorrect,
                        );
                    if !self.recover {
                        return Err(Box::new(d));
                    }
                    self.faults.push(d);
                }
                if end_follows {
                    el.span = self.since(el.span);
                    let name = self.feature_path()?;
                    el.refs.push(Reference {
                        role: RefRole::Target,
                        name,
                    });
                } else {
                    if let Some(end) = el.name.take() {
                        el.prefixes.push(format!("end:{end}"));
                    }
                    el.name = Some(self.name_with_short()?);
                    el.short_name = self.last_short.take();
                    self.take_name_span(el);
                }
            }
        } else if self.is_punct("<") {
            el.name = Some(self.name_with_short()?);
            el.short_name = self.last_short.take();
            self.take_name_span(el);
        } else if metadata_redefinition {
            let name = self.qname()?;
            el.refs.push(Reference {
                role: RefRole::Redefinition,
                name,
            });
            el.span = self.since(el.span);
        } else {
            el.span = self.since(el.span);
        }

        if let Err(d) = self.after_name(el, is_def, parent_kind) {
            // The header parsed: keep it, poisoned, so its names resolve.
            let span = el.span;
            self.partial = Some(std::mem::replace(el, Element::new(Kind::Skipped, span)));
            return Err(d);
        }
        Ok(())
    }

    /// The rest of a declaration after its name: relations, an owned end
    /// feature, the value, the tail and the body. On a fault the caller
    /// keeps the element as a poisoned partial, so its name still resolves.
    fn after_name(
        &mut self,
        el: &mut Element,
        is_def: bool,
        parent_kind: Option<&str>,
    ) -> PResult<()> {
        self.relations(el, is_def)?;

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
                        el.short_name = self.last_short.take();
                        self.take_name_span(el);
                    }
                    self.relations(el, is_def)?;
                }
            }
        }

        // Feature value. A SysML definition has none, SysML.xtext line 506.
        if self.is_punct("=") || self.is_punct(":=") || self.is_kw("default") {
            if is_def && !self.kerml {
                return Err(self.err_definition_relation());
            }
            if self.eat_kw("default") {
                if !self.eat_punct("=") {
                    self.eat_punct(":=");
                }
            } else {
                self.bump();
            }
            // A binding end may carry a multiplicity: `binding [1] a = [1] b;`.
            if self.is_punct("[") {
                self.balanced("[", "]")?;
            }
            el.value = Some(Box::new(self.expr()?));
        }

        // Connector and relationship tails: `connect a to b`, `by x`, `of X from a to b`.
        self.tail(el)?;

        let kind_name = match &el.kind {
            Kind::Definition(k) | Kind::Usage(k) => k.clone(),
            _ => String::new(),
        };
        let body_kind = if kind_name == "metadata" && !is_def {
            // Its body holds redefinitions only, see `member`.
            Some("metadata usage".to_string())
        } else if !kind_name.is_empty() {
            Some(kind_name)
        } else if let Some(p) = el.prefixes.first() {
            Some(p.clone())
        } else {
            parent_kind.map(str::to_string)
        };
        self.body_or_semicolon(el, body_kind.as_deref())?;
        if matches!(el.shorthand.as_deref(), Some("while" | "loop")) {
            self.loop_until(el)?;
        }
        Ok(())
    }

    /// `until expr ;` after a loop body, SysML.xtext line 1620
    /// `WhileLoopNode`. The condition is an expression member of the loop.
    fn loop_until(&mut self, el: &mut Element) -> PResult<()> {
        if !self.eat_kw("until") {
            return Ok(());
        }
        self.condition(el)?;
        self.expect_punct(";")
    }

    /// Typing, specialization, redefinition, subsetting, in any order.
    ///
    /// A `SysML` definition takes only `:>` or `specializes`, SysML.xtext
    /// line 506 `DefinitionDeclaration`. A `KerML` classifier also takes a
    /// multiplicity, KerML.xtext line 467. The multiplicity part comes
    /// before `ordered` and `nonunique`, SysML.xtext line 370.
    fn relations(&mut self, el: &mut Element, is_def: bool) -> PResult<()> {
        let sysml_def = is_def && !self.kerml;
        let mut ordered_seen = false;
        loop {
            if sysml_def && self.definition_refuses() {
                return Err(self.err_definition_relation());
            }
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
            } else if self.eat_punct("=>") || self.eat_kw("crosses") {
                // SysML.xtext line 419 `Crosses`, KerML.xtext line 619.
                self.qname_list(RefRole::Crossing, el)?;
            } else if self.is_kw("defined") && self.is_kw_at(1, "by") {
                self.bump();
                self.bump();
                self.qname_list(RefRole::Typing, el)?;
            } else if self.is_kw("typed") && self.is_kw_at(1, "by") {
                // KerML.xtext `TypedBy`. SysML.xtext line 395 has only
                // `:` and `defined by`.
                if !self.kerml {
                    return Err(self.err_kerml_only("typed by", "defined by"));
                }
                self.bump();
                self.bump();
                self.qname_list(RefRole::Typing, el)?;
            } else if self.is_kw("specializes") {
                // SysML.xtext line 407 `SubsetsKeyword`: a usage subsets,
                // only a definition specializes.
                if !self.kerml && !is_def {
                    return Err(self.err_kerml_only("specializes", "subsets"));
                }
                self.bump();
                self.qname_list(RefRole::Specialization, el)?;
            } else if self.eat_kw("subsets") {
                self.qname_list(RefRole::Subsetting, el)?;
            } else if self.eat_kw("redefines") {
                self.qname_list(RefRole::Redefinition, el)?;
            } else if self.eat_kw("references") {
                self.qname_list(RefRole::Subsetting, el)?;
            } else if self.eat_kw("subtype")
                || self.eat_kw("subclassifier")
                || self.eat_kw("conjugates")
                || self.eat_kw("conjugate")
            {
                self.qname_list(RefRole::Specialization, el)?;
            } else if self.eat_kw("unions")
                || self.eat_kw("intersects")
                || self.eat_kw("differences")
                || self.eat_kw("chains")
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
                if ordered_seen {
                    return Err(self.err_code(
                        Code::ExpectedToken,
                        "a multiplicity comes before \"ordered\" and \"nonunique\"".into(),
                    ));
                }
                self.balanced("[", "]")?;
            } else if self.is_kw("ordered") || self.is_kw("nonunique") {
                ordered_seen = true;
                self.bump();
            } else {
                break;
            }
        }

        Ok(())
    }

    /// Whether the current token opens a relation a `SysML` definition
    /// does not take: a typing, a multiplicity, a redefinition, a
    /// subsetting or a reference.
    fn definition_refuses(&self) -> bool {
        match self.peek() {
            Tok::Punct(":" | ":>>" | "::>" | "[" | "=>") => true,
            Tok::Ident(w) => {
                matches!(
                    w.as_str(),
                    "redefines" | "subsets" | "references" | "crosses"
                ) || (matches!(w.as_str(), "defined" | "typed") && self.is_kw_at(1, "by"))
            }
            _ => false,
        }
    }

    /// The fault for a relation a `SysML` definition does not take.
    fn err_definition_relation(&self) -> ParseError {
        let span = self.span();
        Box::new(
            self.diag(
                Code::ExpectedToken,
                format!(
                    "a definition takes \":>\" or \"specializes\" only, found {}",
                    self.describe()
                ),
            )
            .suggest(
                span,
                "write \":>\" to specialize another definition, or drop the relation",
                ":>",
                Applicability::MaybeIncorrect,
            ),
        )
    }

    /// The fault for a `KerML` relation word in a `SysML` file.
    fn err_kerml_only(&self, word: &str, instead: &str) -> ParseError {
        let span = self.span();
        Box::new(
            self.diag(
                Code::ExpectedToken,
                format!("\"{word}\" is a KerML relation, a SysML usage takes \"{instead}\""),
            )
            .suggest(
                span,
                format!("write \"{instead}\" here"),
                instead,
                Applicability::MaybeIncorrect,
            ),
        )
    }

    fn is_relation_word(&self, s: &str) -> bool {
        // KerML relation words are names in a SysML file: `attribute inverse;`.
        // Pilot p1: 0 issues.
        if !self.kerml
            && matches!(
                s,
                "typed"
                    | "subtype"
                    | "subclassifier"
                    | "unions"
                    | "intersects"
                    | "differences"
                    | "chains"
                    | "conjugates"
                    | "conjugate"
                    | "disjoint"
                    | "inverse"
                    | "featured"
            )
        {
            return false;
        }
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
                | "conjugate"
                | "disjoint"
                | "inverse"
                | "featured"
        )
    }

    /// Words after the name that reference other features, up to the body.
    /// The word that opens the tail must belong to the kind, see
    /// `tail_opens`. The tail is then scanned generically: qualified names
    /// become targets.
    fn tail(&mut self, el: &mut Element) -> PResult<()> {
        match self.peek() {
            Tok::Punct(";" | "{") | Tok::Eof => return Ok(()),
            // `do action effect : E then stateB;`: the `then` is the
            // transition's, not the effect's.
            Tok::Ident(w) if w == "then" && self.in_effect => return Ok(()),
            Tok::Ident(w) if self.tail_opens(el, w) => {}
            // `succession [1] entry then [*] middle;`: an end written as a
            // keyword, where the name slot took the multiplicity.
            Tok::Ident(_) | Tok::Quoted(_)
                if Self::is_connector_kind(el)
                    && (self.is_kw_at(1, "then")
                        || self.is_kw_at(1, "to")
                        || matches!(self.peek_at(1), Tok::Punct("." | "::"))) => {}
            // KerML.xtext line 842 `NaryConnectorDeclaration`: `connector c (a, b)`.
            Tok::Punct("(")
                if self.kerml && matches!(&el.kind, Kind::Usage(k) if k == "connector") => {}
            _ => return Err(self.err_missing("\";\" or \"{\"")),
        }
        self.scan_targets(el)
    }

    /// Whether the usage is a connector whose tail names its ends.
    fn is_connector_kind(el: &Element) -> bool {
        matches!(
            &el.kind,
            Kind::Usage(k) if matches!(
                k.as_str(),
                "succession" | "succession flow" | "flow" | "binding" | "message" | "connector"
                    | "interface" | "connection" | "allocation" | "transition"
            )
        )
    }

    /// Whether `word` opens the tail of `el`: each kind takes the words of
    /// its own grammar rule, named by its SysML.xtext line.
    fn tail_opens(&self, el: &Element, word: &str) -> bool {
        let kind = match &el.kind {
            Kind::Definition(_) => return false,
            Kind::Usage(k) => k.as_str(),
            _ => return TAIL_WORDS.contains(&word),
        };
        let prefix = |p: &str| {
            el.prefixes.iter().any(|q| q == p) || self.statement_word.as_deref() == Some(p)
        };
        match kind {
            // 1062 `ConnectionUsage`: `connect a to b`. 1153 `InterfaceUsage`
            // also takes the bare `a.p to b.q`.
            "connection" => word == "connect",
            "interface" => matches!(word, "connect" | "to"),
            // 140 `MetadataUsage`: `about` names the annotated elements.
            "metadata" => word == "about",
            // 1214 `AllocationUsage`: `allocate a to b`.
            "allocation" => word == "allocate",
            // 1018 `BindingConnectorAsUsage`: `bind a = b`.
            "binding" => matches!(word, "bind" | "of"),
            // 1283 `FlowDeclaration`, 1249 `MessageDeclaration`: `of P from a to b`,
            // `a to b`. KerML `flow` and `binding` take `of` too.
            "flow" | "succession flow" | "message" => matches!(word, "of" | "from" | "to"),
            // 1031 `SuccessionAsUsage`: `first a then b`. KerML `succession a then b`.
            "succession" => matches!(word, "first" | "then"),
            // 1854 `TransitionUsage`: `first a accept s if g do e then b`.
            "transition" => matches!(word, "first" | "accept" | "if" | "do" | "then"),
            // 1427 `ActionNode`: the shorthands `send`, `accept`, `assign`,
            // `if`, `while`, `for`, `loop`, `terminate`.
            "action" => SHORTHANDS.contains(&word) && word != "until",
            // 1832 `StateUsageBody`: `parallel` before the body.
            "state" => word == "parallel",
            // 2117 `SatisfyRequirementUsage`: `by` names the subject.
            "requirement" | "" => word == "by" && prefix("satisfy"),
            // KerML.xtext 836 `BinaryConnectorDeclaration`: `from a to b`.
            "connector" => matches!(word, "from" | "to"),
            _ => false,
        }
    }

    /// Consume tokens to the body or the semicolon at depth zero. Qualified
    /// names outside keywords become targets.
    fn scan_targets(&mut self, el: &mut Element) -> PResult<()> {
        let mut depth = 0usize;
        let mut last_word = String::new();
        loop {
            match self.peek() {
                Tok::Eof => {
                    let span = self.span();
                    return Err(Box::new(
                        self.diag(
                            Code::ExpectedToken,
                            "expected \";\" before the end of the file, in a statement".into(),
                        )
                        .suggest(
                            span,
                            "write \";\" here",
                            ";",
                            Applicability::MaybeIncorrect,
                        ),
                    ));
                }
                Tok::Punct(";") if depth == 0 => return Ok(()),
                Tok::Punct("{") if depth == 0 => return Ok(()),
                Tok::Punct("}") if depth == 0 => return Ok(()),
                // `do action effect : E then stateB;`: the `then` is the
                // transition's, not the effect's.
                Tok::Ident(w) if depth == 0 && w == "then" && self.in_effect => return Ok(()),
                Tok::Punct("(") if depth == 0 && last_word == "connect" => {
                    self.end_list(el)?;
                }
                // `message m of x : T = expr from a to b`: a value. In a
                // binding, `=` separates the two ends.
                Tok::Punct("=")
                    if depth == 0 && matches!(&el.kind, Kind::Usage(k) if k == "message") =>
                {
                    self.bump();
                    el.value = Some(Box::new(self.expr()?));
                }
                Tok::Punct("(" | "[" | "{") => {
                    depth = depth.saturating_add(1);
                    // A group inside a tail counts toward `MAX_DEPTH` too.
                    if self.depth.saturating_add(depth) > MAX_DEPTH {
                        return Err(self.err_code(
                            Code::TooDeep,
                            format!("nesting is deeper than {MAX_DEPTH} levels"),
                        ));
                    }
                    self.bump();
                }
                Tok::Punct(")" | "]" | "}") => {
                    depth = depth.saturating_sub(1);
                    self.bump();
                }
                Tok::Ident(w) if depth == 0 && w == "of" => {
                    // `flow of Fuel`, or `flow of fuel : Fuel`: a payload type.
                    last_word = w.clone();
                    self.bump();
                    // `of fuelCommand : FuelCommand`: the payload is a
                    // member, so `m.fuelCommand` resolves.
                    let mut payload = None;
                    if matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_))
                        && matches!(self.peek_at(1), Tok::Punct(":"))
                    {
                        let span = self.span();
                        let mut item = Element::new(Kind::Usage("item".into()), span);
                        item.name = Some(self.ident()?);
                        item.name_span = Some(self.last_ident);
                        self.bump();
                        payload = Some(item);
                    }
                    if matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_)) {
                        let name = self.qname()?;
                        if let Some(item) = payload.as_mut() {
                            item.refs.push(Reference {
                                role: RefRole::Typing,
                                name: name.clone(),
                            });
                        }
                        el.refs.push(Reference {
                            role: RefRole::Typing,
                            name,
                        });
                    }
                    if let Some(item) = payload {
                        el.members.push(item);
                    }
                }
                Tok::Ident(w)
                    if depth == 0 && matches!(w.as_str(), "when" | "after" | "at" | "if") =>
                {
                    // A time or change trigger, or a guard: an expression.
                    last_word = w.clone();
                    self.bump();
                    self.condition(el)?;
                }
                Tok::Ident(w) if depth == 0 && w == "do" && self.is_transition(el) => {
                    // The effect of a transition: an action member named `effect`.
                    last_word = w.clone();
                    self.bump();
                    let span = self.span();
                    if self.declaration_follows(0) {
                        let was = self.in_effect;
                        self.in_effect = true;
                        let effect = self.feature(None);
                        self.in_effect = was;
                        let mut effect = effect?;
                        effect.name.get_or_insert_with(|| "effect".into());
                        el.members.push(effect);
                    } else if let Tok::Ident(sh) = self.peek().clone() {
                        if SHORTHANDS.contains(&sh.as_str()) {
                            let mut effect = Element::new(Kind::Usage("action".into()), span);
                            effect.name = Some("effect".into());
                            effect.shorthand = Some(sh);
                            el.members.push(effect);
                        }
                    }
                }
                Tok::Ident(w) if depth == 0 && SHORTHANDS.contains(&w.as_str()) => {
                    last_word = w.clone();
                    if el.shorthand.is_none() && matches!(el.kind, Kind::Usage(_)) {
                        el.shorthand = Some(w.clone());
                    }
                    let accept = w == "accept";
                    let assign = w == "assign";
                    let send = w == "send";
                    self.bump();
                    let span = self.span();
                    if accept {
                        self.accept_payload(el)?;
                    }
                    // `action a assign x := expr;`, `action s send expr via p;`
                    if assign {
                        let name = self.feature_path()?;
                        el.refs.push(Reference {
                            role: RefRole::Target,
                            name,
                        });
                        self.expect_punct(":=")?;
                        el.value = Some(Box::new(self.expr()?));
                    }
                    if send
                        && !self.is_kw("via")
                        && !self.is_kw("to")
                        && !self.is_punct(";")
                        && !self.is_punct("{")
                        && !self.is_punct("}")
                    {
                        el.value = Some(Box::new(self.expr()?));
                    }
                    if accept && self.is_transition(el) {
                        // The trigger of a transition: an accept action named `accepter`.
                        let mut accepter = Element::new(Kind::Usage("action".into()), span);
                        accepter.name = Some("accepter".into());
                        accepter.shorthand = Some("accept".into());
                        el.members.push(accepter);
                    }
                }
                Tok::Quoted(_) if depth == 0 => {
                    self.end(el)?;
                }
                Tok::Ident(w)
                    if depth == 0
                        && ((!self.is_relation_word(w)
                            && !RELATIONSHIPS.contains(&w.as_str())
                            && !TAIL_WORDS.contains(&w.as_str())
                            && !PREFIXES.contains(&w.as_str())
                            && !self.is_kind_word(w))
                            || matches!(self.peek_at(1), Tok::Punct("::" | "."))) =>
                {
                    self.end(el)?;
                }
                Tok::Ident(w) => {
                    last_word = w.clone();
                    self.bump();
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    /// `accept name : Type`: the payload parameter the accept declares.
    /// The payload of an `accept`: `accept x : T`, `accept : T`, `accept T`,
    /// or `accept x after 10[s]`, a named payload with a trigger.
    fn accept_payload(&mut self, el: &mut Element) -> PResult<()> {
        let span = self.span();
        let named = matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_))
            && matches!(self.peek_at(1), Tok::Punct(":"));
        if named || self.is_punct(":") {
            let mut p = Element::new(Kind::Usage("item".into()), span);
            if named {
                p.name = Some(self.ident()?);
                p.name_span = Some(self.last_ident);
            }
            self.bump();
            let name = self.qname()?;
            p.refs.push(Reference {
                role: RefRole::Typing,
                name,
            });
            el.members.push(p);
            return Ok(());
        }
        if matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_))
            && (self.is_kw_at(1, "after") || self.is_kw_at(1, "when") || self.is_kw_at(1, "at"))
        {
            let mut p = Element::new(Kind::Usage("item".into()), span);
            p.name = Some(self.ident()?);
            el.members.push(p);
            return Ok(());
        }
        if let Tok::Ident(w) = self.peek() {
            if matches!(w.as_str(), "via" | "then" | "if" | "after" | "when" | "at") {
                return Ok(());
            }
        }
        // `accept Sig`: an unnamed payload typed by `Sig`.
        if matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_)) {
            let mut p = Element::new(Kind::Usage("item".into()), span);
            let name = self.qname()?;
            p.refs.push(Reference {
                role: RefRole::Typing,
                name,
            });
            el.members.push(p);
        }
        Ok(())
    }

    /// An expression inside a statement, kept as an expression member so the
    /// names in it are checked: `accept when expr`, `transition ... if guard`.
    fn condition(&mut self, el: &mut Element) -> PResult<()> {
        let span = self.span();
        let mut cond = Element::new(Kind::Relationship("expression".into()), span);
        cond.value = Some(Box::new(self.expr()?));
        el.members.push(cond);
        Ok(())
    }

    fn is_transition(&self, el: &Element) -> bool {
        matches!(&el.kind, Kind::Usage(k) | Kind::Relationship(k) if k == "transition")
    }

    /// One connector end or statement target: a feature path, or a declared
    /// end `name ::> path` or `name references path`, which also becomes an
    /// end member of the element.
    fn end(&mut self, el: &mut Element) -> PResult<()> {
        let declared =
            matches!(self.peek_at(1), Tok::Punct("::>")) || self.is_kw_at(1, "references");
        let span = self.span();
        let end_name = if declared {
            let n = self.ident()?;
            self.bump();
            Some((n, self.last_ident))
        } else {
            None
        };
        let name = self.feature_path()?;
        if let Some((n, name_span)) = end_name {
            let mut end = Element::new(Kind::Usage("end".into()), span);
            end.name = Some(n);
            end.name_span = Some(name_span);
            end.prefixes.push("end".into());
            end.refs.push(Reference {
                role: RefRole::Subsetting,
                name: name.clone(),
            });
            el.members.push(end);
        }
        el.refs.push(Reference {
            role: RefRole::Target,
            name,
        });
        Ok(())
    }

    /// `( end, end, ... )` after `connect`.
    fn end_list(&mut self, el: &mut Element) -> PResult<()> {
        self.expect_punct("(")?;
        loop {
            if self.is_punct("[") {
                self.balanced("[", "]")?;
            }
            if matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_)) {
                self.end(el)?;
            }
            if self.is_punct("[") {
                self.balanced("[", "]")?;
            }
            if !self.eat_punct(",") {
                break;
            }
        }
        self.expect_punct(")")?;
        Ok(())
    }

    /// A kind word at offset `n`, past any visibility or prefix words, so a
    /// usage declaration starts there.
    fn declaration_follows(&self, n: usize) -> bool {
        let mut i = n;
        loop {
            match self.peek_at(i) {
                Tok::Ident(w) if self.is_kind_word(w) => return true,
                Tok::Ident(w)
                    if VISIBILITY.contains(&w.as_str()) || PREFIXES.contains(&w.as_str()) =>
                {
                    i = i.saturating_add(1);
                }
                // `then timeslice t2 { }`: a modifier word, then a name.
                Tok::Ident(_) | Tok::Quoted(_) if i > n => return true,
                // `verify vmr :>> massRequirement;`: a name that is typed,
                // specialized, subset or redefined is declared here.
                Tok::Ident(_) | Tok::Quoted(_)
                    if matches!(
                        self.peek_at(i.saturating_add(1)),
                        Tok::Punct(":" | ":>" | ":>>" | "::>")
                    ) =>
                {
                    return true;
                }
                _ => return false,
            }
        }
    }

    /// A statement led by a relationship keyword. Its tokens are consumed up
    /// to the body or the semicolon. Qualified names inside become targets.
    fn relationship(&mut self, parent_kind: Option<&str>) -> PResult<Element> {
        let span = self.span();
        if let Tok::Ident(w) = self.peek() {
            if STATEMENT_PREFIXES.contains(&w.as_str()) && self.declaration_follows(1) {
                let word = w.clone();
                self.bump();
                let was = self.statement_word.replace(word.clone());
                let u = self.member(parent_kind);
                self.statement_word = was;
                let mut u = u?;
                if word == "loop" {
                    self.loop_until(&mut u)?;
                }
                u.prefixes.insert(0, word);
                return Ok(u);
            }
        }
        let word = self.word()?;
        let mut el = Element::new(Kind::Relationship(word.clone()), span);
        // `then accept sig after 10[SI::s];`: a step led by an action word.
        if matches!(word.as_str(), "then" | "first") {
            if let Tok::Ident(next) = self.peek() {
                if SHORTHANDS.contains(&next.as_str()) {
                    let step = self.relationship(parent_kind)?;
                    el.members.push(step);
                    return Ok(el);
                }
            }
        }
        match word.as_str() {
            // SysML.xtext line 55 `Dependency`: `dependency d from a to b`,
            // the name stands before `from`.
            "dependency"
                if self.is_punct("<")
                    || (matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_))
                        && self.is_kw_at(1, "from")) =>
            {
                el.name = Some(self.name_with_short()?);
                el.short_name = self.last_short.take();
                self.take_name_span(&mut el);
            }
            // `for x in expr { ... }`: the loop variable is a member.
            "for"
                if matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_))
                    && (self.is_kw_at(1, "in") || matches!(self.peek_at(1), Tok::Punct(":"))) =>
            {
                let var_span = self.span();
                let mut var = Element::new(Kind::Usage("attribute".into()), var_span);
                var.name = Some(self.ident()?);
                var.name_span = Some(self.last_ident);
                if self.eat_punct(":") {
                    let name = self.qname()?;
                    var.refs.push(Reference {
                        role: RefRole::Typing,
                        name,
                    });
                }
                if !self.eat_kw("in") {
                    return Err(self.err_expected("in"));
                }
                el.members.push(var);
                el.value = Some(Box::new(self.expr()?));
            }
            // `while expr { ... }`: the condition.
            "while" if !self.is_punct("{") => {
                el.value = Some(Box::new(self.expr()?));
            }
            // SysML.xtext line 1620 `WhileLoopNode`: `until` follows a
            // loop body, see `loop_until`. Alone it is a fault.
            "until" => {
                return Err(self.err_at(
                    Code::UnexpectedToken,
                    span,
                    "\"until\" stands without a loop body before it".into(),
                ));
            }
            // `if expr { ... } else { ... }`, `if expr action a; else action b;`.
            "if" => {
                el.value = Some(Box::new(self.expr()?));
                loop {
                    if self.is_punct("{") {
                        self.body(&mut el, Some("action"))?;
                    } else if self.declaration_follows(0) {
                        let m = self.member(Some("action"))?;
                        el.members.push(m);
                    }
                    if !self.eat_kw("else") {
                        break;
                    }
                }
                self.eat_punct(";");
                return Ok(el);
            }
            // `filter @Safety or @Security;`: an expression over each member.
            "filter" => {
                el.value = Some(Box::new(self.expr()?));
                self.eat_punct(";");
                return Ok(el);
            }
            // `assign target := expr;`
            "assign" => {
                el.shorthand = Some(word.clone());
                let name = self.feature_path()?;
                el.refs.push(Reference {
                    role: RefRole::Target,
                    name,
                });
                self.expect_punct(":=")?;
                el.value = Some(Box::new(self.expr()?));
                self.eat_punct(";");
                return Ok(el);
            }
            // `send expr via p to q;`
            "send" => {
                el.shorthand = Some(word.clone());
                if !self.is_kw("via") && !self.is_kw("to") && !self.is_punct(";") {
                    el.value = Some(Box::new(self.expr()?));
                }
            }
            // `accept x : T via p;`, `accept when expr;`
            "accept" => {
                el.shorthand = Some(word.clone());
                self.accept_payload(&mut el)?;
            }
            _ => {}
        }
        self.scan_targets(&mut el)?;
        // An expression such as `if a ? b else c` may end at the closing brace.
        if self.is_punct("}") {
            return Ok(el);
        }
        let body_kind = if EXPRESSION_BODIES.contains(&word.as_str())
            || CONTROL_BODIES.contains(&word.as_str())
        {
            Some(word.as_str())
        } else {
            parent_kind
        };
        self.body_or_semicolon(&mut el, body_kind)?;
        if matches!(word.as_str(), "while" | "loop") {
            self.loop_until(&mut el)?;
        }
        Ok(el)
    }

    fn expression_statement(&mut self) -> PResult<Element> {
        let span = self.span();
        let mut el = Element::new(Kind::Relationship("expression".into()), span);
        el.value = Some(Box::new(self.expr()?));
        self.eat_punct(";");
        Ok(el)
    }

    // ------------------------------------------------------------------
    // Expressions: the KerML expression grammar by precedence climbing.

    /// `ConditionalExpression`: `if c ? a else b`, or a binary expression.
    fn expr(&mut self) -> PResult<Expr> {
        if self.is_kw("if") {
            self.bump();
            let c = self.expr_bp(1)?;
            self.expect_punct("?")?;
            let a = self.expr()?;
            if !self.eat_kw("else") {
                return Err(self.err_code(
                    Code::ExpressionSyntax,
                    format!("expected \"else\", found {}", self.describe()),
                ));
            }
            let b = self.expr()?;
            return Ok(Expr::Conditional(Box::new(c), Box::new(a), Box::new(b)));
        }
        self.expr_bp(1)
    }

    /// The binding power of the infix or postfix operator at the cursor:
    /// left power, right power, and whether it is a classification test.
    fn infix(&self) -> Option<(String, u8, u8, bool)> {
        let (op, l, r, classify) = match self.peek() {
            Tok::Punct("??") => ("??", 1, 2, false),
            Tok::Ident(w) if w == "implies" => ("implies", 2, 3, false),
            Tok::Punct("|") => ("|", 3, 4, false),
            Tok::Ident(w) if w == "or" => ("or", 3, 4, false),
            Tok::Ident(w) if w == "xor" => ("xor", 4, 5, false),
            Tok::Punct("&") => ("&", 5, 6, false),
            Tok::Ident(w) if w == "and" => ("and", 5, 6, false),
            Tok::Punct("==") => ("==", 6, 7, false),
            Tok::Punct("!=") => ("!=", 6, 7, false),
            Tok::Punct("===") => ("===", 6, 7, false),
            Tok::Punct("!==") => ("!==", 6, 7, false),
            Tok::Ident(w) if w == "istype" => ("istype", 7, 8, true),
            Tok::Ident(w) if w == "hastype" => ("hastype", 7, 8, true),
            Tok::Punct("@") => ("@", 7, 8, true),
            Tok::Punct("@@") => ("@@", 7, 8, true),
            Tok::Ident(w) if w == "as" => ("as", 7, 8, true),
            Tok::Ident(w) if w == "meta" => ("meta", 7, 8, true),
            Tok::Punct("<") => ("<", 8, 9, false),
            Tok::Punct(">") => (">", 8, 9, false),
            Tok::Punct("<=") => ("<=", 8, 9, false),
            Tok::Punct(">=") => (">=", 8, 9, false),
            Tok::Punct("..") => ("..", 9, 10, false),
            Tok::Punct("+") => ("+", 10, 11, false),
            Tok::Punct("-") => ("-", 10, 11, false),
            Tok::Punct("*") => ("*", 11, 12, false),
            Tok::Punct("/") => ("/", 11, 12, false),
            Tok::Punct("%") => ("%", 11, 12, false),
            Tok::Punct("**") => ("**", 12, 12, false),
            Tok::Punct("^") => ("^", 12, 12, false),
            _ => return None,
        };
        Some((op.to_string(), l, r, classify))
    }

    fn expr_bp(&mut self, min_bp: u8) -> PResult<Expr> {
        self.descend()?;
        let r = self.expr_bp_at_depth(min_bp);
        self.ascend();
        r
    }

    fn expr_bp_at_depth(&mut self, min_bp: u8) -> PResult<Expr> {
        let mut lhs = self.unary()?;
        // KerMLExpressions.xtext line 167 `ClassificationExpression`: one
        // test or cast, and only an equality or a looser operator after it.
        let mut classified = false;
        // Line 245 `RangeExpression`: one `..` per level.
        let mut ranged = false;
        while let Some((op, lbp, rbp, classify)) = self.infix() {
            if lbp < min_bp {
                break;
            }
            if classified && lbp >= 7 {
                return Err(self.err_code(
                    Code::ExpressionSyntax,
                    format!(
                        "{} follows a classification test, which allows only \"==\" or a looser operator after it",
                        self.describe()
                    ),
                ));
            }
            if ranged && op == ".." {
                return Err(self.err_code(
                    Code::ExpressionSyntax,
                    "a second \"..\" in one range, a range has one".into(),
                ));
            }
            self.bump();
            if classify {
                let ty = self.qname()?;
                lhs = Expr::Classify(op, Some(Box::new(lhs)), ty);
                classified = true;
                continue;
            }
            ranged |= op == "..";
            let rhs = self.expr_bp(rbp)?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    /// `UnaryExpression` and `ExtentExpression`.
    fn unary(&mut self) -> PResult<Expr> {
        let op = match self.peek() {
            Tok::Punct("+") => Some("+"),
            Tok::Punct("-") => Some("-"),
            Tok::Punct("~") => Some("~"),
            Tok::Ident(w) if w == "not" => Some("not"),
            _ => None,
        };
        if let Some(op) = op {
            self.bump();
            let operand = self.unary()?;
            return Ok(Expr::Unary(op.to_string(), Box::new(operand)));
        }
        // A classification test on the self reference: `istype T`, `@ T`.
        if let Some((op, _, _, true)) = self.infix() {
            self.bump();
            return Ok(Expr::Classify(op, None, self.qname()?));
        }
        self.primary()
    }

    /// `PrimaryExpression`: a base expression and its postfix operators.
    fn primary(&mut self) -> PResult<Expr> {
        let grouped = self.is_punct("(");
        let mut e = self.base()?;
        loop {
            match self.peek() {
                Tok::Punct(".") => match self.peek_at(1) {
                    Tok::Punct("{") => {
                        self.bump();
                        let body = self.body_expression()?;
                        e = Expr::Collect(Box::new(e), body);
                    }
                    Tok::Ident(w) if w == "metadata" => {
                        if let Expr::Ref(q) = e {
                            self.bump();
                            self.bump();
                            e = Expr::Metadata(q);
                        } else {
                            return Err(self.err_code(
                                Code::ExpressionSyntax,
                                "\".metadata\" needs an element reference".into(),
                            ));
                        }
                    }
                    Tok::Ident(_) | Tok::Quoted(_) => {
                        self.bump();
                        let seg_start = self.span();
                        let mut seg = self.ident()?;
                        // `cu.charging::a`: a qualified segment. Pilot p6: 0 issues.
                        while self.is_punct("::")
                            && matches!(self.peek_at(1), Tok::Ident(_) | Tok::Quoted(_))
                        {
                            self.bump();
                            seg.push_str("::");
                            seg.push_str(&self.ident()?);
                        }
                        match e {
                            Expr::Ref(mut q) => {
                                q.chain.push(seg);
                                q.span = self.since(q.span);
                                e = Expr::Ref(q);
                            }
                            other => {
                                e = Expr::Chain(
                                    Box::new(other),
                                    QName {
                                        parts: vec![seg],
                                        chain: Vec::new(),
                                        span: self.since(seg_start),
                                    },
                                );
                            }
                        }
                    }
                    _ => break,
                },
                Tok::Punct(".?") => {
                    self.bump();
                    let body = self.body_expression()?;
                    e = Expr::Select(Box::new(e), body);
                }
                Tok::Punct("(") => match e {
                    Expr::Ref(q) if !grouped => {
                        let args = self.arguments()?;
                        e = Expr::Invoke(q, args);
                    }
                    other => {
                        e = other;
                        break;
                    }
                },
                Tok::Punct("#") if matches!(self.peek_at(1), Tok::Punct("(")) => {
                    self.bump();
                    let open_span = self.span();
                    self.bump();
                    let i = self.sequence()?;
                    self.expect_close(")", "(", open_span)?;
                    e = Expr::Index(Box::new(e), Box::new(i));
                }
                Tok::Punct("[") => {
                    let open_span = self.span();
                    self.bump();
                    let i = self.sequence()?;
                    self.expect_close("]", "[", open_span)?;
                    e = Expr::Bracket(Box::new(e), Box::new(i));
                }
                Tok::Punct("->") => {
                    self.bump();
                    let f = self.qname()?;
                    let arg = if self.is_punct("{") {
                        ArrowArg::Body(self.body_expression()?)
                    } else if self.is_punct("(") {
                        ArrowArg::Args(self.arguments()?)
                    } else if matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_)) {
                        ArrowArg::Function(self.qname()?)
                    } else {
                        return Err(self.err_code(
                            Code::ExpressionSyntax,
                            format!(
                                "expected a body, arguments or a function after \"->\", found {}",
                                self.describe()
                            ),
                        ));
                    };
                    e = Expr::Arrow(Box::new(e), f, arg);
                }
                _ => break,
            }
        }
        Ok(e)
    }

    /// `BaseExpression`.
    fn base(&mut self) -> PResult<Expr> {
        match self.peek().clone() {
            Tok::Number(n) => {
                self.bump();
                Ok(if n.contains('.') || n.contains('e') {
                    Expr::Real(n)
                } else {
                    Expr::Int(n)
                })
            }
            Tok::Punct(".") if matches!(self.peek_at(1), Tok::Number(_)) => {
                self.bump();
                let n = match self.bump().tok {
                    Tok::Number(n) => n,
                    _ => String::new(),
                };
                Ok(Expr::Real(format!("0.{n}")))
            }
            Tok::Str(s) => {
                self.bump();
                Ok(Expr::Str(s))
            }
            Tok::Punct("*") => {
                self.bump();
                Ok(Expr::Infinity)
            }
            Tok::Punct("(") => {
                let open_span = self.span();
                self.bump();
                if self.eat_punct(")") {
                    return Ok(Expr::Null);
                }
                let e = self.sequence()?;
                self.expect_close(")", "(", open_span)?;
                Ok(e)
            }
            Tok::Punct("{") => Ok(Expr::Body(self.body_expression()?)),
            Tok::Ident(w) => match w.as_str() {
                "null" => {
                    self.bump();
                    Ok(Expr::Null)
                }
                "true" => {
                    self.bump();
                    Ok(Expr::Bool(true))
                }
                "false" => {
                    self.bump();
                    Ok(Expr::Bool(false))
                }
                "new" => {
                    self.bump();
                    let t = self.qname()?;
                    let args = self.arguments()?;
                    Ok(Expr::New(t, args))
                }
                "all" if matches!(self.peek_at(1), Tok::Ident(_) | Tok::Quoted(_)) => {
                    self.bump();
                    Ok(Expr::All(self.qname()?))
                }
                "if" | "else" | "implies" | "or" | "xor" | "and" | "istype" | "hastype" | "as"
                | "meta" | "in" | "then" => Err(self.err_code(
                    Code::ExpressionSyntax,
                    format!("unexpected {} in an expression", self.describe()),
                )),
                _ => self.reference(),
            },
            Tok::Quoted(_) | Tok::Punct("$") => self.reference(),
            _ => Err(self.err_code(
                Code::ExpressionSyntax,
                format!("expected an expression, found {}", self.describe()),
            )),
        }
    }

    /// A feature reference or an invocation.
    fn reference(&mut self) -> PResult<Expr> {
        let q = self.qname()?;
        if self.is_punct("(") {
            let args = self.arguments()?;
            return Ok(Expr::Invoke(q, args));
        }
        Ok(Expr::Ref(q))
    }

    /// `( args )` with positional or named arguments.
    fn arguments(&mut self) -> PResult<Vec<Arg>> {
        let open_span = self.span();
        self.expect_punct("(")?;
        let mut args = Vec::new();
        if self.eat_punct(")") {
            return Ok(args);
        }
        loop {
            let named = matches!(self.peek(), Tok::Ident(_) | Tok::Quoted(_))
                && matches!(self.peek_at(1), Tok::Punct("="));
            if named {
                let name = self.ident()?;
                self.bump();
                args.push(Arg::Named(name, self.expr()?));
            } else {
                args.push(Arg::Positional(self.expr()?));
            }
            if self.eat_punct(",") {
                if self.is_punct(")") {
                    break;
                }
                continue;
            }
            break;
        }
        self.expect_close(")", "(", open_span)?;
        Ok(args)
    }

    /// `SequenceExpression`: one expression, or several joined by `,`.
    fn sequence(&mut self) -> PResult<Expr> {
        let first = self.expr()?;
        if !self.is_punct(",") {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.eat_punct(",") {
            if matches!(self.peek(), Tok::Punct(")" | "]")) {
                break;
            }
            items.push(self.expr()?);
        }
        Ok(Expr::Sequence(items))
    }

    /// `{ in a; in b : T; result }`: members, then a result expression.
    fn body_expression(&mut self) -> PResult<Body> {
        let span = self.span();
        let mut holder = Element::new(Kind::Usage("expr".into()), span);
        self.body(&mut holder, Some("expr"))?;
        let mut members = holder.members;
        let result = match members.last() {
            Some(m) if m.kind == Kind::Relationship("expression".into()) && m.value.is_some() => {
                members.pop().and_then(|m| m.value)
            }
            _ => None,
        };
        Ok(Body { members, result })
    }

    /// Consume a bracketed group from its opening token to its matching
    /// close. The match is computed by the verified `matching_close`.
    fn balanced(&mut self, open: &str, close: &str) -> PResult<()> {
        if !self.is_punct(open) {
            return Err(self.err_expected(open));
        }
        let start = self.cur.pos;
        let open_span = self.span();
        let (o, c) = match open {
            "(" => (Class::OpenParen, Class::CloseParen),
            "[" => (Class::OpenBracket, Class::CloseBracket),
            _ => (Class::OpenBrace, Class::CloseBrace),
        };
        if start >= self.classes.len() || self.classes.get(start) != Some(&o) {
            return Err(self.err_expected(open));
        }
        match matching_close(&self.classes, start, o, c) {
            Some(end) => {
                // Every level inside the group counts toward `MAX_DEPTH`,
                // as a parsed level would.
                let mut inner = 0usize;
                while self.cur.pos < end {
                    match self.classes.get(self.cur.pos) {
                        Some(Class::OpenParen | Class::OpenBracket | Class::OpenBrace) => {
                            inner = inner.saturating_add(1);
                            if self.depth.saturating_add(inner) > MAX_DEPTH {
                                return Err(self.err_code(
                                    Code::TooDeep,
                                    format!("nesting is deeper than {MAX_DEPTH} levels"),
                                ));
                            }
                        }
                        Some(Class::CloseParen | Class::CloseBracket | Class::CloseBrace) => {
                            inner = inner.saturating_sub(1);
                        }
                        _ => {}
                    }
                    self.cur.bump();
                }
                self.cur.bump();
                Ok(())
            }
            None => Err(Box::new(
                self.diag_at(
                    Code::UnclosedBlock,
                    self.eof.span,
                    format!("expected {close:?}, found end of file"),
                )
                .note(
                    self.path.clone(),
                    open_span,
                    format!("the {open:?} opens here"),
                )
                .suggest(
                    self.eof.span,
                    format!("write {close:?} here"),
                    close,
                    insert_applicability(close),
                ),
            )),
        }
    }

    fn body_or_semicolon(&mut self, el: &mut Element, kind: Option<&str>) -> PResult<()> {
        if self.is_punct("{") {
            self.body(el, kind)?;
            self.eat_punct(";");
            Ok(())
        } else if self.eat_punct(";") {
            Ok(())
        } else if self.in_effect && self.is_kw("then") {
            // The effect of a transition ends where its `then` starts.
            Ok(())
        } else if self.recover && self.member_starts() {
            // The member is whole, only its `;` is missing: report that
            // and go on at the next member, nothing is lost.
            let d = self.err_missing("\";\"");
            self.faults.push(*d);
            Ok(())
        } else {
            Err(self.err_missing("\";\" or \"{\""))
        }
    }

    fn body(&mut self, el: &mut Element, kind: Option<&str>) -> PResult<()> {
        let open_span = self.span();
        self.expect_punct("{")?;
        el.has_body = true;
        loop {
            if self.eat_punct("}") {
                return Ok(());
            }
            if self.at_eof() {
                let span = self.span();
                let d = self
                    .diag(
                        Code::UnclosedBlock,
                        "expected \"}\", found end of file".into(),
                    )
                    .note(self.path.clone(), open_span, "the \"{\" opens here")
                    .suggest(
                        span,
                        "write \"}\" here",
                        "}",
                        Applicability::MachineApplicable,
                    );
                if self.recover {
                    // The owner is poisoned: what it holds is unknown.
                    el.poisoned = Some(d.span.unwrap_or(open_span));
                    self.faults.push(d);
                    return Ok(());
                }
                return Err(Box::new(d));
            }
            let before = self.pos();
            let span = self.span();
            match self.member(kind) {
                Ok(m) => {
                    if self.pos() == before {
                        let d = self.err(format!("unexpected {}", self.describe()));
                        if !self.recover {
                            return Err(d);
                        }
                        self.faults.push(*d);
                        self.bump();
                    } else {
                        el.members.push(m);
                    }
                }
                Err(d) => {
                    if !self.recover {
                        return Err(d);
                    }
                    let fault = d.span.unwrap_or(span);
                    self.faults.push(*d);
                    let lost = self.skip_member(before, false);
                    el.members.push(self.poisoned_member(span, fault, lost));
                }
            }
        }
    }
}

/// How far to trust the insertion of a token. A `;` or `}` is the common
/// repair and a tool may write it. Any other token is a guess.
fn insert_applicability(token: &str) -> Applicability {
    if matches!(token, ";" | "}") {
        Applicability::MachineApplicable
    } else {
        Applicability::MaybeIncorrect
    }
}

/// The token a missing-token message asks for, and how far to trust its
/// insertion. `";" or "{"` asks for either: `;` is the common one, so the
/// insertion is a guess.
fn missing_token(what: &str) -> (&'static str, Applicability) {
    match what {
        "\";\"" => (";", Applicability::MachineApplicable),
        "\",\"" => (",", Applicability::MaybeIncorrect),
        _ => (";", Applicability::MaybeIncorrect),
    }
}
