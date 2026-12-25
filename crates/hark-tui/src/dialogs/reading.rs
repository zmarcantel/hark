//! Things to read.

use super::*;

/// A page of text to scroll through: the keys, or every message so far.
pub struct Reading {
    title: String,
    hint: String,
    lines: Vec<(Line, Line)>,
    /// The room the first column takes.
    first: usize,
    closes: Option<Action>,
    offset: usize,
    height: usize,
    most: usize,
    wide: u16,
}

impl Reading {
    /// Every message this session, newest first.
    pub fn messages(state: &State) -> Reading {
        let style = |s: MessageLevel| match s {
            MessageLevel::Information => Style::PLAIN,
            MessageLevel::Warning => Style::WARNING,
            MessageLevel::Error => Style::WRONG,
        };
        let mut lines = Vec::new();
        for Message { at, severity, text } in state.messages.all.iter().rev() {
            let at = at.to_zoned_datetime(state.plan().zone.clone()).strftime("%H:%M:%S");
            let mut head = Line::dim(format!("{at}  ")).with(style(*severity), severity.word());
            for said in text.lines() {
                lines.push((std::mem::take(&mut head), Line::plain(said)));
            }
        }
        if lines.is_empty() {
            lines.push((Line::default(), Line::dim("Nothing yet.")));
        }
        let title = format!("Messages ({})", state.messages.all.len());
        Reading::new(title, lines, 23, Action::Global(Global::Messages), 120, state)
    }

    fn new(
        title: String,
        lines: Vec<(Line, Line)>,
        first: usize,
        closes: impl Into<Option<Action>>,
        wide: u16,
        state: &State,
    ) -> Reading {
        let closes = closes.into();
        let hint = match closes {
            Some(action) => format!("{} or escape closes", state.key_for(action)),
            None => "escape closes".to_owned(),
        };
        Reading {
            title,
            hint,
            lines,
            first,
            closes,
            offset: 0,
            height: 0,
            most: 0,
            wide,
        }
    }

    /// How much work everyone has, or the teams that are shown and who is in them.
    pub fn workload(state: &State) -> Reading {
        let plan = state.plan();
        let view = state.view();
        let all = workload(plan, view.as_ref(), None, &|_| true);
        let lines = show::workload::lines(plan, &all);
        let lines = lines.into_iter().map(|line| (Line::default(), line)).collect();
        let title = view.map_or_else(
            || "Workload".to_owned(),
            |v| format!("Workload of {}", v.names().join(", ")),
        );
        Reading::new(title, lines, 0, None, 120, state)
    }

    /// Every key, with whatever it is now: your config's, or ours.
    pub fn keys(state: &State) -> Reading {
        let mut lines = Vec::new();
        for (title, rows) in EVERY_KEY {
            if !lines.is_empty() {
                lines.push((Line::default(), Line::default()));
            }
            lines.push((Line::styled(Style::BOLD, *title), Line::default()));
            lines.extend(rows.iter().map(|(pressed, what)| {
                let key = pressed.said(|action| state.key_for(action));
                (Line::styled(Style::CHOSEN, key), Line::plain(*what))
            }));
        }
        Reading::new(
            "Keys".to_owned(),
            lines,
            14,
            Action::Global(Global::Keys),
            WIDE + 6,
            state,
        )
    }
}

impl Layer for Reading {
    fn draw(&mut self, _: &State, canvas: &mut Canvas<'_>) {
        let wide = usize::from(self.wide.min(canvas.area().width.saturating_sub(2)).saturating_sub(8));
        let room = wide.saturating_sub(self.first + 2).max(8);
        let mut rows = Vec::new();
        for (head, said) in &self.lines {
            let mut head = head.clone();
            for line in said.clone().wrapped(room) {
                rows.push(std::mem::take(&mut head).pad(self.first).and("  ").join(line));
            }
        }
        let area = canvas.dialog(self.wide, cells(rows.len()) + 2, &self.title);
        let list = Rect {
            height: area.height.saturating_sub(2),
            ..area
        };
        self.height = list.height.into();
        self.most = rows.len().saturating_sub(self.height);
        self.offset = self.offset.min(self.most);
        for (line, y) in rows.iter().skip(self.offset).zip(list.y..list.bottom()) {
            canvas.line(list.x, y, list.width.saturating_sub(2), line.clone());
        }
        canvas.scroll_bar(list, self.offset, rows.len());
        canvas.keys(area, &self.hint);
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        if key == Key::ESCAPE || state.keymap.action(key, |a| Some(a) == self.closes).is_some() {
            return Step::Close;
        }
        let page = self.height.saturating_sub(1).max(1);
        self.offset = match key {
            Key::UP => self.offset.saturating_sub(1),
            Key::DOWN => self.offset + 1,
            Key::PAGE_UP => self.offset.saturating_sub(page),
            Key::PAGE_DOWN | Key::SPACE => self.offset + page,
            Key::HOME => 0,
            Key::END => self.most,
            _ => return Step::Stay,
        }
        .min(self.most);
        Step::Stay
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        self.offset = if down {
            (self.offset + 3).min(self.most)
        } else {
            self.offset.saturating_sub(3)
        };
    }
}
