//! Everything that can be asked of a plan that changes it.
//!
//! The command line and the terminal UI each make a `Request` from what someone typed, as it was typed,
//! and `Workspace::ask` does the rest: what the words mean, which items they name, the checks and the
//! writing. So neither can read a date, a person or an estimate in a way of its own, or leave a check
//! out. What can't be decided without a person comes back as a `Question`, with nothing written.

use std::borrow::Cow;

use thiserror::Error;

use crate::{
    change::archive::{self, ArchiveError, Moved},
    change::bulk::BulkError,
    change::edit,
    change::ops::{self, EditError, NewEstimate, NewItem, NewPeople, NewWait, Part, TeamChange, words},
    change::renumber::{self, Move, RenumberError, Renumbering},
    change::workspace::{Made, Workspace},
    change::{Change, ChangeError},
    format::characters::is_line_end,
    format::item::{ItemId, Role, Status},
    format::wait::WaitKind,
    history::worktrees,
    people::{Days, Person},
    plan::query::{Query, QueryError},
    plan::report::Problem,
    plan::{Item, Plan},
    storage::LockError,
    text,
};

/// Text as it was typed: borrowed from whoever typed it, or owned where a request has to be kept, as the
/// terminal UI keeps one while it asks a question.
pub type Input<'a> = Cow<'a, str>;

/// Which items to change.
#[derive(Debug, Clone)]
pub enum Items<'a> {
    /// Ids, however they're typed, or the names of items' files.
    Named(Cow<'a, [String]>),
    /// Those a search finds. Unless it's `agreed`, whoever typed it is asked first.
    Matching { query: Input<'a>, agreed: bool },
}

/// By its file: what someone has in front of them may get another id meanwhile, and its id another item.
impl From<&Item> for Items<'static> {
    fn from(item: &Item) -> Items<'static> {
        Items::Named(Cow::Owned(vec![item.name().to_owned()]))
    }
}

/// Who has an item once it's in progress.
#[derive(Debug, Clone, Default)]
pub enum Assign<'a> {
    /// Whoever is starting it, if nobody has it.
    #[default]
    Starter,
    /// These, whoever had it.
    Only(Input<'a>),
    /// Whoever has it now, or nobody.
    AsItIs,
}

/// What can be done to any number of items at once.
#[derive(Debug, Clone)]
pub enum ItemChange<'a> {
    /// `answers`: what was decided, for each decision being finished that needs it.
    /// `on`: the day it happened, if not today.
    /// `assign`: who has what's put in progress.
    Status {
        status: Input<'a>,
        cascade: bool,
        answers: Vec<(String, String)>,
        on: Option<Input<'a>>,
        assign: Assign<'a>,
        /// Start them even if someone else has them, or another worktree does.
        force: bool,
    },
    /// Hand them to whoever has the next part.
    HandOff {
        to: Input<'a>,
        why: Option<Input<'a>>,
        /// What they have to do, if that isn't what the estimate has left.
        remaining: Option<Input<'a>>,
        /// The day it happened, if not today.
        on: Option<Input<'a>>,
    },
    Drop {
        reason: Input<'a>,
    },
    /// Drop them as saying again what another item does, which whatever required them then requires.
    Duplicate {
        of: Input<'a>,
    },
    Require {
        on: Input<'a>,
    },
    Unrequire {
        on: Input<'a>,
    },
    /// Wait for an event or for what's at an address, or put on hold; or change the rest of one that's there.
    Wait(NewWait),
    /// An event has happened, what's at an address is done, or a hold is lifted. With no text, the only one of its kind.
    EndWait {
        kind: WaitKind,
        text: Input<'a>,
    },
    /// Under another item, or at the top.
    Move {
        under: Option<Input<'a>>,
    },
    Estimate {
        total: Option<Input<'a>>,
        remaining: Option<Input<'a>>,
    },
    /// None: none.
    Impact {
        impact: Option<Input<'a>>,
    },
    /// None: no date.
    Due {
        date: Option<Input<'a>>,
    },
    /// Either may be empty, for none. `swap`: a label added from a group takes the place of the one the
    /// item has from it, which is refused otherwise.
    Labels {
        add: Input<'a>,
        remove: Input<'a>,
        swap: bool,
    },
    /// None: nobody.
    Owner {
        who: Option<Input<'a>>,
    },
    People {
        role: Role,
        who: Who<'a>,
    },
    /// Which teams have it: names of teams, where the others have handles.
    Teams(Who<'a>),
}

