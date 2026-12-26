//! What the plan's history says: `since`, `standup`, what's stale, and what's next for whom.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;
#[path = "common/screen.rs"]
#[allow(dead_code)] // each test needs some of it
mod screen;

use std::process::Command;

use common::{Did, Repo};
use serde_json::{Value, json};

const PEOPLE: &str = "ana:\n  name: Ana\n  emails: [Ana@Example.com]\nben:\n  name: Ben\n  emails: [ben@example.com]\n";

/// The date this many days ago, as `date` has it.
fn ago(days: u32) -> String {
    let date = |args: &[&str]| {
        Command::new("date")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
    };
    let said = date(&[&format!("-v-{days}d"), "+%Y-%m-%d"])
        .or_else(|| date(&["-d", &format!("{days} days ago"), "+%Y-%m-%d"]));
    String::from_utf8(said.unwrap().stdout).unwrap().trim().to_owned()
}

/// Commit everything, as someone, some days ago at noon.
fn commit(repo: &Repo, who: &str, days: u32, message: &str) {
    repo.git(&["add", "-A"]);
    let at = format!("{}T12:00:00", ago(days));
    let mut commit = repo.command("git");
    commit.args([
        "commit",
        "-q",
        "--allow-empty",
        "--no-verify",
        "-m",
        message,
        "--author",
        &format!("{who} <{who}@example.com>"),
    ]);
    assert!(
        commit
            .env("GIT_COMMITTER_DATE", &at)
            .env("GIT_AUTHOR_DATE", &at)
            .status()
            .unwrap()
            .success()
    );
}

fn json(repo: &Repo, args: &[&str]) -> Value {
    let did = repo.run(&[args, &["--format", "json"]].concat()).fine();
    serde_json::from_str(&did.out).unwrap()
}

fn ids(list: &Value) -> Vec<&str> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect()
}

fn item(repo: &Repo, n: u32, front: &str) {
    repo.item(&format!("T{n:05X}"), front, "");
}

/// A plan as it was at v1, and one of everything that can happen to an item since.
fn changed() -> Repo {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", PEOPLE);
    item(&repo, 1, "title: Release\nkind: milestone\nstatus: todo");
    item(
        &repo,
        2,
        "title: Two\nkind: task\nstatus: in-progress\nparent: T00001\nassignees: [ben]",
    );
    item(&repo, 3, "title: Three\nkind: task\nstatus: todo\nparent: T00001");
    item(&repo, 4, "title: Four\nkind: task\nstatus: todo\nestimate: {total: 3d}");
    item(&repo, 5, "title: Five\nkind: task\nstatus: done");
    item(&repo, 6, "title: Six\nkind: task\nstatus: todo");
    item(&repo, 7, "title: Seven\nkind: task\nstatus: todo");
    item(&repo, 8, "title: Eight\nkind: task\nstatus: todo");
    item(&repo, 9, "title: Nine\nkind: task\nstatus: todo");
    item(&repo, 10, "title: Ten\nkind: milestone\nstatus: todo");
    commit(&repo, "ana", 30, "Plan");
    repo.git(&["tag", "v1"]);
    item(
        &repo,
        2,
        "title: Two\nkind: task\nstatus: done\nparent: T00001\nassignees: [ben]",
    );
    commit(&repo, "ana", 9, "Do it\n\nCompletes: T00002");
    item(
        &repo,
        3,
        "title: Three\nkind: task\nstatus: in-progress\nparent: T00001",
    );
    item(&repo, 4, "title: Four\nkind: task\nstatus: todo\nestimate: {total: 5d}");
    item(&repo, 5, "title: Five\nkind: task\nstatus: todo");
    item(&repo, 6, "title: Sixth\nkind: task\nstatus: todo");
    item(&repo, 7, "title: Seven\nkind: task\nstatus: dropped");
    item(&repo, 8, "title: Eight\nkind: task\nstatus: todo\nlabels: [x]"); // which says nothing about its progress
    std::fs::remove_file(repo.path(".plan/tasks/000/T00009-x.md")).unwrap();
    item(&repo, 10, "title: Ten\nkind: milestone\nstatus: done");
    item(&repo, 11, "title: Eleven\nkind: task\nstatus: todo\nparent: T00003");
    item(&repo, 12, "title: Twelve\nkind: task\nstatus: done");
    commit(&repo, "ben", 5, "Tidy the plan");
    repo.write("code.txt", "x");
    commit(&repo, "ben", 4, "Fix a typo");
    repo.write("code.txt", "y");
    commit(&repo, "zed", 3, "Work on T00008");
    repo.git(&["tag", "v2"]);
    repo.git(&["tag", "nightly"]);
    repo
}

