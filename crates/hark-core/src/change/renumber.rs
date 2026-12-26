//! Giving an item a new id, and every reference to it with it.
//!
//! Two branches can each create the next id, so after a merge or rebase two files can share one. One
//! of them moves. Rewriting the references is easy when the old id meant only that item; when several
//! items had it, each reference must be attributed to one of them:
//!
//! - A link names the file, `T00056-io-trait.md`, so it is never ambiguous.
//! - An item's own id, anywhere in its own file, is itself.
//! - Other references, in `requires`, `parent` or prose, are attributed with the `Sides`: the plans that
//!   came together. A reference means whichever item had that id on the side that wrote it, and where that
//!   item was given another id since, as by an earlier merge, the reference follows it.
//! - One that could still mean several is left as it is, and told.
//!
//! Everything here works on the plan's files as data, so the same code renumbers the working tree, the
//! index, or every commit of a rebase.

use crate::format::place::name_of;
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt,
    ops::Range,
    sync::Mutex,
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    NAME,
    change::Change,
    change::bulk::{self, BulkError},
    change::edit::{FieldValue, Text, comment_of, end_of, field_of, is_comment},
    format::front::{self, Field},
    format::ids::{Ids, link_targets, split_any_name},
    format::item::ItemId,
    format::parse,
    format::place::{ARCHIVE, Area, Place, TASKS},
    format::yaml::{self, Map, Value},
    plan::{Overlay, Plan},
    storage::digest,
    text,
};

#[derive(Debug, Error)]
pub enum RenumberError {
    #[error("{0}: the range runs backwards")]
    Backwards(String),
    #[error("{} files have {id}; name the one to move: {}", .names.len(), .names.join(", "))]
    Several { id: String, names: Vec<String> },
    #[error("no item {0}")]
    NoItem(String),
    #[error("no items in that range")]
    Empty,
    #[error("archived items keep their ids; to renumber one, first: {NAME} unarchive {}", .0.join(" "))]
    Archived(Vec<String>),
    #[error("{0}: not an id")]
    NotAnId(String),
    #[error("{} {} not free", text::join(.0, ", "), if .0.len() == 1 { "is" } else { "are" })]
    Taken(Vec<ItemId>),
    #[error(transparent)]
    Bulk(#[from] BulkError),
}

/// A task file, by its place in the plan, and the id in its name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Filed {
    pub place: Place,
    pub id: String,
    slug: String,
}

impl Filed {
    /// An item's file in tasks/ or archive/: archived items keep their ids, so they can collide too, but they
    /// never move by hand.
    pub fn parse(place: &str) -> Option<Filed> {
        let place = Place::from(place);
        let (_, id, slug) = split_any_name(place.name()).filter(|_| place.area() != Area::Other)?;
        Some(Filed {
            id: id.to_owned(),
            slug: slug.to_owned(),
            place,
        })
    }

    pub fn name(&self) -> &str {
        self.place.name()
    }

    pub(crate) fn is_archived(&self) -> bool {
        self.place.area() == Area::Archive
    }
}

/// A file that gets a new id. It stays in tasks/ or the archive, whichever it's in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub file: Filed,
    pub new_id: ItemId,
    pub new_place: Place,
}

impl Move {
    pub fn new(file: Filed, new_id: ItemId, ids: &Ids) -> Move {
        let top = if file.is_archived() { ARCHIVE } else { TASKS };
        let new_place = Place::from(format!(
            "{top}/{}",
            ids.place(&new_id, &ids.filename(&new_id, &file.slug))
        ));
        Move {
            file,
            new_id,
            new_place,
        }
    }
}

impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} → {} ({})", self.file.id, self.new_id, name_of(&self.new_place))
    }
}

/// Each id, and the task files that have it, live or archived.
pub(crate) fn task_ids(places: impl IntoIterator<Item = impl AsRef<str>>) -> BTreeMap<String, Vec<Filed>> {
    let mut out: BTreeMap<String, Vec<Filed>> = BTreeMap::new();
    for file in places.into_iter().filter_map(|p| Filed::parse(p.as_ref())) {
        out.entry(file.id.clone()).or_default().push(file);
    }
    out
}

