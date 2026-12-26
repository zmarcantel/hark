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

use std::{fs, sync::Arc};

use common::Repo;
use hark_core::{
    change::workspace::Loaded,
    config::Env,
    history::forecast,
    plan::{Plan, query::Query},
    show::report::{Asked, Form, ItemOrder, Look, MilestoneOrder, draw},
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
    repo.write(".plan/teams.yml", "printing:\n  members: [ben]\n");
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
    let here = plan_on(repo);
    let until = after("--until").map(|to| forecast::until(&here, to).unwrap());
    let plan = until.as_ref().map_or(&here, |u| &u.plan);
    let wanted = after("--where").map(|text| text.parse::<Query>().unwrap());
    let matcher = wanted.as_ref().map(|q| q.matcher(plan));
    let asked = Asked {
        root: args.first().and_then(|id| plan.get(id)),
        since: after("--since"),
        wanted: &|item| matcher.as_ref().is_none_or(|m| m.matches(item)),
        is_narrowed: matcher.is_some(),
        people: args.contains(&"--people"),
        depth: after("--depth").map(|n| n.parse().unwrap()),
        milestones: match after("--sort-milestones") {
            Some("plan") => MilestoneOrder::Plan,
            Some("late") => MilestoneOrder::Late,
            _ => MilestoneOrder::Newest,
        },
        items: match after("--sort-items") {
            Some("plan") => ItemOrder::Plan,
            Some("newest") => ItemOrder::Newest,
            _ => ItemOrder::Impact,
        },
    };
    let form = after("--format").unwrap_or("md").parse::<Form>().unwrap();
    draw(
        &hark_core::show::report::report(&here, until.as_ref(), &asked).unwrap(),
        &Look::of(&here).unwrap(),
        form,
        None,
    )
    .unwrap()
}

fn plan_on(repo: &Repo) -> Plan {
    let env = Env {
        today: Some(date(2026, 12, 17)),
        ..Env::default()
    };
    Loaded::load(&repo.plan(), &Arc::new(env)).plan
}

fn json_of(repo: &Repo, args: &[&str]) -> Value {
    serde_json::from_str(&repo.run(&[args, &["--format", "json"]].concat()).fine().out).unwrap()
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
    // Nor in a number. The decision, the wait, and the milestone each have one that's shown, and two that aren't.
    let repo = Repo::with_git();
    let task = |id: &str, rest: &str| repo.item(id, &format!("title: {id}\nkind: task\n{rest}"), "");
    repo.item("T00001", "title: Outer\nkind: milestone\nstatus: todo", "");
    repo.item(
        "T00002",
        "title: Which?\nkind: decision\nstatus: todo\nparent: T00001",
        "",
    );
    task("T00003", "status: todo\nrequires: [event: {what: a part}]");
    let needs = "parent: T00001\nrequires: [T00002, T00003]";
    task("T00004", &format!("status: todo\n{needs}"));
    task("T00005", &format!("status: todo\nlabels: [secret]\n{needs}"));
    task("T00006", &format!("status: todo\nlabels: [secret]\n{needs}"));
    let counts = |args: &[&str]| {
        let said = json(&repo, args);
        let first = |of: &str, what: &str| said[of][0][what].as_u64().unwrap();
        (
            first("decisions", "holds_up"),
            first("waits", "holds_up"),
            first("milestones", "work"),
        )
    };
    // Those, and the milestone that they're in, which can't be done before them.
    assert_eq!(counts(&["--where", "-label:nothing"]), (4, 3, 3));
    assert_eq!(counts(&["--where", "-label:secret"]), (2, 1, 1));
    let repo = plan();
    repo.item(
        "T00006",
        "title: Buy the rival\nkind: task\nstatus: todo\nparent: T00005\nestimate: {total: 1d}\nrequires:\n  - {event: {what: The bank says yes}}",
        "",
    );
    let all = report(&repo, &["--format", "md"]);
    assert!(
        all.contains("- Buy the rival waits for The bank says yes, with no day given"),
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
        why.contains("Print the labels: now estimated at 9d, not 2d (6 working days later)"),
        "{why}"
    );
    assert_eq!(said["finished"][0]["title"], "The first release");
    assert_eq!(said["finished"][0]["items"][0]["title"], "Order the paper");
    assert_eq!(said["decisions"][0]["title"], "Which printer?");
    assert_eq!(said["waits"][0]["what"], "The paper arrives");
    // By hand: 2d from Monday the 14th, then a day once the paper that's due on the 21st is there, was the 22nd. 9d
    // from Thursday the 17th end on the 29th, and the day after that is the 30th: two after the 28th.
    let day = |name: &str| first[name].as_str().unwrap();
    assert_eq!((day("was_likely"), day("likely")), ("2026-12-22", "2026-12-30"));
    assert_eq!((&first["moved_days"], &first["days_late"]), (&8.into(), &2.into()));
    assert!(report(&repo, &["--since", "v1"]).contains("2 days after it's due"));
    // The same dates as the forecast's.
    let said = json(&repo, &["--since", "v1", "--sort-milestones", "plan"]);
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
        ("a.md", "# "),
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
    let group = &said["finished"][0];
    assert_eq!(
        (&group["title"], &group["done"]),
        (&"Secret merger".into(), &true.into()),
        "{said:#}"
    );
    assert_eq!(group["items"][0]["title"], "Buy the rival", "{said:#}");
    // With no start, it's all that was ever finished, wherever that is now.
    let all = json(&repo, &["--until", "HEAD"]);
    assert_eq!(all["finished"], said["finished"]);
    let said = json(&repo, &["--since", "v1", "--where", "kind:decision"]);
    assert_eq!(said["finished"], Value::Array(Vec::new()));
}

