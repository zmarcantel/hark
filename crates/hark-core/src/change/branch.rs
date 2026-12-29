//! Starting a branch for an item: which one it is, going to it, and claiming the item there.

use std::{path::Path, sync::Arc};

use thiserror::Error;

use crate::{
    NAME,
    change::ops::{self, EditError},
    change::request::{Assign, ItemChange, Items, Refused, Reply, Who},
    change::workspace::Workspace,
    config::Setting,
    format::item::{ItemId, Role, Status},
    git::{self, GitError},
    people::{Person, me_from},
    plan::{Item, Plan},
    text,
};

#[derive(Debug, Error)]
pub enum StartError {
    #[error("{id} is {status}; reopen it first if there's more to do: {NAME} status todo {id}")]
    Closed { id: ItemId, status: Status },
    #[error("'{0}' isn't a name git allows for a branch; check branches.pattern in the config")]
    BadName(String),
    #[error(
        "{name} exists already, so --from can't apply; switch to it with: git switch {}",
        text::quoted(name)
    )]
    Exists { name: String },
    #[error("git couldn't switch to {name}: {said}")]
    Refused { name: String, said: String },
    #[error(transparent)]
    Git(#[from] GitError),
    #[error("the branch is ready, but {0} isn't in the plan on it, so it wasn't claimed")]
    NotThere(ItemId),
    #[error("the branch is ready, but {id} couldn't be claimed: {why}")]
    NotClaimed { id: ItemId, why: Box<Refused> },
}

type Result<T> = std::result::Result<T, StartError>;

/// Where a branch is already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum There {
    No,
    Here,
    /// Pushed from another clone: git makes one that follows it.
    Pushed,
}

/// The branch that an item would have.
#[derive(Debug, Clone)]
pub struct ItemBranch {
    pub item: ItemId,
    /// The item's file, as its id may be another's on another branch.
    file: String,
    pub name: String,
    pub there: There,
    from: Option<String>,
    /// What others have for the item, in words.
    pub others: Vec<String>,
}

/// What claiming an item did.
#[derive(Debug)]
pub struct Claimed {
    /// `T00001 is assigned to ana and in progress; staged, for your first commit`, if anything changed.
    pub said: Option<String>,
    /// What it still waits for.
    pub waits: Option<String>,
    /// Why it's assigned to nobody.
    pub unassigned: Option<String>,
}

fn succeeds(root: &Path, args: &[&str]) -> bool {
    git::succeeds(Some(root), args)
}

/// Whether just one remote has a branch of this name, as of the last fetch: of several, git can't tell which is meant.
fn remote_has(plan: &Plan, name: &str) -> bool {
    let pattern = format!("refs/remotes/*/{name}");
    git::output(Some(&plan.root), &["for-each-ref", "--format=x", &pattern]).is_ok_and(|s| s.lines().count() == 1)
}

