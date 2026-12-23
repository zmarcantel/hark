//! A line of text.

use super::*;

/// Ask for a line of text.
pub struct Ask {
    prompt: String,
    hint: String,
    typed: Typed,
    accept: Accept<String>,
    /// Said if it's left without an answer.
    left: Option<&'static str>,
    /// What leaving it would lose besides this line, if anything: it asks first.
    lost: Option<&'static str>,
    leaving: Leaving,
}

impl Ask {
    pub fn new(
        prompt: impl Into<String>,
        value: &str,
        hint: impl Into<String>,
        accept: impl FnMut(&mut State, String) -> bool + 'static,
    ) -> Ask {
        Ask {
            prompt: prompt.into(),
            hint: hint.into(),
            typed: Typed::line(value),
            accept: Box::new(accept),
            left: None,
            lost: None,
            leaving: Leaving::default(),
        }
    }

    pub fn or_say(self, left: &'static str) -> Ask {
        Ask {
            left: Some(left),
            ..self
        }
    }

    /// For a later step of something longer.
    pub fn or_lose(self, lost: &'static str) -> Ask {
        Ask {
            lost: Some(lost),
            ..self
        }
    }

    fn leave(&self, state: &mut State) -> Step {
        self.left.into_iter().for_each(|said| state.tell(said));
        Step::Close
    }
}

impl Layer for Ask {
    fn typing(&self) -> bool {
        true
    }

    fn unsaved(&self) -> bool {
        self.lost.is_some()
    }

    fn refresh(&mut self, state: &mut State, top: bool) -> Step {
        if top && self.leaving.agreed() {
            self.leave(state)
        } else {
            Step::Stay
        }
    }

    fn draw(&mut self, _: &State, canvas: &mut Canvas<'_>) {
        let hint = lines_of(&self.hint);
        let wide = WIDE.min(canvas.area().width.saturating_sub(2)).saturating_sub(6);
        let prompt = lines_of(&self.prompt);
        let area = canvas.dialog(WIDE, high(&prompt, wide) + high(&hint, wide) + 3, "");
        let theme = canvas.theme;
        let used = said(canvas, area, prompt, theme.bold()) + 1;
        let typed = Rect {
            y: (area.y + used).min(area.bottom().saturating_sub(1)),
            height: 1,
            ..area
        };
        self.typed.draw_line(canvas, typed, 0, true, "");
        let rest = Rect {
            y: typed.y + 2,
            height: area.bottom().saturating_sub(typed.y + 2),
            ..area
        };
        said(canvas, rest, hint, theme.faint());
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        match key {
            Key::ESCAPE => match self.lost {
                Some(lost) => self.leaving.ask(state, "Leave this unfinished?", lost),
                None => return self.leave(state),
            },
            Key::ENTER if (self.accept)(state, self.typed.text()) => return Step::Close,
            Key::ENTER => {}
            _ => {
                self.typed.key(key);
            }
        }
        Step::Stay
    }

    fn click(&mut self, _: &mut State, hit: &Hit) -> Step {
        if let Hit::Text { column, .. } = hit {
            self.typed.pointed_at(0, *column);
        }
        Step::Stay
    }

    fn paste(&mut self, _: &mut State, text: &str) {
        self.typed.insert(text.trim_end_matches('\n'));
    }
}
