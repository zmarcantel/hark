//! Durations, estimates and dates: the parts of the format that are not plain strings.

use std::{ops::Add, str::FromStr};

use jiff::{ToSpan, civil::Date};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    format::item::Status,
    format::yaml::{Map, Value},
    text,
};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UnitError {
    #[error("'{0}' is not a duration: use weeks, days, and hours in that order, like 1w2d or 1d4h")]
    NotADuration(String),
    #[error("'{0}' is longer than 5200w, a hundred years")]
    TooLong(String),
    #[error("'{0}' is not a date like 2027-02-26")]
    NotADate(String),
    #[error("{date} isn't a real date: {why}")]
    NoSuchDay { date: String, why: String },
    #[error("'estimate' must be a mapping, like {{total: 3d, remaining: 1d4h}}")]
    EstimateShape,
    #[error("'estimate' has unknown key(s): {0}")]
    EstimateKeys(String),
    #[error("'estimate' needs a 'total'")]
    NoTotal,
    #[error("estimate '{0}' needs a unit, like 3d or 4h")]
    NoUnit(&'static str),
    #[error("estimate 'total' must be more than zero")]
    ZeroTotal,
    #[error("'{field}' must be a date like 2027-02-26, not '{value}'")]
    DateField { field: &'static str, value: String },
    #[error("'{field}': {source}")]
    Field {
        field: &'static str,
        source: Box<UnitError>,
    },
}

/// Working time.
#[derive(Debug, Clone, Copy, Default, PartialEq, PartialOrd)]
pub struct Hours(pub f64);

impl Hours {
    pub fn is_zero(self) -> bool {
        self.0 <= 0.0
    }
}

impl Add for Hours {
    type Output = Hours;

    fn add(self, other: Hours) -> Hours {
        Hours(self.0 + other.0)
    }
}

/// A duration as it's written, such as `2w`, `1d4h` or `1.5d`. How many hours that is depends on the
/// plan's work week.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Duration {
    weeks: f64,
    days: f64,
    hours: f64,
}

impl Duration {
    /// A hundred years, in weeks of five days of eight hours.
    const LONGEST: f64 = 5200.0;

    pub fn is_zero(self) -> bool {
        self.weeks + self.days + self.hours <= 0.0
    }
}

impl FromStr for Duration {
    type Err = UnitError;

    fn from_str(given: &str) -> Result<Self, UnitError> {
        let bad = || UnitError::NotADuration(given.to_owned());
        let mut rest = given;
        let mut out = Duration::default();
        for (unit, part) in [('w', &mut out.weeks), ('d', &mut out.days), ('h', &mut out.hours)] {
            let Some((number, after)) = rest.split_once(unit) else {
                continue;
            };
            let (whole, fraction) = number.split_once('.').unwrap_or((number, "0"));
            let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
            if !digits(whole) || !digits(fraction) {
                return Err(bad());
            }
            *part = number.parse::<f64>().map_err(|_| bad())?;
            rest = after;
        }
        if given.is_empty() || !rest.is_empty() {
            return Err(bad());
        }
        if out.weeks + out.days / 5.0 + out.hours / 40.0 > Self::LONGEST {
            return Err(UnitError::TooLong(given.to_owned()));
        }
        Ok(out)
    }
}

/// When a plan's people work: how long a day of it is, and on which days of the week.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkWeek {
    day: f64,
    /// From Monday. At least one.
    worked: [bool; 7],
}

impl Default for WorkWeek {
    fn default() -> WorkWeek {
        WorkWeek {
            day: 8.0,
            worked: [true, true, true, true, true, false, false],
        }
    }
}

impl WorkWeek {
    pub(crate) const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

    /// None unless the day has some hours, and no more than there are, and one at least is worked.
    pub fn new(hours_in_a_day: f64, worked: [bool; 7]) -> Option<WorkWeek> {
        (hours_in_a_day > 0.0 && hours_in_a_day <= 24.0 && worked.contains(&true)).then_some(WorkWeek {
            day: hours_in_a_day,
            worked,
        })
    }

    /// The same, but for a day's length or which are worked, where they're given and can be.
    pub(crate) fn but(&self, hours_in_a_day: Option<f64>, worked: Option<[bool; 7]>) -> WorkWeek {
        WorkWeek::new(hours_in_a_day.unwrap_or(self.day), worked.unwrap_or(self.worked)).unwrap_or(*self)
    }

