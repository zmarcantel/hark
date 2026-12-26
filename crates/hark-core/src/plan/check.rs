//! The checks that look beyond one file.

use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
};

use rayon::prelude::*;

use super::{Item, Plan};
use crate::{
    NAME,
    config::LabelGroup,
    format::docs::{self, DocIndex},
    format::item::{Handle, ItemId, Status},
    format::place::{ARCHIVE, TASKS},
    people::PEOPLE_FILE,
    plan::HasBy,
    plan::report::{Part, Problem, Report, Severity},
    teams::{TEAMS_FILE, is_within},
    text,
};

/// A path with its `.` and `..` worked out, as text: `tasks/000/../0A3/x.md` is `tasks/0A3/x.md`.
/// None if it leads out of the plan.
pub fn normal(path: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            part => out.push(part),
        }
    }
    Some(out.join("/"))
}

/// The way from one directory in the plan to a file in it.
pub fn relative(to: &str, from: &str) -> String {
    let (to, from): (Vec<&str>, Vec<&str>) = (
        to.split('/').collect(),
        from.split('/').filter(|p| !p.is_empty() && *p != ".").collect(),
    );
    let shared = to.iter().zip(&from).take_while(|(a, b)| a == b).count();
    let up = std::iter::repeat_n("..", from.len() - shared);
    up.chain(to.iter().skip(shared).copied()).collect::<Vec<_>>().join("/")
}

impl Plan {
    /// Everything that depends on more than one file, besides links and order.
    pub(super) fn check_relations(&self, report: &mut Report) {
        let groups = self.config.label_groups();
        report.extend(self.each(|item, report| {
            check_groups(&groups, item, report);
            self.check_parent(item, report);
            self.check_requires(item, report);
            self.check_duplicate(item, report);
            self.check_item(item, report);
            self.check_people(item, report);
            self.check_teams(item, report);
        }));
        self.check_teams_file(report);
        self.check_parent_cycles(report);
    }

    /// What a check finds of every item, in order, on every core.
    fn each(&self, check: impl Fn(&Item, &mut Report) + Sync) -> Report {
        let some = |items: &[Item]| {
            let mut report = Report::default();
            items.iter().for_each(|item| check(item, &mut report));
            report
        };
        let parts: Vec<Report> = self
            .items
            .par_chunks((self.items.len() / 64).max(512))
            .map(some)
            .collect();
        let mut report = Report::default();
        parts.into_iter().for_each(|p| report.extend(p));
        report
    }

    fn check_parent(&self, item: &Item, report: &mut Report) {
        let Some(id) = &item.parent else { return };
        let why = match self.parent(item) {
            Some(parent) if item.kind.parents().contains(&parent.kind) => return,
            Some(parent) => {
                let allowed = text::join(item.kind.parents(), " or ");
                format!(
                    "a {} cannot sit under a {}; its parent must be a {allowed}",
                    item.kind, parent.kind
                )
            }
            None if self.files.archived.contains_key(id) => {
                format!("parent {id} is archived; bring it back: {NAME} unarchive {id}")
            }
            None => format!("parent {id} does not exist"),
        };
        report.error(Part::Parent(item.id.clone()), item.name(), why);
    }

    /// The errors that giving items other ids could have made: not those in what the items say of each other, as
    /// long as all that they name is there.
    pub(crate) fn errors_by_ids(&self) -> Vec<Problem> {
        let is_there = |id: &ItemId| self.get(id).is_some() || self.files.archived.contains_key(id);
        self.full_report().errors_about(|part| match part {
            Part::Cycles | Part::Order | Part::Item(_) => false,
            Part::Parent(id) | Part::Requires(id) => self
                .get(id)
                .is_none_or(|item| !item.parent.iter().chain(&item.requires).all(is_there)),
            _ => true,
        })
    }

    fn check_requires(&self, item: &Item, report: &mut Report) {
        let contains = |outer: &Item, inner: &Item| self.ancestors(inner).iter().any(|a| a.row == outer.row);
        let mut seen = HashSet::new();
        for r in item.requires.iter().filter(|r| seen.insert(*r)) {
            let why = match self.get(r) {
                _ if *r == item.id => "requires itself".to_owned(),
                // Finished work may point into the archive; open work may not, since what blocks it is
                // worked out from what is loaded.
                None if self.files.archived.contains_key(r) => {
                    if !item.is_open() {
                        continue;
                    }
                    format!("requires {r}, which is archived; bring it back: {NAME} unarchive {r}")
                }
                None => format!("requires {r}, which does not exist"),
                // A decision only groups what's under it: what waits for it, or what it waits for, says so.
                Some(target) if target.is_decision() && contains(target, item) => continue,
                Some(target) if item.is_decision() && contains(item, target) => continue,
                Some(target) if contains(target, item) => {
                    format!("requires {r}, which contains it; a parent comes after its children")
                }
                Some(target) if contains(item, target) => {
                    format!("requires {r}, which it contains; a parent comes after its children")
                }
                Some(target) if !target.is_live() && item.is_live() => {
                    format!("requires {r}, which is dropped")
                }
                Some(_) => continue,
            };
            report.error(Part::Requires(item.id.clone()), item.name(), why);
        }
    }

