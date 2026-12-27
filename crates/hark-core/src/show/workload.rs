//! How much work each person and team has, as lines to read.

use jiff::civil::Date;

use crate::{
    NAME,
    plan::{
        Plan,
        workload::{Load, OfPerson, Part, Work, Workload},
    },
    show::style::{Line, Style},
    text,
};

/// What each team has, then each person; who has nothing is told of at the end.
pub fn lines(plan: &Plan, all: &Workload) -> Vec<Line> {
    if let Some(deep) = &all.deep {
        return by_team(plan, all, deep);
    }
    let mut out = Vec::new();
    let mut block = |head: Line, work: &Work| {
        if !out.is_empty() {
            out.push(Line::default());
        }
        out.push(head);
        out.extend(work.by_milestone.iter().map(|part| under(plan, part)));
    };
    let named = |name: &str, load: &Load| Line::styled(Style::BOLD, name).and(format!("  {}", said(plan, load)));
    for team in &all.teams {
        block(
            named(&team.team, &team.work.load).join(untaken(plan, &team.untaken)),
            &team.work,
        );
    }
    for person in all.people.iter().filter(|p| p.work.load.items > 0) {
        let who = match person.name.as_str() {
            "" => person.handle.clone(),
            name => format!("{name} ({})", person.handle),
        };
        block(named(&who, &person.work.load).join(leaving(plan, person)), &person.work);
    }
    if let Some(work) = all.nobodys.as_ref().filter(|w| w.load.items > 0) {
        let head = Line::styled(Style::WARNING.strong(), "Nobody");
        block(head.and(format!("  {}", said(plan, &work.load))), work);
    }
    let idle = all.people.iter().filter(|p| p.work.load.items == 0);
    let idle = idle.map(|p| match p.left {
        Some(day) => format!("{} ({} after {day})", p.handle, leaves(plan, day)),
        None => p.handle.clone(),
    });
    let idle = text::join(idle, ", ");
    if !idle.is_empty() {
        out.push(Line::default());
        out.push(Line::plain("Nothing open: ").with(Style::PERSON, idle));
    }
    if !all.below.is_empty() {
        out.extend([Line::default(), Line::styled(Style::BOLD, "Below")]);
        out.extend(all.below.iter().map(|team| {
            let row = Line::plain("    ").with(Style::BOLD, &team.team);
            row.and(format!("  {}", said(plan, &team.work.load)))
                .join(untaken(plan, &team.untaken))
        }));
    }
    // With one of a kind, it's what was just said.
    if all.teams.len() + all.below.len() > 1 || all.teams.is_empty() && all.people.len() > 1 {
        out.extend([
            Line::default(),
            Line::styled(Style::BOLD, "In all").and(format!("  {}", said(plan, &all.total))),
        ]);
    }
    if out.is_empty() {
        out.push(Line::dim("nothing open"));
    }
    out
}

/// Many teams: a line for each, and under it, the milestones that are likely late.
fn by_team(plan: &Plan, all: &Workload, deep: &[String]) -> Vec<Line> {
    let (busy, idle): (Vec<_>, Vec<_>) = all.teams.iter().partition(|t| t.work.load.items > 0);
    let widest = busy.iter().map(|t| text::width(&t.team)).max().unwrap_or(0);
    let mut out = Vec::new();
    for team in busy {
        let space = " ".repeat(widest - text::width(&team.team));
        let row = Line::styled(Style::BOLD, &team.team).and(format!("{space}  {}", said(plan, &team.work.load)));
        out.push(row.join(untaken(plan, &team.untaken)));
        let late = team.work.by_milestone.iter().filter(|part| part.is_late());
        out.extend(late.map(|part| under(plan, part)));
    }
    let idle = text::join(idle.iter().map(|t| &t.team), ", ");
    if !idle.is_empty() {
        out.push(Line::plain("Nothing open: ").with(Style::DIM, idle));
    }
    let total = Line::styled(Style::BOLD, "In all").and(format!("  {}", said(plan, &all.total)));
    let who = text::join(deep, ",");
    out.extend([
        Line::default(),
        total,
        Line::dim(format!(
            "Who has it: {NAME} workload --team TEAM, for {who} or any in it"
        )),
    ]);
    out
}

fn said(plan: &Plan, load: &Load) -> String {
    if load.items == 0 {
        return "nothing open".to_owned();
    }
    match load.describe(plan).as_str() {
        "" => format!("{}, with nothing left to do", text::count(load.items, "item")),
        said => said.to_owned(),
    }
}

fn leaves(plan: &Plan, day: Date) -> &'static str {
    if day < plan.today { "left" } else { "leaves" }
}

/// `leaves after 2027-01-08, before all of it is likely done`
fn leaving(plan: &Plan, person: &OfPerson) -> Line {
    let Some(day) = person.left else {
        return Line::default();
    };
    let said = format!("{} after {day}", leaves(plan, day));
    if person.runs_past_left {
        Line::plain("  ").with(Style::WARNING, format!("{said}, before all of it is likely done"))
    } else {
        Line::plain("  ").with(Style::DIM, said)
    }
}

fn untaken(plan: &Plan, load: &Load) -> Line {
    if load.items == 0 {
        return Line::default();
    }
    Line::plain("  ").with(Style::WARNING, format!("untaken: {}", said(plan, load)))
}

fn under(plan: &Plan, part: &Part) -> Line {
    let head = match &part.milestone {
        Some(id) => Line::plain(format!("    {id}  {}", part.title)),
        None => Line::plain("    ").with(Style::DIM, "no milestone"),
    };
    let due = part.due.map(|day| format!("due {day}"));
    let likely = match part.likely {
        Some(day) => format!("likely done {day}"),
        None => "no likely date".to_owned(),
    };
    let style = if part.at_risk { Style::WRONG } else { Style::DIM };
    head.and(format!("  {}  ", said(plan, &part.load)))
        .with(style, text::join(due.into_iter().chain([likely]), ", "))
}
