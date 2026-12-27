//! What an event or a hold does to the item it's on, and to what's under that: whether it can start, be finished, and
//! when it's likely done. Every kind, against today, in every place.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;

use std::{path::Path, sync::Arc};

use common::Repo;
use hark_core::{
    change::request::{ItemChange, Reply, Request},
    change::workspace::{Loaded, Workspace},
    config::{Env, Workers},
    history::{questions, standup::Standup},
    plan::{Plan, query::Query, schedule},
};
use jiff::civil::{Date, date};

/// A Monday.
const TODAY: Date = date(2026, 12, 14);

fn env() -> Arc<Env> {
    Arc::new(Env {
        today: Some(TODAY),
        ..Env::default()
    })
}

fn load(root: &Path) -> Plan {
    Loaded::load(root, &env()).plan
}

/// Items, each an id and its frontmatter; tasks to do, of a day each, unless that says otherwise.
fn plan(items: &[(&str, &str)]) -> (Repo, Plan) {
    plan_in(Repo::new(), items)
}

fn plan_in(repo: Repo, items: &[(&str, &str)]) -> (Repo, Plan) {
    for (id, more) in items {
        let or = |key: &str, value: &str| {
            let is_there = more.lines().any(|l| l.starts_with(key));
            if is_there {
                String::new()
            } else {
                format!("{key} {value}\n")
            }
        };
        let front = [
            format!("title: {id}\n"),
            or("kind:", "task"),
            or("status:", "todo"),
            if more.contains("kind:") {
                String::new()
            } else {
                or("estimate:", "{total: 1d}")
            },
        ];
        repo.item(id, &format!("{}{more}", front.concat()), "");
    }
    let plan = load(&repo.plan());
    (repo, plan)
}

fn likely(plan: &Plan, id: &str) -> Option<String> {
    let made = schedule::build(plan, Workers::All);
    made.likely(plan.get(id).unwrap().row).map(|d| d.to_string())
}

fn found(plan: &Plan, query: &str) -> Vec<String> {
    let query: Query = query.parse().unwrap();
    let matcher = query.matcher(plan);
    let found = plan.items().filter(|i| matcher.matches(i));
    found.map(|i| i.id.to_string()).collect()
}

fn finish(repo: &Repo, id: &str) -> Result<(), String> {
    let space = Workspace::open(&repo.plan(), &env(), std::time::Duration::ZERO);
    let done = ItemChange::Status {
        status: "done".into(),
        cascade: false,
        answers: vec![],
        on: None,
        assign: hark_core::change::request::Assign::AsItIs,
        force: false,
    };
    let request: Request = done.to(space.plan().get(id).unwrap().into());
    match space.preview(&request) {
        Ok(Reply::Done(_)) => Ok(()),
        Ok(other) => panic!("{other:?}"),
        Err(why) => Err(why.to_string()),
    }
}

