use std::num::NonZeroI32;
use std::rc::Rc;

use ibig::{ibig, ops::UnsignedAbs, IBig, UBig};
use num_traits::Float;
use ordered_float::OrderedFloat;
use rust_decimal::prelude::*;

use xee_schema_type::Xs;

use crate::atomic;
use crate::error;

use super::cast::{whitespace_collapse, Parsed};
use super::StringType;

impl atomic::Atomic {
    pub(crate) fn canonical_float<F>(f: F) -> String
    where
        F: Float
            + std::fmt::Display
            + lexical::ToLexicalWithOptions<Options = lexical::WriteFloatOptions>
            + num::Signed,
    {
        // https://www.w3.org/TR/xpath-functions-31/#casting-to-string
        // The result must cast back to a value equal to SV. If SV has an
        // absolute value that is greater than or equal to 0.000001 (one
        // millionth) and less than 1000000 (one million), then the value
        // is converted to an xs:decimal and the resulting xs:decimal is
        // converted to an xs:string
        let abs_f = f.abs();
        let minimum: F = num::cast(0.000001).unwrap();
        let maximum: F = num::cast(1000000.0).unwrap();
        if abs_f >= minimum && abs_f < maximum {
            // `Display` writes the shortest digits that round-trip, never
            // in exponent form; in this range they fit a Decimal exactly.
            // Converting the float itself (`TryInto<Decimal>`) rounds to
            // fewer digits, so 1.0000000000000002 came out as "1".
            let d: Decimal = f.to_string().parse().unwrap();
            atomic::Atomic::Decimal(d.into()).into_canonical()
        } else {
            if f.is_zero() {
                if f.is_negative() {
                    return "-0".to_string();
                } else {
                    return "0".to_string();
                }
            }
            let options = lexical::WriteFloatOptionsBuilder::new()
                .exponent(b'E')
                .inf_string(Some(b"INF"))
                .positive_exponent_break(NonZeroI32::new(1))
                .negative_exponent_break(NonZeroI32::new(-1))
                .build()
                .unwrap();
            lexical::to_string_with_options::<_, { lexical::format::XML }>(f, &options)
        }
    }

    pub(crate) fn parse_decimal(s: &str) -> error::Result<Decimal> {
        // rust_decimal's FromStr is more permissive than the xs:decimal
        // lexical space: it accepts `_` separators and, since 1.43, falls
        // back to (lossy) scientific notation for input containing `e`/`E`.
        // So we check the lexical form ourselves before handing it over.
        if !is_decimal_lexical(s) {
            return Err(error::Error::FORG0001);
        }
        s.parse::<Decimal>().map_err(|_| error::Error::FORG0001)
    }

    pub(crate) fn parse_integer_number<V>(s: &str) -> error::Result<V>
    where
        V: lexical::FromLexical,
    {
        // -0 should count as a 0, so it doesn't fail even for unsigned
        // numbers. There doesn't appear to be a configuration option for
        // lexical for this.
        let s = if s == "-0" { "0" } else { s };
        lexical::parse::<V, _>(s).map_err(|_| error::Error::FORG0001)
    }

    // we can't use lexical::parse_float_options::XML as it doesn't allow INF
    // which is allowed by the XML Schema spec

    pub(crate) fn parse_float(s: &str) -> error::Result<f32> {
        let options = lexical::ParseFloatOptionsBuilder::new()
            .inf_string(Some(b"INF"))
            .build()
            .unwrap();
        lexical::parse_with_options::<f32, _, { lexical::format::XML }>(s, &options)
            .map_err(|_| error::Error::FORG0001)
    }

    pub(crate) fn parse_double(s: &str) -> error::Result<f64> {
        let options = lexical::ParseFloatOptionsBuilder::new()
            .inf_string(Some(b"INF"))
            .build()
            .unwrap();
        lexical::parse_with_options::<f64, _, { lexical::format::XML }>(s, &options)
            .map_err(|_| error::Error::FORG0001)
    }

    pub(crate) fn cast_to_numeric(self) -> error::Result<atomic::Atomic> {
        // https://www.w3.org/TR/xpath-functions-31/#casting-to-union
        match self {
            atomic::Atomic::String(_, _) | atomic::Atomic::Untyped(_) => {
                // the type numeric is defined as (in order) xs:double, xs:float, and xs:decimal.
                // and then xs:integer
                // but since we can cast any numeric to double, we shouldn't
                // need to fall back at all.
                self.cast_to_double()
            }
            atomic::Atomic::Float(_)
            | atomic::Atomic::Double(_)
            | atomic::Atomic::Decimal(_)
            | atomic::Atomic::Integer(_, _) => Ok(self),
            // 19.3.5 castable to the union type, which is only xs:boolean
            // we know xs:boolean is castable to double, so we don't even
            // try the other options
            atomic::Atomic::Boolean(_) => self.cast_to_double(),
            _ => Err(error::Error::FORG0001),
        }
    }

