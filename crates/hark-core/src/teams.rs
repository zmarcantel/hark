//! Teams: who is in each, and which has what.
//!
//! Teams are defined once, in `.plan/teams.yml`, each by its whole name:
//!
//! ```yaml
//! ux:
//!   leads:
//!     - dana
//! ux.mobile:
//!   members:
//!     - lee
//! ads:
//!   was:
//!     - growth
//! ```
//!
//! The dots make the tree: `ux.mobile` is in `ux`. Items name teams in `teams`, by the name they had then: `was`
//! says what a team used to be called, so that renaming one changes no item.

use std::{collections::BTreeMap, ops::Range};

use crate::{
    NAME,
    change::edit::{comment_of, comments_in, field_of, is_comment},
    format::item::Handle,
    format::yaml::{self, Value},
    people::{ANYBODY, ME, NOBODY, is_handle, replace_word},
    plan::report::{self, Severity},
    storage::Storage,
    text,
};

pub const TEAMS_FILE: &str = "teams.yml";
pub(crate) const FIELDS: [&str; 3] = [LEADS, MEMBERS, WAS];
const LEADS: &str = "leads";
const MEMBERS: &str = "members";
const WAS: &str = "was";
/// Words that mean something else wherever a team can be typed.
const TAKEN: [&str; 3] = [ME, NOBODY, ANYBODY];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Team {
    /// All of it: `ux.mobile`.
    pub name: String,
    /// Who answers for its work.
    pub leads: Vec<Handle>,
    /// Who does its work.
    pub members: Vec<Handle>,
    /// What it used to be called.
    pub was: Vec<String>,
}

impl Team {
    /// The team it's in: `ux` for `ux.mobile`.
    pub fn parent(&self) -> Option<&str> {
        parent_of(&self.name)
    }

    /// How far down it is: 0 for one that's in no other.
    pub fn depth(&self) -> usize {
        self.name.matches('.').count()
    }

    /// Whether someone is in it, as a member or a lead.
    pub fn has(&self, who: &str) -> bool {
        self.leads.iter().chain(&self.members).any(|h| h == who)
    }
}

fn parent_of(name: &str) -> Option<&str> {
    name.rsplit_once('.').map(|(above, _)| above)
}

/// Whether a team is another, or anywhere below it, by their names.
pub fn is_within(name: &str, above: &str) -> bool {
    name.strip_prefix(above)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// `name`, which is `old` or below it, with `new` in its place.
pub(crate) fn moved(name: &str, old: &str, new: &str) -> String {
    format!("{new}{}", name.strip_prefix(old).unwrap_or_default())
}

/// What's wrong with a team's name, if anything.
pub(crate) fn name_problem(name: &str) -> Option<String> {
    if TAKEN.contains(&name) {
        return Some(format!("'{name}' can't be a team: it means something else in a search"));
    }
    (!name.split('.').all(is_handle)).then(|| {
        format!(
            "'{name}' isn't a team's name: words of lowercase letters, digits, -, and _, with dots between, like ux.mobile"
        )
    })
}

/// The teams in a plan, in the order its file has them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Teams {
    all: Vec<Team>,
    /// Whether the file could be read, so that a team that isn't here isn't there.
    is_whole: bool,
}

impl Teams {
    /// The one of this very name.
    pub fn get(&self, name: &str) -> Option<&Team> {
        self.all.iter().find(|t| t.name == name)
    }

    /// The one that a name means now: its own, or one that it or a team below it had once.
    pub fn named(&self, name: &str) -> Option<&Team> {
        let mut name = name.to_owned();
        // Each turn is a rename or a merge, and each of those left a name here: any more go round. There can be many
        // more of them than teams, since a merge leaves one team fewer.
        let renames: usize = self.all.iter().map(|t| t.was.len()).sum();
        for _ in 0..=renames {
            if let Some(team) = self.get(&name) {
                return Some(team);
            }
            let above = std::iter::successors(Some(name.as_str()), |n| parent_of(n));
            let (old, now) = above
                .filter_map(|old| Some((old, self.all.iter().find(|t| t.was.iter().any(|w| w == old))?)))
                .next()?;
            name = moved(&name, old, &now.name);
        }
        None
    }

