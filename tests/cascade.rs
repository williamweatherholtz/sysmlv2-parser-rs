//! One cause, one diagnostic. A node whose meaning an earlier fault took
//! away is poisoned, and no later stage reports a fault that depends on
//! it. Each test is one cascade class: the text holds one cause and many
//! places that would fail with it, and exactly one diagnostic comes out.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::missing_panics_doc
)]

use scanml::gate::{self, Source};
use scanml::{Code, Diagnostic, Rule};

/// Parse with recovery, load the standard library, resolve names with the
/// redefinition check on. Syntax faults first, then name faults.
fn resolve(files: &[(&str, &str)]) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut models = Vec::new();
    for (p, s) in files {
        let (m, faults) = scanml::parse_file_all(p, s);
        out.extend(faults);
        models.push(m);
    }
    let n = models.len();
    let lib = scanml::stdlib::load(&scanml::stdlib::roots_needed(&models)).expect("stdlib");
    models.extend(lib);
    out.extend(scanml::resolve::check_with_redefinitions(&models, n));
    out
}

fn codes(out: &[Diagnostic]) -> Vec<String> {
    out.iter().map(|d| d.code.id().to_string()).collect()
}

#[test]
fn a_missing_semicolon_before_a_member_is_one_fault() {
    // The member before the gap is whole, the member after it is not
    // skipped, and the references to both resolve.
    let text = "package A {\n  part def D;\n  part a : D;\n  part b : D\n  part c : D;\n  part d : D;\n  part e : D;\n  part f : D;\n  part g : D;\n  part h : D;\n  part i : D;\n  part j : D :> c;\n  connect b to c;\n}\n";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), ["S001"], "{out:?}");
    assert_eq!(out[0].span.map(|s| s.line), Some(4));
}

#[test]
fn an_unclosed_brace_is_one_fault() {
    // The body of `a` swallows what follows, so `A::E` and `A::y` are not
    // where they were written. The package is poisoned: nothing under it
    // is reported.
    let text = "package A {\n  part def D;\n  part a : D {\n    part x : D;\n  part def E;\n  part y : D;\n}\npackage B {\n  part e : A::E;\n  part y2 : A::D :> A::y;\n}\n";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), ["S007"], "{out:?}");
}

#[test]
fn a_misspelt_type_is_one_fault_for_the_members_and_chains_under_it() {
    // Members of `a` may be inherited from `Dx`, chains through `a` may
    // reach them: the type is the one cause.
    let text = "package A {\n  attribute def R;\n  part def D {\n    attribute v : R;\n    part sub : D;\n  }\n  part a : Dx {\n    part p : D;\n    attribute w :>> v;\n    part r : D;\n    attribute y : R = p.v;\n    attribute z : R = sub.v;\n    connect p to r;\n  }\n  part b : D;\n  connect a.p to b;\n  connect a.sub to b;\n  connect a.p.sub to b.sub;\n  attribute t : R = a.v;\n}\n";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), ["N003"], "{out:?}");
    assert_eq!(out[0].message, "unresolved name \"Dx\"");
}

#[test]
fn an_import_that_names_nothing_is_one_fault_for_every_name_it_could_bring() {
    let uses: Vec<String> = (0..10).map(|i| format!("part a{i} : T{i};")).collect();
    let text = format!("package A {{ private import Nope::*; {} }}", uses.join(" "));
    let out = resolve(&[("m.sysml", &text)]);
    assert_eq!(codes(&out), ["N004"], "{out:?}");
}

#[test]
fn an_import_of_one_name_hides_that_name_only() {
    // A plain import supplies its last segment and nothing else: the
    // other miss is a cause of its own.
    let text = "package A { private import Nope::Thing; part a : Thing; part b : Other; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), ["N004", "N003"], "{out:?}");
    assert_eq!(out[1].message, "unresolved name \"Other\"");
}

#[test]
fn an_unknown_namespace_is_one_fault_however_often_it_is_used() {
    let uses: Vec<String> = (0..10)
        .map(|i| format!("part a{i} : Nope::T{i};"))
        .collect();
    let text = format!("package A {{ {} }}", uses.join(" "));
    let out = resolve(&[("m.sysml", &text)]);
    assert_eq!(codes(&out), ["N001"], "{out:?}");
}

