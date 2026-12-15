//! Functions a host declares, whose bodies are XPath expressions.
//!
//! XPath has no way to declare a named function, and leaves that to its
//! host language (XPath 3.1 section 3.1.5). A host hands a static context a
//! library of them, [`DeclaredFunctions`]: for each function its name, its
//! parameters, an optional return type, and a body given as an ordered list
//! of named steps and an output, every step and the output an XPath
//! expression of its own, written under namespaces of its own. The steps
//! are a chain of bindings in the order given, each visible to the steps
//! after it and to the output; the output is the function's result.
//!
//! A declared function is called as an inline function is (XPath 3.1
//! section 3.1.5.1): its body has no context item, its variables are its
//! parameters and the steps before, and the function conversion rules
//! apply to its arguments and to its result.

use std::sync::Arc;

use ahash::{HashMap, HashMapExt, HashSetExt};
use xee_name::{Name, Namespaces, VariableNames, FN_NAMESPACE, XS_NAMESPACE};
use xee_xpath_ast::{ast, parse_sequence_type, ParserError, XPathDialect};
use xot::xmlname::NameStrInfo;

use crate::error::{Error, SpannedError};

/// The namespaces a piece of a declared function is written under: its
/// prefix bindings and its two default namespaces.
///
/// Cloning shares the bindings, so one value serves every step written in
/// one scope.
#[derive(Debug, Clone)]
pub struct DeclaredNamespaces(Arc<Namespaces>);

impl DeclaredNamespaces {
    /// Namespaces from prefix and namespace URI pairs. An empty prefix
    /// sets the default namespace for element names; an unprefixed type
    /// name does not take it, and is in no namespace. The prefixes XPath
    /// knows by default (`xs`, `fn`, `math`, `map`, `array`, `err`,
    /// `output`, `xml`) are bound unless a pair binds them again. The
    /// default function namespace is that of `fn`.
    pub fn new<'a>(bindings: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self::with_default_function_namespace(bindings, FN_NAMESPACE)
    }

    /// As [`Self::new`], with another default function namespace: an
    /// unprefixed function name is then a function of that namespace, and
    /// no longer one of `fn`'s. An empty one is `fn`'s, as it is for
    /// `StaticContextBuilder`, so that one value serves both: a name
    /// written without a prefix is never looked up in no namespace.
    pub fn with_default_function_namespace<'a>(
        bindings: impl IntoIterator<Item = (&'a str, &'a str)>,
        default_function_namespace: &str,
    ) -> Self {
        let default_function_namespace = if default_function_namespace.is_empty() {
            FN_NAMESPACE
        } else {
            default_function_namespace
        };
        let mut prefixes = Namespaces::default_namespaces();
        let mut default_element_namespace = String::new();
        for (prefix, uri) in bindings {
            if prefix.is_empty() {
                default_element_namespace = uri.to_string();
            } else {
                prefixes.insert(prefix.to_string(), uri.to_string());
            }
        }
        Self(Arc::new(Namespaces::new(
            prefixes,
            default_element_namespace,
            default_function_namespace.to_string(),
        )))
    }

    /// The namespaces.
    pub fn namespaces(&self) -> &Namespaces {
        &self.0
    }
}

/// A text of a declared function with the namespaces it is written under:
/// an XPath expression, or a sequence type.
#[derive(Debug, Clone)]
pub struct DeclaredSource {
    text: String,
    namespaces: DeclaredNamespaces,
}

impl DeclaredSource {
    /// `text`, to be parsed under `namespaces`.
    pub fn new(text: impl Into<String>, namespaces: &DeclaredNamespaces) -> Self {
        Self {
            text: text.into(),
            namespaces: namespaces.clone(),
        }
    }