#[test]
fn each_wait_on_each_day_in_each_place() {
    // Today is Monday the 14th, and the work is a day's.
    // (the wait, can it start, can it be finished, late, when likely done): on the item itself.
    let own = [
        ("event: {what: x}", false, false, false, None),
        (
            "event: {what: x, expected: 2026-12-10}",
            false,
            false,
            true,
            Some("2026-12-15"),
        ),
        (
            "event: {what: x, expected: 2026-12-14}",
            false,
            false,
            false,
            Some("2026-12-15"),
        ),
        (
            "event: {what: x, expected: 2026-12-16}",
            false,
            false,
            false,
            Some("2026-12-17"),
        ),
        (
            "event: {what: x, expected: 2026-12-18}",
            false,
            false,
            false,
            Some("2026-12-21"),
        ),
        ("hold: {why: x}", false, false, false, None),
        ("hold: {why: x, review: 2026-12-10}", false, false, false, None),
        (
            "hold: {why: x, until: 2026-12-10}",
            true,
            true,
            false,
            Some("2026-12-14"),
        ),
        (
            "hold: {why: x, until: 2026-12-14}",
            true,
            true,
            false,
            Some("2026-12-14"),
        ),
        (
            "hold: {why: x, until: 2026-12-16}",
            false,
            false,
            false,
            Some("2026-12-16"),
        ),
        (
            "hold: {why: x, until: 2026-12-19}",
            false,
            false,
            false,
            Some("2026-12-21"),
        ),
        ("later: {what: x}", false, false, false, None),
    ];
    // A link is as an event is.
    let links = own.iter().filter(|(wait, ..)| wait.starts_with("event"));
    let links = links.map(|(wait, starts, ends, late, day)| {
        let link = wait.replace("event: {what: x", "link: {url: 'https://example.com/1'");
        (link, *starts, *ends, *late, *day)
    });
    let links: Vec<_> = links.collect();
    assert_eq!(links.len(), 5);
    let own = own.map(|(wait, starts, ends, late, day)| (wait.to_owned(), starts, ends, late, day));
    for (wait, starts, ends, late, day) in own.into_iter().chain(links) {
        let entry = format!("requires: [{wait}]");
        let (repo, on) = plan(&[("T00001", &entry)]);
        let item = on.get("T00001").unwrap();
        assert_eq!(on.is_ready(item), starts, "{wait}");
        assert_eq!(finish(&repo, "T00001").is_ok(), ends, "{wait}");
        assert_eq!(on.waiting(item).iter().any(|w| on.is_late(w.wait)), late, "{wait}");
        assert_eq!(likely(&on, "T00001").as_deref(), day, "{wait}");
        assert_eq!(found(&on, "is:waiting").len(), usize::from(!starts), "{wait}");
        assert_eq!(found(&on, "is:blocked").len(), usize::from(!starts), "{wait}");

        // Above it, under a task or a decision: only a hold passes down, and work under it can be finished.
        for kind in ["task", "decision"] {
            let above = format!("kind: {kind}\nrequires: [{wait}]");
            let (repo, under) = plan(&[("T00001", &above), ("T00002", "parent: T00001")]);
            let is_held = wait.starts_with("hold") && !starts;
            let said = format!("{wait} on a {kind}");
            assert_eq!(under.is_ready(under.get("T00002").unwrap()), !is_held, "{said}");
            assert_eq!(finish(&repo, "T00002"), Ok(()), "{said}");
            let day = if is_held { day } else { Some("2026-12-14") };
            assert_eq!(likely(&under, "T00002").as_deref(), day, "{said}");
        }
    }
}

#[test]
fn an_event_delays_only_the_finish_of_what_its_on() {
    let (_repo, plan) = plan(&[
        (
            "T00001",
            "kind: milestone\nrequires: [event: {what: x, expected: 2026-12-23}]",
        ),
        ("T00002", "parent: T00001"),
        ("T00003", "requires: [T00001]"),
        ("T00004", "kind: milestone\nrequires: [event: {what: y}]"),
        ("T00005", "parent: T00004"),
        ("T00006", "requires: [T00004]"),
        ("T00007", "requires: [T00005]"),
    ]);
    let day = |id| likely(&plan, id);
    assert_eq!(day("T00002").as_deref(), Some("2026-12-14"));
    assert_eq!(day("T00003").as_deref(), Some("2026-12-24"));
    assert_eq!(day("T00005").as_deref(), Some("2026-12-14"));
    assert_eq!((day("T00004"), day("T00006")), (None, None));
    assert_eq!(day("T00007").as_deref(), Some("2026-12-15"));
}

#[test]
fn a_decision_isnt_held_by_whats_under_it() {
    let (_repo, plan) = plan(&[
        ("T00001", "kind: decision"),
        ("T00002", "parent: T00001\nrequires: [hold: {why: x}]"),
        ("T00003", "requires: [T00001]"),
        ("T00004", "kind: milestone"),
        ("T00005", "parent: T00004\nrequires: [hold: {why: x}]"),
    ]);
    assert!(likely(&plan, "T00001").is_some() && likely(&plan, "T00003").is_some());
    // As a milestone is.
    assert_eq!(likely(&plan, "T00004"), None);
}

