//! Which files a plan has, and what each says: what's read, or supposed.

use std::{collections::BTreeMap, sync::Arc};

use crate::{
    format::ids::{Ids, split_any_name},
    format::item::ItemId,
    format::parse::{Facts, read_facts},
    format::place::{ARCHIVE_IN, Place, TASKS_IN},
    plan::report::{Part, Report},
    storage::files::{self, Stamp},
};

/// What some files hold, by their place in the plan, like `tasks/000/T00001-a.md`; None for one that
/// isn't there.
pub type Overlay = BTreeMap<Place, Option<Vec<u8>>>;

#[derive(Debug, Clone)]
pub(crate) struct TaskFile {
    pub bucket: String,
    pub facts: Arc<Facts>,
    /// Its file's, in a plan with a store. None for one that was supposed, or that changed only just now.
    pub stamp: Option<Stamp>,
}

/// Everything read of a plan's files.
#[derive(Debug, Clone, Default)]
pub(crate) struct Files {
    /// Every task file in its bucket in tasks/, by name.
    pub tasks: BTreeMap<String, TaskFile>,
    /// Each archived item's place in archive/. They're listed, never read: their ids stay taken, and
    /// nothing live may point at them, so their contents don't matter to anything here.
    pub archived: BTreeMap<ItemId, String>,
    /// What else is in tasks/ and archive/, and what's wrong with each.
    strays: BTreeMap<String, String>,
    /// A directory that can't be listed, and why.
    pub(super) unlisted: Option<String>,
    /// No tasks/ at all.
    pub(super) missing: bool,
    /// What the files that were supposed, not read, hold.
    pub overlay: Overlay,
}

/// What a file in tasks/ or archive/ is.
enum Found<'p> {
    Task {
        bucket: &'p str,
        name: &'p str,
        id: &'p str,
    },
    Stray(String),
    /// Something of another program's, or of a write under way.
    Hidden,
}

/// What a place like `tasks/000/T00001-a.md` is.
fn classify<'p>(place: &'p str, ids: &Ids) -> Found<'p> {
    let parts: Vec<&str> = place.split('/').collect();
    if parts.iter().any(|p| p.starts_with('.')) {
        return Found::Hidden;
    }
    let (Some(&top), Some(&name)) = (parts.first(), parts.last()) else {
        return Found::Hidden;
    };
    if let Some((id, _)) = ids.split_name(name) {
        let bucket = ids.bucket(id);
        return match parts.as_slice() {
            [_, b, _] if *b == bucket => Found::Task { bucket: b, name, id },
            _ => Found::Stray(format!("belongs in {top}/{bucket}/, by its id")),
        };
    }
    Found::Stray(match split_any_name(name) {
        Some((prefix, ..)) if prefix != ids.prefix => format!(
            "uses the prefix {prefix}, but id_prefix is {}: a plan's prefix can't change once it has ids; put id_prefix back",
            ids.prefix
        ),
        _ => format!(
            "not a task file: expected {top}/<bucket>/{}-<slug>.md",
            ids.format(0x2A)
        ),
    })
}

impl Files {
    /// No tasks/ at all, if `missing`.
    pub(crate) fn new(missing: bool) -> Files {
        Files {
            missing,
            ..Files::default()
        }
    }

    /// Take in what was listed of another directory.
    pub(crate) fn take(&mut self, other: Files) {
        self.archived.extend(other.archived);
        self.strays.extend(other.strays);
        self.unlisted = self.unlisted.take().or(other.unlisted);
    }

    /// A directory couldn't be listed: there may be more than what's here.
    pub(crate) fn cannot_list(&mut self, place: &str, why: &str) {
        self.strays.insert(place.to_owned(), format!("can't list it: {why}"));
        self.unlisted.get_or_insert_with(|| format!("{place}: {why}"));
    }

    pub(crate) fn symlink(&mut self, place: String) {
        // .#name is Emacs, editing name.
        if !place.contains("/.#") {
            self.strays.insert(place, files::SYMLINK.to_owned());
        }
    }

