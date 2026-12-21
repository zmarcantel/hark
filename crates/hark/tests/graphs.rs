//! What a graph draws: which items, as what, the arrows between them, and what draws an image.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{fs, os::unix::fs::PermissionsExt, process::Command};

use common::{Did, Repo};

/// 1 holds 2 (done), 3 (under way) and 4, which needs 3. 5 holds 6, which needs 4, and 7, free to start.
/// 8 is dropped; 9 and what it waits for, A, are under nothing.
fn plan() -> Repo {
    let repo = Repo::new();
    let needs = |n: u32| {
        format!(
            "\n## Links\n\n- Requires: [T{n:05X}: {}](T{n:05X}-x.md)\n",
            ["", "", "", "Three", "Four"].get(n as usize).unwrap_or(&"Ten")
        )
    };
    let item = |n: u32, front: &str, body: &str| drop(repo.item(&format!("T{n:05X}"), front, body));
    item(1, "title: One\nkind: milestone\nstatus: todo", "");
    item(2, "title: Two\nkind: task\nstatus: done\nparent: T00001", "");
    item(3, "title: Three\nkind: task\nstatus: in-progress\nparent: T00001", "");
    item(
        4,
        "title: Four\nkind: task\nstatus: todo\nparent: T00001\nrequires: [T00003]",
        &needs(3),
    );
    item(5, "title: Five\nkind: milestone\nstatus: todo", "");
    item(
        6,
        "title: Six\nkind: task\nstatus: todo\nparent: T00005\nrequires: [T00004]",
        &needs(4),
    );
    item(7, "title: Seven\nkind: task\nstatus: todo\nparent: T00005", "");
    item(8, "title: Eight\nkind: task\nstatus: dropped", "");
    item(
        9,
        "title: Nine\nkind: task\nstatus: todo\nrequires: [T0000A]",
        &needs(10),
    );
    item(10, "title: Ten\nkind: task\nstatus: todo", "");
    repo.run(&["check"]).fine();
    repo
}

/// The picture without its colours.
fn drawn(repo: &Repo, args: &[&str]) -> Vec<String> {
    let text = repo.run(&[&["graph"], args].concat()).fine().out;
    let is_paint = |l: &&str| !l.trim_start().starts_with("classDef") && !l.trim_start().starts_with("style");
    text.lines()
        .filter(is_paint)
        .map(|l| l.trim_start().to_owned())
        .collect()
}

#[test]
fn an_overview_joins_boxes_and_detail_joins_items() {
    let repo = plan();
    let inside = [
        "flowchart TB",
        "subgraph T00001[\"T00001: One\"]",
        "T00003[\"T00003: Three\"]",
        "T00004[\"T00004: Four\"]",
        "end",
        "subgraph T00005[\"T00005: Five\"]",
        "T00007[\"T00007: Seven\"]",
        "T00006[\"T00006: Six\"]",
        "end",
    ];
    let all = drawn(&repo, &[]);
    for line in inside {
        assert!(all.iter().any(|l| l == line), "{line}: {all:#?}");
    }
    let arrows = |lines: &[String]| -> Vec<String> {
        let mut out: Vec<String> = lines.iter().filter(|l| l.contains("-->")).cloned().collect();
        out.sort();
        out
    };
    assert_eq!(
        arrows(&all),
        ["T00001 --> T00005", "T00003 --> T00004", "T0000A --> T00009"]
    );
    assert_eq!(
        arrows(&drawn(&repo, &["--detail"])),
        ["T00003 --> T00004", "T00004 --> T00006", "T0000A --> T00009"]
    );
    assert!(
        !all.iter().any(|l| l.contains("T00002") || l.contains("T00008")),
        "{all:#?}"
    );
    let finished = drawn(&repo, &["--all"]);
    assert!(
        finished.iter().any(|l| l.contains("T00002")) && !finished.iter().any(|l| l.contains("T00008")),
        "{finished:#?}"
    );
    assert_eq!(drawn(&repo, &["--direction", "LR"])[0], "flowchart LR");
    repo.write(".plan/config.yml", "graph: {direction: LR, detail: true}\n");
    assert!(
        drawn(&repo, &[])[0] == "flowchart LR" && arrows(&drawn(&repo, &[])).contains(&"T00004 --> T00006".to_owned())
    );
}

