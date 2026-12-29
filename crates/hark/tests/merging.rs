//! Git merging items that two branches changed, with the clone's hooks in.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;

use std::fs;

use common::{Did, Repo};
use hark_core::change::three_way;
use hark_core::format::front::Field;
use hark_core::hooks::Marks;

const MARKS: Marks<'static> = Marks {
    size: 7,
    ours: "HEAD",
    theirs: "other",
};

fn file(front: &str, body: &str) -> String {
    format!("---\nid: T00001\ntitle: One\nkind: task\n{front}\n---\n\n# T00001: One\n\n{body}")
}

/// Merged, and whether it was clean.
fn merged(base: &str, ours: &str, theirs: &str) -> (String, bool) {
    let found = three_way::merge(base.as_bytes(), ours.as_bytes(), theirs.as_bytes(), &MARKS).expect("an item");
    (String::from_utf8(found.data).unwrap(), found.clean)
}

/// The one way round and the other: what's merged is the same but for the order of what's put together.
#[track_caller]
fn clean(base: &str, ours: &str, theirs: &str, want: &str) {
    assert_eq!(merged(base, ours, theirs), (want.to_owned(), true));
    let (other, fine) = merged(base, theirs, ours);
    let sorted = |text: &str| {
        let mut words: Vec<String> = text
            .split([' ', '\n', ',', '[', ']', '"'])
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect();
        words.sort();
        words
    };
    assert!(fine && sorted(&other) == sorted(want), "the other way round:\n{other}");
}

#[test]
fn each_field_is_merged_by_itself() {
    let base = "status: todo\nparent: T00009\nlabels: [a, b]\nassignees: [ana]";
    let body = "Text.\n";
    for (ours, theirs, want) in [
        // Neighbouring lines, which git takes for one change.
        (
            "status: todo\nparent: T00008\nlabels: [a, b]\nassignees: [ana]",
            "status: todo\nparent: T00009\nlabels: [a, b]\nassignees: [ana]\ndue: 2026-01-02",
            "status: todo\nparent: T00008\nlabels: [a, b]\nassignees: [ana]\ndue: 2026-01-02",
        ),
        (
            "status: in-progress\nparent: T00009\nlabels: [a, b]\nassignees: [ana]\nstarted: 2026-01-02",
            "status: todo\nlabels: [b, c]\nassignees: [ana, ben]",
            "status: in-progress\nlabels: [b, c]\nassignees: [ana, ben]\nstarted: 2026-01-02",
        ),
        // Lists are put together, and what either took out is out.
        (
            "status: todo\nparent: T00009\nlabels: [a, b, x]",
            "status: todo\nparent: T00009\nlabels: [b, z]\nassignees: [ana]",
            "status: todo\nparent: T00009\nlabels: [b, x, z]",
        ),
        // The same change twice, the one way and the other.
        (
            "status: done\nparent: T00009\nlabels: [a, b]\nassignees: [ana]\nstarted: 2026-01-03\nfinished: 2026-01-05",
            "status: \"done\"\nparent: T00009\nlabels: [a, b]\nassignees: [ana]\nstarted: 2026-01-02\nfinished: 2026-01-07",
            "status: done\nparent: T00009\nlabels: [a, b]\nassignees: [ana]\nstarted: 2026-01-02\nfinished: 2026-01-05",
        ),
    ] {
        clean(
            &file(base, body),
            &file(ours, body),
            &file(theirs, body),
            &file(want, body).replace("\"", ""),
        );
    }
    let estimate = |e: &str| file(&format!("status: todo\nestimate: {e}"), body);
    clean(
        &estimate("{total: 3d}"),
        &estimate("{total: 5d}"),
        &estimate("{total: 3d, remaining: 1d}"),
        &estimate("{total: 5d, remaining: 1d}"),
    );
}

