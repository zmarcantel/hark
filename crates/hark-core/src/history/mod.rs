//! What has happened to a plan, behind one trait: who did what and when, what the plan looked like then,
//! and which work is under way for an item.
//!
//! `Git` is the one that's used. Making branches and the git hooks aren't here: they're git's own, for
//! whoever uses git. `Nothing` is for a plan with no history, which is asked the same and has no answers.

pub mod branches;
pub mod catchup;
pub mod followed;
pub mod forecast;
mod git;
pub(crate) mod gitlog;
pub mod handoffs;
pub(crate) mod idle;
pub(crate) mod lately;
pub mod merged;
mod named;
pub mod questions;
pub mod resume;
pub mod review;
pub mod shown;
pub mod since;
pub mod standup;
pub(crate) mod trust;
pub mod waits;
pub(crate) mod worktrees;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt,
};

use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use self::git::Git;
use crate::{
    change::renumber::Stray,
    config::{Config, Env},
    format::ids::Ids,
    format::item::{Handle, ItemId, Kind, Status},
    history::followed::Names,
    history::shown::Touched,
    plan::Overlay,
    storage::Mark,
};

/// Why history can't answer. The message is for the user.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct HistoryError(pub String);

type Result<T> = std::result::Result<T, HistoryError>;

/// A point in history is named by a string that only the history it's from understands, as a commit's sha
/// is git's. `HEAD` is the latest, in any.
pub trait History: fmt::Debug + Send + Sync {
    /// Who's asking, as what they do here is signed.
    fn me(&self) -> Identity;

    /// What's kept beside history for this copy of the plan, or for several, under a name such as `hark.teams`.
    fn setting(&self, name: &str) -> Option<String>;

    /// Another when something that `me` goes by has changed, or something was fetched.
    fn mark(&self, env: &Env) -> Mark;

    /// Another after anything has been added to history, or to work under way.
    fn state(&self) -> String;

    // -- what was done -------------------------------------------------------------------------

