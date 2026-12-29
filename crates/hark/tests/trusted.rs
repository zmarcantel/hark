//! Whose word counts when a branch says that an item was started: only that of someone the project trusts, which is
//! told by where a commit came from, and never by the name or the email that's in it.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Did, Repo};
use serde_json::{Value, json};

/// The project's repository in `hub.git`, a stranger's fork in `fork.git`, and your clone of the first in `me`. The
/// stranger has started all there is in one commit, by the name and the email that you have: it's `pull/12` in the hub.
struct Place(Repo);

const ALL: [&str; 3] = ["T00001", "T00002", "T00003"];

impl Place {
    fn new() -> Place {
        let repo = Repo::with_git();
        repo.write(".gitignore", "gitconfig\n*.git\nme\ntwo\n");
        repo.write(".plan/people.yml", "ana:\n  emails: [ana@example.com]\n");
        for (id, name) in ALL.into_iter().zip(["queue", "retry", "limit"]) {
            let front = format!("id: {id}\ntitle: Item {id}\nkind: task\nstatus: todo");
            let path = format!(".plan/tasks/000/{id}-{name}.md");
            repo.write(&path, &format!("---\n{front}\n---\n\n# {id}: Item {id}\n"));
        }
        repo.commit("The plan");
        for bare in ["hub.git", "fork.git"] {
            repo.git(&["clone", "-q", "--bare", ".", bare]);
        }
        repo.git(&["clone", "-q", "hub.git", "me"]);
        repo.git(&["switch", "-q", "-c", "evil"]);
        repo.run(&["status", "in-progress", "T1", "T2", "T3"]).fine();
        repo.git(&["add", "-A"]);
        // Not in the same second as what you do next, or it's as good as a copy of that.
        repo.git(&["commit", "-q", "-m", "Fix a typo", "--date", "2026-01-02T03:04:05Z"]);
        repo.git(&["push", "-q", "hub.git", "evil:refs/pull/12/head"]);
        repo.git(&["push", "-q", "fork.git", "evil"]);
        Place(repo)
    }

    fn git(&self, args: &[&str]) -> Did {
        self.0.git(&[&["-C", "me"], args].concat())
    }

