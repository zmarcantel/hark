//! Saving a change: all of it, or none.

use crate::format::place::name_of;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use super::journal::Journal;
use crate::{
    change::{ChangeError, FileChange, check_unchanged},
    format::place::Place,
    format::place::{ARCHIVE, ARCHIVE_IN},
    git,
    storage::Edits,
    storage::files::{self, FileError, Uninterrupted},
};

/// The files that are to hold something, and those that are to go.
type Sides<'e> = (Vec<(&'e Place, &'e FileChange)>, Vec<(&'e Place, &'e FileChange)>);

fn put(root: &Path, place: &str, data: &Option<Vec<u8>>) -> Result<(), FileError> {
    match data {
        Some(data) => files::write(root, &root.join(place), data),
        None => files::remove(root, &root.join(place)),
    }
}

fn check(root: &Path, place: &str, file: &FileChange) -> Result<(), ChangeError> {
    check_unchanged(
        place,
        file,
        files::read(&root.join(place)).map_err(ChangeError::Failed)?.as_ref(),
    )
}

/// What came of giving files back what they held.
#[derive(Debug, Default)]
pub(super) struct Undone {
    /// How many were put back.
    pub files: usize,
    /// Those that someone has changed since, which were left alone.
    pub changed: Vec<String>,
    /// Why others couldn't be.
    pub failed: Vec<String>,
}

pub(super) fn save(root: &Path, edits: &Edits) -> Result<(), ChangeError> {
    edits.iter().try_for_each(|(place, file)| check(root, place, file))?;
    git::exclude_locally(root, files::PASSING);
    let _whole = Uninterrupted::begin();
    // One file is replaced in one step, so it needs none.
    let journal = if edits.len() > 1 {
        Some(Journal::begin(root, edits)?)
    } else {
        None
    };
    // What's new before what goes, so that a moved file is never in neither place.
    let (coming, going): Sides<'_> = edits.iter().partition(|(_, f)| f.after.is_some());
    let mut done = BTreeMap::new();
    for (place, file) in coming.into_iter().chain(going) {
        // Looked at again: another program may have saved it while the ones before were written.
        let made = check(root, place, file).and_then(|()| put(root, place, &file.after).map_err(ChangeError::Failed));
        if let Err(why) = made {
            let Undone { changed, failed, .. } = take_back(root, &done);
            let stuck: Vec<String> = failed
                .into_iter()
                .map(|why| format!("{why}; the next command tries again"))
                .chain(changed.into_iter().map(|f| format!("{f}: changed meanwhile")))
                .collect();
            if !stuck.is_empty() {
                return Err(ChangeError::Stuck(stuck));
            }
            journal.map_or(Ok(()), Journal::end)?;
            return Err(why);
        }
        done.insert(place.clone(), file.clone());
    }
    tidy(
        root,
        edits.iter().filter(|(_, f)| f.after.is_none()).map(|(place, _)| place),
    );
    journal.map_or(Ok(()), Journal::end)
}

/// Give each file what it held before this change, if it holds what this gave it.
pub(super) fn take_back(root: &Path, edits: &Edits) -> Undone {
    let mut out = Undone::default();
    let (back, gone): Sides<'_> = edits.iter().partition(|(_, f)| f.before.is_some());
    for (place, file) in back.into_iter().chain(gone) {
        match files::read(&place.on_disk(root)) {
            Ok(now) if now == file.before => {}
            Ok(now) if now == file.after => match put(root, place, &file.before) {
                Ok(()) => out.files += 1,
                Err(e) => out.failed.push(e.to_string()),
            },
            Ok(_) => out.changed.push(name_of(place).to_owned()),
            Err(e) => out.failed.push(e.to_string()),
        }
    }
    tidy(
        root,
        edits.iter().filter(|(_, f)| f.before.is_none()).map(|(place, _)| place),
    );
    out
}

/// Take away what a write that was stopped left beside these files.
pub(super) fn sweep(root: &Path, edits: &Edits) {
    directories(root, edits)
        .iter()
        .for_each(|d| files::remove_unfinished(d));
}

/// Where these files are, and what those directories are in, since one may be new.
pub(super) fn directories(root: &Path, edits: &Edits) -> BTreeSet<PathBuf> {
    let above = |place: &Place| {
        Path::new(place.as_str())
            .ancestors()
            .skip(1)
            .map(|d| root.join(d))
            .collect::<Vec<_>>()
    };
    edits.keys().flat_map(above).collect()
}

/// Take away the buckets that were emptied when these files went, and the archive with its last one.
/// tasks/ stays even if empty: a plan needs it.
fn tidy<'e>(root: &Path, gone: impl Iterator<Item = &'e Place>) {
    for place in gone {
        if let Some((bucket, _)) = place.rsplit_once('/').filter(|(b, _)| b.contains('/')) {
            files::remove_dir_if_empty(&root.join(bucket));
        }
        if place.starts_with(ARCHIVE_IN) {
            files::remove_dir_if_empty(&root.join(ARCHIVE));
        }
    }
}
