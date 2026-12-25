# TODO

Open xee work that is known and not scheduled. This list is a stopgap:
whether xee needs a register like `xbrlstd-rs`'s technical debt is not
decided. Each item says what is wrong, how it was measured, and what a fix
would take; an item leaves the list with the change that settles it.

## Decide: a slice for intermediate values held to the end of their `let` chain

The lowering binds every subexpression to a local of the expression's
`let` chain (the IR is in administrative normal form), and a local holds
its value until that chain ends. An expression's memory is therefore the
sum of its intermediate values, not the largest of them:
`count($c ! .) + count($c ! .) + …`, 4,000 terms over 4,000 nodes (80 KB
of source), holds 403 MB (release, measured 2026-10-05). Comma sequences
and `union`, `intersect` and `except` chains no longer pay it, as each item
or operand is an expression of its own whose bindings end with it; every
other expression does. A general fix releases a local after its last use:
a liveness pass in the bytecode compiler, or bindings scoped to their uses
in the lowering.

## Decide: a slice for string-concatenation chains

`a || b || c …` is lowered as a left fold of two-operand `Concat` steps,
each held in a local (the item above), so the chain holds every
intermediate string: 20,000 terms (160 KB) take 516 MB, quadratic in its
length (release, measured 2026-10-05). Concatenation is associative, so
the chain could be one expression of all its operands, joined as a comma
sequence's items are (`compile_joined`) or concatenated at once.

## Upgrade: fourteen breaking dependency majors

xee's dependencies have fourteen breaking majors outstanding. Thirteen were found by
`xbrlstd-rs`'s 2026-09 upgrade round in its survey of this fork
(`cargo update --dry-run --verbose` on `main` at `61e4fb9b`, 2026-10-02;
`docs/archive/plan-upgrade-2026-09.md` there, *Survey of the xee fork*;
`base64`, a fourteenth then, has since moved) and deferred there, since a round fits between two Rust
releases; `rstest` 0.16 → 0.27, a dev-dependency of `xot`, came with making
`xot` a workspace member. Nine reach `xbrlstd-rs`'s build: `icu` 1.5 → 2 with
`icu_provider_adapters`, `syn` 2 → 3, `logos` 0.15 → 0.16, `itertools`
0.14 → 0.15, `strum` 0.27 → 0.28, `num-derive` 0.4 → 0.5, and `rand` 0.8 →
0.10 with `rand_xoshiro` 0.6 → 0.8; five are xee's alone: `ariadne`,
`rustyline`, `crossterm`, `ron` and `rstest`. A fix is one major per change: the
whole changelog span read, the per-test verdicts of both conformance
suites compared before and after, and, for the nine, the `xbrlstd-rs` rev
bump that takes them, with its own gate.

## Fix: the test runner's `any-of` stops at the first value alternative

`AssertAnyOf::assert_error` (`xee-testrunner/src/testcase/assert.rs`)
judges an expression that does not compile. It returns a failure at the
first alternative that is not an `error`, so an `error` listed after a
value is never tried. MapConstructor-025 allows XPST0003 as its second
alternative, which is what xee answers, and is in the filter as failing
(read and run 2026-12-25). A fix goes on to the next alternative. Tried
in a scratch copy the same day, six tests of the XPath suite then pass
and leave the filter (MapConstructor-025, K-FunctionCallExpr-18 to -21,
K2-NameTest-84), and no other verdict moves in either suite.

## Fix: a stylesheet of version 1.0 runs under the 3.0 rules

Xee does not support XSLT 1.0 behaviour, which is optional (XSLT 3.0
section 3.9), and a processor that does not is to raise XTDE0160 where a
stylesheet asks for it. Xee evaluates it under the 3.0 rules instead:
`a=1` of an element `A` is FORG0001, where 1.0 behaviour gives false
(expression-4302, run 2026-12-25).