    pub fn iter(&self) -> impl Iterator<Item = &Team> {
        self.all.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub(crate) fn is_whole(&self) -> bool {
        self.is_whole
    }

    /// As a tree: each before those below it, and those side by side by name.
    pub fn in_order(&self) -> Vec<&Team> {
        let mut out: Vec<&Team> = self.all.iter().collect();
        out.sort_by(|a, b| a.name.split('.').cmp(b.name.split('.')));
        out
    }

    /// The teams that someone is a member of.
    pub fn of<'t>(&'t self, who: &'t str) -> impl Iterator<Item = &'t Team> {
        self.all.iter().filter(move |t| t.members.iter().any(|m| m == who))
    }

    /// Who each team names that isn't known, and what's wrong between teams.
    pub(crate) fn problems(&self, is_known: impl Fn(&str) -> bool) -> Vec<String> {
        let mut out = Vec::new();
        let mut had: BTreeMap<&str, &str> = BTreeMap::new();
        for team in &self.all {
            let name = &team.name;
            if let Some(above) = team.parent().filter(|p| self.get(p).is_none()) {
                out.push(format!("{name}: there's no team {above} for it to be in; add that too"));
            }
            for (role, all) in [(LEADS, &team.leads), (MEMBERS, &team.members)] {
                for who in all.iter().filter(|w| !is_known(w)) {
                    out.push(format!("{name}: {role} has {who}, who isn't in people.yml"));
                }
            }
            for old in &team.was {
                if self.get(old).is_some() {
                    out.push(format!("{name}: was {old}, which is a team now"));
                } else if let Some(other) = had.insert(old, name).filter(|o| o != name) {
                    out.push(format!("{name}: was {old}, and so was {other}"));
                }
            }
        }
        out
    }
}

/// The teams in a plan, and problems with the file. None when it has no such file.
pub(crate) fn load(storage: &dyn Storage) -> (Option<Teams>, Vec<(Severity, String)>) {
    match storage.text(TEAMS_FILE) {
        None => (None, Vec::new()),
        Some(Ok(text)) => {
            let (teams, problems) = parse(&text);
            (Some(teams), problems)
        }
        Some(Err(why)) => (
            Some(Teams::default()),
            vec![(Severity::Slip, format!("can't read it: {why}"))],
        ),
    }
}

/// The teams in a file's text, and what's wrong with it on its own. None of that stops the plan being read.
pub fn parse(text: &str) -> (Teams, Vec<(Severity, String)>) {
    let broken = |why: String| (Teams::default(), vec![(Severity::Slip, why)]);
    let data = match yaml::load(text).map(|data| data.to_map()) {
        Ok(Some(map)) => map,
        Ok(None) => return broken("must be a mapping of teams' names to who is in them".to_owned()),
        Err(e) => return broken(format!("not valid YAML: {e}")),
    };
    let mut teams = Teams {
        all: Vec::new(),
        is_whole: true,
    };
    let mut problems = Vec::new();
    for (name, info) in data.iter() {
        let name = name.to_string();
        if let Some(why) = name_problem(&name) {
            problems.push((Severity::Slip, why));
            continue;
        }
        let Some(info) = info.to_map() else {
            let why = format!("{name}: must be a mapping, with leads, members, and was");
            problems.push((Severity::Slip, why));
            continue;
        };
        for key in info.unknown_keys(&FIELDS) {
            let (severity, why) = report::unknown("field", &key, &FIELDS);
            problems.push((severity, format!("{name}: {why}")));
        }
        let mut list = |key: &str| -> Vec<String> {
            let said = info.get(key).filter(|v| **v != Value::Null).map(Value::as_strings);
            match said {
                None => Vec::new(),
                Some(Some(all)) => unique(all.into_iter().map(str::to_owned)),
                Some(None) => {
                    let why = format!("{name}: '{key}' must be a list, with a line for each, like '- ana'");
                    problems.push((Severity::Slip, why));
                    Vec::new()
                }
            }
        };
        let (leads, members, was) = (list(LEADS), list(MEMBERS), list(WAS));
        let wrong = was.iter().filter_map(|old| name_problem(old));
        problems.extend(wrong.map(|why| (Severity::Slip, format!("{name}: was: {why}"))));
        let handles = |all: Vec<String>| all.into_iter().map(Handle::new).collect();
        teams.all.push(Team {
            leads: handles(leads),
            members: handles(members),
            was,
            name,
        });
    }
    (teams, problems)
}

fn unique<T: PartialEq>(all: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut out = Vec::new();
    for one in all {
        if !out.contains(&one) {
            out.push(one);
        }
    }
    out
}

// -- editing teams.yml ----------------------------------------------------------------------------
//
// It's edited as lines, only those that a change is about, so that the rest keeps its order, spacing and
// comments. What comes of it is read again, and has to say what was meant.

/// The file's text, as lines, being changed.
pub(crate) struct Lines(Vec<String>);

impl Lines {
    pub(crate) fn of(text: &str) -> Lines {
        Lines(text.lines().map(str::to_owned).collect())
    }

