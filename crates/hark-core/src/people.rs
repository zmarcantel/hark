//! People: who owns, does and watches the work, and who is mentioned in it.
//!
//! People are defined once, in `.plan/people.yml`, under short handles:
//!
//! ```yaml
//! zach:
//!   name: Zach Marcantel
//!   emails: [zach@work.example, 12345+zach@users.noreply.github.com]
//!   username: {github: zmarcantel, slack: zach.m}
//! ```
//!
//! Items name people by handle, in `owner`, `assignees` and `watchers`, and in their bodies as
//! `@zach`. A handle is stable where an email isn't: people have several, and change them. Emails are
//! only how a person is recognised, as the one running hark (from git's user.email) or as the
//! author of a commit. Usernames, what they're called in other software, are only for finding them by.

use std::{
    collections::{BTreeSet, HashMap},
    fmt,
    ops::Range,
};

use jiff::civil::Date;
use thiserror::Error;

use crate::{
    NAME,
    change::edit::{comment_of, is_comment},
    config::{Config, DAY_PROBLEM, DAYS_PROBLEM, Env, day_of, days_of},
    format::characters::line_problem,
    format::item::Handle,
    format::parse,
    format::units::{UnitError, WorkWeek, parse_date, parse_date_field},
    format::yaml::{self, Value},
    history::{History, Identity},
    plan::report::{self, Severity},
    storage::Storage,
    teams::entry_of,
    text,
};

pub const PEOPLE_FILE: &str = "people.yml";
/// In commands and searches, whoever is running hark.
pub const ME: &str = "me";
/// What a search says of a role: that nobody has it, or someone does.
pub(crate) const NOBODY: &str = "none";
pub(crate) const ANYBODY: &str = "any";
/// Words that can't be anyone's handle, as they mean something else wherever a handle can be typed.
const TAKEN: [&str; 3] = [ME, NOBODY, ANYBODY];

fn meaning(word: &str) -> String {
    match word {
        ME => format!("it means whoever is running {NAME}"),
        _ => format!("a search such as assignee:{word} means it"),
    }
}
const ME_VARIABLE: &str = crate::variable!("ME");
pub(crate) const FIELDS: [&str; 6] = ["name", "emails", "username", "work", "away", "left"];
const WORK_FIELDS: [&str; 2] = ["days", "hours_per_day"];

/// When someone works, where that isn't as the project does.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Work {
    /// From Monday. At least one.
    pub days: Option<[bool; 7]>,
    pub hours_per_day: Option<f64>,
}

impl Work {
    fn is_empty(&self) -> bool {
        *self == Work::default()
    }

    /// `mon, tue`.
    pub fn days(&self) -> Option<String> {
        let days = WorkWeek::DAYS.iter().zip(self.days?).filter(|(_, is)| *is);
        Some(text::join(days.map(|(day, _)| day), ", "))
    }
}

/// `mon, tue, 6h a day`.
impl fmt::Display for Work {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hours = self.hours_per_day.map(|h| format!("{h}h a day"));
        f.write_str(&text::join(self.days().into_iter().chain(hours), ", "))
    }
}

/// A day, or several from the first to the last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Days {
    pub first: Date,
    pub last: Date,
}

impl fmt::Display for Days {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.first == self.last {
            write!(f, "{}", self.first)
        } else {
            write!(f, "{}..{}", self.first, self.last)
        }
    }
}

impl Days {
    fn parse(typed: &str) -> Result<Days, PersonError> {
        let (first, last) = typed.split_once("..").unwrap_or((typed, typed));
        let days = Days {
            first: parse_date(first.trim())?,
            last: parse_date(last.trim())?,
        };
        if days.last < days.first {
            return Err(PersonError::Backwards(days));
        }
        Ok(days)
    }
}

/// Days away as typed: each a day or `FIRST..LAST`, with commas or spaces between.
pub fn parse_away(typed: &str) -> Result<Vec<Days>, PersonError> {
    let each = typed.split([',', ' ']).filter(|t| !t.is_empty());
    each.map(Days::parse).collect()
}

/// Days worked as typed, like `mon,tue`; none for the project's.
pub fn parse_worked(typed: &str) -> Result<Option<[bool; 7]>, PersonError> {
    let days: Vec<Value> = typed
        .to_lowercase()
        .split([',', ' '])
        .filter(|t| !t.is_empty())
        .map(|t| Value::Str(t.to_owned()))
        .collect();
    match days.as_slice() {
        [] => Ok(None),
        [Value::Str(none)] if none == NOBODY => Ok(None),
        _ => days_of(&Value::List(days)).map(Some).ok_or(PersonError::Days),
    }
}

/// The hours of a day's work as typed, like `6`, or `6h`; none for the project's.
pub fn parse_hours(typed: &str) -> Result<Option<f64>, PersonError> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() || typed == NOBODY {
        return Ok(None);
    }
    let hours = typed.trim_end_matches('h').parse().map_err(|_| PersonError::Hours)?;
    day_of(&Value::Float(hours)).map(Some).ok_or(PersonError::Hours)
}

/// `work` as a file has it, and what's wrong with it.
fn work_in(value: Option<&Value>) -> (Work, Vec<(Severity, String)>) {
    let mut problems = Vec::new();
    let Some(value) = value.filter(|v| **v != Value::Null) else {
        return (Work::default(), problems);
    };
    let Some(all) = value.to_map() else {
        let why = "'work' must be a mapping, like {days: [mon, tue], hours_per_day: 6}";
        return (Work::default(), vec![(Severity::Slip, why.to_owned())]);
    };
    for key in all.unknown_keys(&WORK_FIELDS) {
        let (severity, why) = report::unknown("field", &key, &WORK_FIELDS);
        problems.push((severity, format!("'work' has an {why}")));
    }
    let mut wrong =
        |field: &str, why: &str| problems.push((Severity::Slip, format!("'work' has a '{field}' that {why}")));
    let given = |key| all.get(key).filter(|v| **v != Value::Null);
    let work = Work {
        days: given("days").and_then(|v| {
            let days = days_of(v);
            if days.is_none() {
                wrong("days", DAYS_PROBLEM);
            }
            days
        }),
        hours_per_day: given("hours_per_day").and_then(|v| {
            // A file's numbers are read as they're written, unlike a config's.
            let plain = |t: &&str| t.bytes().all(|b| b.is_ascii_digit() || b == b'.');
            let hours = match v.as_str().filter(plain) {
                Some(text) => text.parse().ok().and_then(|n| day_of(&Value::Float(n))),
                None => day_of(v),
            };
            if hours.is_none() {
                wrong("hours_per_day", DAY_PROBLEM);
            }
            hours
        }),
    };
    (work, problems)
}