impl<'a> ItemChange<'a> {
    pub fn to(self, items: Items<'a>) -> Request<'a> {
        Request::Each { items, change: self }
    }
}

#[derive(Debug, Clone)]
pub enum Request<'a> {
    /// Any number, in one change.
    New(Cow<'a, [NewItem]>),
    /// The same change to each of some items, as one.
    Each {
        items: Items<'a>,
        change: ItemChange<'a>,
    },
    /// `was`: the title that whoever typed this one was shown, if they were. `links`: whether links that show
    /// the old title are to show the new one. None asks, if there are any.
    Title {
        item: Input<'a>,
        title: Input<'a>,
        was: Option<Input<'a>>,
        links: Option<bool>,
    },
    /// `was`: what someone's editor was given of that part, if it was. What has changed since is kept.
    Write {
        item: Input<'a>,
        part: Part,
        text: Input<'a>,
        was: Option<Input<'a>>,
        create: bool,
    },
    /// None: every item that can go.
    Archive(Option<Input<'a>>),
    Unarchive(Input<'a>),
    Renumber {
        items: Input<'a>,
        to: Option<Input<'a>>,
    },
    SavePerson {
        person: Box<Person>,
        was: Option<Box<Person>>,
    },
    Away {
        who: Input<'a>,
        days: Vec<Days>,
        /// They're there then after all.
        back: bool,
    },
    RemovePerson(Input<'a>),
    Team(TeamChange),
}

/// Handles, as they're typed.
#[derive(Debug, Clone)]
pub enum Who<'a> {
    Nobody,
    Only(Input<'a>),
    /// Either may be empty, for none.
    Change {
        add: Input<'a>,
        remove: Input<'a>,
    },
}

impl Who<'_> {
    fn named(&self) -> NewPeople {
        match self {
            Who::Nobody => NewPeople::Replace(Vec::new()),
            Who::Only(who) => NewPeople::Replace(words(who)),
            Who::Change { add, remove } => NewPeople::Change {
                add: words(add),
                remove: words(remove),
            },
        }
    }
}

/// What has to be known first. Ask it, then ask for the same again with the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// Whether to change these, which a search found: the names of their files.
    These(Vec<String>),
    /// What was decided, for each of these decisions.
    Answers(Vec<ItemId>),
    /// Whether the links in these, which show the old title, are to show the new one.
    Links(Vec<ItemId>),
    /// What was edited has changed meanwhile, in the same places. `both` has the two versions marked, to
    /// choose between; whatever is written next is an edit of `theirs`, which is what's there now.
    Versions { both: String, theirs: String },
}

#[derive(Debug)]
pub enum Reply {
    Done(Done),
    Question(Question),
}

/// What was done; or what would be, if it was only supposed.
#[derive(Debug, Default)]
pub struct Done {
    pub change: Change,
    /// Warnings that the plan didn't have before.
    pub warnings: Vec<Problem>,
    /// Items that went to the archive or came from it.
    pub moved: Vec<ItemId>,
    /// Items with new ids.
    pub renumbered: Vec<Move>,
    /// Items whose links still show an old title.
    pub left: Vec<ItemId>,
    /// What's left for someone to look at.
    pub notes: Vec<String>,
}

/// Why a request was refused. The message is for whoever made it.
#[derive(Debug, Error)]
pub enum Refused {
    #[error(transparent)]
    Edit(#[from] EditError),
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error(transparent)]
    Renumber(#[from] RenumberError),
    #[error("{source}")]
    Query { query: String, source: QueryError },
    #[error("nothing matches {0}")]
    NothingMatches(String),
    #[error("name an item, or several")]
    NoItems,
    #[error("say what is required")]
    NoRequirement,
    #[error("no status {0}{close} (there: {there}; to drop an item, use drop)", close = close_to(.0), there = settable().join(", "))]
    NoStatus(String),
    #[error("only finishing items takes {0}")]
    NotFinishing(&'static str),
    #[error("two versions are still marked in the text; keep what you want, and take the markers out")]
    Marked,
    /// What's finished, and what needs it, can't be told from a broken plan.
    #[error("the plan has {}; fix {} first", text::count(.0.len(), "error"), if .0.len() == 1 { "it" } else { "them" })]
    Broken(Vec<Problem>),
}

impl From<ChangeError> for Refused {
    fn from(why: ChangeError) -> Refused {
        Refused::Edit(why.into())
    }
}

impl From<BulkError> for Refused {
    fn from(why: BulkError) -> Refused {
        Refused::Edit(why.into())
    }
}

fn settable() -> Vec<&'static str> {
    Status::WORDS
        .iter()
        .copied()
        .filter(|w| *w != Status::Dropped.word())
        .collect()
}

fn close_to(word: &str) -> String {
    text::closest(word, &settable())
        .map(|c| format!("; maybe you meant {c}?"))
        .unwrap_or_default()
}

/// Why there's no change to make, or not yet.
enum Stop {
    Ask(Question),
    Refuse(Refused),
}

impl<E: Into<Refused>> From<E> for Stop {
    fn from(why: E) -> Stop {
        Stop::Refuse(why.into())
    }
}

impl From<LockError> for Refused {
    fn from(why: LockError) -> Refused {
        Refused::Edit(why.into())
    }
}

type Worked<T> = Result<T, Stop>;

impl Items<'_> {
    /// The items, each once.
    fn find<'p>(&self, plan: &'p Plan) -> Worked<Vec<&'p Item>> {
        match self {
            Items::Named(names) if names.is_empty() => Err(Refused::NoItems.into()),
            Items::Named(names) => {
                let mut out: Vec<&Item> = Vec::new();
                for name in names.iter() {
                    let item = ops::item(plan, name)?;
                    if !out.iter().any(|i| i.row == item.row) {
                        out.push(item);
                    }
                }
                Ok(out)
            }
            Items::Matching { query, agreed } => {
                let failed = |source: QueryError| Refused::Query {
                    query: query.to_string(),
                    source,
                };
                let read: Query = query.parse().map_err(failed)?;
                read.check(plan).map_err(failed)?;
                if read.asks_whats_ready() {
                    plan.begun_on_branches();
                }
                let matcher = read.matcher(plan);
                let found: Vec<&Item> = plan.items().filter(|i| matcher.matches(i)).collect();
                match (found.is_empty(), agreed) {
                    (true, _) => Err(Refused::NothingMatches(query.to_string()).into()),
                    (false, false) => Err(Stop::Ask(Question::These(
                        found.iter().map(|i| i.name().to_owned()).collect(),
                    ))),
                    (false, true) => Ok(found),
                }
            }
        }
    }
}

