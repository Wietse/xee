//! Functions a host declares, whose bodies are XPath expressions.
//!
//! XPath has no way to declare a named function and leaves it to the host
//! language (XPath 3.1 section 3.1.5). A host declares functions as
//! [`FunctionDeclaration`]s, builds a [`DeclaredFunctions`] library from
//! them, and gives it to a static context with
//! [`StaticContextBuilder::declared_functions`]. An expression compiled
//! against that context can call the functions and refer to them by name,
//! and so can their bodies: a function may call itself and the others.
//!
//! A body is a list of named steps and an output, each an XPath expression
//! written under namespaces of its own. The steps are bound in order, each
//! visible to the steps after it and to the output.
//!
//! ```rust
//! use xee_xpath::context::{StaticContextBuilder, XPathDialect};
//! use xee_xpath::declared::{
//!     check_declared_functions, DeclaredFunctions, DeclaredNamespaces, DeclaredParam,
//!     DeclaredSource, DeclaredStep, FunctionDeclaration, Name,
//! };
//! use xee_xpath::{Documents, Queries, Query};
//!
//! let ns = "http://example.com/functions";
//! let name = |local: &str| Name::new(local.to_string(), String::new(), String::new());
//! // the namespaces the texts below are written under
//! let namespaces = DeclaredNamespaces::new([("my", ns)]);
//! let source = |text: &str| DeclaredSource::new(text, &namespaces);
//!
//! // my:sum-to($n as xs:integer) as xs:integer: the sum of 1 to $n
//! let sum_to = FunctionDeclaration {
//!     name: Name::new("sum-to".to_string(), ns.to_string(), String::new()),
//!     params: vec![DeclaredParam {
//!         name: name("n"),
//!         type_: Some(source("xs:integer")),
//!     }],
//!     return_type: Some(source("xs:integer")),
//!     steps: vec![
//!         DeclaredStep {
//!             name: name("done"),
//!             expression: source("$n le 0"),
//!         },
//!         DeclaredStep {
//!             name: name("rest"),
//!             expression: source("if ($done) then 0 else my:sum-to($n - 1)"),
//!         },
//!     ],
//!     output: source("$n + $rest"),
//! };
//! let library = DeclaredFunctions::build([sum_to], XPathDialect::Standard);
//!
//! let static_context = || {
//!     let mut builder = StaticContextBuilder::default();
//!     builder.add_namespace("f", ns);
//!     builder.declared_functions(library.clone());
//!     builder.build()
//! };
//!
//! // before compiling a caller: does every function compile?
//! for check in check_declared_functions(static_context()?) {
//!     assert!(check.result.is_ok());
//! }
//!
//! let queries = Queries::default();
//! let query = queries.one_with_context(
//!     "f:sum-to(4)",
//!     |documents, item| Ok(item.string_value(documents.xot())?),
//!     static_context()?,
//! )?;
//! let mut documents = Documents::new();
//! assert_eq!(query.execute_build_context(&mut documents, |_| ())?, "10");
//! # Ok::<(), xee_xpath::error::Error>(())
//! ```
//!
//! An error raised in a body, when it is compiled or when it runs, names
//! the function and the step or output it was raised in
//! ([`crate::error::ErrorOrigin`], in the error's `origin`); the error's
//! own `span` is then `None`. The origin's position is a range of that
//! step's or output's text, or `None` where the position is not known.
//!
//! A function that cannot be declared as given (its name is in no
//! namespace, in a reserved one or in that of `xmlns`, another function
//! has its name and arity, it has more than 255 parameters, or a text of
//! it does not parse)
//! is refused on its own: [`check_declared_functions`] always reports it,
//! a call that names it is that error, and the other functions are
//! untouched. Some refused functions no call names, among them one with
//! the name and arity of a built-in function, a call of which is the
//! built-in: ask the check, and do not rely on a call to fail
//! ([`DeclaredFunctions::build`] has the cases).
//!
//! A function item of a declared function (`f:name#1`, or a partial
//! application) is valid in the evaluation of the compiled expression that
//! made it, as an inline function's item is. It is a place among that
//! expression's own functions: handed to another compiled expression as a
//! variable and called there, it runs the function at that place there,
//! fails with `err:XPTY0004`, or panics where there is no such place.
//!
//! `fn:function-lookup` does not return a declared function: the lookup is
//! refused with `err:XPDY0130`. This is a deliberate departure pending the
//! owner's decision: F&O 3.1 section 16.1.1 requires the function to be
//! returned.

#[cfg(doc)]
use crate::context::StaticContextBuilder;

pub use xee_interpreter::declared::{
    DeclaredFunctions, DeclaredNamespaces, DeclaredParam, DeclaredPart, DeclaredSource,
    DeclaredStep, FunctionDeclaration,
};
pub use xee_interpreter::Name;
pub use xee_xpath_compiler::{check_declared_functions, DeclaredFunctionCheck};
