//! People, and teams.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    People,
    /// Teams, by any part of their names.
    Teams,
}

impl Of {
    fn like(self, state: &State, start: &str, gone_too: bool) -> Vec<(String, String)> {
        if self == Of::People {
            return anyone_like(state, start, gone_too);
        }
        let teams = state.plan().teams.iter().flat_map(|t| t.in_order());
        let found =
            teams.filter(|t| t.name.starts_with(start) || t.name.split('.').any(|part| part.starts_with(start)));
        found.map(|t| (t.name.clone(), text::join(&t.members, ", "))).collect()
    }

    fn has(self, state: &State, name: &str) -> bool {
        match self {
            Of::People => state.plan().people.as_ref().is_some_and(|p| p.contains(name)),
            Of::Teams => state.plan().teams.as_ref().is_some_and(|t| t.named(name).is_some()),
        }
    }
}

/// Choose people by handle, with everyone whose handle, name, or username starts with what's being
/// typed listed under it. `me` is you.
pub struct Choose {
    of: Of,
    prompt: String,
    typed: Typed,
    choices: Choices,
    feedback: Line,
    me: Option<Handle>,
    single: bool,
    /// What enter does, if it's not to save: then nobody is no answer.
    enter: Option<&'static str>,
    accept: Accept<Vec<String>>,
}

/// Everyone who hasn't left whose handle, name, or username starts like this, and who that is.
pub fn people_like(state: &State, start: &str) -> Vec<(String, String)> {
    anyone_like(state, start, false)
}

fn anyone_like(state: &State, start: &str, gone_too: bool) -> Vec<(String, String)> {
    let plan = state.plan();
    let found = plan.people.iter().flat_map(|p| p.like(start));
    let found = found.filter(|f| gone_too || !f.person.is_gone(plan.today));
    found.map(|f| (f.person.handle.clone(), f.hint())).collect()
}

impl Choose {
    pub fn new(
        state: &State,
        prompt: impl Into<String>,
        current: &[String],
        single: bool,
        accept: impl FnMut(&mut State, Vec<String>) + 'static,
    ) -> Choose {
        Choose::of(Of::People, state, prompt.into(), current, single, accept)
    }

    /// The same, of teams.
    pub fn teams(
        state: &State,
        prompt: impl Into<String>,
        current: &[String],
        single: bool,
        accept: impl FnMut(&mut State, Vec<String>) + 'static,
    ) -> Choose {
        Choose::of(Of::Teams, state, prompt.into(), current, single, accept)
    }

    fn of(
        of: Of,
        state: &State,
        prompt: String,
        current: &[String],
        single: bool,
        accept: impl FnMut(&mut State, Vec<String>) + 'static,
    ) -> Choose {
        let mut accept = accept;
        let accept = move |state: &mut State, who| {
            accept(state, who);
            true
        };
        let typed = Typed::line(&current.join(" "));
        let me = state.me().ok().filter(|_| of == Of::People);
        let mut out = Choose {
            of,
            prompt,
            typed,
            choices: Choices::default(),
            feedback: Line::default(),
            me,
            single,
            enter: None,
            accept: Box::new(accept),
        };
        out.look(state);
        out
    }

    /// To do something about someone, who may have left.
    pub fn enter(self, state: &State, enter: &'static str) -> Choose {
        let mut out = Choose {
            enter: Some(enter),
            ..self
        };
        out.look(state);
        out.feedback = Line::default();
        out
    }

    /// The word being typed, as a handle is written, and those before it.
    fn words(&self) -> (String, Vec<String>) {
        let text = self.typed.text();
        let mut words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        let last = if text.ends_with(' ') { None } else { words.pop() };
        (last.unwrap_or_default().trim_start_matches('@').to_lowercase(), words)
    }

