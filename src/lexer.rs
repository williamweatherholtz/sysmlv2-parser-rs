//! Tokens of the SysML v2 textual notation. Line comments are dropped.
//! Block comments are kept, because `doc` and `comment` carry them.

use crate::ast::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tok {
    Ident(String),
    Number(String),
    Str(String),
    Block(String),
    Punct(&'static str),
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub span: Span,
    pub message: String,
}

const PUNCT: &[&str] = &[
    "::>", ":>>", "::", ":>", ":=", "->", "=>", "==", "!=", "<=", ">=", "..", "**", "&&", "||",
    "??", ".?", "{", "}", "(", ")", "[", "]", ";", ",", ":", "=", "<", ">", "+", "-", "*", "/",
    "%", "^", "!", "~", "@", "#", "$", ".", "?", "|", "&",
];

struct Cursor<'a> {
    chars: &'a [char],
    i: usize,
    line: usize,
    col: usize,
}

impl Cursor<'_> {
    fn advance(&mut self) {
        let c = self.chars[self.i];
        self.i += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
    }
}

pub fn lex(src: &str) -> Result<Vec<Token>, LexError> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut cur = Cursor { chars: &chars, i: 0, line: 1, col: 1 };

    while cur.i < chars.len() {
        let c = chars[cur.i];
        let span = Span { line: cur.line, col: cur.col };

        if c.is_whitespace() {
            cur.advance();
            continue;
        }

        if c == '/' && chars.get(cur.i + 1) == Some(&'/') {
            while cur.i < chars.len() && chars[cur.i] != '\n' {
                cur.advance();
            }
            continue;
        }

        if c == '/' && chars.get(cur.i + 1) == Some(&'*') {
            let start = cur.i;
            cur.advance();
            cur.advance();
            loop {
                if cur.i >= chars.len() {
                    return Err(LexError { span, message: "block comment is not closed".into() });
                }
                if chars[cur.i] == '*' && chars.get(cur.i + 1) == Some(&'/') {
                    cur.advance();
                    cur.advance();
                    break;
                }
                cur.advance();
            }
            let text: String = chars[start..cur.i].iter().collect();
            out.push(Token { tok: Tok::Block(text), span });
            continue;
        }

        if c == '"' {
            cur.advance();
            let mut s = String::new();
            loop {
                if cur.i >= chars.len() {
                    return Err(LexError { span, message: "string is not closed".into() });
                }
                let d = chars[cur.i];
                if d == '\\' && cur.i + 1 < chars.len() {
                    s.push(d);
                    s.push(chars[cur.i + 1]);
                    cur.advance();
                    cur.advance();
                    continue;
                }
                cur.advance();
                if d == '"' {
                    break;
                }
                s.push(d);
            }
            out.push(Token { tok: Tok::Str(s), span });
            continue;
        }

        if c == '\'' {
            cur.advance();
            let mut s = String::new();
            loop {
                if cur.i >= chars.len() || chars[cur.i] == '\n' {
                    return Err(LexError { span, message: "quoted name is not closed".into() });
                }
                let d = chars[cur.i];
                cur.advance();
                if d == '\'' {
                    break;
                }
                s.push(d);
            }
            out.push(Token { tok: Tok::Ident(s), span });
            continue;
        }

        if c.is_alphabetic() || c == '_' {
            let mut s = String::new();
            while cur.i < chars.len() && (chars[cur.i].is_alphanumeric() || chars[cur.i] == '_') {
                s.push(chars[cur.i]);
                cur.advance();
            }
            out.push(Token { tok: Tok::Ident(s), span });
            continue;
        }

        if c.is_ascii_digit() {
            let mut s = String::new();
            while cur.i < chars.len() && (chars[cur.i].is_ascii_alphanumeric() || chars[cur.i] == '_') {
                s.push(chars[cur.i]);
                cur.advance();
            }
            // A decimal fraction, but not the `..` range operator.
            if cur.i + 1 < chars.len() && chars[cur.i] == '.' && chars[cur.i + 1].is_ascii_digit() {
                s.push('.');
                cur.advance();
                while cur.i < chars.len() && chars[cur.i].is_ascii_digit() {
                    s.push(chars[cur.i]);
                    cur.advance();
                }
            }
            out.push(Token { tok: Tok::Number(s), span });
            continue;
        }

        let rest: String = chars[cur.i..chars.len().min(cur.i + 3)].iter().collect();
        let mut matched = None;
        for p in PUNCT {
            if rest.starts_with(p) {
                matched = Some(*p);
                break;
            }
        }
        match matched {
            Some(p) => {
                for _ in p.chars() {
                    cur.advance();
                }
                out.push(Token { tok: Tok::Punct(p), span });
            }
            None => {
                return Err(LexError { span, message: format!("unexpected character {c:?}") });
            }
        }
    }
    out.push(Token { tok: Tok::Eof, span: Span { line: cur.line, col: cur.col } });
    Ok(out)
}
