//! Depth on demand: one explanation for every diagnostic code, as `rustc
//! --explain` gives one for every error number. A diagnostic line carries
//! the code and a short message. `scanml explain <CODE>` prints the rest:
//! the rule, the reason the rule exists, a smallest text that fails with
//! exactly that code, and the same text fixed.
//!
//! Every explanation is executable. `tests/explain.rs` runs each `failing`
//! text through the stage its code belongs to and demands exactly one
//! diagnostic with that code, then runs `fixed` and demands none. So an
//! explanation that drifts from the code fails the build.

use crate::diag::{Code, Rule};

/// The long form of one diagnostic code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Explanation {
    /// The code.
    pub code: Code,
    /// One line, lowercase, no final period.
    pub title: &'static str,
    /// The rule and the reason it exists: the language clause or the
    /// policy key, and what goes wrong without it.
    pub why: &'static str,
    /// A smallest complete text that produces exactly this code.
    pub failing: &'static str,
    /// The same text corrected, which produces no fault.
    pub fixed: &'static str,
    /// For a policy rule, the `scanml.toml` text that turns the rule on.
    /// Both examples run under it.
    pub policy: Option<&'static str>,
}

/// The stage that produces a code, which says how to run an example.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Stage {
    /// The parser alone: `scanml parse <file>`.
    Parse,
    /// The resolver with the standard library: `scanml resolve <file>`.
    Resolve,
    /// The gate over a repository under its policy: `scanml check`.
    Gate,
    /// The append-only check over a staged diff: `scanml check --staged`.
    /// The example is the diff, not a source text.
    AppendOnly,
    /// A read that fails. The example is a file name that does not exist.
    Io,
    /// A policy that does not load. The example is the policy text.
    Config,
}

impl Stage {
    /// The command that runs an example at this stage.
    #[must_use]
    pub fn command(self) -> &'static str {
        match self {
            Stage::Parse => "scanml parse <file>",
            Stage::Resolve => "scanml resolve <file>",
            Stage::Gate | Stage::Config => "scanml check",
            Stage::AppendOnly => "scanml check --staged",
            Stage::Io => "scanml parse <missing file>",
        }
    }
}

impl Explanation {
    /// The stage that produces this code.
    #[must_use]
    pub fn stage(&self) -> Stage {
        match self.code {
            Code::UnclosedNote
            | Code::UnclosedComment
            | Code::UnclosedString
            | Code::UnclosedQuotedName
            | Code::UnexpectedChar
            | Code::TooDeep
            | Code::ExpectedToken
            | Code::UnexpectedToken
            | Code::KeywordAsName
            | Code::ImportNeedsVisibility
            | Code::MetadataBodyRedefinesOnly
            | Code::SuccessionNeedsFirst
            | Code::UnclosedBlock
            | Code::ExpressionSyntax => Stage::Parse,
            Code::UnknownNamespace
            | Code::NoSuchMember
            | Code::UnresolvedName
            | Code::UnresolvedImport
            | Code::RootShadowsStandard
            | Code::NotAccessible
            | Code::AmbiguousName
            | Code::DuplicateName => Stage::Resolve,
            Code::Policy(Rule::AppendOnly) => Stage::AppendOnly,
            Code::Policy(_) => Stage::Gate,
            Code::Io => Stage::Io,
            Code::Config => Stage::Config,
        }
    }

    /// The long form as `scanml explain` prints it.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = format!("{}: {}\n\n{}\n", self.code.id(), self.title, self.why);
        let fails = match self.stage() {
            Stage::Io => "Fails, the file name given to the command:",
            Stage::Config => "Fails, as scanml.toml:",
            Stage::AppendOnly => "Fails, as a staged diff of an append-only file:",
            Stage::Parse | Stage::Resolve | Stage::Gate => "Fails:",
        };
        let passes = match self.stage() {
            Stage::Io => "Passes, the text of a file that exists:",
            Stage::Config => "Passes, as scanml.toml:",
            Stage::AppendOnly => "Passes, as a staged diff:",
            Stage::Parse | Stage::Resolve | Stage::Gate => "Passes:",
        };
        out.push('\n');
        out.push_str(fails);
        out.push('\n');
        out.push_str(&indent(self.failing));
        out.push('\n');
        out.push_str(passes);
        out.push('\n');
        out.push_str(&indent(self.fixed));
        if let Some(p) = self.policy {
            out.push_str("\nPolicy that turns the rule on, in scanml.toml:\n");
            out.push_str(&indent(p));
        }
        out.push_str("\nRun: ");
        out.push_str(self.stage().command());
        out.push('\n');
        out
    }
}

