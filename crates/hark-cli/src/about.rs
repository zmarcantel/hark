//! The commands about hark itself: starting a plan, its settings, its people, its store, and the
//! terminal UI.

use std::{
    io::{self, IsTerminal, Read},
    path::Path,
    sync::Arc,
    time::Instant,
};

use super::{
    CliError, Context, Outcome, Result,
    args::{InitArgs, PeopleAction, PeopleArgs},
    edit::{ask_for, edit_until, look, tell},
    show::{say_chosen, shown_teams},
    term::{ask, interactive, words_in},
};
use hark_core::{
    NAME,
    change::init::{self, Choices, Flags, InitError},
    change::ops,
    change::request::Request,
    change::tidy::tidy,
    change::workspace::{Loaded, Workspace},
    config::{REPO_FILES, Scope, Setting, Source},
    format::ids::Ids,
    format::item::Role,
    format::yaml::Value,
    keys::{Action, Keymap, default_key},
    people::{
        ME, PEOPLE_FILE, Person, form, me_from, parse_away, parse_form, parse_hours, parse_left, parse_usernames,
        parse_worked,
    },
    plan::report::Problem,
    show::style::{Line, Style},
    storage::{Indexed, index as index_plan},
    text,
};

/// No plan to load: this makes one.
pub(super) fn init(c: &mut Context, args: &InitArgs) -> Result<Outcome> {
    let root = init::place(c.dir.as_deref())?;
    let flags = Flags {
        prefix: args.prefix.clone(),
        me: args.me(),
        hooks: args.hooks(),
        milestone: args.milestone.clone(),
    };
    let choices = if args.yes || !interactive() {
        Choices::from_flags(&root, &flags)?
    } else {
        let out = &mut c.out;
        let mut told = Ok(());
        let chosen = Choices::guided(&root, &flags, &mut ask, &mut |text| {
            if told.is_ok() {
                told = out.page(text);
            }
        });
        told?;
        match chosen {
            Err(InitError::Cancelled) => {
                c.out.blank()?;
                c.out.dim("cancelled; nothing was created")?;
                return Ok(Outcome::Wrong);
            }
            chosen => {
                c.out.blank()?;
                chosen?
            }
        }
    };
    for note in &choices.notes {
        c.out.line(Line::styled(Style::WARNING, note))?;
    }
    init::create(&root, &choices, &c.env)?
        .iter()
        .try_for_each(|l| c.out.page(l))?;
    let parent = if choices.milestone.is_some() {
        format!(" --parent {}", Ids::new(&choices.prefix).format(1))
    } else {
        String::new()
    };
    c.out.blank()?;
    c.out
        .line(Line::plain("next: ").with(Style::BOLD, format!("{NAME} new \"A first task\"{parent}")))?;
    Ok(Outcome::Fine)
}

/// Bring the plan's store up to date, so the next command finds it. The git hooks start this in the
/// background after a pull, a rebase or a checkout. One at a time: if one is running, this one leaves.
pub(super) fn index(c: &mut Context, quiet: bool) -> Result<Outcome> {
    let root = c.root()?;
    let start = Instant::now();
    if let Some(Indexed {
        items,
        kept,
        other_format,
    }) = index_plan(&root, &c.env).filter(|_| !quiet)
    {
        if let Some(other) = other_format {
            return Err(CliError::Said(other.to_string()));
        }
        let how = if kept {
            "kept in its store"
        } else {
            "small enough to need no store"
        };
        c.out.text(format!(
            "{}, {how}: {:.1}s",
            text::count(items, "item"),
            start.elapsed().as_secs_f64()
        ))?;
    }
    Ok(Outcome::Fine)
}

pub(super) fn tui(c: &mut Context, item: Option<&str>, root: Option<&str>) -> Result<Outcome> {
    let mut read = Loaded::load(&c.root()?, &c.env);
    super::check_format(&read.plan)?;
    read.tidied = tidy(&read.plan);
    let named = |given: Option<&str>| {
        given
            .map(|id| super::item_named(&read.plan, id).map(|i| i.id.clone()))
            .transpose()
    };
    let (item, root) = (named(item)?, named(root)?);
    (c.open_tui)(read, root, item)?;
    Ok(Outcome::Fine)
}

