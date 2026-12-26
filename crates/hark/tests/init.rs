//! Starting a plan: what it makes, and what it asks.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::{
    fs,
    io::{Read, Write},
    process::Stdio,
};

use common::{Did, Repo};

/// The name of an item's file, which has a random part between its id and its title.
fn made(repo: &Repo, id: &str, title: &str) -> Option<String> {
    let files = repo
        .files()
        .into_iter()
        .filter_map(|(path, _)| Some(path.file_name()?.to_str()?.to_owned()));
    files
        .into_iter()
        .find(|n| n.starts_with(&format!("{id}-")) && n.ends_with(&format!("-{title}.md")))
}

/// A repository with no plan, whose user git knows, or doesn't.
fn bare(known: bool) -> Repo {
    let repo = Repo::with_git();
    fs::remove_dir_all(repo.plan()).unwrap();
    if known {
        repo.git(&["config", "user.name", "Ana Lee"]);
        repo.git(&["config", "user.email", "ana@example.com"]);
    } else {
        repo.write("gitconfig", "[init]\n\tdefaultBranch = main\n");
    }
    repo
}

#[test]
fn a_plan_is_made_of_what_was_asked_for() {
    let repo = bare(true);
    let did = repo
        .run(&[
            "init",
            "--yes",
            "--prefix",
            "ace-",
            "--milestone",
            "First light",
            "--hooks",
        ])
        .fine();
    assert!(repo.read(".plan/config.yml").contains("\nid_prefix: ACE-\n"));
    assert_eq!(
        repo.read(".plan/people.yml").trim(),
        "ana:\n  name: Ana Lee\n  emails: [ana@example.com]"
    );
    let name = made(&repo, "ACE-00001", "first-light").unwrap();
    let first = repo.read(&format!(".plan/tasks/000/{name}"));
    assert!(
        first.contains("kind: milestone") && first.contains("title: First light"),
        "{first}"
    );
    let readme = repo.read(".plan/README.md");
    assert!(
        readme.contains(&format!("**[ACE-00001: First light](tasks/000/{name}).**"))
            && readme.contains("hark show ACE-00001")
    );
    assert!(
        repo.path(".git/hooks/commit-msg").exists() && did.out.contains("commit trailers now update the plan"),
        "{did:?}"
    );
    assert!(
        did.out.contains("next: hark new \"A first task\" --parent ACE-00001"),
        "{did:?}"
    );
    repo.run(&["check"]).fine();
    repo.run(&["new", "A first task", "--parent", "ACE-00001"]).fine();
    assert!(repo.run(&["init"]).refused().err.contains("there's a plan already, at"));
}

/// Nobody is asked anything anywhere but in a terminal, and hooks aren't put in unasked.
#[test]
fn defaults_are_taken_where_no_one_can_be_asked() {
    let repo = bare(true);
    let did = repo.run(&["init"]).fine();
    assert!(repo.read(".plan/config.yml").contains("id_prefix: T\n") && repo.path(".plan/people.yml").exists());
    assert!(!repo.path(".git/hooks/commit-msg").exists() && !repo.path(".plan/tasks/000").exists());
    assert!(did.out.ends_with("next: hark new \"A first task\"\n"), "{did:?}");

    let repo = bare(true);
    repo.run(&["init", "--no-me"]).fine();
    assert!(!repo.path(".plan/people.yml").exists());
    let repo = bare(false);
    repo.run(&["init"]).fine();
    assert!(!repo.path(".plan/people.yml").exists());
}

#[test]
fn what_cant_be_is_refused_and_leaves_nothing() {
    let repo = bare(false);
    for (args, said) in [
        (&["init", "--me"][..], "git doesn't know who you are"),
        (&["init", "--prefix", ""], "an empty prefix can't be a prefix"),
        (&["init", "--prefix", "long"], "long can't be a prefix"),
        (&["init", "--prefix", "a1"], "a1 can't be a prefix"),
        (&["init", "--prefix", "a--"], "can't be a prefix"),
        (&["--dir", "/nowhere/at/all/.plan", "init"], "/nowhere"),
    ] {
        let did = repo.run(args);
        assert!(
            did.code != 0 && did.err.contains(said) && !repo.plan().exists(),
            "{args:?}: {did:?}"
        );
    }
    // One that reads like a commit's hash is told of, and taken.
    let did = repo.run(&["init", "--prefix", "d"]).fine();
    assert!(
        did.out
            .contains("warning: ids like D0A3F1 read like a git hash; D- gives D-0A3F1"),
        "{did:?}"
    );

    let outside = tempfile::tempdir().unwrap();
    let place = outside.path().join(".plan");
    let place = place.to_str().unwrap();
    let did = repo.run(&["--dir", place, "init", "--hooks"]).refused();
    assert!(
        did.err
            .contains("isn't in a git repository, so there are no hooks to install"),
        "{did:?}"
    );
    fs::create_dir(place).unwrap();
    fs::write(outside.path().join(".plan/x"), "").unwrap();
    let did = repo.run(&["--dir", place, "init"]).refused();
    assert!(did.err.contains("already exists and isn't empty"), "{did:?}");
    fs::remove_file(outside.path().join(".plan/x")).unwrap();
    repo.run(&["--dir", place, "init"]).fine();
}

