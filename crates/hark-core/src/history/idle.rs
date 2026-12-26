//! Trailers that did nothing. `Fixes: T00012` acts through the git hooks, so in a commit made where they don't run, such
//! as GitHub's merge button, the item stays as it was, and nothing says so. `check` finds them in the commits it's
//! given, and in no others: reading every commit would take as long as the history is.

use std::collections::HashSet;

use crate::{
    NAME,
    format::front::Field,
    format::item::{ItemId, Status},
    format::parse,
    history::{HistoryError, Message},
    hooks::{HookError, Want},
    plan::report::{Part, Report},
    plan::{Item, Plan},
    text,
};

/// Whether an item with this status has, or had and went on from, what a trailer asked for.
fn has(now: Status, asked: Status) -> bool {
    match asked {
        Status::InProgress => matches!(now, Status::InProgress | Status::Done | Status::Dropped),
        // What's dropped needn't be finished, or handed to anyone.
        Status::Done => matches!(now, Status::Done | Status::Dropped),
        Status::HandedOff => matches!(now, Status::HandedOff | Status::Done | Status::Dropped),
        Status::Todo | Status::Dropped => now == asked,
    }
}

/// Of these commits, those that none of the others reverts, nor one that's reverted itself.
fn standing(messages: &[Message]) -> impl Iterator<Item = &Message> {
    let mut undone: HashSet<&str> = HashSet::new();
    // The newest first, so that a revert is known to be reverted before what it reverts is looked at.
    for message in messages {
        if !undone.contains(message.sha.as_str()) {
            let named = |m: &&Message| message.reverts.iter().any(|r| m.sha.starts_with(r.as_str()));
            undone.extend(messages.iter().filter(named).map(|m| m.sha.as_str()));
        }
    }
    messages.iter().filter(move |m| !undone.contains(m.sha.as_str()))
}

/// Add to a report each trailer that asked for a change and made none, in the commits after a point, up to what's checked
/// out.
pub(crate) fn report(plan: &Plan, after: &str, to: &mut Report) -> Result<(), HistoryError> {
    let messages = plan.history.messages(after, "HEAD")?;
    let merges: HashSet<&str> = messages.iter().filter(|m| m.is_merge).map(|m| m.sha.as_str()).collect();
    let mut wants: Vec<(&str, Want, bool)> = Vec::new();
    for message in standing(&messages) {
        let sha = message.sha.as_str();
        let missed = crate::hooks::missed(&message.text, &message.trailers, &plan.config, &plan.ids);
        for (line, _) in missed {
            // The hooks would have written them in full.
            let line = crate::hooks::with_whole_ids(&line, &plan.ids);
            let found = crate::hooks::wants(&line, &plan.config, &plan.ids).unwrap_or_default();
            wants.extend(found.into_iter().map(|want| (sha, want, true)));
        }
        match crate::hooks::wants(&message.trailers, &plan.config, &plan.ids) {
            Ok(found) => wants.extend(found.into_iter().map(|want| (sha, want, false))),
            // It can only be put right by rewriting the commit, which may be out already.
            Err(why @ (HookError::NoItem(_) | HookError::NotAnId { .. } | HookError::NoItemBefore { .. })) => {
                let short = text::slice_to(&message.sha, 7);
                to.warn(
                    Part::Extra,
                    "git",
                    format!("commit {short} has a trailer that did nothing: {why}"),
                );
            }
            Err(_) => {}
        }
    }
    wants.retain(|(_, want, _)| want.status.is_some());
    let asked: Vec<(&str, ItemId)> = wants.iter().map(|(sha, want, _)| (*sha, want.item.clone())).collect();
    let files = plan.history.files_with(&plan.ids, &asked);
    let mut told: HashSet<(&str, ItemId)> = HashSet::new();
    for ((sha, want, is_misplaced), files) in wants.iter().zip(files) {
        let Some(asked) = want.status else { continue };
        let short = text::slice_to(sha, 7);
        let said = format!("commit {short} says `{}: {}`", want.trailer, want.item);
        let now = plan.names().meant(&want.item, &files);
        let Some(item) = now.as_ref().and_then(|id| plan.get(id)) else {
            // One that was there, and isn't now, is archived, and so over, or was taken away since.
            if files.is_empty() && plan.get(&want.item).is_none() && !plan.archived().contains_key(&want.item) {
                let message = format!("{said}, and there's no such item");
                // Where git takes it for no trailer, it may be an example of one.
                if *is_misplaced {
                    to.warn(Part::Extra, "git", message);
                } else {
                    to.error(Part::Extra, "git", message);
                }
            }
            continue;
        };
        if has(item.status, asked) || was_made(plan, sha, &files, asked)? || !told.insert((sha, item.id.clone())) {
            continue;
        }
        let is_now = if item.id == want.item {
            "it's".to_owned()
        } else {
            format!("that's {} now, which is", item.id)
        };
        let message = format!(
            "{said}, but {is_now} still {}: {}. {}",
            item.status,
            if merges.contains(sha) {
                IN_A_MERGE
            } else if *is_misplaced {
                "git takes only the lines of a message's last paragraph for trailers"
            } else {
                "the git hooks didn't run there"
            },
            command(item, want, asked)
        );
        to.error(Part::Extra, &item.place, message);
    }
    Ok(())
}

/// Why one that's in a merge's own message did nothing, wherever it was made.
const IN_A_MERGE: &str = "a trailer in a merge's own message does nothing";

/// What a merge that was just made asks for in its own message, which nobody does: a line for each item, with the command
/// that does it.
pub(crate) fn in_merge(plan: &Plan, trailers: &str) -> Vec<String> {
    // Nothing looked at them before the merge, so they may say anything.
    let wants = crate::hooks::wants(trailers, &plan.config, &plan.ids).unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for want in wants {
        let Some((asked, item)) = want.status.zip(plan.get(&want.item)) else {
            continue;
        };
        if !has(item.status, asked) {
            let line = format!("{} is still {}: {}", item.id, item.status, command(item, &want, asked));
            if !out.contains(&line) {
                out.push(line);
            }
        }
    }
    if !out.is_empty() {
        out.insert(0, IN_A_MERGE.to_owned());
    }
    out
}

/// Whether an item had that status in the commit, or in any since: then what it is now, someone made it.
fn was_made(plan: &Plan, commit: &str, files: &[String], asked: Status) -> Result<bool, HistoryError> {
    let [file] = files else { return Ok(false) };
    let held = plan.history.held_since(commit, file)?;
    let status = |data: &Vec<u8>| Status::parse(parse::loosely(data).0.get(Field::Status)?.as_str()?);
    Ok(held.iter().filter_map(status).any(|then| has(then, asked)))
}

/// What does now what the trailer would have.
fn command(item: &Item, want: &Want, asked: Status) -> String {
    let id = &item.id;
    match asked {
        Status::Dropped => format!("{NAME} drop \"why\" {id}"),
        Status::Done if item.is_decision() => format!("{NAME} status done {id} --answer '{id}=...'"),
        Status::HandedOff => format!("{NAME} status handed-off {id} --assign {}", want.to.join(",")),
        _ => format!("{NAME} status {asked} {id}"),
    }
}
