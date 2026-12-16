//! `fn:round` and `fn:round-half-to-even` (F&O 3.1 4.4.4 and 4.4.5): the
//! multiple of ten to the power of minus the precision that is nearest
//! to the argument, for every numeric type and every `xs:integer`
//! precision. On a tie `fn:round` takes the multiple closest to positive
//! infinity and `fn:round-half-to-even` the one whose last digit is even.
//! An `xs:float` or an `xs:double` is rounded on its exact value, "cast
//! to xs:decimal using an implementation of xs:decimal that imposes no
//! limits on the number of digits", and cast back.
//!
//! The expected values, the specification's examples apart, were computed
//! in exact rational arithmetic, independently of Xee.

mod common;

use common::run;
use xee_xpath::{error::ErrorValue, Documents, Queries, Query};

fn holds(expr: &str) -> bool {
    let mut documents = Documents::new();
    let queries = Queries::default();
    let q = queries
        .one(expr, |_, item| Ok(item.try_into_value::<bool>()?))
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"));
    q.execute_build_context(&mut documents, |_| ())
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
}

fn string_of(expr: &str) -> String {
    let expr = format!("string({expr})");
    let mut documents = Documents::new();
    let queries = Queries::default();
    let q = queries
        .one(&expr, |_, item| Ok(item.try_into_value::<String>()?))
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"));
    q.execute_build_context(&mut documents, |_| ())
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
}

fn error_of(expr: &str) -> ErrorValue {
    run(expr).expect_err(expr).error
}

#[track_caller]
fn all_hold(exprs: &[&str]) {
    for expr in exprs {
        assert!(holds(expr), "{expr}");
    }
}

/// Each row for both functions: where a row is a tie, it is one on which
/// they agree.
#[track_caller]
fn both_hold(rows: &[(&str, &str)]) {
    for (call, expected) in rows {
        for function in ["round", "round-half-to-even"] {
            let expr = format!("{function}{call} eq {expected}");
            assert!(holds(&expr), "{expr}");
        }
    }
}

#[test]
fn test_the_examples_of_the_specification() {
    for (expr, text) in [
        ("round(2.5)", "3"),
        ("round(2.4999)", "2"),
        ("round(-2.5)", "-2"),
        ("round(1.125, 2)", "1.13"),
        ("round(8452, -2)", "8500"),
        ("round(3.1415e0, 2)", "3.14"),
        ("round-half-to-even(0.5)", "0"),
        ("round-half-to-even(1.5)", "2"),
        ("round-half-to-even(2.5)", "2"),
        ("round-half-to-even(3.567812e+3, 2)", "3567.81"),
        ("round-half-to-even(4.7564e-3, 2)", "0"),
        ("round-half-to-even(35612.25, -2)", "35600"),
    ] {
        assert_eq!(string_of(expr), text, "{expr}");
    }
    // The two notes: the value of the literal is under the tie.
    all_hold(&[
        "round(35.425e0, 2) eq 35.42e0",
        "round-half-to-even(xs:float('150.015'), 2) eq xs:float('150.01')",
    ]);
}

#[test]
fn test_the_type_of_the_argument_is_the_type_of_the_result() {
    all_hold(&[
        "round(15, -1) instance of xs:integer",
        "round(1.5, 0) instance of xs:decimal",
        "round(1.5e0, 0) instance of xs:double",
        "round(xs:float('1.5'), 0) instance of xs:float",
        "round-half-to-even(15, -1) instance of xs:integer",
        "round-half-to-even(1.5, 0) instance of xs:decimal",
        "round-half-to-even(1.5e0, 0) instance of xs:double",
        "round-half-to-even(xs:float('1.5'), 0) instance of xs:float",
        "empty(round((), 2))",
        "empty(round-half-to-even((), 2))",
    ]);
}

