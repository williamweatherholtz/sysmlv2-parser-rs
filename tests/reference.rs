//! Behaviour proved against the OMG pilot implementation (jupyter kernel
//! 0.64.0, release 2026-10). Each test names the pilot probe it repeats:
//! the pilot's verdict on the same text is the expected result here.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::missing_panics_doc
)]

use scanml::ast::{Model, RefRole};
use scanml::parse_file;

/// The parse error of one file, or an empty string when it parses.
fn parse_error(path: &str, src: &str) -> String {
    match parse_file(path, src) {
        Ok(_) => String::new(),
        Err(e) => e.message,
    }
}

/// Every message the resolver reports over the files, with the standard
/// library loaded.
fn unresolved(files: &[(&str, &str)]) -> Vec<String> {
    let mut models: Vec<Model> = files
        .iter()
        .map(|(p, s)| parse_file(p, s).expect("parses"))
        .collect();
    let n = models.len();
    let lib = scanml::stdlib::load(&scanml::stdlib::roots_needed(&models)).expect("stdlib");
    models.extend(lib);
    scanml::resolve::check_scoped(&models, n)
        .iter()
        .map(|u| u.message.clone())
        .collect()
}

// ---- imports: pilot probes q1 to q8 ----

#[test]
fn an_import_needs_a_visibility_word() {
    // Pilot q1: `mismatched input 'import' expecting '}'`. Grammar
    // SysML.xtext line 240: `ImportPrefix: visibility = VisibilityIndicator 'import'`.
    let e = parse_error("q1.sysml", "package Q { import ScalarValues::*; }");
    assert!(e.contains("public") && e.contains("private"), "{e}");
    assert_eq!(
        parse_error("ok.sysml", "package Q { private import ScalarValues::*; }"),
        ""
    );
    assert_eq!(
        parse_error("ok.kerml", "package Q { public import ScalarValues::*; }"),
        ""
    );
}

#[test]
fn an_import_resolves_whatever_order_the_imports_come_in() {
    // Pilot q5, q6: 0 issues. Before the fix, scanml failed both.
    let order_a =
        "package T { public import Real; public import RealFunctions::*; attribute x : Real; }";
    let order_b =
        "package T { public import Real; public import ScalarValues::*; attribute x : Real; }";
    let order_c =
        "package T { public import RealFunctions::*; public import Real; attribute x : Real; }";
    for src in [order_a, order_b, order_c] {
        assert_eq!(
            unresolved(&[("t.sysml", src)]),
            Vec::<String>::new(),
            "{src}"
        );
    }
}

#[test]
fn a_private_import_is_not_re_exported() {
    // Pilot v1: `Couldn't resolve reference to Type 'Real'`.
    let src = "package A { private import ScalarValues::*; part def P; }\n\
               package B { private import A::*; attribute x : Real; part p : P; }";
    assert_eq!(
        unresolved(&[("v1.sysml", src)]),
        vec!["unresolved name Real"]
    );
}

// ---- keywords: pilot probe v4, grammar keyword lists ----

#[test]
fn a_keyword_is_not_a_name_unless_quoted() {
    // Pilot v4: `no viable alternative at input 'standard'`, `... 'fork'`.
    let e = parse_error(
        "v4.sysml",
        "package V { attribute def D { attribute standard : ScalarValues::String; } }",
    );
    assert!(e.contains("\"standard\" is a keyword"), "{e}");
    let e = parse_error("v4b.sysml", "package V { part def P { part fork; } }");
    assert!(e.contains("\"fork\" is a keyword"), "{e}");
    assert_eq!(
        parse_error("ok.sysml", "package V { part def P { part 'fork'; attribute 'standard' : ScalarValues::String; } }"),
        ""
    );
}

#[test]
fn a_kerml_file_reserves_its_own_keywords_only() {
    // `exit` is a SysML keyword, not a KerML one; `struct` the reverse.
    assert_eq!(parse_error("ok.kerml", "package K { feature exit; }"), "");
    assert!(parse_error("no.sysml", "package K { part exit; }").contains("keyword"));
    assert_eq!(parse_error("ok.sysml", "package K { part struct; }"), "");
    assert!(parse_error("no.kerml", "package K { feature struct; }").contains("keyword"));
}

