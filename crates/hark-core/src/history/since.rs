//! What changed in the plan between two points in history, and the commits that did it.
//!
//! For standups, PR descriptions and release notes. Both ends are read from git, not the working tree,
//! so the answer is about what was committed. An item is reported if its status, estimate or title
//! changed, if it was added or removed, or if a commit in the range mentions it or changes its file.
//! Moving into or out of the archive isn't a change.
//!
//! Where to start:
//!
//! ```text
//! v0.3.0, main, a1b2c3d   any git revision
//! 2026-01-31              as that day began, here
//! 1w, 14d, 36h            that long ago, in calendar time
//! 0.3                     that version, for its tag: the first, v0.3.0, to start from, and the last, such as v0.3.2, to end at
//! 0.3.1                   only that one
//! last-release            the newest tag reachable from HEAD
//! previous-release        the tag before that; with --until last-release, the latest release
//! ```

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use jiff::{SignedDuration, Timestamp, civil::Date, tz::TimeZone};
use serde::{Serialize, Serializer, ser::SerializeMap};
use thiserror::Error;

use crate::{
    config::OtherFormat,
    format::characters::one_run,
    format::front::Field,
    format::ids::{Ids, id_in_path},
    format::item::ItemId,
    format::parse,
    format::wait::Wait,
    format::yaml::{self, Map, Value},
    history::followed::Names,
    history::gitlog,
    history::{Commit, History, HistoryError},
    people,
    plan::Plan,
    text,
};

pub(crate) const PRESETS: [&str; 2] = ["last-release", "previous-release"];

/// A range that can't be worked out. The message is for the user.
#[derive(Debug, Error)]
pub enum SinceError {
    #[error(transparent)]
    History(#[from] HistoryError),
    #[error("no release tag{} before {before}", .tags.as_ref().map(|t| format!(" matching {t}")).unwrap_or_default())]
    NoRelease { tags: Option<String>, before: String },
    #[error("{0}: not a commit, tag, or branch, a date like 2026-01-31, a time like 2w, 14d, or 36h, or one of {presets}", presets = PRESETS.join(", "))]
    NotAStart(String),
    #[error("nothing is committed here yet")]
    NothingYet,
    #[error("{0}: no such commit")]
    NoCommit(String),
    #[error("at {at}, {other}")]
    Format { at: String, other: OtherFormat },
}

/// An error if the plan is in a format this version doesn't know at a point, which was given as `at`.
fn check_format(history: &dyn History, at: &str, point: &str) -> Result<()> {
    let held = |name: &str| history.held_at(point, name).ok().flatten();
    match OtherFormat::told_by(held).filter(OtherFormat::is_named) {
        Some(other) => Err(SinceError::Format {
            at: at.to_owned(),
            other,
        }),
        None => Ok(()),
    }
}

type Result<T> = std::result::Result<T, SinceError>;

/// What happened to an item, in the order reports list them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Happened {
    Finished,
    Dropped,
    Started,
    HandedOff,
    Reopened,
    Added,
    ReEstimated,
    #[serde(rename = "due-changed")]
    Redated,
    Retitled,
    Removed,
    /// Only in what `every_change` tells: something else about it changed.
    Edited,
    #[serde(rename = "worked on")]
    WorkedOn,
}

impl Happened {
    const ALL: [Happened; 12] = [
        Happened::Finished,
        Happened::Dropped,
        Happened::Started,
        Happened::HandedOff,
        Happened::Reopened,
        Happened::Added,
        Happened::ReEstimated,
        Happened::Redated,
        Happened::Retitled,
        Happened::Removed,
        Happened::Edited,
        Happened::WorkedOn,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Happened::Finished => "finished",
            Happened::Dropped => "dropped",
            Happened::Started => "started",
            Happened::HandedOff => "handed off",
            Happened::Reopened => "reopened",
            Happened::Added => "added",
            Happened::ReEstimated => "re-estimated",
            Happened::Redated => "due changed",
            Happened::Retitled => "retitled",
            Happened::Removed => "removed",
            Happened::Edited => "edited",
            Happened::WorkedOn => "worked on",
        }
    }
}

/// One item that changed. Its fields are as its file had them, whatever they say.
#[derive(Debug, Clone, Serialize)]
pub struct Changed {
    pub id: ItemId,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub change: Happened,
    /// Such as "todo → done", or "3d → 5d".
    pub detail: String,
    pub parent: Option<String>,
    /// The top-level item it sits under, such as its milestone.
    pub top: Option<ItemId>,
    pub top_title: Option<String>,
    /// The nearest milestone above it.
    pub milestone: Option<ItemId>,
    pub milestone_title: Option<String>,
    pub labels: Vec<String>,
    /// Who answers for it.
    pub owner: Option<String>,
    pub assignees: Vec<String>,
    /// Who did it: the handles of its commits' authors, then its assignees.
    pub credits: Vec<String>,
    /// The body's first paragraph: what and why.
    pub summary: String,
    /// Shas, newest first.
    pub commits: Vec<String>,
    /// Each field that changed, in the order the file has them.
    pub fields: Vec<FieldChange>,
    /// The parts of its text that changed: `## Notes`, say, or "" for what's before any heading.
    pub sections: Vec<String>,
}

