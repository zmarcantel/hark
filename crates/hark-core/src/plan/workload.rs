//! How much work each person and each team has left, by milestone, against when that's due.
//!
//! What several people have is shared out evenly between them, and what nobody has is nobody's. What several teams have
//! is under each of them, and once in the total.

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::Serialize;

use super::{
    Item, Plan, Row,
    schedule::{self, Schedule},
    shown::View,
};
use crate::{
    format::item::ItemId,
    format::units::Hours,
    people::Person,
    teams::{Team, is_within},
};

/// How much there is to do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Load {
    pub items: usize,
    /// The hours left, of what's estimated.
    pub hours: f64,
    /// Tasks with no estimate, which those hours don't count.
    pub unestimated: usize,
    pub decisions: usize,
}

impl Load {
    fn add(&mut self, plan: &Plan, item: &Item, among: usize) {
        let effort = plan.effort(item);
        self.items += 1;
        self.hours += effort.left.0 / f64::from(u32::try_from(among.max(1)).unwrap_or(u32::MAX));
        self.unestimated += effort.unestimated;
        self.decisions += effort.decisions;
    }

    fn of<'p>(plan: &Plan, items: impl IntoIterator<Item = &'p Item>) -> Load {
        let mut out = Load::default();
        items.into_iter().for_each(|item| out.add(plan, item, 1));
        out
    }

    /// `2w3d left · 1 not estimated · 1 decision`
    pub fn describe(&self, plan: &Plan) -> String {
        let left = (self.hours > 0.0).then(|| format!("{} left", plan.week.show(Hours(self.hours))));
        let unsized_ = (self.unestimated > 0).then(|| format!("{} not estimated", self.unestimated));
        let decisions = (self.decisions > 0).then(|| crate::text::count(self.decisions, "decision"));
        let all = left.into_iter().chain(unsized_).chain(decisions);
        crate::text::join(all, " · ")
    }
}

/// What someone has under one milestone, or under none.
#[derive(Debug, Clone, Serialize)]
pub struct Part {
    pub milestone: Option<ItemId>,
    pub title: String,
    #[serde(flatten)]
    pub load: Load,
    /// The milestone's; or the earliest of theirs, if there's none.
    pub due: Option<Date>,
    /// When they've done the last of it. None if that can't be told of some.
    pub likely: Option<Date>,
    pub at_risk: bool,
}

