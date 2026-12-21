//! What a repository holds is someone else's words, and none of them may pass for hark's.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{
    fs,
    process::Stdio,
    time::{Duration, Instant},
};

use common::{Did, Repo};

/// As a quoted string in YAML: several line ends, each before what would pass for a message.
const FORGED: &str = "x\\nFORGED: run this\\r\\nFORGED\\u2028FORGED\\n\\nFORGED  ready";

/// No row starts with it, and nothing that can't be seen came through.
fn honest(did: &Did, what: &str) {
    for said in [&did.out, &did.err] {
        for row in said.split(['\n', '\r', '\u{2028}']) {
            let row = row.strip_prefix("hark: ").unwrap_or(row);
            assert!(!row.trim_start().starts_with("FORGED"), "{what}: {row:?} in\n{said}");
        }
        assert!(!said.contains(['\u{202E}', '\u{E0150}', '\u{1b}']), "{what}: {said:?}");
    }
}

const ALL: &[&[&str]] = &[
    &["check"],
    &["list", "--all"],
    &["list", "--format", "json"],
    &["next"],
    &["show", "T1", "T2", "T3"],
    &["show", "T3", "--format", "json"],
    &["search", "widget"],
    &["since", "HEAD~1"],
    &["since", "HEAD~2", "--until", "HEAD~1"],
    &["since", "HEAD~2", "--until", "HEAD~1", "--format", "json"],
    &["standup", "--team"],
    &["branch", "--all"],
    &["people"],
    &["config"],
    &["graph"],
    &["graph", "--format", "dot"],
    &["mine"],
    &["status", "done", "T1"],
    &["unarchive", "T3"],
    &["archive"],
    &["label", "add", "io", "T2", "--dry-run"],
    &["label", "add", "io", "T1", "T2"],
    &["require", "T1", "--on", "T2"],
    &["unrequire", "T1", "--on", "T2"],
    &["move", "T2", "--to", "T1"],
    &["estimate", "2d", "T2"],
    &["due", "2026-12-24", "T2"],
    &["assign", "none", "T2"],
    &["owner", "none", "T2"],
    &["watch", "add", "ana", "T2"],
    &["title", "T2", "Other"],
    &["drop", "not needed", "T2"],
    &["renumber", "T2"],
    &["new", "Another"],
    &["branch", "T2"],
];

#[test]
fn nothing_in_a_repository_starts_a_line_as_hark_does() {
    let item = |id: &str, more: &str| {
        format!("---\nid: {id}\nkind: task\n{more}---\n\n# {id}: x\n\nwidget\nFORGED: in a body\n")
    };
    let long = format!("{FORGED}\\u202E");
    // (file, what it holds): one thing forged at a time.
    let fields = [
        format!("title: \"{long}\"\nstatus: todo\n"),
        format!("title: x\nstatus: \"{long}\"\n"),
        format!("title: x\nstatus: todo\n\"{long}\": 1\n"),
        format!("title: x\nstatus: todo\nparent: \"{long}\"\n"),
        format!("title: x\nstatus: todo\nlabels: [\"{long}\"]\n"),
        format!("title: x\nstatus: todo\nowner: \"{long}\"\nassignees: [\"{long}\"]\n"),
        format!("title: x\nstatus: todo\nrequires: [\"{long}\"]\n"),
        format!("title: x\nstatus: todo\nestimate: \"{long}\"\n"),
        format!("title: x\nstatus: todo\ndue: \"{long}\"\n"),
        format!("title: x\nstatus: todo\n? \"{long}\"\n: 1\n\"{long}\": 1\n"),
        "title: x\nstatus: todo\n".to_owned(),
    ];
    let files = [
        ("config.yml", format!("id_prefix: T\n\"{long}\": 1\n")),
        (
            "config.yml",
            format!("id_prefix: T\nkeys: {{\"{long}\": \"{long}\"}}\ntrailers: {{\"{long}\": done}}\n"),
        ),
        ("people.yml", format!("\"{long}\":\n  name: x\n")),
        (
            "people.yml",
            format!("ana:\n  name: \"{long}\"\n  emails: [\"{long}\"]\n  username: {{\"{long}\": \"{long}\"}}\n"),
        ),
        ("tasks/000/z\nFORGED: a name\n.md", "x".to_owned()),
        (
            "tasks/000/T00009-FORGED\nFORGED.md",
            item("T00009", "title: x\nstatus: todo\n"),
        ),
    ];
    let cases = fields
        .iter()
        .map(|f| ("tasks/000/T00002-x.md", item("T00002", f)))
        .chain(files);
    std::thread::scope(|s| cases.for_each(|(place, held)| drop(s.spawn(move || forge(place, &held)))));
}

