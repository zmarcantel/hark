//! Who does what a team has, and when: `plan::pools`, as the schedule uses it.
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
    plan::schedule::{Schedule, build},
};
use jiff::civil::{Date, date};

const MONDAY: Date = date(2026, 12, 14);

/// Tasks, each an id, how many hours, and other frontmatter, in a plan with some teams.
fn plan(teams: &str, items: &[(&str, u32, &str)]) -> Plan {
    with_people("ana: {}\nben: {}\ncat: {}\ndan: {}\n", teams, items)
}

fn with_people(people: &str, teams: &str, items: &[(&str, u32, &str)]) -> Plan {
    let repo = Repo::new();
    repo.write(".plan/people.yml", people);
    if !teams.is_empty() {
        repo.write(".plan/teams.yml", teams);
    }
    for (id, hours, more) in items {
        let front = format!("title: {id}\nkind: task\nstatus: todo\nestimate: {{total: {hours}h}}\n{more}");
        repo.item(id, front.trim_end(), "");
    }
    let mut plan = Plan::load(&repo.plan(), &Arc::new(Env::default()));
    plan.today = MONDAY;
    plan
}

/// When each begins, in hours from now; and what has no place, with why.
fn starts(plan: &Plan) -> (BTreeMap<String, f64>, Vec<String>) {
    laid(plan, &build(plan, Workers::Assigned))
}

fn laid(plan: &Plan, made: &Schedule) -> (BTreeMap<String, f64>, Vec<String>) {
    let id = |row: &_| plan.at(*row).unwrap().id.to_string();
    let mut why: Vec<String> = made
        .undated
        .iter()
        .map(|(row, on)| format!("{}: {}", id(row), plan.with_no_day(plan.at(*on).unwrap())))
        .collect();
    why.sort();
    (made.bars.iter().map(|(row, bar)| (id(row), bar.start)).collect(), why)
}

fn want(starts: &[(&str, f64)]) -> BTreeMap<String, f64> {
    starts.iter().map(|(id, at)| ((*id).to_owned(), *at)).collect()
}

const NESTED: &str = "ux: {leads: [dan], members: [ana]}\nux.mobile: {members: [ben]}\nads: {members: [cat]}\n";

#[test]
fn a_teams_work_waits_for_the_team_though_others_are_free() {
    let plan = plan(
        NESTED,
        &[
            ("T00001", 8, "teams: [ux.mobile]"),
            ("T00002", 8, "teams: [ux.mobile]"),
            ("T00003", 8, "teams: [ads]"),
        ],
    );
    // Only ben does what ux.mobile has: neither ana, above, nor cat. dan leads, and is given nothing.
    let (at, _) = starts(&plan);
    assert_eq!(at, want(&[("T00001", 0.0), ("T00002", 8.0), ("T00003", 0.0)]));
    assert_eq!(build(&plan, Workers::Assigned).workers, Workers::Limit(3));
}

#[test]
fn a_level_up_comes_after_their_own() {
    let plan = plan(
        "ux: {}\nux.mobile: {members: [ben]}\n",
        &[
            ("T00001", 8, "teams: [ux]"),
            ("T00002", 8, "teams: [ux.mobile]"),
            ("T00003", 8, "assignees: [ben]"),
        ],
    );
    let (at, _) = starts(&plan);
    assert_eq!(at, want(&[("T00001", 16.0), ("T00002", 0.0), ("T00003", 8.0)]));
}

#[test]
fn a_due_date_brings_work_from_above_forward_when_it_would_be_late() {
    let with = |due: &str| {
        let above = format!("teams: [ux]\ndue: {due}");
        let own = "teams: [ux.mobile]";
        let items = [("T00001", 8, own), ("T00002", 8, own), ("T00003", 8, above.as_str())];
        starts(&plan("ux: {}\nux.mobile: {members: [ben]}\n", &items)).0["T00003"]
    };
    assert_eq!(with("2026-12-14"), 0.0);
    assert_eq!(with("2026-12-15"), 8.0);
    assert_eq!(with("2026-12-16"), 16.0);
    assert_eq!(with("2027-06-01"), 16.0);
}

#[test]
fn a_date_further_on_counts_for_what_it_waits_for() {
    let plan = plan(
        "ux: {}\nux.mobile: {members: [ben]}\nads: {members: [cat]}\n",
        &[
            ("T00001", 8, "teams: [ux.mobile]"),
            ("T00002", 8, "teams: [ux]"),
            ("T00003", 8, "teams: [ads]\nrequires: [T00002]\ndue: 2026-12-15"),
        ],
    );
    assert_eq!(
        starts(&plan).0,
        want(&[("T00001", 8.0), ("T00002", 0.0), ("T00003", 8.0)])
    );
}

#[test]
fn their_own_goes_first_when_its_more_pressing() {
    let plan = plan(
        "ux: {}\nux.mobile: {members: [ben]}\n",
        &[
            ("T00001", 8, "teams: [ux]\ndue: 2026-12-15"),
            ("T00002", 16, "teams: [ux.mobile]\ndue: 2026-12-15"),
        ],
    );
    assert_eq!(starts(&plan).0, want(&[("T00001", 16.0), ("T00002", 0.0)]));
}

