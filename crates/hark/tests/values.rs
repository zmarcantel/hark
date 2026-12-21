//! What's typed into a plan's files is what hark reads, shows and writes back.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Did, Repo};

const PEOPLE: &str = ".plan/people.yml";
const FIRST: &str = ".plan/tasks/000/T00001-x.md";

/// Changing one thing about someone changed the rest: `username: 0123` became "83".
#[test]
fn editing_a_person_leaves_the_rest_of_them_alone() {
    let repo = Repo::new();
    repo.write(
        PEOPLE,
        "007:\n  name: Yes\n  username: 0123\nno:\n  name: 12_0\n  username: 1:30\nbo:\nflo:\n  emails: []\n",
    );
    repo.run(&["check"]).fine();
    repo.run(&["people", "edit", "007", "--email", "bond@example.com"])
        .fine();
    repo.run(&["people", "edit", "no", "--email", "no@example.com"]).fine();
    let held = repo.read(PEOPLE);
    let plain: Vec<String> = held.lines().map(|l| l.replace('"', "")).collect();
    let want = [
        "007:",
        "  name: Yes",
        "  emails: [bond@example.com]",
        "  username: 0123",
        "no:",
        "  name: 12_0",
        "  emails: [no@example.com]",
    ];
    assert!(plain.iter().map(String::as_str).take(7).eq(want), "{held}");
    assert_eq!(held.matches("007").count(), 1, "{held}");
    assert!(plain.contains(&"  username: 1:30".to_owned()), "{held}");
    repo.run(&["check"]).fine();
}

#[test]
fn a_title_or_a_label_may_look_like_anything() {
    let repo = Repo::new();
    for title in ["Yes", "404", "1:30", "2027-02-26", "007", "1e5"] {
        repo.item(
            "T00001",
            &format!("title: {title}\nkind: task\nstatus: todo\nlabels: [on, 2027]"),
            "",
        );
        let shown = repo.run(&["show", "T1", "--format", "json"]).fine().out;
        assert!(
            shown.contains(&format!("\"title\": \"{title}\"")) && shown.contains("\"2027\""),
            "{title}: {shown}"
        );
        repo.run(&["label", "add", "more", "T1"]).fine();
        repo.run(&["title", "T1", title]).fine();
        assert!(
            repo.run(&["show", "T1", "--format", "json"])
                .fine()
                .out
                .contains(&format!("\"title\": \"{title}\""))
        );
    }
    assert!(repo.run(&["list", "--where", "label:on"]).fine().out.contains("1e5"));
}

#[test]
fn a_title_is_only_quoted_if_it_must_be() {
    let repo = Repo::new();
    repo.task("T00001");
    for (title, written) in [
        ("Don't stop", "Don't stop"),
        ("C# thing", "C# thing"),
        ("Äpfel", "Äpfel"),
        ("a:b", "a:b"),
        ("a: b", "\"a: b\""),
        ("404", "\"404\""),
    ] {
        repo.run(&["title", "T1", title]).fine();
        assert!(
            repo.read(FIRST).contains(&format!("\ntitle: {written}\n")),
            "{}",
            repo.read(FIRST)
        );
    }
}

#[test]
fn settings_are_plain_numbers_and_switches() {
    let set = |text: &str| {
        let repo = Repo::new();
        repo.write(".plan/config.yml", text);
        repo.run(&["check"])
    };
    for good in [
        "stale_days: 8",
        "graph: {detail: yes}",
        "branches: {trailer: Off}",
        "work: {hours_per_day: 7.5}",
        "",
        "# nothing yet\n",
    ] {
        set(good).fine();
    }
    for bad in [
        "stale_days: 010",
        "stale_days: 1:30",
        "stale_days: 1_000",
        "stale_days: 0b11",
        "stale_days: 0",
        "graph: {detail: 1}",
    ] {
        let did = set(bad);
        assert!(
            format!("{}{}", did.out, did.err).contains(bad.split([':', '{']).next().unwrap()) && did.code == 1,
            "{bad}: {did:?}"
        );
    }
    for nothing in ["false", "0", "[]", "''"] {
        let did = set(nothing).refused();
        assert!(
            format!("{}{}", did.out, did.err).contains("must be a mapping of settings"),
            "{nothing}: {did:?}"
        );
    }
}

