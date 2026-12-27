//! `hark catchup`: what happened while someone was away.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::sync::Arc;

use common::Repo;
use hark_core::{
    config::Env,
    format::item::ItemId,
    history::catchup::{Asked, Catchup, CatchupError, Last, catchup, change_words},
};
use jiff::civil::{Date, date};

/// ana's last commit is on a Friday, and she's back ten days later, on a Monday.
const BACK: Date = date(2026, 12, 21);

const PEOPLE: &str = "ana:\n  name: Ana\n  emails: [ana@example.com]\nben:\n  name: Ben\n  emails: [ben@example.com]\n";
const TEAMS: &str = "ux:\n  members:\n    - ana\nads:\n  members:\n    - ben\n";

/// An item, with more frontmatter, and more of a body.
fn put(repo: &Repo, id: &str, more: &str, body: &str) {
    let required = more
        .lines()
        .find_map(|l| l.strip_prefix("requires: [")?.strip_suffix(']'));
    let links = required.map(|all| {
        let all: Vec<String> = all.split(", ").map(|i| format!("[{i}]({i}-x.md)")).collect();
        format!("\n## Links\n\n- Requires: {}\n", all.join(", "))
    });
    let or = |key: &str, value: &str| {
        let is_there = more.lines().any(|l| l.starts_with(key));
        if is_there {
            String::new()
        } else {
            format!("{key} {value}\n")
        }
    };
    let front = format!(
        "title: Item {id}\n{}{}{more}",
        or("kind:", "task"),
        or("status:", "todo")
    );
    repo.item(id, front.trim_end(), &format!("{body}{}", links.unwrap_or_default()));
}

fn at(repo: &Repo, who: &str, day: &str, args: &[&str]) {
    let time = format!("{day}T12:00:00");
    let mut git = repo.command("git");
    git.args([
        "-c",
        &format!("user.name={who}"),
        "-c",
        &format!("user.email={who}@example.com"),
    ]);
    git.args(args);
    git.env("GIT_COMMITTER_DATE", &time).env("GIT_AUTHOR_DATE", &time);
    let did = git.output().unwrap();
    assert!(did.status.success(), "{args:?}: {did:?}");
}

fn commit(repo: &Repo, who: &str, day: &str, message: &str) {
    repo.git(&["add", "-A"]);
    at(
        repo,
        who,
        day,
        &["commit", "-q", "--no-verify", "--allow-empty", "-m", message],
    );
}

fn asked(repo: &Repo, asked: &Asked<'_>) -> Result<Catchup, CatchupError> {
    let env = Arc::new(Env::default());
    let mut plan = hark_core::plan::Plan::load(&repo.plan(), &env);
    plan.today = BACK;
    catchup(&plan, asked)
}

fn for_ana<'a>() -> Asked<'a> {
    Asked {
        who: Some("ana"),
        teams: Some(vec!["ux".to_owned()]),
        explain: 10,
        ..Asked::default()
    }
}

const EST: &str = "estimate: {total: 1d}\n";

/// ana's, her team's, what that waits for, and what's nothing to do with her.
fn plan() -> Repo {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", PEOPLE);
    repo.write(".plan/teams.yml", TEAMS);
    put(&repo, "T00001", "kind: milestone\nteams: [ux]\n", "");
    put(
        &repo,
        "T00002",
        &format!("parent: T00001\nassignees: [ana]\n{EST}"),
        "\nInk.\n",
    );
    put(
        &repo,
        "T00003",
        &format!("parent: T00001\nrequires: [T00005]\n{EST}"),
        "",
    );
    put(&repo, "T00004", &format!("parent: T00001\ndue: 2026-12-18\n{EST}"), "");
    put(&repo, "T00005", &format!("teams: [ads]\n{EST}"), "");
    put(&repo, "T00006", &format!("teams: [ads]\n{EST}"), "");
    put(&repo, "T00007", "kind: decision\nparent: T00001\n", "");
    put(&repo, "T00008", &format!("teams: [ads]\n{EST}"), "");
    commit(&repo, "ben", "2026-12-07", "Start");
    commit(&repo, "ana", "2026-12-11", "The last before she leaves");
    repo
}

fn ids<'a>(all: impl IntoIterator<Item = &'a ItemId>) -> Vec<String> {
    all.into_iter().map(ToString::to_string).collect()
}

