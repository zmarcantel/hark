//! Settings: the repository's, in `.plan/config.yml`, and your own, in a personal file.
//!
//! The repository's file holds plan policy that everyone shares, such as which trailers update the
//! plan. Your file holds preferences, such as key bindings. Some settings sit in between: the
//! repository picks a default, and you can override it for yourself. Each setting says which file may
//! set it; one in the wrong file is ignored, with a warning.
//!
//! Your file is the first of these that exists; nothing is merged across them:
//!
//! - `~/.hark`, `~/.hark.yml`, `~/.hark.yaml`
//! - `$XDG_CONFIG_HOME/hark.yml`, `$XDG_CONFIG_HOME/hark.yaml` (XDG_CONFIG_HOME: `~/.config`)
//!
//! HARK_CONFIG names a file to use instead; empty, it means no personal file.
//!
//! Settings are nested YAML: `graph: {direction: LR}` sets graph.direction.

use std::{
    collections::BTreeMap,
    env, fmt, fs,
    path::{Path, PathBuf},
};
use strum::{EnumString, IntoStaticStr, VariantArray, VariantNames};

use jiff::tz::TimeZone;

use crate::{
    NAME,
    format::ids::prefix_problem,
    format::item::{Kind, Status},
    format::units::WorkWeek,
    format::yaml::{self, Map, Value},
    history::catchup::Last,
    plan::Overlay,
    plan::query::Field,
    plan::report::{self, Severity},
    show::report::{self as reports, ItemOrder, MilestoneOrder},
    sites::{self, Sites},
    storage::{Said, Storage},
    text,
};

/// In .plan/; the first that's there.
pub const REPO_FILES: [&str; 2] = ["config.yml", "config.yaml"];

/// The setting that says which format a plan's files are in, and the only one this version reads. A plan that doesn't
/// say is in it.
const FORMAT: &str = "format";
const OWN_FORMAT: &str = "0.3.0";

/// Why this version can't go by a plan's files, nor write any.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OtherFormat {
    #[error(
        "this plan is in {0}, which {NAME} {version} can't read. Upgrade {NAME}: uv tool upgrade hark-tasks, or \
         pipx upgrade hark-tasks, or cargo install --locked hark-tasks; and its skill, if you have it: claude plugin \
         update hark@hark. Agents: ask for that, and don't edit the plan's files instead",
        version = env!("CARGO_PKG_VERSION")
    )]
    Named(String), // as it's said: whatever the file has that's no version is never repeated
    /// Its settings can't be read, so they may say anything.
    #[error("can't tell which format this plan is in until its settings can be read: {0}")]
    Unknown(String),
}

impl OtherFormat {
    /// What's wrong with the format that these settings name, if anything is.
    fn in_settings(data: &Map) -> Option<OtherFormat> {
        let (_, value) = data.iter().find(|(key, _)| key.to_string() == FORMAT)?;
        let said = value.to_string();
        let number = said.strip_prefix('v').unwrap_or(&said);
        let is_version =
            said.len() <= 20 && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit() || c == '.');
        (value.as_str() != Some(OWN_FORMAT)).then(|| {
            OtherFormat::Named(if is_version {
                format!("format {said}")
            } else {
                "a format that isn't a version".to_owned()
            })
        })
    }

    /// The same for the settings files of a plan, each by its name: None for one that isn't there.
    pub(crate) fn told_by(mut held: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<OtherFormat> {
        let data = REPO_FILES.iter().find_map(|name| held(name))?;
        let read = String::from_utf8(data).map_err(|e| e.to_string());
        match read.and_then(|t| yaml::load(&t).map_err(|e| e.to_string())) {
            Ok(data) => match data.to_map() {
                Some(map) => OtherFormat::in_settings(&map),
                None => Some(OtherFormat::Unknown(NO_MAPPING.to_owned())),
            },
            Err(why) => Some(OtherFormat::Unknown(why)),
        }
    }

    pub fn is_named(&self) -> bool {
        matches!(self, OtherFormat::Named(_))
    }
}

const NO_MAPPING: &str = "must be a mapping of settings";

/// What hark takes from the environment, read once, so that a test can give its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Env {
    /// HARK_ME: a handle, instead of asking git who you are.
    pub me: Option<String>,
    /// HARK_CONFIG: your settings file; `Some("")` for none.
    pub config: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub xdg_config: Option<PathBuf>,
    /// The day to take as today, instead of the one it is: for pictures, and tests.
    pub today: Option<jiff::civil::Date>,
    /// Settings given on the command line, such as --stale-days, which win over both files.
    pub overrides: BTreeMap<Setting, OverrideValue>,
}

/// A setting given on the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverrideValue {
    Number(i128),
    Text(String),
}

impl Env {
    pub fn from_process() -> Env {
        let set = |name| env::var_os(name).filter(|v| !v.is_empty());
        Env {
            today: None,
            me: set(crate::variable!("ME")).map(|v| v.to_string_lossy().into_owned()),
            config: env::var_os(crate::variable!("CONFIG")).map(PathBuf::from),
            home: set("HOME").map(PathBuf::from),
            xdg_config: set("XDG_CONFIG_HOME").map(PathBuf::from),
            overrides: BTreeMap::new(),
        }
    }

