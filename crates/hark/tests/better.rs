//! Values that don't fit, names that look like something else, and what must never be run.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use common::Repo;

#[test]
fn a_title_is_only_text() {
    let repo = Repo::new();
    repo.item(
        "T00001",
        "title: 'fix the :bug: in [b]bold[/b]'\nkind: task\nstatus: todo",
        "",
    );
    let listed = repo.run(&["list"]).fine().out;
    assert!(listed.contains("fix the :bug: in [b]bold[/b]"), "{listed}");
    repo.run(&["new", "a\tb"]).refused();
    repo.run(&["title", "T00001", "a\tb"]).refused();
}

#[test]
fn values_that_dont_fit_are_said_and_crash_nothing() {
    for front in [
        "estimate: !!int \"\"",
        "extra: !!bool foo",
        "extra: !!binary x",
        "requires: [[T00002]]",
        "labels: [[a], {b: 1}]",
    ] {
        let repo = Repo::new();
        repo.item("T00001", &format!("title: One\nkind: task\nstatus: todo\n{front}"), "");
        repo.task("T00002");
        let checked = repo.run(&["check"]).refused();
        assert!(
            format!("{}{}", checked.out, checked.err).contains("T00001-x.md"),
            "{front}: {checked:?}"
        );
        for args in [
            &["renumber", "T00002"][..],
            &["list"],
            &["show", "T00002"],
            &["label", "add", "x", "T00002"],
        ] {
            let did = repo.run(args);
            assert!(
                did.code <= 1 && !did.err.contains("panicked"),
                "{front}: {args:?}: {did:?}"
            );
        }
    }
}

#[test]
fn an_empty_id_or_title_is_said() {
    for (text, said) in [
        ("id: T00001\ntitle:", "'title' is empty"),
        ("id:\ntitle: One", "'id' is empty"),
    ] {
        let repo = Repo::new();
        repo.write(
            ".plan/tasks/000/T00001-x.md",
            &format!("---\n{text}\nkind: task\nstatus: todo\n---\n\n# T00001: One\n"),
        );
        repo.task("T00002");
        let checked = repo.run(&["check"]).refused();
        assert!(format!("{}{}", checked.out, checked.err).contains(said), "{checked:?}");
        assert!(repo.run(&["list"]).code <= 1);
    }
}

/// As `next`, `standup`, and the others take it too, but not both at once.
#[test]
fn whose_work_it_is_can_be_said_with_for() {
    let repo = Repo::new();
    repo.write(".plan/people.yml", "ana:\n  name: Ana\n");
    repo.item("T00001", "title: One\nkind: task\nstatus: todo\nassignees: [ana]", "");
    let said = repo.run(&["mine", "--for", "ana"]).fine().out;
    assert!(said.contains("T00001"), "{said}");
    assert_eq!(said, repo.run(&["mine", "ana"]).fine().out);
    let did = repo.run(&["mine", "ana", "--for", "ana"]);
    assert!(did.code == 2 && did.err.contains("cannot be used with"), "{did:?}");
}

#[test]
fn a_mention_ends_with_its_last_letter() {
    let repo = Repo::new();
    repo.write(".plan/people.yml", "ana:\n  name: Ana\n");
    repo.item(
        "T00001",
        "title: One\nkind: task\nstatus: todo",
        "\nAsk @ana- or not.\n",
    );
    assert!(repo.run(&["mine", "ana"]).fine().out.contains("T00001"));
}

#[test]
fn a_file_out_of_its_place_is_told_the_right_one() {
    let repo = Repo::new();
    repo.task("T00001");
    fs::create_dir_all(repo.path(".plan/tasks/0AB")).unwrap();
    fs::rename(
        repo.path(".plan/tasks/000/T00001-x.md"),
        repo.path(".plan/tasks/0AB/T00001-x.md"),
    )
    .unwrap();
    let checked = repo.run(&["check"]).refused();
    assert!(
        format!("{}{}", checked.out, checked.err).contains("tasks/000"),
        "{checked:?}"
    );
}

