//! What every storage promises, asked of each: the plan on disk, and the one in memory.

#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::{
    collections::BTreeMap,
    fs,
    sync::{Arc, mpsc::channel},
    thread,
    time::{Duration, Instant},
};

use tempfile::TempDir;

use crate::{
    change::ops::{NewItem, Part},
    change::request::{Assign, ItemChange, Items, Reply, Request, Who},
    change::workspace::{Loaded, Workspace},
    change::{ChangeError, FileChange},
    config::Env,
    format::item::{Role, Status},
    format::place::Place,
    history::Nothing,
    people::Person,
    plan::Source,
    storage::{Disk, Edits, LockError, Memory, Storage},
};

const WAIT: Duration = Duration::from_secs(20);

fn file(id: &str, rest: &str, body: &str) -> (String, String) {
    (
        format!("tasks/000/{id}-x.md"),
        format!("---\nid: {id}\n{rest}\n---\n\n# {id}: Item {id}\n{body}"),
    )
}

/// The same plan in each, and the directory that one of them is in.
fn each() -> (TempDir, [Arc<dyn Storage>; 2]) {
    let mut files = vec![
        (
            "people.yml".to_owned(),
            "ana:\n  name: Ana\n  emails: [ana@example.com]\n".to_owned(),
        ),
        (
            "config.yml".to_owned(),
            "random_length: 0\n".to_owned(), // so that what's made has one name in each
        ),
        (
            "README.md".to_owned(),
            "# Plan\n\n[T00002: Item T00002](tasks/000/T00002-x.md)\n".to_owned(),
        ),
        file("T00001", "title: Item T00001\nkind: milestone\nstatus: todo", ""),
    ];
    files.extend((2..6).map(|n| {
        let id = format!("T0000{n}");
        file(
            &id,
            &format!("title: Item {id}\nkind: task\nstatus: todo\nparent: T00001"),
            "\nSome words.\n",
        )
    }));
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join(".plan");
    for (place, text) in &files {
        let path = root.join(place);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    (directory, [Arc::new(Disk::at(root)), Arc::new(Memory::holding(files))])
}

fn workspace(storage: &Arc<dyn Storage>) -> Workspace {
    let source = Source {
        storage: Arc::clone(storage),
        history: Arc::new(Nothing),
    };
    Workspace::new(Loaded::load_from(source, &Arc::new(Env::default())), WAIT)
}

fn edit(before: Option<&str>, after: Option<&str>) -> FileChange {
    FileChange {
        before: before.map(|t| t.as_bytes().to_vec()),
        after: after.map(|t| t.as_bytes().to_vec()),
    }
}

fn item(id: &str) -> Items<'static> {
    Items::Named(vec![id.to_owned()].into())
}

