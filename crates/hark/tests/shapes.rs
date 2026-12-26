//! No shape of a field is lost or misread: a sample plan with each shape of each field, against what's kept beside it,
//! and through every command that writes; made-up lists; merges of every pair of shapes; and plans that go back to an
//! older hark. A new shape goes in tests/sample/plan. `SAMPLE=new cargo test --test shapes` writes again what's
//! beside it, to be read in git.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use common::{Did, Repo};
use serde_json::Value;

/// The one whose lines end as Windows has them, which git might change if its file here did.
const WINDOWS: &str = "tasks/000/T00002-windows.md";

fn sample_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sample")
}

/// Every file under a directory, by its place there.
fn files(root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut todo = vec![root.to_owned()];
    while let Some(at) = todo.pop() {
        for entry in fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            let place = path.strip_prefix(root).unwrap().to_str().unwrap().to_owned();
            if path.is_dir() {
                todo.push(path);
            } else if !place.starts_with('.') && !place.contains("/.") {
                out.insert(place, fs::read_to_string(path).unwrap());
            }
        }
    }
    out
}

fn sample() -> Repo {
    let repo = Repo::new();
    for (place, text) in files(&sample_dir().join("plan")) {
        let text = if place == WINDOWS {
            text.replace('\n', "\r\n")
        } else {
            text
        };
        repo.write(&format!(".plan/{place}"), &text);
    }
    repo
}

fn json(repo: &Repo, args: &[&str]) -> Value {
    let did = repo.run(&[args, &["--format", "json"]].concat());
    serde_json::from_str(&did.out).unwrap_or_else(|e| panic!("{args:?}: {e}: {did:?}"))
}

#[test]
fn the_sample_means_what_is_kept_beside_it() {
    let repo = sample();
    let read = || {
        let items = json(&repo, &["list", "--all"]);
        let check = json(&repo, &["check"]);
        serde_json::to_string_pretty(&serde_json::json!({"items": items["items"], "check": check})).unwrap() + "\n"
    };
    let first = read(); // which gives each entry of `requires` its line
    assert_eq!(first, read(), "the layout says the same");
    let (meant, laid_out) = (sample_dir().join("meant.json"), sample_dir().join("laid-out"));
    let now = files(&repo.plan());
    if std::env::var_os("SAMPLE").is_some() {
        fs::write(&meant, &first).unwrap();
        for (place, text) in &now {
            let to = laid_out.join(place);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::write(to, text.replace('\r', "")).unwrap();
        }
    }
    assert_eq!(first, fs::read_to_string(meant).unwrap());
    let windows = &now[WINDOWS];
    assert_eq!(windows.matches('\n').count(), windows.matches("\r\n").count());
    let now: BTreeMap<String, String> = now.into_iter().map(|(p, t)| (p, t.replace('\r', ""))).collect();
    assert_eq!(now, files(&laid_out));
}

// -- each command that writes ----------------------------------------------------------------------

/// A file in its parts: each field of its front matter with all its lines, by name, and the body, as "".
fn parts(text: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let (mut at, mut fences) = (String::from("---"), 0);
    // A comment goes with what's after it, unless that's in the field before.
    let mut above = String::new();
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end();
        if fences < 2 && bare == "---" {
            fences += 1;
            at = if fences == 2 { String::new() } else { at };
            *out.entry(at.clone()).or_default() += &std::mem::take(&mut above);
            continue;
        }
        if fences == 1 && bare.starts_with('#') {
            above += line;
            continue;
        }
        if fences == 1 && !line.starts_with([' ', '-', ']', '}']) {
            at = bare.split(':').next().unwrap().to_owned();
        }
        let part = out.entry(at.clone()).or_default();
        *part += &std::mem::take(&mut above);
        *part += line;
    }
    out
}

