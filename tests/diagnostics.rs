//! Every fault carries a stable code, a place and, when the cause lies
//! elsewhere, a note that points at it. The message states the problem. A
//! help proposes the fix. These tests match on the code, the note and the
//! help, and on the wording where the wording is the point.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::missing_panics_doc
)]

use scanml::gate::{self, Source};
use scanml::{parse_file, Applicability, Code, Diagnostic, Rule, Span};

fn src(path: &str, text: &str) -> Source {
    Source {
        path: path.into(),
        text: text.into(),
    }
}

fn parse_fault(text: &str) -> Diagnostic {
    match parse_file("t.sysml", text) {
        Ok(_) => panic!("parsed: {text}"),
        Err(e) => *e,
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

/// A point: a missing token is reported where it belongs, with no width.
fn at(line: usize, col: usize) -> Option<Span> {
    Some(Span::point(line, col))
}

/// A range on one line, from `col` up to but not including `end_col`.
fn range(line: usize, col: usize, end_col: usize) -> Option<Span> {
    Some(Span::range(line, col, line, end_col))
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
    assert_eq!(e.notes[0].span, range(1, 11, 12));
    assert_eq!(e.notes[0].text, "the \"{\" opens here");
}

#[test]
fn an_unclosed_paren_in_an_expression_points_at_its_open() {
    let e = parse_fault("package P { attribute x = f(1, 2; }");
    assert_eq!(e.code, Code::UnclosedBlock);
    assert_eq!(e.span, range(1, 33, 34));
    assert_eq!(e.notes[0].span, range(1, 28, 29));
    let e = parse_fault("package P { attribute x = (1 + 2; }");
    assert_eq!(e.code, Code::UnclosedBlock);
    assert_eq!(e.notes[0].span, range(1, 27, 28));
    // A wrong token inside the parens is a syntax fault, not an unclosed one.
    let e = parse_fault("package P { attribute x = (1 + 2 3); }");
    assert_eq!(e.code, Code::ExpressionSyntax);
}

#[test]
fn an_unclosed_multiplicity_points_at_its_open() {
    let e = parse_fault("package P { part a : A[1; }");
    assert_eq!(e.code, Code::UnclosedBlock);
    assert_eq!(e.span, at(1, 28));
    assert_eq!(e.notes[0].span, range(1, 23, 24));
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
        "namespace \"Nowhere\" is not defined in any file or library: 3 references"
    );
    assert_eq!(d.span, range(1, 22, 32));
    // The other two references are notes.
    assert_eq!(d.notes.len(), 2);
    assert_eq!(d.notes[0].span, range(1, 43, 58));
    assert_eq!(d.notes[1].span, range(1, 69, 79));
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
fn an_import_that_names_nothing_is_the_one_root_cause() {
    // The wildcard import would have supplied any plain name: each miss
    // under it is a follow-on fault, so the import is the one diagnostic.
    let text = "package P { private import Nowhere::*; part a : Widget; part b : Gadget; }";
    let out = resolve(&[("m.sysml", text)]);
    let codes: Vec<Code> = out.iter().map(|d| d.code).collect();
    assert_eq!(codes, [Code::UnresolvedImport], "{out:?}");
    assert_eq!(out[0].message, "import \"Nowhere\" names nothing");
}

#[test]
fn an_unknown_namespace_that_was_imported_is_a_note_on_the_import() {
    // The import and the references name the same missing namespace: one
    // cause, so the references are a note on the import fault.
    let text = "package P { private import Nowhere::*; part a : Nowhere::A; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::UnresolvedImport);
    assert_eq!(out[0].notes.len(), 1, "{}", out[0]);
    assert_eq!(out[0].notes[0].span, range(1, 49, 59));
    assert!(
        out[0].notes[0].text.contains("1 reference under Nowhere"),
        "{}",
        out[0]
    );
}

#[test]
fn a_plain_miss_in_a_scope_without_a_broken_import_has_no_note() {
    let text = "package P { part a : Widget; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].code, Code::UnresolvedName);
    assert!(out[0].notes.is_empty());
    // Nothing in scope is near "Widget", so there is no help either.
    assert!(out[0].helps.is_empty(), "{}", out[0]);
}

#[test]
fn a_plain_miss_near_a_name_in_scope_is_reported_under_a_failed_import() {
    // "Vehicel" is one edit from "Vehicle", which is in scope. The likelier
    // cause is the spelling, so the miss is reported with the similar name
    // as help, and the failed import stays a note on it. "Widget" is near
    // nothing and stays hidden.
    let text = "package P { part def Vehicle; private import Nowhere::*; part v : Vehicel; part w : Widget; }";
    let out = resolve(&[("m.sysml", text)]);
    let codes: Vec<Code> = out.iter().map(|d| d.code).collect();
    assert_eq!(
        codes,
        [Code::UnresolvedImport, Code::UnresolvedName],
        "{out:?}"
    );
    assert_eq!(out[1].message, "unresolved name \"Vehicel\"");
    assert_eq!(out[1].helps.len(), 1, "{out:?}");
    assert_eq!(out[1].helps[0].text, "a similar name is in scope: Vehicle");
    assert_eq!(out[1].helps[0].replacement.as_deref(), Some("Vehicle"));
    assert_eq!(out[1].notes.len(), 1, "{out:?}");
    assert_eq!(
        out[1].notes[0].text,
        "maybe from this import, which names nothing: \"Nowhere\""
    );
}

#[test]
fn a_broken_import_in_an_outer_scope_hides_a_plain_miss_in_an_inner_one() {
    let text = "package P { private import Nowhere::*; package Q { part a : Widget; } }";
    let out = resolve(&[("m.sysml", text)]);
    let codes: Vec<Code> = out.iter().map(|d| d.code).collect();
    assert_eq!(codes, [Code::UnresolvedImport], "{out:?}");
}

#[test]
fn a_missing_member_names_the_longest_prefix_that_resolves() {
    let text = "package P { package A { package B { part def C; } } part x : A::B::Nope; part y : A::Nope::C; }";
    let out = resolve(&[("m.sysml", text)]);
    let msgs: Vec<String> = out.iter().map(|d| d.message.clone()).collect();
    assert_eq!(
        msgs,
        [
            "\"A::B\" has no member \"Nope\"",
            "\"A\" has no member \"Nope\""
        ],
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
    assert_eq!(out[0].message, "\"car.engine\" has no member \"nope\"");
}

#[test]
fn a_standard_library_member_that_does_not_exist_is_a_missing_member() {
    let text = "package P { attribute a : ScalarValues::Nope; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::NoSuchMember);
    assert_eq!(out[0].message, "\"ScalarValues\" has no member \"Nope\"");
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
    // The help names the policy key and the change. Text only.
    assert_eq!(out[0].helps.len(), 1);
    assert_eq!(
        out[0].helps[0].text,
        "policy content.typed: write a type after the name, part a : Type"
    );
    assert_eq!(out[0].helps[0].replacement, None);
    assert_eq!(out[0].helps[0].applicability, Applicability::Unspecified);
}

#[test]
fn a_home_fault_carries_the_homes_rule() {
    let out = gate(&[("model/m.sysml", "package M { part def P; }")]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::Policy(Rule::Homes));
    assert_eq!(out[0].message, "definition P is in a content directory");
    assert_eq!(
        out[0].helps[0].text,
        "policy dirs: move it to a library package in a library directory"
    );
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
fn a_parse_fault_does_not_hide_a_policy_fault_in_another_file() {
    let out = gate(&[
        ("model/a.sysml", "package M { part a : ; }"),
        ("model/b.sysml", "package N { part b; }"),
    ]);
    let codes: Vec<Code> = out.iter().map(|d| d.code).collect();
    assert_eq!(
        codes,
        [Code::ExpectedToken, Code::Policy(Rule::Typed)],
        "{out:?}"
    );
    assert_eq!(out[0].path, "model/a.sysml");
    assert_eq!(out[1].path, "model/b.sysml");
}

// ---- triage: every fault in one run

#[test]
fn a_recovering_parse_reports_every_fault_and_keeps_the_rest() {
    let text = "package P {\n  part a : ;\n  part b : B;\n  part c : ;\n  part d : D;\n}\n";
    let (model, faults) = scanml::parse_file_all("t.sysml", text);
    let lines: Vec<usize> = faults
        .iter()
        .filter_map(|f| f.span.map(|s| s.line))
        .collect();
    assert_eq!(lines, [2, 4], "{faults:?}");
    // The faulty members keep their names, poisoned at the fault. The
    // whole members are not.
    let members = &model.roots[0].members;
    let names: Vec<&str> = members.iter().filter_map(|m| m.name.as_deref()).collect();
    assert_eq!(names, ["a", "b", "c", "d"]);
    let poisoned: Vec<&str> = members
        .iter()
        .filter(|m| m.poisoned.is_some())
        .filter_map(|m| m.name.as_deref())
        .collect();
    assert_eq!(poisoned, ["a", "c"]);
}

#[test]
fn recovery_skips_a_whole_body_and_a_bracketed_group() {
    // The body of `a` is skipped whole. The parens of `f(1; 2)` are skipped
    // whole, so the `;` inside them does not end the member early.
    let text =
        "package P {\n  part a : {\n    part x;\n  }\n  part b : = f(1; 2);\n  part c : C;\n}\n";
    let (model, faults) = scanml::parse_file_all("t.sysml", text);
    assert_eq!(faults.len(), 2, "{faults:?}");
    // `a` and `b` are kept, poisoned, with the body of `a` skipped: `x`
    // is a lost name of `a`, not a member.
    let members = &model.roots[0].members;
    let names: Vec<&str> = members.iter().filter_map(|m| m.name.as_deref()).collect();
    assert_eq!(names, ["a", "b", "c"]);
    assert!(members[0].poisoned.is_some() && members[0].members.is_empty());
    assert_eq!(members[0].lost, ["x"]);
    assert!(members[1].poisoned.is_some());
    assert!(members[2].poisoned.is_none());
}

#[test]
fn recovery_across_a_stray_closing_brace_at_the_top_level() {
    let text = "package P { part a : ; }\n}\npackage Q { part b : B; }\n";
    let (model, faults) = scanml::parse_file_all("t.sysml", text);
    assert!(!faults.is_empty());
    let names: Vec<&str> = model
        .roots
        .iter()
        .filter_map(|r| r.name.as_deref())
        .collect();
    assert!(names.contains(&"Q"), "{names:?}");
}

#[test]
fn a_recovering_parse_keeps_a_bare_import_a_keyword_name_and_a_bare_succession() {
    // Each is reported, and each still counts, so nothing under it is a
    // follow-on fault.
    let lib = "library package L { part def W; }";
    let text =
        "package P { import L::*; part standard : W; action a; action b; succession a then b; }";
    let (model, faults) = scanml::parse_file_all("m.sysml", text);
    let codes: Vec<Code> = faults.iter().map(|f| f.code).collect();
    assert_eq!(
        codes,
        [
            Code::ImportNeedsVisibility,
            Code::KeywordAsName,
            Code::SuccessionNeedsFirst
        ],
        "{faults:?}"
    );
    assert_eq!(model.roots[0].members.len(), 5);
    let mut models = vec![parse_file("l.sysml", lib).unwrap(), model];
    let n = models.len();
    let libs = scanml::stdlib::load(&scanml::stdlib::roots_needed(&models)).expect("stdlib");
    models.extend(libs);
    let names = scanml::resolve::check_scoped(&models, n);
    assert!(names.is_empty(), "{names:?}");
}

#[test]
fn a_lexer_fault_ends_the_file() {
    let (model, faults) = scanml::parse_file_all("t.sysml", "package P { part a : A; } \"open");
    assert_eq!(faults.len(), 1);
    assert_eq!(faults[0].code, Code::UnclosedString);
    assert!(model.roots.is_empty());
}

#[test]
fn the_stopping_parse_reports_the_first_fault_only() {
    let text = "package P {\n  part a : ;\n  part c : ;\n}\n";
    let e = parse_file("t.sysml", text).unwrap_err();
    assert_eq!(e.span.map(|s| s.line), Some(2));
}

const TRIAGE_POLICY: &str = r#"
[dirs]
library = ["library"]
content = ["model"]
[content]
typed = true
"#;

fn run_policy(policy: &str, files: &[(&str, &str)]) -> Vec<Diagnostic> {
    let policy = gate::Policy::parse(policy).expect("policy");
    let sources: Vec<Source> = files.iter().map(|(p, t)| src(p, t)).collect();
    gate::run(&sources, &policy, &[])
}

#[test]
fn the_gate_reports_syntax_name_and_policy_faults_in_one_run() {
    let out = run_policy(
        TRIAGE_POLICY,
        &[
            ("library/k.sysml", "library package K { part def P; }"),
            (
                "model/m.sysml",
                "package M { private import K::*; part a : ; part b : Nope; part c; part d : P; }",
            ),
        ],
    );
    let codes: Vec<Code> = out.iter().map(|d| d.code).collect();
    assert_eq!(
        codes,
        [
            Code::ExpectedToken,
            Code::UnresolvedName,
            Code::Policy(Rule::Typed)
        ],
        "{out:?}"
    );
}

#[test]
fn stop_at_first_reports_one_fault() {
    let policy = format!("{TRIAGE_POLICY}\n[report]\nstop = \"first\"\n");
    let out = run_policy(
        &policy,
        &[
            ("library/k.sysml", "library package K { part def P; }"),
            (
                "model/m.sysml",
                "package M { private import K::*; part a : ; part b : Nope; part c; }",
            ),
        ],
    );
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::ExpectedToken);
    // With the syntax right, the first name fault is the one.
    let out = run_policy(
        &policy,
        &[
            ("library/k.sysml", "library package K { part def P; }"),
            (
                "model/m.sysml",
                "package M { private import K::*; part b : Nope; part c; }",
            ),
        ],
    );
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::UnresolvedName);
}

// ---- redefinition and subsetting targets

fn resolve_redef(files: &[(&str, &str)]) -> Vec<Diagnostic> {
    let mut models: Vec<scanml::Model> = files
        .iter()
        .map(|(p, s)| parse_file(p, s).expect("parses"))
        .collect();
    let n = models.len();
    let lib = scanml::stdlib::load(&scanml::stdlib::roots_needed(&models)).expect("stdlib");
    models.extend(lib);
    scanml::resolve::check_with_redefinitions(&models, n)
}

#[test]
fn a_redefinition_of_a_misspelt_feature_is_refused_when_checked() {
    let text = "package P { part def V { attribute mass; } part v : V { attribute :>> mas = 1; } }";
    assert!(resolve(&[("m.sysml", text)]).is_empty(), "off by default");
    let out = resolve_redef(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].message, "unresolved name \"mas\"");
}

#[test]
fn a_redefinition_of_an_inherited_feature_passes() {
    let text = "package P { part def V { attribute mass; } part def W :> V; part w : W { attribute :>> mass = 1; attribute m2 :>> mass; } }";
    assert!(resolve_redef(&[("m.sysml", text)]).is_empty());
}

#[test]
fn a_redefinition_under_an_unresolved_type_is_not_reported_twice() {
    let text =
        "package P { part v : Nowhere { attribute :>> mass = 1; attribute :>> other = 2; } }";
    let out = resolve_redef(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].message, "unresolved name \"Nowhere\"");
}

