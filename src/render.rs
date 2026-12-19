//! The labelled source renderer. A diagnostic shows the user's own code: the
//! header line, then the source line of every place it names, with the
//! message under the primary span and each note under its
//! own span, in source order. The compact one-line form stays in `Display`.
//!
//! The gutter is `line |`. Carets `^` mark the primary span, dashes `-` a
//! note. A tab counts as one column, and the padding under a line repeats
//! its tabs, so the marks line up whatever the tab width. A span that
//! crosses lines is marked from its start to the end of its first line. A
//! point is marked with one character. A place whose source cannot be read
//! falls back to the compact `note:` line. A source line longer than
//! `MAX_LINE` characters is trimmed to a window around the spans on it,
//! with `...` at each cut end, so a long line stays readable.

use crate::ast::Span;
use crate::diag::Diagnostic;
use std::fmt::Write as _;

/// The widest source line shown whole. A longer line shows a window of
/// this many characters around its spans, `...` included.
pub const MAX_LINE: usize = 100;

struct Label<'a> {
    path: &'a str,
    span: Span,
    text: &'a str,
    primary: bool,
}

/// Render `d` with excerpts of its sources. `source` gives the text of a
/// file by the path the diagnostic names, or `None` when it cannot.
///
/// ```
/// use scanml::{parse_file_all, render};
///
/// let text = "package P { part p }";
/// let (_, faults) = parse_file_all("p.sysml", text);
/// let shown = render(&faults[0], |path| (path == "p.sysml").then(|| text.to_string()));
/// assert!(shown.starts_with(&faults[0].headline()));
/// assert!(shown.contains("[S001]"));
/// assert!(shown.contains("package P { part p }"));
/// ```
pub fn render(d: &Diagnostic, source: impl Fn(&str) -> Option<String>) -> String {
    let mut out = d.headline();
    let mut labels: Vec<Label<'_>> = Vec::new();
    if let Some(s) = d.span {
        labels.push(Label {
            path: &d.path,
            span: s,
            text: &d.message,
            primary: true,
        });
    }
    let mut plain: Vec<String> = Vec::new();
    for n in &d.notes {
        match n.span {
            Some(s) => labels.push(Label {
                path: &n.path,
                span: s,
                text: &n.text,
                primary: false,
            }),
            None => plain.push(n.text.clone()),
        }
    }
    let mut files: Vec<&str> = Vec::new();
    for l in &labels {
        if !files.contains(&l.path) {
            files.push(l.path);
        }
    }
    let width = labels
        .iter()
        .map(|l| l.span.line.to_string().len())
        .max()
        .unwrap_or(1);
    let pad = " ".repeat(width);
    let mut shown = 0usize;
    for f in files {
        let mut here: Vec<&Label<'_>> = labels.iter().filter(|l| l.path == f).collect();
        here.sort_by_key(|l| (l.span.line, l.span.col));
        let Some(text) = source(f) else {
            for l in here.iter().filter(|l| !l.primary) {
                let _ = write!(out, "\n  note: {}", compact(l));
            }
            continue;
        };
        let lines: Vec<&str> = text.lines().collect();
        if shown > 0 {
            let _ = write!(out, "\n{pad} ::: {f}");
        }
        shown = shown.saturating_add(1);
        let _ = write!(out, "\n{pad} |");
        let mut i = 0usize;
        while let Some(first) = here.get(i) {
            let line = first.span.line;
            // The end of the file sits one past the last line. That line
            // is empty.
            let src = line
                .checked_sub(1)
                .and_then(|k| lines.get(k).copied().or((k == lines.len()).then_some("")));
            let Some(src) = src else {
                if !first.primary {
                    let _ = write!(out, "\n  note: {}", compact(first));
                }
                i = i.saturating_add(1);
                continue;
            };
            let on_line: Vec<&Label<'_>> = here
                .iter()
                .skip(i)
                .take_while(|l| l.span.line == line)
                .copied()
                .collect();
            let view = window(src, &on_line);
            if view.shown.is_empty() {
                let _ = write!(out, "\n{line:>width$} |");
            } else {
                let _ = write!(out, "\n{line:>width$} | {}{}", view.shown, view.suffix);
            }
            for l in &on_line {
                let span = view.shift(l.span);
                let _ = write!(
                    out,
                    "\n{pad} | {}",
                    marker(&view.shown, span, l.text, l.primary)
                );
                i = i.saturating_add(1);
            }
        }
    }
    for p in plain {
        let _ = write!(out, "\n  note: {p}");
    }
    // A help is a fix, so it comes after the problem and its places. Its
    // replacement renders in quotes, as in the compact form.
    for h in &d.helps {
        match &h.replacement {
            Some(r) => {
                let _ = write!(out, "\n  help: {} {r:?}", h.text);
            }
            None => {
                let _ = write!(out, "\n  help: {}", h.text);
            }
        }
    }
    out
}

