//! Where a plan stands, for people who won't install hark or read a repository.
//!
//! What a report may show is worked out once, here, and every form of it is made from that and from nothing else. So
//! what's left out can't come back by the way it's drawn. Left out for good: items' text, emails, and commits. Left out
//! unless it's asked for: who does what, and who is away. Titles, and what's waited for, are shown as they're written.

mod draw;

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
};

use jiff::civil::Date;
use serde::Serialize;

pub use draw::{Form, ReportError, draw};

use crate::{
    change::archive::{self, ArchivedHeader},
    format::characters::one_run,
    format::item::{Handle, Impact, ItemId, Kind, Status},
    format::units::days_between,
    format::wait::Wait,
    history::forecast::{self, Cause, Done, Effect, Start, Then, Until},
    history::review::ReviewError,
    history::waits,
    plan::{Item, Plan, Row, schedule},
    text,
};

/// How many milestones are told what moved them, as each takes the plan being laid out for every change.
const EXPLAINED: usize = 10;
/// How many reasons each has.
const REASONS: usize = 3;

/// What someone asks for.
pub struct Asked<'a> {
    /// Only this, what's under it, and what it needs from elsewhere.
    pub root: Option<&'a Item>,
    /// A point to compare with.
    pub since: Option<&'a str>,
    /// What may be in it. Nothing else is named or counted.
    pub wanted: &'a dyn Fn(&Item) -> bool,
    /// Whether there's anything that `wanted` leaves out.
    pub is_narrowed: bool,
    /// Whether to say who does what.
    pub people: bool,
    pub milestones: MilestoneOrder,
    pub items: ItemOrder,
}

/// What order milestones are in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MilestoneOrder {
    /// The latest worked on first, then those that are next.
    #[default]
    Newest,
    Plan,
}

/// What order the items of a milestone are in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ItemOrder {
    /// What matters the most first, then the newest.
    #[default]
    Impact,
    Newest,
    Plan,
}

/// The whole of a report, as its JSON has it, and as a template is given it.
#[derive(Debug, Serialize)]
pub struct Report {
    pub title: String,
    /// The day that it's of.
    pub day: Date,
    /// The point that it's of, if it isn't of now: a tag, a branch, or a day.
    pub until: Option<String>,
    /// The point that it's compared with, if any, and its day.
    pub since: Option<String>,
    pub since_day: Option<Date>,
    /// Whether it says who does what.
    pub people: bool,
    /// Those that are open.
    pub milestones: Vec<Milestone>,
    /// Finished since then, or by the point that it's of, under the milestone each is in. Nothing if it's of now, and
    /// isn't compared.
    pub finished: Vec<Group>,
    /// Those still to be made, what holds up the most first.
    pub decisions: Vec<Decision>,
    /// What's waited for from outside, and what's on hold, the oldest first.
    pub waits: Vec<Waiting>,
    /// Every item, as the plan's tree has them.
    pub items: Vec<Listed>,
}

#[derive(Debug, Serialize)]
pub struct Milestone {
    pub id: ItemId,
    pub title: String,
    /// The milestone that it's in.
    pub within: Option<String>,
    pub status: Status,
    /// Of the work right under it.
    pub done: usize,
    pub work: usize,
    pub decided: usize,
    pub decisions: usize,
    pub due: Option<Date>,
    pub likely: Option<Date>,
    pub finished: Option<Date>,
    pub late: bool,
    /// From when it's due to when it's likely done, or to today if that's to come and it's due already.
    pub days_late: Option<i64>,
    /// Why it's late, has no likely date, or moved.
    pub why: Vec<String>,
    /// Whether it was in the plan then. None if nothing is compared.
    pub was_there: Option<bool>,
    pub was_due: Option<Date>,
    pub was_likely: Option<Date>,
    /// How far its likely date moved, in days of the calendar: later, or sooner if it's less than none.
    pub moved_days: Option<i64>,
    pub owner: Option<String>,
    pub assignees: Vec<String>,
}

