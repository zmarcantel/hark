//! Merging `people.yml` and `teams.yml`, by person or team, and by field.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::Repo;
use hark_core::{change::entries, hooks::Marks, people, teams};

const MARKS: Marks<'static> = Marks {
    size: 7,
    ours: "HEAD",
    theirs: "other",
};

fn merged(base: &str, ours: &str, theirs: &str) -> (String, bool) {
    let found = entries::merge(base.as_bytes(), ours.as_bytes(), theirs.as_bytes(), &MARKS).unwrap();
    (String::from_utf8(found.data).unwrap(), found.clean)
}

#[track_caller]
fn clean(base: &str, ours: &str, theirs: &str, want: &str) {
    assert_eq!(merged(base, ours, theirs), (want.to_owned(), true));
}

const PEOPLE: &str = "# Who's who.\nana:\n  name: Ana\n  emails: [ana@x.com]\n\nben:\n  name: Ben\n";

#[test]
fn two_who_are_added_are_both_there() {
    let add = |who: &str| format!("{PEOPLE}{who}:\n  name: New\n");
    clean(
        PEOPLE,
        &add("cy"),
        &add("di"),
        &format!("{PEOPLE}cy:\n  name: New\ndi:\n  name: New\n"),
    );
    // Where both made the file, its heading is there once.
    let (one, two) = ("# Who's who.\nana:\n  name: Ana\n", "# Who's who.\nben:\n  name: Ben\n");
    clean("", one, two, "# Who's who.\nana:\n  name: Ana\nben:\n  name: Ben\n");
    // Each where it was put, among the others.
    let base = "ux:\nux.web:\nads:\n";
    clean(
        base,
        "ux:\nux.mobile:\nux.web:\nads:\n",
        "ux:\nux.web:\nux.web.ie6:\nads:\n",
        "ux:\nux.mobile:\nux.web:\nux.web.ie6:\nads:\n",
    );
}

#[test]
fn each_field_of_one_is_merged_by_itself() {
    clean(
        PEOPLE,
        &PEOPLE.replace("name: Ana", "name: Ana Silva"),
        &PEOPLE.replace("[ana@x.com]", "[ana@x.com, ana@y.com]\n  left: 2027-01-29"),
        "# Who's who.\nana:\n  name: Ana Silva\n  emails: [ana@x.com, ana@y.com]\n  left: 2027-01-29\n\nben:\n  name: Ben\n",
    );
    // Lists are put together, and what either took out is out.
    let ux = |all: &[&str]| {
        format!(
            "ux:\n  members:\n{}",
            all.iter().map(|m| format!("    - {m}\n")).collect::<String>()
        )
    };
    clean(
        &ux(&["ana", "ben"]),
        &ux(&["ana", "ben  # till May", "cy"]),
        &ux(&["ben", "di  # new"]),
        &ux(&["ben  # till May", "cy", "di  # new"]),
    );
    // Nobody left is no field: that's no clash with whoever was added.
    clean(&ux(&["ana"]), &ux(&["ana", "ben"]), "ux:\n", &ux(&["ben"]));
    clean(&ux(&["ana"]), "ux:\n", &ux(&["ana", "ben"]), &ux(&["ben"]));
    let emails = |all: &str| format!("ana:\n  emails: [{all}]\n");
    clean(
        &emails("a@x"),
        &emails("a@x, b@x"),
        &emails("a@x, c@x"),
        &emails("a@x, b@x, c@x"),
    );
    // One that's on its own lines has each under it merged, however deep it's written.
    let away = |all: &str| format!("ana:\n  name: Ana\n  away:\n{all}");
    clean(
        "ana:\n  name: Ana\n",
        &away("    - 2027-03-01..2027-03-12\n"),
        &away("    - 2027-05-14  # a wedding\n"),
        &away("    - 2027-03-01..2027-03-12\n    - 2027-05-14  # a wedding\n"),
    );
    let work = |more: &str| format!("ana:\n  work:\n    days: [mon, tue]\n{more}");
    clean(
        &work(""),
        &work("    hours_per_day: 6\n"),
        "ana:\n    work:\n        days: [mon, wed]\n",
        "ana:\n  work:\n    days: [mon, wed]\n    hours_per_day: 6\n",
    );
    let username = |all: &str| format!("ana:\n  username: {{{all}}}\n");
    clean(
        &username("github: ana"),
        &username("github: ana, slack: ana.r"),
        &username("github: anas"),
        &username("github: anas, slack: ana.r"),
    );
}