/// What each may change of the item it's given, and "" for the body. Then whether it may change others, and what.
type Writes = (
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static str],
);
const WRITES: [Writes; 41] = [
    (
        &["status", "in-progress", "--no-claim"],
        &["status", "started", "finished", "duplicate"],
        &[],
    ),
    (
        &["status", "in-progress", "--assign", "ben"],
        &["status", "started", "finished", "duplicate", "assignees"],
        &[],
    ),
    (
        &["status", "todo"],
        &["status", "started", "finished", "duplicate"],
        &[],
    ),
    (
        &["status", "done"],
        &["status", "started", "finished", "duplicate"],
        &[],
    ),
    (
        &["status", "handed-off", "--assign", "ana", "--why", "to test"],
        &[
            "status",
            "started",
            "finished",
            "duplicate",
            "assignees",
            "watchers",
            "",
        ],
        &[],
    ),
    (&["title", "Other words"], &["title", ""], &[]),
    (&["title", "Other words", "--update-links"], &["title", ""], &[""]),
    (&["edit", "--section"], &[""], &[]), // with more given below
    (&["require", "--on", "T8"], &["requires", ""], &[]),
    (
        &["require", "--event", "x: y", "--expected", "2099-01-01"],
        &["requires"],
        &[],
    ),
    (
        &["require", "--event", "rain", "--expected", "2099-01-01"],
        &["requires"],
        &[],
    ),
    (
        &["require", "--hold", "embargo", "--until", "2099-01-01"],
        &["requires"],
        &[],
    ),
    (
        &["require", "--link", "github:acme/x#1", "--what", "x: y"],
        &["requires"],
        &[],
    ),
    (
        &["require", "--link", "paper:7", "--expected", "2099-01-01"],
        &["requires"],
        &[],
    ),
    (&["unrequire", "--on", "T7"], &["requires", ""], &[]),
    (&["unrequire", "--on", "T8"], &["requires", ""], &[]),
    (&["unrequire", "--event"], &["requires"], &[]),
    (&["unrequire", "--link"], &["requires"], &[]),
    (&["unrequire", "--hold", "embargo"], &["requires"], &[]),
    (&["move", "--to", "T5"], &["parent"], &[]),
    (&["move", "--top"], &["parent"], &[]),
    (&["drop", "why not"], &["status", "finished", ""], &[]),
    (
        &["drop", "--duplicate-of", "T4"],
        &["status", "finished", "duplicate", ""],
        &["requires", ""],
    ),
    (&["impact", "S"], &["impact"], &[]),
    (&["impact", "none"], &["impact"], &[]),
    (&["estimate", "3d", "--remaining", "1d"], &["estimate"], &[]),
    (&["estimate", "none"], &["estimate"], &[]),
    (&["due", "2099-03-01"], &["due"], &[]),
    (&["due", "none"], &["due"], &[]),
    (&["label", "add", "tui"], &["labels"], &[]),
    (&["label", "remove", "io"], &["labels"], &[]),
    (&["owner", "ben"], &["owner"], &[]),
    (&["owner", "none"], &["owner"], &[]),
    (&["assign", "add", "ben"], &["assignees"], &[]),
    (&["assign", "none"], &["assignees"], &[]),
    (&["assign", "--teams", "add", "ads"], &["teams"], &[]),
    (&["assign", "--teams", "remove", "ux"], &["teams"], &[]),
    (&["assign", "--teams", "none"], &["teams"], &[]),
    (&["watch", "add", "ana"], &["watchers"], &[]),
    (&["watch", "remove", "ben"], &["watchers"], &[]),
    (&["edit"], &[""], &[]), // with more given below
];

fn args_for<'a>(command: &[&'a str], id: &'a str) -> Vec<&'a str> {
    match command {
        ["edit", "--section"] => vec!["edit", id, "--section", "Notes", "--create"],
        ["edit"] => vec!["edit", id, "--append", "Notes", "--create"],
        ["unrequire", last @ ("--event" | "--link")] => vec!["unrequire", id, last], // or it'd be what's waited for
        _ => [command, &[id]].concat(),
    }
}