/// What a field said, and says; "" for nothing. For a list, what's in one and not the other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldChange {
    pub field: String,
    pub was: String,
    pub now: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

impl FieldChange {
    /// As a person reads it: `labels +ink -paper`, `status todo → done`.
    pub fn words(&self) -> String {
        if !self.added.is_empty() || !self.removed.is_empty() {
            let plus = self.added.iter().map(|a| format!("+{a}"));
            return format!(
                "{} {}",
                self.field,
                text::join(plus.chain(self.removed.iter().map(|r| format!("-{r}"))), " ")
            );
        }
        if self.was.is_empty() {
            return format!("{} {}", self.field, self.now);
        }
        let now = if self.now.is_empty() { "none" } else { &self.now };
        format!("{} {} → {now}", self.field, self.was)
    }
}

/// How each field of two versions differs, but the id.
fn field_changes(old: Option<&Old>, new: Option<&Old>) -> Vec<FieldChange> {
    let empty = Old::default();
    let (old, new) = (old.unwrap_or(&empty), new.unwrap_or(&empty));
    let keys = |o: &Old| {
        o.front
            .iter()
            .filter_map(|(k, _)| k.as_str().map(str::to_owned))
            .collect::<Vec<String>>()
    };
    let mut names = keys(new);
    names.extend(keys(old).into_iter().filter(|k| new.front.get(k).is_none()));
    let mut out = Vec::new();
    for field in names.iter().map(String::as_str).filter(|f| *f != "id") {
        let (was, now) = (old.said(field), new.said(field));
        if was == now {
            continue;
        }
        let is_list = |o: &Old| matches!(o.front.get(field), Some(Value::List(_)) | None | Some(Value::Null));
        let (added, removed) = if is_list(old) && is_list(new) {
            let (a, b) = (old.list(field), new.list(field));
            if a == b {
                continue; // only written otherwise
            }
            (
                b.iter().filter(|x| !a.contains(x)).cloned().collect(),
                a.iter().filter(|x| !b.contains(x)).cloned().collect(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        out.push(FieldChange {
            field: field.to_owned(),
            was,
            now,
            added,
            removed,
        });
    }
    out
}

/// A person or a team that changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EntryChanged {
    pub name: String,
    /// Added, removed, or edited.
    pub change: Happened,
    pub fields: Vec<FieldChange>,
}

/// A file of entries by name, or of settings, as a person wrote it. None if it can't be read, which is `check`'s to
/// tell.
fn mapping(text: &str) -> Option<Map> {
    yaml::load(text).ok()?.to_map()
}

/// How each entry of two versions of a file differs, in the order the file has them. A team that `was` another by name is
/// that one, renamed.
pub(crate) fn entry_changes(was: &str, now: &str) -> Vec<EntryChanged> {
    let read = |text: &str| -> Option<Vec<(String, Old)>> {
        let named = mapping(text)?;
        let each = named.iter().filter_map(|(name, entry)| {
            let (front, body) = (entry.to_map().unwrap_or_default(), String::new());
            Some((name.as_str()?.to_owned(), Old { front, body }))
        });
        Some(each.collect())
    };
    let Some((mut before, after)) = read(was).zip(read(now)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, entry) in &after {
        let is_new = |old: &String| !after.iter().any(|(n, _)| n == old);
        let at = before.iter().position(|(n, _)| n == name).or_else(|| {
            let names = entry.list("was");
            before.iter().position(|(n, _)| names.contains(n) && is_new(n))
        });
        let old = at.map(|at| before.remove(at));
        let mut fields = field_changes(old.as_ref().map(|(_, old)| old), Some(entry));
        let change = if old.is_some() {
            Happened::Edited
        } else {
            Happened::Added
        };
        if let Some((called, _)) = old.filter(|(called, _)| called != name) {
            fields.retain(|f| f.field != "was");
            let field = FieldChange {
                field: "name".to_owned(),
                was: called,
                now: name.clone(),
                added: Vec::new(),
                removed: Vec::new(),
            };
            fields.insert(0, field);
        }
        if change == Happened::Added || !fields.is_empty() {
            out.push(EntryChanged {
                name: name.clone(),
                change,
                fields,
            });
        }
    }
    out.extend(before.into_iter().map(|(name, _)| EntryChanged {
        name,
        change: Happened::Removed,
        fields: Vec::new(),
    }));
    out
}

/// How each setting of two versions of a file differs.
pub(crate) fn setting_changes(was: &str, now: &str) -> Vec<FieldChange> {
    let read = |text: &str| {
        mapping(text).map(|front| Old {
            front,
            body: String::new(),
        })
    };
    read(was)
        .zip(read(now))
        .map(|(was, now)| field_changes(Some(&was), Some(&now)))
        .unwrap_or_default()
}

/// The parts of two bodies that differ, by heading, leaving out what follows from the fields.
fn section_changes(old: Option<&Old>, new: Option<&Old>) -> Vec<String> {
    let parts = |o: Option<&Old>| -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = vec![(String::new(), String::new())];
        for line in o.map(|o| o.body.as_str()).unwrap_or_default().lines() {
            if line.starts_with("# ") || parse::is_requires_line(line) {
                continue;
            }
            match line.strip_prefix("## ") {
                Some(name) => out.push((name.trim().to_owned(), String::new())),
                None => {
                    if let Some((_, text)) = out.last_mut() {
                        text.push_str(line.trim_end());
                        text.push('\n');
                    }
                }
            }
        }
        out.iter_mut().for_each(|(_, text)| *text = text.trim().to_owned());
        out
    };
    let (a, b) = (parts(old), parts(new));
    let find = |all: &[(String, String)], name: &str| {
        all.iter()
            .find(|(n, _)| n == name)
            .map(|(_, t)| t.clone())
            .unwrap_or_default()
    };
    let mut names: Vec<&String> = b.iter().map(|(n, _)| n).collect();
    names.extend(a.iter().map(|(n, _)| n).filter(|n| !b.iter().any(|(m, _)| m == *n)));
    names
        .into_iter()
        .filter(|n| find(&a, n) != find(&b, n))
        .cloned()
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct ChangesSince {
    /// As given, or the tag of a version. None for everything up to the end.
    pub start: Option<String>,
    /// None: before the first commit, so everything is new.
    pub start_rev: Option<String>,
    /// Where the end parted from the start, when the start isn't on its way: what's compared with.
    pub parted_at: Option<String>,
    pub end: String,
    pub end_rev: String,
    pub changes: Vec<Changed>,
    /// Every commit in the range, newest first.
    #[serde(serialize_with = "by_sha")]
    pub commits: Vec<Commit>,
    /// Shas of commits that mention no item.
    pub other: Vec<String>,
}

fn by_sha<S: Serializer>(commits: &[Commit], to: S) -> std::result::Result<S::Ok, S::Error> {
    let mut map = to.serialize_map(Some(commits.len()))?;
    commits.iter().try_for_each(|c| map.serialize_entry(&c.sha, c))?;
    map.end()
}

// -- the range ------------------------------------------------------------------------------------

/// `36h`, `14d` or `2w`.
fn length_of_time(spec: &str) -> Option<SignedDuration> {
    let unit = match spec.chars().last()? {
        'h' => 1,
        'd' => 24,
        'w' => 24 * 7,
        _ => return None,
    };
    let number = text::slice_to(spec, spec.len() - 1);
    let number: i64 = number
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| number.parse().ok())??;
    number.checked_mul(unit).and_then(SignedDuration::try_from_hours)
}

/// When a start names itself, as a date or a time before now.
pub(super) fn time_named(spec: &str, zone: &TimeZone) -> Option<Timestamp> {
    if let Some(length) = length_of_time(spec) {
        return Some(Timestamp::now().saturating_sub(length).unwrap_or(Timestamp::MIN));
    }
    let day = spec.parse().ok().filter(|_| spec.len() == 10)?;
    Some(gitlog::start_of(day, zone))
}

/// The day that a start names itself, as a date or a time before now.
pub(super) fn day_named(spec: &str, zone: &TimeZone) -> Option<Date> {
    time_named(spec, zone).map(|time| gitlog::date_of(time, zone))
}

/// Which end of a range a point is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    Start,
    Stop,
}