/// The work that a milestone needs from outside is said beside its own, once, however many ways there are to it.
#[test]
fn a_milestone_says_what_it_needs_elsewhere() {
    let (_repo, plan) = plan(&[
        ("T00001", "kind: milestone\nrequires: [T00010, T00020]"),
        ("T00002", "parent: T00001\nrequires: [T00011, T00003, T00030, T00041]"),
        ("T00003", "parent: T00001"),
        // Another milestone: one piece done, one that needs something further, which needed what's finished.
        ("T00010", "kind: milestone"),
        ("T00011", "parent: T00010\nrequires: [T00021]"),
        ("T00012", "parent: T00010\nstatus: done"),
        ("T00020", "status: done\nrequires: [T00022]"),
        ("T00021", "requires: [T00022]"),
        ("T00022", "status: done\nestimate: {total: 9d}"),
        // A decision that's needed, and not what it groups; and one thing that it groups which is.
        ("T00030", "kind: decision"),
        ("T00031", "parent: T00030\nestimate: {total: 7d}\nrequires: [T00032]"),
        ("T00032", ""),
        ("T00040", "kind: decision"),
        ("T00041", "parent: T00040\nrequires: [event: {what: x}]"),
        // What holds both milestones has it all under it, or not at all.
        ("T00050", "kind: milestone\nrequires: [T00001]"),
    ]);
    let get = |id: &str| plan.get(id).unwrap();
    let found = plan.elsewhere(get("T00001")).unwrap();
    let ids: Vec<&str> = found.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["T00010", "T00011", "T00020", "T00030", "T00041"]);
    // T00011, T00021 and T00041 are left; T00012 and T00020 are done, and T00022 is behind what's done.
    assert_eq!(
        found.describe(&plan),
        "3d left of 1w, 1d of it waiting, 1 decision, 2/5 done · 1 waiting · 0/1 decided, \
         for T00010, T00011, T00030, T00041"
    );
    let own = plan.rollup(get("T00001")).unwrap();
    assert_eq!((own.left.0, own.total.0), (16.0, 16.0), "its own size is only its own");
    assert_eq!(plan.elsewhere(get("T00050")).unwrap().size.left.0, 40.0);
    assert!(plan.elsewhere(get("T00010")).unwrap().size.left.0 == 8.0 && plan.elsewhere(get("T00002")).is_none());
}

/// Work that one part of a milestone does and another needs is the milestone's own.
#[test]
fn what_a_milestones_parts_need_of_each_other_isnt_elsewhere() {
    let (_repo, plan) = plan(&[
        ("T00001", "kind: milestone"),
        ("T00002", "kind: milestone\nparent: T00001\nrequires: [T00003]"),
        ("T00003", "kind: milestone\nparent: T00001"),
        ("T00004", "parent: T00003"),
        ("T00005", "kind: milestone\nrequires: [T00006]"),
        ("T00006", "status: done"),
    ]);
    let get = |id: &str| plan.get(id).unwrap();
    assert!(plan.elsewhere(get("T00001")).is_none());
    assert_eq!(plan.rollup(get("T00001")).unwrap().left.0, 8.0);
    assert_eq!(plan.elsewhere(get("T00002")).unwrap().size.left.0, 8.0);
    assert!(plan.elsewhere(get("T00005")).is_none(), "nothing is left there");
}

/// Pausing work never looks like progress: what's left stays, and what of it waits is said apart.
#[test]
fn a_milestones_size_says_how_much_waits() {
    for (wait, hours, many) in [("event: {what: x}", 0.0, 0), ("hold: {why: x}", 24.0, 3)] {
        let (_repo, plan) = plan(&[
            (
                "T00001",
                &format!("kind: milestone\nparent: T00005\nrequires: [{wait}]"),
            ),
            ("T00002", "parent: T00001"),
            ("T00003", "parent: T00001"),
            ("T00004", "parent: T00001"),
            ("T00005", "kind: milestone"),
        ]);
        let over = plan.rollup(plan.get("T00005").unwrap()).unwrap();
        assert_eq!((over.left.0, over.waiting.0), (24.0, hours), "{wait}");
        let top = plan.get("T00001").unwrap();
        let sum = plan.rollup(top).unwrap();
        assert_eq!(
            (sum.left.0, sum.waiting.0, plan.progress(top).waiting),
            (24.0, hours, many),
            "{wait}"
        );
    }
    let (_repo, plan) = plan(&[
        ("T00001", "kind: milestone"),
        ("T00002", "parent: T00001\nrequires: [event: {what: x}]"),
        ("T00003", "parent: T00001"),
    ]);
    let top = plan.get("T00001").unwrap();
    let said = plan.rollup(top).unwrap().describe(&plan.week).unwrap();
    assert_eq!(said, "2d left of 2d, 1d of it waiting");
    assert_eq!(plan.progress(top).to_string(), "0/2 done · 1 waiting");
}

