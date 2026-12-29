//! The git hooks: how they're installed, found and started, and what each does.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

use common::{Did, Repo};

fn repo() -> Repo {
    let repo = Repo::with_git();
    (1..=3).for_each(|n| drop(repo.task(&format!("T{n:05X}"))));
    repo.commit("The plan");
    repo
}

#[test]
fn a_fix_in_a_commit_finishes_the_item_in_it() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.write("a.txt", "a\n");
    let said = repo.commit("Work\n\nFixes: T00002").err;
    assert!(said.contains("hark: T00002 done; added to this commit"), "{said}");
    assert!(repo.git(&["show", "--stat", "--format="]).out.contains("T00002-x.md"));
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
    // Again replaces its part, and taking it out leaves nothing.
    repo.run(&["hooks", "install"]).fine();
    assert_eq!(repo.read(".git/hooks/commit-msg").matches("# >>> hark >>>").count(), 1);
    repo.run(&["hooks", "uninstall"]).fine();
    assert!(!repo.path(".git/hooks/commit-msg").exists());
}

/// A branch to merge, with nothing of the plan in it, and a change on main that it can conflict with.
fn to_merge(repo: &Repo, name: &str, place: &str) {
    repo.git(&["switch", "-q", "-c", name]).fine();
    repo.write(place, name);
    repo.commit("Work").fine();
    repo.git(&["switch", "-q", "main"]).fine();
}

/// However the merge is made, what its own message asks for is done in it.
#[test]
fn a_trailer_in_a_merges_own_message_acts() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    let message = "Merge side\n\nFixes: t2\nRefs: T00001";
    let is_done = |how: &str, err: &str| {
        assert!(err.contains("T00002 done; added to this commit"), "{how}: {err}");
        assert!(
            repo.git(&["show", "HEAD:.plan/tasks/000/T00002-x.md"])
                .out
                .contains("status: done"),
            "{how}"
        );
        assert_eq!(repo.git(&["status", "--porcelain"]).out, "", "{how}");
        // A short id is written in full here too.
        assert!(
            repo.git(&["log", "-1", "--format=%B"]).out.contains("Fixes: T00002"),
            "{how}"
        );
        let parents = repo.git(&["log", "-1", "--format=%P"]).out.split_whitespace().count();
        repo.run(&["check", "--commits", "HEAD^1"]).fine();
        repo.run(&["status", "todo", "T00002"]).fine();
        repo.commit("Again").fine();
        parents
    };

    to_merge(&repo, "plain", "a.txt");
    let did = repo.git(&["merge", "--no-ff", "plain", "-m", message]);
    assert_eq!(is_done("plain", &did.err), 2);

    to_merge(&repo, "stopped", "b.txt");
    repo.git(&["merge", "-q", "--no-ff", "--no-commit", "stopped"]).fine();
    let did = repo.git(&["commit", "-q", "-m", message]);
    assert_eq!(is_done("--no-commit", &did.err), 2);

    to_merge(&repo, "conflict", "c.txt");
    repo.write("c.txt", "ours");
    repo.commit("Ours").fine();
    let merge: Did = repo
        .command("git")
        .args(["merge", "-q", "conflict"])
        .output()
        .unwrap()
        .into();
    assert_eq!(merge.code, 1, "{merge:?}");
    repo.write("c.txt", "both");
    repo.git(&["add", "-A"]).fine();
    let did = repo.git(&["commit", "-q", "-m", message]);
    assert_eq!(is_done("conflict", &did.err), 2);

    to_merge(&repo, "one", "d.txt");
    to_merge(&repo, "two", "e.txt");
    repo.write("f.txt", "ours");
    repo.commit("Ours").fine();
    let did = repo.git(&["merge", "-q", "one", "two", "-m", message]);
    assert_eq!(is_done("several", &did.err), 3);
}

/// Ids are settled in the merge first, and what the message names is what's then done.
#[test]
fn a_merges_message_acts_once_its_ids_are_settled() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.git(&["switch", "-q", "-c", "side"]).fine();
    repo.made("T00004", "Theirs", "");
    repo.commit("Theirs").fine();
    repo.git(&["switch", "-q", "main"]).fine();
    repo.made("T00004", "Ours", "");
    repo.commit("Ours").fine();
    let did = repo
        .git(&["merge", "-q", "side", "-m", "Merge\n\nFixes: T00002"])
        .fine();
    assert!(did.err.contains("T00005") && did.err.contains("T00002 done"), "{did:?}");
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
    repo.run(&["check"]).fine();
}

/// A merge can't be stopped by what its message asks for: it's kept, and what wasn't done is told of.
#[test]
fn a_merge_whose_message_cant_be_followed_is_kept() {
    let repo = repo();
    repo.run(&["require", "T00002", "--on", "T00003"]).fine();
    repo.commit("Wait").fine();
    repo.run(&["hooks", "install"]).fine();
    to_merge(&repo, "side", "a.txt");
    let did = repo.git(&["merge", "-q", "--no-ff", "side", "-m", "Merge\n\nFixes: T00002"]);
    assert!(
        did.err
            .contains("the merge stands, without what its own message asks for")
            && did.err.contains("T00003")
            && did.err.contains("T00002 is still todo: hark status done T00002"),
        "{did:?}"
    );
    assert_eq!(
        repo.git(&["log", "-1", "--format=%P"]).out.split_whitespace().count(),
        2
    );
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
}

/// One that was made elsewhere, where no hooks ran, stays the commit that it is there.
#[test]
fn a_merge_made_elsewhere_isnt_made_again() {
    let repo = repo();
    repo.git(&["branch", "whole"]).fine();
    to_merge(&repo, "side", "a.txt");
    repo.git(&["switch", "-q", "whole"]).fine();
    repo.git(&["merge", "-q", "--no-ff", "side", "-m", "Merge\n\nFixes: T00002"])
        .fine();
    let merge = head(&repo);
    repo.run(&["hooks", "install"]).fine();
    repo.git(&["switch", "-q", "main"]).fine();
    let did = repo.git(&["merge", "whole"]).fine();
    assert_eq!(head(&repo), merge);
    assert!(
        did.err.contains("made elsewhere") && did.err.contains("hark status done T00002"),
        "{did:?}"
    );
}

/// A package manager's link on PATH lasts through an upgrade; the version it leads to now doesn't.
#[test]
fn hooks_keep_the_path_that_lasts() {
    let repo = repo();
    fs::create_dir_all(repo.path("bin")).unwrap();
    symlink(env!("CARGO_BIN_EXE_hark"), repo.path("bin/hark")).unwrap();
    let path = format!("{}:/usr/bin:/bin", repo.path("bin").display());
    let did: Did = repo
        .hark(&["hooks", "install"])
        .env("PATH", &path)
        .output()
        .unwrap()
        .into();
    did.fine();
    let hook = repo.read(".git/hooks/commit-msg");
    assert!(
        hook.contains("/bin/hark") && !hook.contains(env!("CARGO_BIN_EXE_hark")),
        "{hook}"
    );

    // Another program of the same name there is never what's kept.
    fs::remove_file(repo.path("bin/hark")).unwrap();
    repo.write("bin/hark", "#!/bin/sh\necho stranger\n");
    fs::set_permissions(repo.path("bin/hark"), fs::Permissions::from_mode(0o755)).unwrap();
    let did: Did = repo
        .hark(&["hooks", "install"])
        .env("PATH", &path)
        .output()
        .unwrap()
        .into();
    did.fine();
    assert!(repo.read(".git/hooks/commit-msg").contains(env!("CARGO_BIN_EXE_hark")));
}

/// With the program it was installed with gone, as after an upgrade, a hook looks on PATH, where `.` would
/// find a clone's own.
#[test]
fn hooks_find_no_program_of_the_repositorys() {
    let repo = repo();
    let program = |place: &str, text: &str| {
        repo.write(place, &format!("#!/bin/sh\n{text}\n"));
        fs::set_permissions(repo.path(place), fs::Permissions::from_mode(0o755)).unwrap();
    };
    repo.run(&["hooks", "install"]).fine();
    let hook = repo.read(".git/hooks/post-merge");
    let installed = hook.lines().find(|l| l.starts_with("hark_bin=")).unwrap();
    let hook = format!(
        "{}\necho \"found $hark_bin\"\n",
        hook.replace(installed, "hark_bin=/gone/hark")
    );
    repo.write("hook", &hook);
    program("hark", "touch ran");
    // Written once: the hook starts it in the background too, and Linux won't write a program that's running.
    program("my tools/hark", "touch found");
    let tools = repo.path("my tools");
    for shell in ["sh", "bash", "dash", "zsh", "ksh"] {
        let Some(shell) = ["/bin", "/usr/bin"]
            .iter()
            .map(|d| Path::new(d).join(shell))
            .find(|p| p.exists())
        else {
            continue;
        };
        for path in [".:/usr/bin:/bin", ":/usr/bin:/bin", "/usr/bin:/bin:.", "/usr/bin:/bin:"] {
            let start = |path: &str| -> Did {
                let mut hook = repo.command(shell.to_str().unwrap());
                hook.args(["-eu", "hook", "0"])
                    .env("PATH", path)
                    .output()
                    .unwrap()
                    .into()
            };
            let did = start(path).fine();
            assert!(
                did.out.contains("found true") && did.err.contains("do nothing"),
                "{shell:?} {path}: {did:?}"
            );
            let did = start(&format!("{path}:{}", tools.display())).fine();
            assert!(
                did.out.contains(&format!("found {}/hark", tools.display())),
                "{shell:?} {path}: {did:?}"
            );
            assert!(
                repo.path("found").exists() && !repo.path("ran").exists(),
                "{shell:?} {path}"
            );
            fs::remove_file(repo.path("found")).unwrap();
        }
    }
}

/// Nor does it run a tool of the repository's, such as a `grep`, for someone with `.` in their PATH. What
/// comes after hark's part in a hook has that PATH again.
#[test]
fn hooks_run_no_tool_of_the_repositorys() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    for tool in ["grep", "sed", "mktemp", "cat", "rm", "nohup", "git"] {
        repo.write(
            tool,
            &format!("#!/bin/sh\ntouch ran-{tool}\nexec /usr/bin/env PATH=/usr/bin:/bin {tool} \"$@\"\n"),
        );
        fs::set_permissions(repo.path(tool), fs::Permissions::from_mode(0o755)).unwrap();
    }
    repo.write("message", "Work\n\nFixes: T00002\n");
    for hook in [
        "prepare-commit-msg",
        "commit-msg",
        "post-commit",
        "post-merge",
        "post-rewrite",
        "post-checkout",
    ] {
        let text = repo.read(&format!(".git/hooks/{hook}"));
        repo.write("hook", &(text + "\necho \"PATH is $PATH\"\n"));
        for path in [".:/usr/bin:/bin", ":/usr/bin:/bin"] {
            let mut run = repo.command("/bin/sh");
            let did: Did = run
                .args(["-eu", "hook", "message", "", ""])
                .env("PATH", path)
                .stdin(Stdio::null())
                .output()
                .unwrap()
                .into();
            let did = did.fine();
            assert!(did.out.contains(&format!("PATH is {path}\n")), "{hook}: {did:?}");
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(300)); // for what they start in the background
    let ran: Vec<_> = fs::read_dir(repo.path("."))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert!(!ran.iter().any(|n| n.to_string_lossy().starts_with("ran-")), "{ran:?}");
}

#[test]
fn a_checkout_brings_the_store_up_to_date_in_the_background() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    let did: Did = repo
        .command("git")
        .args(["checkout", "-q", "-b", "elsewhere"])
        .env("HARK_STORE_FROM", "1")
        .output()
        .unwrap()
        .into();
    did.fine();
    let until = Instant::now() + Duration::from_secs(20);
    let there = || {
        fs::read_dir(repo.path(".git/hark")).is_ok_and(|d| {
            d.flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("plan-"))
        })
    };
    while !there() {
        assert!(Instant::now() < until, "no store was made");
        thread::sleep(Duration::from_millis(50));
    }
}

/// Work on a branch that makes an item, and another that speaks of it, while main makes one of the same id.
fn colliding() -> Repo {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.git(&["switch", "-q", "-c", "mine"]);
    repo.write("work.txt", "1\n");
    repo.commit("Begin");
    repo
}