/// `away` as a file has it, and what's wrong with it.
fn away_in(value: Option<&Value>) -> (Vec<Days>, Vec<(Severity, String)>) {
    let Some(value) = value.filter(|v| **v != Value::Null) else {
        return (Vec::new(), Vec::new());
    };
    let Some(all) = value.as_strings() else {
        let why = "'away' must be a list of days, like 2027-05-14 or 2027-03-01..2027-03-12";
        return (Vec::new(), vec![(Severity::Slip, why.to_owned())]);
    };
    let (mut days, mut problems) = (Vec::new(), Vec::new());
    for each in all {
        match Days::parse(each) {
            Ok(one) => days.push(one),
            Err(why) => problems.push((Severity::Slip, format!("'away': {why}"))),
        }
    }
    (days, problems)
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Person {
    pub handle: String,
    pub name: String,
    pub emails: Vec<String>,
    pub usernames: Vec<Username>,
    pub work: Work,
    /// The days they don't work, in the order the file has them.
    pub away: Vec<Days>,
    /// Their last day.
    pub left: Option<Date>,
    /// The fields that have a mistake in them, of `work`, `away`, and `left`. What's wrong isn't in those here.
    pub mistaken: Vec<&'static str>,
}

/// What someone is called in other software: in the one that's named, or, if none is, wherever they have a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Username {
    pub service: Option<String>,
    pub name: String,
}

impl Username {
    /// Whether the two could be the same account.
    fn is_also(&self, other: &Username) -> bool {
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        let services = self.service.as_ref().zip(other.service.as_ref());
        same(&self.name, &other.name) && services.is_none_or(|(a, b)| same(a, b))
    }

    /// As it's typed: `github=zmarcantel`, or `zmarcantel`.
    pub fn typed(&self) -> String {
        match &self.service {
            Some(service) => format!("{service}={}", self.name),
            None => self.name.clone(),
        }
    }

    /// Whether it, or a word in it, starts with this, in lower case.
    fn starts_with(&self, start: &str) -> bool {
        let name = self.name.to_lowercase();
        name.starts_with(start) || name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(start))
    }
}

impl fmt::Display for Username {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.service.as_deref().unwrap_or("username"), self.name)
    }
}

/// Usernames as typed, each `NAME` or `SERVICE=NAME`; the empty ones are none.
pub fn parse_usernames<T: AsRef<str>>(typed: &[T]) -> Result<Vec<Username>, PersonError> {
    let typed = typed.iter().map(|t| t.as_ref().trim()).filter(|t| !t.is_empty());
    let usernames = typed.map(|t| match t.split_once('=') {
        Some((service, name)) => Username {
            service: Some(service.trim().to_owned()),
            name: name.trim().to_owned(),
        },
        None => Username {
            service: None,
            name: t.to_owned(),
        },
    });
    let usernames: Vec<Username> = usernames.collect();
    check_usernames(&usernames)?;
    Ok(usernames)
}

/// One that's for everything, or one for each of several services.
fn check_usernames(usernames: &[Username]) -> Result<(), PersonError> {
    let empty = |u: &Username| u.name.is_empty() || u.service.as_ref().is_some_and(String::is_empty);
    if usernames.iter().any(empty) {
        return Err(PersonError::Usernames);
    }
    if usernames.len() > 1 && usernames.iter().any(|u| u.service.is_none()) {
        return Err(PersonError::WhichService);
    }
    let mut services = BTreeSet::new();
    for service in usernames.iter().filter_map(|u| u.service.as_ref()) {
        if !services.insert(service.to_lowercase()) {
            return Err(PersonError::ServiceTwice(service.clone()));
        }
    }
    Ok(())
}

/// Usernames as a file has them: one name, or a name by service.
fn usernames_in(value: Option<&Value>) -> Result<Vec<Username>, PersonError> {
    let usernames = match value {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Str(name)) if name.trim().is_empty() => Vec::new(),
        Some(Value::Str(name)) => vec![Username {
            service: None,
            name: name.trim().to_owned(),
        }],
        Some(Value::Map(services)) => services
            .iter()
            .map(|(service, name)| {
                Some(Username {
                    service: Some(service.as_str()?.to_owned()),
                    name: name.as_str()?.trim().to_owned(),
                })
            })
            .collect::<Option<_>>()
            .ok_or(PersonError::Usernames)?,
        Some(_) => return Err(PersonError::Usernames),
    };
    check_usernames(&usernames)?;
    Ok(usernames)
}

/// Usernames as they're written in a file.
fn render_usernames(usernames: &[Username]) -> String {
    match usernames {
        [] => String::new(),
        [Username { service: None, name }] => yaml::render_str(name, false),
        _ => {
            let each = usernames.iter().map(|u| {
                let service = yaml::render_str(u.service.as_deref().unwrap_or_default(), true);
                format!("{service}: {}", yaml::render_str(&u.name, true))
            });
            format!("{{{}}}", text::join(each, ", "))
        }
    }
}

/// Someone found by what was typed, and the username that it was, if it wasn't their handle or name.
#[derive(Debug, Clone, Copy)]
pub struct Found<'p> {
    pub person: &'p Person,
    pub by: Option<&'p Username>,
}

impl Found<'_> {
    /// Who that is, and why they were found: `Zach Marcantel, github: zmarcantel`.
    pub fn hint(&self) -> String {
        let name = Some(self.person.name.clone()).filter(|n| !n.is_empty());
        text::join(name.into_iter().chain(self.by.map(ToString::to_string)), ", ")
    }
}

