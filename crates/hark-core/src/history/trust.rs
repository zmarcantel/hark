//! Whose word counts when a branch says that an item was started.
//!
//! Anyone can write anything in a commit, its author's name and email included. So whether to go by it is told by where
//! it came from: it's on a branch of the project's own remote, which takes permission to push to, or it was made in this
//! clone. git keeps a log of the second, as it does of what was fetched and from where. What neither says is still told
//! of, but holds up nobody's work.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{
    config::{REPO_FILES, Setting},
    format::{ids::Ids, place::TASKS, yaml},
    git::{self, GitError},
    history::gitlog::{RECORD, field, ids_in},
    plan::PLAN_DIR,
};

/// What each remote's fetches put where, by the clone's settings.
#[derive(Debug, Default)]
pub(crate) struct Remotes(Vec<Fetched>);

/// `+refs/heads/*:refs/remotes/origin/*`
#[derive(Debug)]
struct Fetched {
    remote: String,
    /// Whether what it fetches are the remote's branches. Others are what a host keeps, such as pull requests.
    is_branches: bool,
    /// Where they go: what comes before the star, and what comes after it, if there's one.
    to: (String, Option<String>),
}

impl Fetched {
    /// From a setting's name and its value.
    fn read(key: &str, spec: &str) -> Option<Fetched> {
        let remote = key.strip_prefix("remote.")?.strip_suffix(".fetch")?.to_owned();
        let (from, to) = spec.strip_prefix('+').unwrap_or(spec).split_once(':')?;
        let to = match to.split_once('*') {
            Some((before, after)) => (before.to_owned(), Some(after.to_owned())),
            None => (to.to_owned(), None),
        };
        let is_branches = from.starts_with("refs/heads/");
        Some(Fetched {
            remote,
            is_branches,
            to,
        })
    }

    fn has(&self, name: &str) -> bool {
        match &self.to {
            (before, Some(after)) => name
                .strip_prefix(before.as_str())
                .is_some_and(|rest| rest.ends_with(after.as_str())),
            (whole, None) => name == whole,
        }
    }
}

impl Remotes {
    /// None are known where git has no such setting.
    pub fn read(top: &Path) -> Remotes {
        let said = git::output(Some(top), &["config", "-z", "--get-regexp", r"^remote\..*\.fetch$"]);
        let said = said.unwrap_or_default();
        let each = said.split('\0').filter_map(|l| l.split_once('\n'));
        Remotes(each.filter_map(|(key, spec)| Fetched::read(key, spec)).collect())
    }

    /// The remote that a ref holds a branch of, by its whole name. With `refs/pull/*/head` fetched to `origin/pr/*`, a
    /// pull request looks like a branch and isn't one.
    pub fn of(&self, name: &str) -> Option<&str> {
        let mut all = self.0.iter().filter(|f| f.has(name));
        let first = all.next().filter(|f| f.is_branches)?;
        all.all(|f| f.is_branches).then_some(first.remote.as_str())
    }
}

/// What the main branch is called by the settings that a commit has.
fn main_in(top: &Path, commit: &str) -> Option<String> {
    let read = |file| {
        let name = format!("{commit}:{PLAN_DIR}/{file}");
        git::output_with_env(Some(top), &["cat-file", "blob", &name], None, &git::FETCHING_NOTHING).ok()
    };
    let config = yaml::load(&REPO_FILES.into_iter().find_map(read)?).ok()?;
    let mut value = &config;
    for key in Setting::BranchesMain.name().split('.') {
        let yaml::Value::Map(map) = value else {
            return None;
        };
        value = map.get(key)?;
    }
    value.as_str().map(str::to_owned)
}

