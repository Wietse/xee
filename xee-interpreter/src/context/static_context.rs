use std::cell::RefCell;
use std::fmt::Debug;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use iri_string::types::IriAbsoluteStr;
use iri_string::types::IriAbsoluteString;
use iri_string::types::IriReferenceStr;
use xee_name::{Namespaces, VariableNames};
use xee_xpath_ast::ast;
use xee_xpath_ast::{XPathDialect, XPathParserContext};

use crate::declared::DeclaredFunctions;
use crate::error;
use crate::function;
use crate::string::{Collation, Collations};

static STATIC_FUNCTIONS: LazyLock<function::StaticFunctions> =
    LazyLock::new(function::StaticFunctions::new);

// use lazy static to initialize the default collation
static DEFAULT_COLLATION: LazyLock<IriAbsoluteString> = LazyLock::new(|| {
    "http://www.w3.org/2005/xpath-functions/collation/codepoint"
        .try_into()
        .unwrap()
});

#[derive(Debug)]
pub struct StaticContext {
    parser_context: XPathParserContext,
    functions: &'static function::StaticFunctions,
    extension_functions: Option<Arc<function::ExtensionFunctions>>,
    declared_functions: Option<DeclaredFunctions>,
    // TODO: try to make collations static
    collations: RefCell<Collations>,
    static_base_uri: Option<IriAbsoluteString>,
}

impl Default for StaticContext {
    fn default() -> Self {
        Self::new(Namespaces::default(), VariableNames::default(), None)
    }
}

impl From<XPathParserContext> for StaticContext {
    fn from(parser_context: XPathParserContext) -> Self {
        Self {
            parser_context,
            functions: &STATIC_FUNCTIONS,
            extension_functions: None,
            declared_functions: None,
            collations: RefCell::new(Collations::new()),
            static_base_uri: None,
        }
    }
}

impl StaticContext {
    pub(crate) fn new(
        namespaces: Namespaces,
        variable_names: VariableNames,
        static_base_uri: Option<IriAbsoluteString>,
    ) -> Self {
        Self {
            parser_context: XPathParserContext::new(namespaces, variable_names),
            functions: &STATIC_FUNCTIONS,
            extension_functions: None,
            declared_functions: None,
            collations: RefCell::new(Collations::new()),
            static_base_uri,
        }
    }

    pub(crate) fn set_extension_functions(
        &mut self,
        extension_functions: Arc<function::ExtensionFunctions>,
    ) {
        self.extension_functions = Some(extension_functions);
    }

    pub(crate) fn set_declared_functions(&mut self, declared_functions: DeclaredFunctions) {
        self.declared_functions = Some(declared_functions);
    }

    /// The library of declared functions, if the context was built with
    /// one.
    pub fn declared_functions(&self) -> Option<&DeclaredFunctions> {
        self.declared_functions.as_ref()
    }

    pub(crate) fn extension_functions(&self) -> Option<&function::ExtensionFunctions> {
        self.extension_functions.as_deref()
    }

    pub(crate) fn set_dialect(&mut self, dialect: XPathDialect) {
        self.parser_context.dialect = dialect;
    }

    /// The XPath grammar dialect this context parses expressions with.
    pub fn dialect(&self) -> XPathDialect {
        self.parser_context.dialect
    }

    pub(crate) fn builtin_function_count(&self) -> usize {
        self.functions.builtin_count()
    }

    pub(crate) fn builtin_functions(&self) -> &'static function::StaticFunctions {
        self.functions
    }

    pub fn from_namespaces(namespaces: Namespaces) -> Self {
        Self::new(namespaces, VariableNames::default(), None)
    }

    pub fn namespaces(&self) -> &Namespaces {
        &self.parser_context.namespaces
    }

    pub fn variable_names(&self) -> &VariableNames {
        &self.parser_context.variable_names
    }

    pub fn default_collation(&self) -> error::Result<Rc<Collation>> {
        self.collation(self.default_collation_uri())
    }

    pub fn default_collation_uri(&self) -> &IriReferenceStr {
        DEFAULT_COLLATION.as_ref()
    }

    pub(crate) fn resolve_collation_str(
        &self,
        collation: Option<&str>,
    ) -> error::Result<Rc<Collation>> {
        let collation: Option<&IriReferenceStr> = if let Some(collation) = collation {
            collation.try_into().ok()
        } else {
            None
        };
        self.collation(collation.unwrap_or(self.default_collation_uri()))
    }

    pub fn static_base_uri(&self) -> Option<&IriAbsoluteStr> {
        self.static_base_uri.as_deref()
    }

    pub(crate) fn collation(&self, uri: &IriReferenceStr) -> error::Result<Rc<Collation>> {
        self.collations
            .borrow_mut()
            .load(self.static_base_uri(), uri)
    }

    /// Given an XPath string, parse into an XPath AST
    ///
    /// This uses the namespaces and variable names with which
    /// this static context has been initialized.
    pub fn parse_xpath(&self, s: &str) -> Result<ast::XPath, xee_xpath_ast::ParserError> {
        self.parser_context.parse_xpath(s)
    }

    /// Parse an XPath string as it would appear in an XSLT value template.
    /// This means it should have a closing `}` following the xpath expression.
    pub fn parse_value_template_xpath(
        &self,
        s: &str,
    ) -> Result<ast::XPath, xee_xpath_ast::ParserError> {
        self.parser_context.parse_value_template_xpath(s)
    }

    /// Get a static function by id.
    ///
    /// The id space unifies built-ins and extensions: ids below the
    /// built-in count route to the built-in function table, ids at or
    /// above route to the extension registry.
    pub fn function_by_id(
        &self,
        static_function_id: function::StaticFunctionId,
    ) -> &function::StaticFunction {
        if static_function_id.0 < self.functions.builtin_count() {
            self.functions.get_by_index(static_function_id)
        } else {
            self.extension_functions
                .as_ref()
                .expect("extension function id without an extension registry")
                .get_by_id(static_function_id)
                .expect("extension function id out of range")
        }
    }

    /// Get a static function by name and arity.
    ///
    /// Built-ins are tried first; extension functions act as a fallback,
    /// so a host can never shadow a spec-defined function.
    pub fn function_id_by_name(
        &self,
        name: &xot::xmlname::OwnedName,
        arity: u8,
    ) -> Option<function::StaticFunctionId> {
        self.functions.get_by_name(name, arity).or_else(|| {
            self.extension_functions
                .as_ref()
                .and_then(|ext| ext.get_by_name(name, arity))
        })
    }

    /// Get an internal static function by name and arity
    pub fn function_id_by_internal_name(
        &self,
        name: &xot::xmlname::OwnedName,
        arity: u8,
    ) -> Option<function::StaticFunctionId> {
        self.functions.get_by_internal_name(name, arity)
    }
}
