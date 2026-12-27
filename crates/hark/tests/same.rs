//! What's typed into the terminal UI and what's given to a command mean the same, and leave the same
//! files.

#![allow(clippy::unwrap_used, clippy::panic, clippy::disallowed_methods)]

#[path = "common/mod.rs"]
mod common;
#[path = "common/screen.rs"]
#[allow(dead_code)] // each test needs some of it
mod screen;

use std::{collections::BTreeMap, fs, path::Path, time::Duration};

use common::Repo;
use hark_core::{
    change::ops::Part,
    change::request::{Question, Reply, Request},
    change::workspace::Workspace,
};
use screen::{Screen, env};

fn plan() -> Repo {
    let repo = Repo::with_git();
    repo.write(
        ".plan/people.yml",
        "ana: {name: Ana Silva, emails: [ana@example.com]}\nkim: {name: Kim, emails: [kim@example.com]}\n",
    );
    repo.item("T00001", "title: Queue\nkind: milestone\nstatus: todo", "");
    let front = "title: A\nkind: task\nstatus: todo\nparent: T00001\nlabels: [old]\nowner: ana\nassignees: [ana]\nestimate: {total: 3d}\ndue: 2027-03-01";
    repo.item("T00002", front, "");
    repo.task("T00003");
    repo.task("T00004");
    repo
}

