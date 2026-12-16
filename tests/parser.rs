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