/// The branch that's checked out, if one is.
pub fn current(plan: &Plan) -> Option<String> {
    let name = git::output(Some(&plan.root), &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok()?;
    Some(name.trim().to_owned()).filter(|name| !name.is_empty())
}

impl ItemBranch {
    /// `from`: where a new one is to start, if not from what's checked out.
    pub fn of(plan: &Plan, item: &Item, from: Option<&str>) -> Result<ItemBranch> {
        if !item.is_open() {
            return Err(StartError::Closed {
                id: item.id.clone(),
                status: item.status,
            });
        }
        let name = name_for(plan, item)?;
        let here = ["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}")];
        let there = if succeeds(&plan.root, &here) {
            There::Here
        } else if from.is_none() && remote_has(plan, &name) {
            There::Pushed
        } else {
            There::No
        };
        Ok(ItemBranch {
            item: item.id.clone(),
            file: item.name().to_owned(),
            others: others(plan, item, &name, there),
            name,
            there,
            from: from.map(str::to_owned),
        })
    }

    /// Whether whoever asks can start the item, where that's a part of it: what's there was claimed when it was made.
    pub fn check_can_start(&self, plan: &Plan, item: &Item) -> std::result::Result<(), EditError> {
        match self.there {
            There::No => ops::check_can_start(plan, item),
            There::Here | There::Pushed => Ok(()),
        }
    }

    /// Go to it, making it if it isn't there. What git refuses changes nothing.
    pub fn switch(&self, root: &Path) -> Result<()> {
        let mut args = vec!["switch"];
        match (self.there, self.from.as_deref()) {
            (There::Here, Some(_)) => {
                return Err(StartError::Exists {
                    name: self.name.clone(),
                });
            }
            (There::Here, None) => args.push(&self.name),
            (There::Pushed, _) => args.extend(["--guess", &self.name]),
            (There::No, from) => {
                args.extend(["--create", &self.name]);
                args.extend(from);
            }
        }
        let done = git::run(Some(root), &args, None)?;
        if !done.status.success() {
            return Err(StartError::Refused {
                name: self.name.clone(),
                said: String::from_utf8_lossy(&done.stderr).trim().to_owned(),
            });
        }
        Ok(())
    }

    /// The new branch's first edits, staged for its first commit: you're assigned, and it's in progress. Anyone already
    /// assigned stays. `space` has the plan as that branch has it, which needn't be the one it was started from.
    pub fn claim(&self, space: &mut Workspace, force: bool) -> Result<Claimed> {
        let plan = Arc::clone(space.plan());
        let Some(item) = plan.get(&self.item).filter(|i| i.name() == self.file) else {
            return Err(StartError::NotThere(self.item.clone()));
        };
        let path = plan.path(item).to_string_lossy().into_owned();
        let me = plan.me();
        let mut done = Vec::new();
        let mut waits = None;
        let clean = git::output(Some(&plan.root), &["status", "--porcelain", "--", &path]).is_ok_and(|s| s.is_empty());
        let failed = |why: Refused| StartError::NotClaimed {
            id: item.id.clone(),
            why: Box::new(why),
        };
        // First, as another worktree may have started it meanwhile, and then nothing here is changed.
        if item.status == Status::Todo {
            let request = ItemChange::Status {
                status: Status::InProgress.word().to_owned().into(),
                cascade: false,
                answers: Vec::new(),
                on: None,
                // Who has it was seen to before.
                assign: Assign::AsItIs,
                force,
            }
            .to(Items::from(item));
            if let Reply::Done(did) = space.apply(&request).map_err(failed)? {
                waits = did.change.hint;
            }
        }
        let new = me.as_ref().ok();
        if let Some(me) = new.filter(|me| !item.assignees.contains(me) && !plan.is_gone(me)) {
            let who = Who::Change {
                add: me.to_string().into(),
                remove: String::new().into(),
            };
            let role = Role::Assignee;
            let request = ItemChange::People { role, who }.to(Items::from(item));
            space.apply(&request).map_err(failed)?;
            let others = text::join(&item.assignees, ", ");
            let with = if others.is_empty() {
                others
            } else {
                format!(" with {others}")
            };
            done.push(format!("assigned to {me}{with}"));
        }
        if item.status == Status::Todo {
            done.push("in progress".to_owned());
        }
        let said = (!done.is_empty()).then(|| {
            // Staged, so the first commit takes it along: left unstaged, a commit that says `Fixes:` this
            // item would be refused for it. Only when the claim is all that's changed in the file.
            let staged = clean && succeeds(&plan.root, &["add", "--", &path]);
            let then = if staged {
                "staged, for your first commit"
            } else {
                "commit it with your first change"
            };
            format!("{} is {}; {then}", item.id, done.join(" and "))
        });
        Ok(Claimed {
            said,
            waits,
            unassigned: me.err().map(|why| format!("not assigned to anyone: {why}")),
        })
    }
}

/// Branches for the item that aren't this one.
fn others(plan: &Plan, item: &Item, name: &str, there: There) -> Vec<String> {
    let all = plan.branches().into_iter().flat_map(|b| b.for_item(&item.id));
    let begun = all.filter(|b| b.begun().chain(b.maybe_begun()).any(|i| *i == item.id));
    let is_it = |other: &str| other == name || there == There::Pushed && other.ends_with(&format!("/{name}"));
    begun
        .filter(|b| !is_it(&b.name))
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
        .collect()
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
        return Err(StartError::BadName(name));
    }
    Ok(name)
}
