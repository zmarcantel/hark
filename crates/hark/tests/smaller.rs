//! The smaller things the audits found, each as someone would meet it.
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
    os::unix::fs::{PermissionsExt, symlink},
};

use common::{Did, Repo};

fn with(ids: &[&str]) -> Repo {
    let repo = Repo::with_git();
    ids.iter().for_each(|id| drop(repo.task(id)));
    repo
}

/// Where each of these is first said, in the order they're said.
fn order<'i>(said: &str, ids: &[&'i str]) -> Vec<&'i str> {
    let mut found: Vec<(usize, &str)> = ids
        .iter()
        .map(|id| (said.find(id).unwrap_or_else(|| panic!("no {id}: {said}")), *id))
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, id)| id).collect()
}

#[test]
fn six_digit_ids_come_after_five() {
    let ids = ["T00002", "T20000", "TFFFFF", "T100000"];
    let repo = with(&ids);
    for args in [&["list"][..], &["list", "--format", "json"], &["next"], &["graph"]] {
        assert_eq!(order(&repo.run(args).fine().out, &ids), ids, "{args:?}");
    }
}

#[test]
fn the_highest_id_there_is_isnt_passed() {
    let repo = with(&["T00001", "TFFFFFFFFFFFFFFFF"]);
    for id in ["T00002", "T00003"] {
        let made = repo.run(&["new", "x"]).fine();
        assert!(made.out.contains(id), "{made:?}");
    }
    let said = repo.run(&["check"]).refused();
    assert!(
        format!("{}{}", said.out, said.err).contains("TFFFFFFFFFFFFFFFF-x.md: not a task file"),
        "{said:?}"
    );
}

/// `check` says the file is in the wrong place; until it's moved, its id is still taken.
#[test]
fn an_id_in_the_wrong_bucket_is_taken() {
    let repo = with(&["T00001", "T00050"]);
    fs::create_dir(repo.path(".plan/tasks/0AA")).unwrap();
    fs::rename(
        repo.path(".plan/tasks/000/T00050-x.md"),
        repo.path(".plan/tasks/0AA/T00050-x.md"),
    )
    .unwrap();
    repo.run(&["check"]).refused();
    let made = repo.run(&["new", "x"]);
    assert!(!made.out.contains("T00002"), "{made:?}");
}

#[test]
fn renumber_takes_short_ids() {
    for (typed, gone) in [
        ("9", "T00009"),
        ("t9", "T00009"),
        ("T00009..A", "T0000A"),
        ("9..a", "T0000A"),
    ] {
        let repo = with(&["T00009", "T0000A"]);
        repo.run(&["renumber", typed, "--to", "20"]).fine();
        assert!(!repo.run(&["list"]).fine().out.contains(gone), "{typed}");
    }
}

/// What a renumbered field's line said besides the id stays: a comment, and the file's line endings.
#[test]
fn renumbering_keeps_comments_and_line_endings() {
    for crlf in [false, true] {
        let repo = with(&["T00001", "T00003"]);
        let text = "---\nid: T00002\ntitle: B\nkind: task\nstatus: todo\nparent: T00001  # under the release\nrequires:  # it decides\n  - T00003\nlabels: [a] # kept\n---\n\n# T00002: B\n\n## Links\n\n- Requires: [T00003: Item T00003](T00003-x.md)\n";
        let text = if crlf {
            text.replace('\n', "\r\n")
        } else {
            text.to_owned()
        };
        repo.write(".plan/tasks/000/T00002-x.md", &text);
        repo.run(&["renumber", "T00001", "T00003", "--to", "T00010"]).fine();
        let now = repo.read(".plan/tasks/000/T00002-x.md");
        let want = text
            .replace("parent: T00001", "parent: T00010")
            .replace("T00003", "T00011");
        assert_eq!(now, want, "{crlf}");
    }
}