/// The number after every id's in any of the plans: from there on, they're free.
pub(crate) fn first_free(ids: &Ids, places: impl IntoIterator<Item = impl AsRef<str>>) -> u64 {
    places
        .into_iter()
        .filter_map(|p| ids.number(&Filed::parse(p.as_ref())?.id))
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

/// The change that renumbers the plan on disk, and notes: references left alone as ambiguous, and links
/// from outside the plan.
pub(crate) fn on_disk(plan: &Plan, renumbering: &Renumbering<'_>) -> Result<(Change, Vec<String>), BulkError> {
    let before = plan.storage.documents()?;
    let (after, mut notes) = renumbering.made_in(&before)?;
    let moved: HashSet<&str> = renumbering.moving.keys().copied().collect();
    let outside = bulk::linked_from_outside(&plan.root, &moved);
    notes.extend(
        outside
            .into_iter()
            .map(|path| format!("{path}: links to a file that has a new name")),
    );
    Ok((Change::between(&before, &after, String::new()), notes))
}

// -- inside a file --------------------------------------------------------------------------------

/// The plans that came together, to tell what a reference meant to whoever wrote it.
#[derive(Default)]
pub(crate) struct Sides {
    each: Vec<Side>,
    /// What they all come from: a reference that's on several sides, and means another item on each, was
    /// written there.
    base: Option<Side>,
    /// Whose what none of them has is: in a rebase, where only what the commits are moved onto is a side,
    /// the branch as it was before. Last as it was at its end, after any earlier points where an id was another
    /// item's, as before it merged something that was renumbered.
    rest: Vec<Side>,
}

struct Side {
    files: Overlay,
    ids: BTreeMap<String, Vec<Filed>>,
}

impl Side {
    fn of(files: Overlay) -> Side {
        Side {
            ids: task_ids(files.keys()),
            files,
        }
    }
}

impl Sides {
    /// The parents of a merge, and where they parted.
    pub fn merged(each: impl IntoIterator<Item = Overlay>, base: Option<Overlay>) -> Sides {
        Sides {
            each: each.into_iter().map(Side::of).collect(),
            base: base.map(Side::of),
            rest: Vec::new(),
        }
    }

    /// What commits were put on, and the branch as it was before, at each point that matters.
    pub(crate) fn onto(files: Overlay, before: impl IntoIterator<Item = Overlay>) -> Sides {
        Sides {
            each: vec![Side::of(files)],
            base: None,
            rest: before.into_iter().map(Side::of).collect(),
        }
    }

    /// Every plan file that any of them has.
    pub fn places(&self) -> impl Iterator<Item = &Place> {
        self.each.iter().flat_map(|s| s.files.keys())
    }

    /// The first that has a file.
    pub fn with(&self, place: &str) -> Option<usize> {
        self.each.iter().position(|s| s.files.contains_key(place))
    }
}

/// A file as it was on one side.
struct Was {
    lines: HashSet<String>,
    front: Map,
}

impl Was {
    fn parse(file: &str) -> Was {
        let front = parse::split(file).map(|(front, _)| front).unwrap_or_default();
        Was {
            lines: file.split('\n').map(str::to_owned).collect(),
            front,
        }
    }

    fn requires(&self, id: &str) -> bool {
        self.front
            .get(Field::Requires)
            .is_some_and(|all| all.strings().contains(&id))
    }

    /// Whether this field, which names one item, names this one.
    fn names(&self, field: Field, id: &str) -> bool {
        self.front.get(field).and_then(Value::as_str) == Some(id)
    }
}

/// Which item a reference is to.
#[derive(Debug, Clone, PartialEq)]
enum Means {
    /// One that has this id now.
    Now(ItemId),
    /// One that keeps its id, or none that's known.
    Kept,
    Either,
}

/// What the ids on one side are here.
struct Known<'s> {
    side: &'s Side,
    /// Those that aren't simply kept.
    now: HashMap<&'s str, Means>,
    /// Where a file here was there, if that's another place.
    places: HashMap<&'s str, &'s str>,
}

impl<'s> Known<'s> {
    fn of(side: &'s Side, here: &'s Overlay, moving: &HashMap<&str, &Move>) -> Known<'s> {
        let filed: Vec<(&str, Filed)> = here
            .keys()
            .filter_map(|p| Some((p.as_str(), Filed::parse(p)?)))
            .collect();
        let by_name: HashMap<&str, &str> = filed.iter().map(|(place, _)| (name_of(place), *place)).collect();
        let there: HashSet<&str> = side.files.keys().map(|p| name_of(p)).collect();
        let mut new: HashMap<&str, Vec<(&str, &Filed)>> = HashMap::new();
        filed
            .iter()
            .filter(|(place, _)| !there.contains(name_of(place)))
            .for_each(|(p, f)| new.entry(&f.slug).or_default().push((p, f)));
        let ids: HashSet<&str> = moving.values().map(|m| m.file.id.as_str()).collect();
        let now_at = |place: &str| moving.get(place).map(|m| m.new_id.clone());
        let mut out = Known {
            side,
            now: HashMap::new(),
            places: HashMap::new(),
        };
        for (id, files) in &side.ids {
            let [file] = files.as_slice() else {
                if ids.contains(id.as_str()) || files.iter().any(|f| !by_name.contains_key(f.name())) {
                    out.now.insert(id, Means::Either);
                }
                continue;
            };
            if let Some(place) = by_name.get(file.name()) {
                out.places
                    .extend((*place != file.place.as_str()).then_some((*place, file.place.as_str())));
                out.now.extend(now_at(place).map(|new| (id.as_str(), Means::Now(new))));
                continue;
            }
            // It isn't here, unless it has another id by now.
            let mut given = new
                .get(file.slug.as_str())
                .into_iter()
                .flatten()
                .filter(|(place, _)| alike(&side.files, &file.place, here, place));
            if let (Some((place, filed)), None) = (given.next(), given.next()) {
                out.places.insert(place, &file.place);
                out.now.insert(
                    id,
                    Means::Now(now_at(place).unwrap_or_else(|| filed.id.as_str().into())),
                );
            }
        }
        out
    }

    fn means(&self, id: &str) -> Means {
        self.now.get(id).cloned().unwrap_or(Means::Kept)
    }

    /// What a file here held there.
    fn text(&self, place: &str) -> Option<String> {
        let place = self.places.get(place).copied().unwrap_or(place);
        Some(Text::read_any(self.side.files.get(place)?.as_deref()?)?.text)
    }

    fn was(&self, place: &str) -> Option<Was> {
        Some(Was::parse(&self.text(place)?))
    }
}