    /// With the days that another week has worked too.
    pub(crate) fn and_days_of(&self, other: &WorkWeek) -> WorkWeek {
        let mut worked = self.worked;
        worked
            .iter_mut()
            .zip(other.worked)
            .for_each(|(day, other)| *day |= other);
        WorkWeek { worked, ..*self }
    }

    /// How many days are worked in a week.
    fn many(&self) -> u8 {
        self.worked.iter().map(|w| u8::from(*w)).sum()
    }

    pub fn day(&self) -> Hours {
        Hours(self.day)
    }

    pub fn days_in(&self, hours: Hours) -> f64 {
        hours.0 / self.day
    }

    pub fn hours(&self, duration: Duration) -> Hours {
        Hours((duration.weeks * f64::from(self.many()) + duration.days) * self.day + duration.hours)
    }

    /// Hours as a duration is written, the largest units first and whole numbers where possible: 12 hours
    /// is `1d4h` where a day is 8.
    pub fn show(&self, hours: Hours) -> String {
        let hundredths = |n: f64| (n * 100.0).round() / 100.0;
        let hours = hundredths(hours.0); // before splitting, so 7.999 is a day and not 8h
        if hours <= 0.0 {
            return "0h".to_owned();
        }
        let whole = |n: f64| (n + 1e-9).floor();
        let week = self.day * f64::from(self.many());
        let weeks = whole(hours / week);
        let rest = hours - weeks * week;
        let days = whole(rest / self.day);
        let rest = hundredths(rest - days * self.day);
        [(weeks, 'w'), (days, 'd'), (rest, 'h')]
            .into_iter()
            .filter(|(n, _)| *n > 0.0)
            .map(|(n, unit)| format!("{n}{unit}"))
            .collect()
    }

    // -- dates ---------------------------------------------------------------------------------

    pub(crate) fn is_worked(&self, date: Date) -> bool {
        usize::try_from(weekday(date))
            .ok()
            .and_then(|n| self.worked.get(n))
            .copied()
            .unwrap_or(false)
    }

    /// The day itself if it's worked, or the nearest after it that is (`step` 1) or before it (-1).
    fn nearest(&self, date: Date, step: i64) -> Date {
        (0..7)
            .map(|n| days_after(date, n * step))
            .find(|d| self.is_worked(*d))
            .unwrap_or(date)
    }

    pub fn first_day(&self, from: Date) -> Date {
        self.nearest(from, 1)
    }

    /// The last day that can be worked before something due is late: due on a Sunday, the Friday.
    pub fn last_day(&self, due: Date) -> Date {
        self.nearest(due, -1)
    }

    /// The working day `n` working days after `day`. Constant time: a plan of thousands of items asks
    /// this for every bar, often months out.
    pub fn days_on(&self, day: Date, n: i64) -> Date {
        if n <= 0 {
            return day;
        }
        // From a day that isn't worked, the next that is counts as one.
        let (day, n) = if self.is_worked(day) {
            (day, n)
        } else {
            (self.first_day(day), n - 1)
        };
        // From one that is, each week's worth of them is exactly one calendar week.
        let many = i64::from(self.many());
        let day = days_after(day, (n / many).saturating_mul(7));
        (0..n % many).fold(day, |day, _| self.first_day(days_after(day, 1)))
    }

    /// How many working days fall after `start`, up to and including `end`. Constant time.
    pub fn days_until(&self, start: Date, end: Date) -> i64 {
        let days = days_between(start, end);
        if days <= 0 {
            return 0;
        }
        let rest: i64 = (1..=days % 7)
            .map(|n| i64::from(self.is_worked(days_after(start, n))))
            .sum();
        days / 7 * i64::from(self.many()) + rest
    }
}

/// An item's estimate, with its durations as the file writes them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Estimate {
    total: Duration,
    /// None when the file leaves it out, meaning all of `total`.
    remaining: Option<Duration>,
    pub raw_total: String,
    pub raw_remaining: Option<String>,
}

impl Estimate {
    pub fn total(&self, week: &WorkWeek) -> Hours {
        week.hours(self.total)
    }

    /// Time still to do. A done or dropped item has none, whatever its file says.
    pub fn left(&self, status: Status, week: &WorkWeek) -> Hours {
        if status.is_open() {
            week.hours(self.remaining.unwrap_or(self.total))
        } else {
            Hours(0.0)
        }
    }

