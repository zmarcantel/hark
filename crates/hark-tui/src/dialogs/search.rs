//! The search.

use super::*;

/// The search that every view filters by. It says as you type how many items match, or what's wrong and
/// where, and lists every way to finish the word being typed.
pub struct Search {
    typed: Typed,
    choices: Choices,
    /// What's said under it, and where in the text the problem is.
    feedback: Vec<Line>,
}

const SEARCH_HELP: [&str; 2] = [
    "words match anywhere · label: status: kind: id: in: is: title: text:",
    "and or not - ( ) · empty clears",
];

impl Search {
    pub fn new(state: &mut State) -> Search {
        let mut out = Search {
            typed: Typed::line(&state.query),
            choices: Choices::default(),
            feedback: Vec::new(),
        };
        out.look(state);
        out
    }

    fn look(&mut self, state: &mut State) {
        self.choices.set(completions(state.plan(), &self.typed.text()));
        self.say(state, false);
    }

    fn say(&mut self, state: &mut State, entering: bool) -> bool {
        let text = self.typed.text();
        let counted = state.count(&text);
        let word = text
            .rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | ')'))
            .next()
            .unwrap_or_default();
        self.feedback = match &counted {
            Ok(_) if text.trim().is_empty() => vec![Line::dim("no search: everything shows")],
            Ok(Some(n)) => vec![matching(*n)],
            Ok(None) => Vec::new(),
            // In the middle of a word, with the choices listed: not a mistake yet.
            Err(_) if !entering && !self.choices.is_empty() && word.contains(':') => {
                vec![Line::dim("tab picks the highlighted one")]
            }
            Err(e) => {
                let mut lines = vec![Line::styled(Style::WRONG, e.to_string())];
                if let Some(at) = e.position {
                    let before = text::width(text::slice_to(&text, at));
                    lines.push(Line::dim(&text));
                    lines.push(Line::plain(" ".repeat(before)).with(Style::WRONG, "^"));
                }
                lines
            }
        };
        counted.is_ok()
    }
}

fn matching(many: usize) -> Line {
    let matches = if many == 1 { "matches" } else { "match" };
    Line::styled(Style::GOOD, format!("{} {matches}", text::count(many, "item")))
}

impl Layer for Search {
    fn arrived(&mut self, _: &mut State, found: &Found) {
        if let Found::Count { query, many } = found
            && *query == self.typed.text()
        {
            self.feedback = vec![matching(*many)];
        }
    }

    /// A count that was on its way when the plan changed is of the plan before.
    fn refresh(&mut self, state: &mut State, _: bool) -> Step {
        self.say(state, false);
        Step::Stay
    }

    fn typing(&self) -> bool {
        true
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>) {
        let area = canvas.dialog(WIDE, 2 + self.choices.height() + 4 + 3, "Search");
        let theme = canvas.theme;
        let typed = Rect { height: 1, ..area };
        self.typed.draw_line(
            canvas,
            typed,
            0,
            true,
            "wal   label:io is:ready   (kind:task or kind:decision) -status:done",
        );
        let list = Rect {
            y: area.y + 1,
            height: self.choices.height().min(area.height.saturating_sub(1)),
            ..area
        };
        self.choices.draw(canvas, list, 1);
        let rest = Rect {
            y: list.bottom() + 1,
            height: area.bottom().saturating_sub(list.bottom() + 1),
            ..area
        };
        let counting = state.spinner(Work::Count).filter(|_| self.feedback.is_empty());
        let counting = counting.map(|turning| Line::busy(turning, "counting"));
        for (line, y) in self.feedback.iter().chain(&counting).zip(rest.y..rest.bottom()) {
            canvas.line(rest.x, y, rest.width, line.clone());
        }
        let help = Rect {
            y: area.bottom().saturating_sub(3),
            height: 2,
            ..area
        };
        if help.y >= rest.y + cells(self.feedback.len()) {
            said(canvas, help, SEARCH_HELP.map(Line::plain), theme.faint());
        }
        canvas.keys(area, "tab completes · ↑↓ choose · enter applies · escape cancels");
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        match key {
            Key::ESCAPE => return Step::Close,
            Key::ENTER => {
                if self.say(state, true) {
                    state.search_for(&self.typed.text());
                    return Step::Close;
                }
            }
            Key::TAB => {
                if let Some(chosen) = self.choices.chosen().map(str::to_owned) {
                    let text = self.typed.text();
                    let word = text
                        .rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"'))
                        .next()
                        .unwrap_or_default();
                    self.typed.key(Key::END);
                    self.typed.complete(word.trim_start_matches('-').len(), &chosen);
                    self.look(state);
                }
            }
            _ if self.choices.moved(key) => {}
            _ => {
                let before = self.typed.text();
                self.typed.key(key);
                if self.typed.text() != before {
                    self.look(state);
                }
            }
        }
        Step::Stay
    }

    fn click(&mut self, state: &mut State, hit: &Hit) -> Step {
        match hit {
            Hit::Text { column, .. } => self.typed.pointed_at(0, *column),
            Hit::Row { row, .. } => {
                self.choices.clicked(*row);
                return self.key(state, Key::TAB);
            }
            _ => {}
        }
        Step::Stay
    }

    fn paste(&mut self, state: &mut State, text: &str) {
        self.typed.insert(text);
        self.look(state);
    }
}
