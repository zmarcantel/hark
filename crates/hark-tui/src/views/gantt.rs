//! Bars in working days from today. Open items only: done work is behind us.

use std::{
    borrow::Cow,
    collections::{BTreeSet, HashSet},
};

use jiff::civil::Date;
use ratatui::layout::Rect;

use super::{View, outline::nothing};
use crate::{
    canvas::{Canvas, Hit, cells},
    item::ItemScreen,
    jobs::{Found, Work},
    keys::Key,
    list::List,
    state::{BIG, State, Wheel},
    theme::{Drawn, Theme},
};
use hark_core::{
    config::Workers,
    format::item::ItemId,
    format::units::{Hours, weekday},
    keys::{Action, Look},
    plan::schedule::{self, Bar, Schedule},
    plan::{Item, Plan, Row},
    show::render,
    show::style::{Line, Style},
    text,
};

const LABEL: usize = 48;

#[derive(Default)]
pub struct Gantt {
    list: List<ItemId>,
    depths: Vec<usize>,
    schedule: Option<Schedule>,
    /// Of what was searched for, with what's under it: the hours until it's all finished, and the hours of work in it.
    finish: f64,
    work: f64,
    /// Whether the schedule has more than that.
    is_part: bool,
    /// Whether when it's finished depends on work that nobody has.
    on_untaken: bool,
    /// How many of them have no likely date.
    undated: usize,
    /// Columns of the chart scrolled past.
    across: usize,
    /// How far it can go.
    wide: usize,
}

/// Open items that are to be shown, with whatever holds them for context, and how deep each is; and the leaves that
/// are what was wanted, or part of it: not what's there for context, and those under a match though they aren't shown.
fn shown(plan: &Plan, root: Option<&Item>, wanted: &[Row]) -> (Vec<(Row, usize)>, BTreeSet<Row>) {
    let shown = plan.with_ancestors(wanted.iter().copied(), |_| true);
    let all = schedule::tree_rows(plan, root);
    let there: HashSet<Row> = all.iter().map(|(r, _)| *r).collect();
    let mut counted = BTreeSet::new();
    let mut todo: Vec<&Item> = wanted
        .iter()
        .filter(|r| there.contains(r))
        .filter_map(|r| plan.at(*r))
        .collect();
    let mut seen = HashSet::new();
    while let Some(item) = todo.pop() {
        if !seen.insert(item.row) {
            continue;
        }
        if item.is_open() && plan.is_leaf(item) {
            counted.insert(item.row);
        }
        todo.extend(plan.children(item));
    }
    (all.into_iter().filter(|(r, _)| shown.contains(r)).collect(), counted)
}

impl Gantt {
    fn show(&mut self, state: &State, schedule: Schedule, rows: &[(Row, usize)], counted: &BTreeSet<Row>) {
        let plan = state.plan();
        let items = || rows.iter().filter_map(|(r, depth)| plan.at(*r).map(|i| (i, *depth)));
        let keys = items().map(|(i, _)| i.id.clone()).collect();
        self.list.set_wanted(keys, |id| {
            plan.get(id).is_some_and(|i| i.is_open() && state.is_shown(i))
        });
        self.depths = items().map(|(_, depth)| depth).collect();
        let bars: Vec<&Bar> = counted.iter().filter_map(|r| schedule.bars.get(r)).collect();
        self.finish = bars.iter().map(|b| b.end).fold(0.0, f64::max);
        self.work = bars.iter().map(|b| b.end - b.start).sum();
        self.is_part = bars.len() < schedule.bars.len();
        self.on_untaken = counted.iter().any(|r| schedule.on_untaken.contains(r));
        self.undated = counted.iter().filter(|r| schedule.undated.contains_key(r)).count();
        self.schedule = Some(schedule);
    }
}

/// How a piece of a bar is drawn, and where.
struct Run {
    from: usize,
    to: usize,
    mark: Cow<'static, str>,
    style: Drawn,
}

struct Chart<'c> {
    state: &'c State,
    schedule: &'c Schedule,
    start: Date,
    zoom: usize,
    theme: Theme,
}

/// Whole columns from a length that's never negative.
fn whole(n: f64) -> usize {
    n.max(0.0) as usize
}

