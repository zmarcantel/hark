//! Branches linked to items by hand, which can't be worked out again.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Did, Repo};

const LINKS: &str = ".git/hark/branch-links.json";

fn repo() -> Repo {
    let repo = Repo::with_git();
    for n in 1..=4 {
        repo.task(&format!("T{n:05X}"));
    }
    repo.commit("The plan");
    repo
}

#[test]
fn a_branch_starts_from_an_id_however_its_typed() {
    let repo = repo();
    assert!(
        repo.run(&["branch", "t3"])
            .fine()
            .out
            .contains("created and switched to")
    );
    assert!(repo.run(&["branch", "T99"]).refused().err.contains("no item T99"));
    assert!(
        repo.run(&["branch", "link"])
            .refused()
            .err
            .contains("hark branch [ID | link ID")
    );
}

/// Two people would otherwise have a branch each for one item, and not know.
#[test]
fn a_branch_someone_has_for_the_item_is_mentioned() {
    let repo = repo();
    let hub = tempfile::tempdir().unwrap();
    repo.git(&["init", "-q", "--bare", hub.path().to_str().unwrap()]);
    repo.git(&["remote", "add", "origin", hub.path().to_str().unwrap()]);
    repo.git(&["switch", "-q", "-c", "ben/T00001-editor"]);
    repo.commit("Half of it");
    repo.git(&["push", "-q", "origin", "HEAD"]);
    repo.git(&["switch", "-q", "main"]);
    repo.git(&["branch", "-q", "-D", "ben/T00001-editor"]);
    for did in [
        repo.run(&["branch", "T1"]).refused(),
        repo.run(&["branch", "--force", "T1"]).fine(),
    ] {
        let said = format!("{}{}", did.out, did.err);
        assert!(
            said.contains("origin/ben/T00001-editor is for T00001 too (1 ahead")
                && said.contains("git switch ben/T00001-editor"),
            "{said}"
        );
    }
    let did = repo.run(&["branch", "T2"]).fine();
    assert!(!format!("{}{}", did.out, did.err).contains("too ("), "{did:?}");

    // Your own, pushed from another clone, is gone on with, not begun again.
    let name = repo.git(&["branch", "--show-current"]).out.trim().to_owned();
    repo.commit("Begin");
    let begun = repo.git(&["rev-parse", "HEAD"]).out;
    repo.git(&["push", "-q", "origin", "HEAD"]);
    repo.git(&["switch", "-q", "main"]);
    repo.git(&["branch", "-q", "-D", &name]);
    repo.run(&["branch", "T2"]).fine();
    assert_eq!(repo.git(&["rev-parse", "HEAD"]).out, begun);
}

#[test]
fn three_ways_a_branch_is_for_an_item() {
    let repo = repo();
    for (name, message) in [
        ("ana/t00002-retry", "Work"),
        ("misc", "Tidy\n\nRefs: t-00003"),
        ("spike", "Try a thing"),
    ] {
        repo.git(&["switch", "-q", "-c", name, "main"]);
        repo.commit(message);
    }
    repo.git(&["switch", "-q", "main"]);
    assert!(
        repo.run(&["branch", "link", "T00004", "spike"])
            .fine()
            .out
            .contains("spike is for T00004")
    );
    assert!(
        repo.run(&["branch", "link", "T00004", "spike"])
            .fine()
            .out
            .contains("already")
    );
    let all = repo.run(&["branch"]).fine().out;
    for said in [
        "T00002 Item T00002  todo, named for it",
        "T00003 Item T00003  todo, a commit's trailer",
        "T00004 Item T00004  todo, linked",
    ] {
        assert!(all.contains(said), "{said} in {all}");
    }
    repo.run(&["branch", "unlink", "T00004", "spike"]).fine();
    assert!(!repo.run(&["branch"]).fine().out.contains("T00004"));
    assert!(
        repo.run(&["branch", "link", "T00004", "nowhere"])
            .refused()
            .err
            .contains("there's no branch nowhere")
    );
}

#[test]
fn damaged_links_are_kept_and_said() {
    let repo = repo();
    repo.run(&["branch", "link", "T00001", "main"]).fine();
    repo.write(LINKS, "not json");
    let said = repo.run(&["branch", "--all"]).fine().out;
    assert!(said.contains("warning") && said.contains("branch-links.json"), "{said}");
    repo.run(&["list"]).fine();
    // Not written over: whoever made them may yet put them right.
    repo.run(&["branch", "link", "T00002", "main"]).refused();
    assert_eq!(repo.read(LINKS), "not json");
}

