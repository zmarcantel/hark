//! Work in the schedule that a team has and nobody does: who may take it, and what each takes first.
//!
//! It goes to a member of the team, or of one below it. Each takes what their own team has first, then a level up at
//! a time. What's further up goes before that only when it would be late if they did theirs first, and would be so
//! sooner than theirs. Nobody from another team is lent, and leads aren't given work for leading.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap},
};

use super::{
    Item, Plan, Row,
    schedule::{At, Priority},
};
use crate::{
    format::item::Handle,
    teams::{Team, is_within},
};

/// Who may take what, by their places in the crew.
#[derive(Debug, Default)]
pub(super) struct Reach {
    /// The teams that have each leaf. In order, as each person's share of them is added up.
    of: BTreeMap<Row, Vec<usize>>,
    /// The members of each team, and of it with all below it.
    members: Vec<Vec<usize>>,
    people: Vec<Vec<usize>>,
    /// The teams that each person takes work from, with how many levels up it is.
    levels: Vec<Vec<(usize, usize)>>,
    /// The latest that each leaf can start for all that has a due date to be done by then.
    pub latest: HashMap<Row, f64>,
}

/// The members of the plan's teams who haven't left.
pub(super) fn members(plan: &Plan) -> impl Iterator<Item = &Handle> {
    let all = plan.teams.iter().flat_map(|t| t.iter()).flat_map(|t| &t.members);
    all.filter(|who| !plan.is_gone(who))
}

impl Reach {
    /// `leaves`: all of them, as whoever has one may leave before it's done.
    pub fn new<'p>(plan: &'p Plan, crew: &HashMap<&Handle, usize>, leaves: impl Iterator<Item = &'p Item>) -> Reach {
        let teams: Vec<&Team> = plan.teams.iter().flat_map(|t| t.iter()).collect();
        if teams.is_empty() {
            return Reach::default();
        }
        let places: HashMap<&str, usize> = teams.iter().map(|t| t.name.as_str()).zip(0..).collect();
        let is_there = |who: &&Handle| !plan.is_gone(who);
        let of_team = |team: &&Team| -> Vec<usize> {
            let all = team.members.iter().filter(is_there);
            all.filter_map(|who| crew.get(who).copied()).collect()
        };
        let members: Vec<Vec<usize>> = teams.iter().map(of_team).collect();
        let below = |team: &&Team| -> Vec<usize> {
            let all = teams
                .iter()
                .zip(&members)
                .filter(|(t, _)| is_within(&t.name, &team.name));
            let all: BTreeSet<usize> = all.flat_map(|(_, m)| m).copied().collect();
            all.into_iter().collect()
        };
        let mut levels: Vec<Vec<(usize, usize)>> = vec![Vec::new(); crew.len()];
        for (team, members) in teams.iter().zip(&members) {
            let up = std::iter::successors(Some(team.name.as_str()), |n| n.rsplit_once('.').map(|(above, _)| above));
            let up: Vec<(usize, usize)> = up
                .enumerate()
                .filter_map(|(n, name)| Some((n, *places.get(name)?)))
                .collect();
            for person in members {
                levels.get_mut(*person).into_iter().for_each(|all| all.extend(&up));
            }
        }
        for all in &mut levels {
            // Of a team that they reach in two ways, the shorter.
            all.sort_unstable_by_key(|(up, team)| (*team, *up));
            all.dedup_by_key(|(_, team)| *team);
            all.sort_unstable();
        }
        let has = |item: &'p Item| -> Vec<usize> {
            let teams = plan.teams_of(item).teams;
            teams
                .iter()
                .filter_map(|t| places.get(t.name.as_str()).copied())
                .collect()
        };
        Reach {
            of: leaves
                .map(|i| (i.row, has(i)))
                .filter(|(_, teams)| !teams.is_empty())
                .collect(),
            people: teams.iter().map(below).collect(),
            members,
            levels,
            latest: HashMap::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.of.is_empty()
    }

    pub fn rows(&self) -> impl Iterator<Item = Row> {
        self.of.keys().copied()
    }

    pub fn has(&self, row: Row) -> bool {
        self.of.contains_key(&row)
    }

    /// Everyone who may do something.
    pub fn who_may(&self, row: Row) -> impl Iterator<Item = usize> {
        let teams = self.of.get(&row).into_iter().flatten();
        teams.filter_map(|t| self.people.get(*t)).flatten().copied()
    }

    /// Those whose own team has something.
    pub fn whose(&self, row: Row) -> Vec<usize> {
        let teams = self.of.get(&row).into_iter().flatten();
        let all: BTreeSet<usize> = teams.filter_map(|t| self.members.get(*t)).flatten().copied().collect();
        all.into_iter().collect()
    }

    fn latest(&self, row: Row) -> At {
        At(self.latest.get(&row).copied().unwrap_or(f64::INFINITY))
    }
}

