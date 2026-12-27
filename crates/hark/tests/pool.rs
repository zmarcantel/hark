//! What a plan works out once, behind a lock, has to do without the thread pool. A thread of the pool that waits there
//! for a piece of its work takes up another meanwhile; and if that one needs the same lock, it waits for itself.
//!
//! By itself in a process, as it keeps all of the pool busy.

#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{sync::Arc, sync::mpsc, sync::mpsc::RecvTimeoutError, thread, time::Duration};

use common::Repo;
use hark_core::{
    config::Env,
    plan::{Plan, query::Query},
};

fn plan() -> Repo {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", "ana: {name: Ana, emails: [ana@example.com]}\n");
    for n in 1..=4 {
        repo.task(&format!("T{n:05X}"));
    }
    repo.commit("Plan");
    for n in 1..=3 {
        repo.git(&["switch", "-qc", &format!("ana/T{n:05X}-x")]);
        repo.run(&["status", "in-progress", &format!("T{n}")]).fine();
        repo.commit(&format!("Begin\n\nRefs: T{n:05X}"));
        repo.git(&["switch", "-q", "main"]);
    }
    // And one that's begun in another worktree.
    let other = repo.path("other");
    repo.git(&["worktree", "add", "-q", "-b", "side", other.to_str().unwrap()]);
    let file = other.join(".plan/tasks/000/T00004-x.md");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("status: todo", "status: in-progress")).unwrap();
    // As in a clone where nothing has been read yet.
    let _ = std::fs::remove_dir_all(repo.path(".git/hark"));
    repo
}

#[test]
fn whats_worked_out_once_needs_no_pool() {
    let repo = plan();
    let env = Arc::new(Env {
        me: Some("ana".to_owned()),
        ..Env::default()
    });
    let plan = Arc::new(Plan::load(&repo.plan(), &env));

    // Every thread of the pool is at something else until this is dropped.
    let (busy, begun) = mpsc::channel();
    let gate = Arc::new(std::sync::Barrier::new(rayon::current_num_threads() + 1));
    for _ in 0..rayon::current_num_threads() {
        let (busy, gate) = (busy.clone(), Arc::clone(&gate));
        rayon::spawn(move || {
            busy.send(()).unwrap();
            gate.wait();
        });
    }
    (0..rayon::current_num_threads()).for_each(|_| begun.recv().unwrap());

    type Ask = fn(&Plan);
    let all: [(&str, Ask); 9] = [
        ("branches", |p| assert_eq!(p.branches().unwrap().all.len(), 4)),
        ("begun", |p| {
            let begun = p.begun_on_branches();
            assert!(begun.get(&"T00004".into()).is_some(), "{begun:?}");
        }),
        ("names", |p| {
            let _ = p.names();
        }),
        ("me", |p| assert!(p.me().is_ok())),
        ("order", |p| assert_eq!(p.in_order().count(), 4)),
        ("requirers", |p| {
            assert_eq!(p.items().map(|i| p.blocks(i).len()).sum::<usize>(), 0)
        }),
        ("rollups", |p| {
            assert_eq!(p.items().filter_map(|i| p.rollup(i)).count(), 0)
        }),
        ("at risk", |p| assert_eq!(is(p, "is:at-risk"), 0)),
        ("stale", |p| assert_eq!(is(p, "is:stale"), 0)),
    ];
    let mut waited = Vec::new();
    for (name, ask) in all {
        let plan = Arc::clone(&plan);
        let (done, finished) = mpsc::channel();
        let asked = thread::spawn(move || {
            ask(&plan);
            let _ = done.send(());
        });
        match finished.recv_timeout(Duration::from_secs(20)) {
            Ok(()) => asked.join().unwrap(),
            Err(RecvTimeoutError::Disconnected) => panic!("{name}: {:?}", asked.join()),
            Err(RecvTimeoutError::Timeout) => waited.push(name),
        }
    }
    gate.wait();
    assert_eq!(waited, Vec::<&str>::new(), "these waited for the pool");
}

fn is(plan: &Plan, query: &str) -> usize {
    let query: Query = query.parse().unwrap();
    let matcher = query.matcher(plan);
    plan.items().filter(|i| matcher.matches(i)).count()
}
