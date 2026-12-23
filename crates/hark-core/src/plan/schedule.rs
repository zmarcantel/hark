//! Laying the plan out in time, for the Gantt and stack views.
//!
//! A schedule places the leaves, the items with no open children, one after another as
//! their requirements allow. Time is in working hours from now, and a calendar date is found by counting
//! the plan's working days from today.
//!
//! Estimates are best effort. A leaf with an estimate takes what remains of it. A leaf without one
//! takes a one-day placeholder, marked as such, so the chart shows that it is there without claiming to
//! know its size.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, HashMap, HashSet},
};

use jiff::civil::Date;

use crate::{
    config::Workers,
    format::item::Status,
    format::units::{Hours, WorkWeek},
    plan::{Item, Plan, Row},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    /// Working hours from now.
    pub start: f64,
    pub end: f64,
    /// No estimate: sized by the placeholder, not by anything known.
    pub placeholder: bool,
    /// On the longest chain, with no slack.
    pub critical: bool,
}

#[derive(Debug, Clone)]
pub struct Schedule {
    pub today: Date,
    pub week: WorkWeek,
    pub workers: Workers,
    /// The leaves.
    pub bars: HashMap<Row, Bar>,
    /// The parents: their leaves' extent.
    pub spans: HashMap<Row, (f64, f64)>,
    pub at_risk: HashSet<Row>,
}

/// What adding tenths of hours can leave over, in days: forty times 0.2 hours is a hair more than 8.
const DUST: f64 = 1e-9;

impl Schedule {
    pub fn finish(&self) -> f64 {
        self.bars.values().map(|b| b.end).fold(0.0, f64::max)
    }

    /// The working day on which this much work from now ends. Work finishing exactly at a day's end
    /// belongs to that day.
    pub fn ends_on(&self, hours: f64) -> Date {
        self.day(((self.week.days_in(Hours(hours)) - DUST).ceil() - 1.0).max(0.0))
    }

    fn day(&self, days: f64) -> Date {
        // From a float, which takes the nearest there is: past the year 9999 is as far.
        self.week.days_on(self.week.first_day(self.today), days as i64)
    }

    pub fn extent(&self, row: Row) -> Option<(f64, f64)> {
        self.bars
            .get(&row)
            .map(|b| (b.start, b.end))
            .or_else(|| self.spans.get(&row).copied())
    }
}

/// The open items that are themselves work to do. Finished work is behind us: it holds nothing up and
/// takes no time.
fn open_leaves(plan: &Plan) -> Vec<&Item> {
    plan.items().filter(|i| i.is_open() && plan.is_leaf(i)).collect()
}

/// The open leaves under an item; the item itself if it has none. Each item is visited once, so a cycle
/// of parents, which `check` reports, ends too.
fn leaves_under<'p>(plan: &'p Plan, item: &'p Item) -> Vec<&'p Item> {
    let (mut out, mut seen, mut stack) = (Vec::new(), HashSet::new(), vec![item]);
    while let Some(item) = stack.pop() {
        if !seen.insert(item.row) {
            continue;
        }
        if plan.is_leaf(item) {
            out.push(item);
        } else {
            stack.extend(plan.children(item).filter(|c| c.is_open()));
        }
    }
    out
}

/// What something waits for. A group stands for everything under a required parent being finished: what
/// requires the parent waits for this one thing, and this for the parent's leaves. With each waiting
/// for each, a milestone of 4,000 items that requires another like it had 16 million waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Node {
    Leaf(Row),
    Group(Row),
}

/// What each leaf must follow: leaves in view, and groups, which have entries of their own. Requiring
/// a parent means waiting for everything under it. Requirements already done, or outside the view, are
/// no constraint.
fn dependencies(plan: &Plan, leaves: &[&Item]) -> BTreeMap<Node, HashSet<Node>> {
    let inside: HashSet<Row> = leaves.iter().map(|i| i.row).collect();
    let mut out: BTreeMap<Node, HashSet<Node>> = leaves.iter().map(|i| (Node::Leaf(i.row), HashSet::new())).collect();
    let mut stands_for: HashMap<Row, Option<Node>> = HashMap::new();
    for leaf in leaves {
        for required in plan.requires(leaf) {
            let node = *stands_for.entry(required.row).or_insert_with(|| {
                if !required.is_open() {
                    return None;
                }
                let under = leaves_under(plan, required)
                    .into_iter()
                    .filter(|i| inside.contains(&i.row));
                let under: HashSet<Node> = under.map(|i| Node::Leaf(i.row)).collect();
                if under.len() < 2 {
                    return under.into_iter().next();
                }
                let group = Node::Group(required.row);
                out.insert(group, under);
                Some(group)
            });
            if let (Some(node), Some(needs)) = (node, out.get_mut(&Node::Leaf(leaf.row))) {
                needs.insert(node);
            }
        }
    }
    out
}

/// The hours left on a leaf, and whether that's only a guess. One whose parts are all finished has what
/// its roll-up says is left.
fn duration(plan: &Plan, item: &Item) -> (f64, bool) {
    match &item.estimate {
        _ if plan.rollup(item).is_some() => (plan.effort(item).left.0, false),
        Some(estimate) => (estimate.left(item.status, &plan.week).0, false),
        None => (plan.week.day().0, true),
    }
}

