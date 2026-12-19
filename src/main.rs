//! The `scanml` command: `parse` prints the tree of a file, `check` runs the
//! gate of a repository under its policy, `explain` prints the long form of
//! a diagnostic code. A fault prints with its source lines and labels.
//! `--short` prints the compact one-line form.

use scanml::ast::{Element, Kind};
use scanml::gate::{self, Source};
use scanml::{Code, Diagnostic};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Print every fault, rendered with its source lines, or compact under
/// `--short`. `texts` holds the source of each file by its path.
fn report(faults: &[Diagnostic], short: bool, texts: &HashMap<String, String>) {
    for f in faults {
        if short {
            eprintln!("{f}");
        } else {
            let text = |p: &str| {
                texts
                    .get(p)
                    .cloned()
                    .or_else(|| scanml::stdlib::text(p).map(str::to_string))
            };
            eprintln!("{}", scanml::render(f, text));
        }
    }
}

fn texts_of(sources: &[Source]) -> HashMap<String, String> {
    sources
        .iter()
        .map(|s| (s.path.clone(), s.text.clone()))
        .collect()
}

/// Take `--short` out of the arguments and say whether it was there.
fn take_short(args: &[String]) -> (bool, Vec<String>) {
    let short = args.iter().any(|a| a == "--short");
    (
        short,
        args.iter().filter(|a| *a != "--short").cloned().collect(),
    )
}

fn main() -> ExitCode {
    // The parser is recursive. The main thread of a Windows process has one
    // mebibyte of stack, which about 150 nesting levels fill. Every command
    // runs on a thread with room for `MAX_DEPTH`.
    scanml::with_stack(run)
}

fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("version" | "--version" | "-V") => {
            println!("scanml {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("parse") => parse(args.get(1..).unwrap_or(&[])),
        Some("check") => check(args.get(1..).unwrap_or(&[])),
        Some("resolve") => resolve(args.get(1..).unwrap_or(&[])),
        Some("explain") => explain(args.get(1..).unwrap_or(&[])),
        _ => {
            eprintln!(
                "usage:\n  scanml parse [--short] <file.sysml>...\n  scanml resolve [--short] [--no-stdlib] [--no-redefinitions] <file or dir>...\n  scanml check [--short] [--staged] [--root <dir>] [--policy <file>]\n  scanml explain [<CODE>]\n  scanml version\n\n  --short prints each fault as one line, without its source lines"
            );
            ExitCode::from(2)
        }
    }
}

fn parse(args: &[String]) -> ExitCode {
    let (short, files) = take_short(args);
    let mut code = ExitCode::SUCCESS;
    for f in &files {
        let text = match std::fs::read_to_string(f) {
            Ok(t) => t,
            Err(e) => {
                eprintln!(
                    "{}",
                    Diagnostic::file(Code::Io, f.as_str(), format!("file \"{f}\" does not read"))
                        .note_verbatim(e.to_string())
                );
                code = ExitCode::FAILURE;
                continue;
            }
        };
        let (m, faults) = scanml::parse_file_all(f, &text);
        for r in &m.roots {
            print_tree(r, 0);
        }
        let texts = HashMap::from([(f.clone(), text)]);
        report(&faults, short, &texts);
        if !faults.is_empty() {
            eprintln!("{}", summary(&faults));
            code = ExitCode::FAILURE;
        }
    }
    code
}

