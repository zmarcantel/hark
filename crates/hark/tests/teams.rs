//! Teams: what teams.yml and an item's `teams` mean, and the commands that change them.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::Repo;

const TEAMS: &str = ".plan/teams.yml";

fn with_people() -> Repo {
    let repo = Repo::new();
    let people = ["ana", "dana", "kim", "lee", "sam"].map(|p| format!("{p}:\n  name: {p}\n"));
    repo.write(".plan/people.yml", &people.concat());
    repo
}

/// Two levels of teams, with comments, and lists in each shape.
const SOME: &str = "\
# Who does what.
ux:
  leads:
    - dana

# The apps.
ux.mobile:  # since March
  members:
    - lee  # Android
    # iOS
    - kim
ads: {members: [ana], was: [growth]}
";

fn some() -> Repo {
    let repo = with_people();
    repo.write(TEAMS, SOME);
    repo
}

fn runs(repo: &Repo, commands: &[&str]) {
    for command in commands {
        repo.run(&command.split(' ').collect::<Vec<_>>()).fine();
    }
}

fn task(repo: &Repo, id: &str, more: &str) -> String {
    repo.item(id, &format!("title: Item {id}\nkind: task\nstatus: todo{more}"), "")
}

/// Its teams, and the item that says so.
fn has(repo: &Repo, id: &str) -> (Vec<String>, Option<String>) {
    let did = repo.run(&["show", id, "--format", "json"]).fine();
    let item: serde_json::Value = serde_json::from_str(&did.out).unwrap();
    let teams = item["teams"].as_array().unwrap().iter();
    (
        teams.map(|t| t.as_str().unwrap().to_owned()).collect(),
        item["teams_from"].as_str().map(str::to_owned),
    )
}

#[test]
fn added_with_people_is_as_added_and_then_edited() {
    // In a plan with no teams, and beside others.
    for start in ["", "ux:\n", SOME, "ux:\n\n# last\nads:\n  members:\n    - ana"] {
        let made = |commands: &[&str]| {
            let repo = with_people();
            if !start.is_empty() {
                repo.write(TEAMS, start);
            } else {
                runs(&repo, &["teams add ux"]);
            }
            runs(&repo, commands);
            repo.run(&["check"]).fine();
            repo.read(TEAMS)
        };
        let at_once = made(&["teams add ux.web --member lee,kim --lead dana"]);
        assert!(
            at_once.contains("ux.web:\n  leads:\n    - dana\n  members:\n    - lee\n    - kim\n"),
            "{at_once}"
        );
        for steps in [
            &[
                "teams add ux.web",
                "teams edit ux.web --add-member lee,kim --add-lead dana",
            ][..],
            &[
                "teams add ux.web",
                "teams edit ux.web --add-member lee",
                "teams edit ux.web --add-member kim",
                "teams edit ux.web --add-lead dana",
            ],
            &[
                "teams add ux.web --member lee",
                "teams edit ux.web --add-lead dana",
                "teams edit ux.web --add-member kim --add-member lee",
            ],
            &["teams add ux.web --member lee --member kim --lead dana"],
            &[
                "teams add ux.web --member lee,kim,sam --lead dana,ana",
                "teams edit ux.web --remove-member sam --remove-lead ana",
            ],
        ] {
            assert_eq!(made(steps), at_once, "{steps:?} after {start:?}");
        }
    }
}

#[test]
fn add_is_for_a_new_team_and_edit_for_one_thats_there() {
    let repo = some();
    for (command, why) in [
        (
            "teams add ux --member lee",
            "ux is already a team; to change it: hark teams edit ux",
        ),
        (
            "teams edit uxx --add-member lee",
            "no team uxx in teams.yml; maybe you meant ux?",
        ),
        ("teams add growth", "growth is what ads used to be called"),
        ("teams add web.app", "there's no team web for it to be in"),
        ("teams add Ux.Web! --member lee", "'ux.web!' isn't a team's name"),
        ("teams add none", "'none' can't be a team"),
        ("teams add web --member zoe", "no one called zoe in people.yml"),
        ("teams edit ux", "say what to change"),
        ("teams edit ux --rename ads", "ads is already a team"),
        ("teams edit ux --rename ux.all", "can't go into"),
        ("teams remove ux", "ux.mobile is below ux; remove or rename it first"),
        ("teams remove ux --into ux.mobile", "can't go into"),
        ("people remove dana", "dana is in ux; take them out first"),
    ] {
        let did = repo.run(&command.split(' ').collect::<Vec<_>>()).refused();
        assert!(did.err.contains(why), "{command}: {}", did.err);
        assert_eq!(repo.read(TEAMS), SOME, "{command}");
    }
    let none = with_people();
    let did = none.run(&["teams", "edit", "ux", "--add-member", "lee"]).refused();
    assert!(did.err.contains("there are no teams yet"), "{did:?}");
}

