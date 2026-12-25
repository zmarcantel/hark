//! Who does what when, what that puts at risk, and the working days it falls on.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{collections::BTreeMap, path::Path, sync::Arc};

use common::Repo;
use hark_core::{
    config::{Env, Workers},
    format::units::WorkWeek,
    plan::Plan,
    plan::schedule::{Schedule, build, levels, tree_rows, workers},
};
use jiff::civil::{Date, date};

const MONDAY: Date = date(2026, 12, 14);

/// Tasks, each an id, an estimate and other frontmatter.
fn plan(items: &[(&str, &str, &str)]) -> Plan {
    let repo = Repo::new();
    for (id, estimate, more) in items {
        let status = if more.contains("status:") { "" } else { "\nstatus: todo" };
        repo.item(
            id,
            &format!("title: {id}\nkind: task{status}\nestimate: {{total: {estimate}}}\n{more}"),
            "",
        );
    }
    load(&repo)
}

fn load(repo: &Repo) -> Plan {
    loaded(&repo.plan())
}

fn loaded(root: &Path) -> Plan {
    let mut plan = Plan::load(root, &Arc::new(Env::default()));
    plan.today = MONDAY;
    plan
}

fn bars(plan: &Plan, made: &Schedule) -> BTreeMap<String, (f64, f64)> {
    made.bars
        .iter()
        .map(|(row, b)| (plan.at(*row).unwrap().id.to_string(), (b.start, b.end)))
        .collect()
}

fn want(bars: &[(&str, f64, f64)]) -> BTreeMap<String, (f64, f64)> {
    bars.iter()
        .map(|(id, start, end)| ((*id).to_owned(), (*start, *end)))
        .collect()
}

fn critical(plan: &Plan, made: &Schedule) -> Vec<String> {
    let mut ids: Vec<_> = made
        .bars
        .iter()
        .filter(|(_, b)| b.critical)
        .map(|(row, _)| plan.at(*row).unwrap().id.to_string())
        .collect();
    ids.sort();
    ids
}

/// Someone with a queue that only they can do doesn't take what another will be free for.
#[test]
fn what_nobody_has_is_left_to_whoever_is_through_sooner() {
    let laid = |teams: &str, bo: &str, tasks: &[(&str, &str, &str)]| {
        let repo = Repo::new();
        repo.write(".plan/people.yml", &format!("ana:\nbo: {bo}\n"));
        repo.write(".plan/teams.yml", teams);
        for (id, estimate, more) in tasks {
            let more = if teams.is_empty() || more.contains("assignees") {
                (*more).to_owned()
            } else {
                format!("teams: [t]\n{more}")
            };
            let status = if more.contains("status") { "" } else { "\nstatus: todo" };
            let front = format!("title: {id}\nkind: task{status}\nestimate: {{total: {estimate}}}\n{more}");
            repo.item(id, &front, "");
        }
        let plan = load(&repo);
        bars(&plan, &build(&plan, Workers::Limit(2)))
    };
    let tasks = |last: &'static str| {
        [
            ("T00001", "1d", "assignees: [ana]"),
            ("T00002", "8d", "assignees: [ana]"),
            ("T00003", "2d", "assignees: [bo]"),
            ("T00004", "3d", last),
        ]
    };
    for teams in ["", "t: {members: [ana, bo]}\n"] {
        // It's shorter than what ana has left, but bo is through a day later, and ana is only after eight.
        let got = laid(teams, "", &tasks(""));
        assert_eq!(
            (got["T00002"], got["T00004"]),
            ((8.0, 72.0), (16.0, 40.0)),
            "{teams}{got:?}"
        );
        // Not if bo has left by then; and what's begun already waits for nobody.
        let got = laid(teams, "{left: 2026-12-15}", &tasks(""));
        assert_eq!(
            (got["T00004"], got["T00002"]),
            ((8.0, 32.0), (32.0, 96.0)),
            "{teams}{got:?}"
        );
        let got = laid(teams, "", &tasks("requires: [T00001]\nstatus: in-progress"));
        assert_eq!(got["T00004"].0, 8.0, "{teams}{got:?}");
    }
    // Nor when it would be late.
    let got = laid(
        "t: {members: [ana, bo]}\n",
        "",
        &tasks("requires: [T00001]\ndue: 2026-12-17"),
    );
    assert_eq!(got["T00004"], (8.0, 32.0), "{got:?}");
}

