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
        ("pyproject.toml", "license-files = [\"LICENSE.md\"]".to_owned()),
        (".claude-plugin/plugin.json", format!("\"license\": \"{NAME}\"")),
        (".claude-plugin/marketplace.json", format!("\"license\": \"{NAME}\"")),
        ("skills/hark/SKILL.md", format!("license: {NAME}")),
    ] {
        assert!(read(place).contains(&says), "{place} doesn't say {says}");
    }
}