/// The tag that a version means, of these. `0.6` is all of 0.6: from the first of its releases, `v0.6.0`, or up to the
/// last there is, such as `v0.6.2`. `0.6.1` is only itself. None if it isn't a version, or has no tag.
fn tag_of<'t>(version: &str, tags: &'t [String], releases: Option<&str>, end: End) -> Option<&'t str> {
    let number = |part: &str| {
        let is_number = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        is_number.then(|| part.parse::<u64>().ok()).flatten()
    };
    let numbers = |of: &str| of.split('.').map(number).collect::<Option<Vec<u64>>>();
    let asked = numbers(version.strip_prefix('v').unwrap_or(version))?;
    if !(2..=3).contains(&asked.len()) {
        return None;
    }
    let ours = releases.and_then(|t| t.split_once('*')).map(|(before, _)| before);
    ours.into_iter().chain(["v", ""]).find_map(|before| {
        let releases = tags.iter().filter_map(|tag| {
            let found = numbers(tag.strip_prefix(before)?)?;
            let is_it = (2..=3).contains(&found.len()) && found.get(..2) == asked.get(..2);
            // A tag without the last number is that of the first release, or one that's moved to each.
            let last = found.get(2).copied();
            let is_it = is_it && asked.get(2).is_none_or(|n| last.unwrap_or(0) == *n);
            is_it.then_some((last, tag.as_str()))
        });
        let found = match end {
            End::Start => releases.min_by_key(|(last, _)| (last.unwrap_or(0), last.is_none())),
            End::Stop => releases.max_by_key(|(last, _)| (last.unwrap_or(0), last.is_some())),
        };
        found.map(|(_, tag)| tag)
    })
}