    pub(crate) fn text(&self) -> String {
        self.0.iter().map(|l| format!("{l}\n")).collect()
    }

    fn at(&self, n: usize) -> &str {
        self.0.get(n).map(String::as_str).unwrap_or_default()
    }

    /// The lines of a team's entry, without the blank ones and the comments that come before the next.
    fn entry(&self, name: &str) -> Option<Range<usize>> {
        let start = self.0.iter().position(|l| key_of(l) == Some(name))?;
        Some(start..self.end_of(start, 0))
    }

    /// Where what starts on a line ends: at the next line that's no further in, but for what only separates them.
    fn end_of(&self, start: usize, indent: usize) -> usize {
        let mut end = start + 1;
        for (n, line) in self.0.iter().enumerate().skip(start + 1) {
            if line.trim().is_empty() || is_comment(line) && indent_of(line) <= indent {
                continue;
            }
            // A list may be no further in than the field it's of.
            if indent_of(line) <= indent && !(indent > 0 && line.trim_start().starts_with(['-', ']', '}'])) {
                break;
            }
            end = n + 1;
        }
        end
    }

    /// A team with nobody in it: after the last that's in the same one, or is that one, or at the end.
    pub(crate) fn add(&mut self, name: &str) {
        let above = parent_of(name);
        let beside = |line: &String| key_of(line).is_some_and(|k| above.is_some_and(|a| is_within(k, a)));
        let last = self.0.iter().rposition(beside);
        let at = last.map_or(self.0.len(), |start| self.end_of(start, 0));
        self.0.insert(at, format!("{}:", yaml::render_str(name, false)));
    }

    pub(crate) fn remove(&mut self, name: &str) {
        if let Some(entry) = self.entry(name) {
            self.0.drain(entry);
        }
    }

    /// The same entry, under another name.
    pub(crate) fn rename(&mut self, old: &str, new: &str) {
        let line = self.entry(old).and_then(|e| self.0.get_mut(e.start));
        if let Some(line) = line {
            let colon = line.find(':').unwrap_or(line.len()); // a name has none in it
            *line = format!("{}{}", yaml::render_str(new, false), text::slice_from(line, colon));
        }
    }

    /// Have a team say this, where `was` is what it says now.
    pub(crate) fn set(&mut self, was: &Team, now: &Team) {
        let lists = |team: &Team| {
            let words = |all: &[Handle]| all.iter().map(|h| h.to_string()).collect::<Vec<_>>();
            [words(&team.leads), words(&team.members), team.was.clone()]
        };
        for ((field, had), has) in FIELDS.iter().zip(lists(was)).zip(lists(now)) {
            if had != has {
                self.set_list(&now.name, field, &has);
            }
        }
    }

