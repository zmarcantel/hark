//! Branches, and the items they're for.
//!
//! Nothing about branches is written in the plan: a branch is local, short-lived, and named however
//! its author likes, so the plan would only collect stale names. Instead, which items a branch is for
//! is worked out from git, four ways:
//!
//! - an id in its name, such as `ana/T0A3F1-retry-sync`, in any case;
//! - a trailer, such as `Refs: T0A3F1`, on a commit of its own: one that isn't on the main branch;
//! - a link someone made with `hark branch link`, for a branch named neither way. Links are yours
//!   alone, never shared;
//! - what its own commits did to the item's status in the plan's files.
//!
//! The last also settles whether the branch has begun the item, whichever way says that it's for it: what a branch
//! says of an item itself goes before what its name suggests. Only its own commits are asked. How the branch differs
//! from main would blame it for what main has done since they parted. What this clone doesn't have, being shallow or
//! partial, isn't fetched, and isn't taken for "no" either: then the other ways are all there is.
//!
//! Whether to go by any of this is another matter: a branch may be anyone's. See `trust`.
//!
//! Scanning every branch of a large repository on every command would be slow, so the result is kept
//! per clone, under `.git/hark/`, by each branch's tip. While that stays, a branch is read again only once
//! main has some of its commits. A branch's roots tell when: those of its commits that have all their parents on
//! main. Main can't take in any of the others without one of these, so what's new on main says it, however many
//! branches there are. If main was rewritten, all are read again.
//!
//! Only branches with a commit in the last `branches.window_days` are looked at; older ones are taken as
//! abandoned or long merged. A branch is read only as far as where it left main, and all that have to be are read
//! in one `git log`, the newest first, and no more than so many in one run.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    NAME,
    config::Setting,
    format::front::Field,
    format::ids::Ids,
    format::item::{ItemId, Status},
    format::parse,
    format::place::TASKS,
    format::yaml::Value,
    git::{self, GitError},
    history::followed::Names,
    history::gitlog::{self, RECORD, TRAILERS_FORMAT, field, ids_in, trailer_lines},
    history::trust::{self, Claim, Remotes},
    history::{Ahead, Branch, Branches, History, How, Known, Made},
    storage::files,
    storage::lock,
};

/// What GitHub calls its merge queue's branches: each is main with what's next in it.
const QUEUED: &str = "/gh-readonly-queue/";
const ORIGIN: &str = "origin";
const MAIN_NAMES: [&str; 3] = ["main", "master", "trunk"];

#[derive(Debug, Error)]
pub enum BranchError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error("branches.main is {0}, but there's no such branch")]
    NoSuchMain(String),
    #[error("links are kept in {path}, which can't be written: {source}")]
    Links { path: PathBuf, source: io::Error },
    #[error("{0} is damaged, so {NAME} can't tell which branches you linked; delete it to start again")]
    Damaged(PathBuf),
}

/// A branch as git lists it.
struct Ref<'g> {
    name: &'g str,
    tip: &'g str,
    upstream: &'g str,
    symref: &'g str,
    head: bool,
}

/// How long to wait for another command to write what it found of branches: it's a moment's work.
const REMEMBER: Duration = Duration::from_secs(1);
/// How many branches one run reads: a second's work or so. The next one goes on from there.
const AT_ONCE: usize = 5000;
/// How many plans' settings to remember what branches said by: a repository may hold several, and its worktrees differ.
const SETTINGS: usize = 8;

/// What's remembered of branches.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Remembered {
    /// Where history is cut off, in a shallow clone: it moves with no tip moving.
    shallow: String,
    /// The refs as they were when what's not trusted was last looked for on the project's remote.
    #[serde(default)]
    looked_at: String,
    /// What each plan's settings made of them, the last used first.
    by: Vec<(String, HashMap<String, Scan>)>,
}

impl Remembered {
    fn read(path: &Path) -> Remembered {
        fs::read(path)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    /// Those by these settings. That a branch once had commits of its own can't be worked out again when main has
    /// them, so it holds whichever settings it was seen with.
    fn scans(&self, settings: &str) -> HashMap<String, Scan> {
        let mut out = self
            .by
            .iter()
            .find(|(s, _)| s == settings)
            .map(|(_, scans)| scans.clone())
            .unwrap_or_default();
        for (name, scan) in self
            .by
            .iter()
            .filter(|(s, _)| s != settings)
            .flat_map(|(_, scans)| scans)
            .filter(|(_, s)| s.had_own)
        {
            let unread = || Scan {
                main_tip: String::new(),
                items: BTreeMap::new(),
                named: BTreeSet::new(),
                set: BTreeMap::new(),
                handed: BTreeMap::new(),
                who: BTreeMap::new(),
                made: BTreeMap::new(),
                roots: BTreeSet::new(),
                claims: BTreeSet::new(),
                trusted: BTreeSet::new(),
                ..scan.clone()
            };
            let ours = out.entry(name.clone()).or_insert_with(unread);
            ours.had_own |= ours.tip == scan.tip;
        }
        out
    }
}

/// What a branch's own commits said, while its tip and main's were these.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Scan {
    tip: String,
    main_tip: String,
    ahead: usize,
    /// Ever seen with commits of its own, so that reaching 0 means merged.
    had_own: bool,
    /// The items that its commits' trailers name, and whether any does more than mention it.
    items: BTreeMap<Meant, bool>,
    /// Those that its own name does.
    named: BTreeSet<Meant>,
    /// The status it leaves each item with, of those whose status its own commits changed.
    #[serde(default)]
    set: BTreeMap<Meant, Status>,
    /// Of those that it leaves handed off, to whom.
    #[serde(default)]
    handed: BTreeMap<Meant, Vec<String>>,
    /// Who has each of those whose status it set.
    #[serde(default)]
    who: BTreeMap<Meant, Vec<String>>,
    /// The items that its own commits made, by their files.
    #[serde(default)]
    made: BTreeMap<Meant, Made>,
    /// Those of its own commits whose parents are all on main.
    #[serde(default)]
    roots: BTreeSet<String>,
    /// Which commits say that it's for an item: those that changed the item's status, or name it to do more than
    /// mention it, and for what the branch's own name says, its roots with no item.
    #[serde(default)]
    claims: BTreeSet<Claim>,
    /// Those that someone the project trusts made. It stays so once it's known: git's log forgets.
    #[serde(default)]
    trusted: BTreeSet<Claim>,
    /// A remote's that was fetched from something other than a branch.
    #[serde(default)]
    is_no_branch: bool,
}

impl Scan {
    /// Whether anyone who's trusted says that it's for an item, or with none, gave the branch its name.
    fn is_trusted(&self, item: &str) -> bool {
        self.trusted.iter().any(|c| c.item == item)
    }

    fn unsettled(&self) -> impl Iterator<Item = &Claim> {
        let claims = self.claims.iter().filter(|_| self.ahead > 0);
        claims.filter(|c| !self.trusted.contains(c) && !self.is_trusted(&c.item))
    }
}

