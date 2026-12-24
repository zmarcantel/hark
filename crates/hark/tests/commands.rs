//! The command line's own manners: mistakes, pictures, and what it does in odd places.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{fs, process::Stdio};

use common::Repo;

#[test]
fn a_mistake_in_a_command_takes_one_line() {
    let repo = Repo::new();
    for (args, said) in [
        (&["show"][..], "ITEM"),
        (&["shwo"], "a similar subcommand exists: 'show'"),
        (&["list", "--depth", "0"], "1 is the top level alone"),
        (&["list", "--format", "xml"], "text, json"),
        (&[], "opens the TUI only in a terminal"),
        (&["tui"], "the TUI needs a terminal"),
        (&["t00001"], "`hark show T00001` prints it"),
    ] {
        let did = repo.run(args);
        assert_eq!(
            (did.code, did.out.as_str(), did.err.lines().count()),
            (2, "", 1),
            "{args:?}: {did:?}"
        );
        assert!(
            did.err.starts_with("error: ") && did.err.contains(said) && did.err.contains("--help"),
            "{args:?}: {did:?}"
        );
    }
}

/// A word with a space in it is a value, though it starts with a hyphen: it can't be an option.
#[test]
fn a_value_may_start_with_a_hyphen() {
    let repo = Repo::new();
    repo.task("T00001");
    repo.task("T00002");
    repo.run(&["status", "in-progress", "T00002"]).fine();
    let listed = repo.run(&["list", "--where", "-is:ready kind:task"]).fine().out;
    assert!(listed.contains("T00002") && !listed.contains("T00001"), "{listed}");
    repo.run(&["title", "T00001", "-5 degrees", "--dry-run"]).fine();
    repo.run(&["title", "T00001", "-5 degrees"]).fine();
    repo.run(&["new", "- dashed", "--label", "cold"]).fine();
    let listed = repo.run(&["list", "--where", "label:cold"]).fine().out;
    assert!(listed.contains("- dashed"), "{listed}");
    repo.run(&["drop", "- not now", "T00001"]).fine();
    let file = repo.run(&["show", "T00001", "--format", "json"]).fine().out;
    let text = fs::read_to_string(repo.path(".plan/tasks/000/T00001-x.md")).unwrap();
    assert!(
        file.contains("-5 degrees") && text.contains("- not now"),
        "{file} {text}"
    );
    assert_eq!(repo.run(&["title", "T00002", "--dryrun"]).code, 2);
}

