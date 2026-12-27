//! Questions the plan's history raises: work that looks stale, done or undone. `check` and the TUI
//! both ask them, as warnings, and only a person can answer one.

use std::collections::{BTreeSet, HashMap, HashSet};

use jiff::civil::Date;

use crate::{
    NAME,
    format::item::{ItemId, Status},
    format::units::days_after,
    format::wait::Wait,
    history::gitlog::{VERIFIED, ids_in, start_of},
    history::merged,
    history::waits,
    history::{Mention, Revert},
    hooks,
    plan::report::{Part, Report},
    plan::{Item, Plan},
    text,
};

/// Each with the item it's about. Asks its history, so it takes a moment in a big plan.
pub(crate) fn questions(plan: &Plan) -> Vec<(&Item, String)> {
    let mut out = Vec::new();
    let days = plan.config.stale_days();
    // Each is git at work, and waits for nothing of the others'.
    let (stale, ((reverted, reopened), _)) = rayon::join(
        || stale(plan),
        || rayon::join(|| reverted_finishes(plan), || plan.branches()),
    );
    for item in stale.iter().filter_map(|i| plan.get(i)) {
        out.push((
            item,
            format!(
                "{}, but nothing has touched it in {days}+ days: no commit mentions it or changes its file, and no \
                 branch for it has new commits. Still going, paused, or done?",
                if item.status == Status::HandedOff {
                    "handed off"
                } else {
                    "in progress"
                }
            ),
        ));
    }
    for (item, held) in begun_on_hold(plan) {
        out.push((
            item,
            format!(
                "{}, but {} was on hold already when it was started. Move it to where it's planned, {NAME} move --to ID \
                 {}, or lift the hold: {NAME} unrequire {} --hold",
                if item.status == Status::HandedOff {
                    "handed off"
                } else {
                    "in progress"
                },
                held.id,
                item.id,
                held.id
            ),
        ));
    }
    for RevertedFinish {
        id,
        fix,
        revert,
        verified,
    } in reverted
    {
        if let Some(item) = plan.get(&id) {
            let why = format!(
                "done, but {revert} reverted {fix}, the commit {}. Reopen it? {NAME} status in-progress {id}",
                if verified {
                    "it was verified as of"
                } else {
                    "that finished it"
                }
            );
            out.push((item, why));
        }
    }
    for (item, branch) in plan
        .merged_unfinished()
        .into_iter()
        .filter(|(i, _)| !reopened.contains(&i.id))
    {
        out.push((
            item,
            format!(
                "{}, but its branch {branch} has merged. Done? {NAME} status done {}",
                item.status, item.id
            ),
        ));
    }
    out
}

/// Open items to ask that of, each with its merged branch: all who show branches ask by this.
pub fn perhaps_done(plan: &Plan) -> Vec<(&Item, &str)> {
    let mut asked = plan.merged_unfinished();
    if !asked.is_empty() {
        let (_, reopened) = reverted_finishes(plan);
        asked.retain(|(item, _)| !reopened.contains(&item.id));
    }
    asked
}

/// All that history says of the plan: these, as warnings, and what merges put on another item.
pub fn report(plan: &Plan) -> Report {
    let mut out = Report::default();
    merged::astray(plan)
        .into_iter()
        .for_each(|(name, why)| out.error(Part::Extra, &name, why));
    if plan.history.is_cut_short() {
        let why = "this clone has only part of its history, so what a merge put under another item can't be told; in CI, fetch it all";
        out.warn(Part::Extra, "git", why);
    }
    if let Some(why) = plan.history.leaves_out() {
        out.warn(Part::Extra, "git", why);
    }
    if hooks::is_outdated(&plan.root) {
        out.warn(Part::Extra, "git hooks", hooks::OUTDATED);
    }
    questions(plan)
        .into_iter()
        .for_each(|(item, why)| out.warn(Part::Extra, item.name(), why));
    out
}

// -- stale work -----------------------------------------------------------------------------------

