//! Answers that were wrong once, with nothing to say so.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::Repo;

/// YAML takes these as the field they name, so an edit has to find them.
#[test]
fn a_field_is_found_however_its_written() {
    for line in [
        "\"status\": todo",
        "'status': todo",
        "status : todo",
        "\"status\" : todo",
    ] {
        let repo = Repo::new();
        let place = repo.item("T00001", &format!("title: One\nkind: task\n{line}"), "");
        repo.run(&["status", "done", "T00001"]).fine();
        let text = repo.read(&place);
        assert_eq!(text.matches("status").count(), 1, "{line}: {text}");
        assert!(repo.run(&["show", "T00001"]).fine().out.contains("done"), "{line}");
    }
}

#[test]
fn a_field_given_twice_is_an_error() {
    let repo = Repo::new();
    repo.item("T00001", "title: One\nkind: task\nstatus: todo\nstatus: done", "");
    let said = repo.run(&["check"]).refused();
    assert!(
        format!("{}{}", said.out, said.err).contains("status is given twice"),
        "{said:?}"
    );
}

/// What one stands for is elsewhere, so an edit can't be sure of it, and a few can stand for gigabytes.
#[test]
fn references_in_yaml_are_refused() {
    for field in ["labels: &a [x]", "labels: *a"] {
        let repo = Repo::new();
        let place = repo.item("T00001", &format!("title: One\nkind: task\nstatus: todo\n{field}"), "");
        let said = repo.run(&["check"]).refused();
        let said = format!("{}{}", said.out, said.err);
        assert!(
            said.contains("line 6") && said.contains(place.rsplit('/').next().unwrap()),
            "{said}"
        );
    }
}

#[test]
fn every_form_of_link_follows_a_renumbered_item() {
    let repo = Repo::new();
    repo.item("T00005", "title: Five\nkind: task\nstatus: todo", "");
    let name = repo
        .files()
        .iter()
        .find_map(|(p, _)| p.file_name()?.to_str()?.strip_prefix("T00005").map(str::to_owned))
        .unwrap();
    let links = format!(
        "\n[a](<T00005{name}>) and [b][1] and [c](T00005{name} \"Five\")\n\n[1]: T00005{name}\n[2]: <T00005{name}> 'Five'\n"
    );
    let place = repo.item("T00001", "title: One\nkind: task\nstatus: todo", &links);
    repo.run(&["renumber", "T00005", "--to", "T00009"]).fine();
    let text = repo.read(&place);
    assert!(
        !text.contains("T00005") && text.matches(&format!("T00009{name}")).count() == 4,
        "{text}"
    );
    assert!(text.contains(&format!("](<T00009{name}>)")), "{text}");
    repo.run(&["check"]).fine();
    for dead in ["[a](<T00077-x.md>)", "[1]: T00077-x.md"] {
        repo.item("T00002", "title: Two\nkind: task\nstatus: todo", &format!("\n{dead}\n"));
        let said = repo.run(&["check"]).refused();
        assert!(
            format!("{}{}", said.out, said.err).contains("T00077"),
            "{dead}: {said:?}"
        );
    }
}

/// Over several lines, all of them are renamed.
#[test]
fn a_list_over_several_lines_is_renumbered() {
    let repo = Repo::new();
    repo.task("T00005");
    repo.task("T00006");
    let place = repo.item(
        "T00001",
        "title: One\nkind: task\nstatus: todo\nrequires: [T00005,\n  T00006]",
        "",
    );
    repo.run(&["renumber", "T00005", "--to", "T00009"]).fine();
    assert!(
        repo.read(&place).contains("requires:\n  - T00009\n  - T00006\n"),
        "{}",
        repo.read(&place)
    );
}

#[test]
fn what_was_made_and_finished_since_is_finished() {
    let repo = Repo::with_git();
    repo.item(
        "T00001",
        "title: One\nkind: task\nstatus: todo\nestimate: {total: 3d}",
        "",
    );
    repo.commit("Start");
    repo.git(&["tag", "v1"]);
    repo.item("T00002", "title: Shipped\nkind: milestone\nstatus: done", "");
    repo.item("T00003", "title: Planned\nkind: task\nstatus: todo", "");
    repo.item("T00001", "title: One\nkind: task\nstatus: todo", "");
    repo.commit("Work");
    let said = repo.run(&["since", "v1", "--format", "json"]).fine().out;
    let data: serde_json::Value = serde_json::from_str(&said).unwrap();
    let how = |id: &str| {
        let all = data["items"]
            .as_array()
            .or_else(|| data["changes"].as_array())
            .unwrap_or_else(|| panic!("{said}"));
        all.iter()
            .find(|i| i["id"] == id)
            .unwrap_or_else(|| panic!("no {id} in {said}"))["change"]
            .clone()
    };
    assert_eq!(how("T00002"), "finished");
    assert_eq!(how("T00003"), "added");
    assert_eq!(how("T00001"), "re-estimated"); // its estimate was taken away
}

/// A script that takes every id in the answer changed the parents of what it asked for too.
#[test]
fn json_holds_only_what_matches() {
    let repo = Repo::new();
    repo.item("T00001", "title: One\nkind: milestone\nstatus: todo", "");
    repo.item("T00002", "title: Two\nkind: task\nstatus: todo\nparent: T00001", "");
    repo.item(
        "T00003",
        "title: Three\nkind: task\nstatus: todo\nparent: T00002\nlabels: [io]",
        "",
    );
    let ids = |args: &[&str]| {
        let said = repo.run(args).fine().out;
        said.lines()
            .filter_map(|l| l.trim().strip_prefix("\"id\": \""))
            .map(|id| id.chars().take(6).collect::<String>())
            .collect::<Vec<_>>()
    };
    for only in [["--where", "label:io"], ["--label", "io"]] {
        assert_eq!(ids(&[&["list", "--format", "json"], &only[..]].concat()), ["T00003"]);
        assert_eq!(
            ids(&[&["list", "--format", "json", "--parents"], &only[..]].concat()),
            ["T00001", "T00002", "T00003"]
        );
        assert!(repo.run(&[&["list"], &only[..]].concat()).fine().out.contains("One"));
    }
}