// -- settings -------------------------------------------------------------------------------------

/// A setting's value as JSON, for a list or a mapping, which is how it can be told apart from text.
fn as_json(value: &Value) -> serde_json::Value {
    match value {
        Value::Null => serde_json::Value::Null,
        Value::Bool(b) => (*b).into(),
        Value::Int(n) => i64::try_from(*n).map_or_else(|_| n.to_string().into(), Into::into),
        Value::Float(n) => (*n).into(),
        Value::List(all) => all.iter().map(as_json).collect(),
        Value::Map(map) => map.iter().map(|(k, v)| (k.to_string(), as_json(v))).collect(),
        Value::Str(text) => text.as_str().into(),
    }
}

fn spaced(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Array(all) => format!("[{}]", text::join(all.iter().map(spaced), ", ")),
        serde_json::Value::Object(all) => {
            let one = |(k, v): (&String, &serde_json::Value)| {
                format!("{}: {}", serde_json::Value::from(k.as_str()), spaced(v))
            };
            format!("{{{}}}", text::join(all.iter().map(one), ", "))
        }
        other => other.to_string(),
    }
}

pub(super) fn config(c: &mut Context, keys: bool) -> Result<Outcome> {
    let plan = c.plan()?;
    let config = &plan.config;
    let keymap = Keymap::configured(config);
    if keys {
        let rest = " you can bind under keys: in your personal file, with their keys now";
        c.out.line(Line::styled(Style::BOLD, "Actions").and(rest))?;
        c.out.blank()?;
        let mut actions = Action::ALL.to_vec();
        actions.sort_by_key(|a| a.id());
        for action in actions {
            let (key, default) = (keymap.key(action), default_key(action));
            let key = key.map(|k| k.to_string()).unwrap_or_default();
            let note = if key == default {
                String::new()
            } else {
                format!("  (default {default})")
            };
            c.out
                .line(Line::plain(format!("  {:<16} {key}", action.id())).with(Style::DIM, note))?;
        }
        return Ok(Outcome::Fine);
    }
    let home = c
        .env
        .home
        .as_deref()
        .map(|h| h.to_string_lossy().into_owned())
        .filter(|h| !h.is_empty());
    let short = |path: &Path| {
        let path = path.to_string_lossy();
        home.as_ref()
            .and_then(|h| path.strip_prefix(h.as_str()))
            .map_or_else(|| path.to_string(), |rest| format!("~{rest}"))
    };
    c.out.line(Line::styled(Style::BOLD, "Files"))?;
    let none = format!("none (.plan/{})", REPO_FILES[0]);
    let shown =
        |path: &Option<std::path::PathBuf>, none: String| path.as_ref().map_or(none, |p| p.display().to_string());
    c.out
        .text(format!("  repository: {}", shown(&config.repo_path, none)))?;
    c.out
        .text(format!("  personal:   {}", shown(&config.user_path, "none".to_owned())))?;
    if config.user_path.is_none() {
        c.out.dim(format!(
            "  looked for, first found wins: {}",
            text::join(c.env.candidates().iter().map(|p| short(p)), ", ")
        ))?;
    }
    c.out.heading("Settings", "")?;
    for setting in Setting::ALL {
        let value = match config.value(*setting) {
            Value::Null => "unset".to_owned(),
            value @ (Value::List(_) | Value::Map(_)) => spaced(&as_json(value)),
            value => value.to_string(),
        };
        let from = match config.source(*setting) {
            Source::File(path) => short(path),
            other => other.to_string(),
        };
        let scope = match setting.scope() {
            Scope::Plan => "repository",
            Scope::Both => "either",
            Scope::Personal => "personal",
        };
        c.out.line(
            Line::plain(format!("  {:<16} {value}  ", setting.name())).with(Style::DIM, format!("({from}; {scope})")),
        )?;
        c.out
            .line(Line::plain(format!("  {:<16} ", "")).with(Style::DIM, setting.help()))?;
    }
    let repo = config
        .repo_path
        .as_deref()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned());
    let user = config.user_path.as_deref().map(|p| p.display().to_string());
    let about = |problem: &Problem| [&repo, &user].into_iter().flatten().any(|file| problem.place == *file);
    let report = plan.full_report();
    let problems = report
        .errors()
        .into_iter()
        .chain(report.warnings())
        .filter(about)
        .map(|p| p.to_string());
    problems
        .chain(keymap.problems(config))
        .try_for_each(|p| c.out.note(p))?;
    Ok(Outcome::Fine)
}

