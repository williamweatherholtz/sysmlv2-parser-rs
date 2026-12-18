//! The policy checks: what content may hold, what a library may define,
//! which connections are approved edges.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::missing_panics_doc
)]

use scanml::gate::{self, Policy, Source};

fn src(path: &str, text: &str) -> Source {
    Source {
        path: path.into(),
        text: text.into(),
    }
}

const LIBRARY: &str = r"library package Governance {
    occurrence def Decision;
    part def Rationale;
    part def Other;
    connection def Supersedes { end newer : Decision; end older : Decision; }
    connection def Justifies { end rationale : Rationale; end subject : Occurrences::Occurrence; }
    metadata def Approval;
}";

const POLICY: &str = r#"
[dirs]
library = ["library"]
content = ["model"]

[library]
metadata = false
metadata_exceptions = ["Governance::Approval"]

[content]
usages = ["part", "occurrence", "connection", "attribute", "metadata", ""]
statements = ["satisfy"]
metadata = false
metadata_exceptions = []

[connections]
untyped = false

[[connection]]
type = "Governance::Supersedes"
from = "Governance::Decision"
to = "Governance::Decision"

[[connection]]
type = "Governance::Justifies"
from = "Governance::Rationale"
to = "*"
"#;

fn run(model: &str) -> Vec<String> {
    let policy = Policy::parse(POLICY).unwrap();
    gate::run(
        &[
            src("library/governance.sysml", LIBRARY),
            src("model/m.sysml", model),
        ],
        &policy,
        &[],
    )
    .iter()
    .map(ToString::to_string)
    .collect()
}

#[test]
fn a_conforming_model_passes() {
    let faults = run(
        "package M { private import Governance::*; occurrence d1 : Decision; occurrence d2 : Decision; part r : Rationale;
          connection s : Supersedes connect d2 to d1; connection j : Justifies connect r to d1; }",
    );
    assert!(faults.is_empty(), "{faults:?}");
}

#[test]
fn an_unapproved_connection_type_is_refused() {
    let faults = run("package M { private import Governance::*; part a : Other; part b : Other; connection c : Other connect a to b; }");
    assert!(
        faults
            .iter()
            .any(|f| f.contains("not an approved connection")),
        "{faults:?}"
    );
}

#[test]
fn a_wrong_end_type_is_refused() {
    let faults = run("package M { private import Governance::*; part a : Other; occurrence d : Decision; connection s : Supersedes connect a to d; }");
    assert!(
        faults
            .iter()
            .any(|f| f.contains("connection end \"a\" is not a \"Governance::Decision\"")),
        "{faults:?}"
    );
}

#[test]
fn an_untyped_connect_is_refused() {
    let faults =
        run("package M { private import Governance::*; part a : Other; part b : Other; connect a to b; }");
    assert!(
        faults.iter().any(|f| f.contains("untyped connect")),
        "{faults:?}"
    );
}

#[test]
fn a_usage_kind_outside_the_list_is_refused() {
    let faults = run("package M { private import Governance::*; action go; }");
    assert!(
        faults
            .iter()
            .any(|f| f.contains("action is not an allowed usage kind")),
        "{faults:?}"
    );
}

#[test]
fn a_statement_outside_the_list_is_refused() {
    let faults =
        run("package M { private import Governance::*; part a : Other; part b : Other; allocate a to b; }");
    assert!(
        faults
            .iter()
            .any(|f| f.contains("allocate is not an allowed statement")),
        "{faults:?}"
    );
}

#[test]
fn metadata_in_content_is_refused_without_an_exception() {
    let faults = run("package M { private import Governance::*; part a : Other { @Approval; } #Approval part b : Other; }");
    assert_eq!(
        faults.iter().filter(|f| f.contains("metadata")).count(),
        2,
        "{faults:?}"
    );
}

#[test]
fn a_library_metadata_definition_needs_an_exception() {
    let policy = Policy::parse(POLICY).unwrap();
    let lib = src("library/x.sysml", "library package X { metadata def Tag; }");
    let faults = gate::run(&[lib], &policy, &[])
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<String>>();
    assert!(
        faults
            .iter()
            .any(|f| f.contains("metadata definition \"X::Tag\" is not allowed")),
        "{faults:?}"
    );
}

