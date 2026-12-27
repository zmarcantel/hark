//! The terminal UI's pages, and its Waiting tab, which show what the commands print.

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

use std::{fs, sync::Arc};

use common::Repo;
use hark_core::{change::workspace::Loaded, config::Env, history::catchup::Last};
use hark_tui::{App, Behind, DARK};
use screen::{Screen, env};

/// Two teams, of which one waits for the other, and something from outside; and a branch's worth of history.
fn plan() -> Repo {
    let repo = Repo::with_git();
    repo.write(
        ".plan/people.yml",
        "ana: {name: Ana, emails: [ana@example.com]}\nben: {name: Ben, emails: [ben@example.com]}\n",
    );
    repo.write(
        ".plan/teams.yml",
        "web: {members: [ana]}\nads: {members: [ben]}\nops: {}\n",
    );
    repo.write("docs/design.md", "# Design\n\n## Part 1\n\nOne.\n");
    repo.item(
        "T00001",
        "title: Lisbon\nkind: milestone\nstatus: todo\ndue: 2099-01-01",
        "\n[d](../../../docs/design.md#part-1)\n",
    );
    repo.item(
        "T00002",
        "title: Vienna\nkind: task\nstatus: todo\nparent: T00001\nassignees: [ana]\nteams: [web]\nestimate: {total: 2d}",
        "",
    );
    repo.item(
        "T00003",
        "title: Madrid\nkind: task\nstatus: todo\nparent: T00001\nassignees: [ben]\nteams: [ads]\nrequires: [T00002]",
        "\n## Links\n\n- Requires: [T00002](T00002-x.md)\n",
    );
    repo.item(
        "T00004",
        "title: Dublin\nkind: task\nstatus: todo\nparent: T00001\nteams: [ads]\nrequires:\n  - event:\n      what: the parts\n      expected: 2099-01-01",
        "",
    );
    repo.item(
        "T00005",
        "title: Tallinn\nkind: task\nstatus: todo\nteams: [web]\nrequires:\n  - hold:\n      why: no money",
        "",
    );
    repo.commit("Plan");
    repo.run(&["status", "in-progress", "T2", "--assign", "ana"]).fine();
    repo.commit("Start on it");
    repo
}

/// Past everyone and your own.
const ADS: &str = "home down down enter";

fn as_ana(repo: &Repo) -> Screen {
    Screen::with(&repo.plan(), &env(Some("ana")), (160, 60))
}

/// With a config of one's own.
fn configured(repo: &Repo, me: &str, config: &str) -> Screen {
    let own = repo.path("own.yml");
    fs::write(&own, config).unwrap();
    let env = Env {
        me: Some(me.to_owned()),
        config: Some(own),
        ..Env::default()
    };
    let loaded = Loaded::load(&repo.plan(), &Arc::new(env));
    Screen::started(App::new(loaded, DARK, None, None), (160, 60))
}

fn printed(repo: &Repo, line: &[&str]) -> String {
    let did: common::Did = repo.hark(line).env("HARK_ME", "ana").output().unwrap().into();
    did.fine().out
}

/// Each line that a command prints is on the screen, in order.
fn shows_all(s: &Screen, said: &str) {
    let lines = s.lines();
    let mut rest = lines.iter();
    for line in said.lines().map(str::trim).filter(|l| !l.is_empty()) {
        assert!(rest.any(|l| l.contains(line)), "no {line:?} in\n{}", s.text());
    }
}

/// By its letters, and by its name among the commands.
#[test]
fn each_page_opens_by_its_letters_and_by_its_name() {
    let repo = plan();
    let mut s = as_ana(&repo);
    for (letter, name, says) in [
        ("c", "Catch-up", "Where you were"),
        ("s", "Standup", "In progress"),
        ("k", "Stack", "Step 1"),
        ("v", "Coverage", "docs/design.md"),
    ] {
        s.press("g").sees("Pages").sees(name);
        s.press(letter).sees(says).sees("esc Back").misses("1 For me");
        s.press("escape").sees("1 For me").misses("esc Back");
        s.press("ctrl+p").say(name).press("enter").sees(says).sees("esc Back");
        s.press("escape").sees("1 For me").misses("esc Back");
    }
    s.press("g down enter").sees("In progress").press("escape");
    s.press("g").click("Coverage").sees("docs/design.md").press("escape");
    s.press("g escape").sees("1 For me").misses("esc Back");
}

