//! How an item is shown: one line with its status, badges and labels. The command line and the
//! terminal UI both use it, so an item looks the same everywhere.

use jiff::civil::Date;

use crate::{
    NAME,
    format::ids::Ids,
    format::item::{Handle, ItemId, Status},
    format::units::WorkWeek,
    format::wait::{Wait, WaitKind},
    history::Mention,
    plan::shown::View,
    plan::teamwork::{Around, Level},
    plan::waiting::Waiting,
    plan::work::{AskedOnBranches, OnBranches, Ready},
    plan::{HandedOn, HasBy, Item, Plan},
    show::style::{Line, Style},
    text,
};

/// Green is under way, and what's over is gray. Neither is yellow, which is for warnings.
pub(crate) fn status_mark(status: Status) -> (&'static str, Style) {
    match status {
        Status::Todo => ("○", Style::PLAIN),
        Status::InProgress => ("◐", Style::UNDER_WAY),
        Status::HandedOff => ("◑", Style::UNDER_WAY),
        Status::Done => ("●", Style::DIM),
        Status::Dropped => ("✕", Style::DROPPED),
    }
}

/// Work left against total: the item's own estimate, or its children's roll-up.
pub(crate) fn estimate_badge(plan: &Plan, item: &Item) -> Option<Line> {
    if let Some(sum) = plan.rollup(item).filter(|r| r.estimated > 0) {
        let mut text = format!("{}/{}", plan.week.show(sum.left), plan.week.show(sum.total));
        if sum.unestimated > 0 {
            text += &format!(" +{}?", sum.unestimated);
        }
        if sum.decisions > 0 {
            text += &format!(" · {}", text::count(sum.decisions, "decision"));
        }
        if let Some(own) = &item.estimate {
            text += &format!(" (first guess {})", own.raw_total);
        }
        return Some(Line::styled(
            if sum.left > sum.total { Style::WRONG } else { Style::DIM },
            text,
        ));
    }
    let estimate = item.estimate.as_ref()?;
    if item.status == Status::Done {
        return Some(Line::dim(&estimate.raw_total));
    }
    let text = format!(
        "{}/{}",
        plan.week.show(estimate.left(item.status, &plan.week)),
        estimate.raw_total
    );
    Some(if estimate.over(&plan.week) {
        Line::styled(Style::WRONG, text + " over")
    } else {
        Line::dim(text)
    })
}

/// How much to say about when an item is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Due {
    /// And, if that's inherited, from what.
    Whole,
    NoSource,
    /// The date in fewer letters, without the year when it's this one.
    Short,
}

fn due_badge(plan: &Plan, item: &Item, how: Due) -> Option<Line> {
    let day = |due: Date| match how {
        Due::Short if due.year() == plan.today.year() => due.strftime("%b %-d").to_string(),
        Due::Short => due.strftime("%b %-d %Y").to_string(),
        _ => due.to_string(),
    };
    if plan.is_overdue(item) {
        let (due, source) = plan.effective_due(item)?;
        let note = if source.row == item.row || how != Due::Whole {
            String::new()
        } else {
            format!(" from {}", source.id)
        };
        return Some(Line::styled(Style::WRONG, format!("overdue {}{note}", day(due))));
    }
    item.due
        .filter(|_| item.is_open())
        // Past, and yet not overdue: it's on hold.
        .map(|due| {
            Line::dim(format!(
                "{} {}",
                if due < plan.today { "was due" } else { "due" },
                day(due)
            ))
        })
}

/// The status mark, id and title, styled by status.
pub fn head(item: &Item) -> Line {
    let (mark, style) = status_mark(item.status);
    Line::styled(style, format!("{mark} {}  {}", item.id, item.shown()))
}

fn handles<T: AsRef<str>>(who: impl IntoIterator<Item = T>, with: &str) -> String {
    text::join(who.into_iter().map(|h| format!("@{}", h.as_ref())), with)
}

/// Who is doing it, or, if no one is assigned, who answers for it.
fn people_badge(item: &Item) -> Option<Line> {
    let who = if item.assignees.is_empty() {
        item.owner.as_slice()
    } else {
        &item.assignees
    };
    (!who.is_empty()).then(|| Line::styled(Style::PERSON, handles(who.iter().map(|h| h.as_str()), " ")))
}

