//! An item's estimate, due date and labels.

use super::*;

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
    let NewEstimate::Set { total, remaining } = new else {
        doc.set(Entry::Estimate(None));
        return Ok(Change::from_docs([doc], format!("{}: estimate removed", item.id)));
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
    let summary = format!(
        "{}: estimate {} left of {total}",
        item.id,
        remaining.as_ref().unwrap_or(&total)
    );
    doc.set(Entry::Estimate(Some(Planned { total, remaining })));
    Ok(Change::from_docs([doc], summary))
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

pub(crate) fn labels(plan: &Plan, item: &Item, add: &[String], remove: &[String]) -> Result<Change> {
    let add = checked_labels(add)?;
    let removed = |label: &String| remove.iter().any(|r| composed(r) == composed(label));
    let mut doc = doc_to_change(plan, item)?;
    let all = unique(doc.list(Field::Labels).into_iter().chain(add.iter().cloned()));
    let now: Vec<String> = all.into_iter().filter(|l| !removed(l) || add.contains(l)).collect();
    let said = if now.is_empty() {
        "no labels".to_owned()
    } else {
        format!("labels {}", now.join(" "))
    };
    doc.set(Entry::Labels(now));
    Ok(Change::from_docs([doc], format!("{}: {said}", item.id)))
}
