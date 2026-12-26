//! `hark report`: where a plan stands, for people without hark.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;

use std::sync::Arc;

use common::Repo;
use hark_core::{
    change::workspace::Loaded,
    config::Env,
    history::forecast,
    plan::{Plan, query::Query},
    show::report::{Asked, Form, draw},
};
use jiff::civil::date;
use serde_json::Value;

const PEOPLE: &str = "\
ana:
  name: Ana Souza
  emails: [ana@example.com]
  away: [2027-01-05..2027-01-08]
ben:
  name: Ben Okafor
  emails: [ben@private.example]
";

const FORMS: [&str; 4] = ["html", "md", "csv", "json"];

fn commit_on(repo: &Repo, day: &str, message: &str) {
    repo.git(&["add", "-A"]).fine();
    let at = format!("{day}T12:00:00");
    let mut commit = repo.command("git");
    commit.args(["commit", "-q", "--no-verify", "-m", message]);
    commit.env("GIT_COMMITTER_DATE", &at).env("GIT_AUTHOR_DATE", &at);
    assert!(commit.status().unwrap().success());
}

/// A plan that has some of everything, begun on the 14th of December, 2026.
fn plan() -> Repo {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", PEOPLE);
    repo.write(".plan/teams.yml", "printing:\n  people: [ben]\n");
    repo.item(
        "T00001",
        "title: The first release\nkind: milestone\nstatus: todo\ndue: 2026-12-28\nowner: ana",
        "\nWhat the board mustn't read.\n",
    );
    repo.item(
        "T00002",
        "title: Print the labels\nkind: task\nstatus: in-progress\nparent: T00001\nassignees: [ana]\nestimate: {total: 2d}\nstarted: 2026-12-14",
        "\n## Notes\n\nBen's landlord is late again.\n",
    );
    repo.item(
        "T00003",
        "title: Which printer?\nkind: decision\nstatus: todo\nparent: T00001\nowner: ben",
        "",
    );
    repo.item(
        "T00004",
        "title: Ship it\nkind: task\nstatus: todo\nparent: T00001\nassignees: [ben]\nestimate: {total: 1d}\nrequires:\n  - T00002\n  - {event: {what: The paper arrives, expected: 2026-12-21}}",
        "\n## Links\n\n- Requires: [T00002: Print the labels](T00002-x.md)\n",
    );
    repo.item(
        "T00005",
        "title: Secret merger\nkind: milestone\nstatus: todo\nlabels: [secret]",
        "",
    );
    repo.item("T00006", "title: Buy the rival\nkind: task\nstatus: todo\nparent: T00005\nlabels: [secret]\nestimate: {total: 1d}\nassignees: [ana]", "");
    commit_on(&repo, "2026-12-14", "Zebra-crossing commit");
    repo.git(&["tag", "v1"]).fine();
    repo
}

/// It changes: more work, a finished task, another person, days off.
fn later(repo: &Repo) {
    repo.item(
        "T00002",
        "title: Print the labels\nkind: task\nstatus: in-progress\nparent: T00001\nassignees: [ana]\nestimate: {total: 9d}\nstarted: 2026-12-14",
        "\n## Notes\n\nBen's landlord is late again.\n",
    );
    repo.item(
        "T00007",
        "title: Order the paper\nkind: task\nstatus: done\nparent: T00001\nassignees: [ben]\nfinished: 2026-12-15",
        "",
    );
    repo.write(
        ".plan/people.yml",
        &format!("{PEOPLE}  away: [2027-01-11..2027-01-15]\n"),
    );
    commit_on(repo, "2026-12-16", "Zebra-crossing again");
}

/// What the command says on the 17th of December, whatever day it is.
fn report(repo: &Repo, args: &[&str]) -> String {
    let after = |name: &str| args.iter().position(|a| *a == name).map(|n| args[n + 1]);
    let plan = plan_on(repo);
    let wanted = after("--where").map(|text| text.parse::<Query>().unwrap());
    let matcher = wanted.as_ref().map(|q| q.matcher(&plan));
    let asked = Asked {
        root: args.first().and_then(|id| plan.get(id)),
        since: after("--since"),
        wanted: &|item| matcher.as_ref().is_none_or(|m| m.matches(item)),
        is_narrowed: matcher.is_some(),
        people: args.contains(&"--people"),
    };
    let form = after("--format").unwrap_or("md").parse::<Form>().unwrap();
    draw(&hark_core::show::report::report(&plan, &asked).unwrap(), form).unwrap()
}

fn plan_on(repo: &Repo) -> Plan {
    let env = Env {
        today: Some(date(2026, 12, 17)),
        ..Env::default()
    };
    Loaded::load(&repo.plan(), &Arc::new(env)).plan
}

