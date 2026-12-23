//! Yes or no.

use super::*;

pub struct Confirm {
    question: String,
    detail: String,
    yes: bool,
    /// A yes loses something: it's red, and has to be chosen.
    danger: bool,
    /// Said on escape, which then answers nothing. If there's none, escape is a no.
    left: Option<&'static str>,
    answer: Accept<bool>,
}

impl Confirm {
    /// `answer` is told what they said. Escape is a no, unless `or_say`.
    pub fn new(
        question: impl Into<String>,
        detail: impl Into<String>,
        answer: impl FnMut(&mut State, bool) + 'static,
    ) -> Confirm {
        let mut answer = answer;
        let answer = move |state: &mut State, yes| {
            answer(state, yes);
            true
        };
        Confirm {
            question: question.into(),
            detail: detail.into(),
            yes: true,
            danger: false,
            left: None,
            answer: Box::new(answer),
        }
    }

    /// For what loses work, or what undo doesn't take back: enter alone is a no.
    pub fn danger(self) -> Confirm {
        Confirm {
            yes: false,
            danger: true,
            ..self
        }
    }

    /// For the last step of something longer, where a no still goes ahead: escape gives all of it up, and
    /// says so.
    pub fn or_say(self, left: &'static str) -> Confirm {
        Confirm {
            left: Some(left),
            ..self
        }
    }
}

/// Asks whether to close something that would lose what's typed in it. Whoever asks looks for the answer
/// once it's back in front.
#[derive(Debug, Clone, Default)]
pub struct Leaving(std::rc::Rc<std::cell::Cell<bool>>);

impl Leaving {
    pub fn ask(&self, state: &mut State, question: &str, lost: &str) {
        let said = self.0.clone();
        state.open(Confirm::new(question, lost, move |_, yes| said.set(yes)).danger());
    }

    pub fn agreed(&self) -> bool {
        self.0.get()
    }
}

impl Layer for Confirm {
    fn draw(&mut self, _: &State, canvas: &mut Canvas<'_>) {
        let detail = lines_of(&self.detail);
        let wide = WIDE.min(canvas.area().width.saturating_sub(2)).saturating_sub(6);
        let area = canvas.dialog(
            WIDE,
            high(&lines_of(&self.question), wide) + high(&detail, wide) + 3,
            "",
        );
        let theme = canvas.theme;
        let used = canvas.question(area, &self.question);
        let rest = Rect {
            y: area.y + used,
            height: area.height.saturating_sub(used + 2),
            ..area
        };
        said(canvas, rest, detail, theme.faint());
        let y = area.bottom().saturating_sub(1);
        let answers = [
            ("Yes", Key(Modifiers::NONE, Code::Char('y')), true),
            ("No", Key(Modifiers::NONE, Code::Char('n')), false),
        ]
        .map(|(word, key, yes)| Choice {
            word: word.to_owned(),
            chosen: yes == self.yes,
            danger: yes && self.danger,
            hit: Hit::Key(key),
        });
        let x = canvas.choices(Rect { y, height: 1, ..area }, true, answers);
        let keys = if self.left.is_some() {
            "y or n · escape cancels"
        } else {
            "y or n · escape says no"
        };
        let rest = Rect {
            x: x + 1,
            width: area.right().saturating_sub(x + 1),
            ..area
        };
        canvas.keys(rest, keys);
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        let yes = match key {
            Key::ESCAPE if self.left.is_some() => {
                self.left.into_iter().for_each(|said| state.tell(said));
                return Step::Close;
            }
            Key(Modifiers::NONE, Code::Char('y')) => true,
            Key(Modifiers::NONE, Code::Char('n')) | Key::ESCAPE => false,
            Key::ENTER | Key::SPACE => self.yes,
            Key::LEFT | Key::RIGHT | Key::TAB | Key::BACK_TAB => {
                self.yes = !self.yes;
                return Step::Stay;
            }
            _ => return Step::Stay,
        };
        (self.answer)(state, yes);
        Step::Close
    }
}
