//! What `check` says of each thing that can be wrong: every message, whole, and nothing beside it.
#![allow(clippy::disallowed_methods, clippy::unwrap_used)]

mod common;

use common::Repo;

/// What check says of a plan, a line each, without the count.
fn told(repo: &Repo) -> Vec<String> {
    let did = repo.run(&["check"]);
    let said = format!("{}{}", did.out, did.err);
    said.lines()
        .map(str::trim)
        .filter(|l| l.starts_with("error") || l.starts_with("warning"))
        .map(str::to_owned)
        .collect()
}

/// A plan of one file, with this in its frontmatter and body.
fn of(front: &str, body: &str) -> Vec<String> {
    let repo = Repo::new();
    repo.write(".plan/tasks/000/T00001-x.md", &format!("---\n{front}\n---\n\n{body}"));
    told(&repo)
}

const FINE: &str = "id: T00001\ntitle: One\nkind: task\nstatus: todo";
const HEAD: &str = "# T00001: One\n";

/// What's said of the one file, in short: `e` for an error, `w` for a warning.
fn short(said: Vec<String>) -> Vec<String> {
    said.into_iter()
        .map(|l| {
            l.replace("error: T00001-x.md: ", "e ")
                .replace("warning: T00001-x.md: ", "w ")
        })
        .collect()
}

#[test]
fn a_file_thats_fine_has_nothing_said_of_it() {
    for more in [
        "",
        "\nlabels: [a, big-thing, c++, .net, v1.2, ui/cli, été, हिन्दी]",
        "\nparent: null\nlabels: []\nrequires: []\nestimate:\ndue: ~",
        "\nlabels:\n- a\n- 007",
        "\ndue: '2026-02-28'\nestimate: {total: 3d, remaining: 1d4h}",
    ] {
        assert_eq!(of(&format!("{FINE}{more}"), HEAD), [""; 0], "{more}");
    }
}

#[test]
fn each_mistake_in_frontmatter_is_told() {
    let cases: [(&str, &[&str]); 20] = [
        (
            "id: T00001",
            &[
                "e missing field 'title'",
                "e missing field 'kind'",
                "e missing field 'status'",
            ],
        ),
        ("- a", &["e frontmatter must be a mapping"]),
        (
            "id: T00001\ntitle: One\nkind: thing\nstatus: later\nzebra: 1",
            &[
                "w unknown field 'zebra'; a newer hark may know it",
                "e kind 'thing' is not one of task, milestone, decision",
                "e status 'later' is not one of todo, in-progress, handed-off, done, dropped; if it isn't a slip, it may be from a newer hark: upgrade this one",
            ],
        ),
        (
            "id: T00001\ntitle: null\nkind: [task]\nstatus: {a: b}",
            &[
                "e 'kind' must be text, not a list or a mapping",
                "e 'status' must be text, not a list or a mapping",
                "e 'title' is empty",
            ],
        ),
        (
            "id: T00002\ntitle: One\nkind: task\nstatus: todo",
            &["e id T00002 does not match the filename"],
        ),
        (
            "id: T00001\ntitle: ' '\nkind: task\nstatus: todo\nlabels: a\nestimate: lots\ndue: soon\nstarted: 2026-13-01",
            &[
                "e 'title' is empty",
                "e 'labels' must be a list, like [a, b]",
                "e 'estimate' must be a mapping, like {total: 3d, remaining: 1d4h}",
                "e 'due' must be a date like 2027-02-26, not 'soon'",
                "e 'started': 2026-13-01 isn't a real date: months go from 01 to 12",
            ],
        ),
        (
            "labels: [Big Thing]",
            &["w label 'Big Thing' should be lower case, with hyphens for spaces: big-thing"],
        ),
        (
            "labels: [a🎉]",
            &["w label 'a🎉' has an emoji, 🎉: labels are words, to be typed and searched for"],
        ),
        (
            "labels: ['-', --a, '.']",
            &[
                "w label '-' should be lower case, with hyphens for spaces",
                "w label '--a' should be lower case, with hyphens for spaces: a",
                "w label '.' should be lower case, with hyphens for spaces",
            ],
        ),
        ("started: 2026-01-01", &["w has a 'started' date but is todo"]),
        ("finished: 2026-01-01", &["w has a 'finished' date but is todo"]),
        (
            "status: done\nstarted: 2026-01-02\nfinished: 2026-01-01",
            &["w finished 2026-01-01, before it started 2026-01-02"],
        ),
        ("status: done\nstarted: 2026-01-02\nfinished: 2026-01-02", &[]),
        (
            "status: in-progress\nfinished: 2026-01-01",
            &["w has a 'finished' date but is in-progress"],
        ),
        ("parent: T00001", &["e parent cycle: T00001 -> T00001"]),
        ("parent: T00009", &["e parent T00009 does not exist"]),
        (
            "requires: [T00001]",
            &[
                "e 'requires' is set but '## Links' has no '- Requires:' line",
                "e requires itself",
            ],
        ),
        (
            "requires: [x, T00002, T00002]",
            &[
                "e requires entry 'x' is not an id, like T0002A",
                "e requires lists T00002 twice",
                "e 'requires' is set but '## Links' has no '- Requires:' line",
                "e requires x, which does not exist",
                "e requires T00002, which does not exist",
            ],
        ),
        (
            "owner: ana",
            &["e names ana, who isn't in .plan/people.yml; add them there"],
        ),
        (
            "kind: decision\nstatus: done",
            &["e decided, but '## Outcome' is empty; it should say what was decided"],
        ),
    ];
    for (more, want) in cases {
        let front = if more.starts_with("id:") || more.starts_with("- ") {
            more.to_owned()
        } else {
            let kept = FINE
                .lines()
                .filter(|l| !more.lines().any(|m| m.split(':').next() == l.split(':').next()));
            kept.chain(more.lines()).collect::<Vec<_>>().join("\n")
        };
        assert_eq!(short(of(&front, HEAD)), want, "{more}");
    }
}