    /// The text.
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// A parameter of a declared function.
#[derive(Debug, Clone)]
pub struct DeclaredParam {
    /// The name the body knows the argument by.
    pub name: Name,
    /// Its sequence type. An argument is converted to it by the function
    /// conversion rules; without one, any value is taken as it is.
    pub type_: Option<DeclaredSource>,
}

/// A step of a declared function's body: an expression and the name later
/// steps and the output know its value by.
#[derive(Debug, Clone)]
pub struct DeclaredStep {
    /// The name of the step's value.
    pub name: Name,
    /// The expression. It may name the parameters and the steps before it.
    pub expression: DeclaredSource,
}

/// A function as a host declares it.
#[derive(Debug, Clone)]
pub struct FunctionDeclaration {
    /// The expanded name.
    pub name: Name,
    /// The parameters, in the order of a call's arguments.
    pub params: Vec<DeclaredParam>,
    /// The sequence type of the result. The result is converted to it by
    /// the function conversion rules; without one, any value is returned
    /// as it is.
    pub return_type: Option<DeclaredSource>,
    /// The steps, evaluated in this order. A step that takes the name of a
    /// parameter or of an earlier step hides it from there on.
    pub steps: Vec<DeclaredStep>,
    /// The expression whose value is the function's result. It may name
    /// the parameters and every step.
    pub output: DeclaredSource,
}

/// A part of a declared function, as an error names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum DeclaredPart {
    /// The parameters and the return type: a type that does not parse, a
    /// parameter name given twice, or a result that its declared type does
    /// not admit.
    Signature,
    /// The step at this index of [`FunctionDeclaration::steps`], counted
    /// from 0.
    Step(usize),
    /// The output expression.
    Output,
}

impl std::fmt::Display for DeclaredPart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeclaredPart::Signature => write!(f, "signature"),
            // the index counts from 0, as the field does
            DeclaredPart::Step(index) => write!(f, "step {}", index),
            DeclaredPart::Output => write!(f, "output"),
        }
    }
}

/// A declared function's place in its library. For the compiler: a host
/// names a function by its name and arity.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DeclaredFunctionId(usize);

impl DeclaredFunctionId {
    /// The index of the function among the declarations the library was
    /// built from.
    pub fn index(&self) -> usize {
        self.0
    }
}

/// A step or the output as parsed: the expression, and the namespaces it
/// was parsed under, which it also runs under. For the compiler.
#[doc(hidden)]
#[derive(Debug)]
#[non_exhaustive]
pub struct DeclaredExpression {
    /// The parsed expression.
    pub xpath: ast::XPath,
    /// The namespaces of its text.
    pub namespaces: DeclaredNamespaces,
    // The text: what a position in an error of this part is a range of.
    text: String,
}

/// A parsed step. For the compiler.
#[doc(hidden)]
#[derive(Debug)]
#[non_exhaustive]
pub struct DeclaredStepDefinition {
    /// The name of the step's value.
    pub name: Name,
    /// Its expression.
    pub expression: DeclaredExpression,
}

/// A declared function's parsed parameters and body. This is what the
/// compiler reads; a host has no use for it, and cannot make one.
#[doc(hidden)]
#[derive(Debug)]
#[non_exhaustive]
pub struct DeclaredDefinition {
    /// The parameters.
    pub params: Vec<ast::Param>,
    /// The return type.
    pub return_type: Option<ast::SequenceType>,
    /// The steps, in order.
    pub steps: Vec<DeclaredStepDefinition>,
    /// The output.
    pub output: DeclaredExpression,
}

/// A function of a library. For the compiler.
#[doc(hidden)]
#[derive(Debug)]
pub struct DeclaredFunction {
    name: Name,
    arity: usize,
    definition: Result<DeclaredDefinition, SpannedError>,
}

impl DeclaredFunction {
    /// The expanded name.
    pub fn name(&self) -> &Name {
        &self.name
    }

    /// The number of parameters it was declared with. A function with
    /// more than a call passes, 255, is one no call names.
    pub fn arity(&self) -> usize {
        self.arity
    }

    /// The parsed function, or the static error it was refused with when
    /// the library was built: for its name, for its number of parameters,
    /// or for a text that does not parse. A function with such an error is
    /// in the library, so that a call that names it is that error and not
    /// `err:XPST0017` ([`DeclaredFunctions::build`] has the cases in
    /// which no call names it).
    pub fn definition(&self) -> Result<&DeclaredDefinition, &SpannedError> {
        self.definition.as_ref()
    }