    /// The work has outgrown its estimate.
    pub fn over(&self, week: &WorkWeek) -> bool {
        self.remaining.is_some_and(|r| week.hours(r) > week.hours(self.total))
    }

    pub fn parse(value: &Value) -> Result<Self, UnitError> {
        let map = value.as_map().ok_or(UnitError::EstimateShape)?;
        let unknown = map.unknown_keys(&["total", "remaining"]);
        if !unknown.is_empty() {
            return Err(UnitError::EstimateKeys(unknown.join(", ")));
        }
        let raw_total = raw(map, "total")?.ok_or(UnitError::NoTotal)?;
        let raw_remaining = raw(map, "remaining")?;
        let total: Duration = raw_total.parse()?;
        if total.is_zero() {
            return Err(UnitError::ZeroTotal);
        }
        let remaining = raw_remaining.map(str::parse).transpose()?;
        Ok(Estimate {
            total,
            remaining,
            raw_total: raw_total.to_owned(),
            raw_remaining: raw_remaining.map(str::to_owned),
        })
    }
}

fn raw<'m>(map: &'m Map, key: &'static str) -> Result<Option<&'m str>, UnitError> {
    let bare = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    map.get(key)
        .map(|v| v.as_str().filter(|t| !bare(t)).ok_or(UnitError::NoUnit(key)))
        .transpose()
}

