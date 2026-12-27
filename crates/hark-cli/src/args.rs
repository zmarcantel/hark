//! What can be typed after the program's name.

use std::path::PathBuf;

use clap::{ArgAction, ArgGroup, Args, Parser, Subcommand, ValueEnum};

use hark_core::{
    NAME,
    show::graph::{Choice, Direction, Image, Renderer, Shade},
    show::report::{ItemOrder, MilestoneOrder},
};

/// Items per section of `next`, unless -n or --all.
pub const NEXT_SHOWN: usize = 50;
/// Lines of `list`: a tree reads well longer than a list of what's next.
pub const LIST_SHOWN: usize = 200;

/// One of each command that takes any number of items, for its help and for putting a mistake right.
pub mod example {
    pub const STATUS: &str = concat!(hark_core::name!(), " status done T00004 T00005");
    pub const REQUIRE: &str = concat!(hark_core::name!(), " require --on T00003 T00004 T00005");
    pub const UNREQUIRE: &str = concat!(hark_core::name!(), " unrequire --on T00003 T00004");
    pub const END_WAIT: &str = concat!(hark_core::name!(), " unrequire T00004 --event 'supplier delivers'");
    pub const MOVE: &str = concat!(hark_core::name!(), " move --to T00001 T00004 T00005");
    pub const DROP: &str = concat!(hark_core::name!(), " drop 'not needed' T00004");
    pub const IMPACT: &str = concat!(hark_core::name!(), " impact L T00004 T00005");
    pub const ESTIMATE: &str = concat!(hark_core::name!(), " estimate 3d T00004 T00005");
    pub const DUE: &str = concat!(hark_core::name!(), " due 2027-02-26 T00004 T00005");
    pub const LABEL: &str = concat!(hark_core::name!(), " label add io,net T00004 T00005");
    pub const OWNER: &str = concat!(hark_core::name!(), " owner ana T00004 T00005");
    pub const ASSIGN: &str = concat!(hark_core::name!(), " assign add ana,me T00004 T00005");
    pub const WATCH: &str = concat!(hark_core::name!(), " watch add T00004 T00005");
}

