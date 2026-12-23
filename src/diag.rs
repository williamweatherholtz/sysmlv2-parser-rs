//! One diagnostic type for every fault the crate reports: a stable code, a
//! place, a message, notes that point at the root cause when it lies
//! elsewhere, such as the import that failed or the brace that never closed,
//! and helps that propose a fix.
//!
//! A code names the class of fault. Tests and tools match on the code. The
//! message is for people and may change. The code never changes meaning.
//!
//! The message states the problem and never proposes the fix. The fix lives
//! in a help. A help may carry a replacement text and says how far to trust
//! it, by its applicability.
//!
//! `Display` is the compact form: one line, then one `note:` line each.
//! `crate::render::render` shows the source lines with labels under them.

use crate::ast::Span;
use crate::wording;
use std::fmt;

/// The policy rule a fault belongs to. The name is the policy key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Rule {
    /// `[dirs]`: a library directory holds library packages, a content
    /// directory holds packages without definitions.
    Homes,
    /// Two files define the same root package.
    RootNames,
    /// `[content] typed`.
    Typed,
    /// `[content] typed_by_library` and `types`.
    TypedByLibrary,
    /// `[content] references`.
    Owned,
    /// `[content] imports_from_library`.
    LibraryImports,
    /// `[content] requirement_constraint`.
    RequirementsConstrained,
    /// `[expressions] literals_need_units`.
    LiteralsNeedUnits,
    /// `[naming]`.
    Naming,
    /// `[[coverage]]`.
    Coverage,
    /// `[[connections]]` and `[content] usages`.
    Connections,
    /// `[metadata]`.
    Metadata,
    /// `[content] statements`.
    Statements,
    /// `[expressions]`.
    Expressions,
    /// `[dirs] append_only`.
    AppendOnly,
    /// `[content] usages`.
    Usages,
    /// `[expressions] quantity_kinds`.
    QuantityKinds,
}

impl Rule {
    /// The policy key the rule reads: a `section.key` the policy file accepts,
    /// or the section when the rule reads the whole of it. `metadata` names
    /// `library.metadata` and `content.metadata`.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Rule::Homes => "dirs",
            Rule::RootNames => "dirs",
            Rule::Typed => "content.typed",
            Rule::TypedByLibrary => "content.typed_by_library",
            Rule::Owned => "content.references",
            Rule::LibraryImports => "content.imports_from_library",
            Rule::RequirementsConstrained => "content.requirement_constraint",
            Rule::LiteralsNeedUnits => "expressions.literals_need_units",
            Rule::Naming => "naming",
            Rule::Coverage => "coverage",
            Rule::Connections => "connections",
            Rule::Metadata => "metadata",
            Rule::Statements => "content.statements",
            Rule::Expressions => "expressions",
            Rule::AppendOnly => "dirs.append_only",
            Rule::Usages => "content.usages",
            Rule::QuantityKinds => "expressions.quantity_kinds",
        }
    }

    /// The stable id of the policy code, such as `R001`.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Rule::Homes => "R001",
            Rule::RootNames => "R002",
            Rule::Typed => "R003",
            Rule::TypedByLibrary => "R004",
            Rule::Owned => "R005",
            Rule::LibraryImports => "R006",
            Rule::RequirementsConstrained => "R007",
            Rule::LiteralsNeedUnits => "R008",
            Rule::Naming => "R009",
            Rule::Coverage => "R010",
            Rule::Connections => "R011",
            Rule::Metadata => "R012",
            Rule::Statements => "R013",
            Rule::Expressions => "R014",
            Rule::AppendOnly => "R015",
            Rule::Usages => "R016",
            Rule::QuantityKinds => "R017",
        }
    }
}

