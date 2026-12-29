//! What a line of work did to the plan: `check --new` and `review`.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::Repo;
use serde_json::{Value, json};

/// Main, with an error committed already: 2 requires one that isn't there.
fn plan() -> Repo {
    let repo = Repo::with_git();
    repo.item(
        "T00001",
        "title: One\nkind: task\nstatus: todo\nlabels: [ink]",
        "\n## Notes\n",
    );
    repo.item("T00002", "title: Two\nkind: task\nstatus: todo\nrequires: [T00009]", "");
    repo.task("T00003");
    repo.commit("Plan");
    repo
}

/// Another clone of it, with what it has fetched.
fn clone_of(repo: &Repo) -> Repo {
    let clone = Repo::new();
    std::fs::remove_dir_all(clone.plan()).unwrap();
    clone.git(&["init", "-q"]);
    clone.git(&["remote", "add", "origin", repo.path("").to_str().unwrap()]);
    clone.git(&["fetch", "-q", "origin"]);
    clone.git(&["remote", "set-head", "origin", "-a"]);
    clone.git(&["switch", "-q", "main"]);
    clone
}

fn json(repo: &Repo, args: &[&str]) -> (i32, Value) {
    let did = repo.run(&[args, &["--format", "json"]].concat());
    (
        did.code,
        serde_json::from_str(&did.out).unwrap_or_else(|_| panic!("{did:?}")),
    )
}

fn messages(found: &Value) -> Vec<(String, String)> {
    let all = found.as_array().unwrap().iter();
    all.map(|p| {
        (
            p["item"].as_str().unwrap_or_default().to_owned(),
            p["message"].as_str().unwrap().to_owned(),
        )
    })
    .collect()
}

#[test]
fn check_new_tells_only_what_this_work_added() {
    let repo = plan();
    repo.git(&["switch", "-q", "-c", "work"]);
    let quiet = repo.run(&["check", "--new"]).fine().out;
    assert!(
        quiet.starts_with("ok: nothing new since it left main (") && quiet.contains("; 2 errors it had already"),
        "{quiet}"
    );
    repo.item(
        "T00003",
        "title: Item T00003\nkind: task\nstatus: todo\nparent: T00008",
        "",
    );
    repo.commit("Mine");
    repo.item("T00001", "title: One\nkind: task\nstatus: done\nrequires: [T00003]", ""); // not even committed
    let did = repo.run(&["check", "--new"]).refused();
    assert_eq!(did.out.matches("error:").count(), 3, "{did:?}");
    assert!(
        did.out.contains("T00003-x.md: parent T00008 does not exist") && !did.out.contains("T00009"),
        "{did:?}"
    );
    let (code, found) = json(&repo, &["check", "--new"]);
    assert_eq!(
        (code, &found["ok"], &found["against"]["name"]),
        (1, &json!(false), &json!("main"))
    );
    let errors = messages(&found["errors"]);
    assert_eq!(
        errors.iter().map(|(item, _)| item.as_str()).collect::<Vec<_>>(),
        ["T00001", "T00001", "T00003"],
        "{errors:?}"
    );
    assert_eq!(found["errors"][2]["file"], "T00003-x.md");
    // Against another branch, and as a whole.
    repo.git(&["branch", "other", "HEAD"]);
    let (_, against) = json(&repo, &["check", "--against", "other"]);
    assert_eq!(messages(&against["errors"]).len(), 2, "{against}");
    let (code, whole) = json(&repo, &["check"]);
    assert_eq!(
        (code, messages(&whole["errors"]).len(), &whole["against"]),
        (1, 5, &Value::Null)
    );
    assert!(
        repo.run(&["check", "--against", "nowhere"])
            .refused()
            .err
            .contains("nowhere: no such branch or commit")
    );
}

#[test]
fn on_main_its_since_the_remote_or_the_last_commit() {
    let repo = plan();
    repo.task("T00004");
    repo.write(
        ".plan/tasks/000/T00004-x.md",
        "---\nid: T00004\ntitle: Four\nkind: task\nstatus: todo\nparent: T00007\n---\n\n# T00004: Four\n",
    );
    let (code, found) = json(&repo, &["check", "--new"]);
    assert_eq!((code, messages(&found["errors"]).len()), (1, 1), "{found}");
    // A clone checks against what it fetched.
    let clone = clone_of(&repo);
    clone.task("T00005");
    clone.commit("Fine");
    let (code, found) = json(&clone, &["check", "--new"]);
    assert_eq!((code, &found["against"]["name"]), (0, &json!("origin/main")));
    let none = Repo::new();
    none.task("T00001");
    assert!(
        none.run(&["check", "--new"])
            .refused()
            .err
            .contains("this isn't in a git repository")
    );
}

