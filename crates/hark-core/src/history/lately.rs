//! What's been committed lately, without going through all that was before.
//!
//! A commit can be older than those it comes from, if a clock was wrong or it was rebased. So git can't stop at the
//! first that's too old: it has to go through all of history to find the last week's. But what a commit comes from never
//! changes. Once it's known that nothing before some commit is as late as a day, whatever is asked for since that day or
//! a later one is after that commit.

use std::{
    fs,
    path::Path,
    sync::{Mutex, PoisonError},
};

use jiff::{SignedDuration, Timestamp};

use crate::{
    git::{self, GitError},
    history::gitlog::for_git,
    storage::files,
};

/// Made again when what's kept changes shape.
const FORM: &str = "1";

/// How much later what's asked for can be before it's worth finding a later commit.
const FAR: SignedDuration = SignedDuration::from_hours(24 * 30);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Mark {
    /// Everything that it comes from, and itself, was committed before then.
    commit: String,
    before: Timestamp,
}

/// The same as what's kept in the clone: the mark, if there's one, and since when one was last looked for.
#[derive(Debug, Clone, Default)]
struct Known {
    mark: Option<Mark>,
    tried: Option<Timestamp>,
}

#[derive(Debug, Default)]
pub(crate) struct Lately(Mutex<Option<Known>>);

impl Lately {
    /// For `git log`: what HEAD has that was committed since a time.
    pub fn since(&self, root: &Path, time: Timestamp) -> Vec<String> {
        // `--since` would stop at the first commit that's older.
        let mut out = vec![format!("--since-as-filter={}", for_git(time)), "HEAD".to_owned()];
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mark = known_at(root, &mut known, time).ok().flatten();
        out.extend(mark.map(|mark| format!("^{}", mark.commit)));
        out
    }
}

fn known_at(root: &Path, last: &mut Option<Known>, time: Timestamp) -> Result<Option<Mark>, GitError> {
    let is_near = |tried: Timestamp| time.duration_since(tried).abs() < FAR;
    let fits = |known: &Known| known.mark.clone().filter(|mark| mark.before <= time);
    if let Some(known) = last.as_ref().filter(|known| known.tried.is_some_and(is_near)) {
        return Ok(fits(known));
    }
    let directory = git::cache_dir(root)?;
    let path = directory.join("lately.txt");
    let salt = format!("{FORM} {}", git::shallow(&directory));
    let had = last.take();
    let known = last.insert(match had {
        Some(known) => known,
        None => read(root, &fs::read_to_string(&path).unwrap_or_default(), &salt),
    });
    let mark = fits(known);
    // One for a time that's long before the one that's kept isn't worth losing that for.
    if known.tried.is_some_and(is_near) || known.mark.is_some() && mark.is_none() {
        return Ok(mark);
    }
    known.tried = Some(time);
    if let Some(found) = find(root, time, mark.as_ref())? {
        known.mark = Some(found);
    }
    // With nowhere to keep it, as on a read-only disk, it's worked out again each time.
    let _ = files::write_own(&path, written(known, &salt).as_bytes());
    Ok(fits(known))
}

/// A commit with nothing as late as this before it. None if there's none that old, or one has a later one before it.
fn find(root: &Path, time: Timestamp, last: Option<&Mark>) -> Result<Option<Mark>, GitError> {
    let day = for_git(time);
    let before = format!("--before={day}");
    let commit = git::output(Some(root), &["rev-list", "-1", "--first-parent", &before, "HEAD"])?;
    let commit = commit.trim();
    if commit.is_empty() {
        return Ok(None);
    }
    let since = format!("--since-as-filter={day}");
    let already = last.map(|mark| format!("^{}", mark.commit));
    let args: Vec<&str> = ["rev-list", "-1", &since, commit]
        .into_iter()
        .chain(already.as_deref())
        .collect();
    let is_clear = git::output(Some(root), &args)?.trim().is_empty();
    // Whole seconds, as git has them.
    let before = Timestamp::from_second(time.as_second()).unwrap_or(time);
    Ok(is_clear.then(|| Mark {
        commit: commit.to_owned(),
        before,
    }))
}

/// `1 `, then a line for when one was last looked for, then the mark's commit and its time.
fn written(known: &Known, salt: &str) -> String {
    let seconds = |time: &Timestamp| time.as_second();
    let tried = known.tried.as_ref().map_or(0, seconds);
    let mark = known.mark.as_ref();
    let mark = mark.map(|m| format!("{} {}\n", m.commit, seconds(&m.before)));
    format!("{salt}\n{tried}\n{}", mark.unwrap_or_default())
}

