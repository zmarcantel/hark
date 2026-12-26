//! What's held by something that isn't an item: an event outside the plan, something at an address, or a hold of
//! our own.
//!
//! An event or a link delays what it's on, and nothing under it. A hold is on all that's under it too. Neither is copied
//! anywhere: a parent is finished after its children, so theirs show in its dates.

use std::collections::HashMap;

use jiff::civil::Date;

use super::{Item, Plan, Row};
use crate::{
    format::{units::days_after, wait::Wait},
    text,
};

/// Something an item waits for, and the item it's on: that one, or one above it that's on hold.
#[derive(Debug, Clone, Copy)]
pub struct Waiting<'p> {
    pub wait: &'p Wait,
    pub on: &'p Item,
}

impl Plan {
    /// What an item itself waits for still, besides other items. A hold's own day ends it, and nothing else ends by
    /// itself.
    pub fn waits<'p>(&self, item: &'p Item) -> impl Iterator<Item = &'p Wait> + use<'p> {
        let today = self.today;
        item.waits
            .iter()
            .filter(move |w| w.until().is_none_or(|until| until > today))
    }

    fn holds<'p>(&self, item: &'p Item) -> impl Iterator<Item = &'p Wait> + use<'p> {
        self.waits(item).filter(|w| matches!(w, Wait::Hold { .. }))
    }

    /// The holds on what an item is under, the nearest first.
    pub fn holds_above<'p>(&'p self, item: &'p Item) -> Vec<Waiting<'p>> {
        // Nearly nothing is on hold: nothing is gathered until something is.
        let mut above = std::iter::successors(self.parent(item), |i| self.parent(i)).take(self.items.len());
        if !above.any(|i| !i.waits.is_empty()) {
            return Vec::new();
        }
        let open = self.ancestors(item).into_iter().filter(|i| i.is_open());
        open.flat_map(|on| self.holds(on).map(move |wait| Waiting { wait, on }))
            .collect()
    }

    /// All that keeps an open item waiting, besides other items: its own, then the holds above it.
    pub fn waiting<'p>(&'p self, item: &'p Item) -> Vec<Waiting<'p>> {
        if !item.is_open() {
            return Vec::new();
        }
        let own = self.waits(item).map(|wait| Waiting { wait, on: item });
        own.chain(self.holds_above(item)).collect()
    }

    pub fn is_waiting(&self, item: &Item) -> bool {
        item.is_open() && (self.waits(item).next().is_some() || !self.holds_above(item).is_empty())
    }

    /// Whether an item, or what it's under, is on hold.
    pub fn is_on_hold(&self, item: &Item) -> bool {
        item.is_open() && (self.holds(item).next().is_some() || !self.holds_above(item).is_empty())
    }

    /// Whether it's on hold until someone says otherwise: no date is asked of it.
    pub fn is_shelved(&self, item: &Item) -> bool {
        self.waiting(item)
            .iter()
            .any(|w| matches!(w.wait, Wait::Hold { until: None, .. }))
    }

    /// The backlog that an item is in: the outermost thing above it that's on hold with no day given, whatever it's
    /// called.
    pub fn backlog_of<'p>(&'p self, item: &'p Item) -> Option<&'p Item> {
        let above = self.holds_above(item).into_iter().rev();
        let mut held = above.filter(|w| matches!(w.wait, Wait::Hold { until: None, .. }));
        held.next().map(|w| w.on)
    }

    /// Whether an event, or what a link is to, should have come by now.
    pub fn is_late(&self, wait: &Wait) -> bool {
        matches!(wait, Wait::Event { expected: Some(day), .. } | Wait::Link { expected: Some(day), .. } if *day < self.today)
    }

    /// Whether someone should look at a wait again: an event is late, or the day to review a hold has come.
    pub fn wants_a_look(&self, wait: &Wait) -> bool {
        self.is_late(wait) || matches!(wait, Wait::Hold { review: Some(day), .. } if *day <= self.today)
    }

    /// A wait in words, with a link as short as the plan's sites have it.
    pub fn said(&self, wait: &Wait) -> String {
        wait.told(&self.config.sites)
    }

    /// A wait as it stands today, in words.
    pub fn told(&self, waiting: &Waiting<'_>, item: &Item) -> String {
        let late = if self.is_late(waiting.wait) { "late " } else { "" };
        let on = if waiting.on.row == item.row {
            String::new()
        } else {
            format!(" on {}", waiting.on.id)
        };
        format!("{late}{}{on}", self.said(waiting.wait))
    }

    /// The same, for where there's little room: of a hold on what it's under, only that there's one.
    pub(crate) fn told_briefly(&self, waiting: &Waiting<'_>, item: &Item) -> String {
        if waiting.on.row == item.row {
            self.told(waiting, item)
        } else {
            format!("the hold on {}", waiting.on.id)
        }
    }

    /// The first day that work which waits for this can start on, as far as that's known. A late event is taken to come
    /// today, and no sooner.
    pub(crate) fn free_on(&self, wait: &Wait) -> Option<Date> {
        match wait {
            Wait::Event { expected, .. } | Wait::Link { expected, .. } => {
                expected.map(|day| days_after(day.max(self.today), 1))
            }
            Wait::Hold { until, .. } => *until,
            Wait::Unread(_) => None,
        }
    }

    /// Why an item has no likely date, in words: what it waits for with no day to go by, or that its team has nobody to
    /// do it.
    pub fn with_no_day(&self, on: &Item) -> String {
        if self.is_unstaffed(on) {
            let teams = self.teams_of(on).teams.into_iter().map(|t| t.name.as_str());
            return format!("nobody in {} to do {}", text::join(teams, " or "), on.id);
        }
        self.dayless(on)
    }

    /// The same, but for which team it is.
    pub(crate) fn with_no_day_or_names(&self, on: &Item) -> String {
        if self.is_unstaffed(on) {
            return format!("nobody to do {}", on.id);
        }
        self.dayless(on)
    }

    /// Whether all that it waits for has a day, so that it's for want of someone that it has none.
    fn is_unstaffed(&self, on: &Item) -> bool {
        self.waits(on).all(|w| self.free_on(w).is_some())
    }

    fn dayless(&self, on: &Item) -> String {
        let waits = self
            .waits(on)
            .filter(|w| self.free_on(w).is_none())
            .map(|w| self.said(w));
        format!("{} on {}", text::join(waits, ", "), on.id)
    }

    /// What's open under an item, how much of it is in progress, and to say so before it's put on hold.
    pub(crate) fn said_under(&self, item: &Item) -> Option<String> {
        let under: Vec<&Item> = self
            .descendants(item)
            .into_iter()
            .filter_map(|r| self.at(r))
            .filter(|i| i.is_open())
            .collect();
        let begun = under.iter().filter(|i| i.status.is_under_way()).count();
        (!under.is_empty()).then(|| {
            let begun = if begun > 0 {
                format!(", {begun} in progress")
            } else {
                String::new()
            };
            format!("{}: this holds {}{begun}", item.id, text::count(under.len(), "item"))
        })
    }
}

/// When what waits can go on: each item's day, and those with no day that's known, with the item that the wait is on.
#[derive(Debug, Default)]
pub(crate) struct Days {
    pub from: HashMap<Row, Date>,
    pub never: HashMap<Row, Row>,
}

pub(crate) fn days(plan: &Plan) -> Days {
    let mut out = Days::default();
    for on in plan.items().filter(|i| i.is_open() && !i.waits.is_empty()) {
        for wait in plan.waits(on) {
            let mut rows = vec![on.row];
            if let Wait::Hold { .. } = wait {
                rows.extend(plan.descendants(on));
            }
            let day = plan.free_on(wait);
            for row in rows.into_iter().filter(|r| plan.at(*r).is_some_and(|i| i.is_open())) {
                match day {
                    None => {
                        out.never.entry(row).or_insert(on.row);
                    }
                    Some(day) => {
                        let latest = out.from.entry(row).or_insert(day);
                        *latest = day.max(*latest);
                    }
                }
            }
        }
    }
    out
}