#[test]
fn a_statement_body_sees_the_members_of_its_target() {
    let text = "package P { requirement def R { requirement r1; } requirement spec : R; part e; satisfy spec by e { requirement x :>> r1; } constraint lim { attribute x; } assert lim { :>> x = 1; } }";
    assert!(resolve_redef(&[("m.sysml", text)]).is_empty());
}

#[test]
fn a_bare_variant_names_a_usage_in_scope() {
    let ok = "package P { part def E { port p; } part e : E; variation part def Choices :> E { variant e { port :>> p; } } }";
    assert!(resolve_redef(&[("m.sysml", ok)]).is_empty());
    let bad = "package P { part def E { port p; } variation part def Choices :> E { variant nowhere { port :>> p; } } }";
    let out = resolve_redef(&[("m.sysml", bad)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].message, "unresolved name \"nowhere\"");
}

#[test]
fn an_objective_redefines_the_inherited_objective_whatever_its_name() {
    let text = "package P { verification def T { objective o1 { requirement r; } } verification t : T { objective o2 { requirement x :>> r; } } }";
    assert!(resolve_redef(&[("m.sysml", text)]).is_empty());
}

#[test]
fn a_subsetting_of_a_library_feature_that_does_not_exist_is_refused() {
    let text = "package P { private import ISQ::*; attribute cap :> ISQ::informationEntropy; attribute m :> ISQ::mass; }";
    let out = resolve_redef(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::NoSuchMember);
}