/// Whether two files are one item's: most of what the shorter says is in the other too. Two items can have
/// been given the same title.
fn alike(there: &Overlay, was: &str, here: &Overlay, now: &str) -> bool {
    let lines = |files: &Overlay, place: &str| -> HashSet<String> {
        let text = files
            .get(place)
            .and_then(|d| d.as_deref())
            .and_then(Text::read_any)
            .map(|t| t.text)
            .unwrap_or_default();
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (was, now) = (lines(there, was), lines(here, now));
    was.intersection(&now).count() * 2 >= was.len().min(now.len())
}

/// What's known of each side, of where they parted, and of the branch that was rebased.
type Told<'m> = (Vec<Known<'m>>, Option<Known<'m>>, Vec<Known<'m>>);

/// Files that are to have new ids, and all that speaks of them with them.
pub(crate) struct Renumbering<'m> {
    by_id: HashMap<&'m str, Vec<&'m Move>>,
    /// The id in a file's name and what it's to be, by that name: for a link, which names its file.
    by_name: HashMap<&'m str, (&'m str, ItemId)>,
    /// Files that are somewhere else here than on a side, for links written there: from where, to where.
    elsewhere: Vec<(&'m str, String)>,
    /// Those that move, by where they are.
    moving: HashMap<&'m str, &'m Move>,
    /// Ids that other files keep.
    staying: BTreeMap<String, Vec<Filed>>,
    /// None: there's nothing to tell who wrote what.
    sides: Option<Told<'m>>,
    /// Ids that some reference may have to change from.
    ids: HashSet<&'m str>,
}

impl<'m> Renumbering<'m> {
    /// `here`: the plan as it came out, with the files that move.
    ///
    /// With no `sides`, a reference to a moved id means the moved item, unless another file has that id too;
    /// then only links and the moved file itself change, and the rest is reported.
    pub fn new(here: &'m Overlay, moves: &'m [Move], sides: Option<&'m Sides>) -> Self {
        let moving: HashMap<&str, &Move> = moves.iter().map(|m| (m.file.place.as_str(), m)).collect();
        let staying = task_ids(here.keys().filter(|p| !moving.contains_key(p.as_str())));
        let mut by_id: HashMap<&str, Vec<&Move>> = HashMap::new();
        moves
            .iter()
            .for_each(|m| by_id.entry(m.file.id.as_str()).or_default().push(m));
        let known = |side: &'m Side| Known::of(side, here, &moving);
        let sides = sides.map(|s| {
            (
                s.each.iter().map(known).collect::<Vec<_>>(),
                s.base.as_ref().map(known),
                s.rest.iter().map(known).collect::<Vec<_>>(),
            )
        });
        let mut ids: HashSet<&str> = by_id.keys().copied().collect();
        for side in sides
            .iter()
            .flat_map(|(each, base, rest)| each.iter().chain(base).chain(rest))
        {
            ids.extend(
                side.now
                    .iter()
                    .filter(|(_, means)| **means != Means::Either)
                    .map(|(id, _)| *id),
            );
        }
        let mut by_name: HashMap<&str, (&str, ItemId)> = moves
            .iter()
            .map(|m| (m.file.name(), (m.file.id.as_str(), m.new_id.clone())))
            .collect();
        let mut elsewhere = Vec::new();
        for (now, was) in sides
            .iter()
            .flat_map(|(each, _, rest)| each.iter().chain(rest))
            .flat_map(|side| &side.places)
        {
            let to = moving
                .get(now)
                .map_or_else(|| (*now).to_owned(), |m| m.new_place.to_string());
            if let (Some((_, was_id, _)), Some((_, id, _))) =
                (split_any_name(name_of(was)), split_any_name(name_of(&to)))
                && was_id != id
            {
                by_name.entry(name_of(was)).or_insert_with(|| (was_id, id.into()));
            }
            elsewhere.push((*was, to));
        }
        Renumbering {
            by_id,
            by_name,
            elsewhere,
            moving,
            staying,
            sides,
            ids,
        }
    }

    /// The ids that items went by on a side, and have others for since, other than those that move now.
    pub fn followed(&self) -> BTreeMap<&str, &ItemId> {
        let sides = self.sides.iter().flat_map(|(each, _, rest)| each.iter().chain(rest));
        let given = sides.flat_map(|s| &s.now).filter_map(|(id, means)| {
            if let Means::Now(new) = means {
                Some((*id, new))
            } else {
                None
            }
        });
        given
            .filter(|(_, new)| !self.moving.values().any(|m| m.new_id == **new))
            .collect()
    }

    /// Files with the moves made: those given at first, or an earlier state of them, as in each commit of a
    /// rebase. And notes on references left alone because they're ambiguous. Files move to their new id's
    /// bucket, and every link follows them.
    pub(crate) fn made_in(&self, files: &Overlay) -> Result<(Overlay, Vec<String>), BulkError> {
        let notes = Mutex::new(BTreeSet::new());
        let fixed = bulk::rewritten(files, |place, file| {
            // Most files mention none of them, and a link's name has the id in it.
            if words_among(file, |w| self.ids.contains(w)).is_empty() {
                return None;
            }
            let (new, ambiguous) = self.file(place, file);
            if !ambiguous.is_empty()
                && let Ok(mut notes) = notes.lock()
            {
                notes.extend(ambiguous.into_iter().map(|(line, id)| (place.to_owned(), line, id)));
            }
            Some(new)
        });
        let gone = self
            .elsewhere
            .iter()
            .filter(|(was, _)| !files.contains_key(*was))
            .map(|(was, to)| (Place::from(*was), Place::from(to.as_str())));
        let moves = gone
            .chain(
                self.moving
                    .values()
                    .map(|m| (m.file.place.clone(), m.new_place.clone())),
            )
            .collect();
        let after = bulk::relocate(&fixed, &moves)?;
        let notes = notes.into_inner().unwrap_or_default();
        let note = |(place, line, id)| format!("{place}:{line}: {id} could mean more than one item; left as it is");
        Ok((after, notes.into_iter().map(note).collect()))
    }