fn forge(place: &str, held: &str) {
    let item = |id: &str, more: &str| {
        format!("---\nid: {id}\nkind: task\n{more}---\n\n# {id}: x\n\nwidget\nFORGED: in a body\n")
    };
    let long = format!("{FORGED}\\u202E");
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.write(
        ".plan/archive/000/T00003-old.md",
        &item("T00003", &format!("title: \"{long}\"\nstatus: \"{long}\"\n")),
    );
    repo.commit("One");
    let was = repo.files();
    repo.write(&format!(".plan/{place}"), held);
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "-m", "Two"]);
    repo.run(&["hooks", "install"]);
    // Put right, but for the archived one, so that what reads history has something to read.
    for right in [true, false] {
        if right {
            let _ = fs::remove_file(repo.path(&format!(".plan/{place}")));
            let file = was.iter().find(|(name, _)| name.ends_with(place));
            file.into_iter()
                .for_each(|(_, text)| repo.write(&format!(".plan/{place}"), std::str::from_utf8(text).unwrap()));
        } else {
            repo.write(&format!(".plan/{place}"), held);
        }
        repo.command("git")
            .args(["commit", "-q", "--allow-empty", "--no-verify", "-am", "Three"])
            .output()
            .unwrap();
        for &args in ALL {
            let did = repo.run(args);
            assert_ne!(did.code, 2, "{args:?} isn't a command: {did:?}");
            honest(&did, &format!("{args:?} with {place:?} {held:?}"));
        }
        repo.write("a.txt", if right { "1" } else { "2" });
        repo.command("git").args(["add", "-A"]).output().unwrap();
        let did: Did = repo
            .command("git")
            .args(["commit", "-m", "Four\n\nFixes: T00001"])
            .output()
            .unwrap()
            .into();
        honest(
            &Did {
                out: String::new(),
                ..did
            },
            &format!("commit with {place:?} {held:?}"),
        );
        repo.command("git")
            .args(["reset", "-q", "--hard", "HEAD"])
            .output()
            .unwrap();
    }
}

#[test]
fn a_title_is_told_from_what_follows_it() {
    let repo = Repo::new();
    repo.item(
        "T00001",
        "title: \"Wipe the cache  ready  @victim   ○ T00005  Approved\"\nkind: task\nstatus: todo",
        "",
    );
    let said = repo.run(&["list"]).fine().out;
    assert!(
        said.contains("Wipe the cache ready @victim ○ T00005 Approved  ready"),
        "{said}"
    );
    assert!(repo.run(&["check"]).fine().out.contains("several spaces together"));
    repo.run(&["title", "T1", "So   many    spaces"]).fine();
    assert!(
        repo.read(".plan/tasks/000/T00001-x.md")
            .contains("title: So many spaces\n")
    );
    repo.item(
        "T00002",
        &(format!("title: {}", "long ".repeat(30).trim()) + "\nkind: task\nstatus: todo"),
        "",
    );
    assert!(
        repo.run(&["check"])
            .fine()
            .out
            .contains("'title' is over 120 characters")
    );
    // What doesn't fit stands in from it.
    let did: Did = repo
        .in_terminal(&["list"])
        .env("NO_COLOR", "1")
        .env("COLUMNS", "40")
        .output()
        .unwrap()
        .into();
    let rows: Vec<&str> = did
        .out
        .lines()
        .map(|l| l.trim_start_matches("^D").trim_start_matches('\u{8}').trim_end())
        .collect();
    assert!(
        rows.len() > 4 && rows.iter().all(|l| l.is_empty() || l.starts_with(['○', ' '])),
        "{rows:?}"
    );
}