fn collide(repo: &Repo) -> Did {
    repo.made("T00004", "Mine", "");
    let place = repo.made("T00005", "Other", "");
    repo.write(
        &place,
        &(repo.read(&place) + "\nAfter T00004, [that one](T00004-mine.md).\n"),
    );
    repo.commit("Make two\n\nRefs: T00004");
    repo.git(&["switch", "-q", "main"]);
    repo.made("T00004", "Theirs", "");
    repo.commit("Make one");
    repo.git(&["switch", "-q", "mine"]);
    repo.git(&["rebase", "-q", "main"])
}

/// The branch's item gives way, and all that speaks of it follows: here, in the commits themselves, since
/// nobody else has them.
#[test]
fn a_rebase_onto_a_taken_id_renumbers_the_commits() {
    let repo = colliding();
    let did = collide(&repo);
    assert!(did.err.contains("renumbered T00004-mine.md → T00006"), "{did:?}");
    assert!(did.err.contains("rewrote 2 rebased commits"), "{did:?}");
    assert!(repo.read(".plan/tasks/000/T00006-mine.md").contains("id: T00006"));
    assert!(
        repo.read(".plan/tasks/000/T00005-other.md")
            .contains("After T00006, [that one](T00006-mine.md).")
    );
    assert!(repo.read(".plan/tasks/000/T00004-theirs.md").contains("id: T00004"));
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
    assert!(repo.git(&["log", "-1", "--format=%B"]).out.contains("Refs: T00006"));
    assert!(
        !repo.git(&["show", "--format=", "HEAD"]).out.contains("T00004-mine"),
        "as if it had been T00006 from the start"
    );
    repo.run(&["check"]).fine();
}

/// What was rewritten is the branch as it was, commit for commit: the commits that don't change are the
/// rebase's own, and the hint undoes it.
#[test]
fn a_rewritten_rebase_keeps_each_commit_and_can_be_undone() {
    let repo = colliding();
    let did = collide(&repo);
    let undo = did.err.split("git reset --keep ").nth(1).unwrap().trim().to_owned();
    assert_eq!(
        repo.git(&["log", "--format=%s", "main~.."]).out,
        "Make two\nBegin\nMake one\n"
    );
    assert_eq!(
        repo.git(&["log", "-1", "--format=%B"]).out,
        "Make two\n\nRefs: T00006\n\n"
    );
    assert_eq!(
        repo.git(&["rev-parse", "HEAD~"]).out,
        repo.git(&["rev-parse", &format!("{undo}~")]).out,
        "Begin is as the rebase made it"
    );
    repo.git(&["reset", "-q", "--keep", &undo]);
    assert!(
        repo.path(".plan/tasks/000/T00004-mine.md").exists() && !repo.path(".plan/tasks/000/T00006-mine.md").exists()
    );
    assert_eq!(
        repo.git(&["log", "--format=%s", "main~.."]).out,
        "Make two\nBegin\nMake one\n"
    );
}

/// Many moves are told as runs of ids.
#[test]
fn many_ids_taken_at_once_are_told_as_runs() {
    let repo = colliding();
    [4, 5, 6, 8]
        .iter()
        .for_each(|n| drop(repo.made(&format!("T{n:05X}"), &format!("Mine {n}"), "")));
    repo.commit("Mine");
    repo.git(&["switch", "-q", "main"]);
    (4..9).for_each(|n| drop(repo.made(&format!("T{n:05X}"), &format!("Theirs {n}"), "")));
    repo.commit("Theirs");
    repo.git(&["switch", "-q", "mine"]);
    let did = repo.git(&["rebase", "-q", "main"]);
    assert!(
        did.err
            .contains("renumbered 4 items: T00004–T00006 → T00009–T0000B, T00008 → T0000C and rewrote"),
        "{did:?}"
    );
    repo.run(&["check"]).fine();
}

/// A rebase that keeps a merge isn't rewritten, which would lose it: what's renumbered is staged instead.
#[test]
fn a_rebase_that_keeps_a_merge_is_staged() {
    let repo = colliding();
    repo.git(&["switch", "-q", "-c", "side"]);
    repo.write("side.txt", "1\n");
    repo.commit("Side");
    repo.git(&["switch", "-q", "mine"]);
    repo.made("T00004", "Mine", "");
    repo.commit("Make mine");
    repo.git(&["merge", "-q", "--no-ff", "--no-edit", "side"]);
    repo.git(&["switch", "-q", "main"]);
    repo.made("T00004", "Theirs", "");
    repo.commit("Make one");
    repo.git(&["switch", "-q", "mine"]);
    let did = repo.git(&["rebase", "-q", "--rebase-merges", "main"]);
    assert!(
        did.err
            .contains("left alone, since the rebased commits include a merge"),
        "{did:?}"
    );
    assert!(did.err.contains("staged, not committed"), "{did:?}");
    assert_eq!(
        repo.git(&["status", "--short"]).out,
        "R  .plan/tasks/000/T00004-mine.md -> .plan/tasks/000/T00005-mine.md\n"
    );
    assert_eq!(repo.git(&["rev-list", "--merges", "main.."]).out.lines().count(), 1);
}

/// In a sandbox `mktemp` can't make a file where it would, and on a Mac it doesn't heed TMPDIR. Nothing was settled
/// or refused then, and nobody was told.
#[test]
fn a_rebase_and_a_push_need_no_temporary_directory() {
    for with in [
        "case \"$1\" in */.git/*|.git/*) exec /usr/bin/mktemp \"$@\" ;; *) exit 1 ;; esac",
        "exit 1",
    ] {
        let repo = colliding();
        repo.write("bin/mktemp", &format!("#!/bin/sh\n{with}\n"));
        fs::set_permissions(repo.path("bin/mktemp"), fs::Permissions::from_mode(0o755)).unwrap();
        let path = format!("{}:{}", repo.path("bin").display(), std::env::var("PATH").unwrap());
        // What a hook of someone's own after ours reads.
        for hook in ["post-rewrite", "pre-push"] {
            let place = format!(".git/hooks/{hook}");
            repo.write(&place, &(repo.read(&place) + &format!("cat > {hook}.txt\n")));
        }
        repo.write(".gitignore", "gitconfig\nbin\n*.txt\nfar.git\n");
        repo.git(&["init", "-q", "--bare", "far.git"]);
        repo.git(&["remote", "add", "origin", "far.git"]);
        repo.made("T00004", "Mine", "");
        repo.commit("Make one");
        repo.git(&["switch", "-q", "main"]);
        repo.made("T00004", "Theirs", "");
        repo.commit("Make another");
        repo.git(&["switch", "-q", "mine"]);
        let git = |args: &[&str]| -> Did {
            repo.command("git")
                .args(args)
                .env("PATH", &path)
                .output()
                .unwrap()
                .into()
        };
        let did = git(&["rebase", "-q", "main"]);
        assert!(
            did.err.contains("renumbered T00004-mine.md → T00005"),
            "{with}: {did:?}"
        );
        let kept = with != "exit 1";
        assert_eq!(repo.read("post-rewrite.txt").is_empty(), !kept);
        repo.made("T00005", "Again", "");
        repo.command("git").args(["add", "-A"]).output().unwrap();
        repo.command("git")
            .args(["commit", "-qnm", "Two of one id"])
            .output()
            .unwrap();
        let did = git(&["push", "-q", "origin", "mine"]);
        assert!(did.code != 0 && did.err.contains("T00005"), "{with}: {did:?}");
        assert!(
            !fs::read_dir(repo.path(".git"))
                .unwrap()
                .any(|e| { e.unwrap().file_name().to_string_lossy().starts_with("hark-input") })
        );
    }
}

/// The commits that were pushed are replaced by the rebase itself, so leaving the new ones wrong helps nobody.
#[test]
fn a_rebase_of_a_pushed_branch_is_rewritten_too() {
    let repo = colliding();
    repo.git(&["init", "-q", "--bare", "far.git"]);
    repo.git(&["remote", "add", "origin", "far.git"]);
    repo.git(&["push", "-q", "origin", "main", "mine"]);
    let did = collide(&repo);
    assert!(did.err.contains("rewrote 2 rebased commits"), "{did:?}");
    assert_eq!(repo.git(&["status", "--porcelain", "--untracked-files=no"]).out, "");
    assert!(repo.git(&["log", "-1", "--format=%B"]).out.contains("Refs: T00006"));
    repo.run(&["check"]).fine();
}

/// What else is staged stays staged when a commit of one file finishes an item.
#[test]
fn a_commit_of_one_file_takes_nothing_else() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.write("a.txt", "1\n");
    repo.write("b.txt", "1\n");
    repo.git(&["add", "a.txt", "b.txt"]);
    repo.git(&["commit", "-q", "-m", "Work\n\nFixes: T00002", "a.txt"]);
    let shown = repo.git(&["show", "--name-only", "--format="]).out;
    assert!(
        shown.contains("a.txt") && shown.contains("T00002-x.md") && !shown.contains("b.txt"),
        "{shown}"
    );
    assert_eq!(repo.git(&["diff", "--cached", "--name-only"]).out, "b.txt\n");
}

#[test]
fn reverting_what_finished_an_item_reopens_it() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.write("a.txt", "1\n");
    repo.commit("Work\n\nFixes: T00002");
    let status = || repo.run(&["show", "T00002"]).fine().out;
    assert!(status().contains("done"));
    let did = repo.git(&["revert", "--no-edit", "HEAD"]);
    assert!(
        did.err
            .contains("T00002 is back to todo: this reverts the commit that finished it"),
        "{did:?}"
    );
    assert!(status().contains("todo"));
}

/// An amend that takes `Fixes:` out puts the item back as it was before, in the commit too.
#[test]
fn amending_away_what_finished_an_item_reopens_it() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.run(&["status", "in-progress", "T00002"]).fine();
    repo.commit("Begin");
    repo.write("a.txt", "1\n");
    repo.commit("Work\n\nFixes: T00002");
    assert!(repo.run(&["show", "T00002"]).fine().out.contains("task, done"));
    let did = repo.git(&["commit", "-q", "--amend", "-m", "Work, not done"]);
    assert!(
        did.err
            .contains("T00002 is back to in-progress: the commit no longer says otherwise"),
        "{did:?}"
    );
    assert!(repo.run(&["show", "T00002"]).fine().out.contains("task, in-progress"));
    assert_eq!(repo.git(&["show", "--name-only", "--format=", "HEAD"]).out, "a.txt\n");
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
}

/// A revert of a commit that said an item was finished reopens it even where another commit finished it.
#[test]
fn reverting_finishes_made_elsewhere_reopens_too() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.write("a.txt", "1\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qn", "-m", "Work\n\nFixes: T00002"]);
    repo.run(&["status", "done", "T00002"]).fine();
    repo.commit("Done by hand");
    let did = repo.git(&["revert", "--no-edit", "HEAD~"]);
    assert!(
        did.err
            .contains("T00002 is back to todo: this reverts the commit that finished it"),
        "{did:?}"
    );
    assert!(
        repo.git(&["show", "HEAD", "--", ".plan"])
            .out
            .contains("-status: done\n-finished:")
    );
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
}

/// `Starts:` takes an item out of todo, and never back from done.
#[test]
fn starting_what_is_finished_changes_nothing() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.run(&["status", "done", "T00002"]).fine();
    repo.commit("More\n\nStarts: T00002, T00003");
    assert!(repo.read(".plan/tasks/000/T00002-x.md").contains("status: done"));
    assert!(repo.read(".plan/tasks/000/T00003-x.md").contains("status: in-progress"));
}

/// What a message written in the editor starts with.
#[test]
fn the_editor_is_offered_the_branchs_item() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.git(&["switch", "-q", "-c", "T00002-retry"]);
    let offered = || {
        repo.write("message", "\n");
        repo.run(&["hooks", "prepare-commit-msg", "message"]).fine();
        repo.read("message")
    };
    let text = offered();
    let place = |text: &str, line: &str| {
        text.lines()
            .position(|l| l == line)
            .unwrap_or_else(|| panic!("no {line} in {text}"))
    };
    assert!(place(&text, "# Starts: T00002") < place(&text, "# Fixes: T00002"));
    repo.run(&["status", "in-progress", "T00002"]).fine();
    let text = offered();
    assert!(
        place(&text, "# Refs: T00002") < place(&text, "# Fixes: T00002") && !text.contains("# Starts: T"),
        "{text}"
    );
    repo.write(".plan/config.yml", "branches:\n  trailer: false\n");
    assert!(!offered().contains("Suggested"));
}

