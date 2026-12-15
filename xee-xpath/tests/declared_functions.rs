//! Functions a host declares, whose bodies are XPath expressions
//! (`xee_xpath::declared`): a body's steps and output, what a body sees,
//! how a function is called, the namespaces its texts run under, and what
//! an error says about where it was raised.
//!
//! XPath 3.1 leaves declaring a named function to the host language
//! (section 3.1.5) and says what a call of a function whose implementation
//! is an XPath expression does (section 3.1.5.1): the focus is absent, the
//! arguments are converted by the function conversion rules and bound to
//! the parameters, and so is the result converted.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use xee_xpath::context::{StaticContext, StaticContextBuilder, XPathDialect};
use xee_xpath::declared::{
    check_declared_functions, DeclaredFunctions, DeclaredNamespaces, DeclaredParam, DeclaredPart,
    DeclaredSource, DeclaredStep, FunctionDeclaration, Name,
};
use xee_xpath::error::{Error, ErrorValue};
use xee_xpath::{Documents, Queries, Query};
use xot::xmlname::NameStrInfo;

const NS: &str = "http://example.com/declared";
const A: &str = "http://example.com/a";
const B: &str = "http://example.com/b";
const C: &str = "http://example.com/c";

fn variable(local: &str) -> Name {
    Name::new(local.to_string(), String::new(), String::new())
}

fn function_name(local: &str) -> Name {
    Name::new(local.to_string(), NS.to_string(), String::new())
}

// The namespaces of every text that is not about namespaces: `f` is the
// namespace of the declared functions.
fn plain() -> DeclaredNamespaces {
    DeclaredNamespaces::new([("f", NS)])
}

// A function `f:<name>` with every text under `plain()`. A parameter is
// `name` or `name as type`.
fn declare(
    name: &str,
    params: &[&str],
    steps: &[(&str, &str)],
    output: &str,
) -> FunctionDeclaration {
    let namespaces = plain();
    FunctionDeclaration {
        name: function_name(name),
        params: params
            .iter()
            .map(|param| match param.split_once(" as ") {
                Some((name, type_)) => DeclaredParam {
                    name: variable(name),
                    type_: Some(DeclaredSource::new(type_, &namespaces)),
                },
                None => DeclaredParam {
                    name: variable(param),
                    type_: None,
                },
            })
            .collect(),
        return_type: None,
        steps: steps
            .iter()
            .map(|(name, text)| DeclaredStep {
                name: variable(name),
                expression: DeclaredSource::new(*text, &namespaces),
            })
            .collect(),
        output: DeclaredSource::new(output, &namespaces),
    }
}

fn returning(mut declaration: FunctionDeclaration, type_: &str) -> FunctionDeclaration {
    declaration.return_type = Some(DeclaredSource::new(type_, &plain()));
    declaration
}

thread_local! {
    // The texts this test built its libraries from, as it wrote them: by
    // the function's namespace, local name and number of parameters, and
    // the part. What a position in an error is checked against (`sound`).
    static TEXTS: RefCell<HashMap<(String, String, usize, DeclaredPart), String>> =
        RefCell::default();
}

fn library(declarations: impl IntoIterator<Item = FunctionDeclaration>) -> DeclaredFunctions {
    library_in(declarations, XPathDialect::Standard)
}

fn library_in(
    declarations: impl IntoIterator<Item = FunctionDeclaration>,
    dialect: XPathDialect,
) -> DeclaredFunctions {
    let declarations = declarations.into_iter().collect::<Vec<_>>();
    TEXTS.with_borrow_mut(|texts| {
        for declaration in &declarations {
            let key = |part| {
                (
                    declaration.name.namespace().to_string(),
                    declaration.name.local_name().to_string(),
                    declaration.params.len(),
                    part,
                )
            };
            for (index, step) in declaration.steps.iter().enumerate() {
                texts.insert(
                    key(DeclaredPart::Step(index)),
                    step.expression.text().to_string(),
                );
            }
            texts.insert(
                key(DeclaredPart::Output),
                declaration.output.text().to_string(),
            );
        }
    });
    DeclaredFunctions::build(declarations, dialect)
}

// Every error a test of this file gets passes through here. A position a
// host may slice a text with is a range of that text, on character
// boundaries, or it is absent: in a declared function, the text of the
// part the error names; otherwise `xpath`, the calling expression, where
// the test has it. In a declared function it is also not the empty range
// at the start, which stands for a position that is not known.
fn sound(error: Error, xpath: Option<&str>) -> Error {
    let in_text = |text: &str, range: std::ops::Range<usize>| {
        range.start <= range.end
            && range.end <= text.len()
            && text.is_char_boundary(range.start)
            && text.is_char_boundary(range.end)
    };
    match &error.origin {
        Some(origin) => {
            assert_eq!(
                error.span, None,
                "an error in a declared function has no position in the caller's text: {error}"
            );
            if let Some(span) = origin.span {
                let key = (
                    origin.function.namespace().to_string(),
                    origin.function.local_name().to_string(),
                    origin.arity,
                    origin.part,
                );
                let text = TEXTS.with_borrow(|texts| texts.get(&key).cloned());
                let text = text.unwrap_or_else(|| panic!("no text for {key:?}: {error}"));
                assert!(
                    in_text(&text, span.range()),
                    "{:?} is no range of `{text}`: {error}",
                    span.range()
                );
                assert_ne!(
                    span.range(),
                    0..0,
                    "an unknown position in `{text}`: {error}"
                );
            }
        }
        None => {
            if let (Some(span), Some(xpath)) = (error.span, xpath) {
                assert!(
                    in_text(xpath, span.range()),
                    "{:?} is no range of `{xpath}`: {error}",
                    span.range()
                );
            }
        }
    }
    error
}

// A static context for a calling expression: `f` is the functions'
// namespace, and `p` is bound to C, a namespace no text of a function
// binds it to.
fn context(library: &DeclaredFunctions) -> StaticContext {
    let mut builder = StaticContextBuilder::default();
    builder.add_namespace("f", NS);
    builder.add_namespace("p", C);
    builder.declared_functions(library.clone());
    builder.build().expect("the static context builds")
}

// The string values of the items `xpath` evaluates to, joined by a space.
fn eval(library: &DeclaredFunctions, xpath: &str) -> Result<String, Error> {
    let queries = Queries::default();
    let query = queries
        .many_with_context(
            xpath,
            |documents, item| Ok(item.string_value(documents.xot())?),
            context(library),
        )
        .map_err(|error| sound(error, Some(xpath)))?;
    let mut documents = Documents::new();
    let values = query
        .execute_build_context(&mut documents, |_| ())
        .map_err(|error| sound(error, Some(xpath)))?;
    Ok(values.join(" "))
}

fn compile_error(library: &DeclaredFunctions, xpath: &str) -> Error {
    let queries = Queries::default();
    match queries.sequence_with_context(xpath, context(library)) {
        Ok(_) => panic!("`{xpath}` compiled"),
        Err(error) => sound(error, Some(xpath)),
    }
}

// What an error raised in a declared function says: the code, the
// function's local name, the part, and the text its position covers in
// `texts`, the function's steps followed by its output. The error's own
// span has to be absent: it would be a position in the calling expression.
fn located<'a>(error: &Error, texts: &[&'a str]) -> (ErrorValue, String, DeclaredPart, &'a str) {
    sound(error.clone(), None);
    assert_eq!(
        error.span, None,
        "an error in a declared function has no position in the caller's text"
    );
    let origin = error
        .origin
        .as_ref()
        .expect("the error names a declared function");
    let text = match origin.part {
        DeclaredPart::Step(index) => texts[index],
        DeclaredPart::Output => texts[texts.len() - 1],
        DeclaredPart::Signature => {
            assert_eq!(origin.span, None, "a signature has no text of its own");
            ""
        }
    };
    let covered = match origin.span {
        Some(span) => &text[span.range()],
        None => "",
    };
    (
        error.error.clone(),
        origin.function.local_name().to_string(),
        origin.part,
        covered,
    )
}

// --- the body: steps and output

#[test]
fn a_step_reads_a_parameter_and_an_earlier_step() {
    let library = library([declare(
        "area",
        &["w", "h"],
        &[("double", "$w * 2"), ("sum", "$double + $h")],
        "$sum * $w",
    )]);
    // double = 6, sum = 10
    assert_eq!(eval(&library, "f:area(3, 4)").unwrap(), "30");
}

#[test]
fn a_step_hides_a_parameter_from_there_on() {
    let library = library([declare(
        "hide",
        &["x"],
        // the first step reads the parameter; the second reads the step
        &[("x", "$x + 1"), ("y", "$x * 10")],
        "$x + $y",
    )]);
    // x = 2, y = 20; with the parameter still seen, y would be 10
    assert_eq!(eval(&library, "f:hide(1)").unwrap(), "22");
}

#[test]
fn a_step_hides_an_earlier_step_of_its_name() {
    let library = library([declare(
        "again",
        &[],
        &[("a", "1"), ("a", "$a + 1"), ("a", "$a + 1")],
        "$a * 10",
    )]);
    assert_eq!(eval(&library, "f:again()").unwrap(), "30");
}

#[test]
fn a_binding_inside_a_step_hides_a_parameter_inside_that_step_only() {
    let library = library([declare(
        "inner",
        &["x"],
        &[("a", "for $x in (10, 20) return $x + 1")],
        "($a, $x)",
    )]);
    assert_eq!(eval(&library, "f:inner(1)").unwrap(), "11 21 1");
}

#[test]
fn a_text_reads_a_step_before_and_after_it_binds_the_name_inside() {
    let library = library([
        // one text reads an earlier step twice
        declare("twice", &[], &[("a", "1"), ("b", "$a + $a")], "$b + $b"),
        // a step reads the step `$a`, binds `$a` inside, and reads the
        // step again; the output does the same with the parameter
        declare(
            "around",
            &["x"],
            &[("a", "1"), ("b", "($a, for $a in (10, 20) return $a, $a)")],
            "($x, for $x in 5 return $x, $x, $b)",
        ),
    ]);
    assert_eq!(eval(&library, "f:twice()").unwrap(), "4");
    assert_eq!(eval(&library, "f:around(7)").unwrap(), "7 5 7 1 10 20 1");
}

#[test]
fn an_inline_function_in_a_step_closes_over_parameters_and_steps() {
    let library = library([declare(
        "closing",
        &["x"],
        &[
            ("y", "$x + 1"),
            ("g", "function($z) { $x * 100 + $y * 10 + $z }"),
        ],
        "$g(7)",
    )]);
    assert_eq!(eval(&library, "f:closing(1)").unwrap(), "127");
}

#[test]
fn a_body_navigates_from_a_node_argument() {
    let library = library([declare(
        "children",
        &["n as node()"],
        &[("names", "$n/*/local-name()")],
        "string-join($names, ',')",
    )]);
    let queries = Queries::default();
    let query = queries
        .one_with_context(
            "f:children(/root)",
            |documents, item| Ok(item.string_value(documents.xot())?),
            context(&library),
        )
        .unwrap();
    let mut documents = Documents::new();
    let doc = documents
        .add_string_without_uri("<root><a/><b/></root>")
        .unwrap();
    assert_eq!(query.execute(&mut documents, doc).unwrap(), "a,b");
}