#[test]
fn test_an_integer_tie_goes_up_or_to_even() {
    all_hold(&[
        "round(5, -1) eq 10",
        "round(15, -1) eq 20",
        "round(25, -1) eq 30",
        "round(-5, -1) eq 0",
        "round(-15, -1) eq -10",
        "round(-25, -1) eq -20",
        "round-half-to-even(5, -1) eq 0",
        "round-half-to-even(15, -1) eq 20",
        "round-half-to-even(25, -1) eq 20",
        "round-half-to-even(-5, -1) eq 0",
        "round-half-to-even(-15, -1) eq -20",
        "round-half-to-even(-25, -1) eq -20",
        // A tie at ten digits.
        "round(15000000000, -10) eq 20000000000",
        "round(25000000000, -10) eq 30000000000",
        "round-half-to-even(15000000000, -10) eq 20000000000",
        "round-half-to-even(25000000000, -10) eq 20000000000",
    ]);
}

#[test]
fn test_an_integer_rounds_at_ten_digits_and_more() {
    both_hold(&[
        ("(1234567890123456, -9)", "1234568000000000"),
        ("(1234567890123456, -10)", "1234570000000000"),
        ("(1234567890123456, -15)", "1000000000000000"),
        ("(1234567890123456, -16)", "0"),
        ("(1234567890123456, -20)", "0"),
        ("(1234567890123456, -40)", "0"),
        ("(-1234567890123456, -9)", "-1234568000000000"),
        ("(-1234567890123456, -10)", "-1234570000000000"),
        ("(-1234567890123456, -15)", "-1000000000000000"),
        ("(-1234567890123456, -16)", "0"),
        // An integer of more than 128 bits.
        (
            "(123456789012345678901234567890123456789012345, -40)",
            "123460000000000000000000000000000000000000000",
        ),
        ("(1234567890123456, 0)", "1234567890123456"),
        ("(1234567890123456, 10)", "1234567890123456"),
    ]);
}

/// The precision is an `xs:integer`: one that no machine integer holds
/// rounds like any other, to the argument itself or to zero.
#[test]
fn test_a_precision_that_no_machine_integer_holds() {
    both_hold(&[
        ("(1234567890123456, 4294967296)", "1234567890123456"),
        ("(1234567890123456, -4294967296)", "0"),
        ("(1234567890123456, -18446744073709551616)", "0"),
        (
            "(1234567890123456, 340282366920938463463374607431768211456)",
            "1234567890123456",
        ),
        ("(3.567812, 4294967296)", "3.567812"),
        ("(3.567812, 18446744073709551616)", "3.567812"),
        ("(3.567812, -18446744073709551616)", "0"),
        ("(3.567812E+3, 4294967296)", "3.567812E+3"),
        ("(3.567812E+3, 18446744073709551616)", "3.567812E+3"),
        ("(3.567812E+3, -18446744073709551616)", "0"),
        ("(xs:float('3.5'), 18446744073709551616)", "3.5"),
        ("(xs:float('3.5'), -18446744073709551616)", "0"),
    ]);
}