/// A trailer called `on` is one, not a switch.
#[test]
fn a_trailer_may_be_called_on() {
    let repo = Repo::new();
    repo.write(".plan/config.yml", "trailers: {on: in-progress, closes: done}\n");
    repo.run(&["check"]).fine();
    assert!(repo.run(&["config"]).fine().out.contains("\"on\": \"in-progress\""));
}

#[test]
fn the_end_of_the_frontmatter_needs_no_more_than_its_line() {
    for (before, after) in [
        ("---\n", "---"),
        ("---\n", "--- \n"),
        ("--- \n", "---\n"),
        ("---\n", "---\t"),
    ] {
        let repo = Repo::new();
        repo.write(
            FIRST,
            &format!("{before}id: T00001\ntitle: One\nkind: task\nstatus: todo\n{after}"),
        );
        assert!(repo.run(&["list"]).fine().out.contains("One"), "{before:?} {after:?}");
        repo.run(&["status", "in-progress", "T1"]).fine();
        assert!(
            repo.read(FIRST).contains("\nstatus: in-progress\n"),
            "{}",
            repo.read(FIRST)
        );
        repo.run(&["list"]).fine();
    }
}

#[test]
fn a_search_takes_a_field_in_any_case_and_refuses_an_id_nothing_has() {
    let repo = Repo::new();
    repo.task("T00001");
    repo.item("T00002", "title: Under\nkind: task\nstatus: todo\nparent: T00001", "");
    let found = |query: &str| repo.run(&["list", "--where", query]);
    assert!(found("Status:todo ID:t1").fine().out.contains("Item T00001"));
    assert!(found("in:t1").fine().out.contains("Under"));
    for query in ["id:T99999", "in:T99999", "IN:99999", "id:nonsense"] {
        let did = found(query);
        assert!(
            did.code == 2 && did.err.contains("no item has the id"),
            "{query}: {did:?}"
        );
    }
}

#[test]
fn a_command_means_only_what_was_typed() {
    let repo = Repo::new();
    repo.task("T00001");
    for days in ["-5", "0", "x"] {
        assert_eq!(repo.run(&["--stale-days", days, "list"]).code, 2, "{days}");
    }
    assert_eq!(repo.run(&["list", "--dep", "1"]).code, 2, "--depth, cut short");
    let did = repo.run(&["people", "add"]).refused(); // with nothing on stdin
    assert!(did.err.contains("nothing was given"), "{did:?}");
    // One word takes a value away, whichever it is.
    for field in ["estimate", "due", "owner"] {
        repo.run(&[field, "none", "T1"]).fine();
        repo.run(&[field, "clear", "T1"]).refused();
    }
}

#[test]
fn forced_colour_breaks_no_lines() {
    let repo = Repo::new();
    repo.item(
        "T00001",
        &format!("title: {}\nkind: task\nstatus: todo", "long ".repeat(20).trim()),
        "",
    );
    let did: Did = repo
        .hark(&["list"])
        .env("FORCE_COLOR", "1")
        .env("COLUMNS", "40")
        .output()
        .unwrap()
        .into();
    assert!(
        did.out.contains("\u{1b}[") && did.out.lines().next().unwrap().matches("long").count() == 20,
        "{did:?}"
    );
}

#[test]
fn a_due_date_comes_from_the_nearest_that_has_it() {
    let repo = Repo::new();
    let due = |id: &str, title: &str, more: &str| {
        repo.item(id, &format!("title: {title}\nkind: task\nstatus: todo\n{more}"), "")
    };
    due("T00001", "Top", "due: 2031-01-02");
    due("T00002", "Middle", "due: 2031-01-02\nparent: T00001");
    due("T00003", "Leaf", "parent: T00002");
    let shown = repo.run(&["show", "T3"]).fine().out;
    assert!(
        shown.contains("2031-01-02") && shown.lines().any(|l| l.contains("2031-01-02") && l.contains("T00002")),
        "{shown}"
    );
    let own = repo.run(&["show", "T2"]).fine().out;
    assert!(
        own.lines().any(|l| l.contains("2031-01-02") && !l.contains("T00001")),
        "{own}"
    );
}
