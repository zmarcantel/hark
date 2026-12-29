//! Every decision, open ones first, with what each holds up or what was decided.

use std::collections::HashMap;

use ratatui::layout::{Constraint, Layout, Rect};

use super::{View, holds_up, outline::nothing};
use crate::{
    canvas::{Canvas, Hit},
    item::ItemScreen,
    keys::Key,
    list::List,
    state::{State, Wheel},
};
use hark_core::{
    format::item::ItemId,
    format::parse::section_of,
    plan::{Begun, Item, Row},
    show::render::{self, Badge, Beside},
    show::style::{Line, Style},
};

#[derive(Default)]
pub struct Decisions {
    list: List<ItemId>,
}

impl View for Decisions {
    fn refresh(&mut self, state: &mut State) {
        // What's owed, in the order `next` gives; then the rest, the open ones first.
        let me = state.me().ok();
        let owed: HashMap<Row, usize> = state
            .plan()
            .work_lists(me.as_deref(), &Begun::new())
            .decisions
            .iter()
            .enumerate()
            .map(|(n, (d, _))| (d.row, n))
            .collect();
        let place = |d: &Item| owed.get(&d.row).copied().unwrap_or(usize::MAX);
        let ranks = state.plan().ranks();
        let mut decisions: Vec<_> = state
            .plan()
            .items()
            .filter(|i| i.is_decision() && state.is_shown(i))
            .collect();
        decisions.sort_by_key(|d| {
            (
                place(d),
                !d.is_open(),
                ranks.get(&d.row).copied().unwrap_or(usize::MAX),
                d.id.clone(),
            )
        });
        self.list.set(decisions.into_iter().map(|d| d.id.clone()).collect());
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>, area: Rect) {
        let plan = &state.plan();
        let area = Rect {
            x: area.x + 1,
            width: area.width.saturating_sub(1),
            ..area
        };
        // What only branches ask is under the rest, and can only be read. Whether it's what a search is for can't be told.
        let is_all = state.query.is_empty() && state.root.is_none();
        let (area, below) = match state.asked.as_ref().filter(|_| is_all) {
            Some(asked) => {
                let high = u16::try_from(asked.questions.len() + 2).unwrap_or(u16::MAX);
                let high = high.min(area.height / 2);
                let [area, below] = Layout::vertical([Constraint::Fill(1), Constraint::Length(high)]).areas(area);
                (area, Some((asked, below)))
            }
            None => (area, None),
        };
        if let Some((asked, below)) = below {
            let (heading, rest) = render::asked_heading(asked);
            let heading = Line::styled(Style::BOLD, heading).with(Style::DIM, rest);
            let rows = std::iter::once(heading).chain(asked.questions.iter().map(render::elsewhere));
            for (line, y) in rows.zip(below.y + 1..below.bottom()) {
                canvas.line(below.x, y, below.width, line);
            }
        }
        self.list.draw(canvas, area, 0, true, |_, id, width| {
            let Some(decision) = plan.get(id) else {
                return Line::default();
            };
            let waiting = if decision.is_open() {
                plan.held_up_by(decision)
            } else {
                0
            };
            let marks = holds_up(waiting).into_iter().collect();
            // What was decided is in its body, which is read only for the rows that show.
            let body = plan.body(decision);
            let outcome = section_of(&body, "Outcome")
                .and_then(|o| o.trim().lines().next())
                .map(Line::dim);
            render::fitted(
                plan,
                decision,
                width,
                Beside {
                    marks,
                    side: Some(outcome.unwrap_or_default()),
                    skip: &[Badge::Kind],
                    plain: true,
                },
            )
        });
        if self.list.is_empty() {
            let why = if state.plan().is_empty() || !state.query.is_empty() {
                nothing(state)
            } else {
                "No decisions to show.".to_owned()
            };
            canvas.nothing(area, &why);
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> bool {
        if key == Key::ENTER {
            self.list
                .chosen()
                .into_iter()
                .for_each(|id| state.open(ItemScreen::new(id)));
            return true;
        }
        self.list.moved(key)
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
