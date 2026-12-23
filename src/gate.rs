//! The checks a pre-commit hook runs. Each check returns `Diagnostic`s. The
//! gate passes when no check returns one.
//!
//! The policy is given, not assumed: which directories hold library packages,
//! which hold content without definitions, and which files are append-only.
//!
//! The sources come from the git index under `--staged`, else from the
//! working tree. Both paths read bytes, and a file that is not UTF-8 or is
//! over the size limit is one fault for that file.

use crate::ast::{Element, Kind, Model};
use crate::diag::{Code, Diagnostic, Rule};
use crate::parser::{parse_file, parse_file_all};
use crate::policy::Stop;
use crate::resolve;
use crate::stdlib;
use scanml_verified::trim_bounds;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

/// The files a run reads, and the faults met while reading them: a
/// directory the policy names and the repository lacks, a file that is not
/// UTF-8, a file over `[report] max_bytes`. A read fault stops that file
/// alone. The other files still run.
#[derive(Default)]
pub struct Sources {
    /// The files that read, sorted by path.
    pub files: Vec<Source>,
    /// One fault per directory or file that did not read.
    pub faults: Vec<Diagnostic>,
}

impl Sources {
    /// Keep the source, or keep its read fault.
    fn take(&mut self, read: Result<Source, Box<Diagnostic>>) {
        match read {
            Ok(s) => self.files.push(s),
            Err(f) => self.faults.push(*f),
        }
    }
}

/// The index mode of a symbolic link.
const LINK_MODE: &str = "120000";

/// The UTF-16 encoding a byte order mark at the start of `bytes` names.
fn utf16_mark(bytes: &[u8]) -> Option<&'static str> {
    match bytes.get(..2) {
        Some([0xFF, 0xFE]) => Some("UTF-16 LE"),
        Some([0xFE, 0xFF]) => Some("UTF-16 BE"),
        _ => None,
    }
}

impl Source {
    /// A source from the bytes of a file. The bytes must be UTF-8 and at
    /// most `max_bytes` long. Otherwise the result is the fault for that
    /// file: `X002` over the limit, `X001` for an encoding.
    ///
    /// # Errors
    ///
    /// The fault for the file, with the path, the limit or the offset.
    pub fn from_bytes(
        path: String,
        bytes: Vec<u8>,
        max_bytes: u64,
    ) -> Result<Source, Box<Diagnostic>> {
        let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if len > max_bytes {
            return Err(Box::new(
                Diagnostic::file(
                    Code::Config,
                    path.clone(),
                    format!("file \"{path}\" is {len} bytes, over the limit of {max_bytes} bytes"),
                )
                .help_text("policy report.max_bytes: raise the limit, or split the file"),
            ));
        }
        if let Some(encoding) = utf16_mark(&bytes) {
            return Err(Box::new(
                Diagnostic::file(
                    Code::Io,
                    path.clone(),
                    format!("file \"{path}\" is {encoding}, not UTF-8"),
                )
                .note_text("the byte order mark at offset 0 names the encoding")
                .help_text("save the file as UTF-8"),
            ));
        }
        match String::from_utf8(bytes) {
            Ok(text) => Ok(Source { path, text }),
            Err(e) => {
                let offset = e.utf8_error().valid_up_to();
                Err(Box::new(
                    Diagnostic::file(
                        Code::Io,
                        path.clone(),
                        format!("file \"{path}\" is not UTF-8"),
                    )
                    .note_text(format!(
                        "the first byte outside UTF-8 is at offset {offset}"
                    ))
                    .help_text("save the file as UTF-8"),
                ))
            }
        }
    }
}

/// One entry of the git index.
struct IndexEntry {
    mode: String,
    blob: String,
    path: String,
}

/// The entries of `git ls-files -s -z`, each `<mode> <blob> <stage>\t<path>`
/// and a NUL after it. A path git would quote prints as it is. A path at
/// more than one stage is kept once.
fn parse_index(out: &[u8]) -> Result<Vec<IndexEntry>, String> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for record in out.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let tab = record
            .iter()
            .position(|b| *b == b'\t')
            .ok_or_else(|| "git ls-files: an entry has no tab".to_string())?;
        let head = String::from_utf8_lossy(record.get(..tab).unwrap_or_default());
        let path = String::from_utf8_lossy(record.get(tab.saturating_add(1)..).unwrap_or_default())
            .into_owned();
        let mut words = head.split_whitespace();
        let (Some(mode), Some(blob)) = (words.next(), words.next()) else {
            return Err(format!(
                "git ls-files: entry \"{head}\" has no mode and blob"
            ));
        };
        if seen.insert(path.clone()) {
            entries.push(IndexEntry {
                mode: mode.to_string(),
                blob: blob.to_string(),
                path,
            });
        }
    }
    Ok(entries)
}