/// The tag of a version, if that's what was given: anything that git knows by that name is what's meant.
fn version_tag(history: &dyn History, given: &str, releases: Option<&str>, end: End) -> Result<Option<String>> {
    if history.resolve(given)?.is_some() {
        return Ok(None);
    }
    let tags = history.tags()?;
    Ok(tag_of(given, &tags, releases, end).map(str::to_owned))
}

/// What to call a point that was given: the day, for a date or a time, and the tag, for a release or a version.
pub(crate) fn called(
    history: &dyn History,
    spec: &str,
    tags: Option<&str>,
    zone: &TimeZone,
    end: End,
) -> Result<String> {
    let last = || Ok::<_, SinceError>(history.release(tags, None)?);
    let release = match spec {
        "last-release" => last()?,
        "previous-release" => match last()? {
            Some(last) => history.release(tags, Some(&last))?,
            None => None,
        },
        _ if history.resolve(spec)?.is_some() => None,
        _ => match day_named(spec, zone) {
            Some(day) => Some(day.to_string()),
            None => version_tag(history, spec, tags, end)?,
        },
    };
    Ok(release.unwrap_or_else(|| spec.to_owned()))
}

/// A point for where a range starts or ends. None means before the first.
pub(crate) fn resolve(
    history: &dyn History,
    spec: &str,
    tags: Option<&str>,
    zone: &TimeZone,
    end: End,
) -> Result<Option<String>> {
    let none = |before: String| SinceError::NoRelease {
        tags: tags.map(str::to_owned),
        before,
    };
    let last = || history.release(tags, None)?.ok_or_else(|| none("HEAD".to_owned()));
    let named = |name: &str| {
        if let Some(point) = history.resolve(name)? {
            return Ok(point);
        }
        let version = version_tag(history, name, tags, end)?;
        let point = version
            .map(|tag| history.resolve(&format!("refs/tags/{tag}")))
            .transpose()?;
        point.flatten().ok_or_else(|| SinceError::NotAStart(name.to_owned()))
    };
    if spec == "last-release" {
        return named(&last()?).map(Some);
    }
    if spec == "previous-release" {
        let last = last()?;
        return named(
            &history
                .release(tags, Some(&last))?
                .ok_or_else(|| none(format!("{last}^")))?,
        )
        .map(Some);
    }
    // Before a repository's first commit, git has only an error of its own for each of these.
    let is_new = || matches!(history.resolve("HEAD"), Ok(None));
    let at = |time: Timestamp| {
        if is_new() {
            return Err(SinceError::NothingYet);
        }
        Ok(history.last_before(time)?)
    };
    if let Some(length) = length_of_time(spec) {
        return at(Timestamp::now().saturating_sub(length).unwrap_or(Timestamp::MIN));
    }
    match (named(spec), spec.parse::<Date>()) {
        (Ok(point), _) => Ok(Some(point)),
        (Err(_), Ok(day)) if spec.len() == 10 => at(gitlog::start_of(day, zone)),
        (Err(SinceError::NotAStart(_)), _) if is_new() => Err(SinceError::NothingYet),
        (Err(why), _) => Err(why),
    }
}

// -- reading the plan at each end -----------------------------------------------------------------

#[derive(Debug, Default)]
struct Old {
    front: Map,
    body: String,
}

impl Old {
    fn parse(data: &[u8]) -> Old {
        let (front, body) = parse::loosely(data);
        Old { front, body }
    }

    /// A field, as text; nothing if it has none.
    fn said(&self, field: &str) -> String {
        self.front
            .get(field)
            .filter(|v| **v != Value::Null)
            .map(|v| one_run(&v.to_string()).into_owned())
            .unwrap_or_default()
    }

    fn name(&self, field: &str) -> Option<&str> {
        self.front.get(field).and_then(Value::as_str)
    }

    fn list(&self, field: &str) -> Vec<String> {
        match self.front.get(field) {
            Some(Value::List(all)) => {
                let said = |v: &Value| match v {
                    Value::Map(_) if field == Field::Requires.name() => Wait::read(v).0.to_string(),
                    _ => one_run(&v.to_string()).into_owned(),
                };
                all.iter().map(said).collect()
            }
            _ => Vec::new(),
        }
    }

    fn estimate(&self) -> Option<String> {
        let total = self.front.get(Field::Estimate)?.as_map()?.get("total")?;
        total.as_str().filter(|t| !t.is_empty()).map(str::to_owned)
    }

    fn involves(&self, who: &str) -> bool {
        self.name("owner") == Some(who)
            || self
                .list("assignees")
                .iter()
                .chain(&self.list("watchers"))
                .any(|h| h == who)
            || people::mentions(&self.body).contains(who)
    }
}

/// The plan's items at a point. Listed all at once, and read as they're asked about: in a big plan,
/// few of them changed.
struct Snapshot<'h> {
    history: &'h dyn History,
    /// A name for what each item's file holds.
    held: BTreeMap<ItemId, String>,
    read: HashMap<ItemId, Old>,
}

impl<'h> Snapshot<'h> {
    /// Each item by the id it has among `names`, where an item without one keeps its own.
    fn of(history: &'h dyn History, files: BTreeMap<String, String>, ids: &Ids, names: &Names) -> Self {
        let item = |(path, held): (String, String)| {
            let id = ids.parse(id_in_path(&path)?)?;
            let now = names.id_of(path.rsplit('/').next()?);
            Some((now.unwrap_or(id), held))
        };
        Snapshot {
            history,
            held: files.into_iter().filter_map(item).collect(),
            read: HashMap::new(),
        }
    }

