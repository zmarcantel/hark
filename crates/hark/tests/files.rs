//! What a change does to a file, to the letter: all that it didn't ask for is as its writer left it.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::Repo;

const PLACE: &str = ".plan/tasks/000/T00001-x.md";

fn repo() -> Repo {
    let repo = Repo::new();
    repo.write(".plan/people.yml", "ana:\nben:\n");
    (2..=6).for_each(|n| drop(repo.task(&format!("T{n:05X}"))));
    repo
}

/// Write item 1 as given, change it, and see what the file then holds.
#[track_caller]
fn becomes(repo: &Repo, was: &str, args: &[&str], stdin: &str, now: &str) {
    repo.write(PLACE, was);
    repo.given(args, stdin).fine();
    assert_eq!(repo.read(PLACE), now, "{args:?}");
    repo.run(&["check"]).fine();
}

#[test]
fn a_field_is_changed_where_it_is() {
    let repo = repo();
    let was = "---\n# Ours\n\"id\": T00001   # fixed\ntitle: 'It''s # 1'  # a comment\nkind: task\nstatus : todo\t# waiting\n\
               labels:\n  - a b#c\n  - 'x # y'\nowner: ana # who's \"it\"\ncustom: [1, 2]\n---\n\n# T00001: It's # 1\n\nText.\n";
    let was = was
        .replace("a b#c", "ab")
        .replace("'x # y'", "xy")
        .replace("custom: [1, 2]\n", "");
    let edit = |from: &str, to: &str| was.replace(from, to);
    becomes(
        &repo,
        &was,
        &["owner", "ben", "T1"],
        "",
        &edit("owner: ana #", "owner: ben #"),
    );
    becomes(
        &repo,
        &was,
        &["label", "add", "z", "T1"],
        "",
        &edit("labels:\n  - ab\n  - xy\n", "labels: [ab, xy, z]\n"),
    );
    becomes(
        &repo,
        &was,
        &["label", "remove", "ab,xy", "T1"],
        "",
        &edit("labels:\n  - ab\n  - xy\n", ""),
    );
    becomes(
        &repo,
        &was,
        &["due", "2099-01-02", "T1"],
        "",
        &edit("# who's \"it\"\n", "# who's \"it\"\ndue: 2099-01-02\n"),
    );
    becomes(
        &repo,
        &was,
        &["assign", "ben", "T1"],
        "",
        &edit("# who's \"it\"\n", "# who's \"it\"\nassignees: [ben]\n"),
    );
    // A hash within a quoted value is the value's, so it isn't kept as a comment.
    let retitled = edit("'It''s # 1'  # a", "Two  # a").replace("# T00001: It's # 1", "# T00001: Two");
    becomes(&repo, &was, &["title", "T1", "Two"], "", &retitled);
    let quoted = was
        .replace("'It''s # 1'", "\"It's \\\" # 1\"")
        .replace("It's # 1\n", "It's \" # 1\n");
    let retitled = quoted
        .replace("\"It's \\\" # 1\"", "\"a: b\"")
        .replace("It's \" # 1\n", "a: b\n");
    becomes(&repo, &quoted, &["title", "T1", "a: b"], "", &retitled);
}

#[test]
fn a_new_field_goes_where_new_puts_it() {
    let repo = repo();
    let file =
        |front: &str| format!("---\nid: T00001\ntitle: One\nkind: task\nstatus: todo\n{front}---\n\n# T00001: One\n");
    becomes(
        &repo,
        &file("due: 2099-01-01\n"),
        &["label", "add", "a", "T1"],
        "",
        &file("labels: [a]\ndue: 2099-01-01\n"),
    );
    becomes(
        &repo,
        &file("labels: [a]\n"),
        &["estimate", "2d", "T1"],
        "",
        &file("labels: [a]\nestimate: {total: 2d}\n"),
    );
    becomes(
        &repo,
        &file("estimate: {total: 2d}\n"),
        &["owner", "ana", "T1"],
        "",
        &file("owner: ana\nestimate: {total: 2d}\n"),
    );
}

