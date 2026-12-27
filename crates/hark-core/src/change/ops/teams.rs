//! Which teams have an item, and the teams file.

use super::*;
use crate::plan::shown::{Chosen, View};
use crate::teams::{self, Lines, TEAMS_FILE, Team, Teams, is_within, moved};

/// A change to the teams there are, as it was typed. Handles and names may be several, apart by spaces or commas.
#[derive(Debug, Clone)]
pub enum TeamChange {
    Add {
        name: String,
        members: String,
        leads: String,
    },
    Edit {
        name: String,
        add_members: String,
        remove_members: String,
        add_leads: String,
        remove_leads: String,
        /// What it's called from now on, with every team below it.
        rename: Option<String>,
    },
    Remove {
        name: String,
        /// The team that has its people and its items from now on.
        into: Option<String>,
    },
}

/// The team a name means, by what it's called now or was once.
pub fn team<'p>(plan: &'p Plan, typed: &str) -> Result<&'p Team> {
    let name = typed.trim().to_lowercase();
    let teams = there(plan)?;
    if let Some(team) = teams.and_then(|t| t.named(&name)) {
        return Ok(team);
    }
    let known: Vec<&str> = teams
        .iter()
        .flat_map(|t| t.in_order())
        .map(|t| t.name.as_str())
        .collect();
    if known.is_empty() {
        return Err(match teams::name_problem(&name) {
            Some(why) => EditError::TeamName(why),
            None => EditError::NoTeams(name),
        });
    }
    let close = text::closest(&name, &known).map(|c| format!("; maybe you meant {c}?"));
    Err(EditError::NoTeam {
        name,
        close: close.unwrap_or_default(),
        known: known.join(", "),
    })
}

/// The plan's teams, unless what's in the file can't be told.
fn there(plan: &Plan) -> Result<Option<&Teams>> {
    match &plan.teams {
        Some(teams) if !teams.is_whole() => Err(EditError::TeamsFile(teams::unclear())),
        teams => Ok(teams.as_ref()),
    }
}

/// The teams to show someone work for: those named, with commas or spaces between, or theirs if none is. None for
/// everyone's, as in a plan that has no teams.
pub fn teams_shown<'p>(plan: &'p Plan, typed: &str) -> Result<Option<View<'p>>> {
    let named = words(typed);
    if !named.is_empty() {
        let mut out: Vec<&Team> = Vec::new();
        for name in &named {
            let one = team(plan, name)?;
            if !out.iter().any(|t| t.name == one.name) {
                out.push(one);
            }
        }
        let chosen = Chosen::default(); // which is for when none is named
        return Ok(Some(View {
            teams: out,
            chosen,
            deep: Vec::new(),
        }));
    }
    if plan.teams.as_ref().is_none_or(Teams::is_empty) {
        return Ok(None);
    }
    let me = plan.me();
    let view = plan.view_of(me.as_ref().ok().map(Handle::as_str));
    if !view.teams.is_empty() {
        return Ok(Some(view));
    }
    let me = me.map_err(EditError::Me)?;
    Err(if view.chosen.is_empty() || plan.teams_with(&me).is_empty() {
        EditError::InNoTeam(me)
    } else {
        EditError::NoneShown(view.chosen.to_string())
    })
}

/// Which teams to show, as typed: `+ads -ux.mobile`. All of them have to be in the plan.
pub fn chosen_teams(plan: &Plan, typed: &str) -> Result<Chosen> {
    for word in words(typed) {
        team(plan, word.trim_start_matches(['+', '-']))?;
    }
    Ok(Chosen::read(plan, typed))
}

/// Those named, each once, by their names now; or none.
pub(super) fn teams_named(plan: &Plan, typed: &[String]) -> Result<Vec<String>> {
    if typed
        .iter()
        .all(|t| t.trim().is_empty() || t.eq_ignore_ascii_case(NONE))
    {
        return Ok(Vec::new());
    }
    let all = typed.iter().map(|t| Ok(team(plan, t)?.name.clone()));
    Ok(unique(all.collect::<Result<Vec<_>>>()?))
}

pub(crate) fn set_teams(plan: &Plan, item: &Item, new: &NewPeople) -> Result<Change> {
    let mut doc = doc_to_change(plan, item)?;
    let current = doc.list(Field::Teams);
    let now = match new {
        NewPeople::Replace(all) => teams_named(plan, all)?,
        NewPeople::Change { add, remove } => {
            // One that's there can be taken off whether or not teams.yml has it.
            let (known, others): (Vec<String>, Vec<String>) = remove.iter().cloned().partition(|t| current.contains(t));
            let gone = [known, teams_named(plan, &others)?].concat();
            let means = |name: &str| {
                let team = plan.teams.as_ref().and_then(|t| t.named(name));
                team.map_or_else(|| name.to_owned(), |t| t.name.clone())
            };
            let kept: Vec<String> = current
                .iter()
                .filter(|t| !gone.contains(t) && !gone.contains(&means(t)))
                .cloned()
                .collect();
            let has: Vec<String> = kept.iter().map(|t| means(t)).collect();
            let added = teams_named(plan, add)?.into_iter().filter(|t| !has.contains(t));
            kept.iter().cloned().chain(added).collect()
        }
    };
    let said = if now.is_empty() { NONE.to_owned() } else { now.join(" ") };
    doc.set(Entry::Teams(now));
    Ok(Change::from_docs([doc], format!("{}: teams {said}", item.id)))
}

