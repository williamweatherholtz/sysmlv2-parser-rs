//! The expression parser, construct by construct. Each test parses one
//! expression inside a value and compares the tree to an S-expression.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::missing_panics_doc
)]

use scanml::ast::{Element, Kind};
use scanml::expr::{Arg, ArrowArg, Body, Expr};

/// Print an expression as a fully parenthesized S-expression.
fn sx(e: &Expr) -> String {
    match e {
        Expr::Null => "null".into(),
        Expr::Bool(b) => b.to_string(),
        Expr::Int(n) | Expr::Real(n) => n.clone(),
        Expr::Str(s) => format!("{s:?}"),
        Expr::Infinity => "inf".into(),
        Expr::Ref(q) => q.text(),
        Expr::Metadata(q) => format!("(meta {})", q.text()),
        Expr::Unary(op, a) => format!("(u{op} {})", sx(a)),
        Expr::Binary(op, a, b) => format!("({op} {} {})", sx(a), sx(b)),
        Expr::Conditional(c, a, b) => format!("(if {} {} {})", sx(c), sx(a), sx(b)),
        Expr::Classify(op, a, t) => match a {
            Some(a) => format!("({op} {} {})", sx(a), t.text()),
            None => format!("({op} self {})", t.text()),
        },
        Expr::All(q) => format!("(all {})", q.text()),
        Expr::Chain(a, q) => format!("(chain {} {})", sx(a), q.text()),
        Expr::Index(a, i) => format!("(index {} {})", sx(a), sx(i)),
        Expr::Bracket(a, i) => format!("(bracket {} {})", sx(a), sx(i)),
        Expr::Arrow(a, f, arg) => {
            let arg = match arg {
                ArrowArg::Body(b) => body(b),
                ArrowArg::Function(q) => q.text(),
                ArrowArg::Args(args) => args_sx(args),
            };
            format!("(-> {} {} {arg})", sx(a), f.text())
        }
        Expr::Collect(a, b) => format!("(collect {} {})", sx(a), body(b)),
        Expr::Select(a, b) => format!("(select {} {})", sx(a), body(b)),
        Expr::Invoke(f, args) => format!("(call {} {})", f.text(), args_sx(args)),
        Expr::New(t, args) => format!("(new {} {})", t.text(), args_sx(args)),
        Expr::Body(b) => body(b),
        Expr::Sequence(items) => {
            let items: Vec<String> = items.iter().map(sx).collect();
            format!("(seq {})", items.join(" "))
        }
        other => format!("{other:?}"),
    }
}

fn args_sx(args: &[Arg]) -> String {
    let parts: Vec<String> = args
        .iter()
        .map(|a| match a {
            Arg::Positional(e) => sx(e),
            Arg::Named(n, e) => format!("{n}={}", sx(e)),
        })
        .collect();
    format!("[{}]", parts.join(" "))
}

fn body(b: &Body) -> String {
    let members: Vec<String> = b
        .members
        .iter()
        .map(|m| {
            let kind = match &m.kind {
                Kind::Usage(k) if k.is_empty() => m.prefixes.join(" "),
                Kind::Usage(k) => k.clone(),
                Kind::Relationship(k) => format!("[{k}]"),
                other => format!("{other:?}"),
            };
            let name = m.name.clone().unwrap_or_default();
            match &m.value {
                Some(v) => format!("{kind} {name}={}", sx(v)),
                None => format!("{kind} {name}"),
            }
        })
        .collect();
    let result = b.result.as_ref().map(|r| sx(r)).unwrap_or_default();
    format!("{{{}| {result}}}", members.join("; "))
}

/// Parse `attribute x = <text>;` and print its value.
fn parse(text: &str) -> String {
    let src = format!("package P {{ attribute x = {text}; }}");
    let m = scanml::parse_file("t.sysml", &src).unwrap_or_else(|e| panic!("{text}: {e}"));
    let v = m.roots[0].members[0].value.as_ref().expect("a value");
    sx(v)
}

/// Parse a whole file and return every value in it, in document order.
fn values(src: &str) -> Vec<String> {
    let m = scanml::parse_file("t.sysml", src).unwrap_or_else(|e| panic!("{e}"));
    let mut out = Vec::new();
    for r in &m.roots {
        r.walk(&mut |e: &Element| {
            if let Some(v) = &e.value {
                out.push(sx(v));
            }
        });
    }
    out
}

