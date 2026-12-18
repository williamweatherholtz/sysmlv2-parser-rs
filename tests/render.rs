//! The rendered form of one diagnostic of each representative class: the
//! header line, the source lines, the carets under the primary span with
//! the message, the dashes under each note with its text, in source order.
//! These tests assert the exact text.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::missing_panics_doc
)]

use scanml::gate::{self, Policy, Source};
use scanml::{parse_file, render, Code, Diagnostic};

/// Render against one file.
fn show(d: &Diagnostic, path: &str, text: &str) -> String {
    render(d, |p| (p == path).then(|| text.to_string()))
}

fn syntax_fault(text: &str) -> Diagnostic {
    match parse_file("t.sysml", text) {
        Ok(_) => panic!("parsed: {text}"),
        Err(e) => *e,
    }
}

/// Resolve one file with the standard library loaded.
fn name_faults(text: &str) -> Vec<Diagnostic> {
    let mut models = vec![parse_file("m.sysml", text).expect("parses")];
    let lib = scanml::stdlib::load(&scanml::stdlib::roots_needed(&models)).expect("stdlib");
    models.extend(lib);
    scanml::resolve::check_scoped(&models, 1)
}

#[test]
fn s001_a_missing_terminator_is_a_caret_after_the_token_it_follows() {
    let text = "package P {\n  part a : A\n  part b : B;\n}\n";
    let d = syntax_fault(text);
    assert_eq!(d.code, Code::ExpectedToken);
    assert_eq!(
        show(&d, "t.sysml", text),
        "t.sysml:2:13: [S001] expected \";\" or \"{\" after \"A\", found \"part\"\n  \
         |\n\
         2 |   part a : A\n  \
         |             ^ expected \";\" or \"{\" after \"A\", found \"part\"\n  \
         help: write \";\" after \"A\" \";\""
    );
}

#[test]
fn s007_an_unclosed_block_shows_its_open_first_and_the_end_of_the_file_last() {
    let text = "package P {\n  part a : A {\n  part b : B;\n}\n";
    let d = syntax_fault(text);
    assert_eq!(d.code, Code::UnclosedBlock);
    assert_eq!(
        show(&d, "t.sysml", text),
        "t.sysml:5:1: [S007] expected \"}\", found end of file\n  \
         |\n\
         1 | package P {\n  \
         |           - the \"{\" opens here\n\
         5 |\n  \
         | ^ expected \"}\", found end of file\n  \
         help: write \"}\" here \"}\""
    );
}

#[test]
fn n002_a_missing_member_marks_the_whole_name_as_written() {
    let text = "package P {\n  part def A;\n  part b : P::Nope;\n}\n";
    let out = name_faults(text);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::NoSuchMember);
    assert_eq!(
        show(&out[0], "m.sysml", text),
        "m.sysml:3:12: [N002] \"P\" has no member \"Nope\"\n  \
         |\n\
         3 |   part b : P::Nope;\n  \
         |            ^^^^^^^ \"P\" has no member \"Nope\""
    );
}

#[test]
fn n004_an_import_that_names_nothing_marks_its_path_and_hides_the_names_it_could_bring() {
    let text = "package P {\n  private import Nowhere::*;\n  part a : Widget;\n}\n";
    // The failed wildcard import could have supplied "Widget", so the
    // unresolved name is a follow-on fault and is not reported.
    let out = name_faults(text);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::UnresolvedImport);
    assert_eq!(
        show(&out[0], "m.sysml", text),
        "m.sysml:2:18: [N004] import \"Nowhere\" names nothing\n  \
         |\n\
         2 |   private import Nowhere::*;\n  \
         |                  ^^^^^^^ import \"Nowhere\" names nothing"
    );
}

#[test]
fn n006_a_feature_reached_with_colons_marks_the_whole_path() {
    let text = "package P {\n  part def Engine { attribute mass : ScalarValues::Real; }\n  part def Car { part engine : Engine; }\n  part c : Car;\n  attribute m = c::engine;\n}\n";
    let out = name_faults(text);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::NotAccessible);
    assert_eq!(
        show(&out[0], "m.sysml", text),
        "m.sysml:5:17: [N006] \"c::engine\" reaches a nested feature with \"::\", only an enumeration value may be named that way\n  \
         |\n\
         5 |   attribute m = c::engine;\n  \
         |                 ^^^^^^^^^ \"c::engine\" reaches a nested feature with \"::\", only an enumeration value may be named that way\n  \
         help: use dot notation to reach the feature through the usage \"c.engine\""
    );
}

#[test]
fn r003_a_policy_fault_marks_the_element_name_and_keeps_a_tab_aligned() {
    let policy =
        Policy::parse("[dirs]\ncontent = [\"content\"]\n\n[content]\ntyped = true\n").unwrap();
    let text = "package Content {\n\tpart untyped;\n}\n";
    let sources = [Source {
        path: "content/r.sysml".into(),
        text: text.into(),
    }];
    let out = gate::run(&sources, &policy, &[]);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, Code::Policy(scanml::Rule::Typed));
    assert_eq!(
        show(&out[0], "content/r.sysml", text),
        "content/r.sysml:2:7: [R003] part \"untyped\" carries no type\n  \
         |\n\
         2 | \tpart untyped;\n  \
         | \t     ^^^^^^^ part \"untyped\" carries no type\n  \
         help: policy content.typed: write a type after the name, part untyped : Type"
    );
}

#[test]
fn display_stays_the_compact_one_line_form() {
    let text = "package P {\n  part a : A {\n  part b : B;\n}\n";
    let d = syntax_fault(text);
    assert_eq!(
        d.to_string(),
        "t.sysml:5:1: [S007] expected \"}\", found end of file\n  note: t.sysml:1:11: the \"{\" opens here\n  help: t.sysml:5:1: write \"}\" here \"}\""
    );
}
