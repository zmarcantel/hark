//! The days that each person works: part-time, away, and until they leave.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{collections::BTreeMap, sync::Arc};

use common::Repo;
use hark_core::{
    config::{Env, Workers},
    plan::Plan,
    plan::schedule::{Schedule, at_risk_for, build},
};
use jiff::civil::{Date, date};

const MONDAY: Date = date(2026, 12, 14);
const PEOPLE: &str = ".plan/people.yml";

/// Tasks of `(id, estimate, more)`, and the people.
fn plan(people: &str, tasks: &[(&str, &str, &str)]) -> Plan {
    plan_of(people, "", tasks)
}

fn plan_of(people: &str, config: &str, tasks: &[(&str, &str, &str)]) -> Plan {
    let repo = Repo::new();
    repo.write(PEOPLE, people);
    repo.write(".plan/config.yml", config);
    for (id, estimate, more) in tasks {
        let more = if more.is_empty() {
            String::new()
        } else {
            format!("\n{more}")
        };
        let front = format!("title: {id}\nkind: task\nstatus: todo\nestimate: {{total: {estimate}}}{more}");
        repo.item(id, &front, "");
    }
    let mut plan = Plan::load(&repo.plan(), &Arc::new(Env::default()));
    let report = plan.full_report();
    let wrong = report.errors().into_iter().find(|p| p.place == "people.yml");
    assert!(wrong.is_none(), "{wrong:?}");
    plan.today = MONDAY;
    plan
}

fn made(plan: &Plan) -> Schedule {
    build(plan, Workers::Assigned)
}

/// The day each is likely done.
fn ends(plan: &Plan, made: &Schedule) -> BTreeMap<String, String> {
    let day = |row| made.likely(row).map(|d| d.strftime("%a %m-%d").to_string());
    let all = plan.items().map(|i| (i.id.to_string(), day(i.row).unwrap_or_default()));
    all.collect()
}

fn is(days: &[(&str, &str)]) -> BTreeMap<String, String> {
    days.iter()
        .map(|(id, day)| ((*id).to_owned(), (*day).to_owned()))
        .collect()
}

#[test]
fn a_part_time_day_takes_less_off_an_estimate() {
    for (work, first, second) in [
        ("", "Tue 12-15", "Wed 12-16"),
        ("work: {hours_per_day: 4}", "Thu 12-17", "Mon 12-21"),
        ("work: {days: [mon, tue]}", "Tue 12-15", "Mon 12-21"),
        ("work: {days: [tue, thu], hours_per_day: 4}", "Thu 12-24", "Thu 12-31"),
        ("work: {hours_per_day: 16}", "Mon 12-14", "Tue 12-15"),
        ("away: [2026-12-15..2026-12-17]", "Fri 12-18", "Mon 12-21"),
        ("away: [2026-12-14]", "Wed 12-16", "Thu 12-17"),
        ("away: [2026-12-01..2026-12-13]", "Tue 12-15", "Wed 12-16"),
        ("away: [2026-12-15, 2026-12-14..2026-12-16]", "Fri 12-18", "Mon 12-21"),
        ("away: [2026-12-19..2026-12-20]", "Tue 12-15", "Wed 12-16"),
    ] {
        let plan = plan(
            &format!("ana: {{{work}}}\n"),
            &[
                ("T00001", "2d", "assignees: [ana]\nimpact: L"),
                ("T00002", "1d", "assignees: [ana]"),
            ],
        );
        assert_eq!(
            ends(&plan, &made(&plan)),
            is(&[("T00001", first), ("T00002", second)]),
            "{work}"
        );
    }
}

/// Someone may work when the project doesn't. Nobody else does then, and what follows theirs waits until it's worked.
#[test]
fn a_day_only_one_of_them_works_is_only_theirs() {
    let people = "ana: {work: {days: [sat]}}\nben:\n";
    let tasks = [
        ("T00001", "1d", "assignees: [ana]"),
        ("T00002", "6d", "assignees: [ben]"),
        ("T00003", "1d", "requires: [T00001]\nassignees: [ben]"),
        ("T00004", "1d", "requires: [T00001]"),
    ];
    let plan = plan(people, &tasks);
    let days = is(&[
        ("T00001", "Sat 12-19"),
        ("T00002", "Mon 12-21"),
        ("T00003", "Tue 12-22"),
        ("T00004", "Wed 12-23"),
    ]);
    assert_eq!(ends(&plan, &made(&plan)), days);
    // As many as it takes: the last has someone of its own, from the Monday.
    assert_eq!(ends(&plan, &build(&plan, Workers::All))["T00004"], "Mon 12-21");
}

