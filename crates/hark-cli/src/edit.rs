//! The commands that change the plan. Each is worked out, checked and written while nobody else can
//! change it, or not at all.

use std::{
    collections::VecDeque,
    env,
    io::{self, IsTerminal, Read},
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use super::{
    CliError, Context, Outcome, Result,
    args::{EachCommand, EditArgs, Format, NewArgs, Several, example},
    check_format,
    term::{Out, ask, interactive},
};
use hark_core::{
    NAME,
    change::Change,
    change::init::yes,
    change::ops::{self, EditError, NewEstimate, NewItem, NewWait, Part, Start, words},
    change::request::{Assign, Done, ItemChange, Items, Question, Reply, Request, Who},
    change::workspace::Workspace,
    editor::{self, Written},
    format::ids::looks_like_id,
    format::item::{ItemId, Kind, Role, Status},
    format::wait::WaitKind,
    people::ME,
    plan::Plan,
    plan::report::Problem,
    show::render::id_ranges,
    show::style::{Line, Style},
    storage::WAIT,
    storage::files,
    templates, text,
};

/// Lines of what changed; a change to more items says how many more.
const SUMMARY_SHOWN: usize = 20;

/// What a file says, or stdin for `-`.
pub(super) fn read(path: &Path) -> Result<String> {
    if path == Path::new("-") {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text)?;
        return Ok(text);
    }
    let data = files::read(path).map_err(|why| CliError::Said(why.to_string()))?;
    let data = data.ok_or_else(|| CliError::Said(format!("{}: no such file", path.display())))?;
    String::from_utf8(data).map_err(|_| CliError::Said(format!("{}: not UTF-8 text", path.display())))
}

/// The plan, to change it: held already, unless this only shows what it would do.
pub(super) fn open(c: &Context, dry_run: bool) -> Result<Workspace> {
    let root = c.root()?;
    let mut space = if dry_run {
        Workspace::open(&root, &c.env, WAIT)
    } else {
        Workspace::hold(&root, &c.env, WAIT)?
    };
    c.say_tidied(space.tidied)?;
    say_undone(&mut space)?;
    Ok(space)
}

/// The plan, to change it once someone has said how.
pub(super) fn look(c: &Context) -> Result<Workspace> {
    let mut space = Workspace::open(&c.root()?, &c.env, WAIT);
    say_undone(&mut space)?;
    check_format(space.plan())?;
    Ok(space)
}

fn say_undone(space: &mut Workspace) -> Result<()> {
    match space.take_undone() {
        Some(undone) => Ok(Out::new(io::stderr()).warning(undone)?),
        None => Ok(()),
    }
}

/// Do what's asked, asking in turn for whatever it needs to know. None: whoever was asked says no.
pub(super) fn ask_for(
    c: &mut Context,
    space: &mut Workspace,
    mut request: Request,
    dry_run: bool,
) -> Result<Option<Done>> {
    loop {
        let reply = if dry_run {
            space.preview(&request)
        } else {
            space.apply(&request)
        };
        say_undone(space)?;
        let plan = Arc::clone(space.plan());
        request = match reply? {
            Reply::Done(done) => return Ok(Some(done)),
            Reply::Question(Question::These(found)) => {
                if !confirm(c, &plan, &found)? {
                    return Ok(None);
                }
                request.agreed(found)
            }
            Reply::Question(Question::Answers(decisions)) => {
                if dry_run || !interactive() {
                    return Err(unanswered(&plan, decisions));
                }
                let Some(answers) = ask_answers(c, &plan, &decisions)? else {
                    return Ok(None);
                };
                request.answered(answers)
            }
            // Only asked of someone who hasn't said, and here an option says it.
            Reply::Question(Question::Links(_) | Question::Versions { .. }) => return Ok(None),
        };
    }
}

