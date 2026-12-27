//! Every view of the terminal UI with every filter there is, on a plan that has some of everything: what's shown is what
//! was asked for.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;
#[path = "common/screen.rs"]
#[allow(dead_code)] // each test needs some of it
mod screen;

use std::collections::{BTreeMap, BTreeSet};

use common::Repo;
use hark_core::{
    change::workspace::Loaded,
    format::item::{Kind, Status},
    plan::query::{Field, State},
};
use hark_tui::{App, DARK};
use screen::{Screen, env};

/// Some of everything that a filter can ask for. Each title has a word that nothing else on a screen says.
const ITEMS: &[(&str, &str, &str, &str)] = &[
    (
        "T00001",
        "Lisbon",
        "kind: milestone\nstatus: in-progress\nowner: ana\ndue: 2099-04-01\nteams: [ux]",
        "",
    ),
    (
        "T00002",
        "Prague",
        "kind: task\nstatus: done\nparent: T00001\nfinished: 2026-01-05\nestimate: {total: 2d}",
        "",
    ),
    (
        "T00003",
        "Vienna",
        "kind: task\nstatus: in-progress\nparent: T00001\nstarted: 2026-01-06\nassignees: [ana]\nlabels: [io, bug]\nestimate: {total: 3d, remaining: 1d}",
        "\nAsk @ben for the parcel. See [the design](../../../docs/design.md#part-1).\n",
    ),
    (
        "T00004",
        "Madrid",
        "kind: task\nstatus: todo\nparent: T00003\nlabels: [io]\nwatchers: [ben]",
        "",
    ),
    (
        "T00005",
        "Oslo",
        "kind: decision\nstatus: todo\nparent: T00001\nowner: ben",
        "\n## Outcome\n",
    ),
    (
        "T00006",
        "Athens",
        "kind: task\nstatus: todo\nparent: T00001\nrequires: [T00003, T00005]\nestimate: {total: 5d}\nimpact: XL",
        "",
    ),
    (
        "T00007",
        "Dublin",
        "kind: task\nstatus: todo\nparent: T00001\ndue: 2020-01-01\nimpact: S\nassignees: [ben]",
        "",
    ),
    (
        "T00008",
        "Berlin",
        "kind: milestone\nstatus: todo\nrequires: [T00001]\nteams: [ads]",
        "",
    ),
    (
        "T00009",
        "Warsaw",
        "kind: task\nstatus: todo\nparent: T00008\nestimate: {total: 1w}\ndue: 2020-02-02\nteams: [ux.mobile]",
        "",
    ),
    (
        "T0000A",
        "Zagreb",
        "kind: task\nstatus: dropped\nparent: T00008",
        "\nDropped on 2026-01-02: no\n",
    ),
    (
        "T0000B",
        "Riga",
        "kind: task\nstatus: handed-off\nparent: T00008\nstarted: 2026-01-02\nassignees: [ben]\nwatchers: [ana]",
        "",
    ),
    (
        "T0000C",
        "Tallinn",
        "kind: task\nstatus: todo\nrequires:\n  - event:\n      what: parts\n      expected: 2020-01-01",
        "",
    ),
    (
        "T0000D",
        "Vilnius",
        "kind: task\nstatus: todo\nrequires:\n  - hold:\n      why: no money\nlabels: [feature]",
        "",
    ),
    (
        "T0000E",
        "Sofia",
        "kind: decision\nstatus: done\nfinished: 2026-01-04\nowner: ana",
        "\n## Outcome\n\nYes. See [the design](../../../docs/design.md#part-2).\n",
    ),
    (
        "T0000F",
        "Bern",
        "kind: task\nstatus: in-progress\nstarted: 2026-01-01\nassignees: [ana]\nestimate: {total: 1d, remaining: 3d}",
        "",
    ),
    (
        "T00010",
        "Rome",
        "kind: task\nstatus: todo\nimpact: L\nestimate: {total: 1d}\nassignees: [ana]",
        "",
    ),
];

fn plan() -> Repo {
    let repo = Repo::with_git();
    repo.write("docs/design.md", "# Design\n\n## Part 1\n\nOne.\n\n## Part 2\n\nTwo.\n");
    repo.write(
        ".plan/config.yml",
        "random_length: 0\nlabel_groups:\n  type: [bug, feature]\n",
    );
    repo.write(
        ".plan/people.yml",
        "ana: {name: Ana, emails: [ana@example.com]}\nben: {name: Ben, emails: [ben@example.com]}\n",
    );
    repo.write(
        ".plan/teams.yml",
        "ux: {leads: [ana]}\nux.mobile: {members: [ben]}\nads: {members: [ana]}\n",
    );
    for (id, title, front, body) in ITEMS {
        let ids = front
            .lines()
            .find_map(|l| l.strip_prefix("requires: [")?.strip_suffix(']'));
        let links: Vec<String> = ids
            .into_iter()
            .flat_map(|ids| ids.split(", "))
            .map(|id| format!("[{id}]({id}-x.md)"))
            .collect();
        let links = if links.is_empty() {
            String::new()
        } else {
            format!("\n## Links\n\n- Requires: {}\n", links.join(", "))
        };
        repo.item(id, &format!("title: {title}\n{front}"), &format!("{body}{links}"));
    }
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qm", "Start"]);
    repo.run(&["check"]).fine();
    repo
}