#[test]
fn test_a_decimal_rounds_on_its_own_digits() {
    both_hold(&[
        // 28 fraction digits, a hair under and over a tie at the tens.
        ("(4.9999999999999999999999999995, -1)", "0"),
        ("(-4.9999999999999999999999999995, -1)", "0"),
        ("(5.0000000000000000000000000005, -1)", "10"),
        ("(4.9999999999999999999999999995, 0)", "5"),
        (
            "(4.9999999999999999999999999995, 28)",
            "4.9999999999999999999999999995",
        ),
        (
            "(0.0000000000000000000000000001, 28)",
            "0.0000000000000000000000000001",
        ),
        (
            "(0.0000000000000000000000000001, 29)",
            "0.0000000000000000000000000001",
        ),
        ("(0.0000000000000000000000000001, 27)", "0"),
        // A precision of ten digits and more to the left of the point.
        ("(123456789012345678.5, -10)", "123456790000000000"),
        ("(123456789012345678.5, -17)", "100000000000000000"),
        ("(123456789012345678.5, -18)", "0"),
        ("(45000000000.0, -28)", "0"),
        ("(45000000000.0, -29)", "0"),
        ("(45000000000.0, -30)", "0"),
        // The largest coefficient: 96 bits.
        (
            "(7922816251426433759354395033.5, 0)",
            "7922816251426433759354395034",
        ),
        (
            "(7922816251426433759354395033.5, -1)",
            "7922816251426433759354395030",
        ),
        (
            "(7922816251426433759354395033.5, -28)",
            "10000000000000000000000000000",
        ),
        ("(7922816251426433759354395033.5, -29)", "0"),
        ("(79228162514264337593543950335.0, -30)", "0"),
    ]);
    all_hold(&[
        "round(45000000000.0, -10) eq 50000000000",
        "round-half-to-even(45000000000.0, -10) eq 40000000000",
        "round(-45000000000.0, -10) eq -40000000000",
        "round-half-to-even(-45000000000.0, -10) eq -40000000000",
        "round(12450.00, -2) eq 12500",
        "round-half-to-even(12450.00, -2) eq 12400",
        "round-half-to-even(12350.00, -2) eq 12400",
    ]);
    // The fraction digits that are left are the ones asked for.
    for (expr, text) in [
        ("round(1.125, 2)", "1.13"),
        ("round(1.10, 1)", "1.1"),
        ("round(-1.125, 2)", "-1.12"),
        ("round-half-to-even(1.125, 2)", "1.12"),
        ("round-half-to-even(1.135, 2)", "1.14"),
        ("round(1234.5678, -2)", "1200"),
    ] {
        assert_eq!(string_of(expr), text, "{expr}");
    }
}

/// F&O 3.1 4.2: an `xs:decimal` result that does not fit is `FOAR0002`.
#[test]
fn test_a_decimal_result_that_does_not_fit_is_an_overflow() {
    for expr in [
        "round(79228162514264337593543950335.0, -1)",
        "round(79228162514264337593543950335.0, -28)",
        "round(79228162514264337593543950335.0, -29)",
        "round-half-to-even(79228162514264337593543950335.0, -1)",
        "round-half-to-even(79228162514264337593543950335.0, -29)",
        "round(-79228162514264337593543950335.0, -29)",
    ] {
        assert_eq!(error_of(expr), ErrorValue::FOAR0002, "{expr}");
    }
    all_hold(&[
        "round(79228162514264337593543950335.0, 0) eq 79228162514264337593543950335",
        "round(79228162514264337593543950334.0, -1) eq 79228162514264337593543950330",
    ]);
}

#[test]
fn test_a_double_rounds_on_its_exact_value() {
    both_hold(&[
        // 2.675e0 is 2.67499999999999982236431605997495353221893310546875.
        ("(xs:double('2.675'), 2)", "xs:double('2.67')"),
        ("(xs:double('35.425'), 2)", "xs:double('35.42')"),
        ("(xs:double('3.1415'), 2)", "xs:double('3.14')"),
        ("(xs:double('3.1415'), 30)", "xs:double('3.1415')"),
        ("(xs:double('4.7564e-3'), 30)", "xs:double('0.0047564')"),
        ("(xs:double('-2.5'), 0)", "xs:double('-2')"),
        // No fraction is left from 2^52 on.
        (
            "(xs:double('4503599627370495.5'), 0)",
            "xs:double('4503599627370496')",
        ),
        (
            "(xs:double('4503599627370495.5'), 1)",
            "xs:double('4503599627370495.5')",
        ),
        (
            "(xs:double('4503599627370495.5'), 30)",
            "xs:double('4503599627370495.5')",
        ),
        ("(xs:double('1e30'), -10)", "xs:double('1e30')"),
        ("(xs:double('1e30'), 0)", "xs:double('1e30')"),
        ("(xs:double('1e30'), 10)", "xs:double('1e30')"),
        ("(xs:double('-1e30'), -29)", "xs:double('-1e30')"),
        ("(xs:double('45e100'), -100)", "xs:double('4.5e101')"),
        ("(xs:double('45e100'), -101)", "xs:double('5e101')"),
        ("(xs:double('1234567890123456'), -15)", "xs:double('1e15')"),
        (
            "(xs:double('1234567890123456'), -9)",
            "xs:double('1234568e9')",
        ),
    ]);
    all_hold(&[
        "round(xs:double('2.5'), 0) eq 3",
        "round-half-to-even(xs:double('2.5'), 0) eq 2",
        "round(xs:double('-2.5'), 0) eq -2",
        "round-half-to-even(xs:double('-3.5'), 0) eq -4",
        "round(xs:double('0.125'), 2) eq xs:double('0.13')",
        "round-half-to-even(xs:double('0.125'), 2) eq xs:double('0.12')",
        "round(xs:double('15e9'), -10) eq xs:double('2e10')",
        "round-half-to-even(xs:double('25e9'), -10) eq xs:double('2e10')",
        "round(xs:double('25e9'), -10) eq xs:double('3e10')",
        "round(xs:double('5e9'), -10) eq xs:double('1e10')",
        "round-half-to-even(xs:double('5e9'), -10) eq 0",
    ]);
}

