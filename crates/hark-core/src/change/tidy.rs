//! Writing `requires` as hark does wherever it's found otherwise: an entry on each line, so that two branches that
//! change different ones can be merged, and a diff shows which.
//!
//! It's done whenever a plan is read to be shown or changed, and only to files that need it. Reading never fails for
//! it, nor waits: if someone is changing the plan, or it can't be written, the next to read it will see to it.

use std::time::Duration;

use crate::{
    change::{Change, edit::Doc},
    git,
    plan::Plan,
    storage::PlanLock,
};

/// Put right what needs it in a plan that was just read, and say how many files did.
pub fn tidy(plan: &Plan) -> usize {
    tidy_held(plan, None)
}

/// The same, for whoever may hold the plan already.
pub(crate) fn tidy_held(plan: &Plan, held: Option<&PlanLock>) -> usize {
    let places = plan.to_tidy();
    if places.is_empty() || plan.config.other_format.is_some() || git::is_partway(&plan.root) {
        return 0;
    }
    let turn = match held {
        Some(_) => None,
        None => match plan.storage.hold(Duration::ZERO) {
            Ok(turn) => Some(turn),
            Err(_) => return 0,
        },
    };
    let Some(held) = held.or(turn.as_ref()) else { return 0 };
    let docs = places.iter().filter_map(|place| {
        let mut doc = Doc::load(&*plan.storage, place).ok()?;
        doc.put_in_shape().then_some(doc)
    });
    let change = Change::from_docs(docs, String::new());
    match plan.storage.save(&change.files, held) {
        Ok(()) => change.files.len(),
        Err(_) => 0,
    }
}

/// What to say of it.
pub fn said(files: usize) -> Option<String> {
    (files > 0).then(|| {
        format!(
            "gave each entry of 'requires' a line of its own in {}",
            crate::text::count(files, "file")
        )
    })
}