/// The error of a value that does not parse, as `line:col: message`.
fn error(text: &str) -> String {
    let src = format!("package P {{ attribute x = {text}; }}");
    match scanml::parse_file("t.sysml", &src) {
        Ok(_) => panic!("{text} parsed"),
        Err(e) => format!(
            "{}{}",
            e.span
                .map(|s| format!("{}:{}: ", s.line, s.col))
                .unwrap_or_default(),
            e.message
        ),
    }
}

// ---- literals

#[test]
fn literals() {
    assert_eq!(parse("42"), "42");
    assert_eq!(parse("3.5"), "3.5");
    assert_eq!(parse("1e10"), "1e10");
    assert_eq!(parse("2.5E-3"), "2.5E-3");
    assert_eq!(parse(".5"), "0.5");
    assert_eq!(parse("\"hi there\""), "\"hi there\"");
    assert_eq!(parse("true"), "true");
    assert_eq!(parse("false"), "false");
    assert_eq!(parse("null"), "null");
    assert_eq!(parse("()"), "null");
    assert_eq!(parse("*"), "inf");
}

#[test]
fn a_real_keeps_its_spelling() {
    assert_eq!(parse("10.0"), "10.0");
    assert_eq!(parse("007"), "007");
}

// ---- unary

#[test]
fn unary_operators() {
    assert_eq!(parse("-a"), "(u- a)");
    assert_eq!(parse("+a"), "(u+ a)");
    assert_eq!(parse("~a"), "(u~ a)");
    assert_eq!(parse("not a"), "(unot a)");
    assert_eq!(parse("- -a"), "(u- (u- a))");
    assert_eq!(parse("not not a"), "(unot (unot a))");
}

#[test]
fn unary_binds_tighter_than_exponent() {
    assert_eq!(parse("-a ** b"), "(** (u- a) b)");
    assert_eq!(parse("-a * b"), "(* (u- a) b)");
    assert_eq!(parse("not a and b"), "(and (unot a) b)");
}

// ---- binary precedence, one test per adjacent pair of levels

#[test]
fn exponent_over_multiplication() {
    assert_eq!(parse("a * b ** c"), "(* a (** b c))");
    assert_eq!(parse("a ^ b / c"), "(/ (^ a b) c)");
}

#[test]
fn multiplication_over_addition() {
    assert_eq!(parse("a + b * c"), "(+ a (* b c))");
    assert_eq!(parse("a - b / c"), "(- a (/ b c))");
    assert_eq!(parse("a % b + c"), "(+ (% a b) c)");
}

#[test]
fn addition_over_range() {
    assert_eq!(parse("a + 1 .. b - 1"), "(.. (+ a 1) (- b 1))");
}

#[test]
fn range_over_relational() {
    assert_eq!(parse("a .. b < c"), "(< (.. a b) c)");
    assert_eq!(parse("a <= b .. c"), "(<= a (.. b c))");
}

#[test]
fn relational_over_classification() {
    assert_eq!(parse("a < b istype T"), "(istype (< a b) T)");
}

#[test]
fn classification_over_equality() {
    assert_eq!(parse("a == b istype T"), "(== a (istype b T))");
    assert_eq!(parse("a as T != b"), "(!= (as a T) b)");
}

#[test]
fn equality_over_conjunction() {
    assert_eq!(parse("a == b and c != d"), "(and (== a b) (!= c d))");
    assert_eq!(parse("a === b & c !== d"), "(& (=== a b) (!== c d))");
}

#[test]
fn conjunction_over_xor() {
    assert_eq!(parse("a and b xor c"), "(xor (and a b) c)");
    assert_eq!(parse("a xor b & c"), "(xor a (& b c))");
}

#[test]
fn xor_over_disjunction() {
    assert_eq!(parse("a or b xor c"), "(or a (xor b c))");
    assert_eq!(parse("a | b xor c"), "(| a (xor b c))");
}

#[test]
fn disjunction_over_implication() {
    assert_eq!(parse("a or b implies c"), "(implies (or a b) c)");
}

#[test]
fn implication_over_null_coalescing() {
    assert_eq!(parse("a ?? b implies c"), "(?? a (implies b c))");
}

#[test]
fn left_associative_operators() {
    assert_eq!(parse("a - b - c"), "(- (- a b) c)");
    assert_eq!(parse("a / b / c"), "(/ (/ a b) c)");
    assert_eq!(parse("a and b and c"), "(and (and a b) c)");
    assert_eq!(parse("a implies b implies c"), "(implies (implies a b) c)");
}

