//! What's wrong with a plan, kept by what each problem is about, so that it's always told in the
//! same order.

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
};

use serde::{Deserialize, Serialize};

use crate::{NAME, format::characters::one_line, format::ids::split_any_name, format::item::ItemId, text};

/// An error stops the plan being used; a warning doesn't. A slip is an error to `check`, and to whoever would add
/// it, but what's wrong can be left out and the rest used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Slip,
    Warning,
}

impl Severity {
    /// Whether `check` fails for it.
    pub fn is_error(self) -> bool {
        self != Severity::Warning
    }
}

/// What to say of a field or a setting that isn't known. One that's nearly the name of one that is was meant to be
/// it. Any other may be from a newer hark, and is only left out: see "How the format grows" in CONTRIBUTING.md.
pub(crate) fn unknown(what: &str, name: &str, known: &[&str]) -> (Severity, String) {
    if let Some(meant) = text::slip_of(name, known) {
        return (
            Severity::Slip,
            format!("unknown {what} '{name}'; did you mean {meant}?"),
        );
    }
    let newer = format!("a newer {NAME} may know it");
    let why = match text::closest(name, known) {
        Some(close) => format!("unknown {what} '{name}'; did you mean {close}? If not, {newer}"),
        None => format!("unknown {what} '{name}'; {newer}"),
    };
    (Severity::Warning, why)
}

/// What a problem is about. Problems are told in this order: the plan's own, then each file's, then
/// those between files.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Files,
    /// A merge stopped in this file.
    Conflict(String),
    File(String),
    Cycles,
    Duplicate(String),
    /// What an item is a duplicate of.
    DuplicateOf(ItemId),
    Inputs,
    Item(ItemId),
    Links(String),
    Order,
    Parent(ItemId),
    People(ItemId),
    Prefix,
    Requires(ItemId),
    /// What teams.yml says of others.
    TeamsFile,
    /// The teams an item names.
    Teams(ItemId),
    /// Whatever a command adds, such as check's stale work.
    Extra,
}

/// One thing that's wrong, and the file it's in.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Problem {
    pub severity: Severity,
    pub place: String,
    pub message: String,
}

impl Problem {
    /// The id in the name of the file it's in, if that's an item's.
    pub fn id(&self) -> Option<&str> {
        split_any_name(&self.place).map(|(_, id, _)| id)
    }
}

/// For a script: the file it's in, the item that file is, and what's wrong.
impl Serialize for Problem {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = to.serialize_map(Some(4))?;
        map.serialize_entry("severity", if self.severity.is_error() { "error" } else { "warning" })?;
        map.serialize_entry("file", &self.place)?;
        map.serialize_entry("item", &self.id())?;
        map.serialize_entry("message", &self.message)?;
        map.end()
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.place, self.message)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report(BTreeMap<Part, Vec<Problem>>);

impl Report {
    /// What a file says, or is called, may be in either, and neither can look like more than one line.
    pub fn add(&mut self, part: Part, severity: Severity, place: &str, message: impl Into<String>) {
        self.0.entry(part).or_default().push(Problem {
            severity,
            place: one_line(place).into_owned(),
            message: one_line(&message.into()).into_owned(),
        });
    }

    pub fn error(&mut self, part: Part, place: &str, message: impl Into<String>) {
        self.add(part, Severity::Error, place, message);
    }

    pub fn warn(&mut self, part: Part, place: &str, message: impl Into<String>) {
        self.add(part, Severity::Warning, place, message);
    }

    pub fn extend(&mut self, other: Report) {
        for (part, found) in other.0 {
            self.0.entry(part).or_default().extend(found);
        }
    }

    /// Without what's wrong with these files.
    pub(crate) fn without(mut self, places: &[&str]) -> Report {
        for found in self.0.values_mut() {
            found.retain(|p| !places.contains(&p.place.as_str()));
        }
        self
    }

    /// Just what's kept under one part.
    pub fn only(&self, part: &Part) -> Report {
        Report(
            self.0
                .get_key_value(part)
                .map(|(k, v)| (k.clone(), v.clone()))
                .into_iter()
                .collect(),
        )
    }

