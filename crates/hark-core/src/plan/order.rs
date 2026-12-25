//! What comes before what: the plan's order, and siblings' among themselves.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet},
};

use super::{Item, Plan, Row, Seen, schedule::At};
use crate::{
    format::item::{Impact, Kind, Status},
    format::units::{Hours, Rollup},
    plan::report::{Part, Report},
    text,
};

/// What decides between items when neither waits for the other: the greater impact, then, of two with the same, the
/// less work left. One without an impact counts as medium, and after those that say so; then the order of ids stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Worth(Reverse<Impact>, At);

/// Each item's children in order, and the roots; and which siblings come before each item.
#[derive(Debug)]
pub(crate) struct Siblings {
    children: Vec<Vec<Row>>,
    roots: Vec<Row>,
    before: Vec<Vec<Row>>,
}

impl Plan {
    pub(crate) fn worth(&self, item: &Item) -> Worth {
        // How big it is matters only between two that say how much they do.
        let left = item.impact.map_or(At(f64::INFINITY), |_| self.left(item));
        Worth(Reverse(item.impact.unwrap_or(Impact::UNSAID)), left)
    }

    /// How much is left of an item, to order by: what nobody has estimated could be anything, so it's last.
    pub(super) fn left(&self, item: &Item) -> At {
        let effort = self.effort(item);
        At(if effort.estimated > 0 {
            effort.left.0
        } else {
            f64::INFINITY
        })
    }

    /// Every live item after all that it requires, and a parent after its children but for a decision, which only
    /// groups them, with ties broken by worth, then by id. There's one such order, whatever order the edits were made in.
    /// Kahn's algorithm, over as many links as the files have.
    pub(super) fn sorted(&self, report: &mut Report) -> Vec<Row> {
        let count = self.items.len();
        let live: Vec<bool> = self.items.iter().map(|i| i.is_live()).collect();
        let is_live = |row: Row| live.get(row.index()).copied().unwrap_or(false);
        // Each that waits, with what it waits for.
        let mut links: Vec<(u32, u32)> = Vec::with_capacity(count * 2);
        let mut wait = |node: usize, needs: usize| {
            if let (Ok(node), Ok(needs)) = (u32::try_from(node), u32::try_from(needs)) {
                links.push((node, needs));
            }
        };
        for (n, item) in self.items.iter().enumerate() {
            for need in item.required_rows.iter().filter(|r| is_live(**r)) {
                wait(n, need.index());
            }
            if !item.is_decision() {
                for child in item.child_rows.iter().filter(|c| is_live(**c)) {
                    wait(n, child.index());
                }
            }
        }
        let mut waits = vec![0_u32; count];
        // Where in `after` each node's own start: those that wait for it, all in one list.
        let mut starts = vec![0_usize; count + 1];
        for (node, needs) in &links {
            waits.get_mut(*node as usize).into_iter().for_each(|n| *n += 1);
            starts.get_mut(*needs as usize + 1).into_iter().for_each(|n| *n += 1);
        }
        let mut sum = 0;
        for start in &mut starts {
            sum += *start;
            *start = sum;
        }
        let mut next = starts.clone();
        let mut after = vec![0_u32; links.len()];
        for (node, needs) in &links {
            if let Some(at) = next.get_mut(*needs as usize) {
                after.get_mut(*at).into_iter().for_each(|slot| *slot = *node);
                *at += 1;
            }
        }
        let mut ready = BinaryHeap::new();
        let mut order = Vec::with_capacity(count);
        let mut freed: Vec<usize> = waits
            .iter()
            .enumerate()
            .filter(|(_, n)| **n == 0)
            .map(|(node, _)| node)
            .collect();
        loop {
            // Items' rows are in the order of their ids.
            for node in freed.drain(..) {
                if let Some(item) = self.items.get(node).filter(|i| is_live(i.row)) {
                    ready.push(Reverse((self.worth(item), item.row)));
                }
            }
            let Some(Reverse((_, row))) = ready.pop() else { break };
            order.push(row);
            let node = row.index();
            let own = starts
                .get(node)
                .zip(starts.get(node + 1))
                .and_then(|(from, to)| after.get(*from..*to))
                .unwrap_or_default();
            for next in own {
                if let Some(n) = waits.get_mut(*next as usize) {
                    *n -= 1;
                    if *n == 0 {
                        freed.push(*next as usize);
                    }
                }
            }
        }
        if order.len() < self.items.iter().filter(|i| i.is_live()).count() {
            self.tell_cycle(&order, report);
        }
        order
    }

