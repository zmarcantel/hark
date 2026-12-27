//! What happened while someone was away.
//!
//! It compares main as it was when they left with main as it was last fetched, not the checkout, which is as old as
//! their time away. What came and went in between isn't told. When they left is worked out from their commits and the
//! days they said they'd be away, unless it's given.
//!
//! It's for them and their teams. Other teams' work is there only where theirs waits for it, or did. For one milestone,
//! it's all that's under that and all that it needs, whoever has it.

use std::collections::{BTreeSet, HashSet};

use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Serialize;
use thiserror::Error;

use crate::{
    config::Setting,
    format::item::{ItemId, Role},
    format::parse,
    format::units::{WorkWeek, days_after, days_between},
    history::forecast::{Before, Cause, Effect, Then},
    history::gitlog,
    history::review::{self, ReviewError},
    history::since::{self, Changed, Happened, SinceError},
    people::{self, Days, Person},
    plan::schedule::{self, Schedule},
    plan::{Item, Plan},
    text,
};

/// How many working days in a row make a break.
const BREAK: usize = 3;

/// How many days after a fetch it's said how old that is.
const OLD_FETCH: i64 = 1;

/// No plan goes back further than this many days.
const FAR: i64 = 36_500;

#[derive(Debug, Error)]
pub enum CatchupError {
    #[error(transparent)]
    Review(#[from] ReviewError),
    #[error(
        "no break of three working days or more in {0} commits or days away: say from when, as in `hark catchup --since 2026-12-11`"
    )]
    NoBreak(String),
    #[error(
        "can't tell who you are, so not when you left: {0}. Say from when, as in `hark catchup --since 2026-12-11`"
    )]
    Nobody(String),
    #[error(
        "there's no main branch to read yet. It's named in .plan/config.yml, as main in branches, if hark can't tell"
    )]
    NoMain,
    #[error("{main} has nothing from before {day}")]
    Nothing { main: String, day: Date },
}

impl From<SinceError> for CatchupError {
    fn from(why: SinceError) -> Self {
        CatchupError::Review(why.into())
    }
}

impl From<super::HistoryError> for CatchupError {
    fn from(why: super::HistoryError) -> Self {
        SinceError::from(why).into()
    }
}

type Result<T> = std::result::Result<T, CatchupError>;

/// So many days, or so many commits of whoever was away: whichever goes back further, as someone who shelved a project
/// may have done nothing for months.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Last {
    pub days: usize,
    pub commits: usize,
}

/// What to tell of.
#[derive(Debug, Default)]
pub struct Asked<'a> {
    pub since: Option<&'a str>,
    /// How far back to go when there's no break to start from, or nothing has changed since it. None to say so instead.
    pub or_last: Option<Last>,
    /// Whoever was away; or why that can't be told.
    pub who: Option<&'a str>,
    pub unknown: Option<String>,
    /// Whether there's nobody else, so that whoever commits here is who was away.
    pub alone: bool,
    /// Whose work it's about, besides theirs. None for everyone's.
    pub teams: Option<Vec<String>>,
    pub milestone: Option<&'a ItemId>,
    /// Of how many items that moved to say why: it takes a while for each.
    pub explain: usize,
}

// -- since when -----------------------------------------------------------------------------------

/// Time that someone was away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Break {
    from: Timestamp,
    /// Their first day back, or today.
    back: Date,
    /// By the days they gave, and not by when they committed.
    is_given: bool,
}