/// An item on each opens, and escape is back to the page, on that item.
#[test]
fn an_item_opens_from_each_page_and_escape_goes_back() {
    let repo = plan();
    let mut s = as_ana(&repo);
    for keys in ["g c", "g s", "g k", "5"] {
        s.press(keys);
        let at = s.current();
        assert!(!at.is_empty(), "{keys} is on nothing:\n{}", s.text());
        s.press("down");
        let next = s.current();
        s.press("enter").sees(&format!("{next} — "));
        s.press("escape");
        assert_eq!(s.current(), next, "{keys}:\n{}", s.text());
        s.press("escape");
    }
    s.press("g v enter").sees("One.");
    s.press("escape").sees("Coverage").press("escape").sees("1 For me");
}

/// What the commands print, by the same code.
#[test]
fn a_page_says_what_its_command_prints() {
    let repo = plan();
    let mut s = as_ana(&repo);
    s.press("g s");
    shows_all(&s, &printed(&repo, &["standup", "--all"]));
    s.press("escape g c");
    shows_all(
        &s,
        &printed(&repo, &["catchup", "--mine", "--all", "--since", "2020-01-01"]),
    );
    s.press("escape 5");
    shows_all(&s, &printed(&repo, &["waiting", "--all"]));
    s.press("T").sees("Whose work?").press(ADS);
    shows_all(&s, &printed(&repo, &["waiting", "--team", "ads", "--all"]));
}

/// A team is chosen without leaving the page, and it holds on the next as well.
#[test]
fn a_team_holds_on_the_pages() {
    let repo = plan();
    let mut s = as_ana(&repo);
    s.press("g s T").sees("Whose work?").press(ADS).sees("esc Back");
    shows_all(&s, &printed(&repo, &["standup", "--team", "ads", "--all"]));
    s.press("g c").sees("Where you were").sees("team ads").sees("esc Back");
    // From one to another isn't one on top of another.
    s.press("escape").sees("1 For me").misses("esc Back");
    s.press("5").sees("Dublin").misses("Tallinn");
}

/// An item changed on a page changes, and the page follows, with the cursor where it was.
#[test]
fn whats_on_a_page_can_be_changed_there() {
    let repo = plan();
    let mut s = as_ana(&repo);
    s.press("5");
    while s.current() != "T00005" {
        let was = s.current();
        s.press("down");
        assert_ne!(s.current(), was, "never on it:\n{}", s.text());
    }
    s.press("t").answer("Riga");
    s.sees("Riga").misses("Tallinn");
    assert_eq!(s.current(), "T00005");
    s.press("u").sees("Tallinn");
}

/// A search narrows a page without closing it.
#[test]
fn a_search_holds_on_the_pages() {
    let repo = plan();
    let mut s = as_ana(&repo);
    s.press("5").sees("Dublin").sees("Tallinn");
    s.press("/")
        .say("dublin")
        .press("enter")
        .sees("Dublin")
        .misses("Tallinn");
    s.press("g s /")
        .say(" or vienna")
        .press("enter")
        .sees("esc Back")
        .sees("Vienna");
}

/// One without any history, or anyone known, says so.
#[test]
fn a_page_says_why_theres_nothing_on_it() {
    let repo = Repo::new();
    let mut s = Screen::of(&repo.plan());
    s.press("g c")
        .sees("Nothing more to tell")
        .press("g s")
        .sees("Everyone's, because");
    s.press("escape 5").sees("nothing waits");
}

