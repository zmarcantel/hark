//! The terminal UI, driven with keys and read off the screen.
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

use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};

use common::Repo;
use hark_core::{
    change::workspace::Loaded,
    config::Env,
    format::item::{Handle, Status},
    plan::Plan,
};
use hark_tui::{App, Behind, DARK, LIGHT, MessageLevel};
use ratatui::{
    crossterm::event::{Event, MouseEventKind},
    style::Modifier,
};
use screen::{Screen, env};

/// A milestone, tasks, a subtask, a decision, and a design doc to link into.
fn plan() -> Repo {
    let repo = Repo::new();
    let part = |n: u32| format!("## Part {n}\n\n{}", "Text.\n\n".repeat(30));
    repo.write(
        "docs/design.md",
        &format!("# Design\n\nIntro.\n\n{}{}{}", part(1), part(2), part(3)),
    );
    repo.item("T00001", "title: Milestone\nkind: milestone\nstatus: todo", "");
    repo.item(
        "T00002",
        "title: First\nkind: task\nstatus: todo\nparent: T00001\nestimate: {total: 2d}",
        "\nSee [the design](../../../docs/design.md#part-2).\n\n## Links\n",
    );
    repo.item(
        "T00003",
        "title: Second\nkind: task\nstatus: todo\nparent: T00001\nrequires: [T00002]",
        "\nAfter [the first](T00002-x.md).\n\n## Notes\n\n## Links\n\n- Requires: [T00002: First](T00002-x.md)\n",
    );
    repo.item("T00004", "title: Sub\nkind: task\nstatus: todo\nparent: T00003", "");
    repo.item(
        "T00005",
        "title: Which way?\nkind: decision\nstatus: todo\nparent: T00001",
        "\n## Outcome\n\n## Links\n",
    );
    repo
}

fn open(repo: &Repo, item: &str) -> Screen {
    Screen::at(&repo.plan(), None, Some(item))
}

fn main(repo: &Repo) -> Screen {
    Screen::of(&repo.plan())
}

fn place(id: &str) -> String {
    format!(".plan/tasks/000/{id}-x.md")
}

fn swap(repo: &Repo, id: &str, from: &str, to: &str) {
    let text = repo.read(&place(id));
    assert!(text.contains(from), "{text}");
    repo.write(&place(id), &text.replacen(from, to, 1));
}

fn until(screen: &mut Screen, what: &str, mut done: impl FnMut(&Screen) -> bool) {
    let began = Instant::now();
    while !done(screen) {
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "waited for {what}:\n{}",
            screen.text()
        );
        screen.app.work(Duration::from_millis(10));
        screen.draw();
    }
}

/// The finished plan has nothing wrong with it.
fn sound(repo: &Repo) {
    assert_eq!(Plan::load(&repo.plan(), &env(None)).full_report().errors().len(), 0);
}

// -- views and getting about ------------------------------------------------------------------------

#[test]
fn every_view_shows_and_opens_an_item() {
    let repo = plan();
    let mut s = main(&repo);
    for key in ["1", "2", "3", "4", "5", "6", "7"] {
        s.press(key).sees("1 For me").sees("7 Decisions");
    }
    for key in ["2", "3", "6", "7"] {
        s.press(key);
        let at = s.current();
        assert!(!at.is_empty(), "{key} is on nothing");
        s.press("enter").sees("esc Back").sees(&format!("{at} — "));
        s.press("escape").sees("1 For me");
    }
}

#[test]
fn an_item_lists_its_relations() {
    let repo = plan();
    let mut s = open(&repo, "T00003");
    s.sees("Requires")
        .sees("Unblocks")
        .sees("Children")
        .sees("Branches")
        .sees("Commits")
        .sees("T00004  Sub");
    assert_eq!(s.current(), "T00003");
    s.press("[").sees("T00002  First").press("enter").sees("T00002 — task");
    s.press("escape").press("escape").sees("T00003 — task");
    open(&repo, "T00002").press("]").sees("T00003  Second");
}

#[test]
fn a_list_beside_an_item_opens_what_it_lists() {
    let repo = plan();
    let mut s = open(&repo, "T00003");
    s.press("tab enter").sees("T00002 — task").press("escape");
    s.click("T00004  Sub").click("T00004  Sub").sees("T00004 — task");
}

#[test]
fn links_are_followed_here() {
    let repo = plan();
    let mut s = open(&repo, "T00003");
    s.click("the first").sees("T00002 — task");
    s.click("the design")
        .sees("docs/design.md")
        .sees("Contents")
        .sees("Linked from");
    s.sees("Part 2").misses("Intro.").sees("#part-2"); // at its part, not the top
    s.press("c").press("home enter").sees("Intro.");
    s.press("tab tab enter").sees("T00002 — task");
    s.press("escape").press("escape").press("escape").sees("T00003 — task");
}

fn no_browser(address: &str) -> std::io::Result<()> {
    Err(std::io::Error::other(format!("asked for {address}")))
}

#[test]
fn a_web_page_opens_outside_and_nothing_else_does() {
    let repo = plan();
    repo.item(
        "T00006",
        "title: Links\nkind: task\nstatus: todo",
        "\n[web](https://example.com/a) [odd](file:///etc/passwd) [out](../../../../../x.md)\n",
    );
    let env = env(None);
    let app = App::new(Loaded::load(&repo.plan(), &env), DARK, None, Some("T00006".into()));
    let mut s = Screen::started(app.with(no_browser, |_, _, _| panic!("no editor")), (160, 50));
    s.click("web");
    assert!(s.said().contains("asked for https://example.com/a"), "{}", s.said());
    s.press("ctrl+d").click("odd");
    assert!(!s.said().contains("asked for file"), "{}", s.said());
    s.click("out");
    assert!(!s.said().contains("asked for ../"), "{}", s.said());
}

fn no_clipboard(text: &str) -> std::io::Result<()> {
    Err(std::io::Error::other(format!("given {text}")))
}

#[test]
fn a_link_that_an_item_waits_for_is_copied_and_opened() {
    let repo = plan();
    let link = |n: u32| format!("  - link: {{url: 'https://github.com/acme/app/issues/{n}', what: a fix}}\n");
    let front = "title: Follow up\nkind: task\nstatus: todo\nrequires:\n";
    repo.item(
        "T00006",
        &format!("{front}  - event: {{what: parts}}\n{}{}", link(1453), link(1396)),
        "",
    );
    let env = env(None);
    let start = |copy: fn(&str) -> std::io::Result<()>| {
        let app = App::new(Loaded::load(&repo.plan(), &env), DARK, None, Some("T00006".into()));
        let app = app.with(no_browser, |_, _, _| panic!("no editor")).copying(copy);
        Screen::started(app, (160, 50))
    };
    let (first, second) = (
        "https://github.com/acme/app/issues/1453",
        "https://github.com/acme/app/issues/1396",
    );
    // A click copies, and one more opens it.
    let mut s = start(|_| Ok(()));
    s.sees("Follow up  blocked by 2 links, 1 event");
    s.click("app#1396");
    assert_eq!(s.said(), format!("Copied {second}"));
    s.click("app#1396");
    assert!(s.said().contains(&format!("asked for {second}")), "{}", s.said());
    // With the keyboard, from an event, which leads nowhere.
    let mut s = start(no_clipboard);
    s.press("tab y");
    assert!(s.said().contains("Choose a link"), "{}", s.said());
    s.press("enter down y");
    assert!(s.said().contains(&format!("given {first}")), "{}", s.said());
    s.press("enter");
    assert!(s.said().contains(&format!("asked for {first}")), "{}", s.said());
}

/// Several things that an item waits for leave room for its title.
#[test]
fn what_blocks_an_item_is_brief_in_a_list() {
    let repo = plan();
    let link = |n: u32| format!("  - link: {{url: 'https://github.com/acme/app/issues/{n}', what: a long story}}\n");
    let title = "A title that is long enough to have been cut short by all of that";
    let set = |status: &str, requires: &str| {
        let front = format!("title: {title}\nkind: task\nstatus: {status}\nrequires:\n{requires}");
        repo.item("T00006", &front, "");
    };
    let sees = |text: &str| {
        let mut s = main(&repo);
        s.press("3").sees(title).sees(text);
    };
    set("todo", &link(1));
    sees("blocked by github:acme/app#1 \"a long story\"");
    set("todo", &(link(1) + &link(2)));
    sees("blocked by 2 links");
    set("in-progress", &(link(1) + &link(2)));
    sees("waiting for 2 links");
    let late = "  - event: {what: parts, expected: 2020-01-01}\n";
    set(
        "todo",
        &format!("  - T00004\n{}{late}  - hold: {{why: money}}\n", link(1)),
    );
    sees("blocked by T00004, 1 link, 1 event, 1 hold (1 late)");
}

#[test]
fn colon_goes_to_an_id() {
    let repo = plan();
    let mut s = main(&repo);
    s.press(":").say("4").press("enter").sees("T00004 — task");
    s.press(":").say("99").press("enter");
    assert!(s.said().contains("No item T00099"));
    s.press("escape").sees("T00004 — task");
}

#[test]
fn colon_goes_to_words_from_an_item() {
    let repo = plan();
    repo.item(
        "T00006",
        "title: Reconcile ids\nkind: task\nstatus: todo",
        "\nAfter a rebase.\n",
    );
    let mut s = main(&repo);
    s.press(":")
        .say("rebas")
        .sees("T00006  Reconcile ids")
        .press("enter")
        .sees("T00006 — task")
        .press("escape");
    s.press(":")
        .say("reconsile")
        .sees("T00006  Reconcile ids")
        .press("enter")
        .sees("T00006 — task");
    s.press(":").press("enter").sees("T00006 — task"); // nothing typed, nothing done
}

#[test]
fn the_mouse_chooses_opens_and_scrolls() {
    let repo = plan();
    let mut s = main(&repo);
    s.click("Outline").sees("▾");
    s.click("T00004  Sub");
    assert_eq!(s.current(), "T00004");
    s.click("T00004  Sub").sees("T00004 — task");
    s.press("escape").click("Keys").sees("open the selected item");
    s.mouse(MouseEventKind::ScrollDown, (80, 25)).press("escape");
    let mut doc = open(&repo, "T00002");
    doc.click("the design").misses("Intro.");
    for _ in 0..40 {
        doc.mouse(MouseEventKind::ScrollUp, (80, 20));
    }
    doc.sees("Intro.");
}

fn flat(many: usize) -> Repo {
    let repo = Repo::new();
    (1..=many).for_each(|n| drop(repo.task(&format!("T{n:05X}"))));
    repo
}

/// In a narrow window the list on the left is narrower, and the wheel turns the one that's under it.
#[test]
fn the_wheel_turns_the_list_its_over() {
    let repo = flat(60);
    let mut s = Screen::with(&repo.plan(), &Arc::new(Env::default()), (60, 20));
    s.press("4");
    let first = s.current();
    for _ in 0..5 {
        s.mouse(MouseEventKind::ScrollDown, (5, 10));
    }
    assert_eq!(s.current(), first, "that's over the facets");
    for _ in 0..5 {
        s.mouse(MouseEventKind::ScrollDown, (25, 10));
    }
    assert_ne!(s.current(), first);
}

/// When the item chosen goes, the one that took its place is chosen, not the first of all.
#[test]
fn a_list_stays_about_where_it_was() {
    let repo = flat(30);
    let mut s = main(&repo);
    s.press("4").press("down down down down down");
    let (there, next) = (s.current(), "T00007");
    assert_eq!(there, "T00006");
    s.press("/").say("-id:T00006").press("enter");
    assert_eq!(s.current(), next);
    s.press("end")
        .press("/ ctrl+u")
        .say("id:T00001 or id:T00002")
        .press("enter");
    assert_eq!(s.current(), "T00002", "the last, when there are fewer");
}

#[test]
fn opens_at_an_item_or_a_root() {
    let repo = plan();
    open(&repo, "T00004")
        .sees("T00004 — task")
        .press("escape")
        .sees("Whole plan");
    let mut s = Screen::at(&repo.plan(), Some("T00003"), None);
    s.press("3").sees("T00004  Sub").misses("T00002  First").sees("T00003");
    s.press("Z").sees("T00002  First").sees("Whole plan");
}

#[test]
fn z_shows_only_what_is_under_an_item() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("3 down down");
    assert_eq!(s.current(), "T00003");
    s.press("z").sees("T00004  Sub").misses("T00002  First");
    s.press("Z").press("3 end");
    let last = s.current();
    s.press("z"); // nothing is under it
    assert!(s.said().contains(&last), "{}", s.said());
    s.press("Z").sees("T00002  First");
}

#[test]
fn every_view_keeps_to_what_is_under_the_item() {
    let repo = plan();
    repo.write(".plan/people.yml", "ana:\n  name: Ana\n");
    for (id, title) in [("T00006", "Apart"), ("T00007", "Elsewhere?")] {
        let kind = if id == "T00006" { "task" } else { "decision" };
        let body = "\nSee [the design](../../../docs/design.md#part-1).\n";
        repo.item(
            id,
            &format!("title: {title}\nkind: {kind}\nstatus: todo\nowner: ana\nestimate: {{total: 1d}}"),
            body,
        );
    }
    let env = env(Some("ana"));
    let mut all = Screen::with(&repo.plan(), &env, (160, 50));
    let app = App::new(Loaded::load(&repo.plan(), &env), DARK, Some("T00001".into()), None);
    let mut under = Screen::started(app, (160, 50));
    for (key, title) in [
        ("1", "Apart"),
        ("2", "Apart"),
        ("3", "Apart"),
        ("4", "Apart"),
        ("g k", "Apart"),
        ("6", "Apart"),
        ("7", "Elsewhere?"),
    ] {
        all.press(key).sees(title);
        under.press(key).misses(title);
    }
    all.press("g v end").sees("Part 1");
}

// -- the outline ------------------------------------------------------------------------------------

#[test]
fn the_outline_folds() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("3")
        .sees("T00004  Sub")
        .press("home space")
        .misses("T00002  First")
        .sees("▸");
    s.press("space").sees("T00002  First").sees("T00004  Sub");
    s.press("down down left")
        .misses("T00004  Sub")
        .sees("T00003  Second")
        .press("right")
        .sees("T00004  Sub");
    s.press("down shift+left");
    assert_eq!(s.current(), "T00003");
    s.press("home shift+space")
        .misses("T00003  Second")
        .press("shift+space")
        .sees("T00004  Sub");
}

#[test]
fn the_outline_keeps_its_place_when_files_change() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("3 down down");
    assert_eq!(s.current(), "T00003");
    repo.item("T00000", "title: Earlier\nkind: milestone\nstatus: todo", "");
    s.app.changed([place("T00000").replace(".plan/", "")]);
    s.settle();
    s.sees("Earlier");
    assert_eq!(s.current(), "T00003");
}

#[test]
fn finished_items_can_be_hidden() {
    let repo = plan();
    repo.item("T00006", "title: Finished\nkind: task\nstatus: done", "");
    let mut s = main(&repo);
    s.press("3")
        .sees("Finished")
        .press(".")
        .misses("Finished")
        .sees("T00002  First")
        .press(".")
        .sees("Finished");
}

/// A finished branch starts folded, wherever it is in the tree; `,` opens them all, and then folds them all again,
/// forgetting which you'd opened. The cursor, folded away, goes to the nearest row above it that's left.
#[test]
fn finished_branches_fold() {
    let repo = plan();
    swap(&repo, "T00002", "status: todo", "status: done");
    repo.item("T00006", "title: Piece\nkind: task\nstatus: done\nparent: T00002", "");
    repo.item("T00007", "title: Done goal\nkind: milestone\nstatus: done", "");
    repo.item(
        "T00008",
        "title: Done part\nkind: task\nstatus: done\nparent: T00007",
        "",
    );
    // What was dropped can have open work under it, which is never folded away.
    repo.item("T00009", "title: Given up\nkind: task\nstatus: dropped", "");
    repo.item(
        "T0000A",
        "title: Still to do\nkind: task\nstatus: todo\nparent: T00009",
        "",
    );
    sound(&repo);
    let mut s = main(&repo);
    s.press("3")
        .sees("T00002  First")
        .sees("T00007  Done goal")
        .sees("T00004  Sub")
        .sees("T0000A  Still to do")
        .misses("Piece")
        .misses("Done part");
    s.press("end up up space")
        .sees("Done part")
        .press(",")
        .sees("Piece")
        .sees("Done part");
    s.press(",").misses("Piece").misses("Done part");

    s.press(", home down down");
    assert_eq!(s.current(), "T00006");
    s.press(",").misses("Piece");
    assert_eq!(s.current(), "T00002");
}

/// Folding them is a setting, and on unless it says otherwise.
#[test]
fn finished_branches_fold_as_the_settings_say() {
    let repo = plan();
    repo.item("T00007", "title: Done goal\nkind: milestone\nstatus: done", "");
    repo.item(
        "T00008",
        "title: Done part\nkind: task\nstatus: done\nparent: T00007",
        "",
    );
    let mine = repo.path("mine.yml");
    fs::write(&mine, "tui: {opening_tab: outline, fold_done: false}\n").unwrap();
    let env = Arc::new(Env {
        config: Some(mine),
        ..Env::default()
    });
    let mut s = Screen::with(&repo.plan(), &env, (160, 50));
    s.sees("T00008  Done part").press(",").misses("Done part");
}

// -- search and browse ------------------------------------------------------------------------------

#[test]
fn a_search_filters_every_view() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("/")
        .say("kind:dec")
        .sees("decision")
        .press("tab")
        .sees("kind:decision")
        .sees("1 item match");
    s.press("enter").press("4").sees("T00005").misses("T00002  First");
    s.press("3").sees("T00001").sees("T00005").misses("T00002  First"); // what it's in, for context
    s.press("/ ctrl+u enter").sees("T00002  First");
}

#[test]
fn completions_list_every_choice() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("/")
        .say("-kind:")
        .sees("milestone")
        .sees("task")
        .press("down down tab")
        .sees("-kind:decision");
    s.say(" sta")
        .press("tab")
        .sees("-kind:decision status:")
        .sees("in-progress")
        .sees("dropped")
        .sees("open");
}

#[test]
fn a_bad_search_is_not_used() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("/").say("(label:x").press("enter").sees("never closed");
    s.press("escape").press("3").sees("T00002  First");
    s.press("/")
        .say("kind:")
        .sees("tab picks")
        .misses("must be one of")
        .press("enter")
        .sees("must be one of");
}

#[test]
fn facets_add_and_take_out_terms() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("4")
        .sees("Labels")
        .sees("Status")
        .sees("Kind")
        .misses("in-progress");
    s.sees("5 items match")
        .press("tab end enter")
        .sees("1 item matches")
        .sees("kind:decision");
    s.sees("T00005").misses("T00002  First").misses("milestone  "); // counted from what the search leaves
    s.press("enter").sees("5 items match");
}

// -- the Gantt, the steps, coverage -----------------------------------------------------------------

#[test]
fn the_gantt_reaches_a_due_date_and_is_set_by_keys() {
    let repo = plan();
    let due = jiff::ZonedDateTime::now()
        .date()
        .checked_add(jiff::Span::new().days(90))
        .unwrap();
    swap(&repo, "T00001", "status: todo", &format!("status: todo\ndue: {due}"));
    let mut s = main(&repo);
    s.press("6").sees("◆").sees("1 worker").sees("workers");
    let on_chart = |s: &Screen| s.lines()[usize::from(s.find("T00001").unwrap().1)].contains('◆');
    s.press("-");
    assert!(on_chart(&s), "{}", s.text());
    s.press("+ right right right right right right right right");
    assert!(on_chart(&s), "{}", s.text());
    s.press("left left left left left left left left");
    s.press("W").answer("0");
    assert_eq!(
        s.app.messages().next_back().unwrap().0,
        MessageLevel::Warning,
        "{}",
        s.text()
    );
    s.press("escape ctrl+d");
    s.press("W")
        .answer("7")
        .sees("7 workers")
        .press("W")
        .answer("all")
        .misses("7 workers")
        .misses("1 worker");
    let before = s.text();
    s.press("+");
    assert_ne!(before, s.text());
    s.press("-");
    assert_eq!(before, s.text());
}

