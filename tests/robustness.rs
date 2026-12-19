#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unreadable_literal,
    clippy::missing_panics_doc
)]

//! The parser never panics, never overflows its stack and always stops, on
//! any input. Random bytes, random token soups and mutated real models all
//! return Ok or Err. Nesting is bounded at `MAX_DEPTH`: the level past it
//! is the fault `S009`, not a crash, and the bound fits the stack
//! `with_stack` gives in a debug build.

use std::panic::catch_unwind;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const ATOMS: &[&str] = &[
    "package",
    "library",
    "part",
    "def",
    "attribute",
    "port",
    "connect",
    "to",
    "from",
    "by",
    "satisfy",
    "requirement",
    "{",
    "}",
    ";",
    ":",
    ":>",
    ":>>",
    "::>",
    "::",
    "=",
    "[",
    "]",
    "(",
    ")",
    "*",
    "**",
    "#",
    "@",
    "~",
    ".",
    "->",
    "doc",
    "/*",
    "*/",
    "//",
    "'",
    "\"",
    "x",
    "A::B",
    "end",
    "if",
    "then",
    "else",
    "import",
    "all",
    "enum",
    "use case",
    "action",
    "succession",
    "flow",
    "first",
    "subject",
    "objective",
    "constraint",
    "assert",
    "calc",
    "return",
    "in",
    "out",
    "variant",
    "variation",
    "1",
    "2.5",
    "\n",
    " ",
    "\t",
    "locale",
    "rep",
    "language",
    "comment",
    "about",
    "alias",
    "for",
    "default",
    "ordered",
    "nonunique",
    "crosses",
    "via",
];

fn no_panic(src: &str) {
    let r = catch_unwind(|| scanml::parse_file("fuzz.sysml", src).map(|_| ()).err());
    assert!(r.is_ok(), "panicked on input {src:?}");
    let r = catch_unwind(|| scanml::parse_file_all("fuzz.sysml", src).1.len());
    assert!(r.is_ok(), "recovering parse panicked on input {src:?}");
}

#[test]
fn random_bytes_never_panic() {
    let mut rng = Rng(0x9e3779b97f4a7c15);
    for _ in 0..3000 {
        let len = rng.below(64);
        let bytes: Vec<u8> = (0..len).map(|_| rng.below(128) as u8).collect();
        no_panic(&String::from_utf8_lossy(&bytes));
    }
}

#[test]
fn token_soups_never_panic() {
    let mut rng = Rng(0x2545f4914f6cdd1d);
    for _ in 0..6000 {
        let len = rng.below(40);
        let src: String = (0..len)
            .map(|_| ATOMS[rng.below(ATOMS.len())])
            .collect::<Vec<_>>()
            .join(" ");
        no_panic(&src);
    }
}