#[test]
fn each_item_is_drawn_as_what_it_is() {
    let repo = plan();
    let classes = |args: &[&str]| -> Vec<String> {
        drawn(&repo, args)
            .into_iter()
            .filter(|l| l.starts_with("class "))
            .collect()
    };
    let mut all = classes(&["--all"]);
    all.sort();
    assert_eq!(
        all,
        [
            "class T00002 done",
            "class T00003 inprogress",
            "class T00004,T00006,T00009 blocked",
            "class T00007,T0000A ready"
        ]
        .map(str::to_owned)
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>(),
        "a box has a style of its own"
    );
    // Only what's under 5, with what that waits for from outside it.
    let five = drawn(&repo, &["T5"]);
    assert!(
        five.contains(&"T00004[\"T00004: Four\"]".to_owned()) && five.contains(&"T00004 --> T00006".to_owned()),
        "{five:#?}"
    );
    assert!(
        five.contains(&"class T00004 outside".to_owned())
            && !five.iter().any(|l| l.contains("T00001") || l.contains("T00009")),
        "{five:#?}"
    );
    // What a search finds keeps what it's in.
    let some = drawn(&repo, &["--where", "id:T7"]);
    assert!(
        some.iter().any(|l| l.starts_with("subgraph T00005")) && !some.iter().any(|l| l.contains("T00006")),
        "{some:#?}"
    );
    let did = repo.run(&["graph", "--where", "status:done"]).refused();
    assert!(
        did.err
            .contains("nothing to draw: no open work there; --all includes finished work"),
        "{did:?}"
    );
}

#[test]
fn dot_draws_the_same() {
    let repo = plan();
    let dot = repo.run(&["graph", "--format", "dot"]).fine().out;
    for said in [
        "rankdir=TB; compound=true",
        "subgraph cluster_T00001 {",
        "T00007 [label=\"T00007: Seven\"",
        // An arrow between boxes runs between what's last in one and first in the other, cut off at their edges.
        "T00004 -> T00006 [ltail=cluster_T00001, lhead=cluster_T00005];",
        "T00003 -> T00004;",
        "penwidth=2.5",
    ] {
        assert!(dot.contains(said), "{said}: {dot}");
    }
    assert!(
        repo.run(&["graph", "T5", "--format", "dot"])
            .fine()
            .out
            .contains("rounded,filled,dashed")
    );
}

#[test]
fn a_title_is_wrapped_and_stays_a_label() {
    let repo = Repo::new();
    repo.item(
        "T00001",
        "title: 'A \"long\" title <b>that</b> #1 goes on for 100% longer'\nkind: task\nstatus: todo",
        "",
    );
    let text = repo.run(&["graph"]).fine().out;
    let label = text
        .lines()
        .find(|l| l.trim_start().starts_with("T00001["))
        .unwrap()
        .trim();
    assert!(
        label.contains("#quot;long#quot;")
            && label.contains("#lt;b#gt;")
            && label.contains("#35;1")
            && label.contains("100#37;"),
        "{label}"
    );
    let lines: Vec<&str> = label
        .trim_start_matches("T00001[\"")
        .trim_end_matches("\"]")
        .split("<br>")
        .collect();
    assert!(lines.len() > 2, "{label}");
}

#[test]
fn colours_come_from_the_theme_and_then_yours() {
    let repo = plan();
    let text = |args: &[&str]| repo.run(&[&["graph"], args].concat()).fine().out;
    let (light, dark) = (text(&[]), text(&["--theme", "dark"]));
    assert!(
        light != dark && dark.contains("lineColor") && !light.contains("%%{init"),
        "{dark}"
    );
    repo.write(".plan/config.yml", "graph: {theme: dark}\n");
    assert_eq!((text(&[]), text(&["--theme", "light"])), (dark, light));
    let colours = "graph:\n  font: Inter\n  colors:\n    light:\n      ready: {fill: '#111111', border: '#222222', text: '#333333'}\n      \
                   blocked: {text: '#444444'}\n      lines: '#555555'\n      boxes: '#666666'\n      background: '#777777'\n";
    repo.write(".plan/config.yml", colours);
    let mine = text(&[]);
    for said in [
        "classDef ready fill:#111111,stroke:#222222,color:#333333",
        ",color:#444444",
        "\"lineColor\":\"#555555\"",
        "\"fontFamily\":\"Inter\"",
        "style T00001 fill:#666666",
    ] {
        assert!(mine.contains(said), "{said}: {mine}");
    }
    let dot = text(&["--format", "dot"]);
    assert!(
        dot.contains("bgcolor=\"#777777\"; edge [color=\"#555555\"]") && dot.contains("fontname=\"Inter\""),
        "{dot}"
    );
}

#[test]
fn a_files_name_says_what_to_draw() {
    let repo = plan();
    let write = |name: &str, more: &[&str]| -> String {
        repo.run(&[&["graph", "-o", name], more].concat()).fine();
        repo.read(name)
    };
    assert!(write("a.mmd", &[]).starts_with("flowchart"));
    let fenced = write("a.md", &[]);
    assert!(
        fenced.starts_with("```mermaid\nflowchart") && fenced.ends_with("\n```\n"),
        "{fenced}"
    );
    assert!(write("a.dot", &[]).starts_with("digraph") && write("a.GV", &[]).starts_with("digraph"));
    assert!(
        write("a.txt", &["--format", "dot"]).starts_with("digraph")
            && write("b.mmd", &["--format", "dot"]).starts_with("digraph")
    );
    let did = repo.run(&["graph", "-o", "a.txt"]).refused();
    assert!(
        did.err
            .contains("can't tell what to draw from a.txt: end it in .mmd, .md, .dot"),
        "{did:?}"
    );
}