    /// Where your settings may be, in the order they're looked for.
    pub fn candidates(&self) -> Vec<PathBuf> {
        let home = self.home.clone().unwrap_or_default();
        let xdg = self.xdg_config.clone().unwrap_or_else(|| home.join(".config"));
        let file = |start: &str, end: &str| format!("{start}{NAME}{end}");
        vec![
            home.join(file(".", "")),
            home.join(file(".", ".yml")),
            home.join(file(".", ".yaml")),
            xdg.join(file("", ".yml")),
            xdg.join(file("", ".yaml")),
        ]
    }

    /// Your settings file, if there is one.
    pub(crate) fn user_file(&self) -> Option<PathBuf> {
        match &self.config {
            Some(forced) if forced.as_os_str().is_empty() => None,
            Some(forced) => Some(match (forced.strip_prefix("~"), &self.home) {
                (Ok(rest), Some(home)) => home.join(rest),
                _ => forced.clone(),
            }),
            None => self.candidates().into_iter().find(|p| p.is_file()),
        }
    }
}

/// Who may set a setting: the plan, for everyone; you, for yourself; or either, yours winning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr, EnumString, VariantArray, VariantNames)]
#[strum(serialize_all = "kebab-case")]
pub enum Scope {
    Plan,
    Both,
    Personal,
}

words!(Scope);

macro_rules! settings {
    ($($variant:ident: $name:literal, $scope:ident, $help:expr;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Setting { $($variant),+ }

        impl Setting {
            pub const ALL: &[Setting] = &[$(Setting::$variant),+];

            pub fn name(self) -> &'static str {
                match self { $(Setting::$variant => $name),+ }
            }

            pub fn scope(self) -> Scope {
                match self { $(Setting::$variant => Scope::$scope),+ }
            }

            pub fn help(self) -> &'static str {
                match self { $(Setting::$variant => $help),+ }
            }
        }
    };
}

settings! {
    IdPrefix: "id_prefix", Plan, "what every id starts with: 1-3 capital letters, and a hyphen if you like (ACE-); set when the plan starts, and never changed";
    RandomLength: "random_length", Plan, "random letters and digits after the id in a new file's name, 0 to 8, so that two people's items never share a file; 0 for none";
    StaleDays: "stale_days", Plan, "in-progress work untouched this many days is stale";
    Releases: "releases", Plan, "which tags are releases, as a pattern like v*; unset, any tag";
    Trailers: "trailers", Plan, "commit trailers the hooks act on, and the status each sets (null: only mention)";
    LabelGroups: "label_groups", Plan, "sets of labels an item has at most one of, each by its name: {type: [bug, feature]}, or {type: {labels: [bug, feature], required: true}} for one every open task needs";
    Sites: "sites", Plan, concat!("places that items wait for things at, each by its name: {bugs: {url: 'https://bugs.example.com/{number}'}} has `", crate::name!(), " require --link bugs:1234`; github, gitlab, and codeberg are always there");
    DefaultSite: "default_site", Plan, "the one of those sites that's meant when a link names none, as in --link 1234";
    WorkHoursPerDay: "work.hours_per_day", Plan, "the hours in a working day: what 1d is in an estimate. Changing it changes what the estimates there are come to";
    WorkDays: "work.days", Plan, "the days that are worked, from mon to sun: 1w in an estimate is this many, and nothing is scheduled on the others";
    BranchesMain: "branches.main", Plan, "the main branch, for which commits are a branch's own; unset, the remote's default branch, else main, master, or trunk";
    BranchesWindowDays: "branches.window_days", Both, "branches with no commit in this many days are taken as abandoned, and not read";
    BranchesTrailer: "branches.trailer", Both, "offer trailers for the current branch's items in the commit message editor";
    BranchesPattern: "branches.pattern", Both, concat!("the name `", crate::name!(), " branch` gives a branch: {me} is your handle, {id} the item's id, {slug} its file's slug");
    GanttWorkers: "gantt.workers", Both, "how many people there are, for the Gantt chart and what's at risk: a number, assigned for as many as have open work or are members of a team, or all for as many as the work allows";
    GraphDirection: "graph.direction", Both, "TB, top to bottom, or LR, left to right";
    GraphDetail: "graph.detail", Both, "draw every arrow between items, not boxes";
    GraphTheme: "graph.theme", Both, "light, or dark: which set of colours to draw with";
    GraphColors: "graph.colors", Both, "your colours, a set per theme (light, dark), each over that theme's own: a fill, border, and text per status; background, lines, boxes";
    GraphFont: "graph.font", Both, "the font to draw in; unset, the renderer's own";
    GraphRenderer: "graph.renderer", Both, "for images: mermaid, graphviz, or auto (graphviz for dense graphs); unset, whichever is installed";
    ReportTitle: "report.title", Plan, "what a report calls the project; unset, the repository's name, so that radio-app is Radio App";
    ReportLogo: "report.logo", Plan, "a picture for the top of a report's page: an .svg, .png, or .jpg in .plan/, by its path from there";
    ReportColors: "report.colors", Plan, "a report's colours, a set per theme (light, dark), each over that theme's own: text, quiet, lines, background, panel, accent, late, good";
    ReportSortMilestones: "report.sort.milestones", Plan, "what order a report has milestones in: newest, for the latest worked on first; late, for the latest by its due date first; or plan, for the plan's own";
    ReportSortItems: "report.sort.items", Plan, "what order a report has a milestone's finished items in: impact, for what matters the most first; newest; or plan";
    Me: "me", Personal, "your handle in people.yml, when git's user.email doesn't say";
    TuiOpeningTab: "tui.opening_tab", Personal, "the tab the TUI opens on: auto (For me when it has something, else Now), forme, now, outline, browse, waiting, gantt, or decisions; or the page stack or coverage";
    TuiOpeningTeam: "tui.opening_team", Personal, "whose work the TUI shows at first: mine for your teams', or a team; unset, everyone's";
    TuiHideDone: "tui.hide_done", Personal, "start with finished items hidden";
    TuiFoldDone: "tui.fold_done", Personal, "start with finished branches folded in the outline";
    TuiCatchupDays: "tui.catchup_days", Personal, "how many days the Catch-up page goes back when you've had no break, or nothing has changed since it; or as far as tui.catchup_commits, if that's further";
    TuiCatchupCommits: "tui.catchup_commits", Personal, "how many of your own commits it goes back then, if that's further than tui.catchup_days";
    TuiEditor: "tui.editor", Personal, "what edits an item's body: default, vim for the same with vim's keys, or external for $VISUAL or $EDITOR";
    Timezone: "timezone", Personal, "the time zone to show dates and times in, like Europe/Berlin or UTC; unset, this computer's";
    Keys: "keys", Personal, concat!("TUI key bindings, action: key; `", crate::name!(), " config --keys` lists the actions");
}

