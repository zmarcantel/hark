//! The days that someone works, along a schedule's own.
//!
//! A schedule counts working hours from its first day. Someone who works fewer hours, or not on all of its days, gets
//! through less than that: a part-time day is spread over the whole of one, and a day away goes by with nothing done.

use jiff::civil::Date;

use crate::{
    format::units::{Hours, WorkWeek, days_after},
    people::{Days, Person},
};

/// What adding tenths of hours can leave over, in days.
const DUST: f64 = 1e-9;

/// Someone's working days, from a schedule's first day on.
#[derive(Debug, Clone)]
struct Calendar {
    /// The schedule's days, which have all of theirs among them.
    axis: WorkWeek,
    first: Date,
    own: WorkWeek,
    /// In order, with none that meet.
    away: Vec<Days>,
    left: Option<Date>,
}

/// How work goes for someone. All times are the schedule's, in its hours from its first day.
#[derive(Debug, Clone, Default)]
pub(super) struct Pace(Option<Calendar>); // none for one who works just as the schedule has it

/// Days in order, as few as say the same.
fn merged(days: &[Days]) -> Vec<Days> {
    let mut sorted = days.to_vec();
    sorted.sort_by_key(|d| (d.first, d.last));
    let mut out: Vec<Days> = Vec::new();
    for days in sorted {
        match out.last_mut().filter(|before| days.first <= before.last) {
            Some(before) => before.last = before.last.max(days.last),
            None => out.push(days),
        }
    }
    out
}

/// The week that someone works, where the project's is this. The project's too, if theirs says nothing.
pub(super) fn week_of(person: &Person, project: &WorkWeek) -> WorkWeek {
    project.but(person.work.hours_per_day, person.work.days)
}

/// Whether someone works other than as the project does, from a day on.
pub(super) fn is_apart(person: &Person, project: &WorkWeek, today: Date) -> bool {
    week_of(person, project) != *project || person.left.is_some() || person.away.iter().any(|d| d.last >= today)
}

impl Pace {
    /// For someone, or for anyone at all, along a schedule from `today` on these days.
    pub(super) fn new(person: Option<&Person>, project: &WorkWeek, axis: &WorkWeek, today: Date) -> Pace {
        if axis == project && person.is_none_or(|p| !is_apart(p, project, today)) {
            return Pace(None);
        }
        Pace(Some(Calendar {
            axis: *axis,
            first: axis.first_day(today),
            own: person.map_or(*project, |p| week_of(p, project)),
            away: person.map(|p| merged(&p.away)).unwrap_or_default(),
            left: person.and_then(|p| p.left),
        }))
    }

    /// Whether they'll be working at some time, and not only later.
    pub(super) fn is_on(&self, at: f64) -> bool {
        self.0.is_none() || self.on_from(at).is_some_and(|from| from <= at + DUST)
    }

    pub(super) fn is_leaving(&self) -> bool {
        self.0.as_ref().is_some_and(|theirs| theirs.left.is_some())
    }

    /// The first time from this one on that they work; None once they've left.
    pub(super) fn on_from(&self, at: f64) -> Option<f64> {
        match &self.0 {
            None => Some(at),
            Some(theirs) => theirs.when(theirs.done_by(at)).map(|from| from.max(at)),
        }
    }

    /// When work that's begun at some time ends; None if they'd have left by then.
    pub(super) fn end(&self, start: f64, hours: f64) -> Option<f64> {
        let Some(theirs) = self.0.as_ref().filter(|_| hours > 0.0) else {
            return Some(start + hours);
        };
        let done = theirs.done_by(start) + theirs.own.days_in(Hours(hours));
        // Work that ends with a day ends on that day, not as the next begins.
        let day = ((done - DUST).ceil() - 1.0).max(0.0);
        Some(theirs.time(theirs.nth(day as i64)?, done - day))
    }

    /// For work that began at `start` and has to have ended by a time: how much later it could have begun, in hours of
    /// their own work, and when that is.
    pub(super) fn latest(&self, start: f64, end: f64, hours: f64, by: f64) -> (f64, f64) {
        let Some(theirs) = &self.0 else {
            let latest = by - (end - start);
            return (latest - start, latest);
        };
        let latest = theirs.done_by(by) - theirs.own.days_in(Hours(hours));
        let slack = (latest - theirs.done_by(start)) * theirs.own.day().0;
        (slack, theirs.when(latest.max(0.0)).unwrap_or(by))
    }
}

