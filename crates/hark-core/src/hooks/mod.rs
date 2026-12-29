//! Git hooks that act on commit trailers such as `Fixes: T00012`.
//!
//! No single hook can both read the commit message and change what goes into the commit: git builds
//! the commit's tree before `prepare-commit-msg` and `commit-msg` run, and `pre-commit` runs before
//! the message exists. So the work is split:
//!
//! - `commit-msg` writes short ids in trailers in full (`T12` as `T00012`), as whatever reads the history needs them,
//!   and checks. It works on the plan as staged. If the commit changes the plan, that must
//!   pass `check`. Then it rehearses every trailer's change on it, and aborts the commit, before
//!   anything is written, if any of them would be refused.
//! - `post-commit` applies the same changes, and makes the commit again with only the files it changed
//!   (see `remake`), so the code and the plan update land together.
//!
//! Both do nothing during a rebase, merge or cherry-pick: those replay commits whose trailers already
//! took effect. A revert undoes one, so the items it finished are back in progress; `post-commit` says
//! so, and sets them so if the revert didn't.
//!
//! In a plan whose format this version doesn't know, they touch nothing. What doesn't change the plan can still be
//! committed and pushed, and anything merged; see `upgrade`.

mod commit;
mod install;
mod reconcile;
mod remake;
mod upgrade;

use std::{
    collections::{BTreeSet, HashMap},
    env, fs, io,
    mem::ManuallyDrop,
    path::{Path, PathBuf},
    sync::Arc,
};

use thiserror::Error;

pub(crate) use self::install::is_outdated;
pub use self::install::{How, Installed, install, uninstall};
pub use crate::change::three_way::Marks;
use crate::{
    change::edit::DocError,
    change::entries,
    change::ops::{self, EditError},
    change::renumber::RenumberError,
    change::three_way,
    change::{Change, ChangeError},
    config::{self, Config, Env, OtherFormat, REPO_FILES},
    format::ids::{Ids, has_scheme},
    format::item::{Handle, ItemId, Status},
    format::place::Place,
    format::place::TASKS,
    git::{self, GitError},
    history::gitlog,
    plan::{Item, Overlay, PLAN_DIR, Plan},
    storage::files::{self, FileError},
    storage::{self, Disk, LockError, Storage},
    text,
};

/// What's said of a clone whose hooks another version wrote.
pub(crate) const OUTDATED: &str = concat!(
    "this clone's hooks aren't the ones this version installs: run `",
    crate::name!(),
    " hooks install` again"
);

/// Set while a person's own hooks are run for a commit that was made again, so that hark's part isn't.
const GUARD: &str = crate::variable!("HOOK_AMENDING");

/// The commit that was just made, given by the hook that `install` writes, where hark's part comes before a person's own.
/// Someone else's may be the last by the time it's asked for.
const FIRST: &str = crate::variable!("HOOK_FIRST");