fn required(on: &str) -> Worked<Vec<String>> {
    let targets = words(on);
    if targets.is_empty() {
        Err(Refused::NoRequirement.into())
    } else {
        Ok(targets)
    }
}

fn status(
    plan: &Plan,
    items: &[&Item],
    typed: &str,
    cascade: bool,
    answers: &[(String, String)],
    on: Option<&str>,
    assign: &Assign<'_>,
) -> Worked<Change> {
    let status = Status::parse(typed.trim())
        .filter(|s| *s != Status::Dropped)
        .ok_or_else(|| Refused::NoStatus(typed.to_owned()))?;
    if status == Status::HandedOff && !cascade && answers.is_empty() {
        let Assign::Only(to) = assign else {
            return Err(EditError::HandedToNobody.into());
        };
        return hand_off(plan, items, to, None, None, on);
    }
    let on = day(on)?;
    if status != Status::Done {
        if cascade || !answers.is_empty() {
            return Err(Refused::NotFinishing(if cascade {
                "everything under them along"
            } else {
                "an answer"
            })
            .into());
        }
        let wanted: Vec<(&Item, Status)> = items.iter().map(|i| (*i, status)).collect();
        let starting = status == Status::InProgress && items.iter().any(|i| ops::is_free(plan, i));
        // Where nobody is in people.yml, nobody can have it, and that's no news.
        let has_people = plan.people.as_ref().is_some_and(|p| !p.is_empty());
        let mut hint = None;
        let taken = match assign {
            Assign::Only(who) => ops::Taken::Only(ops::workers_named(plan, &words(who))?),
            Assign::Starter if starting && has_people => match plan.me() {
                Ok(me) if plan.is_gone(&me) => {
                    hint = Some(format!("assigned to nobody: people.yml says {me} has left"));
                    ops::Taken::AsItIs
                }
                Ok(me) => ops::Taken::IfFree(me),
                Err(why) => {
                    hint = Some(format!("assigned to nobody: {why}"));
                    ops::Taken::AsItIs
                }
            },
            _ => ops::Taken::AsItIs,
        };
        let mut change = ops::set_statuses(plan, &wanted, &[], on, &taken)?;
        // Someone who starts what another is at should know it, as nothing else changes.
        let me = plan.me().ok().filter(|_| matches!(assign, Assign::Starter));
        let others = me.iter().flat_map(|me| {
            let begun = items
                .iter()
                .filter(|i| status == Status::InProgress && i.status.is_under_way());
            let having = begun.map(|i| (i, plan.doing(i)));
            let theirs = having.filter(move |(_, who)| !who.is_empty() && !who.contains(&me));
            theirs.map(|(i, who)| {
                let has = if who.len() == 1 { "has" } else { "have" };
                let who = text::join(who, ", ");
                if i.status == Status::HandedOff {
                    return format!("{} was handed to {who}, who still {has} it", i.id);
                }
                format!("{} is in progress already: {who} {has} it", i.id)
            })
        });
        let hints: Vec<String> = hint.into_iter().chain(others).chain(change.hint).collect();
        change.hint = (!hints.is_empty()).then(|| text::join(&hints, "\n"));
        return Ok(change);
    }
    let said = answers
        .iter()
        .map(|(id, answer)| Ok((ops::item(plan, id)?, answer.as_str())))
        .collect::<Result<Vec<_>, EditError>>()?;
    match ops::finish(plan, items, cascade, &said, on) {
        Err(EditError::Unanswered(decisions)) => Err(Stop::Ask(Question::Answers(decisions))),
        other => Ok(other?),
    }
}

