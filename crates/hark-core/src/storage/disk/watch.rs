//! Notices that the plan's files changed, from the system: whether by git, an editor, or another program.

use std::{path::Path, sync::mpsc::Sender, time::Duration};

use notify::{
    Config, Event, EventKind, PollWatcher, RecommendedWatcher, RecursiveMode, Watcher,
    event::{ModifyKind, RenameMode},
};

/// Where there are no notices to be had, how often to look.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// The places that a notice says changed: an empty one for the plan as a whole. Reading a file is none of
/// them; nor is a directory changing, which it does whenever something in it does, as another notice says.
fn changed(event: notify::Result<Event>, root: &Path) -> Vec<String> {
    let whole = || vec![String::new()];
    let Ok(event) = event else { return whole() };
    if event.need_rescan() {
        return whole(); // some were lost, so read it all
    }
    let place = |path: &std::path::PathBuf| {
        path.strip_prefix(root)
            .ok()
            .and_then(Path::to_str)
            .unwrap_or_default()
            .to_owned()
    };
    let counts = match event.kind {
        EventKind::Create(_)
        | EventKind::Remove(_)
        | EventKind::Modify(ModifyKind::Name(RenameMode::Any | RenameMode::Both)) => true,
        EventKind::Modify(_) | EventKind::Any => event.paths.iter().any(|p| !p.is_dir()),
        EventKind::Access(_) | EventKind::Other => false,
    };
    if counts {
        event.paths.iter().map(place).collect()
    } else {
        Vec::new()
    }
}

/// Send what changes until what this gives is dropped: by being told, where the system can tell; else by
/// looking.
pub(super) fn watch(root: &Path, to: &Sender<String>, told_if_can: bool) -> Option<Box<dyn Watcher + Send>> {
    // The system names a file by its real path, which needn't be how the plan's is known.
    let real = root.canonicalize().unwrap_or_else(|_| root.to_owned());
    let hear = || {
        let (to, real) = (to.clone(), real.clone());
        move |event| changed(event, &real).into_iter().for_each(|place| drop(to.send(place)))
    };
    let told = || -> notify::Result<Box<dyn Watcher + Send>> {
        let mut watcher = RecommendedWatcher::new(hear(), Config::default())?;
        watcher.watch(&real, RecursiveMode::Recursive)?;
        Ok(Box::new(watcher))
    };
    let looking = || -> notify::Result<Box<dyn Watcher + Send>> {
        let mut watcher = PollWatcher::new(hear(), Config::default().with_poll_interval(LOOK_EVERY))?;
        watcher.watch(&real, RecursiveMode::Recursive)?;
        Ok(Box::new(watcher))
    };
    if told_if_can {
        told().or_else(|_| looking())
    } else {
        looking()
    }
    .ok()
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, clippy::unwrap_used)]
mod tests {
    use notify::event::{AccessKind, AccessMode, CreateKind, DataChange, Flag, RemoveKind};

    use std::{path::PathBuf, sync::mpsc::channel, time::Instant};

    use super::*;

    /// Linux also says when a file is opened or closed, which reading the plan does: taking that for a
    /// change would have it read the plan for ever.
    #[test]
    fn only_changes_count() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let [a, b] = ["tasks/000/a.md", "tasks/000/b.md"].map(str::to_owned);
        let heard = |kind: EventKind, places: &[&str]| {
            let event = Event {
                kind,
                paths: places.iter().map(|p| root.join(p)).collect::<Vec<PathBuf>>(),
                ..Event::default()
            };
            changed(Ok(event), root)
        };
        for kind in [
            EventKind::Create(CreateKind::File),
            EventKind::Remove(RemoveKind::File),
            EventKind::Modify(ModifyKind::Data(DataChange::Any)),
            EventKind::Modify(ModifyKind::Name(RenameMode::Any)),
        ] {
            assert_eq!(heard(kind, &[&a]), vec![a.clone()], "{kind:?}");
        }
        assert_eq!(
            heard(EventKind::Modify(ModifyKind::Name(RenameMode::Both)), &[&a, &b]),
            vec![a.clone(), b]
        );
        for mode in [AccessMode::Read, AccessMode::Write, AccessMode::Any] {
            assert_eq!(
                heard(EventKind::Access(AccessKind::Open(mode)), &[&a]),
                Vec::<String>::new()
            );
            assert_eq!(
                heard(EventKind::Access(AccessKind::Close(mode)), &[&a]),
                Vec::<String>::new()
            );
        }
        assert_eq!(heard(EventKind::Modify(ModifyKind::Any), &[""]), Vec::<String>::new()); // what's in it has its own
        assert_eq!(
            changed(Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan)), root),
            vec![String::new()]
        );
        assert_eq!(changed(Err(notify::Error::generic("lost")), root), vec![String::new()]);
    }

    #[test]
    fn it_looks_where_it_is_not_told() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("a.md");
        std::fs::write(&file, "one").unwrap();
        let (to, heard) = channel();
        let _watching = watch(directory.path(), &to, false).unwrap();
        std::thread::sleep(Duration::from_millis(1100)); // so that it's also later by a file system's coarser clock
        std::fs::write(&file, "two, and longer").unwrap();
        let began = Instant::now();
        while !heard.try_iter().any(|place| place == "a.md") {
            assert!(began.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
