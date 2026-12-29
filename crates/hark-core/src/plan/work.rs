//! What to look at now.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
};

use jiff::civil::Date;
use serde::{Serialize, Serializer};

use super::{Item, Plan, Row, schedule::At};
use crate::{
    format::item::{Handle, Impact, ItemId, Kind, Role, Status},
    history::{Made, gitlog::date_of, worktrees},
};

/// Items that are todo in the plan here, and have been begun on branches that aren't merged, with those branches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Begun {
    /// For each that's still to do here, the branches that began it.
    on: BTreeMap<ItemId, Vec<String>>,
    /// Those that the last of their branches hands off, which the plan here doesn't say.
    handed: BTreeMap<ItemId, HandedOn>,
    /// The branches that say they began it, by the word of nobody the project trusts. They hold up nothing.
    maybe: BTreeMap<ItemId, Vec<String>>,
    /// Who has it there, by the first of its branches that says, where the plan here doesn't.
    by: BTreeMap<ItemId, Vec<Handle>>,
}

/// A start that others can see, and that the plan here doesn't have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    /// `origin/main`, or another branch.
    pub on: String,
    pub status: Status,
    pub by: Vec<Handle>,
    /// Whether it's on a remote only, and so as old as the last fetch.
    pub is_fetched: bool,
}

/// An item that isn't in the plan here, though branches have it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OnBranches {
    pub id: ItemId,
    #[serde(flatten)]
    pub item: Made,
    /// A remote's main first, if it has it.
    pub branches: Vec<String>,
}

/// The open questions that only branches ask.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AskedOnBranches {
    /// The day of the last fetch, if any of them is on a remote's branch.
    #[serde(serialize_with = "said")]
    pub fetched: Option<Date>,
    /// How many branches weren't read, so there may be more.
    pub branches_not_read: usize,
    pub questions: Vec<OnBranches>,
}

fn said<S: Serializer>(day: &Option<Date>, to: S) -> Result<S::Ok, S::Error> {
    day.map(|day| day.to_string()).serialize(to)
}

/// A hand-off that's on a branch only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandedOn {
    pub branch: String,
    pub to: Vec<Handle>,
}

impl Begun {
    pub fn new() -> Begun {
        Begun::default()
    }

    pub fn get(&self, id: &ItemId) -> Option<&Vec<String>> {
        self.on.get(id)
    }

    pub fn contains_key(&self, id: &ItemId) -> bool {
        self.on.contains_key(id)
    }

    pub fn is_empty(&self) -> bool {
        self.on.is_empty()
    }
}

/// What to look at now, each in order of urgency: yours first, then the soonest due, an item's own
/// date or an ancestor's, then plan order. What's ready is by `Turn`. Decisions are by how much each holds up
/// first.
#[derive(Debug)]
pub struct WorkLists<'p> {
    /// Handed to whoever asks, or to a team of theirs. What's handed to others is with what's started.
    pub handed: Vec<&'p Item>,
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
    fn add(&mut self, impact: Impact, many: usize) {
        let place = Impact::WORDS.len() - 1 - impact as usize;
        self.0.get_mut(place).into_iter().for_each(|n| *n += many);
    }
}

fn weight(item: &Item) -> Impact {
    item.impact.unwrap_or(Impact::UNSAID)
}

/// When an item has its turn, each part settling only what those before it leave tied: whether it's in progress,
/// whether it's a piece of something that is, its gravity, when it's due, how much is left, and its place in plan
/// order. Of what's in progress, only the date and the plan's order count. Whose it is and whether it's early go
/// before this, as those change with who asks and with what's done by then.
type Turn = (Reverse<bool>, Reverse<bool>, Reverse<Gravity>, Date, At, usize);

/// The items that involve someone, by how.
pub type Involving<'p> = BTreeMap<Role, Vec<&'p Item>>;

/// Yours first: what's assigned to you, then what you own.
fn rank(plan: &Plan, item: &Item, me: Option<&str>) -> u8 {
    match me {
        Some(me) if plan.is_for(item, me) => 0,
        Some(me) if item.owner.as_deref() == Some(me) => 1,
        _ => 2,
    }
}

