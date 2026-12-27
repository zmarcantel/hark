//! `branch`: start a branch for an item, link one to it, or list branches and their items.

use std::{path::Path, sync::Arc};

use super::{CliError, Context, Outcome, Result, args::BranchArgs};
use hark_core::{
    NAME,
    change::ops::{self, EditError},
    change::request::{Assign, ItemChange, Items, Reply, Who},
    change::workspace::Workspace,
    config::Setting,
    format::item::{Role, Status},
    git,
    history::How,
    history::branches,
    history::questions,
    people::{Person, me_from},
    plan::{Item, Plan},
    show::style::{Line, Style},
    storage::WAIT,
    text,
};

/// How a branch is for an item, in words.
pub(super) fn how(how: How) -> &'static str {
    match how {
        How::Name => "named for it",
        How::Trailer => "a commit's trailer",
        How::Link => "linked",
        How::Status => "sets its status",
    }
}

fn said<T>(why: impl Into<String>) -> Result<T> {
    Err(CliError::Said(why.into()))
}

pub(super) fn branch(c: &mut Context, args: &BranchArgs) -> Result<Outcome> {
    let plan = c.valid(c.plan_as_it_is()?)?;
    let words: Vec<&str> = args.words.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] => list(c, &plan, args.all),
        ["link", id] => link(c, &plan, id, None),
        ["link", id, branch] => link(c, &plan, id, Some(branch)),
        ["unlink", id] => unlink(c, &plan, id, None),
        ["unlink", id, branch] => unlink(c, &plan, id, Some(branch)),
        [id] if !matches!(*id, "link" | "unlink") => start(c, &plan, ops::item(&plan, id)?, args),
        _ => said(format!("{NAME} branch [ID | link ID [BRANCH] | unlink ID [BRANCH]]")),
    }
}

fn succeeds(root: &Path, args: &[&str]) -> bool {
    git::succeeds(Some(root), args)
}

/// Whether just one remote has a branch of this name, as of the last fetch: of several, git can't tell which is meant.
fn remote_has(plan: &Plan, name: &str) -> bool {
    let pattern = format!("refs/remotes/*/{name}");
    git::output(Some(&plan.root), &["for-each-ref", "--format=x", &pattern]).is_ok_and(|s| s.lines().count() == 1)
}

fn start(c: &mut Context, plan: &Plan, item: &Item, args: &BranchArgs) -> Result<Outcome> {
    let (from, claims, force) = (args.start.as_deref(), !args.no_claim, args.force);
    if !item.is_open() {
        return said(format!(
            "{} is {}; reopen it first if there's more to do: {NAME} status todo {}",
            item.id, item.status, item.id
        ));
    }
    let name = name_for(plan, item)?;
    let exists = succeeds(
        &plan.root,
        &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}")],
    );
    // Pushed from another clone: git makes one that follows it.
    let is_pushed = !exists && from.is_none() && remote_has(plan, &name);
    // Before anything is changed. It's looked at again as it's claimed.
    if claims && !force && !exists && !is_pushed {
        ops::check_can_start(plan, item).map_err(|why| match why {
            EditError::Taken { id, why } => CliError::Said(format!(
                "{id} {why}; to start it all the same: {NAME} branch --force {id}"
            )),
            other => CliError::Said(other.to_string()),
        })?;
    }
    let others: Vec<String> = plan
        .branches()
        .into_iter()
        .flat_map(|b| b.for_item(&item.id))
        .filter(|b| b.begun().any(|i| *i == item.id))
        .filter(|b| b.name != name && !(is_pushed && b.name.ends_with(&format!("/{name}"))))
        .map(|b| {
            let local = if b.remote {
                b.name.split_once('/').map_or(b.name.as_str(), |(_, rest)| rest)
            } else {
                &b.name
            };
            let state = b.state(&plan.zone);
            format!(
                "{} is for {} too ({state}); to go on with it: git switch {}",
                b.name,
                item.id,
                text::quoted(local)
            )
        })
        .collect();
    let mut args = vec!["switch"];
    match (exists, from) {
        (true, Some(_)) => {
            return said(format!(
                "{name} exists already, so --from can't apply; switch to it with: git switch {}",
                text::quoted(&name)
            ));
        }
        (true, None) => args.push(&name),
        (false, None) if is_pushed => args.extend(["--guess", &name]),
        (false, from) => {
            args.extend(["--create", &name]);
            args.extend(from);
        }
    }
    let done = git::run(Some(&plan.root), &args, None)?;
    if !done.status.success() {
        return said(format!(
            "git couldn't switch to {name}: {}",
            String::from_utf8_lossy(&done.stderr).trim()
        ));
    }
    let how = if exists {
        "switched to "
    } else {
        "created and switched to "
    };
    c.out.line(Line::plain(how).with(Style::BOLD, &name))?;
    others.iter().try_for_each(|o| c.out.note(o))?;
    // An existing branch was claimed when it was made.
    if exists || is_pushed || !claims {
        Ok(Outcome::Fine)
    } else {
        claim(c, plan, item, force)
    }
}

