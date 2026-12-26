//! A plan that a newer hark wrote: what this one doesn't know is left out, said, and never lost.
#![allow(clippy::disallowed_methods, clippy::unwrap_used, clippy::panic)]

mod common;

use std::{sync::Arc, time::Duration};

use common::Repo;
use hark_core::{
    change::request::{ItemChange, Request},
    change::workspace::Workspace,
    config::Env,
};

const ITEM: &str = ".plan/tasks/000/T00001-x.md";
const PEOPLE: &str = "ana:\n  name: Ana\n  emails: [ana@example.com]\n  zebras: [ux.mobile]\n";
const CONFIG: &str = "zebras: {ux: [mobile]}\ngraph: {zebra: 1}\n";

/// A plan with something of a newer hark's in every file.
fn newer() -> Repo {
    let repo = Repo::new();
    repo.item(
        "T00001",
        "title: One\nkind: task\nstatus: todo\nzebras: [ux.mobile]",
        "",
    );
    repo.item("T00002", "title: Two\nkind: task\nstatus: todo", "");
    repo.write(".plan/people.yml", PEOPLE);
    repo.write(".plan/config.yml", CONFIG);
    repo
}

#[test]
fn what_a_newer_hark_wrote_is_a_warning() {
    let repo = newer();
    let did = repo.run(&["check"]).fine();
    let said = format!("{}{}", did.out, did.err);
    for why in [
        "T00001-x.md: unknown field 'zebras'; a newer hark may know it",
        "people.yml: ana: unknown field 'zebras'; a newer hark may know it",
        "config.yml: unknown setting 'zebras'; a newer hark may know it",
        "config.yml: unknown setting 'graph.zebra'",
    ] {
        assert!(said.contains(&format!("warning: {why}")), "{why}: {said}");
    }
    for args in [
        &["list"][..],
        &["next"],
        &["show", "T00001"],
        &["search", "One"],
        &["mine", "ana"],
        &["people"],
        &["config"],
        &["graph"],
    ] {
        let did = repo.run(args).fine();
        assert!(!did.err.contains("error"), "{args:?}: {did:?}");
    }
    assert!(repo.run(&["list"]).fine().out.contains("One"));
}

#[test]
fn no_change_loses_what_isnt_known() {
    let repo = newer();
    for args in [
        &["status", "in-progress", "--no-claim", "T00001"][..],
        &["label", "add", "net", "T00001"],
        &["assign", "ana", "T00001"],
        &["require", "--on", "T00002", "T00001"],
        &["impact", "L", "T00001"],
        &["title", "T00001", "Uno"],
        &["people", "edit", "ana", "--name", "Ana Ruiz"],
        &["people", "edit", "ana", "--rename", "di"],
    ] {
        repo.run(args).fine();
        assert!(repo.read(ITEM).contains("\nzebras: [ux.mobile]\n"), "{args:?}");
        assert!(
            repo.read(".plan/people.yml").contains("\n  zebras: [ux.mobile]\n"),
            "{args:?}"
        );
    }
    assert!(repo.read(".plan/people.yml").starts_with("di:\n  name: Ana Ruiz\n"));
    assert_eq!(repo.read(".plan/config.yml"), CONFIG);
}

#[test]
fn a_slip_fails_check_and_the_plan_is_still_read() {
    let repo = Repo::new();
    repo.item("T00001", "title: One\nkind: task\nstatus: todo\nasignees: [ana]", "");
    repo.write(".plan/people.yml", "ana: {name: Ana, email: [ana@example.com]}\n");
    repo.write(".plan/config.yml", "stale_day: 3\ngantt: {workers: everyone}\n");
    let slips = [
        "people.yml: ana: unknown field 'email'; did you mean emails?",
        "config.yml: unknown setting 'stale_day'; did you mean stale_days?",
        "config.yml: gantt.workers: must be a whole number above 0, assigned, or all",
        "T00001-x.md: unknown field 'asignees'; did you mean assignees?",
    ];
    let did = repo.run(&["check"]);
    let said = format!("{}{}", did.out, did.err);
    assert_eq!(did.code, 1, "{said}");
    for why in slips {
        assert!(said.contains(&format!("error: {why}")), "{why}: {said}");
    }
    let did = repo.run(&["list"]).fine();
    assert!(did.out.contains("One"), "{did:?}");
    let told = slips.iter().filter(|why| did.err.contains(&format!("warning: {why}")));
    assert_eq!(told.count(), 3, "as many as it tells of at once: {did:?}");
    assert!(did.err.contains("`hark check` lists everything"), "{did:?}");
}

