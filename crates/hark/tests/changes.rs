//! Each command that changes a plan: what it writes, and what it refuses, after which nothing has changed.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

#[cfg(unix)]
use std::{
    io::{Read, Write},
    process::Stdio,
};

use common::{Did, Repo};

/// T1 holds 2, 3 and 4. 2 waits for 3, and 4 is a decision. 5 is done, 6 dropped, 7 a milestone, 8 alone.
fn plan() -> Repo {
    let repo = Repo::new();
    repo.write(
        ".plan/people.yml",
        "# Us\nana:\n  name: Ana\n  emails: [ana@example.com]\nben:\n  username: ben\ncat:\n",
    );
    let item = |n: u32, front: &str, body: &str| drop(repo.item(&format!("T{n:05X}"), front, body));
    item(1, "title: Top\nkind: task\nstatus: todo", "");
    item(
        2,
        "title: Second\nkind: task\nstatus: todo\nparent: T00001\nrequires:\n  - T00003\nlabels: [io]",
        "\n## Links\n\n- Requires: [T00003: Third](T00003-x.md)\n",
    );
    item(
        3,
        "title: Third\nkind: task\nstatus: todo\nparent: T00001\nassignees: [ana]",
        "\nSee @ben.\n",
    );
    item(
        4,
        "title: Which?\nkind: decision\nstatus: todo\nparent: T00001",
        "\nRed or blue?\n\n## Outcome\n",
    );
    item(
        5,
        "title: Over\nkind: task\nstatus: done\nstarted: 2026-01-05\nfinished: 2026-01-06",
        "",
    );
    item(6, "title: Gone\nkind: task\nstatus: dropped", "");
    item(7, "title: Goal\nkind: milestone\nstatus: todo", "");
    item(
        8,
        "title: Alone\nkind: task\nstatus: todo\nestimate: {total: 1.5d, remaining: 4h}",
        "\n## Notes\n\nOne.\n\n## Links\n",
    );
    repo.run(&["check"]).fine();
    repo
}

fn read(repo: &Repo, n: u32) -> String {
    repo.read(&format!(".plan/tasks/000/T{n:05X}-x.md"))
}

/// The line of an item's file that sets a field.
fn field(repo: &Repo, n: u32, name: &str) -> String {
    let text = read(repo, n);
    let front: Vec<&str> = text.lines().take_while(|l| !l.starts_with("# ")).collect();
    // A list on lines of their own is told as one in brackets.
    if let Some(at) = front.iter().position(|l| *l == format!("{name}:")) {
        let entries: Vec<&str> = front[at + 1..].iter().map_while(|l| l.strip_prefix("  - ")).collect();
        return format!("[{}]", entries.join(", "));
    }
    let one = front.iter().find_map(|l| l.strip_prefix(&format!("{name}: ")));
    one.unwrap_or("-").to_owned()
}

fn refused(repo: &Repo, args: &[&str], said: &str) {
    let before = repo.files();
    let did = repo.run(args);
    assert!(
        did.code == 1 && did.err.contains(said),
        "{args:?} should say {said:?}: {did:?}"
    );
    assert!(repo.files() == before, "{args:?} was refused, and wrote something");
}

fn today() -> String {
    let said = std::process::Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .unwrap()
        .stdout;
    String::from_utf8(said).unwrap().trim().to_owned()
}

#[test]
fn a_status_dates_what_happened() {
    let repo = plan();
    let dates = |n: u32| {
        (
            field(&repo, n, "status"),
            field(&repo, n, "started"),
            field(&repo, n, "finished"),
        )
    };
    let are = |a: &str, b: &str, c: &str| (a.to_owned(), b.to_owned(), c.to_owned());
    let (none, now, then) = ("-", &*today(), "2026-01-05");
    repo.run(&["status", "in-progress", "T8"]).fine();
    assert_eq!(dates(8), are("in-progress", now, none));
    repo.run(&["status", "done", "T8"]).fine();
    assert_eq!(dates(8), are("done", now, now));
    repo.run(&["status", "todo", "T8"]).fine();
    assert_eq!(dates(8), are("todo", none, none));
    // It was started when it was, however often it's opened again; and finished when it was, if it still is.
    assert!(repo.run(&["status", "done", "T5"]).fine().out.contains("no change"));
    assert_eq!(dates(5), are("done", then, "2026-01-06"));
    repo.run(&["status", "in-progress", "T5"]).fine();
    assert_eq!(dates(5), are("in-progress", then, none));
    // Done at once was never started, as far as anyone knows.
    repo.run(&["status", "done", "T3"]).fine();
    assert_eq!(dates(3), are("done", none, now));
    // Out of the drawer again.
    repo.run(&["status", "todo", "T6"]).fine();
    assert_eq!(field(&repo, 6, "status"), "todo");
    refused(&repo, &["status", "dropped", "T8"], "to drop an item, use drop");
    refused(
        &repo,
        &["status", "finished", "T8"],
        "todo, in-progress, handed-off, done",
    );
}

#[test]
fn nothing_is_finished_before_what_it_needs() {
    let repo = plan();
    refused(
        &repo,
        &["status", "done", "T2"],
        "T00002 can't be done before what it waits for: T00003 (todo)",
    );
    refused(
        &repo,
        &["status", "done", "T1"],
        "T00001 can't be done before what's under it: T00002, T00003, T00004. Finish that first",
    );
    refused(
        &repo,
        &["status", "done", "T4"],
        "T00004 is a decision with no answer recorded:\n  T00004  Which?",
    );
    refused(
        &repo,
        &["status", "done", "T1", "--cascade"],
        "give each one's answer: --answer 'T00004=...'",
    );
    // Together they can be, in whatever order they're named.
    repo.run(&["status", "done", "T2", "T3"]).fine();
    assert_eq!(
        (field(&repo, 2, "status"), field(&repo, 3, "status")),
        ("done".into(), "done".into())
    );
}

