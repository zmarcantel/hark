//! A standup: what changed since the last working day, and where things stand now.
//!
//! ```text
//! Changed        what `since` reports for the period
//! In progress    with stale work marked, and the branch each is on; what a branch has started, though the
//!                plan here doesn't say so yet, too
//! Merged         work whose branch has merged, though it isn't done: a question to ask
//! Blocked        work that is waiting on something, what someone has taken on first
//! Decisions      owed, with how much each holds up
//! Due            what has a date of its own, and whether it will be met
//! Look again     an event that's late, or a hold whose day to review has come
//! Up next        the first few items ready to start, yours first
//! ```
//!
//! With a person, each section keeps to the work that involves them. In progress adds work that's nobody's,
//! since someone started it, maybe them, and Up next work nobody is assigned to, since that is what anyone
//! might pick up. Due is what holds work of theirs.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use jiff::civil::Date;
use serde::Serialize;

use crate::{
    config::Workers,
    format::item::{Handle, ItemId, Kind, Status},
    format::units::{WorkWeek, days_after, days_between},
    history::handoffs::{self, Handed},
    history::questions,
    history::since::{self, ChangesSince, since},
    plan::shown::{View, chosen_in},
    plan::teamwork::{Around, Untaken},
    plan::work::{AskedOnBranches, Ready},
    plan::{Item, Plan, schedule},
    show::export,
    teams::Team,
};

const UP_NEXT: usize = 5;

/// Since the start of the last working day: Friday's, on a Monday. A date, not a number of days: a day
/// back from noon would miss yesterday morning.
pub(crate) fn default_start(week: &WorkWeek, today: Date) -> String {
    week.last_day(days_after(today, -1)).to_string()
}

#[derive(Debug)]
pub struct Standup<'p> {
    plan: &'p Plan,
    pub start: String,
    pub who: Option<String>,
    /// Or why there's none, such as no git.
    pub changed: Result<ChangesSince, since::SinceError>,
    /// What was handed to them, or to a team of theirs, for them to take up.
    pub handed: Vec<(&'p Item, Handed)>,
    pub in_progress: Vec<&'p Item>,
    pub stale: BTreeSet<ItemId>,
    /// Those of what's in progress that were begun in a backlog, each with what's on hold.
    pub on_hold: BTreeMap<ItemId, ItemId>,
    /// The branches for each item in progress, those with open work only.
    pub branches: BTreeMap<&'p ItemId, Vec<String>>,
    /// Open, but its branch has merged.
    pub merged: Vec<(&'p Item, &'p str)>,
    pub blocked: Vec<(&'p Item, Vec<&'p Item>)>,
    /// Yours in plan order, then those that nobody has, by how much each holds up.
    pub decisions: Vec<(&'p Item, usize)>,
    /// How many of them, at the end, are there only because nobody has them.
    pub nobodys: usize,
    /// Those that only branches ask. None for some teams: whose they are can't be told.
    pub asked: Option<AskedOnBranches>,
    /// The soonest first.
    pub due: Vec<Promise<'p>>,
    /// Those with an event that's late, or a hold whose day to review has come.
    pub look_again: Vec<&'p Item>,
    pub up_next: Vec<Ready<'p>>,
    /// If it's for some teams, and not a person or everyone.
    pub teams: Option<OfTeams<'p>>,
}

/// What a standup for some teams has besides.
#[derive(Debug)]
pub struct OfTeams<'p> {
    pub view: View<'p>,
    /// What they have that nobody has taken, the longest there first, but for what a branch has started.
    pub untaken: Vec<Untaken<'p>>,
    pub around: Around,
    /// With all the teams in some, what each has of its own; or else empty.
    pub each: Vec<OfTeam<'p>>,
}

/// What one of many teams has.
#[derive(Debug)]
pub struct OfTeam<'p> {
    pub team: &'p Team,
    pub in_progress: Vec<&'p Item>,
    pub blocked: Vec<&'p Item>,
    /// What has a date of its own that has passed, or won't be met.
    pub late: Vec<&'p Item>,
    pub untaken: usize,
}

