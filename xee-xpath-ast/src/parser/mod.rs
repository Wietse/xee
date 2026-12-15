mod axis_node_test;
mod kind_test;
mod name;
mod parser_core;
mod pattern;
mod primary;
mod signature;
mod types;
mod xpath_type;

use chumsky::input::Stream;
use chumsky::inspector::SimpleState;
use chumsky::{input::ValueInput, prelude::*};

use std::borrow::Cow;

use xee_name::VariableNames;
use xee_xpath_lexer::{lexer, Token};

use crate::ast;
use crate::ast::unique_names;
use crate::ast::Span;
use crate::error::ParserError;
use crate::{Namespaces, XPathDialect};

use super::parser::parser_core::parser;
use super::parser::types::{BoxedParser, State};

/// Adjust a freshly-lexed token for the parsing dialect.
///
/// The lexer unconditionally emits `INF` / `NaN` as their own tokens so the
/// XBRL Formula dialect can treat a bare one as an `xs:double` literal (see
/// `parser/primary.rs`). In any other dialect they are ordinary names, so a
/// bare `Inf` / `Nan` is folded back into an `NCName` and parsing matches
/// standard XPath exactly. QName and wildcard forms (`p:INF`, `INF:*`) are
/// reconstructed earlier, by the lexer's explicit-whitespace step, so only a
/// genuinely bare token ever reaches here.
fn apply_dialect(token: Token<'_>, dialect: XPathDialect) -> Token<'_> {
    match dialect {
        XPathDialect::XbrlFormula => token,
        XPathDialect::Standard => match token {
            Token::Inf => Token::NCName("INF"),
            Token::Nan => Token::NCName("NaN"),
            other => other,
        },
    }
}

fn create_token_iter(
    src: &str,
    dialect: XPathDialect,
) -> impl Iterator<Item = (Token<'_>, SimpleSpan)> + '_ {
    lexer(src).map(move |(tok, span)| (apply_dialect(tok, dialect), span.into()))
}

fn tokens(src: &str, dialect: XPathDialect) -> impl ValueInput<'_, Token = Token<'_>, Span = Span> {
    Stream::from_iter(create_token_iter(src, dialect))
        .map((src.len()..src.len()).into(), |(tok, span)| (tok, span))
}

fn parse<'a, I, T>(
    parser: BoxedParser<'a, I, T>,
    input: I,
    namespaces: Cow<'a, Namespaces>,
) -> std::result::Result<T, ParserError>
where
    I: ValueInput<'a, Token = Token<'a>, Span = Span>,
    T: std::fmt::Debug,
{
    let mut state = SimpleState(State { namespaces });
    parser
        .parse_with_state(input, &mut state)
        .into_result()
        .map_err(|e| e.into_iter().next().unwrap())
}

impl ast::XPath {
    pub fn parse<'a>(
        input: &'a str,
        namespaces: &'a Namespaces,
        variable_names: &'a VariableNames,
    ) -> Result<Self, ParserError> {
        Self::parse_with_dialect(input, namespaces, variable_names, XPathDialect::Standard)
    }

    /// Parse an XPath expression in a specific grammar [`XPathDialect`].
    ///
    /// [`Self::parse`] is the same thing with [`XPathDialect::Standard`].
    pub fn parse_with_dialect<'a>(
        input: &'a str,
        namespaces: &'a Namespaces,
        variable_names: &'a VariableNames,
        dialect: XPathDialect,
    ) -> Result<Self, ParserError> {
        let mut xpath = parse(
            parser().xpath,
            tokens(input, dialect),
            Cow::Borrowed(namespaces),
        )?;
        // rename all variables to unique names
        unique_names(&mut xpath, variable_names);
        Ok(xpath)
    }

    // parse xpath, and then a single }
    // This is useful to support XSLT value templates
    pub fn parse_value_template<'a>(
        input: &'a str,
        namespaces: &'a Namespaces,
        variable_names: &'a VariableNames,
    ) -> Result<Self, ParserError> {
        let mut state = SimpleState(State {
            namespaces: Cow::Borrowed(namespaces),
        });
        let r = parser()
            .xpath_right_brace
            .parse_with_state(tokens(input, XPathDialect::Standard), &mut state);
        let (output, errors) = r.into_output_errors();
        if let Some(mut xpath) = output {
            // rename all variables to unique names
            unique_names(&mut xpath, variable_names);
            Ok(xpath)
        } else {
            Err(errors.into_iter().next().unwrap())
        }
    }
}

