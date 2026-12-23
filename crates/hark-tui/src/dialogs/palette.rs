//! Commands.

use super::*;

/// The command palette: things done now and then, so that they don't need keys of their own.
pub struct Palette {
    typed: Typed,
    list: List<usize>,
    all: Vec<crate::palette::Command>,
    /// How many there's room for.
    page: usize,
}

impl Palette {
    pub fn new(state: &State) -> Palette {
        let all = crate::palette::commands(state);
        Palette {
            typed: Typed::line(""),
            list: List::of((0..all.len()).collect()),
            all,
            page: 1,
        }
    }

    /// Those with every word typed, or each of its letters in order, best first.
    fn look(&mut self) {
        let typed = self.typed.text().to_lowercase();
        let words: Vec<&str> = typed.split_whitespace().collect();
        let letters = |title: &str| {
            let mut rest = title.chars();
            typed
                .chars()
                .filter(|c| !c.is_whitespace())
                .all(|c| rest.any(|t| t == c))
        };
        let rank = |(n, c): (usize, &crate::palette::Command)| {
            let (title, about) = (c.title.to_lowercase(), c.about.to_lowercase());
            let all = |text: &str| words.iter().all(|w| text.contains(w));
            let rank = if title.starts_with(typed.trim()) {
                0
            } else if all(&title) {
                1
            } else if letters(&title) {
                2
            } else if all(&about) {
                3
            } else {
                return None;
            };
            Some((rank, n))
        };
        let mut found: Vec<(usize, usize)> = self.all.iter().enumerate().filter_map(rank).collect();
        found.sort_unstable();
        self.list = List::of(found.into_iter().map(|(_, n)| n).collect());
    }
}

impl Layer for Palette {
    fn typing(&self) -> bool {
        true
    }

    fn draw(&mut self, _: &State, canvas: &mut Canvas<'_>) {
        let rows = cells(2 * self.all.len()).min(canvas.area().height.saturating_sub(10).max(2));
        let area = canvas.dialog(WIDE + 10, rows + 4, "Commands");
        self.typed
            .draw_line(canvas, Rect { height: 1, ..area }, 0, true, "Search for commands…");
        // In a short window the commands matter more than the line of keys.
        let keys = if area.height >= 6 { 2 } else { 0 };
        let body = Rect {
            y: area.y + 2,
            height: area.height.saturating_sub(2 + keys),
            ..area
        };
        let theme = canvas.theme;
        let fit = usize::from(body.height / 2).max(1);
        let from = scrolled(0, self.list.cursor(), fit, self.list.len());
        let more = self.list.len() > fit;
        let wide = body.width.saturating_sub(if more { 2 } else { 0 });
        for ((row, n), y) in self
            .list
            .keys()
            .iter()
            .enumerate()
            .skip(from)
            .zip((body.y..body.bottom().saturating_sub(1)).step_by(2))
        {
            let Some(command) = self.all.get(*n) else {
                continue;
            };
            let here = Rect {
                y,
                width: wide,
                height: 2,
                ..body
            };
            if row == self.list.cursor() {
                canvas.fill(here, Behind::Cursor);
            }
            canvas.text(
                here.x + 1,
                y,
                here.width.saturating_sub(2),
                &command.title,
                theme.bold(),
            );
            canvas.line(
                here.x + 1,
                y + 1,
                here.width.saturating_sub(2),
                Line::dim(&command.about),
            );
            canvas.hit(
                here,
                Hit::Row {
                    list: 0,
                    row,
                    column: 0,
                },
            );
        }
        let bar = Rect {
            height: cells(2 * fit).min(body.height),
            ..body
        };
        canvas.scroll_bar(bar, 2 * from, 2 * self.list.len());
        if keys > 0 {
            canvas.keys(area, "↑↓ choose · enter runs it · escape closes");
        }
        self.page = fit;
        if self.list.is_empty() {
            let rows = Rect { x: body.x + 1, ..body };
            canvas.nothing(rows, "No command matches.");
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        match key {
            Key::ESCAPE | Key(Modifiers::CTRL, Code::Char('p')) => return Step::Close,
            Key::ENTER => {
                if let Some(command) = self.list.chosen().and_then(|n| self.all.get(*n)) {
                    (command.run)(state);
                    return Step::Close;
                }
            }
            Key::UP | Key::DOWN => self.list.round(key == Key::DOWN),
            Key::PAGE_UP => self.list.go_to(self.list.cursor().saturating_sub(self.page)),
            Key::PAGE_DOWN => self.list.go_to(self.list.cursor() + self.page),
            _ => {
                let before = self.typed.text();
                self.typed.key(key);
                if self.typed.text() != before {
                    self.look();
                }
            }
        }
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        let Hit::Row { row, .. } = hit else {
            return Step::Stay;
        };
        self.list.clicked(*row);
        self.key(state, Key::ENTER)
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        self.list.wheel(down);
    }

    fn paste(&mut self, _: &mut State, text: &str) {
        self.typed.insert(text);
        self.look();
    }
}