/// A hook that was there, and ends itself, still runs, and so does hark's part.
#[test]
fn a_hook_that_ends_itself_runs_with_ours() {
    for end in ["exit 0", "exec true"] {
        let repo = repo();
        repo.write(".git/hooks/post-commit", &format!("#!/bin/sh\ntouch theirs\n{end}\n"));
        fs::set_permissions(repo.path(".git/hooks/post-commit"), fs::Permissions::from_mode(0o755)).unwrap();
        repo.run(&["hooks", "install"]).fine();
        repo.write("a.txt", "1\n");
        let did = repo.commit("Work\n\nFixes: T00002");
        assert!(
            did.err.contains("T00002 done") && repo.path("theirs").exists(),
            "{end}: {did:?}"
        );
    }
}

fn hook(repo: &Repo, name: &str, text: &str) {
    let place = format!(".git/hooks/{name}");
    repo.write(&place, text);
    fs::set_permissions(repo.path(&place), fs::Permissions::from_mode(0o755)).unwrap();
}

/// Whatever someone's own hook refuses, it still does, with nothing in it but the command that says so.
#[test]
fn a_hook_that_was_there_still_refuses() {
    let own = "#!/bin/sh\ntouch theirs\n[ ! -e refuse ]\n";
    let tries: [(&str, &[&str]); 4] = [
        ("commit-msg", &["commit", "-q", "--allow-empty", "-m", "x"]),
        ("prepare-commit-msg", &["commit", "-q", "--allow-empty", "-m", "x"]),
        ("pre-push", &["push", "-q", "there", "HEAD:refs/heads/new"]),
        ("post-checkout", &["checkout", "-q", "HEAD"]),
    ];
    for (name, command) in tries {
        let repo = repo();
        repo.git(&["init", "-q", "--bare", "there.git"]);
        repo.git(&["remote", "add", "there", "there.git"]);
        hook(&repo, name, own);
        let goes = || repo.command("git").args(command).output().unwrap().status.success();
        for installed in [false, true] {
            if installed {
                repo.run(&["hooks", "install"]).fine();
            }
            repo.write("refuse", "");
            assert!(!goes(), "{name} refuses, installed: {installed}");
            fs::remove_file(repo.path("refuse")).unwrap();
            fs::remove_file(repo.path("theirs")).unwrap();
            assert!(goes() && repo.path("theirs").exists(), "{name}, installed: {installed}");
        }
    }
}

/// As the tools that manage hooks write them. Each ends itself in its own way.
#[test]
fn hooks_that_tools_write_run_with_ours() {
    let pre_commit = r#"#!/usr/bin/env bash
# File generated by pre-commit: https://pre-commit.com
INSTALL_PYTHON=./tool
ARGS=(hook-impl --hook-type=commit-msg)
HERE="$(cd "$(dirname "$0")" && pwd)"
ARGS+=(--hook-dir "$HERE" -- "$@")

if [ -x "$INSTALL_PYTHON" ]; then
    exec "$INSTALL_PYTHON" -mpre_commit "${ARGS[@]}"
elif command -v pre-commit > /dev/null; then
    exec pre-commit "${ARGS[@]}"
else
    echo '`pre-commit` not found.' 1>&2
    exit 1
fi
"#;
    let lefthook = r#"#!/bin/sh

if [ "$LEFTHOOK" = "0" ]; then
  exit 0
fi

call_lefthook()
{
  ./tool "$@"
}

call_lefthook run "commit-msg" "$@"
"#;
    let husky = "#!/usr/bin/env sh\n. \"$(dirname \"$0\")/h\"";
    for (whose, text) in [("pre-commit", pre_commit), ("lefthook", lefthook), ("husky", husky)] {
        let repo = repo();
        repo.write(".git/hooks/h", "./tool \"$@\"\nc=$?\nexit $c\n");
        repo.write("tool", "#!/bin/sh\ntouch theirs\n[ ! -e refuse ]\n");
        fs::set_permissions(repo.path("tool"), fs::Permissions::from_mode(0o755)).unwrap();
        hook(&repo, "commit-msg", text);
        hook(&repo, "post-commit", text);
        repo.run(&["hooks", "install"]).fine();
        let commit = |message: &str| {
            let mut git = repo.command("git");
            Did::from(git.args(["commit", "--allow-empty", "-m", message]).output().unwrap())
        };
        // Ours refuses, then theirs does, then neither.
        let did = commit("x\n\nFixes: T00099");
        assert!(did.code == 1 && did.err.contains("T00099"), "{whose}: {did:?}");
        repo.write("refuse", "");
        assert_eq!(commit("x").code, 1, "{whose}");
        fs::remove_file(repo.path("refuse")).unwrap();
        fs::remove_file(repo.path("theirs")).unwrap();
        let did = commit("x\n\nFixes: T00001");
        assert!(
            did.err.contains("T00001 done") && repo.path("theirs").exists(),
            "{whose}: {did:?}"
        );
    }
}

/// Each hook that was there is said to be added to, and kept; one that can't take a part in shell is left as
/// it is, and said to be. Twice is the same as once, and taking ours out leaves the rest.
#[test]
fn hooks_go_in_beside_what_was_there() {
    let repo = Repo::with_git();
    repo.task("T00001");
    let hooks = repo.path("own-hooks");
    repo.git(&["config", "core.hooksPath", "own-hooks"]);
    let did: Did = repo
        .hark(&["hooks", "install"])
        .current_dir(repo.path(".plan/tasks"))
        .output()
        .unwrap()
        .into();
    let did = did.fine();
    assert!(
        did.out.contains("own-hooks/commit-msg: created") && hooks.join("commit-msg").exists(),
        "{did:?}"
    );
    fs::remove_dir_all(&hooks).unwrap();
    fs::create_dir(&hooks).unwrap();
    let hook = |name: &str, text: &str, mode: u32| {
        fs::write(hooks.join(name), text).unwrap();
        fs::set_permissions(hooks.join(name), fs::Permissions::from_mode(mode)).unwrap();
    };
    hook("post-commit", "#!/bin/sh\necho theirs >> ran.txt\n", 0o755);
    hook("post-checkout", "#!/bin/sh\nexit 1\n", 0o644);
    hook("commit-msg", "#!/usr/bin/env python3\nprint()\n", 0o755);
    symlink("/dev/null", hooks.join("post-merge")).unwrap();
    hook("pre-push", "#!/bin/sh\nexit 0\n", 0o755);
    repo.git(&["add", "own-hooks/pre-push"]);
    repo.git(&["commit", "-qnm", "Share a hook"]);
    let mut once = String::new();
    for round in 0..2 {
        let said = repo.run(&["hooks", "install"]).refused().out;
        let text = fs::read_to_string(hooks.join("post-commit")).unwrap();
        assert!(round == 0 || text == once, "twice is once:\n{once}\n{text}");
        once = text;
        let again = |first: &'static str| if round == 0 { first } else { "updated" };
        for (name, how) in [
            ("post-commit", again("added to what was there")),
            (
                "post-checkout",
                "NOT installed: there's a hook there that's turned off (not executable)",
            ),
            (
                "commit-msg",
                "NOT installed: it isn't a shell script; have it run: hark hooks commit-msg",
            ),
            ("post-merge", "NOT installed: it's a link to /dev/null"),
            (
                "pre-push",
                "NOT installed: the repository tracks it, so it's everyone's; to share it, have it run: hark hooks pre-push",
            ),
            ("post-rewrite", again("created")),
        ] {
            assert!(said.contains(&format!("own-hooks/{name}: {how}")), "{name}: {said}");
        }
    }
    let text = once;
    assert!(
        text.starts_with("#!/bin/sh\n# >>> hark >>>") && text.ends_with("echo theirs >> ran.txt\n"),
        "theirs runs last: {text}"
    );
    assert_eq!(
        fs::read_to_string(hooks.join("commit-msg")).unwrap(),
        "#!/usr/bin/env python3\nprint()\n"
    );
    fs::remove_file(repo.path("ran.txt")).unwrap();
    repo.write("a.txt", "1\n");
    let did = repo.commit("Work\n\nFixes: T00001");
    assert!(
        did.err.contains("T00001 done") && repo.read("ran.txt") == "theirs\n",
        "{did:?}"
    );
    repo.run(&["hooks", "uninstall"]).fine();
    assert_eq!(
        fs::read_to_string(hooks.join("post-commit")).unwrap(),
        "#!/bin/sh\necho theirs >> ran.txt\n"
    );
    assert!(!hooks.join("post-rewrite").exists());
}

#[test]
fn hooks_for_a_plan_below_the_top_are_refused() {
    let repo = Repo::with_git();
    fs::create_dir_all(repo.path("part/.plan/tasks")).unwrap();
    fs::remove_dir_all(repo.plan()).unwrap();
    let did: Did = repo
        .hark(&["hooks", "install"])
        .current_dir(repo.path("part"))
        .output()
        .unwrap()
        .into();
    did.refused();
    assert!(!repo.path(".git/hooks/commit-msg").exists());
}

/// A message in another encoding says the same after the commit is written again.
#[test]
fn a_renumbered_commit_keeps_its_words() {
    for declared in [true, false] {
        let repo = colliding();
        let message = repo.path("message");
        fs::write(&message, b"caf\xe9 au lait\n\nRefs: T00004\n").unwrap();
        if declared {
            repo.git(&["config", "i18n.commitEncoding", "ISO-8859-1"]);
        }
        repo.git(&[
            "commit",
            "-q",
            "--amend",
            "--no-verify",
            "-F",
            message.to_str().unwrap(),
        ]);
        let renumbered = collide(&repo);
        let raw = repo
            .command("git")
            .args(["cat-file", "commit", "HEAD~"])
            .output()
            .unwrap()
            .stdout;
        let has = |part: &[u8]| raw.windows(part.len()).any(|w| w == part);
        assert!(has(b"Refs: T00006"), "{renumbered:?}");
        assert!(!has("\u{FFFD}".as_bytes()), "{}", String::from_utf8_lossy(&raw));
        let kept = has("café au lait".as_bytes()) && !has(b"encoding ");
        assert!(kept, "{}", String::from_utf8_lossy(&raw));
    }
}

/// Three branches that each made the same two ids, the second item under the first, merged at once: each
/// second stays under its own first.
#[test]
fn several_items_with_one_id_each_keep_their_own() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    for name in ["a", "b", "c"] {
        repo.git(&["switch", "-q", "-c", name, "main"]);
        repo.made("T00004", &format!("Goal {name}"), "kind: milestone\n");
        repo.made("T00005", &format!("Part {name}"), "parent: T00004\n");
        repo.commit(name);
    }
    repo.git(&["switch", "-q", "main"]);
    let said = repo.git(&["merge", "-q", "a", "b", "c", "-m", "All"]).err;
    assert!(!said.contains("could mean"), "{said}");
    repo.run(&["check"]).fine();
    let items = fs::read_dir(repo.path(".plan/tasks/000"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap());
    let items: Vec<String> = items.collect();
    for name in ["a", "b", "c"] {
        let id = |slug: &str| {
            items
                .iter()
                .find(|i| i.ends_with(&format!("-{slug}-{name}.md")))
                .unwrap()
                .split('-')
                .next()
                .unwrap()
                .to_owned()
        };
        let part = repo.read(&format!(".plan/tasks/000/{}-part-{name}.md", id("part")));
        assert!(part.contains(&format!("parent: {}\n", id("goal"))), "{name}: {part}");
        assert!(part.contains(&format!("# {}: Part {name}", id("part"))), "{part}");
    }
}