    /// Each `parent` and `requires` in these files, the plan as it came out, that isn't what it was on a side that
    /// wrote it: as they are when a merge was made with nothing to settle its ids.
    pub(crate) fn strays(&self, files: &Overlay) -> Vec<Stray> {
        let mut out = Vec::new();
        let name_of_id = |id: &str| match self.staying.get(id).map(Vec::as_slice) {
            Some([file]) => Some(file.name().to_owned()),
            _ => None,
        };
        let said = |file: &str| -> Said {
            let front = parse::split(file).map(|(front, _)| front).unwrap_or_default();
            let parent: Vec<String> = front
                .get(Field::Parent)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .into_iter()
                .collect();
            let requires = front
                .get(Field::Requires)
                .map(Value::strings)
                .unwrap_or_default()
                .into_iter()
                .map(str::to_owned)
                .collect();
            [("parent", parent), ("requires", requires)]
        };
        for (place, data) in files.iter().filter_map(|(place, data)| Some((place, data.as_deref()?))) {
            if Filed::parse(place).is_none() {
                continue;
            }
            let Some(text) = Text::read_any(data)
                .map(|t| t.text)
                .filter(|t| !words_among(t, |w| self.ids.contains(w)).is_empty())
            else {
                continue;
            };
            let was: Vec<(&Known<'_>, Said)> = self
                .sides
                .iter()
                .flat_map(|(each, ..)| each)
                .filter_map(|side| Some((side, said(&side.text(place)?))))
                .collect();
            for (n, (field, ids)) in said(&text).into_iter().enumerate() {
                for id in &ids {
                    let of_side = |wrote: &Said| wrote.get(n).map(|(_, all)| all.clone()).unwrap_or_default();
                    // What each side that says anything here would have it say.
                    let each = was
                        .iter()
                        .flat_map(|(side, wrote)| of_side(wrote).into_iter().map(|w| (side.means(&w), w)));
                    let each: Vec<(Means, String)> = each.collect();
                    let is = |means: &Means, w: &String| match means {
                        Means::Now(new) => new.as_str() == id,
                        Means::Kept => w == id,
                        Means::Either => false,
                    };
                    // What a side that wrote these words meant by them, if not this.
                    let other =
                        each.iter()
                            .filter(|(means, w)| w == id && !is(means, w))
                            .find(|(means, _)| match means {
                                Means::Now(new) => !ids.iter().any(|i| i == new.as_str()),
                                _ => true,
                            });
                    let Some((means, _)) = other else { continue };
                    // Where another side meant this by them, there's no telling which.
                    let meant = match means {
                        Means::Now(new) if !each.iter().any(|(means, w)| is(means, w)) => name_of_id(new),
                        _ => None,
                    };
                    let Some(to) = name_of_id(id) else { continue };
                    out.push(Stray {
                        file: name_of(place).to_owned(),
                        field: field.to_owned(),
                        to,
                        meant,
                        held: digest(data),
                    });
                }
            }
        }
        out
    }

    /// A commit message by whoever made the items that move: what it says of them. `point`: which of the
    /// points of a branch that was rebased it's from.
    pub fn message(&self, said: &str, point: usize) -> String {
        let rest = self
            .sides
            .as_ref()
            .and_then(|(_, _, rest)| rest.get(point).or(rest.last()));
        replaced(said, |id| match rest.map(|r| r.means(id)) {
            Some(Means::Now(new)) => Some(new.to_string()),
            Some(Means::Either) => None,
            _ => self
                .by_id
                .get(id)
                .and_then(|m| m.first())
                .filter(|_| rest.is_none())
                .map(|m| m.new_id.to_string()),
        })
    }
}

/// A reference that isn't to what it was when it was written, as a merge came out. Files by name, which last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stray {
    pub file: String,
    /// `parent` or `requires`.
    pub field: String,
    /// What it's to.
    pub to: String,
    /// What it was to; None if that can't be told.
    pub meant: Option<String>,
    /// What the file held, as a digest.
    pub held: u64,
}

