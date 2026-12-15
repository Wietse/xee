use crate::Token;

// One list makes both `Token::ncname` and, for the tests, the names it
// knows: a keyword that is added here is in both.
macro_rules! keywords {
    ($($token:ident => $name:literal,)*) => {
        impl<'a> Token<'a> {
            // tokens that can count as an ncname as a local name or as a prefix
            pub(crate) fn ncname(&self) -> Option<&'a str> {
                match self {
                    $(Token::$token => Some($name),)*
                    // an NCName of course can also be a prefix or a local name
                    Token::NCName(name) => Some(name),
                    _ => None,
                }
            }
        }

        // The name of every token that counts as an ncname and is not
        // `Token::NCName` itself.
        #[cfg(test)]
        pub(crate) const KEYWORDS: &[&str] = &[$($name),*];
    };
}

// Per XPath 3.1 spec (https://www.w3.org/TR/xpath-31/#terminal-symbols):
//
//   "Keywords in XPath 3.1 use lower-case characters and are not
//    reserved—that is, names in XPath 3.1 expressions are allowed
//    to be the same as language keywords, except for certain
//    unprefixed function-names listed in A.3 Reserved Function Names."
//
// All keyword tokens can therefore be used as valid NCNames (prefixes
// or local names in QNames). For example, "ex:child" is a valid
// qualified name where "child" is the local name, not the child axis.
keywords! {
    // reserved function names (XPath 3.1 spec A.3)
    Array => "array",
    Attribute => "attribute",
    Comment => "comment",
    DocumentNode => "document-node",
    Element => "element",
    EmptySequence => "empty-sequence",
    Function => "function",
    If => "if",
    Item => "item",
    Map => "map",
    NamespaceNode => "namespace-node",
    Node => "node",
    ProcessingInstruction => "processing-instruction",
    SchemaAttribute => "schema-attribute",
    SchemaElement => "schema-element",
    Switch => "switch",
    Text => "text",
    Typeswitch => "typeswitch",

    // axis names
    Ancestor => "ancestor",
    AncestorOrSelf => "ancestor-or-self",
    Child => "child",
    Descendant => "descendant",
    DescendantOrSelf => "descendant-or-self",
    Following => "following",
    FollowingSibling => "following-sibling",
    Namespace => "namespace",
    Parent => "parent",
    Preceding => "preceding",
    PrecedingSibling => "preceding-sibling",
    Self_ => "self",

    // other keywords
    And => "and",
    As => "as",
    Cast => "cast",
    Castable => "castable",
    Div => "div",
    Else => "else",
    Eq => "eq",
    Every => "every",
    Except => "except",
    For => "for",
    Ge => "ge",
    Gt => "gt",
    Idiv => "idiv",
    In => "in",
    Instance => "instance",
    Intersect => "intersect",
    Is => "is",
    Le => "le",
    Let => "let",
    Lt => "lt",
    Mod => "mod",
    Ne => "ne",
    Of => "of",
    Or => "or",
    Return => "return",
    Satisfies => "satisfies",
    Some => "some",
    Then => "then",
    To => "to",
    Treat => "treat",
    Union => "union",

    // XBRL Formula dialect literals. Like the keywords above, they are
    // only literals in expression position; inside a QName or wildcard
    // they are ordinary NCNames (`p:INF`, `INF:p`, `INF:*`).
    Inf => "INF",
    Nan => "NaN",
}
