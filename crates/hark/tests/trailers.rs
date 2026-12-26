//! Trailers that did nothing, as the git hooks didn't run: what `hark check` says of them, and of those that did.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;

use common::{Did, Repo};

/// Two items on main, pushed as v0, in a clone with no hooks.
fn repo() -> Repo {
    let repo = Repo::with_git();
    repo.made("T00001", "First thing", "");
    repo.made("T00002", "Second thing", "");
    repo.commit("Start");
    repo.git(&["tag", "v0"]);
    repo
}

/// A commit of some work, and nothing of the plan.
fn work(repo: &Repo, message: &str) -> String {
    let name = format!("work-{}", repo.git(&["rev-list", "--count", "HEAD"]).out.trim());
    repo.write(&name, "x");
    repo.commit(message);
    sha(repo)
}

fn sha(repo: &Repo) -> String {
    repo.git(&["rev-parse", "HEAD"]).out.trim().to_owned()
}

fn since(repo: &Repo, from: &str) -> Did {
    repo.run(&["check", "--commits", from])
}

fn says(did: &Did, wanted: &[&str]) {
    let said = format!("{}{}", did.out, did.err);
    assert_eq!(did.code, 1, "{said}");
    wanted.iter().for_each(|w| assert!(said.contains(w), "{w}: {said}"));
}

#[test]
fn one_on_a_branch_fails_the_check() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "topic"]);
    let commit = work(&repo, "Do it\n\nFixes: T00001\nRefs: T00002");
    // By itself, `check` reads no commits.
    repo.run(&["check"]).fine();
    let wanted = [&commit[..7], "`Fixes: T00001`", "still todo", "hark status done T00001"];
    says(&repo.run(&["check", "--new"]), &wanted);
    says(&repo.run(&["check", "--against", "main"]), &wanted);
    says(&since(&repo, "main"), &wanted);
    let json: serde_json::Value = serde_json::from_str(&repo.run(&["check", "--new", "--format", "json"]).out).unwrap();
    assert!(
        json["ok"] == false && json["errors"][0].to_string().contains("T00001-first-thing.md"),
        "{json}"
    );
    // What it says to do is what puts it right.
    repo.run(&["status", "done", "T00001"]).fine();
    repo.run(&["check", "--new"]).fine();
    repo.commit("Say so");
    repo.run(&["check", "--new"]).fine();
}

#[test]
fn one_on_main_after_a_merge_fails_the_check() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "topic"]);
    work(&repo, "Do it\n\nCloses: T00001");
    repo.git(&["switch", "-q", "main"]);
    work(&repo, "Meanwhile");
    // As GitHub's button does, with a trailer in the merge's own message too.
    repo.git(&["merge", "-q", "--no-ff", "topic", "-m", "Merge topic\n\nStarts: T00002"]);
    says(
        &since(&repo, "v0"),
        &["`Closes: T00001`", "`Starts: T00002`", "hark status in-progress T00002"],
    );
    // The next push has no part in it.
    let pushed = sha(&repo);
    work(&repo, "More");
    since(&repo, &pushed).fine();
}

/// Its trailer may come from a pull request's description, and the branch is gone.
#[test]
fn one_in_a_squash_fails_the_check() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "topic"]);
    work(&repo, "wip");
    repo.git(&["switch", "-q", "main"]);
    repo.git(&["merge", "-q", "--squash", "topic"]);
    repo.git(&["commit", "-q", "-m", "Do it (#12)\n\nWhat it does.\n\nFixes: T00001"]);
    repo.git(&["branch", "-q", "-D", "topic"]);
    let commit = sha(&repo);
    says(&since(&repo, "v0"), &[&commit[..7], "`Fixes: T00001`"]);
}

/// GitHub's own button puts those who worked on it in a paragraph after the trailer, so git doesn't take it for one.
#[test]
fn one_thats_not_in_the_last_paragraph_fails_the_check() {
    let repo = repo();
    let commit = work(&repo, "Do it (#12)\n\nFixes: T00001\n\nCo-authored-by: Uma <uma@x.org>");
    let wanted = [
        &commit[..7],
        "`Fixes: T00001`",
        "last paragraph",
        "hark status done T00001",
    ];
    says(&since(&repo, "v0"), &wanted);
    repo.run(&["status", "done", "T00001"]).fine();
    since(&repo, "v0").fine();
    // However it's written. And only one that names an item may be meant: else it's an example, which nobody could
    // put right without another commit in its place.
    let start = sha(&repo);
    work(&repo, "x\n\nFixes: T00001,\n t2\n\nCo-authored-by: Uma <uma@x.org>");
    says(&since(&repo, &start), &["`Fixes: T00002`"]);
    let start = sha(&repo);
    work(
        &repo,
        "x\n\nFixes: T00099\n\nis how one is written, or:\n\n```\nFixes: T00002\n```\n\nSo.",
    );
    let did = since(&repo, &start).fine();
    assert!(format!("{}{}", did.out, did.err).contains("no such item"), "{did:?}");
}