#[test]
fn it_tells_of_theirs_and_their_teams_and_what_that_waited_for() {
    let repo = plan();
    put(
        &repo,
        "T00002",
        &format!("parent: T00001\nassignees: [ana]\nimpact: L\n{EST}"),
        "\nInk.\n\n@ana, which?\n",
    );
    put(
        &repo,
        "T00005",
        &format!("teams: [ads]\nstatus: done\nassignees: [ben]\n{EST}"),
        "",
    );
    put(&repo, "T00006", &format!("teams: [ads]\nstatus: done\n{EST}"), "");
    put(
        &repo,
        "T00007",
        "kind: decision\nstatus: done\nparent: T00001\n",
        "\n## Outcome\n\nBlue,\nby far.\n\nAt length.\n",
    );
    put(
        &repo,
        "T00004",
        "parent: T00001\ndue: 2026-12-22\nrequires: [T00008]\nestimate: {total: 5d}\n",
        "",
    );
    put(&repo, "T00009", "parent: T00001\n", "");
    put(&repo, "T0000A", "teams: [ads]\n", "\nFor @ana to know.\n");
    commit(&repo, "ben", "2026-12-16", "Much");
    // Back, and at work: it's still that break.
    commit(&repo, "ana", "2026-12-21", "Back");

    let told = asked(&repo, &for_ana()).unwrap();
    assert_eq!(told.since.words, "December 11, ana's last commit before a 9-day break");
    assert_eq!(ids(told.yours.iter().map(|y| &y.change.id)), ["T0000A", "T00002"]);
    assert_eq!(told.yours[0].mentions, ["For @ana to know."]);
    assert_eq!(told.yours[1].mentions, ["@ana, which?"]);
    assert_eq!(change_words(&told.yours[1].change), "impact L, new text");
    assert_eq!(
        ids(told.finished.iter().map(|f| &f.change.id)),
        ["T00005"],
        "not T00006, nothing to do with her"
    );
    assert_eq!(ids(&told.finished[0].was_holding), ["T00003"]);
    assert_eq!(told.finished[0].change.credits, ["ben"]);
    assert_eq!(told.decisions[0].outcome, "Blue, by far.");
    assert_eq!(ids(told.blocked.iter().map(|b| &b.id)), ["T00004"]);
    assert_eq!(told.blocked[0].waits_for, ["T00008 Item T00008"]);
    assert_eq!(told.due_changed[0].was.as_deref(), Some("2026-12-18"));
    assert_eq!(told.due_changed[0].now.as_deref(), Some("2026-12-22"));
    assert_eq!(ids(told.added.iter().map(|a| &a.id)), ["T00009"]);
    let moved = told.moved.iter().find(|m| *m.id == *"T00004").unwrap();
    assert!(moved.newly_at_risk && moved.was < moved.likely);
    let why: Vec<String> = moved.told(9).into_iter().map(|c| c.words()).collect();
    assert!(
        why.contains(&"T00004 Item T00004: estimate 1d → 5d".to_owned()),
        "{why:?}"
    );
}

#[test]
fn waits_are_always_among_the_reasons() {
    let repo = plan();
    let front = "parent: T00001\ndue: 2026-12-18\nrequires:\n  - event: The ink comes\n    expected: 2026-12-28\nestimate: {total: 1d}\n";
    put(&repo, "T00004", front, "");
    repo.git(&["add", "-A"]);
    commit(&repo, "ben", "2026-12-16", "Wait");
    let told = asked(&repo, &for_ana()).unwrap();
    let moved = told.moved.iter().find(|m| *m.id == *"T00004").unwrap();
    let why: Vec<String> = moved.told(0).into_iter().map(|c| c.words()).collect();
    assert_eq!(why.len(), 1);
    assert!(
        why[0].contains("waits for") && why[0].contains("The ink comes"),
        "{why:?}"
    );
    assert!(told.blocked[0].waits_for[0].contains("The ink comes"));
}

