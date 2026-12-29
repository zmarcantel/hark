//! `branch`: start a branch for an item, link one to it, or list branches and their items.

use std::path::Path;

use super::{CliError, Context, Outcome, Result, args::BranchArgs};
use hark_core::{
    NAME,
    change::branch::{ItemBranch, There, current},
    change::ops::{self, EditError},
    change::workspace::Workspace,
    git,
    history::How,
    history::branches,
    history::questions,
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

fn start(c: &mut Context, plan: &Plan, item: &Item, args: &BranchArgs) -> Result<Outcome> {
    let (claims, force) = (!args.no_claim, args.force);
    let branch = ItemBranch::of(plan, item, args.start.as_deref())?;
    // Before anything is changed. It's looked at again as it's claimed.
    if claims && !force {
        branch.check_can_start(plan, item).map_err(|why| match why {
            EditError::Taken { id, why } => {
                let first = format!("{id} {why}; to start it all the same: {NAME} branch --force {id}");
                let said = std::iter::once(&first).chain(&branch.others);
                CliError::Said(text::join(said, "\n"))
            }
            other => CliError::Said(other.to_string()),
        })?;
    }
    branch.switch(&plan.root)?;
    let how = if branch.there == There::Here {
        "switched to "
    } else {
        "created and switched to "
    };
    c.out.line(Line::plain(how).with(Style::BOLD, &branch.name))?;
    branch.others.iter().try_for_each(|o| c.out.note(o))?;
    // An existing branch was claimed when it was made.
    if branch.there != There::No || !claims {
        return Ok(Outcome::Fine);
    }
    let claimed = branch.claim(&mut Workspace::open(&plan.root, &c.env, WAIT), force)?;
    claimed.said.into_iter().try_for_each(|said| c.out.text(said))?;
    let rest = claimed.waits.into_iter().chain(claimed.unassigned);
    rest.into_iter().try_for_each(|said| c.out.dim(said))?;
    Ok(Outcome::Fine)
}

fn or_current(plan: &Plan, branch: Option<&str>) -> Result<String> {
    if let Some(branch) = branch {
        return Ok(branch.to_owned());
    }
    current(plan).map_or_else(
        || {
            said(format!(
                "you're not on a branch; name the branch: {NAME} branch link ID BRANCH"
            ))
        },
        Ok,
    )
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
            let row = match branch.doubt(&item.id) {
                Some(doubt) => row.with(Style::DIM, format!(", {doubt}")),
                None => row,
            };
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