impl ast::ExprSingle {
    pub fn parse(src: &str) -> Result<ast::ExprSingleS, ParserError> {
        let namespaces = Namespaces::default();
        parse(
            parser().expr_single,
            tokens(src, XPathDialect::Standard),
            Cow::Owned(namespaces),
        )
    }
}

impl ast::Signature {
    pub fn parse<'a>(input: &'a str, namespaces: &'a Namespaces) -> Result<Self, ParserError> {
        parse(
            parser().signature,
            tokens(input, XPathDialect::Standard),
            Cow::Borrowed(namespaces),
        )
    }
}

pub fn parse_kind_test(src: &str) -> Result<ast::KindTest, ParserError> {
    let namespaces = Namespaces::default();
    parse(
        parser().kind_test,
        tokens(src, XPathDialect::Standard),
        Cow::Owned(namespaces),
    )
}

pub fn parse_sequence_type<'a>(
    input: &'a str,
    namespaces: &'a Namespaces,
) -> Result<ast::SequenceType, ParserError> {
    parse(
        parser().sequence_type,
        tokens(input, XPathDialect::Standard),
        Cow::Borrowed(namespaces),
    )
}

pub fn parse_item_type<'a>(
    input: &'a str,
    namespaces: &'a Namespaces,
) -> Result<ast::ItemType, ParserError> {
    parse(
        parser().item_type,
        tokens(input, XPathDialect::Standard),
        Cow::Borrowed(namespaces),
    )
}

/// A name as it is written in the text of an expression: an EQName, so
/// `prefix:local`, `local` or `Q{uri}local`, with whitespace and comments
/// around it. A string that becomes a QName while an expression runs is
/// a lexical `xs:QName` and is not read with this.
pub fn parse_name<'a>(src: &'a str, namespaces: &'a Namespaces) -> Result<ast::NameS, ParserError> {
    parse(
        parser().name,
        tokens(src, XPathDialect::Standard),
        Cow::Borrowed(namespaces),
    )
}

#[cfg(test)]
mod tests {

    use super::*;

    use ahash::HashSetExt;
    use insta::assert_ron_snapshot;

    fn parse_xpath_simple(src: &str) -> Result<ast::XPath, ParserError> {
        let namespaces = Namespaces::default();
        parse(
            parser().xpath,
            tokens(src, XPathDialect::Standard),
            Cow::Owned(namespaces),
        )
    }

    fn parse_xpath_simple_element_ns(src: &str) -> Result<ast::XPath, ParserError> {
        let namespaces = Namespaces::new(
            Namespaces::default_namespaces(),
            "http://example.com".to_string(),
            "".to_string(),
        );
        parse(
            parser().xpath,
            tokens(src, XPathDialect::Standard),
            Cow::Owned(namespaces),
        )
    }

    #[test]
    fn test_unprefixed_name() {
        let namespaces = Namespaces::default();
        assert_ron_snapshot!(parse_name("foo", &namespaces));
    }

    #[test]
    fn test_prefixed_name() {
        let namespaces = Namespaces::default();
        assert_ron_snapshot!(parse_name("xs:foo", &namespaces));
    }

    #[test]
    fn test_qualified_name() {
        let namespaces = Namespaces::default();
        assert_ron_snapshot!(parse_name("Q{http://example.com}foo", &namespaces));
    }