    pub(crate) fn cast_to_float(self) -> error::Result<atomic::Atomic> {
        match self {
            atomic::Atomic::Untyped(s) => Self::parse_atomic::<f32>(&whitespace_collapse(&s)),
            atomic::Atomic::String(StringType::AnyURI, _) => Err(error::Error::XPTY0004),
            atomic::Atomic::String(_, s) => Self::parse_atomic::<f32>(&whitespace_collapse(&s)),
            atomic::Atomic::Float(_) => Ok(self.clone()),
            // TODO: this should implement the rule in 19.1.2.1
            atomic::Atomic::Double(OrderedFloat(d)) => {
                // https://www.w3.org/TR/xpath-functions-31/#casting-to-numerics
                // specifies a complex rule that involves the ranges for e of
                // -149 to 104. As far as I can tell Rust uses a different
                // range, -125 to 128. Both refer to IEEE 754-2008, so I'm
                // confused. For now I'm keeping the simple implementation
                // below, which may not behave exactly as per the conversion
                // rules at the extremes of the ranges.
                Ok(atomic::Atomic::Float(OrderedFloat(d as f32)))
            }
            atomic::Atomic::Decimal(_) | atomic::Atomic::Integer(_, _) => {
                Self::parse_atomic::<f32>(&self.into_canonical())
            }
            // TODO: any type of integer needs to cast to string first,
            // then to that from float
            atomic::Atomic::Boolean(b) => {
                if b {
                    Ok(atomic::Atomic::Float(OrderedFloat(1.0)))
                } else {
                    Ok(atomic::Atomic::Float(OrderedFloat(0.0)))
                }
            }
            _ => Err(error::Error::XPTY0004),
        }
    }

    pub(crate) fn cast_to_double(self) -> error::Result<atomic::Atomic> {
        match self {
            atomic::Atomic::Untyped(s) => Self::parse_atomic::<f64>(&whitespace_collapse(&s)),
            atomic::Atomic::String(StringType::AnyURI, _) => Err(error::Error::XPTY0004),
            atomic::Atomic::String(_, s) => Self::parse_atomic::<f64>(&whitespace_collapse(&s)),
            atomic::Atomic::Float(OrderedFloat(f)) => {
                Ok(atomic::Atomic::Double(OrderedFloat(f as f64)))
            }
            atomic::Atomic::Double(_) => Ok(self.clone()),
            atomic::Atomic::Decimal(_) | atomic::Atomic::Integer(_, _) => {
                Self::parse_atomic::<f64>(&self.into_canonical())
            }
            atomic::Atomic::Boolean(b) => {
                if b {
                    Ok(atomic::Atomic::Double(OrderedFloat(1.0)))
                } else {
                    Ok(atomic::Atomic::Double(OrderedFloat(0.0)))
                }
            }
            _ => Err(error::Error::XPTY0004),
        }
    }

    pub(crate) fn cast_to_decimal(self) -> error::Result<atomic::Atomic> {
        match self {
            atomic::Atomic::Untyped(s) => Self::parse_atomic::<Decimal>(&whitespace_collapse(&s)),
            atomic::Atomic::String(StringType::AnyURI, _) => Err(error::Error::XPTY0004),
            atomic::Atomic::String(_, s) => Self::parse_atomic::<Decimal>(&whitespace_collapse(&s)),
            atomic::Atomic::Float(OrderedFloat(f)) => Self::float_to_decimal(f),
            atomic::Atomic::Double(OrderedFloat(f)) => Self::float_to_decimal(f),
            atomic::Atomic::Decimal(_) => Ok(self.clone()),
            atomic::Atomic::Integer(_, i) => Ok(atomic::Atomic::Decimal(
                // rust decimal doesn't support arbitrary precision integers,
                // so we fail some conversions
                Decimal::try_from_i128_with_scale(
                    // if this is bigger than an i128, it certainly can't be
                    // an integer
                    i.as_ref().try_into().map_err(|_| error::Error::FOAR0002)?,
                    0,
                )
                .map_err(|_| error::Error::FOAR0002)?
                .into(),
            )),
            atomic::Atomic::Boolean(b) => {
                if b {
                    Ok(atomic::Atomic::Decimal(Decimal::from(1).into()))
                } else {
                    Ok(atomic::Atomic::Decimal(Decimal::from(0).into()))
                }
            }
            _ => Err(error::Error::XPTY0004),
        }
    }

