//! Where a file is in a plan.

use std::{
    borrow::Borrow,
    fmt,
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// A file's path inside the plan's directory, with `/` between its parts on every system:
/// `tasks/0A3/T0A3F1-retry-sync.md`. It's the same text that git and a Markdown link use, so it's what files
/// are known by in maps, and it becomes a path on disk only at the disk. Its parts are found once, when it's
/// made, so asking for its area, bucket or name splits nothing.
#[derive(Debug, Clone, Default)]
pub struct Place {
    text: String,
    area: Area,
    /// Where the bucket is in the text, for an item's file in tasks/ or archive/.
    bucket: Option<(usize, usize)>,
    /// Where the file's name starts.
    name: usize,
}

/// Which part of a plan a file is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Area {
    /// `tasks/`, the plan's items.
    Tasks,
    /// `archive/`, items put away.
    Archive,
    /// Anything else: the README, `config.yml`, `people.yml`.
    #[default]
    Other,
}

pub const TASKS: &str = "tasks";
pub const ARCHIVE: &str = "archive";
/// The start of every place in tasks/.
pub const TASKS_IN: &str = "tasks/";
/// The start of every place in archive/.
pub const ARCHIVE_IN: &str = "archive/";

impl Place {
    /// An item's file in a bucket of tasks/.
    pub fn task(bucket: &str, name: &str) -> Place {
        Place::from(format!("{TASKS}/{bucket}/{name}"))
    }

    /// An item's file in a bucket of archive/.
    pub fn archived(bucket: &str, name: &str) -> Place {
        Place::from(format!("{ARCHIVE}/{bucket}/{name}"))
    }

    /// The place of a path under the plan's directory `root`: None for one outside it, one that goes up out of
    /// it, or one that isn't Unicode.
    pub fn of(root: &Path, path: &Path) -> Option<Place> {
        let inside = path.strip_prefix(root).ok()?;
        let mut parts = Vec::new();
        for part in inside.components() {
            match part {
                Component::Normal(part) => parts.push(part.to_str()?),
                Component::CurDir => {}
                _ => return None,
            }
        }
        (!parts.is_empty()).then(|| Place::from(parts.join("/")))
    }

    /// Where it is on disk, in the plan's directory `root`.
    pub fn on_disk(&self, root: &Path) -> PathBuf {
        let mut path = root.to_path_buf();
        path.extend(self.text.split('/'));
        path
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The file's name: `T0A3F1-retry-sync.md`.
    pub fn name(&self) -> &str {
        self.text.get(self.name..).unwrap_or_default()
    }

    pub fn area(&self) -> Area {
        self.area
    }

    /// The bucket of an item's file, in tasks/ or archive/: `0A3`. None for a place of any other shape.
    pub fn bucket(&self) -> Option<&str> {
        self.bucket.and_then(|(from, to)| self.text.get(from..to))
    }

    /// The same file in archive/ if it's in tasks/, and the other way round.
    pub fn moved_to(&self, area: Area) -> Option<Place> {
        let bucket = self.bucket()?;
        match area {
            Area::Tasks => Some(Place::task(bucket, self.name())),
            Area::Archive => Some(Place::archived(bucket, self.name())),
            Area::Other => None,
        }
    }
}

/// The name of the file at a place written as text, as git and links give it.
pub fn name_of(place: &str) -> &str {
    place.rsplit('/').next().unwrap_or(place)
}

impl From<String> for Place {
    fn from(text: String) -> Place {
        let name = text.rfind('/').map_or(0, |at| at + 1);
        let (area, bucket) = match text.split('/').collect::<Vec<_>>().as_slice() {
            [top @ (TASKS | ARCHIVE), bucket, _] => {
                let area = if *top == TASKS { Area::Tasks } else { Area::Archive };
                (area, Some((top.len() + 1, top.len() + 1 + bucket.len())))
            }
            [TASKS, ..] => (Area::Tasks, None),
            [ARCHIVE, ..] => (Area::Archive, None),
            _ => (Area::Other, None),
        };
        Place {
            text,
            area,
            bucket,
            name,
        }
    }
}

impl From<&str> for Place {
    fn from(text: &str) -> Place {
        Place::from(text.to_owned())
    }
}

impl From<Place> for String {
    fn from(place: Place) -> String {
        place.text
    }
}

/// Two places are the same if their text is: the rest is found from it.
impl PartialEq for Place {
    fn eq(&self, other: &Place) -> bool {
        self.text == other.text
    }
}

impl Eq for Place {}

impl PartialOrd for Place {
    fn partial_cmp(&self, other: &Place) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Place {
    fn cmp(&self, other: &Place) -> std::cmp::Ordering {
        self.text.cmp(&other.text)
    }
}

impl std::hash::Hash for Place {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.text.hash(state);
    }
}

impl Serialize for Place {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&self.text)
    }
}

impl<'de> Deserialize<'de> for Place {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Place, D::Error> {
        String::deserialize(from).map(Place::from)
    }
}

impl Borrow<str> for Place {
    fn borrow(&self) -> &str {
        &self.text
    }
}

/// Read as the text it is.
impl std::ops::Deref for Place {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

impl AsRef<str> for Place {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

impl PartialEq<str> for Place {
    fn eq(&self, other: &str) -> bool {
        self.text == other
    }
}

impl PartialEq<&str> for Place {
    fn eq(&self, other: &&str) -> bool {
        self.text == *other
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::path::Path;

    use super::{Area, Place};

    #[test]
    fn a_place_goes_to_disk_and_back() {
        let root = Path::new("repo").join(".plan");
        let place = Place::task("0A3", "T0A3F1-retry-sync.md");
        let path = place.on_disk(&root);
        assert_eq!(path, root.join("tasks").join("0A3").join("T0A3F1-retry-sync.md"));
        assert_eq!(Place::of(&root, &path), Some(place.clone()));
        assert_eq!(
            (place.name(), place.bucket(), place.area()),
            ("T0A3F1-retry-sync.md", Some("0A3"), Area::Tasks)
        );
        assert_eq!(
            place.moved_to(Area::Archive).unwrap().as_str(),
            "archive/0A3/T0A3F1-retry-sync.md"
        );
    }

    #[test]
    fn only_what_is_inside_has_a_place() {
        let root = Path::new("repo").join(".plan");
        assert_eq!(Place::of(&root, Path::new("elsewhere/x.md")), None);
        assert_eq!(Place::of(&root, &root.join("..").join("x.md")), None);
        assert_eq!(Place::of(&root, &root), None);
        let readme = Place::of(&root, &root.join("README.md")).unwrap();
        assert_eq!(
            (readme.area(), readme.bucket(), readme.name()),
            (Area::Other, None, "README.md")
        );
        let odd = Place::from("tasks/0A3/deeper/x.md");
        assert_eq!((odd.area(), odd.bucket(), odd.name()), (Area::Tasks, None, "x.md"));
    }
}
