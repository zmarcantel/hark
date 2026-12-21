//! What an item requires, and what it's under.

use super::*;

pub(crate) fn require(plan: &Plan, item: &Item, targets: &[&Item]) -> Result<Change> {
    let mut doc = doc_to_change(plan, item)?;
    let all = unique(
        doc.list(Field::Requires)
            .into_iter()
            .chain(targets.iter().map(|t| t.id.to_string())),
    );
    let summary = format!("{}: now requires {}", item.id, all.join(", "));
    set_requires(plan, &mut doc, all);
    Ok(Change::from_docs([doc], summary))
}

pub(crate) fn unrequire(plan: &Plan, item: &Item, targets: &[String]) -> Result<Change> {
    let targets: Vec<String> = targets
        .iter()
        .map(|t| plan.canonical(t).map_or_else(|| t.clone(), |i| i.to_string()))
        .collect();
    let mut doc = doc_to_change(plan, item)?;
    let current = doc.list(Field::Requires);
    let missing: Vec<String> = targets.iter().filter(|t| !current.contains(t)).cloned().collect();
    if !missing.is_empty() {
        return Err(EditError::NotRequired {
            id: item.id.clone(),
            missing,
        });
    }
    let kept: Vec<String> = current.into_iter().filter(|r| !targets.contains(r)).collect();
    let now = if kept.is_empty() {
        "requires nothing".to_owned()
    } else {
        format!("now requires {}", kept.join(", "))
    };
    set_requires(plan, &mut doc, kept);
    Ok(Change::from_docs([doc], format!("{}: {now}", item.id)))
}

/// Put an item under another, or at the top.
pub(crate) fn move_under(plan: &Plan, item: &Item, parent: Option<&Item>) -> Result<Change> {
    if let Some(parent) = parent {
        if parent.row == item.row {
            return Err(EditError::UnderItself(item.id.clone()));
        }
        if plan.ancestors(parent).iter().any(|a| a.row == item.row) {
            return Err(EditError::UnderItsOwn {
                id: item.id.clone(),
                parent: parent.id.clone(),
            });
        }
    }
    let mut doc = doc_to_change(plan, item)?;
    doc.set(Entry::Parent(parent.map(|p| p.id.to_string())));
    let place = parent.map_or_else(|| "at the top".to_owned(), |p| format!("under {}", p.id));
    Ok(Change::from_docs([doc], format!("{}: now {place}", item.id)))
}