#[test]
fn the_texts_are_parsed_in_the_librarys_dialect() {
    let declarations = || [declare("inf", &[], &[], "INF")];
    let formula = library_in(declarations(), XPathDialect::XbrlFormula);
    assert_eq!(eval(&formula, "string(f:inf())").unwrap(), "INF");
    // in standard XPath `INF` is a child element step, with no context item
    let standard = library_in(declarations(), XPathDialect::Standard);
    let error = compile_error(&standard, "f:inf()");
    assert_eq!(
        located(&error, &["INF"]),
        (
            ErrorValue::XPDY0002,
            "inf".to_string(),
            DeclaredPart::Output,
            "INF"
        )
    );
}

// --- what a body sees

#[test]
fn a_name_bound_inside_a_step_is_unknown_to_a_later_step() {
    // The parser makes a bound name unique within one text only: the `$i`
    // bound in the first step and the free `$i` of the second are the same
    // name to it.
    let texts = ["for $i in (1, 2) return $i", "$i + 1", "$b"];
    let library = library([declare(
        "leak",
        &[],
        &[("a", texts[0]), ("b", texts[1])],
        "$b",
    )]);
    let error = compile_error(&library, "f:leak()");
    assert_eq!(
        located(&error, &texts),
        (
            ErrorValue::XPST0008,
            "leak".to_string(),
            DeclaredPart::Step(1),
            "$i"
        )
    );
}

#[test]
fn a_name_bound_inside_a_step_is_unknown_to_the_output() {
    let texts = ["let $i := 1 return $i", "$a + $i"];
    let library = library([declare("leak", &[], &[("a", texts[0])], texts[1])]);
    let error = compile_error(&library, "f:leak()");
    assert_eq!(
        located(&error, &texts),
        (
            ErrorValue::XPST0008,
            "leak".to_string(),
            DeclaredPart::Output,
            "$i"
        )
    );
}

#[test]
fn a_name_bound_inside_any_step_is_unknown_after_it() {
    // bound inside the second step, or inside the third, and read by the
    // step after it, or by the output
    let bind_i = "for $i in (1, 2) return $i";
    let bind_j = "let $j := 1 return $j";
    for (steps, output, part) in [
        (
            vec![("a", "1"), ("b", bind_i), ("c", "$i")],
            "$a",
            DeclaredPart::Step(2),
        ),
        (
            vec![("a", "1"), ("b", bind_i), ("c", "1")],
            "$i",
            DeclaredPart::Output,
        ),
        (
            vec![("a", "1"), ("b", "1"), ("c", bind_j), ("d", "$j")],
            "$a",
            DeclaredPart::Step(3),
        ),
        (
            vec![("a", "1"), ("b", "1"), ("c", bind_j)],
            "$j",
            DeclaredPart::Output,
        ),
    ] {
        let library = library([declare("leak", &[], &steps, output)]);
        let error = compile_error(&library, "f:leak()");
        let origin = error.origin.as_ref().expect("the error names the function");
        assert_eq!(
            (error.error.clone(), origin.part),
            (ErrorValue::XPST0008, part),
            "for {steps:?} and {output}"
        );
    }
}

#[test]
fn a_step_does_not_see_itself_or_a_later_step() {
    let texts = ["$b", "1", "$a"];
    let library = library([declare(
        "early",
        &[],
        &[("a", texts[0]), ("b", texts[1])],
        "$a",
    )]);
    let error = compile_error(&library, "f:early()");
    assert_eq!(
        located(&error, &texts),
        (
            ErrorValue::XPST0008,
            "early".to_string(),
            DeclaredPart::Step(0),
            "$b"
        )
    );
}

#[test]
fn a_variable_bound_by_the_caller_is_not_visible() {
    let library = library([declare("peek", &[], &[], "$v")]);
    let error = compile_error(&library, "let $v := 1 return f:peek()");
    assert_eq!(
        located(&error, &["$v"]),
        (
            ErrorValue::XPST0008,
            "peek".to_string(),
            DeclaredPart::Output,
            "$v"
        )
    );
}

#[test]
fn a_variable_of_the_callers_static_context_is_not_visible() {
    let library = library([declare("peek", &[], &[], "$v")]);
    let mut builder = StaticContextBuilder::default();
    builder.add_namespace("f", NS);
    builder.variable_names([variable("v")]);
    builder.declared_functions(library.clone());
    let queries = Queries::default();
    // the caller itself may name the variable
    let error = queries
        .sequence_with_context("($v, f:peek())", builder.build().unwrap())
        .unwrap_err();
    assert_eq!(
        located(&error, &["$v"]),
        (
            ErrorValue::XPST0008,
            "peek".to_string(),
            DeclaredPart::Output,
            "$v"
        )
    );
}

#[test]
fn the_callers_context_item_is_not_visible() {
    // each of these compiles in a caller that has a context item
    for text in [".", "a/b", "position()", "last()", "local-name()"] {
        let library = library([declare("focus", &[], &[], text)]);
        // called where there is a context item, inside a path step
        let error = compile_error(&library, "(1, 2) ! f:focus()");
        let (code, function, part, _) = located(&error, &[text]);
        assert_eq!(
            (code, function.as_str(), part),
            (ErrorValue::XPDY0002, "focus", DeclaredPart::Output),
            "for `{text}`"
        );
    }
}

// Nothing in the code as it is fails this test alone: a body is lowered by
// the converter of any expression, into a map with no context item, and a
// `!` in it makes one as it does anywhere. The test is here for a body
// that would be refused the context item as a whole.
#[test]
fn a_body_has_a_context_item_where_it_makes_one() {
    let library = library([declare("mapped", &["s"], &[], "$s ! (. * position())")]);
    assert_eq!(eval(&library, "f:mapped((5, 6, 7))").unwrap(), "5 12 21");
}

// --- calls

#[test]
fn a_function_calls_itself() {
    let library = library([returning(
        declare(
            "sum-to",
            &["n as xs:integer"],
            &[
                ("done", "$n le 0"),
                ("rest", "if ($done) then 0 else f:sum-to($n - 1)"),
            ],
            "$n + $rest",
        ),
        "xs:integer",
    )]);
    assert_eq!(eval(&library, "f:sum-to(4)").unwrap(), "10");
}

fn even_and_odd() -> DeclaredFunctions {
    library([
        declare(
            "even",
            &["n"],
            &[],
            "if ($n eq 0) then true() else f:odd($n - 1)",
        ),
        declare(
            "odd",
            &["n"],
            &[],
            "if ($n eq 0) then false() else f:even($n - 1)",
        ),
    ])
}

#[test]
fn two_functions_call_each_other() {
    let library = even_and_odd();
    assert_eq!(
        eval(&library, "(f:even(10), f:even(7), f:odd(7))").unwrap(),
        "true false true"
    );
}

#[test]
fn a_function_is_known_by_name_and_arity() {
    let library = library([
        declare("pick", &["a"], &[], "'one'"),
        declare("pick", &["a", "b"], &[], "'two'"),
    ]);
    assert_eq!(
        eval(&library, "(f:pick(1), f:pick(1, 2))").unwrap(),
        "one two"
    );
    // no such arity: an error of the calling expression
    let error = compile_error(&library, "f:pick(1, 2, 3)");
    assert_eq!(error.error, ErrorValue::XPST0017);
    assert_eq!(error.origin, None);
    assert!(error.span.is_some());
}

#[test]
fn a_named_function_reference_is_passed_to_a_higher_order_function() {
    let library = library([
        declare("double", &["x"], &[], "$x * 2"),
        declare("add", &["a", "b"], &[], "$a + $b"),
        // and a reference written in a body
        declare("doubled", &["s"], &[], "for-each($s, f:double#1)"),
    ]);
    assert_eq!(
        eval(&library, "for-each((1, 2, 3), f:double#1)").unwrap(),
        "2 4 6"
    );
    assert_eq!(
        eval(&library, "fold-left((1, 2, 3), 10, f:add#2)").unwrap(),
        "16"
    );
    assert_eq!(eval(&library, "f:doubled((4, 5))").unwrap(), "8 10");
    assert_eq!(
        eval(&library, "let $g := f:double#1 return $g(21)").unwrap(),
        "42"
    );
}

#[test]
fn a_function_is_called_in_every_way_a_function_is() {
    let library = library([
        declare("double", &["x"], &[], "$x * 2"),
        declare("add", &["a", "b"], &[], "$a + $b"),
    ]);
    // a partial application, the arrow operator, and a call written in an
    // inline function of the caller
    assert_eq!(eval(&library, "f:add(1, ?)(2)").unwrap(), "3");
    assert_eq!(eval(&library, "5 => f:double() => f:add(1)").unwrap(), "11");
    assert_eq!(
        eval(
            &library,
            "for-each((1, 2), function($x) { f:double($x) + 1 })"
        )
        .unwrap(),
        "3 5"
    );
}

#[test]
fn a_library_is_shared_between_threads() {
    // A compile-time guard: what a library that is not `Sync` fails is the
    // build of this test, which hands one library by reference to two
    // threads. The values asserted are those of any call.
    let library = library([declare("double", &["x"], &[], "$x * 2")]);
    let results = std::thread::scope(|scope| {
        [1, 2]
            .map(|n| {
                let library = &library;
                scope.spawn(move || eval(library, &format!("f:double({n})")).unwrap())
            })
            .map(|thread| thread.join().unwrap())
    });
    assert_eq!(results, ["2", "4"]);
}

#[test]
fn a_function_item_of_a_declared_function_has_its_name_and_arity() {
    let library = library([
        declare("add", &["a", "b"], &[], "$a + $b"),
        declare("anonymous", &[], &[], "function-name(function() { 1 })"),
    ]);
    assert_eq!(
        eval(
            &library,
            "let $name := function-name(f:add#2) return \
             (namespace-uri-from-QName($name), local-name-from-QName($name), \
             function-arity(f:add#2))"
        )
        .unwrap(),
        format!("{NS} add 2")
    );
    // an inline function written in a body has no name
    assert_eq!(eval(&library, "count(f:anonymous())").unwrap(), "0");
}

#[test]
fn function_lookup_of_a_declared_function_is_refused() {
    // A deliberate departure pending the owner's decision: F&O 3.1
    // section 16.1.1 requires the lookup to return the function a static
    // reference would. A program holds only the declared functions its
    // text names, so the lookup is refused as an implementation limit, and
    // does not answer that there is no such function.
    let library = library([declare("double", &["x"], &[], "$x * 2")]);
    let lookup = format!("function-lookup(QName('{NS}', 'double'), 1)");
    let error = eval(&library, &format!("exists({lookup})")).unwrap_err();
    assert_eq!(error.error, ErrorValue::XPDY0130);
    // another arity, and another name, are not in the static context
    let lookup = format!("function-lookup(QName('{NS}', 'double'), 2)");
    assert_eq!(
        eval(&library, &format!("exists({lookup})")).unwrap(),
        "false"
    );
}

