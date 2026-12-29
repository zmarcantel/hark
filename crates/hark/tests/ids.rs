//! One id given twice: how each is kept apart from the other, wherever either is spoken of.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Did, Repo};

/// Three items on main, with the hooks.
fn repo() -> Repo {
    let repo = plain();
    repo.run(&["hooks", "install"]).fine();
    repo
}

/// The same, without the hooks: as where a web page merges.
fn plain() -> Repo {
    let repo = Repo::with_git();
    (1..=3).for_each(|n| drop(repo.task(&format!("T{n:05X}"))));
    repo.commit("The plan");
    repo
}

/// `mine` and main each have a T00004: Mine, and Theirs.
fn both(repo: &Repo) {
    repo.git(&["switch", "-q", "-c", "mine"]);
    repo.made("T00004", "Mine", "");
    repo.commit("Make mine\n\nRefs: T00004");
    repo.git(&["switch", "-q", "main"]);
    repo.made("T00004", "Theirs", "");
    repo.commit("Make theirs");
}

fn merge(repo: &Repo, branch: &str) -> Did {
    repo.git(&["merge", "-q", "--no-edit", branch])
}

fn names(repo: &Repo, rev: &str) -> String {
    repo.git(&["ls-tree", "-r", "--name-only", rev]).out
}

fn far(repo: &Repo, branches: &[&str]) {
    repo.git(&["init", "-q", "--bare", "far.git"]);
    repo.git(&["remote", "add", "origin", "far.git"]);
    repo.git(&[&["push", "-q", "-u", "origin"], branches].concat());
}

// -- giving an id ---------------------------------------------------------------------------------

#[test]
fn a_new_item_takes_no_id_that_any_branch_has() {
    let repo = plain();
    let next = |title: &str| repo.run(&["new", title]).fine().out;
    repo.git(&["switch", "-q", "-c", "one"]);
    repo.made("T00008", "One", "");
    repo.commit("One");
    repo.git(&["switch", "-q", "main"]);
    assert!(next("A").contains("T00009-a.md"), "a branch");
    repo.git(&["stash", "push", "-q", "-u"]);
    assert!(
        next("B").contains("T0000A-b.md"),
        "a stash, even of what wasn't tracked"
    );
    repo.git(&["clean", "-fdq", ".plan"]);
    repo.git(&["worktree", "add", "-q", "other", "one"]);
    repo.made("T00020", "Far", "");
    std::fs::rename(
        repo.path(".plan/tasks/000/T00020-far.md"),
        repo.path("other/.plan/tasks/000/T00020-far.md"),
    )
    .unwrap();
    assert!(
        next("C").contains("T00021-c.md"),
        "what isn't committed in another worktree"
    );
    // One that nobody will reach isn't where to go on from.
    repo.git(&["switch", "-q", "-c", "odd"]);
    repo.write(".plan/tasks/FFFFF/TFFFFFFF-odd.md", "---\nid: TFFFFFFF\n---\n");
    repo.commit("Odd");
    repo.git(&["switch", "-q", "main"]);
    assert!(next("D").contains("T00022-d.md"));
}

/// A clone may have been made without what other branches hold, and a new item is no reason to fetch it.
#[test]
fn a_new_item_fetches_nothing() {
    let repo = plain();
    repo.git(&["branch", "other"]);
    repo.made("T00004", "Later", "");
    repo.commit("Later");
    repo.git(&["config", "uploadpack.allowFilter", "true"]);
    let from = format!("file://{}", repo.path(".").display());
    let place = repo.path("less");
    repo.git(&["clone", "-q", "--filter=tree:0", &from, place.to_str().unwrap()]);
    let trace = repo.path("trace");
    let mut hark = repo.hark(&["new", "Mine"]);
    let did: Did = hark
        .current_dir(&place)
        .env("GIT_TRACE", &trace)
        .output()
        .unwrap()
        .into();
    assert!(did.fine().out.contains("T00005-mine.md"));
    let asked = std::fs::read_to_string(trace).unwrap();
    assert!(asked.contains("cat-file") && !asked.contains("fetch"), "{asked}");
}

// -- merging --------------------------------------------------------------------------------------

