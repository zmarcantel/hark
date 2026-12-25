//! Which item an id meant.
//!
//! Two branches can each give a new item the same id, and the one that's merged second gets another. Commit
//! messages can't be changed by a merge, and a branch may go on with the old id, so an id alone doesn't say
//! which item someone meant. What says it is the plan that they had: the id is the one of a file there,
//! whose name goes on with a slug that never changes, whatever the item's id or title becomes. So an id in a
//! commit is looked up among the files of that commit, and the file is then followed to the id it has here.

use std::collections::{HashMap, HashSet};

use crate::{format::ids::Ids, format::item::ItemId};

/// The task files of a plan at some point, by name, and what each is an item's.
#[derive(Debug, Default)]
pub struct Names {
    ids: Option<Ids>,
    all: HashSet<String>,
    /// The ids in use.
    used: HashSet<ItemId>,
    by_slug: HashMap<String, Vec<ItemId>>,
}

impl Names {
    pub fn new<'n>(ids: &Ids, names: impl IntoIterator<Item = &'n str>) -> Names {
        let mut out = Names {
            ids: Some(ids.clone()),
            ..Names::default()
        };
        for name in names {
            let Some((id, slug)) = ids.split_name(name) else {
                continue;
            };
            out.used.insert(id.into());
            out.by_slug.entry(slug.to_owned()).or_default().push(id.into());
            out.all.insert(name.to_owned());
        }
        out
    }

    /// How the name of the only file with an id goes on.
    pub(crate) fn slug_of(&self, id: &ItemId) -> Option<&str> {
        let mut found = self
            .all
            .iter()
            .filter_map(|n| self.ids.as_ref()?.split_name(n))
            .filter(|(i, _)| *i == id.as_str());
        found.next().map(|(_, slug)| slug).filter(|_| found.next().is_none())
    }

    /// The id of the item in a file that had this name somewhere else: the same, or the one that was given to
    /// it since, which is always higher. None if it isn't here, or can't be told.
    pub(crate) fn id_of(&self, name: &str) -> Option<ItemId> {
        let ids = self.ids.as_ref()?;
        let (id, slug) = ids.split_name(name)?;
        if self.all.contains(name) {
            return Some(id.into());
        }
        let was = ids.number(id);
        match self.by_slug.get(slug).map(Vec::as_slice) {
            Some([now]) if ids.number(now) > was => Some(now.clone()),
            _ => None,
        }
    }

    /// The id that each item has here, by the one it has where these are its files, for those that are here.
    pub(crate) fn followed<'n>(&self, there: impl IntoIterator<Item = &'n str>) -> HashMap<ItemId, ItemId> {
        let one = |name: &str| {
            let (id, _) = self.ids.as_ref()?.split_name(name)?;
            Some((id.into(), self.id_of(name)?))
        };
        there.into_iter().filter_map(one).collect()
    }

    /// The item here that an id meant where these files had it. An id that no file had there, as that of an
    /// item made on another branch, means what it does here; and so does that of a file that's gone, unless
    /// another item has it now.
    pub fn meant(&self, id: &ItemId, files: &[String]) -> Option<ItemId> {
        let [file] = files else {
            return Some(id.clone());
        };
        self.id_of(file)
            .or_else(|| (!self.used.contains(id)).then(|| id.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_means_the_file_that_had_it() {
        let names = Names::new(
            &Ids::new("T"),
            ["T00002-theirs.md", "T00005-mine.md", "T00006-twin.md", "T00007-twin.md"],
        );
        let meant = |id: &str, files: &[&str]| {
            let files: Vec<String> = files.iter().map(|f| (*f).to_owned()).collect();
            names.meant(&id.into(), &files).map(|i| i.to_string())
        };
        assert_eq!(meant("T00002", &["T00002-mine.md"]).as_deref(), Some("T00005"));
        assert_eq!(meant("T00002", &["T00002-theirs.md"]).as_deref(), Some("T00002"));
        assert_eq!(meant("T00002", &[]).as_deref(), Some("T00002"));
        assert_eq!(meant("T00002", &["T00002-gone.md"]), None, "it's someone else's now");
        assert_eq!(meant("T00003", &["T00003-gone.md"]).as_deref(), Some("T00003"));
        assert_eq!(meant("T00002", &["T00002-twin.md"]), None, "it could be either");
        assert_eq!(
            meant("T00009", &["T00009-mine.md"]).as_deref(),
            Some("T00009"),
            "an id that's given is never lower"
        );
    }
}
