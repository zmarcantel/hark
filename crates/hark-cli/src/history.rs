//! The commands about git, and the pictures: since, standup, hooks and graph.

use std::{
    io::{self, IsTerminal, Read},
    path::Path,
};

use serde::Serialize;

use super::{
    CliError, Context, Outcome, Result,
    args::{
        CatchupArgs, EACH_TEAM_SHOWN, ForecastArgs, Format, GraphArgs, GraphFormat, HookAction, LIST_SHOWN, ReviewArgs,
        STANDUP_SHOWN, SinceArgs, StandupArgs, UNOWNED_SHOWN,
    },
    item_named,
    show::{after, holds_up, matching, read_query, say_around, say_chosen, shown_teams},
};
use crate::branch::say_unread;
use hark_core::{
    NAME,
    change::ops,
    config::Setting,
    format::item::Status,
    git,
    history::catchup::{self, Asked, Catchup, Moved},
    history::forecast::{self, Cause, Done, Effect, Until},
    history::handoffs::Handed,
    history::resume::{self, Resume},
    history::review,
    history::since::{self, Amount},
    history::standup::{OfTeam, Promise, Standup},
    hooks::{self, Event, Marks, Tone, Verdict},
    plan::teamwork::Untaken,
    plan::{Item, Plan, schedule, schedule::ON_UNTAKEN},
    show::graph::{CROWDED, Choice, Direction, Graph, Options, Shade, Theme},
    show::render::{Badge, line, line_without, started_on, turn},
    show::style::{Line, Style},
    storage::files,
    text,
};

pub(super) fn since(c: &mut Context, args: &SinceArgs) -> Result<Outcome> {
    let plan = c.plan()?;
    let who = args.who.as_deref().map(|w| ops::person(&plan, w)).transpose()?;
    let tags = args.tags.as_deref().or_else(|| plan.config.text(Setting::Releases));
    let report = since::since(
        &plan,
        args.start.as_deref(),
        args.until.as_deref().unwrap_or("HEAD"),
        tags,
        who.as_deref(),
    )?;
    if args.format == Format::Json {
        c.out.json(&report)?;
        return Ok(Outcome::Fine);
    }
    let amount = match args.cap.limit(LIST_SHOWN, args.format) {
        _ if args.summary => Amount::Summary,
        usize::MAX => Amount::All,
        n => Amount::Lines(n),
    };
    c.out.page(report.as_text(amount).trim_end_matches('\n'))?;
    Ok(Outcome::Fine)
}

pub(super) fn forecast(c: &mut Context, args: &ForecastArgs) -> Result<Outcome> {
    let here = c.valid_plan()?;
    let until = args.until.as_deref().map(|to| forecast::until(&here, to)).transpose()?;
    let plan: &Plan = until.as_ref().map_or(&*here, |u| &u.plan);
    let Some(item) = &args.item else {
        return forecast_all(c, &here, until.as_ref(), args);
    };
    let item = item_named(plan, item)?;
    let told = forecast::forecast(&here, item, until.as_ref(), args.since.as_deref())?;
    if args.format == Format::Json {
        c.out.json(&told)?;
        return Ok(Outcome::Fine);
    }
    c.out.line(line(plan, item, ""))?;
    let is = if let Done::Likely { .. } = &told.done {
        format!("likely done {}", told.done.words())
    } else {
        told.done.words()
    };
    c.out.line(Line::plain("    ").with(Style::BOLD, is))?;
    if told.done.is_on_untaken() {
        c.out.dim(format!("    {ON_UNTAKEN}"))?;
    }
    if !told.late_for.is_empty() {
        let whose = schedule::whose_days(&told.late_for);
        c.out
            .line(Line::plain("    ").with(Style::WRONG, format!("after it's due, for {whose}")))?;
    }
    if !told.handed_off.is_empty() {
        let is = if told.handed_off.len() == 1 { "is" } else { "are" };
        c.out.dim(format!(
            "    {} {is} handed off: this goes by what's left of the estimate, with nothing for a check that finds \
             something, or for another round",
            text::join(&told.handed_off, ", ")
        ))?;
    }
    let Some(before) = &told.before else {
        return Ok(Outcome::Fine);
    };
    let day = before.day.to_string();
    let point = if day == before.since {
        day
    } else {
        format!("{} ({day})", before.since)
    };
    let Some(was) = &before.done else {
        c.out.dim(format!("    it wasn't in the plan at {point}"))?;
        return Ok(Outcome::Fine);
    };
    let moved = match before.moved_hours.map(Effect::MovedHours) {
        Some(Effect::MovedHours(by)) if by.abs() < 0.005 => "  no change".to_owned(),
        Some(by) => format!("  now {}", forecast::effect_words(plan, by)),
        None => String::new(),
    };
    c.out
        .line(Line::plain(format!("    at {point}: {}", was.words())).and(moved))?;
    let (moved, still): (Vec<&Cause>, Vec<&Cause>) = before.causes.iter().partition(|m| m.effect.is_some());
    if !moved.is_empty() {
        c.out.heading("What moved it", "")?;
    }
    let cap = args.cap.limit(LIST_SHOWN, args.format);
    let said = |m: &Cause| m.effect.map(|e| forecast::effect_words(plan, e)).unwrap_or_default();
    let widest = moved.iter().take(cap).map(|m| text::width(&said(m))).max().unwrap_or(0);
    for cause in moved.iter().take(cap) {
        let effect = said(cause);
        let style = match cause.effect {
            Some(Effect::MovedHours(by)) if by < 0.0 => Style::DIM,
            Some(Effect::GainedDate) => Style::DIM,
            _ => Style::WARNING,
        };
        let indent = " ".repeat(4 + widest - text::width(&effect));
        let row = Line::plain(indent).with(style, effect);
        c.out.line(row.and(format!("  {}", cause.words())))?;
    }
    if moved.len() > cap {
        c.out
            .dim(format!("    and {} more: --all, or -n N", moved.len() - cap))?;
    }
    if !still.is_empty() {
        let count = text::count(still.len(), "other change");
        c.out.dim(format!(
            "    {count} to what it needs moved nothing; --format json has them"
        ))?;
    }
    Ok(Outcome::Fine)
}

