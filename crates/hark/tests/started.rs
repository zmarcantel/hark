//! What says that a branch has started an item, and that every view says the same of it.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;
#[path = "common/screen.rs"]
#[allow(dead_code)] // each test needs some of it
mod screen;

use common::{Did, Repo};
use serde_json::{Value, json};

const T1: &str = "T00001";

fn repo() -> Repo {
    let repo = Repo::with_git();
    for n in 1..=3 {
        repo.task(&format!("T{n:05X}"));
    }
    repo.commit("The plan");
    repo
}

/// Make a branch from main, do this on it, and go back.
fn on(repo: &Repo, name: &str, work: impl FnOnce()) {
    repo.git(&["switch", "-q", "-c", name, "main"]);
    work();
    repo.git(&["switch", "-q", "main"]);
}

fn set(repo: &Repo, status: &str, message: &str) {
    repo.run(&["status", status, "T1"]).fine();
    repo.commit(message);
}

/// What a clone of a repository, in a directory under it, says to a command.
fn run_in(repo: &Repo, clone: &str, args: &[&str]) -> Did {
    repo.hark(args).current_dir(repo.path(clone)).output().unwrap().into()
}

fn json_in(repo: &Repo, clone: &str, args: &[&str]) -> Value {
    let args = [args, &["--format", "json"]].concat();
    serde_json::from_str(&run_in(repo, clone, &args).fine().out).unwrap()
}

fn find(items: &Value) -> Option<&Value> {
    items.as_array().unwrap().iter().find(|i| i["id"] == T1)
}

/// That each view says T00001 was started on this branch, or on none and is ready.
#[track_caller]
fn agree(repo: &Repo, started: Option<&str>) {
    agree_in(repo, "", started);
}

#[track_caller]
fn agree_in(repo: &Repo, clone: &str, started: Option<&str>) {
    let on = started.map(|b| json!([b]));
    for args in [&["list"][..], &["show", "T1"], &["search", "Item T00001"]] {
        let said = json_in(repo, clone, args);
        let item = if args[0] == "show" {
            &said
        } else {
            find(&said["items"]).unwrap()
        };
        assert_eq!(item["ready"], started.is_none(), "{args:?}: {item}");
        assert_eq!(item.get("started_on"), on.as_ref(), "{args:?}: {item}");
        let text = run_in(repo, clone, args).fine().out;
        let line = text.lines().find(|l| l.contains(T1)).unwrap();
        match started {
            Some(branch) => assert!(line.contains(&format!("started on {branch}")), "{args:?}: {text}"),
            None => assert!(line.contains("ready"), "{args:?}: {text}"),
        }
    }
    let ready = json_in(repo, clone, &["list", "--where", "is:ready"]);
    assert_eq!(find(&ready["items"]).is_some(), started.is_none(), "{ready}");
    let next = json_in(repo, clone, &["next"]);
    assert_eq!(find(&next["ready"]).is_some(), started.is_none(), "{next}");
    let begun = find(&next["in_progress"]);
    assert_eq!(begun.map(|i| &i["started_on"]), on.as_ref(), "{next}");
    assert!(begun.is_none_or(|i| i["ready"] == false), "{next}");
    let drawn = run_in(repo, clone, &["graph"]).fine().out;
    assert_eq!(drawn.contains("class T00001 inprogress"), started.is_some(), "{drawn}");
    // A change to all that's ready leaves out what's started.
    let args = ["label", "add", "x", "--where", "is:ready", "--yes", "--dry-run"];
    let changed = run_in(repo, clone, &args).fine().out;
    assert_eq!(changed.contains(T1), started.is_none(), "{changed}");

    let mut s = screen::Screen::of(&repo.path(clone).join(".plan"));
    s.press("2");
    let line = |s: &screen::Screen| s.lines().into_iter().find(|l| l.contains("Item T00001"));
    let state = if started.is_some() { "branch" } else { "ready" };
    assert!(line(&s).unwrap().contains(state), "{}", s.text());
    s.press("/").say("is:ready").press("enter");
    assert_eq!(line(&s).is_some(), started.is_none(), "{}", s.text());
}

#[test]
fn a_branch_that_only_sets_the_status_has_started_it() {
    let repo = repo();
    on(&repo, "spike", || set(&repo, "in-progress", "Try a thing"));
    agree(&repo, Some("spike"));
    let said = repo.run(&["branch"]).fine().out;
    assert!(said.contains("T00001 Item T00001  todo, sets its status"), "{said}");
    let asked = repo.run(&["check"]).fine().out;
    assert!(!asked.contains("done?"), "{asked}");
}