/// What was finished in a milestone.
#[derive(Debug, Default, Serialize)]
pub struct Group {
    /// None for what's in no milestone.
    pub id: Option<ItemId>,
    pub title: Option<String>,
    /// Whether the milestone is done too, and when, if its file says.
    pub done: bool,
    pub finished: Option<Date>,
    pub items: Vec<Finished>,
    /// Its place in the plan.
    #[serde(skip)]
    place: usize,
}

#[derive(Debug, Serialize)]
pub struct Finished {
    pub id: ItemId,
    pub title: String,
    pub kind: Kind,
    pub impact: Option<Impact>,
    /// None if its file doesn't say.
    pub day: Option<Date>,
    #[serde(skip)]
    place: usize,
}

/// Where one goes among milestones, by the last day of any work on it: the latest first, and of those that are as late,
/// the open ones as they come, and then what's done, the last first.
fn newest(day: Option<Date>, is_done: bool, place: usize) -> (Reverse<Option<Date>>, bool, isize) {
    let place = place.cast_signed();
    (Reverse(day), is_done, if is_done { -place } else { place })
}

#[derive(Debug, Serialize)]
pub struct Decision {
    pub id: ItemId,
    pub title: String,
    pub milestone: Option<String>,
    pub due: Option<Date>,
    /// How many items can't go on without it.
    pub holds_up: usize,
    pub owner: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Waiting {
    /// `event`, `link`, or `hold`.
    pub kind: &'static str,
    /// What for, or why it's on hold.
    pub what: String,
    pub url: Option<String>,
    /// When it's expected, or the hold ends.
    pub until: Option<Date>,
    /// Whether that day has passed.
    pub late: bool,
    pub since: Option<Date>,
    /// The item that waits.
    pub id: ItemId,
    pub title: String,
    pub milestone: Option<String>,
    pub holds_up: usize,
    /// Who would know.
    pub ask: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Listed {
    pub id: ItemId,
    pub title: String,
    pub kind: Kind,
    pub status: Status,
    pub milestone: Option<String>,
    pub due: Option<Date>,
    pub likely: Option<Date>,
    pub late: bool,
    pub started: Option<Date>,
    pub finished: Option<Date>,
    pub owner: Option<String>,
    pub assignees: Vec<String>,
}

/// A plan and who asks: what each part of a report is made with.
struct Maker<'a> {
    plan: &'a Plan,
    asked: &'a Asked<'a>,
    /// The ids of what's left out, which nothing may name.
    hidden: Vec<&'a str>,
}

impl<'a> Maker<'a> {
    fn new(plan: &'a Plan, asked: &'a Asked<'a>) -> Maker<'a> {
        let hidden = plan.items().filter(|i| !(asked.wanted)(i));
        Maker {
            plan,
            asked,
            hidden: hidden.map(|i| i.id.as_str()).collect(),
        }
    }

    fn may_show(&self, item: &Item) -> bool {
        (self.asked.wanted)(item)
    }

    fn milestone_over(&self, item: &Item) -> Option<&'a Item> {
        let mut above = self.plan.ancestors(item).into_iter();
        above.find(|a| a.is_milestone() && self.may_show(a))
    }

    fn milestone_of(&self, item: &Item) -> Option<String> {
        self.milestone_over(item).map(|m| m.title.clone())
    }

    /// What someone is called; nothing, unless people are asked for.
    fn name(&self, who: &Handle) -> Option<String> {
        let known = self.plan.people.as_ref().and_then(|p| p.get(who));
        let name = known.map(|p| p.name.clone()).filter(|n| !n.is_empty());
        self.asked.people.then(|| name.unwrap_or_else(|| who.to_string()))
    }

    fn names<'h>(&self, who: impl IntoIterator<Item = &'h Handle>) -> Vec<String> {
        who.into_iter().filter_map(|h| self.name(h)).collect()
    }

    /// Whether some words name an item that's left out.
    fn names_hidden(&self, words: &str) -> bool {
        self.hidden.iter().any(|id| words.contains(id))
    }

