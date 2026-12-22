//! The skill's documents, the README, and the program agree on every command and option.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeSet;

use hark_cli as cli;

const SKILL: &str = include_str!("../../../skills/hark/SKILL.md");
const FORMAT: &str = include_str!("../../../skills/hark/references/format.md");
const README: &str = include_str!("../../../README.md");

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
        for option in command
            .get_arguments()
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
    for (place, text) in [("SKILL.md", SKILL), ("format.md", FORMAT), ("README.md", README)] {
        for line in code(text) {
            let mut words = line.split_whitespace().skip_while(|w| *w != "hark").skip(1);
            let Some(name) = words.next().filter(|w| w.chars().all(|c| c.is_ascii_lowercase())) else {
                continue;
            };
            let Some(command) = root.find_subcommand(name) else {
                wrong.insert(format!("{place}: hark {name}"));
                continue;
            };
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