#[test]
fn a_library_connection_definition_must_be_approved() {
    let policy = Policy::parse(POLICY).unwrap();
    let lib = src(
        "library/x.sysml",
        "library package X { part def P; connection def Link { end a : P; end b : P; } }",
    );
    let faults = gate::run(&[lib], &policy, &[])
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<String>>();
    assert!(
        faults
            .iter()
            .any(|f| f.contains("connection definition \"X::Link\" is not an approved connection")),
        "{faults:?}"
    );
}

#[test]
fn a_specialized_approved_connection_passes() {
    let faults = run(
        "package M { private import Governance::*; occurrence d1 : Decision; occurrence d2 : Decision;
          connection s : Supersedes connect d2 to d1; }",
    );
    assert!(faults.is_empty(), "{faults:?}");
}

#[test]
fn an_unknown_policy_key_is_refused() {
    assert!(Policy::parse("[dirs]\nlibrary = []\n[content]\nusagez = []\n").is_err());
}

const EXPR_POLICY: &str = r#"
[dirs]
library = ["library"]
content = ["model"]

[library]
connections_approved = false
metadata_exceptions = ["Governance::Approval"]

[content]
metadata = false

[expressions]
operators = ["+", "-", "*", "/", "==", "<", "<=", ">", ">=", "and", "or", "not", "[", "if"]
functions = ["ScalarFunctions::max", "ScalarFunctions::min"]
max_depth = 6
"#;

fn run_expr(model: &str) -> Vec<String> {
    let policy = Policy::parse(EXPR_POLICY).unwrap();
    gate::run(
        &[
            src("library/governance.sysml", LIBRARY),
            src("model/m.sysml", model),
        ],
        &policy,
        &[],
    )
    .iter()
    .map(ToString::to_string)
    .collect()
}

const EXPR_MODEL_HEAD: &str =
    "package M { private import Governance::*; private import ScalarValues::*; private import ScalarFunctions::*; private import NumericalFunctions::*; private import SI::*;
    part d : Decision { attribute a : Real = 1.0; attribute b : Real = 2.0; ";

#[test]
fn an_expression_inside_the_policy_passes() {
    let model = format!(
        "{EXPR_MODEL_HEAD} attribute c : Real = max(a, b) + 2.0[mm]; constraint {{ a < b and not (c == 0.0) }} }} }}"
    );
    assert_eq!(run_expr(&model), [] as [String; 0]);
}

#[test]
fn an_operator_outside_the_list_is_refused() {
    let model = format!("{EXPR_MODEL_HEAD} attribute c : Real = a ** b; }} }}");
    let faults = run_expr(&model);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(
        faults[0].contains("operator \"**\" is not allowed"),
        "{faults:?}"
    );
}

#[test]
fn a_function_outside_the_list_is_refused() {
    let model = format!("{EXPR_MODEL_HEAD} attribute c : Real = abs(a); }} }}");
    let faults = run_expr(&model);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(
        faults[0].contains("function \"abs\" is not allowed"),
        "{faults:?}"
    );
}

#[test]
fn an_arrow_operation_is_an_operator() {
    let model = format!("{EXPR_MODEL_HEAD} attribute c : Real = (a, b)->max(); }} }}");
    let faults = run_expr(&model);
    assert!(
        faults
            .iter()
            .any(|f| f.contains("operator \"->\" is not allowed")),
        "{faults:?}"
    );
}

#[test]
fn an_expression_over_the_depth_limit_is_refused() {
    let model = format!(
        "{EXPR_MODEL_HEAD} attribute c : Real = a + (a + (a + (a + (a + (a + (a + b)))))); }} }}"
    );
    let faults = run_expr(&model);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("expression depth"), "{faults:?}");
}

#[test]
fn an_unknown_name_inside_an_expression_is_refused() {
    let model = format!("{EXPR_MODEL_HEAD} attribute c : Real = a + nothing; }} }}");
    let faults = run_expr(&model);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("nothing"), "{faults:?}");
}