    /// What moved a date, if it made it later or took it away.
    fn cause(&self, cause: &Cause) -> Option<String> {
        let is_worse = match cause.effect? {
            Effect::MovedHours(by) => by > 0.0,
            Effect::LostDate => true,
            Effect::GainedDate => false,
        };
        let item = cause.item.as_ref();
        if !is_worse || item.is_some_and(|id| self.names_hidden(id)) {
            return None;
        }
        let change = match cause.nameless {
            Some(nameless) if !self.asked.people => nameless,
            _ if cause.change == forecast::THE_REST => "other work in the plan",
            _ => cause.change.as_str(),
        };
        let change = if self.names_hidden(change) { "changed" } else { change };
        let what = match &cause.title {
            Some(title) => format!("{}: {change}", one_run(title)),
            None => change.to_owned(),
        };
        let by = match cause.effect? {
            Effect::MovedHours(by) => self.later(by),
            _ => "it had a date before".to_owned(),
        };
        Some(format!("{what} ({by})"))
    }

    /// In days, as nobody else counts five of them as a week.
    fn later(&self, hours: f64) -> String {
        let days = (hours / self.plan.week.day().0).round();
        if days < 1.0 {
            return "less than a day later".to_owned();
        }
        format!("{} later", text::count(days as usize, "working day"))
    }

    /// Why a milestone is late, or has no likely date, by what the plan says today.
    fn why(&self, told: &forecast::Milestone) -> Vec<String> {
        let mut out = Vec::new();
        if let Done::Waiting { why, nameless } = &told.done {
            let why = if self.asked.people { why } else { nameless };
            out.push(if self.names_hidden(why) {
                "something it needs has no date yet".to_owned()
            } else {
                format!("no date yet: {why}")
            });
        }
        if !told.late_for.is_empty() {
            out.push(if self.asked.people {
                format!("it would be in time but for {}", schedule::whose_days(&told.late_for))
            } else {
                "fewer people are there on some of the days".to_owned()
            });
        }
        out
    }

    /// How much there's to do, for want of any other reason.
    fn still_to_do(&self, item: &Item) -> Option<String> {
        let left = self.plan.must_be_done(item).into_iter().filter_map(|r| self.plan.at(r));
        let left = left.filter(|i| i.is_open() && i.row != item.row && self.may_show(i) && self.plan.is_leaf(i));
        let left = left.count();
        (left > 0).then(|| format!("{} still to do before it", text::count(left, "item")))
    }

    fn milestone(
        &self,
        told: forecast::Milestone,
        then: Option<&Then<'_>>,
        may_explain: &mut usize,
    ) -> Option<Milestone> {
        let (plan, item) = (self.plan, self.plan.get(&told.id)?);
        let mut why = self.why(&told);
        let day = |done: &Done| match done {
            Done::Likely { day } => Some(*day),
            _ => None,
        };
        let likely = day(&told.done);
        let was = told.before.as_ref();
        let was_likely = was.and_then(|b| b.done.as_ref()).and_then(day);
        let is_worse = was.and_then(|b| b.effect(&told.done)).is_some_and(|e| match e {
            Effect::MovedHours(by) => by > 0.0,
            Effect::LostDate => true,
            Effect::GainedDate => false,
        });
        if let Some(then) = then.filter(|_| is_worse && *may_explain > 0) {
            *may_explain -= 1;
            let causes = then.before(plan, &told.id).causes;
            why.extend(causes.iter().filter_map(|c| self.cause(c)).take(REASONS));
        }
        if told.is_late && why.is_empty() {
            why.extend(self.still_to_do(item));
        }
        let counted = plan.children(item).filter(|c| c.is_live() && self.may_show(c));
        let counted = counted.map(|c| plan.alone(c)).fold(Default::default(), |a, b| a + b);
        let crate::plan::Progress {
            done,
            work,
            decided,
            decisions,
            ..
        } = counted;
        let before = then.and_then(|t| t.plan().get(&told.id).map(|i| (t.plan(), i)));
        Some(Milestone {
            within: self.milestone_of(item),
            status: item.status,
            done,
            work,
            decided,
            decisions,
            due: told.due,
            likely,
            finished: item.finished,
            late: told.is_late,
            days_late: told
                .due
                .filter(|_| told.is_late)
                .map(|due| days_between(due, likely.unwrap_or(plan.today).max(plan.today)))
                .filter(|days| *days > 0),
            why,
            was_there: was.map(|b| b.done.is_some()),
            was_due: before.and_then(|(plan, i)| plan.effective_due(i)).map(|(due, _)| due),
            was_likely,
            moved_days: was_likely.zip(likely).map(|(a, b)| days_between(a, b)),
            owner: item.owner.as_ref().and_then(|h| self.name(h)),
            assignees: self.names(&item.assignees),
            id: told.id,
            title: told.title,
        })
    }

