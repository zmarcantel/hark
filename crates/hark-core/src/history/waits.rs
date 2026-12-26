//! Everything that's waited for besides items, the oldest first: for how long, how much it holds, and who to ask.
//!
//! No file says since when. History does: it's the last change that put the wait there. Its days may have changed since,
//! which doesn't make it any newer.

use std::collections::{HashMap, HashSet};

use jiff::civil::Date;
use serde::Serialize;

use crate::{
    format::front::Field,
    format::item::Handle,
    format::parse,
    format::units::days_between,
    format::wait::Wait,
    format::yaml::Value,
    history::{FileChange, gitlog},
    plan::{Item, Plan, Row},
    show::export::{ItemData, WaitData, item},
};

/// One thing waited for.
#[derive(Debug)]
pub struct Waited<'p> {
    pub on: &'p Item,
    pub wait: &'p Wait,
    /// The day it was put there. None if that isn't in history yet, or can't be told.
    pub since: Option<Date>,
    /// How many open items can't go on, or can't be finished, for it, but for the one that it's on.
    pub holds: usize,
    /// Those, by their rows.
    pub(crate) held: HashSet<Row>,
    /// Who would know: the owner, or else who has it, or else who owns what it's under.
    pub ask: Vec<&'p Handle>,
}

#[derive(Debug, Serialize)]
pub struct WaitedData<'p> {
    #[serde(flatten)]
    wait: WaitData<'p>,
    late: bool,
    /// Whether its day to be reviewed has come.
    to_review: bool,
    since: Option<Date>,
    days: Option<i64>,
    holds: usize,
    ask: &'p [&'p Handle],
    item: ItemData<'p>,
}

impl Waited<'_> {
    pub fn days(&self, plan: &Plan) -> Option<i64> {
        self.since.map(|since| days_between(since, plan.today).max(0))
    }

    pub fn data<'w>(&'w self, plan: &'w Plan) -> WaitedData<'w> {
        let late = plan.is_late(self.wait);
        WaitedData {
            wait: self.wait.into(),
            late,
            to_review: !late && plan.wants_a_look(self.wait),
            since: self.since,
            days: self.days(plan),
            holds: self.holds,
            ask: &self.ask,
            item: item(plan, self.on),
        }
    }
}

/// All that's waited for on items that are `wanted`, the oldest first. Those that aren't in history yet come last.
pub fn waited<'p>(plan: &'p Plan, wanted: &dyn Fn(&Item) -> bool) -> Vec<Waited<'p>> {
    let on: Vec<&Item> = plan
        .in_order()
        .filter(|i| i.is_open() && plan.waits(i).next().is_some() && wanted(i))
        .collect();
    let places: Vec<String> = on.iter().map(|i| i.place.to_string()).collect();
    let places: Vec<&str> = places.iter().map(String::as_str).collect();
    let mut began = began(plan, &places).into_iter();
    let mut out = Vec::new();
    for item in on {
        let began = began.next().unwrap_or_default();
        for wait in plan.waits(item) {
            let held = held_by(plan, item, wait);
            out.push(Waited {
                on: item,
                wait,
                since: began.get(&key(wait)).copied(),
                holds: held.len(),
                held,
                ask: ask(plan, item),
            });
        }
    }
    out.sort_by_key(|w| (w.since.is_none(), w.since));
    out
}

/// What makes two waits the same: not their days.
pub(super) fn key(wait: &Wait) -> String {
    match wait.kind() {
        Some(kind) => format!("{kind} {}", wait.text().trim()),
        None => wait.text().to_owned(),
    }
}

/// For each file, the day that each wait in it was put there.
fn began(plan: &Plan, places: &[&str]) -> Vec<HashMap<String, Date>> {
    let nothing = || vec![HashMap::new(); places.len()];
    if places.is_empty() {
        return Vec::new();
    }
    let Ok(changes) = plan.history.changes_to(places) else {
        return nothing();
    };
    let names: HashSet<&str> = changes
        .iter()
        .flatten()
        .flat_map(|c| [c.was.as_deref(), c.now.as_deref()])
        .flatten()
        .collect();
    let names: Vec<&str> = names.into_iter().collect();
    let Ok(held) = plan.history.contents(&names) else {
        return nothing();
    };
    let held = names.into_iter().zip(held);
    let held: HashMap<&str, HashSet<String>> = held.map(|(n, data)| (n, waits_in(&data.unwrap_or_default()))).collect();
    let none = HashSet::new();
    let of = |name: &Option<String>| name.as_deref().and_then(|n| held.get(n)).unwrap_or(&none);
    let each = |changes: &Vec<FileChange>| {
        let mut out = HashMap::new();
        for change in changes {
            for new in of(&change.now).difference(of(&change.was)) {
                out.entry(new.clone())
                    .or_insert_with(|| gitlog::date_of(change.at, &plan.zone)); // the newest is first
            }
        }
        out
    };
    changes.iter().map(each).collect()
}

fn waits_in(data: &[u8]) -> HashSet<String> {
    let front = parse::loosely(data).0;
    let Some(Value::List(entries)) = front.get(Field::Requires) else {
        return HashSet::new();
    };
    let waits = entries.iter().filter(|e| e.as_str().is_none());
    waits.map(|e| key(&Wait::read(e).0)).collect()
}

fn held_by(plan: &Plan, item: &Item, wait: &Wait) -> HashSet<Row> {
    let mut held: HashSet<Row> = HashSet::new();
    let on = item.row;
    let mut from = vec![item];
    if let Wait::Hold { .. } = wait {
        let under = plan.descendants(item).into_iter().filter_map(|r| plan.at(r));
        from.extend(under.filter(|i| i.is_open()));
    }
    for item in from {
        held.insert(item.row);
        held.extend(plan.waiting_for(item).iter().map(|i| i.row));
    }
    held.remove(&on);
    held
}

fn ask<'p>(plan: &'p Plan, item: &'p Item) -> Vec<&'p Handle> {
    if let Some(owner) = plan.answering(item) {
        return vec![owner];
    }
    let doing = plan.doing(item);
    if !doing.is_empty() {
        return doing;
    }
    plan.ancestors(item)
        .into_iter()
        .find_map(|a| plan.answering(a))
        .into_iter()
        .collect()
}

/// Whether it's for someone to see to: they'd be asked, or it's on something of theirs.
pub fn concerns(waited: &Waited<'_>, who: &str) -> bool {
    waited.ask.iter().any(|h| h.as_str() == who) || !waited.on.involves(who).is_empty()
}