#[test]
fn of_what_is_overdue_already_the_longest_overdue_goes_first() {
    let of = |own: &str, above: &str| {
        let plan = plan(
            "ux: {}\nux.mobile: {members: [ben]}\n",
            &[
                ("T00001", 8, &format!("teams: [ux]\ndue: {above}")),
                ("T00002", 8, &format!("teams: [ux.mobile]\ndue: {own}")),
            ],
        );
        starts(&plan).0
    };
    assert_eq!(
        of("2026-12-11", "2026-12-04"),
        want(&[("T00001", 0.0), ("T00002", 8.0)])
    );
    assert_eq!(
        of("2026-12-04", "2026-12-11"),
        want(&[("T00001", 8.0), ("T00002", 0.0)])
    );
    // Neither more than the other, so their own.
    assert_eq!(
        of("2026-12-11", "2026-12-11"),
        want(&[("T00001", 8.0), ("T00002", 0.0)])
    );
}

#[test]
fn with_nobody_to_do_it_there_is_no_date_nor_for_what_follows() {
    let plan = plan(
        "ux: {leads: [ana], members: [ben]}\nux.web: {leads: [dan]}\n",
        &[
            ("T00001", 8, "teams: [ux.web]\ndue: 2027-01-08"),
            ("T00002", 8, "requires: [T00001]\nassignees: [ben]"),
            ("T00003", 8, "teams: [ux]"),
        ],
    );
    let (at, why) = starts(&plan);
    assert_eq!(at, want(&[("T00003", 0.0)]));
    let because = "nobody in ux.web to do T00001";
    assert_eq!(why, [format!("T00001: {because}"), format!("T00002: {because}")]);
    let made = build(&plan, Workers::Assigned);
    assert!(made.at_risk.contains(&plan.get("T00001").unwrap().row));
    // More people than the plan has don't make any for the team, but as many as the work allows are in every one.
    assert_eq!(laid(&plan, &build(&plan, Workers::Limit(9))).0, at);
    assert_eq!(laid(&plan, &build(&plan, Workers::All)).0.len(), 3);
}

#[test]
fn when_all_of_a_team_leave_what_they_cant_finish_has_no_date() {
    let plan = with_people(
        "ana: {left: 2026-12-15}\nben: {}\n",
        "ux: {members: [ana]}\nads: {members: [ben]}\n",
        &[
            ("T00001", 40, "teams: [ux]"),
            ("T00002", 8, "teams: [ux]"),
            ("T00003", 40, "assignees: [ana]"),
            ("T00004", 40, "teams: [ux, ads]"),
        ],
    );
    let (at, why) = starts(&plan);
    assert_eq!(at, want(&[("T00002", 0.0), ("T00004", 0.0)]));
    assert_eq!(
        why,
        ["T00001: nobody in ux to do T00001", "T00003: nobody in ux to do T00003"]
    );
}

#[test]
fn work_of_two_teams_is_done_once_by_whoever_is_free_first() {
    let plan = plan(
        "ux: {members: [ana]}\nads: {members: [cat]}\n",
        &[
            ("T00001", 16, "assignees: [ana]"),
            ("T00002", 8, "teams: [ux, ads]"),
            ("T00003", 8, "teams: [ads]"),
        ],
    );
    assert_eq!(
        starts(&plan).0,
        want(&[("T00001", 0.0), ("T00002", 0.0), ("T00003", 8.0)])
    );
}

#[test]
fn work_with_no_team_goes_to_whoever_is_free() {
    let plan = plan(
        NESTED,
        &[
            ("T00001", 8, ""),
            ("T00002", 8, ""),
            ("T00003", 8, ""),
            ("T00004", 8, ""),
        ],
    );
    // ana, ben and cat are free, having nothing: dan, who leads, isn't counted.
    let mut all: Vec<f64> = starts(&plan).0.into_values().collect();
    all.sort_by(f64::total_cmp);
    assert_eq!(all, [0.0, 0.0, 0.0, 8.0]);
}