/// Every one of them, on every item of the sample. All that a command isn't about stays byte for byte, and one that's
/// refused leaves every file as it was.
#[test]
fn no_command_changes_what_it_isnt_about() {
    let start = sample();
    start.run(&["list"]).fine();
    let before = files(&start.plan());
    let refused = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|threads| {
        for some in WRITES.chunks(WRITES.len().div_ceil(8)) {
            let (before, refused) = (&before, &refused);
            threads.spawn(move || {
                let repo = Repo::new();
                for writes in some {
                    refused.fetch_add(on_each(&repo, before, writes), std::sync::atomic::Ordering::Relaxed);
                }
            });
        }
    });
    let refused = refused.into_inner();
    assert_eq!(
        refused, 57,
        "a change to the sample may change this; a change to hark that does is to be explained"
    );
}

/// One command on every item, in a plan that's put back before each. How many it was refused on.
fn on_each(repo: &Repo, before: &BTreeMap<String, String>, (command, own, others): &Writes) -> usize {
    let (mut wrote, mut refused) = (false, 0);
    for place in before.keys().filter(|p| p.starts_with("tasks/")) {
        let id = place.rsplit('/').next().unwrap().split('-').next().unwrap();
        let args = args_for(command, id);
        before
            .iter()
            .for_each(|(p, text)| repo.write(&format!(".plan/{p}"), text));
        let did = repo.given(&args, "Said.\n");
        let after = files(&repo.plan());
        if did.code != 0 {
            assert_eq!(after, *before, "{args:?}, refused: {}", did.err);
            refused += 1;
            continue;
        }
        assert!(before.keys().eq(after.keys()), "{args:?}");
        for (p, was) in before.iter().filter(|(p, was)| after[*p] != **was) {
            let is = &after[p];
            wrote = true;
            let may = if p == place { own } else { others };
            let (was_in, is_in) = (parts(was), parts(is));
            for part in was_in.keys().chain(is_in.keys()) {
                let same = was_in.get(part) == is_in.get(part);
                assert!(
                    same || may.contains(&part.as_str()),
                    "{args:?} changed '{part}' in {p}:\n{is}"
                );
            }
            if p == WINDOWS {
                assert_eq!(is.matches('\n').count(), is.matches("\r\n").count(), "{args:?}: {is:?}");
            }
            only_its_own_entries(&args, &was_in, &is_in);
        }
    }
    assert!(wrote, "{command:?} changed nothing");
    refused
}

/// In `requires`, no line goes but those of the entry that a command is about, and in a body, none but the ones that
/// follow from the front matter.
fn only_its_own_entries(args: &[&str], was: &BTreeMap<String, String>, is: &BTreeMap<String, String>) {
    let gone = |part: &str| -> Vec<String> {
        let left: Vec<&str> = is.get(part).map(|t| t.lines().collect()).unwrap_or_default();
        let had = was.get(part).map(String::as_str).unwrap_or_default().lines();
        had.filter(|l| !left.contains(l)).map(str::to_owned).collect()
    };
    let is_about = |line: &str| match args {
        ["unrequire", "--on", id, _] => {
            // With what's said above it, of T00008.
            let of = format!("T0000{}", &id[1..]);
            line.contains(&of)
                || line.starts_with("requires:")
                || *id == "T8" && (line == "-" || line.contains("# Two of them."))
        }
        ["unrequire", _, "--event"] => ["event:", "what:", "expected:", "# Ask ben.", "requires:"]
            .iter()
            .any(|w| line.contains(w)),
        ["unrequire", _, "--link"] => ["link:", "url:", "what:", "expected:", "# Moved", "requires:"]
            .iter()
            .any(|w| line.contains(w)),
        ["unrequire", "--hold", ..] => ["hold:", "why:", "until:", "# Legal", "# Ask again"]
            .iter()
            .any(|w| line.contains(w)),
        ["require", "--event" | "--link" | "--hold", ..] => {
            line.contains("expected:") || line.contains("until:") || line.starts_with("requires:")
        }
        ["require", ..] => line.starts_with("requires:"),
        ["drop", "--duplicate-of", ..] => line.contains(args[3]),
        _ => false,
    };
    for line in gone("requires") {
        assert!(is_about(&line), "{args:?} took out {line:?}");
    }
    for line in gone("") {
        // What the section said, which is replaced.
        let is_replaced = args.contains(&"--section") && (line == "- A note." || line.starts_with("- Dropped: "));
        let follows = is_replaced
            || args[0] == "title"
                && (line.starts_with("# T") || line.contains(&format!("[{}: ", args.last().unwrap())))
            || line.starts_with("- Requires:")
            || line.starts_with("## Links") && args[0] == "unrequire";
        assert!(follows, "{args:?} took out {line:?} of the text");
    }
}