    /// `error` as one raised in `part` of this function: with the function
    /// and the part as its origin, and its position, if it has one, as a
    /// position in that part's text ([`SpannedError::in_declared`]).
    pub fn error_in(&self, error: SpannedError, part: DeclaredPart) -> SpannedError {
        let text = match (&self.definition, part) {
            (Ok(definition), DeclaredPart::Step(index)) => definition
                .steps
                .get(index)
                .map(|step| step.expression.text.as_str()),
            (Ok(definition), DeclaredPart::Output) => Some(definition.output.text.as_str()),
            (Ok(_), DeclaredPart::Signature) | (Err(_), _) => None,
        };
        error.in_declared(&self.name, self.arity, part, text)
    }
}

#[derive(Debug)]
struct Library {
    functions: Vec<DeclaredFunction>,
    // By name, then arity: a lookup takes the name by reference. Of two
    // functions of one name and arity, the first.
    by_name: HashMap<Name, Vec<(u8, DeclaredFunctionId)>>,
}

/// A library of declared functions. A static context takes one
/// (`StaticContextBuilder::declared_functions`), and is then the static
/// context of every function in it: a function may call any other, and
/// itself.
///
/// The library is fixed once built. Cloning it shares it, so one library
/// serves every static context built for one set of functions.
#[derive(Debug, Clone)]
pub struct DeclaredFunctions(Arc<Library>);

// The namespaces a declared function cannot be in (XQuery 3.1 section
// 5.18, "reserved namespaces"). Every built-in function is in one of them
// (`every_built_in_function_is_in_a_reserved_namespace`), so a declared
// function never has the name of a built-in, at any arity.
const RESERVED_NAMESPACES: [&str; 8] = [
    "http://www.w3.org/XML/1998/namespace",
    XS_NAMESPACE,
    "http://www.w3.org/2001/XMLSchema-instance",
    FN_NAMESPACE,
    "http://www.w3.org/2005/xpath-functions/math",
    "http://www.w3.org/2012/xquery",
    "http://www.w3.org/2005/xpath-functions/array",
    "http://www.w3.org/2005/xpath-functions/map",
];

// The namespace of `xmlns`: no name is in it (XPath 3.1 section 2).
const XMLNS_NAMESPACE: &str = "http://www.w3.org/2000/xmlns/";

// The most arguments a call passes: an arity is a `u8` in the bytecode.
const MAX_ARITY: usize = u8::MAX as usize;

