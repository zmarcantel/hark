//! How much an item matters: setting it, finding by it, and what it decides.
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

fn place(id: u32) -> String {
    format!(".plan/tasks/000/T0000{id}-x.md")
}

/// Items by number, each with what it has besides being a task to do.
fn plan(items: &[(u32, &str)]) -> Repo {
    let repo = Repo::new();
    for (id, more) in items {
        let kind = if more.contains("kind:") { "" } else { "kind: task\n" };
        let more = if more.is_empty() {
            String::new()
        } else {
            format!("\n{more}")
        };
        repo.item(
            &format!("T0000{id}"),
            &format!("title: I{id}\n{kind}status: todo{more}"),
            "",
        );
    }
    repo
}

/// The numbers of the items that a command lists, in its order.
fn listed(repo: &Repo, args: &[&str]) -> Vec<u32> {
    let said = repo.run(&[args, &["--fields", "id"]].concat()).fine().out;
    said.match_indices("\"T0000")
        .map(|(at, found)| said[at + found.len()..][..1].parse().unwrap())
        .collect()
}

#[test]
fn its_set_changed_and_taken_away() {
    let repo = plan(&[(1, "estimate: {total: 3d}"), (2, "")]);
    repo.run(&["impact", "xl", "T1", "T2"]).fine();
    // Before the estimate, and written one way however it's typed.
    assert!(
        repo.read(&place(1)).contains("impact: XL\nestimate:"),
        "{}",
        repo.read(&place(1))
    );
    repo.run(&["impact", "S", "--where", "id:T2"]).fine();
    assert!(repo.read(&place(2)).contains("impact: S\n"));
    assert!(repo.run(&["show", "T1"]).fine().out.contains("impact XL"));
    repo.run(&["impact", "none", "T1"]).fine();
    repo.run(&["impact", "--clear", "T2"]).fine();
    assert!(!repo.read(&place(1)).contains("impact") && !repo.read(&place(2)).contains("impact"));

    let said = repo.run(&["impact", "huge", "T1"]).refused();
    assert!(
        said.err.contains("impact 'huge' is not one of XS, S, M, L, XL"),
        "{said:?}"
    );
    repo.run(&["impact", "T1"]).refused();
    assert!(!repo.read(&place(1)).contains("impact"));
}

#[test]
fn a_file_has_one_of_five_written_one_way() {
    for (written, fine) in [
        ("XS", true),
        ("M", true),
        ("XL", true),
        ("xl", false),
        ("XXL", false),
        ("3", false),
        ("[L]", false),
    ] {
        let repo = plan(&[(1, &format!("impact: {written}"))]);
        let did = repo.run(&["check"]);
        assert_eq!(did.code == 0, fine, "{written}: {did:?}");
    }
    // None given is none.
    plan(&[(1, "impact:")]).run(&["check"]).fine();
}

