//! Where settings come from, which wins, and what's wrong with one.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::path::Path;

use common::{Did, Repo};

/// Run with a home directory of its own, and no `HARK_CONFIG`.
fn at_home(repo: &Repo, more: &[(&str, &Path)], args: &[&str]) -> Did {
    let mut run = repo.hark(args);
    run.env_remove("HARK_CONFIG").env("HOME", repo.path("home"));
    for (name, value) in more {
        run.env(name, value);
    }
    run.output().unwrap().into()
}

/// What `config` says of a setting: its value, and where that's from.
fn setting(did: &Did, name: &str) -> String {
    let line = did
        .out
        .lines()
        .find(|l| l.trim_start().starts_with(&format!("{name} ")))
        .unwrap_or_else(|| panic!("{name}: {did:?}"));
    line.trim_start().trim_start_matches(name).trim().to_owned()
}

#[test]
fn your_file_is_the_first_there_is() {
    let repo = Repo::new();
    std::fs::create_dir(repo.path("home")).unwrap();
    let xdg = repo.path("xdg");
    let days = |more: &[(&str, &Path)]| setting(&at_home(&repo, more, &["config"]), "branches.window_days");
    let none = at_home(&repo, &[], &["config"]).fine().out;
    assert!(none.contains("personal:   none"), "{none}");
    let order = [
        "~/.hark,",
        "~/.hark.yml,",
        "~/.hark.yaml,",
        "~/.config/hark.yml,",
        "~/.config/hark.yaml",
    ];
    assert!(order.map(|p| none.find(p).unwrap()).is_sorted(), "{none}");
    // Each is written before the one that comes first, which then wins.
    let files = [
        "home/.config/hark.yaml",
        "home/.config/hark.yml",
        "home/.hark.yaml",
        "home/.hark.yml",
        "home/.hark",
    ];
    for (n, file) in files.iter().enumerate() {
        repo.write(file, &format!("branches: {{window_days: {}}}\n", n + 1));
        assert!(
            days(&[]).starts_with(&format!("{}  (~/", n + 1)),
            "{file}: {}",
            days(&[])
        );
    }
    repo.write("xdg/hark.yml", "branches: {window_days: 70}\n");
    files
        .iter()
        .skip(2)
        .for_each(|f| std::fs::remove_file(repo.path(f)).unwrap());
    assert!(
        days(&[("XDG_CONFIG_HOME", &xdg)]).starts_with("70 "),
        "in place of ~/.config"
    );
    repo.write("named.yml", "branches: {window_days: 80}\n");
    assert!(days(&[("HARK_CONFIG", &repo.path("named.yml"))]).starts_with("80 "));
    repo.write("home/mine.yml", "branches: {window_days: 81}\n");
    assert!(days(&[("HARK_CONFIG", Path::new("~/mine.yml"))]).starts_with("81 "));
    assert!(
        days(&[("HARK_CONFIG", Path::new(""))]).starts_with("90 "),
        "which is none at all"
    );
}

#[test]
fn yours_wins_over_the_plans_where_its_yours_to_say() {
    let repo = Repo::new();
    repo.write(
        ".plan/config.yml",
        "stale_days: 20\nbranches:\n  window_days: 30\n  trailer: no\ngraph: {theme: dark}\nme: ana\n",
    );
    repo.write(
        "home/.hark",
        "branches: {window_days: 40}\nstale_days: 2\ntui: {hide_done: yes}\n",
    );
    let did = at_home(&repo, &[], &["config", "--stale-days", "5"]).fine();
    for (name, want) in [
        ("stale_days", "5  (command line; repository)"),
        ("branches.window_days", "40  (~/.hark; either)"),
        ("branches.trailer", "false  ("),
        ("graph.theme", "dark  ("),
        ("tui.hide_done", "true  (~/.hark; personal)"),
        ("me", "unset  (default; personal)"),
        ("gantt.workers", "assigned  (default; either)"),
    ] {
        assert!(setting(&did, name).starts_with(want), "{name}: {}", setting(&did, name));
    }
    assert!(
        setting(&at_home(&repo, &[], &["config"]), "stale_days").starts_with("20  ("),
        "which isn't yours to set"
    );
    // Each is told of, the plan's as an error for all and yours as a warning for you.
    let did = at_home(&repo, &[], &["check"]);
    assert_eq!(did.code, 1);
    assert!(
        did.out.contains("error: config.yml: ") && did.out.contains("your personal file"),
        "{did:?}"
    );
    assert!(
        did.out.contains("warning: ")
            && did.out.contains("stale_days")
            && did.out.contains("the repository's .plan/config.yml"),
        "{did:?}"
    );
}