#[test]
fn expression_names_are_not_checked_when_the_policy_says_so() {
    let policy = Policy::parse(
        "[dirs]\nlibrary = [\"library\"]\ncontent = [\"model\"]\n[library]\nconnections_approved = false\nmetadata_exceptions = [\"Governance::Approval\"]\n[expressions]\nnames = false\n",
    )
    .unwrap();
    let model = format!("{EXPR_MODEL_HEAD} attribute c : Real = a + nothing; }} }}");
    let faults = gate::run(
        &[
            src("library/governance.sysml", LIBRARY),
            src("model/m.sysml", &model),
        ],
        &policy,
        &[],
    )
    .iter()
    .map(ToString::to_string)
    .collect::<Vec<String>>();
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_standard_library_name_that_does_not_exist_is_refused() {
    let model = "package M { private import Governance::*; part d : Decision { attribute a : ScalarValues::Nope; } }";
    let faults = run_expr(model);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(
        faults[0].contains("[N002] \"ScalarValues\" has no member \"Nope\""),
        "{faults:?}"
    );
}

// ---- discipline rules

const DISCIPLINE_LIBRARY: &str = r"library package Kinds {
    part def Vehicle { attribute mass : ScalarValues::Real; }
    part def Engine;
    requirement def Need;
    action def Function;
}";

const DISCIPLINE_POLICY: &str = r#"
[dirs]
library = ["library"]
content = ["model"]

[library]
connections_approved = false

[content]
typed = true
typed_by_library = true
types = ["Kinds::Vehicle", "Kinds::Engine", "Kinds::Need", "Kinds::Function", "ScalarValues::Real"]
references = false
imports_from_library = true
requirement_constraint = true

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

fn run_discipline(model: &str) -> Vec<String> {
    let policy = Policy::parse(DISCIPLINE_POLICY).unwrap();
    gate::run(
        &[
            src("library/kinds.sysml", DISCIPLINE_LIBRARY),
            src("model/m.sysml", model),
        ],
        &policy,
        &[],
    )
    .iter()
    .map(ToString::to_string)
    .collect()
}

fn one_fault(model: &str, text: &str) {
    let faults = run_discipline(model);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains(text), "{faults:?}");
}

const GOOD: &str = r"package Fleet {
    private import Kinds::*;
    private import SI::*;
    part truck : Vehicle {
        part engine : Engine;
        attribute :>> mass = 1200.0[kg];
    }
    requirement weight : Need {
        subject v : Vehicle;
        require constraint { v.mass < 2000.0[kg] }
    }
    satisfy weight by truck;
    action move : Function;
    allocate move to truck;
}";

#[test]
fn a_disciplined_model_passes() {
    assert_eq!(run_discipline(GOOD), [] as [String; 0]);
}

#[test]
fn an_untyped_usage_is_refused() {
    one_fault(
        "package Fleet { private import Kinds::*; part truck; }",
        "part \"truck\" carries no type",
    );
}

#[test]
fn a_type_outside_the_list_is_refused() {
    one_fault(
        "package Fleet { private import Kinds::*; part p : Parts::Part; }",
        "type \"Parts::Part\" is not in the policy's list of types",
    );
}

