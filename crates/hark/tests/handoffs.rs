//! Handing work off before it's done: to a person, a team, and back, by command, by trailer, and in the terminal UI.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;
#[path = "common/screen.rs"]
#[allow(dead_code)] // each test needs some of it
mod screen;

use common::Repo;
use serde_json::{Value, json};

const PEOPLE: &str = "carla: {name: Carla, emails: [carla@x.org]}\numa: {name: Uma, emails: [uma@x.org]}\n\
                      ben: {name: Ben, emails: [ben@x.org]}\nana: {name: Ana, emails: [ana@example.com]}\n";
const TEAMS: &str = "qa: {members: [uma, ben]}\ndev: {members: [carla, ana]}\n";
const GOING: &str = "title: Export\nkind: task\nstatus: in-progress\nassignees: [carla]\n\
                     estimate: {total: 2d, remaining: 4h}\nstarted: 2026-12-01";

fn repo() -> Repo {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", PEOPLE);
    repo.write(".plan/teams.yml", TEAMS);
    repo.item("T00001", GOING, "\n## Links\n\n- a link\n");
    repo.commit("The plan");
    repo
}

const T1: &str = ".plan/tasks/000/T00001-x.md";

fn show(repo: &Repo) -> Value {
    json_of(repo, &["show", "T1"])
}

fn json_of(repo: &Repo, args: &[&str]) -> Value {
    serde_json::from_str(&repo.run(&[args, &["--format", "json"]].concat()).fine().out).unwrap()
}

fn ids(items: &Value) -> Vec<&str> {
    let all = items.as_array().unwrap().iter();
    all.map(|i| i["id"].as_str().unwrap()).collect()
}

fn hand(repo: &Repo, to: &str, more: &[&str]) -> common::Did {
    repo.run(&[&["status", "handed-off", "T1", "--assign", to], more].concat())
}

/// Everything about the file: only what changed changes, and each line joins the others.
#[test]
fn it_goes_to_whoever_is_named_and_whoever_had_it_watches() {
    let repo = repo();
    let before = repo.read(T1);
    let day = ["--on", "2026-12-19"];
    let said = hand(&repo, "uma", &[&day[..], &["--why", "breaks on Safari"]].concat()).fine();
    assert!(said.out.contains("T00001: handed to uma"), "{}", said.out);
    let all = format!("{}{}", said.out, said.err);
    assert!(all.contains("4h left of 2d") && all.contains("--remaining"), "{all}");
    let line = "- 2026-12-19  carla → uma: breaks on Safari";
    let expected = before
        .replace("status: in-progress", "status: handed-off")
        .replace("assignees: [carla]", "assignees: [uma]\nwatchers: [carla]")
        .replace("## Links", &format!("## Handoffs\n\n{line}\n\n## Links"));
    assert_eq!(repo.read(T1), expected);

    // Back again, with less to do: she's no longer only watching, but Uma is.
    hand(&repo, "carla", &["--on", "2026-12-20", "--remaining", "1h"]).fine();
    let now = repo.read(T1);
    assert!(
        now.contains(&format!("{line}\n- 2026-12-20  uma → carla\n\n## Links")),
        "{now}"
    );
    assert!(now.contains("assignees: [carla]\nwatchers: [carla, uma]\n"), "{now}");
    assert!(now.contains("estimate: {total: 2d, remaining: 1h}"), "{now}");
    assert!(now.contains("started: 2026-12-01"), "{now}");
    repo.run(&["check"]).fine();
}

#[test]
fn it_needs_someone_to_have_it() {
    let repo = repo();
    let before = repo.read(T1);
    for args in [
        &["status", "handed-off", "T1"][..],
        &["status", "handed-off", "T1", "--assign", "none"],
        &["status", "handed-off", "T1", "--assign", "nobody"],
        &["status", "handed-off", "T1", "--no-claim"],
        &["status", "in-progress", "T1", "--why", "x"],
        &["status", "done", "T1", "--remaining", "1h"],
    ] {
        let said = repo.run(args).refused().err;
        assert!(!said.contains("panicked"), "{said}");
        assert_eq!(repo.read(T1), before, "{args:?}");
    }
    let said = repo.run(&["status", "handed-off", "T1"]).refused().err;
    assert!(said.contains("say who has it now"), "{said}");
    // Nor can the file say so.
    repo.item("T00001", "title: Export\nkind: task\nstatus: handed-off", "");
    let said = repo.run(&["check"]);
    assert!(said.out.contains("handed off, and to nobody"), "{}", said.out);
}

