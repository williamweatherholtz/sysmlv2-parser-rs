//! Every fault carries a stable code, a place and, when the cause lies
//! elsewhere, a note that points at it. These tests match on the code and on
//! the note, not on the wording.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::missing_panics_doc
)]

use scanml::gate::{self, Source};
use scanml::{parse_file, Code, Diagnostic, Rule, Span};

fn src(path: &str, text: &str) -> Source {
    Source {
        path: path.into(),
        text: text.into(),
    }
}

fn parse_fault(text: &str) -> Diagnostic {
    match parse_file("t.sysml", text) {
        Ok(_) => panic!("parsed: {text}"),
        Err(e) => e,
    }
}

/// Resolve the files with the standard library loaded, and return the
/// diagnostics.
fn resolve(files: &[(&str, &str)]) -> Vec<Diagnostic> {
    let mut models: Vec<scanml::Model> = files
        .iter()
        .map(|(p, s)| parse_file(p, s).expect("parses"))
        .collect();
    let n = models.len();
    let lib = scanml::stdlib::load(&scanml::stdlib::roots_needed(&models)).expect("stdlib");
    models.extend(lib);
    scanml::resolve::check_scoped(&models, n)
}

fn at(line: usize, col: usize) -> Option<Span> {
    Some(Span { line, col })
}

// ---- lexer codes

#[test]
fn lexer_faults_carry_their_code() {
    assert_eq!(
        parse_fault("package P { doc /* open }").code,
        Code::UnclosedComment
    );
    assert_eq!(
        parse_fault("package P { //* open }").code,
        Code::UnclosedNote
    );
    assert_eq!(
        parse_fault("package P { attribute s = \"open; }").code,
        Code::UnclosedString
    );
    assert_eq!(
        parse_fault("package P { part 'open; }").code,
        Code::UnclosedQuotedName
    );
    assert_eq!(
        parse_fault("package P { part a § }").code,
        Code::UnexpectedChar
    );
}

// ---- syntax codes and places

#[test]
fn a_missing_terminator_is_reported_where_it_belongs() {
    // The ";" belongs after "A" on line 2, not at "part" on line 3.
    let e = parse_fault("package P {\n  part a : A\n  part b : B;\n}\n");
    assert_eq!(e.code, Code::ExpectedToken);
    assert_eq!(e.span, at(2, 13));
    assert_eq!(
        e.message,
        "expected \";\" or \"{\" after \"A\", found \"part\""
    );
}

#[test]
fn a_missing_terminator_after_a_quoted_name_counts_the_quotes() {
    let e = parse_fault("package P {\n  part 'a b'\n  part c;\n}\n");
    assert_eq!(e.span, at(2, 13));
}

#[test]
fn an_unclosed_block_points_at_its_open() {
    let e = parse_fault("package P {\n  part a : A {\n  part b : B;\n}\n");
    assert_eq!(e.code, Code::UnclosedBlock);
    assert_eq!(e.span, at(5, 1));
    assert_eq!(e.notes.len(), 1);
    assert_eq!(e.notes[0].span, at(1, 11));
    assert_eq!(e.notes[0].text, "the \"{\" opens here");
}

#[test]
fn an_unclosed_paren_in_an_expression_points_at_its_open() {
    let e = parse_fault("package P { attribute x = f(1, 2; }");
    assert_eq!(e.code, Code::UnclosedBlock);
    assert_eq!(e.span, at(1, 33));
    assert_eq!(e.notes[0].span, at(1, 28));
    let e = parse_fault("package P { attribute x = (1 + 2; }");
    assert_eq!(e.code, Code::UnclosedBlock);
    assert_eq!(e.notes[0].span, at(1, 27));
    // A wrong token inside the parens is a syntax fault, not an unclosed one.
    let e = parse_fault("package P { attribute x = (1 + 2 3); }");
    assert_eq!(e.code, Code::ExpressionSyntax);
}

#[test]
fn an_unclosed_multiplicity_points_at_its_open() {
    let e = parse_fault("package P { part a : A[1; }");
    assert_eq!(e.code, Code::UnclosedBlock);
    assert_eq!(e.span, at(1, 28));
    assert_eq!(e.notes[0].span, at(1, 23));
}

