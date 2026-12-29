//! Work too slow to hold the screen up for: done on threads of its own, while a spinner turns where its
//! result will go.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::Duration,
};

use hark_core::{
    change::archive::ArchiveError,
    change::workspace::Loaded,
    format::item::ItemId,
    history::{Branch, Mention, shown::Shown},
    plan::report::Report,
    plan::schedule::Schedule,
    plan::work::AskedOnBranches,
    plan::{Begun, Plan, Row},
    show::page::Page,
};

/// What a page of text is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Subject {
    Waiting,
    CatchUp,
    Standup,
}

/// What's on its way. One of each is worked on at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Work {
    Risk,
    Steps,
    Schedule,
    ArchivedLinks,
    Questions,
    Git,
    Commit,
    Hashes,
    Reading,
    Archivable,
    Count,
    Page(Subject),
}

impl Work {
    /// What it's working out, to say that it couldn't.
    fn about(self) -> &'static str {
        match self {
            Work::Risk => "what's at risk",
            Work::Steps => "the steps",
            Work::Schedule => "the schedule",
            Work::ArchivedLinks => "the archive's links",
            Work::Questions => "what git says of the plan",
            Work::Git => "the item's branches and commits",
            Work::Commit => "what the commit says",
            Work::Hashes => "which hashes are commits",
            Work::Reading => "what changed",
            Work::Archivable => "what can be archived",
            Work::Count => "how many items match",
            Work::Page(Subject::Waiting) => "what the plan waits for",
            Work::Page(Subject::CatchUp) => "what happened",
            Work::Page(Subject::Standup) => "the standup",
        }
    }
}

/// What came of it.
#[derive(Debug)]
pub enum Found {
    Risk {
        at_risk: HashSet<Row>,
        /// Of those, what's late only for the days that some don't work: `ana's days off`.
        days_off: HashMap<ItemId, String>,
        stale: BTreeSet<ItemId>,
        begun: Begun,
    },
    Steps(Vec<Vec<Row>>),
    Schedule {
        schedule: Box<Schedule>,
        shown: Vec<(Row, usize)>,
        /// The leaves that the time it takes is of.
        counted: BTreeSet<Row>,
    },
    /// What archived files link to: each item with its places in documents.
    ArchivedLinks(Vec<(ItemId, Vec<(PathBuf, String)>)>),
    Questions(Report, Option<AskedOnBranches>),
    Git {
        item: ItemId,
        refs: String,
        branches: Vec<Branch>,
        commits: Vec<Mention>,
    },
    /// None if there's no such commit.
    Commit {
        sha: String,
        shown: Option<Box<Shown>>,
    },
    /// Words that could be commits' hashes, each with the commit that it's one for.
    Hashes(Vec<(String, Option<String>)>),
    /// Nothing moved in git since it was last asked.
    Same,
    Plan(Box<Loaded>),
    Archivable(Result<Vec<ItemId>, ArchiveError>),
    /// How many items a search finds.
    Count {
        query: String,
        many: usize,
    },
    Page(Subject, Page),
    Failed(String),
}

type Task = Box<dyn FnOnce() -> Found + Send>;

pub struct Done {
    pub work: Work,
    /// The plan it was worked out from.
    pub plan: Arc<Plan>,
    pub found: Found,
}

pub struct Jobs {
    to: Sender<Done>,
    from: Receiver<Done>,
    /// What's being done, and what to do of the same kind after it: only the last asked for.
    running: HashMap<Work, Option<(Arc<Plan>, Task)>>,
}

impl Default for Jobs {
    fn default() -> Jobs {
        let (to, from) = channel();
        Jobs {
            to,
            from,
            running: HashMap::new(),
        }
    }
}

impl Jobs {
    pub fn start(&mut self, work: Work, plan: &Arc<Plan>, task: impl FnOnce() -> Found + Send + 'static) {
        let next: (Arc<Plan>, Task) = (Arc::clone(plan), Box::new(task));
        match self.running.get_mut(&work) {
            Some(after) => *after = Some(next),
            None => {
                self.running.insert(work, None);
                self.spawn(work, next);
            }
        }
    }

    fn spawn(&self, work: Work, (plan, task): (Arc<Plan>, Task)) {
        let (to, whose) = (self.to.clone(), Arc::clone(&plan));
        let run = move || {
            // A spinner must never turn for ever, whatever became of what it waits for.
            let found = catch_unwind(AssertUnwindSafe(task))
                .unwrap_or_else(|_| Found::Failed(format!("couldn't work out {}", work.about())));
            let _ = to.send(Done { work, plan, found });
        };
        if let Err(e) = thread::Builder::new().name(format!("{work:?}")).spawn(run) {
            // Nothing to do it with: what waits for it is told.
            let _ = self.to.send(Done {
                work,
                plan: whose,
                found: Found::Failed(e.to_string()),
            });
        }
    }

    pub fn busy(&self, work: Work) -> bool {
        self.running.contains_key(&work)
    }

    pub fn any(&self) -> bool {
        !self.running.is_empty()
    }

    /// Whatever has arrived, waiting this long for the first.
    pub fn arrived(&mut self, wait: Duration) -> Option<Done> {
        let done = if wait.is_zero() {
            self.from.try_recv().ok()?
        } else {
            self.from.recv_timeout(wait).ok()?
        };
        if let Some(next) = self.running.remove(&done.work).flatten() {
            self.running.insert(done.work, None);
            self.spawn(done.work, next);
        }
        Some(done)
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use hark_core::config::Env;

    fn plan() -> Arc<Plan> {
        let directory = tempfile::tempdir().unwrap();
        Arc::new(Plan::load(directory.path(), &Arc::new(Env::default())))
    }

    #[test]
    fn a_panic_in_the_background_is_told() {
        let mut jobs = Jobs::default();
        jobs.start(Work::Steps, &plan(), || panic!("no steps"));
        assert!(jobs.busy(Work::Steps));
        let done = jobs.arrived(Duration::from_secs(20)).unwrap();
        assert!(matches!(done.found, Found::Failed(why) if why == "couldn't work out the steps"));
        assert!(!jobs.any());
    }

    /// Of what's asked for while one is being done, only the last is worth doing.
    #[test]
    fn only_the_last_asked_for_waits() {
        let mut jobs = Jobs::default();
        let (go, wait) = channel::<()>();
        let plan = plan();
        jobs.start(Work::Steps, &plan, move || {
            let _ = wait.recv();
            Found::Steps(Vec::new())
        });
        jobs.start(Work::Steps, &plan, || panic!("never done"));
        jobs.start(Work::Steps, &plan, || Found::Same);
        go.send(()).unwrap();
        assert!(matches!(
            jobs.arrived(Duration::from_secs(20)).unwrap().found,
            Found::Steps(_)
        ));
        assert!(matches!(
            jobs.arrived(Duration::from_secs(20)).unwrap().found,
            Found::Same
        ));
        assert!(!jobs.any());
    }
}