/// A reason to stop the commit, or to leave the plan as it is. The message is for the person
/// committing.
#[derive(Debug, Error)]
pub enum HookError {
    #[error("'{0}' names no item")]
    NoItem(String),
    #[error("'{line}': '{token}' is not an item id, like {example}")]
    NotAnId {
        line: String,
        token: String,
        example: ItemId,
    },
    #[error("'{line}': {commit} comes after the item it's for, like {example} {commit}")]
    NoItemBefore {
        line: String,
        commit: String,
        example: ItemId,
    },
    #[error("{trailer}: {item} needs who has it now after it, like {item} ana")]
    HandedToNobody { trailer: String, item: ItemId },
    #[error("{trailer}: {item} {commit}: there's no commit {commit} in this branch's history")]
    NoCommit {
        trailer: String,
        item: ItemId,
        commit: String,
    },
    #[error("{trailer}: {item} is archived; to work on it again: {name} unarchive {item}", name = crate::NAME)]
    Archived { trailer: String, item: ItemId },
    #[error("{trailer}: {item} is not in the plan")]
    NotInPlan { trailer: String, item: ItemId },
    #[error("{source}; record it first: {name} status done {first} --answer '{first}=...'", name = crate::NAME)]
    Unanswered { first: ItemId, source: EditError },
    #[error(transparent)]
    Edit(EditError),
    #[error(transparent)]
    Doc(#[from] DocError),
    #[error(transparent)]
    Change(#[from] ChangeError),
    #[error(transparent)]
    Renumber(#[from] RenumberError),
    #[error("git failed: {0}")]
    Git(#[from] GitError),
    #[error(transparent)]
    Lock(#[from] LockError),
    #[error(transparent)]
    Files(#[from] FileError),
    #[error("{0} has changes that aren't in this commit")]
    Uncommitted(String),
    #[error(
        "{0} has unstaged changes; stage or stash them first, so the plan update doesn't sweep them into this commit"
    )]
    Unstaged(String),
    #[error("this commit would add errors to the plan:\n{0}")]
    Breaks(String),
    #[error("it's already pushed")]
    Pushed,
    #[error("it was made elsewhere")]
    MadeElsewhere,
    #[error("other commits were made on top of it, and it can't be changed under them")]
    Overtaken,
    #[error("ids still collide after renumbering")]
    StillCollide,
    #[error("renumbering would add errors: {0}")]
    AddsErrors(String),
    #[error("{}: {source}", .path.display())]
    File { path: PathBuf, source: io::Error },
    #[error("the plan is at {}, and the hooks work only with one at the top of the repository, {}", .found.display(), .top.display())]
    Elsewhere { found: PathBuf, top: PathBuf },
}

impl From<EditError> for HookError {
    fn from(source: EditError) -> Self {
        match &source {
            EditError::Unanswered(decisions) => match decisions.first().cloned() {
                Some(first) => HookError::Unanswered { first, source },
                None => HookError::Edit(source),
            },
            _ => HookError::Edit(source),
        }
    }
}

type Result<T> = std::result::Result<T, HookError>;

/// How a hook's message reads at a glance: what was done as asked, what was fixed or couldn't be done
/// for you, what was refused, and hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Done,
    Fixed,
    Warn,
    Refused,
    Note,
    Hint,
}

/// What git runs each hook with.
#[derive(Debug)]
pub enum Event<'e> {
    PrepareCommitMsg {
        message: &'e Path,
        source: &'e str,
    },
    CommitMsg {
        message: &'e Path,
    },
    PostCommit,
    PostMerge {
        squash: bool,
    },
    /// What rewrote the commits, and each old one with its new.
    PostRewrite {
        by: &'e str,
        pairs: &'e str,
    },
    /// What's about to be pushed, a line each, as git gives it.
    PrePush {
        pushing: &'e str,
    },
}

/// Whether git is to go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Proceed,
    Stop,
}

/// One run of a hook, in the repository git ran it in.
struct Hook<'h> {
    env: &'h Arc<Env>,
    /// Where the plan is.
    root: PathBuf,
    top: PathBuf,
    /// The commit that the hook is for, or `HEAD`.
    commit: String,
    /// Whether a person's own `post-commit` has run for the last commit already.
    theirs_saw: bool,
    say: &'h mut dyn FnMut(Tone, &str),
}