/// No commit is left with two items of one id, so a push straight after is fine, and so is a bisect.
#[test]
fn a_merge_is_settled_in_the_merge_commit() {
    let repo = repo();
    both(&repo);
    let did = merge(&repo, "mine");
    assert!(
        did.err
            .contains("renumbered T00004-mine.md → T00005, in the merge commit"),
        "{did:?}"
    );
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
    let has = names(&repo, "HEAD");
    assert!(
        has.contains("T00004-theirs.md") && has.contains("T00005-mine.md") && !has.contains("T00004-mine.md"),
        "{has}"
    );
    assert_eq!(
        repo.git(&["log", "-1", "--format=%P"]).out.split_whitespace().count(),
        2
    );
    assert_eq!(
        repo.git(&["log", "-1", "--format=%B"]).out,
        "Merge branch 'mine'\n\n",
        "as git wrote it"
    );
    repo.run(&["check"]).fine();
}

/// What nothing can settle by itself is told: two items of one id that came in without a merge to settle them
/// in, and two archived items of one id.
#[test]
fn what_cant_be_settled_is_told() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "two"]);
    repo.made("T00004", "One", "");
    repo.made("T00004", "Two", "");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qnm", "Two of one id"]);
    repo.git(&["switch", "-q", "main"]);
    let did = repo.git(&["merge", "-q", "--ff-only", "two"]);
    assert!(
        did.err
            .contains("two items share an id; renumber one with `hark renumber <file>`"),
        "{did:?}"
    );
    let repo = self::repo();
    let archived = |repo: &Repo, title: &str| {
        repo.made("T00004", title, "");
        repo.run(&["status", "done", "T00004"]).fine();
        repo.run(&["archive", "T00004"]).fine();
        repo.commit(title);
    };
    repo.git(&["switch", "-q", "-c", "mine"]);
    archived(&repo, "Mine");
    repo.git(&["switch", "-q", "main"]);
    archived(&repo, "Theirs");
    let did = merge(&repo, "mine");
    assert!(
        did.err
            .contains("two archived files share T00004; unarchive one and renumber it: hark unarchive T00004"),
        "{did:?}"
    );
}

/// Both branches made a T00004, and both put the same item under theirs, or made it require theirs: the words
/// are the same, and mean two items. That's never guessed at: `check` says so until someone has looked.
#[test]
fn the_same_words_meaning_two_items_are_told_until_settled() {
    for field in ["parent", "requires"] {
        let repo = repo();
        for (branch, title) in [("mine", "Mine"), ("main", "Theirs")] {
            repo.git(&[
                "switch",
                "-q",
                if branch == "mine" { "-c" } else { "--no-guess" },
                branch,
            ]);
            repo.made("T00004", title, "");
            let args: &[&str] = if field == "parent" {
                &["move", "T00002", "--to", "T00004"]
            } else {
                &["require", "T00002", "--on", "T00004"]
            };
            repo.run(args).fine();
            repo.commit(title);
        }
        merge(&repo, "mine");
        let said = repo.run(&["check"]).refused().out;
        let what = if field == "parent" { "is under" } else { "requires" };
        assert!(
            said.contains(&format!("T00002-x.md: {what} T00004 \"Theirs\", but ")),
            "{field}: {said}"
        );
        assert!(
            said.contains("merged several items with that id, and it could have meant another"),
            "{field}: {said}"
        );
        let place = ".plan/tasks/000/T00002-x.md";
        repo.write(place, &(repo.read(place) + "\nBoth, as it happens.\n"));
        repo.run(&["check"]).fine();
    }
}

#[test]
fn a_merge_that_stopped_is_settled_when_its_committed() {
    let repo = repo();
    repo.write("a.txt", "0\n");
    repo.commit("A file");
    repo.git(&["switch", "-q", "-c", "mine"]);
    repo.made("T00004", "Mine", "");
    repo.write("a.txt", "1\n");
    repo.commit("Make mine");
    repo.git(&["switch", "-q", "main"]);
    repo.made("T00004", "Theirs", "");
    repo.write("a.txt", "2\n");
    repo.commit("Make theirs");
    let did: Did = repo
        .command("git")
        .args(["merge", "-q", "mine"])
        .output()
        .unwrap()
        .into();
    assert_eq!(did.code, 1);
    repo.write("a.txt", "3\n");
    repo.git(&["add", "a.txt"]);
    let did: Did = repo
        .command("git")
        .args(["commit", "-q", "--no-verify", "--no-edit"])
        .output()
        .unwrap()
        .into();
    assert!(did.err.contains("in the merge commit"), "{did:?}");
    assert!(names(&repo, "HEAD").contains("T00005-mine.md"));
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
}