/// Nothing above the storage can tell which it has: every kind of change leaves the same files, says the
/// same of them, and is seen by whoever reads the plan next.
#[test]
fn every_change_is_the_same_in_each() {
    let (_directory, [disk, memory]) = each();
    let ana = Person {
        handle: "ana".into(),
        name: "Ana".into(),
        emails: vec!["ana@example.com".into()],
        ..Person::default()
    };
    let body = Part::Body;
    let status = |id: &str, status: &str| {
        ItemChange::Status {
            status: status.to_owned().into(),
            cascade: false,
            answers: Vec::new(),
            on: None,
            assign: Assign::Starter,
            force: false,
        }
        .to(item(id))
    };
    let requests = [
        Request::New(
            vec![NewItem {
                parent: Some("T00001".into()),
                ..NewItem::task("Über alles")
            }]
            .into(),
        ),
        status("T00002", "in-progress"),
        status("T00002", "done"),
        ItemChange::Require { on: "T00003".into() }.to(item("T00004")),
        ItemChange::Unrequire { on: "T00003".into() }.to(item("T00004")),
        ItemChange::Require { on: "T00004".into() }.to(item("T00005")),
        ItemChange::Require { on: "T00005".into() }.to(item("T00004")), // a cycle
        ItemChange::Estimate {
            total: Some("2d".into()),
            remaining: None,
        }
        .to(item("T00003")),
        ItemChange::Due {
            date: Some("2027-03-01".into()),
        }
        .to(item("T00003")),
        ItemChange::Labels {
            add: "café".into(),
            remove: "".into(),
            swap: false,
        }
        .to(item("T00003")),
        ItemChange::Owner {
            who: Some("ana".into()),
        }
        .to(item("T00003")),
        ItemChange::People {
            role: Role::Watcher,
            who: Who::Change {
                add: "ana".into(),
                remove: "".into(),
            },
        }
        .to(item("T00003")),
        Request::SavePerson {
            person: Box::new(Person {
                handle: "anna".into(),
                ..ana.clone()
            }),
            was: Some(Box::new(ana)),
        },
        Request::Title {
            item: "T00002".into(),
            title: "Another".into(),
            was: None,
            links: Some(true),
        },
        Request::Write {
            item: "T00004".into(),
            part: body,
            text: "New words.\n".into(),
            was: None,
            create: false,
        },
        ItemChange::Move { under: None }.to(item("T00005")),
        ItemChange::Drop {
            reason: "Not now".into(),
        }
        .to(item("T00005")),
        ItemChange::Duplicate { of: "T00003".into() }.to(item("T00004")),
        Request::Renumber {
            items: "T00003".into(),
            to: None,
        },
        Request::Archive(Some("T00002".into())),
        Request::Archive(Some("T00005".into())),
        Request::Unarchive("T00005".into()),
        Request::RemovePerson("anna".into()),
    ];
    let (mut on_disk, mut in_memory) = (workspace(&disk), workspace(&memory));
    let mut done = 0;
    for request in &requests {
        let said = [&mut on_disk, &mut in_memory].map(|space| match space.apply(request) {
            Ok(Reply::Done(d)) => {
                done += 1;
                format!(
                    "{} {:?} {:?} {:?}",
                    d.change.summary,
                    d.warnings,
                    d.notes,
                    d.change.files.keys()
                )
            }
            Ok(Reply::Question(q)) => format!("{q:?}"),
            Err(why) => why.to_string(),
        });
        assert_eq!(said[0], said[1], "{request:?}");
        assert_eq!(disk.documents().unwrap(), memory.documents().unwrap(), "{request:?}");
        assert_eq!(
            disk.read("people.yml").unwrap(),
            memory.read("people.yml").unwrap(),
            "{request:?}"
        );
        // What each holds after its changes is what someone who reads it now finds.
        for (space, storage) in [(&on_disk, &disk), (&in_memory, &memory)] {
            assert!(!space.is_behind(), "{request:?}");
            let now = workspace(storage);
            let all = |s: &Workspace| s.plan().items().map(|i| format!("{i:?}")).collect::<Vec<_>>();
            assert_eq!(all(space), all(&now), "{request:?}");
            assert_eq!(
                space.plan().full_report().errors(),
                now.plan().full_report().errors(),
                "{request:?}"
            );
        }
    }
    assert!(done >= 2 * (requests.len() - 3), "only {done} were done"); // so that this compares more than refusals
}

/// One file that isn't as it was said to be, and none is written.
#[test]
fn all_or_nothing() {
    let (_directory, storages) = each();
    for storage in storages {
        let before = storage.documents().unwrap();
        let (one, two) = ("tasks/000/T00002-x.md", "tasks/000/T00003-x.md");
        let text = |place: &str| storage.text(place).unwrap().unwrap();
        let held = storage.hold(WAIT).unwrap();
        for wrong in [
            edit(Some("other"), Some("new")),
            edit(None, Some("new")),
            edit(Some("other"), None),
        ] {
            let edits = Edits::from([
                (Place::from(one), edit(Some(&text(one)), Some("new"))),
                (Place::from(two), wrong),
            ]);
            assert!(
                matches!(storage.save(&edits, &held), Err(ChangeError::Stale(_))),
                "{storage:?}"
            );
            assert_eq!(storage.documents().unwrap(), before, "{storage:?}");
        }
        let mark = storage.mark();
        let new = "tasks/001/T00100-x.md";
        let edits = Edits::from([
            (Place::from(one), edit(Some(&text(one)), Some("new"))),
            (Place::from(two), edit(Some(&text(two)), None)),
            (Place::from(new), edit(None, Some("more"))),
        ]);
        storage.save(&edits, &held).unwrap();
        assert_eq!(
            (text(one), storage.read(two).unwrap(), text(new)),
            ("new".to_owned(), None, "more".to_owned()),
            "{storage:?}"
        );
        assert_ne!(storage.mark(), mark, "{storage:?}");
    }
}

#[test]
fn one_turn_at_a_time() {
    let (_directory, storages) = each();
    for storage in storages {
        let held = storage.hold(WAIT).unwrap();
        assert!(
            matches!(storage.hold(Duration::from_millis(30)), Err(LockError::Busy(_))),
            "{storage:?}"
        );
        thread::scope(|s| {
            let next = s.spawn(|| storage.hold(WAIT).is_ok());
            thread::sleep(Duration::from_millis(30));
            drop(held);
            assert!(next.join().unwrap(), "{storage:?}");
        });
    }
}