#[test]
fn the_line_of_requirements_is_kept_in_step() {
    let repo = repo();
    let file = |requires: &str, body: &str| {
        let requires = if requires.is_empty() {
            String::new()
        } else {
            format!("requires:\n  - {}\n", requires.replace(", ", "\n  - "))
        };
        format!("---\nid: T00001\ntitle: One\nkind: task\nstatus: todo\n{requires}---\n\n# T00001: One\n{body}")
    };
    let link = |n: u32| format!("[T{n:05X}: Item T{n:05X}](T{n:05X}-x.md)");
    let two = format!("- Requires: {}", link(2));
    let add = |on| ["require", "T1", "--on", on];
    let (none, some) = (|body: &str| file("", body), |body: &str| file("T00002", body));
    // With no Links, some, an empty one, and one with other things in it.
    becomes(
        &repo,
        &none("\nText.\n\n\n"),
        &add("T2"),
        "",
        &some(&format!("\nText.\n\n## Links\n\n{two}\n")),
    );
    becomes(
        &repo,
        &none("\n## Links\n"),
        &add("T2"),
        "",
        &some(&format!("\n## Links\n\n{two}\n")),
    );
    becomes(
        &repo,
        &none("\n## Links\n\n- Design: x\n"),
        &add("T2"),
        "",
        &some(&format!("\n## Links\n\n{two}\n- Design: x\n")),
    );
    becomes(
        &repo,
        &none("\n## Links\n\n## More\n\nx\n"),
        &add("T2"),
        "",
        &some(&format!("\n## Links\n\n{two}\n\n## More\n\nx\n")),
    );
    // One in a block of code is only an example.
    let fenced = "\n```\n## Links\n\n- Requires: nothing\n```\n";
    becomes(
        &repo,
        &none(fenced),
        &add("T2"),
        "",
        &some(&format!("{fenced}\n## Links\n\n{two}\n")),
    );
    // It's wrapped before 120 letters, and goes back to one line.
    let wrapped = format!("{two}, {}, {},\n  {}", link(3), link(4), link(5));
    let rest = "\n- Design: x\n";
    becomes(
        &repo,
        &some(&format!("\n## Links\n\n{two}{rest}")),
        &add("T3,T4,T5"),
        "",
        &file(
            "T00002, T00003, T00004, T00005",
            &format!("\n## Links\n\n{wrapped}{rest}"),
        ),
    );
    let long = file(
        "T00002, T00003, T00004, T00005",
        &format!("\n## Links\n\n{wrapped}{rest}"),
    );
    becomes(
        &repo,
        &long,
        &["unrequire", "T1", "--on", "T3,T4,T5"],
        "",
        &some(&format!("\n## Links\n\n{two}{rest}")),
    );
    becomes(
        &repo,
        &some(&format!("\n## Links\n\n{two}{rest}")),
        &["unrequire", "T1", "--on", "T2"],
        "",
        &none("\n## Links\n\n- Design: x\n"),
    );
    becomes(
        &repo,
        &some(&format!("\n## Links\n\n{two}\n\n## More\n\nx\n")),
        &["unrequire", "T1", "--on", "T2"],
        "",
        &none("\n## Links\n\n## More\n\nx\n"),
    );
}

#[test]
fn requirements_that_fit_share_a_line() {
    let repo = repo();
    for (last, lines) in [("abcdefghijk", 1), ("abcdefghijkl", 2)] {
        for (n, title) in [(2, "abcdefghijkl"), (3, "abcdefghijkl"), (4, last)] {
            repo.item(
                &format!("T{n:05X}"),
                &format!("title: {title}\nkind: task\nstatus: todo"),
                "",
            );
        }
        repo.write(
            PLACE,
            "---\nid: T00001\ntitle: One\nkind: task\nstatus: todo\n---\n\n# T00001: One\n",
        );
        repo.run(&["require", "T1", "--on", "T2,T3,T4"]).fine();
        let text = repo.read(PLACE);
        let held: Vec<&str> = text.lines().skip_while(|l| !l.starts_with("- Requires")).collect();
        assert_eq!(held.len(), lines, "{held:?}");
        assert!(lines > 1 || held[0].len() == 120, "{held:?}");
    }
}

