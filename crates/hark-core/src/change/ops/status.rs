//! How an item's status changes: starting, finishing, settling and dropping.

use super::*;
use crate::{
    format::characters::one_line,
    format::handoffs::{HANDOFFS, Handoff},
    history::worktrees::Elsewhere,
};

/// The outcomes of decisions.
pub(crate) type Answers<'a> = [(&'a Item, &'a str)];

/// Who has an item once it's started. A milestone isn't worked on itself, so nobody is given one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Taken {
    /// Whoever has it now.
    AsItIs,
    /// This one, if nobody has it: who started it.
    IfFree(Handle),
    Only(Vec<Handle>),
}

impl Taken {
    /// Who is to have it, if that's to change.
    fn of(&self, plan: &Plan, item: &Item) -> Option<Vec<String>> {
        let now: Vec<String> = match self {
            Taken::IfFree(who) if is_free(plan, item) && !plan.is_gone(who) => vec![who.to_string()],
            Taken::Only(all) if !item.is_milestone() => all.iter().map(ToString::to_string).collect(),
            _ => return None,
        };
        (!now.iter().eq(item.assignees.iter().map(|h| h.as_str()))).then_some(now)
    }
}

/// Whether starting an item would give it to whoever does.
pub(crate) fn is_free(plan: &Plan, item: &Item) -> bool {
    // One that's in progress and a team's may have someone at it who isn't said.
    item.status != Status::InProgress && plan.doing(item).is_empty() && !item.is_milestone()
}

/// Refuse to start what someone else has, or what was begun in another of the clone's worktrees: agents may all be the
/// same person to git, so who it is doesn't tell them apart, and where they work does. Going on with what's in progress
/// here already is neither. `me`: who would start it; None if nobody known, or it's not for themselves.
///
/// It holds until it's written only for whoever has the clone's `turn`.
pub(crate) fn check_free(plan: &Plan, items: &[&Item], me: Option<&Handle>) -> Result<()> {
    let mut elsewhere = None;
    for item in items.iter().filter(|i| !i.is_milestone()) {
        let taken = |why: String| EditError::Taken {
            id: item.id.clone(),
            why,
        };
        let doing = plan.doing(item);
        if let Some(me) = me
            && item.is_open()
            && !doing.is_empty()
            && !plan.is_for(item, me)
        {
            let who = text::join(doing, ", ");
            return Err(taken(match item.status {
                Status::InProgress => format!("is in progress already, by {who}"),
                Status::HandedOff => format!("was handed to {who}"),
                _ => format!("is assigned to {who}"),
            }));
        }
        if item.status == Status::InProgress {
            continue;
        }
        if elsewhere.is_none() {
            elsewhere = Some(Elsewhere::read(&plan.root).map_err(EditError::Worktrees)?);
        }
        let begun = elsewhere.as_ref().map(|e| e.begun(plan, item)).transpose();
        if let Some(begun) = begun.map_err(EditError::Worktrees)?.flatten() {
            return Err(taken(begun.to_string()));
        }
    }
    Ok(())
}

/// Refuse to start what someone else has begun where this clone can see it, and the plan here doesn't say so yet. `who`:
/// those who are to have it. The hooks don't ask this: a commit is late to be told.
pub(crate) fn check_not_begun(plan: &Plan, items: &[&Item], who: &[Handle]) -> Result<()> {
    for item in items.iter().filter(|i| !i.is_milestone()) {
        if let Some(begun) = plan.begun_by_others(item, who) {
            let by = text::join(&begun.by, ", ");
            let how = match begun.status {
                Status::Done => "was finished",
                Status::HandedOff => "was handed off",
                _ => "was started",
            };
            let by = match begun.status {
                _ if by.is_empty() => by,
                Status::HandedOff => format!(", to {by}"),
                _ => format!(" by {by}"),
            };
            let fetched = plan.fetched_on(&begun.on).filter(|_| begun.is_fetched);
            let as_of = fetched.map(|day| format!(", last fetched {day}"));
            return Err(EditError::Taken {
                id: item.id.clone(),
                why: format!("{how} on {}{by}{}", begun.on, as_of.unwrap_or_default()),
            });
        }
    }
    Ok(())
}

