//! The hooks around one commit: offering trailers, checking them, and acting on them.

use std::{
    collections::{BTreeSet, HashSet},
    fs,
    path::Path,
};

use super::{
    Hook, HookError, OUTDATED, Result, Tone, Verdict, Wanted, ask, ask_if, changes, git_path, in_full, install, names,
    passed_over, read_text, reconcile,
    remake::{put_in, signer},
    replaying, trailers, work_out, write_text,
};
use crate::{
    NAME,
    change::edit::Doc,
    change::ops,
    change::renumber::Filed,
    config::{self, Config},
    format::front::Field,
    format::ids::Ids,
    format::item::{Handle, ItemId, Status},
    format::parse,
    git,
    history::{gitlog, worktrees},
    plan::report::Problem,
    plan::{Item, PLAN_DIR, Plan},
    storage::{Disk, PlanLock, Storage, WAIT, files},
    text,
};

/// What a commit's trailer did to an item.
struct Did {
    item: ItemId,
    /// What the trailer asks for.
    to: Status,
    /// The item's status before that commit, and in it.
    from: Option<Status>,
    left: Option<Status>,
}

/// In-progress items listed in the commit template; more is noise.
const TEMPLATE_LIMIT: usize = 15;

impl Hook<'_> {
    /// Offer trailers in the commit message editor, every one commented out, so using one is
    /// uncommenting a line and a quick save uses none. Only when the message is being written in the
    /// editor: `-m`, merges, squashes and amends already have their message.
    pub(super) fn prepare_commit_msg(&mut self, message: &Path, source: &str) -> Result<()> {
        if !matches!(source, "" | "template") || replaying()? {
            return Ok(());
        }
        // Comment lines only vanish under git's default "strip" cleanup; under any other mode the offer
        // would end up in the commit, so make none.
        if !matches!(
            ask_if(&["config", "--get", "commit.cleanup"]).as_str(),
            "" | "default" | "strip"
        ) {
            return Ok(());
        }
        // The same setting by its two names: git goes by the one said last.
        let said = ask_if(&["config", "--get-regexp", "^core\\.comment(char|string)$"]);
        let char = said
            .lines()
            .last()
            .and_then(|l| l.split_once(' '))
            .map_or("#", |(_, c)| c)
            .to_owned();
        if char == "auto" {
            return Ok(()); // "auto" picks a character per message; play safe
        }
        let lines = template(&self.plan(), &char);
        if lines.is_empty() {
            return Ok(());
        }
        let text = read_text(message)?;
        // `git commit --cleanup=whitespace` isn't in the config, but git's own comment says so.
        if text.contains("will be kept") {
            return Ok(());
        }
        // Above git's own comments, after a blank line, so an uncommented line lands in the trailer
        // block under whatever subject is typed on the first line.
        let block = format!("\n{}\n{char}\n", lines.join("\n"));
        let text = match text.split_once(&format!("\n{char}")) {
            Some((head, rest)) => format!("{}\n{block}{char}{rest}", head.trim_end_matches('\n')),
            None => format!("{}\n{block}", text.trim_end_matches('\n')),
        };
        write_text(message, &text)
    }

    /// Check the trailers. Stopping aborts the commit, and git keeps the message for a retry.
    pub(super) fn commit_msg(&mut self, message: &Path) -> Result<Verdict> {
        if replaying()? {
            // A merge isn't stopped by what its message says. What it means is still written for good.
            if git_path("MERGE_HEAD")?.exists() && !git_path("rebase-merge")?.is_dir() {
                let _ = self.write_ids_in_full(message);
            }
            return Ok(Verdict::Proceed);
        }
        self.write_ids_in_full(message)?;
        match self.check_message(message) {
            Ok(()) => {
                self.say_passed_over(message)?;
                Ok(Verdict::Proceed)
            }
            Err(why) => {
                self.say(Tone::Refused, why.to_string());
                self.say(
                    Tone::Note,
                    format!(
                        "the commit was not made; to retry with your message: git commit -e -F {}",
                        message.display()
                    ),
                );
                Ok(Verdict::Stop)
            }
        }
    }

    /// `Fixes: T12` as `Fixes: T00012`: a message lasts, and a revert, a rebase, and whoever reads the log go by it.
    fn write_ids_in_full(&self, message: &Path) -> Result<()> {
        // One in another encoding would be another message.
        let Ok(text) = fs::read_to_string(message) else {
            return Ok(());
        };
        let config = self.config();
        match in_full(&text, &config, &Ids::new(config.id_prefix()))? {
            Some(full) => write_text(message, &full),
            None => Ok(()),
        }
    }

    /// Git finds trailers only in the last of several paragraphs, and the history is read as git reads it. So a line
    /// anywhere else can't be acted on, and nobody would know.
    fn say_passed_over(&mut self, message: &Path) -> Result<()> {
        let config = self.config();
        for (line, is_first) in passed_over(&read_text(message)?, &config, &Ids::new(config.id_prefix()))? {
            let how = if is_first {
                "write what the commit does first, then an empty line, then this"
            } else {
                "put it at the end, with an empty line before it and only lines like it beside it"
            };
            self.say(
                Tone::Warn,
                format!(
                    "'{line}' changes nothing, as git doesn't take it for a trailer there: {how} (git commit --amend)"
                ),
            );
        }
        Ok(())
    }

    fn check_message(&self, message: &Path) -> Result<()> {
        let config = self.config();
        let wants = trailers(&read_text(message)?, &config, &Ids::new(config.id_prefix()))?;
        let staged = !ask(&["diff", "--cached", "--name-only", "--", &self.root.to_string_lossy()])?.is_empty();
        if wants.is_empty() && !staged {
            return Ok(());
        }
        // Check what is staged, which is what the commit will hold, so unstaged edits can't make a
        // broken plan look fine. Nothing is written, so a refusal leaves nothing behind.
        let now = self.plan();
        let staged_plan = self.plan_at(&now, "")?;
        let plan = staged_plan.as_ref().unwrap_or(&now);
        // With no plan file staged, the commit changes nothing there to check.
        let errors = if staged {
            plan.full_report().errors()
        } else {
            Vec::new()
        };
        if !errors.is_empty() {
            // Only errors this commit adds: one already committed isn't this commit's fault.
            let before: HashSet<Problem> = self
                .plan_at(&now, "HEAD")?
                .as_ref()
                .unwrap_or(&now)
                .full_report()
                .errors()
                .into_iter()
                .collect();
            let new: Vec<Problem> = errors.into_iter().filter(|e| !before.contains(e)).collect();
            if !new.is_empty() {
                return Err(HookError::Breaks(listed(&new)));
            }
        }
        let wanted = changes(plan, &wants)?;
        self.check_free(&now, &wanted, &ask(&["var", "GIT_AUTHOR_IDENT"])?)?;
        for want in &wants {
            if let Some(commit) = want
                .as_of
                .iter()
                .find(|c| gitlog::in_history(&self.top, c, None).is_none())
            {
                return Err(HookError::NoCommit {
                    trailer: want.trailer.clone(),
                    item: want.item.clone(),
                    commit: commit.clone(),
                });
            }
        }
        let paths = self.files_of(&wanted);
        if !paths.is_empty() {
            let unstaged = ask(&[&["diff", "--name-only", "--"], strs(&paths).as_slice()].concat())?;
            let unstaged = self.not_just_status(&unstaged, "");
            if !unstaged.is_empty() {
                return Err(HookError::Unstaged(names(&unstaged)));
            }
        }
        work_out(plan, &wanted, None).map(drop)
    }

    /// Of these files, a line each, those with more changed since `rev`, or since they were staged if it's
    /// empty, than where the item stands and, if nobody had it, who has. `hark status` leaves that much unstaged,
    /// and a commit that finishes the item says it too, so it goes along. Anything else is someone's edit, to be left out.
    fn not_just_status(&self, listed: &str, rev: &str) -> String {
        let is_status = |path: &&str| {
            let was = gitlog::read_objects(&[&format!("{rev}:{path}")], &self.top)
                .ok()?
                .pop()??;
            let (mut was, now) = (
                Doc::of_bytes(&was)?,
                Doc::of_bytes(&fs::read(self.top.join(path)).ok()?)?,
            );
            let mut now = now;
            was.put_in_shape();
            now.put_in_shape();
            for field in [Field::Status, Field::Started, Field::Finished].map(Field::name) {
                was.put_lines(field, now.lines_of(field));
            }
            let who = Field::Assignees.name();
            if was.lines_of(who).is_empty() {
                was.put_lines(who, now.lines_of(who));
            }
            Some(was.front() == now.front() && was.body == now.body)
        };
        let others = listed.lines().filter(|path| !is_status(path).unwrap_or(false));
        text::join(others, "\n")
    }

    fn files_of(&self, wanted: &[Wanted<'_>]) -> Vec<String> {
        wanted
            .iter()
            .map(|w| w.item.place.on_disk(&self.root).to_string_lossy().into_owned())
            .collect()
    }

    /// Apply the trailers and amend the commit to include the plan update. A post-commit hook can't
    /// stop the commit, so problems are reported and the plan is left as it was.
    pub(super) fn post_commit(&mut self) -> Result<()> {
        clear_old_notes();
        if replaying()? {
            if git_path("CHERRY_PICK_HEAD")?.is_file() && !git_path("rebase-merge")?.is_dir() {
                self.say_collisions("this cherry-pick");
            }
            return Ok(());
        }
        if ask(&["log", "-1", "--format=%P", &self.commit])?
            .split_whitespace()
            .count()
            > 1
        {
            // A merge that stopped on a conflict ends with this commit, and post-merge never runs.
            return self.post_merge(false);
        }
        if let Err(why) = self.act_on_commit() {
            self.say(Tone::Warn, format!("{why}; the commit stands without the plan update"));
        }
        Ok(())
    }

    fn act_on_commit(&mut self) -> Result<()> {
        let config = self.config();
        let ids = Ids::new(config.id_prefix());
        let message = ask(&["log", "-1", "--format=%B", &self.commit])?;
        let reverted: Vec<&str> = gitlog::reverts(&message).collect();
        if !reverted.is_empty() {
            // What each marked done is worked out before the plan is held.
            let did = reverted
                .iter()
                .flat_map(|sha| self.did(sha, &config, &ids))
                .filter(|did| did.to == Status::Done);
            let finished: Vec<ItemId> = did
                .filter(|did| did.from != Some(Status::Done))
                .map(|did| did.item)
                .collect();
            let held = Disk::at(&self.root).hold(WAIT)?;
            self.reopen(&finished, &held)?;
            self.say_collisions("this revert");
            return Ok(());
        }
        self.act_on_trailers(&message)
    }

    /// Make the changes that the commit's message asks for, in it.
    pub(super) fn act_on_trailers(&mut self, message: &str) -> Result<()> {
        let config = self.config();
        let wants = trailers(message, &config, &Ids::new(config.id_prefix()))?;
        if wants.is_empty() {
            return Ok(());
        }
        // Held until it's in the commit, so that nobody's edit goes in with it.
        let held = Disk::at(&self.root).hold(WAIT)?;
        let plan = self.plan();
        let _turn = worktrees::turn(&self.root)?; // until it's written
        let wanted = changes(&plan, &wants)?;
        self.check_free(&plan, &wanted, &ask(&["log", "-1", "--format=<%ae>", &self.commit])?)?;
        let author = self.author(&plan)?;
        let by = author.clone().filter(|who| !plan.is_gone(who));
        let Some(amended) = self.put_in_commit(&plan, &wanted, by.clone(), &held)? else {
            return Ok(());
        };
        let starts = |item: &Item, to: Status| to == Status::InProgress && ops::is_free(&plan, item);
        let summary = text::join(
            wanted.iter().map(|Wanted { item, status, to }| match &by {
                _ if *status == Status::HandedOff => format!("{} handed to {}", item.id, text::join(to, ", ")),
                Some(who) if starts(item, *status) => format!("{} {status} and assigned to {who}", item.id),
                _ => format!("{} {status}", item.id),
            }),
            ", ",
        );
        if by.is_none() && plan.people.is_some() && wanted.iter().any(|w| starts(w.item, w.status)) {
            let why = match &author {
                Some(who) => format!("people.yml says {who} has left"),
                None => "no one in people.yml has the email of this commit's author".to_owned(),
            };
            self.say(Tone::Hint, format!("assigned to nobody: {why}"));
        }
        if amended {
            self.say(Tone::Done, format!("{summary}; added to this commit"));
        } else {
            self.say(
                Tone::Warn,
                format!("{summary}; the files are changed, but amending the commit failed"),
            );
        }
        // Old hooks run whichever hark there is now, so it can tell. Where theirs ran twice, that was said of it.
        let is_said = self.theirs_saw && install::is_after_theirs()?;
        if !is_said && install::is_outdated(&self.root) {
            self.say(Tone::Hint, OUTDATED);
        }
        Ok(())
    }

    /// Refuse to start what someone other than the commit's author has, or another worktree. `author`: with their email
    /// between angle brackets. What's in progress in the files here was started already, whatever is staged.
    fn check_free(&self, plan: &Plan, wanted: &[Wanted<'_>], author: &str) -> Result<()> {
        let starting = wanted.iter().filter(|w| w.status == Status::InProgress);
        let items: Vec<&Item> = starting
            .filter_map(|w| plan.get(&w.item.id))
            .filter(|i| i.status != Status::InProgress)
            .collect();
        let email = author.split_once('<').and_then(|(_, rest)| rest.split_once('>'));
        let people = plan.people.as_ref();
        let author = email.and_then(|(email, _)| people?.with_email(email.trim()));
        Ok(ops::check_free(plan, &items, author.as_ref())?)
    }

    /// Whoever wrote the last commit, if people.yml has them: it may be another's, committed for them.
    fn author(&self, plan: &Plan) -> Result<Option<Handle>> {
        let email = ask(&["log", "-1", "--format=%ae", &self.commit])?;
        Ok(plan.people.as_ref().and_then(|p| p.with_email(email.trim())))
    }

    /// Make the changes in the plan's files, all or none, and amend the commit with them: whether that
    /// worked, or None if there was nothing to change.
    fn put_in_commit(
        &mut self,
        plan: &Plan,
        wanted: &[Wanted<'_>],
        by: Option<Handle>,
        held: &PlanLock,
    ) -> Result<Option<bool>> {
        if wanted.is_empty() {
            return Ok(None);
        }
        // An item whose file holds changes the last commit doesn't: amending it in would take them
        // along. commit-msg checks this too, but `--no-verify` skips that.
        let paths = self.files_of(wanted);
        let changed = ask(&[&["diff", "--name-only", "HEAD", "--"], strs(&paths).as_slice()].concat())?;
        let changed = self.not_just_status(&changed, "HEAD");
        if !changed.is_empty() {
            return Err(HookError::Uncommitted(names(&changed)));
        }
        let change = work_out(plan, wanted, by)?;
        if change.is_empty() {
            return Ok(None);
        }
        change.apply(plan, held)?;
        if let Some(hint) = &change.hint {
            self.say(Tone::Note, hint);
        }
        let files: Vec<String> = change
            .files
            .keys()
            .map(|place| place.on_disk(&self.root).to_string_lossy().into_owned())
            .collect();
        let remade = match put_in(&self.commit, &strs(&files), &self.top) {
            Ok(remade) => remade,
            Err(why) => {
                self.say(Tone::Note, why.to_string());
                return Ok(Some(false));
            }
        };
        self.say_signer(signer(&remade.before), &remade.after);
        if self.theirs_saw {
            // Theirs have been told of a commit that's gone.
            self.tell_theirs(&remade)?;
            if install::is_after_theirs()? {
                self.say(
                    Tone::Hint,
                    format!("your own post-commit hook ran twice: run {NAME} hooks install again, and it runs once"),
                );
            }
        }
        Ok(Some(true))
    }

    /// What a commit's trailers say it did, to which items here: the ids are read as they were in it.
    fn did(&self, commit: &str, config: &Config, ids: &Ids) -> Vec<Did> {
        let message = ask_if(&["log", "-1", "--format=%B", commit]);
        let wants = trailers(&message, config, ids).unwrap_or_default();
        let wants: Vec<(ItemId, Status)> = wants.into_iter().filter_map(|w| Some((w.item, w.status?))).collect();
        let asked: Vec<(&str, ItemId)> = wants.iter().map(|(id, _)| (commit, id.clone())).collect();
        let files = gitlog::files_with(&self.top, PLAN_DIR, ids, &asked).unwrap_or_default();
        let plan = self.plan();
        let status = |rev: &str, id: &ItemId, files: &[String]| -> Option<Status> {
            let [file] = files else { return None };
            let held = ask(&["show", &format!("{rev}:{PLAN_DIR}/tasks/{}", ids.place(id, file))]).ok()?;
            Status::parse(parse::split(&held).ok()?.0.get(Field::Status)?.as_str()?)
        };
        let did = wants.iter().zip(&files).filter_map(|((id, to), files)| {
            let item = plan.names().meant(id, files)?;
            Some(Did {
                item,
                to: *to,
                from: status(&format!("{commit}^"), id, files),
                left: status(commit, id, files),
            })
        });
        did.collect()
    }

    /// After `git commit --amend`: what the trailers of the commit that it replaces did, and the new one's
    /// don't say, is put back as it was before.
    pub(super) fn amended(&mut self, before: &str) -> Result<()> {
        if replaying()? {
            return Ok(());
        }
        let config = self.config();
        let ids = Ids::new(config.id_prefix());
        let said: HashSet<ItemId> = self
            .did("HEAD", &config, &ids)
            .into_iter()
            .map(|did| did.item)
            .collect();
        let undo: Vec<Did> = self
            .did(before, &config, &ids)
            .into_iter()
            .filter(|did| !said.contains(&did.item))
            .collect();
        if undo.is_empty() {
            return Ok(());
        }
        // A hand-off changed who has it too, and wrote a line: whoever took it back knows what's to be said.
        let (handed, undo): (Vec<Did>, Vec<Did>) = undo.into_iter().partition(|did| did.to == Status::HandedOff);
        if !handed.is_empty() {
            let which = text::join(handed.iter().map(|did| &did.item), ", ");
            self.say(
                Tone::Warn,
                format!("the commit no longer says that it handed off {which}, but it still does: check who has it"),
            );
        }
        let held = Disk::at(&self.root).hold(WAIT)?;
        let plan = self.plan();
        // Only what that commit changed, and nobody has since.
        let was = |did: &Did| did.from.filter(|from| *from != did.to && did.left == Some(did.to));
        let wanted = undo
            .iter()
            .filter_map(|did| Some((plan.get(&did.item).filter(|i| i.status == did.to)?, was(did)?)));
        let wanted: Vec<Wanted<'_>> = wanted.map(|(item, status)| Wanted::to_be(item, status)).collect();
        let each = text::join(
            wanted.iter().map(|w| format!("{} is back to {}", w.item.id, w.status)),
            "; ",
        );
        match self.put_in_commit(&plan, &wanted, None, &held) {
            Ok(None) => {}
            Ok(Some(true)) => self.say(Tone::Done, format!("{each}: the commit no longer says otherwise")),
            Ok(Some(false)) => self.say(
                Tone::Warn,
                format!("{each}; the files are changed, but amending the commit failed"),
            ),
            Err(why) => {
                let which = text::join(wanted.iter().map(|w| &w.item.id), ", ");
                self.say(
                    Tone::Warn,
                    format!("{why}; the commit no longer says that it changed {which}, so check their status"),
                );
            }
        }
        Ok(())
    }

    /// After a rebase: git runs no check on a message that was changed in one, so say what it claims to have
    /// finished and hasn't.
    pub(super) fn say_unfinished(&mut self, olds: &[String], news: &[String]) -> Result<()> {
        let config = self.config();
        let ids = Ids::new(config.id_prefix());
        let messages = |commits: &[String]| -> Result<Vec<String>> {
            let input: String = commits.iter().flat_map(|c| [c, "\n"]).collect();
            let format = format!("--format={}%x00", gitlog::TRAILERS_FORMAT);
            let said = git::output_with_input(
                None,
                &["log", "--no-walk=unsorted", "--stdin", &format],
                Some(input.as_bytes()),
            )?;
            Ok(said.split(gitlog::RECORD).map(|m| m.trim().to_owned()).collect())
        };
        let finishes = |message: &str| -> Vec<ItemId> {
            let wants = trailers(&format!("x\n\n{message}\n"), &config, &ids).unwrap_or_default();
            wants
                .into_iter()
                .filter(|w| w.status == Some(Status::Done))
                .map(|w| w.item)
                .collect()
        };
        let mut added: Vec<ItemId> = Vec::new();
        for (old, new) in messages(olds)?
            .iter()
            .zip(&messages(news)?)
            .filter(|(old, new)| old != new)
        {
            let before = finishes(old);
            added.extend(finishes(new).into_iter().filter(|id| !before.contains(id)));
        }
        if added.is_empty() {
            return Ok(());
        }
        let plan = self.plan();
        let mut open: Vec<&ItemId> = added
            .iter()
            .filter_map(|id| plan.get(id))
            .filter(|i| i.is_open())
            .map(|i| &i.id)
            .collect();
        open.dedup();
        if !open.is_empty() {
            let (which, all) = (text::join(&open, ", "), text::join(&open, " "));
            self.say(
                Tone::Warn,
                format!("a commit you reworded now says it finishes {which}, which a rebase doesn't do: {NAME} status done {all}"),
            );
        }
        Ok(())
    }

    /// The plan's errors in a commit that are in none of these.
    pub(super) fn errors_added(&self, rev: &str, before: &[String]) -> Result<Vec<Problem>> {
        let now = self.plan();
        let errors = |rev: &str| -> Result<Vec<Problem>> {
            let plan = self.plan_at(&now, rev)?;
            Ok(plan.as_ref().unwrap_or(&now).full_report().errors())
        };
        let mut new = errors(rev)?;
        for rev in before {
            if new.is_empty() {
                break;
            }
            let there: HashSet<Problem> = errors(rev)?.into_iter().collect();
            new.retain(|e| !there.contains(e));
        }
        Ok(new)
    }

    /// Before a push: whether what would go out has two items of one id, or a plan that can't be read, that
    /// isn't there already.
    ///
    /// `unread`: the plan in the working tree is in another format, so that what's pushed can't be told from it.
    pub(super) fn pre_push(&mut self, pushing: &str, unread: bool) -> Result<Verdict> {
        let mut doubled: BTreeSet<String> = BTreeSet::new();
        let mut broken: Vec<Problem> = Vec::new();
        for line in pushing.lines() {
            let mut words = line.split(' ');
            let (_, Some(local), _, remote) = (
                words.next(),
                words.next(),
                words.next(),
                words.next().unwrap_or_default(),
            ) else {
                continue;
            };
            let is_none = |sha: &str| sha.bytes().all(|b| b == b'0');
            if is_none(local) {
                continue; // a branch being deleted
            }
            let is_here = |sha: &str| git::succeeds(None, &["cat-file", "-e", &format!("{sha}^{{commit}}")]);
            if !is_here(local) {
                continue; // a tag of something else than a commit, which has no plan
            }
            if let Some(other) = self.format_at(local)? {
                if self.pushes_plan_changes(local, remote, &other)? {
                    return Ok(Verdict::Stop);
                }
                continue;
            }
            let pairs = |rev: &str| -> Result<BTreeSet<String>> {
                let groups = reconcile::collisions(gitlog::tree_blobs(rev, &self.top, PLAN_DIR)?.keys());
                Ok(groups
                    .into_iter()
                    .map(|(id, files)| format!("{id}: {}", text::join(files.iter().map(Filed::name), " and ")))
                    .collect())
            };
            let found = pairs(local)?;
            // What the remote has already: the branch as it is there, or for a new one, the commits it starts from
            // that are on a remote. So too where someone has pushed since the last fetch, and it's not known here.
            let there: Vec<String> = if !is_none(remote) && is_here(remote) {
                vec![remote.to_owned()]
            } else {
                let listed = ask(&["rev-list", "--boundary", local, "--not", "--remotes"])?;
                if listed.is_empty() {
                    continue; // a tag or a branch on a commit that a remote has: nothing new goes out
                }
                let starts = listed.lines().filter_map(|l| l.strip_prefix('-'));
                starts.map(str::to_owned).collect()
            };
            let had: BTreeSet<String> = there.iter().flat_map(|rev| pairs(rev).unwrap_or_default()).collect();
            let new: BTreeSet<String> = found.difference(&had).cloned().collect();
            if new.is_empty() && !unread {
                let more = self.errors_added(local, &there)?;
                broken.extend(more.into_iter().filter(|e| !broken.contains(e)).collect::<Vec<_>>());
            }
            doubled.extend(new);
        }
        if doubled.is_empty() {
            if broken.is_empty() {
                return Ok(Verdict::Proceed);
            }
            let what = "the plan can't be read in what you're pushing, and nothing was pushed";
            self.say(Tone::Refused, format!("{what}:\n{}", listed(&broken)));
            self.say(
                Tone::Note,
                format!("put it right and commit it, then push again; `{NAME} check` says when it is"),
            );
            return Ok(Verdict::Stop);
        }
        let all = text::join(doubled.iter().take(10).map(|d| format!("  {d}")), "\n");
        let what = "two items have one id in what you're pushing, and nothing was pushed";
        self.say(Tone::Refused, format!("{what}:\n{all}"));
        let how = format!(
            "commit the renumbering if it's staged, or give the one that isn't pushed another id: {NAME} renumber <file>"
        );
        self.say(Tone::Note, how);
        Ok(Verdict::Stop)
    }

    /// A revert undoes a commit, so the work that commit finished is unfinished again. The plan change
    /// was amended into that commit, so the revert has usually put the status back already; if not, as
    /// when the status was set in another commit, set it here, and say so either way.
    fn reopen(&mut self, finished: &[ItemId], held: &PlanLock) -> Result<()> {
        let mut ids: Vec<&ItemId> = Vec::new();
        finished.iter().for_each(|id| {
            if !ids.contains(&id) {
                ids.push(id)
            }
        });
        if ids.is_empty() {
            return Ok(());
        }
        let plan = self.plan();
        let still_done = ids
            .iter()
            .filter_map(|i| plan.get(i))
            .filter(|i| i.status == Status::Done);
        let still_done: Vec<Wanted<'_>> = still_done.map(|i| Wanted::to_be(i, Status::InProgress)).collect();
        match self.put_in_commit(&plan, &still_done, None, held) {
            Err(why) => {
                let first = still_done.first().map(|w| w.item.id.as_str()).unwrap_or_default();
                let how = format!("{NAME} status in-progress {first}");
                self.say(
                    Tone::Warn,
                    format!("{why}; this reverts the commit that finished it, so reopen it: {how}"),
                );
                return Ok(());
            }
            Ok(Some(false)) => {
                let which = text::join(still_done.iter().map(|w| &w.item.id), ", ");
                self.say(
                    Tone::Warn,
                    format!("{which} reopened, but amending the commit failed; the files are changed"),
                );
                return Ok(());
            }
            Ok(_) => {}
        }
        let after = self.plan();
        let back = |id: &&ItemId| match after.get(id)?.status {
            Status::InProgress => Some(format!("{id} is back in progress")),
            Status::Todo => Some(format!("{id} is back to todo")),
            _ => None,
        };
        let reopened: Vec<String> = ids.iter().filter_map(back).collect();
        if !reopened.is_empty() {
            let them = if reopened.len() == 1 { "it" } else { "them" };
            self.say(
                Tone::Done,
                format!("{}: this reverts the commit that finished {them}", reopened.join("; ")),
            );
        }
        Ok(())
    }

    /// A revert can undo a renumbering along with what it was committed with, which gives two items one
    /// id again, and a cherry-pick can bring an item whose id is taken. Git runs no check on either, so it's said here, with how to put it right.
    fn say_collisions(&mut self, what: &str) {
        for error in self.plan().duplicates() {
            self.say(Tone::Warn, format!("after {what}, two items share an id: {error}"));
        }
    }
}

fn strs(all: &[String]) -> Vec<&str> {
    all.iter().map(String::as_str).collect()
}

/// The trailers to offer, in sections, all commented out:
///
/// ```text
/// Suggested    for the items this branch is for: Starts if not started, else Refs
/// Possible     the other step for them: Fixes, to finish one with this commit
/// Your other work in progress, to finish with Fixes (everyone's, when hark can't tell you)
/// ```
///
/// The names are the plan's: whichever trailer sets each status.
fn template(plan: &Plan, char: &str) -> Vec<String> {
    let trailers = plan.config.trailers();
    let named = |effect: Option<Status>, fallback: &str| {
        text::capitalized(
            trailers
                .iter()
                .find(|(_, e)| *e == effect)
                .map_or(fallback, |(name, _)| name),
        )
    };
    let (start, done, mention) = (
        named(Some(Status::InProgress), "starts"),
        named(Some(Status::Done), "fixes"),
        named(None, "refs"),
    );
    let offered = plan.config.flag(config::Setting::BranchesTrailer);
    let branch = plan.branches().filter(|_| offered).and_then(|b| b.current());
    let for_branch: Vec<&Item> = branch
        .into_iter()
        .flat_map(|b| b.items.keys())
        .filter_map(|i| plan.get(i))
        .filter(|i| i.is_open())
        .collect();
    let me = plan.me().ok();
    let mine = |it: &Item| me.as_ref().is_none_or(|me| plan.involves(it, me));
    let started = plan
        .in_order()
        .filter(|i| i.status.is_under_way() && !i.is_milestone())
        // What's been handed to someone else is theirs to finish.
        .filter(|i| i.status == Status::InProgress || me.as_ref().is_none_or(|me| plan.is_for(i, me)));
    let others: Vec<&Item> = started
        .filter(|i| mine(i) && !for_branch.iter().any(|b| b.row == i.row))
        .collect();
    if for_branch.is_empty() && others.is_empty() {
        return Vec::new();
    }
    let mentions = text::join(
        trailers
            .iter()
            .filter(|(_, e)| e.is_none())
            .map(|(n, _)| format!("{}:", text::capitalized(n))),
        " and ",
    );
    let mentions = if mentions.is_empty() {
        ".".to_owned()
    } else {
        format!(", {mentions} only mention it.")
    };
    let mut lines = vec![format!(
        "{char} {NAME}: uncomment the lines you want. {done}: marks an item done, {start}: in progress{mentions}"
    )];
    if let Some(branch) = branch.filter(|_| !for_branch.is_empty()) {
        lines.extend([
            char.to_owned(),
            format!("{char} Suggested, for this branch ({}):", branch.name),
        ]);
        for item in &for_branch {
            let to_start = matches!(item.status, Status::Todo | Status::HandedOff);
            let trailer = if to_start { &start } else { &mention };
            lines.extend([
                format!("{char}   {}", item.shown()),
                format!("{char} {trailer}: {}", item.id),
            ]);
        }
        lines.extend([char.to_owned(), format!("{char} Possible, if this commit finishes it:")]);
        lines.extend(for_branch.iter().map(|i| format!("{char} {done}: {}", i.id)));
    }
    if !others.is_empty() {
        let heading = match (me.is_some(), for_branch.is_empty()) {
            (true, _) => "Your other work in progress",
            (false, false) => "Other work in progress",
            (false, true) => "Work in progress",
        };
        lines.extend([char.to_owned(), format!("{char} {heading}:")]);
        for item in others.iter().take(TEMPLATE_LIMIT) {
            // The title goes on its own line: a trailer holds ids only, so a typo can't slip through.
            lines.extend([
                format!("{char}   {}", item.shown()),
                format!("{char} {done}: {}", item.id),
            ]);
        }
        if others.len() > TEMPLATE_LIMIT {
            lines.push(format!(
                "{char} … and {} more in progress: {NAME} next",
                others.len() - TEMPLATE_LIMIT
            ));
        }
    }
    lines
}

/// Problems for a message, a line each, and how many more there are.
pub(super) fn listed(problems: &[Problem]) -> String {
    const SHOWN: usize = 10;
    let mut lines: Vec<String> = problems.iter().take(SHOWN).map(|e| format!("  {e}")).collect();
    if problems.len() > SHOWN {
        lines.push(format!("  and {} more", problems.len() - SHOWN));
    }
    lines.join("\n")
}

/// Commits that came to nothing after commit-msg leave its note behind: see `install`.
fn clear_old_notes() {
    let notes = ask(&["rev-parse", "--git-dir"])
        .ok()
        .and_then(|dir| fs::read_dir(dir).ok());
    for note in notes.into_iter().flatten().flatten() {
        let is_note = note.file_name().to_string_lossy().starts_with("hark-commit.");
        let age = || note.metadata().ok()?.modified().ok()?.elapsed().ok();
        if is_note && age().is_some_and(|age| age.as_secs() > 60 * 60) {
            let _ = files::remove_own(&note.path());
        }
    }
}
