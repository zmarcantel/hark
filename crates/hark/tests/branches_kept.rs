//! What's kept of branches, against reading them all again.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::fmt::Write as _;

use common::{Did, Repo};
use serde_json::Value;

/// The same numbers each time, so that one that fails does so again.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 11).unwrap() % sides
    }
}

struct Wild {
    repo: Repo,
    dice: Dice,
    branches: Vec<String>,
    made: usize,
    commits: usize,
    /// What was done, to say when it goes wrong.
    done: Vec<String>,
}

const KEPT: &str = ".git/hark/branches.json";
const STATUSES: [&str; 4] = ["todo", "in-progress", "done", "dropped"];

impl Wild {
    fn new(seed: u64) -> Wild {
        let repo = Repo::with_git();
        for n in 1..=5 {
            repo.task(&format!("T{n:05X}"));
        }
        repo.commit("The plan");
        Wild {
            repo,
            dice: Dice(seed),
            branches: Vec::new(),
            made: 0,
            commits: 0,
            done: Vec::new(),
        }
    }

    /// Whether git did it. What conflicts is given up.
    fn git(&mut self, args: &[&str]) -> bool {
        self.done.push(args.join(" "));
        let did = self.repo.command("git").args(args).output().unwrap();
        did.status.success()
    }

    fn on_main(&mut self) {
        assert!(self.git(&["switch", "-q", "main"]));
    }

    fn commit(&mut self) {
        self.commits += 1;
        self.repo.write(&format!("f{}", self.commits), "x");
        let id = format!("T{:05X}", 1 + self.dice.roll(5));
        if self.dice.roll(3) == 0 {
            let status = STATUSES[self.dice.roll(4)];
            let front = format!("title: Item {id}\nkind: task\nstatus: {status}");
            self.repo.item(&id, &front, "");
        }
        let trailer = ["Refs", "Starts", "Fixes", "Other"][self.dice.roll(4)];
        self.git(&["add", "-A"]);
        let message = format!("c{}\n\n{trailer}: {id}", self.commits);
        assert!(self.git(&["commit", "-q", "-m", &message]));
    }

    /// Something that people do to a repository.
    fn step(&mut self) {
        let what = self.dice.roll(if self.branches.is_empty() { 2 } else { 14 });
        let one = self.dice.roll(self.branches.len().max(1));
        let branch = self.branches.get(one).cloned().unwrap_or_default();
        match what {
            0 => self.commit(),
            1 | 2 => {
                self.made += 1;
                let mut name = format!("b{}", self.made);
                if self.dice.roll(3) == 0 {
                    write!(name, "-T{:05X}", 1 + self.dice.roll(5)).unwrap();
                }
                // From main, or from another.
                let from = if what == 1 || self.dice.roll(2) == 0 {
                    "main"
                } else {
                    &branch
                };
                self.git(&["switch", "-q", "-c", &name, from]);
                (0..self.dice.roll(4)).for_each(|_| self.commit());
                self.branches.push(name);
            }
            3 | 4 => {
                self.git(&["switch", "-q", &branch]);
                self.commit();
            }
            5 | 6 => drop(self.git(&["merge", "-q", "--no-edit", &branch]) || self.git(&["merge", "--abort"])),
            7 => {
                // Not all of it.
                let some = format!("{branch}~1");
                let _ = self.git(&["merge", "-q", "--no-edit", &some]) || self.git(&["merge", "--abort"]);
            }
            8 => {
                if !(self.git(&["merge", "-q", "--squash", &branch]) && self.git(&["commit", "-q", "-m", "Squashed"])) {
                    self.git(&["reset", "-q", "--hard"]);
                }
            }
            9 => drop(self.git(&["rebase", "-q", "main", &branch]) || self.git(&["rebase", "--abort"])),
            10 => {
                self.git(&["switch", "-q", &branch]);
                let _ = self.git(&["merge", "-q", "--no-edit", "main"]) || self.git(&["merge", "--abort"]);
            }
            11 => drop(self.git(&["reset", "-q", "--hard", "HEAD~1"])), // main is rewritten
            12 => {
                self.git(&["switch", "-q", &branch]);
                self.git(&["reset", "-q", "--hard", "HEAD~1"]);
            }
            _ => {
                self.git(&["branch", "-q", "-D", &branch]);
                self.branches.remove(one);
            }
        }
        self.on_main();
    }

    fn look(&self) -> (Value, String) {
        let said = |args: &[&str]| self.repo.run(args).fine().out;
        let told = said(&["branch", "--all"]) + &said(&["list", "--format", "json"]);
        let mut kept: Value = serde_json::from_str(&self.repo.read(KEPT)).unwrap();
        // One that's gone is forgotten when something else is learnt.
        if self.branches.is_empty() {
            return (Value::Null, told);
        }
        let mut scans = kept["by"][0][1].take();
        let is_there = |name: &str| self.branches.iter().any(|b| name == format!("refs/heads/{b}"));
        scans.as_object_mut().unwrap().retain(|name, _| is_there(name));
        (scans, told)
    }