/// A part of the work goes on to someone, so there has to be work, and none of it under way elsewhere.
#[test]
fn only_a_task_with_nothing_open_under_it() {
    let repo = repo();
    repo.item("T00002", "title: Under\nkind: task\nstatus: todo\nparent: T00001", "");
    repo.item("T00003", "title: Goal\nkind: milestone\nstatus: in-progress", "");
    let said = hand(&repo, "uma", &[]).refused().err;
    assert!(said.contains("T00002"), "{said}");
    let said = repo
        .run(&["status", "handed-off", "T3", "--assign", "uma"])
        .refused()
        .err;
    assert!(said.contains("only a task"), "{said}");
    repo.run(&["status", "done", "T2"]).fine();
    hand(&repo, "uma", &[]).fine();
}

#[test]
fn a_team_has_it_until_one_of_them_takes_it_up() {
    let repo = repo();
    hand(&repo, "qa", &[]).fine();
    let item = show(&repo);
    assert_eq!(item["assignees"], json!(["qa"]));
    assert_eq!(item["status"], "handed-off");
    repo.run(&["check"]).fine();
    // Each of them has it to take, and nobody else.
    for (who, has) in [("uma", true), ("ben", true), ("carla", false), ("ana", false)] {
        let next = json_of(&repo, &["next", "--for", who]);
        assert_eq!(ids(&next["handed_to_you"]).contains(&"T00001"), has, "{who}: {next}");
        let standup = json_of(&repo, &["standup", "--for", who]);
        assert_eq!(
            ids(&standup["handed_to_you"]).contains(&"T00001"),
            has,
            "{who}: {standup}"
        );
        let mine = repo.run(&["mine", who]).fine().out;
        assert_eq!(mine.contains("Handed over"), has, "{who}: {mine}");
    }
    for query in [
        "team:qa",
        "assignee:qa",
        "assignee:none",
        "status:handed-off",
        "who:ben",
        "is:open",
    ] {
        let found = json_of(&repo, &["list", "--where", query]);
        assert_eq!(ids(&found["items"]), ["T00001"], "{query}");
    }
    // Whoever starts it has it, in place of all of them.
    repo.run(&["status", "in-progress", "T1", "--assign", "ben"]).fine();
    let item = show(&repo);
    assert_eq!(
        (&item["assignees"], &item["status"]),
        (&json!(["ben"]), &json!("in-progress"))
    );
    assert_eq!(item["started"], "2026-12-01");
}

/// By whoever runs it, without saying who.
#[test]
fn starting_what_your_team_has_gives_it_to_you() {
    let repo = repo();
    hand(&repo, "dev", &[]).fine();
    repo.run(&["status", "in-progress", "T1"]).fine();
    assert_eq!(show(&repo)["assignees"], json!(["ana"]));
}

#[test]
fn it_can_be_your_own_next_part() {
    let repo = repo();
    hand(&repo, "me", &[]).fine();
    hand(&repo, "me", &["--why", "after lunch"]).fine();
    assert_eq!(show(&repo)["assignees"], json!(["ana"]));
    let next = repo.run(&["next"]).fine().out;
    assert!(next.contains("Handed to you (1)"), "{next}");
    assert!(next.contains("from ana, today: after lunch"), "{next}");
    // Asked for twice, it's one hand-off.
    let once = repo.read(T1);
    hand(&repo, "ana", &[]).fine();
    assert_eq!(repo.read(T1), once);
}

/// With nothing between: whoever checks it finds it good.
#[test]
fn it_can_be_finished_from_there() {
    let repo = repo();
    hand(&repo, "qa", &[]).fine();
    repo.run(&["status", "done", "T1"]).fine();
    assert_eq!(show(&repo)["status"], "done");
    repo.run(&["check"]).fine();
}

#[test]
fn a_trailer_hands_it_off_and_others_go_on_from_there() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.write("a", "1");
    repo.commit("Write it\n\nHands-off: T00001 qa");
    let item = show(&repo);
    assert_eq!(
        (&item["assignees"], &item["status"]),
        (&json!(["qa"]), &json!("handed-off"))
    );
    assert!(repo.read(T1).contains("carla → qa"), "{}", repo.read(T1));
    let left = repo.git(&["status", "--porcelain"]).out;
    assert_eq!(left.trim(), "", "it's in that commit");

    repo.write("a", "2");
    repo.commit("Look at it\n\nStarts: T00001");
    let item = show(&repo);
    assert_eq!(
        (&item["assignees"], &item["status"]),
        (&json!(["ana"]), &json!("in-progress"))
    );

    repo.write("a", "3");
    repo.commit("Ask for more\n\nHands-off: T00001 carla");
    repo.write("a", "4");
    repo.commit("Good\n\nVerified: T00001");
    assert_eq!(show(&repo)["status"], "done");
}