#[test]
fn a_squash_is_settled_before_its_committed() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "mine"]);
    repo.made("T00004", "Mine", "");
    repo.made("T00005", "Part", "parent: T00004\n");
    repo.commit("Make mine");
    repo.git(&["switch", "-q", "main"]);
    repo.made("T00004", "Theirs", "");
    repo.commit("Make theirs");
    let did = repo.git(&["merge", "-q", "--squash", "mine"]);
    assert!(
        did.err
            .contains("renumbered T00004-mine.md → T00006, staged with the rest"),
        "{did:?}"
    );
    repo.git(&["commit", "-q", "-m", "Squashed"]);
    assert!(repo.read(".plan/tasks/000/T00005-part.md").contains("parent: T00006"));
    repo.run(&["check"]).fine();
}

/// Main's items are everyone's, whichever way it's merged.
#[test]
fn the_main_branchs_ids_stay_when_its_merged_into_another() {
    let repo = repo();
    both(&repo);
    far(&repo, &["main", "mine"]);
    repo.git(&["switch", "-q", "mine"]);
    let did = merge(&repo, "main");
    assert!(did.err.contains("renumbered T00004-mine.md → T00005"), "{did:?}");
}

#[test]
fn a_cherry_pick_that_brings_a_taken_id_says_so() {
    let repo = repo();
    both(&repo);
    let did = repo.git(&["cherry-pick", "mine"]);
    assert!(
        did.err.contains("after this cherry-pick, two items share an id"),
        "{did:?}"
    );
}

#[test]
fn two_items_of_one_id_arent_pushed() {
    let repo = plain();
    both(&repo);
    merge(&repo, "mine"); // with no hooks to settle it
    far(&repo, &["mine"]);
    repo.run(&["hooks", "install"]).fine();
    let push = || -> Did {
        repo.command("git")
            .args(["push", "-q", "origin", "main"])
            .output()
            .unwrap()
            .into()
    };
    let did = push();
    assert!(
        did.code != 0 && did.err.contains("T00004: T00004-mine.md and T00004-theirs.md"),
        "{did:?}"
    );
    repo.run(&["renumber", "T00004-mine.md"]).fine();
    assert!(push().code != 0, "settled only in the working tree");
    repo.commit("Settle");
    assert_eq!(push().code, 0);
    repo.git(&["push", "-q", "origin", ":mine"]);
}

/// One clone merges without the hooks, as a web page does, and pushes. Another pulls it: with the hooks, they
/// put it right; without, `check` says what's wrong and `renumber` puts it right. Either way the first gets that.
#[test]
fn a_pair_that_was_pushed_is_put_right_in_another_clone() {
    for hooked in [false, true] {
        let repo = plain();
        repo.write(".git/info/exclude", "far.git\nother\n");
        far(&repo, &["main"]);
        repo.git(&["clone", "-q", "far.git", "other"]);
        let other = |program: &str, args: &[&str]| -> Did {
            repo.command(program)
                .args(args)
                .current_dir(repo.path("other"))
                .output()
                .unwrap()
                .into()
        };
        let hark = env!("CARGO_BIN_EXE_hark");
        if hooked {
            other(hark, &["hooks", "install"]).fine();
        }

        both(&repo);
        merge(&repo, "mine"); // with no hooks to settle it
        repo.git(&["push", "-q", "origin", "main"]);

        let did = other("git", &["pull", "-q", "--ff-only"]).fine();
        if hooked {
            assert!(
                did.err.contains("renumbered T00004-mine.md → T00005, staged")
                    && did.err.contains("commit what's staged before you push"),
                "{did:?}"
            );
            // It's put right already, so it isn't asked for again.
            assert!(
                !did.err.contains("breaks the plan") && !did.err.contains("hark renumber"),
                "{did:?}"
            );
        } else {
            let did = other(hark, &["check"]);
            assert!(
                did.code != 0 && did.out.contains("T00004-mine.md") && did.out.contains("T00004-theirs.md"),
                "{did:?}"
            );
            other(hark, &["renumber", "T00004-mine.md"]).fine();
        }
        other(hark, &["check"]).fine();
        other("git", &["add", "-A"]).fine();
        other("git", &["commit", "-qm", "Settle"]).fine();
        other("git", &["push", "-q"]).fine();

        repo.git(&["pull", "-q", "--ff-only", "origin", "main"]);
        repo.run(&["check"]).fine();
        assert!(
            repo.read(".plan/tasks/000/T00005-mine.md").contains("id: T00005"),
            "hooked: {hooked}"
        );
        assert!(repo.read(".plan/tasks/000/T00004-theirs.md").contains("id: T00004"));
    }
}