#[test]
fn exponent_is_right_associative() {
    assert_eq!(parse("a ** b ** c"), "(** a (** b c))");
    assert_eq!(parse("a ^ b ^ c"), "(^ a (^ b c))");
}

#[test]
fn parentheses_override_precedence() {
    assert_eq!(parse("(a + b) * c"), "(* (+ a b) c)");
    assert_eq!(parse("((a))"), "a");
    assert_eq!(parse("-(a + b)"), "(u- (+ a b))");
}

// ---- classification

#[test]
fn classification_tests() {
    assert_eq!(parse("a istype T"), "(istype a T)");
    assert_eq!(parse("a hastype P::T"), "(hastype a P::T)");
    assert_eq!(parse("a @ T"), "(@ a T)");
    assert_eq!(parse("A @@ M"), "(@@ A M)");
    assert_eq!(parse("a as T"), "(as a T)");
    assert_eq!(parse("A meta M"), "(meta A M)");
}

#[test]
fn classification_on_the_self_reference() {
    assert_eq!(parse("istype T"), "(istype self T)");
    assert_eq!(parse("@ T"), "(@ self T)");
    assert_eq!(parse("hastype T and a"), "(and (hastype self T) a)");
}

#[test]
fn classification_takes_one_operator() {
    // KerMLExpressions.xtext line 167 `ClassificationExpression`: one test
    // or cast on a relational expression, no chain.
    assert_eq!(
        error("a as T istype U"),
        "1:34: \"istype\" follows a classification test, which allows only \"==\" or a looser operator after it"
    );
    assert_eq!(parse("(a as T) istype U"), "(istype (as a T) U)");
}

#[test]
fn extent_of_a_type() {
    assert_eq!(parse("all T"), "(all T)");
    assert_eq!(parse("all P::T->size()"), "(-> (all P::T) size [])");
}

// ---- references and chains

#[test]
fn references() {
    assert_eq!(parse("a"), "a");
    assert_eq!(parse("P::Q::a"), "P::Q::a");
    assert_eq!(parse("a.b.c"), "a.b.c");
    assert_eq!(parse("P::a.b"), "P::a.b");
    assert_eq!(parse("'quoted name'.b"), "quoted name.b");
}

#[test]
fn a_chain_on_a_parenthesized_expression() {
    assert_eq!(parse("(a + b).c"), "(chain (+ a b) c)");
    assert_eq!(parse("f(x).y"), "(chain (call f [x]) y)");
}

#[test]
fn metadata_access() {
    assert_eq!(parse("a.metadata"), "(meta a)");
    assert_eq!(parse("P::a.metadata"), "(meta P::a)");
}

// ---- postfix

#[test]
fn indexing() {
    assert_eq!(parse("a#(1)"), "(index a 1)");
    assert_eq!(parse("a#(i, j)"), "(index a (seq i j))");
    assert_eq!(parse("a#(1)#(2)"), "(index (index a 1) 2)");
}

#[test]
fn brackets_and_units() {
    assert_eq!(parse("a[1]"), "(bracket a 1)");
    assert_eq!(parse("70[mm]"), "(bracket 70 mm)");
    assert_eq!(parse("2.5[SI::kg]"), "(bracket 2.5 SI::kg)");
    assert_eq!(parse("a * 10[m]"), "(* a (bracket 10 m))");
    assert_eq!(parse("-3[s]"), "(u- (bracket 3 s))");
}

#[test]
fn postfix_binds_tighter_than_unary_and_binary() {
    assert_eq!(parse("-a.b"), "(u- a.b)");
    assert_eq!(parse("a + b#(1)"), "(+ a (index b 1))");
    assert_eq!(parse("not a->isEmpty()"), "(unot (-> a isEmpty []))");
}

// ---- invocations

#[test]
fn invocations() {
    assert_eq!(parse("f()"), "(call f [])");
    assert_eq!(parse("f(a)"), "(call f [a])");
    assert_eq!(parse("f(a, b + 1)"), "(call f [a (+ b 1)])");
    assert_eq!(parse("P::f(a)"), "(call P::f [a])");
    assert_eq!(parse("f(a,)"), "(call f [a])");
}

#[test]
fn named_arguments() {
    assert_eq!(parse("f(x = 1, y = a)"), "(call f [x=1 y=a])");
    assert_eq!(parse("f(x = 1, b)"), "(call f [x=1 b])");
    assert_eq!(parse("f(x == 1)"), "(call f [(== x 1)])");
}