#[test]
fn a_specialization_of_a_listed_type_passes() {
    let lib = "library package Kinds { part def Vehicle; part def Truck :> Vehicle; }";
    let policy = Policy::parse(
        "[dirs]\nlibrary = [\"library\"]\ncontent = [\"model\"]\n[content]\ntypes = [\"Kinds::Vehicle\"]\n",
    )
    .unwrap();
    let faults = gate::run(
        &[
            src("library/k.sysml", lib),
            src("model/m.sysml", "package M { part t : Kinds::Truck; }"),
        ],
        &policy,
        &[],
    )
    .iter()
    .map(ToString::to_string)
    .collect::<Vec<String>>();
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_ref_usage_is_refused() {
    one_fault(
        "package Fleet { private import Kinds::*; part truck : Vehicle; ref part other : Vehicle; }",
        "ref usage \"other\" is not allowed in content",
    );
}

#[test]
fn an_import_of_content_is_refused() {
    let faults = run_discipline(
        "package Fleet { private import Kinds::*; part truck : Vehicle; } package Other { private import Fleet::*; }",
    );
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(
        faults[0].contains("import \"Fleet\" names no library package"),
        "{faults:?}"
    );
}

#[test]
fn a_requirement_without_a_constraint_is_refused() {
    one_fault(
        "package Fleet { private import Kinds::*; part truck : Vehicle; requirement weight : Need; satisfy weight by truck; }",
        "requirement \"weight\" holds no constraint",
    );
}

#[test]
fn a_bare_literal_is_refused() {
    one_fault(
        "package Fleet { private import Kinds::*; private import SI::*; part truck : Vehicle { attribute mass : ScalarValues::Real = 1200.0; } }",
        "literal 1200.0 carries no unit",
    );
}

#[test]
fn a_literal_in_an_index_or_unit_passes() {
    let faults = run_discipline(
        "package Fleet { private import Kinds::*; private import SI::*; part truck : Vehicle { attribute a : ScalarValues::Real = 2.0[kg]; attribute b : ScalarValues::Real = (1.0[kg], 2.0[kg])#(1); } }",
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_definition_name_must_be_upper_camel() {
    let policy = Policy::parse(
        "[dirs]\nlibrary = [\"library\"]\ncontent = [\"model\"]\n[naming]\ndefinitions = \"UpperCamel\"\nusages = \"lowerCamel\"\n",
    )
    .unwrap();
    let faults = gate::run(
        &[
            src(
                "library/k.sysml",
                "library package Kinds { part def vehicle; }",
            ),
            src(
                "model/m.sysml",
                "package M { part Truck : Kinds::vehicle; }",
            ),
        ],
        &policy,
        &[],
    )
    .iter()
    .map(ToString::to_string)
    .collect::<Vec<String>>();
    assert_eq!(faults.len(), 2, "{faults:?}");
    assert!(
        faults[0].contains("name \"vehicle\" is not UpperCamel"),
        "{faults:?}"
    );
    assert!(
        faults[1].contains("name \"Truck\" is not lowerCamel"),
        "{faults:?}"
    );
}

#[test]
fn an_unsatisfied_requirement_is_refused() {
    one_fault(
        "package Fleet { private import Kinds::*; private import SI::*; part truck : Vehicle; requirement weight : Need { require constraint { true } } }",
        "\"weight\" is not covered by any \"satisfy\" statement",
    );
}

#[test]
fn an_unallocated_function_is_refused() {
    one_fault(
        "package Fleet { private import Kinds::*; part truck : Vehicle; action move : Function; }",
        "\"move\" is not covered by any \"allocate\" statement",
    );
}

#[test]
fn a_coverage_definition_outside_the_model_is_refused() {
    let policy = Policy::parse(
        "[dirs]\nlibrary = [\"library\"]\ncontent = [\"model\"]\n[[coverage]]\nevery = \"Kinds::Nope\"\nby = \"satisfy\"\n",
    )
    .unwrap();
    let faults = gate::run(
        &[
            src("library/k.sysml", DISCIPLINE_LIBRARY),
            src("model/m.sysml", "package M { }"),
        ],
        &policy,
        &[],
    )
    .iter()
    .map(ToString::to_string)
    .collect::<Vec<String>>();
    assert_eq!(
        faults,
        ["[X002] the policy names \"Kinds::Nope\", which is not in the model"]
    );
}

#[test]
fn a_type_outside_a_library_package_is_refused() {
    // With no library directory declared, a plain package may hold a definition.
    let policy =
        Policy::parse("[dirs]\ncontent = [\"model\"]\n[content]\ntyped_by_library = true\n")
            .unwrap();
    let faults = gate::run(
        &[
            src("defs/d.sysml", "package Defs { part def Local; }"),
            src(
                "model/m.sysml",
                "package M { part a : Defs::Local; part b : Parts::Part; }",
            ),
        ],
        &policy,
        &[],
    )
    .iter()
    .map(ToString::to_string)
    .collect::<Vec<String>>();
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(
        faults[0].contains("type \"Defs::Local\" is not in a library package"),
        "{faults:?}"
    );
}

#[test]
fn a_satisfy_with_several_subjects_covers_each() {
    let model = "package Fleet { private import Kinds::*; part truck : Vehicle;
        requirement a : Need { require constraint { true } }
        requirement b : Need { require constraint { true } }
        satisfy a, b by truck; }";
    assert_eq!(run_discipline(model), [] as [String; 0]);
}
