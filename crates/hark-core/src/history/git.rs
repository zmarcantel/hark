//! A plan's history, as the repository that it's in has it.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::SystemTime,
};

use jiff::{SignedDuration, Timestamp, tz::TimeZone};

use super::{
    Branches, Commit, FileChange, History, HistoryError, Identity, Known, MainLine, Mention, Message, Result, Revert,
    Strayed, Trailer,
};
use crate::{
    config::Env,
    format::docs::resolved,
    format::ids::{Ids, id_in_path},
    format::item::ItemId,
    format::place::Place,
    git::{self, GitError},
    history::branches::{self, BranchError},
    history::followed::Names,
    history::gitlog::{self, RECORD, TRAILERS_FORMAT, field},
    history::lately::Lately,
    history::merged,
    history::named::Kept,
    history::shown::{self, Touched},
    plan::Overlay,
    storage::Mark,
};

impl From<GitError> for HistoryError {
    fn from(why: GitError) -> HistoryError {
        HistoryError(why.to_string())
    }
}

impl From<BranchError> for HistoryError {
    fn from(why: BranchError) -> HistoryError {
        HistoryError(why.to_string())
    }
}

/// Where a plan is in its repository.
#[derive(Debug)]
struct Within {
    top: PathBuf,
    plan: String,
}

#[derive(Debug)]
pub struct Git {
    root: PathBuf,
    within: OnceLock<Result<Within>>,
    named: Kept,
    lately: Lately,
}

impl Git {
    /// The repository that a directory is in, if it's in one.
    pub fn at(directory: impl Into<PathBuf>) -> Git {
        Git {
            root: directory.into(),
            within: OnceLock::new(),
            named: Kept::default(),
            lately: Lately::default(),
        }
    }

    fn within(&self) -> Result<&Within> {
        let find = || {
            let top = PathBuf::from(ask(&self.root, &["rev-parse", "--show-toplevel"])?);
            let (root, real) = (resolved(&self.root), resolved(&top));
            let outside = |_| {
                HistoryError(format!(
                    "{} isn't inside the repository at {}",
                    root.display(),
                    real.display()
                ))
            };
            let plan = root
                .strip_prefix(&real)
                .map_err(outside)?
                .to_string_lossy()
                .replace('\\', "/");
            Ok(Within { top, plan })
        };
        self.within.get_or_init(find).as_ref().map_err(Clone::clone)
    }
}

fn ask(top: &Path, args: &[&str]) -> Result<String> {
    Ok(git::output(Some(top), args)?.trim().to_owned())
}

impl Git {
    /// For `git log`: what was committed in the last so many days.
    fn last_days(&self, days: i64) -> Vec<String> {
        let time = Timestamp::now().checked_sub(SignedDuration::from_hours(days.saturating_mul(24)));
        self.lately.since(&self.root, time.unwrap_or(Timestamp::UNIX_EPOCH))
    }

