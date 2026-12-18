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
    // The fault is where the ";" belongs: right after the token before the
    // next member, on line 3, not at the next member on line 4.
    assert_eq!(e.span.map(|s| s.line), Some(3));
    assert_eq!(e.code, scanml::Code::ExpectedToken);
    assert!(
        e.message.starts_with("expected \";\" or \"{\" after"),
        "{}",
        e.message
    );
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
        "package B { private import A::*; part p : P; part q : A::P; }",
    );
    assert_eq!(
        gate::run(&[lib, model], &policy(), &[])
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<String>>(),
        [] as [String; 0]
    );
}

#[test]
fn gate_reports_an_unresolved_type() {
    let lib = src("library/a.sysml", "library package A { part def P; }");
    let model = src("model/b.sysml", "package B { part p : Q; }");
    let faults = gate::run(&[lib, model], &policy(), &[])
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<String>>();
    assert_eq!(faults.len(), 1);
    assert!(faults[0].contains("unresolved name \"Q\""), "{}", faults[0]);
}

#[test]
fn gate_refuses_a_definition_under_model() {
    let model = src("model/b.sysml", "package B { part def P; }");
    let faults = gate::run(&[model], &policy(), &[])
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<String>>();
    assert!(faults
        .iter()
        .any(|f| f.contains("is in a content directory")));
}

#[test]
fn gate_refuses_a_plain_package_under_library() {
    let lib = src("library/a.sysml", "package A;");
    let faults = gate::run(&[lib], &policy(), &[])
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<String>>();
    assert!(faults
        .iter()
        .any(|f| f.contains("in a library directory is not a library package")));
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
    assert_eq!(
        gate::check_append_only("d.sysml", diff)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<String>>()
            .len(),
        1
    );
    let add = "+++ b\n@@\n+    decision d2;\n-}\n+}\n";
    assert_eq!(
        gate::check_append_only("d.sysml", add)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<String>>(),
        [] as [String; 0]
    );
}

#[test]
fn a_feature_chain_resolves_through_types_and_inheritance() {
    let lib = src(
        "library/a.sysml",
        "library package A { port def P; part def Base { port p : P; } part def Engine :> Base; part def Car { part engine : Engine; } connection def Link { end a : P; end b : P; } }",
    );
    let model = src("model/b.sysml", "package B { private import A::*; part car : Car; part other : Base; connection l : Link connect car.engine.p to other.p; }");
    let faults = gate::run(&[lib, model], &policy(), &[])
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<String>>();
    assert!(faults.is_empty(), "{faults:?}");
}

#[test]
fn a_broken_feature_chain_is_reported() {
    let lib = src("library/a.sysml", "library package A { port def P; part def Car { port p : P; } connection def Link { end a : P; end b : P; } }");
    let model = src("model/b.sysml", "package B { private import A::*; part car : Car; connection l : Link connect car.wheel.p to car.p; }");
    let faults = gate::run(&[lib, model], &policy(), &[])
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<String>>();
    assert!(
        faults
            .iter()
            .any(|f| f.contains("[N002] \"car\" has no member \"wheel\"")),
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
    )
    .iter()
    .map(ToString::to_string)
    .collect::<Vec<String>>();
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
        )
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<String>>();
        assert!(
            faults
                .iter()
                .any(|f| f.contains("unresolved name \"nope\"")),
            "{stmt}: {faults:?}"
        );
    }
}

fn resolves(text: &str) -> Vec<String> {
    gate::run(
        &[Source {
            path: "m.sysml".into(),
            text: text.into(),
        }],
        &gate::Policy::parse("").unwrap(),
        &[],
    )
    .iter()
    .map(ToString::to_string)
    .collect()
}

// Shapes found in community models: Douglass's SysML v2 MasterClass,
// elan8's drone, the sysmlv2-book coffee machine, cnscockburn's ship.

#[test]
fn a_named_metadata_usage_with_a_type() {
    let p = root_member(
        "package P { metadata def Info; part x { @info : Info { } } }",
        "x",
    );
    let m = &p.members[0];
    assert_eq!(m.kind, Kind::Usage("metadata".into()));
    assert_eq!(m.name.as_deref(), Some("info"));
}

