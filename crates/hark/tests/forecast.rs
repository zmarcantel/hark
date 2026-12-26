//! Why a likely date moved: each kind of change, and that what they did adds up.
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
    history::forecast::{Done, Effect, Forecast, effect_words, forecast},
};
use jiff::civil::{Date, date};

/// Mondays, a week apart.
const THEN: Date = date(2026, 12, 7);
const TODAY: Date = date(2026, 12, 14);

const PEOPLE: &str = "ana:\n  name: Ana\n  emails: [ana@example.com]\nben:\n  name: Ben\n  emails: [ben@example.com]\n";

/// A repository with these items committed at `THEN`, tagged v1.
fn planned(items: &[(&str, &str)]) -> Repo {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", PEOPLE);
    items.iter().for_each(|(id, more)| put(&repo, id, more));
    start(&repo);
    repo
}

fn start(repo: &Repo) {
    repo.git(&["add", "-A"]).fine();
    let at = format!("{THEN}T12:00:00");
    let mut commit = repo.command("git");
    commit.args(["commit", "-q", "--no-verify", "-m", "Start"]);
    commit.env("GIT_COMMITTER_DATE", &at).env("GIT_AUTHOR_DATE", &at);
    assert!(commit.status().unwrap().success());
    repo.git(&["tag", "v1"]).fine();
}

/// A task to do, of a day, unless it says otherwise.
fn put(repo: &Repo, id: &str, more: &str) {
    let or = |key: &str, value: &str| {
        let is_there = more.lines().any(|l| l.starts_with(key));
        if is_there {
            String::new()
        } else {
            format!("{key} {value}\n")
        }
    };
    let estimate = if more.contains("kind:") {
        String::new()
    } else {
        or("estimate:", "{total: 1d}")
    };
    let front = format!(
        "title: {id}\n{}{}{estimate}{more}",
        or("kind:", "task"),
        or("status:", "todo")
    );
    let required = more
        .lines()
        .find_map(|l| l.strip_prefix("requires: [")?.strip_suffix(']'));
    let ids = required
        .into_iter()
        .flat_map(|r| r.split(", "))
        .filter(|r| r.starts_with('T'));
    let links: Vec<String> = ids.map(|r| format!("[{r}: {r}]({r}-x.md)")).collect();
    let links = if links.is_empty() {
        String::new()
    } else {
        format!("\n## Links\n\n- Requires: {}\n", links.join(", "))
    };
    repo.item(id, &front, &links);
}

fn told(repo: &Repo, id: &str) -> (Forecast, Vec<String>) {
    let env = Env {
        today: Some(TODAY),
        ..Env::default()
    };
    let plan = Loaded::load(&repo.plan(), &Arc::new(env)).plan;
    let out = forecast(&plan, plan.get(id).unwrap(), None, Some("v1")).unwrap();
    let before = out.before.as_ref().unwrap();
    assert_eq!(before.day, THEN);
    if let Some(moved) = before.moved_hours {
        let sum = before.causes.iter().filter_map(|c| match c.effect {
            Some(Effect::MovedHours(by)) => Some(by),
            _ => None,
        });
        assert!((sum.sum::<f64>() - moved).abs() < 1e-6, "{before:?}");
    }
    let words = |e: Option<Effect>| e.map_or_else(|| "nothing".to_owned(), |e| effect_words(&plan, e));
    let causes = before
        .causes
        .iter()
        .map(|c| format!("{}: {}", words(c.effect), c.words()));
    let causes = causes.collect();
    (out, causes)
}

fn has(causes: &[String], wanted: &[&str]) {
    let (mut causes, mut wanted): (Vec<&str>, Vec<&str>) =
        (causes.iter().map(String::as_str).collect(), wanted.to_vec());
    causes.sort_unstable();
    wanted.sort_unstable();
    assert_eq!(causes, wanted);
}