/// A time, or a length of it, to order by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct At(pub f64);

impl Eq for At {}

impl PartialOrd for At {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for At {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// Work already in progress goes first, then the order the tree is shown in.
type Priority = (bool, usize, Row);

struct Builder<'p> {
    plan: &'p Plan,
    needs: BTreeMap<Node, HashSet<Node>>,
    waiting: HashMap<Node, usize>,
    dependents: HashMap<Node, Vec<Node>>,
    position: HashMap<Row, usize>,
    /// Everything placed, in the order it was: each after what it follows.
    times: Vec<(Node, f64, f64)>,
    ends: HashMap<Node, f64>,
    bars: HashMap<Row, Bar>,
    /// What must wait until a time, by that time.
    later: BinaryHeap<Reverse<(At, Priority)>>,
    unlimited: bool,
}

impl Builder<'_> {
    fn duration(&self, row: Row) -> (f64, bool) {
        self.plan.at(row).map_or((0.0, false), |item| duration(self.plan, item))
    }

    /// Put something at its time, then whatever only waited on it: at once if it takes nobody's time,
    /// else to wait for someone.
    fn place(&mut self, node: Node, start: f64) {
        let mut todo = vec![(node, start)];
        while let Some((node, start)) = todo.pop() {
            let end = match node {
                Node::Group(_) => start,
                Node::Leaf(row) => {
                    let (hours, placeholder) = self.duration(row);
                    self.bars.insert(
                        row,
                        Bar {
                            start,
                            end: start + hours,
                            placeholder,
                            critical: false,
                        },
                    );
                    start + hours
                }
            };
            self.times.push((node, start, end));
            self.ends.insert(node, end);
            for next in self.dependents.get(&node).cloned().unwrap_or_default() {
                let Some(waits) = self.waiting.get_mut(&next) else {
                    continue;
                };
                *waits -= 1;
                if *waits == 0 {
                    todo.extend(self.known(next));
                }
            }
        }
    }

    /// When something can start, now that all it follows is placed: to be placed at once, or queued.
    fn known(&mut self, node: Node) -> Option<(Node, f64)> {
        let earliest = self
            .needs
            .get(&node)
            .into_iter()
            .flatten()
            .filter_map(|n| self.ends.get(n))
            .copied()
            .fold(0.0, f64::max);
        match node {
            Node::Leaf(row) if !self.unlimited && self.duration(row).0 > 0.0 => {
                let started = self.plan.at(row).is_some_and(|i| i.status == Status::InProgress);
                let priority = (!started, self.position.get(&row).copied().unwrap_or(usize::MAX), row);
                self.later.push(Reverse((At(earliest), priority)));
                None
            }
            _ => Some((node, earliest)),
        }
    }

    /// Whoever is free soonest takes the first of those that can start by then, and waits only if none
    /// can.
    fn share_out(&mut self, workers: usize) {
        // More people than leaves have nothing to do.
        let mut free: BinaryHeap<Reverse<At>> =
            std::iter::repeat_n(Reverse(At(0.0)), workers.clamp(1, self.needs.len().max(1))).collect();
        let mut ready: BinaryHeap<Reverse<Priority>> = BinaryHeap::new();
        while let Some(Reverse(At(mut at))) = free.pop() {
            match self.later.peek() {
                None if ready.is_empty() => break,
                Some(Reverse((At(next), _))) if ready.is_empty() => at = at.max(*next), // nothing can start yet
                _ => {}
            }
            while let Some(Reverse((At(when), priority))) = self.later.peek().copied()
                && when <= at
            {
                self.later.pop();
                ready.push(Reverse(priority));
            }
            let Some(Reverse((_, _, row))) = ready.pop() else {
                break;
            };
            free.push(Reverse(At(at + self.duration(row).0)));
            self.place(Node::Leaf(row), at);
        }
    }

    /// Mark the leaves with no slack: delaying any of them delays the finish. Backwards, what follows
    /// a leaf comes before it.
    fn mark_critical(&mut self) {
        let finish = self.bars.values().map(|b| b.end).fold(0.0, f64::max);
        let mut latest: HashMap<Node, f64> = HashMap::new(); // the latest each could start
        for (node, start, end) in self.times.iter().rev() {
            let followers = self
                .dependents
                .get(node)
                .into_iter()
                .flatten()
                .filter_map(|f| latest.get(f));
            latest.insert(*node, followers.copied().fold(finish, f64::min) - (end - start));
        }
        for (row, bar) in &mut self.bars {
            let slack = latest.get(&Node::Leaf(*row)).map_or(f64::INFINITY, |l| l - bar.start);
            bar.critical = bar.end > bar.start && slack.abs() < 1e-6;
        }
    }
}