/// Refuse to make a branch to work on an item where starting it would be refused.
pub fn check_can_start(plan: &Plan, item: &Item) -> Result<()> {
    let me = plan.me().ok();
    check_free(plan, &[item], me.as_ref())?;
    check_not_begun(plan, &[item], me.as_slice())
}

/// Mark items done; with `cascade`, everything unfinished under them too. Refused as `Unanswered` for
/// any decision among them that still needs an outcome and has none in `answers`.
/// `on`: when it happened.
pub(crate) fn finish(
    plan: &Plan,
    items: &[&Item],
    cascade: bool,
    answers: &Answers<'_>,
    on: Option<Date>,
) -> Result<Change> {
    let mut going = Vec::new();
    for item in items {
        if cascade {
            let under = plan
                .descendants(item)
                .into_iter()
                .filter_map(|r| plan.at(r))
                .filter(|i| i.is_open());
            going.extend(under.map(|i| (i, Status::Done)));
        }
        going.push((item, Status::Done));
    }
    set_statuses(plan, &going, answers, on, &Taken::AsItIs)
}

/// Give items these statuses, together: what matters is how the plan stands afterwards, so one may be
/// finished along with what it was waiting for. `on`: when it happened, if someone says; otherwise it's
/// today. What starts or finishes is recorded as of then, and what already had is put right. `taken`: who has
/// what's put in progress.
pub(crate) fn set_statuses(
    plan: &Plan,
    wanted: &[(&Item, Status)],
    answers: &Answers<'_>,
    on: Option<Date>,
    taken: &Taken,
) -> Result<Change> {
    if let Some(day) = on.filter(|day| *day > plan.today) {
        return Err(EditError::Later(day));
    }
    let mut going: Vec<(&Item, Status)> = Vec::new();
    for (item, status) in wanted {
        if *status == Status::HandedOff {
            return Err(EditError::HandedToNobody);
        }
        if *status == Status::Dropped {
            return Err(EditError::DropWithStatus);
        }
        match going.iter_mut().find(|(i, _)| i.row == item.row) {
            Some((_, already)) => *already = *status,
            None => going.push((item, *status)),
        }
    }
    let finishing = |item: &Item| going.iter().any(|(i, s)| i.row == item.row && *s == Status::Done);
    let mut given: BTreeMap<ItemId, &str> = BTreeMap::new();
    for (item, answer) in answers {
        if !item.is_decision() || !finishing(item) {
            return Err(EditError::AnswerToNothing(item.id.clone()));
        }
        if answer.trim().is_empty() {
            return Err(EditError::EmptyAnswer(item.id.clone()));
        }
        if has_outcome(plan, item) {
            return Err(EditError::Answered(item.id.clone()));
        }
        given.insert(item.id.clone(), answer.trim());
    }
    let state = |r: &Item| {
        if r.is_decision() && r.is_open() {
            "undecided".to_owned()
        } else {
            r.status.to_string()
        }
    };
    for (item, _) in going.iter().filter(|(_, s)| *s == Status::Done) {
        let id = || item.id.clone();
        // A decision is made before the work under it.
        let under: Vec<String> = plan
            .open_children(item)
            .into_iter()
            .filter(|c| !item.is_decision() && !finishing(c))
            .map(|c| c.id.to_string())
            .collect();
        if !under.is_empty() {
            return Err(EditError::OpenBelow { id: id(), under });
        }
        let waiting = plan.blockers(item).into_iter().filter(|r| !finishing(r));
        let waiting = waiting.map(|r| format!("{} ({})", r.id, state(r)));
        let waiting: Vec<String> = waiting.chain(plan.waits(item).map(|w| plan.said(w))).collect();
        if !waiting.is_empty() {
            let many = |kind| plan.waits(item).filter(|w| w.kind() == Some(kind)).count();
            return Err(EditError::Waiting {
                id: id(),
                waiting,
                events: many(WaitKind::Event),
                links: many(WaitKind::Link),
                holds: many(WaitKind::Hold),
            });
        }
    }
    let unanswered = going.iter().filter(|(i, s)| *s == Status::Done && i.is_decision());
    let unanswered: Vec<ItemId> = unanswered
        .filter(|(i, _)| !given.contains_key(&i.id) && !has_outcome(plan, i))
        .map(|(i, _)| i.id.clone())
        .collect();
    if !unanswered.is_empty() {
        return Err(EditError::Unanswered(unanswered));
    }
    let mut change = together(
        going
            .iter()
            .map(|(i, s)| status_change(plan, i, *s, given.get(&i.id).copied(), on, taken))
            .collect::<Result<_>>()?,
    )?;
    // It may well be begun early, but by someone who knows.
    let early = going
        .iter()
        .filter(|(i, s)| *s == Status::InProgress && i.status == Status::Todo)
        .filter_map(|(item, _)| {
            let waiting = plan.blockers(item).into_iter().filter(|r| !finishing(r));
            let waiting = waiting.map(|r| format!("{} ({})", r.id, state(r)));
            let held = plan.waiting(item);
            let waiting: Vec<String> = waiting.chain(held.iter().map(|w| plan.told(w, item))).collect();
            (!waiting.is_empty()).then(|| format!("{} still waits for {}", item.id, text::join(&waiting, ", ")))
        });
    let hints: Vec<String> = change.hint.take().into_iter().chain(early).collect();
    change.hint = (!hints.is_empty()).then(|| text::join(&hints, "\n"));
    Ok(change)
}