#[test]
fn what_landed_since_is_there_though_it_was_committed_before() {
    for is_merge in [true, false] {
        let repo = plan();
        repo.git(&["checkout", "-q", "-b", "side", "HEAD~1"]);
        if !is_merge {
            repo.git(&["reset", "-q", "--hard", "main"]);
        }
        put(&repo, "T00005", "teams: [ads]\nstatus: done\n", "");
        commit(
            &repo,
            "ben",
            if is_merge { "2026-12-10" } else { "2026-12-11" },
            "Done before she left",
        );
        repo.git(&["checkout", "-q", "main"]);
        let how = if is_merge { "--no-ff" } else { "--ff-only" };
        at(&repo, "ben", "2026-12-15", &["merge", "-q", how, "-m", "Merge", "side"]);
        let told = asked(&repo, &for_ana()).unwrap();
        assert_eq!(
            ids(told.finished.iter().map(|f| &f.change.id)),
            ["T00005"],
            "merge: {is_merge}"
        );
    }
}

#[test]
fn it_reads_main_and_not_the_checkout() {
    let repo = plan();
    repo.git(&["branch", "old"]);
    put(&repo, "T00005", "teams: [ads]\nstatus: done\n", "");
    commit(&repo, "ben", "2026-12-16", "Done");
    repo.git(&["checkout", "-q", "old"]);
    // And what isn't on main, or isn't committed, isn't told.
    put(&repo, "T00003", "parent: T00001\nstatus: done\n", "");
    let told = asked(&repo, &for_ana()).unwrap();
    assert_eq!(ids(told.finished.iter().map(|f| &f.change.id)), ["T00005"]);
    assert_eq!(told.until.name, "main");
}

#[test]
fn a_milestone_has_all_its_work_whoever_does_it() {
    let repo = plan();
    put(&repo, "T0000B", "kind: milestone\nteams: [ads]\n", "");
    put(&repo, "T0000C", "parent: T0000B\nrequires: [T00008]\n", "");
    commit(&repo, "ana", "2026-12-11", "Another milestone");
    put(&repo, "T00008", "teams: [ads]\nstatus: done\n", "");
    put(&repo, "T00006", "teams: [ads]\nstatus: done\n", "");
    put(
        &repo,
        "T0000C",
        "parent: T0000B\nstatus: done\nrequires: [T00008]\n",
        "",
    );
    commit(&repo, "ben", "2026-12-16", "Done");
    let id = ItemId::from("T0000B");
    let of = Asked {
        milestone: Some(&id),
        ..for_ana()
    };
    let told = asked(&repo, &of).unwrap();
    assert_eq!(ids(told.finished.iter().map(|f| &f.change.id)), ["T00008", "T0000C"]);
    assert!(asked(&repo, &for_ana()).unwrap().finished.is_empty());
}

#[test]
fn with_no_break_it_asks_and_a_start_can_be_given() {
    let repo = plan();
    commit(&repo, "ana", "2026-12-16", "One");
    commit(&repo, "ben", "2026-12-18", "Two");
    let ana = |since| Asked { since, ..for_ana() };
    // From the 11th to the 16th are two working days, and then two more until she's back.
    let why = asked(&repo, &ana(None)).unwrap_err().to_string();
    assert!(why.contains("--since"), "{why}");
    assert_eq!(
        asked(&repo, &ana(Some("2026-12-14"))).unwrap().since.day,
        date(2026, 12, 14)
    );
    assert_eq!(
        asked(&repo, &ana(Some("HEAD~2"))).unwrap().since.day,
        date(2026, 12, 11)
    );
    // Before there was anything, it's from the beginning, as it is for `hark since`.
    let since = asked(&repo, &ana(Some("2020-01-01"))).unwrap().since;
    assert_eq!(
        (since.day, since.words.as_str()),
        (date(2026, 12, 7), "the first commit, on December 7")
    );
    assert!(asked(&repo, &ana(Some("nonsense"))).is_err());
    // Nor is there anything to go by for someone unknown.
    let nobody = Asked {
        unknown: Some("no email".to_owned()),
        ..Asked::default()
    };
    assert!(asked(&repo, &nobody).unwrap_err().to_string().contains("no email"));
    // The days they gave do.
    repo.write(
        ".plan/people.yml",
        &PEOPLE.replacen("  emails", "  away:\n    - 2026-12-14..2026-12-18\n  emails", 1),
    );
    let told = asked(&repo, &ana(None)).unwrap();
    assert_eq!(told.since.words, "December 14, the first of ana's 5 days away");
}