#[test]
fn an_unknown_namespace_that_was_imported_folds_into_the_import_fault() {
    let text = "package A { private import Nope::*; part a : Nope::T; part b : Nope::U; }";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), ["N004"], "{out:?}");
    assert!(
        out[0]
            .notes
            .iter()
            .any(|n| n.text.starts_with("2 references under Nope")),
        "{}",
        out[0]
    );
}

#[test]
fn a_fault_inside_an_expression_is_one_fault_for_the_names_after_it() {
    // `a` keeps its name through the fault, so `a` resolves everywhere.
    let text = "package A {\n  attribute def R;\n  attribute a : R = 1 + ;\n  attribute b : R = a + 2;\n  attribute c : R = b * a;\n  part def D { attribute k : R = a; }\n}\n";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), ["S008"], "{out:?}");
}

#[test]
fn a_misspelt_type_under_policy_is_one_fault_and_no_rule_piles_on() {
    // Without poisoning the same element draws N003, R004 for a type
    // outside the library, and R011 for a connection end of unknown type.
    let policy = gate::Policy::parse(
        "[dirs]\nlibrary = [\"library\"]\ncontent = [\"model\"]\n[library]\nconnections_approved = true\n[content]\ntyped = true\ntyped_by_library = true\nimports_from_library = true\n[connections]\nuntyped = false\ntyped_by_approved = true\n[[connection]]\ntype = \"Lib::Link\"\nfrom = \"Lib::D\"\nto = \"Lib::D\"\n",
    )
    .expect("policy");
    let sources = vec![
        Source {
            path: "library/lib.sysml".into(),
            text: "library package Lib { part def D; connection def Link { end part s : D; end part t : D; } }".into(),
        },
        Source {
            path: "model/m.sysml".into(),
            text: "package M {\n  private import Lib::*;\n  part a : Dx {\n    part p : D;\n    part q : D;\n    connection c : Link connect p to q;\n  }\n  part e : D;\n  connection ae : Link connect a to e;\n}\n".into(),
        },
    ];
    let out = gate::run(&sources, &policy, &[]);
    assert_eq!(codes(&out), ["N003"], "{out:?}");
    assert!(!out
        .iter()
        .any(|d| d.code == Code::Policy(Rule::TypedByLibrary)));
    assert!(!out
        .iter()
        .any(|d| d.code == Code::Policy(Rule::Connections)));
}

#[test]
fn a_keyword_as_a_name_is_one_fault_however_often_it_is_referenced() {
    let text = "package A {\n  part def action;\n  part a : action;\n  part b : action;\n  part c : action;\n  part d : action;\n  part e : action :> a;\n}\n";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), ["S003"], "{out:?}");
    assert_eq!(out[0].span.map(|s| s.line), Some(2));
}

#[test]
fn an_independent_fault_beside_a_poisoned_element_is_still_reported() {
    // The missing `;` on `b` and the misspelt type of `d` are two causes.
    // Neither depends on the other, so both are reported.
    let text = "package A {\n  part def D;\n  part b : D\n  part c : D;\n  part d : Dz;\n}\n";
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), ["S001", "N003"], "{out:?}");
    assert_eq!(out[1].message, "unresolved name \"Dz\"");
}

#[test]
fn a_partial_member_keeps_its_name_and_the_skipped_run_keeps_its_names() {
    // `a` parsed up to its fault and is poisoned. The run skipped after
    // the fault held `part c`, so `c` is a lost name of the package:
    // a reference to `c` is not reported, a reference to `zz` is.
    let text = "package A {\n  part def D;\n  part a : D = foo bar part c : D;\n  part x : D :> a;\n  part y : D :> c;\n  part z : D :> zz;\n}\n";
    let (model, faults) = scanml::parse_file_all("m.sysml", text);
    assert_eq!(faults.len(), 1, "{faults:?}");
    let a = model.roots[0]
        .members
        .iter()
        .find(|m| m.name.as_deref() == Some("a"))
        .expect("a is kept");
    assert!(a.poisoned.is_some());
    assert_eq!(a.lost, ["c"]);
    let out = resolve(&[("m.sysml", text)]);
    assert_eq!(codes(&out), ["S001", "N003"], "{out:?}");
    assert_eq!(out[1].message, "unresolved name \"zz\"");
}