#[test]
fn a_due_date_never_hides_a_one_day_bar() {
    let repo = plan();
    let today = hark_core::format::units::WorkWeek::default().first_day(jiff::ZonedDateTime::now().date());
    swap(
        &repo,
        "T00002",
        "estimate: {total: 2d}",
        &format!("estimate: {{total: 1d}}\ndue: {today}"),
    );
    let mut s = main(&repo);
    s.press("6");
    let row = |s: &Screen| s.lines()[usize::from(s.find("T00002").unwrap().1)].clone();
    assert!(row(&s).contains("█◆"), "{}", s.text());
    s.press("-");
    assert!(row(&s).contains('◆') && !row(&s).contains('█'), "{}", s.text());
    let at = row(&s).chars().position(|c| c == '◆').unwrap();
    let cell = s.buffer[(u16::try_from(at).unwrap(), s.find("T00002").unwrap().1)].clone();
    assert!(cell.bg != s.buffer[(u16::try_from(at + 3).unwrap(), 30)].bg || cell.modifier.contains(Modifier::REVERSED)); // filled, as the bar is
}

/// The chart starts today, so what was due before that is at its edge, and says when it was.
#[test]
fn whats_overdue_is_at_the_edge_of_the_chart() {
    let repo = plan();
    swap(
        &repo,
        "T00002",
        "estimate: {total: 2d}",
        "estimate: {total: 2d}\ndue: 2020-02-03",
    );
    let mut s = main(&repo);
    s.press("6");
    let row = |s: &Screen| s.lines()[usize::from(s.find("T00002").unwrap().1)].clone();
    assert!(
        row(&s).contains('◀') && row(&s).contains("█ due 2020-02-03"),
        "{}",
        s.text()
    );
    assert!(!row(&s).contains('◆'), "{}", s.text());
}

/// What's chosen can still be refused, and then what was typed isn't lost.
#[cfg(unix)]
#[test]
fn a_refused_choice_leaves_its_dialog_open() {
    use std::os::unix::fs::PermissionsExt;
    let repo = people();
    let can_write = |mode| {
        let folder = repo.path(".plan/tasks/000");
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let mut s = open(&repo, "T00003");
    for (key, asks) in [("o enter", "Owner of T00003"), ("a", "Assignees of T00003")] {
        s.press(key).press("ctrl+u").say("ana");
        can_write(0o555);
        s.press("enter").sees(asks).sees("ana");
        can_write(0o755);
        s.press("enter").misses(asks);
    }
    let front = repo.read(&place("T00003"));
    assert!(
        front.contains("owner: ana") && front.contains("assignees: [ana]"),
        "{front}"
    );
}

/// What an edit takes out of the search makes way for the next that's in it, not for what it was under.
#[test]
fn the_cursor_goes_on_when_an_edit_leaves_the_search() {
    let repo = Repo::new();
    repo.write(".plan/people.yml", "ana:\nbo:\n");
    for (id, kind, under) in [
        ("T00001", "milestone", ""),
        ("T00002", "task", "\nparent: T00001"),
        ("T00003", "task", "\nparent: T00001"),
        ("T00004", "milestone", "\nassignees: [ana]"),
        ("T00005", "task", "\nparent: T00004"),
    ] {
        repo.item(id, &format!("title: I {id}\nkind: {kind}\nstatus: todo{under}"), "");
    }
    for view in ["3", "4", "6"] {
        let mut s = main(&repo);
        s.press("/")
            .say("kind:task assignee:none is:open")
            .press("enter")
            .press(view);
        while s.current() != "T00002" {
            s.press("down");
        }
        for next in ["T00003", "T00005"] {
            s.press("a").say("bo").press("enter");
            assert_eq!(s.current(), next, "{view}: {}", s.text());
        }
        // With none after it, the last before; undone, for the next view.
        s.press("u").press("u");
        while s.current() != "T00005" {
            s.press("down");
        }
        s.press("a").say("bo").press("enter");
        assert_eq!(s.current(), "T00003", "{view}: {}", s.text());
        s.press("u");
    }
}

/// What's above it counts the work of what was searched for, shown or not, and nothing that's only there for context.
#[test]
fn the_gantts_finish_is_of_what_was_searched_for() {
    let repo = Repo::new();
    let task = |id: &str, more: &str| {
        repo.item(id, &format!("title: I {id}\nkind: task\nstatus: todo\n{more}"), "");
    };
    repo.item("T00001", "title: M\nkind: milestone\nstatus: todo", "");
    task("T00002", "parent: T00001\nestimate: {total: 2d}");
    task("T00003", "parent: T00001");
    task("T00004", "parent: T00003\nestimate: {total: 3d}\nlabels: [ink]");
    let finish = |search: &str| {
        let mut s = main(&repo);
        if !search.is_empty() {
            s.press("/").say(search).press("enter");
        }
        s.press("6");
        let line = s
            .lines()
            .into_iter()
            .find(|l| l.contains("finishes "))
            .unwrap_or_else(|| panic!("{}", s.text()));
        line.split("finishes ")
            .nth(1)
            .unwrap()
            .split("  ")
            .next()
            .unwrap()
            .trim()
            .to_owned()
    };
    let all = finish("");
    assert!(all.ends_with(", 1w from now, for 1w of work"), "{all}");
    assert_eq!(finish("kind:milestone"), all);
    assert_eq!(finish("id:T00003"), finish("label:ink"));
    let one = finish("label:ink");
    assert!(one.contains("for 3d of work among the rest of the plan"), "{one}");
    let one = finish("id:T00002");
    assert!(one.contains(", 2d from now, for 2d of work among"), "{one}");
}

/// "Feb 0" isn't a day, and "Feb 1" is another one.
#[test]
fn the_gantts_dates_are_whole_or_left_out() {
    let repo = Repo::new();
    repo.item(
        "T00001",
        "title: Long\nkind: task\nstatus: todo\nestimate: {total: 40w}",
        "",
    );
    for width in 100..112 {
        let mut s = Screen::with(&repo.plan(), &screen::env(None), (width, 20));
        s.press("6");
        let lines = s.lines();
        let axis = lines.iter().find(|l| l.contains("today")).unwrap();
        let words: Vec<&str> = axis.split_whitespace().skip_while(|w| *w != "today").skip(1).collect();
        assert!(words.len() > 4, "{axis}");
        assert!(
            words
                .chunks(2)
                .all(|d| d.len() == 2 && d[0].len() == 3 && d[1].len() == 2),
            "{width}: {axis}"
        );
    }
}

#[test]
fn at_risk_is_the_same_whatever_the_gantt_is_set_to() {
    let repo = plan();
    let due = jiff::ZonedDateTime::now()
        .date()
        .checked_add(jiff::Span::new().days(16))
        .unwrap();
    // Two of two weeks each: one person can't do both in time, and two could.
    swap(
        &repo,
        "T00002",
        "estimate: {total: 2d}",
        &format!("estimate: {{total: 2w}}\ndue: {due}"),
    );
    swap(&repo, "T00003", "\nrequires: [T00002]", "");
    swap(&repo, "T00003", "\n- Requires: [T00002: First](T00002-x.md)", "");
    swap(
        &repo,
        "T00004",
        "status: todo",
        &format!("status: todo\nestimate: {{total: 2w}}\ndue: {due}"),
    );
    let mut s = main(&repo);
    s.press("2")
        .sees("Overdue or at risk (1)")
        .press("6 W")
        .answer("all")
        .press("2")
        .sees("Overdue or at risk (1)");
}

#[test]
fn the_steps_cursor_is_always_on_an_item() {
    let repo = plan();
    repo.run(&["require", "--on", "T2", "T4"]).fine(); // a second step
    let mut s = main(&repo);
    s.press("g k").sees("Step 1").sees("Step 2");
    for key in [
        "down", "down", "down", "right", "down", "end", "right", "left", "pagedown", "right", "home", "up",
    ] {
        s.press(key);
        assert!(!s.current().is_empty(), "{key}");
    }
}

#[test]
fn coverage_counts_items_and_reads_the_archive() {
    let repo = plan();
    swap(
        &repo,
        "T00002",
        "## Links\n",
        "Again: [it](../../../docs/design.md#part-2).\n\n## Links\n",
    );
    repo.write(
        ".plan/archive/000/T00050-old.md",
        "---\nid: T00050\ntitle: Old\nkind: task\nstatus: done\n---\n\n# T00050: Old\n\n[d](../../../docs/design.md#part-3)\n",
    );
    let mut s = main(&repo);
    s.press("g v").sees("docs/design.md");
    let count = |s: &Screen, part: &str| {
        let line = s.lines()[usize::from(s.find(part).unwrap().1)].clone();
        line.split('│')
            .next()
            .unwrap()
            .split_whitespace()
            .last()
            .unwrap()
            .to_owned()
    };
    assert_eq!(
        (count(&s, "Part 2"), count(&s, "Part 3")),
        ("1".to_owned(), "1".to_owned())
    );
    s.press("down down down").sees("T00002  First");
    s.press("tab enter").sees("T00002 — task");
}

// -- changes ----------------------------------------------------------------------------------------

#[test]
fn status_from_the_keyboard() {
    let repo = plan();
    let mut s = open(&repo, "T00002");
    s.press("s").sees("Status of T00002").press("down enter");
    assert!(repo.read(&place("T00002")).contains("status: in-progress"));
    assert_eq!(s.app.plan().get("T00002").unwrap().status, Status::InProgress);
}

#[test]
fn a_refused_change_writes_nothing() {
    let repo = plan();
    let before = repo.files();
    let mut s = open(&repo, "T00002");
    s.press("r")
        .say("T00003")
        .press("enter")
        .sees("cycle")
        .sees("T00002 requires"); // and the dialog is still there
    assert_eq!(repo.files(), before);
}

#[test]
fn estimate_and_due() {
    let repo = plan();
    let mut s = open(&repo, "T00002");
    s.press("p").answer("3d/1d").press("d").answer("2027-02-26");
    let text = repo.read(&place("T00002"));
    assert!(
        text.contains("estimate: {total: 3d, remaining: 1d}") && text.contains("due: 2027-02-26"),
        "{text}"
    );
    s.press("p").answer("/4h");
    assert!(
        repo.read(&place("T00002"))
            .contains("estimate: {total: 3d, remaining: 4h}")
    );
    s.press("p").answer("").press("d").answer("");
    let text = repo.read(&place("T00002"));
    assert!(!text.contains("estimate:") && !text.contains("due:"), "{text}");
}

#[test]
fn dropping_records_why() {
    let repo = plan();
    open(&repo, "T00004").press("x").say("not needed").press("enter");
    let text = repo.read(&place("T00004"));
    assert!(
        text.contains("status: dropped") && text.contains("not needed"),
        "{text}"
    );
}

#[test]
fn a_new_item_goes_under_this_one() {
    let repo = plan();
    open(&repo, "T00001")
        .press("n")
        .say("Third")
        .press("enter")
        .sees("T00006 — task")
        .sees("Third");
    let made = fs::read_to_string(repo.plan().join("tasks/000/T00006-third.md")).unwrap();
    assert!(made.contains("parent: T00001"), "{made}");
}

/// Shift-N makes one under nothing, wherever the cursor is, and whatever's shown.
#[test]
fn a_new_item_goes_at_the_top() {
    let repo = plan();
    let mut s = open(&repo, "T00004");
    s.press("N")
        .say("Apart")
        .press("enter")
        .sees("T00006 — task")
        .sees("Apart");
    let made = fs::read_to_string(repo.plan().join("tasks/000/T00006-apart.md")).unwrap();
    assert!(!made.contains("parent:"), "{made}");
    let mut s = main(&repo);
    s.press("3 down z N")
        .say("Also apart")
        .press("enter")
        .sees("T00007 — task");
    let made = fs::read_to_string(repo.plan().join("tasks/000/T00007-also-apart.md")).unwrap();
    assert!(!made.contains("parent:"), "{made}");
}

/// The plan, with labels in groups: a type that every item has, and an area that some do.
fn grouped() -> Repo {
    let repo = plan();
    repo.write(
        ".plan/config.yml",
        "random_length: 0\nlabel_groups:\n  type: {labels: [bug, feature, chore], required: true}\n  area: [cli, tui]\n",
    );
    repo.item(
        "T00006",
        "title: Grouped\nkind: task\nstatus: todo\nlabels: [bug, io]",
        "",
    );
    repo
}

#[test]
fn a_new_item_takes_a_label_from_each_group() {
    let repo = grouped();
    let mut s = open(&repo, "T00001");
    s.press("n").say("Typed").sees("Type").sees("pick one").sees("Area");
    // A required group has no none, and the item isn't made without it.
    s.press("tab tab tab tab tab tab")
        .press("enter")
        .sees("Pick its type")
        .sees("New item");
    s.press("right").press("f").press("tab right").press("tab").say("extra");
    s.press("ctrl+s").sees("T00007 — task");
    let made = fs::read_to_string(repo.plan().join("tasks/000/T00007-typed.md")).unwrap();
    assert!(made.contains("labels: [feature, cli, extra]"), "{made}");

    // A milestone needs none, and a task does again.
    let mut s = open(&repo, "T00001");
    s.press("n")
        .say("Version")
        .sees("pick one")
        .press("tab m")
        .misses("pick one");
    s.press("t")
        .sees("pick one")
        .press("m ctrl+s")
        .sees("T00008 — milestone");

    // Two from one group, one picked and one typed, is refused, and the form stays.
    let mut s = open(&repo, "T00001");
    s.press("n")
        .say("Twice")
        .press("tab tab tab tab tab tab right tab tab")
        .say("chore");
    s.press("ctrl+s")
        .sees("bug and chore are both from type")
        .sees("New item");
}

#[test]
fn an_items_labels_are_chosen_by_group() {
    let repo = grouped();
    let mut s = open(&repo, "T00006");
    s.press("l").sees("Labels for T00006").sees("Others").sees("io");
    s.press("right tab right enter").misses("Labels for T00006");
    let text = fs::read_to_string(repo.plan().join("tasks/000/T00006-x.md")).unwrap();
    assert!(text.contains("labels: [io, feature, cli]"), "{text}");

    // None takes a label out of a group that isn't required; what's typed is the rest.
    s.press("l").press("tab left tab ctrl+u").say("net").press("enter");
    let text = fs::read_to_string(repo.plan().join("tasks/000/T00006-x.md")).unwrap();
    assert!(text.contains("labels: [feature, net]"), "{text}");

    // Without groups, labels are typed, as they always were.
    repo.write(".plan/config.yml", "random_length: 0\n");
    let mut s = open(&repo, "T00006");
    s.press("l").sees("Separated by spaces.").misses("Others");
}

#[test]
fn a_new_item_with_everything_known() {
    let repo = plan();
    repo.write(".plan/people.yml", "sam: {name: Sam, emails: [sam@example.com]}\n");
    let mut s = open(&repo, "T00001");
    s.press("n")
        .say("Whole")
        .press("tab right")
        .sees("milestone")
        .press("left tab tab");
    s.say("xl").press("tab");
    s.say("3d")
        .press("tab")
        .say("2031-02-03")
        .press("tab")
        .say("io, net")
        .press("tab")
        .say("T00002")
        .press("tab")
        .say("sam")
        .press("tab");
    s.say("nobody").press("ctrl+s").sees("nobody").sees("New item"); // refused, and all of it still there
    s.press("ctrl+u").say("sam").press("ctrl+s").sees("T00006 — task");
    let text = fs::read_to_string(repo.plan().join("tasks/000/T00006-whole.md")).unwrap();
    for line in [
        "parent: T00001",
        "labels: [io, net]",
        "requires:\n  - T00002\n",
        "impact: XL",
        "estimate: {total: 3d}",
        "due: 2031-02-03",
        "assignees: [sam]",
        "owner: sam",
    ] {
        assert!(text.contains(line), "no {line} in {text}");
    }
}

#[test]
fn impact_is_picked_and_shown() {
    let repo = plan();
    let mut s = open(&repo, "T00002");
    // With none it starts in the middle, so each is a press or two away.
    // Leaving changes nothing.
    s.press("i")
        .sees("Impact of T00002")
        .press("escape")
        .misses("Impact of");
    assert!(!repo.read(&place("T00002")).contains("impact"));
    s.press("i")
        .sees("Impact of T00002")
        .press("down down enter")
        .sees("impact XS");
    assert!(repo.read(&place("T00002")).contains("impact: XS\n"));
    // On what it has, if it has one.
    s.press("i up enter").sees("impact S").press("u").sees("impact XS");
    s.press("i down enter").misses("impact XS");
    assert!(!repo.read(&place("T00002")).contains("impact"));
    s.press("i up up enter").press("escape").press("3").sees("impact XL");

    // Where there's no room for both, it's left out before the estimate.
    repo.run(&["title", "T00002", "The very first thing to do of them all"])
        .fine();
    let mut narrow = Screen::with(&repo.plan(), &env(None), (62, 24));
    narrow.press("3").sees("T00002").sees("2d/2d").misses("impact");
}

#[test]
fn choosing_a_parent_by_words() {
    let repo = plan();
    repo.item("T00006", "title: Ship the beta\nkind: milestone\nstatus: todo", "");
    repo.item("T00007", "title: Ship the alpha\nkind: milestone\nstatus: done", "");
    let mut s = open(&repo, "T00004");
    s.press("n")
        .say("Docs")
        .press("tab tab")
        .sees("T00006  Ship the beta")
        .misses("Ship the alpha")
        .misses("Which way?");
    s.say("ship")
        .sees("T00006  Ship the beta")
        .sees("T00007  Ship the alpha")
        .press("enter")
        .sees("T00006  Ship the beta");
    s.press("enter").sees("T00008 — task");
    assert!(
        fs::read_to_string(repo.plan().join("tasks/000/T00008-docs.md"))
            .unwrap()
            .contains("parent: T00006")
    );
}

#[test]
fn moving_never_offers_what_is_inside() {
    let repo = plan();
    let mut s = open(&repo, "T00003");
    s.press("m").sees("Move T00003 under");
    let (from, to) = (s.find("Move T00003 under").unwrap().1, s.find("↑↓ choose").unwrap().1);
    let dialog = s.lines()[usize::from(from) + 1..usize::from(to)].join("\n");
    assert!(dialog.contains("T00001") && !dialog.contains("T00004"), "{dialog}");
    s.press("ctrl+u enter");
    assert!(s.app.plan().get("T00003").unwrap().parent.is_none());
    sound(&repo);
}

/// From the outline, where what's moved is seen to go there.
#[test]
fn an_item_moves_under_the_one_chosen() {
    let repo = plan();
    let before = repo.files();
    let mut s = main(&repo);
    s.press("3");
    while s.current() != "T00004" {
        let was = s.current();
        s.press("down");
        assert_ne!(s.current(), was, "T00004 isn't there:\n{}", s.text());
    }
    s.press("m").sees("Move T00004 under which item?");
    s.press("ctrl+u")
        .say("first")
        .press("enter")
        .misses("under which item?");
    assert!(
        repo.read(&place("T00004")).contains("\nparent: T00002\n"),
        "{}",
        repo.read(&place("T00004"))
    );
    let row = |s: &Screen, id: &str| s.find(id).unwrap();
    assert_eq!(row(&s, "T00004").1, row(&s, "T00002").1 + 1, "{}", s.text());
    assert!(row(&s, "T00004").0 > row(&s, "T00002").0, "{}", s.text());
    assert_eq!(s.current(), "T00004");
    sound(&repo);
    s.press("u");
    assert!(repo.files() == before, "it's all as it was");
}

/// One at a time, unlike the others: naming another takes the first's place, and naming nobody clears it.
#[test]
fn an_owner_and_watchers_are_chosen_on_the_people_of_an_item() {
    let repo = people();
    let mut s = open(&repo, "T00003");
    let line = |repo: &Repo, field: &str| -> Option<String> {
        let text = repo.read(&place("T00003"));
        text.lines().find(|l| l.starts_with(field)).map(str::to_owned)
    };
    s.press("o")
        .sees("Owner: nobody")
        .press("enter")
        .sees("Owner of T00003");
    s.say("ana").press("enter").misses("Owner of T00003");
    assert_eq!(line(&repo, "owner").as_deref(), Some("owner: ana"));
    s.press("o").sees("Owner: ana").press("enter");
    s.press("ctrl+u").say("meg").press("enter");
    assert_eq!(line(&repo, "owner").as_deref(), Some("owner: meg"));
    s.press("o enter").press("ctrl+u enter");
    assert_eq!(line(&repo, "owner"), None);
    s.press("o")
        .sees("Watchers: nobody")
        .press("down down enter")
        .sees("Watchers of T00003");
    s.say("ana meg").press("enter");
    assert_eq!(line(&repo, "watchers").as_deref(), Some("watchers: [ana, meg]"));
    assert_eq!((line(&repo, "owner"), line(&repo, "assignees")), (None, None));
    s.press("o").press("down down enter").press("ctrl+u enter");
    assert_eq!(line(&repo, "watchers"), None);
    sound(&repo);
}

#[test]
fn a_new_title_offers_to_change_links() {
    let repo = plan();
    swap(&repo, "T00003", "[the first]", "[T00002: First]");
    let mut s = open(&repo, "T00002");
    s.press("t")
        .answer("Primary")
        .sees("Update the links in T00003 too?")
        .press("y");
    assert_eq!(s.app.plan().get("T00002").unwrap().title, "Primary");
    assert!(
        repo.read(&place("T00003"))
            .contains("After [T00002: Primary](T00002-x.md)"),
        "{}",
        repo.read(&place("T00003"))
    );
}

/// The two questions are one form: leaving the second leaves everything as it was.
#[test]
fn escape_at_a_new_titles_links_changes_nothing() {
    let repo = plan();
    swap(&repo, "T00003", "[the first]", "[T00002: First]");
    let before = repo.files();
    let mut s = open(&repo, "T00002");
    s.press("t")
        .answer("Primary")
        .sees("Update the links in T00003 too?")
        .sees("escape cancels")
        .press("escape")
        .misses("Update the links")
        .sees("Nothing changed.");
    assert_eq!(repo.files(), before);

    s.press("t").answer("Primary").press("n");
    assert_eq!(s.app.plan().get("T00002").unwrap().title, "Primary");
    assert!(repo.read(&place("T00003")).contains("[T00002: First]"));
}

#[test]
fn leaving_a_form_asks_before_losing_whats_typed() {
    let repo = people();
    let before = repo.files();
    let mut s = open(&repo, "T00002");
    s.press("n").sees("New item").press("escape").misses("New item"); // nothing to lose
    s.press("n")
        .say("Half a title")
        .press("escape")
        .sees("Close without creating it?")
        .press("enter")
        .sees("Half a title")
        .press("ctrl+q")
        .sees("Quit without saving?")
        .press("n")
        .press("escape y")
        .misses("New item");
    assert!(!s.app.is_over());

    s.press("ctrl+p")
        .say("add a person")
        .press("enter")
        .sees("Add a person");
    s.press("escape").misses("Add a person");
    s.press("ctrl+p")
        .say("add a person")
        .press("enter")
        .say("zoe")
        .press("escape")
        .sees("Close without saving?")
        .press("escape")
        .sees("zoe")
        .press("escape y")
        .misses("Add a person");
    assert_eq!(repo.files(), before);
}

/// Several decisions to answer are one form too.
#[test]
fn leaving_the_second_decision_asks_before_losing_the_first() {
    let repo = plan();
    repo.run(&["new", "Which color?", "--decision", "--parent", "T00001"])
        .fine();
    let before = repo.files();
    let mut s = open(&repo, "T00001");
    s.press("s end enter")
        .sees("Decision 1 of 2")
        .say("Left")
        .press("enter")
        .sees("Decision 2 of 2")
        .press("escape")
        .sees("Your answers so far will be lost")
        .press("enter")
        .sees("Decision 2 of 2")
        .press("escape y")
        .misses("Decision 2 of 2")
        .sees("Nothing changed.");
    assert_eq!(repo.files(), before);
}

#[test]
fn a_title_changed_elsewhere_meanwhile_is_kept() {
    let repo = plan();
    let mut s = open(&repo, "T00002");
    s.press("t");
    repo.run(&["title", "T00002", "Theirs"]).fine();
    s.answer("Mine").sees("Mine");
    assert!(
        s.said()
            .contains("someone changed the title of T00002 meanwhile, to 'Theirs'"),
        "{}",
        s.said()
    );
    assert!(repo.read(&place("T00002")).contains("title: Theirs"));
}

#[test]
fn requirements_labels_and_moves() {
    let repo = plan();
    let mut s = open(&repo, "T00003");
    s.press("R").sees("Remove a requirement from T00003").press("enter");
    assert!(s.app.plan().get("T00003").unwrap().requires.is_empty());
    s.press("l").answer("io  net");
    assert!(repo.read(&place("T00003")).contains("labels: [io, net]"));
    s.press("l").answer("net");
    assert!(repo.read(&place("T00003")).contains("labels: [net]"));
    s.press("R");
    assert!(s.said().contains("requires nothing"));
    s.press("r").say("T00002").press("enter");
    assert!(repo.read(&place("T00003")).contains("requires:\n  - T00002\n"));
    sound(&repo);
}

#[test]
fn events_and_holds() {
    let repo = plan();
    let mut s = open(&repo, "T00003");
    s.press("r").say("event the parts, by post 2099-03-03").press("enter");
    let event = "  - event:\n      what: \"the parts, by post\"\n      expected: 2099-03-03\n";
    assert!(repo.read(&place("T00003")).contains(event));
    s.sees("expected 2099-03-03");
    s.press("r").say("hold no budget").press("enter");
    assert!(
        repo.read(&place("T00003"))
            .contains("  - hold:\n      why: \"no budget\"\n")
    );
    s.press("r").say("hold").press("enter");
    assert!(s.said().contains("say what the hold is for"), "{}", s.said());
    s.press("escape");
    s.press("R").sees("event \"the parts, by post\"");
    s.press("down").press("down").press("enter");
    let text = repo.read(&place("T00003"));
    assert!(text.contains(event) != text.contains("- hold:"), "{text}");
    sound(&repo);
}

#[test]
fn rewriting_files_is_told() {
    let repo = plan();
    let mut s = main(&repo);
    assert!(!s.said().contains("a line of its own"));
    let text = repo.read(&place("T00003"));
    let old = text.replace("requires: [T00002]", "requires: [ T00002 ]");
    repo.write(&place("T00003"), &old);
    s.app.changed([place("T00003").replace(".plan/", "")]);
    s.settle();
    assert!(
        s.said()
            .contains("hark gave each entry of 'requires' a line of its own in 1 file."),
        "{}",
        s.said()
    );
    assert!(repo.read(&place("T00003")).contains("requires:\n  - T00002\n"));
}

#[test]
fn what_an_item_waits_for_is_typed_in_one_line() {
    let repo = plan();
    let mut s = open(&repo, "T00003");
    s.press("r").say("event it's here 2099-01-01").press("enter");
    s.press("r")
        .say("link github:a/b#12 it streams 2099-02-02")
        .press("enter");
    s.press("r").say("https://example.com/7").press("enter");
    let text = repo.read(&place("T00003"));
    for entry in [
        "  - event:\n      what: \"it's here\"\n      expected: 2099-01-01\n",
        "  - link:\n      url: https://github.com/a/b/issues/12\n      what: \"it streams\"\n      expected: 2099-02-02\n",
        "  - link:\n      url: https://example.com/7\n",
    ] {
        assert!(text.contains(entry), "{entry}{text}");
    }
    s.sees("github:a/b#12 \"it streams\" expected 2099-02-02");
    s.press("R").sees("https://example.com/7").press("end").press("enter");
    let left = repo.read(&place("T00003"));
    assert!(
        !left.contains("example.com") && left.contains("a/b/issues/12"),
        "{left}"
    );
}

#[test]
fn whats_held_says_so_where_its_bar_would_be() {
    let repo = plan();
    repo.run(&["require", "T00003", "--hold", "no budget"]).fine();
    main(&repo)
        .press("6")
        .sees("no likely date: hold \"no budget\" on T00003")
        .sees("1 item with no likely date");
    // When it's due is said there too: a marker would be in the middle of the words.
    let day = jiff::ZonedDateTime::now()
        .date()
        .checked_add(jiff::Span::new().days(9))
        .unwrap()
        .to_string();
    repo.run(&["due", &day, "T00003"]).fine();
    let mut s = main(&repo);
    s.press("6")
        .sees(&format!("no likely date, due {day}: hold \"no budget\" on T00003"));
    let row = |s: &Screen| {
        s.lines()
            .into_iter()
            .find(|l| l.contains("no likely date, due"))
            .unwrap()
    };
    assert!(!row(&s).contains('◆'), "{}", s.text());
    // Cut where there's no room, and seen to be.
    let mut narrow = Screen::with(&repo.plan(), &env(None), (90, 30));
    narrow.press("6");
    assert!(row(&narrow).trim_end().ends_with('…'), "{}", narrow.text());
}

#[test]
fn a_refused_answer_stays_in_its_dialog() {
    let repo = plan();
    for (key, typed, says) in [
        ("d", "2027-2-3", "is not a date"),
        ("p", "3 days", "is not a duration"),
        ("r", "T0FFFF", "no item"),
        ("x", " ", "why"),
        ("t", " ", "title"),
        ("l", "Foo", "lower case"),
    ] {
        let before = repo.files();
        let mut s = open(&repo, "T00004");
        s.press(key).answer(typed);
        let said = s.said();
        assert!(said.contains(says), "{key}: {said}");
        assert!(typed == " " || s.shows(typed), "{key}\n{}", s.text());
        s.press("escape").press("ctrl+d").sees("T00004 — task");
        assert_eq!(repo.files(), before);
    }
}

#[test]
fn finishing_everything_under_an_item() {
    let repo = plan();
    let mut s = open(&repo, "T00001");
    let before = repo.files();
    s.press("s")
        .sees("done, with everything under it")
        .press("end enter")
        .sees("Which way?")
        .press("enter")
        .sees("What was decided?");
    s.press("escape").misses("What was decided?");
    assert_eq!(repo.files(), before);
    s.press("s end enter").say("Left").press("enter");
    assert!(s.app.plan().items().all(|i| i.status == Status::Done), "{}", s.text());
    assert!(repo.read(&place("T00005")).contains("## Outcome\n\nLeft\n"));
}

// -- undo ---------------------------------------------------------------------------------------------

#[test]
fn undo_and_redo() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("3");
    let go = |s: &mut Screen, id: &str| {
        s.press(":").say(id).press("enter");
    };
    let mut seen = vec![repo.files()];
    go(&mut s, "4");
    s.press("d").answer("2031-01-01").press("escape");
    seen.push(repo.files());
    go(&mut s, "2");
    s.press("t").answer("Other").press("y").press("escape");
    seen.push(repo.files());
    s.press("n")
        .say("New one")
        .press("enter")
        .sees("T00006 — task")
        .press("escape");
    seen.push(repo.files());
    // From a list, whatever they were to, the last first.
    for state in seen[..3].iter().rev() {
        s.press("u");
        assert!(repo.files() == *state, "{}", s.said());
    }
    s.press("u");
    assert_eq!(s.said(), "Nothing to undo.");
    for state in &seen[1..] {
        s.press("ctrl+r");
        assert!(repo.files() == *state, "{}", s.said());
    }
    s.press("ctrl+r");
    assert_eq!(s.said(), "Nothing to redo.");
    s.press("u");
    go(&mut s, "4");
    s.press("l").answer("new").press("escape"); // a new change leaves nothing to redo
    s.press("ctrl+r");
    assert_eq!(s.said(), "Nothing to redo.");
}