/// It changed who has it, and wrote a line, so what's to be put back isn't hark's to say.
#[test]
fn taking_the_trailer_out_again_says_so_and_changes_nothing() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.write("a", "1");
    repo.commit("Write it\n\nHands-off: T00001 qa");
    let text = repo.read(T1);
    repo.git(&[
        "commit",
        "-q",
        "--amend",
        "-m",
        "Write it, with the same trailer\n\nHands-off: T00001 qa",
    ]);
    assert_eq!(repo.read(T1), text);
    let did = repo.git(&["commit", "-q", "--amend", "-m", "Write it"]);
    assert!(did.err.contains("check who has it"), "{did:?}");
    assert_eq!(repo.read(T1), text);
}

#[test]
fn a_trailer_that_names_nobody_is_refused() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    repo.write("a", "1");
    repo.git(&["add", "a"]);
    for (trailer, why) in [
        ("Hands-off: T00001", "needs who has it now"),
        ("Hands-off: T00001 nobody-here", "nobody-here"),
        ("Fixes: T00001 uma", "'uma' is not an item id"),
    ] {
        let did = repo
            .command("git")
            .args(["commit", "-qm", &format!("x\n\n{trailer}")])
            .output();
        let did: common::Did = did.unwrap().into();
        let said = did.refused().err;
        assert!(said.contains(why), "{trailer}: {said}");
    }
}

/// It isn't done, and it's told apart from what is and from what's still to do.
#[test]
fn a_milestone_says_how_much_is_handed_off() {
    let repo = repo();
    let under = |id: &str, status: &str| {
        let who = if status == "handed-off" {
            "\nassignees: [uma]"
        } else {
            ""
        };
        let front = format!("title: Part {id}\nkind: task\nstatus: {status}\nparent: T00009{who}");
        repo.item(id, &front, "");
    };
    repo.item("T00009", "title: Goal\nkind: milestone\nstatus: todo", "");
    under("T00002", "handed-off");
    under("T00003", "done");
    under("T00004", "todo");
    let said = repo.run(&["list", "T9", "--depth", "1"]).fine().out;
    assert!(said.contains("1/3 done · 1 handed off"), "{said}");
    repo.run(&["status", "done", "T4"]).fine();
    let said = repo.run(&["status", "done", "T9"]).refused().err;
    assert!(said.contains("T00002"), "{said}");
}

#[test]
fn a_forecast_says_what_it_leaves_out() {
    let repo = repo();
    let after = "title: After\nkind: task\nstatus: todo\nestimate: {total: 1d}";
    repo.item("T00002", after, "");
    repo.run(&["require", "--on", "T1", "T2"]).fine();
    let said = repo.run(&["forecast", "T2"]).fine().out;
    assert!(!said.contains("handed off"), "{said}");
    hand(&repo, "uma", &[]).fine();
    let said = repo.run(&["forecast", "T2"]).fine().out;
    assert!(
        said.contains("T00001 is handed off") && said.contains("another round"),
        "{said}"
    );
    assert_eq!(json_of(&repo, &["forecast", "T2"])["handed_off"], json!(["T00001"]));
}

fn on(repo: &Repo, branch: &str, work: impl FnOnce()) {
    repo.git(&["switch", "-q", "-c", branch, "main"]);
    work();
    repo.commit(branch);
    repo.git(&["switch", "-q", "main"]);
}

/// Not both of theirs, as if someone had added each.
#[test]
fn a_merge_of_two_that_went_to_different_people_is_for_someone_to_settle() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    on(&repo, "one", || drop(hand(&repo, "uma", &[]).fine()));
    on(&repo, "other", || drop(hand(&repo, "ben", &[]).fine()));
    repo.git(&["merge", "-q", "one"]);
    let merged = repo.command("git").args(["merge", "-q", "other"]).output().unwrap();
    assert!(!merged.status.success());
    let text = repo.read(T1);
    assert!(text.contains("<<<<<<<") && !text.contains("[uma, ben]"), "{text}");
}