/// An item by its id, with its title if it's there: `T00004 Download queue`.
pub fn named(plan: &Plan, id: &ItemId) -> String {
    plan.get(id)
        .map_or_else(|| id.to_string(), |i| format!("{id} {}", i.shown()))
}

/// Everyone an item involves, as plain text, for `show` and the item screen.
pub fn people_line(item: &Item) -> String {
    let mut parts = Vec::new();
    parts.extend(item.owner.as_ref().map(|o| format!("owner {o}")));
    let listed = |what: &str, who: &[crate::format::item::Handle]| {
        (!who.is_empty()).then(|| format!("{what} {}", text::join(who, ", ")))
    };
    parts.extend(listed("assigned", &item.assignees));
    parts.extend(listed("watched by", &item.watchers));
    if !item.mentions.is_empty() {
        parts.push(format!(
            "mentions {}",
            handles(item.mentions.iter().map(|h| h.as_str()), ", ")
        ));
    }
    parts.join("; ")
}

/// The teams that have an item, and what says so if it isn't the item, as plain text.
pub fn teams_line(plan: &Plan, item: &Item) -> String {
    let has = plan.teams_of(item);
    let from = match has.by {
        HasBy::Itself | HasBy::Nothing => String::new(),
        HasBy::Above(above) => format!(" (from {})", above.id),
        HasBy::Assignees => " (from who it's assigned to)".to_owned(),
    };
    let teams = text::join(has.teams.iter().map(|t| &t.name), ", ");
    if teams.is_empty() { teams } else { teams + &from }
}

/// What's said of an item after its title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    /// One a caller adds.
    Mark,
    Kind,
    State,
    Impact,
    Estimate,
    Due,
    People,
    Labels,
}

/// Each badge, in the order they're shown.
fn badges(plan: &Plan, item: &Item, skip: &[Badge]) -> Vec<(Badge, Line)> {
    let mut out = Vec::new();
    let mut add = |badge, line: &dyn Fn() -> Option<Line>| {
        if !skip.contains(&badge) {
            out.extend(line().map(|l| (badge, l)));
        }
    };
    add(Badge::Kind, &|| {
        item.is_decision().then(|| Line::styled(Style::DECISION, "decision"))
    });
    add(Badge::State, &|| {
        let waiting = plan.waiting(item);
        let waits = waiting.iter().map(|w| plan.told_briefly(w, item));
        let is_late = waiting.iter().any(|w| plan.is_late(w.wait));
        if item.status != Status::Todo {
            let text = format!("waiting for {}", text::join(waits, ", "));
            let on_branch = || plan.handed_on_branch(item).map(|on| Line::dim(handed_on(on)));
            return (!waiting.is_empty()).then(|| held(is_late, text)).or_else(on_branch);
        }
        let blockers = plan.blockers(item).into_iter().map(|b| b.id.to_string());
        let all: Vec<String> = blockers.chain(waits).collect();
        if !all.is_empty() {
            let text = format!("blocked by {}", text::join(all, ", "));
            return Some(held(is_late, text));
        }
        match plan.started_on(item) {
            [] => {
                let ready = plan.is_ready(item).then(|| Line::styled(Style::READY, "ready"));
                match (ready, maybe_started_on(plan, item)) {
                    (Some(ready), Some(maybe)) => Some(ready.and("  ").join(maybe)),
                    (ready, maybe) => ready.or(maybe),
                }
            }
            on => Some(started_on(plan, item, on)),
        }
    });
    add(Badge::Impact, &|| item.impact.map(|i| Line::dim(format!("impact {i}"))));
    add(Badge::Estimate, &|| estimate_badge(plan, item));
    add(Badge::Due, &|| due_badge(plan, item, Due::Whole));
    add(Badge::People, &|| people_badge(item));
    add(Badge::Labels, &|| {
        (!item.labels.is_empty()).then(|| Line::dim(item.labels.join(" ")))
    });
    out
}

