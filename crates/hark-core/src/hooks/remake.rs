//! Making a commit again with something else in the plan, and all the rest as it was: its message, whose it is and
//! when, and whether it's signed.
//!
//! It's made of git's smaller parts, and not by `git commit --amend`, which would run people's own hooks a second
//! time, tidy the message, refuse a commit that's left empty, and sign as the settings say.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ffi::OsStr,
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use super::{Hook, HookError, Result, Tone, ask, ask_if, paths, reconcile::pushed};
use crate::{
    change::Change,
    git::{self, GitError},
    plan::PLAN_DIR,
    storage::files::{self, Scratch},
};

const NAMES: [&str; 6] = [
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_AUTHOR_DATE",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
    "GIT_COMMITTER_DATE",
];

/// A commit like another, with a change to the plan in it.
pub(super) fn commit_again(
    commit: &str,
    change: &Change,
    parents: &[&str],
    message: impl Fn(&str) -> String,
    blobs: &mut Blobs<'_>,
) -> Result<String> {
    let index = blobs.scratch.path().join("index");
    let env: [(&str, &OsStr); 1] = [("GIT_INDEX_FILE", index.as_os_str())];
    let inside = format!("{PLAN_DIR}/");
    git::output_with_env(None, &["read-tree", commit], None, &env)?;
    let listed = ask(&["ls-tree", "-r", "-z", "--full-tree", commit, "--", &inside])?;
    let modes: HashMap<&str, &str> = paths(&listed)
        .filter_map(|l| l.split_once('\t'))
        .filter_map(|(meta, path)| Some((path, meta.split(' ').next()?)))
        .collect();
    blobs.store(change.files.values().filter_map(|f| f.after.as_deref()))?;
    let mut entries = String::new();
    for (place, file) in &change.files {
        let path = format!("{inside}{place}");
        entries += &match file.after.as_ref().and_then(|data| blobs.sha.get(data)) {
            Some(sha) => format!("{} {sha}\t{path}\0", modes.get(path.as_str()).unwrap_or(&"100644")),
            None => format!("0 {}\t{path}\0", "0".repeat(commit.len())),
        };
    }
    if !entries.is_empty() {
        git::output_with_env(
            None,
            &["update-index", "-z", "--index-info"],
            Some(entries.as_bytes()),
            &env,
        )?;
    }
    let tree = git::output_with_env(None, &["write-tree"], None, &env)?;
    commit_with(commit, tree.trim(), parents, message)
}

/// How long to wait for a `git commit` or `git add` of someone else's, in the same working tree.
const PATIENCE: Duration = Duration::from_secs(10);

/// How many commits others may have made on top of one before it has its change.
const MOST_ON_TOP: usize = 100;

/// What an index has for a file: its mode and its content's hash. None if it isn't there.
type Entry = Option<String>;

/// A commit again, with these files as they are on disk, in its place. What else is staged stays so. For someone
/// with a turn to change the plan.
///
/// Others may commit in the same working tree meanwhile, as several agents do, since git is done with this one. Theirs
/// are then made again on top of it, and changed in nothing else.
pub(super) fn put_in(commit: &str, files: &[&str], top: &Path) -> Result<Remade> {
    let commit = &ask(&["rev-parse", commit])?;
    // This first: whoever starts a commit from here on has the change in the index, and can't undo it unknowingly.
    stage(files)?;
    let scratch = Scratch::new()?;
    let since = Instant::now();
    loop {
        let mine = now_at(commit, top);
        let head = ask(&["rev-parse", "HEAD"])?;
        let on_top = on_top_of(&mine, &head)?;
        let made = make_all(&mine, &on_top, files, &scratch)?;
        let Some((after, last)) = made.first().zip(made.last()) else {
            return Err(HookError::Overtaken);
        };
        let why = concat!(crate::name!(), ": the plan's change, by this commit's trailers");
        match ask(&["update-ref", "-m", why, "HEAD", last, &head]) {
            Ok(_) => {
                note_moves(on_top.iter().zip(made.iter().skip(1)), top);
                // `git commit FILE` reads the index before it locks it, and so may have put back what it held before:
                // the next commit would undo the change.
                let staged = [&["diff", "--cached", "--quiet", "HEAD", "--"], files].concat();
                for _ in 0..5 {
                    if git::succeeds(None, &staged) {
                        break;
                    }
                    stage(files)?;
                }
                return Ok(Remade {
                    before: mine,
                    after: after.clone(),
                });
            }
            // One more has come since, unless it's for another reason.
            Err(why) => {
                if since.elapsed() > PATIENCE || ask(&["rev-parse", "HEAD"])? == head {
                    return Err(why);
                }
            }
        }
    }
}