impl Person {
    /// What of theirs isn't one line that can be seen, and why.
    fn line_problems(&self) -> impl Iterator<Item = (&'static str, String)> + '_ {
        let services = self.usernames.iter().filter_map(|u| u.service.as_ref());
        let usernames = self.usernames.iter().map(|u| &u.name).chain(services);
        let all = [("name", &self.name)]
            .into_iter()
            .chain(self.emails.iter().map(|e| ("emails", e)))
            .chain(usernames.map(|u| ("username", u)));
        all.filter_map(|(field, said)| Some((field, line_problem(said)?)))
    }

    /// `ana (Ana Ruiz)`.
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            self.handle.clone()
        } else {
            format!("{} ({})", self.handle, self.name)
        }
    }

    /// Whether their last day is over.
    pub fn is_gone(&self, today: Date) -> bool {
        self.left.is_some_and(|last| last < today)
    }

    /// The fields that differ from another's, in the order they're written in.
    pub(crate) fn changed_from(&self, was: &Person) -> Vec<&'static str> {
        let all = [
            ("name", self.name != was.name),
            ("emails", self.emails != was.emails),
            ("username", self.usernames != was.usernames),
            ("work", self.work != was.work),
            ("away", self.away != was.away),
            ("left", self.left != was.left),
        ];
        all.into_iter().filter(|(_, is)| *is).map(|(field, _)| field).collect()
    }

    pub(crate) fn has_email(&self, email: &str) -> bool {
        self.emails.iter().any(|e| e.to_lowercase() == email.to_lowercase())
    }
}

/// The people in a plan, in the order its file has them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct People(Vec<Person>);

impl People {
    pub fn get(&self, handle: &str) -> Option<&Person> {
        self.0.iter().find(|p| p.handle == handle)
    }

    pub(crate) fn with_email(&self, email: &str) -> Option<Handle> {
        let found = self.0.iter().find(|p| p.has_email(email));
        found.map(|p| Handle::from(p.handle.as_str()))
    }

    /// With this person as they are here, in place of who has their handle.
    pub(crate) fn with(mut self, person: Person) -> People {
        match self.0.iter_mut().find(|p| p.handle == person.handle) {
            Some(there) => *there = person,
            None => self.0.push(person),
        }
        self
    }

    pub fn contains(&self, handle: &str) -> bool {
        self.get(handle).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Person> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Everyone whose handle, a word of whose name, or one of whose usernames starts with this. Those found by a
    /// username come last, and say which.
    pub fn like(&self, start: &str) -> Vec<Found<'_>> {
        let start = start.to_lowercase();
        let named = |p: &&Person| {
            p.handle.starts_with(&start) || p.name.to_lowercase().split_whitespace().any(|w| w.starts_with(&start))
        };
        let (by_name, others): (Vec<_>, Vec<_>) = self.0.iter().partition(named);
        let by_username = others.into_iter().filter_map(|person| {
            let by = person.usernames.iter().find(|u| u.starts_with(&start))?;
            Some(Found { person, by: Some(by) })
        });
        let by_name = by_name.into_iter().map(|person| Found { person, by: None });
        let mut out: Vec<Found<'_>> = by_name.chain(by_username).collect();
        out.sort_by_key(|f| (f.by.is_some(), &f.person.handle));
        out
    }

    /// Whoever has exactly this username, on any service.
    pub(crate) fn by_username(&self, name: &str) -> Option<(&Person, &Username)> {
        let is = |u: &&Username| u.name.to_lowercase() == name.to_lowercase();
        self.0.iter().find_map(|p| Some((p, p.usernames.iter().find(is)?)))
    }

    /// Each known email, lowercased, and whose it is: how a commit's author becomes a handle.
    pub(crate) fn by_email(&self) -> HashMap<String, Handle> {
        self.0
            .iter()
            .flat_map(|p| {
                p.emails
                    .iter()
                    .map(|e| (e.to_lowercase(), Handle::from(p.handle.as_str())))
            })
            .collect()
    }
}

/// Whether this can be a handle: lowercase letters, digits, - and _, starting with a letter or digit.
pub(crate) fn is_handle(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit()) && text.bytes().all(in_handle)
}

fn in_handle(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
}

/// A body in pieces, in order, all of it: each with whether it's code, as Markdown has it: in backticks,
/// fenced or indented.
fn pieces(body: &str) -> Vec<(bool, &str)> {
    use pulldown_cmark::{Event, Parser, Tag};
    let code = Parser::new(body)
        .into_offset_iter()
        .filter(|(event, _)| matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_))))
        .map(|(_, at)| at);
    let mut out = Vec::new();
    let mut at = 0;
    for range in code {
        if range.start < at {
            continue; // inside a block already taken
        }
        out.push((false, text::slice(body, at, range.start)));
        out.push((true, text::slice(body, range.start, range.end)));
        at = range.end;
    }
    out.push((false, text::slice_from(body, at)));
    out
}

/// Where each `@handle` is in prose, and the handle: not in an email address or a path.
fn at_handles(prose: &str) -> impl Iterator<Item = (usize, &str)> {
    prose.match_indices('@').filter_map(|(at, _)| {
        let before = text::slice_to(prose, at).chars().next_back();
        if before.is_some_and(|c| text::is_word(c) || matches!(c, '@' | '.' | '/' | '`' | '-')) {
            return None;
        }
        let rest = text::slice_from(prose, at + 1);
        let length = rest.bytes().take_while(|b| in_handle(*b)).count();
        let after = text::slice_from(rest, length).chars().next();
        let handle = text::slice_to(rest, length).trim_end_matches('-');
        (is_handle(handle) && !after.is_some_and(|c| text::is_word(c) || c == '@')).then_some((at, handle))
    })
}

/// The handles a body mentions as @handle, outside code.
pub fn mentions(body: &str) -> BTreeSet<Handle> {
    if !body.contains('@') {
        return BTreeSet::new();
    }
    pieces(body)
        .into_iter()
        .filter(|(code, _)| !code)
        .flat_map(|(_, prose)| at_handles(prose))
        .map(|(_, h)| Handle::from(h))
        .collect()
}

/// The people in a plan, and problems with the file. None when the plan has no people file, which is
/// fine until something names a person.
pub(crate) fn load(storage: &dyn Storage) -> (Option<People>, Vec<(Severity, String)>) {
    let (people, problems) = match storage.text(PEOPLE_FILE) {
        None => return (None, Vec::new()),
        Some(Ok(text)) => parse(&text),
        Some(Err(why)) => (
            People::default(),
            vec![(Severity::Error, format!("can't read it: {why}"))],
        ),
    };
    (Some(people), problems)
}

