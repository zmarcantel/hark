//! A plan's history, as the repository that it's in has it.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::SystemTime,
};

use jiff::{Timestamp, tz::TimeZone};

use super::{
    Branches, Commit, History, HistoryError, Identity, Known, MainLine, Mention, Result, Revert, Strayed, Trailer,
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
    history::gitlog::{self, RECORD, TRAILERS_FORMAT, field, trailer_lines},
    history::merged,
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
}

impl Git {
    /// The repository that a directory is in, if it's in one.
    pub fn at(directory: impl Into<PathBuf>) -> Git {
        Git {
            root: directory.into(),
            within: OnceLock::new(),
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

    /// Of git's config files, found without running git.
    fn mark(&self, env: &Env) -> Mark {
        let time = |path: PathBuf| -> Option<(PathBuf, SystemTime)> {
            let time = fs::metadata(&path).and_then(|m| m.modified()).ok()?;
            Some((path, time))
        };
        let files = git::config_files(&self.root, env.home.as_deref(), env.xdg_config.as_deref());
        Mark::of(files.into_iter().filter_map(time).collect::<Vec<_>>())
    }

    fn state(&self) -> String {
        gitlog::refs_state(&self.root)
    }

    fn mentions(&self, known: Known<'_>, id: &ItemId, limit: usize) -> Vec<Mention> {
        let Ok(at) = self.within() else {
            return Vec::new();
        };
        gitlog::mentions(&self.root, (&at.top, &at.plan), self, known, id, limit)
    }

    fn authored_by(&self, emails: &[String], days: u32, limit: usize, zone: &TimeZone) -> Vec<Mention> {
        gitlog::authored(&self.root, zone, emails, days, limit)
    }

    fn active_since(&self, time: Timestamp, known: Known<'_>) -> Option<HashSet<ItemId>> {
        gitlog::active_since(&self.root, time, self, known)
    }

    fn files_with(&self, ids: &Ids, asked: &[(&str, ItemId)]) -> Vec<Vec<String>> {
        let found = self
            .within()
            .ok()
            .and_then(|at| gitlog::files_with(&at.top, &at.plan, ids, asked).ok());
        found.unwrap_or_else(|| vec![Vec::new(); asked.len()])
    }

    fn reverts(&self, days: i64) -> Vec<Revert> {
        gitlog::reverted(&self.root, days)
    }

    fn trailers(&self, commit: &str) -> Vec<Trailer> {
        let said = git::output(
            Some(&self.root),
            &["log", "-1", &format!("--format={TRAILERS_FORMAT}"), commit],
        )
        .unwrap_or_default();
        trailer_lines(&said)
            .map(|(name, value)| Trailer {
                name: name.to_owned(),
                value: value.to_owned(),
            })
            .collect()
    }

    fn verifying(&self, ids: &Ids, commits: &[&str]) -> Vec<(String, ItemId)> {
        gitlog::verifying(&self.root, ids, commits)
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

    fn merge_base(&self, a: &str, b: &str) -> Result<Option<String>> {
        self.within()?;
        // None in common is no error: two histories that never met.
        Ok(git::output(Some(&self.root), &["merge-base", a, b])
            .ok()
            .and_then(|base| base.lines().next().map(str::to_owned)))
    }

    fn last_before(&self, time: Timestamp) -> Result<Option<String>> {
        let found = ask(
            &self.root,
            &["rev-list", "-1", &format!("--before={}", gitlog::for_git(time)), "HEAD"],
        )?;
        Ok(Some(found).filter(|f| !f.is_empty()))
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
            .and_then(|at| merged::strays(&at.top, &at.plan, known).ok())
            .unwrap_or_default()
    }

    fn is_cut_short(&self) -> bool {
        ask(&self.root, &["rev-parse", "--is-shallow-repository"]).is_ok_and(|said| said == "true")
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

    fn plan_at(&self, point: &str) -> Result<Overlay> {
        let Within { top, plan } = self.within()?;
        let inside = format!("{plan}/");
        let differ = git::output(
            Some(top),
            &["diff", "--name-only", "--no-renames", "-z", point, "--", &inside],
        )?;
        let extra = git::output(Some(top), &["ls-files", "--others", "--full-name", "-z", "--", &inside])?;
        // Each path as git has it, then as the plan has it; nothing in a hidden directory, which the plan never reads.
        let paths: Vec<(&str, &str)> = differ
            .split('\0')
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

    fn contents(&self, names: &[&str]) -> Result<Vec<Option<Vec<u8>>>> {
        Ok(gitlog::read_objects(names, &self.root)?)
    }

    /// A file that only moves, into or out of the archive or to a new id, isn't a change to it.
    fn between(&self, start: Option<&str>, end: &str, names: &Names, known: Known<'_>) -> Result<Vec<Commit>> {
        let Within { top, plan: inside } = self.within()?;
        let range = start.map_or_else(|| end.to_owned(), |start| format!("{start}..{end}"));
        let field = field();
        let format = format!("--format=%x00%H{field}%h{field}%at{field}%an{field}%ae{field}%s{field}%B{field}");
        let out = ask(top, &["log", "--no-merges", "--name-status", "-M", &format, &range])?;
        let inside = format!("{inside}/");
        let one = |record: &str| {
            let mut parts = record.splitn(7, field);
            let mut next = || parts.next().map(str::to_owned);
            let (sha, short, date, author, email, subject) = (next()?, next()?, next()?, next()?, next()?, next()?);
            let (body, files) = parts.next()?.rsplit_once(field)?;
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
                files: files.lines().filter_map(file).collect(),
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
