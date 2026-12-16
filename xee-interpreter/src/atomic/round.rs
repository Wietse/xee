//! `fn:round` and `fn:round-half-to-even` (F&O 3.1 4.4.4 and 4.4.5).
//!
//! Both return the multiple of ten to the power of minus the precision
//! that is nearest to the argument, and differ in which of two equally
//! near multiples they take ([`Tie`]). Every numeric type is rounded the
//! same way, as an integer and a count of its digits to drop, with one
//! rule for a tie ([`away_from_zero`]):
//!
//! - an `xs:integer` is that integer, and has digits to drop for a
//!   negative precision only;
//! - an `xs:decimal` is its coefficient, with as many fraction digits as
//!   its scale says, divided in 128 bits where the other types are
//!   divided as big integers;
//! - an `xs:float` or `xs:double` is first "cast to xs:decimal using an
//!   implementation of xs:decimal that imposes no limits on the number of
//!   digits that can be represented": a binary fraction is a decimal one
//!   exactly, so its value is an integer over a power of ten too.
//!
//! The precision can be any `xs:integer`: a power of ten is computed only
//! up to about the size of the argument (for an `xs:decimal`, up to
//! 10^29), and where it would be larger the result is zero without it.

use std::{cmp::Ordering, rc::Rc, str::FromStr};

use ibig::{
    ops::{DivRem, UnsignedAbs},
    IBig, UBig,
};
use ordered_float::OrderedFloat;
use rust_decimal::Decimal;

use crate::{atomic, error};

/// Which of two equally near multiples a rounding takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tie {
    /// `fn:round`: "the one that is closest to positive infinity".
    TowardPositiveInfinity,
    /// `fn:round-half-to-even`: "the one whose least significant digit is
    /// even".
    ToEven,
}

/// A precision as the functions take it, an `xs:integer`, held in an
/// `i64`.
///
/// One that no `i64` holds becomes the nearest end of the `i64` range,
/// which rounds the same: no argument has 2^63 digits on either side of
/// its point, so every such precision keeps the argument as it is, or
/// leaves zero.
pub(crate) fn precision(precision: &IBig) -> i64 {
    i64::try_from(precision).unwrap_or(if *precision > IBig::from(0) {
        i64::MAX
    } else {
        i64::MIN
    })
}

/// `arg` rounded to `precision` fraction digits.
pub(crate) fn round_atomic(
    arg: atomic::Atomic,
    precision: i64,
    tie: Tie,
) -> error::Result<atomic::Atomic> {
    match arg {
        atomic::Atomic::Integer(_, i) => Ok(round_integer(i, precision, tie)),
        atomic::Atomic::Decimal(d) => Ok(round_decimal(*d, precision, tie)?.into()),
        atomic::Atomic::Float(OrderedFloat(f)) => Ok(round_float(f, precision, tie).into()),
        atomic::Atomic::Double(OrderedFloat(d)) => Ok(round_float(d, precision, tie).into()),
        _ => Err(error::Error::XPTY0004),
    }
}

/// The digits to drop from a number of `scale` fraction digits that is
/// rounded to `precision` of them: none where it has no more than that.
fn digits_to_drop(scale: u32, precision: i64) -> Option<u64> {
    // Within an i128: a scale is 32 bits and a precision 64.
    let digits = i128::from(scale) - i128::from(precision);
    // At most 2^63 + 2^32.
    u64::try_from(digits).ok().filter(|digits| *digits > 0)
}

/// Whether a number rounds to the multiple of the larger magnitude of the
/// two it lies between: `half` is its distance from the smaller one,
/// compared with half the distance between them, and `odd` says whether
/// the smaller one is an odd multiple.
fn away_from_zero(half: Ordering, odd: bool, negative: bool, tie: Tie) -> bool {
    match half {
        Ordering::Less => false,
        Ordering::Greater => true,
        Ordering::Equal => match tie {
            // The multiple of the larger magnitude is the one toward
            // positive infinity for a positive number only.
            Tie::TowardPositiveInfinity => !negative,
            Tie::ToEven => odd,
        },
    }
}

