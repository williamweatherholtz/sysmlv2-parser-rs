# Changelog

Every notable change to scanml is recorded here. The form is [Keep a Changelog 1.1](https://keepachangelog.com/en/1.1.0/). Versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.6.2] - 2026-12-23

- Release engineering. The release builds Linux and Windows only. The macOS runner stayed queued past the job limit on 0.6.0 and 0.6.1, and each release run then reported a failure. macOS users build from source, the README gives the command.

## [0.6.1] - 2026-12-23

- Release engineering. The release steps are a Rust crate, `xtask`: `cargo xtask version <tag>` refuses a tag that disagrees with `Cargo.toml`, `cargo xtask package <tag> <target>` builds, packs and writes a `.sha256` beside the archive, `cargo xtask notes <tag>` prints the changelog section. The workflows run shell commands and these steps only. No JavaScript action runs, so no Node.js runtime sits in the chain. The build provenance attestation is gone with the action that wrote it. The checksum pin in a consumer workflow is the proof of what a release holds.

## [0.6.0] - 2026-12-22

- `[names] one_import_target`, code `N007`: a plain name that two wildcard imports of one scope bring from two elements is a fault at the reference, with a note at each declaration. Off by default: the official examples rely on the first import in three places, `tests/corpus.rs` lists them. `scanml resolve` always reports it. The pilot resolves it to the first import and says nothing, and the swap of the two imports makes the name mean the other element, probes `amb3` and `amb4` of 2026-12-22. A qualified name, an owned member of the same name, or two imports of one element pass.
- `N008`: a name or short name declared twice among the typed members of one namespace is a fault at the second declaration, with a note at the first. The pilot warns, `Duplicate of other owned member name`, probe `id2` of 2026-12-21. A member without a type is a shorthand for an earlier one and does not count.

## [0.5.0] - 2026-12-19

- `[expressions] quantity_kinds`, code `R017`: a value carries the quantity kind of its type, and both sides of `+`, `-` and a comparison carry one kind, read from the library's unit and `mRef` types. The pilot passes `attribute m : MassValue = 5[s]` and `5[kg] + 2[s]`, probe `u1.sysml` on 2026-12-19. `*` and `/` pass as unknown. Rationale: `docs/rationale/scanml.md`, branch W4.

## [0.4.0] - 2026-12-19

- Four gaps found in a sweep of fifteen more public models, each proved against the pilot and repeated in `tests/reference.rs`. A bare `connect a to b { }` is a scope of its own, and its ends are `source` and `target` from the library's binary connection, so `flow source.x to target.y` in its body resolves. A chain segment that is a qualified name, `p.p::d`, resolves from the scope of the element before it. A metadata body redefines by qualified name: `ref VerificationMethod::kind = (...)`. `action send;` is an unnamed send node with an empty body, not a keyword used as a name.
- A bare `connect` is governed by `[connections] untyped` alone. Before, `untyped = true` still needed `connect` in `[content] statements`, two switches for one thing. Test `a_connect_is_governed_by_connections_and_not_by_the_statement_list`.
- A `require constraint` or `assume constraint` in a requirement body is the form `requirement_constraint` asks for, not a usage kind, so a `usages` list without `constraint` passes it. A plain constraint usage is still a usage kind. Test `a_require_constraint_is_the_requirement_form_and_not_a_usage_kind`.
- Every policy help names a key the policy file accepts. Five rules named keys that do not exist: `content.owned`, `content.library_imports`, `content.requirements_constrained`, `content.literals_need_units`, `dirs.root_names`. The approved-connection help said `def =` where the key is `type =`. Test `every_rule_names_a_key_the_policy_file_accepts`.
- README documents `--no-stdlib`, `--no-redefinitions`, `--root` and `--policy`.
- `scripts/matrix/policy.py` and `scripts/matrix/cli.py`: black-box matrices over the installed binary, every policy key on and off, every flag, exit code, `[report]` value, `--staged` with append-only, and every `explain` code.

## [0.3.0] - 2026-12-19

- Release engineering. Every public enum and every public struct of the library is `#[non_exhaustive]`, so a new variant or field is not a breaking change. `Code::id` returns `&'static str`. `lexer::LexError` implements `Display` and `Error`. `gate::staged_sources`, `worktree_sources`, `sources_under`, `Policy::load`, `Policy::parse`, `stdlib::load` and `load_all` return `Box<Diagnostic>` with code `X001` or `X002`, where they returned a `String`. `with_stack` takes a closure that may borrow, on a scoped thread, and runs it on the calling thread when the operating system refuses the thread. `gate::Source` is `Debug` and `Clone`, `Resolver` is `Debug`. Both crates set `publish = false` and `rust-version = "1.94"`, `rust-toolchain.toml` pins 1.99.0, the license is `MIT AND EPL-2.0` for the embedded standard library. Every GitHub action is pinned to a commit, the release workflow attests build provenance, and the README installs by one checked command per platform.

- Staged sources come from `git ls-files -s -z`, NUL-separated with the mode of each entry. A path git quotes under `core.quotepath`, such as `model/Modèle.sysml`, was skipped in silence and `check --staged` printed `ok` where the working tree run reported faults. Test `a_staged_path_that_git_quotes_is_read`.
- Staged blobs come through one `git cat-file --batch`, read by the byte length each response states, where before one `git show` ran per file. 1500 staged files took 64 s and take 0.3 s. Test `staged_sources_come_through_one_batch`.
- A `[dirs]` entry is normalized at policy load: `\` to `/`, no leading `./`, no trailing `/`. An entry spelled `./model` was scanned but never matched, so the homes rule was off in silence. Test `a_dirs_entry_in_another_spelling_matches`.
- A `[dirs]` entry that names no directory is `X002`, exit 2. In the working tree the directory must exist. Under `--staged` the index must hold a file under it, or the working tree the directory. Before, both modes printed `ok: 0 files`. Test `a_dirs_entry_that_is_not_there_is_a_config_fault`.
- Under `--staged` the policy is read from the index, so the gate judges the commit by the policy the commit carries. The disk copy stands in when the index has no `scanml.toml`. Test `the_staged_policy_comes_from_the_index`.
- Both modes read bytes. A file that is not UTF-8 is one `X001` for that file, `file "model/x.sysml" is not UTF-8`, with the offset of the first bad byte as a note, and the other files still run. A UTF-16 byte order mark names its encoding: `is UTF-16 LE, not UTF-8`. Before, the working tree run ended whole at the operating system's text and the staged run read the file lossy and passed it. Test `a_file_that_is_not_utf8_is_one_fault_and_the_rest_run`.
- A symbolic link is not a source: an index entry of mode 120000 under `--staged`, a link by `symlink_metadata` in the working tree. Test `a_symbolic_link_is_not_a_source`.
- Inside a git repository the working tree run lists files with `git ls-files -z --cached --others --exclude-standard`, so a file `.gitignore` excludes is not checked. Outside one the walk reads the directories. Test `an_ignored_file_in_the_working_tree_is_skipped`.
- The walk skips a junction or a directory link and visits a directory once by its canonical path, so a loop under a content directory no longer yields `R002` on `loop/loop/...`. Test `a_directory_loop_in_the_walk_is_skipped`.
- `[report] max_bytes`, default 16 MiB: a source over it is one `X002` that names the file and the limit, and is not parsed. Test `a_source_over_max_bytes_is_a_config_fault`.
- `gate::staged_sources` and `gate::worktree_sources` take the policy and return `Sources`: the files that read and the faults of those that did not. `gate::sources_under` returns the same. `Source::from_bytes` is the one place bytes become text. `gate::staged_text` reads one file from the index. `Dirs::all` lists the directories to scan. `policy::normal_path` is the entry form.

- Visibility, KerML 7.2.5.2 and 8.2.3.5.3. A private member is visible inside its namespace only, a protected one inside it and to what inherits from it, a public one everywhere. A qualified name from outside, a `*` or `**` import and inheritance reach the public members, `import all` reaches every member. Before, every member resolved from everywhere. A hidden member is `N002 "P" has no visible member "Secret"`, a plain name or an import that a visibility word hides keeps its message, and each carries a note at the declaration, `declared private here`. The release corpus and seventeen community repositories give no new fault.
- Resolve order is owned, inherited, imported, the pilot's `KerMLScope` order. KerML 7.3.2.1: an inherited membership hides an imported one of the same name. Before, an import hid an inherited member.
- `import P::**` brings `P` itself, then its members at every depth, KerML 7.2.5.4. Before, `P::X` after that import was `N001 namespace "P" is not defined`. In the SysML-v2-Models community set four `N003` faults under such imports go away.
- The inherited members of a scope sit in one table per scope, built once and shared along a specialization chain that adds nothing. A lookup no longer walks and memoizes every base below the scope, which stored n squared entries for a chain of n. Measured in release on a chain of ten thousand `part p_i :> p_{i-1}`: 32.4 s before, 0.24 s and 36 MiB after. Five thousand: 7.1 s before, 0.14 s after. A cycle cut now leaves only the frames inside the cycle out of the memo, where before it left out every frame above the cut too. The scopes an import target names are memoized per import. A chain of two thousand `import Q::*` re-exports takes 2.3 s where it took 6.1 s, and its memory stays at 400 MiB: the memo holds one miss per imported package per name, which a re-export chain makes n squared.
- `Resolver<'m>` borrows the models it is built from. A scope id cannot outlive them.

- Grammar, a panel critique of 2026-12-18 against the pilot grammar at commit `5db2c01`, each rule with a test in `tests/reference.rs` that names its grammar line:
- `=>` and `crosses` are a cross subsetting, SysML.xtext 419 and KerML.xtext 619. `part x => a.b;` parses, the target carries the new `RefRole::Crossing`, and the resolver checks it as it checks a subsetting target. Before, `=>` was `S001`.
- A KerML invariant takes `true` or `false` after `inv`, KerML.xtext 981. The word is kept as a prefix.
- Prefix metadata stands before `package` and after `library`, SysML.xtext 181 to 189: `#M package Q;`, `library #P::M package L;`.
- An alias may have no name, SysML.xtext 234: `alias for A;`.
- A dependency takes a name before `from`, SysML.xtext 55: in `dependency d from a to b;` the name is `d`, and it resolves. Before, `d` was a target.
- A tail word belongs to the kind whose grammar rule has it. `connect` opens the tail of a connection or an interface, `allocate` of an allocation, `bind` of a binding, `of`, `from` and `to` of a flow or a message, `first` and `then` of a succession, `first`, `accept`, `if`, `do` and `then` of a transition, the action shorthands of an action, `parallel` of a state, `by` of a satisfied requirement, `about` of a metadata usage, `from`, `to` and `(` of a KerML connector. Any other word after a usage is `S001`. Before, `part x : A then y;`, `attribute x : A via y;` and `part x : A = 1 = 2;` parsed.
- A SysML definition takes `:>` or `specializes` only, SysML.xtext 506: `part def A : B;`, `part def C [2];`, `part def C redefines A;` and `part def C = 1;` are `S001`. A KerML classifier keeps its multiplicity, KerML.xtext 467.
- `typed by` and `specializes` on a usage are KerML, SysML.xtext 395 and 407. A `.sysml` file reports them as `S001` with the SysML word as help. A `.kerml` file keeps them.
- A package takes no prefix word, SysML.xtext 181: `abstract package P;` is `S002`.
- A multiplicity comes before `ordered` and `nonunique`, SysML.xtext 370: `part x : A ordered [2];` is `S001`.
- One classification operator and one `..` per expression level, KerMLExpressions.xtext 167 and 245: `a istype A istype B`, `a as A < 1` and `1..2..3` are `S008`. Before, a classification chained to the left.
- A name holds ASCII letters, digits and `_`, KerMLExpressions.xtext 559. `part défi;` is `L005`, `"\u{e9}" is not an ASCII letter, a name holds only ASCII letters, digits and "_"`. The release corpus and the sixteen community repositories hold no such letter outside comments and strings. A letter outside ASCII goes in a quoted name.
- `until` follows a loop body, SysML.xtext 1615: `loop { } until c;` and `while c { } until c;` keep the condition as a member of the loop, and `until c;` alone is `S002`. Before, the condition was a member after the loop and a bare `until` parsed.
- Every level inside a group the parser skips whole counts toward `MAX_DEPTH`: a multiplicity, a group in a statement tail. Before, 100 000 nested `[` parsed. `tests/robustness.rs` proves the bound for brackets and tail groups.
- A quoted name or token in a message, a note or a help is cut at `wording::MAX_QUOTED`, 40 characters, with `...` before the closing quote. The constructors of `Diagnostic` apply the cut, so a 100 MB identifier appears as 43 characters, twice, in its `S001` line.
- The `succession s1 if g then s2;` shape, which no grammar rule has, is `S001`. The guarded form is `succession first s1 if g then s2;`, SysML.xtext 1719 `GuardedSuccession`.

- A source line longer than `render::MAX_LINE`, 100 characters, is shown as a window of 100 around the spans on it, `...` at each cut end, the marks moved with it. A line at the limit is shown whole.

- A byte order mark at the start of a file is dropped before the lexer walks the text. It was `L005 unexpected character "\u{feff}"`. Columns count from the first character of the text, as editors count them.
- The declaration chain of the parser, `after_kind`, `after_kind_classifier` and `after_kind_inner`, takes the element by `&mut` and returns `()`. A body level holds one `Element` in `feature`, not a copy in each frame. Measured on a one mebibyte thread, a release build now follows 157 nested bodies where it followed 148, a debug build 29 where it followed 28. The rest of the 7 KiB a level costs sits in the dispatch frames: `member` 1.8 KiB, `feature` 1.5 KiB, `body` 1.3 KiB, `scan_targets` and `relationship` over 3 KiB each when a statement is on the path.

- A recursion bound. The parser follows `MAX_DEPTH`, 512 levels of `{`, `(` and `[` together, and reports the level past it as `S009`, `nesting is deeper than 512 levels`, at the token that opens it. Before, a release build overflowed its stack at 148 nested bodies on the main thread of a Windows process and a debug build at 28, with no diagnostic. `scanml::with_stack` runs a closure on a thread with 64 MiB of stack, every command runs through it, and so does every test that nests deep. `tests/robustness.rs` proves the bound at 511, 512 and 100 000 levels in both builds. The release corpus nests ten levels deep.
- `ParseError` is `Box<Diagnostic>`. A `Diagnostic` is 144 bytes, and the parser carried one in every `Result` of its recursive descent. Boxed, the error path is one word wide, the `clippy::result_large_err` allowance is gone, and a body level costs 7.1 KiB of stack in release where it cost 7.9. A caller that matched `Err(e)` for a `Diagnostic` now writes `*e`.
- A plain name that nothing declares, in a scope with an import that names nothing, is reported when a name within two edits is in scope: `unresolved name "Vehicel"`, with the similar name as help and the import as a note. The likelier cause is the spelling. A miss near no name stays a follow-on of the import, as before.

- Poisoning, one cause, one diagnostic. The parser marks the element it recovered on as poisoned at the fault, keeps its name and what parsed before the fault, and records the names a skipped run would have declared. An unclosed body poisons its owner. The resolver reports nothing inside a poisoned element, nothing through a poisoned prefix, and no plain name that a lost name, an unknown base type or a failed import in scope would have supplied. A failed import takes its namespace's references as a note. A keyword as a name is one fault per file. The checks run no rule on a poisoned element and no rule on a type that names nothing. A missing `;` before a member is reported and nothing skipped. `tests/cascade.rs` holds one test per cascade class. `Element` gains `poisoned` and `lost`, `Kind` gains `Skipped`.
- A wording contract for every diagnostic message and note, `src/wording.rs`: lowercase start, no final punctuation, no question mark, no double space, no banned word, names and tokens in double quotes, one term for one thing. The constructors of `Diagnostic` assert it in a debug build, so every test run checks every message. `tests/wording.rs` holds a case per rule and a probe through parse, resolve and gate. `docs/wording.md` states the rules and the term choices. Messages that named an identifier bare now quote it: `"ISQ" has no member "x"`, `unresolved name "x"`, `import "X" names nothing`, `part "p" carries no type`. Codes and meaning are unchanged.
- Help layer. A message states the problem and never proposes the fix. The fix is a `help` on the `Diagnostic`, rendered after the notes, with an optional replacement and an applicability after the rustc convention: `MachineApplicable`, `MaybeIncorrect`, `HasPlaceholders`, `Unspecified`. Sixteen messages that carried a fix now state the problem alone: a keyword as a name, a bare import, a metadata body member, a succession without `first`, a feature reached with `::`, and the policy messages for metadata, approved connections, content imports, `ref` usages, untyped connects and homes. New helps: an expected token proposes itself, a `}` as machine applicable. An unresolved name, import or member proposes a similar name within two edits of one in scope. Every policy fault names its policy key and the one-line change that satisfies it. README section Diagnostics.
- `scanml explain <CODE>` prints the long form of a diagnostic code: the rule and the reason it exists, a smallest text that fails with exactly that code, the same text fixed, and for a policy rule the `scanml.toml` lines that turn it on. `scanml explain` alone lists every code. A run of `check` or `resolve` with faults ends with a line that points at it. Every explanation is executable, `tests/explain.rs` runs the failing and the fixed text of each of the 37 codes. A file that does not read prints `[X001]`, a policy that does not load prints `[X002]`, where before each printed the bare operating system or TOML text.
- Spans are ranges. `Span` keeps `line` and `col` as the start and adds `end_line` and `end_col`, the end one past the last character. `Span::point` and `Span::range` build one. Every token carries its true end, every name the range it is written in, every element its header from the first prefix word through its name, and `Element::name_span` the name alone. A policy fault, a root name fault and a shadowed standard name mark the element name. A lexer fault marks its character. A chain segment in an expression marks the segment, not the token after it.
- `scanml::render` prints a fault around the user's code: the source line of every place it names, carets under the primary span with the message, dashes under each note with its text, in source order, a note in another file as its own excerpt. `scanml parse`, `resolve` and `check` print that form. `--short` prints the compact one-line form, which `Display` keeps. A tab counts as one column and the padding repeats it. `tests/render.rs` holds one exact rendering per class.

- Community models, third pass, twelve more repositories, 469 files, each gap proved against the pilot: a KerML kind or relation word such as `type` or `inverse` is a name in a SysML file. A flow end and an expression segment may be qualified, `flow a::b to c::d`, `cu.charging::a`. A metadata prefix takes a short name without a kind word, `#SO <'OBJ-B1'> 'Market Leader' { }`.
- Fault `N006`, the pilot's accessibility rule `FeatureUtil.canAccess`: a feature named with `::` through a usage or a definition, in an expression or a flow end, must be reached through the context, a scope that encloses it, a base of one of those, or the type of an enclosing invocation. An enumeration value, a variant and a nested definition are exempt, so are the operand of `meta`, a metadata access and a `filter`.
- A redefinition under a scope whose base chain has an unresolved typing is not reported: the broken base is the root cause. DE4SDV with its libraries drops from 1414 faults to 586.

- Full triage. The parser recovers from a syntax fault at the next member, a bracketed group is skipped whole, a lexer fault ends the file. `parse_file_all` returns the model and every fault. A bare `import`, a keyword as a name and a `succession` without `first` are reported and still read, so the names they bring are not follow-on faults. The gate runs every stage on what parsed and reports syntax, name and policy faults in one run. `[report] stop = "first"` stops at the first fault of any kind. The summary line counts by code. `scanml parse` and `scanml resolve` report every fault.
- `[names] redefinitions = true` checks that every `:>>` and `:>` names a feature in scope or inherited. A redefinition under an element whose own typing failed is not reported twice. `scanml resolve` checks by default, `--no-redefinitions` turns it off.
- Resolver shapes the redefinition check needed, each proved against the pilot: a statement with a body, `satisfy r { }`, is a usage with the target as base. An unnamed `return` parameter is `result`. An `objective` or `subject` redefines the inherited one whatever its name. Semantic metadata adds its `baseType` to a tagged usage. `assert name { }` subsets the constraint of that name. A bare `variant x;` references the same-named usage in scope.
- The corpus test resolves with redefinitions on and holds an exact list of seven known KerML gaps. A new miss or a stale entry fails it.
- One diagnostic type with stable codes: `L` lexer, `S` syntax, `N` names, `R` policy, `X` environment. A namespace no file defines is one fault with the count. An import that names nothing comes first, and each name it leaves unresolved notes it. A missing terminator is reported where it belongs. An unclosed block notes its open. README section Diagnostics.

- Grammar, each rule proved against the OMG pilot implementation 0.64.0 in `tests/reference.rs`: an import needs `public` or `private` (SysML.xtext line 240, KerML.xtext line 169). A keyword is not a name unless quoted, with the keyword list of the file's own grammar: SysML files reserve the SysML and expression keywords, KerML files the KerML and expression keywords. `accept Sig` types the payload, `accept sig after 10[s]` names it. A SysML `succession` names its source after `first`, a KerML one may not. A metadata usage body holds redefinitions only. `filter` holds an expression. An action shorthand keeps its expression and its body: `action a assign x := e`, `action s send e via p`, `action snd send { }`. `render rendering r : R` declares a rendering. A KerML `conjugation` takes `conjugate`.
- Resolver: imports resolve in any order, and a single-name import that misses does not end the search. An untyped usage bound to a feature, `ref action grind = grinder.grindBeans;`, has that feature's members. A connector end has the members of what it connects: in `connection l : Link connect a.p to b.q { flow source.x to target.y; }` the ends bind to `a.p` and `b.q`, by the end names of the definition or of the library base. A root package named as a standard library package is a fault. A statement target names a usage, never a definition. `render` and `expose` targets resolve.
- Community models, second pass: the MasterClass has 134 references into the CATIA `DS_Views` library and four chains the pilot refuses too, the drone example one rendering that no library holds, the ship nothing outside its blog excerpts, the sysmlv2-book 24 files with an import that lacks a visibility word, a keyword as a name, a `succession` without `first`, a metadata body with an `attribute`, and root packages named `Actions`, `States`, `Ports`, `Connections`, `Flows`, `Requirements`, `Views` and `Calculations` as the standard library names them.

- Shapes from community models, with a test each: a named metadata usage `@info : Info { }`, a short name before a bare name `<o2> Oxygen;`, `default := expr`, a transition from a qualified source `transition Actions::Action::start then Off;`, a qualified segment inside a feature chain, `if` steps in a use case or case body, a transition effect that ends at its `then`.
- Resolver: a `timeslice` or `snapshot` usage is an occurrence, so `rampUp.startShot` resolves. An untyped member never hides an earlier member of the same name, so `perform pumpIn;` finds `action pumpIn;` and `r = f();` finds `return r : R;`. A single import brings the short name: `import SI::volt;` brings `V`.
- Four community repositories parse whole, 259 files: the SysML v2 MasterClass models, the elan8 drone and office examples, the sysmlv2-book coffee machine and the cnscockburn ship.

- `tests/discipline.rs`: a targeted test for every class of behavior the discipline rules enforce, 81 cases: homes, typing and its exemptions, library types, owned usages, library imports, requirement constraints, units, naming, coverage, approved connections, metadata, statements, append-only diff lines.
- Statement targets resolve: `satisfy`, `verify`, `allocate`, `perform`, `exhibit`, `include`, `first`, `then`. A `perform a.b;` is looked up past the member it declares.
- A `use case def` inherits `start` and `done`. A `verify x :>> r;` and a `then timeslice t { }` declare a usage. A message payload `of fuel : Fuel` is a member, so `m.fuel` resolves. A `then accept ...;` nests the step.
- A library connection definition that specializes an approved connection is approved through it.
- A coverage statement that declares a usage covers it and what it redefines or subsets.
- Naming forms accept letters of any script.
- Verified kernel: `string_close`, `quoted_close`, `pair_end`, `digits_end` and `trim_bounds`, each proved against its definition. The lexer and the append-only check call them.

- Discipline rules in the policy, each with a proving test: `[content]` `typed`, `typed_by_library`, `types`, `references`, `imports_from_library`, `requirement_constraint`; `[expressions] literals_need_units`; `[naming]`; `[[coverage]]`.
- README section on what the gate cannot enforce.

- Expression tests by construct in `tests/expr.rs`: literals, unary, every precedence level and associativity, classification, references and chains, postfix, invocations, collection operations, bodies, conditionals, sequences, constructors, depth, errors with positions, and every position a value may hold.
- `all T` takes postfix operators. A parenthesized reference is not invoked. A real literal keeps its exponent spelling.

## [0.2.0] - 2026-12-16

- Expression parser: the KerML expression grammar by precedence climbing, in one pass. Operators, literals with units, feature chains, invocations, collection operations with bodies, conditionals, `new`, indexing, sequences.
- Every name inside an expression resolves: features in scope, parameters and locals of an enclosing body, standard library elements.
- The standard library is embedded. The packages a model names load from the binary, so `ScalarValues::Real` resolves for real and `ScalarValues::Nope` is a fault.
- `scanml resolve <file or dir>...` prints every name that resolves to nothing.
- Policy `[expressions]`: `names`, `operators`, `functions`, `max_depth`.
- The corpus test resolves every reference of the release corpus, unit by unit, with zero unresolved names.
- Performance harness under `perf/`.
- CI tests on Linux and Windows. The release builds macOS without a test run, and a macOS runner that never starts does not hold the release.

## [0.1.0] - 2026-12-16

First release.

- Parser for the SysML v2 textual notation. Every file of the official release corpus at commit 15e8a465 parses: 310 `.sysml` and 94 `.kerml`.
- Name resolver across files, with `::*` and `::**` imports, aliases and the standard library root names.
- Gate under a policy file: library and content directories, allowed usage kinds and statements, metadata exceptions, approved connections with end types, append-only files.
- Verified kernel: Verus proves the bracket matcher, the token cursor and the text position.
- Strict lints: no indexing, no unchecked arithmetic, no `unwrap`, no `panic`.
- Feature paths such as `car.engine.port` resolve through types and inheritance. Every end of a connection, interface, allocation, binding, flow or succession must resolve.
- `scanml parse`, `scanml check [--staged]`, `scanml version`.

[Unreleased]: https://github.com/williamweatherholtz/sysmlv2-parser-rs/compare/v0.5.0...HEAD
[0.6.0]: https://github.com/williamweatherholtz/sysmlv2-parser-rs/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/williamweatherholtz/sysmlv2-parser-rs/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/williamweatherholtz/sysmlv2-parser-rs/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/williamweatherholtz/sysmlv2-parser-rs/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/williamweatherholtz/sysmlv2-parser-rs/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/williamweatherholtz/sysmlv2-parser-rs/releases/tag/v0.1.0
