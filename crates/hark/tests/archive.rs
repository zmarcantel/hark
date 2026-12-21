//! What can go to the archive, what comes back, and the links to it.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::Repo;

/// 1 holds 2 and 3, which holds 4: all done. 5 is done and 6, open, requires it. 7 is dropped, 8 holds open 9.
fn plan() -> Repo {
    let repo = Repo::with_git();
    let item = |n: u32, front: &str, body: &str| drop(repo.item(&format!("T{n:05X}"), front, body));
    let links = "\n## Links\n\n- Requires: [T00005: Five](T00005-x.md)\n";
    item(
        1,
        "title: One\nkind: milestone\nstatus: done\nfinished: 2026-01-09",
        "\nSee [Seven](T00007-x.md) and [x](../../../x.txt).\n",
    );
    item(2, "title: Two\nkind: task\nstatus: done\nparent: T00001", "");
    item(
        3,
        "title: Three\nkind: task\nstatus: done\nparent: T00001\nfinished: 2026-01-08",
        "",
    );
    item(4, "title: Four\nkind: task\nstatus: dropped\nparent: T00003", "");
    item(5, "title: Five\nkind: task\nstatus: done", "");
    item(6, "title: Six\nkind: task\nstatus: todo\nrequires: [T00005]", links);
    item(
        7,
        "title: Seven\nkind: task\nstatus: dropped",
        "\nInstead of [One](T00001-x.md).\n",
    );
    item(8, "title: Eight\nkind: milestone\nstatus: todo", "");
    item(
        9,
        "title: Nine\nkind: task\nstatus: todo\nparent: T00008",
        "\nAfter [Two](T00002-x.md).\n",
    );
    item(10, "title: Ten\nkind: task\nstatus: done\nparent: T00008", "");
    repo.write("x.txt", "x");
    repo.run(&["check"]).fine();
    repo.commit("Plan");
    repo
}

fn refused(repo: &Repo, args: &[&str], said: &str) {
    let before = repo.files();
    let did = repo.run(args);
    assert!(
        did.code == 1 && did.err.contains(said),
        "{args:?} should say {said:?}: {did:?}"
    );
    assert!(repo.files() == before, "{args:?} wrote something");
}

#[test]
fn all_that_nothing_open_needs_goes_and_comes_back_as_it_was() {
    let repo = plan();
    let before = repo.files();
    let offered = repo.run(&["archive", "--dry-run"]).fine().out;
    assert!(
        repo.files() == before && offered.contains("T00001–T00004, T00007"),
        "{offered}"
    );
    repo.run(&["archive"]).fine();
    let there = |n: u32, place: &str| repo.path(&format!(".plan/{place}/000/T{n:05X}-x.md")).exists();
    for n in 1..=10 {
        let gone = [1, 2, 3, 4, 7].contains(&n);
        assert_eq!((there(n, "archive"), there(n, "tasks")), (gone, !gone), "{n}");
    }
    // Links still lead where they did: within the archive, out of it, and into it.
    assert!(
        repo.read(".plan/archive/000/T00001-x.md")
            .contains("[Seven](T00007-x.md) and [x](../../../x.txt)")
    );
    assert!(
        repo.read(".plan/tasks/000/T00009-x.md")
            .contains("[Two](../../archive/000/T00002-x.md)")
    );
    repo.run(&["check"]).fine();
    assert!(repo.run(&["archive"]).fine().out.contains("nothing"));
    refused(&repo, &["archive", "T1"], "T00001 is already archived");
    refused(&repo, &["unarchive", "T6"], "T00006 is not archived");
    refused(
        &repo,
        &["title", "T1", "x"],
        "T00001 is archived; to work with it again: hark unarchive T00001",
    );

    // One of a tree brings all of it.
    let said = repo.run(&["unarchive", "T4"]).fine().out;
    assert!(
        said.contains("T00001–T00004") && there(7, "archive") && (1..=4).all(|n| there(n, "tasks")),
        "{said}"
    );
    repo.run(&["unarchive", "T7"]).fine();
    assert!(repo.files() == before, "every file is as it was");
}

#[test]
fn what_something_needs_stays() {
    let repo = plan();
    refused(
        &repo,
        &["archive", "T5"],
        "can't archive T00005:\n  T00006 (todo) requires T00005\n",
    );
    refused(
        &repo,
        &["archive", "T3"],
        "T00003 is under T00001, which stays; archive T00001, the top of its tree",
    );
    refused(
        &repo,
        &["archive", "T4"],
        "T00004 is under T00003, which stays; archive T00001, the top of its tree",
    );
    refused(&repo, &["archive", "TA"], "T0000A is under T00008, which stays");
    refused(&repo, &["archive", "T6"], "T00006 is todo");
    refused(&repo, &["archive", "T8"], "T00008 is todo\n  T00009 is todo");
    refused(&repo, &["archive", "T99"], "no item T99");
    repo.run(&["archive", "T1"]).fine();
    assert!(
        repo.path(".plan/tasks/000/T00007-x.md").exists(),
        "only what was named, and what's under it"
    );
    repo.run(&["check"]).fine();
}

/// Only its files are the plan's to change, so whoever moves an item is told what else links to it.
#[test]
fn files_outside_the_plan_that_link_to_it_are_named() {
    let repo = plan();
    let link = "[Two](.plan/tasks/000/T00002-x.md) and [Three](.plan/tasks/000/T00003-x.md)";
    repo.write("b.md", link);
    repo.write("docs/a.md", "[Two](../.plan/tasks/000/T00002-x.md)");
    repo.write("c.md", "[Six](.plan/tasks/000/T00006-x.md)");
    let said = repo.run(&["archive", "T1"]).fine();
    let said = said.out + &said.err;
    let (b, a) = (said.find("b.md").unwrap(), said.find("docs/a.md").unwrap());
    assert!(
        b < a && said.matches("b.md").count() == 1 && !said.contains("c.md"),
        "{said}"
    );
    assert_eq!(repo.read("b.md"), link);
}

/// An open item put under an archived one elsewhere means that isn't finished, nor what it's under.
#[test]
fn what_has_open_work_under_it_is_in_progress_again() {
    let repo = plan();
    repo.run(&["archive", "T1"]).fine();
    repo.item("T0000B", "title: New\nkind: task\nstatus: todo\nparent: T00003", "");
    let said = repo.run(&["unarchive", "T3"]).fine().out;
    assert!(said.contains("T00001") && said.contains("T00003"), "{said}");
    for (n, status, finished) in [
        (1, "in-progress", false),
        (2, "done", false),
        (3, "in-progress", false),
        (4, "dropped", false),
    ] {
        let text = repo.read(&format!(".plan/tasks/000/T{n:05X}-x.md"));
        assert!(
            text.contains(&format!("status: {status}\n")) && text.contains("finished:") == finished,
            "{text}"
        );
    }
    repo.run(&["check"]).fine();
}
