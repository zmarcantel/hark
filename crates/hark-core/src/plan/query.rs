//! A small query language for finding items, shared by the command line (`--where`) and the terminal
//! UI (`/`).
//!
//! ```text
//! foo                   anything containing "foo": id, title, labels or body, any case
//! "two words"           that phrase
//! label:io              status:todo   kind:decision   id:T00004
//! in:T00001             the item and everything under it, at any depth
//! is:ready  is:blocked  is:open  is:overdue  is:at-risk  is:over  is:stale  is:waiting
//! title:foo  text:foo   "foo" in the title, or in the body
//! impact:>=m            at least that much; none, or any
//! owner:ana  assignee:ana  watcher:ana  mentions:ana  who:ana (any of those); me for yourself
//! team:ux.mobile        a team's work, with all below it; team:=ux.mobile its own only; me, none, or any
//! type:bug  type:none   a label from a group the config names, or none from it, or any
//! a b, a and b          both          a or b      either
//! not a, -a             not           ( ... )     grouping
//! ```
//!
//! `and` binds tighter than `or`, so `a or b c` means `a or (b and c)`.

use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    fmt,
    str::FromStr,
};

use jiff::civil::Date;
use rayon::prelude::*;
use strum::{EnumString, IntoStaticStr, VariantArray, VariantNames};
use thiserror::Error;

use crate::{
    config::LabelGroup,
    format::characters::folded,
    format::item::{Impact, ItemId, Kind, Role, Status},
    format::units::{Duration, parse_date},
    history::questions,
    people::{ANYBODY, ME, NOBODY, PEOPLE_FILE, Unknown},
    plan::schedule,
    plan::{Item, Plan, Row},
    teams::{TEAMS_FILE, is_within},
    text,
};

/// What a term like `label:io` looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, IntoStaticStr, EnumString, VariantArray, VariantNames)]
#[strum(serialize_all = "kebab-case")]
pub enum Field {
    Label,
    Status,
    Kind,
    Id,
    In,
    Is,
    Title,
    Text,
    Due,
    Impact,
    Estimate,
    Owner,
    Assignee,
    Watcher,
    Mentions,
    Who,
    Team,
}
words!(Field);

impl Field {
    pub fn help(self) -> &'static str {
        match self {
            Field::Label => "an item's labels",
            Field::Status => "todo, in-progress, done, dropped, or open",
            Field::Kind => "task, milestone, or decision",
            Field::Id => "one item",
            Field::In => "an item and everything under it",
            Field::Is => "ready, blocked, open, overdue, at-risk, over, stale, waiting",
            Field::Title => "words in the title",
            Field::Text => "words in the body",
            Field::Due => "a date, its own or inherited: <2027-02-01, >=2027-02-01, none, or any",
            Field::Impact => "how much it matters: L, >=M, none, or any",
            Field::Estimate => "its size: >3d, <=4h, none, or any",
            Field::Owner => "who answers for it; me for you, none, or any",
            Field::Assignee => "who is doing it; me for you, none, or any",
            Field::Watcher => "who is watching it; me for you, none, or any",
            Field::Mentions => "who its body mentions as @handle; me for you, none, or any",
            Field::Who => "anyone involved: owner, assignee, watcher, or mentioned; none or any",
            Field::Team => "a team's work, with all below it; =ux.mobile for its own only, me for yours, none, or any",
        }
    }
}

/// What `is:` asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, IntoStaticStr, EnumString, VariantArray, VariantNames)]
#[strum(serialize_all = "kebab-case")]
pub enum State {
    Ready,
    Blocked,
    Open,
    Overdue,
    AtRisk,
    Over,
    Stale,
    Waiting,
}
words!(State);

fn status_words() -> Vec<&'static str> {
    Status::WORDS.iter().copied().chain(["open"]).collect()
}

