//! What the hooks do where the plan is in a format that this version doesn't know, since a plan can be migrated by
//! someone else while this one is still installed. Code must still get through.

use super::{Event, Hook, PLAN_DIR, Result, Tone, Verdict, ask, replaying, trailers};
use crate::{
    config::{self, OtherFormat},
    format::ids::Ids,
    git,
    history::gitlog,
    storage::Disk,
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
            Event::PostCommit => {
                let is_merge = ask(&["log", "-1", "--format=%P"])?.split_whitespace().count() > 1;
                if is_merge {
                    self.say(Tone::Warn, format!("the plan was merged unchecked: {other}"));
                } else if !replaying()? && self.asks_for_something()? {
                    self.say(
                        Tone::Warn,
                        format!("this commit's trailers changed nothing in the plan: {other}"),
                    );
                }
            }
            Event::PostMerge { .. } | Event::PostRewrite { by: "rebase", .. } => {
                self.say(Tone::Warn, format!("the plan was left unchecked: {other}"));
            }
            Event::PostRewrite { .. } | Event::PrepareCommitMsg { .. } | Event::PrePush { .. } => {}
        }
        Ok(Verdict::Proceed)
    }

    /// Whether the last commit has trailers that would have been acted on, or refused.
    fn asks_for_something(&self) -> Result<bool> {
        let config = config::load(Some(&Disk::at(&self.root)), self.env).config;
        let wants = trailers(
            &ask(&["log", "-1", "--format=%B"])?,
            &config,
            &Ids::new(config.id_prefix()),
        );
        Ok(wants.map_or(true, |wants| !wants.is_empty()))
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