/// Renumbered by hand, with nothing to say who wrote what: an item's own id is still its own.
#[test]
fn an_items_own_id_is_never_in_doubt() {
    let repo = repo();
    for name in ["a", "b", "c"] {
        let text = format!("---\nid: T00004\ntitle: {name}\nkind: task\nstatus: todo\n---\n\n# T00004: {name}\n");
        repo.write(&format!(".plan/tasks/000/T00004-{name}.md"), &text);
    }
    let said = repo.run(&["renumber", "T00004-b.md", "T00004-c.md"]).fine();
    assert!(!format!("{}{}", said.out, said.err).contains("could mean"), "{said:?}");
    for (place, id) in [("T00004-a", "T00004"), ("T00005-b", "T00005"), ("T00006-c", "T00006")] {
        let file = repo.read(&format!(".plan/tasks/000/{place}.md"));
        assert!(
            file.contains(&format!("id: {id}\n")) && file.contains(&format!("# {id}: ")),
            "{file}"
        );
    }
    repo.run(&["check"]).fine();
}

/// A copy of an item in the wrong bucket is taken away: the item is still there for the commit.
#[test]
fn taking_away_a_misplaced_copy_keeps_the_item() {
    let repo = repo();
    let text = repo.read(".plan/tasks/000/T00002-x.md");
    repo.write(".plan/tasks/0AA/T00002-x.md", &text);
    repo.commit("A copy");
    repo.run(&["hooks", "install"]).fine();
    repo.git(&["rm", "-q", "--cached", ".plan/tasks/0AA/T00002-x.md"]); // it stays on disk
    let said = repo.git(&["commit", "-q", "-m", "Tidy\n\nFixes: T00002"]).err;
    assert!(said.contains("T00002 done"), "{said}");
}

// -- what a commit's message asks for -------------------------------------------------------------

/// Hooks in, and the plan with more to it: 4 is a decision, 5 requires 6, 7 holds 8, and 9 is archived.
fn more() -> Repo {
    let repo = repo();
    let links = "\n## Links\n\n- Requires: [T00006: Item T00006](T00006-x.md)\n";
    repo.item("T00004", "title: Which?\nkind: decision\nstatus: todo", "");
    repo.item(
        "T00005",
        "title: Item T00005\nkind: task\nstatus: todo\nrequires: [T00006]",
        links,
    );
    repo.task("T00006");
    repo.item("T00007", "title: Item T00007\nkind: milestone\nstatus: todo", "");
    repo.item(
        "T00008",
        "title: Item T00008\nkind: task\nstatus: todo\nparent: T00007",
        "",
    );
    repo.item("T00009", "title: Item T00009\nkind: task\nstatus: done", "");
    repo.run(&["archive", "T9"]).fine();
    repo.commit("More");
    repo.run(&["hooks", "install"]).fine();
    repo
}

fn status(repo: &Repo, n: u32) -> String {
    let text = repo.read(&format!(".plan/tasks/000/T{n:05X}-x.md"));
    text.lines()
        .find_map(|l| l.strip_prefix("status: "))
        .unwrap()
        .to_owned()
}

/// Commit without insisting that it works.
fn tries(repo: &Repo, args: &[&str]) -> Did {
    repo.command("git")
        .args([&["commit", "-q", "--allow-empty"], args].concat())
        .output()
        .unwrap()
        .into()
}

#[test]
fn a_trailer_may_be_written_in_any_of_its_ways() {
    let repo = more();
    for (message, want) in [
        (
            "x\n\nfixes: t-00001, T00002 t00003",
            &[(1, "done"), (2, "done"), (3, "done")][..],
        ),
        (
            "x\n\nStarts: T00005\nSigned-off-by: T00006 <t@example.com>",
            &[(5, "in-progress"), (6, "todo")],
        ),
        ("x\n\nCloses: T00005 T00006", &[(5, "done"), (6, "done")]),
        // What's done isn't begun again, and naming is only naming.
        (
            "x\n\nStarts: T00001\nRefs: T00004\nSee: T00007",
            &[(1, "done"), (4, "todo"), (7, "todo")],
        ),
        (
            "x\n\nFixes: T00007\nFixes: T00008\nFixes: T00009",
            &[(7, "done"), (8, "done")],
        ),
        // Not in the last paragraph, so it's only prose.
        ("x\n\nFixes: T00004\n\nAnd so on.", &[(4, "todo")]),
    ] {
        repo.commit(message);
        for (n, is) in want {
            assert_eq!(status(&repo, *n), *is, "{n} after {message:?}");
        }
        assert_eq!(repo.git(&["status", "--porcelain"]).out, "", "{message:?}");
    }
}

/// Someone else's issues are named beside the plan's items, or alone, and mean nothing here.
#[test]
fn an_issue_elsewhere_is_passed_over() {
    let repo = more();
    let issue = "https://github.com/acme/pod/issues/412";
    for (message, want) in [
        ("x\n\nFixes: #412".to_owned(), (1, "todo")),
        (format!("x\n\nCloses: {issue}"), (1, "todo")),
        (format!("x\n\nFixes: #412, T00001 acme/pod#7 {issue}"), (1, "done")),
    ] {
        let did = tries(&repo, &["-m", &message]).fine();
        assert_eq!(status(&repo, want.0), want.1, "{message}");
        assert!(!did.err.contains("changes nothing"), "{did:?}");
    }
    // What such a commit finished is still known when it's undone.
    repo.git(&["revert", "--no-edit", "HEAD"]);
    assert_ne!(status(&repo, 1), "done");
}

/// Linux, git, and others name the commit that a mistake came in with, and its subject may say anything.
#[test]
fn a_commit_thats_named_is_passed_over() {
    let repo = more();
    let start = repo.git(&["rev-parse", "HEAD"]).out.trim().to_owned();
    for (trailers, want) in [
        ("Fixes: 1a2b3c4d5e6f (\"mm: count pages\")", "todo"),
        ("Fixes: 1a2b3c4d5e6f (\"mm: T00001, t1, and #4\")", "todo"),
        ("Fixes: 54a4f0239f2e98bc7f9cd0aa1d5b5a4c4d3e2f10", "todo"),
        ("Fixes: 1a2b3c4d5e6f (\"mm: count pages\")\nFixes: t1", "done"),
    ] {
        let did = tries(&repo, &["-m", &format!("x\n\n{trailers}")]).fine();
        assert!(!did.err.contains("changes nothing"), "{did:?}");
        assert_eq!(status(&repo, 1), want, "{trailers}");
        // What it says of the commit is as it was written.
        let said = repo.git(&["log", "-1", "--format=%B"]).out;
        let first = trailers.lines().next().unwrap();
        assert!(said.contains(first), "{said}");
    }
    let check = repo.run(&["check", "--commits", &start]).fine();
    assert!(!format!("{}{}", check.out, check.err).contains("trailer"), "{check:?}");
    // One that's only mistyped is still refused, and so is a check with no item before the commit.
    tries(&repo, &["-m", "x\n\nFixes: 00001"]).refused();
    tries(&repo, &["-m", "x\n\nVerified: 1a2b3c4d5e6f"]).refused();
    // Nor is an item beside the commit left as it was with nothing said.
    for beside in [
        "1a2b3c4d5e6f T00002",
        "1a2b3c4d5e6f, t2",
        "1a2b3c4d5e6f t2 (\"mm: count pages\")",
    ] {
        let did = tries(&repo, &["-m", &format!("x\n\nFixes: {beside}")]).refused();
        assert!(did.err.contains("'1a2b3c4d5e6f' is not an item id"), "{did:?}");
    }
    assert_eq!(status(&repo, 2), "todo");
}

/// Git takes only the last of several paragraphs for trailers, if it's nothing else, and a line that looks like one
/// anywhere else is said to do nothing.
#[test]
fn what_git_doesnt_take_for_a_trailer_is_told_of() {
    let repo = more();
    let (first, beside) = ("write what the commit does first", "with an empty line before it");
    for (message, said) in [
        ("Fixes: T00001", first),
        ("x\n\nFixes #470\nFixes: T00001", beside),
        ("x\nFixes: T00001", beside),
        // The likeliest: others put an empty line before what they add.
        ("x\n\nFixes: T00001\n\nReviewed-by: Uma <uma@x.org>", beside),
        ("x\n\nFixes: T00001\n\nAnd that's all.", beside),
    ] {
        let did = tries(&repo, &["-m", message]).fine();
        assert!(
            did.err.contains("'Fixes: T00001' changes nothing") && did.err.contains(said),
            "{message:?}: {did:?}"
        );
        assert_eq!(status(&repo, 1), "todo", "{message:?}");
    }
    for message in [
        "fix: a typo in T00001's text",
        "Fixes #470",
        "x\n\nSee: T00001\nFixes: T00003",
        // Further up, what asks for nothing, or is only shown, is prose.
        "x\n\nSee: T00001 for why\n\nIt's done so.",
        "x\n\nAn example:\n\n    Fixes: T00001\n\nThat's how.",
        "x\n\nFixes: 1a2b3c4d5e6f (\"T00001 again\")\n\nReviewed-by: Uma <uma@x.org>",
        "x\n\n```\nFixes: T00001\n```\n\nThat's how.",
        // Nor is one that goes on over two lines taken for another.
        "x\n\nRefs: T00001,\n T00002",
    ] {
        let did = tries(&repo, &["-m", message]).fine();
        assert!(!did.err.contains("changes nothing"), "{message:?}: {did:?}");
    }
    // Written as it says, it does.
    let did = tries(&repo, &["--amend", "-m", "x\n\nFixes #470\n\nFixes: T00001"]).fine();
    assert!(did.err.contains("T00001 done; added to this commit"), "{did:?}");
}

/// A short id is written in full, as everything that reads the message later goes by it: however the commit is made.
#[test]
fn a_short_id_in_a_trailer_is_written_in_full() {
    let repo = more();
    let message = || repo.git(&["log", "-1", "--format=%B"]).out.trim_end().to_owned();
    assert_eq!(tries(&repo, &["-m", "T1 as it's typed\n\nFixes: T1"]).code, 0);
    assert_eq!(message(), "T1 as it's typed\n\nFixes: T00001");
    assert_eq!(status(&repo, 1), "done");

    // In an editor, with git's comments under it, and more than one.
    repo.write(
        "editor",
        "#!/bin/sh\nprintf 'Two\\n\\nFixes: T3 in the text.\\n\\nstarts: t-2,T00003\\nSee: t1\\n T7 , t00006\\nReviewed-by: T5\\n' > \"$1.new\"\ncat \"$1\" >> \"$1.new\"\nmv \"$1.new\" \"$1\"\n",
    );
    let edit = |args: &[&str]| -> Did {
        let mut command = repo.command("git");
        command.args([&["commit", "-q", "--allow-empty"], args].concat());
        command.env("GIT_EDITOR", format!("sh '{}'", repo.path("editor").display()));
        command.output().unwrap().into()
    };
    edit(&[]).fine();
    assert_eq!(
        message(),
        "Two\n\nFixes: T3 in the text.\n\nstarts: T00002,T00003\nSee: T00001\n T00007 , t00006\nReviewed-by: T5"
    );
    assert_eq!(
        (status(&repo, 2), status(&repo, 3)),
        ("in-progress".into(), "in-progress".into())
    );

    // And when a commit is amended: what it no longer says is put back.
    let did = tries(&repo, &["--amend", "-m", "Two\n\nVerified: T2"]);
    assert_eq!(did.code, 0, "{did:?}");
    assert_eq!(message(), "Two\n\nVerified: T00002");
    assert_eq!((status(&repo, 2), status(&repo, 3)), ("done".into(), "todo".into()));
    // So the history has it.
    assert!(repo.run(&["show", "T2"]).fine().out.contains("Two"));

    // A trailer of your own, too; and where git takes it for none, it's still told of.
    repo.write(".plan/config.yml", "random_length: 0\ntrailers: {ends: done}\n");
    repo.git(&["add", "-A"]);
    assert_eq!(tries(&repo, &["-m", "x\n\nEnds: T6"]).code, 0);
    assert_eq!(
        (message(), status(&repo, 6)),
        ("x\n\nEnds: T00006".into(), "done".into())
    );
    let did = tries(&repo, &["-m", "Ends: T3"]);
    assert!(
        did.code == 0 && did.err.contains("'Ends: T3' changes nothing"),
        "{did:?}"
    );
}

