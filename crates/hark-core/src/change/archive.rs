//! Moving finished work out of the way, into `.plan/archive/`.
//!
//! A plan that runs for years ends up mostly done. Archived items are listed but never read, so they
//! cost nothing to load and stay out of every view, while their ids stay taken.
//!
//! What can be archived is a whole top-level tree, a milestone with everything under it for instance,
//! when:
//!
//! - everything in it is done or dropped. A live parent keeps its finished children, since its roll-up
//!   and progress count them; and
//! - nothing open requires anything in it, directly or through an ancestor. Open work must never depend
//!   on the archive, since what blocks it is worked out from what is loaded.
//!
//! Finished work may still point into the archive: a done task requiring an archived one is history
//! pointing at history. And links never hold anything back, since every link to a moved file, in any
//! plan file, the index included, is rewritten to where the file now is.
//!
//! Bringing an item back brings its whole tree with it, for the same reason.

use std::collections::{BTreeSet, HashMap, HashSet};

use thiserror::Error;

use crate::{
    change::Change,
    change::bulk::{self, BulkError, Moves},
    change::edit::{Doc, DocError},
    format::characters::one_run,
    format::front::Entry,
    format::item::{ItemId, Status},
    format::parse,
    format::place::{ARCHIVE, Place, TASKS},
    plan::{Item, Plan, Row},
    text,
};

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("no item {0}")]
    NoItem(String),
    #[error("{0} is already archived")]
    Already(ItemId),
    #[error("{0} is not archived")]
    NotArchived(String),
    #[error("can't archive {}:\n  {}", text::join(.items, ", "), listed(.problems))]
    Cannot { items: Vec<ItemId>, problems: Vec<String> },
    #[error(transparent)]
    Bulk(#[from] BulkError),
    #[error(transparent)]
    Doc(#[from] DocError),
}

fn listed(problems: &[String]) -> String {
    const MOST: usize = 10;
    let more = if problems.len() > MOST {
        format!("\n  and {} more", problems.len() - MOST)
    } else {
        String::new()
    };
    text::join(problems.iter().take(MOST), "\n  ") + &more
}

fn top<'p>(plan: &'p Plan, item: &'p Item) -> &'p Item {
    plan.ancestors(item).last().copied().unwrap_or(item)
}

/// Every item that could be archived now.
pub fn archivable_items(plan: &Plan) -> Vec<&Item> {
    // Each item's top, found by going up no further than one that's been done.
    let mut tops: Vec<Option<Row>> = vec![None; plan.items().count()];
    let mut path = Vec::new();
    for item in plan.items() {
        let (mut at, mut top) = (Some(item), item.row);
        while let Some(i) = at {
            if let Some(known) = tops.get(i.row.index()).copied().flatten() {
                top = known;
                break;
            }
            path.push(i.row);
            top = i.row;
            at = plan.parent(i);
        }
        for row in path.drain(..) {
            tops.get_mut(row.index()).into_iter().for_each(|t| *t = Some(top));
        }
    }
    let top = |row: Row| tops.get(row.index()).copied().flatten().unwrap_or(row);
    // Those that are open, and all that they're under: what those require, they do.
    let mut waiting = vec![false; tops.len()];
    for item in plan.items().filter(|i| i.is_open()) {
        let mut at = Some(item);
        while let Some(i) = at {
            match waiting.get_mut(i.row.index()) {
                Some(seen) if !*seen => *seen = true,
                _ => break,
            }
            at = plan.parent(i);
        }
    }
    let mut staying = vec![false; tops.len()];
    let mut stay = |row: Row| staying.get_mut(top(row).index()).into_iter().for_each(|s| *s = true);
    for item in plan.items().filter(|i| waiting.get(i.row.index()) == Some(&true)) {
        stay(item.row);
        item.required_rows.iter().for_each(|r| stay(*r));
    }
    plan.items()
        .filter(|i| staying.get(top(i.row).index()) == Some(&false))
        .collect()
}

/// What stops exactly these items being archived together, if anything.
fn why_not(plan: &Plan, chosen: &BTreeSet<Row>) -> Vec<String> {
    let items = || chosen.iter().filter_map(|r| plan.at(*r));
    let mut out: Vec<String> = items()
        .filter(|i| i.is_open())
        .map(|i| format!("{} is {}", i.id, i.status))
        .collect();
    for item in items() {
        if let Some(parent) = plan.parent(item).filter(|p| !chosen.contains(&p.row)) {
            out.push(format!(
                "{} is under {}, which stays; archive {}, the top of its tree",
                item.id,
                parent.id,
                top(plan, item).id
            ));
        }
    }
    for other in plan.items().filter(|i| i.is_open() && !chosen.contains(&i.row)) {
        let needed = plan.requires(other).into_iter().filter(|r| chosen.contains(&r.row));
        out.extend(needed.map(|r| format!("{} ({}) requires {}", other.id, other.status, r.id)));
    }
    out
}

/// What archiving or bringing back would do: the change, and the items it moves.
#[derive(Debug)]
pub(crate) struct Moved {
    pub change: Change,
    pub items: Vec<ItemId>,
    /// The repository's files outside the plan that link to these where they were.
    pub linked_from: Vec<String>,
    /// Items that were finished, and are in progress again, since something under them is open.
    pub reopened: Vec<ItemId>,
}

fn moved(plan: &Plan, items: Vec<ItemId>, moves: &Moves) -> Result<Moved, ArchiveError> {
    let change = if moves.is_empty() {
        Change::default()
    } else {
        let before = plan.storage.documents()?;
        Change::between(&before, &bulk::relocate(&before, moves)?, String::new())
    };
    let was: HashSet<&str> = moves.keys().map(Place::as_str).collect();
    Ok(Moved {
        change,
        items,
        linked_from: bulk::linked_from_outside(&plan.root, &was),
        reopened: Vec::new(),
    })
}

/// Archive the given items with everything under them, or every eligible item.
pub(crate) fn archive(plan: &Plan, given: &[String]) -> Result<Moved, ArchiveError> {
    let mut going: BTreeSet<Row> = BTreeSet::new();
    if given.is_empty() {
        going.extend(archivable_items(plan).iter().map(|i| i.row));
    } else {
        let mut named = Vec::new();
        for typed in given {
            let id = plan.canonical(typed).unwrap_or_else(|| ItemId::from(typed.as_str()));
            if plan.archived().contains_key(&id) {
                return Err(ArchiveError::Already(id));
            }
            let item = plan.get(&id).ok_or_else(|| ArchiveError::NoItem(typed.clone()))?;
            going.insert(item.row);
            going.extend(plan.descendants(item));
            named.push(id);
        }
        let problems = why_not(plan, &going);
        if !problems.is_empty() {
            return Err(ArchiveError::Cannot { items: named, problems });
        }
    }
    let items: Vec<&Item> = going.iter().filter_map(|r| plan.at(*r)).collect();
    let moves = items
        .iter()
        .map(|i| (i.place.clone(), Place::archived(i.bucket(), i.name())))
        .collect();
    moved(plan, items.iter().map(|i| i.id.clone()).collect(), &moves)
}

/// Bring items back, each with its whole tree.
pub(crate) fn unarchive(plan: &Plan, given: &[String]) -> Result<Moved, ArchiveError> {
    let mut parents: HashMap<&ItemId, &ItemId> = HashMap::new();
    let mut children: HashMap<&ItemId, Vec<&ItemId>> = HashMap::new();
    for (id, place) in plan.archived() {
        if let Some(parent) = archived_header(plan, place)
            .and_then(|f| f.parent)
            .and_then(|p| plan.archived().get_key_value(p.as_str()))
        {
            parents.insert(id, parent.0);
            children.entry(parent.0).or_default().push(id);
        }
    }
    let mut back: BTreeSet<&ItemId> = BTreeSet::new();
    for typed in given {
        let id = plan.canonical(typed).unwrap_or_else(|| ItemId::from(typed.as_str()));
        let (mut at, _) = plan
            .archived()
            .get_key_value(&id)
            .ok_or_else(|| ArchiveError::NotArchived(id.to_string()))?;
        // Up to the top of its tree, then everything under that.
        let mut seen = HashSet::from([at]);
        while let Some(parent) = parents.get(at).filter(|p| seen.insert(p)) {
            at = parent;
        }
        let mut stack = vec![at];
        while let Some(id) = stack.pop() {
            if back.insert(id) {
                stack.extend(children.get(id).into_iter().flatten());
            }
        }
    }
    let places = back.iter().filter_map(|id| plan.archived().get(id.as_str()));
    let moves = places.map(|place| (archived(place), live(place))).collect();
    let mut out = moved(plan, back.iter().map(|id| (*id).clone()).collect(), &moves)?;
    // Someone may have put open work under one, or started some, on a branch where it wasn't archived: then
    // it isn't finished, and with its file in the archive nobody could say so.
    let mut unfinished: BTreeSet<&ItemId> = BTreeSet::new();
    for item in plan.items().filter(|i| i.is_open()) {
        let mut at = item.parent.as_ref().and_then(|p| back.get(p)).copied();
        while let Some(id) = at.filter(|id| unfinished.insert(id)) {
            at = parents.get(id).copied();
        }
    }
    for id in unfinished {
        let Some(place) = plan
            .archived()
            .get(id.as_str())
            .filter(|p| archived_header(plan, p).is_some_and(|f| f.status.as_deref() == Some("done")))
        else {
            continue;
        };
        let Some(file) = out.change.files.get_mut(live(place).as_str()) else {
            continue;
        };
        let Some(text) = file.after.as_deref().and_then(|data| parse::decode(data).ok()) else {
            continue;
        };
        let mut doc = Doc::edited(place, file.after.clone(), &text)?;
        doc.set(Entry::Status(Status::InProgress));
        doc.set(Entry::Finished(None));
        file.after = Some(doc.into_change().2);
        out.reopened.push(id.clone());
    }
    Ok(out)
}

/// Every item that can go to the archive, with its whole tree.
pub fn archivable_ids(plan: &Plan) -> Result<Vec<ItemId>, ArchiveError> {
    archive(plan, &[]).map(|moved| moved.items)
}

/// What an archived item's file says of itself.
#[derive(Debug, Default)]
pub struct ArchivedHeader {
    pub title: String,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub(crate) parent: Option<String>,
    pub(crate) finished: Option<String>,
    pub(crate) impact: Option<String>,
}

/// An archived item's file, from where it is in archive/: `0A3/T0A3F1-retry-sync.md`.
fn archived(within: &str) -> Place {
    Place::from(format!("{ARCHIVE}/{within}"))
}

/// Where an archived item's file goes in tasks/ when it comes back.
fn live(within: &str) -> Place {
    Place::from(format!("{TASKS}/{within}"))
}

pub fn archived_header(plan: &Plan, place: &str) -> Option<ArchivedHeader> {
    let data = plan.storage.read(&archived(place)).ok()??;
    let file = parse::decode(&data).ok()?;
    let (meta, _) = parse::split(&file).ok()?;
    let said = |field: &str| {
        meta.get(field)
            .and_then(crate::format::yaml::Value::as_str)
            .filter(|t| !t.is_empty())
            .map(|t| one_run(t).into_owned())
    };
    Some(ArchivedHeader {
        title: said("title").unwrap_or_default(),
        kind: said("kind"),
        status: said("status"),
        parent: said("parent"),
        finished: said("finished"),
        impact: said("impact"),
    })
}