    fn float_to_decimal<F: Float>(f: F) -> error::Result<atomic::Atomic> {
        if f.is_nan() || f.is_infinite() {
            return Err(error::Error::FOCA0002);
        }
        let d = nearest_decimal(f).ok_or(error::Error::FOCA0001)?;
        Ok(atomic::Atomic::Decimal(d.into()))
    }

    pub(crate) fn cast_to_integer(self) -> error::Result<atomic::Atomic> {
        Ok(atomic::Atomic::Integer(
            atomic::IntegerType::Integer,
            self.cast_to_integer_value::<IBig>()?.into(),
        ))
    }

    pub(crate) fn cast_to_long(self) -> error::Result<atomic::Atomic> {
        let i: i64 = self.cast_to_bounded_integer()?;
        let i: IBig = i.into();
        Ok(atomic::Atomic::Integer(atomic::IntegerType::Long, i.into()))
    }

    pub(crate) fn cast_to_int(self) -> error::Result<atomic::Atomic> {
        let i: i32 = self.cast_to_bounded_integer()?;
        let i: IBig = i.into();
        Ok(atomic::Atomic::Integer(atomic::IntegerType::Int, i.into()))
    }

    pub(crate) fn cast_to_short(self) -> error::Result<atomic::Atomic> {
        let i: i16 = self.cast_to_bounded_integer()?;
        let i: IBig = i.into();
        Ok(atomic::Atomic::Integer(
            atomic::IntegerType::Short,
            i.into(),
        ))
    }

    pub(crate) fn cast_to_byte(self) -> error::Result<atomic::Atomic> {
        let i: i8 = self.cast_to_bounded_integer()?;
        let i: IBig = i.into();
        Ok(atomic::Atomic::Integer(atomic::IntegerType::Byte, i.into()))
    }

    pub(crate) fn cast_to_unsigned_long(self) -> error::Result<atomic::Atomic> {
        let i: u64 = self.cast_to_bounded_integer()?;
        let i: IBig = i.into();
        Ok(atomic::Atomic::Integer(
            atomic::IntegerType::UnsignedLong,
            i.into(),
        ))
    }

    pub(crate) fn cast_to_unsigned_int(self) -> error::Result<atomic::Atomic> {
        let i: u32 = self.cast_to_bounded_integer()?;
        let i: IBig = i.into();
        Ok(atomic::Atomic::Integer(
            atomic::IntegerType::UnsignedInt,
            i.into(),
        ))
    }

    pub(crate) fn cast_to_unsigned_short(self) -> error::Result<atomic::Atomic> {
        let i: u16 = self.cast_to_bounded_integer()?;
        let i: IBig = i.into();
        Ok(atomic::Atomic::Integer(
            atomic::IntegerType::UnsignedShort,
            i.into(),
        ))
    }

    pub(crate) fn cast_to_unsigned_byte(self) -> error::Result<atomic::Atomic> {
        let i: u8 = self.cast_to_bounded_integer()?;
        let i: IBig = i.into();
        Ok(atomic::Atomic::Integer(
            atomic::IntegerType::UnsignedByte,
            i.into(),
        ))
    }

    /// A cast to a bounded integer type goes to xs:integer first and then
    /// down to the target, so a value outside the target's range violates
    /// its facets: FORG0001 (F&O 3.1 19.3.4 and 19.3.3), like the
    /// sign-restricted types below.
    fn cast_to_bounded_integer<V: TryFrom<IBig>>(self) -> error::Result<V> {
        // A string of any length can reach this, and parsing it to IBig
        // takes more than linear time. A value with more than 20
        // significant digits is beyond every bounded type (u64::MAX has
        // 20), and a string that is not a number is FORG0001 as well, so
        // such a string is FORG0001 without being parsed.
        let text = match &self {
            atomic::Atomic::String(StringType::AnyURI, _) => None,
            atomic::Atomic::String(_, s) | atomic::Atomic::Untyped(s) => Some(s),
            _ => None,
        };
        if text.is_some_and(|s| more_significant_digits_than(s, 20)) {
            return Err(error::Error::FORG0001);
        }
        let i = self.cast_to_integer_value::<IBig>()?;
        V::try_from(i).map_err(|_| error::Error::FORG0001)
    }

    pub(crate) fn cast_to_non_positive_integer(self) -> error::Result<atomic::Atomic> {
        let i = self.cast_to_integer_value::<IBig>()?;
        if i > ibig!(0) {
            return Err(error::Error::FORG0001);
        }
        Ok(atomic::Atomic::Integer(
            atomic::IntegerType::NonPositiveInteger,
            i.into(),
        ))
    }

