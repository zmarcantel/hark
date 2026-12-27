//! What happened while someone was away, and where they were, as a page to read.

use jiff::civil::Date;

use super::{
    page::{Page, Row},
    render,
    style::{Line, Style},
};
use crate::{
    NAME,
    format::item::{ItemId, Status},
    history::catchup::{self, Catchup, Moved},
    history::forecast,
    history::resume::Resume,
    history::since,
    plan::Plan,
    text,
};

#[derive(Debug)]
pub struct Told<'a> {
    /// Where they were, if that's to be told.
    pub mine: Option<&'a Resume>,
    pub rest: Option<&'a Catchup>,
    /// Why there's no `rest`.
    pub why_not: Option<String>,
    /// Someone's handle, if it isn't who asks.
    pub who: Option<&'a str>,
    /// Whether the plan is one person's.
    pub alone: bool,
}

/// `cap`: how many of each. `full`: of how many items to say where they were in full.
pub fn page(plan: &Plan, all: &Told<'_>, cap: usize, full: usize) -> Page {
    let mut out = Page::default();
    if let Some(mine) = all.mine {
        say_resumed(&mut out, mine, all.who, full);
        if let Some(why) = &all.why_not {
            out.blank();
            out.dim(format!("Nothing more to tell: {why}"));
        }
    }
    let has_mine = all.mine.is_some();
    let Some(told) = all.rest.filter(|told| !(all.alone && has_mine && told.is_empty())) else {
        return out;
    };
    if has_mine {
        out.blank();
    }
    out.title("What happened", format!(" since {}", told.since.words));
    say_until(&mut out, told);

    let by = render::credits;
    let whose = all.who.map_or_else(|| "Yours".to_owned(), |who| format!("{who}'s"));
    let named = |id: &ItemId, title: &str| Line::plain(format!("    {id}  {title}"));
    let row = |id: &ItemId, line: Line| Row::about(id.clone(), line);
    let yours = told.yours.iter().map(|y| {
        let head = named(&y.change.id, &y.change.title);
        let head = head.with(Style::DIM, format!("  {}", catchup::change_words(&y.change)));
        let said = y
            .mentions
            .iter()
            .map(|m| Line::plain("        ").with(Style::DIM, "│ ").and(m));
        let head = row(&y.change.id, head.join(by(&y.change.credits)));
        std::iter::once(head).chain(said.map(Row::from)).collect()
    });
    let finished = told.finished.iter().map(|f| {
        let head = named(&f.change.id, &f.change.title);
        let is_milestone = f.change.kind == "milestone";
        let kind = if is_milestone { "  milestone" } else { "" };
        let held = if f.was_holding.is_empty() {
            String::new()
        } else {
            format!("  {} waited for it", text::join(&f.was_holding, ", "))
        };
        let head = head.with(Style::GOOD, kind).with(Style::DIM, held);
        vec![row(&f.change.id, head.join(by(&f.change.credits)))]
    });
    let decided = told.decisions.iter().map(|d| {
        let outcome = if d.outcome.is_empty() {
            "it doesn't say what to"
        } else {
            &d.outcome
        };
        vec![
            row(&d.id, named(&d.id, &d.title).join(by(&d.credits))),
            Line::plain(format!("        {outcome}")).into(),
        ]
    });
    let blocked = told.blocked.iter().map(|b| {
        let on = format!("  waits for {}", text::join(&b.waits_for, ", "));
        vec![row(&b.id, named(&b.id, &b.title).with(Style::STOPPED, on))]
    });
    let none = || "none".to_owned();
    let due = told.due_changed.iter().map(|d| {
        let (was, now) = (d.was.clone().unwrap_or_else(none), d.now.clone().unwrap_or_else(none));
        vec![row(&d.id, named(&d.id, &d.title).and(format!("  due {was} → {now}")))]
    });
    let plain = |all: &[since::Changed]| -> Vec<Vec<Row>> {
        let one = |change: &since::Changed| {
            let line = named(&change.id, &change.title).join(by(&change.credits));
            vec![row(&change.id, line)]
        };
        all.iter().map(one).collect()
    };
    let sections: Vec<(&str, Vec<Vec<Row>>)> = vec![
        (&whose, yours.collect()),
        ("Finished", finished.collect()),
        ("Decided", decided.collect()),
        ("Blocked now, and weren't", blocked.collect()),
        ("Due on another day", due.collect()),
        (
            "Likely done on another day",
            told.moved.iter().map(|m| moved_rows(plan, m)).collect(),
        ),
        ("Added", plain(&told.added)),
        ("Dropped", plain(&told.dropped)),
    ];
    if sections.iter().all(|(_, all)| all.is_empty()) {
        out.blank();
        out.push(Line::plain("Nothing that has to do with it changed."));
    }
    for (title, all) in sections.into_iter().filter(|(_, all)| !all.is_empty()) {
        out.heading(title, "");
        let more = all.len().saturating_sub(cap);
        out.extend(all.into_iter().take(cap).flatten());
        if more > 0 {
            out.dim(format!("    and {more} more: --all, or -n N"));
        }
    }
    out
}