#[test]
fn each_mistake_in_a_body_is_told() {
    let fences = "```\n# T00001: One\n```\n";
    let twice = format!("{HEAD}\n## Links\n\n- Requires: [a](T00002-x.md)\n- Requires: [a](T00002-x.md)\n");
    let once = format!("{HEAD}\n## Links\n\n- Requires: [a](T00002-x.md)\n");
    let links = format!(
        "{HEAD}\n[a](nope.md) [a](nope.md) [b](../../../../up.md) [c](../../../a.md#none) [d](../../../b.md#there) [e](../../../b.txt) [f](../../../src/) [g](nothere) [h](T00001-x.md#t00001-one) [i](T00001-x.md#nope)\n"
    );
    let stopped = format!("{HEAD}\n<<<<<<< a\nx\n=======\ny\n>>>>>>> b\n");
    let shown = format!("{HEAD}\n```\n<<<<<<< a\nx\n=======\ny\n>>>>>>> b\n```\n");
    let long = format!("{}x", "long ".repeat(40));
    for (title, body, want) in [
        (
            "One",
            "# T00001: Two\n",
            &["w first heading should be '# T00001: One'"][..],
        ),
        ("One", "", &["w first heading should be '# T00001: One'"]),
        ("One", fences, &["w first heading should be '# T00001: One'"]),
        (
            "two  spaces",
            "# T00001: two  spaces\n",
            &["w 'title' has several spaces together: it's shown with one"],
        ),
        (
            "gone 🎉",
            "# T00001: gone 🎉\n",
            &["w 'title' has an emoji, 🎉: titles are words, to be typed and searched for"],
        ),
        (
            &long,
            &format!("# T00001: {long}\n"),
            &["w 'title' is over 120 characters; what doesn't fit in a line belongs in the body"],
        ),
        (
            "One",
            &twice,
            &[
                "e more than one '- Requires:' line under '## Links'",
                "e links to T00002-x.md, which does not exist",
            ],
        ),
        (
            "One",
            &once,
            &[
                "e has a '- Requires:' line but no 'requires' field",
                "e links to T00002-x.md, which does not exist",
            ],
        ),
        (
            "One",
            &links,
            &[
                "w links to T00001#nope, but there is no such section",
                "w links to nope.md, which does not exist",
                "w links to ../../../../up.md, outside the repository",
                "w links to ../../../a.md#none, which does not exist",
                "w links to ../../../b.md#there, but there is no such section",
                "w links to nothere, which does not exist",
            ],
        ),
        (
            "One",
            &stopped,
            &["e has git conflict markers, from line 10: keep what you want of each side, and take the markers out"],
        ),
        ("One", &shown, &[]),
    ] {
        let repo = Repo::with_git();
        repo.write("b.md", "# Here\n");
        repo.write("b.txt", "");
        repo.write("src/x.rs", "");
        repo.write(
            ".plan/tasks/000/T00001-x.md",
            &format!("---\n{}\n---\n\n{body}", FINE.replace("One", title)),
        );
        assert_eq!(short(told(&repo)), want, "{title:?} {body:?}");
    }
}

