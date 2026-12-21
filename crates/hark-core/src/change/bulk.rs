//! Changes to many plan files at once: read them all, and work out what they're to hold. Renumbering,
//! archiving and renaming a person all do this, and some move files.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

use rayon::prelude::*;
use thiserror::Error;

use crate::{
    change::edit::Text,
    format::ids::{has_scheme, link_targets},
    format::place::Place,
    git,
    plan::{Overlay, normal, relative},
    storage::files::{FileError, SYMLINK},
    text,
};

#[derive(Debug, Error)]
pub enum BulkError {
    #[error("{0} {SYMLINK}")]
    Linked(PathBuf),
    #[error(transparent)]
    File(#[from] FileError),
    #[error("{to} is there already; moving {from} over it would lose one of them")]
    Occupied { from: String, to: String },
}

/// The files with some changed: `change` is given each one's place and text, with Unix line endings,
/// and gives back what it's to be, or None to leave it. Bytes that aren't UTF-8 stay as they are.
pub fn rewritten(files: &Overlay, change: impl Fn(&str, &str) -> Option<String> + Sync) -> Overlay {
    let one = |(place, data): (&Place, &Option<Vec<u8>>)| {
        let new = data.as_deref().and_then(Text::read_any).and_then(|t| {
            let new = change(place, &t.text).filter(|new| *new != t.text)?;
            Some(t.holding(new).bytes())
        });
        (place.clone(), new.or_else(|| data.clone()))
    };
    files.par_iter().map(one).collect()
}

/// Where files go: the old place to the new.
pub(crate) type Moves = BTreeMap<Place, Place>;

/// The files after moving some, with every relative link in every file rewritten to reach its target
/// from where both now are. Links that still work are left exactly as written.
pub fn relocate(files: &Overlay, moves: &Moves) -> Result<Overlay, BulkError> {
    let mut taken = HashSet::new();
    for place in files.keys() {
        let to = moves.get(place).unwrap_or(place);
        let in_the_way = to != place && files.contains_key(to.as_str()) && !moves.contains_key(to.as_str());
        if in_the_way || !taken.insert(to) {
            return Err(BulkError::Occupied {
                from: place.to_string(),
                to: to.to_string(),
            });
        }
    }
    let after = rewritten(files, |place, text| Some(relink(text, place, moves)));
    Ok(after
        .into_iter()
        .map(|(place, data)| (moves.get(place.as_str()).cloned().unwrap_or(place), data))
        .collect())
}

fn directory_of(place: &str) -> &str {
    place.rsplit_once('/').map_or("", |(directory, _)| directory)
}

/// The text of the file at `place` with its links to reach what they did.
fn relink(markdown: &str, place: &str, moves: &Moves) -> String {
    let (from, to) = (
        directory_of(place),
        directory_of(moves.get(place).map_or(place, Place::as_str)),
    );
    let mut out = String::with_capacity(markdown.len());
    let mut at = 0;
    for range in link_targets(markdown) {
        let target = text::slice(markdown, range.start, range.end);
        let path = target.split('#').next().unwrap_or_default();
        if path.is_empty() || path.starts_with('/') || has_scheme(target) {
            continue;
        }
        let Some(led) = normal(&format!("{from}/{path}")) else {
            // Out of the plan, such as to a design document: it's as far from any file in a bucket.
            if let Some(path) = outside(path, from, to) {
                out.push_str(text::slice(markdown, at, range.start));
                out.push_str(&path);
                at = range.start + text::slice_to(target, target.find('#').unwrap_or(target.len())).len();
            }
            continue;
        };
        let leads = moves.get(led.as_str()).map_or(led.as_str(), Place::as_str);
        if leads == led && from == to {
            continue;
        }
        out.push_str(text::slice(markdown, at, range.start));
        out.push_str(&relative(leads, to));
        at = range.start + path.len();
    }
    out.push_str(text::slice_from(markdown, at));
    out
}

/// A link that leaves the plan, for a file moved to a directory deeper or shallower than it was.
fn outside(path: &str, from: &str, to: &str) -> Option<String> {
    let depth = |directory: &str| directory.split('/').filter(|p| !p.is_empty()).count();
    if depth(from) == depth(to) {
        return None;
    }
    let up = path.split('/').take_while(|p| *p == "..").count();
    let rest = path.split('/').skip(up);
    let up = up + depth(to) - depth(from).min(up + depth(to));
    Some(std::iter::repeat_n("..", up).chain(rest).collect::<Vec<_>>().join("/"))
}

/// The repository's other files that link to any of these plan files by the path given, the one it had.
/// They aren't the plan's to change, so whoever moved it is told.
pub(crate) fn linked_from_outside(root: &Path, moved: &HashSet<&str>) -> Vec<String> {
    let (Some(top), Some(name)) = (root.parent(), root.file_name().and_then(|n| n.to_str())) else {
        return Vec::new();
    };
    if moved.is_empty() {
        return Vec::new();
    }
    let pattern = r"(tasks|archive)/[0-9A-F]{3,}/[A-Z]{1,3}-?[0-9A-F]{5,}-[a-z0-9-]+\.md";
    let besides = format!(":!{name}");
    let args = [
        "grep",
        "-I",
        "-o",
        "-z",
        "--untracked",
        "-E",
        pattern,
        "--",
        ".",
        &besides,
    ];
    let Ok(done) = git::run(Some(top), &args, None) else {
        return Vec::new();
    };
    let found = String::from_utf8_lossy(&done.stdout);
    let linking = found
        .lines()
        .filter_map(|l| l.split_once('\0'))
        .filter(|(_, link)| moved.contains(link));
    let mut out: Vec<String> = linking.map(|(path, _)| path.to_owned()).collect();
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moves(pairs: &[(&str, &str)]) -> Moves {
        pairs.iter().map(|(a, b)| (Place::from(*a), Place::from(*b))).collect()
    }

    #[test]
    fn links_reach_what_they_did() {
        let moves = moves(&[
            ("tasks/000/T00001-a.md", "archive/000/T00001-a.md"),
            ("tasks/000/T00002-b.md", "tasks/001/T00102-b.md"),
        ]);
        let text = "[a](T00001-a.md#x \"t\") [b](T00002-b.md) [c](T00003-c.md) [d](../../../docs/d.md) [e](https://x/T00001-a.md)";
        assert_eq!(
            relink(text, "tasks/000/T00003-c.md", &moves),
            "[a](../../archive/000/T00001-a.md#x \"t\") [b](../001/T00102-b.md) [c](T00003-c.md) [d](../../../docs/d.md) [e](https://x/T00001-a.md)"
        );
        assert_eq!(
            relink(text, "tasks/000/T00001-a.md", &moves),
            "[a](T00001-a.md#x \"t\") [b](../../tasks/001/T00102-b.md) [c](../../tasks/000/T00003-c.md) [d](../../../docs/d.md) [e](https://x/T00001-a.md)"
        );
        assert_eq!(
            relink("[a](tasks/000/T00001-a.md)", "README.md", &moves),
            "[a](archive/000/T00001-a.md)"
        );
    }

    #[test]
    fn nothing_is_moved_over_another() {
        let files: Overlay = ["a", "b"].iter().map(|p| (Place::from(*p), Some(Vec::new()))).collect();
        assert!(relocate(&files, &moves(&[("a", "b")])).is_err());
        assert!(relocate(&files, &moves(&[("a", "c"), ("b", "c")])).is_err());
        assert!(relocate(&files, &moves(&[("a", "b"), ("b", "a")])).is_ok());
    }

    #[test]
    fn a_link_out_of_the_plan_follows_a_change_of_depth() {
        let moved = |from, to| outside("../../../docs/a/../d.md", from, to);
        assert_eq!(moved("tasks/000", "archive/000"), None);
        assert_eq!(moved("tasks/000", "tasks").as_deref(), Some("../../docs/a/../d.md"));
        assert_eq!(
            moved("tasks/000", "tasks/000/more").as_deref(),
            Some("../../../../docs/a/../d.md")
        );
    }
}