fn read(root: &Path, kept: &str, salt: &str) -> Known {
    let time = |seconds: &str| Timestamp::from_second(seconds.parse().ok()?).ok();
    let mut lines = kept.lines();
    if lines.next() != Some(salt) {
        return Known::default();
    }
    let tried = lines.next().and_then(time);
    let Some((commit, before)) = lines.next().and_then(|line| line.split_once(' ')) else {
        return Known { mark: None, tried };
    };
    // It may be gone, as after a rebase, and then git would refuse the whole question.
    let there = format!("{commit}^{{commit}}");
    match time(before) {
        Some(before) if git::output(Some(root), &["rev-parse", "--verify", "--quiet", &there]).is_ok() => Known {
            mark: Some(Mark {
                commit: commit.to_owned(),
                before,
            }),
            tried,
        },
        _ => Known::default(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::disallowed_methods, clippy::unwrap_used)]
    use super::*;

    const DAY: i64 = 24 * 60 * 60;

    fn at(day: i64) -> Timestamp {
        Timestamp::from_second(1_700_000_000 + day * DAY).unwrap()
    }

    /// A commit on this one, made on a day.
    fn commit(root: &Path, on: Option<&str>, day: i64) -> String {
        let date = for_git(at(day));
        let who = ["-c", "user.name=A", "-c", "user.email=a@example.com"];
        let tree = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"; // an empty one
        let parent = on.map(|on| ["-p", on]);
        let args: Vec<&str> = who
            .into_iter()
            .chain(["commit-tree", tree, "-m", "x"])
            .chain(parent.into_iter().flatten())
            .collect();
        let env = [
            ("GIT_AUTHOR_DATE", std::ffi::OsStr::new(date.as_str())),
            ("GIT_COMMITTER_DATE", std::ffi::OsStr::new(date.as_str())),
        ];
        let made = git::output_with_env(Some(root), &args, None, &env).unwrap();
        made.trim().to_owned()
    }

    fn log(root: &Path, which: &[String]) -> String {
        let which = which.iter().map(String::as_str);
        let args: Vec<&str> = ["log", "--format=%H"].into_iter().chain(which).collect();
        git::output(Some(root), &args).unwrap()
    }

    /// Whatever the clocks said, and whatever was asked before, it's what going through all of history finds.
    #[test]
    fn nothing_thats_late_enough_is_missed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git::output(Some(root), &["init", "-q", "-b", "main"]).unwrap();
        git::output(Some(root), &["hash-object", "-t", "tree", "-w", "/dev/null"]).unwrap();
        let mut head: Option<String> = None;
        let move_to = |to: &str| git::output(Some(root), &["update-ref", "HEAD", to]).unwrap();
        let kept = Lately::default();
        let same = |when: &str| {
            for day in [600, 100, 101, 250, 40, 399, 90, 0] {
                let all = log(root, &[format!("--since-as-filter={}", for_git(at(day)))]);
                for lately in [&kept, &Lately::default()] {
                    assert_eq!(log(root, &lately.since(root, at(day))), all, "day {day}, {when}");
                }
            }
        };
        // Some are late, some early, and each run of a hundred ends far on, with one from days before after it.
        for day in 0..400 {
            let clock = match day % 50 {
                7 => day - 60,
                13 => day + 45,
                _ => day,
            };
            head = Some(commit(root, head.as_deref(), clock));
            if day % 100 == 99 {
                move_to(head.as_deref().unwrap());
                same(&format!("up to {day}"));
            }
        }
        assert!(git::cache_dir(root).unwrap().join("lately.txt").exists());
        // Another history altogether, with what was known gone.
        let other = commit(root, None, 80);
        let other = commit(root, Some(&other), 300);
        move_to(&other);
        git::output(Some(root), &["reflog", "expire", "--expire=now", "--all"]).unwrap();
        git::output(Some(root), &["gc", "-q", "--prune=now"]).unwrap();
        let fresh = Lately::default();
        for day in [200, 90, 60] {
            let all = log(root, &[format!("--since-as-filter={}", for_git(at(day)))]);
            assert_eq!(log(root, &fresh.since(root, at(day))), all, "day {day}");
        }
    }

    /// That it helps: what's far behind isn't gone through again.
    #[test]
    fn whats_long_past_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git::output(Some(root), &["init", "-q", "-b", "main"]).unwrap();
        git::output(Some(root), &["hash-object", "-t", "tree", "-w", "/dev/null"]).unwrap();
        let first = commit(root, None, 1);
        let last = commit(root, Some(&first), 200);
        git::output(Some(root), &["update-ref", "HEAD", &last]).unwrap();
        let since = Lately::default().since(root, at(100));
        assert_eq!(since.last(), Some(&format!("^{first}")), "{since:?}");
    }
}
