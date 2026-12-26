//! What's handed off and not taken up: who had it, since when, and why.
//!
//! Its own text says, in the last line under `## Handoffs`. Someone may have handed it off by changing the file, and
//! written no line, or left one from an earlier round. Then it's since a commit first had it so, which may have been a
//! while after.

use std::collections::HashMap;

use jiff::civil::Date;
use serde::Serialize;

use super::gitlog;
use crate::{
    format::{front::Field, item::Status, parse, units::days_between},
    plan::{Item, Plan},
    show::style::{Line, Style},
    text,
};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Handed {
    /// Whoever had it, by their handles or a team's name.
    pub from: Vec<String>,
    pub why: Option<String>,
    /// None if that isn't in history yet, or can't be told.
    pub since: Option<Date>,
    pub days: Option<i64>,
    /// Whether it may have been longer.
    pub at_least: bool,
}

impl Handed {
    /// `from carla, 3 days: breaks on Safari`
    pub fn words(&self) -> String {
        let from = (!self.from.is_empty()).then(|| format!("from {}", text::join(&self.from, ", ")));
        let least = if self.at_least { "at least " } else { "" };
        let days = self.days.and_then(|d| usize::try_from(d).ok()).map(|days| match days {
            0 => "today".to_owned(),
            days => format!("{least}{}", text::count(days, "day")),
        });
        let said = text::join(from.into_iter().chain(days), ", ");
        match &self.why {
            Some(why) if said.is_empty() => why.clone(),
            Some(why) => format!("{said}: {why}"),
            None => said,
        }
    }

    pub fn line(&self) -> Line {
        let words = self.words();
        if words.is_empty() {
            Line::default()
        } else {
            Line::plain("  ").with(Style::DIM, words)
        }
    }
}

/// What an item's own text says of how it was handed to whoever has it now, if it does.
pub fn said(plan: &Plan, item: &Item) -> Option<Handed> {
    let is_to = |to: &[String]| {
        let has = |name: &String| item.assignees.iter().any(|h| h.as_str() == name);
        to.len() == item.assignees.len() && to.iter().all(has)
    };
    let said = plan.handoff(item).filter(|h| is_to(&h.to))?;
    Some(Handed {
        from: said.from,
        why: said.why,
        since: Some(said.on),
        days: Some(days_between(said.on, plan.today).max(0)),
        at_least: false,
    })
}

/// For each of these that's handed off, how that came about, from history where it doesn't say.
pub fn handed(plan: &Plan, items: &[&Item]) -> Vec<Handed> {
    let mut out: Vec<Handed> = Vec::new();
    let mut unsaid: Vec<(usize, String)> = Vec::new();
    for item in items {
        let said = said(plan, item);
        if said.is_none() && item.status == Status::HandedOff {
            unsaid.push((out.len(), item.place.to_string()));
        }
        out.push(said.unwrap_or_default());
    }
    let places: Vec<&str> = unsaid.iter().map(|(_, place)| place.as_str()).collect();
    for ((at, _), since) in unsaid.iter().zip(since(plan, &places)) {
        if let (Some(one), Some(since)) = (out.get_mut(*at), since) {
            one.since = Some(since);
            one.days = Some(days_between(since, plan.today).max(0));
            one.at_least = true;
        }
    }
    out
}

/// For each file, the day of the last commit that made it handed off.
fn since(plan: &Plan, places: &[&str]) -> Vec<Option<Date>> {
    let nothing = || vec![None; places.len()];
    if places.is_empty() {
        return Vec::new();
    }
    let Ok(changes) = plan.history.changes_to(places) else {
        return nothing();
    };
    let names = changes
        .iter()
        .flatten()
        .flat_map(|c| [c.was.as_deref(), c.now.as_deref()]);
    let mut names: Vec<&str> = names.flatten().collect();
    names.sort_unstable();
    names.dedup();
    let Ok(held) = plan.history.contents(&names) else {
        return nothing();
    };
    let is_handed = |data: Option<Vec<u8>>| {
        let front = parse::loosely(&data.unwrap_or_default()).0;
        front.get(Field::Status).and_then(|s| s.as_str()) == Some(Status::HandedOff.word())
    };
    let held: HashMap<&str, bool> = names.into_iter().zip(held.into_iter().map(is_handed)).collect();
    let was = |name: &Option<String>| name.as_deref().and_then(|n| held.get(n)).copied().unwrap_or(false);
    let first = |changes: &Vec<super::FileChange>| {
        let made = changes.iter().find(|c| was(&c.now) && !was(&c.was)); // the newest is first
        made.map(|c| gitlog::date_of(c.at, &plan.zone))
    };
    changes.iter().map(first).collect()
}
