use std::borrow::Cow;

use ibig::IBig;
use logos::{Lexer, Logos};
use rust_decimal::Decimal;

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct PrefixedQName<'a> {
    pub prefix: &'a str,
    pub local_name: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct URIQualifiedName<'a> {
    /// The URI, whitespace normalized.
    pub uri: Cow<'a, str>,
    pub local_name: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct LocalNameWildcard<'a> {
    pub prefix: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct PrefixWildcard<'a> {
    pub local_name: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct BracedURILiteralWildcard<'a> {
    /// The URI, whitespace normalized.
    pub uri: Cow<'a, str>,
}

#[derive(Logos, Clone, Debug, PartialEq)]
#[logos(subpattern name_start_char_without_colon = r"[A-Za-z_\u{c0}-\u{d6}\u{d8}-\u{f6}\u{f8}-\u{2ff}\u{370}-\u{37d}\u{37f}-\u{1fff}\u{200c}-\u{200d}\u{2070}-\u{218f}\u{2c00}-\u{2fef}\u{3001}-\u{d7ff}\u{f900}-\u{fdfc}\u{fdf0}-\u{fffd}\u{10000}-\u{effff}]")]
#[logos(subpattern name_char_without_colon = r"(?&name_start_char_without_colon)|[\-\.0-9\u{b7}\u{300}-\u{36F}\u{203f}-\u{2040}]")]
#[logos(subpattern ncname = r"(?&name_start_char_without_colon)(?&name_char_without_colon)*")]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum Token<'a> {
    Error,
    #[regex(r"[0-9]+", integer_literal, priority = 3)]
    IntegerLiteral(IBig),
    #[regex(r"(\.[0-9]+)|([0-9]+\.[0-9]*)", decimal_literal, priority = 2)]
    DecimalLiteral(Decimal),
    #[regex(
        r"(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][+-]?[0-9]+)",
        double_literal,
        priority = 2
    )]
    DoubleLiteral(f64),
    #[regex(r#""(?:""|[^"])*"|'(?:''|[^'])*'"#, string_literal, priority = 1)]
    StringLiteral(Cow<'a, str>),
    // QName is a token according to the spec, but it's too complex to analyze
    // in the lexer, as ncnames can also occur by themselves.
    // We construct PrefixedQName tokens in the explicit whitespace step after lexing is done,
    // and in the grammar we construct QName
    PrefixedQName(PrefixedQName<'a>),
    // URLQualifiedName is a token according to the spec, but we construct it
    // in the explicit whitespace step after lexing is done.
    URIQualifiedName(URIQualifiedName<'a>),
    // We analyze various wildcard variants in in the whitespace step after lexing is
    // done, because they have explicit whitespace rules we cannot implement otherwise.
    LocalNameWildcard(LocalNameWildcard<'a>),
    PrefixWildcard(PrefixWildcard<'a>),
    BracedURILiteralWildcard(BracedURILiteralWildcard<'a>),

    #[regex(r"(?&ncname)", priority = 2)]
    NCName(&'a str),

    #[regex(r#"Q\{[^\{\}]*\}"#, braced_uri_literal, priority = 4)]
    BracedURILiteral(Cow<'a, str>),

    #[token("!")]
    ExclamationMark,
    #[token("!=")]
    NotEqual,
    #[token("#")]
    Hash,
    #[token("$")]
    Dollar,
    #[token("(")]
    LeftParen,
    #[token(")")]
    RightParen,
    #[token("*")]
    Asterisk,
    #[token("*:")]
    AsteriskColon,
    #[token("+")]
    Plus,
    #[token(",")]
    Comma,
    #[token("-")]
    Minus,
    #[token(".")]
    Dot,
    #[token("..")]
    DotDot,
    #[token("/")]
    Slash,
    #[token("//")]
    DoubleSlash,
    #[token(":")]
    Colon,
    #[token(":*")]
    ColonAsterisk,
    #[token("::")]
    DoubleColon,
    #[token(":=")]
    ColonEqual,
    #[token("<")]
    LessThan,
    #[token("<<")]
    Precedes,
    #[token("<=")]
    LessThanEqual,
    #[token("=")]
    Equal,
    #[token("=>")]
    Arrow,
    #[token(">")]
    GreaterThan,
    #[token(">=")]
    GreaterThanEqual,
    #[token(">>")]
    Follows,
    #[token("?")]
    QuestionMark,
    #[token("@")]
    At,
    #[token("[")]
    LeftBracket,
    #[token("]")]
    RightBracket,
    #[token("{")]
    LeftBrace,
    #[token("|")]
    Pipe,
    #[token("||")]
    DoublePipe,
    #[token("}")]
    RightBrace,

    #[token("ancestor")]
    Ancestor,
    #[token("ancestor-or-self")]
    AncestorOrSelf,
    #[token("and")]
    And,
    #[token("array")]
    Array,
    #[token("as")]
    As,
    #[token("attribute")]
    Attribute,
    #[token("cast")]
    Cast,
    #[token("castable")]
    Castable,
    #[token("child")]
    Child,
    #[token("comment")]
    Comment,
    #[token("descendant")]
    Descendant,
    #[token("descendant-or-self")]
    DescendantOrSelf,
    #[token("div")]
    Div,
    #[token("document-node")]
    DocumentNode,
    #[token("element")]
    Element,
    #[token("else")]
    Else,
    #[token("empty-sequence")]
    EmptySequence,
    #[token("eq")]
    Eq,
    #[token("every")]
    Every,
    #[token("except")]
    Except,
    #[token("following")]
    Following,
    #[token("following-sibling")]
    FollowingSibling,
    #[token("for")]
    For,
    #[token("function")]
    Function,
    #[token("ge")]
    Ge,
    #[token("gt")]
    Gt,
    #[token("idiv")]
    Idiv,
    #[token("if")]
    If,
    #[token("in")]
    In,
    #[token("instance")]
    Instance,
    #[token("intersect")]
    Intersect,
    #[token("is")]
    Is,
    #[token("item")]
    Item,
    #[token("le")]
    Le,
    #[token("let")]
    Let,
    #[token("lt")]
    Lt,
    #[token("map")]
    Map,
    #[token("mod")]
    Mod,
    #[token("namespace")]
    Namespace,
    #[token("namespace-node")]
    NamespaceNode,
    #[token("ne")]
    Ne,
    #[token("node")]
    Node,
    #[token("of")]
    Of,
    #[token("or")]
    Or,
    #[token("parent")]
    Parent,
    #[token("preceding")]
    Preceding,
    #[token("preceding-sibling")]
    PrecedingSibling,
    #[token("processing-instruction")]
    ProcessingInstruction,
    #[token("return")]
    Return,
    #[token("satisfies")]
    Satisfies,
    #[token("schema-attribute")]
    SchemaAttribute,
    #[token("schema-element")]
    SchemaElement,
    #[token("self")]
    Self_,
    #[token("some")]
    Some,
    #[token("text")]
    Text,
    #[token("then")]
    Then,
    #[token("to")]
    To,
    #[token("treat")]
    Treat,
    #[token("union")]
    Union,
    // whitespace
    #[regex(r"[\u{20}\u{9}\u{d}\u{a}]+", priority = 4)]
    Whitespace,
    // comments
    #[regex(r"\(:", parse_nested_comment)]
    CommentStart,
    // additional reserved names
    #[token("switch")]
    Switch,
    #[token("typeswitch")]
    Typeswitch,

    // `INF` and `NaN` are xs:double numeric literals in the XBRL Formula
    // expression dialect (and in its reference processor, Arelle); standard
    // XPath has no such literals. Matching is case-exact, matching the
    // xs:double lexical space.
    //
    // The lexer always emits these tokens; whether a *bare* one is a literal
    // is decided downstream by the parsing dialect (see `XPathDialect` and
    // `parser/mod.rs::apply_dialect`): outside the XBRL Formula dialect a bare
    // `Inf` / `Nan` is folded back into an `NCName`. They are kept as distinct
    // tokens (rather than folded straight into `DoubleLiteral`) so that, like
    // the language keywords, they remain valid NCNames inside a QName or
    // wildcard — `p:INF`, `INF:p`, `INF:*` — in every dialect; see
    // `Token::ncname`. A signed `+INF` / `-INF` is the unary `+` / `-`
    // operator over the bare literal, which keeps `1-INF` parsing as
    // `1 - INF`.
    #[token("INF")]
    Inf,
    #[token("NaN")]
    Nan,
}

fn integer_literal<'a>(lex: &mut Lexer<'a, Token<'a>>) -> IBig {
    IBig::from_str_radix(lex.slice(), 10).unwrap()
}

fn decimal_literal<'a>(lex: &mut Lexer<'a, Token<'a>>) -> Result<Decimal, ()> {
    let d: Result<Decimal, ()> = lex.slice().try_into().map_err(|_| ());
    d
}

fn double_literal<'a>(lex: &mut Lexer<'a, Token<'a>>) -> Result<f64, ()> {
    let d: Result<f64, ()> = lex.slice().parse().map_err(|_| ());
    d
}

fn string_literal<'a>(lex: &mut Lexer<'a, Token<'a>>) -> Cow<'a, str> {
    let slice = lex.slice();
    let s = &slice[1..slice.len() - 1];
    if slice.starts_with('\"') {
        if s.contains("\"\"") {
            Cow::Owned(s.replace("\"\"", "\""))
        } else {
            Cow::Borrowed(s)
        }
    } else if s.contains("''") {
        Cow::Owned(s.replace("''", "'"))
    } else {
        Cow::Borrowed(s)
    }
}

// XPath 3.1 section 2: "The namespace URI value in a URIQualifiedName is
// whitespace normalized according to the rules for the xs:anyURI type."
// That is the `collapse` of XML Schema Part 2 (section 4.3.6): tab, line
// feed and carriage return are each a space, a run of spaces is one, and
// those at either end go. This is the one place the content of a braced
// literal is taken, so every name and wildcard made of it has the
// normalized URI, and one that is whitespace only has the empty one.
fn braced_uri_literal<'a>(lex: &mut Lexer<'a, Token<'a>>) -> Cow<'a, str> {
    const WHITESPACE: [char; 4] = [' ', '\t', '\n', '\r'];
    let slice = lex.slice();
    let uri = slice[2..slice.len() - 1].trim_matches(WHITESPACE);
    if uri.contains(['\t', '\n', '\r']) || uri.contains("  ") {
        let parts = uri.split(WHITESPACE).filter(|part| !part.is_empty());
        Cow::Owned(parts.collect::<Vec<_>>().join(" "))
    } else {
        Cow::Borrowed(uri)
    }
}

fn parse_nested_comment<'a>(lexer: &mut Lexer<'a, Token<'a>>) -> Option<()> {
    // One forward scan over the remainder: each `(:` opens a nested comment
    // and each `:)` closes one, whichever comes first. (Searching the whole
    // remainder for the next of each marker on every step made this quadratic
    // in the comment's length.)
    let bytes = lexer.remainder().as_bytes();
    let mut depth = 1;
    let mut i = 0;
    while i + 1 < bytes.len() {
        match (bytes[i], bytes[i + 1]) {
            (b'(', b':') => {
                depth += 1;
                i += 2;
            }
            (b':', b')') => {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    lexer.bump(i);
                    return Some(());
                }
            }
            _ => i += 1,
        }
    }
    // the comment is never closed: an error
    lexer.bump(bytes.len());
    None
}
