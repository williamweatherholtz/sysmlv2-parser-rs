# scanml

Parse, resolve and gate SysML v2 models kept as text in git.

`scanml` reads `.sysml` and `.kerml` files, resolves every name across them, and refuses a commit that breaks the rules a repository declares in `scanml.toml`. It parses every file of the official SysML v2 release corpus. Its scanning kernel is proved with Verus.

## Install

Download the archive for your platform from the [releases page](https://github.com/williamweatherholtz/sysmlv2-parser-rs/releases), check it against `SHA256SUMS`, and put `scanml` on your PATH. Or build from source with a stable Rust toolchain:

```sh
cargo install --path .
```

## Quick start

```sh
scanml parse model/vehicle.sysml      # print the element tree of one file
scanml check                          # check the repository under scanml.toml
scanml check --staged                 # check the git index, for a pre-commit hook
scanml version
```

A pre-commit hook is two lines:

```sh
#!/bin/sh
exec scanml check --staged
```

Faults print as `path:line:col: message`. The exit code is 1 on a fault, 2 on a bad invocation.

## What `check` enforces

Always:

- Every file parses.
- Every typing, specialization and import reference names an element of the model or a standard library package.
- Every end of a connection, interface, allocation, binding, flow or succession names a feature. A path such as `car.engine.port` resolves segment by segment through owned members, the element's type, and what that type specializes.
- Two root packages never share a name.

Under the policy file, see below.

Never:

- Expression text. A value or a constraint body is consumed as a balanced token run.
- Redefinition and subsetting references. When the parent is in scope the reference is right by construction. When it is not, no check can say more.

## Policy: `scanml.toml`

The policy says what a repository allows of the SysML v2 standard. `scanml check` reads it from the repository root, or from `--policy <file>`. Every list is an allow-list. An empty or absent list permits everything of its sort. An unknown key is an error.

### `[dirs]`

| Key | Meaning |
|---|---|
| `library` | Directories whose files hold `library package` only. Definitions live here. |
| `content` | Directories whose files hold plain `package` only, and no definition. Usages live here. |
| `append_only` | Files whose staged diff may add lines only. The closing brace may move. |

### `[library]`

| Key | Default | Meaning |
|---|---|---|
| `metadata` | `false` | Whether `metadata def` is allowed. |
| `metadata_exceptions` | `[]` | Qualified names of metadata definitions allowed when `metadata` is false. |
| `connections_approved` | `true` | Every `connection def`, `interface def` and `allocation def` must appear in a `[[connection]]` table. |

### `[content]`

| Key | Default | Meaning |
|---|---|---|
| `usages` | `[]` | Usage kind words content may hold, such as `"part"` or `"requirement"`. `""` stands for an inferred usage such as an enum value. |
| `statements` | `[]` | Keyword statements content may hold, such as `"satisfy"` or `"allocate"`. |
| `metadata` | `false` | Whether `@X`, `#X` and `metadata` usages are allowed. |
| `metadata_exceptions` | `[]` | Metadata definitions allowed when `metadata` is false. |

### `[connections]`

| Key | Default | Meaning |
|---|---|---|
| `untyped` | `false` | Whether a bare `connect a to b` is allowed. |
| `typed_by_approved` | `true` | A `connection` usage in content must be typed by an approved connection, or by a definition that specializes one. |

### `[[connection]]`

One table per approved edge.

| Key | Default | Meaning |
|---|---|---|
| `type` | required | Qualified name of the connection definition. |
| `from` | `"*"` | The definition the first end must be typed by, or one it specializes. `*` accepts any. |
| `to` | `"*"` | Same for the second end. |

### Worked example

Library:

```sysml
library package Governance {
    occurrence def Decision;
    part def Rationale;
    connection def Supersedes { end newer : Decision; end older : Decision; }
    connection def Justifies { end rationale : Rationale; end subject : Occurrences::Occurrence; }
}
```

Policy:

```toml
[dirs]
library = ["library"]
content = ["model"]
append_only = ["model/decisions.sysml"]

[content]
usages = ["occurrence", "part", "connection"]
statements = []

[[connection]]
type = "Governance::Supersedes"
from = "Governance::Decision"
to = "Governance::Decision"

[[connection]]
type = "Governance::Justifies"
from = "Governance::Rationale"
```

Content that passes:

```sysml
package Decisions {
    import Governance::*;
    occurrence d1 : Decision;
    occurrence d2 : Decision;
    part why : Rationale;
    connection s : Supersedes connect d2 to d1;
    connection j : Justifies connect why to d2;
}
```

Content that fails, and why:

```sysml
package Decisions {
    import Governance::*;
    part def Rogue;                    // a definition in a content directory
    part a : Rogue;
    connect a to d1;                   // untyped connect
    connection s : Supersedes connect a to d1;   // end a is not a Governance::Decision
    @Approval;                         // metadata, no exception listed
    action go;                         // "action" is not in content.usages
}
```

## Correctness

| Layer | Claim | Evidence |
|---|---|---|
| Verified kernel, `verified/` | The bracket matcher returns the first index where nesting depth returns to zero, and always stops. The token cursor never passes the last token. The text position advances one character and keeps line and column consistent. | Verus proves every `ensures`: `cargo verus verify -p scanml-verified`. CI runs it. |
| Parser | No panic and no infinite loop on any input. | Clippy denies indexing, slicing, unchecked arithmetic, `unwrap`, `expect` and `panic`. A progress guard refuses a body member that consumes no token. `tests/robustness.rs` runs random bytes, token soups, mutated models and deep nesting. |
| Grammar | Accepts the language. | `tests/corpus.rs` parses every file of the release corpus at commit `15e8a465`: 310 `.sysml`, 94 `.kerml`. |

The grammar itself is not proved. The verified kernel covers the scanning primitives the parser's bounds and termination rest on.

## Develop

```sh
sh scripts/corpus.sh                   # fetch the corpus into target/corpus
cargo fmt --all --check
cargo clippy --all-targets             # the deny set is in Cargo.toml [lints]
cargo test --release
cargo verus verify -p scanml-verified  # needs the Verus release on PATH and rust 1.100.1
```

CI runs all five on Linux, Windows and macOS.

## Release

Bump `version` in `Cargo.toml`, add a `## x.y.z` section to `CHANGELOG.md`, commit, push a tag `vx.y.z`. The release workflow runs every check, refuses a tag that disagrees with the crate version, builds Linux, Windows and macOS binaries, and publishes them with `SHA256SUMS` and the changelog section as notes.

## License

MIT.
