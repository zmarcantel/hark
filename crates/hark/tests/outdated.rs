//! Hooks that another version of hark left in a clone.

#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{fs, os::unix::fs::PermissionsExt, path::Path};

use common::Repo;

const SAID: &str = "this clone's hooks aren't the ones this version installs: run `hark hooks install` again";

fn plan() -> Repo {
    let repo = Repo::with_git();
    repo.item("T00001", "title: One\nkind: task\nstatus: todo", "");
    repo.commit("Plan");
    repo
}

fn script(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn is_told(repo: &Repo) -> bool {
    let did = repo.run(&["check"]).fine();
    format!("{}{}", did.out, did.err).contains(SAID)
}

/// Change a file under .git/, which has to hold what's changed.
fn change(repo: &Repo, file: &str, from: &str, to: &str) {
    let path = repo.path(".git").join(file);
    let had = fs::read_to_string(&path).unwrap();
    assert!(had.contains(from), "{had}");
    fs::write(&path, had.replace(from, to)).unwrap();
}

#[test]
fn hooks_of_another_version_are_told_of_until_theyre_installed_again() {
    let repo = plan();
    assert!(!is_told(&repo), "there are none");
    repo.run(&["hooks", "install"]).fine();
    assert!(!is_told(&repo), "they're new");
    let breaks: [&dyn Fn(); 5] = [
        // As one that was changed since.
        &|| {
            change(
                &repo,
                "hooks/post-commit",
                "hooks post-commit",
                "hooks post-commit --old",
            )
        },
        // And one that there wasn't then.
        &|| fs::remove_file(repo.path(".git/hooks/pre-push")).unwrap(),
        &|| change(&repo, "info/attributes", "/.plan/teams.yml merge=hark\n", ""),
        &|| drop(repo.git(&["config", "merge.hark.driver", "hark hooks merge-item %O %A %B"])),
        &|| drop(repo.git(&["config", "--unset", "merge.hark.driver"])),
    ];
    for (n, make_old) in breaks.iter().enumerate() {
        make_old();
        assert!(is_told(&repo), "{n}");
        repo.run(&["hooks", "install"]).fine();
        assert!(!is_told(&repo), "{n}");
    }
    repo.run(&["hooks", "uninstall"]).fine();
    assert!(!is_told(&repo), "they were taken out");
}

/// Which copy of hark wrote them, or which version where they came out the same, is no reason.
#[test]
fn only_what_they_do_counts() {
    let repo = plan();
    repo.run(&["hooks", "install"]).fine();
    let version = concat!("# hark ", env!("CARGO_PKG_VERSION"), "\n");
    for hook in ["commit-msg", "post-commit", "pre-push"] {
        let path = repo.path(".git/hooks").join(hook);
        let had = fs::read_to_string(&path).unwrap();
        let lines = had.lines().map(|l| match l.strip_prefix("hark_bin=/") {
            Some(_) => "hark_bin='/another place/hark'\n".to_owned(),
            None => format!("{l}\n"),
        });
        let elsewhere: String = lines.collect();
        assert_ne!(elsewhere, had);
        // Those before 0.7.0 don't say which.
        fs::write(&path, elsewhere.replace(version, "")).unwrap();
    }
    assert!(!is_told(&repo));
    // A later one's aren't to be put back to this one's.
    change(
        &repo,
        "hooks/post-commit",
        "hooks post-commit",
        "hooks post-commit --new",
    );
    assert!(is_told(&repo));
    change(&repo, "hooks/commit-msg", "hark_theirs=", "# hark 99.0.0\nhark_theirs=");
    assert!(!is_told(&repo));
}

#[test]
fn ones_own_hooks_around_them_dont_count() {
    let repo = plan();
    let hooks = repo.path(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    for hook in ["commit-msg", "post-commit"] {
        script(&hooks.join(hook), "#!/bin/sh\necho mine >&2\n");
    }
    // One that hark's part can't go in, and that install leaves out.
    script(&hooks.join("pre-push"), "#!/usr/bin/env python3\n");
    assert!(!is_told(&repo));
    repo.run(&["hooks", "install"]);
    assert!(!is_told(&repo));
    change(&repo, "hooks/commit-msg", "echo mine", "echo still mine");
    assert!(!is_told(&repo));
}

#[test]
fn they_are_found_from_a_worktree_and_where_git_is_told_they_are() {
    let repo = plan();
    repo.run(&["hooks", "install"]).fine();
    let there = tempfile::tempdir().unwrap();
    let tree = there.path().join("tree");
    repo.git(&["worktree", "add", "-q", &tree.to_string_lossy()]);
    let is_told_there = || {
        let did: common::Did = repo.hark(&["check"]).current_dir(&tree).output().unwrap().into();
        let did = did.fine();
        format!("{}{}", did.out, did.err).contains(SAID)
    };
    assert!(!is_told_there());
    change(&repo, "hooks/post-merge", "hooks post-merge", "hooks post-merge --old");
    assert!(is_told_there());

    let repo = plan();
    repo.git(&["config", "core.hooksPath", ".git/mine"]);
    repo.run(&["hooks", "install"]).fine();
    assert!(!is_told(&repo));
    change(&repo, "mine/post-merge", "hooks post-merge", "hooks post-merge --old");
    assert!(is_told(&repo));
}

#[test]
fn a_commit_that_changes_the_plan_says_so_too() {
    let repo = plan();
    repo.item("T00002", "title: Two\nkind: task\nstatus: todo", "");
    repo.commit("Another");
    repo.run(&["hooks", "install"]).fine();
    let commit = |message: &str| {
        let did = repo.git(&["commit", "-q", "--allow-empty", "-m", message]);
        did.err.matches("hark hooks install").count()
    };
    assert_eq!(commit("x\n\nStarts: T00001"), 0);
    change(&repo, "hooks/pre-push", "hooks pre-push", "hooks pre-push --old");
    assert_eq!(commit("x\n\nFixes: T00001"), 1);
    assert_eq!(commit("x\n\nRefs: T00001"), 0, "nothing of the plan changed");
    // As before 0.6.1: after one's own, which then runs twice, and that's said instead.
    repo.run(&["hooks", "install"]).fine();
    let path = repo.path(".git/hooks/post-commit");
    let hook = fs::read_to_string(&path).unwrap();
    let old = hook.replace("#!/bin/sh\n", "#!/bin/sh\necho mine >&2\n");
    let old = old.replace("HARK_HOOK_FIRST=${hark_said%% *} ", "");
    assert_ne!(hook, old);
    fs::write(&path, old).unwrap();
    assert_eq!(commit("x\n\nFixes: T00002"), 1);
}