/// What was done last may have been to another item, and days ago.
#[test]
fn undo_on_an_items_page_is_for_that_item() {
    let repo = plan();
    let mut s = open(&repo, "T00004");
    let before = repo.files();
    s.press("d").answer("2031-01-01");
    let dated = repo.files();
    s.press(":").say("2").press("enter").press("u");
    s.sees("Nothing to undo in T00002.")
        .press("ctrl+r")
        .sees("Nothing to redo in T00002.");
    assert_eq!(repo.files(), dated);

    // A new title is one change to it, with the links that show it.
    s.press("t").answer("Other").press("y");
    let titled = repo.files();
    assert!(repo.read(&place("T00003")).contains("T00002: Other"));
    s.press(":").say("3").press("enter").press("u");
    s.sees("Nothing to undo in T00003.");
    assert_eq!(repo.files(), titled);
    // Not the last that was done, but the last to this one.
    s.press("escape escape").sees("T00004 — ").press("u");
    assert!(!repo.read(&place("T00004")).contains("due:"), "{}", s.said());
    assert!(repo.read(&place("T00003")).contains("T00002: Other"));
    s.press("ctrl+r");
    assert_eq!(repo.files(), titled);
    s.press("u").press(":").say("2").press("enter").press("u");
    assert_eq!(repo.files(), before);
}

#[test]
fn an_item_made_from_a_page_is_undone_there_or_on_its_own() {
    let repo = plan();
    let before = repo.files();
    let mut s = open(&repo, "T00004");
    let make = |s: &mut Screen| {
        s.press("n").say("New one").press("enter").sees("T00006 — task");
    };
    make(&mut s);
    s.press("u").sees("T00004 — ");
    assert_eq!(repo.files(), before);
    make(&mut s);
    s.press("escape").sees("T00004 — ").press("u");
    assert_eq!(repo.files(), before);
    s.press("ctrl+r");
    assert!(s.app.plan().get("T00006").is_some());

    // Once it has been changed, that isn't lost with it.
    s.press(":")
        .say("6")
        .press("enter")
        .press("d")
        .answer("2031-01-01")
        .press("escape");
    s.press("u").sees("changed on disk since");
    assert!(s.app.plan().get("T00006").is_some());
}

#[test]
fn undo_never_loses_a_later_change() {
    let repo = plan();
    let mut s = open(&repo, "T00004");
    s.press("d").answer("2031-01-01");
    let text = repo.read(&place("T00004")) + "\nAdded since.\n";
    repo.write(&place("T00004"), &text);
    s.press("u");
    assert_eq!(repo.read(&place("T00004")), text);
    assert!(s.said().contains("changed on disk since"), "{}", s.said());
}

#[test]
fn undo_that_would_break_the_plan_is_refused() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("n").say("New one").press("enter");
    swap(&repo, "T00004", "parent: T00003", "parent: T00006");
    s.app.changed([place("T00004").replace(".plan/", "")]);
    s.settle();
    let before = repo.files();
    s.press("u");
    assert_eq!(repo.files(), before);
    assert!(s.said().contains("would make the plan invalid"), "{}", s.said());
}

// -- the body -----------------------------------------------------------------------------------------

const ALL: &str = "ctrl+home ctrl+shift+end backspace";

#[test]
fn the_editor_saves_the_body_and_keeps_what_is_written_from_fields() {
    let repo = plan();
    let mut s = open(&repo, "T00003");
    s.press("e")
        .sees("Editing T00003")
        .press(ALL)
        .say("A new body, without a heading or links.")
        .press("ctrl+s");
    let text = repo.read(&place("T00003"));
    for part in [
        "A new body, without a heading or links.",
        "# T00003: Second",
        "- Requires: [T00002: First](T00002-x.md)",
    ] {
        assert!(text.contains(part), "{text}");
    }
}

/// The cursor starts where there's something to write, not on the heading, which isn't the editor's to change.
#[test]
fn the_editor_opens_under_the_heading() {
    let bodies = [
        ("Get quotes.\n", "Quote sent. Get quotes.\n"),
        ("", "Quote sent.\n"),
        ("\n## Notes\n\nOne.\n", "Quote sent.\n\n## Notes\n\nOne.\n"),
    ];
    for (body, after) in bodies {
        for vim in [false, true] {
            let repo = plan();
            let front = "title: Alone\nkind: task\nstatus: todo";
            let body = if body.is_empty() || body.starts_with('\n') {
                body.to_owned()
            } else {
                format!("\n{body}")
            };
            let at = repo.item("T00009", front, &body);
            let before = repo.read(&at);
            let begin = || {
                if vim {
                    open_with_vim(&repo, "T00009")
                } else {
                    open(&repo, "T00009")
                }
            };
            let mut s = begin();
            // Nothing's changed by looking.
            s.press("e")
                .sees("Editing T00009")
                .press(if vim { ": q enter" } else { "escape" });
            s.sees("T00009 — task");
            assert_eq!(repo.read(&at), before);
            s.press("e").press(if vim { "i" } else { "left right" });
            s.say(if body.contains("Get") {
                "Quote sent. "
            } else {
                "Quote sent."
            })
            .press("ctrl+s");
            let text = repo.read(&at);
            assert!(
                text.ends_with(&format!("\n\n# T00009: Alone\n\n{after}")),
                "{vim}: {text}"
            );
            assert_eq!(s.app.messages().filter(|(_, m)| m.contains("heading")).count(), 0);
        }
    }
}

/// However a file has its empty lines, looking at it asks nothing and writes nothing, and typing changes only what's
/// typed.
#[test]
fn the_editor_keeps_the_empty_lines_that_were_there() {
    let gaps = ["\n", "\n\n", "\n\n\n", "\n\n\n\n\n", "\n  \n"];
    for (gap, end) in gaps.iter().flat_map(|gap| ["", "\n\n"].map(|end| (gap, end))) {
        for vim in [false, true] {
            let repo = plan();
            let at = repo.item("T00009", "title: Alone\nkind: task\nstatus: todo", "");
            let front = repo.read(&at).split_once("# T00009").unwrap().0.to_owned();
            let before = format!("{front}# T00009: Alone{gap}## Notes\n\nOne.\n{end}");
            repo.write(&at, &before);
            let mut s = if vim {
                open_with_vim(&repo, "T00009")
            } else {
                open(&repo, "T00009")
            };
            s.press("e").sees("Editing T00009");
            s.press("ctrl+s").sees("No change.");
            s.press(if vim { ": q enter" } else { "escape" });
            s.sees("T00009 — task").misses("Close without saving?");
            assert_eq!(repo.read(&at), before, "{gap:?} {end:?} {vim}");
            // Something typed elsewhere leaves them too.
            s.press("e").press(if vim { "G i" } else { "ctrl+end" });
            s.say("Two.").press("ctrl+s");
            let text = repo.read(&at);
            assert!(
                text.contains("Two.") && text.contains(&format!("# T00009: Alone{gap}## Notes\n")),
                "{gap:?} {end:?} {vim}: {text:?}"
            );
        }
    }
}

/// What's typed before the heading on its line is the body's.
#[test]
fn text_typed_into_the_heading_goes_under_it() {
    let repo = plan();
    let mut s = open(&repo, "T00003");
    s.press("e ctrl+home").say("Quote sent. ").press("ctrl+s");
    let text = repo.read(&place("T00003"));
    assert!(text.contains("\n# T00003: Second\n\nQuote sent.\n"), "{text}");
    assert_eq!(text.matches("# T00003: Second").count(), 1, "{text}");
}

/// An item open with vim's keys in its editor.
fn open_with_vim(repo: &Repo, id: &str) -> Screen {
    let mine = repo.path("mine.yml");
    fs::write(&mine, "tui: {editor: vim}\n").unwrap();
    let env = Arc::new(Env {
        config: Some(mine),
        ..Env::default()
    });
    Screen::at_with(&repo.plan(), &env, id)
}

fn bottom(s: &Screen) -> String {
    s.lines().last().map(|l| l.trim_end().to_owned()).unwrap_or_default()
}