/// Three milestones: one finished, one under way, and one that nobody has begun.
fn finished_in_turn() -> Repo {
    let repo = Repo::with_git();
    let put = |id: &str, rest: &str| repo.item(id, &format!("title: Item {id}\n{rest}"), "");
    put("T00001", "kind: milestone\nstatus: todo");
    put("T00002", "kind: milestone\nstatus: todo");
    put("T00003", "kind: milestone\nstatus: todo");
    put("T00004", "kind: task\nstatus: todo\nparent: T00003");
    commit_on(&repo, "2026-12-01", "Plan");
    repo.git(&["tag", "v0.5.0"]).fine();
    let done = |id: &str, parent: &str, day: u8, more: &str| {
        put(
            id,
            &format!("kind: task\nstatus: done\n{parent}finished: 2026-12-{day:02}{more}"),
        );
    };
    done("T00005", "parent: T00001\n", 2, "");
    done("T00006", "parent: T00001\n", 3, "\nimpact: S");
    done("T00007", "parent: T00001\n", 4, "");
    done("T00008", "parent: T00001\n", 2, "\nimpact: XL");
    put("T00001", "kind: milestone\nstatus: done\nfinished: 2026-12-04");
    commit_on(&repo, "2026-12-04", "One");
    repo.git(&["tag", "v0.6.0"]).fine();
    done("T00009", "parent: T00002\n", 9, "");
    done("T0000A", "", 10, "");
    commit_on(&repo, "2026-12-10", "Two");
    repo
}