#[test]
fn test_a_double_at_the_ends_of_its_range() {
    both_hold(&[
        // The largest double, to the nearest 1e308, is 2e308, and to the
        // nearest 1e307 1.8e308: neither is a double.
        (
            "(xs:double('1.7976931348623157e308'), -308)",
            "xs:double('INF')",
        ),
        (
            "(xs:double('-1.7976931348623157e308'), -308)",
            "xs:double('-INF')",
        ),
        ("(xs:double('1.7976931348623157e308'), -400)", "0"),
        (
            "(xs:double('1.7976931348623157e308'), -307)",
            "xs:double('INF')",
        ),
        (
            "(xs:double('1.7976931348623157e308'), 2)",
            "xs:double('1.7976931348623157e308')",
        ),
        // The smallest: 4.94...e-324, of 751 significant digits.
        ("(xs:double('5e-324'), 0)", "0"),
        ("(xs:double('5e-324'), 308)", "0"),
        ("(xs:double('5e-324'), 323)", "0"),
        ("(xs:double('5e-324'), 324)", "xs:double('5e-324')"),
        ("(xs:double('5e-324'), 330)", "xs:double('5e-324')"),
        ("(xs:double('5e-324'), 1074)", "xs:double('5e-324')"),
        ("(xs:double('5e-324'), 1075)", "xs:double('5e-324')"),
        (
            "(xs:double('2.2250738585072014e-308'), 308)",
            "xs:double('2e-308')",
        ),
        (
            "(xs:double('2.2250738585072014e-308'), 330)",
            "xs:double('2.2250738585072014e-308')",
        ),
        ("(xs:double('45e100'), -400)", "0"),
    ]);
    all_hold(&[
        "string(round(xs:double('NaN'), 2)) eq 'NaN'",
        "round(xs:double('INF'), -400) eq xs:double('INF')",
        "round(xs:double('-INF'), 400) eq xs:double('-INF')",
        // With digits to drop, were it a number: -400 for each sign.
        "round(xs:double('-INF'), -400) eq xs:double('-INF')",
        "round-half-to-even(xs:double('-INF'), -400) eq xs:double('-INF')",
        "round(xs:float('INF'), -400) eq xs:float('INF')",
        "round-half-to-even(xs:float('-INF'), -400) eq xs:float('-INF')",
        "string(round(xs:float('NaN'), -2)) eq 'NaN'",
        "string(round-half-to-even(xs:double('NaN'), -2)) eq 'NaN'",
        "round-half-to-even(xs:double('INF'), -400) eq xs:double('INF')",
        "round-half-to-even(xs:double('-INF'), 400) eq xs:double('-INF')",
    ]);
}