/// A query that doesn't parse, or names what the plan doesn't have.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{problem}")]
pub struct QueryError {
    pub problem: Problem,
    /// Where in the text the problem is, as a byte offset, or None if it isn't in the query.
    pub position: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Problem {
    #[error("unexpected '{0}'; is a quote missing?")]
    Stray(char),
    #[error("no field or group of labels '{0}'; fields are {known}", known = text::join(Field::ALL.iter().map(|f| f.word()), ", "))]
    NoField(String),
    #[error("a field is followed by a colon: {right}; to look for the words themselves, quote them: \"{typed}\"")]
    NoColon { typed: String, right: String },
    #[error("unexpected '{0}'")]
    Unexpected(&'static str),
    #[error("the query ends too soon")]
    TooShort,
    #[error("the query is nested too deep")]
    TooDeep,
    #[error("a '(' is never closed")]
    Unclosed,
    #[error("expected a term, not '{0}'")]
    NotATerm(&'static str),
    #[error("brackets group terms; to look for them, quote the text, like {0}:\"(eu)\"")]
    Brackets(&'static str),
    #[error("{field}: must be one of {}", .allowed.join(", "))]
    NotOneOf {
        field: &'static str,
        allowed: Vec<&'static str>,
    },
    #[error("{0}: needs a value")]
    NoValue(&'static str),
    #[error("{field}: {why}; or none, or any")]
    Value { field: &'static str, why: String },
    #[error("{what} {name}{}", .close.as_ref().map(|c| format!("; maybe you meant {c}?")).unwrap_or_default())]
    Unknown {
        what: String,
        name: String,
        close: Option<String>,
    },
    #[error("can't tell who 'me' is: {0}")]
    Me(Unknown),
}

type Result<T> = std::result::Result<T, QueryError>;

fn at<T>(problem: Problem, position: usize) -> Result<T> {
    Err(QueryError {
        problem,
        position: Some(position),
    })
}

// -- words ----------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Open,
    Close,
    And,
    Or,
    Not,
    Term(Option<Field>, String),
    /// A group of labels, by its name: what's asked of it.
    Group(String, String),
}

impl Token {
    fn word(&self) -> &'static str {
        match self {
            Token::Open => "(",
            Token::Close => ")",
            Token::And => "and",
            Token::Or => "or",
            Token::Not => "not",
            Token::Term(..) | Token::Group(..) => "term",
        }
    }
}

/// The text up to a closing quote, if there is one, and what comes after it.
fn quoted(rest: &str) -> Option<(&str, &str)> {
    rest.strip_prefix('"')?.split_once('"')
}

/// A word, and what comes after it.
fn word(rest: &str) -> (&str, &str) {
    let end = rest
        .find(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"'))
        .unwrap_or(rest.len());
    (text::slice_to(rest, end), text::slice_from(rest, end))
}

/// How `impact<M` is meant to be written, if it's a field with its colon left out: `impact:<M`. As words to look for
/// it would find nothing, which would be taken for the answer.
fn without_colon(found: &str) -> Option<String> {
    let (name, rest) = found.split_at_checked(found.find(['<', '>', '='])?)?;
    let field = Field::parse(&name.to_ascii_lowercase())?;
    let compares = matches!(field, Field::Due | Field::Impact | Field::Estimate);
    let value = if compares { rest } else { rest.strip_prefix('=')? };
    Some(format!("{}:{value}", field.word()))
}

fn tokenize(query: &str) -> Result<Vec<(usize, Token)>> {
    let mut out = Vec::new();
    let mut rest = query.trim_start();
    while let Some(first) = rest.chars().next() {
        let start = query.len() - rest.len();
        let after_first = text::slice_from(rest, first.len_utf8());
        let (token, after) = match first {
            '(' => (Token::Open, after_first),
            ')' => (Token::Close, after_first),
            '-' if after_first.starts_with(|c: char| !c.is_whitespace() && c != ')') => (Token::Not, after_first),
            '"' => match quoted(rest) {
                Some((text, after)) => (Token::Term(None, text.to_owned()), after),
                None => return at(Problem::Stray('"'), start),
            },
            _ => {
                let (found, after) = word(rest);
                match found
                    .split_once(':')
                    .filter(|(f, _)| !f.is_empty() && f.bytes().all(|b| b.is_ascii_alphabetic()))
                {
                    Some((name, value)) => {
                        let (value, after) = match quoted(after).filter(|_| value.is_empty()) {
                            Some((text, after)) => (text, after),
                            None => (value, after),
                        };
                        let name = name.to_ascii_lowercase();
                        // Any other name may be a group's, which only the plan knows.
                        match Field::parse(&name) {
                            Some(field) => (Token::Term(Some(field), value.to_owned()), after),
                            None => (Token::Group(name, value.to_owned()), after),
                        }
                    }
                    None => match found.to_lowercase().as_str() {
                        "and" => (Token::And, after),
                        "or" => (Token::Or, after),
                        "not" => (Token::Not, after),
                        _ if let Some(right) = without_colon(found) => {
                            let typed = found.to_owned();
                            return at(Problem::NoColon { typed, right }, start);
                        }
                        _ => (Token::Term(None, found.to_owned()), after),
                    },
                }
            }
        };
        out.push((start, token));
        rest = after.trim_start();
    }
    Ok(out)
}

// -- what a query asks ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sign {
    Less,
    AtMost,
    More,
    AtLeast,
    Equal,
}

/// Whether an item has a value, or how it compares with one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Wanted<T> {
    Nothing,
    Anything,
    Compared(Sign, T),
}

impl<T> Wanted<T> {
    fn parse(
        field: Field,
        value: &str,
        read: impl Fn(&str) -> std::result::Result<T, String>,
    ) -> std::result::Result<Self, Problem> {
        match value {
            "none" => return Ok(Wanted::Nothing),
            "any" => return Ok(Wanted::Anything),
            _ => {}
        }
        let signs = [
            ("<=", Sign::AtMost),
            (">=", Sign::AtLeast),
            ("<", Sign::Less),
            (">", Sign::More),
            ("=", Sign::Equal),
        ];
        let signed = signs
            .into_iter()
            .find_map(|(word, sign)| value.strip_prefix(word).map(|rest| (sign, rest)));
        let (sign, rest) = signed.unwrap_or((Sign::Equal, value));
        read(rest)
            .map(|v| Wanted::Compared(sign, v))
            .map_err(|why| Problem::Value {
                field: field.word(),
                why,
            })
    }

    /// The same of another measure.
    fn to<U>(&self, other: impl Fn(&T) -> U) -> Wanted<U> {
        match self {
            Wanted::Nothing => Wanted::Nothing,
            Wanted::Anything => Wanted::Anything,
            Wanted::Compared(sign, value) => Wanted::Compared(*sign, other(value)),
        }
    }
}

impl<T: PartialOrd> Wanted<T> {
    /// An item without a value is neither before nor after anything.
    fn accepts(&self, found: Option<&T>) -> bool {
        match (self, found) {
            (Wanted::Nothing, found) => found.is_none(),
            (_, None) => false,
            (Wanted::Anything, Some(_)) => true,
            (Wanted::Compared(sign, value), Some(found)) => match sign {
                Sign::Less => found < value,
                Sign::AtMost => found <= value,
                Sign::More => found > value,
                Sign::AtLeast => found >= value,
                Sign::Equal => found == value,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Condition {
    /// In the id, title, labels or body.
    Words(String),
    Label(String),
    Open,
    Status(Status),
    Kind(Kind),
    Id(String),
    In(String),
    Is(State),
    Title(String),
    Body(String),
    Due(Wanted<Date>),
    Impact(Wanted<Impact>),
    Estimate(Wanted<Duration>),
    /// In this role, or any.
    Person(Option<Role>, String),
    /// A team that has it, or with `exactly`, none below that one.
    Team {
        exactly: bool,
        name: String,
    },
    /// A label from the group of this name, none from it, or any.
    Group(String, Wanted<String>),
}

/// One condition, where it's written, and what was written.
#[derive(Debug, Clone, PartialEq)]
struct Term {
    position: usize,
    written: String,
    condition: Condition,
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Everything,
    Term(Term),
    Not(Box<Node>),
    And(Vec<Node>),
    Or(Vec<Node>),
}

fn read_term(position: usize, field: Option<Field>, written: String) -> Result<Term> {
    let value = folded(&written);
    let one_of = |field: Field, allowed: Vec<&'static str>| QueryError {
        problem: Problem::NotOneOf {
            field: field.word(),
            allowed,
        },
        position: Some(position),
    };
    let problem = |problem| QueryError {
        problem,
        position: Some(position),
    };
    if value.is_empty() && !matches!(field, Some(Field::Status | Field::Kind | Field::Is)) {
        return at(Problem::NoValue(field.map_or("a search", Field::word)), position);
    }
    let condition = match field {
        None => Condition::Words(value),
        Some(Field::Label) => Condition::Label(value),
        Some(Field::Status) if value == "open" => Condition::Open,
        Some(f @ Field::Status) => Condition::Status(Status::parse(&value).ok_or_else(|| one_of(f, status_words()))?),
        Some(f @ Field::Kind) => Condition::Kind(Kind::parse(&value).ok_or_else(|| one_of(f, Kind::WORDS.to_vec()))?),
        Some(f @ Field::Is) => {
            let allowed = || State::ALL.iter().map(|s| s.word()).collect();
            Condition::Is(State::parse(&value).ok_or_else(|| one_of(f, allowed()))?)
        }
        Some(Field::Id) => Condition::Id(value),
        Some(Field::In) => Condition::In(value),
        Some(Field::Title) => Condition::Title(value),
        Some(Field::Text) => Condition::Body(value),
        Some(f @ Field::Due) => {
            Condition::Due(Wanted::parse(f, &value, |v| parse_date(v).map_err(|e| e.to_string())).map_err(problem)?)
        }
        Some(f @ Field::Impact) => Condition::Impact(Wanted::parse(f, &value, Impact::typed).map_err(problem)?),
        Some(f @ Field::Estimate) => Condition::Estimate(
            Wanted::parse(f, &value, |v| Duration::from_str(v).map_err(|e| e.to_string())).map_err(problem)?,
        ),
        Some(Field::Owner) => Condition::Person(Some(Role::Owner), value),
        Some(Field::Assignee) => Condition::Person(Some(Role::Assignee), value),
        Some(Field::Watcher) => Condition::Person(Some(Role::Watcher), value),
        Some(Field::Mentions) => Condition::Person(Some(Role::Mentioned), value),
        Some(Field::Who) => Condition::Person(None, value),
        Some(Field::Team) => {
            let exact = value.strip_prefix('=');
            Condition::Team {
                exactly: exact.is_some(),
                name: exact.map(str::to_owned).unwrap_or(value),
            }
        }
    };
    Ok(Term {
        position,
        written,
        condition,
    })
}

struct Parser<'q> {
    text: &'q str,
    tokens: std::iter::Peekable<std::vec::IntoIter<(usize, Token)>>,
    depth: usize,
}

impl Parser<'_> {
    fn next_is(&mut self, wanted: &Token) -> bool {
        self.tokens.next_if(|(_, t)| t == wanted).is_some()
    }

    fn either(&mut self) -> Result<Node> {
        let mut all = vec![self.both()?];
        while self.next_is(&Token::Or) {
            all.push(self.both()?);
        }
        Ok(one_or(all, Node::Or))
    }

    fn both(&mut self) -> Result<Node> {
        let mut all = vec![self.one()?];
        while !matches!(self.tokens.peek(), None | Some((_, Token::Or | Token::Close))) {
            self.next_is(&Token::And);
            all.push(self.one()?);
        }
        Ok(one_or(all, Node::And))
    }

    fn one(&mut self) -> Result<Node> {
        const DEEPEST: usize = 200;
        let Some((position, token)) = self.tokens.next() else {
            return at(Problem::TooShort, self.text.len());
        };
        self.depth += 1;
        if self.depth > DEEPEST {
            return at(Problem::TooDeep, position);
        }
        let node = match token {
            Token::Not => Node::Not(Box::new(self.one()?)),
            Token::Open => {
                let inner = self.either()?;
                if !self.next_is(&Token::Close) {
                    return at(Problem::Unclosed, position);
                }
                inner
            }
            Token::Term(Some(field), value)
                if value.is_empty()
                    && self
                        .text
                        .get(position + field.word().len() + 1..)
                        .is_some_and(|r| r.starts_with('(')) =>
            {
                return at(Problem::Brackets(field.word()), position + field.word().len() + 1);
            }
            Token::Term(field, value) => Node::Term(read_term(position, field, value)?),
            Token::Group(name, written) => {
                let wanted = match folded(&written).as_str() {
                    "" => return at(Problem::NoValue("a group"), position),
                    "none" => Wanted::Nothing,
                    "any" => Wanted::Anything,
                    label => Wanted::Compared(Sign::Equal, label.to_owned()),
                };
                Node::Term(Term {
                    position,
                    written,
                    condition: Condition::Group(name, wanted),
                })
            }
            other => return at(Problem::NotATerm(other.word()), position),
        };
        self.depth -= 1;
        Ok(node)
    }
}

fn one_or(mut nodes: Vec<Node>, several: fn(Vec<Node>) -> Node) -> Node {
    match nodes.pop() {
        Some(only) if nodes.is_empty() => only,
        Some(last) => {
            nodes.push(last);
            several(nodes)
        }
        None => Node::Everything,
    }
}

// -- asking a plan --------------------------------------------------------------------------------

/// A query, read.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    tree: Node,
}

impl FromStr for Query {
    type Err = QueryError;

    fn from_str(text: &str) -> Result<Query> {
        let mut parser = Parser {
            text,
            tokens: tokenize(text)?.into_iter().peekable(),
            depth: 0,
        };
        if parser.tokens.peek().is_none() {
            return Ok(Query { tree: Node::Everything });
        }
        let tree = parser.either()?;
        match parser.tokens.next() {
            Some((position, extra)) => at(Problem::Unexpected(extra.word()), position),
            None => Ok(Query { tree }),
        }
    }
}

/// Refuse a name nothing has: it's likelier a slip than a question with no answers.
fn check_known<'k>(
    what: impl fmt::Display,
    name: &str,
    known: impl Iterator<Item = &'k str>,
    position: Option<usize>,
) -> Result<()> {
    let lower = folded(name);
    let known: HashSet<String> = known.map(folded).collect();
    if known.contains(&lower) {
        return Ok(());
    }
    let mut known: Vec<&str> = known.iter().map(String::as_str).collect();
    known.sort_unstable();
    let close = text::closest(&lower, &known).map(str::to_owned);
    Err(QueryError {
        problem: Problem::Unknown {
            what: what.to_string(),
            name: name.to_owned(),
            close,
        },
        position,
    })
}

/// The group of labels that `team:` means, in a plan that had one of that name and still has no teams.
fn team_group(plan: &Plan) -> Option<LabelGroup> {
    if plan.teams.is_some() {
        return None;
    }
    let groups = plan.config.label_groups();
    groups.into_iter().find(|g| g.name == Field::Team.word())
}

pub fn check_label(plan: &Plan, label: &str, position: Option<usize>) -> Result<()> {
    // One that the settings name is no slip, though nothing has it now.
    let groups = plan.config.label_groups();
    let named = groups.iter().flat_map(|g| &g.labels);
    let used = plan.items().flat_map(|i| &i.labels);
    check_known(
        "no item has the label",
        label,
        used.chain(named).map(String::as_str),
        position,
    )
}

impl Query {
    pub fn is_everything(&self) -> bool {
        self.tree == Node::Everything
    }

    /// Whether it asks what's ready, which is told only once what branches have begun is read.
    pub fn asks_whats_ready(&self) -> bool {
        let asks = |t: &&Term| t.condition == Condition::Is(State::Ready);
        self.terms().iter().any(asks)
    }

    fn terms(&self) -> Vec<&Term> {
        let (mut out, mut stack) = (Vec::new(), vec![&self.tree]);
        while let Some(node) = stack.pop() {
            match node {
                Node::Everything => {}
                Node::Term(term) => out.push(term),
                Node::Not(inner) => stack.push(inner),
                Node::And(nodes) | Node::Or(nodes) => stack.extend(nodes.iter().rev()),
            }
        }
        out
    }

    /// Refuse labels, people, teams, and items the plan doesn't have. Apart from matching, since a search already on
    /// show must outlive the last item with its label.
    pub fn check(&self, plan: &Plan) -> Result<()> {
        for term in self.terms() {
            let position = Some(term.position);
            match &term.condition {
                Condition::Label(_) => check_label(plan, &term.written, position)?,
                Condition::Group(name, wanted) => {
                    let groups = plan.config.label_groups();
                    let Some(group) = groups.iter().find(|g| g.name == *name) else {
                        return Err(QueryError {
                            problem: Problem::NoField(name.clone()),
                            position,
                        });
                    };
                    if let Wanted::Compared(_, label) = wanted {
                        let what = format!("{name} has no label");
                        check_known(what, label, group.labels.iter().map(String::as_str), position)?;
                    }
                }
                Condition::Team { name, .. } => {
                    if let Some(group) = team_group(plan) {
                        if name != NOBODY && name != ANYBODY {
                            check_known(
                                "team has no label",
                                name,
                                group.labels.iter().map(String::as_str),
                                position,
                            )?;
                        }
                    } else if name == ME {
                        plan.me().map_err(|why| QueryError {
                            problem: Problem::Me(why),
                            position,
                        })?;
                    } else if name != NOBODY
                        && name != ANYBODY
                        && plan.teams.as_ref().and_then(|t| t.named(name)).is_none()
                    {
                        let known = plan.teams.iter().flat_map(|t| t.iter()).map(|t| t.name.as_str());
                        check_known(format!("no team in {TEAMS_FILE} is called"), name, known, position)?;
                    }
                }
                Condition::Id(id) | Condition::In(id) if plan.get(&meant(plan, id)).is_none() => {
                    let what = "no item has the id".to_owned();
                    return Err(QueryError {
                        problem: Problem::Unknown {
                            what,
                            name: term.written.clone(),
                            close: None,
                        },
                        position,
                    });
                }
                Condition::Person(_, who) if who == NOBODY || who == ANYBODY => {}
                Condition::Person(_, who) if who == ME => {
                    plan.me().map_err(|why| QueryError {
                        problem: Problem::Me(why),
                        position,
                    })?;
                }
                Condition::Person(role, _) => {
                    let people = plan.people.iter().flat_map(|p| p.iter()).map(|p| p.handle.as_str());
                    let mentioned = plan.items().filter(|_| matches!(role, None | Some(Role::Mentioned)));
                    // Work can be a team's to do too.
                    let teams = plan.teams.iter().flat_map(|t| t.iter()).map(|t| t.name.as_str());
                    let teams = teams.filter(|_| matches!(role, None | Some(Role::Assignee)));
                    let known = people
                        .chain(teams)
                        .chain(mentioned.flat_map(|i| i.mentions.iter().map(|h| h.as_str())));
                    check_known(
                        format!("no one in {PEOPLE_FILE} is called"),
                        &term.written,
                        known,
                        position,
                    )?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Archived items whose titles have the words searched for. Archived files are never read, since
    /// there can be any number, so this goes by the title in each file's name; nothing, if the search
    /// asks for more than words in a title or an id.
    pub fn in_archive<'p>(&self, plan: &'p Plan) -> Vec<&'p ItemId> {
        let mut words = Vec::new();
        let mut stack = vec![&self.tree];
        while let Some(node) = stack.pop() {
            match node {
                Node::And(nodes) => stack.extend(nodes),
                Node::Term(Term {
                    condition: Condition::Words(w) | Condition::Title(w) | Condition::Id(w),
                    ..
                }) => words.push(text::slug(w)),
                _ => return Vec::new(),
            }
        }
        if words.is_empty() || words.iter().any(String::is_empty) {
            return Vec::new();
        }
        let named = |place: &str| {
            let name = place
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .trim_end_matches(".md")
                .to_lowercase();
            words.iter().all(|w| name.contains(w.as_str()))
        };
        plan.archived()
            .iter()
            .filter(|(_, place)| named(place))
            .map(|(id, _)| id)
            .collect()
    }

    /// The items it finds. Whatever is costly, like the schedule, is worked out once.
    pub fn matcher<'q>(&'q self, plan: &'q Plan) -> Matcher<'q> {
        let mut bodies: HashMap<(&str, bool), HashSet<Row>> = HashMap::new();
        for term in self.terms() {
            match &term.condition {
                Condition::Words(w) => drop(bodies.insert((w, true), HashSet::new())),
                Condition::Body(w) => drop(bodies.insert((w, false), HashSet::new())),
                _ => {}
            }
        }
        if !bodies.is_empty() {
            let needles: Vec<(&str, bool)> = bodies.keys().copied().collect();
            let items: Vec<&Item> = plan.items().collect();
            let lower = plan.bodies();
            let found = items.par_iter().flat_map_iter(|item| {
                let body = lower.lower(item);
                let below = below_heading(&body);
                let held = |(text, titled): &(&str, bool)| {
                    if *titled {
                        body.contains(text)
                    } else {
                        below.contains(text)
                    }
                };
                needles
                    .iter()
                    .copied()
                    .filter(held)
                    .map(|n| (n, item.row))
                    .collect::<Vec<_>>()
            });
            for (needle, row) in found.collect::<Vec<_>>() {
                bodies.entry(needle).or_default().insert(row);
            }
        }
        Matcher {
            query: self,
            plan,
            groups: plan.config.label_groups(),
            team_group: team_group(plan),
            mine: match plan.me() {
                Ok(me) if plan.teams.is_some() => plan.teams_with(&me).iter().map(|t| t.name.as_str()).collect(),
                _ => Vec::new(),
            },
            bodies,
            at_risk: OnceCell::new(),
            stale: OnceCell::new(),
        }
    }
}

/// A body without the heading it starts with, which is the item's title again.
fn below_heading(body: &str) -> &str {
    let body = body.trim_start();
    if body.starts_with("# ") {
        body.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        body
    }
}

/// The id that was typed, in full.
fn meant(plan: &Plan, typed: &str) -> ItemId {
    plan.canonical(typed)
        .unwrap_or_else(|| ItemId::from(typed.to_uppercase().as_str()))
}

pub struct Matcher<'q> {
    query: &'q Query,
    plan: &'q Plan,
    groups: Vec<LabelGroup>,
    /// See `team_group`.
    team_group: Option<LabelGroup>,
    /// The teams that whoever asks is in.
    mine: Vec<&'q str>,
    /// The items whose bodies hold each text that's asked for, with the title that heads them or without.
    bodies: HashMap<(&'q str, bool), HashSet<Row>>,
    at_risk: OnceCell<HashSet<Row>>,
    stale: OnceCell<HashSet<ItemId>>,
}

impl Matcher<'_> {
    pub fn matches(&self, item: &Item) -> bool {
        self.node(&self.query.tree, item)
    }

    fn is_of_team(&self, item: &Item, exactly: bool, name: &str) -> bool {
        if let Some(group) = &self.team_group {
            let mut had = item.labels.iter().filter(|l| group.labels.contains(l));
            return match name {
                NOBODY => had.next().is_none(),
                ANYBODY => had.next().is_some(),
                _ => had.any(|l| folded(l) == name),
            };
        }
        let mut has = self.plan.teams_of(item).teams;
        has.extend(self.plan.assigned_teams(item));
        let is_in = |team: &str| {
            let mut has = has.iter();
            has.any(|t| t.name == team || !exactly && is_within(&t.name, team))
        };
        match name {
            NOBODY => has.is_empty(),
            ANYBODY => !has.is_empty(),
            ME => self.mine.iter().any(|team| is_in(team)),
            _ => {
                let team = self.plan.teams.as_ref().and_then(|t| t.named(name));
                team.is_some_and(|t| is_in(&t.name))
            }
        }
    }

    fn node(&self, node: &Node, item: &Item) -> bool {
        match node {
            Node::Everything => true,
            Node::Term(term) => self.term(&term.condition, item),
            Node::Not(inner) => !self.node(inner, item),
            Node::And(nodes) => nodes.iter().all(|n| self.node(n, item)),
            Node::Or(nodes) => nodes.iter().any(|n| self.node(n, item)),
        }
    }

    fn in_body(&self, item: &Item, text: &str, titled: bool) -> bool {
        self.bodies
            .get(&(text, titled))
            .is_some_and(|rows| rows.contains(&item.row))
    }

    fn term(&self, condition: &Condition, item: &Item) -> bool {
        let plan = self.plan;
        match condition {
            Condition::Words(w) => {
                let said = folded(&format!("{} {} {}", item.id, item.title, item.labels.join(" ")));
                said.contains(w) || self.in_body(item, w, true)
            }
            Condition::Label(label) => item.labels.iter().any(|l| folded(l) == *label),
            Condition::Group(name, wanted) => self.groups.iter().find(|g| g.name == *name).is_some_and(|group| {
                let had = group.chosen(&item.labels).map(|l| folded(l));
                match wanted {
                    Wanted::Compared(_, label) => had.as_deref() == Some(label.as_str()),
                    other => other.accepts(had.as_ref()),
                }
            }),
            Condition::Open => item.is_open(),
            Condition::Status(status) => item.status == *status,
            Condition::Kind(kind) => item.kind == *kind,
            Condition::Id(id) => item.id == meant(self.plan, id),
            Condition::In(id) => {
                let id = meant(self.plan, id);
                item.id == id || plan.ancestors(item).iter().any(|a| a.id == id)
            }
            Condition::Title(w) => folded(&item.title).contains(w),
            Condition::Body(w) => self.in_body(item, w, false),
            Condition::Due(wanted) => wanted.accepts(plan.effective_due(item).map(|(d, _)| d).as_ref()),
            Condition::Impact(wanted) => wanted.accepts(item.impact.as_ref()),
            // What a roll-up counts as unestimated: work nobody has sized.
            Condition::Estimate(Wanted::Nothing) => {
                item.estimate.is_none() && !item.is_decision() && !plan.children(item).any(|c| c.is_live())
            }
            Condition::Estimate(wanted) => wanted
                .to(|d| plan.week.hours(*d))
                .accepts(item.estimate.as_ref().map(|e| e.total(&plan.week)).as_ref()),
            Condition::Person(role, who) if who == NOBODY || who == ANYBODY => {
                let has = match role {
                    None => item.named().next().is_some() || !item.mentions.is_empty(),
                    // Open work of someone who has left is nobody's.
                    Some(Role::Owner) if item.is_open() => plan.answering(item).is_some(),
                    Some(Role::Assignee) if item.is_open() => !plan.doing(item).is_empty(),
                    Some(Role::Owner) => item.owner.is_some(),
                    Some(Role::Assignee) => !item.assignees.is_empty(),
                    Some(Role::Watcher) => !item.watchers.is_empty(),
                    Some(Role::Mentioned) => !item.mentions.is_empty(),
                };
                has == (who == ANYBODY)
            }
            Condition::Person(role, who) => {
                let who = if who == ME {
                    plan.me().ok().map(|me| me.to_string())
                } else {
                    Some(who.clone())
                };
                who.is_some_and(|who| role.map_or_else(|| plan.involves(item, &who), |r| item.has_role(&who, r)))
            }
            Condition::Team { exactly, name } => self.is_of_team(item, *exactly, name),
            Condition::Is(state) => match state {
                State::Ready => plan.is_ready(item),
                State::Blocked => item.status == Status::Todo && plan.is_blocked(item),
                State::Waiting => plan.is_waiting(item),
                State::Open => item.is_open(),
                State::Overdue => plan.is_overdue(item),
                State::AtRisk => self.at_risk.get_or_init(|| schedule::at_risk(plan)).contains(&item.row),
                State::Over => item.is_open() && item.estimate.as_ref().is_some_and(|e| e.over(&plan.week)),
                State::Stale => self
                    .stale
                    .get_or_init(|| questions::stale(plan).into_iter().collect())
                    .contains(&item.id),
            },
        }
    }
}

// -- completion -----------------------------------------------------------------------------------

/// Ways to finish the last word of `text`, each with a hint: a field name, or a value for the field it names.
pub fn completions(plan: &Plan, text: &str) -> Vec<(String, String)> {
    let start = text.rfind(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"'));
    if start.is_some_and(|n| text::slice_from(text, n).starts_with([')', '"'])) {
        return Vec::new();
    }
    let last = start.map_or(text, |n| {
        text::slice_from(text, n).trim_start_matches(|c: char| c == '(' || c.is_whitespace())
    });
    let word = last.trim_start_matches('-'); // a leading - negates; it isn't part of the word
    if word.is_empty() {
        return Vec::new();
    }
    let Some((name, partial)) = word.split_once(':') else {
        let lower = folded(word);
        return Field::ALL
            .iter()
            .filter(|f| f.word().starts_with(&lower))
            .map(|f| (format!("{}:", f.word()), f.help().to_owned()))
            .collect();
    };
    let partial = folded(partial);
    let more = |v: &str| folded(v).starts_with(&partial) && folded(v) != partial;
    let sorted = |values: HashSet<String>| {
        let mut out: Vec<String> = values.into_iter().collect();
        out.sort();
        out
    };
    let owned = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
    let values: Vec<String> = match Field::parse(&name.to_lowercase()) {
        Some(Field::Label) => sorted(plan.items().flat_map(|i| i.labels.iter().cloned()).collect()),
        Some(Field::Status) => owned(&status_words()),
        Some(Field::Kind) => owned(Kind::WORDS),
        Some(Field::Is) => State::ALL.iter().map(|s| s.word().to_owned()).collect(),
        Some(Field::Due | Field::Estimate) => owned(&["none", "any"]),
        Some(Field::Impact) => [Impact::WORDS, &["none", "any"]]
            .concat()
            .into_iter()
            .map(str::to_owned)
            .collect(),
        Some(Field::Id) => sorted(plan.items().map(|i| i.id.to_string()).collect()),
        Some(Field::In) => sorted(
            plan.items()
                .filter(|i| i.has_children())
                .map(|i| i.id.to_string())
                .collect(),
        ),
        Some(Field::Owner | Field::Assignee | Field::Watcher | Field::Mentions | Field::Who) => {
            let words = [ME, NOBODY, ANYBODY].into_iter().filter(|w| more(w));
            let people = plan.people.iter().flat_map(|p| p.like(&partial));
            let people = people.filter(|f| f.person.handle != partial);
            return words
                .map(|w| (format!("{name}:{w}"), String::new()))
                .chain(people.map(|f| (format!("{name}:{}", f.person.handle), f.hint())))
                .collect();
        }
        Some(Field::Team) => match team_group(plan) {
            Some(group) => group.labels,
            None => {
                let names = plan.teams.iter().flat_map(|t| t.in_order()).map(|t| t.name.clone());
                names.chain(owned(&[ME, NOBODY, ANYBODY])).collect()
            }
        },
        Some(Field::Title | Field::Text) | None => Vec::new(),
    };
    let values = values.into_iter().filter(|v| more(v));
    values.map(|v| (format!("{name}:{v}"), String::new())).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;

    fn problem(query: &str) -> (String, Option<usize>) {
        let e = query.parse::<Query>().unwrap_err();
        (e.to_string(), e.position)
    }

    #[test]
    fn and_binds_tighter_than_or() {
        let Node::Or(nodes) = "a or b c".parse::<Query>().unwrap().tree else {
            panic!("not an or")
        };
        assert!(matches!(nodes.as_slice(), [Node::Term(_), Node::And(both)] if both.len() == 2));
        assert!("  ".parse::<Query>().unwrap().is_everything());
    }

    #[test]
    fn problems_say_where() {
        assert_eq!(problem("a (b"), ("a '(' is never closed".into(), Some(2)));
        assert_eq!(problem("a )"), ("unexpected ')'".into(), Some(2)));
        assert_eq!(problem("a or"), ("the query ends too soon".into(), Some(4)));
        assert_eq!(problem("\"a"), ("unexpected '\"'; is a quote missing?".into(), Some(0)));
        // Any other name may be a group's: only the plan can say it isn't.
        assert!("x lable:a".parse::<Query>().is_ok());
        assert_eq!(problem("label:").0, "label: needs a value");
        assert_eq!(problem("a title:(eu)").1, Some(8));
        for (typed, right) in [
            ("impact<M", "impact:<M"),
            ("Estimate<=1d", "estimate:<=1d"),
            ("due=2027-01-01", "due:=2027-01-01"),
            ("label=io", "label:io"),
        ] {
            let (said, position) = problem(&format!("is:open {typed}"));
            assert!(said.contains(right) && position == Some(8), "{typed}: {said}");
        }
        for words in ["\"impact<M\"", "x<y", "=>", "label<io", "impact"] {
            assert!(words.parse::<Query>().is_ok(), "{words}");
        }
        assert!(problem("is:redy").0.starts_with("is: must be one of ready,"));
        assert!(problem("due:<soon").0.ends_with("; or none, or any"));
        assert!(problem(&"(".repeat(100_000)).0.contains("too deep"));
        assert!(problem(&"not ".repeat(100_000)).0.contains("too deep"));
    }

    #[test]
    fn a_hyphen_negates_only_before_a_term() {
        let tree = |q: &str| q.parse::<Query>().unwrap().tree;
        assert!(matches!(tree("-a"), Node::Not(_)));
        assert!(matches!(tree("-(a b)"), Node::Not(_)));
        assert!(matches!(tree("a - b"), Node::And(all) if all.len() == 3));
    }
}