fn print_tree(e: &Element, depth: usize) {
    let kind = match &e.kind {
        Kind::Package => "package".to_string(),
        Kind::LibraryPackage => "library package".to_string(),
        Kind::Import => format!(
            "import{}",
            if e.import_scope.is_empty() {
                String::new()
            } else {
                format!(" ::{}", e.import_scope)
            }
        ),
        Kind::Alias => "alias".to_string(),
        Kind::Comment => "comment".to_string(),
        Kind::Skipped => "skipped".to_string(),
        Kind::Definition(k) => format!("{k} def"),
        Kind::Usage(k) => {
            if k.is_empty() {
                "usage".to_string()
            } else {
                k.clone()
            }
        }
        Kind::Relationship(k) => format!("[{k}]"),
    };
    let refs: Vec<String> = e
        .refs
        .iter()
        .map(|r| format!("{:?} {}", r.role, r.name.text()))
        .collect();
    println!(
        "{}{} {}{}{}",
        "  ".repeat(depth),
        kind,
        e.name.clone().unwrap_or_default(),
        if e.prefixes.is_empty() {
            String::new()
        } else {
            format!(" <{}>", e.prefixes.join(" "))
        },
        if refs.is_empty() {
            String::new()
        } else {
            format!("  ({})", refs.join(", "))
        },
    );
    for m in &e.members {
        print_tree(m, depth.saturating_add(1));
    }
}

fn check(args: &[String]) -> ExitCode {
    let (short, args) = take_short(args);
    let mut staged = false;
    let mut root: Option<PathBuf> = None;
    let mut policy_path: Option<PathBuf> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--staged" => staged = true,
            "--root" => root = it.next().map(PathBuf::from),
            "--policy" => policy_path = it.next().map(PathBuf::from),
            d => {
                eprintln!("unknown argument {d}");
                return ExitCode::from(2);
            }
        }
    }
    let root = root.unwrap_or_else(repo_root);
    let policy_path = policy_path.unwrap_or_else(|| root.join("scanml.toml"));
    let policy = match load_policy(&root, &policy_path, staged) {
        Ok(p) => p,
        Err(e) => {
            eprintln!(
                "{}",
                Diagnostic::file(
                    Code::Config,
                    "",
                    format!("policy \"{}\" does not load", policy_path.display())
                )
                .note_verbatim(e)
            );
            hint();
            return ExitCode::from(2);
        }
    };
    if policy.dirs.all().is_empty() {
        eprintln!(
            "{}",
            Diagnostic::file(
                Code::Config,
                policy_path.display().to_string(),
                "no directory under [dirs]"
            )
        );
        hint();
        return ExitCode::from(2);
    }
    let sources = if staged {
        gate::staged_sources(&root, &policy)
    } else {
        gate::worktree_sources(&root, &policy)
    };
    let sources = match sources {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "{}",
                Diagnostic::file(Code::Io, "", "the sources under the root do not read")
                    .note_verbatim(e)
            );
            hint();
            return ExitCode::from(2);
        }
    };
    let mut diffs = Vec::new();
    if staged {
        for f in &policy.dirs.append_only {
            match gate::git(&root, &["diff", "--cached", "-U0", "--", f]) {
                Ok(d) => diffs.push((f.clone(), d)),
                Err(e) => {
                    eprintln!(
                        "{}",
                        Diagnostic::file(Code::Io, "", "git diff does not run").note_verbatim(e)
                    );
                    hint();
                    return ExitCode::from(2);
                }
            }
        }
    }
    let mut faults = sources.faults;
    faults.extend(gate::run(&sources.files, &policy, &diffs));
    if policy.report.stop == scanml::policy::Stop::First {
        faults.truncate(1);
    }
    if faults.is_empty() {
        println!("ok: {} files", sources.files.len());
        ExitCode::SUCCESS
    } else {
        report(&faults, short, &texts_of(&sources.files));
        eprintln!("{}", summary(&faults));
        hint();
        if faults.iter().any(|f| f.code == Code::Config) {
            ExitCode::from(2)
        } else {
            ExitCode::FAILURE
        }
    }
}

/// The policy of a run. Under `--staged` the text comes from the index,
/// so the gate reads the policy the commit carries. The disk copy stands
/// in when the index has no entry for it.
fn load_policy(root: &Path, path: &Path, staged: bool) -> Result<gate::Policy, String> {
    if staged {
        if let Some(rel) = path
            .strip_prefix(root)
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/"))
        {
            if let Some(text) = gate::staged_text(root, &rel)? {
                return gate::Policy::parse(&text).map_err(|e| format!("{rel} in the index: {e}"));
            }
        }
    }
    gate::Policy::load(path)
}

