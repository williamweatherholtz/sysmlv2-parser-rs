# Changelog

## Unreleased

- Poisoning, one cause, one diagnostic. The parser marks the element it recovered on as poisoned at the fault, keeps its name and what parsed before the fault, and records the names a skipped run would have declared. An unclosed body poisons its owner. The resolver reports nothing inside a poisoned element, nothing through a poisoned prefix, and no plain name that a lost name, an unknown base type or a failed import in scope would have supplied. A failed import takes its namespace's references as a note. A keyword as a name is one fault per file. The checks run no rule on a poisoned element and no rule on a type that names nothing. A missing `;` before a member is reported and nothing skipped. `tests/cascade.rs` holds one test per cascade class. `Element` gains `poisoned` and `lost`, `Kind` gains `Skipped`.
- A wording contract for every diagnostic message and note, `src/wording.rs`: lowercase start, no final punctuation, no question mark, no double space, no banned word, names and tokens in double quotes, one term for one thing. The constructors of `Diagnostic` assert it in a debug build, so every test run checks every message. `tests/wording.rs` holds a case per rule and a probe through parse, resolve and gate. `docs/wording.md` states the rules and the term choices. Messages that named an identifier bare now quote it: `"ISQ" has no member "x"`, `unresolved name "x"`, `import "X" names nothing`, `part "p" carries no type`. Codes and meaning are unchanged.
- Help layer. A message states the problem and never proposes the fix. The fix is a `help` on the `Diagnostic`, rendered after the notes, with an optional replacement and an applicability after the rustc convention: `MachineApplicable`, `MaybeIncorrect`, `HasPlaceholders`, `Unspecified`. Sixteen messages that carried a fix now state the problem alone: a keyword as a name, a bare import, a metadata body member, a succession without `first`, a feature reached with `::`, and the policy messages for metadata, approved connections, content imports, `ref` usages, untyped connects and homes. New helps: an expected token proposes itself, a `}` as machine applicable. An unresolved name, import or member proposes a similar name within two edits of one in scope. Every policy fault names its policy key and the one-line change that satisfies it. README section Diagnostics.
- `scanml explain <CODE>` prints the long form of a diagnostic code: the rule and the reason it exists, a smallest text that fails with exactly that code, the same text fixed, and for a policy rule the `scanml.toml` lines that turn it on. `scanml explain` alone lists every code. A run of `check` or `resolve` with faults ends with a line that points at it. Every explanation is executable, `tests/explain.rs` runs the failing and the fixed text of each of the 37 codes. A file that does not read prints `[X001]`, a policy that does not load prints `[X002]`, where before each printed the bare operating system or TOML text.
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

## 0.2.0

- Expression parser: the KerML expression grammar by precedence climbing, in one pass. Operators, literals with units, feature chains, invocations, collection operations with bodies, conditionals, `new`, indexing, sequences.
- Every name inside an expression resolves: features in scope, parameters and locals of an enclosing body, standard library elements.
- The standard library is embedded. The packages a model names load from the binary, so `ScalarValues::Real` resolves for real and `ScalarValues::Nope` is a fault.
- `scanml resolve <file or dir>...` prints every name that resolves to nothing.
- Policy `[expressions]`: `names`, `operators`, `functions`, `max_depth`.
- The corpus test resolves every reference of the release corpus, unit by unit, with zero unresolved names.
- Performance harness under `perf/`.
- CI tests on Linux and Windows. The release builds macOS without a test run, and a macOS runner that never starts does not hold the release.

## 0.1.0

First release.

- Parser for the SysML v2 textual notation. Every file of the official release corpus at commit 15e8a465 parses: 310 `.sysml` and 94 `.kerml`.
- Name resolver across files, with `::*` and `::**` imports, aliases and the standard library root names.
- Gate under a policy file: library and content directories, allowed usage kinds and statements, metadata exceptions, approved connections with end types, append-only files.
- Verified kernel: Verus proves the bracket matcher, the token cursor and the text position.
- Strict lints: no indexing, no unchecked arithmetic, no `unwrap`, no `panic`.
- Feature paths such as `car.engine.port` resolve through types and inheritance. Every end of a connection, interface, allocation, binding, flow or succession must resolve.
- `scanml parse`, `scanml check [--staged]`, `scanml version`.