/// The same, but of several things that stop it, only as much as leaves room for the rest.
fn brief_badges(plan: &Plan, item: &Item, skip: &[Badge]) -> Vec<(Badge, Line)> {
    let mut out = badges(plan, item, skip);
    if let Some((_, state)) = out.iter_mut().find(|(b, _)| *b == Badge::State)
        && let Some(brief) = blocked_briefly(plan, item)
    {
        *state = brief;
    }
    out
}

/// The item's id, title and badges, where what it waits for is listed further down.
pub fn heading(plan: &Plan, item: &Item, skip: &[Badge]) -> Line {
    let badges = brief_badges(plan, item, skip).into_iter();
    badges.fold(head(item), |line, (_, badge)| line.and("  ").join(badge))
}

/// The item's id, title and badges, however long.
pub fn line(plan: &Plan, item: &Item, indent: &str) -> Line {
    line_without(plan, item, indent, &[])
}

/// Why something ready is where it is in the list, if that isn't by what it is itself.
pub fn turn(ready: &Ready<'_>) -> Vec<Line> {
    let early = ready.before.map(|m| Line::dim(format!("early: {} is first", m.id)));
    let unlocks = ready.unlocks.map(|i| {
        let size = i.impact.map(|s| format!(" ({s})")).unwrap_or_default();
        Line::dim(format!("unlocks {}{size}", i.id))
    });
    early.into_iter().chain(unlocks).collect()
}

/// That work on an item is on branches, and the plan here doesn't have it yet.
pub fn started_on(plan: &Plan, item: &Item, branches: &[String]) -> Line {
    let handed = plan.handed_on_branch(item).map(|on| match branches {
        [_] => format!(", handed to {}", text::join(&on.to, ", ")),
        _ => format!(", {}", handed_on(on)),
    });
    let by = match plan.started_by(item) {
        by if by.is_empty() || handed.is_some() || by == item.assignees => String::new(),
        by => format!(" by {}", text::join(by, ", ")),
    };
    Line::dim(format!(
        "started on {}{by}{}",
        text::join(branches, ", "),
        handed.unwrap_or_default()
    ))
}

/// That branches say an item was started, though they may be anyone's. Only the first, as a stranger can make any number.
fn maybe_started_on(plan: &Plan, item: &Item) -> Option<Line> {
    let (first, others) = plan.maybe_started_on(item).split_first()?;
    let more = match others.len() {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    Some(Line::dim(format!("maybe started on {first}{more}")))
}

/// What heads the questions that only branches ask, and what goes after it.
pub fn asked_heading(asked: &AskedOnBranches) -> (&'static str, String) {
    let fetched = asked.fetched.map(|day| format!(", as of the last fetch, {day}"));
    let unread = match asked.branches_not_read {
        0 => String::new(),
        1 => ", without 1 branch that wasn't read".to_owned(),
        n => format!(", without {n} branches that weren't read"),
    };
    let more = format!(" ({}){}{unread}", asked.questions.len(), fetched.unwrap_or_default());
    ("Asked on branches only", more)
}

/// An item that only branches have.
pub fn elsewhere(it: &OnBranches) -> Line {
    let mut who: Vec<&Handle> = it.item.owner.iter().chain(&it.item.assignees).collect();
    who.dedup();
    let who: String = who.iter().map(|who| format!("  @{who}")).collect();
    let more = match it.branches.len() {
        0 | 1 => String::new(),
        n => format!(" and {} more", n - 1),
    };
    let on = it.branches.first().map(String::as_str).unwrap_or_default();
    let row = Line::plain(format!("{}  {}{who}  ", it.id, it.item.title));
    row.with(Style::DIM, format!("on {on}{more}"))
}

fn handed_on(on: &HandedOn) -> String {
    format!("handed to {} on {}", text::join(&on.to, ", "), on.branch)
}

/// `line`, but for some badges.
pub fn line_without(plan: &Plan, item: &Item, indent: &str, skip: &[Badge]) -> Line {
    let mut out = Line::plain(indent).join(head(item));
    for (_, badge) in badges(plan, item, skip) {
        out = out.and("  ").join(badge);
    }
    out
}

/// A title is cut to this before anything beside it is left out.
const MIN_TITLE: usize = 30;
/// Columns a list needs before there's room for where each item sits.
const SIDE_FROM: usize = 100;
const GAP: usize = 2;

/// What goes in a row besides the item itself.
#[derive(Debug, Default)]
pub struct Beside<'a> {
    /// More badges, shown first and kept.
    pub marks: Vec<Line>,
    /// Such as where the item sits: a column of its own at the right, when there's room for one.
    pub side: Option<Line>,
    pub skip: &'a [Badge],
    /// Don't show the id as a link. For a view that's all items: every row opens there, so marking each says nothing.
    pub plain: bool,
}