/// Every field that an item can have, by the program's own list of them: changed on one side, taken out on one, changed
/// alike on both, and changed on each to something else.
#[test]
fn every_field_is_merged_by_itself() {
    // What it is, what each side has instead, and what comes of the two, if they can be put together.
    let sides = |field: &str| -> [&str; 4] {
        match field {
            "id" => ["T00001", "T00002", "T00003", ""],
            "title" => ["One", "Two", "Three", ""],
            "kind" => ["task", "milestone", "decision", ""],
            "status" => ["todo", "in-progress", "done", ""],
            "parent" | "duplicate" => ["T00004", "T00005", "T00006", ""],
            // Each on a line of its own, as hark writes them.
            "requires" => [
                "\n  - T00004",
                "\n  - T00004\n  - T00005",
                "\n  - T00006",
                "\n  - T00005\n  - T00006",
            ],
            "labels" | "teams" | "assignees" | "watchers" => ["[a, b]", "[a, b, c]", "[b, d]", "[b, c, d]"],
            "impact" => ["S", "M", "L", ""],
            "estimate" => ["{total: 1d}", "{total: 2d}", "{total: 3d}", ""],
            "due" => ["2026-01-05", "2026-01-06", "2026-01-07", ""],
            // The first of the two days.
            "started" | "finished" => ["2026-01-05", "2026-01-03", "2026-01-04", "2026-01-03"],
            "owner" => ["ana", "ben", "cy", ""],
            _ => panic!("say here how '{field}' is merged"),
        }
    };
    for field in Field::NAMES {
        let [was, one, other, both] = sides(field);
        let with = |value: Option<&str>| -> String {
            let mut front = vec![("id", "T00001"), ("title", "One"), ("kind", "task"), ("status", "todo")];
            front.retain(|(name, _)| name != field);
            front.extend(value.map(|v| (*field, v)));
            front.sort_by_key(|(name, _)| Field::rank(name));
            let front: Vec<String> = front
                .iter()
                .map(|(name, v)| format!("{name}: {v}\n").replace(": \n", ":\n"))
                .collect();
            let of = |name: &str| front.iter().find_map(|l| l.strip_prefix(name)).unwrap().trim();
            format!("---\n{}---\n\n# {}: {}\n", front.concat(), of("id: "), of("title: "))
        };
        let (base, mine, theirs) = (with(Some(was)), with(Some(one)), with(Some(other)));
        for side in [&mine, &theirs] {
            clean(&base, side, &base, side);
            clean(&base, side, side, side);
        }
        if !Field::REQUIRED.iter().any(|f| f.name() == *field) {
            let none = with(None);
            clean(&base, &none, &base, &none);
            clean(&base, &none, &none, &none);
            clean(&none, &mine, &none, &mine);
        }
        if !both.is_empty() {
            clean(&base, &mine, &theirs, &with(Some(both)));
            continue;
        }
        for (ours, theirs) in [(&mine, &theirs), (&theirs, &mine)] {
            let (found, fine) = merged(&base, ours, theirs);
            assert!(!fine, "{field}:\n{found}");
            let lines = |value: &str| format!("{field}: {value}\n");
            let of = |text: &str| if text == mine { lines(one) } else { lines(other) };
            let marked = format!("<<<<<<< HEAD\n{}=======\n{}>>>>>>> other\n", of(ours), of(theirs));
            assert!(found.contains(&marked), "{field}:\n{found}");
        }
    }
}

/// A list that's written over several lines ends where YAML has it end, whatever is between its entries.
#[test]
fn a_list_over_several_lines_is_merged_whole() {
    for note in ["# why", "  # why", "\n# why\n"] {
        for field in ["labels", "requires", "assignees", "watchers"] {
            let list = |status: &str, more: &str| {
                file(
                    &format!("status: {status}\n{field}:\n  - a\n{note}\n  - b{more}\ndue: 2026-01-02"),
                    "",
                )
            };
            clean(
                &list("todo", ""),
                &list("done", ""),
                &list("todo", "\n  - c"),
                &list("done", "\n  - c"),
            );
            // Both add to it.
            let both = list("todo", "\n  - c\n  - d");
            clean(
                &list("todo", ""),
                &list("todo", "\n  - c"),
                &list("todo", "\n  - d"),
                &both,
            );
        }
    }
    // One that's closed on a line of its own.
    let list = |status: &str, inside: &str| {
        file(
            &format!("status: {status}\nlabels: [\n  {inside}\n]\ndue: 2026-01-02"),
            "",
        )
    };
    clean(
        &list("todo", "a"),
        &list("done", "a"),
        &list("todo", "a, b"),
        &list("done", "a, b"),
    );
    let want = file("status: todo\nlabels: [a, b, c]\ndue: 2026-01-02", "");
    clean(&list("todo", "a"), &list("todo", "a, b"), &list("todo", "a, c"), &want);
}

/// A comment that someone wrote is there after a merge, or the field is left to settle.
#[test]
fn no_comment_is_lost_by_a_merge() {
    let list = |entries: &str| file(&format!("status: todo\nlabels:\n{entries}"), "");
    for (base, ours, theirs) in [
        ("  - a\n  - b", "  - a\n  - b  # ours", "  - a\n  - b\n  - c"),
        ("  - a\n  - b", "  - a\n  - b\n  - d", "  - a\n  - b\n  - c  # theirs"),
        ("  - a\n  - b", "  - a\n  - b  # ours", "  - a"),
        ("  - a\n  - b", "  - a\n# ours\n  - b", "  - a\n  - b\n  - c"),
        (
            "  - a  # both\n  - b",
            "  - a  # both\n  - b\n  - d",
            "  - a  # both\n  - b\n  - c",
        ),
    ] {
        for (ours, theirs) in [(ours, theirs), (theirs, ours)] {
            let Some(found) = three_way::merge(
                list(base).as_bytes(),
                list(ours).as_bytes(),
                list(theirs).as_bytes(),
                &MARKS,
            ) else {
                continue; // git merges its lines
            };
            let text = String::from_utf8(found.data).unwrap();
            for note in ["# ours", "# theirs", "# both"] {
                let had = ours.contains(note) || theirs.contains(note);
                assert!(!had || text.contains(note), "{note} is gone:\n{text}");
            }
        }
    }
}

