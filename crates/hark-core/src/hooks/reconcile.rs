//! Reconciling ids after a merge or rebase.
//!
//! Two branches can each give a new item the same id. The main branch's ids stay, then what any remote has;
//! an item that moves gets the next free id. And where an item was given another id by an earlier merge,
//! what a branch that went on with the old one says of it follows it.
//!
//! After a rebase, the commits are rewritten as if the item had had its new id from the start, messages
//! included: they're new commits anyway, whoever has the old ones. After a merge, the merge commit that was
//! just made is made again with the renumbering in it, so that no commit is left with two items of one id.
//! Where neither can be, it's staged, for the user to commit.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::Path,
};

use super::{
    Hook, HookError, Result, Tone, ask, ask_if,
    commit::listed,
    git_path, paths, read_text,
    remake::{Blobs, commit_again, said, signer},
};
use crate::{
    NAME,
    change::Change,
    change::renumber::{self, Filed, Move, RenumberError, Renumbering, Sides},
    config::Setting,
    format::ids::{Ids, id_in_path},
    format::item::Status,
    format::place::Place,
    format::place::{ARCHIVE, TASKS},
    git,
    history::branches::{self, Left, left_in},
    history::gitlog,
    plan::report::new_errors,
    plan::{Overlay, PLAN_DIR, Plan},
    storage::files::Scratch,
    storage::{Disk, Storage, WAIT},
    text,
};

/// Whether any of these commits is on a remote branch, as of the last fetch.
pub(super) fn pushed(shas: &[&str]) -> Result<bool> {
    if shas.is_empty() {
        return Ok(false);
    }
    let local = ask(&[&["rev-list"], shas, &["--not", "--remotes"]].concat())?;
    let local: HashSet<&str> = local.split_whitespace().collect();
    Ok(!shas.iter().all(|s| local.contains(s)))
}

fn read_tree(rev: &str, top: &Path) -> Result<Overlay> {
    Ok(gitlog::read_tree(rev, top, PLAN_DIR)?)
}

pub(super) fn collisions(places: impl IntoIterator<Item = impl AsRef<str>>) -> BTreeMap<String, Vec<Filed>> {
    let mut out = renumber::task_ids(places);
    out.retain(|_, files| files.len() > 1);
    out
}

/// Which items move, and what references are attributed by.
struct Reconcile {
    moves: Vec<Move>,
    sides: Sides,
    /// Every item that keeps its id is on one of the sides.
    kept_by_a_side: bool,
    /// Archived files that share an id, which nothing here can settle.
    both_archived: Vec<String>,
    ids: Ids,
}

/// Where a plan is as it should be, once its ids are settled: in the last commit, or only staged, for the user to
/// commit.
#[derive(Clone, Copy)]
enum Settled {
    InCommit,
    Staged,
}

/// What else says who keeps an id.
struct Elsewhere {
    /// The main branch, as the remote has it, or as it is here if it isn't the one that's checked out.
    main: Option<String>,
    /// The highest number that's in use on any branch.
    highest: u64,
}