pub(crate) fn has_outcome(plan: &Plan, decision: &Item) -> bool {
    section_of(&plan.body(decision), "Outcome").is_some_and(|o| !o.trim().is_empty())
}

/// What a decision asks, besides its title: the text before its first section.
pub fn question(plan: &Plan, decision: &Item) -> String {
    let body = plan.body(decision);
    let intro = body.split("\n## ").next().unwrap_or_default();
    let text = text::join(intro.lines().filter(|l| !l.starts_with("# ")), "\n")
        .trim()
        .to_owned();
    if text.starts_with("TODO:") { String::new() } else { text }
}

fn status_change(
    plan: &Plan,
    item: &Item,
    status: Status,
    answer: Option<&str>,
    on: Option<Date>,
    taken: &Taken,
) -> Result<Change> {
    let day = on.unwrap_or(plan.today);
    // Said again, with a day: it's the day that was wrong.
    let redated = item.status == status && on.is_some();
    let mut doc = doc_to_change(plan, item)?;
    doc.set(Entry::Status(status));
    doc.set(Entry::Duplicate(None)); // which only what's dropped is
    // Record when work started and finished, so estimates can be compared with what happened. Going
    // back clears what no longer holds; an earlier start is kept when an item is reopened.
    match status {
        Status::Todo => doc.set(Entry::Started(None)),
        Status::InProgress if item.started.is_none() || redated => doc.set(Entry::Started(Some(day))),
        _ => {}
    }
    match status {
        Status::Done if item.status == Status::Done && !redated => {}
        Status::Done => {
            if let Some(started) = item.started.filter(|s| *s > day) {
                let id = item.id.clone();
                return Err(EditError::BeforeStart { id, started, day });
            }
            doc.set(Entry::Finished(Some(day)));
        }
        _ => doc.set(Entry::Finished(None)),
    }
    if let Some(answer) = answer {
        doc.set_section("Outcome", answer, true)?;
    }
    let mut did = match status {
        Status::InProgress if redated => format!("started {day}"),
        Status::Done if redated => format!("finished {day}"),
        _ => format!("status {} → {status}", item.status),
    };
    if let Some(who) = taken.of(plan, item).filter(|_| status == Status::InProgress) {
        let named = if who.is_empty() {
            "nobody".to_owned()
        } else {
            who.join(", ")
        };
        let before = item.assignees.iter().filter(|h| !who.iter().any(|w| *w == h.as_str()));
        let before: Vec<&str> = before.map(|h| h.as_str()).collect();
        let who_now = if before.is_empty() {
            format!("assigned to {named}")
        } else {
            format!("assigned to {named}, no longer to {}", before.join(", "))
        };
        did = if item.status == status && !redated {
            who_now
        } else {
            format!("{did}, {who_now}")
        };
        doc.set(Entry::Assignees(who));
    }
    Ok(Change::from_docs([doc], format!("{}: {did}", item.id)))
}

