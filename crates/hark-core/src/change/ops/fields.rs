//! An item's estimate, due date and labels.

use super::*;
use crate::format::item::Impact;

/// A duration as typed, in the form hark writes: `1.5d` becomes `1d4h`. A bare 0 is allowed.
fn canonical_duration(week: &WorkWeek, typed: &str) -> Result<(String, Duration)> {
    let typed = typed.trim();
    let duration = if typed == "0" {
        Duration::default()
    } else {
        typed.parse()?
    };
    Ok((week.show(week.hours(duration)), duration))
}

pub(super) fn estimate_of(week: &WorkWeek, total: &str) -> Result<String> {
    let (total, duration) = canonical_duration(week, total)?;
    if duration.is_zero() {
        Err(EditError::ZeroEstimate)
    } else {
        Ok(total)
    }
}

/// What to do with an estimate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewEstimate {
    Clear,
    Set {
        total: Option<String>,
        remaining: Option<String>,
    },
}

impl NewEstimate {
    /// From what someone typed: a total, or `total/remaining` with either left out; nothing, or `none`,
    /// takes the estimate away.
    pub fn typed(total: Option<&str>, remaining: Option<&str>) -> Result<NewEstimate> {
        let given = |t: &str| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
        let (total, left) = match total.map(str::trim) {
            Some(none) if none.is_empty() || none.eq_ignore_ascii_case(NONE) => {
                return if remaining.is_some() {
                    Err(EditError::ClearAndSet)
                } else {
                    Ok(NewEstimate::Clear)
                };
            }
            Some(both) => both
                .split_once('/')
                .map_or_else(|| (given(both), None), |(total, left)| (given(total), given(left))),
            None => (None, None),
        };
        match (left, remaining) {
            (Some(_), Some(_)) => Err(EditError::TwoRemaining),
            (left, remaining) => Ok(NewEstimate::Set {
                total,
                remaining: left.or_else(|| remaining.map(str::to_owned)),
            }),
        }
    }
}

impl NewEstimate {
    /// Whether what it's to be set to are durations.
    pub fn is_readable(&self) -> bool {
        match self {
            NewEstimate::Clear => true,
            NewEstimate::Set { total, remaining } => [total, remaining]
                .into_iter()
                .flatten()
                .all(|typed| canonical_duration(&WorkWeek::default(), typed).is_ok()),
        }
    }
}

pub(crate) fn estimate(plan: &Plan, item: &Item, new: &NewEstimate) -> Result<Change> {
    let mut doc = doc_to_change(plan, item)?;
    let planned = planned(plan, item, new)?;
    let summary = match &planned {
        None => format!("{}: estimate removed", item.id),
        Some(Planned { total, remaining }) => {
            let left = remaining.as_ref().unwrap_or(total);
            format!("{}: estimate {left} left of {total}", item.id)
        }
    };
    doc.set(Entry::Estimate(planned));
    Ok(Change::from_docs([doc], summary))
}

/// An item's estimate with this made of it; None if it's taken away.
pub(super) fn planned(plan: &Plan, item: &Item, new: &NewEstimate) -> Result<Option<Planned>> {
    let NewEstimate::Set { total, remaining } = new else {
        return Ok(None);
    };
    // A duration the user did not give keeps exactly the spelling it has in the file.
    let total = match (total, &item.estimate) {
        (Some(total), _) => estimate_of(&plan.week, total)?,
        (None, None) => return Err(EditError::NoEstimate(item.id.clone())),
        (None, Some(_)) if remaining.is_none() => return Err(EditError::NoDuration),
        (None, Some(Estimate { raw_total, .. })) => raw_total.clone(),
    };
    let remaining = match remaining {
        Some(left) => Some(canonical_duration(&plan.week, left)?.0),
        None => item.estimate.as_ref().and_then(|e| e.raw_remaining.clone()),
    };
    Ok(Some(Planned { total, remaining }))
}

/// An impact as typed; nothing, or `none`, is none.
pub(super) fn impact_of(typed: &str) -> Result<Option<Impact>> {
    match typed.trim() {
        none if none.is_empty() || none.eq_ignore_ascii_case(NONE) => Ok(None),
        word => Impact::typed(word).map(Some).map_err(EditError::Impact),
    }
}