    fn check_duplicate(&self, item: &Item, report: &mut Report) {
        let Some(of) = &item.duplicate else { return };
        let why = if *of == item.id {
            "is a duplicate of itself".to_owned()
        } else if self.get(of).is_none() && !self.files.archived.contains_key(of) {
            format!("is a duplicate of {of}, which does not exist")
        } else {
            return;
        };
        report.error(Part::DuplicateOf(item.id.clone()), item.name(), why);
    }

    fn check_parent_cycles(&self, report: &mut Report) {
        // One pass: a walk stops at any item an earlier walk already cleared.
        let mut cleared = HashSet::new();
        for start in &self.items {
            let mut path: Vec<&Item> = Vec::new();
            let mut at = Some(start);
            while let Some(item) = at.filter(|i| !cleared.contains(&i.row)) {
                if let Some(first) = path.iter().position(|i| i.row == item.row) {
                    let cycle = text::join(path.iter().skip(first).chain([&item]).map(|i| &i.id), " -> ");
                    report.error(Part::Cycles, start.name(), format!("parent cycle: {cycle}"));
                    break;
                }
                path.push(item);
                at = self.parent(item);
            }
            cleared.extend(path.iter().map(|i| i.row));
        }
    }

    fn check_item(&self, item: &Item, report: &mut Report) {
        let part = || Part::Item(item.id.clone());
        if !item.has_children() {
            // A todo milestone with no children is one not yet broken down, which is normal for
            // milestones further out. Once work has started or finished, it should have some.
            if item.is_milestone() && !matches!(item.status, Status::Todo | Status::Dropped) {
                report.warn(
                    part(),
                    item.name(),
                    format!("milestone is {} but has no children", item.status),
                );
            }
        } else if item.status == Status::Done && !item.is_decision() {
            // A decision is made before the work under it, which it unblocks.
            for child in self.children(item).filter(|c| c.is_open()) {
                report.error(
                    part(),
                    item.name(),
                    format!("marked done, but {} is {}", child.id, child.status),
                );
            }
        } else if item.is_live()
            && !item.is_decision()
            && self.children(item).any(|c| !c.is_decision())
            && !self.children(item).any(|c| c.is_open())
        {
            // Settled decisions are finished, but no work is.
            report.warn(part(), item.name(), "every child is finished, but this is not done");
        }
        if item.status == Status::Done {
            for target in self.requires(item).into_iter().filter(|t| t.is_open()) {
                let why = format!(
                    "marked done, but it requires {}, and {} is {}",
                    target.id, target.id, target.status
                );
                report.error(part(), item.name(), why);
            }
            for wait in self.waits(item) {
                let why = format!("marked done, but it still waits for {}", self.said(wait));
                // A hold may have ended by itself since.
                let ends = wait.until().is_some();
                let severity = if ends { Severity::Warning } else { Severity::Slip };
                report.add(part(), severity, item.name(), why);
            }
        }
        if let (Some(due), Some((latest, from))) = (item.due, self.parent(item).and_then(|p| self.effective_due(p)))
            && due > latest
        {
            report.warn(
                part(),
                item.name(),
                format!("due {due}, after its parent's due date {latest} (from {})", from.id),
            );
        }
    }

    /// Every handle an item names must be someone in people.yml. A mention that isn't is only a
    /// warning, since a body is prose, and @ has other uses in it.
    fn check_people(&self, item: &Item, report: &mut Report) {
        let known = |who: &Handle| self.people.as_ref().is_some_and(|p| p.contains(who));
        let part = || Part::People(item.id.clone());
        let is_team = |who: &Handle| item.assignees.contains(who) && self.team_called(who).is_some();
        for who in item.named().filter(|w| !known(w) && !is_team(w)) {
            report.error(
                part(),
                item.name(),
                format!("names {who}, who isn't in .plan/{PEOPLE_FILE}; add them there"),
            );
        }
        if item.is_open() {
            let role = |who: &Handle| {
                if item.assignees.contains(who) {
                    "is assigned to"
                } else {
                    "is owned by"
                }
            };
            let doing = item.owner.iter().chain(&item.assignees);
            let gone: BTreeSet<&Handle> = doing.filter(|w| self.is_gone(w)).collect();
            for who in gone {
                let left = self.people.as_ref().and_then(|p| p.get(who)?.left);
                let day = left.map(|d| d.to_string()).unwrap_or_default();
                report.warn(
                    part(),
                    item.name(),
                    format!("{} {who}, whose last day was {day}", role(who)),
                );
            }
        }
        if self.people.is_some() {
            for who in item.mentions.iter().filter(|w| !known(w)) {
                report.warn(
                    part(),
                    item.name(),
                    format!("mentions @{who}, who isn't in {PEOPLE_FILE}"),
                );
            }
        }
    }