    pub(crate) fn cast_to_negative_integer(self) -> error::Result<atomic::Atomic> {
        let i = self.cast_to_integer_value::<IBig>()?;
        if i >= ibig!(0) {
            return Err(error::Error::FORG0001);
        }
        Ok(atomic::Atomic::Integer(
            atomic::IntegerType::NegativeInteger,
            i.into(),
        ))
    }

    pub(crate) fn cast_to_non_negative_integer(self) -> error::Result<atomic::Atomic> {
        let i = self.cast_to_integer_value::<IBig>()?;
        if i < ibig!(0) {
            return Err(error::Error::FORG0001);
        }
        Ok(atomic::Atomic::Integer(
            atomic::IntegerType::NonNegativeInteger,
            i.into(),
        ))
    }

    pub(crate) fn cast_to_positive_integer(self) -> error::Result<atomic::Atomic> {
        let i = self.cast_to_integer_value::<IBig>()?;
        if i <= ibig!(0) {
            return Err(error::Error::FORG0001);
        }
        Ok(atomic::Atomic::Integer(
            atomic::IntegerType::PositiveInteger,
            i.into(),
        ))
    }

    pub(crate) fn cast_to_integer_value<V>(self) -> error::Result<V>
    where
        V: TryFrom<IBig>
            + TryFrom<i128>
            + TryFrom<i64>
            + TryFrom<i32>
            + TryFrom<i16>
            + TryFrom<i8>
            + TryFrom<u64>
            + TryFrom<u32>
            + TryFrom<u16>
            + TryFrom<u8>,
        Parsed<V>: FromStr<Err = error::Error>,
    {
        match self {
            atomic::Atomic::Untyped(s) => Ok(whitespace_collapse(&s)
                .parse::<Parsed<V>>()
                .map_err(|_| error::Error::FORG0001)?
                .into_inner()),
            atomic::Atomic::String(StringType::AnyURI, _) => Err(error::Error::XPTY0004),
            atomic::Atomic::String(_, s) => Ok(whitespace_collapse(&s)
                .parse::<Parsed<V>>()
                .map_err(|_| error::Error::FORG0001)?
                .into_inner()),
            atomic::Atomic::Float(OrderedFloat(f)) => float_to_integer(f),
            atomic::Atomic::Double(OrderedFloat(d)) => float_to_integer(d),
            atomic::Atomic::Decimal(d) => decimal_to_integer(d),
            atomic::Atomic::Integer(_, i) => {
                let i: V = i
                    .as_ref()
                    .clone()
                    .try_into()
                    .map_err(|_| error::Error::FOCA0003)?;
                Ok(i)
            }
            atomic::Atomic::Boolean(b) => {
                let v: V = if b {
                    1.try_into().map_err(|_| error::Error::FOCA0003)?
                } else {
                    0.try_into().map_err(|_| error::Error::FOCA0003)?
                };
                Ok(v)
            }
            _ => Err(error::Error::XPTY0004),
        }
    }

    pub(crate) fn type_promote(self, xs: Xs) -> error::Result<atomic::Atomic> {
        // Section B.1 type promotion
        let schema_type = self.schema_type();
        match xs {
            Xs::Double
                if (schema_type.derives_from(Xs::Float)
                    || schema_type.derives_from(Xs::Decimal)) =>
            {
                self.cast_to_double()
            }
            Xs::Float if schema_type.derives_from(Xs::Decimal) => self.cast_to_float(),
            Xs::String if schema_type.derives_from(Xs::AnyURI) => Ok(self.cast_to_string()),
            _ => Ok(self),
        }
    }
}

// shared casting logic for binary operations; both comparison and arithmetic use
// this
pub(crate) fn cast_numeric_binary<F>(
    a: atomic::Atomic,
    b: atomic::Atomic,
    non_numeric: F,
) -> error::Result<(atomic::Atomic, atomic::Atomic)>
where
    F: Fn(atomic::Atomic, atomic::Atomic) -> error::Result<(atomic::Atomic, atomic::Atomic)>,
{
    use atomic::Atomic::*;
    match (&a, &b) {
        // the concrete types need no casting
        (Float(_), Float(_))
        | (Double(_), Double(_))
        | (Decimal(_), Decimal(_))
        | (Integer(_, _), Integer(_, _)) => Ok((a, b)),
        // Cast a to a float
        (Decimal(_), Float(_)) | (Integer(_, _), Float(_)) => Ok((a.cast_to_float()?, b)),
        // Cast b to a float
        (Float(_), Decimal(_)) | (Float(_), Integer(_, _)) => Ok((a, b.cast_to_float()?)),
        // Cast a to a double
        (Decimal(_), Double(_)) | (Integer(_, _), Double(_)) | (Float(_), Double(_)) => {
            Ok((a.cast_to_double()?, b))
        }
        // Cast b to a double
        (Double(_), Decimal(_)) | (Double(_), Integer(_, _)) | (Double(_), Float(_)) => {
            Ok((a, b.cast_to_double()?))
        }
        // Cast integer to decimal
        (Decimal(_), Integer(_, _)) => Ok((a, b.cast_to_decimal()?)),
        (Integer(_, _), Decimal(_)) => Ok((a.cast_to_decimal()?, b)),
        // Non-numeric types are handled by the function passed in
        _ => non_numeric(a, b),
    }
}