/// The latest time that someone was away for three of their working days or more. `commits`: when each of theirs was
/// made, the newest first. What they gave as days away counts before a gap between commits at the same time, as they
/// may commit seldom, or once while they're away.
fn latest_break(
    commits: &[Timestamp],
    away: &[Days],
    is_worked: &dyn Fn(Date) -> bool,
    zone: &TimeZone,
    today: Date,
) -> Option<Break> {
    let is_long = |after: Date, before: Date| {
        let days = (1..days_between(after, before)).map(|n| days_after(after, n));
        days.filter(|d| is_worked(*d)).nth(BREAK - 1).is_some()
    };
    let day = |time: Timestamp| gitlog::date_of(time, zone);
    let ends = std::iter::once(today).chain(commits.iter().map(|c| day(*c)));
    let gap = commits
        .iter()
        .zip(ends)
        .find(|(from, back)| is_long(day(**from), *back))
        .map(|(from, back)| Break {
            from: *from,
            back,
            is_given: false,
        });

    // Days that only days off are between are one time away.
    let mut days: Vec<Days> = away.iter().copied().filter(|d| d.first <= today).collect();
    days.sort_by_key(|d| d.first);
    let mut runs: Vec<Days> = Vec::new();
    for next in days {
        match runs.last_mut() {
            Some(last) if !(1..days_between(last.last, next.first)).any(|n| is_worked(days_after(last.last, n))) => {
                last.last = last.last.max(next.last);
            }
            _ => runs.push(next),
        }
    }
    let given = runs
        .into_iter()
        .rfind(|d| is_long(days_after(d.first, -1), days_after(d.last, 1)))
        .map(|d| Break {
            from: gitlog::start_of(d.first, zone),
            back: days_after(d.last, 1).min(today),
            is_given: true,
        });
    match (gap, given) {
        (Some(gap), Some(given)) if day(gap.from) >= given.back => Some(gap),
        (gap, given) => given.or(gap),
    }
}

/// Where it starts, and how that came about.
#[derive(Debug, Clone, Serialize)]
pub struct Start {
    pub day: Date,
    /// `December 11, your last commit before a 9-day break`
    pub words: String,
    /// The last commit that main had then.
    pub commit: String,
}

/// Main as it was last fetched.
#[derive(Debug, Clone, Serialize)]
pub struct Until {
    pub name: String,
    pub commit: String,
    /// None for a branch that's only here, or if that can't be told.
    pub fetched: Option<Date>,
    /// How many days ago that was, if it was long enough ago to fetch again.
    pub days_old: Option<i64>,
}

/// Whoever was away, and when they made each commit, the newest first.
struct Away<'p> {
    person: Option<&'p Person>,
    commits: Vec<Timestamp>,
    /// Their handle, if it isn't who asks.
    other: Option<String>,
}

impl Away<'_> {
    fn whose(&self) -> String {
        self.other
            .as_ref()
            .map_or_else(|| "your".to_owned(), |who| format!("{who}'s"))
    }
}

fn who_was_away<'p>(plan: &'p Plan, asked: &Asked<'_>) -> Result<Away<'p>> {
    let mine = plan.history.me().email.filter(|_| asked.alone);
    let (who, emails) = match (asked.who, mine) {
        (Some(who), _) => (who, Vec::new()),
        (None, Some(mine)) => ("you", vec![mine]),
        (None, None) => return Err(CatchupError::Nobody(asked.unknown.clone().unwrap_or_default())),
    };
    let person = plan.people.as_ref().and_then(|p| p.get(who));
    let is_me = asked.who.is_none() || plan.me().is_ok_and(|me| me.as_str() == who);
    Ok(Away {
        person,
        commits: plan
            .history
            .times_of(&person.map(|p| p.emails.clone()).unwrap_or(emails)),
        other: (!is_me).then(|| who.to_owned()),
    })
}

/// `last commit`, `last 20 commits`
fn counted(many: usize, noun: &str) -> String {
    match many {
        1 => format!("last {noun}"),
        _ => format!("last {many} {noun}s"),
    }
}

/// So far back, and `why` it's from there.
fn lately(plan: &Plan, main: &super::MainLine, last: Last, away: &Away<'_>, why: &str) -> Result<Start> {
    let days = i64::try_from(last.days).unwrap_or(i64::MAX).min(FAR);
    let by_days = gitlog::start_of(days_after(plan.today, -days), &plan.zone);
    let commits: Vec<Timestamp> = away.commits.iter().take(last.commits).copied().collect();
    let (from, how) = match commits.last() {
        Some(first) if *first < by_days => {
            // From before it, so that what it did is told of too.
            let before = Timestamp::from_second(first.as_second() - 1).unwrap_or(*first);
            (before, format!("{} {}", away.whose(), counted(commits.len(), "commit")))
        }
        _ => (by_days, format!("the {}", counted(last.days, "day"))),
    };
    let words = format!("{}, {how}", long(gitlog::date_of(from, &plan.zone), plan.today));
    let mut start = started(plan, main, from, words)?;
    start.words = format!("{}: {why}", start.words);
    Ok(start)
}