/// What a graph's colours can be set for: each status (fill, border, text), and the picture itself.
pub(crate) const GRAPH_STATUSES: &[&str] = crate::show::graph::Look::WORDS;
pub(crate) const GRAPH_PARTS: [&str; 3] = ["fill", "border", "text"];
pub(crate) const GRAPH_CHROME: [&str; 3] = ["background", "lines", "boxes"];
pub(crate) const GRAPH_THEMES: &[&str] = crate::show::graph::Shade::WORDS;
/// The terminal UI's tabs, as `tui.opening_tab` names them; `auto` is For me when it has something, else Now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr, EnumString, VariantArray, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum Tab {
    Auto,
    ForMe,
    Now,
    Outline,
    Browse,
    Waiting,
    Gantt,
    Decisions,
    /// These two are pages, and were tabs.
    Stack,
    Coverage,
}
words!(Tab);

/// What edits an item's body in the terminal UI, as `tui.editor` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr, EnumString, VariantArray, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum Editor {
    /// The one here.
    Default,
    /// The one here, with vim's keys.
    Vim,
    /// `$VISUAL`, or `$EDITOR`, on the whole file.
    External,
}
words!(Editor);

impl Setting {
    pub fn named(name: &str) -> Option<Setting> {
        Self::ALL.iter().copied().find(|s| s.name() == name)
    }

    fn default(self) -> Value {
        let word = |w: &str| Value::Str(w.to_owned());
        match self {
            Setting::IdPrefix => word("T"),
            Setting::RandomLength => Value::Int(2),
            Setting::StaleDays => Value::Int(14),
            Setting::Trailers => {
                yaml::load("{fixes: done, closes: done, verified: done, starts: in-progress, hands-off: handed-off, refs: null, see: null}")
                    .unwrap_or(Value::Null)
            }
            Setting::BranchesWindowDays => Value::Int(90),
            Setting::TuiCatchupDays => Value::Int(14),
            Setting::TuiCatchupCommits => Value::Int(20),
            Setting::BranchesTrailer => Value::Bool(true),
            Setting::BranchesPattern => word("{me}/{id}-{slug}"),
            Setting::WorkHoursPerDay => Value::Int(8),
            Setting::WorkDays => Value::List(["mon", "tue", "wed", "thu", "fri"].map(word).to_vec()),
            Setting::GanttWorkers => word("assigned"),
            Setting::GraphDirection => word("TB"),
            Setting::GraphDetail | Setting::TuiHideDone => Value::Bool(false),
            Setting::TuiFoldDone => Value::Bool(true),
            Setting::TuiEditor => word(Editor::Default.word()),
            Setting::GraphTheme => word("light"),
            Setting::ReportSortMilestones => word(MilestoneOrder::default().word()),
            Setting::ReportSortItems => word(ItemOrder::default().word()),
            Setting::GraphColors
            | Setting::ReportColors
            | Setting::Keys
            | Setting::LabelGroups
            | Setting::Sites => Value::Map(Map::default()),
            Setting::TuiOpeningTab => word(Tab::Auto.word()),
            Setting::Releases
            | Setting::DefaultSite
            | Setting::BranchesMain
            | Setting::GraphFont
            | Setting::GraphRenderer
            | Setting::ReportTitle
            | Setting::ReportLogo
            | Setting::TuiOpeningTeam
            | Setting::Me
            | Setting::Timezone => Value::Null,
        }
    }

    /// What a file says of this setting, as the number or the switch that it is, if it can be taken for one.
    fn read(self, said: &Value) -> Value {
        let text = said.as_str().unwrap_or_default();
        let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        let whole = || {
            (digits(text) && !text.starts_with('0'))
                .then(|| text.parse().ok())
                .flatten()
                .map(Value::Int)
        };
        let found = match self {
            Setting::RandomLength if text == "0" => Some(Value::Int(0)),
            Setting::RandomLength => whole(),
            Setting::StaleDays
            | Setting::BranchesWindowDays
            | Setting::GanttWorkers
            | Setting::TuiCatchupDays
            | Setting::TuiCatchupCommits => whole(),
            Setting::WorkHoursPerDay => whole().or_else(|| {
                text.split_once('.')
                    .filter(|(a, b)| digits(a) && digits(b))
                    .and_then(|_| text.parse().ok())
                    .map(Value::Float)
            }),
            Setting::BranchesTrailer | Setting::GraphDetail | Setting::TuiHideDone | Setting::TuiFoldDone => {
                match text.to_lowercase().as_str() {
                    "true" | "yes" | "on" => Some(Value::Bool(true)),
                    "false" | "no" | "off" => Some(Value::Bool(false)),
                    _ => None,
                }
            }
            _ => None,
        };
        found.unwrap_or_else(|| said.clone())
    }