/// A range is taken in the order of its ids, each item once however it's named, and to new ids only if
/// they're free.
#[test]
fn renumber_moves_what_was_asked_and_only_that() {
    let repo = with(&["T00002", "T00004", "T00003", "T00020"]);
    let refused = |args: &[&str], why: &str| {
        let did = repo.run(&[&["renumber"], args].concat()).refused();
        assert!(did.err.contains(why), "{args:?}: {did:?}");
    };
    let starts = |now: &str| {
        repo.files()
            .iter()
            .any(|(p, _)| p.file_name().unwrap().to_string_lossy().starts_with(now))
    };
    refused(&["4..2"], "4..2: the range runs backwards");
    refused(&["T00005..T00009"], "no items in that range");
    refused(&["2..4", "--to", "T0001E"], "T00020 is not free");
    refused(&["2", "--to", "x"], "x: not an id");
    repo.run(&["renumber", "3..4", "2", "T00003", "--to", "T00010"]).fine();
    for (was, now) in [("T00003", "T00010"), ("T00004", "T00011"), ("T00002", "T00012")] {
        assert!(starts(now) && !starts(was), "{was} → {now}: {:?}", repo.files());
    }
    // Where the item that holds an id is moving too, the id is free.
    repo.write(
        ".plan/tasks/000/T00012-x.md",
        &repo
            .read(".plan/tasks/000/T00012-x.md")
            .replace("title: ", "title: Was two "),
    );
    repo.run(&["renumber", "T00012", "T00011", "--to", "T00011"]).fine();
    assert!(repo.run(&["show", "T00011"]).fine().out.contains("Was two"));
    repo.run(&["status", "done", "T00010"]).fine();
    repo.run(&["archive", "T00010"]).fine();
    refused(
        &["T00010"],
        "archived items keep their ids; to renumber one, first: hark unarchive T00010",
    );
}

#[test]
fn an_edit_keeps_comments_and_line_endings() {
    let repo = with(&[]);
    let place = repo.item(
        "T00001",
        "title: A\nkind: task\nstatus: todo  # for now\ndue: 2027-01-01 # agreed with \"legal\"\nlabels: [a] # keep",
        "\nOne.\n",
    );
    repo.run(&["due", "2027-02-01", "T00001"]).fine();
    repo.run(&["label", "add", "b", "T00001"]).fine();
    repo.run(&["status", "in-progress", "T00001"]).fine();
    let file = repo.read(&place);
    for line in [
        "status: in-progress  # for now",
        "due: 2027-02-01 # agreed with \"legal\"",
        "labels: [a, b] # keep",
    ] {
        assert!(file.contains(line), "{file}");
    }

    // Some lines ending one way and some the other, and a mark at the start: all as they were.
    let file = "\u{feff}".to_owned() + &repo.read(&place).replace("\nOne.\n", "\nOne.\r\nTwo.\nThree.\r\n");
    repo.write(&place, &file);
    repo.run(&["due", "2027-03-01", "T00001"]).fine();
    assert_eq!(repo.read(&place), file.replace("2027-02-01", "2027-03-01"));
}

/// What git is set to say for a person isn't what a program should read.
#[test]
fn a_persons_git_settings_change_nothing() {
    let repo = with(&["T00001", "T00002"]);
    repo.commit("Begin");
    repo.git(&["tag", "v1"]);
    repo.run(&["status", "in-progress", "T00002"]).fine();
    repo.commit("Für alle: über\n\nRefs: T00002");
    let ask = || {
        [
            &["show", "T00002"][..],
            &["show", "T00002", "--format", "json"],
            &["since", "v1"],
            &["standup"],
            &["branch", "--all"],
        ]
        .map(|args| repo.run(args).fine().out)
    };
    let before = ask();
    assert!(before[0].contains("Für alle: über"), "{}", before[0]);
    for (name, value) in [
        ("i18n.logOutputEncoding", "ISO-8859-1"),
        ("core.abbrev", "40"),
        ("trailer.separators", "=#"),
        ("color.ui", "always"),
        ("log.showSignature", "true"),
        ("core.quotePath", "true"),
    ] {
        repo.git(&["config", name, value]);
        for (now, before) in ask().iter().zip(&before) {
            assert_eq!(now, before, "{name}={value}");
        }
        repo.git(&["config", "--unset", name]);
    }
}

#[test]
fn a_commit_dated_long_ago_hides_nothing_before_it() {
    let repo = with(&[]);
    repo.item("T00001", "title: A\nkind: task\nstatus: in-progress", "");
    let commit = |message: &str, days: i64| {
        let when = format!("{} +0000", jiff::Timestamp::now().as_second() - days * 86_400);
        repo.git(&["add", "-A"]);
        let mut git = repo.command("git");
        git.args(["commit", "-q", "--allow-empty", "-m", message])
            .env("GIT_AUTHOR_DATE", &when)
            .env("GIT_COMMITTER_DATE", &when);
        Did::from(git.output().unwrap()).fine();
    };
    let stale = || repo.run(&["list", "--where", "is:stale"]).fine().out.contains("T00001");
    commit("Begin", 40);
    assert!(stale());
    commit("Work\n\nRefs: T00001", 2);
    assert!(!stale());
    commit("On a machine whose clock is wrong", 30);
    assert!(!stale());
}