/// `line` in exactly the room there is, so that one long title never hides what's beside it: the title
/// is cut first; then labels, who, the impact, and the estimate are left out, in that order; when it's due always
/// stays.
pub fn fitted(plan: &Plan, item: &Item, width: usize, beside: Beside<'_>) -> Line {
    let side_width = if beside.side.is_some() && width >= SIDE_FROM {
        (width / 3).min(44)
    } else {
        0
    };
    let room = if side_width > 0 {
        width.saturating_sub(side_width + GAP)
    } else {
        width
    };
    let (mark, style) = status_mark(item.status);
    let id_style = if beside.plain { style } else { style.linked() };
    let lead = Line::styled(style, format!("{mark} "))
        .with(id_style, item.id.to_string())
        .with(style, "  ");
    let lead_width = lead.width();
    let mut parts: Vec<(Badge, Line)> = beside.marks.into_iter().map(|m| (Badge::Mark, m)).collect();
    parts.extend(brief_badges(plan, item, beside.skip));
    let rest = |parts: &[(Badge, Line)]| parts.iter().map(|(_, p)| GAP + p.width()).sum::<usize>();
    let title = text::width(&item.shown());
    let least = lead_width + title.min(MIN_TITLE);
    for shorter in [
        Shorter::Drop(Badge::Labels),
        Shorter::Due(Due::NoSource),
        Shorter::Drop(Badge::People),
        Shorter::Drop(Badge::Impact),
        Shorter::Drop(Badge::Estimate),
        Shorter::Due(Due::Short),
        Shorter::State,
    ] {
        if least + rest(&parts) <= room {
            break;
        }
        match shorter {
            Shorter::Drop(badge) => parts.retain(|(b, _)| *b != badge),
            Shorter::Due(how) => {
                if let (Some((_, due)), Some(new)) = (
                    parts.iter_mut().find(|(b, _)| *b == Badge::Due),
                    due_badge(plan, item, how),
                ) {
                    *due = new;
                }
            }
            Shorter::State => {
                let state = parts.iter_mut().find(|(b, l)| *b == Badge::State && l.width() > 0);
                if let Some((_, state)) = state {
                    let late = plan.waiting(item).iter().any(|w| plan.is_late(w.wait));
                    *state = match (item.status, late) {
                        _ if plan.is_ready(item) => continue,
                        (Status::Todo, _) if !plan.is_blocked(item) => Line::styled(Style::UNDER_WAY, "branch"),
                        (_, true) => Line::styled(Style::WRONG, "late"),
                        (Status::Todo, _) => Line::styled(Style::STOPPED, "blocked"),
                        _ => Line::styled(Style::STOPPED, "waiting"),
                    };
                }
            }
        }
    }
    let title = Line::styled(style, item.shown()).fit(room.saturating_sub(lead_width + rest(&parts)).max(8));
    let mut out = lead.join(title);
    for (_, part) in parts {
        out = out.and(" ".repeat(GAP)).join(part);
    }
    match beside.side.filter(|_| side_width > 0) {
        Some(side) => out.pad(room).and(" ".repeat(GAP)).join(side.fit(side_width)),
        None => out,
    }
}

/// Ids named where several things stop an item.
const NAMED: usize = 3;