    /// What's wrong between teams, and with who's in them.
    fn check_teams_file(&self, report: &mut Report) {
        let is_known = |who: &str| self.people.as_ref().is_some_and(|p| p.contains(who));
        for why in self.teams.iter().flat_map(|t| t.problems(is_known)) {
            report.add(Part::TeamsFile, Severity::Slip, TEAMS_FILE, why);
        }
        // An item can be assigned to either, by name.
        for team in self.teams.iter().flat_map(|t| t.iter()).filter(|t| is_known(&t.name)) {
            let why = format!(
                "{0}: there's a person called {0} too; give one of them another name",
                team.name
            );
            report.add(Part::TeamsFile, Severity::Slip, TEAMS_FILE, why);
        }
    }

    /// Every team an item names must be there, by its name or an old one. And someone who does what a team has
    /// from above is likely in that team: if nobody is, it may be meant for another.
    fn check_teams(&self, item: &Item, report: &mut Report) {
        let part = || Part::Teams(item.id.clone());
        // With a file that can't be read, that's what's wrong.
        if self.teams.as_ref().is_some_and(|t| !t.is_whole()) {
            return;
        }
        for name in &item.teams {
            if self.teams.as_ref().and_then(|t| t.named(name)).is_none() {
                let why = format!("names team {name}, which isn't in .plan/{TEAMS_FILE}; add it there");
                report.add(part(), Severity::Slip, item.name(), why);
            }
        }
        let (Some(all), true) = (&self.teams, item.is_open() && !self.doing(item).is_empty()) else {
            return;
        };
        if !item.teams.is_empty() {
            return;
        }
        let has = self.teams_of(item);
        let HasBy::Above(from) = has.by else { return };
        let is_in = |who: &Handle| {
            let mut theirs = all.iter().filter(|t| t.has(who));
            theirs.any(|t| has.teams.iter().any(|above| is_within(&t.name, &above.name)))
        };
        let doing = self.doing(item);
        if !has.teams.is_empty() && !doing.iter().any(|who| is_in(who)) {
            let teams = text::join(has.teams.iter().map(|t| &t.name), ", ");
            let who = text::join(doing, ", ");
            report.warn(
                part(),
                item.name(),
                format!("{teams} has it, from {}, but {who} isn't in that team", from.id),
            );
        }
    }

    /// Whether every link leads somewhere: to a task file, in tasks/ or archive/, or to a design
    /// document and a section in it.
    pub(super) fn check_links(&self) -> Report {
        let broken = |path: &str, id: &str, base: &str| -> Option<String> {
            if normal(&format!("{base}/{path}")).is_some_and(|at| self.files.has(&at, &self.ids)) {
                return None;
            }
            let moved = self
                .get(id)
                .map(|i| i.place.to_string())
                .or_else(|| self.files.archived.get(id).map(|at| format!("{ARCHIVE}/{at}")));
            let hint = moved
                .map(|at| format!("; it is at {}", relative(&at, base)))
                .unwrap_or_default();
            Some(format!("links to {path}, which does not exist{hint}"))
        };
        let mut report = self.each(|item, report| {
            let Some(facts) = self.files.tasks.get(item.name()).map(|f| &f.facts) else {
                return;
            };
            let base = format!("{TASKS}/{}", item.bucket());
            let mut seen = HashSet::new();
            for why in facts
                .task_links
                .iter()
                .filter(|l| seen.insert(*l))
                .filter_map(|(path, id)| broken(path, id, &base))
            {
                report.error(Part::Links(item.name().to_owned()), item.name(), why);
            }
        });
        self.check_sections(&mut report);
        self.check_doc_refs(&mut report);
        const README: &str = "README.md";
        let readme = match self.files.overlay.get(README) {
            Some(supposed) => supposed.clone(),
            None => self.storage.read(README).ok().flatten(),
        };
        match readme.map(String::from_utf8) {
            Some(Ok(text)) => {
                for why in self
                    .ids
                    .links(&text)
                    .iter()
                    .filter_map(|(path, id)| broken(path, id, "."))
                {
                    report.error(Part::Links(README.to_owned()), README, why);
                }
            }
            Some(Err(e)) => report.error(
                Part::Links(README.to_owned()),
                README,
                format!("not valid UTF-8: {}", e.utf8_error()),
            ),
            None => {}
        }
        report
    }