fn day(typed: Option<&str>) -> Result<Option<jiff::civil::Date>, EditError> {
    let day = typed
        .map(|on| crate::format::units::parse_date(on.trim()))
        .transpose()?;
    Ok(day)
}

fn hand_off(
    plan: &Plan,
    items: &[&Item],
    to: &str,
    why: Option<&str>,
    remaining: Option<&str>,
    on: Option<&str>,
) -> Worked<Change> {
    let to = ops::workers_named(plan, &words(to))?;
    let said = ops::HandOff {
        why,
        remaining,
        on: day(on)?,
        by: plan.me().ok(),
    };
    let each = items.iter().map(|i| ops::hand_off(plan, i, &to, &said));
    Ok(ops::together(each.collect::<Result<Vec<_>, _>>()?)?)
}

fn write(plan: &Plan, item: &str, part: &Part, text: &str, was: Option<&str>, create: bool) -> Worked<Change> {
    let item = ops::item(plan, item)?;
    let Some(was) = was else {
        return Ok(ops::write(plan, item, part, text, create)?);
    };
    if edit::is_marked(text) {
        return Err(Refused::Marked.into());
    }
    let now = ops::text_of(plan, item, part)?;
    let mut merged = "";
    let mut text = text.to_owned();
    if now != was {
        if *part != Part::File {
            text = format!("{}\n", text.trim_matches('\n')); // as `text_of` gives the others
        }
        let crate::change::three_way::MergedText { text: both, clean } = edit::merge(was, &text, &now);
        if !clean {
            return Err(Stop::Ask(Question::Versions { both, theirs: now }));
        }
        (text, merged) = (both, ", and merged with changes made on disk meanwhile");
    }
    let mut change = ops::write(plan, item, part, &text, create)?;
    change.summary += merged;
    Ok(change)
}

