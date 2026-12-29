//! What every screen shares: the plan, what's shown of it, messages, changes and what's being worked out.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io,
    sync::Arc,
    time::{Duration, Instant},
};

use jiff::Timestamp;

use super::{
    canvas::{Canvas, Hit},
    edit_text::Copied,
    jobs::{Done, Found, Jobs, Work},
    keys::Key,
    theme::Theme,
};
use hark_core::{
    change::Change,
    change::branch::{ItemBranch, There},
    change::request::{Items, Refused, Reply, Request},
    change::tidy::{self, tidy},
    change::workspace::{Loaded, Workspace},
    config::{Setting, Workers},
    editor::{self, EditorError, Written},
    format::item::{Handle, ItemId},
    history::questions,
    keys::{Action, Keymap, Look},
    people::Unknown,
    plan::query::{Query, QueryError},
    plan::report::{Problem, Report},
    plan::shown::View,
    plan::work::AskedOnBranches,
    plan::{Begun, Item, Plan},
    teams::is_within,
    text,
};

/// A plan at least this big has what's worked out from all of it done in the background.
pub const BIG: usize = 500;
/// How long an edit waits for someone else's, with the screen still.
const EDIT_WAIT: Duration = Duration::from_secs(3);
const MOST_MESSAGES: usize = 500;
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// One of the things on screen, over those before it: the views, an item, a dialog.
pub trait Layer {
    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>);

    fn key(&mut self, state: &mut State, key: Key) -> Step;

    /// A click on something it drew; `double` if what was clicked was already chosen is for it to say.
    fn click(&mut self, _core: &mut State, _hit: &Hit) -> Step {
        Step::Stay
    }

    fn wheel(&mut self, _core: &mut State, _down: bool, _at: Wheel) {}

    fn paste(&mut self, _core: &mut State, _text: &str) {}

    /// The plan, or what's shown of it, is another since this was last called. `top` if nothing is in
    /// front of it.
    fn refresh(&mut self, _core: &mut State, _top: bool) -> Step {
        Step::Stay
    }

    fn arrived(&mut self, _core: &mut State, _found: &Found) {}

    /// Something else to do every second or so.
    fn tick(&mut self, _core: &mut State) {}

    /// Whether nothing behind it shows.
    fn fills(&self) -> bool {
        false
    }

    /// Whether the keys that change an item work in it.
    fn edits(&self) -> bool {
        false
    }

    /// The item that they change.
    fn current(&self, _core: &State) -> Option<ItemId> {
        None
    }

    /// Whether it's the page of an item just made, so that another is more likely wanted beside it than under it.
    fn just_made(&self) -> bool {
        false
    }

    /// The item it's all about, if it's one item's page: undo there is for that item.
    fn page(&self) -> Option<ItemId> {
        None
    }

    /// Whether what's typed is text, so that no key means anything else.
    fn typing(&self) -> bool {
        false
    }

    /// Whether every key is its own, even the one that quits.
    fn masks(&self) -> bool {
        false
    }

    /// Whether it's one of the pages, of which only one is open at a time.
    fn is_page(&self) -> bool {
        false
    }

    /// Whether it has text that isn't saved, which quitting would lose.
    fn unsaved(&self) -> bool {
        false
    }
}

/// Where the mouse was when its wheel turned.
#[derive(Debug, Clone, Copy)]
pub struct Wheel {
    pub column: u16,
    /// In the right part of the screen: the third where screens have a list beside their text.
    pub right: bool,
}

/// What to do with a layer after it has dealt with something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Stay,
    Close,
    /// The key meant nothing to it.
    Pass,
}

/// What a layer asks of the app, done once it has finished.
pub enum Want {
    Open(Box<dyn Layer>),
    /// Back to the views.
    Home,
    /// Back to the page there is behind this, or else to the views.
    Behind,
    Edit(Outside),
    Screenshot,
}

