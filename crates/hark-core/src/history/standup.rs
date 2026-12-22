//! A standup: what changed since the last working day, and where things stand now.
//!
//! ```text
//! Changed        what `since` reports for the period
//! In progress    with stale work marked, and the branch each is on
//! Merged         work whose branch has merged, though it isn't done: a question to ask
//! Blocked        work someone has taken on (assigned, or yours) that is waiting on something
//! Decisions      owed, with how much each holds up
//! Up next        the first few items ready to start, yours first
//! ```
//!
//! With a person, each section keeps to the work that involves them, and Up next adds work nobody is
//! assigned to, since that is what anyone might pick up.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use serde::Serialize;

use crate::{
    format::item::{Handle, ItemId, Kind, Status},
    format::units::{WorkWeek, days_after, days_between},
    history::questions,
    history::since::{self, ChangesSince, since},
    plan::{Item, Plan},
};

const UP_NEXT: usize = 5;

/// Since the start of the last working day: Friday's, on a Monday. A date, not a number of days: a day
/// back from noon would miss yesterday morning.
pub(crate) fn default_start(week: &WorkWeek, today: Date) -> String {
    week.last_day(days_after(today, -1)).to_string()
}

#[derive(Debug)]
pub struct Standup<'p> {
    plan: &'p Plan,
    pub start: String,
    pub who: Option<String>,
    /// Or why there's none, such as no git.
    pub changed: Result<ChangesSince, since::SinceError>,
    pub in_progress: Vec<&'p Item>,
    pub stale: BTreeSet<ItemId>,
    /// The branches for each item in progress, those with open work only.
    pub branches: BTreeMap<&'p ItemId, Vec<String>>,
    /// Open, but its branch has merged.
    pub merged: Vec<(&'p Item, &'p str)>,
    pub blocked: Vec<(&'p Item, Vec<&'p Item>)>,
    pub decisions: Vec<(&'p Item, usize)>,
    pub up_next: Vec<&'p Item>,
}