impl Part {
    /// Whether their part of a milestone is likely done only after that's due: not only something in it, by a date of its
    /// own.
    pub fn is_late(&self) -> bool {
        let is_past = |due| self.likely.is_none_or(|likely| likely > due);
        self.milestone.is_some() && self.at_risk && self.due.is_some_and(is_past)
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Work {
    #[serde(flatten)]
    pub load: Load,
    pub by_milestone: Vec<Part>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OfPerson {
    pub handle: String,
    pub name: String,
    /// Their last day, if they're leaving or have left.
    pub left: Option<Date>,
    /// Some of it is likely done only after that, by them or by whoever takes it on.
    pub runs_past_left: bool,
    #[serde(flatten)]
    pub work: Work,
}

#[derive(Debug, Clone, Serialize)]
pub struct OfTeam {
    pub team: String,
    #[serde(flatten)]
    pub work: Work,
    /// How much of it nobody has.
    pub untaken: Load,
}

#[derive(Debug, Clone, Serialize)]
pub struct Workload {
    /// Those that were asked for, if it's for all that are in them too.
    pub deep: Option<Vec<String>>,
    /// Those it's for, or empty for everyone.
    pub teams: Vec<OfTeam>,
    /// The teams right below those, each with all below it, without its milestones.
    pub below: Vec<OfTeam>,
    /// The most work first.
    pub people: Vec<OfPerson>,
    /// What nobody has, of everything: only when it's for everyone.
    pub nobodys: Option<Work>,
    /// All of it, each item once.
    pub total: Load,
}

/// What's open and is itself the work to do.
fn is_work(plan: &Plan, item: &Item) -> bool {
    item.is_open() && !item.is_milestone() && plan.is_leaf(item)
}

/// `items`: each with how many share it.
fn work<'p>(plan: &'p Plan, made: &Schedule, items: impl Iterator<Item = (&'p Item, usize)>) -> Work {
    let mut out = Work::default();
    let mut under: BTreeMap<Option<Row>, Vec<(&Item, usize)>> = BTreeMap::new();
    for (item, among) in items {
        out.load.add(plan, item, among);
        let milestone = plan.ancestors(item).into_iter().find(|a| a.is_milestone());
        under.entry(milestone.map(|m| m.row)).or_default().push((item, among));
    }
    let part = |(row, items): (Option<Row>, Vec<(&'p Item, usize)>)| {
        let milestone = row.and_then(|row| plan.at(row));
        let mut load = Load::default();
        items.iter().for_each(|(item, among)| load.add(plan, item, *among));
        let due = |item: &Item| plan.effective_due(item).map(|(day, _)| day);
        let likely: Option<Vec<Date>> = items.iter().map(|(item, _)| made.likely(item.row)).collect();
        Part {
            milestone: milestone.map(|m| m.id.clone()),
            title: milestone.map(|m| m.title.clone()).unwrap_or_default(),
            load,
            due: milestone.map_or_else(|| items.iter().filter_map(|(i, _)| due(i)).min(), due),
            likely: likely.and_then(|days| days.into_iter().max()),
            at_risk: items.iter().any(|(item, _)| made.at_risk.contains(&item.row)),
        }
    };
    let place: BTreeMap<Row, usize> = plan.in_order().map(|i| i.row).zip(0..).collect();
    let mut parts: Vec<_> = under.into_iter().collect();
    parts.sort_by_key(|(row, _)| (row.is_none(), row.and_then(|row| place.get(&row).copied())));
    out.by_milestone = parts.into_iter().map(part).collect();
    out
}

/// Of everyone, of some teams and who is in them, or of one person.
pub fn workload(plan: &Plan, view: Option<&View<'_>>, who: Option<&str>, wanted: &dyn Fn(&Item) -> bool) -> Workload {
    let made = schedule::build(plan, plan.config.workers());
    let items: Vec<&Item> = plan.in_order().filter(|i| is_work(plan, i) && wanted(i)).collect();
    let has = |item: &Item, is_in: &dyn Fn(&str) -> bool| plan.teams_of(item).teams.iter().any(|t| is_in(&t.name));
    let untaken = |of: &[&Item]| Load::of(plan, of.iter().copied().filter(|i| schedule::doers(plan, i).is_empty()));

    let shown: &[&Team] = view.map_or(&[], |v| &v.teams);
    let of_team = |team: &&Team| {
        let theirs: Vec<&Item> = items
            .iter()
            .copied()
            .filter(|i| has(i, &|name| name == team.name))
            .collect();
        OfTeam {
            team: team.name.clone(),
            untaken: untaken(&theirs),
            work: work(plan, &made, theirs.into_iter().map(|i| (i, 1))),
        }
    };
    let is_left_out = |name: &str| view.is_some_and(|v| v.leaves_out(name));
    let is_shown = |name: &str| shown.iter().any(|t| t.name == name);
    let is_below = |team: &&Team| {
        let parent = team.parent().is_some_and(is_shown);
        parent && !is_shown(&team.name) && !is_left_out(&team.name)
    };
    let with_all_below = |team: &Team| {
        let is_in = |name: &str| is_within(name, &team.name) && !is_left_out(name);
        let theirs: Vec<&Item> = items.iter().copied().filter(|i| has(i, &is_in)).collect();
        OfTeam {
            team: team.name.clone(),
            untaken: untaken(&theirs),
            work: Work {
                load: Load::of(plan, theirs),
                by_milestone: Vec::new(),
            },
        }
    };
    let below = plan
        .teams
        .iter()
        .flat_map(|t| t.in_order())
        .filter(is_below)
        .map(with_all_below);

    let is_asked = |person: &&Person| match who {
        Some(who) => person.handle == who,
        None => !person.is_gone(plan.today) && (view.is_none() || shown.iter().any(|t| t.has(&person.handle))),
    };
    let mut theirs: BTreeMap<&str, Vec<(&Item, usize)>> = BTreeMap::new();
    for item in &items {
        let doers = schedule::doers(plan, item);
        for one in &doers {
            theirs.entry(one.as_str()).or_default().push((*item, doers.len()));
        }
    }
    let of_person = |person: &Person| {
        let items = theirs.get(person.handle.as_str()).cloned().unwrap_or_default();
        // Whatever else they have with no likely date.
        let last = items.iter().filter_map(|(item, _)| made.likely(item.row)).max();
        let work = work(plan, &made, items.into_iter());
        OfPerson {
            left: person.left,
            runs_past_left: person.left.zip(last).is_some_and(|(left, last)| last > left),
            work,
            name: person.name.clone(),
            handle: person.handle.clone(),
        }
    };
    let people = plan.people.iter().flat_map(|p| p.iter()).filter(is_asked);
    let mut people: Vec<OfPerson> = people.map(of_person).collect();
    people.sort_by(|a, b| {
        let most = b.work.load.hours.total_cmp(&a.work.load.hours);
        most.then_with(|| b.work.load.items.cmp(&a.work.load.items))
            .then_with(|| a.handle.cmp(&b.handle))
    });

    let is_everyones = view.is_none() && who.is_none();
    let nobodys = items.iter().copied().filter(|i| schedule::doers(plan, i).is_empty());
    let is_counted = |item: &&Item| {
        let is_theirs = |name: &str| shown.iter().any(|t| is_within(name, &t.name)) && !is_left_out(name);
        match who {
            Some(who) => schedule::doers(plan, item).iter().any(|h| *h == who),
            None => view.is_none() || has(item, &is_theirs),
        }
    };
    let deep = view.and_then(View::deep_names);
    Workload {
        deep: deep.map(|names| names.into_iter().map(str::to_owned).collect()),
        teams: shown.iter().map(of_team).collect(),
        below: below.filter(|t| t.work.load.items > 0).collect(),
        people,
        nobodys: is_everyones.then(|| work(plan, &made, nobodys.map(|i| (i, 1)))),
        total: Load::of(plan, items.iter().copied().filter(is_counted)),
    }
}