#[test]
fn finishing_everything_under_an_item_takes_its_answers() {
    let repo = plan();
    for (answers, said) in [
        (&["T4= "][..], "the answer to T00004 is empty"),
        (
            &["T4"],
            "--answer takes a decision and its answer, like T00007='Postgres', not T4",
        ),
        (
            &["T3=Red"],
            "an answer is for a decision being finished, and T00003 isn't one",
        ),
    ] {
        let given = answers.iter().flat_map(|a| ["--answer", a]);
        refused(
            &repo,
            &["status", "done", "T1", "--cascade"]
                .into_iter()
                .chain(given)
                .collect::<Vec<_>>(),
            said,
        );
    }
    let did = repo
        .run(&["status", "done", "--cascade", "T1", "--answer", "T4=Red, for now"])
        .fine();
    for n in 1..=4 {
        assert_eq!(field(&repo, n, "status"), "done", "{did:?}");
    }
    assert!(
        read(&repo, 4).contains("\n## Outcome\n\nRed, for now\n"),
        "{}",
        read(&repo, 4)
    );
    assert_eq!(field(&repo, 7, "status"), "todo", "which isn't under it");
    // It has its answer, so it needs none when it's done again, and won't take another unseen.
    repo.run(&["status", "in-progress", "T1", "T4"]).fine();
    refused(
        &repo,
        &["status", "done", "T4", "--answer", "T4=Blue"],
        "T00004 has an outcome already; to change it: hark edit T00004",
    );
    repo.run(&["status", "done", "T4"]).fine();
    for option in [&["--cascade"][..], &["--answer", "T4=x"]] {
        refused(
            &repo,
            &[&["status", "todo", "T4"], option].concat(),
            "is for finishing items: hark status done",
        );
    }
}

#[test]
fn a_drop_says_why_and_leaves_nothing_hanging() {
    let repo = plan();
    refused(
        &repo,
        &["drop", "late", "T3"],
        "T00002 requires T00003; remove that requirement",
    );
    refused(
        &repo,
        &["drop", "late", "T1"],
        "T00001 has open children (T00002, T00003, T00004)",
    );
    refused(
        &repo,
        &["drop", "late", "T5"],
        "T00005 is done; set it back to todo first",
    );
    refused(&repo, &["drop", "late", "T6"], "T00006 is dropped already");
    refused(&repo, &["drop", " ", "T8"], "say why it is dropped");
    refused(&repo, &["drop", "T00008"], "items go last");
    repo.run(&["drop", "No time", "T8"]).fine();
    assert_eq!(field(&repo, 8, "status"), "dropped");
    assert!(
        read(&repo, 8).contains(&format!(
            "## Notes\n\nOne.\n\nDropped on {}: No time\n\n## Links",
            today()
        )),
        "{}",
        read(&repo, 8)
    );
    // All of it at once leaves nothing that needs it.
    repo.run(&["drop", "All of it", "T1", "T2", "T3", "T4"]).fine();
    assert!((1..=4).all(|n| field(&repo, n, "status") == "dropped"));
    repo.run(&["check"]).fine();
}

/// What required a duplicate requires the original instead, and says so where it links to it.
#[test]
fn a_duplicate_is_left_to_the_original() {
    let repo = Repo::with_git();
    let of = |id: &str, requires: &str, links: &str| {
        let front = format!(
            "title: Item {id}\nkind: task\nstatus: todo\nrequires:\n  - {}",
            requires.replace(", ", "\n  - ")
        );
        repo.item(id, &front, &format!("\n## Links\n\n- Requires: {links}\n"));
    };
    let link = |id: &str| format!("[{id}: Item {id}]({id}-x.md)");
    repo.task("T00001");
    repo.task("T00002");
    repo.task("T00003");
    of(
        "T00004",
        "T00002, T00001",
        &format!("{}, {}", link("T00002"), link("T00001")),
    );
    of(
        "T00005",
        "T00003, T00002",
        &format!("{}, {}", link("T00003"), link("T00002")),
    );
    of("T00006", "T00002", &link("T00002"));
    repo.commit("Plan");
    refused(
        &repo,
        &["drop", "--duplicate-of", "T2", "T2"],
        "T00002 can't be a duplicate of itself",
    );
    refused(&repo, &["drop", "--duplicate-of", "T99", "T2"], "no item T99");
    repo.run(&["drop", "--duplicate-of", "T1", "T2", "T3"]).fine();
    for n in [2, 3] {
        assert_eq!(
            (field(&repo, n, "status"), field(&repo, n, "duplicate")),
            ("dropped".into(), "T00001".into())
        );
        let note = format!("Dropped on {}: a duplicate of [T00001](T00001-x.md)", today());
        assert!(read(&repo, n).contains(&note), "{}", read(&repo, n));
    }
    for n in [4, 5, 6] {
        assert_eq!(field(&repo, n, "requires"), "[T00001]");
        assert!(
            read(&repo, n).contains(&format!("- Requires: {}", link("T00001"))),
            "{}",
            read(&repo, n)
        );
    }
    repo.run(&["check"]).fine();
    assert!(
        repo.run(&["show", "T2"])
            .fine()
            .out
            .contains("duplicate of: T00001 Item T00001")
    );
    refused(&repo, &["drop", "--duplicate-of", "T2", "T4"], "T00002 is dropped");
    // The original may have required it.
    repo.run(&["require", "T5", "--on", "T6"]).fine();
    repo.run(&["drop", "--duplicate-of", "T5", "T6"]).fine();
    assert_eq!(field(&repo, 5, "requires"), "[T00001]");
    // It's one only while it's dropped.
    repo.run(&["status", "todo", "T2"]).fine();
    assert!(!read(&repo, 2).contains("duplicate:"), "{}", read(&repo, 2));
    // And it follows the original to another id, and can't be left naming nothing.
    repo.run(&["renumber", "T1", "--to", "T00020"]).fine();
    assert_eq!(field(&repo, 3, "duplicate"), "T00020");
    let text = read(&repo, 3).replace("duplicate: T00020", "duplicate: T00099");
    repo.write(".plan/tasks/000/T00003-x.md", &text);
    assert!(
        repo.run(&["check"])
            .refused()
            .out
            .contains("is a duplicate of T00099, which does not exist")
    );
}