/// Two of one id that the remote has already are for CI to catch, not every push: a new branch of other work
/// goes, and one that brings a pair of its own doesn't.
#[test]
fn a_pair_that_the_remote_has_already_stops_no_push() {
    let repo = plain();
    both(&repo);
    merge(&repo, "mine"); // as a merge button would, with no hooks
    far(&repo, &["main"]);
    repo.write(".git/info/exclude", "far.git\n");
    repo.run(&["hooks", "install"]).fine();
    let push = |branch: &str| -> Did {
        repo.command("git")
            .args(["push", "-q", "origin", branch])
            .output()
            .unwrap()
            .into()
    };
    repo.git(&["switch", "-q", "-c", "other"]);
    repo.write("work.txt", "1\n");
    repo.commit("Other work");
    assert_eq!(push("other").code, 0, "{:?}", push("other"));
    repo.git(&["switch", "-q", "-c", "more", "main"]);
    repo.made("T00007", "One", "");
    repo.made("T00007", "Two", "");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qnm", "A pair of its own"]);
    let did = push("more");
    assert!(
        did.code != 0 && did.err.contains("T00007: T00007-one.md and T00007-two.md"),
        "{did:?}"
    );
    assert!(
        !did.err.contains("T00004"),
        "the remote's pair isn't this push's: {did:?}"
    );
}

/// Each branch is fine alone, and together they go round in a circle. That's for someone to settle, and no
/// reason to leave two items with one id.
#[test]
fn ids_are_settled_even_if_the_two_sides_dont_fit() {
    for rebase in [false, true] {
        let repo = repo();
        repo.git(&["switch", "-q", "-c", "mine"]);
        repo.made("T00004", "Mine", "");
        repo.run(&["require", "T00001", "--on", "T00002"]).fine();
        repo.commit("Mine");
        repo.git(&["switch", "-q", "main"]);
        repo.made("T00004", "Theirs", "");
        repo.run(&["require", "T00002", "--on", "T00001"]).fine();
        repo.commit("Theirs");
        let did = if rebase {
            repo.git(&["switch", "-q", "mine"]);
            repo.git(&["rebase", "-q", "main"])
        } else {
            merge(&repo, "mine")
        };
        let has = names(&repo, "HEAD");
        assert!(
            has.contains("T00005-mine.md") && !has.contains("T00004-mine.md"),
            "{did:?}"
        );
        assert!(
            did.err.contains("but the plan has errors") && did.err.contains("requirement cycle: T00001 -> T00002"),
            "{did:?}"
        );
        assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
        assert!(repo.run(&["check"]).refused().out.contains("requirement cycle"));
    }
}

// -- a branch that goes on with the old id --------------------------------------------------------

/// Mine was merged, and is T00005 on main. The branch goes on, where it's still T00004, and gives it a part.
fn goes_on(repo: &Repo) {
    both(repo);
    merge(repo, "mine");
    repo.git(&["switch", "-q", "mine"]);
    repo.made("T00006", "Part", "parent: T00004\n");
    repo.run(&["require", "T00002", "--on", "T00004"]).fine();
    let two = repo.read(".plan/tasks/000/T00002-x.md");
    repo.write(".plan/tasks/000/T00002-x.md", &(two + "\nSee T00004.\n"));
    repo.commit("Go on\n\nRefs: T00004");
}

fn followed(repo: &Repo, did: &Did) {
    let part = repo.read(".plan/tasks/000/T00006-part.md");
    assert!(part.contains("parent: T00005"), "{did:?}\n{part}");
    let two = repo.read(".plan/tasks/000/T00002-x.md");
    assert!(
        two.contains("requires:\n  - T00005\n") && two.contains("See T00005."),
        "{two}"
    );
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
    repo.run(&["check"]).fine();
}

#[test]
fn work_on_a_branch_follows_an_item_that_was_renumbered() {
    let repo = repo();
    goes_on(&repo);
    repo.git(&["switch", "-q", "main"]);
    let did = merge(&repo, "mine");
    assert!(did.err.contains("T00004 → T00005, in the merge commit"), "{did:?}");
    followed(&repo, &did);
}

