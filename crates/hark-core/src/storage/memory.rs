//! A plan that's only in memory.

use std::{
    any::Any,
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc::Sender},
    time::Duration,
};

use super::{Edits, Front, Kept, LockError, Mark, PlanLock, Storage};
use crate::{
    change::bulk::BulkError,
    change::{ChangeError, check_unchanged},
    format::ids::Ids,
    format::place::Place,
    plan::{Files, Overlay},
    storage::files::FileError,
};

#[derive(Debug, Default)]
struct State {
    files: BTreeMap<Place, Vec<u8>>,
    /// How many changes there have been.
    changes: u64,
    listening: Vec<Sender<String>>,
}

#[derive(Debug, Default)]
struct Turns {
    taken: Mutex<bool>,
    over: Condvar,
}

struct Turn(Arc<Turns>);

impl Drop for Turn {
    fn drop(&mut self) {
        *locked(&self.0.taken) = false;
        self.0.over.notify_one();
    }
}

/// Files by their place in the plan, like `tasks/000/T00001-a.md`.
#[derive(Debug, Default)]
pub(crate) struct Memory {
    state: Mutex<State>,
    turns: Arc<Turns>,
}

/// One that panicked while it had this left nothing half done: each use is one step.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Memory {
    pub fn holding<P: Into<Place>, D: Into<Vec<u8>>>(files: impl IntoIterator<Item = (P, D)>) -> Memory {
        let files = files
            .into_iter()
            .map(|(place, data)| (place.into(), data.into()))
            .collect();
        Memory {
            state: Mutex::new(State {
                files,
                ..State::default()
            }),
            turns: Arc::default(),
        }
    }

    fn data(&self, place: &str) -> Option<Vec<u8>> {
        locked(&self.state).files.get(place).cloned()
    }
}

impl Storage for Memory {
    fn directory(&self) -> Option<&Path> {
        None
    }

    fn front(&self) -> Front {
        Front {
            readable: true,
            problems: Vec::new(),
            undone: None,
        }
    }

    fn consistent_mark(&self) -> Option<Mark> {
        Some(self.mark())
    }

    fn tasks(&self, ids: &Ids) -> (Files, Kept) {
        let all: Overlay = locked(&self.state)
            .files
            .iter()
            .map(|(place, data)| (place.clone(), Some(data.clone())))
            .collect();
        let mut files = Files::default().with(&all, ids);
        files.forget_overlay();
        (files, Kept::default())
    }

    fn read(&self, place: &str) -> Result<Option<Vec<u8>>, FileError> {
        Ok(self.data(place))
    }

    fn read_own(&self, place: &str) -> Result<Option<Vec<u8>>, FileError> {
        self.read(place)
    }

    fn names_in(&self, directory: &str) -> Vec<String> {
        let state = locked(&self.state);
        let inside = |place: &Place| {
            let name = place.strip_prefix(directory)?.strip_prefix('/')?;
            (!name.contains('/')).then(|| name.to_owned())
        };
        state.files.keys().filter_map(inside).collect()
    }

    fn documents(&self) -> Result<Overlay, BulkError> {
        let state = locked(&self.state);
        let documents = state.files.iter().filter(|(place, _)| place.ends_with(".md"));
        Ok(documents
            .map(|(place, data)| (place.clone(), Some(data.clone())))
            .collect())
    }

    fn hold(&self, wait: Duration) -> Result<PlanLock, LockError> {
        let taken = locked(&self.turns.taken);
        let waited = self.turns.over.wait_timeout_while(taken, wait, |taken| *taken);
        let (mut taken, out) = waited.unwrap_or_else(PoisonError::into_inner);
        if out.timed_out() && *taken {
            return Err(LockError::Busy(wait));
        }
        *taken = true;
        Ok(PlanLock::new(Some(Box::new(Turn(Arc::clone(&self.turns)))), None))
    }

    fn save(&self, edits: &Edits, _held: &PlanLock) -> Result<(), ChangeError> {
        let mut state = locked(&self.state);
        edits
            .iter()
            .try_for_each(|(place, edit)| check_unchanged(place, edit, state.files.get(place.as_str())))?;
        for (place, edit) in edits {
            match &edit.after {
                Some(data) => state.files.insert(place.clone(), data.clone()),
                None => state.files.remove(place),
            };
            state.listening.retain(|to| to.send(place.to_string()).is_ok());
        }
        state.changes += 1;
        Ok(())
    }

    fn mark(&self) -> Mark {
        Mark::of(locked(&self.state).changes)
    }

    fn watch(&self, to: Sender<String>) -> Option<Box<dyn Any>> {
        locked(&self.state).listening.push(to);
        Some(Box::new(()))
    }
}