#[test]
fn a_bad_setting_is_said_and_the_default_stands() {
    let repo = Repo::new();
    repo.task("T00001");
    for (file, name, said) in [
        ("stale_days: 0", "stale_days", "must be a whole number above 0"),
        ("stale_days: -3", "stale_days", "must be a whole number above 0"),
        ("stale_days: soon", "stale_days", "must be a whole number above 0"),
        ("work: {hours_per_day: 24.5}", "work.hours_per_day", "no more than 24"),
        ("work: {hours_per_day: 0}", "work.hours_per_day", "above 0"),
        (
            "work: {days: [mon, monday]}",
            "work.days",
            "must list the days that are worked",
        ),
        ("work: {days: []}", "work.days", "must list the days that are worked"),
        ("gantt: {workers: some}", "gantt.workers", "or all"),
        (
            "branches: {trailer: perhaps}",
            "branches.trailer",
            "must be true or false",
        ),
        ("graph: {direction: RL}", "graph.direction", "must be one of TB, LR"),
        ("graph: {theme: blue}", "graph.theme", "must be one of light, dark"),
        (
            "graph: {renderer: dot}",
            "graph.renderer",
            "must be one of mermaid, graphviz, auto",
        ),
        ("graph: {font: 'a;b'}", "graph.font", "a font name"),
        ("trailers: []", "trailers", "must map trailer names to what they do"),
        (
            "trailers: {fixes it: done}",
            "trailers",
            "'fixes it' isn't a trailer name",
        ),
        ("trailers: {'--': done}", "trailers", "'--' isn't a trailer name"),
        (
            "trailers: {Reviewed-by: done}",
            "trailers",
            "Reviewed-by names a person, not an item",
        ),
        (
            "trailers: {fixes: dropped}",
            "trailers",
            "fixes: must be done, in-progress, handed-off, or null",
        ),
        (
            "branches: {pattern: '{me}/{slug}'}",
            "branches.pattern",
            "a branch name with {id} in it",
        ),
        (
            "branches: {pattern: '{who}/{id}-{a}'}",
            "branches.pattern",
            "{a} isn't something a branch name can hold",
        ),
        (
            "graph: {colors: {ready: {fill: '#fff'}}}",
            "graph.colors",
            "one set per theme: put ready under light: or dark:",
        ),
        ("graph: {colors: {sepia: {}}}", "graph.colors", "'sepia' isn't a theme"),
        (
            "graph: {colors: {dark: {lines: red}}}",
            "graph.colors",
            "dark.lines: a colour like '#3b82f6'",
        ),
        (
            "graph: {colors: {dark: {lines: '#12345'}}}",
            "graph.colors",
            "dark.lines: a colour",
        ),
        (
            "graph: {colors: {dark: {late: '#123'}}}",
            "graph.colors",
            "dark.'late' isn't something to colour",
        ),
        (
            "graph: {colors: {dark: {ready: {text: '#12g'}}}}",
            "graph.colors",
            "dark.ready.text: a colour",
        ),
        (
            "graph: {colors: {dark: {ready: {ink: '#123'}}}}",
            "graph.colors",
            "dark.ready.ink: must be one of fill, border, text",
        ),
        (
            "graph: {colors: {dark: {ready: '#123'}}}",
            "graph.colors",
            "dark.ready: any of fill, border, text",
        ),
    ] {
        repo.write(".plan/config.yml", &format!("{file}\n"));
        let did = repo.run(&["check"]);
        assert!(
            did.code == 1 && did.out.contains(name) && did.out.contains(said),
            "{file}: {did:?}"
        );
        let held = repo.run(&["config"]).fine();
        assert!(
            setting(&held, name).contains("(default;"),
            "{file}: {}",
            setting(&held, name)
        );
        assert!(held.out.contains(said), "{file}: {held:?}");
    }
    for fine in [
        "stale_days: 1",
        "work: {hours_per_day: 24}",
        "work: {hours_per_day: 7.5, days: [sun]}",
        "gantt: {workers: all}",
        "graph: {font: 4711 Sans-Two, colors: {light: {boxes: '#abc', done: {border: '#A1B2C3'}}}}",
        "trailers: {résout: done, see-also: ~, starts: in-progress}",
        "branches: {pattern: '{id}'}",
    ] {
        repo.write(".plan/config.yml", &format!("{fine}\n"));
        repo.run(&["check"]).fine();
    }
    repo.write(".plan/config.yml", "stale_dys: 3\n");
    let did = repo.run(&["check"]);
    assert!(
        did.code == 1
            && did
                .out
                .contains("unknown setting 'stale_dys'; did you mean stale_days?"),
        "{did:?}"
    );
}

#[test]
fn keys_are_yours_and_cant_clash() {
    let repo = Repo::new();
    let keys = |keys: &str, args: &[&str]| {
        repo.write("home/.hark", &format!("keys: {keys}\n"));
        at_home(&repo, &[], args).fine().out
    };
    let shown = keys("{watch: ctrl+w}", &["config", "--keys"]);
    let line = shown.lines().find(|l| l.trim_start().starts_with("watch ")).unwrap();
    assert!(line.contains("ctrl+w") && line.contains("(default "), "{shown}");
    assert_eq!(shown.matches("(default ").count(), 1, "{shown}");
    for (given, said) in [
        ("{watch: ''}", "watch: a key, like s, W, ctrl+e, or f2"),
        ("[watch]", "must map actions to keys"),
        ("{wotch: w}", "wotch isn't an action"),
        ("{watch: hyper+w}", "watch: there's no key hyper+w"),
        ("{watch: s}", "s is given to status and watch; only one will work"),
    ] {
        let out = keys(given, &["config"]);
        let problems = out
            .lines()
            .filter(|l| l.starts_with("check: "))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(problems.contains(said), "{given}: {problems:?}");
    }
}

/// The settings as they'd be after a change are what decide whether it can be made, so the prefix of a plan
/// with ids can't be changed from under them.
#[test]
fn an_id_of_another_prefix_is_said_to_be_one() {
    let repo = Repo::new();
    repo.task("T00001");
    repo.run(&["check"]).fine();
    repo.write(".plan/config.yml", "id_prefix: ACE-\n");
    let did = repo.run(&["check"]).refused();
    assert!(
        did.out
            .contains("T00001-x.md: uses the prefix T, but id_prefix is ACE-"),
        "{did:?}"
    );
}