/// What was new on a remote's main, while its tip and what's checked out were these.
#[derive(Debug, Serialize, Deserialize)]
struct News {
    here: String,
    there: String,
    commits: usize,
    items: usize,
    /// How it leaves each item whose status it changed, by its file.
    left: BTreeMap<Meant, Left>,
    #[serde(default)]
    made: BTreeMap<Meant, Made>,
}

/// When main set items back to do, up to a tip of its.
#[derive(Debug, Serialize, Deserialize)]
struct SetBack {
    /// Which plan of the repository it's for, and where the clone's history ends.
    of: String,
    /// From when on, in seconds.
    since: i64,
    main_tip: String,
    at: BTreeMap<Meant, i64>,
}

/// How a branch leaves an item: its status, and who it's assigned to.
pub(crate) type Left = (Status, Vec<String>);

/// What a commit named: the name of the file that had that id there, or the id alone if none did.
type Meant = String;

fn meant(id: ItemId, files: Vec<String>) -> Meant {
    let mut files = files.into_iter();
    files
        .next()
        .filter(|_| files.next().is_none())
        .unwrap_or_else(|| id.to_string())
}

fn short(name: &str) -> &str {
    name.strip_prefix("refs/heads/")
        .or_else(|| name.strip_prefix("refs/remotes/"))
        .unwrap_or(name)
}

/// The branches of the repository a plan is in, read with its settings: None with no main branch to tell a
/// branch's own commits by.
pub fn read(root: &Path, history: &dyn History, plan: Known<'_>) -> Result<Option<Branches>, BranchError> {
    let trailers: BTreeMap<String, bool> = plan
        .config
        .trailers()
        .into_iter()
        .map(|(name, effect)| (name, effect.is_some()))
        .collect();
    let scanner = Scanner {
        top: root,
        ids: plan.ids,
        trailers,
        history,
        names: plan.names,
    };
    scanner.read(plan.config.text(Setting::BranchesMain), plan.config.window_days())
}

/// The main branch's last commit as others have it: a remote's, or the local one if it isn't what's checked
/// out, whose ids are what's being settled.
pub(crate) fn main_elsewhere(top: &Path, main: Option<&str>) -> Option<String> {
    let listed = list(top).ok()?;
    let refs: Vec<Ref<'_>> = listed.lines().filter_map(read_ref).collect();
    let main = main_ref(main, &refs, top, None).ok()??;
    let remote = refs
        .iter()
        .find(|r| !main.upstream.is_empty() && r.name == main.upstream);
    remote.or(Some(main).filter(|m| !m.head)).map(|r| r.tip.to_owned())
}

/// The same, by name: what others call main, or main here if nobody else has it; and the local main if it's
/// what's checked out, with nothing else to go by.
pub(crate) fn main_line(top: &Path, main: Option<&str>) -> Option<(String, String)> {
    let listed = list(top).ok()?;
    let refs: Vec<Ref<'_>> = listed.lines().filter_map(read_ref).collect();
    let main = main_ref(main, &refs, top, None).ok()??;
    let remote = refs
        .iter()
        .find(|r| !main.upstream.is_empty() && r.name == main.upstream);
    remote
        .or(Some(main))
        .map(|r| (short(r.name).to_owned(), r.tip.to_owned()))
}

/// Whether a branch of the project's own remote has any of these commits.
pub(crate) fn any_pushed(top: &Path, main: Option<&str>, commits: &BTreeSet<&str>) -> bool {
    let Ok(listed) = list(top) else {
        return false;
    };
    let refs: Vec<Ref<'_>> = listed.lines().filter_map(read_ref).collect();
    let remotes = Remotes::read(top);
    let Ok(Some(main)) = main_ref(main, &refs, top, Some(&remotes)) else {
        return false;
    };
    let held: Vec<&str> = projects(main, &refs, &remotes).into_iter().collect();
    trust::pushed(top, commits, &held).is_ok_and(|found| !found.is_empty())
}

/// Without their dates, or whether what they track is gone: git opens every commit for either.
fn list(top: &Path) -> Result<String, GitError> {
    let fields = ["%(refname)", "%(objectname)", "%(upstream)", "%(symref)", "%(HEAD)"];
    let format = format!("--format={}", fields.join(field()));
    git::output(Some(top), &["for-each-ref", &format, "refs/heads", "refs/remotes"])
}

struct Scanner<'p> {
    top: &'p Path,
    ids: &'p Ids,
    /// The trailers that name items, in lower case, and whether each does more than mention one.
    trailers: BTreeMap<String, bool>,
    history: &'p dyn History,
    /// The plan's files now.
    names: &'p Names,
}