#[test]
fn what_several_have_goes_to_who_is_there() {
    let tasks = [
        ("T00001", "1d", "assignees: [ana, ben]"),
        ("T00002", "1d", "assignees: [ana]"),
        ("T00003", "1d", ""),
        ("T00004", "1d", "assignees: [ben]"),
    ];
    let plan = plan("ana: {away: [2026-12-14..2026-12-18]}\nben:\n", &tasks);
    let days = is(&[
        ("T00001", "Mon 12-14"),
        ("T00002", "Mon 12-21"),
        ("T00003", "Tue 12-15"),
        ("T00004", "Wed 12-16"),
    ]);
    assert_eq!(ends(&plan, &made(&plan)), days);
}

/// Nobody begins what they'd not have done by their last day: it goes to who else has it, or anyone.
#[test]
fn who_is_leaving_does_what_they_can_until_then() {
    let tasks = [
        ("T00001", "2d", "assignees: [kim]\nimpact: L"),
        ("T00002", "2d", "assignees: [kim]"),
        ("T00003", "1d", "assignees: [kim]"),
        ("T00004", "4d", "assignees: [ana]"),
    ];
    let both = plan("ana:\nkim: {left: 2026-12-16}\n", &tasks);
    let days = is(&[
        ("T00001", "Tue 12-15"),
        ("T00002", "Mon 12-21"),
        ("T00003", "Wed 12-16"),
        ("T00004", "Thu 12-17"),
    ]);
    assert_eq!(ends(&both, &made(&both)), days);
    // With nobody else there at all, someone takes it on.
    let alone = plan("kim: {left: 2026-12-16}\n", &tasks[..3]);
    let made = made(&alone);
    assert_eq!(made.bars.len(), 3, "everything has its place");
    assert_eq!(ends(&alone, &made)["T00001"], "Tue 12-15");
    assert_eq!(ends(&alone, &made)["T00002"], "Fri 12-18");
}

/// Everyone's own days say no more than the project's do, so all is where it was, to the bit.
#[test]
fn no_date_moves_where_nobody_is_apart() {
    let tasks: Vec<(String, String, String)> = (1..60)
        .map(|n: usize| {
            let who = ["ana", "ben", "ana, ben", ""][n % 4];
            let who = if who.is_empty() {
                String::new()
            } else {
                format!("assignees: [{who}]\n")
            };
            let needs = if n > 7 && n.is_multiple_of(3) {
                format!("requires: [T{:05X}]\n", n - 7)
            } else {
                String::new()
            };
            let more = format!("{who}{needs}due: 2026-12-{}", 15 + n % 16);
            (format!("T{n:05X}"), format!("{}h", 1 + n * 7 % 23), more)
        })
        .collect();
    let tasks: Vec<(&str, &str, &str)> = tasks
        .iter()
        .map(|(a, b, c)| (a.as_str(), b.as_str(), c.as_str()))
        .collect();
    let plain = plan("ana:\nben:\n", &tasks);
    let same = "ana: {work: {days: [mon, tue, wed, thu, fri], hours_per_day: 8}, away: [2026-12-01..2026-12-13]}\n\
                ben: {left: ~}\ncy: {work: {days: [sat]}, away: [2026-12-15]}\n";
    let same = plan(same, &tasks);
    // Away on a day nobody works, and until long after: worked out person by person, and still the same.
    let longer = "ana: {away: [2026-12-19..2026-12-20]}\nben: {left: 2099-01-01}\n";
    let longer = plan(longer, &tasks);
    for workers in [Workers::Assigned, Workers::All, Workers::Limit(1), Workers::Limit(5)] {
        let bars = |plan: &Plan| {
            let made = build(plan, workers);
            let mut bars: Vec<_> = made.bars.iter().map(|(row, bar)| (*row, *bar)).collect();
            bars.sort_by_key(|(row, _)| *row);
            (bars, made.at_risk, made.week)
        };
        let (was, risky, week) = bars(&plain);
        assert_eq!((was.clone(), risky.clone(), week), bars(&same), "{workers}");
        let (is, still_risky, _) = bars(&longer);
        assert_eq!(risky, still_risky);
        for ((row, a), (other, b)) in was.iter().zip(&is) {
            assert_eq!((row, a.critical), (other, b.critical), "{workers}");
            assert!(
                (a.start - b.start).abs() < 1e-6 && (a.end - b.end).abs() < 1e-6,
                "{workers}: {a:?} {b:?}"
            );
        }
    }
}

