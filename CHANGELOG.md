# Changelog

## 0.1.0

First release.

- Parser for the SysML v2 textual notation. Every file of the official release corpus at commit 15e8a465 parses: 310 `.sysml` and 94 `.kerml`.
- Name resolver across files, with `::*` and `::**` imports, aliases and the standard library root names.
- Gate under a policy file: library and content directories, allowed usage kinds and statements, metadata exceptions, approved connections with end types, append-only files.
- Verified kernel: Verus proves the bracket matcher, the token cursor and the text position.
- Strict lints: no indexing, no unchecked arithmetic, no `unwrap`, no `panic`.
- Feature paths such as `car.engine.port` resolve through types and inheritance. Every end of a connection, interface, allocation, binding, flow or succession must resolve.
- `scanml parse`, `scanml check [--staged]`, `scanml version`.