#[test]
fn each_kind_of_change_is_said_with_what_it_did() {
    let repo = planned(&[
        ("T00001", "kind: milestone"),
        ("T00002", "parent: T00001"),
        ("T00003", "parent: T00001\nestimate: {total: 1d}"),
        ("T00004", "parent: T00001\nestimate: {total: 2d}"),
        ("T00005", "parent: T00001"),
        ("T00006", "parent: T00001\nimpact: XS"),
        ("T00007", "impact: XS"),
    ]);
    put(&repo, "T00002", "parent: T00001\nstatus: done\nfinished: 2026-12-08");
    put(&repo, "T00003", "parent: T00001\nestimate: {total: 4d}");
    put(
        &repo,
        "T00004",
        "parent: T00001\nestimate: {total: 2d}\nstatus: dropped",
    );
    put(&repo, "T00005", "parent: T00001\nlabels: [io]");
    put(&repo, "T00006", "impact: XS");
    put(&repo, "T00008", "parent: T00001\nestimate: {total: 3d}");
    let (out, causes) = told(&repo, "T00001");
    // 6 days of work then, from the 7th; 1 + 4 + 3 now, from the 14th.
    let before = out.before.unwrap();
    assert_eq!(before.done.unwrap().words(), "2026-12-14*");
    assert_eq!(out.done.words(), "2026-12-23*");
    assert_eq!(before.moved_hours, Some(7.0 * 8.0));
    has(
        &causes,
        &[
            "1w later: 7 days went by",
            "3d later: T00003 T00003: estimate 1d → 4d",
            "3d later: T00008 T00008: added, 3d",
            "2d sooner: T00004 T00004: todo → dropped",
            "1d sooner: T00002 T00002: todo → done",
            "1d sooner: T00006 T00006: moved to the top",
        ],
    );
}

/// Work elsewhere that it needs is told of by item; what only takes the same person's time, all together.
#[test]
fn what_it_needs_elsewhere_counts_and_so_does_others_work() {
    let repo = planned(&[
        ("T00001", "kind: milestone\nparent: T00009\nrequires: [T00002]"),
        ("T00002", "assignees: [ana]"),
        ("T00003", "assignees: [ana]"),
        ("T00004", "assignees: [ben]"),
        ("T00009", "kind: milestone"),
    ]);
    put(
        &repo,
        "T00001",
        "kind: milestone\nparent: T00009\nrequires: [T00002, T00005]",
    );
    put(&repo, "T00002", "assignees: [ana]\nestimate: {total: 2d}");
    put(
        &repo,
        "T00003",
        "assignees: [ana]\nstatus: in-progress\nestimate: {total: 5d}",
    );
    put(&repo, "T00005", "assignees: [ana]\nestimate: {total: 1d}");
    let (_, causes) = told(&repo, "T00001");
    has(
        &causes,
        &[
            "1w later: 7 days went by",
            "1w later: the rest of the plan",
            "1d later: T00002 T00002: estimate 1d → 2d",
            "nothing: T00001 T00001: requires T00005",
            "1d later: T00005 T00005: added, 1d",
        ],
    );
}

/// Someone's days are told of by who it is, apart from the rest of the plan.
#[test]
fn whose_days_moved_it_is_said() {
    let items = [
        ("T00001", "kind: milestone"),
        ("T00002", "parent: T00001\nassignees: [ben]\nestimate: {total: 3d}"),
        ("T00003", "assignees: [ana]"),
    ];
    let with = |ben: &str| PEOPLE.replace("ben@example.com]\n", &format!("ben@example.com]\n{ben}"));
    let days = "1w later: 7 days went by";
    for (ben, said) in [
        (
            "  away: [2026-12-14..2026-12-15]\n",
            "2d later: ben is away 2026-12-14..2026-12-15",
        ),
        ("  work: {hours_per_day: 4}\n", "3d later: ben works 4h a day"),
        (
            "  left: 2026-12-14\n",
            "1d later: ben leaves after 2026-12-14; their open work goes to others",
        ),
        (
            "  left: 2026-12-10\n",
            "1d later: ben left after 2026-12-10; their open work goes to others",
        ),
    ] {
        let repo = planned(&items);
        repo.write(".plan/people.yml", &with(ben));
        has(&told(&repo, "T00001").1, &[days, said]);
    }
    // Days that are over are nothing, and other work is said to be that.
    let repo = planned(&items);
    repo.write(".plan/people.yml", &with("  away: [2026-12-08]\n"));
    has(&told(&repo, "T00001").1, &[days]);
    put(&repo, "T00004", "assignees: [ben]\nstatus: in-progress");
    has(&told(&repo, "T00001").1, &[days, "1d later: the rest of the plan"]);
    // Teams and settings each by themselves.
    let repo = planned(&items);
    repo.write(".plan/config.yml", "random_length: 0\nwork: {days: [mon, tue]}\n");
    let causes = told(&repo, "T00001").1;
    assert!(
        causes.iter().any(|c| c.ends_with("later: settings: work.days")),
        "{causes:?}"
    );
}

