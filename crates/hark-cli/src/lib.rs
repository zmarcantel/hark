//! The command line. Each command is a thin layer over hark-core, which the terminal UI shares.
//!
//! The terminal UI isn't a part of this: `main` is given the way to open it, so that neither needs the other.

mod about;
mod args;
mod branch;
mod edit;
mod history;
mod report;
mod show;
mod teams;
mod term;

use std::{
    ffi::OsString,
    io::{self, Stderr, Stdout},
    mem::ManuallyDrop,
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
};

use clap::{CommandFactory, Parser, error::ErrorKind};
use thiserror::Error;

use self::{
    args::{Cli, Command},
    term::{Out, interactive},
};
use hark_core::{
    NAME,
    change::ChangeError,
    change::archive::ArchiveError,
    change::edit::DocError,
    change::init::InitError,
    change::ops::EditError,
    change::renumber::RenumberError,
    change::request::Refused,
    change::tidy::{self, tidy},
    change::workspace::Loaded,
    config::{Env, OverrideValue, Setting},
    format::ids,
    format::item::ItemId,
    git::{self, GitError},
    history::branches::BranchError,
    history::since::SinceError,
    hooks::HookError,
    people::PersonError,
    plan::Plan,
    plan::query::QueryError,
    plan::report::Problem,
    show::graph::GraphError,
    show::style::{Line, Style},
    storage::{LockError, find_root},
};

/// How many slips a command tells of: enough to be seen, as `check` has them all.
const SLIPS: usize = 3;

/// Why a command didn't do what was asked. The message is for whoever typed it.
#[derive(Debug, Error)]
enum CliError {
    #[error("no plan here or above: start one with `{NAME} init`, or pass --dir")]
    NoPlan,
    #[error(
        "the plan isn't checked out here: run `{}` at the top of the repository",
        git::CHECK_OUT_THE_PLAN
    )]
    NotCheckedOut,
    /// What stops the plan being read, for a command that needs to.
    #[error("the plan can't be read until {} fixed; `{NAME} check` lists everything", if .0.len() == 1 { "that is" } else { "those are" })]
    Broken(Vec<Problem>),
    #[error("{source}")]
    Query { query: String, source: QueryError },
    #[error("{0}")]
    Said(String),
    #[error(transparent)]
    Edit(#[from] EditError),
    #[error(transparent)]
    Output(#[from] io::Error),
}

impl From<Refused> for CliError {
    fn from(why: Refused) -> CliError {
        match why {
            Refused::Edit(why) => CliError::Edit(why),
            Refused::Query { query, source } => CliError::Query { query, source },
            Refused::Broken(errors) => CliError::Broken(errors),
            why => CliError::Said(why.to_string()),
        }
    }
}

/// Errors that are only ever said.
macro_rules! said {
    ($($error:ty),* $(,)?) => {$(
        impl From<$error> for CliError {
            fn from(why: $error) -> CliError {
                CliError::Said(why.to_string())
            }
        }
    )*};
}

said!(
    DocError,
    ChangeError,
    LockError,
    ArchiveError,
    RenumberError,
    SinceError,
    hark_core::history::catchup::CatchupError,
    hark_core::history::review::ReviewError,
    GraphError,
    HookError,
    InitError,
    BranchError,
    hark_core::change::branch::StartError,
    GitError,
    PersonError,
);

type Result<T> = std::result::Result<T, CliError>;

/// How a command that ran came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Fine,
    /// Errors were found, or something was refused, and said.
    Wrong,
    /// Another number, which only a script that knows this program would look for.
    Code(u8),
}

/// What every command has to hand.
/// How the terminal UI is opened on a plan, at an item or under one: `hark_tui::run`.
pub type OpenTui = fn(Loaded, Option<ItemId>, Option<ItemId>) -> io::Result<()>;

struct Context {
    env: Arc<Env>,
    open_tui: OpenTui,
    dir: Option<PathBuf>,
    out: Out<Stdout>,
    err: Out<Stderr>,
}

impl Context {
    fn root(&self) -> Result<PathBuf> {
        let here = || std::env::current_dir().ok().and_then(|d| find_root(&d));
        self.dir.clone().or_else(here).ok_or_else(|| {
            if git::has_plan_not_checked_out(".".as_ref()) {
                CliError::NotCheckedOut
            } else {
                CliError::NoPlan
            }
        })
    }