/// Stage files as they are, once nobody else is at it.
fn stage(files: &[&str]) -> Result<()> {
    let args = [&["update-index", "--add", "--remove", "--"], files].concat();
    let since = Instant::now();
    loop {
        match ask(&args) {
            Err(HookError::Git(GitError::Failed { stderr, .. }))
                if stderr.contains("index.lock") && since.elapsed() < PATIENCE =>
            {
                thread::sleep(Duration::from_millis(20));
            }
            done => return done.map(drop),
        }
    }
}

/// The commits on top of one, up to another, the oldest first. An error where they can't be made again.
fn on_top_of(commit: &str, head: &str) -> Result<Vec<String>> {
    if commit == head {
        return Ok(Vec::new());
    }
    if !git::succeeds(None, &["merge-base", "--is-ancestor", commit, head]) {
        return Err(HookError::Overtaken);
    }
    let range = format!("{commit}..{head}");
    let listed = ask(&["rev-list", "--reverse", "--topo-order", "--parents", &range])?;
    let mut before = commit;
    let mut out = Vec::new();
    for line in listed.lines() {
        // Each has the one before it as its only parent, or there's more to it than commits made one after another.
        match line.split(' ').collect::<Vec<_>>()[..] {
            [this, parent] if parent == before => {
                out.push(this.to_owned());
                before = this;
            }
            _ => return Err(HookError::Overtaken),
        }
    }
    let all: Vec<&str> = std::iter::once(commit).chain(out.iter().map(String::as_str)).collect();
    if out.len() > MOST_ON_TOP || pushed(&all)? {
        return Err(HookError::Overtaken);
    }
    Ok(out)
}

/// A commit with these files as they are on disk, and those on top of it with the same change under them.
fn make_all(commit: &str, on_top: &[String], files: &[&str], scratch: &Scratch) -> Result<Vec<String>> {
    let index = scratch.path().join("index");
    let env: [(&str, &OsStr); 1] = [("GIT_INDEX_FILE", index.as_os_str())];
    let with = |args: &[&str], input: Option<&str>| -> Result<String> {
        let input = input.map(str::as_bytes);
        Ok(git::output_with_env(None, args, input, &env)?.trim().to_owned())
    };
    // `100644 <hash> 0<tab>path`, for those that are there.
    let entries = || -> Result<BTreeMap<String, String>> {
        let args = [&["ls-files", "--stage", "--full-name", "-z", "--"], files].concat();
        let listed = with(&args, None)?;
        let split = paths(&listed).filter_map(|l| l.split_once('\t'));
        Ok(split.map(|(entry, path)| (path.to_owned(), entry.to_owned())).collect())
    };
    with(&["read-tree", commit], None)?;
    let was = entries()?;
    // By git's own reading of the files, since it may keep them with other line ends.
    with(&[&["update-index", "--add", "--remove", "--"], files].concat(), None)?;
    let is = entries()?;
    let tree = with(&["write-tree"], None)?;
    let parents = ask(&["log", "-1", "--format=%P", commit])?;
    let parents: Vec<&str> = parents.split_whitespace().collect();
    let mut made = vec![commit_with(commit, &tree, &parents, str::to_owned)?];
    let changed: BTreeSet<&String> = was.keys().chain(is.keys()).collect();
    let changed: Vec<(&String, Entry, Entry)> = changed
        .into_iter()
        .map(|path| (path, was.get(path).cloned(), is.get(path).cloned()))
        .collect();
    for commit in on_top {
        with(&["read-tree", commit], None)?;
        let has = entries()?;
        let mut input = String::new();
        for (path, was, is) in &changed {
            let has = has.get(*path).cloned();
            if has == *is {
                continue; // it took the change along, from the working tree
            }
            if has != *was {
                return Err(HookError::Overtaken); // it has changed the item too
            }
            input += &match is {
                Some(entry) => format!("{entry}\t{path}\0"),
                None => format!("0 {}\t{path}\0", "0".repeat(commit.len())),
            };
        }
        with(&["update-index", "-z", "--index-info"], Some(&input))?;
        let tree = with(&["write-tree"], None)?;
        let parent = made.last().map(String::as_str).unwrap_or_default();
        made.push(commit_with(commit, &tree, &[parent], str::to_owned)?);
    }
    Ok(made)
}