#[derive(Debug, Parser)]
#[command(
    name = NAME,
    version,
    about = "Walk, check, and extend a plan kept as one Markdown file per item under .plan/tasks/.",
    long_about = "Walk, check, and extend a plan kept as one Markdown file per item under .plan/tasks/. With no command, opens the terminal UI; that needs a terminal, and is an error anywhere else.",
    disable_help_subcommand = true
)]
pub struct Cli {
    /// The plan directory (default: the nearest .plan/ above here)
    #[arg(long, global = true, value_name = "DIR")]
    pub dir: Option<PathBuf>,
    /// In-progress work untouched this long is stale (default: stale_days in the config, else 14)
    #[arg(long, global = true, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub stale_days: Option<u32>,
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// A change to any number of items.
#[derive(Debug, Subcommand)]
pub enum EachCommand {
    /// Set the status of items: todo, in-progress, handed-off, or done
    ///
    /// Handed off, a part of the work is done and someone else has the next: a review, a test, a fix that a review asks
    /// for. --assign says who, a person or a team, in place of whoever had it, who watches it from then on.
    #[command(after_help = format!("For example: {}", example::STATUS))]
    Status {
        #[command(flatten)]
        several: Several,
        /// done: finish everything under them too
        #[arg(long)]
        cascade: bool,
        /// done: what a decision among them came to, for its ## Outcome; repeat for several
        #[arg(long, value_name = "ITEM=TEXT")]
        answer: Vec<String>,
        /// The day it happened, if not today, as YYYY-MM-DD: when work started or finished
        #[arg(long, value_name = "DATE")]
        on: Option<String>,
        /// in-progress: who is doing it, instead of you if nobody is yet; handed-off: who has it now; repeat or separate with commas
        #[arg(long, value_name = "HANDLE", conflicts_with = "no_claim")]
        assign: Vec<String>,
        /// in-progress: don't assign it to you
        #[arg(long)]
        no_claim: bool,
        /// in-progress: even if someone else has it, or another worktree does
        #[arg(long)]
        force: bool,
        /// handed-off: why, in a few words
        #[arg(long, value_name = "TEXT")]
        why: Option<String>,
        /// handed-off: how much there is for the next one to do, like 4h, if not what the estimate has left
        #[arg(long, value_name = "DURATION")]
        remaining: Option<String>,
    },
    /// Make items require others, wait for something outside the plan, or put them on hold
    ///
    /// An event is something outside the plan, and a link is to something at an address, like an issue elsewhere or a
    /// parcel: either delays the item, and nothing under it. A hold is your own doing, and is on everything under the
    /// item too. None can be finished until it ends, but may be started and worked on. Given again with another day,
    /// the one that's there gets that day.
    ///
    /// A link is typed whole, or as a site has it: github:acme/parser#1234, where a pull request can be told from an
    /// issue with #pr/1234. The sites github, gitlab, and codeberg are always there, and the plan's settings can name
    /// others, and the one that's meant when none is named.
    #[command(after_help = format!("For example:\n  {}\n  {NAME} require T00004 --event 'supplier delivers' --expected 2027-03-03\n  {NAME} require T00004 --link github:acme/parser#1234 --what 'streaming support'\n  {NAME} require T00001 --hold 'waiting on budget' --review 2027-02-01", example::REQUIRE))]
    #[command(group = clap::ArgGroup::new("outside").args(["event", "link"]))]
    Require {
        #[command(flatten)]
        several: Several,
        /// What they require; repeat or separate with commas
        #[arg(long, value_name = "ITEM", conflicts_with_all = ["event", "link", "hold"])]
        on: Vec<String>,
        /// Something outside the plan that has to happen first
        #[arg(long, value_name = "WHAT", conflicts_with = "hold")]
        event: Option<String>,
        /// Something at an address that has to be done first: https://…, or as a site has it, like
        /// github:acme/parser#1234
        #[arg(long, value_name = "LINK", conflicts_with = "hold")]
        link: Option<String>,
        /// --link: what's there, in a few words; or none
        #[arg(long, value_name = "TEXT", requires = "link", conflicts_with_all = ["event", "hold"])]
        what: Option<String>,
        /// Put them on hold, with everything under them, saying why
        #[arg(long, value_name = "WHY")]
        hold: Option<String>,
        /// --event or --link: the day it's expected, or none. It ends when you say that it's over, and not on that day
        #[arg(long, value_name = "DATE", requires = "outside", conflicts_with = "hold")]
        expected: Option<String>,
        /// --hold: the first day that work may go on, when it ends by itself; or none
        #[arg(long, value_name = "DATE", requires = "hold", conflicts_with = "outside")]
        until: Option<String>,
        /// --hold: the day to look at it again, when its owner's standup says so; or none
        #[arg(long, value_name = "DATE", requires = "hold", conflicts_with = "outside")]
        review: Option<String>,
    },
    /// Remove requirements from items: other items, an event that has happened, a link to what's done, or a hold
    #[command(after_help = format!("For example:\n  {}\n  {}\n  {NAME} unrequire T00004 --link github:acme/parser#1234", example::UNREQUIRE, example::END_WAIT))]
    Unrequire {
        #[command(flatten)]
        several: Several,
        /// What they no longer require; repeat or separate with commas
        #[arg(long, value_name = "ITEM", conflicts_with_all = ["event", "link", "hold"])]
        on: Vec<String>,
        /// The event that has happened; it needn't be named if there's only one
        #[arg(long, value_name = "WHAT", num_args = 0..=1, default_missing_value = "", conflicts_with_all = ["link", "hold"])]
        event: Option<String>,
        /// The link to what's done, whole or as a site has it; it needn't be named if there's only one
        #[arg(long, value_name = "LINK", num_args = 0..=1, default_missing_value = "", conflicts_with = "hold")]
        link: Option<String>,
        /// The hold to lift; it needn't be named if there's only one
        #[arg(long, value_name = "WHY", num_args = 0..=1, default_missing_value = "")]
        hold: Option<String>,
    },
    /// Put items under a new parent
    #[command(after_help = format!("For example: {}", example::MOVE))]
    Move {
        #[command(flatten)]
        several: Several,
        /// The new parent
        #[arg(long, value_name = "PARENT")]
        to: Option<String>,
        /// Take them out of their parent instead
        #[arg(long)]
        top: bool,
    },
    /// Drop items, saying why, which is recorded under ## Notes; or as duplicates of another
    #[command(after_help = format!("For example: {}", example::DROP))]
    Drop {
        #[command(flatten)]
        several: Several,
        /// The item that these say again, instead of a reason; what required them requires that one
        #[arg(long, value_name = "ITEM")]
        duplicate_of: Option<String>,
    },
    /// Set how much items matter: XS, S, M, L, or XL; none removes it
    ///
    /// Of items where neither waits for the other, the greater impact comes first; then, of two with the same, the one
    /// with less left of its estimate. One with none counts as M, and comes after those that say M and have an estimate.
    /// `next` weighs what waits for an item too.
    #[command(after_help = format!("For example: {}", example::IMPACT))]
    Impact {
        #[command(flatten)]
        several: Several,
        /// Remove the impact; give none
        #[arg(long)]
        clear: bool,
    },
    /// Set items' estimate, or what remains of it; none removes it
    #[command(after_help = format!("For example: {}", example::ESTIMATE))]
    Estimate {
        #[command(flatten)]
        several: Several,
        /// What is left, like 1d; 0 is allowed; the total may then be left out
        #[arg(long, value_name = "DURATION")]
        remaining: Option<String>,
        /// Remove the estimate; give no total
        #[arg(long)]
        clear: bool,
    },
    /// Set items' due date; none removes it
    #[command(after_help = format!("For example: {}", example::DUE))]
    Due {
        #[command(flatten)]
        several: Several,
        /// Remove the due date; give no date
        #[arg(long)]
        clear: bool,
    },
    /// Add or remove labels; swap adds them too, each in place of any an item has from its group
    #[command(after_help = format!("For example: {}", example::LABEL))]
    Label {
        #[command(flatten)]
        several: Several,
    },
    /// Set who answers for items; none for nobody
    #[command(after_help = format!("For example: {}", example::OWNER))]
    Owner {
        #[command(flatten)]
        several: Several,
        /// Remove the owner; name nobody
        #[arg(long)]
        clear: bool,
    },
    /// Set who is doing items, or add or remove someone; none for nobody. With --teams, which teams have them
    ///
    /// What's under an item has its teams, unless it has some of its own. With neither, it has those of whoever it's assigned to.
    #[command(after_help = format!("For example:\n  {}\n  {NAME} assign --teams ux.mobile T00004", example::ASSIGN))]
    Assign {
        #[command(flatten)]
        several: Several,
        /// Teams instead of people: names from teams.yml
        #[arg(long)]
        teams: bool,
        /// Nobody is doing them, or no team has them of their own; name nobody
        #[arg(long)]
        clear: bool,
    },
    /// Add or remove who wants to hear about items: you, unless you name someone
    #[command(after_help = format!("For example: {}", example::WATCH))]
    Watch {
        #[command(flatten)]
        several: Several,
    },
}

impl EachCommand {
    /// Which items, and how it's typed.
    pub fn items(&self) -> (&Several, &'static str) {
        match self {
            EachCommand::Status { several, .. } => (several, example::STATUS),
            EachCommand::Require { several, .. } => (several, example::REQUIRE),
            EachCommand::Unrequire { several, .. } => (several, example::UNREQUIRE),
            EachCommand::Move { several, .. } => (several, example::MOVE),
            EachCommand::Drop { several, .. } => (several, example::DROP),
            EachCommand::Impact { several, .. } => (several, example::IMPACT),
            EachCommand::Estimate { several, .. } => (several, example::ESTIMATE),
            EachCommand::Due { several, .. } => (several, example::DUE),
            EachCommand::Label { several, .. } => (several, example::LABEL),
            EachCommand::Owner { several, .. } => (several, example::OWNER),
            EachCommand::Assign { several, .. } => (several, example::ASSIGN),
            EachCommand::Watch { several, .. } => (several, example::WATCH),
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Start a plan in this repository
    ///
    /// Creates .plan/ at the top of the repository (or --dir): tasks/, config.yml with the id prefix, a README.md for the reasoning, and people.yml with you in it. In a terminal it asks about whatever the flags don't settle. Anywhere else, or with --yes, it never asks: you're added if git knows you, and the git hooks are installed only with --hooks.
    Init(InitArgs),
    /// Validate every file; exit 1 on errors
    ///
    /// --new tells only what your work added since it left main (as the remote has it, after a fetch), or since the
    /// last commit on main itself, and exits 1 only for an error of its own.
    Check(CheckArgs),
    /// What a branch changes in the plan since it left main: each item, person, and team, field by field, the settings, and the problems it adds
    Review(ReviewArgs),
    /// Bring a big plan's store up to date (the git hooks do, after a pull)
    Index {
        /// Say nothing
        #[arg(long)]
        quiet: bool,
    },
    /// The tree in order, from the top or from one item
    List(ListArgs),
    /// Find items by words you remember, the likeliest first
    ///
    /// Looks in titles, labels, and bodies, for other endings of a word too; and, when that finds little, for words nearly like yours. --where elsewhere is exact.
    Search(SearchArgs),
    /// What is in progress, and what can start now
    ///
    /// Each section shows its most urgent: yours first, then the soonest due, then plan order. What's ready
    /// goes by how much it matters, by itself and by what waits for it: yours first, then what isn't early (its
    /// milestone waits for another), then pieces of something in progress, then the greatest impact it has or
    /// unlocks, the soonest due, and the least work left. No impact counts as M.
    Next(NextArgs),
    /// Items: what each requires, what it blocks, and its text
    Show {
        /// As JSON, one is an object, and several a list
        #[arg(required = true, value_name = "ITEM")]
        ids: Vec<String>,
        /// json is for scripts
        #[arg(long, value_enum, default_value_t)]
        format: Format,
        /// Only these fields of each item, like id,title,status; implies --format json
        #[arg(long, value_name = "FIELDS", value_delimiter = ',')]
        fields: Vec<String>,
    },
    /// Create a file with the next id; prints its path
    ///
    /// --from makes many at once, as one change: each line of JSON names its own fields, like {"name": "a", "title": "Parse it"} then {"title": "Test it", "requires": "a"}.
    New(NewArgs),
    /// What changed since the last working day, and where things stand
    Standup(StandupArgs),
    /// What the plan waits for outside of it, and what's on hold: for how long, how much that holds, and who to ask
    ///
    /// The oldest first, by when git first had it. What an item waits for from other items isn't here: list says that.
    Waiting(WaitingArgs),
    /// What happened while you were away: to what's yours, what was finished and decided, what's blocked now, and what moved
    ///
    /// It compares main as you last had it before your latest break, of three working days or more, with main as it was last fetched. It's about your work and your teams', and other teams' only where yours waits for it.
    Catchup(CatchupArgs),
    /// When an item is likely done, or every milestone, and with --since, when it was likely done then, and what moved it
    ///
    /// Without an item, it's a table of the open milestones; what moved a date is told for one item at a time. Compared
    /// with a branch, it's with where the two parted, and as of today.
    ///
    /// Each change to what it needs is made in turn to the plan as it was, to see what that does: so what they did adds up. Times are working time, as in estimates.
    Forecast(ForecastArgs),
    /// A page that says where the plan stands, for people without hark: its milestones, their dates, and what they wait for
    ///
    /// It has no text of any item, no commits, and no emails, and says who does what only with --people. Titles, and what's waited for, are in it as they're written, so look it over before it goes to anyone.
    Report(ReportArgs),
    /// The settings in effect, and where each comes from
    Config {
        /// The TUI actions you can bind, and their keys
        #[arg(long)]
        keys: bool,
    },
    /// The open work that involves you, or someone else
    Mine(MineArgs),
    /// How much work each person has left, or each team, by milestone, against when it's due
    ///
    /// What several people have is shared out evenly between them. What several teams have is under each, and once in the total.
    Workload(WorkloadArgs),
    /// List, add, edit, or remove people in people.yml
    ///
    /// With no action, everyone and what involves them. add and edit take fields as flags; with none, they open a form in $VISUAL or $EDITOR, or read the form from stdin when it isn't a terminal.
    People(PeopleArgs),
    /// List, add, edit, or remove teams in teams.yml
    ///
    /// With no action, every team, each under the one it's in, with who is in it.
    Teams {
        #[command(subcommand)]
        action: Option<TeamsAction>,
    },
    /// Open the plan in a terminal interface
    Tui {
        /// Open this item first
        item: Option<String>,
        /// Show only what is under this item
        #[arg(long, value_name = "ITEM")]
        root: Option<String>,
    },
    /// Move finished work that open work doesn't need into .plan/archive/
    Archive {
        /// These, with everything under them (default: all that can be)
        #[arg(value_name = "ITEM")]
        items: Vec<String>,
        /// List what would move, and move nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Bring archived items back, each with its whole tree
    Unarchive {
        #[arg(required = true, value_name = "ITEM")]
        items: Vec<String>,
        /// List what would come back, and move nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Git hooks that keep ids and links right through merges, merge items field by field, and act on trailers like `Fixes: T00012`
    Hooks {
        #[command(subcommand)]
        action: HookAction,
    },
    /// Give items new ids, fixing every reference
    Renumber {
        /// An id, a range like T00010..T00018, or a file name when two files share an id
        #[arg(required = true, value_name = "ITEM")]
        items: Vec<String>,
        /// The first new id; the rest follow in order (default: the next free ids)
        #[arg(long)]
        to: Option<String>,
        /// List the new ids, and change nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// What changed in the plan, and the commits that did it
    Since(SinceArgs),
    /// The dependency graph, as Mermaid, Graphviz DOT, SVG, or PDF
    Graph(GraphArgs),
    #[command(flatten)]
    Each(EachCommand),
    /// Change an item's title; the filename stays
    Title {
        id: String,
        title: String,
        /// Also change the old title in other items' links to it
        #[arg(long)]
        update_links: bool,
        /// Show the diff, and write nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Edit an item: the whole file in $EDITOR, or the body or one section from stdin
    ///
    /// With nothing piped in, opens the item in $VISUAL or $EDITOR. With text piped in, replaces the body. --section and --append work on one section, from stdin or, in a terminal, the editor. The '# id: title' heading and the '- Requires:' item are always rewritten from the frontmatter.
    Edit(EditArgs),
    /// Start a branch for an item, link one to it, or list branches and their items
    ///
    /// With an id: create a branch for that item, named by branches.pattern ({me}/{id}-{slug} unless the config says otherwise), switch to it, and claim the item: assign you and mark it in progress, as the branch's first edits, staged for you to commit. If the branch exists, just switch to it. `link` and `unlink` say which items a branch is for when neither its name nor its commits' trailers do; links are yours alone, kept in .git/. With nothing: recent branches with the items they're for.
    Branch(BranchArgs),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum Format {
    #[default]
    Text,
    Json,
}

/// How much to show.
#[derive(Debug, Clone, Copy, Args)]
pub struct Cap {
    /// Show this many (per section, where there are several)
    #[arg(short = 'n', long, value_name = "N", conflicts_with = "all")]
    pub count: Option<usize>,
    /// Show every one
    #[arg(long)]
    pub all: bool,
}

impl Cap {
    /// How many to show: -n, else everything with --all or as JSON, else the default.
    pub fn limit(self, default: usize, format: Format) -> usize {
        match self.count {
            Some(count) => count,
            None if self.all || format == Format::Json => usize::MAX,
            None => default,
        }
    }
}

#[derive(Debug, Args)]
pub struct InitArgs {
    /// Ids are this and five hex digits: one to three letters, and a hyphen if you like (default: T)
    #[arg(long)]
    pub prefix: Option<String>,
    /// Add yourself to people.yml, from git's user.name and user.email
    #[arg(long, overrides_with = "no_me")]
    me: bool,
    /// Don't
    #[arg(long, overrides_with = "me")]
    no_me: bool,
    /// Install the git hooks that act on commit trailers
    #[arg(long, overrides_with = "no_hooks")]
    hooks: bool,
    /// Don't
    #[arg(long, overrides_with = "hooks")]
    no_hooks: bool,
    /// Create a first milestone
    #[arg(long, value_name = "TITLE")]
    pub milestone: Option<String>,
    /// Ask nothing, even in a terminal
    #[arg(short, long)]
    pub yes: bool,
}

/// What an option and its opposite come to: None if neither was given.
fn either(yes: bool, no: bool) -> Option<bool> {
    (yes || no).then_some(yes)
}

impl InitArgs {
    pub fn me(&self) -> Option<bool> {
        either(self.me, self.no_me)
    }

    pub fn hooks(&self) -> Option<bool> {
        either(self.hooks, self.no_hooks)
    }
}

/// A level of the tree, from 1.
fn levels(typed: &str) -> Result<usize, String> {
    match typed.parse() {
        Ok(0) => Err("1 is the top level alone; give one or more".to_owned()),
        Ok(n) => Ok(n),
        Err(_) => Err("not a whole number".to_owned()),
    }
}

/// How many a search shows: the likeliest come first.
pub const FOUND_SHOWN: usize = 20;

#[derive(Debug, Args)]
pub struct SearchArgs {
    /// Every one of these must be in an item
    #[arg(required = true, value_name = "WORD")]
    pub words: Vec<String>,
    #[command(flatten)]
    pub cap: Cap,
    /// Only todo and in-progress items
    #[arg(long)]
    pub open: bool,
    /// Only items matching a query, like 'label:io and is:ready'
    #[arg(long = "where", value_name = "QUERY")]
    pub query: Option<String>,
    /// json is for scripts, and holds everything unless -n says
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
    /// Only these fields of each item, like id,title,status; implies --format json
    #[arg(long, value_name = "FIELDS", value_delimiter = ',')]
    pub fields: Vec<String>,
}

#[derive(Debug, Args)]
pub struct ListArgs {
    /// Start from this item instead of the top
    pub root: Option<String>,
    #[command(flatten)]
    pub cap: Cap,
    /// Only this many levels: 1 is the top level, or the item, alone
    #[arg(long, value_name = "N", value_parser = levels)]
    pub depth: Option<usize>,
    /// Only todo and in-progress items
    #[arg(long)]
    pub open: bool,
    /// Only items with this label
    #[arg(long)]
    pub label: Option<String>,
    /// Only items matching a query, like 'label:io and is:ready'
    #[arg(long = "where", value_name = "QUERY")]
    pub query: Option<String>,
    /// With json, also what the matches are under, which is marked "matches": false
    #[arg(long)]
    pub parents: bool,
    /// json is for scripts, and holds everything that matches unless -n says
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
    /// Only these fields of each item, like id,title,status; implies --format json
    #[arg(long, value_name = "FIELDS", value_delimiter = ',')]
    pub fields: Vec<String>,
}

#[derive(Debug, Args)]
pub struct NextArgs {
    #[command(flatten)]
    pub cap: Cap,
    /// Start the first that's ready and that nobody has, and show it: no one else is given it, in any worktree of this clone; exit 3 if there's none
    #[arg(long, conflicts_with_all = ["count", "all"])]
    pub take: bool,
    /// Only items with this label
    #[arg(long)]
    pub label: Option<String>,
    /// Only items matching a query, like 'label:io and is:ready'
    #[arg(long = "where", value_name = "QUERY")]
    pub query: Option<String>,
    /// Only what involves someone, or me; theirs first
    #[arg(long = "for", value_name = "HANDLE", conflicts_with_all = ["team", "everyone"])]
    pub who: Option<String>,
    #[command(flatten)]
    pub teams: ShownTeams,
    /// json is for scripts, and holds everything unless -n says
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
    /// Only these fields of each item, like id,title,status; implies --format json
    #[arg(long, value_name = "FIELDS", value_delimiter = ',')]
    pub fields: Vec<String>,
}

#[derive(Debug, Args)]
pub struct WaitingArgs {
    #[command(flatten)]
    pub cap: Cap,
    /// Only on items matching a query, like 'in:T00001'
    #[arg(long = "where", value_name = "QUERY")]
    pub query: Option<String>,
    /// Only what someone, or me, would be asked about, or that's on an item of theirs
    #[arg(long = "for", value_name = "HANDLE", conflicts_with_all = ["team", "everyone"])]
    pub who: Option<String>,
    #[command(flatten)]
    pub teams: ShownTeams,
    /// json is for scripts, and holds everything unless -n says
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
}

#[derive(Debug, Args)]
pub struct WorkloadArgs {
    /// Only what someone, or me, has
    #[arg(long = "for", value_name = "HANDLE", conflicts_with_all = ["team", "everyone"])]
    pub who: Option<String>,
    #[command(flatten)]
    pub teams: ShownTeams,
    /// Only of items matching a query, like 'in:T00001'
    #[arg(long = "where", value_name = "QUERY")]
    pub query: Option<String>,
    /// json is for scripts, with times in hours
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
}

#[derive(Debug, Args)]
pub struct CatchupArgs {
    /// Only a milestone, or anything else with work under it: all of that and all it needs, whoever has it
    #[arg(value_name = "ID")]
    pub item: Option<String>,
    /// From when, like since's FROM (default: your last commit before your latest break, or the first day you were away)
    #[arg(long = "since", value_name = "FROM")]
    pub start: Option<String>,
    /// For someone else who was away
    #[arg(long = "for", value_name = "HANDLE")]
    pub who: Option<String>,
    /// Begin with where you were: what you have in progress, its last note and commits, and what's next. On by itself in a plan with nobody else
    #[arg(long)]
    pub mine: bool,
    #[command(flatten)]
    pub teams: ShownTeams,
    #[command(flatten)]
    pub cap: Cap,
    /// json is for scripts, and holds everything unless -n says
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
}

#[derive(Debug, Args)]
pub struct ForecastArgs {
    /// A milestone, or any other item; without one, every open milestone
    pub item: Option<String>,
    /// What to compare with: a tag, branch, or commit; a date like 2027-02-26; a time like 2w or 14d; last-release or previous-release
    #[arg(long, value_name = "FROM")]
    pub since: Option<String>,
    /// The plan as it is there, instead of here, in the same forms: a branch needn't be switched to
    #[arg(long, value_name = "TO")]
    pub until: Option<String>,
    #[command(flatten)]
    pub cap: Cap,
    /// json holds everything, with what moved nothing too
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
}

#[derive(Debug, Args)]
pub struct ReportArgs {
    /// Only this milestone, or any other item, with what's under it and what it needs
    pub item: Option<String>,
    /// Say what was finished, and which dates moved, since a tag, branch, or commit; a date like 2027-02-26; a time like 2w or 14d; last-release or previous-release
    #[arg(long, value_name = "FROM")]
    pub since: Option<String>,
    /// The plan as it was there, in the same forms, and all that was finished by then or since FROM
    #[arg(long, value_name = "TO")]
    pub until: Option<String>,
    /// How many levels of milestones to show, where some are inside others: 1 for only the outer ones, which then say how those inside are doing (default: all)
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub depth: Option<u32>,
    /// What order milestones are in, and what was finished in them: newest is the latest worked on, and late has the latest by its due date first (default: the project's setting, else newest)
    #[arg(long, value_parser = one_of(MilestoneOrder::WORDS, MilestoneOrder::parse))]
    pub sort_milestones: Option<MilestoneOrder>,
    /// What order the items of each are in; impact has the newest first of those that matter as much (default: the project's setting, else impact)
    #[arg(long, value_parser = one_of(ItemOrder::WORDS, ItemOrder::parse))]
    pub sort_items: Option<ItemOrder>,
    /// Only items matching a query; nothing else is named or counted
    #[arg(long = "where", value_name = "QUERY")]
    pub query: Option<String>,
    /// Say who does what, and whose days off make something late
    #[arg(long)]
    pub people: bool,
    /// Draw it with another template: a name, for .plan/templates/reports/NAME.html (or .md, or .csv, by the format), or a path
    #[arg(long, value_name = "NAME")]
    pub template: Option<String>,
    /// Print the template that hark uses for the format (html, md, or csv), to begin one from, and do nothing else
    #[arg(long, conflicts_with_all = ["item", "since", "until", "depth", "sort_milestones", "sort_items", "query", "people", "template", "output"])]
    pub print_template: bool,
    /// Default: from -o's extension, else a --template path's, else md
    #[arg(long, value_enum)]
    pub format: Option<ReportFormat>,
    /// Write here: .html, .md, .csv (a row for each item), or .json
    #[arg(short, long)]
    pub output: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, strum::IntoStaticStr)]
#[strum(serialize_all = "lowercase")]
pub enum ReportFormat {
    Html,
    Md,
    Csv,
    Json,
}

#[derive(Debug, Args)]
pub struct CheckArgs {
    /// Only what's new since this branch left main
    #[arg(long)]
    pub new: bool,
    /// Since it left this branch instead of main; implies --new
    #[arg(long, value_name = "BRANCH")]
    pub against: Option<String>,
    /// Also whether each trailer did what it says, like Fixes: T00012, in the commits since this one; --new does so for the branch's own
    #[arg(long, value_name = "FROM", conflicts_with_all = ["new", "against"])]
    pub commits: Option<String>,
    /// json lists each error and warning with its file and item
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
}

#[derive(Debug, Args)]
pub struct ReviewArgs {
    /// A branch, which a remote may have alone (default: the one checked out)
    pub branch: Option<String>,
    /// Since it left this branch instead of main
    #[arg(long, value_name = "BRANCH")]
    pub against: Option<String>,
    #[command(flatten)]
    pub cap: Cap,
    /// json holds everything
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
}

#[derive(Debug, Args)]
pub struct NewArgs {
    #[arg(required_unless_present = "from")]
    pub title: Option<String>,
    /// What goes under its heading, from a file or - for stdin, instead of what a new item starts with
    #[arg(long, value_name = "FILE")]
    pub body_file: Option<PathBuf>,
    /// Start with another template than its kind's: a name, for .plan/templates/tasks/NAME.md, or a path
    #[arg(long, value_name = "NAME", conflicts_with_all = ["body_file", "bare"])]
    pub template: Option<String>,
    /// Start with nothing under its heading
    #[arg(long, conflicts_with = "body_file")]
    pub bare: bool,
    /// Make many items in one change, from JSON: a list, or an object a line, from a file or - for stdin. Each has a
    /// title and may have name, kind, parent, labels, requires, impact, estimate, due, owner, assignees, teams, and body; parent and
    /// requires may give another's name
    #[arg(long, value_name = "FILE", conflicts_with_all = ["title", "body_file", "template", "bare", "milestone", "decision", "parent", "label", "requires", "impact", "estimate", "due", "owner", "assign", "team"])]
    pub from: Option<PathBuf>,
    /// Print each id instead of its file's path
    #[arg(long)]
    pub ids: bool,
    /// json gives each id and path
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
    /// Create a milestone instead of a task
    #[arg(long, conflicts_with = "decision")]
    pub milestone: bool,
    /// Create a decision instead of a task
    #[arg(long)]
    pub decision: bool,
    /// The item this one is part of
    #[arg(long)]
    pub parent: Option<String>,
    /// A label; repeat or separate with commas
    #[arg(long)]
    pub label: Vec<String>,
    /// An id; repeat or separate with commas
    #[arg(long)]
    pub requires: Vec<String>,
    /// How much it matters: XS, S, M, L, or XL
    #[arg(long)]
    pub impact: Option<String>,
    /// The total estimate, like 3d or 1d4h
    #[arg(long)]
    pub estimate: Option<String>,
    /// A due date, like 2027-02-26
    #[arg(long)]
    pub due: Option<String>,
    /// Who answers for it: a handle from people.yml, or me
    #[arg(long)]
    pub owner: Option<String>,
    /// Who is doing it; repeat or separate with commas
    #[arg(long)]
    pub assign: Vec<String>,
    /// A team that has it, from teams.yml; repeat or separate with commas
    #[arg(long)]
    pub team: Vec<String>,
    /// Show the files it would make, and make nothing
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Args)]
pub struct StandupArgs {
    /// Like since's FROM (default: the last working day)
    #[arg(long = "since", value_name = "FROM")]
    pub start: Option<String>,
    /// Someone else's (default: yours, when the plan knows you)
    #[arg(long = "for", value_name = "HANDLE", conflicts_with_all = ["team", "everyone"])]
    pub who: Option<String>,
    #[command(flatten)]
    pub teams: ShownTeams,
    /// Only items matching a query, like 'label:io and is:ready'
    #[arg(long = "where", value_name = "QUERY")]
    pub query: Option<String>,
    #[command(flatten)]
    pub cap: Cap,
    /// json is for scripts, and holds everything unless -n says
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
}

/// Whose work to show, or which people.
#[derive(Debug, Args)]
pub struct ShownTeams {
    /// Your teams', or those named: what they have themselves, and how much there is a level down and up. In a plan with no teams, everyone's
    #[arg(long, value_name = "TEAM", num_args = 0..=1, default_missing_value = "", conflicts_with = "everyone")]
    pub team: Option<String>,
    /// With --team: all the teams in those too, however deep, each with its own
    #[arg(long, requires = "team", conflicts_with = "everyone")]
    pub deep: bool,
    /// Everyone's, in any team or none
    #[arg(long)]
    pub everyone: bool,
}

/// How many of each in a standup: a person reads it aloud.
pub const STANDUP_SHOWN: usize = 10;
/// Of each team, in a standup for many: who leads them wants the worst of each, and has `--team` for the rest.
pub const EACH_TEAM_SHOWN: usize = 3;
/// Of decisions that nobody has, in one person's standup.
pub const UNOWNED_SHOWN: usize = 5;

#[derive(Debug, Args)]
pub struct MineArgs {
    /// A handle (default: you, from HARK_ME, me: in your config, or git's user.email)
    pub who: Option<String>,
    /// The same, as `next` and the others take it
    #[arg(long = "for", value_name = "HANDLE", conflicts_with = "who")]
    pub also_who: Option<String>,
    /// Show N per section (default: 50)
    #[arg(short = 'n', long, value_name = "N")]
    pub count: Option<usize>,
    /// Show every one, and finished work too
    #[arg(long)]
    pub all: bool,
    /// How far back to list their commits
    #[arg(long, default_value_t = 14)]
    pub days: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PeopleAction {
    Add,
    Edit,
    Remove,
    /// Days that someone doesn't work. When more are added, those that are over are tidied away, but for the latest
    Away,
}

#[derive(Debug, Args)]
pub struct PeopleArgs {
    #[arg(value_enum)]
    pub action: Option<PeopleAction>,
    /// Who: a handle, or me for edit and remove. For away, the days: each like 2027-05-14, or 2027-03-01..2027-03-12 for the first to the last, with commas between; of days that are over, only the latest are kept
    pub handle: Option<String>,
    /// away: who, if it isn't you
    #[arg(value_name = "WHO")]
    pub who: Option<String>,
    /// away: they work on these days after all
    #[arg(long)]
    pub back: bool,
    /// The days they work, like mon,tue, if not as the project does; none if they do
    #[arg(long, value_name = "DAYS")]
    pub days: Option<String>,
    /// The hours in a day of theirs, like 6; none for as many as the project's. An estimate's 1d is still the project's
    #[arg(long, value_name = "HOURS")]
    pub hours: Option<String>,
    #[arg(long)]
    pub name: Option<String>,
    /// Repeat for several; replaces the list on edit
    #[arg(long)]
    pub email: Vec<String>,
    /// What they're called in other software, to find them by; the service may be left out if nobody else has that name. Repeat for several, each with its service; replaces them on edit
    #[arg(long, value_name = "[SERVICE=]NAME")]
    pub username: Vec<String>,
    /// Their last day, like 2027-02-26, after which they're given no work; none for someone who's back
    #[arg(long, value_name = "DATE")]
    pub left: Option<String>,
    /// edit: a new handle, renamed everywhere it is used
    #[arg(long, value_name = "HANDLE")]
    pub rename: Option<String>,
    /// add: start from git's user.name and user.email
    #[arg(long)]
    pub me: bool,
    #[command(flatten)]
    pub teams: ShownTeams,
}

#[derive(Debug, Subcommand)]
pub enum TeamsAction {
    /// Add a team
    #[command(after_help = format!("For example: {NAME} teams add ux.mobile --member lee,kim --lead dana"))]
    Add {
        /// All of its name, after the name of the team it's in: ux.mobile is in ux
        name: String,
        /// Who does its work; repeat or separate with commas
        #[arg(long, value_name = "HANDLE")]
        member: Vec<String>,
        /// Who answers for its work; repeat or separate with commas
        #[arg(long, value_name = "HANDLE")]
        lead: Vec<String>,
        /// Show the diff, and write nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Change who is in a team, or what it's called
    #[command(after_help = format!("For example:\n  {NAME} teams edit ux.mobile --add-member sam --remove-member kim\n  {NAME} teams edit ux --rename design"))]
    Edit {
        name: String,
        /// Repeat or separate with commas, as for the others
        #[arg(long, value_name = "HANDLE")]
        add_member: Vec<String>,
        #[arg(long, value_name = "HANDLE")]
        remove_member: Vec<String>,
        #[arg(long, value_name = "HANDLE")]
        add_lead: Vec<String>,
        #[arg(long, value_name = "HANDLE")]
        remove_lead: Vec<String>,
        /// What it's called from now on, with every team below it. Items that have the old name mean this team
        #[arg(long, value_name = "NAME")]
        rename: Option<String>,
        /// Show the diff, and write nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Say or choose which teams --team shows you, besides those you're in
    ///
    /// Kept in git's config as hark.teams, for this clone and all its worktrees. It moves no dates, and views that it changes say so.
    #[command(after_help = format!("For example: {NAME} teams show +payments -ux.mobile.ios"))]
    Show {
        /// +TEAM to show one you aren't in, -TEAM to leave one out with all below it; instead of what was chosen before. none for only the teams you're in
        #[arg(value_name = "+TEAM|-TEAM", allow_hyphen_values = true, conflicts_with = "clear")]
        teams: Vec<String>,
        /// Choose nothing in this clone, and go by what it shares with others, if anything
        #[arg(long)]
        clear: bool,
    },
    /// Take a team out, or merge it into another
    ///
    /// Refused while an item has it or a team is below it, unless it's merged.
    #[command(after_help = format!("For example: {NAME} teams remove growth --into ads"))]
    Remove {
        name: String,
        /// The team that has its people, its items, and the teams below it from now on
        #[arg(long, value_name = "TEAM")]
        into: Option<String>,
        /// Show the diff, and write nothing
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum HookAction {
    /// Add this to the repository's git hooks
    Install,
    /// Take it out of those hooks, keeping anything else in them
    Uninstall,
    /// (run by git) Check a message's trailers
    CommitMsg { file: PathBuf },
    /// (run by git) Apply the last commit's trailers and amend it
    PostCommit,
    /// (run by git) Renumber colliding ids
    PostMerge {
        #[arg(default_value = "0")]
        squash: String,
    },
    /// (run by git) Renumber colliding ids after a rebase
    PostRewrite { kind: String },
    /// (run by git) Refuse to push two items with one id
    PrePush,
    /// (run by git) Merge two versions of an item, field by field
    MergeItem {
        base: PathBuf,
        ours: PathBuf,
        theirs: PathBuf,
        #[arg(default_value = "7")]
        size: usize,
        #[arg(default_value = "ours")]
        our_name: String,
        #[arg(default_value = "theirs")]
        their_name: String,
    },
    /// (run by git) Offer in-progress items as trailers
    PrepareCommitMsg {
        file: PathBuf,
        #[arg(default_value = "")]
        source: String,
        #[arg(default_value = "")]
        sha: String,
    },
}

#[derive(Debug, Args)]
pub struct SinceArgs {
    /// A tag, branch, or commit; a version like 0.6, for its tag; a date like 2027-02-26, as it began; a time like 2w, 14d, or 36h; last-release or previous-release
    #[arg(value_name = "FROM", required_unless_present = "until")]
    pub start: Option<String>,
    /// Where to stop, in the same forms, and with that in it (default: HEAD). Without FROM, it's everything up to there
    #[arg(long, value_name = "TO")]
    pub until: Option<String>,
    /// Which tags are releases, like 'v*' (default: the `releases` setting, else any tag)
    #[arg(long, value_name = "PATTERN")]
    pub tags: Option<String>,
    /// json holds everything, for release notes
    #[arg(long, value_enum, default_value_t)]
    pub format: Format,
    /// Only items involving someone, or me; and their other commits
    #[arg(long = "for", value_name = "HANDLE")]
    pub who: Option<String>,
    /// Only the counts, and the milestones finished
    #[arg(long)]
    pub summary: bool,
    #[command(flatten)]
    pub cap: Cap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, strum::IntoStaticStr)]
#[strum(serialize_all = "lowercase")]
pub enum GraphFormat {
    Mermaid,
    Dot,
    Svg,
    Png,
    Pdf,
}

impl GraphFormat {
    pub fn image(self) -> Option<Image> {
        match self {
            GraphFormat::Mermaid | GraphFormat::Dot => None,
            GraphFormat::Svg => Some(Image::Svg),
            GraphFormat::Png => Some(Image::Png),
            GraphFormat::Pdf => Some(Image::Pdf),
        }
    }

    pub fn word(self) -> &'static str {
        self.into()
    }
}

/// One of an enum's words, as clap reads it, with them all in the help and in what a mistake says.
fn one_of<T: Clone + Send + Sync + 'static>(
    words: &'static [&'static str],
    read: fn(&str) -> Option<T>,
) -> impl clap::builder::TypedValueParser<Value = T> {
    use clap::builder::TypedValueParser;
    clap::builder::PossibleValuesParser::new(words).try_map(move |word: String| read(&word).ok_or("not one of them"))
}

/// How a graph is drawn into an image.
fn renderer(word: &str) -> Option<Choice> {
    match word {
        "auto" => Some(Choice::Auto),
        _ => Renderer::parse(word).map(Choice::Only),
    }
}

#[derive(Debug, Args)]
pub struct GraphArgs {
    /// Only this item and what is under it
    pub root: Option<String>,
    /// Finished work too (default: open work only)
    #[arg(long)]
    pub all: bool,
    /// Only items matching a query, with their parents for context
    #[arg(long = "where", value_name = "QUERY")]
    pub query: Option<String>,
    /// Every arrow between items (default: an arrow between items in different boxes joins the boxes)
    #[arg(long)]
    pub detail: bool,
    /// TB: top to bottom (the default); LR: left to right
    #[arg(long, value_parser = one_of(Direction::WORDS, Direction::parse))]
    pub direction: Option<Direction>,
    /// light (the default), or dark
    #[arg(long, value_parser = one_of(Shade::WORDS, Shade::parse))]
    pub theme: Option<Shade>,
    /// Default: from -o's extension, else mermaid
    #[arg(long, value_enum)]
    pub format: Option<GraphFormat>,
    /// Write here: .mmd, .md (a fenced block), .dot or .gv, .svg, .png, or .pdf
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// For images: mermaid (mmdc), graphviz (dot), or auto: graphviz above 40 arrows; default: whichever is installed, mermaid first
    #[arg(long, value_parser = one_of(&["mermaid", "graphviz", "auto"], renderer))]
    pub renderer: Option<Choice>,
}

/// For a command that takes any number of items, last, after what to do to them. The words are told
/// apart when it runs, so that options may go anywhere among them, and a mistake can be answered with
/// an example.
#[derive(Debug, Clone, Args)]
pub struct Several {
    /// What to set, if the command sets one, then any number of items; all are changed, or none
    #[arg(value_name = "[VALUE] ITEM...", action = ArgAction::Append)]
    pub words: Vec<String>,
    /// Every item matching a query, instead of naming them; asks first in a terminal
    #[arg(long = "where", value_name = "QUERY")]
    pub query: Option<String>,
    /// With --where, don't ask
    #[arg(short, long)]
    pub yes: bool,
    /// Show the diff, and write nothing
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Args)]
#[command(group = ArgGroup::new("which").args(["section", "append"]))]
pub struct EditArgs {
    pub id: String,
    /// Replace the contents of '## NAME'
    #[arg(long, value_name = "NAME")]
    pub section: Option<String>,
    /// Add a paragraph to the end of '## NAME'
    #[arg(long, value_name = "NAME")]
    pub append: Option<String>,
    /// Create the section if it does not exist
    #[arg(long)]
    pub create: bool,
    /// Show the diff, and write nothing
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Args)]
pub struct BranchArgs {
    #[arg(value_name = "ID | link ID [BRANCH] | unlink ID [BRANCH]")]
    pub words: Vec<String>,
    /// Start the new branch here (default: where you are)
    #[arg(long = "from", value_name = "REF")]
    pub start: Option<String>,
    /// A new branch only: don't assign you or mark it in progress
    #[arg(long)]
    pub no_claim: bool,
    /// Even if someone else has the item, or another worktree does
    #[arg(long)]
    pub force: bool,
    /// List branches that aren't for any item too
    #[arg(long)]
    pub all: bool,
}
