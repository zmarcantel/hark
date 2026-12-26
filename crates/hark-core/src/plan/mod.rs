//! The plan model: every item, checked against the format, and what is derived from what they say.
//!
//! Every relation is stored on one side only (`parent` on the child, `requires` on the dependent).
//! Children, what an item blocks, order and roll-ups are all derived here.

pub mod between;
mod bodies;
mod calendar;
mod check;
mod elsewhere;
mod listing;
mod order;
mod pools;
pub mod query;
pub mod report;
pub mod schedule;
pub mod search;
pub mod shown;
pub mod teamwork;
pub mod waiting;
pub mod work;
pub mod workload;

use std::{
    any::Any,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt,
    ops::{Add, Deref},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, mpsc::Sender},
};

use jiff::{Timestamp, civil::Date, tz::TimeZone};
use rayon::prelude::*;

pub use bodies::Bodies;
pub use check::{normal, relative};
pub use elsewhere::Elsewhere;
pub use listing::Overlay;
pub(crate) use listing::{Files, TaskFile};
pub use work::{Begun, HandedOn, Involving, WorkLists};

use crate::{
    NAME,
    config::{self, Config, Env},
    format::docs::DocLink,
    format::ids::{Ids, reads_like_a_hash, words_of},
    format::item::{ById, Handle, ItemId, Kind, Record, Status},
    format::parse::{self, Facts},
    format::place::Place,
    format::place::{TASKS, TASKS_IN},
    format::units::{Rollup, WorkWeek},
    history::followed::Names,
    history::{Branch, Branches, Git, History, How, Known},
    people::{self, PEOPLE_FILE, People, Unknown},
    plan::report::{Part, Problem, Report, Severity},
    storage::files::{self, FileError},
    storage::{self, Disk, Front, Kept, Storage, Wanted},
    teams::{self, TEAMS_FILE, Team, Teams},
};

/// At the top of a repository; hidden, like .github/, since it is tooling's data.
pub(crate) const PLAN_DIR: &str = ".plan";

/// Which item, by its place among the plan's, in file-name order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Row(u32);

/// The items a walk has been to, for one that could come back to where it was. Nearly all are short.
#[derive(Debug, Default)]
pub(super) struct Seen {
    few: Vec<Row>,
    many: HashSet<Row>,
}

impl Seen {
    const FEW: usize = 32;

    fn from(row: Row) -> Seen {
        Seen {
            few: vec![row],
            many: HashSet::new(),
        }
    }

    /// Whether this is the first time there.
    fn is_new(&mut self, row: Row) -> bool {
        if self.few.contains(&row) {
            return false;
        }
        if self.few.len() < Seen::FEW {
            self.few.push(row);
            return true;
        }
        self.many.insert(row)
    }
}

impl Row {
    fn new(n: usize) -> Row {
        Row(u32::try_from(n).unwrap_or(u32::MAX))
    }

    /// Its number: they go from 0, one for each item.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// An item in its plan. What its file says is at hand, as a `Record`'s fields.
#[derive(Debug)]
pub struct Item {
    pub row: Row,
    /// Where its file is: `tasks/0A3/T0A3F1-retry-sync.md`.
    pub place: Place,
    record: Arc<Record>,
    /// Its parent, if that's in the plan, whether or not its kind may be.
    parent_row: Option<Row>,
    /// What it requires itself that's in the plan, in the order its file has them.
    pub(crate) required_rows: Vec<Row>,
    /// The items under it, of the kinds that may be, in file-name order.
    child_rows: Vec<Row>,
}

impl Deref for Item {
    type Target = Record;

    fn deref(&self) -> &Record {
        &self.record
    }
}

impl Item {
    /// Its file's name: `T0A3F1-retry-sync.md`.
    pub fn name(&self) -> &str {
        self.place.name()
    }

    /// The bucket its file is in, under tasks/: `0A3`.
    pub fn bucket(&self) -> &str {
        self.place.bucket().unwrap_or_default()
    }

    /// The words in the file's name: `retry-sync` for T0A3F1-b7-retry-sync.md.
    pub fn slug(&self) -> &str {
        let slug = self
            .name()
            .strip_prefix(self.id.as_str())
            .and_then(|s| s.strip_prefix('-'))
            .and_then(|s| s.strip_suffix(".md"))
            .unwrap_or_default();
        words_of(slug, &self.title)
    }

