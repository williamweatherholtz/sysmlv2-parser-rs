//! Every diagnostic code has an explanation, and every explanation is
//! executable: its failing text produces exactly that code and nothing
//! else, its fixed text produces nothing. The wording rules hold too.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::missing_panics_doc
)]

use scanml::explain::{all, explain, Explanation, Stage};
use scanml::gate::{self, Policy};
use scanml::{Code, Rule};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The list `every_code_has_a_distinct_id` in `src/diag.rs` holds, with
/// every policy rule spelled out.
fn every_code() -> Vec<Code> {
    vec![
        Code::UnclosedNote,
        Code::UnclosedComment,
        Code::UnclosedString,
        Code::UnclosedQuotedName,
        Code::UnexpectedChar,
        Code::ExpectedToken,
        Code::UnexpectedToken,
        Code::KeywordAsName,
        Code::ImportNeedsVisibility,
        Code::MetadataBodyRedefinesOnly,
        Code::SuccessionNeedsFirst,
        Code::UnclosedBlock,
        Code::ExpressionSyntax,
        Code::TooDeep,
        Code::UnknownNamespace,
        Code::NoSuchMember,
        Code::UnresolvedName,
        Code::UnresolvedImport,
        Code::RootShadowsStandard,
        Code::NotAccessible,
        Code::AmbiguousName,
        Code::DuplicateName,
        Code::Policy(Rule::Homes),
        Code::Policy(Rule::RootNames),
        Code::Policy(Rule::Typed),
        Code::Policy(Rule::TypedByLibrary),
        Code::Policy(Rule::Owned),
        Code::Policy(Rule::LibraryImports),
        Code::Policy(Rule::RequirementsConstrained),
        Code::Policy(Rule::LiteralsNeedUnits),
        Code::Policy(Rule::Naming),
        Code::Policy(Rule::Coverage),
        Code::Policy(Rule::Connections),
        Code::Policy(Rule::Metadata),
        Code::Policy(Rule::Statements),
        Code::Policy(Rule::Expressions),
        Code::Policy(Rule::AppendOnly),
        Code::Policy(Rule::Usages),
        Code::Policy(Rule::QuantityKinds),
        Code::Io,
        Code::Config,
    ]
}

#[test]
fn every_code_has_an_explanation_and_no_explanation_names_an_unknown_code() {
    let codes = every_code();
    for c in &codes {
        let id = c.id();
        let e = explain(id).unwrap_or_else(|| panic!("no explanation for {id}"));
        assert_eq!(e.code, *c, "{id}");
    }
    let mut seen = Vec::new();
    for e in all() {
        assert!(codes.contains(&e.code), "{} is not a code", e.code.id());
        assert!(!seen.contains(&e.code), "{} twice", e.code.id());
        seen.push(e.code);
    }
    assert_eq!(all().len(), codes.len());
    assert!(explain("s007").is_some(), "lookup is case-insensitive");
    assert!(explain("Z999").is_none());
}

#[test]
fn titles_and_reasons_follow_the_wording_rules() {
    for e in all() {
        let id = e.code.id();
        for (field, text) in [("title", e.title), ("why", e.why)] {
            let first = text.chars().next().unwrap();
            assert!(
                first.is_lowercase() || first == '`',
                "{id} {field} starts with an uppercase letter: {text}"
            );
            assert!(!text.contains('?'), "{id} {field} asks a question: {text}");
            assert!(
                !text.to_lowercase().contains("illegal"),
                "{id} {field} says illegal: {text}"
            );
            assert!(!text.is_empty(), "{id} {field} is empty");
        }
        assert!(!e.title.ends_with('.'), "{id} title ends with a period");
        assert!(!e.title.contains('\n'), "{id} title spans lines");
        assert!(e.why.ends_with('.'), "{id} why ends without a period");
        assert_eq!(
            e.policy.is_some(),
            matches!(e.code, Code::Policy(_)),
            "{id}: a policy rule carries a policy snippet and no other code does"
        );
    }
}

/// The codes of a diagnostic list, as ids.
fn ids(diags: &[scanml::Diagnostic]) -> Vec<String> {
    diags.iter().map(|d| d.code.id().to_string()).collect()
}

/// The codes in the output of the binary: every `[X123]` in the text.
fn ids_in(text: &str) -> Vec<String> {
    text.as_bytes()
        .windows(6)
        .filter(|w| {
            w[0] == b'['
                && w[1].is_ascii_uppercase()
                && w[2..5].iter().all(u8::is_ascii_digit)
                && w[5] == b']'
        })
        .map(|w| String::from_utf8_lossy(&w[1..5]).into_owned())
        .collect()
}

struct TempDir(PathBuf);