    /// The same with every branch read again, though not forgotten: that one had commits before main had them all, only
    /// what's kept says.
    fn forget_main(&self, kept: &str) {
        let mut all: Value = serde_json::from_str(kept).unwrap();
        for scan in all["by"][0][1].as_object_mut().unwrap().values_mut() {
            scan["main_tip"] = "0".repeat(40).into(); // as if main had been rewritten, and that one is gone
        }
        self.repo.write(KEPT, &all.to_string());
    }
}

fn is_the_same(seed: u64) {
    let mut wild = Wild::new(seed);
    wild.repo.run(&["branch", "--all"]).fine();
    wild.repo.write(KEPT, r#"{"shallow": "", "by": []}"#);
    let mut whole = wild.repo.read(KEPT);
    for _ in 0..45 {
        wild.step();
        let ours = wild.look();
        let kept = wild.repo.read(KEPT);
        if whole.contains("main_tip") {
            wild.repo.write(KEPT, &whole);
            wild.forget_main(&whole);
        } else {
            wild.repo.write(KEPT, &whole);
        }
        let theirs = wild.look();
        whole = wild.repo.read(KEPT);
        assert_eq!(ours, theirs, "seed {seed}: {:#?}", wild.done);
        wild.repo.write(KEPT, &kept);
    }
}

#[test]
fn keeping_what_didnt_change_is_as_good_as_reading_it_all() {
    std::thread::scope(|s| {
        for seed in 1..=4 {
            s.spawn(move || is_the_same(seed * 7919));
        }
    });
}

/// What `git` does while this runs, by its trace.
fn reads(repo: &Repo, args: &[&str]) -> (Did, String) {
    let trace = repo.path(".git/trace");
    let _ = std::fs::remove_file(&trace);
    let did = repo.hark(args).env("GIT_TRACE", &trace).output().unwrap().into();
    (did, std::fs::read_to_string(&trace).unwrap_or_default())
}

#[test]
fn main_moving_opens_no_branch_that_it_has_nothing_of() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.commit("The plan");
    for name in ["one", "other"] {
        repo.git(&["switch", "-q", "-c", name, "main"]);
        repo.write(name, "x");
        repo.commit("Work\n\nRefs: T00001");
        repo.git(&["switch", "-q", "main"]);
    }
    let logs = |trace: &str| {
        trace
            .lines()
            .filter(|l| l.contains(" log ") && l.contains("--stdin"))
            .count()
    };
    let (_, first) = reads(&repo, &["branch"]);
    assert!(logs(&first) > 0, "{first}");
    repo.write("a", "x");
    repo.commit("Something else");
    let (did, moved) = reads(&repo, &["branch"]);
    assert_eq!(logs(&moved), 0, "{moved}");
    let said = did.fine().out;
    assert_eq!(said.matches("1 ahead").count(), 2, "{said}");
    repo.git(&["merge", "-q", "--no-edit", "one"]);
    let (did, merged) = reads(&repo, &["branch"]);
    assert!(logs(&merged) > 0, "{merged}");
    let said = did.fine().out;
    assert!(said.contains("merged") && said.contains("1 ahead"), "{said}");
}

/// The newest first, and the rest the next time.
#[test]
fn a_great_many_are_read_over_several_runs() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.commit("The plan");
    let make = |message: &str, day: &str| {
        let mut commit = repo.command("git");
        commit.args(["commit-tree", "main^{tree}", "-p", "main", "-m", message]);
        let did: Did = commit.env("GIT_COMMITTER_DATE", day).output().unwrap().into();
        did.fine().out.trim().to_owned()
    };
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let (old, new) = (
        make("Old\n\nStarts: T00001", &format!("@{} +0000", now - 90_000)),
        make("New", &format!("@{now} +0000")),
    );
    let mut refs = String::from("# pack-refs with: peeled fully-peeled sorted \n");
    writeln!(refs, "{old} refs/heads/a").unwrap();
    for n in 0..5001 {
        writeln!(refs, "{new} refs/heads/b{n:05}").unwrap();
    }
    repo.write(".git/packed-refs", &refs);
    let first = repo.run(&["next"]).fine();
    assert!(first.err.contains("2 branches still to be read"), "{first:?}");
    assert!(!first.out.contains("started on a"), "{first:?}");
    let second = repo.run(&["next"]).fine();
    assert!(!second.err.contains("to be read"), "{second:?}");
    assert!(second.out.contains("started on a"), "{second:?}");
}
