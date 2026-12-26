//! A plan in a directory of Markdown files, as `.plan/` in a repository.

mod cache;
mod journal;
mod listing;
mod save;
mod watch;

use std::{
    any::Any,
    fs::{self, TryLockError},
    io,
    path::{Path, PathBuf},
    sync::{Arc, mpsc::Sender},
    time::{Duration, SystemTime},
};

use rayon::prelude::*;

use super::{Bodies, Edits, Front, Kept, LockError, Mark, PlanLock, Storage, Wanted};
use crate::{
    change::ChangeError,
    change::bulk::BulkError,
    config::{Env, OtherFormat, REPO_FILES},
    format::ids::Ids,
    format::place::Place,
    format::place::TASKS,
    git,
    plan::{Files, Overlay, PLAN_DIR, Plan},
    storage::files::{self, FileError},
    storage::lock,
};

/// The nearest plan at or above `start`: a .plan/ with tasks, or a config to say it's one. A new plan
/// has no tasks yet, and git keeps no empty directories, so a clone of it has none.
pub fn find_root(start: &Path) -> Option<PathBuf> {
    let is_plan = |plan: &PathBuf| plan.join(TASKS).is_dir() || REPO_FILES.iter().any(|name| plan.join(name).is_file());
    start.ancestors().map(|d| d.join(PLAN_DIR)).find(is_plan)
}

/// What came of `index`.
#[derive(Debug, Clone)]
pub struct Indexed {
    pub items: usize,
    /// Whether anything is kept: a small plan needs none of it.
    pub kept: bool,
    /// Why none of it was read, if the plan is in another format.
    pub other_format: Option<OtherFormat>,
}

/// Bring what's kept of a big plan up to date, so that the next command finds it. One at a time: None if
/// another is doing it.
pub fn index(root: &Path, env: &Arc<Env>) -> Option<Indexed> {
    let turn = git::cache_dir(root)
        .ok()
        .and_then(|d| files::open_lock(&d.join("index.lock")).ok());
    if turn
        .as_ref()
        .is_some_and(|t| matches!(t.try_lock(), Err(TryLockError::WouldBlock)))
    {
        return None;
    }
    let plan = Plan::load(root, env);
    plan.bodies();
    Some(Indexed {
        items: plan.len(),
        kept: plan.kept.stored,
        other_format: plan.config.other_format.clone().filter(OtherFormat::is_named),
    })
}

#[derive(Debug, Clone)]
pub(crate) struct Disk {
    root: PathBuf,
}

impl Disk {
    pub fn at(root: impl Into<PathBuf>) -> Disk {
        Disk { root: root.into() }
    }
}

/// The plan's Markdown files, by their place in it, archived ones included.
fn documents(root: &Path) -> Result<Overlay, BulkError> {
    if let Some(linked) = files::symlinks(root).into_iter().next() {
        return Err(BulkError::Linked(linked));
    }
    let mut places = Vec::new();
    let mut within = vec![String::new()];
    while let Some(directory) = within.pop() {
        let path = root.join(&directory);
        // All or nothing: what can't be seen would be left with links to where things were.
        let entries = fs::read_dir(&path).and_then(Iterator::collect::<io::Result<Vec<_>>>);
        for entry in entries.map_err(|source| FileError::Io { path, source })? {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let place = if directory.is_empty() {
                name
            } else {
                format!("{directory}/{name}")
            };
            match entry.file_type() {
                Ok(t) if t.is_symlink() => return Err(BulkError::Linked(entry.path())),
                Ok(t) if t.is_dir() => within.push(place),
                Ok(_) if place.ends_with(".md") => places.push(place),
                _ => {}
            }
        }
    }
    let read = |place: String| files::read(&root.join(&place)).map(|data| (Place::from(place), data));
    Ok(places.into_par_iter().map(read).collect::<Result<_, _>>()?)
}

/// For tests: leave the plan as a change of these files leaves it when it's stopped after the first is written.
#[cfg(test)]
#[allow(clippy::expect_used)]
pub(crate) fn stop_partway(root: &Path, edits: &Edits) {
    std::mem::forget(journal::Journal::begin(root, edits).expect("a journal"));
    if let Some((place, file)) = edits.iter().next() {
        files::write(root, &place.on_disk(root), file.after.as_deref().unwrap_or_default()).expect("written");
    }
}

/// How long to wait for a change that's being made, to read what it leaves and not half of it. One of a thousand
/// files takes a second or so.
const PATIENCE: Duration = Duration::from_secs(10);

impl Storage for Disk {
    fn directory(&self) -> Option<&Path> {
        Some(&self.root)
    }