#[test]
fn whats_on_hold_takes_nobodys_time() {
    let (_repo, plan) = plan(&[
        (
            "T00001",
            "assignees: [ana]\nrequires: [hold: {why: x}]\nestimate: {total: 4w}",
        ),
        ("T00002", "assignees: [ana]"),
        (
            "T00003",
            "assignees: [ana]\nrequires: [hold: {why: x, until: 2026-12-21}]",
        ),
        ("T00004", "assignees: [ana]"),
    ]);
    let made = schedule::build(&plan, Workers::Assigned);
    let day = |id: &str| made.likely(plan.get(id).unwrap().row).map(|d| d.to_string());
    assert_eq!(day("T00002").as_deref(), Some("2026-12-14"));
    assert_eq!(day("T00004").as_deref(), Some("2026-12-15"));
    assert_eq!(day("T00003").as_deref(), Some("2026-12-21"));
    assert_eq!(day("T00001"), None);
}

#[test]
fn who_has_only_held_work_is_free_to_take_more() {
    // Ana's four weeks are on hold, or follow what is, so the long one that nobody has is for ana, and not for ben.
    for hers in ["requires: [hold: {why: x}]", "requires: [T00004]"] {
        let (_repo, plan) = plan(&[
            ("T00001", &format!("assignees: [ana]\n{hers}\nestimate: {{total: 4w}}")),
            (
                "T00002",
                "assignees: [ben]\nrequires: [hold: {why: x, until: 2026-12-21}]",
            ),
            ("T00003", "estimate: {total: 4w}"),
            ("T00004", "requires: [event: {what: x}]"),
        ]);
        let made = schedule::build(&plan, Workers::Assigned);
        let day = made.likely(plan.get("T00002").unwrap().row).unwrap();
        assert_eq!(day.to_string(), "2026-12-21", "{hers}");
    }
}

#[test]
fn a_loop_with_waits_in_it_is_still_worked_out() {
    let (_repo, plan) = plan(&[
        ("T00001", "requires: [T00002, hold: {why: x}]"),
        ("T00002", "requires: [T00001]"),
        (
            "T00003",
            "parent: T00004\nrequires: [event: {what: x, expected: 2026-12-16}]",
        ),
        ("T00004", "parent: T00003"),
    ]);
    schedule::build(&plan, Workers::Assigned);
    assert!(plan.is_waiting(plan.get("T00001").unwrap()));
}

#[test]
fn due_with_no_likely_date_is_at_risk_unless_its_shelved() {
    let (_repo, plan) = plan(&[
        ("T00001", "kind: milestone\ndue: 2027-01-08"),
        ("T00002", "parent: T00001\nrequires: [hold: {why: x}]"),
        ("T00003", "due: 2027-01-08\nrequires: [event: {what: x}]"),
        ("T00004", "due: 2026-12-01\nrequires: [hold: {why: x}]"),
        (
            "T00005",
            "due: 2026-12-01\nrequires: [hold: {why: x, until: 2026-12-16}]",
        ),
        (
            "T00006",
            "due: 2026-12-15\nrequires: [event: {what: x, expected: 2026-12-15}]",
        ),
    ]);
    assert_eq!(found(&plan, "is:at-risk"), ["T00001", "T00003", "T00005", "T00006"]);
    let (_repo, in_time) = self::plan(&[(
        "T00001",
        "due: 2026-12-16\nrequires: [event: {what: x, expected: 2026-12-15}]",
    )]);
    assert!(found(&in_time, "is:at-risk").is_empty());
    assert_eq!(found(&plan, "is:overdue"), ["T00005"]);
    let overdue: Vec<String> = plan
        .work_lists(None, &Default::default())
        .overdue
        .iter()
        .map(|i| i.id.to_string())
        .collect();
    assert_eq!(overdue, ["T00005"]);
}

#[test]
fn work_that_waits_isnt_stale() {
    let begun = "status: in-progress\nstarted: 2026-01-05\n";
    let repo = Repo::with_git();
    repo.git(&["commit", "-q", "--allow-empty", "-m", "Start"]).fine();
    let (_repo, plan) = plan_in(
        repo,
        &[
            ("T00001", begun),
            ("T00002", &format!("{begun}requires: [event: {{what: x}}]")),
            ("T00003", "requires: [hold: {why: x}]"),
            ("T00004", &format!("{begun}parent: T00003")),
        ],
    );
    let stale: Vec<String> = questions::stale(&plan).iter().map(ToString::to_string).collect();
    assert_eq!(stale, ["T00001"]);
}

