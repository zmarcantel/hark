//! What's kept of a big plan between commands only ever saves time.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;

use std::{fs, path::PathBuf, thread, time::Duration};

use common::{Did, Repo};

fn stores(repo: &Repo) -> Vec<PathBuf> {
    let Ok(inside) = fs::read_dir(repo.path(".git/hark")) else {
        return Vec::new();
    };
    inside
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("plan-"))
        .collect()
}

fn kept(repo: &Repo, args: &[&str]) -> Did {
    repo.hark(args).env("HARK_STORE_FROM", "1").output().unwrap().into()
}

/// Longer than a file has to have been left alone for what it says to be taken from the store.
fn settle() {
    thread::sleep(Duration::from_millis(2100));
}

fn holds(store: &PathBuf, words: &str) -> bool {
    fs::read(store)
        .unwrap()
        .windows(words.len())
        .any(|w| w == words.as_bytes())
}

fn repo() -> Repo {
    let repo = Repo::with_git();
    (1..=6).for_each(|n| drop(repo.task(&format!("T{n:05X}"))));
    repo
}

#[test]
fn index_makes_the_store_and_says_so() {
    let repo = repo();
    assert!(
        repo.run(&["index"])
            .fine()
            .out
            .contains("6 items, small enough to need no store")
    );
    assert!(stores(&repo).is_empty());
    assert!(
        kept(&repo, &["index"])
            .fine()
            .out
            .contains("6 items, kept in its store")
    );
    assert_eq!(stores(&repo).len(), 1);
    let quiet = kept(&repo, &["index", "--quiet"]).fine();
    assert_eq!(quiet.out + &quiet.err, "");
}

/// What's changed, and how.
type Change = (&'static str, fn(&Repo));

const SECOND: &str = ".plan/tasks/000/T00002-x.md";

/// Each on a plan of its own whose store knows how it was, looked at once, when a file is always read, or only later, when
/// it's taken from the store if nothing tells that it changed.
#[test]
fn every_kind_of_change_is_seen_through_it() {
    // Words of the same length, so that only the file's times, or its inode, tell.
    let changes: [Change; 9] = [
        ("a word changed", |repo| {
            repo.write(SECOND, &repo.read(SECOND).replace("Item", "Itme"));
        }),
        ("a word of its text changed", |repo| {
            repo.write(SECOND, &repo.read(SECOND).replace("a cat", "a dog"));
        }),
        // With the time that the first had, as a tool may put it there.
        ("another in its place", |repo| {
            let was = fs::metadata(repo.path(SECOND)).unwrap().modified().unwrap();
            repo.write("new", &repo.read(SECOND).replace("Item", "Itme"));
            let new = fs::File::options().append(true).open(repo.path("new")).unwrap();
            new.set_modified(was).unwrap();
            fs::rename(repo.path("new"), repo.path(SECOND)).unwrap();
        }),
        ("a file renamed", |repo| {
            fs::rename(repo.path(SECOND), repo.path(".plan/tasks/000/T00002-y.md")).unwrap();
        }),
        ("a file gone", |repo| {
            fs::remove_file(repo.path(".plan/tasks/000/T00003-x.md")).unwrap()
        }),
        ("a file in a new bucket", |repo| drop(repo.task("T00100"))),
        ("people", |repo| repo.write(".plan/people.yml", "ana:\n  name: Ana\n")),
        ("another prefix", |repo| {
            repo.write(".plan/config.yml", "id_prefix: X\n")
        }),
        ("a file broken", |repo| {
            repo.write(".plan/tasks/000/T00004-x.md", "nothing\n")
        }),
    ];
    let looks = |what: &str, change: fn(&Repo), when: &str| {
        let repo = repo();
        repo.write(SECOND, &format!("{}\na cat\n", repo.read(SECOND)));
        settle();
        kept(&repo, &["index"]).fine();
        assert!(holds(&stores(&repo)[0], "Item T00002") && holds(&texts(&repo), "a cat"));
        let answers = |of: &dyn Fn(&[&str]) -> Did| -> Vec<String> {
            let each = [
                &["list", "--all", "--format", "json"][..],
                &["check"],
                &["next"],
                &["list", "--all", "--where", "text:cat"],
            ];
            each.iter().map(|args| of(args).out).collect()
        };
        let before = answers(&|args| repo.run(args));
        change(&repo);
        if when == "later" {
            settle();
        }
        let right = answers(&|args| repo.run(args));
        assert!(what == "people" || right != before, "{what} changes something");
        for again in ["", ", again"] {
            assert_eq!(answers(&|args| kept(&repo, args)), right, "{what}, {when}{again}");
        }
    };
    thread::scope(|s| {
        for (what, change) in changes {
            for when in ["at once", "later"] {
                s.spawn(move || looks(what, change, when));
            }
        }
    });
}

fn texts(repo: &Repo) -> PathBuf {
    let mut inside = fs::read_dir(repo.path(".git/hark")).unwrap().map(|e| e.unwrap().path());
    inside
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with("text-"))
        .unwrap()
}

