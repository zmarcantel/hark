//! What some teams and others wait for from each other, and what the plan waits for from outside, as a page to read.

use super::{
    page::{Page, Row},
    render::{self, Badge, id_ranges, line_without},
    style::{Line, Style},
};
use crate::{
    NAME,
    format::item::ItemId,
    history::waits::Waited,
    plan::Plan,
    plan::between::{Between, Owed},
    plan::shown::View,
    text,
};

/// `between`: with whom it's for, if that's some teams.
pub fn page(plan: &Plan, between: Option<(&View<'_>, &Between<'_>)>, all: &[Waited<'_>], cap: usize) -> Page {
    let mut out = Page::default();
    if let Some((view, between)) = between {
        let names = view.said();
        out.extend(render::chosen(view));
        say_owed(
            &mut out,
            plan,
            &format!("{names} waits for"),
            "from",
            &between.from_others,
            cap,
        );
        out.blank();
        say_owed(
            &mut out,
            plan,
            &format!("Waits for {names}"),
            "for",
            &between.for_others,
            cap,
        );
        if all.is_empty() {
            return out;
        }
        out.heading("From outside the plan", "");
    }
    if all.is_empty() {
        out.dim("nothing waits for an event or a link, and nothing is on hold");
        return out;
    }
    let age = |w: &Waited<'_>| match w.days(plan) {
        None => "new".to_owned(),
        Some(0) => "today".to_owned(),
        Some(days) => text::count(usize::try_from(days).unwrap_or_default(), "day"),
    };
    let widest = all.iter().take(cap).map(|w| text::width(&age(w))).max().unwrap_or(0);
    for w in all.iter().take(cap) {
        let age = age(w);
        let indent = " ".repeat(widest - text::width(&age));
        let row = Line::plain(indent).with(Style::DIM, age).and("  ");
        let row = row
            .join(render::waited(plan, w.wait))
            .join(render::holds_up(w.holds))
            .and(format!("  {} {}", w.on.id, w.on.shown()));
        let ask = text::join(w.ask.iter().map(|h| format!("@{h}")), " ");
        let row = if ask.is_empty() {
            row.with(Style::DIM, "  nobody to ask")
        } else {
            row.and("  ask ").with(Style::PERSON, ask)
        };
        out.push(Row::of(w.on, row));
    }
    if all.len() > cap {
        out.dim(format!(
            "and {} more: {NAME} waiting --all, -n N for more, or narrow it with --where",
            all.len() - cap
        ));
    }
    if plan.history.is_cut_short() {
        out.dim("this clone's history is cut short, so some may have waited for longer");
    }
    out
}

/// What's owed one way between teams. `way`: from or for the teams on the other side.
fn say_owed(out: &mut Page, plan: &Plan, title: &str, way: &str, all: &[Owed<'_>], cap: usize) {
    out.title(title, format!(" ({})", all.len()));
    if all.is_empty() {
        out.dim("    nothing");
    }
    for owed in all.iter().take(cap) {
        let teams = if owed.teams.is_empty() {
            "no team".to_owned()
        } else {
            owed.teams.join(", ")
        };
        let needed = match owed.needed_by {
            Some(day) => format!("needed by {day}"),
            None => "needed by no date".to_owned(),
        };
        let likely = match (owed.likely, owed.days_late()) {
            (None, _) => ", no likely date".to_owned(),
            (Some(day), None) => format!(", likely done {day}"),
            (Some(day), Some(late)) => {
                let late = text::count(usize::try_from(late).unwrap_or_default(), "day");
                format!(", likely done {day}, {late} late")
            }
        };
        let style = if owed.is_late() { Style::WRONG } else { Style::DIM };
        let needed_for: Vec<ItemId> = owed.needed_for.iter().map(|i| i.id.clone()).collect();
        let ids = id_ranges(&plan.ids, &needed_for);
        let skip = [Badge::State, Badge::Due, Badge::Labels, Badge::Estimate];
        let row = line_without(plan, owed.item, "    ", &skip)
            .and(format!("  {way} "))
            .with(Style::BOLD, teams)
            .and("  ")
            .with(style, format!("{needed}{likely}"))
            .with(Style::DIM, format!("  for {ids}"));
        out.push(Row::of(owed.item, row));
    }
    if all.len() > cap {
        let how = format!("{NAME} waiting --all, -n N for more, or narrow it with --where");
        out.dim(format!("    and {} more: {how}", all.len() - cap));
    }
}
