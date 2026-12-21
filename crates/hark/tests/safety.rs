//! What a repository that isn't yours could do to you, and may not.
#![cfg(unix)]
#![allow(clippy::disallowed_methods, clippy::unwrap_used)]

use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
};

use common::Repo;

mod common;

const MINE: &str = "what was there before\n";

/// A repository with an item, and beside it, outside it, a file of the user's.
fn repo() -> (Repo, tempfile::TempDir) {
    let (repo, outside) = (Repo::with_git(), tempfile::tempdir().unwrap());
    repo.task("T00001");
    fs::write(outside.path().join("mine.md"), MINE).unwrap();
    (repo, outside)
}

#[test]
fn a_graph_isnt_written_through_the_repositorys_symlinks() {
    let (repo, outside) = repo();
    symlink(outside.path().join("mine.md"), repo.path("linked.md")).unwrap();
    symlink(outside.path(), repo.path("docs")).unwrap();
    symlink(outside.path().join("nothing"), repo.path("dangling.md")).unwrap();
    fs::create_dir(repo.path("sub")).unwrap();
    for at in [
        "linked.md",
        "docs/mine.md",
        "docs/new.md",
        "dangling.md",
        "./docs/mine.md",
        "sub/../docs/mine.md",
    ] {
        let did = repo.run(&["graph", "-o", at]).refused();
        assert!(did.err.contains("is a symlink in the repository"), "{at}: {did:?}");
    }
    assert_eq!(fs::read_to_string(outside.path().join("mine.md")).unwrap(), MINE);
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
}

#[test]
fn a_graph_goes_anywhere_else_it_is_sent() {
    let (repo, outside) = repo();
    let away = outside.path().join("out.md");
    for at in ["plan.md", "./plan.md", away.to_str().unwrap()] {
        repo.run(&["graph", "-o", at]).fine();
    }
    assert!(repo.read("plan.md").contains("T00001") && fs::read_to_string(&away).unwrap().contains("T00001"));
    // Over what's there, which keeps what may be done with it.
    fs::set_permissions(&away, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(&away, MINE).unwrap();
    repo.run(&["graph", "-o", away.to_str().unwrap()]).fine();
    assert!(fs::read_to_string(&away).unwrap().contains("T00001"));
    assert_eq!(fs::metadata(&away).unwrap().permissions().mode() & 0o777, 0o600);
    // The user's own symlink, outside the repository, to a directory.
    symlink(outside.path(), outside.path().join("way")).unwrap();
    repo.run(&["graph", "-o", outside.path().join("way/there.md").to_str().unwrap()])
        .fine();
    assert!(outside.path().join("there.md").exists());
    let did = repo.run(&["graph", "--format", "mermaid", "-o", "/dev/stdout"]).fine();
    assert!(did.out.contains("T00001"), "{did:?}");
}

/// Mermaid's and Graphviz's programs read settings from where they start, and Mermaid's runs them.
#[test]
fn a_picture_is_drawn_away_from_the_repository() {
    for (renderer, program) in [("mermaid", "mmdc"), ("graphviz", "dot")] {
        let (repo, tools) = repo();
        repo.write(".puppeteerrc.cjs", "throw new Error('run')");
        let stand_in = tools.path().join(program);
        let say = "#!/bin/sh\npwd -P > \"$SAID\"\ncat .puppeteerrc.json >> \"$SAID\"\nfor a; do case $a in *.svg) echo drawn > \"$a\";; esac; done\necho drawn\n";
        fs::write(&stand_in, say).unwrap();
        fs::set_permissions(&stand_in, fs::Permissions::from_mode(0o755)).unwrap();
        let said = tools.path().join("said");
        let path = format!("{}:/usr/bin:/bin", tools.path().display());
        let mut command = repo.hark(&["graph", "--format", "svg", "--renderer", renderer, "-o", "out.svg"]);
        let did: common::Did = command.env("PATH", path).env("SAID", &said).output().unwrap().into();
        did.fine();
        assert_eq!(repo.read("out.svg"), "drawn\n");
        let said = fs::read_to_string(said).unwrap();
        let (place, settings) = said.split_once('\n').unwrap();
        assert!(
            !place.starts_with(repo.dir.path().canonicalize().unwrap().to_str().unwrap()),
            "{program} started in {place}"
        );
        assert_eq!(settings, "{}", "which ends Puppeteer's search for settings");
    }
}

#[test]
fn hooks_arent_installed_through_a_symlink_the_clone_brought() {
    let (repo, outside) = repo();
    symlink(outside.path(), repo.path("githooks")).unwrap();
    repo.git(&["config", "core.hooksPath", "githooks"]);
    let did = repo.run(&["hooks", "install"]).refused();
    assert!(did.err.contains("is a symlink in the repository"), "{did:?}");
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
}