#[test]
fn those_that_the_hooks_acted_on_are_fine() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    let path = std::env::join_paths(
        std::iter::once(
            std::path::Path::new(env!("CARGO_BIN_EXE_hark"))
                .parent()
                .unwrap()
                .to_owned(),
        )
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    repo.write("a", "x");
    repo.git(&["add", "-A"]);
    let mut commit = repo.command("git");
    commit.args(["commit", "-q", "-m", "Do it\n\nFixes: T00001\nStarts: T00002"]);
    let did = Did::from(commit.env("PATH", path).output().unwrap()).fine();
    assert!(did.err.contains("T00001 done"), "{did:?}");
    since(&repo, "v0").fine();
    // And if they've gone on, or back, since then.
    repo.run(&["status", "todo", "T00001", "T00002"]).fine();
    since(&repo, "v0").fine();
    repo.commit("Not yet, it turns out");
    since(&repo, "v0").fine();
}

/// Reopened after someone did by hand what the trailer didn't.
#[test]
fn one_reopened_since_is_fine() {
    let repo = repo();
    work(&repo, "Do it\n\nFixes: T00001");
    repo.run(&["status", "done", "T00001"]).fine();
    repo.commit("Done");
    repo.run(&["status", "in-progress", "T00001"]).fine();
    repo.commit("It isn't");
    since(&repo, "v0").fine();
    // But not if it was done and reopened before.
    let before = sha(&repo);
    work(&repo, "Now it is\n\nFixes: T00001");
    says(&since(&repo, &before), &["still in-progress"]);
}

#[test]
fn a_commit_thats_reverted_is_fine() {
    let repo = repo();
    let commit = work(&repo, "Do it\n\nFixes: T00001");
    repo.git(&["revert", "--no-edit", &commit]);
    since(&repo, "v0").fine();
    // And with the revert reverted, it counts again.
    repo.git(&["revert", "--no-edit", "HEAD"]);
    says(&since(&repo, "v0"), &["`Fixes: T00001`"]);
}

#[test]
fn one_thats_called_something_else_now_is_followed() {
    let repo = repo();
    work(&repo, "Do it\n\nFixes: T00001");
    repo.run(&["renumber", "T00001", "--to", "T00009"]).fine();
    repo.commit("Another id");
    says(
        &since(&repo, "v0"),
        &["`Fixes: T00001`", "T00009 now", "hark status done T00009"],
    );
    repo.run(&["status", "done", "T00009"]).fine();
    since(&repo, "v0").fine();
    repo.commit("Done");
    repo.run(&["archive", "T00009"]).fine();
    since(&repo, "v0").fine();
}

#[test]
fn whats_in_no_plan_is_said() {
    let repo = repo();
    work(&repo, "One\n\nFixes: T00077");
    says(&since(&repo, "v0"), &["`Fixes: T00077`", "no such item"]);
    // A slip in the message can't be put right on main, so it's only a warning.
    let before = sha(&repo);
    work(&repo, "Two\n\nFixes: the login page");
    let did = since(&repo, &before).fine();
    assert!(
        format!("{}{}", did.out, did.err).contains("did nothing: 'Fixes: the login page'"),
        "{did:?}"
    );
    // Nor is one that isn't about this plan anything to do with it.
    let before = sha(&repo);
    work(&repo, "Three\n\nFixes: #12");
    let did = since(&repo, &before).fine();
    assert!(
        !did.out.contains("did nothing") && !did.err.contains("did nothing"),
        "{did:?}"
    );
}

#[test]
fn a_first_push_has_nothing_to_go_by() {
    let repo = repo();
    let did = since(&repo, &"0".repeat(40)).fine();
    assert!(did.err.contains("no commit to read from"), "{did:?}");
    since(&repo, "nowhere").refused();
}

/// A hand-off that did nothing is said, unless the work has gone further since, or was dropped or archived.
#[test]
fn whats_gone_further_than_a_trailer_asked_is_fine() {
    let repo = repo();
    repo.write(".plan/people.yml", "ana: {name: Ana}\numa: {name: Uma}\n");
    repo.commit("Us");
    work(&repo, "Do it\n\nHands-off: T00001 uma\nFixes: T00002");
    let both = ["`Hands-off: T00001`", "--assign uma", "`Fixes: T00002`"];
    says(&since(&repo, "v0"), &both);
    repo.run(&["status", "in-progress", "T00001", "--assign", "ana"]).fine();
    says(&since(&repo, "v0"), &both);
    repo.run(&["drop", "not needed", "T00002"]).fine();
    let did = since(&repo, "v0");
    says(&did, &both[..2]);
    assert!(!format!("{}{}", did.out, did.err).contains("T00002"), "{did:?}");
    repo.run(&["status", "done", "T00001"]).fine();
    since(&repo, "v0").fine();
    repo.run(&["archive"]).fine();
    assert!(!repo.plan().join("tasks/000/T00001-first-thing.md").exists());
    since(&repo, "v0").fine();
    repo.commit("Put it away");
    since(&repo, "v0").fine();
    // One that wasn't made yet when the commit named it: git has no file of it from then.
    let before = sha(&repo);
    work(&repo, "Do more\n\nFixes: T00003");
    says(&since(&repo, &before), &["`Fixes: T00003`", "no such item"]);
    repo.made("T00003", "Third thing", "");
    repo.run(&["status", "done", "T00003"]).fine();
    repo.run(&["archive"]).fine();
    since(&repo, &before).fine();
}
