//! Making a commit again with something else in the plan, and all the rest as it was: its message, whose it is and
//! when, and whether it's signed.
//!
//! It's made of git's smaller parts, and not by `git commit --amend`, which would run people's own hooks a second
//! time, tidy the message, refuse a commit that's left empty, and sign as the settings say.

use std::{
    collections::{BTreeSet, HashMap},
    ffi::OsStr,
    path::Path,
};

use super::{Hook, Result, Tone, ask, ask_if, paths};
use crate::{change::Change, git, plan::PLAN_DIR, storage::files::Scratch};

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

/// The last commit again, with these files as they are on disk, in its place. What else is staged stays so.
pub(super) fn put_in_last(files: &[&str]) -> Result<Remade> {
    let before = ask(&["rev-parse", "HEAD"])?;
    let parents = ask(&["log", "-1", "--format=%P", &before])?;
    let parents: Vec<&str> = parents.split_whitespace().collect();
    let scratch = Scratch::new()?;
    let index = scratch.path().join("index");
    let env: [(&str, &OsStr); 1] = [("GIT_INDEX_FILE", index.as_os_str())];
    // By git's own reading of the files, since it may keep them with other line ends.
    let stage = [&["update-index", "--add", "--remove", "--"], files].concat();
    git::output_with_env(None, &["read-tree", &before], None, &env)?;
    git::output_with_env(None, &stage, None, &env)?;
    let tree = git::output_with_env(None, &["write-tree"], None, &env)?;
    let after = commit_with(&before, tree.trim(), &parents, str::to_owned)?;
    ask(&stage)?;
    // Only from the commit that was read: someone else's may have come since.
    let why = concat!(crate::name!(), ": the plan's change, by this commit's trailers");
    ask(&["update-ref", "-m", why, "HEAD", &after, &before])?;
    Ok(Remade { before, after })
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
    let is_signed = said(&["cat-file", "commit", commit])?
        .lines()
        .take_while(|l| !l.is_empty())
        .any(|l| l.starts_with("gpgsig"));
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
    Ok(git::output_with_env(None, &args, Some(message.as_bytes()), &people)?
        .trim()
        .to_owned())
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
