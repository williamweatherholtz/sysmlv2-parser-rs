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
}

#[test]
fn a_conforming_model_passes() {
    let faults = run(
        "package M { import Governance::*; occurrence d1 : Decision; occurrence d2 : Decision; part r : Rationale;
          connection s : Supersedes connect d2 to d1; connection j : Justifies connect r to d1; }",
    );
    assert!(faults.is_empty(), "{faults:?}");
}

#[test]
fn an_unapproved_connection_type_is_refused() {
    let faults = run("package M { import Governance::*; part a : Other; part b : Other; connection c : Other connect a to b; }");
    assert!(
        faults
            .iter()
            .any(|f| f.contains("not an approved connection")),
        "{faults:?}"
    );
}

#[test]
fn a_wrong_end_type_is_refused() {
    let faults = run("package M { import Governance::*; part a : Other; occurrence d : Decision; connection s : Supersedes connect a to d; }");
    assert!(
        faults
            .iter()
            .any(|f| f.contains("connection end a is not a Governance::Decision")),
        "{faults:?}"
    );
}

#[test]
fn an_untyped_connect_is_refused() {
    let faults =
        run("package M { import Governance::*; part a : Other; part b : Other; connect a to b; }");
    assert!(
        faults.iter().any(|f| f.contains("untyped connect")),
        "{faults:?}"
    );
}

#[test]
fn a_usage_kind_outside_the_list_is_refused() {
    let faults = run("package M { import Governance::*; action go; }");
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
        run("package M { import Governance::*; part a : Other; part b : Other; allocate a to b; }");
    assert!(
        faults
            .iter()
            .any(|f| f.contains("allocate is not an allowed statement")),
        "{faults:?}"
    );
}

#[test]
fn metadata_in_content_is_refused_without_an_exception() {
    let faults = run("package M { import Governance::*; part a : Other { @Approval; } #Approval part b : Other; }");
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
    let faults = gate::run(&[lib], &policy, &[]);
    assert!(
        faults
            .iter()
            .any(|f| f.contains("metadata definition X::Tag is not allowed")),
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
    let faults = gate::run(&[lib], &policy, &[]);
    assert!(
        faults
            .iter()
            .any(|f| f.contains("connection definition X::Link is not an approved connection")),
        "{faults:?}"
    );
}

#[test]
fn a_specialized_approved_connection_passes() {
    let faults = run(
        "package M { import Governance::*; occurrence d1 : Decision; occurrence d2 : Decision;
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
}

const EXPR_MODEL_HEAD: &str =
    "package M { import Governance::*; import ScalarValues::*; import ScalarFunctions::*; import NumericalFunctions::*; import SI::*;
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
        faults[0].contains("operator ** is not allowed"),
        "{faults:?}"
    );
}

#[test]
fn a_function_outside_the_list_is_refused() {
    let model = format!("{EXPR_MODEL_HEAD} attribute c : Real = abs(a); }} }}");
    let faults = run_expr(&model);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(
        faults[0].contains("function abs is not allowed"),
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
            .any(|f| f.contains("operator -> is not allowed")),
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
    );
    assert_eq!(faults, [] as [String; 0]);
}

#[test]
fn a_standard_library_name_that_does_not_exist_is_refused() {
    let model = "package M { import Governance::*; part d : Decision { attribute a : ScalarValues::Nope; } }";
    let faults = run_expr(model);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("ScalarValues::Nope"), "{faults:?}");
}