#[test]
fn since_says_what_became_of_each_item() {
    let repo = changed();
    let report = json(&repo, &["since", "v1"]);
    let of = |id: &str| {
        report["changes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .cloned()
            .unwrap_or(Value::Null)
    };
    for (id, change, detail, credits) in [
        ("T00002", "finished", "in-progress → done", json!(["ben", "ana"])),
        ("T0000A", "finished", "todo → done", json!(["ben"])),
        ("T0000C", "finished", "new → done", json!(["ben"])),
        ("T00007", "dropped", "todo → dropped", json!(["ben"])),
        ("T00003", "started", "todo → in-progress", json!(["ben"])),
        ("T00005", "reopened", "done → todo", json!(["ben"])),
        ("T0000B", "added", "todo", json!(["ben"])),
        ("T00004", "re-estimated", "3d → 5d", json!(["ben"])),
        ("T00006", "retitled", "Six → Sixth", json!(["ben"])),
        ("T00009", "removed", "", json!(["ben"])),
        ("T00008", "worked on", "", json!(["ben"])),
        ("T00001", "", "", Value::Null),
    ] {
        let it = of(id);
        if change.is_empty() {
            assert_eq!(it, Value::Null, "nothing happened to {id} itself");
            continue;
        }
        let mut by: Vec<&str> = it["credits"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let mut want: Vec<&str> = credits.as_array().unwrap().iter().filter_map(Value::as_str).collect();
        by.sort_unstable();
        want.sort_unstable();
        assert_eq!(
            (it["change"].as_str().unwrap().replace(['_', '-'], " "), by),
            (change.replace('-', " "), want),
            "{id}: {it}"
        );
        assert_eq!(it["detail"], detail, "{id}");
    }
    let eleven = of("T0000B");
    assert_eq!(
        (&eleven["parent"], &eleven["milestone"], &eleven["milestone_title"]),
        (&json!("T00003"), &json!("T00001"), &json!("Release"))
    );
    assert_eq!(report["commits"].as_object().unwrap().len(), 4);
    assert_eq!(
        report["other"].as_array().unwrap().len(),
        1,
        "only the typo touches no item"
    );
}

#[test]
fn since_counts_then_names_milestones_then_lists() {
    let repo = changed();
    let all = repo.run(&["since", "v1"]).fine().out;
    let first = all.lines().next().unwrap();
    assert!(
        first.starts_with("From v1 (") && first.contains(") to HEAD (") && first.ends_with("): 4 commits, 11 items"),
        "{all}"
    );
    for said in [
        "3 finished",
        "1 dropped",
        "1 removed",
        "Milestones finished (1)\n",
        "Other commits (1)\n",
    ] {
        assert!(all.contains(said), "{said}: {all}");
    }
    assert!(
        all.contains("Fix a typo  @ben") && all.contains("3d → 5d") && all.contains("T00002  Two  by @"),
        "{all}"
    );
    let summary = repo.run(&["since", "v1", "--summary"]).fine().out;
    assert!(
        all.starts_with(summary.trim_end()) && summary.contains("Ten") && !summary.contains("Two"),
        "{summary}"
    );
    // Cut short, what's hidden is counted, and no heading is left with nothing under it.
    let lines = |n: &str| repo.run(&["since", "v1", "-n", n]).fine().out;
    let (three, four) = (lines("3"), lines("4"));
    let hidden = |text: &str| -> usize {
        text.split("\nand ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    let rows = |text: &str| {
        text.lines()
            .filter(|l| l.starts_with("  ") && l.contains("  ["))
            .count()
    };
    assert_eq!(rows(&three) + hidden(&three), rows(&all) + 1, "{three}");
    assert_eq!(rows(&four) + hidden(&four), rows(&all) + 1, "{four}");
    assert!(
        !three.contains("more: hark since --all, -n N for more, or --summary for less\n\n"),
        "{three}"
    );
    assert!(!all.contains("more: "), "{all}");
}

#[test]
fn since_starts_from_a_tag_a_date_a_time_or_a_release() {
    let repo = changed();
    let rev = |name: &str| {
        String::from_utf8(repo.command("git").args(["rev-parse", name]).output().unwrap().stdout)
            .unwrap()
            .trim()
            .to_owned()
    };
    let start = |args: &[&str]| json(&repo, &[&["since"], args].concat())["start_rev"].clone();
    let (v1, v2) = (json!(rev("v1^{commit}")), json!(rev("v2^{commit}")));
    for (args, want) in [
        (&["v1"][..], v1.clone()),
        (&["last-release", "--tags", "v1*"], v1.clone()),
        (&["last-release", "--tags", "v*"], v2.clone()),
        (&["previous-release", "--tags", "v*"], v1.clone()),
        (&["2w"], v1.clone()),
        (&["14d"], v1.clone()),
        (&["336h"], v1.clone()),
        (&["7d"], json!(rev("HEAD~3"))),
        (&[&ago(9)], v1.clone()),
        (&[&ago(8)], json!(rev("HEAD~3"))),
        // Before there was anything, all of it is new.
        (&["99w"], Value::Null),
        (&["2001-01-01"], Value::Null),
    ] {
        assert_eq!(start(args), want, "{args:?}");
    }
    let everything = json(&repo, &["since", "99w"]);
    assert_eq!(
        (
            everything["commits"].as_object().unwrap().len(),
            everything["changes"].as_array().unwrap().len()
        ),
        (5, 11)
    );
    // And ends where it's asked to.
    let between = json(&repo, &["since", "v1", "--until", "HEAD~3"]);
    assert_eq!(
        (&between["end_rev"], ids(&between["changes"])),
        (&json!(rev("HEAD~3")), vec!["T00002"])
    );
    // Which tags are releases can be the plan's to say.
    repo.write(".plan/config.yml", "releases: v1*\n");
    assert_eq!(start(&["last-release"]), v1);
    for (args, said) in [
        (&["since", "previous-release", "--tags", "v1*"][..], "v1"),
        (&["since", "last-release", "--tags", "w*"], "w*"),
        (&["since", "nowhere"], "nowhere"),
        (&["since", "2027-02-30"], "2027-02-30"),
        (&["since", "v1", "--until", "nowhere"], "nowhere"),
        (&["since", "v1", "--until", "2001-01-01"], "2001-01-01"),
    ] {
        let did = repo.run(args);
        assert!(
            did.code == 1 && did.out.is_empty() && did.err.contains(said),
            "{args:?}: {did:?}"
        );
    }
}

/// The newest commit before a date may be on a branch that was only merged later.
#[test]
fn since_a_date_starts_on_this_branch() {
    let repo = changed();
    repo.git(&["switch", "-q", "-c", "side", "v1"]);
    commit(&repo, "ben", 8, "Elsewhere");
    repo.git(&["switch", "-q", "-"]);
    repo.git(&["merge", "-q", "--no-edit", "side"]);
    let start = json(&repo, &["since", &ago(7)])["start_rev"].clone();
    let told = repo.git(&["log", "-1", "--format=%s", start.as_str().unwrap()]).out;
    assert_eq!(told.trim(), "Do it");
}

/// Only archiving an item, or changing a link in it, isn't work on it.
#[test]
fn archiving_isnt_a_change() {
    let repo = changed();
    repo.run(&["archive", "TC"]).fine();
    repo.git(&["add", "-A"]);
    repo.commit("Archive");
    let report = json(&repo, &["since", "v2"]);
    assert_eq!(report["changes"], json!([]), "{report}");
}

#[test]
fn since_for_someone_keeps_to_them() {
    let repo = changed();
    let anas = json(&repo, &["since", "v1", "--for", "ana"]);
    assert_eq!(
        (ids(&anas["changes"]), anas["other"].as_array().unwrap().len()),
        (vec![], 0)
    );
    let bens = json(&repo, &["since", "v1", "--for", "@Ben"]);
    assert_eq!(
        (ids(&bens["changes"]), bens["other"].as_array().unwrap().len()),
        (vec!["T00002"], 1)
    );
    assert!(
        repo.run(&["since", "v1", "--for", "cat"])
            .refused()
            .err
            .contains("no one called cat")
    );
}

#[test]
fn since_sees_a_due_date_move() {
    let repo = Repo::with_git();
    item(&repo, 1, "title: One\nkind: task\nstatus: todo\ndue: 2027-01-01");
    item(&repo, 2, "title: Two\nkind: task\nstatus: todo");
    commit(&repo, "ana", 3, "Plan");
    item(&repo, 1, "title: One\nkind: task\nstatus: todo\ndue: 2027-02-01");
    item(&repo, 2, "title: Two\nkind: task\nstatus: todo\ndue: 2027-03-01");
    commit(&repo, "ana", 2, "Later");
    let report = json(&repo, &["since", "HEAD~1"]);
    let said: Vec<(&str, &str)> = report["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["change"].as_str().unwrap(), c["detail"].as_str().unwrap()))
        .collect();
    assert_eq!(
        said,
        [
            ("due-changed", "2027-01-01 → 2027-02-01"),
            ("due-changed", "none → 2027-03-01")
        ]
    );
    assert!(repo.run(&["since", "HEAD~1"]).fine().out.contains("2 due changed"));
}

/// What a branch did is told from where it left the other, whatever the other did since.
#[test]
fn since_another_branch_starts_where_they_parted() {
    let repo = Repo::with_git();
    for n in 1..=4 {
        item(&repo, n, &format!("title: N{n}\nkind: task\nstatus: todo"));
    }
    commit(&repo, "ana", 9, "Plan");
    repo.git(&["switch", "-q", "-c", "work"]);
    item(&repo, 1, "title: N1\nkind: task\nstatus: done");
    item(&repo, 3, "title: N3\nkind: task\nstatus: done");
    commit(&repo, "ben", 5, "Mine");
    repo.git(&["switch", "-q", "main"]);
    item(&repo, 2, "title: N2\nkind: task\nstatus: done");
    item(&repo, 3, "title: N3\nkind: task\nstatus: done"); // as on the branch, picked over
    item(&repo, 5, "title: N5\nkind: task\nstatus: todo");
    commit(&repo, "ana", 4, "Theirs");
    let report = json(&repo, &["since", "main", "--until", "work"]);
    assert_eq!(ids(&report["changes"]), ["T00001"], "{report}");
    let base = repo.git(&["merge-base", "main", "work"]).out;
    assert_eq!(report["parted_at"].as_str(), Some(base.trim()));
    let text = repo.run(&["since", "main", "--until", "work"]).fine().out;
    assert!(
        text.starts_with(&format!(
            "From main ({}, where work left it at {})",
            repo.git(&["rev-parse", "--short=7", "main"]).out.trim(),
            base.get(..7).unwrap()
        )),
        "{text}"
    );
    // From a point on the way, as before.
    assert!(json(&repo, &["since", "HEAD~1"])["parted_at"].is_null());
}

/// 1 is held up, 2 is under way and quiet, 3 is under way and busy, 4 is asked about a merged branch.
fn busy() -> Repo {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", PEOPLE);
    let links = "\n## Links\n\n- Requires: [T00007: Which?](T00007-x.md)\n";
    let long = ago(40);
    repo.item(
        "T00001",
        "title: Held\nkind: task\nstatus: todo\nrequires: [T00007]\nassignees: [ana]",
        links,
    );
    item(
        &repo,
        2,
        &format!("title: Quiet\nkind: task\nstatus: in-progress\nstarted: {long}\nassignees: [ana]"),
    );
    item(
        &repo,
        3,
        &format!("title: Busy\nkind: task\nstatus: in-progress\nstarted: {long}\nowner: ben"),
    );
    item(&repo, 4, "title: Landed\nkind: task\nstatus: todo\nassignees: [ben]");
    item(&repo, 5, "title: Bens\nkind: task\nstatus: todo\nassignees: [ben]");
    item(&repo, 6, "title: Anyones\nkind: task\nstatus: todo");
    item(&repo, 7, "title: Which?\nkind: decision\nstatus: todo\nowner: ana");
    repo.item(
        "T00008",
        "title: Waits\nkind: task\nstatus: todo\nrequires: [T00007]",
        links,
    );
    item(&repo, 9, "title: Goal\nkind: milestone\nstatus: in-progress");
    commit(&repo, "ana", 40, "Plan");
    repo.git(&["checkout", "-q", "-b", "T00004-landed"]);
    commit(&repo, "ben", 20, "Land it\n\nRefs: T00004");
    repo.git(&["checkout", "-q", "main"]);
    let at = format!("{}T12:00:00", ago(19));
    let mut merge = repo.command("git");
    merge
        .args(["merge", "-q", "--no-ff", "-m", "Merge", "T00004-landed"])
        .env("GIT_COMMITTER_DATE", &at)
        .env("GIT_AUTHOR_DATE", &at);
    assert!(merge.status().unwrap().success());
    commit(&repo, "ben", 6, "On T00003");
    repo
}

#[test]
fn a_standup_has_a_section_for_each_thing_to_talk_about() {
    let repo = busy();
    let team = json(&repo, &["standup", "--team"]);
    let section = |name: &str| ids(&team[name]).join(" ");
    assert_eq!(
        section("in_progress"),
        "T00002 T00003",
        "a milestone isn't worked on itself"
    );
    let stale: Vec<bool> = team["in_progress"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["stale"] == true)
        .collect();
    assert_eq!(stale, [true, false]);
    assert_eq!(
        (section("merged_not_done"), &team["merged_not_done"][0]["branch"]),
        ("T00004".into(), &json!("T00004-landed"))
    );
    assert_eq!(
        (section("blocked"), &team["blocked"][0]["waiting_on"]),
        ("T00001 T00008".into(), &json!(["T00007"])),
        "8 is nobody's, so it's after what's someone's"
    );
    assert_eq!(
        (section("decisions"), &team["decisions"][0]["holds_up"]),
        ("T00007".into(), &json!(2))
    );
    assert_eq!(section("up_next"), "T00004 T00005 T00006");
    assert_eq!(team["for"], Value::Null);

    let anas = json(&repo, &["standup", "--for", "ana"]);
    let section = |name: &str| ids(&anas[name]).join(" ");
    let all = ["in_progress", "merged_not_done", "blocked", "decisions", "up_next"].map(section);
    assert_eq!(
        all,
        ["T00002", "", "T00001", "T00007", "T00006"],
        "with what nobody has taken, and not what's Ben's"
    );
    let bens = json(&repo, &["standup", "--for", "ben"]);
    assert_eq!(ids(&bens["up_next"]), ["T00004", "T00005", "T00006"]);

    let text = repo.run(&["standup", "--for", "ben", "--since", "7d"]).fine().out;
    for said in [
        "Standup for ben (Ben)",
        ", since 7 days ago",
        "worked on    T00003  Busy  @ben",
        "T00004-landed merged",
        "Up next",
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
    let text = repo.run(&["standup", "--for", "ana", "--since", "7d"]).fine().out;
    assert!(
        text.contains("stale") && text.contains("Changed\n    nothing") && text.contains("holds up 2"),
        "{text}"
    );
}

/// The plan on main hears of work on a branch only once it's merged, and whoever asks shouldn't be told to start it.
#[test]
fn a_standup_tells_of_work_on_branches() {
    let repo = busy();
    repo.git(&["checkout", "-q", "-b", "T00006-anyones"]);
    commit(&repo, "ben", 1, "Begin\n\nStarts: T00006");
    repo.git(&["checkout", "-q", "main"]);
    // One that a branch only mentions isn't under way.
    repo.git(&["checkout", "-q", "-b", "other"]);
    commit(&repo, "ben", 1, "Look\n\nRefs: T00005");
    repo.git(&["checkout", "-q", "main"]);
    let team = json(&repo, &["standup", "--team"]);
    assert_eq!(ids(&team["in_progress"]), ["T00002", "T00003", "T00006"]);
    assert_eq!(team["in_progress"][2]["branches"], json!(["T00006-anyones"]));
    assert_eq!(ids(&team["up_next"]), ["T00004", "T00005"]);
    // It's nobody's, so it's in each person's: someone started it.
    let anas = json(&repo, &["standup", "--for", "ana"]);
    assert_eq!(ids(&anas["in_progress"]), ["T00002", "T00006"]);
    let text = repo.run(&["standup", "--for", "ana"]).fine().out;
    assert!(text.contains("Anyones  started on T00006-anyones"), "{text}");
    // What's next says the same of it.
    let next = json(&repo, &["next"]);
    assert_eq!(ids(&next["ready"]), ["T00004", "T00005"]);
    assert_eq!(ids(&next["in_progress"]), ["T00002", "T00003", "T00006"]);
    assert_eq!(next["in_progress"][2]["started_on"], json!(["T00006-anyones"]));
    let text = repo.run(&["next"]).fine().out;
    assert!(
        text.contains("Anyones  started on T00006-anyones") && !text.contains("Anyones  ready"),
        "{text}"
    );
    let mut s = screen::Screen::of(&repo.path(".plan"));
    s.press("2").sees("Anyones  branch").misses("Anyones  ready");
    // Which one is on its own page.
    s.press(":").say("T6").press("enter").sees("T00006-anyones");
}

/// A decision that nobody has is owed by whoever could settle it, and told of by who did.
#[test]
fn a_standup_has_the_decisions_that_nobody_owns() {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", PEOPLE);
    item(&repo, 1, "title: Bens\nkind: decision\nstatus: todo\nowner: ben");
    item(&repo, 2, "title: Anas\nkind: decision\nstatus: todo\nowner: ana");
    for n in 3..=9 {
        item(&repo, n, "title: Free\nkind: decision\nstatus: todo");
    }
    repo.item(
        "T00010",
        "title: Waits\nkind: task\nstatus: todo\nrequires: [T00009]",
        "\n## Links\n\n- Requires: [T00009](T00009-x.md)\n",
    );
    commit(&repo, "ana", 9, "Plan");
    let anas = json(&repo, &["standup", "--for", "ana"]);
    let owed = "T00002 T00009 T00003 T00004 T00005 T00006 T00007 T00008";
    assert_eq!(ids(&anas["decisions"]).join(" "), owed, "hers, then what holds up most");
    let text = repo.run(&["standup", "--for", "ana"]).fine().out;
    assert!(
        text.contains("T00009  Free  decision  no owner  holds up 1 item") && text.contains("and 2 more"),
        "{text}"
    );
    assert_eq!(text.matches("no owner").count(), 5, "{text}");
    let text = repo.run(&["standup", "--for", "ana", "--all"]).fine().out;
    assert_eq!(text.matches("no owner").count(), 7, "{text}");

    repo.run(&["status", "done", "T3", "--answer", "T3=Yes"]).fine();
    commit(&repo, "ana", 1, "Settle it");
    let settled =
        |who: &str| ids(&json(&repo, &["standup", "--for", who, "--since", "5d"])["changed"]["changes"]).join(" ");
    assert_eq!((settled("ana").as_str(), settled("ben").as_str()), ("T00003", ""));
}

#[test]
fn a_standup_says_whether_dates_will_be_met() {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", PEOPLE);
    item(&repo, 1, "title: Soon\nkind: milestone\nstatus: todo\ndue: 2100-01-08");
    item(
        &repo,
        2,
        "title: Long\nkind: task\nstatus: todo\nparent: T00001\nassignees: [ana]\nestimate: {total: 5000w}",
    );
    item(&repo, 3, "title: Late\nkind: task\nstatus: todo\ndue: 2020-01-08");
    item(
        &repo,
        4,
        "title: Easy\nkind: task\nstatus: in-progress\nowner: ben\ndue: 2101-01-08",
    );
    item(&repo, 5, "title: Past\nkind: task\nstatus: done\ndue: 2020-01-08");
    let due = |args: &[&str]| json(&repo, &[&["standup"], args].concat())["due"].clone();
    let team = due(&["--team"]);
    assert_eq!(ids(&team), ["T00003", "T00001", "T00004"]);
    let said: Vec<(bool, bool)> = team
        .as_array()
        .unwrap()
        .iter()
        .map(|d| (d["overdue"] == true, d["at_risk"] == true))
        .collect();
    assert_eq!(said, [(true, true), (false, true), (false, false)]);
    assert_eq!(ids(&due(&["--for", "ana"])), ["T00001"], "it holds work of Ana's");
    let text = repo.run(&["standup", "--team"]).fine().out;
    for said in [
        "overdue 2020-01-08  likely done",
        "at risk: likely done",
        "on track: likely done",
        "Due (likely dates are for 1 worker)",
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
    for n in [1, 3, 4] {
        item(&repo, n, "title: Undated\nkind: task\nstatus: todo");
    }
    let text = repo.run(&["standup", "--team"]).fine().out;
    assert!(!text.contains("\nDue\n"), "{text}");
}

#[test]
fn a_standup_fits_a_screen() {
    let repo = busy();
    let one = json(&repo, &["standup", "--team", "-n", "1"]);
    assert_eq!(
        (ids(&one["in_progress"]), ids(&one["up_next"])),
        (vec!["T00002"], vec!["T00004"])
    );
    let text = repo.run(&["standup", "--team", "-n", "1"]).fine().out;
    assert!(
        text.contains("    and 1 more: hark standup --all, -n N for more, or narrow it with --where\n"),
        "{text}"
    );
    assert_eq!(text.matches("and 2 more").count(), 1, "up next: {text}");
    let free = json(&repo, &["standup", "--team", "--where", "assignee:none"]);
    let all = ["in_progress", "blocked", "decisions", "up_next"].map(|s| ids(&free[s]).join(" "));
    assert_eq!(all, ["T00003", "T00008", "T00007", "T00006"]);
    let wrong = repo.run(&["standup", "--team", "--where", "assignee:"]);
    assert!(
        wrong.code == 2 && wrong.err.contains("assignee: needs a value"),
        "{wrong:?}"
    );
}

#[test]
fn whose_standup_it_is_goes_by_who_asks() {
    let repo = busy();
    let of = |who: &str, args: &[&str]| -> Did {
        repo.hark(&[&["standup"], args].concat())
            .env("HARK_ME", who)
            .output()
            .unwrap()
            .into()
    };
    assert!(of("ana", &[]).fine().out.starts_with("Standup for ana (Ana)"));
    assert!(of("ana", &["--team"]).fine().out.starts_with("Standup for the team"));
    let nobody = of("cat", &[]).fine().out;
    assert!(
        nobody.starts_with("Standup for the team") && nobody.contains("The team's, because") && nobody.contains("cat"),
        "{nobody}"
    );
    for (since, words) in [
        (ago(0), "since today"),
        (ago(1), "since yesterday"),
        (ago(3), "since 3 days ago"),
        ("HEAD~1".into(), "since HEAD~1"),
    ] {
        assert!(of("ana", &["--since", &since]).fine().out.contains(words), "{since}");
    }
}

#[test]
fn a_standup_needs_no_git() {
    let repo = Repo::new();
    repo.task("T00001");
    let did = repo.run(&["standup", "--team"]).fine();
    assert!(
        did.out.contains("T00001") && did.out.contains("Changed\n    "),
        "{did:?}"
    );
    let data = json(&repo, &["standup", "--team"]);
    assert!(
        data["changed"].is_null() && data["changed_error"].is_string() && ids(&data["up_next"]) == ["T00001"],
        "{data}"
    );
}

#[test]
fn work_is_stale_when_nothing_has_touched_it() {
    let repo = busy();
    let stale = |args: &[&str]| -> String {
        let out = repo
            .run(&[&["list", "--where", "is:stale", "--format", "json"], args].concat())
            .fine()
            .out;
        ids(&serde_json::from_str::<Value>(&out).unwrap()["items"]).join(" ")
    };
    assert_eq!(stale(&[]), "T00002");
    assert_eq!(
        stale(&["--stale-days", "5"]),
        "T00002 T00003",
        "which had a commit 6 days ago"
    );
    assert_eq!(stale(&["--stale-days", "60"]), "", "it hasn't been going that long");
    // `next` marks the same.
    let next = |args: &[&str]| repo.run(&[&["next", "--everyone"], args].concat()).fine().out;
    let marked = |out: &str| {
        out.lines()
            .filter(|l| l.contains("stale"))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let said = marked(&next(&[]));
    assert!(said.len() == 1 && said[0].contains("T00002"), "{said:?}");
    let told: serde_json::Value = serde_json::from_str(&next(&["--format", "json"])).unwrap();
    let told = told["in_progress"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["stale"] == true);
    assert_eq!(told.map(|i| i["id"].as_str().unwrap()).collect::<Vec<_>>(), ["T00002"]);
    let said = repo.run(&["check"]).fine().out;
    assert!(
        said.contains("T00002-x.md: in progress, but nothing has touched it in 14+ days")
            && !said.contains("T00003-x.md: in"),
        "{said}"
    );
    repo.write(".plan/config.yml", "stale_days: 5\n");
    assert_eq!(stale(&[]), "T00002 T00003");
    commit(&repo, "ana", 6, "Sooner");
    // Work on its branch is work on it.
    repo.git(&["checkout", "-q", "-b", "T00002-quiet"]);
    commit(&repo, "ana", 1, "Still at it");
    repo.git(&["checkout", "-q", "main"]);
    assert_eq!(stale(&[]), "T00003");
}

/// The wait's text, how many days, how many it holds, and who to ask.
fn waiting(repo: &Repo, args: &[&str]) -> Vec<String> {
    let all = json(repo, &[&["waiting"], args].concat());
    let one = |w: &Value| {
        let text = w["what"].as_str().or(w["why"].as_str()).unwrap();
        let ask: Vec<&str> = w["ask"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        format!("{text} {} {} {}", w["days"], w["holds"], ask.join(","))
    };
    all.as_array().unwrap().iter().map(one).collect()
}

#[test]
fn waiting_says_for_how_long_how_much_it_holds_and_who_to_ask() {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", PEOPLE);
    item(&repo, 1, "title: Launch\nkind: milestone\nstatus: todo\nowner: ana");
    item(&repo, 2, "title: Print\nkind: task\nstatus: todo\nparent: T00001");
    item(
        &repo,
        3,
        "title: Pack\nkind: task\nstatus: todo\nparent: T00001\nassignees: [ben]",
    );
    item(&repo, 4, "title: Alone\nkind: task\nstatus: todo");
    commit(&repo, "ana", 30, "Start");
    assert!(repo.run(&["waiting"]).fine().out.contains("nothing waits for an event"));

    repo.run(&["require", "T2", "--event", "paper", "--expected", "2099-01-01"])
        .fine();
    commit(&repo, "ana", 20, "Paper");
    // On a branch from before, which changes the same item, and is merged after.
    repo.run(&["require", "T1", "--hold", "budget"]).fine();
    commit(&repo, "ana", 9, "Hold");
    repo.git(&["checkout", "-q", "-b", "side", "HEAD~2"]).fine();
    repo.given(&["edit", "T2", "--append", "Notes", "--create"], "Glossy.")
        .fine();
    commit(&repo, "ben", 5, "Notes");
    repo.git(&["checkout", "-q", "main"]).fine();
    repo.git(&["merge", "-q", "--no-ff", "side"]).fine();
    // Another day is the same wait; a new id is the same item; one taken away and put back is a new wait.
    repo.run(&["require", "T2", "--event", "paper", "--expected", "2020-01-01"])
        .fine();
    repo.run(&["require", "T3", "--event", "boxes"]).fine();
    commit(&repo, "ana", 4, "Late, and boxes");
    repo.run(&["unrequire", "T3", "--event"]).fine();
    commit(&repo, "ana", 3, "Came");
    repo.run(&["require", "T3", "--event", "boxes"]).fine();
    commit(&repo, "ana", 2, "Sent back");
    repo.run(&["renumber", "T2", "--to", "T9"]).fine();
    commit(&repo, "ana", 1, "Renumber");
    repo.run(&["require", "T4", "--event", "sun"]).fine();

    assert_eq!(
        waiting(&repo, &[]),
        ["paper 20 0 ana", "budget 9 2 ana", "boxes 2 0 ben", "sun null 0 "]
    );
    assert_eq!(waiting(&repo, &["--for", "ben"]), ["boxes 2 0 ben"]);
    assert_eq!(waiting(&repo, &["--where", "in:T9"]), ["paper 20 0 ana"]);
    assert_eq!(waiting(&repo, &["-n", "1"]), ["paper 20 0 ana"]);
    let said = repo.run(&["waiting"]).fine().out;
    for line in [
        "20 days  late event \"paper\" expected 2020-01-01  T00009 Print  ask @ana",
        " 9 days  hold \"budget\"  holds up 2 items  T00001 Launch  ask @ana",
        "    new  event \"sun\"  T00004 Alone  nobody to ask",
    ] {
        assert!(said.contains(line), "{said}");
    }
}

#[test]
fn next_puts_yours_first_then_whats_due() {
    let repo = Repo::new();
    repo.write(".plan/people.yml", PEOPLE);
    item(&repo, 1, "title: Plain\nkind: task\nstatus: todo\nlabels: [io]");
    item(&repo, 2, "title: Later\nkind: task\nstatus: todo\ndue: 2099-05-01");
    item(&repo, 3, "title: Sooner\nkind: task\nstatus: todo\ndue: 2099-04-01");
    item(&repo, 4, "title: Owned\nkind: task\nstatus: todo\nowner: ana");
    item(
        &repo,
        5,
        "title: Assigned\nkind: task\nstatus: todo\nassignees: [ana]\nlabels: [io]",
    );
    item(&repo, 6, "title: Small?\nkind: decision\nstatus: todo");
    item(&repo, 7, "title: Big?\nkind: decision\nstatus: todo");
    let links = "\n## Links\n\n- Requires: [T00007: Big?](T00007-x.md)\n";
    repo.item(
        "T00008",
        "title: Waits\nkind: task\nstatus: todo\nrequires: [T00007]",
        links,
    );
    item(
        &repo,
        9,
        "title: Going\nkind: task\nstatus: in-progress\ndue: 2020-01-01",
    );
    let next = |who: &str, args: &[&str]| -> Value {
        let args = [&["next", "--format", "json"], args].concat();
        let did: Did = repo.hark(&args).env("HARK_ME", who).output().unwrap().into();
        serde_json::from_str(&did.fine().out).unwrap()
    };
    let anas = next("ana", &[]);
    assert_eq!(ids(&anas["ready"]).join(" "), "T00005 T00004 T00003 T00002 T00001");
    assert_eq!(
        ids(&anas["decisions"]).join(" "),
        "T00007 T00006",
        "what holds up most comes first"
    );
    assert_eq!(ids(&anas["in_progress"]).join(" "), "T00009");
    assert_eq!(
        ids(&next("ben", &[])["ready"]).join(" "),
        "T00003 T00002 T00001 T00004 T00005"
    );
    assert_eq!(ids(&next("ben", &["--for", "ana"])["ready"]).join(" "), "T00005 T00004");
    assert_eq!(
        ids(&next("ben", &["--label", "io"])["ready"]).join(" "),
        "T00001 T00005"
    );
    assert_eq!(
        ids(&next("ben", &["--where", "due:any"])["ready"]).join(" "),
        "T00003 T00002"
    );
    let text = repo.run(&["next", "-n", "2"]).fine().out;
    assert!(
        text.contains("Ready (5)") && text.contains("and 3 more") && text.contains("overdue"),
        "{text}"
    );
    assert!(!repo.run(&["next", "--all"]).fine().out.contains("more"), "{text}");
}

#[test]
fn mine_is_what_involves_you_once_each() {
    let repo = changed();
    item(
        &repo,
        20,
        "title: Both\nkind: task\nstatus: todo\nassignees: [ana]\nowner: ana\nwatchers: [ana]",
    );
    item(&repo, 21, "title: Owned\nkind: task\nstatus: todo\nowner: ana");
    repo.item("T00016", "title: Named\nkind: task\nstatus: todo", "\nAsk @ana.\n");
    item(&repo, 23, "title: Watched\nkind: task\nstatus: todo\nwatchers: [ana]");
    item(&repo, 24, "title: Finished\nkind: task\nstatus: done\nassignees: [ana]");
    let mine = |args: &[&str]| repo.run(&[&["mine", "ana"], args].concat()).fine().out;
    let said = mine(&[]);
    let places: Vec<usize> = ["T00014", "T00015", "T00016", "T00017"]
        .iter()
        .map(|id| said.find(id).unwrap())
        .collect();
    assert!(
        places.is_sorted() && said.matches("T00014").count() == 1 && !said.contains("T00018"),
        "{said}"
    );
    assert!(said.contains("Do it") && !said.contains("Fix a typo"), "{said}");
    assert!(!mine(&["--days", "3"]).contains("Do it") && mine(&["--all"]).contains("T00018"));
    assert!(repo.run(&["mine", "cat"]).refused().err.contains("no one called cat"));
    let me: Did = repo.hark(&["mine"]).env("HARK_ME", "ben").output().unwrap().into();
    assert!(me.fine().out.contains("Fix a typo"));
}

// -- one commit -------------------------------------------------------------------------------------------

mod one {
    use std::sync::Arc;

    use hark_core::{
        config::Env,
        history::shown::{self, Shown},
        plan::Plan,
    };

    use super::common::Repo;

    fn load(repo: &Repo) -> Plan {
        Plan::load(&repo.plan(), &Arc::new(Env::default()))
    }

    fn sha(repo: &Repo, of: &str) -> String {
        repo.git(&["rev-parse", of]).out.trim().to_owned()
    }

    fn shown(plan: &Plan, hash: &str) -> Shown {
        shown::commit(plan, hash).unwrap().unwrap()
    }

    type Lines = Option<(u64, u64)>;

    fn files(shown: &Shown) -> Vec<(char, &str, Lines)> {
        shown.files.iter().map(|f| (f.how, f.path.as_str(), f.lines)).collect()
    }

    #[test]
    fn a_first_commit_a_merge_and_a_move() {
        let repo = Repo::with_git();
        repo.task("T00001");
        repo.write("a.txt", "1\n2\n3\n4\n");
        repo.commit("First");
        let plan = load(&repo);
        let first = shown(&plan, &sha(&repo, "HEAD"));
        assert!(files(&first).contains(&('A', "a.txt", Some((4, 0)))), "{first:?}");
        assert_eq!(first.changed.len(), 1);

        repo.git(&["checkout", "-q", "-b", "side"]);
        repo.write("side.txt", "s\n");
        repo.git(&["mv", "a.txt", "b.txt"]);
        repo.commit("Side");
        let side = shown(&plan, &sha(&repo, "HEAD"));
        assert_eq!(
            files(&side),
            [('R', "b.txt", Some((0, 0))), ('A', "side.txt", Some((1, 0)))]
        );
        assert_eq!(side.files[0].was.as_deref(), Some("a.txt"));

        repo.git(&["checkout", "-q", "main"]);
        repo.commit("Meanwhile");
        repo.git(&["merge", "-q", "--no-ff", "-m", "Merge side\n\nRefs: T00001", "side"]);
        // What it brought in, and once.
        let merge = shown(&plan, &sha(&repo, "HEAD"));
        assert_eq!(merge.commit.subject, "Merge side");
        assert_eq!(files(&merge), files(&side));
        assert_eq!(merge.named.len(), 1);
        assert_eq!(merge.rest(), "Refs: T00001");
    }

    #[test]
    fn only_commits_are_found_by_their_hashes() {
        let repo = Repo::with_git();
        repo.task("T00001");
        repo.commit("First");
        let head = sha(&repo, "HEAD");
        let file = sha(&repo, "HEAD:.gitignore");
        // A branch, and a file, that are called what could be a hash.
        repo.git(&["branch", "abcdef0"]);
        repo.write(&head, "x\n");
        let history = load(&repo).history;
        let upper = head[..9].to_uppercase();
        let asked = [&head[..7], "abcdef0", &file, "HEAD", "--all", &upper, "a\nb", &head];
        let found = history.commits_called(&asked);
        let it = Some(head.clone());
        assert_eq!(found, [it.clone(), None, None, None, None, it.clone(), None, it]);
        assert_eq!(shown(&load(&repo), &head).commit.subject, "First");
        assert!(shown::commit(&load(&repo), "abcdef0").unwrap().is_none());
        // Nor is there anything to find outside a repository.
        let bare = Repo::new();
        assert!(shown::commit(&load(&bare), &head).unwrap().is_none());
    }

    #[test]
    fn who_made_it_and_the_trailers_that_name_items() {
        let repo = Repo::with_git();
        repo.write(".plan/people.yml", super::PEOPLE);
        for id in ["T00001", "T00002", "T00003"] {
            repo.task(id);
        }
        repo.commit("Do it for T00003\n\nFixes: T00002, T00001\nRefs: T00002\nReviewed-by: T00003");
        let shown = shown(&load(&repo), &sha(&repo, "HEAD"));
        assert_eq!(shown.author(), "Ana (@ana)");
        let named: Vec<(String, Option<&str>)> = shown
            .named
            .iter()
            .map(|(id, trailer)| (id.to_string(), trailer.as_deref()))
            .collect();
        let is = |id: &str, trailer| (id.to_owned(), trailer);
        assert_eq!(
            named,
            [
                is("T00002", Some("Fixes")),
                is("T00001", Some("Fixes")),
                is("T00003", None)
            ]
        );
    }
}

/// Given a lower id, by hand, it's the same item, and what was said of it by the old one is said of it still.
#[test]
fn an_item_given_a_lower_id_is_the_same_item() {
    let repo = Repo::with_git();
    for (id, name) in [("T00001", "One"), ("T00009", "Nine")] {
        repo.made(id, name, "");
    }
    repo.commit("Plan");
    repo.git(&["tag", "start"]);
    repo.commit("Work\n\nRefs: T00009");
    repo.run(&["renumber", "T9", "--to", "T2"]).fine();
    repo.commit("Tidy");
    let said = repo.run(&["since", "start"]).fine().out;
    assert!(
        said.contains("worked on     T00002  Nine") && !said.contains("removed") && !said.contains("added"),
        "{said}"
    );
    // Another that went while one of its name was here already is gone.
    repo.made("T00005", "Nine", "");
    repo.commit("Twin");
    repo.git(&["tag", "twins"]);
    std::fs::remove_file(repo.path(".plan/tasks/000/T00005-nine.md")).unwrap();
    repo.commit("Gone");
    let said = repo.run(&["since", "twins"]).fine().out;
    assert!(said.contains("removed       T00005"), "{said}");
}

/// Which files in the whole repository were renamed is nothing to do with the plan, and to tell reads what's in them. In
/// a clone without that, git would fetch it, or fail with nothing to fetch it from.
#[test]
fn whats_outside_the_plan_isnt_read() {
    let repo = Repo::with_git();
    repo.made("T00001", "First thing", "");
    repo.write("big.txt", &"line\n".repeat(200));
    repo.commit("Begin").fine();
    repo.git(&["tag", "v1"]).fine();
    repo.git(&["mv", "big.txt", "moved.txt"]).fine();
    repo.write("moved.txt", &format!("{}more\n", "line\n".repeat(200)));
    repo.run(&["status", "done", "T00001"]).fine();
    repo.commit("Move it").fine();
    repo.git(&["config", "uploadpack.allowFilter", "true"]).fine();
    let from = format!("file://{}", repo.path(".").display());
    let place = repo.path("less");
    let clone = [
        "clone",
        "-q",
        "--no-checkout",
        "--filter=blob:none",
        &from,
        place.to_str().unwrap(),
    ];
    repo.git(&clone).fine();
    repo.git(&["-C", "less", "checkout", "-q", "HEAD", "--", ".plan"])
        .fine();
    // What the plan held at each end may be read, and is here by now.
    let there = |args: &[&str]| -> Did {
        let mut hark = repo.hark(args);
        hark.current_dir(&place).env("GIT_NO_LAZY_FETCH", "1");
        hark.output().unwrap().into()
    };
    repo.git(&["-C", "less", "show", "--format=", "v1:.plan"]).fine();
    let old = repo
        .git(&["-C", "less", "ls-tree", "-r", "--object-only", "v1", ".plan"])
        .out;
    old.lines()
        .for_each(|blob| drop(repo.git(&["-C", "less", "cat-file", "-p", blob]).fine()));
    let said = there(&["since", "v1"]).fine().out;
    assert!(
        said.contains("finished      T00001") && said.contains("[1 commit]"),
        "{said}"
    );
}

/// Each commit is told of under an item or with the rest. What only reads like an id is no item.
#[test]
fn no_commit_is_left_out() {
    let repo = Repo::with_git();
    repo.made("T00001", "First thing", "");
    repo.commit("Begin").fine();
    repo.git(&["tag", "v1"]).fine();
    for message in ["Set the TC358762's clock", "See T00099", "Go on\n\nRefs: T00001"] {
        repo.write("a.txt", message);
        repo.commit(message).fine();
    }
    let said = repo.run(&["since", "v1", "--format", "json"]).fine().out;
    let said: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert_eq!(said["commits"].as_object().unwrap().len(), 3);
    let other = said["other"].as_array().unwrap().iter();
    let subject = |sha: &serde_json::Value| {
        said["commits"][sha.as_str().unwrap()]["subject"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let other: Vec<String> = other.map(subject).collect();
    assert_eq!(other, ["See T00099", "Set the TC358762's clock"]);
}

/// The first thing that someone new sees, before they've committed the plan that they made.
#[test]
fn before_the_first_commit_its_said_that_there_are_none() {
    const YET: &str = "nothing is committed here yet";
    let repo = Repo::with_git();
    repo.task("T00001");
    for args in [&["standup"][..], &["standup", "--format", "json"]] {
        let did = repo.run(args).fine();
        assert!(did.out.contains(YET) && !did.out.contains("fatal"), "{args:?}: {did:?}");
    }
    for args in [
        &["since", "2w"][..],
        &["since", "2026-01-31"],
        &["since", "--until", "HEAD"],
        &["report", "--since", "2w"],
        &["forecast", "--since", "2w"],
    ] {
        let did = repo.run(args).refused();
        assert!(did.err.contains(YET) && !did.err.contains("fatal"), "{args:?}: {did:?}");
    }
}

/// The commits that name each item are kept in the clone. However history moves, they're those that git finds.
#[test]
fn an_items_commits_are_those_that_git_finds() {
    let repo = Repo::with_git();
    (1..=4).for_each(|n| drop(repo.task(&format!("T{n:05X}"))));
    repo.commit("The plan").fine();
    let kept = ".git/hark/named.txt";
    let same = |when: &str| {
        for n in 1..=4 {
            let id = format!("T{n:05X}");
            let grep = format!("--grep=t-?{n:05X}($|[^0-9a-z])");
            let git = repo.git(&["log", "--format=%H", "-i", "-E", &grep]).out;
            let shown = json(&repo, &["show", &id]);
            let shown = shown.get(0).unwrap_or(&shown);
            let commits: Vec<&str> = shown["commits"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["sha"].as_str().unwrap())
                .collect();
            assert_eq!(commits, git.lines().collect::<Vec<_>>(), "{id}, {when}");
        }
    };
    let git = |args: &[&str]| repo.git(args).fine();
    same("with none");
    commit(&repo, "ana", 9, "One\n\nRefs: T00001, t-00002");
    commit(&repo, "ana", 8, "In prose, as t00001 is, and T000012 is another");
    same("the first time");
    let read = repo.read(kept);
    same("again");
    assert_eq!(repo.read(kept), read, "nothing is read twice");
    git(&["switch", "-q", "-c", "side", "HEAD~"]);
    commit(&repo, "ben", 7, "Side\n\nFixes: T00003");
    same("on another branch");
    git(&["switch", "-q", "main"]);
    same("back");
    commit(&repo, "ana", 6, "Two\n\nRefs: T00003");
    git(&["merge", "-q", "--no-ff", "-m", "Merge T00004", "side"]);
    same("merged");
    git(&["commit", "-q", "--amend", "-m", "Merge T00002"]);
    same("amended");
    git(&["reset", "-q", "--hard", "HEAD~2"]);
    same("put back");
    // The commit that was read up to is gone.
    commit(&repo, "ana", 5, "Three\n\nRefs: T00004");
    same("before it's gone");
    git(&["reset", "-q", "--hard", "side"]);
    git(&["reflog", "expire", "--expire=now", "--all"]);
    git(&["gc", "-q", "--prune=now"]);
    same("after");
    // What's kept is only to be quicker: anything may become of it.
    repo.write(kept, "nonsense\nT00001\n");
    same("with nonsense kept");
    std::fs::remove_file(repo.path(kept)).unwrap();
    same("with nothing kept");
}

/// What's kept of a clone's history isn't gone by once there's more of it.
#[test]
fn a_shallow_clones_commits_are_read_again_when_it_gets_the_rest() {
    let far = Repo::with_git();
    drop(far.task("T00001"));
    far.commit("The plan").fine();
    commit(&far, "ana", 9, "One\n\nRefs: T00001");
    commit(&far, "ana", 8, "Two\n\nRefs: T00001");
    let url = format!("file://{}", far.path("").display());
    let near = Repo::with_git();
    near.git(&["fetch", "-q", "--depth", "1", &url, "main"]).fine();
    near.git(&["reset", "-q", "--hard", "FETCH_HEAD"]).fine();
    let subjects = || {
        let shown = json(&near, &["show", "T00001"]);
        let shown = shown.get(0).unwrap_or(&shown).clone();
        let all = shown["commits"].as_array().unwrap().iter();
        all.map(|c| c["subject"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(subjects(), ["Two"]);
    near.git(&["fetch", "-q", "--unshallow", &url, "main"]).fine();
    assert_eq!(subjects(), ["Two", "One"]);
}

/// A merge can give an item an id that no other commit gave it.
#[test]
fn an_id_that_only_a_merge_gave_is_still_an_items() {
    let repo = Repo::with_git();
    drop(repo.task("T00001"));
    repo.commit("The plan").fine();
    repo.git(&["switch", "-q", "-c", "side"]).fine();
    repo.made("T00002", "theirs", "");
    repo.commit("Theirs").fine();
    repo.git(&["switch", "-q", "main"]).fine();
    commit(&repo, "ana", 0, "Meanwhile");
    repo.git(&["merge", "-q", "--no-ff", "--no-commit", "side"]).fine();
    let place = |id: &str| format!(".plan/tasks/000/{id}-theirs.md");
    let renumber = |from: &str, to: &str| {
        let text = repo.read(&place(from)).replace(from, to);
        std::fs::remove_file(repo.path(&place(from))).unwrap();
        repo.write(&place(to), &text);
    };
    renumber("T00002", "T00003");
    commit(&repo, "ana", 0, "Merge side");
    commit(&repo, "ana", 0, "Work\n\nRefs: T00003");
    renumber("T00003", "T00004");
    commit(&repo, "ana", 0, "Renumber");
    let shown = json(&repo, &["show", "T00004"]);
    let shown = shown.get(0).unwrap_or(&shown);
    assert_eq!(shown["commits"][0]["subject"], "Work", "{shown}");
}