    pub fn has_children(&self) -> bool {
        !self.child_rows.is_empty()
    }
}

/// Every item in a plan directory, with its relations resolved. It never changes: a change makes a
/// new one.
#[derive(Debug)]
pub struct Plan {
    /// Where it's kept.
    pub(crate) storage: Arc<dyn Storage>,
    pub history: Arc<dyn History>,
    /// The directory it's in; empty if it isn't in one.
    pub root: PathBuf,
    pub today: Date,
    /// The one to show times in.
    pub zone: TimeZone,
    pub week: WorkWeek,
    pub env: Arc<Env>,
    pub config: Config,
    pub ids: Ids,
    /// None: the plan defines no one yet.
    pub people: Option<People>,
    /// None: the plan has no teams.
    pub teams: Option<Teams>,
    /// What was read to make this, so that a plan with changes can be made from it.
    files: Files,
    items: Vec<Item>,
    rows: ById<Row>,
    /// Every live item after all that it waits for, and a parent after its children.
    order: Vec<Row>,
    report: Report,
    links: OnceLock<Report>,
    siblings: OnceLock<order::Siblings>,
    requirers: OnceLock<Vec<Vec<Row>>>,
    /// Each open item's place in the order to take work in: see `turn`.
    turns: OnceLock<Vec<usize>>,
    /// For each item, the nearest one above it that requires anything.
    rollups: OnceLock<Vec<(Option<Rollup>, Rollup)>>,
    branches: OnceLock<Option<Branches>>,
    /// What branches have begun, and that as it was in the plan before this one, until it's known.
    begun: OnceLock<Begun>,
    begun_before: OnceLock<Begun>,
    names: OnceLock<Names>,
    /// The bodies that were kept when a search first asked, here or in the plan this was made from: each
    /// holds while its file's stamp does.
    bodies: OnceLock<Arc<storage::Bodies>>,
    me: OnceLock<Result<Handle, Unknown>>,
    /// How the store served this load: what `hark index` tells.
    pub(crate) kept: Kept,
    /// What there is to say of a change that had been stopped partway, and was undone when this was loaded.
    pub undone: Option<String>,
}

/// The day it is in a zone.
pub fn today(env: &Env, zone: &TimeZone) -> Date {
    env.today
        .unwrap_or_else(|| Timestamp::now().to_zoned_datetime(zone.clone()).date())
}

/// Where a plan is kept, and what knows its history.
#[derive(Debug, Clone)]
pub(crate) struct Source {
    pub storage: Arc<dyn Storage>,
    pub history: Arc<dyn History>,
}

impl Source {
    /// A directory, and the repository it's in.
    pub(crate) fn on_disk(root: &Path) -> Source {
        Source {
            storage: Arc::new(Disk::at(root)),
            history: Arc::new(Git::at(root)),
        }
    }
}

/// What a plan has besides its items.
#[derive(Debug, Clone)]
pub(crate) struct Who {
    pub people: Option<People>,
    pub teams: Option<Teams>,
    pub config: Config,
}

/// What the plan's directory itself holds, besides items.
struct Inputs {
    config: Config,
    /// The name of its settings file, if it has one.
    settings: Option<String>,
    people: Option<People>,
    teams: Option<Teams>,
    report: Report,
    /// Whether the plan's files may be read at all.
    readable: bool,
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Inputs {
    fn read(storage: &dyn Storage, front: Front, env: &Env) -> Inputs {
        let mut report = Report::default();
        for (place, problem) in front.problems {
            report.error(Part::Inputs, &place, problem);
        }
        if !front.readable {
            return Inputs {
                config: config::load(None, env).config,
                settings: None,
                people: None,
                teams: None,
                report,
                readable: false,
            };
        }
        let (people, problems) = people::load(storage);
        for (severity, problem) in problems {
            report.add(Part::Inputs, severity, PEOPLE_FILE, problem);
        }
        let (teams, problems) = teams::load(storage);
        for (severity, problem) in problems {
            report.add(Part::Inputs, severity, TEAMS_FILE, problem);
        }
        let loaded = config::load(Some(storage), env);
        let settings = loaded.config.repo_path.as_deref().map(name_of);
        for (severity, problem) in loaded.repo_problems {
            report.add(
                Part::Inputs,
                severity,
                settings.as_deref().unwrap_or(config::REPO_FILES[0]),
                problem,
            );
        }
        let user = loaded
            .config
            .user_path
            .as_deref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        for problem in loaded.user_problems {
            report.warn(Part::Inputs, &user, problem);
        }
        // What a file means may have changed with the format, so none is read.
        let readable = !is_in_another(&loaded.config);
        Inputs {
            config: loaded.config,
            settings,
            people: people.filter(|_| readable),
            teams: teams.filter(|_| readable),
            report,
            readable,
        }
    }
}

/// Whether the plan says that it's in a format this version doesn't know.
fn is_in_another(config: &Config) -> bool {
    config.other_format.as_ref().is_some_and(config::OtherFormat::is_named)
}

fn without_slips(mut errors: Vec<Problem>) -> Vec<Problem> {
    errors.retain(|p| p.severity != Severity::Slip);
    errors
}

/// Tell of files that have an id another has. The one to change is one that nobody else has yet, as the last
/// fetch knew it: those who have the other already go by its id.
fn duplicates(report: &mut Report, history: &dyn History, items: &[Item], doubled: &[(Row, &String, &String)]) {
    if doubled.is_empty() {
        return;
    }
    let pairs: Vec<(&Item, &str, String)> = doubled
        .iter()
        .filter_map(|(first, name, bucket)| {
            Some((
                items.get(first.index())?,
                name.as_str(),
                Place::task(bucket, name).into(),
            ))
        })
        .collect();
    let places: Vec<String> = pairs
        .iter()
        .flat_map(|(first, _, place)| [first.place.to_string(), place.clone()])
        .collect();
    let published = history.published(&places.iter().map(String::as_str).collect::<Vec<_>>());
    for (first, name, place) in &pairs {
        let is_theirs = |place: &str| published.contains(place);
        let (moves, stays) = if is_theirs(place) && !is_theirs(&first.place) {
            (first.name(), *name)
        } else {
            (*name, first.name())
        };
        let which = if is_theirs(place) == is_theirs(&first.place) {
            "one"
        } else {
            "this one, which isn't pushed,"
        };
        let why = format!(
            "duplicate id {}, also {stays}; give {which} another id: {NAME} renumber {moves}",
            first.id
        );
        report.error(Part::Duplicate(moves.to_owned()), moves, why);
    }
}

/// The teams that have an item, by the names they have now, and what says so.
#[derive(Debug)]
pub struct Has<'p> {
    pub teams: Vec<&'p Team>,
    pub by: HasBy<'p>,
}

/// What says which teams have an item.
#[derive(Debug)]
pub enum HasBy<'p> {
    Itself,
    /// An item that it's under.
    Above(&'p Item),
    /// The teams of whoever it's assigned to.
    Assignees,
    /// No team has it.
    Nothing,
}

fn once_each<'p>(teams: impl Iterator<Item = &'p Team>) -> Vec<&'p Team> {
    let mut out: Vec<&Team> = Vec::new();
    for team in teams {
        if !out.iter().any(|t| t.name == team.name) {
            out.push(team);
        }
    }
    out
}