#[test]
fn one_thing_that_two_want_differently_is_left_to_settle() {
    let name = |to: &str| PEOPLE.replace("name: Ana", &format!("name: {to}"));
    let theirs = format!("{}cy:\n", name("Anna"));
    let (text, is_clean) = merged(PEOPLE, &name("Ana S"), &theirs);
    assert!(!is_clean);
    assert_eq!(
        text,
        "# Who's who.\nana:\n<<<<<<< HEAD\n  name: Ana S\n=======\n  name: Anna\n>>>>>>> other\n  emails: [ana@x.com]\n\nben:\n  name: Ben\ncy:\n"
    );
    // One is taken out, and changed by the other; what nobody changed goes.
    let without = "# Who's who.\nben:\n  name: Ben\n";
    let (text, is_clean) = merged(PEOPLE, &name("Ana S"), without);
    assert!(
        !is_clean && text.contains("<<<<<<< HEAD\nana:\n  name: Ana S\n") && text.contains("=======\n>>>>>>> other\n"),
        "{text}"
    );
    let (text, is_clean) = merged(PEOPLE, without, &PEOPLE.replace("name: Ben", "name: Benny"));
    assert!(
        is_clean && !text.contains("ana") && text.contains("Benny") && text.contains("# Who's who."),
        "{text}"
    );
}

#[test]
fn what_isnt_entries_is_for_git() {
    let merge = |base: &str, ours: &str, theirs: &str| {
        entries::merge(base.as_bytes(), ours.as_bytes(), theirs.as_bytes(), &MARKS).is_none()
    };
    for odd in [
        "---\nid: T00001\n---\n",
        "- ana\n",
        "ana: [\n",
        "ana:\r\n  name: A\r\n",
        "ana:\nana:\n",
        "ana: 1\n",
        "text",
    ] {
        assert!(
            merge(PEOPLE, odd, PEOPLE) && merge(PEOPLE, PEOPLE, odd) && merge(odd, PEOPLE, PEOPLE),
            "{odd:?}"
        );
    }
}