/// Each group, by its milestone, with what's in it.
fn groups(said: &Value) -> Vec<String> {
    let id = |v: &Value| {
        v["id"]
            .as_str()
            .map_or("none".to_owned(), |id| id.trim_start_matches("T0000").to_owned())
    };
    let groups = said["finished"].as_array().unwrap().iter();
    let items = |g: &Value| {
        g["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(id)
            .collect::<Vec<_>>()
            .join(" ")
    };
    groups.map(|g| format!("{}: {}", id(g), items(g))).collect()
}

#[test]
fn the_newest_milestone_and_the_weightiest_item_come_first() {
    let repo = finished_in_turn();
    let since = |more: &[&str]| json(&repo, &[&["--since", "0.5"], more].concat());
    // An item that doesn't say how much it matters counts as M, and of those, the newest is first.
    let usual = since(&[]);
    assert_eq!(groups(&usual), ["2: 9", "1: 8 7 5 6", "none: A"]);
    let ids = |said: &Value| -> Vec<String> {
        let all = said["milestones"].as_array().unwrap().iter();
        all.map(|m| m["id"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(ids(&usual), ["T00002", "T00003"]);
    assert_eq!(groups(&since(&["--sort-items", "newest"]))[1], "1: 7 6 8 5");
    let plan = since(&["--sort-items", "plan", "--sort-milestones", "plan"]);
    assert_eq!(groups(&plan), ["2: 9", "1: 8 5 7 6", "none: A"]);
}

#[test]
fn it_can_be_of_a_point_gone_by() {
    let repo = finished_in_turn();
    let then = json(&repo, &["--until", "0.6"]);
    assert_eq!((&then["until"], &then["day"]), (&"v0.6.0".into(), &"2026-12-04".into()));
    // All that was finished by then, and in it; and nothing from after it.
    assert_eq!(groups(&then), ["1: 8 7 5 6"]);
    assert_eq!(
        groups(&json(&repo, &["--since", "v0.6", "--until", "HEAD"])),
        ["2: 9", "none: A"]
    );
    assert!(groups(&json(&repo, &["--since", "0.5", "--until", "v0.5.0"])).is_empty());
    let page = report(&repo, &["--until", "0.6", "--format", "html"]);
    assert!(
        page.contains("at v0.6.0, December 4, 2026") && page.contains("Finished by v0.6.0"),
        "{page}"
    );
    // As the commands have it.
    let said = repo
        .run(&["report", "--until", "0.6", "--sort-items", "newest"])
        .fine()
        .out;
    assert!(
        said.contains("Item T00007\n- Item T00006") && !said.contains("T00009"),
        "{said}"
    );
    let said = repo.run(&["since", "--until", "0.6"]).fine().out;
    assert!(
        said.starts_with("Up to v0.6.0 (") && said.contains("T00005") && !said.contains("T00009"),
        "{said}"
    );
    let from = repo.run(&["since", "0.5", "--until", "0.6"]).fine().out;
    assert!(
        from.starts_with("From v0.5.0 (") && from.contains("T00007") && !from.contains("T00009"),
        "{from}"
    );
    assert_eq!(repo.run(&["since"]).code, 2);
    // All of a version: from its first release, and to its last.
    repo.git(&["tag", "v0.6.1"]);
    let both = repo.run(&["since", "0.6", "--until", "0.6"]).fine().out;
    assert!(
        both.starts_with("From v0.6.0 (") && both.contains("to v0.6.1 (") && both.contains("T00009"),
        "{both}"
    );
    assert_eq!(json(&repo, &["--until", "0.6"])["until"], "v0.6.1");
    // It's that version and no other.
    for other in ["0.7", "0.6.2", "6", "0.6.0.0", "0.x"] {
        let why = repo.run(&["since", other]).refused().err;
        assert!(why.contains(&format!("{other}: not a commit, tag, or branch")), "{why}");
    }
}

/// What to worry about is said first, and in words.
#[test]
fn it_begins_with_what_to_worry_about() {
    let repo = plan();
    later(&repo);
    // The decision's day is its milestone's, the 28th; and one of its own has gone by.
    repo.item(
        "T00008",
        "title: Which paper?\nkind: decision\nstatus: todo\nparent: T00005\ndue: 2026-12-15",
        "",
    );
    commit_on(&repo, "2026-12-16", "Ask");
    let said = json(&repo, &["--since", "v1"]);
    assert_eq!(said["headline"], "1 of 2 milestones is likely to be late.");
    assert_eq!(said["late"], 1);
    assert_eq!(
        said["summary"],
        "1 item finished since v1. 2 decisions to make, 1 of them overdue."
    );
    assert_eq!(
        (&said["decisions"][0]["title"], &said["decisions"][0]["days_overdue"]),
        (&"Which paper?".into(), &2.into())
    );
    assert_eq!(said["in_progress"][0]["title"], "Print the labels");
    assert_eq!(said["in_progress"][0]["milestone"], "The first release");
    let page = report(&repo, &["--since", "v1", "--format", "html"]);
    assert!(
        page.contains("Due Dec 15, 2 days ago") && page.contains("compared with v1 (Dec 14)"),
        "{page}"
    );
    // With no date to meet, it says what's next: not that all is well.
    let none = finished_in_turn();
    let said = json(&none, &["--since", "0.5"]);
    let next = "2 milestones are open. The next, Item T00002, is likely done Dec 17.";
    assert_eq!((&said["headline"], &said["late"]), (&next.into(), &0.into()));
    let page = report(&none, &["--format", "html"]);
    assert!(!page.contains(">Due<") && !page.contains("Since"), "{page}");
}

#[test]
fn the_latest_can_come_first() {
    let repo = Repo::with_git();
    let put = |id: &str, rest: &str| repo.item(id, &format!("title: Item {id}\n{rest}"), "");
    for (n, more) in [
        (1, ""),
        (2, "due: 2026-12-18"),
        (3, "due: 2026-12-01"),
        (4, "due: 2027-06-01"),
    ] {
        put(&format!("T0000{n}"), &format!("kind: milestone\nstatus: todo\n{more}"));
        let held = if n == 4 {
            "\nrequires:\n  - {hold: {why: until spring}}"
        } else {
            ""
        };
        put(
            &format!("T0001{n}"),
            &format!("kind: task\nstatus: todo\nparent: T0000{n}\nestimate: {{total: 1d}}{held}"),
        );
    }
    repo.commit("Plan");
    let said = json(&repo, &["--sort-milestones", "late"]);
    let ids: Vec<&str> = said["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["T00004", "T00003", "T00002", "T00001"]);
    assert_eq!(said["milestones"][0]["why"][0], "Item T00014 is on hold until spring");
    assert_eq!(said["milestones"][1]["days_overdue"], 16);
    // One that has the latest inside it comes with it.
    put("T00005", "kind: milestone\nstatus: todo\ndue: 2027-12-01");
    put(
        "T00003",
        "kind: milestone\nstatus: todo\nparent: T00005\ndue: 2026-12-01",
    );
    let said = json(&repo, &["--sort-milestones", "late"]);
    let ids = said["milestones"].as_array().unwrap().iter();
    let ids: Vec<&str> = ids.map(|m| m["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["T00004", "T00005", "T00003", "T00002", "T00001"]);
}

/// An outer milestone counts what's in those inside it, and they come right after it, whatever the order.
#[test]
fn a_milestone_has_those_inside_it() {
    let repo = Repo::with_git();
    let milestone = |id: &str, rest: &str| {
        repo.item(
            id,
            &format!("title: Goal {id}\nkind: milestone\nstatus: todo{rest}"),
            "",
        );
    };
    let task = |id: &str, over: &str, rest: &str| {
        repo.item(id, &format!("title: Task {id}\nkind: task\nparent: {over}\n{rest}"), "");
    };
    milestone("T00001", "");
    milestone("T00002", "\nparent: T00001");
    milestone("T00003", "\nparent: T00002");
    milestone("T00004", "");
    task("T00005", "T00001", "status: todo");
    task("T00006", "T00002", "status: todo");
    task("T00007", "T00003", "status: todo");
    task("T00008", "T00004", "status: todo");
    commit_on(&repo, "2026-12-13", "Plan");
    repo.git(&["tag", "v1"]);
    let done = |day: &str| format!("status: done\nstarted: {day}\nfinished: {day}");
    task("T00008", "T00004", &done("2026-12-15"));
    commit_on(&repo, "2026-12-15", "Four");
    task("T00007", "T00003", &done("2026-12-16"));
    commit_on(&repo, "2026-12-16", "Three");
    let said = json(&repo, &["--since", "v1"]);
    let rows = said["milestones"].as_array().unwrap().iter();
    let rows: Vec<String> = rows
        .map(|m| format!("{} {} {}/{}", m["id"], m["depth"], m["done"], m["work"]))
        .collect();
    // The third was worked on the last, so what it's in comes before the fourth, and it comes with that.
    assert_eq!(
        rows,
        [
            "\"T00001\" 0 1/3",
            "\"T00002\" 1 1/2",
            "\"T00003\" 2 1/1",
            "\"T00004\" 0 1/1"
        ]
    );
    let groups: Vec<_> = said["finished"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (&g["title"], &g["within"]))
        .collect();
    assert_eq!(
        groups,
        [
            (&"Goal T00003".into(), &"Goal T00002".into()),
            (&"Goal T00004".into(), &Value::Null)
        ]
    );
    // Fewer can be shown, but not without a word on the others.
    milestone("T00003", "\nparent: T00002\ndue: 2026-12-10");
    let less = json(&repo, &["--depth", "1"]);
    let rows = less["milestones"].as_array().unwrap();
    assert_eq!((rows.len(), &rows[0]["work"], &less["late"]), (2, &3.into(), &1.into()));
    let hidden = &rows[0]["hidden"];
    assert_eq!((&hidden["count"], &hidden["overdue"]), (&2.into(), &1.into()));
    assert!(rows[1]["hidden"].is_null());
    assert_eq!(less["headline"], "1 of 4 milestones is overdue.");
    assert_eq!(less["summary"], "Only 2 of the 4 milestones are shown.");
    let page = report(&repo, &["--depth", "1", "--format", "html"]);
    assert!(
        page.contains("2 more inside, 1 overdue") && !page.contains("Goal T00003"),
        "{page}"
    );
    assert!(report(&repo, &["--depth", "2"]).contains("**1 more inside, 1 overdue**"));
    let all = json(&repo, &["--depth", "3"]);
    assert_eq!(all["milestones"].as_array().unwrap().len(), 4);
    assert_eq!(repo.run(&["report", "--depth", "0"]).code, 2);
    // Of one inside, it's the first; and it still says what it's in only if that may be shown.
    let part = json(&repo, &["T00002"]);
    assert_eq!(part["milestones"][0]["depth"], 0);
    let note = "takes in those inside it";
    assert!(report(&repo, &["--format", "html"]).contains(note));
    assert!(!report(&repo, &["T00004", "--format", "html"]).contains(note));
    let hidden = json(&repo, &["--where", "not id:T00002"]);
    assert_eq!(hidden["milestones"][1]["within"], "Goal T00001", "{hidden:#}");
}

#[test]
fn a_project_can_choose_the_order() {
    let repo = finished_in_turn();
    let order = |args: &[&str]| {
        let did = repo.run(&[&["report", "--since", "0.5", "--format", "json"], args].concat());
        let said: Value = serde_json::from_str(&did.out).unwrap();
        let groups = said["finished"].as_array().unwrap().iter();
        let ids = groups.flat_map(|g| g["items"].as_array().unwrap());
        ids.map(|i| i["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
    };
    let (usual, newest) = (order(&[]), order(&["--sort-items", "newest"]));
    assert_ne!(usual, newest);
    repo.write(".plan/config.yml", "report: {sort: {items: newest}}\n");
    assert_eq!(order(&[]), newest);
    assert_eq!(order(&["--sort-items", "impact"]), usual);
    repo.write(".plan/config.yml", "report: {sort: {milestones: soonest}}\n");
    let did = repo.run(&["check"]);
    let why = "report.sort.milestones: must be one of newest, late, plan";
    assert!(did.out.contains(why) || did.err.contains(why), "{did:?}");
}

/// A backlog is a line, by its own name, and what's in it is listed only where a milestone needs it.
#[test]
fn a_backlog_is_one_line() {
    let repo = Repo::with_git();
    let hold = "\nrequires:\n  - {hold: {why: not planned yet}}";
    let task = |id: &str, title: &str, rest: &str| repo.item(id, &format!("title: {title}\nkind: task\n{rest}"), "");
    task("T00001", "Triage", &format!("status: todo{hold}"));
    let both = |says: &str, is: bool| {
        for form in ["md", "html"] {
            let page = report(&repo, &["--format", form]);
            assert_eq!(page.contains(says), is, "{says}: {page}");
        }
    };
    // By itself, it's only something on hold.
    both("On hold: not planned yet", true);
    assert_eq!(json(&repo, &[])["waits"].as_array().unwrap().len(), 1);
    assert_eq!(json(&repo, &[])["backlogs"], serde_json::json!([]));
    repo.item(
        "T00002",
        "title: Which one?\nkind: decision\nstatus: todo\nparent: T00001",
        "",
    );
    task("T00003", "Some day", "status: todo\nparent: T00001");
    task("T00005", "Deeper", "status: todo\nparent: T00003");
    task("T00006", "Over", "status: done\nparent: T00001");
    task("T00007", "Under way", "status: in-progress\nparent: T00001");
    task("T00008", "Secret", "status: todo\nlabels: [internal]\nparent: T00001");
    repo.item("T00004", "title: Launch\nkind: milestone\nstatus: todo", "");
    both("Triage: 4 items, not planned yet", true);
    both("On hold: not planned yet", false);
    for (title, is) in [("Which one?", false), ("Some day", false), ("Under way", true)] {
        both(title, is);
    }
    assert!(report(&repo, &["--format", "md"]).contains("- Under way (not in a planned milestone)"));
    assert!(report(&repo, &["--format", "html"]).contains(">Not in a planned milestone<"));
    let counts = |args: &[&str]| {
        let said = json(&repo, args);
        let count = |of: &str| said[of].as_array().unwrap().len();
        (count("waits"), count("decisions"), count("items"), count("backlogs"))
    };
    assert_eq!(counts(&[]), (0, 0, 8, 1));
    // Of it alone, all of it's told.
    assert_eq!(counts(&["T00001"]), (1, 1, 7, 1));
    assert!(report(&repo, &["T00001"]).contains("Triage: 4 items, not planned yet"));
    assert_eq!(counts(&["T00004"]).3, 0);
    // What's hidden isn't counted.
    let shown = repo.run(&["report", "--where", "-label:internal"]).fine().out;
    assert!(shown.contains("Triage: 3 items, not planned yet"), "{shown}");
    repo.item(
        "T00004",
        "title: Launch\nkind: milestone\nstatus: todo\nrequires: [T00003]",
        "",
    );
    assert_eq!(counts(&[]).0, 1);
    // With nothing left to do in it, or a day when it's over, it isn't one.
    task(
        "T00001",
        "Triage",
        "status: todo\nrequires:\n  - {hold: {why: not planned yet, until: 2099-01-01}}",
    );
    both("Triage: ", false);
    task("T00001", "Triage", &format!("status: todo{hold}"));
    for id in ["T00002", "T00003", "T00005", "T00007", "T00008"] {
        std::fs::remove_file(repo.plan().join(format!("tasks/000/{id}-x.md"))).unwrap();
    }
    assert_eq!(json(&repo, &[])["backlogs"], serde_json::json!([]));
}

/// What's due and can't say when it's done is the worst news there is, so it isn't put with what only has no date.
#[test]
fn whats_due_with_no_likely_date_is_late() {
    let repo = Repo::with_git();
    let milestone =
        |id: &str, rest: &str| repo.item(id, &format!("title: {id}\nkind: milestone\nstatus: todo{rest}"), "");
    milestone("T00001", "\ndue: 2026-12-18\nrequires: [event: {what: a part}]");
    milestone("T00002", "\nrequires: [event: {what: a part}]");
    milestone("T00003", "");
    repo.item(
        "T00004",
        "title: x\nkind: task\nstatus: todo\nparent: T00003\nestimate: {total: 1d}",
        "",
    );
    let said = json(&repo, &[]);
    let headline = "1 of 3 milestones has a due date but no likely one, and 1 more has no likely date.";
    assert_eq!(said["headline"], headline);
    let late = |said: &Value| {
        let each = said["milestones"].as_array().unwrap().iter();
        (
            each.filter(|m| m["late"] == true).count() as u64,
            said["late"].as_u64().unwrap(),
        )
    };
    assert_eq!(late(&said), (1, 1));
    // With one of each, and one of them inside another.
    milestone("T00005", "\ndue: 2026-12-10");
    milestone("T00006", "\ndue: 2026-12-17");
    repo.item(
        "T00007",
        "title: y\nkind: task\nstatus: todo\nparent: T00006\nestimate: {total: 5d}",
        "",
    );
    milestone(
        "T00008",
        "\nparent: T00003\ndue: 2026-12-18\nrequires: [event: {what: a part}]",
    );
    let said = json(&repo, &[]);
    let headline = said["headline"].as_str().unwrap();
    assert!(
        headline.starts_with(
            "1 of 6 milestones is overdue, 1 more is likely to be late, 2 more have a due date but no likely one, and "
        ),
        "{headline}"
    );
    assert_eq!(late(&said), (4, 4));
    let said = json(&repo, &["--depth", "1"]);
    assert_eq!(said["late"], 4);
    let outer = said["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "T00003")
        .unwrap();
    assert_eq!(
        (&outer["hidden"]["late"], &outer["hidden"]["undated"]),
        (&1.into(), &0.into())
    );
}

/// That something was finished holds nothing up, though what waited for it goes before the rest now. By hand: ben had
/// two days' work, to the 15th, and then ana one. Now what matters more is ready, and has the 17th; ben's two days end
/// on Monday the 21st, and ana's on the 22nd.
#[test]
fn finished_work_is_never_why() {
    let repo = Repo::with_git();
    let task = |id: &str, front: &str| repo.item(id, &format!("title: {id}\nkind: task\n{front}"), "");
    repo.write(".plan/people.yml", "ana: {}\nben: {}\n");
    repo.item(
        "T00001",
        "title: Beta\nkind: milestone\nstatus: todo\ndue: 2026-12-18",
        "",
    );
    let first = "parent: T00001\nestimate: {total: 1d}\nassignees: [ana]\nstarted: 2026-12-14\n";
    task("T00002", &format!("status: in-progress\n{first}"));
    task(
        "T00003",
        "status: todo\nparent: T00001\nestimate: {total: 2d}\nassignees: [ben]",
    );
    task(
        "T00004",
        "status: todo\nimpact: XL\nestimate: {total: 1d}\nassignees: [ben]\nrequires: [T00002]",
    );
    task(
        "T00005",
        "status: todo\nparent: T00001\nestimate: {total: 1d}\nassignees: [ana]\nrequires: [T00003]",
    );
    commit_on(&repo, "2026-12-14", "Begin");
    repo.git(&["tag", "v1"]).fine();
    task("T00002", &format!("status: done\nfinished: 2026-12-14\n{first}"));
    let said = json(&repo, &["--since", "v1"]);
    let beta = &said["milestones"][0];
    assert_eq!(
        (&beta["was_likely"], &beta["likely"]),
        (&"2026-12-16".into(), &"2026-12-22".into())
    );
    let why = serde_json::json!(["What's left to do was planned for sooner"]);
    assert_eq!(beta["why"], why, "{beta:#}");
}

/// A project's first two weeks are when its first report is made.
#[test]
fn a_time_before_the_beginning_is_the_beginning() {
    let repo = Repo::with_git();
    repo.item("T00001", "title: Beta\nkind: milestone\nstatus: todo", "");
    repo.item("T00002", "title: One\nkind: task\nstatus: todo\nparent: T00001", "");
    repo.commit("Begin").fine();
    repo.item("T00002", "title: One\nkind: task\nstatus: done\nparent: T00001", "");
    repo.commit("Go on").fine();
    let day = |of: &str| {
        repo.git(&["log", "--reverse", "--format=%cs", of])
            .out
            .lines()
            .next()
            .unwrap()
            .to_owned()
    };
    for since in ["2w", "2020-01-01"] {
        repo.run(&["since", since]).fine();
        repo.run(&["forecast", "--since", since]).fine();
        repo.run(&["forecast", "T00001", "--since", since]).fine();
        repo.run(&["catchup", "--since", since]).fine();
        let said = repo.run(&["report", "--since", since, "--format", "json"]).fine().out;
        let said: Value = serde_json::from_str(&said).unwrap();
        assert_eq!(said["since_day"], day("HEAD"), "{since}");
        assert_eq!(said["milestones"][0]["was_there"], true);
        assert_eq!(said["finished"][0]["items"][0]["title"], "One");
    }
    // With only the end of it here, that isn't the beginning.
    let place = repo.path("less");
    let from = format!("file://{}", repo.path(".").display());
    repo.git(&["clone", "-q", "--depth", "1", &from, place.to_str().unwrap()])
        .fine();
    let less = repo
        .hark(&["report", "--since", "2w"])
        .current_dir(place)
        .output()
        .unwrap();
    assert_eq!(less.status.code(), Some(1));
}

/// The reasons are where someone could be named by the way.
#[test]
fn a_reason_names_nobody_unless_asked() {
    const WHO: &str = "quill: {name: Quillon Marsh}\nwexford: {name: Wexford Dale}\n";
    const NOBODY: &str = "Nobody is there to do Print";
    const DAYS: &str = "The days that people work changed (17 working days later)";
    const GIVEN: &str = "Print: given to someone else (17 working days later)";
    let names = ["quill", "Quillon", "Marsh", "wexford", "Wexford", "Dale", "zephyr"];
    let task =
        |rest: &str| format!("title: Print\nkind: task\nstatus: todo\nparent: T00001\nestimate: {{total: 2d}}\n{rest}");
    let (hers, his, theirs) = (
        task("assignees: [quill]"),
        task("assignees: [wexford]"),
        task("teams: [zephyr]"),
    );
    let team = "zephyr: {members: [quill]}\n";
    let away = WHO.replace("Marsh}", "Marsh, away: [2026-12-17..2027-01-08]}");
    let left = WHO.replace("Marsh}", "Marsh, left: 2026-12-16}");
    let busy = WHO.replace("Dale}", "Dale, away: [2026-12-17..2027-01-08]}");
    let cases = [
        (
            "days off",
            (&hers, WHO, team),
            (&hers, away.as_str(), team),
            DAYS,
            "quill is away 2026-12-17..2027-01-08 (17 working days later)",
        ),
        ("left", (&hers, WHO, team), (&hers, left.as_str(), team), NOBODY, NOBODY),
        (
            "reassigned",
            (&hers, busy.as_str(), team),
            (&his, busy.as_str(), team),
            GIVEN,
            "Print: now with @wexford (17 working days later)",
        ),
        (
            "no team",
            (&theirs, WHO, team),
            (&theirs, WHO, "zephyr: {}\n"),
            NOBODY,
            NOBODY,
        ),
    ];
    for (case, then, now, reason, named) in cases {
        let repo = Repo::with_git();
        let put = |(item, people, teams): (&String, &str, &str)| {
            repo.item("T00002", item, "");
            repo.write(".plan/people.yml", people);
            repo.write(".plan/teams.yml", teams);
        };
        repo.item(
            "T00001",
            "title: Beta\nkind: milestone\nstatus: todo\ndue: 2026-12-18",
            "",
        );
        put(then);
        commit_on(&repo, "2026-12-14", "Begin");
        repo.git(&["tag", "v1"]).fine();
        put(now);
        let why = |args: &[&str]| json(&repo, args)["milestones"][0]["why"].to_string();
        let (unasked, asked) = (why(&["--since", "v1"]), why(&["--since", "v1", "--people"]));
        assert!(
            unasked.contains(reason) && asked.contains(named),
            "{case}: {unasked} / {asked}"
        );
        for form in FORMS {
            let said = report(&repo, &["--since", "v1", "--format", form]);
            let found: Vec<_> = names.iter().filter(|n| said.contains(**n)).collect();
            assert!(found.is_empty(), "{case}, {form}: {found:?} in {said}");
        }
    }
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

const PNG: &str = "not a real picture";

#[test]
fn it_looks_as_the_project_does() {
    let repo = plan();
    let page = |args: &[&str]| repo.run(&[&["report", "--format", "html"], args].concat());
    // By its repository, until it says.
    repo.git(&["remote", "add", "origin", "git@example.com:acme/radio-app.git"]);
    let usual = page(&[]).fine().out;
    assert!(
        usual.contains("<h1>Radio App</h1>") && usual.contains("<title>Radio App: status, "),
        "{usual}"
    );
    assert!(usual.contains("--accent: #a65a00") && !usual.contains("<img"));
    repo.write(".plan/images/logo.png", PNG);
    repo.write(
        ".plan/config.yml",
        "report:\n  title: radio & more\n  logo: images/logo.png\n  colors: {light: {accent: '#0b6bcb', late: '#f99'}}\n",
    );
    let did = page(&[]).fine();
    for has in [
        "<h1>radio &amp; more</h1>",
        "src=\"data:image/png;base64,bm90IGEgcmVhbCBwaWN0dXJl\" alt=\"\"",
        "--accent: #0b6bcb",
        "--accent: #f9b45b",
        "Status on ",
    ] {
        assert!(did.out.contains(has), "{has}: {}", did.out);
    }
    let why =
        "light.late (#f99) is hard to read on the light.background (#ffffff): a contrast of 2, where text needs 4.5";
    assert!(did.err.contains(why), "{}", did.err);
    let one = page(&["T00001"]).fine().out;
    assert!(
        one.contains("<h1>The first release</h1>") && one.contains("radio &amp; more: status on "),
        "{one}"
    );
    // It's told of when it's gone, and nothing outside the plan can be one.
    repo.write(".plan/config.yml", "report: {logo: other.svg}\n");
    assert!(page(&[]).refused().err.contains("there's no .plan/other.svg"));
    let checked = |said: &str, why: &str| {
        repo.write(".plan/config.yml", said);
        let did = repo.run(&["check"]);
        assert!(
            did.code == 1 && format!("{}{}", did.out, did.err).contains(why),
            "{said}: {did:?}"
        );
    };
    checked(
        "report: {logo: ../secret.png}",
        "report.logo: must be an .svg, .png, or .jpg in .plan/",
    );
    checked("report: {title: ''}", "report.title: must be some text, on one line");
    checked(
        "report: {colors: {accent: '#fff'}}",
        "one set per theme: put accent under light: or dark:",
    );
    checked(
        "report: {colors: {dark: {acent: '#fff'}}}",
        "dark: 'acent' isn't something to colour",
    );
    checked(
        "report: {colors: {dark: {accent: 'red; }'}}}",
        "dark.accent: a colour like",
    );
}

#[test]
fn a_logo_that_would_swell_the_page_is_refused() {
    let repo = plan();
    repo.write(".plan/config.yml", "report: {logo: logo.svg}\n");
    let of = |bytes: usize| {
        let around = "<svg xmlns=\"http://www.w3.org/2000/svg\"><!-- --></svg>";
        repo.write(
            ".plan/logo.svg",
            &around.replace("<!-- ", &format!("<!-- {}", "x".repeat(bytes - around.len()))),
        );
        repo.run(&["report", "--format", "html"])
    };
    of(1024 * 1024).fine();
    let did = of(1024 * 1024 + 1).refused();
    assert!(did.err.contains("logo.svg") && did.out.is_empty(), "{}", did.err);
}

/// `0.6` is a version only if git knows nothing by that name.
#[test]
fn a_branch_named_as_a_version_is_the_branch() {
    let repo = finished_in_turn();
    let until = |repo: &Repo| json(repo, &["--until", "0.6"])["until"].clone();
    assert_eq!(until(&repo), "v0.6.0");
    repo.git(&["branch", "0.6", "v0.5.0"]).fine();
    assert_eq!(until(&repo), "0.6");
    // Where a tag of that version is what's meant, it's the tag that's said.
    let since = |from: &str| json_of(&repo, &["since", from])["start"].clone();
    assert_eq!((since("0.5"), since("0.6")), ("v0.5.0".into(), "0.6".into()));
}

#[cfg(unix)]
#[test]
fn a_logo_or_a_template_is_never_a_way_out_of_the_plan() {
    let repo = plan();
    repo.write("secret.png", PNG);
    repo.write(".plan/config.yml", "report: {logo: logo.png}\n");
    std::os::unix::fs::symlink("../secret.png", repo.plan().join("logo.png")).unwrap();
    let did = repo.run(&["report", "--format", "html"]).refused();
    assert!(did.err.contains("logo.png") && did.err.contains("symlink"), "{did:?}");
    fs::remove_file(repo.plan().join("logo.png")).unwrap();
    repo.write(".plan/config.yml", "");
    // One that would do as a template, if it weren't for where it is.
    repo.write("secret.md", "the secret");
    repo.write(".plan/templates/reports/x.md", "x");
    assert_eq!(repo.run(&["report", "--template", "x"]).fine().out.trim(), "x");
    std::os::unix::fs::symlink("../../../secret.md", repo.plan().join("templates/reports/out.md")).unwrap();
    let did = repo.run(&["report", "--template", "out"]).refused();
    assert!(did.err.contains("out.md") && did.err.contains("symlink"), "{did:?}");
    assert!(!format!("{}{}", did.out, did.err).contains("the secret"), "{did:?}");
}

#[test]
fn a_project_can_have_its_own_template() {
    let repo = plan();
    let own = |name: &str, says: &str| repo.write(&format!(".plan/templates/reports/{name}"), says);
    let run = |args: &[&str]| repo.run(&[&["report"], args].concat());
    // Only what it replaces is another.
    own(
        "acme.html",
        "{% extends \"report.html\" %}{% block footer %}<p>Call {{ project | upper }}</p>{% endblock footer %}",
    );
    let ours = run(&["--format", "html"]).fine().out;
    let theirs = run(&["--format", "html", "--template", "acme"]).fine().out;
    let at = theirs.find("<p>Call ").unwrap();
    assert!(ours.starts_with(theirs[..at].trim_end()), "{theirs}");
    // Ours, printed, makes what ours does.
    for form in ["html", "md", "csv"] {
        own(
            &format!("same.{form}"),
            &run(&["--print-template", "--format", form]).fine().out,
        );
        assert_eq!(
            run(&["--format", form, "--template", "same"]).fine().out,
            run(&["--format", form]).fine().out
        );
    }
    // A path's ending says what it makes, and what's in a title is escaped whatever the template is called.
    repo.item("T00009", "title: <b>=1</b>\nkind: milestone\nstatus: todo", "");
    repo.write("mine.html", "{% for m in milestones %}{{ m.title }}{% endfor %}");
    let said = run(&["--template", "./mine.html"]).fine().out;
    assert!(said.contains("&lt;b&gt;=1"), "{said}");
    repo.write("report.html", "Just this");
    assert_eq!(run(&["--template", "report.html"]).fine().out.trim(), "Just this");
    own(
        "sheet.csv",
        "Name,Due\n{% for i in items %}{{ i.title | cell }},{{ i.due | cell }}\n{% endfor %}",
    );
    let said = run(&["--template", "sheet", "--format", "csv"]).fine().out;
    assert!(
        said.contains("Name,Due\r\n") && said.contains("\r\nShip it,2026-12-28\r\n"),
        "{said:?}"
    );
    // Nobody is named unless it's asked for.
    own(
        "who.md",
        "{% for m in milestones %}{{ m.owner }}{{ m.assignees }}{% endfor %}",
    );
    assert!(!run(&["--template", "who"]).fine().out.contains("Ana"));
    assert!(run(&["--template", "who", "--people"]).fine().out.contains("Ana"));
}

#[test]
fn a_mistake_in_a_template_is_told_of() {
    let repo = plan();
    let wrong = |says: &str, form: &str, why: &str| {
        repo.write(&format!(".plan/templates/reports/x.{form}"), says);
        let did = repo.run(&["report", "--template", "x", "--format", form]).refused();
        assert!(did.err.contains(why), "{says}: {}", did.err);
        assert!(
            did.err.contains(&format!(".plan/templates/reports/x.{form}")),
            "{says}: {}",
            did.err
        );
    };
    let base = "{% extends \"report.html\" %}";
    wrong(
        &format!("{base}{{% block foter %}}x{{% endblock %}}"),
        "html",
        "`foter` is not defined",
    );
    wrong(&format!("{base} lost words"), "html", "x.html:1:");
    wrong("{{ headlin }}", "md", "`headlin` is not defined");
    wrong(
        "{% for i in items %}{{ i.nope | cell }}{% endfor %}",
        "csv",
        "there's no such field",
    );
    wrong("{% for i in items %}{{ i.nope }}{% endfor %}", "md", "nope");
    wrong("{{ get_env(name=\"HOME\") }}", "md", "get_env");
    wrong("{% include \"/etc/passwd\" %}", "md", "/etc/passwd");
    wrong(
        "{% component a() %}{{<a/>}}{% endcomponent a %}{{<a/>}}",
        "md",
        "recursion",
    );
    let did = repo.run(&["report", "--template", "other"]).refused();
    assert!(
        did.err
            .contains("no template other.md in .plan/templates/reports/: there are x."),
        "{}",
        did.err
    );
    assert!(
        repo.run(&["report", "--template", "x", "--format", "json"])
            .refused()
            .err
            .contains("JSON")
    );
}

/// Nothing is asked of what's on hold with no day given, so it's no news that its due date has gone by.
#[test]
fn whats_paused_isnt_overdue() {
    let repo = Repo::with_git();
    let hold = |until: &str| format!("\nrequires:\n  - {{hold: {{why: budget{until}}}}}");
    let launch = |hold: &str| {
        let front = format!("title: Launch\nkind: milestone\nstatus: todo\ndue: 2020-03-03{hold}");
        repo.item("T00001", &front, "");
    };
    repo.item(
        "T00002",
        "title: Which one?\nkind: decision\nstatus: todo\nparent: T00001",
        "",
    );
    for (held, is_overdue) in [
        (String::new(), true),
        (hold(""), false),
        (hold(", until: 2020-03-04"), true),
    ] {
        launch(&held);
        let said = json(&repo, &[]);
        assert_eq!(said["late"], i32::from(is_overdue), "{held}: {said}");
        assert_eq!(
            said["milestones"][0]["days_overdue"].is_null(),
            !is_overdue,
            "{held}: {said}"
        );
        assert_eq!(
            said["decisions"][0]["days_overdue"].is_null(),
            !is_overdue,
            "{held}: {said}"
        );
        let page = report(&repo, &["--format", "md"]);
        assert_eq!(page.contains("overdue"), is_overdue, "{held}: {page}");
    }
}