    /// The plan, whatever state it's in. It's never given back: the command ends with it, and freeing a big
    /// plan piece by piece first only keeps whoever typed it waiting.
    fn plan(&self) -> Result<ManuallyDrop<Plan>> {
        let plan = self.plan_as_it_is()?;
        self.say_tidied(tidy(&plan))?;
        Ok(plan)
    }

    /// Say, apart from what was asked for, that files were changed.
    fn say_tidied(&self, files: usize) -> Result<()> {
        if let Some(said) = tidy::said(files) {
            Out::new(io::stderr()).note(said)?;
        }
        Ok(())
    }

    /// The plan, with no file put in shape: for what goes on to change branches.
    fn plan_as_it_is(&self) -> Result<ManuallyDrop<Plan>> {
        let plan = ManuallyDrop::new(Plan::load(&self.root()?, &self.env));
        if let Some(undone) = &plan.undone {
            Out::new(io::stderr()).warning(undone)?;
        }
        check_format(&plan)?;
        Ok(plan)
    }

    /// The plan, if it can be read: no command should go by a broken one. A link that leads nowhere
    /// doesn't stop that, and checking every link is most of what `check` costs.
    fn valid_plan(&self) -> Result<ManuallyDrop<Plan>> {
        self.valid(self.plan()?)
    }

    fn valid(&self, plan: ManuallyDrop<Plan>) -> Result<ManuallyDrop<Plan>> {
        let errors = plan.unreadable();
        if !errors.is_empty() {
            return Err(CliError::Broken(errors));
        }
        let mut err = Out::new(io::stderr());
        plan.conflicts()
            .iter()
            .try_for_each(|why| err.warning(format!("{why}; until then it's shown as it is on your side")))?;
        let slips = plan.slips();
        slips.iter().take(SLIPS).try_for_each(|why| err.warning(why))?;
        if !slips.is_empty() {
            err.text(format!(
                "the plan is read without that; `{NAME} check` lists everything"
            ))?;
        }
        Ok(plan)
    }
}

/// An error for a plan that says it's in a format this version doesn't know. One whose settings can't be read is for
/// `check` to tell of, and for whoever would change it to refuse.
fn check_format(plan: &Plan) -> Result<()> {
    match &plan.config.other_format {
        Some(other) if other.is_named() => Err(CliError::Said(other.to_string())),
        _ => Ok(()),
    }
}

/// Run what was typed, opening the terminal UI with `open_tui` when that's what was asked for.
pub fn main(open_tui: OpenTui) -> ExitCode {
    let mut err = Out::new(io::stderr());
    let args: Vec<OsString> = std::env::args_os().collect();
    let cli = match parse(args) {
        Ok(cli) => cli,
        Err(e) if !e.use_stderr() => {
            // Help or the version, for which it was asked.
            let _ = e.print();
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            let _ = err.error(in_a_line(&e)); // if that fails there's no one to tell
            return ExitCode::from(2);
        }
    };
    let mut env = Env::from_process();
    if let Some(days) = cli.stale_days {
        env.overrides
            .insert(Setting::StaleDays, OverrideValue::Number(i128::from(days)));
    }
    let mut context = Context {
        env: Arc::new(env),
        open_tui,
        dir: cli.dir,
        out: Out::new(io::stdout()),
        err: Out::new(io::stderr()),
    };
    let is_check = matches!(cli.command, Some(Command::Check(_)));
    let came = run(&mut context, cli.command);
    // `check` has it among its errors.
    if let Some(why) = git::found_too_old()
        && !(is_check && came.is_ok())
    {
        let _ = err.warning(why);
    }
    match came {
        Ok(Outcome::Fine) => ExitCode::SUCCESS,
        Ok(Outcome::Wrong) => ExitCode::FAILURE,
        Ok(Outcome::Code(code)) => ExitCode::from(code),
        // The reader stopped early, as `hark list | head` does: it has what it wanted.
        Err(CliError::Output(e)) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            let code = if matches!(e, CliError::Query { .. }) { 2 } else { 1 };
            let _ = fail(&mut err, &e);
            ExitCode::from(code)
        }
    }
}

