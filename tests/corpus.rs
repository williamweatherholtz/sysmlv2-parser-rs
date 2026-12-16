#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unreadable_literal,
    clippy::missing_panics_doc
)]

//! Every file of the official SysML v2 release corpus parses. Run
//! `scripts/corpus.sh` first, or point `SYSML_CORPUS` at a checkout.

use std::path::{Path, PathBuf};

const SYSML_FILES: usize = 310;
const KERML_FILES: usize = 94;

fn corpus_dir() -> PathBuf {
    if let Ok(d) = std::env::var("SYSML_CORPUS") {
        return PathBuf::from(d);
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("corpus")
}

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().map(|n| n == ".git").unwrap_or(false) {
                continue;
            }
            collect(&p, ext, out);
        } else if p.extension().map(|x| x == ext).unwrap_or(false) {
            out.push(p);
        }
    }
}

fn parse_all(ext: &str, expected: usize) {
    let dir = corpus_dir();
    assert!(
        dir.join("sysml.library").is_dir(),
        "corpus not found at {}. Run scripts/corpus.sh or set SYSML_CORPUS.",
        dir.display()
    );
    let mut files = Vec::new();
    collect(&dir, ext, &mut files);
    files.sort();
    assert_eq!(
        files.len(),
        expected,
        "{ext} file count changed, update the pinned commit and the count"
    );
    let mut failures = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        let rel = f
            .strip_prefix(&dir)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        if let Err(e) = scanml::parse_file(&rel, &text) {
            failures.push(format!("{rel}:{e}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} {ext} files failed:\n{}",
        failures.len(),
        files.len(),
        failures.join("\n")
    );
}

#[test]
fn every_sysml_file_of_the_release_corpus_parses() {
    parse_all("sysml", SYSML_FILES);
}

#[test]
fn every_kerml_file_of_the_release_corpus_parses() {
    parse_all("kerml", KERML_FILES);
}