#[test]
fn nested_invocations() {
    assert_eq!(parse("f(g(h(a)))"), "(call f [(call g [(call h [a])])])");
}

#[test]
fn a_parenthesized_expression_is_not_invoked() {
    // The group after `(a)` is no argument list, and no tail of an
    // attribute takes it: the value ends at `)`.
    assert_eq!(
        error("(a)(b)"),
        "1:30: expected \";\" or \"{\" after \")\", found \"(\""
    );
}

// ---- collection operations

#[test]
fn arrow_with_a_body() {
    assert_eq!(
        parse("a->select { in x; x > 0 }"),
        "(-> a select {in x| (> x 0)})"
    );
    assert_eq!(
        parse("a->collect { in x : T; x.v }"),
        "(-> a collect {in x| x.v})"
    );
}

#[test]
fn arrow_with_a_function() {
    assert_eq!(parse("a->forAll isPositive"), "(-> a forAll isPositive)");
    assert_eq!(parse("a->reduce P::sum"), "(-> a reduce P::sum)");
}

#[test]
fn arrow_with_arguments() {
    assert_eq!(parse("a->size()"), "(-> a size [])");
    assert_eq!(parse("a->including(b)"), "(-> a including [b])");
    assert_eq!(parse("a->f(x = 1)"), "(-> a f [x=1])");
}

#[test]
fn arrows_chain_left() {
    assert_eq!(
        parse("a->select { in x; x > 0 }->size()"),
        "(-> (-> a select {in x| (> x 0)}) size [])"
    );
}

#[test]
fn collect_and_select_shorthands() {
    assert_eq!(parse("a.{ in x; x.v }"), "(collect a {in x| x.v})");
    assert_eq!(parse("a.?{ in x; x > 0 }"), "(select a {in x| (> x 0)})");
}

// ---- body expressions

#[test]
fn body_with_parameters_and_result() {
    assert_eq!(parse("{ in a; in b; a + b }"), "{in a; in b| (+ a b)}");
}

#[test]
fn body_with_a_typed_parameter() {
    assert_eq!(parse("{ in p : Real; p * 2 }"), "{in p| (* p 2)}");
}

#[test]
fn body_with_a_local_value() {
    assert_eq!(
        parse("{ in a; attribute d = a * 2; d + 1 }"),
        "{in a; attribute d=(* a 2)| (+ d 1)}"
    );
}

#[test]
fn body_without_a_result() {
    assert_eq!(parse("{ in a; }"), "{in a| }");
    assert_eq!(parse("{ }"), "{| }");
}

#[test]
fn body_whose_result_is_a_keyword_word() {
    assert_eq!(parse("{ in a; a }"), "{in a| a}");
}

// ---- conditional

#[test]
fn conditional() {
    assert_eq!(parse("if a ? b else c"), "(if a b c)");
    assert_eq!(
        parse("if a < b ? b - a else a - b"),
        "(if (< a b) (- b a) (- a b))"
    );
}

#[test]
fn nested_conditional() {
    assert_eq!(
        parse("if a ? if b ? 1 else 2 else 3"),
        "(if a (if b 1 2) 3)"
    );
    assert_eq!(
        parse("if a ? 1 else if b ? 2 else 3"),
        "(if a 1 (if b 2 3))"
    );
}

#[test]
fn conditional_inside_arguments_and_parentheses() {
    assert_eq!(parse("f(if a ? 1 else 2)"), "(call f [(if a 1 2)])");
    assert_eq!(parse("(if a ? 1 else 2) + 3"), "(+ (if a 1 2) 3)");
}

#[test]
fn conditional_condition_takes_a_null_coalescing_expression() {
    assert_eq!(parse("if a ?? b ? 1 else 2"), "(if (?? a b) 1 2)");
}

// ---- sequences and new

#[test]
fn sequences() {
    assert_eq!(parse("(a, b)"), "(seq a b)");
    assert_eq!(parse("(a, b, c)"), "(seq a b c)");
    assert_eq!(parse("(a,)"), "(seq a)");
    assert_eq!(parse("(1, 2)->sum()"), "(-> (seq 1 2) sum [])");
}

#[test]
fn constructor() {
    assert_eq!(parse("new T()"), "(new T [])");
    assert_eq!(parse("new P::T(a, x = 1)"), "(new P::T [a x=1])");
}

// ---- nesting and depth

