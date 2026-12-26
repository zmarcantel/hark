//! What teams have: each team's own work, and how much there is at the levels below it and the one above.
//!
//! A view for a team has its own level's work only, with a count for what's below: all of it would be thousands of
//! rows for someone at the top.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use serde::Serialize;

use super::{Item, Plan, shown::View};
use crate::{
    format::handoffs::{self, Handoff},
    format::item::{Handle, Status},
    format::units::days_between,
    history::gitlog::date_of,
    teams::{Team, is_within},
};

/// How much open work some team has, with all the teams below it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Level {
    pub team: String,
    pub open: usize,
    /// How much of that nobody has taken.
    pub untaken: usize,
}

/// What's around some teams that work is shown for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Around {
    /// The teams right below them that have any, each with all that's below it.
    pub below: Vec<Level>,
    /// The teams that they're in that have some untaken, with their own only.
    pub above: Vec<Level>,
}

/// Work that nobody has taken.
#[derive(Debug)]
pub struct Untaken<'p> {
    pub item: &'p Item,
    /// The day it was added to the plan; None if it isn't in history yet, or there's none.
    pub added: Option<Date>,
}

impl Untaken<'_> {
    pub fn days(&self, plan: &Plan) -> Option<i64> {
        self.added.map(|day| days_between(day, plan.today).max(0))
    }
}

impl Plan {
    /// The teams that an item is assigned to, rather than to someone in them.
    pub fn assigned_teams<'p>(&'p self, item: &'p Item) -> impl Iterator<Item = &'p Team> {
        item.assignees.iter().filter_map(|h| self.team_called(h))
    }

    /// The team that an assignee is, if it's one and nobody's handle.
    pub(crate) fn team_called(&self, name: &str) -> Option<&Team> {
        let is_person = self.people.as_ref().is_some_and(|p| p.contains(name));
        self.teams.as_ref().filter(|_| !is_person)?.named(name)
    }

    /// Whether an item is for someone to do: it's assigned to them, or to a team that they're in, or that a team of
    /// theirs is in.
    pub fn is_for(&self, item: &Item, who: &str) -> bool {
        self.is_one_of(who, &item.assignees)
    }

    /// Whether someone is among these, by themselves or as one of a team.
    fn is_one_of(&self, who: &str, these: &[Handle]) -> bool {
        let is_in = |team: &Team| {
            let mut all = self.teams.iter().flat_map(|t| t.iter());
            all.any(|t| t.has(who) && is_within(&t.name, &team.name))
        };
        these
            .iter()
            .any(|h| h.as_str() == who || self.team_called(h).is_some_and(is_in))
    }

    /// Whether an item involves someone in any way, by themselves or as one of a team.
    pub fn involves(&self, item: &Item, who: &str) -> bool {
        !item.involves(who).is_empty() || self.is_for(item, who) || self.is_handed_to(item, who)
    }

    /// Whether an item was handed to someone, or to a team of theirs, here or on a branch, and hasn't been taken up.
    pub fn is_handed_to(&self, item: &Item, who: &str) -> bool {
        match self.handed_on_branch(item) {
            Some(on) => self.is_one_of(who, &on.to),
            None => item.status == Status::HandedOff && self.is_for(item, who),
        }
    }

    /// The last hand-off that an item's text tells of, if it's still handed off.
    pub fn handoff(&self, item: &Item) -> Option<Handoff> {
        let is_it = item.status == Status::HandedOff;
        is_it.then(|| handoffs::last(&self.body(item))).flatten()
    }

    /// The teams that would do an item: those it's assigned to, or else those that have it.
    pub(crate) fn teams_to_do<'p>(&'p self, item: &'p Item) -> Vec<&'p Team> {
        let given: Vec<&Team> = self.assigned_teams(item).collect();
        if given.is_empty() {
            self.teams_of(item).teams
        } else {
            given
        }
    }