#[test]
fn an_edit_leaves_the_rest_as_it_was() {
    for (command, was, is) in [
        ("teams edit ux.mobile --add-member lee", "", ""),
        ("teams edit ux.mobile --remove-member sam", "", ""),
        (
            "teams edit ux.mobile --add-member sam",
            "    - kim\n",
            "    - kim\n    - sam\n",
        ),
        ("teams edit ux.mobile --remove-member lee", "    - lee  # Android\n", ""),
        (
            "teams edit ux.mobile --add-lead dana",
            "since March\n",
            "since March\n  leads:\n    - dana\n",
        ),
        ("teams edit ux --remove-lead dana", "  leads:\n    - dana\n", ""),
        (
            "teams edit ads --add-member lee",
            "ads: {members: [ana], was: [growth]}\n",
            "ads:\n  members:\n    - ana\n    - lee\n  was:\n    - growth\n",
        ),
        (
            "teams edit ux.mobile --rename ux.phone",
            "ux.mobile:  # since March\n  members:\n    - lee  # Android\n    # iOS\n    - kim\n",
            "ux.phone:  # since March\n  members:\n    - lee  # Android\n    # iOS\n    - kim\n  was:\n    - ux.mobile\n",
        ),
        ("people edit kim --rename kay", "    - kim\n", "    - kay\n"),
    ] {
        let repo = some();
        runs(&repo, &[command]);
        assert_eq!(
            repo.read(TEAMS),
            SOME.replacen(was, is, usize::from(!was.is_empty())),
            "{command}"
        );
        repo.run(&["check"]).fine();
    }
    let repo = some();
    repo.write(TEAMS, &SOME.replace('\n', "\r\n"));
    runs(&repo, &["teams edit ux.mobile --add-member sam"]);
    let after = repo.read(TEAMS);
    assert_eq!(after.matches('\n').count(), after.matches("\r\n").count(), "{after:?}");
}

#[test]
fn a_dry_run_writes_nothing() {
    let repo = some();
    let did = repo
        .run(&["teams", "add", "web", "--member", "lee", "--dry-run"])
        .fine();
    assert!(did.out.contains("+web:") && did.out.contains("dry run"), "{did:?}");
    assert_eq!(repo.read(TEAMS), SOME);
}

#[test]
fn a_renamed_team_has_all_its_work_and_no_item_changes() {
    let repo = some();
    let items = [
        ("T00001", "ux"),
        ("T00002", "ux.mobile"),
        ("T00003", "growth"),
        ("T00004", "ads"),
    ];
    let places: Vec<String> = items
        .iter()
        .map(|(id, team)| task(&repo, id, &format!("\nteams: [{team}]")))
        .collect();
    let before: Vec<String> = places.iter().map(|p| repo.read(p)).collect();
    let now = |want: [&str; 4]| {
        for ((id, _), want) in items.iter().zip(want) {
            assert_eq!(has(&repo, id), (vec![want.to_owned()], Some((*id).to_owned())), "{id}");
        }
        repo.run(&["check"]).fine();
        assert!(places.iter().zip(&before).all(|(p, was)| repo.read(p) == *was));
    };
    now(["ux", "ux.mobile", "ads", "ads"]);
    runs(&repo, &["teams edit ux --rename design"]);
    now(["design", "design.mobile", "ads", "ads"]);
    runs(&repo, &["teams edit design.mobile --rename design.phone"]);
    now(["design", "design.phone", "ads", "ads"]);
    runs(&repo, &["teams remove ads --into design.phone"]);
    now(["design", "design.phone", "design.phone", "design.phone"]);
    runs(&repo, &["teams edit design --rename ux"]); // back again
    now(["ux", "ux.phone", "ux.phone", "ux.phone"]);
    // Merged, with what's below it.
    runs(&repo, &["teams add all", "teams remove ux --into all"]);
    now(["all", "all.phone", "all.phone", "all.phone"]);
    let teams = repo.run(&["teams"]).fine().out;
    assert!(
        teams.contains("led by dana") && teams.contains("lee, kim, ana"),
        "{teams}"
    );
}