    /// What's wrong with a value for this setting, if anything.
    fn problem(self, value: &Value) -> Option<String> {
        let one_of = |words: &[&str]| {
            (!value.as_str().is_some_and(|v| words.contains(&v)))
                .then(|| format!("must be one of {}", words.join(", ")))
        };
        let count = matches!(value, Value::Int(n) if *n > 0);
        let said = |fine: bool, why: &str| (!fine).then(|| why.to_owned());
        match self {
            Setting::IdPrefix => match value.as_str() {
                Some(prefix) => prefix_problem(prefix).map(str::to_owned),
                None => prefix_problem("").map(str::to_owned),
            },
            Setting::RandomLength => said(
                matches!(value, Value::Int(0..=8)),
                "must be a whole number from 0, for none, to 8",
            ),
            Setting::StaleDays | Setting::BranchesWindowDays | Setting::TuiCatchupDays | Setting::TuiCatchupCommits => {
                said(count, "must be a whole number above 0")
            }
            Setting::WorkHoursPerDay => said(day_of(value).is_some(), DAY_PROBLEM),
            Setting::WorkDays => said(days_of(value).is_some(), DAYS_PROBLEM),
            Setting::GanttWorkers => said(
                count || matches!(value.as_str(), Some("all" | "assigned")),
                "must be a whole number above 0, assigned, or all",
            ),
            Setting::Releases
            | Setting::DefaultSite
            | Setting::BranchesMain
            | Setting::TuiOpeningTeam
            | Setting::Me => said(
                value.as_str().is_some_and(|t| !t.trim().is_empty()),
                "must be some text",
            ),
            Setting::Timezone => said(
                value.as_str().is_some_and(|name| TimeZone::get(name).is_ok()),
                "must be a time zone's name, like Europe/Berlin, America/Chicago, or UTC",
            ),
            Setting::BranchesTrailer | Setting::GraphDetail | Setting::TuiHideDone | Setting::TuiFoldDone => {
                said(matches!(value, Value::Bool(_)), "must be true or false")
            }
            Setting::GraphDirection => one_of(&["TB", "LR"]),
            Setting::GraphTheme => one_of(GRAPH_THEMES),
            Setting::ReportSortMilestones => one_of(MilestoneOrder::WORDS),
            Setting::ReportSortItems => one_of(ItemOrder::WORDS),
            Setting::GraphRenderer => one_of(&["mermaid", "graphviz", "auto"]),
            Setting::TuiOpeningTab => one_of(Tab::WORDS),
            Setting::TuiEditor => one_of(Editor::WORDS),
            Setting::GraphFont => said(
                value.as_str().is_some_and(|t| {
                    t.starts_with(|c: char| c.is_ascii_alphanumeric())
                        && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b' ' || b == b'-')
                }),
                "a font name, like Inter or IBM Plex Sans",
            ),
            Setting::Trailers => trailers_problem(value),
            Setting::LabelGroups => groups_problem(value),
            Setting::Sites => sites::sites_problem(value),
            Setting::BranchesPattern => pattern_problem(value),
            Setting::GraphColors => colors_problem(value),
            Setting::ReportTitle => said(
                value
                    .as_str()
                    .is_some_and(|t| !t.trim().is_empty() && !t.contains('\n')),
                "must be some text, on one line",
            ),
            Setting::ReportLogo => said(
                value.as_str().is_some_and(reports::is_logo),
                "must be an .svg, .png, or .jpg in .plan/, by its path from there, like logo.svg",
            ),
            Setting::ReportColors => report_colors_problem(value),
            Setting::Keys => keys_problem(value),
        }
    }
}

/// The hours in a day as a setting or a person's `work` has them, if there can be so many.
pub(crate) fn day_of(value: &Value) -> Option<f64> {
    hours_of(value).filter(|h| *h > 0.0 && *h <= 24.0)
}

pub(crate) const DAY_PROBLEM: &str = "must be a number of hours above 0, and no more than 24";
pub(crate) const DAYS_PROBLEM: &str = "must list the days that are worked, like [mon, tue, wed, thu]";

fn hours_of(value: &Value) -> Option<f64> {
    match value {
        Value::Int(n) => i32::try_from(*n).ok().map(f64::from),
        Value::Float(n) => Some(*n),
        _ => None,
    }
}

/// The days a list names, from Monday: None if it names none, or something else.
pub(crate) fn days_of(value: &Value) -> Option<[bool; 7]> {
    let named = value.as_strings().filter(|days| !days.is_empty())?;
    named
        .iter()
        .all(|d| WorkWeek::DAYS.contains(d))
        .then(|| WorkWeek::DAYS.map(|d| named.contains(&d)))
}

fn trailers_problem(value: &Value) -> Option<String> {
    let Some(map) = value.as_map().filter(|m| !m.is_empty()) else {
        return Some(
            "must map trailer names to what they do, like {fixes: done, starts: in-progress, refs: null}".to_owned(),
        );
    };
    map.iter().find_map(|(name, effect)| {
        let named = name
            .as_str()
            .is_some_and(|n| n.bytes().any(|b| b != b'-') && n.chars().all(|c| c == '-' || c.is_alphanumeric()));
        if !named {
            return Some(format!("'{name}' isn't a trailer name"));
        }
        // Git and others write these, as `git commit -s` does, and what follows is a person.
        if name.as_str().is_some_and(|n| n.to_lowercase().ends_with("-by")) {
            return Some(format!("{name} names a person, not an item"));
        }
        let fine =
            matches!(effect, Value::Null) || matches!(effect.as_str(), Some("done" | "in-progress" | "handed-off"));
        (!fine).then(|| format!("{name}: must be done, in-progress, handed-off, or null to only mention"))
    })
}