/// Items in progress for longer than stale_days with no activity in that time: no commit naming it or
/// changing its file, on this branch or on a branch for it. Asks git only if some item has been in
/// progress that long, so a plan without any costs nothing.
pub fn stale(plan: &Plan) -> BTreeSet<ItemId> {
    let cutoff = days_after(plan.today, -plan.config.stale_days());
    let candidates: Vec<&ItemId> = plan
        .items()
        .filter(|i| i.status.is_under_way() && !i.is_milestone() && i.started.is_none_or(|s| s <= cutoff))
        // It's no news that nothing happens to what waits.
        .filter(|i| !plan.is_waiting(i))
        .map(|i| &i.id)
        .collect();
    if candidates.is_empty() {
        return BTreeSet::new();
    }
    let since = start_of(cutoff, &plan.zone);
    let Some(mut active) = plan.history.active_since(since, plan.known()) else {
        return BTreeSet::new();
    };
    // Work on a branch counts too: commits of its own, not yet on main, since the cutoff.
    for branch in plan
        .branches()
        .into_iter()
        .flat_map(|b| &b.all)
        .filter(|b| b.ahead > 0 && b.when >= since)
    {
        active.extend(branch.items.keys().cloned());
    }
    candidates
        .into_iter()
        .filter(|i| !active.contains(*i))
        .cloned()
        .collect()
}

/// What's in progress in a backlog, with what's on hold. Not what was begun before the hold, which is only paused by it.
pub fn begun_on_hold(plan: &Plan) -> Vec<(&Item, &Item)> {
    let begun = plan.items().filter(|i| i.status.is_under_way() && i.started.is_some());
    let begun: Vec<(&Item, &Item)> = begun.filter_map(|i| Some((i, plan.backlog_of(i)?))).collect();
    if begun.is_empty() {
        return Vec::new();
    }
    let held: HashSet<&ItemId> = begun.iter().map(|(_, on)| &on.id).collect();
    let mut since: HashMap<&ItemId, Date> = HashMap::new();
    for waited in waits::waited(plan, &|i| held.contains(&i.id)) {
        if let (Wait::Hold { until: None, .. }, Some(day)) = (waited.wait, waited.since) {
            since
                .entry(&waited.on.id)
                .and_modify(|had| *had = day.min(*had))
                .or_insert(day);
        }
    }
    // On the same day, there's no telling which came first.
    let is_after = |(item, on): &(&Item, &Item)| since.get(&on.id).is_some_and(|day| item.started > Some(*day));
    begun.into_iter().filter(is_after).collect()
}

// -- reverted work --------------------------------------------------------------------------------

/// The commits that were undone, each with the revert that stands. One that was itself reverted undoes
/// nothing. `reverts` are each a commit and the one it reverts, by their full shas.
fn undone(reverts: &[Revert]) -> HashMap<&str, &str> {
    let (mut targets, mut waiting) = (HashMap::<&str, Vec<&str>>::new(), HashMap::<&str, usize>::new());
    for Revert {
        by: revert,
        undid: target,
    } in reverts
    {
        targets.entry(revert).or_default().push(target);
        *waiting.entry(target).or_default() += 1;
    }
    // From the reverts that nothing reverts, back: each is settled once all that revert it are.
    let mut out: HashMap<&str, &str> = HashMap::new();
    let mut settled: Vec<&str> = targets.keys().copied().filter(|r| !waiting.contains_key(r)).collect();
    while let Some(revert) = settled.pop() {
        for target in targets.get(revert).into_iter().flatten() {
            if !out.contains_key(revert) {
                out.entry(target).or_insert(revert);
            }
            if let Some(left) = waiting.get_mut(target) {
                *left -= 1;
                if *left == 0 {
                    settled.push(target);
                }
            }
        }
    }
    out
}

/// A done item whose every finishing commit was reverted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RevertedFinish {
    pub id: ItemId,
    /// The finishing commit, and the revert, short.
    pub fix: String,
    pub revert: String,
    /// Whether it only holds what was verified, and another says so.
    pub verified: bool,
}