/// One that finishes it has work that main hasn't, too.
#[test]
fn a_branch_that_finishes_it_has_started_it() {
    let repo = repo();
    on(&repo, "spike", || set(&repo, "done", "All of it"));
    agree(&repo, Some("spike"));
}

/// Whatever its name and its commits say: it says so itself.
#[test]
fn a_branch_that_sets_it_back_hasnt_started_it() {
    let repo = repo();
    on(&repo, "T00001-x", || {
        set(&repo, "in-progress", "Begin\n\nStarts: T00001");
        set(&repo, "todo", "Not yet");
    });
    agree(&repo, None);
    // Also once it has all that main has.
    repo.write("other", "x");
    repo.commit("Something else");
    repo.git(&["switch", "-q", "T00001-x"]);
    repo.git(&["merge", "-q", "--no-edit", "main"]);
    repo.git(&["switch", "-q", "main"]);
    agree(&repo, None);
}

/// The same when that came to it from another, though it changed nothing in the end.
#[test]
fn a_branch_that_took_in_both_hasnt_started_it() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "side", "main"]);
    set(&repo, "in-progress", "Begin");
    set(&repo, "todo", "Not yet");
    on(&repo, "T00001-x", || {
        repo.commit("Half of something");
        repo.git(&["merge", "-q", "--no-edit", "side"]);
    });
    repo.git(&["branch", "-q", "-D", "side"]);
    agree(&repo, None);
}

#[test]
fn a_branch_that_drops_it_hasnt_started_it() {
    let repo = repo();
    on(&repo, "T00001-x", || {
        repo.run(&["drop", "Not worth it", "T1"]).fine();
        repo.commit("Drop it");
    });
    agree(&repo, None);
}

#[test]
fn a_name_or_a_trailer_says_so_where_the_status_doesnt() {
    let repo = repo();
    on(&repo, "ana/T00001-x", || drop(repo.commit("Half of it")));
    agree(&repo, Some("ana/T00001-x"));

    let repo = self::repo();
    on(&repo, "spike", || drop(repo.commit("Half of it\n\nStarts: T00001")));
    agree(&repo, Some("spike"));

    let repo = self::repo();
    on(&repo, "spike", || drop(repo.commit("Half of it\n\nRefs: T00001")));
    agree(&repo, None);

    let repo = self::repo();
    on(&repo, "spike", || drop(repo.commit("Half of it")));
    repo.run(&["branch", "link", "T1", "spike"]).fine();
    agree(&repo, Some("spike"));
}

/// What main has done since is no doing of the branch's.
#[test]
fn a_branch_behind_main_isnt_blamed_for_what_main_did() {
    let repo = repo();
    set(&repo, "in-progress", "Begin");
    on(&repo, "spike", || drop(repo.commit("Something else")));
    set(&repo, "todo", "Not now");
    agree(&repo, None);
    // Nor when it's brought up to date.
    repo.git(&["switch", "-q", "spike"]);
    repo.git(&["merge", "-q", "--no-edit", "main"]);
    repo.git(&["switch", "-q", "main"]);
    agree(&repo, None);
}

/// What main has of it is main's to say, and main has set it back since.
#[test]
fn a_branch_merged_in_part_is_asked_only_of_the_rest() {
    let repo = repo();
    on(&repo, "spike", || set(&repo, "in-progress", "Begin"));
    agree(&repo, Some("spike"));
    repo.git(&["merge", "-q", "--ff-only", "spike"]);
    set(&repo, "todo", "Not now");
    repo.git(&["switch", "-q", "spike"]);
    repo.commit("Something else");
    repo.git(&["switch", "-q", "main"]);
    agree(&repo, None);
    // Until it says so again.
    repo.git(&["switch", "-q", "spike"]);
    set(&repo, "todo", "Stop");
    set(&repo, "in-progress", "Go on");
    repo.git(&["switch", "-q", "main"]);
    agree(&repo, Some("spike"));
}

/// A search on show hears of what's begun meanwhile, as the rest of the screen does.
#[test]
fn a_search_for_whats_ready_keeps_up() {
    let repo = repo();
    let mut s = screen::Screen::of(&repo.path(".plan"));
    s.press("2").press("/").say("is:ready").press("enter");
    s.sees("Item T00001").sees("Item T00002");
    on(&repo, "spike", || set(&repo, "in-progress", "Begin"));
    s.app.changed([String::new()]);
    s.settle();
    s.misses("Item T00001").sees("Item T00002");
}