/// Do a hook's work, telling whoever is committing through `say`.
pub fn run(event: &Event<'_>, env: &Arc<Env>, say: &mut dyn FnMut(Tone, &str)) -> Result<Verdict> {
    if env::var_os(GUARD).is_some_and(|v| !v.is_empty()) {
        return Ok(Verdict::Proceed);
    }
    let top = PathBuf::from(ask(&["rev-parse", "--show-toplevel"])?);
    let root = top.join(PLAN_DIR);
    // The repository's plan, if git tracks one. An untracked plan isn't the commit's business.
    let tasks = root.join(TASKS);
    // Mostly the last commit has it, which is quick to ask; otherwise, whether any of it is staged.
    let committed = || {
        git::succeeds(
            Some(&top),
            &["rev-parse", "--verify", "--quiet", &format!("HEAD:{PLAN_DIR}/tasks")],
        )
    };
    let is_partly_here = !git::not_checked_out(&top, &[PLAN_DIR]).is_empty();
    if !is_partly_here && !tasks.is_dir()
        || !committed() && ask(&["ls-files", "--", &tasks.to_string_lossy()])?.is_empty()
    {
        return Ok(Verdict::Proceed);
    }
    let first = env::var(FIRST)
        .ok()
        .filter(|c| c.len() >= 40 && c.bytes().all(|b| b.is_ascii_hexdigit()));
    let theirs_saw = match event {
        Event::PostCommit => first.is_none(),
        Event::PostRewrite { .. } => true,
        // Git runs no post-commit for a merge that it makes by itself.
        _ => false,
    };
    let mut hook = Hook {
        env,
        root,
        top,
        commit: first.unwrap_or_else(|| "HEAD".to_owned()),
        theirs_saw,
        say,
    };
    let other = hook.config().other_format;
    if let Some(other) = &other
        && !matches!(event, Event::PrePush { .. })
    {
        return hook.without_the_plan(event, other);
    }
    if is_partly_here {
        return hook.without_all_of_it(event);
    }
    match event {
        Event::PrepareCommitMsg { message, source } => hook.prepare_commit_msg(message, source)?,
        Event::CommitMsg { message } => return hook.commit_msg(message),
        Event::PostCommit => hook.post_commit()?,
        Event::PostMerge { squash } => hook.post_merge(*squash)?,
        Event::PostRewrite { by, pairs } => hook.post_rewrite(by, pairs)?,
        Event::PrePush { pushing } => return hook.pre_push(pushing, other.is_some()),
    }
    Ok(Verdict::Proceed)
}

impl Hook<'_> {
    /// The plan's settings, and whoever's running this's.
    fn config(&self) -> Config {
        let disk = Disk::at(&self.root);
        if REPO_FILES.iter().any(|name| self.root.join(name).is_file()) {
            return config::load(Some(&disk), self.env).config;
        }
        // A sparse checkout may leave them out: go by what git has.
        let names = REPO_FILES.map(|name| format!(":{PLAN_DIR}/{name}"));
        let held = gitlog::read_objects(&names.each_ref().map(String::as_str), &self.top).unwrap_or_default();
        let found: Overlay = REPO_FILES.map(Place::from).into_iter().zip(held).collect();
        config::with_overlay(&disk, &found, self.env).map_or_else(|| config::load(None, self.env).config, |l| l.config)
    }
}

/// Git's merging of one file: merge the second and third of these, both made from the first, into the second.
/// Gives what the program is to end with, which git's setting (see `install`) goes by. Anything else, as from
/// a version of this program that knows nothing of it, has git merge the file itself.
pub fn merge_item(files: [&Path; 3], marks: &Marks<'_>) -> u8 {
    let merged = || {
        // Git runs this at the top of the working tree.
        let plan = Disk::at(PLAN_DIR);
        if OtherFormat::told_by(|name| plan.read(name).ok().flatten()).is_some() {
            return None;
        }
        let [base, ours, theirs] = files.map(|f| files::read(f).ok().flatten());
        let (base, ours, theirs) = (base?, ours?, theirs?);
        let merged = three_way::merge(&base, &ours, &theirs, marks);
        let merged = merged.or_else(|| entries::merge(&base, &ours, &theirs, marks))?;
        let [_, into, _] = files;
        files::write_own(into, &merged.data).ok()?;
        Some(if merged.clean { install::MERGED } else { install::MARKED })
    };
    merged().unwrap_or(install::NOT_AN_ITEM)
}

// -- git ------------------------------------------------------------------------------------------

fn ask(args: &[&str]) -> Result<String> {
    Ok(git::output(None, args)?.trim().to_owned())
}

/// What git says, or nothing if it fails, as it does for a setting that isn't set.
fn ask_if(args: &[&str]) -> String {
    ask(args).unwrap_or_default()
}

fn git_path(name: &str) -> Result<PathBuf> {
    Ok(PathBuf::from(ask(&["rev-parse", "--git-path", name])?))
}