/// The same change to each item, as one.
fn each(plan: &Plan, items: &[&Item], change: &ItemChange<'_>) -> Worked<Change> {
    let to_each = |change: &dyn Fn(&Item) -> Result<Change, EditError>| -> Worked<Change> {
        let changes = items.iter().map(|i| change(i)).collect::<Result<Vec<_>, _>>()?;
        Ok(ops::together(changes)?)
    };
    match change {
        ItemChange::Status {
            status: word,
            cascade,
            answers,
            on,
            assign,
            force,
        } => {
            if !force && Status::parse(word.trim()) == Some(Status::InProgress) {
                // Who's named is meant to have it, whoever did.
                let me = plan.me().ok().filter(|_| matches!(assign, Assign::Starter));
                ops::check_free(plan, items, me.as_ref())?;
                let who = match assign {
                    Assign::Only(who) => ops::workers_named(plan, &words(who))?,
                    _ => plan.me().ok().into_iter().collect(),
                };
                ops::check_not_begun(plan, items, &who)?;
            }
            status(plan, items, word, *cascade, answers, on.as_deref(), assign)
        }
        ItemChange::HandOff { to, why, remaining, on } => {
            hand_off(plan, items, to, why.as_deref(), remaining.as_deref(), on.as_deref())
        }
        ItemChange::Drop { reason } => to_each(&|i| ops::drop_item(plan, i, reason, items)),
        ItemChange::Duplicate { of } => Ok(ops::drop_duplicates(plan, items, ops::item(plan, of)?)?),
        ItemChange::Require { on } => {
            let on = required(on)?
                .iter()
                .map(|t| ops::item(plan, t))
                .collect::<Result<Vec<_>, _>>()?;
            to_each(&|i| ops::require(plan, i, &on))
        }
        ItemChange::Unrequire { on } => {
            let on = required(on)?;
            to_each(&|i| ops::unrequire(plan, i, &on))
        }
        ItemChange::Wait(new) => to_each(&|i| ops::wait_for(plan, i, new)),
        ItemChange::EndWait { kind, text } => to_each(&|i| ops::end_wait(plan, i, *kind, text)),
        ItemChange::Move { under } => {
            let under = under.as_deref().map(|u| ops::item(plan, u)).transpose()?;
            to_each(&|i| ops::move_under(plan, i, under))
        }
        ItemChange::Estimate { total, remaining } => {
            let new = NewEstimate::typed(total.as_deref(), remaining.as_deref())?;
            to_each(&|i| ops::estimate(plan, i, &new))
        }
        ItemChange::Impact { impact } => to_each(&|i| ops::set_impact(plan, i, impact.as_deref())),
        ItemChange::Due { date } => to_each(&|i| ops::set_due(plan, i, date.as_deref())),
        ItemChange::Labels { add, remove, swap } => {
            if [add, remove].iter().any(|typed| typed.trim().contains(is_line_end)) {
                return Err(EditError::Label(
                    "labels are typed on one line, with spaces or commas between them".to_owned(),
                )
                .into());
            }
            let (add, remove) = (words(add), words(remove));
            to_each(&|i| ops::labels(plan, i, &add, &remove, *swap))
        }
        ItemChange::Owner { who } => to_each(&|i| ops::set_owner(plan, i, who.as_deref())),
        ItemChange::People { role, who } => {
            let new = who.named();
            to_each(&|i| ops::set_people(plan, i, *role, &new))
        }
        ItemChange::Teams(who) => {
            let new = who.named();
            to_each(&|i| ops::set_teams(plan, i, &new))
        }
    }
}

/// What a request comes to, on a plan as it is. `done` takes what there is to say of it besides.
fn work_out(plan: &Plan, request: &Request<'_>, done: &mut Done) -> Worked<Change> {
    let mut moved = |found: Moved| {
        let links = found
            .linked_from
            .iter()
            .map(|p| format!("{p}: links to a file that moved"));
        let reopened = found
            .reopened
            .iter()
            .map(|id| format!("{id}: in progress again, as something under it is open"));
        (done.moved, done.notes) = (found.items, reopened.chain(links).collect());
        found.change
    };
    match request {
        Request::New(new) => Ok(ops::new_items(plan, new)?),
        Request::Each { items, change } => each(plan, &items.find(plan)?, change),
        Request::Title {
            item,
            title,
            was,
            links,
        } => {
            let item = ops::item(plan, item)?;
            if was.as_ref().is_some_and(|was| *was != item.title) {
                return Err(EditError::TitleChanged {
                    id: item.id.clone(),
                    now: item.title.clone(),
                }
                .into());
            }
            let change = ops::retitle(plan, item, title, links.unwrap_or_default())?; // refused first, if it's to be
            if *links == Some(true) || change.is_empty() {
                return Ok(change);
            }
            let left: Vec<ItemId> = ops::stale_link_labels(plan, item)
                .iter()
                .map(|i| i.id.clone())
                .collect();
            if links.is_none() && !left.is_empty() {
                return Err(Stop::Ask(Question::Links(left)));
            }
            done.left = left;
            Ok(change)
        }
        Request::Write {
            item,
            part,
            text,
            was,
            create,
        } => write(plan, item, part, text, was.as_deref(), *create),
        Request::Archive(items) => {
            let errors = plan.load_errors();
            if !errors.is_empty() {
                return Err(Refused::Broken(errors).into());
            }
            let items = items.as_ref().map(|typed| words(typed));
            if items.as_ref().is_some_and(Vec::is_empty) {
                return Err(Refused::NoItems.into());
            }
            Ok(moved(archive::archive(plan, &items.unwrap_or_default())?))
        }
        Request::Unarchive(items) => match words(items) {
            none if none.is_empty() => Err(Refused::NoItems.into()),
            items => Ok(moved(archive::unarchive(plan, &items)?)),
        },
        Request::Renumber { items, to } => {
            let items = words(items);
            if items.is_empty() {
                return Err(Refused::NoItems.into());
            }
            let files = plan.storage.documents()?;
            let moves = renumber::moves_for(&files, &items, &plan.ids, to.as_deref(), plan.next_number())?;
            let (change, notes) = renumber::on_disk(plan, &Renumbering::new(&files, &moves, None))?;
            (done.renumbered, done.notes) = (moves, notes);
            Ok(change)
        }
        Request::SavePerson { person, was } => Ok(ops::save_person(plan, person, was.as_deref())?),
        Request::Away { who, days, back } => Ok(ops::set_away(plan, who, days, *back)?),
        Request::RemovePerson(who) => Ok(ops::remove_person(plan, who)?),
        Request::Team(change) => Ok(ops::change_team(plan, change)?),
    }
}

