//! Questions that are asked on branches, and that the plan here doesn't have.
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
use serde_json::{Value, json};

/// Main has one question. Branch `one` asks another, and has a new task; `two` asks something else by the same id.
fn repo() -> Repo {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", "ana:\n  emails: [ana@example.com]\nben: {}\n");
    repo.item("T00001", "title: On main\nkind: decision\nstatus: todo", "");
    repo.commit("The plan");
    ask(
        &repo,
        "one",
        "T00002-which-database.md",
        "Which database?",
        "owner: ben\n",
    );
    ask(&repo, "two", "T00002-which-cache.md", "Which cache?", "");
    repo
}

/// Ask something on a branch of its own.
fn ask(repo: &Repo, branch: &str, file: &str, title: &str, more: &str) {
    repo.git(&["switch", "-q", "-c", branch, "main"]);
    write(repo, file, title, &format!("kind: decision\nstatus: todo\n{more}"));
    repo.commit("Ask");
    repo.git(&["switch", "-q", "main"]);
}

fn write(repo: &Repo, file: &str, title: &str, front: &str) {
    let (id, _) = file.split_once('-').unwrap();
    let text = format!("---\nid: {id}\ntitle: {title}\n{front}---\n\n# {id}: {title}\n");
    repo.write(&format!(".plan/tasks/000/{file}"), &text);
}

fn read(repo: &Repo, args: &[&str]) -> Value {
    let args = [args, &["--format", "json"]].concat();
    serde_json::from_str(&repo.run(&args).fine().out).unwrap()
}

/// The titles of what's asked, and on which branches.
fn asked(said: &Value) -> Vec<(&str, &Value)> {
    let questions = said["asked_on_branches"]["questions"].as_array();
    let each = questions.into_iter().flatten();
    each.map(|q| (q["title"].as_str().unwrap(), &q["branches"])).collect()
}

#[test]
fn a_question_on_a_branch_is_listed_apart_from_mains() {
    let repo = repo();
    let said = read(&repo, &["next"]);
    let (one, two) = (json!(["one"]), json!(["two"]));
    assert_eq!(asked(&said), [("Which cache?", &two), ("Which database?", &one)]);
    // Main's don't have them.
    let ids: Vec<&Value> = said["decisions"].as_array().unwrap().iter().map(|d| &d["id"]).collect();
    assert_eq!(ids, ["T00001"]);
    assert_eq!(said["counts"]["decisions"], 1);
    let text = repo.run(&["next"]).fine().out;
    assert!(
        text.contains(
            "Asked on branches only (2)\n    T00002  Which cache?  on two\n    T00002  Which database?  @ben  on one\n"
        ),
        "{text}"
    );
    // Ana's are those that nobody has.
    assert_eq!(asked(&read(&repo, &["standup"])), [("Which cache?", &two)]);
    assert_eq!(asked(&read(&repo, &["standup", "--for", "ben"])).len(), 2);
    let text = repo.run(&["standup", "--everyone"]).fine().out;
    assert!(text.contains("Asked on branches only (2)"), "{text}");
    // What isn't here can't be matched.
    assert_eq!(
        read(&repo, &["next", "--where", "cache"])["asked_on_branches"],
        Value::Null
    );
}

#[test]
fn it_goes_once_its_answered_or_main_has_it() {
    let repo = repo();
    // Answered on its branch.
    repo.git(&["switch", "-q", "two"]);
    write(
        &repo,
        "T00002-which-cache.md",
        "Which cache?",
        "kind: decision\nstatus: done\n",
    );
    repo.commit("Answer");
    // Main has it since, by a squash, and with another id.
    repo.git(&["switch", "-q", "main"]);
    write(
        &repo,
        "T00005-which-database.md",
        "Which database?",
        "kind: decision\nstatus: todo\n",
    );
    repo.commit("Ask it here");
    assert_eq!(read(&repo, &["next"])["asked_on_branches"], Value::Null);
    let text = repo.run(&["next"]).fine().out;
    assert!(!text.contains("on branches"), "{text}");
}

#[test]
fn show_says_which_branches_have_an_id() {
    let repo = repo();
    let text = repo.run(&["show", "T2"]).fine().out;
    for said in [
        "T00002  Which database?\n    decision, todo, not here, only on one\n",
        "T00002  Which cache?\n    decision, todo, not here, only on two\n",
    ] {
        assert!(text.contains(said), "{text}");
    }
    assert_eq!(read(&repo, &["show", "T2"]).as_array().unwrap().len(), 2);
    assert!(repo.run(&["show", "T3"]).refused().err.contains("no item T00003"));
    // Where one of them is here, the other is another item.
    repo.git(&["switch", "-q", "one"]);
    let text = repo.run(&["show", "T2"]).fine().out;
    assert!(
        text.contains("Which database?") && text.contains("another item has this id on two  Which cache?"),
        "{text}"
    );
}

#[test]
fn a_question_that_was_fetched_says_as_of_when() {
    let repo = repo();
    repo.write(".gitignore", "gitconfig\nhub.git\nben\n");
    repo.commit("Ignore");
    repo.git(&["clone", "-q", "--bare", ".", "hub.git"]);
    repo.git(&["clone", "-q", "hub.git", "ben"]);
    // One that nobody has touched for a year isn't read.
    let mut old = repo.command("git");
    old.env("GIT_COMMITTER_DATE", "2020-01-01T12:00:00Z");
    old.args(["-C", "ben", "commit-tree", "-m", "Old", "HEAD^{tree}"]);
    let sha = String::from_utf8(old.output().unwrap().stdout).unwrap();
    repo.git(&["-C", "ben", "branch", "old", sha.trim()]);
    let did = repo.hark(&["next"]).current_dir(repo.path("ben")).output().unwrap();
    let text = String::from_utf8(did.stdout).unwrap();
    assert!(
        text.contains("Asked on branches only (2), as of the last fetch, 20")
            && text.contains(", without 1 branch that wasn't read\n")
            && text.contains("Which cache?  on origin/two\n"),
        "{text}"
    );
}

#[test]
fn the_decisions_view_has_them_under_the_rest() {
    let repo = repo();
    let mut s = screen::Screen::of(&repo.plan());
    s.press("7").sees("On main").sees("Asked on branches only (2)");
    s.sees("T00002  Which database?  @ben  on one");
    // They can't be chosen: there's nothing here to change.
    s.press("down down enter")
        .sees("T00001")
        .misses("Asked on branches only");
}