#[test]
fn the_gate_checks_redefinitions_by_policy() {
    let model = "package M { private import K::*; part v : V { attribute :>> mas = 1; } }";
    let lib = "library package K { part def V { attribute mass; } }";
    let off = run_policy(
        TRIAGE_POLICY,
        &[("library/k.sysml", lib), ("model/m.sysml", model)],
    );
    assert!(off.is_empty(), "{off:?}");
    let on = format!("{TRIAGE_POLICY}\n[names]\nredefinitions = true\n");
    let on = run_policy(&on, &[("library/k.sysml", lib), ("model/m.sysml", model)]);
    assert_eq!(on.len(), 1, "{on:?}");
    assert_eq!(on[0].code, Code::UnresolvedName);
}

#[test]
fn the_gate_reports_an_ambiguous_import_by_policy() {
    let lib = "library package K { part def B; } library package L { part def B; }";
    let model = "package M { private import K::*; private import L::*; part r : B; }";
    let off = run_policy(
        TRIAGE_POLICY,
        &[("library/k.sysml", lib), ("model/m.sysml", model)],
    );
    assert!(off.is_empty(), "{off:?}");
    let on = format!("{TRIAGE_POLICY}\n[names]\none_import_target = true\n");
    let on = run_policy(&on, &[("library/k.sysml", lib), ("model/m.sysml", model)]);
    assert_eq!(on.len(), 1, "{on:?}");
    assert_eq!(on[0].code, Code::AmbiguousName);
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
        (Code::AmbiguousName, "N007"),
        (Code::DuplicateName, "N008"),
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

#[test]
fn a_redefinition_under_a_type_whose_base_is_unresolved_is_not_reported() {
    // The base definition is missing: one fault for it, none for the
    // redefinitions that would have found their target in it.
    let src = "package P { requirement def Base :> Nowhere; requirement r : Base { attribute :>> source = \"x\"; attribute :>> rationale = \"y\"; } }";
    let models = vec![parse_file("m.sysml", src).unwrap()];
    let d = scanml::resolve::check_with_redefinitions(&models, 1);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].code, Code::UnresolvedName);
    assert!(d[0].message.contains("Nowhere"), "{d:?}");
}