/// A file to edit in the person's own editor, with the terminal given over to it.
#[derive(Debug, Clone)]
pub struct Outside {
    pub item: ItemId,
    /// The file's name: the id may be another item's by the time they're done.
    pub name: String,
    /// What the file held when they began.
    pub original: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageLevel {
    Information,
    Warning,
    Error,
}

impl MessageLevel {
    pub fn word(self) -> &'static str {
        match self {
            MessageLevel::Information => "information",
            MessageLevel::Warning => "warning",
            MessageLevel::Error => "error",
        }
    }

    /// How long it shows. An error stays until it's dismissed.
    fn lasts(self) -> Option<Duration> {
        match self {
            MessageLevel::Information => Some(Duration::from_secs(4)),
            MessageLevel::Warning => Some(Duration::from_secs(6)),
            MessageLevel::Error => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Message {
    pub at: Timestamp,
    pub severity: MessageLevel,
    pub text: String,
}

#[derive(Default)]
pub struct Messages {
    pub all: Vec<Message>,
    /// Those that came while an error was showing, and so never showed.
    pub unread: usize,
    showing: Option<(Message, Option<Instant>)>,
}

impl Messages {
    pub fn showing(&self) -> Option<&Message> {
        self.showing.as_ref().map(|(m, _)| m)
    }

    pub fn dismiss(&mut self) {
        self.showing = None;
    }

    /// Take away what has shown for long enough. Whether anything went.
    pub fn fade(&mut self, now: Instant) -> bool {
        let over = self
            .showing
            .as_ref()
            .and_then(|(_, until)| *until)
            .is_some_and(|until| until <= now);
        if over {
            self.showing = None;
        }
        over
    }

    /// One shows at a time, and a new one takes its place; but an error gives way only to another.
    fn say(&mut self, severity: MessageLevel, text: String) {
        let message = Message {
            at: Timestamp::now(),
            severity,
            text,
        };
        self.all.push(message.clone());
        let more = self.all.len().saturating_sub(MOST_MESSAGES);
        self.all.drain(..more);
        if severity != MessageLevel::Error && self.showing().is_some_and(|m| m.severity == MessageLevel::Error) {
            self.unread += 1;
            return;
        }
        self.showing = Some((message, severity.lasts().map(|d| Instant::now() + d)));
    }
}

/// An item that's open, and stays so while the plan changes: known by its file, since a merge may give it
/// another id, and its id to another item.
pub struct Opened {
    pub name: String,
    title: String,
}

impl Opened {
    pub fn new(item: &Item) -> Opened {
        Opened {
            name: item.name().to_owned(),
            title: item.title.clone(),
        }
    }

    /// What it is in this plan, where it had this id.
    pub fn now<'p>(&self, plan: &'p Plan, id: &ItemId) -> Option<&'p Item> {
        let there = plan.get(id);
        there
            .filter(|i| i.name() == self.name)
            .or_else(|| plan.find_renumbered(&self.name, Some(&self.title)))
            .or_else(|| there.filter(|i| i.title == self.title))
    }
}

/// Which items pass what's being looked at, but for whether they're finished.
#[derive(Default)]
struct Passing(Option<Vec<bool>>);

pub struct State {
    pub keymap: Keymap,
    pub theme: Theme,
    /// Only what's under this is shown.
    pub root: Option<ItemId>,
    /// Only what this team has is shown.
    pub team: Option<TeamAsked>,
    /// Which teams that is now.
    showing: Option<TeamsShown>,
    /// The search that every view filters by.
    pub query: String,
    /// What was last cut or copied in an editor, for the next one.
    pub copied: Copied,
    pub hide_done: bool,
    /// Whether a finished branch in the outline starts folded.
    pub fold_done: bool,
    /// How many people the Gantt chart was last told to use, if it was: else it's as the config says.
    pub told_workers: Option<Workers>,
    pub zoom: usize,
    pub messages: Messages,
    /// Warnings from git's history, once they're worked out.
    pub questions: Report,
    /// What branches had begun when that was, to say of items until it's looked at again.
    begun: Begun,
    /// How far a remote's main was ahead then: in commits, and in items.
    pub ahead: Option<(usize, usize)>,
    /// The questions that only branches ask, as of then.
    pub asked: Option<AskedOnBranches>,
    pub jobs: Jobs,
    pub commits: Commits,
    pub wants: Vec<Want>,
    pub quit: bool,
    /// Changes whenever what's shown may have.
    pub version: u64,
    /// Why the last change was refused.
    pub last_error: String,
    /// Opens a web page.
    pub browse: fn(&str) -> io::Result<()>,
    /// Puts text on the clipboard.
    pub copy: fn(&str) -> io::Result<()>,
    /// Has a text edited in the person's own editor.
    pub edit: fn(&str, &str, &str) -> Result<Written, EditorError>,
    frame: usize,
    passing: Passing,
    undoable: Vec<Did>,
    /// Which item the cursor was on when the commands were opened.
    on: Option<ItemId>,
    redoable: Vec<Did>,
    /// The item whose page the last edit was asked for on, if it was on one.
    page: Option<ItemId>,
    /// What holds the plan, and changes it.
    space: Workspace,
    /// Which of its plans is shown.
    shown: u64,
}

/// Whose work to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamAsked {
    /// Your teams', as you've chosen them.
    Yours,
    /// What a team has itself.
    Own(String),
    /// That, and what all below it have.
    Below(String),
}

