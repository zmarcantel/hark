//! A standup, as a page to read.

use super::{
    page::{Page, Row},
    render::{self, Badge, line, line_without, started_on, turn},
    style::{Line, Style},
};
use crate::{
    NAME,
    format::item::{ItemId, Status},
    history::handoffs::Handed,
    history::standup::{OfTeam, Promise, Standup},
    plan::teamwork::Untaken,
    plan::{Item, Plan, schedule},
    text,
};

/// How much of it to show.
#[derive(Debug, Clone, Copy)]
pub struct Shown {
    /// Of each section.
    pub most: usize,
    /// Of each team, where it's for many.
    pub of_each_team: usize,
    /// Of decisions that nobody has, in one person's.
    pub unowned: usize,
}

impl Shown {
    pub const ALL: Shown = Shown {
        most: usize::MAX,
        of_each_team: usize::MAX,
        unowned: usize::MAX,
    };
}

/// `note`: something to say first, such as why it's everyone's.
pub fn page(plan: &Plan, s: &Standup<'_>, shown: Shown, note: Option<&str>) -> Page {
    let mut out = Page::default();
    let cap = shown.most;
    let person = s.who.as_ref().and_then(|w| plan.people.as_ref()?.get(w));
    let has_teams = plan.teams.as_ref().is_some_and(|t| !t.is_empty());
    let whose = match (person, &s.teams) {
        (Some(p), _) => p.label(),
        (None, Some(of)) => of.view.said(),
        (None, None) if has_teams => "everyone".to_owned(),
        (None, None) => "the team".to_owned(),
    };
    out.title(format!("Standup for {whose}"), format!(", since {}", s.since_words()));
    if let Some(of) = &s.teams {
        out.extend(render::chosen(&of.view));
    }
    out.extend(note.map(Line::dim));
    say_changed(&mut out, s, cap);

    let progress = |item: &Item| under_way(plan, s, item);
    let plain = |items: &[&Item]| -> Vec<Row> { items.iter().map(|i| Row::of(i, line(plan, i, "    "))).collect() };
    let blocked: Vec<&Item> = s.blocked.iter().map(|(i, _)| *i).collect();
    let mut sections: Vec<(&str, Vec<Row>)> = Vec::new();
    if !s.handed.is_empty() {
        let row = |(i, how): &(&Item, Handed)| Row::of(i, line(plan, i, "    ").join(how.line()));
        sections.push(("Handed to you", s.handed.iter().map(row).collect()));
    }
    let is_deep = s.teams.as_ref().is_some_and(|of| of.view.is_deep());
    if !is_deep {
        sections.push(("In progress", s.in_progress.iter().map(|i| progress(i)).collect()));
    }
    if !s.merged.is_empty() {
        let row = |(i, branch): &(&Item, &str)| {
            let merged = Line::plain("  ").with(Style::WARNING, format!("{branch} merged"));
            Row::of(i, line(plan, i, "    ").join(merged))
        };
        sections.push(("Merged, not done?", s.merged.iter().map(row).collect()));
    }
    if !is_deep {
        sections.push(("Blocked", plain(&blocked))); // the line itself says on what
    }
    let owed = |(i, n): &(&Item, usize)| {
        let free = plan.answering(i).is_none() && plan.doing(i).is_empty();
        let free = if free { Line::dim("  no owner") } else { Line::default() };
        Row::of(i, line(plan, i, "    ").join(free).join(render::holds_up(*n)))
    };
    sections.push(("Decisions owed", s.decisions.iter().map(owed).collect()));
    let dated = |p: &Promise<'_>| {
        let row = line_without(plan, p.item, "    ", &[Badge::State]);
        Row::of(p.item, row.join(met(plan, p)))
    };
    if let Some(of) = &s.teams {
        if is_deep {
            // Each team has its own of the rest. What holds their work and is none of theirs is told of besides.
            let also = s.late().filter(|p| !plan.is_of(p.item, &of.view.teams));
            let also: Vec<Row> = also.map(dated).collect();
            if !also.is_empty() {
                sections.push(("Also late", also));
            }
            say_teams(&mut out, plan, s, &of.each, shown.of_each_team, &dated);
        } else {
            let row = |u: &Untaken<'_>| {
                let age = age(u.days(plan));
                Row::of(u.item, line(plan, u.item, "    ").and("  ").with(Style::DIM, age))
            };
            sections.push(("Untaken", of.untaken.iter().map(row).collect()));
        }
    }
    if !is_deep && !s.due.is_empty() {
        sections.push(("Due", s.due.iter().map(dated).collect()));
    }
    if !s.look_again.is_empty() {
        sections.push(("To look at again", plain(&s.look_again)));
    }
    let up_next = s
        .up_next
        .iter()
        .map(|r| Row::of(r.item, line(plan, r.item, "    ").join(render::after(turn(r)))));
    sections.push(("Up next", up_next.collect()));
    for (heading, rows) in sections {
        let rest = if heading == "Due" {
            format!(" (likely dates are for {})", schedule::workers(plan))
        } else {
            String::new()
        };
        out.heading(heading, rest);
        if rows.is_empty() {
            out.dim("    nothing");
        }
        // A large team has many that nobody has: those that hold up most, unless more are asked for.
        let cap = if heading == "Decisions owed" && s.who.is_some() {
            cap.min((s.decisions.len() - s.nobodys).saturating_add(shown.unowned))
        } else {
            cap
        };
        let all = rows.len();
        out.extend(rows.into_iter().take(cap));
        say_more(&mut out, all, cap);
        if let Some(asked) = s.asked.as_ref().filter(|_| heading == "Decisions owed") {
            let (heading, rest) = render::asked_heading(asked);
            out.heading(heading, rest);
            out.extend(
                asked
                    .questions
                    .iter()
                    .take(shown.most)
                    .map(|q| Line::plain("    ").join(render::elsewhere(q))),
            );
            say_more(&mut out, asked.questions.len(), shown.most);
        }
    }
    if let Some(of) = &s.teams {
        out.extend(render::around(&of.around));
    }
    out
}