impl DeclaredFunctions {
    /// Build a library, parsing every text: each step and the output under
    /// its own namespaces and in `dialect`, with the parameters and the
    /// steps before it as the variables in scope, and each type under its
    /// own namespaces.
    ///
    /// A function that cannot be declared as it is given is refused on its
    /// own: it is kept with a static error, which the check of the library
    /// always reports and which a call or a named reference that names the
    /// function raises, and every other function is as it would be without
    /// it. XPath declares no functions, so the rules, and the codes where
    /// it has them, are XQuery 3.1's for a function declaration (section
    /// 5.18):
    ///
    /// - a name in no namespace (`err:XQST0060`), or in a reserved
    ///   namespace (`err:XQST0045`): those of `xml`, `xs`, `xsi`, `fn`,
    ///   `math`, `map` and `array`, and `http://www.w3.org/2012/xquery`.
    ///   Every built-in function is in one of them;
    /// - a name in the namespace of `xmlns`,
    ///   `http://www.w3.org/2000/xmlns/`, which no name is in
    ///   (`err:XQST0070`, XPath 3.1 section 2). A call of it, with the URI
    ///   in braces or through a prefix bound to it, is that error of the
    ///   text the call is written in;
    /// - more than 255 parameters, the most a call passes (`err:XPDY0130`,
    ///   an implementation limit);
    /// - the name and arity of another function of the library
    ///   (`err:XQST0034`), which refuses both of them;
    /// - a parameter name given twice (`err:XQST0039`);
    /// - a text that does not parse.
    ///
    /// A function with a twin is `err:XQST0034` whatever else is wrong
    /// with its text or the names of its parameters. One whose name is
    /// refused, or that has more than 255 parameters, is that error
    /// first: two functions of one name with 256 parameters each are both
    /// `err:XPDY0130`.
    ///
    /// Three kinds of refused function are named by no call, or not by
    /// the call one would write, so that only the check tells:
    ///
    /// - one in a reserved namespace with the name and arity of a
    ///   built-in function (`fn:count` of one parameter): a call is the
    ///   built-in, and raises nothing;
    /// - one in no namespace: `f(1)` and `Q{}f(1)` are `err:XPST0017`, as
    ///   a name written without a prefix is in the default function
    ///   namespace. A call written with a prefix that is bound to no
    ///   namespace names it, and raises its error;
    /// - one of more than 255 parameters: a call with that many arguments
    ///   is `err:XPDY0130` of the calling text, and a reference to such an
    ///   arity `err:FOAR0002`.
    ///
    /// Whether a function compiles, with everything it calls, is asked of
    /// a static context that holds the library.
    ///
    /// The library keeps the text of every step and output as long as it
    /// lives, beside what it parsed from it: a position reported for an
    /// error in a function is checked against that text.
    pub fn build(
        declarations: impl IntoIterator<Item = FunctionDeclaration>,
        dialect: XPathDialect,
    ) -> Self {
        let mut functions: Vec<DeclaredFunction> = Vec::new();
        let mut by_name: HashMap<Name, Vec<(u8, DeclaredFunctionId)>> = HashMap::new();
        for declaration in declarations {
            let name = declaration.name.clone();
            let arity = declaration.params.len();
            let refused = |error: Error| {
                SpannedError::from(error).in_declared(&name, arity, DeclaredPart::Signature, None)
            };
            let definition = if name.namespace().is_empty() {
                Err(refused(Error::XQST0060))
            } else if RESERVED_NAMESPACES.contains(&name.namespace()) {
                Err(refused(Error::XQST0045))
            } else if name.namespace() == XMLNS_NAMESPACE {
                Err(refused(Error::XQST0070))
            } else if arity > MAX_ARITY {
                Err(refused(Error::XPDY0130))
            } else {
                Ok(())
            };
            // A function of more parameters than a call passes has no
            // arity a call could name it by, and is not looked up.
            let twin = u8::try_from(arity).ok().and_then(|arity| {
                let arities = by_name.entry(name.clone()).or_default();
                let twin = arities.iter().find(|(other, _)| *other == arity);
                match twin {
                    Some((_, twin)) => Some(*twin),
                    None => {
                        arities.push((arity, DeclaredFunctionId(functions.len())));
                        None
                    }
                }
            });
            let definition = match (definition, twin) {
                (Err(error), _) => Err(error),
                (Ok(()), Some(twin)) => {
                    // Neither is chosen: the first is refused as well. Its
                    // name is this one's, so it was refused for nothing
                    // that comes before this.
                    functions[twin.0].definition = Err(refused(Error::XQST0034));
                    Err(refused(Error::XQST0034))
                }
                (Ok(()), None) => parse_declaration(declaration, dialect, &name, arity),
            };
            functions.push(DeclaredFunction {
                name,
                arity,
                definition,
            });
        }
        Self(Arc::new(Library { functions, by_name }))
    }

    /// The number of functions.
    pub fn len(&self) -> usize {
        self.0.functions.len()
    }

    /// Whether the library has no function.
    pub fn is_empty(&self) -> bool {
        self.0.functions.is_empty()
    }

    /// The function declared under this name and arity: of two, the first.
    /// For the compiler.
    #[doc(hidden)]
    pub fn id_by_name(&self, name: &Name, arity: u8) -> Option<DeclaredFunctionId> {
        self.0
            .by_name
            .get(name)?
            .iter()
            .find(|(other, _)| *other == arity)
            .map(|(_, id)| *id)
    }

