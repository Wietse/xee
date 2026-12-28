use chrono::{Offset, TimeZone};

use crate::{atomic::Atomic, error};

/// Reject timezone offsets outside the XPath/XSD value space.
///
/// The value space is `[-PT14H, +PT14H]` at integer-minute precision. An
/// out-of-range or sub-minute offset cannot round-trip through the canonical
/// lexical form `±hh:mm`, so we reject it at the construction boundary
/// rather than producing a value that silently truncates on serialisation.
fn validate_offset(offset: Option<chrono::FixedOffset>) -> error::Result<()> {
    if let Some(offset) = offset {
        let seconds = offset.local_minus_utc();
        if seconds % 60 != 0 || seconds.abs() > 14 * 3600 {
            return Err(error::Error::FODT0003);
        }
    }
    Ok(())
}

/// How far inside the range of [`chrono::NaiveDate`] every date and dateTime
/// is, on either side. A shift by an offset moves one by less than a day, and
/// no operation makes more than two of them before it checks its result, so
/// that none leaves the range `chrono` has: past it, `chrono` panics.
const RANGE_MARGIN: chrono::Days = chrono::Days::new(2);

/// `date`, where it is one this implementation supports.
///
/// # Errors
///
/// [`error::Error::FODT0001`] for a date within [`RANGE_MARGIN`] of the end
/// of the range `chrono` has.
pub(crate) fn in_range(date: chrono::NaiveDate) -> error::Result<chrono::NaiveDate> {
    let inside = date.checked_add_days(RANGE_MARGIN).is_some()
        && date.checked_sub_days(RANGE_MARGIN).is_some();
    inside.then_some(date).ok_or(error::Error::FODT0001)
}

/// `stamp`, where its date is one this implementation supports, in UTC and
/// in its own offset: an operation reads it by either.
///
/// # Errors
///
/// [`error::Error::FODT0001`], as for [`in_range`].
pub(crate) fn stamp_in_range(
    stamp: chrono::DateTime<chrono::FixedOffset>,
) -> error::Result<chrono::DateTime<chrono::FixedOffset>> {
    local_date_time(&stamp)?;
    Ok(stamp)
}

/// The local date and time of `stamp`, which a host can give a time that has
/// none: `naive_local` panics there, and is disallowed elsewhere
/// (`clippy.toml`).
///
/// # Errors
///
/// [`error::Error::FODT0001`], as for [`stamp_in_range`].
pub(crate) fn local_date_time(
    stamp: &chrono::DateTime<chrono::FixedOffset>,
) -> error::Result<chrono::NaiveDateTime> {
    in_range(stamp.naive_utc().date())?;
    #[expect(
        clippy::disallowed_methods,
        reason = "an offset is less than a day, and the UTC date was checked"
    )]
    let local = stamp.naive_local();
    in_range(local.date())?;
    Ok(local)
}

/// `stamp` as a value, where it is one this implementation supports.
///
/// # Errors
///
/// [`error::Error::FODT0001`], as for [`in_range`].
pub(crate) fn date_time_stamp(
    stamp: chrono::DateTime<chrono::FixedOffset>,
) -> error::Result<Atomic> {
    Ok(Atomic::DateTimeStamp(stamp_in_range(stamp)?.into()))
}

/// `date` moved by `months`, back where that is negative.
///
/// # Errors
///
/// [`error::Error::FODT0001`] where `chrono` has no such date.
pub(crate) fn add_months(date: chrono::NaiveDate, months: i64) -> error::Result<chrono::NaiveDate> {
    let count = u32::try_from(months.unsigned_abs()).map_err(|_| error::Error::FODT0001)?;
    let count = chrono::Months::new(count);
    if months < 0 {
        date.checked_sub_months(count)
    } else {
        date.checked_add_months(count)
    }
    .ok_or(error::Error::FODT0001)
}

pub(crate) trait EqWithDefaultOffset: ToDateTimeStamp {
    fn eq_with_default_offset(&self, other: &Self, default_offset: chrono::FixedOffset) -> bool {
        let self_date_time_stamp = self.to_date_time_stamp(default_offset);
        let other_date_time_stamp = other.to_date_time_stamp(default_offset);
        self_date_time_stamp == other_date_time_stamp
    }
}

