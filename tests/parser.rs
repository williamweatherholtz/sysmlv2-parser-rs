//! Parser and gate behaviour on small inputs.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unreadable_literal,
    clippy::missing_panics_doc
)]

use scanml::ast::Kind;
use scanml::gate::{self, Source};
use scanml::parse_file;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[test]
fn parses_the_good_fixture() {
    let m = parse_file("good.sysml", &fixture("good.sysml")).expect("parses");
    assert_eq!(m.roots.len(), 1);
    let root = &m.roots[0];
    assert_eq!(root.kind, Kind::LibraryPackage);
    let truck = root
        .members
        .iter()
        .find(|e| e.name.as_deref() == Some("Truck"))
        .unwrap();
    assert_eq!(truck.kind, Kind::Definition("part".into()));
    assert!(
        truck.members.len() >= 14,
        "members: {}",
        truck.members.len()
    );
}

#[test]
fn reports_a_missing_semicolon_with_its_line() {
    let e = parse_file("bad_syntax.sysml", &fixture("bad_syntax.sysml")).unwrap_err();
    assert_eq!(e.span.line, 4);
}

fn src(path: &str, text: &str) -> Source {
    Source {
        path: path.into(),
        text: text.into(),
    }
}

fn policy() -> gate::Policy {
    gate::Policy::parse("[dirs]\nlibrary = [\"library\"]\ncontent = [\"model\"]\n[[connection]]\ntype = \"A::Link\"\n").unwrap()
}

#[test]
fn gate_resolves_names_across_files() {
    let lib = src(
        "library/a.sysml",
        "library package A { part def P { attribute m : ScalarValues::Real; } }",
    );
    let model = src(
        "model/b.sysml",
        "package B { import A::*; part p : P; part q : A::P; }",
    );
    assert_eq!(gate::run(&[lib, model], &policy(), &[]), [] as [String; 0]);
}

#[test]
fn gate_reports_an_unresolved_type() {
    let lib = src("library/a.sysml", "library package A { part def P; }");
    let model = src("model/b.sysml", "package B { part p : Q; }");
    let faults = gate::run(&[lib, model], &policy(), &[]);
    assert_eq!(faults.len(), 1);
    assert!(faults[0].contains("unresolved name Q"), "{}", faults[0]);
}

#[test]
fn gate_refuses_a_definition_under_model() {
    let model = src("model/b.sysml", "package B { part def P; }");
    let faults = gate::run(&[model], &policy(), &[]);
    assert!(faults
        .iter()
        .any(|f| f.contains("definition belongs in a library directory")));
}

#[test]
fn gate_refuses_a_plain_package_under_library() {
    let lib = src("library/a.sysml", "package A;");
    let faults = gate::run(&[lib], &policy(), &[]);
    assert!(faults.iter().any(|f| f.contains("library packages only")));
}

#[test]
fn subject_is_a_typed_usage() {
    let m = parse_file(
        "s.sysml",
        "library package A { requirement def R { subject s : T; } }",
    )
    .unwrap();
    let r = &m.roots[0].members[0];
    let s = &r.members[0];
    assert_eq!(s.kind, Kind::Usage(String::new()));
    assert_eq!(s.prefixes, vec!["subject".to_string()]);
    assert_eq!(s.refs[0].name.text(), "T");
}

#[test]
fn gate_refuses_a_removed_decision_line() {
    let diff = "--- a/model/decisions.sysml\n+++ b/model/decisions.sysml\n@@ -3 +3 @@\n-    decision d1;\n+    decision d2;\n";
    assert_eq!(gate::check_append_only("d.sysml", diff).len(), 1);
    let add = "+++ b\n@@\n+    decision d2;\n-}\n+}\n";
    assert_eq!(gate::check_append_only("d.sysml", add), [] as [String; 0]);
}