/// Links that can't be read aren't taken to be none, which the next link would have written over.
#[cfg(unix)]
#[test]
fn links_that_cant_be_read_are_kept() {
    use std::os::unix::fs::PermissionsExt;
    let repo = repo();
    repo.run(&["branch", "link", "T00001", "main"]).fine();
    let before = repo.read(LINKS);
    let path = repo.path(LINKS);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o200)).unwrap();
    let did = repo.run(&["branch", "link", "T00002", "main"]);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    did.refused();
    assert_eq!(repo.read(LINKS), before);
}

#[test]
fn a_damaged_cache_is_made_again() {
    let repo = repo();
    repo.git(&["branch", "T00001-x"]);
    let before = repo.run(&["branch", "--all"]).fine().out;
    repo.write(".git/hark/branches.json", "{\"half");
    assert_eq!(repo.run(&["branch", "--all"]).fine().out, before);
}

/// The date on a branch is the one where you are, like every other date.
#[test]
fn a_branchs_date_is_local() {
    let repo = repo();
    repo.write(".plan/config.yml", "branches: {window_days: 100000}\n");
    repo.git(&["switch", "-q", "-c", "T00001-x"]);
    let mut commit = repo.command("git");
    commit
        .args(["commit", "-q", "--allow-empty", "-m", "Late"])
        .env("GIT_COMMITTER_DATE", "2026-12-19T22:30:00-0600");
    assert!(commit.status().unwrap().success());
    for (zone, day) in [("America/Chicago", "2026-12-19"), ("UTC", "2026-12-20")] {
        let did: common::Did = repo.hark(&["branch", "--all"]).env("TZ", zone).output().unwrap().into();
        assert!(did.fine().out.contains(&format!("1 ahead, {day}")), "{zone}");
    }
}

/// With no branch named, it's the one you're on.
#[test]
fn a_link_is_for_the_branch_youre_on() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "spike"]);
    assert!(
        repo.run(&["branch", "link", "T00004"])
            .fine()
            .out
            .contains("spike is for T00004")
    );
    repo.git(&["checkout", "-q", "--detach"]);
    assert!(
        repo.run(&["branch", "link", "T00004"])
            .refused()
            .err
            .contains("you're not on a branch")
    );
}

/// What a remote calls its default branch isn't one more branch, nor is the remote's copy of one that's here.
#[test]
fn each_branch_is_listed_once() {
    let from = repo();
    from.git(&["branch", "T00002-theirs"]);
    from.git(&["branch", "T00003-both"]);
    let repo = Repo::new();
    repo.git(&["clone", "-q", from.dir.path().to_str().unwrap(), "clone"]);
    let run = |program: &str, args: &[&str]| -> common::Did {
        repo.command(program)
            .args(args)
            .current_dir(repo.path("clone"))
            .output()
            .unwrap()
            .into()
    };
    run("git", &["switch", "-q", "T00003-both"]).fine();
    let out = run(env!("CARGO_BIN_EXE_hark"), &["branch", "--all"]).fine().out;
    assert!(
        out.contains("origin/T00002-theirs") && out.contains("T00003-both"),
        "{out}"
    );
    assert!(
        !out.contains("origin/T00003-both") && !out.contains("origin/HEAD") && !out.contains("  origin/main"),
        "{out}"
    );
}

/// A branch that's deleted, and made again later with nothing of its own, starts from nothing.
#[test]
fn a_deleted_branch_is_forgotten() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "other"]);
    repo.git(&["switch", "-q", "-c", "T00001-x"]);
    repo.commit("Work");
    repo.run(&["branch", "--all"]).fine();
    let kept = || repo.read(".git/hark/branches.json");
    assert!(kept().contains("refs/heads/T00001-x") && kept().contains("refs/heads/other"));
    repo.git(&["switch", "-q", "other"]);
    repo.git(&["branch", "-D", "T00001-x"]);
    repo.commit("Work here"); // only a branch that moved has them all looked at again
    repo.run(&["branch", "--all"]).fine();
    assert!(!kept().contains("refs/heads/T00001-x") && kept().contains("refs/heads/other"));
}