/// The people in a people file's text, and problems with it.
pub fn parse(text: &str) -> (People, Vec<(Severity, String)>) {
    let mut unknown = Vec::new();
    let mut people = People::default();
    let mut problems = Vec::new();
    let data = match yaml::load(text) {
        Ok(data) => match data.to_map() {
            Some(map) => map,
            None => {
                return (
                    people,
                    vec![(Severity::Error, "must be a mapping of handles to people".to_owned())],
                );
            }
        },
        Err(e) => return (people, vec![(Severity::Error, format!("not valid YAML: {e}"))]),
    };
    let mut owners: HashMap<String, String> = HashMap::new();
    let mut accounts: HashMap<String, Vec<(String, Username)>> = HashMap::new();
    for (handle, info) in data.iter() {
        let handle = handle.to_string();
        if !is_handle(&handle) {
            problems.push(not_a_handle(&handle));
            continue;
        }
        if TAKEN.contains(&handle.as_str()) {
            problems.push(PersonError::Taken(TAKEN.iter().find(|t| **t == handle).copied().unwrap_or(ME)).to_string());
            continue;
        }
        let Some(info) = info.to_map() else {
            problems.push(format!("{handle}: must be a mapping, with name, emails, and username"));
            continue;
        };
        for key in info.unknown_keys(&FIELDS) {
            let (severity, why) = report::unknown("field", &key, &FIELDS);
            unknown.push((severity, format!("{handle}: {why}")));
        }
        let given = |key| info.get(key).filter(|v| **v != Value::Null);
        if given("name").is_some_and(|v| v.as_str().is_none()) {
            problems.push(format!("{handle}: 'name' must be text"));
        }
        let text = |key| {
            given(key)
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
        };
        let emails: Vec<String> = match given("emails").map(Value::as_strings) {
            None => Vec::new(),
            Some(Some(emails)) => emails.into_iter().map(str::to_owned).collect(),
            Some(None) => {
                problems.push(format!("{handle}: 'emails' must be a list, like [ana@example.com]"));
                Vec::new()
            }
        };
        for email in &emails {
            let owner = owners.entry(email.to_lowercase()).or_insert_with(|| handle.clone());
            if *owner != handle {
                problems.push(format!("{handle}: {email} is also {owner}'s"));
            }
        }
        let usernames = usernames_in(given("username")).unwrap_or_else(|why| {
            problems.push(format!("{handle}: {why}"));
            Vec::new()
        });
        let mut mistaken = Vec::new();
        let mut told = |field: &'static str, problems: Vec<(Severity, String)>| {
            if problems.iter().any(|(severity, _)| *severity != Severity::Warning) {
                mistaken.push(field);
            }
            unknown.extend(
                problems
                    .into_iter()
                    .map(|(severity, why)| (severity, format!("{handle}: {why}"))),
            );
        };
        let (work, wrong) = work_in(given("work"));
        told("work", wrong);
        let (away, wrong) = away_in(given("away"));
        told("away", wrong);
        let left = given("left").map(|v| parse_date_field(v, "left")).transpose();
        let left = left.unwrap_or_else(|why| {
            told("left", vec![(Severity::Slip, why.to_string())]);
            None
        });
        for username in &usernames {
            let known = accounts.entry(username.name.to_lowercase()).or_default();
            if let Some((owner, other)) = known.iter().find(|(o, u)| *o != handle && u.is_also(username)) {
                problems.push(shared_username(&handle, username, owner, other));
            }
            known.push((handle.clone(), username.clone()));
        }
        let person = Person {
            name: text("name").unwrap_or_default(),
            usernames,
            handle,
            emails,
            work,
            away,
            left,
            mistaken,
        };
        problems.extend(
            person
                .line_problems()
                .map(|(field, why)| format!("{}: '{field}' {why}", person.handle)),
        );
        people.0.push(person);
    }
    let problems = problems.into_iter().map(|why| (Severity::Error, why));
    (people, unknown.into_iter().chain(problems).collect())
}

/// Two people with one username. If either doesn't say where it's theirs, saying so may be all it needs.
fn shared_username(handle: &str, username: &Username, owner: &str, other: &Username) -> String {
    let on = |u: &Username| u.service.as_ref().map(|s| format!(" on {s}")).unwrap_or_default();
    let said = format!(
        "{handle}: {}{} is also {owner}'s{}",
        username.name,
        on(username),
        on(other)
    );
    if username.service.is_some() && other.service.is_some() {
        said
    } else {
        format!(
            "{said}; say which service each is on, like {{github: {}}}",
            username.name
        )
    }
}

fn not_a_handle(handle: &str) -> String {
    PersonError::NotAHandle(handle.to_owned()).to_string()
}

/// A start for adding yourself: your name and email from history, a handle from your first name, and
/// whatever `base` already has.
pub fn me_from(history: &dyn History, base: Person) -> Person {
    let Identity { name, email } = history.me();
    let guess = name
        .split_whitespace()
        .next()
        .or_else(|| email.as_deref()?.split('@').next())
        .unwrap_or_default()
        .to_lowercase();
    Person {
        handle: if base.handle.is_empty() {
            guess.chars().filter(|c| c.is_ascii() && in_handle(*c as u8)).collect()
        } else {
            base.handle
        },
        name: if base.name.is_empty() { name } else { base.name },
        emails: if base.emails.is_empty() {
            email.into_iter().collect()
        } else {
            base.emails
        },
        ..base
    }
}

/// Why hark can't tell who is running it. The message is for the user.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Unknown {
    #[error("no one is defined yet: add yourself to .plan/people.yml")]
    Nobody,
    #[error("{ME_VARIABLE} is {0}, who isn't in people.yml")]
    Environment(String),
    #[error("your config says me: {0}, who isn't in people.yml")]
    Configured(String),
    #[error("git has no user.email here, so {NAME} can't tell who you are; set me: in your config")]
    NoEmail,
    #[error("no one in people.yml has your email, {0}; add it to your entry")]
    Email(String),
}

/// The handle of whoever is running hark. HARK_ME names a handle directly; otherwise the
/// personal config's `me`, or git's user.email, looked up among people's emails.
pub(crate) fn whoami(
    history: &dyn History,
    people: Option<&People>,
    env: &Env,
    config: &Config,
) -> Result<Handle, Unknown> {
    let people = people.filter(|p| !p.is_empty()).ok_or(Unknown::Nobody)?;
    if let Some(forced) = &env.me {
        return people
            .get(forced)
            .map(|p| Handle::from(p.handle.as_str()))
            .ok_or_else(|| Unknown::Environment(forced.clone()));
    }
    if let Some(me) = config.me() {
        return people
            .get(&me)
            .map(|p| Handle::from(p.handle.as_str()))
            .ok_or(Unknown::Configured(me));
    }
    let email = history.me().email.ok_or(Unknown::NoEmail)?;
    people.with_email(&email).ok_or(Unknown::Email(email))
}