    /// Read these, and everything above them, with a git call a level.
    fn load(&mut self, wanted: &[ItemId]) -> Result<()> {
        let mut level: BTreeSet<ItemId> = wanted.iter().cloned().collect();
        loop {
            level.retain(|i| self.held.contains_key(i) && !self.read.contains_key(i));
            if level.is_empty() {
                return Ok(());
            }
            let names: Vec<&str> = level
                .iter()
                .filter_map(|i| self.held.get(i))
                .map(String::as_str)
                .collect();
            let read = self.history.contents(&names)?;
            let mut above = BTreeSet::new();
            for (id, data) in level.into_iter().zip(read) {
                let item = Old::parse(&data.unwrap_or_default());
                above.extend(item.name("parent").map(ItemId::from));
                self.read.insert(id, item);
            }
            level = above;
        }
    }

    /// What's above an item, nearest first.
    fn above(&self, id: &ItemId) -> Vec<(&ItemId, &Old)> {
        let mut out: Vec<(&ItemId, &Old)> = Vec::new();
        let mut at = self.read.get(id);
        while let Some((above, item)) = at
            .and_then(|i| i.name("parent"))
            .and_then(|p| self.read.get_key_value(p))
        {
            if above == id || out.iter().any(|(seen, _)| *seen == above) {
                break;
            }
            out.push((above, item));
            at = Some(item);
        }
        out
    }
}

/// The first paragraph of prose after the heading: what the item is, and why.
fn summary(body: &str) -> String {
    let mut paragraph: Vec<&str> = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            if !paragraph.is_empty() {
                break;
            }
        } else if !paragraph.is_empty() || !line.starts_with("- ") && !line.starts_with("* ") {
            paragraph.push(line);
        }
    }
    paragraph.join(" ")
}

// -- the report -----------------------------------------------------------------------------------

/// What changed from `start` to `end`. With `who`, only the items that involve that person (owner,
/// assignee, watcher or mentioned, as of `end`) and the decisions that nobody had and they settled, and of the commits that touch no item, only theirs.
pub fn since(
    plan: &Plan,
    start: Option<&str>,
    end: &str,
    tags: Option<&str>,
    who: Option<&str>,
) -> Result<ChangesSince> {
    report(plan, start, end, tags, who, false)
}

/// Every item that changed from one point to another, whatever changed about it.
pub(crate) fn every_change(plan: &Plan, start: &str, end: &str) -> Result<ChangesSince> {
    report(plan, Some(start), end, None, None, true)
}

