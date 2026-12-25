//! What an item waits for that isn't an item, in `requires` beside the ids: read in either shape, and never lost.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;

use common::Repo;
use hark_core::change::three_way;
use hark_core::hooks::Marks;

const TASK: &str = "title: Item\nkind: task\nstatus: todo\n";

/// With items 1 to 3, and one, T00004, that has this `requires` and these links.
fn plan(requires: &str, links: &[&str]) -> (Repo, String) {
    let repo = Repo::with_git();
    for id in ["T00001", "T00002", "T00003"] {
        repo.task(id);
    }
    let each: Vec<String> = links.iter().map(|id| format!("[{id}: Item {id}]({id}-x.md)")).collect();
    let body = match each.as_slice() {
        [] => String::new(),
        each => format!("\n## Links\n\n- Requires: {}\n", each.join(", ")),
    };
    let place = repo.item("T00004", &format!("{TASK}{requires}"), &body);
    (repo, place)
}

/// The front matter's lines from `requires` on.
fn requires(text: &str) -> String {
    let front = text.split("\n---\n").next().unwrap();
    front[front.find("requires:").unwrap_or(front.len())..].to_owned()
}

const WAITS: &str = "\
requires:
  - T00001  # the first
  # Ask ben.
  - event:  # by post
      what: 'the \"supplier\", T00002'
      expected: 2027-03-03
  - hold:
      until: 2027-05-01
      # Legal said so.
      why: embargo
  - T00002";

