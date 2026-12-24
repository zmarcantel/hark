//! The skill's own script: it runs the hark that's installed when that can stand in for the one it was released
//! with, and never one from inside the repository.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{fs, os::unix::fs::PermissionsExt, path::Path};

use common::{Did, Repo};
use tempfile::TempDir;

fn top() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap()
}

const SCRIPT: &str = "skills/hark/scripts/hark";

/// The version the skill is pinned to, and each platform's checksum.
fn pins() -> (String, Vec<String>) {
    let text = fs::read_to_string(top().join("skills/hark/scripts/wheels")).unwrap();
    let mut version = String::new();
    let mut sums = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words[..] {
            ["version", v] => v.clone_into(&mut version),
            [_, sum, _] => sums.push(sum.to_owned()),
            _ => {}
        }
    }
    (version, sums)
}

fn program(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("#!/bin/sh\n{text}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A hark that answers `--version` with `said`, says `name` otherwise, and leaves a mark that it ran.
fn stand_in(path: &Path, said: &str, name: &str) {
    let mark = path.with_extension("ran");
    program(
        path,
        &format!(
            "touch '{}'\n[ \"$1\" = --version ] && {{ echo '{said}'; exit 0; }}\necho {name} \"$@\"",
            mark.display()
        ),
    );
}

struct Place {
    repo: Repo,
    away: TempDir,
}

impl Place {
    /// A repository, and a cache that holds the skill's own copy already, so that nothing is fetched.
    fn new() -> Place {
        let repo = Repo::with_git();
        let away = TempDir::new().unwrap();
        let (version, sums) = pins();
        for sum in sums {
            stand_in(
                &away.path().join(format!("cache/{version}-{sum}/hark")),
                &format!("hark {version}"),
                "own",
            );
        }
        Place { repo, away }
    }

    fn run(&self, path: &str) -> Did {
        self.repo
            .command(top().join(SCRIPT))
            .args(["next", "--all"])
            .env("PATH", path)
            .env("HARK_CACHE", self.away.path().join("cache"))
            .env_remove("HARK_SKILL_CHOSE")
            .current_dir(self.repo.path("."))
            .output()
            .unwrap()
            .into()
    }

    /// Which one ran, with an installed hark that says `said`.
    fn with(&self, said: &str) -> String {
        let bin = self.away.path().join("bin");
        stand_in(&bin.join("hark"), said, "installed");
        let did = self.run(&format!("{}:/usr/bin:/bin", bin.display())).fine();
        did.out.split_whitespace().next().unwrap_or_default().to_owned()
    }
}

#[test]
fn an_installed_hark_is_run_when_it_can_stand_in() {
    let (version, _) = pins();
    let numbers: Vec<u64> = version.split('.').map(|n| n.parse().unwrap()).collect();
    let [major, minor, patch] = numbers[..] else {
        panic!("{version}")
    };
    let place = Place::new();
    assert_eq!(place.run("/usr/bin:/bin").fine().out, "own next --all\n");
    let mut cases = vec![
        (version.clone(), "installed"),
        (format!("{major}.{minor}.{}", patch + 1), "installed"),
        // A plan that has been migrated can only be read by a newer one than the skill's.
        (format!("{major}.{}.0", minor + 1), "installed"),
        (format!("{}.0.0", major + 1), "installed"),
        (format!("{major}.{minor}.{}-rc1", patch + 1), "own"),
        (format!("{version}.1"), "own"),
    ];
    if patch > 0 {
        cases.push((format!("{major}.{minor}.{}", patch - 1), "own"));
    }
    if minor > 0 {
        cases.push((format!("{major}.{}.99", minor - 1), "own"));
    }
    for (said, ran) in cases {
        assert_eq!(place.with(&format!("hark {said}")), ran, "{said}");
    }
    // Something else of that name.
    assert_eq!(place.with(&format!("other {version}")), "own");
}

/// A program a clone brings, where PATH would find it, is never run: not even to ask its version.
#[test]
fn a_hark_inside_the_repository_is_never_run() {
    let (version, _) = pins();
    let place = Place::new();
    let theirs = place.repo.path("tools/hark");
    stand_in(&theirs, &format!("hark {version}"), "theirs");
    let tools = place.repo.path("tools");
    let deep = place.repo.path("src/deep");
    fs::create_dir_all(&deep).unwrap();
    for path in [
        format!("{}:/usr/bin:/bin", tools.display()),
        "tools:/usr/bin:/bin".to_owned(),
        ".:/usr/bin:/bin".to_owned(),
    ] {
        let did: Did = place
            .repo
            .command(top().join(SCRIPT))
            .arg("next")
            .env("PATH", &path)
            .env("HARK_CACHE", place.away.path().join("cache"))
            .env_remove("HARK_SKILL_CHOSE")
            .current_dir(if path.starts_with('.') { &tools } else { &deep })
            .output()
            .unwrap()
            .into();
        assert_eq!(did.fine().out, "own next\n", "{path}");
        assert!(!theirs.with_extension("ran").exists(), "{path}");
    }

    // One of yours after it is.
    let bin = place.away.path().join("bin");
    stand_in(&bin.join("hark"), &format!("hark {version}"), "installed");
    let path = format!("{}:{}:/usr/bin:/bin", tools.display(), bin.display());
    assert_eq!(place.run(&path).fine().out, "installed next --all\n");
    assert!(!theirs.with_extension("ran").exists());
}

/// A copy of the script itself on PATH doesn't look for itself again and again.
#[test]
fn the_script_on_path_runs_its_own() {
    let place = Place::new();
    let bin = place.away.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(top().join(SCRIPT), bin.join("hark")).unwrap();
    let did = place.run(&format!("{}:/usr/bin:/bin", bin.display()));
    assert_eq!(did.fine().out, "own next --all\n");
}