/// Whether git is in the middle of a rebase, merge, cherry-pick or revert. `sequencer`: of several
/// picks or reverts, where amending one would stop git from making the next.
fn replaying() -> Result<bool> {
    for name in [
        "rebase-merge",
        "rebase-apply",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "sequencer",
    ] {
        if git_path(name)?.exists() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Paths as git lists them with -z.
fn paths(listed: &str) -> impl Iterator<Item = &str> {
    listed.split('\0').filter(|p| !p.is_empty())
}

/// The files' names, from paths a line each.
fn names(listed: &str) -> String {
    text::join(listed.lines().map(|p| p.rsplit('/').next().unwrap_or(p)), ", ")
}

fn read_text(path: &Path) -> Result<String> {
    let data = fs::read(path).map_err(|source| HookError::File {
        path: path.to_owned(),
        source,
    })?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}

fn write_text(path: &Path, text: &str) -> Result<()> {
    files::write_own(path, text.as_bytes()).map_err(|source| HookError::File {
        path: path.to_owned(),
        source,
    })
}

// -- reading trailers -----------------------------------------------------------------------------

/// What one trailer asks for one item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Want {
    /// As written, for messages.
    pub trailer: String,
    /// Which of the message's trailers it's from.
    line: usize,
    pub item: ItemId,
    /// None: only to mention it.
    pub status: Option<Status>,
    /// The commits that it was seen to hold in, as written.
    as_of: Vec<String>,
    /// Who it's handed to, as written.
    pub to: Vec<String>,
}

/// What a trailer would do to an item.
struct Wanted<'p> {
    item: &'p Item,
    status: Status,
    /// Who it's handed to.
    to: Vec<String>,
}

