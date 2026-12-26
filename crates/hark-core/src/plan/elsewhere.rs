//! What a milestone needs from outside itself: the work that it, or anything under it, requires that isn't under it.
//!
//! It's said beside what's under the milestone and never added to that, so that work which one milestone does and
//! another needs is counted once in what holds them both.

use std::collections::HashSet;

use super::{Item, Plan, Progress, Row};
use crate::{format::item::Status, format::units::Rollup, text};

/// The most items that are named, where they're listed in a sentence.
const NAMED: usize = 5;

#[derive(Debug, Clone)]
pub struct Elsewhere<'p> {
    /// What's required of the rest of the plan by something in the milestone, by id: each open, or finished.
    pub items: Vec<&'p Item>,
    pub size: Rollup,
    pub progress: Progress,
}

impl Elsewhere<'_> {
    /// `5d left of 8d, 1 item not estimated, 3/7 done, for T00012, T00014`
    pub fn describe(&self, plan: &Plan) -> String {
        let open: Vec<&Item> = self.items.iter().copied().filter(|i| i.is_open()).collect();
        let more = open.len().saturating_sub(NAMED);
        let named = text::join(open.iter().take(NAMED).map(|i| &i.id), ", ");
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        let said = self.size.describe(&plan.week).into_iter();
        let said = said.chain((!self.progress.is_empty()).then(|| self.progress.to_string()));
        format!("{}, for {named}{more}", text::join(said, ", "))
    }

    /// The same, for where there's little room: `elsewhere 5d left, 3/7 done`.
    pub fn briefly(&self, plan: &Plan) -> String {
        let left = (self.size.estimated > 0).then(|| format!("{} left", plan.week.show(self.size.left)));
        let progress = (!self.progress.is_empty()).then(|| self.progress.to_string());
        format!("elsewhere {}", text::join(left.into_iter().chain(progress), ", "))
    }
}

impl Plan {
    /// The work that an open milestone needs from elsewhere, each piece counted once however many need it. None if
    /// there's nothing still to be done there.
    ///
    /// What it requires itself counts whether or not it's finished, so that its progress shows. Beyond that, only what's
    /// open does: what finished work once needed says nothing of what's left.
    pub fn elsewhere(&self, item: &Item) -> Option<Elsewhere<'_>> {
        if !item.is_milestone() || !item.is_open() {
            return None;
        }
        let mut inside: HashSet<Row> = self.descendants(item).into_iter().collect();
        inside.insert(item.row);
        // A loop that `check` reports could have the milestone need what holds it.
        let around: HashSet<Row> = self.ancestors(item).iter().map(|a| a.row).collect();
        let is_out = |i: &Item| i.is_live() && !inside.contains(&i.row) && !around.contains(&i.row);

        let within = inside.iter().filter_map(|r| self.at(*r)).filter(|i| i.is_live());
        let mut items: Vec<&Item> = within.flat_map(|i| self.requires(i)).filter(|i| is_out(i)).collect();
        items.sort_by_key(|i| i.row);
        items.dedup_by_key(|i| i.row);
        if !items.iter().any(|i| i.is_open()) {
            return None;
        }

        // All that has to be done, and of that, what's counted in what it's under. A decision needs nothing under it.
        let mut needed: HashSet<Row> = HashSet::new();
        let mut counted: HashSet<Row> = HashSet::new();
        let mut todo = items.clone();
        while let Some(next) = todo.pop() {
            if !needed.insert(next.row) {
                continue;
            }
            let mut with = vec![next];
            if !next.is_decision() {
                let under: Vec<Row> = self.descendants(next).into_iter().collect();
                counted.extend(&under);
                with.extend(under.into_iter().filter_map(|r| self.at(r)));
            }
            let open = with.into_iter().filter(|i| i.is_open());
            todo.extend(open.flat_map(|i| self.requires(i)).filter(|i| i.is_open() && is_out(i)));
        }

        let mut out = Elsewhere {
            items,
            size: Rollup::default(),
            progress: Progress::default(),
        };
        for top in needed.difference(&counted).filter_map(|r| self.at(*r)) {
            let (size, progress) = if top.is_decision() {
                (super::order::unsized_effort(top.kind, top.status), self.alone(top))
            } else {
                let under = self.progress(top);
                (self.effort(top), if under.is_empty() { self.alone(top) } else { under })
            };
            (out.size, out.progress) = (out.size + size, out.progress + progress);
        }
        Some(out)
    }

    /// All that has to be done before an item is, and the item: what's under it, what any of that requires, and so on.
    /// What finished work required isn't followed.
    pub(crate) fn must_be_done(&self, item: &Item) -> HashSet<Row> {
        let mut out = HashSet::new();
        let mut todo = vec![item];
        while let Some(next) = todo.pop() {
            if !out.insert(next.row) || !next.is_open() {
                continue;
            }
            todo.extend(self.requires(next));
            if !next.is_decision() || next.row == item.row {
                todo.extend(self.descendants(next).into_iter().filter_map(|r| self.at(r)));
            }
        }
        out
    }

    /// How far along one item is, by itself.
    pub(crate) fn alone(&self, item: &Item) -> Progress {
        let finished = usize::from(item.status == Status::Done);
        if item.is_decision() {
            Progress {
                decided: finished,
                decisions: 1,
                ..Progress::default()
            }
        } else {
            Progress {
                done: finished,
                work: 1,
                waiting: usize::from(self.is_waiting(item)),
                handed: usize::from(item.status == Status::HandedOff),
                ..Progress::default()
            }
        }
    }
}