// The lookup is refused in the same way for a function that is refused:
// the error is the lookup's, where the lookup is written, and not the
// function's own.
#[test]
fn function_lookup_of_a_refused_declared_function_is_refused_as_a_lookup() {
    let lookup = format!("function-lookup(QName('{NS}', 'broken'), 1)");
    let library = library([
        declare("broken", &["x"], &[], "1 +"),
        declare("looks", &[], &[], &format!("exists({lookup})")),
    ]);
    assert_eq!(
        checked(&library)[0].2,
        Some((
            ErrorValue::XPST0003,
            "broken".to_string(),
            DeclaredPart::Output
        ))
    );
    let xpath = format!("exists({lookup})");
    let error = eval(&library, &xpath).unwrap_err();
    assert_eq!((error.error, &error.origin), (ErrorValue::XPDY0130, &None));
    let span = error.span.expect("a position in the calling expression");
    assert_eq!(&xpath[span.range()], lookup);
    // written in a function, it is an error of that function
    let error = eval(&library, "f:looks()").unwrap_err();
    assert_eq!(
        located(&error, &[&format!("exists({lookup})")]),
        (
            ErrorValue::XPDY0130,
            "looks".to_string(),
            DeclaredPart::Output,
            lookup.as_str()
        )
    );
}

// The declared functions `xpath` compiles into its program, by local name
// in the order of their places, and the number of functions in all.
fn held(library: &DeclaredFunctions, xpath: &str) -> (Vec<String>, usize) {
    let program = xee_xpath_compiler::parse(context(library), xpath).unwrap();
    let names = library
        .functions()
        .map(|(id, function)| (id, function.name().local_name().to_string()))
        .collect::<Vec<_>>();
    let declared = program
        .functions
        .iter()
        .filter_map(|function| function.declared.as_ref())
        .filter(|declared| declared.is_body())
        .map(|declared| {
            let (_, name) = names
                .iter()
                .find(|(id, _)| *id == declared.function())
                .unwrap();
            name.clone()
        })
        .collect();
    (declared, program.functions.len())
}

#[test]
fn a_program_holds_the_declared_functions_it_reaches_and_no_others() {
    let library = library([
        declare("a", &[], &[], "f:b() + 1"),
        declare("b", &[], &[], "1"),
        declare("c", &[], &[("x", "f:a()")], "$x + f:b()"),
        declare("d", &[], &[], "f:d#0"),
    ]);
    // no declared function: the program is its main function alone
    assert_eq!(held(&library, "1 + 1"), (vec![], 1));
    assert_eq!(held(&library, "f:b()"), (vec!["b".to_string()], 2));
    // named twice, held once
    assert_eq!(held(&library, "f:b() + f:b()"), (vec!["b".to_string()], 2));
    assert_eq!(
        held(&library, "f:a()"),
        (vec!["a".to_string(), "b".to_string()], 3)
    );
    assert_eq!(
        held(&library, "f:c()"),
        (vec!["c".to_string(), "a".to_string(), "b".to_string()], 4)
    );
    // reached by a reference, and by a reference to itself
    assert_eq!(held(&library, "f:d#0"), (vec!["d".to_string()], 2));
}

// --- conversion of arguments and of the result

#[test]
fn arguments_are_converted_to_the_parameter_types() {
    let library = library([
        declare(
            "typed",
            &["x as xs:double"],
            &[],
            "$x instance of xs:double",
        ),
        declare("plus-one", &["x as xs:integer"], &[], "$x + 1"),
        declare("any", &["x"], &[], "count($x)"),
    ]);
    // numeric promotion
    assert_eq!(eval(&library, "f:typed(1)").unwrap(), "true");
    // an untyped value is cast
    assert_eq!(
        eval(&library, "f:plus-one(xs:untypedAtomic('41'))").unwrap(),
        "42"
    );
    // a parameter without a type takes any value
    assert_eq!(eval(&library, "f:any((1, 'a', 2.5))").unwrap(), "3");
}

#[test]
fn each_argument_is_converted_to_the_type_of_its_own_parameter() {
    let library = library([declare(
        "two",
        &["a as xs:integer", "b as xs:string"],
        &[],
        "concat($b, string($a + 1))",
    )]);
    assert_eq!(eval(&library, "f:two(1, 'x')").unwrap(), "x2");
    // the other way round, neither argument is of its parameter's type
    let error = eval(&library, "f:two('x', 1)").unwrap_err();
    assert_eq!(error.error, ErrorValue::XPTY0004);
    assert_eq!(error.origin, None);
}

#[test]
fn an_argument_its_parameter_type_does_not_admit_is_a_type_error() {
    let library = library([declare("plus-one", &["x as xs:integer"], &[], "$x + 1")]);
    for call in ["f:plus-one('a')", "f:plus-one((1, 2))", "f:plus-one(())"] {
        let error = eval(&library, call).unwrap_err();
        assert_eq!(error.error, ErrorValue::XPTY0004, "for `{call}`");
        // raised by the call, in the calling expression
        assert_eq!(error.origin, None, "for `{call}`");
        assert!(error.span.is_some(), "for `{call}`");
    }
}

#[test]
fn the_result_is_converted_to_the_return_type() {
    let library = library([
        returning(declare("promoted", &[], &[], "1"), "xs:double"),
        returning(
            declare("cast", &[], &[], "xs:untypedAtomic('7')"),
            "xs:integer",
        ),
    ]);
    assert_eq!(
        eval(&library, "f:promoted() instance of xs:double").unwrap(),
        "true"
    );
    assert_eq!(
        eval(&library, "f:cast() instance of xs:integer").unwrap(),
        "true"
    );
}

#[test]
fn a_result_its_return_type_does_not_admit_is_a_type_error() {
    let library = library([returning(
        declare("wrong", &["x"], &[("a", "$x")], "$a"),
        "xs:integer",
    )]);
    assert_eq!(eval(&library, "f:wrong(1)").unwrap(), "1");
    let error = eval(&library, "f:wrong('a')").unwrap_err();
    // the result belongs to no step and not to the output's text
    assert_eq!(
        located(&error, &["$x", "$a"]),
        (
            ErrorValue::XPTY0004,
            "wrong".to_string(),
            DeclaredPart::Signature,
            ""
        )
    );
}

// --- the namespaces a text runs under

// `f:uris($s, $u, $q)`: its first step is written with `p` bound to A, its
// second with `p` bound to B and `q` bound too, and each resolves the
// prefix of `$s` (a string) and of `$u` (an untyped value) at run time in
// one of four ways: the `xs:QName` constructor, `cast as`, `castable as`
// (of `q:x`, a prefix only the second step binds), and a general
// comparison of the untyped value with the QName `$q`.
fn uris(site: &str) -> DeclaredFunctions {
    let a = DeclaredNamespaces::new([("p", A)]);
    let b = DeclaredNamespaces::new([("p", B), ("q", B)]);
    let none = DeclaredNamespaces::new([]);
    let text = match site {
        "constructor" => "namespace-uri-from-QName(xs:QName($s))",
        "cast" => "namespace-uri-from-QName($s cast as xs:QName)",
        "cast untyped" => "namespace-uri-from-QName($u cast as xs:QName)",
        "castable" => "'q:x' castable as xs:QName",
        "castable untyped" => "xs:untypedAtomic('q:x') castable as xs:QName",
        "equal" => "$u = $q",
        "not equal" => "$u != $q",
        _ => unreachable!(),
    };
    library([FunctionDeclaration {
        name: function_name("uris"),
        params: ["s", "u", "q"]
            .map(|name| DeclaredParam {
                name: variable(name),
                type_: None,
            })
            .into(),
        return_type: None,
        steps: vec![
            DeclaredStep {
                name: variable("first"),
                expression: DeclaredSource::new(text, &a),
            },
            DeclaredStep {
                name: variable("second"),
                expression: DeclaredSource::new(text, &b),
            },
        ],
        output: DeclaredSource::new("($first, $second)", &none),
    }])
}

// The call, between two uses of the caller's own `p`, which is bound to C.
const CALL_URIS: &str = "let $s := 'p:x', $u := xs:untypedAtomic($s) return ( \
     namespace-uri-from-QName(xs:QName($s)), \
     f:uris($s, $u, QName('http://example.com/a', 'x')), \
     namespace-uri-from-QName(xs:QName($s)), \
     namespace-uri-from-QName($u cast as xs:QName) )";

#[test]
fn each_step_resolves_a_prefix_at_run_time_in_its_own_namespaces() {
    for (site, first, second) in [
        ("constructor", A, B),
        ("cast", A, B),
        ("cast untyped", A, B),
        ("castable", "false", "true"),
        ("castable untyped", "false", "true"),
        // `p:x` is A's `x` in the first step, and B's in the second
        ("equal", "true", "false"),
        ("not equal", "false", "true"),
    ] {
        assert_eq!(
            eval(&uris(site), CALL_URIS).unwrap(),
            // and the caller's `p` is C before the call and after it
            format!("{C} {first} {second} {C} {C}"),
            "for {site}"
        );
    }
}

#[test]
fn the_callers_namespaces_are_in_force_after_a_call_that_failed() {
    // The same compiled expression is run twice: the first run ends in an
    // error raised in the function's second step, the second run does not
    // call the function.
    let a = DeclaredNamespaces::new([("p", A)]);
    let library = library([FunctionDeclaration {
        name: function_name("fail"),
        params: vec![DeclaredParam {
            name: variable("s"),
            type_: None,
        }],
        return_type: None,
        steps: vec![
            DeclaredStep {
                name: variable("first"),
                expression: DeclaredSource::new("xs:QName($s)", &a),
            },
            DeclaredStep {
                name: variable("second"),
                expression: DeclaredSource::new("error()", &a),
            },
        ],
        output: DeclaredSource::new("$first", &a),
    }]);
    let mut builder = StaticContextBuilder::default();
    builder.add_namespace("f", NS);
    builder.add_namespace("p", C);
    builder.variable_names([variable("fail")]);
    builder.declared_functions(library.clone());
    let queries = Queries::default();
    let query = queries
        .many_with_context(
            "(if ($fail) then f:fail('p:x') else (), \
             namespace-uri-from-QName(xs:QName('p:x')))",
            |documents, item| Ok(item.string_value(documents.xot())?),
            builder.build().unwrap(),
        )
        .unwrap();
    let mut documents = Documents::new();
    let mut run = |fail: bool| {
        query.execute_build_context(&mut documents, |builder| {
            builder.variables([(variable("fail"), fail.into())].into_iter().collect());
        })
    };
    let error = run(true).unwrap_err();
    assert_eq!(
        located(&error, &["xs:QName($s)", "error()", "$first"]),
        (
            ErrorValue::FOER0000,
            "fail".to_string(),
            DeclaredPart::Step(1),
            "error()"
        )
    );
    assert_eq!(run(false).unwrap(), vec![C.to_string()]);
}