/// So many days or so many commits, whichever is further: for a page, where nobody can say from when.
#[test]
fn with_no_break_it_goes_back_so_far() {
    let repo = plan();
    for day in ["2026-12-16", "2026-12-17", "2026-12-18"] {
        commit(&repo, "ana", day, "Hers");
    }
    let last = |days, commits| Asked {
        or_last: Some(Last { days, commits }),
        ..for_ana()
    };
    assert!(matches!(asked(&repo, &for_ana()), Err(CatchupError::NoBreak(_))));
    let words = |days, commits| asked(&repo, &last(days, commits)).unwrap().since.words;
    let why = "no break of three working days or more to start from";
    assert_eq!(words(4, 1), format!("December 17, the last 4 days: {why}"));
    assert_eq!(words(4, 3), format!("December 16, ana's last 3 commits: {why}"));
    assert_eq!(words(1, 1), format!("December 18, ana's last commit: {why}"));
    // What the first of so many commits did is told of too.
    let told = asked(&repo, &last(1, 3)).unwrap();
    let first = repo.git(&["log", "--format=%H", "--author=ana", "-n3"]);
    let before = repo.git(&["rev-parse", &format!("{}~1", first.out.lines().last().unwrap())]);
    assert_eq!(told.since.commit, before.out.trim());
    // More than there are is all of them, and more days than there have been, the beginning.
    assert!(words(1, 1000).contains("ana's last"), "{}", words(1, 1000));
    assert!(words(usize::MAX, 1).starts_with("the first commit"));
    // From when somebody says is from then.
    let since = Asked {
        since: Some("2026-12-18"),
        ..last(4, 1)
    };
    assert_eq!(asked(&repo, &since).unwrap().since.words, "2026-12-18");
}

/// Someone who shelved a project comes back to nothing new: what they did before is what there is to tell.
#[test]
fn with_nothing_since_a_break_it_goes_back_further() {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", "ana:\n  name: Ana\n  emails: [ana@example.com]\n");
    put(&repo, "T00001", "assignees: [ana]\n", "");
    commit(&repo, "ana", "2026-09-01", "Plan");
    put(&repo, "T00001", "assignees: [ana]\nstatus: done\n", "");
    commit(&repo, "ana", "2026-09-02", "Done");
    let of = |or_last| Asked {
        who: Some("ana"),
        alone: true,
        or_last,
        ..Asked::default()
    };
    let told = asked(&repo, &of(None)).unwrap();
    assert!(told.is_empty(), "{told:?}");
    let last = |commits| Some(Last { days: 14, commits });
    let told = asked(&repo, &of(last(1))).unwrap();
    assert_eq!(told.yours.len(), 1, "{told:?}");
    let words = &told.since.words;
    assert!(
        words.starts_with("September 2, ana's last commit: nothing has changed since September 2, ana's last commit"),
        "{words}"
    );
    // With nothing changed in all that time either, it's of the break.
    commit(&repo, "ana", "2026-09-03", "Nothing in the plan");
    let told = asked(&repo, &of(last(1))).unwrap();
    assert!(
        told.since.words.starts_with("September 3, ana's last commit before"),
        "{told:?}"
    );
    // What did change since a break is told from there.
    put(&repo, "T00002", "", "");
    commit(&repo, "ben", "2026-12-20", "Another");
    let told = asked(&repo, &of(last(20))).unwrap();
    assert!(told.since.words.starts_with("September 3, "), "{told:?}");
    assert_eq!(told.added.len(), 1);
}