#[test]
fn what_two_want_differently_is_left_to_settle() {
    let base = file("status: todo\nlabels: [a]", "Text.\n");
    let ours = file("status: done\nlabels: [a, x]\nfinished: 2026-01-02", "Text.\n");
    let theirs = file("status: dropped\nlabels: [a, z]", "Text.\n\nMore.\n");
    let (text, fine) = merged(&base, &ours, &theirs);
    let want = "<<<<<<< HEAD\nstatus: done\n=======\nstatus: dropped\n>>>>>>> other\nlabels: [a, x, z]\n\
                <<<<<<< HEAD\nfinished: 2026-01-02\n=======\n>>>>>>> other";
    assert_eq!((text.as_str(), fine), (file(want, "Text.\n\nMore.\n").as_str(), false));
    let other = merged(
        &file("status: todo\nparent: T00002", ""),
        &file("status: todo\nparent: T00003", ""),
        &file("status: todo", ""),
    );
    assert!(
        !other.1
            && other
                .0
                .contains("<<<<<<< HEAD\nparent: T00003\n=======\n>>>>>>> other\n"),
        "{}",
        other.0
    );
    let (text, fine) = merged(
        &file("status: todo\nestimate: {total: 3d}", ""),
        &file("status: todo\nestimate: {total: 4d}", ""),
        &file("status: todo\nestimate: {total: 5d}", ""),
    );
    assert!(!fine && text.contains("{total: 4d}\n=======\n"), "{text}");
}

#[test]
fn a_new_title_is_in_the_heading_too() {
    let base = file("status: todo", "Text.\n");
    let ours = base.replace("One", "Two");
    let theirs = base.replace("# T00001: One\n\nText.", "# T00001: One\n\nOther text.");
    clean(&base, &ours, &theirs, &theirs.replace("One", "Two"));
    let (text, fine) = merged(&base, &ours, &base.replace("One", "Three"));
    assert!(!fine && text.matches("<<<<<<<").count() == 2, "{text}");
}

/// Whichever title is kept, what's under the heading is as it was merged.
#[test]
fn two_titles_take_no_text_with_them() {
    let item = |title: &str, body: &str| {
        format!(
            "---\nid: T00001\ntitle: {title}\nkind: task\nstatus: todo\n---\n\n# T00001: {title}\n\n{body}\n## Links\n"
        )
    };
    let base = item("One", "Why: a customer asked.\n");
    let one = item("One, faster", "Why: a customer asked.\n\nMine too.\n");
    let other = item("One, for all", "Why: they see only the first.\n\nTheirs too.\n");
    for (ours, theirs, titles) in [
        (&one, &other, ["One, faster", "One, for all"]),
        (&other, &one, ["One, for all", "One, faster"]),
    ] {
        let (text, fine) = merged(&base, ours, theirs);
        assert!(!fine);
        let [mine, their] = titles;
        let marked = format!("<<<<<<< HEAD\n# T00001: {mine}\n=======\n# T00001: {their}\n>>>>>>> other\n");
        let (_, below) = text.split_once(&marked).unwrap_or_else(|| panic!("{text}"));
        assert!(!below.contains("<<<<<<<"), "{text}");
        for said in ["Why: they see only the first.", "Mine too.", "Theirs too."] {
            assert!(below.contains(said), "{said}:\n{text}");
        }
        assert!(!text.contains("a customer asked"), "{text}");
    }
}

#[test]
fn the_requires_item_follows_the_field() {
    let with = |ids: &[u32], more: &str| {
        let list = ids.iter().map(|n| format!("T{n:05X}")).collect::<Vec<_>>().join(", ");
        let links = ids
            .iter()
            .map(|n| format!("[T{n:05X}: [{n}] (x)](T{n:05X}-x.md)"))
            .collect::<Vec<_>>()
            .join(", ");
        let (list, links) = if ids.is_empty() {
            Default::default()
        } else {
            (
                format!("\nrequires:\n  - {}", list.replace(", ", "\n  - ")),
                format!("- Requires: {links}\n"),
            )
        };
        file(
            &format!("status: todo{list}"),
            &format!("{more}## Links\n\n{links}- [else](a.md)\n"),
        )
    };
    clean(
        &with(&[2, 3], ""),
        &with(&[2, 3, 4], ""),
        &with(&[3, 5], "Note.\n\n"),
        &with(&[3, 4, 5], "Note.\n\n"),
    );
    clean(&with(&[], ""), &with(&[2], ""), &with(&[3], ""), &with(&[2, 3], ""));
    clean(&with(&[2], ""), &with(&[], ""), &with(&[2, 3], ""), &with(&[3], ""));
    // A link's new words, from the side that has them.
    let reworded = with(&[2, 3], "").replace("[2] (x)", "New");
    clean(
        &with(&[2, 3], ""),
        &reworded,
        &with(&[2, 3, 4], ""),
        &with(&[2, 3, 4], "").replace("[2] (x)", "New"),
    );
}

#[test]
fn notes_in_one_place_are_both_kept() {
    let with = |notes: &str| {
        file(
            "status: todo",
            &format!("- [ ] a\n- [ ] b\n- [ ] c\n\n## Notes\n\n{notes}## Links\n"),
        )
    };
    clean(
        &with(""),
        &with("Mine.\n\n"),
        &with("Theirs.\n\n"),
        &with("Mine.\n\nTheirs.\n\n"),
    );
    clean(
        &with("Old.\n\n"),
        &with("Old.\n\nMine.\n\n"),
        &with("Old.\n\nTheirs.\nMore.\n\n"),
        &with("Old.\n\nMine.\n\nTheirs.\nMore.\n\n"),
    );
    clean(
        &with("- x\n"),
        &with("- x\n- y\n"),
        &with("- x\n- z\n"),
        &with("- x\n- y\n- z\n"),
    );
    // One that has the other's too, as after a cherry-pick.
    clean(
        &with(""),
        &with("Mine.\n\n"),
        &with("Mine.\n\nTheirs.\n\n"),
        &with("Mine.\n\nTheirs.\n\n"),
    );
    // Ticked by two people, next to each other.
    let ticked = |which: &[&str]| {
        which
            .iter()
            .fold(with(""), |t, w| t.replace(&format!("[ ] {w}"), &format!("[x] {w}")))
    };
    clean(
        &with(""),
        &ticked(&["a"]),
        &ticked(&["b", "c"]),
        &ticked(&["a", "b", "c"]),
    );
    // Both with nothing between them would be one paragraph.
    let close = |more: &str| file("status: todo", &format!("Old.\n{more}"));
    clean(
        &close("\n"),
        &close("\nMine."),
        &close("\nTheirs."),
        &close("\nMine.\n\nTheirs."),
    );
    // A section that both made.
    let section = |text: &str| file("status: todo", &format!("{text}## Links\n"));
    clean(
        &section(""),
        &section("## Log\n\nMine.\n\n"),
        &section("## Log\n\nTheirs.\n\n"),
        &section("## Log\n\nMine.\n\nTheirs.\n\n"),
    );
}