/// A float as the count of a duration, its months or milliseconds.
///
/// # Errors
///
/// [`error::Error::FODT0002`] for one an `i64` does not hold, where the
/// conversion would give the nearest it does.
pub(crate) fn duration_i64(x: f64) -> error::Result<i64> {
    // 2^63, the first count past the range; its opposite is the lowest `i64`.
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;
    let rounded = x.round();
    if (-LIMIT..LIMIT).contains(&rounded) {
        Ok(rounded as i64)
    } else {
        Err(error::Error::FODT0002)
    }
}

pub(crate) fn decimal_to_integer<V>(d: Rc<Decimal>) -> error::Result<V>
where
    V: TryFrom<IBig>
        + TryFrom<i128>
        + TryFrom<i64>
        + TryFrom<i32>
        + TryFrom<i16>
        + TryFrom<i8>
        + TryFrom<u64>
        + TryFrom<u32>
        + TryFrom<u16>
        + TryFrom<u8>,
{
    // we first go to a i128; this accomodates the largest Decimal
    let i: i128 = d.trunc().try_into().map_err(|_| error::Error::FOCA0003)?;
    // then we convert this into the target integer type
    let i: V = i.try_into().map_err(|_| error::Error::FOCA0003)?;
    Ok(i)
}

// The xs:decimal lexical space: `(\+|-)?([0-9]+(\.[0-9]*)?|\.[0-9]+)`
fn is_decimal_lexical(s: &str) -> bool {
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let all_digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    !(int.is_empty() && frac.is_empty()) && all_digits(int) && all_digits(frac)
}

impl FromStr for Parsed<Decimal> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(atomic::Atomic::parse_decimal(s)?))
    }
}

impl FromStr for Parsed<IBig> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(s.parse().map_err(|_| error::Error::FOCA0003)?))
    }
}

impl FromStr for Parsed<i64> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(atomic::Atomic::parse_integer_number(s)?))
    }
}

impl FromStr for Parsed<i32> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(atomic::Atomic::parse_integer_number(s)?))
    }
}

impl FromStr for Parsed<i16> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(atomic::Atomic::parse_integer_number(s)?))
    }
}

impl FromStr for Parsed<i8> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(atomic::Atomic::parse_integer_number(s)?))
    }
}

impl FromStr for Parsed<u64> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(atomic::Atomic::parse_integer_number(s)?))
    }
}

impl FromStr for Parsed<u32> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(atomic::Atomic::parse_integer_number(s)?))
    }
}

impl FromStr for Parsed<u16> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(atomic::Atomic::parse_integer_number(s)?))
    }
}

impl FromStr for Parsed<u8> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(atomic::Atomic::parse_integer_number(s)?))
    }
}

impl FromStr for Parsed<f64> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(atomic::Atomic::parse_double(s)?))
    }
}

impl FromStr for Parsed<f32> {
    type Err = error::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Parsed(atomic::Atomic::parse_float(s)?))
    }
}

/// The exact value of a finite float as `(coefficient, scale)`, that is
/// `coefficient / 10^scale`. `scale` is 0 for an integer; otherwise the
/// coefficient has no trailing zero digit, so equal values give equal
/// parts.
pub(crate) fn exact_decimal<F: Float>(f: F) -> (IBig, usize) {
    // f is sign * mantissa * 2^exponent exactly; -0 and 0 have mantissa 0
    let (mantissa, exponent, sign) = f.integer_decode();
    if mantissa == 0 {
        return (IBig::from(0), 0);
    }
    let zeros = mantissa.trailing_zeros();
    let odd = IBig::from(mantissa >> zeros) * IBig::from(sign);
    let exponent = i32::from(exponent) + zeros as i32;
    if exponent >= 0 {
        (odd << exponent as usize, 0)
    } else {
        // odd / 2^k is odd * 5^k / 10^k, and odd * 5^k is odd, so it has
        // no trailing zero digit
        let scale = exponent.unsigned_abs() as usize;
        (odd * IBig::from(5).pow(scale), scale)
    }
}