impl Plan {
    /// The plan here hears of work on a branch only once that's merged, and until then would have it begun again.
    /// Reads git, once.
    pub fn begun_on_branches(&self) -> &Begun {
        self.begun.get_or_init(|| self.read_begun())
    }

    /// The branches that an item was begun on, if it's still to do here, as far as that's been read: it never waits for
    /// git.
    pub fn started_on(&self, item: &Item) -> &[String] {
        let known = self.begun.get().or_else(|| self.begun_before.get());
        let on = known
            .filter(|_| item.status == Status::Todo)
            .and_then(|b| b.get(&item.id));
        on.map(Vec::as_slice).unwrap_or_default()
    }

    /// Who has an item where it was begun, if the plan here doesn't say.
    pub fn started_by(&self, item: &Item) -> &[Handle] {
        let known = self.begun.get().or_else(|| self.begun_before.get());
        let by = known.filter(|_| !self.started_on(item).is_empty());
        by.and_then(|b| b.by.get(&item.id))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// The day that a remote's branch was last asked for, as far as this clone knows.
    pub fn fetched_on(&self, branch: &str) -> Option<Date> {
        Some(date_of(self.history.fetched(branch)?, &self.zone))
    }

    /// The items that branches have made and that aren't here, by id. Two may have the same one. Reads git, once.
    pub fn only_on_branches(&self) -> Vec<OnBranches> {
        let Some(branches) = self.branches() else {
            return Vec::new();
        };
        let ahead = branches.ahead.iter().map(|a| (&a.name, &a.made));
        let others = branches.all.iter().filter(|b| b.is_under_way() && !b.current);
        let all = ahead.chain(others.map(|b| (&b.name, &b.made)));
        let mut out: BTreeMap<(ItemId, &str), OnBranches> = BTreeMap::new();
        for (branch, (file, item)) in all.flat_map(|(branch, made)| made.iter().map(move |m| (branch, m))) {
            let Some((id, _)) = self.ids.split_name(file) else {
                continue;
            };
            if self.names().id_of(file).is_none() {
                let new = || OnBranches {
                    id: id.into(),
                    item: item.clone(),
                    branches: Vec::new(),
                };
                let it = out.entry((id.into(), file)).or_insert_with(new);
                it.branches.push(branch.clone());
            }
        }
        out.into_values().collect()
    }

    /// The open questions that only branches ask: someone's, and those that nobody has, or everyone's. None if there are
    /// none. Reads git, once.
    pub fn asked_on_branches(&self, who: Option<&str>) -> Option<AskedOnBranches> {
        let is_theirs = |made: &Made| {
            let mut have = made.owner.iter().chain(&made.assignees).peekable();
            have.peek().is_none() || who.is_none_or(|who| have.any(|h| h.as_str() == who))
        };
        let mut questions = self.only_on_branches();
        questions.retain(|q| q.item.kind == Kind::Decision && q.item.status.is_open() && is_theirs(&q.item));
        let first = questions.iter().flat_map(|q| &q.branches);
        let branches = self.branches().filter(|_| !questions.is_empty())?;
        let is_remote = |name: &&String| {
            let ahead = branches.ahead.as_ref().is_some_and(|a| a.name == **name);
            ahead || branches.all.iter().any(|b| b.remote && b.name == **name)
        };
        let fetched = first.into_iter().find(is_remote).and_then(|b| self.fetched_on(b));
        Some(AskedOnBranches {
            fetched,
            branches_not_read: branches.unread + branches.older,
            questions,
        })
    }

    /// Where someone else has begun an item that's still to do here, as far as this clone has it: on a remote's main, or
    /// on a branch. `who`: those whose own start it may be. A branch that's only here and names nobody is taken for
    /// theirs too. Reads git, once.
    pub fn begun_by_others(&self, item: &Item, who: &[Handle]) -> Option<Started> {
        let branches = self.branches().filter(|_| item.status == Status::Todo)?;
        let is_theirs = |by: &[Handle]| by.iter().any(|b| who.contains(b));
        let on_main = branches.ahead.iter().filter_map(|ahead| {
            let (status, by) = ahead.left.get(&item.id).filter(|(status, _)| status.is_begun())?;
            Some(Started {
                on: ahead.name.clone(),
                status: *status,
                by: by.clone(),
                is_fetched: true,
            })
        });
        let on_branches = branches
            .all
            .iter()
            .filter(|b| !b.current && b.begun().any(|id| *id == item.id));
        let on_branches = on_branches.map(|b| Started {
            on: b.name.clone(),
            status: b.set.get(&item.id).copied().unwrap_or(Status::InProgress),
            by: b.who.get(&item.id).cloned().unwrap_or_default(),
            is_fetched: b.remote,
        });
        on_main
            .chain(on_branches)
            .find(|s| !is_theirs(&s.by) && (s.is_fetched || !s.by.is_empty()))
    }

    /// The branches that say an item was begun, though not by anyone the project trusts, as far as that's been read.
    pub fn maybe_started_on(&self, item: &Item) -> &[String] {
        let known = self.begun.get().or_else(|| self.begun_before.get());
        let on = known
            .filter(|_| item.status == Status::Todo && self.started_on(item).is_empty())
            .and_then(|b| b.maybe.get(&item.id));
        on.map(Vec::as_slice).unwrap_or_default()
    }

    /// Who has an item next by a branch that isn't merged, as far as that's been read.
    pub fn handed_on_branch(&self, item: &Item) -> Option<&HandedOn> {
        let known = self.begun.get().or_else(|| self.begun_before.get())?;
        let on = known.handed.get(&item.id)?;
        // Once one of them is at it here, it has been taken up.
        let is_taken = item.status == Status::InProgress && on.to.iter().any(|who| item.is_assigned(who));
        (matches!(item.status, Status::Todo | Status::InProgress) && !is_taken).then_some(on)
    }

    /// What was begun when another plan was read, to go by until this one's is known.
    pub fn recall_begun(&self, begun: Begun) {
        let _ = self.begun_before.set(begun);
    }

    fn read_begun(&self) -> Begun {
        let mut out = Begun::new();
        let mut seen: HashSet<&ItemId> = HashSet::new();
        // What main has by now goes before any branch.
        let ahead = self.branches().and_then(|b| b.ahead.as_ref());
        for (id, (status, by)) in ahead.into_iter().flat_map(|a| &a.left) {
            let is_todo = |i: &&Item| !i.is_milestone() && i.status == Status::Todo;
            if let (Some(ahead), Some(_)) = (ahead, self.get(id).filter(is_todo).filter(|_| status.is_begun())) {
                out.on.entry(id.clone()).or_default().push(ahead.name.clone());
                if !by.is_empty() {
                    out.by.insert(id.clone(), by.clone());
                }
                if *status == Status::HandedOff && seen.insert(id) && !by.is_empty() {
                    let (branch, to) = (ahead.name.clone(), by.clone());
                    out.handed.insert(id.clone(), HandedOn { branch, to });
                }
            }
        }
        for branch in self.branches().into_iter().flat_map(|b| &b.all) {
            for id in branch.begun() {
                let Some(item) = self.get(id).filter(|i| !i.is_milestone()) else {
                    continue;
                };
                if item.status == Status::Todo {
                    out.on.entry(id.clone()).or_default().push(branch.name.clone());
                    if let Some(by) = branch.who.get(id) {
                        out.by.entry(id.clone()).or_insert_with(|| by.clone());
                    }
                }
                // The newest comes first, and says how it stands.
                if seen.insert(id)
                    && let Some(to) = branch.handed.get(id).filter(|to| !to.is_empty())
                {
                    let (branch, to) = (branch.name.clone(), to.clone());
                    out.handed.insert(id.clone(), HandedOn { branch, to });
                }
            }
            for id in branch.maybe_begun() {
                if self
                    .get(id)
                    .is_some_and(|i| !i.is_milestone() && i.status == Status::Todo)
                {
                    out.maybe.entry(id.clone()).or_default().push(branch.name.clone());
                }
            }
        }
        // Nor of what isn't committed, in the clone's other worktrees.
        for (item, begun) in worktrees::all_begun(self) {
            let name = begun.branch.unwrap_or_else(|| begun.path.display().to_string());
            let on = if begun.is_trusted { &mut out.on } else { &mut out.maybe };
            let on = on.entry(item.id.clone()).or_default();
            if !on.contains(&name) {
                on.push(name);
            }
        }
        out
    }

    /// `begun`: what branches have begun, which is in progress and not ready. A decision is still owed.
    pub fn work_lists(&self, me: Option<&str>, begun: &Begun) -> WorkLists<'_> {
        let above = self.dues();
        let due = |i: &Item| above.get(&i.row).copied().flatten();
        let ranks = self.ranks();
        let urgency = |i: &&Item| {
            (
                rank(self, i, me),
                due(i).unwrap_or(Date::MAX),
                ranks.get(&i.row).copied(),
            )
        };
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
        decisions.sort_by_key(|(d, holds)| (rank(self, d, me), Reverse(*holds)));
        let is_mine = |i: &Item| me.is_some_and(|me| self.is_handed_to(i, me));
        WorkLists {
            handed: chosen(&is_mine),
            started: chosen(&|i| {
                i.status.is_under_way() && !i.is_milestone() && !is_mine(i)
                    || begun.contains_key(&i.id) && !i.is_decision() && !is_mine(i)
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
        let mut out: Vec<Ready<'_>> = self
            .in_order()
            .filter(|i| self.is_ready(i))
            .map(|item| {
                let mut unlocks: Option<&Item> = None;
                for waiting in self.waiting_for(item) {
                    if weight(waiting) > unlocks.map_or(weight(item), weight) {
                        unlocks = Some(waiting);
                    }
                }
                let before = self.milestones_before(item).next();
                Ready { item, unlocks, before }
            })
            .collect();
        out.sort_by_key(|r| (rank(self, r.item, me), r.before.is_some(), self.turn(r.item)));
        out
    }

    /// The open milestones that the ones an item is under wait for: until they're done, it's early.
    pub(super) fn milestones_before(&self, item: &Item) -> impl Iterator<Item = &Item> {
        let above = self.ancestors(item).into_iter().filter(|a| a.is_milestone());
        above
            .flat_map(|a| self.blockers(a))
            .filter(|b| b.is_milestone() && b.is_open())
    }

    /// An open item's place in the order to take work in, whoever's it is: what `ready` and the schedule go by.
    pub(super) fn turn(&self, item: &Item) -> usize {
        let turns = self.turns.get_or_init(|| self.in_turns());
        turns.get(item.row.index()).copied().unwrap_or(usize::MAX)
    }

    fn in_turns(&self) -> Vec<usize> {
        let (dues, ranks, gravities) = (self.dues(), self.ranks(), self.gravities());
        let turn = |item: &Item| -> Turn {
            let due = dues.get(&item.row).copied().flatten().unwrap_or(Date::MAX);
            let rank = ranks.get(&item.row).copied().unwrap_or(usize::MAX);
            if item.status.is_under_way() {
                return (
                    Reverse(true),
                    Reverse(false),
                    Reverse(Gravity::default()),
                    due,
                    At(0.0),
                    rank,
                );
            }
            let is_piece = self.ancestors(item).iter().any(|a| a.status.is_under_way());
            let gravity = gravities.get(item.row.index()).copied().unwrap_or_default();
            (
                Reverse(false),
                Reverse(is_piece),
                Reverse(gravity),
                due,
                self.left(item),
                rank,
            )
        };
        let mut open: Vec<(Turn, Row)> = self.items().filter(|i| i.is_open()).map(|i| (turn(i), i.row)).collect();
        open.sort_unstable();
        let mut out = vec![usize::MAX; self.items.len()];
        for (n, (_, row)) in open.into_iter().enumerate() {
            out.get_mut(row.index()).into_iter().for_each(|at| *at = n);
        }
        out
    }

    /// Each open item's gravity. Following what waits for each in turn would take too long where much waits for much,
    /// so it's done for 64 of those that wait at a time, with a bit for each: an item's bits are its own, and those of
    /// all that require it.
    fn gravities(&self) -> Vec<Gravity> {
        let mut out = vec![Gravity::default(); self.items.len()];
        let open: Vec<&Item> = self.items().filter(|i| i.is_open()).collect();
        // What waits comes before what it waits for, but in a cycle, where it takes more than one time through.
        let placed: HashSet<Row> = self.order.iter().copied().collect();
        let stuck = open.iter().copied().filter(|i| !placed.contains(&i.row));
        let last_first: Vec<(usize, Vec<usize>)> = stuck
            .chain(
                self.in_order()
                    .filter(|i| i.is_open())
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev(),
            )
            .map(|i| {
                let by = self.required_by(i).filter(|by| by.is_open());
                (i.row.index(), by.map(|by| by.row.index()).collect())
            })
            .collect();
        let mut bits = vec![0_u64; self.items.len()];
        for impact in Impact::ALL {
            let alike: Vec<&&Item> = open.iter().filter(|i| weight(i) == *impact).collect();
            for some in alike.chunks(64) {
                bits.fill(0);
                for (n, item) in some.iter().enumerate() {
                    bits.get_mut(item.row.index()).into_iter().for_each(|b| *b = 1 << n);
                }
                loop {
                    let mut is_same = true;
                    for (row, by) in &last_first {
                        let of = by.iter().filter_map(|by| bits.get(*by)).fold(0, |all, one| all | one);
                        if let Some(own) = bits.get_mut(*row).filter(|own| of & !**own != 0) {
                            *own |= of;
                            is_same = false;
                        }
                    }
                    if is_same {
                        break;
                    }
                }
                for (gravity, bits) in out.iter_mut().zip(&bits) {
                    gravity.add(*impact, bits.count_ones() as usize);
                }
            }
        }
        out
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
        self.held_up(item).len()
    }

    /// They themselves.
    pub(crate) fn held_up(&self, item: &Item) -> Vec<&Item> {
        let mut waiting = self.waiting_for(item);
        // A milestone can't be done with a decision open under it, though it doesn't require it.
        let above = self
            .ancestors(item)
            .into_iter()
            .find(|a| a.is_milestone())
            .filter(|m| item.is_decision() && m.is_open() && !waiting.iter().any(|w| w.row == m.row));
        waiting.extend(above);
        waiting
    }

    /// Whether someone's last day is over.
    pub fn is_gone(&self, who: &str) -> bool {
        let person = self.people.as_ref().and_then(|p| p.get(who));
        person.is_some_and(|p| p.is_gone(self.today))
    }

    /// Who is doing an item: those it's assigned to who haven't left. What's assigned to a team, nobody is yet.
    pub fn doing<'p>(&self, item: &'p Item) -> Vec<&'p Handle> {
        let is_someone = |h: &&Handle| !self.is_gone(h) && self.team_called(h).is_none();
        item.assignees.iter().filter(is_someone).collect()
    }

    /// Whether whoever asks for something to do can be given this: it's for them, or it's for nobody, and no team's.
    pub(crate) fn is_anyones(&self, item: &Item, me: Option<&Handle>) -> bool {
        me.is_some_and(|me| self.is_for(item, me)) || item.assignees.iter().all(|h| self.is_gone(h))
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
            if let Some(role) = Role::ALL.iter().find(|r| {
                item.has_role(who, **r)
                    || **r == Role::Assignee && (self.is_for(item, who) || self.is_handed_to(item, who))
            }) {
                out.entry(*role).or_default().push(item);
            }
        }
        out
    }
}