#[test]
fn requirements_are_added_and_removed() {
    let repo = plan();
    repo.run(&["require", "T2", "--on", "T8,T3", "--on", "T7"]).fine();
    assert_eq!(field(&repo, 2, "requires"), "[T00003, T00008, T00007]");
    let links =
        "- Requires: [T00003: Third](T00003-x.md), [T00008: Alone](T00008-x.md),\n  [T00007: Goal](T00007-x.md)";
    let held = read(&repo, 2).replace("\n  ", " ");
    assert!(held.contains(&links.replace("\n  ", " ")), "{held}");
    refused(&repo, &["require", "T3", "--on", "T2"], "T00002");
    refused(&repo, &["require", "T2", "--on", "T1"], "T00001");
    refused(&repo, &["require", "T2", "--on", "T99"], "no item T99");
    refused(&repo, &["require", "T2"], "say what is required");
    refused(
        &repo,
        &["unrequire", "T2", "--on", "T5,T3"],
        "T00002 does not require T00005",
    );
    assert!(
        repo.run(&["unrequire", "T2", "--on", "T3,t00007"])
            .fine()
            .out
            .contains("now requires T00008")
    );
    assert!(
        repo.run(&["unrequire", "T2", "--on", "T8"])
            .fine()
            .out
            .contains("requires nothing")
    );
    assert!(!read(&repo, 2).contains("equires"), "{}", read(&repo, 2));
    repo.run(&["check"]).fine();
}

#[test]
fn items_move_only_where_they_can_be() {
    let repo = plan();
    refused(&repo, &["move", "T1", "--to", "T1"], "can't move T00001 under itself");
    refused(
        &repo,
        &["move", "T1", "--to", "T3"],
        "can't move T00001 under T00003, which is inside it",
    );
    refused(&repo, &["move", "T7", "--to", "T1"], "milestone");
    refused(&repo, &["move", "T3"], "say where");
    refused(&repo, &["move", "T3", "--to", "T7", "--top"], "say where");
    repo.run(&["move", "T3", "T8", "--to", "T7"]).fine();
    assert_eq!(
        (field(&repo, 3, "parent"), field(&repo, 8, "parent")),
        ("T00007".into(), "T00007".into())
    );
    assert!(
        repo.run(&["move", "T3", "--top"])
            .fine()
            .out
            .contains("T00003: now at the top")
    );
    assert_eq!(field(&repo, 3, "parent"), "-");
}

/// Only what's changed in an estimate is.
#[test]
fn an_estimate_keeps_its_comments() {
    let repo = Repo::new();
    let set = |estimate: &str, args: &[&str]| {
        let front = format!("title: A\nkind: task\nstatus: todo\n{estimate}\ndue: 2999-01-01");
        repo.item("T00001", &front, "");
        repo.run(&[&["estimate"], args, &["T00001"]].concat()).fine();
        repo.run(&["check"]).fine();
        let said = repo.read(".plan/tasks/000/T00001-x.md");
        let (_, from) = said.split_once("status: todo\n").unwrap();
        from.split_once("\ndue:").unwrap().0.to_owned()
    };
    let lines = "estimate:  # with Ben\n  # A guess.\n  total: 3d  # from Ana\n  remaining: 2d # as of Monday";
    for (was, args, now) in [
        (lines, &["4d"][..], lines.replace("3d", "4d")),
        (lines, &["--remaining", "1d"], lines.replace("2d", "1d")),
        (
            lines,
            &["4d", "--remaining", "3h"],
            lines.replace("3d", "4d").replace("2d", "3h"),
        ),
        (
            "estimate:\n  total: 3d # from Ana\n  # and that's all",
            &["--remaining", "1d"],
            "estimate:\n  total: 3d # from Ana\n  remaining: 1d\n  # and that's all".to_owned(),
        ),
        (
            "estimate: {total: 3d} # a guess",
            &["4d"],
            "estimate: {total: 4d} # a guess".to_owned(),
        ),
        (
            "estimate: {total: 3d, # from Ana\n  remaining: 1d}",
            &["4d"],
            "estimate: {total: 4d, remaining: 1d} # from Ana".to_owned(),
        ),
    ] {
        assert_eq!(set(was, args), now, "{was}");
    }
}

/// What wasn't given stays as it was written.
#[test]
fn an_estimate_keeps_the_half_that_isnt_given() {
    let repo = plan();
    for (args, now) in [
        (
            &["estimate", "T8", "--remaining", "2h"][..],
            "{total: 1.5d, remaining: 2h}",
        ),
        (&["estimate", "2.5d", "T8"], "{total: 2d4h, remaining: 2h}"),
        (&["estimate", "/0", "T8"], "{total: 2d4h, remaining: 0h}"),
        (&["estimate", "3d/1d", "T8"], "{total: 3d, remaining: 1d}"),
        (
            &["estimate", "40h", "--remaining", "8h", "T8"],
            "{total: 1w, remaining: 1d}",
        ),
        (&["estimate", "--clear", "T8"], "-"),
        (&["estimate", "1d", "T8"], "{total: 1d}"),
        (&["estimate", "none", "T8"], "-"),
    ] {
        repo.run(args).fine();
        assert_eq!(field(&repo, 8, "estimate"), now, "{args:?}");
    }
    for (args, said) in [
        (
            &["estimate", "--remaining", "1d", "T8"][..],
            "T00008 has no estimate yet; give a total",
        ),
        (&["estimate", "0", "T8"], "must be more than zero"),
        (
            &["estimate", "1d/2h", "--remaining", "2h", "T8"],
            "give what remains once",
        ),
        (
            &["estimate", "none", "--remaining", "2h", "T8"],
            "clearing an estimate takes no durations",
        ),
        (&["estimate", "/", "T8"], "T00008 has no estimate yet"),
        (&["estimate", "T00008"], "items go last"),
    ] {
        refused(&repo, args, said);
    }
}