    /// What's done now and wasn't then, archived or not. All that's done, with nothing to compare with.
    fn finished(&self, was: Option<&Plan>, about: &HashSet<Row>) -> Vec<Group> {
        let plan = self.plan;
        let ranks = plan.ranks();
        let was_open = |id: &ItemId| was.and_then(|w| w.get(id)).is_none_or(|i| i.is_open());
        let mut groups: BTreeMap<Option<ItemId>, Group> = BTreeMap::new();
        let here = plan.items().filter(|i| i.status == Status::Done && was_open(&i.id));
        for item in here.filter(|i| about.contains(&i.row) && self.may_show(i)) {
            let place = ranks.get(&item.row).copied().unwrap_or_default();
            if item.is_milestone() {
                groups
                    .entry(Some(item.id.clone()))
                    .or_insert_with(|| self.group(item, &ranks));
                continue;
            }
            let over = self.milestone_over(item);
            let group = groups.entry(over.map(|m| m.id.clone()));
            let group = group.or_insert_with(|| over.map(|m| self.group(m, &ranks)).unwrap_or_default());
            group.items.push(Finished {
                id: item.id.clone(),
                title: item.title.clone(),
                kind: item.kind,
                impact: item.impact,
                day: item.finished,
                place,
            });
        }
        // A query can't be asked of what's in the archive, so with one, nothing there may be shown.
        if !self.asked.is_narrowed {
            self.put_away(was, &mut groups);
        }
        let mut groups: Vec<Group> = groups.into_values().collect();
        for group in &mut groups {
            let weight = |f: &Finished| Reverse(f.impact.unwrap_or(Impact::UNSAID));
            match self.asked.items {
                ItemOrder::Impact => group.items.sort_by_key(|f| (weight(f), Reverse(f.day), f.place)),
                ItemOrder::Newest => group.items.sort_by_key(|f| (Reverse(f.day), weight(f), f.place)),
                ItemOrder::Plan => group.items.sort_by_key(|f| f.place),
            }
        }
        let last = |g: &Group| g.items.iter().map(|f| f.day).chain([g.finished]).max().flatten();
        match self.asked.milestones {
            MilestoneOrder::Newest => groups.sort_by_key(|g| (g.id.is_none(), newest(last(g), g.done, g.place))),
            MilestoneOrder::Plan => groups.sort_by_key(|g| (g.id.is_none(), g.place)),
        }
        groups
    }

    fn group(&self, milestone: &Item, ranks: &HashMap<Row, usize>) -> Group {
        Group {
            id: Some(milestone.id.clone()),
            title: Some(milestone.title.clone()),
            done: milestone.status == Status::Done,
            finished: milestone.finished,
            place: ranks.get(&milestone.row).copied().unwrap_or_default(),
            items: Vec::new(),
        }
    }