/// A script can't be asked, and an editor opened on it would wait forever: say what to pass.
fn unanswered(plan: &Plan, decisions: Vec<ItemId>) -> CliError {
    let titled = text::join(
        decisions
            .iter()
            .filter_map(|d| plan.get(d))
            .map(|d| format!("  {}  {}", d.id, d.shown())),
        "\n",
    );
    let pass = text::join(decisions.iter().map(|d| format!("--answer '{d}=...'")), " ");
    let why = EditError::Unanswered(decisions);
    CliError::Said(format!(
        "{why}:\n{titled}\nnothing was written; give each one's answer: {pass}"
    ))
}

fn say_hint(c: &mut Context, change: &Change) -> Result<()> {
    let hint = change.hint.as_deref().unwrap_or_default();
    Ok(hint.lines().try_for_each(|l| c.out.dim(l))?)
}

/// Say what was changed, or would be.
pub(super) fn tell(c: &mut Context, change: &Change, warnings: &[Problem], dry_run: bool) -> Result<Outcome> {
    if change.is_empty() {
        c.out.dim("no change")?;
        say_hint(c, change)?;
        return Ok(Outcome::Fine);
    }
    if dry_run {
        let diff = change.diff(&c.root()?);
        c.out.page(diff.trim_end_matches('\n'))?;
        say_hint(c, change)?;
        c.out.dim("dry run: nothing written")?;
        return Ok(Outcome::Fine);
    }
    let lines: Vec<&str> = change.summary.split('\n').collect();
    lines.iter().take(SUMMARY_SHOWN).try_for_each(|l| c.out.text(l))?;
    if lines.len() > SUMMARY_SHOWN {
        c.out.dim(format!("and {} more like it", lines.len() - SUMMARY_SHOWN))?;
    }
    say_hint(c, change)?;
    warnings.iter().try_for_each(|w| c.out.warning(w))?;
    Ok(Outcome::Fine)
}

pub(super) fn new(c: &mut Context, args: NewArgs) -> Result<Outcome> {
    let kind = match (args.milestone, args.decision) {
        (true, _) => Kind::Milestone,
        (_, true) => Kind::Decision,
        _ => Kind::Task,
    };
    let body = match (&args.body_file, &args.template) {
        (Some(file), _) => Start::Text(read(file)?),
        (_, Some(path)) if templates::is_path(path) => Start::Text(read(Path::new(path))?),
        (_, Some(name)) => Start::Template(name.clone()),
        _ if args.bare => Start::Text(String::new()),
        _ => Start::ByKind,
    };
    let all = match &args.from {
        Some(from) => ops::drafts(&read(from)?).map_err(CliError::Said)?,
        None => vec![NewItem {
            title: args.title.unwrap_or_default(),
            kind,
            body,
            name: None,
            parent: args.parent,
            labels: args.label.join(" "),
            requires: args.requires.join(" "),
            impact: args.impact,
            estimate: args.estimate,
            due: args.due,
            owner: args.owner,
            assignees: args.assign.join(" "),
            teams: args.team.join(" "),
        }],
    };
    let several = args.from.is_some();
    let mut space = open(c, args.dry_run)?;
    let Some(done) = ask_for(c, &mut space, Request::New(all.into()), args.dry_run)? else {
        return Ok(Outcome::Wrong);
    };
    if args.dry_run {
        return tell(c, &done.change, &done.warnings, true);
    }
    let plan = space.plan();
    let path = |id: &ItemId| {
        plan.get(id)
            .map(|i| i.place.on_disk(&plan.root).to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    if args.format == Format::Json {
        /// An item that was made, and where its file is.
        #[derive(serde::Serialize)]
        struct Made<'p> {
            id: &'p ItemId,
            path: String,
        }
        let made: Vec<Made<'_>> = done
            .change
            .created
            .iter()
            .map(|id| Made { id, path: path(id) })
            .collect();
        match made.as_slice() {
            [one] if !several => c.out.json(one)?,
            _ => c.out.json(&made)?,
        }
    } else {
        let is_seen = io::stdout().is_terminal();
        for id in &done.change.created {
            match plan.get(id) {
                _ if args.ids => c.out.raw(id.as_str())?,
                // For someone to read; a script gets the whole path.
                Some(item) if is_seen => {
                    c.out.text(format!("{id}  {}", item.shown()))?;
                    c.out
                        .raw(&format!("  {}", from_here(&item.place.on_disk(&plan.root)).display()))?;
                }
                _ => c.out.raw(&path(id))?,
            }
        }
    }
    done.warnings.iter().try_for_each(|w| c.err.warning(w))?; // apart from the path, which a script reads
    Ok(Outcome::Fine)
}

/// A path as it is from the current directory.
fn from_here(path: &Path) -> PathBuf {
    let Some(here) = env::current_dir().ok().filter(|_| path.is_absolute()) else {
        return path.to_owned();
    };
    let shared = here
        .components()
        .zip(path.components())
        .take_while(|(a, b)| a == b)
        .count();
    if shared == 0 {
        return path.to_owned(); // on another drive
    }
    let up = here.components().skip(shared).map(|_| Component::ParentDir);
    up.chain(path.components().skip(shared)).collect()
}

// -- any number of items --------------------------------------------------------------------------

fn refuse<T>(why: impl Into<String>) -> Result<T> {
    Err(CliError::Said(why.into()))
}

/// What was typed, being read from the front: what to set, if there's anything, then the items.
struct Given<'g> {
    words: VecDeque<&'g str>,
    several: &'g Several,
    example: &'static str,
    plan: &'g Plan,
}

