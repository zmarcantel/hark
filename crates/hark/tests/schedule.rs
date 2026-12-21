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
    plan::schedule::{Schedule, build, levels, tree_rows},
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