/// The new branch's first edits, staged for its first commit: you're assigned, and it's in progress.
/// Anyone already assigned stays. To the plan as that branch has it, which needn't be the one it was
/// started from.
fn claim(c: &mut Context, started_from: &Plan, item: &Item, force: bool) -> Result<Outcome> {
    let mut space = Workspace::open(&started_from.root, &c.env, WAIT);
    let plan = Arc::clone(space.plan());
    let Some(item) = plan.get(&item.id).filter(|i| i.name() == item.name()) else {
        return said(format!(
            "the branch is ready, but {} isn't in the plan on it, so it wasn't claimed",
            item.id
        ));
    };
    let (id, path) = (item.id.clone(), plan.path(item).to_string_lossy().into_owned());
    let (assignees, status) = (item.assignees.clone(), item.status);
    let me = plan.me();
    let mut done = Vec::new();
    let mut waits = None;
    let clean = git::output(Some(&plan.root), &["status", "--porcelain", "--", &path]).is_ok_and(|s| s.is_empty());
    let failed = |why: String| CliError::Said(format!("the branch is ready, but {id} couldn't be claimed: {why}"));
    // First, as another worktree may have started it meanwhile, and then nothing here is changed.
    if status == Status::Todo {
        let status = Status::InProgress.word().to_owned();
        let request = ItemChange::Status {
            status: status.into(),
            cascade: false,
            answers: Vec::new(),
            on: None,
            // Who has it was seen to above.
            assign: Assign::AsItIs,
            force,
        }
        .to(Items::from(item));
        let reply = space.apply(&request).map_err(|e| failed(e.to_string()))?;
        if let Reply::Done(did) = reply {
            waits = did.change.hint;
        }
    }
    if let Some(me) = me
        .as_ref()
        .ok()
        .filter(|me| !assignees.contains(me) && !plan.is_gone(me))
    {
        let who = Who::Change {
            add: me.to_string().into(),
            remove: String::new().into(),
        };
        let request = ItemChange::People {
            role: Role::Assignee,
            who,
        }
        .to(Items::from(item));
        space.apply(&request).map_err(|e| failed(e.to_string()))?;
        let others = text::join(&assignees, ", ");
        let with = if others.is_empty() {
            others
        } else {
            format!(" with {others}")
        };
        done.push(format!("assigned to {me}{with}"));
    }
    if status == Status::Todo {
        done.push("in progress".to_owned());
    }
    if !done.is_empty() {
        // Staged, so the first commit takes it along: left unstaged, a commit that says `Fixes:` this
        // item would be refused for it. Only when the claim is all that's changed in the file.
        let staged = clean && succeeds(&plan.root, &["add", "--", &path]);
        let then = if staged {
            "staged, for your first commit"
        } else {
            "commit it with your first change"
        };
        c.out.text(format!("{id} is {}; {then}", done.join(" and ")))?;
    }
    if let Some(waits) = waits {
        c.out.dim(waits)?;
    }
    if let Err(why) = me {
        c.out.dim(format!("not assigned to anyone: {why}"))?;
    }
    Ok(Outcome::Fine)
}

fn name_for(plan: &Plan, item: &Item) -> Result<String> {
    let pattern = plan.config.text(Setting::BranchesPattern).unwrap_or_default();
    let me = if pattern.contains("{me}") {
        plan.me().map_or_else(
            |_| me_from(&*plan.history, Person::default()).handle,
            |me| me.to_string(),
        )
    } else {
        String::new()
    };
    let name = pattern
        .replace("{id}", &item.id)
        .replace("{slug}", item.slug())
        .replace("{me}", &me);
    // Without a handle, `{me}/` leaves an empty part; drop it rather than make a name git refuses.
    let name = text::join(name.split('/').filter(|p| !p.is_empty()), "/")
        .trim_matches('-')
        .to_owned();
    if !succeeds(&plan.root, &["check-ref-format", "--branch", &name]) {
        return said(format!(
            "'{name}' isn't a name git allows for a branch; check branches.pattern in the config"
        ));
    }
    Ok(name)
}