/// A line for each open milestone.
fn forecast_all(c: &mut Context, here: &Plan, until: Option<&Until>, args: &ForecastArgs) -> Result<Outcome> {
    let plan = until.map_or(here, |u| &u.plan);
    let mut told = forecast::milestones(here, until, args.since.as_deref())?;
    let cap = args.cap.limit(LIST_SHOWN, args.format);
    let all = told.milestones.len();
    told.milestones.truncate(cap);
    if args.format == Format::Json {
        c.out.json(&told)?;
        return Ok(Outcome::Fine);
    }
    if told.milestones.is_empty() {
        c.out.text("no milestone is open")?;
        return Ok(Outcome::Fine);
    }
    let day = |done: &Done| match done {
        Done::Waiting { .. } | Done::Unknown => "none".to_owned(),
        said => said.words(),
    };
    let mut heads = vec!["", "Due", "Likely"];
    let point = match (&told.since, told.since_day) {
        (Some(since), Some(day)) if *since == day.to_string() => format!("At {day}"),
        (Some(since), Some(day)) => format!("At {since} ({day})"),
        _ => String::new(),
    };
    if told.since.is_some() {
        heads.extend([point.as_str(), "Moved"]);
    }
    let mut rows = vec![
        heads
            .into_iter()
            .map(|h| Line::styled(Style::DIM, h))
            .collect::<Vec<_>>(),
    ];
    for m in &told.milestones {
        let late = if m.is_late { Style::WRONG } else { Style::PLAIN };
        let due = m.due.map(|d| d.to_string()).unwrap_or_default();
        let mut row = vec![
            Line::plain(format!("{}  {}", m.id, text::fit(&m.title, TITLE_SHOWN))),
            Line::plain(due),
            Line::styled(late, day(&m.done)),
        ];
        if let Some(was) = &m.before {
            let then = was.done.as_ref().map_or_else(|| "not there".to_owned(), day);
            let effect = match was.effect(&m.done) {
                Some(Effect::MovedHours(by)) if by.abs() < 0.005 => Line::dim("no change"),
                Some(effect) => {
                    let is_good =
                        matches!(effect, Effect::GainedDate) || matches!(effect, Effect::MovedHours(by) if by < 0.0);
                    let style = if is_good { Style::DIM } else { Style::WARNING };
                    Line::styled(style, forecast::effect_words(plan, effect))
                }
                None => Line::default(),
            };
            row.extend([Line::plain(then), effect]);
        }
        let mut notes: Vec<Line> = Vec::new();
        if m.is_late {
            let whose = (!m.late_for.is_empty()).then(|| format!(", for {}", schedule::whose_days(&m.late_for)));
            notes.push(Line::styled(Style::WRONG, format!("late{}", whose.unwrap_or_default())));
        }
        if let Done::Waiting { why, .. } = &m.done {
            notes.push(Line::dim(why.as_str()));
        }
        if !m.handed_off.is_empty() {
            let count = m.handed_off.len();
            notes.push(Line::dim(format!("{count} handed off, with nothing for another round")));
        }
        row.push(
            notes
                .into_iter()
                .reduce(|one, two| one.and("; ").join(two))
                .unwrap_or_default(),
        );
        rows.push(row);
    }
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns)
        .map(|n| rows.iter().filter_map(|r| r.get(n)).map(Line::width).max().unwrap_or(0))
        .collect();
    for mut row in rows {
        while row.last().is_some_and(|cell| cell.width() == 0) {
            row.pop();
        }
        let last = row.len().saturating_sub(1);
        let cells = row.into_iter().zip(&widths).enumerate();
        let cells = cells.map(|(n, (cell, wide))| if n == last { cell } else { cell.pad(*wide) });
        c.out
            .line(cells.reduce(|one, two| one.and("  ").join(two)).unwrap_or_default())?;
    }
    let before = told.milestones.iter().filter_map(|m| m.before.as_ref()?.done.as_ref());
    if told
        .milestones
        .iter()
        .map(|m| &m.done)
        .chain(before)
        .any(Done::is_on_untaken)
    {
        c.out.dim(ON_UNTAKEN)?;
    }
    if all > cap {
        c.out.dim(format!("and {} more: --all, or -n N", all - cap))?;
    }
    Ok(Outcome::Fine)
}

/// How much of a title a table has room for.
const TITLE_SHOWN: usize = 48;