/// The teams that are shown, by the names they have.
#[derive(Debug, Clone)]
pub struct TeamsShown {
    names: Vec<String>,
    below: bool,
    said: String,
}

impl TeamsShown {
    /// The teams that these are in a plan.
    pub fn view<'p>(&self, plan: &'p Plan) -> Option<View<'p>> {
        let teams = plan.teams.as_ref()?;
        let view = View {
            teams: self.names.iter().filter_map(|name| teams.get(name)).collect(),
            ..View::default()
        };
        Some(if self.below { view.with_all_in(plan) } else { view })
    }

    fn has(&self, plan: &Plan, item: &Item) -> bool {
        plan.teams_of(item)
            .teams
            .into_iter()
            .chain(plan.assigned_teams(item))
            .any(|has| {
                let mut names = self.names.iter();
                names.any(|name| has.name == *name || self.below && is_within(&has.name, name))
            })
    }
}

/// What git said of words that could be the hashes of commits.
#[derive(Debug, Default)]
pub struct Commits(HashMap<String, Option<String>>);

impl Commits {
    #[cfg(test)]
    pub fn of(known: &[(&str, Option<&str>)]) -> Commits {
        let known = known
            .iter()
            .map(|(word, sha)| ((*word).to_owned(), sha.map(str::to_owned)));
        Commits(known.collect())
    }

    fn learn(&mut self, found: Vec<(String, Option<String>)>) {
        self.0.extend(found);
    }

    /// Something was added to history: what wasn't a commit may be one now.
    pub fn ask_again(&mut self) {
        self.0.retain(|_, sha| sha.is_some());
    }

    pub fn called(&self, word: &str) -> Option<&str> {
        self.0.get(word)?.as_deref()
    }

    /// How many there are: no more, and nothing links to one that it didn't.
    pub fn many(&self) -> usize {
        self.0.values().flatten().count()
    }
}

/// A change made here, and the items whose pages can take it back: those it was asked of, what it made, and the
/// one it was asked for on. Not the others it had to touch, such as those that link to an item with a new title.
struct Did {
    change: Change,
    items: Vec<ItemId>,
}

impl State {
    /// The plan that's shown.
    pub fn plan(&self) -> &Arc<Plan> {
        self.space.plan()
    }

