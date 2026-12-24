//! What an item waits for that isn't an item: something outside the plan, or our own choice not to do it yet.
//!
//! An entry of `requires` is read by what it is, never by trying each shape until one fits. Text is an id, and a
//! mapping is a wait, named by its one key.

use std::fmt;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::{
    format::characters::{line_problem, one_run},
    format::units::parse_date_field,
    format::yaml::{self, Map, Value},
    plan::report::{self, Severity},
    text,
};

/// The most columns that an entry is shown in when it can't be read.
const SHOWN: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wait {
    /// Something outside the plan has to happen. The day it's expected on is a forecast, and doesn't end it.
    Event { what: String, expected: Option<Date> },
    /// We're choosing not to do it yet: until a day, or until someone lifts it.
    Hold {
        why: String,
        until: Option<Date>,
        review: Option<Date>,
    },
    /// An entry that can't be read, as it's written. Nothing says that it's over, so the item waits.
    Unread(String),
}

/// Which of the two it is: the key of its entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitKind {
    Event,
    Hold,
}

impl WaitKind {
    pub fn word(self) -> &'static str {
        self.shape().0
    }

    fn shape(self) -> Shape {
        match self {
            WaitKind::Event => EVENT,
            WaitKind::Hold => HOLD,
        }
    }

    /// The key of its text: `what`, or `why`.
    pub(crate) fn text_key(self) -> &'static str {
        self.shape().1
    }

    /// One with this text, in words; any, if there's none.
    pub(crate) fn with(self, text: &str) -> String {
        match (self, text) {
            (WaitKind::Event, "") => "an event".to_owned(),
            (WaitKind::Hold, "") => "a hold".to_owned(),
            _ => format!("{self} \"{}\"", one_run(text)),
        }
    }
}

impl fmt::Display for WaitKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

/// A kind's name, what its text is called, and the dates it may have.
type Shape = (&'static str, &'static str, &'static [&'static str]);
const EVENT: Shape = ("event", "what", &["expected"]);
const HOLD: Shape = ("hold", "why", &["until", "review"]);

fn shape_of(kind: &str) -> Option<Shape> {
    [EVENT, HOLD].into_iter().find(|(name, ..)| *name == kind)
}

impl Wait {
    /// What an entry that isn't text says, and what's wrong with it. If anything is, but for what's only worth a
    /// warning, it's left unread.
    pub(crate) fn read(entry: &Value) -> (Wait, Vec<(Severity, String)>) {
        let said = shown(entry);
        let mut problems = Vec::new();
        let read = read(entry, &mut problems);
        for (_, why) in &mut problems {
            *why = format!("requires entry '{said}' {why}");
        }
        let fine = !problems.iter().any(|(severity, _)| severity.is_error());
        (read.filter(|_| fine).unwrap_or(Wait::Unread(said)), problems)
    }

    /// None for one that can't be read.
    pub fn kind(&self) -> Option<WaitKind> {
        match self {
            Wait::Event { .. } => Some(WaitKind::Event),
            Wait::Hold { .. } => Some(WaitKind::Hold),
            Wait::Unread(_) => None,
        }
    }

    /// What it says it's for, by which it's named.
    pub fn text(&self) -> &str {
        match self {
            Wait::Event { what: text, .. } | Wait::Hold { why: text, .. } | Wait::Unread(text) => text,
        }
    }

    /// The first day on which it no longer holds, if that's known.
    pub fn until(&self) -> Option<Date> {
        match self {
            Wait::Hold { until, .. } => *until,
            _ => None,
        }
    }
}

/// An entry on one line, made harmless and cut short.
fn shown(entry: &Value) -> String {
    text::fit(&one_run(&yaml::render(entry)), SHOWN)
}

fn read(entry: &Value, problems: &mut Vec<(Severity, String)>) -> Option<Wait> {
    // None of it stops the plan from being read: the item waits, and `check` fails.
    let mut error = |why: String| problems.push((Severity::Slip, why));
    let Some(map) = entry.as_map() else {
        error(
            "is neither an id nor a wait, which is 'event:' or 'hold:' with what it's for on the lines under it"
                .to_owned(),
        );
        return None;
    };
    let mut kinds = map.iter();
    let (Some((kind, value)), None) = (kinds.next(), kinds.next()) else {
        error("must have one key, its kind: event or hold".to_owned());
        return None;
    };
    let kind = kind.to_string();
    let Some((_, said, dates)) = shape_of(&kind) else {
        let names = [EVENT.0, HOLD.0];
        let meant = text::closest(&kind, &names).map(|m| format!("; did you mean {m}?"));
        error(format!(
            "is of a kind that isn't known; it's event or hold{}",
            meant.unwrap_or_default()
        ));
        return None;
    };
    let Some(map) = value.as_map() else {
        error(format!("must say what it is on a line under it, like '{said}: \"…\"'"));
        return None;
    };
    match map.get(said) {
        None | Some(Value::Null) => error(format!("needs '{said}'")),
        Some(Value::Str(t)) if t.trim().is_empty() => error(format!("has an empty '{said}'")),
        Some(Value::Str(t)) => line_problem(t)
            .into_iter()
            .for_each(|why| error(format!("'{said}' {why}"))),
        Some(_) => error(format!("needs text for '{said}'")),
    }
    let mut date = |key: &'static str| {
        let value = map.get(key).filter(|v| **v != Value::Null)?;
        parse_date_field(value, key).map_err(|e| error(e.to_string())).ok()
    };
    let read = {
        let text = map.get(said).and_then(Value::as_str).unwrap_or_default().to_owned();
        if kind == EVENT.0 {
            Wait::Event {
                what: text,
                expected: date("expected"),
            }
        } else {
            Wait::Hold {
                why: text,
                until: date("until"),
                review: date("review"),
            }
        }
    };
    unknown_keys(map, said, dates, problems);
    Some(read)
}

