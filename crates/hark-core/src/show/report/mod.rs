//! Where a plan stands, for people who won't install hark or read a repository.
//!
//! What a report may show is worked out once, here, and every form of it is made from that and from nothing else. So
//! what's left out can't come back by the way it's drawn. Left out for good: items' text, emails, and commits. Left out
//! unless it's asked for: who does what, and who is away. Titles, and what's waited for, are shown as they're written.

mod draw;
mod look;

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
};

use jiff::civil::Date;
use serde::Serialize;
use strum::{EnumString, IntoStaticStr, VariantArray, VariantNames};

pub use draw::{Form, ReportError, Template, draw};
pub use look::{LogoError, Look, Scheme};
pub(crate) use look::{PARTS, is_logo};

use crate::{
    change::archive::{self, ArchivedHeader},
    format::characters::one_run,
    format::item::{Handle, Impact, ItemId, Kind, Status},
    format::units::days_between,
    format::wait::Wait,
    history::forecast::{self, Cause, Done, Effect, Start, Then, Until},
    history::review::ReviewError,
    history::waits,
    plan::{Item, Plan, Progress, Row, schedule},
    text,
};

/// How many milestones are told what moved them, as each takes the plan being laid out for every change.
const EXPLAINED: usize = 10;
/// How many reasons each has.
const REASONS: usize = 2;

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
    /// How many levels of milestones inside others to show; None for all.
    pub depth: Option<usize>,
}

/// What order milestones are in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, IntoStaticStr, EnumString, VariantArray, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum MilestoneOrder {
    /// The latest worked on first, then those that are next.
    #[default]
    Newest,
    /// The latest by its due date first, after those that there's no telling of.
    Late,
    Plan,
}

words!(MilestoneOrder);

/// What order the items of a milestone are in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, IntoStaticStr, EnumString, VariantArray, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum ItemOrder {
    /// What matters the most first, then the newest.
    #[default]
    Impact,
    Newest,
    Plan,
}

words!(ItemOrder);

/// The whole of a report, as its JSON has it, and as a template is given it.
#[derive(Debug, Serialize)]
pub struct Report {
    /// What it's of: the project, or one item.
    pub title: String,
    pub project: String,
    /// The day that it's of.
    pub day: Date,
    /// The point that it's of, if it isn't of now: a tag, a branch, or a day.
    pub until: Option<String>,
    /// The point that it's compared with, if any, and its day.
    pub since: Option<String>,
    pub since_day: Option<Date>,
    /// Whether it says who does what.
    pub people: bool,
    /// What to worry about, in a sentence. None if no milestone is open.
    pub headline: Option<String>,
    /// How many milestones are late, are likely to be, or are due and have no likely date.
    pub late: usize,
    /// Whether the likely date of any depends on work that nobody has.
    pub on_untaken: bool,
    /// How much was finished, and is to be decided.
    pub summary: String,
    /// Those that are open.
    pub milestones: Vec<Milestone>,
    /// Tasks that are being worked on, and those that are handed off, what matters the most first.
    pub in_progress: Vec<Doing>,
    /// Finished since then, or by the point that it's of, under the milestone each is in. Nothing if it's of now, and
    /// isn't compared.
    pub finished: Vec<Group>,
    /// Those still to be made: what's overdue first, and then what holds up the most.
    pub decisions: Vec<Decision>,
    /// What's waited for from outside, and what's on hold, the oldest first.
    pub waits: Vec<Waiting>,
    /// What isn't planned yet.
    pub backlogs: Vec<Backlog>,
    /// Every item, as the plan's tree has them.
    pub items: Vec<Listed>,
}

