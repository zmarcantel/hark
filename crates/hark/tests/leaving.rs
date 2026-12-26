//! Someone who has left: they're kept in people.yml, and given no work.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::Repo;

const PEOPLE: &str = "\
ana:
  name: Ana
  emails: [ana@example.com]
sam:
  name: Sam  # from the shop
  left: 2020-01-31  # a Friday
kim:
  name: Kim
  left: 2999-01-31
";

fn repo() -> Repo {
    let repo = Repo::new();
    repo.write(".plan/people.yml", PEOPLE);
    repo
}

fn task(repo: &Repo, id: &str, more: &str) -> String {
    repo.item(id, &format!("title: Item {id}\nkind: task\nstatus: todo{more}"), "")
}

fn words(command: &str) -> Vec<&str> {
    command.split(' ').collect()
}

fn ids(repo: &Repo, args: &[&str]) -> String {
    let did = repo.run(&[args, &["--fields", "id"]].concat()).fine();
    let found: serde_json::Value = serde_json::from_str(&did.out).unwrap();
    let all = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap());
    all.collect::<Vec<_>>().join(" ")
}

#[test]
fn no_command_gives_work_to_someone_who_has_left() {
    let repo = repo();
    let place = task(&repo, "T00001", "\nassignees: [ana]");
    let before = repo.files();
    for command in [
        "assign sam T1",
        "assign add sam T1",
        "assign ana,sam T1",
        "owner sam T1",
        "new More --assign sam",
        "new More --owner sam",
        "status in-progress T1 --assign sam",
    ] {
        let did = repo.run(&words(command)).refused();
        let why = "sam's last day was 2020-01-31; if they're back: hark people edit sam --left none";
        assert!(did.err.contains(why), "{command}: {did:?}");
        assert_eq!(repo.files(), before, "{command}");
    }
    // Until their last day is over, they're as anyone.
    repo.run(&words("assign add kim T1")).fine();
    repo.run(&words("watch add sam T1")).fine();
    assert!(repo.read(&place).contains("assignees: [ana, kim]"));
}

#[test]
fn what_they_had_is_theirs_until_its_changed() {
    let repo = repo();
    let place = task(&repo, "T00001", "\nowner: sam\nassignees: [sam]");
    for (command, has) in [
        ("assign add ana T1", "assignees: [sam, ana]"),
        ("assign sam,kim T1", "assignees: [sam, kim]"),
        ("owner sam T1", "owner: sam"),
        ("assign remove sam T1", "assignees: [kim]"),
    ] {
        repo.run(&words(command)).fine();
        assert!(repo.read(&place).contains(has), "{command}: {}", repo.read(&place));
    }
}

#[test]
fn open_work_thats_only_theirs_is_nobodys() {
    let repo = repo();
    task(&repo, "T00001", "\nassignees: [sam]");
    task(&repo, "T00002", "\nassignees: [sam, ana]");
    task(&repo, "T00003", "\nowner: sam\nassignees: [kim]");
    repo.item(
        "T00004",
        "title: Old\nkind: task\nstatus: done\nassignees: [sam]\nowner: sam",
        "",
    );
    let list = |query| ids(&repo, &["list", "--where", query]);
    assert_eq!(list("assignee:none"), "T00001");
    assert_eq!(list("assignee:any"), "T00002 T00003 T00004");
    assert_eq!(list("owner:none"), "T00001 T00002 T00003");
    assert_eq!(list("assignee:sam"), "T00001 T00002 T00004", "they can still be found");

    let check = repo.run(&["check"]).fine();
    let said = format!("{}{}", check.out, check.err);
    for (id, role) in [
        ("T00001", "is assigned to"),
        ("T00002", "is assigned to"),
        ("T00003", "is owned by"),
    ] {
        assert!(
            said.contains(&format!("{id}-x.md: {role} sam, whose last day was 2020-01-31")),
            "{said}"
        );
    }
    assert!(!said.contains("T00004-x.md") && !said.contains("kim"), "{said}");

    // Whoever starts it has it.
    repo.run(&words("status in-progress T1 T2")).fine();
    assert_eq!(list("assignee:ana"), "T00001 T00002");
    assert_eq!(list("assignee:sam"), "T00002 T00004");
}

#[test]
fn one_who_has_left_starts_things_for_nobody() {
    let repo = repo();
    repo.run(&words("people edit ana --left 2020-02-28")).fine();
    let place = task(&repo, "T00001", "");
    let did = repo.run(&words("status in-progress T1")).fine();
    assert!(
        did.out.contains("assigned to nobody: people.yml says ana has left"),
        "{did:?}"
    );
    assert!(!repo.read(&place).contains("assignees"));
}

#[test]
fn a_last_day_is_set_by_command_and_the_rest_kept() {
    let repo = repo();
    let people = || repo.read(".plan/people.yml");
    // Someone else's change leaves it, with what's said beside it.
    repo.run(&words("people edit sam --name Samuel")).fine();
    assert_eq!(people(), PEOPLE.replace("Sam  #", "Samuel  #"));
    repo.run(&words("people edit sam --left 2020-02-28")).fine();
    assert!(
        people().contains("sam:\n  name: Samuel  # from the shop\n  left: 2020-02-28  # a Friday\nkim:"),
        "{}",
        people()
    );
    repo.run(&words("people edit sam --left none")).fine();
    assert!(
        people().contains("sam:\n  name: Samuel  # from the shop\nkim:"),
        "{}",
        people()
    );
    repo.run(&words("people add lee --name Lee --left 2020-02-28")).fine();
    assert!(
        people().ends_with("lee:\n  name: Lee\n  left: 2020-02-28\n"),
        "{}",
        people()
    );
    let did = repo.run(&words("people edit sam --left friday")).refused();
    assert!(did.err.contains("'friday' is not a date"), "{did:?}");
    let list = repo.run(&["people"]).fine().out;
    assert!(
        list.contains("lee (Lee)  left 2020-02-28") && list.contains("kim (Kim)  until 2999-01-31"),
        "{list}"
    );
}

#[test]
fn a_last_day_that_isnt_one_fails_check_and_the_plan_is_still_read() {
    let repo = Repo::new();
    let text = "sam:\n  name: Sam\n  left: 2020-02-31\n";
    repo.write(".plan/people.yml", text);
    task(&repo, "T00001", "\nassignees: [sam]");
    let did = repo.run(&["check"]).refused();
    assert!(
        format!("{}{}", did.out, did.err).contains("people.yml: sam: "),
        "{did:?}"
    );
    assert!(repo.run(&["list"]).fine().out.contains("Item T00001"));
    // What else is changed doesn't lose it.
    repo.run(&words("people edit sam --name Samuel")).fine();
    assert_eq!(repo.read(".plan/people.yml"), text.replace("name: Sam", "name: Samuel"));
}