/// A number that's an item, where the value goes, is an item in the wrong place, not a value.
#[test]
fn an_item_before_the_value_is_refused_however_its_typed() {
    let repo = plan();
    let before: Vec<String> = (3..=8).map(|n| read(&repo, n)).collect();
    for args in [
        &["drop", "8", "7"][..],
        &["drop", "8", "why"],
        &["drop", "t8", "7"],
        &["drop", "T-8", "7"],
        &["estimate", "8", "2d"],
        &["impact", "8", "L"],
        &["due", "8", "2099-01-05"],
        &["owner", "8", "ana"],
        &["assign", "8", "ana"],
        &["assign", "add", "8", "ana"],
        &["status", "8", "done"],
        &["label", "8", "add", "ink"],
        &["label", "add", "T00008", "ink"],
    ] {
        refused(&repo, args, "items go last: ");
    }
    assert_eq!(before, (3..=8).map(|n| read(&repo, n)).collect::<Vec<_>>());
    // One that's no item may be the value; so may an estimate that would be an id, and a label.
    repo.item("T0002D", "title: Far\nkind: task\nstatus: todo", "");
    repo.run(&["estimate", "2d", "8"]).fine();
    repo.run(&["label", "add", "8", "7"]).fine();
    repo.run(&["drop", "404", "7"]).fine();
    repo.run(&["drop", "why", "8"]).fine();
    assert_eq!(field(&repo, 8, "status"), "dropped");
}

#[test]
fn people_are_put_on_items_and_taken_off() {
    let repo = plan();
    let me = |args: &[&str]| -> Did { repo.hark(args).env("HARK_ME", "ben").output().unwrap().into() };
    for (args, name, now) in [
        (&["owner", "@Ana", "T3"][..], "owner", "ana"),
        (&["owner", "me", "T3"], "owner", "ben"),
        (&["owner", "none", "T3"], "owner", "-"),
        (&["owner", "cat", "T3"], "owner", "cat"),
        (&["owner", "--clear", "T3"], "owner", "-"),
        (&["assign", "add", "ben,cat", "T3"], "assignees", "[ana, ben, cat]"),
        (&["assign", "add", "cat", "T3"], "assignees", "[ana, ben, cat]"),
        (&["assign", "remove", "ana", "T3"], "assignees", "[ben, cat]"),
        (&["assign", "ana", "T3"], "assignees", "[ana]"),
        (&["assign", "none", "T3"], "assignees", "-"),
        (&["assign", "cat", "T3"], "assignees", "[cat]"),
        (&["assign", "--clear", "T3"], "assignees", "-"),
        (&["watch", "add", "T3"], "watchers", "[ben]"),
        (&["watch", "add", "ana,cat", "T3"], "watchers", "[ben, ana, cat]"),
        (&["watch", "remove", "T3"], "watchers", "[ana, cat]"),
        (&["label", "add", "b,a", "T3"], "labels", "[b, a]"),
        (&["label", "add", "a", "T3"], "labels", "[b, a]"),
        (&["label", "remove", "b", "T3"], "labels", "[a]"),
        (&["label", "remove", "a", "T3"], "labels", "-"),
    ] {
        me(args).fine();
        assert_eq!(field(&repo, 3, name), now, "{args:?}");
    }
    refused(
        &repo,
        &["owner", "dan", "T3"],
        "no one called dan in people.yml (there: ana, ben, cat)",
    );
    refused(&repo, &["assign", "add", "ana,dan", "T3"], "no one called dan");
    refused(&repo, &["label", "T00003"], "items go last");
    refused(&repo, &["label", "more", "x", "T3"], "say add, remove, or swap first");
    refused(&repo, &["label", "add", "Two Words", "T3"], "Two");
    refused(&repo, &["due", "2027-02-30", "T3"], "February 2027 has 28 days");
}

/// Someone who has gone from people.yml is still taken off an item.
#[test]
fn someone_unknown_is_taken_off() {
    let repo = plan();
    repo.item(
        "T00009",
        "title: Nine\nkind: task\nstatus: todo\nassignees: [dan, ana]",
        "",
    );
    repo.run(&["assign", "remove", "dan", "T9"]).fine();
    assert_eq!(field(&repo, 9, "assignees"), "[ana]");
}

/// Like every command that changes the plan, `new` shows what it would make, and makes nothing.
#[test]
fn new_can_be_a_dry_run() {
    let repo = plan();
    let before = repo.files();
    let did = repo.run(&["new", "Later", "--parent", "T1", "--dry-run"]).fine();
    assert!(
        did.out.contains("+title: Later") && did.out.contains("dry run: nothing written"),
        "{did:?}"
    );
    assert_eq!(repo.files(), before);
    // Each file by where it is in the repository, as git would say it.
    assert!(did.out.contains("+++ b/.plan/tasks/000/T"), "{did:?}");
}