/// The teams, being changed: what they're to be, and the file's lines.
struct Changing<'p> {
    plan: &'p Plan,
    before: Option<Vec<u8>>,
    text: Text,
    lines: Lines,
    teams: Vec<Team>,
}

impl<'p> Changing<'p> {
    fn of(plan: &'p Plan) -> Result<Changing<'p>> {
        let teams = there(plan)?.map(|t| t.iter().cloned().collect()).unwrap_or_default();
        let before = plan.storage.read(TEAMS_FILE).map_err(DocError::File)?;
        let text = match &before {
            Some(data) => Text::decode(data).ok_or_else(|| DocError::NotText(TEAMS_FILE.to_owned()))?,
            None => Text::default(),
        };
        let lines = Lines::of(&text.text);
        Ok(Changing {
            plan,
            before,
            text,
            lines,
            teams,
        })
    }

    fn get(&self, name: &str) -> Team {
        let found = self.teams.iter().find(|t| t.name == name);
        found.cloned().unwrap_or_default()
    }

    /// That a name can be given to a team, where `but` are those that won't have theirs any more.
    fn check_new(&self, name: &str, but: Option<&str>) -> Result<()> {
        if let Some(why) = teams::name_problem(name) {
            return Err(EditError::TeamName(why));
        }
        let goes = |t: &&Team| but.is_some_and(|b| is_within(&t.name, b));
        if self.teams.iter().filter(|t| !goes(t)).any(|t| t.name == name) {
            return Err(EditError::TeamThere(name.to_owned()));
        }
        let was = |t: &&Team| but != Some(t.name.as_str()) && t.was.iter().any(|w| w == name);
        if let Some(team) = self.teams.iter().find(was) {
            return Err(EditError::TeamWas {
                name: name.to_owned(),
                now: team.name.clone(),
            });
        }
        let above = name.rsplit_once('.').map(|(above, _)| above);
        match above.filter(|a| !self.teams.iter().any(|t| t.name == *a)) {
            Some(above) => Err(EditError::NoTeamAbove(above.to_owned())),
            None => Ok(()),
        }
    }

    /// A team as it's to be from now on.
    fn set(&mut self, now: Team) {
        let Some(team) = self.teams.iter_mut().find(|t| t.name == now.name) else {
            return;
        };
        self.lines.set(team, &now);
        *team = now;
    }

    fn add(&mut self, name: &str) -> Result<()> {
        self.check_new(name, None)?;
        self.lines.add(name);
        self.teams.push(Team {
            name: name.to_owned(),
            ..Team::default()
        });
        Ok(())
    }

    fn remove(&mut self, name: &str) {
        self.lines.remove(name);
        self.teams.retain(|t| t.name != name);
    }

    /// A team and every one below it, under a new name.
    fn rename(&mut self, old: &str, new: &str) {
        for team in self.teams.iter_mut().filter(|t| is_within(&t.name, old)) {
            let name = moved(&team.name, old, new);
            self.lines.rename(&team.name, &name);
            team.name = name;
        }
    }

    /// A team gets back a name it had. What was below it by that name meant whatever the other now means, which
    /// has to be said where it is, since the name is a team again.
    fn keep_old_names(&mut self, old: &str, new: &str) {
        let below = |w: &&String| is_within(w, old) && *w != old;
        for mut team in self.teams.clone() {
            let again: Vec<String> = team.was.iter().filter(below).map(|w| moved(w, old, new)).collect();
            let is_there = |name: &String| self.teams.iter().any(|t| t.name == *name);
            let again: Vec<String> = again.into_iter().filter(|name| !is_there(name)).collect();
            if !again.is_empty() {
                team.was = unique(team.was.into_iter().chain(again));
                self.set(team);
            }
        }
    }

    /// Put people in a team, and take others out.
    fn people(&mut self, name: &str, add: [&str; 2], remove: [&str; 2]) -> Result<()> {
        let mut team = self.get(name);
        let each = [&mut team.members, &mut team.leads].into_iter().zip(add).zip(remove);
        for ((has, add), remove) in each {
            let mut gone = Vec::new();
            for who in words(remove) {
                // Someone who's there can be taken out whether or not people.yml has them.
                let there = has.iter().find(|h| h.as_str() == who).cloned();
                gone.push(there.map_or_else(|| person(self.plan, &who), Ok)?);
            }
            has.retain(|h| !gone.contains(h));
            for who in words(add) {
                let who = person(self.plan, &who)?;
                if !has.contains(&who) {
                    has.push(who);
                }
            }
        }
        self.set(team);
        Ok(())
    }

    /// The change, if what the file says after it is what was meant.
    fn done(mut self, summary: String) -> Result<Change> {
        let after = self.lines.text();
        let mut said: Vec<Team> = teams::parse(&after).0.iter().cloned().collect();
        for all in [&mut said, &mut self.teams] {
            all.sort_by(|a, b| a.name.cmp(&b.name));
        }
        if said != self.teams {
            return Err(EditError::TeamsFile(teams::unclear()));
        }
        let after = self.text.holding(after).bytes();
        if self.before.as_ref() == Some(&after) {
            return Ok(Change::default());
        }
        let file = crate::change::FileChange {
            before: self.before,
            after: Some(after),
        };
        Ok(Change {
            files: BTreeMap::from([(Place::from(TEAMS_FILE), file)]),
            summary,
            ..Change::default()
        })
    }
}

pub(crate) fn change_team(plan: &Plan, change: &TeamChange) -> Result<Change> {
    let typed = |name: &str| name.trim().to_lowercase();
    let mut to = Changing::of(plan)?;
    match change {
        // The same steps as an edit of a team with nobody in it, so that they leave the same file.
        TeamChange::Add { name, members, leads } => {
            let name = typed(name);
            to.add(&name)?;
            to.people(&name, [members, leads], ["", ""])?;
            to.done(format!("added team {name}"))
        }
        TeamChange::Edit {
            name,
            add_members,
            remove_members,
            add_leads,
            remove_leads,
            rename,
        } => {
            let lists = [add_members, remove_members, add_leads, remove_leads];
            if rename.is_none() && lists.iter().all(|l| words(l).is_empty()) {
                return Err(EditError::NoTeamChange);
            }
            let old = team(plan, name)?.name.clone();
            to.people(&old, [add_members, add_leads], [remove_members, remove_leads])?;
            let Some(new) = rename.as_deref().map(typed).filter(|new| *new != old) else {
                return to.done(format!("updated team {old}"));
            };
            to.check_new(&new, Some(&old))?;
            if is_within(&new, &old) {
                return Err(EditError::IntoItself { name: old, into: new });
            }
            to.rename(&old, &new);
            if to.get(&new).was.contains(&new) {
                to.keep_old_names(&old, &new);
            }
            let mut team = to.get(&new);
            team.was.retain(|w| *w != new);
            team.was.push(old.clone());
            to.set(team);
            to.done(format!("renamed team {old} to {new}"))
        }
        TeamChange::Remove { name, into } => {
            let gone = team(plan, name)?.clone();
            let below = to.teams.iter().filter(|t| t.name != gone.name);
            let below: Vec<String> = below
                .filter(|t| is_within(&t.name, &gone.name))
                .map(|t| t.name.clone())
                .collect();
            let Some(into) = into else {
                if !below.is_empty() {
                    return Err(EditError::TeamsBelow { name: gone.name, below });
                }
                let means = |t: &String| plan.teams.as_ref().and_then(|all| all.named(t)).map(|t| &t.name);
                let has = plan
                    .items()
                    .filter(|i| i.teams.iter().any(|t| means(t) == Some(&gone.name)));
                let items: Vec<String> = has.map(|i| i.id.to_string()).collect();
                if !items.is_empty() {
                    return Err(EditError::TeamHasItems { name: gone.name, items });
                }
                to.remove(&gone.name);
                return to.done(format!("removed team {}", gone.name));
            };
            let into = team(plan, into)?.name.clone();
            if is_within(&into, &gone.name) {
                return Err(EditError::IntoItself { name: gone.name, into });
            }
            for name in &below {
                let new = moved(name, &gone.name, &into);
                if to.teams.iter().any(|t| t.name == new) {
                    return Err(EditError::TeamThere(new));
                }
            }
            to.remove(&gone.name);
            to.rename(&gone.name, &into);
            let mut team = to.get(&into);
            team.leads = unique(team.leads.into_iter().chain(gone.leads));
            team.members = unique(team.members.into_iter().chain(gone.members));
            team.was = unique(team.was.into_iter().chain(gone.was).chain([gone.name.clone()]));
            to.set(team);
            to.done(format!("merged team {} into {into}", gone.name))
        }
    }
}

/// The teams file with a handle renamed in it.
pub(super) fn renamed_in_teams(plan: &Plan, old: &str, new: &str) -> Result<Change> {
    let is_in = |t: &&Team| t.has(old);
    if !plan.teams.iter().flat_map(|t| t.iter()).any(|t| is_in(&t)) {
        return Ok(Change::default());
    }
    let mut to = Changing::of(plan)?;
    for team in to.teams.iter_mut().filter(|t| t.has(old)) {
        to.lines.rename_person(&team.name, old, new);
        for who in team
            .leads
            .iter_mut()
            .chain(&mut team.members)
            .filter(|h| h.as_str() == old)
        {
            *who = Handle::from(new);
        }
    }
    to.done(String::new())
}