// ---- accept: pilot probe v2 and the corpus ----

#[test]
fn a_bare_accept_names_the_payload_type() {
    // Pilot v2: `Couldn't resolve reference to Type 'nope'`.
    let src =
        "package V { state def S { state a; state b; transition first a accept nope then b; } }";
    assert_eq!(
        unresolved(&[("v2.sysml", src)]),
        vec!["unresolved name nope"]
    );
    let ok = "package V { attribute def Sig; state def S { state a; state b; transition first a accept Sig then b; } }";
    assert_eq!(unresolved(&[("ok.sysml", ok)]), Vec::<String>::new());
}

#[test]
fn an_accept_with_a_trigger_names_the_payload() {
    // Corpus ActionTest.sysml: `then accept sig after 10[SI::s];` declares `sig`.
    let src = "package V { action a { then accept sig after 10[SI::s]; } }";
    assert_eq!(unresolved(&[("a.sysml", src)]), Vec::<String>::new());
}

// ---- succession: pilot probe v3 ----

#[test]
fn a_sysml_succession_names_its_source_after_first() {
    // Pilot v3: `no viable alternative at input 'succession'`. Grammar
    // SysML.xtext line 1031: `( SuccessionKeyword UsageDeclaration? )? 'first' ... 'then'`.
    let e = parse_error(
        "v3.sysml",
        "package V { action def A { action x; action y; succession x then y; } }",
    );
    assert!(e.contains("first"), "{e}");
    assert_eq!(
        parse_error(
            "ok.sysml",
            "package V { action def A { action x; action y; succession first x then y; } }"
        ),
        ""
    );
    // KerML.xtext line 896: `'first'? ConnectorEndMember 'then' ...`.
    assert_eq!(
        parse_error(
            "ok.kerml",
            "package V { behavior B { step x; step y; succession x then y; } }"
        ),
        ""
    );
}

// ---- metadata bodies: pilot probe v5 ----

#[test]
fn a_metadata_body_holds_redefinitions_only() {
    // Pilot v5: `missing 'def' at 'n'`. Grammar SysML.xtext line 171,
    // MetadataBodyUsage: `'ref'? (':>>' | 'redefines')? OwnedRedefinition ...`.
    let bad = "package V { private import ScalarValues::*; metadata def M { attribute n : String; } part def P { @M { attribute n = \"x\"; } } }";
    assert!(parse_error("v5.sysml", bad).contains("redefinitions only"));
    let ok = "package V { private import ScalarValues::*; metadata def M { attribute n : String; } part def P { @M { :>> n = \"x\"; } } part def Q { @M { n = \"x\"; } } }";
    assert_eq!(parse_error("ok.sysml", ok), "");
    let def =
        "package V { private import ScalarValues::*; metadata def M { attribute n : String; } }";
    assert_eq!(parse_error("def.sysml", def), "");
}

// ---- members through values and connector ends: pilot probes e1, e2 ----

#[test]
fn an_untyped_usage_bound_to_a_feature_has_that_features_members() {
    // Pilot e1: `grind.grounds` resolves, `grind.nope` does not.
    let src = "package V {\n\
        item def Grounds;\n\
        action def Grind { out grounds : Grounds; }\n\
        part def Grinder { action grindBeans : Grind; }\n\
        part def Machine {\n\
            part grinder : Grinder;\n\
            ref action grind = grinder.grindBeans;\n\
            action mix { in g : Grounds; }\n\
            bind grind.grounds = mix.g;\n\
            bind grind.nope = mix.g;\n\
        }\n}";
    assert_eq!(
        unresolved(&[("e1.sysml", src)]),
        vec!["grind has no member nope"]
    );
}

#[test]
fn a_connector_end_has_the_members_of_what_it_connects() {
    // Pilot e2: `source.fluidFlow` resolves through the connected port,
    // `source.nope` does not.
    let src = "package V {\n\
        item def Water;\n\
        port def Tap { out item fluidFlow : Water; }\n\
        part def Faucet { port pTub : Tap; }\n\
        part def Tub { port pFaucet : ~Tap; }\n\
        connection def Link;\n\
        part def Bath {\n\
            part faucet : Faucet;\n\
            part tub : Tub;\n\
            connection l : Link connect faucet.pTub to tub.pFaucet {\n\
                flow source.fluidFlow to target.fluidFlow;\n\
                flow source.nope to target.fluidFlow;\n\
            }\n\
        }\n}";
    assert_eq!(
        unresolved(&[("e2.sysml", src)]),
        vec!["source has no member nope"]
    );
}