/// How far along what's under an item is, with decisions apart from the work: a decision is made so that
/// work can start, and finishes none of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    pub work: usize,
    /// How much of the work is held by an event or a hold.
    pub waiting: usize,
    /// How much of it is handed off: some of it done, and with someone who hasn't taken it up.
    pub handed: usize,
    pub decided: usize,
    pub decisions: usize,
}

impl Progress {
    pub fn is_empty(&self) -> bool {
        self.work == 0 && self.decisions == 0
    }
}

impl Add for Progress {
    type Output = Progress;

    fn add(self, other: Progress) -> Progress {
        Progress {
            done: self.done + other.done,
            work: self.work + other.work,
            waiting: self.waiting + other.waiting,
            handed: self.handed + other.handed,
            decided: self.decided + other.decided,
            decisions: self.decisions + other.decisions,
        }
    }
}

/// `2/7 done · 1 handed off · 1/2 decided`, each part only if there's any of it.
impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let work = (self.work > 0).then(|| format!("{}/{} done", self.done, self.work));
        let decisions = (self.decisions > 0).then(|| format!("{}/{} decided", self.decided, self.decisions));
        let handed = (self.handed > 0).then(|| format!("{} handed off", self.handed));
        let waiting = (self.waiting > 0).then(|| format!("{} waiting", self.waiting));
        f.write_str(&crate::text::join(
            work.into_iter().chain(handed).chain(waiting).chain(decisions),
            " · ",
        ))
    }
}

impl Plan {
    /// The plan in the directory `root`, as its files are now.
    pub fn load(root: &Path, env: &Arc<Env>) -> Plan {
        Plan::load_from(Source::on_disk(root), env)
    }

    /// The plan that's there, as it is now.
    pub(crate) fn load_from(source: Source, env: &Arc<Env>) -> Plan {
        /// How often to read it again if someone changed it meanwhile.
        const TRIES: usize = 5;
        let storage = &*source.storage;
        let (mut undone, mut tries) = (None, 0);
        let (inputs, files, kept) = loop {
            let mut front = storage.front(); // which waits for a change that's being made
            undone = front.undone.take().or(undone);
            let before = storage.consistent_mark();
            let inputs = Inputs::read(storage, front, env);
            let ids = Ids::new(inputs.config.id_prefix());
            let (files, kept) = if inputs.readable {
                storage.tasks(&ids)
            } else {
                (Files::default(), Kept::default())
            };
            tries += 1;
            if tries == TRIES || before.is_some() && storage.consistent_mark() == before {
                break (inputs, files, kept);
            }
        };
        let mut plan = Plan::relate(source, env, inputs, files, kept);
        plan.undone = undone;
        plan
    }

    /// This plan as it would be if these files, by their place in it, held these bytes (None: weren't
    /// there). Nothing on disk is touched: it's how a change is checked before it's made.
    pub(crate) fn with_overlay(&self, changes: &Overlay) -> Plan {
        let loaded = config::with_overlay(&*self.storage, changes, &self.env);
        let config = loaded
            .as_ref()
            .map_or_else(|| self.config.clone(), |l| l.config.clone());
        let settings = config.repo_path.as_deref().map(name_of);
        let ids = Ids::new(config.id_prefix());
        let readable = !is_in_another(&config);
        let files = if !readable {
            Files::default()
        } else if ids == self.ids {
            self.files.with(changes, &self.ids)
        } else {
            // Every file's name means something else.
            let mut all = self.storage.documents().unwrap_or_default();
            all.extend(changes.clone());
            Files::default().with(&all, &ids)
        };
        let mut inputs = Inputs {
            config,
            settings,
            people: self.people.clone().filter(|_| readable),
            teams: self.teams.clone().filter(|_| readable),
            report: self.report.only(&Part::Inputs),
            readable,
        };
        // Of a file that's among the changes, only what's wrong with it then.
        if let Some(text) = changes.get(PEOPLE_FILE).filter(|_| readable) {
            let (people, problems) = text
                .as_deref()
                .map(|t| people::parse(&String::from_utf8_lossy(t)))
                .map_or((None, Vec::new()), |(p, w)| (Some(p), w));
            inputs.people = people;
            inputs.report = inputs.report.without(&[PEOPLE_FILE]);
            for (severity, problem) in problems {
                inputs.report.add(Part::Inputs, severity, PEOPLE_FILE, problem);
            }
        }
        if let Some(text) = changes.get(TEAMS_FILE).filter(|_| readable) {
            let (teams, problems) = text
                .as_deref()
                .map(|t| teams::parse(&String::from_utf8_lossy(t)))
                .map_or((None, Vec::new()), |(t, w)| (Some(t), w));
            inputs.teams = teams;
            inputs.report = inputs.report.without(&[TEAMS_FILE]);
            for (severity, problem) in problems {
                inputs.report.add(Part::Inputs, severity, TEAMS_FILE, problem);
            }
        }
        if let Some(loaded) = loaded {
            let place = loaded.config.repo_file();
            inputs.report = inputs.report.without(&config::REPO_FILES);
            for (severity, problem) in loaded.repo_problems {
                inputs.report.add(Part::Inputs, severity, &place, problem);
            }
        }
        let mut plan = Plan::relate(self.source(), &self.env, inputs, files, self.kept);
        plan.bodies = self.bodies.clone();
        plan
    }