/// One hands it on while the other gives it to someone else: whoever has it, and whether it's handed off, go together.
#[test]
fn a_merge_of_a_hand_off_and_a_reassignment_is_for_someone_to_settle() {
    for hand_off_first in [true, false] {
        let repo = repo();
        repo.run(&["hooks", "install"]).fine();
        on(&repo, "handed", || drop(hand(&repo, "uma", &[]).fine()));
        on(&repo, "given", || drop(repo.run(&["assign", "ben", "T1"]).fine()));
        let (first, second) = if hand_off_first {
            ("handed", "given")
        } else {
            ("given", "handed")
        };
        repo.git(&["merge", "-q", first]);
        let merged = repo.command("git").args(["merge", "-q", second]).output().unwrap();
        assert!(!merged.status.success(), "{second} into {first}");
        let text = repo.read(T1);
        let marked = text.split_once("<<<<<<<").and_then(|(_, t)| t.split_once(">>>>>>>"));
        let (between, _) = marked.unwrap_or_else(|| panic!("nothing is marked: {text}"));
        assert!(
            between.contains("[uma]") && between.contains("[ben]"),
            "{second} into {first}: {text}"
        );
        assert!(!text.contains("[uma, ben]") && !text.contains("[ben, uma]"), "{text}");
    }
}

#[test]
fn a_merge_of_two_that_went_to_the_same_one_is_settled() {
    let repo = repo();
    repo.run(&["hooks", "install"]).fine();
    on(&repo, "one", || {
        drop(hand(&repo, "uma", &["--on", "2026-12-19"]).fine())
    });
    on(&repo, "other", || {
        hand(&repo, "uma", &["--on", "2026-12-19"]).fine();
        repo.run(&["label", "add", "x", "T1"]).fine();
    });
    repo.git(&["merge", "-q", "one"]);
    repo.git(&["merge", "-q", "--no-edit", "other"]);
    let text = repo.read(T1);
    assert!(text.contains("assignees: [uma]"), "{text}");
    assert_eq!(text.matches("carla → uma").count(), 1, "{text}");
}

/// Its lines are for people: changed, or gone, they break nothing, and history says since when.
#[test]
fn a_changed_line_is_what_it_says_and_a_missing_one_comes_from_history() {
    let repo = repo();
    hand(&repo, "uma", &["--on", "2026-12-19", "--why", "first"]).fine();
    repo.commit("Hand it over");
    let text = repo.read(T1);
    let next = || repo.run(&["next", "--for", "uma"]).fine().out;
    repo.write(T1, &text.replace(": first", ": see the notes"));
    assert!(next().contains(": see the notes"), "{}", next());
    for changed in ["", "- some day, carla gave it to uma", "- 2026-12-19  ben → carla"] {
        repo.write(T1, &text.replace("- 2026-12-19  carla → uma: first", changed));
        repo.run(&["check"]).fine();
        let said = json_of(&repo, &["next", "--for", "uma"]);
        let handed = &said["handed_to_you"][0]["handed"];
        assert_eq!(handed["at_least"], true, "{changed}: {handed}");
        assert!(handed["since"].is_string(), "{changed}: {handed}");
        assert_eq!(handed["from"], json!([]), "{changed}: {handed}");
    }
}

/// Before it's merged, as that's when a review is.
#[test]
fn a_branch_says_who_has_it_next() {
    let repo = repo();
    repo.task("T00002");
    repo.commit("Another");
    repo.git(&["switch", "-q", "-c", "spike"]);
    repo.run(&["status", "in-progress", "T2", "--assign", "carla"]).fine();
    repo.commit("Begin");
    repo.run(&["status", "handed-off", "T1", "T2", "--assign", "qa"]).fine();
    repo.commit("Both are ready to look at");
    repo.git(&["switch", "-q", "main"]);
    let said = repo.run(&["list"]).fine().out;
    assert!(said.contains("handed to qa on spike"), "in progress here: {said}");
    assert!(said.contains("started on spike, handed to qa"), "to do here: {said}");
    for (who, has) in [("uma", 2), ("carla", 0)] {
        for command in ["next", "standup"] {
            let told = json_of(&repo, &[command, "--for", who]);
            assert_eq!(ids(&told["handed_to_you"]).len(), has, "{command} {who}: {told}");
            let begun = ids(&told["in_progress"]);
            assert!(!begun.contains(&"T00002"), "{command} {who}: {told}");
        }
        let mine = repo.run(&["mine", who]).fine().out;
        assert_eq!(mine.contains("Handed over (2)"), has == 2, "{mine}");
    }
    // Uma takes one up, on a branch of her own.
    repo.git(&["switch", "-q", "-c", "look", "spike"]);
    repo.run(&["status", "in-progress", "T2", "--assign", "uma"]).fine();
    let late = repo
        .command("git")
        .args(["commit", "-qam", "Look"])
        .env("GIT_COMMITTER_DATE", "2099-01-01T00:00:00Z")
        .output();
    assert!(late.unwrap().status.success());
    repo.git(&["switch", "-q", "main"]);
    let told = json_of(&repo, &["next", "--for", "uma"]);
    assert_eq!(ids(&told["handed_to_you"]), ["T00001"], "{told}");
}