fn pattern_problem(value: &Value) -> Option<String> {
    let Some(pattern) = value.as_str().filter(|p| p.contains("{id}")) else {
        return Some(
            "a branch name with {id} in it, and {me} and {slug} if you like, like {me}/{id}-{slug}".to_owned(),
        );
    };
    let holes = pattern
        .split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(hole, _)| hole));
    let mut unknown: Vec<&str> = holes.filter(|h| !matches!(*h, "me" | "id" | "slug")).collect();
    unknown.sort_unstable();
    unknown
        .first()
        .map(|h| format!("{{{h}}} isn't something a branch name can hold: {{me}}, {{id}} or {{slug}}"))
}

/// A set of labels that an item has at most one of: `type: [bug, feature]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelGroup {
    /// What it's called, and asked for in a query: `type:bug`.
    pub name: String,
    pub labels: Vec<String>,
    /// Whether every open task should have one: it's warned of if it hasn't.
    pub required: bool,
}

impl LabelGroup {
    /// The one of its labels that this list has first, if any.
    pub fn chosen<'l>(&self, labels: &'l [String]) -> Option<&'l String> {
        labels.iter().find(|l| self.labels.contains(l))
    }

    /// Whether an item of this kind should have one. Only tasks: a milestone or a decision may, but it's of no type
    /// that work is.
    pub fn is_required_of(&self, kind: Kind) -> bool {
        self.required && kind == Kind::Task
    }
}

fn is_yes(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Str(text) => match text.to_lowercase().as_str() {
            "true" | "yes" | "on" => Some(true),
            "false" | "no" | "off" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// A group as it's written, short or long: its labels, and whether it's required.
fn group_of(value: &Value) -> std::result::Result<(Vec<&str>, bool), String> {
    let shape = "a list of labels, or {labels: [...], required: true}";
    if let Some(labels) = value.as_strings() {
        return Ok((labels, false));
    }
    let Some(map) = value.as_map() else {
        return Err(format!("must be {shape}"));
    };
    if let Some((key, _)) = map
        .iter()
        .find(|(k, _)| !matches!(k.as_str(), Some("labels" | "required")))
    {
        return Err(format!("'{key}' isn't part of a group: a group is {shape}"));
    }
    let labels = map
        .get("labels")
        .and_then(Value::as_strings)
        .ok_or(format!("must be {shape}"))?;
    let required = match map.get("required") {
        None => false,
        Some(said) => is_yes(said).ok_or("required: must be true or false")?,
    };
    Ok((labels, required))
}

fn groups_problem(value: &Value) -> Option<String> {
    let Some(map) = value.as_map() else {
        return Some("must map each group's name to its labels, like {type: [bug, feature, chore]}".to_owned());
    };
    let mut seen: BTreeMap<&str, String> = BTreeMap::new();
    for (name, group) in map.iter() {
        let name = name.to_string();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_lowercase()) {
            return Some(format!(
                "'{name}': a group's name is lower-case letters, to be asked for as {name}:..."
            ));
        }
        // Plans had groups called team before searches had teams, and keep them.
        if Field::parse(&name).is_some_and(|f| f != Field::Team) {
            return Some(format!(
                "'{name}' is a field of a query already, so it can't name a group"
            ));
        }
        let (labels, _) = match group_of(group) {
            Ok(found) => found,
            Err(why) => return Some(format!("{name}: {why}")),
        };
        if labels.is_empty() {
            return Some(format!("{name}: has no labels"));
        }
        for label in labels {
            if let Some(why) = crate::format::parse::label_problem(label) {
                return Some(format!("{name}: {why}"));
            }
            if let Some(other) = seen.insert(label, name.clone()) {
                let why = if other == name { "twice" } else { "in two groups" };
                return Some(format!("{label} is {why}: {other} and {name}"));
            }
        }
    }
    None
}

fn keys_problem(value: &Value) -> Option<String> {
    let Some(map) = value.as_map() else {
        return Some("must map actions to keys, like {status: s, watch: W}".to_owned());
    };
    map.iter()
        .find(|(_, key)| !key.as_str().is_some_and(|k| !k.trim().is_empty()))
        .map(|(action, _)| format!("{action}: a key, like s, W, ctrl+e, or f2"))
}

/// A colour as `#abc` or `#aabbcc`.
pub(crate) fn is_hex(value: &Value) -> bool {
    value
        .as_str()
        .and_then(|v| v.strip_prefix('#'))
        .is_some_and(|d| matches!(d.len(), 3 | 6) && d.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// One set of colours per theme: {light: {...}, dark: {...}}, either or both.
fn colors_problem(value: &Value) -> Option<String> {
    let Some(map) = value.as_map().filter(|m| !m.is_empty()) else {
        return Some(
            "one set of colours per theme, like {light: {in-progress: {fill: '#fef3c7'}}, dark: {lines: '#94a3b8'}}"
                .to_owned(),
        );
    };
    map.iter().find_map(|(theme, colours)| {
        let name = theme.to_string();
        if GRAPH_STATUSES.contains(&name.as_str()) || GRAPH_CHROME.contains(&name.as_str()) {
            return Some(format!("one set per theme: put {name} under light: or dark:, like {{light: {{{name}: ...}}}}"));
        }
        if !GRAPH_THEMES.contains(&name.as_str()) {
            return Some(format!("'{name}' isn't a theme: light or dark"));
        }
        let Some(colours) = colours.as_map() else {
            return Some(format!(
                "{name}: must map what to colour to colours, like {{in-progress: {{fill: '#fef3c7'}}, lines: '#334155'}}"
            ));
        };
        colours.iter().find_map(|(key, value)| colour_problem(&key.to_string(), value)).map(|why| format!("{name}.{why}"))
    })
}

/// `{light: {accent: '#0b6bcb'}, dark: {...}}`, either or both.
fn report_colors_problem(value: &Value) -> Option<String> {
    let parts = reports::PARTS.join(", ");
    let Some(map) = value.as_map().filter(|m| !m.is_empty()) else {
        return Some(
            "one set of colours per theme, like {light: {accent: '#0b6bcb'}, dark: {accent: '#58a6ff'}}".to_owned(),
        );
    };
    map.iter().find_map(|(theme, colours)| {
        let theme = theme.to_string();
        if reports::PARTS.contains(&theme.as_str()) {
            return Some(format!(
                "one set per theme: put {theme} under light: or dark:, like {{light: {{{theme}: '#0b6bcb'}}}}"
            ));
        }
        if !GRAPH_THEMES.contains(&theme.as_str()) {
            return Some(format!("'{theme}' isn't a theme: light or dark"));
        }
        let Some(colours) = colours.as_map() else {
            return Some(format!(
                "{theme}: must map what to colour to colours, like {{accent: '#0b6bcb'}}"
            ));
        };
        colours.iter().find_map(|(key, colour)| {
            if !key.as_str().is_some_and(|k| reports::PARTS.contains(&k)) {
                return Some(format!("{theme}: '{key}' isn't something to colour: one of {parts}"));
            }
            (!is_hex(colour)).then(|| format!("{theme}.{key}: a colour like '#3b82f6'"))
        })
    })
}

fn colour_problem(key: &str, value: &Value) -> Option<String> {
    if GRAPH_CHROME.contains(&key) {
        return (!is_hex(value)).then(|| format!("{key}: a colour like '#3b82f6'"));
    }
    if !GRAPH_STATUSES.contains(&key) {
        return Some(format!(
            "'{key}' isn't something to colour: one of {}",
            text::join(GRAPH_STATUSES.iter().chain(&GRAPH_CHROME), ", ")
        ));
    }
    let Some(parts) = value.as_map().filter(|m| !m.is_empty()) else {
        return Some(format!(
            "{key}: any of {}, like {{fill: '#fef3c7', border: '#d97706'}}",
            GRAPH_PARTS.join(", ")
        ));
    };
    parts.iter().find_map(|(part, colour)| {
        if !part.as_str().is_some_and(|p| GRAPH_PARTS.contains(&p)) {
            return Some(format!("{key}.{part}: must be one of {}", GRAPH_PARTS.join(", ")));
        }
        (!is_hex(colour)).then(|| format!("{key}.{part}: a colour like '#3b82f6'"))
    })
}

/// Where a setting's value came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Default,
    File(PathBuf),
    CommandLine,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Source::Default => f.write_str("default"),
            Source::File(path) => write!(f, "{}", path.display()),
            Source::CommandLine => f.write_str("command line"),
        }
    }
}

