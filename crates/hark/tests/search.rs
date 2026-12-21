//! `hark search`: what's found, and in what order.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::Repo;

fn plan() -> Repo {
    let repo = Repo::new();
    for (n, title, more, body) in [
        (1, "Retry failed uploads", "", "Back off between tries.\n"),
        (2, "Uploads", "labels: [retry]\n", "Nothing more.\n"),
        (
            3,
            "Show progress",
            "",
            "It retries when a chunk is lost, so the bar must not go back.\n",
        ),
        (4, "Write the changelog", "", "Say what changed.\n"),
        (
            5,
            "Reconcile ids after a rebase",
            "",
            "Two people can both make T00009.\n",
        ),
        (6, "日本語の検索を直す", "", "全文検索。\n"),
    ] {
        repo.item(
            &format!("T{n:05X}"),
            &format!("title: {title}\nkind: task\n{more}status: todo"),
            &format!("\n{body}"),
        );
    }
    repo.item(
        "T00007",
        "title: Retry failed uploads once\nkind: task\nstatus: done",
        "",
    );
    repo
}

/// The ids found, in order, and how many of them are nearly what was asked for.
fn found(repo: &Repo, args: &[&str]) -> (Vec<String>, usize) {
    let args = [&["search", "--format", "json"], args].concat();
    let data: serde_json::Value = serde_json::from_str(&repo.run(&args).fine().out).unwrap();
    let items = data["items"].as_array().unwrap();
    let ids = items
        .iter()
        .map(|i| i["id"].as_str().unwrap().trim_start_matches("T0000").to_owned())
        .collect();
    (ids, items.iter().filter(|i| i["near"] == true).count())
}

#[test]
fn the_likeliest_comes_first() {
    let repo = plan();
    for (words, ids, near) in [
        (&["retry"][..], &["1", "2", "7", "3"][..], 0), // a title, a label, a finished one's title, a body
        (&["retrying"], &["1", "2", "7", "3"], 0),
        (&["uploads"], &["2", "1", "7"], 0), // the whole title
        (&["upl"], &["1", "2", "7"], 0),
        (&["uploads", "retry"], &["1", "2", "7"], 0),
        (&["chunk lost"], &["3"], 0),
        (&["reconsile"], &["5"], 1),
        (&["rebsae", "ids"], &["5"], 1),
        (&["検索"], &["6"], 0),
        (&["retry", "changelog"], &[], 0),
        (&["zebra"], &[], 0),
    ] {
        let (is, nearly) = found(&repo, words);
        assert_eq!(
            (is.as_slice(), nearly),
            (ids.iter().map(|i| (*i).to_owned()).collect::<Vec<_>>().as_slice(), near),
            "{words:?}"
        );
    }
    assert_eq!(found(&repo, &["retry", "--open"]).0, ["1", "2", "3"]);
    assert_eq!(found(&repo, &["retry", "--where", "label:retry"]).0, ["2"]);
    assert_eq!(found(&repo, &["retry", "-n", "1"]).0, ["1"]);
}

#[test]
fn it_says_where_a_word_was() {
    let repo = plan();
    let said = repo.run(&["search", "retries"]).fine().out;
    assert!(
        said.contains("T00003  Show progress") && said.contains("    It retries when a chunk is lost"),
        "{said}"
    );
    assert!(!said.contains("Back off"), "its title says it already: {said}");
    let long = format!("\n{}needle{}\n", "some words ".repeat(40), " and more".repeat(40));
    repo.item("T00008", "title: Long\nkind: task\nstatus: todo", &long);
    let said = repo.run(&["search", "needle"]).fine().out;
    let line = said.lines().find(|l| l.contains("needle")).unwrap();
    assert!(
        line.starts_with("    …") && line.ends_with('…') && line.chars().count() <= 104,
        "{line}"
    );
}

/// What's nearly right is under a line that says so, below what's right, and only when there's little.
#[test]
fn what_is_nearly_right_never_comes_first() {
    let repo = plan();
    repo.item("T00008", "title: Retro\nkind: task\nstatus: todo", "");
    let said = repo.run(&["search", "retry"]).fine().out;
    let (sure, nearly) = said.split_once("Nearly that:").unwrap();
    assert!(sure.contains("T00003") && nearly.contains("T00008"), "{said}");
    for n in 0x10..0x20 {
        repo.item(&format!("T{n:05X}"), "title: Retry again\nkind: task\nstatus: todo", "");
    }
    assert!(!repo.run(&["search", "retry"]).fine().out.contains("T00008"));
}

#[test]
fn nothing_to_find_and_nothing_found() {
    let repo = plan();
    assert!(repo.run(&["search", "zebra"]).fine().out.contains("nothing like that"));
    repo.run(&["search", "!!"]).refused();
    assert_eq!(repo.run(&["search"]).code, 2);
}