pub(super) fn catchup(c: &mut Context, args: &CatchupArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    let (who, unknown) = match &args.who {
        Some(who) => (Some(ops::person(&plan, who)?), None),
        None => match plan.me() {
            Ok(me) => (Some(me), None),
            Err(why) => (None, Some(why.to_string())),
        },
    };
    let has_teams = plan.teams.as_ref().is_some_and(|t| !t.is_empty());
    let teams = match (shown_teams(&plan, &args.teams)?, &who) {
        (Some(view), _) => Some(view.names().into_iter().map(str::to_owned).collect::<Vec<_>>()),
        (None, Some(who)) if has_teams && !args.teams.everyone => {
            Some(plan.teams_with(who).iter().map(|t| t.name.clone()).collect())
        }
        _ => None,
    };
    let milestone = args.item.as_deref().map(|id| item_named(&plan, id)).transpose()?;
    let cap = args.cap.limit(STANDUP_SHOWN, args.format);
    let alone = resume::is_alone(&plan);
    let mine = args.mine || alone && milestone.is_none();
    let full = args.cap.limit(MINE_SHOWN, args.format);
    let mine = mine.then(|| resume::resume(&plan, who.as_deref(), full));
    let told = catchup::catchup(
        &plan,
        &Asked {
            since: args.start.as_deref(),
            who: who.as_deref(),
            unknown,
            alone,
            teams,
            milestone: milestone.map(|i| &i.id),
            explain: cap.min(STANDUP_SHOWN),
        },
    );
    // Where they were can be told with no break to go by, and with no history at all.
    let (mut told, why_not) = match told {
        Ok(told) => (Some(told), None),
        Err(why) if mine.is_some() && args.start.is_none() => (None, Some(why)),
        Err(why) => return Err(why.into()),
    };
    if args.format == Format::Json {
        #[derive(Serialize)]
        struct Both {
            #[serde(skip_serializing_if = "Option::is_none")]
            mine: Option<Resume>,
            #[serde(flatten)]
            rest: Option<Catchup>,
        }
        if let Some(told) = &mut told {
            told.cut_to(cap);
        }
        if let Some(why) = &why_not {
            c.err.warning(format!("only where you were: {why}"))?;
        }
        c.out.json(&Both { mine, rest: told })?;
        return Ok(Outcome::Fine);
    }
    let is_me = who.is_none() || plan.me().is_ok_and(|me| Some(&me) == who.as_ref());
    if let Some(mine) = &mine {
        let whose = who.as_deref().filter(|_| !is_me);
        say_resumed(c, mine, whose, full, args.cap.all)?;
        if let Some(why) = &why_not {
            c.out.blank()?;
            c.out.dim(format!("Nothing more to tell: {why}"))?;
        }
    }
    let Some(told) = told.filter(|told| !(alone && mine.is_some() && told.is_empty())) else {
        return Ok(Outcome::Fine);
    };
    if mine.is_some() {
        c.out.blank()?;
    }
    c.out
        .line(Line::styled(Style::BOLD, "What happened").and(format!(" since {}", told.since.words)))?;
    let until = &told.until;
    match (until.fetched, until.days_old) {
        (Some(day), Some(days)) => c.out.line(Line::styled(
            Style::WARNING,
            format!(
                "up to {}, last fetched {day}, {days} days ago: run `git fetch` for the rest",
                until.name
            ),
        ))?,
        (Some(day), None) => c.out.dim(format!("up to {}, last fetched {day}", until.name))?,
        _ => c.out.dim(format!("up to {}", until.name))?,
    }
    let about = match (&told.milestone, &told.teams) {
        (Some(id), _) => format!("about {id} and what it needs, whoever has it"),
        (None, Some(teams)) if !teams.is_empty() => format!("about {}, and what they need", teams.join(", ")),
        (None, Some(_)) => "about what's yours, and what that needs: you're in no team".to_owned(),
        (None, None) => String::new(),
    };
    if !about.is_empty() {
        c.out.dim(about)?;
    }

    let by = |credits: &[String]| {
        let by = text::join(credits.iter().map(|h| format!("@{h}")), " ");
        if by.is_empty() {
            Line::default()
        } else {
            Line::plain("  ").with(Style::PERSON, by)
        }
    };
    let whose = match &who {
        Some(who) if !is_me => format!("{who}'s"),
        _ => "Yours".to_owned(),
    };
    let named = |id: &str, title: &str| Line::plain(format!("    {id}  {title}"));
    let yours = told.yours.iter().map(|y| {
        let head = named(&y.change.id, &y.change.title);
        let mut rows = vec![
            head.with(Style::DIM, format!("  {}", catchup::change_words(&y.change)))
                .join(by(&y.change.credits)),
        ];
        rows.extend(
            y.mentions
                .iter()
                .map(|m| Line::plain("        ").with(Style::DIM, "│ ").and(m)),
        );
        rows
    });
    let finished = told.finished.iter().map(|f| {
        let head = named(&f.change.id, &f.change.title);
        let kind = if f.change.kind == "milestone" {
            "  milestone"
        } else {
            ""
        };
        let held = if f.was_holding.is_empty() {
            String::new()
        } else {
            format!("  {} waited for it", text::join(&f.was_holding, ", "))
        };
        vec![
            head.with(Style::GOOD, kind)
                .with(Style::DIM, held)
                .join(by(&f.change.credits)),
        ]
    });
    let decided = told.decisions.iter().map(|d| {
        let outcome = if d.outcome.is_empty() {
            "it doesn't say what to"
        } else {
            &d.outcome
        };
        vec![
            named(&d.id, &d.title).join(by(&d.credits)),
            Line::plain(format!("        {outcome}")),
        ]
    });
    let blocked = told.blocked.iter().map(|b| {
        let on = text::join(&b.waits_for, ", ");
        vec![named(&b.id, &b.title).with(Style::STOPPED, format!("  waits for {on}"))]
    });
    let none = || "none".to_owned();
    let due = told.due_changed.iter().map(|d| {
        let (was, now) = (d.was.clone().unwrap_or_else(none), d.now.clone().unwrap_or_else(none));
        vec![named(&d.id, &d.title).and(format!("  due {was} → {now}"))]
    });
    let moved = told.moved.iter().map(|m| moved_lines(&plan, m));
    let plain = |all: &[since::Changed]| -> Vec<Vec<Line>> {
        let one = |change: &since::Changed| vec![named(&change.id, &change.title).join(by(&change.credits))];
        all.iter().map(one).collect()
    };
    let sections: Vec<(&str, Vec<Vec<Line>>)> = vec![
        (&whose, yours.collect()),
        ("Finished", finished.collect()),
        ("Decided", decided.collect()),
        ("Blocked now, and weren't", blocked.collect()),
        ("Due on another day", due.collect()),
        ("Likely done on another day", moved.collect()),
        ("Added", plain(&told.added)),
        ("Dropped", plain(&told.dropped)),
    ];
    if sections.iter().all(|(_, all)| all.is_empty()) {
        c.out.blank()?;
        c.out.line(Line::plain("Nothing that has to do with it changed."))?;
    }
    for (title, all) in sections.into_iter().filter(|(_, all)| !all.is_empty()) {
        c.out.heading(title, "")?;
        let more = all.len().saturating_sub(cap);
        c.out.lines(all.into_iter().take(cap).flatten())?;
        if more > 0 {
            c.out.dim(format!("    and {more} more: --all, or -n N"))?;
        }
    }
    Ok(Outcome::Fine)
}

