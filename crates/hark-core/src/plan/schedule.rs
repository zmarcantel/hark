//! Laying the plan out in time, for the Gantt and stack views.
//!
//! A schedule places the leaves, the items with no open children, one after another as
//! their requirements and people allow, in the order that `next` would have them started in. Time is in working hours from now, and a calendar date is found by
//! counting the plan's working days from today.
//!
//! Assigned work waits for whoever has it, the first of them to be free, and nobody does two things at
//! once. Work that nobody has goes to whoever is free first, and of several, to who would have it done the soonest; or if
//! a team has it, to whoever that team has: see `pools`. With nobody there to do it, it has no place here, nor has what follows it. A decision is its owner's, unless it's
//! assigned.
//!
//! People may work other days than the project does, or fewer hours, or be away: see `calendar`. Who leaves begins
//! nothing that they wouldn't have done by their last day.
//!
//! What waits for an event or a hold goes on from the day that's expected or said. With no such day it has no
//! place here, nor does anything that follows it, and it takes nobody's time.
//!
//! Estimates are best effort. A leaf with an estimate takes what remains of it. A leaf without one
//! takes a one-day placeholder, marked as such, so the chart shows that it is there without claiming to
//! know its size.

use std::{
    cell::Cell,
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet},
    fmt,
};

use jiff::civil::Date;
use rayon::prelude::*;

use crate::{
    config::Workers,
    format::item::Handle,
    format::units::{Hours, WorkWeek, days_after},
    people::Person,
    plan::calendar::{self, Pace},
    plan::pools::{self, Choice, Pools, Reach},
    plan::{Item, Plan, Row, waiting},
    text,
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
    /// The project's, with the days on which anyone who has work in it works besides.
    pub week: WorkWeek,
    /// How many there are: a number, or all.
    pub workers: Workers,
    /// The leaves.
    pub bars: HashMap<Row, Bar>,
    /// The parents: their leaves' extent, and on to the end of what they require themselves.
    pub spans: HashMap<Row, (f64, f64)>,
    pub at_risk: HashSet<Row>,
    /// What has no likely date, with the item that's why: it waits with no day to go by, or nobody is there to do it.
    pub undated: HashMap<Row, Row>,
    /// What has a likely date only by taking it that someone will take work that nobody has. None if there's nobody
    /// else who could: it's then theirs, whatever the plan says.
    pub on_untaken: HashSet<Row>,
}

/// What a mark after such a date means.
pub const ON_UNTAKEN: &str = "* depends on work that nobody has yet";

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

    /// A time, in the hours that the project works until then.
    pub(crate) fn in_hours_of(&self, week: &WorkWeek, hours: f64) -> f64 {
        if *week == self.week {
            return hours;
        }
        let days = self.week.days_in(Hours(hours));
        let whole = ((days - DUST).ceil() - 1.0).max(0.0);
        let (first, day) = (week.first_day(self.today), self.day(whole));
        let part = if day < first {
            0.0
        } else if week.is_worked(day) {
            days - whole
        } else {
            1.0
        };
        (week.days_until(first, day) as f64 + part) * week.day().0
    }

    fn day(&self, days: f64) -> Date {
        // From a float, which takes the nearest there is: past the year 9999 is as far.
        self.week.days_on(self.week.first_day(self.today), days as i64)
    }

    /// The day by which something is likely done; None if that can't be told.
    pub fn likely(&self, row: Row) -> Option<Date> {
        let (_, end) = self.extent(row).filter(|_| !self.undated.contains_key(&row))?;
        Some(self.ends_on(end))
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

/// What something waits for: a leaf being done, or a group being finished. A group is an open item with more under
/// it that's open. It takes no time of its own: it's finished once what's under it is, and all that it requires itself.
/// What's under it needn't wait for that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Node {
    Leaf(Row),
    Group(Row),
}

fn node(plan: &Plan, item: &Item) -> Node {
    if plan.is_leaf(item) {
        Node::Leaf(item.row)
    } else {
        Node::Group(item.row)
    }
}

/// What every open item must follow. Requirements already done are no constraint.
fn dependencies(plan: &Plan) -> BTreeMap<Node, HashSet<Node>> {
    let required = |item: &Item| -> HashSet<Node> {
        let open = plan.requires(item).into_iter().filter(|r| r.is_open());
        open.map(|r| node(plan, r)).collect()
    };
    let mut out = BTreeMap::new();
    for item in plan.items().filter(|i| i.is_open()) {
        let (at, mut needs) = (node(plan, item), required(item));
        if let Node::Group(_) = at {
            let mut under: Vec<&Item> = plan.children(item).filter(|c| c.is_open()).collect();
            let mut seen = HashSet::new();
            while let Some(child) = under.pop() {
                if !seen.insert(child.row) {
                    continue;
                }
                needs.insert(node(plan, child));
                // It may be settled before what's under it is done, and this may not.
                if child.is_decision() {
                    under.extend(plan.children(child).filter(|c| c.is_open()));
                }
            }
        }
        out.insert(at, needs);
    }
    // A decision is taken to come after what's under it, unless something there waits for the decision.
    let (_, stuck) = in_turn(&out);
    for at in stuck {
        if let (Node::Group(row), Some(needs)) = (at, out.get_mut(&at))
            && let Some(item) = plan.at(row).filter(|i| i.is_decision())
        {
            *needs = required(item);
        }
    }
    out
}

