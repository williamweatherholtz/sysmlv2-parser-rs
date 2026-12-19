//! Targeted tests for every class of behavior the discipline rules enforce:
//! homes, typing, library types, owned usages, library imports, requirement
//! constraints, units, naming, coverage, approved connections, metadata,
//! statements and append-only files. Each test holds one case and names
//! the behavior it proves.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::missing_panics_doc
)]

use scanml::gate::{self, check_append_only, Policy, Source};

fn src(path: &str, text: &str) -> Source {
    Source {
        path: path.into(),
        text: text.into(),
    }
}

const LIBRARY: &str = r"library package Kinds {
    part def Vehicle { attribute mass : ScalarValues::Real; port plug : Plug; }
    part def Tractor :> Vehicle;
    part def YardTractor :> Tractor;
    part def Engine { port plug : Plug; }
    port def Plug;
    enum def Color { red; blue; }
    requirement def Need;
    requirement def SafetyNeed :> Need;
    constraint def Limit;
    action def Function;
    connection def Link { end a : Vehicle; end b : Engine; }
    connection def Drive :> Link;
    metadata def Approval;
    alias Truck for Vehicle;
    package Nested { part def Wheel; }
}";

const POLICY: &str = r#"
[dirs]
library = ["library"]
content = ["model"]

[library]
metadata = false
metadata_exceptions = ["Kinds::Approval"]

[content]
typed = true
typed_by_library = true
types = ["Kinds::Vehicle", "Kinds::Engine", "Kinds::Plug", "Kinds::Color", "Kinds::Need", "Kinds::Limit", "Kinds::Function", "Kinds::Link", "Kinds::Nested::Wheel", "Kinds::Approval", "ScalarValues::Real"]
references = false
imports_from_library = true
requirement_constraint = true
metadata = false
metadata_exceptions = ["Kinds::Approval"]

[connections]
untyped = false

[[connection]]
type = "Kinds::Link"
from = "Kinds::Vehicle"
to = "Kinds::Engine"

[expressions]
literals_need_units = true

[naming]
definitions = "UpperCamel"
usages = "lowerCamel"
packages = "UpperCamel"

[[coverage]]
every = "Kinds::Need"
by = "satisfy"

[[coverage]]
every = "Kinds::Function"
by = "allocate"
"#;

const HEAD: &str = "package Fleet { private import Kinds::*; private import SI::*; private import ScalarValues::*;\n";

fn model(body: &str) -> String {
    format!("{HEAD}{body}\n}}")
}

fn run_with(policy: &str, files: &[(&str, &str)]) -> Vec<String> {
    let policy = Policy::parse(policy).unwrap();
    let sources: Vec<Source> = files.iter().map(|(p, t)| src(p, t)).collect();
    gate::run(&sources, &policy, &[])
        .iter()
        .map(ToString::to_string)
        .collect()
}

fn run(body: &str) -> Vec<String> {
    run_with(
        POLICY,
        &[
            ("library/kinds.sysml", LIBRARY),
            ("model/m.sysml", &model(body)),
        ],
    )
}

fn passes(body: &str) {
    let faults = run(body);
    assert_eq!(faults, [] as [String; 0]);
}

fn refused(body: &str, text: &str) {
    let faults = run(body);
    assert!(
        faults.iter().any(|f| f.contains(text)),
        "no fault holds {text:?}: {faults:?}"
    );
}

fn one_fault(body: &str, text: &str) {
    let faults = run(body);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains(text), "{faults:?}");
}

fn policy_with(from: &str, to: &str) -> String {
    assert!(POLICY.contains(from), "policy lacks {from:?}");
    POLICY.replace(from, to)
}

/// The policy without its coverage rules, for a model with another library.
fn policy_uncovered() -> String {
    let i = POLICY.find("[[coverage]]").unwrap();
    POLICY[..i].to_string()
}

/// Run a model against another library, with the coverage rules off.
fn run_lib(library: &str, model_text: &str) -> Vec<String> {
    run_with(
        &policy_uncovered(),
        &[
            ("library/kinds.sysml", library),
            ("model/m.sysml", model_text),
        ],
    )
}