/// Whether an integer literal has more than `n` digits once whitespace, a
/// sign and leading zeros are set aside. Anything else counts as digits:
/// the caller only needs "too long to be a small integer".
fn more_significant_digits_than(s: &str, n: usize) -> bool {
    let s = s.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r'));
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    s.trim_start_matches('0').len() > n
}

/// A finite float with its fractional part discarded (F&O 3.1 19.1.2.4),
/// exactly: the truncated float is an integer, so its exact value has
/// scale 0. FOCA0003 only when `V` cannot hold it.
fn float_to_integer<F: Float, V: TryFrom<IBig>>(f: F) -> error::Result<V> {
    if f.is_nan() || f.is_infinite() {
        return Err(error::Error::FOCA0002);
    }
    let (integer, scale) = exact_decimal(f.trunc());
    debug_assert_eq!(scale, 0);
    V::try_from(integer).map_err(|_| error::Error::FOCA0003)
}

/// The largest scale and coefficient a `Decimal` holds.
const DECIMAL_MAX_SCALE: usize = 28;
const DECIMAL_MAX_COEFFICIENT: u128 = (1 << 96) - 1;

/// The xs:decimal for a finite float (F&O 3.1 19.1.2.3): of the values a
/// `Decimal` can hold, the one numerically closest to it, and on a tie the
/// one closer to zero. `None` if the float is beyond the largest.
///
/// A float's exact decimal expansion runs to hundreds of digits, so this
/// is the nearest of the candidates at every scale: at each scale, the
/// largest holdable value at or below the magnitude and the smallest at or
/// above it. The coefficient cap makes the finer scales run out near the
/// top of each scale's range, which is why a coarser scale can win.
fn nearest_decimal<F: Float>(f: F) -> Option<Decimal> {
    let (coefficient, scale) = exact_decimal(f);
    let negative = coefficient < IBig::from(0);
    let magnitude = coefficient.unsigned_abs();
    let max = UBig::from(DECIMAL_MAX_COEFFICIENT);
    let pow10 = |n: usize| UBig::from(10u8).pow(n);
    // Every value compared at the common denominator 10^common.
    let common = scale.max(DECIMAL_MAX_SCALE);
    let at_common = |m: &UBig, s: usize| m * pow10(common - s);
    let value = at_common(&magnitude, scale);
    let mut below: Option<(UBig, usize)> = None;
    let mut above: Option<(UBig, usize)> = None;
    for s in 0..=DECIMAL_MAX_SCALE {
        let (floor, exact) = if s >= scale {
            (&magnitude * pow10(s - scale), true)
        } else {
            let divisor = pow10(scale - s);
            (
                &magnitude / &divisor,
                (&magnitude % &divisor) == UBig::from(0u8),
            )
        };
        let ceiling = if exact {
            floor.clone()
        } else {
            &floor + UBig::from(1u8)
        };
        let low = floor.min(max.clone());
        // Strictly greater (and below, strictly less) keeps the coarsest
        // scale among equal candidates.
        if below
            .as_ref()
            .is_none_or(|(m, t)| at_common(&low, s) > at_common(m, *t))
        {
            below = Some((low, s));
        }
        if ceiling <= max
            && above
                .as_ref()
                .is_none_or(|(m, t)| at_common(&ceiling, s) < at_common(m, *t))
        {
            above = Some((ceiling, s));
        }
    }
    // Scale 0 always gives a value below. A value above exists at some
    // scale exactly when the magnitude is at most the largest decimal, so
    // without one the float is too large.
    let (below, above) = (below?, above?);
    let below_distance = &value - at_common(&below.0, below.1);
    let above_distance = at_common(&above.0, above.1) - &value;
    let (m, s) = if below_distance <= above_distance {
        below
    } else {
        above
    };
    let m = i128::try_from(u128::try_from(&m).ok()?).ok()?;
    let m = if negative { -m } else { m };
    Some(Decimal::from_i128_with_scale(m, s as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    // At 1e-11 and above, the nearest decimal has at least 17 significant
    // digits, so it reads back as the same double. The exponents run past
    // both ends: below 1e-11, and beyond the largest decimal (2^96).
    #[test]
    fn test_nearest_decimal_reads_back_as_the_same_double() {
        let mut bits = 0x9E37_79B9_7F4A_7C15u64;
        let (mut checked, mut tiny, mut too_large) = (0, 0, 0);
        for exponent in -40i64..=99 {
            for _ in 0..100 {
                bits = bits
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let sign = bits & (1 << 63);
                let mantissa = (bits >> 11) & ((1 << 52) - 1);
                let biased = ((1023 + exponent) as u64) << 52;
                let value = f64::from_bits(sign | biased | mantissa);
                if value.abs() < 1e-11 {
                    tiny += 1;
                    continue;
                }
                let Some(d) = nearest_decimal(value) else {
                    assert!(value.abs() > 7.9e28, "{value:e} has no decimal");
                    too_large += 1;
                    continue;
                };
                assert_eq!(
                    d.to_string().parse::<f64>().unwrap(),
                    value,
                    "{value:e} as {d}"
                );
                checked += 1;
            }
        }
        assert!(checked > 10_000, "{checked}");
        assert!(tiny > 0 && too_large > 0, "{tiny} {too_large}");
    }

    // The value alone does not show the scale, but a host that takes the
    // Decimal out sees it: the result has the fewest fraction digits that
    // give the nearest value.
    #[test]
    fn test_nearest_decimal_has_the_coarsest_scale() {
        for (value, mantissa, scale) in [
            (2.75f64, 275, 2),
            (-2.75, -275, 2),
            (1e28, 9999999999999999583119736832, 0),
            // rounds up to 1e-27, which scale 28 would write as 10e-28
            (9.99999999999999e-28, 1, 27),
            (0.5, 5, 1),
        ] {
            let d = nearest_decimal(value).unwrap();
            assert_eq!((d.mantissa(), d.scale()), (mantissa, scale), "{value:e}");
        }
        let d = nearest_decimal(0.25f32).unwrap();
        assert_eq!((d.mantissa(), d.scale()), (25, 2));
    }

    use ibig::ibig;
    use rust_decimal_macros::dec;

    #[test]
    fn test_parse_decimal() {
        assert_eq!(
            atomic::Atomic::parse_atomic::<Decimal>("1.0").unwrap(),
            atomic::Atomic::Decimal(dec!(1.0).into())
        );
    }

    #[test]
    fn test_parse_decimal_no_underscore() {
        assert_eq!(
            atomic::Atomic::parse_atomic::<Decimal>("1_000.0"),
            Err(error::Error::FORG0001)
        );
    }

    #[test]
    fn test_parse_decimal_no_exponent() {
        for s in ["1e-5", "-0.0E0", "1E3", "1.5e2"] {
            assert_eq!(
                atomic::Atomic::parse_atomic::<Decimal>(s),
                Err(error::Error::FORG0001),
                "{s}"
            );
        }
    }

    #[test]
    fn test_decimal_lexical() {
        for s in ["1", "-1", "+1", "1.", ".5", "-.5", "+0.0", "007.100"] {
            assert!(is_decimal_lexical(s), "{s} should be accepted");
        }
        for s in [
            "", ".", "+", "-", "+.", "1.2.3", "1e5", "1_000", "--1", " 1", "INF", "NaN",
        ] {
            assert!(!is_decimal_lexical(s), "{s} should be rejected");
        }
    }

    #[test]
    fn test_parse_integer() {
        assert_eq!(
            atomic::Atomic::parse_atomic::<IBig>("1").unwrap(),
            atomic::Atomic::Integer(atomic::IntegerType::Integer, ibig!(1).into())
        );
    }

    #[test]
    fn test_parse_long() {
        assert_eq!(
            atomic::Atomic::parse_atomic::<i64>("1").unwrap(),
            atomic::Atomic::Integer(atomic::IntegerType::Long, ibig!(1).into())
        );
    }

    #[test]
    fn test_parse_integer_no_underscore() {
        assert_eq!(
            atomic::Atomic::parse_atomic::<i64>("1_000"),
            Err(error::Error::FORG0001)
        );
    }

    #[test]
    fn test_parse_double() {
        assert_eq!(
            atomic::Atomic::parse_atomic::<f64>("1.0").unwrap(),
            atomic::Atomic::Double(OrderedFloat(1.0))
        );
    }

    #[test]
    fn test_parse_double_exponent() {
        assert_eq!(
            atomic::Atomic::parse_atomic::<f64>("1.0e10").unwrap(),
            atomic::Atomic::Double(OrderedFloat(1.0e10))
        );
    }

    #[test]
    fn test_parse_double_exponent_capital() {
        assert_eq!(
            atomic::Atomic::parse_atomic::<f64>("1.0E10").unwrap(),
            atomic::Atomic::Double(OrderedFloat(1.0e10))
        );
    }

    #[test]
    fn test_parse_double_inf() {
        assert_eq!(
            atomic::Atomic::parse_atomic::<f64>("INF").unwrap(),
            atomic::Atomic::Double(OrderedFloat(f64::INFINITY))
        );
    }

    #[test]
    fn test_parse_double_minus_inf() {
        assert_eq!(
            atomic::Atomic::parse_atomic::<f64>("-INF").unwrap(),
            atomic::Atomic::Double(OrderedFloat(-f64::INFINITY))
        );
    }

    #[test]
    fn test_parse_double_nan() {
        let a = atomic::Atomic::parse_atomic::<f64>("NaN").unwrap();
        match a {
            atomic::Atomic::Double(OrderedFloat(f)) => assert!(f.is_nan()),
            _ => panic!("Expected double"),
        }
    }

    #[test]
    fn test_parse_double_invalid_nan() {
        assert_eq!(
            atomic::Atomic::parse_atomic::<f64>("NAN"),
            Err(error::Error::FORG0001)
        );
    }

    #[test]
    fn test_cast_double_to_float_inf() {
        assert_eq!(
            atomic::Atomic::Double(OrderedFloat(f64::INFINITY))
                .cast_to_float()
                .unwrap(),
            atomic::Atomic::Float(OrderedFloat(f32::INFINITY))
        );
    }

    #[test]
    fn test_cast_double_to_float_negative_inf() {
        assert_eq!(
            atomic::Atomic::Double(OrderedFloat(f64::NEG_INFINITY))
                .cast_to_float()
                .unwrap(),
            atomic::Atomic::Float(OrderedFloat(f32::NEG_INFINITY))
        );
    }

    #[test]
    fn test_cast_double_to_float_nan() {
        let a = atomic::Atomic::Double(OrderedFloat(f64::NAN))
            .cast_to_float()
            .unwrap();
        match a {
            atomic::Atomic::Float(OrderedFloat(f)) => assert!(f.is_nan()),
            _ => panic!("Expected float"),
        }
    }

    #[test]
    fn test_cast_double_to_float_zero() {
        assert_eq!(
            atomic::Atomic::Double(OrderedFloat(0.0))
                .cast_to_float()
                .unwrap(),
            atomic::Atomic::Float(OrderedFloat(0.0))
        );
    }

    #[test]
    fn test_cast_double_to_float_negative_zero() {
        assert_eq!(
            atomic::Atomic::Double(OrderedFloat(-0.0))
                .cast_to_float()
                .unwrap(),
            atomic::Atomic::Float(OrderedFloat(-0.0))
        );
    }

    #[test]
    fn test_cast_double_to_float_too_big() {
        // TODO: are the boundaries exactly as in spec?
        assert_eq!(
            atomic::Atomic::Double(OrderedFloat(f32::MAX as f64 * 1.1))
                .cast_to_float()
                .unwrap(),
            atomic::Atomic::Float(OrderedFloat(f32::INFINITY))
        );
    }

    #[test]
    fn test_cast_double_to_float_too_small() {
        assert_eq!(
            atomic::Atomic::Double(OrderedFloat(1e-150))
                .cast_to_float()
                .unwrap(),
            atomic::Atomic::Float(OrderedFloat(0.0))
        );
    }

    #[test]
    fn test_cast_double_to_float_not_too_small() {
        assert_eq!(
            atomic::Atomic::Double(OrderedFloat(1e-5))
                .cast_to_float()
                .unwrap(),
            atomic::Atomic::Float(OrderedFloat(1e-5))
        );
    }

    #[test]
    fn test_cast_int_to_decimal() {
        assert_eq!(
            atomic::Atomic::Integer(atomic::IntegerType::Integer, ibig!(15).into())
                .cast_to_decimal()
                .unwrap(),
            atomic::Atomic::Decimal(dec!(15).into())
        );
    }

    #[test]
    fn test_cast_float_to_decimal() {
        assert_eq!(
            atomic::Atomic::Float(OrderedFloat(15.5))
                .cast_to_decimal()
                .unwrap(),
            atomic::Atomic::Decimal(dec!(15.5).into())
        );
    }

    #[test]
    fn test_cast_inf_float_to_decimal() {
        assert_eq!(
            atomic::Atomic::Float(OrderedFloat(f32::INFINITY)).cast_to_decimal(),
            Err(error::Error::FOCA0002)
        );
    }

    #[test]
    fn test_cast_huge_float_to_decimal() {
        assert_eq!(
            atomic::Atomic::Float(OrderedFloat(1.0e30)).cast_to_decimal(),
            Err(error::Error::FOCA0001)
        );
    }

    #[test]
    fn test_cast_short_to_short() {
        assert_eq!(
            atomic::Atomic::Integer(atomic::IntegerType::Short, ibig!(15).into())
                .cast_to_short()
                .unwrap(),
            atomic::Atomic::Integer(atomic::IntegerType::Short, ibig!(15).into())
        );
    }
}
