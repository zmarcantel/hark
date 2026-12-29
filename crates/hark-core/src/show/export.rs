//! Items as plain data, for `--format json`: what a script or an agent reads instead of the lines a
//! person does. Field names are the files' own where there is one.

use jiff::civil::Date;
use serde::Serialize;

use crate::{
    format::item::{Handle, Impact, ItemId, Kind, Status},
    format::units::Rollup,
    format::wait::Wait,
    plan::{Elsewhere, HasBy, Item, Plan, waiting::Waiting},
};

#[derive(Debug, Serialize)]
pub(crate) struct EstimateData<'p> {
    total: &'p str,
    total_hours: f64,
    left_hours: f64,
    over: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct RollupData {
    total_hours: f64,
    left_hours: f64,
    waiting_hours: f64,
    unestimated: usize,
    decisions: usize,
}

impl From<Rollup> for RollupData {
    fn from(r: Rollup) -> Self {
        RollupData {
            total_hours: r.total.0,
            left_hours: r.left.0,
            waiting_hours: r.waiting.0,
            unestimated: r.unestimated,
            decisions: r.decisions,
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct ElsewhereData<'p> {
    items: Vec<&'p ItemId>,
    #[serde(flatten)]
    size: RollupData,
    work: usize,
    done: usize,
    handed_off: usize,
    decided: usize,
}

impl<'p> From<Elsewhere<'p>> for ElsewhereData<'p> {
    fn from(e: Elsewhere<'p>) -> Self {
        ElsewhereData {
            items: e.items.iter().map(|i| &i.id).collect(),
            size: e.size.into(),
            work: e.progress.work,
            done: e.progress.done,
            handed_off: e.progress.handed,
            decided: e.progress.decided,
        }
    }
}

/// One item, with what the views work out about it. Hours, where a figure is a sum.
#[derive(Debug, Serialize)]
pub struct ItemData<'p> {
    id: &'p ItemId,
    title: &'p str,
    kind: Kind,
    status: Status,
    parent: Option<&'p ItemId>,
    labels: &'p [String],
    owner: Option<&'p Handle>,
    assignees: &'p [Handle],
    watchers: &'p [Handle],
    /// The teams that have it, by the names they have now, and the item that says so: none if it's by who it's
    /// assigned to.
    teams: Vec<&'p str>,
    teams_from: Option<&'p ItemId>,
    requires: Vec<&'p ItemId>,
    duplicate: Option<&'p ItemId>,
    waits: Vec<Waited<'p>>,
    blocked_by: Vec<&'p ItemId>,
    ready: bool,
    /// The branches it was begun on, if it's still to do here.
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    pub started_on: &'p [String],
    /// Who has it there, by the first of them that says.
    #[serde(skip_serializing_if = "<[Handle]>::is_empty")]
    started_by: &'p [Handle],
    /// Those that say so by the word of nobody the project trusts, if that's all there is. It's no less ready for them.
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    maybe_started_on: &'p [String],
    /// Who has it next, by the newest branch for it, where the plan here doesn't say so.
    #[serde(skip_serializing_if = "<[Handle]>::is_empty")]
    handed_on_branch: &'p [Handle],
    impact: Option<Impact>,
    estimate: Option<EstimateData<'p>>,
    children_estimate: Option<RollupData>,
    /// What a milestone needs from outside itself, which isn't in its children's.
    elsewhere: Option<ElsewhereData<'p>>,
    due: Option<String>,
    due_from: Option<&'p ItemId>,
    overdue: bool,
    started: Option<String>,
    finished: Option<String>,
    children: Vec<&'p ItemId>,
    path: String,
}

/// What an item still waits for that isn't an item.
#[derive(Debug, Serialize)]
pub(crate) struct Waited<'p> {
    #[serde(flatten)]
    wait: WaitData<'p>,
    /// The item that it's on: this one, or one above it that's on hold.
    from: &'p ItemId,
    late: bool,
}

