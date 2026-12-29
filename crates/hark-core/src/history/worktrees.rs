//! What's under way in a clone's other worktrees, before anything of it is committed.
//!
//! Each worktree has the plan's files as whoever works there has left them, so they say who has what, and nothing else
//! has to be kept: a claim can't outlive its worktree, nor be left by a program that died. What makes two of them take
//! turns is one lock for the clone, held from looking at the others until one's own file is written.

use std::{
    collections::{BTreeSet, HashSet},
    fmt,
    path::{Path, PathBuf},
};

use crate::{
    config::Setting,
    format::docs::resolved,
    format::front::Field,
    format::item::Status,
    format::parse,
    git::{self, GitError},
    history::branches,
    history::gitlog,
    history::trust::{self, Claim},
    plan::{Item, Plan},
    storage::lock::{self, DirLock, LockError},
};

/// Another worktree of this clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Other {
    path: PathBuf,
    /// None if it's on no branch.
    branch: Option<String>,
    head: String,
}

/// Where an item was begun, in another worktree, since that and this one parted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Begun {
    pub status: Status,
    /// The day it says that it was started.
    pub started: Option<String>,
    pub path: PathBuf,
    pub branch: Option<String>,
    /// Whether that's by the word of someone the project trusts: whoever works there, or see `trust`.
    pub is_trusted: bool,
}

/// `is in progress in another worktree, /work/two (branch ana/x), since 2027-02-01`
impl fmt::Display for Begun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let how = match self.status {
            Status::Done => "is finished",
            Status::HandedOff => "is handed off",
            _ => "is in progress",
        };
        write!(f, "{how} in another worktree, {}", self.path.display())?;
        if let Some(branch) = &self.branch {
            write!(f, " (branch {branch})")?;
        }
        match (&self.started, self.status) {
            (Some(day), Status::InProgress) => write!(f, ", since {day}"),
            (_, Status::InProgress) => Ok(()),
            _ => write!(f, ", and that isn't here yet"),
        }
    }
}

/// Where git keeps what it knows of the other worktrees. It's there only if a clone has, or had, any.
fn directory(root: &Path) -> Option<PathBuf> {
    git::common_dir(root)
        .map(|g| g.join("worktrees"))
        .filter(|d| d.is_dir())
}

/// This clone's turn to say who starts what, for as long as it's kept. None where there are no other worktrees, as the
/// plan's own lock is enough then. To be asked for after that one, never before it: each worktree has its own.
pub(crate) fn turn(root: &Path) -> Result<Option<DirLock>, LockError> {
    directory(root).map(|d| lock::acquire(&d, lock::WAIT)).transpose()
}

/// The other worktrees, and the plan's directory within each.
pub(crate) fn others(root: &Path) -> Result<(Vec<Other>, PathBuf), GitError> {
    if directory(root).is_none() {
        return Ok((Vec::new(), PathBuf::new()));
    }
    let listed = git::output(Some(root), &["worktree", "list", "--porcelain"])?;
    let root = resolved(root);
    let mut all: Vec<Other> = listed.split("\n\n").filter_map(read).collect();
    // One may be inside another, and the plan is in the innermost.
    let own = all
        .iter()
        .filter(|o| root.starts_with(&o.path))
        .max_by_key(|o| o.path.components().count())
        .map(|o| o.path.clone());
    let Some(own) = own else {
        return Ok((Vec::new(), PathBuf::new()));
    };
    let plan = root.strip_prefix(&own).map(Path::to_owned).unwrap_or_default();
    all.retain(|o| o.path != own && o.path.join(&plan).is_dir());
    Ok((all, plan))
}

fn read(record: &str) -> Option<Other> {
    let value = |name: &str| record.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(' '));
    let branch = value("branch").map(|b| b.strip_prefix("refs/heads/").unwrap_or(b).to_owned());
    Some(Other {
        path: resolved(Path::new(value("worktree")?)),
        branch,
        head: value("HEAD")?.to_owned(),
    })
}

/// How an item stands in a file, and the day it was started.
fn standing(data: &[u8]) -> Option<(Status, Option<String>)> {
    let front = parse::loosely(data).0;
    let text = |field| front.get(field)?.as_str().map(str::to_owned);
    let status = Status::parse(&text(Field::Status)?)?;
    Some((status, text(Field::Started)))
}