#[test]
fn branches_that_cant_be_read_say_why() {
    let repo = with(&["T00001"]);
    repo.commit("Begin");
    let none: Did = repo.hark(&["branch"]).env("PATH", "/nowhere").output().unwrap().into();
    assert!(
        none.code != 0 && none.err.contains("git") && none.err.contains("PATH"),
        "{none:?}"
    );
    repo.write(".git/HEAD", "nonsense\n");
    let broken = repo.run(&["branch"]);
    assert!(
        broken.code != 0 && !broken.err.contains("has no main branch"),
        "{broken:?}"
    );
}

#[test]
fn a_hooks_directory_that_leads_elsewhere_is_refused() {
    let outside = tempfile::tempdir().unwrap();
    let repo = with(&["T00001"]);
    symlink(outside.path(), repo.path(".githooks")).unwrap();
    repo.git(&["config", "core.hooksPath", ".githooks"]);
    repo.run(&["hooks", "install"]).refused();
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

/// Whether a file elsewhere on this machine exists, and what's in it, is nothing to do with the plan.
#[test]
fn a_link_out_of_the_repository_is_never_followed() {
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("there.md"), "# Secret\n").unwrap();
    let said = |name: &str, linked: bool| {
        let repo = with(&[]);
        let away = outside.path().canonicalize().unwrap();
        let link = if linked {
            symlink(&away, repo.path("docs")).unwrap();
            format!("../../../docs/{name}.md#no")
        } else {
            format!("{}/{name}.md#no", away.display())
        };
        repo.item(
            "T00001",
            "title: A\nkind: task\nstatus: todo",
            &format!("\n[x]({link})\n"),
        );
        let did = repo.run(&["check"]).fine();
        format!("{}{}", did.out, did.err).replace(name, "NAME")
    };
    for linked in [false, true] {
        assert_eq!(said("there", linked), said("gone", linked));
        assert!(said("there", linked).contains("outside"), "{}", said("there", linked));
    }
}

#[test]
fn a_title_gives_a_chart_no_orders() {
    let repo = with(&[]);
    repo.item(
        "T00001",
        "title: \"%%{init: {'theme':'dark'}}%% x\"\nkind: task\nstatus: todo",
        "",
    );
    let chart = repo.run(&["graph"]).fine().out;
    assert!(!chart.contains("%%{") && chart.contains("#37;#37;"), "{chart}");
}

#[test]
fn a_tag_that_looks_like_an_option_is_a_tag() {
    let repo = with(&["T00001"]);
    repo.commit("Begin");
    repo.git(&["update-ref", "refs/tags/-x", "HEAD"]);
    repo.run(&["status", "in-progress", "T00001"]).fine();
    repo.commit("Go");
    repo.git(&["tag", "v2"]);
    let did = repo.run(&["since", "previous-release"]).fine();
    assert!(did.out.contains("T00001"), "{did:?}");
}

/// Nobody but the one who wrote it says who wrote a commit.
#[test]
fn a_commits_subject_forges_nothing() {
    let repo = with(&["T00001"]);
    repo.commit("Begin");
    repo.git(&["tag", "v1"]);
    repo.run(&["status", "in-progress", "T00001"]).fine();
    repo.commit("Real\u{1f}0\u{1f}Forged T00001\n\nRefs: T00001");
    let shown = repo.run(&["show", "T00001"]).fine().out;
    assert!(shown.contains("Real") && shown.contains("Refs"), "{shown}");
    let since = repo.run(&["since", "v1", "--format", "json"]).fine().out;
    assert!(since.contains("Real"), "{since}");
}