/// Something to ask of each field, and each word that some take. One that's added has to be here too.
fn queries() -> Vec<String> {
    let every = |field: Field| -> Vec<String> {
        let some = |all: &[&str]| all.iter().map(|v| (*v).to_owned()).collect();
        match field {
            Field::Label => some(&["io", "bug"]),
            Field::Status => Status::WORDS
                .iter()
                .copied()
                .chain(["open"])
                .map(str::to_owned)
                .collect(),
            Field::Kind => Kind::ALL.iter().map(|k| k.word().to_owned()).collect(),
            Field::Id => some(&["T00006"]),
            Field::In => some(&["T00001", "T00003"]),
            Field::Is => State::ALL.iter().map(|s| s.word().to_owned()).collect(),
            Field::Title => some(&["ri", "lisbon"]),
            Field::Text => some(&["parcel"]),
            Field::Due => some(&["<2026-01-01", ">=2099-04-01", "none", "any"]),
            Field::Impact => some(&["L", ">=M", "none", "any"]),
            Field::Estimate => some(&[">3d", "<=1d", "none", "any"]),
            Field::Owner | Field::Assignee | Field::Watcher | Field::Mentions | Field::Who => {
                some(&["ana", "ben", "me", "none", "any"])
            }
            Field::Team => some(&["ux", "=ux", "ux.mobile", "ads", "me", "none", "any"]),
        }
    };
    let mut all: Vec<String> = ["", "berlin", "nothing-like-it", "type:bug", "type:none", "type:any"]
        .map(str::to_owned)
        .to_vec();
    for field in Field::ALL {
        all.extend(every(*field).into_iter().map(|v| format!("{}:{v}", field.word())));
    }
    let not: Vec<String> = all
        .iter()
        .filter(|q| q.contains(':'))
        .map(|q| format!("-{q}"))
        .collect();
    all.extend(not);
    all.extend(["label:io or kind:decision", "in:T00001 -(status:done or is:blocked)"].map(str::to_owned));
    all
}

/// The ids that a query finds, as a command says.
fn found(repo: &Repo, query: &str) -> BTreeSet<String> {
    let args = ["list", "--where", query, "--fields", "id"];
    let args = if query.is_empty() {
        [&args[..1], &args[3..]].concat()
    } else {
        args.to_vec()
    };
    let said: serde_json::Value = serde_json::from_str(&repo.run(&args).fine().out).unwrap();
    let ids = said["items"].as_array().unwrap().iter();
    ids.map(|i| i["id"].as_str().unwrap().to_owned()).collect()
}

/// What each is in, at any height.
fn with_what_theyre_in(ids: &BTreeSet<String>) -> BTreeSet<String> {
    let parents: BTreeMap<&str, &str> = ITEMS
        .iter()
        .filter_map(|(id, _, front, _)| Some((*id, front.lines().find_map(|l| l.strip_prefix("parent: "))?)))
        .collect();
    let mut all = ids.clone();
    for id in ids {
        let mut at = id.as_str();
        while let Some(parent) = parents.get(at) {
            all.insert((*parent).to_owned());
            at = parent;
        }
    }
    all
}

/// Every item that the cursor can be put on, in each of a view's lists.
fn within_reach(s: &mut Screen, lists: usize) -> BTreeSet<String> {
    let mut all = BTreeSet::new();
    for _ in 0..lists {
        s.press("home");
        let mut still = 0;
        while still < 2 {
            let at = s.current();
            s.press("down");
            still = if s.current() == at { still + 1 } else { 0 };
            all.insert(at);
        }
        if lists > 1 {
            s.press("tab");
        }
    }
    all.remove("");
    all
}

/// Each tab and page, by the keys that lead to it.
const VIEWS: [(&str, &str); 10] = [
    ("For me", "1"),
    ("Now", "2"),
    ("Outline", "3"),
    ("Browse", "4"),
    ("Waiting", "5"),
    ("Gantt", "6"),
    ("Decisions", "7"),
    ("Stack", "g k"),
    ("Standup", "g s"),
    ("Coverage", "g v"),
];

