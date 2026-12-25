//! What an item requires, and what it's under.

use std::borrow::Cow;

use super::*;
use crate::format::{
    characters::line_problem,
    units::parse_date,
    yaml::{self, Value},
};

pub(crate) fn require(plan: &Plan, item: &Item, targets: &[&Item]) -> Result<Change> {
    let mut doc = doc_to_change(plan, item)?;
    let all = unique(
        doc.list(Field::Requires)
            .into_iter()
            .chain(targets.iter().map(|t| t.id.to_string())),
    );
    let summary = requires_now(plan, item, &all);
    set_requires(plan, &mut doc, all);
    Ok(Change::from_docs([doc], summary))
}

pub(crate) fn unrequire(plan: &Plan, item: &Item, targets: &[String]) -> Result<Change> {
    let targets: Vec<String> = targets
        .iter()
        .map(|t| plan.canonical(t).map_or_else(|| t.clone(), |i| i.to_string()))
        .collect();
    let mut doc = doc_to_change(plan, item)?;
    let current = doc.list(Field::Requires);
    let missing: Vec<String> = targets.iter().filter(|t| !current.contains(t)).cloned().collect();
    if !missing.is_empty() {
        return Err(EditError::NotRequired {
            id: item.id.clone(),
            missing,
        });
    }
    let kept: Vec<String> = current.into_iter().filter(|r| !targets.contains(r)).collect();
    let summary = requires_now(plan, item, &kept);
    set_requires(plan, &mut doc, kept);
    Ok(Change::from_docs([doc], summary))
}

/// An event, a link, or a hold to add, or the rest of it to change if it's there: each day as it was typed, `none` to
/// take it away.
#[derive(Debug, Clone)]
pub struct NewWait {
    pub kind: WaitKind,
    /// What it's for; of a link, its address, whole or short.
    pub text: String,
    /// What a link is to, or `none`.
    pub what: Option<String>,
    /// By their keys: `expected`, `until`, `review`.
    pub days: Vec<(&'static str, String)>,
}

pub(crate) fn wait_for(plan: &Plan, item: &Item, new: &NewWait) -> Result<Change> {
    let text = new.text.trim();
    if text.is_empty() {
        return Err(EditError::NoWait(new.kind.word()));
    }
    if let Some(why) = line_problem(text) {
        return Err(EditError::WaitText(why));
    }
    if !item.is_open() {
        return Err(EditError::WaitDone(item.id.clone()));
    }
    let text = &*known_by(plan, item, new.kind, text)?;
    let mut more = Vec::new();
    if let Some(what) = new.what.as_deref().map(str::trim) {
        if what.is_empty() {
            return Err(EditError::NoWait(new.kind.word()));
        }
        if let Some(why) = line_problem(what) {
            return Err(EditError::WaitText(why));
        }
        more.push(("what", (what != NONE).then(|| yaml::quoted(what))));
    }
    for (key, typed) in &new.days {
        let day = match typed.trim() {
            NONE => None,
            typed => Some(parse_date(typed)?),
        };
        if let Some(day) = day.filter(|day| *key == "until" && *day <= plan.today) {
            return Err(EditError::Passed(day));
        }
        more.push((*key, day.map(|d| d.to_string())));
    }
    let mut doc = doc_to_change(plan, item)?;
    if !doc.set_wait(new.kind, text, &more) {
        return Err(EditError::UnreadableRequires(item.id.clone()));
    }
    let made = waits_in(&doc);
    let made = made.iter().find(|w| w.kind() == Some(new.kind) && w.text() == text);
    if let Some(day) = made.and_then(Wait::until).filter(|day| *day <= plan.today) {
        return Err(EditError::Passed(day));
    }
    let said = made.map(|w| plan.said(w)).unwrap_or_default();
    let mut change = Change::from_docs([doc], format!("{}: now waits for {said}", item.id));
    if new.kind == WaitKind::Hold
        && !item
            .waits
            .iter()
            .any(|w| w.kind() == Some(new.kind) && w.text() == text)
    {
        change.hint = plan.said_under(item);
    }
    Ok(change)
}

/// What a wait is known by in the item's file. A link is by its whole address; and by the one that's there already, if
/// that leads to the same thing.
fn known_by<'t>(plan: &Plan, item: &Item, kind: WaitKind, typed: &'t str) -> Result<Cow<'t, str>> {
    if kind != WaitKind::Link {
        return Ok(Cow::Borrowed(typed));
    }
    let sites = &plan.config.sites;
    let url = sites.read(typed)?;
    let there = item.waits.iter().filter(|w| w.kind() == Some(kind)).map(Wait::text);
    let mut same = there.filter(|there| sites.same(there, &url));
    Ok(Cow::Owned(same.next().map_or_else(|| url.clone(), str::to_owned)))
}

/// Take away an event that has happened, a link to what's done, or a hold: the one with this text, or the only one there
/// is of its kind.
pub(crate) fn end_wait(plan: &Plan, item: &Item, kind: WaitKind, text: &str) -> Result<Change> {
    let text = match text.trim() {
        "" => Cow::Borrowed(""),
        text => known_by(plan, item, kind, text)?,
    };
    let text = &*text;
    let there: Vec<&Wait> = item.waits.iter().filter(|w| w.kind() == Some(kind)).collect();
    let found = match there.as_slice() {
        [one] if text.is_empty() => Some(*one),
        [_, _, ..] if text.is_empty() => {
            return Err(EditError::WhichWait {
                id: item.id.clone(),
                kind,
                there: there.iter().map(|w| plan.said(w)).collect(),
            });
        }
        some => some.iter().find(|w| w.text().trim() == text).copied(),
    };
    let Some(found) = found else {
        return Err(EditError::NotWaited {
            id: item.id.clone(),
            kind,
            text: match kind {
                WaitKind::Link => plan.config.sites.shown(text).into_owned(),
                _ => text.to_owned(),
            },
            there: item.waits.iter().map(|w| plan.said(w)).collect(),
        });
    };
    let mut doc = doc_to_change(plan, item)?;
    if !doc.end_wait(kind, found.text()) {
        return Err(EditError::UnreadableRequires(item.id.clone()));
    }
    let left: Vec<String> = waits_in(&doc).iter().map(|w| plan.said(w)).collect();
    let left = if left.is_empty() {
        String::new()
    } else {
        format!("; still waits for {}", left.join(", "))
    };
    Ok(Change::from_docs(
        [doc],
        format!("{}: no longer waits for {}{left}", item.id, plan.said(found)),
    ))
}

fn waits_in(doc: &Doc) -> Vec<Wait> {
    let Some(Value::List(entries)) = doc.get(Field::Requires) else {
        return Vec::new();
    };
    let waits = entries.iter().filter(|e| e.as_str().is_none());
    waits.map(|e| Wait::read(e).0).collect()
}

/// Put an item under another, or at the top.
pub(crate) fn move_under(plan: &Plan, item: &Item, parent: Option<&Item>) -> Result<Change> {
    if let Some(parent) = parent {
        if parent.row == item.row {
            return Err(EditError::UnderItself(item.id.clone()));
        }
        if plan.ancestors(parent).iter().any(|a| a.row == item.row) {
            return Err(EditError::UnderItsOwn {
                id: item.id.clone(),
                parent: parent.id.clone(),
            });
        }
    }
    let mut doc = doc_to_change(plan, item)?;
    doc.set(Entry::Parent(parent.map(|p| p.id.to_string())));
    let place = parent.map_or_else(|| "at the top".to_owned(), |p| format!("under {}", p.id));
    Ok(Change::from_docs([doc], format!("{}: now {place}", item.id)))
}