/// Less time that makes something sooner needs a word.
#[test]
fn less_time_that_makes_it_sooner_says_why() {
    let repo = planned(&[
        ("T00001", "kind: milestone"),
        ("T00002", "assignees: [ana]\nimpact: XL\nestimate: {total: 3d}"),
        ("T00003", "parent: T00001\nassignees: [ana]\nestimate: {total: 1d}"),
    ]);
    repo.write(
        ".plan/people.yml",
        &PEOPLE.replace("ana@example.com]\n", "ana@example.com]\n  left: 2026-12-15\n"),
    );
    let causes = told(&repo, "T00001").1;
    let said = "ana leaves after 2026-12-15; their open work goes to others; work was shared out differently";
    assert!(
        causes.iter().any(|c| c.contains("sooner: ") && c.ends_with(said)),
        "{causes:?}"
    );
}

/// A wait with no day takes the date away: the rest is told as if it weren't there.
#[test]
fn waits_come_and_go() {
    let items = [
        ("T00001", "kind: milestone"),
        ("T00002", "parent: T00001"),
        (
            "T00003",
            "parent: T00001\nrequires: [event: {what: paper, expected: 2026-12-16}, event: {what: ink}]",
        ),
        ("T00004", "parent: T00001\nrequires: [hold: {why: budget}]"),
    ];
    let repo = planned(&items);
    put(&repo, "T00002", "parent: T00001\nestimate: {total: 2d}");
    put(
        &repo,
        "T00003",
        "parent: T00001\nrequires: [event: {what: paper, expected: 2026-12-23}]",
    );
    put(&repo, "T00004", "parent: T00001");
    let (out, causes) = told(&repo, "T00001");
    let before = out.before.unwrap();
    assert!(matches!(before.done, Some(Done::Waiting { .. })) && before.moved_hours.is_none());
    assert_eq!(out.done.words(), "2026-12-24*");
    has(
        &causes,
        &[
            "nothing: T00003 T00003: no longer waits for event \"ink\"",
            "a date: T00004 T00004: no longer waits for hold \"budget\"",
            "nothing: T00002 T00002: estimate 1d → 2d",
            "1w later: T00003 T00003: event \"paper\" expected 2026-12-16, now event \"paper\" expected 2026-12-23",
        ],
    );

    let repo = planned(&items[..2]);
    put(
        &repo,
        "T00002",
        "parent: T00001\nestimate: {total: 2d}\nrequires: [event: {what: sun}]",
    );
    let (out, causes) = told(&repo, "T00001");
    assert_eq!(out.done.words(), "no likely date: event \"sun\" on T00002");
    has(
        &causes,
        &[
            "1w later: 7 days went by",
            "1d later: T00002 T00002: estimate 1d → 2d",
            "no date: T00002 T00002: waits for event \"sun\"",
        ],
    );
    // A hold on what it's under counts too.
    let repo = planned(&[
        ("T00001", "kind: milestone\nparent: T00005"),
        ("T00002", "parent: T00001"),
        ("T00005", "kind: milestone"),
    ]);
    put(&repo, "T00005", "kind: milestone\nrequires: [hold: {why: money}]");
    let (_, causes) = told(&repo, "T00001");
    assert!(
        causes.contains(&"no date: T00005 T00005: waits for hold \"money\"".to_owned()),
        "{causes:?}"
    );
}