fn age(days: Option<i64>) -> String {
    match days.and_then(|d| usize::try_from(d).ok()) {
        None => "new".to_owned(),
        Some(0) => "since today".to_owned(),
        Some(days) => format!("for {}", text::count(days, "day")),
    }
}

fn say_more(out: &mut Page, all: usize, cap: usize) {
    if all > cap {
        out.dim(format!(
            "    and {} more: {NAME} standup --all, -n N for more, or narrow it with --where",
            all - cap
        ));
    }
}

fn say_changed(out: &mut Page, s: &Standup<'_>, cap: usize) {
    out.heading("Changed", "");
    let report = match &s.changed {
        Err(why) => return out.dim(format!("    {why}")),
        Ok(report) if report.changes.is_empty() && report.other.is_empty() => return out.dim("    nothing"),
        Ok(report) => report,
    };
    for change in report.changes.iter().take(cap) {
        let head = format!("    {:<12} {}  {}", change.change.words(), change.id, change.title);
        let row = Line::plain(head).join(render::credits(&change.credits));
        out.push(Row::about(ItemId::from(change.id.as_str()), row));
    }
    say_more(out, report.changes.len(), cap);
    if !report.other.is_empty() {
        out.dim(format!("    and {}", text::count(report.other.len(), "other commit")));
    }
}