#[test]
fn a_function_item_resolves_prefixes_in_the_namespaces_of_its_own_text() {
    let a = DeclaredNamespaces::new([("p", A), ("f", NS)]);
    let b = DeclaredNamespaces::new([("p", B), ("f", NS)]);
    let resolve = "function($s) { namespace-uri-from-QName(xs:QName($s)) }";
    let one = |name: &str, params: &[&str], text: &str, namespaces: &DeclaredNamespaces| {
        FunctionDeclaration {
            name: function_name(name),
            params: params
                .iter()
                .map(|name| DeclaredParam {
                    name: variable(name),
                    type_: None,
                })
                .collect(),
            return_type: None,
            steps: Vec::new(),
            output: DeclaredSource::new(text, namespaces),
        }
    };
    let library = library([
        // returns an inline function written under A
        one("make", &[], resolve, &a),
        // calls the function it is given, from a text under B
        one("apply", &["g", "s"], "$g($s)", &b),
        // a higher-order built-in calls an inline function written here
        one("each", &["s"], &format!("for-each($s, {resolve})"), &a),
        // under B: calls a function under A, then resolves for itself
        one(
            "nested",
            &["s"],
            "(f:each($s), namespace-uri-from-QName(xs:QName($s)))",
            &b,
        ),
    ]);
    // made under A, called by the caller (C)
    assert_eq!(eval(&library, "f:make()('p:x')").unwrap(), A);
    // made under A, called from a text under B
    assert_eq!(eval(&library, "f:apply(f:make(), 'p:x')").unwrap(), A);
    // written by the caller (C), called from a text under B
    assert_eq!(
        eval(&library, &format!("f:apply({resolve}, 'p:x')")).unwrap(),
        C
    );
    assert_eq!(eval(&library, "f:each('p:x')").unwrap(), A);
    assert_eq!(
        eval(
            &library,
            "(f:nested('p:x'), namespace-uri-from-QName(xs:QName('p:x')))"
        )
        .unwrap(),
        format!("{A} {B} {C}")
    );
}

#[test]
fn a_step_has_its_namespaces_again_after_a_recursive_call() {
    let a = DeclaredNamespaces::new([("p", A), ("f", NS)]);
    let b = DeclaredNamespaces::new([("p", B)]);
    let library = library([FunctionDeclaration {
        name: function_name("again"),
        params: ["n", "s"]
            .map(|name| DeclaredParam {
                name: variable(name),
                type_: None,
            })
            .into(),
        return_type: None,
        steps: vec![DeclaredStep {
            name: variable("first"),
            // the call returns out of the output, which is under B
            expression: DeclaredSource::new(
                "(if ($n gt 0) then f:again($n - 1, $s) else (), \
                 namespace-uri-from-QName(xs:QName($s)))",
                &a,
            ),
        }],
        output: DeclaredSource::new("($first, namespace-uri-from-QName(xs:QName($s)))", &b),
    }]);
    assert_eq!(
        eval(&library, "f:again(1, 'p:x')").unwrap(),
        format!("{A} {B} {A} {B}")
    );
}

#[test]
fn a_reference_to_a_built_in_resolves_prefixes_where_it_is_called() {
    // A limit. XPath 3.1 section 3.1.6 binds a named function reference to
    // the static context of the reference, so `xs:QName#1` written by the
    // caller should resolve `p` to C wherever it is called. It resolves it
    // in the namespaces of the text that calls it.
    let b = DeclaredNamespaces::new([("p", B)]);
    let library = library([FunctionDeclaration {
        name: function_name("apply"),
        params: ["g", "s"]
            .map(|name| DeclaredParam {
                name: variable(name),
                type_: None,
            })
            .into(),
        return_type: None,
        steps: Vec::new(),
        output: DeclaredSource::new("namespace-uri-from-QName($g($s))", &b),
    }]);
    assert_eq!(eval(&library, "f:apply(xs:QName#1, 'p:x')").unwrap(), B);
    // the same function, looked up where the caller's namespaces hold
    assert_eq!(
        eval(
            &library,
            "f:apply(function-lookup(xs:QName('xs:QName'), 1), 'p:x')"
        )
        .unwrap(),
        B
    );
    // A partial application is a function written where it stands, and an
    // arrow call is a call: both resolve the prefix where they are
    // written, here in the calling expression.
    assert_eq!(eval(&library, "f:apply(xs:QName(?), 'p:x')").unwrap(), C);
    assert_eq!(
        eval(&library, "namespace-uri-from-QName('p:x' => xs:QName())").unwrap(),
        C
    );
}

// --- whether a function compiles, asked without a caller

// The check's answer per function: its local name and arity, and for one
// that does not compile the error code, the function the error is in, and
// the part.
type Refused = Option<(ErrorValue, String, DeclaredPart)>;

fn checked(library: &DeclaredFunctions) -> Vec<(String, usize, Refused)> {
    check_declared_functions(context(library))
        .into_iter()
        .map(|check| {
            let refused = check.result.err().map(|error| {
                let error = sound(Arc::unwrap_or_clone(error), None);
                assert_eq!(error.span, None);
                let origin = error.origin.expect("the check names a function");
                (
                    error.error,
                    origin.function.local_name().to_string(),
                    origin.part,
                )
            });
            (check.name.local_name().to_string(), check.arity, refused)
        })
        .collect()
}

fn broken_library() -> DeclaredFunctions {
    library([
        declare("fine", &[], &[], "1"),
        // an unknown function
        declare("unknown", &["x"], &[("a", "1")], "f:nope($x)"),
        // calls the function that does not compile
        declare("caller", &[], &[], "f:unknown(1)"),
        // and one that reaches it through another
        declare("far", &[], &[], "f:fine() + f:caller()"),
        // an unknown variable in the second step
        declare("variable", &[], &[("a", "1"), ("b", "$nope")], "$b"),
        // a text that does not parse
        declare("syntax", &[], &[("a", "1 +")], "$a"),
        // a type that does not exist
        declare("type", &["x as xs:nope"], &[], "$x"),
        // two functions that call each other, and compile
        declare("ping", &["n"], &[], "if ($n) then f:pong($n - 1) else 0"),
        declare("pong", &["n"], &[], "if ($n) then f:ping($n - 1) else 0"),
        // two that call each other, one of which does not compile
        declare("tick", &["n"], &[], "f:tock($n)"),
        declare("tock", &["n"], &[("a", "f:tick($n)")], "$a + ."),
        // refers to a function that does not compile, without calling it
        declare("reference", &[], &[], "f:syntax#0"),
        // a function of the context item, called without an argument:
        // refused only when the lowered body is compiled to code
        declare("late", &[], &[("a", "local-name()")], "$a"),
    ])
}

#[test]
fn each_function_is_checked_with_everything_it_reaches() {
    let refused = |code, function: &str, part| Some((code, function.to_string(), part));
    let expected = [
        ("fine", 0, None),
        (
            "unknown",
            1,
            refused(ErrorValue::XPST0017, "unknown", DeclaredPart::Output),
        ),
        (
            "caller",
            0,
            refused(ErrorValue::XPST0017, "unknown", DeclaredPart::Output),
        ),
        (
            "far",
            0,
            refused(ErrorValue::XPST0017, "unknown", DeclaredPart::Output),
        ),
        (
            "variable",
            0,
            refused(ErrorValue::XPST0008, "variable", DeclaredPart::Step(1)),
        ),
        (
            "syntax",
            0,
            refused(ErrorValue::XPST0003, "syntax", DeclaredPart::Step(0)),
        ),
        (
            "type",
            1,
            refused(ErrorValue::XPST0051, "type", DeclaredPart::Signature),
        ),
        ("ping", 1, None),
        ("pong", 1, None),
        (
            "tick",
            1,
            refused(ErrorValue::XPDY0002, "tock", DeclaredPart::Output),
        ),
        (
            "tock",
            1,
            refused(ErrorValue::XPDY0002, "tock", DeclaredPart::Output),
        ),
        (
            "reference",
            0,
            refused(ErrorValue::XPST0003, "syntax", DeclaredPart::Step(0)),
        ),
        (
            "late",
            0,
            refused(ErrorValue::XPDY0002, "late", DeclaredPart::Step(0)),
        ),
    ]
    .map(|(name, arity, refused)| (name.to_string(), arity, refused));
    assert_eq!(checked(&broken_library()), expected);
}

#[test]
fn a_caller_of_a_function_that_does_not_compile_does_not_compile() {
    let library = broken_library();
    for (call, code, function, part) in [
        (
            "f:unknown(1)",
            ErrorValue::XPST0017,
            "unknown",
            DeclaredPart::Output,
        ),
        (
            "f:far()",
            ErrorValue::XPST0017,
            "unknown",
            DeclaredPart::Output,
        ),
        (
            "f:variable()",
            ErrorValue::XPST0008,
            "variable",
            DeclaredPart::Step(1),
        ),
        (
            "f:syntax()",
            ErrorValue::XPST0003,
            "syntax",
            DeclaredPart::Step(0),
        ),
        (
            "f:type(1)",
            ErrorValue::XPST0051,
            "type",
            DeclaredPart::Signature,
        ),
        (
            "f:tick(1)",
            ErrorValue::XPDY0002,
            "tock",
            DeclaredPart::Output,
        ),
        (
            "f:reference()",
            ErrorValue::XPST0003,
            "syntax",
            DeclaredPart::Step(0),
        ),
    ] {
        let error = compile_error(&library, call);
        assert_eq!(error.span, None, "for `{call}`");
        let origin = error.origin.expect("the error names a function");
        assert_eq!(
            (error.error, origin.function.local_name(), origin.part),
            (code, function, part),
            "for `{call}`"
        );
    }
    // an expression that reaches none of them compiles and runs
    assert_eq!(eval(&library, "f:fine() + f:ping(3)").unwrap(), "1");
}

// Every function that calls a failing function fails, not the first one
// the check comes to.
#[test]
fn every_direct_caller_of_a_function_that_does_not_compile_is_reported() {
    let library = library([
        declare("first", &[], &[], "f:broken()"),
        declare("broken", &[], &[], "1 +"),
        declare("second", &[], &[], "f:broken() + 1"),
        declare("third", &[], &[("a", "f:broken()")], "$a"),
        declare("fine", &[], &[], "1"),
    ]);
    let refused = Some((
        ErrorValue::XPST0003,
        "broken".to_string(),
        DeclaredPart::Output,
    ));
    assert_eq!(
        checked(&library),
        [
            ("first".to_string(), 0, refused.clone()),
            ("broken".to_string(), 0, refused.clone()),
            ("second".to_string(), 0, refused.clone()),
            ("third".to_string(), 0, refused.clone()),
            ("fine".to_string(), 0, None),
        ]
    );
}

// A static context that was given no library has no function to check,
// and one that was given an empty library has none either.
#[test]
fn the_check_of_a_static_context_without_functions_is_empty() {
    let static_context = StaticContextBuilder::default().build().unwrap();
    assert!(check_declared_functions(static_context).is_empty());
    assert!(checked(&library([])).is_empty());
}

#[test]
fn the_check_reports_a_functions_own_error_before_one_it_reaches() {
    let library = library([
        // refused when its lowered body is compiled to code, after the
        // function it calls is known to be reached
        declare("own", &[], &[("a", "f:bad()")], "local-name()"),
        declare("bad", &[], &[], "$nope"),
    ]);
    let refused = |code, function: &str, part| Some((code, function.to_string(), part));
    assert_eq!(
        checked(&library),
        [
            (
                "own".to_string(),
                0,
                refused(ErrorValue::XPDY0002, "own", DeclaredPart::Output)
            ),
            (
                "bad".to_string(),
                0,
                refused(ErrorValue::XPST0008, "bad", DeclaredPart::Output)
            ),
        ]
    );
}

