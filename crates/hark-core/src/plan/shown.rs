//! Which teams someone is shown, besides or instead of the ones they're in: `+payments -ux.mobile.ios`.
//!
//! It's in git's config for the clone, as `hark.teams`, so it's never committed, all of a clone's worktrees have it, and
//! two projects can differ though each has a team of the same name. It changes views, and never a date.

use super::Plan;
use crate::{
    git::{self, GitError},
    teams::{Team, is_within},
    text,
};

/// Its name in git's config.
pub const SETTING: &str = "hark.teams";

/// What's said of which teams to show, by the names that they have now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chosen {
    /// Each team, and whether it's to be shown or left out with all below it.
    all: Vec<(String, bool)>,
    /// Those that aren't in the plan, which count for nothing.
    pub unknown: Vec<String>,
}

impl Chosen {
    /// From what's typed or kept: names with + or - before them, and + for none.
    pub fn read(plan: &Plan, said: &str) -> Chosen {
        let mut out = Chosen::default();
        let words = said.split(|c: char| c.is_whitespace() || c == ',');
        for word in words.filter(|w| !w.is_empty()) {
            let (is_shown, name) = match word.strip_prefix('-') {
                Some(name) => (false, name),
                None => (true, word.strip_prefix('+').unwrap_or(word)),
            };
            let name = name.to_lowercase();
            let Some(team) = plan.teams.as_ref().and_then(|t| t.named(&name)) else {
                out.unknown.push(name);
                continue;
            };
            // The last that's said of a team is what counts.
            out.all.retain(|(name, _)| *name != team.name);
            out.all.push((team.name.clone(), is_shown));
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Whether a team is left out: what's said of it or the nearest above it is that it isn't shown.
    fn leaves_out(&self, name: &str) -> bool {
        let nearest = self.all.iter().filter(|(above, _)| is_within(name, above));
        nearest
            .max_by_key(|(above, _)| above.len())
            .is_some_and(|(_, is_shown)| !is_shown)
    }

    fn adds(&self, name: &str) -> bool {
        self.all.iter().any(|(n, is_shown)| *is_shown && n == name)
    }
}

/// As it's typed and kept.
impl std::fmt::Display for Chosen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let each = self
            .all
            .iter()
            .map(|(name, shown)| format!("{}{name}", if *shown { '+' } else { '-' }));
        f.write_str(&text::join(each, " "))
    }
}

/// The teams that a view is for.
#[derive(Debug, Clone, Default)]
pub struct View<'p> {
    pub teams: Vec<&'p Team>,
    /// What was chosen, if that's why it's these.
    pub chosen: Chosen,
    /// Those it was asked for, if it has all the teams in them too, however deep.
    pub deep: Vec<&'p Team>,
}

impl<'p> View<'p> {
    /// With all the teams that these are over, but for those left out.
    #[must_use]
    pub fn with_all_in(self, plan: &'p Plan) -> View<'p> {
        let is_in = |t: &&Team| self.teams.iter().any(|top| is_within(&t.name, &top.name));
        let is_asked = |t: &&Team| self.teams.iter().any(|top| top.name == t.name);
        let all = plan.teams.iter().flat_map(|t| t.in_order()).filter(is_in);
        let teams = all.filter(|t| is_asked(t) || !self.leaves_out(&t.name)).collect();
        View {
            teams,
            chosen: self.chosen,
            deep: self.teams,
        }
    }

    pub fn is_deep(&self) -> bool {
        !self.deep.is_empty()
    }

    /// Whom it's for, in words: `ux and ads`, or `ux with all in it`.
    pub fn said(&self) -> String {
        let named = |teams: &[&Team]| text::join(teams.iter().map(|t| &t.name), " and ");
        match self.deep.as_slice() {
            [] => named(&self.teams),
            [one] => format!("{} with all in it", one.name),
            several => format!("{} with all in them", named(several)),
        }
    }

    /// For scripts: the names of those it was asked for, if it's deep.
    pub fn deep_names(&self) -> Option<Vec<&str>> {
        let names = self.deep.iter().map(|t| t.name.as_str());
        self.is_deep().then(|| names.collect())
    }

    pub fn names(&self) -> Vec<&str> {
        self.teams.iter().map(|t| t.name.as_str()).collect()
    }

    pub(super) fn leaves_out(&self, name: &str) -> bool {
        self.chosen.leaves_out(name)
    }
}

/// What was chosen for a view, if anything was, for scripts.
pub fn chosen_in(view: Option<&View<'_>>) -> Option<String> {
    let chosen = &view?.chosen;
    (!chosen.is_empty()).then(|| chosen.to_string())
}

impl Plan {
    /// What's chosen in this clone, or for it and others.
    pub fn chosen(&self) -> Chosen {
        let said = self.history.setting(SETTING);
        said.map(|said| Chosen::read(self, &said)).unwrap_or_default()
    }

    /// The teams that someone is shown: theirs, as they've chosen. None of them for nobody that's known.
    pub fn view_of(&self, who: Option<&str>) -> View<'_> {
        let chosen = self.chosen();
        let is_shown = |team: &&Team| {
            (who.is_some_and(|who| team.has(who)) || chosen.adds(&team.name)) && !chosen.leaves_out(&team.name)
        };
        let teams = self.teams.iter().flat_map(|t| t.in_order()).filter(is_shown).collect();
        View {
            teams,
            chosen,
            deep: Vec::new(),
        }
    }

    /// Whether this clone has a choice of its own, and it isn't one that's shared.
    pub fn is_chosen_here(&self) -> bool {
        git::succeeds(Some(&self.root), &["config", "--local", "--get", SETTING])
    }

    /// Choose for this clone, or with None, go by what's shared with other clones if anything is.
    pub fn choose(&self, chosen: Option<&Chosen>) -> Result<(), GitError> {
        match chosen {
            Some(chosen) => {
                let said = chosen.to_string();
                git::output(
                    Some(&self.root),
                    &["config", "--local", "--replace-all", SETTING, &said],
                )?;
            }
            None if self.is_chosen_here() => {
                git::output(Some(&self.root), &["config", "--local", "--unset-all", SETTING])?;
            }
            // Outside a repository there's nothing to take out, which is still said.
            None => drop(git::toplevel(&self.root)?),
        }
        Ok(())
    }
}