/// What a team has that can start.
#[derive(Debug, Default)]
struct Pool {
    ready: BinaryHeap<Reverse<Priority>>,
    /// The same of what has a latest start, the soonest first.
    dated: BinaryHeap<Reverse<(At, Priority)>>,
}

#[derive(Debug, Default)]
pub(super) struct Pools {
    all: Vec<Pool>,
}

/// What someone would do next, and how many levels up it is.
pub(super) type Choice = (Priority, usize);

impl Pools {
    pub fn new(reach: &Reach) -> Pools {
        let all = if reach.is_empty() { 0 } else { reach.people.len() };
        Pools {
            all: std::iter::repeat_with(Pool::default).take(all).collect(),
        }
    }

    pub fn push(&mut self, reach: &Reach, priority: Priority) {
        let latest = reach.latest(priority.3);
        for team in reach.of.get(&priority.3).into_iter().flatten() {
            let Some(pool) = self.all.get_mut(*team) else { continue };
            pool.ready.push(Reverse(priority));
            if latest.0.is_finite() {
                pool.dated.push(Reverse((latest, priority)));
            }
        }
    }

    /// Take out what's first in each for as long as it's `over`: begun, or never to be.
    pub fn clear(&mut self, over: impl Fn(Row) -> bool) {
        for pool in &mut self.all {
            while pool.ready.peek().is_some_and(|Reverse(p)| over(p.3)) {
                pool.ready.pop();
            }
            while pool.dated.peek().is_some_and(|Reverse((_, p))| over(p.3)) {
                pool.dated.pop();
            }
        }
    }

    /// What's first in each.
    pub fn first(&self) -> impl Iterator<Item = Row> {
        self.all
            .iter()
            .filter_map(|pool| pool.ready.peek().map(|Reverse(p)| p.3))
    }

    /// What someone does next, of what's theirs by name and what they may take. `end`: when they'd have done
    /// something that they begin now, or None if they'd have left. `is_anothers`: whether something is better left to
    /// someone else, while they have work of their own. What's begun has been cleared.
    pub fn choice(
        &self,
        reach: &Reach,
        who: usize,
        theirs: Option<Priority>,
        end: impl Fn(Row) -> Option<f64>,
        is_anothers: impl Fn(Row) -> bool,
    ) -> Option<Choice> {
        let theirs = theirs.map(|p| (0, p));
        if self.all.is_empty() {
            return theirs.map(|(up, p)| (p, up));
        }
        let from = || {
            let levels = reach.levels.get(who).into_iter().flatten();
            levels.filter_map(|(up, team)| Some((*up, self.all.get(*team)?)))
        };
        let open = from().filter_map(|(up, pool)| Some((up, pool.ready.peek()?.0)));
        let open = open.filter(|(_, p)| end(p.3).is_some());
        let (mut up, mut first) = theirs.into_iter().chain(open).min()?;
        if let Some((_, own)) = theirs
            && own != first
            && first.0
            && is_anothers(first.3)
        {
            let latest = reach.latest(first.3);
            let is_urgent = latest < At(end(own.3).unwrap_or(f64::INFINITY)) && latest < reach.latest(own.3);
            if !is_urgent {
                (up, first) = (0, own);
            }
        }
        let is_begun = !first.0;
        let dated = from().filter(|(above, _)| *above > up && !is_begun);
        let dated = dated.filter_map(|(up, pool)| Some((pool.dated.peek()?.0, up)));
        let soonest = dated.filter(|((_, p), _)| end(p.3).is_some()).min();
        if let Some(((latest, urgent), above)) = soonest {
            let done = At(end(first.3).unwrap_or(f64::INFINITY));
            if latest < done && latest < reach.latest(first.3) {
                return Some((urgent, above));
            }
        }
        Some((first, up))
    }

    /// Whether there's anything left that someone may take, and would be there to finish.
    pub fn is_any_for(&self, reach: &Reach, who: usize, is_left: impl Fn(Row) -> bool) -> bool {
        let levels = reach.levels.get(who).into_iter().flatten();
        let mut pools = levels.filter_map(|(_, team)| self.all.get(*team));
        pools.any(|pool| pool.ready.iter().any(|Reverse(p)| is_left(p.3)))
    }
}