#[test]
fn a_team_with_work_is_only_merged() {
    let repo = some();
    task(&repo, "T00001", "\nteams: [growth]");
    let did = repo.run(&["teams", "remove", "ads"]).refused();
    assert!(did.err.contains("ads still has T00001"), "{did:?}");
    runs(&repo, &["assign --teams none T1", "teams remove ads"]);
    assert!(!repo.read(TEAMS).contains("\nads"));
}

#[test]
fn an_item_has_the_teams_above_it_or_of_who_does_it() {
    let repo = some();
    repo.item("T00001", "title: Goal\nkind: milestone\nstatus: todo\nteams: [ux]", "");
    task(&repo, "T00002", "\nparent: T00001\nassignees: [ana]");
    task(&repo, "T00003", "\nparent: T00002\nteams: [ads, growth]");
    task(&repo, "T00004", "\nassignees: [lee, ana]");
    task(&repo, "T00005", "");
    let of = |names: &[&str], from: Option<&str>| {
        (
            names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>(),
            from.map(str::to_owned),
        )
    };
    assert_eq!(has(&repo, "T1"), of(&["ux"], Some("T00001")));
    assert_eq!(has(&repo, "T2"), of(&["ux"], Some("T00001")));
    assert_eq!(
        has(&repo, "T3"),
        of(&["ads"], Some("T00003")),
        "one team by two names is one"
    );
    assert_eq!(has(&repo, "T4"), of(&["ux.mobile", "ads"], None));
    assert_eq!(has(&repo, "T5"), of(&[], None));
    let shown = repo.run(&["show", "T2", "T4"]).fine().out;
    assert!(
        shown.contains("teams: ux (from T00001)")
            && shown.contains("teams: ux.mobile, ads (from who it's assigned to)"),
        "{shown}"
    );
    // Whoever has it isn't in the team; one in a team below is.
    let check = repo.run(&["check"]).fine();
    let said = format!("{}{}", check.out, check.err);
    assert!(
        said.contains("T00002-x.md: ux has it, from T00001, but ana isn't in that team"),
        "{said}"
    );
    runs(&repo, &["assign kim T2"]);
    let check = repo.run(&["check"]).fine();
    assert!(
        !format!("{}{}", check.out, check.err).contains("isn't in that team"),
        "{check:?}"
    );
}

#[test]
fn an_items_teams_are_set_by_command() {
    let repo = some();
    let place = task(&repo, "T00001", "\nlabels: [a]");
    task(&repo, "T00002", "\nlabels: [a]");
    let teams = || {
        let text = repo.read(&place);
        text.lines().find_map(|l| l.strip_prefix("teams: ")).map(str::to_owned)
    };
    for (command, want) in [
        ("assign --teams ux T1", Some("[ux]")),
        ("assign --teams add ads,ux.mobile T1", Some("[ux, ads, ux.mobile]")),
        ("assign --teams add growth T1", Some("[ux, ads, ux.mobile]")),
        ("assign --teams remove growth,ux T1", Some("[ux.mobile]")),
        ("assign --teams growth T1", Some("[ads]")),
        ("assign --teams none T1", None),
        ("assign --teams ux --where label:a", Some("[ux]")),
        ("assign --teams --clear T1", None),
    ] {
        runs(&repo, &[command]);
        assert_eq!(teams().as_deref(), want, "{command}");
    }
    let did = repo.run(&["assign", "--teams", "ux.mobil", "T1"]).refused();
    assert!(
        did.err
            .contains("no team ux.mobil in teams.yml; maybe you meant ux.mobile?"),
        "{did:?}"
    );
    repo.run(&["new", "Made", "--team", "ux,growth"]).fine();
    assert_eq!(has(&repo, "T3").0, ["ux", "ads"]);
    repo.given(&["new", "--from", "-"], "{\"title\": \"More\", \"teams\": [\"ads\"]}")
        .fine();
    assert_eq!(has(&repo, "T4").0, ["ads"]);
}

