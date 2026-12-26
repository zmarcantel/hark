//! Nothing is lost: not when the program is killed, nor when others write at the same moment, nor when
//! part of the plan can't be read.
#![cfg(unix)]
#![allow(clippy::disallowed_methods, clippy::unwrap_used, clippy::panic)]

use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::PathBuf,
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use common::Repo;

mod common;

const MANY: usize = 200;

fn plan_of(items: usize) -> Repo {
    let repo = Repo::with_git();
    (1..=items).for_each(|n| drop(repo.task(&format!("T{n:05X}"))));
    repo
}

/// Label every item, as arguments.
fn label_all() -> Vec<String> {
    ["label", "add", "x"]
        .into_iter()
        .map(str::to_owned)
        .chain((1..=MANY).map(|n| format!("T{n:05X}")))
        .collect()
}

fn holding(repo: &Repo, what: &str) -> usize {
    repo.files()
        .iter()
        .filter(|(_, d)| String::from_utf8_lossy(d).contains(what))
        .count()
}

/// Killed outright, which nothing can put off, a change is undone by whatever comes next: a command that
/// looks, or one that changes.
#[test]
fn a_change_thats_killed_is_whole_or_undone() {
    let repo = plan_of(MANY);
    let args = label_all();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let last = repo.path(&format!(".plan/tasks/000/T{MANY:05X}-x.md"));
    let mut halfway = 0;
    for n in 0..30 {
        repo.run(&["label", "remove", "x", "--where", "label:x"]);
        let before = fs::metadata(repo.path(".plan/tasks/000/T00001-x.md")).unwrap().ino();
        let mut running = repo
            .hark(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // As soon as the first file is written, or a little later.
        while fs::metadata(repo.path(".plan/tasks/000/T00001-x.md")).unwrap().ino() == before
            && running.try_wait().unwrap().is_none()
        {}
        thread::sleep(Duration::from_micros(400 * (n % 10)));
        running.kill().unwrap();
        running.wait().unwrap();
        let written = holding(&repo, "labels: [x]");
        let did = if n % 2 == 0 {
            repo.run(&["check"])
        } else {
            repo.run(&["title", "T00001", &format!("Again {n}")])
        }
        .fine();
        if written > 0 && written < MANY {
            halfway += 1;
            assert!(did.err.contains("was stopped partway, so it was undone"), "{did:?}");
        }
        assert!(
            [0, MANY].contains(&holding(&repo, "labels: [x]")),
            "{written} were written, and then {}",
            holding(&repo, "labels: [x]")
        );
        assert!(
            repo.files()
                .iter()
                .all(|(p, _)| p.extension().is_some_and(|e| e == "md" || e == "yml")),
            "something was left behind"
        );
        assert!(
            !repo.run(&["check"]).fine().err.contains("stopped partway"),
            "it's said once"
        );
    }
    assert!(halfway > 5, "only {halfway} of 30 were killed partway");
    assert!(last.exists());
}

/// The same where files are moved, made, and taken away, and not only written over.
#[test]
fn a_move_thats_killed_is_whole_or_undone() {
    let linked = |status: &str| {
        let repo = Repo::with_git();
        for n in 1..=MANY {
            // Each names the next, so that what moves has links to change, in it and to it.
            let next = n % MANY + 1;
            let body = format!("\nSee [the next](T{next:05X}-x.md).\n");
            let front = format!("title: Item {n}\nkind: task\nstatus: {status}");
            repo.item(&format!("T{n:05X}"), &front, &body);
        }
        repo.write(".plan/README.md", "# Plan\n\n[One](tasks/000/T00001-x.md)\n");
        repo
    };
    let ids: Vec<String> = (1..=MANY).map(|n| format!("T{n:05X}")).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    for (args, status) in [
        ([&["archive"][..], &ids].concat(), "done"),
        ([&["renumber"][..], &ids, &["--to", "T00900"]].concat(), "todo"),
        ([&["drop", "Not now"][..], &ids].concat(), "todo"),
    ] {
        let what = args.first().unwrap();
        let repo = linked(status);
        let before = repo.files();
        repo.run(&args).fine();
        let after = repo.files();
        assert_ne!(before, after, "{what}");
        let journal = repo.path(".plan/.hark-journal");
        let mut halfway = 0;
        for n in 0..24 {
            fs::remove_dir_all(repo.plan()).unwrap();
            before.iter().for_each(|(place, data)| {
                fs::create_dir_all(place.parent().unwrap()).unwrap();
                fs::write(place, data).unwrap();
            });
            let mut running = repo
                .hark(&args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            while !journal.exists() && running.try_wait().unwrap().is_none() {}
            thread::sleep(Duration::from_micros(700 * (n % 12)));
            running.kill().unwrap();
            running.wait().unwrap();
            // Not what a write was in the middle of, beside a file that's still as it was, nor the journal.
            let is_whole = |p: &PathBuf| !p.file_name().unwrap().to_string_lossy().starts_with('.');
            let left: Vec<_> = repo.files().into_iter().filter(|(p, _)| is_whole(p)).collect();
            let is_partway = journal.exists() && left != before && left != after;
            let did = repo.run(&["check"]).fine();
            if is_partway {
                halfway += 1;
                assert!(
                    did.err.contains("was stopped partway, so it was undone"),
                    "{what}: {did:?}"
                );
            }
            let now = repo.files();
            assert!(
                now == before || now == after,
                "{what}: neither as it was nor as it would be"
            );
        }
        assert!(halfway > 3, "only {halfway} of 24 were killed partway: {what}");
    }
}

/// What someone wrote in a file after the change was stopped stays.
#[test]
fn undoing_leaves_what_changed_since() {
    let repo = plan_of(MANY);
    let args = label_all();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let first = repo.path(".plan/tasks/000/T00001-x.md");
    for _ in 0..20 {
        repo.run(&["label", "remove", "x", "--where", "label:x"]);
        let before = fs::metadata(&first).unwrap().ino();
        let mut running = repo
            .hark(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        while fs::metadata(&first).unwrap().ino() == before && running.try_wait().unwrap().is_none() {}
        running.kill().unwrap();
        running.wait().unwrap();
        if holding(&repo, "labels: [x]") == MANY {
            continue;
        }
        fs::write(&first, fs::read_to_string(&first).unwrap() + "\nMine.\n").unwrap();
        let did = repo.run(&["check"]).fine();
        assert!(
            did.err.contains("changed since then, so left alone: T00001-x.md"),
            "{did:?}"
        );
        assert!(fs::read_to_string(&first).unwrap().ends_with("\nMine.\n"));
        assert_eq!(holding(&repo, "labels: [x]"), 1);
        assert!(!repo.path(".plan/.hark-journal").exists());
        return;
    }
    panic!("never killed partway");
}

/// One that a clone or a copy brought says nothing about the files here.
#[test]
fn a_journal_from_elsewhere_is_never_followed() {
    let repo = plan_of(MANY);
    let args = label_all();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let journal = repo.path(".plan/.hark-journal");
    let start = Instant::now();
    let data = loop {
        assert!(start.elapsed() < Duration::from_secs(60), "no journal was seen");
        repo.run(&["label", "remove", "x", "--where", "label:x"]);
        let mut running = repo
            .hark(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        while !journal.exists() && running.try_wait().unwrap().is_none() {}
        running.kill().unwrap();
        running.wait().unwrap();
        if let Ok(data) = fs::read(&journal) {
            break data;
        }
    };
    repo.run(&["check"]).fine();
    let other = plan_of(3);
    for data in [data, b"anything".to_vec()] {
        fs::write(other.path(".plan/.hark-journal"), data).unwrap();
        let before = other.files();
        let did = other.run(&["check"]).refused();
        assert!(
            did.out.contains("stopped partway") || did.err.contains("stopped partway"),
            "{did:?}"
        );
        assert!(
            other
                .run(&["label", "add", "y", "T00001", "T00002"])
                .refused()
                .err
                .contains(".hark-journal")
        );
        assert_eq!(other.files(), before);
    }
}

/// Another program saves a file that's yet to be written, while those before it are.
#[test]
fn a_save_in_the_middle_of_a_change_isnt_written_over() {
    let args = label_all();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut tried = 0;
    for _ in 0..12 {
        let repo = plan_of(MANY);
        let place = |n: usize| repo.path(&format!(".plan/tasks/000/T{n:05X}-x.md"));
        let (first, last) = (place(1), place(MANY));
        let before = fs::metadata(&first).unwrap().ino();
        let running = repo
            .hark(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        while fs::metadata(&first).unwrap().ino() == before {}
        let theirs = fs::read_to_string(&last).unwrap();
        let mine = format!("{theirs}\nMine.\n");
        fs::write(&last, &mine).unwrap();
        let did: common::Did = running.wait_with_output().unwrap().into();
        if theirs.contains("labels: [x]") {
            continue; // too late to be in its way
        }
        tried += 1;
        let did = did.refused();
        assert!(did.err.contains("changed on disk"), "{did:?}");
        assert_eq!(fs::read_to_string(&last).unwrap(), mine);
        assert_eq!(holding(&repo, "labels: [x]"), 0, "the others were put back");
    }
    assert!(tried > 3, "only {tried} were in time");
}

/// The same, where another program has saved one that was written, too: it can't be put back, and what's left as
/// it was is told by name.
#[test]
fn a_save_whose_undo_is_in_the_way_says_what_it_left() {
    let args = label_all();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut tried = 0;
    for _ in 0..12 {
        let repo = plan_of(MANY);
        let place = |n: usize| repo.path(&format!(".plan/tasks/000/T{n:05X}-x.md"));
        let (first, last) = (place(1), place(MANY));
        let before = fs::metadata(&first).unwrap().ino();
        let running = repo
            .hark(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        while fs::metadata(&first).unwrap().ino() == before {}
        // The first as the change made it, then the last, which stops it if it's yet to be written.
        let mine_first = format!("{}\nMine.\n", fs::read_to_string(&first).unwrap());
        fs::write(&first, &mine_first).unwrap();
        let theirs = fs::read_to_string(&last).unwrap();
        let mine_last = format!("{theirs}\nMine too.\n");
        fs::write(&last, &mine_last).unwrap();
        let did: common::Did = running.wait_with_output().unwrap().into();
        if did.code == 0 {
            continue; // too late to be in its way
        }
        tried += 1;
        let did = did.refused();
        assert!(
            did.err.contains("couldn't be put back as they were") && did.err.contains("T00001-x.md: changed meanwhile"),
            "{did:?}"
        );
        assert_eq!(fs::read_to_string(&first).unwrap(), mine_first);
        assert_eq!(fs::read_to_string(&last).unwrap(), mine_last);
    }
    assert!(tried > 3, "only {tried} were in time");
}

struct Closed(PathBuf);

impl Closed {
    fn new(directory: PathBuf) -> Closed {
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o000)).unwrap();
        Closed(directory)
    }
}

impl Drop for Closed {
    fn drop(&mut self) {
        fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// With part of the plan out of sight, nothing is changed that it might depend on.
#[test]
fn a_directory_that_cant_be_listed_isnt_an_empty_one() {
    let repo = Repo::with_git();
    repo.item("T00001", "title: One\nkind: task\nstatus: done", "");
    repo.task("T00002");
    let needs = "title: Far\nkind: task\nstatus: todo\nrequires: [T00001]";
    repo.item(
        "T00100",
        needs,
        "\n## Links\n\n- Requires: [T00001: One](../000/T00001-x.md)\n",
    );
    let before = repo.files();
    let closed = Closed::new(repo.path(".plan/tasks/001"));
    let did = repo.run(&["check"]).refused();
    assert!(
        (did.out.clone() + &did.err).contains("tasks/001: can't list it"),
        "{did:?}"
    );
    for args in [
        &["archive", "T00001"][..],
        &["renumber", "T00001"],
        &["new", "Another"],
        &["label", "add", "x", "T00002"],
        &["next"],
        &["list"],
    ] {
        let did = repo.run(args).refused();
        assert!(did.err.contains("ermission denied"), "{args:?}: {did:?}");
    }
    drop(closed);
    assert_eq!(repo.files(), before);
    repo.run(&["check"]).fine();
}

/// Too few file handles for as many files as are read at once, which is made the same however many cores there are.
const SCARCE: [u32; 6] = [8, 7, 6, 5, 9, 10];
const AT_ONCE: &str = "RAYON_NUM_THREADS=16";

/// A run that's short of file handles can read only some of the files. The next has enough.
#[test]
fn a_file_that_couldnt_be_read_is_tried_again() {
    let repo = plan_of(MANY);
    thread::sleep(Duration::from_millis(2200)); // older than the store's tick, so that they'd be kept
    let program = env!("CARGO_BIN_EXE_hark");
    let mut failed = false;
    // How many are open at once is chance, so until there aren't enough.
    for limit in SCARCE.into_iter().cycle().take(100) {
        if failed {
            break;
        }
        let script = format!("ulimit -n {limit}; {AT_ONCE} HARK_STORE_FROM=1 exec {program} check");
        let did: common::Did = repo.command("/bin/sh").args(["-c", &script]).output().unwrap().into();
        failed |= (did.out + &did.err).contains("can't read it");
        repo.command(program)
            .arg("check")
            .env("HARK_STORE_FROM", "1")
            .output()
            .map(common::Did::from)
            .unwrap()
            .fine();
    }
    assert!(failed, "there were handles enough");
}

/// The same of a search, which keeps what files say.
#[test]
fn a_search_doesnt_keep_what_it_couldnt_read() {
    let repo = Repo::with_git();
    (1..=MANY).for_each(|n| {
        drop(repo.item(
            &format!("T{n:05X}"),
            "title: One\nkind: task\nstatus: todo",
            "\nA zebra.\n",
        ))
    });
    thread::sleep(Duration::from_millis(2200));
    let program = env!("CARGO_BIN_EXE_hark");
    let search = "list --all --format json --where text:zebra";
    let run = |line: &str| -> common::Did {
        repo.command("/bin/sh")
            .args(["-c", line])
            .env("HARK_STORE_FROM", "1")
            .output()
            .unwrap()
            .into()
    };
    let found = |did: &common::Did| did.out.matches("\"id\": \"T").count();
    let all = found(&run(&format!("HARK_STORE_FROM=100000 {program} {search}")).fine());
    assert_eq!(all, MANY);
    let mut short = false;
    for limit in SCARCE.into_iter().cycle().take(100) {
        if short {
            break;
        }
        let _ = fs::remove_dir_all(repo.path(".git/hark"));
        run(&format!("{program} check")).fine(); // what it keeps of them is enough to load the plan
        short |= found(&run(&format!("ulimit -n {limit}; {AT_ONCE} exec {program} {search}"))) < all;
        assert_eq!(
            found(&run(&format!("{program} {search}")).fine()),
            all,
            "after a search with {limit} handles"
        );
    }
    assert!(short, "there were handles enough");
}

/// A change of several files is there whole or not at all, for whoever looks while it's made.
#[test]
fn nobody_sees_half_of_a_change() {
    const ITEMS: usize = 150;
    let repo = plan_of(ITEMS);
    let stop = AtomicBool::new(false);
    let (mut seen, mut halves) = ([0, 0], Vec::new());
    thread::scope(|s| {
        s.spawn(|| {
            let all: Vec<String> = (1..=ITEMS).map(|n| format!("T{n:05X}")).collect();
            for what in ["add", "remove"].into_iter().cycle() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let args: Vec<&str> = ["label", what, "whole"]
                    .into_iter()
                    .chain(all.iter().map(String::as_str))
                    .collect();
                repo.run(&args).fine();
            }
        });
        for _ in 0..150 {
            let did = repo.run(&["list", "--all", "--format", "json"]);
            let found = did.out.matches("\"whole\"").count();
            match found {
                0 => seen[0] += 1,
                ITEMS => seen[1] += 1,
                _ => halves.push(found),
            }
        }
        stop.store(true, Ordering::Relaxed);
    });
    assert!(halves.is_empty(), "{halves:?}, and {seen:?} whole");
    assert!(seen[0] > 5 && seen[1] > 5, "both ways were looked at: {seen:?}");
}