#[test]
fn syntax_faults_carry_their_code() {
    assert_eq!(
        parse_fault("package P { import A::*; }").code,
        Code::ImportNeedsVisibility
    );
    assert_eq!(
        parse_fault("package P { part standard; }").code,
        Code::KeywordAsName
    );
    assert_eq!(
        parse_fault("package P { succession a then b; }").code,
        Code::SuccessionNeedsFirst
    );
    assert_eq!(
        parse_fault("package P { @M { attribute x = 1; } }").code,
        Code::MetadataBodyRedefinesOnly
    );
    assert_eq!(
        parse_fault("package P { attribute x = a +; }").code,
        Code::ExpressionSyntax
    );
    assert_eq!(
        parse_fault("package P { part a : ; }").code,
        Code::ExpectedToken
    );
    assert_eq!(parse_fault("package P { ) }").code, Code::UnexpectedToken);
}

#[test]
fn a_fault_names_its_file() {
    let e = match parse_file("dir/x.sysml", "package P { part a : ; }") {
        Ok(_) => panic!("parsed"),
        Err(e) => e,
    };
    assert_eq!(e.path, "dir/x.sysml");
    assert!(
        e.to_string().starts_with("dir/x.sysml:1:22: [S001] "),
        "{e}"
    );
}

// ---- name codes and root causes

#[test]
fn an_unknown_namespace_is_reported_once_with_the_count() {
    let text = "package P { part a : Nowhere::A; part b : Nowhere::Sub::B; part c : Nowhere::C; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    let d = &out[0];
    assert_eq!(d.code, Code::UnknownNamespace);
    assert_eq!(
        d.message,
        "namespace Nowhere is not defined in any file or library: 3 references"
    );
    assert_eq!(d.span, at(1, 22));
    // The other two references are notes.
    assert_eq!(d.notes.len(), 2);
    assert_eq!(d.notes[0].span, at(1, 43));
    assert_eq!(d.notes[1].span, at(1, 69));
}