/// The guide's table of them, pressed as it's written there.
#[test]
fn every_vim_key_in_the_guide_is_taken() {
    let guide = include_str!("../../../docs/guide/editor.md");
    let (_, table) = guide.split_once("## Vim's keys").unwrap();
    let rows = table.lines().skip_while(|l| !l.starts_with("| ---")).skip(1);
    let rows: Vec<&str> = rows.take_while(|l| l.starts_with('|')).collect();
    let mut pressed = 0;
    for row in &rows {
        let (_, row) = row.split_once('|').unwrap();
        let (what, keys) = row.split_once('|').unwrap();
        let mut each: Vec<String> = Vec::new();
        // What's in quotes is keys apart, or a line to type after `:`.
        for quoted in keys.split('`').skip(1).step_by(2) {
            if quoted.starts_with(':') {
                each.push(quoted.to_owned());
            } else {
                each.extend(quoted.split(' ').map(str::to_owned));
            }
        }
        let held: Vec<&str> = keys.split([' ', ',']).filter(|w| w.starts_with("ctrl+")).collect();
        for key in each.iter().map(String::as_str).chain(held) {
            // Some want more: a letter, something to work on, or a pattern.
            let all = match (what.trim(), key) {
                ("Text objects", "i" | "a") => format!("d{key}w"),
                ("Text objects", object) => format!("di{object}"),
                (_, "f" | "F" | "t" | "T" | "r") => format!("{key}o"),
                (_, ";" | ",") => format!("fo{key}"),
                (_, "d" | "c" | "y" | ">" | "<") => format!("{key}j"),
                (_, "/" | "?") => format!("{key}two\n"),
                (_, "n" | "N") => format!("/two\n{key}"),
                (_, ":%s") => ":%s/one/1/\n".to_owned(),
                (_, ":2,5s") => ":2,5s/one/1/\n".to_owned(),
                (_, line) if line.starts_with(':') => format!("{line}\n"),
                (_, key) => key.to_owned(),
            };
            let repo = plan();
            swap(
                &repo,
                "T00002",
                "\nSee",
                &format!("\n{}See", "one two (three) one\n".repeat(12)),
            );
            let mut s = open_with_vim(&repo, "T00002");
            s.press("e").sees("NORMAL");
            s.press("j j");
            if key.starts_with("ctrl+") {
                s.press(key);
            } else {
                for c in all.chars() {
                    if c == '\n' {
                        s.press("enter");
                    } else {
                        s.say(&c.to_string());
                    }
                }
            }
            s.misses("UNSUPPORTED");
            pressed += 1;
        }
    }
    assert!(pressed > 60, "only {pressed} were read of {rows:#?}");
}

#[test]
fn the_editor_has_vims_keys_when_asked() {
    let repo = plan();
    let mut s = open_with_vim(&repo, "T00002");
    s.press("e")
        .sees("Editing T00002")
        .sees("look for plain text, not a pattern");
    // In the corner at the bottom right, where vim's own users look for it.
    assert!(bottom(&s).ends_with("NORMAL"), "{}", bottom(&s));
    // With what's half typed beside it.
    s.press("2 d");
    assert!(bottom(&s).ends_with("2d       NORMAL"), "{}", bottom(&s));
    // A letter in normal mode is a command, never typed in.
    s.press("escape G o")
        .sees("INSERT")
        .sees("Normal mode")
        .say("Added by vim.")
        .press("escape")
        .sees("NORMAL")
        .press("ctrl+s");
    assert!(repo.read(&place("T00002")).contains("Added by vim."));
    s.press("g g j j d d").misses("See [the design]").press(": w enter");
    let text = repo.read(&place("T00002"));
    assert!(
        !text.contains("See [the design]") && text.contains("Added by vim."),
        "{text}"
    );
    s.press("V").sees("VISUAL LINE").press("j y").sees("NORMAL");
}

#[test]
fn vims_keys_leave_the_editor_as_vim_does() {
    let repo = plan();
    let mut s = open_with_vim(&repo, "T00002");
    let before = repo.files();
    // Escape never does.
    s.press("e escape escape").sees("Editing T00002");
    s.press(": q enter").sees("T00002 — task");
    // With changes, `:q` says so and stays.
    s.press("e x : q enter")
        .sees("Not saved: :w saves, and :q! drops your changes")
        .sees("Editing T00002");
    s.press("l").misses("Not saved:");
    s.press(": q ! enter").sees("T00002 — task");
    assert_eq!(repo.files(), before);
    s.press("e x Z Q").sees("T00002 — task");
    assert_eq!(repo.files(), before);

    for (n, keys) in [": w q enter", ": x enter", "Z Z"].iter().enumerate() {
        s.press("e G o").say(&format!("Line {n}.")).press("escape").press(keys);
        s.sees("T00002 — task");
        assert!(repo.read(&place("T00002")).contains(&format!("Line {n}.")), "{keys}");
    }
}

#[test]
fn vims_keys_say_whats_unsupported_and_mask_harks_own() {
    let repo = plan();
    let mut s = open_with_vim(&repo, "T00002");
    let before = repo.files();
    s.press("e");
    let text = s.text();
    s.press("ctrl+v");
    let line = bottom(&s);
    let said = "!! UNSUPPORTED: ctrl+v !!";
    let at = line.find(said).map(|b| line[..b].chars().count());
    let middle = (160 - said.len()) / 2;
    assert!(at.is_some_and(|at| at.abs_diff(middle) < 2), "{at:?} in {line:?}");
    // All of it is dropped, and what's said goes with the next key.
    s.press("\" a y y")
        .sees("!! UNSUPPORTED: \"ayy !!")
        .press("escape")
        .misses("UNSUPPORTED");
    assert_eq!(s.text(), text);
    // Keys that leave hark or open its lists do nothing of the kind here.
    for key in ["ctrl+q", "ctrl+p"] {
        s.press(key).press("escape").sees("Editing T00002");
        assert!(!s.app.is_over());
        assert_eq!(s.text(), text, "after {key}");
    }
    assert_eq!(repo.files(), before);
}

#[test]
fn vims_keys_search_and_replace_on_the_bottom_line() {
    let repo = plan();
    let mut s = open_with_vim(&repo, "T00004");
    s.press("e G o").say("one a.b axb").press("escape 0 / a . b");
    assert!(bottom(&s).starts_with("/a.b"), "{}", bottom(&s));
    s.press("enter x").sees("one .b axb").press("u");
    s.press(": s / a . b / c / g enter")
        .sees("one c axb")
        .sees("1 replaced");
    s.press("/ n o p e enter").sees("Not found: nope");
    s.press(": w");
    assert_eq!(bottom(&s), ":w");
    s.press("escape").sees("Editing T00004");
    assert!(bottom(&s).ends_with("NORMAL"), "{}", bottom(&s));
}

#[test]
fn whats_copied_with_vims_keys_outlives_the_editor() {
    let repo = plan();
    let mut s = open_with_vim(&repo, "T00002");
    s.press("e G o").say("Carried over.").press("escape y y : w q enter");
    s.press(":").say("4").press("enter").sees("T00004 — ");
    s.press("e G p : w q enter");
    assert!(repo.read(&place("T00004")).contains("Carried over."), "{}", s.text());
}

/// `u` there is for that body alone: not for what was done elsewhere, or in another item's.
#[test]
fn vims_undo_keeps_to_the_body_thats_open() {
    let repo = plan();
    let mut s = open_with_vim(&repo, "T00002");
    s.press("e G o").say("Kept.").press("escape : w q enter");
    s.press(":").say("4").press("enter").sees("T00004 — ");
    let before = repo.files();
    s.press("e x u u u ctrl+r u u : q enter").sees("T00004 — ");
    assert_eq!(repo.files(), before);
    assert!(repo.read(&place("T00002")).contains("Kept."));
}

#[test]
fn vims_keys_complete_mentions_and_emoji() {
    let repo = people();
    let mut s = open_with_vim(&repo, "T00003");
    s.press("e G o")
        .say("Over to @a")
        .sees("Ana Silva")
        .press("tab")
        .sees("Over to @ana")
        .say(":tad")
        .sees("🎉")
        .press("tab escape : w q enter");
    let text = repo.read(&place("T00003"));
    assert!(text.contains("Over to @ana 🎉"), "{text}");
}

#[test]
fn a_tenth_line_moves_nothing_in_the_editor() {
    let repo = plan();
    let mut s = open(&repo, "T00004");
    let column = |s: &Screen| s.lines().iter().find_map(|l| l.find("# T00004"));
    s.press("e").press(ALL).say("# T00004: Sub").misses("10");
    let before = column(&s);
    assert!(before.is_some(), "{}", s.text());
    s.press(["enter"; 9].join(" ").as_str()).sees("10");
    assert_eq!(column(&s), before);
}

#[test]
fn a_heading_changed_in_the_editor_is_put_back() {
    let repo = plan();
    let mut s = open(&repo, "T00002");
    s.press("e ctrl+home end")
        .say("ly")
        .sees("Firstly")
        .press("ctrl+s")
        .misses("Firstly");
    assert!(
        s.app.messages().any(|(_, m)| m.contains("change it with")),
        "{}",
        s.said()
    );
    s.press("escape").sees("T00002 — task"); // nothing left to discard
}

#[test]
fn leaving_the_editor_with_changes_asks() {
    let repo = plan();
    let mut s = open(&repo, "T00002");
    let before = repo.files();
    s.press("e")
        .say("x")
        .press("escape")
        .sees("Close without saving?")
        .press("n")
        .sees("Editing T00002")
        .press("escape y")
        .sees("T00002 — task");
    assert_eq!(repo.files(), before);
}

/// The colors of a button in the dialog in front: its letters', and what's behind them.
fn button(s: &Screen, word: &str) -> (ratatui::style::Color, ratatui::style::Color) {
    let y = s.find("y or n").map(|at| at.1).unwrap();
    let x = s.lines()[usize::from(y)].split(word).next().unwrap().chars().count();
    let cell = &s.buffer[(u16::try_from(x).unwrap(), y)];
    (cell.fg, cell.bg)
}

/// What loses work, or can't be undone, isn't done by a stray enter, and its yes is red.
#[test]
fn a_dangerous_yes_is_red_and_has_to_be_chosen() {
    let repo = people();
    let mut s = open(&repo, "T00002");
    let before = repo.files();
    let asks = |s: &mut Screen, question: &str| {
        let behind = |chosen, danger| DARK.choice(chosen, true, danger).bg.unwrap();
        let (red, chosen) = (behind(true, true), behind(true, false));
        let unchosen = DARK.behind(Behind::Raised).bg.unwrap();
        s.sees(question);
        assert_eq!(button(s, "Yes").0, red, "{question}");
        assert_eq!(button(s, "No").1, chosen, "{question}");
        s.press("left");
        assert_eq!(button(s, "Yes").1, red, "{question}");
        assert_eq!(button(s, "No").1, unchosen, "{question}");
        s.press("right enter").misses(question);
    };
    s.press("e").say("x").press("escape");
    asks(&mut s, "Close without saving?");
    s.sees("Editing T00002").press("ctrl+q");
    asks(&mut s, "Quit without saving?");
    assert!(!s.app.is_over());
    s.press("escape y").sees("T00002 — ");

    s.press("ctrl+p")
        .say("renumber")
        .press("enter")
        .say("T00003 to T00020")
        .press("enter");
    asks(&mut s, "Renumber 1 item?");
    s.press("ctrl+p")
        .say("remove a person")
        .press("enter")
        .say("ana")
        .press("enter");
    asks(&mut s, "from people.yml?");
    assert_eq!(repo.files(), before);
}

#[test]
fn quitting_with_changes_in_the_editor_asks() {
    let repo = plan();
    let mut s = open(&repo, "T00002");
    let before = repo.files();
    s.press("e").say("x").press("ctrl+q").sees("Quit without saving?");
    // Asked once is enough.
    s.press("ctrl+q n").sees("Editing T00002");
    assert!(!s.app.is_over());
    s.press("ctrl+q y");
    assert!(s.app.is_over());
    assert_eq!(repo.files(), before);

    let mut s = open(&repo, "T00002");
    s.press("e ctrl+q");
    assert!(s.app.is_over(), "there was nothing to lose");
}

#[test]
fn text_pasted_goes_in_whole() {
    let repo = plan();
    let mut s = open(&repo, "T00004");
    s.press("e ctrl+end");
    s.app.event(&Event::Paste("\none\r\ntwo\u{1b}[31m\n".to_owned()));
    s.settle();
    s.press("ctrl+s");
    let text = repo.read(&place("T00004"));
    assert!(
        text.contains("one\ntwo") && !text.contains('\u{1b}') && !text.contains('\r'),
        "{text:?}"
    );
}

/// In a Makefile, or a diff, a tab isn't four spaces.
#[test]
fn pasted_tabs_stay_tabs() {
    let repo = plan();
    let mut s = open(&repo, "T00004");
    s.press("e ctrl+end");
    s.app.event(&Event::Paste("\nall:\n\tcargo build\n".to_owned()));
    s.settle();
    s.sees("cargo build").press("ctrl+s");
    assert!(repo.read(&place("T00004")).contains("all:\n\tcargo build\n"));
    s.press("escape t");
    s.app.event(&Event::Paste(" a\tb".to_owned()));
    s.settle();
    s.press("enter");
    assert!(s.app.plan().get("T00004").unwrap().title.ends_with("a b"));
}

const PARTS: &str = "\n## Scope\n\nOne.\n\n## Middle\n\nLeft alone.\n\n## Notes\n\nTwo.\n\n## Links\n";

/// Change `One.` to `Mine.` in the editor while something else changes the file, and save.
fn save_over(repo: &Repo, from: &str, to: &str) -> Screen {
    repo.item("T00006", "title: Both\nkind: task\nstatus: todo", PARTS);
    let mut s = open(repo, "T00006");
    s.press("e ctrl+home");
    while !s.lines()[usize::from(s.typing.unwrap().y)].contains("One.") {
        s.press("down");
    }
    s.press("home delete delete delete delete").say("Mine.").sees("Mine.");
    swap(repo, "T00006", from, to);
    s.press("ctrl+s");
    s
}

#[test]
fn a_change_elsewhere_in_the_file_is_merged() {
    let repo = plan();
    save_over(&repo, "Two.", "Theirs.");
    let text = repo.read(&place("T00006"));
    assert!(
        text.contains("Mine.") && text.contains("Theirs.") && !text.contains("<<<<"),
        "{text}"
    );
    save_over(&repo, "status: todo", "status: in-progress");
    let text = repo.read(&place("T00006"));
    assert!(text.contains("Mine.") && text.contains("status: in-progress"), "{text}");
}

#[test]
fn two_changes_to_one_place_are_chosen_between() {
    let repo = plan();
    for (down, saved, gone) in [(1, "Mine.", "Theirs."), (2, "Theirs.", "Mine.")] {
        let mut s = save_over(&repo, "One.", "Theirs.");
        assert!(!repo.read(&place("T00006")).contains("Mine."));
        for _ in 0..down {
            s.press("down");
        }
        s.press("enter");
        let text = repo.read(&place("T00006"));
        assert!(
            text.contains(saved) && !text.contains(gone),
            "{down} {text}\n{}",
            s.text()
        );
    }
}

#[test]
fn both_versions_must_be_settled_before_saving() {
    let repo = plan();
    let mut s = save_over(&repo, "One.", "Theirs.");
    s.press("enter").sees("<<<").sees("Mine.").sees("Theirs.");
    let before = repo.files();
    s.press("ctrl+s").sees("<<<");
    assert_eq!(repo.files(), before);
    for marker in ["<<<", "===", ">>>"] {
        s.press("ctrl+home");
        while !s.lines()[usize::from(s.typing.unwrap().y)].contains(marker) {
            s.press("down");
        }
        s.press("home ctrl+k ctrl+k");
    }
    s.press("ctrl+s");
    let text = repo.read(&place("T00006"));
    assert!(
        text.contains("Mine.") && text.contains("Theirs.") && !text.contains("<<<"),
        "{text}"
    );
}

#[test]
fn the_whole_file_can_be_edited_outside() {
    use hark_core::editor::Written;
    let repo = plan();
    let env = env(None);
    fn given(text: String) -> Result<Written, hark_core::editor::EditorError> {
        Ok(Written {
            text,
            path: std::env::temp_dir().join("no such file"),
        })
    }
    let start = |edit| {
        let app = App::new(Loaded::load(&repo.plan(), &env), DARK, None, Some("T00004".into()));
        Screen::started(app.with(no_browser, edit), (160, 50))
    };
    let mut s = start(|text, _, _| given(text.replace("title: Sub", "title: Under").replace(": Sub", ": Under")));
    s.press("E").sees("Under");
    assert_eq!(s.app.plan().get("T00004").unwrap().title, "Under");
    let before = repo.files();
    let mut s = start(|text, _, _| given(text.replace("status: todo", "status: nonsense")));
    s.press("E").sees("nonsense");
    assert_eq!(repo.files(), before);
}

#[test]
fn e_opens_the_editor_that_the_settings_say() {
    use hark_core::editor::{EditorError, Written};
    fn edit(text: &str, _: &str, _: &str) -> Result<Written, EditorError> {
        Ok(Written {
            text: text.replace("title: Sub", "title: Under").replace(": Sub", ": Under"),
            path: std::env::temp_dir().join("no such file"),
        })
    }
    let repo = plan();
    let mine = repo.path("mine.yml");
    let start = |editor: &str| {
        fs::write(&mine, format!("tui: {{editor: {editor}}}\n")).unwrap();
        let env = Arc::new(Env {
            config: Some(mine.clone()),
            ..Env::default()
        });
        let app = App::new(Loaded::load(&repo.plan(), &env), DARK, None, Some("T00004".into()));
        Screen::started(app.with(no_browser, edit), (160, 50))
    };
    start("default").press("e").sees("Editing T00004").misses("NORMAL");
    start("vim").press("e").sees("Editing T00004").sees("NORMAL");
    // One that isn't an editor is said to be wrong, and the usual one opens.
    let mut s = start("emacs");
    s.press("!")
        .sees("tui.editor: must be one of default, vim, external")
        .press("escape");
    s.press("e").sees("Editing T00004").misses("NORMAL");
    start("external").press("e").sees("Under").misses("Editing T00004");
}

/// A file whose lines end as Windows ends them is edited like any other, and keeps them.
#[test]
fn windows_line_endings_are_edited_and_kept() {
    use hark_core::editor::Written;
    let repo = plan();
    let path = place("T00002");
    repo.write(&path, &repo.read(&path).replace('\n', "\r\n"));
    let whole = |text: &str| text.contains("\r\n") && !text.replace("\r\n", "").contains(['\r', '\n']);
    let mut s = open(&repo, "T00002");
    s.press("e").sees("See [the design]").say("Mine. ").press("ctrl+s");
    let text = repo.read(&path);
    assert!(
        text.contains("Mine. ") && text.contains("See [the design]") && whole(&text),
        "{text:?}"
    );

    // Changed elsewhere meanwhile, it's merged.
    repo.write(&path, &text.replace("title: First", "title: Third"));
    s.say("More. ").press("ctrl+s");
    let text = repo.read(&path);
    assert!(
        text.contains("Mine. More. ") && text.contains("title: Third") && whole(&text),
        "{text:?}"
    );

    let env = env(None);
    fn edit(text: &str, _: &str, _: &str) -> Result<Written, hark_core::editor::EditorError> {
        assert!(!text.contains('\r'));
        Ok(Written {
            text: text.replace("title: Third", "title: Fourth"),
            path: std::env::temp_dir().join("no such file"),
        })
    }
    let app = App::new(Loaded::load(&repo.plan(), &env), DARK, None, Some("T00002".into()));
    Screen::started(app.with(no_browser, edit), (160, 50))
        .press("E")
        .sees("Fourth");
    let text = repo.read(&path);
    assert!(
        text.contains("title: Fourth") && text.contains("Mine. More. ") && whole(&text),
        "{text:?}"
    );
}

// -- keys, messages and problems ----------------------------------------------------------------------

