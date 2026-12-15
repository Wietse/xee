use chumsky::{input::ValueInput, prelude::*};
use ordered_float::OrderedFloat;
use std::borrow::Cow;
use xot::xmlname::NameStrInfo;

use xee_xpath_lexer::Token;

use crate::ast::Span;
use crate::span::WithSpan;
use crate::{ast, error::ParserError};

use super::types::BoxedParser;

#[derive(Clone)]
pub(crate) struct ParserPrimaryOutput<'a, I>
where
    I: ValueInput<'a, Token = Token<'a>, Span = Span>,
{
    pub(crate) literal: BoxedParser<'a, I, ast::PrimaryExprS>,
    pub(crate) var_ref: BoxedParser<'a, I, ast::PrimaryExprS>,
    pub(crate) context_item_expr: BoxedParser<'a, I, ast::PrimaryExprS>,
    pub(crate) named_function_ref: BoxedParser<'a, I, ast::PrimaryExprS>,
    pub(crate) string: BoxedParser<'a, I, Cow<'a, str>>,
}

pub(crate) fn parser_primary<'a, I>(
    eqname: BoxedParser<'a, I, ast::NameS>,
) -> ParserPrimaryOutput<'a, I>
where
    I: ValueInput<'a, Token = Token<'a>, Span = Span>,
{
    let string = select! {
        Token::StringLiteral(s) => s,
    }
    .boxed();
    let string_literal = string
        .clone()
        .map(|s| ast::Literal::String(s.to_string()))
        .boxed();

    let integer = select! {
        Token::IntegerLiteral(i) => i,
    };

    let integer_literal = integer.map(ast::Literal::Integer).boxed();

    let decimal_literal = select! {
        Token::DecimalLiteral(d) => d,
    }
    .map(ast::Literal::Decimal)
    .boxed();

    // `Inf` / `Nan` are the XBRL Formula dialect's xs:double literals. They
    // only reach this parser as bare tokens in that dialect: outside it
    // `parser/mod.rs::apply_dialect` rewrites a bare `Inf` / `Nan` to an
    // `NCName`, and inside a QName or wildcard the lexer's explicit-whitespace
    // step has already folded them into a name token.
    let double_literal = select! {
        Token::DoubleLiteral(d) => d,
        Token::Inf => f64::INFINITY,
        Token::Nan => f64::NAN,
    }
    .map(|d| ast::Literal::Double(OrderedFloat(d)))
    .boxed();

    let literal = string_literal
        .clone()
        .or(integer_literal.clone())
        .or(decimal_literal)
        .or(double_literal)
        .map_with(|literal, extra| ast::PrimaryExpr::Literal(literal).with_span(extra.span()))
        .boxed();

    let var_ref = just(Token::Dollar)
        .ignore_then(eqname.clone())
        .map_with(|name, extra| ast::PrimaryExpr::VarRef(name.value).with_span(extra.span()))
        .boxed();

    let context_item_expr = just(Token::Dot)
        .map_with(|_, extra| ast::PrimaryExpr::ContextItem.with_span(extra.span()))
        .boxed();

    let named_function_ref = eqname
        .clone()
        .then_ignore(just(Token::Hash))
        .then(integer)
        .try_map_with(|(name, arity), extra| {
            let span = extra.span();
            check_reserved(&name, span)?;
            let arity: u8 = arity
                .try_into()
                .map_err(|_| ParserError::ArityOverflow { span })?;
            Ok(ast::PrimaryExpr::NamedFunctionRef(ast::NamedFunctionRef {
                name: name.map(|name| {
                    name.with_default_namespace(
                        &extra.state().namespaces.default_function_namespace,
                    )
                }),
                arity,
            })
            .with_span(span))
        })
        .boxed();

    ParserPrimaryOutput {
        literal,
        var_ref,
        context_item_expr,
        named_function_ref,
        string,
    }
}

pub(crate) const RESERVED_FUNCTION_NAMES: [&str; 18] = [
    "array",
    "attribute",
    "comment",
    "document-node",
    "element",
    "empty-sequence",
    "function",
    "if",
    "item",
    "map",
    "namespace-node",
    "node",
    "processing-instruction",
    "schema-attribute",
    "schema-element",
    "switch",
    "text",
    "typeswitch",
];

// you would think this is not necessary: doesn't the lexer already turn
// the reserved names into separate tokens? Unfortunately it's not that simple;
// while you cannot use reserved names as function names, you *can* use them as
// ncnames. With parser_keyword we help to turn them back into ncnames, and thus
// here we can receive a name that's reserved.
//
// The names are reserved "in an unprefixed form" only (XPath 3.1 A.3): a
// name written with a prefix, or as `Q{uri}local`, is a function name
// whatever its local name. `name` is the name as written, before the
// default function namespace is applied: without a prefix and in no
// namespace.
//
// A name written as `Q{}local` reads the same here and is refused too.
// That is no rule of XPath but a known departure from it: section 2 has
// the namespace of such a name absent, and the parser reads it as a name
// written without a prefix, here and where a default namespace is
// applied. A name written with a prefix that is bound to no namespace
// has a prefix, and is accepted: the two are treated differently.
pub(crate) fn check_reserved(
    name: &ast::NameS,
    span: Span,
) -> std::result::Result<(), ParserError> {
    if !name.value.prefix().is_empty() || !name.value.namespace().is_empty() {
        return Ok(());
    }
    let local_name = name.value.local_name();
    check_reserved_str(local_name, span)
}

pub(crate) fn check_reserved_str(name: &str, span: Span) -> std::result::Result<(), ParserError> {
    if RESERVED_FUNCTION_NAMES.contains(&name) {
        return Err(ParserError::Reserved {
            name: name.to_string(),
            span,
        });
    }
    Ok(())
}