    /// A link to a section of an item that has no such section is a warning, as one into a design doc is.
    fn check_sections(&self, report: &mut Report) {
        for item in &self.items {
            let Some(facts) = self.files.tasks.get(item.name()).map(|f| &f.facts) else {
                continue;
            };
            for (id, anchor) in &facts.sections {
                let Some(target) = self.get(id) else { continue }; // a broken link is told of already
                if !docs::headings(&self.body(target)).iter().any(|h| h.anchor == *anchor) {
                    report.warn(
                        Part::Links(item.name().to_owned()),
                        item.name(),
                        format!("links to {id}#{anchor}, but there is no such section"),
                    );
                }
            }
        }
    }

    /// A broken link into a design doc, or to any other file in the repository, is a warning, not an error: it's
    /// outside the plan, and may be mid-edit.
    fn check_doc_refs(&self, report: &mut Report) {
        if self.storage.directory().is_none() {
            return; // there's nothing to say where a link out of the plan leads
        }
        let (mut index, around) = (DocIndex::default(), docs::around(&self.root));
        let tasks: &Path = &self.root.join(TASKS);
        // Each broken link: its item, what to say, and the file that isn't there, if that's why.
        let mut broken: Vec<(&Item, String, Option<PathBuf>)> = Vec::new();
        for item in &self.items {
            let Some(facts) = self.files.tasks.get(item.name()).map(|f| &f.facts) else {
                continue;
            };
            let mut seen = HashSet::new();
            let directory = tasks.join(item.bucket());
            for link in facts.doc_refs.iter().filter(|l| seen.insert(&l.href)) {
                let doc = index.resolve(&directory, &link.location);
                let (why, missing) = if !doc.starts_with(&around) {
                    ("outside the repository", None)
                } else {
                    match index.headings(&doc) {
                        None => ("which does not exist", Some(doc)),
                        Some(found) if !link.anchor.is_empty() && !found.iter().any(|h| h.anchor == link.anchor) => {
                            ("but there is no such section", None)
                        }
                        Some(_) => continue,
                    }
                };
                broken.push((item, format!("links to {}, {why}", link.href), missing));
            }
            for location in facts.other_refs.iter().filter(|l| seen.insert(l)) {
                let found = index.resolve(&directory, location);
                let (why, missing) = if !found.starts_with(&around) {
                    ("outside the repository", None)
                } else if found.exists() {
                    continue;
                } else {
                    ("which does not exist", Some(found))
                };
                broken.push((item, format!("links to {location}, {why}"), missing));
            }
        }
        // One that a sparse checkout leaves out is there all the same. Asked about at once, as that's git's work.
        let place = |path: &Path| Some(path.strip_prefix(&around).ok()?.to_string_lossy().replace('\\', "/"));
        let missing: Vec<String> = broken.iter().filter_map(|(.., path)| place(path.as_deref()?)).collect();
        let missing: Vec<&str> = missing.iter().map(String::as_str).collect();
        let left_out: HashSet<String> = self.history.not_checked_out(&missing).into_iter().collect();
        for (item, message, path) in broken {
            if !path.and_then(|p| place(&p)).is_some_and(|p| left_out.contains(&p)) {
                report.warn(Part::Links(item.name().to_owned()), item.name(), message);
            }
        }
    }
}

/// At most one label from each group, and one from each that's required, if it's an open task: what's finished
/// was finished before the group was, perhaps.
fn check_groups(groups: &[LabelGroup], item: &Item, report: &mut Report) {
    let part = || Part::Item(item.id.clone());
    for group in groups {
        let had: Vec<&String> = item.labels.iter().filter(|l| group.labels.contains(l)).collect();
        if had.len() > 1 {
            let had = text::join(had.iter(), ", ");
            report.error(
                part(),
                item.name(),
                format!("has {had}, and at most one of {} is meant", group.name),
            );
        } else if had.is_empty() && group.is_required_of(item.kind) && item.is_open() {
            let some = text::join(group.labels.iter(), ", ");
            report.warn(
                part(),
                item.name(),
                format!("has no label from {}: one of {some}", group.name),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_worked_out_as_text() {
        assert_eq!(normal("tasks/000/../0A3/./x.md").as_deref(), Some("tasks/0A3/x.md"));
        assert_eq!(normal("./../x"), None);
        assert_eq!(relative("tasks/0A3/x.md", "tasks/000"), "../0A3/x.md");
        assert_eq!(relative("tasks/000/x.md", "tasks/000"), "x.md");
        assert_eq!(relative("tasks/000/x.md", "."), "tasks/000/x.md");
    }
}
