//! No date and no operation on one leaves the range `chrono` has: past it
//! `chrono` panics, and the value can be one a document gives. A date
//! within two days of either end is `err:FODT0001` (F&O 3.1 §9.2,
//! *Limits and precision*), and so is a result there.

mod common;

use common::run;
use xee_xpath::{error::ErrorValue, Documents, Queries, Query, Sequence};

/// The value of `expression`, or the error's code.
fn evaluate(expression: &str) -> Result<Sequence, ErrorValue> {
    run(expression).map_err(|e| e.error)
}

/// The last and the first day supported, two days inside `chrono`'s range.
const LAST: &str = "262142-12-29";
const FIRST: &str = "-262143-01-03";

#[test]
fn a_date_at_the_end_of_the_range_is_an_overflow() {
    for (inside, outside) in [
        (LAST, ["262142-12-30", "262142-12-31"]),
        (FIRST, ["-262143-01-02", "-262143-01-01"]),
    ] {
        for offset in ["", "Z", "+14:00", "-14:00"] {
            for (kind, time) in [
                ("date", ""),
                ("dateTime", "T00:00:00"),
                ("dateTime", "T23:59:59.999"),
            ] {
                let of = |day: &str| evaluate(&format!("xs:{kind}('{day}{time}{offset}')"));
                assert!(of(inside).is_ok(), "{inside}{time}{offset}");
                for day in outside {
                    assert_eq!(of(day), Err(ErrorValue::FODT0001), "{day}{time}{offset}");
                }
            }
        }
    }
}

#[test]
fn midnight_at_the_end_of_a_day_is_in_the_next_one() {
    for kind in ["dateTime", "dateTimeStamp"] {
        assert!(evaluate(&format!("xs:{kind}('262142-12-28T24:00:00Z')")).is_ok());
        for day in [LAST, "262142-12-31"] {
            assert_eq!(
                evaluate(&format!("xs:{kind}('{day}T24:00:00Z')")),
                Err(ErrorValue::FODT0001),
                "{kind} {day}"
            );
        }
    }
}

/// The range is of the date itself: an offset does not narrow it.
#[test]
fn a_date_at_either_end_plus_nothing_is_itself() {
    for day in [LAST, FIRST] {
        for offset in ["", "Z", "+14:00", "-14:00"] {
            for sign in ["+", "-"] {
                let date = format!("xs:date('{day}{offset}')");
                let same = format!("{date} {sign} xs:dayTimeDuration('PT0S') eq {date}");
                let same = evaluate(&same).expect(&same);
                assert!(same.effective_boolean_value().unwrap(), "{date} {sign}");
            }
        }
    }
}

#[test]
fn midnight_before_the_first_day_is_in_it() {
    for kind in ["dateTime", "dateTimeStamp"] {
        let midnight =
            format!("xs:{kind}('-262143-01-02T24:00:00Z') eq xs:{kind}('{FIRST}T00:00:00Z')");
        let same = evaluate(&midnight).expect(&midnight);
        assert!(same.effective_boolean_value().unwrap(), "{midnight}");
    }
}

/// The fields of a stamp are of its own offset, not of UTC.
#[test]
fn a_stamp_is_read_in_its_offset() {
    let east = "xs:dateTimeStamp('2025-01-01T02:00:00+05:00')";
    let west = "xs:dateTimeStamp(xs:dateTime('2024-12-31T16:00:00-05:00'))";
    for same in [
        format!("string({east}) eq '2025-01-01T02:00:00+05:00'"),
        format!("string({west}) eq '2024-12-31T16:00:00-05:00'"),
        format!("{east} eq xs:dateTimeStamp('2024-12-31T21:00:00Z')"),
        format!("{east} eq {west}"),
        format!("{east} eq xs:dateTime('2024-12-31T21:00:00Z')"),
        format!("xs:date({east}) eq xs:date('2025-01-01+05:00')"),
        format!("xs:date({west}) eq xs:date('2024-12-31-05:00')"),
        format!("hours-from-dateTime({east}) eq 2"),
        format!("map:contains(map {{ {east}: 1 }}, xs:dateTime('2024-12-31T21:00:00Z'))"),
    ] {
        let value = evaluate(&same).expect(&same);
        assert!(value.effective_boolean_value().unwrap(), "{same}");
    }
}