#[test]
fn a_section_is_written_and_the_rest_left() {
    let repo = repo();
    let file = |body: &str| format!("---\nid: T00001\ntitle: One\nkind: task\nstatus: todo\n---\n{body}");
    let was = file("\n# T00001: One\n\nText.\n\n## Scope\n- a\n\n## Notes  \n\n\nOne.\n\n\n## Links\n\n- x\n");
    let edit = |from: &str, to: &str| was.replace(from, to);
    becomes(
        &repo,
        &was,
        &["edit", "T1", "--section", "Scope"],
        "\n\n- b\n\n- c\n\n",
        &edit("Scope\n- a\n", "Scope\n\n- b\n\n- c\n"),
    );
    becomes(
        &repo,
        &was,
        &["edit", "T1", "--append", "Scope"],
        "- b\n",
        &edit("- a\n", "- a\n\n- b\n"),
    );
    becomes(
        &repo,
        &was,
        &["edit", "T1", "--append", "Notes"],
        "Two.",
        &edit("One.\n", "One.\n\nTwo.\n"),
    );
    becomes(
        &repo,
        &was,
        &["edit", "T1", "--section", "Done when", "--create"],
        "It is.",
        &edit("## Links", "## Done when\n\nIt is.\n\n## Links"),
    );
    becomes(
        &repo,
        &was,
        &["edit", "T1", "--append", "Risks", "--create"],
        "None.",
        &edit("## Links", "## Risks\n\nNone.\n\n## Links"),
    );
    let bare = file("\n# T00001: One\n\nText.\n\n\n");
    becomes(
        &repo,
        &bare,
        &["edit", "T1", "--section", "Notes", "--create"],
        "x",
        &file("\n# T00001: One\n\nText.\n\n## Notes\n\nx\n"),
    );
    // A heading in a block of code starts nothing.
    let fenced = file("\n# T00001: One\n\n## Notes\n\n~~~\n## Scope\n~~~\n\n## Scope\n\nx\n");
    becomes(
        &repo,
        &fenced,
        &["edit", "T1", "--section", "Scope"],
        "y",
        &fenced.replace("\nx\n", "\ny\n"),
    );
    becomes(
        &repo,
        &fenced,
        &["edit", "T1", "--append", "Notes"],
        "y",
        &fenced.replace("~~~\n\n## Scope\n\nx", "~~~\n\ny\n\n## Scope\n\nx"),
    );
    // A body with no heading, and one that has it wrong.
    becomes(
        &repo,
        &was,
        &["edit", "T1"],
        "Just this.\n",
        &file("\n# T00001: One\n\nJust this.\n"),
    );
    becomes(
        &repo,
        &was,
        &["edit", "T1"],
        "Before.\n\n# Uno\n\nAfter.\n",
        &file("\nBefore.\n\n# T00001: One\n\nAfter.\n"),
    );
}

#[test]
fn line_endings_stay_as_each_line_has_them() {
    let repo = repo();
    let file = "---\nid: T00001\ntitle: One\nkind: task\nstatus: todo\n---\n\n# T00001: One\n\n## Notes\n\nOne.\n";
    let windows = |text: &str| text.replace('\n', "\r\n");
    becomes(
        &repo,
        &windows(file),
        &["owner", "ana", "T1"],
        "",
        &windows(&file.replace("status: todo\n", "status: todo\nowner: ana\n")),
    );
    becomes(
        &repo,
        &windows(file),
        &["edit", "T1", "--append", "Notes"],
        "a\nb\n",
        &windows(
            &file
                .replace("One.\n", "One.\n\na\nb\n")
                .replace("# T00001: One.\n\na\nb\n", "# T00001: One\n"),
        ),
    );
    let mixed = file
        .replace("title: One\n", "title: One\r\n")
        .replace("Notes\n", "Notes\r\n");
    becomes(&repo, &mixed, &["status", "todo", "T1"], "", &mixed);
    becomes(
        &repo,
        &mixed,
        &["owner", "ana", "T1"],
        "",
        &mixed.replace("status: todo\n", "status: todo\nowner: ana\n"),
    );
}
