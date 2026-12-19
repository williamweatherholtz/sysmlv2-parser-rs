//! The wording contract for every diagnostic message and note.
//!
//! A message starts lowercase unless it starts with a number, a quoted
//! token, a bracket or a capitalised name followed by a space. It ends
//! without punctuation. It holds no question mark, no double space, no
//! banned word. Text inside double quotes is user text, a name, a token or a
//! line, and is exempt from the word rules.
//!
//! `Diagnostic` runs `check` on every message and note in a debug build. A
//! release build skips it. The rules are plain string tests with no
//! dependency.

/// Words and phrases no message may use. Matched as whole words, case
/// insensitive, outside double quotes.
const BANNED: &[&str] = &[
    "illegal",
    "invalid",
    "the following",
    "as shown",
    "did you mean",
    "please",
    "unfortunately",
    "scanml",
];

/// Whether `text` meets the contract. `Err` names the rule it breaks.
///
/// # Errors
///
/// The first rule the text breaks, as a short reason.
pub fn check(text: &str) -> Result<(), &'static str> {
    if text.is_empty() {
        return Err("empty message");
    }
    if text.starts_with(' ') || text.ends_with(' ') {
        return Err("leading or trailing space");
    }
    check_start(text)?;
    if text.ends_with('.') || text.ends_with('!') || text.ends_with('?') {
        return Err("final punctuation");
    }
    let masked = mask_quoted(text);
    if masked.contains('?') {
        return Err("question mark");
    }
    if masked.contains("  ") {
        return Err("double space");
    }
    let words: Vec<String> = masked
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    for phrase in BANNED {
        let parts: Vec<&str> = phrase.split(' ').collect();
        if words.windows(parts.len()).any(|w| w == parts) {
            return Err("banned word");
        }
    }
    Ok(())
}

/// The first character is lowercase, a digit, a quote, a bracket, or the
/// start of a capitalised name that a space follows.
fn check_start(text: &str) -> Result<(), &'static str> {
    let Some(first) = text.chars().next() else {
        return Err("empty message");
    };
    if first.is_lowercase() || first.is_ascii_digit() {
        return Ok(());
    }
    if matches!(first, '"' | '\'' | '`' | '[' | '(' | '{' | '<') {
        return Ok(());
    }
    if first.is_uppercase() {
        let word_end = text
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(text.len());
        if text
            .get(word_end..)
            .is_some_and(|rest| rest.starts_with(' '))
        {
            return Ok(());
        }
        return Err("starts with a capital letter");
    }
    Err("starts with a symbol")
}

/// The longest quoted name or token a message shows. A longer one is cut
/// there and `...` closes the quote, so a message never repeats a huge
/// identifier.
pub const MAX_QUOTED: usize = 40;

/// The text with every double-quoted span longer than `MAX_QUOTED`
/// characters cut to that length, `...` before the closing quote. A span
/// that never closes stays as it is. A backslash that would escape the
/// closing quote after the cut is dropped with the rest.
#[must_use]
pub fn clip_quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut span: Option<String> = None;
    let mut escaped = false;
    for c in text.chars() {
        match span.as_mut() {
            None => {
                out.push(c);
                if c == '"' {
                    span = Some(String::new());
                }
            }
            Some(inner) => {
                if c == '"' && !escaped {
                    out.push_str(&clip(inner));
                    out.push('"');
                    span = None;
                } else {
                    inner.push(c);
                }
                escaped = c == '\\' && !escaped;
            }
        }
    }
    if let Some(inner) = span {
        out.push_str(&inner);
    }
    out
}

/// `inner` cut to `MAX_QUOTED` characters with `...`, or whole.
fn clip(inner: &str) -> String {
    if inner.chars().count() <= MAX_QUOTED {
        return inner.to_string();
    }
    let mut head: String = inner.chars().take(MAX_QUOTED).collect();
    // An odd run of backslashes at the cut would escape the closing quote.
    let slashes = head.chars().rev().take_while(|c| *c == '\\').count();
    if slashes % 2 == 1 {
        head.pop();
    }
    head.push_str("...");
    head
}

/// The text with every double-quoted span replaced by `x`, so that user
/// text inside quotes is not read as wording. A backslash inside a span
/// escapes the quote after it, as `{:?}` writes one.
fn mask_quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    let mut escaped = false;
    for c in text.chars() {
        if c == '"' && !escaped {
            inside = !inside;
            out.push(c);
        } else if inside {
            out.push('x');
        } else {
            out.push(c);
        }
        escaped = inside && c == '\\' && !escaped;
    }
    out
}