#[test]
fn deep_nesting_parses_and_counts_depth() {
    let text = "((((((((((a))))))))))";
    assert_eq!(parse(text), "a");
    let src = "package P { attribute x = a + (b * (c - (d / e))); }";
    let m = scanml::parse_file("t.sysml", src).unwrap();
    let v = m.roots[0].members[0].value.as_ref().unwrap();
    assert_eq!(v.depth(), 5);
    assert_eq!(
        scanml::parse_file("t.sysml", "package P { attribute x = a; }")
            .unwrap()
            .roots[0]
            .members[0]
            .value
            .as_ref()
            .unwrap()
            .depth(),
        1
    );
}

#[test]
fn walk_visits_every_node() {
    let src = "package P { attribute x = f(a + b, if c ? d else e)->size(); }";
    let m = scanml::parse_file("t.sysml", src).unwrap();
    let v = m.roots[0].members[0].value.as_ref().unwrap();
    let mut n = 0;
    v.walk(&mut |_| n += 1);
    // arrow, call, +, a, b, if, c, d, e
    assert_eq!(n, 9);
}

// ---- errors

#[test]
fn errors_name_the_position() {
    // The value starts at column 27.
    assert_eq!(error("a +"), "1:30: expected an expression, found \";\"");
    assert_eq!(error("(a"), "1:29: expected \")\", found \";\"");
    assert_eq!(error("if a ? b"), "1:35: expected \"else\", found \";\"");
    assert_eq!(error("a->"), "1:30: expected a name, found \";\"");
    assert_eq!(
        error("a->f"),
        "1:31: expected a body, arguments or a function after \"->\", found \";\""
    );
    assert_eq!(
        error("(a + b).metadata"),
        "1:34: \".metadata\" needs an element reference"
    );
    assert_eq!(parse("a.metadata.x"), "(chain (meta a) x)");
}

#[test]
fn a_reserved_word_is_not_an_operand() {
    assert!(error("a + and").contains("unexpected"));
    assert!(error("implies").contains("unexpected"));
}

#[test]
fn an_unterminated_body_is_an_error() {
    assert!(error("{ in a; a").contains("expected"));
}

// ---- placement: where an expression may appear

#[test]
fn values_in_every_position() {
    let src = r"package P {
        attribute a = 1 + 2;
        attribute b := 3;
        attribute c default 4;
        attribute d : Real = 5[m];
        constraint k { a < b }
        requirement r { require constraint { c > d } }
        action act {
            action s1;
            action s2;
            succession first s1 if a > 0 then s2;
            for i in (1, 2, 3) { }
            while a < 10 { }
            assign a := a + 1;
            if a > 0 { }
        }
        calc q { in x; x * 2 }
    }";
    let got = values(src);
    for want in [
        "(+ 1 2)",
        "3",
        "4",
        "(bracket 5 m)",
        "(< a b)",
        "(> c d)",
        "(> a 0)",
        "(seq 1 2 3)",
        "(< a 10)",
        "(+ a 1)",
        "(* x 2)",
    ] {
        assert!(
            got.contains(&want.to_string()),
            "{want} missing from {got:?}"
        );
    }
}

#[test]
fn a_transition_guard_and_a_loop_variable_hold_expressions() {
    let src = r"package P {
        state def S { state a; state b; transition a if x > 1 then b; }
        action A { for n in 1..10 { } }
    }";
    let got = values(src);
    assert!(got.contains(&"(> x 1)".to_string()), "{got:?}");
    assert!(got.contains(&"(.. 1 10)".to_string()), "{got:?}");
}

#[test]
fn a_multiplicity_before_a_value_is_not_an_index() {
    let src = "package P { attribute a [1] = 2; attribute b [0..*] = (1, 2); }";
    assert_eq!(values(src), ["2", "(seq 1 2)"]);
}

#[test]
fn expression_text_from_the_corpus_shapes() {
    // Forms seen across the release corpus, each in its canonical tree.
    assert_eq!(
        parse("speed * 60[s]/1[min] / 1000[m]*1[km]"),
        "(* (/ (/ (* speed (bracket 60 s)) (bracket 1 min)) (bracket 1000 m)) (bracket 1 km))"
    );
    assert_eq!(
        parse("isqrt(a**2 + b**2)"),
        "(call isqrt [(+ (** a 2) (** b 2))])"
    );
    assert_eq!(
        parse("parts->forAll { in p; p.mass > 0[kg] }"),
        "(-> parts forAll {in p| (> p.mass (bracket 0 kg))})"
    );
    assert_eq!(
        parse("x istype Vehicle and not (x hastype Car)"),
        "(and (istype x Vehicle) (unot (hastype x Car)))"
    );
}
