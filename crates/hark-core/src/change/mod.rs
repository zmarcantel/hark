//! Making a change to a plan: all of it, or none, and never one that leaves the plan worse.
//!
//! A change says what each file held when it was worked out and what it's to hold. Before anything is
//! written, the plan is checked as it would be; then the files, for a change made by something other
//! than hark meanwhile; then they're written, each in one step, and put back if any can't be. The
//! rules live in one place, the plan's own checks, so no interface can skip them.

pub mod archive;
pub mod branch;
pub(crate) mod bulk;
pub mod edit;
pub mod entries;
pub mod init;
pub(crate) mod list;
pub mod ops;
pub mod renumber;
pub mod request;
pub mod three_way;
pub mod tidy;
pub mod workspace;
use crate::format::place::name_of;
use std::{collections::BTreeSet, path::PathBuf};

use serde::{Deserialize, Serialize};
use similar::TextDiff;
use thiserror::Error;

use crate::{
    change::edit::Doc,
    config::OtherFormat,
    format::item::ItemId,
    format::place::Place,
    plan::report::{Problem, new_errors},
    plan::{Overlay, Plan},
    storage::files::FileError,
    storage::{Edits, PlanLock},
    text,
};

#[derive(Debug, Error)]
pub enum ChangeError {
    #[error("refused; the change would make the plan invalid:\n  {}", listed(.0))]
    Invalid(Vec<Problem>),
    #[error("{0}")]
    Format(OtherFormat),
    #[error("{0} changed on disk since it was read; nothing was written")]
    Stale(String),
    #[error("can't tell what's in {0}; nothing was changed, since that could break what's there")]
    Unlisted(String),
    #[error("{0}; nothing was changed")]
    Failed(#[source] FileError),
    #[error("{} is there, from a change that was stopped partway; nothing was changed", .0.display())]
    Interrupted(PathBuf),
    #[error("the change failed partway, and these files couldn't be put back as they were; git has what was last committed:\n  {}", .0.join("\n  "))]
    Stuck(Vec<String>),
}

/// An error if a plan isn't in the format that this version writes: nothing is to be worked out from it, either.
pub(crate) fn check_format(plan: &Plan) -> Result<(), ChangeError> {
    plan.config
        .other_format
        .clone()
        .map_or(Ok(()), |other| Err(ChangeError::Format(other)))
}

fn listed(errors: &[Problem]) -> String {
    const MOST: usize = 10;
    let more = if errors.len() > MOST {
        format!("\n  and {} more", errors.len() - MOST)
    } else {
        String::new()
    };
    text::join(errors.iter().take(MOST), "\n  ") + &more
}

/// An error unless a file holds `now` what it did when the change to it was worked out.
pub(crate) fn check_unchanged(place: &str, file: &FileChange, now: Option<&Vec<u8>>) -> Result<(), ChangeError> {
    if now == file.before.as_ref() {
        Ok(())
    } else {
        Err(ChangeError::Stale(name_of(place).to_owned()))
    }
}

/// What a file held when it was read, and what it's to hold. None: it isn't there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileChange {
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

/// A change to a plan's files, by their place in it. Nothing is written until it's applied.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    pub(crate) files: Edits,
    pub summary: String,
    /// What to do next, said after the summary.
    pub hint: Option<String>,
    /// The items it makes, in the order they were asked for.
    pub created: Vec<ItemId>,
}

impl Change {
    /// A change to these documents.
    pub(crate) fn from_docs(docs: impl IntoIterator<Item = Doc>, summary: String) -> Change {
        let file = |doc: Doc| {
            let (place, before, after) = doc.into_change();
            (
                place.into(),
                FileChange {
                    before,
                    after: Some(after),
                },
            )
        };
        Change {
            files: docs.into_iter().map(file).collect(),
            summary,
            ..Change::default()
        }
        .trimmed()
    }

