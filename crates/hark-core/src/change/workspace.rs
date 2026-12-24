//! A plan to work on: the one way that the command line and the terminal UI change it.
//!
//! Whoever asks, a change is made from the plan as it is on disk at that moment, while it's held, and
//! today. A command reads the plan for each change; the terminal UI has read it already, and reads again
//! only what it hasn't heard of. That's all the difference there is.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};

use crate::{
    change::ops::EditError,
    change::{Change, ChangeError, check_format, tidy::tidy_held},
    config::Env,
    format::place::Place,
    plan::report::Problem,
    plan::{Plan, Source},
    storage::{Disk, LockError, Mark, PlanLock, Storage},
};

/// The state of the plan, and of what's read from outside it: what says who you are, and your settings.
type Marks = (Mark, Mark, Option<SystemTime>);

fn marks(source: &Source, env: &Env) -> Marks {
    let yours = env
        .user_file()
        .and_then(|path| fs::metadata(path).and_then(|m| m.modified()).ok());
    (source.storage.mark(), source.history.mark(env), yours)
}

/// A plan as it was read, with the marks from before that: a change made while it was being read shows
/// in them as news.
#[derive(Debug)]
pub struct Loaded {
    pub plan: Plan,
    marks: Marks,
    /// How many of its files were put in order as it was read.
    pub tidied: usize,
}

impl Loaded {
    /// The plan in the directory `root`.
    pub fn load(root: &Path, env: &Arc<Env>) -> Loaded {
        Loaded::load_from(Source::on_disk(root), env)
    }

    pub(crate) fn load_from(source: Source, env: &Arc<Env>) -> Loaded {
        let marks = marks(&source, env);
        Loaded {
            plan: Plan::load_from(source, env),
            marks,
            tidied: 0,
        }
    }

    /// `plan`, with what's in these files now, by their place in it; an empty one is all of it.
    pub fn reread(plan: &Plan, changed: HashSet<String>) -> Loaded {
        let marks = marks(&plan.source(), &plan.env);
        Loaded {
            plan: plan.reread_files(changed),
            marks,
            tidied: 0,
        }
    }
}

/// A change that was made, or with nothing written, one that could be.
#[derive(Debug)]
pub struct Made {
    pub change: Change,
    /// Warnings that the plan didn't have before it.
    pub warnings: Vec<Problem>,
}

#[derive(Debug)]
pub struct Workspace {
    plan: Arc<Plan>,
    /// How many plans it has had before this one.
    swaps: u64,
    marks: Marks,
    /// How long to wait for someone else's change.
    wait: Duration,
    /// The plan, held since before it was read: the next change needn't look whether it's behind.
    held: Option<PlanLock>,
    /// The places of files that the system said changed, and the plan doesn't have yet.
    changed: HashSet<String>,
    /// Whether some that did are being read: until that's taken in, the plan is without them.
    reading: bool,
    /// What was last written here: hearing that it changed is no news.
    wrote: BTreeMap<Place, Option<Vec<u8>>>,
    /// What there is to say of a change that had been stopped partway, and was undone.
    undone: Option<String>,
    /// How many files were put in shape when it was read.
    pub tidied: usize,
}

impl Workspace {
    pub fn open(root: &Path, env: &Arc<Env>, wait: Duration) -> Workspace {
        Workspace::new(Loaded::load(root, env), wait)
    }

    /// Hold the plan and then read it, for a change that's about to be made: so that one who has to wait
    /// for others reads it once, after them. It's let go with that change, or with what has to be asked
    /// first: nobody's change waits for a person.
    pub fn hold(root: &Path, env: &Arc<Env>, wait: Duration) -> Result<Workspace, LockError> {
        let held = Disk::at(root).hold(wait)?;
        let mut space = Workspace::open(root, env, wait);
        space.undone = held.undone.clone().or(space.undone);
        space.tidied = tidy_held(&space.plan, Some(&held));
        space.held = Some(held);
        Ok(space)
    }

    pub fn new(read: Loaded, wait: Duration) -> Workspace {
        let undone = read.plan.undone.clone();
        Workspace {
            plan: Arc::new(read.plan),
            swaps: 0,
            marks: read.marks,
            wait,
            held: None,
            changed: HashSet::new(),
            reading: false,
            wrote: BTreeMap::new(),
            undone,
            tidied: 0,
        }
    }

    pub fn plan(&self) -> &Arc<Plan> {
        &self.plan
    }

    /// Which plan it has: another number once it has another.
    pub fn generation(&self) -> u64 {
        self.swaps
    }

    fn swap(&mut self, plan: Plan) {
        let before = std::mem::replace(&mut self.plan, Arc::new(plan));
        self.swaps += 1;
        rayon::spawn(move || drop(before)); // a big plan takes a while to free, and nobody needs to wait
    }

