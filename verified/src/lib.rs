//! The verified scanning kernel. Verus proves every function here against
//! its `requires` and `ensures`. `cargo verus verify -p sysml-verified` runs
//! the proof. Plain `cargo build` compiles the same code with the proofs
//! erased.
//!
//! Two primitives carry the parser's termination and bounds arguments:
//!
//! - `Cursor`: a position in a token list that never passes the last token,
//!   so every peek is in bounds and every bump makes progress or stays at
//!   the end.
//! - `matching_close`: the index of the bracket that closes the one at
//!   `start`, the first position where the nesting depth returns to zero.
//!   The scan stops, and its answer is exactly that position.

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

} // verus!
