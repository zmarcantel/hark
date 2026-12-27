//! Each item is started by one at a time, in whichever of a clone's worktrees they work.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

use common::{Did, Repo};

/// A plan with so many items, committed, that ana works on.
fn plan(items: usize) -> Repo {
    let repo = Repo::with_git();
    repo.write(
        ".plan/people.yml",
        "ana: {emails: [ana@example.com]}\nben: {emails: [ben@example.com]}\n",
    );
    for n in 1..=items {
        repo.task(&format!("T{n:05}"));
    }
    repo.commit("Plan");
    repo
}

/// Another worktree, on a branch of its own.
fn worktree(repo: &Repo, name: &str) -> PathBuf {
    let path = repo.path(&format!(
        "../{}-{name}",
        repo.path("").file_name().unwrap().to_string_lossy()
    ));
    repo.git(&["worktree", "add", "-q", "-b", name, path.to_str().unwrap()]);
    path
}

struct Trees<'r>(&'r Repo, Vec<PathBuf>);

impl Drop for Trees<'_> {
    fn drop(&mut self) {
        for path in &self.1 {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

impl<'r> Trees<'r> {
    fn new(repo: &'r Repo, names: &[&str]) -> Trees<'r> {
        Trees(repo, names.iter().map(|n| worktree(repo, n)).collect())
    }

    /// Run it in one of them.
    fn run(&self, n: usize, program: &str, args: &[&str]) -> Did {
        let mut command = if program == "hark" {
            self.0.hark(args)
        } else {
            self.0.command(program)
        };
        if program != "hark" {
            command.args(args);
        }
        command.current_dir(&self.1[n]).output().unwrap().into()
    }

    fn hark(&self, n: usize, args: &[&str]) -> Did {
        self.run(n, "hark", args)
    }

    fn commit(&self, n: usize, message: &str) {
        self.run(n, "git", &["add", "-A"]).fine();
        self.run(n, "git", &["commit", "-q", "-m", message]).fine();
    }
}

const TAKE: [&str; 4] = ["next", "--take", "--fields", "id"];

/// The id that was given out, if any was.
fn taken(did: &Did) -> Option<String> {
    let id = did.out.split('"').find(|w| w.starts_with("T0")).map(str::to_owned);
    assert_eq!(did.code, if id.is_some() { 0 } else { 3 }, "{did:?}");
    id
}

#[test]
fn it_starts_the_first_and_says_when_there_are_none() {
    let repo = plan(2);
    let did = repo.run(&["next", "--take"]).fine();
    assert!(
        did.out
            .starts_with("T00001: status todo → in-progress, assigned to ana\n\n"),
        "{did:?}"
    );
    assert!(did.out.contains(".plan/tasks/000/T00001-x.md"), "{did:?}");
    assert_eq!(taken(&repo.run(&TAKE)).as_deref(), Some("T00002"));
    let did = repo.run(&["next", "--take"]);
    assert_eq!((did.code, did.out.as_str()), (3, ""), "{did:?}");
    assert!(did.err.contains("nothing is ready that nobody has"), "{did:?}");
    assert_eq!(taken(&repo.run(&TAKE)), None);
}

#[test]
fn what_it_takes_can_be_narrowed_and_a_mistake_takes_nothing() {
    let repo = plan(2);
    repo.item("T00003", "title: B\nkind: task\nstatus: todo\nassignees: [ben]", "");
    repo.item("T00004", "title: L\nkind: task\nstatus: todo\nlabels: [io]", "");
    let before = repo.files();
    for wrong in [
        &["--label", "oi"][..],
        &["--where", "status:tood"],
        &["--for", "zed"],
        &["-n", "2"],
    ] {
        let did = repo.run(&[&["next", "--take"], wrong].concat());
        assert!(did.code != 0 && did.code != 3, "{did:?}");
    }
    assert!(repo.files() == before);
    assert_eq!(
        taken(&repo.run(&[&TAKE[..], &["--label", "io"]].concat())).as_deref(),
        Some("T00004")
    );
    // It's Ben's, so it's not to be had, even by asking for his.
    assert_eq!(taken(&repo.run(&[&TAKE[..], &["--for", "ben"]].concat())), None);
}

/// Many at once, in several worktrees, two of them in one: each item is given out once, and none is missed.
#[test]
fn none_is_given_out_twice() {
    const ITEMS: usize = 40;
    let repo = plan(ITEMS);
    let trees = Trees::new(&repo, &["one", "two", "three", "four"]);
    let asked = AtomicUsize::new(0);
    let mut all: Vec<String> = thread::scope(|scope| {
        let workers: Vec<_> = (0..8)
            .map(|n| {
                let (trees, asked) = (&trees, &asked);
                scope.spawn(move || {
                    let mut mine = Vec::new();
                    while let Some(id) = taken(&trees.hark(n % 4, &TAKE)) {
                        mine.push(id);
                        // Some commit as they go, and what one has is then on its branch.
                        if n < 4 && asked.fetch_add(1, Ordering::Relaxed) % 3 == 0 {
                            let _ = trees.run(n % 4, "git", &["commit", "-qam", "Work"]);
                        }
                    }
                    mine
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    all.sort();
    let each: BTreeSet<&String> = all.iter().collect();
    assert_eq!((all.len(), each.len()), (ITEMS, ITEMS), "{all:?}");
}

/// Started by hand, by a branch, or by a commit, it's the same.
#[test]
fn what_another_worktree_has_is_refused() {
    let repo = plan(5);
    let trees = Trees::new(&repo, &["one", "two"]);
    trees.hark(0, &["status", "in-progress", "T1"]).fine();
    let path = std::fs::canonicalize(&trees.1[0]).unwrap();
    let why = format!(
        "T00001 is in progress in another worktree, {} (branch one), since 20",
        path.display()
    );
    let before = trees.run(1, "git", &["status", "--porcelain"]);
    let did = trees.hark(1, &["status", "in-progress", "T1", "T2"]).refused();
    assert!(
        did.err.contains(&why) && did.err.contains("status in-progress --force T00001"),
        "{did:?}"
    );
    let did = trees.hark(1, &["branch", "T1"]).refused();
    assert!(
        did.err.contains(&why) && did.err.contains("branch --force T00001"),
        "{did:?}"
    );
    // Not a branch either.
    assert!(!repo.git(&["branch"]).out.contains("T00001"));
    assert_eq!(trees.run(1, "git", &["status", "--porcelain"]).out, before.out);
    // It isn't ready there, and it's said where it is.
    let next = trees.hark(1, &["next"]).fine().out;
    assert!(next.contains("Ready (4)") && next.contains("started on one"), "{next}");
    // By a commit.
    trees.hark(1, &["hooks", "install"]).fine();
    let did = trees
        .run(1, "git", &["commit", "--allow-empty", "-qm", "x\n\nStarts: T00001"])
        .refused();
    assert!(did.err.contains(&why), "{did:?}");
    trees
        .run(1, "git", &["commit", "--allow-empty", "-qm", "x\n\nStarts: T00002"])
        .fine();
    let did = trees.hark(0, &["status", "in-progress", "T2"]).refused();
    assert!(did.err.contains("(branch two)"), "{did:?}");
    // Meant: and from then on it's in progress here too.
    trees.hark(1, &["status", "in-progress", "--force", "T1"]).fine();
    assert!(
        trees
            .hark(1, &["status", "in-progress", "T1"])
            .fine()
            .out
            .contains("no change")
    );
    trees.run(1, "git", &["commit", "-qam", "y\n\nStarts: T00001"]).fine();
    // One's own is gone on with.
    assert!(
        trees
            .hark(0, &["status", "in-progress", "T1"])
            .fine()
            .out
            .contains("no change")
    );
}

#[test]
fn it_can_be_had_again_once_it_was_given_up() {
    let repo = plan(1);
    let trees = Trees::new(&repo, &["one", "two"]);
    let is_free = |free: bool| {
        let did = trees.hark(1, &["status", "in-progress", "T1", "--dry-run"]);
        assert_eq!(did.code == 0, free, "{did:?}");
    };
    trees.hark(0, &["status", "in-progress", "T1"]).fine();
    is_free(false);
    trees.hark(0, &["status", "todo", "T1"]).fine();
    is_free(true);
    // Handed off or finished there, it's no less begun, committed or not.
    trees.hark(0, &["status", "handed-off", "T1", "--assign", "ana"]).fine();
    is_free(false);
    trees.hark(0, &["status", "done", "T1"]).fine();
    is_free(false);
    trees.commit(0, "Done");
    let did = trees.hark(1, &["status", "in-progress", "T1"]).refused();
    assert!(
        did.err.contains("is finished in another worktree") && did.err.contains("isn't here yet"),
        "{did:?}"
    );
    assert_eq!(taken(&trees.hark(1, &TAKE)), None);
    // Merged, and then to be done again: what that worktree still says is from before.
    trees.run(1, "git", &["merge", "-q", "one"]).fine();
    trees.hark(1, &["status", "todo", "T1"]).fine();
    is_free(true);
}

#[test]
fn a_worktree_thats_gone_has_nothing() {
    let repo = plan(2);
    let trees = Trees::new(&repo, &["one", "two"]);
    for n in ["T1", "T2"] {
        trees.hark(0, &["status", "in-progress", n]).fine();
    }
    assert_eq!(taken(&trees.hark(1, &TAKE)), None);
    // Only deleted, as people do, and git still lists it.
    std::fs::remove_dir_all(&trees.1[0]).unwrap();
    assert_eq!(taken(&trees.hark(1, &TAKE)).as_deref(), Some("T00001"));
    repo.git(&["worktree", "prune"]);
    assert_eq!(taken(&trees.hark(1, &TAKE)).as_deref(), Some("T00002"));
}

/// As where agents have theirs, under the main one.
#[test]
fn one_worktree_can_be_inside_another() {
    let repo = plan(2);
    let inner = repo.path("trees/inner");
    repo.git(&["worktree", "add", "-q", "-b", "inner", inner.to_str().unwrap()]);
    let trees = Trees(&repo, vec![repo.path(""), inner]);
    assert_eq!(taken(&trees.hark(0, &TAKE)).as_deref(), Some("T00001"));
    assert_eq!(taken(&trees.hark(1, &TAKE)).as_deref(), Some("T00002"));
    trees.hark(1, &["status", "in-progress", "T1"]).refused();
    trees.hark(0, &["status", "in-progress", "T2"]).refused();
}

#[test]
fn what_someone_else_has_is_refused() {
    let repo = plan(1);
    repo.item("T00002", "title: Bens\nkind: task\nstatus: todo\nassignees: [ben]", "");
    repo.commit("Ben's");
    let did = repo.run(&["status", "in-progress", "T2"]).refused();
    assert!(
        did.err.contains("T00002 is assigned to ben; to start it all the same"),
        "{did:?}"
    );
    repo.run(&["branch", "T2"]).refused();
    repo.run(&["hooks", "install"]).fine();
    let commit = |who: &str| -> Did {
        let who = format!("X <{who}@example.com>");
        let mut git = repo.command("git");
        git.args([
            "commit",
            "-q",
            "--allow-empty",
            "--author",
            &who,
            "-m",
            "x\n\nStarts: T00002",
        ]);
        git.output().unwrap().into()
    };
    let did = commit("ana").refused();
    assert!(did.err.contains("is assigned to ben"), "{did:?}");
    commit("ben").fine();
    let did = repo.run(&["status", "in-progress", "T2"]).refused();
    assert!(did.err.contains("T00002 is in progress already, by ben"), "{did:?}");
    let did = repo.run(&["status", "done", "T1", "--force"]);
    assert!(
        did.code != 0 && did.err.contains("--force is for starting items"),
        "{did:?}"
    );
}

/// One that's stopped partway has the item or it doesn't, and nobody waits for it, nor is given what it has.
#[test]
fn one_thats_killed_leaves_nothing_behind() {
    const ITEMS: usize = 24;
    let repo = plan(ITEMS);
    let trees = Trees::new(&repo, &["one", "two"]);
    for n in 0..20_u64 {
        let mut hark = repo.hark(&TAKE);
        hark.current_dir(&trees.1[usize::from(n % 2 == 0)]);
        let mut child = hark
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        thread::sleep(std::time::Duration::from_millis(n * 6));
        let _ = child.kill();
        child.wait().unwrap();
    }
    for n in [0, 1] {
        while taken(&trees.hark(n, &TAKE)).is_some() {}
    }
    for item in 1..=ITEMS {
        let begun = trees.1.iter().filter(|tree| {
            let file = tree.join(format!(".plan/tasks/000/T{item:05}-x.md"));
            std::fs::read_to_string(file).unwrap().contains("status: in-progress")
        });
        assert_eq!(begun.count(), 1, "T{item:05}");
    }
}
