//! Running git. Every git command hark runs goes through here, so that what keeps a cloned
//! repository from having its own programs run is in one place.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs,
    io::{self, Write},
    panic,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::{Mutex, OnceLock, PoisonError},
    thread,
};

use thiserror::Error;

use crate::{NAME, storage::files, storage::programs};

/// git looks for a repository in the directory it runs in, and one needs only a few ordinary files,
/// which a clone can bring along anywhere in it. Its config then names programs for git to run. With
/// this, git uses such a repository only if it's told to by name, as no command here does.
const SAFELY: [&str; 2] = ["-c", "safe.bareRepository=explicit"];

/// What a person has set for git to say to them, put back to what it says to a program.
const PLAINLY: [&str; 10] = [
    "-c",
    "i18n.logOutputEncoding=UTF-8",
    "-c",
    "core.abbrev=auto",
    "-c",
    "trailer.separators=:",
    "-c",
    "color.ui=false",
    "-c",
    "log.showSignature=false",
];

/// For a question that isn't worth asking a server: in a clone that has only part of its objects, git would fetch
/// those it's missing. An older git doesn't know the first of these, and then has no way to reach one.
pub(crate) const FETCHING_NOTHING: [(&str, &str); 2] = [("GIT_NO_LAZY_FETCH", "1"), ("GIT_ALLOW_PROTOCOL", "none")];

/// The oldest git that has all that's asked of it.
const OLDEST: (u32, u32) = (2, 37);
/// What an older one doesn't know. Without it nothing can be said of recent commits.
pub(crate) const SINCE: &str = "--since-as-filter";

/// Why the git that's there won't do, where a command has failed for that.
static FOUND_TOO_OLD: OnceLock<String> = OnceLock::new();

#[derive(Debug, Error)]
pub enum GitError {
    #[error("{0} holds HEAD and objects/, which would make git take it for a repository")]
    Posing(PathBuf),
    #[error("can't run git: {0}")]
    Missing(#[source] io::Error),
    #[error("this isn't in a git repository")]
    Outside,
    #[error("{}", if stderr.is_empty() { format!("git {command} failed") } else { stderr.clone() })]
    Failed { command: String, stderr: String },
}

/// Whether git would take a directory for a repository by what's in it, not by a .git/ in it, which a
/// clone can't bring. Git before 2.38 doesn't know the setting above.
pub(crate) fn looks_like_repository(directory: &Path) -> bool {
    let has = |name| fs::symlink_metadata(directory.join(name)).is_ok();
    has("HEAD") && !has(".git") && (has("objects") || has("commondir"))
}

/// A git command in `top`, or in the current directory, ready to be run or added to.
pub fn command(top: Option<&Path>) -> Result<Command, GitError> {
    static GIT: OnceLock<Option<PathBuf>> = OnceLock::new();
    let found = GIT.get_or_init(|| programs::on_path("git")).as_ref();
    let nowhere = || GitError::Missing(io::Error::new(io::ErrorKind::NotFound, "it isn't on PATH"));
    let mut git = programs::command(found.ok_or_else(nowhere)?);
    git.args(SAFELY).args(PLAINLY);
    // `git status` saves what it learned if it can, and a commit that someone makes meanwhile fails.
    git.env("GIT_OPTIONAL_LOCKS", "0");
    if let Some(top) = top {
        if looks_like_repository(top) {
            return Err(GitError::Posing(top.to_owned()));
        }
        git.arg("-C").arg(top);
    }
    Ok(git)
}

/// The first two numbers of what `git version` says: `git version 2.39.5 (Apple Git-154)`.
fn version_in(said: &str) -> Option<(u32, u32)> {
    let mut numbers = said.strip_prefix("git version ")?.split('.');
    let mut next = || numbers.next()?.trim_end().parse().ok();
    Some((next()?, next()?))
}

/// Why the git that's there won't do, if it's older than what hark needs.
pub fn too_old() -> Option<String> {
    let said = output(None, &["version"]).ok()?;
    let (major, minor) = OLDEST;
    (version_in(&said)? < OLDEST).then(|| {
        format!(
            "{NAME} needs git {major}.{minor} or later, and this is {}: it can't tell what's stale, what was committed \
             lately, or whether a recent merge changed what a reference means",
            said.trim_end().trim_start_matches("git version ")
        )
    })
}

/// The same, if a git command has failed for that. Many go on without what they asked git for, so it's for whoever
/// began to say so at the end.
pub fn found_too_old() -> Option<&'static str> {
    FOUND_TOO_OLD.get().map(String::as_str)
}