    /// Add what's in the archive that was finished in time.
    fn put_away(&self, was: Option<&Plan>, groups: &mut BTreeMap<Option<ItemId>, Group>) {
        let plan = self.plan;
        let read = |id: &ItemId| archive::archived_header(plan, plan.archived().get(id)?);
        let day = |header: &ArchivedHeader| header.finished.as_deref().and_then(|d| d.parse().ok());
        // What it's in, the nearest first, which may be in the archive or not.
        let above = |header: &ArchivedHeader| {
            let mut out: Vec<(ItemId, Option<ArchivedHeader>)> = Vec::new();
            let mut parent = header.parent.as_deref().map(ItemId::from);
            while let Some(id) = parent.filter(|id| !out.iter().any(|(seen, _)| seen == id)) {
                let there = read(&id);
                parent = there.as_ref().and_then(|h| h.parent.as_deref()).map(ItemId::from);
                out.push((id, there));
            }
            out
        };
        for id in plan.archived().keys() {
            let was_done = was.is_some_and(|w| w.get(id).is_none_or(|i| !i.is_open()));
            let Some(header) = (!was_done).then(|| read(id)).flatten() else {
                continue;
            };
            let above = above(&header);
            let is_about = self
                .asked
                .root
                .is_none_or(|r| r.id == *id || above.iter().any(|(id, _)| *id == r.id));
            if !is_about || header.status.as_deref() != Some(Status::Done.word()) {
                continue;
            }
            let group_of = |id: &ItemId, header: &ArchivedHeader| Group {
                id: Some(id.clone()),
                title: Some(header.title.clone()),
                done: header.status.as_deref() == Some(Status::Done.word()),
                finished: day(header),
                ..Group::default()
            };
            let kind = header.kind.as_deref().and_then(Kind::parse).unwrap_or_default();
            if kind == Kind::Milestone {
                groups.entry(Some(id.clone())).or_insert_with(|| group_of(id, &header));
                continue;
            }
            let is_milestone = |h: &ArchivedHeader| h.kind.as_deref() == Some(Kind::Milestone.word());
            let over = above
                .iter()
                .find_map(|(id, h)| Some((id, h.as_ref().filter(|h| is_milestone(h))?)));
            let group = groups.entry(over.map(|(id, _)| id.clone()));
            let group = group.or_insert_with(|| over.map(|(id, h)| group_of(id, h)).unwrap_or_default());
            group.items.push(Finished {
                id: id.clone(),
                title: header.title.clone(),
                kind,
                impact: header.impact.as_deref().and_then(|i| Impact::typed(i).ok()),
                day: day(&header),
                place: 0,
            });
        }
    }

    /// The last day that anything in a milestone was begun or finished.
    fn last_worked_on(&self, milestone: &Item) -> Option<Date> {
        let under = self
            .plan
            .descendants(milestone)
            .into_iter()
            .filter_map(|r| self.plan.at(r));
        let under = under.filter(|i| self.may_show(i)).chain([milestone]);
        under.flat_map(|i| [i.started, i.finished]).flatten().max()
    }

    fn waiting(&self, waited: waits::Waited<'_>) -> Option<Waiting> {
        let (what, url, until) = match waited.wait {
            Wait::Event { what, expected } => (what, None, expected),
            Wait::Link { url, what, expected } => (what.as_ref().unwrap_or(url), Some(url.clone()), expected),
            Wait::Hold { why, until, .. } => (why, None, until),
            Wait::Unread(_) => return None,
        };
        Some(Waiting {
            kind: waited.wait.kind()?.word(),
            what: what.clone(),
            url,
            until: *until,
            late: self.plan.is_late(waited.wait),
            // By what's in history now, where it may have been put there again since the plan was like this.
            since: waited.since.filter(|day| *day <= self.plan.today),
            id: waited.on.id.clone(),
            title: waited.on.title.clone(),
            milestone: self.milestone_of(waited.on),
            holds_up: waited.holds,
            ask: self.names(waited.ask.iter().copied()),
        })
    }
}