#[test]
fn it_is_said_and_given_to_scripts() {
    let repo = plan();
    put(&repo, "T00005", "teams: [ads]\nstatus: done\n", "");
    put(
        &repo,
        "T00002",
        "parent: T00001\nassignees: [ana]\nstatus: done\n",
        "\nInk.\n",
    );
    commit(&repo, "ben", "2026-12-16", "Done");
    let line = ["catchup", "--since", "2026-12-14"];
    let said = repo.run(&line).fine().out;
    for text in [
        "What happened since 2026-12-14",
        "up to main",
        "about ux",
        "Yours",
        "finished",
        "Finished",
        "T00003 waited for it",
    ] {
        assert!(said.contains(text), "{text}: {said}");
    }
    assert!(!said.contains("Added"), "{said}");
    let json = repo.run(&[&line[..], &["--format", "json"]].concat()).fine().out;
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["for"], "ana");
    assert_eq!(json["teams"], serde_json::json!(["ux"]));
    assert_eq!(json["finished"][0]["id"], "T00005");
    let whole = repo.run(&["catchup", "--since", "2026-12-14", "--everyone"]).fine().out;
    assert!(!whole.contains("about"), "{whole}");
    // From a clone: main as it was fetched.
    let clone = repo.path("clone");
    repo.git(&["clone", "-q", ".", "clone"]);
    let mut there = repo.hark(&line);
    let there = there.current_dir(&clone).output().unwrap();
    let there = String::from_utf8(there.stdout).unwrap();
    assert!(
        there.contains("up to origin/main, last fetched") && there.contains("T00005"),
        "{there}"
    );
    // What's as it was says so.
    repo.commit("Today");
    repo.git(&["tag", "now"]);
    let none = repo.run(&["catchup", "--since", "now"]).fine().out;
    assert!(none.contains("Nothing"), "{none}");
}

// -- where someone was ----------------------------------------------------------------------------

/// Someone who works alone, and wrote a few notes.
fn alone() -> Repo {
    let repo = Repo::with_git();
    put(&repo, "T00001", "kind: milestone\n", "");
    put(
        &repo,
        "T00002",
        "parent: T00001\nstatus: done\nfinished: 2026-12-10\n",
        "\n## Notes\n\nIt went well.\n",
    );
    put(
        &repo,
        "T00003",
        "parent: T00001\nstatus: done\nfinished: 2026-12-10\n",
        "",
    );
    put(
        &repo,
        "T00004",
        "parent: T00001\nstatus: in-progress\nstarted: 2026-12-11\n",
        "\n## Notes\n\nThe first thing.\n\nThe parser is in; the printer\nstill drops the last row.\n\n## Links\n\nNone.\n",
    );
    for id in ["T00005", "T00006", "T00007", "T00008"] {
        put(&repo, id, "parent: T00001\n", "");
    }
    commit(&repo, "ana", "2026-12-10", "Start");
    put(
        &repo,
        "T00002",
        "parent: T00001\nstatus: done\nfinished: 2026-12-10\nimpact: L\n",
        "\n## Notes\n\nIt went well.\n",
    );
    commit(&repo, "ana", "2026-12-11", "Print it\n\nFixes: T00002");
    commit(&repo, "ana", "2026-12-11", "Parse one\n\nRefs: T00004");
    commit(&repo, "ana", "2026-12-11", "Parse them all\n\nRefs: T00004");
    commit(&repo, "ana", "2026-12-11", "Tidy the parser of T00004");
    repo
}

#[test]
fn someone_alone_is_told_where_they_were() {
    let repo = alone();
    let said = repo.run(&["catchup"]).fine().out;
    let wanted = [
        "Where you were",
        "T00004  Item T00004  in progress since 2026-12-11",
        "│ The parser is in; the printer",
        "│ still drops the last row.",
        "Tidy the parser of T00004",
        "Parse them all",
        "Next",
        "T00005",
        "T00007",
    ];
    for text in wanted {
        assert!(said.contains(text), "{text}: {said}");
    }
    // Two commits, three to go on with, and nothing of what's over, or of nothing having changed.
    for text in ["The first thing", "Parse one", "T00008", "T00002", "Nothing"] {
        assert!(!said.contains(text), "{text}: {said}");
    }
    let json = repo.run(&["catchup", "--format", "json"]).fine().out;
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mine = &json["mine"];
    assert_eq!(
        mine["in_progress"][0]["note"],
        "The parser is in; the printer\nstill drops the last row."
    );
    assert_eq!(mine["next"].as_array().unwrap().len(), 3);
    assert!(mine["finished"].is_null());
}

#[test]
fn with_nothing_in_progress_its_the_last_thing_finished() {
    let repo = alone();
    put(&repo, "T00004", "parent: T00001\nstatus: todo\n", "");
    commit(&repo, "ana", "2026-12-11", "Not yet");
    // Two were finished on the last day: the one whose file changed the latest.
    let said = repo.run(&["catchup"]).fine().out;
    assert!(
        said.contains("T00002  Item T00002  the last you finished, 2026-12-10"),
        "{said}"
    );
    assert!(said.contains("│ It went well.") && !said.contains("T00003  "), "{said}");
}