#[test]
fn several_are_changed_or_none_are() {
    let repo = plan();
    refused(&repo, &["label", "add", "x", "T3", "T99"], "no item T99");
    refused(
        &repo,
        &["status", "in-progress"],
        "name an item, or several, or use --where",
    );
    refused(
        &repo,
        &["status", "in-progress", "T3", "--where", "label:io"],
        "give items or --where, not both: T3",
    );
    let did = repo
        .run(&["label", "add", "x", "--where", "in:T1 kind:task", "--dry-run"])
        .fine();
    assert!(
        did.out.contains("+labels: [x]") && did.out.contains("dry run: nothing written"),
        "{did:?}"
    );
    assert_eq!(field(&repo, 3, "labels"), "-");
    repo.run(&["label", "add", "x", "--where", "in:T1 kind:task"]).fine();
    let labels = |n| field(&repo, n, "labels");
    assert_eq!(
        [labels(1), labels(2), labels(3), labels(4)],
        ["[x]", "[io, x]", "[x]", "-"]
    );
    refused(&repo, &["label", "add", "y", "--where", "status:dropped is:open"], "");
}

#[test]
fn a_title_changes_where_its_asked_to() {
    let repo = plan();
    let did = repo.run(&["title", "T3", "Three"]).fine();
    assert!(
        did.out.contains("T00002") && did.out.contains("--update-links"),
        "{did:?}"
    );
    assert!(read(&repo, 3).contains("title: Three\n") && read(&repo, 3).contains("\n# T00003: Three\n"));
    let did = repo.run(&["title", "T3", "Drei", "--update-links", "--dry-run"]).fine();
    assert!(did.out.contains("dry run") && read(&repo, 3).contains("title: Three\n"));
    repo.run(&["title", "T3", "Third"]).fine();
    let did = repo.run(&["title", "T3", "Last", "--update-links"]).fine();
    assert!(did.out.contains("the links in T00002 say so"), "{did:?}");
    assert!(
        read(&repo, 2).contains("[T00003: Last](T00003-x.md)"),
        "{}",
        read(&repo, 2)
    );
    refused(&repo, &["title", "T3", "  "], "a title is one non-empty line");
    refused(&repo, &["title", "T3", "a\nb"], "a title is one non-empty line");
    refused(&repo, &["title", "T3", "Ship it 🚀"], "emoji");
}

#[test]
fn a_body_and_its_sections_are_written_from_stdin() {
    let repo = plan();
    let edit = |args: &[&str], text: &str| repo.given(&[&["edit"], args].concat(), text);
    edit(&["T8", "--section", "Notes"], "Two.\n").fine();
    assert!(
        read(&repo, 8).contains("## Notes\n\nTwo.\n\n## Links"),
        "{}",
        read(&repo, 8)
    );
    edit(&["T8", "--append", "Notes"], "Three.\n").fine();
    assert!(
        read(&repo, 8).contains("## Notes\n\nTwo.\n\nThree.\n\n## Links"),
        "{}",
        read(&repo, 8)
    );
    let did = edit(&["T8", "--section", "Scope"], "All.\n").refused();
    assert!(
        did.err
            .contains("has no '## Scope' section (it has: Notes, Links); pass --create"),
        "{did:?}"
    );
    edit(&["T8", "--section", "Scope", "--create"], "All.\n").fine();
    assert!(read(&repo, 8).contains("## Scope\n\nAll.\n"), "{}", read(&repo, 8));
    for (args, said) in [
        (&["T8"][..], "refusing to replace the body with nothing"),
        (
            &["T8", "--section", "Notes"],
            "refusing to replace '## Notes' with nothing",
        ),
        (&["T8", "--append", "Notes"], "nothing to append"),
    ] {
        let did = edit(args, " \n").refused();
        assert!(did.err.contains(said), "{did:?}");
    }
    // The heading and the requirements are the frontmatter's, whatever is written.
    let did = edit(&["T2", "--dry-run"], "# Wrong\n\nNew.\n").fine();
    assert!(did.out.contains("+New.") && !read(&repo, 2).contains("New."), "{did:?}");
    edit(&["T2"], "# Wrong\n\nNew.\n").fine();
    let held = read(&repo, 2);
    assert!(
        held.contains("\n# T00002: Second\n\nNew.\n") && held.contains("- Requires: [T00003: Third](T00003-x.md)"),
        "{held}"
    );
    assert!(!held.contains("Wrong"), "{held}");
    repo.run(&["check"]).fine();
}