fn report(
    plan: &Plan,
    start: Option<&str>,
    end: &str,
    tags: Option<&str>,
    who: Option<&str>,
    every: bool,
) -> Result<ChangesSince> {
    let history = &*plan.history;
    let start_rev = match start {
        Some(start) => resolve(history, start, tags, &plan.zone, End::Start)?,
        None => None,
    };
    let end_rev =
        resolve(history, end, tags, &plan.zone, End::Stop)?.ok_or_else(|| SinceError::NoCommit(end.to_owned()))?;
    // From another branch, what that branch did since they parted isn't what happened here.
    let parted_at = match &start_rev {
        Some(start) => history.merge_base(start, &end_rev)?.filter(|base| base != start),
        None => None,
    };
    let from = parted_at.as_ref().or(start_rev.as_ref());
    let at_start = from.map_or(Ok(BTreeMap::new()), |point| history.files_at(point))?;
    let at_end = history.files_at(&end_rev)?;
    from.map_or(Ok(()), |point| check_format(history, start.unwrap_or(point), point))?;
    check_format(history, end, &end_rev)?;
    // An item that got another id meanwhile is the same item.
    let names = Names::new(
        &plan.ids,
        at_end
            .keys()
            .filter(|p| id_in_path(p).is_some())
            .filter_map(|p| p.rsplit('/').next()),
    );
    let lowered = lowered(&plan.ids, &at_start, &at_end);
    let mut before = Snapshot::of(history, at_start, &plan.ids, &names);
    before.held = std::mem::take(&mut before.held)
        .into_iter()
        .map(|(id, held)| (lowered.get(&id).cloned().unwrap_or(id), held))
        .collect();
    let mut after = Snapshot::of(history, at_end, &plan.ids, &names);
    // What the start has as the end does is no change, however each came by it, as a fix that's on both.
    let as_at_start: HashSet<ItemId> = match (&parted_at, &start_rev) {
        (Some(_), Some(start)) => {
            let there = Snapshot::of(history, history.files_at(start)?, &plan.ids, &names);
            after
                .held
                .iter()
                .filter(|(id, held)| there.held.get(*id) == Some(*held))
                .map(|(id, _)| id.clone())
                .collect()
        }
        _ => HashSet::new(),
    };

    let emails = plan.people.as_ref().map(people::People::by_email).unwrap_or_default();
    let mut commits = history.between(from.map(String::as_str), &end_rev, &names, plan.known())?;
    commits
        .iter_mut()
        .for_each(|c| c.who = emails.get(&c.email.to_lowercase()).cloned());
    // What was said of one by the id that it had is said of it still, unless another has that now.
    for (was, now) in lowered.iter().filter(|(was, _)| !after.held.contains_key(*was)) {
        for ids in commits.iter_mut().flat_map(|c| [&mut c.ids, &mut c.files]) {
            if ids.remove(was) {
                ids.insert(now.clone());
            }
        }
    }
    let mentioned: HashSet<&ItemId> = commits.iter().flat_map(|c| &c.ids).collect();
    let mut touched: HashMap<&ItemId, Vec<&Commit>> = HashMap::new();
    for commit in &commits {
        commit
            .ids
            .union(&commit.files)
            .for_each(|i| touched.entry(i).or_default().push(commit));
    }

    // An item whose file is the same at both ends changed only if a commit names it.
    let all: BTreeSet<&ItemId> = before.held.keys().chain(after.held.keys()).collect();
    let maybe = all
        .into_iter()
        .filter(|i| mentioned.contains(i) || before.held.get(*i) != after.held.get(*i));
    let maybe: Vec<ItemId> = maybe.cloned().collect();
    before.load(&maybe)?;
    after.load(&maybe)?;
    let mut changes = Vec::new();
    for id in maybe {
        let (old, new) = (before.read.get(&id), after.read.get(&id));
        // A commit that only edits an item's file, such as rewriting a link when something is archived,
        // isn't work on it; a commit that names it is.
        let found = if as_at_start.contains(&id) {
            None
        } else {
            classify(old, new)
        };
        let (change, detail) = match found {
            Some(found) => found,
            None if mentioned.contains(&id) => (Happened::WorkedOn, String::new()),
            None if every && !as_at_start.contains(&id) => (Happened::Edited, String::new()),
            None => continue,
        };
        // A removed item sat in the plan as it was.
        let Some((item, there)) = new.map(|i| (i, &after)).or(old.map(|i| (i, &before))) else {
            continue;
        };
        let by = touched.get(&id).map(Vec::as_slice).unwrap_or_default();
        // A decision needn't be anyone's to be settled, and then it's told of by who did.
        let settled = |who: &str| {
            change == Happened::Finished
                && item.name("kind") == Some("decision")
                && item.name("owner").is_none()
                && item.list("assignees").is_empty()
                && by.iter().any(|c| c.who.as_deref() == Some(who))
        };
        if who.is_some_and(|who| !item.involves(who) && !settled(who)) {
            continue;
        }
        let assignees = item.list("assignees");
        let mut credits: Vec<String> = Vec::new();
        for handle in by
            .iter()
            .filter_map(|c| c.who.as_ref())
            .map(ToString::to_string)
            .chain(assignees.iter().cloned())
        {
            if !credits.contains(&handle) {
                credits.push(handle);
            }
        }
        let above = there.above(&id);
        let top = above.last();
        let milestone = above.iter().find(|(_, i)| i.name("kind") == Some("milestone"));
        let commits = by.iter().map(|c| c.sha.clone()).collect();
        let (fields, sections) = (field_changes(old, new), section_changes(old, new));
        if every && change == Happened::Edited && fields.is_empty() && sections.is_empty() {
            continue; // only what follows from others, as a link's words
        }
        changes.push(Changed {
            fields,
            sections,
            title: item.said("title"),
            kind: item.said("kind"),
            status: item.said("status"),
            change,
            detail,
            parent: item.name("parent").map(str::to_owned),
            top: top.map(|(i, _)| (*i).clone()),
            top_title: top.map(|(_, i)| i.said("title")),
            milestone: milestone.map(|(i, _)| (*i).clone()),
            milestone_title: milestone.map(|(_, i)| i.said("title")),
            labels: item.list("labels"),
            owner: item.name("owner").map(str::to_owned),
            assignees,
            credits,
            summary: summary(&item.body),
            commits,
            id,
        });
    }
    changes.sort_by(|a, b| (a.change, &a.id).cmp(&(b.change, &b.id)));
    // `TC358762` reads like an id, and a commit that says it isn't of any item for that.
    let is_item = |id: &&ItemId| {
        before.held.contains_key(*id) || after.held.contains_key(*id) || plan.archived().contains_key(*id)
    };
    let is_other = |c: &&Commit| !c.ids.union(&c.files).any(|id| is_item(&id));
    let other = commits
        .iter()
        .filter(|c| is_other(c) && who.is_none_or(|w| c.who.as_deref() == Some(w)));
    let other = other.map(|c| c.sha.clone()).collect();
    let said = |given: &str, end| -> Result<String> {
        Ok(version_tag(history, given, tags, end)?.unwrap_or_else(|| given.to_owned()))
    };
    Ok(ChangesSince {
        start: start.map(|s| said(s, End::Start)).transpose()?,
        start_rev,
        parted_at,
        end: said(end, End::Stop)?,
        end_rev,
        changes,
        commits,
        other,
    })
}