// -- people ---------------------------------------------------------------------------------------

pub(super) fn people(c: &mut Context, args: PeopleArgs) -> Result<Outcome> {
    if let Some(action) = args.action {
        return change_people(c, action, &args);
    }
    let plan = c.plan()?;
    let Some(people) = &plan.people else {
        c.out.page(format!(
            "no one is defined yet: add people to .plan/{PEOPLE_FILE}, like\n"
        ))?;
        c.out
            .page("ana:\n  name: Ana Silva\n  emails: [ana@example.com]\n  username: anasilva")?;
        return Ok(Outcome::Fine);
    };
    let me = plan.me().ok();
    let teams = shown_teams(&plan, &args.teams)?;
    let is_shown = |p: &&Person| teams.as_ref().is_none_or(|v| v.teams.iter().any(|t| t.has(&p.handle)));
    let mut all: Vec<&Person> = people.iter().filter(is_shown).collect();
    all.sort_by(|a, b| a.handle.cmp(&b.handle));
    if let Some(view) = &teams {
        say_chosen(c, view)?;
    }
    for person in all {
        let groups = plan.involving(&person.handle, false);
        let words = [
            (Role::Assignee, "assigned"),
            (Role::Owner, "owned"),
            (Role::Mentioned, "mentioning"),
            (Role::Watcher, "watched"),
        ];
        let counts = words.iter().filter_map(|(role, word)| {
            groups
                .get(role)
                .filter(|g| !g.is_empty())
                .map(|g| format!("{} {word}", g.len()))
        });
        let counts = text::join(counts, ", ");
        let you = me.as_ref().is_some_and(|me| me.as_str() == person.handle);
        let left = match person.left {
            Some(day) if person.is_gone(plan.today) => format!("  left {day}"),
            Some(day) => format!("  until {day}"),
            None => String::new(),
        };
        let row = Line::plain(person.label()).with(Style::GOOD, if you { "  (you)" } else { "" });
        let work = Some(person.work.to_string()).filter(|w| !w.is_empty());
        let away = person
            .away
            .iter()
            .filter(|d| d.last >= plan.today)
            .map(|d| format!("away {d}"));
        let apart = text::join(work.into_iter().chain(away), "; ");
        let row = row.with(
            Style::DIM,
            if apart.is_empty() {
                left
            } else {
                format!("{left}  {apart}")
            },
        );
        c.out.line(
            row.and("  ")
                .with(Style::DIM, if counts.is_empty() { "nothing open" } else { &counts }),
        )?;
    }
    Ok(Outcome::Fine)
}

/// Add days that someone doesn't work, or take some away.
fn away(c: &mut Context, space: &mut Workspace, args: &PeopleArgs) -> Result<Outcome> {
    let plan = Arc::clone(space.plan());
    let example = format!("{NAME} people away 2027-03-01..2027-03-12 ana");
    let days = parse_away(args.handle.as_deref().unwrap_or_default())?;
    if days.is_empty() {
        return Err(CliError::Said(format!("which days? For example: {example}")));
    }
    let who = ops::person(&plan, args.who.as_deref().unwrap_or(ME))?;
    let request = Request::Away {
        who: who.as_str().into(),
        days,
        back: args.back,
    };
    let Some(done) = ask_for(c, space, request, false)? else {
        return Ok(Outcome::Wrong);
    };
    tell(c, &done.change, &done.warnings, false)
}