#[derive(Debug, Serialize)]
pub struct Milestone {
    pub id: ItemId,
    pub title: String,
    /// The milestone that it's in.
    pub within: Option<String>,
    /// How many of those before it in the list it's in: it comes right after them.
    pub depth: usize,
    /// Those inside it that aren't shown.
    pub hidden: Option<Hidden>,
    pub status: Status,
    /// Of the tasks in it, and in every milestone in it.
    pub done: usize,
    pub work: usize,
    pub decided: usize,
    pub decisions: usize,
    pub due: Option<Date>,
    pub likely: Option<Date>,
    /// Whether that depends on work that nobody has.
    pub on_untaken: bool,
    pub finished: Option<Date>,
    pub late: bool,
    /// From when it's due to when it's likely done, or to today if that's to come and it's due already.
    pub days_late: Option<i64>,
    /// How many days ago it was due, if it was.
    pub days_overdue: Option<i64>,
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

/// How the open milestones that aren't shown are doing, so that leaving them out hides no trouble.
#[derive(Debug, Default, Serialize)]
pub struct Hidden {
    pub count: usize,
    pub overdue: usize,
    /// Likely late, or due with no likely date, and not overdue yet.
    pub late: usize,
    /// With no likely date, and not due.
    pub undated: usize,
}

impl Hidden {
    fn of<'m>(milestones: impl Iterator<Item = &'m Milestone>) -> Hidden {
        let mut out = Hidden::default();
        for milestone in milestones.filter(|m| m.finished.is_none()) {
            out.count += 1;
            if milestone.days_overdue.is_some() {
                out.overdue += 1;
            } else if milestone.late {
                out.late += 1;
            } else if milestone.likely.is_none() {
                out.undated += 1;
            }
        }
        out
    }
}

/// What was finished in a milestone.
#[derive(Debug, Default, Serialize)]
pub struct Group {
    /// None for what's in no milestone.
    pub id: Option<ItemId>,
    pub title: Option<String>,
    /// The milestone that this one is in.
    pub within: Option<String>,
    /// Whether the milestone is done too, and when, if its file says.
    pub done: bool,
    pub finished: Option<Date>,
    /// By how many days it was finished late.
    pub days_late: Option<i64>,
    pub items: Vec<Finished>,
    /// The id of what it's in.
    #[serde(skip)]
    parent: Option<ItemId>,
    /// Whether it's only here for what's in it, as nothing right under it was finished.
    #[serde(skip)]
    is_above: bool,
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

/// These, each right after what it's in, and otherwise in the order they come; with how deep each is.
fn nested<T>(all: Vec<T>, id: impl Fn(&T) -> Option<ItemId>, parent: impl Fn(&T) -> Option<ItemId>) -> Vec<(T, usize)> {
    let there: HashSet<ItemId> = all.iter().filter_map(&id).collect();
    let mut under: HashMap<Option<ItemId>, Vec<T>> = HashMap::new();
    for one in all {
        let above = parent(&one).filter(|p| there.contains(p));
        under.entry(above).or_default().push(one);
    }
    let mut out = Vec::new();
    let with_depth = |all: Vec<T>, depth: usize| all.into_iter().rev().map(move |one| (one, depth));
    let mut left: Vec<(T, usize)> = with_depth(under.remove(&None).unwrap_or_default(), 0).collect();
    while let Some((one, depth)) = left.pop() {
        let inside = id(&one).and_then(|id| under.remove(&Some(id))).unwrap_or_default();
        left.extend(with_depth(inside, depth + 1));
        out.push((one, depth));
    }
    out
}

/// Where one goes among milestones, by the last day of any work on it: the latest first, and of those that are as late,
/// the open ones as they come, and then what's done, the last first.
fn newest(day: Option<Date>, is_done: bool, place: usize) -> (Reverse<Option<Date>>, bool, isize) {
    let place = place.cast_signed();
    (Reverse(day), is_done, if is_done { -place } else { place })
}

#[derive(Debug, Serialize)]
pub struct Doing {
    pub id: ItemId,
    pub title: String,
    pub milestone: Option<String>,
    /// The backlog that it's in, where no milestone has it.
    pub backlog: Option<String>,
    pub status: Status,
    pub started: Option<Date>,
    pub assignees: Vec<String>,
}

/// What's on hold with no day given, and has others under it. The report says how much is in it, and no more.
#[derive(Debug, Serialize)]
pub struct Backlog {
    pub id: ItemId,
    pub title: String,
    /// The open items in it, but for what's in progress, and what a milestone in it has.
    pub items: usize,
}

#[derive(Debug, Serialize)]
pub struct Decision {
    pub id: ItemId,
    pub title: String,
    pub milestone: Option<String>,
    pub due: Option<Date>,
    /// How many days ago it was due, if it was.
    pub days_overdue: Option<i64>,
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
    /// Whether that depends on work that nobody has.
    pub on_untaken: bool,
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