#[test]
fn review_tells_each_item_a_branch_changes() {
    let repo = plan();
    repo.git(&["switch", "-q", "-c", "ana/work"]);
    repo.item(
        "T00001",
        "title: One\nkind: task\nstatus: in-progress\nlabels: [paper]\nstarted: 2026-12-01",
        "\n## Notes\n\nA note.\n",
    );
    repo.item("T00004", "title: Four\nkind: task\nstatus: todo\nparent: T00006", "");
    repo.commit("Work");
    repo.git(&["switch", "-q", "main"]);
    repo.task("T00005");
    repo.commit("Meanwhile");
    let text = repo.run(&["review", "ana/work"]).fine().out;
    let base = repo.git(&["merge-base", "main", "ana/work"]).out;
    let head = format!(
        "ana/work ({}), since it left main at {}: 1 commit, 2 items\n",
        repo.git(&["rev-parse", "--short=7", "ana/work"]).out.trim(),
        base.get(..7).unwrap()
    );
    assert!(text.starts_with(&head), "{text}");
    for said in [
        "  started      T00001  One\n               status todo → in-progress; labels +paper -ink; started 2026-12-01; text in ## Notes\n",
        "  added        T00004  Four\n               title Four; kind task; status todo; parent T00006\n",
        "Problems it adds\n  error: T00004-x.md: parent T00006 does not exist\n",
    ] {
        assert!(text.contains(said), "{said}\n---\n{text}---");
    }
    assert!(!text.contains("T00005") && !text.contains("T00009"), "{text}");
    let (_, data) = json(&repo, &["review", "ana/work"]);
    let one = &data["changes"]["changes"][0];
    assert_eq!(
        one["fields"][1],
        json!({ "field": "labels", "was": "[ink]", "now": "[paper]", "added": ["paper"], "removed": ["ink"] })
    );
    assert_eq!(
        (&data["against"], data["problems"]["errors"].as_array().unwrap().len()),
        (&json!("main"), 1)
    );
    // The one checked out, by its name; one only a remote has.
    repo.git(&["switch", "-q", "ana/work"]);
    assert!(repo.run(&["review"]).fine().out.starts_with("ana/work ("));
    repo.git(&["switch", "-q", "main"]); // which a remote's default branch is
    let clone = clone_of(&repo);
    clone.git(&["switch", "-q", "main"]);
    assert!(clone.run(&["review", "ana/work"]).fine().out.contains("2 items"));
    assert!(
        clone
            .run(&["review", "bo/none"])
            .refused()
            .err
            .contains("bo/none: no such branch or commit")
    );
}

/// Who there is, who's in which team, and the settings are the plan's too.
#[test]
fn review_tells_who_and_what_else_changed() {
    let repo = Repo::with_git();
    repo.write(
        ".plan/people.yml",
        "ana:\n  name: Ana\nben:\n  name: Ben\ncy:\n  name: Cy\n",
    );
    repo.write(
        ".plan/teams.yml",
        "growth:\n  members:\n    - ana\nux:\n  members:\n    - ben\n",
    );
    repo.write(".plan/config.yml", "random_length: 0\nstale_days: 7\n");
    repo.task("T00001");
    repo.commit("Plan");
    repo.git(&["switch", "-qc", "leaves"]);
    repo.write(
        ".plan/people.yml",
        "ana:\n  name: Ana\nben:\n  name: Ben\n  left: 2999-01-31\ncy:\n  name: Cy\n",
    );
    repo.commit("Ben leaves");
    let did = repo.run(&["review", "leaves", "--against", "main"]).fine().out;
    assert!(did.contains(": 1 commit, 0 items, 1 person\n"), "{did}");
    let ben = "\nPeople\n  edited       ben\n               left 2999-01-31\n";
    assert!(did.contains(ben) && !did.contains("ana"), "{did}");

    repo.write(
        ".plan/people.yml",
        "ana:\n  name: Ana\n  away:\n    - 2999-01-01..2999-01-05\nben:\n  name: Ben\n  left: 2999-01-31\ndi:\n  name: Di\n",
    );
    repo.write(
        ".plan/teams.yml",
        "ads:\n  members:\n    - ana\n  was:\n    - growth\nux:\n  members:\n    - ben\n    - di\n",
    );
    repo.write(".plan/config.yml", "random_length: 0\nstale_days: 9\n");
    repo.commit("More");
    repo.git(&["switch", "-q", "main"]);
    let did = repo.run(&["review", "leaves"]).fine().out;
    for said in [
        "0 items, 4 people, 2 teams, 1 setting\n".to_owned(),
        "edited       ana\n               away +2999-01-01..2999-01-05\n".to_owned(),
        "added        di\n               name Di\n".to_owned(),
        "removed      cy\n".to_owned(),
        "\nTeams\n  edited       ads\n               name growth → ads\n".to_owned(),
        "edited       ux\n               members +di\n".to_owned(),
        "\nSettings\n  stale_days 7 → 9\n".to_owned(),
    ] {
        assert!(did.contains(&said), "{said}\n---\n{did}");
    }
    let (_, data) = json(&repo, &["review", "leaves"]);
    assert_eq!(
        data["people"][1],
        json!({ "name": "ben", "change": "edited", "fields": [{ "field": "left", "was": "", "now": "2999-01-31" }] })
    );
    assert_eq!(data["teams"][0]["fields"][0]["now"], "ads");
    assert_eq!(data["settings"][0]["field"], "stale_days");
    assert_eq!(data["changes"]["changes"], json!([]));
}

