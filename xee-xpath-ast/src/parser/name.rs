use chumsky::inspector::SimpleState;
use chumsky::{input::ValueInput, prelude::*};

use xee_xpath_lexer::Token;
use xot::xmlname::NameStrInfo;

use crate::ast::Span;
use crate::span::WithSpan;
use crate::{ast, error::ParserError};

use super::types::{BoxedParser, State};

// The namespace of `xmlns`.
const XMLNS_NAMESPACE: &str = "http://www.w3.org/2000/xmlns/";

// A name with a namespace as the parser hands it on, written with a prefix
// or as `Q{uri}local`: both spellings are made here and nowhere else.
// XPath 3.1 section 2: "It is a static error [err:XQST0070] if the
// namespace URI for an EQName is http://www.w3.org/2000/xmlns/."
//
// What is checked is the expanded name: the URI of a braced name as the
// lexer normalized it, the URI of a prefix as the host bound it. A host's
// binding can carry that URI in where this does not see it, in three
// ways, none of them refused:
//
// - A default element or function namespace set to it. A name written
//   without a prefix has no namespace here; the parser of the construct
//   that knows which of the two defaults it takes gives it later, and
//   does not come back here. `/*/a` then selects nothing, and `f()` is
//   a function that is not known.
// - A prefix bound to it with whitespace around it. A binding is kept as
//   the host gave it, not normalized, so `p:x` is a name in the
//   namespace of that string, whitespace included, which is not this
//   one: `let $p:x := 17 return $p:x` is 17.
// - The wildcard `p:*` under a prefix bound to it. A wildcard is no name
//   and is not made here; it selects nothing.
//
// XPath 3.1 Appendix F has XQST0070 for the binding itself, of a prefix
// other than `xmlns` to that URI. The place that would close all three
// is where a host's bindings are taken to build the static context
// (`StaticContextBuilder` in `xee-interpreter`, and `DeclaredNamespaces`
// there for the texts of a declared function), by refusing or
// normalizing the binding. That is not done.
fn in_a_namespace(name: ast::Name, span: Span) -> Result<ast::NameS, ParserError> {
    if name.namespace() == XMLNS_NAMESPACE {
        return Err(ParserError::XmlnsNamespace { span });
    }
    Ok(name.with_span(span))
}

#[derive(Clone)]
pub(crate) struct ParserNameOutput<'a, I>
where
    I: ValueInput<'a, Token = Token<'a>, Span = Span>,
{
    pub(crate) eqname: BoxedParser<'a, I, ast::NameS>,
    pub(crate) ncname: BoxedParser<'a, I, &'a str>,
}

pub(crate) fn parser_name<'a, I>() -> ParserNameOutput<'a, I>
where
    I: ValueInput<'a, Token = Token<'a>, Span = Span>,
{
    let ncname = select! {
        Token::NCName(s) => s,

    }
    .boxed();

    let prefixed_qname_token = select! {
        Token::PrefixedQName(prefixed) => prefixed
    }
    .boxed();

    let uri_qualified_name_token = select! {
        Token::URIQualifiedName(name) => name
    }
    .boxed();

    let ncname = ncname.clone().or(parser_keyword()).boxed();

    let prefixed_name = prefixed_qname_token
        .try_map_with(|prefixed_qname, extra| {
            let state: &mut SimpleState<State> = extra.state();
            ast::Name::prefixed(
                prefixed_qname.prefix,
                prefixed_qname.local_name,
                move |prefix| state.namespaces.by_prefix(prefix).map(|s| s.to_string()),
            )
            .map_err(|_e| ParserError::UnknownPrefix {
                prefix: prefixed_qname.prefix.to_string(),
                span: extra.span(),
            })
            .and_then(|name| in_a_namespace(name, extra.span()))
        })
        .boxed();

    let qname = prefixed_name
        .or(ncname
            .clone()
            .map_with(|local_name, extra| ast::Name::name(local_name).with_span(extra.span())))
        .boxed();

    // The URI is as the lexer normalized it.
    let uri_qualified_name = uri_qualified_name_token
        .try_map_with(|uri_qualified_name, extra| {
            let name = ast::Name::namespaced(
                uri_qualified_name.local_name.to_string(),
                uri_qualified_name.uri.to_string(),
                |_| Some(String::new()),
            )
            .unwrap();
            in_a_namespace(name, extra.span())
        })
        .boxed();

    let eqname = qname.or(uri_qualified_name).boxed();

    ParserNameOutput { eqname, ncname }
}

// this is required as even though some tokens are reserved
// as function names, they're *not* reserved as NCNames. So we
// make them honorary ncnames after all.
fn parser_keyword<'a, I>() -> BoxedParser<'a, I, &'a str>
where
    I: ValueInput<'a, Token = Token<'a>, Span = Span>,
{
    // this implementation seems unfortunate but I cannot find
    // a way to turn a logos token back into the original string
    choice::<_>([
        just(Token::Ancestor).to("ancestor"),
        just(Token::AncestorOrSelf).to("ancestor-or-self"),
        just(Token::And).to("and"),
        just(Token::Array).to("array"),
        just(Token::As).to("as"),
        just(Token::Attribute).to("attribute"),
        just(Token::Cast).to("cast"),
        just(Token::Castable).to("castable"),
        just(Token::Child).to("child"),
        just(Token::Comment).to("comment"),
        just(Token::Descendant).to("descendant"),
        just(Token::DescendantOrSelf).to("descendant-or-self"),
        just(Token::Div).to("div"),
        just(Token::DocumentNode).to("document-node"),
        just(Token::Element).to("element"),
        just(Token::Else).to("else"),
        just(Token::EmptySequence).to("empty-sequence"),
        just(Token::Eq).to("eq"),
        just(Token::Every).to("every"),
        just(Token::Except).to("except"),
        just(Token::Following).to("following"),
        just(Token::FollowingSibling).to("following-sibling"),
        just(Token::For).to("for"),
        just(Token::Function).to("function"),
        just(Token::Ge).to("ge"),
        just(Token::Gt).to("gt"),
        just(Token::Idiv).to("idiv"),
        just(Token::If).to("if"),
        just(Token::In).to("in"),
        just(Token::Instance).to("instance"),
        just(Token::Intersect).to("intersect"),
        just(Token::Is).to("is"),
        just(Token::Item).to("item"),
        just(Token::Le).to("le"),
        just(Token::Let).to("let"),
        just(Token::Lt).to("lt"),
        just(Token::Map).to("map"),
        just(Token::Mod).to("mod"),
        just(Token::Namespace).to("namespace"),
        just(Token::NamespaceNode).to("namespace-node"),
        just(Token::Ne).to("ne"),
        just(Token::Node).to("node"),
        just(Token::Of).to("of"),
        just(Token::Or).to("or"),
        just(Token::Parent).to("parent"),
        just(Token::Preceding).to("preceding"),
        just(Token::PrecedingSibling).to("preceding-sibling"),
        just(Token::ProcessingInstruction).to("processing-instruction"),
        just(Token::Return).to("return"),
        just(Token::Satisfies).to("satisfies"),
        just(Token::SchemaAttribute).to("schema-attribute"),
        just(Token::SchemaElement).to("schema-element"),
        just(Token::Self_).to("self"),
        just(Token::Some).to("some"),
        just(Token::Text).to("text"),
        just(Token::Then).to("then"),
        just(Token::To).to("to"),
        just(Token::Treat).to("treat"),
        just(Token::Union).to("union"),
        just(Token::Switch).to("switch"),
        just(Token::Typeswitch).to("typeswitch"),
    ])
    .boxed()
}