/// How many people there are, for the schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Workers {
    Limit(usize),
    /// As many as have open work, or one.
    Assigned,
    All,
}

impl fmt::Display for Workers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Workers::Limit(n) => f.write_str(&text::count(*n, "worker")),
            Workers::Assigned => f.write_str("as many workers as have open work"),
            Workers::All => f.write_str("as many workers as the work allows"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    values: BTreeMap<Setting, (Value, Source)>,
    pub repo_path: Option<PathBuf>,
    pub user_path: Option<PathBuf>,
    pub sites: Sites,
    /// Why nothing may be written to the plan, if it isn't in this version's format.
    pub other_format: Option<OtherFormat>,
}

/// Settings, and the problems with the files they're from. The repository's are part of the plan, so
/// `check` fails for them, but for a setting that a newer hark may know. Only a wrong prefix, or a file that can't be
/// read, stops the plan being read: any other setting is as if it weren't set. Yours are warnings, since they affect
/// only you.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub config: Config,
    pub repo_problems: Vec<(Severity, String)>,
    pub user_problems: Vec<String>,
}

/// A settings file, and what it says, or why it can't be read.
type Given = (PathBuf, Said);

/// A plan's own settings file, if it has one.
fn given(storage: &dyn Storage, held: impl Fn(&str) -> Option<Said>) -> Option<Given> {
    REPO_FILES.iter().find_map(|name| {
        Some((
            storage
                .directory()
                .map_or_else(|| PathBuf::from(name), |d| d.join(name)),
            held(name)?,
        ))
    })
}

/// The settings for a plan; with none, only yours.
pub(crate) fn load(storage: Option<&dyn Storage>, env: &Env) -> Loaded {
    settle(storage.and_then(|s| given(s, |name| s.text(name))), env)
}