    /// What names each of these items, newest first.
    fn mentions_of_each(&self, known: Known<'_>, ids: &[ItemId], limit: usize) -> Vec<Vec<Mention>>;

    /// What names an item, newest first.
    fn mentions(&self, known: Known<'_>, id: &ItemId, limit: usize) -> Vec<Mention> {
        let each = self.mentions_of_each(known, std::slice::from_ref(id), limit);
        each.into_iter().next().unwrap_or_default()
    }

    /// What was done under any of these emails in the last so many days, newest first.
    fn authored_by(&self, emails: &[String], days: u32, limit: usize, zone: &TimeZone) -> Vec<Mention>;

    /// When anything was committed under any of these emails, on any branch, newest first.
    fn times_of(&self, emails: &[String]) -> Vec<Timestamp>;

    /// The last that a branch, whose last point is `last`, had at a time, as far as was known here: not what was made
    /// by then and came to it later. None if it had nothing.
    fn held_before(&self, branch: &str, last: &str, time: Timestamp) -> Result<Option<String>>;

    /// When a remote's branch was last asked for. None for one that's only here, or if that can't be told.
    fn fetched(&self, branch: &str) -> Option<Timestamp>;

    /// Items that anything was done to since a time, or whose files hold what isn't in history yet. None if
    /// that can't be told.
    fn active_since(&self, time: Timestamp, known: Known<'_>) -> Option<HashSet<ItemId>>;

    /// When each commit since a time that names an item was written, by item, oldest first. Merges aren't among
    /// them: they name the branch that they merge.
    fn named_since(&self, time: Timestamp, known: Known<'_>) -> HashMap<ItemId, Vec<Timestamp>>;

    /// The names of the files that had an id at a point, for each that's asked about.
    fn files_with(&self, ids: &Ids, asked: &[(&str, ItemId)]) -> Vec<Vec<String>>;

    /// The item that each id meant at a point, if it's still here.
    fn meant(&self, known: Known<'_>, asked: &[(&str, ItemId)]) -> Vec<Option<ItemId>> {
        let files = self.files_with(known.ids, asked);
        asked
            .iter()
            .zip(files)
            .map(|((_, id), files)| known.names.meant(id, &files))
            .collect()
    }

    /// What undid something in the last so many days, each with what it undid.
    fn reverts(&self, days: i64) -> Vec<Revert>;

    /// What each of these commits says of itself in lines like `Fixes: T00012`, names as written. One that isn't here
    /// isn't among them.
    fn trailers_of_each(&self, commits: &[&str]) -> HashMap<String, Vec<Trailer>>;

    /// The same of one.
    fn trailers(&self, commit: &str) -> Vec<Trailer> {
        self.trailers_of_each(&[commit])
            .into_values()
            .next()
            .unwrap_or_default()
    }

    /// The commit that each of these is the hash of, or the start of its hash. None for one that isn't, or that
    /// could be several.
    fn commits_called(&self, words: &[&str]) -> Vec<Option<String>>;

    /// A commit, by its hash.
    fn commit(&self, sha: &str, known: Known<'_>) -> Result<Option<Commit>>;

    /// The files that a commit changed; for a merge, from what it was merged into.
    fn touched(&self, sha: &str) -> Result<Vec<Touched>>;

    /// What says that an item was verified as of any of these commits: each by its name, with the item's id then.
    fn verifying(&self, ids: &Ids, commits: &[&str]) -> Vec<(String, ItemId)>;

    /// Work under way, or lately merged, and the items it's for. None if it isn't kept apart from the plan.
    fn branches(&self, known: Known<'_>) -> Result<Option<Branches>>;

    // -- the plan at a point -------------------------------------------------------------------

    /// The point that someone means by a name, if any. An error if there's nowhere to look.
    fn resolve(&self, name: &str) -> Result<Option<String>>;

    /// What each commit says that's after one point and in another's past, merges too, the newest first.
    fn messages(&self, after: &str, end: &str) -> Result<Vec<Message>>;

    /// What a file held in a commit, and in each since that changed it, whatever its item's id was then.
    fn held_since(&self, commit: &str, name: &str) -> Result<Vec<Vec<u8>>>;

    /// Whether a name is a branch's, or HEAD: where work goes on, and not a point in the past.
    fn is_branch(&self, name: &str) -> bool;

    /// Where two points parted, if they did: the last that both come from. None if neither comes from the
    /// other's past.
    fn merge_base(&self, a: &str, b: &str) -> Result<Option<String>>;

    /// The last point before a time; None if that's before the first.
    fn last_before(&self, time: Timestamp) -> Result<Option<String>>;

    /// The point where what leads to another begins.
    fn first(&self, before: &str) -> Result<Option<String>>;

    /// The names of all the tags.
    fn tags(&self) -> Result<Vec<String>>;

    /// The latest release, or the one before another, of those whose names match.
    fn release(&self, matching: Option<&str>, before: Option<&str>) -> Result<Option<String>>;

    /// The plan's Markdown files at a point, by place, each with a name for what it held: the same name,
    /// the same content.
    fn files_at(&self, point: &str) -> Result<BTreeMap<String, String>>;

    /// What the plan's files held at a point, for each that differs from what's there now, by place: None if it
    /// wasn't there. So the plan as it was is the one there is, supposing these.
    fn plan_at(&self, point: &str) -> Result<Overlay>;

    /// What one of the plan's files, by place, held at a point; None if it wasn't there.
    fn held_at(&self, point: &str, place: &str) -> Result<Option<Vec<u8>>>;

    /// The main line of work, as others have it where that's known.
    fn main_line(&self, known: Known<'_>) -> Option<MainLine>;

    /// Which of these files, by place, others may have by now.
    fn published<'f>(&self, places: &[&'f str]) -> HashSet<&'f str>;

    /// References that merges of late put under another item, each with the merge.
    fn strays(&self, known: Known<'_>) -> Vec<Strayed>;

    /// Whether it goes back only so far, as a clone can be told to.
    fn is_cut_short(&self) -> bool;

    /// How many of the plan's files a sparse checkout leaves out.
    fn left_out(&self) -> usize;

    /// Of these paths from the top of the repository, those that a sparse checkout leaves out.
    fn not_checked_out(&self, paths: &[&str]) -> Vec<String>;

    /// Why the plan's new files won't be in history for anyone, if something that everyone has leaves them out.
    fn leaves_out(&self) -> Option<String>;

    /// The highest number in an id that's in use anywhere else that's known of, such as on another branch, or
    /// 0. One that's far beyond `here`, the highest in the plan, is nobody's next.
    fn highest(&self, ids: &Ids, here: u64) -> u64;

    /// The changes to each of these files, by place, newest first, back through any names they had before. Merges aren't
    /// among them.
    fn changes_to(&self, places: &[&str]) -> Result<Vec<Vec<FileChange>>>;

    /// What files held, by those names.
    fn contents(&self, names: &[&str]) -> Result<Vec<Option<Vec<u8>>>>;

    /// All that was done from one point, or the very start, to another, newest first. `names`: the files
    /// there, whose ids these are told by.
    fn between(&self, start: Option<&str>, end: &str, names: &Names, known: Known<'_>) -> Result<Vec<Commit>>;
}

/// What one commit did to a file, with names for what it held, as `contents` takes them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub at: Timestamp,
    /// None if it wasn't there.
    pub was: Option<String>,
    pub now: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub email: Option<String>,
}

/// Something that was done, and says it's about an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mention {
    pub sha: String,
    pub short: String,
    /// YYYY-MM-DD, the author date.
    pub date: String,
    pub subject: String,
    /// "Fixes", "Starts" and so on; None for a mention in prose.
    pub trailer: Option<String>,
    /// The commits it says the item was seen to hold in, with `Verified: T00012 abc1234`.
    pub as_of: Vec<AsOf>,
    /// Whether another says so of this one.
    pub verified: bool,
}

/// A commit that another says an item was verified as of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AsOf {
    /// As it's written.
    pub commit: String,
    /// In full; None if it's not in the history here, as after a rebase.
    pub sha: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Commit {
    pub sha: String,
    pub short: String,
    pub date: String,
    pub author: String,
    pub email: String,
    /// The author's handle, if people.yml knows their email.
    pub who: Option<Handle>,
    pub subject: String,
    pub body: String,
    /// Items the message names.
    pub ids: BTreeSet<ItemId>,
    /// Items whose files it changes; moves don't count.
    pub files: BTreeSet<ItemId>,
}

/// How it's known that a branch is for an item, the plainest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    Name,
    Link,
    Trailer,
    /// Its own commits set the item's status.
    Status,
}

impl fmt::Display for How {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            How::Name => "name",
            How::Link => "link",
            How::Trailer => "trailer",
            How::Status => "status",
        })
    }
}