/// Per id: a file on the main branch keeps it, then one on a remote branch; otherwise the one on the first
/// of `sides` that has one does (the branch merged into, or rebased onto).
fn reconcile(head: &Overlay, sides: Sides, top: &Path, ids: &Ids, elsewhere: &Elsewhere) -> Result<Reconcile> {
    let groups = collisions(head.keys());
    let mut out = Reconcile {
        moves: Vec::new(),
        sides,
        kept_by_a_side: true,
        both_archived: Vec::new(),
        ids: ids.clone(),
    };
    if groups.is_empty() {
        return Ok(out);
    }
    let colliding: Vec<&str> = groups.values().flatten().map(|f| f.place.as_str()).collect();
    let pushed = gitlog::published(top, PLAN_DIR, &colliding)?;
    let on_main = gitlog::held_by(
        top,
        PLAN_DIR,
        &elsewhere.main.iter().map(String::as_str).collect(),
        &colliding,
    )?;
    let mut moving: Vec<&Filed> = Vec::new();
    for (id, files) in &groups {
        // What others have keeps its id. Otherwise an archived file does: it's history, and nothing live
        // may point at it.
        let mut ranked: Vec<&Filed> = files.iter().collect();
        ranked.sort_by_key(|f| {
            let (place, side) = (f.place.as_str(), out.sides.with(&f.place).unwrap_or(usize::MAX));
            (
                !on_main.contains(place),
                !pushed.contains(place),
                !f.is_archived(),
                side,
                place,
            )
        });
        let Some((keeper, rest)) = ranked.split_first() else {
            continue;
        };
        out.kept_by_a_side &= out.sides.with(&keeper.place).is_some();
        for file in rest {
            if file.is_archived() && keeper.is_archived() {
                out.both_archived.push(id.clone());
            } else {
                moving.push(file);
            }
        }
    }
    // Two that share an id on the main branch get the same ids in every clone that settles them, whatever
    // else is in it: so they're counted from main's, and an item here that has one of those gives way.
    let (theirs, ours): (Vec<&Filed>, Vec<&Filed>) =
        moving.into_iter().partition(|f| on_main.contains(f.place.as_str()));
    let mut next = match &elsewhere.main {
        Some(main) if !theirs.is_empty() => renumber::first_free(ids, gitlog::tree_blobs(main, top, PLAN_DIR)?.keys()),
        _ => 0,
    };
    let mut take = |file: &Filed, next: &mut u64| {
        out.moves.push(Move::new(file.clone(), ids.format(*next), ids));
        *next += 1;
    };
    let from = next;
    theirs.into_iter().for_each(|f| take(f, &mut next));
    let given = from..next;
    let in_the_way = head
        .keys()
        .filter_map(|p| Filed::parse(p))
        .filter(|f| ids.number(&f.id).is_some_and(|n| given.contains(&n)));
    let in_the_way: Vec<Filed> = in_the_way.filter(|f| !ours.contains(&f)).collect();
    let mut next = renumber::first_free(ids, head.keys().chain(out.sides.places()))
        .max(next)
        .max(elsewhere.highest + 1);
    ours.into_iter().chain(&in_the_way).for_each(|f| take(f, &mut next));
    Ok(out)
}

/// Whether a plan came out of a merge or rebase with something to settle, by names alone: reading a big
/// plan takes a while, and there rarely is.
fn is_settled(tip: &str, sides: &[&str], top: &Path) -> Result<bool> {
    let names: Vec<String> = [tip]
        .iter()
        .chain(sides)
        .map(|rev| format!("{rev}:{PLAN_DIR}"))
        .collect();
    let trees = gitlog::trees(top, &names)?;
    let Some((Some(tip), sides)) = trees.split_first() else {
        return Ok(true);
    };
    let pairs: Vec<(String, String)> = sides.iter().flatten().map(|side| (side.clone(), tip.clone())).collect();
    if gitlog::differing(top, &pairs)?
        .iter()
        .any(gitlog::Differ::may_be_renumbered)
    {
        return Ok(false);
    }
    Ok(collisions(read_names(tip, top)?.iter()).is_empty())
}

/// The plan's files in its own tree, by place.
fn read_names(tree: &str, top: &Path) -> Result<Vec<String>> {
    let listed = git::output(Some(top), &["ls-tree", "-r", "-z", "--name-only", tree])?;
    Ok(paths(&listed).map(str::to_owned).collect())
}