/// The settings for a plan if its files were to hold these; None if none of them is its settings.
pub(crate) fn with_overlay(storage: &dyn Storage, changes: &Overlay, env: &Env) -> Option<Loaded> {
    if !REPO_FILES.iter().any(|name| changes.contains_key(*name)) {
        return None;
    }
    let held = |name: &str| match changes.get(name) {
        Some(data) => data
            .as_ref()
            .map(|d| String::from_utf8(d.clone()).map_err(|e| e.to_string())),
        None => storage.text(name),
    };
    Some(settle(given(storage, held), env))
}

fn settle(repo: Option<Given>, env: &Env) -> Loaded {
    let values = Setting::ALL
        .iter()
        .map(|s| (*s, (s.default(), Source::Default)))
        .collect();
    let mut config = Config {
        values,
        repo_path: repo.as_ref().map(|(path, _)| path.clone()),
        user_path: env.user_file(),
        sites: Sites::default(),
        other_format: None,
    };
    let user = config.user_path.clone().filter(|p| p.is_file()).map(|p| {
        let text = fs::read_to_string(&p).map_err(|e| e.to_string());
        (p, text)
    });
    let mut repo_problems = config.take(repo, Scope::Personal, "your personal file");
    let user_problems = config.take(user, Scope::Plan, "the repository's .plan/config.yml");
    let user_problems = user_problems.into_iter().map(|(_, why)| why).collect();
    for (setting, value) in &env.overrides {
        let value = match value {
            OverrideValue::Number(n) => Value::Int(*n),
            OverrideValue::Text(t) => Value::Str(t.clone()),
        };
        config.values.insert(*setting, (value, Source::CommandLine));
    }
    let usual = config.text(Setting::DefaultSite).map(str::to_owned);
    config.sites = Sites::new(config.value(Setting::Sites), usual.as_deref());
    if let Some(usual) = usual.filter(|u| !config.sites.names().contains(&u.as_str())) {
        let names = config.sites.names().join(", ");
        let why = format!("default_site: there's no site named '{usual}'; there's {names}");
        repo_problems.push((Severity::Slip, why));
    }
    Loaded {
        config,
        repo_problems,
        user_problems,
    }
}

impl Config {
    /// Take what a file sets. A setting in scope `not_here` belongs in the `other` file.
    fn take(&mut self, said: Option<Given>, not_here: Scope, other: &str) -> Vec<(Severity, String)> {
        let Some((path, text)) = said else {
            return Vec::new();
        };
        let is_the_plans = not_here == Scope::Personal;
        let mut unreadable = |why: String| {
            if is_the_plans {
                self.other_format = Some(OtherFormat::Unknown(why.clone()));
            }
            why
        };
        let data = match text.and_then(|t| yaml::load(&t).map_err(|e| e.to_string())) {
            Err(e) => return vec![(Severity::Error, format!("can't read it: {}", unreadable(e)))],
            Ok(data) => match data.to_map() {
                Some(map) => map,
                None => return vec![(Severity::Error, unreadable(NO_MAPPING.to_owned()))],
            },
        };
        let mut given = Vec::new();
        flatten(&data, "", &mut given);
        let mut problems = Vec::new();
        let mut known: Vec<&str> = Setting::ALL.iter().map(|s| s.name()).collect();
        if is_the_plans {
            known.push(FORMAT);
            self.other_format = OtherFormat::in_settings(&data);
        }
        for (name, value) in given {
            if is_the_plans && name.split('.').next() == Some(FORMAT) {
                continue;
            }
            let Some(setting) = Setting::named(&name) else {
                let (severity, why) = report::unknown("setting", &name, &known);
                problems.push((severity, format!("{why} (`{NAME} config` lists them)")));
                continue;
            };
            if setting.scope() == not_here {
                let why = format!("'{name}' belongs in {other}, so it's ignored here");
                problems.push((Severity::Slip, why));
                continue;
            }
            let value = setting.read(value);
            if let Some(wrong) = setting.problem(&value) {
                // Without the right prefix, no file's name says what its id is.
                let severity = match setting {
                    Setting::IdPrefix => Severity::Error,
                    _ => Severity::Slip,
                };
                problems.push((severity, format!("{name}: {wrong}")));
            } else {
                self.values.insert(setting, (value, Source::File(path.clone())));
            }
        }
        match &self.other_format {
            // The rest is for a version that knows the format to judge.
            Some(other) if is_the_plans => vec![(Severity::Error, other.to_string())],
            _ => problems,
        }
    }

    /// The name of the plan's settings file, or of the one it would have.
    pub(crate) fn repo_file(&self) -> String {
        let name = self.repo_path.as_deref().and_then(Path::file_name);
        name.map_or_else(|| REPO_FILES[0].to_owned(), |n| n.to_string_lossy().into_owned())
    }

    pub fn value(&self, setting: Setting) -> &Value {
        self.values.get(&setting).map_or(&Value::Null, |(v, _)| v)
    }

    pub fn source(&self, setting: Setting) -> &Source {
        self.values.get(&setting).map_or(&Source::Default, |(_, s)| s)
    }

    /// A setting that is text, or nothing.
    pub fn text(&self, setting: Setting) -> Option<&str> {
        self.value(setting).as_str()
    }

    pub fn flag(&self, setting: Setting) -> bool {
        matches!(self.value(setting), Value::Bool(true))
    }

    fn days(&self, setting: Setting) -> i64 {
        match self.value(setting) {
            Value::Int(n) => i64::try_from(*n).unwrap_or(i64::MAX),
            _ => 0,
        }
    }

    pub fn id_prefix(&self) -> &str {
        self.text(Setting::IdPrefix).unwrap_or("T")
    }

