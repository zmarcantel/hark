//! Where a plan is kept, behind one trait: what reads a plan or changes it asks for files by their place
//! in it, and doesn't know what's underneath.
//!
//! `Disk` is the one that's used: Markdown files in a repository. Its lock, its journal and its cache are
//! its own affair. `Memory` keeps a plan nowhere else, for a test, or for a plan that comes from elsewhere.
//!
//! A change is saved whole, and only if every file in it still holds what it was worked out from. That's
//! what makes it safe, so anything that can promise it can keep a plan. A turn to change the plan only saves
//! working something out twice.

mod disk;
pub(crate) mod lock;
#[cfg(test)]
mod memory;
#[cfg(test)]
mod tests;

/// Writing to a disk. What takes a plan's lock and its journal to do right is for this crate alone.
pub mod files {
    pub use hark_files::files::{
        FileError, check_no_symlink, create_new, read, stops_on_signals_itself, write_output, write_own,
    };
    pub(crate) use hark_files::files::{
        PASSING, SYMLINK, Scratch, Stamp, Uninterrupted, create_dir_all, is_symlink, keep_scratch, open_lock, read_own,
        remove, remove_dir_if_empty, remove_own, remove_unfinished, symlinks, write,
    };
}
pub mod platform {
    pub use hark_files::platform::{STOPS, browse, copy, is_hung_up, names, settle};
    pub(crate) use hark_files::platform::{make_runnable, open_directory, runnable, trace};
}
pub mod programs {
    pub(crate) use hark_files::programs::on_path;
    pub use hark_files::programs::{command, found};
}

use std::{
    any::Any,
    collections::{BTreeMap, HashMap},
    fmt,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::mpsc::Sender,
    time::Duration,
};

pub(crate) use self::disk::Disk;
pub use self::disk::{Indexed, find_root, index};
#[cfg(test)]
pub(crate) use self::memory::Memory;
pub use crate::storage::lock::{LockError, WAIT};
use crate::{
    change::bulk::BulkError,
    change::{ChangeError, FileChange},
    format::ids::Ids,
    format::place::Place,
    plan::{Files, Overlay},
    storage::files::{FileError, Stamp},
};

/// What files are to hold, by their place in the plan, and what they held.
pub(crate) type Edits = BTreeMap<Place, FileChange>;

/// Every body asked for in lower case, by its file's name, each with the stamp of the file it's from.
pub(crate) type Bodies = HashMap<String, (Stamp, String)>;

pub(crate) trait Storage: fmt::Debug + Send + Sync {
    /// The directory that links leading out of the plan start from, if it's in one.
    fn directory(&self) -> Option<&Path>;

    /// Look at the plan as a whole, before anything else is asked of it.
    fn front(&self) -> Front;

    /// Another after a change of several files has begun or ended, and None while one is being made: what's
    /// read between two that are the same was all there at once, as far as this program's changes go.
    fn consistent_mark(&self) -> Option<Mark>;

    /// Every task file, and what else is there, for a plan that writes its ids like this.
    fn tasks(&self, ids: &Ids) -> (Files, Kept);

    /// What one file holds; None if it isn't there.
    fn read(&self, place: &str) -> Result<Option<Vec<u8>>, FileError>;

    /// The same, and an error if it's reached through a symlink.
    fn read_own(&self, place: &str) -> Result<Option<Vec<u8>>, FileError>;

    /// The names of the files that are directly in a directory of the plan. None if there's no such directory.
    fn names_in(&self, directory: &str) -> Vec<String>;

    /// What one file says; None if it isn't there.
    fn text(&self, place: &str) -> Option<Said> {
        let data = self.read(place).map_err(|e| e.reason()).transpose()?;
        Some(data.and_then(|d| String::from_utf8(d).map_err(|e| format!("not valid UTF-8: {}", e.utf8_error()))))
    }

    /// Every Markdown file, archived ones too: all of them, or an error.
    fn documents(&self) -> Result<Overlay, BulkError>;

    /// The bodies of these, in lower case, where they're kept for searches. What isn't given is read by
    /// whoever asked.
    fn bodies(&self, _wanted: &[Wanted], _ids: &Ids) -> Bodies {
        Bodies::new()
    }

    /// A turn to change the plan: nobody else has one until it's dropped. An error, with nothing done, if
    /// someone keeps it for `wait`. Not to be asked for by whoever has it, who would wait for themself.
    fn hold(&self, wait: Duration) -> Result<PlanLock, LockError>;

    /// Save all of these, or none: and none if a file doesn't hold what it's said to have held.
    fn save(&self, edits: &Edits, held: &PlanLock) -> Result<(), ChangeError>;

    /// Another after anything in the plan has changed.
    fn mark(&self) -> Mark;

    /// Send the place of each file that changes, from anyone, until what this gives is dropped; an empty
    /// one for a change that's more than that. None if it can't tell, and then only `mark` says.
    fn watch(&self, to: Sender<String>) -> Option<Box<dyn Any>>;
}

/// The text of a file, or why it can't be read.
pub(crate) type Said = Result<String, String>;

/// What's known of a plan before any of its files is read.
#[derive(Debug)]
pub(crate) struct Front {
    /// Whether its files may be read at all.
    pub readable: bool,
    /// What's wrong, each with the file it's about.
    pub problems: Vec<(String, String)>,
    /// What there is to say of a change that had been stopped partway, and was undone first.
    pub undone: Option<String>,
}

/// How a cache served a load.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    /// The plan is big enough to have one, and there's somewhere to put it.
    pub stored: bool,
    /// How many files were read, rather than remembered.
    pub read: usize,
}

/// A task file whose body a search looks through.
#[derive(Debug)]
pub(crate) struct Wanted {
    pub name: String,
    pub place: String,
    pub stamp: Stamp,
}

/// Which state a plan is in: only whether two are the same means anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark(u64);

impl Mark {
    pub fn of(state: impl Hash) -> Mark {
        let mut hasher = DefaultHasher::new();
        state.hash(&mut hasher);
        Mark(hasher.finish())
    }
}

/// A turn to change a plan: whatever saves a change asks for one of these, so that nothing can without it.
/// It's over when this is dropped.
pub(crate) struct PlanLock {
    /// Whatever keeps others out.
    _turn: Option<Box<dyn Any + Send>>,
    /// What there is to say of a change that had been stopped partway, and was undone first.
    pub undone: Option<String>,
}

impl PlanLock {
    pub fn new(turn: Option<Box<dyn Any + Send>>, undone: Option<String>) -> PlanLock {
        PlanLock { _turn: turn, undone }
    }
}

impl fmt::Debug for PlanLock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Held")
            .field("undone", &self.undone)
            .finish_non_exhaustive()
    }
}

/// A number for some content, to tell whether it's the same later.
pub(crate) fn digest(data: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    data.hash(&mut hasher);
    hasher.finish()
}