// ---- helps: the message states the problem, the help proposes the fix

#[test]
fn a_keyword_as_a_name_is_the_problem_and_the_quoted_name_is_the_help() {
    let e = parse_fault("package P { part standard; }");
    assert_eq!(e.code, Code::KeywordAsName);
    assert_eq!(e.message, "\"standard\" is a keyword, not a name");
    assert_eq!(e.helps.len(), 1);
    assert_eq!(e.helps[0].text, "quote it to use it as a name");
    assert_eq!(e.helps[0].replacement.as_deref(), Some("'standard'"));
    assert_eq!(e.helps[0].span, e.span);
    assert_eq!(e.helps[0].applicability, Applicability::MaybeIncorrect);
    assert_eq!(
        e.to_string(),
        "t.sysml:1:18: [S003] \"standard\" is a keyword, not a name\n  help: t.sysml:1:18: quote it to use it as a name \"'standard'\""
    );
}

#[test]
fn a_bare_import_is_the_problem_and_the_visibility_word_is_the_help() {
    let e = parse_fault("package P { import A::*; }");
    assert_eq!(e.code, Code::ImportNeedsVisibility);
    assert_eq!(e.message, "an import carries no visibility word");
    assert_eq!(e.helps.len(), 1);
    assert_eq!(e.helps[0].text, "write \"private\" or \"public\" before it");
    assert_eq!(e.helps[0].replacement.as_deref(), Some("private import"));
    assert_eq!(e.helps[0].applicability, Applicability::MaybeIncorrect);
}