/// Say what went wrong.
fn fail(err: &mut Out<Stderr>, why: &CliError) -> io::Result<()> {
    match why {
        CliError::Broken(errors) => {
            errors.iter().try_for_each(|e| err.error(e))?;
            err.line(Line::styled(Style::STOPPED, why.to_string()))
        }
        CliError::Query { query, source } => {
            err.error(source.to_string())?;
            let Some(position) = source.position else {
                return Ok(());
            };
            // Where in the query the problem is, with a caret under it.
            let before = hark_core::text::width(hark_core::text::slice_to(query, position));
            err.text(format!("  {query}"))?;
            err.line(Line::plain(format!("  {}", " ".repeat(before))).with(Style::STOPPED, "^"))
        }
        _ => err.error(why.to_string()),
    }
}

/// What's wrong with what was typed on one line, and where to read more: clap prints the usage too.
fn in_a_line(why: &clap::Error) -> String {
    let said = why.render().to_string();
    let said = said.split("\nUsage: ").next().unwrap_or_default();
    let mut out = String::new();
    for line in said
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("For more information"))
    {
        let line = line.strip_prefix("error: ").unwrap_or(line);
        let gap = if out.is_empty() {
            ""
        } else if out.ends_with(':') {
            " "
        } else {
            "; "
        };
        out = out + gap + line.strip_prefix("tip: ").unwrap_or(line);
    }
    // args_os: an argument that isn't UTF-8 can't be a command, and env::args would panic on it.
    let typed = std::env::args_os()
        .skip(1)
        .filter_map(|w| w.into_string().ok())
        .find(|w| Cli::command().find_subcommand(w).is_some());
    let command = typed.map(|c| format!(" {c}")).unwrap_or_default();
    format!("{out}; see {NAME}{command} --help")
}

/// The whole command line, as clap has it.
pub fn command() -> clap::Command {
    Cli::command()
}

/// Have a word that starts with a hyphen but has a space in it taken as the value that it must be: a search
/// like `-is:ready kind:task`, or a title. So is a search of one term, like `-label:io`. One after an option is joined to it; any other goes after a
/// `--`, with whatever else isn't an option from there on, so that they keep their order.
fn values_marked(given: Vec<OsString>) -> Vec<OsString> {
    let command = Cli::command();
    let takes_value = |option: &str| {
        let everywhere = command
            .get_subcommands()
            .flat_map(|c| c.get_subcommands().chain([c]))
            .chain([&command]);
        let is = |a: &clap::Arg| match option.strip_prefix("--") {
            Some(name) => a.get_long() == Some(name),
            None => a
                .get_short()
                .is_some_and(|s| option.strip_prefix('-').is_some_and(|o| o.chars().eq([s]))),
        };
        everywhere
            .flat_map(clap::Command::get_arguments)
            .any(|a| is(a) && a.get_action().takes_values())
    };
    let is_value = |word: &str| {
        let name = word.split(char::is_whitespace).next().unwrap_or(word);
        word.starts_with('-') && name != word && !(name.starts_with("--") && name.contains('='))
    };
    let (mut out, mut last): (Vec<OsString>, Vec<OsString>) = (Vec::new(), Vec::new());
    let mut words = given.into_iter();
    while let Some(word) = words.next() {
        if word == "--" {
            last.extend(words);
            break;
        }
        let search = |w: &str| w.starts_with('-') && !w.starts_with("--") && out.last().is_some_and(|o| o == "--where");
        let marked = word.to_str().is_some_and(|w| is_value(w) || search(w));
        let option = out.last_mut().filter(|o| o.to_str().is_some_and(takes_value));
        match option {
            Some(option) if marked => {
                option.push("=");
                option.push(word);
            }
            None if marked || (!last.is_empty() && !word.to_str().is_some_and(|w| w.starts_with('-'))) => {
                last.push(word)
            }
            _ => out.push(word),
        }
    }
    if !last.is_empty() {
        out.push("--".into());
        out.extend(last);
    }
    out
}

fn usage(message: String) -> clap::Error {
    Cli::command().error(ErrorKind::MissingSubcommand, message)
}