/// What changes more than an item's own file, or another one. Each line that goes has to have one of the words, or be
/// in the file named last, which the command is of: everything that it says of others is there after.
type Rest = (&'static [&'static str], &'static [&'static str]);
const REST: [Rest; 21] = [
    (&["new", "Another", "--parent", "T1", "--requires", "T8"], &[]),
    (&["archive"], &["]("]), // its links lead elsewhere from there
    (&["unarchive", "T9"], &["]("]),
    (&["renumber", "T1", "--to", "T60"], &["T00001"]),
    (&["renumber", "T7", "--to", "T60"], &["T00007"]),
    (&["renumber", "T8", "--to", "T60"], &["T00008"]),
    (&["people", "add", "cy", "--name", "Cy"], &[]),
    (&["people", "edit", "ben", "--name", "Bo"], &["name: Ben"]),
    (
        &["people", "edit", "ben", "--email", "b@example.org"],
        &["- ben@example.com"],
    ),
    (&["people", "edit", "ben", "--left", "none"], &["left:"]),
    (&["people", "edit", "ben", "--rename", "bo"], &["ben"]),
    (&["people", "away", "2098-06-01", "ben"], &[]),
    (&["people", "remove", "ben"], &[]),
    (&["teams", "add", "web", "--member", "ana"], &[]),
    (&["teams", "edit", "ux", "--add-member", "ben"], &[]),
    (&["teams", "edit", "ux.mobile", "--rename", "ux.phone"], &["ux.mobile"]),
    (&["teams", "edit", "ux", "--rename", "design"], &["ux"]),
    (
        &["teams", "remove", "ux.mobile", "--into", "ux"],
        &["ux.mobile", "- ben", "members:", "was:", "- phones"],
    ),
    (&["teams", "remove", "ads"], &[]),
    (&["init", "--yes"], &[]),
    (&["branch", "T8", "--no-claim"], &[]),
];
/// What changes nothing in the plan. `tui` is a program of its own, with its own tests, and `hooks` is about git's.
const READS: [&str; 19] = [
    "check", "review", "index", "list", "search", "next", "show", "standup", "waiting", "catchup", "forecast",
    "report", "config", "mine", "workload", "since", "graph", "tui", "hooks",
];

/// So that a new one can't be left out.
#[test]
fn every_command_is_tried_or_only_reads() {
    let all: BTreeSet<String> = hark_cli::command()
        .get_subcommands()
        .map(|c| c.get_name().to_owned())
        .collect();
    let tried = WRITES
        .iter()
        .map(|w| w.0[0])
        .chain(REST.iter().map(|r| r.0[0]))
        .chain(READS);
    let tried: BTreeSet<String> = tried.map(str::to_owned).collect();
    assert_eq!(all, tried);
}