    /// Whether an item is only kept for another time: it's in a backlog, or is one, and no milestone has it or waits for
    /// it.
    fn is_put_aside(&self, item: &Item) -> bool {
        let plan = self.plan;
        let above = plan.ancestors(item);
        let is_held = |i: &Item| {
            let mut waits = plan.waits(i);
            waits.any(|w| matches!(w, Wait::Hold { until: None, .. }))
        };
        let has_milestone = |i: &Item| i.is_milestone() || plan.ancestors(i).iter().any(|a| a.is_milestone());
        let is_one = is_held(item) && !plan.descendants(item).is_empty();
        if has_milestone(item) || !(is_one || above.iter().copied().any(is_held)) {
            return false;
        }
        let under = plan.descendants(item).into_iter().filter_map(|r| plan.at(r));
        let mut held = under.filter(|i| i.is_open()).chain([item]);
        !held.any(|i| has_milestone(i) || plan.waiting_for(i).into_iter().any(has_milestone))
    }

    /// The outermost backlogs that no milestone has, with something open in them.
    fn backlogs(&self, is_in: &dyn Fn(&Item) -> bool) -> Vec<Backlog> {
        let plan = self.plan;
        let has_milestone = |i: &Item| i.is_milestone() || plan.ancestors(i).iter().any(|a| a.is_milestone());
        let mut found: Vec<Backlog> = Vec::new();
        for item in plan
            .in_order()
            .filter(|i| i.is_open() && !i.status.is_under_way() && self.may_show(i) && is_in(i))
        {
            let Some(on) = plan.backlog_of(item).filter(|on| self.may_show(on)) else {
                continue;
            };
            if has_milestone(item) {
                continue;
            }
            match found.iter_mut().find(|b| b.id == on.id) {
                Some(one) => one.items += 1,
                None => found.push(Backlog {
                    id: on.id.clone(),
                    title: on.title.clone(),
                    items: 1,
                }),
            }
        }
        found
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
        if cause.is_time {
            return Some("What's left to do was planned for sooner".to_owned());
        }
        let sizes = change.strip_prefix("estimate ").and_then(|c| c.split_once(" → "));
        let change = match sizes.filter(|(was, is)| *was != "none" && *is != "none") {
            Some((was, is)) => format!("now estimated at {is}, not {was}"),
            None => change.to_owned(),
        };
        let what = match &cause.title {
            Some(title) => format!("{}: {change}", one_run(title)),
            // It begins with whoever's days they are, spelled as they are elsewhere.
            None if cause.nameless.is_some() && self.asked.people => change,
            None => text::capitalized(&change),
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
        if let Done::Waiting { on, .. } = &told.done {
            out.push(self.no_date(on, &told.id));
        }
        if !told.late_for.is_empty() {
            out.push(if self.asked.people {
                format!("It would be in time but for {}", schedule::whose_days(&told.late_for))
            } else {
                "Fewer people are there on some of the days".to_owned()
            });
        }
        out
    }

    /// Why there's no telling when something is done, by the item that it's for want of.
    fn no_date(&self, on: &ItemId, milestone: &ItemId) -> String {
        let Some(on) = self.plan.get(on).filter(|on| self.may_show(on)) else {
            return "Something it needs has no date yet".to_owned();
        };
        let dayless = self.plan.waits(on).filter(|w| self.plan.free_on(w).is_none());
        let said = dayless.filter_map(|wait| match wait {
            Wait::Event { what, .. } => Some(format!("waits for {}, with no day given", one_run(what))),
            Wait::Link { what, url, .. } => {
                let what = what.as_ref().unwrap_or(url);
                Some(format!("waits for {}, with no day given", one_run(what)))
            }
            // As most of them are written: on hold until something.
            Wait::Hold { why, .. } if why.starts_with("until ") => Some(format!("is on hold {}", one_run(why))),
            Wait::Hold { why, .. } => Some(format!("is on hold: {}", one_run(why))),
            Wait::Unread(_) => None,
        });
        let said = text::join(said, ", and ");
        let title = one_run(&on.title);
        match (said.is_empty(), on.id == *milestone) {
            (true, _) => format!("Nobody is there to do {title}"),
            (false, true) => format!("It {said}"),
            (false, false) => format!("{title} {said}"),
        }
    }

    /// For how many days a day has passed, if it has.
    fn days_since(&self, day: Option<Date>) -> Option<i64> {
        day.map(|day| days_between(day, self.plan.today))
            .filter(|days| *days > 0)
    }

    /// How far along the tasks in a milestone are, with those of every milestone in it: so what each says adds up. A
    /// task counts once, whatever is under it.
    fn progress(&self, milestone: &Item) -> Progress {
        let mut counted = Progress::default();
        let mut seen = HashSet::new();
        let mut left = vec![milestone];
        while let Some(over) = left.pop() {
            for item in self.plan.children(over).filter(|c| c.is_live() && self.may_show(c)) {
                if !item.is_milestone() {
                    counted = counted + self.plan.alone(item);
                } else if seen.insert(item.row) {
                    left.push(item);
                }
            }
        }
        counted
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
            Done::Likely { day, .. } => Some(*day),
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
        // What keeps it from having a date is enough: what else moved it meanwhile can't matter yet.
        let is_dayless = likely.is_none() && !why.is_empty();
        if let Some(then) = then.filter(|_| is_worse && !is_dayless && *may_explain > 0) {
            *may_explain -= 1;
            let causes = then.before(plan, &told.id).causes;
            // Time alone is the reason only if there's no other.
            let (time, others): (Vec<&Cause>, Vec<&Cause>) = causes.iter().partition(|c| c.is_time);
            let others = others.into_iter().filter(|c| !c.is_finish);
            let mut reasons: Vec<String> = others.filter_map(|c| self.cause(c)).collect();
            if reasons.is_empty() && why.is_empty() {
                reasons.extend(time.into_iter().filter_map(|c| self.cause(c)));
            }
            why.extend(reasons.into_iter().take(REASONS));
        }
        let counted = self.progress(item);
        let Progress {
            done,
            work,
            decided,
            decisions,
            ..
        } = counted;
        let before = then.and_then(|t| t.plan().get(&told.id).map(|i| (t.plan(), i)));
        Some(Milestone {
            within: self.milestone_of(item),
            depth: 0,
            hidden: None,
            status: item.status,
            done,
            work,
            decided,
            decisions,
            due: told.due,
            likely,
            on_untaken: told.done.is_on_untaken(),
            finished: item.finished,
            late: told.is_late,
            days_late: told
                .due
                .filter(|_| told.is_late)
                .map(|due| days_between(due, likely.unwrap_or(plan.today).max(plan.today)))
                .filter(|days| *days > 0),
            days_overdue: self.days_since(told.due).filter(|_| plan.is_overdue(item)),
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
                let group = groups.entry(Some(item.id.clone()));
                group.or_insert_with(|| self.group(item, &ranks)).is_above = false;
                continue;
            }
            let over = self.milestone_over(item);
            let group = groups.entry(over.map(|m| m.id.clone()));
            let group = group.or_insert_with(|| over.map(|m| self.group(m, &ranks)).unwrap_or_default());
            group.is_above = false;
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
        for id in groups.keys().flatten().cloned().collect::<Vec<_>>() {
            let above = plan.get(&id).map(|i| plan.ancestors(i)).unwrap_or_default();
            for milestone in above.into_iter().filter(|a| a.is_milestone() && self.may_show(a)) {
                let group = groups.entry(Some(milestone.id.clone()));
                group.or_insert_with(|| self.group(milestone, &ranks));
            }
        }
        // The last day of each, or of anything in it.
        let mut last: HashMap<ItemId, Option<Date>> = HashMap::new();
        for group in groups.values() {
            let day = group
                .items
                .iter()
                .map(|f| f.day)
                .chain([group.finished])
                .max()
                .flatten();
            let mut at = group.id.clone();
            while let Some(id) = at {
                let known = last.entry(id.clone()).or_default();
                *known = day.max(*known);
                at = groups.get(&Some(id)).and_then(|g| g.parent.clone());
            }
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
        let last = |g: &Group| g.id.as_ref().and_then(|id| last.get(id).copied().flatten());
        match self.asked.milestones {
            MilestoneOrder::Newest | MilestoneOrder::Late => {
                groups.sort_by_key(|g| (g.id.is_none(), newest(last(g), g.done, g.place)));
            }
            MilestoneOrder::Plan => groups.sort_by_key(|g| (g.id.is_none(), g.place)),
        }
        let groups = nested(groups, |g| g.id.clone(), |g| g.parent.clone());
        groups.into_iter().map(|(g, _)| g).filter(|g| !g.is_above).collect()
    }

    fn group(&self, milestone: &Item, ranks: &HashMap<Row, usize>) -> Group {
        let over = self.milestone_over(milestone);
        Group {
            within: over.map(|m| m.title.clone()),
            parent: over.map(|m| m.id.clone()),
            is_above: true,
            id: Some(milestone.id.clone()),
            title: Some(milestone.title.clone()),
            done: milestone.status == Status::Done,
            finished: milestone.finished,
            days_late: (self.plan.effective_due(milestone).map(|(due, _)| due))
                .zip(milestone.finished)
                .map(|(due, finished)| days_between(due, finished))
                .filter(|days| *days > 0),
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
            holds_up: {
                let held = waited.held.iter().filter_map(|row| self.plan.at(*row));
                held.filter(|i| self.may_show(i)).count()
            },
            ask: self.names(waited.ask.iter().copied()),
        })
    }
}

fn is_likely_late(m: &Milestone) -> bool {
    m.days_overdue.is_some() || m.late && m.likely.is_some()
}

/// How the open milestones are doing: what's wrong, or if nothing is, which is the next to be done.
fn headline(milestones: &[Milestone], today: Date) -> Option<String> {
    let open: Vec<&Milestone> = milestones.iter().filter(|m| m.finished.is_none()).collect();
    let overdue = open.iter().filter(|m| m.days_overdue.is_some()).count();
    let late = open.iter().filter(|m| is_likely_late(m)).count() - overdue;
    let undated = open.iter().filter(|m| m.likely.is_none() && !is_likely_late(m));
    let (due, unknown): (Vec<&Milestone>, Vec<&Milestone>) = undated.copied().partition(|m| m.late);
    let (due, unknown) = (due.len(), unknown.len());
    let all = text::count(open.len(), "milestone");
    let is = |n: usize| if n == 1 { "is" } else { "are" };
    let has = |n: usize| if n == 1 { "has" } else { "have" };
    let wrong: [(usize, String); 4] = [
        (overdue, format!("{} overdue", is(overdue))),
        (late, format!("{} likely to be late", is(late))),
        (due, format!("{} a due date but no likely one", has(due))),
        (unknown, format!("{} no likely date", has(unknown))),
    ];
    let mut wrong = wrong.into_iter().filter(|(n, _)| *n > 0);
    if let Some((n, what)) = wrong.next() {
        let more: Vec<String> = wrong.map(|(n, what)| format!("{n} more {what}")).collect();
        let more = match more.as_slice() {
            [] => String::new(),
            [one] => format!(", and {one}"),
            [one, two] => format!(", {one}, and {two}"),
            [one, two, three, ..] => format!(", {one}, {two}, and {three}"),
        };
        return Some(format!("{n} of {all} {what}{more}."));
    }
    let next = open.iter().filter_map(|m| Some((m.likely?, &m.title)));
    let (on, title) = next.min_by_key(|(day, _)| *day)?;
    let (on, title) = (draw::day(&on.to_string(), today, false), one_run(title));
    Some(match open.len() {
        1 => format!("{title} is likely done {on}."),
        _ => format!("{all} are open. The next, {title}, is likely done {on}."),
    })
}

/// How much was finished, and what's to be decided or is late in coming. `finished`: None if nothing is compared.
fn summary(
    finished: Option<&[Group]>,
    since: Option<&str>,
    decisions: &[Decision],
    waits: &[Waiting],
    hidden: Option<(usize, usize)>,
) -> String {
    let mut out = Vec::new();
    if let Some(finished) = finished {
        let items: usize = finished.iter().map(|g| g.items.len()).sum();
        let whole = finished.iter().filter(|g| g.done).count();
        let whole = if whole > 0 {
            format!("{} and ", text::count(whole, "milestone"))
        } else {
            String::new()
        };
        let since = since.map(|s| format!(" since {s}")).unwrap_or_default();
        out.push(format!("{whole}{} finished{since}.", text::count(items, "item")));
    }
    if !decisions.is_empty() {
        let late = decisions.iter().filter(|d| d.days_overdue.is_some()).count();
        let late = if late > 0 {
            format!(", {late} of them overdue")
        } else {
            String::new()
        };
        out.push(format!("{} to make{late}.", text::count(decisions.len(), "decision")));
    }
    match waits.iter().filter(|w| w.late).count() {
        0 => {}
        1 => out.push("1 thing that's waited for is late.".to_owned()),
        late => out.push(format!("{late} things that are waited for are late.")),
    }
    if let Some((shown, all)) = hidden {
        let are = if shown == 1 { "is" } else { "are" };
        out.push(format!("Only {shown} of the {all} milestones {are} shown."));
    }
    text::join(out, " ")
}

/// Those that are to be shown, each with how those inside it that aren't are doing.
fn shown(all: Vec<Milestone>, is_shown: impl Fn(usize) -> bool) -> Vec<Milestone> {
    let mut out: Vec<Milestone> = Vec::new();
    let mut inside: Vec<Milestone> = Vec::new();
    // Each comes right after what it's in, so those that aren't shown are in the last that is.
    let settle = |out: &mut Vec<Milestone>, inside: &mut Vec<Milestone>| {
        let hidden = Hidden::of(inside.iter());
        if let Some(over) = out.last_mut().filter(|_| hidden.count > 0) {
            over.hidden = Some(hidden);
        }
        inside.clear();
    };
    for milestone in all {
        if is_shown(milestone.depth) {
            settle(&mut out, &mut inside);
            out.push(milestone);
        } else {
            inside.push(milestone);
        }
    }
    settle(&mut out, &mut inside);
    out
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
    if asked.milestones == MilestoneOrder::Late {
        let days = |m: &forecast::Milestone| match (m.due, &m.done) {
            (Some(due), Done::Likely { day, .. }) => days_between(due, *day),
            (Some(_), _) => i64::MAX,
            (None, _) => i64::MIN,
        };
        // An outer one goes by the worst in it, so that what's late inside isn't lost under one that's in time.
        let mut worst: HashMap<ItemId, i64> = HashMap::new();
        for milestone in &told {
            let above = plan.get(&milestone.id).map(|i| plan.ancestors(i)).unwrap_or_default();
            for id in above.into_iter().map(|i| &i.id).chain([&milestone.id]) {
                let known = worst.entry(id.clone()).or_insert(i64::MIN);
                *known = days(milestone).max(*known);
            }
        }
        told.sort_by_key(|m| Reverse(worst.get(&m.id).copied()));
    }
    if asked.milestones == MilestoneOrder::Newest {
        let place: HashMap<ItemId, usize> = told.iter().enumerate().map(|(n, m)| (m.id.clone(), n)).collect();
        told.sort_by_cached_key(|m| {
            let day = plan.get(&m.id).and_then(|i| maker.last_worked_on(i));
            newest(day, false, place.get(&m.id).copied().unwrap_or_default())
        });
    }
    let over = |m: &forecast::Milestone| maker.milestone_over(plan.get(&m.id)?).map(|over| over.id.clone());
    let told = nested(told, |m| Some(m.id.clone()), over);
    let is_shown = |depth: usize| asked.depth.is_none_or(|levels| depth < levels);
    let mut explained = EXPLAINED;
    let milestones = told.into_iter().filter_map(|(m, depth)| {
        let mut none = 0;
        let explained = if is_shown(depth) { &mut explained } else { &mut none };
        let told = maker.milestone(m, then.as_ref(), explained)?;
        Some(Milestone { depth, ..told })
    });

    // Unless it's what was asked about.
    let is_aside = |item: &Item| asked.root.is_none() && maker.is_put_aside(item);
    let decisions = plan
        .in_order()
        .filter(|i| i.is_decision() && i.is_open() && is_in(&needed, i) && !is_aside(i));
    let decisions = decisions.map(|item| Decision {
        id: item.id.clone(),
        title: item.title.clone(),
        milestone: maker.milestone_of(item),
        due: plan.effective_due(item).map(|(due, _)| due),
        days_overdue: maker
            .days_since(plan.effective_due(item).map(|(due, _)| due))
            .filter(|_| plan.is_overdue(item)),
        holds_up: plan.held_up(item).into_iter().filter(|i| maker.may_show(i)).count(),
        owner: item.owner.as_ref().and_then(|h| maker.name(h)),
    });
    let mut decisions: Vec<Decision> = decisions.collect();
    decisions.sort_by_key(|d| (Reverse(d.days_overdue), Reverse(d.holds_up)));

    let waits = waits::waited(plan, &|i| is_in(&needed, i) && !is_aside(i)).into_iter();
    let waits: Vec<Waiting> = waits.filter_map(|w| maker.waiting(w)).collect();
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
        on_untaken: item.is_open() && made.likely(item.row).is_some() && made.on_untaken.contains(&item.row),
        late: made.at_risk.contains(&item.row) || plan.is_overdue(item),
        started: item.started,
        finished: item.finished,
        owner: item.owner.as_ref().and_then(|h| maker.name(h)),
        assignees: maker.names(&item.assignees),
    });
    let doing = plan
        .in_order()
        .filter(|i| i.status.is_under_way() && i.kind == Kind::Task && is_in(&under, i));
    let doing = doing.map(|item| Doing {
        id: item.id.clone(),
        title: item.title.clone(),
        milestone: maker.milestone_of(item),
        backlog: plan
            .backlog_of(item)
            .filter(|on| maker.may_show(on) && maker.milestone_over(item).is_none())
            .map(|on| on.title.clone()),
        status: item.status,
        started: item.started,
        assignees: maker.names(&item.assignees),
    });
    let milestones: Vec<Milestone> = milestones.collect();
    let headline = headline(&milestones, plan.today);
    let finished = if then.is_some() || end.is_some() {
        maker.finished(then.as_ref().map(Then::plan), &under)
    } else {
        Vec::new()
    };
    let since = start.as_ref().map(|s| s.name.clone());
    // As its settings are now, for a report of another point too.
    let project = look::project(here);
    let late = milestones.iter().filter(|m| m.late || m.days_overdue.is_some()).count();
    let (total, milestones) = (milestones.len(), shown(milestones, is_shown));
    let hidden = (milestones.len() < total).then_some((milestones.len(), total));
    Ok(Report {
        title: asked
            .root
            .filter(|r| maker.may_show(r))
            .map_or_else(|| project.clone(), |r| r.title.clone()),
        project,
        day: plan.today,
        until: end.map(|e| e.name.clone()),
        headline,
        late,
        on_untaken: milestones.iter().any(|m| m.on_untaken),
        summary: summary(
            (since.is_some() || end.is_some()).then_some(&finished),
            since.as_ref().map(|s| draw::day(s, plan.today, false)).as_deref(),
            &decisions,
            &waits,
            hidden,
        ),
        since,
        since_day: start.as_ref().map(|s| s.day),
        people: asked.people,
        milestones,
        in_progress: doing.collect(),
        finished,
        decisions,
        waits,
        backlogs: maker.backlogs(&|i| is_in(&under, i)),
        items: items.collect(),
    })
}