/// The command typed. `hark T00022` is the terminal UI, open at that item, as a bare `hark` opens
/// it at the top. Ids can't be mistaken for commands, which are words. Like a bare `hark`, only in a
/// terminal: anywhere else, such as a script, a pipe or an agent running commands, a full-screen app
/// would wait forever for keys, and guessing another command would hide the mistake.
fn parse(mut given: Vec<OsString>) -> std::result::Result<Cli, clap::Error> {
    let commands: Vec<String> = Cli::command()
        .get_subcommands()
        .map(|c| c.get_name().to_owned())
        .collect();
    let mut value = false; // the last word was an option whose value this is, whatever it looks like
    for at in 1..given.len() {
        let Some(word) = given.get(at).and_then(|w| w.to_str()) else {
            continue;
        };
        if std::mem::replace(&mut value, matches!(word, "--dir" | "--stale-days")) {
            continue;
        }
        if commands.iter().any(|c| c == word) {
            break; // a command comes first: an id after it is that command's
        }
        if !word.starts_with('-') && ids::looks_like_id(word) {
            let id = word.to_uppercase();
            if !interactive() {
                return Err(usage(format!(
                    "`{NAME} {id}` opens it in the TUI, only in a terminal; `{NAME} show {id}` prints it"
                )));
            }
            given.splice(at..=at, [OsString::from("tui"), OsString::from(id)]);
            break;
        }
    }
    let mut cli = Cli::try_parse_from(values_marked(given))?;
    match &cli.command {
        None if !interactive() => {
            return Err(usage(format!(
                "give a command; `{NAME}` on its own opens the TUI only in a terminal"
            )));
        }
        None => cli.command = Some(Command::Tui { item: None, root: None }),
        Some(Command::Tui { .. }) if !interactive() => {
            return Err(usage(format!(
                "the TUI needs a terminal; `{NAME} list`, `next`, and `show` print the plan anywhere"
            )));
        }
        Some(_) => {}
    }
    Ok(cli)
}

fn run(c: &mut Context, command: Option<Command>) -> Result<Outcome> {
    let Some(command) = command else {
        return Ok(Outcome::Fine);
    };
    match command {
        Command::Init(args) => about::init(c, &args),
        Command::Check(args) => show::check(c, &args),
        Command::Review(args) => history::review(c, &args),
        Command::Index { quiet } => about::index(c, quiet),
        Command::List(args) => show::list(c, &args),
        Command::Search(args) => show::search(c, &args),
        Command::Next(args) => show::next(c, &args),
        Command::Show { ids, format, fields } => show::show(c, &ids, format, &fields),
        Command::New(args) => edit::new(c, args),
        Command::Standup(args) => history::standup(c, &args),
        Command::Waiting(args) => show::waiting(c, &args),
        Command::Catchup(args) => history::catchup(c, &args),
        Command::Forecast(args) => history::forecast(c, &args),
        Command::Report(args) => report::report(c, &args),
        Command::Config { keys } => about::config(c, keys),
        Command::Mine(args) => show::mine(c, &args),
        Command::Workload(args) => show::workload(c, &args),
        Command::People(args) => about::people(c, args),
        Command::Teams { action } => teams::teams(c, action.as_ref()),
        Command::Tui { item, root } => about::tui(c, item.as_deref(), root.as_deref()),
        Command::Archive { items, dry_run } => edit::archive(c, &items, dry_run),
        Command::Unarchive { items, dry_run } => edit::unarchive(c, &items, dry_run),
        Command::Hooks { action } => history::hooks(c, action),
        Command::Renumber { items, to, dry_run } => edit::renumber(c, &items, to.as_deref(), dry_run),
        Command::Since(args) => history::since(c, &args),
        Command::Graph(args) => history::graph(c, &args),
        Command::Title {
            id,
            title,
            update_links,
            dry_run,
        } => edit::title(c, &id, &title, update_links, dry_run),
        Command::Edit(args) => edit::edit(c, &args),
        Command::Branch(args) => branch::branch(c, &args),
        Command::Each(command) => edit::several(c, &command),
    }
}

/// The canonical id for one typed, or what was typed, for an error to name.
fn item_named<'p>(plan: &'p Plan, typed: &str) -> Result<&'p hark_core::plan::Item> {
    let found = plan.canonical(typed).and_then(|id| plan.get(&id));
    found.ok_or_else(|| {
        CliError::Said(format!(
            "no item {}",
            plan.canonical(typed)
                .map_or_else(|| typed.to_owned(), |i| i.to_string())
        ))
    })
}