/// What has no likely date: what waits with no day to go by, all that follows that, and what it's under. A decision may
/// be settled before what's under it, so it isn't held by that, nor does it follow it any more.
fn undated(plan: &Plan, needs: &mut BTreeMap<Node, HashSet<Node>>, never: &HashMap<Row, Row>) -> HashMap<Row, Row> {
    let row = |n: &Node| match n {
        Node::Leaf(row) | Node::Group(row) => *row,
    };
    let is_required = |by: Row, target: Row| plan.at(by).is_some_and(|i| i.required_rows.contains(&target));
    let is_grouped = |by: Row| plan.at(by).is_some_and(|i| i.is_decision());
    let mut out = never.clone();
    if out.is_empty() {
        return out;
    }
    let followers = dependents(needs);
    let mut todo: Vec<Node> = needs.keys().filter(|n| never.contains_key(&row(n))).copied().collect();
    while let Some(node) = todo.pop() {
        let Some(cause) = out.get(&row(&node)).copied() else {
            continue;
        };
        for next in followers.get(&node).into_iter().flatten() {
            let by = row(next);
            if (!is_grouped(by) || is_required(by, row(&node))) && !out.contains_key(&by) {
                out.insert(by, cause);
                todo.push(*next);
            }
        }
    }
    for (node, needed) in needs.iter_mut() {
        if is_grouped(row(node)) && !out.contains_key(&row(node)) {
            needed.retain(|n| !out.contains_key(&row(n)));
        }
    }
    out
}

/// The leaves that nobody has, and all that follows them.
fn on_untaken(plan: &Plan, leaves: &[&Item], needs: &BTreeMap<Node, HashSet<Node>>) -> HashSet<Row> {
    let there = plan
        .people
        .iter()
        .flat_map(|p| p.iter())
        .filter(|p| !p.is_gone(plan.today));
    if there.count() < 2 {
        return HashSet::new();
    }
    let is_untaken = |i: &&&Item| doers(plan, i).is_empty() && duration(plan, i).0 > 0.0;
    let mut todo: Vec<Node> = leaves.iter().filter(is_untaken).map(|i| node(plan, i)).collect();
    let followers = dependents(needs);
    let mut out: HashSet<Node> = todo.iter().copied().collect();
    while let Some(one) = todo.pop() {
        let next = followers.get(&one).into_iter().flatten().copied();
        todo.extend(next.filter(|n| out.insert(*n)));
    }
    let row = |n: Node| match n {
        Node::Leaf(row) | Node::Group(row) => row,
    };
    out.into_iter().map(row).collect()
}

/// Everything after all that it follows, and what never can be, as it's in a cycle or follows one.
fn in_turn(needs: &BTreeMap<Node, HashSet<Node>>) -> (Vec<Node>, Vec<Node>) {
    let mut waiting: HashMap<Node, usize> = needs.iter().map(|(n, needed)| (*n, needed.len())).collect();
    let dependents = dependents(needs);
    let mut order: Vec<Node> = needs.iter().filter(|(_, n)| n.is_empty()).map(|(n, _)| *n).collect();
    let mut at = 0;
    while let Some(node) = order.get(at).copied() {
        at += 1;
        for next in dependents.get(&node).into_iter().flatten() {
            if let Some(waits) = waiting.get_mut(next) {
                *waits -= 1;
                if *waits == 0 {
                    order.push(*next);
                }
            }
        }
    }
    let stuck = needs.keys().filter(|n| waiting.get(n).is_some_and(|w| *w > 0));
    (order, stuck.copied().collect())
}