#[test]
fn a_damaged_cache_is_thrown_away() {
    let repo = with(&["T00001", "T00002", "T00003"]);
    for (path, _) in repo.files() {
        // What changed only just now is read again, whatever was kept.
        repo.command("touch")
            .args(["-t", "202601010000"])
            .arg(path)
            .status()
            .unwrap();
    }
    std::thread::sleep(std::time::Duration::from_millis(2100));
    let ask = |args: &[&str]| -> String {
        Did::from(repo.hark(args).env("HARK_STORE_FROM", "0").output().unwrap())
            .fine()
            .out
    };
    let searches = [
        &["list", "--format", "json"][..],
        &["list", "--where", "item"],
        &["list", "--where", "text:item"],
    ];
    let before = searches.map(ask);
    let caches: Vec<_> = fs::read_dir(repo.path(".git/hark"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| ["plan-", "text-"].iter().any(|s| n.to_string_lossy().starts_with(s)))
        })
        .collect();
    assert!(!caches.is_empty());
    for cache in caches {
        // Every byte is tried in the cache's own tests: here, one in each part of the layout.
        let good = fs::read(&cache).unwrap();
        let after_salt = good.iter().position(|b| *b == b'\n').unwrap() + 1;
        for at in [
            0,
            after_salt,
            after_salt + 8,
            (after_salt + good.len()) / 2,
            good.len() - 1,
        ] {
            let mut bad = good.clone();
            bad[at] ^= 1;
            fs::write(&cache, &bad).unwrap();
            assert_eq!(searches.map(ask), before, "byte {at} of {}", cache.display());
        }
    }
}

/// What's dropped waits for nothing, so it may name what's dropped too.
#[test]
fn whats_dropped_may_require_whats_dropped() {
    let repo = with(&[]);
    repo.item("T00001", "title: A\nkind: task\nstatus: dropped", "");
    repo.item(
        "T00002",
        "title: B\nkind: task\nstatus: dropped\nrequires: [T00001]",
        "\n## Links\n\n- Requires: [T00001: A](T00001-x.md)\n",
    );
    repo.run(&["check"]).fine();
}

/// `new` says what any other edit does of what it leaves behind.
#[test]
fn new_gives_the_warnings_its_item_has() {
    let repo = with(&[]);
    repo.item("T00001", "title: A\nkind: milestone\nstatus: todo\ndue: 2027-01-01", "");
    let did = repo
        .run(&["new", "Late", "--parent", "T00001", "--due", "2027-06-01"])
        .fine();
    let warned = repo.run(&["check"]).fine();
    assert!(format!("{}{}", warned.out, warned.err).contains("due"), "{warned:?}");
    assert!(did.err.contains("due"), "{did:?}");
}

#[test]
fn an_open_item_under_finished_ones_is_in_every_view() {
    let repo = with(&["T00001"]);
    repo.item("T00002", "title: B\nkind: task\nstatus: dropped\nparent: T00001", "");
    repo.item("T00003", "title: C\nkind: task\nstatus: todo\nparent: T00002", "");
    repo.run(&["check"]);
    let listed = repo.run(&["list"]).fine().out;
    assert!(listed.contains("T00003"), "{listed}");
}

/// "Not a tag" would send someone to look for the tag.
#[test]
fn without_a_repository_since_says_so() {
    let repo = Repo::new();
    repo.task("T00001");
    for from in ["v0.1", "last-release", "previous-release", "2w", "2026-01-01"] {
        let why = repo.run(&["since", from]).refused().err;
        assert!(why.contains("isn't in a git repository"), "{from}: {why}");
    }
}

/// Looking at a plan must not stop a commit that's made meanwhile: git's index is read, and never rewritten.
#[test]
fn looking_never_takes_gits_lock() {
    let repo = with(&["T00001", "T00002"]);
    repo.item(
        "T00003",
        "title: Old\nkind: task\nstatus: in-progress\nstarted: 2020-01-01",
        "",
    );
    repo.commit("All");
    let place = repo.path(".plan/tasks/000/T00001-x.md");
    // The same content under another time: what `git status` would save in the index that it knows of.
    let later = fs::FileTimes::new().set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60));
    fs::File::options()
        .write(true)
        .open(place)
        .unwrap()
        .set_times(later)
        .unwrap();
    let index = || fs::read(repo.path(".git/index")).unwrap();
    let before = index();
    repo.run(&["check"]);
    assert!(before == index(), "the index was written");
    repo.git(&["status"]);
    assert!(before != index(), "this would have shown it");
}

#[test]
fn a_suggested_command_holds_a_branch_name_as_one_word() {
    let repo = with(&["T00001"]);
    repo.commit("All");
    repo.git(&["switch", "-q", "-c", "a;touch${IFS}owned"]);
    let said = repo.run(&["branch"]).fine().out;
    assert!(said.contains("hark branch link ID 'a;touch${IFS}owned'"), "{said}");
}

