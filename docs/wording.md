# Diagnostic wording

Every message and note a `Diagnostic` carries follows one contract. `src/wording.rs` encodes it as plain string tests. In a debug build the constructors `Diagnostic::at`, `Diagnostic::file`, `note` and `note_text` assert the contract, so every test run checks every message the crate builds. A release build skips the check.

## Rules

- The message starts lowercase. A number, a quoted token, a bracket or a capitalised name followed by a space may start it.
- The message ends without punctuation. No `.`, `!` or `?` at the end.
- No question mark anywhere. A message states a fact, it does not ask.
- No double space, no leading or trailing space.
- No banned word, matched as a whole word in any case: `illegal`, `invalid`, `the following`, `as shown`, `did you mean`, `please`, `unfortunately`, `scanml`. Text inside double quotes is user text and is exempt.
- Names and tokens are quoted in double quotes: `"ISQ" has no member "x"`, `expected ";", found "part"`. A number, a file path, a kind word such as `part` and a policy value such as `UpperCamel` stay bare.
- A quoted span is at most `MAX_QUOTED`, 40 characters. The constructors cut a longer one there and write `...` before the closing quote, so a message never repeats a huge identifier. `clip_quoted` does the cut.
- The message names the identifier, not the expression around it.
- Syntax faults take the shape `expected X, found Y`.
- The message states the problem. It carries no proposal of a fix.
- The tool is never named. A message says what is wrong with the model, not who found it.

## One term for one thing

| Use | Never | For |
|---|---|---|
| name | identifier | what an element is called |
| namespace | package, as a generic word | a scope that holds names. `package` and `library package` stay only as the kind words of the elements that carry them, as `part` or `attribute` do |
| definition | def | a `def` element. `def` is the keyword, `definition` is the word |

## Good

- `expected ";" or "{" after "A", found "part"`
- `namespace "DS_Views" is not defined in any file or library: 134 references`
- `requirement "r" holds no constraint`

## Bad

- `Invalid token.` A capital start, a banned word, a final period.
- `Did you mean "part"?` A question and a fix in the place of the problem.
- `the following expression is illegal` Two banned phrases and the expression in place of the name.