    /// Something waits for itself. Said in terms of each item's own requirements.
    fn tell_cycle(&self, order: &[Row], report: &mut Report) {
        let placed: HashSet<Row> = order.iter().copied().collect();
        let stuck = |i: &&Item| i.is_live() && !placed.contains(&i.row);
        let mut path: Vec<&Item> = Vec::new();
        let mut at = self
            .items
            .iter()
            .filter(stuck)
            .min_by(|a, b| a.id.rank().cmp(&b.id.rank()));
        while let Some(item) = at {
            if let Some(first) = path.iter().position(|i| i.row == item.row) {
                let cycle = || path.iter().skip(first).chain([&item]);
                // One that requires itself, or is above itself, has been told.
                let above = cycle()
                    .zip(cycle().skip(1))
                    .all(|(a, b)| b.parent.as_ref() == Some(&a.id));
                if above || path.len() == first + 1 {
                    return;
                }
                let cycle = text::join(cycle().map(|i| &i.id), " -> ");
                report.error(Part::Order, "tasks", format!("requirement cycle: {cycle}"));
                return;
            }
            path.push(item);
            let under = self.children(item).filter(|_| !item.is_decision());
            at = self
                .requires(item)
                .into_iter()
                .chain(under)
                .filter(stuck)
                .min_by(|a, b| a.id.rank().cmp(&b.id.rank()));
        }
        report.error(Part::Order, "tasks", "requirement cycle");
    }

    /// The links up from an item through parents whose kind may be one, itself first.
    fn line(&self, item: &Item) -> Vec<Row> {
        let above = |i: &&Item| self.parent(i).filter(|p| i.kind.parents().contains(&p.kind));
        let mut seen = Seen::default();
        std::iter::successors(Some(item), above)
            .map(|i| i.row)
            .take_while(|row| seen.is_new(*row))
            .collect()
    }

    /// Siblings in order: A before B when anything in B's subtree requires anything in A's.
    ///
    /// The plan's order can't be used for this. A parent sorts after its last child there, so one
    /// late-numbered child with no requirements would drag its parent to the end. Siblings whose
    /// subtrees require each other both ways form a cycle at this level, which is allowed; those keep
    /// id order after the rest. Between two that don't, worth decides, then id. Dropped siblings come last.
    pub(super) fn siblings(&self) -> &Siblings {
        self.siblings.get_or_init(|| {
            let mut before: Vec<Vec<Row>> = vec![Vec::new(); self.items.len()];
            for item in &self.items {
                for target in self.all(item.required_rows.iter().copied()) {
                    // Where the two lines from the root part is where one sibling waits for another.
                    let (mine, theirs) = (self.line(item), self.line(target));
                    let parting = mine.iter().rev().zip(theirs.iter().rev()).find(|(a, b)| a != b);
                    if let Some((waiting, first)) = parting
                        && let Some(list) = before.get_mut(waiting.index())
                        && !list.contains(first)
                    {
                        list.push(*first);
                    }
                }
            }
            let mut out = Siblings {
                children: Vec::with_capacity(self.items.len()),
                roots: Vec::new(),
                before,
            };
            for item in &self.items {
                let ordered = self.ordered(&item.child_rows, &out.before);
                out.children.push(ordered);
            }
            let roots: Vec<Row> = self.roots().map(|i| i.row).collect();
            out.roots = self.ordered(&roots, &out.before);
            out
        })
    }

    /// Rows are in the order of their ids.
    fn ordered(&self, group: &[Row], before: &[Vec<Row>]) -> Vec<Row> {
        if group.len() < 2 {
            return group.to_vec();
        }
        let (live, mut dropped): (Vec<Row>, Vec<Row>) =
            group.iter().partition(|r| self.at(**r).is_some_and(|i| i.is_live()));
        let within: HashSet<Row> = live.iter().copied().collect();
        let needs = |row: Row| {
            before
                .get(row.index())
                .into_iter()
                .flatten()
                .copied()
                .filter(|r| within.contains(r))
        };
        let mut waits: BTreeMap<Row, usize> = live.iter().map(|r| (*r, needs(*r).count())).collect();
        let mut after: HashMap<Row, Vec<Row>> = HashMap::new();
        for row in &live {
            needs(*row).for_each(|need| after.entry(need).or_default().push(*row));
        }
        let ranked = |row: Row| (self.at(row).map(|i| self.worth(i)), row);
        let mut ready: BTreeSet<_> = waits
            .iter()
            .filter(|(_, n)| **n == 0)
            .map(|(r, _)| ranked(*r))
            .collect();
        let mut out = Vec::with_capacity(group.len());
        while let Some((_, row)) = ready.pop_first() {
            out.push(row);
            waits.remove(&row);
            for next in after.remove(&row).unwrap_or_default() {
                if let Some(n) = waits.get_mut(&next) {
                    *n -= 1;
                    if *n == 0 {
                        ready.insert(ranked(next));
                    }
                }
            }
        }
        dropped.sort_unstable();
        out.extend(waits.into_keys()); // in a cycle
        out.extend(dropped);
        out
    }