#[derive(Debug, Clone)]
pub struct Branch {
    /// As people write it: ana/T0A3F1-x, or origin/ana/T0A3F1-x for a branch only on a remote.
    pub name: String,
    /// The tip's commit time.
    pub when: Timestamp,
    /// Its commits that aren't on main.
    pub ahead: usize,
    /// Those of them that a commit's trailer only mentions, as `Refs:` does: work for something else, maybe.
    pub mentioned: BTreeSet<ItemId>,
    /// Only on a remote: no local branch tracks it.
    pub remote: bool,
    pub items: BTreeMap<ItemId, How>,
    /// The status there of each item that its own commits changed the status of, also where they changed it back.
    /// One that can't be told, as where history is cut off, isn't among them.
    pub set: BTreeMap<ItemId, Status>,
    /// Of those that it leaves handed off, to whom.
    pub handed: BTreeMap<ItemId, Vec<Handle>>,
    /// Who has each item there, of those whose status it set.
    pub who: BTreeMap<ItemId, Vec<Handle>>,
    /// The items that its own commits made, by their files.
    pub made: BTreeMap<String, Made>,
    /// Those of its items that only someone says it's for who may be anyone: see `trust`.
    pub doubted: BTreeSet<ItemId>,
    /// Those that main has set back to do since its last commit: it's done with them, as one that was squashed is.
    pub set_back: BTreeSet<ItemId>,
    pub current: bool,
    /// Merged, as far as git can tell: it had commits of its own and main has them all now, or the
    /// branch it tracked was deleted, as a host does when a pull request merges, squashed or not. A new
    /// branch, with no commits of its own yet, isn't merged, though main has all it has.
    pub merged: bool,
}

impl Branch {
    /// The day of its last commit, in the zone to show times in.
    pub fn day(&self, zone: &TimeZone) -> String {
        self.when.to_zoned_datetime(zone.clone()).date().to_string()
    }

    /// Whether it has work that main doesn't.
    pub fn is_under_way(&self) -> bool {
        !self.merged && self.ahead > 0
    }

    /// The items it has begun: what it says of each itself, by its status there, or else those it's for by name, link,
    /// or trailer. Only by the word of someone the project trusts.
    pub fn begun(&self) -> impl Iterator<Item = &ItemId> {
        self.said_begun().filter(|id| !self.doubted.contains(*id))
    }