#[test]
fn one_person_works_in_order_and_never_idles() {
    let plan = plan(&[
        ("T00001", "8h", ""),
        ("T00002", "4h", "requires: [T00001]"),
        ("T00003", "2h", ""),
    ]);
    let made = build(&plan, Workers::Limit(1));
    assert!((made.finish() - 14.0).abs() < 1e-9 && made.at_risk.is_empty());
    let mut spans: Vec<_> = bars(&plan, &made).into_values().collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(spans.windows(2).all(|two| two[0].1 == two[1].0), "{spans:?}");
}

#[test]
fn nobody_waits_while_something_can_start() {
    let some = plan(&[
        ("T00001", "8h", ""),
        ("T00002", "8h", "requires: [T00001]"),
        ("T00003", "8h", ""),
    ]);
    let made = build(&some, Workers::Limit(2));
    assert_eq!(
        bars(&some, &made),
        want(&[("T00001", 0.0, 8.0), ("T00002", 8.0, 16.0), ("T00003", 0.0, 8.0)])
    );
    let after = "requires: [T00001]";
    let more = plan(&[
        ("T00001", "8h", ""),
        ("T00002", "8h", after),
        ("T00003", "8h", after),
        ("T00004", "8h", ""),
        ("T00005", "8h", ""),
    ]);
    assert_eq!(build(&more, Workers::Limit(2)).finish(), 24.0);
}

#[test]
fn someone_idle_doesnt_let_work_start_early() {
    let after = "requires: [T00002]";
    let some = plan(&[
        ("T00001", "1h", ""),
        ("T00002", "3h", ""),
        ("T00003", "3h", after),
        ("T00004", "8h", after),
    ]);
    let made = bars(&some, &build(&some, Workers::Limit(3)));
    assert_eq!((made["T00003"].0, made["T00004"].0), (3.0, 3.0));
}

/// Whoever is free takes what `next` would put first, whatever milestone it's under.
#[test]
fn what_next_puts_first_goes_first() {
    let made = |items: &[(&str, &str)]| {
        let repo = Repo::new();
        for (id, front) in items {
            repo.item(id, &format!("title: X\nstatus: todo\n{front}"), "");
        }
        load(&repo)
    };
    let first_done = |plan: &Plan, id: &str| {
        let bars = bars(plan, &build(plan, Workers::Assigned));
        let ready = plan.ready(None);
        assert_eq!(ready[0].item.id.as_str(), id);
        assert_eq!(bars[id].0, 0.0, "{bars:?}");
    };
    // An urgent fix, for a release after another.
    let releases = |minor: &str, patch: &str| {
        made(&[
            ("T00001", &format!("kind: milestone\n{minor}")),
            ("T00002", &format!("kind: milestone\n{patch}")),
            ("T00003", "kind: task\nparent: T00001\nestimate: {total: 5d}"),
            (
                "T00004",
                "kind: task\nparent: T00001\nrequires: [T00003]\nestimate: {total: 3d}",
            ),
            (
                "T00005",
                "kind: task\nparent: T00002\nimpact: XL\nestimate: {total: 4h}",
            ),
        ])
    };
    first_done(&releases("due: 2027-01-29", "due: 2027-01-06"), "T00005");
    first_done(&releases("", ""), "T00005");
    // Of two that matter as much, the sooner due.
    let due = made(&[
        ("T00001", "kind: task\nestimate: {total: 1d}\ndue: 2027-02-01"),
        ("T00002", "kind: task\nestimate: {total: 2d}\ndue: 2027-01-04"),
    ]);
    first_done(&due, "T00002");
}