#[test]
fn it_needs_no_break_and_no_commits() {
    let repo = Repo::with_git();
    put(&repo, "T00001", "status: in-progress\n", "");
    let said = repo.run(&["catchup"]).fine().out;
    assert!(
        said.contains("T00001") && said.contains("no main branch to read yet"),
        "{said}"
    );
    repo.commit("Now");
    let said = repo.run(&["catchup"]).fine().out;
    assert!(
        said.contains("Nothing more to tell: no break of three working days"),
        "{said}"
    );
    // Asked for from a day that's before it all, it's from the beginning.
    repo.run(&["catchup", "--since", "2020-01-01"]).fine();
}

#[test]
fn one_of_several_asks_for_it() {
    let repo = plan();
    put(
        &repo,
        "T00002",
        &format!("parent: T00001\nassignees: [ana]\nstatus: in-progress\nstarted: 2026-12-11\n{EST}"),
        "\n## Notes\n\nInk runs.\n",
    );
    put(
        &repo,
        "T00006",
        &format!("teams: [ads]\nassignees: [ben]\nstatus: in-progress\nstarted: 2026-12-10\n{EST}"),
        "\n## Notes\n\nBen's.\n",
    );
    commit(&repo, "ben", "2026-12-11", "Begin");
    let without = repo.run(&["catchup", "--since", "2026-12-12"]).fine().out;
    assert!(!without.contains("Where"), "{without}");
    let mine = repo.run(&["catchup", "--since", "2026-12-12", "--mine"]).fine().out;
    assert!(
        mine.starts_with("Where you were\n    T00002") && mine.contains("Ink runs."),
        "{mine}"
    );
    assert!(
        !mine.contains("Ben's") && mine.contains("What happened since"),
        "{mine}"
    );
    let bens = repo
        .run(&["catchup", "--since", "2026-12-12", "--mine", "--for", "ben"])
        .fine()
        .out;
    assert!(
        bens.starts_with("Where ben was\n    T00006") && !bens.contains("Ink runs."),
        "{bens}"
    );
}

#[test]
fn a_long_note_and_many_items_are_cut() {
    let repo = Repo::with_git();
    let note = "Word upon word of it. ".repeat(60);
    for n in 1..=5 {
        let front = format!("status: in-progress\nstarted: 2026-12-0{n}\n");
        put(
            &repo,
            &format!("T0000{n}"),
            &front,
            &format!("\n## Notes\n\n{note}Fin {n}.\n"),
        );
    }
    repo.commit("Start");
    let said = repo.run(&["catchup"]).fine().out;
    assert_eq!(
        (said.matches("│ ").count(), said.matches('\u{2026}').count()),
        (15, 3),
        "{said}"
    );
    assert!(said.contains("T00001") && !said.contains("Fin"), "{said}");
    let all = repo.run(&["catchup", "--all"]).fine().out;
    assert!((1..=5).all(|n| all.contains(&format!("Fin {n}."))), "{all}");
}

/// What someone else has isn't next, however pressing.
#[test]
fn whats_next_is_theirs_or_nobodys() {
    let repo = plan();
    put(&repo, "T00020", "assignees: [ben]\nimpact: XL\n", "");
    put(&repo, "T00021", "impact: L\n", "");
    put(&repo, "T00022", "assignees: [ana, ben]\nimpact: L\n", "");
    commit(&repo, "ben", "2026-12-11", "More");
    let next = |who: &str| -> Vec<String> {
        let args = [
            "catchup",
            "--since",
            "2026-12-12",
            "--mine",
            "--for",
            who,
            "--format",
            "json",
        ];
        let said: serde_json::Value = serde_json::from_str(&repo.run(&args).fine().out).unwrap();
        let next = said["mine"]["next"].as_array().unwrap().iter();
        next.map(|n| n["id"].as_str().unwrap().to_owned()).collect()
    };
    assert!(next("ben").contains(&"T00020".to_owned()), "{:?}", next("ben"));
    let anas = next("ana");
    assert!(
        !anas.contains(&"T00020".to_owned()) && anas.contains(&"T00022".to_owned()),
        "{anas:?}"
    );
}