#[test]
fn what_can_only_be_said_once_is_never_put_together() {
    let with = |status: &str, outcome: &str| {
        file(
            &format!("status: {status}"),
            &format!("## Outcome\n\n{outcome}## Links\n"),
        )
        .replace("kind: task", "kind: decision")
    };
    let (text, fine) = merged(
        &with("todo", ""),
        &with("done", "Black.\n\n"),
        &with("done", "Blue.\n\n"),
    );
    assert_eq!(
        (text, fine),
        (
            with("done", "<<<<<<< HEAD\nBlack.\n=======\nBlue.\n>>>>>>> other\n\n"),
            false
        )
    );
    clean(
        &with("todo", ""),
        &with("done", "Black.\n\n"),
        &with("done", "Black.\n\n"),
        &with("done", "Black.\n\n"),
    );
    // One line that both changed.
    let text = |t: &str| file("status: todo", t);
    let (both, fine) = merged(&text("One.\nTwo.\n"), &text("One!\nTwo.\n"), &text("One?\nTwo.\n"));
    assert_eq!(
        (both, fine),
        (text("<<<<<<< HEAD\nOne!\n=======\nOne?\n>>>>>>> other\nTwo.\n"), false)
    );
    // Two lines of one sentence, each changed by one.
    assert!(!merged(&text("One\ntwo.\n"), &text("1\ntwo.\n"), &text("One\n2.\n")).1);
}

#[test]
fn how_a_file_is_written_stays() {
    let base = file("status: todo\nlabels: [a] # why\nparent: T00009", "Text.\n").replace('\n', "\r\n");
    let ours = base.replace("[a]", "[a, b]");
    let theirs = base.replace("[a]", "[a, c]").replace("Text.", "Other.");
    let (text, fine) = merged(&base, &ours, &theirs);
    assert_eq!(
        (text, fine),
        (base.replace("[a]", "[a, b, c]").replace("Text.", "Other."), true)
    );
    // Not an item, or with changes that no field explains: git's to merge.
    let item = file("status: todo", "");
    for (a, b, c) in [
        ("x", "y", "z"),
        (&item, "y", &item),
        (&item, &item.replace("todo", "[")[..], &item),
    ] {
        assert_eq!(three_way::merge(a.as_bytes(), b.as_bytes(), c.as_bytes(), &MARKS), None);
    }
    let comment = item.replace("kind:", "# new\nkind:");
    assert_eq!(
        three_way::merge(
            item.as_bytes(),
            item.replace("todo", "done").as_bytes(),
            comment.as_bytes(),
            &MARKS
        ),
        None
    );
}

