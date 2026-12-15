use ahash::HashMapExt;
use xee_interpreter::{
    context::StaticContext,
    error::{Error, SpannedResult},
    function::InlineFunction,
    interpreter::Program,
};

use crate::{
    declaration_compiler::{DeclarationCompiler, ModeIds},
    ir, FunctionBuilder, FunctionCompiler, Scopes,
};

/// The most declared functions one program holds.
pub const MAX_DECLARED_FUNCTIONS: usize = u16::MAX as usize;

pub fn compile_xpath(expr: ir::ExprS, static_context: StaticContext) -> SpannedResult<Program> {
    compile_xpath_with_declared(expr, &[], static_context)
}

/// Compile an expression together with the declared functions it reaches.
///
/// `declared` are those functions, each at the place the expression and the
/// other functions know it by (`ir::Const::DeclaredFunctionReference`). They
/// become the program's first functions, in that order. Every place is taken
/// before any body is compiled, so a function that calls itself, or one
/// that calls it, finds its place; the expression is compiled last, as the
/// program's main function has to be.
pub fn compile_xpath_with_declared(
    expr: ir::ExprS,
    declared: &[ir::DeclaredFunction],
    static_context: StaticContext,
) -> SpannedResult<Program> {
    let mut program = Program::new(static_context, expr.span);
    if !declared.is_empty() {
        // A function's id is a `u16` in the `Closure` instruction, so a
        // program has 65,536 places, and the expression's own function
        // takes one after these: 65,535 declared functions is the most a
        // program holds. The limit is on the functions together and on no
        // one place in the expression's text, so the error has no span.
        // The inline functions of the bodies and of the expression take
        // places too, each refused where it is written if none is left.
        if declared.len() > MAX_DECLARED_FUNCTIONS {
            return Err(Error::XPDY0130.into());
        }
        program
            .functions
            .resize_with(declared.len(), InlineFunction::placeholder);
        for (place, function) in declared.iter().enumerate() {
            program.functions[place] = compile_declared_function(&mut program, function)?;
        }
    }
    let mut scopes = Scopes::new();
    let builder = FunctionBuilder::new(&mut program);
    let empty_mode_ids = ModeIds::new();
    let mut compiler = FunctionCompiler::new(builder, &mut scopes, &empty_mode_ids);
    compiler.compile_expr(&expr)?;
    Ok(program)
}

/// Compile one declared function for `program`, without giving it a place:
/// the inline functions written in its body are added to the program, the
/// function itself is returned. Its body is compiled with scopes of its
/// own.
///
/// An error names the function and the part of it that was refused, and
/// has its position there (`SpannedError::origin`).
pub fn compile_declared_function(
    program: &mut Program,
    function: &ir::DeclaredFunction,
) -> SpannedResult<InlineFunction> {
    let mut scopes = Scopes::new();
    let empty_mode_ids = ModeIds::new();
    let compiler =
        FunctionCompiler::new(FunctionBuilder::new(program), &mut scopes, &empty_mode_ids);
    compiler
        .compile_declared_function(function)
        .map_err(|(error, part)| {
            program
                .static_context()
                .declared_functions()
                .and_then(|library| library.function(function.id))
                .expect("a declared function is compiled for a static context with its library")
                .error_in(error, part)
        })
}

pub fn compile_xslt(
    declarations: ir::Declarations,
    static_context: StaticContext,
) -> SpannedResult<Program> {
    let mut program = Program::new(static_context, (0..0).into());
    let mut compiler = DeclarationCompiler::new(&mut program);
    compiler.compile_declarations(&declarations)?;
    Ok(program)
}

#[cfg(test)]
mod tests {
    use xee_interpreter::context::{StaticContextBuilder, XPathDialect};
    use xee_interpreter::declared::{
        DeclaredFunctions, DeclaredNamespaces, DeclaredSource, FunctionDeclaration,
    };
    use xee_interpreter::error::SpannedError;
    use xee_xpath_ast::span::Spanned;

    use super::*;

    // A program has 65,536 places for functions, and the expression takes
    // one. Every place is given the same small function here: the compiler
    // does not ask which function a place is for, and a library of 65,536
    // functions takes far longer to parse than this takes to compile.
    #[test]
    fn a_program_holds_65535_declared_functions_and_no_more() {
        let namespaces = DeclaredNamespaces::new([]);
        let library = DeclaredFunctions::build(
            [FunctionDeclaration {
                name: xee_interpreter::Name::new(
                    "f".to_string(),
                    "http://example.com/f".to_string(),
                    String::new(),
                ),
                params: Vec::new(),
                return_type: None,
                steps: Vec::new(),
                output: DeclaredSource::new("1", &namespaces),
            }],
            XPathDialect::Standard,
        );
        let (id, _) = library.functions().next().unwrap();
        let static_context = || {
            let mut builder = StaticContextBuilder::default();
            builder.declared_functions(library.clone());
            builder.build().unwrap()
        };
        let one = || {
            let atom = ir::Atom::Const(ir::Const::Integer(1.into()));
            Spanned::new(
                ir::Expr::Atom(Spanned::new(atom, (0..1).into())),
                (0..1).into(),
            )
        };
        let declared = vec![
            ir::DeclaredFunction {
                id,
                params: Vec::new(),
                return_type: None,
                steps: Vec::new(),
                output: one(),
                output_namespaces: namespaces.clone(),
            };
            MAX_DECLARED_FUNCTIONS + 1
        ];
        // the calling expression, as an XPath is lowered: a function
        let main = || {
            let definition = ir::FunctionDefinition {
                params: Vec::new(),
                return_type: None,
                body: Box::new(one()),
            };
            Spanned::new(ir::Expr::FunctionDefinition(definition), (0..1).into())
        };
        assert_eq!(MAX_DECLARED_FUNCTIONS, 65_535);
        let program = compile_xpath_with_declared(
            main(),
            &declared[..MAX_DECLARED_FUNCTIONS],
            static_context(),
        )
        .unwrap();
        // the declared functions, and the expression's own
        assert_eq!(program.functions.len(), 65_536);
        // One more, and the expression has no place. The limit is on the
        // functions together: the error is at no position of the
        // expression, and in no declared function.
        let error = compile_xpath_with_declared(main(), &declared, static_context()).unwrap_err();
        assert_eq!(
            error,
            SpannedError {
                error: Error::XPDY0130,
                span: None,
                origin: None
            }
        );
    }
}