// ---------------------------------------------------------------- homes

#[test]
fn a_plain_package_nested_in_a_library_package_passes() {
    passes("part wheel : Nested::Wheel;");
}

#[test]
fn a_library_package_under_content_is_refused() {
    let faults = run_with(
        POLICY,
        &[
            ("library/kinds.sysml", LIBRARY),
            ("model/m.sysml", "library package Fleet { }"),
        ],
    );
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("library package"), "{faults:?}");
}

#[test]
fn a_definition_nested_inside_a_content_usage_is_refused() {
    one_fault("part truck : Vehicle { part def Inner; }", "definition");
}

#[test]
fn a_file_outside_both_directories_is_not_disciplined() {
    let faults = run_with(
        POLICY,
        &[
            ("library/kinds.sysml", LIBRARY),
            ("docs/d.sysml", "package docs { part x; }"),
            ("model/m.sysml", &model("")),
        ],
    );
    assert_eq!(faults, [] as [String; 0]);
}

// --------------------------------------------------------------- typing

#[test]
fn an_untyped_port_is_refused() {
    one_fault(
        "part truck : Vehicle { port x; }",
        "port \"x\" carries no type",
    );
}

#[test]
fn an_untyped_attribute_with_a_value_is_refused() {
    one_fault(
        "part truck : Vehicle { attribute w = 3.0[kg]; }",
        "attribute \"w\" carries no type",
    );
}

#[test]
fn an_untyped_item_is_refused() {
    one_fault("item cargo;", "item \"cargo\" carries no type");
}

#[test]
fn an_untyped_action_is_refused_and_is_not_a_coverage_subject() {
    one_fault("action move;", "action \"move\" carries no type");
}

#[test]
fn a_subset_inherits_its_type() {
    passes("part truck : Vehicle; part spare :> truck;");
}

#[test]
fn an_inline_constraint_needs_no_type() {
    passes("part truck : Vehicle { constraint { truck.mass > 0.0[kg] } }");
}

#[test]
fn a_metadata_usage_needs_no_type_and_passes_as_an_exception() {
    passes("part truck : Vehicle { @Approval; }");
}

#[test]
fn an_enum_value_resolves_through_its_definition() {
    passes("part truck : Vehicle { attribute paint : Color = Color::red; }");
}

#[test]
fn an_enum_value_is_in_scope_through_the_attribute_type() {
    passes("part truck : Vehicle { attribute paint : Color = red; }");
}

#[test]
fn a_name_outside_the_enum_does_not_resolve() {
    refused(
        "part truck : Vehicle { attribute paint : Color = green; }",
        "green",
    );
}

#[test]
fn a_type_named_through_a_library_alias_passes() {
    passes("part truck : Truck;");
}

#[test]
fn a_type_in_a_nested_library_package_passes_by_qualified_name() {
    passes("part wheel : Kinds::Nested::Wheel;");
}

#[test]
fn a_type_in_a_nested_library_package_passes_by_recursive_import() {
    passes("private import Kinds::**; part wheel : Wheel;");
}

#[test]
fn a_standard_library_type_in_the_list_passes() {
    passes("attribute m : Real = 1.0[kg];");
}

#[test]
fn a_standard_library_type_outside_the_list_is_refused() {
    one_fault(
        "attribute s : String = \"x\";",
        "type \"String\" is not in the policy's list of types",
    );
}

#[test]
fn a_two_step_specialization_of_a_listed_type_passes() {
    passes("part t : YardTractor;");
}

// ----------------------------------------------------------- references

#[test]
fn a_ref_item_is_refused() {
    one_fault(
        "ref item cargo : Vehicle;",
        "ref usage \"cargo\" is not allowed in content",
    );
}