impl OfTeam<'_> {
    pub fn is_quiet(&self) -> bool {
        self.in_progress.is_empty() && self.blocked.is_empty() && self.late.is_empty() && self.untaken == 0
    }
}

/// An item with a due date of its own, and whether it will be met.
#[derive(Debug)]
pub struct Promise<'p> {
    pub item: &'p Item,
    pub due: Date,
    /// The day it would be done, by as many people as the config says, taking the plan in order.
    pub done_by: Option<Date>,
    pub at_risk: bool,
    /// Whose days off make it late, if it would be in time without them.
    pub late_for: Vec<&'p Handle>,
    /// With no likely date: the item whose event or hold is why.
    pub held_by: Option<&'p Item>,
}

/// What has a date and holds work that's `mine`.
fn promises<'p>(plan: &'p Plan, mine: &dyn Fn(&Item) -> bool) -> Vec<Promise<'p>> {
    let holds_mine = |item: &Item| {
        mine(item)
            || plan
                .descendants(item)
                .into_iter()
                .filter_map(|r| plan.at(r))
                .any(|i| i.is_open() && mine(i))
    };
    let dated = plan
        .in_order()
        .filter(|i| i.is_open() && holds_mine(i))
        .filter_map(|item| item.due.map(|due| (item, due)));
    let mut dated: Vec<(&Item, Date)> = dated.collect();
    if dated.is_empty() {
        return Vec::new();
    }
    dated.sort_by_key(|(_, due)| *due);
    let schedule = schedule::build(plan, plan.config.workers());
    let mut late_for = schedule::at_risk_for(plan, &schedule);
    dated
        .into_iter()
        .map(|(item, due)| Promise {
            item,
            due,
            done_by: schedule.likely(item.row),
            held_by: schedule.undated.get(&item.row).and_then(|r| plan.at(*r)),
            at_risk: schedule.at_risk.contains(&item.row),
            late_for: late_for.remove(&item.row).unwrap_or_default(),
        })
        .collect()
}