    fn set_list(&mut self, team: &str, field: &str, has: &[String]) {
        self.open_up(team);
        let Some(entry) = self.entry(team) else { return };
        let margin = entry
            .clone()
            .skip(1)
            .map(|n| self.at(n))
            .find(|l| !l.trim().is_empty() && !is_comment(l))
            .map_or(2, indent_of);
        let field_at = |lines: &Lines, field: &str| {
            let is = |n: &usize| indent_of(lines.at(*n)) == margin && key_of(lines.at(*n).trim_start()) == Some(field);
            entry.clone().skip(1).find(is)
        };
        let pad = " ".repeat(margin);
        let Some(start) = field_at(self, field) else {
            if has.is_empty() {
                return;
            }
            // Before the first of those that come after it.
            let later = FIELDS.iter().skip_while(|f| **f != field).skip(1);
            let at = later.filter_map(|f| field_at(self, f)).min().unwrap_or(entry.end);
            let lines = has
                .iter()
                .map(|one| format!("{pad}  - {}", yaml::render_str(one, true)));
            let lines: Vec<String> = std::iter::once(format!("{pad}{field}:")).chain(lines).collect();
            self.0.splice(at..at, lines);
            return;
        };
        let end = self.end_of(start, margin);
        if has.is_empty() {
            self.0.drain(start..end);
            return;
        }
        // One to a line: those that stay are left as they are.
        let entries: Vec<(usize, Option<String>)> = (start + 1..end)
            .filter(|n| !self.at(*n).trim().is_empty() && !is_comment(self.at(*n)))
            .map(|n| (n, entry_of(self.at(n))))
            .collect();
        let is_plain = !entries.is_empty() && entries.iter().all(|(_, one)| one.is_some());
        let mut lines: Vec<String> = Vec::new();
        let mut inner = format!("{pad}  ");
        if is_plain {
            inner = " ".repeat(entries.first().map_or(margin + 2, |(n, _)| indent_of(self.at(*n))));
            let goes = |n: &usize| {
                let one = entries.iter().find(|(at, _)| at == n).and_then(|(_, one)| one.as_ref());
                one.is_some_and(|one| !has.contains(one))
            };
            lines.extend((start..end).filter(|n| !goes(n)).map(|n| self.at(n).to_owned()));
        } else {
            lines.push(format!("{pad}{field}:{}", comment_of(self.at(start))));
            let others = self.0.get(start + 1..end).unwrap_or_default();
            lines.extend(comments_in(others).iter().map(|c| format!("{inner}{c}")));
        }
        let there = |one: &&String| is_plain && entries.iter().any(|(_, e)| e.as_ref() == Some(one));
        let new = has.iter().filter(|one| !there(one));
        lines.extend(new.map(|one| format!("{inner}- {}", yaml::render_str(one, true))));
        self.0.splice(start..end, lines);
    }

    /// Someone in a team, by another handle.
    pub(crate) fn rename_person(&mut self, team: &str, old: &str, new: &str) {
        if self.is_renamed_in_braces(team, old, new) {
            return;
        }
        self.open_up(team);
        let Some(entry) = self.entry(team) else { return };
        let mut in_people = false;
        for line in self.0.iter_mut().take(entry.end).skip(entry.start + 1) {
            let mut value_at = 0;
            if let Some(field) = key_of(line.trim_start()).filter(|_| !line.trim_start().starts_with('-')) {
                in_people = [LEADS, MEMBERS].contains(&field);
                value_at = line.find(':').unwrap_or_default();
            }
            if in_people && !is_comment(line) {
                let comment = comment_of(line);
                let value = text::slice(line, value_at, line.len() - comment.len());
                *line = format!(
                    "{}{}{comment}",
                    text::slice_to(line, value_at),
                    replace_word(value, old, new)
                );
            }
        }
    }

    /// The same in an entry that's in braces, if nothing else in it has that name.
    fn is_renamed_in_braces(&mut self, team: &str, old: &str, new: &str) -> bool {
        let fields = |lines: &[String]| yaml::load(&lines.join("\n")).ok()?.as_map()?.iter().next()?.1.to_map();
        let Some(entry) = self.entry(team) else { return false };
        let was = self.0.get(entry.clone()).unwrap_or_default();
        let is_in_braces = |l: &String| {
            l.split_once(':')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with('{'))
        };
        if !was.first().is_some_and(is_in_braces) {
            return false;
        }
        let now = was.iter().enumerate().map(|(n, line)| {
            let start = if n == 0 { line.find(':').unwrap_or_default() } else { 0 };
            let end = line.len() - if is_comment(line) { line } else { comment_of(line) }.len();
            let value = replace_word(text::slice(line, start.min(end), end), old, new);
            format!(
                "{}{value}{}",
                text::slice_to(line, start.min(end)),
                text::slice_from(line, end)
            )
        });
        let now: Vec<String> = now.collect();
        let (Some(had), Some(has)) = (fields(was), fields(&now)) else {
            return false;
        };
        let is_right = had.iter().zip(has.iter()).all(|((key, before), (is, after))| {
            let people = |v: &Value| -> Vec<String> { v.strings().into_iter().map(str::to_owned).collect() };
            let renamed = |who: String| if who == old { new.to_owned() } else { who };
            let same = match key.as_str() {
                Some(LEADS | MEMBERS) => people(before).into_iter().map(renamed).eq(people(after)),
                _ => before == after,
            };
            key == is && same
        });
        if is_right {
            self.0.splice(entry, now);
        }
        is_right
    }