/// What follows each thing itself.
fn dependents(needs: &BTreeMap<Node, HashSet<Node>>) -> HashMap<Node, Vec<Node>> {
    let mut out: HashMap<Node, Vec<Node>> = HashMap::new();
    for (node, needed) in needs {
        needed.iter().for_each(|n| out.entry(*n).or_default().push(*node));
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

/// Work already in progress goes first, then what `next` would put first: what isn't early, then by `Plan::turn`.
pub(super) type Priority = (bool, bool, usize, Row);

/// Someone with open work assigned to them, or a member of a team.
struct Worker {
    is_free: bool,
    /// They work at this time.
    is_on: bool,
    /// The hours of work left to start that they have, or that their own team has and nobody does, with what's shared
    /// counted by the share.
    owed: f64,
    /// The same of what they have by name alone, and when they'll have done what they do now.
    named: f64,
    until: f64,
    /// When they'll be through all of that, if it's been asked since any of it changed.
    through: Cell<Option<f64>>,
    /// What of theirs can start. Work that several have is in each one's, and stays there once one has begun it.
    ready: BinaryHeap<Reverse<Priority>>,
    /// What they did last.
    last: Option<Row>,
}

/// Who there is to do the work, and what each could do now.
struct Crew {
    people: Vec<Worker>,
    /// What can start that nobody has, nor any team.
    unassigned: BinaryHeap<Reverse<Priority>>,
    /// What can start that nobody has, but a team does.
    pools: Pools,
    /// The spare ones work at this time.
    is_on: bool,
    /// Who won't do what's theirs, as they'd have left before it's done.
    cannot: HashSet<(Row, usize)>,
    /// How many are free who have nothing assigned to them.
    spare: usize,
    /// How many more things can be done at once.
    room: usize,
}

impl Crew {
    /// Of some people, whoever is free and would have something done the soonest, then who has the least left to do.
    fn freest(&self, among: impl Iterator<Item = usize>, end: impl Fn(usize) -> Option<f64>) -> Option<usize> {
        among
            .filter_map(|who| Some((who, self.people.get(who)?)))
            .filter(|(_, person)| person.is_free && person.is_on)
            .filter_map(|(who, person)| Some((At(end(who)?), At(person.owed), who)))
            .min()
            .map(|(.., who)| who)
    }

    /// Pass over what's begun in what no one person has.
    fn clear(&mut self, begun: &HashMap<Row, Bar>) {
        self.pools.clear(|row| begun.contains_key(&row));
        while self
            .unassigned
            .peek()
            .is_some_and(|Reverse((.., row))| begun.contains_key(row))
        {
            self.unassigned.pop();
        }
    }

    /// Whether something that nobody has is better left to another who may do it, by someone with work of their own to
    /// begin: the other `can`, and is through theirs sooner. `through`: when someone has done so many hours from a time
    /// on, never if they'd have left.
    fn is_anothers(
        &self,
        who: usize,
        mut others: impl Iterator<Item = usize>,
        can: impl Fn(usize) -> bool,
        through: impl Fn(usize, f64, f64) -> f64,
    ) -> bool {
        let of = |who: usize| {
            let Some(person) = self.people.get(who) else {
                return f64::INFINITY;
            };
            let known = person.through.get();
            let at = known.unwrap_or_else(|| through(who, person.until, person.named));
            person.through.set(Some(at));
            at
        };
        let theirs = of(who);
        others.any(|other| of(other) + DUST < theirs && can(other))
    }

    /// The next thing to start, and which person does it, or None for one of the spare ones. Nothing, if
    /// all that's ready waits for someone. `end`: when someone would have done something they begin now, or None if
    /// they'd have left.
    fn next(
        &mut self,
        reach: &Reach,
        begun: &HashMap<Row, Bar>,
        end: impl Fn(usize, Row) -> Option<f64>,
        through: impl Fn(usize, f64, f64) -> f64,
    ) -> Option<(Row, Option<usize>)> {
        if self.room == 0 {
            return None;
        }
        self.clear(begun);
        for person in self.people.iter_mut().filter(|p| p.is_free && p.is_on) {
            while person
                .ready
                .peek()
                .is_some_and(|Reverse((.., row))| begun.contains_key(row))
            {
                person.ready.pop();
            }
        }
        // In order, and for one thing that several could do, whose own team has it, then who would have it done the
        // soonest, then who has the least left to do.
        let mut first: Option<(Choice, At, At, usize)> = None;
        for (who, person) in self.people.iter().enumerate() {
            if !person.is_free || !person.is_on {
                continue;
            }
            let theirs = person.ready.peek().map(|Reverse(p)| *p);
            let choice = self.pools.choice(
                reach,
                who,
                theirs,
                |row| end(who, row),
                |row| self.is_anothers(who, reach.who_may(row), |other| end(other, row).is_some(), &through),
            );
            let choice = choice.map(|choice| {
                let (.., row) = choice.0;
                (choice, At(end(who, row).unwrap_or(f64::INFINITY)), At(person.owed), who)
            });
            first = first.into_iter().chain(choice).min();
        }
        let unassigned = self.unassigned.peek().map(|Reverse(p)| *p);
        let is_spare = self.spare > 0 && self.is_on;
        let anyone = unassigned.and_then(|(is_new, .., row)| {
            let all = 0..self.people.len();
            let is_left = |who: usize| {
                let has_own = self.people.get(who).is_some_and(|p| !p.ready.is_empty());
                is_new
                    && !is_spare
                    && has_own
                    && self.is_anothers(who, all.clone(), |other| end(other, row).is_some(), &through)
            };
            self.freest(all.clone(), |who| end(who, row).filter(|_| !is_left(who)))
        });
        if let Some(priority) = unassigned
            && (is_spare || anyone.is_some())
            && first.is_none_or(|((f, _), ..)| priority < f)
        {
            self.unassigned.pop();
            return Some((priority.3, if is_spare { None } else { anyone }));
        }
        let (((.., row), _), .., who) = first?;
        Some((row, Some(who)))
    }

    /// Have someone begin something. What they did before it, if they're one of the people.
    fn begin(&mut self, row: Row, who: Option<usize>) -> Option<Row> {
        self.room -= 1;
        let Some(who) = who else {
            self.spare -= 1;
            return None;
        };
        let person = self.people.get_mut(who)?;
        person.is_free = false;
        person.last.replace(row)
    }

    fn end(&mut self, who: Option<usize>) {
        self.room += 1;
        match who {
            None => self.spare += 1,
            Some(who) => self.people.get_mut(who).into_iter().for_each(|p| p.is_free = true),
        }
    }
}

struct Builder<'p> {
    plan: &'p Plan,
    /// Who has each leaf that someone has, by their place in the crew. In order: shares added up in another come to a
    /// little more or less, and whoever has the least left to do is then someone else.
    has: BTreeMap<Row, Vec<usize>>,
    /// Who may do what a team has and nobody does.
    reach: Reach,
    /// What a team has that nobody there will be left to do.
    nobodys: HashSet<Row>,
    /// The days each person works, and those of anyone else.
    paces: Vec<Pace>,
    anyone: Pace,
    /// Which person did each leaf, if one of them did.
    by: HashMap<Row, usize>,
    needs: BTreeMap<Node, HashSet<Node>>,
    waiting: HashMap<Node, usize>,
    dependents: HashMap<Node, Vec<Node>>,
    /// How many milestones each leaf's own are waiting for, while there are any.
    early: HashMap<Row, usize>,
    /// The leaves that each milestone makes early.
    ahead: HashMap<Row, Vec<Row>>,
    /// The milestones that make something early, by when they're done.
    over: BinaryHeap<Reverse<(At, Row)>>,
    /// What can start, and has been put where whoever may do it looks.
    offered: HashSet<Row>,
    /// Everything placed, in the order it was: each after what it follows.
    times: Vec<(Node, f64, f64)>,
    ends: HashMap<Node, f64>,
    bars: HashMap<Row, Bar>,
    /// The time from which each thing that waits can go on.
    from: HashMap<Row, f64>,
    /// What must wait until a time, by that time.
    later: BinaryHeap<Reverse<(At, Row)>>,
    unlimited: bool,
}

impl Builder<'_> {
    fn duration(&self, row: Row) -> (f64, bool) {
        self.plan.at(row).map_or((0.0, false), |item| duration(self.plan, item))
    }

    fn pace(&self, who: Option<usize>) -> &Pace {
        who.and_then(|who| self.paces.get(who)).unwrap_or(&self.anyone)
    }

    /// When someone would have done something they begin at a time. None if they'd have left.
    fn end(&self, row: Row, who: Option<usize>, start: f64) -> Option<f64> {
        self.pace(who).end(start, self.duration(row).0)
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
                    let end = self
                        .end(row, self.by.get(&row).copied(), start)
                        .unwrap_or(start + hours);
                    self.bars.insert(
                        row,
                        Bar {
                            start,
                            end,
                            placeholder,
                            critical: false,
                        },
                    );
                    end
                }
            };
            self.times.push((node, start, end));
            self.ends.insert(node, end);
            let (Node::Leaf(row) | Node::Group(row)) = node;
            if self.ahead.contains_key(&row) {
                self.over.push(Reverse((At(end), row)));
            }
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
        let (Node::Leaf(row) | Node::Group(row)) = node;
        let earliest = self.from.get(&row).copied().unwrap_or_default().max(earliest);
        match node {
            // With no limit, only what someone has can have to wait for them.
            Node::Leaf(row) if self.duration(row).0 > 0.0 && (!self.unlimited || self.has.contains_key(&row)) => {
                self.later.push(Reverse((At(earliest), row)));
                None
            }
            Node::Leaf(row) if self.duration(row).0 > 0.0 => {
                Some((node, self.anyone.on_from(earliest).unwrap_or(earliest)))
            }
            _ => Some((node, earliest)),
        }
    }

    /// The people there are, with nothing begun.
    fn crew(&self, many: usize, workers: Workers) -> Crew {
        let mut owed = vec![0.0; many];
        for (row, who) in &self.has {
            for person in who {
                if let Some(owed) = owed.get_mut(*person) {
                    *owed += self.share(*row, who.len());
                }
            }
        }
        let is_open = |row: &Row| !self.has.contains_key(row) && self.needs.contains_key(&Node::Leaf(*row));
        for row in self.reach.rows().filter(is_open) {
            let who = self.reach.whose(row);
            for person in &who {
                let share = self.share(row, who.len());
                owed.get_mut(*person).into_iter().for_each(|owed| *owed += share);
            }
        }
        // More people than leaves have nothing to do.
        let room = match workers {
            Workers::Limit(n) => n.clamp(1, self.needs.len().max(1)),
            _ => self.needs.len().max(1),
        };
        let person = |owed| Worker {
            is_free: true,
            is_on: true,
            owed,
            named: 0.0,
            until: 0.0,
            through: Cell::new(None),
            ready: BinaryHeap::new(),
            last: None,
        };
        let mut people: Vec<Worker> = owed.into_iter().map(person).collect();
        for (row, who) in &self.has {
            for one in who {
                let share = self.share(*row, who.len());
                people.get_mut(*one).into_iter().for_each(|p| p.named += share);
            }
        }
        Crew {
            people,
            unassigned: BinaryHeap::new(),
            pools: Pools::new(&self.reach),
            is_on: true,
            cannot: HashSet::new(),
            spare: room.saturating_sub(many),
            room,
        }
    }

    /// One person's part of the hours of what several have.
    fn share(&self, row: Row, among: usize) -> f64 {
        self.duration(row).0 / f64::from(u32::try_from(among).unwrap_or(u32::MAX))
    }

    /// What can start that nobody has: for its team, or for anyone if it has none.
    fn offer(&self, crew: &mut Crew, priority: Priority) {
        if self.reach.has(priority.3) {
            crew.pools.push(&self.reach, priority);
        } else {
            crew.unassigned.push(Reverse(priority));
        }
    }

    fn priority(&self, row: Row) -> Priority {
        let item = self.plan.at(row);
        let is_started = item.is_some_and(|i| i.status.is_under_way());
        let turn = item.map_or(usize::MAX, |i| self.plan.turn(i));
        (!is_started, !is_started && self.early.contains_key(&row), turn, row)
    }

    /// Something can start: it's for whoever has it, or for its team or anyone if nobody does.
    fn put(&mut self, crew: &mut Crew, row: Row) {
        self.offered.insert(row);
        let priority = self.priority(row);
        let Some(having) = self.has.get(&row) else {
            return self.offer(crew, priority);
        };
        for who in having {
            let person = crew.people.get_mut(*who);
            person.into_iter().for_each(|p| p.ready.push(Reverse(priority)));
        }
    }

    /// What has waited for milestones that are done by now isn't early any more. If it's been put where it's looked for,
    /// it's put there again, further on: what it was put there as before is passed over once it's begun.
    fn go_on(&mut self, crew: &mut Crew, now: At) {
        while let Some(Reverse((end, milestone))) = self.over.peek().copied()
            && end <= now
        {
            self.over.pop();
            for row in self.ahead.remove(&milestone).unwrap_or_default() {
                let Some(left) = self.early.get_mut(&row) else { continue };
                *left -= 1;
                if *left == 0 {
                    self.early.remove(&row);
                    if self.offered.contains(&row) && !self.bars.contains_key(&row) {
                        self.put(crew, row);
                    }
                }
            }
        }
    }

    /// Who is there at a time, and what those who are leaving won't get done, which is then for its team or for anyone
    /// if nobody else has it.
    fn attend(&mut self, crew: &mut Crew, now: f64) {
        crew.is_on = self.anyone.is_on(now);
        let mut open = Vec::new();
        for (who, (person, pace)) in crew.people.iter_mut().zip(&self.paces).enumerate() {
            person.is_on = pace.is_on(now);
            if !pace.is_leaving() {
                continue;
            }
            let waiting = std::mem::take(&mut person.ready).into_iter();
            let waiting = waiting.filter(|Reverse((.., row))| !self.bars.contains_key(row));
            let (can, cannot): (Vec<_>, Vec<_>) =
                waiting.partition(|Reverse((.., row))| self.end(*row, Some(who), now).is_some());
            person.ready = can.into();
            for Reverse(priority) in cannot {
                let row = priority.3;
                crew.cannot.insert((row, who));
                let mut having = self.has.get(&row).into_iter().flatten();
                if having.all(|who| crew.cannot.contains(&(row, *who))) {
                    open.push(priority);
                }
            }
        }
        open.into_iter().for_each(|priority| self.offer(crew, priority));
        // What nobody in its team will be there to finish is in the way of the rest.
        while self.paces.iter().any(Pace::is_leaving) {
            let is_over = |row: &Row| {
                let mut who = self.reach.who_may(*row);
                !self.bars.contains_key(row) && !who.any(|who| self.end(*row, Some(who), now).is_some())
            };
            let over: Vec<Row> = crew.pools.first().filter(is_over).collect();
            if over.is_empty() {
                break;
            }
            self.nobodys.extend(over);
            crew.pools
                .clear(|row| self.nobodys.contains(&row) || self.bars.contains_key(&row));
        }
    }

    /// The next time that someone free is back who has something to begin. With nothing left for them, whoever comes
    /// back after someone else goes would have no end.
    fn back(&self, crew: &Crew, now: f64) -> Option<At> {
        let is_left = !crew.unassigned.is_empty();
        let has_some = |p: &Worker| p.ready.iter().any(|Reverse((.., row))| !self.bars.contains_key(row));
        let may_take = |who: usize| {
            let is_theirs = |row: Row| !self.bars.contains_key(&row) && self.end(row, Some(who), now).is_some();
            crew.pools.is_any_for(&self.reach, who, is_theirs)
        };
        let away = crew.people.iter().zip(&self.paces).enumerate();
        let away = away.filter(|(who, (p, _))| p.is_free && !p.is_on && (is_left || has_some(p) || may_take(*who)));
        let spare = (crew.spare > 0 && !crew.is_on && is_left).then_some(&self.anyone);
        let back = away.map(|(_, (_, pace))| pace).chain(spare);
        let back = back.filter_map(|pace| pace.on_from(now));
        back.filter(|at| *at > now).map(At).min()
    }

    /// From one time that someone is free or something can start to the next, begin all that can be, in
    /// order.
    fn share_out(&mut self, mut crew: Crew) {
        let mut busy: BinaryHeap<Reverse<(At, Option<usize>)>> = BinaryHeap::new();
        let mut now = At(0.0);
        loop {
            while let Some(Reverse((end, who))) = busy.peek().copied()
                && end <= now
            {
                busy.pop();
                crew.end(who);
            }
            self.go_on(&mut crew, now);
            while let Some(Reverse((when, row))) = self.later.peek().copied()
                && when <= now
            {
                self.later.pop();
                self.put(&mut crew, row);
            }
            self.attend(&mut crew, now.0);
            // Whoever is free would begin what's theirs only now.
            crew.people.iter_mut().for_each(|p| p.through = Cell::new(None));
            while let Some((row, who)) = crew.next(
                &self.reach,
                &self.bars,
                |who, row| self.end(row, Some(who), now.0),
                |who, until, hours| {
                    self.pace(Some(who))
                        .end(until.max(now.0), hours)
                        .unwrap_or(f64::INFINITY)
                },
            ) {
                let had = self.has.get(&row).cloned().unwrap_or_else(|| self.reach.whose(row));
                let share = self.share(row, had.len().max(1));
                for person in &had {
                    crew.people.get_mut(*person).into_iter().for_each(|p| p.owed -= share);
                }
                for person in self.has.get(&row).into_iter().flatten() {
                    if let Some(person) = crew.people.get_mut(*person) {
                        person.named -= share;
                        person.through = Cell::new(None);
                    }
                }
                if let Some(before) = crew.begin(row, who) {
                    // It follows that as much as if it required it, for the longest chain.
                    self.dependents
                        .entry(Node::Leaf(before))
                        .or_default()
                        .push(Node::Leaf(row));
                }
                self.by.extend(who.map(|who| (row, who)));
                let end = self.end(row, who, now.0).unwrap_or(now.0 + self.duration(row).0);
                if let Some(person) = who.and_then(|who| crew.people.get_mut(who)) {
                    person.until = end;
                    person.through = Cell::new(None);
                }
                busy.push(Reverse((At(end), who)));
                self.place(Node::Leaf(row), now.0);
            }
            crew.clear(&self.bars);
            let ends = busy.peek().map(|Reverse((end, _))| *end);
            let starts = self.later.peek().map(|Reverse((when, _))| *when);
            let back = self.back(&crew, now.0);
            match ends.into_iter().chain(starts).chain(back).min() {
                Some(next) => now = next,
                // All who could have done the rest have left, and someone has to.
                None if crew.spare == 0 && !crew.unassigned.is_empty() => crew.spare = 1,
                None => break,
            }
        }
    }

    /// Mark the leaves with no slack: delaying any of them delays the finish. Backwards, what follows
    /// a leaf comes before it.
    fn mark_critical(&mut self) {
        let finish = self.bars.values().map(|b| b.end).fold(0.0, f64::max);
        let mut latest: HashMap<Node, f64> = HashMap::new(); // the latest each could start
        let mut slack: HashMap<Node, f64> = HashMap::new();
        for (node, start, end) in self.times.iter().rev() {
            let followers = self
                .dependents
                .get(node)
                .into_iter()
                .flatten()
                .filter_map(|f| latest.get(f));
            let by = followers.copied().fold(finish, f64::min);
            let (free, at) = match node {
                Node::Group(_) => (0.0, by - (end - start)),
                Node::Leaf(row) => {
                    let pace = self.pace(self.by.get(row).copied());
                    pace.latest(*start, *end, self.duration(*row).0, by)
                }
            };
            latest.insert(*node, at);
            slack.insert(*node, free);
        }
        for (row, bar) in &mut self.bars {
            let slack = slack.get(&Node::Leaf(*row)).copied().unwrap_or(f64::INFINITY);
            bar.critical = bar.end > bar.start && slack.abs() < 1e-6;
        }
    }
}

