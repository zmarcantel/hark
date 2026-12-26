//! What `--where` finds: every field, each way to compare, and how terms combine. What's wrong in a search is
//! tested beside it, in `crates/hark-core/src/plan/query.rs`.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::sync::Arc;

use common::Repo;
use hark_core::{config::Env, plan::Plan, plan::query::completions};

/// T1 holds 2 to 5; 2 is under way, 3 waits for it. 5 is done, 6 dropped, 7 stands alone.
fn plan() -> Repo {
    let repo = Repo::new();
    repo.write(".plan/people.yml", "ana:\n  emails: [ana@example.com]\nben:\ncat:\n");
    let item = |n: u32, front: &str, body: &str| drop(repo.item(&format!("T{n:05X}"), front, body));
    item(1, "title: Release\nkind: milestone\nstatus: todo\ndue: 2020-03-01", "");
    item(
        2,
        "title: Write the disk layer\nkind: task\nstatus: in-progress\nstarted: 2020-01-01\nparent: T00001\nlabels: [io, Net]\n\
         estimate: {total: 3d}\nowner: ana",
        "\nBuffers go first.\n",
    );
    item(
        3,
        "title: Read it back\nkind: task\nstatus: todo\nparent: T00001\nrequires:\n  - T00002\nassignees: [ben]\n\
         estimate: {total: 2d, remaining: 4d}\ndue: 2099-05-01",
        "\n## Links\n\n- Requires: [T00002: Write the disk layer](T00002-x.md)\n",
    );
    item(
        4,
        "title: Which colour?\nkind: decision\nstatus: todo\nparent: T00001\nwatchers: [ana]",
        "\nAsk @ben (eu).\n",
    );
    item(
        5,
        "title: Choose a disk\nkind: task\nstatus: done\nparent: T00001\nlabels: [io]\nfinished: 2020-01-02",
        "",
    );
    item(6, "title: Tapes\nkind: task\nstatus: dropped", "");
    item(
        7,
        "title: Loose end\nkind: task\nstatus: todo\ndue: 2099-05-01\nestimate: {total: 1w}",
        "",
    );
    repo
}

