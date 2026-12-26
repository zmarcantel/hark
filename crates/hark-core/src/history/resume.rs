//! Where someone was in their work: what `hark catchup --mine` begins with.
//!
//! It's of the plan that's checked out, unlike the rest of a catch-up, as that's where they were working.

use jiff::civil::Date;
use serde::Serialize;

use crate::{
    format::item::{ItemId, Role, Status},
    format::parse,
    history::Mention,
    plan::{Item, Plan},
};

/// How many commits are told of each.
const COMMITS: usize = 2;
/// How many to go on with.
const NEXT: usize = 3;

#[derive(Debug, Serialize)]
pub struct Resume {
    /// What they have in progress, begun the latest first.
    pub in_progress: Vec<LeftAt>,
    /// With none, what they finished last.
    pub finished: Option<LeftAt>,
    /// What's next for them.
    pub next: Vec<Next>,
}

/// An item, and where they had got to with it.
#[derive(Debug, Serialize)]
pub struct LeftAt {
    pub id: ItemId,
    pub title: String,
    pub status: Status,
    pub started: Option<Date>,
    pub finished: Option<Date>,
    /// The branches it's on, if it isn't in progress here.
    pub branches: Vec<String>,
    /// The last paragraph of its notes.
    pub note: Option<String>,
    /// The latest that name it, the newest first.
    pub commits: Vec<Mention>,
}

#[derive(Debug, Serialize)]
pub struct Next {
    pub id: ItemId,
    pub title: String,
}

/// Whether there's nobody else in the plan, as far as it says.
pub fn is_alone(plan: &Plan) -> bool {
    plan.people.as_ref().is_none_or(|p| p.iter().count() <= 1)
}

/// The last paragraph under `## Notes`. Its lines are as they're written, as they may be a list.
fn last_note(body: &str) -> Option<String> {
    let notes = parse::section_of(body, "Notes")?;
    let last = notes.trim_end().rsplit("\n\n").next()?.trim_matches('\n').trim_end();
    (!last.trim().is_empty()).then(|| last.to_owned())
}

/// `who`: None for whoever there is, when that's one person. `most`: how many items to read the notes and the commits
/// of, each of which takes git a moment.
pub fn resume(plan: &Plan, who: Option<&str>, most: usize) -> Resume {
    let is_alone = is_alone(plan);
    let is_theirs = |item: &Item| {
        let has = who.is_some_and(|who| item.has_role(who, Role::Assignee));
        has || is_alone && item.assignees.is_empty() || who.is_none()
    };
    let begun = plan.begun_on_branches();
    let mut in_progress: Vec<&Item> = plan
        .in_order()
        .filter(|i| !i.is_milestone() && is_theirs(i))
        .filter(|i| i.status == Status::InProgress || i.is_open() && begun.contains_key(&i.id))
        .collect();
    in_progress.sort_by_key(|i| std::cmp::Reverse(i.started));
    let finished = if in_progress.is_empty() {
        last_finished(plan, &is_theirs)
    } else {
        None
    };

    let lists = plan.work_lists(who, begun);
    let ready = lists.ready.iter().map(|r| r.item);
    let next = lists.handed.iter().copied().chain(ready);
    // Not what someone else has already.
    let next = next.filter(|i| i.assignees.is_empty() || is_theirs(i) || who.is_some_and(|w| plan.is_handed_to(i, w)));
    let told = |(n, item): (usize, &Item)| left_at(plan, item, n < most);
    Resume {
        next: next
            .take(NEXT)
            .map(|i| Next {
                id: i.id.clone(),
                title: i.title.clone(),
            })
            .collect(),
        finished: finished.map(|item| told((0, item))),
        in_progress: in_progress.into_iter().enumerate().map(told).collect(),
    }
}

/// The day it was finished is all that a file says, so of several on the last, it's the one whose file changed the latest.
fn last_finished<'p>(plan: &'p Plan, is_theirs: &dyn Fn(&Item) -> bool) -> Option<&'p Item> {
    let done = plan.items().filter(|i| i.status == Status::Done && !i.is_milestone());
    let done: Vec<&Item> = done.filter(|i| is_theirs(i)).collect();
    let day = done.iter().filter_map(|i| i.finished).max()?;
    let last: Vec<&Item> = done.into_iter().filter(|i| i.finished == Some(day)).collect();
    if let [only] = last[..] {
        return Some(only);
    }
    let places: Vec<&str> = last.iter().map(|i| i.place.as_str()).collect();
    let changes = plan.history.changes_to(&places).unwrap_or_default();
    // One that isn't committed yet is later than any that is.
    let when = |n: usize| changes.get(n).map(|all| all.first().map(|c| c.at));
    let at = last.into_iter().enumerate();
    at.max_by_key(|(n, _)| when(*n).map(|at| (at.is_none(), at)))
        .map(|(_, item)| item)
}

fn left_at(plan: &Plan, item: &Item, in_full: bool) -> LeftAt {
    let commits = if in_full {
        plan.history.mentions(plan.known(), &item.id, COMMITS)
    } else {
        Vec::new()
    };
    LeftAt {
        id: item.id.clone(),
        title: item.title.clone(),
        status: item.status,
        started: item.started,
        finished: item.finished,
        branches: plan.started_on(item).to_vec(),
        note: in_full.then(|| last_note(&plan.body(item))).flatten(),
        commits,
    }
}