impl Scanner<'_> {
    fn git(&self, args: &[&str]) -> Result<String, GitError> {
        git::output(Some(self.top), args)
    }

    fn read(&self, main: Option<&str>, window_days: i64) -> Result<Option<Branches>, BranchError> {
        let (listed, remotes) = git::at_once(|| list(self.top), || Remotes::read(self.top));
        let listed = listed?;
        let refs: Vec<Ref<'_>> = listed.lines().filter_map(read_ref).collect();
        let Some(main) = main_ref(main, &refs, self.top, Some(&remotes))? else {
            return Ok(None);
        };
        let projects = projects(main, &refs, &remotes);
        let others = besides_main(main, &refs);
        let (links, links_problem) = match Links::load(self.top) {
            Ok(links) => (links, None),
            Err(e) => (Links::default(), Some(e.to_string())),
        };
        let cutoff = Timestamp::now()
            .as_second()
            .saturating_sub(window_days.saturating_mul(86_400));
        let dates = self.dates(&others)?;
        let when = |r: &Ref<'_>| dates.get(r.tip).copied().unwrap_or_default();
        let mut recent: Vec<&Ref<'_>> = others
            .iter()
            .copied()
            .filter(|r| when(r) >= cutoff || links.0.contains_key(short(r.name)))
            .collect();
        recent.sort_by_key(|r| (!r.head, Reverse(when(r)), r.name));
        let (scans, unread) = self.scans(main.tip, &recent, &others, &projects, &listed)?;
        let there: HashSet<&str> = refs.iter().map(|r| r.name).collect();
        let is_gone = |name: &str| match name {
            "" => false,
            branch if branch.starts_with("refs/heads/") || branch.starts_with("refs/remotes/") => {
                !there.contains(branch)
            }
            other => self.git(&["rev-parse", "--verify", "--quiet", other]).is_err(),
        };
        let mut all: Vec<Branch> = recent
            .iter()
            .filter_map(|r| {
                // What another branch of its name was says nothing of this one.
                let scan = scans.get(r.name).filter(|s| s.tip == r.tip)?;
                let is_projects = projects.contains(r.name) && !scan.is_no_branch;
                Some(self.branch(r, scan, &links, when(r), is_gone(r.upstream), is_projects))
            })
            .collect();
        self.put_back(main.tip, &mut all);
        all.sort_by(|a, b| {
            (b.current, b.when)
                .cmp(&(a.current, a.when))
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(Some(Branches {
            main: short(main.name).to_owned(),
            ahead: self.ahead(main, &refs, &projects),
            all,
            links_problem,
            unread,
            older: others.len().saturating_sub(recent.len()),
        }))
    }

    /// What the project's own remote has on main that isn't here. It's kept until either moves.
    fn ahead(&self, main: &Ref<'_>, refs: &[Ref<'_>], projects: &HashSet<&str>) -> Option<Ahead> {
        let is_it = |r: &&Ref<'_>| projects.contains(r.name) && (r.name == main.name || r.name == main.upstream);
        let there = refs.iter().find(is_it)?;
        let here = match refs.iter().find(|r| r.head) {
            Some(current) => current.tip.to_owned(),
            None => self
                .git(&["rev-parse", "--verify", "--quiet", "HEAD"])
                .ok()?
                .trim()
                .to_owned(),
        };
        if here == there.tip {
            return None;
        }
        let path = git::cache_dir(self.top).ok()?.join("ahead.json");
        let kept = fs::read(&path)
            .ok()
            .and_then(|data| serde_json::from_slice::<News>(&data).ok());
        let news = match kept.filter(|n| n.here == here && n.there == there.tip) {
            Some(kept) => kept,
            None => {
                let news = self.news(here, there.tip)?;
                let _ = save(&path, &news);
                news
            }
        };
        let left = news.left.iter().filter_map(|(file, (status, who))| {
            let (id, _) = self.ids.split_name(file)?;
            let id = self.names.meant(&id.into(), std::slice::from_ref(file))?;
            Some((id, (*status, who.iter().map(|w| w.as_str().into()).collect())))
        });
        (news.commits > 0).then(|| Ahead {
            name: short(there.name).to_owned(),
            commits: news.commits,
            items: news.items,
            left: left.collect(),
            made: news.made,
        })
    }

    fn news(&self, here: String, there: &str) -> Option<News> {
        let ask = |args: &[&str]| git::output_with_env(Some(self.top), args, None, &git::FETCHING_NOTHING).ok();
        let count = ask(&["rev-list", "--count", there, &format!("^{here}")])?;
        let parted = ask(&["merge-base", &here, there]);
        let mut news = News {
            commits: count.trim().parse().ok()?,
            here,
            there: there.to_owned(),
            items: 0,
            left: BTreeMap::new(),
            made: BTreeMap::new(),
        };
        // Where history is cut off, or was begun twice, there's nothing to tell what main did from.
        let Some(parted) = parted.filter(|_| news.commits > 0) else {
            return Some(news);
        };
        let changed = ask(&[
            "diff",
            "--raw",
            "--no-abbrev",
            "--no-renames",
            parted.trim(),
            there,
            "--",
            TASKS,
        ])?;
        let changed: Vec<([&str; 2], &str)> = changed.lines().filter_map(change_in).collect();
        news.items = changed
            .iter()
            .map(|(_, path)| path)
            .filter(|p| p.ends_with(".md"))
            .count();
        let blobs: Vec<&str> = changed.iter().flat_map(|(blobs, _)| *blobs).collect();
        let asked: Vec<&str> = blobs.iter().copied().filter(|b| !is_none(b)).collect();
        let files = gitlog::read_objects_here(&asked, self.top).ok()?;
        let files: HashMap<&str, Vec<u8>> = asked
            .iter()
            .copied()
            .zip(files)
            .filter_map(|(blob, data)| Some((blob, data?)))
            .collect();
        let held: HashMap<&str, Left> = files
            .iter()
            .filter_map(|(blob, data)| Some((*blob, left_in(data)?)))
            .collect();
        for ([was, now], path) in changed {
            if let (true, Some(made), Some(file)) = (
                is_none(was),
                files.get(now).and_then(|d| made_in(d)),
                path.rsplit('/').next(),
            ) {
                news.made.insert(file.to_owned(), made);
            }
            let was = held.get(was).map_or(Status::Todo, |(status, _)| *status);
            if let (Some(now), Some(file)) = (held.get(now).filter(|(now, _)| *now != was), path.rsplit('/').next()) {
                news.left.insert(file.to_owned(), now.clone());
            }
        }
        Some(news)
    }

    /// When each of these tips was committed, in seconds. A commit's never changes, so only new ones are asked about.
    fn dates(&self, refs: &[&Ref<'_>]) -> Result<HashMap<String, i64>, GitError> {
        let path = git::cache_dir(self.top)?.join("dates.txt");
        let read = |text: &str| -> HashMap<String, i64> {
            let each = text.lines().filter_map(|l| l.split_once(' '));
            each.filter_map(|(sha, when)| Some((sha.to_owned(), when.parse().ok()?)))
                .collect()
        };
        let kept = read(&fs::read_to_string(&path).unwrap_or_default());
        let tips: BTreeSet<&str> = refs.iter().map(|r| r.tip).collect();
        let new: String = tips
            .iter()
            .filter(|t| !kept.contains_key(**t))
            .flat_map(|t| [t, "\n"])
            .collect();
        if new.is_empty() {
            return Ok(kept);
        }
        let args = ["log", "--no-walk=unsorted", "--stdin", "--format=%H %ct"];
        let mut all = read(&git::output_with_input(Some(self.top), &args, Some(new.as_bytes()))?);
        all.extend(kept.into_iter().filter(|(sha, _)| tips.contains(sha.as_str())));
        let lines: String = all.iter().map(|(sha, when)| format!("{sha} {when}\n")).collect();
        let _ = files::write_own(&path, lines.as_bytes());
        Ok(all)
    }

    fn branch(&self, r: &Ref<'_>, scan: &Scan, links: &Links, when: i64, is_gone: bool, is_projects: bool) -> Branch {
        let name = short(r.name);
        // By how plainly it says so, when it says so more than once: its name, a link, a trailer.
        let now = |named: &Meant| self.now(named);
        let mut items: BTreeMap<ItemId, How> = scan.named.iter().filter_map(now).map(|i| (i, How::Name)).collect();
        let mut trusted: BTreeSet<ItemId> = scan.trusted.iter().filter_map(|c| now(&c.item)).collect();
        if scan.is_trusted("") {
            trusted.extend(items.keys().cloned());
        }
        for id in links.0.get(name).into_iter().flatten() {
            items.entry(id.clone()).or_insert(How::Link);
            trusted.insert(id.clone()); // links are yours alone
        }
        let trailers: Vec<(ItemId, bool)> = scan
            .items
            .iter()
            .filter_map(|(was, acts)| Some((now(was)?, *acts)))
            .collect();
        for (id, _) in &trailers {
            items.entry(id.clone()).or_insert(How::Trailer);
        }
        let set: BTreeMap<ItemId, Status> = scan.set.iter().filter_map(|(was, to)| Some((now(was)?, *to))).collect();
        for (id, _) in set.iter().filter(|(_, to)| to.is_begun()) {
            items.entry(id.clone()).or_insert(How::Status);
        }
        let handed = scan.handed.iter().filter_map(|(was, to)| {
            let to = to.iter().map(|who| who.as_str().into()).collect();
            Some((now(was)?, to))
        });
        let handed = handed.collect();
        let who = scan.who.iter().filter_map(|(was, who)| {
            let who = who.iter().map(|who| who.as_str().into()).collect();
            Some((now(was)?, who))
        });
        let does_more = |id: &ItemId| trailers.iter().any(|(i, acts)| i == id && *acts);
        let mentioned = items
            .iter()
            .filter(|(id, how)| **how == How::Trailer && !does_more(id))
            .map(|(id, _)| id.clone())
            .collect();
        let doubted = items.keys().filter(|id| !is_projects && !trusted.contains(*id));
        Branch {
            name: name.to_owned(),
            doubted: doubted.cloned().collect(),
            set_back: BTreeSet::new(),
            when: Timestamp::from_second(when).unwrap_or_default(),
            ahead: scan.ahead,
            remote: r.name.starts_with("refs/remotes/"),
            items,
            mentioned,
            set,
            handed,
            who: who.collect(),
            made: scan.made.clone(),
            current: r.head,
            merged: (scan.ahead == 0 && scan.had_own) || is_gone,
        }
    }

    /// The item that was meant by this, by the id it has now.
    fn now(&self, named: &Meant) -> Option<ItemId> {
        match self.ids.split_name(named) {
            Some((id, _)) => self.names.meant(&id.into(), std::slice::from_ref(named)),
            None => Some(named.as_str().into()),
        }
    }

    /// Say of each branch which of its items main has set back since. If that can't be told, none.
    fn put_back(&self, main_tip: &str, all: &mut [Branch]) {
        let begun = all.iter().filter(|b| b.begun().chain(b.maybe_begun()).next().is_some());
        let Some(since) = begun.map(|b| b.when.as_second()).min() else {
            return;
        };
        let at = self.set_back(main_tip, since).unwrap_or_default();
        let at: Vec<(ItemId, i64)> = at.iter().filter_map(|(was, at)| Some((self.now(was)?, *at))).collect();
        for branch in all {
            let since = at.iter().filter(|(_, at)| *at > branch.when.as_second());
            branch.set_back = since.map(|(id, _)| id.clone()).collect();
        }
    }

    /// When main last set items back to do, in seconds, by their files, from some time on. Only what's new on it is read.
    fn set_back(&self, main_tip: &str, since: i64) -> Option<BTreeMap<Meant, i64>> {
        let directory = git::cache_dir(self.top).ok()?;
        let path = directory.join("set-back.json");
        // Worktrees share it, and a repository may hold several plans.
        let within = self.top.ancestors().find(|a| a.join(".git").exists());
        let plan = within.and_then(|w| self.top.strip_prefix(w).ok()).unwrap_or(self.top);
        let of = format!("{} {}", plan.display(), git::shallow(&directory));
        let kept: Option<SetBack> = fs::read(&path).ok().and_then(|data| serde_json::from_slice(&data).ok());
        let kept = kept.filter(|k| k.of == of && k.since <= since);
        if let Some(kept) = kept.as_ref().filter(|k| k.main_tip == main_tip) {
            return Some(kept.at.clone());
        }
        let grew = |k: &SetBack| git::succeeds(Some(self.top), &["merge-base", "--is-ancestor", &k.main_tip, main_tip]);
        let kept = kept.filter(grew);
        let from = match &kept {
            Some(kept) => format!("^{}", kept.main_tip),
            None => format!("--since=@{since}"),
        };
        let args = [
            "log",
            "--full-history",
            "--raw",
            "--no-abbrev",
            "--no-renames",
            "--diff-filter=M",
            "--format=%x00%ct",
            main_tip,
            &from,
            "--",
            TASKS,
        ];
        let log = git::output_with_env(Some(self.top), &args, None, &git::FETCHING_NOTHING).ok()?;
        let changes = changes_in(&log);
        let said = self.statuses(changes.iter().flat_map(|(_, blobs, _)| *blobs)).ok()?;
        let mut news = kept.unwrap_or_else(|| SetBack {
            of,
            since,
            main_tip: String::new(),
            at: BTreeMap::new(),
        });
        main_tip.clone_into(&mut news.main_tip);
        for (when, [was, now], path) in changes {
            let is_back = said.get(now) == Some(&Status::Todo) && said.get(was).is_some_and(|s| *s != Status::Todo);
            if let (true, Ok(when), Some(file)) = (is_back, when.parse(), path.rsplit('/').next()) {
                let at = news.at.entry(file.to_owned()).or_insert(when);
                *at = when.max(*at);
            }
        }
        let _ = save(&path, &news);
        Some(news.at)
    }

    /// The status that an item has in each of these contents of its file.
    fn statuses<'b>(&self, blobs: impl Iterator<Item = &'b str>) -> Result<HashMap<&'b str, Status>, GitError> {
        let blobs: BTreeSet<&str> = blobs.filter(|b| !is_none(b)).collect();
        let blobs: Vec<&str> = blobs.into_iter().collect();
        let held = gitlog::read_objects_here(&blobs, self.top)?;
        let said = blobs.into_iter().zip(held);
        Ok(said
            .filter_map(|(blob, data)| Some((blob, status_in(&data?)?)))
            .collect())
    }

    /// What's new on main since it was here; None if it was rewritten, or that can't be told.
    fn new_on_main(&self, was: &str, main_tip: &str) -> Option<HashSet<String>> {
        if was.is_empty() {
            return None;
        }
        let between = format!("{was}...{main_tip}");
        let log = self.git(&["rev-list", "--left-right", &between, "--"]).ok()?;
        // `<` is one that only the old one has.
        log.lines().map(|l| Some(l.strip_prefix('>')?.to_owned())).collect()
    }

    /// Each recent branch's scan, and how many are still to be read. Those that neither moved nor went to main are as
    /// they were.
    fn scans(
        &self,
        main_tip: &str,
        recent: &[&Ref<'_>],
        every: &[&Ref<'_>],
        projects: &HashSet<&str>,
        listed: &str,
    ) -> Result<(HashMap<String, Scan>, usize), BranchError> {
        let directory = git::cache_dir(self.top)?;
        let path = directory.join("branches.json");
        let shallow = directory
            .parent()
            .and_then(|git| fs::read_to_string(git.join("shallow")).ok())
            .unwrap_or_default();
        let salt = format!("9 {} {:?}", self.ids.prefix, self.trailers);
        let remembered = Remembered::read(&path);
        let mut known = remembered.scans(&salt);
        if remembered.shallow != shallow {
            known.values_mut().for_each(|s| s.main_tip.clear()); // to be looked at again
        }
        let mut news: HashMap<String, Option<HashSet<String>>> = HashMap::new();
        let mut is_news = false;
        let mut moved: Vec<&Ref<'_>> = Vec::new();
        for r in recent {
            let Some(scan) = known.get_mut(r.name).filter(|s| s.tip == r.tip) else {
                moved.push(r);
                continue;
            };
            if scan.main_tip == main_tip {
                continue;
            }
            if !news.contains_key(&scan.main_tip) {
                news.insert(scan.main_tip.clone(), self.new_on_main(&scan.main_tip, main_tip));
            }
            match news.get(&scan.main_tip) {
                Some(Some(new)) if !scan.roots.iter().any(|root| new.contains(root)) => {
                    main_tip.clone_into(&mut scan.main_tip);
                    is_news = true;
                }
                _ => moved.push(r),
            }
        }
        // One that anyone could have made may be pushed by someone who's trusted, which moves a ref.
        let mut refs = DefaultHasher::new();
        listed.replace(field(), " ").hash(&mut refs); // which is another each time
        let refs = format!("{:x}", refs.finish());
        let is_doubted = |r: &&Ref<'_>| known.get(r.name).is_some_and(|s| s.unsettled().next().is_some());
        let looks = remembered.looked_at != refs && recent.iter().any(|r| !projects.contains(r.name) && is_doubted(r));
        if moved.is_empty() && !is_news && !looks {
            return Ok((known, 0));
        }
        let unread = moved.len().saturating_sub(AT_ONCE);
        moved.truncate(AT_ONCE);
        let fresh: HashSet<&str> = moved.iter().map(|r| r.name).collect();
        let (commits, changes) = git::at_once(
            || self.own_commits(main_tip, &moved),
            // Not known, and so not said, where git can't read that far.
            || self.status_changes(main_tip, &moved).unwrap_or_default(),
        );
        let commits = commits?;
        let reached: Vec<Reached> = moved.iter().map(|r| reach(&commits, &changes, r.tip)).collect();
        let mut set = self.left_with(&moved, &reached).unwrap_or_default();
        let names: Vec<(&str, ItemId)> = moved
            .iter()
            .flat_map(|r| ids_in(self.ids, short(r.name)).into_iter().map(|id| (r.tip, id)))
            .collect();
        let mut files = self.history.files_with(self.ids, &names).into_iter();
        for (
            r,
            Reached {
                ahead,
                mut items,
                roots,
                mut claims,
                ..
            },
        ) in moved.into_iter().zip(reached)
        {
            let named: BTreeSet<Meant> = ids_in(self.ids, short(r.name))
                .into_iter()
                .map(|id| meant(id, files.next().unwrap_or_default()))
                .collect();
            if !named.is_empty() {
                claims.extend(roots.iter().map(|root| Claim {
                    commit: root.clone(),
                    item: String::new(),
                }));
            }
            let was = known.get(r.name);
            let trusted = was.map(|w| w.trusted.intersection(&claims).cloned().collect());
            if let Some(was) = was.filter(|w| w.tip == r.tip) {
                // Main moved, the branch didn't: what its commits said still holds.
                merge(&mut items, &was.items);
            }
            let was_asked = was.is_some_and(|w| w.tip == r.tip && w.ahead == 0 && !w.main_tip.is_empty());
            let had_own = ahead > 0
                || was.is_some_and(|w| w.had_own && self.is_still(r, &w.tip))
                || !was_asked && self.moved(r, main_tip);
            let (left, made) = set.remove(r.name).unwrap_or_default();
            let who = left.iter().filter(|(_, (_, who))| !who.is_empty());
            let who = who.map(|(item, (_, who))| (item.clone(), who.clone())).collect();
            let handed = left.iter().filter(|(_, (to, _))| *to == Status::HandedOff);
            known.insert(
                r.name.to_owned(),
                Scan {
                    tip: r.tip.to_owned(),
                    main_tip: main_tip.to_owned(),
                    ahead,
                    had_own,
                    items,
                    named,
                    roots,
                    claims,
                    trusted: trusted.unwrap_or_default(),
                    who,
                    made,
                    is_no_branch: false,
                    handed: handed.map(|(item, (_, who))| (item.clone(), who.clone())).collect(),
                    set: left.into_iter().map(|(item, (status, _))| (item, status)).collect(),
                },
            );
        }
        self.trust(&mut known, recent, &fresh, projects);
        // Another command may have seen a branch ahead of main meanwhile, so what it found counts too.
        let _held = lock::acquire(&directory, REMEMBER).ok();
        let mut remembered = Remembered::read(&path);
        for (name, theirs) in remembered.scans(&salt) {
            match known.get_mut(&name) {
                Some(ours) if ours.tip == theirs.tip => {
                    ours.had_own |= theirs.had_own;
                    merge(&mut ours.items, &theirs.items);
                    ours.trusted.extend(theirs.trusted);
                }
                Some(_) => {}
                None => drop(known.insert(name, theirs)),
            }
        }
        let cut = remembered.shallow != shallow;
        remembered.by.retain(|(settings, _)| *settings != salt);
        remembered.by.truncate(SETTINGS - 1);
        if cut {
            remembered
                .by
                .iter_mut()
                .flat_map(|(_, scans)| scans.values_mut())
                .for_each(|s| s.main_tip.clear());
        }
        remembered.by.insert(0, (salt, known));
        let there: HashSet<&str> = every.iter().map(|r| r.name).collect();
        remembered
            .by
            .iter_mut()
            .for_each(|(_, scans)| scans.retain(|name, _| there.contains(name.as_str())));
        remembered.shallow = shallow;
        remembered.looked_at = refs;
        // With nowhere to keep it, as on a read-only disk, it's worked out again each time.
        let _ = save(&path, &remembered);
        Ok((remembered.by.swap_remove(0).1, unread))
    }

    /// Find out whom to believe, of what isn't known yet. `fresh`: the branches that were read just now.
    fn trust(
        &self,
        known: &mut HashMap<String, Scan>,
        recent: &[&Ref<'_>],
        fresh: &HashSet<&str>,
        projects: &HashSet<&str>,
    ) {
        let claiming = |r: &&&Ref<'_>| {
            known
                .get(r.name)
                .is_some_and(|s| s.tip == r.tip && s.ahead > 0 && !s.claims.is_empty())
        };
        let (theirs, others): (Vec<&Ref<'_>>, Vec<&Ref<'_>>) = recent
            .iter()
            .filter(claiming)
            .copied()
            .partition(|r| projects.contains(r.name));
        let theirs: Vec<&str> = theirs.iter().map(|r| r.name).filter(|n| fresh.contains(n)).collect();
        let no_branches = trust::not_from_branches(self.top, &theirs);
        for name in &no_branches {
            known.entry(name.clone()).and_modify(|s| s.is_no_branch = true);
        }
        // One of the project's that turns out not to be may be here in its own right, as a stranger's.
        let others: Vec<&str> = others.iter().map(|r| r.name).collect();
        let others: Vec<&str> = recent
            .iter()
            .map(|r| r.name)
            .filter(|n| others.contains(n) || known.get(*n).is_some_and(|s| s.is_no_branch))
            .collect();
        let unsettled = |known: &HashMap<String, Scan>, only: Option<&HashSet<&str>>| -> BTreeSet<Claim> {
            let asked = others.iter().filter(|n| only.is_none_or(|only| only.contains(*n)));
            asked
                .filter_map(|n| known.get(*n))
                .flat_map(Scan::unsettled)
                .cloned()
                .collect()
        };
        let settle = |known: &mut HashMap<String, Scan>, is_so: &dyn Fn(&Claim) -> bool| {
            for name in &others {
                if let Some(scan) = known.get_mut(*name) {
                    let now: Vec<Claim> = scan.unsettled().filter(|c| is_so(c)).cloned().collect();
                    scan.trusted.extend(now);
                }
            }
        };
        let local: Vec<&str> = others
            .iter()
            .copied()
            .filter(|n| n.starts_with("refs/heads/"))
            .collect();
        let yours = trust::made_here(self.top, self.ids, &local, &unsettled(known, Some(fresh)));
        settle(known, &|c| yours.contains(c));
        let left = unsettled(known, None);
        let commits: BTreeSet<&str> = left.iter().map(|c| c.commit.as_str()).collect();
        let held: Vec<&str> = projects.iter().copied().collect();
        let pushed = trust::pushed(self.top, &commits, &held).unwrap_or_default();
        settle(known, &|c| pushed.contains(&c.commit));
    }

    /// Every commit on these branches that isn't on main: its parents, and the ids in its trailers. One
    /// `git log` for them all.
    fn own_commits(&self, main_tip: &str, refs: &[&Ref<'_>]) -> Result<HashMap<String, Commit>, GitError> {
        if refs.is_empty() {
            return Ok(HashMap::new());
        }
        let tips: BTreeSet<&str> = refs.iter().map(|r| r.tip).collect();
        let mut input: String = tips.iter().flat_map(|t| [t, "\n"]).collect();
        input.push_str(&format!("^{main_tip}\n"));
        let field = field();
        let format = format!("--format=%x00%H{field}%P{field}{TRAILERS_FORMAT}");
        let log = git::output_with_input(Some(self.top), &["log", "--stdin", &format], Some(input.as_bytes()))?;
        fn fields<'r>(record: &'r str, field: &str) -> Option<[&'r str; 3]> {
            record.splitn(3, field).collect::<Vec<_>>().try_into().ok()
        }
        let read = |trailers: &str| {
            // Lenient where the hooks are strict: a scan never refuses anything.
            let mut said: BTreeMap<ItemId, bool> = BTreeMap::new();
            for (acts, value) in trailer_lines(trailers)
                .filter_map(|(name, value)| Some((self.trailers.get(&name.to_lowercase())?, value)))
            {
                ids_in(self.ids, value)
                    .into_iter()
                    .for_each(|id| *said.entry(id).or_default() |= acts);
            }
            said
        };
        let found = log
            .split(RECORD)
            .filter_map(|r| fields(r, field))
            .map(|[sha, parents, said]| (sha, parents, read(said)));
        let found: Vec<(&str, &str, BTreeMap<ItemId, bool>)> = found.collect();
        let asked: Vec<(&str, ItemId)> = found
            .iter()
            .flat_map(|(sha, _, said)| said.keys().map(|id| (*sha, id.clone())))
            .collect();
        let mut files = self.history.files_with(self.ids, &asked).into_iter();
        let mut out = HashMap::new();
        for (sha, parents, said) in found {
            let items = said
                .into_iter()
                .map(|(id, acts)| (meant(id, files.next().unwrap_or_default()), acts))
                .collect();
            out.insert(
                sha.to_owned(),
                Commit {
                    parents: parents.split_whitespace().map(str::to_owned).collect(),
                    items,
                },
            );
        }
        Ok(out)
    }

    /// The files whose item's status each of these branches' own commits changed, and those they made. Merges aren't asked: what they bring is
    /// said where it was done.
    fn status_changes(&self, main_tip: &str, refs: &[&Ref<'_>]) -> Result<Changes, GitError> {
        if refs.is_empty() {
            return Ok(Changes::default());
        }
        let tips: BTreeSet<&str> = refs.iter().map(|r| r.tip).collect();
        let mut input: String = tips.iter().flat_map(|t| [t, "\n"]).collect();
        input.push_str(&format!("^{main_tip}\n"));
        let args = [
            "log",
            "--stdin",
            "--full-history", // or it passes over commits that something later came to nothing by
            "--raw",
            "--no-abbrev",
            "--no-renames",
            "--diff-filter=AM",
            "--format=%x00%H",
            "--",
            TASKS,
        ];
        let log = git::output_with_env(Some(self.top), &args, Some(input.as_bytes()), &git::FETCHING_NOTHING)?;
        let changes = changes_in(&log);
        let said = self.statuses(changes.iter().flat_map(|(_, blobs, _)| *blobs))?;
        // One that came with its item is a change if it isn't what they all begin with.
        let status = |blob: &str| {
            if is_none(blob) {
                Some(Status::Todo)
            } else {
                said.get(blob).copied()
            }
        };
        let mut out = Changes::default();
        for (sha, [was, now], path) in changes {
            if is_none(was) {
                out.made.entry(sha.to_owned()).or_default().push(path.to_owned());
            }
            if let (Some(was), Some(now)) = (status(was), status(now))
                && was != now
            {
                out.status.entry(sha.to_owned()).or_default().push(path.to_owned());
            }
        }
        Ok(out)
    }

    /// At each branch's tip, the status of the items whose status its own commits changed, and the items they made, by the
    /// branch's name.
    fn left_with(&self, refs: &[&Ref<'_>], reached: &[Reached]) -> Result<HashMap<String, Tip>, GitError> {
        let asked: Vec<(&str, &str, String)> = refs
            .iter()
            .zip(reached)
            .flat_map(|(r, reached)| {
                let paths = reached.changed.union(&reached.made).copied();
                paths.map(|path| (r.name, path, format!("{}:{path}", r.tip)))
            })
            .collect();
        let names: Vec<&str> = asked.iter().map(|(_, _, name)| name.as_str()).collect();
        let held = gitlog::read_objects_here(&names, self.top)?;
        let mut out: HashMap<String, Tip> = HashMap::new();
        let reached: HashMap<&str, &Reached<'_>> = refs.iter().map(|r| r.name).zip(reached).collect();
        for ((branch, path, _), data) in asked.iter().zip(held) {
            let (Some(data), Some(file), Some(reached)) = (data, path.rsplit('/').next(), reached.get(branch)) else {
                continue;
            };
            let (left, made) = out.entry((*branch).to_owned()).or_default();
            if let Some(now) = left_in(&data).filter(|_| reached.changed.contains(path)) {
                left.insert(file.to_owned(), now);
            }
            if let Some(now) = made_in(&data).filter(|_| reached.made.contains(path)) {
                made.insert(file.to_owned(), now);
            }
        }
        Ok(out)
    }

    /// Whether this is the branch whose tip was once this one, not another made since with its name. Git
    /// forgets where a branch has been when it's deleted.
    fn is_still(&self, r: &Ref<'_>, tip: &str) -> bool {
        if !r.name.starts_with("refs/heads/") {
            return true;
        }
        match self.git(&["reflog", "show", "--format=%H", r.name, "--"]) {
            Ok(log) => log.trim().is_empty() || log.lines().any(|sha| sha == tip), // empty: none is kept
            Err(_) => true,
        }
    }

    /// Whether a local branch ever moved after it was made, other than along main, by its reflog: a
    /// branch made, committed to and merged between two runs of hark was never seen ahead of main, but
    /// it had work of its own. Asked only of branches main has caught up with, once per tip.
    fn moved(&self, r: &Ref<'_>, main_tip: &str) -> bool {
        if !r.name.starts_with("refs/heads/") {
            return false;
        }
        // No reflog: logAllRefUpdates is off.
        let Ok(log) = self.git(&["reflog", "show", "--format=%H %gs", r.name, "--"]) else {
            return false;
        };
        let mut caught_up = HashSet::new(); // commits it was moved to, rather than given
        for (sha, how) in log.lines().filter_map(|l| l.split_once(' ')) {
            if how.starts_with("reset:") || how.ends_with("Fast-forward") {
                caught_up.insert(sha);
            } else if !how.starts_with("branch: Created") {
                return true;
            }
        }
        if caught_up.is_empty() {
            return false;
        }
        // Moved to someone's work, or only to where main was, as when it's brought up to date?
        let Ok(main) = self.git(&["rev-list", "--first-parent", main_tip]) else {
            return false;
        };
        main.split_whitespace().for_each(|sha| {
            caught_up.remove(sha);
        });
        !caught_up.is_empty()
    }
}

struct Commit {
    parents: Vec<String>,
    items: BTreeMap<Meant, bool>,
}

fn merge(into: &mut BTreeMap<Meant, bool>, from: &BTreeMap<Meant, bool>) {
    from.iter()
        .for_each(|(item, acts)| *into.entry(item.clone()).or_default() |= acts);
}

/// Each file that changed in a log of git's `--raw`: what its commit's own line says, what it held before and after, by
/// name, and where it is.
fn changes_in(log: &str) -> Vec<(&str, [&str; 2], &str)> {
    let mut out = Vec::new();
    for record in log.split(RECORD) {
        let mut lines = record.lines();
        let said = lines.next().unwrap_or_default();
        out.extend(lines.filter_map(change_in).map(|(blobs, path)| (said, blobs, path)));
    }
    out
}

/// What a file held before and after, by name, and where it is, in a line of git's `--raw`.
fn change_in(line: &str) -> Option<([&str; 2], &str)> {
    let (how, path) = line.strip_prefix(':')?.split_once('\t')?;
    let mut how = how.split(' ').skip(2);
    Some(([how.next()?, how.next()?], path))
}

/// Whether git means by this name that there was no file.
fn is_none(blob: &str) -> bool {
    blob.bytes().all(|b| b == b'0')
}

/// The status that an item's file gives it, and who has it.
pub(crate) fn left_in(file: &[u8]) -> Option<Left> {
    let front = parse::loosely(file).0;
    let status = front.get(Field::Status)?.as_str()?.parse().ok()?;
    let who = match front.get(Field::Assignees) {
        Some(Value::List(who)) => who.iter().filter_map(|w| Some(w.as_str()?.to_owned())).collect(),
        _ => Vec::new(),
    };
    Some((status, who))
}

fn status_in(file: &[u8]) -> Option<Status> {
    parse::loosely(file).0.get(Field::Status)?.as_str()?.parse().ok()
}

/// An item's file, as somewhere else has it.
fn made_in(file: &[u8]) -> Option<Made> {
    let front = parse::loosely(file).0;
    let text = |field: Field| front.get(field)?.as_str();
    Some(Made {
        title: text(Field::Title)?.to_owned(),
        kind: text(Field::Kind)?.parse().ok()?,
        status: text(Field::Status)?.parse().ok()?,
        owner: text(Field::Owner).map(Into::into),
        assignees: left_in(file)?.1.iter().map(|who| who.as_str().into()).collect(),
    })
}

/// Which files each commit changed the status in, and which it made.
#[derive(Default)]
struct Changes {
    status: HashMap<String, Vec<String>>,
    made: HashMap<String, Vec<String>>,
}

/// How a branch leaves the items whose status it changed, and those it made.
type Tip = (BTreeMap<Meant, Left>, BTreeMap<Meant, Made>);

/// What the commits say that a tip reaches and main doesn't.
struct Reached<'c> {
    ahead: usize,
    /// The items they name.
    items: BTreeMap<Meant, bool>,
    /// The files whose item's status they changed.
    changed: BTreeSet<&'c str>,
    /// The files they made.
    made: BTreeSet<&'c str>,
    /// Those whose parents are all on main.
    roots: BTreeSet<String>,
    /// Which of them say that it's for which.
    claims: BTreeSet<Claim>,
}

fn reach<'c>(commits: &HashMap<String, Commit>, changes: &'c Changes, tip: &str) -> Reached<'c> {
    let (mut seen, mut items, mut todo) = (HashSet::new(), BTreeMap::new(), vec![tip]);
    let (mut changed, mut roots, mut is_cut) = (BTreeSet::new(), BTreeSet::new(), false);
    let (mut named, mut set, mut made) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let claim = |sha: &str, item: &str| Claim {
        commit: sha.to_owned(),
        item: item.to_owned(),
    };
    while let Some(sha) = todo.pop() {
        // Not there: it's on main.
        if let Some(commit) = commits.get(sha).filter(|_| seen.insert(sha)) {
            merge(&mut items, &commit.items);
            named.extend(
                commit
                    .items
                    .iter()
                    .filter(|(_, acts)| **acts)
                    .map(|(item, _)| claim(sha, item)),
            );
            made.extend(changes.made.get(sha).into_iter().flatten().map(String::as_str));
            for path in changes.status.get(sha).into_iter().flatten() {
                changed.insert(path.as_str());
                set.extend(path.rsplit('/').next().map(|file| claim(sha, file)));
            }
            is_cut |= commit.parents.is_empty();
            if !commit.parents.iter().any(|p| commits.contains_key(p)) {
                roots.insert(sha.to_owned());
            }
            todo.extend(commit.parents.iter().map(String::as_str));
        }
    }
    // Where history is cut off before it meets main's, some of these are main's own.
    if is_cut {
        changed.clear();
        made.clear();
        set.clear();
    }
    named.append(&mut set);
    Reached {
        ahead: seen.len(),
        items,
        changed,
        made,
        roots,
        claims: named,
    }
}