/// An item with another id is the same item, and a day that's the same has nothing that moved it.
#[test]
fn a_new_id_or_an_archive_moves_nothing() {
    let repo = Repo::with_git();
    repo.made("T00001", "Launch", "kind: milestone\n");
    repo.made("T00002", "Print", "parent: T00001\nestimate: {total: 1d}\n");
    repo.made("T00003", "Pack", "estimate: {total: 2d}\n");
    repo.made("T00004", "Old", "");
    repo.made("T00005", "After", "");
    repo.run(&["require", "T1", "--on", "T3"]).fine();
    repo.run(&["require", "T5", "--on", "T1"]).fine();
    repo.run(&["status", "done", "T4"]).fine();
    start(&repo);
    for (from, to) in [("T1", "T11"), ("T3", "T13")] {
        repo.run(&["renumber", from, "--to", to]).fine();
    }
    repo.run(&["archive", "T4"]).fine();
    let (out, causes) = told(&repo, "T00011");
    assert_eq!(out.before.unwrap().moved_hours, Some(40.0));
    has(&causes, &["1w later: 7 days went by"]);
}

#[test]
fn what_was_finished_or_wasnt_there_says_so() {
    let repo = planned(&[
        ("T00001", "kind: milestone"),
        ("T00002", "parent: T00001\nestimate: {total: 3d}"),
    ]);
    put(&repo, "T00001", "kind: milestone\nstatus: done\nfinished: 2026-12-08");
    put(&repo, "T00002", "parent: T00001\nstatus: done\nfinished: 2026-12-08");
    put(&repo, "T00003", "");
    let (out, _) = told(&repo, "T00001");
    assert_eq!(out.done.words(), "finished 2026-12-08");
    assert!(told(&repo, "T00003").0.before.unwrap().done.is_none());
    let said = repo.run(&["forecast", "T3", "--since", "v1"]).fine().out;
    assert!(said.contains("it wasn't in the plan at v1 (2026-12-07)"), "{said}");
    let said = repo.run(&["forecast", "T1", "--since", "v1", "-n", "1"]).fine().out;
    for part in [
        "finished 2026-12-08",
        "at v1 (2026-12-07): 2026-12-09",
        "What moved it",
        "more: --all",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let did = repo.run(&["forecast", "T1", "--since", "nowhere"]);
    assert!(did.err.contains("nowhere: not a commit"), "{}", did.err);
}

// -- every milestone ------------------------------------------------------------------------------

/// Two milestones that ana does one after the other: two days' work, and one.
fn two_milestones() -> Repo {
    planned(&[
        ("T00001", "kind: milestone\ndue: 2026-12-09"),
        ("T00002", "parent: T00001\nassignees: [ana]\nestimate: {total: 2d}"),
        ("T00003", "kind: milestone\ndue: 2027-01-29"),
        ("T00004", "parent: T00003\nassignees: [ana]"),
    ])
}

fn at(day: Date, repo: &Repo) -> hark_core::plan::Plan {
    let env = Env {
        today: Some(day),
        ..Env::default()
    };
    Loaded::load(&repo.plan(), &Arc::new(env)).plan
}

/// `T00001 2026-12-15 (2026-12-08, 5d later) late`
fn table(plan: &hark_core::plan::Plan, until: Option<&str>, since: Option<&str>) -> Vec<String> {
    use hark_core::history::forecast::{milestones, until as at};
    let until = until.map(|to| at(plan, to).unwrap());
    let told = milestones(plan, until.as_ref(), since).unwrap();
    let row = |m: &hark_core::history::forecast::Milestone| {
        let was = m.before.as_ref().map(|was| {
            let effect = was.effect(&m.done).map(|e| effect_words(plan, e));
            let then = was.done.as_ref().map_or_else(|| "not there".to_owned(), Done::words);
            format!(" ({then}, {})", effect.unwrap_or_default())
        });
        let late = if m.is_late { " late" } else { "" };
        format!("{} {}{}{late}", m.id, m.done.words(), was.unwrap_or_default())
    };
    told.milestones.iter().map(row).collect()
}

#[test]
fn a_table_has_every_open_milestone() {
    let repo = two_milestones();
    put(&repo, "T00005", "kind: milestone\nstatus: done\nfinished: 2026-12-08");
    let plan = at(TODAY, &repo);
    assert_eq!(
        table(&plan, None, None),
        ["T00001 2026-12-15 late", "T00003 2026-12-16"]
    );
    // The same as each says by itself.
    for id in ["T00001", "T00003"] {
        let one = forecast(&plan, plan.get(id).unwrap(), None, None).unwrap().done.words();
        assert!(
            table(&plan, None, None)
                .iter()
                .any(|row| row.starts_with(&format!("{id} {one}")))
        );
    }
    let since = table(&plan, None, Some("v1"));
    assert_eq!(since[0], "T00001 2026-12-15 (2026-12-08, 1w later) late");
    assert_eq!(since[1], "T00003 2026-12-16 (2026-12-09, 1w later)");
}

/// As both are now, without switching to it: what main has done since they parted isn't its doing.
#[test]
fn a_branch_is_compared_with_where_it_left() {
    let repo = two_milestones();
    repo.git(&["switch", "-q", "-c", "topic"]).fine();
    put(
        &repo,
        "T00006",
        "parent: T00001\nassignees: [ana]\nestimate: {total: 3d}",
    );
    put(&repo, "T00007", "kind: milestone");
    repo.commit("More work").fine();
    repo.git(&["switch", "-q", "main"]).fine();
    put(
        &repo,
        "T00004",
        "parent: T00003\nassignees: [ana]\nestimate: {total: 9d}",
    );
    repo.commit("Meanwhile").fine();
    let plan = at(TODAY, &repo);
    // In the plan's order: less work left goes first.
    let rows = table(&plan, Some("topic"), Some("main"));
    assert_eq!(rows[1], "T00001 2026-12-18 (2026-12-15, 3d later) late");
    assert_eq!(rows[0], "T00003 2026-12-21 (2026-12-16, 3d later)");
    assert!(
        rows[2].starts_with("T00007") && rows[2].contains("(not there, "),
        "{rows:?}"
    );
    // One item too, with what moved it.
    use hark_core::history::forecast::until;
    let there = until(&plan, "topic").unwrap();
    let item = there.plan.get("T00001").unwrap();
    let told = forecast(&plan, item, Some(&there), Some("main")).unwrap();
    let before = told.before.unwrap();
    assert_eq!(before.moved_hours, Some(24.0));
    let moved: Vec<_> = before.causes.iter().filter(|c| c.effect.is_some()).collect();
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert_eq!(moved[0].item.as_deref(), Some("T00006"));
}

/// A tag's plan is laid out on the tag's own day.
#[test]
fn a_point_in_the_past_is_as_it_was_then() {
    let repo = two_milestones();
    let rows = table(&at(TODAY, &repo), Some("v1"), None);
    assert_eq!(rows, ["T00001 2026-12-08", "T00003 2026-12-09"]);
}

/// "What if": change it, look, and put it back.
#[test]
fn what_isnt_committed_can_be_compared_with_what_is() {
    let repo = two_milestones();
    put(
        &repo,
        "T00002",
        "parent: T00001\nassignees: [ana]\nestimate: {total: 4d}",
    );
    let rows = table(&at(TODAY, &repo), None, Some("HEAD"));
    assert_eq!(rows[0], "T00001 2026-12-17 (2026-12-15, 2d later) late");
}

#[test]
fn the_command_prints_the_table() {
    let repo = two_milestones();
    let said = repo.run(&["forecast"]).fine().out;
    assert!(said.contains("Likely") && said.contains("T00003  T00003"), "{said}");
    assert!(said.lines().all(|l| l.trim_end() == l), "{said}");
    let said = repo.run(&["forecast", "--since", "v1"]).fine().out;
    assert!(said.contains("At v1 (2026-12-07)") && said.contains("Moved"), "{said}");
    let json: serde_json::Value =
        serde_json::from_str(&repo.run(&["forecast", "--format", "json", "--until", "v1"]).fine().out).unwrap();
    assert_eq!(json["milestones"][0]["done"]["day"], "2026-12-08", "{json}");
    repo.run(&["forecast", "--until", "nowhere"]).refused();
    let none = Repo::with_git();
    none.task("T00001");
    assert_eq!(none.run(&["forecast"]).fine().out, "no milestone is open\n");
}