    /// The function at `id`, if `id` is one of this library's. For the
    /// compiler.
    #[doc(hidden)]
    pub fn function(&self, id: DeclaredFunctionId) -> Option<&DeclaredFunction> {
        self.0.functions.get(id.0)
    }

    /// The functions, in the order of their declarations, each with its
    /// id. For the compiler.
    #[doc(hidden)]
    pub fn functions(&self) -> impl Iterator<Item = (DeclaredFunctionId, &DeclaredFunction)> {
        self.0
            .functions
            .iter()
            .enumerate()
            .map(|(index, function)| (DeclaredFunctionId(index), function))
    }
}

fn parse_declaration(
    declaration: FunctionDeclaration,
    dialect: XPathDialect,
    name: &Name,
    arity: usize,
) -> Result<DeclaredDefinition, SpannedError> {
    // a type is no text an error has a position in
    let in_signature =
        |error: SpannedError| error.in_declared(name, arity, DeclaredPart::Signature, None);
    let parse_type = |source: &Option<DeclaredSource>| {
        source
            .as_ref()
            .map(|source| parse_sequence_type(&source.text, source.namespaces.namespaces()))
            .transpose()
            .map_err(|error: ParserError| in_signature(error.into()))
    };

    // The variables a text may name: the parameters, then each step once
    // it is passed. One set, grown as the steps go by.
    let mut variable_names = VariableNames::new();
    let mut params = Vec::with_capacity(declaration.params.len());
    for param in &declaration.params {
        if !variable_names.insert(param.name.clone()) {
            // XPath 3.1 section 3.1.7 has this for an inline function
            return Err(in_signature(Error::XQST0039.into()));
        }
        params.push(ast::Param {
            name: param.name.clone(),
            type_: parse_type(&param.type_)?,
        });
    }
    let return_type = parse_type(&declaration.return_type)?;

    let parse_expression =
        |source: DeclaredSource, variable_names: &VariableNames, part: DeclaredPart| {
            let xpath = ast::XPath::parse_with_dialect(
                &source.text,
                source.namespaces.namespaces(),
                variable_names,
                dialect,
            )
            .map_err(|error| {
                SpannedError::from(error).in_declared(name, arity, part, Some(&source.text))
            })?;
            Ok::<_, SpannedError>(DeclaredExpression {
                xpath,
                namespaces: source.namespaces,
                text: source.text,
            })
        };
    let mut steps = Vec::with_capacity(declaration.steps.len());
    for (index, step) in declaration.steps.into_iter().enumerate() {
        let expression =
            parse_expression(step.expression, &variable_names, DeclaredPart::Step(index))?;
        variable_names.insert(step.name.clone());
        steps.push(DeclaredStepDefinition {
            name: step.name,
            expression,
        });
    }
    let output = parse_expression(declaration.output, &variable_names, DeclaredPart::Output)?;
    Ok(DeclaredDefinition {
        params,
        return_type,
        steps,
        output,
    })
}

/// What a compiled function has of the declared function it was written
/// in: which function, and for each stretch of its code which part of the
/// function that code was written in, with that part's namespaces. For the
/// compiler, which builds it, and the interpreter.
///
/// The interpreter reads it where a prefix is resolved at run time, in the
/// namespaces of the text the code was written in, and where an error is
/// raised, to say where. The first is on the path of every cast to
/// `xs:QName`, every `castable as`, every call of the `xs:QName`
/// constructor and every general comparison that runs in a declared
/// function: each looks its stretch up, a binary search over the parts of
/// the function.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct DeclaredCode {
    function: DeclaredFunctionId,
    // Whether this is the declared function, and not an inline function
    // written in its body.
    body: bool,
    // In the order of the code. A stretch ends where the next begins, and
    // the last one runs to the end.
    stretches: Vec<Stretch>,
}

#[derive(Debug, Clone)]
struct Stretch {
    // the first instruction offset past this stretch
    end: usize,
    part: DeclaredPart,
    namespaces: DeclaredNamespaces,
}

