//! Nothing is lost: with many commands at once, a write that fails, or one that's killed partway.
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
    os::unix::fs::PermissionsExt,
    process::{Child, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use common::{Did, Repo};
use hark_core::{change::workspace::Workspace, storage::WAIT};

fn plan_of(items: usize) -> Repo {
    let repo = Repo::new();
    for n in 1..=items {
        repo.task(&format!("T{n:05X}"));
    }
    repo
}

fn finish(running: Vec<Child>) -> Vec<Did> {
    running
        .into_iter()
        .map(|c| Did::from(c.wait_with_output().unwrap()))
        .collect()
}

#[test]
fn many_commands_at_once_all_count() {
    for store in ["1", "500"] {
        let repo = plan_of(9);
        let mut jobs: Vec<Vec<String>> = Vec::new();
        for n in 0..12 {
            jobs.push(vec!["label".into(), "add".into(), format!("l{n}"), "T00001".into()]);
            jobs.push(vec!["new".into(), format!("Made {n}")]);
        }
        jobs.extend((3..9).map(|n| vec!["require".into(), "--on".into(), format!("T{n:05X}"), "T00002".into()]));
        let start = |job: &Vec<String>| {
            let args: Vec<&str> = job.iter().map(String::as_str).collect();
            repo.hark(&args)
                .env("HARK_STORE_FROM", store)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        };
        for did in finish(jobs.iter().map(start).collect()) {
            did.fine();
        }
        repo.run(&["check"]).fine();
        let all = repo.run(&["list", "--format", "json"]).out;
        assert!(
            (0..12).all(|n| all.contains(&format!("\"Made {n}\"")) && all.contains(&format!("\"l{n}\""))),
            "{all}"
        );
        let two = repo.read(".plan/tasks/000/T00002-x.md");
        assert!((3..9).all(|n| two.contains(&format!("T{n:05X}"))), "{two}");
    }
}

#[test]
fn looking_never_waits_and_changing_does() {
    let repo = plan_of(2);
    let held = Workspace::hold(&repo.plan(), &Arc::default(), WAIT).unwrap();
    repo.run(&["list"]).fine();
    let waiting = repo
        .hark(&["label", "add", "a", "T00001"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(300));
    assert!(!repo.read(".plan/tasks/000/T00001-x.md").contains("labels"));
    // A dry run writes nothing, so it needn't wait.
    repo.run(&["label", "add", "b", "T00001", "--dry-run"]).fine();
    drop(held);
    for did in finish(vec![waiting]) {
        did.fine();
    }
    assert!(repo.read(".plan/tasks/000/T00001-x.md").contains("labels: [a]"));
}

#[test]
fn a_busy_plan_is_said_plainly() {
    let repo = plan_of(1);
    let _held = Workspace::hold(&repo.plan(), &Arc::default(), WAIT).unwrap();
    let why = thread::scope(|s| {
        s.spawn(|| {
            Workspace::hold(&repo.plan(), &Arc::default(), Duration::from_millis(50))
                .unwrap_err()
                .to_string()
        })
        .join()
        .unwrap()
    });
    assert!(
        why.contains("something else has been changing this plan") && why.contains("nothing was written"),
        "{why}"
    );
}

/// Files that can't all be written, because a directory one of them goes in can't be changed.
#[test]
fn a_change_that_cant_write_every_file_writes_none() {
    let repo = plan_of(3);
    let far = repo.item(
        "T00100",
        "title: Far\nkind: task\nstatus: todo\nrequires: [T00001]",
        "\n## Links\n\n- Requires:\n  - [T00001: Item T00001](../000/T00001-x.md)\n",
    );
    let bucket = repo.path(&far).parent().unwrap().to_owned();
    let before = repo.files();
    let locked =
        |on: bool| fs::set_permissions(&bucket, fs::Permissions::from_mode(if on { 0o555 } else { 0o755 })).unwrap();
    for args in [
        &["label", "add", "x", "T00001", "T00002", "T00100"][..],
        &["renumber", "T00001"],
        &["title", "T00001", "Renamed", "--update-links"],
        &["status", "in-progress", "T00001", "T00100"],
    ] {
        locked(true);
        let did = repo.run(args);
        locked(false);
        let did = did.refused();
        assert!(
            did.err.contains("ermission denied") && did.err.contains("nothing was changed"),
            "{args:?}: {did:?}"
        );
        assert_eq!(repo.files(), before, "{args:?}");
    }
}

/// Stopped at any moment, a change to many files is there whole or not at all.
#[test]
fn a_change_thats_interrupted_is_whole_or_not_there() {
    let repo = plan_of(300);
    let ids: Vec<String> = (1..=300).map(|n| format!("T{n:05X}")).collect();
    let mut args = vec!["label", "add", "x"];
    args.extend(ids.iter().map(String::as_str));
    let start = Instant::now();
    repo.run(&args).fine();
    let whole = start.elapsed();
    let labelled = || {
        repo.files()
            .iter()
            .filter(|(_, d)| String::from_utf8_lossy(d).contains("labels: [x]"))
            .count()
    };
    assert_eq!(labelled(), 300);
    let (mut stopped, mut finished) = (0, 0);
    for n in 0..40 {
        repo.run(&["label", "remove", "x", "--where", "label:x"]);
        assert_eq!(labelled(), 0);
        let mut running = repo
            .hark(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        thread::sleep(whole * n / 32);
        let signal = if n % 2 == 0 { "-INT" } else { "-TERM" };
        let _ = std::process::Command::new("kill")
            .args([signal, &running.id().to_string()])
            .stderr(Stdio::null())
            .status();
        running.wait().unwrap();
        match labelled() {
            0 => stopped += 1,
            300 => finished += 1,
            some => panic!("only {some} of 300 were written"),
        }
        assert!(
            repo.files()
                .iter()
                .all(|(p, _)| p.extension().is_some_and(|e| e == "md" || e == "yml")),
            "something was left behind"
        );
    }
    assert!(
        stopped > 0 && finished > 0,
        "{stopped} stopped, {finished} finished: the moments tried were all alike"
    );
}

#[test]
fn a_failed_init_leaves_nothing() {
    let repo = Repo::with_git();
    fs::remove_dir_all(repo.plan()).unwrap();
    // A title that can't be one: found out only after the plan is begun.
    let did = repo.run(&["init", "--milestone", "two\nlines"]);
    assert_eq!(did.code, 1, "{did:?}");
    assert!(!repo.plan().exists());
    repo.run(&["init", "--milestone", "First"]).fine();
}

/// What's typed in an editor is merged with what changed meanwhile, and nobody waits for it.
#[test]
fn an_editor_keeps_nobody_waiting() {
    let hark = env!("CARGO_BIN_EXE_hark");
    for args in [&["edit", "T00001"][..], &["edit", "T00001", "--section", "Notes"]] {
        let repo = Repo::new();
        let place = repo.item(
            "T00001",
            "title: A\nkind: task\nstatus: todo",
            "\n## Notes\n\none\ntwo\nthree\nfour\nfive\n",
        );
        // The editor runs hark itself, which would wait for ever if the plan were held.
        let editor = [
            "#!/bin/sh".to_owned(),
            "sed -i.bak s/one/ONE/ \"$1\" && rm \"$1.bak\"".to_owned(),
            format!("\"{hark}\" label add meanwhile T00001 >/dev/null"),
            format!("sed -i.bak s/five/FIVE/ {place} && rm {place}.bak"),
        ];
        repo.write("editor", &editor.join("\n"));
        fs::set_permissions(repo.path("editor"), fs::Permissions::from_mode(0o755)).unwrap();
        // `script` gives it a terminal, without which it would read its input instead.
        let script = if cfg!(target_os = "macos") {
            vec!["-q", "/dev/null", hark]
        } else {
            vec!["-qec", hark, "/dev/null"]
        };
        let did: Did = repo
            .command("script")
            .args(script)
            .args(args)
            .env("VISUAL", repo.path("editor"))
            .output()
            .unwrap()
            .into();
        let now = repo.read(&place);
        assert!(
            now.contains("ONE\ntwo\nthree\nfour\nFIVE") && now.contains("meanwhile"),
            "{did:?}\n{now}"
        );
    }
}