/// Whose time an item takes, any one of them: who it's assigned to, or for a decision that's assigned to
/// nobody, its owner. Owning a task is answering for it, not doing it.
/// Someone who has left does nothing.
pub(super) fn doers<'p>(plan: &Plan, item: &'p Item) -> Vec<&'p Handle> {
    let doing = plan.doing(item);
    if doing.is_empty() && item.is_decision() {
        return plan.answering(item).into_iter().collect();
    }
    doing
}

/// Everyone who has open work or could be given some, in order. With as many people as the work allows, what a team has
/// needs none of its own.
fn crew<'p>(plan: &'p Plan, leaves: &[&'p Item], workers: Workers) -> BTreeSet<&'p Handle> {
    let mut out = assigned(plan, leaves);
    if workers != Workers::All {
        out.extend(pools::members(plan));
    }
    out
}

/// The latest, in hours from now, that each leaf can start for it, and what follows it, to be done by the dates that
/// they're due; and for a group, that what it follows can be done.
fn latest_starts(plan: &Plan, needs: &BTreeMap<Node, HashSet<Node>>, week: &WorkWeek) -> HashMap<Row, f64> {
    let today = week.first_day(plan.today);
    let due_by = |item: &Item| {
        let last = week.last_day(plan.effective_due(item)?.0);
        let days = if last < today {
            1 - week.days_until(last, today)
        } else {
            week.days_until(today, last) + 1
        };
        Some(days as f64 * week.day().0)
    };
    let followers = dependents(needs);
    let mut starts: HashMap<Row, f64> = HashMap::new();
    for node in in_turn(needs).0.into_iter().rev() {
        let (Node::Leaf(row) | Node::Group(row)) = node;
        let Some(item) = plan.at(row) else { continue };
        let after = followers.get(&node).into_iter().flatten();
        let after = after.filter_map(|(Node::Leaf(f) | Node::Group(f))| starts.get(f).copied());
        if let Some(end) = after.chain(due_by(item)).reduce(f64::min) {
            let hours = if let Node::Leaf(_) = node {
                duration(plan, item).0
            } else {
                0.0
            };
            starts.insert(row, end - hours);
        }
    }
    starts
}

/// The last day on which what each open item requires can be done, for it, and what follows it, to be done by the dates
/// that they're due. Nothing for what no date hangs on.
pub fn last_days(plan: &Plan) -> HashMap<Row, Date> {
    let week = &plan.week;
    let today = week.first_day(plan.today);
    let day = |hours: f64| {
        let days = (week.days_in(Hours(hours)) - DUST).ceil() as i64 - 1;
        if days >= 0 {
            return week.days_on(today, days);
        }
        (days..0).fold(today, |day, _| week.last_day(days_after(day, -1)))
    };
    let all = latest_starts(plan, &dependencies(plan), week);
    all.into_iter().map(|(row, hours)| (row, day(hours))).collect()
}

/// Everyone who has open work, in order.
fn assigned<'p>(plan: &Plan, leaves: &[&'p Item]) -> BTreeSet<&'p Handle> {
    leaves.iter().flat_map(|i| doers(plan, i)).collect()
}