#[test]
fn a_metadata_body_member_is_the_problem_and_the_redefinition_is_the_help() {
    let e = parse_fault("package P { @M { attribute x = 1; } }");
    assert_eq!(e.code, Code::MetadataBodyRedefinesOnly);
    assert_eq!(
        e.message,
        "a metadata body holds redefinitions only, found \"attribute\""
    );
    assert_eq!(
        e.helps[0].text,
        "write \":>> name = value\", not \"attribute name = value\""
    );
    assert_eq!(e.helps[0].replacement.as_deref(), Some(":>>"));
    assert_eq!(e.helps[0].applicability, Applicability::MaybeIncorrect);
}

#[test]
fn a_succession_without_first_is_the_problem_and_first_is_the_help() {
    let e = parse_fault("package P { succession a then b; }");
    assert_eq!(e.code, Code::SuccessionNeedsFirst);
    assert_eq!(e.message, "a succession names its source without \"first\"");
    assert_eq!(
        e.helps[0].text,
        "write \"first\" before the source: succession first a then b"
    );
    assert_eq!(e.helps[0].replacement.as_deref(), Some("first"));
    assert_eq!(e.helps[0].span, range(1, 24, 25));
    assert_eq!(e.helps[0].applicability, Applicability::MaybeIncorrect);
}

#[test]
fn a_missing_terminator_proposes_the_semicolon_where_it_belongs() {
    let e = parse_fault("package P {\n  part a : A\n  part b : B;\n}\n");
    assert_eq!(e.code, Code::ExpectedToken);
    assert_eq!(e.helps.len(), 1);
    assert_eq!(e.helps[0].span, at(2, 13));
    assert_eq!(e.helps[0].text, "write \";\" after \"A\"");
    assert_eq!(e.helps[0].replacement.as_deref(), Some(";"));
    // The message asks for ";" or "{", so the insertion is a guess.
    assert_eq!(e.helps[0].applicability, Applicability::MaybeIncorrect);
}

#[test]
fn an_expected_keyword_proposes_itself() {
    let e = parse_fault("package P { alias a A; }");
    assert_eq!(e.code, Code::ExpectedToken);
    assert_eq!(e.message, "expected \"for\" in alias");
    assert_eq!(e.helps[0].text, "write \"for\" here");
    assert_eq!(e.helps[0].replacement.as_deref(), Some("for"));
    assert_eq!(e.helps[0].applicability, Applicability::MaybeIncorrect);
    // A missing name has no single fix, so no help.
    let e = parse_fault("package P { part a : ; }");
    assert_eq!(e.code, Code::ExpectedToken);
    assert!(e.helps.is_empty(), "{e}");
}

#[test]
fn an_unclosed_brace_proposes_the_close_as_machine_applicable() {
    let e = parse_fault("package P {\n  part a : A {\n  part b : B;\n}\n");
    assert_eq!(e.code, Code::UnclosedBlock);
    assert_eq!(e.helps.len(), 1);
    assert_eq!(e.helps[0].span, at(5, 1));
    assert_eq!(e.helps[0].text, "write \"}\" here");
    assert_eq!(e.helps[0].replacement.as_deref(), Some("}"));
    assert_eq!(e.helps[0].applicability, Applicability::MachineApplicable);
    // A paren may close in more than one place: a guess.
    let e = parse_fault("package P { attribute x = f(1, 2; }");
    assert_eq!(e.code, Code::UnclosedBlock);
    assert_eq!(e.helps[0].replacement.as_deref(), Some(")"));
    assert_eq!(e.helps[0].applicability, Applicability::MaybeIncorrect);
}