#[test]
fn the_check_and_a_compile_may_report_different_errors_for_a_caller() {
    // `first` is refused when it is compiled to code, `second` already
    // when it is lowered. The check gives the caller the error of the
    // nearest function that fails, and of two as near the one declared
    // first; a compile lowers everything the caller reaches before it
    // compiles any of it to code, and so meets `second` first.
    let library = library([
        declare("caller", &[], &[], "(f:first(), f:second())"),
        declare("first", &[], &[], "local-name()"),
        declare("second", &[], &[], "$nope"),
    ]);
    assert_eq!(
        checked(&library)[0],
        (
            "caller".to_string(),
            0,
            Some((
                ErrorValue::XPDY0002,
                "first".to_string(),
                DeclaredPart::Output
            ))
        )
    );
    let error = compile_error(&library, "f:caller()");
    let origin = error.origin.as_ref().unwrap();
    assert_eq!(
        (error.error.clone(), origin.function.local_name()),
        (ErrorValue::XPST0008, "second")
    );
}

#[test]
fn the_check_answers_per_function_and_a_program_has_limits_of_its_own() {
    // 260 functions, each with 260 inline functions in its body: every
    // one compiles, and a program that reaches them all would hold more
    // functions than the 65,536 a program has places for.
    let inline = vec!["function() { 1 }"; 260].join(", ");
    let body = format!("count(({inline}))");
    let names = (0..260).map(|i| format!("g{i}")).collect::<Vec<_>>();
    let mut declarations = names
        .iter()
        .map(|name| declare(name, &[], &[], &body))
        .collect::<Vec<_>>();
    let calls = names
        .iter()
        .map(|name| format!("f:{name}()"))
        .collect::<Vec<_>>()
        .join(", ");
    declarations.push(declare("all", &[], &[], &format!("sum(({calls}))")));
    let library = library(declarations);
    let checks = checked(&library);
    assert_eq!(checks.len(), 261);
    assert!(checks.iter().all(|(_, _, refused)| refused.is_none()));
    assert_eq!(eval(&library, "f:g0() + f:g259()").unwrap(), "520");
    let error = compile_error(&library, "f:all()");
    assert_eq!(error.error, ErrorValue::XPDY0130);
}

#[test]
fn a_parameter_name_given_twice_is_an_error_of_the_function() {
    // XPath 3.1 section 3.1.7 has this code for an inline function
    let library = library([
        declare("twice", &["x", "x"], &[], "$x"),
        declare("fine", &[], &[], "1"),
    ]);
    assert_eq!(
        checked(&library),
        [
            (
                "twice".to_string(),
                2,
                Some((
                    ErrorValue::XQST0039,
                    "twice".to_string(),
                    DeclaredPart::Signature
                ))
            ),
            ("fine".to_string(), 0, None),
        ]
    );
}

// --- where an error is

#[test]
fn an_error_at_compile_time_names_the_part_the_position_and_the_arity() {
    // Each function has two parameters, and its error is in a text other
    // than its first step: the function, with its arity, the part, and
    // the text the position covers.
    let cases = [
        // a text that does not parse: a step, and the output
        (
            "parse-step",
            ["1", "2", "(1, 2 3)", "$c"],
            ErrorValue::XPST0003,
            DeclaredPart::Step(2),
            Some("3"),
        ),
        (
            "parse-output",
            ["1", "2", "3", "('é', $a +)"],
            ErrorValue::XPST0003,
            DeclaredPart::Output,
            Some(")"),
        ),
        // refused when the parsed text is lowered
        (
            "lower-step",
            ["1", "('é', $nope)", "3", "$b"],
            ErrorValue::XPST0008,
            DeclaredPart::Step(1),
            Some("$nope"),
        ),
        (
            "lower-output",
            ["1", "2", "3", "('é', f:nope($a))"],
            ErrorValue::XPST0017,
            DeclaredPart::Output,
            Some("f:nope($a)"),
        ),
        // refused when the lowered body is compiled to code: the compiler
        // has no position for a reference to a function
        (
            "code-step",
            ["1", "('é', local-name())", "3", "$b"],
            ErrorValue::XPDY0002,
            DeclaredPart::Step(1),
            None,
        ),
        (
            "code-output",
            ["1", "2", "3", "('é', local-name())"],
            ErrorValue::XPDY0002,
            DeclaredPart::Output,
            None,
        ),
    ];
    for (name, texts, code, part, covered) in cases {
        let library = library([declare(
            name,
            &["x", "y"],
            &[("a", texts[0]), ("b", texts[1]), ("c", texts[2])],
            texts[3],
        )]);
        let expected = (code, name.to_string(), part, covered.unwrap_or(""));
        let check = check_declared_functions(context(&library)).remove(0);
        let call = compile_error(&library, &format!("f:{name}(1, 2)"));
        for error in [Arc::unwrap_or_clone(check.result.unwrap_err()), call] {
            assert_eq!(located(&error, &texts), expected, "for {name}");
            let origin = error.origin.as_ref().unwrap();
            assert_eq!(origin.arity, 2, "for {name}");
            assert_eq!(origin.span.is_some(), covered.is_some(), "for {name}");
        }
    }
    // a type that does not parse is in no text, and has no position
    let wrong_type = DeclaredSource::new("xs:nope", &plain());
    let mut parameter = declare("parameter-type", &["x", "y"], &[("a", "1")], "$a");
    parameter.params[1].type_ = Some(wrong_type.clone());
    let mut result = declare("return-type", &["x", "y"], &[("a", "1")], "$a");
    result.return_type = Some(wrong_type);
    let library = library([parameter, result]);
    for (call, name) in [
        ("f:parameter-type(1, 2)", "parameter-type"),
        ("f:return-type(1, 2)", "return-type"),
    ] {
        let error = compile_error(&library, call);
        assert_eq!(
            located(&error, &[]),
            (
                ErrorValue::XPST0051,
                name.to_string(),
                DeclaredPart::Signature,
                ""
            )
        );
        let origin = error.origin.as_ref().unwrap();
        assert_eq!((origin.arity, origin.span), (2, None));
    }
}

#[test]
fn a_position_is_a_range_of_its_parts_text_or_absent() {
    // What `sound` asserts of every error in this file, here for errors
    // whose position was the empty range at the start of the text, or a
    // range that ends before it starts. The position is in the output,
    // after a step whose text is longer.
    let typed = declare("typed", &["x as xs:integer"], &[], "$x");
    // raised when the function is compiled
    for (text, code, covered) in [
        ("(1, 2, fn:name())", ErrorValue::XPDY0002, None),
        ("(1, 2, fn:lang('en'))", ErrorValue::XPDY0002, None),
        ("(1, 2, fn:root())", ErrorValue::XPDY0002, None),
        ("(1, 2, fn:name#0)", ErrorValue::XPDY0002, Some("fn:name#0")),
        ("(1, 2, /)", ErrorValue::XPDY0002, None),
        ("(1, 2, .)", ErrorValue::XPDY0002, Some(".")),
        ("(1, 2, a)", ErrorValue::XPDY0002, Some("a")),
        (
            "(1, 2, fn:position())",
            ErrorValue::XPDY0002,
            Some("fn:position()"),
        ),
        ("local-name()", ErrorValue::XPDY0002, None),
        // the text ends where an operand has to follow
        ("1 + + ", ErrorValue::XPST0003, Some("")),
        ("1 +", ErrorValue::XPST0003, Some("")),
        ("", ErrorValue::XPST0003, None),
        ("  ", ErrorValue::XPST0003, Some("")),
        ("('日本', 1 +)", ErrorValue::XPST0003, Some(")")),
    ] {
        let library = library([declare(
            "at",
            &[],
            &[("a", "'a step that is longer than the output'")],
            text,
        )]);
        let error = compile_error(&library, "f:at()");
        let (found, _, part, found_covered) = located(&error, &["", text]);
        assert_eq!(
            (found, part, found_covered),
            (code, DeclaredPart::Output, covered.unwrap_or("")),
            "for `{text}`"
        );
        let span = error.origin.as_ref().unwrap().span;
        assert_eq!(span.is_some(), covered.is_some(), "for `{text}`");
        if covered == Some("") {
            // the end of the text
            assert_eq!(span.unwrap().range(), text.len()..text.len());
        }
    }
    // raised when the function runs
    for (text, code, covered) in [
        ("(1, 2, f:typed#1('x'))", ErrorValue::XPTY0004, None),
        ("(1, 2, fn:abs#1('x'))", ErrorValue::XPTY0004, None),
        (
            "(1, 2, function($y as xs:integer) { $y }('x'))",
            ErrorValue::XPTY0004,
            None,
        ),
        (
            "(1, 2, fn:abs('x'))",
            ErrorValue::XPTY0004,
            Some("fn:abs('x')"),
        ),
        (
            "(1, 2, f:typed('x'))",
            ErrorValue::XPTY0004,
            Some("f:typed('x')"),
        ),
        ("('é', 1 idiv 0)", ErrorValue::FOAR0001, Some("1 idiv 0")),
        ("('é', error())", ErrorValue::FOER0000, Some("error()")),
        ("('日本', $a/b)", ErrorValue::XPTY0004, Some("b")),
    ] {
        let library = library([
            typed.clone(),
            declare(
                "at",
                &[],
                &[("a", "'a step that is longer than the output'")],
                text,
            ),
        ]);
        let error = eval(&library, "f:at()").unwrap_err();
        let (found, _, part, found_covered) = located(&error, &["", text]);
        assert_eq!(
            (found, part, found_covered),
            (code, DeclaredPart::Output, covered.unwrap_or("")),
            "for `{text}`"
        );
        assert_eq!(
            error.origin.as_ref().unwrap().span.is_some(),
            covered.is_some(),
            "for `{text}`"
        );
    }
}

#[test]
fn an_error_at_run_time_names_the_function_and_the_step() {
    let texts = ["$x + 1", "(1, 10 idiv $x, 3)", "$a + sum($b)"];
    let library = library([declare(
        "divide",
        &["x"],
        &[("a", texts[0]), ("b", texts[1])],
        texts[2],
    )]);
    assert_eq!(eval(&library, "f:divide(5)").unwrap(), "12");
    let error = eval(&library, "1 + f:divide(0)").unwrap_err();
    assert_eq!(
        located(&error, &texts),
        (
            ErrorValue::FOAR0001,
            "divide".to_string(),
            DeclaredPart::Step(1),
            "10 idiv $x"
        )
    );
    assert_eq!(error.origin.as_ref().unwrap().arity, 1);
    assert_eq!(
        error.to_string(),
        format!(
            "FOAR0001 Division by zero. (in declared function Q{{{NS}}}divide#1, step 1, 4..14)"
        )
    );
}

#[test]
fn an_error_in_the_output_and_in_an_inline_function_of_a_step() {
    let texts = ["function($y) { 10 idiv $y }", "$g($x) + (20 idiv $x)"];
    let library = library([
        declare("inline", &["x"], &[("g", texts[0])], "$g($x)"),
        declare("output", &["x"], &[("g", texts[0])], "$g(1) + (20 idiv $x)"),
    ]);
    // raised in the inline function, which is written in the first step
    let error = eval(&library, "f:inline(0)").unwrap_err();
    assert_eq!(
        located(&error, &[texts[0], "$g($x)"]),
        (
            ErrorValue::FOAR0001,
            "inline".to_string(),
            DeclaredPart::Step(0),
            "10 idiv $y"
        )
    );
    let error = eval(&library, "f:output(0)").unwrap_err();
    assert_eq!(
        located(&error, &[texts[0], "$g(1) + (20 idiv $x)"]),
        (
            ErrorValue::FOAR0001,
            "output".to_string(),
            DeclaredPart::Output,
            "20 idiv $x"
        )
    );
}

