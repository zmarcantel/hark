//! Commands.

use super::*;

/// The command palette: things done now and then, so that they don't need keys of their own.
pub struct Palette {
    typed: Typed,
    list: List<usize>,
    all: Vec<crate::palette::Command>,
}

impl Palette {
    pub fn new(state: &State) -> Palette {
        let all = crate::palette::commands(state);
        Palette {
            typed: Typed::line(""),
            list: List::of((0..all.len()).collect()),
            all,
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
        let rows = cells(2 * self.all.len()).min(canvas.area().height.saturating_sub(8));
        let area = canvas.dialog(WIDE + 10, rows + 2, "Commands");
        self.typed
            .draw_line(canvas, Rect { height: 1, ..area }, 0, true, "Search for commands…");
        let body = Rect {
            y: area.y + 2,
            height: area.height.saturating_sub(2),
            ..area
        };
        let theme = canvas.theme;
        let fit = usize::from(body.height / 2).max(1);
        let from = scrolled(0, self.list.cursor(), fit, self.list.len());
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
            let here = Rect { y, height: 2, ..body };
            if row == self.list.cursor() {
                canvas.fill(here, theme.cursor);
            }
            canvas.text(
                here.x + 1,
                y,
                here.width.saturating_sub(2),
                &command.title,
                theme.bold(),
            );
            canvas.line_over(
                here.x + 1,
                y + 1,
                here.width.saturating_sub(2),
                Line::dim(&command.about),
                Drawn::new(),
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
        if self.list.is_empty() {
            canvas.text(body.x + 1, body.y, body.width, "No command matches.", theme.faint());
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