/// What's wrong in each view, where only these are to be shown: each that's in the wrong place, or that's missing.
fn wrong(
    s: &mut Screen,
    (asked, root): (&str, Option<&str>),
    wanted: &BTreeSet<String>,
    reached: &mut [BTreeSet<String>; 10],
) -> Vec<String> {
    let mut out = Vec::new();
    let around = with_what_theyre_in(wanted);
    let mut tree = around.clone();
    if let Some(root) = root {
        // There's nothing over it in a tree, though others may still say what it's in; and it's named at the top.
        let all = ITEMS.iter().map(|(id, ..)| BTreeSet::from([(*id).to_owned()]));
        let below: BTreeSet<String> = all
            .filter(|id| with_what_theyre_in(id).contains(root))
            .flatten()
            .collect();
        tree.retain(|id| below.contains(id));
    }
    for (n, (view, keys)) in VIEWS.iter().enumerate() {
        s.press(keys);
        // The tree and the chart have what each is in too.
        let may = if ["Outline", "Gantt"].contains(view) {
            &tree
        } else if *view == "Standup" {
            // How the milestones that they're in are getting on.
            &around
        } else {
            wanted
        };
        let on = within_reach(s, if n < 2 { 6 } else { 1 });
        for id in on.difference(may) {
            out.push(format!("{asked}: {view} is on {id}"));
        }
        // Others may say what an item is in, beside it.
        for (id, title, ..) in ITEMS {
            if s.shows(title) && !around.contains(*id) && root != Some(*id) {
                out.push(format!("{asked}: {view} says {title}"));
            }
        }
        let decisions = wanted.iter().filter(|id| ["T00005", "T0000E"].contains(&id.as_str()));
        let all: BTreeSet<String> = match *view {
            "Outline" => tree.clone(),
            "Browse" => wanted.clone(),
            "Decisions" => decisions.cloned().collect(),
            _ => BTreeSet::new(),
        };
        for id in all.difference(&on) {
            out.push(format!("{asked}: {view} lacks {id}"));
        }
        reached[n].extend(on);
    }
    out
}

#[test]
fn every_view_keeps_to_every_filter() {
    let repo = plan();
    let queries = queries();
    let open = found(&repo, "is:open");
    // Some of them at once, as each view is drawn some hundreds of times.
    let some = |queries: &[String]| {
        let mut out = Vec::new();
        let mut reached = Default::default();
        let app = App::new(Loaded::load(&repo.plan(), &env(Some("ana"))), DARK, None, None);
        let mut s = Screen::started(app, (160, 60));
        for query in queries {
            let mut wanted = found(&repo, query);
            s.press("/ ctrl+u").say(query).press("enter");
            out.extend(wrong(&mut s, (&format!("{query:?}"), None), &wanted, &mut reached));
            // The same with what's finished hidden.
            s.press(".");
            wanted.retain(|id| open.contains(id));
            for view in ["2", "3", "4", "7"] {
                s.press(view);
                let around = with_what_theyre_in(&wanted);
                for id in within_reach(&mut s, 1).difference(&around) {
                    out.push(format!("{query:?}, hiding what's done: {view} is on {id}"));
                }
            }
            s.press(".");
        }
        (out, reached)
    };
    let all: Vec<(Vec<String>, [BTreeSet<String>; 10])> = std::thread::scope(|scope| {
        let parts: Vec<_> = queries
            .chunks(queries.len().div_ceil(6))
            .map(|q| scope.spawn(move || some(q)))
            .collect();
        parts.into_iter().map(|p| p.join().unwrap()).collect()
    });
    let out: Vec<&str> = all.iter().flat_map(|(out, _)| out).map(String::as_str).collect();
    assert!(out.is_empty(), "{} are wrong:\n{}", out.len(), out.join("\n"));
    // It would all be right of a view that's never on anything.
    for (n, (view, _)) in VIEWS.iter().enumerate().take(9) {
        assert!(
            all.iter().any(|(_, reached)| reached[n].len() > 1),
            "{view} never had anything"
        );
    }
}

/// A root and a team keep to what's theirs by themselves, and with a search as well.
#[test]
fn every_view_keeps_to_a_root_and_a_team() {
    let repo = plan();
    let mut out = Vec::new();
    let mut reached = Default::default();
    for (root, team, both) in [
        (Some("T00001"), None, "in:T00001"),
        (Some("T00003"), None, "in:T00003"),
        // Ana's own, without what's below them, which are chosen by name.
        (None, Some("down enter"), "(team:=ux or team:=ads)"),
        (None, Some("end enter"), "team:ux.mobile"),
        (Some("T00008"), Some("end enter"), "in:T00008 team:ux.mobile"),
    ] {
        let app = App::new(
            Loaded::load(&repo.plan(), &env(Some("ana"))),
            DARK,
            root.map(Into::into),
            None,
        );
        let mut s = Screen::started(app, (160, 60));
        if let Some(keys) = team {
            s.press("3 T").press(keys);
        }
        for query in ["", "status:open", "assignee:any", "-is:blocked", "kind:decision"] {
            s.press("/ ctrl+u").say(query).press("enter");
            let wanted = found(&repo, format!("{both} {query}").trim());
            out.extend(wrong(
                &mut s,
                (&format!("{root:?} {team:?} {query:?}"), root),
                &wanted,
                &mut reached,
            ));
        }
    }
    assert!(out.is_empty(), "{} are wrong:\n{}", out.len(), out.join("\n"));
}