#[test]
fn a_trailer_that_cant_be_followed_stops_the_commit() {
    let repo = more();
    let head = || repo.git(&["rev-parse", "HEAD"]).out;
    let before = (head(), repo.files());
    for (trailer, said) in [
        ("Fixes:", "'Fixes:' names no item"),
        (
            "Fixes: T00001 soon",
            "'Fixes: T00001 soon': 'soon' is not an item id, like T00012",
        ),
        // A number could be anything, but it's said how the item's is written.
        ("Fixes: 3", "'Fixes: 3': '3' is not an item id, like T00003"),
        ("Fixes: T63", "Fixes: T00063 is not in the plan"),
        ("Fixes: T00099", "Fixes: T00099 is not in the plan"),
        ("Refs: T00099", "Refs: T00099 is not in the plan"),
        (
            "Starts: T00009",
            "Starts: T00009 is archived; to work on it again: hark unarchive T00009",
        ),
        (
            "Fixes: T00004",
            "record it first: hark status done T00004 --answer 'T00004=...'",
        ),
        ("Fixes: T00005", "T00005 can't be done before what it waits for: T00006"),
        ("Fixes: T00007", "T00007 can't be done before what's under it: T00008"),
    ] {
        let did = tries(&repo, &["-m", &format!("x\n\n{trailer}")]);
        assert!(did.code == 1 && did.err.contains(said), "{trailer}: {did:?}");
        assert!(
            did.err
                .contains("the commit was not made; to retry with your message: git commit -e -F"),
            "{did:?}"
        );
        assert!((head(), repo.files()) == before, "{trailer}");
    }
}

/// What's checked is what the commit will hold, whatever else is in the files.
#[test]
fn a_commit_is_checked_by_whats_staged() {
    let repo = more();
    let place = ".plan/tasks/000/T00001-x.md";
    let fine = repo.read(place);
    let broken = fine.replace("status: todo", "status: nonsense");
    // Broken only in the working tree, then only in what's staged.
    repo.write(place, &fine.replace("\n---\n\n", "\nlabels: [a]\n---\n\n"));
    repo.git(&["add", "-A"]);
    repo.write(place, &broken);
    assert_eq!(tries(&repo, &["-m", "Label"]).code, 0);
    repo.git(&["add", "-A"]);
    repo.write(place, &fine);
    let did = tries(&repo, &["-m", "Break"]);
    assert!(
        did.code == 1
            && did.err.contains("this commit would add errors to the plan:\n")
            && did.err.contains("T00001-x.md"),
        "{did:?}"
    );
    // One that's there already is no fault of the next commit.
    assert_eq!(tries(&repo, &["--no-verify", "-m", "Break"]).code, 0);
    repo.git(&["checkout", "-q", "."]);
    repo.task("T0000A");
    repo.git(&["add", "-A"]);
    assert_eq!(tries(&repo, &["-m", "Add"]).code, 0);
    repo.write(place, &fine);
    repo.git(&["add", "-A"]);
    assert_eq!(tries(&repo, &["-m", "Mend"]).code, 0);
    // An edit of its own in the item's file would go in with the trailer's.
    repo.write(
        place,
        &fine
            .replace("title: Item T00001", "title: Mine")
            .replace("T00001: Item T00001", "T00001: Mine"),
    );
    let did = tries(&repo, &["-m", "x\n\nFixes: T00001"]);
    assert!(
        did.code == 1 && did.err.contains("has unstaged changes; stage or stash them first"),
        "{did:?}"
    );
    let did = tries(&repo, &["--no-verify", "-m", "x\n\nFixes: T00001"]);
    assert!(
        did.code == 0
            && did
                .err
                .contains("has changes that aren't in this commit; the commit stands without the plan update"),
        "{did:?}"
    );
    assert_eq!(status(&repo, 1), "todo");
}

/// Starting an item changes its file, and that needn't be staged for the commit that finishes it.
#[test]
fn a_commit_finishes_what_hark_started() {
    let repo = more();
    let place = ".plan/tasks/000/T00001-x.md";
    repo.run(&["status", "in-progress", "T00001"]).fine();
    repo.write("code.txt", "one\n");
    repo.git(&["add", "code.txt"]);
    assert_eq!(tries(&repo, &["-m", "x\n\nFixes: T00001"]).code, 0);
    let made = repo.git(&["show", &format!("HEAD:{place}")]).out;
    assert!(made.contains("status: done") && made.contains("started: "), "{made}");
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");

    // With words of someone's own in it, it's still theirs to stage.
    let place = ".plan/tasks/000/T00002-x.md";
    repo.run(&["status", "in-progress", "T00002"]).fine();
    repo.write(place, &(repo.read(place) + "\nA note.\n"));
    repo.write("code.txt", "two\n");
    repo.git(&["add", "code.txt"]);
    let did = tries(&repo, &["-m", "x\n\nFixes: T00002"]);
    assert!(did.code == 1 && did.err.contains("has unstaged changes"), "{did:?}");
}

#[test]
fn trailers_are_the_plans_to_name() {
    let repo = more();
    repo.write(".plan/config.yml", "trailers: {Resolves: done, 'Part-of': null}\n");
    repo.commit("Names");
    repo.commit("x\n\nFixes: T00001\nPart-of: T00002");
    assert_eq!((status(&repo, 1), status(&repo, 2)), ("todo".into(), "todo".into()));
    repo.commit("x\n\nresolves: T00001");
    assert_eq!(status(&repo, 1), "done");
}

/// What was done before and only now seen to hold is recorded by whichever commit comes next, beside what that one
/// does, and the history tells the two apart. It's as strict as any that finishes an item.
#[test]
fn a_commit_can_say_that_earlier_work_holds() {
    let repo = more();
    let did = repo.commit("Next\n\nFixes: T00001\nVerified: T00002, T00003");
    assert!(did.err.contains("T00001 done, T00002 done, T00003 done"), "{did:?}");
    assert_eq!([1, 2, 3].map(|n| status(&repo, n)), ["done", "done", "done"]);
    assert!(repo.run(&["show", "T1"]).fine().out.contains("Fixes: Next"));
    assert!(repo.run(&["show", "T2"]).fine().out.contains("Verified: Next"));

    let did = tries(&repo, &["-m", "x\n\nVerified: T00007"]);
    let why = "T00007 can't be done before what's under it: T00008";
    assert!(did.code != 0 && did.err.contains(why), "{did:?}");
}

/// The start of a hash.
fn start(sha: &str, long: usize) -> &str {
    sha.get(..long).unwrap()
}

/// It can say which commit was seen to hold too, which the item then leads to, in git's order among the others.
#[test]
fn a_commit_can_name_the_one_that_holds() {
    let repo = more();
    let made = |message: &str| {
        repo.commit(message);
        repo.git(&["rev-parse", "HEAD"]).out.trim().to_owned()
    };
    let earlier = made("Earlier, for T00001");
    let work = made("The work");
    let other = made("More\n\nStarts: T00002");
    let (work7, other7) = (start(&work, 7), start(&other, 7));
    let gone = "0123456789";

    let before = repo.files();
    for (trailer, why) in [
        (
            format!("Verified: T00001 {gone}"),
            format!("there's no commit {gone} in this branch's history"),
        ),
        (
            format!("Verified: {work7} T00001"),
            format!("{work7} comes after the item it's for"),
        ),
        (
            format!("Verified: T00001\nVerified: {work7}"),
            format!("{work7} comes after the item it's for"),
        ),
        (
            format!("Verified: T00001 {}", start(&work, 6)),
            "is not an item id".to_owned(),
        ),
        (format!("Fixes: T00001 {work7}"), "is not an item id".to_owned()),
    ] {
        let did = tries(&repo, &["-m", &format!("x\n\n{trailer}")]);
        assert!(did.code != 0 && did.err.contains(&why), "{trailer}: {did:?}");
    }
    repo.git(&["switch", "-q", "-c", "aside"]);
    let aside = made("Aside");
    repo.git(&["switch", "-q", "main"]);
    let did = tries(&repo, &["-m", &format!("x\n\nVerified: T00001 {aside}")]);
    assert!(did.code != 0 && did.err.contains("in this branch's history"), "{did:?}");
    assert_eq!(repo.files(), before);

    let said = made(&format!(
        "Next\n\nVerified: T00001 {}, T00002 {other7} T00003",
        work7.to_uppercase()
    ));
    assert_eq!([1, 2, 3].map(|n| status(&repo, n)), ["done", "done", "done"]);
    let commits = |id: &str| -> Vec<(String, String)> {
        let shown = repo.run(&["show", id]).fine().out;
        let listed = shown.split_once("Commits\n").unwrap().1.lines();
        let parts = listed.filter_map(|l| {
            let (sha, rest) = l.trim().split_once("  ")?;
            Some((sha.to_owned(), rest.split_once("  ")?.1.to_owned()))
        });
        parts.collect()
    };
    let lines = |these: &[(&str, &str)]| -> Vec<(String, String)> {
        these
            .iter()
            .map(|(sha, what)| (start(sha, 7).to_owned(), (*what).to_owned()))
            .collect()
    };
    let first = [
        (said.as_str(), "Verified: Next"),
        (&work, "Verified as of: The work"),
        (&earlier, "Earlier, for T00001"),
    ];
    assert_eq!(commits("T1"), lines(&first));
    let second = [
        (said.as_str(), "Verified: Next"),
        (&other, "Starts, verified as of: More"),
    ];
    assert_eq!(commits("T2"), lines(&second));
    assert_eq!(commits("T3"), lines(&[(&said, "Verified: Next")]));

    let json: serde_json::Value =
        serde_json::from_str(&repo.run(&["show", "T1", "--format", "json"]).fine().out).unwrap();
    assert_eq!(json["commits"][0]["as_of"][0]["sha"], work.as_str());
    assert_eq!(json["commits"][1]["verified"], true);

    // Rewritten since, as by a squash: what's written is all that's left, and that's no fault in the plan.
    repo.git(&[
        "commit",
        "-qn",
        "--allow-empty",
        "-m",
        &format!("Late\n\nVerified: T00006 {gone}"),
    ]);
    let shown = repo.run(&["show", "T6"]).fine().out;
    assert!(
        shown.contains("Verified as of 0123456789, not in this history: Late"),
        "{shown}"
    );
    repo.run(&["check"]).fine();
}

/// When what was seen to hold is undone, that's asked about, as when what fixed it is.
#[test]
fn undoing_what_was_verified_is_asked_about() {
    let repo = more();
    repo.write("a.txt", "a\n");
    repo.commit("The work");
    let work = repo.git(&["rev-parse", "HEAD"]).out.trim().to_owned();
    repo.commit(&format!("Next\n\nVerified: T00001 {}, T00002", start(&work, 9)));
    let checked = || {
        let did = repo.run(&["check"]).fine();
        did.out.clone() + &did.err
    };
    let asks = || checked().contains("it was verified as of");
    assert!(!asks());
    repo.git(&["revert", "--no-edit", &work]);
    let said = checked();
    let want = format!(
        "reverted {}, the commit it was verified as of. Reopen it? hark status in-progress T00001",
        start(&work, 7)
    );
    assert!(said.contains(&want) && !said.contains("in-progress T00002"), "{said}");
    repo.git(&["revert", "--no-edit", "HEAD"]);
    assert!(!asks(), "the revert was reverted");
    // And when it isn't the only one that was undone.
    repo.write("b.txt", "b\n");
    repo.commit("Something else");
    repo.git(&["revert", "--no-edit", "HEAD"]);
    repo.git(&["revert", "--no-edit", &work]);
    assert!(asks(), "{}", checked());
}

/// What else was staged stays so, and a revert of several reopens each.
#[test]
fn a_revert_of_several_reopens_each() {
    let repo = more();
    repo.write("a.txt", "a\n");
    repo.commit("One\n\nFixes: T00001");
    let one = repo.git(&["rev-parse", "HEAD"]).out.trim().to_owned();
    repo.write("b.txt", "b\n");
    repo.commit("Two\n\nFixes: T00002\nStarts: T00003");
    let two = repo.git(&["rev-parse", "HEAD"]).out.trim().to_owned();
    repo.git(&["revert", "--no-commit", &two, &one]);
    let did = repo.git(&[
        "commit",
        "-q",
        "-m",
        &format!("Undo\n\nThis reverts commit {two}.\n\nThis reverts commit {one}."),
    ]);
    for said in [
        "T00001 is back to todo",
        "T00002 is back to todo",
        "this reverts the commit that finished them",
    ] {
        assert!(did.err.contains(said), "{said}: {did:?}");
    }
    assert_eq!(
        (status(&repo, 1), status(&repo, 2), status(&repo, 3)),
        ("todo".into(), "todo".into(), "todo".into())
    );
}