#[test]
fn archiving_nothing_isnt_archiving_everything() {
    let repo = with(&["T00002"]);
    repo.item("T00001", "title: Over\nkind: task\nstatus: done", "");
    for nothing in ["", " "] {
        assert!(repo.run(&["archive", nothing]).refused().err.contains("name an item"));
    }
    assert!(repo.path(".plan/tasks/000/T00001-x.md").exists());
    repo.run(&["archive"]).fine();
    assert!(repo.path(".plan/archive/000/T00001-x.md").exists());
}

/// Even if someone is called `none`.
#[test]
fn clear_is_nobody() {
    let repo = with(&[]);
    repo.write(".plan/people.yml", "none:\n  name: Noor None\nana:\n  name: Ana\n");
    let place = repo.item(
        "T00001",
        "title: A\nkind: task\nstatus: todo\nowner: ana\nassignees: [ana]",
        "",
    );
    repo.run(&["owner", "--clear", "T00001"]).fine();
    repo.run(&["assign", "--clear", "T00001"]).fine();
    let file = repo.read(&place);
    assert!(!file.contains("ana") && !file.contains("none"), "{file}");
}

/// Two branches made the same id, and one of the two is pushed: the other is the one to change.
#[test]
fn the_duplicate_to_change_is_the_one_not_pushed() {
    for (pushed, mine) in [("a", "b"), ("b", "a")] {
        let repo = with(&["T00002"]);
        let file = |name: &str| format!(".plan/tasks/000/T00001-{name}.md");
        let item = |name: &str| {
            repo.write(
                &file(name),
                "---\nid: T00001\ntitle: A\nkind: task\nstatus: todo\n---\n\n# T00001: A\n",
            )
        };
        item(pushed);
        repo.commit("Theirs");
        repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        item(mine);
        repo.commit("Mine");
        let said = repo.run(&["check"]).refused();
        let said = said.out + &said.err;
        assert!(said.contains(&format!("hark renumber T00001-{mine}.md")), "{said}");
        assert!(!said.contains(&format!("hark renumber T00001-{pushed}.md")), "{said}");
    }
}

