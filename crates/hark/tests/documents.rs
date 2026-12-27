//! The skill's documents, the README, the guide, and the program agree on every command, option, setting, and key.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{collections::BTreeSet, fmt::Write as _, fs, path::Path};

use common::Repo;
use hark_cli as cli;
use hark_core::{
    config::Setting,
    keys::{Action, default_key},
};

const SKILL: &str = include_str!("../../../skills/hark/SKILL.md");
const FORMAT: &str = include_str!("../../../skills/hark/references/format.md");
const README: &str = include_str!("../../../README.md");
const SETTINGS: &str = include_str!("../../../docs/guide/settings.md");
const KEYS: &str = include_str!("../../../docs/guide/keys.md");
const EDITOR: &str = include_str!("../../../docs/guide/editor.md");
const GIT: &str = include_str!("../../../docs/guide/git.md");
const PEOPLE: &str = include_str!("../../../docs/guide/people.md");

/// Everything set as code: in backquotes, and the lines of fenced blocks.
fn code(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.starts_with("```") {
            fenced = !fenced;
        } else if fenced {
            out.push(line.to_owned());
        } else {
            out.extend(line.split('`').skip(1).step_by(2).map(str::to_owned));
        }
    }
    out
}

const EVERYWHERE: [&str; 4] = ["help", "version", "dir", "stale-days"];
/// What git runs, and a person doesn't.
const BY_GIT: [&str; 7] = [
    "commit-msg",
    "merge-item",
    "post-commit",
    "post-merge",
    "post-rewrite",
    "pre-push",
    "prepare-commit-msg",
];

