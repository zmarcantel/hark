//! What a change to several files was about to do, kept in the plan while it's made.
//!
//! Each file is replaced in one step, but several can't be. If the program is killed between two of them,
//! or the machine stops, this file is still there, and whoever next reads the plan or changes it puts back
//! what was there before. So a change is always whole, or not made.
//!
//! It only counts in the directory that it was written in, which it names by its path and its inode: one
//! that came with a clone, or in a copy, is reported and never followed.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::save;
use crate::{
    change::ChangeError,
    storage::Edits,
    storage::files::{self, FileError},
    storage::platform,
    text,
};

/// Starting with a dot, so that nothing takes it for part of the plan.
const FILE: &str = concat!(".", crate::name!(), "-journal");

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Where {
    path: String,
    inode: u64,
}

impl Where {
    fn of(root: &Path) -> Option<Where> {
        let path = fs::canonicalize(root).ok()?;
        let inode = platform::trace(&fs::metadata(&path).ok()?).inode;
        Some(Where {
            path: path.to_string_lossy().into_owned(),
            inode,
        })
    }
}

/// One that's being kept, for a change under way.
pub(crate) struct Journal {
    path: PathBuf,
    directories: BTreeSet<PathBuf>,
}

impl Journal {
    /// Keep what a change is about to do, before any of it is done.
    pub fn begin(root: &Path, edits: &Edits) -> Result<Journal, ChangeError> {
        let path = root.join(FILE);
        if is_left(root) {
            return Err(ChangeError::Interrupted(path));
        }
        let failed = |why: String| {
            ChangeError::Failed(FileError::Io {
                path: path.clone(),
                source: std::io::Error::other(why),
            })
        };
        let data = postcard::to_allocvec(&(Where::of(root), edits)).map_err(|e| failed(e.to_string()))?;
        files::write(root, &path, &data).map_err(ChangeError::Failed)?;
        platform::settle(root); // before any file changes, or a power cut could leave some changed and no journal
        Ok(Journal {
            path,
            directories: save::directories(root, edits),
        })
    }

    /// The change is whole, or it's undone.
    pub fn end(self) -> Result<(), ChangeError> {
        self.directories.iter().for_each(|d| platform::settle(d));
        files::remove_own(&self.path).map_err(|source| {
            ChangeError::Failed(FileError::Io {
                path: self.path.clone(),
                source,
            })
        })?;
        // Or a power cut could bring the journal back, and undo a change that was said to be made.
        self.path.parent().into_iter().for_each(platform::settle);
        Ok(())
    }
}

/// Whether a change is under way, or was when it was stopped.
pub(crate) fn is_left(root: &Path) -> bool {
    fs::symlink_metadata(root.join(FILE)).is_ok()
}

/// One that's a plain file: what a repository brought could be a pipe, which would never end, or lead elsewhere.
fn read(path: &Path) -> Option<Vec<u8>> {
    fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_file())
        .then(|| fs::read(path).ok())
        .flatten()
}

/// Whether there's one that this plan's directory is to go by: one that came in a copy is never followed.
pub(crate) fn is_followed(root: &Path) -> bool {
    let path = root.join(FILE);
    let place = read(&path).and_then(|d| {
        postcard::take_from_bytes::<Option<Where>>(&d)
            .ok()
            .and_then(|(place, _)| place)
    });
    place.is_some() && place == Where::of(root)
}

/// What's wrong with a journal that `undo` left.
pub fn problem(root: &Path) -> (&'static str, String) {
    let why = if is_followed(root) {
        "left by a change that was stopped partway, and couldn't be undone yet: once there's room on the disk, and the plan's \
         files can be written, the next command does that. Don't remove this file: it has what they held"
    } else {
        "left by a change that was stopped partway, and it can't be undone from here: see what's changed with `git diff`, \
         then remove this file"
    };
    (FILE, why.to_owned())
}