/// Where commits went that were made again under someone who isn't done with them: a line each, `old new`.
const MOVES: &str = "remade.txt";

/// Where a commit is now. Whoever made it may still be about to act on it.
fn now_at(commit: &str, top: &Path) -> String {
    let moves = git::cache_dir(top)
        .ok()
        .and_then(|d| fs::read_to_string(d.join(MOVES)).ok());
    let mut at = commit.to_owned();
    for (old, new) in moves.iter().flat_map(|m| m.lines()).filter_map(|l| l.split_once(' ')) {
        if old == at {
            at = new.to_owned();
        }
    }
    at
}

/// If it can't be kept, whoever looks for it is told that their commit was overtaken.
fn note_moves<'m>(moves: impl Iterator<Item = (&'m String, &'m String)>, top: &Path) {
    let new: String = moves.map(|(old, new)| format!("{old} {new}\n")).collect();
    let Ok(path) = git::cache_dir(top).map(|d| d.join(MOVES)) else {
        return;
    };
    if new.is_empty() {
        return;
    }
    let had = fs::read_to_string(&path).unwrap_or_default();
    // Only those of the last moments are ever looked for.
    let skipped = had.lines().count().saturating_sub(1000);
    let kept: String = had.lines().skip(skipped).flat_map(|l| [l, "\n"]).collect();
    let _ = path.parent().map(files::create_dir_all);
    let _ = files::write_own(&path, (kept + &new).as_bytes());
}

/// A commit that has taken another's place.
pub(super) struct Remade {
    pub before: String,
    pub after: String,
}

/// A commit with another tree and other parents, and maybe other words, by the same people at the same times. It's
/// signed if that one was, and only then.
fn commit_with(commit: &str, tree: &str, parents: &[&str], message: impl Fn(&str) -> String) -> Result<String> {
    let who = said(&[
        "log",
        "-1",
        "--date=raw",
        "--format=%an%x00%ae%x00%ad%x00%cn%x00%ce%x00%cd",
        commit,
    ])?;
    let people: Vec<(&str, &OsStr)> = NAMES
        .into_iter()
        .zip(who.trim_end().split('\0').map(OsStr::new))
        .collect();
    // `git log` ends what it shows with a line break of its own.
    let was = said(&["log", "-1", "--format=%B", commit])?;
    let message = message(was.strip_suffix('\n').unwrap_or(&was));
    let raw = git::run(None, &["cat-file", "commit", commit], None)?.stdout;
    let is_signed = headers(&raw).any(|l| l.starts_with(b"gpgsig"));
    // GPG can be asked for the very key. SSH takes a file, and which it was isn't said.
    let sign = is_signed.then(|| match signer(commit) {
        Some(key) if key.bytes().all(|b| b.is_ascii_hexdigit()) => format!("-S{key}!"),
        _ => "-S".to_owned(),
    });
    // Whatever it was written in, it's UTF-8 now.
    let mut args = vec!["-c", "i18n.commitEncoding=UTF-8", "commit-tree"];
    args.extend(sign.as_deref());
    args.push(tree);
    args.extend(parents.iter().flat_map(|p| ["-p", p]));
    args.extend(["-F", "-"]);
    let made = git::output_with_env(None, &args, Some(message.as_bytes()), &people)?;
    let made = made.trim().to_owned();
    // A signature is of all that a commit holds, so nothing can be put in one that's signed.
    if is_signed { Ok(made) } else { with_tags(&raw, made) }
}

/// The lines before a commit's message.
fn headers(raw: &[u8]) -> impl Iterator<Item = &[u8]> {
    raw.split(|b| *b == b'\n').take_while(|line| !line.is_empty())
}

