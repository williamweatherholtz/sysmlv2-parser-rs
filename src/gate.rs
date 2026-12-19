//! The checks a pre-commit hook runs. Each check returns `Diagnostic`s. The
//! gate passes when no check returns one.
//!
//! The policy is given, not assumed: which directories hold library packages,
//! which hold content without definitions, and which files are append-only.

use crate::ast::{Element, Kind, Model};
use crate::diag::{Code, Diagnostic, Rule};
use crate::parser::{parse_file, parse_file_all};
use crate::policy::Stop;
use crate::resolve;
use crate::stdlib;
use scanml_verified::trim_bounds;
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

/// One file to check.
#[derive(Debug, Clone)]
pub struct Source {
    /// Path relative to the repository root, with `/` separators.
    pub path: String,
    /// The file's text.
    pub text: String,
}

use crate::checks;
pub use crate::policy::Policy;

/// A read that failed, as a `Code::Io` diagnostic with the text of git or
/// of the operating system as a note. Boxed, as `parser::ParseError` is,
/// so the `Err` arm stays one word wide.
fn unread(text: String) -> Box<Diagnostic> {
    Box::new(
        Diagnostic::file(Code::Io, "", "the sources under the root do not read")
            .note_verbatim(text),
    )
}

/// `.sysml` files under `dirs` from the git index (staged content).
///
/// # Errors
///
/// A git command that fails is a `Code::Io` diagnostic.
pub fn staged_sources(root: &Path, dirs: &[String]) -> Result<Vec<Source>, Box<Diagnostic>> {
    staged(root, dirs).map_err(unread)
}

fn staged(root: &Path, dirs: &[String]) -> Result<Vec<Source>, String> {
    let mut args = vec!["ls-files", "--"];
    args.extend(dirs.iter().map(String::as_str));
    let out = git(root, &args)?;
    let mut sources = Vec::new();
    for line in out.lines() {
        let path = line.trim();
        if path.is_empty() || !path.ends_with(".sysml") {
            continue;
        }
        let text = git(root, &["show", &format!(":{path}")])?;
        sources.push(Source {
            path: path.to_string(),
            text,
        });
    }
    Ok(sources)
}

/// `.sysml` files under `dirs` from the working tree.
///
/// # Errors
///
/// A file that does not read is a `Code::Io` diagnostic.
pub fn worktree_sources(root: &Path, dirs: &[String]) -> Result<Vec<Source>, Box<Diagnostic>> {
    let mut sources = Vec::new();
    for dir in dirs {
        collect(&root.join(dir), root, &mut sources).map_err(unread)?;
    }
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(sources)
}

/// Every `.sysml` and `.kerml` file under each path, a file or a directory,
/// with paths relative to `root`.
///
/// # Errors
///
/// A file that does not read is a `Code::Io` diagnostic.
pub fn sources_under(root: &Path, paths: &[String]) -> Result<Vec<Source>, Box<Diagnostic>> {
    let mut sources = Vec::new();
    for p in paths {
        let p = root.join(p);
        if p.is_dir() {
            collect_ext(&p, root, &["sysml", "kerml"], &mut sources).map_err(unread)?;
        } else {
            let text =
                std::fs::read_to_string(&p).map_err(|e| unread(format!("{}: {e}", p.display())))?;
            sources.push(Source {
                path: relative(&p, root),
                text,
            });
        }
    }
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(sources)
}

fn relative(p: &Path, root: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

fn collect(dir: &Path, root: &Path, out: &mut Vec<Source>) -> Result<(), String> {
    collect_ext(dir, root, &["sysml"], out)
}

fn collect_ext(
    dir: &Path,
    root: &Path,
    exts: &[&str],
    out: &mut Vec<Source>,
) -> Result<(), String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return Ok(()),
    };
    for e in entries {
        let e = e.map_err(|e| e.to_string())?;
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            collect_ext(&p, root, exts, out)?;
        } else if p.extension().is_some_and(|x| exts.iter().any(|e| x == *e)) {
            let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            out.push(Source { path: rel, text });
        }
    }
    Ok(())
}

/// Run git in `root` and return its standard output.
pub fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Run every check. `staged_diffs` pairs an append-only path with its staged
/// diff. The standard library packages the sources name are loaded from the
/// embedded copy, so a name such as `ScalarValues::Real` resolves for real.
/// Returns the fault lines.
///
/// ```
/// use scanml::gate::{self, Policy, Source};
///
/// let policy = Policy::parse("[dirs]\ncontent = [\"model\"]\n")?;
/// let source = Source {
///     path: "model/car.sysml".into(),
///     text: "package Car { part def Wheel; }".into(),
/// };
/// let faults = gate::run(&[source], &policy, &[]);
/// assert_eq!(faults.len(), 1);
/// assert_eq!(faults[0].code.id(), "R001");
/// # Ok::<(), Box<scanml::Diagnostic>>(())
/// ```
#[must_use]
pub fn run(
    sources: &[Source],
    policy: &Policy,
    staged_diffs: &[(String, String)],
) -> Vec<Diagnostic> {
    let first = policy.report.stop == Stop::First;
    let mut faults = Vec::new();
    let mut models = Vec::new();
    for s in sources {
        if first {
            match parse_file(&s.path, &s.text) {
                Ok(m) => models.push(m),
                Err(e) => return vec![*e],
            }
        } else {
            let (m, f) = parse_file_all(&s.path, &s.text);
            faults.extend(f);
            models.push(m);
        }
    }

    faults.extend(check_homes(&models, policy));
    faults.extend(check_root_names(&models));
    if first && !faults.is_empty() {
        faults.truncate(1);
        return faults;
    }
    let n = models.len();
    match stdlib::load(&stdlib::roots_needed(&models)) {
        Ok(lib) => models.extend(lib),
        Err(e) => return vec![*e],
    }
    faults.extend(resolve::check_names_with(
        &models,
        n,
        policy.expressions.names,
        policy.names.redefinitions,
    ));
    if first && !faults.is_empty() {
        faults.truncate(1);
        return faults;
    }
    faults.extend(checks::run(&models, policy));
    for (path, diff) in staged_diffs {
        faults.extend(check_append_only(path, diff));
    }
    if first {
        faults.truncate(1);
    }
    faults
}