    /// The commits that `git log` gives for these arguments. A file that only moves, into or out of the archive or to
    /// a new id, isn't a change to it.
    fn log(&self, which: &[&str], names: &Names, known: Known<'_>) -> Result<Vec<Commit>> {
        let Within { top, plan: inside } = self.within()?;
        let field = field();
        let format = format!("--format=%x00%H{field}%P{field}%h{field}%at{field}%an{field}%ae{field}%s{field}%B");
        let mut args = vec!["log", &format];
        args.extend(which);
        let out = ask(top, &args)?;
        // Only the plan's files: to look for what was renamed in a whole repository reads what's in it, which a partial
        // clone would have to fetch.
        let shas: String = out
            .split(RECORD)
            .filter_map(|r| {
                let (sha, rest) = r.split_once(field)?;
                let parent = rest.split_once(field)?.0.split(' ').next()?;
                Some(format!("{sha} {parent}\n"))
            })
            .collect();
        let only = format!(":(top,literal){inside}");
        let args = [
            "diff-tree",
            "--stdin",
            "--root",
            "-r",
            "--name-status",
            "-M",
            "--",
            if inside.is_empty() { "." } else { &only },
        ];
        let touched = git::output_with_input(Some(top), &args, Some(shas.as_bytes()))?;
        let mut files_of: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut at = "";
        for line in touched.lines() {
            if line.contains('\t') {
                files_of.entry(at).or_default().push(line);
            } else {
                at = line.trim();
            }
        }
        let inside = format!("{inside}/");
        let one = |record: &str| {
            let mut parts = record.trim_end_matches('\n').splitn(8, field);
            let mut next = || parts.next().map(str::to_owned);
            let (sha, _, short) = (next()?, next()?, next()?);
            let (date, author, email, subject) = (next()?, next()?, next()?, next()?);
            let body = parts.next()?;
            let files = files_of.get(sha.as_str());
            let file = |line: &str| {
                let (status, path) = line.trim().split_once('\t').filter(|(s, _)| !s.starts_with('R'))?;
                let path = if status.starts_with('C') {
                    path.rsplit('\t').next()?
                } else {
                    path
                };
                let id = known.ids.parse(id_in_path(path.strip_prefix(&inside)?)?)?;
                names.meant(&id, &[path.rsplit('/').next()?.to_owned()])
            };
            Some(Commit {
                sha,
                short,
                date: gitlog::day_of(&date, known.zone),
                author,
                who: None,
                email,
                subject,
                ids: gitlog::ids_in(known.ids, body),
                body: body.trim().to_owned(),
                files: files.into_iter().flatten().filter_map(|line| file(line)).collect(),
            })
        };
        let mut found: Vec<Commit> = out.split(RECORD).filter_map(one).collect();
        let asked: Vec<(&str, ItemId)> = found
            .iter()
            .flat_map(|c| c.ids.iter().map(|id| (c.sha.as_str(), id.clone())))
            .collect();
        let files = self.files_with(known.ids, &asked);
        let mut meant = asked
            .iter()
            .zip(files)
            .map(|((_, id), files)| names.meant(id, &files))
            .collect::<Vec<_>>()
            .into_iter();
        found
            .iter_mut()
            .for_each(|c| c.ids = meant.by_ref().take(c.ids.len()).flatten().collect());
        Ok(found)
    }
}

impl Git {
    /// What a branch had in this clone, and from when, newest first, as far back as git keeps that.
    fn held_here(&self, branch: &str) -> Vec<(String, Timestamp)> {
        let log = |name: &str| -> Vec<(String, Timestamp)> {
            let args = ["log", "-g", "--date=unix", "--format=%H %gd", name, "--"];
            let out = ask(&self.root, &args).unwrap_or_default();
            let read = |line: &str| {
                let (sha, at) = line.split_once(' ')?;
                let (_, at) = at.trim_end_matches('}').rsplit_once('{')?;
                Some((sha.to_owned(), Timestamp::from_second(at.parse().ok()?).ok()?))
            };
            out.lines().filter_map(read).collect()
        };
        let mut out = log(branch);
        // What a clone began with is only in the log of the remote's default branch.
        if let Some((remote, _)) = branch.split_once('/') {
            let head = format!("refs/remotes/{remote}/HEAD");
            let is_it = ask(&self.root, &["symbolic-ref", "--quiet", &head]);
            if is_it.is_ok_and(|to| to == format!("refs/remotes/{branch}")) {
                out.extend(log(&head));
                out.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
            }
        }
        out
    }
}

impl History for Git {
    fn me(&self) -> Identity {
        let all = git::output(
            Some(&self.root),
            &["config", "-z", "--get-regexp", r"^user\.(name|email)$"],
        )
        .unwrap_or_default();
        // The last of several is the one that counts.
        let said = |key| {
            all.split('\0')
                .filter_map(|l| l.split_once('\n'))
                .rfind(|(k, _)| *k == key)
                .map(|(_, v)| v.trim().to_owned())
        };
        let said = |key| said(key).filter(|said| !said.is_empty());
        Identity {
            name: said("user.name").unwrap_or_default(),
            email: said("user.email"),
        }
    }

    fn setting(&self, name: &str) -> Option<String> {
        ask(&self.root, &["config", "--get", name]).ok()
    }

    /// Of git's config files, and what a fetch leaves, found without running git.
    fn mark(&self, env: &Env) -> Mark {
        let time = |path: PathBuf| -> Option<(PathBuf, SystemTime)> {
            let time = fs::metadata(&path).and_then(|m| m.modified()).ok()?;
            Some((path, time))
        };
        let files = git::config_files(&self.root, env.home.as_deref(), env.xdg_config.as_deref());
        let fetched = git::common_dir(&self.root).map(|g| g.join("FETCH_HEAD"));
        let files = files.into_iter().chain(fetched);
        Mark::of(files.into_iter().filter_map(time).collect::<Vec<_>>())
    }

    fn state(&self) -> String {
        gitlog::refs_state(&self.root)
    }