/// The UTC date of a stamp counts, and it is not the written one.
#[test]
fn a_stamp_is_in_range_by_its_utc_date() {
    for (stamp, inside) in [
        (format!("{LAST}T23:59:59+14:00"), true),
        (format!("{LAST}T23:59:59-14:00"), false),
        (format!("{FIRST}T00:00:00-14:00"), true),
        (format!("{FIRST}T00:00:00+14:00"), false),
    ] {
        for read in [
            format!("xs:dateTimeStamp('{stamp}')"),
            format!("xs:dateTimeStamp(xs:dateTime('{stamp}'))"),
        ] {
            assert_eq!(evaluate(&read).is_ok(), inside, "{read}");
        }
    }
}

#[test]
fn the_lowest_duration_is_a_product() {
    let half = "xs:yearMonthDuration('P1M') * -4611686018427387904";
    let same = format!("({half}) * 2 eq ({half}) + ({half})");
    let value = evaluate(&same).expect(&same);
    assert!(value.effective_boolean_value().unwrap());
}

/// A stamp that is read is one the operations take, by its UTC date and by
/// its local one.
#[test]
fn a_stamp_that_is_read_is_an_operand() {
    for (day, offset) in [
        (LAST, "+14:00"),
        (LAST, "-14:00"),
        (FIRST, "+14:00"),
        (FIRST, "-14:00"),
    ] {
        for time in ["00:00:00", "12:00:00", "23:59:59"] {
            let stamp = format!("xs:dateTimeStamp('{day}T{time}{offset}')");
            let read = evaluate(&stamp);
            let cast = format!("xs:dateTimeStamp(xs:dateTime('{day}T{time}{offset}'))");
            assert_eq!(evaluate(&cast).is_ok(), read.is_ok(), "{cast}");
            for used in [
                format!("xs:dateTime({stamp})"),
                format!("{stamp} eq xs:dateTime('2025-01-01T00:00:00Z')"),
                format!("{stamp} + xs:yearMonthDuration('P0M')"),
            ] {
                assert_eq!(evaluate(&used).is_ok(), read.is_ok(), "{used}");
            }
        }
    }
}

/// A stamp that was computed is itself an operand.
#[test]
fn a_computed_stamp_is_inside_the_range() {
    for (day, offset, sign) in [
        (LAST, "+14:00", "+"),
        (LAST, "-14:00", "+"),
        (FIRST, "+14:00", "-"),
        (FIRST, "-14:00", "-"),
    ] {
        for duration in [
            "dayTimeDuration('P2D')",
            "dayTimeDuration('PT20H')",
            "yearMonthDuration('P1M')",
        ] {
            let stamp =
                format!("(xs:dateTimeStamp('{day}T12:00:00{offset}') {sign} xs:{duration})");
            for expression in [
                format!("xs:dateTime({stamp})"),
                format!("{stamp} eq xs:dateTime('2025-01-01T00:00:00Z')"),
                format!("map {{ {stamp}: 1 }}"),
                format!("string({stamp})"),
            ] {
                assert_eq!(
                    evaluate(&expression),
                    Err(ErrorValue::FODT0001),
                    "{expression}"
                );
            }
        }
    }
}