/// `digits` as the exponent of a power of ten to divide a number of `bits`
/// bits by, or nothing where the power is over twice any such number, so
/// that the number rounds to zero and nothing ties.
///
/// A number of `b` bits is under 2^b and twice it under 2^(b + 1), which
/// 10^digits reaches when `digits` is at least `(b + 1) * log10(2)`.
/// 0.30103 is over `log10(2)` by less than one part in ten million, so a
/// power that is computed has `b + 1` bits and at most that part more:
/// about the size of the number, whatever `digits` the caller gave.
fn exponent_to_divide_by(bits: usize, digits: u64) -> Option<usize> {
    // Neither side overflows: 64 bits by 17 and by 15.
    let under_half = u128::from(digits) * 100_000 >= (bits as u128 + 1) * 30_103;
    usize::try_from(digits).ok().filter(|_| !under_half)
}

/// The multiple of `10^digits` nearest to `n`.
fn round_to_power_of_ten(n: &IBig, digits: u64, tie: Tie) -> IBig {
    let magnitude = n.unsigned_abs();
    let Some(exponent) = exponent_to_divide_by(magnitude.bit_len(), digits) else {
        return IBig::from(0);
    };
    let power = UBig::from(10u8).pow(exponent);
    let (mut quotient, remainder) = (&magnitude).div_rem(&power);
    let negative = *n < IBig::from(0);
    let away_from_zero = away_from_zero(
        (remainder << 1).cmp(&power),
        &quotient % 2u8 == 1,
        negative,
        tie,
    );
    if away_from_zero {
        quotient += 1u8;
    }
    let rounded = IBig::from(quotient * power);
    if negative {
        -rounded
    } else {
        rounded
    }
}

fn round_integer(i: Rc<IBig>, precision: i64, tie: Tie) -> atomic::Atomic {
    match digits_to_drop(0, precision) {
        Some(digits) => round_to_power_of_ten(&i, digits, tie).into(),
        None => i.into(),
    }
}

/// An `xs:decimal` here is a coefficient of 96 bits and a scale of at
/// most 28, so it is rounded in 128 bits, as [`round_to_power_of_ten`]
/// rounds with big integers. A result that needs a larger coefficient is
/// `FOAR0002` (F&O 3.1 4.2): the largest decimal, rounded to the tens.
fn round_decimal(arg: Decimal, precision: i64, tie: Tie) -> error::Result<Decimal> {
    /// 10^30 is over twice any coefficient of 96 bits, and 10^29 is not.
    const MOST_DIGITS: u32 = 29;

    let scale = arg.scale();
    let Some(digits) = digits_to_drop(scale, precision) else {
        return Ok(arg);
    };
    let Some(digits) = u32::try_from(digits).ok().filter(|d| *d <= MOST_DIGITS) else {
        return Ok(Decimal::ZERO);
    };
    let coefficient = arg.mantissa();
    let negative = coefficient < 0;
    let magnitude = coefficient.unsigned_abs();
    let power = 10u128.pow(digits);
    let quotient = magnitude / power;
    let remainder = magnitude % power;
    let away_from_zero = away_from_zero(
        (remainder * 2).cmp(&power),
        quotient % 2 == 1,
        negative,
        tie,
    );
    // The digits dropped are zeros now. Those of the fraction go, and
    // with them as much of the scale; those left of the point stay.
    let fraction_digits = digits.min(scale);
    let rounded = (quotient + u128::from(away_from_zero)) * 10u128.pow(digits - fraction_digits);
    // Under 2^98: the magnitude and one power of ten at most.
    let rounded = i128::try_from(rounded).map_err(|_| error::Error::FOAR0002)?;
    let rounded = if negative { -rounded } else { rounded };
    Decimal::try_from_i128_with_scale(rounded, scale - fraction_digits)
        .map_err(|_| error::Error::FOAR0002)
}