/// Whatever people's days are, nobody does anything on a day off, or two things at once, and all of it's done.
#[test]
fn nothing_falls_on_a_day_off() {
    let weeks = [
        "",
        "days: [mon, tue]",
        "days: [wed, sat]",
        "hours_per_day: 3",
        "days: [sun], hours_per_day: 10",
    ];
    let away = [
        "",
        "2026-12-14..2026-12-16",
        "2026-12-17, 2026-12-28..2027-01-08",
        "2026-12-15",
    ];
    for seed in 0..40usize {
        let person = |n: usize| {
            let (week, away) = (weeks[(seed + n * 3) % 5], away[(seed / 5 + n) % 4]);
            let left = if (seed + n).is_multiple_of(7) {
                ", left: 2026-12-30"
            } else {
                ""
            };
            format!("p{n}: {{work: {{{week}}}, away: [{away}]{left}}}\n")
        };
        let people: String = (0..3).map(person).collect();
        let tasks: Vec<(String, String, String)> = (1..14)
            .map(|n: usize| {
                let who = match (seed + n) % 5 {
                    4 => String::new(),
                    3 => "assignees: [p0, p2]\n".to_owned(),
                    p => format!("assignees: [p{}]\n", p % 3),
                };
                let needs = if n > 3 && n.is_multiple_of(2) {
                    format!("requires: [T{:05X}]", n - 3)
                } else {
                    String::new()
                };
                let id = format!("T{n:05X}");
                (
                    id,
                    format!("{}h", 1 + (n * 5 + seed) % 19),
                    format!("{who}{needs}").trim().to_owned(),
                )
            })
            .collect();
        let tasks: Vec<(&str, &str, &str)> = tasks
            .iter()
            .map(|(a, b, c)| (a.as_str(), b.as_str(), c.as_str()))
            .collect();
        let plan = plan(&people, &tasks);
        for workers in [Workers::Assigned, Workers::All, Workers::Limit(2)] {
            let made = build(&plan, workers);
            assert_eq!(made.bars.len(), 13, "{people}");
            let mut theirs: BTreeMap<&str, Vec<(f64, f64)>> = BTreeMap::new();
            for (row, bar) in &made.bars {
                let item = plan.at(*row).unwrap();
                for needed in plan.requires(item) {
                    assert!(made.bars[&needed.row].end <= bar.start + 1e-6, "{people}");
                }
                let [who] = item.assignees.as_slice() else { continue };
                let person = plan.people.as_ref().unwrap().get(who).unwrap();
                if person.left.is_some() {
                    continue; // it may be another's by then
                }
                // On the first and the last day of it, they're there.
                for at in [made.ends_on(bar.start + 1e-3), made.ends_on(bar.end)] {
                    let days = person.work.days.unwrap_or([true, true, true, true, true, false, false]);
                    let weekday = usize::try_from(at.weekday().to_monday_zero_offset()).unwrap();
                    assert!(days[weekday], "{item:?} on {at}: {people}");
                    assert!(
                        !person.away.iter().any(|d| d.first <= at && at <= d.last),
                        "{at}: {people}"
                    );
                }
                theirs.entry(who).or_default().push((bar.start, bar.end));
            }
            for bars in theirs.values_mut() {
                bars.sort_by(|a, b| a.0.total_cmp(&b.0));
                assert!(bars.windows(2).all(|w| w[0].1 <= w[1].0 + 1e-6), "{bars:?}: {people}");
            }
        }
    }
}

/// With days between two things that nobody could have worked on, the chain still goes through both.
#[test]
fn the_longest_chain_goes_over_days_off() {
    let tasks = [
        ("T00001", "2d", "assignees: [ana]"),
        ("T00002", "1d", "assignees: [ana]\nrequires: [T00001]"),
        ("T00003", "3d", "assignees: [ben]"),
    ];
    let chain = |people: &str| {
        let plan = plan(people, &tasks);
        let made = build(&plan, Workers::All);
        let mut ids: Vec<String> = made
            .bars
            .iter()
            .filter(|(_, b)| b.critical)
            .map(|(row, _)| plan.at(*row).unwrap().id.to_string())
            .collect();
        ids.sort();
        ids.join(" ")
    };
    assert_eq!(chain("ana: {work: {days: [mon, tue]}}\nben:\n"), "T00001 T00002");
    // Ana's first could be a day later, when she's back only after it.
    assert_eq!(chain("ana:\nben: {away: [2026-12-16..2026-12-30]}\n"), "T00003");
}