impl Hook<'_> {
    fn reconciled(&mut self, head: &Overlay, sides: Sides) -> Result<Reconcile> {
        let config = self.config();
        let ids = Ids::new(config.id_prefix());
        let here = renumber::first_free(&ids, head.keys()).saturating_sub(1);
        let elsewhere = Elsewhere {
            main: branches::main_elsewhere(&self.top, config.text(Setting::BranchesMain)),
            highest: gitlog::highest(&self.top, PLAN_DIR, &ids, here),
        };
        let found = reconcile(head, sides, &self.top, &ids, &elsewhere)?;
        for id in &found.both_archived {
            self.say(
                Tone::Warn,
                format!("two archived files share {id}; unarchive one and renumber it: {NAME} unarchive {id}"),
            );
        }
        Ok(found)
    }

    /// After a rebase: if ids now collide, or an item that the commits speak of has another id, rewrite them.
    /// They're new, so nobody has them yet, even if the ones they were made from were pushed. Where they
    /// can't be, stage it.
    pub(super) fn post_rewrite(&mut self, by: &str, pairs: &str) -> Result<()> {
        let pair = |line: &'_ str| -> Option<(String, String)> {
            let mut words = line.split_whitespace().map(str::to_owned);
            Some((words.next()?, words.next()?))
        };
        let (olds, news): (Vec<String>, Vec<String>) = pairs.lines().filter_map(pair).unzip();
        let (Some(first), Some(before)) = (news.first(), olds.last()) else {
            return Ok(());
        };
        if by != "rebase" {
            return self.amended(before);
        }
        // From the root on, there's nothing that they're on now, and so nothing that they could be at odds with.
        let Some(onto) = git::output(None, &["rev-parse", "--verify", "--quiet", &format!("{first}^")]).ok() else {
            self.say_unfinished(&olds, &news)?;
            return self.say_broken("rebase", Settled::InCommit, std::slice::from_ref(before));
        };
        let onto = onto.trim().to_owned();
        let at = self.rebased(first, before, &olds, &news)?;
        self.say_unfinished(&olds, &news)?;
        self.say_broken("rebase", at, &[onto.clone(), before.clone()])?;
        self.say_both_started(&onto, before)
    }

    /// The points of a branch before a rebase that tell what its commits meant: its end, and before that the
    /// last of each run of commits in which some id was another item's. And which of them each commit is from.
    fn points(&self, olds: &[String]) -> Result<(Vec<String>, Vec<usize>)> {
        let names: Vec<String> = olds.iter().map(|old| format!("{old}:{PLAN_DIR}")).collect();
        let trees = gitlog::trees(&self.top, &names)?;
        let last = trees.last().cloned().flatten().unwrap_or_default();
        let pairs: Vec<(String, String)> = trees
            .iter()
            .map(|t| (t.clone().unwrap_or_else(|| last.clone()), last.clone()))
            .collect();
        let others: Vec<BTreeSet<String>> = gitlog::differing(&self.top, &pairs)?
            .iter()
            .map(gitlog::Differ::given_to_others)
            .collect();
        let (mut points, mut of): (Vec<String>, Vec<usize>) = (Vec::new(), Vec::new());
        for (n, old) in olds.iter().enumerate() {
            of.push(points.len());
            if others.get(n) != others.get(n + 1) {
                points.push(old.clone());
            }
        }
        Ok((points, of))
    }

    fn rebased(&mut self, first: &str, before: &str, olds: &[String], news: &[String]) -> Result<Settled> {
        let onto = ask(&["rev-parse", &format!("{first}^")])?;
        if is_settled("HEAD", &[before, &onto], &self.top)? {
            return Ok(Settled::InCommit);
        }
        let head = read_tree("HEAD", &self.top)?;
        let (points, of) = self.points(olds)?;
        let from: HashMap<&str, usize> = news.iter().map(String::as_str).zip(of).collect();
        let earlier = points
            .iter()
            .map(|p| read_tree(p, &self.top))
            .collect::<Result<Vec<_>>>()?;
        let found = self.reconciled(&head, Sides::onto(read_tree(&onto, &self.top)?, earlier))?;
        let renumbering = Renumbering::new(&head, &found.moves, Some(&found.sides));
        let range = format!("{onto}..HEAD");
        let commits = ask(&["rev-list", "--reverse", &range])?;
        let commits: Vec<&str> = commits.split_whitespace().collect();
        let why_not = if !found.kept_by_a_side || found.moves.iter().any(|m| found.sides.with(&m.file.place).is_some())
        {
            Some("the moving item isn't in the rebased commits".to_owned())
        } else if pushed(&commits)? {
            Some("some of the rebased commits are already pushed".to_owned())
        } else if let others = other_branches(first)?
            && !others.is_empty()
        {
            Some(format!("they're on {others} too"))
        } else if !ask(&["rev-list", "--merges", &range])?.is_empty() {
            Some("the rebased commits include a merge".to_owned())
        } else if !ask(&["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
            Some("the working tree has changes".to_owned())
        } else {
            None
        };
        let why_not = match why_not {
            Some(why) => why,
            None => match self.rewrite_to(&onto, &commits, &from, &renumbering) {
                Ok(None) => return Ok(Settled::InCommit), // nothing speaks of it
                Ok(Some(before)) => {
                    let rewrote = text::count(commits.len(), "rebased commit");
                    self.say(
                        Tone::Fixed,
                        format!(
                            "{} upstream; {} and rewrote {rewrote} to match.",
                            why(&found),
                            describe(&found, &renumbering)
                        ),
                    );
                    self.say(
                        Tone::Hint,
                        format!("to undo: git reset --keep {}", ask(&["rev-parse", "--short", &before])?),
                    );
                    return Ok(Settled::InCommit);
                }
                Err(why) => format!("rewriting them failed: {why}"),
            },
        };
        if self.stage(&found, &renumbering, false)?.is_none() {
            return Ok(Settled::InCommit);
        }
        let did = format!("{} upstream; {}", why(&found), describe(&found, &renumbering));
        self.say(
            Tone::Warn,
            format!("{did}. The rebased commits are left alone, since {why_not}."),
        );
        self.say(
            Tone::Hint,
            "staged, not committed. Review with `git diff --cached`, then commit.",
        );
        Ok(Settled::Staged)
    }

    /// After a merge or pull: settle its ids, then tell of what it broke. Two changes that are each fine can be
    /// wrong together, and git asks nobody before it makes the commit.
    pub(super) fn post_merge(&mut self, squash: bool) -> Result<()> {
        let at = self.settle_merge(squash)?;
        // A squash is staged, and looked at when it's committed.
        let is_merge = !squash && git::succeeds(None, &["rev-parse", "--verify", "--quiet", "HEAD^2"]);
        if !is_merge || git_path("rebase-merge")?.is_dir() {
            return Ok(());
        }
        self.say_broken("merge", at, &["HEAD^1".to_owned()])?;
        self.say_both_started("HEAD^1", "HEAD^2")?;
        self.act_on_merge(at)
    }

    /// Do what the merge's own message asks for, and say what's left. Nothing looked at it before the merge was made,
    /// which can't be stopped now, so it may ask for anything.
    fn act_on_merge(&mut self, at: Settled) -> Result<()> {
        let message = ask(&["log", "-1", "--format=%B"])?;
        let trailers = super::parsed(&message)?;
        if trailers.is_empty() {
            return Ok(());
        }
        // One that came as it is, as by a pull, is someone's already: made again, the two would part.
        let is_ours = !came_as_it_is() && !pushed(&[&ask(&["rev-parse", "HEAD"])?])?;
        let why = match at {
            Settled::Staged => Some("the new ids are staged, and not in the merge".to_owned()),
            Settled::InCommit if !is_ours => Some("the merge was made elsewhere".to_owned()),
            Settled::InCommit => self.act_on_trailers(&message).err().map(|why| why.to_string()),
        };
        let idle = crate::history::idle::in_merge(&self.plan(), &trailers);
        if let Some(why) = why
            && !idle.is_empty()
        {
            let what = "the merge stands, without what its own message asks for";
            self.say(Tone::Warn, format!("{what}: {why}\n{}", idle.join("\n")));
        }
        Ok(())
    }

    /// Tell of an item that one person started on one side and someone else on the other: git joins the two without a
    /// word, and the item has both.
    fn say_both_started(&mut self, ours: &str, theirs: &str) -> Result<()> {
        let base = ask_if(&["merge-base", ours, theirs]);
        let Some(base) = base.lines().next() else {
            return Ok(());
        };
        let under = format!(":(top){PLAN_DIR}/{TASKS}");
        let changed = |side: &str| -> Result<BTreeSet<String>> {
            let listed = ask(&["diff", "--name-only", "--no-renames", "-z", base, side, "--", &under])?;
            Ok(paths(&listed).map(str::to_owned).collect())
        };
        let both: Vec<String> = changed(ours)?.intersection(&changed(theirs)?).cloned().collect();
        let names: Vec<String> = both
            .iter()
            .flat_map(|path| [base, ours, theirs, "HEAD"].map(|rev| format!("{rev}:{path}")))
            .collect();
        let held = gitlog::read_objects(&names.iter().map(String::as_str).collect::<Vec<_>>(), &self.top)?;
        let left: Vec<Option<Left>> = held.iter().map(|data| left_in(data.as_ref()?)).collect();
        for (path, left) in both.iter().zip(left.chunks(4)) {
            let (Some(id), [Some((was, _)), Some(ours), Some(theirs), Some((_, now))]) = (id_in_path(path), left)
            else {
                continue;
            };
            // Whoever it was handed to hasn't started it.
            let is_started = |(status, _): &Left| matches!(status, Status::InProgress | Status::Done);
            if was.is_begun() || !is_started(ours) || !is_started(theirs) {
                continue;
            }
            // Those that only one side has, and that are still on it: someone may have settled it in the merge.
            let only = |(_, who): &Left, (_, others): &Left| -> Vec<String> {
                let only = who.iter().filter(|w| !others.contains(w) && now.contains(w));
                only.map(|w| format!("@{w}")).collect()
            };
            let (ours, theirs) = (only(ours, theirs), only(theirs, ours));
            if !ours.is_empty() && !theirs.is_empty() {
                let (ours, theirs) = (text::join(ours, ", "), text::join(theirs, ", "));
                self.say(Tone::Note, format!("{id} was started by both {ours} and {theirs}"));
            }
        }
        Ok(())
    }

    /// The errors that joining two sides made, which these didn't have. What's been put right since, and is staged, isn't
    /// told again.
    fn say_broken(&mut self, what: &str, at: Settled, before: &[String]) -> Result<()> {
        let rev = match at {
            Settled::InCommit => "HEAD",
            Settled::Staged => "",
        };
        let broken = self.errors_added(rev, before)?;
        if !broken.is_empty() {
            self.say(
                Tone::Warn,
                format!(
                    "this {what} breaks the plan, though each side was fine:\n{}",
                    listed(&broken)
                ),
            );
            self.say(
                Tone::Note,
                format!("put it right and commit it before you push; `{NAME} check` says when it is"),
            );
        }
        Ok(())
    }

    /// Make the merge commit again with any renumbering in it. After a squash, which
    /// makes none, it's staged with the rest.
    fn settle_merge(&mut self, squash: bool) -> Result<Settled> {
        if git_path("rebase-merge")?.is_dir() {
            return Ok(Settled::InCommit); // a merge that a rebase makes again: it's looked at when that's done
        }
        let (tip, parents) = if squash {
            let message = read_text(&git_path("SQUASH_MSG")?).unwrap_or_default();
            let theirs = message
                .lines()
                .find_map(|l| l.strip_prefix("commit "))
                .and_then(|l| l.split(' ').next())
                .map(str::to_owned);
            let parents = std::iter::once(ask(&["rev-parse", "HEAD"])?).chain(theirs).collect();
            // What's staged, as a commit of it would be.
            (ask(&["write-tree"])?, parents)
        } else {
            let parents: Vec<String> = ask(&["log", "-1", "--format=%P"])?
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            ("HEAD".to_owned(), parents)
        };
        let parents: Vec<&str> = parents.iter().map(String::as_str).collect();
        if parents.len() < 2 {
            if !collisions(self.places_on_disk()).is_empty() {
                self.say(
                    Tone::Warn,
                    format!("two items share an id; renumber one with `{NAME} renumber <file>`"),
                );
            }
            return Ok(Settled::InCommit);
        }
        if is_settled(&tip, &parents, &self.top)? {
            return Ok(Settled::InCommit);
        }
        let head = read_tree(&tip, &self.top)?;
        let base = match parents.as_slice() {
            [ours, theirs] => ask_if(&["merge-base", ours, theirs])
                .lines()
                .next()
                .map(|base| read_tree(base, &self.top))
                .transpose()?,
            _ => None,
        };
        let sides = Sides::merged(
            parents
                .iter()
                .map(|p| read_tree(p, &self.top))
                .collect::<Result<Vec<_>>>()?,
            base,
        );
        let found = self.reconciled(&head, sides)?;
        let renumbering = Renumbering::new(&head, &found.moves, Some(&found.sides));
        let Some(change) = self.stage(&found, &renumbering, squash)? else {
            return Ok(Settled::InCommit);
        };
        let done = format!("{}; {}", why(&found), describe(&found, &renumbering));
        if squash {
            self.say(Tone::Fixed, format!("{done}, staged with the rest."));
            return Ok(Settled::Staged);
        }
        match self.put_in_merge(&change, &parents) {
            Ok(()) => {
                self.say(Tone::Fixed, format!("{done}, in the merge commit."));
                Ok(Settled::InCommit)
            }
            Err(why) => {
                self.say(Tone::Fixed, format!("{done}, staged."));
                self.say(
                    Tone::Warn,
                    format!("the merge commit still has the old ids ({why}): commit what's staged before you push"),
                );
                Ok(Settled::Staged)
            }
        }
    }

    /// Make the merge commit that was just made again, with this change too. `git commit --amend` is refused
    /// while a merge ends, so it's made and the branch moved to it.
    fn put_in_merge(&mut self, change: &Change, parents: &[&str]) -> Result<()> {
        let before = ask(&["rev-parse", "HEAD"])?;
        if pushed(&[&before])? {
            return Err(HookError::Pushed);
        }
        if came_as_it_is() {
            return Err(HookError::MadeElsewhere);
        }
        let scratch = Scratch::new()?;
        let mut blobs = Blobs {
            scratch: &scratch,
            sha: HashMap::new(),
        };
        let after = commit_again(&before, change, parents, |message| message.to_owned(), &mut blobs)?;
        ask(&[
            "update-ref",
            "-m",
            &format!("{NAME}: ids settled in the merge"),
            "HEAD",
            &after,
            &before,
        ])?;
        carry_notes("amend", [(before.as_str(), after.as_str())]);
        self.say_signer(signer(&before), &after);
        Ok(())
    }

    /// The task files that are there, read by name alone.
    fn places_on_disk(&self) -> Vec<String> {
        let mut out = Vec::new();
        for top in [TASKS, ARCHIVE] {
            // A name that isn't UTF-8 is check's to tell of, and passed over here.
            for bucket in fs::read_dir(self.root.join(top)).into_iter().flatten().flatten() {
                let files = fs::read_dir(bucket.path()).into_iter().flatten().flatten();
                let Ok(bucket) = bucket.file_name().into_string() else {
                    continue;
                };
                out.extend(files.filter_map(|f| Some(format!("{top}/{bucket}/{}", f.file_name().into_string().ok()?))));
            }
        }
        out
    }

    /// Move the branch to the same commits with the moves made in each. Gives back where it was, or None if
    /// nothing in them changes.
    fn rewrite_to(
        &mut self,
        onto: &str,
        commits: &[&str],
        from: &HashMap<&str, usize>,
        renumbering: &Renumbering<'_>,
    ) -> Result<Option<String>> {
        let before = ask(&["rev-parse", "HEAD"])?;
        let made = rewrite(onto, commits, from, renumbering, &self.top)?;
        let tip = made.last().cloned().unwrap_or_else(|| before.clone());
        if tip == before {
            return Ok(None);
        }
        self.check_tip(&tip, &before)?;
        ask(&["reset", "--quiet", "--keep", &tip])?;
        carry_notes("rebase", commits.iter().copied().zip(made.iter().map(String::as_str)));
        self.say_signer(signer(&before), &tip);
        Ok(Some(before))
    }

    /// Refuse a rewrite that leaves ids colliding or adds errors the rebase didn't already have.
    fn check_tip(&mut self, tip: &str, before: &str) -> Result<()> {
        let (was, after) = (
            gitlog::tree_blobs(before, &self.top, PLAN_DIR)?,
            gitlog::tree_blobs(tip, &self.top, PLAN_DIR)?,
        );
        if !collisions(after.keys()).is_empty() {
            return Err(HookError::StillCollide);
        }
        let now = self.plan(); // what `before` holds: the working tree was clean, or there'd be no rewrite
        let places: BTreeSet<&String> = was.keys().chain(after.keys()).collect();
        let (there, gone): (Vec<&String>, Vec<&String>) = places
            .into_iter()
            .filter(|p| was.get(*p) != after.get(*p))
            .partition(|p| after.contains_key(*p));
        let names: Vec<&str> = there.iter().filter_map(|p| after.get(*p)).map(String::as_str).collect();
        let held = gitlog::read_objects(&names, &self.top)?;
        let mut overlay: Overlay = there.into_iter().map(|p| Place::from(p.as_str())).zip(held).collect();
        overlay.extend(gone.into_iter().map(|p| (Place::from(p.as_str()), None)));
        let new = new_errors(&now.errors_by_ids(), &now.with_overlay(&overlay).errors_by_ids());
        if !new.is_empty() {
            return Err(HookError::AddsErrors(text::join(new.iter().take(3), "; ")));
        }
        self.say_misfits(&now.with_overlay(&overlay));
        Ok(())
    }

    /// With each id one item's, what two branches say of each other's items may still not fit together.
    fn say_misfits(&mut self, after: &Plan) {
        let new = after.full_report().errors();
        if !new.is_empty() {
            let more = if new.len() > 3 {
                format!("\n  and {} more: {NAME} check", new.len() - 3)
            } else {
                String::new()
            };
            let first = text::join(new.iter().take(3), "\n  ");
            self.say(
                Tone::Warn,
                format!(
                    "each id is one item's again, but the plan has errors, for someone to settle:\n  {first}{more}"
                ),
            );
        }
    }

    /// Renumber in the working tree and stage it: what changed, if anything did. `staged`: what's staged
    /// already is what to renumber, as after a squash.
    fn stage(&mut self, found: &Reconcile, renumbering: &Renumbering<'_>, staged: bool) -> Result<Option<Change>> {
        let by_hand = if found.moves.is_empty() {
            "then look at what speaks of an item that has another id".to_owned()
        } else {
            format!(
                "{NAME} renumber {}",
                text::join(found.moves.iter().map(|m| m.file.name()), " ")
            )
        };
        let held = match Disk::at(&self.root).hold(WAIT) {
            Ok(held) => held,
            Err(busy) => {
                self.say(Tone::Warn, format!("ids collide, and {busy}: {by_hand}"));
                return Ok(None);
            }
        };
        let root = self.root.to_string_lossy();
        let unclean = if staged {
            ask(&["diff", "--name-only", "--", &root])?
        } else {
            ask(&["status", "--porcelain", "--untracked-files=no", "--", &root])?
        };
        if !unclean.is_empty() {
            let why = "has uncommitted changes, so nothing was renumbered; when it's clean";
            self.say(Tone::Warn, format!("ids collide, but {PLAN_DIR}/ {why}: {by_hand}"));
            return Ok(None);
        }
        let plan = self.plan();
        let made = renumber::on_disk(&plan, renumbering)
            .map_err(|e| HookError::from(RenumberError::from(e)))
            .and_then(|(change, notes)| {
                let after = change.apply_ids(&plan, &held)?;
                Ok((change, notes, after))
            });
        let (change, notes, after) = match made {
            Ok(made) => made,
            Err(why) => {
                self.say(Tone::Warn, format!("ids collide, and {why}"));
                return Ok(None);
            }
        };
        // The paths on stdin: thousands of them don't fit on a command line.
        let paths = text::join(
            change
                .files
                .keys()
                .map(|p| format!(":(literal){}", p.on_disk(&self.root).display())),
            "\0",
        );
        git::output_with_input(
            None,
            &["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"],
            Some(paths.as_bytes()),
        )?;
        for note in notes {
            self.say(Tone::Note, note);
        }
        self.say_misfits(&after);
        Ok(Some(change).filter(|c| !c.is_empty()))
    }
}

