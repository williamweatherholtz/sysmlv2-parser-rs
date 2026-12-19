//! The gate reads the right files: from the index under `--staged`, from
//! the working tree otherwise. One test per finding of the 2026-12-18
//! review: a path git quotes, one `cat-file` batch, a `[dirs]` entry in
//! another spelling, a `[dirs]` entry that is not there, the policy from
//! the index, a file that is not UTF-8, a symbolic link, an ignored file,
//! a directory loop, a file over the size limit.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::missing_panics_doc,
    clippy::pedantic
)]

use scanml::gate::{self, Policy, Sources};
use scanml::{Code, Diagnostic};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

struct TempDir(PathBuf);

/// Tests run in parallel, so every directory name carries a count.
static COUNT: AtomicUsize = AtomicUsize::new(0);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("scanml-gate-{}-{n}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }

    /// A temporary directory that is a git repository with an identity.
    fn repo(tag: &str) -> TempDir {
        let d = TempDir::new(tag);
        d.git(&["init", "-q"]);
        d.git(&["config", "user.email", "t@t"]);
        d.git(&["config", "user.name", "t"]);
        d.git(&["config", "core.quotepath", "true"]);
        d.git(&["config", "core.autocrlf", "false"]);
        d
    }

    fn write(&self, rel: &str, text: &str) -> PathBuf {
        self.write_bytes(rel, text.as_bytes())
    }

    fn write_bytes(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn path(&self) -> &Path {
        &self.0
    }

    /// Run git in the directory and return its standard output.
    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(&self.0)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// Run the built binary in the directory: exit code and both streams.
    fn scanml(&self, args: &[&str]) -> (i32, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_scanml"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .expect("run scanml");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (out.status.code().unwrap_or(-1), text)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const CONTENT_POLICY: &str = "[dirs]\ncontent = [\"model\"]\n";

/// A package with a definition: `R001` in a content directory.
const DEFINITION: &str = "package M { part def Bad; }\n";

fn ids(faults: &[Diagnostic]) -> Vec<String> {
    faults.iter().map(|f| f.code.id().to_string()).collect()
}

fn paths(sources: &Sources) -> Vec<&str> {
    sources.files.iter().map(|s| s.path.as_str()).collect()
}

fn staged(dir: &TempDir, policy: &Policy) -> Sources {
    gate::staged_sources(dir.path(), policy).expect("staged sources")
}

fn worktree(dir: &TempDir, policy: &Policy) -> Sources {
    gate::worktree_sources(dir.path(), policy).expect("worktree sources")
}

/// Finding 1. `core.quotepath` prints a non-ASCII path as
/// `"model/Mod\303\250le.sysml"`. The NUL-separated listing gives the path
/// as it is, so the file is read and its fault reported.
#[test]
fn a_staged_path_that_git_quotes_is_read() {
    let d = TempDir::repo("quoted-path");
    d.write("scanml.toml", CONTENT_POLICY);
    d.write("model/Modèle.sysml", DEFINITION);
    d.git(&["add", "-A"]);
    assert!(
        d.git(&["ls-files"]).contains("\\303\\250"),
        "git quotes the path in the plain listing"
    );
    let policy = Policy::parse(CONTENT_POLICY).unwrap();
    let s = staged(&d, &policy);
    assert_eq!(paths(&s), vec!["model/Modèle.sysml"]);
    assert_eq!(ids(&gate::run(&s.files, &policy, &[])), vec!["R001"]);
    let (code, out) = d.scanml(&["check", "--staged", "--short"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("[R001]"), "{out}");
}

/// Finding 2. Every staged blob comes through one `git cat-file --batch`,
/// read by the byte length each response states. Three hundred files,
/// each with its own text, come back in order and whole.
#[test]
fn staged_sources_come_through_one_batch() {
    let d = TempDir::repo("batch");
    d.write("scanml.toml", CONTENT_POLICY);
    let mut expected = Vec::new();
    for i in 0..300 {
        let path = format!("model/f{i:03}.sysml");
        let text = format!("package P{i} {{ part p{i}; }}\n");
        d.write(&path, &text);
        expected.push((path, text));
    }
    d.git(&["add", "-A"]);
    let policy = Policy::parse(CONTENT_POLICY).unwrap();
    let s = staged(&d, &policy);
    assert!(s.faults.is_empty());
    let got: Vec<(String, String)> = s
        .files
        .iter()
        .map(|f| (f.path.clone(), f.text.clone()))
        .collect();
    assert_eq!(got, expected);
}

/// Finding 3. A `[dirs]` entry spelled `./model`, `model/` or with a
/// backslash names the same directory. The policy normalizes it at load,
/// so `under()` matches and the homes rule stays on.
#[test]
fn a_dirs_entry_in_another_spelling_matches() {
    let policy =
        Policy::parse("[dirs]\nlibrary = [\"./lib/\", \"kinds\\\\core\"]\ncontent = [\"model/\"]\nappend_only = [\"./model/d.sysml\"]\n")
            .unwrap();
    assert_eq!(policy.dirs.library, vec!["lib", "kinds/core"]);
    assert_eq!(policy.dirs.content, vec!["model"]);
    assert_eq!(policy.dirs.append_only, vec!["model/d.sysml"]);

    let d = TempDir::new("dot-slash");
    let text = "[dirs]\ncontent = [\"./model\"]\n";
    d.write("scanml.toml", text);
    d.write("model/m.sysml", DEFINITION);
    let policy = Policy::parse(text).unwrap();
    let s = worktree(&d, &policy);
    assert_eq!(paths(&s), vec!["model/m.sysml"]);
    assert_eq!(ids(&gate::run(&s.files, &policy, &[])), vec!["R001"]);
}

/// Finding 4. A `[dirs]` entry that names no directory is a configuration
/// fault in both modes, and the binary exits 2.
#[test]
fn a_dirs_entry_that_is_not_there_is_a_config_fault() {
    let d = TempDir::repo("missing-dir");
    let text = "[dirs]\ncontent = [\"modle\"]\n";
    d.write("scanml.toml", text);
    d.write("model/m.sysml", DEFINITION);
    d.git(&["add", "-A"]);
    let policy = Policy::parse(text).unwrap();
    for s in [worktree(&d, &policy), staged(&d, &policy)] {
        assert_eq!(ids(&s.faults), vec!["X002"]);
        assert!(s.faults[0].message.contains("\"modle\""), "{}", s.faults[0]);
        assert!(s.files.is_empty());
    }
    let (code, out) = d.scanml(&["check", "--short"]);
    assert_eq!(code, 2, "{out}");
    assert!(
        out.contains("[X002] directory \"modle\" under [dirs] does not exist"),
        "{out}"
    );
    let (code, out) = d.scanml(&["check", "--staged", "--short"]);
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("[X002]"), "{out}");

    // A directory in the working tree with nothing staged under it is not
    // a fault in staged mode.
    let text = "[dirs]\ncontent = [\"model\", \"drafts\"]\n";
    d.write("scanml.toml", text);
    std::fs::create_dir_all(d.path().join("drafts")).unwrap();
    let policy = Policy::parse(text).unwrap();
    assert!(staged(&d, &policy).faults.is_empty());
}

/// Finding 5. Under `--staged` the policy is the one in the index. The
/// disk copy stands in only when the index has none.
#[test]
fn the_staged_policy_comes_from_the_index() {
    let d = TempDir::repo("index-policy");
    d.write("scanml.toml", CONTENT_POLICY);
    d.write("model/m.sysml", "package M { part p; }\n");
    d.git(&["add", "-A"]);
    // The disk copy now demands typed usages. The index copy does not.
    d.write(
        "scanml.toml",
        "[dirs]\ncontent = [\"model\"]\n[content]\ntyped = true\n",
    );
    let (code, out) = d.scanml(&["check", "--short"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("[R003]"), "{out}");
    let (code, out) = d.scanml(&["check", "--staged", "--short"]);
    assert_eq!(code, 0, "{out}");

    // No policy in the index: the disk copy is read.
    d.git(&["update-index", "--force-remove", "scanml.toml"]);
    let (code, out) = d.scanml(&["check", "--staged", "--short"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("[R003]"), "{out}");
}

/// Finding 6. A file that is not UTF-8 is one `X001` for that file, with
/// the byte offset as a note, and the other files still run. A UTF-16
/// byte order mark gets a message that names the encoding. Both modes.
#[test]
fn a_file_that_is_not_utf8_is_one_fault_and_the_rest_run() {
    let d = TempDir::repo("encoding");
    d.write("scanml.toml", CONTENT_POLICY);
    d.write("model/a.sysml", DEFINITION);
    d.write_bytes("model/latin1.sysml", b"package L { part caf\xE9; }\n");
    let mut utf16 = vec![0xFF, 0xFE];
    for u in "package U { }".encode_utf16() {
        utf16.extend(u.to_le_bytes());
    }
    d.write_bytes("model/utf16.sysml", &utf16);
    d.git(&["add", "-A"]);
    let policy = Policy::parse(CONTENT_POLICY).unwrap();
    for s in [worktree(&d, &policy), staged(&d, &policy)] {
        assert_eq!(paths(&s), vec!["model/a.sysml"]);
        assert_eq!(ids(&s.faults), vec!["X001", "X001"]);
        let latin = &s.faults[0];
        assert_eq!(latin.path, "model/latin1.sysml");
        assert_eq!(latin.message, "file \"model/latin1.sysml\" is not UTF-8");
        assert_eq!(
            latin.notes[0].text,
            "the first byte outside UTF-8 is at offset 20"
        );
        let wide = &s.faults[1];
        assert_eq!(
            wide.message,
            "file \"model/utf16.sysml\" is UTF-16 LE, not UTF-8"
        );
        assert_eq!(ids(&gate::run(&s.files, &policy, &[])), vec!["R001"]);
    }
    let (code, out) = d.scanml(&["check", "--short"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("3 fault(s): 2 X001, 1 R001"), "{out}");
}

/// Finding 7. An index entry of mode 120000 is a symbolic link and is not
/// a source. In the working tree a link is skipped too, where the system
/// lets the test make one.
#[test]
fn a_symbolic_link_is_not_a_source() {
    let d = TempDir::repo("link");
    d.write("scanml.toml", CONTENT_POLICY);
    d.write("model/real.sysml", "package R { }\n");
    d.git(&["add", "-A"]);
    let out = Command::new("git")
        .args(["hash-object", "-w", "--stdin"])
        .current_dir(d.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            use std::io::Write;
            c.stdin.take().unwrap().write_all(b"real.sysml")?;
            c.wait_with_output()
        })
        .unwrap();
    let blob = String::from_utf8_lossy(&out.stdout).trim().to_string();
    d.git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("120000,{blob},model/link.sysml"),
    ]);
    assert!(d.git(&["ls-files", "-s"]).contains("120000"));
    let policy = Policy::parse(CONTENT_POLICY).unwrap();
    let s = staged(&d, &policy);
    assert_eq!(paths(&s), vec!["model/real.sysml"]);
    assert!(s.faults.is_empty());

    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file("real.sysml", d.path().join("model/wlink.sysml"));
    #[cfg(not(windows))]
    let made = std::os::unix::fs::symlink("real.sysml", d.path().join("model/wlink.sysml"));
    if made.is_ok() {
        let s = worktree(&d, &policy);
        assert_eq!(paths(&s), vec!["model/real.sysml"]);
    }
}

/// Finding 8. Inside a git repository the working tree run lists files
/// through git, so a file `.gitignore` excludes is not a source.
#[test]
fn an_ignored_file_in_the_working_tree_is_skipped() {
    let d = TempDir::repo("ignored");
    d.write("scanml.toml", CONTENT_POLICY);
    d.write(".gitignore", "model/scratch.sysml\n");
    d.write("model/m.sysml", "package M { }\n");
    d.write("model/scratch.sysml", DEFINITION);
    let policy = Policy::parse(CONTENT_POLICY).unwrap();
    let s = worktree(&d, &policy);
    assert_eq!(paths(&s), vec!["model/m.sysml"]);
    assert!(gate::run(&s.files, &policy, &[]).is_empty());
    let (code, out) = d.scanml(&["check", "--short"]);
    assert_eq!(code, 0, "{out}");
}

/// Finding 9. Outside a git repository the walk skips a junction or a
/// directory link and visits a directory once, so a loop ends and no file
/// is read twice.
#[test]
fn a_directory_loop_in_the_walk_is_skipped() {
    let d = TempDir::new("loop");
    d.write("scanml.toml", CONTENT_POLICY);
    d.write("model/m.sysml", "package M { }\n");
    #[cfg(windows)]
    let made = Command::new("cmd")
        .args(["/c", "mklink", "/J", "model\\loop", "model"])
        .current_dir(d.path())
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    #[cfg(not(windows))]
    let made = std::os::unix::fs::symlink("../model", d.path().join("model/loop")).is_ok();
    assert!(made, "the test makes a directory loop");
    let policy = Policy::parse(CONTENT_POLICY).unwrap();
    let s = worktree(&d, &policy);
    assert_eq!(paths(&s), vec!["model/m.sysml"]);
    assert!(gate::run(&s.files, &policy, &[]).is_empty());
}

/// Finding 10. A source over `[report] max_bytes` is one `X002` that names
/// the file and the limit, and is not parsed.
#[test]
fn a_source_over_max_bytes_is_a_config_fault() {
    assert_eq!(
        Policy::parse("").unwrap().report.max_bytes,
        16 * 1024 * 1024
    );
    let d = TempDir::repo("max-bytes");
    let text = "[dirs]\ncontent = [\"model\"]\n[report]\nmax_bytes = 64\n";
    d.write("scanml.toml", text);
    d.write("model/small.sysml", "package S { }\n");
    d.write(
        "model/big.sysml",
        &format!("package B {{ {} }}\n", "part def Bad; ".repeat(10)),
    );
    d.git(&["add", "-A"]);
    let policy = Policy::parse(text).unwrap();
    for s in [worktree(&d, &policy), staged(&d, &policy)] {
        assert_eq!(paths(&s), vec!["model/small.sysml"]);
        assert_eq!(ids(&s.faults), vec!["X002"]);
        assert_eq!(s.faults[0].code, Code::Config);
        assert_eq!(
            s.faults[0].message,
            "file \"model/big.sysml\" is 155 bytes, over the limit of 64 bytes"
        );
        assert!(gate::run(&s.files, &policy, &[]).is_empty());
    }
    let (code, out) = d.scanml(&["check", "--short"]);
    assert_eq!(code, 2, "{out}");
}