pub(crate) fn waited<'p>(plan: &'p Plan, it: &'p Item) -> Vec<Waited<'p>> {
    let data = |w: Waiting<'p>| Waited {
        wait: w.wait.into(),
        from: &w.on.id,
        late: plan.is_late(w.wait),
    };
    plan.waiting(it).into_iter().map(data).collect()
}

/// What's waited for, by its kind.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum WaitData<'p> {
    Event {
        what: &'p str,
        expected: Option<String>,
    },
    Link {
        url: &'p str,
        what: Option<&'p str>,
        expected: Option<String>,
    },
    Hold {
        why: &'p str,
        until: Option<String>,
        review: Option<String>,
    },
    Unread {
        text: &'p str,
    },
}

impl<'p> From<&'p Wait> for WaitData<'p> {
    fn from(wait: &'p Wait) -> Self {
        let day = |d: &Option<Date>| d.map(|d| d.to_string());
        match wait {
            Wait::Event { what, expected } => WaitData::Event {
                what,
                expected: day(expected),
            },
            Wait::Link { url, what, expected } => WaitData::Link {
                url,
                what: what.as_deref(),
                expected: day(expected),
            },
            Wait::Hold { why, until, review } => WaitData::Hold {
                why,
                until: day(until),
                review: day(review),
            },
            Wait::Unread(text) => WaitData::Unread { text },
        }
    }
}

/// The name of the plan's directory and a place in it, as the repository's other files would say it.
pub fn path_in_repository(plan: &Plan, place: &str) -> String {
    let name = plan
        .root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{name}/{place}")
}

pub fn item<'p>(plan: &'p Plan, it: &'p Item) -> ItemData<'p> {
    let due = plan.effective_due(it);
    let has = plan.teams_of(it);
    let ids = |items: Vec<&'p Item>| items.into_iter().map(|i| &i.id).collect();
    if it.status == Status::Todo {
        plan.begun_on_branches(); // a script can't be told "ready" of what isn't
    }
    ItemData {
        id: &it.id,
        title: &it.title,
        kind: it.kind,
        status: it.status,
        parent: it.parent.as_ref(),
        labels: &it.labels,
        owner: it.owner.as_ref(),
        assignees: &it.assignees,
        watchers: &it.watchers,
        teams: has.teams.iter().map(|t| t.name.as_str()).collect(),
        teams_from: match has.by {
            HasBy::Itself => Some(&it.id),
            HasBy::Above(above) => Some(&above.id),
            HasBy::Assignees | HasBy::Nothing => None,
        },
        requires: plan.requires(it).into_iter().map(|r| &r.id).collect(),
        waits: waited(plan, it),
        duplicate: it.duplicate.as_ref(),
        blocked_by: if it.status == Status::Todo {
            ids(plan.blockers(it))
        } else {
            Vec::new()
        },
        ready: plan.is_ready(it),
        started_on: plan.started_on(it),
        started_by: plan.started_by(it),
        maybe_started_on: plan.maybe_started_on(it),
        handed_on_branch: plan.handed_on_branch(it).map(|on| on.to.as_slice()).unwrap_or_default(),
        impact: it.impact,
        estimate: it.estimate.as_ref().map(|e| EstimateData {
            total: &e.raw_total,
            total_hours: e.total(&plan.week).0,
            left_hours: e.left(it.status, &plan.week).0,
            over: e.over(&plan.week),
        }),
        children_estimate: plan.rollup(it).map(RollupData::from),
        elsewhere: plan.elsewhere(it).map(ElsewhereData::from),
        due: due.map(|(d, _)| d.to_string()),
        due_from: due.map(|(_, from)| &from.id),
        overdue: plan.is_overdue(it),
        started: it.started.map(|d| d.to_string()),
        finished: it.finished.map(|d| d.to_string()),
        children: plan.children_in_order(it).map(|c| &c.id).collect(),
        path: path_in_repository(plan, &it.place),
    }
}
