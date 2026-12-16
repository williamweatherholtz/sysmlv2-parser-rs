# sysml

A SysML v2 textual-notation parser, name resolver and model gate, in Rust.

## What it does

- Parses every file of the official SysML v2 release corpus: 310 `.sysml` and 94 `.kerml` files at commit `15e8a465`. Packages, imports, aliases, comments, notes, definitions, usages, KerML classifiers and features, and every keyword statement. Expressions are consumed as balanced token runs, not parsed.
- Resolves every typing, specialization and import reference against the parsed files and the root package names of the standard libraries.
- Gates a repository under a policy: which directories hold library packages and which hold content, which usage kinds and statements content may use, whether metadata is allowed and with which exceptions, which connection definitions are approved edges and what their ends must be, and which files are append-only.

## Correctness

Three layers, each with its own evidence:

| Layer | Claim | Evidence |
|---|---|---|
| Verified kernel (`verified/`) | The bracket matcher returns the first position where nesting depth returns to zero, and always stops. The token cursor never passes the last token. The text position advances by one character and keeps line and column consistent. | Verus proves every `ensures`. `cargo verus verify -p sysml-verified`. |
| Parser | No panic and no infinite loop on any input. | Clippy denies indexing, slicing, unchecked arithmetic, `unwrap`, `expect` and `panic`. A progress guard refuses a body member that consumes no token. `tests/robustness.rs` runs random bytes, token soups and mutated models. |
| Grammar | Accepts the language. | `tests/corpus.rs` parses the whole release corpus. |

The parser is not proved against the SysML v2 grammar. The verified kernel is small on purpose: the proof covers the scanning primitives the parser's bounds and termination rest on, not the grammar.

## Install

Download the binary for your platform from the [releases page](https://github.com/williamweatherholtz/sysmlv2-parser-rs/releases) and put `sysml` on your PATH. `SHA256SUMS` beside the assets checks the download. Or build from source:

```
cargo install --path .
```

## Use

```
sysml parse model/decisions.sysml
sysml check                      # reads sysml.policy.toml at the repository root
sysml check --staged             # reads the git index, for a pre-commit hook
```

Faults print as `path:line:col: message` and the exit code is 1.

## Policy

```toml
[dirs]
library = ["library"]
content = ["model"]
append_only = ["model/decisions.sysml"]

[library]
metadata = false
metadata_exceptions = []
connections_approved = true

[content]
usages = ["part", "attribute", "connection", ""]
statements = ["satisfy"]
metadata = false
metadata_exceptions = []

[connections]
untyped = false
typed_by_approved = true

[[connection]]
type = "Governance::Supersedes"
from = "Governance::Decision"
to = "Governance::Decision"
```

Every list is an allow-list. An empty list permits everything of its sort. A connection end must be typed by the named definition or one that specializes it. `*` accepts any end.

## Release

Bump `version` in `Cargo.toml`, add a `## x.y.z` section to `CHANGELOG.md`, commit, then push a tag `vx.y.z`. The release workflow runs every check, refuses a tag that disagrees with the crate version, builds Linux, Windows and macOS binaries, and publishes them with checksums and the changelog section as notes.

## Develop

```
sh scripts/corpus.sh                 # fetch the corpus into target/corpus
cargo clippy --all-targets           # lints are errors
cargo test --release
cargo verus verify -p sysml-verified # needs the verus release on PATH and rust 1.100.1
```

## Limits

- Expression text is not checked. A value or a constraint body is consumed as a balanced token run.
- A redefinition or subsetting reference is not resolved on purpose. When the parent is in scope the reference is right by construction. When it is not, no check can say more.
- A feature path such as `car.engine.port` resolves segment by segment through owned members, the element's type and what that type specializes. Every connector end must resolve.