/// How many items are told of in full, by where someone was with them.
const MINE_SHOWN: usize = 3;
/// How many rows of a note, and how wide they are.
const NOTE_ROWS: usize = 5;
const NOTE_WIDTH: usize = 100;

/// Where someone was. `whose`: their handle, if it isn't who asks.
fn say_resumed(c: &mut Context, mine: &Resume, whose: Option<&str>, full: usize, all: bool) -> Result<()> {
    let title = whose.map_or_else(|| "Where you were".to_owned(), |who| format!("Where {who} was"));
    c.out.line(Line::styled(Style::BOLD, title))?;
    if mine.in_progress.is_empty() && mine.finished.is_none() {
        c.out.dim("    nothing in progress, and nothing finished")?;
    }
    for (n, item) in mine.in_progress.iter().chain(&mine.finished).enumerate() {
        let how = match (item.status, item.started, item.finished) {
            (Status::Done, _, Some(day)) => format!("the last you finished, {day}"),
            (Status::Done, _, None) => "finished".to_owned(),
            _ if !item.branches.is_empty() => format!("started on {}", text::join(&item.branches, ", ")),
            (_, Some(day), _) => format!("in progress since {day}"),
            (_, None, _) => "in progress".to_owned(),
        };
        let how = match whose {
            Some(who) => how.replace("you finished", &format!("{who} finished")),
            None => how,
        };
        c.out
            .line(Line::plain(format!("    {}  {}", item.id, item.title)).with(Style::DIM, format!("  {how}")))?;
        if n >= full {
            continue;
        }
        if let Some(note) = &item.note {
            let mut rows: Vec<String> = note.lines().flat_map(|l| text::wrap(l, NOTE_WIDTH)).collect();
            if !all && rows.len() > NOTE_ROWS {
                rows.truncate(NOTE_ROWS);
                if let Some(last) = rows.last_mut() {
                    last.push_str(" \u{2026}");
                }
            }
            c.out.lines(
                rows.into_iter()
                    .map(|row| Line::plain("        ").with(Style::DIM, "│ ").and(row)),
            )?;
        }
        c.out.lines(item.commits.iter().map(|m| {
            let dim = Line::plain("        ").with(Style::DIM, format!("{} {}  ", m.short, m.date));
            dim.and(&m.subject)
        }))?;
    }
    if !mine.next.is_empty() {
        c.out.heading("Next", "")?;
        c.out.lines(
            mine.next
                .iter()
                .map(|n| Line::plain(format!("    {}  {}", n.id, n.title))),
        )?;
    }
    Ok(())
}

fn likely(day: Option<impl std::fmt::Display>) -> String {
    day.map_or_else(|| "no likely date".to_owned(), |d| d.to_string())
}

/// What moved, from when to when, and then why.
fn moved_lines(plan: &Plan, moved: &Moved) -> Vec<Line> {
    let days = if moved.was == moved.likely {
        format!("  {} as before", likely(moved.likely))
    } else {
        format!("  {} → {}", likely(moved.was), likely(moved.likely))
    };
    let due = moved.due.map(|d| format!(", due {d}")).unwrap_or_default();
    let risk = match (moved.newly_at_risk, moved.at_risk) {
        (true, _) => ", newly at risk",
        (_, true) => ", at risk as before",
        _ => "",
    };
    let style = if moved.at_risk { Style::WRONG } else { Style::DIM };
    let head = Line::plain(format!("    {}  {}", moved.id, moved.title));
    let mut out = vec![head.and(days).and(due).with(style, risk)];
    if moved.why.is_none() {
        out.push(Line::dim(format!(
            "        for why, {NAME} forecast {} --since …",
            moved.id
        )));
    }
    out.extend(moved.told(3).into_iter().map(|cause| {
        let effect = cause.effect.map(|e| forecast::effect_words(plan, e));
        let effect = effect.unwrap_or_else(|| "no change".to_owned());
        Line::plain("        ")
            .with(Style::WARNING, effect)
            .and(format!("  {}", cause.words()))
    }));
    out
}