    /// Each item as its file says, by the file's name.
    pub(crate) fn records(&self) -> BTreeMap<String, Arc<Record>> {
        let read = self.items.iter().map(|i| (i.name().to_owned(), Arc::clone(&i.record)));
        read.collect()
    }

    /// This plan with these items instead of its own, each by the name of its file, on a day. Only to work out what
    /// follows from them: it has none of their files.
    pub(crate) fn with_records(&self, records: &BTreeMap<String, Arc<Record>>, today: Date) -> Plan {
        self.with_others(records, &self.who(), today)
    }

    /// Who there is, and the settings.
    pub(crate) fn who(&self) -> Who {
        Who {
            people: self.people.clone(),
            teams: self.teams.clone(),
            config: self.config.clone(),
        }
    }

    /// The same as `with_records`, with other people, teams, and settings too.
    pub(crate) fn with_others(&self, records: &BTreeMap<String, Arc<Record>>, who: &Who, today: Date) -> Plan {
        let mut files = Files::new(false);
        for (name, record) in records {
            let facts = Facts {
                item: Some(Arc::clone(record)),
                ..Facts::default()
            };
            let file = TaskFile {
                bucket: self.ids.bucket(&record.id).to_owned(),
                facts: Arc::new(facts),
                stamp: None,
            };
            files.tasks.insert(name.clone(), file);
        }
        let inputs = Inputs {
            config: who.config.clone(),
            settings: self.config.repo_path.as_deref().map(name_of),
            people: who.people.clone(),
            teams: who.teams.clone(),
            report: Report::default(),
            readable: true,
        };
        let env = Arc::new(Env {
            today: Some(today),
            ..Env::clone(&self.env)
        });
        Plan::relate(self.source(), &env, inputs, files, Kept::default())
    }

    /// This plan with what's in these files now: only they are read. For a watcher that's told which
    /// changed. An empty place is the plan as a whole.
    pub(crate) fn reread_files(&self, changed: impl IntoIterator<Item = String>) -> Plan {
        let before = self.storage.consistent_mark();
        let mut overlay = Overlay::new();
        for place in changed {
            // What isn't a task file in a bucket changes more than these can say; and one that can't be read
            // is for a load to tell of.
            let data = (Place::from(place.as_str()).bucket().is_some() && place.starts_with(TASKS_IN))
                .then(|| self.storage.read(&place));
            let Some(Ok(data)) = data else {
                return self.reread();
            };
            overlay.insert(Place::from(place), data);
        }
        if before.is_none() || self.storage.consistent_mark() != before {
            return self.reread(); // some of what's changing would be missing
        }
        self.with_overlay(&overlay).written()
    }

    /// The files whose `requires` isn't written as hark writes it.
    pub(crate) fn to_tidy(&self) -> Vec<Place> {
        let tasks = self.files.tasks.iter().filter(|(_, file)| file.facts.to_tidy);
        tasks.map(|(name, file)| Place::task(&file.bucket, name)).collect()
    }

    pub(crate) fn source(&self) -> Source {
        Source {
            storage: Arc::clone(&self.storage),
            history: Arc::clone(&self.history),
        }
    }

    /// Send the place of each file that changes, until what this gives is dropped; an empty one for a change
    /// that's more than that. None if that can't be told.
    pub fn watch(&self, to: Sender<String>) -> Option<Box<dyn Any>> {
        self.storage.watch(to)
    }

    /// What one of the plan's files holds, by its place in it; None if it isn't there.
    pub fn read(&self, place: &str) -> Result<Option<Vec<u8>>, FileError> {
        self.storage.read(place)
    }

    /// The plan as it is now, all read again.
    pub(crate) fn reread(&self) -> Plan {
        Plan::load_from(self.source(), &self.env)
    }

    /// This plan, now that what it supposed of its files is on disk.
    pub(crate) fn written(mut self) -> Plan {
        self.files.forget_overlay();
        self
    }

