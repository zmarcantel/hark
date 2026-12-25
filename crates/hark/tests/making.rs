//! `new`: with a body, printing ids, and many items in one change.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Did, Repo};
use serde_json::Value;

fn plan() -> Repo {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", "ana:\n");
    repo.item("T00001", "title: Release\nkind: milestone\nstatus: todo", "");
    repo.task("T00002");
    repo.commit("Plan");
    repo
}

/// Someone reads what a terminal shows, and a script takes the rest.
#[test]
fn whats_made_is_said_in_short_in_a_terminal() {
    let repo = plan();
    let seen = |args: &[&str], from: &str| -> String {
        let mut command = repo.in_terminal(args);
        let did: Did = command.current_dir(repo.path(from)).output().unwrap().into();
        did.fine().out.replace('\r', "").replace("^D\u{8}\u{8}", "")
    };
    let said = seen(&["new", "Play a podcast"], ".");
    let file = |n: u32| {
        let files = std::fs::read_dir(repo.path(".plan/tasks/000")).unwrap();
        let mut names = files.map(|f| f.unwrap().file_name().into_string().unwrap());
        names.find(|name| name.starts_with(&format!("T{n:05}"))).unwrap()
    };
    assert_eq!(said, format!("T00003  Play a podcast\n  .plan/tasks/000/{}\n", file(3)));
    std::fs::create_dir_all(repo.path("src/deep")).unwrap();
    repo.write("some.json", r#"[{"title": "One"}, {"title": "Two"}]"#);
    let said = seen(&["new", "--from", "../../some.json"], "src/deep");
    let made = |n: u32, title: &str| format!("T{n:05}  {title}\n  ../../.plan/tasks/000/{}\n", file(n));
    assert_eq!(said, made(4, "One") + &made(5, "Two"));
    assert_eq!(seen(&["new", "Six", "--ids"], "."), "T00006\n");
    assert!(seen(&["new", "Seven", "--format", "json"], ".").contains("\"path\": \"/"));
    // As it was, with nobody there to see it.
    let said = repo.run(&["new", "Eight"]).fine().out;
    assert!(
        said.starts_with('/') && said.ends_with(&format!("/.plan/tasks/000/{}\n", file(8))),
        "{said}"
    );
}

#[test]
fn a_body_comes_from_a_file_or_stdin() {
    let repo = plan();
    let did = repo.given(
        &["new", "Parse it", "--body-file", "-", "--requires", "T00002", "--ids"],
        "Why we parse.\n\n## Notes\n\nSlowly.\n",
    );
    assert_eq!(did.fine().out, "T00003\n");
    let text = repo.read(".plan/tasks/000/T00003-parse-it.md");
    let want = "# T00003: Parse it\n\nWhy we parse.\n\n## Notes\n\nSlowly.\n\n## Links\n\n- Requires: [T00002: Item T00002](T00002-x.md)\n";
    assert!(text.ends_with(want), "{text}");
    repo.write("why.md", "\n\nFrom a file.\n");
    let made: Value = serde_json::from_str(
        &repo
            .run(&["new", "Two", "--body-file", "why.md", "--format", "json"])
            .fine()
            .out,
    )
    .unwrap();
    assert_eq!(made["id"], "T00004");
    assert!(
        made["path"]
            .as_str()
            .unwrap()
            .ends_with(".plan/tasks/000/T00004-two.md")
    );
    assert!(
        repo.read(".plan/tasks/000/T00004-two.md")
            .ends_with("# T00004: Two\n\nFrom a file.\n")
    );
    assert!(
        repo.run(&["new", "Three", "--body-file", "nowhere.md"])
            .refused()
            .err
            .contains("nowhere.md: no such file")
    );
    repo.run(&["check"]).fine();
}

#[test]
fn many_are_made_at_once_and_name_each_other() {
    let repo = plan();
    let lines = [
        r#"{"name": "goal", "title": "Goal", "kind": "milestone", "parent": "T00001"}"#,
        r#"{"name": "parse", "title": "Parse it", "parent": "goal", "labels": ["io", "text"], "assignees": "ana", "estimate": "2d"}"#,
        "",
        r#"{"title": "Test it", "parent": "goal", "requires": ["parse", "T00002"], "due": "2027-01-04", "body": "Every case."}"#,
        r#"{"title": "Which way?", "kind": "decision", "requires": "test"}"#,
    ];
    let did = repo.given(
        &["new", "--from", "-", "--ids"],
        &lines
            .join("\n")
            .replace(r#""requires": "test""#, r#""requires": "goal""#),
    );
    assert_eq!(did.fine().out, "T00003\nT00004\nT00005\nT00006\n");
    let show =
        |id: &str| -> Value { serde_json::from_str(&repo.run(&["show", id, "--format", "json"]).fine().out).unwrap() };
    let (goal, parse, test, which) = (show("T00003"), show("T00004"), show("T00005"), show("T00006"));
    assert_eq!(
        (&goal["kind"], &goal["parent"]),
        (&Value::from("milestone"), &Value::from("T00001"))
    );
    assert_eq!(
        (&parse["parent"], &parse["labels"], &parse["assignees"]),
        (
            &Value::from("T00003"),
            &serde_json::json!(["io", "text"]),
            &serde_json::json!(["ana"])
        )
    );
    assert_eq!(
        (&test["requires"], &test["due"]),
        (&serde_json::json!(["T00004", "T00002"]), &Value::from("2027-01-04"))
    );
    assert_eq!(which["requires"], serde_json::json!(["T00003"]));
    let text = repo.read(".plan/tasks/000/T00005-test-it.md");
    assert!(
        text.ends_with(
            "Every case.\n\n## Links\n\n- Requires: [T00004: Parse it](T00004-parse-it.md), [T00002: Item T00002](T00002-x.md)\n"
        ),
        "{text}"
    );
    repo.run(&["check"]).fine();
    // As a list, with what each was called.
    let made: Value = serde_json::from_str(
        &repo
            .given(
                &["new", "--from", "-", "--format", "json"],
                r#"[{"title": "A"}, {"title": "B"}]"#,
            )
            .fine()
            .out,
    )
    .unwrap();
    assert_eq!(
        (made[0]["id"].as_str(), made[1]["id"].as_str()),
        (Some("T00007"), Some("T00008"))
    );
}

#[test]
fn a_mistake_anywhere_makes_none() {
    let repo = plan();
    for (given, said) in [
        (
            "{\"title\": \"A\"}\n{\"title\": \"B\", \"colour\": \"red\"}",
            "line 2: no field colour; fields are name, title, kind",
        ),
        (
            "{\"title\": \"A\"}\n{\"kind\": \"task\"}",
            "line 2: each item has a title",
        ),
        ("{\"title\": \"A\"}\nnope", "line 2: not JSON"),
        ("[{\"title\": \"A\"}, {\"title\": 3}]", "item 2: title is text"),
        (
            "{\"title\": \"A\", \"kind\": \"epic\"}",
            "kind is one of task, milestone, decision",
        ),
        (
            "{\"title\": \"A\", \"name\": \"x\"}\n{\"title\": \"B\", \"name\": \"x\"}",
            "'x' names two new items",
        ),
        (
            "{\"title\": \"A\", \"name\": \"T00009\"}",
            "'T00009' can't name a new item",
        ),
        ("{\"title\": \"A\", \"requires\": \"later\"}", "no item later"),
        (
            "{\"title\": \"A\", \"name\": \"a\", \"kind\": \"milestone\"}\n{\"title\": \"B\", \"parent\": \"a\", \"requires\": \"a\"}",
            "T00003",
        ),
        (
            "{\"title\": \"A\", \"name\": \"a\", \"parent\": \"b\"}\n{\"title\": \"B\", \"name\": \"b\", \"parent\": \"a\"}",
            "refused",
        ),
        (
            "{\"title\": \"A\", \"name\": \"a\"}\n{\"title\": \"B\", \"kind\": \"milestone\", \"parent\": \"a\"}",
            "a milestone cannot sit under a task",
        ),
        ("{\"title\": \"A\", \"owner\": \"zed\"}", "zed"),
        ("", "nothing to make"),
    ] {
        let did = repo.given(&["new", "--from", "-"], given).refused();
        assert!(did.err.contains(said), "{given}: {did:?}");
        assert_eq!(repo.git(&["status", "--porcelain"]).out, "", "{given}");
    }
    assert!(repo.run(&["new", "--from", "-", "--parent", "T00001"]).code == 2);
    assert!(repo.run(&["new"]).code == 2);
}

#[test]
fn three_hundred_at_once_are_quick() {
    let repo = plan();
    let lines: Vec<String> = (0..300)
        .map(|n| {
            format!(
                r#"{{"name": "n{n}", "title": "Item {n}", "requires": "{}"}}"#,
                if n > 0 { format!("n{}", n - 1) } else { String::new() }
            )
        })
        .collect();
    repo.write("all.jsonl", &lines.join("\n"));
    let (did, seconds) = repo.work(&["new", "--from", "all.jsonl", "--ids"]);
    assert_eq!(did.fine().out.lines().count(), 300);
    assert!(seconds < 3.0, "{seconds} s");
    repo.run(&["check"]).fine();
}

/// A new file's name has a random part after its id, as long as the plan says, and a branch's name leaves it out.
#[test]
fn a_new_file_is_named_apart_from_anyone_elses() {
    let repo = Repo::with_git();
    let names = || -> Vec<String> {
        let read = std::fs::read_dir(repo.path(".plan/tasks/000"));
        let files = read.into_iter().flatten().flatten();
        files.map(|f| f.file_name().to_string_lossy().into_owned()).collect()
    };
    for (config, length) in [("{}\n", 2), ("random_length: 5\n", 5), ("random_length: 0\n", 0)] {
        repo.write(".plan/config.yml", config);
        let before = names();
        repo.run(&["new", "Fix crash"]).fine();
        let name = names().into_iter().find(|n| !before.contains(n)).unwrap();
        match name.split('-').collect::<Vec<_>>().as_slice() {
            [_, "fix", "crash.md"] if length == 0 => {}
            [_, random, "fix", "crash.md"] => {
                assert!(
                    random.len() == length && random.bytes().any(|b| b.is_ascii_digit()),
                    "{name}"
                );
            }
            _ => panic!("{name}"),
        }
    }
    repo.commit("Three");
    repo.run(&["check"]).fine();
    repo.run(&["branch", "T1"]).fine();
    let on = repo.git(&["branch", "--show-current"]).out;
    assert!(on.trim().ends_with("T00001-fix-crash"), "{on}");
    for wrong in ["9", "-1", "two", "[2]"] {
        repo.write(".plan/config.yml", &format!("random_length: {wrong}\n"));
        let did = repo.run(&["check"]);
        assert!(did.out.contains("random_length"), "{wrong}: {did:?}");
    }
}