    /// The teams that someone is in, as a member or a lead.
    pub fn teams_with<'p>(&'p self, who: &str) -> Vec<&'p Team> {
        self.teams
            .iter()
            .flat_map(|t| t.in_order())
            .filter(|t| t.has(who))
            .collect()
    }

    /// Whether one of these teams has an item itself, not one below it.
    pub fn is_of(&self, item: &Item, teams: &[&Team]) -> bool {
        let has = self.teams_of(item).teams.into_iter().chain(self.assigned_teams(item));
        has.into_iter().any(|has| teams.iter().any(|t| t.name == has.name))
    }

    /// Whether it's work that someone could take, and nobody has.
    pub fn is_untaken(&self, item: &Item) -> bool {
        let is_taken = !self.doing(item).is_empty() || item.is_decision() && self.answering(item).is_some();
        item.is_open() && !item.is_milestone() && self.is_leaf(item) && !is_taken
    }

    /// How much each team has, in the order of the tree: itself, and with all below it.
    pub fn levels(&self) -> Vec<(Level, Level)> {
        let mut all: BTreeMap<&str, [(usize, usize); 2]> = BTreeMap::new();
        for item in self
            .items()
            .filter(|i| i.is_open() && !i.is_milestone() && self.is_leaf(i))
        {
            let has = self.teams_of(item).teams;
            let own: BTreeSet<&str> = has.iter().map(|t| t.name.as_str()).collect();
            let up = |name| std::iter::successors(Some(name), |n: &&str| n.rsplit_once('.').map(|(above, _)| above));
            let with_above: BTreeSet<&str> = own.iter().flat_map(|name| up(*name)).collect();
            let untaken = usize::from(self.is_untaken(item));
            for (at, names) in [own, with_above].into_iter().enumerate() {
                for name in names {
                    if let Some(count) = all.entry(name).or_default().get_mut(at) {
                        *count = (count.0 + 1, count.1 + untaken);
                    }
                }
            }
        }
        let teams = self.teams.iter().flat_map(|t| t.in_order());
        let level = |team: &Team| {
            let [own, below] = all.get(team.name.as_str()).copied().unwrap_or_default();
            let level = |(open, untaken)| Level {
                team: team.name.clone(),
                open,
                untaken,
            };
            (level(own), level(below))
        };
        teams.map(level).collect()
    }

    pub fn around(&self, view: &View<'_>) -> Around {
        let teams = &view.teams;
        let mut below: Vec<&Team> = Vec::new();
        let mut above: Vec<&Team> = Vec::new();
        let is_shown = |team: &Team| teams.iter().any(|t| t.name == team.name);
        for team in self.teams.iter().flat_map(|t| t.in_order()) {
            let is_under = |t: &&Team| team.parent() == Some(t.name.as_str());
            if teams.iter().any(is_under) && !is_shown(team) && !view.leaves_out(&team.name) {
                below.push(team);
            }
            if teams.iter().any(|t| t.parent() == Some(team.name.as_str()))
                && !is_shown(team)
                && !view.leaves_out(&team.name)
            {
                above.push(team);
            }
        }
        let level = |team: &Team, is_in: &dyn Fn(&str) -> bool| {
            let has = |i: &&Item| {
                i.is_open()
                    && self
                        .teams_of(i)
                        .teams
                        .iter()
                        .any(|t| is_in(&t.name) && !view.leaves_out(&t.name))
            };
            let has: Vec<&Item> = self
                .items()
                .filter(has)
                .filter(|i| !i.is_milestone() && self.is_leaf(i))
                .collect();
            Level {
                team: team.name.clone(),
                open: has.len(),
                untaken: has.iter().filter(|i| self.is_untaken(i)).count(),
            }
        };
        let below = below.into_iter().map(|t| level(t, &|name| is_within(name, &t.name)));
        let above = above.into_iter().map(|t| level(t, &|name| name == t.name));
        Around {
            below: below.filter(|l| l.open > 0).collect(),
            above: above.filter(|l| l.untaken > 0).collect(),
        }
    }

    /// What nobody has taken of what's `wanted`, the longest there first. Reads git.
    pub fn untaken<'p>(&'p self, wanted: &dyn Fn(&Item) -> bool) -> Vec<Untaken<'p>> {
        let items: Vec<&Item> = self.in_order().filter(|i| self.is_untaken(i) && wanted(i)).collect();
        if items.is_empty() {
            return Vec::new();
        }
        let places: Vec<String> = items.iter().map(|i| i.place.to_string()).collect();
        let places: Vec<&str> = places.iter().map(String::as_str).collect();
        let changes = self.history.changes_to(&places).unwrap_or_default();
        let mut first = changes.iter().map(|all| all.last().map(|c| date_of(c.at, &self.zone)));
        let all = items.into_iter().map(|item| Untaken {
            item,
            added: first.next().flatten(),
        });
        let mut out: Vec<Untaken<'_>> = all.collect();
        out.sort_by_key(|u| (u.added.is_none(), u.added));
        out
    }
}