#[test]
fn each_mistake_between_items_is_told() {
    let repo = Repo::new();
    let item = |n: u32, rest: &str, links: &[u32]| {
        let to: Vec<String> = links.iter().map(|l| format!("[T{l:05X}](T{l:05X}-x.md)")).collect();
        let line = if links.is_empty() {
            String::new()
        } else {
            format!("\n## Links\n\n- Requires: {}\n", to.join(", "))
        };
        let ids: Vec<String> = links.iter().map(|l| format!("T{l:05X}")).collect();
        let requires = if links.is_empty() {
            String::new()
        } else {
            format!("\nrequires: [{}]", ids.join(", "))
        };
        repo.item(
            &format!("T{n:05X}"),
            &format!("title: Item {n}\n{rest}{requires}"),
            &line,
        );
    };
    item(1, "kind: milestone\nstatus: done", &[]);
    item(2, "kind: task\nstatus: todo\nparent: T00001", &[]);
    item(3, "kind: milestone\nstatus: todo", &[]);
    item(4, "kind: task\nstatus: done\nparent: T00003", &[]);
    item(5, "kind: milestone\nstatus: in-progress", &[]);
    item(6, "kind: milestone\nstatus: todo\nparent: T00002", &[]);
    item(7, "kind: task\nstatus: dropped", &[]);
    item(8, "kind: task\nstatus: todo", &[7]);
    item(9, "kind: task\nstatus: done", &[2]);
    item(10, "kind: milestone\nstatus: todo\ndue: 2026-01-01", &[]);
    item(11, "kind: milestone\nstatus: todo\nparent: T0000A", &[]);
    item(12, "kind: task\nstatus: todo\nparent: T0000B\ndue: 2026-01-02", &[]);
    item(13, "kind: task\nstatus: todo\nparent: T0000B\ndue: 2026-01-01", &[10]);
    item(14, "kind: task\nstatus: todo", &[15]);
    item(15, "kind: task\nstatus: todo", &[14]);
    item(16, "kind: milestone\nstatus: todo", &[17]);
    item(17, "kind: task\nstatus: todo\nparent: T00010", &[]);
    item(18, "kind: milestone\nstatus: todo\nparent: T00013", &[]);
    item(19, "kind: milestone\nstatus: todo\nparent: T00012", &[]);
    // Nothing need be under one that nobody will do.
    item(20, "kind: milestone\nstatus: dropped", &[]);
    assert_eq!(
        told(&repo),
        [
            "warning: T00003-x.md: every child is finished, but this is not done",
            "warning: T00005-x.md: milestone is in-progress but has no children",
            "warning: T0000C-x.md: due 2026-01-02, after its parent's due date 2026-01-01 (from T0000A)",
            "error: T00012-x.md: parent cycle: T00012 -> T00013 -> T00012",
            "error: T00001-x.md: marked done, but T00002 is todo",
            "error: T00009-x.md: marked done, but it requires T00002, and T00002 is todo",
            "error: tasks: requirement cycle: T0000A -> T0000B -> T0000D -> T0000A",
            "error: T00006-x.md: a milestone cannot sit under a task; its parent must be a milestone or decision",
            "error: T00008-x.md: requires T00007, which is dropped",
            "error: T0000D-x.md: requires T0000A, which contains it; a parent comes after its children",
            "error: T00010-x.md: requires T00011, which it contains; a parent comes after its children",
        ]
    );
}

#[test]
fn each_mistake_about_people_is_told() {
    let repo = Repo::new();
    repo.item(
        "T00001",
        "title: One\nkind: task\nstatus: todo\nassignees: [ana, cy]",
        "\n@ana and @dee, not x@eve.\n",
    );
    repo.write(
        ".plan/people.yml",
        "ana: {name: [a], emails: ana@example.com, shoe: 9}\nBen: {}\nme: {}\ncy:\ndi: 4\ned: {emails: [x@example.com]}\nfay: {emails: [X@example.com]}\n",
    );
    assert_eq!(
        told(&repo),
        [
            "warning: people.yml: ana: unknown field 'shoe'; a newer hark may know it",
            "warning: T00001-x.md: mentions @dee, who isn't in people.yml",
            "error: people.yml: ana: 'name' must be text",
            "error: people.yml: ana: 'emails' must be a list, like [ana@example.com]",
            "error: people.yml: 'Ben' isn't a handle: lowercase letters, digits, -, and _, like ana or j-smith",
            "error: people.yml: 'me' can't be a handle: it means whoever is running hark",
            "error: people.yml: di: must be a mapping, with name, emails, and username",
            "error: people.yml: fay: X@example.com is also ed's",
        ]
    );
    repo.write(".plan/people.yml", "- ana\n");
    assert_eq!(
        told(&repo),
        [
            "warning: T00001-x.md: mentions @ana, who isn't in people.yml",
            "warning: T00001-x.md: mentions @dee, who isn't in people.yml",
            "error: people.yml: must be a mapping of handles to people",
            "error: T00001-x.md: names ana, who isn't in .plan/people.yml; add them there",
            "error: T00001-x.md: names cy, who isn't in .plan/people.yml; add them there",
        ]
    );
    repo.write(".plan/people.yml", "ana: [\n");
    assert_eq!(
        told(&repo),
        [
            "warning: T00001-x.md: mentions @ana, who isn't in people.yml",
            "warning: T00001-x.md: mentions @dee, who isn't in people.yml",
            "error: people.yml: not valid YAML: while parsing a node, did not find expected node content (line 2, column 1)",
            "error: T00001-x.md: names ana, who isn't in .plan/people.yml; add them there",
            "error: T00001-x.md: names cy, who isn't in .plan/people.yml; add them there",
        ]
    );
}