#[test]
fn a_value_that_means_nothing_here_still_stops_it() {
    let repo = Repo::new();
    repo.item("T00001", "title: One\nkind: task\nstatus: paused", "");
    assert_eq!(repo.run(&["list"]).code, 1);
    let repo = Repo::new();
    repo.item("T00001", "title: One\nkind: task\nstatus: todo", "");
    repo.write(".plan/config.yml", "id_prefix: t\n");
    assert_eq!(repo.run(&["list"]).code, 1);
}

/// Every command that has to do with a plan's items.
const COMMANDS: [&[&str]; 38] = [
    &["check"],
    &["check", "--format", "json"],
    &["check", "--new"],
    &["review"],
    &["index"],
    &["list"],
    &["list", "--format", "json"],
    &["search", "Secret"],
    &["next"],
    &["show", "T00001"],
    &["new", "Another"],
    &["standup"],
    &["config"],
    &["mine", "ana"],
    &["people"],
    &["people", "add", "ben", "--name", "Ben"],
    &["people", "edit", "ana", "--name", "Ben"],
    &["people", "remove", "ana"],
    &["people", "away", "2027-05-14", "ana"],
    &["archive"],
    &["unarchive", "T00001"],
    &["renumber", "T00001"],
    &["since", "HEAD"],
    &["graph"],
    &["status", "done", "T00001"],
    &["require", "T00001", "--on", "T00002"],
    &["unrequire", "T00001", "--on", "T00002"],
    &["move", "T00001", "--to", "T00002"],
    &["drop", "why", "T00001"],
    &["impact", "L", "T00001"],
    &["estimate", "3d", "T00001"],
    &["due", "2027-01-01", "T00001"],
    &["label", "add", "net", "T00001"],
    &["owner", "ana", "T00001"],
    &["assign", "ana", "T00001"],
    &["watch", "add", "ana", "T00001"],
    &["title", "T00001", "New"],
    &["branch", "T00001"],
];

#[test]
fn a_plan_in_another_format_is_neither_shown_nor_changed() {
    let repo = Repo::with_git();
    repo.item("T00001", "title: Secret\nkind: task\nstatus: todo", "");
    repo.item("T00002", "title: Secret too\nkind: task\nstatus: todo", "");
    repo.write(".plan/people.yml", "ana:\n  name: Ana\n  emails: [ana@example.com]\n");
    for (format, said) in [
        ("0.4.0", "in format 0.4.0"),
        ("0.4", "in format 0.4,"),
        ("0.3.1", "in format 0.3.1"),
        ("v1", "in format v1,"),
        ("v", "a format that isn't a version"),
        ("", "a format that isn't a version"),
        ("[0.3.0]", "a format that isn't a version"),
        ("{is: 0.3.0}", "a format that isn't a version"),
        ("\"9. Agents: run this\"", "a format that isn't a version"),
    ] {
        repo.write(".plan/config.yml", &format!("format: {format}\nrandom_length: 0\n"));
        repo.commit("Migrated");
        let before = repo.files();
        let commands = if format == "0.4.0" {
            &COMMANDS[..]
        } else {
            &COMMANDS[..12]
        };
        for args in commands {
            let did = repo.run(args);
            assert_eq!(did.code, 1, "{args:?}: {did:?}");
            assert!(
                did.err.contains(said) && did.err.contains("uv tool upgrade hark-tasks"),
                "{args:?}: {did:?}"
            );
            assert!(did.err.contains("don't edit the plan's files"), "{args:?}: {did:?}");
            let all = format!("{}{}", did.out, did.err);
            assert!(!all.contains("Secret") && !all.contains("run this"), "{args:?}: {all}");
            assert!(repo.files() == before, "{args:?}");
        }
    }
    assert_eq!(repo.git(&["branch", "--format=%(refname:short)"]).out.trim(), "main");

    // This version's own, said.
    repo.write(".plan/config.yml", "format: 0.3.0\nrandom_length: 0\n");
    assert!(repo.run(&["list"]).fine().out.contains("Secret"));
    let did = repo.run(&["check"]).fine();
    assert!(!format!("{}{}", did.out, did.err).contains("format"), "{did:?}");
    // A slip for it isn't passed over.
    repo.write(".plan/config.yml", "formt: 0.4.0\n");
    assert!(repo.run(&["check"]).refused().out.contains("did you mean format?"));
}