/// What stops an item, for a row that has other things to say: of several, the first few items by id, and how many there
/// are of whatever else. None if that's no shorter.
fn blocked_briefly(plan: &Plan, item: &Item) -> Option<Line> {
    let waiting = plan.waiting(item);
    let is_todo = item.status == Status::Todo;
    let ids: Vec<String> = if is_todo {
        plan.blockers(item).into_iter().map(|b| b.id.to_string()).collect()
    } else {
        Vec::new()
    };
    if ids.len() + waiting.len() < 2 || (waiting.is_empty() && ids.len() <= NAMED) {
        return None;
    }
    let mut said: Vec<String> = ids.iter().take(NAMED).cloned().collect();
    if ids.len() > NAMED {
        said.push(format!("{} more", ids.len() - NAMED));
    }
    let count = |kind: Option<WaitKind>| waiting.iter().filter(|w| w.wait.kind() == kind).count();
    for (kind, word) in [
        (Some(WaitKind::Link), "link"),
        (Some(WaitKind::Event), "event"),
        (Some(WaitKind::Hold), "hold"),
        (None, "unreadable entry"),
    ] {
        match count(kind) {
            0 => {}
            n if kind.is_none() && n > 1 => said.push(format!("{n} unreadable entries")),
            n => said.push(text::count(n, word)),
        }
    }
    let late = waiting.iter().filter(|w| plan.is_late(w.wait)).count();
    let late_too = if late > 0 {
        format!(" ({late} late)")
    } else {
        String::new()
    };
    let how = if is_todo { "blocked by" } else { "waiting for" };
    Some(held(late > 0, format!("{how} {}{late_too}", text::join(said, ", "))))
}

/// A way to make a row shorter.
enum Shorter {
    Drop(Badge),
    Due(Due),
    /// What stops it, or the branch it's on, in a word.
    State,
}

/// The working days from `start` to `end`, counting both.
fn days_taken(week: &WorkWeek, start: Date, end: Date) -> i64 {
    week.days_until(start, end) + i64::from(week.is_worked(start))
}

/// When the item started and finished, and how many working days that took.
pub fn dates(week: &WorkWeek, item: &Item) -> String {
    let mut parts = Vec::new();
    parts.extend(item.started.map(|d| format!("started {d}")));
    parts.extend(item.finished.map(|d| format!("finished {d}")));
    if let (Some(start), Some(end)) = (item.started, item.finished)
        && end >= start
    {
        let days = days_taken(week, start, end);
        parts.push(format!("took {days} working day{}", if days == 1 { "" } else { "s" }));
    }
    parts.join(", ")
}

/// A commit that mentions an item, as plain text.
pub fn mention_line(m: &Mention, dated: bool) -> String {
    let gone: Vec<&str> = m
        .as_of
        .iter()
        .filter(|a| a.sha.is_none())
        .map(|a| a.commit.as_str())
        .collect();
    let said = m.trailer.as_ref().map(|t| match gone.as_slice() {
        [] => t.clone(),
        gone => format!("{t} as of {}, not in this history", gone.join(", ")),
    });
    let how = match (said, m.verified) {
        (Some(said), true) => format!("{said}, verified as of: "),
        (None, true) => "Verified as of: ".to_owned(),
        (Some(said), false) => format!("{said}: "),
        (None, false) => String::new(),
    };
    let date = if dated { format!("{}  ", m.date) } else { String::new() };
    format!("{}  {date}{how}{}", m.short, m.subject)
}

/// T00001, T00003–T00007: runs of consecutive ids collapsed, and only the first few runs, so a big
/// sweep fits on a line.
pub fn id_ranges<'i>(ids: &Ids, these: impl IntoIterator<Item = &'i ItemId>) -> String {
    const SHOWN: usize = 6;
    let mut numbers: Vec<u64> = these.into_iter().filter_map(|i| ids.number(i)).collect();
    numbers.sort_unstable();
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for n in &numbers {
        match runs.last_mut() {
            Some((_, end)) if *end + 1 == *n => *end = *n,
            _ => runs.push((*n, *n)),
        }
    }
    // One more takes no more room than saying so.
    let shown = if runs.len() == SHOWN + 1 { SHOWN + 1 } else { SHOWN };
    let one = |(start, end): &(u64, u64)| {
        if start == end {
            ids.format(*start).to_string()
        } else {
            format!("{}–{}", ids.format(*start), ids.format(*end))
        }
    };
    let text = text::join(runs.iter().take(shown).map(one), ", ");
    let rest: u64 = runs.iter().skip(shown).map(|(start, end)| end - start + 1).sum();
    if rest > 0 {
        format!("{text} and {rest} more")
    } else {
        text
    }
}