/// What's at the edges of each rule.
#[test]
fn merges_at_the_edges() {
    let t = |body: &str| file("status: todo", body);
    let marked = |ours: &str, theirs: &str| format!("<<<<<<< HEAD\n{ours}\n=======\n{theirs}\n>>>>>>> other");
    // Made on both sides, from nothing.
    assert_eq!(merged("", &t("A.\n"), &t("A.\n")), (t("A.\n"), true));
    assert_eq!(
        merged("", &file("status: done", ""), &t("")),
        (file(&marked("status: done", "status: todo"), ""), false)
    );
    // A comment that one side added stays with whatever the other changed.
    let commented = t("").replace("kind:", "# why\nkind:");
    assert_eq!(
        merged(&t(""), &commented, &file("status: done", "")),
        (commented.replace("todo", "done"), true)
    );
    // Renumbered on one side and retitled on the other: the heading has both.
    let renumbered = t("Text.\n").replace("T00001", "T00002");
    clean(
        &t("Text.\n"),
        &renumbered,
        &t("Text.\n").replace("One", "Two"),
        &renumbered.replace("One", "Two"),
    );
    // When it started goes with how it ended only when that's in question; and conflicts never nest.
    let done = |parent: u8, started: u8| {
        file(
            &format!("status: done\nparent: T0000{parent}\nstarted: 2026-01-0{started}"),
            "",
        )
    };
    let (text, fine) = merged(&done(2, 5), &done(3, 3), &done(4, 4));
    assert_eq!(
        (text, fine),
        (
            file(
                &format!(
                    "status: done\n{}\nstarted: 2026-01-03",
                    marked("parent: T00003", "parent: T00004")
                ),
                ""
            ),
            false
        )
    );
    let both = |status: &str, parent: u8| file(&format!("status: {status}\nparent: T0000{parent}"), "");
    let want = format!(
        "{}\n{}",
        marked("status: done", "status: dropped"),
        marked("parent: T00003", "parent: T00004")
    );
    assert_eq!(
        merged(&both("todo", 2), &both("done", 3), &both("dropped", 4)),
        (file(&want, ""), false)
    );
    // Labels written as text aren't a list to put together.
    let labels = |l: &str| file(&format!("status: todo\nlabels: {l}"), "");
    assert_eq!(
        merged(&labels("[a]"), &labels("b"), &labels("[a, c]")),
        (
            file(&format!("status: todo\n{}", marked("labels: b", "labels: [a, c]")), ""),
            false
        )
    );
    // An estimate: the same total from both is one change; a key that isn't the estimate's is never dropped.
    let estimate = |e: &str| file(&format!("status: todo\nestimate: {e}"), "");
    clean(
        &estimate("{total: 3d}"),
        &estimate("{total: 5d}"),
        &estimate("{total: 5d, remaining: 2d}"),
        &estimate("{total: 5d, remaining: 2d}"),
    );
    assert!(
        !merged(
            &estimate("{total: 3d}"),
            &estimate("{total: 5d}"),
            &estimate("{total: 3d, why: x}")
        )
        .1
    );
    // Only items of a list that stay items are each a change of their own, and only beside each other.
    assert_eq!(
        merged(&t("a\nb\n"), &t("- x\nb\n"), &t("a\n- y\n")),
        (t(&format!("{}\n", marked("- x\nb", "a\n- y"))), false)
    );
    let ticked = merged(&t("- [ ] a\nText.\n"), &t("- [x] a\nText.\n"), &t("- [ ] a\nOther.\n"));
    assert_eq!(
        ticked,
        (t(&format!("{}\n", marked("- [x] a\nText.", "- [ ] a\nOther."))), false)
    );
    // What each side changed, touching in a chain, is one conflict; what they begin alike isn't in it.
    let chain = merged(&t("a\nb\nc\nd\ne\n"), &t("a\nB\nc\nD\ne\n"), &t("a\nb\nC\nd\ne\n"));
    assert_eq!(chain, (t(&format!("a\n{}\ne\n", marked("B\nc\nD", "b\nC\nd"))), false));
    assert_eq!(
        merged(&t("Old.\n"), &t("Same.\nMine.\n"), &t("Same.\nTheirs.\n")),
        (t(&format!("Same.\n{}\n", marked("Mine.", "Theirs."))), false)
    );
    // Two notes that begin alike are two notes; a paragraph and a list are kept apart.
    clean(
        &t("Old.\n"),
        &t("Old.\n\nSame.\nMine.\n"),
        &t("Old.\n\nSame.\nTheirs.\n"),
        &t("Old.\n\nSame.\nMine.\n\nSame.\nTheirs.\n"),
    );
    clean(
        &t("Old.\n"),
        &t("Old.\n\nMine.\n"),
        &t("Old.\n\n- z\n"),
        &t("Old.\n\nMine.\n\n- z\n"),
    );
    // Under an outcome, nothing is put after the answer, not even a section.
    let decision = |outcome: &str| {
        file("status: todo", &format!("## Outcome\n\n{outcome}## Links\n")).replace("kind: task", "kind: decision")
    };
    let (text, fine) = merged(&decision(""), &decision("Black.\n\n"), &decision("## Notes\n\nx\n\n"));
    assert_eq!(
        (text, fine),
        (decision(&format!("{}\n\n", marked("Black.", "## Notes\n\nx"))), false)
    );
    // Front matter that isn't a map isn't an item.
    assert_eq!(
        three_way::merge(
            t("").as_bytes(),
            t("").as_bytes(),
            b"---\n- x\n---\n\n# T00001: One\n",
            &MARKS
        ),
        None
    );
}

/// Whatever two people do to a body: if it's said to be clean, every line that either wrote is in it, and none
/// that either took out; and if it isn't, every line that either wrote is still there. Either way, the lines that
/// neither touched are there once each, in the order they were.
#[test]
fn nothing_written_is_ever_lost() {
    let mut seed = 7_u64;
    let mut pick = |below: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(seed >> 33).unwrap() % below
    };
    let (mut cleanly, mut marked) = (0, 0);
    for round in 0..3000 {
        let base: Vec<String> = (0..pick(9))
            .map(|n| ["", "- ", "## ", "", ""][pick(5)].to_owned() + &format!("base{n}"))
            .collect();
        let (mut sides, mut wrote, mut took) = (Vec::new(), Vec::new(), Vec::new());
        for who in ["mine", "other"] {
            let mut lines = base.clone();
            for n in 0..pick(3) + 1 {
                let at = pick(lines.len() + 1);
                let new = format!("{}{who}{n}", ["", "- ", "## "][pick(3)]);
                match pick(3) {
                    0 if at < lines.len() => drop(lines.remove(at)),
                    1 if at < lines.len() => lines[at] = new,
                    _ => lines.insert(at, new),
                }
            }
            wrote.extend(lines.iter().filter(|l| !base.contains(l)).cloned());
            took.extend(base.iter().filter(|l| !lines.contains(l)).cloned());
            sides.push(lines);
        }
        let text = |lines: &[String]| file("status: todo", &(lines.join("\n") + "\n"));
        let (found, clean) = merged(&text(&base), &text(&sides[0]), &text(&sides[1]));
        let has = |l: &String| found.lines().any(|f| f == l);
        assert!(wrote.iter().all(has), "{round}: {base:?} {sides:?}\n{found}");
        let untouched: Vec<&String> = base.iter().filter(|l| !took.contains(l)).collect();
        let left: Vec<&str> = found.lines().filter(|f| untouched.iter().any(|l| l == f)).collect();
        assert_eq!(left, untouched, "{round}: {base:?} {sides:?}\n{found}");
        assert!(!clean || !took.iter().any(has), "{round}: {base:?} {sides:?}\n{found}");
        assert_eq!(clean, !found.contains("<<<<<<< "), "{round}");
        if clean { cleanly += 1 } else { marked += 1 }
    }
    assert!(cleanly > 500 && marked > 500, "{cleanly} {marked}");
}