fn began(plan: &Plan, asked: &Asked<'_>, main: &super::MainLine) -> Result<Start> {
    let (from, words) = if let Some(given) = asked.since {
        match since::time_named(given, &plan.zone) {
            Some(time) => (time, given.to_owned()),
            None => {
                let tags = plan.config.text(Setting::Releases);
                let point = since::resolve(&*plan.history, given, tags, &plan.zone, since::End::Start)?;
                let (day, commit) = match point {
                    Some(commit) => (review::day_of(plan, &commit)?, commit),
                    None => super::forecast::beginning(plan, given, &main.last).map(|(commit, day)| (day, commit))?,
                };
                return Ok(Start {
                    day,
                    words: format!("{given} ({day})"),
                    commit,
                });
            }
        }
    } else {
        let away = who_was_away(plan, asked)?;
        let days = away.person.map(|p| p.away.as_slice()).unwrap_or_default();
        let is_worked = |day| works_on(away.person, &plan.week, day);
        let found = latest_break(&away.commits, days, &is_worked, &plan.zone, plan.today);
        let whose = away.whose();
        let found = found.ok_or_else(|| CatchupError::NoBreak(whose.clone()))?;
        let day = gitlog::date_of(found.from, &plan.zone);
        let words = if found.is_given {
            let days = days_between(day, found.back);
            format!("{}, the first of {whose} {days} days away", long(day, plan.today))
        } else {
            let days = days_between(day, found.back) - 1;
            format!(
                "{}, {whose} last commit before a {days}-day break",
                long(day, plan.today)
            )
        };
        (found.from, words)
    };
    started(plan, main, from, words)
}

/// What main had at a time, or else its first commit.
fn started(plan: &Plan, main: &super::MainLine, from: Timestamp, words: String) -> Result<Start> {
    let day = gitlog::date_of(from, &plan.zone);
    if let Some(commit) = plan.history.held_before(&main.name, &main.last, from)? {
        return Ok(Start { day, words, commit });
    }
    let first = super::forecast::beginning(plan, &words, &main.last);
    let (commit, day) = first.map_err(|_| CatchupError::Nothing {
        main: main.name.clone(),
        day,
    })?;
    let words = format!("the first commit, on {}", long(day, plan.today));
    Ok(Start { day, words, commit })
}

/// `December 11`, with the year if it isn't this one.
fn long(day: Date, today: Date) -> String {
    let form = if day.year() == today.year() {
        "%B %-d"
    } else {
        "%B %-d, %Y"
    };
    day.strftime(form).to_string()
}

fn works_on(person: Option<&Person>, week: &WorkWeek, day: Date) -> bool {
    match person.and_then(|p| p.work.days) {
        Some(days) => {
            let n = usize::try_from(day.weekday().to_monday_zero_offset()).unwrap_or_default();
            days.get(n).copied().unwrap_or_default()
        }
        None => week.is_worked(day),
    }
}

// -- what happened --------------------------------------------------------------------------------