/// What a file says it's under, and what it requires, by the fields' names.
type Said = [(&'static str, Vec<String>); 2];

/// A file that's being read through.
struct Reading<'m, 'f> {
    of: &'f Renumbering<'m>,
    place: &'f str,
    /// Its own id.
    own: Option<&'f str>,
    /// As it was on each side that has it, by which side that is.
    was: OnceCell<Vec<(&'f Known<'m>, Was)>>,
}

impl Reading<'_, '_> {
    fn was(&self) -> &[(&Known<'_>, Was)] {
        self.was.get_or_init(|| {
            let sides = self.of.sides.iter().flat_map(|(each, ..)| each);
            sides.filter_map(|side| Some((side, side.was(self.place)?))).collect()
        })
    }

    /// What an id means in this file, where `wrote` says whether a side has that reference.
    fn means(&self, id: &str, wrote: impl Fn(&Was) -> bool) -> Means {
        if !self.of.ids.contains(id) {
            return Means::Kept;
        }
        if self.own == Some(id) {
            return self
                .of
                .moving
                .get(self.place)
                .map_or(Means::Kept, |to| Means::Now(to.new_id.clone()));
        }
        let Some((each, base, rest)) = &self.of.sides else {
            // Those asked for together are taken to be each other's.
            let is_shared = self.of.staying.contains_key(id) && !self.of.moving.contains_key(self.place);
            return match self.of.by_id.get(id).map(Vec::as_slice) {
                Some([only]) if !is_shared => Means::Now(only.new_id.clone()),
                _ => Means::Either,
            };
        };
        let same = |mut all: Box<dyn Iterator<Item = Means> + '_>| {
            let first = all.next()?;
            Some(if all.all(|other| other == first) {
                first
            } else {
                Means::Either
            })
        };
        let written = same(Box::new(
            self.was()
                .iter()
                .filter(|(_, was)| wrote(was))
                .map(|(side, _)| side.means(id)),
        ));
        match (written, base, rest.as_slice()) {
            (Some(Means::Either), Some(base), _) if base.was(self.place).is_some_and(|was| wrote(&was)) => {
                base.means(id)
            }
            (Some(means), ..) => means,
            // By what it was at the first point that has it: that's when it was written.
            (None, _, [.., last]) => rest
                .iter()
                .find(|point| point.was(self.place).is_some_and(|was| wrote(&was)))
                .unwrap_or(last)
                .means(id),
            // Written as they were merged, by someone who had both: what it means to every side that has one.
            (None, _, []) => same(Box::new(
                each.iter().filter(|s| s.side.ids.contains_key(id)).map(|s| s.means(id)),
            ))
            .unwrap_or(Means::Kept),
        }
    }
}

/// The ids in a text that are exactly these, as words, in any case: where each is.
fn words_among(text: &str, known: impl Fn(&str) -> bool) -> Vec<(usize, &str)> {
    let bytes = text.as_bytes();
    let part_of = |b: &u8| b.is_ascii_alphanumeric();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let joined = at
            .checked_sub(1)
            .and_then(|n| bytes.get(n))
            .is_some_and(|b| part_of(b) || *b == b'-');
        if joined || !bytes.get(at).is_some_and(u8::is_ascii_alphabetic) {
            at += 1;
            continue;
        }
        let run = bytes.iter().skip(at).take_while(|b| part_of(b)).count();
        // An id may have a hyphen in it: ACE-00001.
        let hyphened = (bytes.get(at + run) == Some(&b'-'))
            .then(|| bytes.iter().skip(at + run + 1).take_while(|b| part_of(b)).count());
        let lengths = [hyphened.map(|more| run + 1 + more), Some(run)];
        let found = lengths
            .into_iter()
            .flatten()
            .map(|length| text::slice(text, at, at + length))
            .find(|w| known(&w.to_ascii_uppercase()));
        match found {
            Some(word) => {
                out.push((at, word));
                at += word.len();
            }
            None => at += run,
        }
    }
    out
}

impl Renumbering<'_> {
    fn file(&self, place: &str, file: &str) -> (String, Vec<(usize, String)>) {
        let reading = Reading {
            of: self,
            place,
            own: split_any_name(name_of(place)).map(|(_, id, _)| id),
            was: OnceCell::new(),
        };
        let front: Vec<&str> = parse::parts(file).map_or(Vec::new(), |(front, _)| front.split('\n').collect());
        let ids_at = ids_in_requires(&front);
        // The field that a line is in, and the line after its last.
        let mut within = (None, 0);
        let mut ambiguous = Vec::new();
        let mut out = String::with_capacity(file.len());
        for (n, line) in file.split('\n').enumerate() {
            if n > 0 {
                out.push('\n');
            }
            let mut left = Vec::new();
            let mut settled = |id: &str, means: Means| match means {
                Means::Now(new) => Some(new.to_string()),
                Means::Kept => None,
                Means::Either => {
                    left.push(id.to_owned());
                    None
                }
            };
            let field = if 0 < n && n <= front.len() {
                field_of(line)
            } else {
                None
            };
            if let Some(name) = field {
                within = (Field::named(name), end_of(&front, n - 1) + 1);
            }
            let key = within.0.filter(|_| n < within.1);
            // A value that goes on over more lines has its ids replaced where they stand.
            let value = field.and_then(|_| yaml::load(line.split_once(':')?.1).ok());
            let new = match (field, value.as_ref().map(|v| (v.as_str(), v.as_strings()))) {
                (Some("requires"), Some((_, Some(ids)))) => requires(&ids, |id| {
                    let means = reading.means(id, |was| was.requires(id));
                    // The body links to what's required, and a link names its file.
                    settled(
                        id,
                        if means == Means::Either {
                            self.linked(file, id)
                        } else {
                            means
                        },
                    )
                })
                .map(|ids| Remade::Field(Field::Requires, ids)),
                (Some(name @ ("parent" | "duplicate")), Some((Some(id), _))) => {
                    let field = if name == "parent" {
                        Field::Parent
                    } else {
                        Field::Duplicate
                    };
                    settled(id, reading.means(id, |was| was.names(field, id))).map(|new| Remade::Field(field, new))
                }
                // What the field says is told by the field, and its comment, like the body, by the line.
                _ => {
                    let refers = matches!(key, Some(Field::Requires | Field::Parent | Field::Duplicate));
                    let (said, after) = match key {
                        Some(_) if refers && !is_comment(line) => line.split_at(line.len() - comment_of(line).len()),
                        _ => ("", line),
                    };
                    let mut told = |id: &str| {
                        let means = match key {
                            Some(Field::Requires) => match reading.means(id, |was| was.requires(id)) {
                                Means::Either => self.linked(file, id),
                                means => means,
                            },
                            Some(key) => reading.means(id, |was| was.names(key, id)),
                            None => Means::Kept,
                        };
                        settled(id, means)
                    };
                    let mut new = match &ids_at {
                        // A wait's text isn't a reference, whatever it says.
                        Some(ids_at) if key == Some(Field::Requires) => {
                            replaced_at(said, ids_at.get(&(n - 1)).into_iter().flatten(), told)
                        }
                        _ => replaced(said, &mut told),
                    };
                    new.push_str(&self.line(after, |id| {
                        settled(id, reading.means(id, |was| was.lines.contains(line)))
                    }));
                    Some(Remade::Line(new))
                }
            };
            match new {
                // These are written again: what followed the value, a comment or a carriage return, stays.
                Some(Remade::Field(key, value)) => {
                    let after = comment_of(line);
                    let after = if after.is_empty() && line.ends_with('\r') {
                        "\r"
                    } else {
                        after
                    };
                    out.push_str(&front::line(key, value, after));
                }
                Some(Remade::Line(new)) => out.push_str(&new),
                None => out.push_str(line),
            }
            ambiguous.extend(left.into_iter().map(|id| (n + 1, id)));
        }
        (out, ambiguous)
    }

    /// Which of the items with an id a file links to, if it's one of them.
    fn linked(&self, file: &str, id: &str) -> Means {
        let moved = self
            .by_id
            .get(id)
            .into_iter()
            .flatten()
            .filter(|m| links_to(file, m.file.name()))
            .map(|m| Means::Now(m.new_id.clone()));
        let kept = self
            .staying
            .get(id)
            .into_iter()
            .flatten()
            .filter(|f| links_to(file, f.name()))
            .map(|_| Means::Kept);
        let mut linked = moved.chain(kept);
        linked
            .next()
            .filter(|_| linked.next().is_none())
            .unwrap_or(Means::Either)
    }

    /// Links by the file they name; ids elsewhere in the line as `new` says. A link's target is left as it
    /// is here: `relocate` points it at the file's new place afterwards.
    fn line(&self, line: &str, mut new: impl FnMut(&str) -> Option<String>) -> String {
        let mut out = String::with_capacity(line.len());
        let mut at = 0;
        for target in link_targets(line) {
            let Some(label) = text::slice_to(line, target.start).rfind('[').filter(|l| *l >= at) else {
                continue;
            };
            out.push_str(&replaced(text::slice(line, at, label), &mut new));
            let said = text::slice(line, label, target.start);
            let name = name_of(
                text::slice(line, target.start, target.end)
                    .split('#')
                    .next()
                    .unwrap_or_default(),
            );
            match self.by_name.get(name) {
                Some((was, now)) => out.push_str(&replaced(said, |id| (id == *was).then(|| now.to_string()))),
                None if split_any_name(name).is_some() => out.push_str(said),
                None => out.push_str(&replaced(said, &mut new)), // a link to a document: its text is prose
            }
            out.push_str(text::slice(line, target.start, target.end));
            at = target.end;
        }
        out.push_str(&replaced(text::slice_from(line, at), new));
        out
    }
}