/// Git forgets where a branch has been when it's deleted, and so must this.
#[test]
fn a_branch_made_again_isnt_merged() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "T00001-x"]);
    repo.commit("Work");
    repo.run(&["branch", "--all"]).fine(); // seen with a commit of its own
    repo.git(&["switch", "-q", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", "Merge", "T00001-x"]);
    let merged = repo.run(&["branch", "--all"]).fine().out;
    assert!(merged.contains("merged"), "{merged}");
    repo.git(&["branch", "-q", "-d", "T00001-x"]);
    repo.git(&["branch", "T00001-x"]);
    let again = repo.run(&["branch", "--all"]).fine().out;
    assert!(again.contains("T00001-x") && !again.contains("merged"), "{again}");
}

/// That a branch had commits of its own is known only to who saw them before main had them.
#[test]
fn another_plans_settings_forget_no_branch() {
    let repo = repo();
    repo.git(&["config", "core.logAllRefUpdates", "false"]); // which would say where it was
    repo.git(&["switch", "-q", "-c", "T00001-x"]);
    repo.commit("Work");
    repo.run(&["branch", "--all"]).fine();
    repo.git(&["switch", "-q", "main"]);
    repo.git(&["merge", "-q", "--ff-only", "T00001-x"]);
    repo.write(".plan/config.yml", "trailers: {implements: done}\n");
    let said = repo.run(&["branch", "--all"]).fine().out;
    assert!(said.contains("merged"), "{said}");
}

/// Its history grows with no branch moving.
#[test]
fn a_shallow_clone_thats_deepened_is_looked_at_again() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "T00001-x"]);
    repo.commit("One\n\nRefs: T00002");
    repo.commit("Two");
    repo.commit("Three");
    repo.git(&["switch", "-q", "main"]);
    let from = format!("file://{}", repo.path("").display());
    repo.git(&["clone", "-q", "--no-single-branch", "--depth", "1", &from, "clone"]);
    let branches = || -> Did {
        repo.hark(&["branch", "--all"])
            .current_dir(repo.path("clone"))
            .output()
            .unwrap()
            .into()
    };
    let said = branches().fine().out;
    assert!(!said.contains("3 ahead") && !said.contains("T00002"), "{said}");
    repo.git(&["-C", "clone", "fetch", "-q", "--unshallow"]);
    let said = branches().fine().out;
    assert!(said.contains("3 ahead") && said.contains("T00002"), "{said}");
}

// -- what's read of them --------------------------------------------------------------------------

/// Commit on this branch, some days ago.
fn commit(repo: &Repo, days: i64, message: &str) {
    let at = format!(
        "@{} +0000",
        std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64 - days * 86_400
    );
    let mut commit = repo.command("git");
    commit
        .args(["commit", "-q", "--allow-empty", "-m", message])
        .env("GIT_COMMITTER_DATE", &at)
        .env("GIT_AUTHOR_DATE", &at);
    assert!(commit.status().unwrap().success());
}

fn on(repo: &Repo, name: &str, days: i64, message: &str) {
    repo.git(&["switch", "-q", "-c", name, "main"]);
    commit(repo, days, message);
    repo.git(&["switch", "-q", "main"]);
}

fn listed(repo: &Repo) -> String {
    repo.run(&["branch"]).fine().out
}

#[test]
fn the_newest_comes_first_after_the_one_youre_on() {
    let repo = repo();
    for (n, days) in [(1, 9), (2, 3), (3, 6)] {
        on(&repo, &format!("T0000{n}-x"), days, "Work");
    }
    on(&repo, "T00004-old", 100, "Work");
    let order = |said: &str| -> Vec<String> {
        let mut at: Vec<(usize, String)> = (1..=4)
            .filter_map(|n| Some((said.find(&format!("T0000{n}-"))?, n.to_string())))
            .collect();
        at.sort();
        at.into_iter().map(|(_, n)| n).collect()
    };
    assert_eq!(
        order(&listed(&repo)),
        ["2", "3", "1"],
        "4 is older than anyone's still working on"
    );
    repo.git(&["switch", "-q", "T00001-x"]);
    assert_eq!(order(&listed(&repo)), ["1", "2", "3"]);
    repo.git(&["switch", "-q", "main"]);
    repo.write(".plan/config.yml", "branches: {window_days: 4}\n");
    assert_eq!(order(&listed(&repo)), ["2"]);
    repo.write(".plan/config.yml", "branches: {window_days: 400}\n");
    assert_eq!(order(&listed(&repo)), ["2", "3", "1", "4"]);
    // One that someone linked isn't abandoned, however old.
    repo.write(".plan/config.yml", "branches: {window_days: 4}\n");
    repo.run(&["branch", "link", "T3", "T00004-old"]).fine();
    assert!(listed(&repo).contains("T00004-old"));
}