/// Programs that stand in for what draws, and say what they were given.
fn drawing(repo: &Repo, programs: &[&str], args: &[&str]) -> Did {
    let bin = repo.path("bin");
    let _ = fs::remove_dir_all(&bin);
    fs::create_dir(&bin).unwrap();
    for program in programs {
        let script = match *program {
            "mmdc" => {
                "#!/bin/sh\nfor a; do case $was in -o) out=$a;; esac; was=$a; done\necho \"mermaid $*\" > \"$out\"\n"
            }
            "broken" => "#!/bin/sh\necho 'no such shape' >&2\nexit 3\n",
            "silent" => "#!/bin/sh\nexit 0\n",
            _ => "#!/bin/sh\necho \"graphviz $1\"\n",
        };
        let name = if *program == "mmdc" { "mmdc" } else { "dot" };
        let at = bin.join(name);
        fs::write(&at, script).unwrap();
        fs::set_permissions(&at, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut run: Command = repo.hark(&[&["graph"], args].concat());
    run.env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .unwrap()
        .into()
}

#[test]
fn an_image_is_drawn_by_what_there_is() {
    let repo = plan();
    let both = ["mmdc", "dot"];
    for (programs, args, by) in [
        (&both[..], &["-o", "a.svg"][..], "mermaid"),
        (&["dot"], &["-o", "a.svg"], "graphviz"),
        (&both, &["-o", "a.svg", "--renderer", "graphviz"], "graphviz"),
        (&both, &["-o", "a.svg", "--renderer", "auto"], "mermaid"),
        (&["dot"], &["-o", "a.svg", "--renderer", "auto"], "graphviz"),
    ] {
        let did = drawing(&repo, programs, args).fine();
        assert!(
            did.out.contains(&format!("drawn by {by}")) && repo.read("a.svg").starts_with(by),
            "{programs:?} {args:?}: {did:?}"
        );
    }
    assert!(
        drawing(&repo, &["dot"], &["--format", "pdf"])
            .fine()
            .out
            .starts_with("graphviz -Tpdf")
    );
    drawing(&repo, &["mmdc"], &["-o", "a.png"]).fine();
    assert!(repo.read("a.png").contains("-s 2"), "sharp enough to read");
    for (programs, args, said) in [
        (
            &[][..],
            &["-o", "b.svg"][..],
            "needs Mermaid's `mmdc` or Graphviz's `dot`, and neither is installed",
        ),
        (
            &["dot"],
            &["-o", "b.svg", "--renderer", "mermaid"],
            "the mermaid renderer needs `mmdc`",
        ),
        (
            &["mmdc"],
            &["-o", "b.svg", "--renderer", "graphviz"],
            "the graphviz renderer needs `dot`",
        ),
        (&["broken"], &["-o", "b.svg"], "dot failed: no such shape"),
        (&["silent"], &["-o", "b.svg"], "dot failed: no output"),
    ] {
        let did = drawing(&repo, programs, args).refused();
        assert!(
            did.err.contains(said) && !repo.path("b.svg").exists(),
            "{programs:?} {args:?}: {did:?}"
        );
    }
}

/// Past forty arrows, `auto` has Graphviz draw it.
#[test]
fn a_dense_graph_goes_to_graphviz() {
    let repo = Repo::new();
    let goal = |repo: &Repo, needs: u32| {
        let ids = || (2..2 + needs).map(|n| format!("T{n:05X}"));
        let links: Vec<String> = ids().map(|i| format!("[{i}: Item {i}]({i}-x.md)")).collect();
        let front = format!(
            "title: All\nkind: task\nstatus: todo\nrequires: [{}]",
            ids().collect::<Vec<_>>().join(", ")
        );
        repo.item(
            "T00001",
            &front,
            &format!("\n## Links\n\n- Requires: {}\n", links.join(", ")),
        );
    };
    (2..=42).for_each(|n| drop(repo.task(&format!("T{n:05X}"))));
    for (needs, by) in [(40, "mermaid"), (41, "graphviz")] {
        goal(&repo, needs);
        let did = drawing(&repo, &["mmdc", "dot"], &["-o", "a.svg", "--renderer", "auto"]).fine();
        assert!(did.out.contains(&format!("drawn by {by}")), "{needs}: {did:?}");
    }
}
