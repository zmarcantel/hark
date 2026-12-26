//! Teams in the terminal UI: whose work is shown, an item's teams, and changing the teams there are.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;
#[path = "common/screen.rs"]
#[allow(dead_code)] // each test needs some of it
mod screen;

use common::Repo;
use screen::{Screen, env};

const TEAMS: &str = ".plan/teams.yml";

fn plan() -> Repo {
    let repo = Repo::new();
    repo.write(
        ".plan/people.yml",
        "ana:\n  name: Ana\nben:\n  name: Ben\ndana:\n  name: Dana\n",
    );
    repo.write(
        TEAMS,
        "ux:\n  leads:\n    - dana\nux.mobile:\n  members:\n    - ben\nads:\n  members:\n    - ana\n",
    );
    for (id, title, more) in [
        ("T00001", "Agree the palette", "\nteams: [ux]"),
        ("T00002", "Port the picker", "\nteams: [ux.mobile]"),
        ("T00003", "Fix scrolling", "\nassignees: [ben]"),
        ("T00004", "Sell a banner", "\nteams: [ads]"),
        ("T00005", "Sweep up", ""),
    ] {
        repo.item(id, &format!("title: {title}\nkind: task\nstatus: todo{more}"), "");
    }
    repo
}

fn by(repo: &Repo, who: &str) -> Screen {
    let mut s = Screen::with(&repo.plan(), &env(Some(who)), (120, 34));
    s.press("3");
    s
}

fn command(s: &mut Screen, name: &str) {
    s.press("ctrl+p").say(name).sees(name).press("enter");
}

/// Which of the items are on the screen.
fn shown(s: &Screen) -> String {
    let all = ["T00001", "T00002", "T00003", "T00004", "T00005"].into_iter();
    all.filter(|id| s.shows(id))
        .map(|id| id.trim_start_matches("T0000"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn a_teams_work_is_shown_from_tab_to_tab() {
    let repo = plan();
    let mut s = by(&repo, "dana");
    assert_eq!(shown(&s), "1 2 3 4 5");
    s.press("T")
        .sees("Your teams: ux")
        .sees("ux.mobile  2 open, 1 untaken")
        .sees("and all below it  3 open, 2 untaken");
    // Everyone, yours, then the tree.
    s.press("down enter").sees("team ux");
    assert_eq!(shown(&s), "1");
    s.press("2").sees("team ux");
    assert_eq!(shown(&s), "1");
    s.press("3 T").press("down down down enter").sees("team ux and below");
    assert_eq!(shown(&s), "1 2 3");
    // With a search too.
    s.press("/").say("assignee:none").press("enter");
    assert_eq!(shown(&s), "1 2");
    s.press("T home enter ctrl+d").misses("team ux");
    assert_eq!(shown(&s), "1 2 4 5");
}

#[test]
fn a_team_shown_is_followed_when_its_renamed_and_told_of_when_its_gone() {
    let repo = plan();
    let mut s = by(&repo, "ana");
    s.press("T").press("end enter").sees("team ux.mobile");
    command(&mut s, "Edit a team");
    s.say("ux")
        .press("enter")
        .sees("Edit ux")
        .press("shift+tab ctrl+u")
        .say("design")
        .press("enter");
    s.sees("team design.mobile");
    assert_eq!(shown(&s), "2 3");
    command(&mut s, "Remove a team");
    s.say("design.mobile")
        .press("enter")
        .sees("Merge design.mobile")
        .say("ads")
        .press("enter");
    // Merged, so what's asked for is the team that it's in now.
    s.sees("team ads");
    assert_eq!(shown(&s), "2 3 4");
    command(&mut s, "Remove a team");
    s.say("ads").press("enter").press("enter");
    assert!(s.app.messages().any(|(_, m)| m.contains("Not changed")), "{}", s.said());
    // It's still asking, so that another can be given.
    s.sees("Merge ads").say("design").press("enter").misses("Merge ads");
}

#[test]
fn an_items_teams_are_shown_and_set() {
    let repo = plan();
    let mut s = by(&repo, "ana");
    s.press(":")
        .say("3")
        .press("enter")
        .sees("teams: ux.mobile (from who it's assigned to)");
    s.press("o")
        .sees("Teams: ux.mobile (from")
        .press("end enter")
        .sees("Teams of T00003");
    s.say("adz ").sees("no team called adz").press("ctrl+u");
    s.say("mob")
        .press("tab")
        .say("ads")
        .press("enter")
        .sees("teams: ux.mobile, ads");
    let front = repo.read(".plan/tasks/000/T00003-x.md");
    assert!(front.contains("ux.mobile") && front.contains("ads"), "{front}");
    s.press("u").sees("from who it's assigned to");
}

#[test]
fn teams_are_added_edited_and_undone() {
    let repo = plan();
    let mut s = by(&repo, "ana");
    let before = repo.read(TEAMS);
    command(&mut s, "Add a team");
    s.press("enter").sees("a team needs a name");
    s.say("ux.web")
        .press("tab")
        .say("ana, @Ben")
        .press("tab")
        .say("dana")
        .press("enter");
    let added = repo.read(TEAMS);
    assert!(
        added.contains("ux.web:\n  leads:\n    - dana\n  members:\n    - ana\n    - ben\n"),
        "{added}"
    );
    command(&mut s, "Edit a team");
    s.say("web")
        .press("tab enter")
        .sees("Edit ux.web")
        .press("ctrl+u")
        .say("ana")
        .press("enter");
    assert!(!repo.read(TEAMS).contains("- ana\n    - ben"), "{}", repo.read(TEAMS));
    s.press("u");
    assert_eq!(repo.read(TEAMS), added);
    s.press("u");
    assert_eq!(repo.read(TEAMS), before);
    // One that's refused stays open, as it was typed.
    command(&mut s, "Add a team");
    s.say("web.ios").press("enter").sees("web.ios").sees("Members");
}

#[test]
fn with_no_teams_the_key_says_how_to_add_one() {
    let repo = Repo::new();
    repo.task("T00001");
    let mut s = Screen::of(&repo.plan());
    s.press("T");
    assert!(s.said().contains("No teams are defined yet"), "{}", s.said());
}