/// What was wrong with the settings already isn't new because another setting changed.
#[test]
fn mistakes_in_settings_are_told_once() {
    let repo = Repo::with_git();
    repo.write(".plan/config.yml", "stale_days: never\n");
    repo.task("T00001");
    repo.commit("The plan");
    repo.git(&["switch", "-qc", "more"]);
    repo.write(".plan/config.yml", "stale_days: never\nrandom_length: 0\n");
    repo.commit("Another setting");
    repo.git(&["switch", "-q", "main"]);
    let did = repo.run(&["review", "more"]).fine();
    assert!(!did.out.contains("stale_days"), "{did:?}");
}

/// What's in the checkout has no part in it, whatever was done to it there.
#[test]
fn review_goes_by_the_commits_and_not_the_checkout() {
    let repo = plan();
    for n in 4..=9 {
        repo.task(&format!("T0000{n}"));
    }
    repo.commit("More");
    repo.git(&["switch", "-q", "-c", "work"]);
    let started = |id: &str| {
        repo.item(
            id,
            "title: Now\nkind: task\nstatus: in-progress\nstarted: 2026-12-01",
            "",
        )
    };
    started("T00003");
    repo.git(&["rm", "-q", ".plan/tasks/000/T00004-x.md"]);
    repo.commit("Work");
    let args = ["review", "--format", "json"];
    let clean = repo.run(&args).fine().out;
    assert!(
        clean.contains("T00003") && clean.contains("T00004") && !clean.contains("T00005"),
        "{clean}"
    );

    // Staged, staged and then put back, deleted with and without saying so, not staged, and not known to git.
    let file = |n: u32| format!(".plan/tasks/000/T0000{n}-x.md");
    started("T00005");
    let six = repo.read(&file(6));
    started("T00006");
    repo.git(&["add", "-A"]);
    repo.write(&file(6), &six);
    repo.git(&["rm", "-q", &file(7)]);
    std::fs::remove_file(repo.path(&file(8))).unwrap();
    started("T00009");
    started("T00003");
    repo.task("T00004");
    repo.task("T0000A");
    assert_eq!(repo.run(&args).fine().out, clean);
}

/// Beside 100,000 other files, git takes seconds to compare what's checked out at a path with a commit.
#[test]
fn git_is_never_asked_to_compare_the_checkout_with_a_commit() {
    let repo = plan();
    repo.run(&["hooks", "install"]).fine();
    repo.git(&["switch", "-q", "-c", "work"]);
    repo.item("T00003", "title: Three\nkind: task\nstatus: todo", "");
    let trace = repo.path(".git/trace");
    let traced = |mut git: std::process::Command| {
        let _ = std::fs::remove_file(&trace);
        let did = git.env("GIT_TRACE", &trace).output().unwrap();
        assert!(did.status.success(), "{did:?}");
        let said = std::fs::read_to_string(&trace).unwrap();
        let asked = said
            .lines()
            .filter_map(|line| line.split_once("built-in: git diff "))
            .map(|(_, args)| args.to_owned());
        let asked: Vec<String> = asked.collect();
        assert!(!asked.is_empty(), "{said}");
        for args in asked {
            let (of, _) = args.split_once(" -- ").unwrap_or((&args, ""));
            let commits = of.split(' ').filter(|arg| !arg.starts_with('-')).count();
            assert!(commits != 1 || of.contains("--cached"), "git diff {args}");
        }
    };
    let mut commit = repo.command("git");
    commit.args(["commit", "-qam", "Work\n\nFixes: T00003"]);
    traced(commit);
    assert!(repo.read(".plan/tasks/000/T00003-x.md").contains("status: done"));
    traced(repo.hark(&["review"]));
    traced(repo.hark(&["check", "--new"]));
}