impl<'a> Request<'a> {
    /// The same, with someone's yes to what a search found: those, whatever it would find by now.
    pub fn agreed(mut self, found: Vec<String>) -> Request<'a> {
        if let Request::Each { items, .. } = &mut self {
            *items = Items::Named(Cow::Owned(found));
        }
        self
    }

    /// Whether it puts anything in progress.
    fn starts(&self) -> bool {
        matches!(self, Request::Each { change: ItemChange::Status { status, .. }, .. }
            if Status::parse(status.trim()) == Some(Status::InProgress))
    }

    /// The same, with what was decided.
    pub fn answered(mut self, said: impl IntoIterator<Item = (String, String)>) -> Request<'a> {
        if let Request::Each {
            change: ItemChange::Status { answers, .. },
            ..
        } = &mut self
        {
            answers.extend(said);
        }
        self
    }
}

impl Workspace {
    /// Do what's asked, or say what has to be known first.
    pub fn apply(&mut self, request: &Request) -> Result<Reply, Refused> {
        let mut done = Done::default();
        let mut turn = None; // kept until it's written
        let made = self.change(|plan| {
            if request.starts() {
                turn = worktrees::turn(&plan.root)?;
            }
            work_out(plan, request, &mut done)
        });
        drop(turn);
        replied(made, done)
    }

    /// Start the first of these that nobody has, here or in another worktree: which, and what was done. None if there's
    /// none. `choose` is given the plan as it is while it's held, so whoever else asks is given another.
    pub fn take(&mut self, choose: impl FnOnce(&Plan) -> Vec<ItemId>) -> Result<Option<(ItemId, Done)>, Refused> {
        let mut turn = None;
        let mut taken = None;
        let made = self.change(|plan| {
            turn = worktrees::turn(&plan.root)?;
            let me = plan.me().ok();
            for id in choose(plan) {
                let Some(item) = plan.get(&id).filter(|i| plan.is_anyones(i, me.as_ref())) else {
                    continue;
                };
                let free = ops::check_free(plan, &[item], me.as_ref());
                match free.and_then(|()| ops::check_not_begun(plan, &[item], me.as_slice())) {
                    Err(EditError::Taken { .. }) => continue,
                    other => other?,
                }
                taken = Some(id);
                let word = Status::InProgress.word();
                return status(plan, &[item], word, false, &[], None, &Assign::Starter);
            }
            Ok(Change::default())
        });
        drop(turn);
        match (replied(made, Done::default())?, taken) {
            (Reply::Done(done), Some(id)) => Ok(Some((id, done))),
            _ => Ok(None),
        }
    }

    /// What `apply` would do, with nothing written.
    pub fn preview(&self, request: &Request) -> Result<Reply, Refused> {
        let mut done = Done::default();
        let made = self.preview_change(|plan| work_out(plan, request, &mut done));
        replied(made, done)
    }
}

fn replied(made: Worked<Made>, done: Done) -> Result<Reply, Refused> {
    match made {
        Ok(Made { change, warnings }) => Ok(Reply::Done(Done {
            change,
            warnings,
            ..done
        })),
        Err(Stop::Ask(question)) => Ok(Reply::Question(question)),
        Err(Stop::Refuse(why)) => Err(why),
    }
}