/// A plan that's a link to an empty directory elsewhere is refused, and nothing is written there.
#[cfg(unix)]
#[test]
fn a_linked_plan_directory_is_refused() {
    let repo = bare(true);
    let elsewhere = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), repo.plan()).unwrap();
    let did = repo.run(&["init"]).refused();
    assert!(
        did.err.contains("is a symbolic link; a plan is a directory of its own"),
        "{did:?}"
    );
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    assert!(
        fs::symlink_metadata(repo.plan()).unwrap().is_symlink(),
        "the link is left as it was"
    );
}

#[test]
fn from_below_the_top_the_plan_goes_at_the_top() {
    let repo = bare(true);
    fs::create_dir_all(repo.path("a/b")).unwrap();
    let mut run = repo.hark(&["init"]);
    let did: Did = run.current_dir(repo.path("a/b")).output().unwrap().into();
    did.fine();
    assert!(repo.plan().join("config.yml").exists());
}

/// Answer each question as it comes: all that was said, and how it ended.
fn guided(repo: &Repo, args: &[&str], answers: &[&str]) -> (i32, String) {
    guided_while(repo, args, answers, || {})
}

/// The same, doing something while the last question waits for its answer.
fn guided_while(repo: &Repo, args: &[&str], answers: &[&str], mut meanwhile: impl FnMut()) -> (i32, String) {
    let mut command = repo.in_terminal(&[&["init"], args].concat());
    command
        .env("NO_COLOR", "1")
        .env("TERM", "xterm")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut running = command.spawn().unwrap();
    let (mut keys, mut screen) = (running.stdin.take(), running.stdout.take().unwrap());
    let (mut said, mut some, mut answers) = (Vec::new(), [0; 4096], answers.iter());
    while let Ok(many @ 1..) = screen.read(&mut some) {
        said.extend_from_slice(&some[..many]);
        if said.ends_with(b": ") || said.ends_with(b"] ") {
            match (answers.next(), &mut keys) {
                (Some(answer), Some(keys)) => {
                    if answers.len() == 0 {
                        meanwhile();
                    }
                    keys.write_all(format!("{answer}\n").as_bytes()).unwrap();
                    keys.flush().unwrap();
                }
                _ => keys = None,
            }
        }
    }
    let code = running.wait().unwrap().code().unwrap_or(-1);
    assert_eq!(
        answers.len(),
        0,
        "not all were asked for: {}",
        String::from_utf8_lossy(&said)
    );
    (code, String::from_utf8_lossy(&said).replace("\r\n", "\n"))
}

#[test]
fn enter_throughout_gives_a_plan() {
    let repo = bare(true);
    let (code, said) = guided(&repo, &[], &["", "", "", ""]);
    assert!(
        code == 0 && repo.read(".plan/config.yml").contains("id_prefix: T\n"),
        "{said}"
    );
    assert!(
        repo.read(".plan/people.yml").starts_with("ana:") && repo.path(".git/hooks/commit-msg").exists(),
        "{said}"
    );
    assert!(
        said.contains("as ana, Ana Lee <ana@example.com>?") && said.contains("ids will look like T00001"),
        "{said}"
    );
}

#[test]
fn each_answer_is_taken_and_a_bad_one_asked_again() {
    let repo = bare(true);
    let answers = ["toolong", "d", "n", "wq", "Not OK", "@Lee", "n", "First light"];
    let (code, said) = guided(&repo, &[], &answers);
    assert!(
        code == 0 && said.contains("toolong can't be a prefix") && said.contains("Use D anyway? [y/N]"),
        "{said}"
    );
    assert!(repo.read(".plan/config.yml").contains("id_prefix: WQ\n"), "{said}");
    assert!(repo.read(".plan/people.yml").starts_with("lee:\n"), "{said}");
    assert!(
        !repo.path(".git/hooks/commit-msg").exists() && made(&repo, "WQ00001", "first-light").is_some(),
        "{said}"
    );

    // What a flag settles isn't asked.
    let repo = bare(true);
    let (code, said) = guided(&repo, &["--prefix", "x", "--no-hooks", "--milestone", "One"], &["no"]);
    assert!(
        code == 0 && !repo.path(".plan/people.yml").exists() && made(&repo, "X00001", "one").is_some(),
        "{said}"
    );
    let repo = bare(false);
    let (code, said) = guided(&repo, &[], &["", "", ""]);
    assert!(
        code == 0 && said.contains("git doesn't know who you are yet; add yourself later with: hark people add --me"),
        "{said}"
    );
}

