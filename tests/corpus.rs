#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unreadable_literal,
    clippy::missing_panics_doc
)]

//! Every file of the official `SysML` v2 release corpus parses. Run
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
            if p.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|x| x == ext) {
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
        // The recovering parse agrees: no fault, and the same tree.
        let (model, faults) = scanml::parse_file_all(&rel, &text);
        for e in faults {
            failures.push(format!("{rel}: recovering parse: {e}"));
        }
        if let Ok(m) = scanml::parse_file(&rel, &text) {
            if m.roots.len() != model.roots.len() {
                failures.push(format!("{rel}: recovering parse gives another tree"));
            }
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

/// Parse every `.sysml` and `.kerml` file under `dirs` into one model set.
fn models_under(dir: &Path, dirs: &[PathBuf]) -> Vec<scanml::ast::Model> {
    let mut files = Vec::new();
    for d in dirs {
        collect(d, "sysml", &mut files);
        collect(d, "kerml", &mut files);
    }
    files.sort();
    files
        .iter()
        .map(|f| {
            let text = std::fs::read_to_string(f).unwrap_or_default();
            let rel = f
                .strip_prefix(dir)
                .unwrap_or(f)
                .to_string_lossy()
                .replace('\\', "/");
            scanml::parse_file(&rel, &text).expect("the parse test covers syntax")
        })
        .collect()
}

/// The units the corpus resolves in: the library on its own, each example
/// folder with the library, and the training and validation sets, each as
/// one project with the library. Every typing, specialization, import and
/// connector end resolves to a declared element.
#[test]
fn every_reference_of_the_release_corpus_resolves() {
    let dir = corpus_dir();
    let lib = dir.join("sysml.library");
    assert!(lib.is_dir(), "corpus not found at {}", dir.display());
    let library = models_under(&dir, &[lib]);
    let mut units: Vec<Vec<PathBuf>> = vec![vec![]];
    for group in ["sysml/src/examples", "kerml/src/examples"] {
        let Ok(entries) = std::fs::read_dir(dir.join(group)) else {
            continue;
        };
        for e in entries.flatten() {
            if e.path().is_dir() {
                units.push(vec![e.path()]);
            }
        }
    }
    units.push(vec![dir.join("sysml/src/training")]);
    units.push(vec![dir.join("sysml/src/validation")]);
    assert!(units.len() > 20, "the corpus layout changed");
    let mut failures = Vec::new();
    let mut ambiguous: Vec<String> = Vec::new();
    for unit in &units {
        let mut models = library.clone();
        models.extend(models_under(&dir, unit));
        for u in scanml::resolve::check_with_redefinitions(&models, models.len()) {
            if u.code == scanml::Code::AmbiguousName {
                ambiguous.push(u.to_string());
            } else {
                failures.push(u.to_string());
            }
        }
    }
    // The official examples reach a name through two imports from two
    // elements in three places, and rely on the first import. The set is
    // exact, so `[names] one_import_target` stays a policy choice and not
    // a reference rule.
    const AMBIGUOUS_IN_CORPUS: &[&str] = &[
        "kerml/src/examples/Simple Tests/Imports.kerml:35:14",
        "kerml/src/examples/Simple Tests/Imports.kerml:44:14",
        "sysml/src/validation/13-Model Containment/13a-Model Containment.sysml:21:28",
    ];
    let mut places: Vec<String> = ambiguous
        .iter()
        .map(|a| a.split(": [N007]").next().unwrap_or(a).to_string())
        .collect();
    places.sort();
    places.dedup();
    assert_eq!(
        places, AMBIGUOUS_IN_CORPUS,
        "ambiguous imports in the corpus changed"
    );
    // Redefinition and subsetting targets the resolver does not reach yet.
    // The set is exact: a new miss fails, and a stale entry fails too.
    const KNOWN_GAPS: &[&str] = &[
        // KerML `featured by` crossing: `Product_Account1 subsets Product_Account`
        // names a member of a sibling nested feature.
        "kerml/src/examples/Association Examples/ProductSelection_N_ary.kerml:93:45",
        "kerml/src/examples/Association Examples/ProductSelection_N_ary.kerml:101:42",
        "kerml/src/examples/Association Examples/ProductSelection_N_ary.kerml:109:42",
        // KerML diamond: `C specializes A, B`, `feature subsets f { feature
        // redefines g; }` where `g` is a member of B's redefinition of A's f.
        // The lookup of `f` from C takes A's f, which has no g.
        "kerml/src/examples/Simple Tests/Redefinition.kerml:15:28",
        // KerML semantic metadata whose `baseType` is a conditional
        // expression: `if ... ? SS meta Type else CC meta Class`.
        "kerml/src/examples/Simple Tests/MetadataTest.kerml:54:21",
        // Kernel library: `subsets transferSource.sourceOutput` through an
        // end feature that `references` another end.
        "sysml.library/Kernel Libraries/Kernel Semantic Library/Transfers.kerml:107:81",
        "sysml.library/Kernel Libraries/Kernel Semantic Library/Transfers.kerml:117:81",
    ];
    failures.sort();
    failures.dedup();
    let unexpected: Vec<&String> = failures
        .iter()
        .filter(|f| !KNOWN_GAPS.iter().any(|g| f.starts_with(g)))
        .collect();
    let stale: Vec<&&str> = KNOWN_GAPS
        .iter()
        .filter(|g| !failures.iter().any(|f| f.starts_with(*g)))
        .collect();
    assert!(
        unexpected.is_empty() && stale.is_empty(),
        "{} unexpected unresolved references:\n{}\n{} stale known gaps:\n{}",
        unexpected.len(),
        unexpected
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        stale.len(),
        stale.iter().map(|s| **s).collect::<Vec<_>>().join("\n")
    );
}