/// Every file of the plan's, by name.
fn files(repo: &Repo) -> BTreeMap<String, String> {
    fn within(at: &Path, out: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(at).unwrap().map(Result::unwrap) {
            if entry.file_type().unwrap().is_dir() {
                within(&entry.path(), out);
            } else {
                out.insert(
                    entry.path().file_name().unwrap().to_string_lossy().into_owned(),
                    fs::read_to_string(entry.path()).unwrap(),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    within(&repo.plan(), &mut out);
    out
}

/// The key that opens a dialog on T00002, what's typed into it in the place of what it shows, and the
/// command. Whether it changes anything.
const TYPED: &[(&str, &str, &[&str], bool)] = &[
    ("p", "none", &["estimate", "none", "T00002"], true),
    ("p", "-", &["estimate", "-", "T00002"], false),
    ("p", "5d/1d4h", &["estimate", "5d/1d4h", "T00002"], true),
    ("p", "/4h", &["estimate", "/4h", "T00002"], true),
    ("p", "2d", &["estimate", "2d", "T00002"], true),
    ("p", "soon", &["estimate", "soon", "T00002"], false),
    ("p", "0", &["estimate", "0", "T00002"], false),
    ("d", "none", &["due", "none", "T00002"], true),
    ("d", "2027-04-05", &["due", "2027-04-05", "T00002"], true),
    ("d", "2027-02-30", &["due", "2027-02-30", "T00002"], false),
    ("r", "3, t00004", &["require", "T00002", "--on", "3, t00004"], true),
    (
        "r",
        "T00003 T00009",
        &["require", "T00002", "--on", "T00003 T00009"],
        false,
    ),
    ("x", "not now", &["drop", "not now", "T00002"], true),
    ("X", "3", &["drop", "--duplicate-of", "3", "T00002"], true),
    ("X", "2", &["drop", "--duplicate-of", "2", "T00002"], false),
    ("t", "Two  words", &["title", "T00002", "Two  words"], true),
];

#[test]
fn what_is_typed_means_the_same() {
    for (key, typed, command, changes) in TYPED {
        let (by_key, by_command) = (plan(), plan());
        let before = files(&by_key);
        let mut s = Screen::at(&by_key.plan(), None, Some("T00002"));
        s.press(key).press("ctrl+u").say(typed).press("enter");
        let did = by_command.run(command);
        assert_eq!(did.code == 0, *changes, "{command:?}: {did:?}");
        let (one, other) = (files(&by_key), files(&by_command));
        assert_eq!(one, other, "{key} {typed}, and {command:?}\n{}", s.text());
        assert_eq!(one != before, *changes, "{key} {typed}");
    }
}

/// Several labels at once, parted as a person parts them.
#[test]
fn labels_are_parted_alike() {
    let (by_key, by_command) = (plan(), plan());
    let mut s = Screen::at(&by_key.plan(), None, Some("T00002"));
    s.press("l").say(" two, words").press("enter");
    by_command.run(&["label", "add", "two words", "T00002"]).fine();
    assert_eq!(files(&by_key), files(&by_command));
}

/// What's finished can't be told from a plan with errors, so neither moves anything.
#[test]
fn neither_archives_in_a_broken_plan() {
    let repo = plan();
    repo.item("T00005", "title: Done\nkind: task\nstatus: done", "");
    repo.item("T00006", "title: Lost\nkind: task\nstatus: todo\nparent: T0FFFF", "");
    let before = files(&repo);
    assert_ne!(repo.run(&["archive"]).code, 0);
    let mut s = Screen::with(&repo.plan(), &env(None), (160, 50));
    s.press(":")
        .press("escape")
        .press("ctrl+p")
        .say("Archive finished")
        .press("enter")
        .press("y");
    assert_eq!(files(&repo), before, "{}", s.text());
    assert!(!repo.path(".plan/archive").exists());
}

/// A dialog left as it was asks for nothing: what it shows may no longer be what's there.
#[test]
fn a_dialog_left_alone_undoes_nothing() {
    for (key, command, wanted) in [
        ("d", &["due", "2027-05-01", "T00002"][..], "due: 2027-05-01"),
        ("p", &["estimate", "9d", "T00002"][..], "total: 1w4d"),
    ] {
        let repo = plan();
        let mut s = Screen::at(&repo.plan(), None, Some("T00002"));
        s.press(key);
        repo.run(command).fine();
        s.press("enter");
        let now = files(&repo).remove("T00002-x.md").unwrap();
        assert!(now.contains(wanted), "{key}: {now}");
    }
}

/// `new` gives the warnings that the form does, apart from the path that a script reads.
#[test]
fn a_new_item_warns() {
    let repo = plan();
    repo.run(&["due", "2027-01-01", "T00001"]).fine();
    let did = repo
        .run(&["new", "Late", "--parent", "T00001", "--due", "2027-06-01"])
        .fine();
    assert_eq!(did.out.trim().lines().count(), 1, "{did:?}");
    assert!(did.err.contains("2027-06-01"), "{did:?}");
}

const BODY: &str = "# T00004: Item T00004\n\none\n\ntwo\n\nthree\n";

fn write<'a>(text: &'a str, was: Option<&'a str>) -> Request<'a> {
    Request::Write {
        item: "T00004".into(),
        part: Part::Body,
        text: text.into(),
        was: was.map(Into::into),
        create: false,
    }
}

/// An edit and a change made meanwhile are both kept; in the same place, someone has to choose, and
/// nothing is written until they do.
#[test]
fn an_edit_keeps_what_changed_meanwhile() {
    let repo = plan();
    let place = repo.item(
        "T00004",
        "title: Item T00004\nkind: task\nstatus: todo",
        "\none\n\ntwo\n\nthree\n",
    );
    let mut space = Workspace::open(&repo.plan(), &env(None), Duration::from_secs(3));
    repo.write(
        &place,
        &repo
            .read(&place)
            .replace("one", "ONE")
            .replace("status: todo", "status: in-progress"),
    );
    let Reply::Done(done) = space.apply(&write(&BODY.replace("three", "3"), Some(BODY))).unwrap() else {
        panic!()
    };
    assert!(done.change.summary.contains("merged"), "{}", done.change.summary);
    let now = repo.read(&place);
    assert!(
        now.contains("ONE") && now.contains("\n3\n") && now.contains("in-progress"),
        "{now}"
    );

    let mine = BODY.replace("one", "1");
    let Reply::Question(Question::Versions { both, theirs }) = space.apply(&write(&mine, Some(BODY))).unwrap() else {
        panic!()
    };
    assert_eq!(repo.read(&place), now);
    assert!(
        both.contains("\n1\n") && both.contains("ONE") && theirs.contains("ONE"),
        "{both}"
    );
    assert!(
        space
            .apply(&write(&both, Some(&theirs)))
            .unwrap_err()
            .to_string()
            .contains("still marked")
    );
    assert!(matches!(
        space.apply(&write(&mine, Some(&theirs))).unwrap(),
        Reply::Done(_)
    ));
    assert!(repo.read(&place).contains("\n1\n"));
}

/// No body may be nothing at all, and none gets characters that a terminal would obey.
#[test]
fn a_body_is_checked_alike() {
    let (by_key, by_command) = (plan(), plan());
    let before = files(&by_key);
    let mut s = Screen::at(&by_key.plan(), None, Some("T00002"));
    s.press("e ctrl+end");
    for _ in 0..6 {
        s.press("ctrl+u backspace");
    }
    s.press("ctrl+s");
    assert_eq!(files(&by_key), before, "{}", s.text());
    assert!(s.text().contains("nothing"), "{}", s.text());
    by_command.given(&["edit", "T00002"], "\n");
    assert_eq!(files(&by_command), before);
    by_command
        .given(&["edit", "T00002"], "a\x1b[31mred\x07\r\n\tb\n")
        .fine();
    let now = files(&by_command).remove("T00002-x.md").unwrap();
    assert!(now.contains("a[31mred\n\tb\n"), "{now:?}");
}

/// A file that can't be made out isn't shown as an empty one, to be saved over.
#[test]
fn a_file_that_cant_be_read_isnt_edited() {
    let repo = plan();
    let mut s = Screen::at(&repo.plan(), None, Some("T00002"));
    repo.write(".plan/tasks/000/T00002-x.md", "no frontmatter\n");
    s.press("e");
    assert!(s.text().contains("Can't edit T00002"), "{}", s.text());
}

/// Whatever `next` says is ready is in every view of what there is to do.
#[test]
fn no_view_leaves_out_ready_work() {
    let repo = plan();
    repo.item("T00005", "title: Parts done\nkind: task\nstatus: todo", "");
    repo.item("T00006", "title: A part\nkind: task\nstatus: done\nparent: T00005", "");
    repo.item(
        "T00007",
        "title: Given up\nkind: task\nstatus: dropped\nparent: T00001",
        "",
    );
    repo.item(
        "T00008",
        "title: Taken up again\nkind: task\nstatus: todo\nparent: T00007",
        "",
    );
    let next = repo.run(&["next", "--all"]).out;
    let mut s = Screen::at(&repo.plan(), None, None);
    for id in ["T00005", "T00008"] {
        assert!(next.contains(id), "{next}");
        for view in ["2", "3", "6", "g k"] {
            s.press(view).sees(id);
        }
    }
}

/// The rest of the plan has to be done as well, whatever part of it is being looked at.
#[test]
fn at_risk_is_the_same_under_a_root() {
    let repo = plan();
    let due = jiff::ZonedDateTime::now()
        .date()
        .checked_add(jiff::Span::new().days(16))
        .unwrap();
    repo.item(
        "T00002",
        "title: Long\nkind: task\nstatus: todo\nimpact: XL\nestimate: {total: 2w}",
        "",
    );
    repo.item("T00005", "title: Area\nkind: milestone\nstatus: todo", "");
    repo.item(
        "T00006",
        &format!("title: Late\nkind: task\nstatus: todo\nparent: T00005\nestimate: {{total: 2w}}\ndue: {due}"),
        "",
    );
    let listed = repo.run(&["list", "--where", "is:at-risk"]).out;
    assert!(listed.contains("T00006"), "{listed}");
    let mut s = Screen::at(&repo.plan(), Some("T00005"), None);
    s.press("2").sees("Overdue or at risk (1)");
    s.press("6").sees("among the rest of the plan");
}

/// By as many people as the config says, in the list as in the chart.
#[test]
fn at_risk_is_for_as_many_as_there_are() {
    let repo = plan();
    let due = jiff::ZonedDateTime::now()
        .date()
        .checked_add(jiff::Span::new().days(16))
        .unwrap();
    for n in 2..=4 {
        repo.item(
            &format!("T{n:05X}"),
            &format!("title: Long\nkind: task\nstatus: todo\nestimate: {{total: 1w}}\ndue: {due}"),
            "",
        );
    }
    for (workers, some) in [("1", true), ("3", false), ("all", false)] {
        repo.write(".plan/config.yml", &format!("gantt: {{workers: {workers}}}\n"));
        let listed = repo.run(&["list", "--where", "is:at-risk"]).out;
        assert_eq!(listed.contains("Long"), some, "{workers}: {listed}");
        let mut s = Screen::at(&repo.plan(), None, None);
        s.press("2").sees(&format!("Overdue or at risk ({})", u8::from(some)));
    }
}

#[test]
fn decisions_owed_are_in_one_order() {
    let repo = plan();
    for id in ["T00005", "T00006"] {
        repo.item(id, &format!("title: Choose {id}\nkind: decision\nstatus: todo"), "");
    }
    repo.item(
        "T00007",
        "title: Waits\nkind: task\nstatus: todo\nrequires: [T00006]",
        "\n## Links\n\n- Requires: [T00006: Choose T00006](T00006-x.md)\n",
    );
    let next = repo.run(&["next", "--all"]).out;
    assert!(next.contains("Choose T00006"), "{:?}", repo.run(&["next", "--all"]));
    assert!(
        next.find("Choose T00006").unwrap() < next.find("Choose T00005").unwrap(),
        "{next}"
    );
    let mut s = Screen::at(&repo.plan(), None, None);
    s.press("7");
    assert!(
        s.find("Choose T00006").unwrap().1 < s.find("Choose T00005").unwrap().1,
        "{}",
        s.text()
    );
}

/// Who you are is as git says now, not when the terminal UI was opened.
#[test]
fn who_you_are_is_kept_up_to_date() {
    let repo = plan();
    repo.git(&["config", "user.email", "ana@example.com"]);
    let mut space = Workspace::open(&repo.plan(), &env(None), Duration::from_secs(3));
    let mut s = Screen::at(&repo.plan(), None, Some("T00003"));
    assert_eq!(space.plan().me().unwrap().as_str(), "ana");
    assert!(!space.is_behind());
    repo.git(&["config", "user.email", "kim@example.com"]);
    assert!(space.is_behind());
    space.reload();
    assert_eq!(space.plan().me().unwrap().as_str(), "kim");
    s.press("w");
    assert!(
        files(&repo).remove("T00003-x.md").unwrap().contains("watchers: [kim]"),
        "{}",
        s.text()
    );
}

/// Someone who has gone from people.yml can be taken off an item.
#[test]
fn someone_unknown_can_be_replaced() {
    let repo = plan();
    let place = repo.item("T00003", "title: Item\nkind: task\nstatus: todo\nassignees: [gone]", "");
    let mut s = Screen::at(&repo.plan(), None, Some("T00003"));
    s.press("a ctrl+u").say("ana").press("enter");
    assert!(repo.read(&place).contains("assignees: [ana]"), "{}", s.text());
}

/// `--dir` says which repository, for hooks too.
#[test]
fn hooks_go_in_the_repository_that_is_named() {
    let (here, there) = (plan(), plan());
    let plan = there.plan();
    here.run(&["--dir", plan.to_str().unwrap(), "hooks", "install"]).fine();
    assert!(!here.path(".git/hooks/commit-msg").exists() && there.path(".git/hooks/commit-msg").exists());
    here.run(&["--dir", plan.to_str().unwrap(), "hooks", "uninstall"])
        .fine();
    assert!(!there.path(".git/hooks/commit-msg").exists());
}

/// Nothing is said to be renumbered that a command had already moved.
#[test]
fn a_renumber_that_comes_to_nothing_says_so() {
    let repo = plan();
    repo.commit("Plan");
    let mut s = Screen::at(&repo.plan(), None, Some("T00003"));
    s.press("ctrl+p")
        .say("Renumber items")
        .press("enter")
        .say("T00003")
        .press("enter")
        .sees("Renumber 1 item?");
    repo.run(&["renumber", "T00003"]).fine();
    let before = files(&repo);
    s.press("y");
    assert!(files(&repo) == before && !s.text().contains("→"), "{}", s.text());
}

/// All that waits for it, directly or further along, wherever it's said.
#[test]
fn a_decision_holds_up_as_many_everywhere() {
    let repo = Repo::new();
    repo.item("T00001", "title: Which?\nkind: decision\nstatus: todo", "");
    for n in 2..=5 {
        repo.task(&format!("T0000{n}"));
    }
    for (waits, on) in [("T2", "T1"), ("T3", "T2"), ("T4", "T3"), ("T5", "T1")] {
        repo.run(&["require", waits, "--on", on]).fine();
    }
    repo.run(&["drop", "Not needed", "T5"]).fine(); // which waits for nothing now
    for args in [&["next"][..], &["standup", "--team"]] {
        let said = repo.run(args).fine().out;
        assert!(said.contains("holds up 3 items"), "{args:?}: {said}");
        let data = repo.run(&[args, &["--format", "json"]].concat()).fine().out;
        assert!(data.contains("\"holds_up\": 3"), "{args:?}: {data}");
    }
    let mut s = Screen::at(&repo.plan(), None, None);
    s.press("2").sees("holds up 3");
    s.press("7").sees("holds up 3");
}

/// A milestone can't be done while a decision under it is open, whether or not anything requires that.
#[test]
fn a_decision_holds_up_the_milestone_its_under() {
    let repo = Repo::new();
    repo.item("T00001", "title: M\nkind: milestone\nstatus: todo", "");
    repo.item(
        "T00002",
        "title: Which?\nkind: decision\nstatus: todo\nparent: T00001",
        "",
    );
    let said = repo.run(&["next"]).fine().out;
    assert!(said.contains("Which?  decision  holds up 1 item"), "{said}");
    repo.item("T00002", "title: Which?\nkind: decision\nstatus: todo", "");
    assert!(!repo.run(&["next"]).fine().out.contains("holds up"));
}
