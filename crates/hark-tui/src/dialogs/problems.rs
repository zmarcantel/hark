//! Problems.

use super::*;

/// What `check` reports, errors first. Enter opens the item that one is in.
pub struct Problems {
    list: List<Problem>,
}

impl Problems {
    pub fn new(state: &State) -> Problems {
        let mut report = state.plan().full_report();
        report.extend(state.questions.clone());
        Problems {
            list: List::of([report.errors(), report.warnings()].concat()),
        }
    }

    fn item(&self, state: &State) -> Option<ItemId> {
        state.plan().get(self.list.chosen()?.id()?).map(|i| i.id.clone())
    }
}

impl Layer for Problems {
    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let close = format!("{} or escape to close", state.key_for(Global::Problems));
        if self.list.is_empty() {
            let area = canvas.dialog(WIDE, 3, "Problems");
            let none =
                Line::styled(Style::color(Color::Green), "None.").and(" check finds nothing wrong with the plan.");
            canvas.line(area.x, area.y, area.width, none);
            let faint = canvas.theme.faint();
            canvas.text(area.x, area.y + 2, area.width, &close, faint);
            return;
        }
        let wide = 120.min(canvas.area().width.saturating_sub(2)).saturating_sub(6);
        // All of the one the cursor is on: a row has room for only the start of most.
        let whole = self
            .list
            .chosen()
            .map(|p| Line::plain(p.to_string()).wrapped(wide.into()))
            .unwrap_or_default();
        let below = cells(whole.len()).min(8) + 3;
        let many = cells(self.list.len())
            .min(canvas.area().height.saturating_sub(below + 6))
            .max(1);
        let area = canvas.dialog(120, many + below, &format!("Problems ({})", self.list.len()));
        let rows = Rect {
            height: many.min(area.height),
            ..area
        };
        self.list.draw(canvas, rows, 0, true, |_, problem, _| {
            let name = problem.id().unwrap_or(&problem.place);
            let (style, word) = match problem.severity {
                report::Severity::Error => (Style::WARN, "error"),
                report::Severity::Warning => (Style::color(Color::Yellow), "warning"),
            };
            Line::styled(style, format!("{word:<9}"))
                .and(text::fit(name, 12))
                .pad(22)
                .and(" ")
                .and(&problem.message)
        });
        let rest = Rect {
            y: rows.bottom() + 1,
            height: area.bottom().saturating_sub(rows.bottom() + 1),
            ..area
        };
        for (line, y) in whole.into_iter().zip(rest.y..rest.bottom().saturating_sub(2)) {
            canvas.line(rest.x, y, rest.width, line);
        }
        let faint = canvas.theme.faint();
        canvas.text(
            area.x,
            area.bottom().saturating_sub(1),
            area.width,
            &format!("enter opens the item · {close}"),
            faint,
        );
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        if key == Key::ESCAPE
            || state
                .keymap
                .action(key, |a| a == Action::Global(Global::Problems))
                .is_some()
        {
            return Step::Close;
        }
        if key == Key::ENTER {
            if let Some(id) = self.item(state) {
                state.open(ItemScreen::new(&id));
                return Step::Close;
            }
            return Step::Stay;
        }
        self.list.moved(key);
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        match hit {
            Hit::Row { row, .. } if self.list.clicked(*row) => self.key(state, Key::ENTER),
            _ => Step::Stay,
        }
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        self.list.wheel(down);
    }
}