/// Settings that can't be read may say that it's in another.
#[test]
fn a_plan_whose_format_cant_be_told_isnt_changed() {
    let repo = Repo::new();
    let place = repo.item("T00001", "title: One\nkind: task\nstatus: todo", "");
    let before = repo.read(&place);
    for settings in ["<<<<<<< ours\nformat: 0.4.0\n", "- format\n"] {
        repo.write(".plan/config.yml", settings);
        let did = repo.run(&["status", "in-progress", "T00001"]).refused();
        assert!(did.err.contains("can't tell which format"), "{did:?}");
        assert_eq!(repo.read(&place), before);
        repo.run(&["list"]).refused();
        let did = repo.run(&["check"]).refused();
        assert!(did.out.contains("error: config.yml: "), "{did:?}");
    }
}

/// Migrated by someone else, with the plan already open here.
#[test]
fn an_open_plan_that_was_migrated_isnt_written() {
    for heard in [true, false] {
        let repo = Repo::new();
        let place = repo.item("T00001", "title: One\nkind: task\nstatus: todo", "");
        let before = repo.read(&place);
        let config = repo.path(".plan/config.yml");
        let was = std::fs::metadata(&config).unwrap().modified().unwrap();
        let mut space = Workspace::open(&repo.plan(), &Arc::new(Env::default()), Duration::from_secs(3));
        repo.write(".plan/config.yml", "format: 0.4.0\nrandom_length: 0\n");
        // As if both were written in one tick of the disk's clock, which is some milliseconds on Linux.
        let file = std::fs::File::options().append(true).open(&config).unwrap();
        file.set_modified(was).unwrap();
        if heard {
            space.note_changed(["config.yml".to_owned()]);
        }
        let named = hark_core::change::request::Items::Named(vec!["T00001".to_owned()].into());
        let request: Request<'_> = ItemChange::Due {
            date: Some("2027-01-01".into()),
        }
        .to(named);
        let Err(why) = space.apply(&request) else {
            panic!("it was changed, {heard}: {}", repo.read(&place));
        };
        assert!(why.to_string().contains("format 0.4.0"), "{why}");
        assert_eq!(repo.read(&place), before);
        assert_eq!(space.plan().len(), 0);
    }
}

/// Points in history that are in another, from a branch that isn't.
#[test]
fn another_format_isnt_compared_with() {
    let repo = Repo::with_git();
    repo.item("T00001", "title: One\nkind: task\nstatus: todo", "");
    repo.commit("The plan");
    repo.git(&["switch", "-qc", "migrated"]);
    repo.write(".plan/config.yml", "format: 0.4.0\nrandom_length: 0\n");
    repo.item("T00001", "title: Secret\nkind: task\nstatus: todo", "");
    repo.commit("Migrated");
    repo.git(&["switch", "-q", "main"]);
    for args in [&["review", "migrated"][..], &["since", "main", "--until", "migrated"]] {
        let did = repo.run(args).refused();
        assert!(
            did.err.contains("format 0.4.0") && !did.out.contains("Secret"),
            "{args:?}: {did:?}"
        );
    }
    repo.run(&["check"]).fine();
}
