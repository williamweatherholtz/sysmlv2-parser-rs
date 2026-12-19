//! Tokens of the `SysML` v2 textual notation. Line notes `//` and multiline
//! notes `//* ... */` are dropped. Block comments `/* ... */` are kept,
//! because `doc` and `comment` carry them.
//!
//! The character position is a `TextPos` from the verified kernel: its
//! `advance` is proved to move the index by one and keep line and column
//! consistent with the characters consumed. The scans that end a string, a
//! quoted name, a comment and a digit run come from the same kernel, each
//! proved equal to its one-line definition.

use crate::ast::Span;
use crate::diag::Code;
use scanml_verified::{digits_end, pair_end, quoted_close, string_close, TextPos};

/// One token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tok {
    /// A word: a keyword or a plain name.
    Ident(String),
    /// A quoted name such as `'provide power'`. Never a keyword.
    Quoted(String),
    /// A number literal, as written.
    Number(String),
    /// A string literal without its quotes.
    Str(String),
    /// A `/* ... */` comment body, with the delimiters.
    Block(String),
    /// Punctuation or an operator.
    Punct(&'static str),
    /// The end of the file. Always the last token.
    Eof,
}

/// A token with its position.
#[derive(Debug, Clone)]
pub struct Token {
    /// The token.
    pub tok: Tok,
    /// Where it is: from its first character to one past its last.
    pub span: Span,
}

/// A fault in the character stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    /// The class of fault.
    pub code: Code,
    /// The character the fault is at.
    pub span: Span,
    /// What is wrong.
    pub message: String,
}

impl std::fmt::Display for LexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}:{}: [{}] {}",
            self.span.line,
            self.span.col,
            self.code.id(),
            self.message
        )
    }
}

impl std::error::Error for LexError {}

const PUNCT: &[&str] = &[
    "===", "!==", "::>", ":>>", "::", ":>", ":=", "->", "=>", "==", "!=", "<=", ">=", "..", "**",
    "&&", "||", "@@", "??", ".?", "{", "}", "(", ")", "[", "]", ";", ",", ":", "=", "<", ">", "+",
    "-", "*", "/", "%", "^", "!", "~", "@", "#", "$", ".", "?", "|", "&",
];

struct Cursor<'a> {
    chars: &'a Vec<char>,
    pos: TextPos,
}

impl Cursor<'_> {
    fn at(&self, n: usize) -> Option<char> {
        self.pos
            .i
            .checked_add(n)
            .and_then(|i| self.chars.get(i))
            .copied()
    }

    fn here(&self) -> Option<char> {
        self.chars.get(self.pos.i).copied()
    }

    /// The current position as a point.
    fn span(&self) -> Span {
        Span::point(self.pos.line, self.pos.col)
    }

    /// The span from `start` to the current position.
    fn since(&self, start: Span) -> Span {
        start.to(self.span())
    }

    /// Consume the current character. Does nothing at the end.
    fn advance(&mut self) {
        if let Some(c) = self.here() {
            if self.pos.i < usize::MAX && self.pos.line < usize::MAX && self.pos.col < usize::MAX {
                self.pos.advance(c);
            }
        }
    }

    fn advance_n(&mut self, n: usize) {
        for _ in 0..n {
            self.advance();
        }
    }

    fn starts_with(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(k, c)| self.at(k) == Some(c))
    }

    /// Consume up to and including the first `a` `b` pair. `None` when the
    /// text ends first.
    fn skip_through_pair(&mut self, a: char, b: char) -> Option<()> {
        let e = pair_end(self.chars, self.pos.i, a, b)?;
        self.advance_n(e.saturating_sub(self.pos.i));
        Some(())
    }

    /// Consume the characters up to `end`, which is at or after the position.
    fn take_to(&mut self, end: usize) -> String {
        let s: String = self
            .chars
            .get(self.pos.i..end)
            .unwrap_or_default()
            .iter()
            .collect();
        self.advance_n(end.saturating_sub(self.pos.i));
        s
    }

    /// Consume a run of ASCII digits.
    fn take_digits(&mut self) -> String {
        let e = digits_end(self.chars, self.pos.i);
        self.take_to(e)
    }

    fn take_while(&mut self, f: impl Fn(char) -> bool) -> String {
        let mut s = String::new();
        while let Some(c) = self.here() {
            if !f(c) {
                break;
            }
            s.push(c);
            self.advance();
        }
        s
    }
}

/// The one-character span at `p`.
const fn one_char(p: Span) -> Span {
    Span::range(p.line, p.col, p.line, p.col.saturating_add(1))
}