fn found(repo: &Repo, query: &str) -> String {
    let json = repo.run(&["list", "--where", query, "--format", "json"]).fine().out;
    let page: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mut ids: Vec<&str> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    ids.iter()
        .map(|id| id.trim_start_matches(['T', '0']))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn each_field_finds_what_it_says() {
    let repo = plan();
    repo.run(&["check"]).fine();
    for (query, want) in [
        ("", "1 2 3 4 5 6 7"),
        // Words: in the id, the title, a label or the body, in any case.
        ("DISK", "2 3 5"),
        ("buffers", "2"),
        ("t00007", "7"),
        ("net", "2"),
        ("\"the disk\"", "2 3"),
        ("the disk", "2 3"),
        ("title:disk", "2 5"),
        ("title:\"a disk\"", "5"),
        ("text:disk", "3"),
        ("text:\"(eu)\"", "4"),
        ("label:IO", "2 5"),
        ("label:net", "2"),
        ("status:todo", "1 3 4 7"),
        ("status:in-progress", "2"),
        ("status:done", "5"),
        ("status:dropped", "6"),
        ("status:open", "1 2 3 4 7"),
        ("kind:milestone", "1"),
        ("kind:decision", "4"),
        ("kind:task", "2 3 5 6 7"),
        ("id:T00003", "3"),
        ("id:t3", "3"),
        ("in:T00001", "1 2 3 4 5"),
        ("in:T00003", "3"),
        ("is:open", "1 2 3 4 7"),
        ("is:ready", "7"),
        ("is:blocked", "3"),
        ("is:overdue", "1 2 3 4"),
        ("is:over", "3"),
        // 2 is the only one under way, and a plan with no git can't say that nothing touched it.
        ("is:stale", ""),
        ("owner:ana", "2"),
        ("assignee:ben", "3"),
        ("assignee:ana", ""),
        ("watcher:ana", "4"),
        ("mentions:ben", "4"),
        ("who:ana", "2 4"),
        ("who:BEN", "3 4"),
        ("who:cat", ""),
    ] {
        assert_eq!(found(&repo, query), want, "{query}");
    }
}

/// An item's own date or the earliest above it, so 3's later one counts for nothing under 1's.
#[test]
fn dates_and_sizes_are_compared() {
    let repo = plan();
    for (query, want) in [
        ("due:2020-03-01", "1 2 3 4 5"),
        ("due:=2020-03-01", "1 2 3 4 5"),
        ("due:<2020-03-01", ""),
        ("due:<=2020-03-01", "1 2 3 4 5"),
        ("due:>2020-03-01", "7"),
        ("due:>=2020-03-01", "1 2 3 4 5 7"),
        ("due:>=2099-05-02", ""),
        ("due:none", "6"),
        ("due:any", "1 2 3 4 5 7"),
        ("estimate:3d", "2"),
        ("estimate:24h", "2"),
        ("estimate:>2d", "2 7"),
        ("estimate:>=2d", "2 3 7"),
        ("estimate:<3d", "3"),
        ("estimate:<=3d", "2 3"),
        ("estimate:>5d", ""),
        ("estimate:any", "2 3 7"),
        // Work that nobody has sized: not a decision, nor what its parts add up to.
        ("estimate:none", "5 6"),
    ] {
        assert_eq!(found(&repo, query), want, "{query}");
    }
}

#[test]
fn terms_combine() {
    let repo = plan();
    for (query, want) in [
        ("label:io is:open", "2"),
        ("label:io and is:open", "2"),
        ("label:io or is:ready", "2 5 7"),
        ("is:ready or label:io is:open", "2 7"),
        ("(is:ready or label:io) is:open", "2 7"),
        ("(is:ready or label:io) kind:task", "2 5 7"),
        ("-is:open", "5 6"),
        ("not is:open", "5 6"),
        ("-label:io -kind:milestone", "3 4 6 7"),
        ("-(label:io or kind:milestone)", "3 4 6 7"),
        ("not not is:blocked", "3"),
        ("kind:task AND Label:io", "2 5"),
    ] {
        assert_eq!(found(&repo, query), want, "{query}");
    }
}

#[test]
fn nobody_and_anybody_in_a_role() {
    let repo = plan();
    for (query, want) in [
        ("assignee:none", "1 2 4 5 6 7"),
        ("assignee:any", "3"),
        ("owner:none and status:open", "1 3 4 7"),
        ("watcher:any", "4"),
        ("mentions:any", "4"),
        ("who:none", "1 5 6 7"),
        ("who:any and not owner:any", "3 4"),
    ] {
        assert_eq!(found(&repo, query), want, "{query}");
    }
    repo.write(".plan/people.yml", "none:\nana:\n");
    let did = repo.run(&["check"]).refused();
    assert!(
        did.out
            .contains("people.yml: 'none' can't be a handle: a search such as assignee:none means it"),
        "{did:?}"
    );
}

#[test]
fn me_is_whoever_runs_it() {
    let repo = plan();
    let found = |who: &str, query: &str| {
        repo.hark(&["list", "--where", query, "--format", "json"])
            .env("HARK_ME", who)
            .output()
            .unwrap()
    };
    let ana = String::from_utf8(found("ana", "who:me").stdout).unwrap();
    assert!(
        ana.contains("\"T00002\"") && ana.contains("\"T00004\"") && !ana.contains("\"id\": \"T00003\""),
        "{ana}"
    );
    let nobody = found("dan", "who:me");
    let said = String::from_utf8(nobody.stderr).unwrap();
    assert!(
        nobody.status.code() == Some(2) && said.contains("can't tell who 'me' is") && said.contains("dan"),
        "{said}"
    );
}

/// So a report that leaves some out goes on when the last of them is gone, and a slip doesn't let them in.
#[test]
fn a_label_that_the_settings_name_is_known_though_nothing_has_it() {
    let repo = plan();
    let asks = || repo.run(&["report", "--where", "-label:internal"]);
    assert_eq!(asks().code, 2);
    let config = repo.read(".plan/config.yml");
    repo.write(
        ".plan/config.yml",
        &format!("{config}\nlabel_groups:\n  audience: [internal]\n"),
    );
    asks().fine();
    let slip = repo.run(&["report", "--where", "-label:interal"]);
    assert!(
        slip.code == 2 && slip.err.contains("maybe you meant internal?"),
        "{slip:?}"
    );
}

/// A name nothing has is likelier a slip than a question with no answer.
#[test]
fn a_name_nothing_has_is_refused_with_the_nearest() {
    let repo = plan();
    for (query, said) in [
        ("label:nett", "no item has the label nett; maybe you meant net?"),
        (
            "owner:anna",
            "no one in people.yml is called anna; maybe you meant ana?",
        ),
        ("kind:task or who:zzzzzz", "no one in people.yml is called zzzzzz\n"),
        ("not id:T00099", "no item has the id T00099\n"),
    ] {
        let did = repo.run(&["list", "--where", query]);
        assert!(did.code == 2 && did.err.contains(said), "{query}: {did:?}");
        // And shown where, under the query itself.
        let lines: Vec<&str> = did.err.lines().collect();
        let start = query.rfind(' ').map_or(0, |n| n + 1);
        assert_eq!(
            (lines[1].trim_start(), lines[2].find('^')),
            (query, Some(start + 2)),
            "{did:?}"
        );
    }
}

#[test]
fn a_search_is_completed_from_what_the_plan_has() {
    let repo = plan();
    let plan = Plan::load(&repo.plan(), &Arc::new(Env::default()));
    let offered = |text: &str| {
        let found: Vec<String> = completions(&plan, text).into_iter().map(|(word, _)| word).collect();
        found.join(" ")
    };
    for (typed, want) in [
        ("", ""),
        ("is:ready ", ""),
        ("st", "status:"),
        ("ow", "owner:"),
        ("kind:task -la", "label:"),
        ("(t", "title: text: team:"),
        ("label:", "label:Net label:io"),
        ("label:n", "label:Net"),
        ("label:io", ""),
        ("status:d", "status:done status:dropped"),
        (
            "status:",
            "status:todo status:in-progress status:handed-off status:done status:dropped status:open",
        ),
        ("kind:m", "kind:milestone"),
        ("is:o", "is:open is:overdue is:over"),
        ("due:", "due:none due:any"),
        ("estimate:a", "estimate:any"),
        ("id:T00007", ""),
        ("in:", "in:T00001"),
        ("owner:", "owner:me owner:none owner:any owner:ana owner:ben owner:cat"),
        ("who:b", "who:ben"),
        ("title:x", ""),
        ("\"two wor", "words"),
    ] {
        let want = if want == "words" {
            String::new()
        } else {
            want.to_owned()
        };
        assert_eq!(offered(typed), want, "{typed}");
    }
}

/// The options of `list` that say the same as a search, and how much is shown.
#[test]
fn a_list_is_narrowed_by_its_options() {
    let repo = plan();
    let shown = |args: &[&str]| -> Vec<String> {
        let out = repo.run(&[&["list"], args].concat()).fine().out;
        let mut ids: Vec<String> = out
            .lines()
            .filter_map(|l| l.split_whitespace().find(|w| w.starts_with("T0")))
            .map(str::to_owned)
            .collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(
        shown(&["--label", "IO", "--open"]),
        ["T00001", "T00002"],
        "with what it's in"
    );
    assert_eq!(shown(&["--depth", "1"]), ["T00001", "T00006", "T00007"]);
    assert_eq!(shown(&["T1", "--depth", "1"]), ["T00001"]);
    // What matches further down is told of, where it's a search and not an overview.
    let told = repo
        .run(&["list", "--label", "IO", "--open", "--depth", "1"])
        .fine()
        .out;
    assert!(
        told.contains("T00001") && told.contains("\n1 match is deeper than --depth 1\n"),
        "{told}"
    );
    assert!(!repo.run(&["list", "--depth", "1"]).fine().out.contains("deeper"));
    let told = repo
        .run(&["list", "--where", "label:io", "--depth", "1", "--format", "json"])
        .fine()
        .out;
    let told: serde_json::Value = serde_json::from_str(&told).unwrap();
    assert_eq!((&told["more"], &told["items"]), (&0.into(), &serde_json::json!([])));
    assert!(told["deeper"].as_u64() > Some(0), "{told}");
    assert_eq!(shown(&["T3"]), ["T00003"]);
    assert_eq!(shown(&["T1", "-n", "2"]).len(), 2);
    let cut = repo.run(&["list", "-n", "2"]).fine().out;
    assert!(cut.contains("and 5 more: hark list --all"), "{cut}");
    // What's above a match is shown with it, but only matches are counted: T00001 is only T00002's context.
    assert_eq!(shown(&["--label", "IO", "--open", "-n", "1"]), ["T00001", "T00002"]);
    let told = repo.run(&["list", "--label", "IO", "--open", "-n", "1"]).fine().out;
    assert!(!told.contains("more"), "{told}");
    assert!(
        repo.run(&["list"]).fine().out.contains("1/3 done · 0/1 decided"),
        "1 has 3 parts of work, one of them done, and a decision apart"
    );
    assert!(
        repo.run(&["list", "--where", "status:done kind:milestone"])
            .fine()
            .out
            .contains("nothing matches")
    );
    let did = repo.run(&["list", "--label", "nett"]);
    assert!(did.code == 2 && did.err.contains("maybe you meant net?"), "{did:?}");
}

/// What's archived isn't read, but its name is known, so a search for words in it says where it went.
#[test]
fn a_search_for_a_title_finds_it_in_the_archive() {
    let repo = plan();
    repo.run(&["archive", "T6"]).fine();
    let said = repo.run(&["list", "--where", "x"]).fine().out;
    assert!(
        said.contains("1 archived item with a title like that: T00006; hark show T00006"),
        "{said}"
    );
    let json = repo.run(&["list", "--where", "title:x", "--format", "json"]).fine().out;
    assert!(json.contains("\"archived\": [\n") && json.contains("T00006"), "{json}");
    for query in ["kind:task", "zebra", "x kind:task", "-x"] {
        assert!(
            !repo.run(&["list", "--where", query]).fine().out.contains("archived"),
            "{query}"
        );
    }
}

#[test]
fn json_can_hold_only_some_fields() {
    let repo = plan();
    let json = |args: &[&str]| -> serde_json::Value { serde_json::from_str(&repo.run(args).fine().out).unwrap() };
    let listed = json(&["list", "--where", "label:io", "--fields", "id,status"]);
    assert_eq!(
        listed["items"],
        serde_json::json!([{ "id": "T00002", "status": "in-progress" }, { "id": "T00005", "status": "done" }])
    );
    let shown = json(&["show", "T00003", "--fields", "id,requires,blocked_by"]);
    assert_eq!(
        shown,
        serde_json::json!({ "id": "T00003", "requires": ["T00002"], "blocked_by": ["T00002"] })
    );
    let next = json(&["next", "--fields", "id"]);
    assert_eq!(
        (&next["in_progress"], &next["counts"]["in_progress"]),
        (&serde_json::json!([{ "id": "T00002" }]), &serde_json::json!(1))
    );
    let found = json(&["search", "disk", "--fields", "title"]);
    let titles: Vec<&serde_json::Value> = found["items"].as_array().unwrap().iter().map(|i| &i["title"]).collect();
    assert!(
        found["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i.as_object().unwrap().len() == 1)
            && titles.contains(&&serde_json::json!("Choose a disk")),
        "{found}"
    );
    let wrong = repo.run(&["list", "--fields", "id,colour"]).refused();
    assert!(
        wrong.err.contains("no field colour; an item has assignees,") && wrong.err.contains(" title,"),
        "{wrong:?}"
    );
}

/// What's above a match that is cut off isn't shown either.
#[test]
fn a_cut_list_ends_at_its_last_match() {
    let repo = Repo::new();
    let item = |n: u32, front: &str| drop(repo.item(&format!("T{n:05X}"), &format!("title: T{n}\n{front}"), ""));
    item(1, "kind: task\nstatus: todo\nlabels: [x]");
    item(2, "kind: milestone\nstatus: todo");
    item(3, "kind: task\nstatus: todo\nparent: T00002\nlabels: [x]");
    let out = repo.run(&["list", "--label", "x", "-n", "1"]).fine().out;
    assert!(out.contains("T00001") && !out.contains("T00002"), "{out}");
    assert!(out.contains("and 1 more"), "{out}");
    let out = repo.run(&["list", "--label", "x", "-n", "2"]).fine().out;
    assert!(
        out.contains("T00002") && out.contains("T00003") && !out.contains("more"),
        "{out}"
    );
}