    fn mentions_of_each(&self, known: Known<'_>, ids: &[ItemId], limit: usize) -> Vec<Vec<Mention>> {
        if ids.is_empty() {
            return Vec::new();
        }
        let found = self.within().ok().and_then(|at| {
            let named = self.named.read(&at.top, known.ids).ok()?;
            Some(gitlog::mentions(
                &self.root,
                (&at.top, &at.plan),
                (self, &named),
                known,
                ids,
                limit,
            ))
        });
        found.unwrap_or_else(|| vec![Vec::new(); ids.len()])
    }

    fn authored_by(&self, emails: &[String], days: u32, limit: usize, zone: &TimeZone) -> Vec<Mention> {
        gitlog::authored(&self.root, zone, emails, &self.last_days(days.into()), limit)
    }

    fn times_of(&self, emails: &[String]) -> Vec<Timestamp> {
        gitlog::times_of(&self.root, emails)
    }

    fn held_before(&self, branch: &str, last: &str, time: Timestamp) -> Result<Option<String>> {
        self.within()?;
        let before = format!("--before={}", gitlog::for_git(time));
        // Not one from a branch that was merged since: this one didn't have it yet.
        let made = ask(&self.root, &["rev-list", "-1", "--first-parent", &before, last])?;
        if made.is_empty() {
            return Ok(None);
        }
        // One made by then may have come later, with no merge to say when. What this clone had is known, for a while.
        let had = self.held_here(branch).into_iter().find(|(_, at)| *at <= time);
        match had {
            Some((had, _)) => Ok(self.merge_base(&made, &had)?.or(Some(made))),
            None => Ok(Some(made)),
        }
    }

    fn fetched(&self, branch: &str) -> Option<Timestamp> {
        let name = format!("refs/remotes/{branch}");
        ask(&self.root, &["rev-parse", "--verify", "--quiet", &name]).ok()?;
        // A worktree has one of its own.
        let places = git::dirs(&self.root).map(<[PathBuf; 2]>::from).into_iter().flatten();
        let places = places.filter_map(|dir| {
            let at = dir.join("FETCH_HEAD").metadata().ok()?.modified().ok()?;
            Timestamp::try_from(at).ok()
        });
        // A clone fetches without saying so there.
        let logged = || {
            // And one with no log of its own has been here since then.
            let began = || self.held_here(&format!("{}/HEAD", branch.split_once('/')?.0)).pop();
            let (_, at) = self.held_here(branch).into_iter().next().or_else(began)?;
            Some(at)
        };
        places.max().or_else(logged)
    }

    fn active_since(&self, time: Timestamp, known: Known<'_>) -> Option<HashSet<ItemId>> {
        gitlog::active_since(&self.root, &self.lately.since(&self.root, time), self, known)
    }

    fn named_since(&self, time: Timestamp, known: Known<'_>) -> HashMap<ItemId, Vec<Timestamp>> {
        gitlog::named_since(&self.root, &self.lately.since(&self.root, time), self, known)
    }

    fn files_with(&self, ids: &Ids, asked: &[(&str, ItemId)]) -> Vec<Vec<String>> {
        let found = self
            .within()
            .ok()
            .and_then(|at| gitlog::files_with(&at.top, &at.plan, ids, asked).ok());
        found.unwrap_or_else(|| vec![Vec::new(); asked.len()])
    }

    fn reverts(&self, days: i64) -> Vec<Revert> {
        gitlog::reverted(&self.root, &self.last_days(days))
    }

    fn trailers_of_each(&self, commits: &[&str]) -> HashMap<String, Vec<Trailer>> {
        gitlog::trailers_of(&self.root, commits)
    }

    fn commits_called(&self, words: &[&str]) -> Vec<Option<String>> {
        // Only what could be one is asked about, each on a line: a branch may be called the same, so what comes back has
        // to begin with it.
        let asked: Vec<&str> = words.iter().copied().filter(|w| gitlog::is_hash(w)).collect();
        let nothing = || vec![None; words.len()];
        if asked.is_empty() {
            return nothing();
        }
        let input: String = asked.iter().map(|w| format!("{w}^{{commit}}\n")).collect();
        let args = ["cat-file", "--batch-check=%(objectname)"];
        // In a partial clone git would ask the remote for what isn't here, and most of these are only words.
        let here_only = [("GIT_NO_LAZY_FETCH", OsStr::new("1"))];
        let Ok(said) = git::output_with_env(Some(&self.root), &args, Some(input.as_bytes()), &here_only) else {
            return nothing();
        };
        let mut said = said.lines();
        let mut one = |word: &str| {
            let sha = said.next()?;
            let is_it = sha.bytes().all(|b| b.is_ascii_hexdigit()) && sha.starts_with(&word.to_lowercase());
            is_it.then(|| sha.to_owned())
        };
        words
            .iter()
            .map(|w| gitlog::is_hash(w).then(|| one(w)).flatten())
            .collect()
    }