/// What a search finds is what the files say, whatever is kept of them and however that's behind.
#[test]
fn a_search_sees_every_kind_of_change() {
    let repo = repo();
    let place = |n: u32| format!(".plan/tasks/000/T{n:05X}-x.md");
    let say = |n: u32, words: &str| repo.write(&place(n), &format!("{}\n{words}\n", repo.read(&place(n))));
    say(1, "An ÉCLAIR, 100% good_");
    say(2, "a cat");
    // What's written just now isn't kept: its next change might not show.
    thread::sleep(Duration::from_millis(2100));
    kept(&repo, &["index"]).fine();
    assert!(fs::read(texts(&repo)).unwrap().windows(3).any(|w| w == b"cat"));
    let same = |what: &str, found: &[(&str, usize)]| {
        for (words, count) in found {
            let args = ["list", "--all", "--format", "json", "--where", words];
            let (through, read) = (kept(&repo, &args).fine().out, repo.run(&args).fine().out);
            assert_eq!(through, read, "{what}: {words}");
            assert_eq!(through.matches("\"id\"").count(), *count, "{what}: {words}: {through}");
        }
    };
    same(
        "as kept",
        &[
            ("text:éclair", 1),
            ("text:CAT", 1),
            ("text:100%", 1),
            ("text:good_", 1),
            ("text:dog", 0),
            ("cat", 1),
            ("not text:cat", 5),
        ],
    );
    // The same length, so that only the file's times, or its inode, tell.
    repo.write(&place(2), &repo.read(&place(2)).replace("a cat", "a dog"));
    same("a word changed", &[("text:cat", 0), ("text:dog", 1)]);
    kept(&repo, &["label", "add", "x", "T00002"]).fine();
    same("edited", &[("text:cat", 0), ("text:dog", 1)]);
    fs::rename(repo.path(&place(1)), repo.path(".plan/tasks/000/T00001-y.md")).unwrap();
    same("renamed", &[("text:éclair", 1)]);
    fs::remove_file(repo.path(&place(2))).unwrap();
    same("gone", &[("text:dog", 0)]);
    fs::write(texts(&repo), "not what's kept").unwrap();
    same("damaged", &[("text:éclair", 1)]);
    fs::remove_file(texts(&repo)).unwrap();
    same("lost", &[("text:éclair", 1)]);
}

#[test]
fn a_damaged_store_is_made_again() {
    let repo = repo();
    settle();
    kept(&repo, &["index"]).fine();
    let right = repo.run(&["list"]).out;
    let store = stores(&repo).remove(0);
    let whole = fs::read(&store).unwrap();
    // A title that's another word, as right as the first but for the sum of it all.
    let title = b"Item T00002";
    assert!(holds(&store, "Item T00002"), "it's in the store");
    let at = whole.windows(title.len()).position(|w| w == title).unwrap();
    let mut reworded = whole.clone();
    reworded[at] = b'A';
    let middle = whole.len() / 2;
    let mut flipped = whole.clone();
    flipped[middle] ^= 0xff;
    for damaged in [&b""[..], b"not a store", &whole[..middle], &flipped, &reworded] {
        fs::write(&store, damaged).unwrap();
        assert_eq!(kept(&repo, &["list"]).fine().out, right);
        assert!(fs::read(&store).unwrap() == whole, "it's made again");
    }
}

/// Nor is one that another user of the repository put there followed out of it.
#[cfg(unix)]
#[test]
fn a_store_thats_a_link_writes_nowhere_else() {
    let repo = repo();
    kept(&repo, &["index"]).fine();
    let store = stores(&repo).remove(0);
    fs::remove_file(&store).unwrap();
    repo.write("mine.txt", "mine\n");
    std::os::unix::fs::symlink(repo.path("mine.txt"), &store).unwrap();
    kept(&repo, &["list"]).fine();
    kept(&repo, &["label", "add", "x", "T00001"]).fine();
    assert_eq!(repo.read("mine.txt"), "mine\n");
}