fn json(repo: &Repo, args: &[&str]) -> Value {
    serde_json::from_str(&report(repo, &[args, &["--format", "json"]].concat())).unwrap()
}

/// The text of items, emails, commits, who does what, and who is away.
#[test]
fn whats_private_is_in_none_of_them() {
    let repo = plan();
    later(&repo);
    let never = [
        "mustn't read",
        "landlord",
        "example.com",
        "private.example",
        "Zebra",
        "ana@",
        "away",
    ];
    let only_if_asked = ["Ana", "Ben", "ana", "ben", "printing"];
    for form in FORMS {
        let said = report(&repo, &["--since", "v1", "--format", form]);
        assert!(
            said.contains("Print the labels") || said.contains("The first release"),
            "{form}: {said}"
        );
        let words = |w: &&&str| said.split(|c: char| !c.is_alphanumeric()).any(|part| part == **w);
        assert_eq!(never.iter().filter(|w| said.contains(**w)).count(), 0, "{form}: {said}");
        assert_eq!(only_if_asked.iter().filter(words).count(), 0, "{form}: {said}");
        assert!(
            !said.contains("2027-01-11") && !said.contains("2027-01-08"),
            "{form}: {said}"
        );
        let named = report(&repo, &["--since", "v1", "--format", form, "--people"]);
        assert!(named.contains("Ana Souza"), "{form}: {named}");
        let still: Vec<_> = never[..6].iter().filter(|w| named.contains(**w)).collect();
        assert!(still.is_empty(), "{form}: {still:?} in {named}");
    }
}

#[test]
fn what_a_query_leaves_out_is_neither_named_nor_counted() {
    let repo = plan();
    // Something shown waits for what isn't.
    repo.item(
        "T00008",
        "title: Tell everyone\nkind: milestone\nstatus: todo\ndue: 2026-12-18\nrequires:\n  - T00006",
        "\n## Links\n\n- Requires: [T00006: Buy the rival](T00006-x.md)\n",
    );
    repo.item(
        "T00006",
        "title: Buy the rival\nkind: task\nstatus: todo\nparent: T00005\nlabels: [secret]\nestimate: {total: 1d}\nrequires:\n  - {event: {what: The bank says yes}}",
        "",
    );
    commit_on(&repo, "2026-12-15", "More");
    for form in FORMS {
        let said = report(
            &repo,
            &[
                "--since",
                "v1",
                "--where",
                "-label:secret",
                "--people",
                "--format",
                form,
            ],
        );
        assert!(said.contains("Tell everyone"), "{form}: {said}");
        for hidden in ["T00005", "T00006", "rival", "merger", "bank"] {
            assert!(!said.contains(hidden), "{form}: {hidden} in {said}");
        }
    }
    let all = report(&repo, &["--format", "md"]);
    assert!(
        all.contains("no date yet: event \"The bank says yes\" on T00006"),
        "{all}"
    );
}