#[test]
fn a_ref_in_a_library_passes() {
    let faults = run_lib(
        "library package Kinds { part def A; part def B { ref part a : A; } }",
        "package Fleet { }",
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_ref_passes_when_references_are_allowed() {
    let policy = policy_with("references = false", "references = true");
    let faults = run_with(
        &policy,
        &[
            ("library/kinds.sysml", LIBRARY),
            ("model/m.sysml", &model("ref part truck : Vehicle;")),
        ],
    );
    assert_eq!(faults, [] as [String; 0]);
}

// -------------------------------------------------------------- imports

#[test]
fn an_import_of_a_content_member_is_refused() {
    let faults = run_with(
        POLICY,
        &[
            ("library/kinds.sysml", LIBRARY),
            ("model/a.sysml", &model("part truck : Vehicle;")),
            (
                "model/b.sysml",
                "package Yard { private import Fleet::truck; }",
            ),
        ],
    );
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("import"), "{faults:?}");
}

#[test]
fn a_recursive_import_of_content_is_refused() {
    let faults = run_with(
        POLICY,
        &[
            ("library/kinds.sysml", LIBRARY),
            ("model/a.sysml", &model("")),
            (
                "model/b.sysml",
                "package Yard { private import Fleet::**; }",
            ),
        ],
    );
    assert_eq!(faults.len(), 1, "{faults:?}");
}

#[test]
fn an_import_of_a_nested_library_package_passes() {
    passes("private import Kinds::Nested::*; part wheel : Wheel;");
}

#[test]
fn an_import_inside_a_usage_body_passes() {
    passes("part truck : Vehicle { private import Kinds::Nested::*; part w : Wheel; }");
}

#[test]
fn an_import_of_a_missing_package_is_refused_once_by_the_resolver_and_once_by_the_rule() {
    let faults = run("private import Nope::*;");
    assert_eq!(faults.len(), 2, "{faults:?}");
}

#[test]
fn an_alias_in_content_to_a_library_definition_passes() {
    passes("alias Lorry for Vehicle; part truck : Lorry;");
}

// ------------------------------------------------------- requirements

#[test]
fn an_assumed_constraint_satisfies_the_rule() {
    passes("requirement r : Need { assume constraint { true } } part t : Vehicle; satisfy r by t;");
}

#[test]
fn a_typed_constraint_usage_satisfies_the_rule() {
    passes("requirement r : Need { constraint lim : Limit; } part t : Vehicle; satisfy r by t;");
}

#[test]
fn a_requirement_with_only_a_subject_is_refused() {
    refused(
        "requirement r : Need { subject v : Vehicle; } part t : Vehicle; satisfy r by t;",
        "requirement \"r\" holds no constraint",
    );
}

#[test]
fn a_nested_requirement_needs_its_own_constraint() {
    let faults = run(
        "requirement outer : Need { require constraint { true } requirement inner : Need { } } \
         part t : Vehicle; satisfy outer, outer.inner by t;",
    );
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("requirement \"inner\" holds no constraint"));
}

#[test]
fn a_requirement_definition_in_the_library_needs_no_constraint() {
    passes("");
}

#[test]
fn a_requirement_with_only_documentation_is_refused() {
    refused(
        "requirement r : Need { doc /* words */ } part t : Vehicle; satisfy r by t;",
        "requirement \"r\" holds no constraint",
    );
}

// ---------------------------------------------------------------- units

#[test]
fn a_multiplicity_is_not_a_bare_literal() {
    passes("part wheels : Nested::Wheel[4];");
}

#[test]
fn a_multiplicity_range_is_not_a_bare_literal() {
    passes("part wheels : Nested::Wheel[0..*];");
}

#[test]
fn a_string_literal_needs_no_unit() {
    passes("attribute m : Real = 1.0[kg]; part truck : Vehicle { doc /* \"x\" */ }");
}

#[test]
fn a_literal_with_a_derived_unit_passes() {
    passes("attribute v : Real = 1.5[m/s];");
}

#[test]
fn a_bare_factor_beside_a_unit_literal_is_refused() {
    one_fault("attribute m : Real = 2 * 3.0[kg];", "literal 2");
}

#[test]
fn a_negated_unit_literal_passes() {
    passes("attribute m : Real = -5.0[kg];");
}

#[test]
fn an_exponent_literal_with_a_unit_passes() {
    passes("attribute m : Real = 1e3[kg];");
}

