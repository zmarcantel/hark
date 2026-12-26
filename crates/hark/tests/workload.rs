//! `hark workload`: how much each person and team has, by milestone, against when it's due.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::float_cmp
)]

mod common;

use common::Repo;
use serde_json::{Value, json};

fn item(repo: &Repo, id: &str, kind: &str, more: &str) {
    repo.item(id, &format!("title: Item {id}\nkind: {kind}\nstatus: todo{more}"), "");
}

fn plan() -> Repo {
    let repo = Repo::new();
    repo.write(
        ".plan/people.yml",
        "ana:\n  name: Ana\nben:\n  name: Ben\ncat:\n  name: Cat\nold:\n  left: 2020-01-01\n",
    );
    repo.write(
        ".plan/teams.yml",
        "ux:\n  leads:\n    - cat\n  members:\n    - ana\nux.web:\n  members:\n    - ben\nads:\n  members:\n    - ben\n",
    );
    item(&repo, "T00001", "milestone", "\ndue: 2020-02-03");
    item(&repo, "T00002", "milestone", "");
    let est = |d: u32| format!("\nestimate:\n  total: {d}d");
    item(
        &repo,
        "T00003",
        "task",
        &format!("\nparent: T00001\nassignees: [ana]{}", est(3)),
    );
    item(
        &repo,
        "T00004",
        "task",
        &format!("\nparent: T00001\nassignees: [ana, ben]{}", est(2)),
    );
    item(&repo, "T00005", "task", "\nparent: T00002\nassignees: [ana]");
    item(&repo, "T00006", "task", &format!("\nteams: [ux, ads]{}", est(4)));
    item(&repo, "T00007", "decision", "\nowner: ben");
    item(&repo, "T00008", "task", &format!("\nteams: [ux.web]{}", est(1)));
    // Under a task, which is then no work of its own.
    item(
        &repo,
        "T00009",
        "task",
        &format!("\nparent: T00002\nassignees: [ben]{}", est(9)),
    );
    item(
        &repo,
        "T0000A",
        "task",
        &format!("\nparent: T00009\nassignees: [ben]{}", est(2)),
    );
    repo
}

fn of(repo: &Repo, line: &str) -> Value {
    let line = format!("workload {line} --format json");
    let args: Vec<&str> = line.split_whitespace().collect();
    serde_json::from_str(&repo.run(&args).fine().out).unwrap()
}

/// Who, or which team, with how many hours, and how many items.
fn each(all: &Value, name: &str) -> Vec<(String, f64, u64)> {
    let one = |v: &Value| {
        (
            v[name].as_str().unwrap().to_owned(),
            v["hours"].as_f64().unwrap(),
            v["items"].as_u64().unwrap(),
        )
    };
    all.as_array().unwrap().iter().map(one).collect()
}

fn want(all: &[(&str, f64, u64)]) -> Vec<(String, f64, u64)> {
    all.iter()
        .map(|(name, hours, items)| ((*name).to_owned(), *hours, *items))
        .collect()
}

#[test]
fn each_person_has_their_share_by_milestone() {
    let repo = plan();
    let all = of(&repo, "");
    // The most first; who left isn't there, and who has nothing is.
    assert_eq!(
        each(&all["people"], "handle"),
        want(&[("ana", 32.0, 3), ("ben", 24.0, 3), ("cat", 0.0, 0)])
    );
    let ana = &all["people"][0]["by_milestone"];
    assert_eq!(ana[0]["milestone"], "T00001");
    assert_eq!(
        (&ana[0]["hours"], &ana[0]["due"], &ana[0]["at_risk"]),
        (&json!(32.0), &json!("2020-02-03"), &json!(true))
    );
    assert_eq!(
        (&ana[1]["milestone"], &ana[1]["unestimated"], &ana[1]["due"]),
        (&json!("T00002"), &json!(1), &Value::Null)
    );
    let ben = &all["people"][1]["by_milestone"];
    assert_eq!(ben[2]["milestone"], Value::Null);
    assert_eq!(ben[2]["decisions"], 1);
    assert_eq!(all["nobodys"]["hours"], 40.0);
    // What's shared adds up.
    assert_eq!(
        (&all["total"]["hours"], &all["total"]["items"]),
        (&json!(96.0), &json!(7))
    );
}