/// Tests run in parallel, so every directory name carries a count.
static COUNT: AtomicUsize = AtomicUsize::new(0);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let p =
            std::env::temp_dir().join(format!("scanml-explain-{}-{n}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }

    fn write(&self, rel: &str, text: &str) -> PathBuf {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// On a thread with room for `MAX_DEPTH`: the `S009` example nests past
/// what a test thread's stack holds.
fn parse(text: &'static str) -> Vec<String> {
    scanml::with_stack(move || ids(&scanml::parse_file_all("t.sysml", text).1))
}

/// As `scanml resolve <file>`: the standard library loaded, expressions
/// and redefinitions checked.
fn resolve(text: &str) -> Vec<String> {
    let model = match scanml::parse_file("t.sysml", text) {
        Ok(m) => m,
        Err(e) => return vec![e.code.id().to_string()],
    };
    let mut models = vec![model];
    let lib = scanml::stdlib::load(&scanml::stdlib::roots_needed(&models)).expect("stdlib");
    models.extend(lib);
    ids(&scanml::resolve::check_names_with(&models, 1, true, true))
}

/// As `scanml check` over a repository with the policy at its root and the
/// text at `model/m.sysml`.
fn gate(tag: &str, policy: &str, text: &str) -> Vec<String> {
    let dir = TempDir::new(tag);
    dir.write("scanml.toml", policy);
    dir.write("model/m.sysml", text);
    let policy = Policy::load(&dir.path().join("scanml.toml")).expect("policy");
    let sources = gate::worktree_sources(dir.path(), &policy).expect("sources");
    assert_eq!(sources.files.len(), 1, "{tag}: one source file");
    assert!(sources.faults.is_empty(), "{tag}: every source reads");
    ids(&gate::run(&sources.files, &policy, &[]))
}

/// As `scanml check --staged` reads a staged diff of an append-only file.
fn append_only(policy: &str, diff: &str) -> Vec<String> {
    let policy = Policy::parse(policy).expect("policy");
    let path = policy
        .dirs
        .append_only
        .first()
        .expect("an append-only file");
    ids(&gate::check_append_only(path, diff))
}

fn binary(dir: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_scanml"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run scanml");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code().unwrap_or(-1), text)
}

/// The codes the failing and the fixed example of one explanation produce.
fn run(e: &Explanation) -> (Vec<String>, Vec<String>) {
    let id = e.code.id();
    match e.stage() {
        Stage::Parse => (parse(e.failing), parse(e.fixed)),
        Stage::Resolve => (resolve(e.failing), resolve(e.fixed)),
        Stage::Gate => {
            let p = e.policy.unwrap();
            (
                gate(&format!("{id}-fail"), p, e.failing),
                gate(&format!("{id}-fixed"), p, e.fixed),
            )
        }
        Stage::AppendOnly => {
            let p = e.policy.unwrap();
            (append_only(p, e.failing), append_only(p, e.fixed))
        }
        Stage::Io => {
            let dir = TempDir::new(id);
            assert!(!dir.path().join(e.failing).exists());
            let (code, text) = binary(dir.path(), &["parse", e.failing]);
            assert_ne!(code, 0, "{text}");
            let present = dir.write("present.sysml", e.fixed);
            let (code, fixed) = binary(dir.path(), &["parse", present.to_str().unwrap()]);
            assert_eq!(code, 0, "{fixed}");
            (ids_in(&text), ids_in(&fixed))
        }
        Stage::Config => {
            let dir = TempDir::new(id);
            dir.write("scanml.toml", e.failing);
            std::fs::create_dir_all(dir.path().join("model")).unwrap();
            let (code, text) = binary(dir.path(), &["check", "--root", "."]);
            assert_ne!(code, 0, "{text}");
            dir.write("scanml.toml", e.fixed);
            let (code, fixed) = binary(dir.path(), &["check", "--root", "."]);
            assert_eq!(code, 0, "{fixed}");
            (ids_in(&text), ids_in(&fixed))
        }
        other => panic!("no runner for stage {other:?}"),
    }
}

#[test]
fn every_failing_example_produces_exactly_its_code() {
    for e in all() {
        let id = e.code.id();
        let (failing, _) = run(e);
        assert_eq!(
            failing,
            vec![id.to_string()],
            "{id} failing example: {failing:?}"
        );
    }
}

#[test]
fn every_fixed_example_produces_nothing() {
    for e in all() {
        let id = e.code.id();
        let (_, fixed) = run(e);
        assert!(fixed.is_empty(), "{id} fixed example: {fixed:?}");
    }
}

#[test]
fn the_command_prints_the_long_form_and_the_list() {
    let dir = TempDir::new("cmd");
    let (code, text) = binary(dir.path(), &["explain", "S007"]);
    assert_eq!(code, 0);
    assert!(text.starts_with("S007: a block never closes\n"), "{text}");
    assert!(text.contains("Fails:\n    package P {\n"), "{text}");
    assert!(text.contains("Passes:\n"), "{text}");
    assert!(text.contains("Run: scanml parse <file>\n"), "{text}");
    let (code, text) = binary(dir.path(), &["explain", "R003"]);
    assert_eq!(code, 0);
    assert!(
        text.contains("Policy that turns the rule on, in scanml.toml:\n    [dirs]\n"),
        "{text}"
    );
    let (code, text) = binary(dir.path(), &["explain"]);
    assert_eq!(code, 0);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), all().len());
    assert!(lines[0].starts_with("L001  "), "{text}");
    let (code, text) = binary(dir.path(), &["explain", "Z999"]);
    assert_eq!(code, 2);
    assert!(text.contains("no code Z999"), "{text}");
}

#[test]
fn a_run_with_faults_ends_with_the_hint_and_a_clean_run_does_not() {
    let dir = TempDir::new("hint");
    dir.write(
        "scanml.toml",
        "[dirs]\ncontent = [\"model\"]\n[content]\ntyped = true\n",
    );
    dir.write("model/m.sysml", "package M { part engine; }");
    let (code, text) = binary(dir.path(), &["check", "--root", "."]);
    assert_eq!(code, 1);
    assert!(
        text.ends_with("for more about a code, run: scanml explain <CODE>\n"),
        "{text}"
    );
    let (code, text) = binary(dir.path(), &["resolve", "model"]);
    assert_eq!(code, 0, "{text}");
    assert!(!text.contains("scanml explain"), "{text}");
    dir.write("model/m.sysml", "package M { part engine : Nowhere; }");
    let (code, text) = binary(dir.path(), &["resolve", "model"]);
    assert_eq!(code, 1);
    assert!(
        text.ends_with("for more about a code, run: scanml explain <CODE>\n"),
        "{text}"
    );
}