/// Those of these items that were begun there since it and this one parted, each with how. What was so already when
/// they did says nothing: it was here too, and has been changed since.
fn begun_in<'p>(
    here: &Plan,
    plan: &Path,
    other: &Other,
    items: &[&'p Item],
) -> Result<Vec<(&'p Item, Begun)>, GitError> {
    let root = here.root.as_path();
    let there: Vec<(&Item, Status, Option<String>)> = items
        .iter()
        .filter_map(|item| {
            let file = item.place.on_disk(&other.path.join(plan));
            let (status, started) = standing(&std::fs::read(file).ok()?)?;
            status.is_begun().then_some((*item, status, started))
        })
        .collect();
    if there.is_empty() {
        return Ok(Vec::new());
    }
    let parted = parted(root, other);
    let plan = plan.to_string_lossy().replace('\\', "/");
    let gap = if plan.is_empty() { "" } else { "/" };
    let path = |item: &Item| format!("{plan}{gap}{}", item.place.as_str());
    let held_at = |commit: &str| {
        let names: Vec<String> = there.iter().map(|(i, ..)| format!("{commit}:{}", path(i))).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        gitlog::read_objects(&names, root)
    };
    let before = match &parted {
        Some(parted) => held_at(parted)?,
        None => vec![None; there.len()],
    };
    let committed = held_at(&other.head)?;
    let begun = there.into_iter().zip(before.into_iter().zip(committed)).filter_map(
        |((item, status, started), (before, committed))| {
            let status_in = |held: Option<Vec<u8>>| Some(standing(&held?)?.0);
            (status_in(before) != Some(status)).then(|| {
                // What isn't committed was done here.
                let is_trusted =
                    status_in(committed) != Some(status) || is_known(here, parted.as_deref(), other, item, &path(item));
                let begun = Begun {
                    status,
                    started,
                    path: other.path.clone(),
                    branch: other.branch.clone(),
                    is_trusted,
                };
                (item, begun)
            })
        },
    );
    Ok(begun.collect())
}

/// Whether someone the project trusts committed what an item is in another worktree.
fn is_known(plan: &Plan, parted: Option<&str>, other: &Other, item: &Item, path: &str) -> bool {
    let root = plan.root.as_path();
    let since = parted.map(|p| format!("^{p}"));
    let args = ["log", "--format=%H", &other.head].into_iter().chain(since.as_deref());
    let path = format!(":(top,literal){path}");
    let args: Vec<&str> = args.chain(["--", &path]).collect();
    let claims = git::output(Some(root), &args).unwrap_or_default();
    let claims = claims.lines().map(|commit| Claim {
        commit: commit.to_owned(),
        item: item.place.name().to_owned(),
    });
    let claims: BTreeSet<Claim> = claims.collect();
    let branch = other.branch.as_ref().map(|b| format!("refs/heads/{b}"));
    let branch: Vec<&str> = branch.iter().map(String::as_str).collect();
    if !trust::made_here(root, &plan.ids, &branch, &claims).is_empty() {
        return true;
    }
    let commits: BTreeSet<&str> = claims.iter().map(|c| c.commit.as_str()).collect();
    let main = plan.config.text(Setting::BranchesMain);
    branches::any_pushed(root, main, &commits)
}

/// The last commit that both have. None if there's none, as before the first.
fn parted(root: &Path, other: &Other) -> Option<String> {
    let said = git::output(Some(root), &["merge-base", "HEAD", &other.head]).ok()?;
    said.lines().next().map(str::to_owned)
}

/// The other worktrees, read once for all the items that are asked about.
#[derive(Debug)]
pub(crate) struct Elsewhere {
    others: Vec<Other>,
    plan: PathBuf,
}

impl Elsewhere {
    pub fn read(root: &Path) -> Result<Elsewhere, GitError> {
        let (others, plan) = others(root)?;
        Ok(Elsewhere { others, plan })
    }

    /// Where an item was begun, if it was in one of them, by someone the project trusts.
    pub fn begun(&self, plan: &Plan, item: &Item) -> Result<Option<Begun>, GitError> {
        for other in &self.others {
            let begun = begun_in(plan, &self.plan, other, &[item])?.pop();
            if let Some((_, begun)) = begun.filter(|(_, b)| b.is_trusted) {
                return Ok(Some(begun));
            }
        }
        Ok(None)
    }
}

/// All that's to do here and was begun in another worktree. What can't be read is left out: it's for telling of, and
/// whoever starts something looks again.
pub(crate) fn all_begun(plan: &Plan) -> Vec<(&Item, Begun)> {
    let Ok((others, place)) = others(&plan.root) else {
        return Vec::new();
    };
    // Each is a few questions to git, and there may be many.
    let each = git::each_at_once(&others, |other| {
        let parted = parted(&plan.root, other)?;
        let under = place.to_string_lossy();
        let args = ["diff", "--name-only", "--no-renames", "-z", &parted, "--", &under];
        let changed = git::output(Some(&other.path), &args).ok()?;
        let changed: HashSet<&str> = changed.split('\0').filter_map(|p| p.rsplit('/').next()).collect();
        let items: Vec<&Item> = plan
            .items()
            .filter(|i| i.status == Status::Todo && !i.is_milestone() && changed.contains(i.place.name()))
            .collect();
        begun_in(plan, &place, other, &items).ok()
    });
    each.into_iter().flatten().flatten().collect()
}