#[test]
fn a_declared_end_binds_in_declaration_order() {
    let src = "package V {\n\
        item def Water;\n\
        port def Tap { out item fluidFlow : Water; }\n\
        part def Faucet { port pTub : Tap; }\n\
        connection def Pipe { end a : Tap; end b : ~Tap; }\n\
        part def Bath {\n\
            part faucet : Faucet; part other : Faucet;\n\
            connection p : Pipe connect faucet.pTub to other.pTub {\n\
                flow a.fluidFlow to b.fluidFlow;\n\
                flow a.nope to b.fluidFlow;\n\
            }\n\
        }\n}";
    assert_eq!(
        unresolved(&[("d.sysml", src)]),
        vec!["a has no member nope"]
    );
}

// ---- root names: pilot probe c5 ----

#[test]
fn a_root_package_may_not_shadow_a_standard_library_package() {
    // Pilot c5 on the sysmlv2-book: `import Ports::*` found the library
    // `Ports`, so `WaterPort` of the model's own `Ports` stayed unresolved.
    let src = "package Ports { port def WaterPort; }\n\
               package Connections { private import Ports::*; part def P { port w : WaterPort; } }";
    let out = unresolved(&[("c5.sysml", src)]);
    assert_eq!(
        out,
        vec![
            "root package Ports shadows the standard library package",
            "root package Connections shadows the standard library package",
        ]
    );
    assert_eq!(
        unresolved(&[("ok.sysml", "package MyPorts { port def WaterPort; }")]),
        Vec::<String>::new()
    );
}

// ---- statement targets: pilot views-library 08 ----

#[test]
fn a_statement_target_must_be_a_usage() {
    // Pilot 08-viewpoint-satisfaction.sysml: `satisfy MeltdownPreventionViewpoint;`
    // on a `viewpoint def` gives `Couldn't resolve reference to Feature`.
    let src = "package V {\n\
        requirement def R;\n\
        requirement r : R;\n\
        part def P { satisfy r; }\n\
        part def Q { satisfy R; }\n}";
    assert_eq!(
        unresolved(&[("s.sysml", src)]),
        vec!["R names a definition, a statement target must be a usage"]
    );
}

#[test]
fn a_render_target_must_resolve() {
    // Pilot sysml-examples drone/Views.sysml:42: `Couldn't resolve reference
    // to Feature 'Spec42ViewRenderings::asSatisfactionMatrix'`.
    let src = "package V { view def A { render Nowhere::asSatisfactionMatrix; } view def B { render Views::asTreeDiagram; } }";
    assert_eq!(
        unresolved(&[("r.sysml", src)]),
        vec!["namespace Nowhere is not defined in any file or library: 1 reference"]
    );
}

#[test]
fn an_expose_target_must_resolve() {
    let src = "package V { part def P; view v { expose P; expose Nope; } }";
    assert_eq!(
        unresolved(&[("x.sysml", src)]),
        vec!["unresolved name Nope"]
    );
}

// ---- action shorthands with expressions: corpus ActionTest.sysml ----

#[test]
fn an_action_shorthand_keeps_its_body_and_expression() {
    let src = "package V { action def A { attribute s : ScalarValues::Integer; action snd send { in :>> payload = s; } action asg assign s := null; action snd2 send 1 via snd; } }";
    assert_eq!(parse_error("a.sysml", src), "");
    let m = parse_file("a.sysml", src).unwrap();
    let a = &m.roots[0].members[0];
    let snd = &a.members[1];
    assert_eq!(snd.name.as_deref(), Some("snd"));
    assert!(snd
        .members
        .iter()
        .any(|x| x.refs.iter().any(|r| r.role == RefRole::Redefinition)));
    let asg = &a.members[2];
    assert!(asg.value.is_some());
}
