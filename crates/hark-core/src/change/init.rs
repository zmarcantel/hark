//! Starting a plan: `hark init`.
//!
//! In a terminal it asks, offering a default for everything, so pressing enter throughout gives a
//! working plan. Given flags, or anywhere that isn't a terminal, such as an agent running it, it never
//! asks: what the flags don't say takes its default, and the git hooks, which change how every commit
//! in the repository behaves, are only installed when `--hooks` asks for them.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use thiserror::Error;

use crate::{
    NAME,
    change::ChangeError,
    change::ops::{self, EditError, NewItem},
    config::{self, Env},
    format::docs::resolved,
    format::ids::{Ids, prefix_problem, reads_like_a_hash},
    format::item::Kind,
    format::place::TASKS,
    format::yaml::render_str,
    git,
    history::Git,
    hooks,
    people::{PEOPLE_FILE, Person, PersonError, form, me_from, parse_form},
    plan::{PLAN_DIR, Plan},
    storage::files,
    storage::{Disk, LockError, Storage, WAIT, find_root},
};

pub(crate) const DEFAULT_PREFIX: &str = "T";

#[derive(Debug, Error)]
pub enum InitError {
    #[error("there's a plan already, at {}", .0.display())]
    Already(PathBuf),
    #[error("{} already exists and isn't empty; {NAME} init starts a plan only where there's none", .0.display())]
    NotEmpty(PathBuf),
    #[error("{} is a symbolic link; a plan is a directory of its own", .0.display())]
    Linked(PathBuf),
    #[error("{} can't be a prefix: {why}", if .typed.is_empty() { "an empty prefix" } else { .typed })]
    Prefix { typed: String, why: &'static str },
    #[error("git doesn't know who you are (user.name and user.email); add yourself later with {NAME} people add")]
    NoOne,
    #[error("{} isn't in a git repository, so there are no hooks to install", .0.display())]
    NoRepository(PathBuf),
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error(transparent)]
    Edit(#[from] EditError),
    #[error(transparent)]
    Change(#[from] ChangeError),
    #[error(transparent)]
    Lock(#[from] LockError),
    #[error("{}: {source}", .path.display())]
    File { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Files(#[from] crate::storage::files::FileError),
    /// Whoever was asked went away.
    #[error("cancelled; nothing was created")]
    Cancelled,
}

type Result<T> = std::result::Result<T, InitError>;

/// What the flags said; None for what they didn't.
#[derive(Debug, Clone, Default)]
pub struct Flags {
    pub prefix: Option<String>,
    pub me: Option<bool>,
    pub hooks: Option<bool>,
    pub milestone: Option<String>,
}

#[derive(Debug)]
pub struct Choices {
    pub prefix: String,
    me: Option<Person>,
    hooks: bool,
    pub milestone: Option<String>,
    /// What was decided without asking, to report.
    pub notes: Vec<String>,
}

/// The plan directory to create: `--dir`, else `.plan/` at the top of the repository, or here outside
/// one.
pub fn place(given: Option<&Path>) -> Result<PathBuf> {
    let place = match given {
        Some(given) => given.to_owned(),
        None => {
            let here = env::current_dir().map_err(|source| InitError::File {
                path: PathBuf::from("."),
                source,
            })?;
            if let Some(found) = find_root(&here) {
                return Err(InitError::Already(found));
            }
            git::current_toplevel().unwrap_or(here).join(PLAN_DIR)
        }
    };
    let found = fs::symlink_metadata(&place).ok();
    if found.as_ref().is_some_and(fs::Metadata::is_symlink) {
        return Err(InitError::Linked(place));
    }
    if found.is_some() && !fs::read_dir(&place).is_ok_and(|mut inside| inside.next().is_none()) {
        return Err(InitError::NotEmpty(place));
    }
    Ok(place)
}

/// A prefix as written: capitals, whatever case it was typed in.
fn normal_prefix(typed: &str) -> Result<String> {
    let prefix = typed.trim().to_uppercase();
    match prefix_problem(&prefix) {
        Some(why) => Err(InitError::Prefix {
            typed: typed.trim().to_owned(),
            why,
        }),
        None => Ok(prefix),
    }
}

fn hash_warning(prefix: &str) -> String {
    let example = |prefix: &str| Ids::new(prefix).format(0xA3F1);
    format!(
        "ids like {} read like a git hash; {prefix}- gives {}",
        example(prefix),
        example(&format!("{prefix}-"))
    )
}

/// The directory the plan goes in.
fn around(root: &Path) -> PathBuf {
    root.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_owned)
}

fn in_git(root: &Path) -> bool {
    git::succeeds(Some(&around(root)), &["rev-parse", "--git-dir"])
}

impl Choices {
    /// Choices without asking: the flags, and defaults for the rest.
    pub fn from_flags(root: &Path, flags: &Flags) -> Result<Choices> {
        let prefix = flags
            .prefix
            .as_deref()
            .map_or_else(|| Ok(DEFAULT_PREFIX.to_owned()), normal_prefix)?;
        let mut notes = Vec::new();
        if reads_like_a_hash(&prefix) {
            notes.push(format!("warning: {}", hash_warning(&prefix)));
        }
        let mut me = None;
        if flags.me != Some(false) {
            let person = me_from(&Git::at(around(root)), Person::default());
            if person.handle.is_empty() || person.emails.is_empty() {
                if flags.me == Some(true) {
                    return Err(InitError::NoOne);
                }
            } else {
                match parse_form(&form(&person)) {
                    Ok(person) => me = person,
                    Err(why) if flags.me == Some(true) => return Err(why.into()),
                    Err(why) => notes.push(format!(
                        "you aren't in {PEOPLE_FILE}: {why}; add yourself with {NAME} people add --me"
                    )),
                }
            }
        }
        let hooks = flags.hooks == Some(true);
        if hooks && !in_git(root) {
            return Err(InitError::NoRepository(around(root)));
        }
        Ok(Choices {
            prefix,
            me,
            hooks,
            milestone: named(flags.milestone.as_deref().unwrap_or_default()),
            notes,
        })
    }

    /// Choices from questions, for whatever the flags didn't settle. `ask` gives None if whoever is
    /// asked goes away.
    pub fn guided(
        root: &Path,
        flags: &Flags,
        ask: &mut dyn FnMut(&str) -> Option<String>,
        say: &mut dyn FnMut(&str),
    ) -> Result<Choices> {
        let mut ask = |question: &str| ask(question).ok_or(InitError::Cancelled);
        say(&format!(
            "Starting a plan in {}. Press enter to take the default in brackets.\n",
            root.display()
        ));
        let prefix = match &flags.prefix {
            Some(prefix) => normal_prefix(prefix)?,
            None => loop {
                let typed = ask(&format!(
                    "Id prefix, one to three letters and a hyphen if you like [{DEFAULT_PREFIX}]: "
                ))?;
                let prefix = if typed.trim().is_empty() {
                    Ok(DEFAULT_PREFIX.to_owned())
                } else {
                    normal_prefix(&typed)
                };
                match prefix {
                    Err(why) => say(&why.to_string()),
                    Ok(prefix) if reads_like_a_hash(&prefix) => {
                        if yes(
                            &ask(&format!("{}. Use {prefix} anyway? [y/N] ", hash_warning(&prefix)))?,
                            false,
                        ) {
                            break prefix;
                        }
                    }
                    Ok(prefix) => break prefix,
                }
            },
        };
        let example = Ids::new(&prefix).format(1);
        say(&format!(
            "  ids will look like {example}; the prefix can't change once the plan has ids\n"
        ));

        let mut me = None;
        if flags.me != Some(false) {
            let mut guess = me_from(&Git::at(around(root)), Person::default());
            let label = match guess.emails.first() {
                Some(email) if guess.name.is_empty() => Some(email.clone()),
                Some(email) => Some(format!("{} <{email}>", guess.name)),
                None => None,
            };
            match label.filter(|_| !guess.handle.is_empty()) {
                None => say(&format!(
                    "  git doesn't know who you are yet; add yourself later with: {NAME} people add --me"
                )),
                Some(label) => {
                    while me.is_none() {
                        let question = format!(
                            "Add yourself to {PEOPLE_FILE} as {}, {label}? [Y/n, or another handle] ",
                            guess.handle
                        );
                        let typed = ask(&question)?.trim().to_lowercase();
                        match typed.as_str() {
                            "n" | "no" => break,
                            "" | "y" | "yes" => {}
                            handle => guess.handle = handle.trim_start_matches('@').to_owned(),
                        }
                        match parse_form(&form(&guess)) {
                            Ok(person) => me = person,
                            Err(why) => say(&why.to_string()),
                        }
                    }
                }
            }
        }
        let hooks = match flags.hooks {
            Some(hooks) => hooks,
            None if in_git(root) => {
                let question = format!(
                    "Install the git hooks, so trailers like `Fixes: {example}` update the plan as you commit? [Y/n] "
                );
                yes(&ask(&question)?, true)
            }
            None => false,
        };
        let milestone = match &flags.milestone {
            Some(title) => title.clone(),
            None => ask("A first milestone, to give the plan a goal (enter to skip): ")?,
        };
        Ok(Choices {
            prefix,
            me,
            hooks,
            milestone: named(&milestone),
            notes: Vec::new(),
        })
    }
}

fn named(milestone: &str) -> Option<String> {
    Some(milestone.trim()).filter(|m| !m.is_empty()).map(str::to_owned)
}

pub fn yes(answer: &str, default: bool) -> bool {
    match answer.trim().to_lowercase().as_str() {
        "" => default,
        answer => matches!(answer, "y" | "yes"),
    }
}

/// Make the plan. Gives back what was done, a line each. All or nothing: what's there when it fails
/// would only stop the next try.
pub fn create(root: &Path, choices: &Choices, env: &Arc<Env>) -> Result<Vec<String>> {
    let existed = root.exists();
    let made = make(root, choices, env);
    if made.is_err() {
        // It was empty, or wasn't there: see `place`. What can't be taken away again is only left over.
        let _ = files::remove_dir_all(root);
        if existed {
            let _ = files::create_dir_all(root);
        }
    }
    made
}

fn make(root: &Path, choices: &Choices, env: &Arc<Env>) -> Result<Vec<String>> {
    let failed = |path: &Path| {
        let path = path.to_owned();
        move |source| InitError::File { path, source }
    };
    let tasks = root.join(TASKS);
    files::create_dir_all(&tasks).map_err(failed(&tasks))?;
    let write = |name: &str, text: &str| files::write(root, &root.join(name), text.as_bytes());
    let settings = config::REPO_FILES[0];
    let prefix = render_str(&choices.prefix, false);
    write(
        settings,
        &format!(
            "# The plan's settings, shared by everyone; `{NAME} config` lists them all.\n\
             # Ids are this prefix and five hex digits. It can't change once the plan has ids.\n\
             id_prefix: {prefix}\n"
        ),
    )?;
    let ids = Ids::new(&choices.prefix);
    let mut done = vec![
        format!("created {}", root.display()),
        format!("  {settings}: ids like {}", ids.format(1)),
    ];
    let held = Disk::at(root).hold(WAIT)?;
    let mut plan = Plan::load(root, env);
    if let Some(me) = &choices.me {
        plan = ops::save_person(&plan, me, None)?.apply(&plan, &held)?;
        done.push(format!("  {PEOPLE_FILE}: you, as {}", me.handle));
    }
    let mut first = None;
    if let Some(title) = &choices.milestone {
        let change = ops::new_items(
            &plan,
            &[NewItem {
                kind: Kind::Milestone,
                ..NewItem::task(title)
            }],
        )?;
        change.apply(&plan, &held)?;
        for place in change.files.keys() {
            first = Some(format!(
                "**[{}: {title}]({place}).** What it delivers, and why it comes first.",
                ids.format(1)
            ));
            done.push(format!("  {place}: the first milestone"));
        }
    }
    let project = resolved(&around(root))
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    write("README.md", &readme(&project, &ids, first.as_deref()))?;
    done.push("  README.md: the index, for the reasoning behind the order".to_owned());
    if choices.hooks {
        // They go in the repository the plan is in, wherever this was run.
        let here = env::current_dir();
        let installed = env::set_current_dir(around(root))
            .map_err(|e| e.to_string())
            .and_then(|()| hooks::install(std::path::Path::new(".")).map_err(|e| e.to_string()));
        if let Ok(here) = here {
            let _ = env::set_current_dir(here);
        }
        match installed {
            Err(why) => done.push(format!("  git hooks: NOT installed: {why}")),
            Ok(installed) => {
                let left_out: Vec<_> = installed
                    .iter()
                    .filter(|i| i.is_left_out())
                    .map(|i| format!("  git hook {i}"))
                    .collect();
                if left_out.is_empty() {
                    done.push("  git hooks: commit trailers now update the plan".to_owned());
                }
                done.extend(left_out);
            }
        }
    }
    Ok(done)
}

fn readme(project: &str, ids: &Ids, first: Option<&str>) -> String {
    let commands = [
        ("list".to_owned(), "milestones in order, each with its items"),
        ("next".to_owned(), "what can start now, and which decisions are owed"),
        (
            format!("show {}", ids.format(1)),
            "one item, what it requires, and what it blocks",
        ),
        ("check".to_owned(), "validate after editing"),
    ];
    let width = commands.iter().map(|(c, _)| c.len()).max().unwrap_or(0) + 2;
    let commands: Vec<String> = commands
        .iter()
        .map(|(c, what)| format!("{NAME} {c:<width$}# {what}"))
        .collect();
    let order = first.unwrap_or(
        "As milestones are added, say here why they come in the order they do, and what was decided along the way.",
    );
    format!(
        "# Plan

This directory is {project}'s plan: what is being built, in what order, and why. Each task, milestone, and decision is
one file in [`tasks/`](tasks/), in {NAME}'s format. This page is the reasoning that connects them. It isn't a list of
every item, because {NAME} prints that, worked out from the files:

```
{}
```

## The order, and why

{order}
",
        commands.join("\n")
    )
}