/// Done items whose every finishing commit was reverted. Reverts are looked for in the last
/// branches.window_days; only when there are some is anything else asked. And the items that were reopened
/// since, or never finished.
pub(crate) fn reverted_finishes(plan: &Plan) -> (Vec<RevertedFinish>, BTreeSet<ItemId>) {
    let reverts = plan.history.reverts(plan.config.window_days());
    let undone = undone(&reverts);
    let done: HashSet<String> = plan
        .config
        .trailers()
        .into_iter()
        .filter(|(_, e)| *e == Some(Status::Done))
        .map(|(n, _)| n)
        .collect();
    let targets: Vec<&str> = undone.keys().copied().collect();
    let verifying = plan.history.verifying(&plan.ids, &targets);
    let mut named: Vec<(&str, ItemId)> = Vec::new();
    if done.contains(VERIFIED) {
        named.extend(verifying.iter().map(|(sha, id)| (sha.as_str(), id.clone())));
    }
    let trailers = plan.history.trailers_of_each(&targets);
    for target in undone.keys() {
        let trailers = trailers.get(*target).map(Vec::as_slice).unwrap_or_default();
        let finishing = trailers.iter().filter(|t| done.contains(&t.name.to_lowercase()));
        named.extend(
            finishing
                .flat_map(|t| ids_in(&plan.ids, &t.value))
                .map(|id| (*target, id)),
        );
    }
    let finished: BTreeSet<ItemId> = plan.meant(&named).into_iter().flatten().collect();
    let (finished, reopened): (BTreeSet<_>, _) = finished
        .into_iter()
        .partition(|i| plan.get(i).is_some_and(|i| i.status == Status::Done));
    let finished: Vec<ItemId> = finished.into_iter().collect();
    let commits = plan.history.mentions_of_each(plan.known(), &finished, 50);
    let answer = |(id, mut fixes): (ItemId, Vec<Mention>)| {
        fixes.retain(|m| m.trailer.as_ref().is_some_and(|t| done.contains(&t.to_lowercase())));
        // By its own revert, or by those of all that it says were verified.
        let undoing = |m: &Mention| -> Option<(String, &str, bool)> {
            if let Some(revert) = undone.get(m.sha.as_str()) {
                return Some((m.short.clone(), revert, false));
            }
            let verified: Option<Vec<(&str, &str)>> = m
                .as_of
                .iter()
                .map(|a| a.sha.as_deref().and_then(|sha| Some((sha, *undone.get(sha)?))))
                .collect();
            let (sha, revert) = *verified?.first()?;
            Some((text::slice_to(sha, 7).to_owned(), revert, true))
        };
        let all: Option<Vec<_>> = fixes.iter().map(undoing).collect();
        let (fix, revert, verified) = all?.into_iter().next()?;
        Some(RevertedFinish {
            id,
            fix,
            revert: text::slice_to(revert, 7).to_owned(),
            verified,
        })
    };
    (finished.into_iter().zip(commits).filter_map(answer).collect(), reopened)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Who undid a commit, of commits each reverted by the next.
    fn of(sha: &str, chain: &[&str]) -> Option<String> {
        let reverts: Vec<Revert> = chain
            .iter()
            .zip(chain.iter().skip(1))
            .map(|(a, b)| Revert {
                by: (*b).to_owned(),
                undid: (*a).to_owned(),
            })
            .collect();
        undone(&reverts).get(sha).map(|s| (*s).to_owned())
    }

    #[test]
    fn a_reverted_revert_undoes_nothing() {
        assert_eq!(of("a", &["a", "b"]).as_deref(), Some("b"));
        assert_eq!(of("a", &["a", "b", "c"]), None);
        assert_eq!(of("b", &["a", "b", "c"]).as_deref(), Some("c"));
        assert_eq!(of("a", &["a", "b", "c", "d"]).as_deref(), Some("b"));
    }

    /// Each reverts all before it, which took twice as long for each more.
    #[test]
    fn many_that_revert_each_other_are_settled_once() {
        let sha = |n: usize| format!("{n:040x}");
        let reverts: Vec<Revert> = (0..400)
            .flat_map(|n| {
                (0..n).map(move |m| Revert {
                    by: sha(n),
                    undid: sha(m),
                })
            })
            .collect();
        let found = undone(&reverts);
        assert_eq!(found.len(), 399);
        assert!(found.values().all(|r| *r == sha(399)));
    }
}