#[test]
fn mutated_models_never_panic() {
    let good = std::fs::read_to_string(format!(
        "{}/tests/fixtures/good.sysml",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let mut rng = Rng(0xdeadbeefcafef00d);
    let chars: Vec<char> = good.chars().collect();
    for _ in 0..1500 {
        let mut m = chars.clone();
        for _ in 0..=rng.below(4) {
            let i = rng.below(m.len());
            match rng.below(3) {
                0 => {
                    m.remove(i);
                }
                1 => {
                    let atom = ATOMS[rng.below(ATOMS.len())];
                    for (k, c) in atom.chars().enumerate() {
                        m.insert(i + k, c);
                    }
                }
                _ => m[i] = ['{', '}', ';', ':', '(', ')', '[', ']', '*', '/'][rng.below(10)],
            }
        }
        no_panic(&m.iter().collect::<String>());
    }
}

/// `depth` bodies nested under one package.
fn nested_bodies(depth: usize) -> String {
    format!(
        "package P {{ {}{} }}",
        "part p { ".repeat(depth),
        "}".repeat(depth)
    )
}

/// `depth` parentheses nested in one value.
fn nested_parens(depth: usize) -> String {
    format!(
        "package P {{ attribute a = {}1{}; }}",
        "(".repeat(depth),
        ")".repeat(depth)
    )
}

#[test]
fn deep_nesting_does_not_overflow_at_corpus_depth() {
    // The release corpus nests ten levels deep. Twenty times that.
    let src = nested_bodies(200);
    scanml::with_stack(move || {
        no_panic(&src);
        assert!(scanml::parse_file("deep.sysml", &src).is_ok());
    });
}

#[test]
fn nesting_at_the_bound_parses_and_one_past_it_is_a_fault() {
    scanml::with_stack(|| {
        // The package is level one, so MAX_DEPTH - 1 bodies reach the bound.
        let at = nested_bodies(scanml::MAX_DEPTH - 1);
        assert!(scanml::parse_file("at.sysml", &at).is_ok());
        let past = nested_bodies(scanml::MAX_DEPTH);
        let e = scanml::parse_file("past.sysml", &past).unwrap_err();
        assert_eq!(e.code, scanml::Code::TooDeep);
        assert_eq!(e.message, "nesting is deeper than 512 levels");
        // The recovering parse reports the level once and skips the group.
        let (_, faults) = scanml::parse_file_all("past.sysml", &past);
        assert_eq!(faults.len(), 1, "{faults:?}");
        assert_eq!(faults[0].code, scanml::Code::TooDeep);
    });
}

#[test]
fn expression_nesting_counts_toward_the_bound() {
    scanml::with_stack(|| {
        // The package and the attribute are two levels, the value's own
        // `expr_bp` a third, and each parenthesis one more.
        let at = nested_parens(scanml::MAX_DEPTH - 3);
        let r = scanml::parse_file("at.sysml", &at);
        assert!(r.is_ok(), "{:?}", r.err());
        let past = nested_parens(scanml::MAX_DEPTH - 2);
        let e = scanml::parse_file("past.sysml", &past).unwrap_err();
        assert_eq!(e.code, scanml::Code::TooDeep);
    });
}

#[test]
fn nesting_far_past_the_bound_is_a_fault_not_a_crash() {
    scanml::with_stack(|| {
        for src in [nested_bodies(100_000), nested_parens(100_000)] {
            let e = scanml::parse_file("far.sysml", &src).unwrap_err();
            assert_eq!(e.code, scanml::Code::TooDeep);
            let (_, faults) = scanml::parse_file_all("far.sysml", &src);
            assert!(
                faults.iter().all(|d| d.code == scanml::Code::TooDeep),
                "{faults:?}"
            );
        }
    });
}

/// A specialization chain of `n` usages, `p_i :> p_{i-1}`, in one package.
fn specialization_chain(n: usize) -> String {
    let mut src = String::from("package P {\npart p0;\n");
    for i in 1..n {
        src.push_str(&format!("part p{i} :> p{};\n", i - 1));
    }
    src.push('}');
    src
}

#[test]
fn a_long_specialization_chain_resolves_in_linear_time_and_memory() {
    // Before the inherited table, a lookup from `p_i` walked and memoized
    // every base below it: n squared entries, 32 s for ten thousand in a
    // release build. Now one table serves the chain, 0.24 s. The bound is
    // loose for a slow runner and holds in a debug build.
    let src = specialization_chain(10_000);
    scanml::with_stack(move || {
        let mut models = vec![scanml::parse_file("chain.sysml", &src).unwrap()];
        let lib = scanml::stdlib::load(&scanml::stdlib::roots_needed(&models)).unwrap();
        models.extend(lib);
        let start = std::time::Instant::now();
        let out = scanml::resolve::check_with_redefinitions(&models, 1);
        assert!(out.is_empty(), "{out:?}");
        let took = start.elapsed();
        assert!(took.as_secs() < 10, "the chain took {took:?}");
    });
}

/// `depth` brackets nested in one multiplicity.
fn nested_brackets(depth: usize) -> String {
    format!(
        "package P {{ part p {}1{}; }}",
        "[".repeat(depth),
        "]".repeat(depth)
    )
}

/// `depth` parentheses nested in the tail of a statement.
fn nested_tail_parens(depth: usize) -> String {
    format!(
        "package P {{ succession s first a then b {}{}; }}",
        "(".repeat(depth),
        ")".repeat(depth)
    )
}

#[test]
fn skipped_groups_count_toward_the_bound() {
    // The package and the part are two levels, each bracket one more. A
    // skipped group is walked, not parsed, and its levels still count.
    let at = nested_brackets(scanml::MAX_DEPTH - 2);
    assert!(scanml::parse_file("at.sysml", &at).is_ok());
    let past = nested_brackets(scanml::MAX_DEPTH - 1);
    let e = scanml::parse_file("past.sysml", &past).unwrap_err();
    assert_eq!(e.code, scanml::Code::TooDeep);
    let e = scanml::parse_file("far.sysml", &nested_brackets(100_000)).unwrap_err();
    assert_eq!(e.code, scanml::Code::TooDeep);
    // The same for a group inside a statement tail.
    let e = scanml::parse_file("tail.sysml", &nested_tail_parens(100_000)).unwrap_err();
    assert_eq!(e.code, scanml::Code::TooDeep);
    assert!(scanml::parse_file("tail.sysml", &nested_tail_parens(10)).is_ok());
}