#[test]
fn what_main_is_can_be_said_or_is_the_remotes() {
    let repo = repo();
    on(&repo, "T00001-x", 1, "Work");
    // Less its first line, which names main.
    let alone = |repo: &Repo| {
        repo.run(&["branch", "--all"])
            .fine()
            .out
            .lines()
            .skip(1)
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(!alone(&repo).contains("main"), "{}", alone(&repo));
    // With a remote, its default branch is, and the local one that follows it isn't another.
    let origin = repo.path("origin.git").to_str().unwrap().to_owned();
    repo.git(&["init", "-q", "--bare", "-b", "main", &origin]);
    repo.git(&["remote", "add", "origin", &origin]);
    repo.git(&["push", "-q", "-u", "origin", "main", "T00001-x"]);
    repo.git(&["remote", "set-head", "origin", "main"]);
    let all = alone(&repo);
    assert!(
        all.matches("T00001-x").count() == 1 && !all.contains("origin/main"),
        "the pushed copy is the same branch: {all}"
    );
    // Only there: someone else's.
    repo.git(&["branch", "-q", "-D", "T00001-x"]);
    assert!(listed(&repo).contains("origin/T00001-x"), "{}", listed(&repo));
    // Work is measured from the main that's named.
    repo.git(&["switch", "-q", "-c", "develop"]);
    commit(&repo, 1, "Refs: T00002");
    on(&repo, "spike", 1, "x");
    repo.git(&["switch", "-q", "develop"]);
    assert!(alone(&repo).contains("develop"));
    repo.write(".plan/config.yml", "branches: {main: develop}\n");
    assert!(!alone(&repo).contains("develop"), "{}", alone(&repo));
    repo.write(".plan/config.yml", "branches: {main: nowhere}\n");
    let did = repo.run(&["branch"]);
    assert!(did.code == 1 && did.err.contains("nowhere"), "{did:?}");
}

/// A branch is merged once main has what it had, however that came to be; one with nothing of its own yet
/// has only just been made.
#[test]
fn a_branch_thats_merged_is_asked_about() {
    let repo = repo();
    let merged = |item: &str| {
        repo.run(&["check"])
            .fine()
            .out
            .contains(&format!("{item}-x.md: todo, but its branch"))
    };
    repo.git(&["branch", "T00001-x"]);
    assert!(!merged("T00001"), "there's nothing in it");
    on(&repo, "T00002-x", 1, "Work");
    assert!(!merged("T00002"), "it's under way");
    repo.git(&["merge", "-q", "--no-ff", "--no-edit", "T00002-x"]);
    assert!(merged("T00002") && !merged("T00001"));
    // Never looked at between being made and being merged.
    on(&repo, "T00003-x", 1, "Work");
    repo.git(&["merge", "-q", "--ff-only", "T00003-x"]);
    assert!(merged("T00003"));
    // Brought up to date with main, and no more.
    repo.git(&["branch", "T00004-x", "HEAD~1"]);
    repo.git(&["switch", "-q", "T00004-x"]);
    repo.git(&["merge", "-q", "--ff-only", "main"]);
    repo.git(&["switch", "-q", "main"]);
    assert!(!merged("T00004"));
}

/// As a host does when its merge button squashes: main has the work, and none of the commits.
#[test]
fn a_branch_deleted_where_it_was_pushed_is_merged() {
    let repo = repo();
    let origin = repo.path("origin.git").to_str().unwrap().to_owned();
    repo.git(&["init", "-q", "--bare", "-b", "main", &origin]);
    repo.git(&["remote", "add", "origin", &origin]);
    on(&repo, "T00001-x", 1, "Work");
    repo.git(&["push", "-q", "-u", "origin", "main", "T00001-x"]);
    assert!(!repo.run(&["check"]).fine().out.contains("its branch"));
    repo.git(&["push", "-q", "origin", "--delete", "T00001-x"]);
    let said = repo.run(&["check"]).fine().out;
    assert!(
        said.contains("T00001-x.md: todo, but its branch T00001-x has merged. Done? hark status done T00001"),
        "{said}"
    );
}

/// Part of it was merged, and work went on: it isn't done, and nobody's to be asked for ever.
#[test]
fn merged_work_that_goes_on_isnt_asked_about() {
    let repo = repo();
    let asked = |item: &str| {
        repo.run(&["check"])
            .fine()
            .out
            .contains(&format!("{item}-x.md: todo, but its branch"))
    };
    let merge = |branch: &str| repo.git(&["merge", "-q", "--no-ff", "--no-edit", branch]);
    // An older branch that was left isn't work going on.
    on(&repo, "T00001-left", 9, "Work");
    for n in 1..=3 {
        on(&repo, &format!("T0000{n}-x"), 6, &format!("Work\n\nStarts: T0000{n}"));
        merge(&format!("T0000{n}-x"));
        assert!(asked(&format!("T0000{n}")), "the merge names it, and isn't work on it");
    }
    on(&repo, "T00001-more", 3, "More");
    assert!(!asked("T00001") && asked("T00002"));
    commit(&repo, 2, "Something else\n\nRefs: T00003");
    assert!(!asked("T00003") && asked("T00002"));
    // The rest is merged too, so it may well be done; and it's asked once.
    merge("T00001-more");
    let said = repo.run(&["check"]).fine().out;
    assert!(
        said.contains("T00001-x.md: todo, but its branch T00001-more has merged"),
        "{said}"
    );
    assert_eq!(said.matches("T00001-x.md: todo").count(), 1, "{said}");
    // A new branch with nothing in it yet is more to come.
    commit(&repo, 1, "Unrelated");
    repo.git(&["branch", "T00002-more"]);
    assert!(!asked("T00002"));
}

/// A squash is a commit of its own on main, later than the branch, that may name the item: it's the merge.
#[test]
fn a_squash_isnt_work_going_on() {
    let repo = repo();
    let origin = repo.path("origin.git").to_str().unwrap().to_owned();
    repo.git(&["init", "-q", "--bare", "-b", "main", &origin]);
    repo.git(&["remote", "add", "origin", &origin]);
    on(&repo, "T00001-x", 5, "Work");
    repo.git(&["push", "-q", "-u", "origin", "main", "T00001-x"]);
    repo.git(&["push", "-q", "origin", "--delete", "T00001-x"]);
    let asked = || {
        repo.run(&["check"])
            .fine()
            .out
            .contains("T00001-x.md: todo, but its branch")
    };
    commit(&repo, 4, "Work\n\nRefs: T00001");
    assert!(asked());
    commit(&repo, 3, "More\n\nRefs: T00001");
    assert!(!asked());
}

/// Squashed and never deleted, it still has commits that main hasn't. Once main sets the item back, it says nothing of it
/// until someone goes on there.
#[test]
fn a_squashed_branch_doesnt_begin_what_main_reopened() {
    let repo = repo();
    let is_begun = |item: &str| {
        let said = repo.run(&["next"]).fine().out;
        said.lines().any(|l| l.contains(item) && l.contains("started on"))
    };
    let set = |status: &str, days: i64| {
        repo.run(&["status", status, "T00001"]).fine();
        repo.git(&["add", "-A", ".plan"]);
        commit(&repo, days, &format!("It's {status}"));
    };
    repo.git(&["switch", "-q", "-c", "T00001-x"]);
    set("in-progress", 9);
    repo.git(&["switch", "-q", "main"]);
    on(&repo, "T00002-x", 9, "Work\n\nStarts: T00002");
    assert!(is_begun("T00001") && is_begun("T00002"));
    repo.git(&["merge", "-q", "--squash", "T00001-x"]);
    commit(&repo, 8, "Squashed");
    set("done", 7);
    assert!(!is_begun("T00001"));
    set("todo", 6);
    assert!(!is_begun("T00001") && is_begun("T00002"));
    // The same when it's all read at once.
    std::fs::remove_file(repo.path(".git/hark/set-back.json")).unwrap();
    assert!(!is_begun("T00001") && is_begun("T00002"));
    repo.git(&["switch", "-q", "T00001-x"]);
    commit(&repo, 5, "Go on");
    repo.git(&["switch", "-q", "main"]);
    assert!(is_begun("T00001"));
}

#[test]
fn a_mention_isnt_work_on_it() {
    let repo = repo();
    on(
        &repo,
        "spike",
        1,
        "x\n\nRefs: T00001\nStarts: T00002\nSigned-off-by: T00003",
    );
    assert!(listed(&repo).contains("T00001") && listed(&repo).contains("T00002") && !listed(&repo).contains("T00003"));
    repo.git(&["merge", "-q", "--no-ff", "--no-edit", "spike"]);
    let said = repo.run(&["check"]).fine().out;
    assert!(
        said.contains("T00002-x.md: todo, but its branch spike") && !said.contains("T00001-x.md: todo"),
        "{said}"
    );
}

#[test]
fn a_branch_is_made_named_and_claimed() {
    let repo = repo();
    repo.write(".plan/people.yml", "ana:\nben:\n");
    repo.write(".plan/config.yml", "branches: {pattern: 'wip/{me}/{id}_{slug}'}\n");
    repo.commit("People");
    let head = || {
        String::from_utf8(
            repo.command("git")
                .args(["branch", "--show-current"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_owned()
    };
    let run = |args: &[&str]| -> Did { repo.hark(args).env("HARK_ME", "ana").output().unwrap().into() };
    let held = |n: u32| repo.read(&format!(".plan/tasks/000/T{n:05X}-x.md"));
    run(&["branch", "T1"]).fine();
    assert_eq!(head(), "wip/ana/T00001_x");
    assert!(
        held(1).contains("status: in-progress") && held(1).contains("assignees: [ana]"),
        "{}",
        held(1)
    );
    run(&["branch", "T2", "--no-claim"]).fine();
    assert!(
        head().contains("T00002") && !held(2).contains("in-progress") && !held(2).contains("ana"),
        "{}",
        held(2)
    );
    run(&["branch", "T3", "--from", "main"]).fine();
    let at =
        |name: &str| String::from_utf8(repo.command("git").args(["rev-parse", name]).output().unwrap().stdout).unwrap();
    assert_eq!(at("HEAD"), at("main"));
    // The one that's there is the one to be on.
    let did = run(&["branch", "T1"]);
    assert!(did.code == 0 && head() == "wip/ana/T00001_x", "{did:?}");
}

/// Work begun on another branch isn't there to be begun again, whichever command says so.
#[test]
fn whats_begun_on_a_branch_isnt_called_ready() {
    let repo = repo();
    repo.run(&["people", "add", "ana", "--name", "Ana"]).fine();
    repo.run(&["assign", "ana", "T1"]).fine();
    repo.commit("Ana's");
    repo.git(&["switch", "-q", "-c", "ben/T00001-editor"]);
    repo.commit("Half of it");
    repo.git(&["switch", "-q", "main"]);
    let title = repo.run(&["show", "T1", "--fields", "title"]).fine().out;
    let word = title.split('"').nth(3).unwrap();
    for args in [&["list"][..], &["mine", "ana"], &["show", "T1"], &["search", word]] {
        let did = repo.run(args).fine().out;
        let line = did.lines().find(|l| l.contains("T00001")).unwrap();
        assert!(
            line.contains("started on ben/T00001-editor") && !line.contains("ready"),
            "{args:?}: {did}"
        );
    }
    let did = repo.run(&["list"]).fine().out;
    assert!(
        did.lines().any(|l| l.contains("T00002") && l.contains("ready")),
        "{did}"
    );
    // It's drawn as what's in progress is.
    let drawn = repo.run(&["graph"]).fine().out;
    assert!(
        drawn.contains("class T00001 inprogress") && drawn.contains("class T00002,"),
        "{drawn}"
    );

    // Nor is it to a script, which is told where it was begun.
    let said = repo.run(&["search", word, "--format", "json"]).fine().out;
    let said: serde_json::Value = serde_json::from_str(&said).unwrap();
    let of = |id: &str| {
        said["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id)
            .unwrap()
    };
    assert_eq!(of("T00001")["ready"], false);
    assert_eq!(of("T00001")["started_on"], serde_json::json!(["ben/T00001-editor"]));
    assert_eq!(of("T00002")["ready"], true);
    assert!(of("T00002").get("started_on").is_none());
    let said = repo.run(&["show", "T1", "--format", "json"]).fine().out;
    assert!(said.contains("\"started_on\""), "{said}");
    let said = repo.run(&["next", "--everyone", "--format", "json"]).fine().out;
    assert_eq!(said.matches("\"started_on\"").count(), 1, "{said}");
}

/// Taking up what someone has already leaves it theirs too, and says so.
#[test]
fn whoever_has_the_item_already_is_named() {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", "ana:\n  emails: [ana@example.com]\nben:\n");
    repo.item("T00001", "title: Queue\nkind: task\nstatus: todo\nassignees: [ben]", "");
    repo.commit("Start");
    let did = repo.run(&["branch", "T00001", "--force"]).fine();
    assert!(did.out.contains("assigned to ana with ben and in progress"), "{did:?}");
}
