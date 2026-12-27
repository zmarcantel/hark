//! How everything looks: each screen of the terminal UI, and what the commands print, against the ones in
//! tests/looks/, which were looked over by eye. After a change that's meant to show, `LOOKS=new cargo test
//! --test looks` draws them again, and the difference is there in git to be read.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;
#[path = "common/screen.rs"]
#[allow(dead_code)] // each test needs some of it
mod screen;

use std::{fmt::Write as _, fs, path::Path, sync::Arc};

use common::Repo;
use hark_core::{change::workspace::Loaded, config::Env};
use hark_tui::{App, DARK, LIGHT, Theme};
use jiff::civil::date;
use ratatui::style::Style;
use screen::Screen;

/// A little of everything.
fn plan() -> Repo {
    let repo = Repo::new();
    repo.write(
        ".plan/people.yml",
        "ana: {name: Ana Ortiz, emails: [ana@example.com], username: {github: ana}}\nben: {name: Ben}\n",
    );
    repo.write(
        "docs/design.md",
        "# Design\n\nThe *shape* of it.\n\n## Parts\n\n1. One\n2. Two\n   - under two\n\n> Quoted, **strongly**.\n\n\
         | Part | Cost |\n|---|---:|\n| Recorder | 3 |\n| Player, which is longer | 12 |\n\n```sh\nmake it\n```\n\n## Ends\n\nAt ~~last~~ `x`.\n",
    );
    let links = |to: &[&str]| {
        format!(
            "\n## Links\n\n- Requires: {}\n",
            to.iter()
                .map(|i| format!("[{i}]({i}-x.md)"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let item =
        |id: &str, title: &str, front: &str, body: &str| drop(repo.item(id, &format!("title: {title}\n{front}"), body));
    item(
        "T00001",
        "Record",
        "kind: milestone\nstatus: in-progress\nowner: ana\ndue: 2026-12-18",
        "\nMake a [design](../../../docs/design.md#parts).\n",
    );
    item(
        "T00002",
        "Read the dial",
        "kind: task\nstatus: done\nparent: T00001\nestimate: {total: 2d, remaining: 0h}\nstarted: 2026-12-01\nfinished: 2026-12-03",
        "",
    );
    item(
        "T00003",
        "Write it down",
        "kind: task\nstatus: in-progress\nparent: T00001\nlabels: [ink, paper]\nestimate: {total: 3d, remaining: 1d4h}\nassignees: [ana]\nwatchers: [ben]\nstarted: 2026-12-14\ndue: 2026-12-15",
        "\nNeatly, as @ben asked.\n\n- [x] Find a pen\n- [ ] Find paper\n\n## Notes\n\nNone.\n",
    );
    item(
        "T00004",
        "Check what was written",
        "kind: task\nstatus: todo\nparent: T00001\nlabels: [ink]\nrequires:\n  - T00003\n  - T00005\nestimate: {total: 1d}\nassignees: [ana, ben]",
        &links(&["T00003", "T00005"]),
    );
    item(
        "T00005",
        "Which ink?",
        "kind: decision\nstatus: todo\nparent: T00001\nowner: ben",
        "\nBlack or blue.\n\n## Outcome\n",
    );
    item(
        "T00006",
        "Play",
        "kind: milestone\nstatus: todo\nrequires:\n  - T00001",
        &links(&["T00001"]),
    );
    item(
        "T00007",
        "Read it aloud",
        "kind: task\nstatus: todo\nparent: T00006\nestimate: {total: 1w}",
        "",
    );
    item(
        "T00008",
        "Sing it",
        "kind: task\nstatus: dropped\nparent: T00006",
        "\nDropped on 2026-12-02: nobody can\n",
    );
    item(
        "T00009",
        "Tidy the desk, the shelf behind it, the floor, and whatever else is found to be lying about",
        "kind: task\nstatus: todo\nlabels: [paper]",
        "",
    );
    item(
        "T0000A",
        "How loud?",
        "kind: decision\nstatus: done\nparent: T00001\nfinished: 2026-12-04",
        "\n## Outcome\n\nVery.\n",
    );
    let old = repo.item(
        "T0000B",
        "title: Find a desk\nkind: task\nstatus: done\nfinished: 2026-11-01",
        "",
    );
    fs::create_dir_all(repo.path(".plan/archive/000")).unwrap();
    fs::rename(repo.path(&old), repo.path(".plan/archive/000/T0000B-x.md")).unwrap();
    repo
}

/// Compare with the one that's kept, or keep this.
fn look(name: &str, found: &str, wrong: &mut Vec<String>) {
    let kept = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/looks")
        .join(format!("{name}.txt"));
    if std::env::var("LOOKS").is_ok_and(|v| v == "new") {
        fs::create_dir_all(kept.parent().unwrap()).unwrap();
        fs::write(&kept, found).unwrap();
        return;
    }
    let want = fs::read_to_string(&kept).unwrap_or_default();
    if want != found {
        let lines = want
            .lines()
            .zip(found.lines())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .take(6);
        let lines: String = lines
            .map(|(n, (a, b))| format!("  {}\n  - {a}\n  + {b}\n", n + 1))
            .collect();
        wrong.push(format!(
            "{name} ({} lines, and now {}):\n{lines}",
            want.lines().count(),
            found.lines().count()
        ));
    }
}

#[track_caller]
fn none_changed(wrong: &[String]) {
    assert!(
        wrong.is_empty(),
        "if it's meant, LOOKS=new draws them again\n{}",
        wrong.join("\n")
    );
}

/// The text, and beneath it how each character looks: a letter for each look, and what they are.
fn drawn(s: &Screen, theme: &Theme) -> String {
    let names = format!("{theme:?}");
    let name = |color: &str| {
        names
            .split([',', '{', '}'])
            .find_map(|p| p.split_once(": ").filter(|(_, c)| *c == color))
            .map_or(color.to_owned(), |(n, _)| n.trim().to_owned())
    };
    let mut looks: Vec<Style> = Vec::new();
    let mut out = s.text() + "\n\n";
    for y in 0..s.buffer.area.height {
        let row = (0..s.buffer.area.width).map(|x| {
            let style = s.buffer[(x, y)].style();
            let n = looks.iter().position(|l| *l == style).unwrap_or_else(|| {
                looks.push(style);
                looks.len() - 1
            });
            char::from(b".abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"[n])
        });
        out.push_str(row.collect::<String>().trim_end_matches('.'));
        out.push('\n');
    }
    for (n, style) in looks.iter().enumerate() {
        let color = |c: Option<ratatui::style::Color>| c.map_or("-".to_owned(), |c| name(&format!("{c:?}")));
        let _ = writeln!(
            out,
            "{} {} on {} {:?}",
            char::from(b".abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"[n]),
            color(style.fg),
            color(style.bg),
            style.add_modifier
        );
    }
    if let Some(at) = s.typing {
        let _ = writeln!(out, "typing at {}, {}", at.x, at.y);
    }
    out
}

#[test]
fn every_screen_looks_as_it_did() {
    let repo = plan();
    let env = Arc::new(Env {
        me: Some("ana".to_owned()),
        today: Some(date(2026, 12, 16)),
        ..Env::default()
    });
    let mut wrong = Vec::new();
    for (name, size, theme, keys) in [
        ("for-me", (100, 26), DARK, "1"),
        ("now", (100, 26), DARK, "2"),
        ("now-light", (100, 26), LIGHT, "2 down"),
        ("now-narrow", (46, 20), DARK, "2"),
        ("outline", (100, 26), DARK, "3 down down"),
        ("outline-open", (100, 26), DARK, "3 ."),
        ("browse", (100, 26), DARK, "4 down"),
        ("stack", (100, 26), DARK, "g k down"),
        ("waiting", (100, 26), DARK, "5 down"),
        ("pages", (100, 26), DARK, "2 g down"),
        ("standup", (100, 40), DARK, "g s down"),
        ("standup-narrow", (46, 24), LIGHT, "g s"),
        ("catchup", (100, 30), DARK, "g c"),
        ("gantt", (100, 26), DARK, "6 down"),
        ("gantt-light", (100, 26), LIGHT, "6"),
        ("decisions", (100, 26), DARK, "7 down"),
        ("coverage", (100, 26), DARK, "g v down down"),
        ("item", (100, 30), DARK, ": 3 enter"),
        ("item-side", (100, 30), DARK, ": 4 enter tab down"),
        ("item-light", (100, 30), LIGHT, ": 3 enter"),
        ("item-narrow", (46, 24), DARK, ": 4 enter"),
        ("needs", (100, 26), DARK, ": 7 enter ["),
        ("document", (100, 34), DARK, "g v down down enter c"),
        (
            "editor",
            (100, 26),
            DARK,
            ": 3 enter e down down down shift+right shift+right",
        ),
        ("new-item", (100, 30), DARK, "3 n"),
        ("new-item-used", (100, 30), DARK, "3 n A space b tab right"),
        ("status", (100, 26), DARK, ": 3 enter s"),
        ("assign", (100, 26), DARK, ": 3 enter a"),
        ("search", (100, 26), DARK, "/ i s :"),
        ("commands", (100, 26), DARK, "ctrl+p"),
        ("keys", (100, 34), DARK, "?"),
        ("problems", (100, 26), DARK, "!"),
        ("message", (100, 26), DARK, "3 u"),
    ] {
        let mut s = Screen::started(App::new(Loaded::load(&repo.plan(), &env), theme, None, None), size);
        s.press(keys);
        look(&format!("screen/{name}"), &drawn(&s, &theme), &mut wrong);
    }
    repo.write(
        ".plan/teams.yml",
        "scribes:\n  leads: [ana]\nscribes.ink:\n  members: [ana, ben]\nreaders:\n  members: [ben]\n",
    );
    for (name, keys) in [
        ("team", "3 T"),
        ("team-shown", "3 T down down down down enter"),
        (
            "team-form",
            "3 ctrl+p E d i t space a space t e a m enter i n k tab enter",
        ),
        ("team-item", ": 3 enter o end"),
    ] {
        let mut s = Screen::started(App::new(Loaded::load(&repo.plan(), &env), DARK, None, None), (100, 30));
        s.press(keys);
        look(&format!("screen/{name}"), &drawn(&s, &DARK), &mut wrong);
    }
    none_changed(&wrong);
}

/// What a command prints, with its colours as `‹…›`.
#[test]
fn everything_printed_looks_as_it_did() {
    let repo = plan();
    std::fs::remove_file(repo.path(".plan/config.yml")).unwrap(); // its place would be in what `config` says
    let mut wrong = Vec::new();
    for line in [
        "list",
        "list --all",
        "list T1 --depth 1",
        "list --where is:open",
        "next",
        "next --all",
        "show T3",
        "show T4",
        "show T1",
        "show T5",
        "show TA",
        "show TB",
        "search ink",
        "search nothing-like-it",
        "list --where kind:decision",
        "people",
        "check",
        "standup --since TEN_DAYS_AGO", // a date counted from today, so that the header says the same
        "list --format json",
        "show T4 --format json",
        "config",
        "nonsense",
        "list --where assignee:me",
        "graph T1",
        "graph T1 --format dot",
    ] {
        let today = jiff::Timestamp::now()
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .date();
        let ten_days_ago = (today - jiff::Span::new().days(10)).to_string();
        let args: Vec<&str> = line
            .split(' ')
            .map(|a| if a == "TEN_DAYS_AGO" { ten_days_ago.as_str() } else { a })
            .collect();
        let did = repo
            .hark(&args)
            .env("FORCE_COLOR", "1")
            .env("HARK_ME", "ana")
            .env("COLUMNS", "100")
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8(did.stdout).unwrap(),
            String::from_utf8(did.stderr).unwrap()
        );
        let text = text.replace("\x1b[", "‹");
        // A forecast is counted from the day it is, which only the program itself can say.
        let mut parts = text.split("likely done ");
        let mut text = parts.next().unwrap().to_owned();
        for part in parts {
            let _ = write!(text, "likely done DAY{}", part.get("2026-12-16".len()..).unwrap());
        }
        let text: String = text
            .split('‹')
            .enumerate()
            .map(|(n, p)| {
                if n == 0 {
                    p.to_owned()
                } else {
                    format!("‹{}", p.replacen('m', "›", 1))
                }
            })
            .collect();
        look(
            &format!("printed/{}", line.replace([' ', ':'], "_")),
            &format!("exit {}\n{text}", did.status.code().unwrap()),
            &mut wrong,
        );
    }
    none_changed(&wrong);
}