/// How many people there are, as a number or all.
fn counted(workers: Workers, assigned: usize) -> Workers {
    match workers {
        Workers::Assigned => Workers::Limit(assigned.max(1)),
        said => said,
    }
}

/// How many people the config says there are, as a number or all.
pub fn workers(plan: &Plan) -> Workers {
    match plan.config.workers() {
        Workers::Assigned => counted(
            Workers::Assigned,
            crew(plan, &open_leaves(plan), Workers::Assigned).len(),
        ),
        said => said,
    }
}

/// Schedule the whole plan with some people, or as many as the work allows. Of what can start, whoever is free takes
/// what `next` would put first: see `Plan::ready`. Looking at part of a plan moves no dates: the rest still has to
/// be done by the same people.
pub fn build(plan: &Plan, workers: Workers) -> Schedule {
    built(plan, workers, |_| true)
}

/// With some of those who work other than as the project does taken to work as it does.
fn built(plan: &Plan, workers: Workers, is_apart: impl Fn(&Handle) -> bool) -> Schedule {
    let mut nobodys = HashSet::new();
    loop {
        let (out, more) = laid(plan, workers, &is_apart, &nobodys);
        // Who could have done it leaves first, which can be told only by laying the rest out: then it's out from the
        // start, with what follows it.
        if more.is_empty() {
            return out;
        }
        nobodys.extend(more);
    }
}