#[test]
fn the_keys_toggle_and_scroll() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("?")
        .sees("open the selected item")
        .press("?")
        .misses("open the selected item");
    s.press("? escape").misses("open the selected item").sees("1 For me");
    let mut small = Screen::with(&repo.plan(), &env(None), (80, 24));
    small
        .press("?")
        .sees("open the selected item")
        .misses("ctrl+q")
        .press("end")
        .misses("open the selected item");
}

#[test]
fn messages_replace_each_other_but_an_error_stays() {
    let repo = plan();
    let mut s = open(&repo, "T00002");
    s.press("u")
        .sees("Nothing to undo in T00002.")
        .press("ctrl+r")
        .sees("Nothing to redo in T00002.")
        .misses("Nothing to undo in T00002.");
    s.press("ctrl+d").misses("Nothing to redo in T00002.");
    s.press("R u ctrl+d r")
        .say("T00003")
        .press("enter")
        .sees("cycle")
        .press("escape u")
        .sees("cycle")
        .misses("Nothing to undo in T00002.");
    s.press("escape").sees("1 unread message");
    s.press("M")
        .sees("Nothing to undo in T00002.")
        .sees("requires nothing")
        .press("M")
        .misses("unread");
    s.press("ctrl+d").misses("cycle").press("u").sees("Nothing to undo.");
}

#[test]
fn problems_are_counted_and_listed() {
    let repo = plan();
    let long = "title: Bad\nkind: task\nstatus: todo\nrequires: [T00099]";
    repo.write(
        ".plan/tasks/000/T00006-a-long-name-for-a-file-that-goes-on-and-on-for-longer-than-a-narrow-window.md",
        &format!("---\nid: T00006\n{long}\n---\n\n# T00006: Bad\n"),
    );
    let mut s = main(&repo);
    for key in ["1", "2", "3", "4", "5", "6", "7", "g c", "g s", "g k", "g v"] {
        s.press(key).sees("error");
    }
    s.press("!")
        .sees("T00099")
        .press("enter")
        .sees("T00006 — task")
        .press("escape")
        .press("!")
        .press("!")
        .misses("T00099");
    let mut small = Screen::with(&repo.plan(), &env(None), (80, 24));
    small
        .press("!")
        .sees("T00006")
        .sees("requires")
        .sees("a-long-name-for-a-file")
        .sees("T00099");
}

#[test]
fn it_counts_what_check_counts() {
    let repo = Repo::with_git();
    repo.item(
        "T00001",
        "title: Old\nkind: task\nstatus: in-progress\nstarted: 2020-01-01",
        "",
    );
    repo.git(&["add", "-A"]);
    let mut commit = repo.command("git");
    commit
        .args(["commit", "-qm", "start", "--date=2020-01-01T00:00:00"])
        .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00");
    assert!(commit.status().unwrap().success());
    let said = repo.run(&["check"]).fine().out;
    let count = said
        .split(" warning")
        .next()
        .unwrap()
        .rsplit(' ')
        .next()
        .unwrap()
        .to_owned();
    main(&repo)
        .sees(&format!("{count} warning"))
        .press("!")
        .sees("nothing has touched it");
}

/// As Now says it, once git has been read, and until it's been read again after a change.
#[test]
fn every_view_says_whats_begun_on_a_branch() {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", "ana: {name: Ana, emails: [ana@example.com]}\n");
    for id in ["T00001", "T00002"] {
        repo.item(
            id,
            &format!("title: Do {id}\nkind: task\nstatus: todo\nassignees: [ana]"),
            "",
        );
    }
    repo.commit("Plan");
    repo.git(&["switch", "-qc", "ben/T00001-x"]);
    repo.write("half.txt", "x");
    repo.commit("Half");
    repo.git(&["switch", "-q", "main"]);
    let mut s = Screen::with(&repo.plan(), &env(Some("ana")), (120, 40));
    let row = |s: &Screen, id: &str| s.lines().into_iter().find(|l| l.contains(&format!("Do {id}"))).unwrap();
    for view in ["1", "3", "4"] {
        s.press(view);
        let on = row(&s, "T00001");
        assert!(
            on.contains("started on ben/T00001-x") && !on.contains("ready"),
            "{view}: {}",
            s.text()
        );
        assert!(row(&s, "T00002").contains("ready"), "{view}: {}", s.text());
    }
    // A narrow one says less of it.
    let mut s = Screen::with(&repo.plan(), &env(Some("ana")), (44, 30));
    s.press("3");
    let on = row(&s, "T00001");
    assert!(on.contains("branch") && !on.contains("ready"), "{}", s.text());
}

// -- people ---------------------------------------------------------------------------------------------

fn people() -> Repo {
    let repo = Repo::with_git();
    repo.write(
        ".plan/people.yml",
        "zach: {name: Zach M, emails: [zach@example.com]}\nana: {name: Ana Silva, emails: [ana@example.com]}\nmeg: {name: Meg, emails: [meg@example.com]}\n",
    );
    repo.item(
        "T00001",
        "title: M\nkind: milestone\nstatus: in-progress\nowner: zach",
        "",
    );
    repo.item(
        "T00002",
        "title: A\nkind: task\nstatus: in-progress\nparent: T00001\nassignees: [zach]",
        "",
    );
    repo.item(
        "T00003",
        "title: B\nkind: task\nstatus: todo\nparent: T00001",
        "\nAsk @zach.\n",
    );
    repo.git(&["config", "user.email", "zach@example.com"]);
    repo
}

fn assignees(s: &Screen, id: &str) -> Vec<String> {
    s.app
        .plan()
        .get(id)
        .unwrap()
        .assignees
        .iter()
        .map(Handle::to_string)
        .collect()
}

#[test]
fn for_me_shows_what_is_mine() {
    let repo = people();
    repo.item(
        "T00004",
        "title: Finished\nkind: task\nstatus: done\nparent: T00001\nassignees: [zach]",
        "",
    );
    let mut s = main(&repo); // which it opens on, as it's known who you are
    s.sees("You are zach (Zach M)")
        .sees("Assigned to you (1)")
        .sees("You own (1)")
        .sees("Mentioning you (1)")
        .misses("Finished");
    s.press("enter").sees("T00002 — task");
}

#[test]
fn a_stranger_is_told_how_to_be_known() {
    let repo = people();
    repo.git(&["config", "user.email", "x@y"]);
    let mut s = main(&repo);
    s.sees("In progress")
        .press("1")
        .sees("no one in people.yml has your email, x@y")
        .sees("ctrl+p: Add yourself");
}

#[test]
fn assignees_are_chosen_with_completion() {
    let repo = people();
    let mut s = open(&repo, "T00003");
    s.press("o")
        .sees("Owner")
        .sees("Assignees")
        .sees("Watchers")
        .press("down enter")
        .sees("Assignees of T00003");
    s.say("si")
        .sees("Ana Silva")
        .misses("Meg")
        .press("tab")
        .say("m")
        .press("tab")
        .sees("ana me")
        .press("enter");
    assert_eq!(assignees(&s, "T00003"), ["ana", "zach"]);
    s.press("a")
        .sees("Assignees of T00003")
        .press("ctrl+u")
        .say("meg")
        .press("enter");
    assert_eq!(assignees(&s, "T00003"), ["meg"]);
}

/// Choosing a status and who has it is one form, in which enter is still all it takes.
#[test]
fn starting_an_item_says_who_has_it() {
    let repo = people();
    let mut s = open(&repo, "T00003");
    s.press("s").sees("Assigned to").sees("you").press("down enter");
    assert_eq!(assignees(&s, "T00003"), ["zach"]);
    // It was one change, so one undo takes back both.
    s.press("u");
    assert!(assignees(&s, "T00003").is_empty(), "{}", s.text());
    assert_eq!(s.app.plan().get("T00003").unwrap().status, Status::Todo);

    // Giving it to someone is starting it, whichever status was chosen. One who's not known keeps it open.
    s.press("s tab").say("nobody-here").press("enter").sees("Assigned to");
    // And it's still to be seen which is chosen, now that the cursor is elsewhere.
    assert_ne!(
        style_of(&s, "in-progress ").fg,
        style_of(&s, "done ").fg,
        "{}",
        s.text()
    );
    s.press("ctrl+u").say("an").press("right enter").misses("Assigned to");
    assert_eq!(assignees(&s, "T00003"), ["ana"]);
    assert_eq!(s.app.plan().get("T00003").unwrap().status, Status::InProgress);

    // Whoever has it keeps it, and it can be handed on, or taken away.
    s.press("s").sees("ana").press("up enter");
    assert_eq!(assignees(&s, "T00003"), ["ana"]);
    s.press("s tab ctrl+u").press("enter");
    assert!(assignees(&s, "T00003").is_empty(), "{}", s.text());

    // What's typed isn't lost to one escape.
    s.press("s tab")
        .say("meg")
        .press("escape")
        .sees("Close without saving?");
    s.press("n").sees("Assigned to").press("escape y").misses("Assigned to");
    assert!(assignees(&s, "T00003").is_empty());

    // A milestone isn't worked on itself.
    let mut s = open(&repo, "T00001");
    s.press("s").sees("Status of T00001").misses("Assigned to");
}

/// An id that's all letters is one all the same, however many items have the letter in them.
#[test]
fn going_to_an_id_thats_a_letter_opens_it() {
    let repo = plan();
    for n in 0x10..0x20 {
        repo.item(
            &format!("T{n:05X}"),
            &format!("title: A thing {n}\nkind: task\nstatus: todo"),
            "",
        );
    }
    repo.task("T0000A");
    let mut s = main(&repo);
    s.press(":").say("a").press("enter").sees("T0000A — task");
}

/// Whoever adds several from the page of the last wants them together, not each under the one before.
#[test]
fn a_task_made_after_another_goes_beside_it() {
    let repo = plan();
    let mut s = open(&repo, "T00001");
    for title in ["One more", "And another"] {
        s.press("n").say(title).press("ctrl+s");
    }
    let made = |s: &Screen, title: &str| {
        let plan = s.app.plan();
        let item = plan.items().find(|i| i.title == title).unwrap();
        (item.id.clone(), item.parent.clone().map(|p| p.to_string()))
    };
    let (first, under) = made(&s, "One more");
    assert_eq!(under.as_deref(), Some("T00001"));
    assert_eq!(made(&s, "And another").1.as_deref(), Some("T00001"), "{}", s.text());
    // On its page at any other time, it's to be split up.
    let mut s = open(&repo, first.as_str());
    s.press("n").say("A part").press("ctrl+s");
    assert_eq!(made(&s, "A part").1.as_deref(), Some(first.as_str()));
}

/// Someone is found by any of their names elsewhere, which is said, wherever people are suggested. What's put in is
/// their handle.
#[test]
fn people_are_found_by_their_usernames() {
    let repo = people();
    repo.write(
        ".plan/people.yml",
        "zach: {name: Zach M, emails: [zach@example.com], username: {github: qmarc, slack: z.quill}}\nana: {name: Ana Silva, username: quito}\nqi: {name: Qi}\n",
    );
    let mut s = open(&repo, "T00003");
    s.press("a")
        .say("q")
        .sees("Zach M, github: qmarc")
        .sees("Ana Silva, username: quito");
    let text = s.text();
    let at = |what: &str| text.lines().position(|l| l.contains(what)).unwrap();
    assert!(
        at(" Qi ") < at("Ana Silva"),
        "one whose handle it is comes first:\n{text}"
    );
    s.press("ctrl+u")
        .say("quill")
        .sees("Zach M, slack: z.quill")
        .press("tab enter");
    assert_eq!(assignees(&s, "T00003"), ["zach"]);

    let mut s = main(&repo);
    s.press("/")
        .say("assignee:qm")
        .sees("assignee:zach")
        .sees("Zach M, github: qmarc");
    s.press("tab enter").sees("T00002").press("escape");

    let mut s = main(&repo);
    s.press("n").say("New").press("tab");
    s.press("tab tab tab tab tab tab tab")
        .say("qm")
        .sees("→ zach (Zach M, github: qmarc)");
    s.press("right").misses("qmarc").press("ctrl+s").sees("T00004 — task");
    assert_eq!(assignees(&s, "T00004"), ["zach"]);
}

/// Usernames in the form are typed as on the command line, and one that isn't touched stays as it was.
#[test]
fn usernames_are_edited_in_the_form() {
    let repo = people();
    let file = ".plan/people.yml";
    repo.write(file, "ana:\n  name: Ana\n  username: {chat: \"Silva, Ana\"}\n");
    let mut s = main(&repo);
    let edit = |s: &mut Screen| {
        command(s, "Edit a person");
        s.say("ana").press("enter").sees("Edit ana");
    };
    edit(&mut s);
    s.press("ctrl+u").say("Ana S").press("ctrl+s");
    let held = repo.read(file);
    assert!(held.contains("Ana S\n") && held.contains("Silva, Ana"), "{held}");
    edit(&mut s);
    s.press("tab tab ctrl+u").say("anas, github=ana").press("ctrl+s");
    s.sees("each has to say which service").press("ctrl+u");
    s.say("slack=anas, github=ana").press("ctrl+s");
    assert!(
        repo.read(file).contains("username: {slack: anas, github: ana}"),
        "{}",
        repo.read(file)
    );
}

#[test]
fn an_unknown_handle_is_refused_once_it_is_whole() {
    let repo = people();
    let mut s = open(&repo, "T00003");
    s.press("o enter")
        .say("an")
        .sees("tab picks")
        .misses("no one called")
        .press("enter")
        .sees("no one called an");
    s.press("ctrl+u")
        .say("zed")
        .press("enter")
        .sees("no one called zed")
        .sees("Owner of T00003");
}

#[test]
fn watching_is_a_key() {
    let repo = people();
    let mut s = open(&repo, "T00003");
    s.press("w");
    assert_eq!(s.app.plan().get("T00003").unwrap().watchers.len(), 1);
    s.press("w");
    assert_eq!(s.app.plan().get("T00003").unwrap().watchers.len(), 0);
}

#[test]
fn mentions_are_completed_in_the_editor() {
    let repo = people();
    let mut s = open(&repo, "T00003");
    s.press("e ctrl+end")
        .say("Over to @a")
        .sees("Ana Silva")
        .press("tab")
        .sees("Over to @ana")
        .misses("Ana Silva")
        .press("ctrl+s");
    assert!(repo.read(&place("T00003")).contains("Over to @ana"));
    assert!(s.app.plan().get("T00003").unwrap().mentions.iter().any(|h| h == "ana"));
}

/// Nothing is made an emoji unless it's chosen, and the file has the character itself.
#[test]
fn emoji_are_chosen_by_name_in_the_editor() {
    let repo = people();
    let mut s = open(&repo, "T00003");
    s.press("e ctrl+end")
        .say("Shipped :tad")
        .sees("🎉")
        .sees(":tada:")
        .press("tab")
        .misses(":tada:")
        .say(" at 12:30, ");
    s.say(":thumbsu")
        .sees("👍")
        .press("down up tab")
        .say(" :rokcet")
        .sees("🚀")
        .press("tab");
    s.say(" and :tada: as typed, std::io, a:bug")
        .misses("🐛")
        .press("ctrl+s");
    let text = repo.read(&place("T00003"));
    assert!(
        text.contains("Shipped 🎉 at 12:30, 👍 🚀 and :tada: as typed, std::io, a:bug"),
        "{text}"
    );
}

// -- the palette -----------------------------------------------------------------------------------------

fn command(s: &mut Screen, name: &str) {
    s.press("ctrl+p").say(name).sees(name).press("enter");
}

#[test]
fn the_palette_lists_every_command() {
    let repo = people();
    let mut s = main(&repo);
    s.press("ctrl+p");
    for name in [
        "Start a branch",
        "Catch-up",
        "Standup",
        "Stack",
        "Coverage",
        "Install git hooks",
        "Uninstall git hooks",
        "Archive finished work",
        "Unarchive an item",
        "Renumber items",
        "Find stale work",
        "Add a person",
        "Add yourself",
        "Edit a person",
        "Remove a person",
        "Add a team",
        "Edit a team",
        "Remove a team",
        "Workload",
        "Change the theme",
        "Keys",
        "Save a screenshot",
    ] {
        // By its name, as there are more than there's room for.
        s.press("ctrl+u").say(name).sees(name).misses("No command");
    }
    s.press("escape").sees("You are");
}

#[test]
fn git_hooks_from_the_palette() {
    let repo = people();
    let hook = repo.path(".git/hooks/commit-msg");
    let mut s = main(&repo);
    command(&mut s, "Install git hooks");
    assert!(
        fs::read_to_string(&hook).unwrap().contains("hooks commit-msg"),
        "{}",
        s.said()
    );
    s.press("ctrl+d");
    command(&mut s, "Uninstall git hooks");
    assert!(!hook.exists(), "{}", s.said());
}

#[test]
fn archiving_and_back() {
    let repo = Repo::new();
    repo.item("T00001", "title: Old\nkind: milestone\nstatus: done", "");
    repo.item("T00002", "title: A\nkind: task\nstatus: done\nparent: T00001", "");
    repo.item("T00003", "title: Now\nkind: milestone\nstatus: todo", "");
    let mut s = main(&repo);
    command(&mut s, "Archive finished work");
    s.press("n");
    assert!(!repo.path(".plan/archive").exists());
    command(&mut s, "Archive finished work");
    s.press("y");
    assert!(s.app.plan().get("T00001").is_none() && repo.path(".plan/archive/000/T00002-x.md").exists());
    assert!(
        s.app
            .messages()
            .any(|(_, m)| m.contains("Archived 2 items: T00001–T00002")),
        "{}",
        s.said()
    );
    command(&mut s, "Unarchive an item");
    s.say("T00002").press("enter");
    assert!(
        s.app.plan().get("T00001").is_some() && s.app.plan().get("T00002").is_some(),
        "{}",
        s.said()
    ); // its whole tree
}

#[test]
fn renumbering_asks_first() {
    let repo = plan();
    let mut s = main(&repo);
    command(&mut s, "Renumber items");
    s.say("T00004 to T00020").press("enter").sees("T00020").press("n");
    assert!(s.app.plan().get("T00004").is_some());
    command(&mut s, "Renumber items");
    s.say("T00004 to T00020").press("enter y");
    assert!(
        s.app.plan().get("T00020").is_some() && s.app.plan().get("T00004").is_none(),
        "{}",
        s.said()
    );
    // One word names the new id, so what follows it is a slip, not to be passed over.
    command(&mut s, "Renumber items");
    s.say("T00020 to T00030 T00005").press("enter");
    assert!(
        s.app.plan().get("T00020").is_some() && s.app.plan().get("T00030").is_none(),
        "{}",
        s.said()
    );
    s.press("escape");
    command(&mut s, "Renumber items");
    s.say("T00099").press("enter");
    assert!(s.said().contains("no item T00099"), "{}", s.said());
    sound(&repo);
}

#[test]
fn stale_work_from_the_palette() {
    let repo = people();
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qm", "now"]);
    let mut s = main(&repo);
    command(&mut s, "Find stale work");
    s.sees("is:stale");
    assert!(s.said().contains("Nothing is stale"), "{}", s.said());
}

#[test]
fn people_from_the_palette() {
    let repo = people();
    let mut s = main(&repo);
    command(&mut s, "Add a person");
    s.say("no good").press("enter").sees("isn't a handle").press("ctrl+u");
    s.say("bo")
        .press("tab")
        .say("Bo Lee")
        .press("tab")
        .say("bo@example.com")
        .press("enter");
    assert!(repo.read(".plan/people.yml").contains("Bo Lee"), "{}", s.text());
    command(&mut s, "Edit a person");
    s.say("zach")
        .press("enter")
        .sees("Edit zach")
        .press("shift+tab ctrl+u")
        .say("zm")
        .press("ctrl+s");
    assert_eq!(assignees(&s, "T00002"), ["zm"], "{}", s.text());
    assert!(repo.read(&place("T00003")).contains("@zm"));
    command(&mut s, "Remove a person");
    s.say("ana").press("enter y");
    assert!(!repo.read(".plan/people.yml").contains("ana"));
    command(&mut s, "Remove a person");
    s.say("zm").press("enter y");
    assert!(repo.read(".plan/people.yml").contains("zm"));
    assert!(s.app.messages().any(|(_, m)| m.contains("still named")), "{}", s.said());
}

