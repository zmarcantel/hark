//! One commit, whole: what it says, the items it's about, and the files it changed.

use std::collections::{BTreeMap, BTreeSet};

use super::{Commit, Result, gitlog};
use crate::{
    format::item::{Handle, ItemId},
    people::People,
    plan::Plan,
    text::capitalized,
};

/// A file that a commit changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Touched {
    /// As git has it: A for added, M for modified, D for deleted, R for renamed, and so on.
    pub how: char,
    pub path: String,
    /// What it was called before, if it's renamed or a copy.
    pub was: Option<String>,
    /// Lines added and removed; None if it isn't text.
    pub lines: Option<(u64, u64)>,
}

#[derive(Debug, Clone)]
pub struct Shown {
    pub commit: Commit,
    /// The items its message names, each with the trailer that does: those with one first, as they're written.
    pub named: Vec<(ItemId, Option<String>)>,
    /// The items whose files it changes.
    pub changed: BTreeSet<ItemId>,
    pub files: Vec<Touched>,
}

/// A commit by its hash, or enough of it. None if there's no such commit here.
pub fn commit(plan: &Plan, hash: &str) -> Result<Option<Shown>> {
    let (history, known) = (&plan.history, plan.known());
    let Some(sha) = history.commits_called(&[hash]).into_iter().next().flatten() else {
        return Ok(None);
    };
    let Some(mut commit) = history.commit(&sha, known)? else {
        return Ok(None);
    };
    let emails = plan.people.as_ref().map(People::by_email).unwrap_or_default();
    commit.who = emails.get(&commit.email.to_lowercase()).cloned();

    let ours: Vec<String> = known.config.trailers().into_iter().map(|(name, _)| name).collect();
    let trailers = history.trailers(&sha);
    let lines = trailers.iter().filter(|t| ours.contains(&t.name.to_lowercase()));
    let asked: Vec<(String, ItemId)> = lines
        .flat_map(|t| {
            let ids = known.ids.mentions(&t.value).into_iter();
            ids.map(|(_, id)| (capitalized(&t.name), id))
        })
        .collect();
    let then: Vec<(&str, ItemId)> = asked.iter().map(|(_, id)| (sha.as_str(), id.clone())).collect();
    let mut named: Vec<(ItemId, Option<String>)> = Vec::new();
    for ((trailer, _), now) in asked.into_iter().zip(history.meant(known, &then)) {
        if let Some(id) = now.filter(|id| named.iter().all(|(n, _)| n != id)) {
            named.push((id, Some(trailer)));
        }
    }
    for id in &commit.ids {
        if named.iter().all(|(n, _)| n != id) {
            named.push((id.clone(), None));
        }
    }
    Ok(Some(Shown {
        changed: commit.files.clone(),
        files: history.touched(&sha)?,
        named,
        commit,
    }))
}

/// The words in a text that could be a commit's hash, and where.
pub fn hashes(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    for word in text.split_inclusive(|c: char| !(c.is_alphanumeric() || c == '_')) {
        let bare = word.trim_end_matches(|c: char| !(c.is_alphanumeric() || c == '_'));
        if gitlog::is_hash(bare) {
            out.push(at..at + bare.len());
        }
        at += word.len();
    }
    out
}

/// What git said with `--name-status -z` and with `--numstat -z`, of the same files.
pub(super) fn touched(status: &str, counts: &str) -> Vec<Touched> {
    let mut counted: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    let mut parts = counts.split('\0').map(|p| p.trim_start_matches('\n'));
    while let Some(part) = parts.next() {
        let mut fields = part.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (fields.next(), fields.next(), fields.next()) else {
            continue;
        };
        // A renamed file's names come after, the old one first.
        let path = if path.is_empty() {
            parts.next();
            parts.next().unwrap_or_default()
        } else {
            path
        };
        if let (Ok(added), Ok(removed)) = (added.parse(), removed.parse()) {
            counted.insert(path, (added, removed));
        }
    }
    let mut out = Vec::new();
    let mut parts = status.split('\0').map(|p| p.trim_start_matches('\n'));
    while let Some(how) = parts.next() {
        let Some(how) = how.chars().next() else { continue };
        let Some(first) = parts.next() else { break };
        let (was, path) = if matches!(how, 'R' | 'C') {
            (Some(first.to_owned()), parts.next().unwrap_or_default())
        } else {
            (None, first)
        };
        out.push(Touched {
            how,
            path: path.to_owned(),
            was,
            lines: counted.get(path).copied(),
        });
    }
    out
}

impl Shown {
    /// Who made it: by name, with their handle if they're in people.yml.
    pub fn author(&self) -> String {
        let handle = self.commit.who.as_ref().map(Handle::to_string);
        match handle {
            Some(handle) => format!("{} (@{handle})", self.commit.author),
            None => self.commit.author.clone(),
        }
    }

    /// The message, but for its first line.
    pub fn rest(&self) -> &str {
        let body = self.commit.body.as_str();
        body.split_once('\n')
            .map(|(_, rest)| rest.trim_matches('\n'))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text;

    #[test]
    fn words_that_could_be_hashes_are_found() {
        let found = |said: &str| -> Vec<String> {
            hashes(said)
                .into_iter()
                .map(|r| text::slice(said, r.start, r.end).to_owned())
                .collect()
        };
        let long = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(found("see abc1234, and (DEADBEEF)."), ["abc1234", "DEADBEEF"]);
        assert_eq!(found("abc1234..def5678"), ["abc1234", "def5678"]);
        assert_eq!(found(&format!("reverts commit {long}.")), [long]);
        assert_eq!(found("日本 abc1234 日本"), ["abc1234"]);
        // Too short, not hex, or part of a longer word.
        for text in ["abc123", "abc123g", "gabc1234", "abc1234_x", "日abc1234", "T00012", ""] {
            assert_eq!(found(text), Vec::<String>::new(), "{text}");
        }
    }

    #[test]
    fn files_are_read_with_their_lines() {
        let status = "\nM\0a b.rs\0R090\0old\tname\0new\nname\0A\0pic.png\0D\0gone\0";
        let counts = "\n3\t1\ta b.rs\x002\t0\t\0old\tname\0new\nname\0-\t-\tpic.png\x000\t9\tgone\0";
        let file = |how, path: &str, was: Option<&str>, lines| Touched {
            how,
            path: path.to_owned(),
            was: was.map(str::to_owned),
            lines,
        };
        assert_eq!(
            touched(status, counts),
            [
                file('M', "a b.rs", None, Some((3, 1))),
                file('R', "new\nname", Some("old\tname"), Some((2, 0))),
                file('A', "pic.png", None, None),
                file('D', "gone", None, Some((0, 9))),
            ]
        );
        assert_eq!(touched("", ""), []);
    }
}