impl<'p> Standup<'p> {
    /// `wanted`: whether an item is to be in it at all.
    pub fn new(plan: &'p Plan, start: Option<&str>, who: Option<&str>, wanted: &dyn Fn(&Item) -> bool) -> Standup<'p> {
        let start = start.map_or_else(|| default_start(&plan.week, plan.today), str::to_owned);
        let mine = |it: &Item| wanted(it) && who.is_none_or(|who| plan.involves(it, who));
        // Work on a branch is under way, though the plan here hears of it only once that's merged.
        let on_branches = plan.begun_on_branches().clone();
        let under_way = |i: &Item| !i.is_milestone() && (i.status.is_under_way() || on_branches.contains_key(&i.id));
        let nobodys = |i: &Item| {
            let is_someones = plan.assigned_teams(i).next().is_some() || plan.handed_on_branch(i).is_some();
            !is_someones && plan.doing(i).is_empty() && plan.answering(i).is_none()
        };
        let (mut in_progress, others): (Vec<&Item>, Vec<&Item>) = plan
            .in_order()
            .filter(|i| under_way(i) && wanted(i))
            .partition(|i| mine(i));
        in_progress.extend(others.into_iter().filter(|i| nobodys(i)));
        let to_them = |i: &&Item| who.is_some_and(|who| plan.is_handed_to(i, who));
        let (handed, in_progress): (Vec<&Item>, Vec<&Item>) = in_progress.into_iter().partition(to_them);
        let how = handoffs::handed(plan, &handed);
        let handed = handed.into_iter().zip(how).collect();
        let mut branches = BTreeMap::new();
        for item in &in_progress {
            let names = plan
                .branches()
                .into_iter()
                .flat_map(|b| b.for_item(&item.id))
                .filter(|b| !b.merged);
            let names: Vec<String> = names.map(|b| b.name.clone()).collect();
            if !names.is_empty() {
                branches.insert(&item.id, names);
            }
        }
        // A young plan is mostly blocked: what someone is holding comes first.
        let mut blocked: Vec<(&Item, Vec<&Item>)> = plan
            .in_order()
            .filter(|i| i.status == Status::Todo && i.kind == Kind::Task && mine(i) && !under_way(i))
            .filter(|i| plan.is_blocked(i))
            .map(|i| (i, plan.blockers(i)))
            .collect();
        blocked.sort_by_key(|(i, _)| plan.doing(i).is_empty());
        // One that nobody has is owed by whoever could settle it.
        let owed = plan
            .in_order()
            .filter(|i| i.is_decision() && i.status == Status::Todo && wanted(i) && !plan.is_on_hold(i));
        let (mut decisions, others): (Vec<_>, Vec<_>) =
            owed.map(|i| (i, plan.held_up_by(i))).partition(|(i, _)| mine(i));
        let mut others: Vec<_> = others.into_iter().filter(|(i, _)| nobodys(i)).collect();
        others.sort_by_key(|(_, holds)| Reverse(*holds));
        let unowned = others.len();
        decisions.extend(others);
        let mut ready = plan.ready(who);
        ready.retain(|r| wanted(r.item) && !under_way(r.item));
        let up_next: Vec<Ready<'_>> = match who {
            None => ready,
            Some(who) => {
                let (yours, others): (Vec<Ready<'_>>, Vec<Ready<'_>>) =
                    ready.into_iter().partition(|r| plan.involves(r.item, who));
                yours
                    .into_iter()
                    .chain(others.into_iter().filter(|r| plan.doing(r.item).is_empty()))
                    .collect()
            }
        };
        let mut changed = since(plan, Some(&start), "HEAD", None, who);
        if let Ok(report) = &mut changed {
            report.changes.retain(|c| plan.get(&c.id).is_none_or(wanted));
        }
        Standup {
            plan,
            changed,
            start,
            who: who.map(str::to_owned),
            stale: if in_progress.is_empty() {
                BTreeSet::new()
            } else {
                questions::stale(plan)
            },
            on_hold: questions::begun_on_hold(plan)
                .into_iter()
                .map(|(item, held)| (item.id.clone(), held.id.clone()))
                .collect(),
            handed,
            in_progress,
            branches,
            merged: crate::history::questions::perhaps_done(plan)
                .into_iter()
                .filter(|(i, _)| mine(i))
                .collect(),
            blocked,
            decisions,
            nobodys: unowned,
            asked: plan.asked_on_branches(who),
            due: promises(plan, &mine),
            look_again: plan
                .in_order()
                .filter(|i| i.is_open() && mine(i) && plan.waits(i).any(|w| plan.wants_a_look(w)))
                .collect(),
            up_next: up_next.into_iter().take(UP_NEXT).collect(),
            teams: None,
        }
    }

    /// The same, with what there is for some teams besides. `wanted` as for `new`.
    pub fn of(self, view: View<'p>, wanted: &dyn Fn(&Item) -> bool) -> Standup<'p> {
        let mut untaken = self.plan.untaken(wanted);
        untaken.retain(|u| !self.branches.contains_key(&u.item.id));
        let one = |team: &'p Team| {
            let is_its = |i: &&Item| self.plan.is_of(i, &[team]);
            let blocked = self.blocked.iter().map(|(i, _)| *i);
            OfTeam {
                team,
                in_progress: self.in_progress.iter().copied().filter(is_its).collect(),
                blocked: blocked.filter(is_its).collect(),
                late: self.late().map(|p| p.item).filter(is_its).collect(),
                untaken: untaken.iter().filter(|u| is_its(&u.item)).count(),
            }
        };
        let each: &[&'p Team] = if view.is_deep() { &view.teams } else { &[] };
        let teams = OfTeams {
            each: each.iter().copied().map(one).collect(),
            around: self.plan.around(&view),
            view,
            untaken,
        };
        Standup {
            teams: Some(teams),
            asked: None,
            ..self
        }
    }

    /// What has a date of its own that has passed, or that won't be met.
    pub fn late(&self) -> impl Iterator<Item = &Promise<'p>> {
        self.due.iter().filter(|p| p.at_risk || self.plan.is_overdue(p.item))
    }

