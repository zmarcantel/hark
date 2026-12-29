//! What a line of work did to the plan since it left the main line: the problems it adds, for `check --new`,
//! and every item it changes, for `review`.

use thiserror::Error;

use crate::{
    config::{OtherFormat, REPO_FILES},
    git,
    history::HistoryError,
    history::idle,
    history::questions,
    history::since::{self, SinceError},
    people::PEOPLE_FILE,
    plan::report::{Part, Problem, Report, new_errors},
    plan::{Overlay, Plan},
    teams::TEAMS_FILE,
    text,
};

#[derive(Debug, Error)]
pub enum ReviewError {
    #[error(transparent)]
    History(#[from] HistoryError),
    #[error(transparent)]
    Since(#[from] SinceError),
    #[error("there's no main branch to compare with; name one: --against BRANCH")]
    NoMain,
    #[error("{0}: no such branch or commit")]
    NoSuch(String),
    #[error("{0} and {1} have no commit in common")]
    Apart(String, String),
}

type Result<T> = std::result::Result<T, ReviewError>;

/// Where some work left another line, and what that's called.
#[derive(Debug, Clone)]
pub struct Left {
    /// The other line, as it was given or is known: `main`, `origin/main`.
    pub name: String,
    /// The last commit that both have.
    pub at: String,
}

impl Left {
    pub fn short(&self) -> &str {
        text::slice_to(&self.at, 7)
    }
}

/// A branch, a commit or a tag, by its commit; a branch only a remote has too.
pub(crate) fn commit_of(plan: &Plan, name: &str) -> Result<String> {
    let history = &*plan.history;
    let found = history.resolve(name)?.or(history.resolve(&format!("origin/{name}"))?);
    found.ok_or_else(|| ReviewError::NoSuch(name.to_owned()))
}

/// Where `from` left the main line, or another that's named.
pub fn left(plan: &Plan, from: &str, against: Option<&str>) -> Result<Left> {
    plan.history.resolve(from)?; // with no history, that's what to say
    let (name, tip) = match against {
        Some(name) => (name.to_owned(), commit_of(plan, name)?),
        None => {
            let main = plan.history.main_line(plan.known()).ok_or(ReviewError::NoMain)?;
            (main.name, main.last)
        }
    };
    let at = plan
        .history
        .merge_base(&tip, from)?
        .ok_or_else(|| ReviewError::Apart(name.clone(), from.to_owned()))?;
    Ok(Left { name, at })
}

/// The day of a commit; today's, if that can't be told.
pub(crate) fn day_of(plan: &Plan, commit: &str) -> Result<jiff::civil::Date> {
    let commit = plan.history.commit(commit, plan.known())?;
    Ok(commit.and_then(|c| c.date.parse().ok()).unwrap_or(plan.today))
}

/// The plan as it was at a point.
pub fn plan_at(plan: &Plan, point: &str) -> Result<Plan> {
    plan_with(plan, &plan.history.plan_at(point)?, point)
}

/// `plan_at`, with what's different there.
fn plan_with(plan: &Plan, differs: &Overlay, point: &str) -> Result<Plan> {
    let there = plan.with_overlay(differs);
    match there.config.other_format.clone().filter(OtherFormat::is_named) {
        Some(other) => Err(SinceError::Format {
            at: text::slice_to(point, 7).to_owned(),
            other,
        }
        .into()),
        None => Ok(there),
    }
}

/// Add the trailers that did nothing to what `check` tells, of the commits after a point: those of a branch since it left
/// the main line, or of a push.
pub fn idle_trailers(plan: &Plan, after: &str, to: &mut Report) -> Result<()> {
    Ok(idle::report(plan, after, to)?)
}

/// A point that commits are given from, by its commit.
pub fn point(plan: &Plan, name: &str) -> Result<String> {
    commit_of(plan, name)
}

/// All that `check` tells of a plan.
pub fn problems(plan: &Plan) -> Report {
    let absent = plan.history.left_out();
    if absent > 0 {
        // What's here may refer to any of them, so nothing that could be said of it would be sure.
        let mut report = Report::default();
        let files = text::count(absent, "file");
        report.error(
            Part::Extra,
            "git",
            format!(
                "this is a sparse checkout, without {files} of the plan, so it can't be checked: run `{}` at the top of the repository",
                git::CHECK_OUT_THE_PLAN
            ),
        );
        return report;
    }
    // The second is git at work, and waits for nothing of the first's.
    let (mut report, history) = rayon::join(|| plan.full_report(), || questions::report(plan));
    report.extend(history);
    report
}

/// The errors and warnings that one plan has and another didn't.
#[derive(Debug, Default, serde::Serialize)]
pub struct Added {
    pub errors: Vec<Problem>,
    pub warnings: Vec<Problem>,
}

pub fn added(before: &Report, after: &Report) -> Added {
    Added {
        errors: new_errors(&before.errors(), &after.errors()),
        warnings: new_errors(&before.warnings(), &after.warnings()),
    }
}

/// What a branch changes in the plan, from where it left the main line.
#[derive(Debug, serde::Serialize)]
pub struct Review {
    pub branch: String,
    pub commit: String,
    pub against: String,
    pub left_at: String,
    pub changes: since::ChangesSince,
    /// Who changed in people.yml, and which teams in teams.yml.
    pub people: Vec<since::EntryChanged>,
    pub teams: Vec<since::EntryChanged>,
    /// The project's settings that changed.
    pub settings: Vec<since::FieldChange>,
    pub problems: Added,
}

pub fn review(plan: &Plan, branch: &str, against: Option<&str>) -> Result<Review> {
    let commit = commit_of(plan, branch)?;
    // The one that's checked out, by its name.
    let current = || plan.branches()?.all.iter().find(|b| b.current).map(|b| b.name.clone());
    let branch = if branch == "HEAD" {
        current().unwrap_or_else(|| branch.to_owned())
    } else {
        branch.to_owned()
    };
    let left = left(plan, &commit, against)?;
    let changes = since::every_change(plan, &left.at, &commit)?;
    let (at_left, at_tip) = git::at_once(|| plan.history.plan_at(&left.at), || plan.history.plan_at(&commit));
    let ends = (at_left?, at_tip?);
    let (before, after) = rayon::join(
        || plan_with(plan, &ends.0, &left.at),
        || plan_with(plan, &ends.1, &commit),
    );
    let problems = added(&problems(&before?), &problems(&after?));
    let text = |there: &Overlay, names: &[&str]| -> String {
        let held = names.iter().find_map(|name| match there.get(*name) {
            Some(held) => held.clone(),
            None => plan.read(name).ok().flatten(),
        });
        held.map(|data| String::from_utf8_lossy(&data).into_owned())
            .unwrap_or_default()
    };
    let both = |names: &[&str]| (text(&ends.0, names), text(&ends.1, names));
    let entries = |name: &str| {
        let (was, now) = both(&[name]);
        since::entry_changes(&was, &now)
    };
    let (was, now) = both(&REPO_FILES);
    Ok(Review {
        branch,
        commit,
        against: left.name,
        left_at: left.at,
        changes,
        people: entries(PEOPLE_FILE),
        teams: entries(TEAMS_FILE),
        settings: since::setting_changes(&was, &now),
        problems,
    })
}
