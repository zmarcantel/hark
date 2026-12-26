//! The lints are denied for a reason, so only tests may say otherwise.
#![allow(clippy::unwrap_used)]

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

fn sources(directory: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap().map(|e| e.unwrap().path()) {
        if entry.is_dir() {
            sources(&entry, out);
        } else if entry.extension().is_some_and(|e| e == "rs") {
            out.push(entry);
        }
    }
}

/// The lines that allow a lint, or expect it, but in what's compiled only for tests: from a `#[cfg(test)]` to the
/// `}` or `;` that ends what it's on, which is as far in as it is.
fn allowances(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let code = line.trim_start();
        let margin = line.strip_suffix(code).unwrap();
        if code == "#[cfg(test)]" {
            let ends = |l: &&str| {
                l.strip_prefix(margin)
                    .is_some_and(|l| l.starts_with('}') || !l.starts_with([' ', '#', '/']) && l.ends_with([';', '}']))
            };
            lines.by_ref().find(ends);
        } else if !code.starts_with("//") && ["allow(", "expect("].iter().any(|a| in_attribute(code, a)) {
            out.push(line);
        }
    }
    out
}

/// Whether a line has this in an attribute: `#[allow(`, `#![allow(`, or after a condition.
fn in_attribute(code: &str, what: &str) -> bool {
    (code.starts_with("#[") || code.starts_with("#![") || code.starts_with(what)) && code.contains(what)
}

#[test]
fn only_tests_allow_what_the_lints_deny() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for package in fs::read_dir(crates).unwrap().map(|e| e.unwrap().path()) {
        for part in ["src", "benches"].map(|p| package.join(p)) {
            if part.is_dir() {
                sources(&part, &mut files);
            }
        }
    }
    assert!(files.len() > 50, "{files:?}");
    // The files that are test modules of their own, as the `mod` that names each says.
    let tests = [
        "hark-core/src/storage/tests.rs",
        "hark-tui/src/edit_text/vim/against_vim.rs",
        "hark-tui/src/edit_text/vim/tests.rs",
        "hark-tui/src/tests.rs",
    ];
    files.retain(|f| !tests.iter().any(|t| f.ends_with(t)));
    // The tests' screen, which xtask draws with too.
    files.push(crates.join("hark/tests/common/screen.rs"));
    let mut found = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        found.extend(
            allowances(&text)
                .into_iter()
                .map(|l| format!("{}: {l}", file.display())),
        );
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn an_allowance_is_found_wherever_it_is() {
    let shipped = "#![allow(clippy::panic)]\n#![cfg_attr(test, allow(dead_code))]\n#[cfg(test)]\nmod a;\n#[expect(x)]\n\
                   #[cfg(test)]\nmod tests {\n    #![allow(y)]\n}\n    #[allow(z)]\n#![\nallow(w)]\n// #[allow(v)]\n";
    let found = allowances(shipped);
    assert_eq!(found.len(), 5, "{found:?}");
    assert!(!found.iter().any(|l| l.contains("allow(y)")), "{found:?}");
}

/// The program people install stops at an overflow, as the tests do, rather than going on with a wrong number.
#[test]
fn a_release_checks_for_overflow() {
    let manifest = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml")).unwrap();
    let release = manifest.split("[profile.release]").nth(1).unwrap_or_default();
    let release = release.split("\n[").next().unwrap_or_default();
    assert!(
        release.lines().any(|l| l.trim() == "overflow-checks = true"),
        "{release}"
    );
}

/// What names a color, or makes a style of its own.
const MAKES_STYLES: [&str; 14] = [
    "ratatui::style",
    "ratatui::prelude",
    "\\u{1b}[",
    "\\x1B[",
    "Color",
    "Modifier::",
    "Drawn::",
    ".fg(",
    ".bg(",
    "add_modifier(",
    "Style {",
    "Style::default",
    "Stylize",
    "\\x1b[",
];

fn styles_made(text: &str) -> impl Iterator<Item = &str> {
    // Up to a file's own tests, and not what's said in comments.
    text.split("#[cfg(test)]\nmod tests {")
        .take(1)
        .flat_map(str::lines)
        .filter(|l| !l.trim_start().starts_with("//") && MAKES_STYLES.iter().any(|m| l.contains(m)))
}

/// What's drawn asks for what it means, such as a warning, and one place says how that looks: `Style` in hark-core
/// for lines that both show, and `Theme` in hark-tui. The compiler keeps the theme's colors to itself; this
/// keeps out the terminal library's own.
#[test]
fn no_screen_or_command_names_a_color() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for part in ["hark/src", "hark-tui/src", "hark-cli/src", "hark-core/src"] {
        sources(&crates.join(part), &mut files);
    }
    assert!(files.len() > 50, "{files:?}");
    let may = [
        "hark-core/src/show/style.rs",       // what each meaning is
        "hark-tui/src/theme.rs",             // and how it looks
        "hark-cli/src/term.rs",              // and in a terminal's own colors
        "hark-tui/src/svg.rs",               // a picture of what was drawn
        "hark-core/src/show/graph.rs",       // diagrams, whose colors can be set
        "hark-core/src/show/report/look.rs", // and reports, likewise
        "hark-core/src/config.rs",           // and the settings for them
        "hark-tui/src/edit_text/vim/tests.rs",
        "hark-tui/src/tests.rs",
        "hark-tui/src/edit_text/vim/against_vim.rs",
    ];
    files.retain(|f| !may.iter().any(|m| f.ends_with(m)));
    let mut found = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        found.extend(styles_made(&text).map(|l| format!("{}: {}", file.display(), l.trim())));
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_style_is_found_however_its_made() {
    let made = "let a = Drawn::new();\n// Color::Red\nlet b = Style { bold: true, ..Style::DIM };\nx.fg(y)\nStyle::WARNING\nuse ratatui::prelude::*;\nlet c = \"\\u{1b}[31m\";\n";
    assert_eq!(styles_made(made).count(), 5);
}

/// GitHub runs nothing in a workflow that has a key twice, and only its page says so. Two jobs had one name once.
#[test]
fn no_workflow_has_a_key_twice() {
    let place = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows");
    let mut seen = 0;
    for file in fs::read_dir(place).unwrap().map(|e| e.unwrap().path()) {
        let text = fs::read_to_string(&file).unwrap();
        // The keys that hold each line, from its indent. What's in a `|` or `>` is further in, and is no key.
        let (mut above, mut keys, mut block) = (Vec::<(usize, String)>::new(), HashSet::new(), None);
        for line in text
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        {
            let indent = line.len() - line.trim_start().len();
            if block.is_some_and(|b| indent > b) {
                continue;
            }
            block = None;
            let is_item = line.trim_start().starts_with("- ");
            let line = line.replacen("- ", "  ", usize::from(is_item));
            let indent = line.len() - line.trim_start().len();
            above.retain(|(at, _)| *at < indent);
            let Some((key, value)) = line.trim().split_once(':').filter(|(k, _)| !k.contains([' ', '"'])) else {
                continue;
            };
            if value.trim().starts_with(['|', '>']) {
                block = Some(indent);
            }
            if is_item {
                above.push((indent - 1, format!("item {}", keys.len())));
            }
            let path: Vec<&str> = above.iter().map(|(_, k)| k.as_str()).chain([key]).collect();
            assert!(
                keys.insert(path.join(".")),
                "{}: {} twice",
                file.display(),
                path.join(".")
            );
            above.push((indent, key.to_owned()));
            seen += 1;
        }
    }
    assert!(seen > 100, "{seen}");
}