/// Work that's begun in a backlog is either planned after all, or not to be done. What was begun before the hold is only
/// paused by it.
#[test]
fn whats_begun_in_a_backlog_is_asked_about() {
    let repo = Repo::with_git();
    let task = |id: &str, rest: &str| repo.item(id, &format!("title: {id}\nkind: task\n{rest}"), "");
    task("T00001", "status: todo\nrequires: [hold: {why: not planned yet}]");
    let mut commit = repo.command("git");
    repo.git(&["add", "-A"]);
    commit
        .args(["commit", "-q", "-m", "Hold it"])
        .env("GIT_COMMITTER_DATE", "2026-12-10T12:00:00")
        .env("GIT_AUTHOR_DATE", "2026-12-10T12:00:00");
    assert!(commit.status().unwrap().success());
    let begun = |day: &str| format!("status: in-progress\nstarted: 2026-12-{day}\n");
    task("T00002", &format!("{}parent: T00001", begun("09")));
    task("T00003", &format!("{}parent: T00001", begun("10")));
    task("T00004", &format!("{}parent: T00001", begun("11")));
    task("T00005", "status: todo\nparent: T00001");
    task("T00006", &format!("{}parent: T00005", begun("11")));
    // Its own hold is only a pause; and one that isn't in history yet can't be told from one.
    task("T00007", &format!("{}requires: [hold: {{why: x}}]", begun("11")));
    task("T00008", "status: todo\nrequires: [hold: {why: new}]");
    task("T00009", &format!("{}parent: T00008", begun("11")));
    let plan = load(&repo.plan());
    let told = |of: &[(&hark_core::plan::Item, &hark_core::plan::Item)]| -> Vec<String> {
        of.iter().map(|(i, on)| format!("{} {}", i.id, on.id)).collect()
    };
    assert_eq!(
        told(&questions::begun_on_hold(&plan)),
        ["T00004 T00001", "T00006 T00001"]
    );
    let checked = repo.run(&["check"]).fine();
    let all = format!("{}{}", checked.out, checked.err);
    let why = "in progress, but T00001 was on hold already when it was started. Move it to where it's planned, \
               hark move --to ID T00004, or lift the hold: hark unrequire T00001 --hold";
    assert!(
        all.contains(why) && !all.contains("T00002: ") && !all.contains("--to ID T00009"),
        "{all}"
    );
    let standup = repo.run(&["standup"]).fine().out;
    assert_eq!(
        standup.matches("begun though T00001 is on hold").count(),
        2,
        "{standup}"
    );
    let data: serde_json::Value = serde_json::from_str(&repo.run(&["standup", "--format", "json"]).fine().out).unwrap();
    let held = data["in_progress"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["on_hold"] == "T00001");
    assert_eq!(held.count(), 2);
    // A day when it goes on makes it a pause, whoever began what.
    task(
        "T00001",
        "status: todo\nrequires: [hold: {why: not planned yet, until: 2099-01-01}]",
    );
    let checked = repo.run(&["check"]).fine();
    assert!(!format!("{}{}", checked.out, checked.err).contains("was on hold already"));
}

#[test]
fn a_day_that_passes_never_fails_check() {
    let done = "status: done\nstarted: 2026-01-05\nfinished: 2026-01-06\n";
    let (_repo, plan) = plan(&[
        ("T00001", "requires: [event: {what: x, expected: 2026-01-05}]"),
        ("T00002", "requires: [hold: {why: x, until: 2026-01-05}]"),
        (
            "T00003",
            &format!("{done}requires: [hold: {{why: x, until: 2026-01-05}}]"),
        ),
    ]);
    assert_eq!(
        (plan.full_report().errors().len(), plan.full_report().warnings().len()),
        (0, 0)
    );
}

#[test]
fn standup_asks_after_whats_late_and_whats_to_review() {
    let (_repo, plan) = plan(&[
        ("T00001", "requires: [event: {what: x, expected: 2026-12-11}]"),
        ("T00002", "requires: [event: {what: x, expected: 2026-12-14}]"),
        ("T00003", "requires: [hold: {why: x, review: 2026-12-14}]"),
        ("T00004", "requires: [hold: {why: x, review: 2026-12-15}]"),
        ("T00005", "parent: T00003"),
    ]);
    let standup = Standup::new(&plan, None, None, &|_| true);
    let again: Vec<String> = standup.look_again.iter().map(|i| i.id.to_string()).collect();
    assert_eq!(again, ["T00001", "T00003"]);
}