pub(crate) trait OrdWithDefaultOffset: ToDateTimeStamp {
    fn cmp_with_default_offset(
        &self,
        other: &Self,
        default_offset: chrono::FixedOffset,
    ) -> std::cmp::Ordering {
        let self_date_time_stamp = self.to_date_time_stamp(default_offset);
        let other_date_time_stamp = other.to_date_time_stamp(default_offset);
        self_date_time_stamp.cmp(&other_date_time_stamp)
    }
}

pub(crate) trait ToDateTimeStamp {
    fn to_date_time_stamp(
        &self,
        default_offset: chrono::FixedOffset,
    ) -> chrono::DateTime<chrono::FixedOffset>;

    fn to_naive_date_time(&self, default_offset: chrono::FixedOffset) -> chrono::NaiveDateTime {
        self.to_date_time_stamp(default_offset).naive_utc()
    }
}

impl<T> EqWithDefaultOffset for T where T: ToDateTimeStamp {}
impl<T> OrdWithDefaultOffset for T where T: ToDateTimeStamp {}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct YearMonthDuration {
    pub(crate) months: i64,
}

impl YearMonthDuration {
    pub(crate) fn new(months: i64) -> Self {
        Self { months }
    }

    pub(crate) fn years(&self) -> i64 {
        self.months / 12
    }

    pub(crate) fn months(&self) -> i64 {
        self.months % 12
    }
}

impl From<YearMonthDuration> for Atomic {
    fn from(year_month_duration: YearMonthDuration) -> Self {
        Atomic::YearMonthDuration(year_month_duration)
    }
}

/// A Duration is a combination of a [`YearMonthDuration`]` and
/// [`chrono::Duration`].
///
/// It represents `xs:duration`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Duration {
    pub(crate) year_month: YearMonthDuration,
    pub(crate) day_time: chrono::Duration,
}

impl Duration {
    pub(crate) fn new(months: i64, day_time: chrono::Duration) -> Self {
        Self {
            year_month: YearMonthDuration { months },
            day_time,
        }
    }

    pub(crate) fn from_year_month(year_month_duration: YearMonthDuration) -> Self {
        Self {
            year_month: year_month_duration,
            day_time: chrono::Duration::zero(),
        }
    }

    pub(crate) fn from_day_time(duration: chrono::Duration) -> Self {
        Self {
            year_month: YearMonthDuration { months: 0 },
            day_time: duration,
        }
    }
}

impl From<Duration> for Atomic {
    fn from(duration: Duration) -> Self {
        Atomic::Duration(duration.into())
    }
}

impl TryFrom<Atomic> for Duration {
    type Error = error::Error;

    fn try_from(a: Atomic) -> Result<Self, Self::Error> {
        match a {
            Atomic::Duration(d) => Ok(d.as_ref().clone()),
            Atomic::YearMonthDuration(d) => Ok(Duration::from_year_month(d)),
            Atomic::DayTimeDuration(d) => Ok(Duration::from_day_time(*d)),
            _ => Err(error::Error::XPTY0004),
        }
    }
}

impl TryFrom<Atomic> for chrono::Duration {
    type Error = error::Error;

    fn try_from(a: Atomic) -> Result<Self, Self::Error> {
        match a {
            Atomic::DayTimeDuration(d) => Ok(*d.as_ref()),
            _ => Err(error::Error::XPTY0004),
        }
    }
}

/// A `NaiveDateTimeWithOffset` is a combination of a [`chrono::NaiveDateTime`] and
/// an optional [`chrono::FixedOffset`].
///
/// It represents `xs:dateTime`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NaiveDateTimeWithOffset {
    pub(crate) date_time: chrono::NaiveDateTime,
    pub(crate) offset: Option<chrono::FixedOffset>,
}

impl From<NaiveDateTimeWithOffset> for chrono::DateTime<chrono::FixedOffset> {
    fn from(naive_date_time_with_offset: NaiveDateTimeWithOffset) -> Self {
        naive_date_time_with_offset.to_date_time_stamp(chrono::offset::Utc.fix())
    }
}

impl TryFrom<chrono::DateTime<chrono::FixedOffset>> for NaiveDateTimeWithOffset {
    type Error = error::Error;

    fn try_from(date_time: chrono::DateTime<chrono::FixedOffset>) -> Result<Self, Self::Error> {
        NaiveDateTimeWithOffset::new(local_date_time(&date_time)?, Some(*date_time.offset()))
    }
}

