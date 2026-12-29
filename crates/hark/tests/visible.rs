//! What someone else has started, where this clone can see it: it's said, passed over, and not started again unless
//! that's asked for.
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

/// Ana's clone and Ben's, `ana` and `ben`, of `hub.git`, with a plan of three items.
fn place() -> Repo {
    let repo = Repo::with_git();
    repo.write(".gitignore", "gitconfig\nhub.git\nana\nben\ntwo\n");
    repo.write(
        ".plan/people.yml",
        "ana:\n  emails: [ana@example.com]\nben:\n  emails: [ben@example.com]\n",
    );
    for id in ["T00001", "T00002", "T00003"] {
        repo.task(id);
    }
    repo.commit("The plan");
    repo.git(&["clone", "-q", "--bare", ".", "hub.git"]);
    for name in ["ana", "ben"] {
        repo.git(&["clone", "-q", "hub.git", name]);
        let email = format!("{name}@example.com");
        repo.git(&["-C", name, "config", "user.email", &email]);
    }
    repo
}

fn hark(repo: &Repo, who: &str, args: &[&str]) -> Did {
    repo.hark(args).current_dir(repo.path(who)).output().unwrap().into()
}

fn git(repo: &Repo, who: &str, args: &[&str]) -> Did {
    repo.git(&[&["-C", who], args].concat())
}

/// Set an item's status, and commit it.
fn set(repo: &Repo, who: &str, status: &str, id: &str) {
    hark(repo, who, &["status", status, id]).fine();
    git(repo, who, &["commit", "-qam", "The plan's change"]);
}

fn next(repo: &Repo, who: &str) -> Value {
    serde_json::from_str(&hark(repo, who, &["next", "--format", "json"]).fine().out).unwrap()
}

/// That ana can see that T00001 was started on this, and starts it only when told to do it all the same.
#[track_caller]
fn starts_only_when_forced(repo: &Repo, why: &str) {
    // The first that nobody has is given out.
    let took = hark(repo, "ana", &["next", "--take", "--fields", "id"]).fine();
    assert!(took.out.contains("T00002"), "{took:?}");
    let refused = hark(repo, "ana", &["status", "in-progress", "T1"]).refused();
    assert!(
        refused.err.contains(why) && refused.err.contains("--force"),
        "{refused:?}"
    );
    let refused = hark(repo, "ana", &["branch", "T1"]).refused();
    assert!(
        refused.err.contains(why) && refused.err.contains("--force"),
        "{refused:?}"
    );
    hark(repo, "ana", &["status", "in-progress", "--force", "T1"]).fine();
}

#[test]
fn a_start_on_the_fetched_main_is_refused() {
    let repo = place();
    set(&repo, "ben", "in-progress", "T1");
    git(&repo, "ben", &["push", "-q"]);
    // Nobody can tell before it's fetched.
    assert_eq!(next(&repo, "ana")["ready"].as_array().unwrap().len(), 3);
    git(&repo, "ana", &["fetch", "-q"]);
    let said = next(&repo, "ana");
    assert_eq!(said["ready"].as_array().unwrap().len(), 2, "{said}");
    let begun = &said["in_progress"][0];
    assert_eq!(begun["started_on"], json!(["origin/main"]), "{said}");
    assert_eq!(begun["started_by"], json!(["ben"]), "{said}");
    let ahead = &said["ahead"];
    assert_eq!(
        (&ahead["name"], &ahead["commits"], &ahead["items"]),
        (&json!("origin/main"), &json!(1), &json!(1))
    );
    let text = hark(&repo, "ana", &["next"]).fine().out;
    assert!(
        text.starts_with("origin/main has 1 commit that you don't, on 1 item, last fetched 20"),
        "{text}"
    );
    assert!(text.contains("started on origin/main by ben"), "{text}");
    let text = hark(&repo, "ana", &["show", "T1"]).fine().out;
    assert!(
        text.contains("branch: origin/main  in-progress there, ben, last fetched 20"),
        "{text}"
    );
    starts_only_when_forced(&repo, "was started on origin/main by ben, last fetched 20");
}

#[test]
fn a_start_on_a_branch_that_was_pushed_is_refused() {
    let repo = place();
    git(&repo, "ben", &["switch", "-q", "-c", "retry"]);
    set(&repo, "ben", "in-progress", "T1");
    git(&repo, "ben", &["push", "-q", "origin", "retry"]);
    git(&repo, "ana", &["fetch", "-q"]);
    starts_only_when_forced(&repo, "was started on origin/retry by ben, last fetched 20");
}

#[test]
fn a_start_in_another_worktree_is_refused() {
    let repo = place();
    git(&repo, "ana", &["worktree", "add", "-q", "-b", "two", "../two"]);
    hark(&repo, "two", &["status", "in-progress", "T1"]).fine();
    starts_only_when_forced(&repo, "is in progress in another worktree");
}

#[test]
fn a_start_thats_here_is_refused() {
    let repo = place();
    set(&repo, "ben", "in-progress", "T1");
    git(&repo, "ben", &["push", "-q"]);
    git(&repo, "ana", &["pull", "-q"]);
    starts_only_when_forced(&repo, "is in progress already, by ben");
}