    fn commit(&self, sha: &str, known: Known<'_>) -> Result<Option<Commit>> {
        if !gitlog::is_hash(sha) {
            return Ok(None);
        }
        let found = self.log(&["-1", "-m", "--first-parent", sha, "--"], known.names, known)?;
        Ok(found.into_iter().next())
    }

    fn touched(&self, sha: &str) -> Result<Vec<Touched>> {
        if !gitlog::is_hash(sha) {
            return Ok(Vec::new());
        }
        let Within { top, .. } = self.within()?;
        let of = |what| {
            let args = [
                "-c",
                "log.showRoot=true",
                "log",
                "-1",
                "-m",
                "--first-parent",
                "--format=",
                "-M",
                "-z",
                "--no-ext-diff",
                "--no-textconv",
                what,
                sha,
                "--",
            ];
            git::output(Some(top), &args)
        };
        Ok(shown::touched(&of("--name-status")?, &of("--numstat")?))
    }

    fn verifying(&self, ids: &Ids, commits: &[&str]) -> Vec<(String, ItemId)> {
        if commits.is_empty() {
            return Vec::new();
        }
        let named = self.within().ok().and_then(|at| self.named.read(&at.top, ids).ok());
        named.map_or_else(Vec::new, |named| gitlog::verifying(&self.root, &named, ids, commits))
    }

    fn branches(&self, known: Known<'_>) -> Result<Option<Branches>> {
        Ok(branches::read(&self.root, self, known)?)
    }

    fn resolve(&self, name: &str) -> Result<Option<String>> {
        self.within()?;
        // It would be taken for an option, and only a tag can be called that.
        let tag = if name.starts_with('-') { "refs/tags/" } else { "" };
        Ok(ask(
            &self.root,
            &["rev-parse", "--verify", "--quiet", &format!("{tag}{name}^{{commit}}")],
        )
        .ok())
    }

    fn messages(&self, after: &str, end: &str) -> Result<Vec<Message>> {
        self.within()?;
        let field = field();
        let format = format!("--format=%x00%H{field}%P{field}{TRAILERS_FORMAT}{field}%B");
        let range = format!("{after}..{end}");
        let said = git::output(Some(&self.root), &["log", "--topo-order", &format, &range, "--"])?;
        let each = said.split(RECORD).filter_map(|commit| {
            let mut parts = commit.splitn(4, field);
            let (sha, parents) = (parts.next()?, parts.next()?);
            let (trailers, body) = (parts.next()?, parts.next()?);
            Some(Message {
                sha: sha.to_owned(),
                is_merge: parents.split_whitespace().count() > 1,
                trailers: trailers.to_owned(),
                reverts: gitlog::reverts(body).map(str::to_owned).collect(),
                text: body.to_owned(),
            })
        });
        Ok(each.collect())
    }

