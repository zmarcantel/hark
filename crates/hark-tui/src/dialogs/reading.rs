//! Things to read.

use super::*;

/// A page of text to scroll through: the keys, or every message so far.
pub struct Reading {
    title: String,
    hint: String,
    lines: Vec<(Line, Line)>,
    /// The room the first column takes.
    first: usize,
    closes: Action,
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
            MessageLevel::Warning => Style::color(Color::Yellow),
            MessageLevel::Error => Style::WARN,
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
            lines.push((Line::default(), Line::plain("Nothing yet.")));
        }
        let title = format!("Messages ({})", state.messages.all.len());
        Reading::new(title, lines, 23, Action::Global(Global::Messages), 120, state)
    }

    fn new(title: String, lines: Vec<(Line, Line)>, first: usize, closes: Action, wide: u16, state: &State) -> Reading {
        let hint = format!("{} or escape to close", state.key_for(closes));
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

    /// Every key, with whatever it is now: your config's, or ours.
    pub fn keys(state: &State) -> Reading {
        let key = |a: Action| state.key_for(a);
        let two = |a: Action, b: Action| format!("{} / {}", key(a), key(b));
        let mut lines = Vec::new();
        let mut group = |title: &str, keys: Vec<(String, &str)>| {
            if !lines.is_empty() {
                lines.push((Line::default(), Line::default()));
            }
            lines.push((Line::styled(Style::BOLD, title), Line::default()));
            let accent = Style {
                bold: true,
                ..Style::color(Color::Yellow)
            };
            lines.extend(
                keys.into_iter()
                    .map(|(key, what)| (Line::styled(accent, key), Line::plain(what))),
            );
        };
        group(
            "Views",
            vec![
                (
                    format!(
                        "{} – {}",
                        key(Action::Look(Look::ForMe)),
                        key(Action::Look(Look::Coverage))
                    ),
                    "For me, Now, Outline, Browse, Stack, Gantt, Decisions, Coverage",
                ),
                ("enter".to_owned(), "open the selected item"),
                (key(Action::Edit(Edit::Go)), "go to an item by its id, like :5A23"),
                (
                    key(Action::Look(Look::Search)),
                    "search: every view shows only what matches",
                ),
                (
                    "ctrl+p".to_owned(),
                    "commands: people, git hooks, archive, renumber, stale work",
                ),
                (
                    two(Action::Look(Look::RootHere), Action::Look(Look::WholePlan)),
                    "show only what's under the selected item / the whole plan",
                ),
                (key(Action::Look(Look::HideDone)), "hide or show finished items"),
                (
                    key(Action::Look(Look::FoldDone)),
                    "Outline: fold or open every finished branch",
                ),
                (
                    "space ← →".to_owned(),
                    "Outline: fold or open a branch; shift with space: all that's under it",
                ),
                (
                    key(Action::Look(Look::Workers)),
                    "Gantt: how many people work at once, or all the work allows",
                ),
                (
                    two(Action::Look(Look::ZoomIn), Action::Look(Look::ZoomOut)),
                    "Gantt: zoom in or out",
                ),
                ("tab".to_owned(), "the next list on the screen"),
            ],
        );
        group(
            "Changes",
            vec![
                (key(Action::Edit(Edit::Status)), "status"),
                (key(Action::Edit(Edit::New)), "new item, under the selected one"),
                (key(Action::Edit(Edit::NewTop)), "new item, at the top: under nothing"),
                (
                    two(Action::Edit(Edit::Undo), Action::Edit(Edit::Redo)),
                    "undo / redo a change; on an item's page, only its own",
                ),
                (
                    key(Action::Edit(Edit::Body)),
                    "edit the body here, or as tui.editor says",
                ),
                (
                    key(Action::Edit(Edit::InEditor)),
                    "edit the whole file in your own editor: $VISUAL, or $EDITOR",
                ),
                (key(Action::Edit(Edit::Title)), "title"),
                (key(Action::Edit(Edit::Drop)), "drop, saying why"),
                (
                    key(Action::Edit(Edit::Duplicate)),
                    "drop, as a duplicate of another item",
                ),
                (key(Action::Edit(Edit::Move)), "move under another item"),
                (
                    two(Action::Edit(Edit::Require), Action::Edit(Edit::Unrequire)),
                    "add / remove a requirement",
                ),
                (key(Action::Edit(Edit::Impact)), "impact, from XS to XL"),
                (key(Action::Edit(Edit::Estimate)), "estimate: 3d, 3d/1d, or /4h"),
                (key(Action::Edit(Edit::Due)), "due date"),
                (key(Action::Edit(Edit::Labels)), "labels"),
                (key(Action::Edit(Edit::Assign)), "assignees, with completion"),
                (key(Action::Edit(Edit::People)), "people: owner, assignees, or watchers"),
                (key(Action::Edit(Edit::Watch)), "watch or stop watching it yourself"),
            ],
        );
        group(
            "On an item",
            vec![
                (
                    two(Action::Detail(Detail::Needs), Action::Detail(Detail::Unblocks)),
                    "everything it needs / everything waiting on it",
                ),
                (
                    "click a link".to_owned(),
                    "open the item or the design doc it points to",
                ),
                (key(Action::Detail(Detail::Contents)), "in a design doc: its contents"),
                ("escape".to_owned(), "back"),
            ],
        );
        group(
            "Anywhere",
            vec![
                (key(Action::Global(Global::Keys)), "this panel"),
                (
                    key(Action::Global(Global::Problems)),
                    "problems check found: errors and warnings",
                ),
                (
                    key(Action::Global(Global::Messages)),
                    "every message so far, newest first",
                ),
                (
                    key(Action::Global(Global::Dismiss)),
                    "dismiss the message; errors stay until you do",
                ),
                (key(Action::Global(Global::Quit)), "quit"),
            ],
        );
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
        let faint = canvas.theme.faint();
        canvas.text(area.x, area.bottom().saturating_sub(1), area.width, &self.hint, faint);
    }

    fn key(&mut self, state: &mut State, key: Key) -> Step {
        if key == Key::ESCAPE || state.keymap.action(key, |a| a == self.closes).is_some() {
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