/// It's nobody else's, wherever it is.
#[test]
fn your_own_start_is_no_reason() {
    let repo = place();
    // Pushed from another machine of hers.
    git(&repo, "ben", &["config", "user.email", "ana@example.com"]);
    git(&repo, "ben", &["switch", "-q", "-c", "retry"]);
    set(&repo, "ben", "in-progress", "T1");
    git(&repo, "ben", &["push", "-q", "origin", "retry"]);
    git(&repo, "ana", &["fetch", "-q"]);
    // It's in progress, so it isn't handed out as if it weren't.
    assert_eq!(next(&repo, "ana")["ready"].as_array().unwrap().len(), 2);
    hark(&repo, "ana", &["status", "in-progress", "T1"]).fine();
    // Nor is one on a branch that's only here, and that names nobody.
    git(&repo, "ana", &["checkout", "-q", "."]);
    git(&repo, "ana", &["switch", "-q", "-c", "T00002-x"]);
    git(&repo, "ana", &["commit", "-q", "--allow-empty", "-m", "Half of it"]);
    git(&repo, "ana", &["switch", "-q", "main"]);
    hark(&repo, "ana", &["status", "in-progress", "T2"]).fine();
}

/// What was set back here since says more than what main had when they parted.
#[test]
fn main_is_asked_only_of_what_it_did() {
    let repo = place();
    set(&repo, "ben", "in-progress", "T1");
    git(&repo, "ben", &["push", "-q"]);
    git(&repo, "ana", &["pull", "-q"]);
    hark(&repo, "ana", &["status", "todo", "T1"]).fine();
    git(&repo, "ana", &["commit", "-qam", "Not now"]);
    set(&repo, "ben", "in-progress", "T2");
    git(&repo, "ben", &["push", "-q"]);
    git(&repo, "ana", &["fetch", "-q"]);
    let said = next(&repo, "ana");
    let ready: Vec<&Value> = said["ready"].as_array().unwrap().iter().map(|i| &i["id"]).collect();
    assert_eq!(ready, ["T00001", "T00003"], "{said}");
    // Once it's here, there's nothing more to say.
    git(&repo, "ana", &["pull", "-q", "--no-rebase"]);
    assert_eq!(next(&repo, "ana")["ahead"], Value::Null);
}

#[test]
fn the_screen_asks_before_starting_it() {
    let repo = place();
    set(&repo, "ben", "in-progress", "T1");
    git(&repo, "ben", &["push", "-q"]);
    let mut s = screen::Screen::of(&repo.path("ana/.plan"));
    s.press("3").sees("Item T00001").misses("ahead");
    // A fetch changes none of the plan's files, and is noticed all the same.
    git(&repo, "ana", &["fetch", "-q"]);
    s.app.watch();
    s.settle();
    s.sees("main: 1 ahead, 1 item");
    let status = || repo.read("ana/.plan/tasks/000/T00001-x.md");
    s.press("s").press("down").press("enter");
    s.sees("Start T00001 all the same?")
        .sees("was started on origin/main by ben");
    // Enter alone is a no.
    s.press("enter");
    assert!(status().contains("status: todo"), "{}", s.text());
    s.press("s").press("down").press("enter").press("y");
    assert!(status().contains("status: in-progress"), "{}", s.text());
}

const BOTH: &str = "T00001 was started by both @ben and @ana";

/// Ben's start of T00001 is pushed, and Ana has made her own meanwhile, with the hooks in.
fn started_by_both() -> Repo {
    let repo = place();
    set(&repo, "ben", "in-progress", "T1");
    git(&repo, "ben", &["push", "-q"]);
    hark(&repo, "ana", &["hooks", "install"]).fine();
    set(&repo, "ana", "in-progress", "T1");
    repo
}

#[test]
fn a_merge_that_joins_two_starts_says_so() {
    let repo = started_by_both();
    let did = git(&repo, "ana", &["pull", "-q", "--no-rebase", "--no-edit"]);
    assert!(did.err.contains("T00001 was started by both @ana and @ben"), "{did:?}");
    assert!(repo.read("ana/.plan/tasks/000/T00001-x.md").contains("ana"));
    // It stops nothing, and whoever pulls that merge is told too.
    git(&repo, "ana", &["push", "-q"]);
    hark(&repo, "ben", &["hooks", "install"]).fine();
    let did = git(&repo, "ben", &["pull", "-q"]);
    assert!(did.err.contains("T00001 was started by both"), "{did:?}");
}

#[test]
fn a_rebase_that_joins_two_starts_says_so() {
    let repo = started_by_both();
    let did = git(&repo, "ana", &["pull", "-q", "--rebase"]);
    assert!(did.err.contains(BOTH), "{did:?}");
    // Moved again, it isn't news.
    set(&repo, "ben", "in-progress", "T2");
    git(&repo, "ben", &["push", "-q"]);
    let did = git(&repo, "ana", &["pull", "-q", "--rebase"]);
    assert!(!did.err.contains("was started by both"), "{did:?}");
}

#[test]
fn a_merge_of_what_two_were_to_do_together_says_nothing() {
    let repo = place();
    hark(&repo, "ben", &["assign", "ana,ben", "T1"]).fine();
    git(&repo, "ben", &["commit", "-qam", "The two of them"]);
    git(&repo, "ben", &["push", "-q"]);
    git(&repo, "ana", &["pull", "-q"]);
    set(&repo, "ben", "in-progress", "T1");
    // One that only she starts, too.
    set(&repo, "ana", "in-progress", "T1");
    set(&repo, "ana", "in-progress", "T2");
    git(&repo, "ben", &["push", "-q"]);
    hark(&repo, "ana", &["hooks", "install"]).fine();
    let did = git(&repo, "ana", &["pull", "-q", "--no-rebase", "--no-edit"]);
    assert!(!did.err.contains("was started by"), "{did:?}");
}