    pub fn me(&self) -> Option<String> {
        self.text(Setting::Me).map(str::to_owned)
    }

    /// The zone to show times in. What's kept of a time is always in UTC.
    pub fn zone(&self) -> TimeZone {
        self.text(Setting::Timezone)
            .and_then(|name| TimeZone::get(name).ok())
            .unwrap_or_else(TimeZone::system)
    }

    pub fn week(&self) -> WorkWeek {
        let hours = hours_of(self.value(Setting::WorkHoursPerDay));
        hours
            .zip(days_of(self.value(Setting::WorkDays)))
            .and_then(|(h, days)| WorkWeek::new(h, days))
            .unwrap_or_default()
    }

    pub fn editor(&self) -> Editor {
        self.text(Setting::TuiEditor)
            .and_then(Editor::parse)
            .unwrap_or(Editor::Default)
    }

    pub fn random_length(&self) -> usize {
        match self.value(Setting::RandomLength) {
            Value::Int(n) => usize::try_from(*n).unwrap_or(0),
            _ => 0,
        }
    }

    pub fn stale_days(&self) -> i64 {
        self.days(Setting::StaleDays)
    }

    pub fn window_days(&self) -> i64 {
        self.days(Setting::BranchesWindowDays)
    }

    /// How far back the Catch-up page goes with no break to start from.
    pub fn catchup_goes_back(&self) -> Last {
        let many = |setting| usize::try_from(self.days(setting)).unwrap_or(usize::MAX);
        Last {
            days: many(Setting::TuiCatchupDays),
            commits: many(Setting::TuiCatchupCommits),
        }
    }

    pub fn workers(&self) -> Workers {
        match self.value(Setting::GanttWorkers) {
            Value::Int(n) => Workers::Limit(usize::try_from(*n).unwrap_or(usize::MAX)),
            said if said.as_str() == Some("all") => Workers::All,
            _ => Workers::Assigned,
        }
    }

    /// The groups of labels, in the order they're written.
    pub fn label_groups(&self) -> Vec<LabelGroup> {
        let map = self.value(Setting::LabelGroups).as_map();
        map.into_iter()
            .flat_map(Map::iter)
            .filter_map(|(name, group)| {
                let (labels, required) = group_of(group).ok()?;
                Some(LabelGroup {
                    name: name.to_string(),
                    labels: labels.into_iter().map(str::to_owned).collect(),
                    required,
                })
            })
            .collect()
    }

    /// Commit trailers, in lower case, and the status each gives an item; None only mentions it.
    pub fn trailers(&self) -> Vec<(String, Option<Status>)> {
        let map = self.value(Setting::Trailers).as_map();
        map.into_iter()
            .flat_map(Map::iter)
            .map(|(name, effect)| (name.to_string().to_lowercase(), effect.as_str().and_then(Status::parse)))
            .collect()
    }
}

/// `{graph: {direction: LR}}` as `graph.direction`: LR. A mapping that is itself a setting's value,
/// such as trailers and keys, stays whole, and so does one that no setting is in.
fn flatten<'m>(data: &'m Map, prefix: &str, out: &mut Vec<(String, &'m Value)>) {
    for (key, value) in data.iter() {
        let name = format!("{prefix}{key}");
        let within = format!("{name}.");
        match value {
            Value::Map(inner) if Setting::ALL.iter().any(|s| s.name().starts_with(&within)) => {
                flatten(inner, &within, out)
            }
            _ => out.push((name, value)),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::disallowed_methods, clippy::unwrap_used)]
    use super::*;

    fn with(repo: &str, user: &str) -> Loaded {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("config.yml"), repo).unwrap();
        fs::write(dir.path().join("mine"), user).unwrap();
        load(
            Some(&crate::storage::Disk::at(dir.path())),
            &Env {
                config: Some(dir.path().join("mine")),
                ..Env::default()
            },
        )
    }

    #[test]
    fn yours_wins_where_either_may_set() {
        let got = with(
            "graph: {direction: LR, theme: dark}\nstale_days: 3",
            "graph.direction: TB\nme: ana",
        );
        assert_eq!(
            (
                got.config.text(Setting::GraphDirection),
                got.config.text(Setting::GraphTheme)
            ),
            (Some("TB"), Some("dark"))
        );
        assert_eq!((got.config.stale_days(), got.config.me().as_deref()), (3, Some("ana")));
        assert!(got.repo_problems.is_empty() && got.user_problems.is_empty(), "{got:?}");
    }

    #[test]
    fn problems_name_the_setting() {
        let got = with(
            "me: ana\nnope: 1\nstale_days: -1\nbranches: {pattern: 'x{id}{y}'}",
            "id_prefix: X\ngraph: {colors: {light: {done: {fill: red}}}}",
        );
        assert_eq!(
            got.repo_problems,
            [
                (
                    Severity::Slip,
                    "'me' belongs in your personal file, so it's ignored here"
                ),
                (
                    Severity::Warning,
                    "unknown setting 'nope'; a newer hark may know it (`hark config` lists them)"
                ),
                (Severity::Slip, "stale_days: must be a whole number above 0"),
                (
                    Severity::Slip,
                    "branches.pattern: {y} isn't something a branch name can hold: {me}, {id} or {slug}"
                ),
            ]
            .map(|(severity, why)| (severity, why.to_owned()))
        );
        assert_eq!(
            got.user_problems,
            [
                "'id_prefix' belongs in the repository's .plan/config.yml, so it's ignored here",
                "graph.colors: light.done.fill: a colour like '#3b82f6'",
            ]
        );
    }
}