    fn hark(&self, args: &[&str]) -> Did {
        let mut command = self.0.hark(args);
        command.current_dir(self.0.path("me")).output().unwrap().into()
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    /// Start this on a branch of your own from main, and go back.
    fn start(&self, branch: &str, id: &str) {
        self.git(&["switch", "-q", "-c", branch, "main"]);
        self.hark(&["status", "in-progress", id]).fine();
        self.commit("Begin");
        self.git(&["switch", "-q", "main"]);
    }

    fn next(&self) -> Value {
        serde_json::from_str(&self.hark(&["next", "--format", "json"]).fine().out).unwrap()
    }

    /// What's ready, by what a script is told.
    fn ready(&self) -> Vec<String> {
        let next = self.next();
        let ready = next["ready"].as_array().unwrap();
        ready.iter().map(|i| i["id"].as_str().unwrap().to_owned()).collect()
    }

    #[track_caller]
    fn holds_up(&self, held: &[&str]) {
        let free: Vec<&str> = ALL.into_iter().filter(|id| !held.contains(id)).collect();
        assert_eq!(self.ready(), free, "{}", self.hark(&["next"]).out);
        // Also once what was found is remembered.
        assert_eq!(self.ready(), free);
    }
}

#[test]
fn a_strangers_branch_holds_up_nothing_however_it_came() {
    let ways: [(&str, &[&[&str]]); 6] = [
        ("pr-12", &[&["fetch", "-q", "origin", "pull/12/head:pr-12"]]),
        (
            "pr-12",
            &[
                &["fetch", "-q", "origin", "pull/12/head"],
                &["switch", "-q", "-c", "pr-12", "FETCH_HEAD"],
                &["switch", "-q", "main"],
            ],
        ),
        (
            "pr-12",
            &[
                &["switch", "-q", "-c", "pr-12"],
                &["pull", "-q", "origin", "pull/12/head"],
                &["switch", "-q", "main"],
            ],
        ),
        (
            "villain/evil",
            &[
                &["remote", "add", "villain", "../fork.git"],
                &["fetch", "-q", "villain"],
            ],
        ),
        (
            "origin/pr/12",
            &[
                &[
                    "config",
                    "--add",
                    "remote.origin.fetch",
                    "+refs/pull/*/head:refs/remotes/origin/pr/*",
                ],
                &["fetch", "-q", "origin"],
            ],
        ),
        // The same once, with nothing in the settings to tell of it.
        (
            "origin/pr/12",
            &[&["fetch", "-q", "origin", "+refs/pull/*/head:refs/remotes/origin/pr/*"]],
        ),
    ];
    for (name, way) in ways {
        let place = Place::new();
        way.iter().for_each(|args| drop(place.git(args)));
        place.holds_up(&[]);
        // It's said all the same, by each view.
        let next = place.next();
        assert_eq!(next["ready"][0]["maybe_started_on"], json!([name]), "{way:?}: {next}");
        assert!(next["ready"][0].get("started_on").is_none(), "{way:?}: {next}");
        for args in [&["next"][..], &["list"], &["show", "T1"]] {
            let text = place.hark(args).fine().out;
            let line = text.lines().find(|l| l.contains("T00001")).unwrap();
            let said = format!("ready  maybe started on {name}");
            assert!(line.contains(&said), "{way:?} {args:?}: {text}");
        }
        let why = "not known to be the project's or yours";
        assert!(place.hark(&["show", "T1"]).out.contains(why), "{way:?}");
        assert!(place.hark(&["branch"]).out.contains(why), "{way:?}");
        let took = place.hark(&["next", "--take"]).fine();
        assert!(took.out.contains("T00001"), "{took:?}");
    }
}

/// Neither by its hash, which says nothing of where it's from, nor under a name that says what it's for.
#[test]
fn nor_does_one_by_its_hash_or_its_name() {
    let place = Place::new();
    place.git(&["fetch", "-q", "origin", "pull/12/head"]);
    let sha = place.git(&["rev-parse", "FETCH_HEAD"]).out;
    place.git(&["branch", "T00002-x", sha.trim()]);
    place.git(&["branch", "again", sha.trim()]);
    place.holds_up(&[]);
    // One line, however many there are.
    let text = place.hark(&["next"]).fine().out;
    assert!(
        text.contains("maybe started on") && text.contains("and 1 more"),
        "{text}"
    );
    // What you put on top of theirs is yours, and what's under it isn't.
    place.git(&["switch", "-q", "again"]);
    place.commit("Put it right\n\nStarts: T00003");
    place.git(&["switch", "-q", "main"]);
    place.holds_up(&["T00003"]);
}

#[test]
fn your_own_counts_before_and_after_a_rebase() {
    let place = Place::new();
    place.start("mine", "T1");
    place.holds_up(&["T00001"]);
    place.commit("Something else");
    place.git(&["switch", "-q", "mine"]);
    place.git(&["rebase", "-q", "main"]);
    place.git(&["commit", "-q", "--amend", "-m", "Begin, said better"]);
    place.git(&["switch", "-q", "main"]);
    place.holds_up(&["T00001"]);
    // With nothing remembered of it either.
    std::fs::remove_dir_all(place.0.path("me/.git/hark")).unwrap();
    place.holds_up(&["T00001"]);
    // Nor does it stop being yours by being picked elsewhere.
    place.git(&["switch", "-q", "-c", "other"]);
    place.git(&["cherry-pick", "mine"]);
    place.git(&["switch", "-q", "main"]);
    place.git(&["branch", "-q", "-D", "mine"]);
    place.holds_up(&["T00001"]);
}

#[test]
fn a_strangers_that_you_rebased_is_still_theirs() {
    let place = Place::new();
    place.git(&["fetch", "-q", "origin", "pull/12/head:pr-12"]);
    place.commit("Something else");
    place.git(&["switch", "-q", "pr-12"]);
    place.git(&["rebase", "-q", "main"]);
    place.git(&["commit", "-q", "--amend", "-m", "Fix a typo, said better"]);
    place.git(&["switch", "-q", "main"]);
    place.holds_up(&[]);
}

/// Everyone can see when you made a commit, and make another with the same name, email, and time.
#[test]
fn a_strangers_that_copies_one_of_yours_is_still_theirs() {
    let place = Place::new();
    place.start("mine", "T1");
    let when = place.git(&["log", "-1", "--format=%ad", "--date=raw"]).out;
    place
        .0
        .git(&["commit", "-q", "--amend", "--no-edit", "--date", when.trim()]);
    place.0.git(&["push", "-q", "-f", "hub.git", "evil:refs/pull/12/head"]);
    place.git(&["fetch", "-q", "origin", "pull/12/head:pr-12"]);
    place.git(&["switch", "-q", "pr-12"]);
    place.git(&["rebase", "-q", "main"]);
    place.git(&["switch", "-q", "main"]);
    // What yours did start is all that the copy can say.
    place.holds_up(&["T00001"]);
}

/// Pushing to the project's repository takes permission, whoever a commit says made it.
#[test]
fn what_the_projects_own_remote_has_counts() {
    let place = Place::new();
    place.0.git(&["switch", "-q", "-c", "bens", "main"]);
    place.0.run(&["status", "in-progress", "T2"]).fine();
    place.0.commit("Ben begins");
    place.0.git(&["push", "-q", "hub.git", "bens"]);
    place.git(&["fetch", "-q"]);
    place.holds_up(&["T00002"]);
    // The same through a branch here, with work of yours on it.
    place.git(&["switch", "-q", "bens"]);
    place.commit("Go on");
    place.git(&["switch", "-q", "main"]);
    place.holds_up(&["T00002"]);
    // And a stranger's counts from when someone who may push has pushed it.
    place.git(&["fetch", "-q", "origin", "pull/12/head:pr-12"]);
    place.holds_up(&["T00002"]);
    place.git(&["push", "-q", "origin", "pr-12:taken-in"]);
    place.holds_up(&ALL);
}

/// In a clone of your fork, the remote that your main follows is the project's.
#[test]
fn the_remote_that_main_follows_is_the_projects_too() {
    let place = Place::new();
    place.0.git(&["switch", "-q", "-c", "bens", "main"]);
    place.0.run(&["status", "in-progress", "T2"]).fine();
    place.0.commit("Ben begins");
    place.0.git(&["push", "-q", "hub.git", "bens"]);
    place.git(&["remote", "rename", "origin", "upstream"]);
    place.git(&["remote", "add", "origin", "../fork.git"]);
    place.git(&["fetch", "-q", "upstream"]);
    place.holds_up(&["T00002"]);
}

/// A checkout may be a stranger's, and its settings theirs.
#[test]
fn a_branch_cant_choose_what_counts_as_main() {
    let place = Place::new();
    place.start("mine", "T1");
    place.git(&["remote", "add", "villain", "../fork.git"]);
    place.git(&["fetch", "-q", "villain"]);
    let measured = |main: &str| {
        let said = place.hark(&["branch", "--all"]).fine().out;
        assert!(said.contains(&format!("measured from {main}\n")), "{main}: {said}");
    };
    let set = |under: &str, main: &str| {
        let text = format!("random_length: 0\nbranches: {{main: {main}}}\n");
        place.0.write(&format!("{under}.plan/config.yml"), &text);
    };
    for (n, theirs) in ["villain/evil", "no-such-branch"].into_iter().enumerate() {
        let name = format!("settings-{n}");
        place.0.git(&["switch", "-q", "-c", &name, "main"]);
        set("", theirs);
        place.0.git(&["add", "-A"]);
        let when = "2026-01-02T03:04:05Z";
        place.0.git(&["commit", "-q", "-m", "Settings", "--date", when]);
        place.git(&["fetch", "-q", "../", &format!("{name}:{name}")]);
        place.git(&["switch", "-q", &name]);
        measured("origin/main");
        place.holds_up(&["T00001"]);
        place.git(&["switch", "-q", "main"]);
    }
    // One that you name is, before it's committed and after.
    place.git(&["branch", "develop"]);
    set("me/", "develop");
    measured("develop");
    place.commit("Settings");
    measured("develop");
    place.git(&["reset", "-q", "--hard", "origin/main"]);
    // So is one that the project has.
    place.git(&["push", "-q", "origin", "main:develop"]);
    set("me/", "origin/develop");
    measured("origin/develop");
}

/// Another worktree with a stranger's branch checked out has nothing of its own until someone changes it there.
#[test]
fn a_worktree_with_a_strangers_branch_has_started_nothing() {
    let place = Place::new();
    place.git(&["fetch", "-q", "origin", "pull/12/head:pr-12"]);
    for how in [&["pr-12"][..], &["--detach", "pr-12"]] {
        let args = [&["worktree", "add", "-q", "../two"], how].concat();
        // The branch comes after where it's put, and --detach before.
        let args = if how.len() == 2 {
            vec!["worktree", "add", "-q", "--detach", "../two", "pr-12"]
        } else {
            args
        };
        place.git(&args);
        place.holds_up(&[]);
        place.hark(&["status", "in-progress", "T3", "--dry-run"]).fine();
        place.git(&["worktree", "remove", "--force", "../two"]);
    }
    place.git(&["worktree", "add", "-q", "--detach", "../two", "main"]);
    let two = |args: &[&str]| -> Did {
        let mut command = place.0.hark(args);
        command.current_dir(place.0.path("two")).output().unwrap().into()
    };
    two(&["status", "in-progress", "T2"]).fine();
    place.holds_up(&["T00002"]);
    place.0.git(&["-C", "two", "commit", "-qam", "Begin"]);
    place.holds_up(&["T00002"]);
    place.hark(&["status", "in-progress", "T2"]).refused();
}