/// What says that something is waited for, which is a warning once it's late.
fn held(is_late: bool, said: String) -> Line {
    Line::styled(if is_late { Style::WRONG } else { Style::STOPPED }, said)
}

/// A wait where the item it's on is said apart: a warning when someone should look at it again.
pub fn waited(plan: &Plan, wait: &Wait) -> Line {
    let late = if plan.is_late(wait) { "late " } else { "" };
    let style = match wait {
        _ if plan.is_late(wait) => Style::WRONG,
        _ if plan.wants_a_look(wait) => Style::WARNING,
        _ => Style::PLAIN,
    };
    Line::styled(style, format!("{late}{}", plan.said(wait)))
}

/// One thing that an item waits for, which isn't an item.
pub fn waiting(plan: &Plan, waiting: &Waiting<'_>, item: &Item) -> Line {
    let line = held(plan.is_late(waiting.wait), plan.told(waiting, item));
    match waiting.wait {
        // Here there's room to say where it is.
        Wait::Link { url, .. } if plan.config.sites.short(url).is_some() => line.with(Style::DIM, format!("  {url}")),
        _ => line,
    }
}

/// How much waits for something, to go after it.
pub fn holds_up(n: usize) -> Line {
    if n == 0 {
        Line::default()
    } else {
        Line::plain("  ").with(Style::WARNING, format!("holds up {}", text::count(n, "item")))
    }
}

/// Each of these, to go after an item.
pub fn after(marks: Vec<Line>) -> Line {
    marks
        .into_iter()
        .fold(Line::default(), |out, mark| out.and("  ").join(mark))
}

/// Who did something, to go after it.
pub(crate) fn credits(handles: &[String]) -> Line {
    let by = text::join(handles.iter().map(|h| format!("@{h}")), " ");
    if by.is_empty() {
        Line::default()
    } else {
        Line::plain("  ").with(Style::PERSON, by)
    }
}

/// That someone chose which teams are shown.
pub fn chosen(view: &View<'_>) -> Option<Line> {
    let chosen = &view.chosen;
    (!chosen.is_empty()).then(|| Line::dim(format!("by `{NAME} teams show`: {chosen}")))
}

/// How much there is at the levels that aren't shown.
pub fn around(around: &Around) -> Vec<Line> {
    let mut out = Vec::new();
    let mut part = |title: &str, levels: &[Level], said: &dyn Fn(&Level) -> Line| {
        if !levels.is_empty() {
            out.extend([Line::default(), Line::styled(Style::BOLD, title)]);
        }
        out.extend(levels.iter().map(|level| {
            let row = Line::plain("    ").with(Style::BOLD, &level.team).and("  ");
            row.join(said(level))
        }));
    };
    let untaken = |level: &Level| Line::styled(Style::WARNING, format!("{} untaken", level.untaken));
    part("Below", &around.below, &|level| {
        let open = Line::plain(format!("{} open", level.open));
        if level.untaken == 0 {
            open
        } else {
            open.and(", ").join(untaken(level))
        }
    });
    part("Above", &around.above, &untaken);
    out
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn working_days_count_both_ends() {
        let taken = |start, end| days_taken(&WorkWeek::default(), start, end);
        assert_eq!(taken(date(2026, 12, 18), date(2026, 12, 21)), 2); // Friday to Monday
        assert_eq!(taken(date(2026, 12, 19), date(2026, 12, 20)), 0);
        assert_eq!(taken(date(2026, 12, 14), date(2026, 12, 27)), 10);
    }

    #[test]
    fn runs_of_ids_are_collapsed() {
        let ids = Ids::new("T");
        let these: Vec<ItemId> = [1, 3, 4, 5, 9].map(|n| ids.format(n)).to_vec();
        assert_eq!(id_ranges(&ids, &these), "T00001, T00003–T00005, T00009");
        let apart: Vec<ItemId> = (0..8).map(|n| ids.format(n * 2)).collect();
        assert!(id_ranges(&ids, &apart).ends_with("T0000A and 2 more"));
    }
}