fn read_ref(line: &str) -> Option<Ref<'_>> {
    let mut parts = line.split(field());
    Some(Ref {
        name: parts.next()?,
        tip: parts.next()?,
        upstream: parts.next()?,
        symref: parts.next()?,
        head: parts.next()? == "*",
    })
}

/// The main branch. `main`: what the settings here call it, which may be a stranger's if their branch is what's checked
/// out. So where the remote's default branch is known, one that isn't the project's has to be yours, or said there.
fn main_ref<'r, 'g>(
    main: Option<&str>,
    refs: &'r [Ref<'g>],
    top: &Path,
    remotes: Option<&Remotes>,
) -> Result<Option<&'r Ref<'g>>, BranchError> {
    let named = |name: &str| refs.iter().find(|r| r.name == name);
    let called = |main: &str| named(&format!("refs/heads/{main}")).or_else(|| named(&format!("refs/remotes/{main}")));
    let by_name = |main: &str| {
        called(main)
            .map(Some)
            .ok_or_else(|| BranchError::NoSuchMain(main.to_owned()))
    };
    // What the remote calls its default branch, as of the last fetch, else a usual name.
    let default = named("refs/remotes/origin/HEAD").and_then(|r| named(r.symref));
    let usual = || default.or_else(|| MAIN_NAMES.iter().find_map(|n| named(&format!("refs/heads/{n}"))));
    let Some(main) = main else {
        return Ok(usual());
    };
    let Some(default) = default else {
        return by_name(main);
    };
    let read;
    let remotes = match remotes {
        Some(remotes) => remotes,
        None => {
            read = Remotes::read(top);
            &read
        }
    };
    let is_projects = |r: &&Ref<'_>| [r.name, r.upstream].iter().any(|n| remotes.of(n) == Some(ORIGIN));
    if let Some(found) = called(main).filter(is_projects) {
        return Ok(Some(found));
    }
    match trust::main_by_settings(top, main, default.name) {
        Some(main) => by_name(&main),
        None => Ok(usual()),
    }
}