/// A commit with the signed tags that another was a merge of, which git keeps in it and `commit-tree` can't.
fn with_tags(was: &[u8], made: String) -> Result<String> {
    let mut is_tag = false;
    let tags: Vec<&[u8]> = headers(was)
        .filter(|line| {
            is_tag = line.starts_with(b"mergetag ") || is_tag && line.starts_with(b" ");
            is_tag
        })
        .collect();
    if tags.is_empty() {
        return Ok(made);
    }
    let raw = git::run(None, &["cat-file", "commit", &made], None)?.stdout;
    let end = headers(&raw).map(|line| line.len() + 1).sum::<usize>();
    let (head, message) = raw.split_at_checked(end).unwrap_or((&raw, &[]));
    let tags: Vec<u8> = tags.into_iter().flat_map(|line| [line, b"\n"].concat()).collect();
    let whole = [head, &tags, message].concat();
    let sha = git::output_with_input(None, &["hash-object", "-t", "commit", "-w", "--stdin"], Some(&whole))?;
    Ok(sha.trim().to_owned())
}

/// The key that a commit is signed with, if it is and that can be told.
pub(super) fn signer(commit: &str) -> Option<String> {
    // Git names no SSH key without a list of whose each is, and an empty one will do.
    let key = ask_if(&[
        "-c",
        "gpg.ssh.allowedSignersFile=/dev/null",
        "log",
        "-1",
        "--format=%GF",
        commit,
    ]);
    (!key.is_empty()).then_some(key)
}

/// What git says of a commit. What isn't UTF-8, and doesn't say what it is, is taken as git takes it: as
/// Latin-1.
pub(super) fn said(args: &[&str]) -> Result<String> {
    let done = git::run(None, args, None)?;
    if !done.status.success() {
        return ask(args); // for why
    }
    Ok(String::from_utf8(done.stdout).unwrap_or_else(|e| e.as_bytes().iter().map(|b| char::from(*b)).collect()))
}

/// Writes file contents into git's object store, one git call per batch. A file that a rewrite changes
/// usually stays the same through the later commits, so each content is stored once.
pub(super) struct Blobs<'s> {
    pub scratch: &'s Scratch,
    pub sha: HashMap<Vec<u8>, String>,
}

impl Blobs<'_> {
    fn store<'d>(&mut self, all: impl Iterator<Item = &'d [u8]>) -> Result<()> {
        let new: BTreeSet<&[u8]> = all.filter(|data| !self.sha.contains_key(*data)).collect();
        if new.is_empty() {
            return Ok(());
        }
        let mut paths = String::new();
        for (n, data) in new.iter().enumerate() {
            let path = self.scratch.write(&format!("blob-{n}"), data)?;
            paths += &format!("{}\n", path.display());
        }
        let shas = git::output_with_input(
            None,
            &["hash-object", "-w", "--no-filters", "--stdin-paths"],
            Some(paths.as_bytes()),
        )?;
        self.sha.extend(
            new.into_iter()
                .map(<[u8]>::to_vec)
                .zip(shas.split_whitespace().map(str::to_owned)),
        );
        Ok(())
    }
}

impl Hook<'_> {
    /// Say so where a commit was signed with one key, and is with another now that it's made again.
    pub(super) fn say_signer(&mut self, was: Option<String>, after: &str) {
        let Some(was) = was else { return };
        if signer(after).is_some_and(|now| now != was) {
            self.say(
                Tone::Warn,
                "the commit was made again with the plan's change in it, and signed with your usual key, not the one you gave",
            );
        }
    }

    /// Run the person's own hooks for a commit that has taken the place of one that they were run for already.
    pub(super) fn tell_theirs(&self, remade: &Remade) -> Result<()> {
        let scratch = Scratch::new()?;
        let pairs = scratch.write("pairs", format!("{} {}\n", remade.before, remade.after).as_bytes())?;
        let given = format!("--to-stdin={}", pairs.display());
        let runs: [&[&str]; 2] = [
            &["hook", "run", "--ignore-missing", "post-commit"],
            &["hook", "run", "--ignore-missing", &given, "post-rewrite", "--", "amend"],
        ];
        for args in runs {
            // They can't stop anything, so how they end says nothing.
            let _ = git::command(None::<&Path>)?.args(args).env(super::GUARD, "1").status();
        }
        Ok(())
    }
}
