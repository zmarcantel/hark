//! A plan that a newer hark wrote: what this one doesn't know is left out, said, and never lost.
#![allow(clippy::disallowed_methods, clippy::unwrap_used)]

mod common;

use common::Repo;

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