/// Something of theirs that changed, or that mentions them now and didn't.
#[derive(Debug, Clone, Serialize)]
pub struct Yours {
    #[serde(flatten)]
    pub change: Changed,
    /// Each new line that mentions them.
    pub mentions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Finished {
    #[serde(flatten)]
    pub change: Changed,
    /// Open work of theirs or their teams' that required it.
    pub was_holding: Vec<ItemId>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Decided {
    pub id: ItemId,
    pub title: String,
    /// What it came to: the first paragraph of its `## Outcome`.
    pub outcome: String,
    pub credits: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stopped {
    pub id: ItemId,
    pub title: String,
    /// What each is, in words: an item, or something outside the plan.
    pub waits_for: Vec<String>,
}

/// A due date that's another.
#[derive(Debug, Clone, Serialize)]
pub struct Redated {
    pub id: ItemId,
    pub title: String,
    pub was: Option<String>,
    pub now: Option<String>,
}

/// Something with a date to meet, or a milestone, that's likely done on another day.
#[derive(Debug, Clone, Serialize)]
pub struct Moved {
    pub id: ItemId,
    pub title: String,
    pub due: Option<Date>,
    /// None if there was none, or is none.
    pub was: Option<Date>,
    pub likely: Option<Date>,
    pub at_risk: bool,
    pub newly_at_risk: bool,
    /// None if it wasn't worked out: `hark forecast` does.
    pub why: Option<Before>,
}

impl Moved {
    /// By how many days; losing its date is the most.
    fn weight(&self) -> i64 {
        match (self.was, self.likely) {
            (Some(was), Some(now)) => days_between(was, now),
            (Some(_), None) => i64::MAX,
            _ => 0,
        }
    }

    /// What to say of why: what did the most, and every wait that was added, changed, or ended.
    pub fn told(&self, most: usize) -> Vec<&Cause> {
        let causes = self.why.iter().flat_map(|w| &w.causes);
        let mut left = most;
        let told = causes.filter(|c| {
            let is_in = c.effect.is_some() && left > 0;
            left -= usize::from(is_in);
            is_in || c.is_wait
        });
        told.collect()
    }

    /// By how much altogether, if that can be said.
    pub fn by(&self) -> Option<Effect> {
        match (self.was, self.likely) {
            (Some(_), None) => Some(Effect::LostDate),
            (None, Some(_)) => Some(Effect::GainedDate),
            _ => self.why.as_ref()?.moved_hours.map(Effect::MovedHours),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Catchup {
    pub since: Start,
    pub until: Until,
    #[serde(rename = "for")]
    pub who: Option<String>,
    pub teams: Option<Vec<String>>,
    pub milestone: Option<ItemId>,
    pub yours: Vec<Yours>,
    /// Milestones first. None that's in `yours`, nor decisions.
    pub finished: Vec<Finished>,
    pub decisions: Vec<Decided>,
    /// It could go on when they left, and can't now.
    pub blocked: Vec<Stopped>,
    pub due_changed: Vec<Redated>,
    /// What's newly at risk first, then what moved the most.
    pub moved: Vec<Moved>,
    pub added: Vec<Changed>,
    pub dropped: Vec<Changed>,
}

impl Catchup {
    /// Whether nothing changed that it's about.
    pub fn is_empty(&self) -> bool {
        self.yours.is_empty()
            && self.finished.is_empty()
            && self.decisions.is_empty()
            && self.blocked.is_empty()
            && self.due_changed.is_empty()
            && self.moved.is_empty()
            && self.added.is_empty()
            && self.dropped.is_empty()
    }

    /// No more than so many of each.
    pub fn cut_to(&mut self, most: usize) {
        self.yours.truncate(most);
        self.finished.truncate(most);
        self.decisions.truncate(most);
        self.blocked.truncate(most);
        self.due_changed.truncate(most);
        self.moved.truncate(most);
        self.added.truncate(most);
        self.dropped.truncate(most);
    }
}

/// Whose work it's about, in a plan at some point.
struct Scope<'a> {
    who: Option<&'a str>,
    teams: Option<&'a [String]>,
    milestone: Option<&'a ItemId>,
}

impl Scope<'_> {
    fn is_theirs(&self, item: &Item) -> bool {
        let is = |who| item.has_role(who, Role::Assignee) || item.has_role(who, Role::Owner);
        self.who.is_some_and(is)
    }

    /// What it's about.
    fn of(&self, plan: &Plan) -> HashSet<ItemId> {
        if let Some(milestone) = self.milestone {
            let Some(top) = plan.get(milestone) else {
                return HashSet::new();
            };
            let under = plan.descendants(top).into_iter().filter_map(|r| plan.at(r));
            return under.chain([top]).map(|i| i.id.clone()).collect();
        }
        let is_in = |item: &Item| match self.teams {
            None => true,
            Some(names) => self.is_theirs(item) || plan.teams_of(item).teams.iter().any(|t| names.contains(&t.name)),
        };
        plan.items().filter(|i| is_in(i)).map(|i| i.id.clone()).collect()
    }
}

/// All that has to be done before the open ones of these are, whoever has it, with them.
fn with_needed(plan: &Plan, of: &HashSet<ItemId>) -> HashSet<ItemId> {
    let mut todo: Vec<&Item> = of.iter().filter_map(|id| plan.get(id)).collect();
    let mut out = HashSet::new();
    while let Some(next) = todo.pop() {
        if !out.insert(next.row) || !next.is_open() {
            continue;
        }
        todo.extend(plan.requires(next));
        if !next.is_decision() {
            todo.extend(plan.descendants(next).into_iter().filter_map(|r| plan.at(r)));
        }
    }
    let ids = out.into_iter().filter_map(|r| plan.at(r)).map(|i| i.id.clone());
    ids.chain(of.iter().cloned()).collect()
}

/// The lines of one text that mention someone and aren't in the other.
fn new_mentions(who: &str, was: &str, is: &str) -> Vec<String> {
    let had: BTreeSet<&str> = was.lines().map(str::trim).collect();
    let new = is.lines().map(str::trim).filter(|l| !had.contains(l));
    let new = new.filter(|l| people::mentions(l).contains(who));
    new.map(str::to_owned).collect()
}

/// The first paragraph under a heading.
fn paragraph(body: &str, heading: &str) -> String {
    let section = parse::section_of(body, heading).unwrap_or_default();
    let lines = section.lines().map(str::trim).skip_while(|l| l.is_empty());
    text::join(lines.take_while(|l| !l.is_empty()), " ")
}

pub fn catchup(plan: &Plan, asked: &Asked<'_>) -> Result<Catchup> {
    plan.history.resolve("HEAD")?; // with no history, that's what to say
    let main = plan.history.main_line(plan.known()).ok_or(CatchupError::NoMain)?;
    let found = began(plan, asked, &main).and_then(|since| since_then(plan, asked, &main, since));
    let Some(last) = asked.or_last.filter(|_| asked.since.is_none()) else {
        return found;
    };
    let why = match &found {
        Err(CatchupError::NoBreak(_)) => "no break of three working days or more to start from".to_owned(),
        Ok(told) if told.is_empty() => format!("nothing has changed since {}", told.since.words),
        _ => return found,
    };
    let away = who_was_away(plan, asked)?;
    let lately = since_then(plan, asked, &main, lately(plan, &main, last, &away, &why)?)?;
    match found {
        // Nor lately: then it's their break that's worth telling of.
        Ok(told) if lately.is_empty() => Ok(told),
        _ => Ok(lately),
    }
}

fn since_then(plan: &Plan, asked: &Asked<'_>, main: &super::MainLine, since: Start) -> Result<Catchup> {
    let fetched = plan.history.fetched(&main.name);
    let fetched = fetched.map(|time| gitlog::date_of(time, &plan.zone));
    let days_old = fetched.map(|day| days_between(day, plan.today));
    let until = Until {
        days_old: days_old.filter(|days| *days > OLD_FETCH),
        fetched,
        name: main.name.clone(),
        commit: main.last.clone(),
    };

    // Each from the plan here: a point is read by what's different from the files that are here.
    let now = review::plan_at(plan, &main.last)?;
    let there = review::plan_at(plan, &since.commit)?;
    let day = since.day.min(plan.today);
    let then = Then::new(&there, &now, day);
    let was = then.plan();
    let mut report = since::every_change(&now, &since.commit, &main.last)?;

    let scope = Scope {
        who: asked.who,
        teams: asked.teams.as_deref(),
        milestone: asked.milestone,
    };
    if let Some(id) = asked.milestone.filter(|id| now.get(id).is_none()) {
        return Err(ReviewError::NoSuch(format!("{id} on {}", main.name)).into());
    }
    let mut about = scope.of(&now);
    about.extend(scope.of(was));
    let mut relevant = with_needed(&now, &about);
    relevant.extend(with_needed(was, &about));

    // Theirs.
    let mut yours: Vec<Yours> = Vec::new();
    if let Some(who) = asked.who {
        for change in &report.changes {
            if asked.milestone.is_some() && !relevant.contains(&change.id) {
                continue;
            }
            let (old, new) = (was.get(&change.id), now.get(&change.id));
            let mentions = match new {
                Some(new) if !change.sections.is_empty() => {
                    let before = there.get(&change.id).map(|i| there.body(i)).unwrap_or_default();
                    new_mentions(who, &before, &now.body(new))
                }
                _ => Vec::new(),
            };
            let is_theirs = old.into_iter().chain(new).any(|i| scope.is_theirs(i));
            // Only named in a commit, it's as it was.
            let is_changed = change.change != Happened::WorkedOn || !change.sections.is_empty();
            if is_theirs && is_changed || !mentions.is_empty() {
                yours.push(Yours {
                    change: change.clone(),
                    mentions,
                });
            }
        }
    }
    let told: HashSet<&ItemId> = yours.iter().map(|y| &y.change.id).collect();
    report.changes.retain(|c| relevant.contains(&c.id));
    let is_decision = |c: &Changed| c.kind == "decision";
    let of = |happened: &[Happened]| {
        let changes = report.changes.iter().filter(|c| happened.contains(&c.change));
        let changes = changes.filter(|c| !told.contains(&c.id));
        changes.cloned().collect::<Vec<Changed>>()
    };

    let mut finished = of(&[Happened::Finished]);
    finished.retain(|c| !is_decision(c));
    finished.sort_by_key(|c| c.kind != "milestone");
    let was_holding = |id: &ItemId| {
        let held = about.iter().filter_map(|a| was.get(a)).filter(|i| i.is_open());
        let held = held.filter(|i| i.requires.contains(id));
        let held: BTreeSet<ItemId> = held.map(|i| i.id.clone()).collect();
        held.into_iter().collect::<Vec<ItemId>>()
    };
    let finished = finished.into_iter().map(|change| Finished {
        was_holding: was_holding(&change.id),
        change,
    });

    let decided = report.changes.iter();
    let decided = decided.filter(|c| c.change == Happened::Finished && is_decision(c));
    let decided = decided.map(|c| Decided {
        id: c.id.clone(),
        title: c.title.clone(),
        outcome: now
            .get(&c.id)
            .map(|i| paragraph(&now.body(i), "Outcome"))
            .unwrap_or_default(),
        credits: c.credits.clone(),
    });

    let blocked = now
        .in_order()
        .filter(|i| about.contains(&i.id) && i.is_open() && now.is_blocked(i));
    let blocked = blocked.filter(|i| was.get(&i.id).is_some_and(|w| w.is_open() && !was.is_blocked(w)));
    let blocked = blocked.map(|item| {
        let items = now.blockers(item).into_iter().map(|b| format!("{} {}", b.id, b.title));
        let outside = now.waiting(item);
        let outside = outside.iter().map(|w| now.told(w, item));
        Stopped {
            id: item.id.clone(),
            title: item.title.clone(),
            waits_for: items.chain(outside).collect(),
        }
    });

    let redated = report.changes.iter().filter(|c| !told.contains(&c.id)).filter_map(|c| {
        // Of what's new, or over, a date is no news.
        let is_open = |plan: &Plan| plan.get(&c.id).is_some_and(|i| i.is_open());
        let field = c.fields.iter().find(|f| f.field == "due")?;
        let said = |s: &str| Some(s.to_owned()).filter(|s| !s.is_empty());
        (is_open(was) && is_open(&now)).then(|| Redated {
            id: c.id.clone(),
            title: c.title.clone(),
            was: said(&field.was),
            now: said(&field.now),
        })
    });

    let moved = moved(&now, &then, &scope, &about, asked.explain);
    Ok(Catchup {
        finished: finished.collect(),
        decisions: decided.collect(),
        blocked: blocked.collect(),
        due_changed: redated.collect(),
        moved,
        added: of(&[Happened::Added]),
        dropped: of(&[Happened::Dropped, Happened::Removed]),
        yours,
        who: asked.who.map(str::to_owned),
        teams: asked.teams.clone(),
        milestone: asked.milestone.cloned(),
        since,
        until,
    })
}

/// What's likely done on another day, or is newly at risk: milestones and what has a due date of its own; and of
/// someone's own work, what's newly at risk.
fn moved(now: &Plan, then: &Then<'_>, scope: &Scope<'_>, about: &HashSet<ItemId>, explain: usize) -> Vec<Moved> {
    let was = then.plan();
    let laid = |plan: &Plan| schedule::build(plan, plan.config.workers());
    let (made, before): (Schedule, Schedule) = rayon::join(|| laid(now), || laid(was));
    let one = |item: &Item| {
        let old = was.get(&item.id).filter(|o| o.is_open())?;
        let at_risk = made.at_risk.contains(&item.row);
        let newly_at_risk = at_risk && !before.at_risk.contains(&old.row);
        let (first, last) = (before.likely(old.row), made.likely(item.row));
        let is_promised = item.is_milestone() || item.due.is_some();
        let is_told = newly_at_risk && (is_promised || scope.is_theirs(item)) || is_promised && first != last;
        is_told.then(|| Moved {
            id: item.id.clone(),
            title: item.title.clone(),
            due: now.effective_due(item).map(|(day, _)| day),
            was: first,
            likely: last,
            at_risk,
            newly_at_risk,
            why: None,
        })
    };
    let open = now.in_order().filter(|i| i.status.is_open() && about.contains(&i.id));
    let mut out: Vec<Moved> = open.filter_map(one).collect();
    out.sort_by_key(|m| (!m.newly_at_risk, std::cmp::Reverse(m.weight().unsigned_abs())));
    for moved in out.iter_mut().take(explain) {
        moved.why = Some(then.before(now, &moved.id));
    }
    out
}

/// A field's change in words, with an estimate as people write one and not as the file does.
fn field_words(change: &since::FieldChange) -> String {
    if change.field != "estimate" {
        return change.words();
    }
    let said = |map: &str| {
        let parts = map.trim_matches(['{', '}']).split(',');
        let parts: Vec<(&str, &str)> = parts.filter_map(|p| p.trim().split_once(": ")).collect();
        let of = |key| parts.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
        match (of("total"), of("remaining")) {
            (Some(total), Some(left)) => format!("{left} left of {total}"),
            (Some(total), None) => total.to_owned(),
            _ => "none".to_owned(),
        }
    };
    format!("estimate {} → {}", said(&change.was), said(&change.now))
}

/// How a change is told in a line: `todo → done, due 2026-12-15 → 2026-12-18, new text under Notes`.
pub fn change_words(change: &Changed) -> String {
    let is_said = |f: &&since::FieldChange| !matches!(f.field.as_str(), "started" | "finished" | "status" | "title");
    let is_new = change.fields.iter().any(|f| f.field == "title" && f.was.is_empty());
    let head = match change.change {
        Happened::Edited | Happened::WorkedOn => None,
        happened => Some(happened.words().to_owned()),
    };
    if is_new {
        return head.unwrap_or_default();
    }
    let retitled = change.fields.iter().find(|f| f.field == "title");
    let retitled = retitled.map(|f| format!("was called {:?}", f.was));
    let head = head.filter(|_| {
        !matches!(
            change.change,
            Happened::Retitled | Happened::Redated | Happened::ReEstimated
        )
    });
    let fields = change.fields.iter().filter(is_said).map(field_words);
    let under: Vec<&str> = change.sections.iter().map(String::as_str).collect();
    let texts = (!under.is_empty()).then(|| {
        let named = text::join(under.iter().filter(|s| !s.is_empty()), ", ");
        if named.is_empty() {
            "new text".to_owned()
        } else {
            format!("new text under {named}")
        }
    });
    text::join(head.into_iter().chain(retitled).chain(fields).chain(texts), ", ")
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn at(month: i8, day: i8) -> Timestamp {
        gitlog::start_of(date(2026, month, day), &TimeZone::UTC)
    }

    fn found(commits: &[Timestamp], away: &[(Date, Date)], today: Date) -> Option<(String, Date, bool)> {
        let away: Vec<Days> = away
            .iter()
            .map(|(first, last)| Days {
                first: *first,
                last: *last,
            })
            .collect();
        let week = |day: Date| day.weekday().to_monday_zero_offset() < 5;
        let found = latest_break(commits, &away, &week, &TimeZone::UTC, today)?;
        let from = gitlog::date_of(found.from, &TimeZone::UTC).to_string();
        Some((from, found.back, found.is_given))
    }

    #[test]
    fn a_break_is_three_working_days_with_no_commit() {
        // From a Friday, the first day back being the Thursday after, and then the Wednesday.
        assert_eq!(
            found(&[at(12, 11)], &[], date(2026, 12, 17)),
            Some(("2026-12-11".to_owned(), date(2026, 12, 17), false))
        );
        assert_eq!(found(&[at(12, 11)], &[], date(2026, 12, 16)), None);
        // It's still that one once they've committed, and it's the latest of two.
        let commits = [at(12, 21), at(12, 21), at(12, 11), at(12, 1)];
        let back = date(2026, 12, 21);
        assert_eq!(
            found(&commits, &[], date(2026, 12, 22)),
            Some(("2026-12-11".to_owned(), back, false))
        );
        assert_eq!(found(&[], &[], back), None);
    }

    #[test]
    fn days_given_as_away_count_before_commits_at_the_same_time() {
        let (first, last) = (date(2026, 12, 14), date(2026, 12, 18));
        let given = Some(("2026-12-14".to_owned(), date(2026, 12, 19), true));
        // With none, with one long before, and with one while they were away.
        assert_eq!(found(&[], &[(first, last)], date(2026, 12, 21)), given);
        assert_eq!(found(&[at(11, 2)], &[(first, last)], date(2026, 12, 21)), given);
        assert_eq!(
            found(&[at(12, 15), at(12, 11)], &[(first, last)], date(2026, 12, 21)),
            given
        );
        // Two lines with a weekend between are one time; a day off is none; and what's to come isn't either.
        let two = [(date(2026, 12, 17), last), (date(2026, 12, 21), date(2026, 12, 21))];
        assert_eq!(
            found(&[], &two, date(2026, 12, 22)),
            Some(("2026-12-17".to_owned(), date(2026, 12, 22), true))
        );
        assert_eq!(found(&[], &[(first, first)], date(2026, 12, 21)), None);
        assert_eq!(found(&[], &[(first, last)], date(2026, 12, 11)), None);
        // A later gap is a later break.
        let later = found(&[at(12, 21)], &[(first, last)], date(2026, 12, 28));
        assert_eq!(later, Some(("2026-12-21".to_owned(), date(2026, 12, 28), false)));
    }

    #[test]
    fn an_estimate_is_told_as_people_write_it() {
        let change = |was: &str, now: &str| since::FieldChange {
            field: "estimate".to_owned(),
            was: was.to_owned(),
            now: now.to_owned(),
            added: Vec::new(),
            removed: Vec::new(),
        };
        let told = field_words(&change("{total: 3d}", "{total: 5d, remaining: 1d}"));
        assert_eq!(told, "estimate 3d → 1d left of 5d");
        assert_eq!(field_words(&change("", "{total: 3d}")), "estimate none → 3d");
    }

    #[test]
    fn a_mention_is_new_if_its_line_is() {
        let was = "Ask @ana.\n\nMore.\n";
        let is = "Ask @ana.\n\n- @ana, which ink?\n- `@ana` in code\n- @anabel\n";
        assert_eq!(new_mentions("ana", was, is), ["- @ana, which ink?"]);
    }
}
