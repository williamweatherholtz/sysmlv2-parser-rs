# Changelog

## Unreleased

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