fn round_float<F>(arg: F, precision: i64, tie: Tie) -> F
where
    F: num_traits::Float + FromStr,
{
    if arg.is_nan() || arg.is_infinite() || arg.is_zero() {
        return arg;
    }
    // `arg` is `sign * mantissa * 2^exponent` exactly. With an exponent
    // under zero that is `mantissa * 5^-exponent` over `10^-exponent`: a
    // decimal of `-exponent` fraction digits.
    let (mantissa, exponent, sign) = arg.integer_decode();
    let scale = u32::from(exponent.min(0).unsigned_abs());
    let Some(digits) = digits_to_drop(scale, precision) else {
        return arg;
    };
    let coefficient = if exponent >= 0 {
        UBig::from(mantissa) << usize::from(exponent.unsigned_abs())
    } else {
        UBig::from(mantissa) * UBig::from(5u8).pow(scale as usize)
    };
    let coefficient = IBig::from(coefficient);
    let coefficient = if sign < 0 { -coefficient } else { coefficient };
    let rounded = round_to_power_of_ten(&coefficient, digits, tie);
    if rounded == IBig::from(0) {
        // "If the resulting xs:decimal value is zero, then positive or
        // negative zero is returned according to the sign of $arg."
        return if sign < 0 { F::neg_zero() } else { F::zero() };
    }
    // The cast back is the float nearest to the decimal, an infinity for
    // one past the largest (F&O 3.1 19.1.2.1, XSD 1.1 Part 2's
    // floating-point rounding), and that is what the standard library's
    // parser gives for a decimal numeral of any length. The numeral is
    // digits with an exponent, which it does not refuse.
    format!("{rounded}e-{scale}").parse().unwrap_or(arg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rounded(n: i128, digits: u64, tie: Tie) -> IBig {
        round_to_power_of_ten(&IBig::from(n), digits, tie)
    }

    #[test]
    fn a_number_under_half_the_power_is_zero_without_the_power() {
        // 10^(2^63) has no machine representation: the answer has to come
        // from the number's own size.
        for tie in [Tie::TowardPositiveInfinity, Tie::ToEven] {
            assert_eq!(rounded(i128::MAX, 1 << 63, tie), IBig::from(0));
            assert_eq!(rounded(i128::MIN, u64::MAX, tie), IBig::from(0));
            assert_eq!(rounded(0, u64::MAX, tie), IBig::from(0));
            assert_eq!(rounded(0, 1, tie), IBig::from(0));
            // 1.7e38, under half of 10^39.
            assert_eq!(rounded(i128::MAX, 39, tie), IBig::from(0));
        }
        assert_eq!(exponent_to_divide_by(127, 39), None);
        assert_eq!(exponent_to_divide_by(127, 38), Some(38));
        assert_eq!(exponent_to_divide_by(0, 1), None);
        assert_eq!(exponent_to_divide_by(0, 0), Some(0));
        assert_eq!(exponent_to_divide_by(usize::MAX, u64::MAX), None);
    }

    /// The power is left out on the count of bits, and must not be for a
    /// number that reaches half of it. Half a power of ten is the least
    /// such number, and the number before it the greatest that rounds to
    /// zero. A factor a little under log10(2) is wrong only far out: one
    /// short by a part in 100,000 from 205 digits, and log10(2) cut to
    /// seven digits from 643.
    #[test]
    fn a_number_that_reaches_half_the_power_is_not_cut_to_zero() {
        let up = Tie::TowardPositiveInfinity;
        for digits in 1..=700u64 {
            let power = IBig::from(10).pow(digits as usize);
            let half = &power / 2;
            assert_eq!(round_to_power_of_ten(&half, digits, up), power);
            assert_eq!(
                round_to_power_of_ten(&-&half, digits, Tie::ToEven),
                0.into()
            );
            assert_eq!(
                round_to_power_of_ten(&(&half + 1), digits, Tie::ToEven),
                power
            );
            assert_eq!(round_to_power_of_ten(&(&half - 1), digits, up), 0.into());
            assert_eq!(
                round_to_power_of_ten(&(&power + &half), digits, Tie::ToEven),
                &power * 2
            );
        }
        // 1.7e38 to the nearest 10^38.
        assert_eq!(
            rounded(i128::MAX, 38, up),
            IBig::from(2) * IBig::from(10).pow(38)
        );
        assert_eq!(rounded(-64, 2, Tie::ToEven), IBig::from(-100));
        assert_eq!(rounded(5, 3, up), IBig::from(0));
    }

    #[test]
    fn no_digit_to_drop_is_the_number() {
        for n in [0, 7, -7, 15, -15] {
            for tie in [Tie::TowardPositiveInfinity, Tie::ToEven] {
                assert_eq!(rounded(n, 0, tie), IBig::from(n));
            }
        }
    }

    #[test]
    fn a_tie_is_broken_by_the_sign_or_by_the_digit_before() {
        let up = Tie::TowardPositiveInfinity;
        let even = Tie::ToEven;
        for (n, by_sign, by_digit) in [
            (5, 10, 0),
            (15, 20, 20),
            (25, 30, 20),
            (-5, 0, 0),
            (-15, -10, -20),
            (-25, -20, -20),
            // No tie: both agree.
            (14, 10, 10),
            (16, 20, 20),
            (-14, -10, -10),
            (-16, -20, -20),
        ] {
            assert_eq!(rounded(n, 1, up), IBig::from(by_sign), "{n}");
            assert_eq!(rounded(n, 1, even), IBig::from(by_digit), "{n}");
        }
    }

    #[test]
    fn a_precision_is_held_or_becomes_the_end_of_the_range() {
        assert_eq!(precision(&IBig::from(-3)), -3);
        assert_eq!(precision(&IBig::from(i64::MAX)), i64::MAX);
        assert_eq!(precision(&IBig::from(i64::MIN)), i64::MIN);
        assert_eq!(precision(&(IBig::from(i64::MAX) + 1)), i64::MAX);
        assert_eq!(precision(&(IBig::from(i64::MIN) - 1)), i64::MIN);
        assert_eq!(precision(&(IBig::from(1) << 200)), i64::MAX);
        assert_eq!(precision(&-(IBig::from(1) << 200)), i64::MIN);
    }

    #[test]
    fn the_digits_to_drop_are_the_scale_less_the_precision() {
        assert_eq!(digits_to_drop(0, 0), None);
        assert_eq!(digits_to_drop(0, 5), None);
        assert_eq!(digits_to_drop(0, -5), Some(5));
        assert_eq!(digits_to_drop(28, 28), None);
        assert_eq!(digits_to_drop(28, 27), Some(1));
        assert_eq!(digits_to_drop(28, -2), Some(30));
        assert_eq!(digits_to_drop(1074, i64::MAX), None);
        assert_eq!(digits_to_drop(1074, i64::MIN), Some((1 << 63) + 1074));
        assert_eq!(
            digits_to_drop(u32::MAX, i64::MIN),
            Some((1 << 63) + u64::from(u32::MAX))
        );
    }

    /// A scale is given up only as far as the zeros reach: 1.25 to the
    /// tens is 0 with no scale, to one fraction digit 1.3 with one.
    #[test]
    fn a_decimal_keeps_the_scale_it_was_rounded_to() {
        let up = Tie::TowardPositiveInfinity;
        let d = Decimal::new(125, 2);
        assert_eq!(round_decimal(d, 1, up).unwrap().scale(), 1);
        assert_eq!(round_decimal(d, 0, up).unwrap().scale(), 0);
        assert_eq!(round_decimal(d, -1, up).unwrap().scale(), 0);
        assert_eq!(round_decimal(d, 2, up).unwrap().scale(), 2);
        assert_eq!(round_decimal(d, i64::MAX, up).unwrap(), d);
        assert_eq!(round_decimal(d, i64::MIN, up).unwrap(), Decimal::ZERO);
        assert_eq!(
            round_decimal(Decimal::new(12345, 2), -2, up).unwrap(),
            Decimal::new(100, 0)
        );
    }
}