/// Whatever two people do to teams, what each did is there, or it's left to settle.
#[test]
fn what_either_did_is_there() {
    type All = BTreeMap<String, [BTreeSet<String>; 2]>;
    let mut seed = 11_u32;
    let mut random = |below: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) % below
    };
    let names = ["ux", "ux.web", "ads", "ops", "dev"];
    let who = ["ana", "ben", "cy", "di"];
    let write = |all: &All, seed: u32| -> String {
        let one = |(n, (name, lists)): (u32, (&String, &[BTreeSet<String>; 2]))| {
            let comment = if (seed + n).is_multiple_of(3) {
                format!("# About {name}.\n")
            } else {
                String::new()
            };
            let field = |(field, has): (&str, &BTreeSet<String>)| {
                let lines: String = has.iter().map(|h| format!("    - {h}\n")).collect();
                if has.is_empty() {
                    String::new()
                } else {
                    format!("  {field}:\n{lines}")
                }
            };
            let fields: String = ["leads", "members"].into_iter().zip(lists).map(field).collect();
            format!("{comment}{name}:\n{fields}")
        };
        (0..).zip(all).map(one).collect()
    };
    let read = |text: &str| -> All {
        let (all, problems) = teams::parse(text);
        assert!(problems.is_empty(), "{problems:?}\n{text}");
        let set = |all: &[hark_core::format::item::Handle]| all.iter().map(ToString::to_string).collect();
        all.iter()
            .map(|t| (t.name.clone(), [set(&t.leads), set(&t.members)]))
            .collect()
    };
    let (mut cleanly, mut marked) = (0, 0);
    for round in 0..3000 {
        let mut base = All::new();
        for name in names {
            if random(4) > 0 {
                let mut some = || who.iter().filter(|_| random(3) == 0).map(ToString::to_string).collect();
                base.insert(name.to_owned(), [some(), some()]);
            }
        }
        let mut change = || {
            let mut all = base.clone();
            for _ in 0..=random(3) {
                let name = names[random(5) as usize].to_owned();
                if random(5) == 0 {
                    all.remove(&name);
                    continue;
                }
                let list = &mut all.entry(name).or_default()[random(2) as usize];
                let one = who[random(4) as usize].to_owned();
                if !list.remove(&one) {
                    list.insert(one);
                }
            }
            all
        };
        let (ours, theirs) = (change(), change());
        let [b, o, t] = [&base, &ours, &theirs].map(|all| write(all, round));
        let (text, is_clean) = merged(&b, &o, &t);
        let clash = |name: &String| {
            let sides = [ours.get(name), theirs.get(name)];
            sides.contains(&None) && base.get(name).is_some_and(|b| sides.iter().flatten().any(|s| *s != b))
        };
        let all: BTreeSet<&String> = base.keys().chain(ours.keys()).chain(theirs.keys()).collect();
        assert_eq!(is_clean, !all.iter().any(|n| clash(n)), "{b}--\n{o}--\n{t}--\n{text}");
        if !is_clean {
            marked += 1;
            assert!(text.contains("<<<<<<< HEAD\n") && text.contains(">>>>>>> other\n"));
            continue;
        }
        cleanly += 1;
        let empty = Default::default();
        let want = all.into_iter().filter(|n| {
            // It's gone if either took it out, and there if either made it.
            if base.contains_key(*n) {
                ours.contains_key(*n) && theirs.contains_key(*n)
            } else {
                true
            }
        });
        let want: All = want
            .map(|name| {
                let [was, mine, other] = [&base, &ours, &theirs].map(|all| all.get(name).unwrap_or(&empty));
                let list = |n: usize| {
                    let every = was[n].iter().chain(&mine[n]).chain(&other[n]);
                    let is_in = |h: &&String| {
                        if was[n].contains(*h) {
                            mine[n].contains(*h) && other[n].contains(*h)
                        } else {
                            true
                        }
                    };
                    every.filter(is_in).cloned().collect()
                };
                (name.clone(), [list(0), list(1)])
            })
            .collect();
        assert_eq!(read(&text), want, "{b}--\n{o}--\n{t}--\n{text}");
    }
    assert!(cleanly > 500 && marked > 200, "{cleanly} {marked}");
}

#[test]
fn git_merges_them_so_with_the_hooks() {
    for how in [&["merge", "-q", "--no-edit", "other"][..], &["rebase", "-q", "other"]] {
        let repo = Repo::with_git();
        repo.write(".plan/people.yml", PEOPLE);
        repo.write(".plan/teams.yml", "ux:\n  members:\n    - ana\n");
        repo.task("T00001");
        repo.commit("Plan");
        repo.run(&["hooks", "install"]).fine();
        repo.git(&["switch", "-q", "-c", "other"]);
        repo.run(&["people", "add", "cy", "--name", "Cy"]).fine();
        repo.run(&["teams", "edit", "ux", "--add-member", "cy"]).fine();
        repo.commit("Theirs");
        repo.git(&["switch", "-q", "main"]);
        repo.run(&["people", "add", "di", "--name", "Di"]).fine();
        repo.run(&["people", "edit", "ana", "--name", "Ana Silva"]).fine();
        repo.run(&["teams", "edit", "ux", "--add-member", "ben", "--add-lead", "di"])
            .fine();
        repo.run(&["teams", "add", "ads"]).fine();
        repo.commit("Ours");
        repo.git(how);
        let (people, problems) = people::parse(&repo.read(".plan/people.yml"));
        assert!(problems.is_empty());
        let mut handles: Vec<&str> = people.iter().map(|p| p.handle.as_str()).collect();
        handles.sort_unstable();
        assert_eq!(handles, ["ana", "ben", "cy", "di"], "{how:?}");
        assert_eq!(people.get("ana").unwrap().name, "Ana Silva");
        let (teams, _) = teams::parse(&repo.read(".plan/teams.yml"));
        let ux = teams.get("ux").unwrap();
        assert!(ux.has("ana") && ux.has("ben") && ux.has("cy") && ux.has("di") && teams.get("ads").is_some());
        repo.run(&["check"]).fine();
    }
}