/// Another `init`, or a `git pull`, can bring a plan while this one waits for its answers.
#[test]
fn a_plan_made_while_it_asked_is_left_alone() {
    let repo = bare(true);
    let mut theirs = Vec::new();
    let (code, said) = guided_while(&repo, &[], &["", "", "", "Mine"], || {
        repo.run(&["init", "--prefix", "WQ", "--milestone", "Theirs"]).fine();
        repo.write(".plan/README.md", "# What they wrote\n");
        theirs = repo.files();
    });
    assert!(
        code == 1 && said.contains("already exists and isn't empty"),
        "{code}: {said}"
    );
    assert!(!theirs.is_empty());
    assert_eq!(repo.files(), theirs);
}

#[test]
fn of_several_at_once_one_makes_the_plan() {
    let repo = bare(true);
    let started: Vec<_> = ["WQ", "XY", "ZZ", "QQ", "WW", "YY"]
        .into_iter()
        .map(|prefix| {
            let mut init = repo.hark(&["init", "--prefix", prefix, "--milestone", prefix]);
            let init = init.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
            (prefix, init)
        })
        .collect();
    let ended: Vec<(&str, Did)> = started
        .into_iter()
        .map(|(prefix, init)| (prefix, init.wait_with_output().unwrap().into()))
        .collect();
    let made: Vec<&str> = ended.iter().filter(|(_, did)| did.code == 0).map(|(p, _)| *p).collect();
    assert_eq!(made.len(), 1, "{ended:?}");
    let config = repo.read(".plan/config.yml");
    assert!(
        config.contains(&format!("id_prefix: {}\n", made.concat())),
        "{config} {ended:?}"
    );
    repo.run(&["check"]).fine();
    assert!(repo.run(&["list"]).out.contains(&format!("{}00001", made.concat())));
}

/// What can't be finished is taken away again: all that it made, and the directory only if that's new too.
#[test]
fn a_plan_that_fails_partway_leaves_nothing() {
    let repo = bare(true);
    let fails = ["init", "--milestone", "One\nTwo"];
    repo.run(&fails).refused();
    assert!(!repo.plan().exists());
    fs::create_dir(repo.plan()).unwrap();
    repo.run(&fails).refused();
    assert_eq!(fs::read_dir(repo.plan()).unwrap().count(), 0);
}

/// The hooks go in the repository that the plan is in, from wherever init was run, and work there.
#[test]
fn hooks_go_in_the_plans_repository_from_anywhere() {
    let repo = bare(true);
    fs::create_dir_all(repo.path("src/deep")).unwrap();
    let mut hark = repo.hark(&["--dir", "../../.plan", "init", "--yes", "--prefix", "T", "--hooks"]);
    let did: Did = hark.current_dir(repo.path("src/deep")).output().unwrap().into();
    assert!(did.out.contains("commit trailers now update the plan"), "{did:?}");
    assert!(repo.path(".git/hooks/commit-msg").exists(), "{did:?}");
    assert!(!repo.path("src/deep/.git").exists() && !repo.path("src/deep/.plan").exists());
    let new = repo.run(&["new", "First", "--ids"]).fine();
    assert_eq!(new.out.trim(), "T00001");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qm", "First\n\nFixes: T00001"]);
    assert!(repo.run(&["show", "T00001"]).fine().out.contains("task, done"));
}

/// Some projects ignore every name that begins with a dot, as Linux does. A plan there would never be committed.
#[test]
fn its_said_when_git_ignores_the_plan() {
    let repo = Repo::new();
    repo.git(&["init", "-q"]).fine();
    let init = ["init", "--prefix", "T", "--no-hooks", "--no-me", "--yes"];
    let why = "git ignores new files in the plan, so they won't be committed: .gitignore:1 says .*";
    let again = || std::fs::remove_dir_all(repo.path(".plan")).unwrap();
    std::fs::remove_dir_all(repo.path(".plan")).ok();
    repo.write(".gitignore", ".*\n!.gitignore\n");
    assert!(repo.run(&init).fine().out.contains(why));
    let said = |args: &[&str]| {
        let did = repo.run(args).fine();
        format!("{}{}", did.out, did.err)
    };
    assert!(said(&["check"]).contains(why));
    // One added by force says nothing of the next.
    repo.git(&["add", "-f", ".plan"]).fine();
    assert!(said(&["check"]).contains(why));
    // What it says to do puts it right.
    repo.write(".gitignore", ".*\n!.gitignore\n!.plan/\n");
    assert!(!said(&["check"]).contains("ignores"));
    let asked = ["check-ignore", "-q", ".plan/tasks/000/x.md"];
    assert_eq!(repo.command("git").args(asked).status().unwrap().code(), Some(1));
    // Someone who keeps a plan to themselves is told once, not at each check.
    again();
    repo.write(".gitignore", "x\n");
    repo.write(".git/info/exclude", ".plan/\n");
    assert!(repo.run(&init).fine().out.contains("git ignores new files in the plan"));
    assert!(!said(&["check"]).contains("ignores"));
}
