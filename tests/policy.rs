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

const LIBRARY: &str = r#"library package Governance {
    occurrence def Decision;
    part def Rationale;
    part def Other;
    connection def Supersedes { end newer : Decision; end older : Decision; }
    connection def Justifies { end rationale : Rationale; end subject : Occurrences::Occurrence; }
    metadata def Approval;
}"#;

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