#[test]
fn the_skill_has_every_command_and_option() {
    let said = code(SKILL).join("\n");
    let mut missing = Vec::new();
    for command in cli::command().get_subcommands() {
        if !said
            .lines()
            .any(|l| l.split_whitespace().take(2).any(|w| w == command.get_name()))
        {
            missing.push(command.get_name().to_owned());
        }
        // Those of the commands within it too, but for what git runs.
        let within = command.get_subcommands().filter(|c| !BY_GIT.contains(&c.get_name()));
        for option in std::iter::once(command)
            .chain(within)
            .flat_map(|c| c.get_arguments())
            .filter_map(|a| a.get_long())
            .filter(|o| !EVERYWHERE.contains(o))
        {
            let name = match option {
                "count" => "-n".to_owned(),
                "output" => "-o".to_owned(),
                other => format!("--{}", other.strip_prefix("no-").unwrap_or(other)),
            };
            if !said.contains(&name) && !said.contains(&format!("--{option}")) {
                let name = format!("{} --{option}", command.get_name());
                missing.push(name);
            }
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn the_documents_name_no_command_or_option_that_isnt_there() {
    let root = cli::command();
    let mut wrong = BTreeSet::new();
    for (place, text) in [
        ("SKILL.md", SKILL),
        ("format.md", FORMAT),
        ("README.md", README),
        ("settings.md", SETTINGS),
        ("keys.md", KEYS),
        ("editor.md", EDITOR),
        ("git.md", GIT),
        ("people.md", PEOPLE),
    ] {
        for line in code(text) {
            let mut words = line.split_whitespace().skip_while(|w| *w != "hark").skip(1);
            let Some(name) = words.next().filter(|w| w.chars().all(|c| c.is_ascii_lowercase())) else {
                continue;
            };
            let Some(command) = root.find_subcommand(name) else {
                wrong.insert(format!("{place}: hark {name}"));
                continue;
            };
            // `hark teams edit` has its own.
            let mut words = words.peekable();
            let within = words.peek().and_then(|w| command.find_subcommand(w));
            let command = within.unwrap_or(command);
            let options = words.filter_map(|w| w.trim_matches(['[', ']', ',', '.', ')']).strip_prefix("--"));
            for option in options
                .map(|o| o.split(['=', '/', '|', ']']).next().unwrap_or(o))
                .filter(|o| !o.is_empty())
            {
                let there = |c: &clap::Command| c.get_arguments().any(|a| a.get_long() == Some(option));
                if !there(command) && !there(&root) && !EVERYWHERE.contains(&option) {
                    wrong.insert(format!("{place}: hark {name} --{option}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn the_skill_has_the_hooks_a_person_runs() {
    let hooks = cli::command().find_subcommand("hooks").unwrap().clone();
    for action in hooks
        .get_subcommands()
        .map(|c| c.get_name())
        .filter(|a| !BY_GIT.contains(a))
    {
        assert!(SKILL.contains(&format!("hooks {action}")), "{action}");
    }
}

// -- the guide ------------------------------------------------------------------------------------

/// A page of the guide, whose table the program makes: compared, or with `GUIDE=new` written again.
fn has_table(page: &str, table: &str) {
    const START: &str = "<!-- made by the program: `just guide` writes it again -->\n";
    const END: &str = "<!-- end -->";
    let place = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/guide")
        .join(page);
    let text = fs::read_to_string(&place).unwrap();
    let (before, rest) = text.split_once(START).unwrap();
    let (kept, after) = rest.split_once(END).unwrap();
    let table = format!("\n{table}\n");
    if std::env::var("GUIDE").is_ok_and(|v| v == "new") {
        fs::write(&place, format!("{before}{START}{table}{END}{after}")).unwrap();
        return;
    }
    let said: BTreeSet<&str> = kept.lines().collect();
    let wanted: BTreeSet<&str> = table.lines().collect();
    assert!(
        kept == table,
        "docs/guide/{page} is out of date: `just guide` writes it again\nit lacks {:#?}\nand has {:#?}",
        wanted.difference(&said).collect::<Vec<_>>(),
        said.difference(&wanted).collect::<Vec<_>>()
    );
}

/// In a table a bar would end the cell, and between two dollar signs GitHub sees mathematics.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('$', "\\$")
}

/// What `hark config` says of each setting: its name, value, where that's from, whose it is, and what it does.
fn settings(repo: &Repo) -> Vec<[String; 5]> {
    let said = repo.run(&["config"]).fine().out;
    let (_, said) = said.split_once("Settings\n").unwrap();
    let lines: Vec<&str> = said.lines().filter(|l| l.starts_with("  ")).collect();
    let read = |pair: &[&str]| {
        let (name, rest) = pair[0].trim().split_once(' ').unwrap();
        let (value, from) = rest.trim().strip_suffix(')').unwrap().rsplit_once("  (").unwrap();
        let (from, whose) = from.rsplit_once("; ").unwrap();
        [name, value, from, whose, pair[1].trim()].map(str::to_owned)
    };
    lines.chunks(2).map(read).collect()
}

#[test]
fn the_guide_has_every_setting() {
    let mut table = "| Setting | What it does | Unless you set it | Whose |\n| --- | --- | --- | --- |\n".to_owned();
    let repo = Repo::new();
    fs::remove_file(repo.path(".plan/config.yml")).unwrap();
    let all = settings(&repo);
    assert_eq!(all.len(), Setting::ALL.len());
    for [name, value, from, whose, help] in all {
        assert_eq!(from, "default", "{name}");
        let value = match value.as_str() {
            "unset" | "{}" => "none".to_owned(),
            value => format!("`{}`", cell(value)),
        };
        let whose = match whose.as_str() {
            "repository" => "the project's",
            "personal" => "yours",
            _ => "either",
        };
        writeln!(table, "| `{name}` | {} | {value} | {whose} |", cell(&help)).unwrap();
    }
    has_table("settings.md", &table);
}

#[test]
fn the_guides_settings_can_all_be_set() {
    let page = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guide/settings.md")).unwrap();
    let example = |file: &str| {
        let (_, rest) = page.split_once(&format!("```yaml\n# {file}\n")).unwrap();
        rest.split_once("```").unwrap().0.to_owned()
    };
    let repo = Repo::new();
    repo.write(".plan/config.yml", &example(".plan/config.yml"));
    repo.write(".plan/people.yml", "ana: {name: Ana}\n");
    repo.write("mine.yml", &example("~/.hark.yml"));
    let did = repo
        .hark(&["config"])
        .env("HARK_CONFIG", repo.path("mine.yml"))
        .output()
        .unwrap();
    let (out, err) = (
        String::from_utf8(did.stdout).unwrap(),
        String::from_utf8(did.stderr).unwrap(),
    );
    assert_eq!(err, "", "nothing is wrong with either");
    let unset: Vec<&str> = out.lines().filter(|l| l.contains("  (default; ")).collect();
    assert!(unset.is_empty(), "in neither example: {unset:#?}");
}

#[test]
fn the_guide_has_every_key() {
    let mut table = String::new();
    let mut named = BTreeSet::new();
    for (title, rows) in hark_tui::EVERY_KEY {
        writeln!(
            table,
            "### {title}\n\n| Key | What it does | Name |\n| --- | --- | --- |"
        )
        .unwrap();
        for (pressed, what) in *rows {
            named.extend(pressed.actions().iter().map(|a| a.id()));
            let name = match &pressed.actions()[..] {
                [] => String::new(),
                actions => actions
                    .iter()
                    .map(|a| format!("`{}`", a.id()))
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            writeln!(
                table,
                "| {} | {} | {name} |",
                cell(&pressed.said(|a| format!("`{}`", default_key(a)))),
                cell(what)
            )
            .unwrap();
        }
        table.push('\n');
    }
    let missing: Vec<&str> = Action::ALL
        .iter()
        .map(|a| a.id())
        .filter(|id| !named.contains(id))
        .collect();
    assert!(
        missing.is_empty(),
        "not in EVERY_KEY, which the panel and the guide show: {missing:?}"
    );
    has_table("keys.md", table.trim_end_matches('\n').to_owned().as_str());
}

/// Every link in the README and the guide to a file here, and to a heading in one.
#[test]
fn the_guides_links_lead_somewhere() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut pages = vec![root.join("README.md")];
    pages.extend(
        fs::read_dir(root.join("docs/guide"))
            .unwrap()
            .map(|e| e.unwrap().path()),
    );
    let mut wrong = Vec::new();
    for page in pages {
        let text = fs::read_to_string(&page).unwrap();
        // Not what's in an example.
        let prose: String = text.split("```").step_by(2).collect();
        for link in prose
            .split("](")
            .skip(1)
            .filter_map(|rest| rest.split([')', ' ']).next())
        {
            if link.contains("://") {
                continue;
            }
            let (file, heading) = link.split_once('#').unwrap_or((link, ""));
            let place = if file.is_empty() {
                page.clone()
            } else {
                page.parent().unwrap().join(file)
            };
            let anchor = |line: &str| {
                let title = line.trim_start_matches('#').trim().to_lowercase();
                let kept: String = title
                    .chars()
                    .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
                    .collect();
                line.starts_with('#') && kept.replace(' ', "-") == heading
            };
            let there =
                place.exists() && (heading.is_empty() || fs::read_to_string(&place).unwrap().lines().any(anchor));
            if !there {
                wrong.push(format!("{}: {link}", page.display()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Each block of Markdown in a document, and the line it begins on.
fn samples(text: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut inside = false;
    for (n, line) in text.lines().enumerate() {
        if let Some(what) = line.trim_start().strip_prefix("```") {
            inside = !inside && what == "markdown";
            if inside {
                out.push((n + 2, String::new()));
            }
        } else if let (true, Some((_, block))) = (inside, out.last_mut()) {
            writeln!(block, "{line}").unwrap();
        }
    }
    out
}

/// Whoever copies an item out of a document has one that hark takes.
#[test]
fn every_item_in_the_documents_is_valid() {
    let mut read = 0;
    for (page, text) in [("README.md", README), ("format.md", FORMAT)] {
        for (line, block) in samples(text) {
            let Some(id) = block.strip_prefix("---\nid: ").and_then(|b| b.lines().next()) else {
                continue;
            };
            read += 1;
            let repo = Repo::new();
            repo.write(&format!(".plan/tasks/000/{id}-x.md"), &block);
            let did = repo.run(&["check"]);
            let all = format!("{}{}", did.out, did.err);
            // What it links to, requires, or names isn't here.
            let elsewhere = ["does not exist", "who isn't in .plan/people.yml"];
            let wrong: Vec<&str> = all
                .lines()
                .filter(|l| !elsewhere.iter().any(|e| l.contains(e)))
                .collect();
            assert!(wrong.is_empty(), "{page}:{line}: {wrong:#?}");
        }
    }
    assert!(read >= 2, "only {read} were read");
}