fn or_current(plan: &Plan, branch: Option<&str>) -> Result<String> {
    if let Some(branch) = branch {
        return Ok(branch.to_owned());
    }
    match git::output(Some(&plan.root), &["symbolic-ref", "--quiet", "--short", "HEAD"]) {
        Ok(name) if !name.trim().is_empty() => Ok(name.trim().to_owned()),
        _ => said(format!(
            "you're not on a branch; name the branch: {NAME} branch link ID BRANCH"
        )),
    }
}

fn link(c: &mut Context, plan: &Plan, id: &str, branch: Option<&str>) -> Result<Outcome> {
    let item = ops::item(plan, id)?;
    let branch = or_current(plan, branch)?;
    // A branch here or on a remote; a tag or a commit isn't one, and the link would never show.
    let is = |kind: &str| {
        succeeds(
            &plan.root,
            &["show-ref", "--verify", "--quiet", &format!("refs/{kind}/{branch}")],
        )
    };
    if !is("heads") && !is("remotes") {
        return said(format!("there's no branch {branch}"));
    }
    let already = if branches::link(&plan.root, &branch, &item.id)? {
        ""
    } else {
        " already"
    };
    c.out.text(format!("{branch} is for {}{already}", item.id))?;
    Ok(Outcome::Fine)
}

fn unlink(c: &mut Context, plan: &Plan, id: &str, branch: Option<&str>) -> Result<Outcome> {
    let item = ops::item(plan, id)?;
    let branch = or_current(plan, branch)?;
    c.out.text(if branches::unlink(&plan.root, &branch, &item.id)? {
        format!("{branch} is no longer linked to {}", item.id)
    } else {
        format!(
            "{branch} wasn't linked to {}; only links can be undone, not names or trailers",
            item.id
        )
    })?;
    Ok(Outcome::Fine)
}

/// That there are more branches than one run reads, so not all that they begin is known yet.
pub(super) fn say_unread(c: &mut Context, plan: &Plan) -> Result<()> {
    let unread = plan.branches().map_or(0, |b| b.unread);
    if unread > 0 {
        let more = if unread == 1 {
            "1 branch".to_owned()
        } else {
            format!("{unread} branches")
        };
        c.err.warning(format!(
            "{more} still to be read, the oldest: each run goes on with them"
        ))?;
    }
    Ok(())
}

fn list(c: &mut Context, plan: &Plan, everything: bool) -> Result<Outcome> {
    let Some(branches) = plan.branches() else {
        return match plan.history.branches(plan.known()) {
            Err(why) => said(format!("can't read the branches: {why}")),
            Ok(_) => said("no branches to read: there's no main branch (set branches.main)"),
        };
    };
    if let Some(problem) = &branches.links_problem {
        c.out.warning(problem)?;
    }
    say_unread(c, plan)?;
    let shown: Vec<_> = branches
        .all
        .iter()
        .filter(|b| everything || !b.items.is_empty() || b.current)
        .collect();
    let window = plan.config.window_days();
    if shown.is_empty() {
        c.out.text(format!(
            "no branch with a commit in the last {window} days is for an item"
        ))?;
        return Ok(Outcome::Fine);
    }
    let rest = format!(
        " with a commit in the last {window} days, measured from {}",
        branches.main
    );
    c.out.line(Line::styled(Style::BOLD, "Branches").and(rest))?;
    c.out.blank()?;
    let asked = questions::perhaps_done(plan);
    for branch in shown {
        let mark = if branch.current {
            Line::styled(Style::GOOD, "* ")
        } else {
            Line::plain("  ")
        };
        c.out.line(
            mark.with(Style::BOLD, &branch.name)
                .and("  ")
                .with(Style::DIM, branch.state(&plan.zone)),
        )?;
        // An id that looks like one of ours, in a name, may be for an item that isn't.
        for (item, why) in branch.items.iter().filter_map(|(id, why)| Some((plan.get(id)?, why))) {
            let row = Line::plain(format!("    {} {}  ", item.id, item.shown()))
                .with(Style::DIM, format!("{}, {}", item.status, how(*why)));
            let asks = asked.iter().any(|(i, b)| i.row == item.row && *b == branch.name);
            let hint = if asks {
                format!("  merged: done? {NAME} status done {}", item.id)
            } else {
                String::new()
            };
            c.out.line(row.with(Style::WARNING, hint))?;
        }
        if branch.items.is_empty() {
            c.out.dim(format!(
                "    no item: {NAME} branch link ID {}",
                text::quoted(&branch.name)
            ))?;
        }
    }
    Ok(Outcome::Fine)
}