#[test]
fn a_feature_chain_resolves_through_types_and_inheritance() {
    let lib = src(
        "library/a.sysml",
        "library package A { port def P; part def Base { port p : P; } part def Engine :> Base; part def Car { part engine : Engine; } connection def Link { end a : P; end b : P; } }",
    );
    let model = src("model/b.sysml", "package B { import A::*; part car : Car; part other : Base; connection l : Link connect car.engine.p to other.p; }");
    let faults = gate::run(&[lib, model], &policy(), &[]);
    assert!(faults.is_empty(), "{faults:?}");
}

#[test]
fn a_broken_feature_chain_is_reported() {
    let lib = src("library/a.sysml", "library package A { port def P; part def Car { port p : P; } connection def Link { end a : P; end b : P; } }");
    let model = src("model/b.sysml", "package B { import A::*; part car : Car; connection l : Link connect car.wheel.p to car.p; }");
    let faults = gate::run(&[lib, model], &policy(), &[]);
    assert!(
        faults
            .iter()
            .any(|f| f.contains("unresolved name car.wheel.p")),
        "{faults:?}"
    );
}

fn root_member(src: &str, name: &str) -> scanml::ast::Element {
    let m = parse_file("t.sysml", src).expect("parses");
    m.roots[0]
        .members
        .iter()
        .find(|e| e.name.as_deref() == Some(name))
        .cloned()
        .unwrap_or_else(|| panic!("no member {name}"))
}

#[test]
fn then_before_a_modifier_word_declares_a_usage() {
    let o = root_member(
        "package P { occurrence def O { then timeslice t2 { } } }",
        "O",
    );
    let t2 = &o.members[0];
    assert!(matches!(t2.kind, Kind::Usage(_)), "{:?}", t2.kind);
    assert_eq!(t2.name.as_deref(), Some("t2"));
    assert!(t2.refs.is_empty(), "{:?}", t2.refs);
}

#[test]
fn verify_before_a_redefinition_declares_a_usage() {
    let o = root_member(
        "package P { requirement r; verification def V { objective o { verify vmr :>> r; } } }",
        "V",
    );
    let obj = &o.members[0];
    let vmr = &obj.members[0];
    assert_eq!(vmr.name.as_deref(), Some("vmr"));
    assert_eq!(vmr.prefixes[0], "verify");
    assert!(matches!(vmr.kind, Kind::Usage(_)));
}

#[test]
fn a_message_payload_is_a_member_and_its_value_an_expression() {
    let o = root_member(
        "package P { occurrence def O { message m of fuel : Fuel = other.fuel from a to b; } }",
        "O",
    );
    let m = &o.members[0];
    assert_eq!(m.members[0].name.as_deref(), Some("fuel"));
    assert!(m.value.is_some());
    let targets: Vec<_> = m
        .refs
        .iter()
        .filter(|r| r.role == scanml::ast::RefRole::Target)
        .map(|r| r.name.text())
        .collect();
    assert_eq!(targets, ["a", "b"]);
}

#[test]
fn then_before_an_action_word_nests_the_step() {
    let o = root_member(
        "package P { action def A { then accept sig after 10[SI::s]; } }",
        "A",
    );
    let then = &o.members[0];
    assert_eq!(then.kind, Kind::Relationship("then".into()));
    assert_eq!(then.members[0].kind, Kind::Relationship("accept".into()));
    assert!(then.refs.is_empty());
}

#[test]
fn a_use_case_inherits_start_and_done() {
    let faults = gate::run(
        &[Source {
            path: "m.sysml".into(),
            text: "package P { use case def U { first start; then done; } }".into(),
        }],
        &gate::Policy::parse("").unwrap(),
        &[],
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_statement_target_that_does_not_exist_is_reported() {
    for stmt in [
        "satisfy nope by t",
        "verify nope",
        "perform nope",
        "exhibit nope",
        "include nope",
        "first nope",
        "then nope",
    ] {
        let faults = gate::run(
            &[Source {
                path: "m.sysml".into(),
                text: format!("package P {{ part t; action a {{ {stmt}; }} }}"),
            }],
            &gate::Policy::parse("").unwrap(),
            &[],
        );
        assert!(
            faults.iter().any(|f| f.contains("unresolved name nope")),
            "{stmt}: {faults:?}"
        );
    }
}