/// One line after the faults, which points at the long form of a code.
fn hint() {
    eprintln!("for more about a code, run: scanml explain <CODE>");
}

/// `scanml explain <CODE>` prints the long form of one code. Without a
/// code it lists every code with its title.
fn explain(args: &[String]) -> ExitCode {
    match args.first() {
        None => {
            for e in scanml::explain::all() {
                println!("{}  {}", e.code.id(), e.title);
            }
            ExitCode::SUCCESS
        }
        Some(id) => {
            if let Some(e) = scanml::explain::explain(id) {
                print!("{}", e.render());
                ExitCode::SUCCESS
            } else {
                eprintln!("no code {id}, run scanml explain for the list");
                ExitCode::from(2)
            }
        }
    }
}

/// Parse every file under the paths, as one model set, and print every name
/// that resolves to nothing.
fn resolve(args: &[String]) -> ExitCode {
    let (short, args) = take_short(args);
    let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let with_stdlib = !args.iter().any(|a| a == "--no-stdlib");
    let redefinitions = !args.iter().any(|a| a == "--no-redefinitions");
    let paths: Vec<String> = args
        .iter()
        .filter(|a| *a != "--no-stdlib" && *a != "--no-redefinitions")
        .cloned()
        .collect();
    let sources = match gate::sources_under(&root, &paths) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "{}",
                Diagnostic::file(Code::Io, "", "the sources under the root do not read")
                    .note_verbatim(e)
            );
            hint();
            return ExitCode::from(2);
        }
    };
    let read_faults = sources.faults;
    let sources = sources.files;
    report(&read_faults, short, &HashMap::new());
    let mut models = Vec::new();
    let mut code = ExitCode::SUCCESS;
    let mut parse_faults = read_faults.len();
    let texts = texts_of(&sources);
    for s in &sources {
        let (m, faults) = scanml::parse_file_all(&s.path, &s.text);
        report(&faults, short, &texts);
        parse_faults = parse_faults.saturating_add(faults.len());
        models.push(m);
    }
    if parse_faults > 0 {
        code = ExitCode::FAILURE;
    }
    let n = models.len();
    if with_stdlib {
        match scanml::stdlib::load(&scanml::stdlib::roots_needed(&models)) {
            Ok(lib) => models.extend(lib),
            Err(e) => {
                eprintln!(
                    "{}",
                    Diagnostic::file(Code::Io, "", "the standard library does not load")
                        .note_verbatim(e)
                );
                hint();
                return ExitCode::from(2);
            }
        }
    }
    let unresolved = scanml::resolve::check_names_with(&models, n, true, redefinitions);
    report(&unresolved, short, &texts);
    if unresolved.is_empty() {
        if parse_faults == 0 {
            println!("ok: {n} files");
        } else {
            eprintln!("{parse_faults} syntax fault(s) in {n} files");
            hint();
        }
    } else {
        eprintln!(
            "{} in {n} files{}",
            summary(&unresolved),
            if parse_faults > 0 {
                format!(", after {parse_faults} syntax fault(s)")
            } else {
                String::new()
            }
        );
        hint();
        code = ExitCode::FAILURE;
    }
    code
}

/// `N fault(s): 3 N001, 1 S007`, codes in the order first seen.
fn summary(faults: &[Diagnostic]) -> String {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for f in faults {
        let id = f.code.id();
        match counts.iter_mut().find(|(c, _)| *c == id) {
            Some((_, n)) => *n = n.saturating_add(1),
            None => counts.push((id, 1)),
        }
    }
    let parts: Vec<String> = counts.iter().map(|(c, n)| format!("{n} {c}")).collect();
    format!("{} fault(s): {}", faults.len(), parts.join(", "))
}

fn repo_root() -> PathBuf {
    let here = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut p: &Path = &here;
    loop {
        if p.join(".git").exists() {
            return p.to_path_buf();
        }
        match p.parent() {
            Some(q) => p = q,
            None => return here,
        }
    }
}