#[test]
fn what_is_late_for_someones_days_says_whose() {
    let tasks = [
        ("T00001", "2d", "assignees: [ana]\ndue: 2026-12-16"),
        ("T00002", "9d", "assignees: [ben]\ndue: 2026-12-16"),
        ("T00003", "1d", "requires: [T00001]\nassignees: [cy]\ndue: 2026-12-17"),
    ];
    let plan = plan(
        "ana: {away: [2026-12-15..2026-12-17]}\nben: {work: {hours_per_day: 4}}\ncy: {away: [2026-12-14]}\n",
        &tasks,
    );
    let made = made(&plan);
    assert_eq!(made.at_risk.len(), 3);
    let whose = at_risk_for(&plan, &made);
    let of = |id: &str| {
        let row = plan.items().find(|i| *i.id == *id).unwrap().row;
        whose
            .get(&row)
            .map(|who| who.iter().map(|h| h.to_string()).collect::<Vec<_>>())
    };
    assert_eq!(of("T00001"), Some(vec!["ana".to_owned()]));
    assert_eq!(of("T00002"), None, "it'd be late anyway");
    assert_eq!(of("T00003"), Some(vec!["ana".to_owned()]));
}

// -- by command ----------------------------------------------------------------------------------

fn repo(people: &str) -> Repo {
    let repo = Repo::new();
    repo.write(PEOPLE, people);
    repo
}

fn run(repo: &Repo, command: &str) -> common::Did {
    repo.run(&command.split(' ').collect::<Vec<_>>())
}

const ANA: &str = "ana:\n  name: Ana\n  emails: [ana@example.com]\n";

#[test]
fn days_are_set_by_command_one_to_a_line() {
    let repo = repo(ANA);
    for (command, more) in [
        ("people edit ana --days tue,mon", "  work:\n    days: [mon, tue]\n"),
        (
            "people edit me --hours 6",
            "  work:\n    days: [mon, tue]\n    hours_per_day: 6\n",
        ),
        ("people edit ana --days none", "  work:\n    hours_per_day: 6\n"),
        ("people edit ana --hours none", ""),
        (
            "people away 2099-03-01..2099-03-12",
            "  away:\n    - 2099-03-01..2099-03-12\n",
        ),
        (
            "people away 2099-01-05,2099-05-14 ana",
            "  away:\n    - 2099-01-05\n    - 2099-03-01..2099-03-12\n    - 2099-05-14\n",
        ),
        (
            "people away 2099-01-05 ana",
            "  away:\n    - 2099-01-05\n    - 2099-03-01..2099-03-12\n    - 2099-05-14\n",
        ),
        (
            "people away --back 2099-03-01..2099-03-12,2099-01-05",
            "  away:\n    - 2099-05-14\n",
        ),
        ("people away --back 2099-05-14", ""),
    ] {
        run(&repo, command).fine();
        assert_eq!(repo.read(PEOPLE), format!("{ANA}{more}"), "{command}");
    }
    for (command, why) in [
        ("people edit ana --days someday", "the days worked are from mon to sun"),
        ("people edit ana --hours 25", "no more than 24"),
        ("people away 2099-02-30", "2099-02-30 isn't a real date"),
        (
            "people away 2099-03-12..2099-03-01",
            "2099-03-12..2099-03-01 ends before it starts",
        ),
        ("people away", "which days?"),
        ("people away --back 2099-05-14", "ana isn't away 2099-05-14"),
        ("people away 2099-05-14 zoe", "no one called zoe"),
        ("people edit ana --back", "--back"),
    ] {
        let did = run(&repo, command).refused();
        assert!(did.err.contains(why), "{command}: {did:?}");
        assert_eq!(repo.read(PEOPLE), ANA, "{command}");
    }
}

/// What's over goes when more is added, but for the latest; and nothing goes by itself.
#[test]
fn days_that_are_over_go_when_more_are_added() {
    let start = format!(
        "{ANA}  away:\n    - 2020-03-01..2020-03-12  # skiing\n    - 2021-01-04\n    # the long one\n    - 2020-12-01..2021-02-01 # home\n    - 2099-01-05  # a wedding\nben:\n"
    );
    let repo = repo(&start);
    run(&repo, "people edit ana --name Ann").fine();
    assert_eq!(repo.read(PEOPLE), start.replace("name: Ana", "name: Ann"));
    run(&repo, "people away 2099-05-14").fine();
    let after = "  away:\n    # the long one\n    - 2020-12-01..2021-02-01 # home\n    - 2099-01-05  # a wedding\n    - 2099-05-14\nben:\n";
    assert_eq!(
        repo.read(PEOPLE),
        format!("{}{after}", ANA.replace("name: Ana", "name: Ann"))
    );
}

