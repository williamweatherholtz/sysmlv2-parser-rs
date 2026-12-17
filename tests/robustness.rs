#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unreadable_literal,
    clippy::missing_panics_doc
)]

//! The parser never panics and always stops, on any input. Random bytes,
//! random token soups and mutated real models all return Ok or Err.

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

#[test]
fn deep_nesting_does_not_overflow_at_corpus_depth() {
    let depth = 200;
    let src = format!(
        "package P {{ {}{} }}",
        "part p { ".repeat(depth),
        "}".repeat(depth)
    );
    no_panic(&src);
    assert!(scanml::parse_file("deep.sysml", &src).is_ok());
}