/// A date written the one way hark takes, of the many ISO 8601 allows.
pub(crate) fn parse_date(given: &str) -> Result<Date, UnitError> {
    let shaped = given.len() == 10
        && given.bytes().enumerate().all(|(n, b)| {
            if n == 4 || n == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    if !shaped {
        return Err(UnitError::NotADate(given.to_owned()));
    }
    let number = |from, to| text::slice(given, from, to).parse::<i16>().unwrap_or(0);
    let (year, month, day) = (number(0, 4), number(5, 7), number(8, 10));
    if year > 0
        && let Ok(date) = Date::new(year, month as i8, day as i8)
    {
        return Ok(date);
    }
    let why = match (year, Date::new(year, month as i8, 1)) {
        (0, _) => "years start at 1".to_owned(),
        (_, Err(_)) => "months go from 01 to 12".to_owned(),
        (_, Ok(first)) => format!("{} {year} has {} days", first.strftime("%B"), first.days_in_month()),
    };
    Err(UnitError::NoSuchDay {
        date: given.to_owned(),
        why,
    })
}

/// A date field, such as `due`, quoted or not.
pub(crate) fn parse_date_field(value: &Value, field: &'static str) -> Result<Date, UnitError> {
    match parse_date(value.as_str().unwrap_or_default()) {
        Err(UnitError::NotADate(_)) => Err(UnitError::DateField {
            field,
            value: value.to_string(),
        }),
        other => other.map_err(|e| UnitError::Field {
            field,
            source: Box::new(e),
        }),
    }
}

/// `days` after a date, or before it if negative; the date itself at the calendar's ends.
pub(crate) fn days_after(date: Date, days: i64) -> Date {
    date.saturating_add(days.clamp(-4_000_000, 4_000_000).days())
}

/// How many days `later` is after `earlier`.
pub(crate) fn days_between(earlier: Date, later: Date) -> i64 {
    earlier.until(later).map_or(0, |span| i64::from(span.get_days()))
}

/// Days since Monday: 0 to 6.
pub fn weekday(date: Date) -> i64 {
    i64::from(date.weekday().to_monday_zero_offset())
}

/// The sum over an item's live children, each counted by its estimate or its own roll-up.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rollup {
    pub total: Hours,
    pub left: Hours,
    /// How much of what's left is held by an event or a hold.
    pub waiting: Hours,
    /// Items whose estimates were counted.
    pub estimated: usize,
    /// Open work with no estimate, counted but not sized.
    pub unestimated: usize,
    /// Open decisions, which have no size: someone just has to answer them.
    pub decisions: usize,
}

impl Rollup {
    /// What there is to say of it, as `1d left of 3d, 2 items not estimated, 1 decision`; None when
    /// nothing, as when everything under an item is finished and none of it was estimated.
    pub fn describe(&self, week: &WorkWeek) -> Option<String> {
        let mut parts = Vec::new();
        if self.estimated > 0 {
            parts.push(format!("{} left of {}", week.show(self.left), week.show(self.total)));
            if self.waiting.0 > 0.0 {
                parts.push(format!("{} of it waiting", week.show(self.waiting)));
            }
        }
        if self.unestimated > 0 {
            parts.push(format!("{} not estimated", text::count(self.unestimated, "item")));
        }
        if self.decisions > 0 {
            parts.push(text::count(self.decisions, "decision"));
        }
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

impl Add for Rollup {
    type Output = Rollup;

    fn add(self, other: Rollup) -> Rollup {
        Rollup {
            total: self.total + other.total,
            left: self.left + other.left,
            waiting: self.waiting + other.waiting,
            estimated: self.estimated + other.estimated,
            unestimated: self.unestimated + other.unestimated,
            decisions: self.decisions + other.decisions,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn durations_read_and_print() {
        let week = WorkWeek::default();
        for (given, hours, printed) in [
            ("2w", 80.0, "2w"),
            ("1d4h", 12.0, "1d4h"),
            ("1.5d", 12.0, "1d4h"),
            ("0h", 0.0, "0h"),
            ("9d", 72.0, "1w4d"),
        ] {
            let read = week.hours(given.parse().unwrap());
            assert_eq!((read.0, week.show(read).as_str()), (hours, printed));
        }
        assert_eq!(week.show(Hours(7.999)), "1d");
        assert_eq!(week.show(Hours(2.25)), "2.25h");
        for bad in ["", "3", "d", "4h1d", "1d 4h", "-1d", "1.d", ".5d", "1D", "5201w"] {
            assert!(bad.parse::<Duration>().is_err(), "{bad}");
        }
    }

    #[test]
    fn a_week_is_as_long_as_the_plan_says() {
        let short = WorkWeek::new(7.6, [true, true, false, true, true, false, false]).unwrap();
        let week = short.hours("1w".parse().unwrap());
        assert!((week.0 - 30.4).abs() < 1e-9);
        assert_eq!(
            (short.show(week), short.show(short.hours("5d".parse().unwrap()))),
            ("1w".to_owned(), "1w1d".to_owned())
        );
        assert!(WorkWeek::new(0.0, [true; 7]).is_none() && WorkWeek::new(25.0, [true; 7]).is_none());
        assert!(WorkWeek::new(8.0, [false; 7]).is_none() && WorkWeek::new(f64::NAN, [true; 7]).is_none());
    }

    /// Against counting the days one by one, for every week there can be.
    #[test]
    fn working_days_are_counted() {
        let start = jiff::civil::date(2026, 12, 14);
        for mask in 1..128_u8 {
            let week = WorkWeek::new(8.0, std::array::from_fn(|n| mask & (1 << n) != 0)).unwrap();
            for from in (0..7).map(|n| days_after(start, n)) {
                let worked: Vec<Date> = (1..60)
                    .map(|n| days_after(from, n))
                    .filter(|d| week.is_worked(*d))
                    .collect();
                for (n, day) in worked.iter().enumerate() {
                    let n = i64::try_from(n + 1).unwrap();
                    assert_eq!(
                        (week.days_on(from, n), week.days_until(from, *day)),
                        (*day, n),
                        "{mask:b} {from}"
                    );
                }
                assert_eq!(week.days_on(from, 0), from);
                let next = if week.is_worked(from) {
                    from
                } else {
                    *worked.first().unwrap()
                };
                assert_eq!(week.first_day(from), next);
                assert!(week.is_worked(week.last_day(from)) && week.days_until(week.last_day(from), from) == 0);
            }
            assert_eq!(week.days_on(start, i64::MAX), Date::MAX);
        }
    }

    #[test]
    fn dates_say_why_they_cannot_be() {
        assert_eq!(
            parse_date("2026-13-01").unwrap_err().to_string(),
            "2026-13-01 isn't a real date: months go from 01 to 12"
        );
        assert_eq!(
            parse_date("2026-02-30").unwrap_err().to_string(),
            "2026-02-30 isn't a real date: February 2026 has 28 days"
        );
        assert_eq!(
            parse_date("0000-02-30").unwrap_err().to_string(),
            "0000-02-30 isn't a real date: years start at 1"
        );
        assert!(parse_date("2026-2-3").is_err());
    }
}