/// The branches of the project's own remote: `origin`, and the one that main follows where that's another, as in a clone
/// of a fork.
fn projects<'g>(main: &Ref<'g>, refs: &[Ref<'g>], remotes: &Remotes) -> HashSet<&'g str> {
    let local = format!("refs/heads/{}", name_of_main(main));
    let here = refs.iter().find(|r| r.name == local);
    let followed = [main.name, main.upstream, here.map_or("", |r| r.upstream)];
    let mut own: HashSet<&str> = followed.iter().filter_map(|name| remotes.of(name)).collect();
    own.insert(ORIGIN);
    refs.iter()
        .filter(|r| r.symref.is_empty() && remotes.of(r.name).is_some_and(|remote| own.contains(remote)))
        .map(|r| r.name)
        .collect()
}

/// What main is called, without its remote.
fn name_of_main<'g>(main: &Ref<'g>) -> &'g str {
    match main.name.strip_prefix("refs/remotes/") {
        Some(remote) => remote.split_once('/').map_or(remote, |(_, name)| name),
        None => short(main.name),
    }
}

/// Every other branch: local ones, and remote ones that no local branch tracks.
fn besides_main<'r, 'g>(main: &Ref<'g>, refs: &'r [Ref<'g>]) -> Vec<&'r Ref<'g>> {
    let tracked: HashSet<&str> = refs.iter().map(|r| r.upstream).filter(|u| !u.is_empty()).collect();
    // The local branch of the same name as main, and what it tracks, are main too.
    let name = name_of_main(main);
    let local = format!("refs/heads/{name}");
    // Other remotes have a main too, and one may call it something else.
    let mains: HashSet<&str> = refs.iter().map(|r| r.symref).filter(|s| !s.is_empty()).collect();
    let is_a_main = |r: &Ref<'_>| {
        let theirs = r.name.strip_prefix("refs/remotes/").and_then(|r| r.split_once('/'));
        theirs.is_some_and(|(_, theirs)| theirs == name) || mains.contains(r.name)
    };
    let upstream = refs.iter().find(|r| r.name == local).map_or("", |r| r.upstream);
    refs.iter()
        .filter(|r| r.symref.is_empty() && !tracked.contains(r.name))
        .filter(|r| !is_a_main(r) && !r.name.contains(QUEUED))
        .filter(|r| r.name != main.name && r.name != main.upstream && r.name != local && r.name != upstream)
        .collect()
}