/// Run a git command, with `input` on its stdin, and give back everything it said, however it ended.
pub fn run(top: Option<&Path>, args: &[&str], input: Option<&[u8]>) -> Result<Output, GitError> {
    run_with_env(top, args, input, &[])
}

/// How many questions are put to git at a time, by `each_at_once`.
const AT_ONCE: usize = 16;

/// Ask two things of git at once.
///
/// On threads of their own, and not the pool's. What a plan works out once is behind a lock, and a thread of the pool
/// that waits for a piece of that takes up another meanwhile: if that one needs the same lock, it waits for itself.
pub(crate) fn at_once<A: Send, B>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B) -> (A, B) {
    thread::scope(|scope| {
        let a = scope.spawn(a);
        let b = b();
        (a.join().unwrap_or_else(|why| panic::resume_unwind(why)), b)
    })
}

/// The files at these paths that differ from a commit, staged or not. One that was put back after it was staged is among
/// them too.
///
/// In two questions, as `git diff <commit> -- <path>` takes seconds where there are many files at other paths.
pub(crate) fn changed_since(top: Option<&Path>, commit: &str, paths: &[&str]) -> Result<BTreeSet<String>, GitError> {
    let ask = |of: &[&str]| {
        let names = ["diff", "--name-only", "--no-renames", "-z"];
        output(top, &[&names, of, &["--"], paths].concat())
    };
    let (staged, not_staged) = at_once(|| ask(&["--cached", commit]), || ask(&[]));
    let (staged, not_staged) = (staged?, not_staged?);
    let all = staged.split('\0').chain(not_staged.split('\0'));
    Ok(all.filter(|path| !path.is_empty()).map(str::to_owned).collect())
}

/// `at_once` for each of these. In their order.
pub(crate) fn each_at_once<T: Sync, A: Send>(all: &[T], ask: impl Fn(&T) -> A + Sync) -> Vec<A> {
    let some = all.len().div_ceil(AT_ONCE).max(1);
    let ask = &ask;
    thread::scope(|scope| {
        let asked: Vec<_> = all
            .chunks(some)
            .map(|some| scope.spawn(move || some.iter().map(ask).collect::<Vec<A>>()))
            .collect();
        let each = asked.into_iter();
        each.flat_map(|a| a.join().unwrap_or_else(|why| panic::resume_unwind(why)))
            .collect()
    })
}

/// `run`, with these variables in git's environment.
pub(crate) fn run_with_env(
    top: Option<&Path>,
    args: &[&str],
    input: Option<&[u8]>,
    env: &[(&str, &str)],
) -> Result<Output, GitError> {
    let mut git = command(top)?;
    git.args(args).envs(env.iter().copied());
    finish(git, input)
}

fn finish(mut git: Command, input: Option<&[u8]>) -> Result<Output, GitError> {
    git.stdout(Stdio::piped()).stderr(Stdio::piped());
    git.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = git.spawn().map_err(GitError::Missing)?;
    let stdin = child.stdin.take();
    std::thread::scope(|scope| {
        // From a thread of its own: git may fill its output before it has read all of this.
        if let (Some(mut stdin), Some(input)) = (stdin, input) {
            scope.spawn(move || stdin.write_all(input));
        }
        child.wait_with_output().map_err(GitError::Missing)
    })
}

/// What a git command prints. An error, with what it said, if it fails.
pub fn output(top: Option<&Path>, args: &[&str]) -> Result<String, GitError> {
    output_with_input(top, args, None)
}

pub(crate) fn output_with_input(top: Option<&Path>, args: &[&str], input: Option<&[u8]>) -> Result<String, GitError> {
    output_with_env(top, args, input, &[("", ""); 0])
}

