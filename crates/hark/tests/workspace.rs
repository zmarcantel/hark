//! A change starts from the plan as it is at that moment, however long ago it was read.

#![allow(clippy::unwrap_used, clippy::panic, clippy::disallowed_methods)]

mod common;

use std::{fs, sync::Arc, time::Duration};

use common::Repo;
use hark_core::{
    change::ops::NewItem,
    change::request::{Assign, ItemChange, Items, Question, Reply, Request},
    change::workspace::{Loaded, Workspace},
    config::Env,
    format::item::Status,
};
use jiff::ToSpan;

fn env() -> Arc<Env> {
    Arc::new(Env::default())
}

fn named(id: &str) -> Items<'static> {
    Items::Named(vec![id.to_owned()].into())
}

fn status(id: &str, status: Status) -> Request<'static> {
    ItemChange::Status {
        status: status.word().into(),
        cascade: false,
        answers: Vec::new(),
        on: None,
        assign: Assign::Starter,
        force: false,
    }
    .to(named(id))
}

const WAIT: Duration = Duration::from_secs(3);

/// Left open past midnight, it knows what day it is: for what's due, and for the dates it writes.
#[test]
fn a_new_day_is_noticed() {
    let repo = Repo::new();
    let place = repo.task("T00001");
    let mut read = Loaded::load(&repo.plan(), &env());
    let today = read.plan.today;
    read.plan.today = today - 1.day();
    let mut space = Workspace::new(read, WAIT);
    assert!(space.is_behind());
    assert!(matches!(
        space.apply(&status("T00001", Status::InProgress)).unwrap(),
        Reply::Done(_)
    ));
    assert!(
        repo.read(&place).contains(&format!("started: {today}")),
        "{}",
        repo.read(&place)
    );
    assert!(!space.is_behind());
}

/// An item that arrives while the plan is being read isn't in it, so it's read again before the next
/// change: two items must never get one id.
#[test]
fn what_arrives_during_a_read_is_news() {
    let repo = Repo::new();
    repo.task("T00001");
    let env = env();
    let mut space = Workspace::open(&repo.plan(), &env, WAIT);
    space.note_changed([String::new()]);
    let changed = space.take_changed().unwrap();
    let read = Loaded::reread(space.plan(), changed);
    repo.command(env!("CARGO_BIN_EXE_hark"))
        .args(["new", "Theirs"])
        .output()
        .unwrap();
    space.replace_plan(read); // without it
    assert!(space.is_behind());
    let Reply::Done(made) = space.apply(&Request::New(vec![NewItem::task("Ours")].into())).unwrap() else {
        panic!("not made")
    };
    let names: Vec<_> = fs::read_dir(repo.path(".plan/tasks/000"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert_eq!(
        made.change.created.iter().map(ToString::to_string).collect::<Vec<_>>(),
        ["T00003"]
    );
    assert!(space.plan().load_errors().is_empty());
}

/// A file being read again isn't in the plan yet either, and one saved in place shows in no directory.
#[test]
fn a_change_waits_for_no_read() {
    let repo = Repo::new();
    let place = repo.task("T00001");
    let other = repo.task("T00002");
    let mut space = Workspace::open(&repo.plan(), &env(), WAIT);
    fs::write(
        repo.path(&place),
        repo.read(&place).replace("title: Item T00001", "title: Theirs"),
    )
    .unwrap();
    space.note_changed([place.strip_prefix(".plan/").unwrap().to_owned()]);
    assert!(space.take_changed().is_some()); // and it's under way
    space
        .apply(&ItemChange::Require { on: "T00001".into() }.to(named("T00002")))
        .unwrap();
    let now = repo.read(&other);
    assert!(now.contains("[T00001: Theirs]"), "{now}");
    assert_eq!(space.plan().get("T00001").unwrap().title, "Theirs");
}

/// Held from before it's read until the change, and no longer: while someone is being asked, others can
/// change it, and what they did is there when the answer comes.
#[test]
fn nobody_waits_for_an_answer() {
    let repo = Repo::new();
    let place = repo.item("T00001", "title: Which\nkind: decision\nstatus: todo", "");
    repo.task("T00002");
    let mut space = Workspace::hold(&repo.plan(), &env(), WAIT).unwrap();
    assert!(Workspace::hold(&repo.plan(), &env(), Duration::ZERO).is_err());
    let request = status("T00001", Status::Done);
    let Reply::Question(Question::Answers(asked)) = space.apply(&request).unwrap() else {
        panic!("not asked")
    };
    let theirs = repo
        .command(env!("CARGO_BIN_EXE_hark"))
        .args(["label", "add", "theirs", "T00001", "T00002"])
        .output()
        .unwrap();
    assert!(theirs.status.success(), "{theirs:?}");
    let request = request.answered(asked.iter().map(|d| (d.to_string(), "This".to_owned())));
    assert!(matches!(space.apply(&request).unwrap(), Reply::Done(_)));
    let now = repo.read(&place);
    assert!(
        now.contains("theirs") && now.contains("status: done") && now.contains("This"),
        "{now}"
    );
    assert!(space.plan().get("T00002").unwrap().labels.iter().any(|l| l == "theirs"));
}

/// What someone said yes to is what's changed, even if an id they saw is another item's by then.
#[test]
fn a_yes_is_to_the_items_that_were_shown() {
    let repo = Repo::new();
    repo.item("T00001", "title: Mine\nkind: task\nstatus: todo\nlabels: [a]", "");
    let mut space = Workspace::open(&repo.plan(), &env(), Duration::from_secs(5));
    let due = ItemChange::Due {
        date: Some("2027-01-01".into()),
    };
    let request = due.to(Items::Matching {
        query: "label:a".into(),
        agreed: false,
    });
    let Reply::Question(Question::These(found)) = space.apply(&request).unwrap() else {
        panic!("not asked")
    };
    fs::remove_file(repo.path(".plan/tasks/000/T00001-x.md")).unwrap();
    let theirs = "---\nid: T00001\ntitle: Theirs\nkind: task\nstatus: todo\n---\n\n# T00001: Theirs\n";
    repo.write(".plan/tasks/000/T00001-theirs.md", theirs);
    let why = space.apply(&request.agreed(found)).unwrap_err().to_string();
    assert!(why.contains("T00001 is another item now: Theirs"), "{why}");
    assert_eq!(repo.read(".plan/tasks/000/T00001-theirs.md"), theirs);
}
