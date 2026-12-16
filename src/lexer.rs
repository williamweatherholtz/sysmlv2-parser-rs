//! Tokens of the `SysML` v2 textual notation. Line notes `//` and multiline
//! notes `//* ... */` are dropped. Block comments `/* ... */` are kept,
//! because `doc` and `comment` carry them.
//!
//! The character position is a `TextPos` from the verified kernel: its
//! `advance` is proved to move the index by one and keep line and column
//! consistent with the characters consumed.

use crate::ast::Span;
use scanml_verified::TextPos;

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
    /// Where it starts.
    pub span: Span,
}

/// A fault in the character stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    /// Where the fault is.
    pub span: Span,
    /// What is wrong.
    pub message: String,
}

const PUNCT: &[&str] = &[
    "===", "!==", "::>", ":>>", "::", ":>", ":=", "->", "=>", "==", "!=", "<=", ">=", "..", "**",
    "&&", "||", "@@", "??", ".?", "{", "}", "(", ")", "[", "]", ";", ",", ":", "=", "<", ">", "+",
    "-", "*", "/", "%", "^", "!", "~", "@", "#", "$", ".", "?", "|", "&",
];

struct Cursor<'a> {
    chars: &'a [char],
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

    fn span(&self) -> Span {
        Span {
            line: self.pos.line,
            col: self.pos.col,
        }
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

    /// Consume up to and including `end`. `None` when the text ends first.
    fn skip_through(&mut self, end: &str) -> Option<()> {
        loop {
            self.here()?;
            if self.starts_with(end) {
                self.advance_n(end.chars().count());
                return Some(());
            }
            self.advance();
        }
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

/// Split a source text into tokens. The last token is always `Tok::Eof`.
pub fn lex(src: &str) -> Result<Vec<Token>, LexError> {
    let chars: Vec<char> = src.chars().collect();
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
            if cur.skip_through("*/").is_none() {
                return Err(LexError {
                    span,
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
            if cur.skip_through("*/").is_none() {
                return Err(LexError {
                    span,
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
                span,
            });
            continue;
        }

        if c == '"' {
            cur.advance();
            let mut s = String::new();
            loop {
                let Some(d) = cur.here() else {
                    return Err(LexError {
                        span,
                        message: "string is not closed".into(),
                    });
                };
                if d == '\\' {
                    if let Some(e) = cur.at(1) {
                        s.push(d);
                        s.push(e);
                        cur.advance_n(2);
                        continue;
                    }
                }
                cur.advance();
                if d == '"' {
                    break;
                }
                s.push(d);
            }
            out.push(Token {
                tok: Tok::Str(s),
                span,
            });
            continue;
        }

        if c == '\'' {
            cur.advance();
            let mut s = String::new();
            loop {
                let Some(d) = cur.here() else {
                    return Err(LexError {
                        span,
                        message: "quoted name is not closed".into(),
                    });
                };
                if d == '\n' {
                    return Err(LexError {
                        span,
                        message: "quoted name is not closed".into(),
                    });
                }
                cur.advance();
                if d == '\'' {
                    break;
                }
                s.push(d);
            }
            out.push(Token {
                tok: Tok::Quoted(s),
                span,
            });
            continue;
        }

        if c.is_alphabetic() || c == '_' {
            let s = cur.take_while(|c| c.is_alphanumeric() || c == '_');
            out.push(Token {
                tok: Tok::Ident(s),
                span,
            });
            continue;
        }

        if c.is_ascii_digit() {
            let mut s = cur.take_while(|c| c.is_ascii_digit());
            // A decimal fraction, but not the `..` range operator.
            if cur.here() == Some('.') && cur.at(1).is_some_and(|d| d.is_ascii_digit()) {
                cur.advance();
                s.push('.');
                s.push_str(&cur.take_while(|c| c.is_ascii_digit()));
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
                    s.push_str(&cur.take_while(|c| c.is_ascii_digit()));
                }
            }
            out.push(Token {
                tok: Tok::Number(s),
                span,
            });
            continue;
        }

        match PUNCT.iter().find(|p| cur.starts_with(p)) {
            Some(p) => {
                cur.advance_n(p.chars().count());
                out.push(Token {
                    tok: Tok::Punct(p),
                    span,
                });
            }
            None => {
                return Err(LexError {
                    span,
                    message: format!("unexpected character {c:?}"),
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