impl Chart<'_> {
    fn columns(&self, hours: f64) -> f64 {
        self.schedule.week.days_in(Hours(hours)) * self.zoom as f64
    }

    /// The bar, and then what's over it.
    fn runs(&self, item: &Item) -> Vec<Run> {
        let theme = &self.theme;
        let risky = self.schedule.at_risk.contains(&item.row);
        let mut out = Vec::new();
        if let Some(on) = self.schedule.undated.get(&item.row) {
            let plan = self.state.plan();
            let why = plan.at(*on).map(|on| format!(": {}", plan.with_no_day(on)));
            let due = item.due.map(|day| format!(", due {day}"));
            let said = [due, why].into_iter().flatten().collect::<String>();
            // No bar to be ahead or behind of: a marker would only be in the way of the words.
            return vec![Run {
                from: 0,
                to: 1,
                mark: format!("no likely date{said}").into(),
                style: if risky {
                    theme.drawn(Style::WRONG)
                } else {
                    theme.faint()
                },
            }];
        }
        if let Some((start, end)) = self.schedule.extent(item.row) {
            let from = whole(self.columns(start));
            let to = whole(self.columns(end).ceil()).max(from + 1);
            let bar = self.schedule.bars.get(&item.row);
            let (mark, mut style) = match bar {
                None => ("━", theme.heading(false)), // a parent: from the first of its leaves to the last
                Some(bar) if bar.placeholder => ("░", theme.faint()),
                Some(_) => ("█", theme.text()),
            };
            if bar.is_some() && item.status.is_under_way() {
                style = theme.drawn(Style::UNDER_WAY);
            }
            if bar.is_some_and(|b| b.critical) {
                style = theme.drawn(Style::CHAIN);
            }
            if risky || item.estimate.as_ref().is_some_and(|e| e.over(&self.schedule.week)) {
                style = theme.drawn(Style::WRONG);
            }
            let mark = mark.into();
            out.push(Run { from, to, mark, style });
        }
        if let Some(due) = item.due.filter(|due| *due < self.schedule.today) {
            // It's before the chart begins, so it's at the edge, and the day is said after the bar.
            let after = out.iter().map(|r| r.to).max().unwrap_or(0).max(1) + 1;
            let style = theme.drawn(Style::WRONG);
            let hides = out.iter().any(|r| r.from == 0);
            out.push(Run {
                from: 0,
                to: 1,
                mark: "◀".into(),
                style: if hides { theme.filled(style) } else { style },
            });
            out.push(Run {
                from: after,
                to: after + 1,
                mark: format!("due {due}").into(),
                style,
            });
        } else if let Some(due) = item.due {
            // At the end of its day, which the work has until then.
            let day = self
                .schedule
                .week
                .days_until(self.start, self.schedule.week.last_day(due));
            if let Ok(day) = usize::try_from(day) {
                let at = day * self.zoom + self.zoom - 1;
                let style = if risky || self.state.plan().is_overdue(item) {
                    theme.drawn(Style::WRONG)
                } else {
                    theme.drawn(Style::DUE)
                };
                // In the place of a bar one character wide, but filled, so that both still show.
                let hides = out.iter().any(|r| r.from == at && r.to == at + 1);
                let style = if hides { theme.filled(style) } else { style };
                out.push(Run {
                    from: at,
                    to: at + 1,
                    mark: "◆".into(),
                    style,
                });
            }
        }
        out
    }

    /// Today, and the first day of each week that there's room for.
    fn axis(&self, days: usize) -> Vec<(usize, String)> {
        let mut out: Vec<(usize, String)> = vec![(0, "today".to_owned())];
        let mut day = self.start;
        for n in 1..days {
            let before = weekday(day);
            day = self.schedule.week.days_on(day, 1);
            let free = out.last().map_or(0, |(at, said)| at + said.len() + 1);
            if weekday(day) <= before && n * self.zoom >= free {
                out.push((n * self.zoom, day.strftime("%b %d").to_string()));
            }
        }
        out
    }
}

impl View for Gantt {
    fn refresh(&mut self, state: &mut State) {
        let wanted: Vec<Row> = state
            .plan()
            .items()
            .filter(|i| i.is_open() && state.is_shown(i))
            .map(|i| i.row)
            .collect();
        let workers = state.workers();
        if state.plan().len() < BIG {
            let schedule = schedule::build(state.plan(), workers);
            let (rows, counted) = shown(state.plan(), state.root_item(), &wanted);
            return self.show(state, schedule, &rows, &counted);
        }
        let root = state.root.clone();
        state.spawn(Work::Schedule, move |plan| {
            let (shown, counted) = shown(plan, root.and_then(|r| plan.get(&r)), &wanted);
            Found::Schedule {
                schedule: Box::new(schedule::build(plan, workers)),
                shown,
                counted,
            }
        });
    }