    /// Work out how every item relates to the others, and check it all but the links.
    fn relate(source: Source, env: &Arc<Env>, inputs: Inputs, files: Files, kept: Kept) -> Plan {
        let ids = Ids::new(inputs.config.id_prefix());
        let mut report = inputs.report;
        files.tell(&mut report, inputs.settings.is_some() || !inputs.readable);
        let mut items: Vec<Item> = Vec::with_capacity(files.tasks.len());
        let mut rows: ById<Row> = ById::with_capacity_and_hasher(files.tasks.len(), Default::default());
        let mut doubled: Vec<(Row, &String, &String)> = Vec::new();
        // In the order their ids were given. That's the order of their names until ids grow a digit.
        let mut named: Vec<(&String, &TaskFile)> = files.tasks.iter().collect();
        let length = |name: &str| {
            name.strip_prefix(&ids.prefix)
                .and_then(|rest| rest.find('-'))
                .unwrap_or(0)
        };
        let last = named.last().map_or(0, |last| length(last.0));
        if named.iter().any(|one| length(one.0) != last) {
            named.sort_by_key(|(name, _)| length(name)); // which keeps the order of those of one length
        }
        for (name, file) in named {
            let Some(record) = &file.facts.item else {
                continue;
            };
            if let Some(first) = rows.get(&record.id).and_then(|r| items.get(r.index())) {
                doubled.push((first.row, name, &file.bucket));
                continue;
            }
            if let Some(place) = files.archived.get(&record.id) {
                let why = format!(
                    "duplicate id {}, also archive/{place}; give this one another id: {NAME} renumber {name}",
                    record.id
                );
                report.error(Part::Duplicate(name.clone()), name, why);
            }
            let row = Row::new(items.len());
            rows.insert(record.id.clone(), row);
            items.push(Item {
                row,
                place: Place::task(&file.bucket, name),
                record: Arc::clone(record),
                parent_row: None,
                required_rows: Vec::new(),
                child_rows: Vec::new(),
            });
        }
        duplicates(&mut report, &*source.history, &items, &doubled);
        items.par_iter_mut().with_min_len(1024).for_each(|item| {
            item.required_rows = item.requires.iter().filter_map(|r| rows.get(r)).copied().collect();
            item.parent_row = item.parent.as_ref().and_then(|p| rows.get(p)).copied();
        });
        let parents: Vec<(Kind, Option<Row>)> = items.iter().map(|i| (i.kind, i.parent_row)).collect();
        for (n, (kind, parent)) in parents.into_iter().enumerate() {
            if let Some(above) = parent.and_then(|p| items.get_mut(p.index()))
                && kind.parents().contains(&above.kind)
            {
                above.child_rows.push(Row::new(n));
            }
        }
        if items.is_empty() && files.archived.is_empty() && reads_like_a_hash(&ids.prefix) && inputs.readable {
            let place = inputs.settings.unwrap_or_else(|| config::REPO_FILES[0].to_owned());
            let why = format!(
                "ids like {} read like a git hash; id_prefix: {}- would read better, and can only be chosen now",
                ids.format(0xA3F1),
                ids.prefix
            );
            report.warn(Part::Prefix, &place, why);
        }
        let zone = inputs.config.zone();
        let mut plan = Plan {
            today: today(env, &zone),
            zone,
            week: inputs.config.week(),
            root: source.storage.directory().map(Path::to_owned).unwrap_or_default(),
            storage: source.storage,
            history: source.history,
            env: Arc::clone(env),
            config: inputs.config,
            ids,
            people: inputs.people,
            teams: inputs.teams,
            files,
            items,
            rows,
            order: Vec::new(),
            report,
            links: OnceLock::new(),
            siblings: OnceLock::new(),
            requirers: OnceLock::new(),
            turns: OnceLock::new(),
            rollups: OnceLock::new(),
            branches: OnceLock::new(),
            begun: OnceLock::new(),
            begun_before: OnceLock::new(),
            names: OnceLock::new(),
            bodies: OnceLock::new(),
            me: OnceLock::new(),
            undone: None,
            kept,
        };
        if !inputs.readable {
            // Nothing in it was read, so there's nothing to say of what it links to.
            plan.links = OnceLock::from(Report::default());
        }
        let mut found = Report::default();
        plan.check_relations(&mut found);
        plan.order = plan.sorted(&mut found);
        plan.report.extend(found);
        plan
    }

    // -- items ---------------------------------------------------------------------------------

    /// The item with this id, exactly as the plan writes it.
    pub fn get(&self, id: &str) -> Option<&Item> {
        self.rows.get(id).and_then(|r| self.at(*r))
    }

    /// Whether a file has this id, even one that can't be read as an item.
    pub fn has_file(&self, id: &str) -> bool {
        self.files
            .tasks
            .keys()
            .any(|name| self.ids.split_name(name).is_some_and(|(i, _)| i == id))
    }

    /// Why an item's file can't be changed: a merge stopped in it.
    pub fn conflict(&self, item: &Item) -> Option<&str> {
        self.files.tasks.get(item.name())?.facts.conflict.as_deref()
    }

    /// The item that a file of this name may be now, if another id was given to it: the only one whose name
    /// goes on as this does, with this title if it's known.
    pub fn find_renumbered(&self, name: &str, title: Option<&str>) -> Option<&Item> {
        let slug = |name| self.ids.split_name(name).map(|(_, slug)| slug);
        let wanted = slug(name)?;
        let mut alike = self
            .items
            .iter()
            .filter(|i| i.name() != name && slug(i.name()) == Some(wanted) && title.is_none_or(|t| i.title == t));
        alike.next().filter(|_| alike.next().is_none())
    }

    pub fn at(&self, row: Row) -> Option<&Item> {
        self.items.get(row.index())
    }

    fn all(&self, rows: impl IntoIterator<Item = Row>) -> impl Iterator<Item = &Item> {
        rows.into_iter().filter_map(|r| self.at(r))
    }