impl From<NaiveDateTimeWithOffset> for Atomic {
    fn from(date_time: NaiveDateTimeWithOffset) -> Self {
        Atomic::DateTime(date_time.into())
    }
}

impl TryFrom<Atomic> for NaiveDateTimeWithOffset {
    type Error = error::Error;

    fn try_from(a: Atomic) -> Result<Self, Self::Error> {
        match a {
            Atomic::DateTime(d) => Ok(d.as_ref().clone()),
            Atomic::DateTimeStamp(d) => (*d.as_ref()).try_into(),
            _ => Err(error::Error::XPTY0004),
        }
    }
}

impl ToDateTimeStamp for NaiveDateTimeWithOffset {
    fn to_date_time_stamp(
        &self,
        default_offset: chrono::FixedOffset,
    ) -> chrono::DateTime<chrono::FixedOffset> {
        let offset = self.offset.unwrap_or(default_offset);
        offset.from_local_datetime(&self.date_time).unwrap()
    }
}

impl NaiveDateTimeWithOffset {
    /// An `xs:dateTime` of the supported range ([`in_range`]).
    pub(crate) fn new(
        date_time: chrono::NaiveDateTime,
        offset: Option<chrono::FixedOffset>,
    ) -> error::Result<Self> {
        in_range(date_time.date())?;
        Ok(Self { date_time, offset })
    }

    /// Construct an `xs:dateTime` value, validating the timezone offset.
    ///
    /// The XPath/XSD value space limits a timezone offset to
    /// `[-PT14H, +PT14H]` at integer-minute precision. An offset outside that
    /// range, or one with a sub-minute (seconds) component that would not
    /// round-trip through the canonical lexical form, returns
    /// [`error::Error::FODT0003`] ("invalid timezone value"). A date at the end
    /// of the range this implementation has returns
    /// [`error::Error::FODT0001`].
    pub fn try_new(
        date_time: chrono::NaiveDateTime,
        offset: Option<chrono::FixedOffset>,
    ) -> error::Result<Self> {
        validate_offset(offset)?;
        Self::new(date_time, offset)
    }
}

/// A `NaiveTimeWithOffset` is a combination of a [`chrono::NaiveTime`] and
/// an optional [`chrono::FixedOffset`].
///
/// It represents `xs:time`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NaiveTimeWithOffset {
    pub(crate) time: chrono::NaiveTime,
    pub(crate) offset: Option<chrono::FixedOffset>,
}

impl TryFrom<Atomic> for NaiveTimeWithOffset {
    type Error = error::Error;

    fn try_from(a: Atomic) -> Result<Self, Self::Error> {
        match a {
            Atomic::Time(d) => Ok(d.as_ref().clone()),
            _ => Err(error::Error::XPTY0004),
        }
    }
}

impl NaiveTimeWithOffset {
    pub(crate) fn new(time: chrono::NaiveTime, offset: Option<chrono::FixedOffset>) -> Self {
        Self { time, offset }
    }

    /// Construct an `xs:time` value, validating the timezone offset.
    ///
    /// See [`NaiveDateTimeWithOffset::try_new`] for the offset constraint.
    pub fn try_new(
        time: chrono::NaiveTime,
        offset: Option<chrono::FixedOffset>,
    ) -> error::Result<Self> {
        validate_offset(offset)?;
        Ok(Self::new(time, offset))
    }
}

impl ToDateTimeStamp for NaiveTimeWithOffset {
    fn to_date_time_stamp(
        &self,
        default_offset: chrono::FixedOffset,
    ) -> chrono::DateTime<chrono::FixedOffset> {
        let offset = self.offset.unwrap_or(default_offset);
        // https://www.w3.org/TR/xpath-functions-31/#func-subtract-times
        let date_time = chrono::NaiveDate::from_ymd_opt(1972, 12, 31)
            .unwrap()
            .and_time(self.time);
        offset.from_local_datetime(&date_time).unwrap()
    }
}

impl From<NaiveTimeWithOffset> for Atomic {
    fn from(time: NaiveTimeWithOffset) -> Self {
        Atomic::Time(time.into())
    }
}

/// A `NaiveDateWithOffset` is a combination of a [`chrono::NaiveDate`] and
/// an optional [`chrono::FixedOffset`].
///
/// It represents `xs:date`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NaiveDateWithOffset {
    pub(crate) date: chrono::NaiveDate,
    pub(crate) offset: Option<chrono::FixedOffset>,
}