impl<'p> Wanted<'p> {
    fn to_be(item: &'p Item, status: Status) -> Wanted<'p> {
        // Given back to whoever has it still, where it was handed off before.
        let to = match status {
            Status::HandedOff => item.assignees.iter().map(ToString::to_string).collect(),
            _ => Vec::new(),
        };
        Wanted { item, status, to }
    }
}

/// The trailers that git finds in a message, as it prints them.
fn parsed(message: &str) -> Result<String> {
    // A `---` line ends the message only in a patch, which is what git would take it for.
    let args = ["interpret-trailers", "--parse", "--no-divider"];
    Ok(git::output_with_input(None, &args, Some(message.as_bytes()))?)
}

fn words(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
}

/// Whether this names an issue somewhere else, as `#412`, `owner/name#412`, and its address do.
fn is_elsewhere(token: &str) -> bool {
    let is_number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    token.rsplit_once('#').is_some_and(|(_, n)| is_number(n)) || has_scheme(token)
}

/// Whether a trailer names a commit and no item, as the kernel's `Fixes: 1a2b3c4d5e6f ("mm: count pages")` does: what's in
/// the brackets is that commit's subject, whatever it says. An item beside a commit is one that someone meant to finish.
fn is_of_a_commit(ids: &Ids, name: &str, value: &str) -> bool {
    if name.eq_ignore_ascii_case(gitlog::VERIFIED) {
        return false;
    }
    let Some(first) = words(value).next() else {
        return false;
    };
    let is_item = |w: &str| ids.parse(w).is_some() || ids.short(w).is_some();
    if !gitlog::is_hash(first) || is_item(first) {
        return false;
    }
    let mut unquoted = words(value).skip(1).take_while(|w| !w.starts_with(['(', '"']));
    !unquoted.any(is_item)
}

/// A message with the short ids in the plan's trailers written in full, or None if there are none. All else in it,
/// comments too, is as it was.
fn in_full(message: &str, config: &Config, ids: &Ids) -> Result<Option<String>> {
    let known: Vec<String> = config.trailers().into_iter().map(|(name, _)| name).collect();
    // Each trailer's name, and what it says, however it's spaced.
    let read = |trailer: &str| {
        let (name, value) = trailer.split_once(':')?;
        let name = name.trim().to_lowercase();
        let said = text::join(value.split_whitespace(), " ");
        let is_ours = known.contains(&name) && !is_of_a_commit(ids, &name, &said);
        is_ours.then_some((name, said))
    };
    let is_short = |(_, said): &(String, String)| words(said).any(|t| ids.short(t).is_some());
    let found = parsed(message)?;
    let mut left: Vec<(String, String)> = found.lines().filter_map(read).collect();
    if !left.iter().any(is_short) {
        return Ok(None);
    }
    // From the end, where git found them: a line like one of them may be further up.
    let mut lines: Vec<String> = message.split_inclusive('\n').map(str::to_owned).collect();
    let mut end = lines
        .iter()
        .position(|l| l.trim_end().ends_with(CUT))
        .unwrap_or(lines.len());
    for at in (0..end).rev() {
        let Some(last) = left.last() else { break };
        let folded = |l: &String| l.starts_with([' ', '\t']);
        if lines.get(at).is_none_or(folded) {
            continue;
        }
        let of = lines.get_mut(at..end).unwrap_or_default();
        let goes_on = of.iter().skip(1).take_while(|l| folded(l)).count();
        let of = of.get_mut(..=goes_on).unwrap_or_default();
        end = at;
        if read(&of.concat()).as_ref() != Some(last) {
            continue;
        }
        left.pop();
        for line in of {
            *line = with_whole_ids(line, ids);
        }
    }
    Ok(Some(lines.concat()))
}

pub(crate) fn with_whole_ids(line: &str, ids: &Ids) -> String {
    let is_between = |c: char| c == ',' || c.is_whitespace();
    let whole = |word: &str| {
        let bare = word.trim_end_matches(is_between);
        match ids.short(bare) {
            Some(id) => format!("{id}{}", word.get(bare.len()..).unwrap_or_default()),
            None => word.to_owned(),
        }
    };
    line.split_inclusive(is_between).map(whole).collect()
}

/// The line that git puts above what it shows of a change in the editor, and cuts away with all that's under it.
const CUT: &str = "------------------------ >8 ------------------------";

/// The lines of a message that's being written that git doesn't take for trailers: see `missed`.
fn passed_over(message: &str, config: &Config, ids: &Ids) -> Result<Vec<(String, bool)>> {
    let written = message.lines().take_while(|l| !l.ends_with(CUT));
    let written = git::output_with_input(
        None,
        &["stripspace", "--strip-comments"],
        Some(text::join(written, "\n").as_bytes()),
    )?;
    Ok(missed(&written, &parsed(message)?, config, ids))
}

/// The lines of a message that read as the plan's trailers and name items, but aren't among those that git found, so
/// neither the hooks nor the history take them for any: each as one line. And whether each is the
/// first line of a message of one paragraph. Before the last paragraph, only those that ask for a change, and aren't
/// shown as code: the rest may as well be prose.
pub(crate) fn missed(written: &str, found: &str, config: &Config, ids: &Ids) -> Vec<(String, bool)> {
    let known: HashMap<String, Option<Status>> = config.trailers().into_iter().collect();
    let read = |line: &str| {
        let (name, value) = line.split_once(':')?;
        let (name, value) = (name.trim().to_lowercase(), text::join(value.split_whitespace(), " "));
        let names_some = words(&value).any(|t| ids.parse(t).or_else(|| ids.short(t)).is_some());
        (known.contains_key(&name) && names_some && !is_of_a_commit(ids, &name, &value)).then_some((name, value))
    };
    let found: Vec<(String, String)> = found.lines().filter_map(read).collect();
    let is_indented = |line: &str| line.starts_with([' ', '\t']);
    let written = written.trim_end();
    let last = written.rfind("\n\n").map_or(0, |at| at + 2);
    let mut lines = written.split_inclusive('\n').peekable();
    let (mut at, mut is_code) = (0, false);
    let mut out = Vec::new();
    while let Some(line) = lines.next() {
        let (is_last, is_first) = (at >= last, at == 0 && last == 0);
        at += line.len();
        if line.trim_start().starts_with("```") {
            is_code = !is_code;
        }
        if read(line).is_none() {
            continue;
        }
        // It may go on over the lines after it.
        let mut whole = line.trim().to_owned();
        while let Some(more) = lines.next_if(|l| is_indented(l) && !l.trim().is_empty()) {
            at += more.len();
            whole = format!("{whole} {}", more.trim());
        }
        let Some(it) = read(&whole) else { continue };
        let asks = known.get(&it.0).is_some_and(Option::is_some) && !is_indented(line) && !is_code;
        if (is_last || asks) && !found.contains(&it) {
            out.push((whole, is_first));
        }
    }
    out
}

/// The plan's trailers in a commit message. Git decides what counts as a trailer, so this agrees with
/// every other tool that reads them.
fn trailers(message: &str, config: &Config, ids: &Ids) -> Result<Vec<Want>> {
    wants(&parsed(message)?, config, ids)
}

/// The plan's, of the trailers that git found in a message: one on each line.
pub(crate) fn wants(found: &str, config: &Config, ids: &Ids) -> Result<Vec<Want>> {
    let known: HashMap<String, Option<Status>> = config.trailers().into_iter().collect();
    let mut wants = Vec::new();
    for (at, (name, value)) in gitlog::trailer_lines(found).enumerate() {
        let Some(status) = known.get(&name.to_lowercase()) else {
            continue;
        };
        if is_of_a_commit(ids, name, value) {
            continue;
        }
        let line = format!("{name}: {value}").trim().to_owned();
        let mut tokens = words(value).peekable();
        if tokens.peek().is_none() {
            return Err(HookError::NoItem(line));
        }
        for token in tokens.filter(|t| !is_elsewhere(t)) {
            // Any case, the prefix's hyphen or not, as people type it.
            let item = ids.parse(token);
            if item.is_none() && name.eq_ignore_ascii_case(gitlog::VERIFIED) && gitlog::is_hash(token) {
                let Some(want) = wants.last_mut().filter(|w: &&mut Want| w.line == at) else {
                    return Err(HookError::NoItemBefore {
                        line,
                        commit: token.to_owned(),
                        example: ids.format(0x12),
                    });
                };
                want.as_of.push(token.to_owned());
                continue;
            }
            // Who it's handed to comes after it: `Hands-off: T00012 uma`.
            if item.is_none()
                && *status == Some(Status::HandedOff)
                && let Some(want) = wants.last_mut().filter(|w: &&mut Want| w.line == at)
            {
                want.to.push(token.to_owned());
                continue;
            }
            let item = item.ok_or_else(|| HookError::NotAnId {
                line: line.clone(),
                token: token.to_owned(),
                // A number may well be the item's, and it's said how that's written.
                example: ids
                    .typed(token)
                    .filter(|_| token.bytes().all(|b| b.is_ascii_digit()) || ids.short(token).is_some())
                    .unwrap_or_else(|| ids.format(0x12)),
            })?;
            wants.push(Want {
                trailer: name.to_owned(),
                item,
                status: *status,
                as_of: Vec::new(),
                to: Vec::new(),
                line: at,
            });
        }
    }
    Ok(wants)
}

/// The statuses that would change something, children before parents, so that a milestone
/// fixed in the same commit as its last task is done after it.
fn changes<'p>(plan: &'p Plan, wants: &[Want]) -> Result<Vec<Wanted<'p>>> {
    let ranks = plan.ranks();
    let mut out: Vec<Wanted<'_>> = Vec::new();
    for Want {
        trailer,
        item: id,
        status,
        to,
        ..
    } in wants
    {
        let Some(item) = plan.get(id) else {
            let (trailer, item) = (trailer.clone(), id.clone());
            if !plan.archived().contains_key(id) {
                return Err(HookError::NotInPlan { trailer, item });
            }
            match status {
                None | Some(Status::Done) => continue, // it's finished already, and naming it is fine
                Some(_) => return Err(HookError::Archived { trailer, item }),
            }
        };
        let Some(status) = status.filter(|s| *s != item.status || *s == Status::HandedOff) else {
            continue;
        };
        if status == Status::InProgress && !matches!(item.status, Status::Todo | Status::HandedOff) {
            continue; // Starts: only takes up what nobody is at, and nothing that's done
        }
        if status == Status::HandedOff && to.is_empty() {
            return Err(HookError::HandedToNobody {
                trailer: trailer.clone(),
                item: id.clone(),
            });
        }
        let to = to.clone();
        match out.iter_mut().find(|w| w.item.row == item.row) {
            Some(before) => (before.status, before.to) = (status, to),
            None => out.push(Wanted { item, status, to }),
        }
    }
    out.sort_by_key(|w| ranks.get(&w.item.row).copied().unwrap_or(usize::MAX));
    Ok(out)
}