/// Each operation gives a value or an error at both ends of the range, for
/// every pair of offsets, and none panics.
#[test]
fn no_operation_at_the_end_of_the_range_panics() {
    let mut values = 0;
    for day in [LAST, FIRST] {
        for a in ["", "Z", "+14:00", "-14:00"] {
            for time in ["T00:00:00", "T23:59:59.9999"] {
                let date = format!("xs:date('{day}{a}')");
                let date_time = format!("xs:dateTime('{day}{time}{a}')");
                let mut of = vec![(date, "date"), (date_time, "dateTime")];
                if !a.is_empty() {
                    let stamp = format!("xs:dateTimeStamp('{day}{time}{a}')");
                    of.push((stamp, "dateTime"));
                }
                for (value, kind) in of {
                    let mut expressions = vec![
                        value.clone(),
                        format!("string({value})"),
                        format!("map {{ {value}: 1 }}({value})"),
                        format!("year-from-{kind}({value})"),
                        format!("xs:date({value})"),
                        format!("xs:gYear({value})"),
                        format!("xs:dateTime({value}) - xs:dateTime('2025-01-01T00:00:00')"),
                        format!("distinct-values(({value}, {value}))"),
                        format!("sort(({value}, {value}))"),
                    ];
                    if kind == "dateTime" {
                        expressions.push(format!("seconds-from-dateTime({value})"));
                        expressions.push(format!("xs:time({value})"));
                    }
                    for b in ["-PT14H", "PT0S", "PT14H"] {
                        let zone = format!("xs:dayTimeDuration('{b}')");
                        expressions.push(format!("adjust-{kind}-to-timezone({value}, {zone})"));
                        let there = format!("adjust-{kind}-to-timezone({value}, {zone})");
                        expressions.push(format!("adjust-{kind}-to-timezone({there}, {zone})"));
                        expressions.push(format!("{value} lt {there}"));
                        expressions.push(format!("{value} eq {there}"));
                        expressions.push(format!("{value} - {there}"));
                    }
                    for duration in [
                        "xs:dayTimeDuration('PT1S')",
                        "xs:dayTimeDuration('PT24H')",
                        "xs:dayTimeDuration('P2D')",
                        "xs:dayTimeDuration('P3D')",
                        "xs:dayTimeDuration('P4294967295D')",
                        "xs:yearMonthDuration('P1M')",
                        "xs:yearMonthDuration('P600000Y')",
                        "xs:yearMonthDuration('P4294967295Y')",
                    ] {
                        for sign in ["+", "-"] {
                            expressions.push(format!("{value} {sign} {duration}"));
                            expressions.push(format!("{value} {sign} (-1 * {duration})"));
                            expressions.push(format!("string({value} {sign} {duration})"));
                        }
                    }
                    for expression in expressions {
                        match evaluate(&expression) {
                            Ok(_) => values += 1,
                            Err(error) => {
                                assert_eq!(error, ErrorValue::FODT0001, "{expression}");
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(values > 1000, "the expressions have values too: {values}");
}

#[test]
fn an_addition_of_more_months_than_a_u32_has_overflows() {
    // 2^32 months, which cut to a u32 would be none.
    for operation in [
        "+ xs:yearMonthDuration('P357913941Y4M')",
        "- xs:yearMonthDuration('P357913941Y4M')",
    ] {
        for value in [
            "xs:date('2025-01-31')",
            "xs:dateTime('2025-01-31T00:00:00')",
            "xs:dateTimeStamp('2025-01-31T00:00:00Z')",
        ] {
            assert_eq!(
                evaluate(&format!("{value} {operation}")),
                Err(ErrorValue::FODT0001),
                "{value} {operation}"
            );
        }
    }
}

#[test]
fn ordinary_arithmetic_is_as_it_was() {
    for (expression, expected) in [
        (
            "xs:date('2025-01-31') + xs:yearMonthDuration('P1M')",
            "2025-02-28",
        ),
        (
            "xs:date('2024-02-29') - xs:yearMonthDuration('P1Y')",
            "2023-02-28",
        ),
        (
            "xs:date('2025-12-31') + xs:dayTimeDuration('PT24H')",
            "2026-01-01",
        ),
        (
            "xs:date('2026-01-01') - xs:dayTimeDuration('P1D')",
            "2025-12-31",
        ),
        (
            "xs:dateTime('2025-03-31T23:00:00+02:00') - xs:yearMonthDuration('P1M')",
            "2025-02-28T23:00:00+02:00",
        ),
        (
            "xs:dateTime('2025-01-31T23:00:00+02:00') + xs:yearMonthDuration('P1M')",
            "2025-02-28T23:00:00+02:00",
        ),
    ] {
        let same = evaluate(&format!("string({expression}) eq '{expected}'")).expect(expression);
        assert!(same.effective_boolean_value().unwrap(), "{expression}");
    }
}

#[test]
fn a_duration_past_its_range_is_an_overflow() {
    for duration in ["xs:dayTimeDuration('P1D')", "xs:yearMonthDuration('P1M')"] {
        for operation in [
            "* 1e300",
            "* -1e300",
            "div 1e-300",
            "div -1e-300",
            "* 1e19",
            "* -1e19",
            "div 0",
            "* 9e18 * 2",
            "* 9e18 * -2",
        ] {
            let expression = format!("string({duration} {operation})");
            assert_eq!(
                evaluate(&expression),
                Err(ErrorValue::FODT0002),
                "{expression}"
            );
        }
    }
    // The last month there is, and past it; the first one is written too.
    let most = "xs:yearMonthDuration('P1M') * 9223372036854774784";
    let few = "xs:yearMonthDuration('P1023M')";
    for sign in ["", "-1 * "] {
        let edge = format!("({sign}({most}))");
        let (on, past) = if sign.is_empty() {
            ("+", "+")
        } else {
            ("-", "-")
        };
        let at_the_end = format!("({edge} {on} {few})");
        assert!(
            evaluate(&format!("string({at_the_end})")).is_ok(),
            "{at_the_end}"
        );
        let two_more = format!("{at_the_end} {past} xs:yearMonthDuration('P2M')");
        assert_eq!(evaluate(&two_more), Err(ErrorValue::FODT0002), "{two_more}");
    }
    let lowest = format!("string(-1 * ({most}) - xs:yearMonthDuration('P1024M'))");
    assert!(
        evaluate(&lowest).is_ok(),
        "the lowest count of months is written"
    );
}

/// `expression` with `clock` as the current date and time.
fn evaluate_at(
    expression: &str,
    clock: chrono::DateTime<chrono::FixedOffset>,
) -> Result<Sequence, ErrorValue> {
    let mut documents = Documents::new();
    let query = Queries::default().sequence(expression).unwrap();
    let mut builder = query.dynamic_context_builder(&documents);
    builder.current_datetime(clock);
    let context = builder.build();
    query
        .execute_with_context(&mut documents, &context)
        .map_err(|e| e.error)
}

/// A host's clock is not of the range by construction, and `chrono` has no
/// local time for one at either end.
#[test]
fn a_clock_past_the_range_panics_nowhere() {
    for (utc, hours) in [
        (chrono::NaiveDateTime::MAX, 1),
        (chrono::NaiveDateTime::MIN, -1),
    ] {
        let offset = chrono::FixedOffset::east_opt(hours * 3600).unwrap();
        let clock = chrono::DateTime::from_naive_utc_and_offset(utc, offset);
        for refused in [
            "current-date()",
            "xs:date(current-dateTime())",
            "xs:dateTime(current-dateTime())",
            "current-dateTime() + xs:yearMonthDuration('P1M')",
            "current-dateTime() - xs:yearMonthDuration('P1M')",
            "current-dateTime() + xs:dayTimeDuration('P1D')",
            "current-dateTime() - xs:dayTimeDuration('P1D')",
            "current-dateTime() eq xs:dateTime('2025-01-01T00:00:00Z')",
            "adjust-dateTime-to-timezone(current-dateTime())",
            "year-from-dateTime(current-dateTime())",
        ] {
            let result = evaluate_at(refused, clock);
            assert_eq!(result, Err(ErrorValue::FODT0001), "{refused}");
        }
        for answered in [
            "current-time()",
            "string(current-dateTime())",
            "xs:time(current-dateTime())",
            "xs:gYear(current-dateTime())",
            "xs:gYearMonth(current-dateTime())",
            "xs:gMonthDay(current-dateTime())",
            "current-dateTime() eq current-dateTime()",
            "current-dateTime() - current-dateTime()",
            "map { current-dateTime(): 1 }",
            "distinct-values((current-dateTime(), current-dateTime()))",
            "sort((current-dateTime(), current-dateTime()))",
        ] {
            assert!(evaluate_at(answered, clock).is_ok(), "{answered}");
        }
    }
}
