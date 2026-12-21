//! What's said to have changed in the plan, once it has settled.

use std::{
    any::Any,
    collections::HashSet,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

use hark_core::plan::Plan;

/// How long after a change to wait for the rest of it: a pull or a save makes several at once.
const SETTLE: Duration = Duration::from_millis(150);

pub struct Watch {
    /// Watches until it's dropped.
    _watcher: Option<Box<dyn Any>>,
    heard: Receiver<String>,
    changed: HashSet<String>,
    since: Option<Instant>,
}

impl Watch {
    /// Nothing is ever heard: for a test.
    pub fn nothing() -> Watch {
        Watch {
            _watcher: None,
            heard: channel().1,
            changed: HashSet::new(),
            since: None,
        }
    }

    pub fn new(plan: &Plan) -> Watch {
        let (to, heard) = channel();
        Watch {
            _watcher: plan.watch(to),
            heard,
            changed: HashSet::new(),
            since: None,
        }
    }

    /// The places of what has changed, once it has settled; nothing until then.
    pub fn changed(&mut self) -> HashSet<String> {
        for place in self.heard.try_iter() {
            self.changed.insert(place);
            self.since.get_or_insert_with(Instant::now);
        }
        if self.since.is_some_and(|since| since.elapsed() >= SETTLE) {
            self.since = None;
            return std::mem::take(&mut self.changed);
        }
        HashSet::new()
    }

    pub fn is_settling(&self) -> bool {
        self.since.is_some()
    }
}
