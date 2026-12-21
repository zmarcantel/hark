//! A choice.

use super::*;

/// Pick one of several.
pub struct Pick<T> {
    prompt: String,
    list: List<T>,
    words: Vec<String>,
    chosen: Accept<T>,
}

impl<T: PartialEq + Clone> Pick<T> {
    pub fn new(
        prompt: impl Into<String>,
        options: Vec<(T, String)>,
        current: Option<&T>,
        chosen: impl FnMut(&mut State, T) + 'static,
    ) -> Pick<T> {
        let (keys, words): (Vec<T>, Vec<String>) = options.into_iter().unzip();
        let mut list = List::of(keys);
        current.into_iter().for_each(|c| list.choose(c));
        let mut chosen = chosen;
        let chosen = move |state: &mut State, one| {
            chosen(state, one);
            true
        };
        Pick {
            prompt: prompt.into(),
            list,
            words,
            chosen: Box::new(chosen),
        }
    }
}

impl<T: PartialEq + Clone> Layer for Pick<T> {
    fn draw(&mut self, _: &State, canvas: &mut Canvas<'_>) {
        let many = cells(self.words.len()).min(16);
        let longest = self
            .words
            .iter()
            .map(|w| text::width(w))
            .max()
            .unwrap_or(0)
            .max(text::width(&self.prompt));
        let area = canvas.dialog(cells(longest + 10).clamp(40, WIDE), many + 2, "");
        let bold = canvas.theme.bold();
        let used = said(canvas, area, [Line::plain(&self.prompt)], bold) + 1;
        let rows = Rect {
            y: area.y + used,
            height: area.height.saturating_sub(used),
            ..area
        };
        let words = &self.words;
        self.list.draw(canvas, rows, 0, true, |n, _, _| {
            Line::plain(format!(" {}", words.get(n).map_or("", String::as_str)))
        });
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        match key {
            Key::ESCAPE => return Step::Close,
            Key::ENTER | Key::SPACE => {
                if let Some(one) = self.list.chosen().cloned() {
                    (self.chosen)(state, one);
                    return Step::Close;
                }
            }
            Key::UP | Key::DOWN => self.list.round(key == Key::DOWN),
            _ => {
                self.list.moved(key);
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
}