impl DeclaredCode {
    /// The code of the declared function `function` itself, with no
    /// stretch yet.
    pub fn body(function: DeclaredFunctionId) -> Self {
        Self {
            function,
            body: true,
            stretches: Vec::new(),
        }
    }

    /// The code of an inline function written in `part` of `function`.
    pub fn nested(
        function: DeclaredFunctionId,
        part: DeclaredPart,
        namespaces: DeclaredNamespaces,
    ) -> Self {
        Self {
            function,
            body: false,
            stretches: vec![Stretch {
                end: usize::MAX,
                part,
                namespaces,
            }],
        }
    }

    /// The code from the end of the stretch before up to `end` was written
    /// in `part`.
    pub fn push(&mut self, end: usize, part: DeclaredPart, namespaces: DeclaredNamespaces) {
        debug_assert!(self.stretches.last().is_none_or(|last| last.end <= end));
        self.stretches.push(Stretch {
            end,
            part,
            namespaces,
        });
    }

    /// The declared function.
    pub fn function(&self) -> DeclaredFunctionId {
        self.function
    }

    /// Whether this is the declared function itself.
    pub fn is_body(&self) -> bool {
        self.body
    }

    // `None` only for code that was given no stretch.
    fn stretch(&self, offset: usize) -> Option<&Stretch> {
        let index = self
            .stretches
            .partition_point(|stretch| stretch.end <= offset);
        // code past the last stretch's end belongs to it
        self.stretches.get(index).or(self.stretches.last())
    }

    /// The part the instruction at `offset` was written in.
    pub(crate) fn part(&self, offset: usize) -> Option<DeclaredPart> {
        self.stretch(offset).map(|stretch| stretch.part)
    }

    /// The namespaces of the text the instruction at `offset` was written
    /// in.
    pub(crate) fn namespaces(&self, offset: usize) -> Option<&Namespaces> {
        self.stretch(offset)
            .map(|stretch| stretch.namespaces.namespaces())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The rule for a declared function's name leaves no check against the
    // built-in functions: it rests on this.
    #[test]
    fn every_built_in_function_is_in_a_reserved_namespace() {
        let static_context = crate::context::StaticContext::default();
        let mut count = 0;
        for (name, _) in static_context.builtin_functions().names() {
            assert!(
                RESERVED_NAMESPACES.contains(&name.namespace()),
                "{name:?} is in no reserved namespace"
            );
            count += 1;
        }
        assert!(count > 100, "only {count} built-in functions");
    }

    // Code that was given no stretch has no part and no namespaces: asking
    // does not panic.
    #[test]
    fn code_without_a_stretch_has_no_part() {
        let code = DeclaredCode::body(DeclaredFunctionId(0));
        assert_eq!(code.part(0), None);
        assert!(code.namespaces(7).is_none());
    }

    // The instruction at a stretch's end is the first of the next one.
    // The tests through the public API do not show which side the
    // boundary is on (they pass with `<` for `<=`), so it is pinned here.
    #[test]
    fn a_stretch_ends_where_the_next_begins() {
        let id = DeclaredFunctionId(0);
        let mut code = DeclaredCode::body(id);
        code.push(4, DeclaredPart::Step(0), DeclaredNamespaces::new([]));
        code.push(9, DeclaredPart::Output, DeclaredNamespaces::new([]));
        assert_eq!(code.part(0), Some(DeclaredPart::Step(0)));
        assert_eq!(code.part(3), Some(DeclaredPart::Step(0)));
        assert_eq!(code.part(4), Some(DeclaredPart::Output));
        assert_eq!(code.part(8), Some(DeclaredPart::Output));
        // past the last stretch's end: the last
        assert_eq!(code.part(9), Some(DeclaredPart::Output));
        let nested = DeclaredCode::nested(id, DeclaredPart::Step(2), DeclaredNamespaces::new([]));
        assert_eq!(nested.part(usize::MAX - 1), Some(DeclaredPart::Step(2)));
    }
}
