//! A disk that fills up loses nothing: neither while a change is written, nor while one is undone. On a small disk of
//! its own, with a little less room each time, so that it runs out at every point.
#![cfg(unix)]
#![allow(clippy::disallowed_methods, clippy::unwrap_used, clippy::panic, clippy::print_stderr)]

use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use common::{Did, Repo};
use tempfile::TempDir;

mod common;

/// A disk of a few megabytes, taken away in the end.
struct Disk {
    dir: TempDir,
}

fn does(command: &str, args: &[&str]) -> bool {
    Command::new(command)
        .args(args)
        .output()
        .is_ok_and(|did| did.status.success())
}

impl Disk {
    /// None where that can't be made: on Linux it takes being root, or `sudo` that asks for no password, as in CI.
    fn new() -> Option<Disk> {
        let disk = Disk {
            dir: TempDir::new().unwrap(),
        };
        fs::create_dir(disk.at()).unwrap();
        let (at, image) = (disk.at(), disk.dir.path().join("image.dmg"));
        let (at, image) = (at.to_str().unwrap(), image.to_str().unwrap());
        let made = if cfg!(target_os = "macos") {
            does(
                "hdiutil",
                &["create", "-size", "6m", "-fs", "HFS+", "-volname", "hark-test", image],
            ) && does("hdiutil", &["attach", "-nobrowse", "-mountpoint", at, image])
        } else {
            let mount = ["mount", "-t", "tmpfs", "-o", "size=6m,mode=777", "tmpfs", at];
            does("mount", &mount[1..]) || does("sudo", &[&["-n"], &mount[..]].concat())
        };
        made.then_some(disk)
    }

    fn at(&self) -> PathBuf {
        self.dir.path().join("disk")
    }

    /// How much there's room for, in blocks of 1024 bytes.
    fn free(&self) -> usize {
        let did = Command::new("df").arg("-Pk").arg(self.at()).output().unwrap();
        let said = String::from_utf8(did.stdout).unwrap();
        let line = said.lines().last().unwrap();
        line.split_whitespace().nth(3).unwrap().parse().unwrap()
    }

    /// Leave room for only so much.
    fn fill(&self, free: usize) {
        let mut open = fs::File::options();
        let mut filler = open.append(true).create(true).open(self.at().join("filler")).unwrap();
        let block = [b'x'; 4096];
        while self.free() > free {
            for _ in 0..((self.free() - free) / 4).max(1) {
                if filler.write_all(&block).is_err() {
                    return;
                }
            }
            filler.sync_all().unwrap();
        }
    }

    fn empty(&self) {
        let filler = self.at().join("filler");
        let was = fs::metadata(&filler).map_or(0, |m| m.len() / 1024);
        let _ = fs::remove_file(filler);
        // A Mac gives its room back only a moment later.
        let began = Instant::now();
        while self.free() < usize::try_from(was / 2).unwrap() && began.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        let at = self.at();
        let at = at.to_str().unwrap();
        if cfg!(target_os = "macos") {
            does("hdiutil", &["detach", "-force", at]);
        } else if !does("umount", &[at]) {
            does("sudo", &["-n", "umount", at]);
        }
    }
}

const JOURNAL: &str = ".hark-journal";

/// Every file of the plan, but for what a change that was stopped leaves.
fn files(plan: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for part in ["tasks/000", "archive/000"] {
        for file in fs::read_dir(plan.join(part)).into_iter().flatten() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            if name.ends_with(".md") {
                out.insert(format!("{part}/{name}"), fs::read_to_string(path).unwrap());
            }
        }
    }
    out
}

#[test]
fn a_full_disk_leaves_a_change_whole_or_undone() {
    let Some(disk) = Disk::new() else {
        assert!(
            std::env::var_os("CI").is_none(),
            "no small disk could be made to test with"
        );
        eprintln!("not tested: no small disk could be made without a password");
        return;
    };
    // Each takes one block more once it's labelled, so that there's less and less room as they're written. The first is
    // long: by the time that a later one can't be written, there may be no room to put that back either.
    const ITEMS: usize = 12;
    let repo = Repo::new();
    for n in 1..=ITEMS {
        let front = format!("title: Item {n}\nkind: task\nstatus: todo");
        let place = repo.item(&format!("T{n:05X}"), &front, "\n");
        let had = repo.read(&place);
        let long = if n == 1 { 10 * 4096 } else { 2 * 4096 };
        repo.write(&place, &format!("{had}{}\n", "x".repeat(long - 8 - had.len())));
    }
    let plan = disk.at().join(".plan");
    let put_back = || {
        disk.empty();
        let _ = fs::remove_dir_all(&plan);
        fs::create_dir_all(plan.join("tasks/000")).unwrap();
        fs::copy(repo.plan().join("config.yml"), plan.join("config.yml")).unwrap();
        for (place, text) in files(&repo.plan()) {
            fs::write(plan.join(place), text).unwrap();
        }
    };
    let run = |args: &[&str]| -> Did {
        let args = [&["--dir", plan.to_str().unwrap()], args].concat();
        repo.hark(&args).output().unwrap().into()
    };
    let label = [
        "label",
        "add",
        "from-the-first-to-the-last",
        "--where",
        "is:open",
        "--yes",
    ];

    put_back();
    let before = files(&plan);
    run(&label).fine();
    let after = files(&plan);
    assert!(before.len() == ITEMS && before.iter().all(|(place, text)| after.get(place) != Some(text)));
    // From too little for the journal, which has both, to enough for that and all of them.
    let journal = before.values().chain(after.values()).map(String::len).sum::<usize>() / 1024;
    let rooms = [0, 8, 32]
        .into_iter()
        .chain((journal - 8..journal + 4 * ITEMS + 60).step_by(4));

    let (mut refused, mut stuck) = (0, 0);
    for free in rooms {
        put_back();
        disk.fill(free);
        let did = run(&label);
        let is = files(&plan);
        if did.code == 0 {
            assert_eq!(is, after, "{free}");
            continue;
        }
        refused += 1;
        assert!(did.err.contains("No space left"), "{free}: {did:?}");
        // If it couldn't be undone for want of room, the next command does that, once there's some.
        if plan.join(JOURNAL).exists() {
            stuck += 1;
            assert!(did.err.contains("the next command tries again"), "{free}: {did:?}");
            // The others that were undone may have given some room back, so it's taken again.
            disk.fill(4);
            let still = run(&["list"]).refused();
            let told = still.err.contains("couldn't be undone yet") && still.err.contains("Don't remove this file");
            assert!(told, "{free}: {still:?}");
            disk.empty();
            let then = run(&["check"]).fine();
            assert!(then.err.contains("so it was undone"), "{free}: {then:?}");
        }
        assert_eq!(files(&plan), before, "{free}: {did:?}");
        assert!(!plan.join(JOURNAL).exists(), "{free}");
        disk.empty();
        run(&label).fine();
        assert_eq!(files(&plan), after, "{free}: it can be done again");
    }
    assert!(refused > 5 && stuck > 1, "refused {refused} times, stuck {stuck}");
}
