//! Whatever way hark is had, its license comes along.
#![allow(clippy::unwrap_used)]

use std::{fs, path::Path};

const NAME: &str = "FSL-1.1-MIT";

fn top() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap()
}

fn read(place: &str) -> String {
    fs::read_to_string(top().join(place)).unwrap_or_else(|why| format!("{place}: {why}"))
}

#[test]
fn every_crate_and_the_skill_have_the_license_in_them() {
    let license = read("LICENSE.md");
    assert!(license.contains(NAME), "{license}");
    let mut copies = vec!["skills/hark".to_owned()];
    for package in fs::read_dir(top().join("crates")).unwrap() {
        let name = package.unwrap().file_name().into_string().unwrap();
        // One that's never published needs none.
        if !read(&format!("crates/{name}/Cargo.toml")).contains("\npublish = false\n") {
            copies.push(format!("crates/{name}"));
        }
    }
    assert_eq!(copies.len(), 6, "{copies:?}");
    for copy in copies {
        let found = read(&format!("{copy}/LICENSE.md"));
        assert!(
            found == license,
            "{copy}/LICENSE.md isn't what LICENSE.md is: copy it there"
        );
    }
}

#[test]
fn everything_that_names_the_license_names_the_same_one() {
    for (place, says) in [
        ("Cargo.toml", format!("license = \"{NAME}\"")),
        ("pyproject.toml", format!("license = \"{NAME}\"")),
        (
            "pyproject.toml",
            "license-files = [\"LICENSE.md\", \"THIRD-PARTY-LICENSES.md\"]".to_owned(),
        ),
        (".claude-plugin/plugin.json", format!("\"license\": \"{NAME}\"")),
        (".claude-plugin/marketplace.json", format!("\"license\": \"{NAME}\"")),
        ("skills/hark/SKILL.md", format!("license: {NAME}")),
    ] {
        assert!(read(place).contains(&says), "{place} doesn't say {says}");
    }
}

/// The notices are of every system that hark is built for.
#[test]
fn the_notices_are_of_every_target() {
    let about = read("about.toml");
    let targets = read("scripts/targets");
    // The lines that list them: linux="…", mac="…" and windows="…".
    let named: Vec<&str> = targets
        .lines()
        .filter_map(|l| ["linux=", "mac=", "windows="].iter().find_map(|n| l.strip_prefix(n)))
        .flat_map(|l| l.split('"').nth(1).unwrap_or_default().split_whitespace())
        .collect();
    assert_eq!(named.len(), 6, "{named:?}");
    for target in named {
        assert!(
            about.contains(&format!("\"{target}\"")),
            "about.toml leaves out {target}"
        );
    }
    let notices = read("THIRD-PARTY-LICENSES.md");
    assert!(
        notices.starts_with("# Third-party licenses") && notices.contains("ratatui"),
        "{notices:.200}"
    );
}