// -- editing people.yml ---------------------------------------------------------------------------
//
// People are edited as text, an entry at a time, so the rest of the file keeps its order, spacing and
// comments.

/// What's wrong with a person someone typed. The message is for the user.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PersonError {
    #[error("not valid YAML: {0}")]
    Yaml(#[from] yaml::YamlError),
    #[error("expected handle:, name:, emails:, and username: lines")]
    Shape,
    #[error("unknown field '{0}'; fields are handle, name, emails, username, work, away, left")]
    UnknownField(String),
    #[error("a handle is needed: what items call them, like ana")]
    NoHandle,
    #[error("'{0}' isn't a handle: lowercase letters, digits, -, and _, like ana or j-smith")]
    NotAHandle(String),
    #[error("'{0}' can't be a handle: {why}", why = meaning(.0))]
    Taken(&'static str),
    #[error("their {0} {1}")]
    NotALine(&'static str, String),
    #[error("emails are addresses, like [ana@example.com]")]
    Emails,
    #[error("'username' must be a name, or a name for each service, like {{github: ana, slack: ana.r}}")]
    Usernames,
    #[error("with several usernames, each has to say which service it's on, like github")]
    WhichService,
    #[error(transparent)]
    Date(#[from] UnitError),
    #[error("{} ends before it starts", .0)]
    Backwards(Days),
    #[error("the days worked are from mon to sun, like mon,tue; none for the project's")]
    Days,
    #[error("the hours in a day are a number above 0, and no more than 24, like 6; none for the project's")]
    Hours,
    #[error("{0}")]
    Field(String),
    #[error("two usernames for {0}: one each")]
    ServiceTwice(String),
}

const FORM_HELP: &str = concat!(
    "# A person in .plan/people.yml. Save and close to keep it; empty the file to cancel.\n",
    "# handle: what items call them, as owner, assignee, or @mention: lowercase letters, digits, -, and _.\n",
    "# emails: the addresses they commit with. ",
    crate::name!(),
    " knows who you are from git's user.email.\n",
    "# username: what they're called elsewhere, to find them by: ana, or {github: ana, slack: ana.r}.\n",
    "# work: when they work, if not as the project does: {days: [mon, tue], hours_per_day: 6}.\n",
    "# away: days they don't work: [2027-05-14, 2027-03-01..2027-03-12].\n",
    "# left: their last day, like 2027-02-26, for someone who has left or is going to.\n",
);

fn email_list(emails: &[String]) -> String {
    format!(
        "[{}]",
        text::join(emails.iter().map(|e| yaml::render_str(e, true)), ", ")
    )
}

/// A person as an editable form, for $EDITOR or stdin.
pub fn form(person: &Person) -> String {
    let line = |key: &str, value: String| format!("{key}: {value}"); // with a space to type after
    let name = if person.name.is_empty() {
        String::new()
    } else {
        yaml::render_str(&person.name, false)
    };
    let mut out = format!(
        "{FORM_HELP}\n{}\n{}\n{}\n{}\n",
        line("handle", person.handle.clone()),
        line("name", name),
        line("emails", email_list(&person.emails)),
        line("username", render_usernames(&person.usernames)),
    );
    out += &written(person, &["work", "away", "left"], "");
    out
}

/// The lines of these of someone's fields, but for those with nothing in them.
fn written(person: &Person, fields: &[&str], margin: &str) -> String {
    let mut out = String::new();
    let mut line = |text: String| out += &format!("{margin}{text}\n");
    if fields.contains(&"name") && !person.name.is_empty() {
        line(format!("name: {}", yaml::render_str(&person.name, false)));
    }
    if fields.contains(&"emails") && !person.emails.is_empty() {
        line(format!("emails: {}", email_list(&person.emails)));
    }
    if fields.contains(&"username") && !person.usernames.is_empty() {
        line(format!("username: {}", render_usernames(&person.usernames)));
    }
    if fields.contains(&"work") && !person.work.is_empty() {
        line("work:".to_owned());
        person
            .work
            .days()
            .into_iter()
            .for_each(|days| line(format!("  days: [{days}]")));
        let hours = person.work.hours_per_day;
        hours
            .into_iter()
            .for_each(|hours| line(format!("  hours_per_day: {hours}")));
    }
    if fields.contains(&"away") && !person.away.is_empty() {
        line("away:".to_owned());
        person.away.iter().for_each(|days| line(format!("  - {days}")));
    }
    if let Some(left) = person.left.filter(|_| fields.contains(&"left")) {
        line(format!("left: {left}"));
    }
    out
}

/// A last day as typed: none for someone who's here.
pub fn parse_left(typed: &str) -> Result<Option<Date>, PersonError> {
    match typed.trim() {
        "" => Ok(None),
        none if none.eq_ignore_ascii_case(NOBODY) => Ok(None),
        day => Ok(Some(parse_date(day)?)),
    }
}

/// A person from a form, or None if it was emptied, which cancels.
pub fn parse_form(form: &str) -> Result<Option<Person>, PersonError> {
    if form
        .lines()
        .all(|l| l.trim().is_empty() || l.trim_start().starts_with('#'))
    {
        return Ok(None);
    }
    let data = yaml::load(form)?;
    let data = data.as_map().ok_or(PersonError::Shape)?;
    if let Some(unknown) = data
        .unknown_keys(&["handle", "name", "emails", "username", "work", "away", "left"])
        .into_iter()
        .next()
    {
        return Err(PersonError::UnknownField(unknown));
    }
    let text = |key| {
        data.get(key)
            .and_then(Value::as_str)
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
    };
    let handle = text("handle")
        .unwrap_or_default()
        .trim_start_matches('@')
        .to_lowercase();
    check_handle(&handle)?;
    let emails: Vec<String> = match data.get("emails") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Str(several)) => several
            .split([',', ' ', '\t', '\n'])
            .filter(|e| !e.is_empty())
            .map(str::to_owned)
            .collect(),
        Some(list) => list
            .as_strings()
            .ok_or(PersonError::Emails)?
            .into_iter()
            .map(str::to_owned)
            .collect(),
    };
    if !emails.iter().all(|e| e.contains('@')) {
        return Err(PersonError::Emails);
    }
    let (work, mut wrong) = work_in(data.get("work"));
    let (away, more) = away_in(data.get("away"));
    wrong.extend(more);
    if let Some((_, why)) = wrong.into_iter().next() {
        return Err(PersonError::Field(why));
    }
    let person = Person {
        handle,
        work,
        away,
        mistaken: Vec::new(),
        name: text("name").unwrap_or_default(),
        emails,
        usernames: usernames_in(data.get("username"))?,
        left: match data.get("left") {
            None | Some(Value::Null) => None,
            Some(day) => Some(parse_date_field(day, "left")?),
        },
    };
    let wrong = person.line_problems().next();
    match wrong {
        Some((field, why)) => Err(PersonError::NotALine(field, why)),
        None => Ok(Some(person)),
    }
}

pub(crate) fn check_handle(handle: &str) -> Result<(), PersonError> {
    match handle {
        "" => Err(PersonError::NoHandle),
        _ if TAKEN.contains(&handle) => Err(PersonError::Taken(
            TAKEN.iter().find(|t| **t == handle).copied().unwrap_or(ME),
        )),
        _ if !is_handle(handle) => Err(PersonError::NotAHandle(handle.to_owned())),
        _ => Ok(()),
    }
}

/// `text` with someone in it as they are now, in place of who they were, if they were there. What didn't change stays as
/// it's written, with what's said beside it.
pub(crate) fn with_person(text: &str, person: &Person, was: Option<&Person>) -> String {
    if let Some(edited) = was.and_then(|was| edited(text, person, was)) {
        return edited;
    }
    // One that's in braces, say. What didn't change of the last three may hold a mistake, so it stays as it is.
    let changed = person.changed_from(was.unwrap_or(&Person::default()));
    let fields: Vec<&str> = FIELDS.iter().copied().take(3).chain(changed).collect();
    let handle = yaml::render_str(&person.handle, false);
    let new = format!("{handle}:\n{}", written(person, &fields, "  "));
    replace_entry(text, &was.unwrap_or(person).handle, Some(&new), &fields)
}

/// One field of an entry, as it's written.
#[derive(Default)]
struct Part<'t> {
    key: &'t str,
    /// Comments and blank lines before it.
    above: Vec<&'t str>,
    lines: Vec<&'t str>,
}