pub(super) fn standup(c: &mut Context, args: &StandupArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    // Yours, unless you ask for someone else's or the team's; the team's if it can't tell who you are.
    let (who, unknown) = match &args.who {
        Some(who) => (Some(ops::person(&plan, who)?), None),
        None if args.teams.everyone || args.teams.team.is_some() => (None, None),
        None => match plan.me() {
            Ok(me) => (Some(me), None),
            Err(why) => (None, Some(why)),
        },
    };
    let teams = shown_teams(&plan, &args.teams)?;
    let query = read_query(&plan, args.query.as_deref())?;
    let wanted = matching(&plan, &query, None, |i| {
        teams.as_ref().is_none_or(|v| plan.is_of(i, &v.teams))
    })?;
    say_unread(c, &plan)?;
    let mut s = Standup::new(&plan, args.start.as_deref(), who.as_deref(), &|i| {
        wanted.contains(&i.row)
    });
    if let Some(teams) = teams {
        s = s.of(teams, &|i| wanted.contains(&i.row));
    }
    let cap = args.cap.limit(STANDUP_SHOWN, args.format);
    if args.format == Format::Json {
        s.cut_to(cap);
        c.out.json(&s.data())?;
        return Ok(Outcome::Fine);
    }
    let person = who.as_ref().and_then(|w| plan.people.as_ref()?.get(w));
    let has_teams = plan.teams.as_ref().is_some_and(|t| !t.is_empty());
    let whose = match (person, &s.teams) {
        (Some(p), _) => p.label(),
        (None, Some(of)) => of.view.said(),
        (None, None) if has_teams => "everyone".to_owned(),
        (None, None) => "the team".to_owned(),
    };
    let whose = format!("Standup for {whose}");
    c.out
        .line(Line::styled(Style::BOLD, whose).and(format!(", since {}", s.since_words())))?;
    if let Some(of) = &s.teams {
        say_chosen(c, &of.view)?;
    }
    if let Some(why) = unknown {
        c.out.dim(format!(
            "{}'s, because {why}. --for HANDLE gives one person's.",
            if has_teams { "Everyone" } else { "The team" }
        ))?;
    }
    let more = |c: &mut Context, all: usize, cap: usize| -> Result<()> {
        if all > cap {
            c.out.dim(format!(
                "    and {} more: {NAME} standup --all, -n N for more, or narrow it with --where",
                all - cap
            ))?;
        }
        Ok(())
    };
    c.out.heading("Changed", "")?;
    match &s.changed {
        Err(why) => c.out.dim(format!("    {why}"))?,
        Ok(report) if report.changes.is_empty() && report.other.is_empty() => c.out.dim("    nothing")?,
        Ok(report) => {
            for change in report.changes.iter().take(cap) {
                let by = text::join(change.credits.iter().map(|h| format!("@{h}")), " ");
                let by = if by.is_empty() {
                    Line::default()
                } else {
                    Line::plain("  ").with(Style::PERSON, by)
                };
                c.out.line(
                    Line::plain(format!(
                        "    {:<12} {}  {}",
                        change.change.words(),
                        change.id,
                        change.title
                    ))
                    .join(by),
                )?;
            }
            more(c, report.changes.len(), cap)?;
            if !report.other.is_empty() {
                c.out
                    .dim(format!("    and {}", text::count(report.other.len(), "other commit")))?;
            }
        }
    }
    let progress = |item: &Item| {
        let held = s.on_hold.get(&item.id);
        let stale = if let Some(held) = held {
            Line::plain("  ").with(Style::WRONG, format!("begun though {held} is on hold"))
        } else if s.stale.contains(&item.id) {
            Line::plain("  ").with(Style::WRONG, "stale")
        } else {
            Line::default()
        };
        match s.branches.get(&item.id) {
            Some(on) if item.status == Status::Todo => stale.and("  ").join(started_on(&plan, item, on)),
            Some(on) => stale.and("  ").with(Style::DIM, format!("on {}", on.join(", "))),
            None => stale,
        }
    };
    let merged = |branch: &str| Line::plain("  ").with(Style::WARNING, format!("{branch} merged"));
    let plain = |items: &[&Item]| items.iter().map(|i| line(&plan, i, "    ")).collect::<Vec<_>>();
    let blocked: Vec<&Item> = s.blocked.iter().map(|(i, _)| *i).collect();
    let mut sections = Vec::new();
    if !s.handed.is_empty() {
        let row = |(i, how): &(&Item, Handed)| line(&plan, i, "    ").join(how.line());
        sections.push(("Handed to you", s.handed.iter().map(row).collect::<Vec<_>>()));
    }
    let is_deep = s.teams.as_ref().is_some_and(|of| of.view.is_deep());
    let under_way = |i: &Item| {
        // One that only a branch has started is ready by the plan here, which isn't to be said of it.
        let skip: &[Badge] = if i.status == Status::Todo { &[Badge::State] } else { &[] };
        line_without(&plan, i, "    ", skip).join(progress(i))
    };
    sections.push((
        "In progress",
        s.in_progress.iter().map(|i| under_way(i)).collect::<Vec<_>>(),
    ));
    if !s.merged.is_empty() {
        sections.push((
            "Merged, not done?",
            s.merged
                .iter()
                .map(|(i, b)| line(&plan, i, "    ").join(merged(b)))
                .collect(),
        ));
    }
    sections.push(("Blocked", plain(&blocked))); // the line itself says on what
    sections.push((
        "Decisions owed",
        s.decisions
            .iter()
            .map(|(i, n)| {
                let free = plan.answering(i).is_none() && plan.doing(i).is_empty();
                let free = if free { Line::dim("  no owner") } else { Line::default() };
                line(&plan, i, "    ").join(free).join(holds_up(*n))
            })
            .collect(),
    ));
    if let Some(of) = &s.teams {
        let age = |days: Option<i64>| match days.and_then(|d| usize::try_from(d).ok()) {
            None => "new".to_owned(),
            Some(0) => "since today".to_owned(),
            Some(days) => format!("for {}", text::count(days, "day")),
        };
        let row = |u: &Untaken<'_>| {
            line(&plan, u.item, "    ")
                .and("  ")
                .with(Style::DIM, age(u.days(&plan)))
        };
        sections.push(("Untaken", of.untaken.iter().map(row).collect()));
    }
    // A large team has many that nobody has: those that hold up most, unless more are asked for.
    let decisions_cap = if who.is_some() && args.cap.count.is_none() && !args.cap.all {
        cap.min(s.decisions.len() - s.nobodys + UNOWNED_SHOWN)
    } else {
        cap
    };
    let met = |p: &Promise<'_>| match p.done_by {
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
    };
    let dated = |p: &Promise<'_>| line_without(&plan, p.item, "    ", &[Badge::State]).join(met(p));
    if let Some(of) = s.teams.as_ref().filter(|_| is_deep) {
        // Each team has its own of these. What holds their work and is none of theirs is told of besides.
        sections.retain(|(heading, _)| !["In progress", "Blocked", "Untaken"].contains(heading));
        let also = s.late().filter(|p| !plan.is_of(p.item, &of.view.teams));
        let also: Vec<Line> = also.map(dated).collect();
        if !also.is_empty() {
            sections.push(("Also late", also));
        }
        let cap = args.cap.limit(EACH_TEAM_SHOWN, args.format);
        let rows = |team: &OfTeam<'_>| -> Vec<Line> {
            let late = s.late().filter(|p| team.late.iter().any(|i| i.id == p.item.id));
            let is_late = |i: &&&Item| team.late.iter().any(|l| l.id == i.id);
            let begun = team.in_progress.iter().filter(|i| !is_late(i)).map(|i| under_way(i));
            let blocked = team.blocked.iter().filter(|i| !is_late(i));
            late.map(dated)
                .chain(blocked.map(|i| line(&plan, i, "    ")))
                .chain(begun)
                .collect()
        };
        let (quiet, busy): (Vec<_>, Vec<_>) = of.each.iter().partition(|t| t.is_quiet());
        c.out.heading(
            "By team",
            format!(" (likely dates are for {})", schedule::workers(&plan)),
        )?;
        for team in busy {
            let count =
                |n: usize, what: &str, style: Style| (n > 0).then(|| Line::styled(style, format!("{n} {what}")));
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
            c.out
                .line(Line::plain("  ").with(Style::BOLD, &team.team.name).join(counts))?;
            let rows = rows(team);
            let all = rows.len();
            rows.into_iter().take(cap).try_for_each(|r| c.out.line(r))?;
            if all > cap {
                let how = format!("    and {} more: {NAME} standup --team {}", all - cap, team.team.name);
                c.out.dim(how)?;
            }
        }
        if !quiet.is_empty() {
            let names = text::join(quiet.iter().map(|t| &t.team.name), ", ");
            c.out.dim(format!("  Nothing under way: {names}"))?;
        }
    } else if !s.due.is_empty() {
        sections.push(("Due", s.due.iter().map(dated).collect()));
    }
    if !s.look_again.is_empty() {
        sections.push(("To look at again", plain(&s.look_again)));
    }
    let up_next = s
        .up_next
        .iter()
        .map(|r| line(&plan, r.item, "    ").join(after(turn(r))));
    sections.push(("Up next", up_next.collect()));
    for (heading, rows) in sections {
        let rest = if heading == "Due" {
            format!(" (likely dates are for {})", schedule::workers(&plan))
        } else {
            String::new()
        };
        c.out.heading(heading, rest)?;
        if rows.is_empty() {
            c.out.dim("    nothing")?;
        }
        let all = rows.len();
        let cap = if heading == "Decisions owed" {
            decisions_cap
        } else {
            cap
        };
        rows.into_iter().take(cap).try_for_each(|r| c.out.line(r))?;
        more(c, all, cap)?;
    }
    if let Some(of) = &s.teams {
        say_around(c, &of.around)?;
    }
    Ok(Outcome::Fine)
}

