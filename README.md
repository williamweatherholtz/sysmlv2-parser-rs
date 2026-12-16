# sysml

A SysML v2 textual-notation parser, name resolver and model gate, in Rust with no dependencies.

## What it does

- Parses packages, library packages, imports, aliases, comments, definitions, usages and the keyword-led relationship statements. Expressions are consumed as balanced token runs, not parsed.
- Resolves every typing, specialization and import reference against the parsed files and the root package names of the SysML v2 standard libraries.
- Gates a repository: a library directory holds library packages only, a content directory holds packages and no definition, an append-only file gains lines only.

## Use

```
cargo install --path .
sysml parse model/decisions.sysml
sysml check --library library --content model --append-only model/decisions.sysml
sysml check --staged --library library --content model --append-only model/decisions.sysml
```

`check` reads the working tree. `--staged` reads the git index instead, for a pre-commit hook. Faults print as `path:line:col: message` and the exit code is 1.

## Limits

- Expressions inside a value or a constraint body are not checked.
- A redefinition or subsetting reference is not resolved, because its target may be inherited.
- Feature paths such as `a.b.c` in a connector are not resolved.