#[test]
fn a_bare_literal_in_the_library_is_not_checked() {
    let faults = run_lib(
        "library package Kinds { part def V { attribute n : ScalarValues::Real = 3; } }",
        "package Fleet { }",
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_bare_literal_in_a_constraint_is_refused() {
    refused(
        "requirement r : Need { subject v : Vehicle; require constraint { v.mass < 2000 } } part t : Vehicle; satisfy r by t;",
        "literal 2000",
    );
}

#[test]
fn a_bare_literal_passes_when_units_are_not_needed() {
    let policy = policy_with("literals_need_units = true", "literals_need_units = false");
    let faults = run_with(
        &policy,
        &[
            ("library/kinds.sysml", LIBRARY),
            ("model/m.sysml", &model("attribute m : Real = 3;")),
        ],
    );
    assert_eq!(faults, [] as [String; 0]);
}

// --------------------------------------------------------------- naming

#[test]
fn an_upper_camel_usage_is_refused() {
    one_fault("part Truck : Vehicle;", "name \"Truck\" is not lowerCamel");
}

#[test]
fn a_lower_camel_package_is_refused() {
    one_fault("package yard { }", "name \"yard\" is not UpperCamel");
}

#[test]
fn a_quoted_name_with_a_space_is_refused() {
    one_fault("part 'yard truck' : Vehicle;", "is not lowerCamel");
}

#[test]
fn a_short_name_is_not_checked() {
    passes("part <YT> yardTruck : Vehicle;");
}

#[test]
fn an_underscore_is_refused() {
    one_fault("part yard_truck : Vehicle;", "is not lowerCamel");
}

#[test]
fn a_digit_inside_a_name_passes() {
    passes("part truck2 : Vehicle;");
}

#[test]
fn a_library_definition_in_lower_camel_is_refused() {
    let faults = run_lib(
        "library package Kinds { part def vehicle; }",
        "package Fleet { }",
    );
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("name \"vehicle\" is not UpperCamel"));
}

#[test]
fn any_form_accepts_every_name() {
    let policy = policy_with("usages = \"lowerCamel\"", "usages = \"any\"");
    let faults = run_with(
        &policy,
        &[
            ("library/kinds.sysml", LIBRARY),
            ("model/m.sysml", &model("part 'Yard Truck_1' : Vehicle;")),
        ],
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_non_ascii_letter_counts_by_its_case() {
    // A name with a letter outside ASCII is written quoted, KerMLExpressions.xtext
    // line 559 `ID`. The case rule reads the letter all the same.
    passes("part 'über' : Vehicle; package 'Über' { }");
}

#[test]
fn an_enum_value_is_a_usage_and_follows_the_usage_form() {
    let faults = run_lib(
        "library package Kinds { enum def Color { Red; } }",
        "package Fleet { }",
    );
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("name \"Red\" is not lowerCamel"));
}

// ------------------------------------------------------------- coverage

#[test]
fn a_short_satisfy_inside_the_part_covers_the_requirement() {
    passes("requirement r : Need { require constraint { true } } part t : Vehicle { satisfy r; }");
}

#[test]
fn a_satisfy_by_qualified_name_across_files_covers_the_requirement() {
    let faults = run_with(
        POLICY,
        &[
            ("library/kinds.sysml", LIBRARY),
            (
                "model/a.sysml",
                &model("requirement r : Need { require constraint { true } }"),
            ),
            (
                "model/b.sysml",
                "package Yard { private import Kinds::*; part t : Vehicle; satisfy Fleet::r by t; }",
            ),
        ],
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_specialized_requirement_kind_is_a_subject() {
    one_fault(
        "requirement r : SafetyNeed { require constraint { true } }",
        "\"r\" is not covered by any \"satisfy\" statement",
    );
}

#[test]
fn an_allocate_with_several_subjects_covers_each() {
    passes("action move : Function; action lift : Function; part t : Vehicle; allocate move, lift to t;");
}

#[test]
fn a_requirement_nested_in_a_part_is_a_subject() {
    one_fault(
        "part t : Vehicle { requirement r : Need { require constraint { true } } }",
        "\"r\" is not covered by any \"satisfy\" statement",
    );
}

#[test]
fn a_requirement_satisfied_twice_passes() {
    passes("requirement r : Need { require constraint { true } } part t : Vehicle; part u : Vehicle; satisfy r by t; satisfy r by u;");
}

#[test]
fn a_satisfy_of_a_missing_name_leaves_the_requirement_uncovered() {
    let faults = run(
        "requirement r : Need { require constraint { true } } part t : Vehicle; satisfy nope by t;",
    );
    assert!(faults.iter().any(|f| f.contains("nope")), "{faults:?}");
    assert!(
        faults.iter().any(|f| f.contains("\"r\" is not covered")),
        "{faults:?}"
    );
}

// ---------------------------------------------------------- connections

#[test]
fn an_approved_connection_with_the_right_ends_passes() {
    passes("part t : Vehicle; part e : Engine; connection l : Link connect t to e;");
}

#[test]
fn swapped_ends_are_refused() {
    refused(
        "part t : Vehicle; part e : Engine; connection l : Link connect e to t;",
        "end",
    );
}

#[test]
fn an_end_named_by_a_feature_chain_passes() {
    passes("part t : Vehicle { part e : Engine; } connection l : Link connect t to t.e;");
}

#[test]
fn an_end_typed_by_a_specialization_passes() {
    passes("part t : YardTractor; part e : Engine; connection l : Link connect t to e;");
}

#[test]
fn an_untyped_connect_between_ports_is_refused() {
    one_fault(
        "part t : Vehicle; part e : Engine; connect t.plug to e.plug;",
        "untyped connect",
    );
}

#[test]
fn a_connection_typed_by_a_library_subtype_of_an_approved_type_passes() {
    passes("part t : Vehicle; part e : Engine; connection d : Drive connect t to e;");
}

#[test]
fn a_connection_without_ends_passes() {
    passes("connection l : Link;");
}

// ------------------------------------------------------------- metadata

#[test]
fn a_metadata_prefix_naming_the_exception_passes() {
    passes("#Approval part t : Vehicle;");
}

#[test]
fn a_metadata_definition_outside_the_exceptions_is_refused_in_the_library_and_in_content() {
    let faults = run_lib(
        "library package Kinds { metadata def Note; part def V; }",
        "package Fleet { private import Kinds::*; part t : V { @Note; } }",
    );
    assert!(
        faults.iter().any(|f| f.contains("library/kinds.sysml")),
        "{faults:?}"
    );
    assert!(
        faults.iter().any(|f| f.contains("model/m.sysml")),
        "{faults:?}"
    );
}

#[test]
fn metadata_passes_everywhere_when_the_policy_allows_it() {
    let policy = r#"
[dirs]
library = ["library"]
content = ["model"]
[library]
metadata = true
[content]
metadata = true
"#;
    let faults = run_with(
        policy,
        &[
            (
                "library/kinds.sysml",
                "library package Kinds { metadata def Note; part def V; }",
            ),
            (
                "model/m.sysml",
                "package Fleet { private import Kinds::*; part t : V { @Note; } }",
            ),
        ],
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_satisfy_that_declares_a_usage_covers_what_it_redefines() {
    passes("requirement r : Need { require constraint { true } } part t : Vehicle { satisfy need :>> r by t; }");
}

#[test]
fn a_verify_that_declares_a_usage_is_a_declaration() {
    passes("requirement r : Need { require constraint { true } } part t : Vehicle; satisfy r by t; verify check :>> r;");
}

#[test]
fn a_satisfy_of_a_missing_name_is_an_unresolved_name() {
    refused(
        "part t : Vehicle; satisfy nope by t;",
        "unresolved name \"nope\"",
    );
}

// ----------------------------------------------------------- statements

#[test]
fn a_statement_outside_the_list_is_refused_by_kind() {
    let policy = policy_with(
        "[content]\ntyped = true",
        "[content]\nstatements = [\"satisfy\", \"allocate\"]\ntyped = true",
    );
    let faults = run_with(
        &policy,
        &[
            ("library/kinds.sysml", LIBRARY),
            (
                "model/m.sysml",
                &model("requirement r : Need { require constraint { true } } part t : Vehicle; satisfy r by t; verify r;"),
            ),
        ],
    );
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("verify is not an allowed statement"));
}

#[test]
fn a_connect_is_governed_by_connections_and_not_by_the_statement_list() {
    // `connections.untyped = true` is the one switch for a bare connect. The
    // statement list does not have to name it.
    let policy = policy_with(
        "[connections]\nuntyped = false",
        "[connections]\nuntyped = true",
    )
    .replace(
        "[content]\ntyped = true",
        "[content]\nstatements = [\"satisfy\", \"allocate\"]\ntyped = true",
    );
    let faults = run_with(
        &policy,
        &[
            ("library/kinds.sysml", LIBRARY),
            (
                "model/m.sysml",
                &model("part v : Vehicle; part e : Engine; connect v to e;"),
            ),
        ],
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_require_constraint_is_the_requirement_form_and_not_a_usage_kind() {
    // The usage list leaves out "constraint". A `require constraint` body is
    // the form that `requirement_constraint` asks for, so it passes.
    let policy = policy_with(
        "[content]\ntyped = true",
        "[content]\nusages = [\"part\", \"requirement\"]\ntyped = true",
    );
    let faults = run_with(
        &policy,
        &[
            ("library/kinds.sysml", LIBRARY),
            (
                "model/m.sysml",
                &model("requirement r : Need { require constraint { true } } part t : Vehicle; satisfy r by t;"),
            ),
        ],
    );
    let r016: Vec<&String> = faults.iter().filter(|f| f.contains("R016")).collect();
    assert_eq!(r016, [] as [&String; 0], "{faults:?}");
    let plain = run_with(
        &policy,
        &[
            ("library/kinds.sysml", LIBRARY),
            (
                "model/m.sysml",
                &model("requirement r : Need { require constraint { true } constraint c : Limit; } part t : Vehicle; satisfy r by t;"),
            ),
        ],
    );
    assert!(
        plain
            .iter()
            .any(|f| f.contains("constraint is not an allowed usage kind")),
        "{plain:?}"
    );
}

#[test]
fn every_rule_names_a_key_the_policy_file_accepts() {
    use scanml::diag::Rule;
    // A dotted key is set in its section and the policy must parse, since an
    // unknown key is refused. A bare name is a section, or `metadata`.
    let samples: &[(Rule, &str)] = &[
        (Rule::Typed, "false"),
        (Rule::TypedByLibrary, "false"),
        (Rule::Owned, "true"),
        (Rule::LibraryImports, "false"),
        (Rule::RequirementsConstrained, "false"),
        (Rule::LiteralsNeedUnits, "false"),
        (Rule::Statements, "[]"),
        (Rule::Usages, "[]"),
        (Rule::AppendOnly, "[]"),
    ];
    for (rule, value) in samples {
        let (section, key) = rule.key().split_once('.').unwrap_or(("", ""));
        assert!(!section.is_empty(), "{}", rule.key());
        let toml = if section == "dirs" {
            format!("[dirs]\nlibrary = [\"library\"]\ncontent = [\"model\"]\n{key} = {value}\n")
        } else {
            format!(
                "[dirs]\nlibrary = [\"library\"]\ncontent = [\"model\"]\n[{section}]\n{key} = {value}\n"
            )
        };
        assert!(Policy::parse(&toml).is_ok(), "{}: {toml}", rule.key());
    }
    for rule in [
        Rule::Homes,
        Rule::RootNames,
        Rule::Naming,
        Rule::Coverage,
        Rule::Connections,
        Rule::Metadata,
        Rule::Expressions,
    ] {
        assert!(
            [
                "dirs",
                "naming",
                "coverage",
                "connections",
                "metadata",
                "expressions"
            ]
            .contains(&rule.key()),
            "{}",
            rule.key()
        );
    }
}

// ------------------------------------------------------ quantity kinds

const KINDS_POLICY: &str = "[dirs]\ncontent = [\"model\"]\n[expressions]\nquantity_kinds = true\n";

fn kinds(body: &str) -> Vec<String> {
    run_with(
        KINDS_POLICY,
        &[(
            "model/m.sysml",
            &format!("package M {{ private import ISQ::*; private import SI::*; {body} }}"),
        )],
    )
}

#[test]
fn a_value_in_another_quantity_kind_is_refused() {
    // Pilot u1: `attribute m : MassValue = 5[s];` gives no issue there.
    let faults = kinds("attribute m : MassValue = 5[s];");
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("R017"), "{faults:?}");
    assert!(
        faults[0].contains(
            "value of \"m\" carries quantity kind \"DurationUnit\", its type carries \"MassUnit\""
        ),
        "{faults:?}"
    );
    assert_eq!(kinds("attribute m : MassValue = 5[kg];"), [] as [String; 0]);
    assert_eq!(
        kinds("attribute m : MassValue = 5[SI::g];"),
        [] as [String; 0]
    );
}

#[test]
fn an_additive_join_of_two_quantity_kinds_is_refused() {
    let faults = kinds("attribute x : MassValue = 5[kg] + 2[s];");
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(
        faults[0]
            .contains("\"+\" joins quantity kind \"MassUnit\" with quantity kind \"DurationUnit\""),
        "{faults:?}"
    );
    assert_eq!(
        kinds("attribute x : MassValue = 5[kg] + 2[kg] - 1[g];"),
        [] as [String; 0]
    );
}

#[test]
fn a_comparison_of_two_quantity_kinds_is_refused() {
    let faults =
        kinds("attribute m : MassValue = 5[kg]; attribute ok : ScalarValues::Boolean = m > 2[s];");
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("\">\" joins"), "{faults:?}");
    let in_constraint = kinds(
        "attribute m : MassValue = 5[kg]; requirement r { require constraint { m <= 2[s] } }",
    );
    assert!(
        in_constraint.iter().any(|f| f.contains("\"<=\" joins")),
        "{in_constraint:?}"
    );
}

#[test]
fn a_product_of_two_quantity_kinds_passes() {
    // `*` and `/` make a derived kind the check does not compute yet.
    assert_eq!(
        kinds("attribute y : MassValue = 5[kg] * 2[s]; attribute z : SpeedValue = 5[m] / 2[s];"),
        [] as [String; 0]
    );
}

#[test]
fn a_reference_carries_the_kind_of_its_type() {
    let faults = kinds("attribute a : MassValue = 5[kg]; attribute b : DurationValue = a;");
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("value of \"b\""), "{faults:?}");
    assert_eq!(
        kinds("attribute a : MassValue = 5[kg]; attribute b : MassValue = a + 1[kg];"),
        [] as [String; 0]
    );
}

#[test]
fn quantity_kinds_off_passes_every_mix() {
    let policy = "[dirs]\ncontent = [\"model\"]\n";
    let faults = run_with(
        policy,
        &[(
            "model/m.sysml",
            "package M { private import ISQ::*; private import SI::*; attribute m : MassValue = 5[s] + 2[kg]; }",
        )],
    );
    assert_eq!(faults, [] as [String; 0]);
}

// ---------------------------------------------------------- append-only

#[test]
fn a_removed_line_with_a_carriage_return_is_refused() {
    let faults = check_append_only(
        "model/decisions.sysml",
        "--- a\n+++ b\n-occurrence d1 : Decision;\r\n",
    );
    assert_eq!(faults.len(), 1);
}

#[test]
fn a_removed_blank_or_closing_brace_is_allowed() {
    let faults = check_append_only("d.sysml", "-\n-   \n-}\n-  }  \n+}\n");
    assert!(faults.is_empty(), "{faults:?}");
}

#[test]
fn a_diff_header_is_not_a_removed_line() {
    let faults = check_append_only("d.sysml", "--- a/d.sysml\n+++ b/d.sysml\n+part x;\n");
    assert!(faults.is_empty(), "{faults:?}");
}

#[test]
fn a_moved_line_is_refused() {
    let faults = check_append_only("d.sysml", "-part a;\n part b;\n+part a;\n");
    assert_eq!(faults.len(), 1);
    assert!(faults[0].message.contains("part a;"));
    assert_eq!(
        faults[0].code,
        scanml::Code::Policy(scanml::Rule::AppendOnly)
    );
}

#[test]
fn a_closing_brace_with_a_comment_is_a_changed_line() {
    let faults = check_append_only("d.sysml", "-} // end\n");
    assert_eq!(faults.len(), 1);
}