fn change_people(c: &mut Context, action: PeopleAction, args: &PeopleArgs) -> Result<Outcome> {
    let said = |why: String| Err(CliError::Said(why));
    let mut space = look(c)?;
    let plan = Arc::clone(space.plan());
    let mut handle = args
        .handle
        .as_ref()
        .map(|h| h.to_lowercase().trim_start_matches('@').to_owned())
        .filter(|h| !h.is_empty());
    if handle.as_deref() == Some(ME) && action != PeopleAction::Add {
        handle = Some(plan.me().map_err(|why| CliError::Said(why.to_string()))?.to_string());
    }
    let given_away = args.who.is_some() || args.back;
    if action == PeopleAction::Away {
        return away(c, &mut space, args);
    } else if given_away {
        return said(format!(
            "another name, and --back, are for days away: {NAME} people away 2027-05-14 ana"
        ));
    }
    let mut person = match (action, &handle) {
        (PeopleAction::Away, _) => return Ok(Outcome::Fine),
        (PeopleAction::Remove, None) => return said(format!("whom? {NAME} people remove HANDLE")),
        (PeopleAction::Edit, None) => return said(format!("whom? {NAME} people edit HANDLE")),
        (PeopleAction::Remove, Some(handle)) => {
            space.apply(&Request::RemovePerson(handle.as_str().into()))?;
            c.out.text(format!("removed {handle}"))?;
            return Ok(Outcome::Fine);
        }
        (PeopleAction::Edit, Some(handle)) => match plan.people.as_ref().and_then(|p| p.get(handle)) {
            Some(person) => person.clone(),
            None => return said(format!("no one called {handle} in {PEOPLE_FILE}")),
        },
        (PeopleAction::Add, handle) => {
            let person = Person {
                handle: handle.clone().unwrap_or_default(),
                ..Person::default()
            };
            if args.me {
                me_from(&*plan.history, person)
            } else {
                person
            }
        }
    };
    let was = (action == PeopleAction::Edit).then(|| person.clone());
    let given = args.name.is_some()
        || !args.email.is_empty()
        || !args.username.is_empty()
        || args.rename.is_some()
        || args.left.is_some()
        || args.days.is_some()
        || args.hours.is_some();
    person.name = args.name.clone().unwrap_or(person.name);
    if !args.email.is_empty() {
        person.emails = words_in(&args.email);
    }
    if !args.username.is_empty() {
        person.usernames = parse_usernames(&args.username)?;
    }
    if let Some(days) = &args.days {
        person.work.days = parse_worked(days)?;
    }
    if let Some(hours) = &args.hours {
        person.work.hours_per_day = parse_hours(hours)?;
    }
    if let Some(day) = &args.left {
        person.left = parse_left(day)?;
    }
    person.handle = args.rename.clone().unwrap_or(person.handle);
    let whole = action == PeopleAction::Add && args.me && !person.handle.is_empty() && !person.emails.is_empty();
    let made = if given || whole {
        parse_form(&form(&person))? // the same checks as the form
    } else if io::stdin().is_terminal() {
        edit_until(c, form(&person), "person", parse_form)?
    } else {
        let mut typed = String::new();
        io::stdin().read_to_string(&mut typed)?;
        match parse_form(&typed)? {
            None => {
                return said("nothing was given: pass --name, --email, or --username, or a form on stdin".to_owned());
            }
            made => made,
        }
    };
    let Some(person) = made else {
        c.out.dim("cancelled")?;
        return Ok(Outcome::Fine);
    };
    let request = Request::SavePerson {
        person: Box::new(person.clone()),
        was: was.clone().map(Box::new),
    };
    let done = ask_for(c, &mut space, request, false)?;
    let verb = match was.as_ref().map(|w| w.handle.as_str()) {
        None => "added".to_owned(),
        Some(was) if was != person.handle => format!("renamed {was} to"),
        Some(_) => "updated".to_owned(),
    };
    c.out.text(format!("{verb} {}", person.label()))?;
    let warnings = done.into_iter().flat_map(|d| d.warnings);
    warnings.into_iter().try_for_each(|w| c.out.warning(w))?;
    Ok(Outcome::Fine)
}