impl Given<'_> {
    /// Refuses an item where something else goes: any full id, and a number, or a short id, that's an item of this plan.
    /// Not one with letters in its number: `2d` is an estimate, and `ada` is someone.
    fn misplaced(&self, word: &str) -> Result<()> {
        let is_short = || {
            let letters = word.trim_end_matches(|c: char| c.is_ascii_digit());
            let there = |id: ItemId| self.plan.get(&id).is_some();
            letters.len() < word.len()
                && self.plan.ids.is_prefix(letters)
                && self.plan.ids.typed(word).is_some_and(there)
        };
        if looks_like_id(word) && self.plan.ids.typed(word).is_some() || is_short() {
            refuse(format!("items go last: {}", self.example))
        } else {
            Ok(())
        }
    }

    /// The value a command sets.
    fn value(&mut self, what: &str) -> Result<String> {
        let word = self.any_value(what)?;
        self.misplaced(&word)?;
        Ok(word)
    }

    /// The same, where a number is as good a value as any.
    fn any_value(&mut self, what: &str) -> Result<String> {
        match self.words.pop_front() {
            Some(word) if looks_like_id(word) => self.misplaced(word).map(|()| word.to_owned()),
            Some(word) => Ok(word.to_owned()),
            None => refuse(format!("give {what}, then the items: {}", self.example)),
        }
    }

    /// Whether to add or remove, for a command that starts with one of them.
    fn adds(&mut self) -> Result<bool> {
        self.verb(&["add", "remove"]).map(|v| v == "add")
    }

    /// The first word, which must be one of these.
    fn verb(&mut self, verbs: &[&'static str]) -> Result<&'static str> {
        let first = self.words.pop_front().unwrap_or_default();
        match verbs.iter().find(|v| **v == first) {
            Some(verb) => Ok(verb),
            None => {
                self.misplaced(first)?;
                let said = match verbs {
                    [one, two] => format!("{one} or {two}"),
                    [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
                    [] => String::new(),
                };
                refuse(format!("say {said} first: {}", self.example))
            }
        }
    }

    /// The items named, or those `--where` matches: which is asked about, if there's someone to ask.
    fn items(&self) -> Result<Items<'_>> {
        match &self.several.query {
            None if self.words.is_empty() => {
                refuse(format!("name an item, or several, or use --where: {}", self.example))
            }
            None => Ok(Items::Named(self.words.iter().map(|w| (*w).to_owned()).collect())),
            Some(_) if !self.words.is_empty() => refuse(format!(
                "give items or --where, not both: {}",
                text::join(&self.words, " ")
            )),
            Some(query) => {
                let agreed = !interactive() || self.several.yes || self.several.dry_run;
                Ok(Items::Matching {
                    query: query.as_str().into(),
                    agreed,
                })
            }
        }
    }
}

pub(super) fn several(c: &mut Context, command: &EachCommand) -> Result<Outcome> {
    let (several, example) = command.items();
    let mut space = open(c, several.dry_run)?;
    let plan = Arc::clone(space.plan());
    let mut given = Given {
        words: several.words.iter().map(String::as_str).collect(),
        several,
        example,
        plan: &plan,
    };
    let change = change(command, &mut given)?;
    let request = change.to(given.items()?);
    let done = ask_for(c, &mut space, request, several.dry_run).map_err(|why| match why {
        CliError::Edit(why @ EditError::OpenBelow { .. }) => CliError::Said(format!(
            "{why}. Finish that first, or everything at once with --cascade"
        )),
        why => why,
    })?;
    match done {
        Some(done) => tell(c, &done.change, &done.warnings, several.dry_run),
        None => {
            c.out.dim("nothing written")?;
            Ok(Outcome::Wrong)
        }
    }
}

fn confirm(c: &mut Context, plan: &Plan, found: &[String]) -> Result<bool> {
    for item in found
        .iter()
        .take(SUMMARY_SHOWN)
        .filter_map(|name| ops::item(plan, name).ok())
    {
        c.out.text(format!("  {}  {}", item.id, item.shown()))?;
    }
    if found.len() > SUMMARY_SHOWN {
        c.out.dim(format!("  and {} more", found.len() - SUMMARY_SHOWN))?;
    }
    let these = if found.len() == 1 {
        "this item".to_owned()
    } else {
        format!("these {} items", found.len())
    };
    Ok(ask(&format!("Change {these}? [y/N] ")).is_some_and(|a| yes(&a, false)))
}

/// Ask whoever is at the terminal what was decided. Leaving one empty cancels the change.
fn ask_answers(c: &mut Context, plan: &Plan, decisions: &[ItemId]) -> Result<Option<Vec<(String, String)>>> {
    let mut out = Vec::new();
    for (n, item) in decisions.iter().filter_map(|d| plan.get(d)).enumerate() {
        let of = if decisions.len() > 1 {
            format!("  decision {} of {}", n + 1, decisions.len())
        } else {
            String::new()
        };
        c.out
            .line(Line::styled(Style::BOLD, format!("{}  {}", item.id, item.shown())).with(Style::DIM, of))?;
        let about = ops::question(plan, item);
        if !about.is_empty() {
            c.out.quoted(&about)?;
        }
        let answer = ask(&format!(
            "Your answer to {}, recorded in the plan (empty to cancel): ",
            item.id
        ))
        .unwrap_or_default();
        if answer.trim().is_empty() {
            return Ok(None);
        }
        out.push((item.name().to_owned(), answer.trim().to_owned()));
    }
    Ok(Some(out))
}

/// What a command asks for.
fn change<'c>(command: &'c EachCommand, given: &mut Given<'_>) -> Result<ItemChange<'c>> {
    Ok(match command {
        EachCommand::Status {
            cascade,
            answer,
            on,
            assign,
            no_claim,
            force,
            why,
            remaining,
            ..
        } => {
            let status = given.value("a status")?;
            let is_not = |wanted: &[Status]| Status::parse(&status).is_some_and(|s| !wanted.contains(&s));
            if (*cascade || !answer.is_empty()) && is_not(&[Status::Done]) {
                let option = if *cascade { "--cascade" } else { "--answer" };
                return refuse(format!("{option} is for finishing items: {NAME} status done"));
            }
            if *no_claim && is_not(&[Status::InProgress]) {
                return refuse(format!("--no-claim is for starting items: {NAME} status in-progress"));
            }
            if *force && is_not(&[Status::InProgress]) {
                return refuse(format!("--force is for starting items: {NAME} status in-progress"));
            }
            if !assign.is_empty() && is_not(&[Status::InProgress, Status::HandedOff]) {
                return refuse(format!(
                    "--assign is for starting items, or handing them off: {NAME} status in-progress, or handed-off"
                ));
            }
            if (why.is_some() || remaining.is_some()) && is_not(&[Status::HandedOff]) {
                let option = if why.is_some() { "--why" } else { "--remaining" };
                return refuse(format!(
                    "{option} is for handing items off: {NAME} status handed-off --assign HANDLE"
                ));
            }
            if Status::parse(&status) == Some(Status::HandedOff) && !assign.is_empty() {
                return Ok(ItemChange::HandOff {
                    to: assign.join(" ").into(),
                    why: why.as_deref().map(Into::into),
                    remaining: remaining.as_deref().map(Into::into),
                    on: on.as_deref().map(Into::into),
                });
            }
            let mut answers = Vec::new();
            for one in answer {
                let Some((id, text)) = one.split_once('=') else {
                    return refuse(format!(
                        "--answer takes a decision and its answer, like T00007='Postgres', not {one}"
                    ));
                };
                answers.push((id.to_owned(), text.to_owned()));
            }
            ItemChange::Status {
                status: status.into(),
                cascade: *cascade,
                answers,
                on: on.as_deref().map(Into::into),
                assign: if *no_claim {
                    Assign::AsItIs
                } else if assign.is_empty() {
                    Assign::Starter
                } else {
                    Assign::Only(assign.join(" ").into())
                },
                force: *force,
            }
        }
        EachCommand::Require {
            event: Some(what),
            expected,
            ..
        } => ItemChange::Wait(NewWait {
            kind: WaitKind::Event,
            text: what.clone(),
            what: None,
            days: expected.iter().map(|day| ("expected", day.clone())).collect(),
        }),
        EachCommand::Require {
            link: Some(link),
            what,
            expected,
            ..
        } => ItemChange::Wait(NewWait {
            kind: WaitKind::Link,
            text: link.clone(),
            what: what.clone(),
            days: expected.iter().map(|day| ("expected", day.clone())).collect(),
        }),
        EachCommand::Require {
            hold: Some(why),
            until,
            review,
            ..
        } => {
            let until = until.iter().map(|day| ("until", day.clone()));
            ItemChange::Wait(NewWait {
                kind: WaitKind::Hold,
                text: why.clone(),
                what: None,
                days: until.chain(review.iter().map(|day| ("review", day.clone()))).collect(),
            })
        }
        EachCommand::Unrequire { event: Some(text), .. } => end_wait(given, WaitKind::Event, text)?,
        EachCommand::Unrequire { link: Some(text), .. } => end_wait(given, WaitKind::Link, text)?,
        EachCommand::Unrequire { hold: Some(text), .. } => end_wait(given, WaitKind::Hold, text)?,
        EachCommand::Require { on, .. } => ItemChange::Require {
            on: (required(given, on)?).into(),
        },
        EachCommand::Unrequire { on, .. } => ItemChange::Unrequire {
            on: (required(given, on)?).into(),
        },
        EachCommand::Move { to, top, .. } => {
            let under = to.clone().filter(|t| !t.is_empty());
            if *top == under.is_some() {
                return refuse(format!(
                    "say where: {}; or --top to take items out of their parent",
                    given.example
                ));
            }
            ItemChange::Move {
                under: under.map(Into::into),
            }
        }
        EachCommand::Drop {
            duplicate_of: Some(of), ..
        } => ItemChange::Duplicate { of: of.into() },
        EachCommand::Drop { .. } => ItemChange::Drop {
            reason: (given.value("the reason")?).into(),
        },
        EachCommand::Estimate { remaining, clear, .. } => {
            // With --remaining, the total may be left out: the first word is one only if it isn't an item.
            let is_total = |w: &str| NewEstimate::typed(Some(w), None).is_ok_and(|e| e.is_readable());
            let total = match (clear, remaining) {
                (true, _) => Some(ops::NONE.to_owned()),
                (_, Some(_)) if !given.words.front().is_some_and(|w| is_total(w)) => None,
                _ => Some(given.value("a total")?),
            };
            ItemChange::Estimate {
                total: total.map(Into::into),
                remaining: remaining.as_deref().map(Into::into),
            }
        }
        EachCommand::Impact { clear, .. } => ItemChange::Impact {
            impact: if *clear {
                None
            } else {
                Some(given.value("an impact: XS, S, M, L, or XL")?.into())
            },
        },
        EachCommand::Due { clear, .. } => ItemChange::Due {
            date: if *clear {
                None
            } else {
                Some(given.value("a date")?.into())
            },
        },
        EachCommand::Label { .. } => {
            // A label from a group put in place of another from it: added, where there's none.
            let verb = given.verb(&["add", "remove", "swap"])?;
            let (adds, swap) = (verb != "remove", verb == "swap");
            let (add, remove) = added(adds, given.any_value("a label")?);
            ItemChange::Labels {
                add: add.into(),
                remove: remove.into(),
                swap,
            }
        }
        EachCommand::Owner { clear, .. } => {
            let who = if *clear {
                None
            } else {
                Some(given.value("a handle (or me)")?)
            };
            ItemChange::Owner {
                who: who.map(Into::into),
            }
        }
        EachCommand::Assign { clear, teams, .. } => {
            let adds = match given.words.front() {
                Some(&"add") if !clear => Some(true),
                Some(&"remove") if !clear => Some(false),
                _ => None, // `assign ana T00004` sets who is doing it, as the terminal UI does
            };
            if adds.is_some() {
                given.words.pop_front();
            }
            let what = if *teams { "a team" } else { "who" };
            let who = match adds {
                _ if *clear => Who::Nobody,
                None => Who::Only((given.value(what)?).into()),
                Some(adds) => {
                    let (add, remove) = added(adds, given.value(what)?);
                    Who::Change {
                        add: add.into(),
                        remove: remove.into(),
                    }
                }
            };
            if *teams {
                return Ok(ItemChange::Teams(who));
            }
            ItemChange::People {
                role: Role::Assignee,
                who,
            }
        }
        EachCommand::Watch { .. } => {
            let adds = given.adds()?;
            // Who may be left out, for yourself: the first word is them only if it names someone.
            let names = words(given.words.front().copied().unwrap_or_default());
            let known = |n: &String| {
                let handle = n.trim_start_matches('@').to_lowercase();
                handle == ME || given.plan.people.as_ref().is_some_and(|p| p.contains(&handle))
            };
            let named = !names.is_empty() && names.iter().all(known);
            let who = if named {
                given.words.pop_front().unwrap_or_default()
            } else {
                ME
            };
            let (add, remove) = added(adds, who.to_owned());
            ItemChange::People {
                role: Role::Watcher,
                who: Who::Change {
                    add: add.into(),
                    remove: remove.into(),
                },
            }
        }
    })
}

/// What to add, and what to remove.
fn added(adds: bool, typed: String) -> (String, String) {
    if adds {
        (typed, String::new())
    } else {
        (String::new(), typed)
    }
}

fn end_wait<'c>(given: &Given<'_>, kind: WaitKind, text: &'c str) -> Result<ItemChange<'c>> {
    // `--event T4` takes the item for what the event is.
    if given.words.is_empty() && given.several.query.is_none() {
        return refuse(format!("name the items before --{kind}: {}", example::END_WAIT));
    }
    Ok(ItemChange::EndWait {
        kind,
        text: text.into(),
    })
}

fn required(given: &Given<'_>, on: &[String]) -> Result<String> {
    let on = on.join(" ");
    if words(&on).is_empty() {
        refuse(format!("say what is required: {}", given.example))
    } else {
        Ok(on)
    }
}

// -- one item -------------------------------------------------------------------------------------

pub(super) fn title(c: &mut Context, id: &str, title: &str, update_links: bool, dry_run: bool) -> Result<Outcome> {
    let mut space = open(c, dry_run)?;
    // The item may come last, as it does for the commands that take several.
    let is_item = |typed: &str| {
        space
            .plan()
            .canonical(typed)
            .is_some_and(|i| space.plan().get(&i).is_some())
    };
    let (id, title) = if !is_item(id) && is_item(title) {
        (title, id)
    } else {
        (id, title)
    };
    let request = Request::Title {
        item: id.into(),
        title: title.into(),
        was: None,
        links: Some(update_links),
    };
    let was = space
        .plan()
        .canonical(id)
        .and_then(|i| space.plan().get(&i).map(|i| format!("[{}: {}]", i.id, i.title)));
    let Some(mut done) = ask_for(c, &mut space, request, dry_run)? else {
        return Ok(Outcome::Wrong);
    };
    if !done.left.is_empty() {
        let links = if done.left.len() == 1 { "links" } else { "link" };
        done.change.hint = Some(format!(
            "{} still {links} to it as {}: {}; --update-links changes them too",
            text::count(done.left.len(), "item"),
            was.unwrap_or_default(),
            text::join(&done.left, ", "),
        ));
    }
    tell(c, &done.change, &done.warnings, dry_run)
}

/// The text first, however long it takes to write or arrive; then the change, to the plan as it is by
/// then.
pub(super) fn edit(c: &mut Context, args: &EditArgs) -> Result<Outcome> {
    let plan = c.plan()?;
    let item = ops::item(&plan, &args.id)?;
    let piped = !io::stdin().is_terminal();
    let part = match (&args.section, &args.append) {
        (Some(name), _) => Part::Section(name.clone()),
        (_, Some(name)) => Part::EndOf(name.clone()),
        _ if piped => Part::Body,
        _ => Part::File,
    };
    let request = |text, was| Request::Write {
        item: item.id.to_string().into(),
        part: part.clone(),
        text,
        was,
        create: args.create,
    };
    if piped {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text)?;
        let mut space = open(c, args.dry_run)?;
        let Some(done) = ask_for(c, &mut space, request(text.into(), None), args.dry_run)? else {
            return Ok(Outcome::Wrong);
        };
        return tell(c, &done.change, &done.warnings, args.dry_run);
    }
    let mut was = ops::text_of(&plan, item, &part)?;
    let mut text = was.clone();
    // If what's written is refused, say why and offer it back, so nothing is lost to a mistake.
    loop {
        let written = editor::run(&text, &item.id, ".md").map_err(|e| CliError::Said(e.to_string()))?;
        if written.text == was {
            written.done();
            c.out.dim("no change")?;
            return Ok(Outcome::Fine);
        }
        match write(
            c,
            &request(written.text.clone().into(), Some(was.clone().into())),
            args.dry_run,
        ) {
            Ok(Reply::Done(done)) => {
                written.done();
                return tell(c, &done.change, &done.warnings, args.dry_run);
            }
            Ok(Reply::Question(question)) => {
                if let Question::Versions { both, theirs } = question {
                    (text, was) = (both, theirs);
                }
                c.err.error(
                    "it changed while you edited it, in the same places; both versions are marked, to choose between",
                )?;
            }
            Err(CliError::Output(e)) => return Err(CliError::Output(e)),
            Err(why) => {
                text.clone_from(&written.text);
                c.err.error(why.to_string())?;
            }
        }
        if !again() {
            c.out
                .dim(format!("nothing written; your text is in {}", written.path.display()))?;
            return Ok(Outcome::Wrong);
        }
        written.done();
    }
}