#[test]
fn an_unresolved_name_names_a_similar_name_in_scope() {
    // The failed import sits in a sibling package, so it hides no name here.
    let text = "package P { part def Vehicle; part v : Vehicel; package R { private import Nowhere::*; } package Q { part def Engine; } part e : Q::Engin; }";
    let out = resolve(&[("m.sysml", text)]);
    let codes: Vec<Code> = out.iter().map(|d| d.code).collect();
    assert_eq!(
        codes,
        [
            Code::UnresolvedImport,
            Code::UnresolvedName,
            Code::NoSuchMember
        ],
        "{out:?}"
    );
    // Nothing is near "Nowhere".
    assert!(out[0].helps.is_empty(), "{}", out[0]);
    assert_eq!(out[1].helps.len(), 1, "{}", out[1]);
    assert_eq!(out[1].helps[0].text, "a similar name is in scope: Vehicle");
    assert_eq!(out[1].helps[0].replacement.as_deref(), Some("Vehicle"));
    assert_eq!(out[1].helps[0].span, out[1].span);
    assert_eq!(out[1].helps[0].applicability, Applicability::MaybeIncorrect);
    // A missing member is matched against the members of its prefix, and
    // the replacement is the whole name.
    assert_eq!(out[2].helps[0].text, "a similar member of Q exists: Engine");
    assert_eq!(out[2].helps[0].replacement.as_deref(), Some("Q::Engine"));
}

#[test]
fn an_unresolved_import_names_a_similar_package() {
    let text = "package P { package Parts { part def X; } private import Part::*; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::UnresolvedImport);
    assert_eq!(out[0].helps[0].text, "a similar name is in scope: Parts");
    assert_eq!(out[0].helps[0].replacement.as_deref(), Some("Parts"));
    assert_eq!(out[0].helps[0].applicability, Applicability::MaybeIncorrect);
}

#[test]
fn a_short_name_is_not_near_anything() {
    // "ab" is one edit from "a" and from "b". Neither is a fix.
    let text = "package P { part a; part b; part x : ab; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(out[0].helps.is_empty(), "{}", out[0]);
}

#[test]
fn an_inaccessible_feature_is_the_problem_and_dot_notation_is_the_help() {
    let text = "package P { part def T { attribute mass; } part fuelTank : T; constraint c { fuelTank::mass > 0 } }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::NotAccessible);
    assert_eq!(
        out[0].message,
        "\"fuelTank::mass\" reaches a nested feature with \"::\", only an enumeration value may be named that way"
    );
    assert_eq!(out[0].helps.len(), 1);
    assert_eq!(
        out[0].helps[0].text,
        "use dot notation to reach the feature through the usage"
    );
    assert_eq!(
        out[0].helps[0].replacement.as_deref(),
        Some("fuelTank.mass")
    );
    assert_eq!(out[0].helps[0].applicability, Applicability::MaybeIncorrect);
}

#[test]
fn a_policy_message_states_the_problem_and_its_help_names_the_key() {
    let policy = r#"
[dirs]
library = ["library"]
content = ["model"]
[content]
references = false
imports_from_library = true
"#;
    let out = run_policy(
        policy,
        &[
            ("library/k.sysml", "library package K { part def P; metadata def Tag; connection def Link; }"),
            ("library/p.sysml", "package NotLib { }"),
            ("model/o.sysml", "package O { }"),
            (
                "model/m.sysml",
                "package M { private import K::*; private import O::*; ref part x : P; @Tag; #Tag part y : P; part a : P; part b : P; connect a to b; }",
            ),
        ],
    );
    let lines: Vec<(String, String)> = out
        .iter()
        .map(|d| (d.message.clone(), d.helps[0].text.clone()))
        .collect();
    let want = [
        ("package NotLib in a library directory is not a library package", "policy dirs: write \"library package\", or move the file to a content directory"),
        ("connection definition \"K::Link\" is not an approved connection", "policy connections: add a [[connection]] with type = \"K::Link\", or specialize an approved connection"),
        ("metadata definition \"K::Tag\" is not allowed", "policy metadata: add K::Tag to library.metadata_exceptions, or set library.metadata = true"),
        ("import \"O\" names no library package", "policy content.imports_from_library: import a library package or one of its members, or set content.imports_from_library = false"),
        ("ref usage \"x\" is not allowed in content", "policy content.references: drop \"ref\" so the usage is owned, or set content.references = true"),
        ("a metadata usage is not allowed in content", "policy metadata: add its definition to content.metadata_exceptions, or set content.metadata = true"),
        ("a metadata prefix is not allowed in content", "policy metadata: add its definition to content.metadata_exceptions, or set content.metadata = true"),
        ("an untyped connect is not allowed", "policy connections: write a connection usage typed by an approved connection definition, or set connections.untyped = true"),
    ];
    for (m, h) in want {
        assert!(
            lines.iter().any(|(lm, lh)| lm == m && lh == h),
            "missing {m:?} with {h:?} in {lines:#?}"
        );
    }
    assert_eq!(lines.len(), want.len(), "{lines:#?}");
    // Every policy help is text only.
    for d in &out {
        assert_eq!(d.helps.len(), 1, "{d}");
        assert_eq!(d.helps[0].replacement, None, "{d}");
        assert_eq!(d.helps[0].applicability, Applicability::Unspecified, "{d}");
    }
}