/// The same with only the lines of what changed written again. None if the entry isn't one field after another, each on
/// lines of its own, or it wouldn't say what it should.
fn edited(text: &str, person: &Person, was: &Person) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let at = entry_at(&lines, &was.handle)?;
    let (head, held) = lines.get(at.clone())?.split_first()?;
    let (key, rest) = head.split_once(':')?; // a handle has none in it
    if !(rest.trim().is_empty() || rest.trim_start().starts_with('#')) {
        return None;
    }
    let indent = |l: &str| l.len() - l.trim_start().len();
    let is_text = |l: &str| !l.trim().is_empty() && !is_comment(l);
    let margin = held.iter().find(|l| is_text(l)).map_or(2, |l| indent(l));
    let pad = " ".repeat(margin);
    let mut parts: Vec<Part<'_>> = Vec::new();
    let mut above = Vec::new();
    for line in held.iter().copied() {
        let starts = is_text(line) && indent(line) == margin && !line.trim_start().starts_with('-');
        if starts {
            let key = line.split_once(':')?.0.trim().trim_matches(['"', '\'']);
            let above = std::mem::take(&mut above);
            let lines = vec![line];
            parts.push(Part { key, above, lines });
        } else if let Some(part) = parts.last_mut().filter(|_| is_text(line) || indent(line) > margin) {
            part.lines.append(&mut above);
            part.lines.push(line);
        } else {
            above.push(line);
        }
    }

    let changed = person.changed_from(was);
    let mut new: Vec<(&str, String)> = parts
        .iter()
        .filter_map(|part| {
            let now = if changed.contains(&part.key) {
                Some(rewritten(part, person, &pad)).filter(|now| !now.is_empty())?
            } else {
                part.lines.concat()
            };
            Some((part.key, part.above.concat() + &now))
        })
        .collect();
    for field in changed {
        let now = written(person, &[field], &pad);
        if now.is_empty() || parts.iter().any(|p| p.key == field) {
            continue;
        }
        // After the last of those that come before it.
        let sooner: Vec<&str> = FIELDS.iter().copied().take_while(|f| *f != field).collect();
        let at = new
            .iter()
            .rposition(|(key, _)| sooner.contains(key))
            .map_or(0, |n| n + 1);
        new.insert(at, (field, now));
    }
    let key = if person.handle == was.handle {
        key.to_owned()
    } else {
        yaml::render_str(&person.handle, false)
    };
    let ended = |text: String| {
        if text.is_empty() || text.ends_with('\n') {
            text
        } else {
            text + "\n"
        }
    };
    let mut out: String = lines.iter().take(at.start).copied().collect();
    out += &ended(format!("{key}:{rest}"));
    new.into_iter().for_each(|(_, now)| out += &ended(now));
    out.extend(above);
    out.extend(lines.iter().skip(at.end).copied());

    let others = |text: &str, handle: &str| -> Option<Vec<(String, Value)>> {
        let all = yaml::load(text).ok()?.to_map()?.get(handle)?.to_map()?;
        let others = all.unknown_keys(&FIELDS).into_iter();
        Some(
            others
                .filter_map(|key| Some((key.clone(), all.get(&key)?.clone())))
                .collect(),
        )
    };
    let says = parse(&out).0;
    let is_right = says
        .get(&person.handle)
        .is_some_and(|now| now.changed_from(person).is_empty())
        && others(&out, &person.handle) == others(text, &was.handle);
    is_right.then_some(out)
}

/// A field that says something else now. The entries of a list that stay do so as they're written, with the comments
/// above and beside them, and so does the comment beside its name.
fn rewritten(part: &Part<'_>, person: &Person, pad: &str) -> String {
    let now = written(person, &[part.key], pad);
    let Some((first, held)) = part.lines.split_first().filter(|_| !now.is_empty()) else {
        return now;
    };
    let first = first.trim_end();
    let beside = comment_of(first);
    let is_list = first.trim_start().trim_end_matches(beside).ends_with(':');
    let entries: Vec<String> = match part.key {
        "emails" => person.emails.iter().map(|e| yaml::render_str(e, true)).collect(),
        "away" => person.away.iter().map(ToString::to_string).collect(),
        _ => Vec::new(),
    };
    if entries.is_empty() || !is_list {
        let (line, more) = now.split_once('\n').unwrap_or((&now, ""));
        return format!("{line}{beside}\n{more}");
    }
    let mut there: Vec<(String, String)> = Vec::new();
    let mut above = String::new();
    for line in held {
        above += line;
        if let Some(one) = entry_of(line) {
            let one = if part.key == "emails" {
                yaml::render_str(&one, true)
            } else {
                one
            };
            there.push((one, std::mem::take(&mut above)));
        }
    }
    let inner = held.iter().find(|l| l.trim_start().starts_with('-'));
    let inner = inner.map_or(pad.len() + 2, |l| l.len() - l.trim_start().len());
    let mut out = format!("{first}\n");
    for one in entries {
        let kept = there
            .iter()
            .find(|(entry, _)| *entry == one)
            .map(|(_, lines)| lines.trim_end_matches('\n'));
        match kept {
            Some(lines) => out += lines,
            None => out += &format!("{}- {one}", " ".repeat(inner)),
        }
        out.push('\n');
    }
    out
}