    pub(crate) fn stray(&mut self, place: String, why: String) {
        if !place.contains("/.") {
            self.strays.insert(place, why);
        }
    }

    /// Put a file where it belongs: the archive, or the strays; or, for a task file, give back its
    /// bucket and name, to be read.
    pub(crate) fn place(&mut self, place: &str, ids: &Ids) -> Option<(String, String)> {
        match classify(place, ids) {
            Found::Task { bucket, name, .. } if place.starts_with(TASKS_IN) => {
                return Some((bucket.to_owned(), name.to_owned()));
            }
            Found::Task { bucket, name, id } => {
                self.archived.insert(ItemId::from(id), format!("{bucket}/{name}"));
            }
            Found::Stray(why) => self.stray(place.to_owned(), why),
            Found::Hidden => {}
        }
        None
    }

    /// These files with some changed.
    pub fn with(&self, changes: &Overlay, ids: &Ids) -> Files {
        let mut out = self.clone();
        // A directory inside a bucket is a stray as a whole: nothing in it is an item, now or after.
        let changes = || changes.iter().filter(|(place, _)| place.split('/').count() <= 3);
        for (place, data) in changes() {
            out.overlay.insert(place.clone(), data.clone());
            if !place.starts_with(TASKS_IN) && !place.starts_with(ARCHIVE_IN) {
                continue;
            }
            out.strays.remove(place.as_str());
            // A file that goes takes its item along only if that's where the item is: there may be a copy.
            if data.is_none() && self.has(place, ids) {
                match classify(place, ids) {
                    Found::Task { name, .. } if place.starts_with(TASKS_IN) => drop(out.tasks.remove(name)),
                    Found::Task { id, .. } => drop(out.archived.remove(id)),
                    _ => {}
                }
            }
        }
        // Second, so that a file that moved is where it went, whichever came first.
        for (place, data) in changes() {
            let top = place.starts_with(TASKS_IN) || place.starts_with(ARCHIVE_IN);
            if let (true, Some(data)) = (top, data)
                && let Some((bucket, name)) = out.place(place, ids)
            {
                let facts = Arc::new(read_facts(data, &name, ids));
                out.tasks.insert(
                    name,
                    TaskFile {
                        bucket,
                        facts,
                        stamp: None,
                    },
                );
                out.missing = false;
            }
        }
        out
    }

    /// The names of the files that are where they don't belong.
    pub fn misplaced(&self) -> impl Iterator<Item = &str> {
        self.strays.keys().filter_map(|place| place.rsplit('/').next())
    }

    /// What was supposed is on disk now.
    pub(crate) fn forget_overlay(&mut self) {
        self.overlay.clear();
    }

    /// What's wrong with the files, each on its own.
    pub fn tell(&self, report: &mut Report, configured: bool) {
        // A plan with a config but no items yet, as `hark init` leaves it, is new, not broken.
        if self.missing && !configured {
            report.error(Part::Files, "tasks", "no tasks directory");
        }
        for (place, why) in &self.strays {
            report.error(Part::Files, place, why);
        }
        for (name, file) in &self.tasks {
            if let Some(why) = &file.facts.conflict {
                report.error(Part::Conflict(name.clone()), name, why);
            }
            for (severity, message) in &file.facts.problems {
                report.add(Part::File(name.clone()), *severity, name, message);
            }
        }
    }

    /// Whether there's an item's file at a place, live or archived, for a link to lead to.
    pub fn has(&self, place: &str, ids: &Ids) -> bool {
        match classify(place, ids) {
            Found::Task { bucket, name, .. } if place.starts_with(TASKS_IN) => {
                self.tasks.get(name).is_some_and(|f| f.bucket == bucket)
            }
            Found::Task { bucket, name, id } if place.starts_with(ARCHIVE_IN) => {
                self.archived.get(id).and_then(|at| at.split_once('/')) == Some((bucket, name))
            }
            _ => false,
        }
    }
}