/// Undo a change that was stopped partway, if one was. Only while the plan is held. Gives back what there is to say of it.
pub(super) fn undo(root: &Path) -> Option<String> {
    let path = root.join(FILE);
    let data = read(&path)?;
    let (place, edits) = postcard::from_bytes::<(Option<Where>, Edits)>(&data).ok()?;
    if place.is_none() || place != Where::of(root) {
        return None; // not ours to follow
    }
    let undone = save::take_back(root, &edits);
    save::sweep(root, &edits);
    if !undone.failed.is_empty() {
        return None; // the next one to read the plan tries again
    }
    save::directories(root, &edits).iter().for_each(|d| platform::settle(d));
    files::remove_own(&path).ok()?;
    platform::settle(root);
    if undone.files == 0 && undone.changed.is_empty() {
        return None; // none of it had been done
    }
    let mut said = format!(
        "a change to this plan was stopped partway, so it was undone: {} put back as before",
        text::count(undone.files, "file")
    );
    if !undone.changed.is_empty() {
        said += &format!("; changed since then, so left alone: {}", undone.changed.join(", "));
    }
    Some(said)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::disallowed_methods, clippy::unwrap_used)]
    use super::*;
    use crate::{change::FileChange, format::place::Place};

    fn edit(before: Option<&str>, after: Option<&str>) -> FileChange {
        FileChange {
            before: before.map(|b| b.as_bytes().to_vec()),
            after: after.map(|a| a.as_bytes().to_vec()),
        }
    }

    fn plan() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(".plan");
        fs::create_dir_all(root.join("tasks/000")).unwrap();
        for name in ["a", "b", "d"] {
            fs::write(root.join("tasks/000").join(name), "before").unwrap();
        }
        (dir, root)
    }

    fn edits() -> Edits {
        [
            ("tasks/000/a", edit(Some("before"), Some("after"))),
            ("tasks/000/b", edit(Some("before"), Some("after"))),
            ("tasks/001/c", edit(None, Some("new"))),
            ("tasks/000/d", edit(Some("before"), Some("after"))),
        ]
        .into_iter()
        .map(|(place, change)| (Place::from(place), change))
        .collect()
    }

    /// Stopped after some files were written: those are put back, but not one that someone has changed since.
    #[test]
    fn a_change_stopped_partway_is_undone() {
        let (_dir, root) = plan();
        let journal = Journal::begin(&root, &edits()).unwrap();
        assert!(matches!(
            Journal::begin(&root, &edits()),
            Err(ChangeError::Interrupted(_))
        ));
        fs::write(root.join("tasks/000/a"), "after").unwrap();
        fs::create_dir(root.join("tasks/001")).unwrap();
        fs::write(root.join("tasks/001/c"), "new").unwrap();
        fs::write(root.join("tasks/000/d"), "someone else's").unwrap();
        std::mem::forget(journal);
        assert!(is_left(&root) && is_followed(&root));
        let said = undo(&root).unwrap();
        assert_eq!(
            said,
            "a change to this plan was stopped partway, so it was undone: 2 files put back as before; changed since then, so left alone: d"
        );
        assert_eq!(fs::read_to_string(root.join("tasks/000/a")).unwrap(), "before");
        assert_eq!(fs::read_to_string(root.join("tasks/000/d")).unwrap(), "someone else's");
        assert!(!root.join("tasks/001").exists() && !is_left(&root));
    }

    /// What can't be put back now may be later, so its journal stays for the next command to try again.
    #[test]
    fn a_change_that_cant_be_undone_yet_is_tried_again() {
        let (_dir, root) = plan();
        std::mem::forget(Journal::begin(&root, &edits()).unwrap());
        let (a, b) = (root.join("tasks/000/a"), root.join("tasks/000/b"));
        fs::write(&b, "after").unwrap();
        // It can't be read, nor written.
        fs::remove_file(&a).unwrap();
        fs::create_dir(&a).unwrap();
        assert_eq!(undo(&root), None);
        assert!(is_left(&root) && is_followed(&root));
        fs::remove_dir(&a).unwrap();
        fs::write(&a, "after").unwrap();
        let said = undo(&root).unwrap();
        assert!(said.ends_with("1 file put back as before"), "{said}");
        for file in [a, b] {
            assert_eq!(fs::read_to_string(file).unwrap(), "before");
        }
        assert!(!is_left(&root));
    }

    #[test]
    fn a_change_stopped_before_it_began_leaves_nothing_to_say() {
        let (_dir, root) = plan();
        std::mem::forget(Journal::begin(&root, &edits()).unwrap());
        assert_eq!(undo(&root), None);
        assert!(!is_left(&root));
        assert_eq!(fs::read_to_string(root.join("tasks/000/a")).unwrap(), "before");
    }

    /// One that came in a copy, or a clone, is about other files than these.
    #[test]
    fn a_journal_from_elsewhere_is_never_followed() {
        let (dir, root) = plan();
        std::mem::forget(Journal::begin(&root, &edits()).unwrap());
        fs::write(root.join("tasks/000/a"), "after").unwrap();
        let copy = dir.path().join("copy");
        fs::create_dir_all(copy.join("tasks/000")).unwrap();
        fs::copy(root.join(FILE), copy.join(FILE)).unwrap();
        fs::write(copy.join("tasks/000/a"), "after").unwrap();
        assert!(is_left(&copy) && !is_followed(&copy));
        assert_eq!(undo(&copy), None);
        assert_eq!(fs::read_to_string(copy.join("tasks/000/a")).unwrap(), "after");
        assert!(is_left(&copy));
    }

    /// What a change empties is taken away: a bucket, and the archive with its last file. tasks/ stays.
    #[test]
    fn what_a_change_empties_goes_with_it() {
        let (_dir, root) = plan();
        fs::create_dir_all(root.join("archive/002")).unwrap();
        fs::write(root.join("archive/002/e"), "done").unwrap();
        let gone: Edits = ["tasks/000/a", "tasks/000/b", "tasks/000/d"]
            .into_iter()
            .map(|place| (Place::from(place), edit(Some("before"), None)))
            .chain([
                (Place::from("archive/002/e"), edit(Some("done"), None)),
                (Place::from("tasks/003/e"), edit(None, Some("done"))),
            ])
            .collect();
        save::save(&root, &gone).unwrap();
        assert!(
            !root.join("tasks/000").exists() && !root.join("archive").exists() && root.join("tasks/003/e").exists()
        );
        // Taken back, what it made goes too.
        assert_eq!(save::take_back(&root, &gone).files, 5);
        assert!(
            !root.join("tasks/003").exists()
                && root.join("tasks/000/a").exists()
                && root.join("archive/002/e").exists()
        );
    }
}