#[test]
fn an_error_names_the_function_it_is_raised_in_not_its_caller() {
    let library = library([
        declare("inner", &["x"], &[], "10 idiv $x"),
        declare("outer", &["x"], &[("a", "f:inner($x)")], "$a"),
        declare("typed", &["x as xs:integer"], &[], "$x"),
        // the argument's conversion fails in the function that calls
        declare("passes", &[], &[("a", "1")], "f:typed('a')"),
    ]);
    let error = eval(&library, "f:outer(0)").unwrap_err();
    assert_eq!(
        located(&error, &["10 idiv $x"]),
        (
            ErrorValue::FOAR0001,
            "inner".to_string(),
            DeclaredPart::Output,
            "10 idiv $x"
        )
    );
    let error = eval(&library, "f:passes()").unwrap_err();
    let (code, function, part, _) = located(&error, &["1", "f:typed('a')"]);
    assert_eq!(
        (code, function.as_str(), part),
        (ErrorValue::XPTY0004, "passes", DeclaredPart::Output)
    );
}

#[test]
fn an_error_of_the_calling_expression_has_its_position_there() {
    let library = library([declare("one", &[], &[], "1")]);
    let xpath = "f:one() + (1 idiv 0)";
    let error = eval(&library, xpath).unwrap_err();
    assert_eq!(error.error, ErrorValue::FOAR0001);
    assert_eq!(error.origin, None);
    assert_eq!(&xpath[error.span.unwrap().range()], "1 idiv 0");
}

// --- names a function cannot take

// XPath declares no functions, so the rules for a declared function's name
// are those of a function declaration in XQuery 3.1 (section 5.18). A
// function that breaks one is refused on its own: it is in the library
// with that error, as one whose text does not parse is, and the others
// are untouched.

fn named(namespace: &str, local: &str, params: &[&str], output: &str) -> FunctionDeclaration {
    FunctionDeclaration {
        name: Name::new(local.to_string(), namespace.to_string(), String::new()),
        ..declare(local, params, &[], output)
    }
}

fn refused_as(code: ErrorValue, function: &str) -> Refused {
    Some((code, function.to_string(), DeclaredPart::Signature))
}

#[test]
fn two_functions_of_one_name_and_arity_are_both_refused() {
    // XQST0034
    let library = library([
        declare("same", &["x"], &[], "1"),
        declare("other", &[], &[], "1"),
        declare("same", &["y"], &[], "2"),
        declare("caller", &[], &[], "f:same(1)"),
        // another arity is another function
        declare("same", &[], &[], "3"),
    ]);
    let refused = refused_as(ErrorValue::XQST0034, "same");
    assert_eq!(
        checked(&library),
        [
            ("same".to_string(), 1, refused.clone()),
            ("other".to_string(), 0, None),
            ("same".to_string(), 1, refused.clone()),
            // a caller fails through it
            ("caller".to_string(), 0, refused.clone()),
            ("same".to_string(), 0, None),
        ]
    );
    // neither is chosen: a call is the error
    for call in ["f:same(1)", "f:same#1", "f:caller()"] {
        let error = compile_error(&library, call);
        assert_eq!(
            located(&error, &[]),
            (
                ErrorValue::XQST0034,
                "same".to_string(),
                DeclaredPart::Signature,
                ""
            ),
            "for `{call}`"
        );
        assert_eq!(error.origin.as_ref().unwrap().arity, 1);
    }
    assert_eq!(eval(&library, "f:other() + f:same()").unwrap(), "4");
}

// XPath 3.1 section 2 makes a name in the namespace of `xmlns` a static
// error, XQST0070: a function declared in it is refused with that, and a
// call of it is that error of the text the call is written in, with the
// URI in braces or with a prefix bound to it.
#[test]
fn a_function_in_the_xmlns_namespace_is_refused() {
    const XMLNS: &str = "http://www.w3.org/2000/xmlns/";
    let library = library([
        named(XMLNS, "bound", &[], "17"),
        named(XMLNS, "if", &[], "17"),
        declare("fine", &[], &[], "1"),
    ]);
    assert_eq!(
        checked(&library),
        [
            (
                "bound".to_string(),
                0,
                refused_as(ErrorValue::XQST0070, "bound")
            ),
            ("if".to_string(), 0, refused_as(ErrorValue::XQST0070, "if")),
            ("fine".to_string(), 0, None),
        ]
    );
    for call in [
        format!("Q{{{XMLNS}}}bound()"),
        format!("Q{{ {XMLNS}}}if()"),
        format!("Q{{{XMLNS}}}bound#0"),
    ] {
        let error = compile_error(&library, &call);
        assert_eq!(
            (error.error, error.origin),
            (ErrorValue::XQST0070, None),
            "for `{call}`"
        );
    }
    // A prefix a host binds to that namespace writes the same name: a call
    // through it is the same error of the calling text, at the name, and
    // does not reach the function.
    for call in ["x:bound()", "x:bound#0", "x:if()", "x:none()"] {
        let mut builder = StaticContextBuilder::default();
        builder.add_namespace("x", XMLNS);
        builder.declared_functions(library.clone());
        let error = Queries::default()
            .sequence_with_context(call, builder.build().unwrap())
            .map(|_| ())
            .unwrap_err();
        let error = sound(error, Some(call));
        assert_eq!(
            (error.error, error.origin),
            (ErrorValue::XQST0070, None),
            "for `{call}`"
        );
        let name = call.trim_end_matches("()").trim_end_matches("#0");
        assert_eq!(&call[error.span.unwrap().range()], name, "for `{call}`");
    }
    assert_eq!(eval(&library, "f:fine()").unwrap(), "1");
    // In a text of a function, under the prefixes of that text, it is the
    // error of that function, at the name.
    let bound = DeclaredNamespaces::new([("f", NS), ("x", XMLNS)]);
    let written = library_in(
        [
            FunctionDeclaration {
                output: DeclaredSource::new("1 + x:bound()", &bound),
                ..declare("caller", &[], &[], "")
            },
            FunctionDeclaration {
                output: DeclaredSource::new("let $x:v := 17 return $x:v", &bound),
                ..declare("binder", &[], &[], "")
            },
            declare("fine", &[], &[], "1"),
        ],
        XPathDialect::Standard,
    );
    let refused = |function: &str| {
        Some((
            ErrorValue::XQST0070,
            function.to_string(),
            DeclaredPart::Output,
        ))
    };
    assert_eq!(
        checked(&written),
        [
            ("caller".to_string(), 0, refused("caller")),
            ("binder".to_string(), 0, refused("binder")),
            ("fine".to_string(), 0, None),
        ]
    );
    assert_eq!(
        located(&compile_error(&written, "f:caller()"), &["1 + x:bound()"]),
        (
            ErrorValue::XQST0070,
            "caller".to_string(),
            DeclaredPart::Output,
            "x:bound"
        )
    );
    assert_eq!(eval(&written, "f:fine()").unwrap(), "1");
}

#[test]
fn every_function_of_one_name_and_arity_is_refused() {
    // three of them: the third is refused as the second is
    let library = library([
        declare("same", &["x"], &[], "1"),
        declare("same", &["y"], &[], "2"),
        declare("same", &["z"], &[], "3"),
    ]);
    let refused = refused_as(ErrorValue::XQST0034, "same");
    assert_eq!(
        checked(&library),
        [
            ("same".to_string(), 1, refused.clone()),
            ("same".to_string(), 1, refused.clone()),
            ("same".to_string(), 1, refused.clone()),
        ]
    );
}

// A function that has an error of its own and a twin is reported as the
// twin is, with XQST0034: the error of its text or of its parameters is
// not looked at, for the second, or is replaced, for the first.
#[test]
fn a_function_with_a_twin_is_refused_for_that_whatever_else_is_wrong_with_it() {
    let twins = library([
        // does not parse
        declare("first", &["x"], &[], "1 +"),
        declare("first", &["y"], &[], "1"),
        declare("second", &["x"], &[], "1"),
        declare("second", &["y"], &[], "1 +"),
        // a parameter name given twice, XQST0039 on its own
        declare("named", &["x", "x"], &[], "1"),
        declare("named", &["x", "y"], &[], "1"),
    ]);
    assert_eq!(
        checked(&twins),
        ["first", "first", "second", "second", "named", "named"].map(|name| (
            name.to_string(),
            if name == "named" { 2 } else { 1 },
            refused_as(ErrorValue::XQST0034, name)
        ))
    );
    // on its own each of the three has its own error
    for (declaration, code, part) in [
        (
            declare("first", &["x"], &[], "1 +"),
            ErrorValue::XPST0003,
            DeclaredPart::Output,
        ),
        (
            declare("named", &["x", "x"], &[], "1"),
            ErrorValue::XQST0039,
            DeclaredPart::Signature,
        ),
    ] {
        let alone = checked(&library([declaration]));
        let (code_alone, _, part_alone) = alone[0].2.clone().unwrap();
        assert_eq!((code_alone, part_alone), (code, part));
    }
    // A name that is refused comes first: two functions of one name in a
    // reserved namespace are each refused for the name.
    let reserved = library([
        named(FN, "mine", &["x"], "1"),
        named(FN, "mine", &["y"], "1"),
    ]);
    let refused = refused_as(ErrorValue::XQST0045, "mine");
    assert_eq!(
        checked(&reserved),
        [
            ("mine".to_string(), 1, refused.clone()),
            ("mine".to_string(), 1, refused.clone()),
        ]
    );
    // So does a number of parameters no call passes: two functions of one
    // name with 256 parameters each are each refused for the number, and
    // are not looked at as twins, since no call names either.
    let names = (0..256).map(|i| format!("p{i}")).collect::<Vec<_>>();
    let params = names.iter().map(String::as_str).collect::<Vec<_>>();
    let wide = library([
        declare("wide", &params, &[], "1"),
        declare("wide", &params, &[], "2"),
    ]);
    let refused = refused_as(ErrorValue::XPDY0130, "wide");
    assert_eq!(
        checked(&wide),
        [
            ("wide".to_string(), 256, refused.clone()),
            ("wide".to_string(), 256, refused.clone()),
        ]
    );
}

#[test]
fn a_function_with_more_parameters_than_a_call_passes_is_refused() {
    // a call passes at most 255 arguments: an implementation limit
    let names = (0..256).map(|i| format!("p{i}")).collect::<Vec<_>>();
    let params = names.iter().map(String::as_str).collect::<Vec<_>>();
    let library = library([
        declare("wide", &params, &[], "1"),
        declare("wide", &params[..255], &[], "$p254"),
        declare("fine", &[], &[], "1"),
    ]);
    assert_eq!(
        checked(&library),
        [
            (
                "wide".to_string(),
                256,
                refused_as(ErrorValue::XPDY0130, "wide")
            ),
            ("wide".to_string(), 255, None),
            ("fine".to_string(), 0, None),
        ]
    );
    let error = check_declared_functions(context(&library))
        .remove(0)
        .result
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        format!(
            "XPDY0130 Implementation-dependent limit exceeded. \
             (in declared function Q{{{NS}}}wide#256, signature)"
        )
    );
    // 255 parameters are as many as a call passes
    let arguments = (1..=255)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    assert_eq!(
        eval(&library, &format!("f:wide({arguments}) + f:fine()")).unwrap(),
        "256"
    );
    // No call names the function of 256 parameters, so none reports its
    // error: a call with 256 arguments is refused as a call, in the
    // calling text, and so is a reference to that arity, which is no
    // arity.
    let error = compile_error(&library, &format!("f:wide({arguments}, 256)"));
    assert_eq!((error.error, error.origin), (ErrorValue::XPDY0130, None));
    let error = compile_error(&library, "f:wide#256");
    assert_eq!((error.error, error.origin), (ErrorValue::FOAR0002, None));
}

