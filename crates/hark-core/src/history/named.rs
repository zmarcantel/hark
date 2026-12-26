//! Which items each commit names, for every commit that HEAD comes from.
//!
//! To have git look for an id in every message takes it as long as the history is, each time. So it's read once, and
//! kept in the clone. When HEAD has moved, only the commits that it has gained are read, and those that it has lost are
//! left out: what's kept is always what `git log` would go through.

use std::{
    collections::{BTreeSet, HashSet},
    fmt::Write as _,
    fs,
    io::{BufRead, BufReader, Read},
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
};

use rayon::prelude::*;

use crate::{
    format::ids::Ids,
    format::item::ItemId,
    git::{self, GitError},
    history::gitlog::{VERIFIED, ids_in},
    storage::files,
};

/// Made again when what's kept changes shape.
const FORM: &str = "1";

/// Marks a commit that may say that something was verified.
const MARK: char = '*';

#[derive(Debug, Default)]
pub(crate) struct Named {
    /// The commit that it's all up to.
    head: String,
    /// A line for each commit that names anything, the newest first: `<hash> T00012 T00027`, or `<hash>* T00012`. Each
    /// line has a space before its end too, so that an id can be looked for with one on either side.
    lines: String,
}

/// What was read last, for whoever asks again.
#[derive(Debug, Default)]
pub(crate) struct Kept(Mutex<Arc<Named>>);

impl Kept {
    pub fn read(&self, top: &Path, ids: &Ids) -> Result<Arc<Named>, GitError> {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (directory, head) = git::cache_dir_and(top, "HEAD")?;
        if last.head != head {
            *last = Arc::new(Named::read(top, ids, &directory.join("named.txt"), head)?);
        }
        Ok(Arc::clone(&last))
    }
}

impl Named {
    fn read(top: &Path, ids: &Ids, path: &Path, head: String) -> Result<Named, GitError> {
        let salt = format!(
            "{FORM} {} {}",
            ids.prefix,
            path.parent().map(git::shallow).unwrap_or_default()
        );
        let kept = fs::read_to_string(path).unwrap_or_default();
        let mut parts = kept.splitn(3, '\n');
        let is_ours = parts.next() == Some(salt.as_str());
        let (tip, had) = match (is_ours, parts.next(), parts.next()) {
            (true, Some(tip), Some(had)) => (tip, had),
            _ => ("", ""),
        };
        if tip == head {
            let lines = had.to_owned();
            return Ok(Named { head, lines });
        }
        // The commit that was read up to may be gone, as after a rebase. Then it's all read again.
        let lost = if tip.is_empty() {
            None
        } else {
            git::output(Some(top), &["rev-list", tip, "--not", &head]).ok()
        };
        let mut lines = match &lost {
            Some(_) => read_messages(top, ids, &[&head, "--not", tip])?,
            None => read_messages(top, ids, &[&head])?,
        };
        if let Some(lost) = lost {
            let lost: HashSet<&str> = lost.lines().collect();
            if lost.is_empty() {
                lines.push_str(had);
            } else {
                let sha = |line: &str| line.split([MARK, ' ']).next().is_some_and(|sha| lost.contains(sha));
                had.split_inclusive('\n')
                    .filter(|line| !sha(line))
                    .for_each(|line| lines.push_str(line));
            }
        }
        // With nowhere to keep it, as on a read-only disk, it's worked out again each time.
        let _ = files::write_own(path, format!("{salt}\n{head}\n{lines}").as_bytes());
        Ok(Named { head, lines })
    }

    /// The commits that name any of these.
    pub fn naming(&self, ids: &BTreeSet<&ItemId>) -> Vec<&str> {
        let starts = |id: &&ItemId| -> Vec<usize> {
            let word = format!(" {id} ");
            let found = self.lines.match_indices(&word);
            found.map(|(at, _)| self.start_of_line(at)).collect()
        };
        let mut at: Vec<usize> = ids.par_iter().flat_map_iter(starts).collect();
        at.sort_unstable();
        at.dedup();
        at.into_iter().filter_map(|at| self.commit_at(at)).collect()
    }

    /// The commits that may say that something was verified.
    pub fn may_verify(&self) -> Vec<&str> {
        let marks = self.lines.match_indices(MARK);
        marks
            .filter_map(|(at, _)| self.commit_at(self.start_of_line(at)))
            .collect()
    }

    fn start_of_line(&self, at: usize) -> usize {
        let before = self.lines.get(..at).unwrap_or_default();
        before.rfind('\n').map_or(0, |end| end + 1)
    }

    fn commit_at(&self, at: usize) -> Option<&str> {
        self.lines.get(at..)?.split([MARK, ' ']).next()
    }
}

/// A line for each of these commits that names an item. The messages aren't all held at once: those of a large
/// repository are more than a gigabyte.
fn read_messages(top: &Path, ids: &Ids, range: &[&str]) -> Result<String, GitError> {
    const AT_ONCE: usize = 4096;
    let mut log = git::command(Some(top))?;
    log.args(["log", "--format=%H%n%B%x00"]).args(range).arg("--");
    log.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut log = log.spawn().map_err(GitError::Missing)?;
    let mut out = String::new();
    if let Some(said) = log.stdout.take() {
        let mut said = BufReader::with_capacity(1 << 20, said);
        let mut records: Vec<Vec<u8>> = Vec::with_capacity(AT_ONCE);
        loop {
            let mut record = Vec::new();
            let read = said.read_until(0, &mut record).map_err(GitError::Missing)?;
            if read > 0 {
                records.push(record);
            }
            if records.len() == AT_ONCE || read == 0 {
                let lines: Vec<String> = records.par_iter().filter_map(|r| line(ids, r)).collect();
                out.extend(lines);
                records.clear();
            }
            if read == 0 {
                break;
            }
        }
    }
    let mut stderr = String::new();
    if let Some(mut why) = log.stderr.take() {
        let _ = why.read_to_string(&mut stderr);
    }
    if log.wait().map_err(GitError::Missing)?.success() {
        Ok(out)
    } else {
        Err(GitError::Failed {
            command: "log".to_owned(),
            stderr: stderr.trim().to_owned(),
        })
    }
}

/// The line for one commit, if it names an item.
fn line(ids: &Ids, record: &[u8]) -> Option<String> {
    let said = String::from_utf8_lossy(record);
    let (sha, message) = said.trim_start_matches('\n').split_once('\n')?;
    let named = ids_in(ids, message);
    if named.is_empty() {
        return None;
    }
    let mut out = sha.to_owned();
    if message.lines().any(may_verify) {
        out.push(MARK);
    }
    for id in named {
        let _ = write!(out, " {id}");
    }
    out.push_str(" \n");
    Some(out)
}

/// Whether a line begins as the trailer does. Whether git takes it for one is asked of git.
fn may_verify(line: &str) -> bool {
    let name = line.split(':').next().unwrap_or_default();
    name.len() < line.len() && name.trim_end().eq_ignore_ascii_case(VERIFIED)
}

/// Have git tell of these commits alone, the newest first. Those that aren't here are passed over.
pub(crate) fn log_of(root: &Path, commits: &[&str], format: &str) -> Result<String, GitError> {
    if commits.is_empty() {
        return Ok(String::new()); // with none, it would tell of HEAD
    }
    let asked: String = commits.iter().flat_map(|c| [c, "\n"]).collect();
    let args = ["log", "--ignore-missing", "--no-walk=sorted", "--stdin", format];
    git::output_with_env(Some(root), &args, Some(asked.as_bytes()), &git::FETCHING_NOTHING)
}