#[test]
fn it_follows_when_main_is_merged_into_the_branch() {
    let repo = repo();
    goes_on(&repo);
    let did = merge(&repo, "main");
    followed(&repo, &did);
}

#[test]
fn it_follows_in_a_rebase() {
    let repo = repo();
    goes_on(&repo);
    let did = repo.git(&["rebase", "-q", "main"]);
    followed(&repo, &did);
    assert!(repo.git(&["log", "-1", "--format=%B"]).out.contains("Refs: T00005"));
}

/// A rebase leaves merges out, and with them the ids they settled: what was written before one means what it
/// did then, and what was written after means what it did after.
#[test]
fn it_follows_in_a_rebase_that_leaves_out_a_merge() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "early"]);
    repo.made("T00004", "Mine", "");
    repo.made("T00005", "Early", "parent: T00004\n");
    repo.commit("Early\n\nRefs: T00004");
    repo.git(&["switch", "-q", "-c", "late", "main"]);
    repo.made("T00004", "Other", "");
    repo.commit("Other");
    assert!(merge(&repo, "early").err.contains("T00004-mine.md → T00006"));
    repo.made("T00007", "Late", "parent: T00006\n");
    repo.commit("Late\n\nRefs: T00006");
    repo.git(&["switch", "-q", "main"]);
    repo.made("T00004", "Theirs", "");
    repo.commit("Theirs");
    repo.git(&["switch", "-q", "late"]);
    let did = repo.git(&["rebase", "-q", "main"]);
    let has = names(&repo, "HEAD");
    let mine = has
        .lines()
        .find(|n| n.contains("-mine.md"))
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .split('-')
        .next()
        .unwrap();
    for part in ["T00005-early", "T00007-late"] {
        let text = repo.read(&format!(".plan/tasks/000/{part}.md"));
        assert!(text.contains(&format!("parent: {mine}\n")), "{did:?}\n{text}");
    }
    assert_eq!(
        repo.git(&["log", "--format=%B", "main.."])
            .out
            .matches(&format!("Refs: {mine}"))
            .count(),
        2,
        "{did:?}"
    );
    repo.run(&["check"]).fine();
}

/// Where nothing settles it, as with the button on a web page, `check` says so until someone does.
#[test]
fn check_tells_work_that_a_merge_put_under_another_item() {
    let repo = plain();
    both(&repo);
    merge(&repo, "mine");
    repo.run(&["renumber", "T00004-mine.md"]).fine();
    repo.commit("Settle");
    repo.git(&["switch", "-q", "mine"]);
    repo.made("T00006", "Part", "parent: T00004\n");
    repo.commit("Go on");
    repo.git(&["switch", "-q", "main"]);
    merge(&repo, "mine");
    for _ in 0..2 {
        let said = repo.run(&["check"]).refused();
        let all = format!("{}{}", said.out, said.err);
        assert!(
            all.contains("is under T00004 \"Theirs\", but meant T00005 \"Mine\""),
            "{all}"
        );
        assert!(all.contains("hark move T00006 --to T00005"), "{all}");
    }
    repo.run(&["status", "in-progress", "T00006"]).fine();
    repo.run(&["check"]).refused(); // that settles nothing
    repo.run(&["move", "T00006", "--to", "T00005"]).fine();
    repo.run(&["check"]).fine();
}

/// The same of what an item requires.
#[test]
fn check_tells_what_a_merge_made_require_another_item() {
    let repo = plain();
    both(&repo);
    merge(&repo, "mine");
    repo.run(&["renumber", "T00004-mine.md"]).fine();
    repo.commit("Settle");
    repo.git(&["switch", "-q", "mine"]);
    repo.made("T00006", "Part", "");
    repo.run(&["require", "T00006", "--on", "T00004"]).fine();
    repo.commit("Go on");
    repo.git(&["switch", "-q", "main"]);
    merge(&repo, "mine");
    let said = repo.run(&["check"]).refused();
    let all = format!("{}{}", said.out, said.err);
    assert!(
        all.contains("requires T00004 \"Theirs\", but meant T00005 \"Mine\""),
        "{all}"
    );
    assert!(
        all.contains("hark require T00006 --on T00005, and hark unrequire T00006 --on T00004"),
        "{all}"
    );
    assert!(!all.contains("is under"), "{all}");
    repo.run(&["require", "T00006", "--on", "T00005"]).fine();
    repo.run(&["check"]).refused(); // it still requires the other
    repo.run(&["unrequire", "T00006", "--on", "T00004"]).fine();
    repo.run(&["check"]).fine();
}

