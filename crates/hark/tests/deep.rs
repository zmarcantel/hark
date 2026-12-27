//! `--team --deep`: some teams with all the teams in them, for whoever leads teams of teams.

#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;
#[path = "common/screen.rs"]
#[allow(dead_code)] // each test needs some of it
mod screen;

use common::Repo;
use screen::{Screen, env};
use serde_json::{Value, json};

/// Three deep, with work only at the bottom, and a wait between two of them.
fn plan() -> Repo {
    let repo = Repo::with_git();
    let people = ["ana", "ben", "cat", "dan"].map(|p| format!("{p}:\n  name: {p}\n"));
    repo.write(".plan/people.yml", &people.concat());
    repo.write(
        ".plan/teams.yml",
        "trust:\n  leads:\n    - ana\ntrust.id:\ntrust.id.keys:\n  members:\n    - ben\ntrust.id.login:\n  members:\n    - cat\ntrusty:\n  members:\n    - dan\n",
    );
    let item = |id: &str, kind: &str, more: &str, requires: &str| {
        let front = format!("title: Item {id}\nkind: {kind}\nstatus: {more}");
        let (needs, link) = match requires {
            "" => (String::new(), String::new()),
            on => (
                format!("\nrequires: [{on}]"),
                format!("\n## Links\n\n- Requires: [{on}]({on}-x.md)\n"),
            ),
        };
        repo.item(id, &(front + &needs), &link);
    };
    item("T00001", "milestone", "todo\ndue: 2020-01-01", "");
    item("T00002", "milestone", "todo\ndue: 2099-01-01", "");
    let begun = "in-progress\nstarted: 2020-01-01\nassignees: [ben]\nestimate: {total: 1d}\nparent: T00001";
    item("T00003", "task", &format!("{begun}\nteams: [trust.id.keys]"), "");
    // Between two of them.
    item(
        "T00004",
        "task",
        "todo\nteams: [trust.id.login]\nestimate: {total: 2d}",
        "T00003",
    );
    // With a date of its own that has passed, in a milestone that's in good time.
    item(
        "T00005",
        "task",
        "todo\nteams: [trust.id.login]\ndue: 2020-02-02\nestimate: {total: 1d}\nparent: T00002",
        "",
    );
    // One that's called nearly the same.
    item("T00006", "task", "todo\nteams: [trusty]\nestimate: {total: 4d}", "");
    item(
        "T00007",
        "task",
        "todo\nteams: [trust.id.keys]\nestimate: {total: 1d}",
        "T00006",
    );
    repo.commit("Plan");
    repo
}

fn said(repo: &Repo, line: &str) -> String {
    let mut hark = repo.hark(&line.split(' ').collect::<Vec<_>>());
    let did: common::Did = hark.env("HARK_ME", "ana").output().unwrap().into();
    did.fine().out
}

fn data(repo: &Repo, line: &str) -> Value {
    serde_json::from_str(&said(repo, &format!("{line} --format json"))).unwrap()
}

fn ids(all: &Value) -> Vec<&str> {
    all.as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect()
}

const ALL: [&str; 4] = ["trust", "trust.id", "trust.id.keys", "trust.id.login"];

#[test]
fn a_standup_has_what_each_team_has() {
    let repo = plan();
    let without = data(&repo, "standup --team trust");
    assert_eq!(
        (&without["in_progress"], &without["by_team"]),
        (&json!([]), &Value::Null)
    );
    let has = data(&repo, "standup --team trust --deep");
    assert_eq!((&has["teams"], &has["deep"]), (&json!(ALL), &json!(["trust"])));
    assert_eq!(ids(&has["blocked"]), ["T00004", "T00007"]);
    let team = |team: &str, begun: Value, blocked: Value, late: Value, untaken: u32| json!({"team": team, "in_progress": begun, "blocked": blocked, "late": late, "untaken": untaken});
    let want = json!([
        team("trust", json!([]), json!([]), json!([]), 0),
        team("trust.id", json!([]), json!([]), json!([]), 0),
        team("trust.id.keys", json!(["T00003"]), json!(["T00007"]), json!([]), 1),
        team("trust.id.login", json!([]), json!(["T00004"]), json!(["T00005"]), 2),
    ]);
    assert_eq!(has["by_team"], want);
    // Hers, with none named.
    assert_eq!(data(&repo, "standup --team --deep")["by_team"], want);

    let text = said(&repo, "standup --team trust --deep");
    for line in [
        "Standup for trust with all in it",
        "  trust.id.keys  1 blocked, 1 in progress, 1 untaken\n",
        "  trust.id.login  1 late, 1 blocked, 2 untaken\n    ○ T00005",
        "Nothing under way: trust, trust.id\n",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    let (_, also) = text.split_once("Also late").unwrap();
    assert!(also.contains("T00001") && !also.contains("T00002"), "{text}");
    let one = said(&repo, "standup --team trust --deep -n 1");
    assert!(one.contains("and 1 more: hark standup --team trust.id.login"), "{one}");
}

#[test]
fn what_they_wait_for_from_each_other_is_left_out() {
    let repo = plan();
    assert_eq!(
        ids(&data(&repo, "waiting --team trust.id.login")["from_others"]),
        ["T00003"]
    );
    let has = data(&repo, "waiting --team trust --deep");
    assert_eq!(
        (ids(&has["from_others"]), ids(&has["for_others"])),
        (vec!["T00006"], vec![])
    );
    let has = data(&repo, "waiting --team trusty --deep");
    assert_eq!(
        (ids(&has["from_others"]), ids(&has["for_others"])),
        (vec![], vec!["T00006"])
    );
}

#[test]
fn a_workload_has_a_line_for_each_and_what_will_be_late() {
    let repo = plan();
    let has = data(&repo, "workload --team trust --deep");
    let each: Vec<(&str, f64)> = has["teams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["team"].as_str().unwrap(), t["hours"].as_f64().unwrap()))
        .collect();
    assert_eq!(each, ALL.into_iter().zip([0.0, 0.0, 16.0, 24.0]).collect::<Vec<_>>());
    assert_eq!((&has["below"], &has["total"]["items"]), (&json!([]), &json!(4)));
    let text = said(&repo, "workload --team trust --deep");
    let (keys, login) = text.split_once("trust.id.login").unwrap();
    assert!(keys.contains("T00001"), "{text}");
    // Only something in it is late.
    assert!(!login.contains("T00002"), "{text}");
    assert!(login.contains("Nothing open: trust, trust.id\n"), "{text}");
}

#[test]
fn it_goes_with_a_team_and_leaves_out_what_someone_did() {
    let repo = plan();
    assert_ne!(repo.run(&["standup", "--deep"]).code, 0);
    assert_ne!(repo.run(&["standup", "--everyone", "--deep"]).code, 0);
    assert_eq!(ids(&data(&repo, "next --team trust --deep")["ready"]), ["T00005"]);
    said(&repo, "teams show -trust.id.login");
    assert_eq!(data(&repo, "next --team --deep")["teams"], json!(ALL[..3]));
    // One that's named is meant, and so are those in it.
    assert_eq!(data(&repo, "next --team trust --deep")["teams"], json!(ALL));
}

#[test]
fn the_terminal_ui_has_the_workload_of_all_below() {
    let repo = plan();
    let mut s = Screen::with(&repo.plan(), &env(Some("ana")), (120, 34));
    s.press("T").sees("and all below it").press("home down down down enter");
    s.sees("trust and below");
    s.press("ctrl+p").say("workload").press("enter");
    s.sees("trust.id.login");
    s.sees("Nothing open: trust, trust.id");
}