#[test]
fn a_search_keeps_to_what_was_handed_over_too() {
    let repo = repo();
    hand(&repo, "uma", &[]).fine();
    let told = json_of(&repo, &["next", "--for", "uma", "--where", "title:other"]);
    assert_eq!(ids(&told["handed_to_you"]).len(), 0, "{told}");
}

#[test]
fn reports_say_it_was_handed_off() {
    let repo = repo();
    repo.git(&["tag", "v1"]);
    hand(&repo, "uma", &[]).fine();
    repo.commit("Hand it over");
    let said = json_of(&repo, &["since", "v1"]);
    assert_eq!(said["changes"][0]["change"], "handed-off", "{said}");
}

#[test]
fn a_team_cant_be_called_what_a_person_is() {
    let repo = repo();
    repo.write(".plan/teams.yml", "uma: {members: [ben]}\n");
    let said = repo.run(&["check"]).out;
    assert!(said.contains("a person called uma"), "{said}");
}

#[test]
fn a_team_can_only_be_assigned() {
    let repo = repo();
    for args in [["owner", "qa", "T1"], ["assign", "qa", "T1"]] {
        let did = repo.run(&args);
        if args[0] == "owner" {
            did.refused();
        } else {
            did.fine();
        }
    }
    repo.run(&["assign", "add", "ben", "T1"]).fine();
    repo.run(&["assign", "remove", "qa", "T1"]).fine();
    assert_eq!(show(&repo)["assignees"], json!(["ben"]));
}

#[test]
fn a_status_from_a_newer_hark_says_what_it_may_be() {
    let repo = repo();
    repo.item("T00001", "title: X\nkind: task\nstatus: simmering", "");
    let said = repo.run(&["check"]).out;
    assert!(said.contains("newer hark"), "{said}");
}

#[test]
fn the_terminal_ui_shows_it_first_and_hands_it_on() {
    let repo = repo();
    let plan = repo.path(".plan");
    let mut s = screen::Screen::with(&plan, &screen::env(Some("uma")), (160, 50));
    s.press("1");
    assert!(!s.shows("Handed to you"), "{}", s.text());
    hand(&repo, "qa", &["--why", "ready to test"]).fine();
    let mut s = screen::Screen::with(&plan, &screen::env(Some("uma")), (160, 50));
    s.press("1").sees("Handed to you (1)").sees("ready to test");
    s.press("s")
        .sees("handed-off")
        .press("tab")
        .press("ctrl+u")
        .say("carla");
    s.press("enter");
    let item = show(&repo);
    assert_eq!(
        (&item["assignees"], &item["status"]),
        (&json!(["carla"]), &json!("handed-off"))
    );
}

/// It can't have happened yet; a day it was finished before goes; and nobody who's gone is asked to watch.
#[test]
fn a_hand_off_leaves_nothing_that_isnt_so() {
    let repo = repo();
    let before = repo.read(T1);
    let did = hand(&repo, "uma", &["--on", "2999-01-01"]).refused();
    assert!(did.err.contains("2999-01-01"), "{did:?}");
    assert_eq!(repo.read(T1), before);

    repo.run(&["status", "done", "T1"]).fine();
    assert!(repo.read(T1).contains("finished: "));
    hand(&repo, "uma", &[]).fine();
    assert!(!repo.read(T1).contains("finished: "), "{}", repo.read(T1));

    // Uma has left since, and what she had goes to Ben.
    repo.write(
        ".plan/people.yml",
        &PEOPLE.replace("[uma@x.org]", "[uma@x.org], left: 2020-01-31"),
    );
    hand(&repo, "ben", &[]).fine();
    let item = &show(&repo);
    assert_eq!(item["assignees"], json!(["ben"]));
    assert_eq!(item["watchers"], json!(["carla"]), "{item}");
}
