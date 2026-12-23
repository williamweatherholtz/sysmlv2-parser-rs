# scanml

Parse, resolve and gate SysML v2 models kept as text in git.

`scanml` reads `.sysml` and `.kerml` files, resolves every name across them and inside their expressions, and refuses a commit that breaks the rules a repository declares in `scanml.toml`. It parses every file of the official SysML v2 release corpus and resolves every reference in it. The standard library is embedded, so `ScalarValues::Real` or `SI::mm` resolves with no download. Its scanning kernel is proved with Verus.

## Install

Each command fetches the latest release archive for its platform from the [releases page](https://github.com/williamweatherholtz/sysmlv2-parser-rs/releases), checks it against `SHA256SUMS`, and unpacks `scanml`. Put the binary on your PATH.

Linux:

```sh
repo=williamweatherholtz/sysmlv2-parser-rs
tag=$(curl -fsSL "https://api.github.com/repos/$repo/releases/latest" | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p')
name="scanml-$tag-x86_64-unknown-linux-gnu"
curl -fsSLO "https://github.com/$repo/releases/download/$tag/$name.tar.gz"
curl -fsSLO "https://github.com/$repo/releases/download/$tag/SHA256SUMS"
sha256sum --check --ignore-missing SHA256SUMS
tar xzf "$name.tar.gz" && sudo install "$name/scanml" /usr/local/bin/scanml
```

macOS, Apple silicon:

```sh
repo=williamweatherholtz/sysmlv2-parser-rs
tag=$(curl -fsSL "https://api.github.com/repos/$repo/releases/latest" | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p')
name="scanml-$tag-aarch64-apple-darwin"
curl -fsSLO "https://github.com/$repo/releases/download/$tag/$name.tar.gz"
curl -fsSLO "https://github.com/$repo/releases/download/$tag/SHA256SUMS"
shasum -a 256 --check --ignore-missing SHA256SUMS
tar xzf "$name.tar.gz" && sudo install "$name/scanml" /usr/local/bin/scanml
```

Windows, PowerShell:

```powershell
$repo = "williamweatherholtz/sysmlv2-parser-rs"
$tag = ((Invoke-WebRequest "https://api.github.com/repos/$repo/releases/latest").Content | ConvertFrom-Json).tag_name
$name = "scanml-$tag-x86_64-pc-windows-msvc"
Invoke-WebRequest "https://github.com/$repo/releases/download/$tag/$name.zip" -OutFile "$name.zip"
Invoke-WebRequest "https://github.com/$repo/releases/download/$tag/SHA256SUMS" -OutFile SHA256SUMS
$want = (Select-String -Path SHA256SUMS -Pattern "$name.zip").Line.Split(" ")[0]
$have = (Get-FileHash "$name.zip" -Algorithm SHA256).Hash.ToLower()
if ($want -ne $have) { throw "SHA256 of $name.zip does not match SHA256SUMS" }
Expand-Archive "$name.zip" -DestinationPath .
```

Each archive also has a `.sha256` file beside it on the releases page, written by the build that made the archive.

Or build from source with a stable Rust toolchain:

```sh
cargo install --path .
```

## Quick start

```sh
scanml parse model/vehicle.sysml      # print the element tree of one file
scanml resolve model/                 # print every fault of syntax and every name that resolves to nothing
scanml check                          # check the repository under scanml.toml
scanml check --staged                 # check the git index, for a pre-commit hook
scanml explain S007                   # the long form of a code: the rule, a text that fails, the same text fixed
scanml version
```

A pre-commit hook is two lines:

```sh
#!/bin/sh
exec scanml check --staged
```

A fault prints with the source line it names and a label under the span, and `--short` prints the one-line form `path:line:col: [CODE] message`. Notes point at the root cause when it lies elsewhere. The exit code is 1 on a fault, 2 on a bad invocation. See [Diagnostics](#diagnostics).

`resolve` takes two more flags. `--no-stdlib` skips the embedded standard library: a name under a standard root such as `ISQ::MassValue` then passes unchecked, every other name is checked as before. `--no-redefinitions` turns off the check of `:>>` and `:>` targets. `check` takes `--root <dir>` for a repository other than the current directory and `--policy <file>` for a policy other than `scanml.toml`.

## What `check` enforces

Always:

- Every file parses, expressions included. A value, a constraint body, a guard or a loop bound is parsed by the KerML expression grammar: every operator at its precedence, literals with units, feature chains, invocations, `->` collection operations with their bodies, conditionals, `new`, indexing and sequences.
- Every typing, specialization and import reference names an element of the model or of the standard library. The library packages a model names are loaded from the embedded copy.
- Every reference respects visibility, KerML 7.2.5.2 and 8.2.3.5.3: a private member is visible inside its namespace only, a protected one inside it and to what inherits from it, a public one everywhere. A qualified name from outside, a `*` or `**` import and an inherited lookup see the public members, `import all` sees every member. A name resolves owned first, then inherited, then imported: an inherited member hides an imported one of the same name, KerML 7.3.2.1. `import P::**` brings `P` itself and then its members at every depth, KerML 7.2.5.4.
- Every end of a connection, interface, allocation, binding, flow or succession names a feature. A path such as `car.engine.port` resolves segment by segment through owned members, the element's type, and what that type specializes.
- Every target of a `satisfy`, `verify`, `allocate`, `perform`, `exhibit`, `include`, `render`, `first` or `then` statement names a usage, never a definition. A `perform a.b;` is looked up past the member it declares. An `expose` names a namespace or a member.
- Every name inside an expression names a feature in scope, a parameter or local of an enclosing body, or a standard library element. `[expressions] names = false` turns this off.
- Every redefinition `:>>` and subsetting `:>` names a feature in scope or inherited, when `[names] redefinitions = true`. Off by default. See [`[names]`](#names).
- Two root packages never share a name, and no root package takes the name of a standard library package.
- The grammar as the pilot implementation reads it: an import carries `public` or `private`, a keyword is a name only when quoted, a SysML `succession` names its source after `first`, a metadata usage body holds redefinitions only. A KerML kind or relation word such as `type`, `feature` or `inverse` is a name in a SysML file.
- The gate reads the files the commit carries. Under `--staged` the sources and the policy come from the git index: `git ls-files -s -z` lists every entry with its mode, NUL-separated, so a path git would quote, such as a non-ASCII name, is read as it is, and one `git cat-file --batch` returns every blob. A symbolic link entry, mode 120000, is not a source. Without `--staged`, inside a git repository, the sources are the tracked and the untracked files that `.gitignore` does not exclude, and a link is skipped. Outside one, every `.sysml` file under the directories counts, a junction or a directory link is skipped, and a directory is walked once. Proof: `a_staged_path_that_git_quotes_is_read`, `staged_sources_come_through_one_batch`, `the_staged_policy_comes_from_the_index`, `a_symbolic_link_is_not_a_source`, `an_ignored_file_in_the_working_tree_is_skipped`, `a_directory_loop_in_the_walk_is_skipped`.
- Every source is UTF-8. A file that is not is one fault, `X001`, with the offset of the first byte outside UTF-8 as a note, or the UTF-16 encoding its byte order mark names. The other files still run. Proof: `a_file_that_is_not_utf8_is_one_fault_and_the_rest_run`.
- Every feature named with `::` through a usage or a definition, in an expression or a flow end, is accessible. The crossed type is the context, a scope that encloses it, a base of one of those, or the type of an enclosing invocation: the pilot's `FeatureUtil.canAccess`. An enumeration value, a variant and a nested definition are named with `::` by design. The operand of `meta`, a metadata access `@X::f` and a `filter` name elements, not features, and are exempt. Fault `N006`.

Under the policy file, see below.

Never:

- Types of expressions. A `Real` added to a `String` is a fault for a type checker, which this is not.

## Policy: `scanml.toml`

The policy says what a repository allows of the SysML v2 standard. `scanml check` reads it from the repository root, or from `--policy <file>`. Every list is an allow-list. An empty or absent list permits everything of its sort. An unknown key is an error.

### `[dirs]`

| Key | Meaning |
|---|---|
| `library` | Directories whose files hold `library package` only. Definitions live here. |
| `content` | Directories whose files hold plain `package` only, and no definition. Usages live here. |
| `append_only` | Files whose staged diff may add lines only. The closing brace may move. |

An entry is a path from the repository root. `./model/`, `model/` and `model\sub` are read as `model` and `model/sub`. An entry that names no directory in the working tree is a fault, `X002`, and the command exits 2. Under `--staged` an entry with no file in the index is a fault when the working tree does not hold the directory either. Proof: `a_dirs_entry_in_another_spelling_matches`, `a_dirs_entry_that_is_not_there_is_a_config_fault`.

### `[library]`

| Key | Default | Meaning |
|---|---|---|
| `metadata` | `false` | Whether `metadata def` is allowed. |
| `metadata_exceptions` | `[]` | Qualified names of metadata definitions allowed when `metadata` is false. |
| `connections_approved` | `true` | Every `connection def`, `interface def` and `allocation def` must appear in a `[[connection]]` table. |

### `[content]`

Discipline keys, each with the test in `tests/policy.rs` that proves it. `tests/discipline.rs` holds the targeted cases of every class: each exemption, each form of import, literal, name, statement and connection end, and the append-only diff lines.

| Key | Default | Meaning | Proof |
|---|---|---|---|
| `typed` | `false` | Every usage names a type. An inline `constraint`, a `metadata` usage, an inferred usage, an `end`, a redefinition and a subset are exempt, since each gets its type elsewhere. | `an_untyped_usage_is_refused` |
| `typed_by_library` | `false` | Every type a usage names lives under a `library package`: the repository's library directories or the standard library. | `a_type_outside_a_library_package_is_refused` |
| `types` | `[]` | The definitions content may type with, or specializations of them. Empty allows all. | `a_type_outside_the_list_is_refused`, `a_specialization_of_a_listed_type_passes` |
| `references` | `true` | `false` refuses `ref` usages, so every usage is owned by one tree. | `a_ref_usage_is_refused` |
| `imports_from_library` | `false` | Every import in content names a library package or one of its members. Content never imports content. | `an_import_of_content_is_refused` |
| `requirement_constraint` | `false` | Every requirement usage holds a `require`, `assume` or `constraint` member. | `a_requirement_without_a_constraint_is_refused` |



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

### `[expressions]`

What content may put in a value, a constraint, a guard or a bound.

| Key | Default | Meaning |
|---|---|---|
| `names` | `true` | Every name inside an expression must resolve. |
| `operators` | `[]` | Operators content may use, spelled as written: `+`, `-`, `*`, `/`, `**`, `%`, `..`, `==`, `!=`, `===`, `<`, `<=`, `>`, `>=`, `and`, `or`, `xor`, `not`, `implies`, `??`, `istype`, `hastype`, `@`, `as`, `meta`. Also the forms: `if` for a conditional, `->` for a collection operation, `.{` and `.?{` for collect and select, `#` for indexing, `[` for a bracket or unit, `new`, `all`, and `{` for a body expression. Empty allows every operator. |
| `functions` | `[]` | Functions content may invoke, by written or qualified name, in `f(x)` and `x->f`. Empty allows every function. |
| `max_depth` | `0` | The deepest expression tree allowed. A leaf is depth 1, `a + b` is 2. `0` allows any depth. |
| `literals_need_units` | `false` | Every numeric literal carries a unit, as `5[kg]`, or sits inside an index `#(1)`. Proof: `a_bare_literal_is_refused`, `a_literal_in_an_index_or_unit_passes`. |
| `quantity_kinds` | `false` | A value carries the quantity kind of its type, and both sides of `+`, `-` and a comparison carry one kind. The kind of `kg` is `MassUnit`, the definition that types it in the library. The kind of `MassValue` is the type of its `mRef`, `MassUnit`. `attribute m : MassValue = 5[s]` and `5[kg] + 2[s]` are refused. `*`, `/`, a call, a conditional and a redefinition without its own type are unknown and pass. The pilot implementation passes all of these, so this key is stricter than the reference. Proof: `a_value_in_another_quantity_kind_is_refused`, `an_additive_join_of_two_quantity_kinds_is_refused`, `a_comparison_of_two_quantity_kinds_is_refused`, `a_product_of_two_quantity_kinds_passes`, `a_reference_carries_the_kind_of_its_type`, `quantity_kinds_off_passes_every_mix`. |

### `[names]`

| Key | Default | Meaning |
|---|---|---|
| `redefinitions` | `false` | A redefinition `:>>` or a subsetting `:>` must name a feature in scope, or a feature inherited by the owner of the redefining element. |
| `one_import_target` | `false` | A plain name reached through the imports of a scope comes from one element. Two wildcard imports that bring the name from two elements are fault `N007`, with a note at each declaration. Off, the first import wins, as in the pilot. The official examples rely on that in three places, listed in `tests/corpus.rs` as `AMBIGUOUS_IN_CORPUS`. Proof: `the_gate_reports_an_ambiguous_import_by_policy`. |

A redefinition under an element whose own typing or specialization failed is not reported: that fault is the root cause, and one fault is enough. `scanml resolve` checks redefinitions by default, `--no-redefinitions` turns it off. Proof: `a_redefinition_of_a_misspelt_feature_is_refused_when_checked`, `a_redefinition_of_an_inherited_feature_passes`, `a_redefinition_under_an_unresolved_type_is_not_reported_twice`, `a_subsetting_of_a_library_feature_that_does_not_exist_is_refused`, `the_gate_checks_redefinitions_by_policy`. The release corpus resolves with the check on, except seven KerML sites listed in `tests/corpus.rs` as `KNOWN_GAPS`: a `featured by` crossing, a diamond of specializations, a conditional `baseType`, and a subsetting through a `references` end. A new miss or a stale entry fails the test.

### `[report]`

| Key | Default | Meaning |
|---|---|---|
| `stop` | `never` | `never`: full triage. The parser recovers at the next member and every stage runs, so one run shows every fault. `first`: the gate stops at the first fault of any kind. |
| `max_bytes` | `16777216` | The largest source the gate parses, in bytes. A longer file is one fault, `X002`, that names the file and the limit, and is not parsed. The command exits 2. |

Proof: `the_gate_reports_syntax_name_and_policy_faults_in_one_run`, `stop_at_first_reports_one_fault`, `a_parse_fault_does_not_hide_a_policy_fault_in_another_file`, `a_source_over_max_bytes_is_a_config_fault`.

### `[naming]`

| Key | Default | Meaning |
|---|---|---|
| `definitions` | `any` | Form of a definition name: `UpperCamel`, `lowerCamel` or `any`. |
| `usages` | `any` | Form of a usage name. |
| `packages` | `any` | Form of a package name. |

A form is the case of the first letter plus letters and digits, in any script: `über` is lowerCamel, `über` is UpperCamel. A quoted name with a space or an underscore fails every form but `any`. A short name in angle brackets is not checked. An enumeration value is a usage. Proof: `a_definition_name_must_be_upper_camel`, and in `tests/discipline.rs` the cases from `an_upper_camel_usage_is_refused` to `an_enum_value_is_a_usage_and_follows_the_usage_form`.

### `[[coverage]]`

Every content usage typed by `every`, or a specialization of it, must be a subject of a `by` statement somewhere in content: every target before the `by` word, or the lone target of the short form `satisfy r;` inside the satisfying element. A statement that declares a usage, `satisfy need :>> r by t;`, covers the usage and what it redefines or subsets.

| Key | Meaning |
|---|---|
| `every` | Qualified name of the definition. Must exist in the model. |
| `by` | The statement keyword: `satisfy`, `verify`, `allocate`. |

Proof: `an_unsatisfied_requirement_is_refused`, `an_unallocated_function_is_refused`, `a_satisfy_with_several_subjects_covers_each`, `a_coverage_definition_outside_the_model_is_refused`, and in `tests/discipline.rs` the cases from `a_short_satisfy_inside_the_part_covers_the_requirement` to `a_satisfy_of_a_missing_name_is_an_unresolved_name`.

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
usages = ["occurrence", "part", "attribute", "connection"]
statements = []

[expressions]
operators = ["+", "-", "*", "/", "<", "<=", ">", ">=", "==", "and", "or", "not", "["]
functions = []
max_depth = 6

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
    private import Governance::*;
    occurrence d1 : Decision;
    occurrence d2 : Decision;
    part why : Rationale;
    connection s : Supersedes connect d2 to d1;
    connection j : Justifies connect why to d2;
    attribute margin : ScalarValues::Real = 2.5 * 10.0[SI::mm];
}
```

Content that fails, and why:

```sysml
package Decisions {
    private import Governance::*;
    part def Rogue;                    // a definition in a content directory
    part a : Rogue;
    connect a to d1;                   // untyped connect
    connection s : Supersedes connect a to d1;   // end a is not a Governance::Decision
    @Approval;                         // metadata, no exception listed
    action go;                         // "action" is not in content.usages
    attribute m : ScalarValues::Real = 2.0 ** width;   // "**" is not in expressions.operators, width names nothing
}
```

## Diagnostics

Every fault is one `Diagnostic`: a stable code, a place, a message for people, notes and helps. A code names the class of fault and never changes meaning. A message may change. Tests and tools match on the code. Every message follows the wording contract in [docs/wording.md](docs/wording.md), checked at construction in a debug build.

| Codes | Class | Examples |
|---|---|---|
| `L001` to `L005` | Lexer: an unclosed note, comment, string or quoted name, an unexpected character. | `L003 unclosed string` |
| `S001` to `S009` | Syntax: an expected token, an unexpected token, a keyword as a name, an import without a visibility word, a metadata body that holds more than redefinitions, a `succession` without `first`, an unclosed block, an expression fault, nesting past the bound. | `S001 expected ";" or "{" after "A", found "part"` |
| `N001` to `N008` | Names: an unknown namespace, a missing member, an unresolved name, an import that names nothing, a root package that shadows the standard library, a feature reached with `::` that the context cannot access, a name that two imports bring from two elements, a name declared twice in one namespace. A member that a visibility word hides is `has no visible member`, with a note at the declaration, `declared private here`. | `N002 "ISQ" has no member "informationEntropy"` |
| `R001` to `R017` | Policy: one code per rule, in the order of the tables above. | `R003 part "p" carries no type` |
| `X001`, `X002` | Environment: a file that does not read, a policy that does not parse. | |

A place is a span: a start line and column and an end, both from 1, the end one past the last character. A token, a name as written, and the header of an element from its first prefix word through its name each carry their span. A fault marks the smallest span that shows it: a typing fault the type name, an unresolved import the imported path, a policy fault the element name, a missing token the point right after the token it belongs to.

`scanml` prints each fault around the user's own code. The header line names the place and the code. The source line of every place the fault names follows, with carets under the primary span and the message, and dashes under each note and its text, in source order. A note in another file gets its own excerpt after a `::: path` line. A tab counts as one column. A source line over 100 characters shows a window of 100 around its spans, with `...` at each cut end.

```
imp.sysml:3:12: [N003] unresolved name Widget
  |
2 |   private import Nowhere::*;
  |                  ------- maybe from this import, which names nothing: Nowhere
3 |   part a : Widget;
  |            ^^^^^^ unresolved name Widget
```

`--short` on `parse`, `resolve` and `check` prints the compact form, one line and one `note:` line each. Root causes are reported once, first, and the faults they cause point back at them:

```
ch1/Greenhouse.sysml:126:41: [N001] namespace "DS_Views" is not defined in any file or library: 134 references
  note: ch1/Model.sysml:3:37: also here: "DS_Views::SymbolicViews::gv"
  note: and 130 more
imp.sysml:2:18: [N004] import names nothing: Nowhere
  note: imp.sysml:3:12: 3 references under Nowhere fail with it, the first is here
imp.sysml:2:18: [N004] import "Nowhere" names nothing
imp.sysml:3:12: [N003] unresolved name "Widget"
  note: imp.sysml:2:18: maybe from this import, which names nothing: "Nowhere"
brace.sysml:5:1: [S007] expected "}", found end of file
  note: brace.sysml:1:11: the "{" opens here
```

In the library, `Diagnostic` prints the compact form with `Display`, and `scanml::render` gives the rendered form from a closure that returns a file's text by its path. A missing `;` is reported right after the token it belongs to, not at the next member. An unclosed `{`, `(` or `[` notes its open. Proof: `tests/render.rs`, one exact rendering per class.

The message states the problem and never proposes the fix. The fix is a help, rendered after the notes. A help may carry a replacement: the text that belongs at its place, a token to insert or the text that replaces the token there. The replacement renders in quotes after the help text.

```
m.sysml:1:18: [S003] "standard" is a keyword, not a name
  help: m.sysml:1:18: quote it to use it as a name "'standard'"
m.sysml:5:1: [S007] expected "}", found end of file
  note: m.sysml:1:11: the "{" opens here
  help: m.sysml:5:1: write "}" here "}"
m.sysml:1:40: [N003] unresolved name "Vehicel"
  help: m.sysml:1:40: a similar name is in scope: Vehicle "Vehicle"
m.sysml:1:78: [N006] "fuelTank::mass" reaches a nested feature with "::", only an enumeration value may be named that way
  help: m.sysml:1:78: use dot notation to reach the feature through the usage "fuelTank.mass"
model/m.sysml:1:36: [R005] ref usage "x" is not allowed in content
  help: policy content.references: drop "ref" so the usage is owned, or set content.references = true
```

Each help carries an applicability, after the rustc convention. It says how far a tool may trust the replacement.

| Applicability | Meaning | Given to |
|---|---|---|
| `MachineApplicable` | A tool may write the replacement without review. | A `}` insertion at an unclosed block. |
| `MaybeIncorrect` | Right most of the time. A person reviews it. | A `;` or another expected token, a quoted keyword, `private` before a bare import, `first` before a succession source, `:>>` in a metadata body, the dotted form of a feature reached with `::`, a similar name within two edits of an unresolved name, import or member. |
| `HasPlaceholders` | The replacement holds a placeholder in angle brackets to fill in. | Nothing yet. |
| `Unspecified` | Text only. No tool applies it. | Every policy help: it names the policy key and the one-line change that satisfies the rule. |

A similar name is one within two edits of the name that missed, and under half its length away, so a short name is never near anything. The candidates for a plain name are the members in scope, imported and inherited, and the root packages. The candidates for a member are the members of the longest prefix that resolves. Proof: `a_keyword_as_a_name_is_the_problem_and_the_quoted_name_is_the_help`, `an_unclosed_brace_proposes_the_close_as_machine_applicable`, `an_unresolved_name_names_a_similar_name_in_scope`, `a_short_name_is_not_near_anything`, `a_policy_message_states_the_problem_and_its_help_names_the_key`, `no_message_proposes_a_fix`.

Depth on demand, as `rustc --explain` gives it. A fault line carries its code and a short message. `scanml explain <CODE>` prints the long form: the rule and the reason it exists, with the language clause or the policy key, a smallest text that fails with exactly that code, the same text fixed, and for a policy rule the `scanml.toml` lines that turn it on. `scanml explain` alone lists every code with its title. A run with faults ends with `for more about a code, run: scanml explain <CODE>`. Every explanation is executable: `tests/explain.rs` runs each failing text through its stage and demands exactly that one code, then runs the fixed text and demands none, so an explanation that drifts from the code fails the build. The `R015` examples are staged diffs, the `X001` example is a file name, the `X002` examples are policy texts.

Under `[report] stop = "never"`, the default, the parser recovers from a syntax fault at the next member: it skips to the `;` that ends the member or to the `}` that closes its owner, and a bracketed group is skipped whole. A fault that leaves the member readable is reported and the member still counts: a bare `import`, a keyword as a name, a `succession` without `first`. So the names such a member brings are not follow-on faults. A lexer fault ends the file. Every stage then runs on what parsed, and one run reports the syntax, name and policy faults together. The summary line counts by code: `80 fault(s): 8 N005, 72 N003 in 16 files, after 42 syntax fault(s)`. Proof: `a_recovering_parse_reports_every_fault_and_keeps_the_rest`, `recovery_skips_a_whole_body_and_a_bracketed_group`, `recovery_across_a_stray_closing_brace_at_the_top_level`, `a_recovering_parse_keeps_a_bare_import_a_keyword_name_and_a_bare_succession`, `a_lexer_fault_ends_the_file`. The corpus test parses every file in both modes and demands the same result.

One cause, one diagnostic. A node whose meaning an earlier fault took away is poisoned, and no later stage reports a fault that depends on it. The parser poisons the element it recovered on, with the place of the fault: the element keeps the name and the references it parsed before the fault, and the names written after a kind word in the run it skipped are its lost names. An element whose body never closed is poisoned with everything it holds. The resolver reports no reference inside a poisoned element, no reference whose longest resolving prefix is poisoned, such as `a.sub` where the type of `a` names nothing or `A::E` where `A` never closed, and no plain name that a lost name, an unknown base type or a failed import in scope would have supplied. A failed import takes its namespace's references as a note. A keyword used as a name is one fault, not one per use. The checks run no rule on a poisoned element, and no rule that reads a type that names nothing. The first fault is always reported, and a fault that depends on no poisoned node is still reported: nothing is suppressed by count or by distance. A missing `;` before a token that can only start a member is reported and the member kept whole, nothing is poisoned. Proof: `tests/cascade.rs`, one test per cascade class. On a community model of 158 files the faults drop from 1413 to 444: 1065 unresolved names become 103, with the same causes.

## What the gate cannot enforce

Some modeling practice needs judgment, and no syntax check stands in for it:

- That a redefinition narrows the right feature, or that a variation point is the right one. `[names] redefinitions` checks that the feature exists, not that it is the right one.
- That a string value should have been an enumeration, when the attribute's type is not visible.
- That a view is a view and not a copy. The gate sees packages, not intent.
- That a name is the right word. The gate checks the case of a name, not its meaning.
- That a changed verdict carries a `Supersedes` edge. Append-only stops the edit, nothing checks the edge.

## Checked against the pilot

The OMG pilot implementation is the reference reading of the grammar. Each row is a rule scanml enforces, the pilot probe that showed the pilot's verdict, and the test that repeats it. The probes are in `tests/reference.rs`.

| Rule | Pilot verdict | Test |
|---|---|---|
| An import needs `public` or `private` | `mismatched input 'import' expecting '}'` | `an_import_needs_a_visibility_word` |
| Imports resolve in any order | 0 issues for `import Real;` before `import ScalarValues::*;` | `an_import_resolves_whatever_order_the_imports_come_in` |
| A private import is not re-exported | `Couldn't resolve reference to Type 'Real'` | `a_private_import_is_not_re_exported` |
| A keyword is not a name unless quoted | `no viable alternative at input 'standard'` | `a_keyword_is_not_a_name_unless_quoted` |
| `accept Sig` types the payload | `Couldn't resolve reference to Type 'nope'` | `a_bare_accept_names_the_payload_type` |
| A SysML `succession` needs `first` | `no viable alternative at input 'succession'` | `a_sysml_succession_names_its_source_after_first` |
| A metadata body holds redefinitions only | `missing 'def' at 'n'` | `a_metadata_body_holds_redefinitions_only` |
| A usage bound to a feature has its members | `grind.grounds` resolves, `grind.nope` does not | `an_untyped_usage_bound_to_a_feature_has_that_features_members` |
| A connector end has the members of what it connects | `source.fluidFlow` resolves, `source.nope` does not | `a_connector_end_has_the_members_of_what_it_connects` |
| A root package may not shadow the standard library | `import Ports::*` finds the library `Ports` | `a_root_package_may_not_shadow_a_standard_library_package` |
| A statement target is a usage | `Couldn't resolve reference to Feature` on a `satisfy` of a definition | `a_statement_target_must_be_a_usage` |
| A `render` target resolves | `Couldn't resolve reference to Feature 'Spec42ViewRenderings::asSatisfactionMatrix'` | `a_render_target_must_resolve` |
| A KerML word is a name in a SysML file | 0 issues for `attribute inverse : String;` | `a_kerml_relation_word_is_a_name_in_a_sysml_file` |
| A qualified flow end parses, then is not accessible | `Cannot identify flow end (use dot notation)` | `a_qualified_flow_end_parses_and_is_not_accessible` |
| `::` after a chain names an enumeration value | 0 issues for `cu.charging::a`, `Must be a valid feature` for an attribute | `a_qualified_segment_after_a_chain_names_an_enumeration_value` |
| `::` through a usage in an expression | `Must be an accessible feature (use dot notation for nesting)` | `a_qualified_name_through_a_usage_is_not_accessible` |
| Accessibility follows `FeatureUtil.canAccess` | 0 issues through an enclosing scope, a base, an invocation type, a variant, `meta`; the error otherwise | `accessibility_follows_the_pilots_can_access_rule` |
| A metadata prefix takes a short name | 0 issues for `#SO <'OBJ-B1'> 'Market Leader' { }` | `a_metadata_prefix_takes_a_short_name_without_a_kind_word` |
| A unit takes no `@`, `id` is not a keyword | `no viable alternative at input '['`, `no viable alternative at input ''1''` | `a_unit_takes_no_at_sign_and_id_is_not_a_keyword` |
| `=>` and `crosses` are a cross subsetting, role `Crossing` | SysML.xtext 419 `CrossesKeyword`, KerML.xtext 619 `Crossings` | `a_crossing_is_a_reference_role` |
| `inv true` and `inv false` | KerML.xtext 981 `Invariant` | `a_kerml_invariant_takes_true_or_false` |
| Prefix metadata stands before `package` and after `library` | SysML.xtext 181 to 189 `Package`, `LibraryPackage` | `prefix_metadata_stands_before_a_package` |
| An alias may have no name | SysML.xtext 234 `AliasMember` | `an_alias_may_have_no_name` |
| A dependency takes a name before `from` | SysML.xtext 55 `Dependency` | `a_dependency_takes_a_name_before_from` |
| A tail word belongs to the kind whose rule has it | SysML.xtext 1062 `ConnectionUsage`, 1153 `InterfaceUsage`, 1214 `AllocationUsage`, 1018 `BindingConnectorAsUsage`, 1283 `FlowDeclaration`, 1249 `MessageDeclaration`, 1031 `SuccessionAsUsage`, 1854 `TransitionUsage`, 1427 `ActionNode`, 1832 `StateUsageBody`, 2117 `SatisfyRequirementUsage`, 140 `MetadataUsage` | `a_tail_word_belongs_to_the_kind_whose_rule_has_it` |
| A SysML definition takes `:>` or `specializes` only | SysML.xtext 506 `DefinitionDeclaration`, KerML.xtext 467 `ClassifierDeclaration` keeps the multiplicity | `a_definition_takes_specialization_only` |
| `typed by` and a usage `specializes` are KerML | SysML.xtext 395 `DefinedByKeyword`, 407 `SubsetsKeyword` | `typed_by_and_usage_specializes_are_kerml_only` |
| A package takes no prefix word | SysML.xtext 181 `Package` | `a_package_takes_no_prefix_word` |
| A multiplicity comes before `ordered` and `nonunique` | SysML.xtext 370 `MultiplicityPart` | `a_multiplicity_comes_before_ordered_and_nonunique` |
| One classification operator and one `..` per expression level | KerMLExpressions.xtext 167 `ClassificationExpression`, 245 `RangeExpression` | `one_classification_operator_and_one_range_per_expression_level` |
| A name holds ASCII letters, digits and `_` | KerMLExpressions.xtext 559 `ID` | `a_name_holds_ascii_letters_only` |
| `until` follows a loop body | SysML.xtext 1615 `WhileLoopNode` | `until_follows_a_loop_body` |

The rows from `=>` on come from a panel critique of 2026-12-18 against the pilot grammar at commit `5db2c01`. Their verdict is the grammar line, and the test quotes the rule.

The pilot and scanml differ in two known places. The pilot finds `USCU`, the short name of `USCustomaryUnits`, only when that file is loaded by its long name, because its library index has no entry for the short name. scanml resolves the short name. The pilot always checks redefinition and subsetting targets. scanml checks them under `[names] redefinitions = true`, off by default. Pilot verdicts on the shapes this check depends on, each repeated in `tests/diagnostics.rs`: a bare `variant x;` references the same-named usage in scope and errors without it, an `objective` redefines the inherited objective whatever its name, and a statement body such as `satisfy r { }` sees the members of its target.

Sixteen community repositories, 747 files and 6.8 MiB, run through both. Every file parses, or fails on a shape the pilot refuses too: a bare `import`, a keyword as a name, a unit after `@`, `&&`, `usecase`, `id` before a name, `alias X as Y`. The repositories: the SysML v2 MasterClass, the elan8 drone and robot vacuum cleaner, the sysmlv2-book coffee machine, the cnscockburn ship, the Airbus Apollo 11 model, the Sensmetry advent calendar, the MBSE4U Batmobile, SYSMOD and PLEML, the GfSE models and vacuum cleaner robot, Galois HARDENS, Loonwerks INSPECTA, DE4SDV and the SysML v2 AADL library. What stays unresolved after that is in the models: a library they import and do not ship, a `::` the pilot refuses, a name no file declares.

## Correctness

| Layer | Claim | Evidence |
|---|---|---|
| Verified kernel, `verified/` | The bracket matcher returns the first index where nesting depth returns to zero, and always stops. The token cursor never passes the last token. The text position advances one character and keeps line and column consistent. The scans that end a string, a quoted name, a comment and a digit run each equal a one-line recursive definition of what they find, and always stop. The trim of an append-only diff line returns bounds whose outside is blank and whose ends are not. | Verus proves every `ensures`: `cargo verus verify -p scanml-verified`. CI runs it. The lexer and the append-only check call these functions, not copies. |
| Parser | No panic, no stack overflow and no infinite loop on any input. | Clippy denies indexing, slicing, unchecked arithmetic, `unwrap`, `expect` and `panic`. A progress guard refuses a body member that consumes no token. Nesting is bounded: `MAX_DEPTH`, 512 levels of `{`, `(` and `[` together, and the level past it is the fault `S009`. A group the parser skips whole, a multiplicity or a group in a statement tail, is walked and its levels count toward the same bound. Every command runs on a thread with 64 MiB of stack, `with_stack`, which holds the bound in a debug build. `tests/robustness.rs` runs random bytes, token soups, mutated models, nesting at the bound, one past it, and 100 000 deep, in bodies, parentheses, multiplicity brackets and tail groups. A quoted token in a message is cut at 40 characters, so a fault on a huge identifier stays one line. |
| Expressions | Each construct builds the tree the KerML grammar gives it. | `tests/expr.rs` checks the tree of every operator, precedence level, associativity, literal, postfix form, body and error against an S-expression. |
| Grammar | Accepts the language. | `tests/corpus.rs` parses every file of the release corpus at commit `15e8a465`: 310 `.sysml`, 94 `.kerml`. Sixteen community repositories, 747 files, parse or fail where the pilot fails them, and `tests/parser.rs` and `tests/reference.rs` hold one test per shape they added. |
| Resolver | Finds every declared element the corpus names, and only what the writer may see. Time and memory grow with the model, not with its square. | `tests/corpus.rs` resolves every typing, specialization, import, connector end, redefinition, subsetting and expression name of the corpus: the library alone, each example folder with the library, and the training and validation sets each as one project with the library. Zero unresolved names outside the seven KerML `KNOWN_GAPS`. `tests/diagnostics.rs` holds one test per visibility rule, `tests/reference.rs` one for the owned, inherited, imported order and one for `**`. `tests/robustness.rs` resolves a chain of ten thousand specializations under ten seconds, 0.24 s and 36 MiB measured in release where it took 32 s. The inherited members of a scope sit in one table per scope, shared along a chain that adds nothing, and a cycle cut leaves only the frames inside the cycle out of the memo. `Resolver<'m>` borrows the models it indexes. |

The recursion bound rests on a measurement. On the one mebibyte main thread of a Windows process, a release build overflows at 148 nested bodies or 281 nested parentheses, a debug build at 28 and 36: about 7 KiB of stack per body level in release and 37 KiB in debug. The bound of 512 levels needs under 19 MiB in debug, a third of the 64 MiB `with_stack` reserves. The reserve is virtual: only the pages a parse touches cost memory. A test that nests past what a test thread's two mebibytes hold runs under `with_stack` too.

The grammar itself is not proved. The verified kernel covers the scanning primitives the lexer's and the parser's bounds and termination rest on. The parser's recursive descent, the resolver's lookups and the policy checks are tested, not proved: their specifications are the SysML v2 grammar and the policy, which have no formal statement to prove against.

## Performance

`perf/` holds the harness and its records: `perf/bench.py` measures `scanml parse` per file and over a whole corpus, and writes a record with the parser commit, the binary hash, the machine, the corpus manifest and the peak memory of every run. `perf/README.md` says how to run it and how to compare two records. On a laptop, the whole release corpus, 404 files and 1.7 MiB, parses in about 0.3 s, and process start is about 25 ms. A single file is parsed in one pass with no backtracking, and memory stays near eight times the input size.

## Develop

```sh
sh scripts/corpus.sh                   # fetch the corpus into target/corpus
sh scripts/stdlib.sh                   # vendor the corpus library into stdlib/ and regenerate src/stdlib_files.rs
cargo fmt --all --check
cargo clippy --all-targets             # the deny set is in Cargo.toml [lints]
cargo test --release
cargo verus verify -p scanml-verified  # needs the Verus release on PATH and rust 1.100.1
python -I scripts/matrix/policy.py     # black box: every policy key on refuses its probe, off passes it
python -I scripts/matrix/cli.py        # black box: exit codes, flags, [report], --staged, append-only, explain
```

The two matrix scripts run the installed `scanml` and print one PASS or FAIL line per case. Run them before a release.

CI runs the lint, the tests on Linux and Windows, and the Verus proof.

## Release

Bump `version` in `Cargo.toml`, add a `## [x.y.z]` section to `CHANGELOG.md`, commit, push a tag `vx.y.z`. The release workflow runs every check, refuses a tag that disagrees with the crate version, builds Linux, Windows and macOS binaries, and publishes them with `SHA256SUMS` and the changelog section as notes. A macOS runner that never starts does not hold the release.

The release steps are Rust, in `xtask/src/main.rs`: `cargo xtask version <tag>`, `cargo xtask package <tag> <target>`, `cargo xtask notes <tag>`. Each step stops at the first fault and names the value it saw. The workflows hold shell commands and these steps only. No JavaScript action runs, so no Node.js runtime sits in the chain.

## License

MIT. The embedded standard library under `stdlib/` is the SysML v2 release library, under the Eclipse Public License 2.0, see `stdlib/LICENSE`.