    /// Every item, in the order their ids were given.
    pub fn items(&self) -> impl ExactSizeIterator<Item = &Item> {
        self.items.iter()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Every live item in plan order: after all that it waits for, and a parent after its children.
    pub fn in_order(&self) -> impl Iterator<Item = &Item> {
        self.all(self.order.iter().copied())
    }

    /// Each live item's place in plan order.
    pub fn ranks(&self) -> HashMap<Row, usize> {
        self.order.iter().enumerate().map(|(n, r)| (*r, n)).collect()
    }

    pub fn path(&self, item: &Item) -> PathBuf {
        item.place.on_disk(&self.root)
    }

    /// The Markdown after the frontmatter. Read from the file each time: loading a plan never needs
    /// it, and a big plan's bodies are most of its size.
    pub fn body(&self, item: &Item) -> String {
        self.body_if_read(item).unwrap_or_default()
    }

    /// None if its file can't be read now.
    fn body_if_read(&self, item: &Item) -> Option<String> {
        match self.files.overlay.get(item.place.as_str()) {
            Some(data) => Some(data.as_deref().map(parse::body_of).unwrap_or_default()),
            None => self
                .storage
                .read(&item.place)
                .ok()
                .flatten()
                .map(|d| parse::body_of(&d)),
        }
    }

    /// A directory of the plan's that can't be listed, if there is one, and why. What's in it isn't known, so
    /// neither is whether a change is right.
    pub(crate) fn unlisted(&self) -> Option<&str> {
        self.files.unlisted.as_deref()
    }

    fn stamp(&self, item: &Item) -> Option<files::Stamp> {
        self.files.tasks.get(item.name()).and_then(|f| f.stamp)
    }

    /// Every item's body in lower case, for a search. In a big plan, the first asked of brings what's kept
    /// of them up to date.
    pub fn bodies(&self) -> Bodies<'_> {
        let wanted = |item: &Item| {
            Some(Wanted {
                name: item.name().to_owned(),
                place: item.place.to_string(),
                stamp: self.stamp(item)?,
            })
        };
        let kept = || {
            Arc::new(
                self.storage
                    .bodies(&self.items().filter_map(wanted).collect::<Vec<_>>(), &self.ids),
            )
        };
        Bodies::new(self, self.bodies.get_or_init(kept))
    }

    /// The archived items: their ids, and where in archive/ each is. They're never read.
    pub fn archived(&self) -> &BTreeMap<ItemId, String> {
        &self.files.archived
    }

    /// The id for what someone typed, as a command's argument.
    pub fn canonical(&self, typed: &str) -> Option<ItemId> {
        self.ids.typed(typed)
    }

    /// The number after that of every id here, and of every one that history knows of elsewhere, as on another
    /// branch.
    pub(crate) fn next_number(&self) -> u64 {
        let names = self
            .files
            .tasks
            .keys()
            .map(String::as_str)
            .chain(self.files.misplaced());
        let live = names.filter_map(|n| self.ids.split_name(n)).map(|(id, _)| id);
        let highest = live
            .chain(self.files.archived.keys().map(ItemId::as_str))
            .filter_map(|i| self.ids.number(i))
            .max()
            .unwrap_or(0);
        self.history.highest(&self.ids, highest).max(highest) + 1
    }

    /// Where a new item's file goes, under the plan's directory: in its bucket in tasks/.
    pub(crate) fn place_for(&self, id: &str, slug: &str) -> String {
        format!("{TASKS_IN}{}", self.ids.place(id, &self.ids.filename(id, slug)))
    }

    /// How many items of each kind.
    pub fn kind_counts(&self) -> BTreeMap<Kind, usize> {
        let mut out = BTreeMap::new();
        for item in &self.items {
            *out.entry(item.kind).or_default() += 1;
        }
        out
    }

    // -- the tree ------------------------------------------------------------------------------

    pub fn parent(&self, item: &Item) -> Option<&Item> {
        item.parent_row.and_then(|r| self.at(r))
    }

    pub fn children<'p>(&'p self, item: &'p Item) -> impl Iterator<Item = &'p Item> {
        self.all(item.child_rows.iter().copied())
    }

    pub fn open_children(&self, item: &Item) -> Vec<&Item> {
        self.all(item.child_rows.iter().copied())
            .filter(|c| c.is_open())
            .collect()
    }

    /// The item's parent, its parent's parent, and so on, nearest first. A loop of parents, which
    /// `check` reports, ends where it comes back to.
    pub fn ancestors(&self, item: &Item) -> Vec<&Item> {
        let above = |i: &Item| i.parent_row.and_then(|r| self.at(r));
        let mut seen = Seen::from(item.row);
        std::iter::successors(above(item), |i| above(i))
            .take_while(|i| seen.is_new(i.row))
            .collect()
    }

    /// Everything under an item, at any depth.
    pub fn descendants(&self, item: &Item) -> BTreeSet<Row> {
        let mut out = BTreeSet::new();
        let mut stack = item.child_rows.clone();
        while let Some(row) = stack.pop() {
            if row != item.row && out.insert(row) {
                stack.extend(self.at(row).into_iter().flat_map(|i| &i.child_rows));
            }
        }
        out
    }