/// What's said of a hand-off besides who has it now.
#[derive(Debug, Clone, Default)]
pub(crate) struct HandOff<'a> {
    pub why: Option<&'a str>,
    /// What the next one has to do, where it isn't what the estimate has left.
    pub remaining: Option<&'a str>,
    pub on: Option<Date>,
    /// Who hands it off, if nobody has it.
    pub by: Option<Handle>,
}

/// Give a task to whoever has the next part of it. Those who had it watch it from then on.
pub(crate) fn hand_off(plan: &Plan, item: &Item, to: &[Handle], said: &HandOff<'_>) -> Result<Change> {
    let day = said.on.unwrap_or(plan.today);
    if day > plan.today {
        return Err(EditError::Later(day));
    }
    if to.is_empty() {
        return Err(EditError::HandedToNobody);
    }
    let id = || item.id.clone();
    if item.kind != Kind::Task {
        let kind = item.kind;
        return Err(EditError::HandedKind { id: id(), kind });
    }
    let under: Vec<String> = plan.open_children(item).iter().map(|c| c.id.to_string()).collect();
    if !under.is_empty() {
        return Err(EditError::HandedAbove { id: id(), under });
    }
    let names = |all: &[Handle]| -> Vec<String> { all.iter().map(ToString::to_string).collect() };
    let now = names(to);
    let named = text::join(&now, ", ");
    let why = said
        .why
        .map(|w| one_line(w.trim()).into_owned())
        .filter(|w| !w.is_empty());
    let has = |all: &[Handle], who: &Handle| all.contains(who);
    let is_theirs = to.len() == item.assignees.len() && to.iter().all(|who| has(&item.assignees, who));
    let is_again = item.status == Status::HandedOff && is_theirs && why.is_none() && said.on.is_none();
    if is_again && said.remaining.is_none() {
        return Ok(Change {
            summary: format!("{}: handed to {named} already", item.id),
            ..Change::default()
        });
    }
    let mut doc = doc_to_change(plan, item)?;
    let mut hint = None;
    match (said.remaining, &item.estimate) {
        (Some(left), _) => {
            let new = NewEstimate::typed(None, Some(left))?;
            doc.set(Entry::Estimate(planned(plan, item, &new)?));
        }
        // Whether it's right for the next one, only they know.
        (None, Some(estimate)) => {
            let left = plan.week.show(estimate.left(Status::HandedOff, &plan.week));
            hint = Some(format!(
                "{}: its estimate has {left} left of {}; --remaining says what the next one has to do",
                item.id, estimate.raw_total
            ));
        }
        (None, None) => {}
    }
    if !is_again {
        doc.set(Entry::Status(Status::HandedOff));
        doc.set(Entry::Duplicate(None));
        doc.set(Entry::Finished(None));
        let from = if item.assignees.is_empty() {
            said.by.iter().map(ToString::to_string).collect()
        } else {
            names(&item.assignees)
        };
        let line = Handoff {
            on: day,
            from,
            to: now.clone(),
            why,
        };
        doc.append_line(HANDOFFS, &line.written())?;
        let before = item.assignees.iter().filter(|who| {
            let is_person = plan.people.as_ref().is_some_and(|p| p.contains(who)) && !plan.is_gone(who);
            is_person && !has(to, who) && !has(&item.watchers, who)
        });
        doc.set(Entry::Assignees(now));
        let watchers: Vec<String> = item.watchers.iter().chain(before).map(ToString::to_string).collect();
        if watchers.len() > item.watchers.len() {
            doc.set(Entry::Watchers(watchers));
        }
    }
    let mut change = Change::from_docs([doc], format!("{}: handed to {named}", item.id));
    change.hint = hint;
    Ok(change)
}