    /// What there is to say, once, of a change that was undone.
    pub fn take_undone(&mut self) -> Option<String> {
        self.undone.take()
    }

    // -- what others change --------------------------------------------------------------------

    /// The system said that these files changed.
    pub fn note_changed(&mut self, changed: impl IntoIterator<Item = String>) {
        self.changed.extend(changed);
    }

    /// What has changed since the plan was read, for `Loaded::reread`. None if nothing has.
    pub fn take_changed(&mut self) -> Option<HashSet<String>> {
        let news = |place: &String| {
            self.wrote
                .get(place.as_str())
                .is_none_or(|data| self.plan.storage.read(place).ok().flatten() != *data)
        };
        self.changed.retain(news);
        self.wrote.clear();
        if self.changed.is_empty() && !self.is_another_day() {
            return None;
        }
        let mut changed = std::mem::take(&mut self.changed);
        if self.is_another_day() {
            changed.insert(String::new()); // all of it
        }
        self.reading = true;
        Some(changed)
    }

    /// Take in what was read again, in place of the plan that it was read from.
    pub fn replace_plan(&mut self, read: Loaded) {
        self.undone = read.plan.undone.clone().or(self.undone.take());
        self.swap(read.plan);
        self.marks = read.marks;
        self.reading = false;
    }

    /// Read the whole plan again.
    pub fn reload(&mut self) {
        self.changed.clear();
        self.replace_plan(Loaded::load_from(self.plan.source(), &self.plan.env));
    }

    /// Whether the plan on disk may be another than this one, or this one is another day's.
    pub fn is_behind(&self) -> bool {
        self.is_another_day() || marks(&self.plan.source(), &self.plan.env) != self.marks
    }

    /// Whether the day has changed since the plan was read: what's due, and the dates that a change
    /// writes, go by it.
    fn is_another_day(&self) -> bool {
        self.plan.today != crate::plan::today(&self.plan.env, &self.plan.zone)
    }

    // -- changing ------------------------------------------------------------------------------

    /// Make a change to the plan as it is on disk now, while it's held. `make` is given that plan, and
    /// gives back the change. One that changes nothing isn't an error, and writes nothing.
    pub(crate) fn change<E: From<ChangeError> + From<LockError>>(
        &mut self,
        make: impl FnOnce(&Plan) -> Result<Change, E>,
    ) -> Result<Made, E> {
        let source = self.plan.source();
        let already = self.held.take();
        let is_current = already.is_some(); // nobody can have changed it since
        let held = already.map_or_else(|| source.storage.hold(self.wait), Ok)?;
        self.undone = held.undone.clone().or(self.undone.take());
        if is_current {
            self.changed.clear();
        } else if self.reading
            || !self.changed.is_empty()
            || self.is_another_day()
            || marks(&source, &self.plan.env) != self.marks
        {
            self.reload();
        }
        check_format(&self.plan)?;
        let change = make(&self.plan)?;
        if change.is_empty() {
            return Ok(Made {
                change,
                warnings: Vec::new(),
            });
        }
        let after = change.apply(&self.plan, &held)?;
        self.marks = marks(&source, &self.plan.env);
        drop(held); // whoever is next needn't wait for the rest
        self.wrote
            .extend(change.files.iter().map(|(place, f)| (place.clone(), f.after.clone())));
        let warnings = new_warnings(&self.plan, &after);
        self.swap(after);
        Ok(Made { change, warnings })
    }

    /// Take back a change that was made here, if nobody has changed the same files since.
    pub fn undo(&mut self, change: &Change) -> Result<Made, EditError> {
        self.change(|_| Ok(change.reversed()))
    }

    /// Make a change again that was taken back.
    pub fn redo(&mut self, change: &Change) -> Result<Made, EditError> {
        self.change(|_| Ok(change.clone()))
    }

    /// Work a change out and check it as `change` does, and write nothing.
    pub(crate) fn preview_change<E: From<ChangeError>>(
        &self,
        make: impl FnOnce(&Plan) -> Result<Change, E>,
    ) -> Result<Made, E> {
        check_format(&self.plan)?;
        let change = make(&self.plan)?;
        if change.is_empty() {
            return Ok(Made {
                change,
                warnings: Vec::new(),
            });
        }
        let after = change.check(&self.plan)?;
        let warnings = new_warnings(&self.plan, &after);
        Ok(Made { change, warnings })
    }
}

fn new_warnings(before: &Plan, after: &Plan) -> Vec<Problem> {
    let before = before.full_report().warnings();
    after
        .full_report()
        .warnings()
        .into_iter()
        .filter(|w| !before.contains(w))
        .collect()
}