pub(super) fn review(c: &mut Context, args: &ReviewArgs) -> Result<Outcome> {
    let plan = c.plan()?;
    let branch = args.branch.as_deref().unwrap_or("HEAD");
    let review = review::review(&plan, branch, args.against.as_deref())?;
    if args.format == Format::Json {
        c.out.json(&review)?;
        return Ok(Outcome::Fine);
    }
    let report = &review.changes;
    let short = |sha: &str| text::slice_to(sha, 7).to_owned();
    let mut counts = vec![
        text::count(report.commits.len(), "commit"),
        text::count(report.changes.len(), "item"),
    ];
    let more = [("person", "people", &review.people), ("team", "teams", &review.teams)];
    counts.extend(
        more.iter()
            .filter(|(.., all)| !all.is_empty())
            .map(|(one, several, all)| {
                let named = if all.len() == 1 { one } else { several };
                format!("{} {named}", all.len())
            }),
    );
    if !review.settings.is_empty() {
        counts.push(text::count(review.settings.len(), "setting"));
    }
    c.out.line(
        Line::styled(Style::BOLD, format!("{} ({})", review.branch, short(&review.commit))).and(format!(
            ", since it left {} at {}: {}",
            review.against,
            short(&review.left_at),
            counts.join(", ")
        )),
    )?;
    let cap = args.cap.limit(LIST_SHOWN, args.format);
    for change in report.changes.iter().take(cap) {
        c.out.line(Line::plain(format!(
            "  {:<12} {}  {}",
            change.change.words(),
            change.id,
            change.title
        )))?;
        let mut said: Vec<String> = change.fields.iter().map(since::FieldChange::words).collect();
        let sections: Vec<String> = if change.change == since::Happened::Added {
            Vec::new()
        } else {
            change.sections.clone()
        };
        let sections: Vec<String> = sections
            .iter()
            .map(|s| {
                if s.is_empty() {
                    "the opening".to_owned()
                } else {
                    format!("## {s}")
                }
            })
            .collect();
        if !sections.is_empty() {
            said.push(format!("text in {}", sections.join(", ")));
        }
        if !said.is_empty() {
            c.out.dim(format!("               {}", said.join("; ")))?;
        }
    }
    if report.changes.len() > cap {
        c.out.dim(format!(
            "  and {} more: {NAME} review --all, or -n N",
            report.changes.len() - cap
        ))?;
    }
    for (heading, all) in [("People", &review.people), ("Teams", &review.teams)] {
        if !all.is_empty() {
            c.out.heading(heading, "")?;
        }
        for one in all {
            c.out.text(format!("  {:<12} {}", one.change.words(), one.name))?;
            if !one.fields.is_empty() {
                let said = text::join(one.fields.iter().map(since::FieldChange::words), "; ");
                c.out.dim(format!("               {said}"))?;
            }
        }
    }
    if !review.settings.is_empty() {
        c.out.heading("Settings", "")?;
        for setting in &review.settings {
            c.out.text(format!("  {}", setting.words()))?;
        }
    }
    let added = &review.problems;
    if added.errors.is_empty() && added.warnings.is_empty() {
        c.out.blank()?;
        c.out.dim("It adds no problems.")?;
    } else {
        c.out.heading("Problems it adds", "")?;
        for problem in &added.errors {
            c.out.text(format!("  error: {problem}"))?;
        }
        for problem in &added.warnings {
            c.out.text(format!("  warning: {problem}"))?;
        }
    }
    Ok(Outcome::Fine)
}