/// Items that someone gave a lower id than they had, each by that one: a merge only ever gives a higher one, which
/// `Names` follows. An item is known by how its file's name goes on, if just one file at each end goes on so, and
/// the item that has the lower id wasn't there already.
pub(super) fn lowered(
    ids: &Ids,
    start: &BTreeMap<String, String>,
    end: &BTreeMap<String, String>,
) -> HashMap<ItemId, ItemId> {
    let by_slug = |files: &BTreeMap<String, String>| {
        let mut out: HashMap<String, Vec<ItemId>> = HashMap::new();
        for path in files.keys().filter(|p| id_in_path(p).is_some()) {
            if let Some((id, slug)) = path.rsplit('/').next().and_then(|n| ids.split_name(n)) {
                out.entry(slug.to_owned()).or_default().push(id.into());
            }
        }
        out
    };
    let now = by_slug(end);
    let pairs =
        by_slug(start)
            .into_iter()
            .filter_map(|(slug, was)| match (was.as_slice(), now.get(&slug)?.as_slice()) {
                ([was], [now]) if ids.number(now) < ids.number(was) => Some((was.clone(), now.clone())),
                _ => None,
            });
    pairs.collect()
}

fn classify(old: Option<&Old>, new: Option<&Old>) -> Option<(Happened, String)> {
    let (old, new) = match (old, new) {
        (None, new) => {
            // What was made and finished in the time is work that got done, which is what people look for.
            let status = new.map(|n| n.said("status")).unwrap_or_default();
            let happened = match status.as_str() {
                "done" => Happened::Finished,
                "dropped" => Happened::Dropped,
                _ => Happened::Added,
            };
            return Some((
                happened,
                if happened == Happened::Added {
                    status
                } else {
                    format!("new → {status}")
                },
            ));
        }
        (_, None) => return Some((Happened::Removed, String::new())),
        (Some(old), Some(new)) => (old, new),
    };
    let (was, is) = (old.said("status"), new.said("status"));
    if was != is {
        let happened = match (was.as_str(), is.as_str()) {
            (_, "done") => Some(Happened::Finished),
            (_, "dropped") => Some(Happened::Dropped),
            ("done" | "dropped", _) => Some(Happened::Reopened),
            (_, "in-progress") => Some(Happened::Started),
            (_, "handed-off") => Some(Happened::HandedOff),
            _ => None,
        };
        if let Some(happened) = happened {
            return Some((happened, format!("{was} → {is}")));
        }
    }
    let (was, is) = (old.estimate(), new.estimate());
    if was != is {
        let said = |e: &Option<String>| e.clone().unwrap_or_else(|| "none".to_owned());
        return Some((Happened::ReEstimated, format!("{} → {}", said(&was), said(&is))));
    }
    let (was, is) = (old.said("due"), new.said("due"));
    if was != is {
        let said = |due: String| {
            if due.is_empty() { "none".to_owned() } else { due }
        };
        return Some((Happened::Redated, format!("{} → {}", said(was), said(is))));
    }
    let (was, is) = (old.said("title"), new.said("title"));
    (was != is).then(|| (Happened::Retitled, format!("{was} → {is}")))
}

// -- as text --------------------------------------------------------------------------------------

/// How much of a report to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Amount {
    /// The counts, and the milestones finished.
    Summary,
    /// This many lines after those.
    Lines(usize),
    All,
}

impl ChangesSince {
    /// The counts; then the milestones finished; then, unless it's a summary, every item under the
    /// milestone it's part of, and the commits about none.
    pub fn as_text(&self, amount: Amount) -> String {
        let rev = |r: Option<&str>| r.map_or("the beginning", |r| text::slice_to(r, 7)).to_owned();
        let parted = self
            .parted_at
            .as_deref()
            .map(|p| format!(", where {} left it at {}", self.end, rev(Some(p))))
            .unwrap_or_default();
        let from = match &self.start {
            Some(start) => format!("From {start} ({}{parted}) to", rev(self.start_rev.as_deref())),
            None => "Up to".to_owned(),
        };
        let mut lines = vec![format!(
            "{from} {} ({}): {}, {}",
            self.end,
            rev(Some(&self.end_rev)),
            text::count(self.commits.len(), "commit"),
            text::count(self.changes.len(), "item")
        )];
        let counts = Happened::ALL
            .iter()
            .map(|h| (self.changes.iter().filter(|c| c.change == *h).count(), h.words()));
        let counts: Vec<String> = counts
            .filter(|(n, _)| *n > 0)
            .map(|(n, words)| format!("{n} {words}"))
            .collect();
        if !counts.is_empty() {
            lines.push(format!("  {}", counts.join(", ")));
        }
        let (milestones, rest): (Vec<&Changed>, Vec<&Changed>) = self
            .changes
            .iter()
            .partition(|c| c.kind == "milestone" && c.change == Happened::Finished);
        if !milestones.is_empty() {
            lines.push(format!("\nMilestones finished ({})", milestones.len()));
            lines.extend(milestones.iter().map(|c| c.line()));
        }
        if amount == Amount::Summary {
            return lines.join("\n");
        }
        let mut body = self.by_milestone(&rest);
        if !self.other.is_empty() {
            body.push(Entry::Heading(format!("Other commits ({})", self.other.len())));
            let other: HashSet<&String> = self.other.iter().collect();
            body.extend(self.commits.iter().filter(|c| other.contains(&c.sha)).map(|c| {
                let who = c.who.as_ref().map(|w| format!("  @{w}")).unwrap_or_default();
                Entry::Line(format!("  {}  {}{who}", c.short, c.subject))
            }));
        }
        if let Amount::Lines(cap) = amount
            && body.len() > cap
        {
            let hidden = body.iter().skip(cap).filter(|e| matches!(e, Entry::Line(_))).count();
            body.truncate(cap);
            if matches!(body.last(), Some(Entry::Heading(_))) {
                body.pop(); // nothing under it
            }
            let name = crate::NAME;
            body.push(Entry::Heading(format!(
                "and {hidden} more: {name} since --all, -n N for more, or --summary for less"
            )));
        }
        lines.extend(body.into_iter().map(|entry| match entry {
            Entry::Heading(text) => format!("\n{text}"),
            Entry::Line(text) => text,
        }));
        lines.join("\n")
    }