/// An item that a branch only adds isn't one that it starts.
#[test]
fn a_status_that_came_with_its_item_is_no_change_if_its_todo() {
    let repo = repo();
    on(&repo, "plans", || {
        repo.task("T00004");
        repo.task("T00005");
        repo.run(&["status", "in-progress", "T5"]).fine();
        repo.commit("More to do");
    });
    // Main has them another way.
    repo.task("T00004");
    repo.task("T00005");
    repo.commit("More to do");
    let next = json_in(&repo, "", &["next"]);
    let ids = |items: &Value| -> Vec<String> {
        let items = items.as_array().unwrap().iter();
        items.map(|i| i["id"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(ids(&next["in_progress"]), ["T00005"]);
    assert_eq!(ids(&next["ready"]), ["T00001", "T00002", "T00003", "T00004"]);
}

/// A fork's main, or a queue's try at the next one, is nobody's work on an item.
#[test]
fn no_remotes_main_has_started_anything() {
    let repo = repo();
    let hub = repo.path("hub.git").to_str().unwrap().to_owned();
    repo.git(&["init", "-q", "--bare", &hub]);
    for remote in ["origin", "fork", "old/fork"] {
        repo.git(&["remote", "add", remote, &hub]);
    }
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    on(&repo, "work", || set(&repo, "in-progress", "Begin\n\nStarts: T00001"));
    for made in [
        "fork/main",
        "origin/gh-readonly-queue/main/pr-7-0123456",
        "old/fork/trunk",
    ] {
        repo.git(&["update-ref", &format!("refs/remotes/{made}"), "work"]);
    }
    repo.git(&["remote", "set-head", "old/fork", "trunk"]);
    agree(&repo, Some("work"));
    repo.git(&["branch", "-q", "-D", "work"]);
    agree(&repo, None);
    // One of another name is work.
    repo.git(&["update-ref", "refs/remotes/fork/feature/main", "fork/main"]);
    agree(&repo, Some("fork/feature/main"));
}

/// Where history stops, what a branch changed can't be told from what it came with.
#[test]
fn a_shallow_clone_goes_by_what_it_can_read() {
    let repo = repo();
    set(&repo, "in-progress", "Begin");
    for (name, message) in [("spike", "One"), ("ben/T00001-x", "Two")] {
        on(&repo, name, || drop(repo.commit(message)));
    }
    set(&repo, "todo", "Not now");
    // So that the clone's main doesn't go back to "Begin", and the branches do.
    (0..3).for_each(|_| drop(repo.commit("Something else")));
    let from = format!("file://{}", repo.path("").display());
    repo.git(&["clone", "-q", "--no-single-branch", "--depth", "3", &from, "clone"]);
    agree_in(&repo, "clone", Some("origin/ben/T00001-x"));
}

/// In a clone that has only what it's needed, nothing is asked of where it came from.
#[test]
fn a_clone_without_its_files_fetches_none() {
    let repo = repo();
    repo.git(&["config", "uploadpack.allowFilter", "true"]);
    on(&repo, "spike", || {
        set(&repo, "in-progress", "Begin");
        repo.commit("More");
    });
    on(&repo, "ben/T00001-x", || {
        set(&repo, "in-progress", "Begin too");
        repo.commit("More");
    });
    let from = format!("file://{}", repo.path("").display());
    let named = "origin/ben/T00001-x";
    repo.git(&["clone", "-q", "--filter", "blob:none", &from, "clone"]);
    let objects = || repo.git(&["-C", "clone", "count-objects", "-v"]).out;
    let had = objects();
    agree_in(&repo, "clone", Some(named));
    assert_eq!(objects(), had);
    // Nor is anything lost where it can't be asked.
    repo.git(&["clone", "-q", "--filter", "tree:0", &from, "away"]);
    let nowhere = format!("file://{}", repo.path("nowhere").display());
    repo.git(&["-C", "away", "remote", "set-url", "origin", &nowhere]);
    agree_in(&repo, "away", Some(named));
}

/// To say what a commit's trailer or a branch's name meant then.
#[test]
fn a_clone_without_its_directories_fetches_none() {
    let repo = repo();
    repo.git(&["config", "uploadpack.allowFilter", "true"]);
    on(&repo, "T00002-x", || {
        repo.write("src/a", "x");
        repo.commit("Work\n\nRefs: T00003");
        repo.write("src/b", "x");
        repo.commit("More\n\nRefs: T00003");
    });
    let from = format!("file://{}", repo.path("").display());
    repo.git(&["clone", "-q", "--filter", "tree:0", &from, "bare"]);
    let objects = || repo.git(&["-C", "bare", "count-objects", "-v"]).out;
    let had = objects();
    let said = run_in(&repo, "bare", &["branch"]).fine().out;
    assert!(said.contains("T00002") && said.contains("T00003"), "{said}");
    assert_eq!(objects(), had);
}