fn write(c: &Context, request: &Request, dry_run: bool) -> Result<Reply> {
    let mut space = open(c, dry_run)?;
    Ok(if dry_run {
        space.preview(request)
    } else {
        space.apply(request)
    }?)
}

pub(super) fn again() -> bool {
    ask("Edit again? [Y/n] ").is_some_and(|a| yes(&a, true))
}

/// Edit some text until `read` can make sense of it, or whoever is editing gives up.
pub(super) fn edit_until<T, E: std::fmt::Display>(
    c: &mut Context,
    first: String,
    name: &str,
    read: impl Fn(&str) -> std::result::Result<T, E>,
) -> Result<T> {
    let mut text = first;
    loop {
        let written: Written = editor::run(&text, name, ".yml").map_err(|e| CliError::Said(e.to_string()))?;
        match read(&written.text) {
            Ok(made) => {
                written.done();
                return Ok(made);
            }
            Err(why) => c.err.error(why.to_string())?,
        }
        if !again() {
            return Err(CliError::Said(format!(
                "nothing was saved; your text is in {}",
                written.path.display()
            )));
        }
        text.clone_from(&written.text);
        written.done();
    }
}

// -- moving files ---------------------------------------------------------------------------------

/// Move items to or from the archive, or only say what would go.
fn relocate(c: &mut Context, request: Request, dry_run: bool, (did, would): (&str, &str)) -> Result<Outcome> {
    let mut space = open(c, dry_run)?;
    let Some(done) = ask_for(c, &mut space, request, dry_run)? else {
        return Ok(Outcome::Wrong);
    };
    if done.moved.is_empty() {
        c.out.text(
            "nothing to archive yet: a top-level item can go once it and everything under it are finished, and no open work \
             requires any of it",
        )?;
        return Ok(Outcome::Fine);
    }
    let ranges = id_ranges(&space.plan().ids, &done.moved);
    c.out.text(format!(
        "{} {}: {ranges}",
        if dry_run { would } else { did },
        text::count(done.moved.len(), "item")
    ))?;
    done.notes.iter().try_for_each(|n| c.out.note(n))?;
    Ok(Outcome::Fine)
}