fn indent(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        out.push_str("    ");
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// The explanation for a code id such as `S007`, in any case.
#[must_use]
pub fn explain(id: &str) -> Option<&'static Explanation> {
    let want = id.trim().to_ascii_uppercase();
    ENTRIES.iter().find(|e| e.code.id() == want)
}

/// Every explanation, in code order.
#[must_use]
pub fn all() -> &'static [Explanation] {
    &ENTRIES
}

const DIRS: &str = "[dirs]\ncontent = [\"model\"]\n";

const fn policy(r: Rule) -> Code {
    Code::Policy(r)
}

/// The entries. Each `failing` text was run through the release binary
/// before it was written down, and the test suite runs it again.
static ENTRIES: [Explanation; 41] = [
    Explanation {
        code: Code::UnclosedNote,
        title: "a multiline note never closes",
        why: "a multiline note opens with `//*` and closes with `*/`, as the KerML lexical structure gives it. The lexer reads to the end of the file for the close and finds none, so every token after the open is lost. The close tells the lexer where the model text resumes.",
        failing: "package P { //* open }",
        fixed: "package P { //* closed */ }",
        policy: None,
    },
    Explanation {
        code: Code::UnclosedComment,
        title: "a comment never closes",
        why: "a comment opens with `/*` and closes with `*/`, as the KerML lexical structure gives it. Unlike a note, a comment is an element of the model. The parser needs its close to know where the comment body ends and the next member starts.",
        failing: "package P { /* open }",
        fixed: "package P { /* closed */ }",
        policy: None,
    },
    Explanation {
        code: Code::UnclosedString,
        title: "a string never closes",
        why: "a string literal opens and closes with `\"`, as the KerML lexical structure gives it. A backslash escapes a quote inside it. Without the close the rest of the file is string text, so no later member parses.",
        failing: "package P { attribute s = \"open; }",
        fixed: "package P { attribute s = \"closed\"; }",
        policy: None,
    },
    Explanation {
        code: Code::UnclosedQuotedName,
        title: "a quoted name never closes",
        why: "a name in single quotes is an unrestricted name, as the KerML lexical structure gives it: it may hold spaces and reserved words. It closes at the next single quote. Without the close the rest of the file is name text.",
        failing: "package P { part 'open; }",
        fixed: "package P { part 'open door'; }",
        policy: None,
    },
    Explanation {
        code: Code::UnexpectedChar,
        title: "a character outside the language",
        why: "the lexer accepts names, reserved words, literals and the punctuation of the grammar, as the KerML lexical structure lists them. Any other character has no token, so the lexer stops there. A character that belongs in a name goes inside single quotes.",
        failing: "package P { part a § }",
        fixed: "package P { part a; }",
        policy: None,
    },
    Explanation {
        code: Code::ExpectedToken,
        title: "a token the grammar asks for is missing",
        why: "a grammar rule needs a token at this place and finds another. The message names both. The place is right after the token the missing one belongs to. So a missing `;` is reported at the end of its member and not at the start of the next. Here a typing `:` needs a qualified name.",
        failing: "package P { part a : ; }",
        fixed: "package P { part def A; part a : A; }",
        policy: None,
    },
    Explanation {
        code: Code::UnexpectedToken,
        title: "a token the grammar has no rule for here",
        why: "a member starts with a kind word, a prefix or a name, as the SysML.xtext member rules give it. A token that starts no member, such as a stray closing bracket, has no rule at this place. The parser skips to the next member and goes on, so one stray token gives one fault.",
        failing: "package P { ) }",
        fixed: "package P { }",
        policy: None,
    },
    Explanation {
        code: Code::KeywordAsName,
        title: "a keyword used as a name",
        why: "a reserved word is not a name, as the KerML lexical structure gives it. A reserved word in single quotes is an unrestricted name and may be used anywhere a name may. A SysML file reserves the SysML and expression keywords, a KerML file the KerML and expression keywords, as the pilot implementation reads each grammar.",
        failing: "package P { part standard; }",
        fixed: "package P { part 'standard'; }",
        policy: None,
    },
    Explanation {
        code: Code::ImportNeedsVisibility,
        title: "an import without public or private",
        why: "an import carries `public` or `private`, as the pilot implementation reads SysML.xtext line 240 and KerML.xtext line 169, proved in tests/reference.rs. The word says whether the imported names pass on to whoever imports this package. The parser still reads the import, so the names it brings are not follow-on faults.",
        failing: "package P { package A { part def X; } import A::*; }",
        fixed: "package P { package A { part def X; } private import A::*; }",
        policy: None,
    },
    Explanation {
        code: Code::MetadataBodyRedefinesOnly,
        title: "a metadata body holds more than redefinitions",
        why: "the body of a metadata usage holds redefinitions only, as the SysML.xtext metadata body rule gives it. A metadata usage gives values to the attributes its definition declares and declares none of its own. Write `:>> name = value` for each attribute.",
        failing: "package P { metadata def M { attribute x; } @M { attribute x = 1; } }",
        fixed: "package P { metadata def M { attribute x; } @M { :>> x = 1; } }",
        policy: None,
    },
    Explanation {
        code: Code::SuccessionNeedsFirst,
        title: "a succession without first",
        why: "a SysML succession names its source after `first`, as the SysML.xtext succession rule gives it: `succession first a then b`. A KerML succession takes no `first`, so the parser applies the rule of the file's own grammar. The parser still reads the succession.",
        failing: "package P { action a; action b; succession a then b; }",
        fixed: "package P { action a; action b; succession first a then b; }",
        policy: None,
    },
    Explanation {
        code: Code::UnclosedBlock,
        title: "a block never closes",
        why: "every `{`, `(` and `[` has a close before the end of the file. When the file ends first, the fault is reported at the end of the file and a note points at the open that has no close. The note matters: the missing brace is often far from the place the parser gave up.",
        failing: "package P {\n  part a {\n  part b;\n}\n",
        fixed: "package P {\n  part a {\n  }\n  part b;\n}\n",
        policy: None,
    },
    Explanation {
        code: Code::ExpressionSyntax,
        title: "a fault inside an expression",
        why: "a value, a constraint body, a guard or a bound is an expression under the KerMLExpressions.xtext grammar: every operator at its precedence, literals with units, feature chains, invocations and bodies. A binary operator needs an operand on each side. The fault is reported inside the expression, where the operand is missing.",
        failing: "package P { attribute a = 1; attribute x = a +; }",
        fixed: "package P { attribute a = 1; attribute x = a + 1; }",
        policy: None,
    },
    Explanation {
        code: Code::TooDeep,
        title: "nesting deeper than the parser follows",
        why: "the parser is recursive, one frame per `{`, `(` or `[` level, and a recursion without a bound ends in a stack overflow, which no diagnostic can report. `MAX_DEPTH` bounds it at 512 levels, counted over bodies and expressions together. The release corpus nests ten levels deep. The fault is reported at the token that opens the level past the bound, and the group under it is skipped whole.",
        failing: include_str!("../tests/fixtures/too_deep.sysml"),
        fixed: "package P { part p { part q; } }",
        policy: None,
    },
    Explanation {
        code: Code::UnknownNamespace,
        title: "an unknown namespace",
        why: "the first segment of a qualified name names a package, a definition or a usage, as KerML name resolution gives it. It is found through the enclosing scopes, their imports, or the standard library. When no file and no library defines it, every reference under it would fail. So the resolver reports the namespace once with the count and notes the other places.",
        failing: "package P { part a : Nowhere::A; }",
        fixed: "package P { part a : Parts::Part; }",
        policy: None,
    },
    Explanation {
        code: Code::NoSuchMember,
        title: "a missing member",
        why: "a qualified name resolves segment by segment, as KerML name resolution gives it: each segment is a member of the namespace the segments before it name, owned, inherited or imported. The message names the longest prefix that resolves and the segment it lacks, so the fault lands on the one wrong segment.",
        failing: "package P { package A { part def B; } part x : A::Nope; }",
        fixed: "package P { package A { part def B; } part x : A::B; }",
        policy: None,
    },
    Explanation {
        code: Code::UnresolvedName,
        title: "an unresolved name",
        why: "a plain name resolves through the members of the enclosing scopes, their imports, and the standard library packages the file names, as KerML name resolution gives it. Nothing in that chain declares this name. When a scope holds an import that names nothing, a note points at it as the likely cause.",
        failing: "package P { part a : Widget; }",
        fixed: "package P { part def Widget; part a : Widget; }",
        policy: None,
    },
    Explanation {
        code: Code::UnresolvedImport,
        title: "an import that names nothing",
        why: "an import names a namespace or a member, as KerML membership import gives it. An import that names nothing brings nothing into scope, so every name that counted on it fails too. The resolver reports the import first, as the root cause, and each name it leaves unresolved notes it.",
        failing: "package P { private import Nowhere::*; }",
        fixed: "package P { private import ScalarValues::*; }",
        policy: None,
    },
    Explanation {
        code: Code::RootShadowsStandard,
        title: "a root package shadows the standard library",
        why: "the standard library is embedded, and the gate loads the packages a model names from it. A root package with the name of a library package, such as `Ports` or `Requirements`, makes every reference to that name ambiguous between the two. This is the gate's own rule, stated under What check enforces in the README.",
        failing: "package Ports { }",
        fixed: "package VehiclePorts { }",
        policy: None,
    },
    Explanation {
        code: Code::NotAccessible,
        title: "a feature reached with :: through a usage",
        why: "a feature named with `::` through a usage must be accessible from the context, as the pilot implementation's `FeatureUtil.canAccess` rule gives it. The crossed type is the context, a scope that encloses it, a base of one of those, or the type of an enclosing invocation. A feature of another usage is reached by a feature chain with `.`, which names the feature of that usage and not of its type. An enumeration value, a variant and a nested definition are named with `::` by design.",
        failing: "package P { part a { attribute m; } part b { attribute k = a::m; } }",
        fixed: "package P { part a { attribute m; } part b { attribute k = a.m; } }",
        policy: None,
    },
    Explanation {
        code: Code::AmbiguousName,
        title: "a name that two imports bring from two elements",
        why: "two wildcard imports of one scope can each bring a member of the same name. KerML scopes a name to its namespace, so both are legal, and the pilot resolves the name to the first import and says nothing: swap the two imports and the name means the other element, probe amb3 of 2026-12-22. The official examples rely on the first import, so the fault is off by default and `[names] one_import_target = true` turns it on. A reference that depends on import order is a wrong fact waiting for an edit. The fault names both elements. Qualify the name, or import the one element by name.",
        failing: "package A { part def B; } package C { part def B; } package P { private import A::*; private import C::*; part r : B; }",
        fixed: "package A { part def B; } package C { part def B; } package P { private import A::*; private import C::*; part r : A::B; }",
        policy: None,
    },
    Explanation {
        code: Code::DuplicateName,
        title: "a name declared twice in one namespace",
        why: "a namespace holds one member per name, and a reference to the name reaches one of the two by the order of declaration. The pilot warns, `Duplicate of other owned member name`. A member without a type does not count: `r = f();` after `return r : R;` is a shorthand for the earlier feature, not a second one. The fault sits at the second declaration and notes the first.",
        failing: "package P { part def B; part a : B; part a : B; }",
        fixed: "package P { part def B; part a : B; part b : B; }",
        policy: None,
    },
    Explanation {
        code: policy(Rule::Homes),
        title: "an element in the wrong directory",
        why: "`[dirs] library` holds library packages and `[dirs] content` holds plain packages without definitions. A definition is a type that many usages share. So it lives where the library rules apply and where a change is reviewed as a type change. A content package holds the usages of one model.",
        failing: "package M { part def Engine; part engine : Engine; }",
        fixed: "package M { part engine : Parts::Part; }",
        policy: Some(DIRS),
    },
    Explanation {
        code: policy(Rule::RootNames),
        title: "two root packages share a name",
        why: "every root package under `[dirs]` has a name of its own. Two roots of one name would merge into one namespace by accident, and a qualified name could land in either. The fault names the file that defined the name first.",
        failing: "package M { } package M { }",
        fixed: "package M { } package N { }",
        policy: Some(DIRS),
    },
    Explanation {
        code: policy(Rule::Typed),
        title: "an untyped usage in content",
        why: "`[content] typed = true` asks that every usage in content names a type. A usage without a type is a bare name: nothing says what features it has or what it may connect to. An inline constraint, a metadata usage, an inferred usage, an `end`, a redefinition and a subset are exempt, since each gets its type elsewhere.",
        failing: "package M { part engine; }",
        fixed: "package M { part engine : Parts::Part; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[content]\ntyped = true\n"),
    },
    Explanation {
        code: policy(Rule::TypedByLibrary),
        title: "a type outside the library or the allowed list",
        why: "`[content] typed_by_library = true` asks that every type a usage names lives under a library package. `[content] types` narrows that to the listed definitions and their specializations. The rule keeps content on the vocabulary the library owns, so a new kind of thing is a library change and not a private invention in one model.",
        failing: "package M { item cargo : Items::Item; }",
        fixed: "package M { part engine : Parts::Part; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[content]\ntypes = [\"Parts::Part\"]\n"),
    },
    Explanation {
        code: policy(Rule::Owned),
        title: "a ref usage in content",
        why: "`[content] references = false` refuses `ref` usages. A `ref` points at a feature owned elsewhere, so one element can appear in two trees. With references off, every usage is owned by one tree and the model is one hierarchy, which a reviewer can read top down.",
        failing: "package M { ref part engine : Parts::Part; }",
        fixed: "package M { part engine : Parts::Part; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[content]\nreferences = false\n"),
    },
    Explanation {
        code: policy(Rule::LibraryImports),
        title: "an import of content",
        why: "`[content] imports_from_library = true` asks that every import in content names a library package or one of its members: the repository's library directories or the standard library. Content never imports content, so no model depends on the inner names of another model.",
        failing: "package M { package Local { part engine : Parts::Part; } private import Local::*; }",
        fixed: "package M { private import Parts::*; part engine : Part; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[content]\nimports_from_library = true\n"),
    },
    Explanation {
        code: policy(Rule::RequirementsConstrained),
        title: "a requirement without a constraint",
        why: "`[content] requirement_constraint = true` asks that every requirement usage holds a `require`, an `assume` or a `constraint` member. A requirement with no constraint is prose: nothing can be checked against it. The constraint is what a verification can evaluate.",
        failing: "package M { requirement lowMass; }",
        fixed: "package M { requirement lowMass { require constraint { true } } }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[content]\nrequirement_constraint = true\n"),
    },
    Explanation {
        code: policy(Rule::LiteralsNeedUnits),
        title: "a numeric literal without a unit",
        why: "`[expressions] literals_need_units = true` asks that every numeric literal carries a unit, as `5[SI::kg]`, or sits inside an index. A bare number in a physical model is a guess at its unit by every reader. The unit bracket is the KerML form for a quantity value.",
        failing: "package M { attribute mass = 5; }",
        fixed: "package M { attribute mass = 5[SI::kg]; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[expressions]\nliterals_need_units = true\n"),
    },
    Explanation {
        code: policy(Rule::QuantityKinds),
        title: "two quantity kinds in one value",
        why: "`[expressions] quantity_kinds = true` asks that a value carries the quantity kind of its type, and that both sides of `+`, `-` and a comparison carry one kind. The kind of a unit is the definition that types it in the library, `MassUnit` for `kg`, and the kind of a value type is the type of its `mRef`, `MassUnit` for `MassValue`. A mass bound to seconds is a wrong number in a requirement, and the pilot implementation passes it. `*`, `/`, a call and a conditional are unknown and pass.",
        failing: "package M { attribute m : ISQ::MassValue = 5[SI::s]; }",
        fixed: "package M { attribute m : ISQ::MassValue = 5[SI::kg]; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[expressions]\nquantity_kinds = true\n"),
    },
    Explanation {
        code: policy(Rule::Naming),
        title: "a name in the wrong form",
        why: "`[naming]` gives the form of a definition, usage or package name: `UpperCamel`, `lowerCamel` or `any`. A form is the case of the first letter plus letters and digits, in any script. One form per kind lets a reader tell a definition from a usage by its name alone.",
        failing: "package M { part Engine; }",
        fixed: "package M { part engine; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[naming]\nusages = \"lowerCamel\"\n"),
    },
    Explanation {
        code: policy(Rule::Coverage),
        title: "a usage no statement covers",
        why: "`[[coverage]]` asks that every content usage typed by `every`, or a specialization of it, is a subject of a `by` statement somewhere in content. A requirement nothing satisfies, or a function nothing allocates, is a gap in the model that no single file shows. The rule finds the gap across files.",
        failing: "package M { requirement lowMass : Requirements::RequirementCheck; part engine; }",
        fixed: "package M { requirement lowMass : Requirements::RequirementCheck; part engine; satisfy lowMass by engine; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[[coverage]]\nevery = \"Requirements::RequirementCheck\"\nby = \"satisfy\"\n"),
    },
    Explanation {
        code: policy(Rule::Connections),
        title: "a connection that is not an approved edge",
        why: "`[connections] untyped = false`, the default, refuses a bare `connect a to b`. `[connections] typed_by_approved = true` asks that a connection is typed by a definition in a `[[connection]]` table, with ends of the kinds the table names. The approved edges are the vocabulary of relations the repository allows, so a reader knows what each line between two parts means.",
        failing: "package M { part a; part b; connect a to b; }",
        fixed: "package M { part a; part b; connection c : Connections::Connection connect a to b; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[[connection]]\ntype = \"Connections::Connection\"\n"),
    },
    Explanation {
        code: policy(Rule::Metadata),
        title: "metadata the policy does not allow",
        why: "`[content] metadata = false`, the default, refuses `@X`, `#X` and `metadata` usages in content, except the definitions named in `[content] metadata_exceptions`. `[library] metadata` does the same for `metadata def` in a library. Metadata is a second channel of meaning beside the model, so the policy names the few kinds a repository agrees to read.",
        failing: "package M { private import ModelingMetadata::*; part engine { @Issue; } }",
        fixed: "package M { private import ModelingMetadata::*; part engine { @Rationale; } }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[content]\nmetadata_exceptions = [\"ModelingMetadata::Rationale\"]\n"),
    },
    Explanation {
        code: policy(Rule::Statements),
        title: "a statement the policy does not allow",
        why: "`[content] statements` lists the keyword statements content may hold, such as `satisfy` or `allocate`. Each statement kind is a relation with its own meaning, and a repository that allows a few keeps its traces readable by one rule set. An empty list allows every statement.",
        failing: "package M { action move; part engine; allocate move to engine; }",
        fixed: "package M { requirement lowMass; part engine; satisfy lowMass by engine; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[content]\nstatements = [\"satisfy\"]\n"),
    },
    Explanation {
        code: policy(Rule::Expressions),
        title: "an expression outside the policy",
        why: "`[expressions] operators` and `[expressions] functions` list what content may use in a value, a constraint, a guard or a bound, and `[expressions] max_depth` bounds the tree. A model is read by people and by tools that evaluate it, and a small expression language keeps both honest. An empty list allows everything of its sort.",
        failing: "package M { attribute area = 2 ** 3; }",
        fixed: "package M { attribute area = 2 * 3; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[expressions]\noperators = [\"+\", \"*\"]\n"),
    },
    Explanation {
        code: policy(Rule::AppendOnly),
        title: "a line removed from an append-only file",
        why: "`[dirs] append_only` names files whose staged diff may add lines only. A record such as a decision log keeps its history by never changing a line once committed. A blank line or a lone closing brace may go, since a new member before the brace moves it. The examples are staged diffs, which `scanml check --staged` reads from git.",
        failing: "--- a/model/decisions.sysml\n+++ b/model/decisions.sysml\n@@ -2,1 +2,1 @@\n-    occurrence d1 : Decision;\n+    occurrence d1 : Decision { doc /* changed */ }\n",
        fixed: "--- a/model/decisions.sysml\n+++ b/model/decisions.sysml\n@@ -3,1 +3,2 @@\n-}\n+    occurrence d2 : Decision;\n+}\n",
        policy: Some("[dirs]\ncontent = [\"model\"]\nappend_only = [\"model/decisions.sysml\"]\n"),
    },
    Explanation {
        code: policy(Rule::Usages),
        title: "a usage kind the policy does not allow",
        why: "`[content] usages` lists the usage kind words content may hold, such as `part` or `requirement`, with `\"\"` for an inferred usage such as an enumeration value. A repository that models parts and requirements and nothing else says so here, and a stray `action` or `state` is caught at the commit. An empty list allows every kind.",
        failing: "package M { action move; }",
        fixed: "package M { part engine; }",
        policy: Some("[dirs]\ncontent = [\"model\"]\n[content]\nusages = [\"part\"]\n"),
    },
    Explanation {
        code: Code::Io,
        title: "a file, git or standard library read failed",
        why: "the environment, not the model, is at fault: a file named on the command line does not exist or cannot be read, git refused a command, or an embedded standard library file did not load. The note quotes the operating system's text. The failing example is a file name, and no file of that name exists.",
        failing: "missing.sysml",
        fixed: "package M { }",
        policy: None,
    },
    Explanation {
        code: Code::Config,
        title: "the policy does not load or names what is not there",
        why: "`scanml.toml` must parse as TOML with the keys the README Policy section lists. Every qualified name it carries, in `[[coverage]] every` or a `[[connection]]` end, must be in the model. A policy with a wrong value or an unknown key is refused whole, since a key the gate skipped would turn a rule off in silence. The examples are policy texts.",
        failing: "[dirs]\ncontent = [\"model\"]\n[content]\ntyped = yes\n",
        fixed: "[dirs]\ncontent = [\"model\"]\n[content]\ntyped = true\n",
        policy: None,
    },
];