fn save(path: &Path, what: &impl Serialize) -> io::Result<()> {
    files::write_own(path, &serde_json::to_vec_pretty(what)?)
}

/// The branches you linked to items yourself, in `.git/hark/branch-links.json`. Unlike all else
/// there, they can't be worked out again, so they've a file of their own, that's never thrown away.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Links(BTreeMap<String, BTreeSet<ItemId>>);

impl Links {
    fn path(top: &Path) -> Result<PathBuf, BranchError> {
        Ok(git::cache_dir(top)?.join("branch-links.json"))
    }

    fn load(top: &Path) -> Result<Links, BranchError> {
        let path = Links::path(top)?;
        match fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data).map_err(|_| BranchError::Damaged(path)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Links::default()),
            // Not "none": what's there would be written over by the next link.
            Err(source) => Err(BranchError::Links { path, source }),
        }
    }
}

fn change_links(top: &Path, change: impl FnOnce(&mut Links) -> bool) -> Result<bool, BranchError> {
    let path = Links::path(top)?;
    let failed = |source| BranchError::Links {
        path: path.clone(),
        source,
    };
    let directory = path.parent().unwrap_or(top);
    files::create_dir_all(directory).map_err(failed)?;
    // So that two at once both count.
    let _held = lock::acquire(directory, lock::WAIT).map_err(|e| failed(io::Error::other(e)))?;
    let mut links = Links::load(top)?;
    let changed = change(&mut links);
    if changed {
        save(&path, &links).map_err(failed)?;
    }
    Ok(changed)
}

/// Say that a branch is for an item. False if it was said already.
pub fn link(top: &Path, branch: &str, item: &ItemId) -> Result<bool, BranchError> {
    change_links(top, |links| {
        links.0.entry(branch.to_owned()).or_default().insert(item.clone())
    })
}

/// Take that back. False if it was never said.
pub fn unlink(top: &Path, branch: &str, item: &ItemId) -> Result<bool, BranchError> {
    change_links(top, |links| {
        let Some(items) = links.0.get_mut(branch) else {
            return false;
        };
        let had = items.remove(item);
        if items.is_empty() {
            links.0.remove(branch);
        }
        had
    })
}
