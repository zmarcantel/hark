//! Every change hark can make to items and people, shared by the command line and the TUI.
//!
//! Each operation checks what it can say clearly up front, and gives back the edited documents as a
//! `Change`. Nothing is written until that's applied.

use std::collections::{BTreeMap, HashMap};

use jiff::civil::Date;
use thiserror::Error;

use crate::{
    NAME,
    change::bulk::{self, BulkError},
    change::edit::{Doc, DocError, Link, Text},
    change::{Change, ChangeError},
    format::characters::{composed, emoji_in, is_line_end, line_problem, one_run},
    format::front::{Entry, Field, Planned},
    format::ids::{looks_like_id, random_part},
    format::item::{Handle, ItemId, Kind, Role, Status},
    format::parse::{label_problem, section_of},
    format::place::{Area, Place},
    format::units::{Duration, Estimate, UnitError, WorkWeek, parse_date},
    format::wait::{Wait, WaitKind},
    people::{self, Days, PEOPLE_FILE, Person, Unknown},
    plan::{Item, Plan, Row, relative},
    sites::NotALink,
    storage::Storage,
    templates, text,
};

mod fields;
mod new;
mod relations;
mod status;
mod teams;
mod who;
mod words;

pub use fields::*;
pub use new::*;
pub use relations::NewWait;
pub(crate) use relations::*;
pub use status::*;
pub(crate) use teams::*;
pub use teams::{TeamChange, chosen_teams, teams_shown};
pub use who::*;
pub use words::*;

/// For a value: take it away.
pub const NONE: &str = "none";