/// Someone who has left can be edited, and isn't suggested for work.
#[test]
fn someone_who_leaves_is_suggested_no_more() {
    let repo = people();
    repo.write(
        ".plan/people.yml",
        "ana:\n  name: Ana\nzach:\n  name: Zach\n  emails: [zach@example.com]\n",
    );
    let mut s = main(&repo);
    let edit = |s: &mut Screen, left: &str| {
        command(s, "Edit a person");
        s.say("an").press("tab enter").sees("Edit ana").sees("their last day");
        s.press("shift+tab shift+tab").say(left).press("enter");
    };
    edit(&mut s, "2020-02-31");
    s.sees("isn't a real date")
        .press("ctrl+u")
        .say("2020-02-28")
        .press("enter");
    let people = repo.read(".plan/people.yml");
    assert!(
        people.contains("ana:\n  name: Ana\n  left: 2020-02-28\nzach:"),
        "{people}"
    );
    command(&mut s, "Edit a person");
    s.say("an").sees("ana   Ana").press("escape");
    let mut s = open(&repo, "T00003");
    s.press("a").sees("Assignees of T00003").say("an").misses("ana   Ana");
    s.press("ctrl+u").say("za").sees("zach   Zach");
}

/// When someone works is in their form, and Now says whose days make something late.
#[test]
fn someones_days_are_in_their_form() {
    let repo = people();
    repo.write(
        ".plan/people.yml",
        "zach:\n  name: Zach\n  emails: [zach@example.com]\n",
    );
    repo.item(
        "T00004",
        "title: Late\nkind: task\nstatus: todo\nparent: T00001\nassignees: [zach]\ndue: 2098-01-01",
        "",
    );
    let mut s = main(&repo);
    s.press("2").sees("Late").misses("days off");
    command(&mut s, "Edit a person");
    s.say("zach")
        .press("tab enter")
        .sees("Edit zach")
        .sees("Hours")
        .sees("Away");
    s.press("tab tab tab")
        .say("tue, mon")
        .press("tab")
        .say("6h")
        .press("tab");
    s.say("2020-01-01..2098-12-32").press("enter").sees("isn't a real date");
    s.press("backspace").say("1").press("enter");
    let people = repo.read(".plan/people.yml");
    let is = "  work:\n    days: [mon, tue]\n    hours_per_day: 6\n  away:\n    - 2020-01-01..2098-12-31\n";
    assert!(people.ends_with(is), "{people}");
    s.sees("zach's days off");
    // Opened and saved again, it's as it was.
    command(&mut s, "Edit a person");
    s.say("zach")
        .press("tab enter")
        .sees("mon, tue")
        .sees("2020-01-01..2098-12-31")
        .press("enter");
    assert_eq!(repo.read(".plan/people.yml"), people);
}

/// What someone else changed in a person while their form was open is kept, or the form says so.
#[test]
fn a_person_changed_elsewhere_meanwhile_keeps_both() {
    let repo = people();
    repo.write(".plan/people.yml", "ana:\n  name: Ana\n  emails: [ana@example.com]\n");
    let mut s = main(&repo);
    let edit = |s: &mut Screen, name: &str| {
        command(s, "Edit a person");
        s.say("ana").press("enter").sees("Edit ana").press("ctrl+u").say(name);
    };
    edit(&mut s, "Ana Silva");
    repo.run(&["people", "edit", "ana", "--username", "github=anas"]).fine();
    s.press("ctrl+s");
    let text = repo.read(".plan/people.yml");
    assert!(text.contains("Ana Silva") && text.contains("anas"), "{text}");

    edit(&mut s, "Mine");
    repo.run(&["people", "edit", "ana", "--name", "Theirs"]).fine();
    s.press("ctrl+s").sees("someone else changed ana's name").sees("Mine");
    assert!(repo.read(".plan/people.yml").contains("Theirs"));
}

#[test]
fn adding_yourself_from_the_palette() {
    let repo = people();
    repo.git(&["config", "user.email", "kim@example.com"]);
    repo.git(&["config", "user.name", "Kim Roe"]);
    let mut s = main(&repo);
    command(&mut s, "Add yourself");
    s.sees("Kim Roe")
        .sees("kim@example.com")
        .press("enter")
        .press("1")
        .sees("You are kim");
}

/// It isn't the color of a warning, which none of these is.
#[test]
fn whats_chosen_is_one_color() {
    let repo = plan();
    let mut s = main(&repo);
    let color = |s: &Screen, words: &str| s.find(words).map(|at| s.buffer[at].fg);
    s.press("/")
        .say("status:todo")
        .press("enter")
        .sees("search status:todo");
    let (x, y) = s.find("search status:todo").unwrap();
    assert_eq!(s.buffer[(x + 7, y)].fg, DARK.chosen().fg.unwrap(), "the search");
    s.press("4");
    assert_eq!(
        color(&s, "● todo"),
        DARK.chosen().fg,
        "a filter that's on:\n{}",
        s.text()
    );
    s.press("?");
    assert_eq!(color(&s, "1 – 7"), DARK.chosen().fg, "a key:\n{}", s.text());
}

#[test]
fn the_theme_changes() {
    let repo = plan();
    let mut s = main(&repo);
    let background = |s: &Screen| s.buffer[(5, 30)].bg;
    let dark = background(&s);
    command(&mut s, "Change the theme");
    assert_ne!(background(&s), dark);
}

// -- changes made elsewhere -------------------------------------------------------------------------------

#[test]
fn files_changed_elsewhere_show_up() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("3");
    s.app.watch();
    swap(&repo, "T00004", "title: Sub", "title: Edited");
    until(&mut s, "an edit", |s| s.shows("Edited"));
    let (path, other) = (repo.path(&place("T00004")), repo.path(".plan/tasks/000/T00004-x.tmp"));
    fs::write(
        &other,
        repo.read(&place("T00004")).replace("title: Edited", "title: Replaced"),
    )
    .unwrap();
    fs::rename(&other, &path).unwrap(); // as git and hark's own writes do
    until(&mut s, "a replacement", |s| s.shows("Replaced"));
    repo.task("T00077");
    until(&mut s, "a new file", |s| s.shows("T00077"));
    fs::remove_file(repo.path(&place("T00077"))).unwrap();
    until(&mut s, "its removal", |s| !s.shows("T00077"));
}

#[test]
fn lost_notices_read_the_whole_plan() {
    let repo = plan();
    let mut s = main(&repo);
    swap(&repo, "T00004", "title: Sub", "title: Missed");
    s.app.changed([String::new()]); // some were lost, and that's all there is to say
    s.settle();
    assert_eq!(s.app.plan().get("T00004").unwrap().title, "Missed");
}

#[test]
fn a_command_elsewhere_shows_up_and_undo_still_works() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("3");
    s.app.watch();
    s.press(":").say("4").press("enter").press("d").answer("2031-01-01");
    repo.run(&["new", "From a command"]).fine();
    repo.run(&["title", "T00002", "Commanded"]).fine();
    s.press("escape");
    until(&mut s, "a new item", |s| s.shows("From a command"));
    s.press("u");
    assert!(
        !repo.read(&place("T00004")).contains("due:") && s.shows("From a command"),
        "{}",
        s.said()
    );
}

#[test]
fn screens_of_a_removed_item_close_and_others_stay() {
    let repo = plan();
    let mut s = open(&repo, "T00002");
    s.press(":")
        .say("4")
        .press("enter")
        .press(":")
        .say("2")
        .press("enter")
        .sees("T00002 — task");
    fs::remove_file(repo.path(&place("T00004"))).unwrap();
    s.app.changed([place("T00004").replace(".plan/", "")]);
    s.settle();
    s.sees("T00002 — task")
        .press("escape")
        .sees("T00002 — task")
        .press("escape")
        .sees("1 For me");
}

#[test]
fn commits_show_up_while_an_item_is_open() {
    let repo = plan();
    repo.git(&["init", "-q"]);
    repo.commit("Start");
    let mut s = open(&repo, "T00002");
    s.misses("Worked on it");
    repo.commit("Worked on it\n\nRefs: T00002");
    until(&mut s, "the commit", |s| s.shows("Worked on it"));
}

// -- commits ----------------------------------------------------------------------------------------------

fn head(repo: &Repo) -> String {
    repo.git(&["rev-parse", "HEAD"]).out.trim().to_owned()
}

/// The plan in git, with a commit that starts one item, names another, and changes a third's file and one more.
fn committed() -> (Repo, String) {
    let repo = plan();
    repo.git(&["init", "-q"]);
    repo.write(".gitignore", "gitconfig\n");
    repo.commit("Start");
    swap(&repo, "T00004", "title: Sub", "title: Sub, but longer");
    repo.write("src/queue.rs", "one\ntwo\n");
    repo.commit("Keep a queue\n\nWhy it does, *plainly*.\nSee also T00005.\n\nStarts: T00002");
    let sha = head(&repo);
    (repo, sha)
}

fn underlined(s: &Screen, text: &str) -> bool {
    let (x, y) = s.find(text).unwrap();
    s.buffer[(x, y)].modifier.contains(Modifier::UNDERLINED)
}

#[test]
fn a_commit_opens_from_an_item_and_leads_to_others() {
    let (repo, sha) = committed();
    let mut s = open(&repo, "T00002");
    until(&mut s, "the commit", |s| s.shows("Keep a queue"));
    assert!(underlined(&s, &sha[..7]));
    assert!(!underlined(&s, "Keep a queue"));
    // Backwards, the last list comes first: its commits.
    s.press("shift+tab enter").sees("— commit").sees(&sha).sees("Ana");
    s.sees("Why it does, *plainly*.")
        .sees("Starts: T00002")
        .sees("Files (2)");
    s.sees("src/queue.rs").sees("+2 −0");
    let row = |s: &Screen, text: &str| s.lines().into_iter().find(|l| l.contains(text)).unwrap();
    assert!(row(&s, "T00002  First").ends_with("Starts"), "{}", s.text());
    let y = |s: &Screen, text: &str| s.find(text).unwrap().1;
    assert!(y(&s, "Names") < y(&s, "T00002  First"));
    assert!(y(&s, "T00002  First") < y(&s, "T00005  Which way?"));
    assert!(y(&s, "T00005  Which way?") < y(&s, "Changes"));
    assert!(y(&s, "Changes") < y(&s, "T00004  Sub, but longer"));

    // To an item, to its commit, and back a step at a time.
    s.press("tab enter").sees("T00004 — task");
    s.press("escape").sees("— commit");
    s.press("shift+tab enter").sees("T00002 — task");
    until(&mut s, "the commit", |s| s.shows("Keep a queue"));
    s.click(&sha[..7]).click(&sha[..7]).sees("— commit");
    s.press("escape").sees("T00002 — task");
    s.press("escape").sees("— commit");
    s.press("escape").sees("T00002 — task");
    s.press("escape").sees("1 For me");
}

/// Links are marked among other text, and in lists beside it, but not in a view where every row opens.
#[test]
fn what_leads_somewhere_is_underlined() {
    let repo = plan();
    repo.item(
        "T00006",
        "title: Again\nkind: task\nstatus: dropped\nduplicate: T00003",
        "",
    );
    swap(&repo, "T00001", "status: todo", "status: todo\ndue: 2099-01-01");
    let mut s = open(&repo, "T00004");
    let above = "in: T00001 Milestone › T00003 Second";
    s.sees(above).sees("(from T00001)");
    let at = |s: &Screen, text: &str, on: usize| {
        let (x, y) = s.find(text).unwrap();
        (x + u16::try_from(on).unwrap(), y)
    };
    let marked = |s: &Screen, at: (u16, u16)| s.buffer[at].modifier.contains(Modifier::UNDERLINED);
    let click = |s: &mut Screen, at| {
        s.mouse(MouseEventKind::Down(ratatui::crossterm::event::MouseButton::Left), at);
    };
    let (first, title, second) = (at(&s, above, 4), at(&s, above, 11), at(&s, above, 23));
    assert!(marked(&s, first) && !marked(&s, title) && marked(&s, second));
    click(&mut s, title);
    s.sees("T00004 — task");
    click(&mut s, second);
    s.sees("T00003 — task").press("escape");
    click(&mut s, first);
    s.sees("T00001 — milestone").press("escape");
    let from = at(&s, "(from T00001)", 6);
    assert!(marked(&s, from));
    click(&mut s, from);
    s.sees("T00001 — milestone");

    let mut s = open(&repo, "T00006");
    s.sees("duplicate of: T00003 Second")
        .click("T00003 Second")
        .sees("T00003 — task");
    assert!(underlined(&s, "T00002  First"));
    let mut s = main(&repo);
    for key in ["2", "3", "4", "7"] {
        s.press(key);
        let id = if key == "7" { "T00005" } else { "T00002" };
        assert!(!underlined(&s, id), "{key}:\n{}", s.text());
    }
}

#[test]
fn a_hash_in_text_opens_its_commit() {
    let (repo, sha) = committed();
    let short = &sha[..7];
    repo.item(
        "T00006",
        "title: Broke\nkind: task\nstatus: todo",
        &format!("\nIt broke in {short}, not in fffffff or defaced.\n"),
    );
    repo.write("docs/design.md", &format!("# Design\n\nSince {short}.\n"));
    let mut s = open(&repo, "T00006");
    until(&mut s, "the link", |s| underlined(s, short));
    assert!(!underlined(&s, "fffffff") && !underlined(&s, "defaced"));
    s.click("fffffff").sees("T00006 — task");
    s.click(short).sees("— commit").sees("Keep a queue");
    s.press("escape").sees("T00006 — task").press("escape");

    let mut s = open(&repo, "T00002");
    s.click("the design").sees("docs/design.md");
    until(&mut s, "the link", |s| underlined(s, short));
    s.click(short)
        .sees("Keep a queue")
        .press("escape")
        .sees("docs/design.md");
}

#[test]
fn a_problem_leads_to_the_commits_it_names() {
    let repo = plan();
    repo.git(&["init", "-q"]);
    repo.write(".gitignore", "gitconfig\n");
    repo.commit("Start");
    swap(&repo, "T00002", "status: todo", "status: done\nfinished: 2026-01-01");
    repo.commit("Finish it\n\nFixes: T00002");
    repo.git(&["revert", "--no-edit", "HEAD"]);
    let by = head(&repo);
    swap(&repo, "T00002", "status: todo", "status: done\nfinished: 2026-01-01");
    let mut s = main(&repo);
    s.press("!").sees("reverted");
    until(&mut s, "the link", |s| {
        let below = s.lines().iter().rposition(|l| l.contains(&by[..7])).unwrap();
        let x = s.lines()[below].split_once(&by[..7]).unwrap().0.chars().count();
        s.buffer[(u16::try_from(x).unwrap(), u16::try_from(below).unwrap())]
            .modifier
            .contains(Modifier::UNDERLINED)
    });
    let below = s.lines().iter().rposition(|l| l.contains(&by[..7])).unwrap();
    let x = s.lines()[below].split_once(&by[..7]).unwrap().0.chars().count();
    let at = (u16::try_from(x).unwrap(), u16::try_from(below).unwrap());
    s.mouse(MouseEventKind::Down(ratatui::crossterm::event::MouseButton::Left), at);
    s.sees("— commit").sees("Revert \"Finish it\"");
    s.press("escape").sees("1 For me");
}

#[test]
fn a_commit_can_never_send_the_terminal_anything_but_text() {
    let repo = plan();
    repo.git(&["init", "-q"]);
    repo.write(".gitignore", "gitconfig\n");
    let bad = "\u{1b}]0;gone\u{7}\u{1b}[31m\u{9b}31m\u{202e}";
    repo.write("a\u{1b}[31m\tb", "x\n");
    repo.git(&["config", "user.name", &format!("Eve {bad}")]);
    repo.commit(&format!("Bad {bad}\n\n{bad} words\n\nRefs: T00002"));
    let mut s = open(&repo, "T00002");
    until(&mut s, "the commit", |s| s.shows("Bad"));
    s.press("shift+tab enter").sees("— commit").sees("words").sees("Eve");
    for cell in &s.buffer.content {
        assert!(!cell.symbol().chars().any(char::is_control), "{:?}", cell.symbol());
        assert!(!cell.symbol().contains('\u{202e}'));
    }
}

// -- malformed plans, and text that isn't what it seems --------------------------------------------------

#[test]
fn a_cycle_of_parents_still_shows() {
    let repo = plan();
    repo.item("T00100", "title: X\nkind: task\nstatus: todo\nparent: T00101", "");
    repo.item("T00101", "title: Y\nkind: task\nstatus: todo\nparent: T00100", "");
    repo.item("T00102", "title: Z\nkind: task\nstatus: todo\nparent: T00100", "");
    let mut s = main(&repo);
    for key in ["1", "2", "3", "4", "5", "6", "7", "g c", "g s", "g k", "g v"] {
        s.press(key).sees("error");
    }
    open(&repo, "T00102").sees("T00102 — task");
}

#[test]
fn files_can_never_send_the_terminal_anything_but_text() {
    let repo = plan();
    let bad = "\u{1b}]0;gone\u{7}\u{1b}[31m\u{9b}31m\u{202e}";
    repo.item(
        "T00006",
        "title: Doc [/api/v2]\nkind: task\nstatus: todo",
        &format!("\n{bad} :bug: [x](y{bad})\n\n```\n{bad}\n```\n"),
    );
    repo.item("T00007", "title: \"Doc \\e[31m \\a\"\nkind: task\nstatus: todo", "");
    repo.write("docs/design.md", &format!("# Design {bad}\n\n{bad}\n"));
    let mut s = open(&repo, "T00006");
    for keys in [
        "e",
        "escape",
        "t",
        "escape",
        "escape",
        "1",
        "2",
        "3",
        "4",
        "5",
        "6",
        "7",
        "g c",
        "g s",
        "g k",
        "g v",
        "g v enter",
        "escape",
        "!",
    ] {
        s.press(keys);
        for cell in &s.buffer.content {
            assert!(
                !cell.symbol().chars().any(char::is_control),
                "{keys}: {:?}",
                cell.symbol()
            );
        }
        let svg = s.picture(&DARK);
        assert!(!svg.chars().any(|c| c.is_control() && c != '\n'), "{keys}");
    }
    open(&repo, "T00006").sees("[/api/v2]").sees(":bug:");
}

#[test]
fn an_empty_or_unreadable_plan_still_opens() {
    let repo = Repo::new();
    let mut s = main(&repo);
    for key in [
        "1", "2", "3", "4", "5", "6", "7", "g c", "g s", "g k", "g v", "enter", "s", "z", "e", "u", "!",
    ] {
        s.press(key);
    }
    s.press("escape n")
        .say("The first")
        .press("enter")
        .sees("T00001 — task");
    repo.write(".plan/tasks/000/T00009-x.md", "not an item\n");
    repo.write(".plan/config.yml", "stale_days: [\n");
    main(&repo)
        .sees("error")
        .press("!")
        .sees("config.yml")
        .sees("T00009-x.md");
}

// -- sizes --------------------------------------------------------------------------------------------------

#[test]
fn nothing_is_cut_that_should_fit() {
    let repo = plan();
    let question = "Which format should the recorder keep its notes in?";
    repo.item(
        "T00006",
        &format!("title: {question}\nkind: decision\nstatus: todo"),
        "",
    );
    Screen::with(&repo.plan(), &env(None), (80, 24))
        .press("7")
        .sees(question);
    repo.write(".plan/people.yml", "sam: {name: Sam, emails: [sam@example.com]}\n");
    let long = "Long words ".repeat(30);
    repo.item("T00007", &format!("title: {long}end\nkind: task\nstatus: in-progress\nparent: T00001\nestimate: {{total: 3d}}\ndue: 2031-05-06\nlabels: [storage, network]\nassignees: [sam]"), "");
    for size in [(80, 24), (160, 50)] {
        let mut s = Screen::with(&repo.plan(), &env(None), size);
        for key in ["2", "3", "4"] {
            s.press(key).sees("T00007").sees("…").sees("2031");
        }
        s.press("n");
        for field in [
            "Title",
            "Kind",
            "Under",
            "Estimate",
            "Due",
            "Labels",
            "Requires",
            "Assignees",
            "Owner",
            "enter or ctrl+s creates",
        ] {
            s.sees(field);
        }
    }
}