#[test]
fn a_short_name_before_a_bare_name() {
    let e = root_member(
        "package P { enum def Gas { <o2> Oxygen; <he> Helium; } }",
        "Gas",
    );
    assert_eq!(e.members[0].name.as_deref(), Some("Oxygen"));
    assert_eq!(e.members[0].short_name.as_deref(), Some("o2"));
    assert_eq!(e.members.len(), 2);
}

#[test]
fn a_default_value_with_assignment_form() {
    let d = root_member(
        "package P { part def D { attribute n : Real default := 0; } }",
        "D",
    );
    assert!(d.members[0].value.is_some());
}

#[test]
fn a_transition_from_a_qualified_source() {
    let s = root_member(
        "package P { state def S { state Off; transition Actions::Action::start then Off; } }",
        "S",
    );
    let t = &s.members[1];
    assert_eq!(t.kind, Kind::Usage("transition".into()));
    assert_eq!(t.name, None);
    assert_eq!(t.refs[0].name.text(), "Actions::Action::start");
}

#[test]
fn a_qualified_segment_inside_a_feature_chain() {
    let a = root_member(
        "package P { action a { action b { out n; } succession flow b.n.P::x to b.n; } }",
        "a",
    );
    let f = &a.members[1];
    assert_eq!(f.refs[0].name.text(), "b.n.P::x");
}

#[test]
fn an_if_step_in_a_use_case_body() {
    let u = root_member(
        "package P { use case u { action a; if not x then a; if y { action b; } else { action c; } } }",
        "u",
    );
    assert_eq!(u.members[1].kind, Kind::Relationship("if".into()));
    assert_eq!(u.members[3].kind, Kind::Relationship("if".into()));
}

#[test]
fn a_transition_effect_ends_at_then() {
    let s = root_member(
        "package P { action def E; state def S { state a; state b; transition t first a do action effect : E then b; } }",
        "S",
    );
    let t = &s.members[2];
    assert_eq!(t.members[0].name.as_deref(), Some("effect"));
    assert_eq!(t.members[0].refs[0].name.text(), "E");
    assert!(t.refs.iter().any(|r| r.name.text() == "b"), "{:?}", t.refs);
}

#[test]
fn a_timeslice_is_an_occurrence() {
    let faults = resolves(
        "package P { occurrence def O { timeslice rampUp; snapshot t0; constraint { rampUp.startShot != t0.endShot } } }",
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_perform_does_not_hide_the_action_it_performs() {
    let faults =
        resolves("package P { action def F { action pumpIn; while true { perform pumpIn; } } }");
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn an_assignment_does_not_hide_the_typed_return() {
    let faults = resolves(
        "package P { item def R { attribute d : ScalarValues::Real; } calc def C { return r : R; } case def K { return planned : R; planned = C(); objective { require constraint { planned.d > 0 } } } }",
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_single_import_brings_the_short_name() {
    let faults = resolves(
        "package P { private import SI::volt; private import ScalarValues::Real; attribute v : Real = 12.0 [V]; }",
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn an_element_spans_its_header_and_a_name_spans_the_name_token() {
    use scanml::Span;
    let m = parse_file(
        "t.sysml",
        "package P {\n  abstract part def A :> B {\n    part b : B;\n  }\n  private import X::*;\n}\n",
    )
    .unwrap();
    let p = &m.roots[0];
    assert_eq!(p.span, Span::range(1, 1, 1, 10));
    assert_eq!(p.name_span, Some(Span::range(1, 9, 1, 10)));
    let a = &p.members[0];
    assert_eq!(a.span, Span::range(2, 3, 2, 22));
    assert_eq!(a.name_span, Some(Span::range(2, 21, 2, 22)));
    assert_eq!(a.refs[0].name.span, Span::range(2, 26, 2, 27));
    let b = &a.members[0];
    assert_eq!(b.span, Span::range(3, 5, 3, 11));
    let i = &p.members[1];
    assert_eq!(i.span, Span::range(5, 3, 5, 22));
    assert_eq!(i.name_span, None);
    assert_eq!(i.refs[0].name.span, Span::range(5, 18, 5, 19));
}
