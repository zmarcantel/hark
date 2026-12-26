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
    // Until there's one, which has had more names than there are teams.
    runs(&repo, &["teams remove all.phone --into all"]);
    now(["all"; 4]);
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

// -- a team's work --------------------------------------------------------------------------------

/// What a search finds.
fn found(repo: &Repo, query: &str) -> String {
    let did = repo
        .run(&["list", "--where", query, "--format", "json", "--fields", "id"])
        .fine();
    let items: serde_json::Value = serde_json::from_str(&did.out).unwrap();
    let ids = items["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap());
    ids.collect::<Vec<_>>().join(" ")
}

fn as_someone(repo: &Repo, who: &str, line: &str) -> common::Did {
    let args: Vec<&str> = line.split(' ').collect();
    let out = repo.hark(&args).env("HARK_ME", who).output().unwrap();
    common::Did::from(out)
}

/// One item for each way of having a team, or none.
fn with_work() -> Repo {
    let repo = some();
    task(&repo, "T00001", "\nteams: [ux]");
    task(&repo, "T00002", "\nteams: [ux.mobile]");
    task(&repo, "T00003", "\nparent: T00002\nassignees: [kim]");
    task(&repo, "T00004", "\nteams: [growth]");
    task(&repo, "T00005", "\nassignees: [lee]");
    task(&repo, "T00006", "");
    repo
}

#[test]
fn a_search_finds_a_teams_work_and_all_below_it() {
    let repo = with_work();
    for (query, ids) in [
        ("team:ux", "T00001 T00002 T00003 T00005"),
        ("team:=ux", "T00001"),
        ("team:ux.mobile", "T00002 T00003 T00005"),
        ("team:UX.Mobile", "T00002 T00003 T00005"),
        ("team:growth", "T00004"),
        ("team:none", "T00006"),
        ("team:any -team:ux", "T00004"),
        ("not team:any", "T00006"),
    ] {
        assert_eq!(found(&repo, query), ids, "{query}");
    }
    let mine = as_someone(&repo, "lee", "list --where team:me --format json --fields id").fine();
    assert!(
        mine.out.contains("T00005") && !mine.out.contains("T00001"),
        "{}",
        mine.out
    );
    let wrong = repo.run(&["list", "--where", "team:ux.mobil"]);
    assert_ne!(wrong.code, 0);
    assert!(wrong.err.contains("maybe you meant ux.mobile?"), "{}", wrong.err);
}

#[test]
fn a_group_of_labels_called_team_is_what_it_was_until_there_are_teams() {
    let repo = with_people();
    repo.write(".plan/config.yml", "label_groups:\n  team: [web, api]\n");
    task(&repo, "T00001", "\nlabels: [web]");
    task(&repo, "T00002", "");
    assert_eq!(found(&repo, "team:web"), "T00001");
    assert_eq!(found(&repo, "team:none"), "T00002");
    assert_eq!(found(&repo, "team:any"), "T00001");
    assert!(
        repo.run(&["list", "--where", "team:wbe"])
            .err
            .contains("maybe you meant web?")
    );
    repo.write(TEAMS, SOME);
    assert_ne!(repo.run(&["list", "--where", "team:web"]).code, 0);
    assert_eq!(found(&repo, "team:none"), "T00001 T00002");
}

#[test]
fn a_view_for_a_team_has_its_own_level_and_counts_the_others() {
    let repo = with_work();
    let json = |who: &str, line: &str| -> serde_json::Value {
        serde_json::from_str(&as_someone(&repo, who, &format!("{line} --format json")).fine().out).unwrap()
    };
    let ids = |value: &serde_json::Value| -> Vec<String> {
        let all = value.as_array().unwrap().iter();
        all.map(|i| i["id"].as_str().unwrap().to_owned()).collect()
    };
    // dana leads ux, and isn't shown all that's under it.
    let next = json("dana", "next --team");
    assert_eq!(next["teams"], serde_json::json!(["ux"]));
    assert_eq!(ids(&next["ready"]), ["T00001"]);
    // T00002 isn't work itself, having T00003 under it, so it isn't counted either.
    assert_eq!(
        next["around"],
        serde_json::json!({"below": [{"team": "ux.mobile", "open": 2, "untaken": 0}], "above": []})
    );
    let next = json("kim", "next --team");
    assert_eq!(ids(&next["ready"]), ["T00003", "T00005"]);
    assert_eq!(
        next["around"],
        serde_json::json!({"below": [], "above": [{"team": "ux", "open": 1, "untaken": 1}]})
    );
    assert_eq!(ids(&json("kim", "next --team growth")["ready"]), ["T00004"]);
    assert_eq!(ids(&json("kim", "next --team ux,ads")["ready"]), ["T00001", "T00004"]);
    let all = json("kim", "next --everyone");
    assert_eq!((ids(&all["ready"]).len(), &all["teams"]), (5, &serde_json::Value::Null));

    let standup = json("dana", "standup --team");
    assert_eq!(ids(&standup["untaken"]), ["T00001"]);
    assert_eq!(json("dana", "standup --everyone")["untaken"], serde_json::Value::Null);

    let people = as_someone(&repo, "kim", "people --team").fine().out;
    assert!(people.contains("lee") && !people.contains("dana"), "{people}");

    let none = as_someone(&repo, "sam", "next --team");
    assert_ne!(none.code, 0);
    assert!(
        none.err.contains("sam is in no team") && none.err.contains("--everyone"),
        "{}",
        none.err
    );
    as_someone(&repo, "sam", "standup --team ux").fine();
    assert_ne!(as_someone(&repo, "sam", "standup --team --everyone").code, 0);
}

#[test]
fn whats_untaken_says_how_long_it_has_been_there() {
    let repo = with_work();
    repo.git(&["init", "-q"]).fine();
    repo.git(&["add", ".plan"]).fine();
    let days_ago = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(24 * 9);
    let mut commit = repo.command("git");
    commit.args(["commit", "-qm", "Plan"]);
    let date = days_ago.to_string();
    commit.env("GIT_AUTHOR_DATE", &date).env("GIT_COMMITTER_DATE", &date);
    assert!(commit.status().unwrap().success());
    // A later change to it doesn't start the count again.
    repo.run(&["impact", "L", "T00001"]).fine();
    repo.git(&["commit", "-qam", "Impact"]).fine();
    task(&repo, "T00007", "\nteams: [ux]");
    let said = as_someone(&repo, "dana", "standup --team").fine().out;
    let untaken = said.split("Untaken").nth(1).unwrap();
    let line = |id: &str| untaken.lines().find(|l| l.contains(id)).unwrap();
    assert!(line("T00001").contains("for 9 days"), "{said}");
    assert!(line("T00007").contains("new"), "{said}");
    assert!(untaken.find("T00001") < untaken.find("T00007"), "{said}");
    // Once someone has it, it's not among them.
    repo.run(&["assign", "kim", "T00001"]).fine();
    let said = as_someone(&repo, "dana", "standup --team --format json").fine().out;
    let said: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert_eq!(said["untaken"].as_array().unwrap().len(), 1);
}

#[test]
fn with_no_teams_a_teams_view_is_everyones() {
    let repo = with_people();
    task(&repo, "T00001", "");
    for command in ["next", "standup", "people"] {
        let team = as_someone(&repo, "ana", &format!("{command} --team")).fine().out;
        let all = as_someone(&repo, "ana", &format!("{command} --everyone")).fine().out;
        assert_eq!(team, all, "{command}");
    }
}

#[test]
fn work_with_no_team_is_told_of_with_the_teams() {
    let repo = with_work();
    let said = repo.run(&["teams"]).fine().out;
    assert!(
        said.contains("1 open item with no team") && said.contains("team:none"),
        "{said}"
    );
    repo.run(&["assign", "--teams", "ads", "T00006"]).fine();
    let said = repo.run(&["teams"]).fine().out;
    assert!(!said.contains("no team"), "{said}");
}

// -- which teams are shown ------------------------------------------------------------------------

/// What `next --team` has for someone, and how it says so.
fn next_of(repo: &Repo, who: &str) -> serde_json::Value {
    serde_json::from_str(&as_someone(repo, who, "next --team --format json").fine().out).unwrap()
}

fn with_work_in_git() -> Repo {
    let repo = with_work();
    repo.git(&["init", "-q"]).fine();
    repo.git(&["add", ".plan"]).fine();
    repo.git(&["commit", "-qm", "Plan"]).fine();
    repo
}

#[test]
fn a_team_can_be_shown_or_left_out() {
    let repo = with_work_in_git();
    let show = |who: &str, more: &str| as_someone(&repo, who, format!("teams show {more}").trim_end());
    let said = show("dana", "").fine().out;
    assert!(
        said.contains("only the teams you're in") && said.contains("by --team: ux\n"),
        "{said}"
    );
    let said = show("dana", "+growth -ux.mobile").fine().out;
    assert!(said.starts_with("+ads -ux.mobile  in this clone"), "{said}");
    let next = next_of(&repo, "dana");
    assert_eq!(next["teams"], serde_json::json!(["ads", "ux"]));
    assert_eq!(next["teams_chosen"], "+ads -ux.mobile");
    assert_eq!(next["around"], serde_json::json!({"below": [], "above": []}));
    for command in ["next --team", "standup --team", "people --team"] {
        let said = as_someone(&repo, "dana", command).fine().out;
        assert!(
            said.contains("by `hark teams show`: +ads -ux.mobile"),
            "{command}: {said}"
        );
    }
    // Not when one is named, or for everyone.
    for command in ["next --team ux", "next --everyone", "next", "standup"] {
        let said = as_someone(&repo, "dana", command).fine().out;
        assert!(!said.contains("teams show"), "{command}: {said}");
    }
    // Someone in no team can be shown one, and someone in one, none.
    assert_eq!(next_of(&repo, "sam")["teams"], serde_json::json!(["ads"]));
    let none = as_someone(&repo, "kim", "next --team").code;
    assert_eq!(none, 0);
    show("kim", "-ux").fine();
    let none = as_someone(&repo, "kim", "next --team");
    assert!(
        none.code != 0 && none.err.contains("none of your teams is shown"),
        "{none:?}"
    );
    // What's nearest to a team counts, and it's all said anew each time.
    show("kim", "-ux +ux.mobile").fine();
    assert_eq!(next_of(&repo, "kim")["teams"], serde_json::json!(["ux.mobile"]));
    show("kim", "--clear").fine();
    show("kim", "--clear").fine();
    assert_eq!(next_of(&repo, "kim")["teams_chosen"], serde_json::Value::Null);
    assert_eq!(repo.git(&["status", "--porcelain", ".plan"]).fine().out, "");
}

#[test]
fn a_team_that_isnt_there_is_refused_and_one_thats_gone_passed_over() {
    let repo = with_work_in_git();
    let wrong = repo.run(&["teams", "show", "+ad"]);
    assert!(
        wrong.code != 0 && wrong.err.contains("maybe you meant ads?"),
        "{wrong:?}"
    );
    assert!(!repo.git(&["config", "--list"]).out.contains("hark.teams"));
    repo.run(&["teams", "show", "+ads", "-ux.mobile"]).fine();
    runs(&repo, &["teams edit ads --rename promo"]);
    assert_eq!(next_of(&repo, "dana")["teams_chosen"], "+promo -ux.mobile");
    repo.write(TEAMS, "ux:\n  leads:\n    - dana\n");
    let did = as_someone(&repo, "dana", "next --team").fine();
    assert!(did.err.contains("passed over: ads, ux.mobile"), "{did:?}");
    assert!(did.out.contains("What ux has"), "{did:?}");
}

#[test]
fn no_date_goes_by_which_teams_are_shown() {
    let repo = with_work_in_git();
    let dates = || repo.run(&["forecast", "T00001", "--format", "json"]).fine().out;
    let before = dates();
    repo.run(&["teams", "show", "-ux", "+ads"]).fine();
    assert_eq!(dates(), before);
}

/// As the guide to settings says.
#[test]
fn worktrees_share_whats_shown_and_clones_can() {
    let repo = with_work_in_git();
    let origin = repo.path("origin.git");
    let origin = origin.to_str().unwrap();
    repo.git(&["clone", "-q", "--bare", ".", origin]).fine();
    let clone = |name: &str| {
        repo.git(&["clone", "-q", origin, name]).fine();
        repo.path(name)
    };
    let (one, two, other) = (clone("one"), clone("two"), clone("other"));
    let at = |place: &std::path::Path, line: &str| {
        let mut hark = repo.hark(&line.split(' ').collect::<Vec<_>>());
        common::Did::from(hark.current_dir(place).env("HARK_ME", "dana").output().unwrap())
    };
    at(&one, "teams show +ads").fine();
    repo.git(&["-C", "one", "worktree", "add", "-q", "../tree"]).fine();
    let tree = repo.path("tree");
    assert!(at(&tree, "teams show").fine().out.starts_with("+ads  in this clone"));
    assert!(at(&two, "teams show").fine().out.starts_with("only the teams"));
    // From a worktree it's the clone's too.
    at(&tree, "teams show +ads -ux.mobile").fine();
    assert!(
        at(&one, "teams show")
            .fine()
            .out
            .starts_with("+ads -ux.mobile  in this clone")
    );

    for (name, address) in [
        ("one", "https://github.com/acme/app.git"),
        ("two", "git@github.com:acme/app.git"),
        ("other", "https://github.com/acme/other.git"),
    ] {
        repo.git(&["-C", name, "remote", "set-url", "origin", address]).fine();
    }
    let shared = repo.path("acme-app");
    let mut global = repo.read("gitconfig");
    for address in ["https://github.com/acme/app.git", "git@github.com:acme/app.git"] {
        let path = shared.to_str().unwrap().replace('\\', "/");
        global += &format!("[includeIf \"hasconfig:remote.*.url:{address}\"]\n\tpath = {path}\n");
    }
    repo.write("gitconfig", &global);
    repo.write("acme-app", "[hark]\n\tteams = -ux.mobile\n");
    assert!(
        at(&two, "teams show")
            .fine()
            .out
            .starts_with("-ux.mobile  in git's config")
    );
    assert!(at(&other, "teams show").fine().out.starts_with("only the teams"));
    assert!(
        at(&one, "teams show")
            .fine()
            .out
            .starts_with("+ads -ux.mobile  in this clone")
    );
    let said = at(&one, "teams show --clear").fine().out;
    assert!(
        said.starts_with("-ux.mobile  in git's config") && said.contains("teams show none"),
        "{said}"
    );
    assert!(
        at(&one, "teams show none")
            .fine()
            .out
            .starts_with("only the teams you're in, in this clone")
    );
    assert_eq!(repo.read("gitconfig"), global);
}