/// An edit that cannot be made. The message is for the user.
#[derive(Debug, Error)]
pub enum EditError {
    #[error("no item {0}")]
    NoItem(String),
    #[error("'{0}' can't name a new item: one word, and not like an id")]
    NotAName(String),
    #[error("'{0}' names two new items")]
    NamedTwice(String),
    #[error("nothing to make")]
    NothingToMake,
    #[error("no template called {name}: {}", if .there.is_empty() {
        format!("there are none in .plan/{}/", templates::TASKS)
    } else {
        format!("there are {}", .there.join(", "))
    })]
    NoTemplate { name: String, there: Vec<String> },
    #[error(".plan/{place}: {why}")]
    Template { place: String, why: String },
    /// What was asked for by its file, which isn't that item's any more: a merge gave the id to another, say.
    #[error("{name} isn't there any more{}", .now.iter().map(|n| format!("; {n}")).collect::<String>())]
    Elsewhere { name: String, now: Vec<String> },
    #[error("{0} is archived; to work with it again: {NAME} unarchive {0}")]
    Archived(ItemId),
    #[error("{id} {why}")]
    Conflicted { id: ItemId, why: String },
    #[error("status must be one of todo, in-progress, handed-off, done; to drop an item, use drop")]
    DropWithStatus,
    #[error("two of these changes are to the same file; make them one at a time")]
    SameFile,
    /// An item can't be finished before what's under it.
    #[error("{id} can't be done before what's under it: {}", some(.under))]
    OpenBelow { id: ItemId, under: Vec<String> },
    #[error("{id} can't be done before what it waits for: {}{}", some(.waiting), ends(.id, .events, .links, .holds))]
    Waiting {
        id: ItemId,
        waiting: Vec<String>,
        events: usize,
        links: usize,
        holds: usize,
    },
    #[error("can't tell the entries of {0}'s 'requires' apart; edit the file: {NAME} edit {0}")]
    UnreadableRequires(ItemId),
    #[error("say what the {0} is for")]
    NoWait(&'static str),
    #[error("what's waited for {0}")]
    WaitText(String),
    #[error(transparent)]
    NotALink(#[from] NotALink),
    #[error("{0} has come, so nothing would be held until then; give a later day, or none for no end")]
    Passed(Date),
    #[error("{0} is finished, so it can't wait for anything; set it back to todo first")]
    WaitDone(ItemId),
    #[error("{id} doesn't wait for {}{}", .kind.with(.text), others(.there))]
    NotWaited {
        id: ItemId,
        kind: WaitKind,
        text: String,
        there: Vec<String>,
    },
    #[error("{id} has {} {kind}s, so say which: {}", .there.len(), some(.there))]
    WhichWait {
        id: ItemId,
        kind: WaitKind,
        there: Vec<String>,
    },
    /// Work that's nobody's is forgotten.
    #[error("say who has it now, as someone has to: {NAME} status handed-off --assign HANDLE")]
    HandedToNobody,
    #[error("{id} is a {kind}, and only a task can be handed off")]
    HandedKind { id: ItemId, kind: Kind },
    #[error("{id} can't be handed off before what's under it is finished: {}", some(.under))]
    HandedAbove { id: ItemId, under: Vec<String> },
    /// Decisions can't be finished without an answer, and only a person has those.
    #[error("{} {} with no answer recorded", text::join(.0, ", "), if .0.len() == 1 { "is a decision" } else { "are decisions" })]
    Unanswered(Vec<ItemId>),
    #[error("an answer is for a decision being finished, and {0} isn't one")]
    AnswerToNothing(ItemId),
    #[error("the answer to {0} is empty")]
    EmptyAnswer(ItemId),
    #[error("{0} is still to come; what's done was done by today")]
    Later(Date),
    #[error("{id} started on {started}, so it can't have finished on {day}")]
    BeforeStart { id: ItemId, started: Date, day: Date },
    #[error("{0} has an outcome already; to change it: {NAME} edit {0} --section Outcome")]
    Answered(ItemId),
    #[error("{id} does not require {}", .missing.join(", "))]
    NotRequired { id: ItemId, missing: Vec<String> },
    #[error("can't move {0} under itself")]
    UnderItself(ItemId),
    #[error("can't move {id} under {parent}, which is inside it")]
    UnderItsOwn { id: ItemId, parent: ItemId },
    #[error("{0} is dropped already")]
    Dropped(ItemId),
    #[error("{0} is done; set it back to todo first if you mean to drop it")]
    DropDone(ItemId),
    #[error("{0} can't be a duplicate of itself")]
    DuplicateOfItself(ItemId),
    #[error("{0} is dropped, so nothing can be left to it; name an item that isn't")]
    DuplicateOfDropped(ItemId),
    #[error("say why it is dropped")]
    NoReason,
    #[error("{} require{} {id}; remove that requirement, or point it at what replaces {id}, first", text::join(.by, ", "), if .by.len() == 1 { "s" } else { "" })]
    Required { id: ItemId, by: Vec<ItemId> },
    #[error("{id} has open children ({}); drop or move them first", text::join(.open, ", "))]
    OpenChildren { id: ItemId, open: Vec<ItemId> },
    #[error("impact {0}; or {NONE}")]
    Impact(String),
    #[error("clearing an estimate takes no durations")]
    ClearAndSet,
    #[error("give what remains once")]
    TwoRemaining,
    #[error("{0} has no estimate yet; give a total, like 3d")]
    NoEstimate(ItemId),
    #[error("give a total, what remains, or both")]
    NoDuration,
    #[error("an estimate's total must be more than zero")]
    ZeroEstimate,
    #[error(transparent)]
    Unit(#[from] UnitError),
    #[error("{0}")]
    Label(String),
    #[error("can't tell who 'me' is: {0}")]
    Me(#[source] Unknown),
    #[error("no one is defined yet: add {0} to .plan/people.yml")]
    NobodyYet(String),
    #[error("no one called {handle} in people.yml{meant} (there: {known})")]
    NoPerson {
        handle: String,
        /// Whose username it is, if it's someone's.
        meant: String,
        known: String,
    },
    #[error("{who} isn't away {days}{}", if .there.is_empty() { String::new() } else { format!("; only {}", some(.there)) })]
    NotAway {
        who: String,
        days: String,
        there: Vec<String>,
    },
    #[error(
        "there's a mistake in {handle}'s '{field}' in people.yml; put that right first: {NAME} check says what it is"
    )]
    PersonMistaken { handle: String, field: &'static str },
    #[error("{who}'s last day was {day}; if they're back: {NAME} people edit {who} --left none")]
    Gone { who: Handle, day: Date },
    #[error("{0} is in no team; --team NAME is for one, and --everyone for all")]
    InNoTeam(Handle),
    #[error(
        "none of your teams is shown, by `{NAME} teams show`, which says {0}; --team NAME is for one, and --everyone for all"
    )]
    NoneShown(String),
    #[error("people are either assignees or watchers")]
    NotPeople,
    #[error("a title is one non-empty line")]
    Title,
    #[error("the title {0}")]
    TitleHas(String),
    #[error("the title has an emoji, {0}: titles are words, to be typed and searched for; put it in the body")]
    TitleEmoji(String),
    #[error("someone changed the title of {id} meanwhile, to '{now}'")]
    TitleChanged { id: ItemId, now: String },
    #[error("refusing to replace the body with nothing")]
    EmptyBody,
    #[error("refusing to replace '## {section}' with nothing; to empty it, edit the file: {NAME} edit {id}")]
    EmptySection { id: ItemId, section: String },
    #[error("nothing to append")]
    NothingToAppend,
    #[error("a {kind} cannot sit under a {parent}")]
    Under { kind: Kind, parent: Kind },
    #[error("requires {0}, which would contain it; a parent comes after its children")]
    RequiresContainer(ItemId),
    #[error("{0} is already in people.yml; edit them with: {NAME} people edit {0}")]
    PersonThere(String),
    #[error("no one called {0} in people.yml")]
    PersonMissing(String),
    #[error("someone else changed {handle}'s {field} meanwhile; edit them again, from what's there now")]
    PersonChanged { handle: String, field: &'static str },
    #[error("{0} is already someone else")]
    HandleTaken(String),
    #[error("{handle} is still named by some items; reassign them first:\n  {}", some(.by))]
    StillNamed { handle: String, by: Vec<String> },
    #[error("{handle} is in {}; take them out first: {NAME} teams edit {} --remove-member {handle}, or --remove-lead", some(.teams), .teams.first().map(String::as_str).unwrap_or_default())]
    InTeams { handle: String, teams: Vec<String> },
    #[error("there are no teams yet; to add one: {NAME} teams add {0}")]
    NoTeams(String),
    #[error("no team {name} in teams.yml{close} (there: {known})")]
    NoTeam { name: String, close: String, known: String },
    #[error("{0}")]
    TeamName(String),
    #[error("{0} is already a team; to change it: {NAME} teams edit {0}")]
    TeamThere(String),
    #[error("{name} is what {now} used to be called, and items may still say it; choose another name")]
    TeamWas { name: String, now: String },
    #[error("there's no team {0} for it to be in; add that first: {NAME} teams add {0}")]
    NoTeamAbove(String),
    #[error("say what to change: --add-member, --remove-member, --add-lead, --remove-lead, or --rename")]
    NoTeamChange,
    #[error("{name} can't go into {into}, which is it, or is below it")]
    IntoItself { name: String, into: String },
    #[error("{} below {name}; remove or rename {} first, or merge them with --into", are(.below), if .below.len() == 1 { "it" } else { "them" })]
    TeamsBelow { name: String, below: Vec<String> },
    #[error("{name} still has {}; give them to another first, or merge it into one with --into", some(.items))]
    TeamHasItems { name: String, items: Vec<String> },
    #[error("{0}")]
    TeamsFile(String),
    /// Someone else's, or being worked on in another worktree.
    #[error("{id} {why}; to start it all the same: {NAME} status in-progress --force {id}")]
    Taken { id: ItemId, why: String },
    #[error("can't tell what's under way in this clone's other worktrees: {0}")]
    Worktrees(#[source] crate::git::GitError),
    #[error(transparent)]
    Doc(#[from] DocError),
    #[error(transparent)]
    Bulk(#[from] BulkError),
    #[error(transparent)]
    Change(#[from] ChangeError),
    #[error(transparent)]
    Lock(#[from] crate::storage::lock::LockError),
}

/// The words in what's typed where there may be several: ids, labels, handles.
pub fn words(typed: &str) -> Vec<String> {
    typed
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

type Result<T, E = EditError> = std::result::Result<T, E>;

/// How to end what's waited for besides items.
fn ends(id: &ItemId, events: &usize, links: &usize, holds: &usize) -> String {
    let said = |n: &usize, option: &str, when: &str| {
        let which = if *n > 1 { " '…'" } else { "" };
        (*n > 0).then(|| format!("\n  {when}: {NAME} unrequire {id} {option}{which}"))
    };
    [
        said(events, "--event", "once it has happened"),
        said(links, "--link", "once what's there is done"),
        said(holds, "--hold", "to lift the hold"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn others(there: &[String]) -> String {
    if there.is_empty() {
        String::new()
    } else {
        format!("; it waits for {}", some(there))
    }
}

fn are(names: &[String]) -> String {
    format!("{} {}", some(names), if names.len() == 1 { "is" } else { "are" })
}

/// The first few, and how many more.
fn some(names: &[String]) -> String {
    const MOST: usize = 5;
    let more = if names.len() > MOST {
        format!(", and {} more", names.len() - MOST)
    } else {
        String::new()
    };
    names
        .iter()
        .take(MOST)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ")
        + &more
}

/// The item for an id as someone typed it: any case, the prefix's hyphen or not.
pub fn item<'p>(plan: &'p Plan, typed: &str) -> Result<&'p Item> {
    if let Some((id, _)) = plan.ids.split_name(typed) {
        let there = plan.get(id);
        if let Some(item) = there.filter(|i| i.name() == typed) {
            return Ok(item);
        }
        let other = there.map(|i| format!("{id} is another item now: {}", i.title));
        let moved = plan
            .find_renumbered(typed, None)
            .map(|i| format!("this one may be {} now", i.id));
        return Err(EditError::Elsewhere {
            name: typed.to_owned(),
            now: other.into_iter().chain(moved).collect(),
        });
    }
    let id = plan.canonical(typed).unwrap_or_else(|| ItemId::from(typed));
    match plan.get(&id) {
        Some(item) => Ok(item),
        None if plan.archived().contains_key(&id) => Err(EditError::Archived(id)),
        None => Err(EditError::NoItem(typed.to_owned())),
    }
}

fn unique<T: PartialEq>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut out = Vec::new();
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

fn doc_of(plan: &Plan, item: &Item) -> Result<Doc> {
    Ok(Doc::load(&*plan.storage, &item.place)?)
}

/// `doc_of`, to change a part of: not one that a merge stopped in, since what's changed may be on either side.
fn doc_to_change(plan: &Plan, item: &Item) -> Result<Doc> {
    if let Some(why) = plan.conflict(item) {
        return Err(EditError::Conflicted {
            id: item.id.clone(),
            why: why.to_owned(),
        });
    }
    doc_of(plan, item)
}

/// What each requirement's link says, relative to the file it's written in: the file name in the same
/// bucket, `../0A4/...` in another.
fn links(plan: &Plan, ids: &[String], place: &str) -> Vec<Link> {
    let from = place.rsplit_once('/').map_or("", |(directory, _)| directory);
    let link = |i: &Item| Link {
        id: i.id.to_string(),
        title: i.title.clone(),
        path: relative(&i.place, from),
    };
    ids.iter().filter_map(|id| plan.get(id)).map(link).collect()
}

fn set_requires(plan: &Plan, doc: &mut Doc, ids: Vec<String>) {
    let links = links(plan, &ids, &doc.place);
    doc.set(Entry::Requires(ids));
    doc.set_requires_item(&links);
}

/// What an item requires once these are the ids in it, to say so.
fn requires_now(plan: &Plan, item: &Item, ids: &[String]) -> String {
    let all: Vec<String> = ids
        .iter()
        .cloned()
        .chain(plan.waits(item).map(|w| plan.said(w)))
        .collect();
    match all.as_slice() {
        [] => format!("{}: requires nothing", item.id),
        all => format!("{}: now requires {}", item.id, all.join(", ")),
    }
}

/// Bring the parts of the body that are derived from the frontmatter back in step: the `# id: title`
/// heading and the `- Requires:` item. Whoever edits a body never has to maintain either.
fn resync(plan: &Plan, doc: &mut Doc) {
    doc.sync_heading();
    let ids = doc.list(Field::Requires);
    // If one isn't there, `requires` itself is wrong, and the check that follows will say so.
    if ids.iter().all(|i| plan.get(i).is_some()) {
        let links = links(plan, &ids, &doc.place);
        doc.set_requires_item(&links);
    }
}

/// Several changes as one: all are made and checked at once, or none is.
pub(crate) fn together(changes: Vec<Change>) -> Result<Change> {
    let mut out = Change::default();
    let (mut summaries, mut hints) = (Vec::new(), Vec::new());
    for change in changes {
        for (place, file) in change.files {
            if out.files.insert(place, file).is_some() {
                return Err(EditError::SameFile);
            }
        }
        summaries.push(change.summary);
        hints.extend(change.hint);
    }
    out.summary = summaries.join("\n");
    out.hint = (!hints.is_empty()).then(|| hints.join("\n"));
    Ok(out)
}