// -- by git ---------------------------------------------------------------------------------------

/// Two branches that each changed item 1 in this way.
fn two(ours: &[(&str, &str)], theirs: &[(&str, &str)]) -> Repo {
    let repo = Repo::with_git();
    repo.item(
        "T00001",
        "title: One\nkind: task\nstatus: todo\nlabels: [a]",
        "\n## Notes\n\n## Links\n",
    );
    repo.task("T00002");
    repo.commit("Plan");
    repo.run(&["hooks", "install"]).fine();
    let change = |how: &[(&str, &str)]| {
        let place = ".plan/tasks/000/T00001-x.md";
        let text = how.iter().fold(repo.read(place), |t, (a, b)| t.replace(a, b));
        repo.write(place, &text);
    };
    repo.git(&["switch", "-q", "-c", "other"]);
    change(theirs);
    repo.commit("Theirs");
    repo.git(&["switch", "-q", "main"]);
    change(ours);
    repo.commit("Ours");
    repo
}

const MINE: [(&str, &str); 2] = [("[a]", "[a, mine]"), ("## Notes\n", "## Notes\n\nMine.\n")];
const THEIRS: [(&str, &str); 2] = [("[a]", "[a, theirs]"), ("## Notes\n", "## Notes\n\nTheirs.\n")];

/// Two people who each make an item of one title before either has the other's make two items: with the hooks,
/// both are kept, with an id each, however the two meet. Without them, `check` says so.
#[test]
fn the_same_title_in_two_clones_is_two_items() {
    for how in ["merge", "rebase", "without hooks"] {
        let repo = Repo::with_git();
        // As long as it can be: of the usual two letters, one run in 200 had both draw the same.
        repo.write(".plan/config.yml", "id_prefix: T\nrandom_length: 8\n");
        repo.commit("Plan");
        if how != "without hooks" {
            repo.run(&["hooks", "install"]).fine();
        }
        // In one repository, `new` would see the other branch's item: so the other's is made in a clone.
        repo.git(&["clone", "-q", ".", "clone"]);
        let clone = |args: &[&str]| -> Did {
            let mut command = repo.hark(args);
            command.current_dir(repo.path("clone")).output().unwrap().into()
        };
        clone(&["new", "Fix crash", "--label", "theirs"]).fine();
        repo.git(&["-C", "clone", "add", "-A"]);
        repo.git(&["-C", "clone", "commit", "-qm", "Theirs"]);
        repo.write(".gitignore", "gitconfig\nclone\n");
        repo.run(&["new", "Fix crash", "--label", "mine"]).fine();
        repo.commit("Mine");
        repo.git(&["fetch", "-q", "clone", "main:refs/remotes/origin/main"]);
        let meet: &[&str] = match how {
            "rebase" => &["rebase", "-q", "origin/main"],
            _ => &["merge", "-q", "--no-edit", "origin/main"],
        };
        assert_eq!(tried(&repo, meet).code, 0, "{how}");
        let check = repo.run(&["check"]);
        if how == "without hooks" {
            assert!(check.refused().out.contains("duplicate id T00001"));
            continue;
        }
        assert!(check.fine().out.contains("2 tasks"), "{how}");
        for (id, label) in [("T00001", "theirs"), ("T00002", "mine")] {
            let shown = repo.run(&["show", id]).fine().out;
            assert!(shown.contains(label) && shown.contains("Fix crash"), "{how}: {shown}");
        }
        assert_eq!(repo.git(&["status", "--porcelain"]).out.trim(), "", "{how}");
    }
}

/// Where new files are given no random part, or happen on the same one, two items of one id and one title are
/// one file to git, so they're taken for one item: merged like any other, and what they disagree on is a conflict.
#[test]
fn one_item_made_on_two_branches_is_one_item() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.commit("Plan");
    repo.run(&["hooks", "install"]).fine();
    // As two clones that hadn't fetched each other would make them: `new` here would skip the other's id.
    let make = |label: &str, note: &str| {
        let front = format!("title: Write docs\nkind: task\nstatus: todo\nparent: T00001\nlabels: [{label}]");
        repo.item("T00002", &front, &format!("\n{note}\n"));
        repo.commit(note);
    };
    repo.git(&["switch", "-q", "-c", "other"]);
    make("api", "API reference only.");
    repo.git(&["switch", "-q", "main"]);
    make("cli", "Use mkdocs.");
    assert_eq!(tried(&repo, &["merge", "-q", "--no-edit", "other"]).code, 0);
    let text = repo.read(".plan/tasks/000/T00002-x.md");
    assert!(
        text.contains("labels: [cli, api]") && text.contains("Use mkdocs.") && text.contains("API reference only."),
        "{text}"
    );
    repo.run(&["check"]).fine();
}