/// Many at once, each from a plan it read beforehand: every one counts, and no two get one id.
#[test]
fn nothing_is_lost_between_many() {
    const MANY: usize = 8;
    let (_directory, storages) = each();
    for storage in storages {
        let spaces: Vec<Workspace> = (0..MANY).map(|_| workspace(&storage)).collect();
        thread::scope(|s| {
            for (n, mut space) in spaces.into_iter().enumerate() {
                s.spawn(move || {
                    assert!(matches!(
                        space
                            .apply(&Request::New(vec![NewItem::task(format!("Number {n}"))].into()))
                            .unwrap(),
                        Reply::Done(_)
                    ));
                    let label = ItemChange::Labels {
                        add: format!("l{n}").into(),
                        remove: "".into(),
                        swap: false,
                    }
                    .to(item("T00002"));
                    space.apply(&label).unwrap();
                });
            }
        });
        let now = workspace(&storage);
        assert_eq!(now.plan().len(), 5 + MANY, "{storage:?}");
        assert_eq!(now.plan().get("T00002").unwrap().labels.len(), MANY, "{storage:?}");
        assert_eq!(now.plan().full_report().errors(), [], "{storage:?}");
    }
}

/// Whoever has the plan open is told where it changed, and reads only that.
#[test]
fn changes_are_told() {
    let (_directory, storages) = each();
    for storage in storages {
        let mut space = workspace(&storage);
        let (to, heard) = channel();
        let _watching = storage.watch(to).unwrap();
        thread::sleep(Duration::from_millis(200)); // for the system to begin
        let start = ItemChange::Status {
            status: "in-progress".into(),
            cascade: false,
            answers: Vec::new(),
            on: None,
            assign: Assign::Starter,
            force: false,
        }
        .to(item("T00003"));
        workspace(&storage).apply(&start).unwrap();
        assert!(space.is_behind(), "{storage:?}");
        let began = Instant::now();
        while space.plan().get("T00003").unwrap().status != Status::InProgress {
            assert!(began.elapsed() < WAIT, "{storage:?}");
            space.note_changed(heard.try_iter());
            if let Some(changed) = space.take_changed() {
                let read = Loaded::reread(space.plan(), changed);
                space.replace_plan(read);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A plan that isn't in a directory has no repository either: what git would say is nothing, not an error,
/// and never another repository's.
#[test]
fn a_plan_in_memory_is_in_no_directorysitory() {
    let files = BTreeMap::from([(
        "tasks/000/T00001-x.md",
        "---\nid: T00001\ntitle: A\nkind: task\nstatus: in-progress\nstarted: 2020-01-01\n---\n\n# T00001: A\n\n[d](../../../Cargo.toml.md)\n",
    )]);
    let storage: Arc<dyn Storage> = Arc::new(Memory::holding(files));
    let space = workspace(&storage);
    let plan = space.plan();
    assert_eq!(plan.full_report().warnings(), []);
    assert!(plan.doc_links(plan.get("T00001").unwrap()).is_empty());
    assert!(plan.branches().is_none());
    assert_eq!(crate::history::questions::questions(plan).len(), 0);
    let why = crate::history::since::since(plan, Some("1w"), "HEAD", None, None).unwrap_err();
    assert_eq!(why.to_string(), "this plan has no history");
    assert_eq!(
        crate::history::standup::Standup::new(plan, None, None, &|_| true)
            .in_progress
            .len(),
        1
    );
}

/// A change that another program left half made is undone by whichever comes next here, and that's said once:
/// to hold the plan, to change it, or to read it again.
#[test]
fn a_change_left_half_made_is_undone_and_said() {
    let (directory, [disk, _]) = each();
    let root = directory.path().join(".plan");
    let stop = || {
        let place = |n| format!("tasks/000/T0000{n}-x.md");
        let edits: Edits = (2..4)
            .map(|n| {
                let was = fs::read_to_string(root.join(place(n))).unwrap();
                (
                    Place::from(place(n)),
                    edit(Some(&was), Some(&was.replace("Some words.", "Other words."))),
                )
            })
            .collect();
        crate::storage::disk::stop_partway(&root, &edits);
    };
    let said = |space: &mut Workspace| {
        space
            .take_undone()
            .is_some_and(|s| s.contains("stopped partway, so it was undone: 1 file"))
    };
    let mut space = workspace(&disk);
    stop();
    space
        .change::<crate::change::ops::EditError>(|_| Ok(crate::change::Change::default()))
        .unwrap();
    assert!(said(&mut space) && !said(&mut space));
    stop();
    space.reload();
    assert!(said(&mut space));
    stop();
    let mut held = Workspace::hold(&root, &Arc::new(Env::default()), WAIT).unwrap();
    assert!(said(&mut held));
    assert!(
        !fs::read_to_string(root.join("tasks/000/T00002-x.md"))
            .unwrap()
            .contains("Other words")
    );
}