impl Calendar {
    /// How many days they'd work from one day up to another, without that one, if they were never away.
    fn between(&self, from: Date, to: Date) -> i64 {
        if to <= from {
            return 0;
        }
        self.own.days_until(from, to) + self.is_day(from) - self.is_day(to)
    }

    /// How many days they work from the schedule's first up to one, without that one.
    fn before(&self, day: Date) -> i64 {
        let missed = |d: &Days| self.between(d.first.max(self.first), days_after(d.last, 1).min(day));
        self.between(self.first, day) - self.away.iter().map(missed).sum::<i64>()
    }

    fn is_day(&self, day: Date) -> i64 {
        i64::from(self.own.is_worked(day))
    }

    fn works(&self, day: Date) -> bool {
        self.own.is_worked(day) && !self.away.iter().any(|d| d.first <= day && day <= d.last)
    }

    /// How many of their days' work they've done by a time.
    fn done_by(&self, at: f64) -> f64 {
        let days = self.axis.days_in(Hours(at)).max(0.0);
        let whole = (days + DUST).floor();
        let day = self.axis.days_on(self.first, whole as i64);
        let part = if self.works(day) { (days - whole).max(0.0) } else { 0.0 };
        self.before(day) as f64 + part
    }

    /// The day after so many of theirs, which is one of theirs; None once they've left.
    fn nth(&self, days: i64) -> Option<Date> {
        let mut day = self.own.days_on(self.own.first_day(self.first), days);
        for away in self.away.iter().filter(|d| d.last >= self.first) {
            if away.first > day {
                break;
            }
            let from = away.first.max(self.first);
            let missed = self.own.days_until(from, away.last) + self.is_day(from);
            day = self.own.days_on(day, missed);
        }
        self.left.is_none_or(|left| day <= left).then_some(day)
    }

    /// The time that's so far into a day.
    fn time(&self, day: Date, part: f64) -> f64 {
        (self.axis.days_until(self.first, day) as f64 + part) * self.axis.day().0
    }

    /// When they go on, with so many days' work done.
    fn when(&self, done: f64) -> Option<f64> {
        let whole = (done + DUST).floor();
        Some(self.time(self.nth(whole as i64)?, (done - whole).max(0.0)))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use jiff::civil::date;

    /// Day by day, which is slow and plain, against what's worked out at once.
    #[test]
    fn its_as_if_counted_day_by_day() {
        let monday = date(2027, 3, 1);
        let week = |hours, days: &str| WorkWeek::new(hours, WorkWeek::DAYS.map(|d| days.contains(d))).unwrap();
        let (project, all) = (week(8.0, "mon tue wed thu fri"), week(8.0, "mon tue wed thu fri sat"));
        let days = |a: i8, b: i8| Days {
            first: date(2027, 3, a),
            last: date(2027, 3, b),
        };
        for (own, axis) in [
            (week(4.0, "mon tue"), project),
            (week(6.0, "wed sat"), all),
            (project, all),
            (week(10.0, "fri"), project),
        ] {
            for away in [
                vec![],
                vec![days(1, 3)],
                vec![days(9, 12), days(2, 2)],
                vec![days(5, 6), days(6, 19)],
            ] {
                for today in (0..7).map(|n| days_after(monday, n)) {
                    let one = Calendar {
                        axis,
                        first: axis.first_day(today),
                        own,
                        away: merged(&away),
                        left: None,
                    };
                    let mut done = 0;
                    for n in 0..60 {
                        let day = axis.days_on(one.first, n);
                        let start = n as f64 * 8.0;
                        assert_eq!(one.done_by(start), f64::from(done), "{day} of {one:?}");
                        if one.works(day) {
                            assert_eq!(one.nth(i64::from(done)), Some(day), "{one:?}");
                            let pace = Pace(Some(one.clone()));
                            assert!(pace.is_on(start) && pace.is_on(start + 3.0));
                            assert_eq!(pace.end(start, own.day().0), Some(start + 8.0), "{day} of {one:?}");
                            assert_eq!(
                                pace.end(start, own.day().0 / 2.0),
                                Some(start + 4.0),
                                "{day} of {one:?}"
                            );
                            done += 1;
                        } else {
                            assert!(!Pace(Some(one.clone())).is_on(start), "{day} of {one:?}");
                        }
                    }
                }
            }
        }
    }
}