    /// Those that it may have begun, by the word of anyone else.
    pub fn maybe_begun(&self) -> impl Iterator<Item = &ItemId> {
        self.said_begun().filter(|id| self.doubted.contains(*id))
    }

    fn said_begun(&self) -> impl Iterator<Item = &ItemId> {
        let is_begun = |id: &ItemId| match self.set.get(id) {
            Some(status) => status.is_begun(),
            None => !self.mentioned.contains(id),
        };
        self.items
            .keys()
            .filter(move |id| self.is_under_way() && is_begun(id) && !self.set_back.contains(*id))
    }

    /// What's to be known of its word on an item, if it holds up nothing: it may be anyone's.
    pub fn doubt(&self, id: &ItemId) -> Option<&'static str> {
        self.maybe_begun()
            .any(|i| i == id)
            .then_some("not known to be the project's or yours")
    }

    /// How it stands, in a few words: `3 ahead, 2026-12-17`, or `merged, ...`.
    pub fn state(&self, zone: &TimeZone) -> String {
        let state = match (self.merged, self.ahead) {
            (true, _) => "merged".to_owned(),
            (false, 0) => "nothing of its own yet".to_owned(),
            (false, n) => format!("{n} ahead"),
        };
        format!(
            "{state}{}, {}",
            if self.remote { ", only on the remote" } else { "" },
            self.day(zone)
        )
    }
}

/// The repository's recent branches, and the items each is for: the current one first, then the
/// latest.
#[derive(Debug)]
pub struct Branches {
    pub main: String,
    /// What a remote's main has that isn't here, if anything.
    pub ahead: Option<Ahead>,
    pub all: Vec<Branch>,
    /// What's wrong with the links someone made, if they can't be read.
    pub links_problem: Option<String>,
    /// How many recent ones there are that haven't been read yet: a run reads only so many, the newest first.
    pub unread: usize,
    /// How many weren't read, as nothing was committed to them for long.
    pub older: usize,
}

impl Branches {
    pub fn for_item<'b>(&'b self, id: &'b str) -> impl Iterator<Item = &'b Branch> {
        self.all.iter().filter(move |b| b.items.contains_key(id))
    }

    pub fn current(&self) -> Option<&Branch> {
        self.all.iter().find(|b| b.current)
    }
}

/// What a remote's main has, as of the last fetch, that isn't in what's checked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ahead {
    /// `origin/main`
    pub name: String,
    pub commits: usize,
    /// How many items those changed.
    pub items: usize,
    /// The items whose status they changed: what it is there, and who has it.
    pub left: BTreeMap<ItemId, (Status, Vec<Handle>)>,
    /// The items they made, by their files.
    pub made: BTreeMap<String, Made>,
}

/// An item somewhere else, as it is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub title: String,
    pub kind: Kind,
    pub status: Status,
    pub owner: Option<Handle>,
    pub assignees: Vec<Handle>,
}

/// For a plan with no history.
#[derive(Debug, Clone, Copy, Default)]
pub struct Nothing;

/// What a history is told of the plan, to read its past by: never the plan itself, which holds the history.
#[derive(Debug, Clone, Copy)]
pub struct Known<'p> {
    pub ids: &'p Ids,
    /// The plan's files now.
    pub names: &'p Names,
    pub zone: &'p TimeZone,
    pub config: &'p Config,
}

/// Something that undid another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revert {
    pub by: String,
    pub undid: String,
}

/// A line like `Fixes: T00012` that a commit says of itself, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trailer {
    pub name: String,
    pub value: String,
}

/// What a commit says, as far as the plan goes.
#[derive(Debug, Clone)]
pub struct Message {
    pub sha: String,
    pub is_merge: bool,
    /// One on each line, as git reads them.
    pub trailers: String,
    /// The commits that it says it reverts, as it names them.
    pub reverts: Vec<String>,
    /// All of it.
    pub text: String,
}

/// The main line of work, as others have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainLine {
    pub name: String,
    /// Its last point.
    pub last: String,
}

/// A reference that a merge put under another item, with the merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Strayed {
    pub merge: String,
    pub stray: Stray,
}

fn none<T>() -> Result<T> {
    Err(HistoryError("this plan has no history".to_owned()))
}

impl History for Nothing {
    fn me(&self) -> Identity {
        Identity::default()
    }

    fn setting(&self, _name: &str) -> Option<String> {
        None
    }

