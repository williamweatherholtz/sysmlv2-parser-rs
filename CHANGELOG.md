# Changelog

## 0.1.0

First release.

- Parser for the SysML v2 textual notation. Every file of the official release corpus at commit 15e8a465 parses: 310 `.sysml` and 94 `.kerml`.
- Name resolver across files, with `::*` and `::**` imports, aliases and the standard library root names.
- Gate under a policy file: library and content directories, allowed usage kinds and statements, metadata exceptions, approved connections with end types, append-only files.
- Verified kernel: Verus proves the bracket matcher, the token cursor and the text position.
- Strict lints: no indexing, no unchecked arithmetic, no `unwrap`, no `panic`.
- `sysml parse`, `sysml check [--staged]`, `sysml version`.