    /// The errors, slips among them, or the warnings.
    fn of(&self, wanted: Severity) -> impl Iterator<Item = &Problem> {
        let all = self.0.values().flatten();
        all.filter(move |p| p.severity.is_error() == wanted.is_error())
    }

    pub fn count(&self, severity: Severity) -> usize {
        self.of(severity).count()
    }

    pub fn errors(&self) -> Vec<Problem> {
        self.of(Severity::Error).cloned().collect()
    }

    /// The errors in some parts.
    pub(crate) fn errors_about(&self, wanted: impl Fn(&Part) -> bool) -> Vec<Problem> {
        let all = self
            .0
            .iter()
            .filter(|(part, _)| wanted(part))
            .flat_map(|(_, found)| found);
        all.filter(|p| p.severity.is_error()).cloned().collect()
    }

    pub fn warnings(&self) -> Vec<Problem> {
        self.of(Severity::Warning).cloned().collect()
    }
}

/// An error without ids, buckets or which open status, so the same problem still matches once its
/// file is renamed, or the open work it's about is started.
fn essence(error: &str) -> String {
    let mut out = String::with_capacity(error.len());
    let mut word = String::new();
    for c in error.chars().chain([' ']) {
        if c.is_ascii_alphanumeric() || c == '-' {
            word.push(c);
            continue;
        }
        if let Some((_, id, _)) = split_any_name(&format!("{word}.md")) {
            out.push_str("<id>");
            out.push_str(text::slice_from(&word, id.len()));
        } else if split_any_name(&format!("{word}-x.md")).is_some() {
            out.push_str("<id>");
        } else if word.len() >= 3 && out.ends_with('/') && word.bytes().all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
        {
            out.push_str("<bucket>");
        } else {
            out.push_str(if matches!(word.as_str(), "todo" | "in-progress") {
                "open"
            } else {
                &word
            });
        }
        word.clear();
        out.push(c);
    }
    out
}

/// The errors a change added. One it only reworded isn't new: each may stand for one of the same kind
/// that's gone. So a plan with errors can be changed, and made better, but never worse.
pub(crate) fn new_errors(before: &[Problem], after: &[Problem]) -> Vec<Problem> {
    let mut had: HashMap<&Problem, usize> = HashMap::new();
    for e in before {
        *had.entry(e).or_default() += 1;
    }
    let mut take = |e: &Problem| had.get_mut(e).filter(|n| **n > 0).map(|n| *n -= 1).is_some();
    let fresh: Vec<&Problem> = after.iter().filter(|e| !take(e)).collect();
    let mut gone: HashMap<String, usize> = HashMap::new();
    for (e, n) in had {
        *gone.entry(essence(&e.to_string())).or_default() += n;
    }
    fresh
        .into_iter()
        .filter(|e| {
            gone.get_mut(&essence(&e.to_string()))
                .filter(|n| **n > 0)
                .map(|n| *n -= 1)
                .is_none()
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Setting, format::front::Field, people, teams};

    /// A name that's a slip away from another would be an error to every hark that has only the other. See "How the
    /// format grows" in CONTRIBUTING.md.
    #[test]
    fn no_name_is_a_slip_away_from_another() {
        let settings: Vec<&str> = Setting::ALL.iter().map(|s| s.name()).collect();
        for names in [Field::NAMES, &people::FIELDS, &teams::FIELDS, &settings] {
            for name in names {
                let others: Vec<&str> = names.iter().copied().filter(|n| n != name).collect();
                assert_eq!(text::slip_of(name, &others), None, "{name}");
            }
        }
    }

    #[test]
    fn a_reworded_error_is_not_new() {
        let one = |place: &str, message: &str| {
            vec![Problem {
                severity: Severity::Error,
                place: place.to_owned(),
                message: message.to_owned(),
            }]
        };
        let before = one("T00001-a.md", "marked done, but T00002 is todo");
        assert!(new_errors(&before, &one("T00009-a.md", "marked done, but T00002 is in-progress")).is_empty());
        assert_eq!(new_errors(&before, &one("T00001-b.md", "something else")).len(), 1);
        let twice = [before.clone(), before.clone()].concat();
        assert_eq!(new_errors(&before, &twice).len(), 1);
    }
}