// A function's number of parameters is not narrowed to the eight bits of
// an arity: one of 256 parameters is no function of arity 0, and one of
// 257 none of arity 1.
#[test]
fn a_function_of_256_parameters_is_not_a_function_of_arity_0() {
    use xee_interpreter::wrap_xpath_fn;

    let names = (0..257).map(|i| format!("p{i}")).collect::<Vec<_>>();
    let params = names.iter().map(String::as_str).collect::<Vec<_>>();
    let wide = || declare("wide", &params[..256], &[], "'wide'");
    let narrow = || declare("wide", &[], &[], "'narrow'");
    let refused = (
        "wide".to_string(),
        256,
        refused_as(ErrorValue::XPDY0130, "wide"),
    );
    let fine = ("wide".to_string(), 0, None);
    for wide_first in [true, false] {
        let library = if wide_first {
            library([wide(), narrow()])
        } else {
            library([narrow(), wide()])
        };
        let expected = if wide_first {
            [refused.clone(), fine.clone()]
        } else {
            [fine.clone(), refused.clone()]
        };
        assert_eq!(checked(&library), expected);
        // a call and a reference at arity 0 reach the function of arity 0
        assert_eq!(
            eval(&library, "(f:wide(), f:wide#0(), function-arity(f:wide#0))").unwrap(),
            "narrow narrow 0",
            "wide first: {wide_first}"
        );
    }
    // nor is one of 257 parameters in conflict with an extension function
    // of arity 1
    let mut builder = StaticContextBuilder::default();
    builder.add_namespace("f", NS);
    builder.add_function(wrap_xpath_fn!(extension::host));
    builder.declared_functions(library([declare("host", &params, &[], "1")]));
    let query = Queries::default()
        .one_with_context(
            "f:host(1)",
            |documents, item| Ok(item.string_value(documents.xot())?),
            builder.build().unwrap(),
        )
        .unwrap();
    let mut documents = Documents::new();
    assert_eq!(
        query.execute_build_context(&mut documents, |_| ()).unwrap(),
        "101"
    );
}

#[test]
fn a_function_in_no_namespace_is_refused() {
    // XQST0060
    let library = library([
        named("", "bare", &["x"], "$x"),
        declare("fine", &[], &[], "1"),
    ]);
    assert_eq!(
        checked(&library),
        [
            (
                "bare".to_string(),
                1,
                refused_as(ErrorValue::XQST0060, "bare")
            ),
            ("fine".to_string(), 0, None),
        ]
    );
    // A name written without a prefix is in the default function
    // namespace, and `Q{}bare` is read as such a name (a known departure
    // from XPath 3.1 section 2): neither names the function.
    for call in ["bare(1)", "Q{}bare(1)", "bare#1"] {
        let error = compile_error(&library, call);
        assert_eq!(error.error, ErrorValue::XPST0017, "for `{call}`");
        assert_eq!(error.origin, None, "for `{call}`");
    }
    // A name written with a prefix that is bound to no namespace does
    // name it, and the call is the function's error.
    let mut builder = StaticContextBuilder::default();
    builder.add_namespace("none", "");
    builder.declared_functions(library.clone());
    for call in ["none:bare(1)", "none:bare#1"] {
        let error = Queries::default()
            .sequence_with_context(call, builder.build().unwrap())
            .map(|_| ())
            .unwrap_err();
        assert_eq!(
            located(&error, &[]),
            (
                ErrorValue::XQST0060,
                "bare".to_string(),
                DeclaredPart::Signature,
                ""
            ),
            "for `{call}`"
        );
    }
    assert_eq!(eval(&library, "f:fine()").unwrap(), "1");
}

const FN: &str = "http://www.w3.org/2005/xpath-functions";

#[test]
fn a_function_in_a_reserved_namespace_is_refused() {
    // XQST0045, for each namespace XQuery 3.1 section 5.18 lists
    for namespace in [
        "http://www.w3.org/XML/1998/namespace",
        "http://www.w3.org/2001/XMLSchema",
        "http://www.w3.org/2001/XMLSchema-instance",
        FN,
        "http://www.w3.org/2005/xpath-functions/math",
        "http://www.w3.org/2012/xquery",
        "http://www.w3.org/2005/xpath-functions/array",
        "http://www.w3.org/2005/xpath-functions/map",
    ] {
        let library = library([
            named(namespace, "mine", &["x"], "$x"),
            declare("fine", &[], &[], "1"),
        ]);
        assert_eq!(
            checked(&library),
            [
                (
                    "mine".to_string(),
                    1,
                    refused_as(ErrorValue::XQST0045, "mine")
                ),
                ("fine".to_string(), 0, None),
            ],
            "for {namespace}"
        );
    }
    // The name of a built-in at an arity it does not have is such a name,
    // and a call of it is the error; `position` and `last` are no
    // exception. The built-in at its own arity is the built-in.
    let library = library([
        named(FN, "count", &["x", "y", "z"], "0"),
        named(FN, "count", &["x"], "0"),
        named(FN, "position", &["x"], "$x"),
        named(FN, "last", &["x"], "$x"),
    ]);
    for (call, function) in [
        ("count((1, 2), 3, 4)", "count"),
        ("count#3", "count"),
        ("position(7)", "position"),
        ("position#1(7)", "position"),
        ("last(7)", "last"),
        ("last#1", "last"),
    ] {
        let error = compile_error(&library, call);
        assert_eq!(
            located(&error, &[]),
            (
                ErrorValue::XQST0045,
                function.to_string(),
                DeclaredPart::Signature,
                ""
            ),
            "for `{call}`"
        );
    }
    assert_eq!(
        eval(
            &library,
            "(count((1, 2)), (5, 6) ! position(), (5, 6) ! last())"
        )
        .unwrap(),
        "2 1 2 2 2"
    );
    assert_eq!(
        checked(&library)[1],
        (
            "count".to_string(),
            1,
            refused_as(ErrorValue::XQST0045, "count")
        )
    );
}

