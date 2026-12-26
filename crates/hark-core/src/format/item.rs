//! What one task file says: its kind, status, people and the rest, each of its own type, so that
//! nothing past the parser has to wonder what a string holds.

use std::{
    borrow::{Borrow, Cow},
    collections::BTreeSet,
    fmt,
    ops::Deref,
    sync::Arc,
};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use strum::{EnumString, IntoStaticStr, VariantArray, VariantNames};

use crate::{format::characters::one_run, format::units::Estimate, format::wait::Wait};

macro_rules! name {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Arc<str>);

        impl $name {
            pub fn new(text: impl Into<Arc<str>>) -> Self {
                $name(text.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl Deref for $name {
            type Target = str;

            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.pad(&self.0)
            }
        }

        impl PartialEq<str> for $name {
            fn eq(&self, other: &str) -> bool {
                &*self.0 == other
            }
        }

        impl From<&str> for $name {
            fn from(text: &str) -> Self {
                $name(text.into())
            }
        }
    };
}

name! {
    /// An item's id, as the plan writes it: `T0A3F1`. What people type becomes one through `Ids`.
    ItemId
}

/// A hash for ids: they're a few letters and digits, and a plan looks each of its own up several times as it's
/// read, so a hash made to resist any attack costs more than it's worth. It starts from a number no file can
/// know, so that nobody can pick ids that all land in one place and make a plan slow to read.
#[derive(Debug, Clone, Copy)]
pub(crate) struct IdHasher(u64);

/// Where each run's hashes start.
#[derive(Debug, Clone, Copy)]
pub(crate) struct IdHashing(u64);

impl Default for IdHashing {
    fn default() -> IdHashing {
        use std::hash::{BuildHasher, Hasher};
        IdHashing(std::collections::hash_map::RandomState::new().build_hasher().finish())
    }
}

impl std::hash::BuildHasher for IdHashing {
    type Hasher = IdHasher;

    fn build_hasher(&self) -> IdHasher {
        IdHasher(self.0)
    }
}

pub(crate) type ById<T> = std::collections::HashMap<ItemId, T, IdHashing>;

impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0; 8];
            word.iter_mut().zip(chunk).for_each(|(to, from)| *to = *from);
            let mixed = u128::from(self.0 ^ u64::from_le_bytes(word)) * 0x9E37_79B9_7F4A_7C15;
            self.0 = (mixed as u64) ^ ((mixed >> 64) as u64);
        }
    }
}

impl ItemId {
    /// To sort by: the order ids are given in, also past five digits, where the order of text stops being it.
    pub fn rank(&self) -> (usize, &str) {
        (self.len(), self)
    }
}
name! {
    /// What items call a person: `ana`, from `.plan/people.yml`.
    Handle
}

/// What an item is.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    IntoStaticStr,
    EnumString,
    VariantArray,
    VariantNames,
)]
#[strum(serialize_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Task,
    Milestone,
    Decision,
}
words!(Kind);

/// Where an item's work is.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    IntoStaticStr,
    EnumString,
    VariantArray,
    VariantNames,
)]
#[strum(serialize_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Todo,
    InProgress,
    /// Whoever did the last part has finished it, and whoever has it now hasn't started theirs.
    HandedOff,
    Done,
    Dropped,
}
words!(Status);

/// How much an item matters, from least to most.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    IntoStaticStr,
    EnumString,
    VariantArray,
    VariantNames,
)]
#[strum(serialize_all = "UPPERCASE")]
#[serde(rename_all = "UPPERCASE")]
pub enum Impact {
    Xs,
    S,
    M,
    L,
    Xl,
}
words!(Impact);

impl Impact {
    /// What an item that doesn't say counts as, wherever items are put in order by it: neither held back for that
    /// nor put before what someone called large.
    pub(crate) const UNSAID: Impact = Impact::M;

    /// As someone typed it: in any case. In a file it's written one way.
    pub fn typed(word: &str) -> Result<Impact, String> {
        Impact::parse(&word.trim().to_uppercase()).ok_or_else(|| Impact::problem(word))
    }

    pub(crate) fn problem(word: &str) -> String {
        format!("'{word}' is not one of {}", Impact::WORDS.join(", "))
    }
}

/// How an item involves someone. In the order a view groups by: what someone is doing, then
/// answers for, then is asked about, then only follows.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    IntoStaticStr,
    EnumString,
    VariantArray,
    VariantNames,
)]
#[strum(serialize_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Assignee,
    Owner,
    Mentioned,
    Watcher,
}
words!(Role);