fn unknown_keys(map: &Map, said: &str, dates: &[&str], problems: &mut Vec<(Severity, String)>) {
    let known: Vec<&str> = std::iter::once(said).chain(dates.iter().copied()).collect();
    for key in map.unknown_keys(&known) {
        // `{what: Acme, Inc}` is two keys.
        problems.push(if map.get(&key).is_none_or(|v| *v == Value::Null) {
            let why = format!("has '{key}' with no value; text with a comma in it has to be quoted");
            (Severity::Slip, why)
        } else {
            let (severity, why) = report::unknown("key", &key, &known);
            (severity, format!("has an {why}"))
        });
    }
}

/// The kind of an entry that isn't text, and what it says it's for, by which two versions of it are known as one.
pub(crate) fn named(entry: &Value) -> Option<(String, Option<&str>)> {
    let (kind, value) = entry.as_map()?.iter().next()?;
    let said = shape_of(&kind.to_string()).and_then(|(_, said, _)| value.as_map()?.get(said)?.as_str());
    Some((kind.to_string(), said))
}

impl fmt::Display for Wait {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Wait::Event { what, expected } => {
                write!(f, "event \"{}\"", one_run(what))?;
                expected.map_or(Ok(()), |day| write!(f, " expected {day}"))
            }
            Wait::Hold { why, until, review } => {
                write!(f, "hold \"{}\"", one_run(why))?;
                until.map_or(Ok(()), |day| write!(f, " until {day}"))?;
                review.map_or(Ok(()), |day| write!(f, " to review {day}"))
            }
            Wait::Unread(said) => write!(f, "what can't be read: {said}"),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn read(entry: &str) -> (Wait, Vec<String>) {
        let (wait, problems) = Wait::read(&yaml::load(entry).unwrap());
        let said = |(severity, why): (Severity, String)| format!("{severity:?}: {why}");
        (wait, problems.into_iter().map(said).collect())
    }

    #[test]
    fn each_kind_is_read_by_its_key() {
        let day = |d: &str| Some(d.parse().unwrap());
        for entry in [
            "event: {what: \"a, b\", expected: 2027-03-03}",
            "event:\n  expected: '2027-03-03'\n  what: a, b",
        ] {
            let want = Wait::Event {
                what: "a, b".into(),
                expected: day("2027-03-03"),
            };
            assert_eq!(read(entry), (want, vec![]));
        }
        let want = Wait::Hold {
            why: "embargo".into(),
            until: None,
            review: day("2027-02-01"),
        };
        assert_eq!(read("hold: {why: embargo, until:, review: 2027-02-01}"), (want, vec![]));
    }

    #[test]
    fn what_cannot_be_read_is_kept_and_told() {
        for (entry, why) in [
            ("[a]", "is neither an id nor a wait"),
            ("~", "is neither an id nor a wait"),
            ("{}", "must have one key"),
            ("{event: {what: a}, hold: {why: b}}", "must have one key"),
            ("evnt: {what: a}", "did you mean event?"),
            ("team: {id: T1}", "is of a kind that isn't known; it's event or hold"),
            (
                "event: a",
                r#"must say what it is on a line under it, like 'what: "…"'"#,
            ),
            ("event: {why: a}", "needs 'what'"),
            ("event: {what: ' '}", "has an empty 'what'"),
            ("event: {what: [a]}", "needs text for 'what'"),
            ("event: {what: \"a\\nb\"}", "'what' must be one line"),
            ("event: {what: a, expected: soon}", "expected"),
            ("hold: {why: a, until: 2027-02-30}", "until"),
            ("event: {what: Acme, Inc}", "has 'Inc' with no value"),
            ("hold: {why: a, untill: 2027-02-03}", "did you mean until?"),
        ] {
            let (wait, problems) = read(entry);
            assert!(matches!(wait, Wait::Unread(_)), "{entry}: {wait:?}");
            assert!(problems.iter().any(|p| p.contains(why)), "{entry}: {problems:?}");
        }
    }

    #[test]
    fn a_key_that_may_be_newer_is_only_warned_of() {
        let (wait, problems) = read("event: {what: a, contact: ben}");
        assert!(matches!(wait, Wait::Event { .. }));
        assert!(
            problems.len() == 1 && problems.iter().all(|p| p.starts_with("Warning")),
            "{problems:?}"
        );
    }
}