/// The class of a fault. `L` is the character stream, `S` the syntax, `N`
/// the names, `R` a policy rule, `X` the environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Code {
    /// `//* ... *//` never closes.
    UnclosedNote,
    /// `/* ... */` never closes.
    UnclosedComment,
    /// `"..."` never closes.
    UnclosedString,
    /// `'...'` never closes.
    UnclosedQuotedName,
    /// A character outside the language.
    UnexpectedChar,
    /// A token the grammar asks for is not there. The message names it and
    /// the token found instead.
    ExpectedToken,
    /// A token the grammar has no rule for at this place.
    UnexpectedToken,
    /// A keyword written as a name. Quote it.
    KeywordAsName,
    /// `import` without `public` or `private`.
    ImportNeedsVisibility,
    /// A metadata usage body holds a member that is not a redefinition.
    MetadataBodyRedefinesOnly,
    /// `succession a then b` in `SysML`, which needs `first`.
    SuccessionNeedsFirst,
    /// A `{`, `(` or `[` with no close before the end of the file. The
    /// note points at the open.
    UnclosedBlock,
    /// A fault inside an expression.
    ExpressionSyntax,
    /// Nesting past `parser::MAX_DEPTH` levels of `{`, `(` and `[`.
    TooDeep,
    /// The first segment of a qualified name names no package, definition
    /// or usage anywhere. One diagnostic per namespace, with the count.
    UnknownNamespace,
    /// A qualified name whose prefix resolves and whose next segment is not
    /// a member of it.
    NoSuchMember,
    /// A plain name that nothing in scope declares.
    UnresolvedName,
    /// An import whose target names nothing.
    UnresolvedImport,
    /// A root package with the name of a standard library package.
    RootShadowsStandard,
    /// A feature reached with `::` through a usage. Only an enumeration
    /// value may be named that way. Any other nested feature takes `.`.
    NotAccessible,
    /// A plain name that two imports of one scope bring from two elements.
    /// The pilot takes the first import and says nothing.
    AmbiguousName,
    /// Two declared members of one namespace with one name or short name.
    DuplicateName,
    /// A policy rule fault.
    Policy(Rule),
    /// A file, git or standard library read failed.
    Io,
    /// The policy file does not parse or names what is not there.
    Config,
}

impl Code {
    /// The stable id, such as `S101`.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Code::UnclosedNote => "L001",
            Code::UnclosedComment => "L002",
            Code::UnclosedString => "L003",
            Code::UnclosedQuotedName => "L004",
            Code::UnexpectedChar => "L005",
            Code::ExpectedToken => "S001",
            Code::UnexpectedToken => "S002",
            Code::KeywordAsName => "S003",
            Code::ImportNeedsVisibility => "S004",
            Code::MetadataBodyRedefinesOnly => "S005",
            Code::SuccessionNeedsFirst => "S006",
            Code::UnclosedBlock => "S007",
            Code::ExpressionSyntax => "S008",
            Code::TooDeep => "S009",
            Code::UnknownNamespace => "N001",
            Code::NoSuchMember => "N002",
            Code::UnresolvedName => "N003",
            Code::UnresolvedImport => "N004",
            Code::RootShadowsStandard => "N005",
            Code::NotAccessible => "N006",
            Code::AmbiguousName => "N007",
            Code::DuplicateName => "N008",
            Code::Policy(r) => r.id(),
            Code::Io => "X001",
            Code::Config => "X002",
        }
    }
}

/// A place and a line of text that explains a diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Note {
    /// The file.
    pub path: String,
    /// The place. `None` when the note has no place, such as a count.
    pub span: Option<Span>,
    /// The text.
    pub text: String,
}

/// How far a tool may trust a replacement, after the rustc convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Applicability {
    /// A tool may apply the replacement without review.
    MachineApplicable,
    /// The replacement is right most of the time. A person reviews it.
    MaybeIncorrect,
    /// The replacement holds a placeholder in angle brackets that a person
    /// fills in.
    HasPlaceholders,
    /// The replacement is a sketch. No tool applies it.
    Unspecified,
}