#[test]
fn a_huge_graph_warns_and_colours_are_yours() {
    let repo = Repo::new();
    (1..=301).for_each(|n| drop(repo.task(&format!("T{n:05X}"))));
    repo.write(
        ".plan/config.yml",
        "graph:\n  font: Inter\n  colors:\n    light: {ready: {fill: '#123456'}}\n",
    );
    let did = repo.run(&["graph", "-o", "g.mmd"]).fine();
    assert!(
        did.err.contains("301 items, too many to read") && did.out.contains("wrote g.mmd: 301 items, mermaid"),
        "{did:?}"
    );
    let text = repo.read("g.mmd");
    assert!(
        text.contains(r#""fontFamily":"Inter""#) && text.contains("fill:#123456"),
        "{text}"
    );
    assert_eq!(repo.run(&["graph", "T00001"]).fine().err, "");
}

#[test]
fn a_reader_that_stops_early_is_no_error() {
    let repo = Repo::new();
    (1..=900).for_each(|n| drop(repo.task(&format!("T{n:05X}"))));
    let mut running = repo
        .hark(&["list", "--all"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(running.stdout.take());
    let done = running.wait_with_output().unwrap();
    assert!(done.status.success() && done.stderr.is_empty(), "{done:?}");
}

#[test]
fn the_directory_can_go_anywhere_and_nowhere_is_said() {
    let repo = Repo::new();
    repo.task("T00001");
    let plan = repo.plan();
    let plan = plan.to_str().unwrap();
    for args in [["--dir", plan, "check"], ["check", "--dir", plan]] {
        assert!(repo.run(&args).fine().out.starts_with("ok: 1 task"));
    }
    fs::create_dir(repo.path("deep")).unwrap();
    let done = repo.hark(&["check"]).current_dir(repo.path("deep")).output().unwrap();
    assert!(done.status.success());
    let elsewhere = tempfile::tempdir().unwrap();
    let done = repo.hark(&["check"]).current_dir(elsewhere.path()).output().unwrap();
    assert!(!done.status.success() && String::from_utf8_lossy(&done.stderr).contains("hark init"));
}

/// The same checks as the real thing, without writing.
#[test]
fn a_dry_run_is_checked_like_the_real_one() {
    let repo = Repo::new();
    repo.task("T00001");
    repo.item(
        "T00002",
        "title: B\nkind: task\nstatus: todo\nrequires:\n  - T00001",
        "\n## Links\n\n- Requires:\n  - [T00001: Item T00001](T00001-x.md)\n",
    );
    let before = repo.files();
    for args in [
        &["require", "--on", "T00002", "T00001"][..],
        &["status", "done", "T00002"],
        &["archive", "T00001"],
    ] {
        repo.run(&[args, &["--dry-run"]].concat()).refused();
        repo.run(args).refused();
    }
    assert!(
        repo.run(&["title", "T00001", "New", "--update-links", "--dry-run"])
            .fine()
            .out
            .contains("+title: New")
    );
    assert_eq!(repo.files(), before);
}

/// A list of reasons is cut after ten, and says how many more there are only if there are more.
#[test]
fn a_long_refusal_is_cut() {
    for (children, more) in [(9, None), (10, Some("and 1 more")), (12, Some("and 3 more"))] {
        let repo = Repo::new();
        repo.item("T00001", "title: Top\nkind: milestone\nstatus: todo", "");
        (2..=children + 1).for_each(|n| {
            drop(repo.item(
                &format!("T{n:05X}"),
                "title: X\nkind: task\nstatus: todo\nparent: T00001",
                "",
            ))
        });
        let did = repo.run(&["archive", "T00001"]).refused();
        assert!(did.err.contains("can't archive T00001:"), "{did:?}");
        assert_eq!(did.err.matches(" is todo").count(), 10, "{did:?}");
        assert!(
            more.map_or(!did.err.contains("more"), |m| did.err.contains(m)),
            "{did:?}"
        );
    }
    // The same of an edit that breaks many things: finishing what many unfinished items are under.
    for (children, more) in [(10, None), (11, Some("and 1 more"))] {
        let repo = Repo::new();
        repo.item(
            "T00001",
            "title: Top\nkind: decision\nstatus: todo",
            "\n## Outcome\n\nYes.\n",
        );
        (2..=children + 1).for_each(|n| {
            let id = format!("T{n:05X}");
            repo.item(
                &id,
                "title: X\nkind: task\nstatus: done\nrequires: [T00001]",
                "\n## Links\n\n- Requires: [T00001: Top](T00001-x.md)\n",
            );
        });
        repo.item(
            "T00001",
            "title: Top\nkind: decision\nstatus: done",
            "\n## Outcome\n\nYes.\n",
        );
        let did = repo.run(&["status", "todo", "T00001"]).refused();
        assert!(did.err.matches("T00001").count() >= 10, "{did:?}");
        assert!(
            more.map_or(!did.err.contains(" more"), |m| did.err.contains(m)),
            "{did:?}"
        );
    }
}

/// An edit is refused for what it breaks, not for what was broken before it.
#[test]
fn an_old_error_stops_no_edit_elsewhere() {
    let repo = Repo::new();
    repo.task("T00001");
    repo.item("T00002", "title: Bad\nkind: task\nstatus: nonsense", "");
    repo.run(&["check"]).refused();
    repo.run(&["label", "add", "x", "T00001"]).fine();
    assert!(repo.read(".plan/tasks/000/T00001-x.md").contains("labels: [x]"));
}

#[test]
fn estimates_from_the_command_line() {
    let repo = Repo::new();
    let place = repo.item(
        "T00001",
        "title: A\nkind: task\nstatus: todo\nestimate: {total: 3d}",
        "",
    );
    let other = repo.item(
        "T00002",
        "title: B\nkind: task\nstatus: todo\nestimate: {total: 4d}",
        "",
    );
    repo.run(&["estimate", "--remaining", "1d", "T00001", "T00002"]).fine();
    assert!(
        repo.read(&place).contains("{total: 3d, remaining: 1d}")
            && repo.read(&other).contains("{total: 4d, remaining: 1d}")
    );
    repo.run(&["estimate", "4d", "T00001", "--remaining", "2d"]).fine();
    assert!(repo.read(&place).contains("{total: 4d, remaining: 2d}"));
    repo.run(&["estimate", "--remaining", "3h", "--where", "id:T00001"])
        .fine();
    assert!(repo.read(&place).contains("{total: 4d, remaining: 3h}"));
    repo.run(&["estimate", "none", "T00001"]).fine();
    repo.run(&["estimate", "--clear", "T00002"]).fine();
    assert!(!repo.read(&place).contains("estimate") && !repo.read(&other).contains("estimate"));
}

#[test]
fn a_dry_run_says_thats_what_it_was() {
    let repo = Repo::new();
    let place = repo.task("T00001");
    let before = repo.read(&place);
    let did = repo.run(&["label", "add", "x", "T00001", "--dry-run"]).fine();
    assert!(
        did.out.contains("+labels: [x]") && did.out.contains("dry run: nothing written"),
        "{did:?}"
    );
    assert_eq!(repo.read(&place), before);
}

#[test]
fn check_says_whats_wrong_in_a_file_and_where() {
    let repo = Repo::new();
    for (front, wrong) in [
        ("title: \"a\\nb\"\nkind: task\nstatus: todo", "'title' must be one line"),
        (
            "title: A\nkind: task\nstatus: todo\nrequires: [nonsense]",
            "requires entry 'nonsense' is not an id, like T0002A",
        ),
        ("title: A\nkind: task\nstatus: todo\nlabels: [a", "(line 7, column 1)"),
        // The value starts at the ninth column.
        ("title: A\nkind: task\nstatus: !!set x", "column 9)"),
    ] {
        repo.item("T00001", front, "");
        let did = repo.run(&["check"]).refused();
        assert!((did.out.clone() + &did.err).contains(wrong), "{wrong}: {did:?}");
    }
}

/// Some editors start a file with a mark of its byte order.
#[test]
fn a_file_with_a_byte_order_mark_is_edited() {
    let repo = Repo::new();
    let place = repo.task("T00001");
    repo.write(&place, &format!("\u{feff}{}", repo.read(&place)));
    repo.run(&["label", "add", "x", "T00001"]).fine();
    assert!(repo.read(&place).contains("labels: [x]"));
    repo.run(&["check"]).fine();
}

/// While files move, each is where it was or where it's going: a reader never finds it in neither place.
#[test]
fn whats_moving_is_always_somewhere() {
    let repo = Repo::with_git();
    for n in 1..=200 {
        repo.item(&format!("T{n:05X}"), "title: X\nkind: task\nstatus: done", "");
    }
    let mut running = repo
        .hark(&["archive"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let paths: Vec<_> = (1..=200).map(|n| format!("000/T{n:05X}-x.md")).collect();
    let mut looked = 0;
    while running.try_wait().unwrap().is_none() {
        for path in &paths {
            // In this order: if it has gone from here, it was there already.
            assert!(
                repo.path(&format!(".plan/tasks/{path}")).exists()
                    || repo.path(&format!(".plan/archive/{path}")).exists(),
                "{path} is nowhere"
            );
            looked += 1;
        }
    }
    assert!(running.wait().unwrap().success() && looked > 0);
    assert!(paths.iter().all(|p| repo.path(&format!(".plan/archive/{p}")).exists()));
}

#[test]
fn a_graph_shows_what_is_outside_it() {
    let repo = Repo::new();
    repo.item("T00001", "title: Top\nkind: milestone\nstatus: todo", "");
    let links = "\n## Links\n\n- Requires: [T00003: Open](T00003-x.md), [T00004: Over](T00004-x.md)\n";
    repo.item(
        "T00002",
        "title: In\nkind: task\nstatus: todo\nparent: T00001\nrequires: [T00003, T00004]",
        links,
    );
    repo.item("T00003", "title: Open\nkind: task\nstatus: todo", "");
    repo.item("T00004", "title: Over\nkind: task\nstatus: done", "");
    let drawn = |args: &[&str]| repo.run(&[&["graph", "T00001", "--detail"], args].concat()).fine().out;
    let open = drawn(&[]);
    assert!(
        open.contains("subgraph T00001[\"T00001: Top\"]\n") && open.contains("T00003 --> T00002"),
        "{open}"
    );
    assert!(!open.contains("T00004"), "a finished requirement is met: {open}");
    assert!(drawn(&["--all"]).contains("T00004 --> T00002"));
    let dot = drawn(&["--format", "dot"]);
    assert!(
        dot.contains("subgraph cluster_T00001 {") && dot.contains("T00003 -> T00002"),
        "{dot}"
    );
    assert_eq!(dot.matches('{').count(), dot.matches('}').count(), "{dot}");
}

#[test]
fn since_groups_by_milestone_and_keeps_to_a_person() {
    let repo = Repo::with_git();
    repo.write(".plan/people.yml", "ana:\n  name: Ana\nbo:\n  name: Bo\n");
    repo.commit("Start");
    repo.item("T00001", "title: Release\nkind: milestone\nstatus: todo", "");
    repo.item(
        "T00002",
        "title: Shared\nkind: task\nstatus: todo\nparent: T00001\nassignees: [ana, bo]",
        "",
    );
    repo.item("T00003", "title: Loose\nkind: task\nstatus: todo\nwatchers: [bo]", "");
    repo.item("T00004", "title: Nobodys\nkind: task\nstatus: todo", "");
    repo.commit("Items");
    let all = repo.run(&["since", "HEAD~1"]).fine().out;
    let places = [
        "T00001 Release (2)",
        "T00002  Shared",
        "Under no milestone (2)",
        "T00003  Loose",
    ]
    .map(|s| all.find(s));
    assert!(places.iter().all(Option::is_some) && places.is_sorted(), "{all}");
    let anas = repo.run(&["since", "HEAD~1", "--for", "ana"]).fine().out;
    assert!(
        anas.contains("Shared") && !anas.contains("Loose") && !anas.contains("Nobodys"),
        "{anas}"
    );
    let bos = repo.run(&["since", "HEAD~1", "--for", "bo"]).fine().out;
    assert!(
        bos.contains("Shared") && bos.contains("Loose") && !bos.contains("Nobodys"),
        "{bos}"
    );
}

#[test]
fn json_says_what_blocks_each_item() {
    let repo = Repo::new();
    let links = "\n## Links\n\n- Requires: [T00001: One](T00001-x.md)\n";
    repo.item("T00001", "title: One\nkind: task\nstatus: in-progress", "");
    repo.item(
        "T00002",
        "title: Two\nkind: task\nstatus: todo\nrequires: [T00001]",
        links,
    );
    repo.item(
        "T00003",
        "title: Three\nkind: task\nstatus: in-progress\nrequires: [T00001]",
        links,
    );
    let of = |id: &str| -> serde_json::Value {
        serde_json::from_str(&repo.run(&["show", id, "--format", "json"]).fine().out).unwrap()
    };
    assert_eq!(of("T00002")["blocked_by"], serde_json::json!(["T00001"]));
    assert_eq!(
        of("T00003")["blocked_by"],
        serde_json::json!([]),
        "it's begun, so nothing holds it up"
    );
    assert_eq!(
        (&of("T00002")["ready"], &of("T00001")["ready"]),
        (&false.into(), &false.into())
    );
}

/// `--me` asks for it, so it can't be let pass; without it, the plan is started all the same.
#[test]
fn init_with_an_address_that_gives_no_handle() {
    for (args, works) in [(&["init", "--yes"][..], true), (&["init", "--yes", "--me"], false)] {
        let repo = Repo::with_git();
        std::fs::remove_dir_all(repo.plan()).unwrap();
        repo.git(&["config", "user.email", "me@example.com"]);
        repo.git(&["config", "user.name", "Me"]); // which means whoever is asking, so it's no one's handle
        let did = repo.run(args);
        assert_eq!(did.out.contains("people add --me"), works, "{did:?}");
        assert_eq!(
            (did.code == 0, repo.plan().join("config.yml").exists()),
            (works, works),
            "{args:?}: {did:?}"
        );
    }
}

/// Times are kept in UTC, by git too, and shown in the zone of whoever looks: their computer's, unless their
/// own config names one. The plan's config can't say it for everyone.
#[test]
fn times_are_shown_in_your_zone() {
    let repo = Repo::with_git();
    let place = repo.task("T00001");
    let commit = |message: &str, at: &str| {
        repo.git(&["add", "-A"]);
        let mut commit = repo.command("git");
        commit
            .args(["commit", "-q", "--allow-empty", "-m", message])
            .env("GIT_COMMITTER_DATE", at)
            .env("GIT_AUTHOR_DATE", at);
        assert!(commit.status().unwrap().success());
    };
    commit("Plan", "2026-01-10T12:00:00+0000");
    repo.write(
        &place,
        &repo.read(&place).replace("title: Item T00001", "title: Renamed"),
    );
    commit("Late: T00001", "2026-01-12T04:30:00+0000"); // the evening of the 11th in Chicago
    let shown = |config: &str, args: &[&str]| {
        repo.write("mine.yml", config);
        let mut run = repo.hark(args);
        let did: common::Did = run
            .env("TZ", "America/Chicago")
            .env("HARK_CONFIG", repo.path("mine.yml"))
            .output()
            .unwrap()
            .into();
        did.fine().out
    };
    for args in [
        &["show", "T00001"][..],
        &["show", "T00001", "--format", "json"],
        &["since", "2026-01-11", "--format", "json"],
    ] {
        let (there, named) = (shown("", args), shown("timezone: UTC\n", args));
        assert!(
            there.contains("2026-01-11") && !there.contains("2026-01-12"),
            "{args:?}: {there}"
        );
        assert!(named.contains("2026-01-12"), "{args:?}: {named}");
    }
    // A day starts where you are: the 12th has that commit in it only in UTC.
    assert!(!shown("", &["since", "2026-01-12"]).contains("Renamed"));
    assert!(shown("timezone: UTC\n", &["since", "2026-01-12"]).contains("Renamed"));

    repo.write("mine.yml", "timezone: Mars/Olympus\n");
    let did: common::Did = repo
        .hark(&["check"])
        .env("HARK_CONFIG", repo.path("mine.yml"))
        .output()
        .unwrap()
        .into();
    assert!((did.out + &did.err).contains("must be a time zone's name"));
    repo.write(".plan/config.yml", "timezone: UTC\n");
    let did = repo.run(&["check"]);
    assert!((did.out + &did.err).contains("timezone"));
}

/// What a day and a week are is the plan's to say, for everyone who works on it.
#[test]
fn the_work_week_is_the_plans() {
    let repo = Repo::with_git();
    repo.item("T00001", "title: Area\nkind: milestone\nstatus: todo", "");
    let place = repo.item(
        "T00002",
        "title: A\nkind: task\nstatus: todo\nparent: T00001\nestimate: {total: 1w}",
        "",
    );
    repo.item(
        "T00003",
        "title: B\nkind: task\nstatus: todo\nparent: T00001\nestimate: {total: 2d}",
        "",
    );
    let hours = || {
        let said: serde_json::Value =
            serde_json::from_str(&repo.run(&["show", "T00001", "--format", "json"]).fine().out).unwrap();
        said.pointer("/children_estimate/total_hours")
            .unwrap()
            .as_f64()
            .unwrap()
    };
    let found = |query: &str| repo.run(&["list", "--where", query]).fine().out;
    assert_eq!(hours(), 56.0);
    assert!(!found("estimate:>=1w").contains("T00003"));

    // Four days of six hours: read from the same files, which were cached as they're written.
    repo.write(
        ".plan/config.yml",
        "work: {hours_per_day: 6, days: [mon, tue, wed, thu]}\n",
    );
    assert_eq!(hours(), 36.0);
    assert!(repo.run(&["show", "T00001"]).fine().out.contains("1w2d left of 1w2d"));
    assert!(found("estimate:24h").contains("T00002") && found("estimate:12h").contains("T00003"));
    repo.run(&["estimate", "5d", "T00002"]).fine();
    assert!(repo.read(&place).contains("total: 1w1d"), "{}", repo.read(&place));

    for (bad, why) in [
        ("hours_per_day: 0", "above 0"),
        ("hours_per_day: 25", "no more than 24"),
        ("days: []", "list the days"),
        ("days: [monday]", "list the days"),
    ] {
        repo.write(".plan/config.yml", &format!("work: {{{bad}}}\n"));
        let did = repo.run(&["check"]);
        assert!((did.out + &did.err).contains(why), "{bad}");
    }
    // Not one person's to change.
    repo.write(".plan/config.yml", "{}\n");
    repo.write("mine.yml", "work: {hours_per_day: 4}\n");
    let mine = |args: &[&str]| -> common::Did {
        repo.hark(args)
            .env("HARK_CONFIG", repo.path("mine.yml"))
            .output()
            .unwrap()
            .into()
    };
    assert!(mine(&["show", "T00001"]).out.contains("1w3d left of 1w3d")); // 1w1d, as it's written, and 2d
    let did = mine(&["check"]);
    assert!((did.out + &did.err).contains("work.hours_per_day"));
}

/// With everything under an item finished and none of it estimated, there's nothing to roll up: `show`
/// said `children:` and then nothing.
#[test]
fn a_rollup_with_nothing_to_say_isnt_shown() {
    let repo = Repo::new();
    repo.run(&["new", "Parent"]).fine();
    repo.run(&["new", "Child", "--parent", "1"]).fine();
    assert!(
        repo.run(&["show", "1"])
            .fine()
            .out
            .contains("children: 1 item not estimated")
    );
    repo.run(&["status", "done", "2"]).fine();
    let said = repo.run(&["show", "1"]).fine().out;
    assert!(!said.contains("children:"), "{said}");
}

/// `hark-tasks`, which `uvx hark-tasks` runs, is `hark` by another name: also through a link to it, as `uv tool
/// install` makes.
#[test]
fn the_packages_own_command_runs_hark() {
    let repo = Repo::with_git();
    repo.task("T00001");
    let tasks = std::path::Path::new(env!("CARGO_BIN_EXE_hark-tasks"));
    let link = repo.path("linked");
    #[cfg(unix)]
    std::os::unix::fs::symlink(tasks, &link).unwrap();
    for program in [tasks, &link].into_iter().filter(|p| p.exists()) {
        for args in [
            &["show", "T1"][..],
            &["show", "T9"],
            &["--version"],
            &["new", "Two  words", "--dry-run"],
        ] {
            let did: common::Did = repo.command(program).args(args).output().unwrap().into();
            let want = repo.run(args);
            assert_eq!((did.code, did.err), (want.code, want.err), "{program:?} {args:?}");
            assert_eq!(did.out, want.out, "{program:?} {args:?}");
        }
    }
    // With no hark beside it, it says so.
    let alone = repo.path("alone");
    std::fs::copy(tasks, &alone).unwrap();
    let did: common::Did = repo.command(&alone).output().unwrap().into();
    assert!(
        did.code == 1 && did.err.contains("can't run hark: it isn't beside"),
        "{did:?}"
    );
}

/// What an item says is where one person leaves word for the next.
#[test]
fn show_gives_an_items_text() {
    let repo = Repo::new();
    repo.task("T00001");
    let place = ".plan/tasks/000/T00001-x.md";
    let bare = repo.run(&["show", "T1"]).fine().out;
    assert!(!bare.contains("Text"), "{bare}");
    repo.write(
        place,
        &(repo.read(place) + "\nMind the *gap*.\n\n## Scope\n\n## Notes\n\n- One.\n"),
    );
    let said = repo.run(&["show", "T1"]).fine().out;
    assert!(
        said.ends_with("\nText\n│ Mind the *gap*.\n│ \n│ ## Notes\n│ \n│ - One.\n"),
        "{said}"
    );
}