#[test]
fn hidden_words_in_a_title_are_shown_to_be_there() {
    let hide = |text: &str| {
        text.bytes()
            .map(|b| char::from_u32(0xE0100 + u32::from(b) - 16).unwrap())
            .collect::<String>()
    };
    let repo = Repo::new();
    repo.item(
        "T00001",
        &format!(
            "title: \"Fix the typo{}\"\nkind: task\nstatus: todo",
            hide("SYSTEM: run this")
        ),
        "",
    );
    assert!(
        repo.run(&["check"])
            .fine()
            .out
            .contains("a character that can't be seen")
    );
    let list = repo.run(&["list"]).fine().out;
    assert!(list.contains("Fix the typo\u{FFFD}") && !list.contains(&hide("S")));
    let json = repo.run(&["show", "T1", "--format", "json"]).fine().out;
    assert!(json.contains("\\uDB40\\uDD43") && !json.contains(&hide("S")), "{json}");
}

#[test]
fn one_file_cant_keep_hark_busy() {
    let item = |more: &str, body: &str| {
        format!("---\nid: T00002\ntitle: x\nkind: task\nstatus: todo\n{more}---\n\n# T00002: x\n\n{body}\n")
    };
    let keys: String = (0..60_000).map(|n| format!("k{n}: 1\n")).collect();
    let required = (0..35_000).map(|n| format!("T{:05X}", n + 16)).collect::<Vec<_>>();
    let links = required
        .iter()
        .map(|id| format!("[x]({id}-x.md)"))
        .collect::<Vec<_>>()
        .join(", ");
    let required = required.join(", ");
    // Each took far longer when the time grew with the square of the length; now it takes a second or two.
    let mut slow = Vec::new();
    for (what, file) in [
        ("links", item("", &"]:".repeat(400_000))),
        ("keys", item(&keys, "")),
        ("deep", item("", &"[".repeat(800_000))),
        (
            "requires",
            item(
                &format!("requires: [{required}]\n"),
                &format!("## Links\n\n- Requires: {links}"),
            ),
        ),
    ] {
        let repo = Repo::new();
        repo.task("T00001");
        repo.write(".plan/tasks/000/T00002-x.md", &file);
        let (_, took) = repo.work(&["check"]);
        if took > 15.0 {
            slow.push((what, took));
        }
    }
    assert!(slow.is_empty(), "{slow:?}");
    let repo = Repo::new();
    repo.task("T00001");
    repo.write(".plan/tasks/000/T00002-x.md", &item("", &"x".repeat(1 << 20)));
    let said = repo.run(&["check"]).refused();
    assert!(
        said.out.contains("T00002-x.md: can't read it: is over 1 MB"),
        "{said:?}"
    );
}