    /// An item's children, in sibling order.
    pub fn children_in_order<'p>(&'p self, item: &Item) -> impl DoubleEndedIterator<Item = &'p Item> + use<'p> {
        self.siblings()
            .children
            .get(item.row.index())
            .into_iter()
            .flatten()
            .filter_map(|r| self.at(*r))
    }

    /// The items at the top, in sibling order.
    pub fn roots_in_order(&self) -> impl DoubleEndedIterator<Item = &Item> {
        self.siblings().roots.iter().filter_map(|r| self.at(*r))
    }

    /// The tree from some items down, top to bottom in sibling order, with each item's depth. An item
    /// `keep` refuses is skipped with everything under it; `levels` is how many to go down in all.
    pub fn walk<'p>(
        &'p self,
        from: Vec<&'p Item>,
        levels: Option<usize>,
        keep: impl Fn(&Item) -> bool,
    ) -> Vec<(&'p Item, usize)> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut stack: Vec<(&Item, usize)> = from.into_iter().rev().map(|i| (i, 0)).collect();
        while let Some((item, depth)) = stack.pop() {
            if !keep(item) || !seen.insert(item.row) {
                continue;
            }
            out.push((item, depth));
            if levels.is_none_or(|most| depth + 1 < most) {
                stack.extend(self.children_in_order(item).rev().map(|c| (c, depth + 1)));
            }
        }
        out
    }

    /// The whole tree: what the outline shows.
    pub fn tree(&self) -> Vec<(&Item, usize)> {
        self.walk(self.roots_in_order().collect(), None, |_| true)
    }

    // -- estimates -----------------------------------------------------------------------------

    /// The sum over the item's live children, or None if it has none.
    pub fn rollup(&self, item: &Item) -> Option<Rollup> {
        self.sums().get(item.row.index()).and_then(|(rollup, _)| *rollup)
    }

    /// Each item's roll-up, and what it adds to its parent's: its roll-up if anything in it has an
    /// estimate, else its own estimate. Children before parents.
    fn sums(&self) -> &Vec<(Option<Rollup>, Rollup)> {
        self.rollups.get_or_init(|| {
            let mut out: Vec<Option<(Option<Rollup>, Rollup)>> = vec![None; self.items.len()];
            let mut entered = vec![false; self.items.len()];
            for start in &self.items {
                let mut stack = vec![(start, false)];
                while let Some((item, below_done)) = stack.pop() {
                    if !below_done {
                        // Done already, or a loop of parents back to one in progress.
                        if entered
                            .get_mut(item.row.index())
                            .is_none_or(|e| std::mem::replace(e, true))
                        {
                            continue;
                        }
                        stack.push((item, true));
                        stack.extend(self.children(item).map(|c| (c, false)));
                        continue;
                    }
                    let added = |c: &Item| {
                        out.get(c.row.index()).copied().flatten().map_or(
                            Rollup {
                                unestimated: 1,
                                ..Rollup::default()
                            },
                            |(_, e)| e,
                        )
                    };
                    let rollup = self
                        .children(item)
                        .filter(|c| c.is_live())
                        .map(added)
                        .reduce(|a, b| a + b);
                    let mut effort = match (&item.estimate, rollup) {
                        (_, Some(sum)) if sum.estimated > 0 => sum,
                        (Some(e), _) => Rollup {
                            total: e.total(&self.week),
                            left: e.left(item.status, &self.week),
                            estimated: 1,
                            ..Rollup::default()
                        },
                        (None, Some(sum)) => sum,
                        (None, None) => unsized_effort(item.kind, item.status),
                    };
                    // An event on what has work under it isn't on that work; a hold is.
                    let is_held = if rollup.is_some() {
                        self.is_on_hold(item)
                    } else {
                        self.is_waiting(item)
                    };
                    if is_held {
                        effort.waiting = effort.left;
                    }
                    if let Some(slot) = out.get_mut(item.row.index()) {
                        *slot = Some((rollup, effort));
                    }
                }
            }
            out.into_iter().map(Option::unwrap_or_default).collect()
        })
    }

    /// Hours left on an item: its own estimate's, or what's under it.
    pub(crate) fn effort(&self, item: &Item) -> Rollup {
        self.sums()
            .get(item.row.index())
            .map(|(_, effort)| *effort)
            .unwrap_or_default()
    }
}

/// What an item with no estimate adds to its parent's: nothing once it's finished.
pub(super) fn unsized_effort(kind: Kind, status: Status) -> Rollup {
    let nothing = Rollup {
        total: Hours(0.0),
        ..Rollup::default()
    };
    match (status.is_open(), kind) {
        (false, _) => nothing,
        (true, Kind::Decision) => Rollup {
            decisions: 1,
            ..nothing
        },
        (true, _) => Rollup {
            unestimated: 1,
            ..nothing
        },
    }
}