/// What's under a milestone that waits for another comes after what isn't, and once that one is done it doesn't.
#[test]
fn early_work_isnt_early_once_the_milestone_before_it_is_done() {
    let repo = Repo::new();
    for (id, front) in [
        ("T00001", "kind: milestone"),
        ("T00002", "kind: milestone\nrequires: [T00001]"),
        ("T00003", "kind: milestone"),
        ("T00004", "kind: milestone\nrequires: [T00003]"),
        ("T00005", "kind: task\nparent: T00001\nestimate: {total: 1h}\nimpact: L"),
        (
            "T00006",
            "kind: task\nparent: T00002\nestimate: {total: 1h}\nimpact: XL",
        ),
        ("T00007", "kind: task\nparent: T00003\nestimate: {total: 1h}\nimpact: S"),
        (
            "T00008",
            "kind: task\nparent: T00004\nestimate: {total: 1h}\nimpact: XL",
        ),
    ] {
        repo.item(id, &format!("title: X\nstatus: todo\n{front}"), "");
    }
    let plan = load(&repo);
    let made = bars(&plan, &build(&plan, Workers::Limit(1)));
    let starts = ["T00005", "T00006", "T00007", "T00008"].map(|id| made[id].0);
    assert_eq!(starts, [0.0, 1.0, 2.0, 3.0]);
}