/// Split a source text into tokens. The last token is always `Tok::Eof`.
pub fn lex(src: &str) -> Result<Vec<Token>, LexError> {
    // A byte order mark from a Windows editor is not part of the text.
    // Editors count columns after it, so it is dropped before the walk.
    let chars: Vec<char> = src
        .strip_prefix('\u{feff}')
        .unwrap_or(src)
        .chars()
        .collect();
    let mut out = Vec::new();
    let mut cur = Cursor {
        chars: &chars,
        pos: TextPos::start(),
    };

    while let Some(c) = cur.here() {
        let span = cur.span();

        if c.is_whitespace() {
            cur.advance();
            continue;
        }

        // `//* ... */` is a multiline note, dropped like a line note.
        if cur.starts_with("//*") {
            cur.advance_n(3);
            if cur.skip_through_pair('*', '/').is_none() {
                return Err(LexError {
                    code: Code::UnclosedNote,
                    span: one_char(span),
                    message: "multiline note is not closed".into(),
                });
            }
            continue;
        }

        if cur.starts_with("//") {
            cur.take_while(|c| c != '\n');
            continue;
        }

        if cur.starts_with("/*") {
            let start = cur.pos.i;
            cur.advance_n(2);
            if cur.skip_through_pair('*', '/').is_none() {
                return Err(LexError {
                    code: Code::UnclosedComment,
                    span: one_char(span),
                    message: "block comment is not closed".into(),
                });
            }
            let text: String = chars
                .get(start..cur.pos.i)
                .unwrap_or_default()
                .iter()
                .collect();
            out.push(Token {
                tok: Tok::Block(text),
                span: cur.since(span),
            });
            continue;
        }

        if c == '"' {
            cur.advance();
            let Some(e) = string_close(&chars, cur.pos.i) else {
                return Err(LexError {
                    code: Code::UnclosedString,
                    span: one_char(span),
                    message: "string is not closed".into(),
                });
            };
            let s = cur.take_to(e);
            cur.advance();
            out.push(Token {
                tok: Tok::Str(s),
                span: cur.since(span),
            });
            continue;
        }

        if c == '\'' {
            cur.advance();
            let Some(e) = quoted_close(&chars, cur.pos.i) else {
                return Err(LexError {
                    code: Code::UnclosedQuotedName,
                    span: one_char(span),
                    message: "quoted name is not closed".into(),
                });
            };
            let s = cur.take_to(e);
            cur.advance();
            out.push(Token {
                tok: Tok::Quoted(s),
                span: cur.since(span),
            });
            continue;
        }

        // `ID` in KerMLExpressions.xtext: ASCII letters, digits and `_`.
        // Any other letter belongs in a quoted name.
        if c.is_ascii_alphabetic() || c == '_' {
            let s = cur.take_while(|c| c.is_ascii_alphanumeric() || c == '_');
            if let Some(more) = cur.here().filter(|c| c.is_alphanumeric()) {
                return Err(LexError {
                    code: Code::UnexpectedChar,
                    span: one_char(cur.span()),
                    message: format!(
                        "\"{}\" is not an ASCII letter, a name holds only ASCII letters, digits and \"_\"",
                        more.escape_default()
                    ),
                });
            }
            out.push(Token {
                tok: Tok::Ident(s),
                span: cur.since(span),
            });
            continue;
        }
        if c.is_alphabetic() {
            return Err(LexError {
                code: Code::UnexpectedChar,
                span: one_char(span),
                message: format!(
                    "\"{}\" is not an ASCII letter, a name holds only ASCII letters, digits and \"_\"",
                    c.escape_default()
                ),
            });
        }

        if c.is_ascii_digit() {
            let mut s = cur.take_digits();
            // A decimal fraction, but not the `..` range operator.
            if cur.here() == Some('.') && cur.at(1).is_some_and(|d| d.is_ascii_digit()) {
                cur.advance();
                s.push('.');
                s.push_str(&cur.take_digits());
            }
            // An exponent: `1e5`, `2.5E-3`.
            if matches!(cur.here(), Some('e' | 'E')) {
                let signed = matches!(cur.at(1), Some('+' | '-'));
                let digit_at = if signed { 2 } else { 1 };
                if cur.at(digit_at).is_some_and(|d| d.is_ascii_digit()) {
                    if let Some(e) = cur.here() {
                        s.push(e);
                    }
                    cur.advance();
                    if signed {
                        if let Some(sign) = cur.here() {
                            s.push(sign);
                        }
                        cur.advance();
                    }
                    s.push_str(&cur.take_digits());
                }
            }
            out.push(Token {
                tok: Tok::Number(s),
                span: cur.since(span),
            });
            continue;
        }

        match PUNCT.iter().find(|p| cur.starts_with(p)) {
            Some(p) => {
                cur.advance_n(p.chars().count());
                out.push(Token {
                    tok: Tok::Punct(p),
                    span: cur.since(span),
                });
            }
            None => {
                return Err(LexError {
                    code: Code::UnexpectedChar,
                    span: one_char(span),
                    message: format!("unexpected character \"{}\"", c.escape_default()),
                });
            }
        }
    }
    out.push(Token {
        tok: Tok::Eof,
        span: cur.span(),
    });
    Ok(out)
}
