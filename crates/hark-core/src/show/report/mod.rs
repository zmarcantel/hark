//! Where a plan stands, for people who won't install hark or read a repository.
//!
//! What a report may show is worked out once, here, and every form of it is made from that and from nothing else. So
//! what's left out can't come back by the way it's drawn. Left out for good: items' text, emails, and commits. Left out
//! unless it's asked for: who does what, and who is away. Titles, and what's waited for, are shown as they're written.

mod draw;

use std::collections::HashSet;

use jiff::civil::Date;
use serde::Serialize;

pub use draw::{Form, ReportError, draw};

use crate::{
    change::archive,
    format::characters::one_run,
    format::item::{Handle, ItemId, Kind, Status},
    format::units::days_between,
    format::wait::Wait,
    history::forecast::{self, Cause, Done, Effect, Start, Then},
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
}

/// The whole of a report, as its JSON has it, and as a template is given it.
#[derive(Debug, Serialize)]
pub struct Report {
    pub title: String,
    /// The day that it's of.
    pub day: Date,
    /// The day that it's compared with, if any.
    pub since: Option<Date>,
    /// Whether it says who does what.
    pub people: bool,
    /// Those that are open, in plan order.
    pub milestones: Vec<Milestone>,
    /// Finished since then, milestones first and then the latest. Nothing if it isn't compared.
    pub finished: Vec<Finished>,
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

#[derive(Debug, Serialize)]
pub struct Finished {
    pub id: ItemId,
    pub title: String,
    pub kind: Kind,
    /// None if its file doesn't say.
    pub day: Option<Date>,
    /// The milestone that it's in.
    pub milestone: Option<String>,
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

    fn milestone_of(&self, item: &Item) -> Option<String> {
        let above = self.plan.ancestors(item).into_iter();
        let mut above = above.filter(|a| a.is_milestone() && self.may_show(a));
        above.next().map(|a| a.title.clone())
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

    /// What's done now and wasn't then, archived since or not.
    fn finished(&self, was: &Plan, about: &HashSet<Row>) -> Vec<Finished> {
        let plan = self.plan;
        let was_open = |id: &ItemId| was.get(id).is_none_or(|i| i.is_open());
        let here = plan.items().filter(|i| i.status == Status::Done && was_open(&i.id));
        let here = here.filter(|i| about.contains(&i.row) && self.may_show(i));
        let here = here.map(|i| Finished {
            id: i.id.clone(),
            title: i.title.clone(),
            kind: i.kind,
            day: i.finished,
            milestone: self.milestone_of(i),
        });
        let mut out: Vec<Finished> = here.collect();
        // A query can't be asked of what's in the archive, so with one, nothing there may be shown.
        if !self.asked.is_narrowed {
            let under = self.asked.root.and_then(|r| was.get(&r.id)).map(|r| was.descendants(r));
            let gone = was.items().filter(|i| i.is_open() && plan.get(&i.id).is_none());
            let gone = gone.filter(|i| self.asked.root.is_none() || under.as_ref().is_some_and(|u| u.contains(&i.row)));
            out.extend(gone.filter_map(|i| {
                let front = archive::archived_header(plan, plan.archived().get(&i.id)?)?;
                (front.status.as_deref() == Some(Status::Done.word())).then(|| Finished {
                    id: i.id.clone(),
                    title: front.title,
                    kind: i.kind,
                    day: None,
                    milestone: was
                        .ancestors(i)
                        .into_iter()
                        .find(|a| a.is_milestone())
                        .map(|a| a.title.clone()),
                })
            }));
        }
        out.sort_by_key(|f| (f.kind != Kind::Milestone, std::cmp::Reverse(f.day)));
        out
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
            since: waited.since,
            id: waited.on.id.clone(),
            title: waited.on.title.clone(),
            milestone: self.milestone_of(waited.on),
            holds_up: waited.holds,
            ask: self.names(waited.ask.iter().copied()),
        })
    }
}

/// Where a plan stands today.
pub fn report(plan: &Plan, asked: &Asked<'_>) -> Result<Report, ReviewError> {
    let maker = Maker::new(plan, asked);
    let start = asked.since.map(|since| Start::new(plan, since, None)).transpose()?;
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
    decisions.sort_by_key(|d| std::cmp::Reverse(d.holds_up));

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
        since: start.as_ref().map(|s| s.day),
        people: asked.people,
        milestones: milestones.collect(),
        finished: then
            .as_ref()
            .map(|t| maker.finished(t.plan(), &under))
            .unwrap_or_default(),
        decisions,
        waits: waits.into_iter().filter_map(|w| maker.waiting(w)).collect(),
        items: items.collect(),
    })
}