    fn front(&self) -> Front {
        let root = &self.root;
        let name_of = |path: &Path| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        // While one is there, a change is under way, and this waits for it; or it was stopped partway: then nothing
        // holds the plan, and to hold it undoes that.
        let wait = if journal::is_followed(root) {
            PATIENCE
        } else {
            Duration::ZERO
        };
        let undone = if journal::is_left(root) {
            self.hold(wait).ok()
        } else {
            None
        };
        let linked = files::symlinks(root);
        let mut problems: Vec<(String, String)> = linked
            .iter()
            .map(|path| (name_of(path), files::SYMLINK.to_owned()))
            .collect();
        if git::looks_like_repository(root) {
            let why = "with what's beside it, git would take the plan for a repository, and run what its settings say: remove it";
            problems.push((format!("{}/HEAD", name_of(root)), why.to_owned()));
        }
        // Then nothing is read: what's behind a symlink isn't the plan's, and git can't be asked anything.
        let readable = problems.is_empty();
        if undone.is_some() && journal::is_left(root) {
            let (file, why) = journal::problem(root);
            problems.push((file.to_owned(), why));
        }
        Front {
            readable,
            problems,
            undone: undone.and_then(|held| held.undone.clone()),
        }
    }

    /// A change of several files writes its journal first and removes it last, each of which changes when the
    /// plan's own directory was last changed.
    fn consistent_mark(&self) -> Option<Mark> {
        let time = fs::metadata(&self.root).and_then(|m| m.modified()).ok();
        (!journal::is_followed(&self.root)).then(|| Mark::of(time))
    }

    fn tasks(&self, ids: &Ids) -> (Files, Kept) {
        cache::read(&self.root, ids)
    }

    fn read(&self, place: &str) -> Result<Option<Vec<u8>>, FileError> {
        files::read(&self.root.join(place))
    }

    fn read_own(&self, place: &str) -> Result<Option<Vec<u8>>, FileError> {
        files::read_own(&self.root, &self.root.join(place))
    }

    fn names_in(&self, directory: &str) -> Vec<String> {
        let path = self.root.join(directory);
        if files::is_symlink(&path) {
            return Vec::new();
        }
        let entries = fs::read_dir(path).into_iter().flatten().flatten();
        let files = entries.filter(|e| e.file_type().is_ok_and(|t| t.is_file()));
        files.filter_map(|e| e.file_name().into_string().ok()).collect()
    }

    fn documents(&self) -> Result<Overlay, BulkError> {
        documents(&self.root)
    }

    fn bodies(&self, wanted: &[Wanted], ids: &Ids) -> Bodies {
        cache::bodies(&self.root, wanted, ids)
    }

    /// The kernel's lock on the plan's own directory, so it needs no file of its own, holds across
    /// processes, and is let go when a process ends, however it ends. Looking at a plan waits
    /// only while a change of several files is being written.
    fn hold(&self, wait: Duration) -> Result<PlanLock, LockError> {
        if !self.root.is_dir() {
            return Ok(PlanLock::new(None, None)); // being made, so nobody else can have found it yet
        }
        let turn = lock::acquire(&self.root, wait)?;
        let undone = journal::undo(&self.root);
        Ok(PlanLock::new(Some(Box::new(turn)), undone))
    }

    fn save(&self, edits: &Edits, _held: &PlanLock) -> Result<(), ChangeError> {
        save::save(&self.root, edits)
    }

    /// When each directory last had a file made, replaced or removed: every way that git, an editor or
    /// this program changes one, but for those that write in place. And when its settings were written, however they
    /// were: they say whether this version may write to it at all.
    fn mark(&self) -> Mark {
        // Its size too: two writes in one tick of the disk's clock leave the same time.
        let time = |path: PathBuf| {
            let found = fs::metadata(&path).ok()?;
            Some((path, found.modified().ok()?, found.len()))
        };
        let within = |top: &str| {
            fs::read_dir(self.root.join(top))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .collect::<Vec<_>>()
        };
        let tops = ["", "tasks", "archive"].map(|top| self.root.join(top));
        let mut times: Vec<(PathBuf, SystemTime, u64)> = tops
            .into_iter()
            .chain(within("tasks"))
            .chain(within("archive"))
            .chain(REPO_FILES.map(|name| self.root.join(name)))
            .filter_map(time)
            .collect();
        times.sort();
        Mark::of(times)
    }

    fn watch(&self, to: Sender<String>) -> Option<Box<dyn Any>> {
        watch::watch(&self.root, &to, true).map(|w| Box::new(w) as Box<dyn Any>)
    }
}