// -- the offer ------------------------------------------------------------------------------------

/// The message as the editor is given it.
fn offered(repo: &Repo, args: &[&str], me: &str) -> String {
    let editor = format!("cp \"$1\" '{}'; false", repo.path("offered").display());
    repo.write(".git/editor", &format!("#!/bin/sh\n{editor}\n"));
    fs::set_permissions(repo.path(".git/editor"), fs::Permissions::from_mode(0o755)).unwrap();
    let mut commit = repo.command("git");
    commit
        .args([&["commit", "--allow-empty"], args].concat())
        .env("GIT_EDITOR", repo.path(".git/editor"))
        .env("HARK_ME", me);
    let _ = commit.output().unwrap();
    let said = repo.read("offered");
    fs::remove_file(repo.path("offered")).unwrap();
    said
}

#[test]
fn the_offer_is_what_youre_likely_to_want() {
    let repo = more();
    repo.write(".plan/people.yml", "ana:\nben:\n");
    assert!(!offered(&repo, &[], "ana").contains("hark:"), "nothing is under way");
    repo.run(&["status", "in-progress", "T1", "T2", "T8"]).fine();
    repo.run(&["assign", "ana", "T1"]).fine();
    repo.run(&["assign", "ben", "T2"]).fine();
    repo.commit("Begin");
    let anas = offered(&repo, &[], "ana");
    let want = "\n# hark: uncomment the lines you want. Closes: marks an item done, Starts: in progress, Refs: and See: only mention it.\n\
                #\n# Your other work in progress:\n#   Item T00001\n# Closes: T00001\n#\n";
    let (said, want) = (anas.replace("Closes", "Fixes"), want.replace("Closes", "Fixes"));
    assert!(said.contains(&want), "{anas}");
    assert!(
        anas.starts_with("\n") && anas.find("hark:") < anas.find("Please enter"),
        "{anas}"
    );
    let all = offered(&repo, &[], "nobody");
    assert!(
        all.contains("# Work in progress:") && ["T00001", "T00002", "T00008"].iter().all(|i| all.contains(i)),
        "{all}"
    );

    repo.git(&["switch", "-q", "-c", "T00003-x"]);
    let here = offered(&repo, &[], "ana");
    for said in [
        "# Suggested, for this branch (T00003-x):\n#   Item T00003\n# Starts: T00003\n",
        "# Possible, if this commit finishes it:\n# Fixes: T00003\n",
        "# Your other work in progress:\n#   Item T00001",
    ] {
        assert!(here.replace("Closes", "Fixes").contains(said), "{said}: {here}");
    }
    repo.run(&["status", "in-progress", "T3"]).fine();
    assert!(offered(&repo, &[], "ana").contains("# Refs: T00003\n"), "it's begun");
    repo.write(".plan/config.yml", "branches: {trailer: false}\n");
    assert!(!offered(&repo, &[], "ana").contains("Suggested"));
}

/// No offer where its lines would be kept, or where there's a message already.
#[test]
fn nothing_is_offered_where_it_would_stay() {
    let repo = more();
    repo.run(&["status", "in-progress", "T1"]).fine();
    repo.commit("Begin");
    let asks = |args: &[&str]| offered(&repo, args, "").contains("hark:");
    assert!(asks(&[]));
    assert!(!asks(&["--amend"]) && !asks(&["--cleanup=whitespace"]) && !asks(&["-e", "-m", "x"]));
    for (name, value, offers) in [
        ("commit.cleanup", "scissors", false),
        ("commit.cleanup", "strip", true),
        ("core.commentChar", "auto", false),
        ("core.commentChar", ";", true),
    ] {
        repo.git(&["config", name, value]);
        assert_eq!(asks(&[]), offers, "{name} {value}");
        repo.git(&["config", "--unset", name]);
    }
}

// -- installing -----------------------------------------------------------------------------------

#[test]
fn hooks_that_were_there_still_run_and_are_put_back() {
    let repo = repo();
    let theirs = "#!/bin/sh\necho theirs >&2\n";
    repo.write(".git/hooks/post-commit", theirs);
    fs::set_permissions(repo.path(".git/hooks/post-commit"), fs::Permissions::from_mode(0o755)).unwrap();
    repo.run(&["hooks", "install"]).fine();
    let said = repo.commit("x\n\nFixes: T00001").err;
    assert!(said.contains("theirs") && said.contains("T00001 done"), "{said}");
    repo.run(&["hooks", "uninstall"]).fine();
    assert_eq!(repo.read(".git/hooks/post-commit"), theirs);
    assert!(!repo.path(".git/hooks/commit-msg").exists());
    assert!(
        repo.run(&["hooks", "uninstall"])
            .fine()
            .out
            .contains("hark isn't in this repository's hooks")
    );
}

#[test]
fn hooks_go_where_git_is_told_to_look() {
    let repo = repo();
    fs::create_dir(repo.path("ours")).unwrap();
    repo.git(&["config", "core.hooksPath", "ours"]);
    repo.run(&["hooks", "install"]).fine();
    assert!(repo.path("ours/commit-msg").exists() && !repo.path(".git/hooks/commit-msg").exists());
    assert!(repo.commit("x\n\nFixes: T00001").err.contains("T00001 done"));
}

// -- rebasing -------------------------------------------------------------------------------------

/// Two branches that share commits can't both be rewritten, so nothing is: what changes is staged, beside
/// what was stashed for the rebase.
#[test]
fn a_rebase_of_commits_another_branch_has_is_staged() {
    let repo = colliding();
    repo.git(&["config", "rebase.autoStash", "true"]);
    repo.made("T00004", "Mine", "");
    repo.commit("Make it");
    repo.write("later.txt", "x\n");
    repo.commit("Later");
    repo.git(&["switch", "-q", "main"]);
    repo.made("T00004", "Theirs", "");
    repo.commit("Make one");
    repo.git(&["switch", "-q", "mine"]);
    let rebase = |stacked: bool| {
        repo.git(&["tag", "before"]);
        repo.write("later.txt", "unfinished\n");
        let did = repo.git(if stacked {
            &["rebase", "-q", "--update-refs", "main"]
        } else {
            &["rebase", "-q", "main"]
        });
        assert_eq!(repo.read("later.txt"), "unfinished\n", "{did:?}");
        repo.run(&["check"]).fine();
        did.err
    };
    repo.git(&["branch", "lower", "HEAD~1"]);
    let said = rebase(true);
    assert!(
        said.contains("renumbered T00004-mine.md → T00005") && said.contains("left alone, since they're on lower too"),
        "{said}"
    );
    assert!(
        repo.git(&["diff", "--cached", "--name-only"])
            .out
            .contains("T00005-mine.md")
    );
    assert_eq!(
        repo.git(&["rev-parse", "HEAD~1"]).out,
        repo.git(&["rev-parse", "lower"]).out,
        "still one on the other"
    );
    // On no other, it's as if it had always had that id.
    repo.git(&["branch", "-D", "lower"]);
    repo.git(&["reset", "-q", "--hard", "before"]);
    repo.git(&["tag", "-d", "before"]);
    let said = rebase(false);
    assert!(
        said.contains("rewrote 3 rebased commits") && repo.git(&["diff", "--cached", "--name-only"]).out.is_empty(),
        "{said}"
    );
}

/// Before the first commit there's no last commit to find the plan in: what's staged is checked all the same.
/// A plan that git doesn't track is nobody's commit's business.
#[test]
fn a_plan_is_the_hooks_business_once_git_has_it() {
    let repo = Repo::with_git();
    repo.task("T00001");
    let place = ".plan/tasks/000/T00001-x.md";
    let fine = repo.read(place);
    repo.run(&["hooks", "install"]).fine();
    repo.write("a.txt", "a\n");
    repo.git(&["add", "a.txt"]);
    let did = tries(&repo, &["-m", "Untracked\n\nFixes: T00001"]);
    assert_eq!((did.code, status(&repo, 1)), (0, "todo".to_owned()), "{did:?}");
    let first = Repo::with_git();
    first.task("T00001");
    first.run(&["hooks", "install"]).fine();
    first.write(place, &fine.replace("status: todo", "status: nonsense"));
    first.git(&["add", "-A"]);
    let did = tries(&first, &["-m", "The plan"]);
    assert!(
        did.code == 1 && did.err.contains("this commit would add errors to the plan:\n"),
        "{did:?}"
    );
}

/// A merge whose ids collide while the plan has changes of yours that aren't committed: those are left as they
/// were, nothing is renumbered, and what to run once it's clean is said.
#[test]
fn a_merge_with_plan_changes_not_committed_leaves_them() {
    let repo = colliding();
    repo.made("T00004", "Mine", "");
    repo.commit("Make one");
    repo.git(&["switch", "-q", "main"]);
    repo.made("T00004", "Theirs", "");
    repo.commit("Make another");
    let unfinished = repo.read(".plan/tasks/000/T00001-x.md") + "\nHalf a thought.\n";
    repo.write(".plan/tasks/000/T00001-x.md", &unfinished);
    let did = repo.git(&["merge", "-q", "--no-edit", "mine"]);
    assert!(
        did.err.contains("has uncommitted changes, so nothing was renumbered")
            && did.err.contains("hark renumber T00004-mine.md"),
        "{did:?}"
    );
    assert_eq!(repo.read(".plan/tasks/000/T00001-x.md"), unfinished);
    assert_eq!(
        repo.git(&["status", "--porcelain"]).out,
        " M .plan/tasks/000/T00001-x.md\n"
    );
    assert!(repo.path(".plan/tasks/000/T00004-mine.md").exists());

    // Once it's committed, what was said puts it right.
    repo.commit("Finish the thought");
    repo.run(&["renumber", "T00004-mine.md"]).fine();
    repo.run(&["check"]).fine();
    assert!(repo.read(".plan/tasks/000/T00005-mine.md").contains("id: T00005"));
    assert!(repo.read(".plan/tasks/000/T00004-theirs.md").contains("id: T00004"));
}

/// A commit made again for a renumbering is by the same people, at the same times.
#[test]
fn a_renumbered_commit_keeps_its_author_and_dates() {
    let repo = colliding();
    repo.made("T00004", "Mine", "");
    repo.git(&["add", "-A"]);
    let did: Did = repo
        .command("git")
        .args([
            "commit",
            "-q",
            "-m",
            "Make one",
            "--author",
            "Ada Lovelace <ada@example.com>",
        ])
        .env("GIT_AUTHOR_DATE", "1001221212 +0530")
        .output()
        .unwrap()
        .into();
    assert_eq!(did.code, 0, "{did:?}");
    repo.git(&["switch", "-q", "main"]);
    repo.made("T00004", "Theirs", "");
    repo.commit("Make another");
    repo.git(&["switch", "-q", "mine"]);
    // The rebase gives what it makes the author's date as its committer's, which the hook's own clock isn't.
    let did = repo.git(&["rebase", "-q", "--committer-date-is-author-date", "main"]);
    assert!(did.err.contains("renumbered T00004-mine.md → T00005"), "{did:?}");
    assert!(repo.read(".plan/tasks/000/T00005-mine.md").contains("id: T00005"));
    let who = |at: &str| {
        repo.git(&["log", "-1", "--date=raw", "--format=%an <%ae> %ad|%cn <%ce> %cd", at])
            .out
    };
    let (author, committer) = who("HEAD")
        .trim_end()
        .split_once('|')
        .map(|(a, c)| (a.to_owned(), c.to_owned()))
        .unwrap();
    assert_eq!(author, "Ada Lovelace <ada@example.com> 1001221212 +0530");
    let ours = who("main~");
    let ours = ours.split_once('|').unwrap().1;
    let (name, _) = ours.rsplit_once('>').unwrap();
    assert_eq!(committer, format!("{name}> 1001221212 +0530"));
}

