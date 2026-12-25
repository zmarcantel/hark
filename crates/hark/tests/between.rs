//! `hark waiting --team`: what one team waits for from another, and the other way round.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{collections::HashMap, sync::Arc};

use common::Repo;
use hark_core::{
    config::Env,
    plan::{
        Plan,
        between::{Owed, between},
        schedule::last_days,
    },
};
use jiff::civil::{Date, date};

const WEDNESDAY: Date = date(2026, 12, 16);

fn item(repo: &Repo, id: &str, more: &str) {
    let links = more
        .lines()
        .find_map(|l| l.strip_prefix("requires: [")?.strip_suffix(']'))
        .map(|all| {
            let all: Vec<String> = all.split(", ").map(|i| format!("[{i}]({i}-x.md)")).collect();
            format!("\n## Links\n\n- Requires: {}\n", all.join(", "))
        });
    let front = format!("title: Item {id}\nkind: task\nstatus: todo\nestimate: {{total: 1d}}\n{more}");
    repo.item(id, front.trim_end(), &links.unwrap_or_default());
}

fn plan() -> Repo {
    let repo = Repo::new();
    repo.write(".plan/people.yml", "ana:\n  name: Ana\nben:\n  name: Ben\n");
    repo.write(
        ".plan/teams.yml",
        "ux:\n  members:\n    - ana\nux.web:\nads:\n  members:\n    - ben\n",
    );
    // ux waits for these.
    item(&repo, "T00001", "teams: [ads]\nimpact: L");
    item(&repo, "T00002", "teams: [ads]");
    item(&repo, "T00003", "teams: [ux.web]");
    item(&repo, "T00004", "");
    item(&repo, "T00005", "teams: [ux]\nrequires: [T00002]\ndue: 2026-12-17");
    item(
        &repo,
        "T00006",
        "teams: [ux]\nrequires: [T00001, T00002, T00004]\ndue: 2026-12-30",
    );
    item(
        &repo,
        "T00007",
        "teams: [ux]\nrequires: [T00003, T00005]\ndue: 2026-12-31",
    );
    // And this for ux.
    item(&repo, "T00008", "teams: [ads]\nrequires: [T00006]");
    repo
}

fn loaded(repo: &Repo) -> Plan {
    let mut plan = Plan::load(&repo.plan(), &Arc::new(Env::default()));
    plan.today = WEDNESDAY;
    plan
}

fn told(all: &[Owed<'_>]) -> Vec<String> {
    let day = |d: Option<Date>| d.map_or("-".to_owned(), |d| d.strftime("%d").to_string());
    let one = |o: &Owed<'_>| {
        let ids: Vec<&str> = o.needed_for.iter().map(|i| i.id.as_str()).collect();
        format!(
            "{} {} by {} likely {} for {}",
            o.item.id,
            o.teams.join(","),
            day(o.needed_by),
            day(o.likely),
            ids.join(",")
        )
    };
    all.iter().map(one).collect()
}

#[test]
fn both_ways_the_latest_first() {
    let repo = plan();
    let plan = loaded(&repo);
    let view = hark_core::change::ops::teams_shown(&plan, "ux").unwrap().unwrap();
    let both = between(&plan, &view, &|_| true);
    assert_eq!(
        told(&both.from_others),
        [
            // Nobody is in ux.web, so there's no saying.
            "T00003 ux.web by 30 likely - for T00007",
            // Needed today for what's due tomorrow, and done tomorrow.
            "T00002 ads by 16 likely 17 for T00005,T00006",
            "T00001 ads by 29 likely 16 for T00006",
            "T00004  by 29 likely 16 for T00006",
        ]
        .map(str::to_owned)
    );
    let late: Vec<bool> = both.from_others.iter().map(Owed::is_late).collect();
    assert_eq!(late, [true, true, false, false]);
    assert_eq!(told(&both.for_others).len(), 1);
    assert!(
        told(&both.for_others)[0].starts_with("T00006 ads by - "),
        "{:?}",
        told(&both.for_others)
    );
}

#[test]
fn the_last_day_is_counted_in_working_days_and_back_past_today() {
    let repo = Repo::new();
    item(&repo, "T00001", "due: 2026-12-21"); // a Monday, so what it needs by the Friday
    item(&repo, "T00002", "due: 2026-12-14"); // two working days ago
    item(&repo, "T00003", "requires: [T00001]\ndue: 2026-12-21");
    item(&repo, "T00004", "");
    let plan = loaded(&repo);
    let days: HashMap<String, String> = last_days(&plan)
        .into_iter()
        .map(|(row, day)| (plan.at(row).unwrap().id.to_string(), day.to_string()))
        .collect();
    assert_eq!(days["T00003"], "2026-12-18");
    assert_eq!(days["T00001"], "2026-12-17");
    assert_eq!(days["T00002"], "2026-12-11");
    assert!(!days.contains_key("T00004"));
}

#[test]
fn it_is_said_and_given_to_scripts() {
    let repo = plan();
    let said = repo.run(&["waiting", "--team", "ux"]).fine().out;
    for text in [
        "ux waits for (4)",
        "from ux.web",
        "from no team",
        "Waits for ux (1)",
        "for ads",
        "for T00006",
    ] {
        assert!(said.contains(text), "{text}: {said}");
    }
    assert!(!said.contains("From outside"), "{said}");
    repo.run(&["require", "T00006", "--event", "a truck comes"]).fine();
    let said = repo.run(&["waiting", "--team", "ux"]).fine().out;
    assert!(
        said.contains("From outside the plan") && said.contains("a truck comes"),
        "{said}"
    );
    let json: serde_json::Value =
        serde_json::from_str(&repo.run(&["waiting", "--team", "ads", "--format", "json"]).fine().out).unwrap();
    assert_eq!(json["from_others"][0]["id"], "T00006");
    assert_eq!(json["for_others"].as_array().unwrap().len(), 2);
    assert_eq!(json["outside"], serde_json::json!([]));
    // As it was, with no team.
    let plain = repo.run(&["waiting", "--format", "json"]).fine().out;
    assert!(plain.starts_with('['), "{plain}");
    let narrowed = repo
        .run(&["waiting", "--team", "ux", "--where", "id:T00005"])
        .fine()
        .out;
    assert!(
        narrowed.contains("ux waits for (1)") && narrowed.contains("Waits for ux (0)"),
        "{narrowed}"
    );
}