/// A text with some of its ids replaced: `new` is given each word that may be one, in capitals.
fn replaced(said: &str, mut new: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(said.len());
    let mut at = 0;
    for (start, word) in words_among(said, |w| w.bytes().any(|b| b.is_ascii_digit())) {
        if let Some(new) = new(&word.to_ascii_uppercase()) {
            out.push_str(text::slice(said, at, start));
            out.push_str(&new);
            at = start + word.len();
        }
    }
    out.push_str(text::slice_from(said, at));
    out
}

/// Whether a file links to a task file of this name.
fn links_to(file: &str, name: &str) -> bool {
    link_targets(file).any(|t| name_of(text::slice(file, t.start, t.end).split('#').next().unwrap_or_default()) == name)
}

/// A line of a file being renumbered, made again.
enum Remade {
    /// A field written anew, with this value.
    Field(Field, String),
    /// The line with its ids replaced where they stand.
    Line(String),
}

/// Where the ids are in a `requires` that has more than ids in it, by the line of the front matter.
fn ids_in_requires(front: &[&str]) -> Option<HashMap<usize, Vec<Range<usize>>>> {
    let start = front.iter().position(|l| field_of(l) == Some(Field::Requires.name()))?;
    let lines = front.get(start..end_of(front, start))?;
    let whole = lines.join("\n");
    let entries = yaml::entries(&whole)?;
    if entries.iter().all(|(value, _)| value.as_str().is_some()) {
        return None;
    }
    let mut out: HashMap<usize, Vec<Range<usize>>> = HashMap::new();
    for (_, at) in entries.into_iter().filter(|(value, _)| value.as_str().is_some()) {
        let before = text::slice_to(&whole, at.start);
        let line = before.rfind('\n').map_or(0, |end| end + 1);
        let n = start + before.matches('\n').count();
        out.entry(n).or_default().push(at.start - line..at.end - line);
    }
    Some(out)
}

/// A line with its ids replaced, but only in these places.
fn replaced_at<'r>(
    line: &str,
    places: impl Iterator<Item = &'r Range<usize>>,
    mut new: impl FnMut(&str) -> Option<String>,
) -> String {
    let (mut out, mut at) = (String::with_capacity(line.len()), 0);
    for place in places {
        out.push_str(text::slice(line, at, place.start));
        // One with a comment after it is said to end where the next begins.
        at = place.end.min(line.len());
        out.push_str(&replaced(text::slice(line, place.start, at), &mut new));
    }
    out.push_str(text::slice_from(line, at));
    out
}

/// A `requires` value with each id that `new` knows replaced; None if none is.
fn requires(held: &[&str], mut new: impl FnMut(&str) -> Option<String>) -> Option<String> {
    let renamed: Vec<String> = held
        .iter()
        .map(|id| new(id).unwrap_or_else(|| (*id).to_owned()))
        .collect();
    (renamed.iter().map(String::as_str).ne(held.iter().copied())).then(|| FieldValue::List(renamed).to_string())
}