#[test]
fn it_draws_at_any_size() {
    let repo = people();
    repo.item(
        "T00009",
        "title: 日本語の長い題名と絵文字 👩‍👩‍👧 mixed\nkind: decision\nstatus: todo\nparent: T00001",
        "\n| a | b |\n|---|---|\n| 1 | 日本 |\n",
    );
    for size in [(1, 1), (19, 7), (20, 8), (33, 12), (61, 9), (80, 24), (300, 90)] {
        let mut s = Screen::with(&repo.plan(), &env(None), size);
        for keys in "1 2 3 4 5 6 7 8 ? end escape ctrl+p down escape / escape n tab tab escape M escape ! escape : 9 enter e escape o escape [ escape".split(' ') {
            s.press(keys);
        }
    }
}

#[test]
fn the_footer_keeps_the_keys_key() {
    let repo = plan();
    for width in [40, 60, 80, 200] {
        let mut s = Screen::with(&repo.plan(), &env(None), (width, 20));
        let last = s.lines().pop().unwrap();
        assert!(last.trim_start().starts_with("? Keys"), "{width}: {last}");
        s.press("q");
        assert!(s.app.is_over());
    }
}

// -- settings -------------------------------------------------------------------------------------------------

#[test]
fn settings_choose_the_keys_and_the_first_view() {
    let repo = plan();
    repo.item("T00006", "title: Finished\nkind: task\nstatus: done", "");
    let mine = repo.path("mine.yml");
    fs::write(
        &mine,
        "keys: {watch: enter, status: S}\ntui: {opening_tab: outline, hide_done: true}\n",
    )
    .unwrap();
    let env = Arc::new(Env {
        config: Some(mine),
        ..Env::default()
    });
    let mut s = Screen::with(&repo.plan(), &env, (160, 50));
    let said: Vec<&str> = s.app.messages().map(|(_, m)| m).collect();
    assert!(
        said.iter().any(|m| m.contains("watch") && m.contains("enter")) && !said.iter().any(|m| m.contains("status")),
        "{said:?}"
    );
    s.sees("▾")
        .misses("Finished")
        .sees("S Status")
        .press("S")
        .sees("Status of");
}

/// A key that's typed in a dialog is text there, not what it does elsewhere.
#[test]
fn keys_in_a_dialog_are_typed() {
    let repo = plan();
    let mut s = open(&repo, "T00002");
    s.press("t ctrl+u")
        .say("q?!/:u.z1")
        .sees("q?!/:u.z1")
        .press("escape")
        .sees("T00002 — task");
    assert!(!s.app.is_over());
}

// -- big plans -------------------------------------------------------------------------------------------------

fn big(many: usize) -> Repo {
    let repo = Repo::new();
    for n in 1..=many {
        let id = format!("T{n:05X}");
        let bucket = &id[1..4];
        let parent = if n > 20 {
            format!("\nparent: T{:05X}", n % 20 + 1)
        } else {
            String::new()
        };
        let kind = if n <= 20 { "milestone" } else { "task" };
        repo.write(
            &format!(".plan/tasks/{bucket}/{id}-x.md"),
            &format!("---\nid: {id}\ntitle: Item {n}\nkind: {kind}\nstatus: todo{parent}\n---\n\n# {id}: Item {n}\n"),
        );
    }
    repo
}

#[test]
fn a_big_plan_is_worked_out_behind_the_screen() {
    let repo = big(3000);
    let env = env(None);
    let app = App::new(Loaded::load(&repo.plan(), &env), DARK, None, None);
    let mut s = Screen {
        app,
        buffer: ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 120, 40)),
        typing: None,
    };
    let frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let mut spun = false;
    for key in ["5", "6", "3"] {
        s.app.key(hark_tui::Key::parse(key).expect("a key"));
        s.draw();
        spun |= frames.iter().any(|f| s.shows(f));
        s.settle();
        assert!(!frames.iter().any(|f| s.shows(f)), "{key}");
    }
    assert!(spun, "nothing was waited for");
    s.press("home").sees("▸").misses("T00028"); // folded at first, being so many
    s.press("space").sees("T00028");
    s.app.key(hark_tui::Key::parse("/").expect("a key"));
    s.app.work(Duration::ZERO);
    s.say("item 299")
        .sees("items match")
        .press("enter 4")
        .sees("T00BB7")
        .misses("T00001  ")
        .press("/ ctrl+u enter 3");
    s.press("end pageup");
    assert!(!s.current().is_empty());
    s.press(":").say("BB8").press("enter").press("d").answer("2031-01-01");
    assert!(
        fs::read_to_string(repo.path(".plan/tasks/00B/T00BB8-x.md"))
            .unwrap()
            .contains("due: 2031-01-01")
    );
    assert_eq!(
        s.app.messages().filter(|(how, _)| *how == MessageLevel::Error).count(),
        0
    );
}

// -- pictures -------------------------------------------------------------------------------------------------

#[test]
fn a_screenshot_is_saved() {
    let repo = plan();
    let mut s = main(&repo);
    command(&mut s, "Save a screenshot");
    let name = s.said().trim_start_matches("Saved ").trim_end_matches('.').to_owned();
    let saved = fs::read_to_string(&name).unwrap();
    fs::remove_file(&name).unwrap();
    assert!(saved.starts_with("<svg") && saved.contains("Outline") && !saved.contains("Search for commands"));
}

#[test]
fn a_picture_is_of_the_screen() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("3");
    let (dark, light) = (s.picture(&DARK), s.picture(&LIGHT));
    assert!(dark.starts_with("<svg") && dark.contains("Outline") && dark != light);
    assert!(s.buffer.content.iter().any(|c| c.modifier.contains(Modifier::BOLD)));
}

/// Numbers that stand for nothing in particular, the same each time.
fn scattered(seed: u64) -> impl FnMut(usize) -> usize {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    move |below| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        usize::try_from(x >> 33).unwrap() % below
    }
}

/// Anything may be pressed, anywhere, at any size, with files changing meanwhile: it never falls over,
/// and what it has written is always a sound plan.
#[test]
fn any_keys_at_all_leave_a_sound_plan() {
    let keys = "1 2 3 4 5 6 7 8 enter enter escape escape up down left right home end pageup pagedown tab shift+tab space \
                s n e t x m r R p d l a o w u ctrl+r z Z . / : ? ! M W + - [ ] c y ctrl+s ctrl+p ctrl+d ctrl+u ctrl+k ctrl+z ctrl+y \
                backspace delete ctrl+left shift+right shift+home ctrl+x ctrl+v @ a 3 d 2 T 0 , ; ctrl+w ctrl+home ctrl+end";
    let keys: Vec<&str> = keys.split_whitespace().collect();
    for seed in 1..=std::env::var("SEEDS").map_or(24, |n| n.parse().unwrap()) {
        let repo = people();
        repo.item(
            "T00005",
            "title: Which?\nkind: decision\nstatus: todo\nparent: T00001",
            "\n## Outcome\n",
        );
        repo.item(
            "T00006",
            "title: Over\nkind: task\nstatus: done\nparent: T00001\nfinished: 2026-01-01",
            "\n[d](../../../docs/d.md#x)\n",
        );
        repo.write(
            "docs/d.md",
            "# D\n\n## X\n\n- a\n  - b\n\n> quoted `code`\n\n```rust\nfn x() {}\n```\n\n| a | b |\n|---|:-:|\n| 1 | 2 |\n",
        );
        let mut any = scattered(seed);
        let size = (
            u16::try_from(10 + any(150)).unwrap(),
            u16::try_from(4 + any(50)).unwrap(),
        );
        let env = env(None);
        let app = App::new(Loaded::load(&repo.plan(), &env), DARK, None, None);
        let mut s = Screen::started(
            app.with(no_browser, |_, _, _| {
                Err(hark_core::editor::EditorError::Scratch(
                    std::io::ErrorKind::Other.into(),
                ))
            })
            .saving_pictures_in(repo.path("")),
            size,
        );
        let mut pressed = Vec::new();
        for n in 0..250 {
            let key = keys[any(keys.len())];
            pressed.push(key);
            if std::env::var("TELL").is_ok() {
                println!("{seed} {size:?} {n} {key}");
            }
            s.press(key);
            if any(12) == 0 {
                let at = (
                    u16::try_from(any(size.0.into())).unwrap(),
                    u16::try_from(any(size.1.into())).unwrap(),
                );
                let button = MouseEventKind::Down(ratatui::crossterm::event::MouseButton::Left);
                s.mouse(
                    [button, button, MouseEventKind::ScrollDown, MouseEventKind::ScrollUp][any(4)],
                    at,
                );
            }
            if any(60) == 0 {
                repo.run(&["label", "add", &format!("l{n}"), "T00003"]);
                s.app.changed([String::new()]);
            }
        }
        let plan = Plan::load(&repo.plan(), &env);
        assert_eq!(plan.full_report().errors(), [], "seed {seed}: {}", pressed.join(" "));
    }
}

/// A change on disk that's known of, but not read yet, is what an edit starts from.
#[test]
fn an_edit_starts_from_whats_on_disk() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("n").say("New one");
    swap(&repo, "T00003", "status: todo", "status: done\nlabels: [theirs]");
    swap(&repo, "T00003", "requires: [T00002]\n", "");
    swap(&repo, "T00003", "- Requires: [T00002: First](T00002-x.md)", "");
    repo.item("T00006", "title: Theirs\nkind: task\nstatus: todo", "");
    s.app.changed([
        place("T00003").replace(".plan/", ""),
        place("T00006").replace(".plan/", ""),
    ]);
    s.press("enter").sees("T00007 — task");
    assert!(
        repo.read(".plan/tasks/000/T00007-new-one.md")
            .contains("title: New one")
    );
    assert!(repo.read(&place("T00006")).contains("title: Theirs"));
}

/// The first thing typed in an editor can be taken back, as any other.
#[test]
fn the_first_thing_typed_is_undone_alone() {
    let repo = plan();
    let mut s = open(&repo, "T00003");
    s.press("e")
        .sees("After [the first]")
        .say("Mine")
        .sees("MineAfter [the"); // with no key before it, which would have ended any typing
    s.press("ctrl+z").misses("Mine").sees("After [the first]");
}

/// The people to mention are a box beside the text, as wide as names need, with room around it.
#[test]
fn the_people_to_mention_fit_any_screen() {
    let repo = people();
    for (wide, most) in [(160, 60), (44, 36)] {
        let mut s = Screen::with(&repo.plan(), &env(None), (wide, 30));
        s.press(":").say("3").press("enter").press("e").say("@").sees("ana");
        let row = s.text().lines().position(|l| l.contains("ana")).unwrap();
        let row = u16::try_from(row).unwrap();
        let raised: Vec<u16> = (0..wide)
            .filter(|x| s.buffer[(*x, row)].bg != s.buffer[(0, row)].bg)
            .collect();
        assert!(
            !raised.is_empty() && raised.len() <= most,
            "{wide}: {raised:?}\n{}",
            s.text()
        );
        assert!(raised.last().unwrap() < &(wide - 2), "{wide}: {raised:?}");
    }
}

/// What's kept of a big plan's text is of the files as they were: one changed since is read.
#[test]
fn a_search_of_text_sees_a_later_change() {
    let repo = Repo::with_git();
    (1..=510).for_each(|n| {
        drop(repo.item(
            &format!("T{n:05X}"),
            &format!("title: Item{n}\nkind: task\nstatus: todo"),
            "\nzebra\n",
        ))
    });
    std::thread::sleep(Duration::from_millis(2100));
    repo.run(&["index"]).fine();
    repo.run(&["list", "--where", "text:zebra"]).fine();
    let mut s = main(&repo);
    s.press("/")
        .say("text:okapi")
        .press("enter")
        .misses("T00005")
        .misses("Item5");
    swap(&repo, "T00005", "zebra", "okapi");
    s.app.changed([place("T00005").replace(".plan/", "")]);
    s.settle();
    s.sees("T00005")
        .press("/ ctrl+u")
        .say("text:zebra")
        .press("enter")
        .sees("T00004")
        .misses("T00005");
}

// -- an id that becomes another item's ------------------------------------------------------------

/// The fourth item, as someone here knew it, gets another id, and what someone else made has its old one:
/// as a merge does.
fn taken_over(repo: &Repo) {
    let mine = repo.read(".plan/tasks/000/T00004-x.md");
    fs::remove_file(repo.path(".plan/tasks/000/T00004-x.md")).unwrap();
    repo.write(".plan/tasks/000/T00009-x.md", &mine.replace("T00004", "T00009"));
    let theirs = "---\nid: T00004\ntitle: Theirs\nkind: task\nstatus: todo\n---\n\n# T00004: Theirs\n\nTheir words.\n";
    repo.write(".plan/tasks/000/T00004-theirs.md", theirs);
}

const THEIRS: &str = ".plan/tasks/000/T00004-theirs.md";

fn told(s: &Screen, text: &str) -> bool {
    s.app.messages().any(|(_, said)| said.contains(text))
}

#[test]
fn a_page_follows_its_item_to_a_new_id() {
    let repo = plan();
    let mut s = open(&repo, "T00004");
    taken_over(&repo);
    s.app.changed([String::new()]);
    s.settle();
    assert!(s.said().contains("T00004 is T00009 now"), "{}", s.said());
    s.sees("Sub").misses("Their words");
    assert_eq!(s.current(), "T00009");
}

/// By someone with a newer hark, while this one is open.
#[test]
fn a_plan_that_was_migrated_is_shown_no_more() {
    let repo = plan();
    let mut s = open(&repo, "T00004");
    s.sees("Sub");
    let settings = repo.read(".plan/config.yml");
    repo.write(".plan/config.yml", &format!("format: 0.4.0\n{settings}"));
    s.app.changed(["config.yml".to_owned()]);
    s.settle();
    assert!(told(&s, "format 0.4.0"), "{}", s.said());
    s.misses("Sub");
    // And back, as when another branch is checked out.
    repo.write(".plan/config.yml", &settings);
    s.app.changed(["config.yml".to_owned()]);
    s.settle();
    s.press("3").sees("Sub");
}

/// Whether or not the screen has heard of it yet.
#[test]
fn words_never_go_into_another_item() {
    for heard in [true, false] {
        let repo = plan();
        let mut s = open(&repo, "T00004");
        s.press("e").press("ctrl+end").say("Mine");
        taken_over(&repo);
        if heard {
            s.app.changed([String::new()]);
            s.settle();
        }
        s.press("ctrl+s");
        assert!(!repo.read(THEIRS).contains("Mine"), "{heard}: {}", repo.read(THEIRS));
        if !heard {
            assert!(told(&s, "T00004 is another item now: Theirs"));
            s.press("ctrl+s"); // it has followed
        }
        assert!(
            repo.read(".plan/tasks/000/T00009-x.md").contains("Mine"),
            "{heard}: {}",
            s.said()
        );
    }
}

#[test]
fn a_status_chosen_for_one_item_isnt_anothers() {
    let repo = plan();
    let mut s = open(&repo, "T00004");
    s.press("s");
    taken_over(&repo);
    s.press("down enter");
    assert!(repo.read(THEIRS).contains("status: todo"), "{}", repo.read(THEIRS));
    assert!(told(&s, "T00004 is another item now"));
}

#[test]
fn search_and_views_open_from_an_items_page() {
    let repo = plan();
    let mut s = open(&repo, "T00003");
    let watched = repo.files();
    s.press("/").say("who").press("enter");
    assert_eq!(repo.files(), watched, "{}", s.said());
    s.press("escape");
    let mut s = open(&repo, "T00003");
    s.press("7").sees("Which way?").misses("T00003: Second");
}

#[test]
fn a_whole_id_is_that_item_or_none() {
    let repo = plan();
    repo.write(".plan/tasks/000/T00006-x.md", "---\nid: T00006\n---\n");
    let mut s = Screen::of(&repo.plan());
    s.press(":").say("T00007").press("enter");
    assert_eq!(s.said(), "No item T00007.");
    s.press("escape :").say("T00006").press("enter");
    assert!(s.said().contains("T00006's file has errors"), "{}", s.said());
    s.press("escape :").say("T00005").press("enter");
    assert_eq!(s.current(), "T00005");
}

// -- the same everywhere: docs/tui.md ---------------------------------------------------------------------

fn style_of(s: &Screen, words: &str) -> ratatui::style::Style {
    let at = s.find(words).unwrap_or_else(|| panic!("no {words}:\n{}", s.text()));
    s.buffer[at].style()
}

fn is_link(s: &Screen, words: &str) -> bool {
    let style = style_of(s, words);
    style.fg == DARK.link().fg && style.add_modifier.contains(Modifier::UNDERLINED)
}

/// Over a list, blue says that the keyboard is in it; and what opens an item is marked as a link.
#[test]
fn a_heading_says_where_the_keyboard_is() {
    let repo = plan();
    let mut s = main(&repo);
    let (there, elsewhere) = (DARK.heading(true).fg, DARK.heading(false).fg);
    s.press("g v down down down").sees("Linked from");
    assert_eq!(style_of(&s, "Linked from").fg, elsewhere);
    assert!(is_link(&s, "T00002"), "{}", s.text());
    s.press("tab");
    assert_eq!(style_of(&s, "Linked from").fg, there);

    s.press("tab enter").sees("docs/design.md");
    assert_eq!(style_of(&s, "Linked from").fg, elsewhere);
    assert!(is_link(&s, "T00002"), "{}", s.text());
    s.press("tab");
    assert_eq!(style_of(&s, "Linked from").fg, there);
    s.press("c");
    assert_eq!(style_of(&s, "Contents").fg, there);
    assert_eq!(style_of(&s, "Linked from").fg, elsewhere);
}

/// One that can't be read has no page to open.
#[test]
fn a_problem_that_opens_an_item_is_a_link() {
    let repo = plan();
    swap(&repo, "T00002", "status: todo", "status: todo\ndue: 2020-13-45");
    let mut s = main(&repo);
    s.press("!").sees("Problems (2)");
    let marked = |s: &Screen, id: &str| {
        let start = format!("error    {id}");
        let (x, y) = s.find(&start).unwrap_or_else(|| panic!("{}", s.text()));
        s.buffer[(x + 9, y)].modifier.contains(Modifier::UNDERLINED)
    };
    assert!(marked(&s, "T00003") && !marked(&s, "T00002"), "{}", s.text());
}

#[test]
fn what_a_decision_holds_up_is_a_warning_wherever_its_said() {
    let repo = plan();
    swap(&repo, "T00002", "status: todo", "status: todo\nrequires: [T00005]");
    let mut s = main(&repo);
    let warning = DARK.drawn(hark_core::show::style::Style::WARNING).fg;
    for view in ["2", "7"] {
        s.press(view).sees("holds up ");
        assert_eq!(style_of(&s, "holds up ").fg, warning, "{}", s.text());
    }
}

/// Whatever is open says how to leave it, and what enter does.
#[test]
fn every_dialog_says_its_keys() {
    let repo = people();
    swap(&repo, "T00003", "status: todo", "status: todo\nrequires: [T00002]");
    let mut s = open(&repo, "T00003");
    for key in [
        "s", "m", "a", "d", "R", "r", "p", "t", "l", "i", "n", ":", "ctrl+p", "o",
    ] {
        let before = s.text();
        s.press(key);
        assert_ne!(s.text(), before, "{key} opens nothing");
        let said = s.lines().iter().any(|l| {
            let l = l.to_string();
            l.contains("enter") && (l.contains("escape cancels") || l.contains("escape closes"))
        });
        assert!(said, "{key}:\n{}", s.text());
        s.press("escape");
        assert_eq!(s.text(), before, "{key} left something");
    }
    for key in ["?", "!"] {
        s.press(key).sees("or escape closes").press("escape");
    }
    s.press("/").sees("enter applies · escape cancels").press("escape");
    s.press("6 W").sees("enter applies · escape cancels").press("escape");
}

