//! Open work in columns by how deep its requirements go: everything in a column can start once the
//! columns before it are done. Order only, no time.

use ratatui::layout::Rect;

use super::{View, outline::nothing};
use crate::{
    canvas::{Canvas, Hit, cells, scrolled},
    item::ItemScreen,
    jobs::{Found, Work},
    keys::Key,
    state::{BIG, State, Wheel},
};
use hark_core::{
    format::item::ItemId,
    plan::schedule,
    show::render,
    show::style::{Color, Line, Style},
};

/// Columns a step takes, with the gap after it.
const WIDE: usize = 36;

#[derive(Default)]
pub struct Stack {
    steps: Vec<Vec<ItemId>>,
    column: usize,
    row: usize,
    /// The first row and column drawn.
    from: (usize, usize),
    height: usize,
}

impl Stack {
    fn many(&self) -> usize {
        self.steps.get(self.column).map_or(0, Vec::len)
    }

    /// To a place, or the last one before it that has an item.
    fn go_to(&mut self, row: usize, column: usize) {
        self.column = column.min(self.steps.len().saturating_sub(1));
        self.row = row.min(self.many().saturating_sub(1));
    }

    fn show(&mut self, state: &State, levels: &[Vec<hark_core::plan::Row>]) {
        let had = self.chosen().cloned();
        let shown = |step: &Vec<_>| -> Vec<ItemId> {
            step.iter()
                .filter_map(|r| state.plan().at(*r))
                .filter(|i| state.is_shown(i))
                .map(|i| i.id.clone())
                .collect()
        };
        self.steps = levels.iter().map(shown).filter(|s| !s.is_empty()).collect();
        let places = || {
            self.steps
                .iter()
                .enumerate()
                .flat_map(|(c, s)| s.iter().enumerate().map(move |(r, id)| (r, c, id)))
        };
        let (row, column) = had
            .and_then(|had| places().find(|(_, _, id)| **id == had))
            .map_or((0, 0), |(r, c, _)| (r, c));
        self.go_to(row, column);
    }

    fn chosen(&self) -> Option<&ItemId> {
        self.steps.get(self.column).and_then(|s| s.get(self.row))
    }
}

impl View for Stack {
    fn refresh(&mut self, state: &mut State) {
        if state.plan().len() < BIG {
            let levels = schedule::levels(state.plan());
            return self.show(state, &levels);
        }
        self.steps.clear();
        state.spawn(Work::Steps, |plan| Found::Steps(schedule::levels(plan)));
    }

    fn arrived(&mut self, state: &mut State, found: &Found) {
        if let Found::Steps(levels) = found {
            self.show(state, levels);
        }
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>, area: Rect) {
        let theme = canvas.theme;
        if let Some(turning) = state.spinner(Work::Steps).filter(|_| self.steps.is_empty()) {
            let said = Line::styled(Style::color(Color::Cyan), turning).with(Style::DIM, " working out the steps");
            canvas.line(area.x + 1, area.y + 1, area.width.saturating_sub(1), said);
            return;
        }
        if self.steps.is_empty() {
            canvas.line(
                area.x + 1,
                area.y + 1,
                area.width.saturating_sub(1),
                Line::dim(nothing(state)),
            );
            return;
        }
        self.height = usize::from(area.height.saturating_sub(1));
        let across = (usize::from(area.width) / WIDE).max(1);
        self.from = (
            scrolled(
                self.from.0,
                self.row,
                self.height,
                self.steps.iter().map(Vec::len).max().unwrap_or(0),
            ),
            scrolled(self.from.1, self.column, across, self.steps.len()),
        );
        for (k, (column, step)) in self
            .steps
            .iter()
            .enumerate()
            .skip(self.from.1)
            .take(across + 1)
            .enumerate()
        {
            let x = area.x + cells(k * WIDE);
            let room = area.right().saturating_sub(x).min(cells(WIDE));
            let title = Line::styled(
                Style {
                    bold: true,
                    ..Style::DIM
                },
                format!(" Step {}", column + 1),
            )
            .with(Style::DIM, format!("  {}", step.len()));
            canvas.line(x, area.y, room, title);
            for ((row, id), y) in step.iter().enumerate().skip(self.from.0).zip(area.y + 1..area.bottom()) {
                let Some(item) = state.plan().get(id) else {
                    continue;
                };
                let here = Rect {
                    x,
                    y,
                    width: room.saturating_sub(1),
                    height: 1,
                };
                if (row, column) == (self.row, self.column) {
                    canvas.fill(here, theme.cursor);
                }
                canvas.line(x + 1, y, room.saturating_sub(2), render::head(item));
                canvas.hit(here, Hit::Row { list: 0, row, column });
            }
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> bool {
        let page = self.height.saturating_sub(1).max(1);
        match key {
            Key::UP => self.go_to(self.row.saturating_sub(1), self.column),
            Key::DOWN => self.go_to(self.row + 1, self.column),
            Key::LEFT => self.go_to(self.row, self.column.saturating_sub(1)),
            Key::RIGHT => self.go_to(self.row, self.column + 1),
            Key::PAGE_UP => self.go_to(self.row.saturating_sub(page), self.column),
            Key::PAGE_DOWN => self.go_to(self.row + page, self.column),
            Key::HOME => self.go_to(0, self.column),
            Key::END => self.go_to(usize::MAX, self.column),
            Key::ENTER => self.chosen().into_iter().for_each(|id| state.open(ItemScreen::new(id))),
            _ => return false,
        }
        true
    }

    fn click(&mut self, state: &mut State, hit: &Hit) {
        let Hit::Row { row, column, .. } = hit else {
            return;
        };
        if (*row, *column) == (self.row, self.column) {
            self.key(state, Key::ENTER);
        }
        self.go_to(*row, *column);
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        self.go_to(
            if down { self.row + 3 } else { self.row.saturating_sub(3) },
            self.column,
        );
    }

    fn current(&self, _: &State) -> Option<ItemId> {
        self.chosen().cloned()
    }
}