    /// An entry that's in braces, on lines of its own.
    fn open_up(&mut self, team: &str) {
        let Some(entry) = self.entry(team) else { return };
        let first = self.at(entry.start);
        let rest = first.split_once(':').map(|(_, rest)| rest.trim()).unwrap_or_default();
        if rest.is_empty() || rest.starts_with('#') {
            return;
        }
        let said: String = self.0.get(entry.clone()).unwrap_or_default().join("\n");
        let Some(fields) = yaml::load(&said)
            .ok()
            .and_then(|v| v.as_map()?.iter().next()?.1.to_map())
        else {
            return;
        };
        let mut lines = vec![format!("{}:{}", yaml::render_str(team, false), comment_of(first))];
        let others = self.0.get(entry.start + 1..entry.end).unwrap_or_default();
        lines.extend(comments_in(others).iter().map(|c| format!("  {c}")));
        let typed = yaml::fields_as_typed(&said).unwrap_or_default();
        for ((key, value), (_, typed)) in fields.iter().zip(typed) {
            let key = key.to_string();
            match value.as_strings().filter(|_| FIELDS.contains(&key.as_str())) {
                Some(all) if all.is_empty() => {}
                Some(all) => {
                    lines.push(format!("  {key}:"));
                    lines.extend(all.iter().map(|one| format!("    - {}", yaml::render_str(one, true))));
                }
                None => lines.push(format!("  {}: {}", yaml::render_str(&key, true), typed)),
            }
        }
        self.0.splice(entry, lines);
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// The key that a line starts with, if it's no further in than the margin: unlike a field, a team has dots in it.
fn key_of(line: &str) -> Option<&str> {
    if let Some(field) = field_of(line) {
        return Some(field);
    }
    let (key, rest) = line.split_once(':')?;
    let key = key.trim_end();
    let bare = ['"', '\'']
        .iter()
        .find_map(|q| key.strip_prefix(*q)?.strip_suffix(*q))
        .unwrap_or(key);
    let ends = rest.is_empty() || rest.starts_with([' ', '\t']);
    (ends && bare.split('.').all(is_handle)).then_some(bare)
}

/// What an entry of a list says, if it's on a line by itself.
pub(crate) fn entry_of(line: &str) -> Option<String> {
    let Ok(Value::List(all)) = yaml::load(line.trim_start()) else {
        return None;
    };
    match all.as_slice() {
        [one] => one.as_str().map(str::to_owned),
        _ => None,
    }
}

/// Why a change to the file can't be made as lines.
pub(crate) fn unclear() -> String {
    format!("can't tell the teams in {TEAMS_FILE} apart; edit the file, and see: {NAME} check")
}

#[cfg(test)]
mod tests {
    use super::parse;

    /// Followed for as long as there are renames, and no longer, whatever someone wrote.
    #[test]
    fn an_old_name_is_followed_through_every_rename() {
        let teams = |text: &str| parse(text).0;
        let one = teams("all:\n  was: [design, design.mobile]\ndesign.phone:\n  was: [ux]\n");
        assert_eq!(one.named("ux").map(|t| t.name.as_str()), Some("design.phone"));
        let many = teams("ads:\n  was: [design.mobile, ux.mobile2]\n");
        assert!(many.named("ux.mobile").is_none());
        let merged = teams("design:\n  was: [ux, design.mobile, ads]\n");
        assert_eq!(merged.named("ux.mobile").map(|t| t.name.as_str()), Some("design"));
        assert!(teams("a.a:\n  was: [a]\n").named("a.b").is_none());
    }
}