/// The schedule without some leaves that nobody is there to do, and any more of those that it finds.
fn laid(
    plan: &Plan,
    workers: Workers,
    is_apart: impl Fn(&Handle) -> bool,
    nobodys: &HashSet<Row>,
) -> (Schedule, HashSet<Row>) {
    let leaves = open_leaves(plan);
    let names = crew(plan, &leaves, workers);
    let theirs = |who: &Handle| plan.people.as_ref()?.get(who).filter(|_| is_apart(who));
    let theirs: Vec<Option<&Person>> = names.iter().map(|who| theirs(who)).collect();
    // The days that go by here are all those on which anyone works.
    let weeks = theirs.iter().flatten().map(|p| calendar::week_of(p, &plan.week));
    let week = weeks.fold(plan.week, |all, one| all.and_days_of(&one));
    let pace = |person: Option<&Person>| Pace::new(person, &plan.week, &week, plan.today);
    let people: HashMap<&Handle, usize> = names.into_iter().zip(0..).collect();
    let workers = counted(workers, people.len());
    let mut needs = dependencies(plan);
    let mut held = waiting::days(plan);
    let limited = leaves.iter().copied().filter(|_| workers != Workers::All);
    let mut reach = Reach::new(plan, &people, limited);
    let is_nobodys = |i: &&&Item| {
        let is_open = doers(plan, i).is_empty() && reach.has(i.row) && duration(plan, i).0 > 0.0;
        nobodys.contains(&i.row) || is_open && reach.who_may(i.row).next().is_none()
    };
    for item in leaves.iter().filter(is_nobodys) {
        held.never.entry(item.row).or_insert(item.row);
    }
    let undated = undated(plan, &mut needs, &held.never);
    // What has no place here takes none of their time.
    let has = leaves
        .iter()
        .filter(|i| !doers(plan, i).is_empty() && !undated.contains_key(&i.row));
    let has = has.map(|i| {
        let who: BTreeSet<usize> = doers(plan, i).iter().filter_map(|a| people.get(*a).copied()).collect();
        (i.row, who.into_iter().collect())
    });
    needs.retain(|n, _| {
        let (Node::Leaf(row) | Node::Group(row)) = n;
        !undated.contains_key(row)
    });
    let mut on_untaken = on_untaken(plan, &leaves, &needs);
    if !reach.is_empty() {
        reach.latest = latest_starts(plan, &needs, &week);
    }
    let today = week.first_day(plan.today);
    let from = held.from.into_iter().map(|(row, day)| {
        let days = week.days_until(today, week.first_day(day));
        (row, days as f64 * week.day().0)
    });
    let (mut early, mut ahead) = (HashMap::new(), HashMap::<Row, Vec<Row>>::new());
    for leaf in &leaves {
        for milestone in plan.milestones_before(leaf) {
            *early.entry(leaf.row).or_default() += 1;
            ahead.entry(milestone.row).or_default().push(leaf.row);
        }
    }
    let mut builder = Builder {
        plan,
        has: has.collect(),
        reach,
        nobodys: HashSet::new(),
        paces: theirs.iter().map(|p| pace(*p)).collect(),
        anyone: pace(None),
        by: HashMap::new(),
        waiting: needs.iter().map(|(n, needed)| (*n, needed.len())).collect(),
        dependents: dependents(&needs),
        early,
        ahead,
        over: BinaryHeap::new(),
        offered: HashSet::new(),
        times: Vec::with_capacity(needs.len()),
        ends: HashMap::with_capacity(needs.len()),
        bars: HashMap::with_capacity(leaves.len()),
        from: from.collect(),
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
    builder.share_out(builder.crew(people.len(), workers));
    // With a fixed number of workers, any leaf can delay the finish by occupying a worker, so "critical" only
    // means something when what each follows, and who has it, decide alone.
    if workers == Workers::All {
        builder.mark_critical();
    }
    let mut out = Schedule {
        today: plan.today,
        week,
        workers,
        bars: builder.bars,
        spans: HashMap::new(),
        at_risk: HashSet::new(),
        undated,
        on_untaken: HashSet::new(),
    };
    // Each leaf's extent, taken up through all that holds it.
    for leaf in &leaves {
        let Some((start, end)) = out.extent(leaf.row) else {
            continue;
        };
        for above in plan.ancestors(leaf) {
            let span = out.spans.entry(above.row).or_insert((start, end));
            *span = (span.0.min(start), span.1.max(end));
            if on_untaken.contains(&leaf.row) {
                on_untaken.insert(above.row);
            }
        }
    }
    out.on_untaken = on_untaken;
    out.spans.retain(|row, _| !out.bars.contains_key(row));
    for (node, end) in &builder.ends {
        // With nothing under it that has a place here, it's only the moment that it's finished.
        if let Node::Group(row) = node {
            let span = out.spans.entry(*row).or_insert((*end, *end));
            span.1 = span.1.max(*end);
        }
    }
    for item in plan.items().filter(|i| i.is_open()) {
        let Some((due, _)) = plan.effective_due(item) else {
            continue;
        };
        let is_risky = if out.undated.contains_key(&item.row) {
            !plan.is_shelved(item)
        } else {
            out.likely(item.row).is_some_and(|day| day > out.week.last_day(due))
        };
        if is_risky {
            out.at_risk.insert(item.row);
        }
    }
    (out, builder.nobodys)
}

/// Who has open work, or could be given some, and works other than as the project does: part-time, away for some days, or until their last.
fn apart(plan: &Plan, workers: Workers) -> Vec<&Handle> {
    let is_apart = |who: &&Handle| {
        let person = plan.people.as_ref().and_then(|p| p.get(who));
        person.is_some_and(|p| calendar::is_apart(p, &plan.week, plan.today))
    };
    crew(plan, &open_leaves(plan), workers)
        .into_iter()
        .filter(is_apart)
        .collect()
}

/// What's at risk only because of the days that someone doesn't work, and whose: it wouldn't be if they worked as the
/// project does. If it takes several of them, all.
pub fn at_risk_for<'p>(plan: &'p Plan, made: &Schedule) -> HashMap<Row, Vec<&'p Handle>> {
    let apart = apart(plan, made.workers);
    if apart.is_empty() || made.at_risk.is_empty() {
        return HashMap::new();
    }
    let without = built(plan, made.workers, |_| false).at_risk;
    let late: Vec<Row> = made.at_risk.difference(&without).copied().collect();
    if late.is_empty() {
        return HashMap::new();
    }
    let each: Vec<(&Handle, HashSet<Row>)> = apart
        .par_iter()
        .map(|one| (*one, built(plan, made.workers, |who| who != *one).at_risk))
        .collect();
    let whose = |row: &Row| -> Vec<&'p Handle> {
        let alone = each.iter().filter(|(_, at_risk)| !at_risk.contains(row));
        alone.map(|(who, _)| *who).collect()
    };
    let whose = |row: Row| {
        let some = whose(&row);
        (row, if some.is_empty() { apart.clone() } else { some })
    };
    late.into_iter().map(whose).collect()
}