    /// A change from what all these files held to what they're to hold.
    pub(crate) fn between(before: &Overlay, after: &Overlay, summary: String) -> Change {
        let held = |files: &Overlay, place: &str| files.get(place).cloned().flatten();
        let places: BTreeSet<&Place> = before.keys().chain(after.keys()).collect();
        let file = |place: &Place| {
            (
                place.clone(),
                FileChange {
                    before: held(before, place),
                    after: held(after, place),
                },
            )
        };
        Change {
            files: places.into_iter().map(file).collect(),
            summary,
            ..Change::default()
        }
        .trimmed()
    }

    /// Without the files it leaves as they are.
    fn trimmed(mut self) -> Change {
        self.files.retain(|_, f| f.before != f.after);
        self
    }

    /// The files it's to, by their place in the plan.
    pub fn places(&self) -> impl Iterator<Item = &Place> {
        self.files.keys()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The change that takes this one back.
    pub(crate) fn reversed(&self) -> Change {
        let turned = |f: &FileChange| FileChange {
            before: f.after.clone(),
            after: f.before.clone(),
        };
        let files = self.files.iter().map(|(place, f)| (place.clone(), turned(f))).collect();
        Change {
            files,
            summary: self.summary.clone(),
            hint: None,
            created: Vec::new(),
        }
    }

    /// The plan as it would be after this. Refused if it would have errors it doesn't have now.
    pub(crate) fn check(&self, plan: &Plan) -> Result<Plan, ChangeError> {
        self.check_for(plan, |plan| plan.full_report().errors())
    }

    /// The same, if it would have these errors that it doesn't have now.
    fn check_for(&self, plan: &Plan, errors_in: impl Fn(&Plan) -> Vec<Problem>) -> Result<Plan, ChangeError> {
        check_format(plan)?;
        if let Some(unlisted) = plan.unlisted() {
            return Err(ChangeError::Unlisted(unlisted.to_owned()));
        }
        let overlay = self
            .files
            .iter()
            .map(|(place, f)| (place.clone(), f.after.clone()))
            .collect();
        let after = plan.with_overlay(&overlay);
        let errors = errors_in(&after);
        if errors.is_empty() {
            return Ok(after); // whatever the plan had before, which takes as long to work out
        }
        let added = new_errors(&errors_in(plan), &errors);
        if added.is_empty() {
            Ok(after)
        } else {
            Err(ChangeError::Invalid(added))
        }
    }

    /// Make the change. `held` says that the plan is this caller's to change: `plan` is to be what it
    /// was read as while held, or since brought up to date. Gives back the plan after it.
    pub(crate) fn apply(&self, plan: &Plan, held: &PlanLock) -> Result<Plan, ChangeError> {
        let after = self.check(plan)?;
        plan.storage.save(&self.files, held)?;
        Ok(after.written())
    }

    /// Make a change that only gives items other ids, after a merge: refused for what that could break alone.
    /// Two branches can each be fine and say what can't both hold, and while ids are shared that's hidden.
    pub(crate) fn apply_ids(&self, plan: &Plan, held: &PlanLock) -> Result<Plan, ChangeError> {
        let after = self.check_for(plan, Plan::errors_by_ids)?;
        plan.storage.save(&self.files, held)?;
        Ok(after.written())
    }

    /// What would change, for a person to read, by each file's place under the plan's directory, at `root`: a
    /// line ending of `\r\n` as any other.
    pub fn diff(&self, root: &std::path::Path) -> String {
        let within = root.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        let said = |data: &Option<Vec<u8>>| {
            data.as_deref()
                .map(|d| String::from_utf8_lossy(d).into_owned())
                .unwrap_or_default()
        };
        let one = |(place, file): (&Place, &FileChange)| {
            let name = format!("{within}/{place}");
            let (old, new) = (said(&file.before), said(&file.after));
            TextDiff::from_lines(&old, &new)
                .unified_diff()
                .header(&format!("a/{name}"), &format!("b/{name}"))
                .to_string()
        };
        self.files.iter().map(one).collect::<String>().replace("\r\n", "\n")
    }
}