impl TryFrom<Atomic> for NaiveDateWithOffset {
    type Error = error::Error;

    fn try_from(a: Atomic) -> Result<Self, Self::Error> {
        match a {
            Atomic::Date(d) => Ok(d.as_ref().clone()),
            _ => Err(error::Error::XPTY0004),
        }
    }
}

impl NaiveDateWithOffset {
    /// An `xs:date` of the supported range ([`in_range`]).
    pub(crate) fn new(
        date: chrono::NaiveDate,
        offset: Option<chrono::FixedOffset>,
    ) -> error::Result<Self> {
        let date = in_range(date)?;
        Ok(Self { date, offset })
    }

    /// Construct an `xs:date` value, validating the timezone offset.
    ///
    /// See [`NaiveDateTimeWithOffset::try_new`] for the offset constraint.
    pub fn try_new(
        date: chrono::NaiveDate,
        offset: Option<chrono::FixedOffset>,
    ) -> error::Result<Self> {
        validate_offset(offset)?;
        Self::new(date, offset)
    }
}

impl ToDateTimeStamp for NaiveDateWithOffset {
    fn to_date_time_stamp(
        &self,
        default_offset: chrono::FixedOffset,
    ) -> chrono::DateTime<chrono::FixedOffset> {
        let offset = self.offset.unwrap_or(default_offset);
        let date_time = self.date.and_hms_opt(0, 0, 0).unwrap();
        offset.from_local_datetime(&date_time).unwrap()
    }
}

impl From<NaiveDateWithOffset> for Atomic {
    fn from(date: NaiveDateWithOffset) -> Self {
        Atomic::Date(date.into())
    }
}

/// A `GYearMonth` is a combination of a year and a month, and an optional
/// [`chrono::FixedOffset`].
///
/// It represents `xs:gYearMonth`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GYearMonth {
    pub(crate) year: i32,
    pub(crate) month: u32,
    pub(crate) offset: Option<chrono::FixedOffset>,
}

impl GYearMonth {
    pub(crate) fn new(year: i32, month: u32, offset: Option<chrono::FixedOffset>) -> Self {
        Self {
            year,
            month,
            offset,
        }
    }
}

impl From<GYearMonth> for Atomic {
    fn from(g_year_month: GYearMonth) -> Self {
        Atomic::GYearMonth(g_year_month.into())
    }
}

/// A `GYear` is a combination of a year and an optional
/// [`chrono::FixedOffset`].
///
/// It represents `xs:gYear`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GYear {
    pub(crate) year: i32,
    pub(crate) offset: Option<chrono::FixedOffset>,
}

impl GYear {
    pub(crate) fn new(year: i32, offset: Option<chrono::FixedOffset>) -> Self {
        Self { year, offset }
    }
}

impl From<GYear> for Atomic {
    fn from(g_year: GYear) -> Self {
        Atomic::GYear(g_year.into())
    }
}

/// A `GMonthDay` is a combination of a month and a day, and an optional
/// [`chrono::FixedOffset`].
///
/// It represents `xs:gMonthDay`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GMonthDay {
    pub(crate) month: u32,
    pub(crate) day: u32,
    pub(crate) offset: Option<chrono::FixedOffset>,
}

impl GMonthDay {
    pub(crate) fn new(month: u32, day: u32, offset: Option<chrono::FixedOffset>) -> Self {
        Self { month, day, offset }
    }
}

impl From<GMonthDay> for Atomic {
    fn from(g_month_day: GMonthDay) -> Self {
        Atomic::GMonthDay(g_month_day.into())
    }
}

/// A `GDay` is a combination of a day and an optional
/// [`chrono::FixedOffset`].
///
/// It represents `xs:gDay`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GDay {
    pub(crate) day: u32,
    pub(crate) offset: Option<chrono::FixedOffset>,
}

impl GDay {
    pub(crate) fn new(day: u32, offset: Option<chrono::FixedOffset>) -> Self {
        Self { day, offset }
    }
}

impl From<GDay> for Atomic {
    fn from(g_day: GDay) -> Self {
        Atomic::GDay(g_day.into())
    }
}

/// A `GMonth` is a combination of a month and an optional
/// [`chrono::FixedOffset`].
///
/// It represents `xs:gMonth`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GMonth {
    pub(crate) month: u32,
    pub(crate) offset: Option<chrono::FixedOffset>,
}