#[test]
fn a_new_item_is_made_from_what_is_given() {
    let repo = plan();
    let options = [
        "--parent",
        "T1",
        "--label",
        "a,b",
        "--requires",
        "T8",
        "--estimate",
        "1.5d",
        "--due",
        "2099-02-26",
    ];
    let people = ["--owner", "ana", "--assign", "ben,cat"];
    let did = repo.run(&[&["new", "Made: so"][..], &options, &people].concat()).fine();
    let place = did.out.trim();
    assert!(
        place.ends_with("/.plan/tasks/000/T00009-made-so.md") && did.out.lines().count() == 1,
        "{did:?}"
    );
    let want = "---\nid: T00009\ntitle: \"Made: so\"\nkind: task\nstatus: todo\nparent: T00001\nlabels: [a, b]\nowner: ana\n\
                assignees: [ben, cat]\nrequires:\n  - T00008\nestimate: {total: 1d4h}\ndue: 2099-02-26\n---\n\n# T00009: Made: so\n";
    let held = std::fs::read_to_string(place).unwrap();
    let sorted = |text: &str| {
        let mut lines: Vec<String> = text
            .split("\n---\n")
            .next()
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        lines.sort();
        lines
    };
    assert_eq!(sorted(&held), sorted(want), "{held}");
    assert!(
        held.contains("\n# T00009: Made: so\n\nTODO: ") && held.contains("- Requires: [T00008: Alone](T00008-x.md)"),
        "{held}"
    );
    for (kind, sections) in [
        ("--milestone", &["Done when", "Notes", "Links"][..]),
        (
            "--decision",
            &["Options", "Recommendation", "Outcome", "Notes", "Links"],
        ),
    ] {
        let did = repo.run(&["new", "Another", kind]).fine();
        let held = std::fs::read_to_string(did.out.trim()).unwrap();
        assert!(
            held.contains(&format!("kind: {}\n", kind.trim_start_matches('-'))),
            "{held}"
        );
        assert_eq!(
            held.lines().filter_map(|l| l.strip_prefix("## ")).collect::<Vec<_>>(),
            sections
        );
    }
    repo.run(&["check"]).fine();
    for (args, said) in [
        (
            &["new", "x", "--milestone", "--parent", "T1"][..],
            "a milestone cannot sit under a task",
        ),
        (
            &["new", "x", "--parent", "T2", "--requires", "T1"],
            "requires T00001, which would contain it",
        ),
        (
            &["new", "x", "--parent", "T1", "--requires", "T1"],
            "requires T00001, which would contain it",
        ),
        (&["new", "x", "--owner", "dan"], "no one called dan"),
        (&["new", "x", "--estimate", "0"], "more than zero"),
        (&["new", "x", "--due", "soon"], "soon"),
        (&["new", " "], "a title is one non-empty line"),
    ] {
        refused(&repo, args, said);
    }
}

#[test]
fn people_are_added_renamed_and_removed() {
    let repo = plan();
    let people = ".plan/people.yml";
    repo.run(&[
        "people",
        "add",
        "dan",
        "--name",
        "Dan D",
        "--email",
        "d@example.com",
        "--email",
        "d2@example.com",
    ])
    .fine();
    assert!(
        repo.read(people)
            .ends_with("cat:\ndan:\n  name: Dan D\n  emails: [d@example.com, d2@example.com]\n"),
        "{}",
        repo.read(people)
    );
    repo.given(
        &["people", "add"],
        "handle: '@Eve'\nname: Eve\nemails: eve@example.com e@example.com\n",
    )
    .fine();
    assert!(
        repo.read(people)
            .contains("eve:\n  name: Eve\n  emails: [eve@example.com, e@example.com]\n"),
        "{}",
        repo.read(people)
    );
    let said = repo.run(&["people", "edit", "ana", "--rename", "anna"]).fine().out;
    assert!(said.contains("renamed ana to anna"), "{said}");
    assert!(
        repo.read(people)
            .starts_with("# Us\nanna:\n  name: Ana\n  emails: [ana@example.com]\nben:\n"),
        "{}",
        repo.read(people)
    );
    assert_eq!(field(&repo, 3, "assignees"), "[anna]");
    repo.run(&["people", "edit", "ben", "--rename", "bo"]).fine();
    assert!(read(&repo, 3).contains("See @bo."), "{}", read(&repo, 3));
    repo.run(&["people", "edit", "bo", "--username", ""]).fine();
    assert!(!repo.read(people).contains("username"));
    for (args, said) in [
        (
            &["people", "add", "anna", "--name", "x"][..],
            "anna is already in people.yml",
        ),
        (
            &["people", "edit", "anna", "--rename", "cat"],
            "cat is already someone else",
        ),
        (&["people", "edit", "zed", "--name", "x"], "no one called zed"),
        (&["people", "remove", "zed"], "no one called zed"),
        (
            &["people", "remove", "anna"],
            "anna is still named by some items; reassign them first:\n  T00003",
        ),
        (&["people", "add", "Not Good", "--name", "x"], "isn't a handle"),
        (&["people", "add", "me", "--name", "x"], "'me' can't be a handle"),
        (
            &["people", "add", "none", "--name", "x"],
            "'none' can't be a handle: a search such as assignee:none means it",
        ),
        (
            &["people", "edit", "anna", "--rename", "any"],
            "'any' can't be a handle",
        ),
        (&["people", "add", "fay", "--email", "nowhere"], "emails are addresses"),
    ] {
        refused(&repo, args, said);
    }
    repo.run(&["people", "remove", "cat"]).fine();
    assert!(!repo.read(people).contains("cat") && repo.read(people).starts_with("# Us\n"));
    let listed = repo.run(&["people"]).fine().out;
    assert!(listed.contains("anna") && listed.contains("Dan D"), "{listed}");
    repo.run(&["check"]).fine();
}

// -- asked in a terminal --------------------------------------------------------------------------

/// What's typed into a terminal once it asks, and all that's on it at the end.
#[cfg(unix)]
fn typed(repo: &Repo, args: &[&str], line: &str) -> (i32, String) {
    let mut command = repo.in_terminal(args);
    command
        .env("NO_COLOR", "1")
        .env("TERM", "xterm")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut running = command.spawn().unwrap();
    let (mut keys, mut screen) = (running.stdin.take().unwrap(), running.stdout.take().unwrap());
    let (mut said, mut some, mut asked) = (Vec::new(), [0; 4096], false);
    // A question is what ends without a line's end.
    while let Ok(many @ 1..) = screen.read(&mut some) {
        said.extend_from_slice(&some[..many]);
        if !asked && (said.ends_with(b"] ") || said.ends_with(b": ")) {
            keys.write_all(line.as_bytes()).unwrap();
            keys.flush().unwrap();
            asked = true;
        }
    }
    let code = running.wait().unwrap().code().unwrap_or(-1);
    (code, String::from_utf8_lossy(&said).replace("\r\n", "\n"))
}