    pub fn new(read: Loaded, theme: Theme) -> State {
        let tidied = read.tidied;
        let space = Workspace::new(read, EDIT_WAIT);
        let plan = Arc::clone(space.plan());
        let shown = space.generation();
        let mut state = State {
            keymap: Keymap::configured(&plan.config),
            hide_done: plan.config.flag(Setting::TuiHideDone),
            fold_done: plan.config.flag(Setting::TuiFoldDone),
            told_workers: None,
            space,
            shown,
            theme,
            root: None,
            team: None,
            showing: None,
            query: String::new(),
            copied: Copied::default(),
            zoom: 2,
            messages: Messages::default(),
            questions: Report::default(),
            begun: Begun::new(),
            ahead: None,
            asked: None,
            jobs: Jobs::default(),
            commits: Commits::default(),
            wants: Vec::new(),
            quit: false,
            version: 1,
            last_error: String::new(),
            browse: hark_core::storage::platform::browse,
            copy: hark_core::storage::platform::copy,
            edit: editor::run,
            frame: 0,
            passing: Passing::default(),
            undoable: Vec::new(),
            on: None,
            redoable: Vec::new(),
            page: None,
        };
        for problem in state.keymap.problems(&state.plan().config) {
            state.say(MessageLevel::Warning, format!("Your config's {problem}."));
        }
        state.say_tidied(tidied);
        state.team = state.opening_team();
        state.look_back();
        state
    }

    /// The team in your config, if it can be shown in this plan. One setting is for every plan you have, so what isn't
    /// here at all is no mistake, but another name among this plan's teams may be.
    fn opening_team(&mut self) -> Option<TeamAsked> {
        let plan = Arc::clone(self.plan());
        let asked = plan.config.text(Setting::TuiOpeningTeam)?;
        let teams = plan.teams.as_ref().filter(|t| !t.is_empty())?;
        if asked == "mine" {
            let is_in_one = !plan.view_of(plan.me().ok().as_deref()).teams.is_empty();
            return is_in_one.then_some(TeamAsked::Yours);
        }
        let team = teams.named(asked);
        if team.is_none() {
            let name = Setting::TuiOpeningTeam.name();
            self.warn(format!(
                "{asked}, your {name}, isn't a team in this plan: showing everyone's."
            ));
        }
        Some(TeamAsked::Own(team?.name.clone()))
    }

    /// Files changed that nobody asked to change: they show in `git status`.
    fn say_tidied(&mut self, files: usize) {
        if let Some(said) = tidy::said(files) {
            self.tell(format!("hark {said}."));
        }
    }

    // -- what's said ---------------------------------------------------------------------------

    pub fn say(&mut self, severity: MessageLevel, text: impl Into<String>) {
        self.messages.say(severity, text.into());
    }

    pub fn tell(&mut self, text: impl Into<String>) {
        self.say(MessageLevel::Information, text);
    }

    pub fn warn(&mut self, text: impl Into<String>) {
        self.say(MessageLevel::Warning, text);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.say(MessageLevel::Error, text);
    }

    /// An action's key as the config writes it, for a sentence.
    pub fn key_named(&self, action: impl Into<Action>) -> String {
        self.keymap.key(action).map_or_else(String::new, |k| k.to_string())
    }

    /// The key an action has, as it's shown.
    pub fn key_for(&self, action: impl Into<Action>) -> String {
        super::keys::shown(self.keymap.key(action))
    }

    // -- what's shown --------------------------------------------------------------------------

    pub fn open(&mut self, layer: impl Layer + 'static) {
        self.wants.push(Want::Open(Box::new(layer)));
    }

    pub fn root_item(&self) -> Option<&Item> {
        self.root.as_ref().and_then(|r| self.plan().get(r))
    }

    pub fn workers(&self) -> Workers {
        self.told_workers.unwrap_or_else(|| self.plan().config.workers())
    }

    pub fn me(&self) -> Result<Handle, Unknown> {
        self.plan().me()
    }

    /// Whether an item passes the root and the search: finished or not.
    pub fn is_found(&self, item: &Item) -> bool {
        self.passing
            .0
            .as_ref()
            .is_none_or(|rows| rows.get(item.row.index()).copied().unwrap_or(false))
    }

    /// The rows that pass the root and the search, whichever teams are shown.
    pub fn found_in_any_team(&self) -> HashSet<hark_core::plan::Row> {
        let query = self.query.parse().ok();
        let passing = query.and_then(|query| found(self.plan(), self.root_item(), None, &query));
        let is_found = |i: &&Item| {
            let there = passing.as_ref().map(|rows| rows.get(i.row.index()).copied());
            there.is_none_or(|is| is.unwrap_or(false))
        };
        self.plan().items().filter(is_found).map(|i| i.row).collect()
    }