fn tried(repo: &Repo, args: &[&str]) -> Did {
    repo.command("git").args(args).output().unwrap().into()
}

#[test]
fn git_merges_rebases_and_picks_by_field() {
    for (how, labels) in [
        (&["merge", "-q", "--no-edit", "other"][..], "labels: [a, mine, theirs]"),
        (&["rebase", "-q", "other"], "labels: [a, theirs, mine]"),
        (&["cherry-pick", "other"], "labels: [a, mine, theirs]"),
        (&["merge", "-q", "--squash", "other"], "labels: [a, mine, theirs]"),
    ] {
        let repo = two(&MINE, &THEIRS);
        repo.git(how);
        let text = repo.read(".plan/tasks/000/T00001-x.md");
        assert!(
            text.contains(labels) && text.contains("Mine.\n") && text.contains("Theirs.\n"),
            "{how:?}: {text}"
        );
        repo.run(&["check"]).fine();
    }
}

#[test]
fn git_is_told_when_something_is_left_to_settle() {
    let repo = two(
        &[("todo", "done"), ("[a]", "[a, mine]")],
        &[("todo", "dropped"), ("[a]", "[a, theirs]")],
    );
    let did = tried(&repo, &["merge", "other"]);
    assert!(did.code == 1 && did.out.contains("CONFLICT"), "{did:?}");
    let text = repo.read(".plan/tasks/000/T00001-x.md");
    assert!(
        text.contains(
            "<<<<<<< HEAD\nstatus: done\n=======\nstatus: dropped\n>>>>>>> other\nlabels: [a, mine, theirs]\n"
        ),
        "{text}"
    );
    assert!(
        repo.git(&["status", "--porcelain"])
            .out
            .contains("UU .plan/tasks/000/T00001-x.md")
    );
    // The rest of the plan can be read meanwhile, and this is settled as any other.
    assert!(
        repo.run(&["check"])
            .refused()
            .out
            .contains("has git conflict markers, from line 5")
    );
    repo.run(&["list"]);
}

/// One finishes an item, and the other has it wait for one that's open: each is fine alone.
#[test]
fn a_merge_that_breaks_the_plan_says_so_and_isnt_pushed() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.task("T00002");
    repo.commit("Plan");
    repo.run(&["hooks", "install"]).fine();
    let hub = tempfile::tempdir().unwrap();
    repo.git(&["init", "-q", "--bare", hub.path().to_str().unwrap()]);
    repo.git(&["remote", "add", "origin", hub.path().to_str().unwrap()]);
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    repo.git(&["switch", "-q", "-c", "other"]);
    repo.run(&["require", "T00001", "--on", "T00002"]).fine();
    repo.commit("Wait");
    repo.git(&["switch", "-q", "main"]);
    repo.run(&["status", "done", "T00001"]).fine();
    repo.commit("Finish");

    let merged = tried(&repo, &["merge", "--no-edit", "other"]);
    let said = format!("{}{}", merged.out, merged.err);
    assert!(
        said.contains("this merge breaks the plan") && said.contains("requires T00002"),
        "{said}"
    );
    for to in ["main", "main:elsewhere"] {
        let pushed = tried(&repo, &["push", "origin", to]);
        assert_ne!(pushed.code, 0, "{to}");
        assert!(
            pushed.err.contains("nothing was pushed") && pushed.err.contains("requires T00002"),
            "{}",
            pushed.err
        );
    }

    repo.run(&["unrequire", "T00001", "--on", "T00002"]).fine();
    repo.commit("Put it right");
    tried(&repo, &["push", "origin", "main"]).fine();
}

#[test]
fn a_rebase_that_breaks_the_plan_says_so() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.task("T00002");
    repo.commit("Plan");
    repo.run(&["hooks", "install"]).fine();
    repo.git(&["switch", "-q", "-c", "other"]);
    repo.run(&["require", "T00001", "--on", "T00002"]).fine();
    repo.commit("Wait");
    repo.git(&["switch", "-q", "main"]);
    repo.run(&["status", "done", "T00001"]).fine();
    repo.commit("Finish");
    let did = tried(&repo, &["rebase", "other"]).fine();
    let said = format!("{}{}", did.out, did.err);
    assert!(
        said.contains("this rebase breaks the plan") && said.contains("requires T00002"),
        "{said}"
    );

    // One that breaks nothing says nothing, though the plan was broken before it.
    repo.git(&["switch", "-q", "-c", "more"]);
    repo.write("a", "a");
    repo.commit("More");
    repo.git(&["switch", "-q", "main"]);
    repo.write("b", "b");
    repo.git(&["add", "b"]);
    repo.git(&["commit", "-q", "--no-verify", "-m", "Main"]);
    let did = tried(&repo, &["rebase", "more"]).fine();
    assert!(!did.err.contains("breaks the plan"), "{did:?}");
}