/// `output_with_input`, with these variables in git's environment.
pub(crate) fn output_with_env(
    top: Option<&Path>,
    args: &[&str],
    input: Option<&[u8]>,
    env: &[(&str, impl AsRef<OsStr> + Copy)],
) -> Result<String, GitError> {
    let mut git = command(top)?;
    git.args(args).envs(env.iter().copied());
    let done = finish(git, input)?;
    if !done.status.success() {
        let stderr = String::from_utf8_lossy(&done.stderr).trim().to_owned();
        if stderr.starts_with("fatal: not a git repository") {
            return Err(GitError::Outside);
        }
        // By what was asked, as git says that it doesn't know it in the person's language.
        if args.iter().any(|a| a.starts_with(SINCE))
            && FOUND_TOO_OLD.get().is_none()
            && let Some(why) = too_old()
        {
            let _ = FOUND_TOO_OLD.set(why);
        }
        return Err(GitError::Failed {
            command: args.first().copied().unwrap_or_default().to_owned(),
            stderr,
        });
    }
    Ok(String::from_utf8(done.stdout).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

/// Whether a git command succeeds.
pub fn succeeds(top: Option<&Path>, args: &[&str]) -> bool {
    run(top, args, None).is_ok_and(|done| done.status.success())
}

/// What keeps new files in a directory out of git, if anything does.
pub(crate) struct Ignored {
    /// Where the rule is, as git names it, with its line: `.gitignore:3`.
    pub at: String,
    pub rule: String,
    /// Whether everyone who has the repository has the rule. Someone's own may well be meant.
    pub is_shared: bool,
}

impl std::fmt::Display for Ignored {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Ignored { at, rule, .. } = self;
        write!(
            f,
            "git ignores new files in the plan, so they won't be committed: {at} says {rule}. A line after it puts that right: !.plan/"
        )
    }
}

/// Where an item might go, from the plan's own directory.
pub(crate) const A_NEW_ITEM: &str = "tasks/000/new.md";

pub(crate) fn ignored(root: &Path, name: &str) -> Option<Ignored> {
    // Without the index, as what was added by force says nothing of the next one.
    let said = output(Some(root), &["check-ignore", "--no-index", "-v", name]).ok()?;
    // `.gitignore:1:.*<tab>tasks/000/new.md`
    let mut parts = said.rsplit_once('\t')?.0.splitn(3, ':');
    let (file, line, rule) = (parts.next()?, parts.next()?, parts.next()?);
    // A rule that takes it back in is told too.
    (!rule.is_empty() && !rule.starts_with('!')).then(|| Ignored {
        at: format!("{file}:{line}"),
        rule: rule.to_owned(),
        is_shared: Path::new(file).file_name().is_some_and(|n| n == ".gitignore") && Path::new(file).is_relative(),
    })
}

/// Has everything of a plan checked out, in a sparse checkout that leaves some out.
pub const CHECK_OUT_THE_PLAN: &str = "git sparse-checkout add .plan";

/// Which of these files, or of those under these directories, git has and a sparse checkout leaves out. A clone with
/// only the last commits is another thing: it has every file.
pub(crate) fn not_checked_out(top: &Path, paths: &[&str]) -> Vec<String> {
    let is_sparse = || output(Some(top), &["config", "--type=bool", "core.sparseCheckout"]);
    if paths.is_empty() || !is_sparse().is_ok_and(|said| said.trim() == "true") {
        return Vec::new();
    }
    let ask = |some: &[&str]| {
        let args = [&["--literal-pathspecs", "ls-files", "-t", "-z", "--"], some].concat();
        output(Some(top), &args).unwrap_or_default()
    };
    // A command can only be so long.
    let listed = paths.chunks(500).map(ask);
    let left_out = |out: String| -> Vec<String> {
        let marked = out.split('\0').filter_map(|line| line.strip_prefix("S "));
        marked.map(str::to_owned).collect()
    };
    listed.flat_map(left_out).collect()
}

/// Whether the repository that a directory is in has a plan that isn't checked out here.
pub fn has_plan_not_checked_out(directory: &Path) -> bool {
    toplevel(directory).is_ok_and(|top| !not_checked_out(&top, &[crate::plan::PLAN_DIR]).is_empty())
}

/// The top of the repository the current directory is in; None outside one.
pub(crate) fn current_toplevel() -> Option<PathBuf> {
    let top = output(None, &["rev-parse", "--show-toplevel"]).ok()?;
    Some(PathBuf::from(top.trim_end_matches('\n')))
}

/// The top of the repository that a directory is in.
pub fn toplevel(directory: &Path) -> Result<PathBuf, GitError> {
    Ok(PathBuf::from(
        output(Some(directory), &["rev-parse", "--show-toplevel"])?.trim_end_matches(['\r', '\n']),
    ))
}

/// The files that git may read `user.email` from, found without running git: only for noticing that one
/// has changed, so one that's missed costs a stale name until something else does.
pub(crate) fn config_files(root: &Path, home: Option<&Path>, xdg: Option<&Path>) -> Vec<PathBuf> {
    let yours = home.map(|h| h.join(".gitconfig"));
    let other = xdg
        .map(Path::to_owned)
        .or_else(|| home.map(|h| h.join(".config")))
        .map(|c| c.join("git/config"));
    [yours, other, common_dir(root).map(|g| g.join("config"))]
        .into_iter()
        .flatten()
        .collect()
}

/// The directory that git keeps a clone in, which its worktrees share, found without running git.
pub(crate) fn common_dir(root: &Path) -> Option<PathBuf> {
    Some(dirs(root)?.1)
}

/// What git keeps of this worktree alone, and what of all of them: the same where there's only one.
pub(crate) fn dirs(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot_git = root.ancestors().map(|a| a.join(".git")).find(|g| g.exists())?;
    if dot_git.is_dir() {
        return Some((dot_git.clone(), dot_git));
    }
    // In a worktree it's a file that names this worktree's directory, which names the shared one.
    let said = std::fs::read_to_string(&dot_git).ok()?;
    let directory = dot_git.parent()?.join(said.strip_prefix("gitdir: ")?.trim_end());
    let common = std::fs::read_to_string(directory.join("commondir")).ok()?;
    let common = directory.join(common.trim_end());
    Some((directory, common))
}

/// Have git pass over what's only there while a change is made, in this clone: else `git add -A` at the wrong
/// moment commits it. If that can't be, nothing is lost but that.
pub(crate) fn exclude_locally(root: &Path, pattern: &str) {
    let Some(exclude) = common_dir(root).map(|g| g.join("info/exclude")) else {
        return;
    };
    let said = match std::fs::read_to_string(&exclude) {
        Ok(said) => said,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return,
    };
    if said.lines().any(|l| l == pattern) || files::is_symlink(&exclude) {
        return;
    }
    let gap = if said.is_empty() || said.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let _ = files::write_own(&exclude, format!("{said}{gap}{pattern}\n").as_bytes());
}

/// Whether git is partway through something that goes on from the files as they are, in the repository that this
/// directory is in: what's changed now would be in the way, or be taken into it.
pub(crate) fn is_partway(directory: &Path) -> bool {
    const SIGNS: [&str; 7] = [
        "rebase-merge",
        "rebase-apply",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "sequencer",
        "BISECT_LOG",
    ];
    output(Some(directory), &["rev-parse", "--absolute-git-dir"]).is_ok_and(|dir| {
        SIGNS
            .iter()
            .any(|name| Path::new(dir.trim_end_matches('\n')).join(name).exists())
    })
}

/// `.git/hark/`, in the clone's common git directory, so its worktrees share it.
pub(crate) fn cache_dir(top: &Path) -> Result<PathBuf, GitError> {
    // It's asked for in many places, and doesn't move while a command runs.
    static SAID: Mutex<BTreeMap<PathBuf, PathBuf>> = Mutex::new(BTreeMap::new());
    let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = said.get(top) {
        return Ok(known.clone());
    }
    let common = output(Some(top), &["rev-parse", "--git-common-dir"])?;
    let directory = top.join(common.trim_end_matches('\n')).join(NAME); // what git says alone, if absolute
    said.insert(top.to_owned(), directory.clone());
    Ok(directory)
}

/// Something else whenever a clone has more or less of its history than it had, by its directory for what's kept. What
/// a commit comes from is then not what it was.
pub(crate) fn shallow(cache: &Path) -> String {
    let ends = std::fs::read(cache.with_file_name("shallow")).unwrap_or_default();
    if ends.is_empty() {
        "whole".to_owned()
    } else {
        format!("shallow-{:x}", crate::storage::digest(&ends))
    }
}

/// That, and the sha of a commit, in one call.
pub(crate) fn cache_dir_and(top: &Path, commit: &str) -> Result<(PathBuf, String), GitError> {
    let said = output(Some(top), &["rev-parse", "--git-common-dir", commit])?;
    let (common, sha) = said.trim_end_matches('\n').rsplit_once('\n').unwrap_or_default();
    Ok((top.join(common).join(NAME), sha.to_owned()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::disallowed_methods, clippy::unwrap_used)]
    use std::fs;

    use super::*;

    #[test]
    fn which_git_it_is() {
        for (said, version) in [
            ("git version 2.37.7\n", Some((2, 37))),
            ("git version 2.39.5 (Apple Git-154)", Some((2, 39))),
            ("git version 2.41.0.windows.1", Some((2, 41))),
            ("git version 3.0-rc1", None),
            ("git version 2.50.GIT", Some((2, 50))),
            ("another program", None),
        ] {
            assert_eq!(version_in(said), version, "{said}");
        }
    }

    #[test]
    fn what_git_would_take_for_a_repository() {
        for (holds, posing) in [
            (&["HEAD", "objects"][..], true),
            (&["HEAD", "commondir"], true),
            (&["HEAD"], false),
            (&["objects", "commondir"], false),
            (&["HEAD", "objects", ".git"], false),
            (&[], false),
        ] {
            let dir = tempfile::tempdir().unwrap();
            holds
                .iter()
                .for_each(|name| fs::write(dir.path().join(name), "").unwrap());
            assert_eq!(looks_like_repository(dir.path()), posing, "{holds:?}");
        }
    }
}