    /// Whether an item is to be shown.
    pub fn is_shown(&self, item: &Item) -> bool {
        (!self.hide_done || item.is_open()) && self.is_found(item)
    }

    pub fn shows_everything(&self) -> bool {
        !self.hide_done && self.passing.0.is_none()
    }

    /// Something that decides what's shown is another.
    pub fn reshow(&mut self) {
        self.version += 1;
        if self.root.as_ref().is_some_and(|r| self.plan().get(r).is_none()) {
            self.root = None;
        }
        self.find_team();
        self.passing = Passing(
            self.query
                .parse()
                .ok()
                .and_then(|query| found(self.plan(), self.root_item(), self.showing.as_ref(), &query)),
        );
    }

    /// Which teams are asked for, as the plan has them now.
    fn find_team(&mut self) {
        let Some(asked) = &self.team else {
            self.showing = None;
            return;
        };
        let plan = self.plan();
        let one = |name: &str, below| {
            let team = plan.teams.as_ref()?.named(name)?;
            let said = if below {
                format!("{} and below", team.name)
            } else {
                team.name.clone()
            };
            Some((vec![team.name.clone()], below, said))
        };
        let found = match asked {
            TeamAsked::Yours => {
                let view = plan.view_of(plan.me().ok().as_deref());
                let names: Vec<String> = view.teams.iter().map(|t| t.name.clone()).collect();
                let said = text::join(&names, ", ");
                let said = if view.chosen.is_empty() {
                    said
                } else {
                    format!("{said} (by teams show: {})", view.chosen)
                };
                (!names.is_empty()).then_some((names, false, said))
            }
            TeamAsked::Own(name) => one(name, false),
            TeamAsked::Below(name) => one(name, true),
        };
        let was = self.showing.take();
        self.showing = found.map(|(names, below, said)| TeamsShown { names, below, said });
        // By the name it has now, so that it's followed through the next renaming too.
        match (&mut self.team, &self.showing) {
            (Some(TeamAsked::Own(name) | TeamAsked::Below(name)), Some(showing)) => {
                showing.names.first().into_iter().for_each(|now| name.clone_from(now));
            }
            (_, None) => {
                self.team = None;
                let gone = was.map_or_else(String::new, |was| format!(": {} isn't there any more", was.said));
                self.warn(format!("No team is shown now, but every one{gone}."));
            }
            _ => {}
        }
    }