#[test]
fn since_says_what_changed_and_not_how_its_written() {
    let repo = Repo::with_git();
    let old = "requires: [hold: {why: budget, until: 2099-01-01}]";
    let (repo, _) = plan_in(repo, &[("T00001", old), ("T00002", old)]);
    repo.commit("Start");
    let laid_out = "requires:\n  - hold:\n      until: '2099-01-01'\n      why: \"budget\"";
    let place = |id| load(&repo.plan()).path(load(&repo.plan()).get(id).unwrap());
    for (id, until) in [("T00001", "2099-01-01"), ("T00002", "2099-02-02")] {
        let path = place(id);
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text.replace(old, &laid_out.replace("2099-01-01", until));
        std::fs::write(&path, text).unwrap();
    }
    repo.commit("Change");
    let said = repo
        .run(&["review", "--against", "HEAD~1", "--format", "json"])
        .fine()
        .out;
    assert!(!said.contains(r#""id": "T00001""#), "{said}");
    assert!(said.contains(r#"hold \"budget\" until 2099-02-02"#), "{said}");
}

// -- the commands ----------------------------------------------------------------------------------

const REQUIRES: &str = "\
requires:
  - T00002  # the first
  # Ask ben.
  - event:  # by post
      what: parts
      # they said
      expected: 2099-03-03  # or so
";

fn entries(repo: &Repo) -> String {
    let text = std::fs::read_to_string(load(&repo.plan()).path(load(&repo.plan()).get("T00001").unwrap())).unwrap();
    let front = text.split("\n---\n").next().unwrap();
    front
        .find("requires:")
        .map_or(String::new(), |n| front[n..].trim_end().to_owned() + "\n")
}

fn with(requires: &str) -> Repo {
    let (repo, _) = plan(&[("T00001", requires), ("T00002", "")]);
    repo
}

#[test]
fn a_wait_is_added_changed_and_ended_leaving_the_rest() {
    let repo = with(REQUIRES);
    let said = repo
        .run(&["require", "T1", "--hold", "it's \"on\": ice", "--review", "2099-01-01"])
        .fine()
        .out;
    assert!(
        said.contains("now waits for hold \"it's \"on\": ice\" to review 2099-01-01"),
        "{said}"
    );
    let hold = "  - hold:\n      why: \"it's \\\"on\\\": ice\"\n      review: 2099-01-01\n";
    assert_eq!(entries(&repo), format!("{REQUIRES}{hold}"));

    repo.run(&["require", "T1", "--event", "parts", "--expected", "2099-04-04"])
        .fine();
    let moved = REQUIRES.replace("03-03", "04-04");
    assert_eq!(entries(&repo), format!("{moved}{hold}"));
    // The one that's there, with its day as it is.
    assert!(
        repo.run(&["require", "T1", "--event", "parts"])
            .fine()
            .out
            .contains("no change")
    );
    repo.run(&["require", "T1", "--event", "parts", "--expected", "none"])
        .fine();
    let without = moved.replace("      expected: 2099-04-04  # or so\n", "");
    assert_eq!(entries(&repo), format!("{without}{hold}"));

    repo.run(&["unrequire", "T1", "--hold"]).fine();
    assert_eq!(entries(&repo), without);
    let said = repo.run(&["unrequire", "T1", "--event", "parts"]).fine().out;
    assert!(said.contains("no longer waits for event \"parts\""), "{said}");
    assert_eq!(entries(&repo), "requires:\n  - T00002  # the first\n");
}

#[test]
fn a_mistake_is_refused_and_says_what_to_do() {
    let repo = with("requires: [event: {what: a}, event: {what: b}]");
    for (args, why) in [
        (
            &["unrequire", "T1", "--event"][..],
            "T00001 has 2 events, so say which: event \"a\", event \"b\"",
        ),
        (
            &["unrequire", "T1", "--event", "c"],
            "doesn't wait for event \"c\"; it waits for event \"a\", event \"b\"",
        ),
        (&["unrequire", "T1", "--hold"], "doesn't wait for a hold"),
        (&["unrequire", "--event", "T1"], "name the items before --event"),
        (&["require", "T1", "--event", " "], "say what the event is for"),
        (&["require", "T1", "--event", "c", "--expected", "soon"], "soon"),
        (
            &["require", "T1", "--hold", "c", "--until", "2020-01-01"],
            "2020-01-01 has come",
        ),
        (
            &["require", "T1", "--hold", "c", "--expected", "2099-01-01"],
            "cannot be used with",
        ),
        (&["require", "T1", "--event", "c", "--hold", "d"], "cannot be used with"),
        (&["status", "done", "T1"], "hark unrequire T00001 --event '…'"),
    ] {
        let did = repo.run(args);
        assert_ne!(did.code, 0, "{args:?}: {}", did.out);
        assert!(did.err.contains(why), "{args:?}: {}", did.err);
    }
}

const PARSER: &str = "id_prefix: T
sites:
  ups: {url: 'https://www.ups.com/track?tracknum={parcel}'}
  parser: {service: github, repo: acme/parser}
default_site: parser
";

#[test]
fn a_link_is_typed_and_shown_short_and_kept_whole() {
    let start = "requires:\n  - event:\n      what: parts  # soon\n";
    let repo = with(start);
    repo.write(".plan/config.yml", PARSER);
    let ran = |args: &[&str]| repo.run(args).fine().out;
    let said = ran(&["require", "T1", "--link", "pr/12", "--what", "it's: fast"]);
    assert!(said.contains("now waits for parser:pr/12 \"it's: fast\""), "{said}");
    let link = "  - link:\n      url: https://github.com/acme/parser/pull/12\n      what: \"it's: fast\"\n";
    assert_eq!(entries(&repo), format!("{start}{link}"));

    // The same one, said otherwise: the rest of it changes, and not its address.
    for same in [
        "parser:12",
        "#12",
        "github:acme/parser#pr/12",
        "https://github.com/acme/parser/issues/12",
    ] {
        assert!(ran(&["require", "T1", "--link", same]).contains("no change"), "{same}");
    }
    ran(&[
        "require",
        "T1",
        "--link",
        "12",
        "--what",
        "streams",
        "--expected",
        "2099-01-01",
    ]);
    let changed = link.replace("it's: fast", "streams") + "      expected: 2099-01-01\n";
    assert_eq!(entries(&repo), format!("{start}{changed}"));
    ran(&["require", "T1", "--link", "12", "--what", "none", "--expected", "none"]);
    let bare = link.replace("      what: \"it's: fast\"\n", "");
    assert_eq!(entries(&repo), format!("{start}{bare}"));

    ran(&["require", "T1", "--link", "ups:1Z9", "--expected", "2020-01-01"]);
    let shown = ran(&["show", "T1"]);
    for said in [
        "parser:pr/12  https://github.com/acme/parser/pull/12",
        "late ups:1Z9 expected 2020-01-01  https://www.ups.com/track?tracknum=1Z9",
    ] {
        assert!(shown.contains(said), "{said}: {shown}");
    }
    let waiting = ran(&["waiting"]);
    assert!(
        waiting.contains("late ups:1Z9 expected") && !waiting.contains("https:"),
        "{waiting}"
    );
    let json: serde_json::Value = serde_json::from_str(&ran(&["show", "T1", "--format", "json"])).unwrap();
    let want = serde_json::json!({
        "kind": "link", "url": "https://github.com/acme/parser/pull/12", "what": null, "expected": null,
        "from": "T00001", "late": false,
    });
    assert!(json["waits"].as_array().unwrap().contains(&want), "{json}");

    // Without its site, one is still what it was.
    repo.write(".plan/config.yml", "id_prefix: T\n");
    let waiting = ran(&["waiting"]);
    assert!(
        waiting.contains("github:acme/parser#pr/12") && waiting.contains("https://www.ups.com/"),
        "{waiting}"
    );
    let said = ran(&["unrequire", "T1", "--link", "https://www.ups.com/track?tracknum=1Z9"]);
    assert!(said.contains("no longer waits for https://www.ups.com/"), "{said}");
    ran(&["unrequire", "T1", "--link", "github:acme/parser#12"]);
    assert_eq!(entries(&repo), start);
}

#[test]
fn a_mistake_in_a_link_is_refused_and_says_what_to_do() {
    let one = "https://example.com/1";
    let repo = with(&format!(
        "requires: [link: {{url: '{one}'}}, link: {{url: 'https://example.com/2'}}]"
    ));
    let before = repo.run(&["list"]).fine().out;
    let entries_before = entries(&repo);
    for (args, why) in [
        (&["require", "T1", "--link", "12"][..], "doesn't say which site"),
        (
            &["require", "T1", "--link", "gitlab:a/b#3"],
            "gitlab:a/b#issue/3 or gitlab:a/b#mr/3",
        ),
        (&["require", "T1", "--link", "githb:a/b#3"], "did you mean github?"),
        (
            &["require", "T1", "--link", "http://example.com"],
            "has to start with https://",
        ),
        (&["require", "T1", "--link", " "], "say what the link is for"),
        (
            &["require", "T1", "--link", one, "--what", " "],
            "say what the link is for",
        ),
        (&["require", "T1", "--link", one, "--what", "a\nb"], "must be one line"),
        (
            &["require", "T1", "--link", one, "--until", "2099-01-01"],
            "cannot be used with",
        ),
        (&["require", "T1", "--event", "a", "--link", one], "cannot be used with"),
        (&["require", "T1", "--event", "a", "--what", "b"], "cannot be used with"),
        (&["unrequire", "T1", "--link"], "has 2 links, so say which"),
        (
            &["unrequire", "T1", "--link", "github:a/b#1"],
            "doesn't wait for github:a/b#1; it waits for https",
        ),
        (&["unrequire", "--link", "T1"], "name the items before --link"),
        (&["status", "done", "T1"], "hark unrequire T00001 --link '…'"),
    ] {
        let did = repo.run(args);
        assert_ne!(did.code, 0, "{args:?}: {}", did.out);
        assert!(did.err.contains(why), "{args:?}: {}", did.err);
    }
    assert_eq!(repo.run(&["list"]).fine().out, before);
    assert_eq!(entries(&repo), entries_before);
}

#[test]
fn a_default_site_has_to_be_there() {
    let repo = with("");
    repo.write(".plan/config.yml", "id_prefix: T\ndefault_site: parser\n");
    let did = repo.run(&["check"]);
    assert_ne!(did.code, 0);
    let said = did.out + &did.err;
    assert!(
        said.contains("default_site: there's no site named 'parser'; there's github, gitlab, codeberg"),
        "{said}"
    );
    repo.write(".plan/config.yml", PARSER);
    repo.run(&["check"]).fine();
}

/// A project is paused with one command and resumed with another, and nothing under it is changed.
#[test]
fn a_project_is_paused_and_resumed() {
    let (repo, _) = plan(&[
        ("T00001", "kind: milestone"),
        ("T00002", "parent: T00001"),
        ("T00003", "parent: T00002"),
        ("T00004", "parent: T00001\nstatus: in-progress\nstarted: 2026-01-05"),
    ]);
    let before = repo.files();
    let next = || {
        repo.run(&["list", "--where", "is:ready", "--format", "json"])
            .fine()
            .out
    };
    let ready = next();
    assert!(ready.contains("T00003"), "{ready}");
    let asked = repo.run(&["require", "T1", "--hold", "waiting on budget", "--dry-run"]);
    assert!(asked.fine().out.contains("this holds 3 items, 1 in progress"));
    assert_eq!(repo.files(), before);
    let said = repo.run(&["require", "T1", "--hold", "waiting on budget"]).fine().out;
    assert!(said.contains("T00001: this holds 3 items, 1 in progress"), "{said}");
    assert!(!next().contains("T00003"));
    let shown = repo.run(&["show", "T3"]).fine().out;
    assert!(shown.contains("hold \"waiting on budget\" on T00001"), "{shown}");
    let json = repo.run(&["show", "T3", "--format", "json"]).fine().out;
    assert!(
        json.contains("\"from\": \"T00001\"") && json.contains("\"late\": false"),
        "{json}"
    );
    // It may be started all the same, and is told what holds it.
    let said = repo.run(&["status", "in-progress", "T3", "--dry-run"]).fine();
    assert!(said.out.contains("in-progress"), "{}", said.out);
    repo.run(&["standup", "--team"]).fine();
    let changed = repo.files().iter().zip(&before).filter(|(a, b)| a != b).count();
    assert_eq!(changed, 1);
    repo.run(&["unrequire", "T1", "--hold"]).fine();
    assert_eq!(next(), ready);
    assert_eq!(repo.files(), before);
}
