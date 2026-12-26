//! What the hooks do where they can't work on the plan: it's in a format that this version doesn't know, since it can be
//! migrated by someone else while this one is still installed; or a sparse checkout leaves some of it out. Code must
//! still get through.

use std::fmt::Display;

use super::{Event, Hook, PLAN_DIR, Result, Tone, Verdict, ask, read_text, replaying, trailers};
use crate::{
    config::{self, OtherFormat},
    format::ids::Ids,
    git,
    history::gitlog,
    text,
};

impl Hook<'_> {
    /// Let through whatever doesn't write to the plan, and say what isn't done for it.
    pub(super) fn without_the_plan(&mut self, event: &Event<'_>, other: &OtherFormat) -> Result<Verdict> {
        match event {
            Event::CommitMsg { message } => {
                let root = self.root.to_string_lossy();
                if replaying()? || ask(&["diff", "--cached", "--name-only", "--", &root])?.is_empty() {
                    return Ok(Verdict::Proceed);
                }
                self.say(Tone::Refused, format!("this commit changes the plan, and {other}"));
                self.say(
                    Tone::Note,
                    format!(
                        "the commit was not made; without what's under {PLAN_DIR}/ it can be: git commit -e -F {}",
                        message.display()
                    ),
                );
                return Ok(Verdict::Stop);
            }
            _ => self.say_not_done(event, other)?,
        }
        Ok(Verdict::Proceed)
    }

    /// The same where only some of the plan is checked out, or none. What a trailer asks for can't be told to be right
    /// without the rest: an item may wait for one that isn't here. The commit isn't made yet, so it's refused, rather
    /// than say later that nothing was done.
    pub(super) fn without_all_of_it(&mut self, event: &Event<'_>) -> Result<Verdict> {
        let how = git::CHECK_OUT_THE_PLAN;
        let why =
            format!("this sparse checkout leaves out some of the plan; `{how}` at the top of the repository adds it");
        match event {
            Event::CommitMsg { message } => {
                if replaying()? || !self.asks_for_something(&read_text(message)?) {
                    return Ok(Verdict::Proceed);
                }
                self.say(Tone::Refused, format!("a trailer here changes the plan, and {why}"));
                self.say(
                    Tone::Note,
                    format!(
                        "the commit was not made; to retry with your message: git commit -e -F {}",
                        message.display()
                    ),
                );
                return Ok(Verdict::Stop);
            }
            // It needs only what git has.
            Event::PrePush { pushing } => return self.pre_push(pushing, true),
            // With none of it here, merges are of code, and saying this each time would only be noise.
            Event::PostMerge { .. } | Event::PostRewrite { .. } if !self.root.is_dir() => {
                if matches!(event, Event::PostMerge { .. }) {
                    self.say_undone(&why)?;
                }
            }
            _ => self.say_not_done(event, &why)?,
        }
        Ok(Verdict::Proceed)
    }

    fn say_undone(&mut self, why: &dyn Display) -> Result<()> {
        if !replaying()? && self.asks_for_something(&ask(&["log", "-1", "--format=%B"])?) {
            self.say(
                Tone::Warn,
                format!("this commit's trailers changed nothing in the plan: {why}"),
            );
        }
        Ok(())
    }

    fn say_not_done(&mut self, event: &Event<'_>, other: &dyn Display) -> Result<()> {
        match event {
            Event::PostCommit => {
                let is_merge = ask(&["log", "-1", "--format=%P"])?.split_whitespace().count() > 1;
                if is_merge {
                    self.say(Tone::Warn, format!("the plan was merged unchecked: {other}"));
                } else {
                    self.say_undone(other)?;
                }
            }
            Event::PostMerge { .. } | Event::PostRewrite { by: "rebase", .. } => {
                self.say(Tone::Warn, format!("the plan was left unchecked: {other}"));
            }
            Event::PostRewrite { .. }
            | Event::PrepareCommitMsg { .. }
            | Event::CommitMsg { .. }
            | Event::PrePush { .. } => {}
        }
        Ok(())
    }

    /// Whether a message has trailers that would have been acted on, or refused.
    fn asks_for_something(&self, message: &str) -> bool {
        let config = self.config();
        let wants = trailers(message, &config, &Ids::new(config.id_prefix()));
        wants.map_or(true, |wants| wants.iter().any(|w| w.status.is_some()))
    }

    /// Why the plan in a commit can't be read, if it says that it's in another format.
    pub(super) fn format_at(&self, rev: &str) -> Result<Option<OtherFormat>> {
        let names = config::REPO_FILES.map(|name| format!("{rev}:{PLAN_DIR}/{name}"));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut held = gitlog::read_objects(&names, &self.top)?.into_iter();
        Ok(OtherFormat::told_by(|_| held.next().flatten()).filter(OtherFormat::is_named))
    }

    /// Whether what's to be pushed has commits of its own that change the plan, which nothing here can check. If so,
    /// says so. What came from a remote was checked by whoever pushed it, and a merge of that changes nothing itself.
    pub(super) fn pushes_plan_changes(&mut self, local: &str, remote: &str, other: &OtherFormat) -> Result<bool> {
        let mut args = vec![
            "log",
            "--full-history",
            "--no-merges",
            "--format=%h",
            local,
            "--not",
            "--remotes",
        ];
        if git::succeeds(Some(&self.top), &["cat-file", "-e", &format!("{remote}^{{commit}}")]) {
            args.push(remote);
        }
        args.extend(["--", PLAN_DIR]);
        let new = git::output(Some(&self.top), &args)?;
        let new: Vec<&str> = new.lines().collect();
        if new.is_empty() {
            return Ok(false);
        }
        let some = text::join(new.iter().take(5), ", ");
        self.say(
            Tone::Refused,
            format!(
                "{} you're pushing changed the plan ({some}), and nothing was pushed: {other}",
                text::count(new.len(), "commit")
            ),
        );
        Ok(true)
    }
}