/// Where someone's entry is, without the blank lines after it.
fn entry_at(lines: &[&str], handle: &str) -> Option<Range<usize>> {
    let starts = |line: &&str| {
        !line.starts_with([' ', '\t', '#', '\n', '\r'])
            && line
                .split_once(':')
                .is_some_and(|(key, _)| key.trim().trim_matches(['"', '\'']) == handle)
    };
    let start = lines.iter().position(starts)?;
    let is_blank = |l: &&&str| l.trim().is_empty();
    let held = lines.iter().skip(start + 1);
    let held = held.take_while(|l| is_blank(l) || l.starts_with([' ', '\t'])).count();
    // Blank lines between entries stay where they are.
    let blank = lines
        .iter()
        .take(start + 1 + held)
        .skip(start + 1)
        .rev()
        .take_while(is_blank);
    Some(start..start + 1 + held - blank.count())
}

/// `text` with the entry for `handle` replaced by `new`, or removed if `new` is None, or `new` added
/// at the end if there is no such entry. What the old one says stays, but for the fields that `new` is about.
pub(crate) fn replace_entry(text: &str, handle: &str, new: Option<&str>, written: &[&str]) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let Some(Range { start, end }) = entry_at(&lines, handle) else {
        let gap = if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        return new.map_or_else(|| text.to_owned(), |new| format!("{text}{gap}{new}"));
    };
    let before = lines.iter().take(start).copied();
    let old: Vec<&str> = lines.iter().take(end).skip(start).copied().collect();
    let kept = new.map(|_| others_in(&old, written)).unwrap_or_default();
    let after = lines.iter().skip(end).copied();
    before.chain(new).chain([kept.as_str()]).chain(after).collect()
}

/// The fields of an entry but for these, as it has them, to go under others.
fn others_in(entry: &[&str], but: &[&str]) -> String {
    let read = |text: &str| yaml::load(text).ok()?.as_map()?.iter().next()?.1.to_map();
    let Some(all) = read(&entry.concat()) else {
        return String::new();
    };
    let unknown = all.unknown_keys(but); // all that isn't one of them
    if unknown.is_empty() {
        return String::new();
    }
    let lines = entry.iter().skip(1);
    let is_text = |l: &&&str| !l.trim().is_empty() && !l.trim_start().starts_with('#');
    let indent = |l: &str| l.len() - l.trim_start().len();
    let margin = lines.clone().find(is_text).map_or(0, |l| indent(l));
    let mut out = String::new();
    let mut keeping = false;
    for line in lines {
        let key = line
            .split_once(':')
            .map(|(key, _)| key.trim().trim_matches(['"', '\'']));
        if let Some(key) =
            key.filter(|_| is_text(&line) && indent(line) == margin && !line.trim_start().starts_with('-'))
        {
            keeping = unknown.iter().any(|u| u == key);
        }
        if keeping {
            let rest = text::slice_from(line, margin.min(indent(line))).trim_end_matches(['\r', '\n']);
            out += &if rest.trim().is_empty() {
                "\n".to_owned()
            } else {
                format!("  {rest}\n")
            };
        }
    }
    // An entry on one line, or written in some other way: what it says, if not how.
    let as_lines = read(&format!("x:\n{out}"));
    let same = |key: &String| as_lines.as_ref().and_then(|m| m.get(key)) == all.get(key);
    if unknown.iter().all(same) {
        return out;
    }
    let mut typed = yaml::fields_as_typed(&entry.concat()).unwrap_or_default();
    typed.retain(|(key, _)| unknown.contains(key));
    typed.sort();
    let one = |(key, value): &(String, String)| format!("  {}: {value}\n", yaml::render_str(key, true));
    typed.iter().map(one).collect()
}

/// An item file with a handle renamed: in owner, assignees and watchers, and @mentions outside code.
pub(crate) fn rename_in_item(file: &str, old: &str, new: &str) -> String {
    let Some((_, body)) = parse::parts(file) else {
        return file.to_owned();
    };
    let end = file.len() - body.len();
    let mut out = String::with_capacity(file.len());
    let mut naming = false; // in a field that names people, which may go on over lines of its own
    for line in text::slice_to(file, end).split_inclusive('\n') {
        let mut value_at = 0;
        if !line.starts_with([' ', '\t', '-']) {
            let key = line.split(':').next().unwrap_or_default();
            naming = matches!(key, "owner" | "assignees" | "watchers");
            value_at = key.len();
        }
        out.push_str(text::slice_to(line, value_at));
        let value = text::slice_from(line, value_at);
        if naming {
            out.push_str(&replace_word(value, old, new))
        } else {
            out.push_str(value)
        }
    }
    for (code, piece) in pieces(text::slice_from(file, end)) {
        let mut at = 0;
        for (n, _) in at_handles(piece).filter(|(_, h)| !code && *h == old) {
            out.push_str(text::slice(piece, at, n + 1));
            out.push_str(new);
            at = n + 1 + old.len();
        }
        out.push_str(text::slice_from(piece, at));
    }
    out
}