/// A cloned repository can hold programs; only a directory that a person named in full is searched.
#[cfg(unix)]
#[test]
fn nothing_on_a_relative_path_is_run() {
    let repo = Repo::new();
    repo.task("T00001");
    repo.write("git", "#!/bin/sh\ntouch ran\n");
    fs::set_permissions(repo.path("git"), fs::Permissions::from_mode(0o755)).unwrap();
    for path in [".", "", ":.:/usr/bin:/bin", "./:/usr/bin:/bin"] {
        for args in [&["check"][..], &["standup"], &["mine"]] {
            repo.hark(args).env("PATH", path).output().unwrap();
        }
        assert!(!repo.path("ran").exists(), "PATH={path:?}");
    }
}

/// What hark runs looks for programs too, as a script for `env node` does.
#[cfg(unix)]
#[test]
fn what_is_run_searches_no_relative_path_either() {
    let repo = Repo::new();
    repo.task("T00001");
    for (place, text) in [
        ("node", "touch ran"),
        ("tools/dot", "node 2>/dev/null; echo \"<svg>\""),
        ("tools/ed", "node; true"),
    ] {
        repo.write(place, &format!("#!/bin/sh\n{text}\n"));
        fs::set_permissions(repo.path(place), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!(".:{}:/usr/bin:/bin", repo.path("tools").display());
    let graph = repo
        .hark(&["graph", "--format", "svg", "--renderer", "graphviz"])
        .env("PATH", &path)
        .output()
        .unwrap();
    assert!(graph.status.success(), "{graph:?}");
    repo.hark(&["edit", "T00001"])
        .env("PATH", &path)
        .env("EDITOR", "ed")
        .output()
        .unwrap();
    assert!(!repo.path("ran").exists());
}

#[test]
fn a_search_nested_too_deep_is_refused() {
    let repo = Repo::new();
    repo.task("T00001");
    let deep = format!("{}is:open{}", "(".repeat(50_000), ")".repeat(50_000));
    assert!(repo.run(&["list", "--where", &deep]).code > 0);
    repo.run(&["list", "--where", "((is:open))"]).fine();
}

/// With a HEAD and objects beside it, git would take the plan's directory for a repository and do what its
/// config says, such as run a program to watch files. Nothing is read, and git is never asked.
#[cfg(unix)]
#[test]
fn a_plan_that_poses_as_a_repository_is_never_read() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.write(".plan/HEAD", "ref: refs/heads/main\n");
    fs::create_dir_all(repo.path(".plan/objects")).unwrap();
    fs::create_dir_all(repo.path(".plan/refs")).unwrap();
    repo.write("ran.sh", "#!/bin/sh\ntouch \"$(dirname \"$0\")/ran\"\n");
    fs::set_permissions(repo.path("ran.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    repo.write(
        ".plan/config",
        &format!(
            "[core]\n\tfsmonitor = {}\n\trepositoryformatversion = 0\n",
            repo.path("ran.sh").display()
        ),
    );
    let checked = repo.run(&["check"]).refused();
    assert!(
        checked
            .out
            .contains("HEAD: with what's beside it, git would take the plan for a repository"),
        "{checked:?}"
    );
    for args in [&["list"][..], &["next"], &["since", "1w"], &["standup"]] {
        repo.run(args);
    }
    assert!(!repo.path("ran").exists());
}

/// Archiving and renumbering rewrite links wherever they are in the plan; a link out of it would have them
/// rewrite someone else's files. What starts with a dot is nobody's plan.
#[cfg(unix)]
#[test]
fn links_are_rewritten_only_in_the_plans_own_files() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.task("T00002");
    let outside = repo.path("mine");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("notes.md"), "[one](../tasks/000/T00001-x.md)\n").unwrap();
    std::os::unix::fs::symlink(&outside, repo.path(".plan/notes")).unwrap();
    let did = repo.run(&["renumber", "T00001", "--to", "T00010"]).refused();
    assert!(did.err.contains("notes"), "{did:?}");
    fs::remove_file(repo.path(".plan/notes")).unwrap();
    repo.write(".plan/.drafts/one.md", "[one](../tasks/000/T00001-x.md)\n");
    repo.write(".plan/design.md", "[one](tasks/000/T00001-x.md)\n");
    repo.run(&["renumber", "T00001", "--to", "T00010"]).fine();
    assert_eq!(
        fs::read_to_string(outside.join("notes.md")).unwrap(),
        "[one](../tasks/000/T00001-x.md)\n"
    );
    assert_eq!(repo.read(".plan/.drafts/one.md"), "[one](../tasks/000/T00001-x.md)\n");
    assert_eq!(repo.read(".plan/design.md"), "[one](tasks/000/T00010-x.md)\n");
}