// -- what was asked for ---------------------------------------------------------------------------

/// The moves for what was typed: ids, ranges like T00010..T00018, or file names where two files share
/// an id; `to` is the first new id, or `free` the first that's free.
pub(crate) fn moves_for(
    files: &Overlay,
    given: &[String],
    ids: &Ids,
    to: Option<&str>,
    free: u64,
) -> Result<Vec<Move>, RenumberError> {
    let by_id = task_ids(files.keys());
    let mut chosen: Vec<&Filed> = Vec::new();
    for typed in given {
        let range = typed.split_once("..").and_then(|(low, high)| {
            let number = |typed| ids.typed(typed).and_then(|i| ids.number(&i));
            Some((number(low)?, number(high)?))
        });
        if let Some((low, high)) = range {
            if low > high {
                return Err(RenumberError::Backwards(typed.clone()));
            }
            let mut within: Vec<(u64, &String)> = by_id
                .keys()
                .filter_map(|i| Some((ids.number(i)?, i)))
                .filter(|(n, _)| (low..=high).contains(n))
                .collect();
            within.sort_unstable();
            for (_, id) in within {
                chosen.push(only(&by_id, id)?);
            }
            continue;
        }
        let name = name_of(typed);
        let named = by_id.values().flatten().find(|f| f.name() == name);
        chosen.push(match named {
            Some(file) => file,
            None => only(
                &by_id,
                &ids.typed(typed).map_or_else(|| typed.clone(), |i| i.to_string()),
            )?,
        });
    }
    let mut seen = HashSet::new();
    chosen.retain(|f| seen.insert(&f.place));
    if chosen.is_empty() {
        return Err(RenumberError::Empty);
    }
    let stuck: Vec<String> = chosen
        .iter()
        .filter(|f| f.is_archived())
        .map(|f| f.id.clone())
        .collect();
    if !stuck.is_empty() {
        return Err(RenumberError::Archived(stuck));
    }
    let from = |first: u64| {
        (first..)
            .take(chosen.len())
            .map(|n| ids.format(n))
            .collect::<Vec<ItemId>>()
    };
    let new = match to {
        None => from(free),
        Some(to) => {
            // The new ids run on from this. An id counts as free if nothing keeps it after the move.
            let first = ids
                .typed(to)
                .and_then(|i| ids.number(&i))
                .ok_or_else(|| RenumberError::NotAnId(to.to_owned()))?;
            let targets = from(first);
            let keeps = |t: &&ItemId| {
                by_id
                    .get(t.as_str())
                    .into_iter()
                    .flatten()
                    .any(|f| !seen.contains(&f.place))
            };
            let taken: Vec<ItemId> = targets.iter().filter(keeps).cloned().collect();
            if !taken.is_empty() {
                return Err(RenumberError::Taken(taken));
            }
            targets
        }
    };
    Ok(chosen
        .into_iter()
        .zip(new)
        .map(|(file, id)| Move::new(file.clone(), id, ids))
        .collect())
}