#[cfg(unix)]
#[test]
fn a_search_to_change_by_is_shown_and_asked_about() {
    let repo = plan();
    let args = ["label", "add", "x", "--where", "in:T1 kind:task"];
    for no in ["n\n", "\n", "what\n"] {
        let (code, said) = typed(&repo, &args, no);
        assert!(
            code == 1 && said.contains("T00003  Third") && said.contains("Change these 3 items? [y/N]"),
            "{said}"
        );
        assert!(
            said.contains("nothing written") && field(&repo, 3, "labels") == "-",
            "{said}"
        );
    }
    let (code, said) = typed(&repo, &args, "y\n");
    assert!(code == 0 && field(&repo, 3, "labels") == "[x]", "{said}");
    let (code, said) = typed(&repo, &["label", "remove", "x", "--where", "id:T3"], "Yes\n");
    assert!(
        code == 0 && said.contains("Change this item?") && field(&repo, 3, "labels") == "-",
        "{said}"
    );
    let (code, said) = typed(&repo, &["label", "add", "z", "--yes", "--where", "id:T3"], "");
    assert!(
        code == 0 && !said.contains("Change") && field(&repo, 3, "labels") == "[z]",
        "{said}"
    );
}

#[cfg(unix)]
#[test]
fn a_decision_is_asked_about_before_its_done() {
    let repo = plan();
    let (code, said) = typed(&repo, &["status", "done", "T4"], "\n");
    assert!(
        code == 1 && said.contains("T00004  Which?") && said.contains("│ Red or blue?"),
        "{said}"
    );
    assert!(
        said.contains("Your answer to T00004") && field(&repo, 4, "status") == "todo",
        "{said}"
    );
    let (code, said) = typed(&repo, &["status", "done", "T4"], "  Blue  \n");
    assert!(code == 0 && read(&repo, 4).contains("## Outcome\n\nBlue\n"), "{said}");
}

/// What happened before it was recorded is recorded as of when it happened, but never later than today, nor
/// finished before it started.
#[test]
fn a_status_can_be_set_as_of_another_day() {
    let repo = plan();
    repo.run(&["status", "in-progress", "T8", "--on", "2026-01-02"]).fine();
    assert_eq!(field(&repo, 8, "started"), "2026-01-02");
    refused(
        &repo,
        &["status", "done", "T8", "--on", "2026-01-01"],
        "started on 2026-01-02",
    );
    refused(
        &repo,
        &["status", "done", "T8", "--on", "2999-01-01"],
        "2999-01-01 is still to come",
    );
    refused(&repo, &["status", "done", "T8", "--on", "Jan 3"], "Jan 3");
    repo.run(&["status", "done", "T8", "--on", "2026-01-03"]).fine();
    assert_eq!(field(&repo, 8, "finished"), "2026-01-03");
    repo.run(&["status", "done", "T4", "--answer", "T4=Red", "--on", "2026-01-03"])
        .fine();
    assert_eq!(field(&repo, 4, "finished"), "2026-01-03");

    // A day that was wrong is put right the same way, and without one, nothing is.
    let said = |args: &[&str]| repo.run(&[&["status"], args].concat()).fine().out;
    assert!(said(&["done", "T8", "--on", "2026-01-05"]).contains("T00008: finished 2026-01-05"));
    assert_eq!(field(&repo, 8, "finished"), "2026-01-05");
    assert!(said(&["done", "T8"]).contains("no change"));
    assert!(said(&["done", "T8", "--on", "2026-01-05"]).contains("no change"));
    refused(
        &repo,
        &["status", "done", "T8", "--on", "2026-01-01"],
        "started on 2026-01-02",
    );
    repo.run(&["status", "in-progress", "T8"]).fine();
    assert!(said(&["in-progress", "T8", "--on", "2026-01-04"]).contains("T00008: started 2026-01-04"));
    assert_eq!(field(&repo, 8, "started"), "2026-01-04");
}

/// A decision only groups what's under it: it's settled whenever its answer is known, what's under it is
/// finished whenever its own requirements allow, and which waits for which, `requires` says.
#[test]
fn a_decision_groups_what_is_under_it() {
    let repo = Repo::new();
    let item = |n: u32, front: &str, body: &str| {
        drop(repo.item(&format!("T{n:05X}"), &format!("title: T{n}\n{front}"), body));
    };
    let links = |id: u32| format!("\n## Links\n\n- Requires: [T{id:05X}: T{id}](T{id:05X}-x.md)\n");
    item(1, "kind: task\nstatus: todo", "");
    item(2, "kind: milestone\nstatus: todo\nrequires:\n  - T00001", &links(1));
    item(3, "kind: decision\nstatus: todo\nparent: T00002", "");
    item(
        4,
        "kind: task\nstatus: todo\nparent: T00003\nrequires:\n  - T00003",
        &links(3),
    );
    drop(repo.item(
        "T00005",
        "title: T5\nkind: decision\nstatus: todo\nrequires:\n  - T00006",
        &links(6),
    ));
    item(6, "kind: task\nstatus: todo\nparent: T00005", "");
    repo.run(&["check"]).fine();
    // Work that requires the decision waits for it, and it holds that up.
    refused(&repo, &["status", "done", "T4"], "T00003");
    assert!(repo.run(&["next"]).fine().out.contains("holds up 2 items"));
    // Neither what its milestone requires nor what's under it keeps it from being settled.
    repo.run(&["status", "done", "T3", "--answer", "T3=Yes"]).fine();
    let told = repo.run(&["check"]).fine();
    assert!(
        !told.out.contains("every child") && !told.err.contains("every child"),
        "{told:?}"
    );
    assert!(repo.run(&["list"]).fine().out.contains("1/1 decided"));
    // Research it requires is finished under it while it's open, and then it can be settled.
    refused(&repo, &["status", "done", "T5", "--answer", "T5=No"], "T00006");
    repo.run(&["status", "done", "T6"]).fine();
    repo.run(&["status", "done", "T5", "--answer", "T5=No"]).fine();
    // Anything may sit under a decision, a milestone too.
    repo.run(&["new", "Goal", "--milestone", "--parent", "T5"]).fine();
    let told = repo.run(&["check"]).fine();
    assert!(
        !told.err.contains("warning") && !told.out.contains("warning"),
        "{told:?}"
    );
}