/// A fix for a diagnostic: a place, a line of text, and sometimes the text
/// that belongs at the place.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Help {
    /// The file. Empty when the help has no place.
    pub path: String,
    /// The place. `None` when the help has no place.
    pub span: Option<Span>,
    /// What to do, for people.
    pub text: String,
    /// The text that belongs at the place: a token to insert, or the text
    /// that replaces the token there.
    pub replacement: Option<String>,
    /// How far a tool may trust the replacement.
    pub applicability: Applicability,
}

/// One fault.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Diagnostic {
    /// The class of fault.
    pub code: Code,
    /// The file. Empty for a fault without a file.
    pub path: String,
    /// The place. `None` for a fault without a place, such as a bad policy.
    pub span: Option<Span>,
    /// What is wrong, for people.
    pub message: String,
    /// Related places, root cause first.
    pub notes: Vec<Note>,
    /// Fixes, the most likely first.
    pub helps: Vec<Help>,
}

impl Diagnostic {
    /// A diagnostic at a place.
    #[must_use]
    pub fn at(code: Code, path: impl Into<String>, span: Span, message: impl Into<String>) -> Self {
        let message = wording::clip_quoted(&message.into());
        debug_check(&message);
        Diagnostic {
            code,
            path: path.into(),
            span: Some(span),
            message,
            notes: Vec::new(),
            helps: Vec::new(),
        }
    }

    /// A diagnostic for a file as a whole, or for no file.
    #[must_use]
    pub fn file(code: Code, path: impl Into<String>, message: impl Into<String>) -> Self {
        let message = wording::clip_quoted(&message.into());
        debug_check(&message);
        Diagnostic {
            code,
            path: path.into(),
            span: None,
            message,
            notes: Vec::new(),
            helps: Vec::new(),
        }
    }

    /// Add a note at a place.
    #[must_use]
    pub fn note(mut self, path: impl Into<String>, span: Span, text: impl Into<String>) -> Self {
        let text = wording::clip_quoted(&text.into());
        debug_check(&text);
        self.notes.push(Note {
            path: path.into(),
            span: Some(span),
            text,
        });
        self
    }

    /// Add a note that quotes text from outside scanml as it is: the
    /// operating system, git or the TOML parser. The wording contract does
    /// not apply, since the text is not ours.
    #[must_use]
    pub fn note_verbatim(mut self, text: impl Into<String>) -> Self {
        self.notes.push(Note {
            path: String::new(),
            span: None,
            text: text.into(),
        });
        self
    }

    /// Add a note without a place.
    #[must_use]
    pub fn note_text(mut self, text: impl Into<String>) -> Self {
        let text = wording::clip_quoted(&text.into());
        debug_check(&text);
        self.notes.push(Note {
            path: String::new(),
            span: None,
            text,
        });
        self
    }

    /// Add a help at a place, without a replacement.
    #[must_use]
    pub fn help(mut self, path: impl Into<String>, span: Span, text: impl Into<String>) -> Self {
        self.helps.push(Help {
            path: path.into(),
            span: Some(span),
            text: wording::clip_quoted(&text.into()),
            replacement: None,
            applicability: Applicability::Unspecified,
        });
        self
    }

    /// Add a help without a place.
    #[must_use]
    pub fn help_text(mut self, text: impl Into<String>) -> Self {
        self.helps.push(Help {
            path: String::new(),
            span: None,
            text: wording::clip_quoted(&text.into()),
            replacement: None,
            applicability: Applicability::Unspecified,
        });
        self
    }

    /// Add a help with a replacement at a place in the diagnostic's file.
    #[must_use]
    pub fn suggest(
        mut self,
        span: Span,
        text: impl Into<String>,
        replacement: impl Into<String>,
        applicability: Applicability,
    ) -> Self {
        self.helps.push(Help {
            path: self.path.clone(),
            span: Some(span),
            text: wording::clip_quoted(&text.into()),
            replacement: Some(replacement.into()),
            applicability,
        });
        self
    }

    /// The place as `path:line:col`, or `path` alone.
    #[must_use]
    pub fn place(&self) -> String {
        place(&self.path, self.span)
    }