/// Schedule the whole plan with some people, or as many as the work allows. A person works through one
/// milestone before the next, not through the plan's global order, which would push a late-numbered item
/// with no requirements to the very end. Looking at part of a plan moves no dates: the rest still has to
/// be done by the same people.
pub fn build(plan: &Plan, workers: Workers) -> Schedule {
    let leaves = open_leaves(plan);
    let needs = dependencies(plan, &leaves);
    let rows = tree_rows(plan, None);
    let mut dependents: HashMap<Node, Vec<Node>> = HashMap::new();
    for (node, needed) in &needs {
        needed
            .iter()
            .for_each(|n| dependents.entry(*n).or_default().push(*node));
    }
    let mut builder = Builder {
        plan,
        waiting: needs.iter().map(|(n, needed)| (*n, needed.len())).collect(),
        dependents,
        position: rows.iter().enumerate().map(|(n, (row, _))| (*row, n)).collect(),
        times: Vec::with_capacity(needs.len()),
        ends: HashMap::with_capacity(needs.len()),
        bars: HashMap::with_capacity(leaves.len()),
        later: BinaryHeap::new(),
        unlimited: workers == Workers::All,
        needs,
    };
    let start: Vec<Node> = builder
        .needs
        .iter()
        .filter(|(_, needed)| needed.is_empty())
        .map(|(n, _)| *n)
        .collect();
    for node in start {
        if let Some((node, at)) = builder.known(node) {
            builder.place(node, at);
        }
    }
    // Leaves caught in a requirement cycle never become ready; `check` reports the cycle.
    match workers {
        Workers::Limit(n) => builder.share_out(n),
        // With a fixed number of workers, any leaf can delay the finish by occupying a worker, so
        // "critical" only means something when requirements alone decide.
        Workers::All => builder.mark_critical(),
    }
    let mut out = Schedule {
        today: plan.today,
        week: plan.week,
        workers,
        bars: builder.bars,
        spans: HashMap::new(),
        at_risk: HashSet::new(),
    };
    // Each leaf's extent, taken up through all that holds it.
    for leaf in &leaves {
        let Some((start, end)) = out.extent(leaf.row) else {
            continue;
        };
        for above in plan.ancestors(leaf) {
            let span = out.spans.entry(above.row).or_insert((start, end));
            *span = (span.0.min(start), span.1.max(end));
        }
    }
    out.spans.retain(|row, _| !out.bars.contains_key(row));
    for item in plan.items().filter(|i| i.is_open()) {
        if let (Some((_, end)), Some((due, _))) = (out.extent(item.row), plan.effective_due(item))
            && out.ends_on(end) > plan.week.last_day(due)
        {
            out.at_risk.insert(item.row);
        }
    }
    out
}

/// What can't be done by its due date by as many people as the config says work at once, taking the plan in
/// order: what "at risk" means wherever it's said.
pub fn at_risk(plan: &Plan) -> HashSet<Row> {
    build(plan, plan.config.workers()).at_risk
}

/// The tree under `root` in sibling order: the order the outline shows, top to bottom. A dropped item is
/// there only if something under it isn't.
pub fn tree_rows(plan: &Plan, root: Option<&Item>) -> Vec<(Row, usize)> {
    let is_under_dropped = |i: &&Item| i.is_live() && plan.parent(i).is_some_and(|p| !p.is_live());
    let holding = plan.with_ancestors(plan.items().filter(is_under_dropped).map(|i| i.row), |_| true);
    let from = root.map_or_else(|| plan.roots_in_order().collect(), |r| vec![r]);
    let is_root = |i: &Item| root.is_some_and(|r| r.row == i.row); // shown whatever it is
    let walked = plan.walk(from, None, |i| i.is_live() || holding.contains(&i.row) || is_root(i));
    walked.into_iter().map(|(i, depth)| (i.row, depth)).collect()
}

/// The open leaves in columns by dependency depth: a leaf's level is one more than the deepest leaf it
/// must follow. Order only; no time.
pub fn levels(plan: &Plan) -> Vec<Vec<Row>> {
    let leaves = open_leaves(plan);
    let needs = dependencies(plan, &leaves);
    let ranks = plan.ranks();
    let mut sorted: Vec<Row> = leaves.iter().map(|i| i.row).collect();
    sorted.sort_by_key(|r| (ranks.get(r).copied().unwrap_or(usize::MAX), *r));
    let mut level: HashMap<Row, usize> = HashMap::new();
    let mut groups: HashMap<Row, usize> = HashMap::new();
    let mut columns: Vec<Vec<Row>> = Vec::new();
    for row in sorted {
        let mut at = 0;
        for need in needs.get(&Node::Leaf(row)).into_iter().flatten() {
            let after = match need {
                Node::Leaf(r) => level.get(r).copied().unwrap_or(0),
                Node::Group(r) => *groups.entry(*r).or_insert_with(|| {
                    let under = needs.get(need).into_iter().flatten();
                    under
                        .filter_map(|n| {
                            if let Node::Leaf(r) = n {
                                level.get(r).copied()
                            } else {
                                None
                            }
                        })
                        .max()
                        .unwrap_or(0)
                }),
            };
            at = at.max(after + 1);
        }
        level.insert(row, at);
        if columns.len() <= at {
            columns.resize(at + 1, Vec::new());
        }
        if let Some(column) = columns.get_mut(at) {
            column.push(row);
        }
    }
    columns
}