/// Files that aren't items are told of, but for the hidden ones that editors and systems leave.
/// Unix only: making a symlink on Windows takes rights that a test can't count on.
#[cfg(unix)]
#[test]
fn each_file_out_of_place_is_told() {
    let repo = Repo::new();
    let text = repo.read(&repo.task("T00001"));
    for place in [
        "tasks/000/T00002.md",
        "tasks/001/T00003-x.md",
        "tasks/000/notes.txt",
        "tasks/T00004-x.md",
        "tasks/000/deep/T00005-x.md",
        "tasks/000/t00006-x.md",
        "tasks/000/T00007-X y.md",
        "archive/000/T00008-x.txt",
        "tasks/000/.DS_Store",
        "tasks/000/.T00001-x.md.swp",
    ] {
        repo.write(&format!(".plan/{place}"), &text);
    }
    std::os::unix::fs::symlink("T00001-x.md", repo.path(".plan/tasks/000/T00009-x.md")).unwrap();
    std::os::unix::fs::symlink("me@here.1", repo.path(".plan/tasks/000/.#T00001-x.md")).unwrap();
    assert_eq!(
        told(&repo),
        [
            "error: archive/000/T00008-x.txt: not a task file: expected archive/<bucket>/T0002A-<slug>.md",
            "error: tasks/000/T00002.md: not a task file: expected tasks/<bucket>/T0002A-<slug>.md",
            "error: tasks/000/T00007-X y.md: not a task file: expected tasks/<bucket>/T0002A-<slug>.md",
            "error: tasks/000/T00009-x.md: is a symlink, which hark won't follow: put the file itself there",
            "error: tasks/000/deep: not a task file: expected tasks/<bucket>/T0002A-<slug>.md",
            "error: tasks/000/notes.txt: not a task file: expected tasks/<bucket>/T0002A-<slug>.md",
            "error: tasks/000/t00006-x.md: not a task file: expected tasks/<bucket>/T0002A-<slug>.md",
            "error: tasks/001/T00003-x.md: belongs in tasks/000/, by its id",
            "error: tasks/T00004-x.md: belongs in tasks/000/, by its id",
        ]
    );
}

/// A name that isn't UTF-8, which only some systems allow, is told of once, by check, and everything else passes
/// over it: nothing shows it with a character that stands in for what couldn't be read.
#[cfg(target_os = "linux")]
#[test]
fn a_name_that_isnt_utf8_is_told_of_once() {
    use std::{fs, os::unix::ffi::OsStrExt};
    let repo = Repo::with_git();
    let text = repo.read(&repo.task("T00001"));
    let tasks = repo.path(".plan/tasks");
    fs::write(
        tasks
            .join("000")
            .join(std::ffi::OsStr::from_bytes(b"T00002-ab-caf\xe9.md")),
        &text,
    )
    .unwrap();
    fs::create_dir(tasks.join(std::ffi::OsStr::from_bytes(b"0\xff1"))).unwrap();
    let told = told(&repo);
    assert_eq!(
        told.iter().filter(|t| t.contains("its name isn't UTF-8")).count(),
        2,
        "{told:?}"
    );
    assert!(
        told.iter()
            .any(|t| t == "error: tasks/000/T00002-ab-caf\\xe9.md: its name isn't UTF-8, so it isn't read; rename it")
            && told.iter().any(|t| t.starts_with("error: tasks/0\\xff1: ")),
        "{told:?}"
    );
    for args in [&["list"][..], &["next"], &["show", "T00001"], &["new", "Another"]] {
        let did = repo.run(args);
        assert!(
            !did.out.contains('\u{FFFD}') && !did.err.contains('\u{FFFD}'),
            "{args:?}: {did:?}"
        );
    }
}