// The names XPath 3.1 A.3 reserves as function names. It reserves them "in
// an unprefixed form" only: with a prefix, or as a `Q{uri}local` name, each
// is the name of a function like any other.
const RESERVED_FUNCTION_NAMES: [&str; 18] = [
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

#[test]
fn a_function_may_have_a_reserved_word_as_its_local_name() {
    let library = library(
        RESERVED_FUNCTION_NAMES.map(|name| declare(name, &["x"], &[("a", "$x + 1")], "$a")),
    );
    assert!(checked(&library)
        .iter()
        .all(|(_, _, refused)| refused.is_none()));
    for name in RESERVED_FUNCTION_NAMES {
        for call in [
            format!("f:{name}(1)"),
            format!("f:{name}#1(1)"),
            format!("Q{{{NS}}}{name}(1)"),
            format!("Q{{{NS}}}{name}#1(1)"),
            // the URI of a braced name is whitespace normalized
            format!("Q{{ {NS}\n}}{name}(1)"),
            format!("1 => f:{name}()"),
            format!("f:{name}(?)(1)"),
        ] {
            assert_eq!(
                eval(&library, &call).map_err(|error| error.to_string()),
                Ok("2".to_string()),
                "for `{call}`"
            );
        }
    }
}

#[test]
fn a_body_calls_a_function_with_a_reserved_word_as_its_local_name() {
    let library = library([
        declare("if", &["x"], &[], "$x + 1"),
        declare("caller", &[], &[("a", "f:if(1)")], "f:if#1($a)"),
    ]);
    assert_eq!(eval(&library, "f:caller()").unwrap(), "3");
}

#[test]
fn a_reserved_function_name_is_reserved_without_a_prefix_only() {
    // through the plain API, with no declared function: a prefixed name is
    // read as a call, of a function that does not exist
    let code = |xpath: &str| {
        let mut builder = StaticContextBuilder::default();
        builder.add_namespace("p", C);
        // a prefix for no namespace: a name written with it has a prefix
        builder.add_namespace("none", "");
        match Queries::default().sequence_with_context(xpath, builder.build().unwrap()) {
            Ok(_) => panic!("`{xpath}` compiled"),
            Err(error) => sound(error, Some(xpath)).error,
        }
    };
    for name in RESERVED_FUNCTION_NAMES {
        for call in [
            format!("p:{name}(1)"),
            format!("fn:{name}(1)"),
            format!("Q{{{C}}}{name}(1)"),
            format!("p:{name}#1"),
            format!("Q{{{C}}}{name}#1"),
            format!("none:{name}(1)"),
            format!("none:{name}#1"),
        ] {
            assert_eq!(code(&call), ErrorValue::XPST0017, "for `{call}`");
        }
        // Without a prefix it is no function name. Nor is it as
        // `Q{}name`, which is read as a name without a prefix: a known
        // departure from XPath 3.1 section 2, under which it is a name in
        // no namespace, as `none:name` is.
        for call in [
            format!("{name}(1)"),
            format!("{name}#1"),
            format!("Q{{}}{name}(1)"),
            format!("Q{{}}{name}#1"),
        ] {
            assert_eq!(code(&call), ErrorValue::XPST0003, "for `{call}`");
        }
    }
}

// --- the default namespaces of a text

#[test]
fn a_text_has_its_own_default_element_and_function_namespaces() {
    const E: &str = "http://example.com/e";
    let one = |text: &str, namespaces: &DeclaredNamespaces| FunctionDeclaration {
        output: DeclaredSource::new(text, namespaces),
        ..declare("one", &["n"], &[], "")
    };
    let on_document = |library: &DeclaredFunctions| {
        let queries = Queries::default();
        let query = queries
            .one_with_context(
                "f:one(/)",
                |documents, item| Ok(item.string_value(documents.xot())?),
                context(library),
            )
            .unwrap();
        let mut documents = Documents::new();
        let doc = documents
            .add_string_without_uri(&format!("<root xmlns='{E}'><a/></root>"))
            .unwrap();
        query.execute(&mut documents, doc).unwrap()
    };
    // the empty prefix is the default namespace for element names
    let elements = DeclaredNamespaces::new([("", E)]);
    let count = "count($n/root/a)";
    assert_eq!(on_document(&library([one(count, &elements)])), "1");
    assert_eq!(on_document(&library([one(count, &plain())])), "0");
    // ... and not for type names: an unprefixed type name is in no
    // namespace
    let schema = DeclaredNamespaces::new([("", "http://www.w3.org/2001/XMLSchema")]);
    let error = compile_error(
        &library([one("$n instance of integer", &schema)]),
        "f:one(1)",
    );
    assert_eq!(error.error, ErrorValue::XPST0051);
    // the default function namespace is `fn`'s
    assert_eq!(
        eval(&library([one("count(($n, $n))", &plain())]), "f:one(1)").unwrap(),
        "2"
    );
    // another one: an unprefixed name is a function of that namespace, and
    // no longer one of `fn`'s
    let functions = DeclaredNamespaces::with_default_function_namespace([], NS);
    let library_ = library([
        one("double($n)", &functions),
        declare("double", &["x"], &[], "$x * 2"),
    ]);
    assert_eq!(eval(&library_, "f:one(2)").unwrap(), "4");
    let error = compile_error(&library([one("count($n)", &functions)]), "f:one(1)");
    assert_eq!(error.error, ErrorValue::XPST0017);
    // an empty one is `fn`'s, as it is for `StaticContextBuilder`
    let empty = DeclaredNamespaces::with_default_function_namespace([], "");
    assert_eq!(
        eval(&library([one("count(($n, $n))", &empty)]), "f:one(1)").unwrap(),
        "2"
    );
    // a text that binds no prefix still knows `xs`
    let none = DeclaredNamespaces::new([]);
    assert_eq!(
        eval(&library([one("xs:integer('3') + $n", &none)]), "f:one(1)").unwrap(),
        "4"
    );
}

mod extension {
    use ibig::IBig;
    use xee_xpath_macros::xpath_fn;

    #[xpath_fn("Q{http://example.com/declared}host($a as xs:integer) as xs:integer")]
    pub(super) fn host(a: IBig) -> IBig {
        a + 100
    }

    #[xpath_fn("Q{http://example.com/declared}other($a as xs:integer) as xs:integer")]
    pub(super) fn other(a: IBig) -> IBig {
        a + 200
    }
}

#[test]
fn a_function_with_the_name_and_arity_of_an_extension_function_is_refused() {
    use xee_interpreter::wrap_xpath_fn;

    // No one function carries this refusal: the library is the same under
    // a static context without the extension. The static context is
    // refused, with the function's name and arity.
    let build = |declarations: Vec<FunctionDeclaration>| {
        let mut builder = StaticContextBuilder::default();
        builder.add_namespace("f", NS);
        builder.add_function(wrap_xpath_fn!(extension::host));
        builder.add_function(wrap_xpath_fn!(extension::other));
        builder.declared_functions(library(declarations));
        builder.build()
    };
    let conflict = |declarations: Vec<FunctionDeclaration>| match build(declarations) {
        Err(ErrorValue::DeclaredFunctionConflict(conflict)) => (
            conflict.name.local_name().to_string(),
            conflict.name.namespace().to_string(),
            conflict.arity,
        ),
        other => panic!("not refused: {:?}", other.map(|_| ())),
    };
    assert_eq!(
        conflict(vec![
            declare("fine", &[], &[], "1"),
            declare("host", &["x"], &[], "$x")
        ]),
        ("host".to_string(), NS.to_string(), 1)
    );
    // the text of the error says which function, for a host that logs it
    let error = build(vec![declare("host", &["x"], &[], "$x")])
        .err()
        .unwrap();
    assert_eq!(
        error.message(),
        format!(
            "declared function Q{{{NS}}}host#1 has the name and arity of a registered \
             extension function"
        )
    );
    assert_eq!(
        Error::from(error).to_string(),
        format!(
            "DeclaredFunctionConflict declared function Q{{{NS}}}host#1 has the name and \
             arity of a registered extension function"
        )
    );
    // A function that is refused on its own account (its text does not
    // parse, or it has a twin) is in conflict all the same, whichever of
    // the library and the extension the builder was given first.
    for declarations in [
        vec![declare("host", &["x"], &[], "1 +")],
        vec![
            declare("host", &["x"], &[], "1"),
            declare("host", &["y"], &[], "2"),
        ],
    ] {
        for library_first in [true, false] {
            let library = library(declarations.clone());
            let mut builder = StaticContextBuilder::default();
            if library_first {
                builder.declared_functions(library);
                builder.add_function(wrap_xpath_fn!(extension::host));
            } else {
                builder.add_function(wrap_xpath_fn!(extension::host));
                builder.declared_functions(library);
            }
            assert!(
                matches!(
                    builder.build(),
                    Err(ErrorValue::DeclaredFunctionConflict(conflict)) if conflict.arity == 1
                ),
                "library first: {library_first}"
            );
        }
    }
    // of two, the one declared first, every time
    for _ in 0..20 {
        assert_eq!(
            conflict(vec![
                declare("other", &["x"], &[], "$x"),
                declare("host", &["x"], &[], "$x")
            ]),
            ("other".to_string(), NS.to_string(), 1)
        );
    }
    // another arity is another function, and a body may call the extension
    let static_context = build(vec![declare(
        "host",
        &["x", "y"],
        &[],
        "f:host($x) + f:other($y)",
    )])
    .unwrap();
    let queries = Queries::default();
    let query = queries
        .one_with_context(
            "f:host(1, 2)",
            |documents, item| Ok(item.string_value(documents.xot())?),
            static_context,
        )
        .unwrap();
    let mut documents = Documents::new();
    assert_eq!(
        query.execute_build_context(&mut documents, |_| ()).unwrap(),
        "303"
    );
}

// --- a function item and the program that made it

// A function item is a place among the functions of the program that made
// it, and is valid there only: handed to another program, it stands for
// whatever that program has at the place. This pins what `fn:function-name`
// answers for an anonymous inline function's item asked in another
// program. The right answer is the empty sequence in both cases; the
// second is the hazard, a known wrong answer.
#[test]
fn the_name_of_a_function_item_asked_in_another_program() {
    let library = library([declare("one", &[], &[], "1")]);
    let queries = Queries::default();
    let mut documents = Documents::new();
    let mut item_at = |xpath: &str| {
        let maker = queries
            .sequence_with_context(xpath, context(&library))
            .unwrap();
        maker.execute_build_context(&mut documents, |_| ()).unwrap()
    };
    // three inline functions: the item is at the third place
    let third = item_at("(function() { 1 }, function() { 2 }, function() { 3 })[3]");
    // one inline function: the item is at the first place
    let first = item_at("function() { 1 }");
    let mut builder = StaticContextBuilder::default();
    builder.add_namespace("f", NS);
    builder.variable_names([variable("g")]);
    builder.declared_functions(library.clone());
    // this program has two functions: `f:one`, at the first place, and
    // its own
    let asker = queries
        .many_with_context(
            "(function-name($g) ! local-name-from-QName(.), f:one())",
            |documents, item| Ok(item.string_value(documents.xot())?),
            builder.build().unwrap(),
        )
        .unwrap();
    let mut documents = Documents::new();
    let mut asked = |item: &xee_xpath::Sequence| {
        asker
            .execute_build_context(&mut documents, |builder| {
                builder.variables([(variable("g"), item.clone())].into_iter().collect());
            })
            .unwrap()
            .join(" ")
    };
    // A place this program does not have: no name, and no panic, where
    // nothing is looked up at such a place.
    assert_eq!(asked(&third), "1");
    // A place this program has: the name of the declared function that
    // is there, of which the item is not one.
    assert_eq!(asked(&first), "one 1");
}

// --- the limit on a program's functions

// A program has 65,536 places for functions and the calling expression
// takes one, so it holds at most 65,535 declared functions. The limit is
// tested where it is checked, in `xee-xpath-compiler`
// (`the_limit_on_declared_functions_is_met_as_they_are_reached`, with a
// small limit in place of the real one) and in `xee-ir`
// (`a_program_holds_65535_declared_functions_and_no_more`, on functions
// that are not parsed). This is the same through the public API, on three
// libraries of that many functions, each calling the next, and is not part
// of an ordinary test run for the tens of seconds it takes:
//
//   cargo test -p xee-xpath --test declared_functions -- --ignored more_declared_functions
#[test]
#[ignore = "builds three libraries of some 65,536 functions"]
fn an_expression_that_reaches_more_declared_functions_than_a_program_holds_is_refused() {
    // `count` functions, each calling the next; the last is `last`
    let chain = |count: usize, last: &str| {
        library((0..count).map(|index| {
            let output = if index + 1 == count {
                last.to_string()
            } else {
                format!("f:g{}()", index + 1)
            };
            declare(&format!("g{index}"), &[], &[], &output)
        }))
    };
    assert_eq!(eval(&chain(65_535, "1"), "count(f:g0#0)").unwrap(), "1");
    let error = compile_error(&chain(65_536, "1"), "f:g0()");
    // at no position of the calling expression, and in no one function
    assert_eq!(
        (error.error, error.span, error.origin),
        (ErrorValue::XPDY0130, None, None)
    );
    // The limit is met as the functions are reached, before those past it
    // are looked at: the last function of this chain does not parse, and
    // the compile is refused for the limit, not for that function.
    let error = compile_error(&chain(65_537, "1 +"), "f:g0()");
    assert_eq!(
        (error.error, error.span, error.origin),
        (ErrorValue::XPDY0130, None, None)
    );
}

// --- the call depth limit

// The interpreter holds at most 64 calls in progress, the calling
// expression among them: a function that calls itself to depth 62 has 64,
// and one level more is refused. A declared function takes one of them per
// call, as an inline function does, and has no other limit.
fn assert_depth_limit(library: &DeclaredFunctions, call: fn(usize) -> String, function: &str) {
    assert!(eval(library, &call(62)).is_ok(), "depth 62 evaluates");
    let error = eval(library, &call(63)).unwrap_err();
    assert_eq!(error.error, ErrorValue::CallDepthExceeded);
    assert_eq!(error.span, None);
    assert_eq!(
        error.origin.as_ref().unwrap().function.local_name(),
        function
    );
    let message = error.to_string();
    assert!(
        message.starts_with("CallDepthExceeded Call depth limit exceeded. (in declared function"),
        "{message}"
    );
}

#[test]
fn a_function_that_calls_itself_too_deep_is_refused() {
    let library = library([
        declare(
            "down",
            &["n"],
            &[],
            "if ($n le 0) then 0 else f:down($n - 1)",
        ),
        declare("forever", &["n"], &[], "f:forever($n + 1)"),
    ]);
    assert_depth_limit(&library, |depth| format!("f:down({depth})"), "down");
    // far past the limit, and a recursion that does not end: refused the
    // same way
    for call in ["f:down(1000000)", "f:forever(0)"] {
        let error = eval(&library, call).unwrap_err();
        assert_eq!(error.error, ErrorValue::CallDepthExceeded, "for `{call}`");
    }
}

#[test]
fn two_functions_that_call_each_other_too_deep_are_refused() {
    let library = even_and_odd();
    // the deepest call is `f:odd` when the depth is odd
    assert_depth_limit(&library, |depth| format!("f:even({depth})"), "even");
}

// `fn:fold-left` calls the function item on the native stack and takes no
// frame itself, so this recursion is as deep on the native stack as the
// frames allow: in a debug build it takes about 1.8 MiB of the 2 MiB a
// test thread has. A larger frame anywhere on that path overflows here
// before the frame limit is met.
#[test]
fn a_function_that_passes_itself_to_fold_left_too_deep_is_refused() {
    let library = library([declare(
        "fold",
        &["acc", "n"],
        &[],
        "if ($n le 0) then $acc else fold-left($n - 1, $acc + 1, f:fold#2)",
    )]);
    assert_eq!(eval(&library, "f:fold(0, 5)").unwrap(), "5");
    assert_depth_limit(&library, |depth| format!("f:fold(0, {depth})"), "fold");
}