#[test]
fn ids_and_waits_are_read_side_by_side() {
    let (repo, _) = plan(WAITS, &["T00001", "T00002"]);
    repo.run(&["check"]).fine();
    let shown = repo.run(&["show", "T4"]).fine().out;
    assert!(
        shown.contains("event \"the \"supplier\", T00002\" expected 2027-03-03"),
        "{shown}"
    );
    assert!(shown.contains("hold \"embargo\" until 2027-05-01"), "{shown}");
    let listed = repo.run(&["list", "--format", "json"]).fine().out;
    let all: serde_json::Value = serde_json::from_str(&listed).unwrap();
    let text = all.to_string();
    assert!(
        text.contains(r#""kind":"event""#) && text.contains(r#""until":"2027-05-01""#),
        "{text}"
    );
}

#[test]
fn an_item_with_a_wait_is_blocked() {
    let (repo, _) = plan("requires: [event: {what: parts}]", &[]);
    repo.run(&["check"]).fine();
    let blocked = repo.run(&["list", "--where", "is:blocked"]).fine().out;
    assert!(
        blocked.contains("T00004") && blocked.contains("blocked by event \"parts\""),
        "{blocked}"
    );
    assert!(!repo.run(&["next"]).fine().out.contains("T00004"));
    let done = repo.run(&["status", "done", "T4"]).refused();
    assert!(done.err.contains("event \"parts\""), "{done:?}");
    let begun = repo.run(&["status", "in-progress", "T4", "--no-claim"]).fine();
    assert!((begun.out + &begun.err).contains("still waits for event \"parts\""));
}

/// One that's marked done by a merge or by hand. A hold until a day may have ended by itself.
#[test]
fn done_with_a_wait_left_is_a_mistake() {
    let (repo, place) = plan("requires: [event: {what: parts}]", &[]);
    let done = repo.read(&place).replace("status: todo", "status: done");
    repo.write(&place, &done);
    let check = repo.run(&["check"]).refused();
    assert!((check.out + &check.err).contains("still waits for event \"parts\""));
    repo.run(&["list"]).fine();
    repo.write(
        &place,
        &done.replace("event: {what: parts}", "hold: {why: a, until: 2020-01-01}"),
    );
    repo.run(&["check"]).fine();
}

/// The rest of the plan can be used, and changed, and what's wrong stays as it was written.
#[test]
fn one_that_cannot_be_read_fails_check_and_waits() {
    let (repo, place) = plan("requires: [T00001, evnt: {what: parts}]", &["T00001"]);
    let check = repo.run(&["check"]).refused();
    assert!((check.out + &check.err).contains("did you mean event?"));
    repo.run(&["status", "done", "T1"]).fine();
    let list = repo.run(&["list"]).fine().out;
    assert!(list.contains("blocked by what can't be read"), "{list}");
    repo.run(&["impact", "L", "T4"]).fine();
    repo.run(&["status", "done", "T4"]).refused();
    assert!(
        repo.read(&place)
            .contains("requires:\n  - T00001\n  - evnt: {what: parts}\n")
    );
}

#[test]
fn changing_an_id_leaves_every_other_entry_as_it_is() {
    let (repo, place) = plan(WAITS, &["T00001", "T00002"]);
    let before = repo.read(&place);
    repo.run(&["require", "--on", "T3", "T4"]).fine();
    assert_eq!(requires(&repo.read(&place)), format!("{WAITS}\n  - T00003"));
    repo.run(&["unrequire", "--on", "T3", "T4"]).fine();
    assert_eq!(repo.read(&place), before);
    repo.run(&["unrequire", "--on", "T1,T2", "T4"]).fine();
    let left = WAITS
        .replace("  - T00001  # the first\n", "")
        .replace("\n  - T00002", "");
    assert_eq!(requires(&repo.read(&place)), left);
    repo.run(&["check"]).fine();
}

#[test]
fn a_list_in_brackets_gets_a_line_for_each() {
    for (was, want) in [
        (
            "requires: [T00001, {event: {what: \"a, b\"}}]  # why",
            "requires:  # why\n  - T00001\n  - event:\n      what: \"a, b\"\n  - T00003",
        ),
        (
            "requires: [\n  T00001, # one\n  # two\n  event: {what: a,\n    expected: 2027-01-01}\n]",
            "requires:\n  - T00001  # one\n  # two\n  - event:\n      what: a\n      expected: 2027-01-01\n  - T00003",
        ),
        (
            "requires:\n- T00001\n-\n  hold: {why: a}",
            "requires:\n- T00001\n- hold:\n    why: a\n- T00003",
        ),
    ] {
        let (repo, place) = plan(was, &["T00001"]);
        repo.run(&["require", "--on", "T3", "T4"]).fine();
        assert_eq!(requires(&repo.read(&place)), want);
        repo.run(&["check"]).fine();
    }
}

#[test]
fn dropping_a_duplicate_keeps_the_waits() {
    let (repo, place) = plan(WAITS, &["T00001", "T00002"]);
    repo.run(&["drop", "--duplicate-of", "T3", "T1"]).fine();
    let left = WAITS.replace("  - T00001  # the first\n", "");
    assert_eq!(requires(&repo.read(&place)), format!("{left}\n  - T00003"));
}

/// An id in a wait's text is only text.
#[test]
fn renumbering_changes_ids_and_not_what_is_waited_for() {
    for was in [WAITS, "requires: [T00001, event: {what: \"T00002\"}, T00002]"] {
        let (repo, place) = plan(was, &["T00001", "T00002"]);
        repo.run(&["renumber", "T2", "--to", "T00009"]).fine();
        let want = match was {
            WAITS => WAITS.replace("  - T00002", "  - T00009"),
            _ => "requires:\n  - T00001\n  - event:\n      what: \"T00002\"\n  - T00009".to_owned(),
        };
        assert_eq!(requires(&repo.read(&place)), want);
        repo.run(&["check"]).fine();
    }
}

// -- the one shape ---------------------------------------------------------------------------------

/// What the plan says is waited for, however it's written.
fn plan_says(repo: &Repo) -> serde_json::Value {
    let listed = repo.run(&["list", "--format", "json", "--where", "id:T4"]).fine().out;
    let shown: serde_json::Value = serde_json::from_str(&listed).unwrap();
    let text = shown.to_string();
    assert!(text.contains("\"waits\""), "{text}");
    shown
}

const BRACES: &str = "requires: [T00001, {hold: {why: \"a, b\", until: 2027-03-03}}, T00002]  # why\nlabels: [x, y]";
const LINES: &str =
    "requires:  # why\n  - T00001\n  - hold:\n      why: \"a, b\"\n      until: 2027-03-03\n  - T00002\nlabels: [x, y]";

#[test]
fn whatever_reads_the_plan_gives_each_entry_its_lines() {
    for args in [
        &["list"][..],
        &["show", "T4"],
        &["next"],
        &["check"],
        &["impact", "L", "T1"],
    ] {
        let (repo, place) = plan(BRACES, &["T00001", "T00002"]);
        let before = repo.read(&place);
        let did = repo.run(args).fine();
        assert_eq!(repo.read(&place), before.replace(BRACES, LINES), "{args:?}");
        assert!(did.err.contains("a line of its own in 1 file"), "{args:?}: {did:?}");
        assert!(!repo.run(args).fine().err.contains("a line of its own"), "{args:?}");
    }
}

#[test]
fn json_stays_json_and_line_endings_stay() {
    let (repo, place) = plan(BRACES, &["T00001", "T00002"]);
    let windows = |text: &str| text.replace('\n', "\r\n");
    let before = windows(&repo.read(&place));
    repo.write(&place, &before);
    plan_says(&repo);
    assert_eq!(repo.read(&place), before.replace(&windows(BRACES), &windows(LINES)));
}

/// A dry run says that nothing is written; and git's own work isn't to be got in the way of.
#[test]
fn some_reads_leave_the_files_alone() {
    let (repo, place) = plan(BRACES, &["T00001", "T00002"]);
    let before = repo.read(&place);
    repo.run(&["impact", "L", "T4", "--dry-run"]).fine();
    assert_eq!(repo.read(&place), before);
    for sign in ["MERGE_HEAD", "rebase-merge", "BISECT_LOG"] {
        repo.write(&format!(".git/{sign}"), "");
        repo.run(&["list"]).fine();
        assert_eq!(repo.read(&place), before, "{sign}");
        std::fs::remove_file(repo.path(&format!(".git/{sign}"))).unwrap();
    }
    repo.run(&["list"]).fine();
    assert_ne!(repo.read(&place), before);
}

/// Someone else is changing the plan: the next to read it will do it.
#[test]
fn reading_never_waits_to_write() {
    let (repo, place) = plan(BRACES, &["T00001", "T00002"]);
    let before = repo.read(&place);
    let held = std::fs::File::open(repo.plan()).unwrap();
    held.lock().unwrap();
    repo.run(&["list"]).fine();
    assert_eq!(repo.read(&place), before);
}

/// The layout goes along with a commit that finishes the item: it's nobody's edit.
#[test]
fn a_trailer_isnt_refused_for_the_layout() {
    let (repo, place) = plan("requires: [T00001]", &["T00001"]);
    repo.run(&["hooks", "install"]).fine();
    repo.run(&["status", "done", "T1"]).fine();
    let laid_out = repo.read(&place);
    assert!(laid_out.contains("requires:\n  - T00001\n"), "{laid_out}");
    repo.write(&place, &laid_out.replace("requires:\n  - T00001", "requires: [T00001]"));
    repo.commit("Begin");
    repo.run(&["list"]).fine();
    assert_eq!(repo.read(&place), laid_out);
    repo.write("work.txt", "done");
    repo.git(&["add", "work.txt"]);
    let did = repo.git(&["commit", "-qm", "Work\n\nFixes: T00004"]);
    let head = repo.git(&["show", &format!("HEAD:{place}")]).out;
    assert!(
        head.contains("status: done") && head.contains("  - T00001\n"),
        "{did:?}\n{head}"
    );
    assert_eq!(repo.git(&["status", "--porcelain"]).out, "");
}

// -- merging ---------------------------------------------------------------------------------------

const MARKS: Marks<'static> = Marks {
    size: 7,
    ours: "HEAD",
    theirs: "other",
};

