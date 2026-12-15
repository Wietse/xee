use std::sync::Arc;

use xee_interpreter::declared::{DeclaredFunctionId, DeclaredFunctions, DeclaredPart};
use xee_interpreter::{context, error, interpreter::Program};
use xee_ir::{
    compile_declared_function, compile_xpath_with_declared, ir, Variables, MAX_DECLARED_FUNCTIONS,
};
use xee_xpath_ast::ast;

use crate::ast_ir::{DeclaredReach, IrConverter};

/// Construct a program from an XPath AST.
///
/// The program holds the declared functions of the static context that the
/// expression reaches, by a call or a named function reference, in itself
/// or in the body of a function it reaches, and no others. An error in the
/// body of one of them names the function and the part
/// ([`error::SpannedError::origin`]).
///
/// A program holds at most 65,535 declared functions. An expression that
/// reaches more is refused with `err:XPDY0130`, at no position and in no
/// function, as soon as that many are known to be reached: the functions
/// past the limit are not lowered, and an error of one of them is not
/// reported.
pub fn compile(
    static_context: context::StaticContext,
    xpath: ast::XPath,
) -> error::SpannedResult<Program> {
    compile_within(static_context, xpath, MAX_DECLARED_FUNCTIONS)
}

// `compile`, with the most declared functions a program holds as a
// parameter, for the test of where the limit is met.
fn compile_within(
    static_context: context::StaticContext,
    xpath: ast::XPath,
    max_declared_functions: usize,
) -> error::SpannedResult<Program> {
    let mut variables = Variables::new();
    let mut reach = DeclaredReach::default();
    let expr = IrConverter::with_declared(&mut variables, &static_context, &mut reach)
        .convert_xpath(&xpath)?;
    // The functions the expression names are lowered in the order of their
    // places, and those their bodies name join the end of the list: a loop
    // over a list that grows, not a recursion, so a long chain of calls
    // takes no stack here.
    let mut declared = Vec::new();
    while let Some(id) = reach.functions().get(declared.len()).copied() {
        // The limit is met as the list grows, before the work on what a
        // program cannot hold: lowering stops here, however many more
        // functions the ones not yet lowered would reach.
        if reach.functions().len() > max_declared_functions {
            return Err(error::Error::XPDY0130.into());
        }
        let library = static_context
            .declared_functions()
            .expect("a declared function was reached through the static context's library");
        declared.push(lower_declared(&static_context, library, id, &mut reach)?);
    }
    compile_xpath_with_declared(expr, &declared, static_context)
}

/// Parse an XPath string into a program.
pub fn parse(static_context: context::StaticContext, xpath: &str) -> error::SpannedResult<Program> {
    let xpath = static_context.parse_xpath(xpath)?;
    compile(static_context, xpath)
}

/// Lower one declared function on its own: a variable map of its own, in
/// which each step and the output know the parameters and the steps
/// before, and an absent context item. So a variable that is neither is
/// `err:XPST0008` and a use of the context item `err:XPDY0002`, whatever
/// the expression that calls the function has. The declared functions the
/// body names take their places in `reach`.
fn lower_declared(
    static_context: &context::StaticContext,
    library: &DeclaredFunctions,
    id: DeclaredFunctionId,
    reach: &mut DeclaredReach,
) -> error::SpannedResult<ir::DeclaredFunction> {
    let function = library
        .function(id)
        .expect("the function was reached through this library");
    let definition = function.definition().map_err(Clone::clone)?;
    // a new map: no variable, and no context item
    let mut variables = Variables::new();
    let params = definition
        .params
        .iter()
        .map(|param| ir::Param {
            name: variables.bind_outer(&param.name),
            type_: param.type_.clone(),
        })
        .collect();
    let mut lower = |variables: &mut Variables, xpath: &ast::XPath, part: DeclaredPart| {
        let expr = IrConverter::with_declared(variables, static_context, reach)
            .expr(&xpath.0)
            .map_err(|error| function.error_in(error, part))?
            .expr();
        // The names bound inside this part are unique within its own parse
        // only: a later part must not find them.
        variables.end_part();
        Ok::<_, error::SpannedError>(expr)
    };
    let mut steps = Vec::with_capacity(definition.steps.len());
    for (index, step) in definition.steps.iter().enumerate() {
        let expr = lower(
            &mut variables,
            &step.expression.xpath,
            DeclaredPart::Step(index),
        )?;
        steps.push(ir::DeclaredStep {
            // bound after the step is lowered: a step does not see itself,
            // and from here on it hides a parameter or a step of its name
            name: variables.bind_outer(&step.name),
            expr,
            namespaces: step.expression.namespaces.clone(),
        });
    }
    let output = lower(
        &mut variables,
        &definition.output.xpath,
        DeclaredPart::Output,
    )?;
    Ok(ir::DeclaredFunction {
        id,
        params,
        return_type: definition.return_type.clone(),
        steps,
        output,
        output_namespaces: definition.output.namespaces.clone(),
    })
}