    /// The items at the top: with no parent, or one that isn't there.
    pub(crate) fn roots(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| i.parent_row.is_none())
    }

    /// The items, and every item above them, climbing only through items `through` accepts. Views keep
    /// a match's parents for context.
    pub fn with_ancestors(&self, rows: impl IntoIterator<Item = Row>, through: impl Fn(&Item) -> bool) -> HashSet<Row> {
        let mut out = HashSet::new();
        for row in rows {
            let mut at = Some(row);
            while let Some(row) = at.filter(|r| out.insert(*r)) {
                at = self
                    .at(row)
                    .and_then(|i| self.parent(i))
                    .filter(|p| through(p))
                    .map(|p| p.row);
            }
        }
        out
    }

    // -- teams ---------------------------------------------------------------------------------

    /// The teams that have an item, and where that's said: its own, or else those of the nearest item above it
    /// that has some, or else the ones that whoever it's assigned to is a member of.
    pub fn teams_of<'p>(&'p self, item: &'p Item) -> Has<'p> {
        let none = Has {
            teams: Vec::new(),
            by: HasBy::Nothing,
        };
        let Some(teams) = &self.teams else { return none };
        let named = |i: &'p Item| -> Vec<&'p Team> { once_each(i.teams.iter().filter_map(|t| teams.named(t))) };
        if !item.teams.is_empty() {
            return Has {
                teams: named(item),
                by: HasBy::Itself,
            };
        }
        if let Some(above) = self.ancestors(item).into_iter().find(|a| !a.teams.is_empty()) {
            return Has {
                teams: named(above),
                by: HasBy::Above(above),
            };
        }
        let of_people = item.assignees.iter().flat_map(|who| teams.of(who));
        let theirs = once_each(self.assigned_teams(item).chain(of_people));
        if theirs.is_empty() {
            return none;
        }
        Has {
            teams: theirs,
            by: HasBy::Assignees,
        }
    }

    // -- requirements --------------------------------------------------------------------------

    /// What an item requires, each once: what has to be finished before it can be. Only its own; nothing
    /// passes down the tree.
    pub fn requires(&self, item: &Item) -> Vec<&Item> {
        let mut out: Vec<&Item> = Vec::new();
        for target in self.all(item.required_rows.iter().copied()) {
            if !out.iter().any(|t| t.row == target.row) {
                out.push(target);
            }
        }
        out
    }

    /// How far along what's right under an item is: its work, and apart from it, its decisions.
    pub fn progress(&self, item: &Item) -> Progress {
        let live = self.children(item).filter(|c| c.is_live());
        live.map(|c| self.alone(c)).fold(Progress::default(), Add::add)
    }

    /// What it requires that isn't done.
    pub fn blockers(&self, item: &Item) -> Vec<&Item> {
        self.requires(item)
            .into_iter()
            .filter(|t| t.status != Status::Done)
            .collect()
    }

    /// Whether something has to be done or to happen before an item can be.
    pub fn is_blocked(&self, item: &Item) -> bool {
        self.waits(item).next().is_some() || !self.blockers(item).is_empty() || self.is_on_hold(item)
    }

    /// Whether an item is itself the work to do: nothing right under it is open, whether or not there's
    /// anything there. What's ready, the steps and the schedule all go by this.
    pub fn is_leaf(&self, item: &Item) -> bool {
        !self.children(item).any(|c| c.is_open())
    }

    /// Whether it can be started, and hasn't been, here or on a branch as far as that's been read: see
    /// `begun_on_branches`.
    pub fn is_ready(&self, item: &Item) -> bool {
        self.could_start(item) && self.started_on(item).is_empty()
    }

    /// Whether nothing stops an item, by what the plan here says alone.
    pub fn could_start(&self, item: &Item) -> bool {
        item.kind == Kind::Task && item.status == Status::Todo && self.is_leaf(item) && !self.is_blocked(item)
    }

    fn requirers(&self) -> &Vec<Vec<Row>> {
        self.requirers.get_or_init(|| {
            let mut out = vec![Vec::new(); self.items.len()];
            for item in &self.items {
                for target in &item.required_rows {
                    if let Some(list) = out.get_mut(target.index()) {
                        list.push(item.row);
                    }
                }
            }
            out
        })
    }

    /// The items that require this one themselves.
    pub(crate) fn required_by(&self, item: &Item) -> impl Iterator<Item = &Item> {
        self.all(self.requirers().get(item.row.index()).into_iter().flatten().copied())
    }

    /// What it blocks: the items that require it. By id.
    pub fn blocks(&self, item: &Item) -> Vec<&Item> {
        let mut out: Vec<&Item> = self.required_by(item).collect();
        out.sort_by(|a, b| a.id.rank().cmp(&b.id.rank()));
        out
    }

    // -- dates ---------------------------------------------------------------------------------

    /// The earliest due date of the item and its ancestors, with the item it comes from: the nearest, if several
    /// have it.
    pub fn effective_due<'p>(&'p self, item: &'p Item) -> Option<(Date, &'p Item)> {
        let dated = |i: &'p Item| i.due.map(|d| (d, i));
        std::iter::once(item)
            .chain(self.ancestors(item))
            .filter_map(dated)
            .min_by_key(|(due, _)| *due)
    }

    /// Not what's on hold with no day to end it, of which nothing is asked.
    pub fn is_overdue(&self, item: &Item) -> bool {
        item.is_open() && self.effective_due(item).is_some_and(|(due, _)| due < self.today) && !self.is_shelved(item)
    }

    /// The handle of whoever is running hark, or why it can't tell.
    pub fn me(&self) -> Result<Handle, Unknown> {
        self.me
            .get_or_init(|| people::whoami(&*self.history, self.people.as_ref(), &self.env, &self.config))
            .clone()
    }

    // -- what's wrong --------------------------------------------------------------------------

    /// Everything wrong with the plan, besides links that lead nowhere: enough to know whether it can
    /// be read.
    pub fn load_errors(&self) -> Vec<Problem> {
        without_slips(self.report.errors())
    }

    /// What stops the plan being looked at. Not files that a merge stopped in: they're shown as they are on your
    /// side, with `conflicts` told.
    pub fn unreadable(&self) -> Vec<Problem> {
        without_slips(self.report.errors_about(|part| !matches!(part, Part::Conflict(_))))
    }

    /// What's wrong, and is left out of what's shown.
    pub fn slips(&self) -> Vec<Problem> {
        let mut found = self.report.errors();
        found.retain(|p| p.severity == Severity::Slip);
        found
    }

    /// Files that a merge stopped in.
    pub fn conflicts(&self) -> Vec<Problem> {
        self.report.errors_about(|part| matches!(part, Part::Conflict(_)))
    }

    /// Files whose item has another's id, and what to do about each.
    pub(crate) fn duplicates(&self) -> Vec<Problem> {
        self.report.errors_about(|part| matches!(part, Part::Duplicate(_)))
    }

    /// Everything wrong with the plan. Checking where links lead isn't needed to read a plan, so it
    /// waits until something asks for this, as `check` and every edit do.
    pub fn full_report(&self) -> Report {
        let mut out = self.report.clone();
        out.extend(self.links.get_or_init(|| self.check_links()).clone());
        out
    }

    /// How many errors or warnings the plan has, without copying what they say.
    pub fn count(&self, severity: Severity) -> usize {
        self.report.count(severity) + self.links.get_or_init(|| self.check_links()).count(severity)
    }

    // -- links ---------------------------------------------------------------------------------

    /// The item's links into design documents; none if there's nothing to say where they lead from.
    pub fn doc_links(&self, item: &Item) -> Vec<DocLink> {
        if self.storage.directory().is_none() {
            return Vec::new();
        }
        let directory = self.root.join(TASKS).join(item.bucket());
        let refs = self
            .files
            .tasks
            .get(item.name())
            .map(|f| f.facts.doc_refs.as_slice())
            .unwrap_or_default();
        let link = |r: &crate::format::docs::DocRef| DocLink {
            item: item.id.clone(),
            path: crate::format::docs::resolved(&directory.join(&r.location)),
            anchor: r.anchor.clone(),
            href: r.href.clone(),
        };
        refs.iter().map(link).collect()
    }

    /// The items whose body links to a task file with one of these ids, whether or not it's there.
    pub(crate) fn linking_to(&self, ids: &HashSet<ItemId>) -> Vec<&Item> {
        let links = |i: &&Item| {
            self.files
                .tasks
                .get(i.name())
                .is_some_and(|f| f.facts.task_links.iter().any(|(_, id)| ids.contains(id)))
        };
        self.items.iter().filter(links).collect()
    }

    /// The repository's recent branches and the items each is for, read once. None outside git, or with
    /// no main branch to tell a branch's own commits by.
    pub fn branches(&self) -> Option<&Branches> {
        self.branches
            .get_or_init(|| self.history.branches(self.known()).ok().flatten())
            .as_ref()
    }

    /// Its files by name, archived ones too, to tell which item a file elsewhere is.
    pub fn names(&self) -> &Names {
        self.names.get_or_init(|| {
            let live = self
                .files
                .tasks
                .keys()
                .map(String::as_str)
                .chain(self.files.misplaced());
            let archived = self
                .files
                .archived
                .values()
                .filter_map(|place| place.rsplit('/').next());
            Names::new(&self.ids, live.chain(archived))
        })
    }

    /// The item that each id meant in a commit, if it's still here.
    pub fn meant(&self, asked: &[(&str, ItemId)]) -> Vec<Option<ItemId>> {
        self.history.meant(self.known(), asked)
    }

    /// What its history is told of it.
    pub fn known(&self) -> Known<'_> {
        Known {
            ids: &self.ids,
            names: self.names(),
            zone: &self.zone,
            config: &self.config,
        }
    }

    /// Open items with a branch that has merged: (item, branch), other than those it only mentions, and those
    /// with work left under them, or that work has gone on with since. Likely done, but only the people doing it
    /// can say, so this is a question to ask, never a change to make.
    pub(crate) fn merged_unfinished(&self) -> Vec<(&Item, &str)> {
        let all = || self.branches().into_iter().flat_map(|b| b.all.iter());
        // By its last branch, where several have merged.
        let mut last: BTreeMap<&ItemId, &Branch> = BTreeMap::new();
        for branch in all().filter(|b| b.merged) {
            // One that sets a status needn't be work on the item: it may only have planned some.
            let works_on = |(id, how): &(&ItemId, &How)| **how != How::Status && !branch.mentioned.contains(*id);
            for (id, _) in branch.items.iter().filter(works_on) {
                let one = last.entry(id).or_insert(branch);
                if branch.when > one.when {
                    *one = branch;
                }
            }
        }
        last.retain(|id, merged| {
            let asks = |i: &Item| i.is_open() && !i.is_milestone() && self.open_children(i).is_empty();
            let goes_on = |b: &Branch| !b.merged && b.when >= merged.when && b.items.contains_key(*id);
            self.get(id).is_some_and(asks) && !all().any(goes_on)
        });
        let Some(since) = last.values().map(|b| b.when).min() else {
            return Vec::new();
        };
        let named = self.history.named_since(since, self.known());
        last.retain(|id, merged| {
            let later = named.get(*id).into_iter().flatten().filter(|at| **at > merged.when);
            // Where main has none of its commits, one that names it is what they were squashed to.
            later.count() <= usize::from(merged.ahead > 0)
        });
        last.into_iter()
            .filter_map(|(id, branch)| Some((self.get(id)?, branch.name.as_str())))
            .collect()
    }
}