#[test]
fn what_changes_more_than_an_item_changes_only_lines_about_it() {
    let start = sample();
    start.run(&["list"]).fine();
    let before = files(&start.plan());
    let repo = Repo::with_git();
    // By the name of its file, wherever it is, and whatever its number.
    let slug = |place: &str| {
        let name = place.rsplit('/').next().unwrap();
        name.split_once('-').map_or(name, |(_, rest)| rest).to_owned()
    };
    let mut wrote = 0;
    for (args, about) in REST {
        fs::remove_dir_all(repo.plan()).unwrap();
        for (place, text) in &before {
            repo.write(&format!(".plan/{place}"), text);
        }
        let did = repo.run(args);
        let after = files(&repo.plan());
        if did.code != 0 {
            assert_eq!(after, before, "{args:?}, refused: {}", did.err);
            assert!(about.is_empty(), "{args:?}: {}", did.err);
            continue;
        }
        wrote += usize::from(after != before);
        let now: BTreeMap<String, &String> = after.iter().map(|(p, text)| (slug(p), text)).collect();
        for (place, was) in &before {
            let is = now.get(&slug(place)).unwrap_or_else(|| panic!("{args:?} lost {place}"));
            let mut left: Vec<&str> = is.split('\n').collect();
            for line in was.split('\n') {
                if let Some(at) = left.iter().position(|l| *l == line) {
                    left.remove(at);
                    continue;
                }
                assert!(
                    about.iter().any(|a| line.contains(a)),
                    "{args:?} took {line:?} out of {place}:\n{is}"
                );
            }
            // And nothing is said that has nothing to do with it.
            assert!(left.len() <= 8, "{args:?} put {left:?} in {place}");
        }
    }
    // All but `branch --no-claim` and the three that are refused.
    assert_eq!(wrote, REST.len() - 4);
}

/// Those that read, and need nothing else: git's hooks, or a terminal.
#[test]
fn what_reads_changes_nothing() {
    let repo = Repo::with_git();
    for (place, text) in files(&sample_dir().join("laid-out")) {
        repo.write(&format!(".plan/{place}"), &text);
    }
    repo.commit("A plan");
    let before = files(&repo.plan());
    for command in READS.into_iter().filter(|c| !["tui", "hooks"].contains(c)) {
        let args: &[&str] = match command {
            "show" | "graph" => &["T8"],
            "search" => &["print"],
            "since" | "review" => &["HEAD"],
            _ => &[],
        };
        let did = repo.run(&[&[command], args].concat());
        assert!(did.code < 2, "{command}: {did:?}");
        assert_eq!(files(&repo.plan()), before, "{command}");
    }
}

// -- made-up lists ---------------------------------------------------------------------------------

