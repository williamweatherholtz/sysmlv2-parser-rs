//! The verified scanning kernel. Verus proves every function here against
//! its `requires` and `ensures`. `cargo verus verify -p sysml-verified` runs
//! the proof. Plain `cargo build` compiles the same code with the proofs
//! erased.
//!
//! The primitives carry the lexer's and the parser's termination and bounds
//! arguments:
//!
//! - `Cursor`: a position in a token list that never passes the last token,
//!   so every peek is in bounds and every bump makes progress or stays at
//!   the end.
//! - `matching_close`: the index of the bracket that closes the one at
//!   `start`, the first position where the nesting depth returns to zero.
//!   The scan stops, and its answer is exactly that position.
//! - `TextPos`: a character position whose line and column follow the
//!   characters consumed.
//! - `string_close`, `quoted_close`, `pair_end`, `digits_end`: the scans
//!   that end a string, a quoted name, a comment and a digit run. Each is
//!   proved equal to a one-line recursive definition of what it finds.
//! - `trim_bounds`: the bounds of a byte line without its blank ends, for
//!   the append-only check.

use vstd::prelude::*;

verus! {

/// The structural class of a token, all the scanner needs to know.
#[derive(PartialEq, Eq, Structural, Clone, Copy, Debug)]
pub enum Class {
    /// `(`
    OpenParen,
    /// `)`
    CloseParen,
    /// `[`
    OpenBracket,
    /// `]`
    CloseBracket,
    /// `{`
    OpenBrace,
    /// `}`
    CloseBrace,
    /// Any other token.
    Other,
}

/// The change in nesting depth that one token of the pair `open`/`close` makes.
pub open spec fn step(c: Class, open: Class, close: Class) -> int {
    if c == open { 1 } else if c == close { -1 } else { 0 }
}

/// The nesting depth after the tokens in `[start, i)`, counting `open` up
/// and `close` down.
pub open spec fn depth(cs: Seq<Class>, start: int, i: int, open: Class, close: Class) -> int
    decreases i - start,
{
    if i <= start {
        0
    } else {
        depth(cs, start, i - 1, open, close) + step(cs[i - 1], open, close)
    }
}

/// The index of the token that closes the `open` at `start`: the first `e`
/// after `start` at which the depth of `[start, e]` is zero. `None` when
/// the brackets never balance before the end.
pub fn matching_close(cs: &Vec<Class>, start: usize, open: Class, close: Class) -> (r: Option<usize>)
    requires
        start < cs.len(),
        cs[start as int] == open,
        open != close,
    ensures
        match r {
            Some(e) => {
                &&& start < e < cs.len()
                &&& cs[e as int] == close
                &&& depth(cs@, start as int, e as int + 1, open, close) == 0
                &&& forall|j: int| start < j <= e ==> depth(cs@, start as int, j, open, close) > 0
            },
            None => forall|j: int| start < j <= cs.len() ==> depth(cs@, start as int, j, open, close) > 0,
        },
{
    let mut i: usize = start + 1;
    let mut d: usize = 1;
    proof {
        // Unfold depth once at start + 1: only the opening token counts.
        assert(depth(cs@, start as int, start as int + 1, open, close)
            == depth(cs@, start as int, start as int, open, close) + step(cs@[start as int], open, close));
        assert(depth(cs@, start as int, start as int, open, close) == 0);
        assert(depth(cs@, start as int, start as int + 1, open, close) == 1);
        assert forall|j: int| start < j <= i implies depth(cs@, start as int, j, open, close) > 0 by {
            assert(j == start + 1);
        }
    }
    while i < cs.len()
        invariant
            start < i <= cs.len(),
            open != close,
            cs@[start as int] == open,
            d as int == depth(cs@, start as int, i as int, open, close),
            d >= 1,
            d <= i - start,
            forall|j: int| start < j <= i ==> depth(cs@, start as int, j, open, close) > 0,
        decreases cs.len() - i,
    {
        let c = cs[i];
        proof {
            assert(depth(cs@, start as int, i as int + 1, open, close)
                == depth(cs@, start as int, i as int, open, close) + step(cs@[i as int], open, close));
        }
        if c == open {
            d = d + 1;
        } else if c == close {
            d = d - 1;
            if d == 0 {
                proof {
                    assert(depth(cs@, start as int, i as int + 1, open, close) == 0);
                }
                return Some(i);
            }
        }
        i = i + 1;
        proof {
            assert(d as int == depth(cs@, start as int, i as int, open, close));
            assert forall|j: int| start < j <= i implies depth(cs@, start as int, j, open, close) > 0 by {
                if j == i {
                    assert(depth(cs@, start as int, j, open, close) == d as int);
                }
            }
        }
    }
    None
}

/// A position in a token list whose last token is the end marker. The
/// position never passes the last index, so a peek is always in bounds.
pub struct Cursor {
    /// Current index.
    pub pos: usize,
    /// Number of tokens, at least one.
    pub len: usize,
}

impl Cursor {
    /// The invariant every method keeps.
    pub open spec fn wf(&self) -> bool {
        0 < self.len && self.pos < self.len
    }

    /// A cursor at the first token of `len` tokens.
    pub fn new(len: usize) -> (c: Cursor)
        requires 0 < len,
        ensures c.wf(), c.pos == 0, c.len == len,
    {
        Cursor { pos: 0, len }
    }

    /// Move to the next token, or stay on the last one.
    pub fn bump(&mut self)
        requires old(self).wf(),
        ensures
            final(self).wf(),
            final(self).len == old(self).len,
            old(self).pos + 1 < old(self).len ==> final(self).pos == old(self).pos + 1,
            old(self).pos + 1 >= old(self).len ==> final(self).pos == old(self).pos,
    {
        if self.pos + 1 < self.len {
            self.pos = self.pos + 1;
        }
    }

    /// The index `n` tokens ahead, clamped to the last token.
    pub fn ahead(&self, n: usize) -> (i: usize)
        requires self.wf(),
        ensures i < self.len, i >= self.pos, i <= self.pos + n,
    {
        if n < self.len - self.pos - 1 {
            self.pos + n
        } else {
            self.len - 1
        }
    }

    /// Whether the cursor sits on the last token.
    pub fn at_end(&self) -> (b: bool)
        requires self.wf(),
        ensures b == (self.pos + 1 == self.len),
    {
        self.pos + 1 == self.len
    }
}

/// A position in source text: byte-free character index plus line and column.
pub struct TextPos {
    /// Index of the next character.
    pub i: usize,
    /// Line, from 1.
    pub line: usize,
    /// Column, from 1.
    pub col: usize,
}

impl TextPos {
    /// The start of a text.
    pub fn start() -> (p: TextPos)
        ensures p.i == 0, p.line == 1, p.col == 1,
    {
        TextPos { i: 0, line: 1, col: 1 }
    }

    /// Consume one character `c`: the index advances by one, a newline
    /// starts a new line at column one, any other character moves the column.
    pub fn advance(&mut self, c: char)
        requires
            old(self).i < usize::MAX,
            old(self).line < usize::MAX,
            old(self).col < usize::MAX,
        ensures
            final(self).i == old(self).i + 1,
            c == '\n' ==> final(self).line == old(self).line + 1 && final(self).col == 1,
            c != '\n' ==> final(self).line == old(self).line && final(self).col == old(self).col + 1,
    {
        self.i = self.i + 1;
        if c == '\n' {
            self.line = self.line + 1;
            self.col = 1;
        } else {
            self.col = self.col + 1;
        }
    }
}

/// The index of the `"` that closes a string whose body starts at `i`. A
/// `\\` and the character after it are skipped. `None` when the text ends
/// first.
pub open spec fn string_close_spec(cs: Seq<char>, i: nat) -> Option<nat>
    decreases cs.len() - i,
{
    if i >= cs.len() {
        None
    } else if cs[i as int] == '\\' && i + 1 < cs.len() {
        string_close_spec(cs, i + 2)
    } else if cs[i as int] == '"' {
        Some(i)
    } else {
        string_close_spec(cs, i + 1)
    }
}

/// The scan that `string_close_spec` defines.
pub fn string_close(cs: &Vec<char>, start: usize) -> (r: Option<usize>)
    ensures
        match r {
            Some(e) => string_close_spec(cs@, start as nat) == Some(e as nat),
            None => string_close_spec(cs@, start as nat).is_none(),
        },
{
    let mut i: usize = start;
    while i < cs.len()
        invariant
            start <= i,
            string_close_spec(cs@, start as nat) == string_close_spec(cs@, i as nat),
        decreases cs.len() - i,
    {
        let c = cs[i];
        if c == '\\' && i + 1 < cs.len() {
            i = i + 2;
        } else if c == '"' {
            return Some(i);
        } else {
            i = i + 1;
        }
    }
    None
}

/// The index of the `'` that closes a quoted name whose body starts at `i`.
/// `None` when a line break or the end of the text comes first.
pub open spec fn quoted_close_spec(cs: Seq<char>, i: nat) -> Option<nat>
    decreases cs.len() - i,
{
    if i >= cs.len() {
        None
    } else if cs[i as int] == '\'' {
        Some(i)
    } else if cs[i as int] == '\n' {
        None
    } else {
        quoted_close_spec(cs, i + 1)
    }
}

/// The scan that `quoted_close_spec` defines.
pub fn quoted_close(cs: &Vec<char>, start: usize) -> (r: Option<usize>)
    ensures
        match r {
            Some(e) => quoted_close_spec(cs@, start as nat) == Some(e as nat),
            None => quoted_close_spec(cs@, start as nat).is_none(),
        },
{
    let mut i: usize = start;
    while i < cs.len()
        invariant
            start <= i,
            quoted_close_spec(cs@, start as nat) == quoted_close_spec(cs@, i as nat),
        decreases cs.len() - i,
    {
        let c = cs[i];
        if c == '\'' {
            return Some(i);
        } else if c == '\n' {
            return None;
        } else {
            i = i + 1;
        }
    }
    None
}

/// The index after the first `a` `b` pair at or after `i`. `None` when
/// there is none.
pub open spec fn pair_end_spec(cs: Seq<char>, i: nat, a: char, b: char) -> Option<nat>
    decreases cs.len() - i,
{
    if i + 1 >= cs.len() {
        None
    } else if cs[i as int] == a && cs[i as int + 1] == b {
        Some(i + 2)
    } else {
        pair_end_spec(cs, i + 1, a, b)
    }
}

/// The scan that `pair_end_spec` defines.
pub fn pair_end(cs: &Vec<char>, start: usize, a: char, b: char) -> (r: Option<usize>)
    requires start <= cs.len(),
    ensures
        match r {
            Some(e) => pair_end_spec(cs@, start as nat, a, b) == Some(e as nat),
            None => pair_end_spec(cs@, start as nat, a, b).is_none(),
        },
{
    let mut i: usize = start;
    while i < cs.len() && i + 1 < cs.len()
        invariant
            start <= i <= cs.len(),
            pair_end_spec(cs@, start as nat, a, b) == pair_end_spec(cs@, i as nat, a, b),
        decreases cs.len() - i,
    {
        if cs[i] == a && cs[i + 1] == b {
            return Some(i + 2);
        }
        i = i + 1;
    }
    None
}

/// An ASCII digit.
pub open spec fn is_digit(c: char) -> bool {
    c == '0' || c == '1' || c == '2' || c == '3' || c == '4' || c == '5' || c == '6' || c == '7'
        || c == '8' || c == '9'
}

fn digit(c: char) -> (b: bool)
    ensures b == is_digit(c),
{
    c == '0' || c == '1' || c == '2' || c == '3' || c == '4' || c == '5' || c == '6' || c == '7'
        || c == '8' || c == '9'
}

/// The end of the digit run that starts at `start`: every character in
/// `[start, e)` is a digit, and the one at `e` is not, or `e` is the end.
pub fn digits_end(cs: &Vec<char>, start: usize) -> (e: usize)
    requires start <= cs.len(),
    ensures
        start <= e <= cs.len(),
        forall|j: int| start <= j < e ==> is_digit(cs@[j]),
        e < cs.len() ==> !is_digit(cs@[e as int]),
{
    let mut i: usize = start;
    while i < cs.len()
        invariant
            start <= i <= cs.len(),
            forall|j: int| start <= j < i ==> is_digit(cs@[j]),
        decreases cs.len() - i,
    {
        if !digit(cs[i]) {
            return i;
        }
        i = i + 1;
    }
    i
}

/// An ASCII blank: space, tab, line feed, vertical tab, form feed or
/// carriage return.
pub open spec fn is_blank(b: u8) -> bool {
    b == 32 || b == 9 || b == 10 || b == 11 || b == 12 || b == 13
}

fn blank(b: u8) -> (r: bool)
    ensures r == is_blank(b),
{
    b == 32 || b == 9 || b == 10 || b == 11 || b == 12 || b == 13
}

/// The bounds `[lo, hi)` of a byte line without its blank ends. Empty when
/// the line is blank. Otherwise the bytes at `lo` and `hi - 1` are not
/// blank, and every byte outside is.
pub fn trim_bounds(s: &Vec<u8>) -> (r: (usize, usize))
    ensures
        r.0 <= r.1 <= s.len(),
        forall|j: int| 0 <= j < r.0 ==> is_blank(s@[j]),
        forall|j: int| r.1 <= j < s.len() ==> is_blank(s@[j]),
        r.0 < r.1 ==> !is_blank(s@[r.0 as int]) && !is_blank(s@[r.1 as int - 1]),
{
    let mut lo: usize = 0;
    while lo < s.len() && blank(s[lo])
        invariant
            lo <= s.len(),
            forall|j: int| 0 <= j < lo ==> is_blank(s@[j]),
        decreases s.len() - lo,
    {
        lo = lo + 1;
    }
    if lo == s.len() {
        return (lo, lo);
    }
    let mut hi: usize = s.len();
    while hi > lo + 1 && blank(s[hi - 1])
        invariant
            lo < hi <= s.len(),
            !is_blank(s@[lo as int]),
            forall|j: int| hi <= j < s.len() ==> is_blank(s@[j]),
        decreases hi,
    {
        hi = hi - 1;
    }
    (lo, hi)
}

} // verus!