    fn mark(&self, _env: &Env) -> Mark {
        Mark::of(())
    }

    fn state(&self) -> String {
        String::new()
    }

    fn mentions_of_each(&self, _known: Known<'_>, ids: &[ItemId], _limit: usize) -> Vec<Vec<Mention>> {
        vec![Vec::new(); ids.len()]
    }

    fn authored_by(&self, _emails: &[String], _days: u32, _limit: usize, _zone: &TimeZone) -> Vec<Mention> {
        Vec::new()
    }

    fn times_of(&self, _emails: &[String]) -> Vec<Timestamp> {
        Vec::new()
    }

    fn held_before(&self, _branch: &str, _last: &str, _time: Timestamp) -> Result<Option<String>> {
        none()
    }

    fn fetched(&self, _branch: &str) -> Option<Timestamp> {
        None
    }

    fn active_since(&self, _time: Timestamp, _known: Known<'_>) -> Option<HashSet<ItemId>> {
        None
    }

    fn named_since(&self, _time: Timestamp, _known: Known<'_>) -> HashMap<ItemId, Vec<Timestamp>> {
        HashMap::new()
    }

    fn files_with(&self, _ids: &Ids, asked: &[(&str, ItemId)]) -> Vec<Vec<String>> {
        vec![Vec::new(); asked.len()]
    }

    fn reverts(&self, _days: i64) -> Vec<Revert> {
        Vec::new()
    }

    fn trailers_of_each(&self, _commits: &[&str]) -> HashMap<String, Vec<Trailer>> {
        HashMap::new()
    }

    fn commits_called(&self, words: &[&str]) -> Vec<Option<String>> {
        vec![None; words.len()]
    }

    fn commit(&self, _sha: &str, _known: Known<'_>) -> Result<Option<Commit>> {
        none()
    }

    fn touched(&self, _sha: &str) -> Result<Vec<Touched>> {
        none()
    }

    fn verifying(&self, _ids: &Ids, _commits: &[&str]) -> Vec<(String, ItemId)> {
        Vec::new()
    }

    fn branches(&self, _known: Known<'_>) -> Result<Option<Branches>> {
        Ok(None)
    }

    fn resolve(&self, _name: &str) -> Result<Option<String>> {
        none()
    }

    fn messages(&self, _after: &str, _end: &str) -> Result<Vec<Message>> {
        none()
    }

    fn held_since(&self, _commit: &str, _name: &str) -> Result<Vec<Vec<u8>>> {
        none()
    }

    fn is_branch(&self, _name: &str) -> bool {
        false
    }

    fn last_before(&self, _time: Timestamp) -> Result<Option<String>> {
        none()
    }

    fn merge_base(&self, _a: &str, _b: &str) -> Result<Option<String>> {
        none()
    }

    fn first(&self, _before: &str) -> Result<Option<String>> {
        none()
    }

    fn tags(&self) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn release(&self, _matching: Option<&str>, _before: Option<&str>) -> Result<Option<String>> {
        none()
    }

    fn published<'f>(&self, _places: &[&'f str]) -> HashSet<&'f str> {
        HashSet::new()
    }

    fn held_at(&self, _point: &str, _place: &str) -> Result<Option<Vec<u8>>> {
        none()
    }

    fn plan_at(&self, _point: &str) -> Result<Overlay> {
        none()
    }

    fn main_line(&self, _known: Known<'_>) -> Option<MainLine> {
        None
    }

    fn strays(&self, _known: Known<'_>) -> Vec<Strayed> {
        Vec::new()
    }

    fn is_cut_short(&self) -> bool {
        false
    }

    fn left_out(&self) -> usize {
        0
    }

    fn not_checked_out(&self, _paths: &[&str]) -> Vec<String> {
        Vec::new()
    }

    fn leaves_out(&self) -> Option<String> {
        None
    }

    fn highest(&self, _ids: &Ids, _here: u64) -> u64 {
        0
    }

    fn files_at(&self, _point: &str) -> Result<BTreeMap<String, String>> {
        none()
    }

    fn changes_to(&self, _places: &[&str]) -> Result<Vec<Vec<FileChange>>> {
        none()
    }

    fn contents(&self, _names: &[&str]) -> Result<Vec<Option<Vec<u8>>>> {
        none()
    }

    fn between(&self, _start: Option<&str>, _end: &str, _names: &Names, _known: Known<'_>) -> Result<Vec<Commit>> {
        none()
    }
}