/// In use every day, there's no break to start from, and it's from so far back as the settings say.
#[test]
fn catch_up_goes_back_with_no_break_to_start_from() {
    let repo = plan();
    let mut s = as_ana(&repo);
    s.press("g c")
        .sees("What happened since")
        .sees("no break of three working days");
    s.misses("Nothing more to tell");
    let mut own = configured(&repo, "ana", "tui: {catchup_days: 3, catchup_commits: 40}");
    own.press("g c").sees("What happened since");
    assert_eq!(
        (
            own.app.plan().config.catchup_goes_back(),
            s.app.plan().config.catchup_goes_back()
        ),
        (Last { days: 3, commits: 40 }, Last { days: 14, commits: 20 })
    );
    // A mistake in it is said.
    let mut wrong = configured(&repo, "ana", "tui: {catchup_days: 0}");
    wrong.press("!").sees("must be a whole number above 0");
}

/// Every width and height, with the cursor at either end.
#[test]
fn the_pages_fit_any_screen() {
    let repo = plan();
    for size in [(1, 1), (9, 4), (20, 8), (40, 12), (73, 20), (160, 60)] {
        let mut s = Screen::with(&repo.plan(), &env(Some("ana")), size);
        s.press("g g c end home pagedown pageup tab shift+tab g s end up up g k g v 5 end home");
    }
}

/// On a screen that it has to turn, going down and then up: the row with the cursor is there, and is of the item.
#[test]
fn the_cursor_is_always_on_the_screen() {
    let repo = plan();
    let mut s = Screen::with(&repo.plan(), &env(Some("ana")), (80, 10));
    s.press("g s");
    let cursor = DARK.on(Behind::Cursor).bg;
    let mut seen = 0;
    for key in ["down"; 8].into_iter().chain(["up"; 8]) {
        s.press(key);
        let row = (0..10).find(|y| s.buffer[(3, *y)].style().bg == cursor);
        let row = row.unwrap_or_else(|| panic!("{key}: no cursor in\n{}", s.text()));
        let line = &s.lines()[usize::from(row)];
        assert!(line.contains(&s.current()), "{key}: {line}");
        seen += usize::from(!s.shows("Standup for"));
    }
    assert!(seen > 0, "it never had to turn");
}

#[test]
fn the_team_to_start_with_is_a_setting() {
    let repo = plan();
    let everyones = "tui: {opening_tab: waiting}";
    configured(&repo, "ana", everyones).sees("Dublin").sees("Tallinn");
    let mine = "tui: {opening_tab: waiting, opening_team: mine}";
    configured(&repo, "ana", mine).sees("Tallinn").misses("Dublin");
    configured(&repo, "ben", mine).sees("Dublin").misses("Tallinn");
    let named = "tui: {opening_tab: waiting, opening_team: ads}";
    configured(&repo, "ana", named).sees("Dublin").misses("Tallinn");
    // One that isn't in this plan is said, and everyone's is shown.
    let mut s = configured(&repo, "ana", "tui: {opening_tab: waiting, opening_team: art}");
    s.sees("Dublin").sees("Tallinn");
    assert!(s.said().contains("isn't a team in this plan"), "{}", s.said());
}

/// Whoever's in no team, or a plan with none, sees everyone's, and isn't told off for it.
#[test]
fn a_team_to_start_with_does_nothing_where_there_are_none() {
    let mine = "tui: {opening_tab: outline, opening_team: mine}";
    let repo = plan();
    let mut s = configured(&repo, "zoe", mine);
    s.sees("Vienna").sees("Dublin").misses("isn't a team");
    let repo = Repo::new();
    repo.item("T00001", "title: Lisbon\nkind: task\nstatus: todo", "");
    let mut s = configured(&repo, "ana", "tui: {opening_tab: outline, opening_team: ads}");
    s.sees("Lisbon").misses("isn't a team");
}

/// Configs from when they were tabs still do what they said.
#[test]
fn stack_and_coverage_open_as_older_settings_say() {
    let repo = plan();
    for (tab, says) in [("stack", "Step 1"), ("coverage", "docs/design.md")] {
        let mut s = configured(&repo, "ana", &format!("tui: {{opening_tab: {tab}}}"));
        s.sees(says)
            .sees("esc Back")
            .press("escape")
            .sees("1 For me")
            .misses("esc Back");
    }
    let mut s = configured(&repo, "ana", "keys: {tab-stack: 8, tab-coverage: 9, pages: G}");
    s.press("8").sees("Step 1").press("9").sees("docs/design.md");
    s.press("escape G s").sees("In progress");
}