/// Hundreds of lists put together by chance: an entry of each kind put in and taken out leaves each file as it was.
#[test]
fn any_list_is_as_it_was_after_an_entry_comes_and_goes() {
    const ENTRIES: [&str; 13] = [
        "- T00001",
        "- 'T00002'  # quoted",
        "- event: {what: \"a: b # c\", expected: 2027-01-01}",
        "- event:\n    what: |-\n      T00003",
        "- hold: {why: 'it''s, late', until: 2027-01-01} # note",
        "- {hold: {why: é—漢}}",
        "-\n  event:\n    # inside\n    what: deep",
        "- link: {url: https://example.com/a?b=c#d, what: 'x, y'}",
        "- link:\n    what: |-\n      T00003\n    url: \"https://github.com/a/b/pull/1\"",
        "- evnt: {}",
        "- [T00001, x]",
        "# a comment",
        "",
    ];
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    let start = seed;
    let mut next = |most: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % most
    };
    let repo = Repo::new();
    ["T00001", "T00002", "T00003"].iter().for_each(|id| drop(repo.task(id)));
    let mut ids = Vec::new();
    for n in 0..300 {
        let mut picked: Vec<&str> = Vec::new();
        for entry in ENTRIES {
            if next(3) != 0 {
                picked.insert(next(picked.len() + 1), entry);
            }
        }
        if !picked.iter().any(|e| e.starts_with('-')) {
            continue;
        }
        let indent = " ".repeat(next(4));
        let lines = picked
            .iter()
            .flat_map(|e| e.split('\n'))
            .map(|l| format!("\n{indent}{l}"));
        let lines: String = lines.collect();
        let named = |id: &str| format!("[{id}: Item {id}]({id}-x.md)");
        let links = ["T00001", "T00002"].into_iter().filter(|id| {
            let one = |e: &&str| e.trim_start_matches(['-', ' ', '\'']).starts_with(id);
            picked.iter().any(one)
        });
        let mut links: Vec<&str> = links.collect();
        links.sort_by_key(|id| lines.find(id));
        let links: Vec<String> = links.into_iter().map(named).collect();
        let body = if links.is_empty() {
            String::new()
        } else {
            format!("\n## Links\n\n- Requires: {}\n", links.join(", "))
        };
        let id = format!("T{:05X}", 0x100 + n);
        let front = format!("title: Made\nkind: task\nstatus: todo\nrequires:{lines}\nlabels: [z]");
        repo.item(&id, &front, &body);
        ids.push(id);
    }
    let meant = || -> Vec<Value> {
        let all = json(&repo, &["list", "--all"]);
        let of = |i: &Value| serde_json::json!([i["id"], i["requires"], i["waits"]]);
        all["items"].as_array().unwrap().iter().map(of).collect()
    };
    let as_made = meant();
    let before = files(&repo.plan());
    assert_eq!(meant(), as_made, "seed {start}");
    assert_eq!(files(&repo.plan()), before, "seed {start}: once is enough");
    for (with, without) in [
        (&["require", "--on", "T3"][..], &["unrequire", "--on", "T3"][..]),
        (&["require", "--event", "new"], &["unrequire", "--event", "new"]),
        (
            &["require", "--link", "github:a/b#2", "--what", "new"],
            &["unrequire", "--link", "github:a/b#2"],
        ),
        (
            &["require", "--hold", "new", "--until", "2099-01-01"],
            &["unrequire", "--hold", "new"],
        ),
    ] {
        let every: Vec<&str> = ids.iter().map(String::as_str).collect();
        repo.run(&[with, &every].concat()).fine();
        let during = files(&repo.plan());
        assert!(
            before.iter().filter(|(p, t)| during[*p] != **t).count() == ids.len(),
            "seed {start}"
        );
        repo.run(&[without, &every].concat()).fine();
        for (place, text) in files(&repo.plan()) {
            // The line about ids comes under a heading of its own, which stays.
            let of = |t: &str| t.split("\n---\n").next().unwrap().to_owned();
            assert_eq!(of(&text), of(&before[&place]), "seed {start}: {with:?} in {place}");
        }
    }
}

// -- merges ----------------------------------------------------------------------------------------

const ID: &str = "  - T00001";
const WAIT: &str = "  - event:\n      what: paper\n      expected: 2027-01-01";

fn with_requires(entries: &[&str]) -> String {
    let requires = if entries.is_empty() {
        String::new()
    } else {
        format!("\nrequires:\n{}", entries.join("\n"))
    };
    format!("title: Item\nkind: task\nstatus: todo{requires}\nimpact: L")
}

fn body_for(entries: &[&str]) -> String {
    let ids = entries
        .iter()
        .filter_map(|e| e.strip_prefix("  - T"))
        .map(|n| format!("T{n}"));
    let links: Vec<String> = ids.map(|id| format!("[{id}: Item {id}]({id}-x.md)")).collect();
    if links.is_empty() {
        String::new()
    } else {
        format!("\n## Links\n\n- Requires: {}\n", links.join(", "))
    }
}