    fn arrived(&mut self, state: &mut State, found: &Found) {
        if let Found::Schedule {
            schedule,
            shown,
            counted,
        } = found
        {
            self.show(state, Schedule::clone(schedule), shown, counted);
        }
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>, area: Rect) {
        let theme = canvas.theme;
        let wide = area.width.saturating_sub(2);
        if let Some(turning) = state.spinner(Work::Schedule) {
            canvas.band(area, [Line::busy(turning, "working out the schedule")], 1);
            return;
        }
        let Some(schedule) = &self.schedule else {
            return;
        };
        let workers = schedule.workers;
        let finish = if schedule.bars.is_empty() {
            schedule.today
        } else {
            schedule.ends_on(self.finish)
        };
        let week = &schedule.week;
        let among = if self.is_part {
            " among the rest of the plan"
        } else {
            ""
        };
        let keys = [
            Action::Look(Look::Workers),
            Action::Look(Look::ZoomIn),
            Action::Look(Look::ZoomOut),
        ]
        .map(|a| state.key_for(a));
        let [w, i, o] = &keys;
        let said = Line::plain(format!("{workers}: finishes "))
            .with(
                Style::BOLD,
                format!("{finish}{}", if self.on_untaken { "*" } else { "" }),
            )
            .and(format!(
                ", {} from now, for {} of work{among}",
                week.show(Hours(self.finish)),
                week.show(Hours(self.work))
            ))
            .with(Style::DIM, format!("  {w} workers, {i}/{o} zoom, ←→ scroll"));
        let said = match self.undated {
            0 => said,
            n => said.with(
                Style::WARNING,
                format!("   {} with no likely date", text::count(n, "item")),
            ),
        };
        // First, as it's the one that can't be guessed, if there isn't room for them all.
        let mark = if self.on_untaken { "* on work nobody has  " } else { "" };
        let mut legend = Line::dim(mark)
            .and("█ estimated  ")
            .with(Style::DIM, "░ not estimated (1 day)")
            .and("  ━ group  ");
        legend = legend
            .with(Style::DUE, "◆")
            .and(" due  ")
            .with(Style::WRONG, "red: over or at risk");
        if workers == Workers::All {
            legend = legend.with(Style::CHAIN, "  purple: longest chain");
        }
        let body = canvas.band(area, [said, legend], (area.height / 2).max(1));
        if self.list.is_empty() {
            let rows = Rect {
                x: body.x + 1,
                y: body.y + 1,
                width: wide,
                height: body.height.saturating_sub(1),
            };
            canvas.nothing(rows, &nothing(state));
            return;
        }
        let chart = Chart {
            state,
            schedule,
            start: week.first_day(schedule.today),
            zoom: state.zoom,
            theme,
        };
        let plan = &state.plan();
        // Wide enough for the finish and for every due date shown, so that finishing early still shows the
        // date you're ahead of.
        let dues = self.list.keys().iter().filter_map(|i| plan.get(i)?.due);
        let last = dues
            .map(|d| week.days_until(chart.start, week.last_day(d)))
            .max()
            .unwrap_or(0);
        let days = 10
            .max(whole(week.days_in(Hours(self.finish)).ceil()) + 3)
            .max(usize::try_from(last).unwrap_or(0) + 3);
        let label = LABEL.min(usize::from(area.width) / 2);
        let bars = Rect {
            x: area.x + cells(label) + 2,
            width: area.width.saturating_sub(cells(label) + 4),
            ..body
        };
        self.wide = (days * chart.zoom).saturating_sub(usize::from(bars.width));
        self.across = self.across.min(self.wide);
        let across = self.across;
        let x_of = |at: usize| {
            at.checked_sub(across)
                .map(|x| bars.x + cells(x))
                .filter(|x| *x < bars.right())
        };
        for (at, said) in chart.axis(days) {
            // Part of a date could be read as another.
            let fits = |x: &u16| usize::from(bars.right() - x) >= said.len();
            if let Some(x) = x_of(at).filter(|_| body.height > 0).filter(fits) {
                canvas.text(x, body.y, bars.right() - x, &said, theme.drawn(Style::COLUMN));
            }
        }
        let rows = Rect {
            y: body.y + 1,
            height: body.height.saturating_sub(1),
            ..body
        };
        let depths = &self.depths;
        self.list.draw(canvas, rows, 0, true, |n, id, _| {
            let depth = depths.get(n).copied().unwrap_or(0);
            plan.get(id)
                .map(|i| Line::plain(" ".repeat(1 + 2 * depth)).join(render::head(i)).fit(label))
                .unwrap_or_default()
        });
        for (id, y) in self.list.visible().zip(rows.y..rows.bottom()) {
            let Some(item) = plan.get(id) else { continue };
            for run in chart.runs(item) {
                let (from, to) = (run.from.max(across), run.to.min(across + usize::from(bars.width)));
                if let (Some(x), true) = (x_of(from), from < to) {
                    let room = bars.right() - x;
                    let said = text::fit(&run.mark.repeat(to - from), usize::from(room));
                    canvas.text(x, y, room, &said, run.style);
                }
            }
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> bool {
        match key {
            Key::ENTER => self
                .list
                .chosen()
                .into_iter()
                .for_each(|id| state.open(ItemScreen::new(id))),
            Key::LEFT => self.across = self.across.saturating_sub(5 * state.zoom),
            Key::RIGHT => self.across = (self.across + 5 * state.zoom).min(self.wide),
            _ => return self.list.moved(key),
        }
        true
    }

    fn click(&mut self, state: &mut State, hit: &Hit) {
        if let Hit::Row { row, .. } = hit
            && self.list.clicked(*row)
        {
            self.key(state, Key::ENTER);
        }
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        self.list.wheel(down);
    }

    fn current(&self, _: &State) -> Option<ItemId> {
        self.list.chosen().cloned()
    }
}