/// Up to when it goes, and whose it is.
fn say_until(out: &mut Page, told: &Catchup) {
    let until = &told.until;
    match (until.fetched, until.days_old) {
        (Some(day), Some(days)) => out.push(Line::styled(
            Style::WARNING,
            format!(
                "up to {}, last fetched {day}, {days} days ago: run `git fetch` for the rest",
                until.name
            ),
        )),
        (Some(day), None) => out.dim(format!("up to {}, last fetched {day}", until.name)),
        _ => out.dim(format!("up to {}", until.name)),
    }
    let about = match (&told.milestone, &told.teams) {
        (Some(id), _) => format!("about {id} and what it needs, whoever has it"),
        (None, Some(teams)) if !teams.is_empty() => format!("about {}, and what they need", teams.join(", ")),
        (None, Some(_)) => "about what's yours, and what that needs: you're in no team".to_owned(),
        (None, None) => return,
    };
    out.dim(about);
}

/// How many rows of a note, and how wide they are.
const NOTE_ROWS: usize = 5;
const NOTE_WIDTH: usize = 100;

/// Where someone was. `whose`: their handle, if it isn't who asks.
fn say_resumed(out: &mut Page, mine: &Resume, whose: Option<&str>, full: usize) {
    let title = whose.map_or_else(|| "Where you were".to_owned(), |who| format!("Where {who} was"));
    out.title(title, "");
    if mine.in_progress.is_empty() && mine.finished.is_none() {
        out.dim("    nothing in progress, and nothing finished");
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
        let head = Line::plain(format!("    {}  {}", item.id, item.title));
        let head = head.with(Style::DIM, format!("  {how}"));
        out.push(Row::about(item.id.clone(), head));
        if n >= full {
            continue;
        }
        if let Some(note) = &item.note {
            let mut rows: Vec<String> = note.lines().flat_map(|l| text::wrap(l, NOTE_WIDTH)).collect();
            if full != usize::MAX && rows.len() > NOTE_ROWS {
                rows.truncate(NOTE_ROWS);
                if let Some(last) = rows.last_mut() {
                    last.push_str(" \u{2026}");
                }
            }
            out.extend(
                rows.into_iter()
                    .map(|row| Line::plain("        ").with(Style::DIM, "│ ").and(row)),
            );
        }
        out.extend(item.commits.iter().map(|m| {
            let dim = Line::plain("        ").with(Style::DIM, format!("{} {}  ", m.short, m.date));
            dim.and(&m.subject)
        }));
    }
    if !mine.next.is_empty() {
        out.heading("Next", "");
        out.extend(mine.next.iter().map(|n| {
            let line = Line::plain(format!("    {}  {}", n.id, n.title));
            Row::about(n.id.clone(), line)
        }));
    }
}

fn likely(day: Option<Date>) -> String {
    day.map_or_else(|| "no likely date".to_owned(), |d| d.to_string())
}

/// What moved, from when to when, and then why.
fn moved_rows(plan: &Plan, moved: &Moved) -> Vec<Row> {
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
    let head = head.and(days).and(due).with(style, risk);
    let mut out = vec![Row::about(moved.id.clone(), head)];
    if moved.why.is_none() {
        let how = format!("        for why, {NAME} forecast {} --since …", moved.id);
        out.push(Line::dim(how).into());
    }
    out.extend(moved.told(3).into_iter().map(|cause| {
        let effect = cause.effect.map(|e| forecast::effect_words(plan, e));
        let effect = effect.unwrap_or_else(|| "no change".to_owned());
        let row = Line::plain("        ").with(Style::WARNING, effect);
        Row::from(row.and(format!("  {}", cause.words())))
    }));
    out
}