/// Of plans made at random: nobody does what isn't theirs to do, or two things at once, and all is done or said not
/// to be.
#[test]
fn nothing_goes_to_another_team() {
    let mut seed = 7_u64;
    let mut pick = |n: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let names = ["ux", "ux.mobile", "ux.mobile.ios", "ux.web", "ads"];
    let people = "ana: {}\nben: {left: 2026-12-18}\ncat: {work: {days: [mon, wed]}}\ndan: {work: {days: [tue, thu]}}\n";
    // Those of each team and below it.
    let teams = "ux: {members: [ana]}\nux.mobile: {members: [ben]}\nux.mobile.ios: {members: [cat]}\nux.web: {}\nads: {members: [dan]}\n";
    let sizes = [3, 2, 1, 0, 1];
    for _ in 0..60 {
        let made: Vec<(String, u32, String, usize)> = (1..=12)
            .map(|n| {
                let team = usize::try_from(pick(5)).unwrap();
                let mut more = format!("teams: [{}]", names[team]);
                let mut needs = Vec::new();
                if n > 1 && pick(3) == 0 {
                    needs.push(format!("T{:05X}", 1 + pick(n - 1)));
                }
                match pick(12) {
                    0 => needs.push(format!("event: {{what: a part, expected: 2026-12-{}}}", 12 + pick(10))),
                    1 => needs.push(format!("hold: {{why: budget, until: 2026-12-{}}}", 12 + pick(10))),
                    2 => needs.push("hold: {why: budget}".to_owned()),
                    _ => {}
                }
                if !needs.is_empty() {
                    more += &format!("\nrequires: [{}]", needs.join(", "));
                }
                if pick(3) == 0 {
                    more += &format!("\ndue: 2026-12-{}", 14 + pick(10));
                }
                (format!("T{n:05X}"), 2 + u32::try_from(pick(20)).unwrap(), more, team)
            })
            .collect();
        let items: Vec<(&str, u32, &str)> = made
            .iter()
            .map(|(id, h, more, _)| (id.as_str(), *h, more.as_str()))
            .collect();
        let plan = with_people(people, teams, &items);
        let out = build(&plan, Workers::Assigned);
        assert_eq!(out.bars.len() + out.undated.len(), 12);
        for (at, name) in names.iter().enumerate() {
            let bars: Vec<(f64, f64)> = made
                .iter()
                .filter(|(.., team)| names[*team] == *name || names[*team].starts_with(&format!("{name}.")))
                .filter_map(|(id, ..)| out.bars.get(&plan.get(id).unwrap().row))
                .map(|b| (b.start, b.end))
                .collect();
            for (start, _) in &bars {
                let at_once = bars.iter().filter(|(s, e)| s <= start && *start < *e - 1e-9).count();
                assert!(at_once <= sizes[at], "{name}: {at_once} at {start} of {made:?}");
            }
        }
    }
}

#[test]
fn the_same_plan_is_laid_out_the_same_each_time() {
    // Shares of a third add up to a little more or less by the order they're added in, which is enough to give
    // something to someone else, of those with as much to do.
    let of_teams = [
        "teams: [org.a]",
        "teams: [org.b]",
        "teams: [org]",
        "teams: [org.a, org.b]",
    ];
    let of_people = [
        "assignees: [ana, ben, cat]",
        "assignees: [ben, cat, dan]",
        "assignees: [ana, ben, dan]",
        "",
    ];
    let teams = "org: {}\norg.a: {members: [ana, ben, cat]}\norg.b: {members: [dan, eve, fay]}\n";
    let people = "ana: {}\nben: {}\ncat: {}\ndan: {}\neve: {}\nfay: {}\n";
    let ids: Vec<String> = (1..=60).map(|n| format!("T{n:05X}")).collect();
    let mut seed = 7_u32;
    let mut random = |below: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) % below
    };
    for (teams, whose) in [(teams, of_teams), ("", of_people)].repeat(15) {
        let made: Vec<(u32, String)> = (0..60_u32)
            .map(|n| {
                let whose = whose[random(4) as usize];
                let after = match random(3) {
                    0 if n > 0 => format!("\nrequires: [{}]", ids[random(n) as usize]),
                    _ => String::new(),
                };
                (1 + random(7), format!("{whose}{after}"))
            })
            .collect();
        let items = ids
            .iter()
            .zip(&made)
            .map(|(id, (hours, more))| (id.as_str(), *hours, more.trim()));
        let plan = with_people(people, teams, &items.collect::<Vec<_>>());
        let first = starts(&plan);
        assert_eq!(first.0.len(), 60);
        for _ in 0..8 {
            assert_eq!(starts(&plan), first, "with teams: {}", !teams.is_empty());
        }
    }
}

/// By hand, from Monday the 14th: two days are 16 hours, which cal has done on Tuesday, and bea, who works two hours each
/// Monday, on the eighth of them, the 1st of February.
#[test]
fn what_nobody_has_goes_to_whoever_is_done_first() {
    let people = "bea: {work: {days: [mon], hours_per_day: 2}}\ncal: {}\n";
    let teams = "app: {members: [bea, cal]}\n";
    let likely = |items: &[(&str, u32, &str)]| -> Vec<String> {
        let plan = with_people(people, teams, items);
        let made = build(&plan, Workers::Assigned);
        let row = |id: &str| plan.items().find(|i| i.id.to_string() == id).unwrap().row;
        items
            .iter()
            .map(|(id, ..)| made.likely(row(id)).unwrap().to_string())
            .collect()
    };
    for whose in ["", "teams: [app]"] {
        assert_eq!(likely(&[("T00001", 16, whose)]), ["2026-12-15"], "{whose}");
    }
    assert_eq!(likely(&[("T00001", 16, "assignees: [bea]")]), ["2027-02-01"]);
}
