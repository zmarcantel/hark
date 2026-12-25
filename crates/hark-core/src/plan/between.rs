//! What some teams wait for from others, and what others wait for from them.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::Serialize;

use super::{Item, Plan, Row, schedule, shown::View};
use crate::format::units::days_between;

/// Something open that work in another team requires.
#[derive(Debug, Clone)]
pub struct Owed<'p> {
    pub item: &'p Item,
    /// Whoever is on the other side: the teams that have it, or those that wait for it. Empty for no team.
    pub teams: Vec<&'p str>,
    /// What requires it.
    pub needed_for: Vec<&'p Item>,
    /// The last day that it can be done for all of those to be done by the dates that they, and what follows them, are
    /// due. None if nothing there has a date.
    pub needed_by: Option<Date>,
    pub likely: Option<Date>,
}

impl Owed<'_> {
    /// How many days after it's needed it's likely done.
    pub fn days_late(&self) -> Option<i64> {
        let days = days_between(self.needed_by?, self.likely?);
        (days > 0).then_some(days)
    }

    pub fn is_late(&self) -> bool {
        self.needed_by.is_some() && self.likely.is_none() || self.days_late().is_some()
    }

    pub fn data(&self) -> OwedData<'_> {
        OwedData {
            id: self.item.id.as_str(),
            title: &self.item.title,
            status: self.item.status.word(),
            teams: &self.teams,
            needed_for: self.needed_for.iter().map(|i| i.id.as_str()).collect(),
            needed_by: self.needed_by,
            likely: self.likely,
            days_late: self.days_late(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct OwedData<'p> {
    id: &'p str,
    title: &'p str,
    status: &'static str,
    teams: &'p [&'p str],
    needed_for: Vec<&'p str>,
    needed_by: Option<Date>,
    likely: Option<Date>,
    days_late: Option<i64>,
}

/// Both, those that are the latest first.
#[derive(Debug, Default)]
pub struct Between<'p> {
    pub from_others: Vec<Owed<'p>>,
    pub for_others: Vec<Owed<'p>>,
}

/// `wanted`: whether what waits is to be looked at.
pub fn between<'p>(plan: &'p Plan, view: &View<'_>, wanted: &dyn Fn(&Item) -> bool) -> Between<'p> {
    // What's required, with what requires it, for each side.
    let mut from_others: BTreeMap<Row, Vec<&Item>> = BTreeMap::new();
    let mut for_others: BTreeMap<Row, Vec<&Item>> = BTreeMap::new();
    for item in plan.in_order().filter(|i| i.is_open() && wanted(i)) {
        let mut required = plan.requires(item).into_iter().filter(|r| r.is_open()).peekable();
        if required.peek().is_none() {
            continue;
        }
        let is_theirs = plan.is_of(item, &view.teams);
        for on in required.filter(|r| plan.is_of(r, &view.teams) != is_theirs) {
            let side = if is_theirs { &mut from_others } else { &mut for_others };
            side.entry(on.row).or_default().push(item);
        }
    }
    if from_others.is_empty() && for_others.is_empty() {
        return Between::default();
    }
    let made = schedule::build(plan, plan.config.workers());
    let latest = schedule::last_days(plan);
    let names = |item: &'p Item| plan.teams_of(item).teams.into_iter().map(|t| t.name.as_str());
    let owed = |side: BTreeMap<Row, Vec<&'p Item>>, is_from: bool| {
        let one = |(row, needed_for): (Row, Vec<&'p Item>)| {
            let item = plan.at(row)?;
            let mut teams: Vec<&str> = if is_from {
                names(item).collect()
            } else {
                needed_for.iter().flat_map(|i| names(i)).collect()
            };
            teams.sort_unstable();
            teams.dedup();
            Some(Owed {
                item,
                teams,
                needed_by: needed_for.iter().filter_map(|i| latest.get(&i.row)).min().copied(),
                needed_for,
                likely: made.likely(row),
            })
        };
        let mut all: Vec<Owed<'_>> = side.into_iter().filter_map(one).collect();
        // With no likely date, there's no saying how late. What's needed by no day comes last.
        all.sort_by_key(|o| {
            let past = o
                .needed_by
                .zip(o.likely)
                .map(|(needed, likely)| days_between(needed, likely));
            let has_none = o.needed_by.is_some() && o.likely.is_none();
            (!has_none, o.needed_by.is_none(), Reverse(past), o.likely)
        });
        all
    };
    Between {
        from_others: owed(from_others, true),
        for_others: owed(for_others, false),
    }
}
