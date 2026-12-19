//! The wording contract: one case per rule, pass and fail, and one probe
//! that runs parse, resolve and gate in a debug build so the constructor
//! asserts see real messages.
#![allow(clippy::unwrap_used, clippy::panic, clippy::missing_panics_doc)]

use scanml::wording::{check, clip_quoted, MAX_QUOTED};

#[test]
fn lowercase_start_passes_and_capital_start_fails() {
    assert_eq!(check("expected a name"), Ok(()));
    assert_eq!(
        check("Expected: a name"),
        Err("starts with a capital letter")
    );
}

#[test]
fn a_digit_a_quote_or_a_bracket_may_start() {
    assert_eq!(check("3 faults"), Ok(()));
    assert_eq!(check("\"part\" is a keyword"), Ok(()));
    assert_eq!(check("[dirs] names no directory"), Ok(()));
    assert_eq!(check("-> needs a body"), Err("starts with a symbol"));
}

#[test]
fn a_capitalised_name_followed_by_a_space_may_start() {
    assert_eq!(check("ISQ has no member"), Ok(()));
    assert_eq!(check("ISQ: no member"), Err("starts with a capital letter"));
}

#[test]
fn final_punctuation_fails() {
    assert_eq!(check("string is not closed"), Ok(()));
    assert_eq!(check("string is not closed."), Err("final punctuation"));
    assert_eq!(check("string is not closed!"), Err("final punctuation"));
}

#[test]
fn a_question_mark_fails_outside_quotes() {
    assert_eq!(check("unexpected character \"?\""), Ok(()));
    assert_eq!(check("is this closed?"), Err("final punctuation"));
    assert_eq!(check("is this closed? no"), Err("question mark"));
}

#[test]
fn banned_words_fail_as_whole_words_in_any_case() {
    assert_eq!(check("the policy names \"illegal\""), Ok(()));
    assert_eq!(check("illegal token"), Err("banned word"));
    assert_eq!(check("an Invalid name"), Err("banned word"));
    assert_eq!(check("see the following"), Err("banned word"));
    assert_eq!(check("did you mean this"), Err("banned word"));
    assert_eq!(check("validity holds"), Ok(()));
}

#[test]
fn double_and_edge_spaces_fail() {
    assert_eq!(check("name \"a  b\" is not lowerCamel"), Ok(()));
    assert_eq!(check("name is  not lowerCamel"), Err("double space"));
    assert_eq!(check(" leading"), Err("leading or trailing space"));
    assert_eq!(check("trailing "), Err("leading or trailing space"));
    assert_eq!(check(""), Err("empty message"));
}

/// A probe with a lexer fault, syntax faults, name faults and policy
/// faults, run through every stage. In a debug build a message off the
/// contract panics inside the constructor, so a green run is the proof.
#[test]
fn every_stage_builds_messages_on_the_contract() {
    let syntax = [
        "package P { part a",
        "package P { import Q::*; }",
        "package P { part exit; }",
        "package P { succession a then b; }",
        "package P { attribute x = (1 + ; }",
        "package P { part a : T { @M { attribute v = 1; } } }",
        "package P { part a = 'unclosed; }",
        "package P { part a = \"unclosed; }",
        "package P { part a; } ~",
        "package P { part a = a -> ; }",
    ];
    for text in syntax {
        let (_, faults) = scanml::parse_file_all("probe.sysml", text);
        assert!(!faults.is_empty(), "{text}");
    }
    let names = "package P { private import Nowhere::*; part a : Missing; part b : Pkg::Nope; \
                 part c; attribute v = c.nope + undefinedName; satisfy P; }";
    let (m, _) = scanml::parse_file_all("names.sysml", names);
    let unresolved = scanml::resolve::check_names_with(&[m], 1, true, true);
    assert!(!unresolved.is_empty());
    let policy = scanml::policy::Policy::parse(
        "[dirs]\nlibrary = [\"library\"]\ncontent = [\"model\"]\n\
         [content]\ntyped = true\ntyped_by_library = true\nrequirement_constraint = true\n\
         [expressions]\nliterals_need_units = true\n\
         [naming]\ndefinitions = \"UpperCamel\"\nusages = \"lowerCamel\"\n",
    )
    .unwrap();
    let sources = vec![
        scanml::gate::Source {
            path: "library/lib.sysml".into(),
            text: "package lib { part def T; part orphan; }".into(),
        },
        scanml::gate::Source {
            path: "model/m.sysml".into(),
            text: "package M { part def Local; part Bad : Local; part x; \
                   requirement r; attribute n = 3; connect x to x; }"
                .into(),
        },
    ];
    let faults = scanml::gate::run(
        &sources,
        &policy,
        &[("model/m.sysml".into(), "-part gone;".into())],
    );
    assert!(!faults.is_empty());
}

#[test]
fn a_quoted_span_past_forty_characters_is_cut_with_dots() {
    let long = "a".repeat(100);
    let clipped = clip_quoted(&format!(
        "expected \";\" after \"{long}\", found \"{long}\""
    ));
    let cut = format!("\"{}...\"", "a".repeat(MAX_QUOTED));
    assert_eq!(clipped, format!("expected \";\" after {cut}, found {cut}"));
    // At the limit the span stays whole, and text outside quotes is never cut.
    let edge = "b".repeat(MAX_QUOTED);
    assert_eq!(
        clip_quoted(&format!("\"{edge}\" {long}")),
        format!("\"{edge}\" {long}")
    );
    // A backslash at the cut is dropped, so the closing quote stays a quote.
    let slashed = format!("{}\\\"tail", "c".repeat(MAX_QUOTED - 1));
    let clipped = clip_quoted(&format!("found \"{slashed}\""));
    assert_eq!(
        clipped,
        format!("found \"{}...\"", "c".repeat(MAX_QUOTED - 1))
    );
    assert_eq!(check(&clipped), Ok(()));
    // A span that never closes stays as it is.
    assert_eq!(clip_quoted("a \"b"), "a \"b");
}

#[test]
fn a_fault_message_quotes_a_long_token_cut() {
    let long = "x".repeat(1000);
    let e =
        scanml::parse_file("l.sysml", &format!("package P {{ part {long} {long} }}")).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message);
    assert!(
        e.message
            .contains(&format!("\"{}...\"", "x".repeat(MAX_QUOTED))),
        "{}",
        e.message
    );
    assert!(
        !e.message.contains(&"x".repeat(MAX_QUOTED + 1)),
        "{}",
        e.message
    );
    for h in &e.helps {
        assert!(h.text.len() < 200, "{}", h.text);
    }
}