impl<'p> Standup<'p> {
    /// `wanted`: whether an item is to be in it at all.
    pub fn new(plan: &'p Plan, start: Option<&str>, who: Option<&str>, wanted: &dyn Fn(&Item) -> bool) -> Standup<'p> {
        let start = start.map_or_else(|| default_start(&plan.week, plan.today), str::to_owned);
        let mine = |it: &Item| wanted(it) && who.is_none_or(|who| !it.involves(who).is_empty());
        let in_progress: Vec<&Item> = plan
            .in_order()
            .filter(|i| i.status == Status::InProgress && !i.is_milestone() && mine(i))
            .collect();
        let mut branches = BTreeMap::new();
        for item in &in_progress {
            let names = plan
                .branches()
                .into_iter()
                .flat_map(|b| b.for_item(&item.id))
                .filter(|b| !b.merged);
            let names: Vec<String> = names.map(|b| b.name.clone()).collect();
            if !names.is_empty() {
                branches.insert(&item.id, names);
            }
        }
        // Blocked work only matters here when someone is holding it; a young plan is mostly blocked.
        let held = |it: &Item| wanted(it) && who.map_or(!it.assignees.is_empty(), |who| !it.involves(who).is_empty());
        let blocked = plan
            .in_order()
            .filter(|i| i.status == Status::Todo && i.kind == Kind::Task && held(i));
        let decisions = plan
            .in_order()
            .filter(|i| i.is_decision() && i.status == Status::Todo && mine(i));
        let mut ready: Vec<&Item> = plan
            .in_order()
            .filter(|i| wanted(i) && !i.is_decision() && plan.is_ready(i))
            .collect();
        ready.sort_by_key(|i| plan.worth(i));
        let up_next: Vec<&Item> = match who {
            None => ready,
            Some(who) => {
                let (yours, others): (Vec<&Item>, Vec<&Item>) =
                    ready.into_iter().partition(|i| !i.involves(who).is_empty());
                yours
                    .into_iter()
                    .chain(others.into_iter().filter(|i| i.assignees.is_empty()))
                    .collect()
            }
        };
        let mut changed = since(plan, &start, "HEAD", None, who);
        if let Ok(report) = &mut changed {
            report.changes.retain(|c| plan.get(&c.id).is_none_or(wanted));
        }
        Standup {
            plan,
            changed,
            start,
            who: who.map(str::to_owned),
            stale: if in_progress.is_empty() {
                BTreeSet::new()
            } else {
                questions::stale(plan)
            },
            in_progress,
            branches,
            merged: crate::history::questions::perhaps_done(plan)
                .into_iter()
                .filter(|(i, _)| mine(i))
                .collect(),
            blocked: blocked
                .map(|i| (i, plan.blockers(i)))
                .filter(|(_, b)| !b.is_empty())
                .collect(),
            decisions: decisions.map(|i| (i, plan.blocks(i).len())).collect(),
            up_next: up_next.into_iter().take(UP_NEXT).collect(),
        }
    }

    /// The start as a person says it: "yesterday", "3 days ago", or as given.
    pub fn since_words(&self) -> String {
        let days = self
            .start
            .parse::<Date>()
            .ok()
            .map(|d| days_between(d, self.plan.today));
        match days.or_else(|| self.start.strip_suffix('d')?.parse().ok()) {
            Some(0) => "today".to_owned(),
            Some(1) => "yesterday".to_owned(),
            Some(n) => format!("{n} days ago"),
            None => self.start.clone(),
        }
    }

    /// No more than this many of each.
    pub fn cut_to(&mut self, most: usize) {
        if let Ok(report) = &mut self.changed {
            report.changes.truncate(most);
        }
        self.in_progress.truncate(most);
        self.merged.truncate(most);
        self.blocked.truncate(most);
        self.decisions.truncate(most);
        self.up_next.truncate(most);
    }

    pub fn data(&self) -> StandupData<'_> {
        let waiting = |blockers: &[&'p Item]| blockers.iter().map(|b| &b.id).collect();
        StandupData {
            start: &self.start,
            who: self.who.as_deref(),
            changed: self.changed.as_ref().ok(),
            changed_error: self.changed.as_ref().err().map(ToString::to_string),
            in_progress: self
                .in_progress
                .iter()
                .map(|i| Started {
                    item: brief(i),
                    stale: self.stale.contains(&i.id),
                    branches: self.branches.get(&i.id).map(Vec::as_slice).unwrap_or_default(),
                })
                .collect(),
            merged_not_done: self
                .merged
                .iter()
                .map(|(i, branch)| Merged { item: brief(i), branch })
                .collect(),
            blocked: self
                .blocked
                .iter()
                .map(|(i, b)| Blocked {
                    item: brief(i),
                    waiting_on: waiting(b),
                })
                .collect(),
            decisions: self
                .decisions
                .iter()
                .map(|(i, n)| Owed {
                    item: brief(i),
                    holds_up: *n,
                })
                .collect(),
            up_next: self.up_next.iter().map(|i| brief(i)).collect(),
        }
    }
}

/// A standup as plain data, for `--format json`.
#[derive(Debug, Serialize)]
pub struct StandupData<'s> {
    start: &'s str,
    #[serde(rename = "for")]
    who: Option<&'s str>,
    changed: Option<&'s ChangesSince>,
    changed_error: Option<String>,
    in_progress: Vec<Started<'s>>,
    merged_not_done: Vec<Merged<'s>>,
    blocked: Vec<Blocked<'s>>,
    decisions: Vec<Owed<'s>>,
    up_next: Vec<Brief<'s>>,
}

#[derive(Debug, Serialize)]
struct Brief<'s> {
    id: &'s ItemId,
    title: &'s str,
    status: Status,
    owner: Option<&'s Handle>,
    assignees: &'s [Handle],
}

fn brief(item: &Item) -> Brief<'_> {
    Brief {
        id: &item.id,
        title: &item.title,
        status: item.status,
        owner: item.owner.as_ref(),
        assignees: &item.assignees,
    }
}

#[derive(Debug, Serialize)]
struct Started<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    stale: bool,
    branches: &'s [String],
}

#[derive(Debug, Serialize)]
struct Merged<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    branch: &'s str,
}

#[derive(Debug, Serialize)]
struct Blocked<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    waiting_on: Vec<&'s ItemId>,
}

#[derive(Debug, Serialize)]
struct Owed<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    holds_up: usize,
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_standup_starts_on_the_last_working_day() {
        let on = |day| default_start(&WorkWeek::default(), date(2026, 12, day));
        assert_eq!(on(18), "2026-12-17"); // a Friday
        assert_eq!(on(19), "2026-12-18");
        assert_eq!(on(20), "2026-12-18");
        assert_eq!(on(21), "2026-12-18");
    }
}