#[test]
fn no_message_proposes_a_fix() {
    // The words a fix is written with belong in a help, never in a message.
    let fix_words = [
        "write ",
        ", add ",
        "the policy names",
        "dot notation",
        "use a ",
    ];
    let mut all: Vec<Diagnostic> = Vec::new();
    for text in [
        "package P { part standard; }",
        "package P { import A::*; }",
        "package P { @M { attribute x = 1; } }",
        "package P { succession a then b; }",
        "package P {\n  part a : A\n  part b : B;\n}\n",
        "package P { part a : A {\n part b : B;\n}\n",
        "package P { alias a A; }",
    ] {
        all.push(parse_fault(text));
    }
    all.extend(resolve(&[(
        "m.sysml",
        "package P { part def Vehicle; part v : Vehicel; private import Nowhere::*; package Q { part def Engine; } part e : Q::Engin; part def T { attribute mass; } part fuelTank : T; constraint c { fuelTank::mass > 0 } }",
    )]));
    all.extend(gate(&[
        (
            "library/k.sysml",
            "library package K { part def P; metadata def Tag; connection def Link; }",
        ),
        ("library/p.sysml", "package NotLib { }"),
        (
            "model/m.sysml",
            "package M { private import K::*; part a; part def D; @Tag; connect a to a; }",
        ),
        ("model/n.sysml", "package M { }"),
    ]));
    assert!(all.len() > 12, "{}", all.len());
    for d in &all {
        for w in fix_words {
            assert!(!d.message.contains(w), "{w:?} in message: {d}");
        }
    }
}

#[test]
fn s009_marks_the_token_that_opens_the_level_past_the_bound() {
    scanml::with_stack(|| {
        let depth = scanml::MAX_DEPTH;
        let text = format!(
            "package P {{\n{}{}}}\n",
            "part p {\n".repeat(depth),
            "}\n".repeat(depth)
        );
        let e = parse_file("t.sysml", &text).unwrap_err();
        assert_eq!(e.code.id(), "S009");
        // Line 1 is the package, lines 2 to 513 open the parts. The part on
        // line 513 is level 513.
        assert_eq!(e.span.map(|s| s.line), Some(depth + 1));
        assert_eq!(e.message, "nesting is deeper than 512 levels");
    });
}

#[test]
fn a_byte_order_mark_is_not_a_character_and_takes_no_column() {
    let m = parse_file("t.sysml", "\u{feff}package P { part p : Nope; }").expect("parses");
    assert_eq!(m.roots.len(), 1);
    assert_eq!(m.roots[0].span.line, 1);
    assert_eq!(m.roots[0].span.col, 1, "the first token is at column 1");
    let e = parse_fault("\u{feff}package P { part a : ; }");
    assert_eq!(
        e.span.map(|s| s.col),
        Some(22),
        "columns count from the text, not the mark"
    );
}

// ---- visibility: KerML 7.2.5.2 and 8.2.3.5.3

/// The one diagnostic of a text, with its code.
fn one(text: &str, code: Code) -> Diagnostic {
    let out = resolve(&[("v.sysml", text)]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, code, "{out:?}");
    out[0].clone()
}

#[test]
fn a_private_member_is_not_visible_by_qualified_name_from_outside() {
    let d = one(
        "package P { private part def Secret; }\npackage Q { part s : P::Secret; }",
        Code::NoSuchMember,
    );
    assert_eq!(d.message, "\"P\" has no visible member \"Secret\"");
    assert_eq!(d.notes.len(), 1, "{d:?}");
    assert_eq!(d.notes[0].text, "declared private here");
    assert_eq!(d.notes[0].span, range(1, 30, 36));
}

#[test]
fn a_private_member_does_not_come_through_a_wildcard_import() {
    let d = one(
        "package P { private part def Secret; }\npackage Q { public import P::*; part s : Secret; }",
        Code::UnresolvedName,
    );
    assert_eq!(d.message, "unresolved name \"Secret\"");
    assert_eq!(d.notes[0].text, "declared private here");
}

