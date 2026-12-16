use sysml::ast::{Element, Kind};
use sysml::gate;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("parse") => parse(&args[1..]),
        Some("check") => check(&args[1..]),
        _ => {
            eprintln!(
                "usage:\n  sysml parse <file.sysml>...\n  sysml check [--staged] [--root <dir>] [--library <dir>]... [--content <dir>]... [--append-only <file>]... <dir>..."
            );
            ExitCode::from(2)
        }
    }
}

fn parse(files: &[String]) -> ExitCode {
    let mut code = ExitCode::SUCCESS;
    for f in files {
        let text = match std::fs::read_to_string(f) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{f}: {e}");
                code = ExitCode::FAILURE;
                continue;
            }
        };
        match sysml::parse_file(f, &text) {
            Ok(m) => {
                for r in &m.roots {
                    print_tree(r, 0);
                }
            }
            Err(e) => {
                eprintln!("{f}:{e}");
                code = ExitCode::FAILURE;
            }
        }
    }
    code
}

fn print_tree(e: &Element, depth: usize) {
    let kind = match &e.kind {
        Kind::Package => "package".to_string(),
        Kind::LibraryPackage => "library package".to_string(),
        Kind::Import => format!("import{}", if e.import_scope.is_empty() { String::new() } else { format!(" ::{}", e.import_scope) }),
        Kind::Alias => "alias".to_string(),
        Kind::Comment => "comment".to_string(),
        Kind::Definition(k) => format!("{k} def"),
        Kind::Usage(k) => if k.is_empty() { "usage".to_string() } else { k.clone() },
        Kind::Relationship(k) => format!("[{k}]"),
    };
    let refs: Vec<String> = e.refs.iter().map(|r| format!("{:?} {}", r.role, r.name.text())).collect();
    println!(
        "{}{} {}{}{}",
        "  ".repeat(depth),
        kind,
        e.name.clone().unwrap_or_default(),
        if e.prefixes.is_empty() { String::new() } else { format!(" <{}>", e.prefixes.join(" ")) },
        if refs.is_empty() { String::new() } else { format!("  ({})", refs.join(", ")) },
    );
    for m in &e.members {
        print_tree(m, depth + 1);
    }
}

fn check(args: &[String]) -> ExitCode {
    let mut staged = false;
    let mut root: Option<PathBuf> = None;
    let mut policy = gate::Policy::default();
    let mut dirs: Vec<String> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--staged" => staged = true,
            "--root" => root = it.next().map(PathBuf::from),
            "--library" => {
                if let Some(d) = it.next() {
                    policy.library_dirs.push(d.clone());
                    dirs.push(d.clone());
                }
            }
            "--content" => {
                if let Some(d) = it.next() {
                    policy.content_dirs.push(d.clone());
                    dirs.push(d.clone());
                }
            }
            "--append-only" => {
                if let Some(f) = it.next() {
                    policy.append_only.push(f.clone());
                }
            }
            d if d.starts_with("--") => {
                eprintln!("unknown flag {d}");
                return ExitCode::from(2);
            }
            d => dirs.push(d.to_string()),
        }
    }
    if dirs.is_empty() {
        eprintln!("no directory given");
        return ExitCode::from(2);
    }
    dirs.sort();
    dirs.dedup();
    let root = root.unwrap_or_else(repo_root);
    let sources = if staged { gate::staged_sources(&root, &dirs) } else { gate::worktree_sources(&root, &dirs) };
    let sources = match sources {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let mut diffs = Vec::new();
    if staged {
        for f in &policy.append_only {
            match gate::git(&root, &["diff", "--cached", "-U0", "--", f]) {
                Ok(d) => diffs.push((f.clone(), d)),
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
                }
            }
        }
    }
    let faults = gate::run(&sources, &policy, &diffs);
    if faults.is_empty() {
        println!("ok: {} files", sources.len());
        ExitCode::SUCCESS
    } else {
        for f in &faults {
            eprintln!("{f}");
        }
        eprintln!("{} fault(s)", faults.len());
        ExitCode::FAILURE
    }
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