/// It says what's saved, not what was typed.
#[test]
fn days_that_are_over_already_are_said_to_be_left_out() {
    let repo = repo(&format!("{ANA}ben:\n"));
    let did = run(&repo, "people away 2020-12-23,2020-12-24").fine().out;
    assert!(did.contains("ana: away 2020-12-24\n"), "{did}");
    let why = "2020-12-23 is over and left out: of days that are over, only the latest are kept";
    assert!(did.contains(why), "{did}");
    assert!(repo.read(PEOPLE).contains("  away:\n    - 2020-12-24\n"));
    // Nothing of what was typed, and so nothing at all.
    let did = run(&repo, "people away 2020-11-02,2020-11-03").fine().out;
    assert!(
        did.contains("ana: no days added\n") && did.contains("2020-11-02, 2020-11-03 are over"),
        "{did}"
    );
    let did = run(&repo, "people away 2099-01-05").fine().out;
    assert!(did.contains("ana: away 2099-01-05\n") && !did.contains("over"), "{did}");
}

#[test]
fn a_mistake_in_someones_days_is_never_lost() {
    for (field, why) in [
        (
            "work: {days: [mon, someday]}",
            "'work' has a 'days' that must list the days",
        ),
        (
            "work: {hours_per_day: 0}",
            "'work' has a 'hours_per_day' that must be a number of hours above 0",
        ),
        (
            "work: {day: [mon]}",
            "'work' has an unknown field 'day'; did you mean days?",
        ),
        ("work: part-time", "'work' must be a mapping"),
        ("away: [2027-02-30, 2099-01-05]", "'away': 2027-02-30 isn't a real date"),
        ("away: 2099-01-05", "'away' must be a list of days"),
        ("away: [2099-01-05..2099-01-04]", "ends before it starts"),
        ("away:\n    - {from: 2099-01-05}", "'away' must be a list of days"),
    ] {
        let start = format!("{ANA}  {field}\n");
        let repo = repo(&start);
        repo.item("T00001", "title: A\nkind: task\nstatus: todo\nassignees: [ana]", "");
        let did = run(&repo, "check").refused();
        let said = format!("{}{}", did.out, did.err);
        assert!(
            said.contains(why) && said.contains("people.yml: ana: "),
            "{field}: {said}"
        );
        run(&repo, "list").fine();
        run(&repo, "standup --team").fine();
        run(&repo, "people edit ana --name Ann").fine();
        assert_eq!(repo.read(PEOPLE), start.replace("name: Ana", "name: Ann"));
        let command = if field.starts_with("work") {
            "people edit ana --hours 6"
        } else {
            "people away 2099-05-14"
        };
        let did = run(&repo, command).refused();
        assert!(did.err.contains("put that right first"), "{field}: {did:?}");
    }
}

#[test]
fn its_said_whose_days_make_something_late() {
    let repo = repo(&format!("{ANA}  away:\n    - 2020-01-01..2098-12-31\n"));
    repo.item(
        "T00001",
        "title: A\nkind: task\nstatus: todo\nassignees: [ana]\nestimate: {total: 1d}\ndue: 2098-01-01",
        "",
    );
    let said = run(&repo, "standup --team").fine().out;
    assert!(
        said.contains("at risk: likely done 2099-01-01, for the days ana doesn't work"),
        "{said}"
    );
    let said = run(&repo, "forecast T1").fine().out;
    assert!(
        said.contains("likely done 2099-01-01\n    after it's due, for the days ana doesn't work"),
        "{said}"
    );
    let said = run(&repo, "standup --team --format json").fine().out;
    let said: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert_eq!(said["due"][0]["late_for"], serde_json::json!(["ana"]));
    let said = run(&repo, "people").fine().out;
    assert!(said.contains("away 2020-01-01..2098-12-31"), "{said}");
}