/// Each worktree has a plan of its own, so a store of its own.
#[test]
fn worktrees_keep_stores_apart() {
    let repo = repo();
    repo.commit("The plan");
    repo.git(&["worktree", "add", "-q", "-b", "other", "other"]);
    let there = |args: &[&str]| -> Did {
        repo.hark(args)
            .current_dir(repo.path("other"))
            .env("HARK_STORE_FROM", "1")
            .output()
            .unwrap()
            .into()
    };
    repo.write(
        "other/.plan/tasks/000/T00001-x.md",
        &repo.read(".plan/tasks/000/T00001-x.md").replace("Item", "Itme"),
    );
    for _ in 0..2 {
        assert!(kept(&repo, &["list"]).fine().out.contains("Item T00001"));
        assert!(there(&["list"]).fine().out.contains("Itme T00001"));
    }
    assert_eq!(stores(&repo).len(), 2);
}

/// An upgrade may read files otherwise, so it starts over.
#[test]
fn another_build_makes_the_store_again() {
    let repo = repo();
    kept(&repo, &["index"]).fine();
    let store = stores(&repo).remove(0);
    let before = fs::read(&store).unwrap();
    kept(&repo, &["index"]).fine();
    assert!(fs::read(&store).unwrap() == before);
    fs::copy(env!("CARGO_BIN_EXE_hark"), repo.path("newer")).unwrap();
    fs::File::options()
        .append(true)
        .open(repo.path("newer"))
        .unwrap()
        .set_modified(std::time::SystemTime::now())
        .unwrap();
    let did: Did = repo
        .command(repo.path("newer"))
        .arg("index")
        .env("HARK_STORE_FROM", "1")
        .output()
        .unwrap()
        .into();
    did.fine();
    // One of its own, so that two in use at once don't each make it again every time.
    assert!(fs::read(&store).unwrap() == before);
    assert_eq!(stores(&repo).len(), 2);
}

/// Anything that can happen to files, at random: the same answers with the store and without.
#[test]
fn nothing_done_to_files_gets_past_it() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut below = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % u64::try_from(n).unwrap()).unwrap()
    };
    let repo = Repo::with_git();
    (1..=60).for_each(|n| {
        drop(repo.item(
            &format!("T{n:05X}"),
            &format!("title: Word{n:02}\nkind: task\nstatus: todo"),
            "\naaaa\n",
        ))
    });
    let files = || -> Vec<PathBuf> {
        repo.files()
            .into_iter()
            .map(|(p, _)| p)
            .filter(|p| p.extension().is_some_and(|e| e == "md"))
            .collect()
    };
    for round in 0..5 {
        kept(&repo, &["index"]);
        thread::sleep(Duration::from_millis(2100)); // long enough for what's read next to be kept
        for args in [&["index"][..], &["list", "--all", "--where", "text:aaaa"]] {
            kept(&repo, args);
        }
        for n in 0..12 {
            let files = files();
            let one = &files[below(files.len())];
            let (text, was) = (
                fs::read_to_string(one).unwrap(),
                fs::metadata(one).unwrap().modified().unwrap(),
            );
            let put_back = || {
                fs::File::options()
                    .append(true)
                    .open(one)
                    .unwrap()
                    .set_modified(was)
                    .unwrap()
            };
            let name = one.file_name().unwrap().to_str().unwrap();
            match below(7) {
                // The same size, and the time it had.
                0 => {
                    fs::write(one, text.replace("Word", "Wrod")).unwrap();
                    put_back();
                }
                1 => {
                    fs::write(one, text.replace("aaaa", "bbbb")).unwrap();
                    put_back();
                }
                // Another file in its place, as most editors save.
                2 => {
                    fs::write(repo.path("new"), text.replace("status: todo", "status: done")).unwrap();
                    fs::rename(repo.path("new"), one).unwrap();
                    put_back();
                }
                3 => fs::rename(one, one.with_file_name(format!("{}-r{round}{n}.md", &name[..6]))).unwrap(),
                4 => fs::remove_file(one).unwrap(),
                // Into the archive, where it isn't part of the plan's work.
                5 => {
                    fs::create_dir_all(repo.path(".plan/archive/000")).unwrap();
                    fs::rename(one, repo.path(".plan/archive/000").join(name)).unwrap();
                }
                _ => drop(repo.task(&format!("T{:05X}", 0x80 + round * 12 + n))),
            }
        }
        for args in [
            &["list", "--all", "--format", "json"][..],
            &["check"],
            &["list", "--all", "--where", "text:aaaa"],
            &["list", "--all", "--where", "text:bbbb"],
        ] {
            let (with, without) = (kept(&repo, args), repo.run(args));
            assert_eq!(
                (with.code, &with.out),
                (without.code, &without.out),
                "round {round}: {args:?}"
            );
        }
    }
}
