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

// -- what they start with -------------------------------------------------------------------------

const TEMPLATES: &str = ".plan/templates/tasks";

/// What's under the heading of an item made with these.
fn body(repo: &Repo, args: &[&str]) -> String {
    let id = repo.run(&[&["new", "Parse it", "--ids"], args].concat()).fine().out;
    let text = repo.read(&format!(".plan/tasks/000/{}-parse-it.md", id.trim()));
    let (_, body) = text.rsplit_once(": Parse it\n").unwrap();
    body.to_owned()
}

#[test]
fn each_kind_starts_with_the_projects_template_if_it_has_one() {
    let repo = plan();
    let kinds: [(&str, &[&str], &str); 3] = [
        ("task", &[], "## Out of scope"),
        ("milestone", &["--milestone"], "## Done when"),
        ("decision", &["--decision"], "## Outcome"),
    ];
    for (kind, args, usual) in kinds {
        assert!(body(&repo, args).contains(usual), "{kind}");
    }
    for (kind, args, _) in kinds {
        repo.write(&format!("{TEMPLATES}/{kind}.md"), &format!("Our {kind}.\n\n## Why\n\n"));
        assert_eq!(body(&repo, args), format!("\nOur {kind}.\n\n## Why\n"));
    }
    // Those made at once too; and one's own text goes before it.
    let made = r#"[{"title": "Parse it"}, {"title": "Parse it", "body": "Mine."}, {"title": "Parse it", "body": ""}]"#;
    let ids = repo.given(&["new", "--from", "-", "--ids"], made).fine().out;
    let ends = ["\nOur task.\n\n## Why\n", "\nMine.\n", ": Parse it\n"];
    for (id, end) in ids.lines().zip(ends) {
        let text = repo.read(&format!(".plan/tasks/000/{id}-parse-it.md"));
        assert!(text.ends_with(end), "{text}");
    }
    // An empty one asks for only the title.
    repo.write(&format!("{TEMPLATES}/task.md"), "\n");
    assert_eq!(body(&repo, &[]), "");
    repo.run(&["check"]).fine();
}

#[test]
fn another_template_goes_by_its_name_or_path() {
    let repo = plan();
    let none = repo.run(&["new", "One", "--template", "bug"]).refused().err;
    assert!(
        none.contains("no template called bug: there are none in .plan/templates/tasks/"),
        "{none}"
    );
    repo.write(&format!("{TEMPLATES}/bug.md"), "## Steps\n");
    repo.write(&format!("{TEMPLATES}/spike.md"), "## Question\n");
    repo.write("deep/mine.md", "## Mine\n");
    assert_eq!(body(&repo, &["--template", "bug"]), "\n## Steps\n");
    assert_eq!(body(&repo, &["--template", "deep/mine.md"]), "\n## Mine\n");
    let did = repo
        .hark(&["new", "Here", "--template", "mine.md", "--ids"])
        .current_dir(repo.path("deep"))
        .output()
        .unwrap();
    assert!(Did::from(did).fine().out.starts_with('T'));
    let none = repo.run(&["new", "One", "--template", "bugs"]).refused().err;
    assert!(none.contains("no template called bugs: there are bug, spike"), "{none}");
    let none = repo.run(&["new", "One", "--template", "bug.txt"]).refused().err;
    assert!(none.contains("bug.txt: no such file"), "{none}");
    std::fs::write(repo.path(&format!("{TEMPLATES}/bad.md")), [0xff, 0xfe]).unwrap();
    let bad = repo.run(&["new", "One", "--template", "bad"]).refused().err;
    assert!(bad.contains(".plan/templates/tasks/bad.md: not valid UTF-8"), "{bad}");
}

#[test]
fn a_bare_one_has_only_its_title() {
    let repo = plan();
    repo.write(&format!("{TEMPLATES}/task.md"), "Ours.\n");
    assert_eq!(body(&repo, &["--bare"]), "");
    let id = repo
        .given(&["new", "Parse it", "--body-file", "-", "--ids"], "")
        .fine()
        .out;
    let text = repo.read(&format!(".plan/tasks/000/{}-parse-it.md", id.trim()));
    assert!(text.ends_with(": Parse it\n"), "{text}");
    for two in [
        ["--bare", "--template=x"],
        ["--bare", "--body-file=x"],
        ["--template=x", "--body-file=x"],
    ] {
        assert_eq!(repo.run(&[&["new", "One"][..], &two].concat()).code, 2);
    }
    // A decision that has no Outcome can still be answered.
    let id = repo
        .run(&["new", "Parse it", "--decision", "--bare", "--ids"])
        .fine()
        .out;
    let id = id.trim();
    repo.run(&["status", "done", id, "--answer", &format!("{id}=By hand.")])
        .fine();
    let text = repo.read(&format!(".plan/tasks/000/{id}-parse-it.md"));
    assert!(text.ends_with(": Parse it\n\n## Outcome\n\nBy hand.\n"), "{text}");
    repo.run(&["check"]).fine();
}

/// A repository from someone else can have a link to any file of whoever clones it.
#[cfg(unix)]
#[test]
fn a_template_thats_a_symlink_is_refused() {
    let repo = plan();
    repo.write("secret", "The key.\n");
    repo.write(&format!("{TEMPLATES}/bug.md"), "## Steps\n");
    std::os::unix::fs::symlink(repo.path("secret"), repo.path(&format!("{TEMPLATES}/task.md"))).unwrap();
    let why = repo.run(&["new", "One"]).refused().err;
    assert!(
        why.contains("templates/tasks/task.md") && why.contains("symlink"),
        "{why}"
    );
}