impl GMonth {
    pub(crate) fn new(month: u32, offset: Option<chrono::FixedOffset>) -> Self {
        Self { month, offset }
    }
}

impl From<GMonth> for Atomic {
    fn from(g_month: GMonth) -> Self {
        Atomic::GMonth(g_month.into())
    }
}

impl From<chrono::Duration> for Atomic {
    fn from(duration: chrono::Duration) -> Self {
        Atomic::DayTimeDuration(duration.into())
    }
}

impl From<chrono::DateTime<chrono::FixedOffset>> for Atomic {
    fn from(date_time: chrono::DateTime<chrono::FixedOffset>) -> Self {
        Atomic::DateTimeStamp(date_time.into())
    }
}

#[cfg(test)]
mod tests {
    use crate::atomic::{AtomicCompare, OpGt};

    use super::*;

    // XPath/XSD: timezone offset must be in [-PT14H, +PT14H] at minute
    // precision. `try_new` rejects anything else with FODT0003.

    fn fixed(hours: i32, minutes: i32, seconds: i32) -> chrono::FixedOffset {
        let total =
            hours * 3600 + minutes.signum() * minutes.abs() * 60 + seconds.signum() * seconds.abs();
        chrono::FixedOffset::east_opt(total).unwrap()
    }

    #[test]
    fn try_new_accepts_no_offset() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
        assert!(NaiveDateWithOffset::try_new(date, None).is_ok());
    }

    #[test]
    fn try_new_accepts_offset_at_minute_precision() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
        // +05:30 (IST) — minute precision, well within ±14:00.
        assert!(NaiveDateWithOffset::try_new(date, Some(fixed(5, 30, 0))).is_ok());
        // boundary: exactly +14:00.
        assert!(NaiveDateWithOffset::try_new(date, Some(fixed(14, 0, 0))).is_ok());
        // boundary: exactly -14:00.
        assert!(NaiveDateWithOffset::try_new(date, Some(fixed(-14, 0, 0))).is_ok());
    }

    #[test]
    fn try_new_rejects_out_of_range_offset() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
        // +14:01 — one minute over.
        let err = NaiveDateWithOffset::try_new(date, Some(fixed(14, 1, 0))).unwrap_err();
        assert!(matches!(err, error::Error::FODT0003));
        // +15:00 — well over.
        let err = NaiveDateWithOffset::try_new(date, Some(fixed(15, 0, 0))).unwrap_err();
        assert!(matches!(err, error::Error::FODT0003));
    }

    #[test]
    fn try_new_rejects_sub_minute_offset() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
        // +05:30:45 — has a seconds component that the canonical lexical form
        // cannot represent, so the value would not round-trip.
        let err = NaiveDateWithOffset::try_new(date, Some(fixed(5, 30, 45))).unwrap_err();
        assert!(matches!(err, error::Error::FODT0003));
    }

    #[test]
    fn try_new_works_for_time_and_date_time_too() {
        let time = chrono::NaiveTime::from_hms_opt(12, 0, 0).unwrap();
        let date_time = chrono::NaiveDate::from_ymd_opt(2026, 5, 20)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap();
        assert!(NaiveTimeWithOffset::try_new(time, Some(fixed(5, 30, 0))).is_ok());
        assert!(NaiveTimeWithOffset::try_new(time, Some(fixed(15, 0, 0))).is_err());
        assert!(NaiveDateTimeWithOffset::try_new(date_time, Some(fixed(5, 30, 0))).is_ok());
        assert!(NaiveDateTimeWithOffset::try_new(date_time, Some(fixed(15, 0, 0))).is_err());
    }

    #[test]
    fn test_compare_dates() {
        let a_date = NaiveDateWithOffset::new(
            chrono::NaiveDate::from_ymd_opt(2004, 12, 25).unwrap(),
            Some(chrono::offset::Utc.fix()),
        )
        .unwrap();
        let b_date = NaiveDateWithOffset::new(
            chrono::NaiveDate::from_ymd_opt(2004, 12, 25).unwrap(),
            Some(chrono::FixedOffset::east_opt(60 * 60 * 7).unwrap()),
        )
        .unwrap();

        let a: Atomic = Atomic::Date(a_date.into());
        let b: Atomic = Atomic::Date(b_date.into());

        assert!(
            OpGt::atomic_compare(a.clone(), b.clone(), str::cmp, chrono::offset::Utc.fix())
                .unwrap()
        );
    }
}