/// The content of every blob, in the order of `ids`, through one
/// `git cat-file --batch`. Each response is `<id> <type> <size>`, a line
/// break, `size` bytes, a line break.
fn cat_file_batch(root: &Path, ids: &[&str]) -> Result<Vec<Vec<u8>>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut child = Command::new("git")
        .args(["cat-file", "--batch"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("git cat-file: {e}"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "git cat-file: no standard input".to_string())?;
    let mut input = String::new();
    for id in ids {
        input.push_str(id);
        input.push('\n');
    }
    // The writer runs on its own thread. Git writes a response as it reads
    // a line, and a pipe full in each direction would otherwise stop both.
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let out = child
        .wait_with_output()
        .map_err(|e| format!("git cat-file: {e}"))?;
    writer
        .join()
        .map_err(|_| "git cat-file: the writer thread failed".to_string())?
        .map_err(|e| format!("git cat-file: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git cat-file --batch failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let bytes = &out.stdout;
    let mut blobs = Vec::with_capacity(ids.len());
    let mut pos = 0usize;
    for id in ids {
        let rest = bytes.get(pos..).unwrap_or_default();
        let eol = rest
            .iter()
            .position(|b| *b == b'\n')
            .ok_or_else(|| format!("git cat-file: no response for blob \"{id}\""))?;
        let header = String::from_utf8_lossy(rest.get(..eol).unwrap_or_default()).into_owned();
        let mut words = header.split_whitespace();
        let (Some(oid), Some(kind)) = (words.next(), words.next()) else {
            return Err(format!(
                "git cat-file: response \"{header}\" is not a header"
            ));
        };
        if kind == "missing" {
            return Err(format!("git cat-file: blob \"{oid}\" is missing"));
        }
        let size: usize = words
            .next()
            .and_then(|w| w.parse().ok())
            .ok_or_else(|| format!("git cat-file: response \"{header}\" has no size"))?;
        let start = pos
            .checked_add(eol)
            .and_then(|p| p.checked_add(1))
            .ok_or_else(|| "git cat-file: offset overflow".to_string())?;
        let stop = start
            .checked_add(size)
            .ok_or_else(|| "git cat-file: offset overflow".to_string())?;
        let content = bytes
            .get(start..stop)
            .ok_or_else(|| format!("git cat-file: blob \"{oid}\" is short"))?;
        blobs.push(content.to_vec());
        pos = stop.saturating_add(1);
    }
    Ok(blobs)
}

/// Whether `path` lies under directory `dir`, both in normal form.
fn under_one(path: &str, dir: &str) -> bool {
    let dir = dir.trim_end_matches('/');
    path.strip_prefix(dir)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// The fault for a `[dirs]` entry the repository does not hold.
fn missing_dir(dir: &str, staged: bool) -> Diagnostic {
    let d = Diagnostic::file(
        Code::Config,
        "",
        format!("directory \"{dir}\" under [dirs] does not exist"),
    )
    .help_text("policy dirs: create the directory, or correct the entry");
    if staged {
        d.note_text("the index holds no file under it")
    } else {
        d
    }
}

/// `.sysml` files under the policy's directories from the git index, the
/// staged content. A symbolic link entry is skipped. A directory with no
/// index entry that is not in the working tree either is a fault.
///
/// # Errors
///
/// Git does not run, or its output is not in the form it documents.
pub fn staged_sources(root: &Path, policy: &Policy) -> Result<Sources, Box<Diagnostic>> {
    staged_sources_text(root, policy).map_err(unread)
}

fn staged_sources_text(root: &Path, policy: &Policy) -> Result<Sources, String> {
    let dirs = policy.dirs.all();
    let mut args = vec!["ls-files", "-s", "-z", "--"];
    args.extend(dirs.iter().map(String::as_str));
    let out = git_bytes(root, &args)?;
    let entries = parse_index(&out)?;
    let mut sources = Sources::default();
    for d in &dirs {
        let in_index = entries.iter().any(|e| under_one(&e.path, d));
        if !in_index && !root.join(d).is_dir() {
            sources.faults.push(missing_dir(d, true));
        }
    }
    let wanted: Vec<&IndexEntry> = entries
        .iter()
        .filter(|e| e.mode != LINK_MODE && e.path.ends_with(".sysml"))
        .collect();
    let ids: Vec<&str> = wanted.iter().map(|e| e.blob.as_str()).collect();
    let blobs = cat_file_batch(root, &ids)?;
    for (entry, bytes) in wanted.iter().zip(blobs) {
        sources.take(Source::from_bytes(
            entry.path.clone(),
            bytes,
            policy.report.max_bytes,
        ));
    }
    sources.files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(sources)
}

/// The text of a file in the index, or `None` when the index has no entry
/// for it. `rel` is the path from the repository root.
///
/// # Errors
///
/// Git does not run, or its output is not in the form it documents.
pub fn staged_text(root: &Path, rel: &str) -> Result<Option<String>, Box<Diagnostic>> {
    staged_text_raw(root, rel).map_err(unread)
}

fn staged_text_raw(root: &Path, rel: &str) -> Result<Option<String>, String> {
    let out = git_bytes(root, &["ls-files", "-s", "-z", "--", rel])?;
    let entries = parse_index(&out)?;
    let Some(entry) = entries.iter().find(|e| e.path == rel) else {
        return Ok(None);
    };
    let blobs = cat_file_batch(root, &[entry.blob.as_str()])?;
    let bytes = blobs
        .into_iter()
        .next()
        .ok_or_else(|| format!("git cat-file: no response for \"{rel}\""))?;
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

/// `.sysml` files under the policy's directories from the working tree.
/// Inside a git repository the files are the tracked and the untracked
/// ones that `.gitignore` does not exclude. Outside one every file under
/// the directories counts. A symbolic link is skipped. A directory the
/// working tree does not hold is a fault.
///
/// # Errors
///
/// A file under the directories does not read.
pub fn worktree_sources(root: &Path, policy: &Policy) -> Result<Sources, Box<Diagnostic>> {
    worktree_sources_text(root, policy).map_err(unread)
}

fn worktree_sources_text(root: &Path, policy: &Policy) -> Result<Sources, String> {
    let dirs = policy.dirs.all();
    let mut sources = Sources::default();
    for d in &dirs {
        if !root.join(d).is_dir() {
            sources.faults.push(missing_dir(d, false));
        }
    }
    let paths = match git_listing(root, &dirs) {
        Some(listed) => listed,
        None => walk(root, &dirs, &["sysml"])?,
    };
    read_all(root, paths, policy.report.max_bytes, &mut sources)?;
    Ok(sources)
}

/// Every `.sysml` and `.kerml` file under each path, a file or a directory,
/// with paths relative to `root`.
///
/// # Errors
///
/// A file under the paths does not read.
pub fn sources_under(root: &Path, paths: &[String]) -> Result<Sources, Box<Diagnostic>> {
    sources_under_text(root, paths).map_err(unread)
}

fn sources_under_text(root: &Path, paths: &[String]) -> Result<Sources, String> {
    let mut found = Vec::new();
    for p in paths {
        let full = root.join(p);
        if full.is_dir() {
            found.extend(walk(root, std::slice::from_ref(p), &["sysml", "kerml"])?);
        } else {
            found.push(relative(&full, root));
        }
    }
    let mut sources = Sources::default();
    read_all(root, found, u64::MAX, &mut sources)?;
    Ok(sources)
}

/// Read every path, sorted and each once, into `sources`.
fn read_all(
    root: &Path,
    mut paths: Vec<String>,
    max_bytes: u64,
    sources: &mut Sources,
) -> Result<(), String> {
    paths.sort();
    paths.dedup();
    for rel in paths {
        let full = root.join(&rel);
        let bytes = std::fs::read(&full).map_err(|e| format!("{}: {e}", full.display()))?;
        sources.take(Source::from_bytes(rel, bytes, max_bytes));
    }
    Ok(())
}

/// The `.sysml` files git lists under `dirs`: tracked and untracked, the
/// excluded ones left out, a file that is gone or a link skipped. `None`
/// when `root` is not inside a git repository.
fn git_listing(root: &Path, dirs: &[String]) -> Option<Vec<String>> {
    let mut args = vec![
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
        "--",
    ];
    args.extend(dirs.iter().map(String::as_str));
    let out = git_bytes(root, &args).ok()?;
    let mut paths = Vec::new();
    for record in out.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let path = String::from_utf8_lossy(record).into_owned();
        if !path.ends_with(".sysml") {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(root.join(&path)) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        paths.push(path);
    }
    Some(paths)
}

/// Every file with one of `exts` under each directory, as paths relative
/// to `root`. A symbolic link or a junction is skipped, and a directory is
/// walked once by its canonical path, so a loop ends.
fn walk(root: &Path, dirs: &[String], exts: &[&str]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for d in dirs {
        walk_dir(&root.join(d), root, exts, &mut seen, &mut out)?;
    }
    Ok(out)
}

fn walk_dir(
    dir: &Path,
    root: &Path,
    exts: &[&str],
    seen: &mut HashSet<PathBuf>,
    out: &mut Vec<String>,
) -> Result<(), String> {
    let Ok(canonical) = std::fs::canonicalize(dir) else {
        return Ok(());
    };
    if !seen.insert(canonical) {
        return Ok(());
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for e in entries {
        let e = e.map_err(|e| e.to_string())?;
        let p = e.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if p.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            walk_dir(&p, root, exts, seen, out)?;
        } else if p.extension().is_some_and(|x| exts.iter().any(|e| x == *e)) {
            out.push(relative(&p, root));
        }
    }
    Ok(())
}

fn relative(p: &Path, root: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Run git in `root` and return its standard output as text.
pub fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = git_bytes(root, args)?;
    Ok(String::from_utf8_lossy(&out).to_string())
}

/// Run git in `root` and return its standard output as bytes.
fn git_bytes(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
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
    Ok(out.stdout)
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
    let named = resolve::check_names_with(
        &models,
        n,
        policy.expressions.names,
        policy.names.redefinitions,
    );
    faults.extend(
        named
            .into_iter()
            .filter(|d| policy.names.one_import_target || d.code != Code::AmbiguousName),
    );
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