/// How far a date moved is in the project's own hours, whatever days people work.
#[test]
fn a_forecast_counts_in_the_projects_days() {
    let repo = Repo::with_git();
    let task = |estimate: &str| {
        let front = format!("title: A\nkind: task\nstatus: todo\nassignees: [ana]\nestimate: {{total: {estimate}}}");
        repo.item("T00001", &front, "")
    };
    let all = "[mon, tue, wed, thu, fri, sat, sun]";
    repo.write(PEOPLE, &format!("{ANA}  work:\n    days: {all}\n"));
    task("7d");
    repo.commit("before");
    task("14d");
    let did = run(&repo, "forecast T1 --since HEAD --format json").fine();
    let said: serde_json::Value = serde_json::from_str(&did.out).unwrap();
    assert_eq!(said["before"]["moved_hours"], 40.0, "{said}");
}

#[test]
fn a_crowd_is_counted() {
    use hark_core::plan::schedule::whose_days;
    assert_eq!(whose_days(&["ana"]), "the days ana doesn't work");
    assert_eq!(whose_days(&["ana", "ben", "cy"]), "the days ana, ben and cy don't work");
    assert_eq!(
        whose_days(&["ana", "ben", "cy", "di", "ed"]),
        "the days 5 people don't work"
    );
}

/// A date is marked if it goes by work that nobody has, however far before it that is. One that doesn't isn't.
#[test]
fn a_date_that_depends_on_work_nobody_has_says_so() {
    let people = format!("{ANA}ben:\n  name: Ben\n");
    let of = |people: &str, tasks: &[(&str, &str, &str)]| {
        let plan = plan(people, tasks);
        let made = made(&plan);
        let marked = plan.items().filter(|i| made.on_untaken.contains(&i.row));
        marked.map(|i| i.id.to_string()).collect::<Vec<_>>().join(" ")
    };
    let tasks = [
        ("T00001", "1d", "assignees: [ana]"),
        ("T00002", "1d", ""),
        ("T00003", "1d", "assignees: [ben]\nrequires: [T00002]"),
        ("T00004", "1d", "assignees: [ben]\nrequires: [T00001]"),
    ];
    let linked: Vec<_> = tasks[..2].to_vec();
    assert_eq!(of(&people, &linked), "T00002");
    // With nobody else to take it, there's nothing to say.
    assert_eq!(of(ANA, &linked), "");
    assert_eq!(of(&format!("{ANA}ben:\n  left: 2020-01-01\n"), &linked), "");

    // Through what waits for it, and up to the milestone; and said wherever the date is.
    let repo = Repo::with_git();
    repo.write(PEOPLE, &people);
    let item = |id: &str, kind: &str, more: &str| {
        repo.item(id, &format!("title: {id}\nkind: {kind}\nstatus: todo\n{more}"), "");
    };
    let estimate = "estimate: {total: 1d}";
    item("T00010", "milestone", "labels: []");
    item("T00020", "milestone", "labels: []");
    item(
        "T00011",
        "task",
        &format!("parent: T00010\nassignees: [ana]\n{estimate}"),
    );
    item("T00012", "task", estimate);
    item(
        "T00021",
        "task",
        &format!("parent: T00020\nassignees: [ana]\n{estimate}"),
    );
    run(&repo, "require --on T12 T11").fine();
    let said = run(&repo, "forecast").fine().out;
    let line = |id: &str| said.lines().find(|l| l.starts_with(id)).unwrap().to_owned();
    assert!(line("T00010").ends_with('*') && !line("T00020").contains('*'), "{said}");
    assert!(said.contains("* depends on work that nobody has yet"), "{said}");
    let said = run(&repo, "forecast T11").fine().out;
    assert!(said.contains("*\n    * depends on work that nobody has yet"), "{said}");
    let json = |command: &str| -> serde_json::Value {
        serde_json::from_str(&run(&repo, &format!("{command} --format json")).fine().out).unwrap()
    };
    assert_eq!(json("forecast T11")["done"]["on_untaken"], true);
    assert_eq!(json("forecast T21")["done"]["on_untaken"], false);
    let report = json("report");
    let each: Vec<_> = report["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (&m["id"], &m["on_untaken"]))
        .collect();
    assert_eq!(
        serde_json::json!(each),
        serde_json::json!([["T00010", true], ["T00020", false]])
    );
    for (format, note) in [
        ("md", "\n\\* depends on work that nobody has yet\n"),
        ("html", "<br>* Depends on work"),
    ] {
        let said = run(&repo, &format!("report --format {format}")).fine().out;
        assert!(said.contains(note), "{said}");
    }
    // Given to someone, it's as firm as the rest.
    run(&repo, "assign ben T12").fine();
    let said = run(&repo, "forecast").fine().out;
    assert!(!said.contains('*'), "{said}");
    assert_eq!(json("report")["on_untaken"], false);
}