/// What to call the main branch, where the settings here say `main`. That may be the word of whoever's branch is checked
/// out: it counts if you changed it here, committed or not, and else what the remote's default branch says does.
pub(crate) fn main_by_settings(top: &Path, main: &str, default: &str) -> Option<String> {
    let is_it = |said: &Option<String>| said.as_deref() == Some(main);
    let there = main_in(top, default);
    if is_it(&there) || !is_it(&main_in(top, "HEAD")) {
        return Some(main.to_owned());
    }
    let since = format!("^{default}");
    let files = REPO_FILES.map(|f| format!(":(top,literal){PLAN_DIR}/{f}"));
    let mut args = vec!["log", "--format=%H", "HEAD", &since, "--"];
    args.extend(files.iter().map(String::as_str));
    let said = git::output_with_env(Some(top), &args, None, &git::FETCHING_NOTHING).unwrap_or_default();
    // Its own log as well, since a worktree's goes when it does.
    let branch = git::output(Some(top), &["symbolic-ref", "--quiet", "HEAD"]).unwrap_or_default();
    let branch: Vec<&str> = branch.lines().collect();
    let made = Made::read(top, &branch).commits;
    if said.lines().any(|commit| made.contains(commit)) {
        return Some(main.to_owned());
    }
    there
}

/// Those of these refs that were last fetched from something other than a branch, by git's log of each. Settings don't
/// say so of `git fetch origin 'refs/pull/*/head:refs/remotes/origin/pr/*'`.
pub(crate) fn not_from_branches(top: &Path, refs: &[&str]) -> HashSet<String> {
    let mut last: HashMap<String, bool> = HashMap::new();
    for Entry { name, how, .. } in log_of(top, refs.iter().map(|r| (*r).to_owned())) {
        last.entry(name).or_insert_with(|| {
            how.split(' ')
                .filter_map(|word| word.split_once(':'))
                .any(|(from, to)| to.starts_with("refs/") && !from.trim_start_matches('+').starts_with("refs/heads/"))
        });
    }
    last.into_iter().filter(|(_, is)| *is).map(|(name, _)| name).collect()
}

/// Something that git's log says of a ref.
struct Entry {
    name: String,
    commit: String,
    by: Author,
    how: String,
}

/// Who made a commit and when, which stays so when it's made again by a rebase. Nobody's word for it: see `Made::has`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Author(String);

/// What git's log has of these refs, each ref's newest first. Those that aren't there, or that have none, are left out.
fn log_of(top: &Path, refs: impl Iterator<Item = String>) -> Vec<Entry> {
    let input: String = refs.flat_map(|r| [r, "\n".to_owned()]).collect();
    if input.is_empty() {
        return Vec::new(); // or git tells of HEAD
    }
    let f = field();
    let format = format!("--format=%gD{f}%H{f}%an <%ae> %at{f}%gs");
    let args = ["log", "-g", "--ignore-missing", "--stdin", &format];
    let said = git::output_with_env(Some(top), &args, Some(input.as_bytes()), &git::FETCHING_NOTHING);
    let read = |line: &str| {
        let mut parts = line.split(f);
        Some(Entry {
            name: parts.next()?.rsplit_once("@{")?.0.to_owned(),
            commit: parts.next()?.to_owned(),
            by: Author(parts.next()?.to_owned()),
            how: parts.next()?.to_owned(),
        })
    };
    said.unwrap_or_default().lines().filter_map(read).collect()
}

/// The commits that were made in this clone, as far back as git keeps that.
#[derive(Debug, Default)]
struct Made {
    commits: HashSet<String>,
    by: HashMap<Author, Vec<String>>,
}

impl Made {
    /// By what was done in each of the clone's worktrees, and on these branches: a worktree's log goes when it does.
    fn read(top: &Path, branches: &[&str]) -> Made {
        let mut heads = vec!["main-worktree/HEAD".to_owned()];
        let others = git::common_dir(top).and_then(|g| fs::read_dir(g.join("worktrees")).ok());
        let others = others.into_iter().flatten().filter_map(Result::ok);
        heads.extend(others.map(|d| format!("worktrees/{}/HEAD", d.file_name().to_string_lossy())));
        let refs = heads.into_iter().chain(branches.iter().map(|b| (*b).to_owned()));
        let mut logs: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
        for entry in log_of(top, refs) {
            logs.entry(entry.name.clone()).or_default().push(entry);
        }
        let mut made = Made::default();
        for log in logs.into_values() {
            let mut before: Option<String> = None;
            for Entry { commit, by, how, .. } in log.into_iter().rev() {
                let was_made = before.is_some_and(|b| made.commits.contains(&b));
                if is_made(&how) || is_made_again(&how) && was_made {
                    made.commits.insert(commit.clone());
                    made.by.entry(by).or_default().push(commit.clone());
                }
                before = Some(commit);
            }
        }
        made
    }
}