    /// Each item under its milestone, or under itself if it is one. What's under none comes last.
    fn by_milestone(&self, changes: &[&Changed]) -> Vec<Entry> {
        let mut titles: HashMap<&ItemId, &str> = HashMap::new();
        for change in &self.changes {
            titles.extend(change.milestone.as_ref().zip(change.milestone_title.as_deref()));
        }
        titles.extend(self.changes.iter().map(|c| (&c.id, c.title.as_str())));
        let mut groups: BTreeMap<(bool, Option<&ItemId>), Vec<&Changed>> = BTreeMap::new();
        for change in changes {
            let group = if change.kind == "milestone" {
                Some(&change.id)
            } else {
                change.milestone.as_ref()
            };
            groups.entry((group.is_none(), group)).or_default().push(change);
        }
        let mut out = Vec::new();
        for ((_, group), changes) in groups {
            let heading = group.map_or("Under no milestone".to_owned(), |m| {
                format!("{m} {}", titles.get(m).copied().unwrap_or_default())
            });
            out.push(Entry::Heading(format!("{heading} ({})", changes.len())));
            out.extend(changes.iter().map(|c| Entry::Line(c.line())));
        }
        out
    }
}

enum Entry {
    Heading(String),
    Line(String),
}

impl Changed {
    fn line(&self) -> String {
        let mut out = format!("  {:<12}  {}  {}", self.change.words(), self.id, self.title);
        if !self.detail.is_empty() && !matches!(self.change, Happened::Finished | Happened::Added | Happened::WorkedOn)
        {
            out += &format!("  {}", self.detail);
        }
        if !self.credits.is_empty() {
            out += &format!(
                "  by {}",
                text::join(self.credits.iter().map(|h| format!("@{h}")), ", ")
            );
        }
        out + &format!("  [{}]", text::count(self.commits.len(), "commit"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_from_its_first_release_to_its_last() {
        let tags = [
            "v0.3.0",
            "v0.3.2",
            "v0.3.10",
            "v0.3.11-rc1",
            "v0.4",
            "v0.5.1",
            "v0.5",
            "0.6",
            "cli-0.6.1",
            "v1.30.0",
        ];
        let tags = tags.map(str::to_owned);
        let both = |version: &str| {
            (
                tag_of(version, &tags, None, End::Start),
                tag_of(version, &tags, None, End::Stop),
            )
        };
        assert_eq!(both("0.3"), (Some("v0.3.0"), Some("v0.3.10")));
        assert_eq!(both("v0.3"), both("0.3"));
        assert_eq!(both("0.3.2"), (Some("v0.3.2"), Some("v0.3.2")));
        assert_eq!(both("0.4.0"), (Some("v0.4"), Some("v0.4")));
        assert_eq!(both("0.5"), (Some("v0.5"), Some("v0.5.1")));
        assert_eq!(both("0.6"), (Some("0.6"), Some("0.6")));
        assert_eq!(tag_of("0.6", &tags, Some("cli-*"), End::Stop), Some("cli-0.6.1"));
        for other in ["0.7", "0.3.1", "0.3.11", "3", "0.3.0.0", "0.x", ""] {
            assert_eq!(both(other), (None, None), "{other}");
        }
    }

    #[test]
    fn lengths_of_time() {
        assert_eq!(length_of_time("2w"), Some(SignedDuration::from_hours(336)));
        assert_eq!(length_of_time("36h"), Some(SignedDuration::from_hours(36)));
        for not in [
            "w",
            "2",
            "-2d",
            "2m",
            "",
            "é",
            "99999999999999999999d",
            "9223372036854775807w",
        ] {
            assert_eq!(length_of_time(not), None, "{not}");
        }
    }

    #[test]
    fn a_summary_is_the_first_paragraph_of_prose() {
        assert_eq!(summary("# T\n\n- Requires: x\n\nWhat it\nis.\n\nMore"), "What it is.");
        assert_eq!(summary("# T\n\n## Scope\n- a\n"), "");
    }
}
