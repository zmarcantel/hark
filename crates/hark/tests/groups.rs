//! Groups of labels: an item has at most one from each, and one from each that's required, if it's an open task.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::Repo;

const GROUPS: &str = "label_groups:\n  type: {labels: [bug, feature, chore], required: true}\n  area: [cli, tui]\n";

/// Three items: one with a type, one without, and one finished without.
fn plan() -> Repo {
    let repo = Repo::new();
    repo.write(".plan/config.yml", &format!("random_length: 0\n{GROUPS}"));
    repo.item("T00001", "title: One\nkind: task\nstatus: todo\nlabels: [bug, cli]", "");
    repo.item("T00002", "title: Two\nkind: task\nstatus: todo", "");
    repo.item("T00003", "title: Three\nkind: task\nstatus: done", "");
    repo
}

#[test]
fn a_group_is_checked_as_its_written() {
    let repo = Repo::new();
    for (groups, said) in [
        ("{label: [a, b]}", "'label' is a field of a query already"),
        ("{Type: [a]}", "a group's name is lower-case letters"),
        ("{type: [a, b], area: [b]}", "b is in two groups: type and area"),
        ("{type: [a, a]}", "a is twice"),
        ("{type: []}", "type: has no labels"),
        ("{type: [Bug]}", "type: label 'Bug'"),
        (
            "{type: {labels: [a], required: maybe}}",
            "required: must be true or false",
        ),
        ("{type: {labels: [a], needed: true}}", "'needed' isn't part of a group"),
        ("[a, b]", "must map each group's name to its labels"),
    ] {
        repo.write(".plan/config.yml", &format!("label_groups: {groups}\n"));
        let did = repo.run(&["check"]);
        assert!(did.out.contains(said) || did.err.contains(said), "{groups}: {did:?}");
    }
}

#[test]
fn two_from_a_group_is_an_error_and_none_from_a_required_one_a_warning() {
    let repo = plan();
    let did = repo.run(&["check"]).fine();
    assert!(
        did.out
            .contains("T00002-x.md: has no label from type: one of bug, feature, chore"),
        "{did:?}"
    );
    assert!(
        !did.out.contains("T00003"),
        "what's finished isn't asked for one: {did:?}"
    );
    assert!(!did.out.contains("from area"), "area isn't required: {did:?}");

    // Nor is what isn't work: a version is neither a bug nor a feature. It may have one all the same.
    repo.item("T00005", "title: Five\nkind: milestone\nstatus: todo", "");
    repo.item("T00006", "title: Six\nkind: decision\nstatus: todo", "");
    let did = repo.run(&["check"]);
    assert!(did.out.matches("has no label from type").count() == 1, "{did:?}");
    repo.run(&["label", "add", "chore", "T5"]).fine();

    repo.item(
        "T00004",
        "title: Four\nkind: task\nstatus: todo\nlabels: [bug, chore]",
        "",
    );
    let did = repo.run(&["check"]).refused();
    assert!(
        did.out
            .contains("T00004-x.md: has bug, chore, and at most one of type is meant"),
        "{did:?}"
    );
}

#[test]
fn another_label_from_a_group_takes_the_place_of_one_only_when_asked() {
    let repo = plan();
    let before = repo.read(".plan/tasks/000/T00001-x.md");
    let did = repo.run(&["label", "add", "feature", "T00001"]).refused();
    assert!(
        did.err
            .contains("T00001 has bug, from type: label swap puts feature in its place"),
        "{did:?}"
    );
    assert_eq!(repo.read(".plan/tasks/000/T00001-x.md"), before);

    let did = repo.run(&["label", "swap", "feature", "T00001"]).fine();
    assert!(did.out.contains("(bug → feature)"), "{did:?}");
    assert!(
        repo.read(".plan/tasks/000/T00001-x.md")
            .contains("labels: [cli, feature]")
    );

    // Two from one group at once is never meant, swap or not; nor is it taken out of a group it's not in.
    let did = repo.run(&["label", "swap", "bug,chore", "T00002"]).refused();
    assert!(did.err.contains("bug and chore are both from type"), "{did:?}");
    repo.run(&["label", "add", "chore,tui", "T00002"]).fine();
    assert!(
        repo.read(".plan/tasks/000/T00002-x.md")
            .contains("labels: [chore, tui]")
    );

    // Swap adds where there's nothing to put it in place of, and says the verbs it takes.
    let did = repo.run(&["label", "swap", "tui", "T00003"]).fine();
    assert!(did.out.contains("tui took no label's place"), "{did:?}");
    let did = repo.run(&["label", "swap", "loose", "T00003"]).fine();
    assert!(
        did.out.contains("loose took no label's place: it's in no group"),
        "{did:?}"
    );
    repo.run(&["label", "remove", "loose", "T00003"]).fine();
    assert!(repo.read(".plan/tasks/000/T00003-x.md").contains("labels: [tui]"));
    let did = repo.run(&["label", "put", "tui", "T00003"]).refused();
    assert!(did.err.contains("say add, remove, or swap first"), "{did:?}");

    // Nor is an item made with two.
    let did = repo.run(&["new", "Both", "--label", "bug,feature"]).refused();
    assert!(did.err.contains("bug and feature are both from type"), "{did:?}");
    repo.run(&["new", "One", "--label", "bug,tui"]).fine();

    // What it's in place of, and what it's added beside, by a query.
    repo.run(&["label", "swap", "bug", "--where", "type:any"]).fine();
    for id in ["T00001", "T00002"] {
        let text = repo.read(&format!(".plan/tasks/000/{id}-x.md"));
        assert!(
            text.contains("bug") && !text.contains("feature") && !text.contains("chore"),
            "{text}"
        );
    }
}

#[test]
fn a_query_asks_for_a_label_from_a_group_or_none() {
    let repo = plan();
    let found = |query: &str| {
        let out = repo
            .run(&["list", "--where", query, "--all", "--format", "json", "--fields", "id"])
            .fine()
            .out;
        let json: serde_json::Value = serde_json::from_str(&out).unwrap();
        let ids: Vec<&str> = json["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap())
            .collect();
        ids.join(" ")
    };
    assert_eq!(found("type:bug"), "T00001");
    assert_eq!(found("TYPE:Bug"), "T00001");
    assert_eq!(found("type:none"), "T00002 T00003");
    assert_eq!(found("type:any"), "T00001");
    assert_eq!(found("-area:none"), "T00001");
    assert_eq!(found("type:none is:open"), "T00002");

    for (query, said) in [
        ("kind:task colour:red", "no field or group of labels 'colour'"),
        ("kind:task colour:red", "  kind:task colour:red\n            ^"),
        ("type:bogus", "type has no label bogus"),
        ("type:", "a group: needs a value"),
    ] {
        let did = repo.run(&["list", "--where", query]);
        assert!(did.code != 0 && did.err.contains(said), "{query}: {did:?}");
    }
}