/// Whether git says that whoever is here made this commit. Only the start is git's: the rest may be a commit's subject.
fn is_made(how: &str) -> bool {
    let of_two = |what: &str| {
        let is_it = how.split(' ').next().is_some_and(|w| w.trim_end_matches(':') == what);
        is_it
            && how
                .split_once(": ")
                .is_some_and(|(_, how)| how.starts_with("Merge made by"))
    };
    ["commit: ", "commit (initial): ", "commit (merge): ", "revert: "]
        .iter()
        .any(|w| how.starts_with(w))
        || of_two("merge")
        || of_two("pull")
}

/// Whether it's the one before it, made again: by `git commit --amend`, or by hark for a trailer.
fn is_made_again(how: &str) -> bool {
    how.starts_with("commit (amend): ") || how.starts_with(concat!(crate::name!(), ": "))
}

/// What a commit is taken to say: that this item was started. The item is by its file's name, or by its id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Claim {
    pub commit: String,
    pub item: String,
}

/// What a commit says of itself, and the items' files that it changed, each without what a renumbering changes.
struct Said {
    by: Author,
    message: String,
    files: BTreeSet<String>,
}

/// Those of these claims that were made in this clone. A commit that was rebased or picked since is told by who made it
/// and when, along with what it says: the first can be copied from yours by whoever makes another.
pub(crate) fn made_here(top: &Path, ids: &Ids, branches: &[&str], claims: &BTreeSet<Claim>) -> BTreeSet<Claim> {
    if claims.is_empty() {
        return BTreeSet::new();
    }
    let made = Made::read(top, branches);
    let (mut yours, others): (BTreeSet<Claim>, BTreeSet<Claim>) =
        claims.iter().cloned().partition(|c| made.commits.contains(&c.commit));
    if others.is_empty() || made.commits.is_empty() {
        return yours;
    }
    let asked: BTreeSet<&str> = others.iter().map(|c| c.commit.as_str()).collect();
    let copies = said_by(top, ids, &asked);
    let alike = copies.values().filter_map(|c| made.by.get(&c.by)).flatten();
    let first = said_by(top, ids, &alike.map(String::as_str).collect());
    yours.extend(others.into_iter().filter(|claim| {
        copies.get(&claim.commit).is_some_and(|copy| {
            let of = made.by.get(&copy.by).into_iter().flatten().filter_map(|c| first.get(c));
            let item = ids.split_name(&claim.item).map(|(_, rest)| rest);
            of.into_iter()
                .any(|was| was.message == copy.message || item.is_some_and(|i| was.files.contains(i)))
        })
    }));
    yours
}

fn said_by(top: &Path, ids: &Ids, commits: &BTreeSet<&str>) -> HashMap<String, Said> {
    if commits.is_empty() {
        return HashMap::new();
    }
    let input: String = commits.iter().flat_map(|c| [c, "\n"]).collect();
    let f = field();
    let format = format!("--format=%x00%H{f}%an <%ae> %at{f}%B{f}");
    let args = [
        "diff-tree",
        "--stdin",
        "--always",
        "--root",
        "-r",
        "--name-only",
        "--no-renames",
        &format,
        "--",
        TASKS,
    ];
    let said = git::output_with_env(Some(top), &args, Some(input.as_bytes()), &git::FETCHING_NOTHING);
    let read = |record: &str| {
        let mut parts = record.split(f);
        let commit = parts.next()?.to_owned();
        let by = Author(parts.next()?.to_owned());
        let words = parts.next()?.split_whitespace();
        let words = words.map(|w| if ids_in(ids, w).is_empty() { w } else { "#" });
        let files = parts.next()?.lines().filter_map(|l| l.rsplit('/').next());
        let files = files.filter_map(|name| Some(ids.split_name(name)?.1.to_owned()));
        let said = Said {
            by,
            message: words.collect::<Vec<_>>().join(" "),
            files: files.collect(),
        };
        Some((commit, said))
    };
    said.unwrap_or_default().split(RECORD).filter_map(read).collect()
}