    /// The start as a person says it: "yesterday", "3 days ago", or as given.
    pub fn since_words(&self) -> String {
        let days = self
            .start
            .parse::<Date>()
            .ok()
            .map(|d| days_between(d, self.plan.today));
        match days.or_else(|| self.start.strip_suffix('d')?.parse().ok()) {
            Some(0) => "today".to_owned(),
            Some(1) => "yesterday".to_owned(),
            Some(n) => format!("{n} days ago"),
            None => self.start.clone(),
        }
    }

    /// No more than this many of each.
    pub fn cut_to(&mut self, most: usize) {
        if let Ok(report) = &mut self.changed {
            report.changes.truncate(most);
        }
        self.handed.truncate(most);
        self.in_progress.truncate(most);
        self.merged.truncate(most);
        self.blocked.truncate(most);
        self.decisions.truncate(most);
        self.asked.iter_mut().for_each(|a| a.questions.truncate(most));
        self.due.truncate(most);
        self.look_again.truncate(most);
        self.up_next.truncate(most);
        if let Some(of) = &mut self.teams {
            of.untaken.truncate(most);
            for team in &mut of.each {
                team.in_progress.truncate(most);
                team.blocked.truncate(most);
                team.late.truncate(most);
            }
        }
    }

    pub fn data(&self) -> StandupData<'_> {
        let waiting = |blockers: &[&'p Item]| blockers.iter().map(|b| &b.id).collect();
        StandupData {
            start: &self.start,
            who: self.who.as_deref(),
            changed: self.changed.as_ref().ok(),
            changed_error: self.changed.as_ref().err().map(ToString::to_string),
            workers: match schedule::workers(self.plan) {
                Workers::Limit(n) => Some(n),
                Workers::Assigned | Workers::All => None,
            },
            handed_to_you: self
                .handed
                .iter()
                .map(|(i, how)| Given {
                    item: brief(i),
                    handed: how,
                })
                .collect(),
            in_progress: self
                .in_progress
                .iter()
                .map(|i| Started {
                    item: brief(i),
                    stale: self.stale.contains(&i.id),
                    on_hold: self.on_hold.get(&i.id),
                    branches: self.branches.get(&i.id).map(Vec::as_slice).unwrap_or_default(),
                })
                .collect(),
            merged_not_done: self
                .merged
                .iter()
                .map(|(i, branch)| Merged { item: brief(i), branch })
                .collect(),
            blocked: self
                .blocked
                .iter()
                .map(|(i, b)| Blocked {
                    item: brief(i),
                    waiting_on: waiting(b),
                    waits: export::waited(self.plan, i),
                })
                .collect(),
            decisions: self
                .decisions
                .iter()
                .map(|(i, n)| Owed {
                    item: brief(i),
                    holds_up: *n,
                })
                .collect(),
            asked_on_branches: self.asked.as_ref(),
            due: self
                .due
                .iter()
                .map(|p| Dated {
                    item: brief(p.item),
                    due: p.due.to_string(),
                    done_by: p.done_by.map(|d| d.to_string()),
                    at_risk: p.at_risk,
                    late_for: &p.late_for,
                    held_by: p.held_by.map(|i| &i.id),
                    overdue: self.plan.is_overdue(p.item),
                })
                .collect(),
            look_again: self
                .look_again
                .iter()
                .map(|i| Waits {
                    item: brief(i),
                    waits: export::waited(self.plan, i),
                })
                .collect(),
            up_next: self.up_next.iter().map(|r| brief(r.item)).collect(),
            teams: self.teams.as_ref().map(|of| of.view.names()),
            deep: self.teams.as_ref().and_then(|of| of.view.deep_names()),
            by_team: self.teams.as_ref().filter(|of| of.view.is_deep()).map(|of| {
                let ids = |items: &[&'p Item]| items.iter().map(|i| &i.id).collect();
                let each = of.each.iter().map(|t| TeamHas {
                    team: &t.team.name,
                    in_progress: ids(&t.in_progress),
                    blocked: ids(&t.blocked),
                    late: ids(&t.late),
                    untaken: t.untaken,
                });
                each.collect()
            }),
            teams_chosen: chosen_in(self.teams.as_ref().map(|of| &of.view)),
            untaken: self.teams.as_ref().map(|of| {
                let each = of.untaken.iter().map(|u| Left {
                    item: brief(u.item),
                    added: u.added.map(|d| d.to_string()),
                    days: u.days(self.plan),
                });
                each.collect()
            }),
            around: self.teams.as_ref().map(|of| &of.around),
        }
    }
}

/// A standup as plain data, for `--format json`.
#[derive(Debug, Serialize)]
pub struct StandupData<'s> {
    start: &'s str,
    #[serde(rename = "for")]
    who: Option<&'s str>,
    changed: Option<&'s ChangesSince>,
    changed_error: Option<String>,
    /// How many people `done_by` counts on; null for as many as the work allows.
    workers: Option<usize>,
    /// What was handed to whom it's for, or to a team of theirs.
    handed_to_you: Vec<Given<'s>>,
    in_progress: Vec<Started<'s>>,
    merged_not_done: Vec<Merged<'s>>,
    blocked: Vec<Blocked<'s>>,
    decisions: Vec<Owed<'s>>,
    /// Those that only branches ask, and how much of them was read. They aren't among `decisions`.
    asked_on_branches: Option<&'s AskedOnBranches>,
    due: Vec<Dated<'s>>,
    /// Those with an event that's late, or a hold whose day to review has come.
    look_again: Vec<Waits<'s>>,
    up_next: Vec<Brief<'s>>,
    /// Null, as are those that follow, unless it's for some teams.
    teams: Option<Vec<&'s str>>,
    /// Those that were asked for, with --deep, and what each team has: only then.
    deep: Option<Vec<&'s str>>,
    by_team: Option<Vec<TeamHas<'s>>>,
    /// What `hark teams show` has, if that's why it's those.
    teams_chosen: Option<String>,
    untaken: Option<Vec<Left<'s>>>,
    around: Option<&'s Around>,
}