pub(crate) fn replace_word(text: &str, old: &str, new: &str) -> String {
    let within = |c: Option<char>| c.is_some_and(|c| text::is_word(c) || c == '-');
    let mut out = String::new();
    let mut at = 0;
    for (n, _) in text.match_indices(old) {
        if n >= at
            && !within(text::slice_to(text, n).chars().next_back())
            && !within(text::slice_from(text, n + old.len()).chars().next())
        {
            out.push_str(text::slice(text, at, n));
            out.push_str(new);
            at = n + old.len();
        }
    }
    out.push_str(text::slice_from(text, at));
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn mentions_leave_out_code_addresses_and_paths() {
        let body = "@ana and (@bo-b), not x@y.org or a/@c or `@d` or ```\n@e\n```, @f. @ana- @G @h@i `open @j\n\n    \
                    @k indented is code\n\nand \\` @l \\` isn't";
        assert_eq!(
            mentions(body).iter().map(|h| h.to_string()).collect::<Vec<_>>(),
            ["ana", "bo-b", "f", "j", "l"]
        );
    }

    #[test]
    fn entries_are_replaced_in_place() {
        let text = "# who\nana:\n  name: Ana\n\n# then\nbo:\n  name: Bo\n";
        assert_eq!(
            replace_entry(text, "ana", Some("cy:\n"), &FIELDS[..3]),
            "# who\ncy:\n\n# then\nbo:\n  name: Bo\n"
        );
        assert_eq!(
            replace_entry(text, "bo", None, &FIELDS[..3]),
            "# who\nana:\n  name: Ana\n\n# then\n"
        );
        assert_eq!(replace_entry("a:", "z", Some("z:\n"), &FIELDS[..3]), "a:\nz:\n");
    }

    #[test]
    fn only_what_changed_of_someone_is_written_again() {
        let text = "# Us\n\"ben\":  # on the design\n   # Not Benjamin.\n   name: Ben  # or B\n   emails:  # both work\n   - ben@example.com\n     # At home.\n   - \"b@example.org\" # mornings\n\n   zebras: 1 # who knows\n   away:\n     - 2098-05-14 # a wedding\n   # The end.\n\ncy:\n  away: [2098-05-14]\n";
        let was = parse(text).0.get("ben").unwrap().clone();
        let edit = |change: fn(&mut Person)| {
            let mut now = was.clone();
            change(&mut now);
            let out = with_person(text, &now, Some(&was));
            assert!(
                parse(&out).0.get(&now.handle).unwrap().changed_from(&now).is_empty(),
                "{out}"
            );
            out
        };
        let with = |from: &str, to: &str| {
            assert_eq!(text.matches(from).count(), 1, "{from}");
            text.replace(from, to)
        };
        assert_eq!(edit(|_| {}), text);
        assert_eq!(edit(|p| p.handle = "bo".into()), with("\"ben\":", "bo:"));
        assert_eq!(edit(|p| p.name = "Bo".into()), with("name: Ben ", "name: Bo "));
        assert_eq!(
            edit(|p| p.emails[0] = "bo@example.com".into()),
            with("- ben@example.com", "- bo@example.com")
        );
        assert_eq!(
            edit(|p| p.emails.reverse()),
            with(
                "   - ben@example.com\n     # At home.\n   - \"b@example.org\" # mornings\n",
                "     # At home.\n   - \"b@example.org\" # mornings\n   - ben@example.com\n"
            )
        );
        assert_eq!(
            edit(|p| p.away.push(parse_away("2098-06-01").unwrap()[0])),
            with("# a wedding\n", "# a wedding\n     - 2098-06-01\n")
        );
        assert_eq!(
            edit(|p| p.away.clear()),
            with("   away:\n     - 2098-05-14 # a wedding\n", "")
        );
        assert_eq!(
            edit(|p| p.left = parse_left("2098-12-31").unwrap()),
            with("# a wedding\n", "# a wedding\n   left: 2098-12-31\n")
        );
        // What's said beside someone's day is of them.
        let cy = parse(text).0.get("cy").unwrap().clone();
        let mut now = cy.clone();
        now.away.push(parse_away("2098-07-01").unwrap()[0]);
        assert!(!with_person(text, &now, Some(&cy)).ends_with("wedding\n"));
    }

    #[test]
    fn what_isnt_known_stays_in_an_entry() {
        let new = Some("ana:\n  name: Di\n");
        for (old, kept) in [
            ("  name: Ana\n  teams: [ux]\n", "  teams: [ux]\n"),
            (
                "    teams: # mine\n    - ux\n    -   web\n\n    name: Ana\n    away:\n      from: 1\n",
                "  teams: # mine\n  - ux\n  -   web\n\n  away:\n    from: 1\n",
            ),
            ("  teams: [ux,\n    web]", "  teams: [ux,\n    web]\n"),
            ("  name: Ana\n", ""),
        ] {
            let text = format!("ana:\n{old}");
            assert_eq!(
                replace_entry(&text, "ana", new, &FIELDS[..3]),
                format!("ana:\n  name: Di\n{kept}"),
                "{old}"
            );
        }
        assert_eq!(
            replace_entry(
                "ana: {name: Ana, teams: [ux, 'a: b'], away: {to: ~}, v: 1.50, n: [007, \"0x1F\"]}\nbo:\n",
                "ana",
                new,
                &FIELDS[..3]
            ),
            "ana:\n  name: Di\n  away: {to: ~}\n  \"n\": [007, \"0x1F\"]\n  teams: [ux, 'a: b']\n  v: 1.50\nbo:\n"
        );
        assert_eq!(
            replace_entry("ana:\n  teams: [ux]\nbo:\n", "ana", None, &FIELDS[..3]),
            "bo:\n"
        );
    }

    #[test]
    fn a_rename_reaches_fields_and_mentions_only() {
        let file = "---\nid: T00001\ntitle: ana\nowner: ana\nassignees: [ana, joana]\nwatchers:\n- ana\nlabels: [ana]\n---\nana @ana @ana-b `@ana`\n";
        let want = "---\nid: T00001\ntitle: ana\nowner: di\nassignees: [di, joana]\nwatchers:\n- di\nlabels: [ana]\n---\nana @di @ana-b `@ana`\n";
        assert_eq!(rename_in_item(file, "ana", "di"), want);
    }

    #[test]
    fn a_form_reads_back() {
        let person = Person {
            handle: "007".into(),
            name: "Yes".into(),
            emails: vec!["a@b.c".into()],
            usernames: parse_usernames(&["git hub=1:30", "slack=no, #really"]).unwrap(),
            work: Work {
                days: parse_worked("mon, tue").unwrap(),
                hours_per_day: parse_hours("6.5h").unwrap(),
            },
            away: parse_away("2027-03-01..2027-03-12, 2027-05-14").unwrap(),
            left: parse_left("2027-01-29").unwrap(),
            mistaken: Vec::new(),
        };
        assert_eq!(parse_form(&form(&person)).unwrap().unwrap(), person);
        assert_eq!(parse_form("# x\n\n").unwrap(), None);
        assert_eq!(parse(&with_person("", &person, None)).0.get("007").unwrap(), &person);
    }
}