/// One that's in progress, here or on a branch.
fn under_way(plan: &Plan, s: &Standup<'_>, item: &Item) -> Row {
    let stale = if let Some(held) = s.on_hold.get(&item.id) {
        Line::plain("  ").with(Style::WRONG, format!("begun though {held} is on hold"))
    } else if s.stale.contains(&item.id) {
        Line::plain("  ").with(Style::WRONG, "stale")
    } else {
        Line::default()
    };
    let how = match s.branches.get(&item.id) {
        Some(on) if item.status == Status::Todo => stale.and("  ").join(started_on(plan, item, on)),
        Some(on) => stale.and("  ").with(Style::DIM, format!("on {}", on.join(", "))),
        None => stale,
    };
    // One that only a branch has started is ready by the plan here, which isn't to be said of it.
    let skip: &[Badge] = if item.status == Status::Todo {
        &[Badge::State]
    } else {
        &[]
    };
    Row::of(item, line_without(plan, item, "    ", skip).join(how))
}

/// Whether a date will be met.
fn met(plan: &Plan, p: &Promise<'_>) -> Line {
    match p.done_by {
        // The line itself says so.
        Some(day) if plan.is_overdue(p.item) => Line::plain("  ").with(Style::DIM, format!("likely done {day}")),
        Some(day) if p.at_risk => Line::plain("  ").with(Style::WRONG, {
            let why = if p.late_for.is_empty() {
                String::new()
            } else {
                format!(", for {}", schedule::whose_days(&p.late_for))
            };
            format!("at risk: likely done {day}{why}")
        }),
        Some(day) => Line::plain("  ").with(Style::DIM, format!("on track: likely done {day}")),
        None => {
            let style = if p.at_risk { Style::WRONG } else { Style::DIM };
            let why = p.held_by.map(|on| format!(": {}", plan.with_no_day(on)));
            Line::plain("  ").with(style, format!("no likely date{}", why.unwrap_or_default()))
        }
    }
}

/// What each of many teams has: what's late, then what's blocked, then the rest.
fn say_teams(
    out: &mut Page,
    plan: &Plan,
    s: &Standup<'_>,
    each: &[OfTeam<'_>],
    cap: usize,
    dated: &dyn Fn(&Promise<'_>) -> Row,
) {
    let rows = |team: &OfTeam<'_>| -> Vec<Row> {
        let late = s.late().filter(|p| team.late.iter().any(|i| i.id == p.item.id));
        let is_late = |i: &&&Item| team.late.iter().any(|l| l.id == i.id);
        let begun = team.in_progress.iter().filter(|i| !is_late(i));
        let blocked = team.blocked.iter().filter(|i| !is_late(i));
        late.map(dated)
            .chain(blocked.map(|i| Row::of(i, line(plan, i, "    "))))
            .chain(begun.map(|i| under_way(plan, s, i)))
            .collect()
    };
    let (quiet, busy): (Vec<_>, Vec<_>) = each.iter().partition(|t| t.is_quiet());
    out.heading(
        "By team",
        format!(" (likely dates are for {})", schedule::workers(plan)),
    );
    for team in busy {
        let count = |n: usize, what: &str, style: Style| (n > 0).then(|| Line::styled(style, format!("{n} {what}")));
        let counts = [
            count(team.late.len(), "late", Style::WRONG),
            count(team.blocked.len(), "blocked", Style::WARNING),
            count(team.in_progress.len(), "in progress", Style::PLAIN),
            count(team.untaken, "untaken", Style::DIM),
        ];
        let counts = counts.into_iter().flatten().enumerate();
        let counts = counts.fold(Line::default(), |row, (n, one)| {
            row.and(if n == 0 { "  " } else { ", " }).join(one)
        });
        out.push(Line::plain("  ").with(Style::BOLD, &team.team.name).join(counts));
        let rows = rows(team);
        let all = rows.len();
        out.extend(rows.into_iter().take(cap));
        if all > cap {
            let how = format!("    and {} more: {NAME} standup --team {}", all - cap, team.team.name);
            out.dim(how);
        }
    }
    if !quiet.is_empty() {
        let names = text::join(quiet.iter().map(|t| &t.team.name), ", ");
        out.dim(format!("  Nothing under way: {names}"));
    }
}