/// What one of many teams has, by the ids of what the other lists hold.
#[derive(Debug, Serialize)]
struct TeamHas<'s> {
    team: &'s str,
    in_progress: Vec<&'s ItemId>,
    blocked: Vec<&'s ItemId>,
    late: Vec<&'s ItemId>,
    untaken: usize,
}

/// What nobody has taken.
#[derive(Debug, Serialize)]
struct Left<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    added: Option<String>,
    days: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Brief<'s> {
    id: &'s ItemId,
    title: &'s str,
    status: Status,
    owner: Option<&'s Handle>,
    assignees: &'s [Handle],
}

fn brief(item: &Item) -> Brief<'_> {
    Brief {
        id: &item.id,
        title: &item.title,
        status: item.status,
        owner: item.owner.as_ref(),
        assignees: &item.assignees,
    }
}

#[derive(Debug, Serialize)]
struct Given<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    handed: &'s Handed,
}

#[derive(Debug, Serialize)]
struct Started<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    stale: bool,
    /// What it was begun under, that was on hold already.
    on_hold: Option<&'s ItemId>,
    branches: &'s [String],
}

#[derive(Debug, Serialize)]
struct Merged<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    branch: &'s str,
}

#[derive(Debug, Serialize)]
struct Blocked<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    waiting_on: Vec<&'s ItemId>,
    waits: Vec<export::Waited<'s>>,
}

#[derive(Debug, Serialize)]
struct Waits<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    waits: Vec<export::Waited<'s>>,
}

#[derive(Debug, Serialize)]
struct Owed<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    holds_up: usize,
}

#[derive(Debug, Serialize)]
struct Dated<'s> {
    #[serde(flatten)]
    item: Brief<'s>,
    due: String,
    done_by: Option<String>,
    at_risk: bool,
    late_for: &'s [&'s Handle],
    held_by: Option<&'s ItemId>,
    overdue: bool,
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_standup_starts_on_the_last_working_day() {
        let on = |day| default_start(&WorkWeek::default(), date(2026, 12, day));
        assert_eq!(on(18), "2026-12-17"); // a Friday
        assert_eq!(on(19), "2026-12-18");
        assert_eq!(on(20), "2026-12-18");
        assert_eq!(on(21), "2026-12-18");
    }
}