/// Someone with a newer hark has migrated the plan, and it was pulled where this one is.
#[test]
fn code_gets_through_where_the_plan_is_in_another_format() {
    let hub = tempfile::TempDir::new().unwrap();
    let url = hub.path().to_str().unwrap();
    let repo = repo();
    repo.git(&["init", "-q", "--bare", "-b", "main", url]);
    repo.git(&["remote", "add", "origin", url]);
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    repo.git(&["branch", "mine"]);
    let new = "---\nid: T00004\ntitle: Theirs\nkind: task\nstatus: todo\nrequires:\n- event: {what: x}\n---\n\n# T00004: Theirs\n";
    repo.write(".plan/config.yml", "format: 0.4.0\nrandom_length: 0\n");
    repo.write(".plan/tasks/000/T00004-theirs.md", new);
    repo.commit("Migrate the plan");
    repo.git(&["push", "-q"]);
    repo.git(&["switch", "-q", "mine"]);
    repo.run(&["hooks", "install"]).fine();
    let git = |args: &[&str]| -> Did { repo.command("git").args(args).output().unwrap().into() };
    let says = |did: &Did| did.err.contains("format 0.4.0") && did.err.contains("uv tool upgrade hark-tasks");

    // Work begun before that, with a clashing id: it's merged as git does it, and nothing is renumbered.
    repo.made("T00004", "Mine", "");
    repo.write("a.txt", "a\n");
    repo.commit("Mine");
    let did = git(&["merge", "-q", "--no-edit", "origin/main"]).fine();
    assert!(says(&did), "{did:?}");
    assert_eq!(repo.read(".plan/tasks/000/T00004-theirs.md"), new);
    assert!(repo.path(".plan/tasks/000/T00004-mine.md").exists());
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
    // Its own change to the plan can't be checked, so it isn't pushed.
    let did = git(&["push", "-q", "origin", "mine"]).refused();
    assert!(
        says(&did) && did.err.contains("1 commit you're pushing changed the plan"),
        "{did:?}"
    );

    // Code is committed, merged and pushed.
    repo.git(&["switch", "-q", "-c", "code", "origin/main~1"]);
    repo.write("b.txt", "b\n");
    repo.commit("Code before");
    git(&["merge", "-q", "--no-edit", "origin/main"]).fine();
    repo.write("b.txt", "bb\n");
    let did = repo.commit("Code after");
    assert!(!says(&did), "nothing to say: {did:?}");
    git(&["push", "-q", "origin", "code"]).fine();
    // A trailer that can't be acted on is said, and the commit stands.
    repo.write("b.txt", "bbb\n");
    let did = repo.commit("More\n\nFixes: T00001");
    assert!(says(&did), "{did:?}");
    assert!(repo.read(".plan/tasks/000/T00001-x.md").contains("status: todo"));
    git(&["push", "-q", "origin", "code"]).fine();
    git(&["pull", "-q", "--rebase", "origin", "main"]).fine();

    // The plan isn't: not by a commit, nor by one that no hook saw.
    let head = repo.git(&["rev-parse", "HEAD"]).out;
    repo.write(".plan/tasks/000/T00001-x.md", "---\nid: T00001\n---\n");
    repo.git(&["add", "-A"]);
    let did = git(&["commit", "-q", "-m", "Plan"]).refused();
    assert!(says(&did) && did.err.contains("don't edit the plan's files"), "{did:?}");
    assert_eq!(repo.git(&["rev-parse", "HEAD"]).out, head);
    repo.git(&["commit", "-q", "--no-verify", "-m", "Plan"]);
    assert!(says(&git(&["push", "-q", "-f", "origin", "code"]).refused()));

    // A branch that isn't migrated can still be pushed from here.
    repo.git(&["branch", "old", "origin/main~1"]);
    git(&["push", "-q", "origin", "old"]).fine();
}

/// Git merges an item itself then, by its lines, as this version can't tell what they mean.
#[test]
fn items_in_another_format_are_merged_by_git() {
    let repo = Repo::with_git();
    repo.write(".plan/config.yml", "format: 0.4.0\n");
    let place = repo.item("T00001", "title: One\nkind: task\nstatus: todo", "");
    repo.commit("The plan");
    repo.run(&["hooks", "install"]).fine();
    let was = repo.read(&place);
    repo.git(&["switch", "-qc", "theirs"]);
    repo.write(&place, &was.replace("status: todo", "status: todo\nlabels: [a]"));
    repo.git(&["commit", "-qam", "a", "--no-verify"]);
    repo.git(&["switch", "-q", "main"]);
    repo.write(&place, &was.replace("status: todo", "status: todo\nimpact: L"));
    repo.git(&["commit", "-qam", "b", "--no-verify"]);
    let did: Did = repo
        .command("git")
        .args(["merge", "-q", "theirs"])
        .output()
        .unwrap()
        .into();
    assert_eq!(did.code, 1, "each added a line in one place: {did:?}");
    let text = repo.read(&place);
    assert!(
        text.contains("<<<<<<<") && text.contains("labels: [a]") && text.contains("impact: L"),
        "{text}"
    );
}

/// Each of a person's own hooks runs once for a commit, and `post-commit` sees the one that stays.
#[test]
fn someones_own_hooks_run_once_for_a_commit() {
    let repo = repo();
    for name in ["pre-commit", "commit-msg", "post-commit", "post-rewrite"] {
        hook(
            &repo,
            name,
            &format!("#!/bin/sh\necho \"{name} $(git rev-parse HEAD)\" >> .git/ran\n"),
        );
    }
    hook(
        &repo,
        "prepare-commit-msg",
        "#!/bin/sh\necho prepare-commit-msg >> .git/ran\n{ printf 'ABC-7 '; cat \"$1\"; } > .git/m && cat .git/m > \"$1\"\n",
    );
    repo.run(&["hooks", "install"]).fine();
    let before = head(&repo);
    repo.write("a.txt", "1\n");
    let did = repo.commit("Work\n\nFixes: T00002");
    assert!(did.err.contains("T00002 done; added to this commit"), "{did:?}");
    let after = head(&repo);
    assert_eq!(
        repo.read(".git/ran"),
        format!("pre-commit {before}\nprepare-commit-msg\ncommit-msg {before}\npost-commit {after}\n")
    );
    assert_eq!(
        repo.git(&["log", "-1", "--format=%B"]).out.trim(),
        "ABC-7 Work\n\nFixes: T00002"
    );
}

/// Where theirs has run already, as with hooks that an older hark installed, it's run again for the commit that stays.
#[test]
fn a_hook_that_ran_too_soon_is_told_of_the_commit_that_stays() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    let ours = repo
        .read(".git/hooks/post-commit")
        .replace("HARK_HOOK_FIRST=${hark_said%% *} ", "");
    let ours = ours.strip_prefix("#!/bin/sh\n").unwrap();
    hook(
        &repo,
        "post-commit",
        &format!("#!/bin/sh\ngit rev-parse HEAD >> .git/ran\n{ours}"),
    );
    hook(
        &repo,
        "post-rewrite",
        "#!/bin/sh\necho \"$1 $(cat)\" >> .git/rewritten\n",
    );
    repo.write("a.txt", "1\n");
    let did = repo.commit("Work\n\nFixes: T00002");
    assert!(did.err.contains("run hark hooks install again"), "{did:?}");
    let ran = repo.read(".git/ran");
    let [first, last] = ran.lines().collect::<Vec<_>>()[..] else {
        panic!("{ran}")
    };
    assert_eq!(last, head(&repo));
    assert_eq!(repo.read(".git/rewritten"), format!("amend {first} {last}\n"));
    // Installed again, it's once, and nothing more is said.
    repo.run(&["hooks", "install"]).fine();
    fs::remove_file(repo.path(".git/ran")).unwrap();
    repo.write("a.txt", "2\n");
    let did = repo.commit("Work\n\nFixes: T00003");
    assert!(
        did.err.contains("T00003 done") && !did.err.contains("install"),
        "{did:?}"
    );
    assert_eq!(repo.read(".git/ran"), format!("{}\n", head(&repo)));
}

fn head(repo: &Repo) -> String {
    repo.git(&["rev-parse", "HEAD"]).fine().out.trim().to_owned()
}

/// Only the plan's change is added: the message is as it was written, and a commit may be left with nothing in it.
#[test]
fn a_commit_made_again_keeps_its_words_and_may_be_empty() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.git(&["config", "commit.cleanup", "strip"]).fine();
    let message = "Work\n\n#123 is the ticket\n\n\nMore\n\nFixes: T00002";
    repo.write("a.txt", "1\n");
    repo.git(&["add", "-A"]).fine();
    repo.git(&["commit", "-q", "--cleanup=verbatim", "-m", message]).fine();
    assert!(repo.read(".plan/tasks/000/T00002-x.md").contains("status: done"));
    assert_eq!(repo.git(&["log", "-1", "--format=%B"]).out.trim_end(), message);

    repo.git(&["commit", "-q", "--allow-empty", "-m", "x\n\nFixes: T00003"])
        .fine();
    let did = repo.git(&["commit", "-q", "--allow-empty", "--amend", "-m", "x"]);
    assert!(did.err.contains("T00003 is back to todo"), "{did:?}");
    assert_eq!(repo.git(&["show", "--name-only", "--format=", "HEAD"]).out, "");
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
}

/// Git may keep a file with other line ends than it has here.
#[test]
fn a_commit_made_again_has_the_plan_as_git_keeps_it() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.git(&["config", "core.autocrlf", "true"]).fine();
    let place = ".plan/tasks/000/T00002-x.md";
    repo.write(place, &repo.read(place).replace('\n', "\r\n"));
    repo.git(&["add", "-A"]);
    repo.write("a.txt", "1\r\n");
    let did = repo.commit("Work\n\nFixes: T00002");
    assert!(did.err.contains("T00002 done"), "{did:?}");
    let kept = repo.git(&["show", &format!("HEAD:{place}")]).out;
    assert!(kept.contains("status: done\n") && !kept.contains('\r'), "{kept:?}");
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
}

/// A commit is signed again if it was signed, whatever the settings say, and only then. With another key than the
/// usual one, it can't be, and that's said.
#[test]
fn a_commit_made_again_is_signed_as_it_was() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    for key in ["usual", "other"] {
        let made = repo
            .command("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", key, "-f"])
            .arg(repo.path(&format!(".git/{key}")))
            .status()
            .unwrap();
        assert!(made.success());
    }
    let usual = repo.path(".git/usual").to_string_lossy().into_owned();
    let other = format!("-S{}", repo.path(".git/other").display());
    repo.git(&["config", "gpg.format", "ssh"]).fine();
    repo.git(&["config", "user.signingkey", &usual]).fine();
    // Git then says who signed a commit before it says anything else of it.
    repo.git(&["config", "log.showSignature", "true"]).fine();
    let is_signed = || repo.git(&["cat-file", "commit", "HEAD"]).out.contains("\ngpgsig ");
    let warns = "signed with your usual key";
    for (by_default, how, signed, warned) in [
        ("false", None, false, false),
        ("false", Some("-S"), true, false),
        ("false", Some(other.as_str()), true, true),
        ("true", None, true, false),
        ("true", Some("--no-gpg-sign"), false, false),
    ] {
        repo.git(&["config", "commit.gpgsign", by_default]).fine();
        repo.run(&["status", "todo", "T00002"]);
        let args = ["commit", "-qa", "--allow-empty", "-m", "Work\n\nFixes: T00002"];
        let did = repo.git(&args.into_iter().chain(how).collect::<Vec<_>>());
        assert!(did.err.contains("T00002 done; added"), "{by_default} {how:?}: {did:?}");
        assert_eq!(is_signed(), signed, "{by_default} {how:?}");
        assert_eq!(did.err.contains(warns), warned, "{by_default} {how:?}: {did:?}");
        assert!(
            repo.git(&["cat-file", "commit", "HEAD"])
                .out
                .ends_with("\n\nWork\n\nFixes: T00002\n"),
            "{by_default} {how:?}"
        );
    }
}

/// So is a merge whose new ids are settled in it, when it was asked to be signed and the settings don't say to.
#[test]
fn a_merge_made_again_is_signed_as_it_was() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    let key = repo.path(".git/key").to_string_lossy().into_owned();
    let made = repo
        .command("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f", &key])
        .status();
    assert!(made.unwrap().success());
    repo.git(&["config", "gpg.format", "ssh"]).fine();
    repo.git(&["config", "user.signingkey", &key]).fine();
    repo.git(&["switch", "-q", "-c", "side"]).fine();
    repo.made("T00004", "Theirs", "");
    repo.commit("Theirs").fine();
    repo.git(&["switch", "-q", "main"]).fine();
    repo.made("T00004", "Ours", "");
    repo.commit("Ours").fine();
    let did = repo.git(&["merge", "-q", "-S", "-m", "Merge", "side"]).fine();
    assert!(did.err.contains("T00005"), "{did:?}");
    assert!(repo.git(&["cat-file", "commit", "HEAD"]).out.contains("\ngpgsig "));
}