/// The change that makes these, checked together, as the commit makes them: one may finish both an
/// item and what it was waiting for. Writes nothing.
/// `by`: who made the commit, and so has what it starts, if nobody has.
fn work_out(plan: &Plan, wanted: &[Wanted<'_>], by: Option<Handle>) -> Result<Change> {
    if wanted.is_empty() {
        return Ok(Change::default());
    }
    let (handed, others): (Vec<&Wanted<'_>>, Vec<&Wanted<'_>>) =
        wanted.iter().partition(|w| w.status == Status::HandedOff);
    let others: Vec<(&Item, Status)> = others.iter().map(|w| (w.item, w.status)).collect();
    let said = ops::HandOff {
        by: by.clone(),
        ..ops::HandOff::default()
    };
    let taken = by.map_or(ops::Taken::AsItIs, ops::Taken::IfFree);
    let mut all = vec![ops::set_statuses(plan, &others, &[], None, &taken)?];
    for one in handed {
        all.push(ops::hand_off(
            plan,
            one.item,
            &ops::workers_named(plan, &one.to)?,
            &said,
        )?);
    }
    let change = ops::together(all)?;
    change.check(plan)?;
    Ok(change)
}

impl Hook<'_> {
    fn say(&mut self, tone: Tone, message: impl AsRef<str>) {
        (self.say)(tone, message.as_ref());
    }

    /// Never given back: a hook is a process of its own that ends with it, and freeing a big plan piece by
    /// piece first only keeps the commit waiting.
    fn plan(&self) -> ManuallyDrop<Plan> {
        ManuallyDrop::new(Plan::load(&self.root, self.env))
    }

    /// The plan as it is in a commit, or as staged if `rev` is empty: from the plan in the working tree
    /// and the few files that differ from it. None if none differ.
    fn plan_at(&self, now: &Plan, rev: &str) -> Result<Option<ManuallyDrop<Plan>>> {
        let root = self.root.to_string_lossy();
        // Any whole hash is one to `--verify`, unless it's asked for what it is.
        let tree = format!("{rev}^{{tree}}");
        let exists = rev.is_empty() || git::succeeds(None, &["rev-parse", "--verify", "--quiet", &tree]);
        // No such commit, as before the first one: nothing was there.
        let listed: BTreeSet<String> = if !exists {
            let all = ask(&["ls-files", "--full-name", "-z", "--", &root])?;
            paths(&all).map(str::to_owned).collect()
        } else if rev.is_empty() {
            let differ = ask_if(&["diff", "--name-only", "--no-renames", "-z", "--", &root]);
            paths(&differ).map(str::to_owned).collect()
        } else {
            git::changed_since(None, rev, &[&root]).unwrap_or_default()
        };
        let extra = ask(&["ls-files", "--others", "--full-name", "-z", "--", &root])?;
        let places: Vec<(&str, &str)> = listed
            .iter()
            .map(String::as_str)
            .chain(paths(&extra))
            .filter_map(|path| Some((path, path.strip_prefix(PLAN_DIR)?.strip_prefix('/')?)))
            .filter(|(_, place)| !place.split('/').any(|part| part.starts_with('.')))
            .collect();
        if places.is_empty() {
            return Ok(None);
        }
        let held = if exists {
            let names: Vec<String> = places.iter().map(|(path, _)| format!("{rev}:{path}")).collect();
            gitlog::read_objects(&names.iter().map(String::as_str).collect::<Vec<_>>(), &self.top)?
        } else {
            vec![None; places.len()]
        };
        Ok(Some(ManuallyDrop::new(now.with_overlay(
            &places.iter().map(|(_, place)| Place::from(*place)).zip(held).collect(),
        ))))
    }
}

/// Where the hooks look for the plan is the top of the repository. An error if there's one somewhere
/// else only: they would run and do nothing.
fn check_place(here: &Path) -> Result<()> {
    let top = PathBuf::from(git::output(Some(here), &["rev-parse", "--show-toplevel"])?.trim());
    let here = here.canonicalize().map_err(|source| HookError::File {
        path: here.to_owned(),
        source,
    })?;
    match storage::find_root(&here) {
        Some(found)
            if !top.join(PLAN_DIR).is_dir()
                && found.parent().map(crate::format::docs::resolved) != Some(crate::format::docs::resolved(&top)) =>
        {
            Err(HookError::Elsewhere { found, top })
        }
        _ => Ok(()),
    }
}

/// For a hook's file, which is the repository's own and not the plan's.
fn is_link(path: &Path) -> bool {
    files::is_symlink(path)
}