/// Those of these commits that a branch of the project's own remote has. `held`: where those branches are.
pub(crate) fn pushed(top: &Path, commits: &BTreeSet<&str>, held: &[&str]) -> Result<BTreeSet<String>, GitError> {
    if commits.is_empty() || held.is_empty() {
        return Ok(BTreeSet::new());
    }
    let without = |held: &[&str]| -> Result<BTreeSet<String>, GitError> {
        let asked = commits.iter().flat_map(|c| [c, "\n"]);
        let input: String = asked.chain(held.iter().flat_map(|h| ["^", h, "\n"])).collect();
        let args = ["rev-list", "--ignore-missing", "--stdin"];
        let said = git::output_with_env(Some(top), &args, Some(input.as_bytes()), &git::FETCHING_NOTHING)?;
        let not: HashSet<&str> = said.lines().collect();
        Ok(commits
            .iter()
            .filter(|c| !not.contains(**c))
            .map(|c| (*c).to_owned())
            .collect())
    };
    let found = without(held)?;
    if found.is_empty() {
        return Ok(found);
    }
    // One of those may have been fetched from a pull request, which only its log says.
    let contains: Vec<String> = found.iter().map(|c| format!("--contains={c}")).collect();
    let mut args = vec!["for-each-ref", "--format=%(refname)", "refs/remotes"];
    args.extend(contains.iter().map(String::as_str));
    let said = git::output_with_env(Some(top), &args, None, &git::FETCHING_NOTHING)?;
    let by: Vec<&str> = said.lines().filter(|r| held.contains(r)).collect();
    let wrong = not_from_branches(top, &by);
    if wrong.is_empty() {
        return Ok(found);
    }
    let held: Vec<&str> = held.iter().copied().filter(|h| !wrong.contains(*h)).collect();
    if held.is_empty() {
        return Ok(BTreeSet::new());
    }
    without(&held)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_remotes_branches_are_branches() {
        let read = |specs: &[(&str, &str)]| {
            let each = specs
                .iter()
                .filter_map(|(r, s)| Fetched::read(&format!("remote.{r}.fetch"), s));
            Remotes(each.collect())
        };
        let plain = ("origin", "+refs/heads/*:refs/remotes/origin/*");
        let remotes = read(&[plain, ("a.b/c", "refs/heads/main:refs/remotes/a.b/c/main")]);
        assert_eq!(remotes.of("refs/remotes/origin/x/y"), Some("origin"));
        assert_eq!(remotes.of("refs/remotes/a.b/c/main"), Some("a.b/c"));
        assert_eq!(remotes.of("refs/remotes/a.b/c/other"), None);
        assert_eq!(remotes.of("refs/heads/x"), None);
        let remotes = read(&[plain, ("origin", "+refs/pull/*/head:refs/remotes/origin/pr/*")]);
        assert_eq!(remotes.of("refs/remotes/origin/pr/12"), None);
        assert_eq!(remotes.of("refs/remotes/origin/x"), Some("origin"));
    }

    /// A subject is whatever someone wrote.
    #[test]
    fn git_says_what_was_done_before_what_a_commit_says() {
        for yes in [
            "commit: x",
            "commit (initial): x",
            "merge a/b: Merge made by the 'ort' strategy.",
            "pull origin x: Merge made by the 'ort' strategy.",
            "pull: Merge made by the 'ort' strategy.",
        ] {
            assert!(is_made(yes), "{yes}");
        }
        for no in [
            "cherry-pick: commit: x",
            "rebase (pick): x: Merge made by hand",
            "merge x: Fast-forward",
            "am: x",
            "branch: Created from commit: ",
            "commit (cherry-pick): x",
            "commit (amend): x",
        ] {
            assert!(!is_made(no), "{no}");
        }
    }
}