/// Drop an item, saying why. `along_with`: what's being dropped in the same change.
pub(crate) fn drop_item(plan: &Plan, item: &Item, reason: &str, along_with: &[&Item]) -> Result<Change> {
    let reason = reason.trim();
    check_droppable(plan, item, along_with)?;
    if reason.is_empty() {
        return Err(EditError::NoReason);
    }
    // Dropping breaks whatever names the item in its own `requires`, so say so before writing.
    let by: Vec<ItemId> = requiring(plan, item, along_with).map(|i| i.id.clone()).collect();
    if !by.is_empty() {
        return Err(EditError::Required {
            id: item.id.clone(),
            by,
        });
    }
    let doc = dropped(plan, item, reason)?;
    Ok(Change::from_docs([doc], format!("{}: dropped", item.id)))
}

/// Drop items as duplicates of another. What required them requires that one instead.
pub(crate) fn drop_duplicates(plan: &Plan, items: &[&Item], of: &Item) -> Result<Change> {
    let is_one = |id: &str| items.iter().any(|i| *i.id == *id);
    if is_one(&of.id) {
        return Err(EditError::DuplicateOfItself(of.id.clone()));
    }
    if !of.is_live() {
        return Err(EditError::DuplicateOfDropped(of.id.clone()));
    }
    let (mut docs, mut summary) = (Vec::new(), Vec::new());
    let mut requirers: BTreeMap<Row, &Item> = BTreeMap::new();
    for item in items {
        check_droppable(plan, item, items)?;
        requirers.extend(requiring(plan, item, items).map(|i| (i.row, i)));
        let from = item.place.rsplit_once('/').map_or("", |(directory, _)| directory);
        let link = format!("[{}]({})", of.id, relative(&of.place, from));
        let mut doc = dropped(plan, item, &format!("a duplicate of {link}"))?;
        doc.set(Entry::Duplicate(Some(of.id.to_string())));
        docs.push(doc);
        summary.push(format!("{}: dropped, a duplicate of {}", item.id, of.id));
    }
    for item in requirers.into_values() {
        let mut doc = doc_to_change(plan, item)?;
        let was = doc.list(Field::Requires);
        // Whatever the original itself required of them, it doesn't any more.
        let now = was
            .into_iter()
            .map(|id| if is_one(&id) { of.id.to_string() } else { id })
            .filter(|id| *id != *item.id);
        let now = unique(now);
        summary.push(requires_now(plan, item, &now));
        set_requires(plan, &mut doc, now);
        docs.push(doc);
    }
    Ok(Change::from_docs(docs, summary.join("\n")))
}

/// Refuse to drop what's finished, dropped already, or has open work under it that stays.
fn check_droppable(plan: &Plan, item: &Item, along_with: &[&Item]) -> Result<()> {
    match item.status {
        Status::Dropped => return Err(EditError::Dropped(item.id.clone())),
        Status::Done => return Err(EditError::DropDone(item.id.clone())),
        _ => {}
    }
    let open: Vec<ItemId> = plan
        .open_children(item)
        .into_iter()
        .filter(|i| !is_among(i, along_with))
        .map(|i| i.id.clone())
        .collect();
    if open.is_empty() {
        Ok(())
    } else {
        Err(EditError::OpenChildren {
            id: item.id.clone(),
            open,
        })
    }
}

fn is_among(item: &Item, items: &[&Item]) -> bool {
    items.iter().any(|i| i.row == item.row)
}

/// What requires an item, of what isn't dropped, or about to be.
fn requiring<'p>(plan: &'p Plan, item: &Item, along_with: &[&Item]) -> impl Iterator<Item = &'p Item> {
    plan.required_by(item)
        .filter(|i| i.is_live() && !is_among(i, along_with))
}

/// The item's file, dropped today for this reason.
fn dropped(plan: &Plan, item: &Item, reason: &str) -> Result<Doc> {
    let mut doc = doc_to_change(plan, item)?;
    doc.set(Entry::Status(Status::Dropped));
    doc.append_to_section("Notes", &format!("Dropped on {}: {reason}", plan.today), true)?;
    Ok(doc)
}