/// A clone of a plan of two buckets, with a file outside it that an item links to.
fn cloned(args: &[&str]) -> (Repo, Repo) {
    let from = repo();
    from.write(
        ".plan/config.yml",
        "id_prefix: T\ntrailers: {fixes: done, ends: done, refs: null}\n",
    );
    from.item(
        "T00101",
        "title: Late\nkind: task\nstatus: todo\nrequires: [T00001]",
        "[It](../../../docs/d.md)\n",
    );
    from.run(&["require", "T00101", "--on", "T00001"]).fine();
    from.write("docs/d.md", "# D\n");
    from.write("app/a.txt", "1\n");
    from.commit("More").fine();
    from.write("app/a.txt", "2\n");
    from.commit("And more").fine();
    let to = Repo::with_git();
    fs::remove_dir_all(to.path(".git")).unwrap();
    fs::remove_dir_all(to.plan()).unwrap();
    let url = format!("file://{}", from.path("").display());
    // Git clones only into an empty directory.
    to.git(&[&["clone", "-q", "--no-checkout"], args, &[&url, "c"]].concat())
        .fine();
    fs::rename(to.path("c/.git"), to.path(".git")).unwrap();
    fs::remove_dir(to.path("c")).unwrap();
    to.git(&["reset", "-q", "--hard"]).fine();
    to.git(&["config", "user.name", "Ana"]).fine();
    to.git(&["config", "user.email", "ana@example.com"]).fine();
    to.run(&["hooks", "install"]);
    (from, to)
}

/// What a trailer asks for can't be told to be right without the rest of the plan, so the commit isn't made.
#[test]
fn a_trailer_is_refused_where_the_plan_isnt_all_checked_out() {
    let (_from, repo) = cloned(&["--sparse"]);
    let commit = |message: &str| -> Did {
        repo.write("app/a.txt", message);
        let mut git = repo.command("git");
        git.args(["commit", "-qa", "-m", message]).output().unwrap().into()
    };
    let how = "git sparse-checkout add .plan";
    for (what, dirs) in [("none", &["app"][..]), ("some", &["app", ".plan/tasks/001"])] {
        repo.git(&[&["sparse-checkout", "set"], dirs].concat()).fine();
        // Its settings may be left out too, and are read all the same.
        for message in ["Work\n\nFixes: T00101", "Work\n\nEnds: T00101"] {
            let did = commit(message).refused();
            assert!(did.err.contains(how) && did.err.contains("not made"), "{what}: {did:?}");
        }
        // One that changes nothing in the plan isn't held up, and nothing is said.
        for message in ["Work", "Work\n\nRefs: T00101"] {
            let did = commit(message).fine();
            assert_eq!(did.err, "", "{what}");
        }
        let did = repo.run(&["check"]).refused();
        let said = format!("{}{}", did.out, did.err);
        assert!(said.contains(how) && !said.contains("T00001"), "{what}: {said}");
    }
    repo.git(&["sparse-checkout", "add", ".plan"]).fine();
    let did = repo.run(&["check"]).fine();
    assert!(
        !format!("{did:?}").contains("docs/d.md"),
        "it's there, and not here: {did:?}"
    );
    let did = commit("Work\n\nFixes: T00001").fine();
    assert!(did.err.contains("T00001 done; added to this commit"), "{did:?}");
}

/// A shallow clone has every file, and only the last commits.
#[test]
fn a_shallow_clone_acts_on_trailers_as_any_other() {
    let (_from, repo) = cloned(&["--depth", "1"]);
    repo.write("app/a.txt", "3\n");
    let did = repo.commit("Work\n\nFixes: T00001").fine();
    assert!(did.err.contains("T00001 done; added to this commit"), "{did:?}");
    repo.run(&["check", "--commits", "HEAD~1"]).fine();
}

/// A commit that no hook has run for yet, as one is while another gets in before its own does.
fn commit_unhooked(repo: &Repo, message: &str) -> String {
    repo.git(&[
        "-c",
        "core.hooksPath=/dev/null",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        message,
    ])
    .fine();
    head(repo)
}

/// What its hook then does.
fn hook_for(repo: &Repo, commit: &str) -> Did {
    let mut hark = repo.hark(&["hooks", "post-commit"]);
    hark.env("HARK_HOOK_FIRST", commit).output().unwrap().into()
}

/// What a commit changes in the plan.
fn plan_changes(repo: &Repo, commit: &str) -> String {
    let shown = repo
        .git(&["show", "--name-only", "--format=", commit, "--", ".plan"])
        .out;
    let names = shown.lines().filter_map(|l| l.rsplit('/').next());
    names.collect::<Vec<_>>().join(" ")
}

/// Another commit is made in the same working tree before the first has its change: it still goes in the first, and
/// the other, made again on top, is only that.
#[test]
fn a_change_goes_in_its_own_commit_when_others_are_on_top() {
    let repo = repo();
    let first = commit_unhooked(&repo, "One\n\nFixes: T00001");
    repo.write("a.txt", "1\n");
    repo.git(&["add", "a.txt"]).fine();
    let plain = commit_unhooked(&repo, "Plain");
    let last = commit_unhooked(&repo, "Two\n\nFixes: T00002");
    repo.write("b.txt", "1\n");
    repo.git(&["add", "b.txt"]).fine();

    let did = hook_for(&repo, &first).fine();
    assert!(did.err.contains("T00001 done; added to this commit"), "{did:?}");
    assert_eq!(plan_changes(&repo, "HEAD~2"), "T00001-x.md");
    assert_eq!(plan_changes(&repo, "HEAD~"), "");
    assert_eq!(plan_changes(&repo, "HEAD"), "");
    // The other's own hook finds it, though it's not the commit that it was.
    assert_ne!(head(&repo), last);
    let did = hook_for(&repo, &last).fine();
    assert!(did.err.contains("T00002 done; added to this commit"), "{did:?}");
    assert_eq!(plan_changes(&repo, "HEAD"), "T00002-x.md");
    assert_eq!(
        repo.git(&["log", "-3", "--format=%s"]).out,
        "Two\nPlain\nOne\n",
        "{plain} is there, once"
    );
    assert_eq!(repo.git(&["show", "--name-only", "--format=", "HEAD~"]).out, "a.txt\n");
    // What someone has staged stays so.
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "A  b.txt\n");
}

/// Where the commit can't be changed under what's on top, it's left alone, and that's said.
#[test]
fn a_commit_under_a_merge_or_a_change_to_its_item_is_left_alone() {
    let repo = repo();
    let first = commit_unhooked(&repo, "One\n\nFixes: T00001");
    let place = ".plan/tasks/000/T00001-x.md";
    let was = repo.read(place);
    repo.write(place, &was.replace("title: Item T00001", "title: Other"));
    repo.git(&["add", "-A"]).fine();
    let on_top = commit_unhooked(&repo, "Its item");
    let did = hook_for(&repo, &first);
    assert!(did.err.contains("can't be changed under them"), "{did:?}");
    assert_eq!(head(&repo), on_top);
}

/// Several at once, over and over, some with nothing for the plan: each has what it asks for, and no more.
#[test]
fn commits_made_at_once_each_have_their_own_change() {
    const ROUNDS: usize = 6;
    const AT_ONCE: usize = 4;
    let repo = Repo::with_git();
    for n in 1..=ROUNDS * AT_ONCE {
        repo.task(&format!("T{n:05X}"));
    }
    repo.commit("The plan").fine();
    repo.run(&["hooks", "install"]).fine();
    // Git doesn't wait for another: whoever is told that one is at it tries again, from the start, as git can forget
    // what was added meanwhile.
    let until_done = |file: &str, commit: &[&str]| -> String {
        let run = |args: &[&str]| -> Did { repo.command("git").args(args).output().unwrap().into() };
        for _ in 0..2000 {
            // It may be added from the last time, whatever this says.
            let did = [run(&["add", file]), run(commit)];
            if did[1].code == 0 {
                return did[1].err.clone();
            }
            let is_busy = |d: &Did| d.code == 0 || d.err.contains("lock") || d.err.contains("did not match any");
            assert!(did.iter().all(is_busy), "{commit:?}: {did:?}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("never its turn: {commit:?}");
    };
    let is_plain = |n: usize| n.is_multiple_of(AT_ONCE);
    for round in 0..ROUNDS {
        std::thread::scope(|scope| {
            for n in (1..=AT_ONCE).map(|k| round * AT_ONCE + k) {
                let until_done = &until_done;
                let repo = &repo;
                scope.spawn(move || {
                    let file = format!("f{n}");
                    repo.write(&file, "1\n");
                    let message = if is_plain(n) {
                        format!("Work {n:05X}")
                    } else {
                        format!("Work {n:05X}\n\nFixes: T{n:05X}")
                    };
                    // The plain ones take the plan along as it is by then, with whatever the others are at.
                    let commit = ["commit", "-q", "-m", &message, &file, ".plan"];
                    let said = until_done(&file, &commit[..if is_plain(n) { 6 } else { 5 }]);
                    assert!(
                        is_plain(n) || said.contains("done; added to this commit"),
                        "{n}: {said}"
                    );
                });
            }
        });
    }
    for n in 1..=ROUNDS * AT_ONCE {
        let found = repo.git(&["log", "--format=%H", &format!("--grep=^Work {n:05X}$")]).out;
        let [commit] = found.lines().collect::<Vec<_>>()[..] else {
            panic!("{n}: {found}")
        };
        let meant = if is_plain(n) {
            String::new()
        } else {
            format!("T{n:05X}-x.md")
        };
        assert_eq!(plan_changes(&repo, commit), meant, "{n}");
        let files = repo.git(&["show", "--name-only", "--format=", commit, "--", "f*"]).out;
        assert_eq!(files, format!("f{n}\n"));
    }
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
    repo.run(&["check"]).fine();
}

/// Every repository would run hark's part, and taking it out in one would take it out for all.
#[test]
fn the_hooks_of_every_repository_are_left_alone() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.commit("Plan");
    let shared = repo.path("shared");
    fs::create_dir(&shared).unwrap();
    let global = |on: bool| {
        let args = ["config", "--file", "gitconfig"];
        let path = shared.to_str().unwrap();
        let set = if on {
            ["core.hooksPath", path]
        } else {
            ["--unset", "core.hooksPath"]
        };
        repo.git(&[&args[..], &set].concat());
    };
    global(true);
    let did = repo.run(&["hooks", "install"]).refused();
    assert!(
        did.out
            .contains("shared: NOT installed: your git settings have every repository use the hooks there"),
        "{did:?}"
    );
    assert_eq!(fs::read_dir(&shared).unwrap().count(), 0);
    // What it says to do works, in a worktree too.
    let (_, rest) = did.out.split_once("instead: git ").unwrap();
    let (args, _) = rest.split_once(", then").unwrap();
    repo.git(&args.split(' ').collect::<Vec<_>>());
    repo.run(&["hooks", "install"]).fine();
    repo.git(&["worktree", "add", "-q", "two"]);
    repo.git(&[
        "-C",
        "two",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "Do it\n\nFixes: T00001",
    ]);
    assert!(repo.read("two/.plan/tasks/000/T00001-x.md").contains("status: done"));
    // Those that an earlier version put there are kept up to date.
    global(false);
    fs::remove_dir(&shared).unwrap();
    fs::rename(repo.path(".git/hooks"), &shared).unwrap();
    repo.git(&["config", "--local", "--unset", "core.hooksPath"]);
    global(true);
    assert!(
        repo.run(&["hooks", "install"])
            .fine()
            .out
            .contains("shared/commit-msg: updated")
    );
}

#[test]
fn a_rebase_from_the_root_ends_well() {
    let repo = colliding();
    let did = repo.git(&["rebase", "-q", "--root", "--force-rebase"]);
    assert!(!did.err.contains("fatal") && !did.err.contains("git failed"), "{did:?}");
}