/// Local branches besides this one that hold rebased commits, or are about to: `git rebase
/// --update-refs` moves the branches of a stack together. Rewriting the commits for this branch alone
/// would leave the others on the old ones.
fn other_branches(first: &str) -> Result<String> {
    let here = ask_if(&["symbolic-ref", "--quiet", "HEAD"]);
    let holding = ask(&[
        "for-each-ref",
        "--format=%(refname)",
        &format!("--contains={first}"),
        "refs/heads",
    ])?;
    let waiting = git_path("rebase-merge")?.join("update-refs"); // a ref, its old commit and its new one, a line each
    let waiting = if waiting.is_file() {
        read_text(&waiting)?
    } else {
        String::new()
    };
    let found: BTreeSet<&str> = holding
        .lines()
        .chain(waiting.lines())
        .filter_map(|l| l.strip_prefix("refs/heads/"))
        .collect();
    Ok(text::join(
        found
            .into_iter()
            .filter(|b| here.strip_prefix("refs/heads/") != Some(*b)),
        ", ",
    ))
}

/// The commits again, on `onto`, with the moves made in each tree and message. `from`: which point of the
/// branch each is from. Those before the first that this changes are as they are.
fn rewrite(
    onto: &str,
    commits: &[&str],
    from: &HashMap<&str, usize>,
    renumbering: &Renumbering<'_>,
    top: &Path,
) -> Result<Vec<String>> {
    let scratch = Scratch::new()?;
    let mut blobs = Blobs {
        scratch: &scratch,
        sha: HashMap::new(),
    };
    let mut made: Vec<String> = Vec::new();
    let mut is_same = true;
    for commit in commits {
        let files = read_tree(commit, top)?;
        let (after, _) = renumbering.made_in(&files).map_err(RenumberError::from)?;
        let change = Change::between(&files, &after, String::new());
        let message = said(&["log", "-1", "--format=%B", commit])?;
        let point = from.get(commit).copied().unwrap_or(usize::MAX);
        if is_same && change.is_empty() && renumbering.message(&message, point) == message {
            made.push((*commit).to_owned());
            continue;
        }
        is_same = false;
        let parent = made.last().map_or(onto, String::as_str).to_owned();
        let again = commit_again(
            commit,
            &change,
            &[&parent],
            |message| renumbering.message(message, point),
            &mut blobs,
        )?;
        made.push(again);
    }
    Ok(made)
}

