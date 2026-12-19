//! Expressions of the `KerML` expression grammar, parsed by precedence
//! climbing. One pass, no backtracking. The tree keeps every operator,
//! literal, reference, invocation and body, so a policy can see inside a
//! constraint or a value.

use crate::ast::{Element, QName};

/// A parsed expression.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Expr {
    /// `null` or `()`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// An integer literal, as written.
    Int(String),
    /// A real literal, as written.
    Real(String),
    /// A string literal without its quotes.
    Str(String),
    /// `*`, the infinity literal.
    Infinity,
    /// A feature reference: a qualified name with an optional feature chain.
    Ref(QName),
    /// `X.metadata`.
    Metadata(QName),
    /// A unary operator: `+`, `-`, `~`, `not`.
    Unary(String, Box<Expr>),
    /// A binary operator, including `..`, `??`, `implies`, `and`, `|`.
    Binary(String, Box<Expr>, Box<Expr>),
    /// `if c ? a else b`.
    Conditional(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `x istype T`, `x hastype T`, `x @ T`, `x as T`, `X @@ T`, `X meta T`.
    /// `None` as the operand is the self reference, as in `istype T`.
    Classify(String, Option<Box<Expr>>, QName),
    /// `all T`.
    All(QName),
    /// A feature chain on an expression: `(x).a.b`.
    Chain(Box<Expr>, QName),
    /// `x#(i)`.
    Index(Box<Expr>, Box<Expr>),
    /// `x[i]`, also a unit on a literal: `70[mm]`.
    Bracket(Box<Expr>, Box<Expr>),
    /// `x->f { body }`, `x->f g`, `x->f(args)`.
    Arrow(Box<Expr>, QName, ArrowArg),
    /// `x.{ body }`.
    Collect(Box<Expr>, Body),
    /// `x.?{ body }`.
    Select(Box<Expr>, Body),
    /// `F(args)`.
    Invoke(QName, Vec<Arg>),
    /// `new T(args)`.
    New(QName, Vec<Arg>),
    /// `{ in a; in b; result }`.
    Body(Body),
    /// `(a, b, c)`.
    Sequence(Vec<Expr>),
}

/// What follows `->f`.
#[derive(Debug, Clone)]
pub enum ArrowArg {
    /// A body expression.
    Body(Body),
    /// A reference to a function.
    Function(QName),
    /// An argument list.
    Args(Vec<Arg>),
}

/// An expression body: its members, such as `in p : T;` parameters and
/// local features, and the result expression that closes it.
#[derive(Debug, Clone)]
pub struct Body {
    /// The members before the result, in order.
    pub members: Vec<Element>,
    /// The result expression, when the body ends in one.
    pub result: Option<Box<Expr>>,
}

impl Body {
    /// The names the body declares: every named member.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.members
            .iter()
            .filter_map(|m| m.name.as_deref())
            .collect()
    }

    /// Walk every expression in the body: member values, then the result.
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Expr)) {
        for m in &self.members {
            walk_element(m, f);
        }
        if let Some(r) = &self.result {
            r.walk(f);
        }
    }

    /// The depth of the deepest expression in the body, 0 when empty.
    #[must_use]
    pub fn depth(&self) -> usize {
        let mut max = 0usize;
        self.walk(&mut |e| max = max.max(e.depth()));
        max
    }
}

/// Walk every expression an element holds, through nested members.
pub fn walk_element<'a>(el: &'a Element, f: &mut dyn FnMut(&'a Expr)) {
    if let Some(v) = &el.value {
        v.walk(f);
    }
    for m in &el.members {
        walk_element(m, f);
    }
}

/// One argument of an invocation.
#[derive(Debug, Clone)]
pub enum Arg {
    /// By position.
    Positional(Expr),
    /// By name: `name = value`.
    Named(String, Expr),
}

impl Expr {
    /// Walk this expression and every sub-expression, depth first.
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Expr)) {
        f(self);
        match self {
            Expr::Unary(_, a) => a.walk(f),
            Expr::Binary(_, a, b) => {
                a.walk(f);
                b.walk(f);
            }
            Expr::Conditional(a, b, c) => {
                a.walk(f);
                b.walk(f);
                c.walk(f);
            }
            Expr::Classify(_, Some(a), _) => a.walk(f),
            Expr::Chain(a, _) => a.walk(f),
            Expr::Index(a, b) | Expr::Bracket(a, b) => {
                a.walk(f);
                b.walk(f);
            }
            Expr::Arrow(a, _, arg) => {
                a.walk(f);
                match arg {
                    ArrowArg::Body(b) => b.walk(f),
                    ArrowArg::Function(_) => {}
                    ArrowArg::Args(args) => walk_args(args, f),
                }
            }
            Expr::Collect(a, b) | Expr::Select(a, b) => {
                a.walk(f);
                b.walk(f);
            }
            Expr::Invoke(_, args) | Expr::New(_, args) => walk_args(args, f),
            Expr::Body(b) => b.walk(f),
            Expr::Sequence(items) => {
                for i in items {
                    i.walk(f);
                }
            }
            _ => {}
        }
    }

    /// The depth of the tree: 1 for a leaf.
    #[must_use]
    pub fn depth(&self) -> usize {
        let mut max = 0usize;
        let mut children = |e: &Expr| {
            max = max.max(e.depth());
        };
        match self {
            Expr::Unary(_, a) | Expr::Chain(a, _) | Expr::Classify(_, Some(a), _) => children(a),
            Expr::Binary(_, a, b) | Expr::Index(a, b) | Expr::Bracket(a, b) => {
                children(a);
                children(b);
            }
            Expr::Conditional(a, b, c) => {
                children(a);
                children(b);
                children(c);
            }
            Expr::Arrow(a, _, arg) => {
                children(a);
                match arg {
                    ArrowArg::Body(b) => max = max.max(b.depth()),
                    ArrowArg::Function(_) => {}
                    ArrowArg::Args(args) => args.iter().for_each(|x| children(arg_expr(x))),
                }
            }
            Expr::Collect(a, b) | Expr::Select(a, b) => {
                children(a);
                max = max.max(b.depth());
            }
            Expr::Invoke(_, args) | Expr::New(_, args) => {
                args.iter().for_each(|x| children(arg_expr(x)));
            }
            Expr::Body(b) => max = max.max(b.depth()),
            Expr::Sequence(items) => items.iter().for_each(children),
            _ => {}
        }
        max.saturating_add(1)
    }
}

fn arg_expr(a: &Arg) -> &Expr {
    match a {
        Arg::Positional(e) | Arg::Named(_, e) => e,
    }
}

fn walk_args<'a>(args: &'a [Arg], f: &mut dyn FnMut(&'a Expr)) {
    for a in args {
        arg_expr(a).walk(f);
    }
}