/// Whether a declared function compiles, and if not what was refused.
#[derive(Debug, Clone)]
pub struct DeclaredFunctionCheck {
    /// The function's expanded name.
    pub name: xee_interpreter::Name,
    /// The number of parameters it was declared with.
    pub arity: usize,
    /// `Ok` if the function compiles together with every declared function
    /// it reaches. Otherwise the error of a function that does not: this
    /// one, or one it reaches. The error names that function and the part
    /// of it that was refused ([`error::SpannedError::origin`]).
    ///
    /// The error is shared by every function it fails, so that a function
    /// with many callers does not cost its name once for each of them.
    pub result: Result<(), Arc<error::SpannedError>>,
}

/// For each declared function of `static_context`, in the order of their
/// declarations, whether it compiles together with every declared function
/// it reaches: what a host asks before it compiles an expression that calls
/// one.
///
/// A function with an error of its own is reported with that error, and
/// fails every function that reaches it. The error reported for such a
/// caller is that of the nearest failing function, counted in calls, and
/// of two as near that of the one declared first. An expression that calls
/// the caller is refused too, though not always with the same one of
/// several errors: a compile lowers every function the expression reaches
/// before it compiles any of them to code.
///
/// The answer is per function. A program has limits of its own, 65,536
/// functions among them, counting the inline functions written in the
/// bodies, so an expression that reaches many functions which each
/// compile can still be refused (`err:XPDY0130`).
///
/// Every function is lowered and compiled once, and the failures are then
/// carried to the callers, which share the error of the function that
/// fails them. The memory this takes is linear in the size of the
/// library; the time is too, but for the bytecode compiler's scope
/// lookups, which scan: a function whose steps each read an early name
/// takes time that grows faster than its steps, here and in every compile
/// of an expression that reaches it.
pub fn check_declared_functions(
    static_context: context::StaticContext,
) -> Vec<DeclaredFunctionCheck> {
    let Some(library) = static_context.declared_functions().cloned() else {
        return Vec::new();
    };
    let count = library.len();
    // a scratch program: it gives the compiler its static context and
    // takes the inline functions written in the bodies
    let mut program = Program::new(static_context, (0..0).into());
    let mut errors: Vec<Option<Arc<error::SpannedError>>> = Vec::with_capacity(count);
    let mut callers: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (id, _) in library.functions() {
        let mut reach = DeclaredReach::default();
        let compiled = lower_declared(program.static_context(), &library, id, &mut reach).and_then(
            |function| {
                for callee in reach.functions() {
                    callers[callee.index()].push(id.index());
                }
                compile_declared_function(&mut program, &function)
            },
        );
        program.functions.clear();
        errors.push(compiled.err().map(Arc::new));
    }
    // Each failing function fails its callers, and theirs: breadth first
    // from the functions with an error of their own, so that a caller gets
    // the error of the failing function nearest to it.
    let mut queue: std::collections::VecDeque<usize> = (0..count)
        .filter(|index| errors[*index].is_some())
        .collect();
    while let Some(failed) = queue.pop_front() {
        for caller in std::mem::take(&mut callers[failed]) {
            if errors[caller].is_none() {
                errors[caller] = errors[failed].clone();
                queue.push_back(caller);
            }
        }
    }
    library
        .functions()
        .zip(errors)
        .map(|((_, function), error)| DeclaredFunctionCheck {
            name: function.name().clone(),
            arity: function.arity(),
            result: error.map_or(Ok(()), Err),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use xee_interpreter::context::{StaticContextBuilder, XPathDialect};
    use xee_interpreter::declared::{DeclaredNamespaces, DeclaredSource, FunctionDeclaration};
    use xot::xmlname::NameStrInfo;

    const NS: &str = "http://example.com/f";

    // What the check answers can be handed to another thread, the error
    // shared among the functions it fails included.
    #[test]
    fn a_check_is_send_and_sync() {
        fn send_and_sync<T: Send + Sync>() {}
        send_and_sync::<DeclaredFunctionCheck>();
        send_and_sync::<error::SpannedError>();
    }

    // `outputs[i]` is the output of `f:f<i>()`.
    fn static_context(outputs: &[String]) -> context::StaticContext {
        let namespaces = DeclaredNamespaces::new([("f", NS)]);
        let library = DeclaredFunctions::build(
            outputs
                .iter()
                .enumerate()
                .map(|(index, output)| FunctionDeclaration {
                    name: xee_interpreter::Name::new(
                        format!("f{index}"),
                        NS.to_string(),
                        String::new(),
                    ),
                    params: Vec::new(),
                    return_type: None,
                    steps: Vec::new(),
                    output: DeclaredSource::new(output.as_str(), &namespaces),
                }),
            XPathDialect::Standard,
        );
        let mut builder = StaticContextBuilder::default();
        builder.add_namespace("f", NS);
        builder.declared_functions(library);
        builder.build().unwrap()
    }

    // `count` functions, each calling the next; the last is `last`.
    fn chain(count: usize, last: &str) -> Vec<String> {
        (0..count)
            .map(|index| {
                if index + 1 == count {
                    last.to_string()
                } else {
                    format!("f:f{}()", index + 1)
                }
            })
            .collect()
    }

    fn compiled(
        outputs: &[String],
        xpath: &str,
        max: usize,
    ) -> Result<usize, (error::Error, Option<String>)> {
        let static_context = static_context(outputs);
        let xpath = static_context.parse_xpath(xpath).unwrap();
        compile_within(static_context, xpath, max)
            .map(|program| program.functions.len())
            .map_err(|error| {
                assert_eq!(error.span, None);
                let function = error
                    .origin
                    .map(|origin| origin.function.local_name().to_string());
                (error.error, function)
            })
    }

    // The limit on a program's declared functions, with 3 in place of
    // 65,535 (`xee-ir` has a test at the real number, and `xee-xpath` an
    // ignored one through the public API). It is met as the functions are
    // reached: lowering stops at the first function known to be one too
    // many, so what the functions past it hold costs nothing and is not
    // reported.
    #[test]
    fn the_limit_on_declared_functions_is_met_as_they_are_reached() {
        const LIMIT: (error::Error, Option<String>) = (error::Error::XPDY0130, None);
        // three declared functions and the expression's own
        assert_eq!(compiled(&chain(3, "1"), "f:f0()", 3), Ok(4));
        assert_eq!(compiled(&chain(4, "1"), "f:f0()", 3), Err(LIMIT));
        // named by the expression itself
        assert_eq!(compiled(&chain(4, "1"), "(f:f0(), f:f3())", 4), Ok(5));
        assert_eq!(
            compiled(&chain(4, "1"), "(f:f0#0, f:f1#0, f:f2#0, f:f3#0)", 3),
            Err(LIMIT)
        );
        // A function within the limit that does not parse is reported.
        let broken = Err((error::Error::XPST0003, Some("f2".to_string())));
        assert_eq!(compiled(&chain(3, "1 +"), "f:f0()", 3), broken);
        // One past it is not looked at: the fourth function is one too
        // many, whatever it and those after it are.
        assert_eq!(compiled(&chain(4, "1 +"), "f:f0()", 3), Err(LIMIT));
        assert_eq!(compiled(&chain(6, "1 +"), "f:f0()", 3), Err(LIMIT));
        // The real limit is in place where no other is given.
        assert_eq!(MAX_DECLARED_FUNCTIONS, 65_535);
    }
}