/// The same made-up plans each time, with people, requirements and estimates of all sorts.
#[test]
fn no_schedule_breaks_its_own_rules() {
    let mut state: u64 = 88_172_645_463_325_252;
    let mut pick = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % 1_000_003).unwrap() % n
    };
    for _ in 0..120 {
        let items: Vec<(String, &str, String)> = (1..4 + pick(14))
            .map(|n| {
                let who = [
                    "",
                    "assignees: [ana]\n",
                    "assignees: [ben]\n",
                    "assignees: [ana, ben, cy]\n",
                ][pick(4)];
                let needs = if n > 1 && pick(2) == 0 {
                    format!("requires: [T{:05}]", 1 + pick(n - 1))
                } else {
                    String::new()
                };
                let hours = ["1h", "4h", "2d", "0.2h"][pick(4)];
                (format!("T{n:05}"), hours, format!("{who}{needs}"))
            })
            .collect();
        let items: Vec<(&str, &str, &str)> = items.iter().map(|(a, b, c)| (a.as_str(), *b, c.as_str())).collect();
        let plan = plan(&items);
        for workers in [
            Workers::Assigned,
            Workers::Limit(1),
            Workers::Limit(2),
            Workers::Limit(5),
            Workers::All,
        ] {
            let made = build(&plan, workers);
            assert_eq!(made.bars.len(), items.len(), "{workers:?} {items:?}");
            let most = if let Workers::Limit(n) = made.workers {
                n
            } else {
                usize::MAX
            };
            for item in plan.items() {
                let bar = made.bars[&item.row];
                for required in plan.requires(item) {
                    assert!(bar.start >= made.bars[&required.row].end, "{workers:?} {items:?}");
                }
                if bar.end <= bar.start {
                    continue;
                }
                // Whatever else is being done as this begins.
                let others = || {
                    plan.items().filter(|i| {
                        let b = made.bars[&i.row];
                        i.row != item.row && b.start <= bar.start && bar.start < b.end
                    })
                };
                assert!(others().count() < most, "{workers:?} {items:?}");
                if let [who] = item.assignees.as_slice() {
                    assert!(
                        others().all(|i| i.assignees != [who.clone()]),
                        "{who:?} {workers:?} {items:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn nobody_does_two_things_at_once() {
    let hers = plan(&[
        ("T00001", "8h", "assignees: [ana]"),
        ("T00002", "8h", "assignees: [ana]"),
        ("T00003", "8h", "assignees: [ben]"),
    ]);
    let one_each = want(&[("T00001", 0.0, 8.0), ("T00002", 8.0, 16.0), ("T00003", 0.0, 8.0)]);
    // However many others there are, her second waits for her.
    for workers in [Workers::Assigned, Workers::Limit(2), Workers::Limit(9), Workers::All] {
        assert_eq!(bars(&hers, &build(&hers, workers)), one_each, "{workers:?}");
    }
    assert_eq!(build(&hers, Workers::Limit(1)).finish(), 24.0);
}

#[test]
fn moving_work_to_someone_with_none_brings_the_finish_forward() {
    let with = |who: &str| {
        plan(&[
            ("T00001", "8h", "assignees: [ana]"),
            ("T00002", "8h", &format!("assignees: [{who}]")),
        ])
    };
    let finish = |who: &str| build(&with(who), Workers::Limit(2)).finish();
    assert_eq!((finish("ana"), finish("ben")), (16.0, 8.0));
}

#[test]
fn what_nobody_has_goes_to_whoever_is_free_first() {
    let some = plan(&[
        ("T00001", "8h", "assignees: [ana]"),
        ("T00002", "2h", "assignees: [ben]"),
        ("T00003", "8h", ""),
        ("T00004", "1h", "assignees: [ben]\nrequires: [T00002]"),
        ("T00005", "4h", "assignees: [ben]\nrequires: [T00001]"),
    ]);
    // Ben takes it once he's free, after a shorter one of his own, and then he's busy: his last waits for it, though
    // Ana's was done at 8.
    let theirs = want(&[
        ("T00001", 0.0, 8.0),
        ("T00002", 0.0, 2.0),
        ("T00003", 3.0, 11.0),
        ("T00004", 2.0, 3.0),
        ("T00005", 11.0, 15.0),
    ]);
    assert_eq!(bars(&some, &build(&some, Workers::Assigned)), theirs);
    // With one more who has nothing, it's theirs at once.
    let made = bars(&some, &build(&some, Workers::Limit(3)));
    assert_eq!((made["T00003"], made["T00004"]), ((0.0, 8.0), (2.0, 3.0)));
    // Of two who are free, it's the one with less to do.
    let some = plan(&[
        ("T00001", "1h", ""),
        ("T00002", "8h", "assignees: [ana]"),
        ("T00003", "2h", "assignees: [ben]"),
    ]);
    let made = bars(&some, &build(&some, Workers::Assigned));
    assert_eq!((made["T00002"].0, made["T00003"].0), (0.0, 1.0));
}

#[test]
fn what_several_have_is_done_by_whichever_is_free_first() {
    let shared = plan(&[
        ("T00001", "8h", "assignees: [ana]"),
        ("T00002", "2h", "assignees: [ben]"),
        ("T00003", "3h", "assignees: [ana, ben]"),
        ("T00004", "1h", "assignees: [ana]"),
    ]);
    // It takes its three hours once, and leaves the other free.
    assert_eq!(
        bars(&shared, &build(&shared, Workers::Assigned)),
        want(&[
            ("T00001", 4.0, 12.0),
            ("T00002", 0.0, 2.0),
            ("T00003", 1.0, 4.0),
            ("T00004", 0.0, 1.0)
        ])
    );
}

#[test]
fn a_decision_takes_its_owners_time_unless_its_assigned() {
    let with = |kind: &str, who: &str| {
        let repo = Repo::new();
        let task = "title: a\nkind: task\nstatus: todo\nestimate: {total: 8h}\nassignees: [ana]";
        repo.item("T00001", task, "");
        repo.item("T00002", &format!("title: b\nkind: {kind}\nstatus: todo\n{who}"), "");
        let plan = load(&repo);
        (
            bars(&plan, &build(&plan, Workers::Limit(2)))["T00002"].0,
            workers(&plan),
        )
    };
    assert_eq!(with("decision", "owner: ana"), (8.0, Workers::Limit(1)));
    assert_eq!(with("decision", "owner: ben"), (0.0, Workers::Limit(2)));
    assert_eq!(
        with("decision", "owner: ana\nassignees: [ben]"),
        (0.0, Workers::Limit(2))
    );
    assert_eq!(with("task", "owner: ana"), (0.0, Workers::Limit(1)));
}

#[test]
fn there_are_as_many_as_have_open_work() {
    let count = |items: &[(&str, &str, &str)]| workers(&plan(items));
    assert_eq!(count(&[("T00001", "8h", ""), ("T00002", "8h", "")]), Workers::Limit(1));
    let some = [
        ("T00001", "8h", "assignees: [ana, ben]"),
        ("T00002", "8h", "assignees: [ana]"),
        ("T00003", "8h", "assignees: [cy]\nstatus: done"),
        ("T00004", "8h", "owner: di"),
    ];
    assert_eq!(count(&some), Workers::Limit(2));
    let made = build(&plan(&some), Workers::Assigned);
    assert_eq!((made.workers, made.finish()), (Workers::Limit(2), 16.0));
}

#[test]
fn the_longest_chain_goes_through_who_has_it() {
    let some = plan(&[
        ("T00001", "8h", "assignees: [ana]"),
        ("T00002", "8h", "assignees: [ana]"),
        ("T00003", "8h", ""),
        ("T00004", "4h", "requires: [T00003]"),
    ]);
    assert_eq!(critical(&some, &build(&some, Workers::All)), ["T00001", "T00002"]);
}

#[test]
fn work_in_progress_goes_first_and_finished_work_takes_no_time() {
    let plan = plan(&[
        ("T00001", "8h", ""),
        ("T00002", "8h", "status: in-progress"),
        ("T00003", "8h", "status: done"),
    ]);
    let made = build(&plan, Workers::Limit(1));
    assert_eq!(bars(&plan, &made), want(&[("T00001", 8.0, 16.0), ("T00002", 0.0, 8.0)]));
}

#[test]
fn as_many_people_as_it_takes() {
    let plan = plan(&[
        ("T00001", "8h", ""),
        ("T00002", "16h", "requires: [T00001]"),
        ("T00003", "8h", ""),
    ]);
    let made = build(&plan, Workers::All);
    assert_eq!(
        bars(&plan, &made),
        want(&[("T00001", 0.0, 8.0), ("T00002", 8.0, 24.0), ("T00003", 0.0, 8.0)])
    );
    assert_eq!(critical(&plan, &made), ["T00001", "T00002"]);
}

#[test]
fn requiring_a_milestone_waits_for_all_of_it() {
    let repo = Repo::new();
    let (mut n, mut last) = (1, None::<String>);
    for size in [4, 3, 2] {
        let top = format!("T{n:05X}");
        repo.item(&top, "title: M\nkind: milestone\nstatus: todo", "");
        n += 1;
        // Each milestone's work requires the one before it; the milestone requires nothing itself.
        let requires = last.map(|l| format!("\nrequires: [{l}]")).unwrap_or_default();
        for _ in 0..size {
            let hours = n % 3 + 1;
            repo.item(
                &format!("T{n:05X}"),
                &format!("title: X\nkind: task\nstatus: todo\nparent: {top}{requires}\nestimate: {{total: {hours}h}}"),
                "",
            );
            n += 1;
        }
        last = Some(top);
    }
    let plan = load(&repo);
    for workers in [Workers::All, Workers::Limit(1), Workers::Limit(2)] {
        let made = build(&plan, workers);
        let span = |id: &str| made.spans[&plan.items().find(|i| i.id == *id).unwrap().row];
        assert!(span("T00006").0 >= span("T00001").1 && span("T0000A").0 >= span("T00006").1);
        assert_eq!(made.bars.len(), 9);
    }
    let longest: Vec<_> = (2..=12)
        .filter(|n| ![6, 10].contains(n) && n % 3 == 2)
        .map(|n| format!("T{n:05X}"))
        .collect();
    assert_eq!(critical(&plan, &build(&plan, Workers::All)), longest);
    let steps: Vec<Vec<String>> = levels(&plan)
        .iter()
        .map(|l| l.iter().map(|row| plan.at(*row).unwrap().id.to_string()).collect())
        .collect();
    assert_eq!(
        steps,
        [
            &["T00002", "T00003", "T00004", "T00005"][..],
            &["T00007", "T00008", "T00009"],
            &["T0000B", "T0000C"]
        ]
    );
}

/// What a milestone requires itself holds it up from the start, and whatever waits for it, but not its own work.
#[test]
fn a_milestone_waits_for_what_it_requires_itself() {
    let due = "due: 2027-01-05";
    let made_with = |own: &str| {
        let repo = Repo::new();
        let task = |id: &str, days: &str, more: &str| {
            let status = if more.contains("status:") { "" } else { "status: todo\n" };
            repo.item(
                id,
                &format!("title: X\nkind: task\n{status}estimate: {{total: {days}}}\n{more}"),
                "",
            );
        };
        task("T00001", "20d", "assignees: [ana]");
        // A release that requires it, in a larger one, with a launch after that.
        repo.item(
            "T00002",
            &format!("title: R\nkind: milestone\nstatus: todo\nparent: T00004\nrequires: [T00001]\n{due}"),
            "",
        );
        task("T00003", "1d", &format!("parent: T00002\nassignees: [ben]\n{own}"));
        repo.item("T00004", &format!("title: L\nkind: milestone\nstatus: todo\n{due}"), "");
        task("T00005", "1d", "requires: [T00002]\nassignees: [ben]");
        load(&repo)
    };
    for own in ["", "status: done"] {
        let plan = made_with(own);
        for workers in [Workers::Assigned, Workers::All] {
            let made = build(&plan, workers);
            let row = |id: &str| plan.items().find(|i| i.id == *id).unwrap().row;
            let end = |id: &str| made.extent(row(id)).unwrap().1;
            assert_eq!((end("T00002"), end("T00004")), (160.0, 160.0), "{own} {workers:?}");
            assert!(made.at_risk.contains(&row("T00002")) && made.at_risk.contains(&row("T00004")));
            assert_eq!(made.bars[&row("T00005")].start, 160.0);
            if own.is_empty() {
                assert_eq!((made.bars[&row("T00003")].start, end("T00003")), (0.0, 8.0));
            }
        }
        let last: Vec<_> = levels(&plan).pop().unwrap();
        assert_eq!(last, [plan.items().find(|i| i.id == *"T00005").unwrap().row]);
    }
}

/// What's under a decision may wait for it, directly or not. The decision doesn't wait for that then.
#[test]
fn work_under_a_decision_can_wait_for_it() {
    for between in ["kind: task\nestimate: {total: 1d}", "kind: milestone"] {
        let repo = Repo::new();
        let front = |more: &str| format!("title: X\nstatus: todo\n{more}");
        repo.item("T00001", &front("kind: decision"), "");
        repo.item("T00002", &front(&format!("{between}\nrequires: [T00001]")), "");
        repo.item(
            "T00003",
            &front("kind: task\nparent: T00001\nrequires: [T00002]\nestimate: {total: 1d}"),
            "",
        );
        if between.contains("milestone") {
            repo.item(
                "T00004",
                &front("kind: task\nparent: T00002\nestimate: {total: 1d}"),
                "",
            );
        }
        let plan = load(&repo);
        let made = build(&plan, Workers::All);
        let row = |id: &str| plan.items().find(|i| i.id == *id).unwrap().row;
        assert_eq!(made.bars[&row("T00003")].start, 8.0, "{between}");
        assert_eq!(made.extent(row("T00001")), Some((8.0, 16.0)));
    }
}

#[test]
fn at_risk_counts_working_days() {
    // Six working days from a Monday end the Monday after: the weekend between isn't work.
    for (due, risky) in [("2026-12-20", true), ("2026-12-21", false)] {
        let plan = plan(&[("T00001", "48h", &format!("due: {due}"))]);
        let made = build(&plan, Workers::Limit(1));
        assert_eq!(made.ends_on(made.finish()), date(2026, 12, 21));
        assert_eq!(made.at_risk.len(), usize::from(risky), "{due}");
    }
}

#[test]
fn dates_end_somewhere() {
    assert_eq!(WorkWeek::default().days_on(MONDAY, 1_000_000_000), Date::MAX);
    assert_eq!(WorkWeek::default().days_on(date(2026, 12, 19), 1), date(2026, 12, 21));
}

/// Due at a weekend is due by the Friday before it, which is the last day anyone works on it.
#[test]
fn due_at_a_weekend_means_friday() {
    for (total, due, risky) in [
        ("40h", "2026-12-19", false),
        ("40h", "2026-12-20", false),
        ("48h", "2026-12-19", true),
        ("32h", "2026-12-17", false),
    ] {
        let plan = plan(&[("T00001", total, &format!("due: {due}"))]);
        assert_eq!(
            build(&plan, Workers::Limit(1)).at_risk.len(),
            usize::from(risky),
            "{total} by {due}"
        );
    }
    // Begun on a Saturday, an hour's work ends on Monday, after what was due that same Saturday.
    let mut plan = plan(&[("T00001", "1h", "due: 2026-12-19")]);
    plan.today = date(2026, 12, 19);
    assert_eq!(build(&plan, Workers::Limit(1)).at_risk.len(), 1);
    // And due on the Sunday after a week that ends on that Sunday's Monday.
    plan.today = date(2026, 12, 20);
    assert_eq!(build(&plan, Workers::Limit(1)).at_risk.len(), 1);
}

/// An item whose parts are all finished is still to be done, as `next` says it is, though its roll-up has
/// no work left; what requires it comes after it.
#[test]
fn what_is_left_of_a_parent_is_work() {
    let plan = plan(&[
        ("T00001", "8h", ""),
        ("T00002", "8h", "parent: T00001\nstatus: done"),
        ("T00003", "8h", "requires: [T00001]"),
        ("T00004", "8h", "parent: T00001\nstatus: dropped"),
        ("T00005", "8h", "parent: T00004"),
    ]);
    let row = |id: &str| plan.get(id).unwrap().row;
    assert!(plan.is_ready(plan.get("T00001").unwrap()));
    assert_eq!(
        levels(&plan),
        vec![vec![row("T00001"), row("T00005")], vec![row("T00003")]]
    );
    let made = build(&plan, Workers::Limit(1));
    assert_eq!(made.bars[&row("T00001")].end - made.bars[&row("T00001")].start, 0.0);
    assert_eq!(made.finish(), 16.0);
    let shown: Vec<_> = tree_rows(&plan, None).into_iter().collect();
    assert_eq!(
        shown,
        vec![
            (row("T00001"), 0),
            (row("T00002"), 1),
            (row("T00004"), 1),
            (row("T00005"), 2),
            (row("T00003"), 0)
        ]
    );
}

/// Nothing is scheduled on a day that isn't worked, and something due on one is due by the day before it.
#[test]
fn a_plan_says_which_days_are_worked() {
    let repo = Repo::new();
    repo.write(".plan/config.yml", "work: {hours_per_day: 6, days: [mon, tue, thu]}\n");
    repo.item(
        "T00001",
        "title: A\nkind: task\nstatus: todo\nestimate: {total: 1w}\ndue: 2026-12-18",
        "",
    );
    repo.item("T00002", "title: B\nkind: task\nstatus: todo\ndue: 2026-12-23", "");
    let plan = load(&repo);
    let made = build(&plan, Workers::Limit(1));
    assert_eq!(
        bars(&plan, &made),
        want(&[("T00001", 0.0, 18.0), ("T00002", 18.0, 24.0)])
    );
    assert_eq!(
        (made.ends_on(18.0), made.ends_on(24.0)),
        (date(2026, 12, 17), date(2026, 12, 21))
    );
    assert!(made.at_risk.is_empty());
}

/// What only someone who has left has goes to whoever is free, and they're none of those there are.
#[test]
fn someone_who_has_left_does_nothing() {
    let repo = Repo::new();
    repo.write(
        ".plan/people.yml",
        "ana:\nsam: {left: 2026-12-11}\nkim: {left: 2026-12-14}\n",
    );
    for (id, who) in [
        ("T00001", "sam"),
        ("T00002", "ana"),
        ("T00003", "sam, ana"),
        ("T00004", "kim"),
    ] {
        let front = format!("title: A\nkind: task\nstatus: todo\nassignees: [{who}]\nestimate: {{total: 1d}}");
        repo.item(id, &front, "");
    }
    let decision = "title: D\nkind: decision\nstatus: todo\nowner: ana\nassignees: [sam]\nestimate: {total: 1d}";
    repo.item("T00005", decision, "");
    let plan = load(&repo);
    assert_eq!(workers(&plan), Workers::Limit(2));
    let made = bars(&plan, &build(&plan, Workers::Assigned));
    let total: f64 = made.values().map(|(start, end)| end - start).sum();
    assert_eq!(total, 40.0);
    // Its owner has the decision, after or before the two that only they can do.
    let hers: Vec<f64> = ["T00002", "T00003", "T00005"].map(|id| made[id].0).to_vec();
    assert!(
        hers.iter().all(|a| hers.iter().filter(|b| a == *b).count() == 1),
        "{made:?}"
    );
}

/// Tenths of hours don't add up exactly in binary: forty times 0.2 is a hair more than a day's 8.
#[test]
fn tenths_of_hours_dont_spill_into_another_day() {
    for (each, many, day) in [
        (0.2, 40, MONDAY),
        (0.4, 20, MONDAY),
        (0.8, 20, date(2026, 12, 15)),
        (0.8, 30, date(2026, 12, 16)),
        (1.6, 15, date(2026, 12, 16)),
    ] {
        let items: Vec<(String, String)> = (1..=many).map(|n| (format!("T{n:05X}"), format!("{each}h"))).collect();
        let items: Vec<(&str, &str, &str)> = items.iter().map(|(id, e)| (id.as_str(), e.as_str(), "")).collect();
        let made = build(&plan(&items), Workers::Limit(1));
        assert_eq!(
            made.ends_on(made.finish()),
            day,
            "{many} of {each}h end at {}",
            made.finish()
        );
    }
}
