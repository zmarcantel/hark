//! What to look at now.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
};

use jiff::civil::Date;

use super::{Item, Plan, Row, schedule::At};
use crate::format::item::{Handle, Impact, ItemId, Role, Status};

/// Items that are todo in the plan here, and have been begun on branches that aren't merged, with those branches.
pub type Begun = BTreeMap<ItemId, Vec<String>>;

/// What to look at now, each in order of urgency: yours first, then the soonest due, an item's own
/// date or an ancestor's, then plan order. What's ready is by `Turn`. Decisions are by how much each holds up
/// first.
#[derive(Debug)]
pub struct WorkLists<'p> {
    pub started: Vec<&'p Item>,
    pub ready: Vec<Ready<'p>>,
    /// Each with how much it holds up.
    pub decisions: Vec<(&'p Item, usize)>,
    pub overdue: Vec<&'p Item>,
}

/// An item that can start now, and what put it where it is, other than itself.
#[derive(Debug, Clone, Copy)]
pub struct Ready<'p> {
    pub item: &'p Item,
    /// What waits for it, directly or further along, and matters more than it does: the most of them, or the
    /// nearest of several.
    pub unlocks: Option<&'p Item>,
    /// The milestone that its own is waiting for: it can start, but it's early.
    pub before: Option<&'p Item>,
}

/// How much an item matters by itself and by all that waits for it: how many there are of each impact, the
/// greatest first.
///
/// Give each impact a mass, double the one below, and it's the greatest mass among them, half of the next, a
/// quarter of the one after, and so on: something big gives all its weight, and many small ones add up to only a
/// little. As masses double and what's added halves, a pile of smaller ones comes near the next size up and never
/// reaches it. So of two such sums, the greater is the one with more of the greatest that they differ in, and
/// comparing the counts says so exactly, where adding up fractions would at last round to the next size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Gravity([usize; Impact::WORDS.len()]);

impl Gravity {
    fn add(&mut self, item: &Item) {
        let place = Impact::WORDS.len() - 1 - weight(item) as usize;
        self.0.get_mut(place).into_iter().for_each(|n| *n += 1);
    }
}

fn weight(item: &Item) -> Impact {
    item.impact.unwrap_or(Impact::UNSAID)
}

/// When what's ready has its turn, each part settling only what those before it leave tied: whose it is,
/// whether it's early, whether it's a piece of something in progress, its gravity, when it's due, and how much
/// is left.
type Turn = (u8, bool, Reverse<bool>, Reverse<Gravity>, Date, At);

/// The items that involve someone, by how.
pub type Involving<'p> = BTreeMap<Role, Vec<&'p Item>>;

/// Yours first: what's assigned to you, then what you own.
fn rank(item: &Item, me: Option<&str>) -> u8 {
    match me {
        Some(me) if item.is_assigned(me) => 0,
        Some(me) if item.owner.as_deref() == Some(me) => 1,
        _ => 2,
    }
}

impl Plan {
    /// The plan here hears of work on a branch only once that's merged, and until then would have it begun again.
    /// Reads git.
    pub fn begun_on_branches(&self) -> Begun {
        let mut out = Begun::new();
        let working = self
            .branches()
            .into_iter()
            .flat_map(|b| &b.all)
            .filter(|b| b.is_under_way());
        for branch in working {
            for id in branch.items.keys().filter(|i| !branch.mentioned.contains(*i)) {
                if self
                    .get(id)
                    .is_some_and(|i| i.status == Status::Todo && !i.is_milestone())
                {
                    out.entry(id.clone()).or_default().push(branch.name.clone());
                }
            }
        }
        out
    }