#[test]
fn new_items_have_one() {
    let repo = Repo::new();
    repo.run(&["new", "One", "--impact", "l"]).fine();
    assert!(repo.read(".plan/tasks/000/T00001-one.md").contains("impact: L\n"));
    repo.run(&["new", "Two", "--impact", "big"]).refused();
    repo.write("some.json", r#"[{"title": "Two", "impact": "XS"}, {"title": "Three"}]"#);
    repo.run(&["new", "--from", "some.json"]).fine();
    assert!(repo.read(".plan/tasks/000/T00002-two.md").contains("impact: XS\n"));
    let said = repo.run(&["list", "--fields", "id,impact"]).fine().out;
    let all: serde_json::Value = serde_json::from_str(&said).unwrap();
    let text = all.to_string();
    assert!(
        text.contains(r#""impact":"L""#) && text.contains(r#""impact":null"#),
        "{text}"
    );
}

#[test]
fn its_searched_for() {
    let repo = plan(&[(1, "impact: XS"), (2, "impact: M"), (3, "impact: XL"), (4, "")]);
    for (query, want) in [
        ("impact:m", &[2][..]),
        ("impact:>=M", &[3, 2]),
        ("impact:<m", &[1]),
        ("impact:none", &[4]),
        ("impact:any", &[3, 2, 1]),
        ("-impact:xl", &[2, 4, 1]),
    ] {
        assert_eq!(listed(&repo, &["list", "--where", query]), want, "{query}");
    }
    let said = repo.run(&["list", "--where", "impact:big"]);
    assert_eq!(said.code, 2);
    assert!(
        said.err
            .contains("impact: 'big' is not one of XS, S, M, L, XL; or none, or any"),
        "{said:?}"
    );
}

#[test]
fn it_decides_only_where_nothing_waits() {
    // 5 matters most and waits for 4, which nobody rated; 2 and 3 are free.
    let repo = plan(&[(1, ""), (2, "impact: S"), (3, "impact: L"), (4, ""), (5, "impact: XL")]);
    repo.run(&["require", "--on", "T4", "T5"]).fine();
    let order = listed(&repo, &["list"]);
    // No impact counts as M: after L, and before S.
    assert_eq!(order, [3, 1, 4, 5, 2]);
}

#[test]
fn of_two_that_matter_the_same_the_smaller_is_first() {
    let repo = plan(&[
        (1, "impact: L"),
        (2, "impact: L\nestimate: {total: 5d}"),
        (3, "impact: L\nestimate: {total: 9d, remaining: 1d}"),
        (4, "impact: L\nestimate: {total: 1w}"),
        // Without an impact, how big one is says nothing of the order they were planned in.
        (5, "estimate: {total: 2d}"),
        (6, "estimate: {total: 1d}"),
    ]);
    assert_eq!(listed(&repo, &["list"]), [3, 2, 4, 1, 5, 6]);
    // What to start is another question than what order the plan is in.
    assert_eq!(listed(&repo, &["next"]), [3, 2, 4, 1, 6, 5]);
}

/// What `--help` says of an item with none is what's done, in the tree and in what's next.
#[test]
fn one_with_none_counts_as_m() {
    let repo = plan(&[
        (1, "impact: S"),
        (2, ""),
        (3, "impact: M\nestimate: {total: 1d}"),
        (4, "impact: L"),
    ]);
    assert_eq!(listed(&repo, &["list"]), [4, 3, 2, 1]);
    assert_eq!(listed(&repo, &["next"]), [4, 3, 2, 1]);
    let help = |command: &str| {
        let said = repo.run(&[command, "--help"]).fine().out;
        said.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let said = help("impact");
    assert!(
        said.contains("One with none counts as M, and comes after those that say M and have an estimate.")
            && !said.contains("come last"),
        "{said}"
    );
    assert!(help("next").contains("No impact counts as M."));
}

#[test]
fn next_is_by_impact_before_dates() {
    let repo = plan(&[
        (1, "due: 2099-01-01"),
        (2, "impact: M"),
        (3, "impact: M\ndue: 2099-02-01"),
        (4, "impact: XL"),
        (5, ""),
        // Its need is done, so it can start now, and it's not held back by where that was in the order.
        (6, "impact: XL\nestimate: {total: 1d}"),
        (7, ""),
    ]);
    repo.run(&["require", "--on", "T7", "T6"]).fine();
    repo.run(&["status", "done", "T7"]).fine();
    assert_eq!(listed(&repo, &["next"]), [6, 4, 1, 3, 2, 5]);
    let said = repo.run(&["standup"]).fine().out;
    let up_next = &said[said.find("Up next").unwrap()..];
    let at = |id: &str| up_next.find(id).unwrap();
    assert!(at("T00006") < at("T00004") && at("T00004") < at("T00002"), "{said}");
}

#[test]
fn a_milestones_isnt_its_childrens() {
    let repo = plan(&[
        (1, "kind: milestone\nimpact: XL"),
        (2, "parent: T00001"),
        (3, "impact: S"),
    ]);
    assert_eq!(listed(&repo, &["list"]), [1, 2, 3]);
    assert_eq!(listed(&repo, &["next"]), [2, 3]);
    assert_eq!(listed(&repo, &["list", "--where", "impact:XL"]), [1]);
}

#[test]
fn it_merges_like_the_other_fields() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.run(&["hooks", "install"]).fine();
    repo.commit("Start");
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.run(&["impact", "L", "T1"]).fine();
    repo.commit("Rate it");
    repo.git(&["checkout", "-q", "main"]);
    repo.run(&["estimate", "3d", "T1"]).fine();
    repo.commit("Size it");
    repo.git(&["merge", "-q", "--no-edit", "side"]);
    assert!(
        repo.read(&place(1)).contains("impact: L\nestimate: {total: 3d}\n"),
        "{}",
        repo.read(&place(1))
    );

    // Two that differ are for a person to settle.
    repo.git(&["checkout", "-q", "-b", "other"]);
    repo.run(&["impact", "XS", "T1"]).fine();
    repo.commit("Less");
    repo.git(&["checkout", "-q", "main"]);
    repo.run(&["impact", "XL", "T1"]).fine();
    repo.commit("More");
    let did = repo
        .command("git")
        .args(["merge", "-q", "--no-edit", "other"])
        .output()
        .unwrap();
    assert!(!did.status.success());
    let text = repo.read(&place(1));
    assert!(
        text.contains("impact: XL\n=======") && text.contains("impact: XS\n>>>>>>>"),
        "{text}"
    );
}

/// Numbers in the order `next` has them, and what it says of each.
fn turns(items: &[(u32, &str)], waits: &[(u32, &str)]) -> (Vec<u32>, String) {
    let repo = plan(items);
    for (id, on) in waits {
        repo.run(&["require", &format!("T{id}"), "--on", on]).fine();
    }
    (listed(&repo, &["next"]), repo.run(&["next"]).fine().out)
}

#[test]
fn what_an_item_unlocks_gives_it_weight() {
    // 5 matters most, and waits for 4, which waits for 3.
    let (order, said) = turns(
        &[
            (1, "impact: L"),
            (2, ""),
            (3, "impact: XS"),
            (4, "impact: S"),
            (5, "impact: XL"),
        ],
        &[(4, "T3"), (5, "T4")],
    );
    assert_eq!(order, [3, 1, 2]);
    assert!(said.contains("impact XS  unlocks T00005 (XL)"), "{said}");
    assert_eq!(said.matches("unlocks").count(), 1, "{said}");

    // A milestone's counts as any other's.
    let (order, said) = turns(
        &[(1, ""), (2, "impact: S"), (3, "impact: XL\nkind: milestone")],
        &[(3, "T2")],
    );
    assert_eq!((order, said.contains("unlocks T00003 (XL)")), (vec![2, 1], true));
}

/// Many small ones add up to only a little: never to the next size.
#[test]
fn no_pile_of_smaller_items_outweighs_a_bigger_one() {
    let repo = Repo::new();
    let small = |n: u32, more: &str| {
        repo.item(
            &format!("T{n:05X}"),
            &format!("title: S\nkind: task\nstatus: todo\nimpact: S{more}"),
            &if more.is_empty() {
                String::new()
            } else {
                "\n## Links\n\n- Requires: [T00001: S](T00001-x.md)\n".to_owned()
            },
        )
    };
    drop(small(1, ""));
    (3..90).for_each(|n| drop(small(n, "\nrequires: [T00001]")));
    repo.item("T00002", "title: M\nkind: task\nstatus: todo\nimpact: M", "");
    drop(small(100, ""));
    let said = repo.run(&["next"]).fine().out;
    let at = |id: &str| said.find(id).unwrap();
    assert!(at("T00002") < at("T00001") && at("T00001") < at("T00064"), "{said}");
}

#[test]
fn what_is_early_comes_after_what_isnt() {
    let (order, said) = turns(
        &[
            (1, "kind: milestone"),
            (2, "kind: milestone"),
            (3, "impact: XL\nparent: T00002"),
            (4, "impact: XS\nparent: T00001"),
        ],
        &[(2, "T1")],
    );
    assert_eq!(order, [4, 3]);
    assert!(said.contains("early: T00001 is first"), "{said}");
}

#[test]
fn pieces_of_something_begun_come_before_what_matters_more() {
    let repo = plan(&[(1, ""), (2, "parent: T00001\nimpact: XS"), (3, "impact: XL")]);
    assert_eq!(listed(&repo, &["next"]), [3, 2]);
    repo.run(&["status", "in-progress", "T1"]).fine();
    assert_eq!(listed(&repo, &["next"])[1..], [2, 3]);
}

/// Each step settles only what those before it leave tied.
#[test]
fn dates_and_size_settle_the_rest() {
    let (order, _) = turns(
        &[
            (1, "estimate: {total: 1d}"),
            (2, "due: 2099-01-01\nestimate: {total: 3d}"),
            (3, "due: 2099-01-01\nestimate: {total: 2d}"),
            (4, ""),
        ],
        &[],
    );
    assert_eq!(order, [3, 2, 1, 4]);
}