/// A merge that stops in one file leaves the rest to be looked at, and that one too, as it was here.
#[test]
fn a_plan_can_be_read_while_a_merge_is_stopped_in_it() {
    let repo = with(&["T00001", "T00002"]);
    repo.commit("All");
    let status = |word: &str| repo.run(&["status", word, "T00001"]).fine();
    repo.git(&["switch", "-q", "-c", "other"]);
    status("done");
    repo.commit("Done");
    repo.git(&["switch", "-q", "main"]);
    status("in-progress");
    repo.commit("Started");
    assert_ne!(
        repo.command("git")
            .args(["merge", "other"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(0)
    );

    let said = repo.run(&["list", "--all"]).fine();
    assert!(said.out.contains("T00001") && said.out.contains("T00002"), "{said:?}");
    assert!(said.err.contains("T00001-x.md: has git conflict markers"), "{said:?}");
    assert!(repo.run(&["show", "T00001"]).fine().out.contains("in-progress"));
    let said = repo.run(&["check"]).refused();
    assert!((said.out + &said.err).contains("T00001-x.md: has git conflict markers"));
    // What's on neither side for sure isn't changed; what's elsewhere is.
    assert!(
        repo.run(&["label", "add", "x", "T00001"])
            .refused()
            .err
            .contains("conflict markers")
    );
    repo.run(&["label", "add", "x", "T00002"]).fine();
}

#[test]
fn markers_in_a_block_of_code_are_an_example() {
    let repo = with(&[]);
    let example = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> other\n";
    repo.item(
        "T00001",
        "title: A\nkind: task\nstatus: todo",
        &format!("\n```\n{example}```\n"),
    );
    repo.run(&["check"]).fine();
    repo.item("T00001", "title: A\nkind: task\nstatus: todo", &format!("\n{example}"));
    repo.run(&["check"]).refused();
}

/// `git add -A` while a change is being made takes nothing that's only there for that.
#[test]
fn what_a_change_leaves_for_a_moment_is_never_committed() {
    let repo = with(&["T00001", "T00002"]);
    fs::write(repo.path(".git/info/exclude"), "mine").unwrap();
    repo.run(&["label", "add", "x", "T00001", "T00002"]).fine();
    repo.run(&["label", "add", "y", "T00001", "T00002"]).fine();
    assert_eq!(repo.read(".git/info/exclude"), "mine\n.hark-*\n");
    repo.write(".plan/.hark-journal", "x");
    repo.write(".plan/tasks/000/.hark-abc.tmp", "x");
    let status = repo.git(&["status", "--porcelain", "-uall"]).out;
    assert!(!status.contains(".hark-"), "{status}");
}

/// A git that's too old can't answer all of what's asked of it, and what's said without that isn't the whole of it.
#[test]
fn a_git_thats_too_old_is_told_of() {
    let repo = with(&["T00001"]);
    repo.write(".plan/people.yml", "ana: {name: Ana, emails: [ana@example.com]}\n");
    repo.run(&["status", "in-progress", "T00001", "--assign", "ana"]).fine();
    repo.commit("Work on T00001");
    // The one that's here, as one from before it knew what hark needs.
    let bin = tempfile::TempDir::new().unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|d| d.join("git"))
        .find(|g| g.is_file())
        .unwrap();
    let old = |version: &str| {
        // As a real one does, it looks for the repository first.
        let script = format!(
            "#!/bin/sh\nfor a; do case \"$a\" in\nversion) echo 'git version {version}'; exit;;\n--since-as-filter=*) \
             '{real}' -C '{top}' rev-parse --git-dir >/dev/null && echo \"fatal: unrecognized argument: $a\" >&2; \
             exit 128;;\nesac; done\nexec '{real}' \"$@\"\n",
            real = real.display(),
            top = repo.path("").display()
        );
        fs::write(bin.path().join("git"), script).unwrap();
        fs::set_permissions(bin.path().join("git"), fs::Permissions::from_mode(0o755)).unwrap();
    };
    let run = |args: &[&str]| -> Did {
        let first = [bin.path().to_owned()].into_iter().chain(std::env::split_paths(&path));
        let mut hark = repo.hark(args);
        hark.env("PATH", std::env::join_paths(first).unwrap())
            .output()
            .unwrap()
            .into()
    };
    let needs = "hark needs git 2.37 or later, and this is 2.36.6";
    old("2.36.6");
    for args in [&["mine", "ana"][..], &["hooks", "install"]] {
        let did = run(args).fine();
        assert_eq!(did.err.matches(needs).count(), 1, "{args:?}: {did:?}");
    }
    // It couldn't look for all that it looks for, so it doesn't pass.
    for args in [&["check"][..], &["check", "--new"], &["check", "--format", "json"]] {
        let did = run(args);
        assert_eq!(did.code, 1, "{args:?}: {did:?}");
        assert_eq!(
            (did.out.clone() + &did.err).matches(needs).count(),
            1,
            "{args:?}: {did:?}"
        );
        assert!(!did.out.contains("ok: "), "{args:?}: {did:?}");
    }
    // Not where nothing is missed, nor of one that's new enough.
    assert!(!run(&["list"]).fine().err.contains("needs git"));
    old("2.37.0");
    assert!(!run(&["hooks", "install"]).fine().err.contains("needs git"));
    // Outside a repository, git has nothing to say, whichever it is.
    old("2.36.6");
    fs::rename(repo.path(".git"), repo.path("not-git")).unwrap();
    let did = run(&["check"]).fine();
    assert!(!(did.out.clone() + &did.err).contains("needs git"), "{did:?}");
}

#[test]
fn git_is_asked_once_where_its_directory_is() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.commit("Plan");
    let trace = repo.path("trace");
    let mut hark = repo.hark(&["check"]);
    assert!(hark.env("GIT_TRACE", &trace).status().unwrap().success());
    let asked = fs::read_to_string(trace).unwrap();
    let times = asked
        .lines()
        .filter(|l| l.contains("built-in: git rev-parse --git-common-dir"))
        .count();
    assert_eq!(times, 1, "{asked}");
}

/// What a newer hark, or another program, keeps there may tell `1.50` from "1.50".
#[test]
fn what_isnt_known_of_a_team_in_braces_stays_as_typed() {
    let repo = Repo::with_git();
    repo.task("T00001");
    repo.write(".plan/people.yml", "ana:\n");
    repo.write(
        ".plan/teams.yml",
        "ux: {members: [ana], room: 012, v: [1.50, '7'], w: {a: ~}}\n",
    );
    repo.run(&["teams", "edit", "ux", "--rename", "web"]).fine();
    let text = repo.read(".plan/teams.yml");
    assert!(text.contains("  room: 012\n  v: [1.50, '7']\n  w: {a: ~}\n"), "{text}");
}
