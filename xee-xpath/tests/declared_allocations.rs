// The cost of declared functions (`xee_xpath::declared`), measured as the
// bytes allocated on the thread that builds a library, checks it and
// compiles an expression that calls into it, at size n, 2n and 4n. Linear
// work doubles the increase; work that goes over everything before it at
// each step or each function quadruples it. The count does not depend on
// machine load. The bytes a unit differ by a few percent between a debug
// and a release build; the ratios agree to three decimals. It is a count
// of memory, not of time:
// the bytecode compiler's scope lookups scan, so compiling a function
// whose steps each read an early name takes time that grows faster than
// its steps, and nothing here measures that.
//
// The counting allocator (`counting/mod.rs`) is this test binary's global
// allocator, and the count is per thread, so tests running in parallel do
// not disturb it.

mod counting;

use counting::{bytes, Measure};
use xee_xpath::context::{StaticContext, StaticContextBuilder, XPathDialect};
use xee_xpath::declared::{
    check_declared_functions, DeclaredFunctions, DeclaredNamespaces, DeclaredParam, DeclaredSource,
    DeclaredStep, FunctionDeclaration, Name,
};
use xee_xpath::Queries;
use xot::xmlname::NameStrInfo;

const NS: &str = "http://example.com/declared";

fn variable(local: String) -> Name {
    Name::new(local, String::new(), String::new())
}

fn static_context(library: &DeclaredFunctions) -> StaticContext {
    let mut builder = StaticContextBuilder::default();
    builder.add_namespace("f", NS);
    builder.declared_functions(library.clone());
    builder.build().unwrap()
}

// What a host does with a library: the functions, and an expression that
// calls into them.
type Workload = (Vec<FunctionDeclaration>, String);

// Builds the library of `make(size)`, asks whether each function compiles,
// and compiles the expression: all of what a host does with a library.
fn work(make: fn(usize) -> Workload, size: usize) {
    let (declarations, call) = make(size);
    let library = DeclaredFunctions::build(declarations, XPathDialect::Standard);
    let checks = check_declared_functions(static_context(&library));
    assert!(checks.iter().all(|check| check.result.is_ok()));
    let compiled = Queries::default().sequence_with_context(&call, static_context(&library));
    assert!(compiled.is_ok(), "the caller compiles at size {size}");
}

// Linear work doubles the increase from one size to the next, exactly, as
// the count is of bytes and every table and list doubles with the size.
// Work that goes over everything before it at each step or each function
// adds a term that quadruples: one machine word per earlier step or
// function is enough to pass the bound at these sizes. (The shapes here
// measure between 1.997 and 2.001.)
const BOUND: f64 = 2.02;

