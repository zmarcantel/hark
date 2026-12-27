//! Who has an item once it's started: whoever started it, unless someone has it.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Did, Repo};

/// Ana is who git says is running it.
fn plan() -> Repo {
    let repo = Repo::with_git();
    repo.write(
        ".plan/people.yml",
        "ana: {emails: [ana@example.com]}\nben: {emails: [ben@example.com]}\n",
    );
    for id in ["T00001", "T00002", "T00003"] {
        repo.task(id);
    }
    repo.item("T00004", "title: Bens\nkind: task\nstatus: todo\nassignees: [ben]", "");
    repo.item("T00005", "title: M\nkind: milestone\nstatus: todo", "");
    repo.commit("Plan");
    repo
}

fn has(repo: &Repo, n: u32) -> String {
    let text = repo.read(&format!(".plan/tasks/000/T0000{n}-x.md"));
    let line = text.lines().find_map(|l| l.strip_prefix("assignees: "));
    line.unwrap_or_default().to_owned()
}

#[test]
fn whoever_starts_an_item_has_it() {
    let repo = plan();
    let start = |args: &[&str]| repo.run(&[&["status", "in-progress"], args].concat()).fine();
    let did = start(&["T1", "T4", "T5", "--force"]);
    // And then a warning that the milestone has nothing under it.
    assert!(
        did.out.starts_with(
            "T00001: status todo → in-progress, assigned to ana\nT00004: status todo → in-progress\n\
         T00005: status todo → in-progress\n"
        ),
        "{did:?}"
    );
    assert_eq!(
        (has(&repo, 1), has(&repo, 4), has(&repo, 5)),
        ("[ana]".into(), "[ben]".into(), String::new()),
        "Ben still has his, and a milestone isn't worked on itself"
    );
    start(&["T2", "--no-claim"]);
    assert_eq!(has(&repo, 2), "");
    // It's under way already: who has it isn't told by who says so again.
    assert!(start(&["T2"]).out.contains("no change"));
    start(&["T3", "--assign", "ben,me"]);
    assert_eq!(has(&repo, 3), "[ben, ana]");
    assert!(
        start(&["T3", "--assign", "ben"])
            .out
            .contains("T00003: assigned to ben")
    );
    assert_eq!(has(&repo, 3), "[ben]");
}

/// Taking an item from someone, or starting what they're at, is never done without a word.
#[test]
fn who_had_it_is_said() {
    let repo = plan();
    let start = |args: &[&str]| repo.run(&[&["status", "in-progress"], args].concat()).fine().out;
    // Ben's, and begun by him.
    let did = start(&["T4", "--assign", "ben"]);
    assert!(did.starts_with("T00004: status todo → in-progress\n"), "{did}");
    let did = start(&["T4", "--force"]);
    assert!(
        did.contains("no change") && did.contains("T00004 is in progress already: ben has it"),
        "{did}"
    );
    assert_eq!(has(&repo, 4), "[ben]");
    let did = start(&["T4", "--assign", "me"]);
    assert!(did.contains("T00004: assigned to ana, no longer to ben"), "{did}");
    assert_eq!(has(&repo, 4), "[ana]");
    // Her own is no news to her.
    assert_eq!(start(&["T4"]).trim(), "no change");
    // Nor is anything lost by one who joins.
    let did = start(&["T4", "--assign", "ana,ben"]);
    assert!(did.contains("T00004: assigned to ana, ben\n"), "{did}");
}

#[test]
fn only_starting_assigns() {
    let repo = plan();
    repo.run(&["status", "done", "T1"]).fine();
    assert_eq!(has(&repo, 1), "");
    for option in [&["--assign", "ben"][..], &["--no-claim"]] {
        let did = repo.run(&[&["status", "done", "T2"], option].concat());
        assert!(did.code != 0 && did.err.contains("is for starting items"), "{did:?}");
    }
    let did = repo.run(&["status", "in-progress", "T2", "--assign", "zed"]).refused();
    assert!(did.err.contains("zed") && repo.read(".plan/tasks/000/T00002-x.md").contains("status: todo"));
}

#[test]
fn a_stranger_starts_it_for_nobody() {
    let repo = plan();
    let stranger = |id: &str| -> Did {
        let mut command = repo.hark(&["status", "in-progress", id]);
        command.env("HARK_ME", "cat").output().unwrap().into()
    };
    let did = stranger("T1").fine();
    assert!(
        did.out.contains("assigned to nobody") && did.out.contains("cat"),
        "{did:?}"
    );
    assert_eq!(has(&repo, 1), "");
    // Someone has it, so there's nothing to say.
    assert!(!stranger("T4").fine().out.contains("nobody"));
    // Where nobody is known of, nobody could have it.
    std::fs::remove_file(repo.path(".plan/people.yml")).unwrap();
    let repo2 = Repo::new();
    repo2.task("T00001");
    let did = repo2.run(&["status", "in-progress", "T1"]).fine();
    assert_eq!(did.out, "T00001: status todo → in-progress\n");
}

#[test]
fn a_commit_that_starts_an_item_gives_it_to_its_author() {
    let repo = plan();
    repo.run(&["hooks", "install"]).fine();
    let commit = |author: &str, message: &str| -> Did {
        let who = format!("X <{author}@example.com>");
        let mut command = repo.command("git");
        command.args(["commit", "-q", "--allow-empty", "--author", &who, "-m", message]);
        command.output().unwrap().into()
    };
    let did = commit("ben", "x\n\nStarts: T00001").fine();
    assert!(did.err.contains("T00001 in-progress and assigned to ben"), "{did:?}");
    assert_eq!(has(&repo, 1), "[ben]");
    let did = commit("ben", "x\n\nStarts: T00004").fine();
    assert!(did.err.contains("T00004 in-progress; added"), "{did:?}");
    assert_eq!(has(&repo, 4), "[ben]");
    let did = commit("cat", "x\n\nStarts: T00002").fine();
    assert!(did.err.contains("assigned to nobody"), "{did:?}");
    assert_eq!(has(&repo, 2), "");

    // Started by hand and left unstaged, and finished by a commit: it all goes along.
    repo.run(&["status", "in-progress", "T3"]).fine();
    commit("ana", "x\n\nFixes: T00003").fine();
    assert_eq!(has(&repo, 3), "[ana]");
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
}

/// It can be begun early, but whoever does should know.
#[test]
fn starting_what_waits_says_for_what() {
    let repo = plan();
    repo.run(&["require", "T1", "--on", "T2,T4"]).fine();
    repo.run(&["status", "done", "T4"]).fine();
    repo.commit("Wait");
    let waits = "T00001 still waits for T00002 (todo)";
    let did = repo.run(&["status", "in-progress", "T1"]).fine();
    assert!(did.out.contains(waits) && !did.out.contains("T00004"), "{did:?}");
    // It's no news once it's begun, or of one that waits for nothing.
    for id in ["T1", "T3"] {
        let did = repo.run(&["status", "in-progress", id]).fine();
        assert!(!did.out.contains("still waits"), "{did:?}");
    }
    repo.git(&["checkout", "-q", "."]);
    let did = repo.run(&["branch", "T1"]).fine();
    assert!(did.out.contains(waits), "{did:?}");
}