#[test]
fn a_private_member_does_not_come_through_a_named_import() {
    let d = one(
        "package P { private part def Secret; }\npackage Q { public import P::Secret; }",
        Code::UnresolvedImport,
    );
    assert_eq!(d.message, "import \"P::Secret\" names nothing");
    assert_eq!(d.notes[0].text, "declared private here");
}

#[test]
fn a_private_member_of_a_base_is_not_inherited() {
    let d = one(
        "package P { part def Base { private part hidden; } }\npackage Q { part def Sub :> P::Base { part k; connect hidden to k; } }",
        Code::UnresolvedName,
    );
    assert_eq!(d.message, "unresolved name \"hidden\"");
    assert_eq!(d.notes[0].text, "declared private here");
}

#[test]
fn a_recursive_import_does_not_reach_a_private_member() {
    let d = one(
        "package Outer { package P { private part def Secret; } }\npackage Q { public import Outer::**; part s : Secret; }",
        Code::UnresolvedName,
    );
    assert_eq!(d.message, "unresolved name \"Secret\"");
}

#[test]
fn a_protected_member_is_not_visible_by_qualified_name_from_outside() {
    let d = one(
        "package P { protected part def Prot; }\npackage Q { part s : P::Prot; }",
        Code::NoSuchMember,
    );
    assert_eq!(d.message, "\"P\" has no visible member \"Prot\"");
    assert_eq!(d.notes[0].text, "declared protected here");
}

#[test]
fn a_private_member_is_visible_inside_its_namespace_and_a_protected_one_to_what_inherits() {
    let text = "package P {\n\
        private part def Secret;\n\
        part a : Secret;\n\
        part b : P::Secret;\n\
        package Inner { part c : Secret; }\n\
        protected part def Prot;\n\
        part def Base { private part hidden; protected part shown; }\n\
    }\n\
    package Q {\n\
        part def Sub :> P::Base { part k; connect shown to k; }\n\
        part def Sub2 :> Sub { part k2; connect shown to k2; }\n\
    }\n\
    package R { public import all P::*; part s : Secret; part t : Prot; }";
    let out = resolve(&[("v.sysml", text)]);
    assert!(out.is_empty(), "{out:?}");
}

fn codes(out: &[Diagnostic]) -> Vec<String> {
    out.iter().map(|d| d.code.id().to_string()).collect()
}

#[test]
fn a_name_that_two_imports_bring_from_two_elements_is_a_fault_in_either_order() {
    // The pilot resolves it to the first import and says nothing, probe
    // amb3 and amb4 of 2026-12-22. Swap the imports and the name means
    // the other element.
    for (first, second) in [("A", "C"), ("C", "A")] {
        let text = format!(
            "package A {{ part def B; }} package C {{ part def B; }} package P {{ private import {first}::*; private import {second}::*; part r : B; }}"
        );
        let out = resolve(&[("m.sysml", &text)]);
        assert_eq!(codes(&out), ["N007"], "{out:?}");
        assert_eq!(
            out[0].message,
            format!("\"B\" names two elements through imports, \"{first}::B\" and \"{second}::B\"")
        );
        assert_eq!(out[0].notes.len(), 2, "{out:?}");
    }
}

#[test]
fn a_name_that_two_imports_bring_from_one_element_is_not_ambiguous() {
    let text = "package A { part def B; } package P { private import A::*; private import A::B; part r : B; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), Vec::<String>::new(), "{out:?}");
}

#[test]
fn a_qualified_name_or_an_owned_member_escapes_the_ambiguity() {
    let text = "package A { part def B; } package C { part def B; } package P { private import A::*; private import C::*; part r : A::B; } package Q { private import A::*; private import C::*; part def B; part r : B; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), Vec::<String>::new(), "{out:?}");
}

#[test]
fn a_name_declared_twice_in_one_namespace_is_a_fault_at_the_second() {
    // The pilot warns, `Duplicate of other owned member name`, probe id2
    // of 2026-12-21. A short name counts as a name.
    let text =
        "package P { part def B; part a : B; part a : B; part <k1> c : B; part <k1> d : B; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), ["N008", "N008"], "{out:?}");
    assert_eq!(out[0].message, "\"a\" is declared twice in \"P\"");
    assert_eq!(out[1].message, "\"k1\" is declared twice in \"P\"");
    assert_eq!(out[0].notes[0].text, "first declared here");
}

#[test]
fn a_shorthand_without_a_type_is_not_a_second_declaration() {
    // `r = f();` after `return r : R;` and `action a;` after `action a : A;`
    // name the earlier feature. Same name in two namespaces is legal.
    let text = "package P { attribute def R; calc def F { return r : R; r = 1; } part def D { action a; } part def E { action a; } }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), Vec::<String>::new(), "{out:?}");
}