/// Where a plan stands today, or stood at a point. `here`: the plan that's checked out, which every other is read against.
/// What's asked is of the plan at `end`, if there's one.
pub fn report(here: &Plan, end: Option<&Until>, asked: &Asked<'_>) -> Result<Report, ReviewError> {
    let plan = end.map_or(here, |e| &e.plan);
    let maker = Maker::new(plan, asked);
    let start = asked.since.map(|since| Start::new(here, since, end)).transpose()?;
    let then = start.as_ref().map(|s| Then::new(&s.there, plan, s.day));
    let made = schedule::build(plan, plan.config.workers());

    let under: HashSet<Row> = match asked.root {
        Some(root) => plan.descendants(root).into_iter().chain([root.row]).collect(),
        None => plan.items().map(|i| i.row).collect(),
    };
    // What it needs from elsewhere can hold it as well as what's under it.
    let mut needed = under.clone();
    needed.extend(asked.root.into_iter().flat_map(|root| plan.must_be_done(root)));
    let is_in = |rows: &HashSet<Row>, item: &Item| rows.contains(&item.row) && maker.may_show(item);

    let is_root = |i: &Item| asked.root.is_some_and(|r| r.row == i.row);
    let told = forecast::each(plan, &made, then.as_ref(), &|i| {
        is_in(&under, i) && (i.is_open() || is_root(i))
    });
    let mut told = told;
    if asked.milestones == MilestoneOrder::Newest {
        let place: HashMap<ItemId, usize> = told.iter().enumerate().map(|(n, m)| (m.id.clone(), n)).collect();
        told.sort_by_cached_key(|m| {
            let day = plan.get(&m.id).and_then(|i| maker.last_worked_on(i));
            newest(day, false, place.get(&m.id).copied().unwrap_or_default())
        });
    }
    let mut explained = EXPLAINED;
    let milestones = told
        .into_iter()
        .filter_map(|m| maker.milestone(m, then.as_ref(), &mut explained));

    let decisions = plan
        .in_order()
        .filter(|i| i.is_decision() && i.is_open() && is_in(&needed, i));
    let decisions = decisions.map(|item| Decision {
        id: item.id.clone(),
        title: item.title.clone(),
        milestone: maker.milestone_of(item),
        due: plan.effective_due(item).map(|(due, _)| due),
        holds_up: plan.held_up_by(item),
        owner: item.owner.as_ref().and_then(|h| maker.name(h)),
    });
    let mut decisions: Vec<Decision> = decisions.collect();
    decisions.sort_by_key(|d| Reverse(d.holds_up));

    let waits = waits::waited(plan, &|i| is_in(&needed, i));
    let items = schedule::tree_rows(plan, asked.root).into_iter();
    let items = items.filter_map(|(row, _)| plan.at(row)).filter(|i| maker.may_show(i));
    let items = items.map(|item| Listed {
        id: item.id.clone(),
        title: item.title.clone(),
        kind: item.kind,
        status: item.status,
        milestone: maker.milestone_of(item),
        due: plan.effective_due(item).map(|(due, _)| due),
        likely: made.likely(item.row).filter(|_| item.is_open()),
        late: made.at_risk.contains(&item.row) || plan.is_overdue(item),
        started: item.started,
        finished: item.finished,
        owner: item.owner.as_ref().and_then(|h| maker.name(h)),
        assignees: maker.names(&item.assignees),
    });
    Ok(Report {
        title: asked
            .root
            .filter(|r| maker.may_show(r))
            .map_or_else(|| "Where the plan stands".to_owned(), |r| r.title.clone()),
        day: plan.today,
        until: end.map(|e| e.name.clone()),
        since: start.as_ref().map(|s| s.name.clone()),
        since_day: start.as_ref().map(|s| s.day),
        people: asked.people,
        milestones: milestones.collect(),
        finished: if then.is_some() || end.is_some() {
            maker.finished(then.as_ref().map(Then::plan), &under)
        } else {
            Vec::new()
        },
        decisions,
        waits: waits.into_iter().filter_map(|w| maker.waiting(w)).collect(),
        items: items.collect(),
    })
}