    /// `begun`: what branches have begun, which is in progress and not ready. A decision is still owed.
    pub fn work_lists(&self, me: Option<&str>, begun: &Begun) -> WorkLists<'_> {
        let above = self.dues();
        let due = |i: &Item| above.get(&i.row).copied().flatten();
        let ranks = self.ranks();
        let urgency = |i: &&Item| (rank(i, me), due(i).unwrap_or(Date::MAX), ranks.get(&i.row).copied());
        let chosen = |wanted: &dyn Fn(&Item) -> bool| {
            let mut out: Vec<&Item> = self.in_order().filter(|i| wanted(i)).collect();
            out.sort_by_key(urgency);
            out
        };
        let mut decisions: Vec<(&Item, usize)> =
            chosen(&|i| i.is_decision() && i.status == Status::Todo && !self.is_on_hold(i))
                .into_iter()
                .map(|d| (d, self.held_up_by(d)))
                .collect();
        decisions.sort_by_key(|(d, holds)| (rank(d, me), Reverse(*holds)));
        WorkLists {
            started: chosen(&|i| {
                i.status == Status::InProgress && !i.is_milestone() || begun.contains_key(&i.id) && !i.is_decision()
            }),
            ready: {
                let mut ready = self.ready(me);
                ready.retain(|r| !begun.contains_key(&r.item.id));
                ready
            },
            decisions,
            overdue: chosen(&|i| i.is_open() && due(i).is_some_and(|d| d < self.today) && !self.is_shelved(i)),
        }
    }

    /// What can start now, in the order to take it in.
    pub fn ready(&self, me: Option<&str>) -> Vec<Ready<'_>> {
        let dues = self.dues();
        let mut out: Vec<(Turn, Ready<'_>)> = self
            .in_order()
            .filter(|i| self.is_ready(i))
            .map(|item| {
                let mut gravity = Gravity::default();
                gravity.add(item);
                let mut unlocks: Option<&Item> = None;
                for waiting in self.waiting_for(item) {
                    gravity.add(waiting);
                    if weight(waiting) > unlocks.map_or(weight(item), weight) {
                        unlocks = Some(waiting);
                    }
                }
                let above = self.ancestors(item);
                let before = above
                    .iter()
                    .filter(|a| a.is_milestone())
                    .flat_map(|a| self.blockers(a))
                    .find(|b| b.is_milestone() && b.is_open());
                let turn = (
                    rank(item, me),
                    before.is_some(),
                    Reverse(above.iter().any(|a| a.status == Status::InProgress)),
                    Reverse(gravity),
                    dues.get(&item.row).copied().flatten().unwrap_or(Date::MAX),
                    self.left(item),
                );
                (turn, Ready { item, unlocks, before })
            })
            .collect();
        // Those alike in all of it stay in plan order.
        out.sort_by_key(|(turn, _)| *turn);
        out.into_iter().map(|(_, ready)| ready).collect()
    }

    /// When each item is due: the soonest of its own date and those above it.
    fn dues(&self) -> HashMap<Row, Option<Date>> {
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
        above
    }

    /// The open items that wait for this one, nearest first: those requiring it, those requiring them, and so on.
    pub(crate) fn waiting_for(&self, item: &Item) -> Vec<&Item> {
        let mut out: Vec<&Item> = Vec::new();
        let mut seen = HashSet::from([item.row]);
        let mut at = Some(item);
        for n in 0.. {
            let Some(needed) = at else { break };
            out.extend(self.required_by(needed).filter(|i| i.is_open() && seen.insert(i.row)));
            at = out.get(n).copied();
        }
        out
    }

    /// How many items wait for this one, directly or further along.
    pub fn held_up_by(&self, item: &Item) -> usize {
        let waiting = self.waiting_for(item);
        // A milestone can't be done with a decision open under it, though it doesn't require it.
        let above = self
            .ancestors(item)
            .into_iter()
            .find(|a| a.is_milestone())
            .filter(|m| item.is_decision() && m.is_open() && !waiting.iter().any(|w| w.row == m.row));
        waiting.len() + usize::from(above.is_some())
    }

    /// Whether someone's last day is over.
    pub fn is_gone(&self, who: &str) -> bool {
        let person = self.people.as_ref().and_then(|p| p.get(who));
        person.is_some_and(|p| p.is_gone(self.today))
    }

    /// Who is doing an item: those it's assigned to who haven't left.
    pub fn doing<'p>(&self, item: &'p Item) -> Vec<&'p Handle> {
        item.assignees.iter().filter(|h| !self.is_gone(h)).collect()
    }

    /// Who answers for it, unless they've left.
    pub fn answering<'p>(&self, item: &'p Item) -> Option<&'p Handle> {
        item.owner.as_ref().filter(|o| !self.is_gone(o))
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