#[test]
fn it_says_whats_late_and_what_moved() {
    let repo = plan();
    later(&repo);
    let said = json(&repo, &["--since", "v1"]);
    let milestones = said["milestones"].as_array().unwrap();
    let first = milestones.iter().find(|m| m["id"] == "T00001").unwrap();
    assert_eq!(
        (&first["title"], &first["late"]),
        (&"The first release".into(), &true.into()),
        "{said:#}"
    );
    assert_eq!(
        (&first["done"], &first["work"], &first["decisions"]),
        (&1.into(), &3.into(), &1.into())
    );
    assert!(
        first["moved_days"].as_i64().unwrap() > 0 && first["was_there"] == true,
        "{first:#}"
    );
    let why = first["why"].to_string();
    assert!(
        why.contains("Print the labels: estimate 2d → 9d (6 working days later)"),
        "{why}"
    );
    assert_eq!(said["finished"][0]["title"], "Order the paper");
    assert_eq!(said["decisions"][0]["title"], "Which printer?");
    assert_eq!(said["waits"][0]["what"], "The paper arrives");
    // The same dates as the forecast's.
    let forecast = forecast::milestones(&plan_on(&repo), None, Some("v1")).unwrap();
    let forecast = serde_json::to_value(forecast).unwrap();
    for (a, b) in said["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .zip(forecast["milestones"].as_array().unwrap())
    {
        assert_eq!(
            (&a["id"], &a["likely"], &a["late"]),
            (&b["id"], &b["done"]["day"], &b["is_late"])
        );
        assert_eq!(a["was_likely"], b["before"]["done"]["day"]);
    }
}

#[test]
fn one_milestone_has_what_it_needs() {
    let repo = plan();
    repo.item("T00009", "title: Elsewhere?\nkind: decision\nstatus: todo", "");
    repo.item(
        "T00006",
        "title: Buy the rival\nkind: task\nstatus: todo\nparent: T00005\nrequires:\n  - T00009",
        "\n## Links\n\n- Requires: [T00009: Elsewhere?](T00009-x.md)\n",
    );
    let said = json(&repo, &["T00005"]);
    assert_eq!(said["title"], "Secret merger");
    let ids = |list: &str| -> Vec<String> {
        let list = said[list].as_array().unwrap().iter();
        list.map(|i| i["id"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(ids("milestones"), ["T00005"]);
    assert_eq!(ids("items"), ["T00005", "T00006"]);
    assert_eq!(ids("decisions"), ["T00009"]);
}

#[test]
fn a_title_is_shown_as_it_was_typed() {
    let repo = Repo::with_git();
    repo.item(
        "T00001",
        "title: '<script>alert(\"1\")</script> & *more* | [x](y)'\nkind: milestone\nstatus: todo",
        "",
    );
    repo.item(
        "T00002",
        "title: '=SUM(1, \"2\")'\nkind: task\nstatus: todo\nparent: T00001",
        "",
    );
    let page = report(&repo, &["--format", "html"]);
    assert!(!page.contains("<script") && page.contains("&lt;script&gt;"), "{page}");
    assert!(page.contains("*more* | [x](y)"), "{page}");
    let text = report(&repo, &[]);
    assert!(
        text.contains(r#"\<script\>alert("1")\</script\> \& \*more\* \| \[x\](y)"#),
        "{text}"
    );
    let sheet = report(&repo, &["--format", "csv"]);
    assert!(
        sheet.contains(r#",task,todo,"<script>alert(""1"")</script> & *more* | [x](y)""#),
        "{sheet}"
    );
    assert!(sheet.contains(r#"T00002,"'=SUM(1, ""2"")","#), "{sheet}");
}

/// It's one file: nothing in it runs, and nothing is fetched.
#[test]
fn the_page_stands_alone() {
    let repo = plan();
    let page = report(&repo, &["--format", "html"]);
    assert!(page.starts_with("<!doctype html>") && page.trim_end().ends_with("</html>"));
    for never in ["<script", "src=", "<link", "@import", "url(", "http://", "https://"] {
        assert!(!page.contains(never), "{never}");
    }
}

#[test]
fn the_files_name_says_which_it_is() {
    let repo = plan();
    for (name, starts) in [
        ("a.html", "<!doctype"),
        ("a.md", "# Where"),
        ("a.csv", "\u{feff}Id,"),
        ("a.json", "{"),
    ] {
        repo.run(&["report", "-o", name]).fine();
        assert!(repo.read(name).starts_with(starts), "{name}");
    }
    let refused = repo.run(&["report", "-o", "a.pdf"]);
    assert!(refused.err.contains(".html, .md, .csv, or .json"), "{refused:?}");
    repo.run(&["report", "-o", "a.txt", "--format", "md"]).fine();
    // As empty a plan as there is.
    let none = Repo::with_git();
    assert!(report(&none, &[]).contains("No milestone is open."));
}

/// Finished and put away between the two is finished all the same.
#[test]
fn whats_archived_since_was_still_finished() {
    let repo = plan();
    repo.run(&["status", "done", "T00006", "T00005"]).fine();
    commit_on(&repo, "2026-12-15", "Done");
    repo.run(&["archive", "T00005"]).fine();
    let said = json(&repo, &["--since", "v1"]);
    let titles: Vec<_> = said["finished"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| &f["title"])
        .collect();
    assert_eq!(titles, ["Secret merger", "Buy the rival"], "{said:#}");
    let said = json(&repo, &["--since", "v1", "--where", "kind:decision"]);
    assert_eq!(said["finished"], Value::Array(Vec::new()));
}

/// The guide has every name that's in the JSON.
#[test]
fn the_guide_says_what_the_json_has() {
    fn names(of: &Value, out: &mut std::collections::BTreeSet<String>) {
        match of {
            Value::Object(map) => map.iter().for_each(|(name, value)| {
                out.insert(name.clone());
                names(value, out);
            }),
            Value::Array(all) => all.iter().for_each(|v| names(v, out)),
            _ => {}
        }
    }
    let repo = plan();
    later(&repo);
    let mut all = std::collections::BTreeSet::new();
    names(&json(&repo, &["--since", "v1", "--people"]), &mut all);
    let page = include_str!("../../../docs/guide/reports.md");
    let said = page.split("## What's in the JSON").nth(1).unwrap();
    let missing: Vec<_> = all.iter().filter(|n| !said.contains(&format!("`{n}`"))).collect();
    assert!(missing.is_empty() && all.len() > 25, "{missing:?}");
}