/// What's made unless something else is asked for.
impl Default for Kind {
    fn default() -> Kind {
        Kind::Task
    }
}

impl Kind {
    /// Which kinds each kind may sit under. A goal inside a piece of work reads backwards, so a
    /// milestone never sits under a task, and a decision has no children.
    pub fn parents(self) -> &'static [Kind] {
        match self {
            // A decision isn't work, so anything may be grouped under one; a goal inside a piece of work reads
            // backwards.
            Kind::Milestone => &[Kind::Milestone, Kind::Decision],
            Kind::Task | Kind::Decision => &[Kind::Milestone, Kind::Task, Kind::Decision],
        }
    }
}

impl Status {
    pub fn is_open(self) -> bool {
        matches!(self, Status::Todo | Status::InProgress | Status::HandedOff)
    }

    /// Whether anyone has worked on it.
    pub fn is_begun(self) -> bool {
        matches!(self, Status::InProgress | Status::HandedOff | Status::Done)
    }

    /// Begun and not over, whether someone is at it or has yet to take it up.
    pub fn is_under_way(self) -> bool {
        matches!(self, Status::InProgress | Status::HandedOff)
    }

    /// Not dropped.
    pub fn is_live(self) -> bool {
        self != Status::Dropped
    }
}

/// What one task file says, on its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub id: ItemId,
    pub title: String,
    pub kind: Kind,
    pub status: Status,
    pub parent: Option<ItemId>,
    pub labels: Vec<String>,
    pub requires: Vec<ItemId>,
    /// What else `requires` has: what it waits for that isn't an item.
    pub waits: Vec<Wait>,
    /// The item that this one, which was dropped for it, says again.
    pub duplicate: Option<ItemId>,
    pub impact: Option<Impact>,
    pub estimate: Option<Estimate>,
    pub due: Option<Date>,
    /// When the item went in-progress; `status` records it, and reopening clears it.
    pub started: Option<Date>,
    pub finished: Option<Date>,
    /// Who answers for it.
    pub owner: Option<Handle>,
    /// Who is doing it.
    pub assignees: Vec<Handle>,
    /// Who wants to hear about it.
    pub watchers: Vec<Handle>,
    /// The teams it says have it, by the names they had when that was written.
    pub teams: Vec<String>,
    /// Who its body mentions as @handle.
    pub mentions: BTreeSet<Handle>,
}

impl Record {
    /// The title as it's said among hark's words: see `one_run`. In a file or in JSON it's as it is.
    pub fn shown(&self) -> Cow<'_, str> {
        one_run(&self.title)
    }

    pub fn is_open(&self) -> bool {
        self.status.is_open()
    }

    pub fn is_live(&self) -> bool {
        self.status.is_live()
    }

    pub fn is_milestone(&self) -> bool {
        self.kind == Kind::Milestone
    }

    pub fn is_decision(&self) -> bool {
        self.kind == Kind::Decision
    }

    pub(crate) fn is_assigned(&self, who: &str) -> bool {
        self.assignees.iter().any(|a| a == who)
    }

    /// Whether this item involves someone in this way.
    pub fn has_role(&self, who: &str, role: Role) -> bool {
        match role {
            Role::Owner => self.owner.as_deref() == Some(who),
            Role::Assignee => self.is_assigned(who),
            Role::Watcher => self.watchers.iter().any(|w| w == who),
            Role::Mentioned => self.mentions.contains(who),
        }
    }

    /// How this item involves someone: owner, assignee, watcher or mentioned, in that order.
    pub fn involves(&self, who: &str) -> Vec<Role> {
        [Role::Owner, Role::Assignee, Role::Watcher, Role::Mentioned]
            .into_iter()
            .filter(|r| self.has_role(who, *r))
            .collect()
    }

    /// Everyone the item's fields name, once each: owner, assignees, watchers.
    pub fn named(&self) -> impl Iterator<Item = &Handle> {
        let all = || self.owner.iter().chain(&self.assignees).chain(&self.watchers);
        all()
            .enumerate()
            .filter(move |(n, who)| !all().take(*n).any(|w| w == *who))
            .map(|(_, who)| who)
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, hash::BuildHasher};

    use super::*;

    /// Two runs place one id in different places, so no file can choose ids that all land in one.
    #[test]
    fn where_an_id_hashes_to_isnt_known_ahead() {
        let id = ItemId::from("T00001");
        let places: HashSet<u64> = (0..8).map(|_| IdHashing::default().hash_one(&id)).collect();
        assert!(places.len() > 1);
    }
}