#[test]
fn check_says_when_theres_too_little_history_to_tell() {
    let repo = plain();
    let from = format!("file://{}", repo.dir.path().display());
    repo.git(&["clone", "-q", "--depth", "1", &from, "shallow"]);
    let did: Did = repo
        .hark(&["check"])
        .current_dir(repo.path("shallow"))
        .output()
        .unwrap()
        .into();
    assert!(
        did.out.contains("only part of its history") || did.err.contains("only part of its history"),
        "{did:?}"
    );
    assert_eq!(did.code, 0);
}

// -- what history says ----------------------------------------------------------------------------

/// An item that was given another id inside a merge commit, and another again, has all that was said of it.
#[test]
fn an_item_keeps_its_commits_through_every_id_it_had() {
    let repo = repo();
    both(&repo);
    merge(&repo, "mine");
    repo.commit("Second\n\nRefs: T00005");
    assert!(repo.run(&["show", "T00005"]).fine().out.contains("Second")); // and what's been read is kept
    repo.run(&["renumber", "T00005", "--to", "T00009"]).fine();
    repo.commit("Third\n\nRefs: T00009");
    let all = |out: String| ["Make mine", "Second", "Third"].iter().all(|said| out.contains(said));
    assert!(all(repo.run(&["show", "T00009"]).fine().out));
    // It's read up to HEAD even if that has nothing to do with the plan.
    repo.write("a.txt", "1\n");
    repo.commit("Elsewhere");
    let head = repo.git(&["rev-parse", "HEAD"]).out;
    repo.run(&["show", "T00009"]).fine();
    assert!(
        std::fs::read_to_string(repo.path(".git/hark/names.txt"))
            .unwrap()
            .contains(&head)
    );
    // The same with nothing kept, and where what was read up to is gone.
    let kept = repo.path(".git/hark/names.txt");
    let text = std::fs::read_to_string(&kept).unwrap();
    std::fs::remove_file(&kept).unwrap();
    assert!(all(repo.run(&["show", "T00009"]).fine().out));
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), text);
    let lines: Vec<&str> = text.lines().collect();
    std::fs::write(&kept, [lines[0], &"1".repeat(40), ""].join("\n")).unwrap();
    assert!(all(repo.run(&["show", "T00009"]).fine().out));
}

/// Two items of one id, each finished by a commit that says so, and merged.
fn finished(repo: &Repo) {
    repo.git(&["switch", "-q", "-c", "mine"]);
    for (branch, title) in [("mine", "Mine"), ("main", "Theirs")] {
        repo.git(&["switch", "-q", branch]);
        repo.made("T00004", title, "");
        repo.commit(&format!("Make {title}"));
        repo.write(&format!("{title}.txt"), "x\n");
        repo.commit(&format!("Finish {title}\n\nFixes: T00004"));
    }
    merge(repo, "mine");
}