/// What two versions of `requires` come to; None for a conflict.
fn merged(was: &str, ours: &str, theirs: &str) -> Option<String> {
    let file = |requires: &str| {
        let requires = if requires.is_empty() {
            String::new()
        } else {
            format!("{requires}\n")
        };
        format!("---\nid: T00004\n{TASK}{requires}---\n\n# T00004: Item\n")
    };
    let [was, ours, theirs] = [was, ours, theirs].map(file);
    let found = three_way::merge(was.as_bytes(), ours.as_bytes(), theirs.as_bytes(), &MARKS).expect("an item");
    found.clean.then(|| requires(&String::from_utf8(found.data).unwrap()))
}

#[test]
fn waits_that_two_sides_add_both_stay() {
    let ours = "requires:\n  - T00001\n  - event: {what: a}";
    let theirs = "requires:\n    - T00002\n    # Ask ben.\n    - event:\n        what: b\n    - hold: {why: c}";
    let want = "requires:\n  - T00001\n  - event:\n      what: a\n  - T00002\n  # Ask ben.\n  - event:\n      what: b\n  - hold:\n      why: c";
    assert_eq!(merged("", ours, theirs).as_deref(), Some(want));
    assert_eq!(
        merged(
            "requires: [T00001]",
            "requires: [T00001, T00002]",
            "requires: [event: {what: a}]"
        )
        .as_deref(),
        Some("requires:\n  - T00002\n  - event:\n      what: a")
    );
}

