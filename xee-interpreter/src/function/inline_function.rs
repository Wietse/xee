use xee_schema_type::Xs;
use xee_xpath_type::ast::SequenceType;

use crate::declared::DeclaredCode;
use crate::sequence;
use crate::span::SourceSpan;
use crate::xml;

use super::signature::Signature;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CastType {
    pub xs: Xs,
    pub empty_sequence_allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name(pub(crate) String);

impl Name {
    pub fn new(name: String) -> Self {
        Name(name)
    }
}

#[derive(Debug, Clone)]
pub struct InlineFunction {
    pub name: String,
    pub signature: Signature,
    // things referenced by instructions (by index)
    pub constants: Vec<sequence::Sequence>,
    pub steps: Vec<xml::Step>,
    pub cast_types: Vec<CastType>,
    pub sequence_types: Vec<SequenceType>,
    pub closure_names: Vec<Name>,
    // the compiled code, and the spans of each instruction
    pub chunk: Vec<u8>,
    pub spans: Vec<SourceSpan>,
    // Set on code written in a declared function: the function itself, or
    // an inline function in its body. The spans are then positions in the
    // texts of that function, not in the program's expression.
    #[doc(hidden)]
    pub declared: Option<Box<DeclaredCode>>,
}

impl InlineFunction {
    /// A function with no code, to hold a place in a program until the
    /// function that takes it is compiled. It allocates nothing. For the
    /// compiler.
    #[doc(hidden)]
    pub fn placeholder() -> Self {
        Self {
            name: String::new(),
            signature: Signature::new(Vec::new(), None),
            constants: Vec::new(),
            steps: Vec::new(),
            cast_types: Vec::new(),
            sequence_types: Vec::new(),
            closure_names: Vec::new(),
            chunk: Vec::new(),
            spans: Vec::new(),
            declared: None,
        }
    }

    pub(crate) fn signature(&self) -> &Signature {
        &self.signature
    }

    pub(crate) fn arity(&self) -> usize {
        self.signature.parameter_types().len()
    }

    pub fn display_representation(&self) -> String {
        let signature = self.signature.display_representation();
        format!("function{}", signature)
    }
}