#[test]
fn a_commit_is_listed_for_the_item_it_meant() {
    let repo = repo();
    finished(&repo);
    let (theirs, mine) = (
        repo.run(&["show", "T00004"]).fine().out,
        repo.run(&["show", "T00005"]).fine().out,
    );
    assert!(
        theirs.contains("Finish Theirs") && !theirs.contains("Finish Mine"),
        "{theirs}"
    );
    assert!(
        mine.contains("Finish Mine") && !mine.contains("Finish Theirs"),
        "{mine}"
    );
    let since = repo.run(&["since", "HEAD~3", "--format", "json"]).fine().out;
    let report: serde_json::Value = serde_json::from_str(&since).unwrap();
    let count = |id: &str| {
        report["changes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap()["commits"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!((count("T00004"), count("T00005")), (2, 2), "{since}");
}

#[test]
fn an_item_that_got_another_id_is_the_same_item_since() {
    let repo = repo();
    both(&repo);
    repo.git(&["tag", "before", "mine"]);
    merge(&repo, "mine");
    let said = repo.run(&["since", "before"]).fine().out;
    assert!(
        said.contains("Theirs") && !said.contains("retitled") && !said.contains("Mine"),
        "{said}"
    );
}

#[test]
fn reverting_my_fix_leaves_someone_elses() {
    let repo = repo();
    finished(&repo);
    let mine = repo.git(&["log", "--format=%H", "--grep=Finish Mine"]).out;
    let did = repo.git(&["revert", "--no-edit", mine.trim()]);
    assert!(
        repo.read(".plan/tasks/000/T00004-theirs.md").contains("status: done"),
        "{did:?}"
    );
    assert!(
        repo.read(".plan/tasks/000/T00005-mine.md").contains("status: todo"),
        "{did:?}"
    );
    assert!(did.err.contains("T00005 is back"), "{did:?}");
}

/// What was done before a commit that says it finishes it isn't undone with that commit.
#[test]
fn a_revert_undoes_only_what_its_commit_did() {
    let repo = repo();
    repo.run(&["status", "done", "T00002"]).fine();
    repo.commit("By hand");
    repo.write("a.txt", "1\n");
    repo.commit("Again\n\nFixes: T00002");
    repo.git(&["revert", "--no-edit", "HEAD"]);
    assert!(repo.read(".plan/tasks/000/T00002-x.md").contains("status: done"));
}

#[test]
fn a_merged_branch_is_for_the_items_it_meant() {
    let repo = repo();
    repo.git(&["switch", "-q", "-c", "mine"]);
    repo.made("T00004", "Mine", "");
    repo.commit("Start mine\n\nStarts: T00004");
    repo.git(&["switch", "-q", "main"]);
    repo.made("T00004", "Theirs", "");
    repo.commit("Make theirs");
    let before = repo.run(&["branch"]).fine().out;
    assert!(!before.contains("Theirs"), "{before}");
    merge(&repo, "mine");
    let said = repo.run(&["check"]).fine();
    let all = format!("{}{}", said.out, said.err);
    assert!(
        all.contains("hark status done T00005") && !all.contains("hark status done T00004"),
        "{all}"
    );
}

/// A branch that only mentions an item, or that left work under it, or whose work was undone, says nothing of
/// whether it's done.
#[test]
fn done_is_asked_only_of_what_a_merged_branch_worked_on() {
    let repo = repo();
    repo.made("T00004", "Under", "parent: T00003\n");
    repo.commit("Under");
    repo.git(&["switch", "-q", "-c", "mine"]);
    repo.commit("Plan\n\nRefs: T00001\nStarts: T00003");
    repo.write("a.txt", "1\n");
    repo.commit("Fix\n\nFixes: T00002");
    repo.git(&["revert", "--no-edit", "HEAD"]);
    repo.git(&["switch", "-q", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "--no-edit", "mine"]);
    let said = repo.run(&["check"]).fine();
    assert!(!format!("{}{}", said.out, said.err).contains("has merged"), "{said:?}");
    // And everything that shows branches agrees.
    for args in [
        &["branch", "--all"][..],
        &["show", "T00001", "T00002", "T00003"],
        &["standup", "--team"],
    ] {
        let said = repo.run(args).fine().out;
        assert!(
            !said.contains("done?") && !said.contains("status done"),
            "{args:?}: {said}"
        );
    }
}

// -- changing a commit ----------------------------------------------------------------------------

#[test]
fn a_corrected_trailer_puts_the_wrong_item_back() {
    let repo = repo();
    let status = |id: &str| repo.read(&format!(".plan/tasks/000/{id}-x.md"));
    repo.write("a.txt", "1\n");
    repo.commit("Work\n\nFixes: T00002");
    let did = repo.git(&["commit", "-q", "--amend", "-m", "Work\n\nFixes: T00003"]);
    assert!(did.err.contains("T00002 is back to todo"), "{did:?}");
    assert!(status("T00002").contains("status: todo") && status("T00003").contains("status: done"));
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
    assert!(!repo.git(&["show", "--stat", "--format="]).out.contains("T00002-x.md"));
    // The same again, with other words, changes nothing.
    repo.git(&["commit", "-q", "--amend", "-m", "Better\n\nFixes: T00003"]);
    assert!(status("T00003").contains("status: done"));
    // And with none, that one goes back too.
    repo.git(&["commit", "-q", "--amend", "-m", "Work"]);
    assert!(status("T00003").contains("status: todo"));
}

#[test]
fn a_fix_added_by_rewording_is_told() {
    let repo = repo();
    repo.write("a.txt", "1\n");
    repo.commit("Work");
    let did: Did = repo
        .command("git")
        .args(["rebase", "-i", "HEAD~"])
        .env("GIT_SEQUENCE_EDITOR", "sed -i.bak s/^pick/reword/")
        .env("GIT_EDITOR", "printf 'Work\\n\\nFixes: T00002\\n' >")
        .output()
        .unwrap()
        .into();
    assert_eq!(did.code, 0, "{did:?}");
    let is_done = repo.read(".plan/tasks/000/T00002-x.md").contains("status: done");
    assert!(is_done || did.err.contains("hark status done T00002"), "{did:?}");
}

// -- the archive ----------------------------------------------------------------------------------

/// Archived on one branch, while another puts work under it: it can be had back.
#[test]
fn an_archived_tree_with_open_work_under_it_comes_back() {
    let repo = plain();
    repo.item(
        "T00004",
        "title: Goal\nkind: milestone\nstatus: done\nfinished: 2026-01-02",
        "",
    );
    repo.commit("Goal");
    repo.git(&["switch", "-q", "-c", "mine"]);
    repo.made("T00005", "Late", "parent: T00004\n");
    repo.commit("Late");
    repo.git(&["switch", "-q", "main"]);
    repo.run(&["archive", "T00004"]).fine();
    repo.commit("Archive");
    merge(&repo, "mine");
    repo.run(&["check"]).refused();
    let said = repo.run(&["unarchive", "T00004"]).fine();
    assert!(
        format!("{}{}", said.out, said.err).contains("T00004: in progress again"),
        "{said:?}"
    );
    let goal = repo.read(".plan/tasks/000/T00004-x.md");
    assert!(
        goal.contains("status: in-progress") && !goal.contains("finished:"),
        "{goal}"
    );
    repo.run(&["check"]).fine();
}

/// Git's settings say whether it keeps them.
#[test]
fn notes_stay_with_a_commit_that_gets_another_id_in_it() {
    let repo = repo();
    both(&repo);
    repo.git(&["config", "notes.rewriteRef", "refs/notes/*"]);
    repo.git(&["switch", "-q", "mine"]);
    repo.git(&["notes", "add", "-m", "Looked at"]);
    let did = repo.git(&["rebase", "-q", "main"]);
    assert!(did.err.contains("rewrote 1 rebased commit"), "{did:?}");
    assert_eq!(repo.git(&["notes", "show"]).out, "Looked at\n");
}

#[test]
fn the_tag_that_was_merged_stays_in_the_merge() {
    let repo = repo();
    both(&repo);
    // Git keeps the whole of a tag that's signed. This isn't a real signature, and git doesn't mind.
    let tip = repo.git(&["rev-parse", "mine"]).out;
    let tag = format!(
        "object {}\ntype commit\ntag v1\ntagger Ana <ana@example.com> 1700000000 +0000\n\nOne\n-----BEGIN PGP SIGNATURE-----\n\nabc\n-----END PGP SIGNATURE-----\n",
        tip.trim()
    );
    repo.write(".git/tag", &tag);
    let sha = repo.git(&["hash-object", "-t", "tag", "-w", ".git/tag"]).out;
    repo.git(&["update-ref", "refs/tags/v1", sha.trim()]);
    let did = merge(&repo, "v1");
    assert!(did.err.contains("in the merge commit"), "{did:?}");
    let held = repo.git(&["cat-file", "commit", "HEAD"]).out;
    assert!(
        held.contains("\nmergetag object ") && held.contains("\n -----END PGP SIGNATURE-----\n"),
        "{held}"
    );
    repo.git(&["fsck", "--strict"]);
    repo.run(&["check"]).fine();
}

/// Made again here, it would be another than the one on the branch that has it.
#[test]
fn a_merge_that_was_made_elsewhere_stays_as_it_is() {
    let repo = repo();
    both(&repo);
    repo.git(&["switch", "-q", "-c", "joined"]);
    repo.git(&["-c", "core.hooksPath=/dev/null", "merge", "-q", "--no-edit", "mine"]);
    let made = repo.git(&["rev-parse", "HEAD"]).out;
    repo.git(&["switch", "-q", "main"]);
    let did = merge(&repo, "joined");
    assert_eq!(repo.git(&["rev-parse", "HEAD"]).out, made);
    assert!(
        did.err.contains("still has the old ids (it was made elsewhere)"),
        "{did:?}"
    );
    repo.run(&["check"]).fine();
}