/// Two branches from each of: neither, an id, a wait, and both; each adding an id, adding a wait, putting off the wait
/// there is, or taking everything out. With hark's own merging, and with git's alone.
#[test]
fn a_merge_keeps_both_sides_whatever_shape_each_has() {
    type Edit = fn(&[&'static str], bool) -> Vec<&'static str>;
    let edits: [(&str, Edit); 5] = [
        ("nothing", |was, _| was.to_vec()),
        ("an id", |was, ours| {
            [was, &[if ours { "  - T00002" } else { "  - T00003" }]].concat()
        }),
        ("a wait", |was, ours| {
            let new = if ours {
                "  - hold:\n      why: ours"
            } else {
                "  - link:\n      url: https://example.com/theirs"
            };
            [was, &[new]].concat()
        }),
        ("another day", |was, ours| {
            let new = if ours {
                "  - event:\n      what: paper\n      expected: 2027-02-02"
            } else {
                "  - event:\n      what: paper\n      expected: 2027-03-03"
            };
            was.iter().map(|e| if *e == WAIT { new } else { *e }).collect()
        }),
        ("an end", |_, _| Vec::new()),
    ];
    let merged = |hooked: bool, base: &[&'static str]| {
        let repo = Repo::with_git();
        ["T00001", "T00002", "T00003"].iter().for_each(|id| drop(repo.task(id)));
        repo.commit("Start");
        if hooked {
            repo.run(&["hooks", "install"]).fine();
        }
        let put = |entries: &[&str]| repo.item("T00004", &with_requires(entries), &body_for(entries));
        let (mut clean, mut left) = (0, 0);
        for (ours_did, ours) in edits {
            for (theirs_did, theirs) in edits {
                let what = format!("from {base:?}, {ours_did} and {theirs_did}, hooks: {hooked}");
                let (ours, theirs) = (ours(base, true), theirs(base, false));
                repo.git(&["switch", "-qC", "main"]);
                let place = put(base);
                commit(&repo, "Base");
                repo.git(&["switch", "-qC", "other"]);
                put(&theirs);
                commit(&repo, "Theirs");
                repo.git(&["switch", "-q", "main"]);
                put(&ours);
                commit(&repo, "Ours");
                let merge = ["merge", "--no-edit", "-q", "other"];
                let did: Did = repo.command("git").args(merge).output().unwrap().into();
                let text = repo.read(&place);
                if text.contains("<<<<<<<") {
                    // Someone settles it, with all there was to see.
                    left += 1;
                    let both = ours.iter().chain(&theirs).flat_map(|e| e.lines());
                    both.for_each(|l| assert!(text.contains(l), "{what}: {l} is gone from\n{text}"));
                    assert_ne!(repo.run(&["check"]).code, 0, "{what}");
                    repo.git(&["merge", "--abort"]);
                    continue;
                }
                assert_eq!(did.code, 0, "{what}: {did:?}");
                clean += 1;
                let has = |entries: &[&str], e: &&str| entries.contains(e);
                let mut want: BTreeSet<&str> = base.iter().copied().collect();
                want.retain(|e| has(&ours, e) && has(&theirs, e));
                want.extend(ours.iter().chain(&theirs).filter(|e| !has(base, e)));
                let said = text.split("\n---\n").next().unwrap().split_once("requires:\n");
                let said = said.map(|(_, t)| t.replace("\nimpact: L", "")).unwrap_or_default();
                let mut got: Vec<String> = Vec::new();
                for line in said.lines() {
                    match got.last_mut() {
                        Some(last) if !line.starts_with("  - ") => *last += &format!("\n{line}"),
                        _ => got.push(line.to_owned()),
                    }
                }
                let got: BTreeSet<String> = got.into_iter().collect();
                let want: BTreeSet<String> = want.into_iter().map(str::to_owned).collect();
                assert_eq!(got, want, "{what}:\n{text}");
            }
        }
        (clean, left)
    };
    let (clean, left) = std::thread::scope(|threads| {
        let start =
            |hooked| [&[][..], &[ID], &[WAIT], &[ID, WAIT]].map(|base| threads.spawn(move || merged(hooked, base)));
        let all = start(true).into_iter().chain(start(false)).map(|t| t.join().unwrap());
        all.fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    });
    assert!(clean > 100 && left > 10, "{clean} {left}");
}

fn commit(repo: &Repo, message: &str) {
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "--allow-empty", "--no-verify", "-m", message])
        .fine();
}