    #[test]
    fn test_literal() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1"));
    }

    #[test]
    fn test_var_ref() {
        assert_ron_snapshot!(ast::ExprSingle::parse("$foo"));
    }

    #[test]
    fn test_expr_single_addition() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 + 2"));
    }

    #[test]
    fn test_simple_map_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 ! 2"));
    }

    #[test]
    fn test_unary_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("-1"));
    }

    #[test]
    fn test_additive_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 + 2"));
    }

    #[test]
    fn test_additive_expr_repeat() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 + 2 + 3"));
    }

    #[test]
    fn test_or_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 or 2"));
    }

    #[test]
    fn test_and_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 and 2"));
    }

    #[test]
    fn test_comparison_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 < 2"));
    }

    #[test]
    fn test_concat_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("'a' || 'b'"));
    }

    #[test]
    fn test_nested_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 + (2 * 3)"));
    }

    // A comparison's left operand used to be parsed twice whenever no
    // comparison operator followed it, at every nesting level, so parse time
    // grew 2x per level (4x for a parenthesized argument): `fn:abs((X))`
    // nested 12 deep took minutes, and input that fails to parse was just as
    // slow. Each case nests its shape 40 deep around its seed; a re-parse at
    // every level, of either operand, on input that parses or input that
    // fails, would be at least 2^40 parses, so this finishes only if parsing
    // is not exponential. The parse runs on its own thread so a regression
    // fails instead of hanging the suite. The thread's stack is sized for
    // debug-build frames at this depth: the test is about time, not stack
    // depth.
    #[test]
    fn test_deep_nesting_parses_without_exponential_backtracking() {
        // (shape, seed, whether the result parses)
        const CASES: [(&str, &str, bool); 7] = [
            ("fn:abs(X)", "1", true),
            ("fn:abs((X))", "1", true),
            ("(X)", "1", true),
            ("fn:concat(X, (2))", "1", true),
            ("(1 = X)", "1", true),
            ("(X)", ",", false),
            ("fn:abs((X))", "1 +", false),
        ];
        let (tx, rx) = std::sync::mpsc::channel();
        let stack_size = 64 * 1024 * 1024;
        std::thread::Builder::new()
            .stack_size(stack_size)
            .spawn(move || {
                for (shape, seed, _) in CASES {
                    let mut src = seed.to_string();
                    for _ in 0..40 {
                        src = shape.replace('X', &src);
                    }
                    tx.send(ast::ExprSingle::parse(&src).is_ok()).unwrap();
                }
            })
            .unwrap();
        for (shape, seed, parses) in CASES {
            match rx.recv_timeout(std::time::Duration::from_secs(60)) {
                Ok(ok) => assert_eq!(ok, parses, "{shape} nested 40 deep around {seed:?}"),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    panic!("{shape} nested 40 deep around {seed:?} did not finish within 60 s")
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    panic!("the parse thread panicked on {shape} around {seed:?}")
                }
            }
        }
    }

    // The parser's map closures used to clone each parsed operand, argument
    // or path into the node built over it, so every level copied the whole
    // subtree below it: an arrow chain of 16,384 links took 173 s to parse in
    // release (4,096: 4 s). With the operands moved it is linear. The stack is
    // large so that debug-build frames cannot turn this into a stack test.
    #[test]
    fn test_long_arrow_chain_parses_in_linear_time() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(move || {
                let src = format!("1{}", " => fn:abs()".repeat(16_000));
                let parsed =
                    ast::XPath::parse(&src, &Namespaces::default(), &VariableNames::default());
                tx.send(parsed.is_ok()).unwrap();
            })
            .unwrap();
        match rx.recv_timeout(std::time::Duration::from_secs(60)) {
            Ok(ok) => assert!(ok, "an arrow chain of 16,000 links failed to parse"),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                panic!("an arrow chain of 16,000 links did not parse within 60 s")
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                panic!("the parse thread panicked")
            }
        }
    }

    // Renaming variables to unique names tested `x`, `x*`, `x**`... in turn
    // for each new binding of `$x`, hashing names of growing length: cubic
    // in the number of times one name is shadowed, 22 s in release for
    // 8,192 nested `let $x`. Every parse runs the renaming. It is quadratic
    // now, as the generated names themselves are: the k-th is k `*` long.
    #[test]
    fn test_shadowing_one_name_many_times_is_not_cubic() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(move || {
                let src = format!("{}$x", "let $x := 1 return ".repeat(16_384));
                // `XPath::parse` runs the renaming; the grammar alone does not
                let parsed =
                    ast::XPath::parse(&src, &Namespaces::default(), &VariableNames::default());
                tx.send(parsed.is_ok()).unwrap();
            })
            .unwrap();
        match rx.recv_timeout(std::time::Duration::from_secs(60)) {
            Ok(ok) => assert!(ok, "16,384 nested `let $x` failed to parse"),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                panic!("16,384 nested `let $x` did not parse within 60 s")
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                panic!("the parse thread panicked")
            }
        }
    }

    #[test]
    fn test_xpath_single_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 + 2"));
    }

    #[test]
    fn test_xpath_multi_expr() {
        assert_ron_snapshot!(parse_xpath_simple("1 + 2, 3 + 4"));
    }

    #[test]
    fn test_single_let_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("let $x := 1 return 5"));
    }

    #[test]
    fn test_single_let_expr_var_ref() {
        assert_ron_snapshot!(ast::ExprSingle::parse("let $x := 1 return $x"));
    }

    #[test]
    fn test_nested_let_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("let $x := 1, $y := 2 return 5"));
    }

    #[test]
    fn test_single_for_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("for $x in 1 return 5"));
    }

    #[test]
    fn test_for_loop() {
        assert_ron_snapshot!(ast::ExprSingle::parse("for $x in 1 to 2 return $x"));
    }

    #[test]
    fn test_if_expr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("if (1) then 2 else 3"));
    }

    #[test]
    fn test_quantified() {
        assert_ron_snapshot!(ast::ExprSingle::parse(
            "every $x in (1, 2) satisfies $x > 0"
        ));
    }

    #[test]
    fn test_quantified_nested() {
        assert_ron_snapshot!(ast::ExprSingle::parse(
            "every $x in (1, 2), $y in (3, 4) satisfies $x > 0 and $y > 0"
        ));
    }

    #[test]
    fn test_inline_function() {
        assert_ron_snapshot!(ast::ExprSingle::parse("function($x) { $x }"));
    }

    #[test]
    fn test_inline_function_with_param_types() {
        assert_ron_snapshot!(ast::ExprSingle::parse("function($x as xs:integer) { $x }"));
    }

    #[test]
    fn test_inline_function_with_return_type() {
        assert_ron_snapshot!(ast::ExprSingle::parse("function($x) as xs:integer { $x }"));
    }

    #[test]
    fn test_inline_function2() {
        assert_ron_snapshot!(ast::ExprSingle::parse("function($x, $y) { $x + $y }"));
    }

    #[test]
    fn test_dynamic_function_call() {
        assert_ron_snapshot!(ast::ExprSingle::parse("$foo()"));
    }

    #[test]
    fn test_dynamic_function_call_args() {
        assert_ron_snapshot!(ast::ExprSingle::parse("$foo(1 + 1, 3)"));
    }

    #[test]
    fn test_dynamic_function_call_placeholder() {
        assert_ron_snapshot!(ast::ExprSingle::parse("$foo(1, ?)"));
    }

    #[test]
    fn test_static_function_call() {
        assert_ron_snapshot!(ast::ExprSingle::parse("my_function()"));
    }

    #[test]
    fn test_static_function_call_fn_prefix() {
        assert_ron_snapshot!(ast::ExprSingle::parse("fn:root()"));
    }

    #[test]
    fn test_static_function_call_q() {
        assert_ron_snapshot!(ast::ExprSingle::parse("Q{http://example.com}something()"));
    }

    #[test]
    fn test_static_function_call_args() {
        assert_ron_snapshot!(ast::ExprSingle::parse("my_function(1, 2)"));
    }

    #[test]
    fn test_named_function_ref() {
        assert_ron_snapshot!(ast::ExprSingle::parse("my_function#2"));
    }

    #[test]
    fn test_static_function_call_placeholder() {
        assert_ron_snapshot!(ast::ExprSingle::parse("my_function(?, 1)"));
    }

    #[test]
    fn test_simple_comma() {
        assert_ron_snapshot!(parse_xpath_simple("1, 2"));
    }

    #[test]
    fn test_complex_comma() {
        assert_ron_snapshot!(parse_xpath_simple("(1, 2), (3, 4)"));
    }

    #[test]
    fn test_range() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 to 2"));
    }

    #[test]
    fn test_simple_map() {
        assert_ron_snapshot!(ast::ExprSingle::parse("(1, 2) ! (. * 2)"));
    }

    #[test]
    fn test_predicate() {
        assert_ron_snapshot!(ast::ExprSingle::parse("(1, 2)[2]"));
    }

    #[test]
    fn test_axis() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::foo"));
    }

    #[test]
    fn test_multiple_steps() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::foo/child::bar"));
    }

    #[test]
    fn test_with_predicate() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::foo[1]"));
    }

    #[test]
    fn test_axis_with_predicate() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::foo[1]"));
    }

    #[test]
    fn test_axis_star() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::*"));
    }

    #[test]
    fn test_axis_wildcard_prefix() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::*:foo"));
    }

    #[test]
    fn test_axis_wildcard_local_name() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::fn:*"));
    }

    #[test]
    fn test_axis_wildcard_q_name() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::Q{http://example.com}*"));
    }

    #[test]
    fn test_reverse_axis() {
        assert_ron_snapshot!(ast::ExprSingle::parse("parent::foo"));
    }

    #[test]
    fn test_node_test() {
        assert_ron_snapshot!(ast::ExprSingle::parse("self::node()"));
    }

    #[test]
    fn test_text_test() {
        assert_ron_snapshot!(ast::ExprSingle::parse("self::text()"));
    }

    #[test]
    fn test_comment_test() {
        assert_ron_snapshot!(ast::ExprSingle::parse("self::comment()"));
    }

    #[test]
    fn test_namespace_node_test() {
        assert_ron_snapshot!(ast::ExprSingle::parse("self::namespace-node()"));
    }

    #[test]
    fn test_attribute_test_no_args() {
        assert_ron_snapshot!(ast::ExprSingle::parse("self::attribute()"));
    }

    #[test]
    fn test_attribute_test_star_arg() {
        assert_ron_snapshot!(ast::ExprSingle::parse("self::attribute(*)"));
    }

    #[test]
    fn test_attribute_test_name_arg() {
        assert_ron_snapshot!(ast::ExprSingle::parse("self::attribute(foo)"));
    }

    #[test]
    fn test_attribute_test_name_arg_type_arg() {
        assert_ron_snapshot!(ast::ExprSingle::parse("self::attribute(foo, xs:integer)"));
    }

    #[test]
    fn test_element_test() {
        assert_ron_snapshot!(ast::ExprSingle::parse("self::element()"));
    }

    #[test]
    fn test_abbreviated_forward_step() {
        assert_ron_snapshot!(ast::ExprSingle::parse("foo"));
    }

    #[test]
    fn test_abbreviated_forward_step_with_attribute_test() {
        assert_ron_snapshot!(ast::ExprSingle::parse("foo/attribute()"));
    }

    // XXX should test for attribute axis for SchemaAttributeTest too

    #[test]
    fn test_namespace_node_default_axis() {
        assert_ron_snapshot!(ast::ExprSingle::parse("foo/namespace-node()"));
    }

    #[test]
    fn test_abbreviated_forward_step_attr() {
        assert_ron_snapshot!(ast::ExprSingle::parse("@foo"));
    }

    #[test]
    fn test_abbreviated_reverse_step() {
        assert_ron_snapshot!(ast::ExprSingle::parse("foo/.."));
    }

    #[test]
    fn test_abbreviated_reverse_step_with_predicates() {
        assert_ron_snapshot!(ast::ExprSingle::parse("..[1]"));
    }

    #[test]
    fn test_starts_single_slash() {
        assert_ron_snapshot!(ast::ExprSingle::parse("/child::foo"));
    }

    #[test]
    fn test_single_slash_by_itself() {
        assert_ron_snapshot!(ast::ExprSingle::parse("/"));
    }

    #[test]
    fn test_double_slash_by_itself() {
        assert_ron_snapshot!(ast::ExprSingle::parse("//"));
    }

    #[test]
    fn test_starts_double_slash() {
        assert_ron_snapshot!(ast::ExprSingle::parse("//child::foo"));
    }

    #[test]
    fn test_double_slash_middle() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::foo//child::bar"));
    }

    #[test]
    fn test_union() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::foo | child::bar"));
    }

    #[test]
    fn test_intersect() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::foo intersect child::bar"));
    }

    #[test]
    fn test_except() {
        assert_ron_snapshot!(ast::ExprSingle::parse("child::foo except child::bar"));
    }

    #[test]
    fn test_xpath_parse_error() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 + 2 +"));
    }

    #[test]
    fn test_xpath_ge() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 >= 2"));
    }

    #[test]
    fn test_signature_without_params() {
        let namespaces = Namespaces::default();
        assert_ron_snapshot!(ast::Signature::parse("fn:foo() as xs:integer", &namespaces));
    }

    #[test]
    fn test_signature_without_params2() {
        let namespaces = Namespaces::default();
        assert_ron_snapshot!(ast::Signature::parse(
            "fn:foo() as xs:integer*",
            &namespaces
        ));
    }

    #[test]
    fn test_signature_with_params() {
        let namespaces = Namespaces::default();
        assert_ron_snapshot!(ast::Signature::parse(
            "fn:foo($a as xs:decimal*) as xs:integer",
            &namespaces
        ));
    }

    #[test]
    fn test_signature_with_node_param() {
        let namespaces = Namespaces::default();
        assert_ron_snapshot!(ast::Signature::parse(
            "fn:foo($a as node()) as xs:integer",
            &namespaces
        ));
    }

    #[test]
    fn test_signature_with_node_param_and_question_mark() {
        let namespaces = Namespaces::default();
        assert_ron_snapshot!(ast::Signature::parse(
            "fn:foo($a as node()?) as xs:integer",
            &namespaces
        ));
    }

    #[test]
    fn test_signature_with_minus_in_name() {
        let namespaces = Namespaces::default();
        assert_ron_snapshot!(ast::Signature::parse(
            "fn:foo-bar($a as node()?) as xs:integer",
            &namespaces
        ));
    }

    #[test]
    fn test_unary_multiple() {
        assert_ron_snapshot!(ast::ExprSingle::parse("+-1"));
    }

    #[test]
    fn test_cast_as() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 cast as xs:integer"));
    }

    #[test]
    fn test_cast_as_with_question_mark() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 cast as xs:integer?"));
    }

    #[test]
    fn test_castable_as() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 castable as xs:integer"));
    }

    #[test]
    fn test_castable_as_with_question_mark() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 castable as xs:integer?"));
    }

    #[test]
    fn test_instance_of() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 instance of xs:integer"));
    }

    #[test]
    fn test_instance_of_with_star() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 instance of xs:integer*"));
    }

    #[test]
    fn test_treat() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 treat as xs:integer"));
    }

    // This should be passing, see https://github.com/Paligo/xee/issues/35
    // #[test]
    // fn test_treat_invalid() {
    //     assert_ron_snapshot!(ast::ExprSingle::parse("3 treat as item("));
    // }

    #[test]
    fn test_treat_with_star() {
        assert_ron_snapshot!(ast::ExprSingle::parse("1 treat as xs:integer*"));
    }

    #[test]
    fn test_default_element_namespace_element_kind_test() {
        assert_ron_snapshot!(parse_xpath_simple_element_ns("element(foo)"));
    }

    #[test]
    fn test_default_element_namespace_attribute_kind_test() {
        assert_ron_snapshot!(parse_xpath_simple_element_ns("attribute(foo)"));
    }

    #[test]
    fn test_default_element_namespace_element_name_test() {
        assert_ron_snapshot!(parse_xpath_simple_element_ns("foo"));
    }

    #[test]
    fn test_default_element_namespace_explicit_element_name_test() {
        assert_ron_snapshot!(parse_xpath_simple_element_ns("child::foo"));
    }

    #[test]
    fn test_default_element_namespace_attribute_name_test() {
        assert_ron_snapshot!(parse_xpath_simple_element_ns("@foo"));
    }

    #[test]
    fn test_default_element_namespace_explicit_attribute_name_test() {
        assert_ron_snapshot!(parse_xpath_simple_element_ns("attribute::foo"));
    }

    #[test]
    fn test_function_call_without_arguments() {
        assert_ron_snapshot!(parse_xpath_simple("fn:foo()"));
    }

    #[test]
    fn test_reserved_function_name() {
        assert_ron_snapshot!(parse_xpath_simple("switch()"));
    }

    #[test]
    fn test_reserved_function_name_reference() {
        assert_ron_snapshot!(parse_xpath_simple("switch#2"));
    }

    // The bare keyword `if` is refused as a function name before its
    // argument list is parsed, so the error is a syntax error, not
    // `Reserved` (both are XPST0003): where the `if` expression went wrong,
    // or at the `(` where no `if` expression is tried, as in a path step.
    // An error inside the arguments is no longer reached: `if(?, foo:bar)`
    // was an unknown prefix, XPST0081. A prefixed name is not the keyword,
    // and is a function name like any other.
    #[test]
    fn test_if_as_a_function_name() {
        fn span(src: &str) -> Option<(usize, usize)> {
            match parse_xpath_simple(src) {
                Err(e @ ParserError::ExpectedFound { .. }) => Some((e.span().start, e.span().end)),
                _ => None,
            }
        }
        assert_eq!(span("if()"), Some((3, 4)));
        assert_eq!(span("if(?, foo:bar)"), Some((4, 5)));
        // In a path step no `if` expression is tried, and the lookahead's
        // own error, at the `if` token, is still not the one reported (see
        // `function_call` in `parser_core`).
        assert_eq!(span("/if(1)"), Some((3, 4)));
        assert_eq!(span("/if]"), Some((3, 4)));
        assert!(parse_xpath_simple("fn:if()").is_ok());
    }

    // The names of A.3 are reserved as function names "in an unprefixed
    // form": with a prefix, or as a `Q{uri}local` name, each names a
    // function in a call and in a named function reference.
    #[test]
    fn test_reserved_function_names_are_reserved_without_a_prefix_only() {
        for name in super::primary::RESERVED_FUNCTION_NAMES {
            for src in [
                format!("fn:{name}(1)"),
                format!("fn:{name}#1"),
                format!("Q{{http://example.com}}{name}(1)"),
                format!("Q{{http://example.com}}{name}#1"),
                format!("1 => fn:{name}()"),
            ] {
                assert!(parse_xpath_simple(&src).is_ok(), "`{src}` does not parse");
            }
            // a named function reference is refused as reserved; a call
            // may also fail as the construct the keyword begins
            assert!(
                matches!(
                    parse_xpath_simple(&format!("{name}#1")),
                    Err(ParserError::Reserved { .. })
                ),
                "`{name}#1` is not refused as reserved"
            );
            assert!(
                parse_xpath_simple(&format!("{name}(1)")).is_err(),
                "`{name}(1)` parses"
            );
        }
    }

    // The span of a syntax error where the text ends, or between two
    // tokens, is not one that ends before it starts, whatever whitespace
    // lies there.
    #[test]
    fn test_a_syntax_error_at_the_end_has_a_span_in_the_text() {
        fn span(src: &str) -> (usize, usize) {
            match parse_xpath_simple(src) {
                Err(e @ ParserError::ExpectedFound { .. }) => (e.span().start, e.span().end),
                other => panic!("`{src}`: {other:?}"),
            }
        }
        assert_eq!(span("1 +"), (3, 3));
        assert_eq!(span("1 + + "), (6, 6));
        assert_eq!(span("1 +  \n "), (7, 7));
        assert_eq!(span("  "), (2, 2));
        assert_eq!(span(""), (0, 0));
    }

    // An `if` whose condition fails to parse was tried again as a call to a
    // function named `if`, which parsed the condition a second time: twice
    // the work per nesting level, 8.9 s at depth 20 in release. The large
    // stack keeps debug-build frames from turning this into a stack test.
    #[test]
    fn test_invalid_nested_if_fails_in_linear_time() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(move || {
                let src = format!("{}1{}", "if (".repeat(1_000), ") then 1".repeat(1_000));
                tx.send(parse_xpath_simple(&src).is_err()).unwrap();
            })
            .unwrap();
        match rx.recv_timeout(std::time::Duration::from_secs(60)) {
            Ok(failed) => assert!(failed, "an `if` without `else` must not parse"),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                panic!("an invalid `if` chain 1,000 deep did not fail within 60 s")
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                panic!("the parse thread panicked")
            }
        }
    }

    #[test]
    fn test_occurrence_indicators_ambiguity() {
        // See Constraint: occurrence-indicators
        assert_ron_snapshot!(parse_xpath_simple("4 treat as item() + - 5"));
    }

    #[test]
    fn test_occurrence_indicators_disambiguate() {
        // See Constraint: occurrence-indicators
        assert_ron_snapshot!(parse_xpath_simple("(4 treat as item()) + - 5"));
    }

    #[test]
    fn test_occurrence_indicators_function() {
        // See Constraint: occurrence-indicators
        assert_ron_snapshot!(parse_xpath_simple("function () as xs:string * {}"));
    }

    #[test]
    fn test_leading_lone_slash_can_form_a_path_expression() {
        // See Constraint: leading-lone-slash

        // if the token immediately following a slash can form a path
        // expression, then the slash must be the beginning of a path
        // expression, not the entirety of it
        assert_ron_snapshot!(parse_xpath_simple("/ *"));
    }

    #[test]
    fn test_leading_lone_slash_can_form_a_path_expression_error() {
        // See Constraint: leading-lone-slash
        assert_ron_snapshot!(parse_xpath_simple("/ * 5"))
    }

    #[test]
    fn test_leading_lone_slash_disambiguate() {
        // See Constraint: leading-lone-slash
        assert_ron_snapshot!(parse_xpath_simple("(/) * 5"))
    }

    #[test]
    fn test_grammar_note_parens() {
        // See Grammar Note: parens
        // This should be interpreted as a comment, not a function call
        assert_ron_snapshot!(parse_xpath_simple("address (: this may be empty :)"));
    }

    #[test]
    fn test_symbol_as_name_test() {
        assert_ron_snapshot!(parse_xpath_simple("/if"))
    }

    #[test]
    fn test_another_symbol_as_name_test() {
        assert_ron_snapshot!(parse_xpath_simple("/else"))
    }

    #[test]
    fn test_symbol_as_name_test_with_prefix() {
        assert_ron_snapshot!(parse_xpath_simple("fn:if"))
    }

    #[test]
    fn test_symbol_as_name_test_with_prefix_wildcard() {
        assert_ron_snapshot!(parse_xpath_simple("*:if"))
    }

    #[test]
    fn test_any_function_type() {
        let namespaces = Namespaces::default();
        assert_ron_snapshot!(parse_sequence_type("function(*)", &namespaces));
    }

    #[test]
    fn test_typed_function_type() {
        let namespaces = Namespaces::default();
        assert_ron_snapshot!(parse_sequence_type(
            "function(xs:integer) as xs:integer",
            &namespaces
        ));
    }

    #[test]
    fn test_map_constructor() {
        assert_ron_snapshot!(parse_xpath_simple("map { 1: 2 }"))
    }

    #[test]
    fn test_curly_array_constructor() {
        assert_ron_snapshot!(parse_xpath_simple("array { 1, 2}"))
    }

    #[test]
    fn test_square_array_constructor() {
        assert_ron_snapshot!(parse_xpath_simple("[1, 2]"))
    }

    #[test]
    fn test_unary_lookup_name() {
        assert_ron_snapshot!(parse_xpath_simple("?name"))
    }

    #[test]
    fn test_unary_lookup_integer() {
        assert_ron_snapshot!(parse_xpath_simple("?1"))
    }

    #[test]
    fn test_unary_lookup_star() {
        assert_ron_snapshot!(parse_xpath_simple("?*"))
    }

    #[test]
    fn test_unary_lookup_expr() {
        assert_ron_snapshot!(parse_xpath_simple("?(1 + 1)"))
    }

    #[test]
    fn test_lookup_name() {
        assert_ron_snapshot!(parse_xpath_simple("1?name"))
    }

    #[test]
    fn test_any_array() {
        assert_ron_snapshot!(parse_xpath_simple("'foo' instance of array(*)"))
    }

    #[test]
    fn test_typed_array() {
        assert_ron_snapshot!(parse_xpath_simple("'foo' instance of array(xs:integer)"))
    }

    #[test]
    fn test_any_map() {
        assert_ron_snapshot!(parse_xpath_simple("'foo' instance of map(*)"))
    }

    #[test]
    fn test_parse_empty_array() {
        assert_ron_snapshot!(parse_xpath_simple("[]"))
    }

    #[test]
    fn test_arrow_function_static() {
        assert_ron_snapshot!(parse_xpath_simple("'foo' => fn:concat('bar')"))
    }

    #[test]
    fn test_arrow_function_static_with_placeholder() {
        assert_ron_snapshot!(parse_xpath_simple("'$' => fn:concat(?)"))
    }

    #[test]
    fn test_inline_function_with_empty_body() {
        assert_ron_snapshot!(parse_xpath_simple(
            "let $f := function($x) { (: there's nothing here :)} return $f(2)"
        ))
    }

    #[test]
    fn test_comment_before_expression() {
        assert_ron_snapshot!(parse_xpath_simple("(: comment :)/foo"))
    }

    #[test]
    fn test_multiple_comments_before_expression() {
        assert_ron_snapshot!(parse_xpath_simple(r#"(: a :)(: b :)foo"#))
    }
    #[test]
    fn test_xpath_parse_value_template() {
        let namespaces = Namespaces::default();
        let xpath =
            ast::XPath::parse_value_template("1 + 2}", &namespaces, &VariableNames::new()).unwrap();
        assert_eq!(xpath.0.span, Span::new(0, 5));
        assert_ron_snapshot!(xpath);
    }

    #[test]
    fn test_xpath_parse_value_template_with_leftover() {
        let namespaces = Namespaces::default();
        let xpath =
            ast::XPath::parse_value_template("1 + 2}foo", &namespaces, &VariableNames::new())
                .unwrap();
        assert_eq!(xpath.0.span, Span::new(0, 5));
        assert_ron_snapshot!(xpath);
    }

    #[test]
    fn test_xpath_parse_value_template_a_with_leftover() {
        let namespaces = Namespaces::default();
        let xpath =
            ast::XPath::parse_value_template("a}foo", &namespaces, &VariableNames::new()).unwrap();
        assert_eq!(xpath.0.span, Span::new(0, 1));
        assert_ron_snapshot!(xpath);
    }

    #[test]
    fn test_xpath_parse_value_template_with_second_value_following() {
        let namespaces = Namespaces::default();
        let xpath =
            ast::XPath::parse_value_template("a}foo{b}!", &namespaces, &VariableNames::new())
                .unwrap();
        assert_eq!(xpath.0.span, Span::new(0, 1));
        assert_ron_snapshot!(xpath);
    }

    // #[test]
    // fn test_function_that_takes_function_parameter() {
    //     assert_ron_snapshot!(parse_xpath_simple("filter(1, function($item) { true() })"))
    // }
    // #[test]
    // fn test_symbol_as_name_test_with_localname_wildcard() {
    //     assert_ron_snapshot!(parse_xpath_simple("if:*"))
    // }
}