#[test]
fn a_wait_that_one_side_changes_or_ends_is_as_that_side_has_it() {
    let was = "requires:\n  - T00001\n  - event: {what: a}\n  - hold: {why: b}";
    let ended = "requires:\n  - T00001\n  - hold: {why: b}";
    let dated = "requires:\n  - T00001\n  - event: {what: a, expected: 2027-01-01}\n  - hold: {why: b}\n  - T00002";
    let one = merged(was, &was.replace("T00001", "T00003"), ended).unwrap();
    assert_eq!(one, "requires:\n  - T00003\n  - hold:\n      why: b");
    let both = merged(was, &format!("{was}\n  - T00003"), dated).unwrap();
    assert!(
        both.contains("expected: 2027-01-01") && both.matches("event").count() == 1,
        "{both}"
    );
    assert!(both.contains("T00002") && both.contains("T00003"), "{both}");
    assert_eq!(
        merged(
            "requires: [event: {what: a}]",
            "",
            "requires:\n- event: {what: a}\n- T00001"
        )
        .as_deref(),
        Some("requires:\n  - T00001")
    );
}

#[test]
fn a_wait_that_both_change_is_left_to_settle() {
    let was = "requires: [event: {what: a, expected: 2027-01-01}]";
    let to = |day: &str| was.replace("2027-01-01", day);
    let more = |text: &str| text.replace(']', ", T00001]");
    assert_eq!(merged(was, &to("2027-02-02"), &to("2027-03-03")), None);
    assert_eq!(merged(was, &to("2027-02-02"), ""), None, "changed, and taken out");
    assert_eq!(merged("", was, &to("2027-03-03")), None, "both new, of two days");
    let same = merged(was, &to("2027-02-02"), &more(&to("2027-02-02"))).unwrap();
    assert!(same.matches("event").count() == 1 && same.contains("T00001"), "{same}");
}

/// By their addresses: what one side says of it and the day the other gives are two changes to one entry.
#[test]
fn links_are_merged_as_events_are() {
    let one = "requires:\n  - link:\n      url: https://example.com/1";
    let two = one.replace("/1", "/2");
    let both = merged("", one, &two).unwrap();
    assert_eq!(both, format!("{one}\n{}", two.trim_start_matches("requires:\n")));
    let dated = format!("{one}\n      expected: 2027-01-01");
    assert_eq!(
        merged(one, &dated, &format!("{one}\n  - T00001")).unwrap(),
        format!("{}\n  - T00001", dated)
    );
    assert_eq!(merged(one, &dated, &format!("{one}\n      what: \"a\"")), None);
    assert_eq!(merged(one, &dated, ""), None);
}

/// Made-up lists: an id put in and taken out again leaves the file as it was.
#[test]
fn any_list_comes_through_a_change() {
    let entries = [
        "T00001",
        "'T00002'  # quoted",
        "event: {what: \"a: b # c\", expected: 2027-01-01}",
        "event:\n      what: |-\n        T00003",
        "hold: {why: 'it''s, late', until: 2027-01-01} # note",
        "{hold: {why: é—漢}}",
        "evnt: {}",
        "[T00003, x]",
        "# a comment\n  - hold: {why: z}",
    ];
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    for _ in 0..40 {
        let start = seed;
        let mut picked: Vec<&str> = Vec::new();
        for entry in entries {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            if seed >> 62 != 0 {
                picked.insert((seed >> 32) as usize % (picked.len() + 1), entry);
            }
        }
        if !picked.iter().any(|e| e.contains('{') || e.contains('|')) {
            continue;
        }
        let lines: String = picked
            .iter()
            .map(|e| {
                if e.starts_with('#') {
                    format!("\n  {e}")
                } else {
                    format!("\n  - {e}")
                }
            })
            .collect();
        let id = |e: &&str| {
            ["T00001", "T00002"]
                .into_iter()
                .find(|id| e.trim_start_matches('\'').starts_with(id))
        };
        let links: Vec<&str> = picked.iter().filter_map(id).collect();
        let (repo, place) = plan(&format!("requires:{lines}"), &links);
        let was = plan_says(&repo);
        repo.run(&["list"]).fine();
        let before = repo.read(&place);
        assert_eq!(plan_says(&repo), was, "seed {start}");
        assert_eq!(repo.read(&place), before, "seed {start}: once is enough");
        repo.run(&["require", "--on", "T3", "T4"]).fine();
        let shaped = requires(&repo.read(&place));
        let fine = picked.iter().all(|e| !e.starts_with("evnt") && !e.starts_with('['));
        assert!(!fine || !shaped.contains(['{', '[']), "seed {start}: {shaped}");
        for comment in ["# a comment", "# note", "'T00002'  # quoted", "\"a: b # c\""] {
            let had = lines.contains(comment);
            assert_eq!(had, shaped.contains(comment), "seed {start}: {shaped}");
        }
        repo.run(&["unrequire", "--on", "T3", "T4"]).fine();
        assert_eq!(requires(&repo.read(&place)), requires(&before), "seed {start}");
    }
}
