//! When something is likely done, when it was likely done at some point before, and what moved it.
//!
//! What moved it is found by going from the plan as it was to the plan as it is one change at a time, and laying out
//! each plan on the way. So what each did adds up to the whole, and a change that only filled a gap moved nothing.
//! First the days that went by, with what was left then. Then waits that ended, work done, new estimates, and so on,
//! with new waits last: with no day to go by, one would hide what the others did. After what it needs come the days that
//! each person works, the teams, and the settings. All the items it doesn't need go together at the end: other work can
//! move it too, as it takes the same people's time.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::Arc,
};

use jiff::civil::Date;
use rayon::prelude::*;
use serde::Serialize;

use crate::{
    config::Setting,
    format::characters::one_run,
    format::item::{Handle, ItemId, Record, Status},
    format::units::{Estimate, Hours, WorkWeek, days_between},
    format::wait::Wait,
    history::followed::Names,
    history::review::{self, ReviewError},
    history::since::{self, End, SinceError},
    history::waits,
    people::{Person, Work},
    plan::{Item, Plan, Who, schedule, schedule::Schedule},
    text,
};

/// When something is done, as its plan has it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Done {
    Likely {
        day: Date,
        /// Whether that depends on work that nobody has: see `Schedule::on_untaken`.
        on_untaken: bool,
    },
    Finished {
        day: Option<Date>,
    },
    /// It waits with no day to go by: for what.
    Waiting {
        why: String,
        /// The same without the names of people and teams.
        #[serde(skip)]
        nameless: String,
        /// The item that it's for want of.
        #[serde(skip)]
        on: ItemId,
    },
    Dropped,
    /// It can't be worked out, as for what's in a loop.
    Unknown,
}

impl Done {
    /// Whether it's a day that depends on work that nobody has.
    pub fn is_on_untaken(&self) -> bool {
        matches!(self, Done::Likely { on_untaken: true, .. })
    }

    pub fn words(&self) -> String {
        match self {
            Done::Likely { day, on_untaken } => format!("{day}{}", if *on_untaken { "*" } else { "" }),
            Done::Finished { day: Some(day) } => format!("finished {day}"),
            Done::Finished { day: None } => "finished".to_owned(),
            Done::Waiting { why, .. } => format!("no likely date: {why}"),
            Done::Dropped => "dropped".to_owned(),
            Done::Unknown => "no likely date: it can't be worked out".to_owned(),
        }
    }
}

/// What a change did to when something is done.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Effect {
    /// By so many working hours: later, or sooner if it's less than none.
    MovedHours(f64),
    /// There's no telling any more.
    LostDate,
    GainedDate,
}

/// One change, and what it did.
#[derive(Debug, Clone, Serialize)]
pub struct Cause {
    /// None for what isn't about one item.
    pub item: Option<ItemId>,
    pub title: Option<String>,
    pub change: String,
    /// The same without anyone's name, or when they're away. None if it has neither.
    #[serde(skip)]
    pub nameless: Option<&'static str>,
    pub effect: Option<Effect>,
    /// Whether it's about what an item waits for from outside the plan.
    #[serde(skip)]
    pub is_wait: bool,
    /// Whether it's only that days went by.
    #[serde(skip)]
    pub is_time: bool,
    /// Whether it's that the item was finished. That holds nothing up: what it took is in the days that went by.
    #[serde(skip)]
    pub is_finish: bool,
}

impl Cause {
    /// `T00004 Print: estimate 3d → 5d`
    pub fn words(&self) -> String {
        match (&self.item, &self.title) {
            (Some(id), Some(title)) => format!("{id} {}: {}", one_run(title), self.change),
            _ => self.change.clone(),
        }
    }
}

