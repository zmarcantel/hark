//! What to look at now.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
};

use jiff::civil::Date;

use super::{Item, Plan, Row};
use crate::format::item::{Kind, Role, Status};

/// What to look at now, each in order of urgency: yours first, then the soonest due, an item's own
/// date or an ancestor's, then plan order. What's ready goes by impact before when it's due, and of two
/// alike in both, the one with less left is first. Decisions are by how much each holds up first.
#[derive(Debug)]
pub struct WorkLists<'p> {
    pub started: Vec<&'p Item>,
    pub ready: Vec<&'p Item>,
    /// Each with how much it holds up.
    pub decisions: Vec<(&'p Item, usize)>,
    pub overdue: Vec<&'p Item>,
}

/// The items that involve someone, by how.
pub type Involving<'p> = BTreeMap<Role, Vec<&'p Item>>;

impl Plan {
    pub fn work_lists(&self, me: Option<&str>) -> WorkLists<'_> {
        // From the top down, each item takes the soonest due date from its parent.
        let mut above: HashMap<Row, Option<Date>> = HashMap::with_capacity(self.items.len());
        for start in &self.items {
            let mut line = vec![start];
            while let Some(parent) = line
                .last()
                .and_then(|i| self.parent(i))
                .filter(|p| !above.contains_key(&p.row))
            {
                if line.iter().any(|i| i.row == parent.row) {
                    break;
                }
                line.push(parent);
            }
            for item in line.into_iter().rev() {
                let due = item.parent_row.and_then(|p| above.get(&p)).copied().flatten();
                let soonest = [due, item.due].into_iter().flatten().min();
                above.entry(item.row).or_insert(soonest);
            }
        }
        let due = |i: &Item| above.get(&i.row).copied().flatten();
        let blocked = |i: &Item| !self.blockers(i).is_empty();
        let ranks = self.ranks();
        let rank = |i: &Item| match me {
            Some(me) if i.is_assigned(me) => 0,
            Some(me) if i.owner.as_deref() == Some(me) => 1,
            _ => 2,
        };
        let urgency = |i: &&Item| (rank(i), due(i).unwrap_or(Date::MAX), ranks.get(&i.row).copied());
        let chosen = |wanted: &dyn Fn(&Item) -> bool| {
            let mut out: Vec<&Item> = self.in_order().filter(|i| wanted(i)).collect();
            out.sort_by_key(urgency);
            out
        };
        let mut ready = chosen(&|i| i.kind == Kind::Task && i.status == Status::Todo && self.is_leaf(i) && !blocked(i));
        // Not left to plan order: there, one that required something may come late for it, though it's done.
        ready.sort_by_key(|i| (rank(i), Reverse(i.impact), due(i).unwrap_or(Date::MAX), self.worth(i)));
        let mut decisions: Vec<(&Item, usize)> = chosen(&|i| i.is_decision() && i.status == Status::Todo)
            .into_iter()
            .map(|d| (d, self.held_up_by(d)))
            .collect();
        decisions.sort_by_key(|(d, holds)| (rank(d), Reverse(*holds)));
        WorkLists {
            started: chosen(&|i| i.status == Status::InProgress && !i.is_milestone()),
            ready,
            decisions,
            overdue: chosen(&|i| i.is_open() && due(i).is_some_and(|d| d < self.today)),
        }
    }

    /// How many items wait for this one: those requiring it, and those requiring them, and so on.
    pub(crate) fn held_up_by(&self, item: &Item) -> usize {
        let mut reached = HashSet::new();
        let mut stack: Vec<&Item> = self.required_by(item).collect();
        while let Some(next) = stack.pop() {
            if reached.insert(next.row) {
                stack.extend(self.required_by(next));
            }
        }
        reached.len()
    }

    /// The items that involve someone, each under the first role that applies, in plan order. Open items
    /// only, unless `finished`.
    pub fn involving(&self, who: &str, finished: bool) -> Involving<'_> {
        let mut out: Involving<'_> = Role::ALL.iter().map(|r| (*r, Vec::new())).collect();
        for item in self.in_order().filter(|i| finished || i.is_open()) {
            if let Some(role) = Role::ALL.iter().find(|r| item.has_role(who, **r)) {
                out.entry(*role).or_default().push(item);
            }
        }
        out
    }
}