#[test]
fn a_mistake_fails_check_and_the_plan_is_still_read() {
    for (teams, item, why) in [
        (
            "ux.mobile:\n",
            "",
            "teams.yml: ux.mobile: there's no team ux for it to be in",
        ),
        (
            "ux:\n  members: [zoe]\n",
            "",
            "teams.yml: ux: members has zoe, who isn't in people.yml",
        ),
        ("ux:\n  members: lee\n", "", "teams.yml: ux: 'members' must be a list"),
        (
            "ux:\n  member: [lee]\n",
            "",
            "teams.yml: ux: unknown field 'member'; did you mean members?",
        ),
        ("UX:\n", "", "teams.yml: 'UX' isn't a team's name"),
        ("any:\n", "", "teams.yml: 'any' can't be a team"),
        (
            "ux:\nads:\n  was: [ux]\n",
            "",
            "teams.yml: ads: was ux, which is a team now",
        ),
        (
            "ux: {was: [x]}\nads: {was: [x]}\n",
            "",
            "teams.yml: ads: was x, and so was ux",
        ),
        ("- ux\n", "\nteams: [ux]", "teams.yml: must be a mapping"),
        ("ux: [\n", "\nteams: [ux]", "teams.yml: not valid YAML"),
        (
            "ux:\n",
            "\nteams: [uz]",
            "T00001-x.md: names team uz, which isn't in .plan/teams.yml",
        ),
    ] {
        let repo = with_people();
        repo.write(TEAMS, teams);
        task(&repo, "T00001", item);
        let did = repo.run(&["check"]).refused();
        let said = format!("{}{}", did.out, did.err);
        assert!(said.contains(why), "{why}: {said}");
        assert_eq!(said.matches("error: ").count(), 1, "only that: {said}");
        let list = repo.run(&["list"]).fine();
        assert!(list.out.contains("Item T00001"), "{list:?}");
        repo.run(&["show", "T1"]).fine();
        repo.run(&["teams"]).fine();
    }
    let repo = with_people();
    task(&repo, "T00001", "\nteams: [ux]");
    let did = repo.run(&["check"]).refused();
    assert!(
        did.out.contains("names team ux") || did.err.contains("names team ux"),
        "{did:?}"
    );
}

#[test]
fn what_isnt_known_of_a_team_is_kept() {
    let repo = with_people();
    let was = "ux:\n  zebras: [a]  # b\n  members:\n    - lee\nads: {zebras: {a: b}, members: [ana]}\n";
    repo.write(TEAMS, was);
    let did = repo.run(&["check"]).fine();
    assert!(format!("{}{}", did.out, did.err).contains("ux: unknown field 'zebras'"));
    runs(
        &repo,
        &["teams edit ux --add-member kim", "teams edit ads --add-member kim"],
    );
    let is = "ux:\n  zebras: [a]  # b\n  members:\n    - lee\n    - kim\nads:\n  zebras: {a: b}\n  members:\n    - ana\n    - kim\n";
    assert_eq!(repo.read(TEAMS), is);
}

#[test]
fn a_file_that_cant_be_edited_by_line_is_left_alone() {
    let repo = with_people();
    for text in ["{ux: {members: [lee]}}\n", "ux: [\n"] {
        repo.write(TEAMS, text);
        let did = repo.run(&["teams", "edit", "ux", "--add-member", "kim"]).refused();
        assert!(did.err.contains("edit the file"), "{did:?}");
        assert_eq!(repo.read(TEAMS), text);
    }
}

/// Neither side's teams, nor people who come and go, are lost when two branches change them.
#[test]
fn an_items_teams_merge_as_a_set() {
    let front = |teams: &str| {
        format!("---\nid: T00001\ntitle: A\nkind: task\nstatus: todo\nteams: {teams}\n---\n\n# T00001: A\n")
    };
    let repo = Repo::new();
    for (name, teams) in [("base", "[a, b]"), ("ours", "[a, b, c]"), ("theirs", "[b, d]")] {
        repo.write(name, &front(teams));
    }
    repo.run(&["hooks", "merge-item", "base", "ours", "theirs"]).fine();
    assert_eq!(repo.read("ours"), front("[b, c, d]"));
}