    fn look(&mut self, state: &State) {
        let (start, there) = self.words();
        let mut found = Vec::new();
        if let Some(me) = self
            .me
            .as_ref()
            .filter(|m| ME.starts_with(&start) && !there.iter().any(|w| w == ME || w == m.as_str()))
        {
            let label = state
                .plan()
                .people
                .as_ref()
                .and_then(|p| p.get(me))
                .map_or_else(|| me.to_string(), |p| p.label());
            found.push((ME.to_owned(), format!("you, {label}")));
        }
        found.extend(
            self.of
                .like(state, &start, self.enter.is_some())
                .into_iter()
                .filter(|(h, _)| !there.contains(h)),
        );
        self.choices.set(found);
        self.check(state, false);
    }

    /// The handles typed, or None and why not. A half-typed last word isn't a mistake until enter.
    fn check(&mut self, state: &State, entering: bool) -> Option<Vec<String>> {
        let wrong = |said: String| Line::styled(Style::WRONG, said);
        let text = self.typed.text();
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut handles: Vec<String> = Vec::new();
        for (n, word) in words.iter().enumerate() {
            let mut word = word.trim_start_matches('@').to_lowercase();
            if word == ME && self.of == Of::People {
                let Some(me) = &self.me else {
                    self.feedback = wrong("can't tell who 'me' is: add your git email to people.yml".to_owned());
                    return None;
                };
                word = me.to_string();
            }
            if !self.of.has(state, &word) {
                let typing = !entering && !text.ends_with(' ') && !self.choices.is_empty() && n + 1 == words.len();
                self.feedback = if typing {
                    Line::dim("tab picks the highlighted one")
                } else {
                    wrong(match self.of {
                        Of::People => format!("no one called {word} in people.yml"),
                        Of::Teams => format!("no team called {word} in teams.yml"),
                    })
                };
                return None;
            }
            if !handles.contains(&word) {
                handles.push(word);
            }
        }
        if self.single && handles.len() > 1 {
            self.feedback = wrong("just one".to_owned());
            return None;
        }
        self.feedback = if handles.is_empty() && self.enter.is_none() {
            Line::dim(match self.of {
                Of::People => "empty: nobody",
                Of::Teams => "empty: none",
            })
        } else {
            Line::default()
        };
        Some(handles)
    }
}

impl Layer for Choose {
    fn typing(&self) -> bool {
        true
    }

    fn draw(&mut self, _: &State, canvas: &mut Canvas<'_>) {
        let area = canvas.dialog(WIDE, self.choices.height() + 7, "");
        let used = canvas.question(area, &self.prompt);
        let typed = Rect {
            y: area.y + used,
            height: 1,
            ..area
        };
        let hint = match (self.of, self.single) {
            (Of::People, true) => "a handle, or me",
            (Of::People, false) => "handles, like ana ben, or me",
            (Of::Teams, true) => "a team",
            (Of::Teams, false) => "teams, like ux.mobile ads",
        };
        self.typed.draw_line(canvas, typed, 0, true, hint);
        let list = Rect {
            y: typed.y + 1,
            height: self.choices.height().min(area.bottom().saturating_sub(typed.y + 5)),
            ..area
        };
        self.choices.draw(canvas, list, 1);
        if list.bottom() + 2 < area.bottom() {
            canvas.line(area.x, list.bottom() + 1, area.width, self.feedback.clone());
        }
        canvas.keys(
            area,
            &match self.enter {
                Some(does) => format!("tab completes · ↑↓ choose · enter {does} · escape cancels"),
                None => "tab completes · ↑↓ choose · enter saves · empty clears · escape cancels".to_owned(),
            },
        );
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        match key {
            Key::ESCAPE => return Step::Close,
            Key::ENTER => {
                if let Some(handles) = self.check(state, true) {
                    (self.accept)(state, handles);
                    return Step::Close;
                }
            }
            Key::TAB => {
                if let Some(chosen) = self.choices.chosen().map(str::to_owned) {
                    let (_, mut words) = self.words();
                    words.push(chosen);
                    self.typed
                        .replace_all(&format!("{}{}", words.join(" "), if self.single { "" } else { " " }));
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