fn under(path: &str, dirs: &[String]) -> bool {
    dirs.iter().any(|d| {
        let d = d.trim_end_matches('/');
        path.starts_with(&format!("{d}/"))
    })
}

/// A library directory holds library packages and no content. A content
/// directory holds packages and no definitions.
fn check_homes(models: &[Model], policy: &Policy) -> Vec<Diagnostic> {
    let mut faults = Vec::new();
    for m in models {
        let in_library = under(&m.path, &policy.dirs.library);
        let in_model = under(&m.path, &policy.dirs.content);
        if !in_library && !in_model {
            continue;
        }
        for r in &m.roots {
            match (&r.kind, in_library, in_model) {
                (Kind::LibraryPackage, true, _) => {}
                (Kind::Package, _, true) => {}
                (Kind::Comment, _, _) => {}
                (Kind::Package, true, _) => {
                    faults.push(home(
                        m,
                        r,
                        format!(
                            "package {} in a library directory is not a library package",
                            r.name.clone().unwrap_or_default()
                        ),
                        "write \"library package\", or move the file to a content directory",
                    ));
                }
                (Kind::LibraryPackage, _, true) => {
                    faults.push(home(
                        m,
                        r,
                        format!(
                            "library package {} is in a content directory",
                            r.name.clone().unwrap_or_default()
                        ),
                        "write \"package\", or move the file to a library directory",
                    ));
                }
                _ => {
                    faults.push(home(
                        m,
                        r,
                        "a top-level element is not a package".into(),
                        "put it in a package",
                    ));
                }
            }
        }
        if in_model {
            for r in &m.roots {
                r.walk(&mut |e: &Element| {
                    if e.is_definition() {
                        faults.push(home(
                            m,
                            e,
                            format!(
                                "definition {} is in a content directory",
                                e.name.clone().unwrap_or_default()
                            ),
                            "move it to a library package in a library directory",
                        ));
                    }
                });
            }
        }
    }
    faults
}

/// A homes fault with a help that names the policy key and the change.
fn home(m: &Model, el: &Element, msg: String, change: &str) -> Diagnostic {
    Diagnostic::at(
        Code::Policy(Rule::Homes),
        m.path.clone(),
        el.name_span.unwrap_or(el.span),
        msg,
    )
    .help_text(format!("policy {}: {change}", Rule::Homes.key()))
}

fn check_root_names(models: &[Model]) -> Vec<Diagnostic> {
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut faults = Vec::new();
    for m in models {
        for r in &m.roots {
            if let Some(n) = &r.name {
                if let Some(first) = seen.get(n) {
                    faults.push(
                        Diagnostic::at(
                            Code::Policy(Rule::RootNames),
                            m.path.clone(),
                            r.name_span.unwrap_or(r.span),
                            format!("root package \"{n}\" is already defined in {first}"),
                        )
                        .help_text(format!(
                            "policy {}: merge the two files, or rename one package",
                            Rule::RootNames.key()
                        )),
                    );
                } else {
                    seen.insert(n.clone(), m.path.clone());
                }
            }
        }
    }
    faults
}

/// A staged diff of an append-only file may add lines only. The closing
/// brace of the package may move.
#[must_use]
pub fn check_append_only(path: &str, diff: &str) -> Vec<Diagnostic> {
    let mut faults = Vec::new();
    for line in diff.lines() {
        if line.starts_with("---") {
            continue;
        }
        if let Some(rest) = line.strip_prefix('-') {
            // A blank line or a lone closing brace may go: a new member
            // before the brace moves it. The trim is the verified one.
            let bytes: Vec<u8> = rest.bytes().collect();
            let (lo, hi) = trim_bounds(&bytes);
            let kept = bytes.get(lo..hi).unwrap_or_default();
            if kept.is_empty() || kept == b"}" {
                continue;
            }
            faults.push(
                Diagnostic::file(
                    Code::Policy(Rule::AppendOnly),
                    path,
                    format!(
                        "append-only, a line was removed or changed: {:?}",
                        String::from_utf8_lossy(kept)
                    ),
                )
                .help_text(format!(
                    "policy {}: restore the line and append the change after it",
                    Rule::AppendOnly.key()
                )),
            );
        }
    }
    faults
}