#[test]
fn tab_has_one_name() {
    let repo = plan();
    let mut s = main(&repo);
    for view in ["1", "2", "4", "5", "g v"] {
        s.press(view).sees("tab Next list");
    }
    for view in ["3", "6", "7", "g k"] {
        s.press(view).misses("tab Next list");
    }
    s.press("g v enter").sees("docs/design.md").sees("tab Next list");
    open(&repo, "T00002").sees("tab Next list");
}

/// Where its first row would be, in gray.
#[test]
fn an_empty_list_says_so_in_one_place() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("/").say("nosuchword").press("enter");
    for (view, below) in [("3", 0), ("7", 0), ("6", 3), ("4", 1)] {
        s.press(view).sees("Nothing matches nosuchword.");
        let (_, y) = s.find("Nothing matches").unwrap();
        let line = s.lines().iter().position(|l| l.contains("━━")).unwrap();
        assert_eq!(usize::from(y), line + 1 + below, "{view}:\n{}", s.text());
        assert_eq!(style_of(&s, "Nothing matches").fg, DARK.faint().fg, "{view}");
    }
}

#[test]
fn whats_longer_than_its_room_says_so() {
    let repo = plan();
    let mut last = "T00005".to_owned();
    for n in 6..14 {
        let id = format!("T{n:05X}");
        repo.item(
            &id,
            &format!("title: Next\nkind: task\nstatus: todo\nrequires: [{last}]"),
            "",
        );
        last = id;
    }
    for n in 32..80 {
        repo.item(&format!("T{n:05X}"), "title: Many\nkind: task\nstatus: todo", "");
    }
    let mut s = main(&repo);
    s.press("g k").sees("←→ 1–").sees("▐");
    s.press("right right right right right right right right")
        .sees("steps")
        .misses("←→ 1–");
    s.press("ctrl+p").sees("Commands").sees("▐");
}

/// The palette's key is on every screen, so it makes way for keys that aren't.
#[test]
fn the_palette_is_the_first_to_leave_the_bottom_bar() {
    let repo = plan();
    let at = |wide| Screen::with(&repo.plan(), &env(None), (wide, 40));
    at(160).sees("e/E Edit").sees("q Quit").sees("^p commands");
    at(120)
        .sees("tab Next list")
        .sees("u Undo")
        .sees("q Quit")
        .misses("^p commands");
    let mut s = at(120);
    s.press("?");
    let told = s.lines().iter().any(|l| l.contains('│') && l.contains("ctrl+p"));
    assert!(told, "{}", s.text());
}

// -- what the audits before 0.3 found -----------------------------------------------------------------------

/// Whatever's been chosen in a form is as much work as what's typed.
#[test]
fn a_form_asks_before_losing_whats_chosen() {
    let repo = grouped();
    let mut s = open(&repo, "T00006");
    let kind = "tab right";
    let under = "tab tab ctrl+u T";
    for (opens, changes, title) in [
        ("n", kind, "New item"),
        ("n", under, "New item"),
        ("n", "tab tab tab tab tab tab right", "New item"),
        ("l", "right", "Labels for T00006"),
        ("l", "tab tab x", "Labels for T00006"),
    ] {
        s.press(opens).sees(title).press("escape").misses(title);
        s.press(opens).press(changes).press("escape");
        s.sees("will be lost").press("n").sees(title);
        s.press("ctrl+q").sees("Quit without saving?").press("n").sees(title);
        assert!(!s.app.is_over());
        s.press("escape y").misses(title);
    }
}

#[test]
fn the_palette_shows_whats_chosen_in_any_window() {
    let repo = plan();
    for height in 8..=24 {
        let mut s = Screen::with(&repo.plan(), &env(None), (80, height));
        s.press("ctrl+p").say("install git hooks").sees("Install git hooks");
        s.press("ctrl+u").sees("▐");
        for line in s.lines().iter().filter(|l| l.contains("enter runs it")) {
            let inside = line.split('│').nth(1).unwrap();
            assert!(!inside.contains('▐'), "{height}:\n{}", s.text());
        }
    }
}

#[test]
fn a_page_moves_through_what_a_dialog_lists() {
    let repo = plan();
    let mut s = Screen::with(&repo.plan(), &env(None), (100, 24));
    s.press("ctrl+p");
    let first = s.text();
    s.press("pagedown");
    assert_ne!(s.text(), first);
    s.press("pageup");
    assert_eq!(s.text(), first);
}

/// Lists that together are taller than the page.
#[test]
fn a_page_of_lists_says_theres_more() {
    let repo = plan();
    let mut s = Screen::with(&repo.plan(), &env(None), (72, 14));
    s.press("2").sees("▐");
    Screen::with(&repo.plan(), &env(None), (72, 50)).press("2").misses("▐");
}

/// The lists that git fills stay as they are while it's asked again.
#[test]
fn an_items_commits_stay_while_git_is_asked_again() {
    let (repo, _) = committed();
    let mut s = open(&repo, "T00002");
    until(&mut s, "the commit", |s| s.shows("Keep a queue"));
    // Not settled: git hasn't answered again yet.
    for key in ["?", "escape"] {
        s.app.key(hark_tui::Key::parse(key).expect("a key"));
        s.draw();
    }
    s.sees("Keep a queue").misses("asking git");
}

#[test]
fn a_commit_that_isnt_there_says_so_and_stops_reading() {
    let (repo, sha) = committed();
    let mut s = open(&repo, "T00002");
    until(&mut s, "the commit", |s| s.shows("Keep a queue"));
    repo.git(&["checkout", "-q", "--orphan", "other"]);
    repo.git(&["branch", "-D", "main"]);
    repo.git(&["reflog", "expire", "--expire=now", "--all"]);
    repo.git(&["gc", "-q", "--prune=now"]);
    s.click(&sha[..7]).click(&sha[..7]);
    until(&mut s, "word of it", |s| s.said().contains("There's no commit"));
    s.misses("reading the commit");
}

#[test]
fn choosing_people_fits_a_short_window() {
    let repo = people();
    let more: String = (0..12)
        .map(|n| format!("p{n}: {{name: Person {n}, emails: [p{n}@example.com]}}\n"))
        .collect();
    repo.write(".plan/people.yml", &(repo.read(".plan/people.yml") + &more));
    for height in 12..=24 {
        let mut s = Screen::with(&repo.plan(), &env(None), (90, height));
        s.press(": 3 enter").press("a").say("nosuch").press("enter");
        let lines = s.lines();
        let border = lines
            .iter()
            .find_map(|l| l.split_once('╰')?.1.split_once('╯'))
            .unwrap()
            .0;
        assert_eq!(border.trim_matches('─'), "", "{height}:\n{}", s.text());
        s.sees("escape cancels").sees("nosuch");
    }
}

/// What's finished while the question is open wasn't asked about.
#[test]
fn only_what_was_asked_about_is_archived() {
    let repo = Repo::new();
    repo.item("T00001", "title: Old\nkind: task\nstatus: done", "");
    repo.item("T00002", "title: New\nkind: task\nstatus: in-progress", "");
    let mut s = main(&repo);
    command(&mut s, "Archive finished work");
    s.sees("Archive 1 finished item?").sees("T00001");
    repo.run(&["status", "done", "T00002"]).fine();
    s.press("y");
    assert!(repo.path(".plan/archive/000/T00001-x.md").exists(), "{}", s.said());
    assert!(repo.path(".plan/tasks/000/T00002-x.md").exists(), "{}", s.said());
}

/// Undo doesn't take it back.
#[test]
fn archiving_starts_on_no() {
    let repo = Repo::new();
    repo.item("T00001", "title: Old\nkind: task\nstatus: done", "");
    let mut s = main(&repo);
    command(&mut s, "Archive finished work");
    s.sees("Archive 1 finished").press("enter").misses("Archive 1 finished");
    command(&mut s, "Archive finished work");
    s.press("escape").misses("Archive 1 finished");
    assert!(!repo.path(".plan/archive").exists());
}

/// The question at the end of a longer form gives all of it up, by a no as by escape.
#[test]
fn a_no_at_the_end_of_a_form_says_nothing_changed() {
    let repo = people();
    let before = repo.files();
    for no in ["enter", "n", "escape"] {
        let mut s = main(&repo);
        command(&mut s, "Remove a person");
        s.say("meg").press("enter").sees("Remove meg from people.yml?");
        s.press(no).sees("Nothing changed.");
    }
    assert_eq!(repo.files(), before);
}

#[test]
fn a_dialog_says_what_enter_does() {
    let repo = people();
    let mut s = open(&repo, "T00003");
    s.press("x").sees("why?").sees("enter drops it").press("escape");
    s.press("X")
        .sees("is a duplicate of")
        .sees("enter creates it")
        .press("escape");
    command(&mut s, "Edit a person");
    s.sees("Edit whom?").sees("enter goes on").misses("empty clears");
}

/// Whatever else there's no room for, how to leave is there.
#[test]
fn a_narrow_dialog_still_says_how_to_leave() {
    let repo = people();
    for wide in [48, 60, 70] {
        for key in ["n", "m", "a", "t", "l"] {
            let mut s = Screen::with(&repo.plan(), &env(None), (wide, 30));
            s.press(": 3 enter").press(key).sees("enter").sees("escape c");
            assert!(
                s.shows("escape cancels") || s.shows("escape closes"),
                "{wide} {key}:\n{}",
                s.text()
            );
        }
    }
}

#[test]
fn stack_and_now_keep_to_the_item_chosen() {
    let repo = plan();
    let mut s = main(&repo);
    s.press("2");
    while s.current() != "T00002" {
        s.press("down");
    }
    let row = |s: &Screen| s.find("T00002").unwrap().1;
    let was = row(&s);
    repo.run(&["status", "in-progress", "T00002"]).fine();
    s.app.changed([String::new()]);
    until(&mut s, "the change", |s| {
        s.app.plan().get("T00002").unwrap().status == Status::InProgress
    });
    s.settle();
    assert!(row(&s) != was, "it's in another section:\n{}", s.text());
    assert_eq!(s.current(), "T00002", "{}", s.text());

    let repo = big(600);
    let mut s = main(&repo);
    s.press("g k");
    until(&mut s, "the steps", |s| !s.current().is_empty());
    s.press("down down");
    let at = s.current();
    repo.run(&["new", "Another"]).fine();
    until(&mut s, "the new one", |s| s.app.plan().len() > 600);
    until(&mut s, "the steps again", |s| !s.current().is_empty());
    assert_eq!(s.current(), at);
}

#[test]
fn coverage_of_one_item_speaks_only_of_it() {
    let repo = plan();
    let mut s = Screen::at(&repo.plan(), Some("T00003"), None);
    s.press("g v")
        .sees("Nothing in T00003 Second links to a design document.");
}

#[test]
fn dates_never_cover_the_bottom_bar() {
    let repo = plan();
    swap(&repo, "T00002", "status: todo", "status: todo\ndue: 2030-01-01");
    for height in 6..14 {
        let mut s = Screen::with(&repo.plan(), &env(None), (80, height));
        s.press("6");
        let last = s.lines().pop().unwrap();
        assert!(!last.contains("today"), "{height}: {last}");
    }
}

/// If the change is refused, the answers aren't lost with it.
#[test]
fn a_refused_answer_stays_to_be_tried_again() {
    let repo = plan();
    let mut s = open(&repo, "T00005");
    s.press("s end enter")
        .sees("What was decided?")
        .say("Left, at the fork");
    let before = repo.read(&place("T00005"));
    repo.write(&place("T00005"), "---\ntitle: [\n---\n");
    s.press("enter").sees("Left, at the fork");
    repo.write(&place("T00005"), &before);
    s.settle();
    s.press("enter").misses("What was decided?");
    assert!(repo.read(&place("T00005")).contains("Left, at the fork"));
}

#[test]
fn the_mouse_answers_and_chooses() {
    let repo = grouped();
    let mut s = open(&repo, "T00006");
    s.press("l").click("feature").press("enter");
    let labels = &s.app.plan().get("T00006").unwrap().labels;
    assert!(
        labels.iter().any(|l| l == "feature") && labels.iter().all(|l| l != "bug"),
        "{labels:?}"
    );
    s.press("n")
        .click("decision")
        .press("escape")
        .sees("will be lost")
        .click(" No ")
        .sees("New item");
    s.press("escape").click(" Yes ").misses("New item");
    s.press("ctrl+p")
        .say("keys")
        .click("Keys")
        .sees("open the selected item");
    s.press("escape").click("e/E Edit").sees("ctrl+s saves");
}

/// At any width, the palette's key never takes the room of another.
#[test]
fn the_bottom_bar_fits_at_any_width() {
    let repo = plan();
    let mut s = Screen::with(&repo.plan(), &env(None), (200, 20));
    for wide in 40..=200 {
        s.buffer.resize(ratatui::layout::Rect::new(0, 0, wide, 20));
        s.draw();
        let bar = s.lines().pop().unwrap();
        assert!(bar.contains("? Keys"), "{wide}: {bar}");
        assert!(!bar.contains("^p commands") || bar.contains("q Quit"), "{wide}: {bar}");
    }
    s.sees("^p commands");
}

#[test]
fn stack_counts_the_steps_at_any_width() {
    let repo = plan();
    for wide in [36, 73, 74, 110] {
        let mut s = Screen::with(&repo.plan(), &env(None), (wide, 30));
        s.press("g k");
        let all = !s.shows(" steps");
        s.press("right right right right");
        assert_eq!(all, !s.shows(" steps"), "{wide}:\n{}", s.text());
        s.press("left left left left");
        assert!(all || s.shows("←→ 1"), "{wide}:\n{}", s.text());
    }
}

#[test]
fn what_isnt_there_is_said_in_gray() {
    let repo = plan();
    let mut s = main(&repo);
    s.press(":").say("zzz").sees("No item matches.");
    assert_eq!(style_of(&s, "No item matches.").fg, DARK.faint().fg);
    s.press("escape").press("M").sees("Nothing yet.");
    assert_eq!(style_of(&s, "Nothing yet.").fg, DARK.faint().fg);
}

/// Enter does nothing for a problem that's about no item.
#[test]
fn a_problem_about_no_item_doesnt_offer_to_open_one() {
    let repo = plan();
    repo.write(".plan/people.yml", "ana: [\n");
    let mut s = main(&repo);
    s.press("!").sees("people.yml").misses("enter opens the item");
}

/// Many changes to items, of every kind and in any order, each to what the ones before left: undone one by one, every file is byte
/// for byte as it was before each, and done again, as it was after.
#[test]
fn a_long_mix_of_changes_is_undone_and_done_again() {
    // On an item's page: a name, the keys, what's typed, and the keys that end it.
    const CHANGES: &[(&str, &[(&str, &str)])] = &[
        ("start", &[("s home down enter", "")]),
        ("back to todo", &[("s home enter", "")]),
        ("hand off", &[("s home down down tab ctrl+u", "ana"), ("enter", "")]),
        ("done", &[("s home down down down enter", "")]),
        ("all of it done", &[("s end enter", "Left."), ("enter", "")]),
        ("due", &[("d ctrl+u", "2031-01-01"), ("enter", "")]),
        ("not due", &[("d ctrl+u enter", "")]),
        ("estimate", &[("p ctrl+u", "3d/1d"), ("enter", "")]),
        ("title", &[("t ctrl+u", "Called — “another” thing"), ("enter y", "")]),
        ("new under it", &[("n", "Another"), ("enter", "")]),
        ("new at the top", &[("N", "Apart"), ("enter", "")]),
        ("drop", &[("x", "not needed"), ("enter", "")]),
        ("impact", &[("i up enter", "")]),
        ("labels", &[("l ctrl+u", "io net"), ("enter", "")]),
        ("other labels", &[("l ctrl+u", "net"), ("enter", "")]),
        ("require", &[("r", "T00002"), ("enter", "")]),
        ("event", &[("r", "event it's here 2099-01-01"), ("enter", "")]),
        ("unrequire", &[("R enter", "")]),
        ("move", &[("m ctrl+u", "T00001"), ("enter", "")]),
        ("to the top", &[("m ctrl+u enter", "")]),
        ("assign", &[("a ctrl+u", "meg ana"), ("enter", "")]),
        ("owner", &[("o enter ctrl+u", "ana"), ("enter", "")]),
        ("watch", &[("w", "")]),
        (
            "text",
            &[("e ctrl+end", "\u{e9}t\u{e9} @ana, a last line"), ("ctrl+s", "")],
        ),
    ];
    let mut worked = std::collections::BTreeSet::new();
    for seed in 1..=std::env::var("SEEDS").map_or(2, |n| n.parse().unwrap()) {
        let repo = people();
        repo.item(
            "T00005",
            "title: Which?\nkind: decision\nstatus: todo\nparent: T00001",
            "\nSee [T00003: B](T00003-x.md).\n\n## Outcome\n",
        );
        // With what an editor may leave: spaces, a comment, no line break at the end, those of Windows.
        repo.item(
            "T00006",
            "title:   Over  # for now\nkind: task\nstatus: done\nfinished: 2026-01-01",
            "\nIt was.  ",
        );
        repo.write(
            &place("T00004"),
            "---\r\nid: T00004\r\ntitle: Windows\r\nkind: task\r\nstatus: todo\r\ndue: 2030-05-05\r\nrequires: [T00006]\r\n---\r\n\r\n# T00004: Windows\r\n\r\n## Links\r\n\r\n- Requires: [T00006: Over](T00006-x.md)\r\n",
        );
        sound(&repo);
        let mut any = scattered(seed);
        let mut s = main(&repo);
        let mut states = vec![repo.files()];
        let mut names = Vec::new();
        let mut id = 1;
        for n in 0..3 * CHANGES.len() {
            // Each as often as any other, and often to the same item as the one before.
            let (mut name, mut steps) = CHANGES[(n * 5 + n / CHANGES.len()) % CHANGES.len()];
            id = if any(2) == 0 { id } else { 1 + any(6) };
            // Those that there's seldom a chance for later come first, to an item that they're for.
            if let Some((first, to)) = [("require", 5), ("not due", 4), ("done", 3)].get(n) {
                (name, steps) = *CHANGES.iter().find(|(name, _)| name == first).unwrap();
                id = *to;
            }
            s.press(":").say(&id.to_string()).press("enter");
            for (keys, typed) in steps {
                if !keys.is_empty() {
                    s.press(keys);
                }
                s.say(typed);
            }
            // Out of whatever's still open, as after what was refused, with nothing more changed.
            while !s.shows("1 For me") || s.shows("╭─") {
                s.press("escape");
                if s.shows("Close without") {
                    s.press("y");
                }
            }
            let is = repo.files();
            if is != *states.last().unwrap() {
                states.push(is);
                names.push(name);
                worked.insert(name);
            }
        }
        let told = |s: &Screen, n: usize| format!("seed {seed}, {n} of {names:?}: {}\n{}", s.said(), s.text());
        for (n, state) in states.iter().enumerate().rev().skip(1) {
            s.press("u");
            assert!(repo.files() == *state, "{}", told(&s, n));
        }
        s.press("u");
        assert_eq!(s.said(), "Nothing to undo.");
        for (n, state) in states.iter().enumerate().skip(1) {
            s.press("ctrl+r");
            assert!(repo.files() == *state, "{}", told(&s, n));
        }
        s.press("ctrl+r");
        assert_eq!(s.said(), "Nothing to redo.");
        sound(&repo);
        for _ in 1..states.len() {
            s.press("u");
        }
        assert!(repo.files() == states[0], "{}", told(&s, 0));
    }
    let all = CHANGES.iter().map(|(name, _)| *name);
    let never: Vec<&str> = all.filter(|name| !worked.contains(name)).collect();
    assert!(never.is_empty(), "never changed anything: {never:?}");
}