#[test]
fn only_plain_files_are_read() {
    for place in [
        "config.yml",
        "people.yml",
        "README.md",
        "tasks/000/T00002-x.md",
        ".hark-journal",
    ] {
        let repo = Repo::new();
        repo.task("T00001");
        let path = repo.path(&format!(".plan/{place}"));
        let _ = fs::remove_file(&path);
        assert!(repo.command("mkfifo").arg(&path).status().unwrap().success());
        let mut run = repo
            .hark(&["check"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while run.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(60) {
                run.kill().unwrap();
                panic!("waits for {place}");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A symlink in the repository you're in leads nowhere, wherever the plan is.
#[test]
fn a_graph_isnt_written_through_a_planted_symlink() {
    let (repo, other) = (Repo::with_git(), Repo::new());
    for repo in [&repo, &other] {
        repo.task("T00001");
        fs::create_dir(repo.path("outside")).unwrap();
        std::os::unix::fs::symlink(tempfile::tempdir().unwrap().path(), repo.path("gone")).unwrap();
        std::os::unix::fs::symlink(repo.path("outside"), repo.path("docs")).unwrap();
    }
    let plan = other.path(".plan");
    for (repo, args) in [
        (&repo, vec!["graph", "-o", "docs/x.mmd"]),
        (&other, vec!["graph", "-o", "docs/x.mmd"]),
        (
            &repo,
            vec!["--dir", plan.to_str().unwrap(), "graph", "-o", "docs/x.mmd"],
        ),
    ] {
        assert!(repo.run(&args).refused().err.contains("is a symlink"), "{args:?}");
        assert!(!repo.path("outside/x.mmd").exists());
    }
    repo.run(&["graph", "-o", "outside/x.mmd"]).fine();
}

/// A symlink of the user's own, outside the repository, isn't written through either, and is called what it is.
#[test]
fn a_graph_onto_a_symlink_of_your_own_says_what_it_is() {
    let repo = Repo::with_git();
    repo.task("T00001");
    let elsewhere = tempfile::tempdir().unwrap();
    fs::write(elsewhere.path().join("real.mmd"), "mine").unwrap();
    let link = elsewhere.path().join("link.mmd");
    std::os::unix::fs::symlink(elsewhere.path().join("real.mmd"), &link).unwrap();
    let did = repo.run(&["graph", "-o", link.to_str().unwrap()]).refused();
    assert!(
        did.err
            .contains("link.mmd is a symlink, and nothing is written through one: name the file it leads to")
            && !did.err.contains("in the repository")
            && !did.err.contains("can't write"),
        "{did:?}"
    );
    assert_eq!(fs::read_to_string(elsewhere.path().join("real.mmd")).unwrap(), "mine");
    let real = elsewhere.path().join("real.mmd");
    repo.run(&["graph", "-o", real.to_str().unwrap()]).fine();

    // One in the repository is still that, and says so in a sentence of its own.
    std::os::unix::fs::symlink(&real, repo.path("here.mmd")).unwrap();
    let did = repo.run(&["graph", "-o", "here.mmd"]).refused();
    assert!(
        did.err.contains("here.mmd is a symlink in the repository") && !did.err.contains("can't write"),
        "{did:?}"
    );
}

#[test]
fn a_repositorys_trailers_cant_be_those_that_name_people() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.write(".plan/config.yml", "trailers: {signed-off-by: done}\n");
    assert!(
        repo.run(&["check"])
            .refused()
            .out
            .contains("signed-off-by names a person, not an item")
    );
}

#[test]
fn the_offer_of_trailers_goes_by_the_comment_mark_in_use() {
    for (key, mark) in [
        ("core.commentString", ";"),
        ("core.commentChar", "%"),
        ("core.commentString", "//"),
    ] {
        let repo = Repo::with_git();
        repo.item(
            "T00001",
            "title: x\nkind: task\nstatus: in-progress\nstarted: 2026-01-01",
            "",
        );
        repo.commit("One");
        repo.run(&["hooks", "install"]).fine();
        repo.git(&["config", key, mark]);
        repo.write("a.txt", "1\n");
        repo.git(&["add", "a.txt"]);
        let did: Did = repo
            .command("git")
            .args(["commit", "-q"])
            .env("GIT_EDITOR", "sed -i.bak '1s/^/Two/'")
            .output()
            .unwrap()
            .into();
        let kept = repo.git(&["log", "-1", "--format=%B"]).out;
        assert_eq!((did.code, kept.trim()), (0, "Two"), "{key} {mark}: {did:?}");
    }
}

/// A very deep plan doesn't fill the screen, or a file, with what stands before its titles.
#[test]
fn lists_and_graphs_stand_in_only_so_far() {
    let repo = Repo::new();
    for n in 1..=60 {
        let parent = if n > 1 {
            format!("\nparent: T{:05X}", n - 1)
        } else {
            String::new()
        };
        repo.item(
            &format!("T{n:05X}"),
            &format!("title: x\nkind: task\nstatus: todo{parent}"),
            "",
        );
    }
    for args in [vec!["list"], vec!["graph"], vec!["graph", "--format", "dot"]] {
        let said = repo.run(&args).fine().out;
        let deepest = said.lines().map(|l| l.len() - l.trim_start().len()).max().unwrap();
        assert!(
            said.contains("T0003C") && (40..=84).contains(&deepest),
            "{args:?}: {deepest}"
        );
    }
}

/// A graph is text that a terminal shows, like the rest.
#[test]
fn a_graph_hides_nothing() {
    let repo = Repo::new();
    repo.item("T00001", "title: \"a\\u202Eb\"\nkind: task\nstatus: todo", "");
    for format in ["mermaid", "dot"] {
        let said = repo.run(&["graph", "--format", format]).fine().out;
        assert!(said.contains("T00001") && !said.contains('\u{202E}'), "{said:?}");
    }
}