#[test]
fn what_several_teams_have_is_under_each_and_once_in_the_total() {
    let repo = plan();
    let all = of(&repo, "--team ux,ads");
    assert_eq!(each(&all["teams"], "team"), want(&[("ux", 72.0, 4), ("ads", 64.0, 3)]));
    assert_eq!(all["teams"][0]["untaken"]["hours"], 32.0);
    assert_eq!(each(&all["below"], "team"), want(&[("ux.web", 40.0, 3)]));
    assert_eq!(all["total"]["hours"], 96.0);
    let people: Vec<_> = each(&all["people"], "handle")
        .into_iter()
        .map(|(who, ..)| who)
        .collect();
    assert_eq!(people, ["ana", "ben", "cat"]);
    assert_eq!(all["nobodys"], Value::Null);
}

/// Someone who's leaving is said to be, and it stands out if their work goes on after that.
#[test]
fn who_is_leaving_is_said_beside_their_work() {
    let repo = plan();
    let soon = jiff::ZonedDateTime::now()
        .date()
        .checked_add(jiff::Span::new().days(3))
        .unwrap();
    let who =
        format!("ana:\n  name: Ana\n  left: {soon}\nben:\n  name: Ben\n  left: 2999-01-31\ncat:\n  left: 2999-02-28\n");
    repo.write(".plan/people.yml", &who);
    let all = of(&repo, "");
    let left = |n: usize| {
        (
            all["people"][n]["left"].clone(),
            all["people"][n]["runs_past_left"].clone(),
        )
    };
    assert_eq!(left(0), (json!(soon.to_string()), json!(true)));
    assert_eq!(left(1), (json!("2999-01-31"), json!(false)));
    let said = repo.run(&["workload"]).fine().out;
    for text in [
        format!("Ana (ana)  4d left · 1 not estimated  leaves after {soon}, before all of it is likely done\n"),
        "1 decision  leaves after 2999-01-31\n".to_owned(),
        "Nothing open: cat (leaves after 2999-02-28)".to_owned(),
    ] {
        assert!(said.contains(&text), "{text}: {said}");
    }
}

/// Something else of theirs with no likely date doesn't hide that.
#[test]
fn work_that_outlasts_someone_is_said_whatever_else_they_have() {
    let repo = plan();
    let soon = jiff::ZonedDateTime::now()
        .date()
        .checked_add(jiff::Span::new().days(3))
        .unwrap();
    repo.write(".plan/people.yml", &format!("ana:\n  left: {soon}\nben:\ncat:\n"));
    item(
        &repo,
        "T00021",
        "task",
        "\nparent: T00001\nassignees: [ana]\nrequires:\n  - external: a vendor",
    );
    let ana = &of(&repo, "--for ana")["people"][0];
    assert_eq!(ana["by_milestone"][1]["likely"], Value::Null, "{ana}");
    assert_eq!(ana["runs_past_left"], true, "{ana}");
}

#[test]
fn one_person_or_one_milestone() {
    let repo = plan();
    let ben = of(&repo, "--for ben");
    assert_eq!(each(&ben["people"], "handle"), want(&[("ben", 24.0, 3)]));
    let first = of(&repo, "--where in:T00001");
    assert_eq!(
        each(&first["people"], "handle"),
        want(&[("ana", 32.0, 2), ("ben", 8.0, 1), ("cat", 0.0, 0)])
    );
    let said = repo.run(&["workload"]).fine().out;
    for text in [
        "Ana (ana)  4d left · 1 not estimated",
        "T00001  Item T00001  4d left  due 2020-02-03, likely done",
        "Nothing open: cat",
        "Nobody",
        "In all",
    ] {
        assert!(said.contains(text), "{text}: {said}");
    }
}