/// Never ours alone, said to be merged.
#[test]
fn without_the_program_git_merges_the_file_itself() {
    for gone in ["/gone/hark", "/usr/bin/false", "/bin/ls"] {
        let repo = two(&MINE, &THEIRS);
        let setting = repo.git(&["config", "merge.hark.driver"]).out;
        assert!(setting.contains(env!("CARGO_BIN_EXE_hark")), "{setting}");
        repo.git(&[
            "config",
            "merge.hark.driver",
            setting.trim_end().replace(env!("CARGO_BIN_EXE_hark"), gone).as_str(),
        ]);
        let did = repo
            .command("git")
            .args(["-c", "core.hooksPath=/dev/null", "merge", "other"])
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        let text = repo.read(".plan/tasks/000/T00001-x.md");
        assert!(!did.status.success(), "{gone}: {did:?}");
        assert!(
            text.contains("<<<<<<< HEAD\n") && text.contains("[a, mine]") && text.contains("[a, theirs]"),
            "{gone}: {text}"
        );
    }
}

#[test]
fn it_comes_and_goes_with_the_hooks() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.commit("Plan");
    let theirs = "*.lock merge=union\n";
    repo.write(".git/info/attributes", theirs);
    let before = repo.read(".git/config");
    for how in ["added to what was there", "updated"] {
        assert!(
            repo.run(&["hooks", "install"])
                .fine()
                .out
                .contains(&format!(".git/info/attributes: {how}"))
        );
    }
    let text = repo.read(".git/info/attributes");
    assert!(
        text.starts_with(theirs) && text.matches("merge=hark").count() == 4,
        "{text}"
    );
    let of = |place: &str| repo.git(&["check-attr", "merge", "--", place]).out;
    assert!(
        of(".plan/tasks/000/T00001-x.md").ends_with(": hark\n")
            && of(".plan/archive/00A/T00A01-x.md").ends_with(": hark\n")
    );
    assert!(of(".plan/people.yml").ends_with(": hark\n") && of(".plan/teams.yml").ends_with(": hark\n"));
    assert!(
        of(".plan/README.md").ends_with(": unspecified\n")
            && of("docs/.plan/tasks/000/a.md").ends_with(": unspecified\n")
    );
    repo.run(&["hooks", "uninstall"]).fine();
    assert_eq!(
        (repo.read(".git/info/attributes"), repo.read(".git/config")),
        (theirs.to_owned(), before)
    );
    fs::remove_file(repo.path(".git/info/attributes")).unwrap();
    assert!(
        repo.run(&["hooks", "install"])
            .fine()
            .out
            .contains(".git/info/attributes: created")
    );
    repo.run(&["hooks", "uninstall"]).fine();
    assert!(!repo.path(".git/info/attributes").exists());
}

/// A plan with an error in it that everyone has, and one more that's only here: what's pushed is held to the second.
fn with_an_old_error() -> Repo {
    let repo = Repo::with_git();
    let origin = repo.path("origin.git");
    repo.git(&["init", "-q", "--bare", &origin.to_string_lossy()]);
    repo.git(&["remote", "add", "origin", &origin.to_string_lossy()]);
    repo.write(".git/info/exclude", "origin.git\n");
    repo.task("T00001");
    repo.item("T00002", "title: Two\nkind: task\nstatus: nonsense", "");
    repo.commit("The plan, with an error");
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    repo.run(&["hooks", "install"]).fine();
    repo
}

/// A tag or a branch where the remote has the commit sends nothing that could be put right first.
#[test]
fn what_the_remote_has_can_be_tagged_whatever_its_plan() {
    let repo = with_an_old_error();
    repo.git(&["tag", "v1"]);
    repo.git(&["tag", "-a", "v2", "-m", "Two"]);
    tried(&repo, &["push", "origin", "v1"]).fine();
    tried(&repo, &["push", "origin", "v2"]).fine();
    tried(&repo, &["push", "origin", "main:release"]).fine();
    // A tag needn't be of a commit.
    repo.git(&["tag", "text", "HEAD:.plan/tasks/000/T00001-x.md"]);
    tried(&repo, &["push", "origin", "text"]).fine();
    // One that takes a new error along is still refused.
    repo.item("T00001", "title: One\nkind: task\nstatus: worse", "");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qnm", "Worse"]);
    repo.git(&["tag", "v3"]);
    let did = tried(&repo, &["push", "origin", "v3"]).refused();
    assert!(did.err.contains("worse") && !did.err.contains("nonsense"), "{did:?}");
}

/// Someone has pushed since the last fetch, and it's pushed over.
#[test]
fn a_push_over_what_wasnt_fetched_is_checked() {
    let repo = with_an_old_error();
    let origin = repo.path("origin.git").to_string_lossy().into_owned();
    let theirs = Repo::new();
    let elsewhere = theirs.path("theirs").to_string_lossy().into_owned();
    theirs.git(&["clone", "-q", &origin, &elsewhere]);
    let who = ["-C", &elsewhere, "-c", "user.name=B", "-c", "user.email=b@example.com"];
    let commit = ["commit", "-q", "--allow-empty", "-m", "Theirs"];
    theirs.git(&[who.as_slice(), &commit].concat());
    theirs.git(&["-C", &elsewhere, "push", "-q"]);
    // Only what was there is wrong: it goes. With another error, it doesn't.
    repo.write("a.txt", "1\n");
    repo.commit("Mine");
    tried(&repo, &["push", "-f", "origin", "main"]).fine();
    theirs.git(&["-C", &elsewhere, "push", "-qf"]);
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD~"]);
    repo.item("T00001", "title: One\nkind: task\nstatus: worse", "");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qnm", "Worse"]);
    let did = tried(&repo, &["push", "-f", "origin", "main"]).refused();
    assert!(did.err.contains("worse") && !did.err.contains("nonsense"), "{did:?}");
}