/// The part of a source line that is shown: the text with a `...` prefix
/// when its start is cut, the suffix when its end is cut, and the number
/// of characters cut before it.
struct View {
    shown: String,
    suffix: &'static str,
    cut: usize,
}

impl View {
    /// `span` moved onto the shown text: its columns count from the first
    /// shown character, after the `...` when there is one.
    fn shift(&self, span: Span) -> Span {
        let prefix = if self.cut > 0 { 3 } else { 0 };
        let col = span
            .col
            .saturating_sub(self.cut)
            .saturating_add(prefix)
            .max(1);
        let end_col = span
            .end_col
            .saturating_sub(self.cut)
            .saturating_add(prefix)
            .max(col);
        Span {
            line: span.line,
            col,
            end_line: span.end_line,
            end_col,
        }
    }
}

/// `src` whole when it fits `MAX_LINE`, else a window of `MAX_LINE`
/// characters that holds the spans of `labels`, centred on them when they
/// leave room, and cut with `...` at each end that is not the line's own.
fn window(src: &str, labels: &[&Label<'_>]) -> View {
    let chars: Vec<char> = src.chars().collect();
    let len = chars.len();
    if len <= MAX_LINE {
        return View {
            shown: src.to_string(),
            suffix: "",
            cut: 0,
        };
    }
    let lo = labels
        .iter()
        .map(|l| l.span.col.saturating_sub(1))
        .min()
        .unwrap_or(0)
        .min(len);
    let hi = labels
        .iter()
        .map(|l| {
            if l.span.end_line > l.span.line {
                len
            } else {
                l.span.end_col.saturating_sub(1).max(l.span.col)
            }
        })
        .max()
        .unwrap_or(lo)
        .clamp(lo, len);
    // Room for the text between the two `...`.
    let room = MAX_LINE.saturating_sub(6);
    let need = hi.saturating_sub(lo);
    let margin = room.saturating_sub(need) / 2;
    let mut start = lo.saturating_sub(margin);
    let mut end = start.saturating_add(room).min(len);
    if end.saturating_sub(start) < room {
        start = end.saturating_sub(room);
    }
    // A cut at the very start or end of the line is not a cut, and an end
    // that is not cut gives its `...` room to the text.
    if start <= 3 {
        start = 0;
        end = end.saturating_add(3).min(len);
    }
    if len.saturating_sub(end) <= 3 {
        end = len;
        start = start.saturating_sub(3);
    }
    let core: String = chars.get(start..end).unwrap_or_default().iter().collect();
    let shown = if start > 0 {
        format!("...{core}")
    } else {
        core
    };
    View {
        shown,
        suffix: if end < len { "..." } else { "" },
        cut: start,
    }
}

fn compact(l: &Label<'_>) -> String {
    format!("{}:{}:{}: {}", l.path, l.span.line, l.span.col, l.text)
}

/// The padding, the marks and the label under `src` for `span`.
fn marker(src: &str, span: Span, text: &str, primary: bool) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut m = String::new();
    for k in 0..span.col.saturating_sub(1) {
        m.push(if chars.get(k) == Some(&'\t') {
            '\t'
        } else {
            ' '
        });
    }
    let width = if span.end_line > span.line {
        chars
            .len()
            .saturating_add(1)
            .saturating_sub(span.col)
            .max(1)
    } else {
        span.end_col.saturating_sub(span.col).max(1)
    };
    let mark = if primary { '^' } else { '-' };
    for _ in 0..width {
        m.push(mark);
    }
    m.push(' ');
    m.push_str(text);
    m
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::diag::Code;

    fn one(text: &'static str) -> impl Fn(&str) -> Option<String> {
        move |_| Some(text.to_string())
    }

    #[test]
    fn a_long_line_is_trimmed_to_a_window_around_the_span() {
        let head = "a".repeat(200);
        let text = format!("part {head} : Nope; {}", "b".repeat(200));
        let col = 5 + 200 + 4;
        let d = Diagnostic::at(
            Code::UnresolvedName,
            "t.sysml",
            Span::range(1, col, 1, col + 4),
            "no",
        );
        let r = render(&d, {
            let text = text.clone();
            move |_| Some(text.clone())
        });
        let lines: Vec<&str> = r.lines().collect();
        let src = lines[2].strip_prefix("1 | ").unwrap();
        assert!(src.starts_with("..."), "{src}");
        assert!(src.ends_with("..."), "{src}");
        assert_eq!(src.chars().count(), MAX_LINE, "{src}");
        assert!(src.contains(" : Nope; "), "{src}");
        // The carets sit under "Nope" in the shown text.
        let marks = lines[3].strip_prefix("  | ").unwrap();
        let at = marks.find('^').unwrap();
        assert_eq!(&src[at..at + 4], "Nope", "{src}\n{marks}");
        assert_eq!(marks.matches('^').count(), 4);
    }

    #[test]
    fn a_span_at_the_start_of_a_long_line_cuts_the_end_only() {
        let text = format!("part Nope {};", "x".repeat(300));
        let d = Diagnostic::at(
            Code::UnresolvedName,
            "t.sysml",
            Span::range(1, 6, 1, 10),
            "no",
        );
        let r = render(&d, {
            let text = text.clone();
            move |_| Some(text.clone())
        });
        let lines: Vec<&str> = r.lines().collect();
        let src = lines[2].strip_prefix("1 | ").unwrap();
        assert!(src.starts_with("part Nope "), "{src}");
        assert!(src.ends_with("..."), "{src}");
        assert_eq!(src.chars().count(), MAX_LINE);
        assert_eq!(lines[3], "  |      ^^^^ no");
    }

    #[test]
    fn a_line_at_the_limit_is_shown_whole() {
        let text = format!("part Nope {};", "x".repeat(MAX_LINE - 11));
        assert_eq!(text.chars().count(), MAX_LINE);
        let d = Diagnostic::at(
            Code::UnresolvedName,
            "t.sysml",
            Span::range(1, 6, 1, 10),
            "no",
        );
        let r = render(&d, {
            let text = text.clone();
            move |_| Some(text.clone())
        });
        assert!(r.contains(&format!("1 | {text}\n")), "{r}");
    }

    #[test]
    fn a_tab_before_the_span_is_repeated_in_the_padding() {
        let d = Diagnostic::at(
            Code::ExpectedToken,
            "t.sysml",
            Span::range(1, 3, 1, 7),
            "no good",
        );
        let r = render(&d, one("\t\tpart x;"));
        assert_eq!(
            r,
            "t.sysml:1:3: [S001] no good\n  |\n1 | \t\tpart x;\n  | \t\t^^^^ no good"
        );
    }

    #[test]
    fn a_span_across_lines_is_marked_to_the_end_of_its_first_line() {
        let d = Diagnostic::at(
            Code::UnclosedBlock,
            "t.sysml",
            Span::range(1, 9, 3, 2),
            "open",
        );
        let r = render(&d, one("package P {\n  part a;\n}\n"));
        assert_eq!(
            r,
            "t.sysml:1:9: [S007] open\n  |\n1 | package P {\n  |         ^^^ open"
        );
    }

    #[test]
    fn a_point_gets_one_mark_and_a_missing_source_falls_back_to_the_compact_note() {
        let d = Diagnostic::at(Code::ExpectedToken, "t.sysml", Span::point(1, 7), "here")
            .note("other.sysml", Span::point(4, 2), "there")
            .note_text("and a count");
        let r = render(&d, |p| (p == "t.sysml").then(|| "part a".to_string()));
        assert_eq!(
            r,
            "t.sysml:1:7: [S001] here\n  |\n1 | part a\n  |       ^ here\n  note: other.sysml:4:2: there\n  note: and a count"
        );
    }

    #[test]
    fn the_end_of_the_file_renders_as_an_empty_line_after_the_last() {
        let d = Diagnostic::at(Code::UnclosedBlock, "t.sysml", Span::point(3, 1), "end");
        let r = render(&d, one("a\nb\n"));
        assert_eq!(r, "t.sysml:3:1: [S007] end\n  |\n3 |\n  | ^ end");
    }

    #[test]
    fn a_note_in_another_file_is_its_own_excerpt_and_a_wide_gutter_aligns() {
        let d = Diagnostic::at(
            Code::UnresolvedName,
            "a.sysml",
            Span::range(12, 3, 12, 4),
            "x",
        )
        .note("b.sysml", Span::range(2, 1, 2, 3), "y");
        let r = render(&d, |p| {
            Some(if p == "a.sysml" {
                "\n".repeat(11) + "  x;"
            } else {
                "b\nyy".to_string()
            })
        });
        assert_eq!(
            r,
            "a.sysml:12:3: [N003] x\n   |\n12 |   x;\n   |   ^ x\n   ::: b.sysml\n   |\n 2 | yy\n   | -- y"
        );
    }
}
