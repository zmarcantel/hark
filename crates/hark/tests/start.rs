//! Starting a branch for an item from the terminal UI, which files change under.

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

use common::Repo;
use screen::{Screen, env};

const FIRST: &str = ".plan/tasks/000/T00001-x.md";

fn plan() -> Repo {
    let repo = Repo::with_git();
    repo.write(
        ".plan/people.yml",
        "ana: {name: Ana, emails: [ana@example.com]}\nben: {name: Ben, emails: [ben@example.com]}\n",
    );
    repo.item("T00001", "title: Lisbon\nkind: task\nstatus: todo", "\nThe text.\n");
    repo.item("T00002", "title: Vienna\nkind: task\nstatus: done", "");
    repo.write("a.txt", "one\n");
    repo.commit("Plan");
    repo
}

fn as_ana(repo: &Repo) -> Screen {
    Screen::with(&repo.plan(), &env(Some("ana")), (160, 50))
}

fn on(repo: &Repo) -> String {
    repo.git(&["branch", "--show-current"]).out.trim().to_owned()
}

#[test]
fn b_makes_a_branch_and_claims_the_item() {
    let repo = plan();
    let mut s = as_ana(&repo);
    s.press("3 home b")
        .sees("Make ana/T00001-x, and go to it?")
        .sees("It starts from main, and T00001 is then yours, and in progress.");
    assert_eq!(on(&repo), "main", "only once it's agreed to");
    s.press("n");
    assert_eq!(on(&repo), "main");
    s.press("b y");
    assert_eq!(on(&repo), "ana/T00001-x");
    assert!(s.said().contains("You're on ana/T00001-x."), "{}", s.said());
    assert!(s.said().contains("staged, for your first commit"), "{}", s.said());
    // It's shown as it is now, and is what `hark branch` does: staged, and nothing else.
    s.sees("◐ T00001");
    let staged = repo.git(&["status", "--porcelain"]).out;
    assert_eq!(staged, format!("M  {FIRST}\n"));
    let text = repo.read(FIRST);
    assert!(text.contains("status: in-progress") && text.contains("ana"), "{text}");
    s.press("b");
    assert_eq!(s.said(), "You're on ana/T00001-x already.");
}

/// By its name among the commands, from the item's own page, which stays.
#[test]
fn its_among_the_commands() {
    let repo = plan();
    let mut s = Screen::at_with(&repo.plan(), &env(Some("ana")), "T00001");
    s.press("ctrl+p")
        .say("start a branch")
        .press("enter")
        .sees("Make ana/T00001-x");
    s.press("enter").sees("T00001 — task").sees("started 20");
    assert_eq!(on(&repo), "ana/T00001-x");
}

#[test]
fn b_goes_to_the_branch_there_is() {
    let repo = plan();
    repo.git(&["switch", "-qc", "ana/T00001-x"]);
    repo.write(FIRST, &repo.read(FIRST).replace("Lisbon", "Porto"));
    repo.commit("Rename it");
    repo.git(&["switch", "-q", "main"]);
    let mut s = as_ana(&repo);
    s.press("3 home").sees("Lisbon");
    s.press("b").sees("Go to ana/T00001-x?").press("enter");
    assert_eq!(on(&repo), "ana/T00001-x");
    // The files are other ones now, and nothing was claimed again.
    s.sees("Porto").misses("Lisbon");
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
}

#[test]
fn what_git_refuses_is_said_and_changes_nothing() {
    let repo = plan();
    repo.git(&["switch", "-qc", "ana/T00001-x"]);
    repo.write("a.txt", "two\n");
    repo.commit("Theirs");
    repo.git(&["switch", "-q", "main"]);
    repo.write("a.txt", "not committed\n");
    let mut s = as_ana(&repo);
    s.press("3 home b enter");
    assert!(
        s.said().contains("Git couldn't switch to ana/T00001-x") && s.said().contains("a.txt"),
        "{}",
        s.said()
    );
    assert_eq!(on(&repo), "main");
    assert_eq!(repo.read("a.txt"), "not committed\n");
    assert_eq!(repo.git(&["status", "--porcelain"]).out, " M a.txt\n");
}

/// What was done before it was on another branch's files.
#[test]
fn undo_doesnt_reach_back_over_it() {
    let repo = plan();
    let mut s = as_ana(&repo);
    s.press("3 home t").answer("Porto");
    s.press("b y");
    assert_eq!(on(&repo), "ana/T00001-x");
    let before = repo.read(FIRST);
    s.press("u");
    assert_eq!(s.said(), "Nothing to undo.");
    assert_eq!(repo.read(FIRST), before);
    // What's done after can be.
    s.press("t").answer("Braga");
    s.press("u").sees("Porto");
}

/// Someone goes to another branch in a terminal beside this one, as `b` in the editor is only a letter.
#[test]
fn whats_half_typed_is_kept_as_files_change() {
    let repo = plan();
    repo.git(&["switch", "-qc", "ana/T00001-x"]);
    repo.write(
        FIRST,
        &repo
            .read(FIRST)
            .replace("title: Lisbon", "title: Porto")
            .replace("T00001: Lisbon", "T00001: Porto"),
    );
    repo.commit("Rename it");
    repo.git(&["switch", "-q", "main"]);
    let mut s = Screen::at_with(&repo.plan(), &env(Some("ana")), "T00001");
    s.press("e").say("Half a b").sees("Half a b");
    assert_eq!(on(&repo), "main");
    repo.git(&["switch", "-q", "ana/T00001-x"]);
    s.app.changed([String::new()]);
    s.settle();
    s.sees("Half a b").press("ctrl+s");
    let text = repo.read(FIRST);
    assert!(text.contains("Half a b") && text.contains("title: Porto"), "{text}");
}

#[test]
fn whats_finished_or_someone_elses_isnt_just_started() {
    let repo = plan();
    let mut s = as_ana(&repo);
    s.press("3 end b");
    assert!(s.said().contains("T00002 is done; reopen it first"), "{}", s.said());
    repo.run(&["status", "in-progress", "T1", "--assign", "ben"]).fine();
    repo.commit("Ben has it");
    let mut s = as_ana(&repo);
    // A yes has to be chosen, and it says who has it.
    s.press("3 home b").sees("ben").press("enter");
    assert_eq!(on(&repo), "main");
    s.press("b y");
    assert_eq!(on(&repo), "ana/T00001-x");
}

/// A plan that no git has.
#[test]
fn without_git_it_says_so() {
    let repo = Repo::new();
    repo.item("T00001", "title: Lisbon\nkind: task\nstatus: todo", "");
    let mut s = as_ana(&repo);
    s.press("3 home b");
    assert_eq!(s.said(), "This isn't in a git repository.");
    assert!(repo.read(FIRST).contains("status: todo"));
}
