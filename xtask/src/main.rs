//! Release steps of scanml, run as `cargo xtask <step>`.
//!
//! The workflows under `.github/workflows` call these steps. Each step does one thing,
//! stops at the first fault, and names the fault with the value it saw.
//!
//! - `version <tag>`: the tag must equal the crate version in `Cargo.toml`.
//! - `package <tag> <target>`: build the release binary for the target, put it beside
//!   `README.md` and `LICENSE` in one archive, and write its SHA-256 beside the archive.
//! - `notes <tag>`: print the changelog section of the tag.

use sha2::{Digest, Sha256};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// A fault of one step. The message names the step, the value and the cause.
#[derive(Debug)]
enum Fault {
    Usage(&'static str),
    Version {
        tag: String,
        crate_version: String,
    },
    NoVersionLine,
    Command {
        what: String,
        status: String,
    },
    Io {
        path: PathBuf,
        cause: std::io::Error,
    },
    NoNotes {
        version: String,
    },
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::Usage(text) => write!(f, "usage: cargo xtask {text}"),
            Fault::Version { tag, crate_version } => {
                write!(
                    f,
                    "tag {tag} does not match Cargo.toml version {crate_version}"
                )
            }
            Fault::NoVersionLine => write!(f, "Cargo.toml holds no `version = \"...\"` line"),
            Fault::Command { what, status } => write!(f, "{what} failed: {status}"),
            Fault::Io { path, cause } => write!(f, "{}: {cause}", path.display()),
            Fault::NoNotes { version } => {
                write!(f, "CHANGELOG.md holds no section `## [{version}]`")
            }
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(fault) => {
            eprintln!("xtask: {fault}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), Fault> {
    let strs: Vec<&str> = args.iter().map(String::as_str).collect();
    match strs.as_slice() {
        ["version", tag] => version(tag),
        ["package", tag, target] => package(tag, target),
        ["notes", tag] => notes(tag),
        _ => Err(Fault::Usage(
            "version <tag> | package <tag> <target> | notes <tag>",
        )),
    }
}

/// The directory that holds the workspace `Cargo.toml`.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn read(path: &Path) -> Result<String, Fault> {
    fs::read_to_string(path).map_err(|cause| Fault::Io {
        path: path.to_path_buf(),
        cause,
    })
}

fn crate_version() -> Result<String, Fault> {
    let manifest = read(&root().join("Cargo.toml"))?;
    manifest
        .lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .map(str::to_owned)
        .ok_or(Fault::NoVersionLine)
}

fn version(tag: &str) -> Result<(), Fault> {
    let crate_version = crate_version()?;
    if tag.strip_prefix('v') == Some(crate_version.as_str()) {
        println!("{crate_version}");
        Ok(())
    } else {
        Err(Fault::Version {
            tag: tag.to_owned(),
            crate_version,
        })
    }
}

fn status(what: &str, command: &mut Command) -> Result<(), Fault> {
    let status = command.status().map_err(|cause| Fault::Command {
        what: what.to_owned(),
        status: cause.to_string(),
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(Fault::Command {
            what: what.to_owned(),
            status: status.to_string(),
        })
    }
}

fn package(tag: &str, target: &str) -> Result<(), Fault> {
    let root = root();
    status(
        "cargo build",
        Command::new(env!("CARGO")).current_dir(&root).args([
            "build",
            "--release",
            "--locked",
            "--package",
            "scanml",
            "--target",
            target,
        ]),
    )?;
    let windows = target.contains("windows");
    let bin = if windows { "scanml.exe" } else { "scanml" };
    let name = format!("scanml-{tag}-{target}");
    let dir = root.join(&name);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|cause| Fault::Io {
            path: dir.clone(),
            cause,
        })?;
    }
    fs::create_dir(&dir).map_err(|cause| Fault::Io {
        path: dir.clone(),
        cause,
    })?;
    let built = root.join("target").join(target).join("release").join(bin);
    for (from, to) in [
        (built, dir.join(bin)),
        (root.join("README.md"), dir.join("README.md")),
        (root.join("LICENSE"), dir.join("LICENSE")),
    ] {
        fs::copy(&from, &to).map_err(|cause| Fault::Io { path: from, cause })?;
    }
    // Windows ships bsdtar in System32, which writes a zip through `-a`. The tar first on a
    // shell PATH may be GNU tar from Git, which cannot. Other targets use the tar on PATH.
    let archive = if windows {
        format!("{name}.zip")
    } else {
        format!("{name}.tar.gz")
    };
    let mut tar = if windows {
        let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_owned());
        Command::new(format!("{system_root}\\System32\\tar.exe"))
    } else {
        Command::new("tar")
    };
    tar.current_dir(&root);
    if windows {
        tar.args(["-a", "-cf", &archive, &name]);
    } else {
        tar.args(["-czf", &archive, &name]);
    }
    status("tar", &mut tar)?;
    let path = root.join(&archive);
    let bytes = fs::read(&path).map_err(|cause| Fault::Io {
        path: path.clone(),
        cause,
    })?;
    let digest = Sha256::digest(&bytes);
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let sum_path = root.join(format!("{archive}.sha256"));
    fs::write(&sum_path, format!("{hex}  {archive}\n")).map_err(|cause| Fault::Io {
        path: sum_path,
        cause,
    })?;
    println!("{hex}  {archive}");
    Ok(())
}

fn notes(tag: &str) -> Result<(), Fault> {
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let changelog = read(&root().join("CHANGELOG.md"))?;
    let head = format!("## [{version}]");
    let mut body = String::new();
    let mut inside = false;
    for line in changelog.lines() {
        if line.starts_with(&head) {
            inside = true;
            continue;
        }
        if inside && line.starts_with("## ") {
            break;
        }
        if inside {
            body.push_str(line);
            body.push('\n');
        }
    }
    if body.trim().is_empty() {
        return Err(Fault::NoNotes {
            version: version.to_owned(),
        });
    }
    print!("{}", body.trim_matches('\n'));
    println!();
    Ok(())
}