fn only<'f>(by_id: &'f BTreeMap<String, Vec<Filed>>, id: &str) -> Result<&'f Filed, RenumberError> {
    match by_id.get(id).map(Vec::as_slice) {
        Some([only]) => Ok(only),
        Some(several @ [_, ..]) => Err(RenumberError::Several {
            id: id.to_owned(),
            names: several.iter().map(|f| f.name().to_owned()).collect(),
        }),
        _ => Err(RenumberError::NoItem(id.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn plan(files: &[(&str, &str)]) -> Overlay {
        files
            .iter()
            .map(|(p, t)| (Place::from(*p), Some(t.as_bytes().to_vec())))
            .collect()
    }

    fn text<'f>(files: &'f Overlay, place: &str) -> &'f str {
        std::str::from_utf8(files.get(place).unwrap().as_deref().unwrap()).unwrap()
    }

    #[test]
    fn ids_are_replaced_as_whole_words() {
        let ids = Ids::new("T");
        let file = Filed::parse("tasks/000/T00001-a.md").unwrap();
        let moves = [Move::new(file, ids.format(9), &ids)];
        let here = Overlay::default();
        let message = |said, moves: &[Move]| Renumbering::new(&here, moves, None).message(said, 0);
        assert_eq!(
            message("Fixes: t00001, xT00001 T000011 T00001.", &moves),
            "Fixes: T00009, xT00001 T000011 T00009."
        );
        let ids = Ids::new("ACE-");
        let file = Filed::parse("tasks/000/ACE-00001-a.md").unwrap();
        assert_eq!(
            message("ace-00001-x ACE-00001", &[Move::new(file, ids.format(2), &ids)]),
            "ACE-00002-x ACE-00002"
        );
    }

    /// Archived items keep their ids, so a new one is never one of theirs.
    #[test]
    fn a_free_id_is_past_the_archives_too() {
        let ids = Ids::new("T");
        let places = ["tasks/000/T00002-a.md", "archive/000/T00007-b.md", "README.md"];
        assert_eq!(first_free(&ids, places), 8);
        assert_eq!(first_free(&ids, ["README.md"]), 1);
    }

    /// The same title doesn't make two files one item's, but an item that was added to is still itself.
    #[test]
    fn an_item_is_told_by_more_than_its_title() {
        let item = |body: &str| format!("---\ntitle: Print\nkind: task\nstatus: todo\n---\n# Print\n\n{body}");
        let mine = item("One line.\nTwo lines.\nThree lines.\nFour.\nFive.\nSix.\nSeven.\nEight.\n");
        let more = mine.clone() + "## Notes\n\nSaid since.\nAnd this.\n";
        let other = item("Quite\nanother\nitem\nby\nsomeone\nelse\nwith\nits title.\n");
        let there = plan(&[("tasks/000/T00001-print.md", &mine)]);
        let is_same = |text: &str| {
            let here = plan(&[("tasks/000/T00005-print.md", text)]);
            alike(&there, "tasks/000/T00001-print.md", &here, "tasks/000/T00005-print.md")
        };
        assert!(is_same(&mine) && is_same(&more));
        assert!(!is_same(&other));
    }

    #[test]
    fn a_reference_is_attributed_by_the_base() {
        let ids = Ids::new("T");
        let front = |requires: &str| format!("---\nrequires: [{requires}]\n---\n");
        let base = plan(&[
            ("tasks/000/T00001-a.md", "---\n---\nx"),
            ("tasks/000/T00003-c.md", &(front("T00001") + "see T00001\n")),
        ]);
        let now = plan(&[
            ("tasks/000/T00001-a.md", "---\n---\nx"),
            ("tasks/000/T00001-b.md", "---\n---\nI am T00001\n"),
            (
                "tasks/000/T00003-c.md",
                &(front("T00001") + "see T00001\nnew T00001\n[T00001](T00001-b.md)\n"),
            ),
        ]);
        let moves = moves_for(&now, &["T00001-b.md".into()], &ids, None, 4).unwrap();
        let branch = plan(&[("tasks/000/T00001-b.md", "---\n---\nI am T00001\n")]);
        let sides = Sides::onto(base, [branch]);
        let (after, notes) = Renumbering::new(&now, &moves, Some(&sides)).made_in(&now).unwrap();
        assert!(notes.is_empty());
        assert_eq!(text(&after, "tasks/000/T00004-b.md"), "---\n---\nI am T00004\n");
        assert_eq!(
            text(&after, "tasks/000/T00003-c.md"),
            front("T00001") + "see T00001\nnew T00004\n[T00004](T00004-b.md)\n"
        );
        let (after, notes) = Renumbering::new(&now, &moves, None).made_in(&now).unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!(
            text(&after, "tasks/000/T00003-c.md"),
            front("T00004") + "see T00001\nnew T00001\n[T00004](T00004-b.md)\n"
        );
    }

    /// Quoted, with a comment after it, among other things that are waited for.
    #[test]
    fn a_reference_with_a_comment_after_it_is_replaced() {
        let ids = Ids::new("T");
        let file = |id: &str| {
            format!(
                "---\nrequires:\n  - '{id}'  # quoted, of T00001\n  # Ask ben.\n  - event:\n      what: T00001\n---\n"
            )
        };
        let had = file("T00001");
        let here = plan(&[
            ("tasks/000/T00001-a.md", "---\n---\nx"),
            ("tasks/000/T00003-c.md", &had),
        ]);
        let moves = moves_for(&here, &["T00001".into()], &ids, None, 4).unwrap();
        let (after, _) = Renumbering::new(&here, &moves, None).made_in(&here).unwrap();
        let want = file("T00004").replace("of T00001", "of T00004");
        assert_eq!(text(&after, "tasks/000/T00003-c.md"), want);
    }

    /// However a reference is written now, it means what the same field meant by the same id.
    #[test]
    fn a_reference_in_a_field_is_told_by_the_field() {
        let ids = Ids::new("T");
        let file = |front: &str| format!("---\n{front}\n---\n");
        let branch = plan(&[("tasks/000/T00001-b.md", "---\n---\nx")]);
        for (was, now) in [
            ("requires:\n- T00001", "requires:\n- T00001  # said since"),
            ("requires:\n- T00001", "requires:\n# said since\n- \"T00001\""),
            ("requires: [T00001]", "requires:\n  - T00001"),
            ("requires: [T00001]", "requires: [\n  T00001,\n]"),
            ("parent: T00001", "parent:\n  T00001"),
        ] {
            let had = file(was);
            let base = plan(&[
                ("tasks/000/T00001-a.md", "---\n---\nx"),
                ("tasks/000/T00003-c.md", &had),
            ]);
            let has = file(now);
            let here = plan(&[
                ("tasks/000/T00001-a.md", "---\n---\nx"),
                ("tasks/000/T00001-b.md", "---\n---\nx"),
                ("tasks/000/T00003-c.md", &has),
            ]);
            let moves = moves_for(&here, &["T00001-b.md".into()], &ids, None, 4).unwrap();
            let sides = Sides::onto(base, [branch.clone()]);
            let (after, notes) = Renumbering::new(&here, &moves, Some(&sides)).made_in(&here).unwrap();
            assert_eq!(
                (text(&after, "tasks/000/T00003-c.md"), notes),
                (has.as_str(), Vec::new())
            );

            // One that was added on the branch, beside the other item with that id, is to that one.
            let sides = Sides::onto(
                plan(&[("tasks/000/T00001-a.md", "---\n---\nx")]),
                [plan(&[
                    ("tasks/000/T00001-b.md", "---\n---\nx"),
                    ("tasks/000/T00003-c.md", &had),
                ])],
            );
            let (after, _) = Renumbering::new(&here, &moves, Some(&sides)).made_in(&here).unwrap();
            assert_eq!(text(&after, "tasks/000/T00003-c.md"), has.replace("T00001", "T00004"));
        }
    }
}