fn repository(c: &Context) -> std::path::PathBuf {
    let around = |plan: &std::path::PathBuf| plan.canonicalize().ok()?.parent().map(std::path::Path::to_owned);
    c.dir
        .as_ref()
        .map_or_else(|| ".".into(), |plan| around(plan).unwrap_or_else(|| plan.clone()))
}

/// Installing is in the repository of the plan that `--dir` names, or else the one this is run in, plan or
/// not. What a hook runs works on the repository git runs it in.
pub(super) fn hooks(c: &mut Context, action: HookAction) -> Result<Outcome> {
    let mut pairs = String::new();
    let event = match &action {
        HookAction::Install => {
            if let Some(why) = git::too_old() {
                c.err.warning(why)?;
            }
            let installed = hooks::install(&repository(c))?;
            installed.iter().try_for_each(|i| c.out.text(i.to_string()))?;
            return Ok(if installed.iter().any(hooks::Installed::is_left_out) {
                Outcome::Wrong
            } else {
                Outcome::Fine
            });
        }
        HookAction::Uninstall => {
            let report = hooks::uninstall(&repository(c))?;
            if report.is_empty() {
                c.out.text(format!("{NAME} isn't in this repository's hooks"))?;
            }
            report.iter().try_for_each(|l| c.out.text(l))?;
            return Ok(Outcome::Fine);
        }
        HookAction::MergeItem {
            base,
            ours,
            theirs,
            size,
            our_name,
            their_name,
        } => {
            // A git that's too old to fill these in leaves them as they were.
            let (ours_is, theirs_is) = if our_name == "%X" {
                ("ours", "theirs")
            } else {
                (our_name.as_str(), their_name.as_str())
            };
            let marks = Marks {
                size: (*size).clamp(1, 1000),
                ours: ours_is,
                theirs: theirs_is,
            };
            return Ok(Outcome::Code(hooks::merge_item([base, ours, theirs], &marks)));
        }
        HookAction::CommitMsg { file } => Event::CommitMsg { message: file },
        HookAction::PostCommit => Event::PostCommit,
        HookAction::PostMerge { squash } => Event::PostMerge { squash: squash == "1" },
        HookAction::PostRewrite { kind } => {
            io::stdin().read_to_string(&mut pairs)?;
            Event::PostRewrite {
                by: kind,
                pairs: &pairs,
            }
        }
        HookAction::PrePush => {
            io::stdin().read_to_string(&mut pairs)?;
            Event::PrePush { pushing: &pairs }
        }
        HookAction::PrepareCommitMsg { file, source, .. } => Event::PrepareCommitMsg { message: file, source },
    };
    let err = &mut c.err;
    let verdict = hooks::run(&event, &c.env, &mut |tone, message| {
        let (style, whole) = match tone {
            Tone::Done => (Style::GOOD, false),
            Tone::Fixed | Tone::Warn => (Style::WARNING, true),
            Tone::Refused => (Style::STOPPED, true),
            Tone::Note => (Style::PLAIN, false),
            Tone::Hint => (Style::DIM, true),
        };
        let said = if whole { style } else { Style::PLAIN };
        for (n, text) in message.split('\n').enumerate() {
            let start = if n == 0 {
                Line::styled(style.strong(), format!("{NAME}:")).and(" ")
            } else {
                Line::default()
            };
            let _ = err.line(start.with(said, text)); // if no one can be told, the commit matters more
        }
    })?;
    Ok(if verdict == Verdict::Stop {
        Outcome::Wrong
    } else {
        Outcome::Fine
    })
}