/// The plan at the point that's compared with.
#[derive(Debug, Clone, Serialize)]
pub struct Before {
    /// As it was given.
    pub since: String,
    pub day: Date,
    /// None if the item wasn't there.
    pub done: Option<Done>,
    /// Of `causes` together, in working hours. None unless there's a day at both ends.
    pub moved_hours: Option<f64>,
    /// What did the most first, then what did nothing.
    pub causes: Vec<Cause>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Forecast {
    pub id: ItemId,
    pub title: String,
    pub done: Done,
    /// Whose days off make it late, if it would be in time without them.
    pub late_for: Vec<Handle>,
    /// What it needs, or itself, that's handed off. The day goes by what their estimates have left, with nothing for a
    /// check that finds something, or for another round.
    pub handed_off: Vec<ItemId>,
    pub before: Option<Before>,
}

/// Each item's record, by the name of its file.
type Records = BTreeMap<String, Arc<Record>>;

/// When an item is done in a plan, and that in working hours from a day, to measure by: those of a `week`, as two plans
/// can have others.
fn done(plan: &Plan, id: &ItemId, from: Date, week: &WorkWeek) -> (Done, Option<f64>) {
    // What's over needs no laying out.
    over(plan, id, from, week)
        .unwrap_or_else(|| done_in(plan, &schedule::build(plan, plan.config.workers()), id, from, week))
}

/// The same, by a plan that's laid out already.
fn done_in(plan: &Plan, laid_out: &Schedule, id: &ItemId, from: Date, week: &WorkWeek) -> (Done, Option<f64>) {
    if let Some(over) = over(plan, id, from, week) {
        return over;
    }
    let Some(item) = plan.get(id) else {
        return (Done::Unknown, None);
    };
    if let Some(on) = laid_out.undated.get(&item.row).and_then(|r| plan.at(*r)) {
        let (why, nameless) = (plan.with_no_day(on), plan.with_no_day_or_names(on));
        let on = on.id.clone();
        return (Done::Waiting { why, nameless, on }, None);
    }
    match (laid_out.likely(item.row), laid_out.extent(item.row)) {
        (Some(day), Some((_, end))) => {
            let end = laid_out.in_hours_of(week, end);
            let on_untaken = laid_out.on_untaken.contains(&item.row);
            let done = Done::Likely { day, on_untaken };
            (done, Some(hours_until(plan.today, from, week) + end))
        }
        _ => (Done::Unknown, None),
    }
}

/// The plan at a point, to forecast by. One in the past is laid out on its own day, and a branch today.
pub struct Until {
    pub plan: Plan,
    /// Its commit.
    point: String,
    /// What to call it.
    pub(crate) name: String,
}

pub fn until(plan: &Plan, given: &str) -> Result<Until, ReviewError> {
    let point = point_of(plan, given, End::Stop)?;
    let there = review::plan_at(plan, &point)?;
    let day = day_of(plan, given, &point)?.min(plan.today);
    Ok(Until {
        plan: if day == plan.today {
            there
        } else {
            there.with_records(&there.records(), day)
        },
        point,
        name: name_of(plan, given, End::Stop)?,
    })
}

fn name_of(plan: &Plan, given: &str, end: End) -> Result<String, ReviewError> {
    let tags = plan.config.text(Setting::Releases);
    Ok(since::called(&*plan.history, given, tags, &plan.zone, end)?)
}

fn point_of(plan: &Plan, given: &str, end: End) -> Result<String, ReviewError> {
    let tags = plan.config.text(Setting::Releases);
    let point = since::resolve(&*plan.history, given, tags, &plan.zone, end)?;
    Ok(point.ok_or_else(|| SinceError::NoCommit(format!("before {given}")))?)
}

/// Where what leads to a commit begins, and the day, for a time given that's before that. In a clone that has only part of it, that isn't
/// known.
pub(super) fn beginning(plan: &Plan, given: &str, end: &str) -> Result<(String, Date), ReviewError> {
    let none = || SinceError::NoCommit(format!("before {given}"));
    if plan.history.is_cut_short() {
        return Err(none().into());
    }
    let point = plan.history.first(end)?.ok_or_else(none)?;
    let day = review::day_of(plan, &point)?.min(plan.today);
    Ok((point, day))
}

/// The plan as it was where a comparison starts. From another branch, that's where the two parted, as what that branch
/// did since isn't what happened on this one.
pub(crate) struct Start {
    pub there: Plan,
    pub day: Date,
    pub name: String,
}

impl Start {
    /// `end`: the commit that it's compared with, or None for what's checked out, which `plan` is.
    pub fn new(plan: &Plan, given: &str, end: Option<&Until>) -> Result<Start, ReviewError> {
        let tags = plan.config.text(Setting::Releases);
        let Some(mut point) = since::resolve(&*plan.history, given, tags, &plan.zone, End::Start)? else {
            // It's before there was anything, so it's compared with the beginning.
            let (point, day) = beginning(plan, given, end.map_or("HEAD", |e| &e.point))?;
            return Ok(Start {
                there: review::plan_at(plan, &point)?,
                name: day.to_string(),
                day,
            });
        };
        if let Some(base) = plan.history.merge_base(&point, end.map_or("HEAD", |e| &e.point))? {
            point = base;
        }
        Ok(Start {
            there: review::plan_at(plan, &point)?,
            day: day_of(plan, given, &point)?.min(plan.today),
            name: name_of(plan, given, End::Start)?,
        })
    }
}

/// An open milestone, and when it's done.
#[derive(Debug, Clone, Serialize)]
pub struct Milestone {
    pub id: ItemId,
    pub title: String,
    /// Its own, or that of what it's in.
    pub due: Option<Date>,
    pub done: Done,
    /// Whether it's overdue, or likely done only after it's due, or with no telling when, and due.
    pub is_late: bool,
    pub late_for: Vec<Handle>,
    pub handed_off: Vec<ItemId>,
    pub before: Option<Was>,
}

/// What was likely at the point that's compared with.
#[derive(Debug, Clone, Serialize)]
pub struct Was {
    /// None if it wasn't there.
    pub done: Option<Done>,
    /// In working hours; None unless there's a day at both ends.
    pub moved_hours: Option<f64>,
}

impl Was {
    /// What became of its date.
    pub fn effect(&self, now: &Done) -> Option<Effect> {
        let had = matches!(self.done.as_ref()?, Done::Likely { .. } | Done::Finished { .. });
        let has = matches!(now, Done::Likely { .. } | Done::Finished { .. });
        match (had, has) {
            (true, true) => self.moved_hours.map(Effect::MovedHours),
            (true, false) => Some(Effect::LostDate),
            (false, true) => Some(Effect::GainedDate),
            (false, false) => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Milestones {
    /// As it was given, and its day; None if nothing is compared.
    pub since: Option<String>,
    pub since_day: Option<Date>,
    /// In plan order.
    pub milestones: Vec<Milestone>,
}

/// When each open milestone is likely done, and with a point to compare with, when it was then. `here`: the plan that's
/// checked out, which every other is read against. `end`: the one to tell of, if it's another.
pub fn milestones(here: &Plan, end: Option<&Until>, since: Option<&str>) -> Result<Milestones, ReviewError> {
    let plan = end.map_or(here, |e| &e.plan);
    let start = since.map(|given| Start::new(here, given, end));
    let start = start.transpose()?;
    let then = start.as_ref().map(|s| Then::new(&s.there, plan, s.day));
    let made = schedule::build(plan, plan.config.workers());
    Ok(Milestones {
        milestones: each(plan, &made, then.as_ref(), &|i| i.is_open()),
        since: since.map(str::to_owned),
        since_day: start.as_ref().map(|s| s.day),
    })
}

/// The milestones that are `wanted`, in plan order, by a plan that's laid out already.
pub(crate) fn each(
    plan: &Plan,
    made: &Schedule,
    then: Option<&Then<'_>>,
    wanted: &dyn Fn(&Item) -> bool,
) -> Vec<Milestone> {
    let was_made = then.map(|t| (t, schedule::build(t.plan(), t.plan().config.workers())));
    let mut late_for = schedule::at_risk_for(plan, made);
    let from = then.map_or(plan.today, |t| t.day);
    let each = plan.in_order().filter(|i| i.is_milestone() && wanted(i));
    let each = each.map(|item| {
        let (done, end) = done_in(plan, made, &item.id, from, &plan.week);
        Milestone {
            id: item.id.clone(),
            title: item.title.clone(),
            due: plan.effective_due(item).map(|(due, _)| due),
            is_late: made.at_risk.contains(&item.row) || plan.is_overdue(item),
            late_for: late_for.remove(&item.row).into_iter().flatten().cloned().collect(),
            handed_off: handed_off(plan, item),
            before: was_made.as_ref().map(|(then, made)| {
                let is_there = then.plan().get(&item.id).is_some();
                let (was, start) = done_in(then.plan(), made, &item.id, from, &plan.week);
                Was {
                    done: is_there.then_some(was),
                    moved_hours: start.zip(end).map(|(a, b)| b - a),
                }
            }),
            done,
        }
    });
    each.collect()
}

/// What an item needs, or itself, that's handed off.
fn handed_off(plan: &Plan, item: &Item) -> Vec<ItemId> {
    let needed = plan.must_be_done(item);
    let handed = plan
        .in_order()
        .filter(|i| i.status == Status::HandedOff && needed.contains(&i.row));
    handed.map(|i| i.id.clone()).collect()
}

fn hours_until(day: Date, from: Date, week: &WorkWeek) -> f64 {
    week.days_until(week.first_day(from), week.first_day(day)) as f64 * week.day().0
}

/// What's said of an item that there's nothing left to do for, or that isn't there.
fn over(plan: &Plan, id: &ItemId, from: Date, week: &WorkWeek) -> Option<(Done, Option<f64>)> {
    let Some(item) = plan.get(id) else {
        return Some((Done::Unknown, None));
    };
    match item.status {
        Status::Done => {
            let day = item.finished;
            let hours = hours_until(day.unwrap_or(plan.today), from, week);
            Some((Done::Finished { day }, Some(hours)))
        }
        Status::Dropped => Some((Done::Dropped, None)),
        _ => None,
    }
}

/// When something is likely done; and with a point to compare with, when it was then, and what moved it since. `here`
/// and `end`, as for `milestones`; the item is of the plan that's told of.
pub fn forecast(here: &Plan, item: &Item, end: Option<&Until>, since: Option<&str>) -> Result<Forecast, ReviewError> {
    let plan = end.map_or(here, |e| &e.plan);
    let start = since.map(|given| Start::new(here, given, end));
    let start = start.transpose()?;
    Ok(Forecast {
        id: item.id.clone(),
        title: item.title.clone(),
        done: done(plan, &item.id, plan.today, &plan.week).0,
        late_for: {
            let made = schedule::build(plan, plan.config.workers());
            let whose = schedule::at_risk_for(plan, &made).remove(&item.row);
            whose.into_iter().flatten().cloned().collect()
        },
        handed_off: handed_off(plan, item),
        before: start.zip(since).map(|(start, given)| Before {
            since: given.to_owned(),
            ..Then::new(&start.there, plan, start.day).before(plan, &item.id)
        }),
    })
}

/// The day that a point in history stands for: the one it names, today for a branch, or its commit's.
fn day_of(plan: &Plan, given: &str, point: &str) -> Result<Date, ReviewError> {
    if let Some(day) = since::day_named(given, &plan.zone) {
        return Ok(day);
    }
    if !matches!(given, "last-release" | "previous-release") && plan.history.is_branch(given) {
        return Ok(plan.today);
    }
    review::day_of(plan, point)
}

/// A plan as it was, to compare one with that came of it.
pub(crate) struct Then<'t> {
    there: &'t Plan,
    was: Records,
    day: Date,
    then: Plan,
}

impl<'t> Then<'t> {
    /// `there`: the plan as it was, under the ids of that time. `day`: which it's laid out on.
    pub fn new(there: &'t Plan, now: &Plan, day: Date) -> Then<'t> {
        let was = renamed(there, now);
        Then {
            then: there.with_records(&was, day),
            there,
            was,
            day,
        }
    }

    /// It, under the ids that its items have now, on that day. It has none of their text.
    pub fn plan(&self) -> &Plan {
        &self.then
    }

    /// When an item was likely done then, and what moved that since.
    pub fn before(&self, plan: &Plan, id: &ItemId) -> Before {
        moved_by(self, plan, id)
    }
}

fn moved_by(Then { there, was, day, then }: &Then<'_>, plan: &Plan, id: &ItemId) -> Before {
    let (day, was, is) = (*day, was.clone(), plan.records());
    let mut out = Before {
        since: day.to_string(),
        day,
        done: None,
        moved_hours: None,
        causes: Vec::new(),
    };
    if then.get(id).is_none() {
        return out;
    }
    let mut concerns = needed(then, id);
    concerns.extend(needed(plan, id));

    let steps = steps(plan, &was, &is, &concerns);
    let others = others(there, plan);
    let who = Arc::new(there.who());
    // With the days gone by and nothing else, then with each step too, then with what else changed.
    let many = 1 + steps.len() + others.len();
    let reached = |records: &Records, who: &Arc<Who>| {
        let (is, at) = done(&there.with_others(records, who, plan.today), id, day, &plan.week);
        // What's in a loop halfway needn't be at the end: the next that can be told has what this did.
        (is != Done::Unknown).then_some(at.unwrap_or(f64::INFINITY))
    };
    // Each thread goes through some of the steps, on a copy of its own: one for each step would be the whole plan again
    // for every change that was made.
    let some = many.div_ceil(rayon::current_num_threads().max(1));
    let from: Vec<usize> = (0..many).step_by(some).collect();
    let each: Vec<Option<f64>> = from
        .into_par_iter()
        .flat_map_iter(|from| {
            let mut on_the_way = was.clone();
            let before = from.saturating_sub(1).min(steps.len());
            steps.iter().take(before).for_each(|step| step.take(&mut on_the_way));
            let one = |n: usize| {
                let step = n.checked_sub(1).and_then(|n| steps.get(n));
                step.into_iter().for_each(|step| step.take(&mut on_the_way));
                let other = n.checked_sub(1 + steps.len()).and_then(|n| others.get(n));
                reached(&on_the_way, other.map_or(&who, |o| &o.now))
            };
            (from..many.min(from + some)).map(one).collect::<Vec<_>>()
        })
        .collect();

    let (first, start) = done(then, id, day, &plan.week);
    let (last, end) = done(plan, id, day, &plan.week);
    out.done = Some(first.clone());
    out.moved_hours = start.zip(end).map(|(a, b)| b - a);

    let mut told: Vec<(Option<&Step>, String)> = Vec::new();
    let passed = usize::try_from(days_between(day, plan.today)).unwrap_or_default();
    told.push((None, format!("{} went by", text::count(passed, "day"))));
    told.extend(steps.iter().map(|s| (Some(s), s.change.clone())));
    told.extend(others.iter().map(|o| (None, o.change.clone())));
    told.push((None, THE_REST.to_owned()));
    let known = |is: &Done, at: Option<f64>| (*is != Done::Unknown).then_some(at.unwrap_or(f64::INFINITY));
    let mut at = known(&first, start);
    let ends = each.into_iter().chain([known(&last, end)]);
    for (n, ((step, mut change), next)) in told.into_iter().zip(ends).enumerate() {
        let effect = at.zip(next).and_then(|(a, b)| effect(a, b));
        let other = n.checked_sub(steps.len() + 1).and_then(|n| others.get(n));
        let is_less = other.is_some_and(|o| o.is_less);
        if is_less && matches!(effect, Some(Effect::MovedHours(by)) if by < 0.0) {
            change.push_str("; work was shared out differently");
        }
        at = next.or(at);
        let item = step.map(|s| &s.of);
        if item.is_some() || effect.is_some() {
            out.causes.push(Cause {
                item: item.map(|r| r.id.clone()),
                title: item.map(|r| r.title.clone()),
                change,
                nameless: match step {
                    Some(step) => (step.turn == Turn::People).then_some("given to someone else"),
                    None => other
                        .filter(|o| o.is_someones)
                        .map(|_| "the days that people work changed"),
                },
                effect,
                is_wait: step.is_some_and(|s| matches!(s.turn, Turn::Wait | Turn::WaitEnded)),
                is_time: n == 0,
                is_finish: step.is_some_and(|s| {
                    s.turn == Turn::Status && s.now.as_ref().is_some_and(|r| r.status == Status::Done)
                }),
            });
        }
    }
    out.causes.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
    out
}

/// What everything together is called that an item doesn't need.
pub(crate) const THE_REST: &str = "the rest of the plan";

/// Less than this is only what adding tenths leaves over.
const DUST: f64 = 1e-6;

fn effect(was: f64, is: f64) -> Option<Effect> {
    match (was.is_finite(), is.is_finite()) {
        (true, true) => Some(is - was).filter(|by| by.abs() > DUST).map(Effect::MovedHours),
        (true, false) => Some(Effect::LostDate),
        (false, true) => Some(Effect::GainedDate),
        (false, false) => None,
    }
}

fn weight(cause: &Cause) -> f64 {
    match cause.effect {
        Some(Effect::MovedHours(by)) => by.abs(),
        Some(Effect::LostDate | Effect::GainedDate) => f64::INFINITY,
        None => 0.0,
    }
}

/// A plan's items as they were, under the ids and the file names that they have now.
fn renamed(there: &Plan, here: &Plan) -> Records {
    let (was, is) = (there.records(), here.records());
    let mut ids = Names::new(&here.ids, is.keys().map(String::as_str)).followed(was.keys().map(String::as_str));
    let places = |records: &Records| records.keys().map(|n| (n.clone(), String::new())).collect();
    ids.extend(since::lowered(&here.ids, &places(&was), &places(&is)));
    ids.retain(|a, b| a != b);
    if ids.is_empty() {
        return was;
    }
    let now = |id: &ItemId| ids.get(id).unwrap_or(id).clone();
    let one = |(name, record): (String, Arc<Record>)| {
        let mut record = Record::clone(&record);
        record.id = now(&record.id);
        record.parent = record.parent.as_ref().map(now);
        record.requires = record.requires.iter().map(now).collect();
        let name = here.get(&record.id).map_or(name, |i| i.name().to_owned());
        (name, Arc::new(record))
    };
    was.into_iter().map(one).collect()
}

/// All that has to do with when an item is done: what's under it, what they need, and what holds any of it.
fn needed(plan: &Plan, id: &ItemId) -> HashSet<ItemId> {
    let Some(item) = plan.get(id) else {
        return HashSet::new();
    };
    let must: Vec<&Item> = plan.must_be_done(item).into_iter().filter_map(|r| plan.at(r)).collect();
    let holding = must.iter().flat_map(|i| plan.holds_above(i)).map(|w| w.on);
    must.iter().copied().chain(holding).map(|i| i.id.clone()).collect()
}

/// A change to who there is, or to the settings.
struct Other {
    now: Arc<Who>,
    change: String,
    /// Whether there's only less time for the work than there was.
    is_less: bool,
    /// Whether it's about when one person works.
    is_someones: bool,
}

/// Each person whose days changed, then the teams, then the settings.
fn others(there: &Plan, here: &Plan) -> Vec<Other> {
    let mut now = there.who();
    let mut out = Vec::new();
    let nobody = Person::default();
    for person in here.people.iter().flat_map(|p| p.iter()) {
        let was = there.people.as_ref().and_then(|p| p.get(&person.handle));
        if let Some((change, is_less)) = days_changed(here, was.unwrap_or(&nobody), person) {
            now.people = Some(now.people.unwrap_or_default().with(person.clone()));
            out.push(Other {
                now: Arc::new(now.clone()),
                change,
                is_less,
                is_someones: true,
            });
        }
    }
    let mut then = |now: &Who, change: String| {
        out.push(Other {
            now: Arc::new(now.clone()),
            change,
            is_less: false,
            is_someones: false,
        });
    };
    now.people.clone_from(&here.people);
    if now.teams != here.teams {
        now.teams.clone_from(&here.teams);
        then(&now, "who is in which team".to_owned());
    }
    let differs = |s: &&Setting| there.config.value(**s) != here.config.value(**s);
    let settings: Vec<&str> = Setting::ALL.iter().filter(differs).map(|s| s.name()).collect();
    // With another prefix, every item is another.
    if !settings.is_empty() && there.config.id_prefix() == here.config.id_prefix() {
        now.config.clone_from(&here.config);
        then(&now, format!("settings: {}", settings.join(", ")));
    }
    out
}

/// What changed of when someone works, from today on, and whether it's only less than it was.
fn days_changed(plan: &Plan, was: &Person, is: &Person) -> Option<(String, bool)> {
    let who = &is.handle;
    let differ = |a: &Person, b: &Person| {
        let new = a.away.iter().filter(|d| d.last >= plan.today && !b.away.contains(d));
        text::join(new, ", ")
    };
    let (more, fewer) = (differ(is, was), differ(was, is));
    let mut said = Vec::new();
    if !more.is_empty() {
        said.push(format!("{who} is away {more}"));
    }
    if !fewer.is_empty() {
        said.push(format!("{who} is no longer away {fewer}"));
    }
    if was.work != is.work {
        said.push(if is.work == Work::default() {
            format!("{who} works the project's days")
        } else {
            format!("{who} works {}", is.work)
        });
    }
    let mut goes = false;
    if was.left != is.left {
        said.push(match is.left {
            None => format!("{who} is no longer leaving"),
            Some(last) => {
                goes = was.left.is_none_or(|before| last < before);
                let leaves = if is.is_gone(plan.today) { "left" } else { "leaves" };
                let has_some = plan
                    .items()
                    .any(|i| i.is_open() && i.assignees.iter().any(|h| h.as_str() == who));
                let then = if goes && has_some {
                    "; their open work goes to others"
                } else {
                    ""
                };
                format!("{who} {leaves} after {last}{then}")
            }
        });
    }
    let is_less = fewer.is_empty() && was.work == is.work && (goes || was.left == is.left);
    (!said.is_empty()).then(|| (said.join("; "), is_less))
}

/// One change to one item: its record from here on, or none if it's gone.
struct Step {
    /// When it's its turn.
    turn: Turn,
    name: String,
    of: Arc<Record>,
    now: Option<Arc<Record>>,
    change: String,
}

impl Step {
    /// Make the change to these.
    fn take(&self, records: &mut Records) {
        match &self.now {
            Some(record) => drop(records.insert(self.name.clone(), Arc::clone(record))),
            None => drop(records.remove(&self.name)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    WaitEnded,
    Gone,
    Status,
    Estimate,
    Requires,
    Parent,
    People,
    Impact,
    Added,
    Wait,
}

/// Each change to what an item needs, in turn. An item has several if several of its fields changed.
fn steps(plan: &Plan, was: &Records, is: &Records, concerns: &HashSet<ItemId>) -> Vec<Step> {
    let names: BTreeSet<&String> = was.keys().chain(is.keys()).collect();
    let mut out: Vec<Step> = Vec::new();
    for name in names {
        let of = match (is.get(name), was.get(name)) {
            (Some(record), _) | (None, Some(record)) if concerns.contains(&record.id) => record,
            _ => continue,
        };
        let mut push = |turn: Turn, now: Option<&Record>, change: String| {
            out.push(Step {
                turn,
                name: name.clone(),
                of: Arc::clone(of),
                now: now.map(|r| Arc::new(r.clone())),
                change,
            });
        };
        match (was.get(name), is.get(name)) {
            (Some(was), Some(is)) => changes(plan, was, is, &mut push),
            (None, Some(is)) => {
                let bare = Record {
                    waits: Vec::new(),
                    ..Record::clone(is)
                };
                let size = is.estimate.as_ref().map(|e| format!(", {}", e.raw_total));
                let size = size.unwrap_or_else(|| if is.is_open() { ", not estimated" } else { "" }.to_owned());
                let finished = match is.status {
                    Status::Done => " and finished",
                    Status::Dropped => " and dropped",
                    _ => "",
                };
                push(Turn::Added, Some(&bare), format!("added{finished}{size}"));
                waits_added(plan, &bare, is, &mut push);
            }
            (Some(was), None) => {
                let is_archived = plan.archived().contains_key(&was.id);
                let change = match (is_archived, was.is_open()) {
                    (true, true) => "over, and archived",
                    (true, false) => "archived",
                    (false, _) => "removed",
                };
                push(Turn::Gone, None, change.to_owned());
            }
            (None, None) => {}
        }
    }
    out.sort_by_key(|s| s.turn); // and by name, of those with the same turn
    out
}

/// What waits a record gained, or that another day is given for.
fn waits_added(plan: &Plan, was: &Record, is: &Record, push: &mut impl FnMut(Turn, Option<&Record>, String)) {
    let had = |wait: &Wait| was.waits.iter().find(|w| waits::key(w) == waits::key(wait));
    let new = is.waits.iter().filter_map(|w| match had(w) {
        None => Some(format!("waits for {}", plan.said(w))),
        Some(old) if old != w => Some(format!("{}, now {}", plan.said(old), plan.said(w))),
        Some(_) => None,
    });
    let new = text::join(new, ", ");
    if !new.is_empty() {
        push(Turn::Wait, Some(is), new);
    }
}

fn changes(plan: &Plan, was: &Record, is: &Record, push: &mut impl FnMut(Turn, Option<&Record>, String)) {
    let mut at = was.clone();
    let keys: HashSet<String> = is.waits.iter().map(waits::key).collect();
    let (kept, ended): (Vec<Wait>, Vec<Wait>) = was.waits.iter().cloned().partition(|w| keys.contains(&waits::key(w)));
    if !ended.is_empty() {
        at.waits = kept;
        let ended = text::join(ended.iter().map(|w| plan.said(w)), ", ");
        push(Turn::WaitEnded, Some(&at), format!("no longer waits for {ended}"));
    }
    if was.status != is.status {
        (at.status, at.started, at.finished) = (is.status, is.started, is.finished);
        push(Turn::Status, Some(&at), format!("{} → {}", was.status, is.status));
    }
    if was.estimate != is.estimate {
        at.estimate.clone_from(&is.estimate);
        // What's left goes to nothing with the work, and that's told of already.
        let of = |e: &Option<Estimate>| e.as_ref().map_or_else(|| "none".to_owned(), said);
        push(
            Turn::Estimate,
            Some(&at),
            format!("estimate {} → {}", of(&was.estimate), of(&is.estimate)),
        );
    }
    if was.requires != is.requires {
        at.requires.clone_from(&is.requires);
        let more = is.requires.iter().filter(|r| !was.requires.contains(r));
        let less = was.requires.iter().filter(|r| !is.requires.contains(r));
        let more = more.map(|r| format!("requires {r}"));
        let said = text::join(more.chain(less.map(|r| format!("no longer requires {r}"))), ", ");
        push(Turn::Requires, Some(&at), said);
    }
    if was.parent != is.parent || was.kind != is.kind {
        (at.parent, at.kind) = (is.parent.clone(), is.kind);
        let said = match &is.parent {
            _ if was.parent == is.parent => format!("now a {}", is.kind),
            Some(to) => format!("moved to {to}"),
            None => "moved to the top".to_owned(),
        };
        push(Turn::Parent, Some(&at), said);
    }
    if was.assignees != is.assignees || was.owner != is.owner && is.is_decision() {
        at.assignees.clone_from(&is.assignees);
        at.owner.clone_from(&is.owner);
        let who = if is.assignees.is_empty() {
            is.owner.as_slice()
        } else {
            &is.assignees
        };
        let who = text::join(who.iter().map(|h| format!("@{h}")), " ");
        let who = if who.is_empty() { "nobody" } else { &who };
        push(Turn::People, Some(&at), format!("now with {who}"));
    }
    if was.impact != is.impact {
        at.impact = is.impact;
        let of = |i: Option<crate::format::item::Impact>| i.map_or_else(|| "none".to_owned(), |i| i.to_string());
        push(
            Turn::Impact,
            Some(&at),
            format!("impact {} → {}", of(was.impact), of(is.impact)),
        );
    }
    waits_added(plan, was, is, push);
}

/// `3d`, or `1d left of 3d`.
fn said(estimate: &Estimate) -> String {
    match &estimate.raw_remaining {
        Some(left) => format!("{left} left of {}", estimate.raw_total),
        None => estimate.raw_total.clone(),
    }
}

/// An effect in words: `3d later`.
pub fn effect_words(plan: &Plan, effect: Effect) -> String {
    match effect {
        Effect::MovedHours(by) => {
            let way = if by > 0.0 { "later" } else { "sooner" };
            format!("{} {way}", plan.week.show(Hours(by.abs())))
        }
        Effect::LostDate => "no date".to_owned(),
        Effect::GainedDate => "a date".to_owned(),
    }
}