    fn held_since(&self, commit: &str, name: &str) -> Result<Vec<Vec<u8>>> {
        let Within { top, plan } = self.within()?;
        // A new id changes only the start of a file's name.
        let end = name.find('-').and_then(|n| name.get(n..)).unwrap_or(name);
        let end: String = end
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || "-_.".contains(c) {
                    c
                } else {
                    '?'
                }
            })
            .collect();
        let spec = format!(":(top,glob){plan}/**/*{end}");
        let range = format!("{commit}..HEAD");
        // A merge that settled the file itself has what neither side had.
        let args = [
            "log",
            "-c",
            "--raw",
            "--no-abbrev",
            "--no-renames",
            "-z",
            "--format=",
            &range,
            "--",
            &spec,
        ];
        let said = git::output(Some(top), &args)?;
        let there = |blob: &&str| !blob.bytes().all(|b| b == b'0');
        let mut names: Vec<String> = Vec::new();
        for change in said
            .split('\0')
            .map(|w| w.trim_start_matches('\n'))
            .filter(|w| w.starts_with(':'))
        {
            // `:100644 100644 was now M`, with a mode and a blob more for each other parent.
            let blob = change.split(' ').rev().nth(1);
            names.extend(blob.filter(there).map(str::to_owned));
        }
        let listed = git::output(Some(top), &["ls-tree", "-r", "-z", commit, "--", &format!("{plan}/")])?;
        let listed = listed.split('\0').filter_map(|line| line.split_once('\t'));
        let then = listed.filter(|(_, path)| path.rsplit('/').next() == Some(name));
        names.extend(then.filter_map(|(what, _)| what.split(' ').nth(2)).map(str::to_owned));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        Ok(gitlog::read_objects(&names, top)?.into_iter().flatten().collect())
    }

    fn is_branch(&self, name: &str) -> bool {
        let full = ask(
            &self.root,
            &[
                "rev-parse",
                "--symbolic-full-name",
                "--verify",
                "--quiet",
                "--end-of-options",
                name,
            ],
        );
        full.is_ok_and(|full| {
            let full = full.trim();
            full == "HEAD" || full.starts_with("refs/heads/") || full.starts_with("refs/remotes/")
        })
    }

    fn merge_base(&self, a: &str, b: &str) -> Result<Option<String>> {
        self.within()?;
        // None in common is no error: two histories that never met.
        Ok(git::output(Some(&self.root), &["merge-base", a, b])
            .ok()
            .and_then(|base| base.lines().next().map(str::to_owned)))
    }

    fn first(&self, before: &str) -> Result<Option<String>> {
        let found = ask(
            &self.root,
            &["rev-list", "--first-parent", "--max-parents=0", before, "--"],
        )?;
        Ok(Some(found).filter(|f| !f.is_empty()))
    }

    fn last_before(&self, time: Timestamp) -> Result<Option<String>> {
        let found = ask(
            &self.root,
            // Not one from a branch that was merged since: this one didn't have it yet.
            &[
                "rev-list",
                "-1",
                "--first-parent",
                &format!("--before={}", gitlog::for_git(time)),
                "HEAD",
            ],
        )?;
        Ok(Some(found).filter(|f| !f.is_empty()))
    }

    fn tags(&self) -> Result<Vec<String>> {
        self.within()?;
        let said = ask(
            &self.root,
            &["for-each-ref", "--format=%(refname:lstrip=2)", "refs/tags"],
        )?;
        Ok(said.lines().map(str::to_owned).collect())
    }

    fn release(&self, matching: Option<&str>, before: Option<&str>) -> Result<Option<String>> {
        self.within()?;
        let from = before.map_or_else(|| "HEAD".to_owned(), |before| format!("refs/tags/{before}^"));
        let mut args = vec!["describe", "--tags", "--abbrev=0"];
        args.extend(matching.into_iter().flat_map(|m| ["--match", m]));
        args.push(&from);
        Ok(ask(&self.root, &args).ok())
    }

    fn published<'f>(&self, places: &[&'f str]) -> HashSet<&'f str> {
        self.within()
            .ok()
            .and_then(|at| gitlog::published(&at.top, &at.plan, places).ok())
            .unwrap_or_default()
    }

    fn strays(&self, known: Known<'_>) -> Vec<Strayed> {
        self.within()
            .ok()
            .and_then(|at| merged::strays(&at.top, &at.plan, known, &self.last_days(known.config.window_days())).ok())
            .unwrap_or_default()
    }

    fn is_cut_short(&self) -> bool {
        ask(&self.root, &["rev-parse", "--is-shallow-repository"]).is_ok_and(|said| said == "true")
    }

    fn left_out(&self) -> usize {
        let all = |at: &Within| git::not_checked_out(&at.top, &[at.plan.as_str()]).len();
        self.within().map_or(0, all)
    }

    fn not_checked_out(&self, paths: &[&str]) -> Vec<String> {
        let these = |at: &Within| git::not_checked_out(&at.top, paths);
        self.within().map_or_else(|_| Vec::new(), these)
    }

    fn leaves_out(&self) -> Option<String> {
        git::ignored(&self.root, git::A_NEW_ITEM)
            .filter(|i| i.is_shared)
            .map(|i| i.to_string())
    }

    fn highest(&self, ids: &Ids, here: u64) -> u64 {
        self.within()
            .map(|at| gitlog::highest(&at.top, &at.plan, ids, here))
            .unwrap_or_default()
    }

    fn files_at(&self, point: &str) -> Result<BTreeMap<String, String>> {
        let Within { top, plan } = self.within()?;
        Ok(gitlog::tree_blobs(point, top, plan)?)
    }

    fn held_at(&self, point: &str, place: &str) -> Result<Option<Vec<u8>>> {
        let Within { top, plan } = self.within()?;
        let name = format!("{point}:{plan}/{place}");
        Ok(gitlog::read_objects(&[&name], top)?.pop().flatten())
    }

    fn plan_at(&self, point: &str) -> Result<Overlay> {
        let Within { top, plan } = self.within()?;
        let inside = format!("{plan}/");
        let (differ, extra) = git::at_once(
            || git::changed_since(Some(top), point, &[&inside]),
            || git::output(Some(top), &["ls-files", "--others", "--full-name", "-z", "--", &inside]),
        );
        let (differ, extra) = (differ?, extra?);
        // Each path as git has it, then as the plan has it; nothing in a hidden directory, which the plan never reads.
        let paths: Vec<(&str, &str)> = differ
            .iter()
            .map(String::as_str)
            .chain(extra.split('\0'))
            .filter_map(|path| Some((path, path.strip_prefix(&inside)?)))
            .filter(|(_, place)| !place.is_empty() && !place.split('/').any(|part| part.starts_with('.')))
            .collect();
        let names: Vec<String> = paths.iter().map(|(path, _)| format!("{point}:{path}")).collect();
        let held = gitlog::read_objects(&names.iter().map(String::as_str).collect::<Vec<_>>(), top)?;
        Ok(paths
            .into_iter()
            .map(|(_, place)| Place::from(place))
            .zip(held)
            .collect())
    }

    fn main_line(&self, known: Known<'_>) -> Option<MainLine> {
        let (name, last) = branches::main_line(&self.root, known.config.text(crate::config::Setting::BranchesMain))?;
        Some(MainLine { name, last })
    }

    fn changes_to(&self, places: &[&str]) -> Result<Vec<Vec<FileChange>>> {
        let Within { top, plan } = self.within()?;
        let mut at: Vec<String> = places.iter().map(|place| format!("{plan}/{place}")).collect();
        let mut out = vec![Vec::new(); places.len()];
        if places.is_empty() {
            return Ok(out);
        }
        // A new id changes only the start of a file's name, so what ends as it does may be the same one, earlier.
        let earlier = |path: &String| {
            let name = path.rsplit('/').next().unwrap_or_default();
            let end = name.find('-').and_then(|n| name.get(n..));
            let is_plain = |s: &&str| s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
            end.filter(is_plain).map(|end| format!(":(top,glob){plan}/**/*{end}"))
        };
        let specs: BTreeSet<String> = at
            .iter()
            .flat_map(|p| [Some(format!(":(top,literal){p}")), earlier(p)])
            .flatten()
            .collect();
        let mut args = vec![
            "-c",
            "log.showRoot=true",
            "log",
            "--no-merges",
            "--raw",
            "--no-abbrev",
            "-M",
            "-z",
            "--format=%x00%at",
            "HEAD",
            "--",
        ];
        args.extend(specs.iter().map(String::as_str));
        let said = git::output(Some(top), &args)?;
        let mut words = said.split('\0').map(|w| w.trim_start_matches('\n'));
        let mut when = Timestamp::UNIX_EPOCH;
        while let Some(word) = words.next() {
            let Some(change) = word.strip_prefix(':') else {
                if let Some(time) = word.parse().ok().and_then(|s| Timestamp::from_second(s).ok()) {
                    when = time;
                }
                continue;
            };
            let [_, _, was, now, how] = change.split(' ').collect::<Vec<_>>()[..] else {
                continue;
            };
            let old = words.next().unwrap_or_default();
            let new = if how.starts_with(['R', 'C']) {
                words.next().unwrap_or_default()
            } else {
                old
            };
            let there = |blob: &str| (!blob.bytes().all(|b| b == b'0')).then(|| blob.to_owned());
            for (at, out) in at.iter_mut().zip(&mut out).filter(|(at, _)| *at == new) {
                out.push(FileChange {
                    at: when,
                    was: there(was),
                    now: there(now),
                });
                old.clone_into(at);
            }
        }
        Ok(out)
    }

    fn contents(&self, names: &[&str]) -> Result<Vec<Option<Vec<u8>>>> {
        Ok(gitlog::read_objects(names, &self.root)?)
    }

    fn between(&self, start: Option<&str>, end: &str, names: &Names, known: Known<'_>) -> Result<Vec<Commit>> {
        let range = start.map_or_else(|| end.to_owned(), |start| format!("{start}..{end}"));
        self.log(&["--no-merges", &range], names, known)
    }
}