pub(crate) fn set_impact(plan: &Plan, item: &Item, typed: Option<&str>) -> Result<Change> {
    let impact = typed.map(impact_of).transpose()?.flatten();
    let mut doc = doc_to_change(plan, item)?;
    doc.set(Entry::Impact(impact));
    let now = impact.map_or_else(|| "no impact".to_owned(), |i| format!("impact {i}"));
    Ok(Change::from_docs([doc], format!("{}: {now}", item.id)))
}

/// A due date as typed; nothing, or `none`, is no date.
/// None, or a date typed as empty or `none`, takes it away.
pub(crate) fn set_due(plan: &Plan, item: &Item, typed: Option<&str>) -> Result<Change> {
    let due = match typed.map(str::trim) {
        None | Some("") => None,
        Some(none) if none.eq_ignore_ascii_case(NONE) => None,
        Some(typed) => Some(parse_date(typed)?),
    };
    let mut doc = doc_to_change(plan, item)?;
    doc.set(Entry::Due(due));
    let now = due.map_or_else(|| "no due date".to_owned(), |d| format!("due {d}"));
    Ok(Change::from_docs([doc], format!("{}: {now}", item.id)))
}

/// Labels to add, each once. An error for one that isn't in the form labels have.
pub(super) fn checked_labels(names: &[String]) -> Result<Vec<String>> {
    let names: Vec<String> = names.iter().map(|n| composed(n).into_owned()).collect();
    match names.iter().find_map(|n| label_problem(n)) {
        Some(why) => Err(EditError::Label(why)),
        None => Ok(unique(names.iter().cloned())),
    }
}

/// Refuse two labels from one group: an item has one.
pub(super) fn one_from_each(plan: &Plan, labels: &[String]) -> Result<()> {
    for group in plan.config.label_groups() {
        let from: Vec<&String> = labels.iter().filter(|l| group.labels.contains(l)).collect();
        if from.len() > 1 {
            let both = text::join(from.iter(), " and ");
            return Err(EditError::Label(format!(
                "{both} are both from {}: an item has one",
                group.name
            )));
        }
    }
    Ok(())
}

pub(crate) fn labels(plan: &Plan, item: &Item, add: &[String], remove: &[String], swap: bool) -> Result<Change> {
    let add = checked_labels(add)?;
    one_from_each(plan, &add)?;
    let removed = |label: &String| remove.iter().any(|r| composed(r) == composed(label));
    let mut doc = doc_to_change(plan, item)?;
    let all = unique(doc.list(Field::Labels).into_iter().chain(add.iter().cloned()));
    let mut now: Vec<String> = all.into_iter().filter(|l| !removed(l) || add.contains(l)).collect();
    let mut swapped = Vec::new();
    for group in plan.config.label_groups() {
        let Some(new) = group.chosen(&add) else {
            continue;
        };
        let others: Vec<String> = now
            .iter()
            .filter(|l| group.labels.contains(l) && *l != new)
            .cloned()
            .collect();
        if others.is_empty() {
            continue;
        }
        if !swap {
            let had = text::join(others.iter(), " and ");
            return Err(EditError::Label(format!(
                "{} has {had}, from {}: label swap puts {new} in its place",
                item.id, group.name
            )));
        }
        now.retain(|l| !others.contains(l));
        swapped.push(format!("{} → {new}", text::join(others.iter(), " and ")));
    }
    let mut said = if now.is_empty() {
        "no labels".to_owned()
    } else {
        format!("labels {}", now.join(" "))
    };
    // One that took no other's place was only added, which isn't all that was asked for.
    for new in add.iter().filter(|_| swap) {
        let group = plan.config.label_groups().into_iter().find(|g| g.labels.contains(new));
        match group {
            Some(g) if !swapped.iter().any(|s| s.ends_with(&format!(" → {new}"))) => {
                swapped.push(format!("{new} took no label's place: it had no other from {}", g.name));
            }
            None => swapped.push(format!("{new} took no label's place: it's in no group")),
            Some(_) => {}
        }
    }
    if !swapped.is_empty() {
        said += &format!(" ({})", swapped.join(", "));
    }
    doc.set(Entry::Labels(now));
    Ok(Change::from_docs([doc], format!("{}: {said}", item.id)))
}
