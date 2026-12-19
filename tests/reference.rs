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
    assert!(e.contains("visibility word"), "{e}");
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
        vec!["unresolved name \"Real\""]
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
        vec!["unresolved name \"nope\""]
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
        vec!["\"grind\" has no member \"nope\""]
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
        vec!["\"source\" has no member \"nope\""]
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
        vec!["\"a\" has no member \"nope\""]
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
            "root package \"Ports\" shadows the standard library package",
            "root package \"Connections\" shadows the standard library package",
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
        vec!["\"R\" names a definition, a statement target must be a usage"]
    );
}

#[test]
fn a_render_target_must_resolve() {
    // Pilot sysml-examples drone/Views.sysml:42: `Couldn't resolve reference
    // to Feature 'Spec42ViewRenderings::asSatisfactionMatrix'`.
    let src = "package V { view def A { render Nowhere::asSatisfactionMatrix; } view def B { render Views::asTreeDiagram; } }";
    assert_eq!(
        unresolved(&[("r.sysml", src)]),
        vec!["namespace \"Nowhere\" is not defined in any file or library: 1 reference"]
    );
}

#[test]
fn an_expose_target_must_resolve() {
    let src = "package V { part def P; view v { expose P; expose Nope; } }";
    assert_eq!(
        unresolved(&[("x.sysml", src)]),
        vec!["unresolved name \"Nope\""]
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

// ---- community models, third pass: pilot probes p1 to p13 ----

#[test]
fn a_kerml_relation_word_is_a_name_in_a_sysml_file() {
    // Pilot p1: 0 issues for `attribute inverse : String;`.
    assert_eq!(
        parse_error(
            "p1.sysml",
            "package P { attribute def String; part def A { attribute inverse : String; } }"
        ),
        ""
    );
    // In a KerML file `inverse of` is a relation.
    let m = parse_file(
        "p1.kerml",
        "package P { feature a; feature b inverse of a; }",
    )
    .unwrap();
    assert_eq!(m.roots[0].members.len(), 2);
}

#[test]
fn a_qualified_flow_end_parses_and_is_not_accessible() {
    // Pilot p2, p12: syntax accepted, then `Cannot identify flow end (use
    // dot notation)`. The pilot warns `Flow ends should use dot notation`.
    let src = "package P { port def Q { out attribute energyOut; in attribute energyIn; } part def A { port supplierPort : Q; port consumerPort : ~Q; flow supplierPort::energyOut to consumerPort::energyIn; } }";
    assert_eq!(parse_error("p2.sysml", src), "");
    let u = unresolved(&[("p2.sysml", src)]);
    assert_eq!(u.len(), 2, "{u:?}");
    assert!(
        u[0].contains("supplierPort::energyOut") && u[0].contains("reaches a nested feature"),
        "{u:?}"
    );
    let dotted = src
        .replace("supplierPort::energyOut", "supplierPort.energyOut")
        .replace("consumerPort::energyIn", "consumerPort.energyIn");
    assert_eq!(unresolved(&[("p2b.sysml", &dotted)]), Vec::<String>::new());
}

#[test]
fn a_qualified_segment_after_a_chain_names_an_enumeration_value() {
    // Pilot p6: 0 issues for `cu.charging::a` and `cu.charging == cu.charging::a`.
    // Pilot p11: `Must be a valid feature` when `a` is an attribute, not a value.
    let ok = "package P { enum def Mode { a; b; } part def CU { attribute charging : Mode; } part cu : CU; attribute x = cu.charging::a; attribute y = cu.charging == cu.charging::a; }";
    assert_eq!(unresolved(&[("p6.sysml", ok)]), Vec::<String>::new());
    let bad = "package P { attribute def Mode { attribute a; } part def CU { attribute charging : Mode; } part cu : CU; attribute x = cu.charging::a; }";
    let u = unresolved(&[("p11.sysml", bad)]);
    assert_eq!(u.len(), 1, "{u:?}");
    assert!(u[0].contains("cu.charging::a"), "{u:?}");
}

#[test]
fn a_qualified_name_through_a_usage_is_not_accessible() {
    // Pilot p5, p10: `Must be an accessible feature (use dot notation for
    // nesting)` for `fuelTank::mass`, owned or inherited.
    for src in [
        "package P { part def T { attribute mass; } part fuelTank : T; constraint c { fuelTank::mass > 0 } }",
        "package P { part fuelTank { attribute mass; } constraint c { fuelTank::mass > 0 } }",
    ] {
        let u = unresolved(&[("p5.sysml", src)]);
        assert_eq!(u.len(), 1, "{u:?}");
        assert!(u[0].contains("fuelTank::mass") && u[0].contains("reaches a nested feature"), "{u:?}");
        let dotted = src.replace("fuelTank::mass", "fuelTank.mass");
        assert_eq!(unresolved(&[("p5b.sysml", &dotted)]), Vec::<String>::new());
    }
}

#[test]
fn a_metadata_prefix_takes_a_short_name_without_a_kind_word() {
    // Pilot p7, p9: 0 issues.
    for src in [
        "package P { metadata def SO; #SO <'OBJ-B1'> 'Market Leader' { } }",
        "package P { metadata def SO; #SO 'Market Leader'; #SO <s2> second; }",
    ] {
        assert_eq!(parse_error("p7.sysml", src), "", "{src}");
        let m = parse_file("p7.sysml", src).unwrap();
        let names: Vec<&str> = m.roots[0]
            .members
            .iter()
            .filter_map(|e| e.name.as_deref())
            .collect();
        assert!(names.contains(&"Market Leader"), "{names:?}");
    }
}

#[test]
fn a_unit_takes_no_at_sign_and_id_is_not_a_keyword() {
    // Pilot p3: `no viable alternative at input '['` for `75 @[kg]`.
    // Pilot p4: 0 issues for `5[SI::kg]`.
    // Pilot p8: `no viable alternative at input ''1''` for `requirement id '1' r`.
    assert_ne!(
        parse_error(
            "p3.sysml",
            "package P { private import SI::*; attribute m = 75 @[kg]; }"
        ),
        ""
    );
    assert_eq!(
        parse_error(
            "p4.sysml",
            "package P { private import SI::*; attribute m = 5[SI::kg]; }"
        ),
        ""
    );
    assert_ne!(
        parse_error(
            "p8.sysml",
            "package P { requirement def R; requirement id '1' r : R { } }"
        ),
        ""
    );
}

#[test]
fn accessibility_follows_the_pilots_can_access_rule() {
    // The crossed type must be a featuring type of the context: the
    // context, a scope that encloses it, a base of one of those, or the
    // type of an enclosing invocation. Enumeration values, variants and
    // nested definitions are exempt. Pilot: v1, v2, v8, n1, n3 (Cfg), v4
    // and w4 give 0 accessibility issues; v3, v7, v9 (`d::e`), v10 (`b`),
    // n2 and n3 (Other) give `Must be an accessible feature`.
    let ok = [
        "package P { variation part def V { variant part a; variant part b; } part def W { part v : V; } part w : W; part x : V = w.v::a; }",
        "package P { part a { attribute m; part p { attribute k = a::m; } } }",
        "package P { part def CU { attribute charging; part p { attribute k = CU::charging; } } }",
        "package P { private import ScalarValues::*; flow def CS { attribute speed : Real; } port def Pt { out item c : CS; } part def A { port p : Pt; action a { send new CS(CS::speed) via p; } } }",
        "package P { occurrence def Tree { occurrence camera; } occurrence def Cfg :> Tree { ref occurrence x = Tree::camera; } }",
        "package P { private import KerML::*; part a { part l; } attribute x = a::l meta KerML::Feature; }",
        "package P { enum def Role { Overlord; Minion; } part def Co { attribute EmployeeRole : Role; attribute boss : Role = EmployeeRole::Overlord; } }",
        "package P { part def Triangle { attribute width; attribute length; } part def RightTriangle :> Triangle { attribute h = Triangle::width + Triangle::length; } }",
        "package P { private import KerML::*; package Meta { filter Element::name == \"System\"; } }",
        "package P { part def A { attribute m; } part a : A { attribute k = a::m; } }",
    ];
    for src in ok {
        assert_eq!(
            unresolved(&[("ok.sysml", src)]),
            Vec::<String>::new(),
            "{src}"
        );
    }
    let refused = [
        "package P { part a { attribute m; } part b { attribute k = a::m; } }",
        "package P { part def CU { attribute charging; } attribute y = CU::charging; }",
        "package P { enum def E { x; } part def D { enum e : E; } part d : D; attribute z = d::e; }",
        "package P { part def A { attribute m; } part a : A; part b { attribute j = a::m; } }",
        "package P { private import ScalarValues::*; item def F { attribute m : Real; } part def T { ref item fuel : F; attribute max : Real; assert constraint { fuel::m <= max } } }",
        "package P { occurrence def Tree { occurrence camera; } occurrence def Other { ref occurrence y = Tree::camera; } }",
    ];
    for src in refused {
        let u = unresolved(&[("bad.sysml", src)]);
        assert_eq!(u.len(), 1, "{src}\n{u:?}");
        assert!(u[0].contains("reaches a nested feature"), "{u:?}");
    }
}

// ---- visibility and import order: KerML 7.3.2.1 and 7.2.5.4 ----

#[test]
fn an_inherited_member_hides_an_imported_one() {
    // KerML 7.3.2.1: a membership that would be imported is hidden by an
    // inherited membership with the same name. Pilot `KerMLScope` resolves
    // owned, then inherited, then imported. `v` is `Base::v`, which has
    // `w`, not `S::v`, which has `q`.
    let src = "package A { part def Base { part v { part w; } } package S { part v { part q; } } }\n\
        package B { part def Sub :> A::Base { public import A::S::*; part k; connect v.w to k; connect v.q to k; } }";
    assert_eq!(
        unresolved(&[("o.sysml", src)]),
        vec!["\"v\" has no member \"q\""]
    );
}

#[test]
fn a_recursive_import_brings_the_namespace_itself() {
    // KerML 7.2.5.4: `import P::**` imports `P`, then its members at
    // every depth. `import P::*::**` would leave `P` out.
    let src = "package Outer { package P { part def X; } }\n\
        package Q { public import Outer::P::**; part x : P::X; part y : X; }";
    assert_eq!(unresolved(&[("r.sysml", src)]), Vec::<String>::new());
}