    /// The first line of either form: `place: [CODE] message`.
    #[must_use]
    pub fn headline(&self) -> String {
        let p = self.place();
        if p.is_empty() {
            format!("[{}] {}", self.code.id(), self.message)
        } else {
            format!("{p}: [{}] {}", self.code.id(), self.message)
        }
    }
}

/// In a debug build, a message or note that breaks the wording contract
/// panics at construction, so every test run checks every message. A
/// release build skips the check.
fn debug_check(text: &str) {
    if let Err(reason) = wording::check(text) {
        debug_assert!(false, "wording: {reason}: {text:?}");
    }
}

fn place(path: &str, span: Option<Span>) -> String {
    match span {
        Some(s) if path.is_empty() => format!("{}:{}", s.line, s.col),
        Some(s) => format!("{path}:{}:{}", s.line, s.col),
        None => path.to_string(),
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.headline())?;
        for n in &self.notes {
            let np = place(&n.path, n.span);
            if np.is_empty() {
                write!(f, "\n  note: {}", n.text)?;
            } else {
                write!(f, "\n  note: {np}: {}", n.text)?;
            }
        }
        for h in &self.helps {
            let hp = place(&h.path, h.span);
            if hp.is_empty() {
                write!(f, "\n  help: {}", h.text)?;
            } else {
                write!(f, "\n  help: {hp}: {}", h.text)?;
            }
            if let Some(r) = &h.replacement {
                write!(f, " {r:?}")?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for Diagnostic {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_carries_place_code_message_and_notes() {
        let d = Diagnostic::at(
            Code::UnclosedBlock,
            "m.sysml",
            Span::point(5, 1),
            "expected \"}\", found end of file",
        )
        .note("m.sysml", Span::range(2, 14, 2, 15), "the block opens here");
        assert_eq!(
            d.to_string(),
            "m.sysml:5:1: [S007] expected \"}\", found end of file\n  note: m.sysml:2:14: the block opens here"
        );
    }

    #[test]
    fn display_renders_a_help_after_the_notes_with_its_replacement() {
        let d = Diagnostic::at(
            Code::ExpectedToken,
            "m.sysml",
            Span::point(2, 13),
            "expected \";\" after \"A\", found \"part\"",
        )
        .note_text("a note")
        .suggest(
            Span::point(2, 13),
            "write \";\" here",
            ";",
            Applicability::MachineApplicable,
        )
        .help_text("a help without a place");
        assert_eq!(
            d.to_string(),
            "m.sysml:2:13: [S001] expected \";\" after \"A\", found \"part\"\n  note: a note\n  help: m.sysml:2:13: write \";\" here \";\"\n  help: a help without a place"
        );
        assert_eq!(
            d.helps.first().map(|h| h.applicability),
            Some(Applicability::MachineApplicable)
        );
        assert_eq!(d.helps.get(1).and_then(|h| h.replacement.clone()), None);
    }

    #[test]
    fn every_code_has_a_distinct_id() {
        let codes = [
            Code::UnclosedNote,
            Code::UnclosedComment,
            Code::UnclosedString,
            Code::UnclosedQuotedName,
            Code::UnexpectedChar,
            Code::ExpectedToken,
            Code::UnexpectedToken,
            Code::KeywordAsName,
            Code::ImportNeedsVisibility,
            Code::MetadataBodyRedefinesOnly,
            Code::SuccessionNeedsFirst,
            Code::UnclosedBlock,
            Code::ExpressionSyntax,
            Code::TooDeep,
            Code::UnknownNamespace,
            Code::NoSuchMember,
            Code::UnresolvedName,
            Code::UnresolvedImport,
            Code::RootShadowsStandard,
            Code::NotAccessible,
            Code::AmbiguousName,
            Code::DuplicateName,
            Code::Policy(Rule::Homes),
            Code::Policy(Rule::AppendOnly),
            Code::Io,
            Code::Config,
        ];
        let mut ids: Vec<&str> = codes.iter().map(|c| c.id()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), codes.len());
    }
}