/// What an output file's ending says to draw.
const ENDINGS: [(&str, GraphFormat); 7] = [
    ("mmd", GraphFormat::Mermaid),
    ("md", GraphFormat::Mermaid),
    ("dot", GraphFormat::Dot),
    ("gv", GraphFormat::Dot),
    ("svg", GraphFormat::Svg),
    ("png", GraphFormat::Png),
    ("pdf", GraphFormat::Pdf),
];

/// Write a file that someone named with -o.
pub(super) fn write_out(plan: &Plan, output: &Path, data: &[u8]) -> Result<()> {
    // The way there starts here, so it's this repository's symlinks that could lead it astray, wherever the plan
    // is. Outside any, as in an archive someone unpacked, it's those from here down.
    let here = std::env::current_dir().map_err(|e| CliError::Said(format!("can't tell where this is: {e}")))?;
    let around = git::toplevel(&here).unwrap_or(here);
    files::check_no_symlink(&around, output).map_err(|e| CliError::Said(e.to_string()))?;
    let top = git::toplevel(&plan.root).unwrap_or_else(|_| plan.root.clone());
    files::write_output(&top, output, data).map_err(|e| {
        CliError::Said(match e {
            files::FileError::Io { .. } => format!("can't write {e}"),
            refused => refused.to_string(), // which says what it is, and why
        })
    })
}

pub(super) fn graph(c: &mut Context, args: &GraphArgs) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    let ending = |path: &Path| path.extension().map(|e| e.to_string_lossy().to_lowercase());
    let from_ending = args.output.as_deref().map(|p| {
        ENDINGS
            .iter()
            .find(|(e, _)| ending(p).as_deref() == Some(*e))
            .map(|(_, f)| *f)
    });
    let format = match (args.format, from_ending) {
        (Some(format), _) | (None, Some(Some(format))) => format,
        (None, None) => GraphFormat::Mermaid,
        (None, Some(None)) => {
            let name = args
                .output
                .as_deref()
                .and_then(Path::file_name)
                .unwrap_or_default()
                .to_string_lossy();
            let endings = text::join(ENDINGS.iter().map(|(e, _)| format!(".{e}")), ", ");
            return Err(CliError::Said(format!(
                "can't tell what to draw from {name}: end it in {endings}, or say which with --format"
            )));
        }
    };
    let word = format.word();
    if format.image().is_some() && args.output.is_none() && io::stdout().is_terminal() {
        return Err(CliError::Said(format!(
            "{word} is binary; write it to a file with -o graph.{word}"
        )));
    }
    let query = read_query(&plan, args.query.as_deref())?;
    let matcher = query.matcher(&plan);
    let root = args.root.as_deref().map(|r| item_named(&plan, r)).transpose()?;
    let configured = match plan.config.text(Setting::GraphDirection) {
        Some("LR") => Direction::Right,
        _ => Direction::Down,
    };
    let shade = match (args.theme, plan.config.text(Setting::GraphTheme)) {
        (Some(theme), _) => theme,
        (None, Some("dark")) => Shade::Dark,
        _ => Shade::Light,
    };
    let options = Options {
        root,
        finished: args.all,
        detail: args.detail || plan.config.flag(Setting::GraphDetail),
        direction: args.direction.unwrap_or(configured),
    };
    plan.begun_on_branches();
    let graph = Graph::new(&plan, options, Theme::configured(shade, &plan.config), |i| {
        matcher.matches(i)
    });
    let size = text::count(graph.size(), "item");
    if graph.size() == 0 {
        let more = if args.all { "" } else { "; --all includes finished work" };
        return Err(CliError::Said(format!("nothing to draw: no open work there{more}")));
    }
    if graph.size() > CROWDED {
        c.err.warning(format!(
            "that's {size}, too many to read in one picture, and slow to draw; give an item, like {NAME} graph {}, or narrow it \
             with --where",
            plan.ids.format(1),
        ))?;
    }
    let mut how = String::new();
    let data = match (format.image(), format) {
        (Some(image), _) => {
            let choice = args.renderer.unwrap_or_else(|| Choice::configured(&plan.config));
            let (data, renderer) = graph.image(image, choice)?;
            how = format!(", drawn by {}", renderer.word());
            data
        }
        (None, GraphFormat::Dot) => graph.dot().into_bytes(),
        (None, _) if args.output.as_deref().and_then(ending).as_deref() == Some("md") => {
            format!("```mermaid\n{}```\n", graph.mermaid()).into_bytes()
        }
        (None, _) => graph.mermaid().into_bytes(),
    };
    let Some(output) = &args.output else {
        match String::from_utf8(data) {
            Ok(text) if format.image().is_none() => c.out.raw(text.trim_end_matches('\n'))?,
            Ok(text) => c.out.bytes(text.as_bytes())?,
            Err(image) => c.out.bytes(image.as_bytes())?,
        }
        return Ok(Outcome::Fine);
    };
    write_out(&plan, output, &data)?;
    c.out.text(format!("wrote {}: {size}, {word}{how}", output.display()))?;
    Ok(Outcome::Fine)
}
