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
//! falls back to the compact `note:` line.

use crate::ast::Span;
use crate::diag::Diagnostic;
use std::fmt::Write as _;

struct Label<'a> {
    path: &'a str,
    span: Span,
    text: &'a str,
    primary: bool,
}

/// Render `d` with excerpts of its sources. `source` gives the text of a
/// file by the path the diagnostic names, or `None` when it cannot.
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
            if src.is_empty() {
                let _ = write!(out, "\n{line:>width$} |");
            } else {
                let _ = write!(out, "\n{line:>width$} | {src}");
            }
            while let Some(l) = here.get(i) {
                if l.span.line != line {
                    break;
                }
                let _ = write!(out, "\n{pad} | {}", marker(src, l.span, l.text, l.primary));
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
mod tests {
    use super::*;
    use crate::diag::Code;

    fn one(text: &'static str) -> impl Fn(&str) -> Option<String> {
        move |_| Some(text.to_string())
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