    /// The teams that are shown; None for everyone.
    pub fn view(&self) -> Option<View<'_>> {
        self.showing.as_ref()?.view(self.plan())
    }

    pub fn teams_shown(&self) -> Option<&TeamsShown> {
        self.showing.as_ref()
    }

    /// The team that's shown, in words.
    pub fn team_label(&self) -> Option<&str> {
        self.showing.as_ref().map(|s| s.said.as_str())
    }

    pub fn show_team(&mut self, team: Option<TeamAsked>) {
        self.team = team;
        self.wants.push(Want::Behind);
        self.reshow();
        let said = self.team_label().map(|said| format!("Showing team {said}."));
        if let Some(said) = said {
            self.tell(said);
        }
    }

    /// How many items a search would find, or None if that's being worked out, to arrive as
    /// `Found::Count`: one for words reads every file. An error for one that's wrong, or asks for what
    /// isn't there.
    pub fn count(&mut self, text: &str) -> Result<Option<usize>, QueryError> {
        let query = text.parse::<Query>()?;
        query.check(self.plan())?;
        let teams = self.showing.clone();
        let many = move |plan: &Plan, root: Option<&Item>, query: &Query| {
            found(plan, root, teams.as_ref(), query).map_or(plan.len(), |rows| rows.into_iter().filter(|r| *r).count())
        };
        if self.plan().len() < BIG || query.is_everything() {
            return Ok(Some(many(self.plan(), self.root_item(), &query)));
        }
        let (text, root) = (text.to_owned(), self.root.clone());
        self.spawn(Work::Count, move |plan| {
            let many = many(plan, root.as_ref().and_then(|r| plan.get(r)), &query);
            Found::Count { query: text, many }
        });
        Ok(None)
    }

    pub fn search_for(&mut self, query: &str) {
        self.query = query.trim().to_owned();
        self.reshow();
    }

    /// Add a term to the search, or take it out if it's there.
    pub fn toggle_term(&mut self, term: &str) {
        let words: Vec<&str> = self.query.split_whitespace().collect();
        if !words.contains(&term) {
            let query = format!("{} {term}", self.query);
            return self.search_for(&query);
        }
        let rest = text::join(words.into_iter().filter(|w| *w != term), " ");
        if rest.parse::<Query>().is_ok() {
            self.search_for(&rest);
        } else {
            let key = self.key_for(Look::Search);
            self.warn(format!(
                "{term} is inside a group; edit the search with {key} to remove it."
            ));
        }
    }

    pub fn root_label(&self) -> String {
        self.root_item()
            .map_or_else(|| "Whole plan".to_owned(), |i| format!("{} {}", i.id, i.title))
    }

    pub fn set_root(&mut self, id: Option<ItemId>) {
        if let Some(id) = id
            .as_ref()
            .filter(|i| self.plan().get(i).is_some_and(|i| !i.has_children()))
        {
            self.warn(format!("{id} has nothing under it to show."));
            return;
        }
        self.root = id;
        self.wants.push(Want::Behind);
        self.reshow();
        self.tell(format!("Showing {}.", self.root_label()));
    }

    // -- the background ------------------------------------------------------------------------

    pub fn spin(&mut self) {
        self.frame = (self.frame + 1) % SPINNER.len();
    }

    /// What turns while something is on its way; None when nothing is.
    pub fn spinner(&self, work: Work) -> Option<&'static str> {
        self.jobs
            .busy(work)
            .then(|| SPINNER.get(self.frame).copied().unwrap_or("…"))
    }

    /// Work something out from the plan in the background.
    pub fn spawn(&mut self, work: Work, task: impl FnOnce(&Plan) -> Found + Send + 'static) {
        let plan = Arc::clone(self.plan());
        self.jobs.start(work, &plan, {
            let plan = Arc::clone(&plan);
            move || task(&plan)
        });
    }

    /// Ask git which of these words, that could be the hashes of commits, are.
    pub fn look_up<'w>(&mut self, words: impl IntoIterator<Item = &'w str>) {
        let new = words.into_iter().filter(|w| !self.commits.0.contains_key(*w));
        let words: BTreeSet<String> = new.map(str::to_owned).collect();
        if words.is_empty() {
            return;
        }
        self.spawn(Work::Hashes, move |plan| {
            let asked: Vec<&str> = words.iter().map(String::as_str).collect();
            let found = plan.history.commits_called(&asked);
            Found::Hashes(words.into_iter().zip(found).collect())
        });
    }

    /// The warnings `check` takes from git. Until they arrive the last ones stand, so that the count
    /// doesn't flicker at every edit.
    fn look_back(&mut self) {
        self.plan().recall_begun(self.begun.clone());
        self.spawn(Work::Questions, |plan| {
            let found = questions::report(plan);
            plan.begun_on_branches(); // which each view says of an item, and draws only once it's here
            Found::Questions(found, plan.asked_on_branches(None))
        });
    }

    /// The system said that these files changed.
    pub fn heard(&mut self, changed: impl IntoIterator<Item = String>) {
        self.space.note_changed(changed);
        self.read_changes();
    }

    /// Read what changed on disk, in the background.
    pub fn read_changes(&mut self) {
        if self.jobs.busy(Work::Reading) {
            return;
        }
        let Some(changed) = self.space.take_changed() else {
            return;
        };
        self.spawn(Work::Reading, move |plan| {
            let mut read = Loaded::reread(plan, changed);
            read.tidied = tidy(&read.plan); // which is heard of in turn
            read.plan.full_report(); // which the screen asks for: better worked out here
            Found::Plan(Box::new(read))
        });
    }

    /// Look for what nobody said: another day, or what changed before anyone was listening.
    pub fn look_around(&mut self) {
        if !self.jobs.busy(Work::Reading) && self.space.is_behind() {
            self.heard([String::new()]);
        }
    }

    /// Take in what arrived, if it's for every screen. Gives back what's for one.
    pub fn arrived(&mut self, done: Done) -> Option<Found> {
        let current = Arc::ptr_eq(&done.plan, self.plan());
        if let Found::Plan(read) = &done.found {
            self.say_tidied(read.tidied);
        }
        match done.found {
            Found::Failed(why) => self.error(format!("{}.", hark_core::text::capitalized(&why))),
            Found::Plan(read) if current => {
                let other = read.plan.config.other_format.as_ref().map(ToString::to_string);
                self.space.replace_plan(*read);
                self.show_plan();
                other.into_iter().for_each(|why| self.error(why));
            }
            // An edit here has put a newer one up meanwhile: that one, with everything read again.
            Found::Plan(_) => self.space.note_changed([String::new()]),
            Found::Hashes(found) => self.commits.learn(found),
            Found::Questions(found, asked) if current => {
                self.questions = found;
                self.asked = asked;
                let begun = self.plan().begun_on_branches().clone();
                let is_news = begun != self.begun;
                self.begun = begun;
                let ahead = self.plan().branches().and_then(|b| b.ahead.as_ref());
                self.ahead = ahead.map(|a| (a.commits, a.items));
                if is_news && self.query.parse::<Query>().is_ok_and(|q| q.asks_whats_ready()) {
                    self.reshow();
                }
            }
            found @ Found::Archivable(_) => return Some(found),
            found if current => return Some(found),
            _ => {}
        }
        None
    }

    /// Show the plan that the workspace has now, if it's another.
    fn show_plan(&mut self) {
        if let Some(undone) = self.space.take_undone() {
            self.warn(undone);
        }
        if self.shown != self.space.generation() {
            self.shown = self.space.generation();
            self.reshow();
            self.look_back();
        }
    }

    // -- changing ------------------------------------------------------------------------------

    /// Ask for a change and show the plan after it, with what came of it left to the caller to say.
    pub fn apply_without_undo(&mut self, request: &Request) -> Result<Reply, Refused> {
        let reply = self.space.apply(request);
        self.show_plan();
        reply
    }

    /// What a request would do, with nothing written.
    pub fn preview(&self, request: &Request) -> Result<Reply, Refused> {
        self.space.preview(request)
    }

    /// Ask for a change, and say what it did, or why it was refused. What it has to know first is for the
    /// caller to ask.
    pub fn apply(&mut self, request: &Request) -> Option<Reply> {
        self.try_apply(request)
            .map_err(|why| self.error(format!("Not changed: {why}")))
            .ok()
    }

    /// `apply`, with a refusal left to the caller to say.
    pub fn try_apply(&mut self, request: &Request) -> Result<Reply, String> {
        let reply = self.apply_without_undo(request).map_err(|why| {
            self.last_error = why.to_string();
            self.last_error.clone()
        })?;
        if let Reply::Done(done) = &reply {
            self.did(request, done.change.clone(), &done.warnings);
        }
        Ok(reply)
    }

    /// Say what a change did, and keep it to be undone.
    fn did(&mut self, request: &Request, change: Change, warnings: &[Problem]) {
        if change.is_empty() {
            return self.tell("No change.");
        }
        let severity = if warnings.is_empty() {
            MessageLevel::Information
        } else {
            MessageLevel::Warning
        };
        let said = [change.summary.clone()]
            .into_iter()
            .chain(change.hint.clone())
            .chain(warnings.iter().map(ToString::to_string));
        self.say(severity, text::join(said, "\n"));
        let named = named(request);
        let items = self
            .plan()
            .in_order()
            .filter(|i| named.contains(&i.name()))
            .map(|i| i.id.clone());
        let mut items: Vec<ItemId> = items.chain(change.created.iter().cloned()).collect();
        if matches!(request, Request::New(_)) {
            items.extend(self.page.clone());
        }
        self.undoable.push(Did { change, items });
        self.redoable.clear();
    }

    /// On an item's page, only what was done to that item.
    pub fn undo(&mut self) {
        self.step(true);
    }

    pub fn redo(&mut self) {
        self.step(false);
    }

    /// The item that a command is about, if it's about one.
    pub fn on_item(&mut self, item: Option<ItemId>) {
        self.on = item;
    }

    pub fn about(&self) -> Option<ItemId> {
        self.on.clone()
    }

    /// Edits are asked for on this item's page now, or on none.
    pub fn on_page(&mut self, page: Option<ItemId>) {
        self.page = page;
    }

    /// Go to an item's branch, and claim the item if that's a new one. The files change under what's shown, so an edit
    /// from before can't be undone after.
    pub fn go_to(&mut self, branch: &ItemBranch, force: bool) {
        if let Err(why) = branch.switch(&self.plan().root) {
            return self.error(format!(
                "{}.",
                text::capitalized(&why.to_string()).trim_end_matches('.')
            ));
        }
        self.undoable.clear();
        self.redoable.clear();
        self.space.reload();
        let mut said = vec![format!("You're on {}.", branch.name)];
        let claimed = match branch.there {
            There::No => Some(branch.claim(&mut self.space, force)),
            There::Here | There::Pushed => None,
        };
        self.show_plan();
        match claimed {
            None => {}
            Some(Err(why)) => return self.error(format!("{}.", text::capitalized(&why.to_string()))),
            Some(Ok(claimed)) => {
                let all = claimed.said.into_iter().chain(claimed.waits).chain(claimed.unassigned);
                said.extend(all.map(|line| format!("{}.", text::capitalized(line.trim_end_matches('.')))));
            }
        }
        self.tell(text::join(said, "\n"));
    }

    /// Take the last edit back, or make it again: only those made here.
    fn step(&mut self, back: bool) {
        let (word, did) = if back { ("undo", "Undid") } else { ("redo", "Redid") };
        let page = self.page.clone();
        let here = |did: &Did| page.as_ref().is_none_or(|p| did.items.contains(p));
        let from = if back { &mut self.undoable } else { &mut self.redoable };
        let Some(at) = from.iter().rposition(here) else {
            let place = page.map(|p| format!(" in {p}")).unwrap_or_default();
            return self.tell(format!("Nothing to {word}{place}."));
        };
        let taken = from.remove(at);
        let change = &taken.change;
        let made = if back {
            self.space.undo(change)
        } else {
            self.space.redo(change)
        };
        self.show_plan(); // which may have been read again, even if this was refused
        match &made {
            Ok(_) => self.tell(format!("{did}: {}", change.summary)),
            Err(why) => self.warn(format!("Can't {word} \"{}\": {why}", change.summary)),
        }
        // What couldn't be taken back stays to be tried again.
        match (back, made.is_ok()) {
            (true, true) => self.redoable.push(taken),
            (false, true) => self.undoable.push(taken),
            (true, false) => self.undoable.insert(at, taken),
            (false, false) => self.redoable.insert(at, taken),
        }
    }
}

/// The items a request is to change, by the names of their files, as everything here asks for them.
fn named<'a>(request: &'a Request) -> Vec<&'a str> {
    match request {
        Request::Each {
            items: Items::Named(names),
            ..
        } => names.iter().map(String::as_str).collect(),
        Request::Title { item, .. } | Request::Write { item, .. } => vec![item.as_ref()],
        _ => Vec::new(),
    }
}

/// Which items a search finds, under a root and of a team; None for all of them.
fn found(plan: &Plan, root: Option<&Item>, teams: Option<&TeamsShown>, query: &Query) -> Option<Vec<bool>> {
    if query.is_everything() && root.is_none() && teams.is_none() {
        return None;
    }
    let matcher = query.matcher(plan);
    let under = root.map(|r| (r.row, plan.descendants(r)));
    let inside = |i: &Item| {
        under
            .as_ref()
            .is_none_or(|(row, below)| i.row == *row || below.contains(&i.row))
    };
    let is_theirs = |i: &Item| teams.is_none_or(|t| t.has(plan, i));
    Some(
        plan.items()
            .map(|i| inside(i) && is_theirs(i) && matcher.matches(i))
            .collect(),
    )
}