#[test]
fn a_namespace_with_many_references_notes_three_and_counts_the_rest() {
    let parts: Vec<String> = (0..10)
        .map(|i| format!("part p{i} : Nowhere::A;"))
        .collect();
    let text = format!("package P {{ {} }}", parts.join(" "));
    let out = resolve(&[("m.sysml", &text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    let d = &out[0];
    assert_eq!(d.notes.len(), 4);
    assert_eq!(d.notes[3].text, "and 6 more");
    assert_eq!(d.notes[3].span, None);
}

#[test]
fn an_import_that_names_nothing_is_a_root_cause() {
    let text = "package P { private import Nowhere::*; part a : Widget; part b : Gadget; }";
    let out = resolve(&[("m.sysml", text)]);
    let codes: Vec<Code> = out.iter().map(|d| d.code).collect();
    assert_eq!(
        codes,
        [
            Code::UnresolvedImport,
            Code::UnresolvedName,
            Code::UnresolvedName
        ],
        "{out:?}"
    );
    assert_eq!(out[0].message, "import names nothing: Nowhere");
    // Each plain miss points back at the import.
    for d in &out[1..] {
        assert_eq!(d.notes.len(), 1, "{d}");
        assert_eq!(d.notes[0].span, out[0].span);
        assert!(d.notes[0].text.contains("Nowhere"), "{d}");
    }
}

#[test]
fn an_unknown_namespace_that_was_imported_notes_the_import() {
    let text = "package P { private import Nowhere::*; part a : Nowhere::A; }";
    let out = resolve(&[("m.sysml", text)]);
    let ns = out
        .iter()
        .find(|d| d.code == Code::UnknownNamespace)
        .expect("namespace fault");
    assert!(
        ns.notes.iter().any(|n| n.text.contains("imported here")),
        "{ns}"
    );
}

#[test]
fn a_plain_miss_in_a_scope_without_a_broken_import_has_no_note() {
    let text = "package P { part a : Widget; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].code, Code::UnresolvedName);
    assert!(out[0].notes.is_empty());
}

#[test]
fn a_broken_import_in_an_outer_scope_is_noted_in_an_inner_one() {
    let text = "package P { private import Nowhere::*; package Q { part a : Widget; } }";
    let out = resolve(&[("m.sysml", text)]);
    let miss = out
        .iter()
        .find(|d| d.code == Code::UnresolvedName)
        .expect("miss");
    assert_eq!(miss.notes.len(), 1, "{miss}");
}

#[test]
fn a_missing_member_names_the_longest_prefix_that_resolves() {
    let text = "package P { package A { package B { part def C; } } part x : A::B::Nope; part y : A::Nope::C; }";
    let out = resolve(&[("m.sysml", text)]);
    let msgs: Vec<String> = out.iter().map(|d| d.message.clone()).collect();
    assert_eq!(
        msgs,
        ["A::B has no member Nope", "A has no member Nope"],
        "{out:?}"
    );
    assert!(out.iter().all(|d| d.code == Code::NoSuchMember));
}

#[test]
fn a_missing_chain_member_names_the_feature_that_lacks_it() {
    let text = "package P { part def Car { part engine : Engine; } part def Engine { port p; } part car : Car; connection c connect car.engine.nope to car.engine.p; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::NoSuchMember);
    assert_eq!(out[0].message, "car.engine has no member nope");
}

#[test]
fn a_standard_library_member_that_does_not_exist_is_a_missing_member() {
    let text = "package P { attribute a : ScalarValues::Nope; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::NoSuchMember);
    assert_eq!(out[0].message, "ScalarValues has no member Nope");
}

#[test]
fn a_definition_as_a_statement_target_says_so() {
    let text = "package P { requirement def R; part t; satisfy R by t; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::UnresolvedName);
    assert!(out[0].message.contains("names a definition"), "{}", out[0]);
}

#[test]
fn a_root_package_that_shadows_the_standard_library_carries_its_code() {
    let out = resolve(&[("m.sysml", "package Ports { }")]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].code, Code::RootShadowsStandard);
}

// ---- policy codes

const POLICY: &str = r#"
[dirs]
library = ["library"]
content = ["model"]
[content]
typed = true
"#;

fn gate(files: &[(&str, &str)]) -> Vec<Diagnostic> {
    let policy = gate::Policy::parse(POLICY).expect("policy");
    let sources: Vec<Source> = files.iter().map(|(p, t)| src(p, t)).collect();
    gate::run(&sources, &policy, &[])
}

#[test]
fn a_policy_fault_carries_its_rule() {
    let out = gate(&[
        ("library/k.sysml", "library package K { part def P; }"),
        (
            "model/m.sysml",
            "package M { private import K::*; part a; }",
        ),
    ]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::Policy(Rule::Typed));
    assert_eq!(Rule::Typed.key(), "content.typed");
    assert!(out[0].to_string().contains("[R003]"), "{}", out[0]);
}

#[test]
fn a_home_fault_carries_the_homes_rule() {
    let out = gate(&[("model/m.sysml", "package M { part def P; }")]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::Policy(Rule::Homes));
}

#[test]
fn a_duplicate_root_carries_the_root_names_rule() {
    let out = gate(&[
        ("model/a.sysml", "package M { }"),
        ("model/b.sysml", "package M { }"),
    ]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::Policy(Rule::RootNames));
}

#[test]
fn a_parse_fault_stops_the_gate_for_that_run() {
    let out = gate(&[
        ("model/a.sysml", "package M { part a : ; }"),
        ("model/b.sysml", "package N { part b; }"),
    ]);
    // The untyped `part b` is not reported: the parse fault comes first and
    // the gate stops there.
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::ExpectedToken);
    assert_eq!(out[0].path, "model/a.sysml");
}

#[test]
fn every_code_id_is_stable() {
    let ids: Vec<(Code, &str)> = vec![
        (Code::UnclosedComment, "L002"),
        (Code::ExpectedToken, "S001"),
        (Code::UnclosedBlock, "S007"),
        (Code::UnknownNamespace, "N001"),
        (Code::NoSuchMember, "N002"),
        (Code::UnresolvedName, "N003"),
        (Code::UnresolvedImport, "N004"),
        (Code::RootShadowsStandard, "N005"),
        (Code::Policy(Rule::Homes), "R001"),
        (Code::Policy(Rule::Typed), "R003"),
        (Code::Policy(Rule::AppendOnly), "R015"),
        (Code::Io, "X001"),
        (Code::Config, "X002"),
    ];
    for (c, id) in ids {
        assert_eq!(c.id(), id);
    }
}