/// A task whose only children are settled decisions has its work still to do.
#[test]
fn settled_decisions_finish_no_work() {
    let repo = Repo::new();
    let item = |n: u32, front: &str| drop(repo.item(&format!("T{n:05X}"), &format!("title: T{n}\n{front}"), ""));
    item(1, "kind: task\nstatus: todo");
    drop(repo.item(
        "T00002",
        "title: T2\nkind: decision\nstatus: done\nparent: T00001",
        "\n## Outcome\n\nYes.\n",
    ));
    let told = repo.run(&["check"]).fine();
    assert!(
        !told.out.contains("every child") && !told.err.contains("every child"),
        "{told:?}"
    );
    assert!(repo.run(&["list"]).fine().out.contains("1/1 decided"));
}

/// Someone's names elsewhere: one for everything, or one for each service. A name with no service will do as long
/// as nobody else has it on any.
#[test]
fn a_username_says_its_service_only_if_it_must() {
    let repo = Repo::new();
    let people = ".plan/people.yml";
    let add = |who: &str, usernames: &[&str]| {
        let mut args = vec!["people", "add", who];
        usernames.iter().for_each(|u| args.extend(["--username", u]));
        repo.run(&args)
    };
    add("ana", &["anas"]).fine();
    add("bo", &["github=bolee", "slack=bo.l"]).fine();
    assert_eq!(
        repo.read(people),
        "ana:\n  username: anas\nbo:\n  username: {github: bolee, slack: bo.l}\n"
    );
    // The same name on another service is someone else's account.
    add("cy", &["gitlab=BoLee"]).fine();

    let before = repo.read(people);
    for (usernames, why) in [
        (
            &["bolee"][..],
            "di: bolee is also bo's on github; say which service each is on",
        ),
        (&["github=BOLEE"], "di: BOLEE on github is also bo's on github"),
        (
            &["github=anas"],
            "di: anas on github is also ana's; say which service each is on",
        ),
        (&["di", "github=di"], "each has to say which service it's on"),
        (&["github=di", "GitHub=di2"], "two usernames for GitHub"),
        (&["github="], "must be a name, or a name for each service"),
    ] {
        let did = add("di", usernames);
        assert!(did.code == 1 && did.err.contains(why), "{usernames:?}: {did:?}");
    }
    assert_eq!(repo.read(people), before);

    // Items name people by handle; a username says whose it is.
    repo.task("T00001");
    let did = repo.run(&["assign", "add", "bolee", "T1"]);
    let said = "no one called bolee in people.yml, but it's bo's username on github";
    assert!(did.code == 1 && did.err.contains(said), "{did:?}");

    repo.write(people, "ana:\n  username: [anas]\nbo:\n  username: {github: }\n");
    let did = repo.run(&["check"]);
    let told = |who: &str| {
        did.err
            .contains(&format!("people.yml: {who}: 'username' must be a name"))
            || did
                .out
                .contains(&format!("people.yml: {who}: 'username' must be a name"))
    };
    assert!(told("ana") && told("bo"), "{did:?}");
}

/// The other commands take what to set and then the items.
#[test]
fn a_title_may_come_before_its_item() {
    let repo = Repo::new();
    repo.task("T00001");
    repo.run(&["title", "Reworded", "T1"]).fine();
    repo.run(&["title", "T1", "Again"]).fine();
    assert!(repo.read(".plan/tasks/000/T00001-x.md").contains("title: Again"));
    repo.run(&["title", "Neither", "nor"]).refused();
}

/// A list that someone wrote over several lines, with comments in it, is changed whole and keeps them.
#[test]
fn a_list_with_comments_in_it_is_changed_whole() {
    let repo = Repo::new();
    for id in ["T00001", "T00002", "T00004"] {
        repo.task(id);
    }
    let links = "\n## Links\n\n- Requires: [T00001: Item T00001](T00001-x.md), [T00002: Item T00002](T00002-x.md)\n";
    let front = |lists: &str| format!("title: C\nkind: task\nstatus: todo\n{lists}");
    let read = |place: &str| {
        let text = repo.read(place);
        text.split("status: todo\n")
            .nth(1)
            .unwrap()
            .split("\n---")
            .next()
            .unwrap()
            .to_owned()
    };
    let lists = "labels:\n- core\nrequires:\n- T00001\n# why two\n- T00002  # the second";
    let place = repo.item("T00003", &front(lists), links);

    // Nothing of `requires` is left to become a label.
    repo.run(&["unrequire", "T3", "--on", "T1,T2"]).fine();
    assert_eq!(read(&place), "labels:\n- core");

    repo.item("T00003", &front(lists), links);
    repo.run(&["require", "T3", "--on", "T4"]).fine();
    assert_eq!(read(&place), format!("{lists}\n- T00004"));
    repo.run(&["unrequire", "T3", "--on", "T1"]).fine();
    assert_eq!(
        read(&place),
        "labels:\n- core\nrequires:\n# why two\n- T00002  # the second\n- T00004"
    );

    // Closed on a line of its own.
    repo.item(
        "T00003",
        &front("requires: [\n  T00001, # the first\n  T00002\n]"),
        links,
    );
    repo.run(&["require", "T3", "--on", "T4"]).fine();
    assert_eq!(
        read(&place),
        "requires:\n  - T00001  # the first\n  - T00002\n  - T00004"
    );
    repo.run(&["check"]).fine();
}