/// Whether the last commit was only moved to, and so is someone's already: made again, the two would part.
fn came_as_it_is() -> bool {
    ask_if(&["reflog", "-1", "--format=%gs"]).ends_with("Fast-forward")
}

/// Have the notes of commits on those made in their place, if git's settings have it keep them (`notes.rewriteRef`).
fn carry_notes<'c>(by: &str, pairs: impl IntoIterator<Item = (&'c str, &'c str)>) {
    let moved = pairs.into_iter().filter(|(old, new)| old != new);
    let pairs: String = moved.map(|(old, new)| format!("{old} {new}\n")).collect();
    if !pairs.is_empty() {
        // The commits are made by now, and stand without them.
        let _ = git::output_with_input(
            None,
            &["notes", "copy", &format!("--for-rewrite={by}")],
            Some(pairs.as_bytes()),
        );
    }
}

/// What happened to the ids.
fn why(found: &Reconcile) -> String {
    match found.moves.len() {
        0 => "an item has another id".to_owned(),
        1 => "an id was taken".to_owned(),
        _ => "ids were taken".to_owned(),
    }
}

/// What was done about it.
fn describe(found: &Reconcile, renumbering: &Renumbering<'_>) -> String {
    if !found.moves.is_empty() {
        return format!("renumbered {}", moved(&found.moves, &found.ids));
    }
    let followed = renumbering.followed();
    let (some, rest) = (followed.iter().take(3), followed.len().saturating_sub(3));
    let some = text::join(some.map(|(was, now)| format!("{was} → {now}")), ", ");
    format!(
        "what spoke of it follows: {some}{}",
        if rest > 0 {
            format!(", and {rest} more")
        } else {
            String::new()
        }
    )
}

/// The moves, by file when there are a few, and as runs of ids when there are many.
fn moved(moves: &[Move], ids: &Ids) -> String {
    if moves.len() <= 3 {
        return text::join(moves.iter().map(|m| format!("{} → {}", m.file.name(), m.new_id)), ", ");
    }
    let number = |id: &str| ids.number(id).unwrap_or(0);
    let mut sorted: Vec<&Move> = moves.iter().collect();
    sorted.sort_by_key(|m| number(&m.file.id));
    let mut runs: Vec<(&Move, &Move)> = Vec::new();
    for m in sorted {
        match runs.last_mut() {
            Some((_, last))
                if number(&last.file.id) + 1 == number(&m.file.id) && number(&last.new_id) + 1 == number(&m.new_id) =>
            {
                *last = m
            }
            _ => runs.push((m, m)),
        }
    }
    let run = |(first, last): &(&Move, &Move)| {
        if first == last {
            format!("{} → {}", first.file.id, first.new_id)
        } else {
            format!("{}–{} → {}–{}", first.file.id, last.file.id, first.new_id, last.new_id)
        }
    };
    format!("{} items: {}", moves.len(), text::join(runs.iter().map(run), ", "))
}