pub(super) fn archive(c: &mut Context, items: &[String], dry_run: bool) -> Result<Outcome> {
    relocate(
        c,
        Request::Archive(((!items.is_empty()).then(|| items.join(" "))).map(Into::into)),
        dry_run,
        ("archived", "would archive"),
    )
}

pub(super) fn unarchive(c: &mut Context, items: &[String], dry_run: bool) -> Result<Outcome> {
    relocate(
        c,
        Request::Unarchive(items.join(" ").into()),
        dry_run,
        ("brought back", "would bring back"),
    )
}

/// By hand, for when the hooks aren't installed or chose the wrong item to move.
pub(super) fn renumber(c: &mut Context, items: &[String], to: Option<&str>, dry_run: bool) -> Result<Outcome> {
    let mut space = open(c, dry_run)?;
    let request = Request::Renumber {
        items: items.join(" ").into(),
        to: to.map(str::to_owned).map(Into::into),
    };
    let Some(done) = ask_for(c, &mut space, request, dry_run)? else {
        return Ok(Outcome::Wrong);
    };
    let would = if dry_run { "would move " } else { "" };
    let name = |place: &str| place.rsplit('/').next().unwrap_or_default().to_owned();
    done.renumbered
        .iter()
        .try_for_each(|m| c.out.text(format!("{would}{} → {}", m.file.name(), name(&m.new_place))))?;
    done.notes.iter().try_for_each(|n| c.out.note(n))?;
    Ok(Outcome::Fine)
}