/// "If the resulting xs:decimal value is zero, then positive or negative
/// zero is returned according to the sign of" the argument.
#[test]
fn test_a_zero_result_has_the_sign_of_the_argument() {
    for function in ["round", "round-half-to-even"] {
        for (call, infinity) in [
            ("(xs:double('-0.4'), 0)", "-INF"),
            ("(xs:double('-0.4'), -1)", "-INF"),
            ("(xs:double('-0.4'), -18446744073709551616)", "-INF"),
            ("(xs:double('-2.5'), -1)", "-INF"),
            ("(xs:double('-2.5'), -15)", "-INF"),
            ("(xs:double('-5e-324'), 300)", "-INF"),
            ("(xs:double('-0'), 2)", "-INF"),
            ("(xs:double('0.4'), 0)", "INF"),
            ("(xs:double('2.5'), -15)", "INF"),
            ("(xs:double('0'), 2)", "INF"),
            ("(xs:float('-0.4'), 0)", "-INF"),
            ("(xs:float('-2.5'), -9)", "-INF"),
            ("(xs:float('-0'), -2)", "-INF"),
            ("(xs:float('0.4'), -9)", "INF"),
        ] {
            let expr = format!("1 div {function}{call} eq xs:double('{infinity}')");
            assert!(holds(&expr), "{expr}");
        }
    }
}

#[test]
fn test_a_float_rounds_on_its_exact_value() {
    both_hold(&[
        // xs:float('35.425') is 35.424999237060546875.
        ("(xs:float('35.425'), 2)", "xs:float('35.42')"),
        ("(xs:float('150.015'), 2)", "xs:float('150.01')"),
        ("(xs:float('-2.5'), 0)", "xs:float('-2')"),
        // 16777217 is no xs:float: the literal is 16777216.
        ("(xs:float('16777217'), 0)", "xs:float('16777216')"),
        ("(xs:float('16777217'), 2)", "xs:float('16777216')"),
        ("(xs:float('16777217'), -1)", "xs:float('16777220')"),
        ("(xs:float('3.4028235e38'), 9)", "xs:float('3.4028235e38')"),
        ("(xs:float('3.4028235e38'), -9)", "xs:float('3.4028235e38')"),
        ("(xs:float('3.4028235e38'), -38)", "xs:float('3e38')"),
        ("(xs:float('3.4028235e38'), -39)", "0"),
        // The largest float to the nearest 1e35 is 3.403e38: no float.
        ("(xs:float('3.4028235e38'), -35)", "xs:float('INF')"),
        ("(xs:float('-3.4028235e38'), -35)", "xs:float('-INF')"),
        // The float nearest to the decimal, not the float nearest to the
        // double nearest to it: 7.038531e-26 is closer to the midpoint of
        // two floats than a double can tell, so its double is that
        // midpoint, which goes to the other float.
        ("(xs:float('7.038531e-26'), 32)", "xs:float('7.038531e-26')"),
        ("(xs:float('1e-45'), 0)", "0"),
        ("(xs:float('1e-45'), 10)", "0"),
        ("(xs:float('1e-45'), 45)", "xs:float('1e-45')"),
        ("(xs:float('1e-45'), 60)", "xs:float('1e-45')"),
        ("(xs:float('123456.789'), 10)", "xs:float('123456.789')"),
        ("(xs:float('123456.789'), -10)", "0"),
    ]);
    all_hold(&[
        "round(xs:float('2.5'), 0) eq 3",
        "round-half-to-even(xs:float('2.5'), 0) eq 2",
        // 5e9 is a float, where 15e9 and 25e9 are not.
        "round(xs:float('5e9'), -10) eq xs:float('1e10')",
        "round-half-to-even(xs:float('5e9'), -10) eq 0",
        "round(xs:float('15e9'), -10) eq xs:float('2e10')",
        "round-half-to-even(xs:float('25e9'), -10) eq xs:float('2e10')",
        "xs:float('7.038531e-26') ne xs:float('7.0385313e-26')",
    ]);
}