// -- older and newer -------------------------------------------------------------------------------

/// hark's own plan, by this version: nothing in it changes by being read. That it's sound is a job of its own in CI,
/// which has the whole history.
#[test]
fn harks_own_plan_isnt_changed_by_being_read() {
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.plan");
    let repo = Repo::new();
    let before = files(&own);
    assert!(before.len() > 50);
    before
        .iter()
        .for_each(|(p, text)| repo.write(&format!(".plan/{p}"), text));
    for args in [&["list", "--all"][..], &["next"], &["waiting"], &["check"]] {
        let did = repo.run(args);
        assert!(!did.err.contains("a line of its own"), "{args:?}: {}", did.err);
        assert_eq!(files(&repo.plan()), before, "{args:?}");
    }
}

/// The last hark that knew only ids, on a plan with only ids that this one wrote. HARK_BEFORE_WAITS is where it is: CI
/// fetches it, on Linux.
#[test]
fn a_plan_with_only_ids_is_as_before() {
    let Some(old) = std::env::var_os("HARK_BEFORE_WAITS") else {
        return;
    };
    let repo = Repo::new();
    for (place, text) in files(&sample_dir().join("plan")) {
        repo.write(&format!(".plan/{place}"), &text);
    }
    // What isn't an id goes, and a team that isn't there, and what's left is written every way that this one writes.
    for n in 1..=5 {
        let place = files(&repo.plan().join("tasks/000")).into_keys().nth(n - 1).unwrap();
        let place = format!(".plan/tasks/000/{place}");
        let text = repo.read(&place).replace("\n  - nowhere\n", "\n");
        let ids: Vec<&str> = ["T00007", "T00008"]
            .into_iter()
            .filter(|id| text.lines().any(|l| l.starts_with("- Requires:") && l.contains(id)))
            .collect();
        let (from, rest) = (text.find("requires:").unwrap(), "\n---\n");
        let end = from
            + text[from..]
                .match_indices('\n')
                .map(|(i, _)| i)
                .find(|i| {
                    let next = &text[from + i + 1..];
                    !next.starts_with([' ', '-', ']']) || next.starts_with(&rest[1..])
                })
                .unwrap();
        let requires = if ids.is_empty() {
            "impact: M".to_owned()
        } else {
            format!("requires: [{}]", ids.join(", "))
        };
        let requires = if text.contains("impact:") && ids.is_empty() {
            String::new()
        } else {
            requires
        };
        repo.write(&place, &format!("{}{requires}{}", &text[..from], &text[end..]));
    }
    repo.run(&["check"]).fine();
    for args in [
        &["require", "--on", "T8", "T3", "T5"][..],
        &["unrequire", "--on", "T7", "T2"],
        &["new", "Made", "--requires", "T1,T8", "--estimate", "2d"],
        &["impact", "L", "T4"],
        &["renumber", "T7", "--to", "T17"],
        &["status", "done", "T8"],
    ] {
        repo.run(args).fine();
    }
    let olds = |args: &[&str]| -> Did { repo.command(&old).args(args).output().unwrap().into() };
    assert_eq!(olds(&["--version"]).out.trim(), "hark 0.3.2");
    let written = files(&repo.plan());
    olds(&["check"]).fine();
    assert_eq!(
        olds(&["list", "--all"]).fine().out,
        repo.run(&["list", "--all"]).fine().out
    );
    // And what that one writes, this one reads.
    olds(&["require", "--on", "T17", "T4"]).fine();
    olds(&["unrequire", "--on", "T17", "T4"]).fine();
    repo.run(&["check"]).fine();
    assert_eq!(files(&repo.plan()), written);
}