fn assert_linear(what: &'static str, n: usize, make: fn(usize) -> Workload) {
    let counts = std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || {
            // pays for whatever is initialized on first use
            work(make, 1);
            [n, 2 * n, 4 * n].map(|size| bytes(Measure::Allocated, || work(make, size)))
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(
        counts[0] < counts[1] && counts[1] < counts[2],
        "{what}: bytes allocated do not grow with the size: {counts:?}"
    );
    let ratio = (counts[2] - counts[1]) as f64 / (counts[1] - counts[0]) as f64;
    eprintln!(
        "{what}: ratio {ratio:.4}, {} bytes a unit",
        (counts[1] - counts[0]) / n as u64
    );
    assert!(
        ratio < BOUND,
        "{what}: bytes allocated grew {ratio:.4} times as fast when the size doubled"
    );
}

// `f:f<index>(<params>)` with the given steps and output.
fn function_of(
    index: usize,
    params: Vec<String>,
    steps: Vec<(String, String)>,
    output: String,
) -> FunctionDeclaration {
    let namespaces = DeclaredNamespaces::new([("f", NS)]);
    FunctionDeclaration {
        name: Name::new(format!("f{index}"), NS.to_string(), String::new()),
        params: params
            .into_iter()
            .map(|name| DeclaredParam {
                name: variable(name),
                type_: None,
            })
            .collect(),
        return_type: None,
        steps: steps
            .into_iter()
            .map(|(name, text)| DeclaredStep {
                name: variable(name),
                expression: DeclaredSource::new(text, &namespaces),
            })
            .collect(),
        output: DeclaredSource::new(output, &namespaces),
    }
}

// `f:f<index>($n)` with the given steps and output.
fn function(index: usize, steps: Vec<(String, String)>, output: String) -> FunctionDeclaration {
    function_of(index, vec!["n".to_string()], steps, output)
}

const CALL: &str = "f:f0(1)";

// One function of n steps, each reading the step before it: every step is
// parsed and lowered with all the steps before it in scope.
#[test]
fn steps_of_one_function() {
    assert_linear("steps of one function", 200, |n| {
        let steps = (0..n)
            .map(|i| {
                let previous = if i == 0 {
                    "$n".to_string()
                } else {
                    format!("$s{}", i - 1)
                };
                (format!("s{i}"), format!("{previous} + 1"))
            })
            .collect();
        (
            vec![function(0, steps, format!("$s{}", n - 1))],
            CALL.to_string(),
        )
    });
}

// n steps of one name, each reading the one before and hiding it.
#[test]
fn steps_that_each_hide_the_one_before() {
    assert_linear("steps that each hide the one before", 200, |n| {
        let steps = (0..n)
            .map(|_| ("n".to_string(), "$n + 1".to_string()))
            .collect();
        (vec![function(0, steps, "$n".to_string())], CALL.to_string())
    });
}

// n steps that each bind a name inside, and read the parameter: `name`
// gives the name step i binds.
fn steps_binding_inside(n: usize, name: fn(usize) -> String) -> Workload {
    let steps = (0..n)
        .map(|i| {
            let v = name(i);
            (
                format!("s{i}"),
                format!("for ${v} in (1, 2) return ${v} + $n"),
            )
        })
        .collect();
    (vec![function(0, steps, "$n".to_string())], CALL.to_string())
}

// What a step binds inside is renamed, lowered and compiled with the
// step, at the same cost whatever number of steps came before.
#[test]
fn steps_that_bind_a_name_inside() {
    assert_linear("steps that bind a name inside", 200, |n| {
        steps_binding_inside(n, |i| format!("v{i:04}"))
    });
}

// A name bound inside a step is dropped where the step ends: steps that
// each bind a name of their own cost what steps that all bind the same
// name do. Were the names kept, the first would hold one entry a step and
// the second one entry in all. (The names are of one length and made the
// same way, so that the two differ in nothing else.)
#[test]
fn names_bound_inside_the_steps_are_not_kept() {
    const STEPS: usize = 800;
    let allocated = |make: fn(usize) -> Workload| {
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(move || {
                work(make, 1);
                bytes(Measure::Allocated, || work(make, STEPS))
            })
            .unwrap()
            .join()
            .unwrap()
    };
    let own = allocated(|n| steps_binding_inside(n, |i| format!("v{i:04}")));
    let same = allocated(|n| steps_binding_inside(n, |_| format!("v{:04}", 0)));
    eprintln!("names bound inside: {own} bytes for names of their own, {same} for one name");
    assert_eq!(own, same);
}

// One step that reads the parameter n times.
#[test]
fn one_step_with_many_reads() {
    assert_linear("one step with many reads", 200, |n| {
        let reads = vec!["$n"; n].join(", ");
        let steps = vec![("a".to_string(), format!("({reads})"))];
        (vec![function(0, steps, "$a".to_string())], CALL.to_string())
    });
}

// One function of n parameters, each read by a step of its own: n is at
// most 255, the most a call passes.
#[test]
fn parameters_of_one_function() {
    assert_linear("parameters of one function", 60, |n| {
        let params = (0..n).map(|i| format!("p{i}")).collect();
        let steps = (0..n)
            .map(|i| (format!("s{i}"), format!("$p{i}")))
            .collect();
        let arguments = vec!["1"; n].join(", ");
        (
            vec![function_of(0, params, steps, "1".to_string())],
            format!("f:f0({arguments})"),
        )
    });
}

// n functions, each calling the next: the caller's program holds all of
// them, each reached from the one before.
#[test]
fn a_chain_of_functions() {
    assert_linear("a chain of functions", 200, |n| {
        let functions = (0..n)
            .map(|i| {
                let output = if i + 1 == n {
                    "$n".to_string()
                } else {
                    format!("f:f{}($n) + 1", i + 1)
                };
                function(i, vec![("a".to_string(), "$n".to_string())], output)
            })
            .collect();
        (functions, CALL.to_string())
    });
}

// n functions that each call the first: every function is reached from
// many places and lowered once.
#[test]
fn functions_that_call_one_function() {
    assert_linear("functions that call one function", 200, |n| {
        let functions = (0..n)
            .map(|i| {
                let next = if i + 1 == n { 0 } else { i + 1 };
                let output = format!("if ($n gt 0) then f:f0($n - 1) + f:f{next}($n - 1) else 0");
                function(i, Vec::new(), output)
            })
            .collect();
        (functions, CALL.to_string())
    });
}

// One function, called n times by the calling expression: it takes one
// place in the program.
#[test]
fn calls_of_one_function() {
    assert_linear("calls of one function", 200, |n| {
        let calls = vec![CALL; n].join(", ");
        (
            vec![function(0, Vec::new(), "$n".to_string())],
            format!("({calls})"),
        )
    });
}

// n functions, each called by the calling expression: the program reaches
// every one of them from its own text.
#[test]
fn functions_one_expression_calls() {
    assert_linear("functions one expression calls", 200, |n| {
        let functions = (0..n)
            .map(|i| function(i, Vec::new(), "$n".to_string()))
            .collect();
        let calls = (0..n)
            .map(|i| format!("f:f{i}(1)"))
            .collect::<Vec<_>>()
            .join(", ");
        (functions, format!("({calls})"))
    });
}

// A function that does not compile fails every function that reaches it,
// and the check reports its error for each of them, with its name. That
// error is shared: what the callers add does not depend on the length of
// the name. `f:f0`, of a long or a short name, does not parse; `f:mid`
// calls it; n functions call `f:mid`, and none of them names `f:f0`.
#[test]
fn the_callers_of_a_failing_function_share_its_error() {
    const CALLERS: usize = 256;
    const LONG: usize = 2048;
    fn check(callers: usize, name_length: usize) {
        let namespaces = DeclaredNamespaces::new([("f", NS)]);
        let failing = "x".repeat(name_length);
        let declare = |name: String, output: String| FunctionDeclaration {
            name: Name::new(name, NS.to_string(), String::new()),
            params: Vec::new(),
            return_type: None,
            steps: Vec::new(),
            output: DeclaredSource::new(output, &namespaces),
        };
        let mut declarations = vec![
            declare(failing.clone(), "1 +".to_string()),
            declare("mid".to_string(), format!("f:{failing}()")),
        ];
        declarations.extend((0..callers).map(|i| declare(format!("c{i}"), "f:mid()".to_string())));
        let library = DeclaredFunctions::build(declarations, XPathDialect::Standard);
        let checks = check_declared_functions(static_context(&library));
        assert_eq!(checks.len(), callers + 2);
        for check in &checks {
            let error = check.result.as_ref().unwrap_err();
            let origin = error.origin.as_ref().unwrap();
            // read in place: the test allocates nothing a caller
            assert_eq!(origin.function.local_name().len(), name_length);
        }
    }
    let counts = std::thread::Builder::new()
        .spawn(|| {
            check(1, 1);
            [
                (CALLERS, 1),
                (CALLERS, LONG),
                (2 * CALLERS, 1),
                (2 * CALLERS, LONG),
            ]
            .map(|(callers, length)| bytes(Measure::Allocated, || check(callers, length)))
        })
        .unwrap()
        .join()
        .unwrap();
    let [short, long, short_twice, long_twice] = counts.map(|count| count as i64);
    // what the long name costs, with n callers and with twice as many
    let cost = long - short;
    let cost_twice = long_twice - short_twice;
    eprintln!(
        "a name of {LONG} bytes: {cost} bytes more with {CALLERS} callers, {cost_twice} with \
         twice as many; in all {long} against {short}, ratio {:.4}",
        long as f64 / short as f64
    );
    assert!(cost > 0, "the name is held somewhere: {counts:?}");
    // One copy of the name a caller is 2,048 bytes for each of the 256
    // callers that the second pair has more.
    assert!(
        (cost_twice - cost).abs() < LONG as i64,
        "the callers of a failing function each pay for its name: {counts:?}"
    );
}