/// `the days ana and ben don't work`; and of more than a few, how many.
pub fn whose_days<T: fmt::Display>(who: &[T]) -> String {
    match who {
        [one] => format!("the days {one} doesn't work"),
        [some @ .., last] if some.len() < 3 => {
            format!("the days {} and {last} don't work", text::join(some, ", "))
        }
        _ => format!("the days {} people don't work", who.len()),
    }
}

/// What can't be done by its due date by the people there are, taking what `next` would put first: what "at risk" means wherever it's said.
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
    let needs = dependencies(plan);
    // The first level free after each.
    let mut after: HashMap<Node, usize> = HashMap::new();
    for node in in_turn(&needs).0 {
        let needed = needs.get(&node).into_iter().flatten().filter_map(|n| after.get(n));
        let at = needed.copied().max().unwrap_or(0);
        after.insert(node, if let Node::Leaf(_) = node { at + 1 } else { at });
    }
    let ranks = plan.ranks();
    let mut sorted: Vec<Row> = open_leaves(plan).iter().map(|i| i.row).collect();
    sorted.sort_by_key(|r| (ranks.get(r).copied().unwrap_or(usize::MAX), *r));
    let mut columns: Vec<Vec<Row>> = Vec::new();
    for row in sorted {
        let at = after.get(&Node::Leaf(row)).map_or(0, |after| after - 1);
        if columns.len() <= at {
            columns.resize(at + 1, Vec::new());
        }
        if let Some(column) = columns.get_mut(at) {
            column.push(row);
        }
    }
    columns
}
